//! Permanent delete, handle by handle. Nothing here resolves a path twice.
use crate::nt::{self, DirBuf};
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use windows_sys::Wdk::Storage::FileSystem::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;

/// Volume serial + file id: what the user confirmed, not what the path names now.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FileKey { pub volume: u64, pub id: u128 }

#[derive(Debug, PartialEq)]
pub enum Refused { Changed, NotADirectory, Link, Cloud, OutsideAllowed(PathBuf), Protected(PathBuf) }
#[derive(Debug)]
pub enum Error { Refused(Refused), Io(io::Error) }
impl From<io::Error> for Error { fn from(e: io::Error) -> Self { Error::Io(e) } }

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why { InUse, Denied, Cloud, Other(i32) }
#[derive(Default, Debug)]
pub struct Report { pub freed: u64, pub removed: u64, pub skipped: Vec<(PathBuf, Why)> }

fn info<T: Default>(h: BorrowedHandle, class: FILE_INFO_BY_HANDLE_CLASS) -> io::Result<T> {
    let mut t = T::default();
    // SAFETY: each caller pairs the class with its own struct; the length bounds the write.
    let ok = unsafe { GetFileInformationByHandleEx(h.as_raw_handle(), class, (&raw mut t).cast(), size_of::<T>() as u32) };
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(t) }
}
fn set<T>(h: BorrowedHandle, class: FILE_INFO_BY_HANDLE_CLASS, t: &T) -> io::Result<()> {
    // SAFETY: as above.
    let ok = unsafe { SetFileInformationByHandle(h.as_raw_handle(), class, (&raw const *t).cast(), size_of::<T>() as u32) };
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) }
}

pub fn key(h: BorrowedHandle) -> io::Result<FileKey> {
    let i: FILE_ID_INFO = info(h, FileIdInfo)?;
    Ok(FileKey { volume: i.VolumeSerialNumber, id: u128::from_le_bytes(i.FileId.Identifier) })
}

/// The object's real path (`\\?\C:\...`): links, 8.3 names, `..`, subst drives and case all resolved.
pub fn final_path(h: BorrowedHandle) -> io::Result<PathBuf> {
    let mut b = vec![0u16; 512];
    loop {
        // SAFETY: `b` is valid for the length passed.
        let n = unsafe { GetFinalPathNameByHandleW(h.as_raw_handle(), b.as_mut_ptr(), b.len() as u32, FILE_NAME_NORMALIZED | VOLUME_NAME_DOS) } as usize;
        if n == 0 { return Err(io::Error::last_os_error()); }
        if n < b.len() { return Ok(OsString::from_wide(&b[..n]).into()); }
        b.resize(n + 1, 0);
    }
}

/// Strictly under an allowed root; not inside, equal to, or above a protected folder.
/// Every argument must come from `final_path`: comparing is by whole components, and any mismatch refuses.
pub fn guard(target: &Path, allowed: &[PathBuf], protected: &[PathBuf]) -> Result<(), Refused> {
    if let Some(p) = protected.iter().find(|p| p.starts_with(target) || target.starts_with(p)) { return Err(Refused::Protected(p.clone())); }
    if allowed.iter().any(|a| target != a && target.starts_with(a) && a.components().count() > 2) { return Ok(()); }
    Err(Refused::OutsideAllowed(target.into()))
}

const DIR_ACCESS: u32 = DELETE | FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | SYNCHRONIZE;

/// Open + every check on one handle. What is checked is what gets deleted.
pub fn open_target(path: &Path, expect: FileKey, allowed: &[PathBuf], protected: &[PathBuf]) -> Result<OwnedHandle, Error> {
    let h: OwnedHandle = OpenOptions::new().access_mode(DIR_ACCESS)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE) // nobody can rename or delete the root while we hold it
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path).map(File::into)?;
    let refuse = |r| Err(Error::Refused(r));
    if key(h.as_handle())? != expect { return refuse(Refused::Changed); }
    let t: FILE_ATTRIBUTE_TAG_INFO = info(h.as_handle(), FileAttributeTagInfo)?;
    if t.FileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0 { return refuse(Refused::NotADirectory); }
    if t.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 { return refuse(if is_cloud(t.ReparseTag) { Refused::Cloud } else { Refused::Link }); }
    guard(&final_path(h.as_handle())?, allowed, protected).map_err(Error::Refused)?;
    Ok(h)
}

