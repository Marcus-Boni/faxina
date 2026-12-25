//! Medidas, idades e listagens usadas pelo catálogo.
use crate::guard::is_leftover;
use faxina_disk::remove::key_of;
use faxina_disk::tree::{self, Measure};
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW};

/// Menos que isso não vale o espaço na tela.
pub(crate) const MIN: u64 = 10_000_000;
pub(crate) const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// A última vez que alguém mexeu aqui. Conta a criação da própria pasta: quem acabou de extrair
/// um zip tem arquivos com data antiga, mas está usando agora. Quem moveu uma pasta para cá, também.
fn touched(path: &Path, m: &Measure) -> io::Result<SystemTime> {
    if m.unread > 0 {
        return Err(io::ErrorKind::PermissionDenied.into()); // o mais novo pode estar onde não deu para olhar
    }
    let meta = fs::symlink_metadata(path)?;
    // FILETIME: passos de 100 ns desde 1601.
    let newest = Duration::from_micros(m.newest.max(m.changed).max(0) as u64 / 10);
    let newest = UNIX_EPOCH + newest.saturating_sub(Duration::from_secs(11_644_473_600));
    Ok(newest.max(meta.created()?).max(meta.modified()?))
}

/// Destes, os que ninguém toca há mais de `min`, já medidos agora. A sobra de uma limpeza interrompida não espera.
pub(crate) fn idle(
    paths: Vec<PathBuf>,
    min: Duration,
    links: bool,
    cancel: &AtomicBool,
) -> Vec<(PathBuf, Measure)> {
    let one = |p: PathBuf| {
        let m = tree::measure(&p, links, cancel).ok()?;
        let left = is_leftover(&p.file_name()?.to_string_lossy());
        (left || age(touched(&p, &m).ok()?) > min).then_some((p, m))
    };
    paths.into_iter().filter_map(one).collect()
}

/// O que a última análise mediu, para a simulação não esperar tudo outra vez. `true` = com contagem de links.
pub(crate) type Measured = Mutex<HashMap<(PathBuf, bool), (Instant, Measure)>>;

/// Mede, ou repete a medida de há pouco se a pasta ainda é a mesma. Só para mostrar tamanho: nada que decida o que
/// pode ser apagado passa por aqui.
pub(crate) fn sized(
    path: &Path,
    links: bool,
    seen: &Measured,
    cancel: &AtomicBool,
) -> io::Result<Measure> {
    let id = (path.to_path_buf(), links);
    let known = seen.lock().unwrap().get(&id).copied();
    if let Some((at, m)) = known
        && at.elapsed() < Duration::from_secs(10 * 60)
        && m.key.is_some()
        && key_of(path).ok() == m.key
    {
        return Ok(m);
    }
    let m = tree::measure(path, links, cancel)?;
    seen.lock().unwrap().insert(id, (Instant::now(), m));
    Ok(m)
}

/// Data no futuro (relógio mexido) conta como agora.
pub(crate) fn age(t: SystemTime) -> Duration {
    SystemTime::now().duration_since(t).unwrap_or_default()
}

/// Pasta ou arquivo de verdade, nunca um atalho para outro lugar.
pub(crate) fn exists(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| !m.is_symlink())
}

/// Sumiu mesmo? Só com certeza: disco fixo presente, e nenhum atalho no caminho para o que não está montado.
/// Pasta de rede, pendrive e disco externo desligado não provam nada.
pub(crate) fn gone(path: &Path, home: &Path) -> bool {
    // `C:\` de um caminho comum ou real; nada para servidor de rede.
    let drive = |p: &Path| -> Option<String> {
        let text = p.to_string_lossy().to_lowercase().replace('/', r"\");
        let root = text.trim_start_matches(r"\\?\").get(..3)?.to_owned();
        root.ends_with(r":\").then_some(root)
    };
    // SAFETY: o texto termina em zero.
    let fixed = |d: &String| unsafe { GetDriveTypeW(wide(Path::new(d)).as_ptr()) } == DRIVE_FIXED;
    if !drive(path).is_some_and(|d| fixed(&d)) {
        return false;
    }
    for up in path.ancestors() {
        match fs::symlink_metadata(up) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Ok(_) if up != path => {
                // Num disco que não é o do perfil, faltar até a primeira pasta sugere que a letra é de outro disco.
                return up.canonicalize().is_ok_and(|real| {
                    let d = drive(&real);
                    d.as_ref().is_some_and(fixed) && (real.parent().is_some() || d == drive(home))
                });
            }
            _ => return false,
        }
    }
    false
}
pub(crate) const DRIVE_FIXED: u32 = 3;

/// O que há numa pasta de cache. Se ela for um atalho, o que há lá é de outro lugar, e não se oferece.
pub(crate) fn inside(dir: &Path) -> Vec<PathBuf> {
    if exists(dir) { children(dir) } else { vec![] }
}
pub(crate) fn children(dir: &Path) -> Vec<PathBuf> {
    list(dir, |t| !t.is_symlink())
}
pub(crate) fn subdirs(dir: &Path) -> Vec<PathBuf> {
    list(dir, |t| t.is_dir())
}
fn list(dir: &Path, want: fn(&fs::FileType) -> bool) -> Vec<PathBuf> {
    let Ok(list) = fs::read_dir(dir) else {
        return vec![];
    };
    list.flatten()
        .filter(|e| e.file_type().is_ok_and(|t| want(&t)))
        .map(|e| e.path())
        .collect()
}

/// Para de contar assim que passa do mínimo, por isso é rápido mesmo em pasta enorme.
pub(crate) fn worth_showing(paths: &[PathBuf]) -> bool {
    let (mut todo, mut sum) = (paths.to_vec(), 0);
    while let Some(p) = todo.pop() {
        match fs::symlink_metadata(&p) {
            Ok(m) if m.is_dir() => todo.extend(children(&p)),
            // Nenhum arquivo ocupa menos que um bloco: milhares de pequenos também decidem logo.
            Ok(m) => sum += m.len().max(4096),
            Err(_) => {}
        }
        if sum >= MIN {
            return true;
        }
    }
    false
}

pub(crate) fn wide(s: &Path) -> Vec<u16> {
    std::os::windows::ffi::OsStrExt::encode_wide(s.as_os_str())
        .chain([0])
        .collect()
}

/// (livre, total) do disco onde a pasta está.
pub(crate) fn space(dir: &Path) -> (u64, u64) {
    let (mut free, mut total, name) = (0, 0, wide(dir));
    // SAFETY: nome terminado em zero; os destinos vivem durante a chamada.
    unsafe {
        GetDiskFreeSpaceExW(name.as_ptr(), std::ptr::null_mut(), &mut total, &mut free);
    }
    (free, total)
}
