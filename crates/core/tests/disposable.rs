//! Limpeza de verdade, com os comandos oficiais, e varredura turbo como administrador.
//! Só roda em máquina descartável do GitHub, na verificação própria: em qualquer outra sai sem tocar em nada.
use faxina_core::disk::{elevate, tree, walk};
use faxina_core::*;
use std::collections::BTreeMap;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime};
use std::{env, fs};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_BASIC_INFO, FileBasicInfo, SetFileInformationByHandle,
};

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
    recycle_bin();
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

/// Data antiga em tudo, de dentro para fora. A hora da mudança vai junto: sem ela, a pasta conta como mexida hoje.
fn age(path: &Path) {
    if path.is_dir() {
        for e in fs::read_dir(path).unwrap() {
            age(&e.unwrap().path());
        }
    }
    let t = SystemTime::now() - Duration::from_secs(100 * 86_400);
    let t = t.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_nanos() as i64 / 100;
    let t = t + 116_444_736_000_000_000; // de 1970 para 1601
    let times = FILE_BASIC_INFO {
        CreationTime: t,
        LastAccessTime: t,
        LastWriteTime: t,
        ChangeTime: t,
        FileAttributes: 0,
    };
    // FILE_WRITE_ATTRIBUTES e FILE_FLAG_BACKUP_SEMANTICS: serve para pasta e para arquivo só leitura.
    let f = fs::OpenOptions::new()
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
    assert_ne!(ok, 0, "{}", std::io::Error::last_os_error());
}

fn analyzed(cfg: &Config) -> Vec<Item> {
    let found = Mutex::new(BTreeMap::new());
    analyze(cfg, &Cancel::default(), &|e| {
        if let AnalyzeEvent::Item(i) = e {
            found.lock().unwrap().insert(i.id.clone(), *i);
        }
    });
    found.into_inner().unwrap().into_values().collect()
}

/// Esvazia a Lixeira de um disco só; a do outro fica.
fn recycle_bin() {
    let letters: Vec<char> = volumes().iter().map(|v| v.letter).collect();
    println!("--- lixeira, discos {letters:?}");
    assert!(letters.len() > 1, "o teste precisa de dois discos fixos");
    for l in &letters[..2] {
        let file = PathBuf::from(format!(r"{l}:\faxina-lixeira\grande.bin"));
        put(file.clone(), 12 << 20);
        let script = format!(
            "Add-Type -AssemblyName Microsoft.VisualBasic; [Microsoft.VisualBasic.FileIO.FileSystem]::DeleteFile('{}', 'OnlyErrorDialogs', 'SendToRecycleBin')",
            file.display()
        );
        let ok = Command::new("powershell")
            .args(["-NoProfile", "-Command", &script])
            .status()
            .unwrap();
        assert!(ok.success() && !file.exists());
    }
    let cfg = Config {
        project_roots: vec![],
        stale_days: 30,
        limits: vec![],
        protected: vec![],
        rules: vec![],
    };
    let bins = || -> Vec<Item> {
        let mut all = analyzed(&cfg);
        all.retain(|i| i.id.starts_with("recycle-bin:"));
        all
    };
    let found = bins();
    let ids: Vec<&str> = found.iter().map(|i| i.id.as_str()).collect();
    println!("{ids:?}");
    let (kept, emptied) = (letters[0], letters[1]);
    let id = |l: char| format!("recycle-bin:{l}");
    assert!([kept, emptied].iter().all(|l| ids.contains(&&*id(*l))));

    let chosen: Vec<Item> = found
        .iter()
        .filter(|i| i.id == id(emptied))
        .cloned()
        .collect();
    let cancel = Cancel::default();
    let report = clean(&cfg, simulate(&cfg, &chosen, &cancel), &cancel, &|_| {});
    let s = &report.steps[0];
    println!("{} liberou {}", s.id, s.freed);
    assert!(s.error.is_none() && s.freed >= 12 << 20, "{s:?}");
    let disks: Vec<char> = report.disks.iter().map(|d| d.letter).collect();
    assert_eq!(disks, [emptied]);
    let left: Vec<String> = bins().into_iter().map(|i| i.id).collect();
    assert_eq!(left, [id(kept)]);
}

