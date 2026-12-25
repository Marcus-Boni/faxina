//! Aberturas relativas a um handle e listagem de pastas, comuns a quem varre e a quem apaga.
use std::fs::{File, OpenOptions};
use std::io;
use std::mem::offset_of;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Wdk::Foundation::OBJECT_ATTRIBUTES;
use windows_sys::Wdk::Storage::FileSystem::{
    FILE_OPEN_REPARSE_POINT, FILE_STAT_INFORMATION, FileStatInformation, NtOpenFile,
    NtQueryInformationByName, RtlSetProcessPlaceholderCompatibilityMode,
};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;

/// Um programa comum começa no modo 1 (disfarce): arquivos e pastas do OneDrive parecem normais, sem tag, e toda
/// checagem de nuvem passa calada. Vale para o processo inteiro e pode ser repetido.
pub fn expose_cloud_placeholders() {
    // SAFETY: sem ponteiros. Retorno negativo é código de erro.
    let old = unsafe { RtlSetProcessPlaceholderCompatibilityMode(2) }; // PHCM_EXPOSE_PLACEHOLDERS
    assert!(old >= 0, "sem como enxergar arquivos da nuvem");
}

pub const SHARE_ALL: u32 = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;

/// Abre um caminho completo, arquivo ou pasta. Sem FILE_FLAG_OPEN_REPARSE_POINT em `flags`, segue links.
pub(crate) fn open_path(
    path: &Path,
    access: u32,
    share: u32,
    flags: u32,
) -> io::Result<OwnedHandle> {
    OpenOptions::new()
        .access_mode(access)
        .share_mode(share)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | flags)
        .open(path)
        .map(File::into)
}

fn attributes(parent: BorrowedHandle, name: &UNICODE_STRING) -> OBJECT_ATTRIBUTES {
    OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: parent.as_raw_handle(),
        ObjectName: name,
        Attributes: OBJ_DONT_REPARSE,
        SecurityDescriptor: null(),
        SecurityQualityOfService: null(),
    }
}
fn unicode(name: &[u16]) -> io::Result<UNICODE_STRING> {
    let bytes = u16::try_from(name.len() * 2).map_err(|_| io::ErrorKind::InvalidInput)?;
    Ok(UNICODE_STRING {
        Length: bytes,
        MaximumLength: bytes,
        Buffer: name.as_ptr().cast_mut(),
    })
}

/// Abre `name` (UM componente, sem barras) dentro de `parent`, sem nunca seguir um link.
/// Nome vazio reabre o próprio `parent` com outro acesso.
/// Diferencia maiúsculas de propósito (sem OBJ_CASE_INSENSITIVE): os nomes vêm da listagem.
pub fn open_at(
    parent: BorrowedHandle,
    name: &[u16],
    access: u32,
    options: u32,
) -> io::Result<OwnedHandle> {
    let us = unicode(name)?;
    let oa = attributes(parent, &us);
    let mut h: HANDLE = null_mut();
    let mut iosb = IO_STATUS_BLOCK::default();
    // SAFETY: todos os ponteiros vivem além da chamada; se deu certo, `h` é um handle novo e nosso.
    unsafe {
        let st = NtOpenFile(
            &mut h,
            access,
            &oa,
            &mut iosb,
            SHARE_ALL,
            options | FILE_OPEN_REPARSE_POINT,
        );
        if st < 0 {
            // DELETE_PENDING viraria ACCESS_DENIED e seria contado como falta de permissão.
            let code = if st == STATUS_DELETE_PENDING {
                ERROR_FILE_NOT_FOUND
            } else {
                RtlNtStatusToDosError(st)
            };
            return Err(io::Error::from_raw_os_error(code as i32));
        }
        Ok(OwnedHandle::from_raw_handle(h))
    }
}

