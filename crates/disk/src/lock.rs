//! Quem está usando um caminho: Restart Manager para um lote de arquivos, FileProcessIdsUsingFile para um handle só
//! (serve também para pastas).
use crate::nt;
use std::io;
use std::mem::offset_of;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::null;
use windows_sys::Wdk::Storage::FileSystem::{
    FileProcessIdsUsingFileInformation, NtQueryInformationFile,
};
use windows_sys::Wdk::System::SystemServices::FILE_PROCESS_IDS_USING_FILE_INFORMATION;
use windows_sys::Wdk::System::Threading::{
    NtQueryInformationProcess, ProcessBasicInformation, ProcessCommandLineInformation,
};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;
use windows_sys::Win32::System::RestartManager::*;
use windows_sys::Win32::System::Threading::*;

/// Quem segura estes caminhos, com até três programas acima: "bun.exe (12345) ← claude.exe".
/// Para depois de uma exclusão que falhou: passe os caminhos de `Report::skipped` ou a pasta que não abriu.
/// Sem repetição, no máximo 10; vazio = não deu para saber. Uma pasta só mostra quem está nela, não nos arquivos dentro.
pub fn who_holds(paths: &[PathBuf]) -> Vec<String> {
    // O Restart Manager falha no lote inteiro por causa de uma pasta ou de um caminho acima de 260 caracteres.
    let (alone, files): (Vec<&Path>, Vec<&Path>) = paths
        .iter()
        .map(PathBuf::as_path)
        .partition(|p| p.is_dir() || p.as_os_str().encode_wide().count() >= 260);
    let files = &files[..files.len().min(500)];
    let mut found: Vec<(u32, String)> = vec![];
    let mut one_by_one = alone;
    match holders(files) {
        // Entre a resposta e agora o Windows pode ter dado o mesmo número a outro processo.
        Ok(h) => found.extend(
            h.into_iter()
                .filter(|h| started(h.pid).is_none_or(|t| t == h.started))
                .map(|h| (h.pid, h.service)),
        ),
        Err(_) => one_by_one.extend(files),
    }
    // Cada pergunta dessas custa de 50 a 700 ms.
    for p in one_by_one.iter().take(4) {
        let h = nt::open_path(
            p,
            FILE_READ_ATTRIBUTES,
            nt::SHARE_ALL,
            FILE_FLAG_OPEN_REPARSE_POINT,
        );
        let pids = h
            .and_then(|h| pids_using(h.as_handle()))
            .unwrap_or_default();
        found.extend(pids.into_iter().map(|p| (p, String::new())));
    }
    found.sort();
    found.dedup_by_key(|f| f.0);
    let all = processes().unwrap_or_default();
    found
        .iter()
        .take(10)
        .filter_map(|(pid, service)| describe(&chain(&all, *pid, started), service))
        .collect()
}

fn describe(chain: &[&Proc], service: &str) -> Option<String> {
    let (first, up) = chain.split_first()?;
    let name = if service.is_empty() {
        &first.exe
    } else {
        service
    }; // "svchost.exe" não diz nada
    let mut s = format!("{name} ({})", first.pid);
    let mut last = &first.exe;
    // Acima destes está o próprio Windows, não quem abriu o programa.
    let system = [
        "explorer.exe",
        "services.exe",
        "svchost.exe",
        "wininit.exe",
        "winlogon.exe",
        "userinit.exe",
    ];
    let mut shown = 0;
    for p in up
        .iter()
        .take_while(|p| !system.contains(&p.exe.to_ascii_lowercase().as_str()))
    {
        if &p.exe != last && shown < 3 {
            s += &format!(" ← {}", p.exe);
            shown += 1;
        }
        last = &p.exe;
    }
    Some(s)
}