fn cleanup() {
    let home = PathBuf::from(env::var_os("USERPROFILE").unwrap());
    let root = home.join("faxina-teste");
    let (idle, busy) = (root.join("parado"), root.join("em-uso"));
    // Tão parado quanto o primeiro, mas a pessoa disse para nunca tocar nele.
    let guarded = root.join("protegido");
    for p in [&idle, &busy, &guarded] {
        put(p.join("package.json"), 2);
        put(p.join("package-lock.json"), 2);
        put(p.join("src/index.js"), 100);
        put(p.join("node_modules/x/index.js"), 12 << 20);
    }
    let cmd = |line: &str| {
        let ok = Command::new("cmd").args(["/c", line]).status().unwrap();
        assert!(ok.success(), "{line}");
    };
    // Um ambiente feito pelo Python de verdade, com o que ele põe na pasta.
    put(idle.join("uv.lock"), 2);
    cmd(r"python -m venv %USERPROFILE%\faxina-teste\parado\.venv");
    put(idle.join(r".venv\Lib\site-packages\x\a.py"), 12 << 20);
    age(&idle);
    age(&guarded);
    // Uma pasta que só uma regra da pessoa conhece. Sem o arquivo ao lado, ou protegida, ela fica.
    let ruled = root.join("com-regra");
    put(ruled.join("app/a.csproj"), 100);
    put(ruled.join("app/gerado/a.bin"), 12 << 20);
    put(ruled.join("docs/gerado/a.bin"), 12 << 20);
    fs::write(ruled.join(".gitignore"), "gerado\n").unwrap();
    let kept = guarded.join("com-regra");
    put(kept.join("a.csproj"), 100);
    put(kept.join("gerado/a.bin"), 12 << 20);
    fs::write(kept.join(".gitignore"), "gerado\n").unwrap();
    for (dir, name) in [(&ruled, r"com-regra"), (&kept, r"protegido\com-regra")] {
        cmd(&format!(
            "cd /d %USERPROFILE%\\faxina-teste\\{name}&& git init -q&& git add .&& set GIT_COMMITTER_DATE=2020-01-02T03:04:05Z&& git -c user.name=t -c user.email=t@t commit -qm a"
        ));
        age(dir);
    }
    // A máquina do GitHub muda a pasta do npm num arquivo de configuração; aqui vale a de costume.
    cmd(r"set NPM_CONFIG_CACHE=%LOCALAPPDATA%\npm-cache&& npm cache add typescript@5.9.2");
    cmd("pip download --no-deps -d %RUNNER_TEMP%\\pip numpy");

    // O pnpm, com o cache mudado na configuração dele: o comando tem que limpar o lugar que o Faxina conferiu, não esse.
    let used = root.join("com-pnpm");
    put(used.join("src/index.js"), 100);
    cmd("npm install --global pnpm@10.30.1");
    cmd(r"cd /d %USERPROFILE%\faxina-teste\com-pnpm&& pnpm add is-odd@3.0.1");
    cmd(r"cd /d %USERPROFILE%\faxina-teste\com-pnpm&& pnpm store add typescript@5.9.2");
    let local = PathBuf::from(env::var_os("LOCALAPPDATA").unwrap());
    let dlx = |cache: &Path| cache.join("dlx").join("a".repeat(32));
    let (checked, moved) = (
        dlx(&local.join("pnpm-cache")),
        dlx(&home.join("outro-pnpm")),
    );
    for d in [&checked, &moved] {
        put(d.join("pkg/index.js"), 100);
        age(d);
    }
    cmd(r"pnpm config set cache-dir %USERPROFILE%\outro-pnpm");

    // Um aplicativo feito com Electron: sai o cache, fica o que é da pessoa.
    let app = PathBuf::from(env::var_os("APPDATA").unwrap()).join("FaxinaTeste");
    let mine = [
        "Preferences",
        "Local State",
        "Network/Cookies",
        "Local Storage/leveldb/a.log",
        "Service Worker/CacheStorage/x/a",
    ];
    let caches = ["Cache/Cache_Data/a", "Code Cache/js/a", "GPUCache/a"];
    // Menos de 10 MB nem aparece na lista.
    for f in mine.iter().chain(&caches) {
        put(app.join(f), 4 << 20);
    }

    let cfg = Config {
        project_roots: vec![root.clone()],
        stale_days: 30,
        limits: vec![],
        protected: vec![guarded.clone()],
        rules: vec![Rule {
            folder: "gerado".into(),
            beside: "*.csproj".into(),
            days: 30,
        }],
    };
    let cancel = Cancel::default();
    let items = analyzed(&cfg);
    for i in &items {
        println!(
            "{:<28} {:?} {:?} marcado={}",
            i.id, i.size, i.risk, i.preselect
        );
        assert!(!(i.preselect && i.risk == Risk::Loss), "{}", i.id);
    }
    let chosen: Vec<Item> = items
        .into_iter()
        .filter(|i| {
            i.preselect
                || ["node_modules:", "venv:", "rule/"]
                    .iter()
                    .any(|k| i.id.starts_with(k))
        })
        .collect();
    let plan = simulate(&cfg, &chosen, &cancel);
    let shown: Vec<String> = plan
        .steps
        .iter()
        .flat_map(|s| s.lines.iter().map(|l| l.what.clone()))
        .collect();
    println!("--- simulação\n{}", shown.join("\n"));
    assert!(shown.iter().any(|l| l.contains("parado")));
    assert!(shown.iter().any(|l| l.ends_with(r"parado\.venv")));
    assert!(
        !shown
            .iter()
            .any(|l| l.contains("em-uso") || l.contains("protegido"))
    );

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

    assert!(!idle.join("node_modules").exists() && !idle.join(".venv").exists());
    assert!(guarded.join("node_modules/x/index.js").exists());
    assert!(idle.join("src/index.js").exists());
    assert!(busy.join("node_modules/x/index.js").exists());
    assert!(!ruled.join("app/gerado").exists() && ruled.join("app/a.csproj").exists());
    assert!(ruled.join("docs/gerado/a.bin").exists() && kept.join("gerado/a.bin").exists());
    assert!(report.steps.iter().any(|s| s.id.starts_with("app-cache:")));
    assert!(mine.iter().all(|f| app.join(f).exists()));
    assert!(!caches.iter().any(|f| app.join(f).exists()));
    for id in ["npm", "pip", "pnpm"] {
        let s = report
            .steps
            .iter()
            .find(|s| s.id.split(':').next() == Some(id));
        let s = s.unwrap_or_else(|| panic!("{id} não foi limpo"));
        assert!(s.error.is_none() && s.freed > 0, "{s:?}");
    }
    assert!(!checked.join("pkg").exists() && moved.join("pkg/index.js").exists());
    // O pacote que um projeto usa continua no armazém: dá para refazer sem internet.
    fs::remove_dir_all(used.join("node_modules")).unwrap();
    cmd(
        r"cd /d %USERPROFILE%\faxina-teste\com-pnpm&& pnpm install --offline --frozen-lockfile&& node -e require('is-odd')",
    );
    // As ferramentas seguem funcionando depois.
    cmd("npm --version && pip --version && git --version && cargo --version");
}