/// Nomes (hard links), tamanho e data de um arquivo, sem abri-lo: umas quatro vezes mais rápido que abrir.
/// Ao contrário da listagem, vale mesmo quando ele mudou por outro nome.
pub fn stat(parent: BorrowedHandle, name: &[u16]) -> io::Result<FILE_STAT_INFORMATION> {
    let us = unicode(name)?;
    let oa = attributes(parent, &us);
    let (mut s, mut iosb) = (FILE_STAT_INFORMATION::default(), IO_STATUS_BLOCK::default());
    // SAFETY: os ponteiros vivem além da chamada e o tamanho limita a escrita em `s`.
    let st = unsafe {
        NtQueryInformationByName(
            &oa,
            &mut iosb,
            (&raw mut s).cast(),
            size_of_val(&s) as u32,
            FileStatInformation,
        )
    };
    if st < 0 {
        // Nem todo sistema de arquivos responde por nome.
        let h = open_at(parent, name, FILE_READ_ATTRIBUTES, 0)?;
        let i: FILE_STANDARD_INFO = info(h.as_handle(), FileStandardInfo)?;
        s.NumberOfLinks = i.NumberOfLinks;
        s.AllocationSize = i.AllocationSize;
        s.EndOfFile = i.EndOfFile;
        s.LastWriteTime = info::<FILE_BASIC_INFO>(h.as_handle(), FileBasicInfo)?.LastWriteTime;
    }
    Ok(s)
}

pub(crate) fn info<T: Default>(
    h: BorrowedHandle,
    class: FILE_INFO_BY_HANDLE_CLASS,
) -> io::Result<T> {
    let mut t = T::default();
    // SAFETY: cada chamador casa a classe com a struct dela; o tamanho limita a escrita.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            h.as_raw_handle(),
            class,
            (&raw mut t).cast(),
            size_of::<T>() as u32,
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(t)
    }
}

/// Arquivo do CompactOS (WOF) diz ocupar 0; o tamanho real só aparece com ele aberto.
fn wof_size(h: BorrowedHandle) -> u64 {
    info::<FILE_COMPRESSION_INFO>(h, FileCompressionInfo).map_or(0, |c| c.CompressedFileSize as u64)
}
fn maybe_wof(attrs: u32, size: u64, alloc: u64) -> bool {
    const HONEST: u32 = FILE_ATTRIBUTE_SPARSE_FILE
        | FILE_ATTRIBUTE_RECALL_ON_OPEN
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
    alloc == 0 && size > 4096 && attrs & (HONEST | FILE_ATTRIBUTE_OFFLINE) == 0
}
/// Espaço em disco e quantidade de nomes de um arquivo aberto.
pub(crate) fn file_size(h: BorrowedHandle, attrs: u32) -> io::Result<(FILE_STANDARD_INFO, u64)> {
    let s: FILE_STANDARD_INFO = info(h, FileStandardInfo)?;
    let alloc = s.AllocationSize as u64;
    Ok((
        s,
        if maybe_wof(attrs, s.EndOfFile as u64, alloc) {
            wof_size(h)
        } else {
            alloc
        },
    ))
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
    pub fn is_dir(&self) -> bool {
        self.attrs & FILE_ATTRIBUTE_DIRECTORY != 0
    }
    /// Junction, symlink, ponto de montagem...: representa outro lugar.
    pub fn is_link(&self) -> bool {
        self.attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 && is_name_surrogate(self.tag)
    }
    /// Listar ou abrir pode baixar da nuvem.
    pub fn is_remote(&self) -> bool {
        self.attrs & (FILE_ATTRIBUTE_RECALL_ON_OPEN | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS) != 0
    }
    /// Espaço em disco, com a correção do CompactOS.
    pub fn physical(&self, dir: BorrowedHandle) -> u64 {
        if !maybe_wof(self.attrs, self.size, self.alloc) {
            return self.alloc;
        }
        open_at(dir, self.name, FILE_READ_ATTRIBUTES, 0).map_or(0, |h| wof_size(h.as_handle()))
    }
}
/// IsReparseTagNameSurrogate() do ntifs.h
pub fn is_name_surrogate(tag: u32) -> bool {
    tag & 0x2000_0000 != 0
}

/// Área de listagem, alinhada em 8 bytes.
pub struct DirBuf {
    words: Vec<u64>,
    /// O volume não tem ids de 128 bits (FAT, alguns SMB): usar a listagem antiga.
    old_class: bool,
}
impl DirBuf {
    pub fn new(kib: usize) -> Self {
        Self {
            words: vec![0; kib * 128],
            old_class: false,
        }
    }
}

