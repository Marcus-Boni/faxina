use crate::entry::{Entry, Meter};
use crate::env::Env;
use crate::guard::Guard;
use crate::measure::{self, DRIVE_FIXED, wide};
use crate::model::*;
use crate::projects::Unit;
use crate::{catalog, clean as cleaning, docker, packages, projects, unused};
use faxina_disk::lock::{programs, without_asker};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::channel;
use windows_sys::Win32::Storage::FileSystem::{
    GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
};

/// Medidas ao mesmo tempo. Cada uma já usa vários núcleos.
const WORKERS: usize = 4;

/// Discos fixos, o do sistema primeiro.
pub fn volumes() -> Vec<Volume> {
    let system = std::env::var("SystemDrive")
        .ok()
        .and_then(|s| s.chars().next())
        .unwrap_or('C');
    // SAFETY: sem argumentos.
    let mask = unsafe { GetLogicalDrives() };
    measure_drives(mask, system, fixed_drive, measure::space)
}

fn fixed_drive(root: &Path) -> Option<(String, bool)> {
    let (name, mut label, mut fs) = (wide(root), [0u16; 64], [0u16; 32]);
    let nil = std::ptr::null_mut;
    // SAFETY: `name` termina em zero; cada destino vai com o próprio tamanho.
    let ok = unsafe {
        let (l, f) = (label.as_mut_ptr(), fs.as_mut_ptr());
        GetDriveTypeW(name.as_ptr()) == DRIVE_FIXED
            && GetVolumeInformationW(name.as_ptr(), l, 64, nil(), nil(), nil(), f, 32) != 0
    };
    let text = |b: &[u16]| {
        let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        String::from_utf16_lossy(&b[..end])
    };
    ok.then(|| (text(&label), text(&fs) == "NTFS"))
}

