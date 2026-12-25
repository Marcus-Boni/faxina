//! Onde procurar projetos: as pastas desta máquina que guardam algum.
use crate::env::Env;
use crate::measure::{exists, subdirs};
use crate::projects::{MARKS, SKIP, installed, tagged};
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Pastas desta máquina que guardam projetos, para a primeira vez que o app abre.
pub fn default_project_roots() -> Vec<PathBuf> {
    let Some(env) = Env::real() else {
        return vec![];
    };
    let drives = crate::engine::volumes()
        .into_iter()
        .map(|v| PathBuf::from(format!(r"{}:\", v.letter)));
    detect(&env, drives.collect())
}

/// Procura nas pastas do perfil, de Documentos, da Área de Trabalho e da raiz dos discos.
pub(crate) fn detect(env: &Env, drives: Vec<PathBuf>) -> Vec<PathBuf> {
    // Lugares de programas, de sistema e de mídia.
    const NOT: &[&str] = &[
        "$recycle.bin",
        "$winreagent",
        "anaconda3",
        "appdata",
        "flutter",
        "go",
        "miniconda3",
        "msocache",
        "perflogs",
        "program files",
        "program files (x86)",
        "programdata",
        "recovery",
        "scoop",
        "system volume information",
        "users",
        "windows",
        "windows.old",
    ];
    let low = |p: &Path| p.to_string_lossy().to_lowercase();
    // Mídia e nuvem não guardam código que se possa apagar; Documentos costuma ter uma pasta dele.
    let media = ["onedrive", "downloads", "music", "pictures", "videos"];
    let personal = env
        .personal
        .iter()
        .filter(|p| !media.iter().any(|m| low(p).contains(m)));
    let bases = [&env.home]
        .into_iter()
        .chain(personal)
        .cloned()
        .chain(drives);
    let mut out: Vec<PathBuf> = vec![];
    for dir in bases.flat_map(|b| subdirs(&b)) {
        let name = low(Path::new(dir.file_name().unwrap_or_default()));
        let skip = name.starts_with(['.', '$'])
            || crate::guard::is_cloud(&name)
            || NOT.contains(&&*name)
            || env.personal.contains(&dir)
            || out.contains(&dir);
        if !skip && holds_project(&dir) {
            out.push(dir);
        }
    }
    out
}

/// Há um projeto até quatro níveis abaixo?
fn holds_project(dir: &Path) -> bool {
    // Pasta com a etiqueta de cache é saída de compilação, não projeto.
    let open = |p: &Path| {
        let name = p.file_name().and_then(OsStr::to_str);
        name.is_some_and(|n| !n.starts_with('.') && !SKIP.contains(&n))
            && !tagged(p)
            && !installed(p)
    };
    holds(dir, 4, &MARKS, &open).unwrap_or(false)
}

/// Alguma destas marcas até `depth` níveis abaixo? Por largura e com teto de pastas; `None` = havia mais do que o teto.
pub(crate) fn holds(
    dir: &Path,
    depth: u32,
    marks: &[&str],
    open: &dyn Fn(&Path) -> bool,
) -> Option<bool> {
    let mut todo = VecDeque::from([(dir.to_path_buf(), 0)]);
    for _ in 0..1500 {
        let Some((d, at)) = todo.pop_front() else {
            return Some(false);
        };
        if marks.iter().any(|f| exists(&d.join(f))) {
            return Some(true);
        }
        if at < depth {
            let subs = subdirs(&d).into_iter().filter(|p| open(p));
            todo.extend(subs.map(|p| (p, at + 1)));
        }
    }
    None
}
