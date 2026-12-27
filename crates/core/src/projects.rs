//! Projetos parados: dependências instaladas e pastas de compilação que voltam com um comando.
use crate::entry::{Entry, Meter};
use crate::env::Env;
use crate::guard::is_leftover;
use crate::measure::{self, DAY, age, children, exists, subdirs};
use crate::model::*;
use crate::tools;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const TAG: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";
/// Não guardam projetos da pessoa, só peças de outros.
pub(crate) const SKIP: &[&str] = &[
    "node_modules",
    "target",
    "dist",
    "build",
    "out",
    "bin",
    "obj",
    "venv",
    "env",
    "vendor",
    "site-packages",
    "__pycache__",
    "bower_components",
    "AppData",
];
/// Mudam sozinhas, sem ninguém trabalhar no projeto.
const NOISE: &[&str] = &[
    ".firebase",
    ".claude",
    ".tokensave",
    ".serena",
    ".omx",
    ".context-mode",
];
pub(crate) const MARKS: [&str; 3] = [".git", "package.json", "Cargo.toml"];
/// Sem um destes, reinstalar não traz as mesmas versões de volta.
const LOCKS: [&str; 6] = [
    "package-lock.json",
    "npm-shrinkwrap.json",
    "pnpm-lock.yaml",
    "yarn.lock",
    "bun.lock",
    "bun.lockb",
];
/// O mesmo para Python. `requirements.txt` fica de fora: quase nunca diz a versão de tudo.
const PYTHON_LOCKS: [&str; 4] = ["uv.lock", "poetry.lock", "Pipfile.lock", "pdm.lock"];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Git,
    Worktree,
    Plain,
}

/// Um projeto: o repositório git mais próximo ou, sem git, a pasta do manifesto.
#[derive(Clone, Debug)]
pub(crate) struct Unit {
    root: PathBuf,
    kind: Kind,
    modules: Vec<PathBuf>,
    targets: Vec<PathBuf>,
    caches: Vec<PathBuf>,
    /// Ambientes Python feitos ao lado de um arquivo de versões travadas.
    venvs: Vec<PathBuf>,
    /// `.next` e `.turbo`: não saem inteiros, mas a data deles conta que o projeto está em uso.
    signs: Vec<PathBuf>,
    /// O que cada regra da pessoa achou, na ordem delas.
    ruled: Vec<Vec<PathBuf>>,
    /// Repositórios dentro deste, que também usam as dependências dele.
    nested: Vec<PathBuf>,
}

/// O programa de um aplicativo em Electron já instalado: tem cara de projeto, e ninguém consegue reinstalar.
pub(crate) fn installed(dir: &Path) -> bool {
    let named = |p: Option<&Path>, n: &str| {
        p.and_then(Path::file_name)
            .is_some_and(|x| x.eq_ignore_ascii_case(n))
    };
    named(Some(dir), "app") && named(dir.parent(), "resources")
}

pub(crate) fn scan(dir: &Path, limits: &Limits, cancel: &AtomicBool, found: &mut dyn FnMut(Unit)) {
    visit(dir, 0, false, None, &limits.own, cancel, found);
}