/// Um lote de entradas; `Ok(false)` no fim.
pub fn list(dir: BorrowedHandle, buf: &mut DirBuf, mut f: impl FnMut(Entry)) -> io::Result<bool> {
    let len = buf.words.len() * 8;
    let base = buf.words.as_mut_ptr().cast::<u8>();
    let fill = |old: bool| {
        let class = if old {
            FileIdBothDirectoryInfo
        } else {
            FileIdExtdDirectoryInfo
        };
        // SAFETY: `base` vale por `len` bytes e está alinhado em 8.
        let ok = unsafe {
            GetFileInformationByHandleEx(dir.as_raw_handle(), class, base.cast(), len as u32)
        };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    };
    let code = |e: &io::Error| e.raw_os_error().unwrap_or(0) as u32;
    let mut r = fill(buf.old_class);
    if let Err(e) = &r
        && !buf.old_class
        && matches!(
            code(e),
            ERROR_INVALID_PARAMETER | ERROR_NOT_SUPPORTED | ERROR_INVALID_LEVEL
        )
    {
        buf.old_class = true;
        r = fill(true);
    }
    match r {
        Err(e) if matches!(code(&e), ERROR_NO_MORE_FILES | ERROR_FILE_NOT_FOUND) => {
            return Ok(false);
        }
        r => r?,
    }
    let (name_at, least) = if buf.old_class {
        (
            offset_of!(FILE_ID_BOTH_DIR_INFO, FileName),
            size_of::<FILE_ID_BOTH_DIR_INFO>(),
        )
    } else {
        (
            offset_of!(FILE_ID_EXTD_DIR_INFO, FileName),
            size_of::<FILE_ID_EXTD_DIR_INFO>(),
        )
    };
    let mut at = 0;
    loop {
        // SAFETY: o kernel escreveu entradas inteiras, alinhadas em 8; os asserts nos mantêm dentro da área.
        // As duas structs começam igual a FILE_FULL_DIR_INFO, até EaSize.
        let (e, tag, id, name) = unsafe {
            assert!(at + least <= len);
            let p = base.add(at);
            let e = &*p.cast::<FILE_FULL_DIR_INFO>();
            let (tag, id) = if buf.old_class {
                // Nesta classe a tag vem no lugar do tamanho dos atributos estendidos.
                (
                    e.EaSize,
                    (*p.cast::<FILE_ID_BOTH_DIR_INFO>()).FileId as u64 as u128,
                )
            } else {
                let x = &*p.cast::<FILE_ID_EXTD_DIR_INFO>();
                (x.ReparsePointTag, u128::from_le_bytes(x.FileId.Identifier))
            };
            let n = e.FileNameLength as usize;
            assert!(at + name_at + n <= len);
            (
                e,
                tag,
                id,
                std::slice::from_raw_parts(p.add(name_at).cast::<u16>(), n / 2),
            )
        };
        if name != [b'.' as u16] && name != [b'.' as u16; 2] {
            f(Entry {
                name,
                attrs: e.FileAttributes,
                tag: if e.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                    tag
                } else {
                    0
                },
                id,
                size: e.EndOfFile as u64,
                alloc: e.AllocationSize as u64,
                mtime: e.LastWriteTime,
            });
        }
        if e.NextEntryOffset == 0 {
            return Ok(true);
        }
        at += e.NextEntryOffset as usize;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FAT e SMB não existem na máquina de teste: a listagem antiga é forçada no NTFS e tem de dar o mesmo.
    #[test]
    fn both_listings_agree() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let all = |old_class| {
            let h = open_path(&dir, FILE_LIST_DIRECTORY | SYNCHRONIZE, SHARE_ALL, 0).unwrap();
            let (mut buf, mut out) = (
                DirBuf {
                    old_class,
                    ..DirBuf::new(1)
                },
                vec![],
            );
            while list(h.as_handle(), &mut buf, |e| {
                out.push((
                    String::from_utf16_lossy(e.name),
                    e.id as u64,
                    e.size,
                    e.alloc,
                    e.mtime,
                    e.attrs,
                ))
            })
            .unwrap()
            {}
            out
        };
        assert!(all(false).len() >= 8);
        assert_eq!(all(false), all(true));
    }
}