/// Processos com exatamente este arquivo ou pasta aberto (a pasta atual de um processo conta).
fn pids_using(h: BorrowedHandle) -> io::Result<Vec<u32>> {
    let mut buf = vec![0usize; 512];
    loop {
        let mut iosb = IO_STATUS_BLOCK::default();
        let len = (buf.len() * size_of::<usize>()) as u32;
        // SAFETY: `buf` está alinhado como ponteiro e vale por `len` bytes.
        let st = unsafe {
            let class = FileProcessIdsUsingFileInformation;
            NtQueryInformationFile(
                h.as_raw_handle(),
                &mut iosb,
                buf.as_mut_ptr().cast(),
                len,
                class,
            )
        };
        if st == STATUS_INFO_LENGTH_MISMATCH && buf.len() < 1 << 20 {
            buf.resize(buf.len() * 4, 0);
            continue;
        }
        if st < 0 {
            // SAFETY: só traduz um número.
            return Err(io::Error::from_raw_os_error(
                unsafe { RtlNtStatusToDosError(st) } as i32,
            ));
        }
        let first =
            offset_of!(FILE_PROCESS_IDS_USING_FILE_INFORMATION, ProcessIdList) / size_of::<usize>();
        let n = buf[0] as u32 as usize;
        return Ok(buf[first..].iter().take(n).map(|&p| p as u32).collect());
    }
}

struct Holder {
    pid: u32,
    started: u64,
    service: String,
}

struct Session(u32);
impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: a sessão é nossa e termina uma vez só.
        unsafe { RmEndSession(self.0) };
    }
}

/// Só arquivos: uma pasta no lote faz RmGetList falhar. Nunca chamar RmShutdown nem RmRestart: aqui só se pergunta.
fn holders(files: &[&Path]) -> io::Result<Vec<Holder>> {
    if files.is_empty() {
        return Ok(vec![]);
    }
    let files: Vec<Vec<u16>> = files
        .iter()
        .map(|f| f.as_os_str().encode_wide().chain([0]).collect())
        .collect();
    let ptrs: Vec<_> = files.iter().map(|f| f.as_ptr()).collect();
    let ck = |e: u32| {
        if e == 0 {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(e as i32))
        }
    };
    let (mut s, mut key) = (0u32, [0u16; CCH_RM_SESSION_KEY as usize + 1]);
    // SAFETY: `key` tem o tamanho exigido; os nomes terminam em zero e vivem até o fim; `info` vale por `got` itens.
    unsafe {
        ck(RmStartSession(&mut s, 0, key.as_mut_ptr()))?;
        let s = Session(s);
        ck(RmRegisterResources(
            s.0,
            ptrs.len() as u32,
            ptrs.as_ptr(),
            0,
            null(),
            0,
            null(),
        ))?;
        let mut info: Vec<RM_PROCESS_INFO> = vec![Default::default(); 16];
        for _ in 0..5 {
            let (mut needed, mut got, mut reasons) = (0, info.len() as u32, 0);
            match RmGetList(s.0, &mut needed, &mut got, info.as_mut_ptr(), &mut reasons) {
                ERROR_MORE_DATA => info.resize(needed as usize + 8, Default::default()), // cresce entre chamadas
                0 => {
                    let holder = |p: &RM_PROCESS_INFO| Holder {
                        pid: p.Process.dwProcessId,
                        started: ft(p.Process.ProcessStartTime),
                        service: wide(&p.strServiceShortName),
                    };
                    return Ok(info[..got as usize].iter().map(holder).collect());
                }
                e => ck(e)?,
            }
        }
    }
    Err(io::Error::from_raw_os_error(ERROR_MORE_DATA as i32))
}

pub struct Proc {
    pub pid: u32,
    pub ppid: u32,
    pub exe: String,
}

/// Todos os processos abertos.
pub fn processes() -> io::Result<Vec<Proc>> {
    // SAFETY: o handle é nosso e `e.dwSize` diz o tamanho da struct.
    unsafe {
        let h = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if h == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        let h = OwnedHandle::from_raw_handle(h);
        let mut e = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let (mut out, mut ok) = (vec![], Process32FirstW(h.as_raw_handle(), &mut e));
        while ok != 0 {
            out.push(Proc {
                pid: e.th32ProcessID,
                ppid: e.th32ParentProcessID,
                exe: wide(&e.szExeFile),
            });
            ok = Process32NextW(h.as_raw_handle(), &mut e);
        }
        Ok(out)
    }
}

/// Um programa aberto. Os textos vêm como `plain` os deixa, prontos para comparar.
pub struct Program {
    pid: u32,
    image: String,
    line: String,
    /// A pasta em que ele está; vazio quando o Windows não deixa ler.
    cwd: String,
}