fn visit(
    dir: &Path,
    depth: u32,
    // Um arquivo de versões travadas daqui para cima, dentro do mesmo projeto.
    locked: bool,
    mut unit: Option<&mut Unit>,
    rules: &[Rule],
    cancel: &AtomicBool,
    found: &mut dyn FnMut(Unit),
) {
    if depth > 10 || installed(dir) || cancel.load(Relaxed) {
        return;
    }
    // Uma leitura só da pasta diz o que há nela; perguntar arquivo por arquivo leva o triplo do tempo.
    let Ok(list) = fs::read_dir(dir) else {
        return;
    };
    let (mut files, mut subs) = (vec![], vec![]);
    // As regras que têm aqui o arquivo que pedem.
    let mut here = vec![false; rules.len()];
    for e in list.flatten() {
        let Ok(t) = e.file_type() else {
            continue;
        };
        if t.is_dir() {
            subs.push(e.path());
        } else if let Some(name) = e.file_name().to_str() {
            if t.is_file() {
                for (on, rule) in here.iter_mut().zip(rules) {
                    *on |= rule.beside(name);
                }
            }
            if MARKS
                .iter()
                .chain(&LOCKS)
                .chain(&PYTHON_LOCKS)
                .any(|m| name.eq_ignore_ascii_case(m))
                && (t.is_file() || e.path().is_file())
            {
                files.push(name.to_ascii_lowercase());
            }
        }
    }
    let has = |name: &str| files.contains(&name.to_ascii_lowercase());
    let (npm, cargo) = (has("package.json"), has("Cargo.toml"));
    let python = PYTHON_LOCKS.iter().any(|l| has(l));
    let git = dir.join(".git");
    let kind = match fs::symlink_metadata(&git) {
        Ok(m) if m.is_dir() => Some(Kind::Git),
        // Em árvore de trabalho e em submódulo, `.git` é um arquivo que aponta para fora.
        Ok(_) => {
            let to = fs::read_to_string(&git)
                .unwrap_or_default()
                .replace('\\', "/");
            Some(if to.contains("/modules/") {
                Kind::Git
            } else {
                Kind::Worktree
            })
        }
        Err(_) => (unit.is_none() && (npm || cargo)).then_some(Kind::Plain),
    };
    let mut own = kind.map(|kind| Unit {
        root: dir.into(),
        kind,
        modules: vec![],
        targets: vec![],
        caches: vec![],
        venvs: vec![],
        signs: vec![],
        ruled: vec![vec![]; rules.len()],
        nested: vec![],
    });
    if own.is_some()
        && let Some(above) = &mut unit
    {
        above.nested.push(dir.into());
    }
    let locked = LOCKS.iter().any(|l| has(l)) || locked && own.is_none();
    let mut unit = match &mut own {
        Some(own) => Some(own),
        None => unit,
    };
    for sub in subs {
        let name = sub.file_name().and_then(OsStr::to_str).unwrap_or_default();
        if let Some(u) = &mut unit {
            // Só com git dá para saber que a pasta é descartável: sem ele, `bin` pode ser o trabalho da pessoa.
            if u.kind == Kind::Git {
                for ((rule, _), list) in
                    rules.iter().zip(&here).zip(&mut u.ruled).filter(|x| *x.0.1)
                {
                    if rule.folder.to_lowercase() == name.to_lowercase() || is_leftover(name) {
                        list.push(sub.clone());
                    }
                }
            }
            match name {
                "node_modules" if npm && locked => u.modules.push(sub.clone()),
                // Em volta do cache está a versão pronta, que o `next start` serve, e a configuração do Turborepo.
                ".next" | ".turbo" if npm => {
                    // O Next 16 separa em `dev` o que `next dev` gera.
                    let mut inside = subdirs(&sub);
                    if let Some(dev) = inside.iter().find(|p| p.ends_with("dev")) {
                        inside.extend(subdirs(dev));
                    }
                    u.caches.extend(inside.into_iter().filter(|p| {
                        let n = p.file_name().and_then(OsStr::to_str).unwrap_or_default();
                        n == "cache" || is_leftover(n)
                    }));
                    u.signs.push(sub.clone());
                }
                "target" if cargo => u.targets.extend(rust_target(&sub)),
                ".venv" | "venv" if python && only_python(&sub) => u.venvs.push(sub.clone()),
                // Sobra de uma limpeza que parou no meio, já renomeada e fora de uso.
                _ if (npm || cargo) && is_leftover(name) => u.modules.push(sub.clone()),
                _ if python && is_leftover(name) => u.venvs.push(sub.clone()),
                _ => {}
            }
        }
        // `.claude\worktrees` guarda cópias inteiras de projetos.
        let open = !name.starts_with('.') || [".claude", ".worktrees"].contains(&name);
        if open && !SKIP.contains(&name) {
            let unit = unit.as_deref_mut();
            visit(&sub, depth + 1, locked, unit, rules, cancel, found);
        }
    }
    if let Some(u) = own
        && ![&u.modules, &u.targets, &u.caches, &u.venvs]
            .into_iter()
            .chain(&u.ruled)
            .all(|l| l.is_empty())
    {
        found(u);
    }
}

pub(crate) fn tagged(dir: &Path) -> bool {
    let mut head = [0; TAG.len()];
    fs::File::open(dir.join("CACHEDIR.TAG"))
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok()
        && head == TAG
}

/// A pasta inteira se só o cargo mexeu nela; se há algo a mais, só as partes que são do cargo.
fn rust_target(dir: &Path) -> Vec<PathBuf> {
    if !tagged(dir) {
        return vec![];
    }
    let names = [
        "debug",
        "release",
        "doc",
        "tmp",
        "package",
        "rust-analyzer",
        "CACHEDIR.TAG",
        ".rustc_info.json",
        ".rustdoc_fingerprint.json",
        ".cargo-lock",
        ".future-incompat-report.json",
    ];
    let known = |p: &PathBuf| {
        let n = p.file_name().and_then(OsStr::to_str).unwrap_or_default();
        // As duas últimas: perfil próprio e compilação para outra plataforma.
        names.contains(&n)
            || n.starts_with("flycheck")
            || p.join(".fingerprint").is_dir()
            || tagged(p)
            || is_leftover(n)
    };
    let (own, other): (Vec<_>, Vec<_>) = children(dir).into_iter().partition(known);
    if other.is_empty() && own.iter().all(|p| only_cargo(p)) {
        vec![dir.into()]
    } else {
        let mine = |p: &PathBuf| p.is_dir() && only_cargo(p);
        own.into_iter().filter(mine).collect()
    }
}

