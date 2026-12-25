//! Exclusão permanente, handle por handle. Nada aqui resolve um caminho duas vezes.
use crate::nt::{self, DirBuf, info};
use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows_sys::Wdk::Storage::FileSystem::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;

/// Série do volume + id do arquivo: o que a pessoa confirmou, não o que o caminho aponta agora.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FileKey {
    pub volume: u64,
    pub id: u128,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum What {
    /// O arquivo, ou a pasta com tudo dentro.
    Whole,
    /// Só o que está dentro da pasta; ela fica.
    Contents,
}

#[derive(Debug, PartialEq)]
pub enum Refused {
    /// Não é mais o mesmo arquivo ou pasta de quando foi medido.
    Changed,
    /// `What::Contents` de um arquivo.
    NotADirectory,
    Link,
    Cloud,
    OutsideAllowed(PathBuf),
    Protected(PathBuf),
}
#[derive(Debug)]
pub enum Error {
    Refused(Refused),
    Io(io::Error),
}
impl From<io::Error> for Error {
    fn from(e: io::Error) -> Self {
        Error::Io(e)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    InUse,
    /// Sem permissão; um .exe rodando ou uma .dll carregada também dá isto.
    Denied,
    Cloud,
    /// Código de erro do Windows.
    Other(i32),
}
#[derive(Default, Debug)]
pub struct Report {
    pub freed: u64,
    pub removed: u64,
    /// Os primeiros 500; o total está em `skipped_total`.
    pub skipped: Vec<(PathBuf, Why)>,
    pub skipped_total: u64,
    /// A pasta saiu pela metade e o resto ficou aqui (`.faxina-*`), fora do nome que os programas procuram.
    pub left: Option<PathBuf>,
}
impl Report {
    fn skip(&mut self, path: impl FnOnce() -> PathBuf, why: Why) {
        self.skipped_total += 1;
        if self.skipped.len() < 500 {
            self.skipped.push((path(), why));
        }
    }
}

fn set<T>(h: BorrowedHandle, class: FILE_INFO_BY_HANDLE_CLASS, t: &T) -> io::Result<()> {
    // SAFETY: cada chamador casa a classe com a struct dela; o tamanho limita a leitura.
    let ok = unsafe {
        SetFileInformationByHandle(
            h.as_raw_handle(),
            class,
            (&raw const *t).cast(),
            size_of::<T>() as u32,
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

pub(crate) fn key(h: BorrowedHandle) -> io::Result<FileKey> {
    let i: FILE_ID_INFO = info(h, FileIdInfo)?;
    Ok(FileKey {
        volume: i.VolumeSerialNumber,
        id: u128::from_le_bytes(i.FileId.Identifier),
    })
}
/// Identidade do que está em `path` agora, sem seguir link. Guarde na análise e passe a `open` ao apagar.
pub fn key_of(path: &Path) -> io::Result<FileKey> {
    key(nt::open_path(
        path,
        FILE_READ_ATTRIBUTES,
        nt::SHARE_ALL,
        FILE_FLAG_OPEN_REPARSE_POINT,
    )?
    .as_handle())
}

/// O caminho real do objeto (`\\?\C:\...`): links, nomes 8.3, `..`, subst e maiúsculas já resolvidos.
fn final_path(h: BorrowedHandle) -> io::Result<PathBuf> {
    let mut b = vec![0u16; 512];
    loop {
        // SAFETY: `b` vale pelo tamanho passado.
        let n = unsafe {
            let flags = FILE_NAME_NORMALIZED | VOLUME_NAME_DOS;
            GetFinalPathNameByHandleW(h.as_raw_handle(), b.as_mut_ptr(), b.len() as u32, flags)
        } as usize;
        if n == 0 {
            return Err(io::Error::last_os_error());
        }
        if n < b.len() {
            return Ok(OsString::from_wide(&b[..n]).into());
        }
        b.resize(n + 1, 0);
    }
}

/// Estritamente dentro de uma raiz permitida; nem dentro, nem igual, nem acima de uma pasta protegida.
/// Todos os caminhos precisam ser reais (`Path::canonicalize`): compara componente a componente, e na dúvida recusa.
pub fn guard(target: &Path, allowed: &[PathBuf], protected: &[PathBuf]) -> Result<(), Refused> {
    if let Some(p) = protected
        .iter()
        .find(|p| p.starts_with(target) || target.starts_with(p))
    {
        return Err(Refused::Protected(p.clone()));
    }
    // Mais de dois componentes: a raiz de um disco nunca serve de raiz permitida.
    if allowed
        .iter()
        .any(|a| target != a && target.starts_with(a) && a.components().count() > 2)
    {
        return Ok(());
    }
    Err(Refused::OutsideAllowed(target.into()))
}

const READ_DIR: u32 = FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | SYNCHRONIZE;
const DIR_ACCESS: u32 = DELETE | READ_DIR;

/// Um alvo que passou por todas as travas. Só `open` cria, então não há como apagar sem elas.
#[derive(Debug)]
pub struct Target {
    handle: OwnedHandle,
    path: PathBuf,
    real: PathBuf,
    attrs: u32,
    what: What,
    /// Onde a pasta está agora, depois de `set_aside`.
    aside: Option<PathBuf>,
}

/// Abre e confere tudo no mesmo handle: o que foi conferido é o que será apagado.
/// `allowed` e `protected` são caminhos comuns; aqui viram caminhos reais, a cada chamada. Um protegido que não
/// existe não tem o que proteger; um que existe e não pode ser resolvido faz a exclusão falhar.
pub fn open(
    path: &Path,
    expect: FileKey,
    what: What,
    allowed: &[PathBuf],
    protected: &[PathBuf],
) -> Result<Target, Error> {
    nt::expose_cloud_placeholders(); // a trava da nuvem não pode depender de alguém ter lembrado disto no `main`
    // Sem DELETE na pasta que fica: ela pode ser a pasta atual de um programa aberto.
    let access = if what == What::Whole {
        DIR_ACCESS
    } else {
        READ_DIR
    };
    // Sem FILE_SHARE_DELETE: ninguém renomeia nem troca a raiz enquanto a seguramos. Um arquivo não se divide com
    // ninguém: o Windows apagaria sem reclamar um que outro programa mantém aberto.
    let share = if path.is_dir() {
        FILE_SHARE_READ | FILE_SHARE_WRITE
    } else {
        FILE_SHARE_NONE
    };
    let handle = nt::open_path(path, access, share, FILE_FLAG_OPEN_REPARSE_POINT)?;
    let refuse = |r| Err(Error::Refused(r));
    let t: FILE_ATTRIBUTE_TAG_INFO = info(handle.as_handle(), FileAttributeTagInfo)?;
    if t.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return refuse(if is_cloud(t.ReparseTag) {
            Refused::Cloud
        } else {
            Refused::Link
        });
    }
    if key(handle.as_handle())? != expect {
        return refuse(Refused::Changed);
    }
    if what == What::Contents && t.FileAttributes & FILE_ATTRIBUTE_DIRECTORY == 0 {
        return refuse(Refused::NotADirectory);
    }
    let real = final_path(handle.as_handle())?;
    let allowed: Vec<_> = allowed.iter().flat_map(|p| p.canonicalize()).collect();
    let protected = protected
        .iter()
        .map(|p| p.canonicalize())
        .filter(|r| {
            !r.as_ref()
                .is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
        })
        .collect::<io::Result<Vec<_>>>()?;
    guard(&real, &allowed, &protected).map_err(Error::Refused)?;
    Ok(Target {
        handle,
        path: path.into(),
        real,
        attrs: t.FileAttributes,
        what,
        aside: None,
    })
}

/// IO_REPARSE_TAG_CLOUD, CLOUD_1..CLOUD_F
pub fn is_cloud(tag: u32) -> bool {
    tag & 0xFFFF_0FFF == 0x9000_001A
}

impl Target {
    /// Passo tudo-ou-nada para node_modules, target...: renomeia no lugar para `.faxina-<16 dígitos>`, e só dá certo se
    /// ninguém tem arquivo aberto nem programa carregado ali dentro. Não vê quem leu um arquivo e já o fechou (node,
    /// python): para esses, `lock::running_in` antes. Se `remove` não tirar nada, o nome volta.
    pub fn set_aside(&mut self, cancel: &AtomicBool) -> io::Result<()> {
        let id = key(self.handle.as_handle())?.id as u64;
        let name = format!(".faxina-{id:016x}");
        rename(self.handle.as_handle(), &self.real.with_file_name(&name))?;
        // O NTFS já recusou se houvesse arquivo aberto. Programa rodando não conta como aberto.
        if let Err(e) = self.nothing_loaded(cancel) {
            if self.restore().is_err() {
                // Nada foi apagado, mas a pessoa precisa saber onde a pasta ficou.
                let at = self.path.with_file_name(name);
                return Err(io::Error::other(format!("→ {}", at.display())));
            }
            return Err(e);
        }
        self.aside = Some(self.path.with_file_name(name));
        Ok(())
    }

    /// Um antivírus pode estar olhando, por um instante, o que acabamos de abrir.
    fn restore(&self) -> io::Result<()> {
        let mut r = rename(self.handle.as_handle(), &self.real);
        for _ in 0..20 {
            if r.is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
            r = rename(self.handle.as_handle(), &self.real);
        }
        r
    }

    /// Pedir para gravar num programa ou biblioteca em uso é recusado. Só pede: nada muda no arquivo.
    fn nothing_loaded(&self, cancel: &AtomicBool) -> io::Result<()> {
        let mut buf = DirBuf::new(64);
        // Reaberta, não copiada: a cópia dividiria a posição da listagem, e `remove` acharia a pasta vazia.
        let kind = FILE_DIRECTORY_FILE | FILE_SYNCHRONOUS_IO_NONALERT | FILE_OPEN_FOR_BACKUP_INTENT;
        let mut todo = vec![nt::open_at(self.handle.as_handle(), &[], READ_DIR, kind)?];
        while let Some(dir) = todo.pop() {
            if cancel.load(Relaxed) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            // O que não se deixa ler também não sai: `remove` conta.
            for i in read_dir(dir.as_handle(), &mut buf).unwrap_or_default() {
                if i.cloud || !(i.dir || is_code(&i.name)) {
                    continue;
                }
                let (access, kind) = if i.dir {
                    (READ_DIR, FILE_DIRECTORY_FILE | FILE_SYNCHRONOUS_IO_NONALERT)
                } else {
                    (FILE_WRITE_DATA, FILE_NON_DIRECTORY_FILE)
                };
                match nt::open_at(
                    dir.as_handle(),
                    &i.name,
                    access,
                    kind | FILE_OPEN_FOR_BACKUP_INTENT,
                ) {
                    Ok(h) if i.dir => {
                        let t: FILE_ATTRIBUTE_TAG_INFO = info(h.as_handle(), FileAttributeTagInfo)?;
                        if t.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT == 0 {
                            todo.push(h);
                        }
                    }
                    Err(e) if !i.dir && why(&e) == Why::InUse => return Err(e),
                    _ => {}
                }
            }
        }
        Ok(())
    }

    /// Apaga. O que não puder sair fica, com as pastas acima dele, e vai para o relatório; `cancel` para no próximo
    /// arquivo. `on_freed` recebe o total liberado até agora, no máximo umas dez vezes por segundo e uma vez no fim.
    pub fn remove(self, cancel: &AtomicBool, on_freed: &mut dyn FnMut(u64)) -> Report {
        let mut rep = Report::default();
        let gone = if self.attrs & FILE_ATTRIBUTE_DIRECTORY == 0 {
            !cancel.load(Relaxed)
                && self.root(
                    unlink(self.handle.as_handle(), self.attrs, &mut rep),
                    &mut rep,
                )
        } else {
            let emptied = self.empty(cancel, on_freed, &mut rep);
            emptied && self.what == What::Whole && {
                let r = dispose(self.handle.as_handle()).map_err(|e| why(&e));
                rep.removed += r.is_ok() as u64;
                self.root(r, &mut rep)
            }
        };
        // Meia pasta com o nome certo engana a ferramenta dona dela: o nome só volta se nada saiu.
        if let Some(aside) = self.aside.clone().filter(|_| !gone)
            && (rep.removed > 0 || self.restore().is_err())
        {
            for (p, _) in &mut rep.skipped {
                if let Ok(inside) = p.strip_prefix(&self.path) {
                    *p = aside.join(inside);
                }
            }
            rep.left = Some(aside);
        }
        on_freed(rep.freed);
        rep
    }
    fn root(&self, r: Result<(), Why>, rep: &mut Report) -> bool {
        r.map_err(|w| rep.skip(|| self.path.clone(), w)).is_ok()
    }

    /// Esvazia a pasta; verdadeiro se não sobrou nada. Pilha própria: a profundidade não estoura a da thread.
    fn empty(&self, cancel: &AtomicBool, on_freed: &mut dyn FnMut(u64), rep: &mut Report) -> bool {
        let mut buf = DirBuf::new(64);
        let root = self
            .handle
            .try_clone()
            .and_then(|dir| Ok((read_dir(dir.as_handle(), &mut buf)?, dir)));
        let (todo, dir) = match root {
            Ok(r) => r,
            Err(e) => return self.root(Err(why(&e)), rep),
        };
        let mut told: Option<Instant> = None;
        let mut stack = vec![Frame {
            dir,
            name: OsString::new(),
            todo,
            kept: false,
        }];
        let path = |s: &[Frame], last: &OsString| {
            let mut p = self.path.clone();
            p.extend(s.iter().skip(1).map(|f| &f.name).chain([last]));
            p
        };
        while let Some(top) = stack.last_mut() {
            if cancel.load(Relaxed) {
                return false;
            }
            let Some(item) = top.todo.pop() else {
                let f = stack.pop().unwrap();
                let Some(up) = stack.last_mut() else {
                    return !f.kept;
                };
                match if f.kept {
                    Ok(false)
                } else {
                    dispose(f.dir.as_handle()).map(|()| true)
                } {
                    Ok(true) => rep.removed += 1,
                    Ok(false) => up.kept = true,
                    Err(e) => {
                        up.kept = true;
                        rep.skip(|| path(&stack, &f.name), why(&e));
                    }
                }
                continue;
            };
            let name = OsString::from_wide(&item.name);
            match remove_one(top.dir.as_handle(), &item, &mut buf, rep) {
                Ok(None) => {}
                Ok(Some((dir, todo))) => stack.push(Frame {
                    dir,
                    name,
                    todo,
                    kept: false,
                }),
                Err(w) => {
                    top.kept = true;
                    rep.skip(|| path(&stack, &name), w);
                }
            }
            if rep.freed > 0 && told.is_none_or(|t| t.elapsed() > Duration::from_millis(100)) {
                told = Some(Instant::now());
                on_freed(rep.freed);
            }
        }
        true
    }
}

struct Frame {
    dir: OwnedHandle,
    name: OsString,
    todo: Vec<Item>,
    kept: bool,
}
struct Item {
    name: Vec<u16>,
    dir: bool,
    cloud: bool,
}

/// `Some` = uma pasta de verdade, aberta e listada, a esvaziar primeiro.
fn remove_one(
    parent: BorrowedHandle,
    item: &Item,
    buf: &mut DirBuf,
    rep: &mut Report,
) -> Result<Option<(OwnedHandle, Vec<Item>)>, Why> {
    if item.cloud {
        return Err(Why::Cloud); // apagar numa pasta sincronizada apaga na nuvem também
    }
    // O tipo vai na abertura: um arquivo trocado por pasta desde a listagem (ou o contrário) não abre.
    let (access, opts) = if item.dir {
        (
            DIR_ACCESS,
            FILE_DIRECTORY_FILE | FILE_SYNCHRONOUS_IO_NONALERT,
        )
    } else {
        (DELETE | FILE_READ_ATTRIBUTES, FILE_NON_DIRECTORY_FILE)
    };
    let h = match nt::open_at(
        parent,
        &item.name,
        access,
        opts | FILE_OPEN_FOR_BACKUP_INTENT,
    ) {
        Ok(h) => h,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None), // já sumiu
        Err(e) => return Err(why(&e)),
    };
    // Perguntado ao handle, não à listagem: uma pasta trocada por junction aparece aqui.
    let t: FILE_ATTRIBUTE_TAG_INFO =
        info(h.as_handle(), FileAttributeTagInfo).map_err(|e| why(&e))?;
    let link = t.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0;
    if link && is_cloud(t.ReparseTag) {
        return Err(Why::Cloud);
    }
    if item.dir && !link {
        let todo = read_dir(h.as_handle(), buf).map_err(|e| why(&e))?;
        return Ok(Some((h, todo)));
    }
    unlink(h.as_handle(), t.FileAttributes, rep)?;
    Ok(None)
}

fn unlink(h: BorrowedHandle, attrs: u32, rep: &mut Report) -> Result<(), Why> {
    let size = nt::file_size(h, attrs);
    dispose(h).map_err(|e| why(&e))?;
    rep.removed += 1;
    if let Ok((s, physical)) = size
        && s.NumberOfLinks == 1
    {
        rep.freed += physical; // só o último nome devolve o espaço
    }
    Ok(())
}

fn read_dir(h: BorrowedHandle, buf: &mut DirBuf) -> io::Result<Vec<Item>> {
    let mut v = vec![];
    while nt::list(h, buf, |e| {
        v.push(Item {
            name: e.name.to_vec(),
            dir: e.is_dir(),
            cloud: e.is_remote() || is_cloud(e.tag),
        })
    })? {}
    Ok(v)
}

fn dispose(h: BorrowedHandle) -> io::Result<()> {
    let ex = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_FLAG_DELETE
            | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS
            | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE,
    };
    match set(h, FileDispositionInfoEx, &ex) {
        // exFAT, FAT32, SMB, ReFS antigo: sem exclusão POSIX. Um arquivo somente leitura então fica, como negado.
        Err(e)
            if matches!(
                e.raw_os_error().map(|c| c as u32),
                Some(ERROR_INVALID_PARAMETER | ERROR_INVALID_FUNCTION | ERROR_NOT_SUPPORTED)
            ) =>
        {
            set(
                h,
                FileDispositionInfo,
                &FILE_DISPOSITION_INFO { DeleteFile: true },
            )
        }
        r => r,
    }
}

/// Arquivos que o Windows carrega como programa.
fn is_code(name: &[u16]) -> bool {
    let name = OsString::from_wide(name);
    let kind = Path::new(&name).extension();
    kind.is_some_and(|x| {
        ["exe", "dll", "node", "pyd"]
            .iter()
            .any(|k| x.eq_ignore_ascii_case(k))
    })
}

fn why(e: &io::Error) -> Why {
    match e.raw_os_error().map(|c| c as u32) {
        Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION | ERROR_USER_MAPPED_FILE) => Why::InUse,
        Some(ERROR_ACCESS_DENIED) => Why::Denied,
        c => Why::Other(c.unwrap_or(0) as i32),
    }
}

