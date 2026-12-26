//! Limpeza de verdade, com os comandos oficiais, e varredura turbo como administrador.
//! Só roda em máquina descartável do GitHub, na verificação própria: em qualquer outra sai sem tocar em nada.
use faxina_core::disk::{elevate, tree, walk};
use faxina_core::*;
use std::collections::BTreeMap;
use std::os::windows::fs::{FileTimesExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};
use std::{env, fs};

fn main() {
    if elevate::run_helper_if_asked() {
        return;
    }
    let is = |k: &str, v: &str| env::var(k).is_ok_and(|x| x == v);
    if !(is("GITHUB_ACTIONS", "true")
        && is("RUNNER_ENVIRONMENT", "github-hosted")
        && is("FAXINA_REAL_CLEANUP", "1"))
    {
        println!("pulado: só roda em máquina descartável do GitHub");
        return;
    }
    turbo();
    cleanup();
}

fn turbo() {
    let (cancel, stats) = (AtomicBool::new(false), walk::Stats::default());
    let t = tree::turbo_tree('C', 0, &cancel, &stats)
        .expect("a varredura turbo falhou")
        .expect("a permissão foi recusada");
    let find = |parent: u32, name: &str| {
        let of = &t.folders[parent as usize].children;
        let found = of
            .iter()
            .find(|&&c| t.folders[c as usize].name.eq_ignore_ascii_case(name));
        *found.unwrap_or_else(|| panic!("{name} não apareceu"))
    };
    // Compara com a leitura comum numa pasta que não muda durante o teste.
    let fonts = find(find(0, "Windows"), "Fonts");
    let plain = tree::walk_tree(Path::new(r"C:\Windows\Fonts"), &cancel, &stats).unwrap();
    let (a, b) = (&t.folders[fonts as usize], &plain.folders[0]);
    println!(
        "turbo: {} pastas; Fonts {} arquivos, {} bytes (leitura comum: {}, {})",
        t.folders.len(),
        a.files,
        a.logical,
        b.files,
        b.logical
    );
    assert!(t.folders.len() > 10_000);
    assert!(a.files > 0 && a.logical > 0);
}

fn put(path: PathBuf, bytes: usize) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, vec![7; bytes]).unwrap();
}

/// Data antiga em tudo, de dentro para fora.
fn age(path: &Path) {
    if path.is_dir() {
        for e in fs::read_dir(path).unwrap() {
            age(&e.unwrap().path());
        }
    }
    const BACKUP_SEMANTICS: u32 = 0x0200_0000; // sem isto o Windows não abre pastas
    let f = fs::OpenOptions::new()
        .write(true)
        .custom_flags(BACKUP_SEMANTICS)
        .open(path)
        .unwrap();
    let t = SystemTime::now() - Duration::from_secs(100 * 86_400);
    f.set_times(fs::FileTimes::new().set_modified(t).set_created(t))
        .unwrap();
}

fn cleanup() {
    let home = PathBuf::from(env::var_os("USERPROFILE").unwrap());
    let root = home.join("faxina-teste");
    let (idle, busy) = (root.join("parado"), root.join("em-uso"));
    for p in [&idle, &busy] {
        put(p.join("package.json"), 2);
        put(p.join("package-lock.json"), 2);
        put(p.join("src/index.js"), 100);
        put(p.join("node_modules/x/index.js"), 12 << 20);
    }
    age(&idle);
    let cmd = |line: &str| {
        let ok = Command::new("cmd").args(["/c", line]).status().unwrap();
        assert!(ok.success(), "{line}");
    };
    // A máquina do GitHub muda a pasta do npm num arquivo de configuração; aqui vale a de costume.
    cmd(r"set NPM_CONFIG_CACHE=%LOCALAPPDATA%\npm-cache&& npm cache add typescript@5.9.2");
    cmd("pip download --no-deps -d %RUNNER_TEMP%\\pip numpy");

    let cfg = Config {
        project_roots: vec![root.clone()],
        stale_days: 30,
    };
    let cancel = Cancel::default();
    let found = Mutex::new(BTreeMap::new());
    analyze(&cfg, &cancel, &|e| {
        if let AnalyzeEvent::Item(i) = e {
            found.lock().unwrap().insert(i.id.clone(), *i);
        }
    });
    let items: Vec<Item> = found.into_inner().unwrap().into_values().collect();
    for i in &items {
        println!(
            "{:<28} {:?} {:?} marcado={}",
            i.id, i.size, i.risk, i.preselect
        );
        assert!(!(i.preselect && i.risk == Risk::Loss), "{}", i.id);
    }
    let chosen: Vec<Item> = items
        .into_iter()
        .filter(|i| i.preselect || i.id.starts_with("node_modules:"))
        .collect();
    let plan = simulate(&cfg, &chosen, &cancel);
    let shown: Vec<String> = plan
        .steps
        .iter()
        .flat_map(|s| s.lines.iter().map(|l| l.what.clone()))
        .collect();
    println!("--- simulação\n{}", shown.join("\n"));
    assert!(shown.iter().any(|l| l.contains("parado")));
    assert!(!shown.iter().any(|l| l.contains("em-uso")));

    let report = clean(&cfg, plan, &cancel, &|_| {});
    println!("--- relatório");
    for s in &report.steps {
        let error = s.error.as_ref().map_or("", |e| &e.pt);
        println!(
            "{:<28} liberou {} pulou {} {error}",
            s.id, s.freed, s.skipped_total
        );
    }
    for d in &report.disks {
        println!("{}: livre {} -> {}", d.letter, d.before, d.after);
    }

    assert!(!idle.join("node_modules").exists());
    assert!(idle.join("src/index.js").exists());
    assert!(busy.join("node_modules/x/index.js").exists());
    for id in ["npm", "pip"] {
        let s = report.steps.iter().find(|s| s.id == id);
        let s = s.unwrap_or_else(|| panic!("{id} não foi limpo"));
        assert!(s.error.is_none() && s.freed > 0, "{s:?}");
    }
    // As ferramentas seguem funcionando depois.
    cmd("npm --version && pip --version && git --version && cargo --version");
}
