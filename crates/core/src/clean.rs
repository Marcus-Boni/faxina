//! A limpeza: um passo por vez, conferindo tudo de novo no instante de apagar.
use crate::catalog;
use crate::docker;
use crate::entry::{Entry, Meter, in_use, letter};
use crate::env::Env;
use crate::guard::{Guard, is_leftover};
use crate::measure::{self, children, exists};
use crate::model::*;
use crate::tools::{self, Fail};
use faxina_disk::lock::{Program, programs, who_holds};
use faxina_disk::remove::{Error, FileKey, Refused, Why};
use faxina_disk::tree;
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// Qual pasta a simulação mediu em cada caminho. Outra com o mesmo nome não foi mostrada, e não sai.
static SHOWN: Mutex<BTreeMap<PathBuf, FileKey>> = Mutex::new(BTreeMap::new());
/// O mesmo para o que não tem pasta: o comando inteiro, e a Lixeira com os bytes e os itens que tinha.
pub(crate) static ASKED: Mutex<Vec<(Action, Trash)>> = Mutex::new(vec![]);
pub(crate) type Trash = (u64, i64);

const CHANGED: Text = Text::new(
    "Mudou desde a simulação, ou não pode ser apagado. Ficou como estava.",
    "Changed since the simulation, or can't be deleted. Left as it was.",
);
const IN_USE: Text = Text::new("Em uso por outro programa.", "In use by another program.");
const DENIED: Text = Text::new(
    "Em uso ou sem permissão para apagar.",
    "In use, or no permission to delete.",
);
const CLOUD: Text = Text::new(
    "Está sincronizado com a nuvem e sumiria de lá também.",
    "It is synced to the cloud and would vanish there too.",
);

pub(crate) fn remember(entries: &[Entry]) {
    let seen = entries.iter().flat_map(|e| e.what.iter().zip(&e.parts));
    let seen = seen.filter_map(|(p, m)| Some((p.clone(), m.key?)));
    SHOWN.lock().unwrap().extend(seen);
    let mut asked = ASKED.lock().unwrap();
    for e in entries {
        let bin = match e.item.action {
            Action::Command { .. } => e.stamp(),
            Action::RecycleBin { drive } => catalog::trash(drive),
            _ => continue,
        };
        asked.retain(|a| a.0 != e.item.action);
        // Mudou entre medir e agora: o número na tela já não é o de verdade.
        if bin.0 == e.item.logical || !matches!(e.item.action, Action::RecycleBin { .. }) {
            asked.push((e.item.action.clone(), bin));
        }
    }
}

/// `bin` é a Lixeira de agora; para um comando, `Entry::stamp`.
pub(crate) fn was_shown(asked: &[(Action, Trash)], action: &Action, bin: Trash) -> bool {
    asked.iter().any(|a| a.0 == *action && a.1 == bin)
}