/// Um programa aberto de `target\release` guarda ali as configurações e o banco de dados dele. Vale o primeiro nível.
fn only_cargo(dir: &Path) -> bool {
    let name = |p: &Path| {
        p.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase()
    };
    let made = |p: &Path| {
        let n = name(p);
        if p.is_dir() {
            let dirs = [
                ".fingerprint",
                "build",
                "bundle",
                "deps",
                "examples",
                "incremental",
                "msi",
                "nsis",
                "wix",
            ];
            return dirs.contains(&&*n) || is_leftover(&n);
        }
        let kinds = [
            "exe", "dll", "pdb", "lib", "rlib", "rmeta", "d", "exp", "wasm",
        ];
        let kind = p.extension().and_then(OsStr::to_str).unwrap_or_default();
        n.starts_with(".cargo-") || kinds.contains(&&*kind.to_lowercase())
    };
    if ["debug", "release"].contains(&&*name(dir)) || dir.join(".fingerprint").is_dir() {
        children(dir).iter().all(|p| made(p))
    } else if tagged(dir) {
        rust_target(dir) == [dir] // uma plataforma: dentro dela há outro debug e outro release
    } else {
        true
    }
}

/// Um ambiente feito por uma ferramenta de Python, e nada além do que ela põe ali: há quem guarde o próprio código
/// dentro da pasta, e o pip baixa em `src` as bibliotecas que a pessoa pediu para editar.
fn only_python(dir: &Path) -> bool {
    let known = [
        "pyvenv.cfg",
        "scripts",
        "lib",
        "include",
        // O Jupyter e outros pacotes põem arquivos de apoio nestas.
        "share",
        "etc",
        ".gitignore",
        ".lock",
        "cachedir.tag",
    ];
    let folder = |p: &PathBuf, n: &str| {
        p.is_dir() && p.file_name().is_some_and(|x| x.eq_ignore_ascii_case(n))
    };
    let known = |e: fs::DirEntry| {
        let name = e.file_name().to_string_lossy().to_lowercase();
        known.contains(&&*name)
    };
    dir.join("pyvenv.cfg").is_file()
        && fs::read_dir(dir).is_ok_and(|mut all| all.all(|e| e.is_ok_and(known)))
        // O terminal costuma estar em `Scripts` quando a pessoa cria uma pasta sem olhar onde.
        && subdirs(&dir.join("Scripts")).iter().all(|p| folder(p, "__pycache__"))
        && children(&dir.join("Lib")).iter().all(|p| folder(p, "site-packages"))
}

/// Um repositório em qualquer nível daqui para baixo. O que não abre conta como sim.
fn holds_repository(dir: &Path, cancel: &AtomicBool) -> bool {
    cancel.load(Relaxed)
        || fs::read_dir(dir).map_or(true, |mut all| {
            all.any(|e| {
                let kind = e.and_then(|e| Ok((e.file_type()?, e)));
                kind.map_or(true, |(t, e)| {
                    e.file_name().eq_ignore_ascii_case(".git")
                        || t.is_dir() && holds_repository(&e.path(), cancel)
                })
            })
        })
}

/// Uma biblioteca clonada dentro de node_modules para ser mexida ali mesmo.
pub(crate) fn holds_clone(modules: &Path) -> bool {
    subdirs(modules).iter().any(|p| {
        let scope = p
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with('@'));
        exists(&p.join(".git")) || scope && subdirs(p).iter().any(|q| exists(&q.join(".git")))
    })
}

/// Há quantos dias um projeto precisa estar parado. Toda dúvida resolve para o prazo maior, que oferece menos.
pub(crate) struct Limits {
    general: u32,
    /// Pasta real, prazo, e se ele só pode aumentar o que valeria sem ele.
    rules: Vec<(PathBuf, u32, bool)>,
    /// As regras da pessoa que valem.
    own: Vec<Rule>,
}

impl Limits {
    pub fn new(cfg: &Config) -> Self {
        // Com zero, tudo pareceria parado.
        let sane = |days: u32| days.clamp(1, 365);
        let rule = |(dir, days): &(PathBuf, u32)| {
            if let Ok(real) = dir.canonicalize() {
                return Some((real, sane(*days), false));
            }
            // Renomeada, ou não abre: os projetos dela podem estar ali por perto, e um prazo longo não cai em silêncio.
            let near = dir.ancestors().skip(1);
            let near = near.filter_map(|a| a.canonicalize().ok()).next()?;
            Some((near, sane(*days), true))
        };
        // Duas iguais dariam dois itens com o mesmo nome: fica uma, com o prazo maior.
        let mut own: Vec<Rule> = vec![];
        for rule in cfg.rules.iter().filter(|r| r.trouble().is_none()) {
            match own.iter_mut().find(|o| o.same(rule)) {
                Some(o) => o.days = o.days.max(rule.days),
                None => own.push(rule.clone()),
            }
        }
        Self {
            general: sane(cfg.stale_days),
            rules: cfg.limits.iter().filter_map(rule).collect(),
            own,
        }
    }

    /// `None`: não dá para saber onde o projeto está de verdade.
    fn days(&self, root: &Path) -> Option<u32> {
        if self.rules.is_empty() {
            return Some(self.general);
        }
        let root = root.canonicalize().ok()?;
        let around = self.rules.iter().filter(|r| !r.2 && root.starts_with(&r.0));
        let closest = around.max_by_key(|r| (r.0.components().count(), r.1));
        // O projeto é julgado inteiro, com o que há dentro dele: um prazo longo em uma subpasta segura tudo.
        let holds =
            |r: &&(PathBuf, u32, bool)| r.0.starts_with(&root) || r.2 && root.starts_with(&r.0);
        let least = self.rules.iter().filter(holds).map(|r| r.1).max();
        Some(
            closest
                .map_or(self.general, |r| r.1)
                .max(least.unwrap_or(0)),
        )
    }
}