/// Todos os programas abertos que o Windows deixa consultar.
pub fn programs() -> Vec<Program> {
    let all = processes().unwrap_or_default().into_iter();
    all.filter_map(|p| {
        // SAFETY: só números; o handle devolvido é nosso.
        let open = |access| unsafe {
            let h = OpenProcess(access, 0, p.pid);
            (!h.is_null()).then(|| OwnedHandle::from_raw_handle(h))
        };
        let look = PROCESS_QUERY_LIMITED_INFORMATION;
        let h = open(look | PROCESS_VM_READ).or_else(|| open(look))?;
        Some(Program {
            pid: p.pid,
            image: plain(&image(h.as_handle()).unwrap_or_default()),
            line: plain(&command_line(h.as_handle()).unwrap_or_default()),
            cwd: plain(&current_dir(h.as_handle()).unwrap_or_default()),
        })
    })
    .collect()
}

/// Tira quem pergunta: `faxina simulate <projeto>` cita a pasta sem usá-la, e quem o chamou repete a mesma linha.
pub fn without_asker(mut programs: Vec<Program>) -> Vec<Program> {
    let all = processes().unwrap_or_default();
    let me = std::process::id();
    let (mut at, mut above) = (me, vec![]);
    while let Some(p) = all.iter().find(|p| p.pid == at)
        && !above.contains(&p.ppid)
    {
        at = p.ppid;
        above.push(at);
    }
    programs.retain(|p| p.pid != me);
    for p in &mut programs {
        if above.contains(&p.pid) {
            p.line.clear();
        }
    }
    programs
}

/// Quem roda ou está dentro desta pasta, ou a cita na linha de comando. O node e o python leem um script e o fecham:
/// nenhum arquivo fica preso, mas o próximo `require` quebra se a pasta sumir.
pub fn running_in(programs: &[Program], dir: &Path) -> Vec<String> {
    let mut names = vec![plain(&dir.to_string_lossy())];
    names.extend(dir.canonicalize().map(|p| plain(&p.to_string_lossy())));
    let cites = |text: &str| {
        names.iter().any(|n| {
            text.match_indices(n.as_str()).any(|(at, _)| {
                let next = text[at + n.len()..].chars().next();
                next.is_none_or(|c| !c.is_alphanumeric() && !"-_.".contains(c))
            })
        })
    };
    let hits = programs
        .iter()
        .filter(|p| cites(&p.image) || cites(&p.line) || cites(&p.cwd));
    let hits: Vec<u32> = hits.map(|p| p.pid).take(10).collect();
    if hits.is_empty() {
        return vec![];
    }
    let all = processes().unwrap_or_default();
    hits.iter()
        .filter_map(|&pid| describe(&chain(&all, pid, started), ""))
        .collect()
}

