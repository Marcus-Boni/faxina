//! Varredura comum em paralelo, sem administrador.
use crate::nt::{self, DirBuf};
use crate::tree::{BigFile, Folder, Raw};
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasherDefault, Hasher};
use std::io;
use std::os::windows::io::{AsHandle, BorrowedHandle, OwnedHandle};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use windows_sys::Wdk::Storage::FileSystem::{
    FILE_DIRECTORY_FILE, FILE_OPEN_FOR_BACKUP_INTENT, FILE_SYNCHRONOUS_IO_NONALERT,
};
use windows_sys::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_REPARSE_POINT_ENCOUNTERED, ERROR_SHARING_VIOLATION,
};
use windows_sys::Win32::Storage::FileSystem::*;

/// Ids de arquivo já vêm bem espalhados: uma multiplicação basta.
#[derive(Default)]
pub struct IdHasher(u64);
impl Hasher for IdHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, _: &[u8]) {
        unreachable!()
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = v.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(26);
    }
}
type Hash = BuildHasherDefault<IdHasher>;

/// Contadores ao vivo de uma varredura.
#[derive(Default)]
pub struct Stats {
    pub dirs: AtomicU64,
    pub files: AtomicU64,
    pub alloc: AtomicU64,
    pub dup_links: AtomicU64,
    pub dup_bytes: AtomicU64,
    pub denied: AtomicU64,
    pub vanished: AtomicU64,
    pub failed: AtomicU64,
    pub links: AtomicU64,
    pub remote: AtomicU64,
}

struct Job {
    parent: Arc<OwnedHandle>,
    parent_id: Option<u32>,
    name: Box<[u16]>,
}
/// O que cada thread junta sozinha.
#[derive(Default)]
struct Out {
    folders: Vec<(u32, Folder)>,
    big: Vec<BigFile>,
    newest: i64,
    reclaimable: u64,
}
/// (vezes visto aqui dentro, nomes que o arquivo tem, bytes)
type Multi = HashMap<u64, (u32, u32, u64), Hash>;
struct Shared<'a> {
    next_id: AtomicU32,
    /// 8 bytes por arquivo e 64 fatias: 8 milhões de arquivos custam uns 150 MB, sem fila na trava.
    seen: [Mutex<HashSet<u64, Hash>>; 64],
    /// Com contagem de links, só os arquivos com mais de um nome precisam ser lembrados.
    multi: Option<Mutex<Multi>>,
    cancel: &'a AtomicBool,
    stats: &'a Stats,
}
pub(crate) struct Scan {
    pub raw: Raw,
    pub newest: i64,
    pub reclaimable: Option<u64>,
}

/// `links` pergunta quantos nomes cada arquivo tem, para saber o que volta ao apagar. Cancelada, dá `Interrupted`.
pub(crate) fn scan(
    root: OwnedHandle,
    links: bool,
    cancel: &AtomicBool,
    stats: &Stats,
) -> io::Result<Scan> {
    drop(open_dir(root.as_handle(), &[])?); // raiz ilegível é erro, não uma árvore vazia
    let shared = Shared {
        next_id: AtomicU32::new(0),
        seen: std::array::from_fn(|_| Mutex::default()),
        multi: links.then(Mutex::default),
        cancel,
        stats,
    };
    let first = Job {
        parent: Arc::new(root),
        parent_id: None,
        name: Box::default(),
    };
    // (tarefas, tarefas na fila ou rodando); 0 pendentes = fim.
    let queue = Mutex::new((vec![first], 1usize));
    let wake = Condvar::new();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get().min(16));

    let outs: Vec<Out> = std::thread::scope(|s| {
        let worker = || {
            let (mut buf, mut out) = (DirBuf::new(64), Out::default());
            loop {
                let job = {
                    let mut q = queue.lock().unwrap();
                    loop {
                        if q.1 == 0 {
                            return out;
                        }
                        if let Some(j) = q.0.pop() {
                            break j; // do fim da fila: mantém poucas pastas abertas
                        }
                        q = wake.wait(q).unwrap();
                    }
                };
                let children = if cancel.load(Relaxed) {
                    vec![]
                } else {
                    one(job, &mut buf, &mut out, &shared)
                };
                let mut q = queue.lock().unwrap();
                q.1 = q.1 + children.len() - 1;
                let (n, done) = (children.len(), q.1 == 0);
                q.0.extend(children);
                drop(q);
                if done || n > 1 {
                    wake.notify_all()
                } else if n == 1 {
                    wake.notify_one()
                }
            }
        };
        let workers: Vec<_> = (0..threads).map(|_| s.spawn(worker)).collect();
        workers.into_iter().map(|w| w.join().unwrap()).collect()
    });
    if cancel.load(Relaxed) {
        return Err(io::ErrorKind::Interrupted.into());
    }

    let newest = outs.iter().map(|o| o.newest).max().unwrap_or(0);
    let single: u64 = outs.iter().map(|o| o.reclaimable).sum();
    let reclaimable = shared.multi.map(|m| {
        let whole = m
            .into_inner()
            .unwrap()
            .into_values()
            .filter(|&(here, names, _)| here >= names);
        single + whole.map(|m| m.2).sum::<u64>()
    });
    let mut folders = Vec::with_capacity(shared.next_id.into_inner() as usize);
    let mut big = vec![];
    for o in outs {
        folders.extend(o.folders);
        big.extend(o.big);
    }
    folders.sort_unstable_by_key(|f| f.0); // o número é dado ao abrir: o pai sempre vem antes do filho
    let folders = folders.into_iter().map(|f| f.1).collect();
    let unread = stats.denied.load(Relaxed) + stats.failed.load(Relaxed);
    Ok(Scan {
        raw: Raw {
            folders,
            big,
            unread,
        },
        newest,
        reclaimable,
    })
}