fn measure_drives(
    mask: u32,
    system: char,
    identify: impl Fn(&Path) -> Option<(String, bool)>,
    space: impl Fn(&Path) -> (u64, u64),
) -> Vec<Volume> {
    let mut out: Vec<Volume> = ('A'..='Z')
        .enumerate()
        .filter(|(i, _)| mask >> i & 1 == 1)
        .filter_map(|(_, letter)| {
            let root = PathBuf::from(format!(r"{letter}:\"));
            // Consultar o espaço de uma unidade de rede desconectada pode demorar minutos.
            let (label, ntfs) = identify(&root)?;
            let (free, total) = space(&root);
            Some(Volume {
                letter,
                label,
                total,
                free,
                ntfs,
            })
        })
        .collect();
    out.sort_by_key(|v| !v.letter.eq_ignore_ascii_case(&system));
    out
}

#[test]
fn a_disconnected_network_drive_is_never_measured() {
    let drives = measure_drives(
        (1 << 2) | (1 << 3) | (1 << 25),
        'D',
        |root| (root != Path::new(r"Z:\")).then(|| ("SSD".to_owned(), true)),
        |root| {
            assert_ne!(root, Path::new(r"Z:\"));
            (17, 42)
        },
    );
    assert_eq!(drives.iter().map(|v| v.letter).collect::<String>(), "DC");
    assert_eq!((drives[0].free, drives[0].total), (17, 42));
}

/// Procura e mede tudo que pode ser limpo. Só lê. Bloqueia; rode fora da thread da tela.
pub fn analyze(cfg: &Config, cancel: &Cancel, emit: &(dyn Fn(AnalyzeEvent) + Sync)) {
    if let Some(env) = Env::real() {
        analyze_in(&env, cfg, true, cancel, emit);
    }
}

/// Só os projetos: o resto não depende das pastas nem do tempo parado, e as medidas dele continuam valendo.
pub fn analyze_projects(cfg: &Config, cancel: &Cancel, emit: &(dyn Fn(AnalyzeEvent) + Sync)) {
    if let Some(env) = Env::real() {
        analyze_in(&env, cfg, false, cancel, emit);
    }
}

/// Refaz as contas dos itens escolhidos e lista exatamente o que será feito, na ordem certa. Só lê.
pub fn simulate(cfg: &Config, items: &[Item], cancel: &Cancel) -> Plan {
    let nothing = Plan {
        steps: vec![],
        estimate: 0,
    };
    Env::real().map_or(nothing, |env| simulate_in(&env, cfg, items, cancel))
}

/// Executa o plano. Cada alvo é conferido de novo no instante de apagar.
pub fn clean(
    cfg: &Config,
    plan: Plan,
    cancel: &Cancel,
    emit: &(dyn Fn(CleanEvent) + Sync),
) -> Report {
    Env::real().map_or_else(Report::default, |env| {
        cleaning::run(&env, cfg, plan, cancel, emit)
    })
}

enum Job {
    Measure(Box<Entry>),
    // Estes precisam rodar um programa ou medir para saber se existem.
    Temp,
    Docker,
    Pnpm,
    Project(Unit),
    /// Só o que não toca nestes caminhos.
    Unused(Vec<PathBuf>),
}

pub(crate) fn analyze_in(
    env: &Env,
    cfg: &Config,
    everything: bool,
    cancel: &Cancel,
    emit: &(dyn Fn(AnalyzeEvent) + Sync),
) {
    // Uma análise nova mede tudo de novo; a simulação que vier depois aproveita.
    if everything {
        env.measured.lock().unwrap().clear();
    }
    let guard = Guard::new(env, cfg);
    let limits = projects::Limits::new(cfg);
    let (done, total) = (AtomicU32::new(0), AtomicU32::new(0));
    let (tx, rx) = channel::<Job>();
    let rx = Mutex::new(rx);
    let stop = || cancel.load(Relaxed);
    let progress = || {
        emit(AnalyzeEvent::Progress {
            done: done.load(Relaxed),
            total: total.load(Relaxed),
        })
    };
    let show = |e: &Entry| {
        if !stop() {
            emit(AnalyzeEvent::Item(Box::new(e.item.clone())));
        }
    };
    // Mostra já, sem tamanho. Falso = proibido ou pequeno demais.
    let announce = |e: &mut Entry| {
        if !guard.admit(e) {
            return false;
        }
        e.settle(env);
        let keep = match e.meter {
            Meter::Fixed(Size::Unknown) => true,
            Meter::Fixed(size) => {
                e.resize();
                size.bytes() >= measure::MIN
            }
            _ => measure::worth_showing(&e.what),
        };
        if keep {
            show(e);
        }
        keep
    };
    let finish = |mut e: Entry| {
        e.measure(&env.measured, cancel);
        show(&e);
    };
    let found = |mut entries: Vec<Entry>| {
        entries.retain_mut(|e| !stop() && announce(e));
        entries.into_iter().for_each(finish);
    };
    std::thread::scope(|s| {
        for _ in 0..WORKERS {
            s.spawn(|| {
                loop {
                    let Ok(job) = rx.lock().unwrap().recv() else {
                        break;
                    };
                    match job {
                        _ if stop() => {}
                        Job::Measure(e) => finish(*e),
                        Job::Temp => found(catalog::temp(env, cancel)),
                        Job::Docker => found(docker::prune(env, cancel).into_iter().collect()),
                        Job::Pnpm => found(packages::pnpm(env, cancel)),
                        Job::Unused(taken) => found(unused::all(env, &taken, cancel)),
                        Job::Project(unit) => found(projects::entries(env, &limits, unit, cancel)),
                    }
                    done.fetch_add(1, Relaxed);
                    progress();
                }
            });
        }
        let send = |job| {
            total.fetch_add(1, Relaxed);
            _ = tx.send(job);
        };
        use Group::*;
        let mut groups = vec![Packages, Editors, Browsers, System, Ai, Containers, Mobile];
        if everything {
            [Job::Temp, Job::Docker, Job::Pnpm]
                .into_iter()
                .for_each(send);
        } else {
            groups.clear();
        }
        let ready = Mutex::new(vec![]);
        std::thread::scope(|s| {
            for g in groups {
                let (ready, announce) = (&ready, &announce);
                s.spawn(move || {
                    let mut entries = catalog::group(env, g, cancel);
                    entries.retain_mut(|e| !stop() && announce(e));
                    ready.lock().unwrap().extend(entries);
                });
            }
        });
        let ready = ready.into_inner().unwrap();
        let listed = ready.iter().flat_map(|e| &e.what);
        let taken = listed.chain(&cfg.protected).cloned().collect();
        // Costuma ter um milhão de arquivos: espera os outros caches, e os projetos usam os demais trabalhadores.
        let (slow, quick): (Vec<_>, Vec<_>) =
            ready.into_iter().partition(|e| e.item.id == "uv-all");
        let queue = |list: Vec<Entry>| {
            list.into_iter()
                .for_each(|e| send(Job::Measure(Box::new(e))))
        };
        queue(quick);
        queue(slow);
        // Demora e é só para olhar: não atrasa o que dá para limpar.
        if everything {
            send(Job::Unused(taken));
        }
        progress();
        for root in distinct(&cfg.project_roots) {
            projects::scan(&root, &limits, cancel, &mut |unit| send(Job::Project(unit)));
        }
        // Fecha a fila: é assim que os trabalhadores sabem que acabou.
        drop(tx);
    });
}

/// Uma raiz dentro de outra acharia os mesmos projetos duas vezes.
pub(crate) fn distinct(roots: &[PathBuf]) -> Vec<PathBuf> {
    let under = |p: &Path, of: &Path| lower(p).starts_with(lower(of));
    let covered = |i: usize, p: &Path| {
        roots
            .iter()
            .enumerate()
            .any(|(j, q)| j != i && under(p, q) && (j < i || !under(q, p)))
    };
    let kept = roots.iter().enumerate().filter(|(i, p)| !covered(*i, p));
    kept.map(|(_, p)| p.clone()).collect()
}

/// O Windows não distingue maiúsculas.
fn lower(p: &Path) -> PathBuf {
    p.to_string_lossy().to_lowercase().into()
}

pub(crate) fn simulate_in(env: &Env, cfg: &Config, items: &[Item], cancel: &Cancel) -> Plan {
    let (next, out, memo) = (
        AtomicUsize::new(0),
        Mutex::new(vec![]),
        catalog::Memo::default(),
    );
    // A limpeza pergunta de novo, sem este desconto.
    let open = without_asker(programs());
    std::thread::scope(|s| {
        for _ in 0..WORKERS {
            s.spawn(|| {
                while let Some(item) = items
                    .get(next.fetch_add(1, Relaxed))
                    .filter(|_| !cancel.load(Relaxed))
                {
                    let Some(mut e) = catalog::lookup(env, cfg, item, &memo, cancel) else {
                        continue;
                    };
                    e.measure(&env.measured, cancel);
                    out.lock().unwrap().push(e);
                }
            });
        }
    });
    if cancel.load(Relaxed) {
        return Plan {
            steps: vec![],
            estimate: 0,
        };
    }
    let mut entries = out.into_inner().unwrap();
    // Só agora: durante a leitura, o nosso próprio git apareceria usando a pasta do projeto.
    for e in &mut entries {
        e.spare_running(&open);
    }
    cleaning::remember(&entries);
    plan(entries)
}

/// Projetos antes do `pnpm store prune`, que só então vê os pacotes órfãos; a Lixeira por último.
fn rank(i: &Item) -> u32 {
    match &i.action {
        Action::Delete { .. } => 0,
        Action::Command { .. } if i.id.starts_with("pnpm:") => 2,
        Action::Command { .. } => 1,
        Action::RecycleBin { .. } | Action::Guide(_) => 3,
    }
}

pub(crate) fn plan(mut entries: Vec<Entry>) -> Plan {
    entries.retain(|e| !matches!(e.item.action, Action::Guide(_)));
    entries.sort_by(|a, b| {
        rank(&a.item)
            .cmp(&rank(&b.item))
            .then_with(|| a.item.id.cmp(&b.item.id))
    });
    // Uma pasta dentro de outra já escolhida sai com ela: contar as duas prometeria o mesmo espaço duas vezes.
    let all: HashSet<PathBuf> = entries
        .iter()
        .flat_map(|e| &e.what)
        .map(|p| lower(p))
        .collect();
    let mut seen = HashSet::new();
    entries.retain_mut(|e| {
        let had = e.what.len();
        e.keep(|p| {
            let p = lower(p);
            !p.ancestors().skip(1).any(|up| all.contains(up)) && seen.insert(p)
        });
        if e.what.len() < had {
            e.resize();
        }
        had == 0 || !e.what.is_empty()
    });
    let prunes_pnpm = entries.iter().any(|e| e.item.id.starts_with("pnpm:"));
    let steps: Vec<_> = entries.into_iter().map(|e| step(e, prunes_pnpm)).collect();
    Plan {
        estimate: steps.iter().map(|s| s.gain).sum(),
        steps,
    }
}

fn step(e: Entry, prunes_pnpm: bool) -> PlanStep {
    let lines = match &e.item.action {
        Action::Delete { paths } => {
            let returns = |m: &faxina_disk::tree::Measure| match e.meter {
                Meter::Links => m.reclaimable.unwrap_or(m.physical),
                _ => m.physical,
            };
            let line = |(p, m): (&PathBuf, _)| PlanLine {
                what: p.display().to_string(),
                bytes: Some(returns(m)),
            };
            paths.iter().zip(&e.parts).map(line).collect()
        }
        Action::Command { exe, args } => [PlanLine {
            what: {
                let set = e.set.as_ref();
                let set = set.map_or(String::new(), |(k, v)| format!("{k}={} ", v.display()));
                format!("{set}\"{}\" {}", exe.display(), args.join(" "))
            },
            bytes: (e.item.size != Size::Unknown).then(|| e.item.size.bytes()),
        }]
        .into_iter()
        .chain(e.gone.iter().map(|what| PlanLine {
            what: what.clone(),
            bytes: None,
        }))
        .collect(),
        Action::RecycleBin { drive } => vec![PlanLine {
            what: format!(r"{drive}:\$Recycle.Bin"),
            bytes: Some(e.item.size.bytes()),
        }],
        Action::Guide(_) => vec![],
    };
    let waits = e.item.blocked.is_some() || !e.item.close_first.is_empty() || !e.busy.is_empty();
    let open = e.item.close_first.join(", ");
    let warning = if e.item.blocked.is_some() {
        e.item.blocked.clone()
    } else if !open.is_empty() {
        Some(Text {
            pt: format!("Feche antes: {open}. Com isso aberto, este passo não será feito.").into(),
            en: format!("Close first: {open}. While it is open, this step is skipped.").into(),
        })
    } else if !e.busy.is_empty() {
        let by = e.busy.join(", ");
        Some(Text {
            pt: format!("Em uso agora por {by}. O que está em uso fica como está.").into(),
            en: format!("In use now by {by}. Whatever is in use stays as it is.").into(),
        })
    } else if e.item.id.starts_with("node_modules:") && e.item.note.is_some() && !prunes_pnpm {
        Some(Text::new(
            "A maior parte só volta se você limpar também os pacotes sem uso do pnpm.",
            "Most of it only returns if you also clean unused pnpm packages.",
        ))
    } else if !e.watch.is_empty() || e.item.group == Group::Containers {
        // O comando mexe em mais do que conta, ou o espaço não volta para o Windows.
        e.item.note.clone()
    } else {
        None
    };
    PlanStep {
        gain: e.sure(),
        item: e.item,
        lines,
        warning,
        waits,
    }
}