/// Uma linha na tela por projeto e por tipo de pasta. Vazio se o projeto não está comprovadamente parado.
pub(crate) fn entries(
    env: &Env,
    limits: &Limits,
    mut unit: Unit,
    cancel: &AtomicBool,
) -> Vec<Entry> {
    let ruled = std::mem::take(&mut unit.ruled);
    if ruled.iter().all(Vec::is_empty) {
        return usual(env, limits, unit, cancel);
    }
    // À parte, para uma regra nunca mudar o que já era oferecido sem ela.
    let mut out = usual(env, limits, unit.clone(), cancel);
    let taken = out.iter().flat_map(|e| e.what.clone()).collect();
    out.extend(by_rules(env, limits, Unit { ruled, ..unit }, taken, cancel));
    out
}

/// O que as regras da pessoa acharam em um projeto parado. O Faxina não sabe refazer nada disto: só ela marca.
fn by_rules(
    env: &Env,
    limits: &Limits,
    mut unit: Unit,
    mut taken: Vec<PathBuf>,
    cancel: &AtomicBool,
) -> Vec<Entry> {
    let Some(project) = limits.days(&unit.root) else {
        return vec![];
    };
    let mut names = vec![];
    let Some(last) = last_touched(env, &mut unit, project * DAY, &mut names, cancel) else {
        return vec![];
    };
    let root = unit.root.clone();
    let mut out = vec![];
    // Só ao lado de um arquivo que o git enxerga: dentro de uma pasta toda ignorada pode morar outro projeto, em uso e
    // sem nada que diga o que ali é descartável.
    let known = |rule: &Rule, p: &Path| {
        let dir = p.parent().and_then(|d| d.strip_prefix(&root).ok());
        let Some(dir) = dir.and_then(Path::to_str) else {
            return false;
        };
        let dir = dir.replace('\\', "/").to_lowercase();
        names.iter().any(|n| {
            let (at, file) = n.rsplit_once('/').unwrap_or(("", n));
            at == dir && rule.beside(file)
        })
    };
    for (rule, mut paths) in limits.own.iter().zip(std::mem::take(&mut unit.ruled)) {
        paths.retain(|p| known(rule, p));
        let limit = project.max(rule.days.clamp(1, 365));
        let idle = days(last);
        if idle < limit {
            continue;
        }
        paths.retain(|p| !taken.iter().any(|t| p.starts_with(t)) && !holds_repository(p, cancel));
        // A data do projeto não conta o que o git ignora, e esta pasta é justamente isso.
        let found = measure::idle(paths, limit * DAY, true, cancel);
        if found.is_empty() {
            continue;
        }
        taken.extend(found.iter().map(|f| f.0.clone()));
        let (family, folder) = (
            format!("rule/{}/{}", rule.folder, rule.beside),
            &rule.folder,
        );
        let e = entry(
            env,
            &unit.root,
            &family,
            &format!("{folder} (sua regra)"),
            &format!("{folder} (your rule)"),
            Risk::Loss,
            Text::new(
                "Uma regra sua achou esta pasta. O git não guarda cópia dela e o Faxina não sabe como refazer.",
                "One of your rules found this folder. Git keeps no copy of it and Faxina does not know how to rebuild it.",
            ),
        );
        let mut e = e.idle(found, limit * DAY).by_hand().meter(Meter::Links);
        e.item.idle_days = Some(idle);
        e.item.idle_limit = Some(limit).filter(|l| *l != limits.general);
        out.push(e);
    }
    out
}

fn days(last: SystemTime) -> u32 {
    (age(last).as_secs() / DAY.as_secs()) as u32
}

/// Uma linha de um projeto, ainda sem o que ela apaga.
fn entry(
    env: &Env,
    root: &Path,
    family: &str,
    pt: &str,
    en: &str,
    risk: Risk,
    consequence: Text,
) -> Entry {
    let name = root
        .file_name()
        .unwrap_or(root.as_os_str())
        .to_string_lossy();
    let title = Text {
        pt: format!("{name} · {pt}").into(),
        en: format!("{name} · {en}").into(),
    };
    let id = format!("{family}:{}", root.display());
    let mut e = Entry::new(id, title, Group::Projects, risk, consequence);
    e.project = Some(root.into());
    // Um servidor do projeto no ar usa as dependências dele. Com o perfil inteiro em git, tudo estaria em uso.
    e.workplace = Some(root.to_path_buf()).filter(|r| !env.home.starts_with(r));
    e
}

