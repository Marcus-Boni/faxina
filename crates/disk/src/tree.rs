//! Resultado de uma varredura, pronto para a tela: pastas com tamanho somado e os maiores arquivos.
use crate::remove::FileKey;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::walk::Stats;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode { Walk, Mft }

/// `physical` conta cada hard link uma vez; `logical` é o que o Explorer mostra.
#[derive(Clone, Debug)]
pub struct Folder {
    pub parent: Option<u32>,
    pub name: Box<str>,
    pub physical: u64,
    pub logical: u64,
    pub files: u64,
    /// Subpastas diretas, da maior para a menor.
    pub children: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct BigFile { pub folder: u32, pub name: Box<str>, pub physical: u64, pub logical: u64 }

#[derive(Clone, Debug)]
pub struct Tree {
    pub root: PathBuf,
    /// O índice 0 é a raiz.
    pub folders: Vec<Folder>,
    /// Arquivos de 1 MiB ou mais, do maior para o menor.
    pub big: Vec<BigFile>,
    /// Pastas que não puderam ser lidas.
    pub unread: u64,
    pub mode: Mode,
}

impl Tree {
    pub fn path(&self, id: u32) -> PathBuf {
        let mut names = vec![];
        let mut at = id;
        while let Some(up) = self.folders[at as usize].parent { names.push(&*self.folders[at as usize].name); at = up; }
        names.iter().rev().fold(self.root.clone(), |p, n| p.join(n))
    }
}

/// Uma pasta medida para limpeza.
#[derive(Clone, Copy, Debug, Default)]
pub struct Measure {
    pub physical: u64,
    pub logical: u64,
    pub files: u64,
    /// O que volta de verdade ao apagar (arquivos sem outro hard link fora daqui). `None` = caro demais para saber.
    pub reclaimable: Option<u64>,
    /// Modificação mais recente, FILETIME.
    pub newest: i64,
    pub key: Option<FileKey>,
}

/// Varredura comum, sem administrador.
pub fn walk_tree(_root: &Path, _cancel: &AtomicBool, _progress: &Stats) -> io::Result<Tree> { Err(io::ErrorKind::Unsupported.into()) }

/// Varredura turbo pelo ajudante elevado. `None` = a pessoa recusou a permissão.
pub fn turbo_tree(_drive: char, _hwnd: isize, _cancel: &AtomicBool, _progress: &Stats) -> io::Result<Option<Tree>> { Err(io::ErrorKind::Unsupported.into()) }

/// Mede uma pasta. Com `links`, também calcula `reclaimable` (uma consulta por arquivo).
pub fn measure(_path: &Path, _links: bool, _cancel: &AtomicBool) -> io::Result<Measure> { Err(io::ErrorKind::Unsupported.into()) }
