//! Pastas de programas em que nada muda há meses. Só aviso: o Faxina não sabe o que há nelas.
use crate::entry::Entry;
use crate::env::Env;
use crate::measure::{DAY, age, subdirs};
use crate::model::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, SystemTime};

const QUIET: Duration = Duration::from_secs(90 * DAY.as_secs());
/// Abaixo disto, o trabalho de conferir não compensa.
const WORTH: u64 = 100 << 20;
/// Guardam um programa em cada pasta.
const VENDORS: [&str; 2] = ["google", "jetbrains"];
/// Lugares do Windows, de programas instalados e do que outro item do catálogo já trata.
const NOT: [&str; 14] = [
    "android",
    "claude-data",
    "dev.faxina.app",
    "docker",
    "microsoft",
    "npm",
    "package cache",
    "packages",
    "pnpm",
    "pnpm-cache",
    "pnpm-state",
    "programs",
    "temp",
    "uv",
];

/// Menos o que toca em `taken`: o que a pessoa protegeu e o que já está na lista.
pub(crate) fn all(env: &Env, taken: &[PathBuf], cancel: &AtomicBool) -> Vec<Entry> {
    let low = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    let taken: Vec<PathBuf> = taken.iter().map(|p| low(p)).collect();
    let name = |p: &Path| {
        p.file_name()
            .map_or(String::new(), |n| n.to_string_lossy().into_owned())
    };
    let bases = [
        ("local", env.local.clone()),
        ("roaming", env.roaming.clone()),
        ("low", env.local.with_file_name("LocalLow")),
    ];
    let mut out = vec![];
    for (base, dir) in bases {
        let (vendors, mut found): (Vec<_>, Vec<_>) = subdirs(&dir)
            .into_iter()
            .partition(|p| VENDORS.contains(&&*name(p).to_lowercase()));
        found.extend(vendors.iter().flat_map(|v| subdirs(v)));
        for p in found {
            let (n, at) = (name(&p).to_lowercase(), low(&p));
            let skip = NOT.contains(&&*n)
                || n.ends_with("-updater")
                || crate::guard::is_cloud(&n)
                || taken
                    .iter()
                    .any(|t| t.starts_with(&at) || at.starts_with(t));
            if skip {
                continue;
            }
            if let Some(days) = quiet(&p, cancel) {
                // Com a pasta do fabricante: `Google\X` e `X` são duas.
                let inside = low(p.strip_prefix(&dir).unwrap_or(&p));
                let id = format!("unused:{base}:{}", inside.display());
                out.push(entry(id, name(&p), p, days));
            }
        }
    }
    out
}

fn entry(id: String, name: String, path: PathBuf, days: u32) -> Entry {
    let mut e = Entry::new(
        id,
        Text::same(name),
        Group::Unused,
        Risk::Loss,
        Text::new(
            "Pode guardar jogos salvos, projetos ou ajustes. Confira antes de apagar.",
            "It may hold saved games, projects or settings. Check before deleting.",
        ),
    );
    e.item.action = Action::Guide(Text::new(
        "Nenhum arquivo daqui muda há muito tempo, mas o programa ainda pode estar em uso. O Faxina não apaga esta pasta, porque não sabe o que há nela. Se você não usa mais o programa, desinstale-o em Configurações > Aplicativos. Se já desinstalou, abra a pasta e veja o que ficou.",
        "No file here has changed in a long time, but the program may still be in use. Faxina does not delete this folder, because it can't tell what is in it. If you no longer use the program, uninstall it in Settings > Apps. If you already did, open the folder and see what was left.",
    ));
    e.item.idle_days = Some(days);
    e.what = vec![path];
    e
}

/// Dias desde a última mudança, se a pasta é grande e está quieta. Para no primeiro arquivo recente, por isso é
/// rápido nos programas em uso. O que não abre pode ser recente.
fn quiet(dir: &Path, cancel: &AtomicBool) -> Option<u32> {
    let (mut todo, mut bytes, mut newest) = (vec![dir.to_path_buf()], 0, SystemTime::UNIX_EPOCH);
    while let Some(d) = todo.pop() {
        for e in fs::read_dir(d).ok()? {
            let e = e.ok()?;
            let m = e.metadata().ok()?;
            // A criação conta: quem acabou de instalar tem arquivos com data antiga.
            newest = newest.max(m.modified().ok()?).max(m.created().ok()?);
            if cancel.load(Relaxed) || age(newest) < QUIET {
                return None;
            }
            if m.is_dir() {
                todo.push(e.path());
            } else {
                bytes += m.len();
            }
        }
    }
    (bytes >= WORTH).then(|| (age(newest).as_secs() / DAY.as_secs()) as u32)
}
