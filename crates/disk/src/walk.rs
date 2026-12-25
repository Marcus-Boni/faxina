use crate::nt::{self, DirBuf};
use std::collections::HashSet;
use std::fs::{File, OpenOptions};
use std::hash::{BuildHasherDefault, Hasher};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsHandle, OwnedHandle};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use windows_sys::Wdk::Storage::FileSystem::{FILE_DIRECTORY_FILE, FILE_OPEN_FOR_BACKUP_INTENT, FILE_SYNCHRONOUS_IO_NONALERT};
use windows_sys::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_REPARSE_POINT_ENCOUNTERED, ERROR_SHARING_VIOLATION};
use windows_sys::Win32::Storage::FileSystem::*;

/// File ids are already well spread: one multiply is enough of a hash.
#[derive(Default)]
pub struct IdHasher(u64);
impl Hasher for IdHasher {
    fn finish(&self) -> u64 { self.0 }
    fn write(&mut self, _: &[u8]) { unreachable!() }
    fn write_u128(&mut self, v: u128) {
        self.0 = ((v as u64) ^ (v >> 64) as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(26);
    }
}
type IdSet = HashSet<u128, BuildHasherDefault<IdHasher>>;

pub struct DirNode {
    pub id: u32,
    pub parent: u32,
    pub name: Box<[u16]>,
    pub files: u32,
    pub alloc: u64, // own files only, hard links counted once; roll up after the scan
    pub newest: i64,
}
#[derive(Default)]
pub struct Stats {
    pub dirs: AtomicU64, pub files: AtomicU64, pub alloc: AtomicU64, pub dup_links: AtomicU64, pub dup_bytes: AtomicU64,
    pub denied: AtomicU64, pub vanished: AtomicU64, pub failed: AtomicU64, pub links: AtomicU64, pub remote: AtomicU64,
}
struct Job { parent: Arc<OwnedHandle>, parent_id: u32, name: Box<[u16]> }

pub fn scan(root: &Path, threads: usize, cancel: &AtomicBool, stats: &Stats) -> io::Result<Vec<DirNode>> {
    let root: OwnedHandle = OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY | SYNCHRONIZE)
        .share_mode(nt::SHARE_ALL)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(root).map(File::into)?;
    let next_id = AtomicU32::new(1);
    let seen: [Mutex<IdSet>; 64] = std::array::from_fn(|_| Mutex::default());
    // (jobs, jobs queued or running); 0 outstanding = done.
    let queue = Mutex::new((vec![Job { parent: Arc::new(root), parent_id: u32::MAX, name: Box::default() }], 1usize));
    let wake = Condvar::new();

    let nodes = std::thread::scope(|s| {
        let workers: Vec<_> = (0..threads).map(|_| s.spawn(|| {
            let (mut buf, mut out) = (DirBuf::new(64), Vec::new());
            loop {
                let job = {
                    let mut q = queue.lock().unwrap();
                    loop {
                        if q.1 == 0 { return out; }
                        if let Some(j) = q.0.pop() { break j; } // LIFO keeps the queue, and open handles, small
                        q = wake.wait(q).unwrap();
                    }
                };
                let children = if cancel.load(Relaxed) { vec![] } else { one(job, &mut buf, &mut out, &next_id, &seen, stats) };
                let mut q = queue.lock().unwrap();
                q.1 = q.1 + children.len() - 1;
                let (n, done) = (children.len(), q.1 == 0);
                q.0.extend(children);
                drop(q);
                if done || n > 1 { wake.notify_all() } else if n == 1 { wake.notify_one() }
            }
        })).collect();
        workers.into_iter().flat_map(|w| w.join().unwrap()).collect()
    });
    Ok(nodes)
}

fn one(job: Job, buf: &mut DirBuf, out: &mut Vec<DirNode>, next_id: &AtomicU32, seen: &[Mutex<IdSet>; 64], st: &Stats) -> Vec<Job> {
    let opts = FILE_DIRECTORY_FILE | FILE_SYNCHRONOUS_IO_NONALERT | FILE_OPEN_FOR_BACKUP_INTENT;
    let dir = match nt::open_at(job.parent.as_handle(), &job.name, FILE_LIST_DIRECTORY | SYNCHRONIZE, opts) {
        Ok(h) => Arc::new(h),
        Err(e) => {
            count_error(&e, st);
            return vec![];
        }
    };
    drop(job.parent);
    let id = next_id.fetch_add(1, Relaxed);
    let mut node = DirNode { id, parent: job.parent_id, name: job.name, files: 0, alloc: 0, newest: 0 };
    let mut children = Vec::new();
    loop {
        let r = nt::list(dir.as_handle(), buf, false, |e| {
            if e.is_link() { st.links.fetch_add(1, Relaxed); return; } // the link itself is ~0 bytes
            if e.is_dir() {
                if e.is_remote() { st.remote.fetch_add(1, Relaxed); return; }
                children.push(Job { parent: dir.clone(), parent_id: id, name: e.name.into() });
                return;
            }
            node.files += 1;
            node.newest = node.newest.max(e.mtime);
            // Zero-allocation files (empty, cloud-only) cannot double count anything.
            if e.alloc != 0 && e.id != 0 && e.id != u64::MAX as u128
                && !seen[(e.id as usize ^ (e.id >> 6) as usize) % 64].lock().unwrap().insert(e.id)
            {
                st.dup_links.fetch_add(1, Relaxed);
                st.dup_bytes.fetch_add(e.alloc, Relaxed);
            } else {
                node.alloc += e.alloc;
            }
        });
        match r { Ok(true) => {} Ok(false) => break, Err(e) => { count_error(&e, st); break } }
    }
    st.dirs.fetch_add(1, Relaxed);
    st.files.fetch_add(node.files as u64, Relaxed);
    st.alloc.fetch_add(node.alloc, Relaxed);
    out.push(node);
    children
}

fn count_error(e: &io::Error, st: &Stats) {
    let c = match e.raw_os_error().map(|c| c as u32) {
        Some(ERROR_ACCESS_DENIED | ERROR_SHARING_VIOLATION) => &st.denied,
        // A filter driver sends this folder elsewhere (MSIX AppData, containers); the real one is walked there.
        Some(ERROR_REPARSE_POINT_ENCOUNTERED) => &st.links,
        _ if e.kind() == io::ErrorKind::NotFound => &st.vanished,
        _ => &st.failed,
    };
    c.fetch_add(1, Relaxed);
}
