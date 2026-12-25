//! Handle-relative NT opens and directory listing, shared by the walker and the remover.
use std::ffi::c_void;
use std::io;
use std::mem::{offset_of, size_of};
use std::os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use windows_sys::Wdk::Foundation::OBJECT_ATTRIBUTES;
use windows_sys::Wdk::Storage::FileSystem::{FILE_OPEN_REPARSE_POINT, NtOpenFile, RtlSetProcessPlaceholderCompatibilityMode};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

/// First thing in `main`, GUI and helper. Undeclared apps start in mode 1 (disguise): OneDrive files and folders
/// then look like ordinary ones, tag 0, and every cloud check below silently passes.
pub fn expose_cloud_placeholders() {
    // SAFETY: no pointers. A negative return is an error code.
    let old = unsafe { RtlSetProcessPlaceholderCompatibilityMode(2) }; // PHCM_EXPOSE_PLACEHOLDERS
    assert!(old >= 0, "cannot see cloud files: refusing to run"); 
}

pub const SHARE_ALL: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;

/// Open `name` (ONE component, no separators) inside `parent`, never following a reparse point.
/// An empty name reopens `parent` itself with a new access mask.
/// Case-sensitive on purpose (no OBJ_CASE_INSENSITIVE): names come from the listing.
pub fn open_at(parent: BorrowedHandle, name: &[u16], access: u32, options: u32) -> io::Result<OwnedHandle> {
    let bytes = u16::try_from(name.len() * 2).map_err(|_| io::ErrorKind::InvalidInput)?;
    let us = UNICODE_STRING { Length: bytes, MaximumLength: bytes, Buffer: name.as_ptr().cast_mut() };
    let oa = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: parent.as_raw_handle(),
        ObjectName: &us,
        Attributes: OBJ_DONT_REPARSE,
        SecurityDescriptor: null(),
        SecurityQualityOfService: null(),
    };
    let mut h: HANDLE = null_mut();
    let mut iosb = IO_STATUS_BLOCK::default();
    // SAFETY: every pointer outlives the call; on success `h` is a fresh handle we own.
    unsafe {
        let st = NtOpenFile(&mut h, access, &oa, &mut iosb, SHARE_ALL, options | FILE_OPEN_REPARSE_POINT);
        if st < 0 {
            // DELETE_PENDING maps to ACCESS_DENIED otherwise, and would be reported as a permission problem.
            let code = if st == STATUS_DELETE_PENDING { ERROR_FILE_NOT_FOUND } else { RtlNtStatusToDosError(st) };
            return Err(io::Error::from_raw_os_error(code as i32));
        }
        Ok(OwnedHandle::from_raw_handle(h))
    }
}

pub struct Entry<'a> {
    pub name: &'a [u16],
    pub attrs: u32,
    pub tag: u32,
    pub id: u128,
    pub size: u64,
    pub alloc: u64,
    pub mtime: i64,
}
impl Entry<'_> {
    pub fn is_dir(&self) -> bool { self.attrs & FILE_ATTRIBUTE_DIRECTORY != 0 }
    /// Junction, symlink, volume mount point, WCI link...: stands for another place in the namespace.
    pub fn is_link(&self) -> bool {
        self.attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 && is_name_surrogate(self.tag)
    }
    /// Listing or opening it may fetch from the cloud.
    pub fn is_remote(&self) -> bool {
        self.attrs & (FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS) != 0
    }
}
/// IsReparseTagNameSurrogate() from ntifs.h
pub fn is_name_surrogate(tag: u32) -> bool { tag & 0x2000_0000 != 0 }

/// 8-byte aligned listing buffer.
pub struct DirBuf(Vec<u64>);
impl DirBuf { pub fn new(kib: usize) -> Self { Self(vec![0; kib * 128]) } }

/// One batch of entries, `Ok(false)` at the end. `restart` rewinds the handle's cursor.
pub fn list(dir: BorrowedHandle, buf: &mut DirBuf, restart: bool, mut f: impl FnMut(Entry)) -> io::Result<bool> {
    let class = if restart { FileIdExtdDirectoryRestartInfo } else { FileIdExtdDirectoryInfo };
    let len = buf.0.len() * 8;
    let base = buf.0.as_mut_ptr().cast::<u8>();
    // SAFETY: `base` is valid for `len` bytes and 8-aligned.
    if unsafe { GetFileInformationByHandleEx(dir.as_raw_handle(), class, base.cast::<c_void>(), len as u32) } == 0 {
        let e = io::Error::last_os_error();
        return match e.raw_os_error().map(|c| c as u32) {
            Some(ERROR_NO_MORE_FILES | ERROR_FILE_NOT_FOUND) => Ok(false),
            _ => Err(e),
        };
    }
    const NAME: usize = offset_of!(FILE_ID_EXTD_DIR_INFO, FileName);
    let mut at = 0;
    loop {
        // SAFETY: the kernel wrote whole, 8-aligned entries; the asserts keep us inside the buffer.
        let (e, name) = unsafe {
            assert!(at + size_of::<FILE_ID_EXTD_DIR_INFO>() <= len);
            let p = base.add(at).cast::<FILE_ID_EXTD_DIR_INFO>();
            let n = (*p).FileNameLength as usize;
            assert!(at + NAME + n <= len);
            (&*p, std::slice::from_raw_parts(base.add(at + NAME).cast::<u16>(), n / 2))
        };
        if name != [b'.' as u16] && name != [b'.' as u16; 2] {
            f(Entry {
                name,
                attrs: e.FileAttributes,
                tag: e.ReparsePointTag,
                id: u128::from_le_bytes(e.FileId.Identifier),
                size: e.EndOfFile as u64,
                alloc: e.AllocationSize as u64,
                mtime: e.LastWriteTime,
            });
        }
        if e.NextEntryOffset == 0 { return Ok(true); }
        at += e.NextEntryOffset as usize;
    }
}