/// O que o Faxina conhece sozinho.
fn usual(env: &Env, limits: &Limits, mut unit: Unit, cancel: &AtomicBool) -> Vec<Entry> {
    let Some(limit) = limits.days(&unit.root) else {
        return vec![];
    };
    let Some(last) = last_touched(env, &mut unit, limit * DAY, &mut vec![], cancel) else {
        return vec![];
    };
    let idle = days(last);
    if idle < limit {
        return vec![];
    }
    unit.modules.retain(|m| !holds_clone(m));
    unit.venvs.retain(|v| !holds_repository(v, cancel));
    let make = |family: &str, pt: &str, en: &str, risk, consequence, paths: Vec<PathBuf>| {
        let mut e = entry(env, &unit.root, family, pt, en, risk, consequence);
        e.what = paths;
        e.sync();
        e.item.idle_days = Some(idle);
        e.item.idle_limit = Some(limit).filter(|l| *l != limits.general);
        e
    };
    let pnpm = unit
        .modules
        .iter()
        .any(|m| m.join(".modules.yaml").is_file());
    let mut modules = make(
        "node_modules",
        "dependências (node_modules)",
        "dependencies (node_modules)",
        Risk::Rebuild,
        Text::new(
            "Para voltar ao projeto, será preciso instalar as dependências de novo.",
            "You must reinstall dependencies to work on it again.",
        ),
        unit.modules,
    )
    .meter(Meter::Links);
    if pnpm {
        modules = modules.note(
            "O pnpm divide os arquivos entre projetos: a maior parte só volta depois de limpar também os pacotes sem uso do pnpm.",
            "pnpm shares files between projects: most of it only returns after also cleaning unused pnpm packages.",
        );
    }
    let venvs = make(
        "venv",
        "ambiente Python",
        "Python environment",
        Risk::Rebuild,
        Text::new(
            "Para voltar ao projeto, será preciso criar o ambiente de novo. O que você instalou ou mudou nele à mão se perde.",
            "You must create the environment again to work on it. Anything you installed or changed in it by hand is lost.",
        ),
        unit.venvs,
    )
    // Um arquivo solto que a pessoa pôs lá dentro não dá para reconhecer: só ela sabe, então só ela marca.
    .by_hand()
    .meter(Meter::Links);
    let mut out = vec![modules, venvs];
    // Uma árvore de trabalho é provisória: dela só saem as dependências.
    if unit.kind != Kind::Worktree {
        out.push(make(
            "target",
            "compilação do Rust (target)",
            "Rust build (target)",
            Risk::Rebuild,
            Text::new(
                "A próxima compilação será completa e pode levar vários minutos.",
                "The next build starts from zero and may take minutes.",
            ),
            unit.targets,
        ));
        out.push(make(
            "build-cache",
            "cache de compilação",
            "build cache",
            Risk::Safe,
            Text::new(
                "A próxima compilação do projeto demora mais.",
                "The project's next build takes longer.",
            ),
            unit.caches,
        ));
    }
    out.retain(|e| !e.what.is_empty());
    out
}

/// Refaz a descoberta a partir do `id`: a pasta tem de estar sob uma raiz da configuração e o projeto, ainda parado.
pub(crate) fn lookup(env: &Env, cfg: &Config, id: &str, cancel: &AtomicBool) -> Option<Entry> {
    let wanted = Path::new(id.split_once(':')?.1);
    let real = wanted.canonicalize().ok()?;
    let mut roots = cfg
        .project_roots
        .iter()
        .filter_map(|r| r.canonicalize().ok());
    let top = roots.find(|r| real.starts_with(r))?;
    let limits = Limits::new(cfg);
    let mut unit = None;
    scan(wanted, &limits, cancel, &mut |u| {
        if u.root == wanted {
            unit = Some(u);
        }
    });
    let unit = unit?;
    // Um pedaço de repositório não é um projeto: a regra de "parado" olharia só para ele.
    let mut above = real.ancestors().skip(1).take_while(|a| a.starts_with(&top));
    if unit.kind == Kind::Plain && above.any(|a| MARKS.iter().any(|m| exists(&a.join(m)))) {
        return None;
    }
    entries(env, &limits, unit, cancel)
        .into_iter()
        .find(|e| e.item.id == id)
}