/// IO_REPARSE_TAG_CLOUD, CLOUD_1..CLOUD_F
pub fn is_cloud(tag: u32) -> bool { tag & 0xFFFF_0FFF == 0x9000_001A }

struct Frame { dir: OwnedHandle, name: OsString, todo: Vec<Item>, kept: bool }
struct Item { name: Vec<u16>, dir: bool, cloud: bool }

/// Deletes the tree under `root` and `root` itself; what cannot go is kept, with its parents, and reported.
pub fn remove_tree(root: OwnedHandle, cancel: &AtomicBool) -> io::Result<Report> {
    let base = final_path(root.as_handle())?;
    let (mut rep, mut buf) = (Report::default(), DirBuf::new(64));
    let todo = read_dir(root.as_handle(), &mut buf)?;
    let mut stack = vec![Frame { dir: root, name: OsString::new(), todo, kept: false }];
    while let Some(top) = stack.last_mut() {
        if cancel.load(Relaxed) { return Ok(rep); }
        let Some(item) = top.todo.pop() else {
            let f = stack.pop().unwrap();
            let r = if f.kept { Ok(false) } else { dispose(f.dir.as_handle()).map(|()| true) };
            let path = |s: &[Frame]| s.iter().chain([&f]).fold(base.clone(), |p, x| if x.name.is_empty() { p } else { p.join(&x.name) });
            match r {
                Ok(true) => rep.removed += 1,
                Ok(false) => { if let Some(p) = stack.last_mut() { p.kept = true; } }
                Err(e) => { rep.skipped.push((path(&stack), why(&e))); if let Some(p) = stack.last_mut() { p.kept = true; } }
            }
            continue;
        };
        let name = OsString::from_wide(&item.name);
        match remove_one(top.dir.as_handle(), &item, &mut buf, &mut rep) {
            Ok(None) => {}
            Ok(Some((dir, todo))) => stack.push(Frame { dir, name, todo, kept: false }),
            Err(w) => {
                top.kept = true;
                let p = stack.iter().fold(base.clone(), |p, x| if x.name.is_empty() { p } else { p.join(&x.name) }).join(name);
                rep.skipped.push((p, w));
            }
        }
    }
    Ok(rep)
}

/// `Some` = a real directory, open and listed, to be emptied first.
fn remove_one(parent: BorrowedHandle, item: &Item, buf: &mut DirBuf, rep: &mut Report) -> Result<Option<(OwnedHandle, Vec<Item>)>, Why> {
    if item.cloud { return Err(Why::Cloud); } // deleting inside a sync root deletes it in the cloud too
    // The type flag makes a file swapped for a directory (or the reverse) since the listing fail to open.
    let (access, opts) = if item.dir { (DIR_ACCESS, FILE_DIRECTORY_FILE | FILE_SYNCHRONOUS_IO_NONALERT) } else { (DELETE | FILE_READ_ATTRIBUTES, FILE_NON_DIRECTORY_FILE) };
    let h = match nt::open_at(parent, &item.name, access, opts | FILE_OPEN_FOR_BACKUP_INTENT) {
        Ok(h) => h,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None), // already gone
        Err(e) => return Err(why(&e)),
    };
    // Asked of the handle, not of the listing: a directory swapped for a junction shows here.
    let t: FILE_ATTRIBUTE_TAG_INFO = info(h.as_handle(), FileAttributeTagInfo).map_err(|e| why(&e))?;
    let link = t.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0;
    if link && is_cloud(t.ReparseTag) { return Err(Why::Cloud); }
    if item.dir && !link {
        let todo = read_dir(h.as_handle(), buf).map_err(|e| why(&e))?;
        return Ok(Some((h, todo)));
    }
    let s: FILE_STANDARD_INFO = info(h.as_handle(), FileStandardInfo).unwrap_or_default();
    dispose(h.as_handle()).map_err(|e| why(&e))?;
    rep.removed += 1;
    if s.NumberOfLinks == 1 { rep.freed += s.AllocationSize as u64; } // the last name frees the clusters
    Ok(None)
}