fn open_dir(parent: BorrowedHandle, name: &[u16]) -> io::Result<OwnedHandle> {
    let opts = FILE_DIRECTORY_FILE | FILE_SYNCHRONOUS_IO_NONALERT | FILE_OPEN_FOR_BACKUP_INTENT;
    nt::open_at(parent, name, FILE_LIST_DIRECTORY | SYNCHRONIZE, opts)
}

fn one(job: Job, buf: &mut DirBuf, out: &mut Out, sh: &Shared) -> Vec<Job> {
    let st = sh.stats;
    let dir = match open_dir(job.parent.as_handle(), &job.name) {
        Ok(h) => Arc::new(h),
        Err(e) => {
            count_error(&e, st);
            return vec![];
        }
    };
    drop(job.parent);
    let id = sh.next_id.fetch_add(1, Relaxed);
    let mut node = Folder::new(job.parent_id, &job.name);
    let mut children = Vec::new();
    while !sh.cancel.load(Relaxed) {
        let r = nt::list(dir.as_handle(), buf, |mut e| {
            if e.is_link() {
                st.links.fetch_add(1, Relaxed); // o link em si não ocupa quase nada
                return;
            }
            if e.is_dir() {
                if e.is_remote() {
                    st.remote.fetch_add(1, Relaxed);
                } else {
                    children.push(Job {
                        parent: dir.clone(),
                        parent_id: Some(id),
                        name: e.name.into(),
                    });
                }
                return;
            }
            // A listagem guarda o tamanho da última vez que o arquivo foi mexido por ESTE nome.
            // shortcut: sem `links` vale a listagem velha; perguntar de cada arquivo triplicaria a varredura do disco.
            let names = sh.multi.as_ref().map(|_| nt::stat(dir.as_handle(), e.name));
            if let Some(Ok(s)) = &names {
                (e.size, e.alloc) = (s.EndOfFile as u64, s.AllocationSize as u64);
                e.mtime = s.LastWriteTime;
            }
            // Sem resposta, conta como preso por fora: prometer a menos é melhor que prometer a mais.
            let names = names.map_or(1, |s| s.map_or(u32::MAX, |s| s.NumberOfLinks));
            node.files += 1;
            node.logical += e.size;
            out.newest = out.newest.max(e.mtime);
            let physical = e.physical(dir.as_handle());
            if !sh.first_name(&e, physical, names, out) {
                st.dup_links.fetch_add(1, Relaxed);
                st.dup_bytes.fetch_add(physical, Relaxed);
                return;
            }
            node.physical += physical;
            BigFile::keep(&mut out.big, id, e.name, physical, e.size);
        });
        match r {
            Ok(true) => {}
            Ok(false) => break,
            Err(e) => {
                count_error(&e, st);
                break;
            }
        }
    }
    st.dirs.fetch_add(1, Relaxed);
    st.files.fetch_add(node.files, Relaxed);
    st.alloc.fetch_add(node.physical, Relaxed);
    out.folders.push((id, node));
    children
}

impl Shared<'_> {
    /// Falso se os bytes deste arquivo já foram contados por outro nome.
    fn first_name(&self, e: &nt::Entry, physical: u64, names: u32, out: &mut Out) -> bool {
        if physical == 0 {
            return true; // vazio ou só na nuvem: não há o que contar duas vezes
        }
        // Id inválido: o sistema de arquivos não tem ids, nem hard links.
        let id = (e.id as u64) ^ ((e.id >> 64) as u64).rotate_left(32);
        let known = !matches!(e.id, 0 | u128::MAX) && e.id != u64::MAX as u128;
        let Some(multi) = &self.multi else {
            return !known
                || self.seen[(id ^ (id >> 6)) as usize % 64]
                    .lock()
                    .unwrap()
                    .insert(id);
        };
        if names == 1 {
            out.reclaimable += physical;
        }
        if names == 1 || !known {
            return true;
        }
        let mut m = multi.lock().unwrap();
        let entry = m.entry(id).or_insert((0, names, physical));
        entry.0 += 1;
        entry.0 == 1
    }
}

fn count_error(e: &io::Error, st: &Stats) {
    let c = match e.raw_os_error().map(|c| c as u32) {
        Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION) => &st.denied,
        // Um driver de filtro manda esta pasta para outro lugar (AppData de app da loja); a real é varrida lá.
        Some(ERROR_REPARSE_POINT_ENCOUNTERED) => &st.links,
        _ if e.kind() == io::ErrorKind::NotFound => &st.vanished,
        _ => &st.failed,
    };
    c.fetch_add(1, Relaxed);
}