/// Última alteração feita por gente. `None` = não deu para saber, ou é recente: o projeto não está parado. `seen` recebe
/// os arquivos que o git enxerga.
fn last_touched(
    env: &Env,
    unit: &mut Unit,
    stale: Duration,
    seen: &mut Vec<String>,
    cancel: &AtomicBool,
) -> Option<SystemTime> {
    // Instalar ou compilar hoje é usar o projeto, mesmo sem mudar uma linha. É barato de ver e descarta a maioria, por
    // isso vem antes do git.
    let made = made(unit);
    let recent =
        |which: &dyn Fn(&Path) -> bool| made.iter().any(|(p, t)| which(p) && age(*t) < stale);
    // Aqui, só o que está na raiz: mais fundo pode ser de um projeto que o git ignora, e este não vale por ele.
    if recent(&|p| p.parent() == Some(&unit.root)) {
        return None;
    }
    let mut judged: HashMap<PathBuf, bool> = HashMap::new();
    let mut newest = None;
    let idle = |dir: &Path, newest: &mut _| plain(dir, 0, stale, cancel, newest);
    if unit.kind == Kind::Plain {
        if !idle(&unit.root, &mut newest) {
            return None;
        }
    } else {
        let names = visible(env, unit, &mut newest, cancel)?;
        // O git não diz nada de um projeto que mora numa pasta ignorada: ali valem os arquivos dele.
        let root = unit.root.clone();
        for list in [
            &mut unit.modules,
            &mut unit.targets,
            &mut unit.caches,
            &mut unit.venvs,
            &mut unit.signs,
        ]
        .into_iter()
        .chain(&mut unit.ruled)
        {
            list.retain(|p| {
                let inside = p.ancestors().skip(1).take_while(|a| *a != root);
                let mut hidden = inside.filter(|a| {
                    let mut marks = MARKS.iter().chain(&PYTHON_LOCKS);
                    marks.any(|m| exists(&a.join(m))) && !sees(&names, &root, a)
                });
                // Todos no caminho, e não só o de fora: `plain` pula subpastas que parecem geradas.
                hidden.all(|top| {
                    *judged.entry(top.to_path_buf()).or_insert_with(|| {
                        idle(top, &mut newest) && !recent(&|p| p.starts_with(top))
                    })
                })
            });
        }
        if !unit.nested.iter().all(|r| idle(r, &mut newest)) {
            return None;
        }
        *seen = names;
    }
    // Conta também o que não vai ser oferecido, como um `node_modules` que ninguém mandou o git ignorar.
    let in_use = |p: &Path| judged.iter().any(|(top, idle)| !idle && p.starts_with(top));
    let made = made.iter().filter(|(p, _)| !in_use(p)).map(|(_, t)| *t);
    newest.max(made.max())
}

fn leftover(p: &Path) -> bool {
    let name = p.file_name().and_then(OsStr::to_str);
    name.is_some_and(is_leftover)
}

/// Quando se instalou ou compilou pela última vez, em cada pasta gerada do projeto.
fn made(unit: &Unit) -> Vec<(PathBuf, SystemTime)> {
    let modules = unit.modules.iter().map(|p| (p, built(p, 0)));
    let targets = unit.targets.iter().map(|p| (p, built(p, 2)));
    // Instalar um pacote só muda a data de `Lib\site-packages`.
    let venvs = unit.venvs.iter().map(|p| (p, built(p, 2)));
    let signs = unit.signs.iter().map(|p| (p, used(p)));
    modules
        .chain(targets)
        .chain(venvs)
        .chain(signs)
        .filter(|(p, _)| !leftover(p))
        .filter_map(|(p, t)| Some((p.clone(), t?)))
        .collect()
}

/// A data de `.next` ou `.turbo` pelo que há dentro: a da própria pasta muda quando o Faxina tira o cache dela, e isso
/// não é usar o projeto.
fn used(dir: &Path) -> Option<SystemTime> {
    let kids = children(dir).into_iter().filter(|p| !leftover(p));
    kids.map(|p| match p.ends_with("dev") {
        true => used(&p),
        false => built(&p, 0),
    })
    .fold(None, Option::max)
}

/// A data mais nova de uma pasta gerada e das subpastas dela.
fn built(dir: &Path, depth: u32) -> Option<SystemTime> {
    let m = fs::symlink_metadata(dir).ok()?;
    let own = m.modified().ok().max(m.created().ok());
    if depth == 0 {
        return own;
    }
    let subs = subdirs(dir);
    subs.iter()
        .map(|d| built(d, depth - 1))
        .fold(own, Option::max)
}

/// O git enxerga algo nesta pasta? `names` vem em minúsculas: o Windows não distingue, e o git guarda como foi escrito.
fn sees(names: &[String], root: &Path, dir: &Path) -> bool {
    let Some(rel) = dir.strip_prefix(root).ok().and_then(Path::to_str) else {
        return true;
    };
    let inside = format!("{}/", rel.replace('\\', "/").to_lowercase());
    names.iter().any(|n| n.starts_with(&inside))
}

/// O git também abre os repositórios que encontra nas subpastas. Fundo demais ou cancelado conta como sim.
/// `node_modules` só é percorrido com `deep`: fora disso o git não entra lá, e é onde está quase tudo.
fn any_reaches_out(dir: &Path, depth: u32, deep: bool, cancel: &AtomicBool) -> bool {
    let named = |d: &Path, n: &str| d.file_name().is_some_and(|x| x.eq_ignore_ascii_case(n));
    depth > 100
        || cancel.load(Relaxed)
        // Quem chama já conferiu a primeira pasta.
        || depth > 0 && git_dir(dir).is_err()
        || (deep || !named(dir, "node_modules"))
            && subdirs(dir)
                .iter()
                .filter(|d| !named(d, ".git"))
                .any(|d| any_reaches_out(d, depth + 1, deep, cancel))
}

/// Há um atalho no caminho, fora do trecho que a própria pessoa usa para chegar ao projeto?
fn through_link(root: &Path, path: &Path) -> bool {
    let mut at = PathBuf::new();
    path.components().any(|c| {
        at.push(c);
        !root.starts_with(&at) && fs::symlink_metadata(&at).is_ok_and(|m| m.is_symlink())
    })
}

