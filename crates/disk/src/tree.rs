//! Resultado de uma varredura, pronto para a tela: pastas com tamanho somado e os maiores arquivos.
use crate::nt;
use crate::remove::{FileKey, key};
use crate::walk::{self, Stats};
use crate::{elevate, mft, wire};
use std::cmp::Reverse;
use std::io;
use std::os::windows::io::AsHandle;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use windows_sys::Win32::Storage::FileSystem::*;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Walk,
    Mft,
}

/// `physical` conta cada hard link uma vez; `logical` é o que o Explorer mostra.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Folder {
    pub parent: Option<u32>,
    pub name: Box<str>,
    pub physical: u64,
    pub logical: u64,
    pub files: u64,
    /// Subpastas diretas, da maior para a menor.
    pub children: Vec<u32>,
}
impl Folder {
    pub(crate) fn new(parent: Option<u32>, name: &[u16]) -> Self {
        let name = String::from_utf16_lossy(name).into();
        Self {
            parent,
            name,
            physical: 0,
            logical: 0,
            files: 0,
            children: vec![],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BigFile {
    pub folder: u32,
    pub name: Box<str>,
    pub physical: u64,
    pub logical: u64,
}
pub(crate) const BIG_FROM: u64 = 1 << 20;
pub(crate) const BIG_MAX: usize = 2000;
impl BigFile {
    /// Guarda se for grande. A lista é podada de tempos em tempos, então pode passar um pouco de `BIG_MAX`.
    pub(crate) fn keep(
        list: &mut Vec<Self>,
        folder: u32,
        name: &[u16],
        physical: u64,
        logical: u64,
    ) {
        if physical < BIG_FROM {
            return;
        }
        list.push(Self {
            folder,
            name: String::from_utf16_lossy(name).into(),
            physical,
            logical,
        });
        if list.len() >= 2 * BIG_MAX {
            largest(list);
        }
    }
}
fn largest(list: &mut Vec<BigFile>) {
    list.sort_unstable_by_key(|b| Reverse(b.physical));
    list.truncate(BIG_MAX);
}

#[derive(Clone, Debug)]
pub struct Tree {
    pub root: PathBuf,
    /// O índice 0 é a raiz.
    pub folders: Vec<Folder>,
    /// Arquivos de 1 MiB ou mais no disco, do maior para o menor (no máximo 2000).
    pub big: Vec<BigFile>,
    /// Pastas que não puderam ser lidas.
    pub unread: u64,
    pub mode: Mode,
}

impl Tree {
    pub fn path(&self, id: u32) -> PathBuf {
        let mut names = vec![];
        let mut at = id;
        while let Some(up) = self.folders[at as usize].parent {
            names.push(&*self.folders[at as usize].name);
            at = up;
        }
        names.iter().rev().fold(self.root.clone(), |p, n| p.join(n))
    }
}

/// O que uma varredura junta: cada pasta só com os próprios arquivos, e o pai sempre antes do filho.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Raw {
    pub folders: Vec<Folder>,
    pub big: Vec<BigFile>,
    pub unread: u64,
}
impl Raw {
    pub fn finish(self, root: PathBuf, mode: Mode) -> Tree {
        let Raw {
            mut folders,
            mut big,
            unread,
        } = self;
        for i in (1..folders.len()).rev() {
            let (own, rest) = (&folders[i], folders[i].parent.unwrap_or(0) as usize);
            let (physical, logical, files) = (own.physical, own.logical, own.files);
            let up = &mut folders[rest];
            up.physical = up.physical.saturating_add(physical);
            up.logical = up.logical.saturating_add(logical);
            up.files = up.files.saturating_add(files);
            up.children.push(i as u32);
        }
        let size: Vec<u64> = folders.iter().map(|f| f.physical).collect();
        for f in &mut folders {
            f.children
                .sort_unstable_by_key(|&c| (Reverse(size[c as usize]), c));
            f.children.shrink_to_fit();
        }
        largest(&mut big);
        Tree {
            root,
            folders,
            big,
            unread,
            mode,
        }
    }
}

/// Uma pasta ou um arquivo, medido para limpeza.
#[derive(Clone, Copy, Debug, Default)]
pub struct Measure {
    pub physical: u64,
    pub logical: u64,
    pub files: u64,
    /// O que volta de verdade ao apagar (arquivos sem outro hard link fora daqui). `None` = caro demais para saber.
    pub reclaimable: Option<u64>,
    /// Modificação mais recente, FILETIME.
    pub newest: i64,
    /// Última mudança na própria pasta ou arquivo, FILETIME: mover ou trocar o nome conta, ao contrário das outras datas.
    pub changed: i64,
    /// Pastas que não puderam ser lidas: com alguma, `newest` pode estar faltando.
    pub unread: u64,
    pub key: Option<FileKey>,
}

/// Varredura comum, sem administrador. Cancelada, dá `ErrorKind::Interrupted`.
pub fn walk_tree(root: &Path, cancel: &AtomicBool, progress: &Stats) -> io::Result<Tree> {
    let h = nt::open_path(root, FILE_READ_ATTRIBUTES, nt::SHARE_ALL, 0)?;
    Ok(walk::scan(h, false, cancel, progress)?
        .raw
        .finish(root.into(), Mode::Walk))
}

/// Varredura turbo pelo ajudante elevado. `None` = a pessoa recusou a permissão.
/// Exige que `main` comece por `elevate::run_helper_if_asked`.
pub fn turbo_tree(
    drive: char,
    hwnd: isize,
    cancel: &AtomicBool,
    progress: &Stats,
) -> io::Result<Option<Tree>> {
    mft::volume_data(drive)?; // se não é NTFS, falha antes de pedir permissão
    let Some(pipe) = elevate::start_helper(drive, hwnd)? else {
        return Ok(None);
    };
    let raw = wire::read(&mut io::BufReader::new(pipe), progress, cancel)?;
    Ok(Some(raw.finish(format!("{drive}:\\").into(), Mode::Mft)))
}

/// Mede uma pasta ou um arquivo. Com `links`, também calcula `reclaimable` (uma consulta por arquivo).
/// Um link (junction, symlink) mede zero: apagá-lo não libera nada. Cancelada, dá `ErrorKind::Interrupted`.
pub fn measure(path: &Path, links: bool, cancel: &AtomicBool) -> io::Result<Measure> {
    let h = nt::open_path(
        path,
        FILE_READ_ATTRIBUTES,
        nt::SHARE_ALL,
        FILE_FLAG_OPEN_REPARSE_POINT,
    )?;
    let key = key(h.as_handle()).ok();
    let t: FILE_ATTRIBUTE_TAG_INFO = nt::info(h.as_handle(), FileAttributeTagInfo)?;
    if t.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 && nt::is_name_surrogate(t.ReparseTag) {
        return Ok(Measure {
            reclaimable: Some(0),
            key,
            ..Default::default()
        });
    }
    let b: FILE_BASIC_INFO = nt::info(h.as_handle(), FileBasicInfo)?;
    if t.FileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
        let (s, physical) = nt::file_size(h.as_handle(), t.FileAttributes)?;
        let reclaimable = Some(if s.NumberOfLinks == 1 { physical } else { 0 });
        return Ok(Measure {
            physical,
            logical: s.EndOfFile as u64,
            files: 1,
            reclaimable,
            newest: b.LastWriteTime,
            changed: b.ChangeTime,
            unread: 0,
            key,
        });
    }
    let s = walk::scan(h, links, cancel, &Stats::default())?;
    let mut m = Measure {
        reclaimable: s.reclaimable,
        newest: s.newest,
        changed: b.ChangeTime,
        unread: s.raw.unread,
        key,
        ..Default::default()
    };
    for f in &s.raw.folders {
        m.physical += f.physical;
        m.logical += f.logical;
        m.files += f.files;
    }
    Ok(m)
}