fn rename(h: BorrowedHandle, to: &Path) -> io::Result<()> {
    let name: Vec<u16> = to.as_os_str().encode_wide().collect();
    let at = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
    let bytes = (at + name.len() * 2 + 2).max(size_of::<FILE_RENAME_INFO>());
    let mut b = vec![0u64; bytes.div_ceil(8)]; // zerado: ReplaceIfExists = falso, RootDirectory = nulo
    // SAFETY: `b` está alinhado em 8 e cabe o cabeçalho, o nome e um zero no fim.
    let ok = unsafe {
        let p = b.as_mut_ptr().cast::<FILE_RENAME_INFO>();
        (*p).FileNameLength = name.len() as u32 * 2;
        std::ptr::copy_nonoverlapping(
            name.as_ptr(),
            b.as_mut_ptr().cast::<u8>().add(at).cast(),
            name.len(),
        );
        SetFileInformationByHandle(h.as_raw_handle(), FileRenameInfo, p.cast(), bytes as u32)
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn guard_fails_closed() {
        let p = |s: &str| PathBuf::from(s);
        let allowed = [
            p(r"\\?\C:\Users\a\proj"),
            p(r"\\?\C:\Users\a\AppData\Local\Temp"),
            p(r"\\?\C:\"),
        ];
        let prot = [p(r"\\?\C:\Windows"), p(r"\\?\C:\Users\a\.ssh")];
        let g = |s: &str| guard(Path::new(s), &allowed, &prot);
        assert_eq!(g(r"\\?\C:\Users\a\proj\x\node_modules"), Ok(()));
        assert!(g(r"\\?\C:\Users\a\proj").is_err()); // a própria raiz
        assert!(g(r"\\?\C:\Users\a\proj2\node_modules").is_err()); // componentes inteiros, não prefixo de texto
        assert!(g(r"\\?\C:\Users\a").is_err()); // acima de uma protegida
        assert!(g(r"\\?\C:\Windows\Temp").is_err());
        assert!(g(r"\\?\C:\anything").is_err()); // a raiz do disco nunca é raiz permitida
        assert!(g(r"C:\Users\a\proj\x").is_err()); // não é um caminho real
        assert!(g(r"\\?\C:\USERS\A\PROJ\x").is_err());
    }
    #[test]
    fn cloud_tags() {
        assert!(
            is_cloud(0x9000_001A)
                && is_cloud(0x9000_601A)
                && !is_cloud(0xA000_0003)
                && !is_cloud(0x8000_0017)
        );
    }
}