/// Um atalho em qualquer nível levaria o git para outro lugar. O que não abre, ou é fundo demais, conta como sim.
fn has_link(dir: &Path) -> bool {
    if dir.as_os_str().len() > 1000 {
        return true;
    }
    match fs::read_dir(dir) {
        Err(e) => e.kind() != io::ErrorKind::NotFound,
        Ok(mut all) => all.any(|e| {
            let kind = e.and_then(|e| Ok((e.file_type()?, e.path())));
            kind.map_or(true, |(t, path)| {
                t.is_symlink() || t.is_dir() && has_link(&path)
            })
        }),
    }
}

/// A pasta de dados do repositório, se houver um aqui. `Err` = ele pode levar a outro computador: o git abriria o caminho
/// sozinho, e o Windows entregaria a identidade da pessoa a quem o escreveu. O que não dá para saber conta como erro.
fn git_dir(root: &Path) -> Result<Option<PathBuf>, ()> {
    // Como o git lê: sem aspas, com linhas emendadas e barra dos dois jeitos. Arquivo que não existe vale vazio.
    let read = |p: PathBuf| {
        match fs::symlink_metadata(&p) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
            Ok(m) if m.is_file() => {}
            _ => return Err(()), // atalho, pasta ou sem permissão
        }
        let raw = fs::read(p).map_err(drop)?;
        if raw.iter().any(|b| *b < 32 && !b"\t\r\n".contains(b)) {
            return Err(());
        }
        String::from_utf8(raw).map_err(drop)
    };
    let text = |p: PathBuf| {
        let text = read(p)?.replace("\\\r\n", "").replace("\\\n", "");
        Ok(text.replace('"', "").replace('\\', "/"))
    };
    let local = |v: &str| {
        let v = v.trim();
        // Em qualquer lugar, não só no começo: o git aceita `:(optional)//...`, e o Windows, `\??\UNC\...`. Um endereço
        // comum tem só o de `https://`.
        if v.contains("??") || v.split("://").any(|part| part.contains("//")) {
            Err(())
        } else {
            Ok(v.to_owned())
        }
    };
    // `.git` e `commondir` guardam um caminho só, e o git usa cada letra dele, até espaço e aspas.
    let one = |said: &str| {
        let path = said.trim_end_matches(['\r', '\n']);
        if path != path.trim() || path.contains(['"', '\r', '\n']) {
            return Err(());
        }
        local(&path.replace('\\', "/"))
    };
    let mut dir = root.join(".git");
    match fs::symlink_metadata(&dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Ok(m) if m.is_dir() => {}
        _ => {
            let said = read(dir)?;
            dir = root.join(one(said.strip_prefix("gitdir: ").ok_or(())?)?);
            if through_link(root, &dir) {
                return Err(());
            }
        }
    }
    let common = dir.join(one(&read(dir.join("commondir"))?)?);
    if through_link(root, &common) {
        return Err(());
    }
    for d in [&common, &dir] {
        for name in ["config", "config.worktree"] {
            let config = text(d.join(name))?;
            // Um `include` pode trazer qualquer coisa, e os outros dois apontam para um arquivo em qualquer lugar.
            let low = config.to_lowercase();
            if ["[include", "excludesfile", "attributesfile"]
                .iter()
                .any(|k| low.contains(k))
            {
                return Err(());
            }
            // A linha toda: `[url "//..."]` troca o endereço de outro.
            for line in config.lines() {
                local(line)?;
            }
        }
    }
    if has_link(&common) || dir != common && has_link(&dir) {
        return Err(());
    }
    // Objetos emprestados de outro repositório, que pode emprestar de um terceiro.
    if !text(common.join("objects/info/alternates"))?.is_empty() {
        return Err(());
    }
    Ok(Some(dir))
}

