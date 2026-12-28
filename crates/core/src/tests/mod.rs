//! Tudo aqui acontece dentro de uma pasta descartável, criada e apagada por cada teste.
mod caches;
mod in_use;
mod limits;
mod report;
mod rules;
mod runner;
mod safety;
mod stale;
mod temp;
mod unused;
mod web;

use crate::entry::{Entry, Meter};
use crate::env::Env;
use crate::guard::Guard;
use crate::model::*;
use crate::tools::{self, Fail};
use crate::{catalog, clean, engine, measure, projects, roots};
use faxina_disk::remove::{Error, Refused, key_of};
use faxina_disk::tree::{self, Measure};
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant, SystemTime};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_BASIC_INFO, FileBasicInfo, SetFileInformationByHandle,
};

struct Lab {
    base: PathBuf,
    env: Env,
    cfg: Config,
}
impl Drop for Lab {
    fn drop(&mut self) {
        _ = fs::remove_dir_all(&self.base);
    }
}

impl Lab {
    fn new() -> Self {
        let id = RandomState::new().build_hasher().finish();
        let base = std::env::temp_dir().join(format!("faxina-test-{id:016x}"));
        let at = |p: &str| base.join(p);
        for d in [
            "home",
            "home/Documents",
            "local",
            "roaming",
            "Temp",
            "bin",
            "code",
        ] {
            fs::create_dir_all(at(d)).unwrap();
        }
        // O git é o único programa de verdade que os testes usam, e só dentro de `base`.
        let git = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .find(|p| p.join("git.exe").is_file());
        let env = Env {
            home: at("home"),
            local: at("local"),
            roaming: at("roaming"),
            temp: at("Temp"),
            personal: vec![at("home/Documents")],
            vars: HashMap::from([("SYSTEMDRIVE".into(), base.display().to_string())]),
            path: [at("bin")].into_iter().chain(git).collect(),
            running: Vec::new,
            measured: Default::default(),
        };
        let cfg = Config {
            project_roots: vec![at("code")],
            stale_days: 30,
            limits: vec![],
            protected: vec![],
            rules: vec![],
        };
        Self { base, env, cfg }
    }
    fn at(&self, p: &str) -> PathBuf {
        self.base.join(p.replace('/', "\\"))
    }
    /// Cria o arquivo e as pastas acima dele.
    fn put(&self, p: &str, text: &str) -> PathBuf {
        let path = self.at(p);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }
    fn git(&self, dir: &str, args: &[&str]) {
        let when = "2020-01-02T03:04:05Z";
        let ok = Command::new("git")
            .arg("-C")
            .arg(self.at(dir))
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .envs([("GIT_COMMITTER_DATE", when), ("GIT_AUTHOR_DATE", when)])
            .output()
            .unwrap();
        assert!(
            ok.status.success(),
            "{}",
            String::from_utf8_lossy(&ok.stderr)
        );
    }
    /// Projeto em git com dependências ignoradas, parado há anos.
    fn stale_project(&self, dir: &str) -> PathBuf {
        self.put(&format!("{dir}/package.json"), "{}");
        self.put(&format!("{dir}/package-lock.json"), "{}");
        self.put(
            &format!("{dir}/.gitignore"),
            "node_modules\ntarget\n.next\n.turbo\n",
        );
        self.put(
            &format!("{dir}/node_modules/lib/index.js"),
            &"x".repeat(9000),
        );
        self.git(dir, &["init", "-q"]);
        self.git(dir, &["add", "."]);
        self.git(dir, &["commit", "-qm", "a"]);
        age(&self.at(dir), 100);
        self.at(dir)
    }
    fn found(&self) -> Vec<Entry> {
        let (cancel, mut out) = (AtomicBool::new(false), vec![]);
        let limits = projects::Limits::new(&self.cfg);
        projects::scan(&self.at("code"), &limits, &cancel, &mut |u| {
            out.extend(projects::entries(&self.env, &limits, u, &cancel))
        });
        out
    }
    fn simulate(&self, items: &[Item]) -> Plan {
        engine::simulate_in(&self.env, &self.cfg, items, &Cancel::default())
    }
    fn clean(&self, plan: Plan) -> Report {
        clean::run(&self.env, &self.cfg, plan, &Cancel::default(), &|_| {})
    }
    fn item(&self, id: &str, group: Group) -> Item {
        Entry::new(id, Text::default(), group, Risk::Safe, Text::default()).item
    }
    fn plan(&self, id: &str, group: Group) -> Plan {
        self.simulate(&[self.item(id, group)])
    }
    fn group(&self, g: Group) -> Vec<Entry> {
        catalog::group(&self.env, g, &AtomicBool::new(false))
    }
    fn var(&mut self, name: &str, folder: &str) {
        let folder = self.at(folder).display().to_string();
        self.env.vars.insert(name.into(), folder);
    }
}

/// O que um plano apagaria ou esvaziaria, só com o nome de cada pasta.
fn names(plan: &Plan) -> Vec<String> {
    let lines = plan.steps.iter().flat_map(|s| &s.lines);
    let mut all: Vec<String> = lines
        .map(|l| l.what.rsplit('\\').next().unwrap().to_owned())
        .collect();
    all.sort();
    all
}

fn junction(at: &Path, to: &Path) {
    let ok = Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .args([at, to])
        .output()
        .unwrap();
    assert!(ok.status.success());
}

/// Envelhece a árvore toda, com a data de criação junto.
fn age(path: &Path, days: u64) {
    if path.is_dir() {
        fs::read_dir(path)
            .unwrap()
            .for_each(|e| age(&e.unwrap().path(), days));
    }
    set_age(path, days, true);
}
/// Mexer nas datas conta como mudança: a hora dessa mudança precisa ser gravada junto.
fn set_age(path: &Path, days: u64, created: bool) {
    let t = SystemTime::now() - days as u32 * measure::DAY;
    let t = t.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos() as i64 / 100;
    let t = t + 116_444_736_000_000_000;
    let times = FILE_BASIC_INFO {
        CreationTime: if created { t } else { 0 }, // zero = não mexer
        LastAccessTime: t,
        LastWriteTime: t,
        ChangeTime: t,
        FileAttributes: 0,
    };
    // FILE_WRITE_ATTRIBUTES e FILE_FLAG_BACKUP_SEMANTICS: serve para pasta e para arquivo só leitura.
    let f = OpenOptions::new()
        .access_mode(0x100)
        .custom_flags(0x0200_0000)
        .open(path)
        .unwrap();
    // SAFETY: a estrutura é a da classe pedida e o tamanho é o dela.
    let ok = unsafe {
        SetFileInformationByHandle(
            f.as_raw_handle(),
            FileBasicInfo,
            (&raw const times).cast(),
            size_of_val(&times) as u32,
        )
    };
    assert!(ok != 0);
}

fn delete_entry(id: &str, paths: &[&Path]) -> Entry {
    Entry::new(
        id,
        Text::default(),
        Group::System,
        Risk::Safe,
        Text::default(),
    )
    .delete(paths.iter().map(|p| p.to_path_buf()))
}