/// Minúsculas, só `\`, sem barra dobrada (caminhos dentro de JSON) nem o prefixo dos caminhos reais.
fn plain(s: &str) -> String {
    let s = s.to_lowercase().replace('/', r"\").replace(r"\\?\", "");
    s.replace(r"\\", r"\")
}

/// O caminho completo do executável.
pub(crate) fn image(h: BorrowedHandle) -> io::Result<String> {
    let mut b = vec![0u16; 32768];
    let mut n = b.len() as u32;
    // SAFETY: `n` limita a escrita em `b`.
    let ok = unsafe {
        QueryFullProcessImageNameW(
            h.as_raw_handle(),
            PROCESS_NAME_WIN32,
            b.as_mut_ptr(),
            &mut n,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(String::from_utf16_lossy(&b[..n as usize]))
}

fn command_line(h: BorrowedHandle) -> Option<String> {
    // Um UNICODE_STRING seguido do texto, que tem no máximo 32767 letras.
    let mut b = vec![0u64; 8200];
    // SAFETY: `b` está alinhado e vale pelo tamanho dito; em caso de sucesso `Buffer` aponta para dentro dele.
    unsafe {
        let len = size_of_val(&b[..]) as u32;
        let (to, mut used) = (b.as_mut_ptr().cast(), 0);
        let class = ProcessCommandLineInformation;
        if NtQueryInformationProcess(h.as_raw_handle(), class, to, len, &mut used) < 0 {
            return None;
        }
        let s = &*b.as_ptr().cast::<UNICODE_STRING>();
        let text = (!s.Buffer.is_null())
            .then(|| std::slice::from_raw_parts(s.Buffer, s.Length as usize / 2))?;
        Some(String::from_utf16_lossy(text))
    }
}

/// A pasta atual de um processo mora na memória dele: PEB, parâmetros, texto. Só 64 bits, como o próprio Faxina.
fn current_dir(h: BorrowedHandle) -> Option<String> {
    const PARAMETERS: usize = 0x20;
    const CURRENT_DIRECTORY: usize = 0x38;
    let read = |at: usize, to: &mut [u8]| {
        let mut got = 0;
        // SAFETY: escreve no máximo `to.len()` bytes em `to`; endereço ruim no outro processo só devolve erro.
        let ok = unsafe {
            ReadProcessMemory(
                h.as_raw_handle(),
                at as _,
                to.as_mut_ptr().cast(),
                to.len(),
                &mut got,
            )
        };
        (ok != 0 && got == to.len()).then_some(())
    };
    let pointer = |at: usize| {
        let mut b = [0; 8];
        read(at, &mut b)?;
        Some(u64::from_le_bytes(b) as usize)
    };
    let mut info = PROCESS_BASIC_INFORMATION::default();
    // SAFETY: a estrutura é a que esta classe devolve, com o tamanho dela.
    let st = unsafe {
        NtQueryInformationProcess(
            h.as_raw_handle(),
            ProcessBasicInformation,
            (&raw mut info).cast(),
            size_of_val(&info) as u32,
            &mut 0,
        )
    };
    if st < 0 {
        return None;
    }
    let at = pointer(info.PebBaseAddress as usize + PARAMETERS)? + CURRENT_DIRECTORY;
    let mut len = [0; 2];
    read(at, &mut len)?;
    let mut text = vec![0; u16::from_le_bytes(len) as usize];
    read(pointer(at + 8)?, &mut text)?;
    let text: Vec<u16> = text
        .as_chunks()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    Some(String::from_utf16_lossy(&text))
}

/// Quando o processo começou (FILETIME); `None` se já acabou ou é protegido.
fn started(pid: u32) -> Option<u64> {
    // SAFETY: o handle é nosso e os quatro ponteiros vivem além da chamada.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let h = OwnedHandle::from_raw_handle(h);
        let mut t = [FILETIME::default(); 4];
        let [c, e, k, u] = &mut t;
        (GetProcessTimes(h.as_raw_handle(), c, e, k, u) != 0).then(|| ft(t[0]))
    }
}

/// [quem segura, pai, avô...]. O Windows reaproveita números e não limpa o do pai: um "pai" mais novo é um estranho.
fn chain(procs: &[Proc], pid: u32, started: impl Fn(u32) -> Option<u64>) -> Vec<&Proc> {
    let mut out: Vec<&Proc> = vec![];
    let mut cur = pid;
    while let Some(p) = procs.iter().find(|p| p.pid == cur) {
        if cur == 0 || out.iter().any(|q| q.pid == cur) {
            break;
        }
        if let Some(child) = out.last() {
            match (started(cur), started(child.pid)) {
                (Some(a), Some(b)) if a <= b => {}
                _ => break,
            }
        }
        out.push(p);
        cur = p.ppid;
    }
    out
}

fn ft(t: FILETIME) -> u64 {
    (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64
}
fn wide(s: &[u16]) -> String {
    String::from_utf16_lossy(&s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())])
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(pid: u32, ppid: u32, exe: &str) -> Proc {
        Proc {
            pid,
            ppid,
            exe: exe.into(),
        }
    }
    #[test]
    fn chain_stops_at_reused_pid_and_cycles() {
        let v = [p(10, 20, ""), p(20, 30, ""), p(30, 10, "")];
        let ids =
            |t: fn(u32) -> Option<u64>| chain(&v, 10, t).iter().map(|p| p.pid).collect::<Vec<_>>();
        assert_eq!(ids(|p| Some(100 - p as u64)), [10, 20, 30]); // mais velho para cima, ciclo cortado
        assert_eq!(ids(|p| Some(p as u64)), [10]); // "pai" mais novo que o filho
    }
    /// Só o Restart Manager, sem o plano B, e um caminho longo no lote sem estragar a resposta do curto.
    #[test]
    fn restart_manager_and_long_paths() {
        let dir = std::env::temp_dir().join(format!("faxina-test-rm-{}", std::process::id()));
        let long = dir.join("n".repeat(60)).join("n".repeat(200));
        std::fs::create_dir_all(&long).unwrap();
        let (a, b) = (dir.join("a"), long.join("b"));
        let (held_a, held_b) = (
            std::fs::File::create(&a).unwrap(),
            std::fs::File::create(&b).unwrap(),
        );
        let me = |h: &Vec<Holder>| h.iter().any(|h| h.pid == std::process::id());
        let short = holders(&[&a]).map(|h| me(&h));
        drop(held_b);
        let who = who_holds(&[b, a]);
        drop(held_a);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(matches!(short, Ok(true)), "{short:?}");
        assert!(
            who[0].contains(&format!("({})", std::process::id())),
            "{who:?}"
        );
    }
    #[test]
    fn a_path_is_cited_only_whole() {
        let line = r#""C:\\node.exe" "C:/T/_npx/ABC/x.js""#;
        let me = [Program {
            pid: std::process::id(),
            image: String::new(),
            line: plain(line),
            cwd: String::new(),
        }];
        let hit = |p: &str| !running_in(&me, Path::new(p)).is_empty();
        assert!(hit(r"C:\t\_npx\abc") && hit(r"\\?\C:\T\_npx") && hit(r"C:\t\_npx\abc\x.js"));
        assert!(!hit(r"C:\t\_npx\ab") && !hit(r"C:\t\_npx\abc\x"));
    }
    #[test]
    fn own_program_is_listed_with_its_arguments() {
        let exe = std::env::current_exe().unwrap();
        let me = std::process::id();
        let all = programs();
        let p = all.iter().find(|p| p.pid == me).unwrap();
        assert_eq!(p.image, plain(&exe.to_string_lossy()));
        assert!(
            p.line
                .contains(&*plain(&exe.file_stem().unwrap().to_string_lossy()))
        );
    }
    #[test]
    fn who_asks_does_not_count_as_using_the_folder() {
        let me = std::process::id();
        let all = processes().unwrap();
        let above = all.iter().find(|p| p.pid == me).unwrap().ppid;
        let dir = Path::new(r"C:\nao\existe\app");
        let citing = |pid, cwd: &str| Program {
            pid,
            image: String::new(),
            line: plain(&format!(
                r#"faxina simulate "node_modules:{}""#,
                dir.display()
            )),
            cwd: plain(cwd),
        };
        let left = |list| running_in(&without_asker(list), dir).len();
        assert_eq!(running_in(&[citing(me, "")], dir).len(), 1);
        assert_eq!(left(vec![citing(me, ""), citing(above, "")]), 0);
        // Quem chamou e está mesmo dentro da pasta conta, assim como qualquer outro programa.
        assert_eq!(left(vec![citing(above, r"C:\nao\existe\app")]), 1);
        assert_eq!(left(vec![citing(4, "")]), 1);
    }
    /// `node server.js` aberto na pasta não a cita em lugar nenhum.
    #[test]
    fn a_program_inside_the_folder_counts() {
        let dir = std::env::temp_dir().join(format!("faxina-test-cwd-{}", std::process::id()));
        let inside = dir.join("apps").join("api");
        std::fs::create_dir_all(&inside).unwrap();
        let mut child = std::process::Command::new("cmd")
            .arg("/k")
            .current_dir(&inside)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let mut by = vec![];
        for _ in 0..50 {
            by = running_in(&programs(), &dir);
            if !by.is_empty() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        child.kill().unwrap();
        child.wait().unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(
            by.iter().any(|b| b.contains(&format!("({})", child.id()))),
            "{by:?}"
        );
    }
    #[test]
    fn own_chain_is_live() {
        let all = processes().unwrap();
        assert!(chain(&all, std::process::id(), started).len() >= 2);
    }
    #[test]
    fn description_skips_repeats_and_windows_itself() {
        let v = [
            p(1, 2, "ra.exe"),
            p(2, 3, "Code.exe"),
            p(3, 4, "Code.exe"),
            p(4, 5, "Explorer.EXE"),
            p(5, 0, "userinit.exe"),
        ];
        let c = chain(&v, 1, |_| Some(1));
        assert_eq!(describe(&c, "").unwrap(), "ra.exe (1) ← Code.exe");
        assert_eq!(describe(&c, "Spooler").unwrap(), "Spooler (1) ← Code.exe");
        assert_eq!(describe(&[], ""), None);
    }
}