/// Pergunta ao git o que não é descartável: o que foi commitado e o que ninguém mandou ignorar. Tira do projeto as
/// pastas geradas que ele enxerga e devolve os nomes, em minúsculas.
fn visible(
    env: &Env,
    unit: &mut Unit,
    newest: &mut Option<SystemTime>,
    cancel: &AtomicBool,
) -> Option<Vec<String>> {
    let git = env.which("git")?;
    let root = unit.root.clone();
    // Sem estes, o git ignora o `.git` daqui e procura outro nas pastas de cima, ou trata a própria pasta como um.
    let here = git_dir(&root).ok()??;
    if !here.join("HEAD").is_file() {
        return None;
    }
    let ceiling = ("GIT_CEILING_DIRECTORIES", root.parent()?.to_path_buf());
    let run = |rest: &[&str]| {
        // A configuração de um repositório alheio pode mandar o git rodar programas. Sem fsmonitor, e só com comandos
        // de baixo nível: o `log` conferiria assinaturas com o programa que ela disser.
        let mut a = tools::args([
            "--no-optional-locks",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "safe.bareRepository=explicit",
            "-c",
            "core.ignorecase=true",
            "-c",
            "core.quotePath=false",
        ]);
        // Sem isto, `core.worktree` mandaria o git ler outra pasta.
        a.push(format!("--work-tree={}", root.to_str()?));
        a.extend(["-C".into(), root.to_str()?.into()]);
        a.extend(rest.iter().map(|s| s.to_string()));
        tools::run(env, &git, &a, Some(&ceiling), tools::QUERY, cancel).ok()
    };
    // Só o índice, sem abrir pasta nenhuma. Com arquivo commitado em `node_modules`, o git entra ali.
    let known = String::from_utf8(run(&["ls-files", "-z"])?).ok()?;
    let deep = known
        .split(['\0', '/'])
        .any(|n| n.eq_ignore_ascii_case("node_modules"));
    if any_reaches_out(&root, 0, deep, cancel) {
        return None;
    }
    let listed = run(&[
        "ls-files",
        "-co",
        "--exclude-standard",
        "-x",
        "node_modules",
        "-z",
    ])?;
    // Repositório sem nenhum commit falha aqui: valem só os arquivos.
    if let Some(said) = run(&["rev-list", "-1", "--timestamp", "HEAD"]) {
        let said = String::from_utf8(said).ok()?;
        let seconds = said.split_whitespace().next()?.parse().ok()?;
        *newest = Some(UNIX_EPOCH.checked_add(Duration::from_secs(seconds))?);
    }
    let listed = String::from_utf8(listed).ok()?;
    let real = listed.split('\0').filter(|n| !n.is_empty());
    // O índice é um arquivo do repositório: um nome forjado levaria a outra pasta ou a outro computador.
    let outside =
        |n: &str| n.starts_with('/') || n.contains(['\\', ':']) || n.split('/').any(|p| p == "..");
    if real.clone().any(outside) {
        return None;
    }
    let names: Vec<String> = real.clone().map(str::to_lowercase).collect();
    let ignored = |p: &PathBuf| {
        let name = p.file_name().and_then(OsStr::to_str);
        name.is_some_and(is_leftover) || !sees(&names, &root, p)
    };
    for list in [
        &mut unit.modules,
        &mut unit.targets,
        &mut unit.caches,
        &mut unit.venvs,
    ]
    .into_iter()
    .chain(&mut unit.ruled)
    {
        list.retain(ignored);
    }
    // O `-x` acima escondeu os `node_modules` que ninguém mandou ignorar: pergunta por eles, sem entrar. Vale a pasta
    // inteira: com `node_modules/*`, uma exceção pode guardar trabalho ali dentro.
    let inside = |p: &Path| Some(p.strip_prefix(&root).ok()?.to_str()?.replace('\\', "/"));
    let asked = unit.modules.iter().chain(unit.ruled.iter().flatten());
    let asked: Vec<String> = asked.filter_map(|p| inside(p)).collect();
    let mut told = String::new();
    // Cem por vez: a linha de comando do Windows tem limite.
    for some in asked.chunks(100) {
        let mut ask = vec!["check-ignore", "--"];
        ask.extend(some.iter().map(String::as_str));
        // Nenhuma ignorada sai como erro.
        told += &String::from_utf8(run(&ask).unwrap_or_default()).ok()?;
    }
    for list in [&mut unit.modules].into_iter().chain(&mut unit.ruled) {
        list.retain(|p| leftover(p) || inside(p).is_some_and(|rel| told.lines().any(|t| t == rel)));
    }
    for name in real {
        let mut parts = name.split('/').rev();
        if parts.next().is_none_or(noisy_file) || parts.any(|d| noisy_dir(d) || d == "node_modules")
        {
            continue;
        }
        if cancel.load(Relaxed) {
            return None;
        }
        // Submódulos e repositórios aninhados aparecem como pasta e contam por conta própria.
        if let Ok(m) = fs::symlink_metadata(root.join(name))
            && m.is_file()
        {
            *newest = (*newest).max(m.modified().ok());
        }
    }
    Some(names)
}

fn noisy_file(n: &str) -> bool {
    n.ends_with(".log") || n.ends_with(".tsbuildinfo") || n == ".eslintcache"
}
fn noisy_dir(n: &str) -> bool {
    NOISE.contains(&n) || n.starts_with(".pnpm-store") || is_leftover(n)
}

/// Sem git, vale o arquivo mais novo fora do que é comprovadamente gerado: sem ele, `bin`, `build` e `vendor` podem ser
/// o código da pessoa. `false` = há algo recente, ou não deu para ler tudo.
fn plain(
    dir: &Path,
    depth: u32,
    stale: Duration,
    cancel: &AtomicBool,
    newest: &mut Option<SystemTime>,
) -> bool {
    let Ok(list) = fs::read_dir(dir) else {
        return false;
    };
    if cancel.load(Relaxed) || depth > 40 {
        return false;
    }
    for e in list {
        let Ok((path, m)) = e.and_then(|e| Ok((e.path(), e.metadata()?))) else {
            return false;
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if m.is_dir() {
            let made = [
                ".git",
                ".next",
                ".turbo",
                "node_modules",
                "__pycache__",
                "AppData",
            ];
            let made = noisy_dir(&name)
                || made.contains(&&*name)
                || name == "target" && tagged(&path)
                || path.join("pyvenv.cfg").is_file();
            if !made && !plain(&path, depth + 1, stale, cancel, newest) {
                return false;
            }
        } else if m.is_file() && !noisy_file(&name) {
            let Ok(at) = m.modified() else { return false };
            if age(at) < stale {
                return false;
            }
            *newest = (*newest).max(Some(at));
        }
    }
    true
}