fn read_dir(h: BorrowedHandle, buf: &mut DirBuf) -> io::Result<Vec<Item>> {
    let mut v = vec![];
    while nt::list(h, buf, false, |e| v.push(Item { name: e.name.to_vec(), dir: e.is_dir(), cloud: e.is_remote() || is_cloud(e.tag) }))? {}
    Ok(v)
}

fn dispose(h: BorrowedHandle) -> io::Result<()> {
    let ex = FILE_DISPOSITION_INFO_EX { Flags: FILE_DISPOSITION_FLAG_DELETE | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE };
    match set(h, FileDispositionInfoEx, &ex) {
        // exFAT, FAT32, SMB, old ReFS: no POSIX delete. A read-only file then stays, reported as denied.
        Err(e) if matches!(e.raw_os_error().map(|c| c as u32), Some(ERROR_INVALID_PARAMETER | ERROR_INVALID_FUNCTION | ERROR_NOT_SUPPORTED)) => {
            set(h, FileDispositionInfo, &FILE_DISPOSITION_INFO { DeleteFile: true })
        }
        r => r,
    }
}

fn why(e: &io::Error) -> Why {
    match e.raw_os_error().map(|c| c as u32) {
        Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION | ERROR_USER_MAPPED_FILE) => Why::InUse,
        Some(ERROR_ACCESS_DENIED) => Why::Denied, // also what a running .exe or loaded .dll gives
        c => Why::Other(c.unwrap_or(0) as i32),
    }
}

/// All-or-nothing step for node_modules, target...: rename in place. NTFS refuses while anything under it is open,
/// so success means nobody is using it, and the project sees it vanish at once. Then `remove_tree(root)`.
pub fn set_aside(root: BorrowedHandle, unique: u64) -> io::Result<PathBuf> {
    let to = final_path(root)?.with_file_name(format!(".faxina-{unique:016x}"));
    let name: Vec<u16> = std::os::windows::ffi::OsStrExt::encode_wide(to.as_os_str()).collect();
    let at = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
    let bytes = (at + name.len() * 2 + 2).max(size_of::<FILE_RENAME_INFO>());
    let mut b = vec![0u64; bytes.div_ceil(8)]; // zeroed: ReplaceIfExists = false, RootDirectory = null
    // SAFETY: `b` is 8-aligned and holds the header, the name and a trailing zero.
    let ok = unsafe {
        let p = b.as_mut_ptr().cast::<FILE_RENAME_INFO>();
        (*p).FileNameLength = name.len() as u32 * 2;
        std::ptr::copy_nonoverlapping(name.as_ptr(), b.as_mut_ptr().cast::<u8>().add(at).cast(), name.len());
        SetFileInformationByHandle(root.as_raw_handle(), FileRenameInfo, p.cast(), bytes as u32)
    };
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(to) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guard_fails_closed() {
        let p = |s: &str| PathBuf::from(s);
        let allowed = [p(r"\\?\C:\Users\a\proj"), p(r"\\?\C:\Users\a\AppData\Local\Temp"), p(r"\\?\C:\")];
        let prot = [p(r"\\?\C:\Windows"), p(r"\\?\C:\Users\a\.ssh")];
        let g = |s: &str| guard(Path::new(s), &allowed, &prot);
        assert_eq!(g(r"\\?\C:\Users\a\proj\x\node_modules"), Ok(()));
        assert!(g(r"\\?\C:\Users\a\proj").is_err()); // the root itself
        assert!(g(r"\\?\C:\Users\a\proj2\node_modules").is_err()); // whole components, not a string prefix
        assert!(g(r"\\?\C:\Users\a").is_err()); // above a protected folder
        assert!(g(r"\\?\C:\Windows\Temp").is_err());
        assert!(g(r"\\?\C:\anything").is_err()); // a drive root is never an allowed root
        assert!(g(r"C:\Users\a\proj\x").is_err()); // not a final path
        assert!(g(r"\\?\C:\USERS\A\PROJ\x").is_err());
    }
    #[test]
    fn cloud_tags() { assert!(is_cloud(0x9000_001A) && is_cloud(0x9000_601A) && !is_cloud(0xA000_0003) && !is_cloud(0x8000_0017)); }
}