pub(crate) fn run(
    env: &Env,
    cfg: &Config,
    plan: Plan,
    cancel: &Cancel,
    emit: &(dyn Fn(CleanEvent) + Sync),
) -> Report {
    let free = |letter: char| measure::space(Path::new(&format!(r"{letter}:\"))).0;
    let mut touched: BTreeSet<char> = plan.steps.iter().filter_map(|s| s.item.disk).collect();
    if touched.is_empty() {
        touched.extend(letter(&env.home));
    }
    let disks = touched.into_iter().map(|letter| DiskChange {
        letter,
        before: free(letter),
        after: 0,
    });
    let mut report = Report {
        disks: disks.collect(),
        ..Default::default()
    };
    for (index, s) in plan.steps.into_iter().enumerate() {
        if cancel.load(Relaxed) {
            break;
        }
        emit(CleanEvent::Started { index });
        let freed = |bytes| emit(CleanEvent::Freed { index, bytes });
        let checking = || emit(CleanEvent::Checking);
        let result = step(env, cfg, &s.item, cancel, &freed, &checking);
        emit(CleanEvent::Finished {
            index,
            result: Box::new(result.clone()),
        });
        report.steps.push(result);
    }
    env.measured.lock().unwrap().clear();
    report.cancelled = cancel.load(Relaxed);
    for d in &mut report.disks {
        d.after = free(d.letter);
    }
    report
}

fn step(
    env: &Env,
    cfg: &Config,
    item: &Item,
    cancel: &Cancel,
    freed: &dyn Fn(u64),
    checking: &dyn Fn(),
) -> StepResult {
    let mut r = StepResult {
        id: item.id.clone(),
        name: item.name.clone(),
        ..Default::default()
    };
    let Some(fresh) = catalog::lookup(env, cfg, item, &Default::default(), cancel) else {
        r.error = Some(if cancel.load(Relaxed) {
            Fail::Cancelled.text()
        } else {
            CHANGED
        });
        return r;
    };
    // O do plano: tudo ali estava em uso e nada foi mostrado para apagar.
    if let Some(why) = fresh.item.blocked.as_ref().or(item.blocked.as_ref()) {
        r.error = Some(why.clone());
        return r;
    }
    if !fresh.item.close_first.is_empty() {
        let open = fresh.item.close_first.join(", ");
        r.error = Some(Text {
            pt: format!("Feche {open} e tente de novo.").into(),
            en: format!("Close {open} and try again.").into(),
        });
        return r;
    }
    // O programa fechou depois da simulação. Ela disse que este passo não seria feito, e a confirmação não o contou.
    if !item.close_first.is_empty() {
        let was = item.close_first.join(", ");
        r.error = Some(Text {
            pt: format!("Ficou de fora: {was} estava aberto na simulação. Tente de novo.").into(),
            en: format!("Left out: {was} was open during the preview. Try again.").into(),
        });
        return r;
    }
    match &item.action {
        Action::Delete { paths } if matches!(fresh.item.action, Action::Delete { .. }) => {
            let guard = Guard::new(env, cfg);
            let (mut open, mut at) = (programs(), Instant::now());
            for p in paths {
                if cancel.load(Relaxed) {
                    break;
                }
                // Perguntar de novo a cada arquivo custaria mais do que apagar.
                if at.elapsed() > Duration::from_secs(1) {
                    (open, at) = (programs(), Instant::now());
                }
                delete(&guard, &fresh, p, &open, cancel, freed, &mut r);
            }
            if cancel.load(Relaxed) && r.error.is_none() && paths.iter().any(|p| exists(p)) {
                r.error = Some(Fail::Cancelled.text());
            }
        }
        Action::Command { exe, args }
            if fresh.item.action == item.action
                && was_shown(&ASKED.lock().unwrap(), &item.action, fresh.stamp()) =>
        {
            let open = programs();
            let users = fresh.command_users(&open);
            if !users.is_empty() {
                r.error = Some(in_use(&users));
                return r;
            }
            // Vale o que saiu das pastas: o espaço livre do disco também muda por causa dos outros programas. O Docker não
            // tem pasta, e o que ele solta não volta para o Windows.
            let links = fresh.meter == Meter::Links;
            let used = |cancel: &AtomicBool| -> u64 {
                let folders = if fresh.watch.is_empty() {
                    &fresh.what
                } else {
                    &fresh.watch
                };
                let sizes = folders
                    .iter()
                    .filter_map(|p| tree::measure(p, links, cancel).ok());
                sizes
                    .map(|m| m.reclaimable.filter(|_| links).unwrap_or(m.physical))
                    .sum()
            };
            let before = used(cancel);
            match tools::run(env, exe, args, fresh.set.as_ref(), tools::CLEAN, cancel) {
                Ok(said) if fresh.item.group == Group::Containers => {
                    r.inside = docker::reclaimed(&said);
                }
                Ok(_) => {}
                Err(e @ (Fail::Timeout | Fail::Cancelled)) => {
                    let Text { pt, en } = e.text();
                    r.error = Some(Text {
                        pt: format!("{pt} Parte da limpeza pode já ter sido feita.").into(),
                        en: format!("{en} Part of the cleanup may already be done.").into(),
                    });
                }
                Err(e) => r.error = Some(e.text()),
            }
            checking();
            r.freed = before.saturating_sub(used(&AtomicBool::new(false)));
        }
        &Action::RecycleBin { drive }
            if fresh.item.action == item.action
                && was_shown(&ASKED.lock().unwrap(), &item.action, catalog::trash(drive)) =>
        {
            use windows_sys::Win32::UI::Shell::SHEmptyRecycleBinW;
            let before = catalog::trash(drive).0;
            let root = catalog::root(drive);
            // SAFETY: nulo = sem janela; o texto termina em zero. 7 = sem confirmar, sem progresso, sem som.
            unsafe { SHEmptyRecycleBinW(std::ptr::null_mut(), root.as_ptr(), 7) };
            r.freed = before.saturating_sub(catalog::trash(drive).0);
            if r.freed == 0 {
                r.error = Some(Text::new(
                    "O Windows não esvaziou a Lixeira.",
                    "Windows did not empty the Recycle Bin.",
                ));
            }
        }
        _ => r.error = Some(CHANGED),
    }
    freed(r.freed);
    r
}

pub(crate) fn delete(
    guard: &Guard,
    e: &Entry,
    path: &Path,
    open: &[Program],
    cancel: &AtomicBool,
    freed: &dyn Fn(u64),
    r: &mut StepResult,
) {
    if !exists(path) {
        return; // já não estava lá
    }
    let key = SHOWN.lock().unwrap().get(path).copied();
    // O catálogo de agora decide; o plano só escolhe entre o que ele oferece.
    let (true, Some(key)) = (e.what.iter().any(|p| p == path), key) else {
        return skip(r, path, CHANGED, vec![]);
    };
    if let Some(min) = e.min_age {
        let still = !measure::idle(vec![path.into()], min, false, cancel).is_empty();
        if cancel.load(Relaxed) {
            return;
        }
        if !still {
            return skip(r, path, CHANGED, vec![]);
        }
    }
    let users = e.users(path, open);
    if !users.is_empty() {
        return skip(r, path, IN_USE, users);
    }
    let mut target = match guard.open(e, path, key) {
        Ok(t) => t,
        Err(Error::Refused(why)) => return skip(r, path, refused(&why), vec![]),
        Err(Error::Io(err)) => return skip(r, path, failed(&err), who_holds(&sample(path))),
    };
    // Tudo ou nada: com arquivo aberto ou programa carregado lá dentro, a pasta volta inteira ao lugar.
    let left = path
        .file_name()
        .is_some_and(|n| is_leftover(&n.to_string_lossy()));
    if path.is_dir()
        && !left
        && let Err(err) = target.set_aside(cancel)
    {
        drop(target); // senão nós mesmos apareceríamos entre quem segura
        // Se o nome não voltou, a pessoa precisa saber onde a pasta ficou, mesmo tendo cancelado.
        if cancel.load(Relaxed) && exists(path) {
            return;
        }
        return skip(r, path, failed(&err), who_holds(&sample(path)));
    }
    let before = r.freed;
    let done = target.remove(cancel, &mut |bytes| freed(before + bytes));
    r.freed += done.freed;
    r.removed += done.removed;
    if let Some(left) = done.left.filter(|_| cancel.load(Relaxed)) {
        let left = left.display();
        r.error = Some(Text {
            pt: format!("Interrompido no meio: parte já foi apagada e o resto está em {left}. Analise de novo para terminar.").into(),
            en: format!("Stopped midway: part is already deleted and the rest is in {left}. Analyze again to finish.").into(),
        });
    }
    let busy = |w: &Why| matches!(w, Why::InUse | Why::Denied);
    let stuck: Vec<PathBuf> = done
        .skipped
        .iter()
        .filter(|s| busy(&s.1))
        .map(|s| s.0.clone())
        .collect();
    let held = if stuck.is_empty() {
        vec![]
    } else {
        who_holds(&stuck)
    };
    let unseen = done.skipped_total - done.skipped.len() as u64;
    for (p, why) in done.skipped {
        let text = match why {
            Why::InUse => IN_USE,
            Why::Denied => DENIED,
            Why::Cloud => CLOUD,
            Why::Other(code) => failed(&io::Error::from_raw_os_error(code)),
        };
        skip(r, &p, text, if busy(&why) { held.clone() } else { vec![] });
    }
    r.skipped_total += unseen;
}

fn skip(r: &mut StepResult, path: &Path, reason: Text, held_by: Vec<String>) {
    r.skipped_total += 1;
    if r.skipped.len() < 50 {
        r.skipped.push(Skipped {
            path: path.into(),
            reason,
            held_by,
        });
    }
}

fn refused(why: &Refused) -> Text {
    match why {
        Refused::Changed | Refused::NotADirectory => CHANGED,
        Refused::Link => Text::new(
            "É um atalho para outra pasta.",
            "It is a link to another folder.",
        ),
        Refused::Cloud => CLOUD,
        Refused::OutsideAllowed(_) | Refused::Protected(_) => Text::new(
            "Fica em um lugar que o Faxina nunca apaga.",
            "It is in a place Faxina never deletes.",
        ),
    }
}

fn failed(e: &io::Error) -> Text {
    match e.raw_os_error() {
        Some(32 | 33 | 1224) => IN_USE,
        _ if e.kind() == io::ErrorKind::PermissionDenied => DENIED,
        _ => Text {
            pt: format!("O Windows não deixou apagar: {e}").into(),
            en: format!("Windows refused to delete: {e}").into(),
        },
    }
}

/// A pasta e parte dos arquivos dela, para perguntar ao Windows quem os usa; programas e bibliotecas primeiro.
fn sample(path: &Path) -> Vec<PathBuf> {
    let (mut todo, mut files) = (vec![path.to_path_buf()], vec![]);
    while files.len() < 20_000
        && let Some(d) = todo.pop()
    {
        for p in children(&d) {
            if p.is_dir() {
                todo.push(p)
            } else {
                files.push(p)
            }
        }
    }
    let code = |p: &PathBuf| {
        let kinds = ["exe", "dll", "node", "pyd"];
        p.extension()
            .is_some_and(|x| kinds.iter().any(|k| x.eq_ignore_ascii_case(k)))
    };
    files.sort_by_key(|p| !code(p));
    files.truncate(400);
    files.push(path.into());
    files
}
