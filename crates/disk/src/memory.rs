//! Quem está usando a memória agora. Só lê: uma foto do momento, a mesma conta do Gerenciador de Tarefas.
use crate::lock::{Proc, chain, image, wide};
use std::collections::{HashMap, HashSet};
use std::io;
use std::os::windows::io::{AsHandle, FromRawHandle, OwnedHandle};
use std::ptr::null_mut;
use windows_sys::Wdk::System::SystemInformation::{
    NtQuerySystemInformation, SystemProcessInformation,
};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_sys::Win32::System::WindowsProgramming::SYSTEM_PROCESS_INFORMATION;

/// Um programa e tudo o que ele abriu.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Using {
    /// O nome que o programa dá a si mesmo; sem um, o do executável.
    pub name: String,
    /// O executável, sem `.exe`. Vazio = o próprio Windows.
    pub exe: String,
    pub bytes: u64,
    pub processes: usize,
    /// Os outros programas que ele abriu, do que mais usa para o que menos usa.
    pub with: Vec<String>,
}

/// (total, livre), em bytes. "Livre" inclui o cache, que o Windows devolve na hora.
pub fn ram() -> Option<(u64, u64)> {
    let mut m = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `dwLength` diz o tamanho da estrutura.
    (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then_some((m.ullTotalPhys, m.ullAvailPhys))
}

/// Do que mais usa para o que menos usa. Vazio = o Windows não respondeu. Ler o nome de cada um demora, então só os
/// `named` primeiros têm mais que o do executável.
pub fn using(named: usize) -> Vec<Using> {
    let all = snapshot().unwrap_or_default();
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let windows = format!(r"{}\", windows.to_lowercase());
    let paths: HashMap<u32, String> = all
        .iter()
        .filter_map(|u| Some((u.at.pid, path(u.at.pid)?)))
        .collect();
    let mut out = grouped(&all, |p| match paths.get(&p.pid) {
        Some(at) => at.to_lowercase().starts_with(&windows),
        None => is_windows(&p.exe, &place(p.pid).unwrap_or_default(), &windows),
    });
    for (u, pid) in out.iter_mut().take(named) {
        if let Some(name) = paths.get(pid).and_then(|p| description(p)) {
            u.name = name;
        }
    }
    out.into_iter().map(|(u, _)| u).collect()
}

/// De um processo que não se deixa abrir. `place` vem como `\Device\HarddiskVolume3\Windows\...`, e `windows` como
/// `c:\windows\`.
fn is_windows(exe: &str, place: &str, windows: &str) -> bool {
    let place = place.to_lowercase();
    let inside = place
        .strip_prefix(r"\device\")
        .and_then(|p| p.split_once('\\'));
    match inside {
        Some((_, rest)) => windows
            .split_once('\\')
            .is_some_and(|(_, dir)| rest.starts_with(dir)),
        // Sem arquivo é um pedaço do Windows, menos as máquinas virtuais, como a do WSL.
        None => short(exe) == exe && !exe.starts_with("vmmem"),
    }
}

struct Used {
    at: Proc,
    start: u64,
    bytes: u64,
}

/// Junta cada processo ao programa mais alto que levou a ele, fora os do Windows (`own`). Com cada grupo vai o número de quem o abriu.
fn grouped(all: &[Used], own: impl Fn(&Proc) -> bool) -> Vec<(Using, u32)> {
    let procs: Vec<Proc> = all.iter().map(|u| u.at.clone()).collect();
    let starts: HashMap<u32, u64> = all.iter().map(|u| (u.at.pid, u.start)).collect();
    let own: HashSet<u32> = procs.iter().filter(|p| own(p)).map(|p| p.pid).collect();
    let mut groups: HashMap<String, (String, u32, Vec<&Used>)> = HashMap::new();
    for u in all {
        // Um terminal do Windows no meio não separa ninguém. A área de trabalho sim: ela abre quase tudo.
        let top = chain(&procs, u.at.pid, |pid| starts.get(&pid).copied())
            .into_iter()
            .take_while(|p| !(own.contains(&p.pid) && p.exe.eq_ignore_ascii_case("explorer.exe")))
            .filter(|p| !own.contains(&p.pid))
            .last();
        let (exe, pid) = top.map_or((String::new(), 0), |p| (short(&p.exe), p.pid));
        let g = groups.entry(exe.to_lowercase());
        g.or_insert((exe, pid, vec![])).2.push(u);
    }
    let mut out: Vec<_> = groups
        .into_values()
        .map(|(exe, pid, all)| {
            let mut with: HashMap<String, u64> = HashMap::new();
            for u in all.iter().filter(|u| !own.contains(&u.at.pid)) {
                *with.entry(short(&u.at.exe)).or_default() += u.bytes;
            }
            let mut with: Vec<_> = with.into_iter().filter(|(n, _)| *n != exe).collect();
            with.sort_by(|a, b| (b.1, &a.0).cmp(&(a.1, &b.0)));
            let one = Using {
                name: exe.clone(),
                exe,
                bytes: all.iter().map(|u| u.bytes).sum(),
                processes: all.len(),
                with: with.into_iter().map(|(n, _)| n).collect(),
            };
            (one, pid)
        })
        .collect();
    out.sort_by(|(a, _), (b, _)| (b.bytes, &a.exe).cmp(&(a.bytes, &b.exe)));
    out
}

pub(crate) fn short(exe: &str) -> String {
    let cut = exe.len().saturating_sub(4);
    let end = exe
        .get(cut..)
        .is_some_and(|e| e.eq_ignore_ascii_case(".exe"));
    exe[..if end { cut } else { exe.len() }].to_owned()
}

/// Todos de uma vez, também os que o Windows não deixa abrir.
fn snapshot() -> io::Result<Vec<Used>> {
    let mut b = vec![0u64; 1 << 17];
    loop {
        let size = size_of_val(&b[..]);
        // SAFETY: `b` está alinhado e vale pelo tamanho dito.
        let st = unsafe {
            NtQuerySystemInformation(
                SystemProcessInformation,
                b.as_mut_ptr().cast(),
                size as u32,
                null_mut(),
            )
        };
        if st >= 0 {
            break;
        }
        if st != STATUS_INFO_LENGTH_MISMATCH || b.len() > 1 << 23 {
            // SAFETY: só traduz um número.
            return Err(io::Error::from_raw_os_error(
                unsafe { RtlNtStatusToDosError(st) } as i32,
            ));
        }
        b.resize(b.len() * 2, 0);
    }
    let (mut out, mut at) = (vec![], 0);
    loop {
        // SAFETY: o Windows encadeou as estruturas dentro de `b`, alinhadas, e os nomes também moram nele.
        let (p, exe) = unsafe {
            let p = &*b.as_ptr().byte_add(at).cast::<SYSTEM_PROCESS_INFORMATION>();
            let n = &p.ImageName;
            let name = (!n.Buffer.is_null())
                .then(|| std::slice::from_raw_parts(n.Buffer, n.Length as usize / 2));
            (p, wide(name.unwrap_or_default()))
        };
        // A Microsoft documenta este pedaço só como "reservado": o conjunto de trabalho particular abre e o início do
        // processo vem 24 bytes depois. São os números que o Gerenciador de Tarefas usa.
        let n = |at: usize| u64::from_le_bytes(std::array::from_fn(|i| p.Reserved1[at + i]));
        out.push(Used {
            at: Proc {
                pid: p.UniqueProcessId as usize as u32,
                ppid: p.Reserved2 as usize as u32,
                exe,
            },
            bytes: n(0),
            start: n(24),
        });
        if p.NextEntryOffset == 0 {
            return Ok(out);
        }
        at += p.NextEntryOffset as usize;
    }
}

fn path(pid: u32) -> Option<String> {
    // SAFETY: só números; o handle devolvido é nosso.
    let h = unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        (!h.is_null()).then(|| OwnedHandle::from_raw_handle(h))?
    };
    image(h.as_handle()).ok()
}

/// Onde está o arquivo de um processo, sem abri-lo. Vale também para os que pedem administrador.
fn place(pid: u32) -> Option<String> {
    /// `SystemProcessIdInformation`, que a Microsoft não documenta.
    const CLASS: i32 = 88;
    #[repr(C)]
    struct Ask {
        pid: HANDLE,
        name: UNICODE_STRING,
    }
    let mut b = [0u16; 1024];
    let mut ask = Ask {
        pid: pid as usize as HANDLE,
        name: UNICODE_STRING {
            Length: 0,
            MaximumLength: size_of_val(&b) as u16,
            Buffer: b.as_mut_ptr(),
        },
    };
    // SAFETY: a estrutura tem o tamanho dito, e o nome é escrito em `b`, que vive até o fim.
    let st = unsafe {
        NtQuerySystemInformation(
            CLASS,
            (&raw mut ask).cast(),
            size_of::<Ask>() as u32,
            null_mut(),
        )
    };
    let n = ask.name.Length as usize / 2;
    (st >= 0).then(|| b.get(..n).map(wide))?
}

/// O nome que o programa dá a si mesmo, o mesmo que o Gerenciador de Tarefas mostra.
pub(crate) fn description(path: &str) -> Option<String> {
    let file = w(path);
    // SAFETY: o caminho termina em zero e `b` tem o tamanho pedido.
    let b = unsafe {
        let size = GetFileVersionInfoSizeW(file.as_ptr(), null_mut());
        let mut b = vec![0u16; (size as usize).div_ceil(2)];
        let ok =
            size > 0 && GetFileVersionInfoW(file.as_ptr(), 0, size, b.as_mut_ptr().cast()) != 0;
        ok.then_some(b)?
    };
    let pairs = version_value(&b, r"\VarFileInfo\Translation", 2)?;
    pairs.as_chunks::<2>().0.iter().find_map(|[lang, page]| {
        let what = format!(r"\StringFileInfo\{lang:04x}{page:04x}\FileDescription");
        let text = wide(version_value(&b, &what, 1)?);
        Some(text.trim().to_owned()).filter(|t| !t.is_empty())
    })
}

/// Um valor da ficha de versão. O Windows conta uns em bytes e outros em letras: `unit` diz quantos cabem em cada u16.
/// O arquivo é de outra pessoa e pode mentir o tamanho: nada além do fim de `b` é lido.
fn version_value<'a>(b: &'a [u16], what: &str, unit: usize) -> Option<&'a [u16]> {
    let (mut p, mut n) = (null_mut(), 0);
    // SAFETY: `b` veio de `GetFileVersionInfoW` e `what` termina em zero.
    let ok = unsafe { VerQueryValueW(b.as_ptr().cast(), w(what).as_ptr(), &mut p, &mut n) } != 0;
    within(b, p as usize, n as usize / unit).filter(|_| ok)
}

/// Até `n` letras a partir do endereço `at`, sem sair de `b`.
fn within(b: &[u16], at: usize, n: usize) -> Option<&[u16]> {
    let rest = b.get(at.checked_sub(b.as_ptr() as usize)? / 2..)?;
    Some(&rest[..n.min(rest.len())])
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn used(pid: u32, ppid: u32, exe: &str, start: u64, bytes: u64) -> Used {
        let exe = exe.into();
        Used {
            at: Proc { pid, ppid, exe },
            start,
            bytes,
        }
    }

    #[test]
    fn a_program_answers_for_what_it_opened_and_windows_for_itself() {
        let all = [
            used(4, 0, "System", 0, 5),
            used(10, 4, "explorer.exe", 1, 10),
            used(20, 10, "Editor.exe", 2, 100),
            used(21, 20, "node.exe", 3, 300),
            used(22, 21, "node.exe", 4, 300),
            used(23, 20, "git.exe", 4, 1),
            // O terminal do Windows no meio não separa o editor do que ele abriu.
            used(15, 20, "cmd.exe", 3, 2),
            used(50, 15, "node.exe", 4, 30),
            // Quem reabriu a área de trabalho não responde por tudo o que ela abre depois.
            used(60, 10, "terminal.exe", 2, 6),
            used(16, 60, "Explorer.EXE", 3, 1),
            used(61, 16, "jogo.exe", 4, 90),
            // Aberto de novo por outro caminho: é o mesmo programa.
            used(30, 10, "editor.EXE", 5, 50),
            // O número do pai foi reaproveitado por um processo mais novo: não é filho dele.
            used(40, 30, "orfao.exe", 2, 7),
            used(17, 30, "dwm.exe", 2, 4),
        ];
        let got = grouped(&all, |p| p.pid < 20);
        let got: Vec<_> = got
            .iter()
            .map(|(u, pid)| (u.exe.as_str(), u.bytes, u.processes, *pid))
            .collect();
        assert_eq!(
            got,
            [
                ("Editor", 783, 7, 20),
                ("jogo", 90, 1, 61),
                ("", 20, 4, 0),
                ("orfao", 7, 1, 40),
                ("terminal", 6, 1, 60)
            ]
        );
        let editor = grouped(&all, |p| p.pid < 20).remove(0).0;
        // O terminal entra na soma, mas é peça do Windows: o nome dele não ajuda ninguém.
        assert_eq!(editor.with, ["node", "editor", "git"]);
    }

    /// O pedaço "reservado" da estrutura continua sendo o que dizemos: contra as funções documentadas.
    #[test]
    fn the_numbers_are_the_ones_windows_documents() {
        let big = std::hint::black_box(vec![7u8; 64 << 20]);
        let me = std::process::id();
        let all = snapshot().unwrap();
        let mine = all.iter().find(|u| u.at.pid == me).unwrap();
        assert!((64 << 20..1 << 30).contains(&mine.bytes), "{}", mine.bytes);
        assert_eq!(Some(mine.start), crate::lock::started(me));
        drop(big);
        let (total, free) = ram().unwrap();
        assert!(free > 0 && free < total && mine.bytes < total);
    }

    #[test]
    fn what_cannot_be_opened_is_told_apart_by_its_place() {
        let is = |exe: &str, place: &str| is_windows(exe, place, r"c:\windows\");
        let at = |dir: &str| format!(r"\Device\HarddiskVolume3\{dir}");
        assert!(is("TiWorker.exe", &at(r"Windows\WinSxS\x\TiWorker.exe")));
        assert!(is("Registry", "Registry") && is("System", ""));
        assert!(!is("SQLAGENT.EXE", &at(r"Program Files\SQL\SQLAGENT.EXE")));
        assert!(!is("vmmemWSL", "vmmemWSL") && !is("SQLAGENT.EXE", ""));
        // Contra o Windows de verdade.
        let me = place(std::process::id()).unwrap().to_lowercase();
        let exe = std::env::current_exe().unwrap();
        let exe = exe.to_string_lossy().to_lowercase();
        assert!(
            me.starts_with(r"\device\") && me.ends_with(&exe[2..]),
            "{me}"
        );
    }

    /// Um executável qualquer pode dizer que o nome dele é maior do que é.
    #[test]
    fn a_lying_size_never_reads_past_the_end() {
        let b = [1u16, 2, 3, 4];
        let at = |i: usize| b.as_ptr() as usize + i * 2;
        assert_eq!(within(&b, at(1), 2), Some(&b[1..3]));
        assert_eq!(within(&b, at(1), 60_000), Some(&b[1..]));
        assert_eq!(within(&b, at(4), 9), Some(&b[4..]));
        assert_eq!((within(&b, at(5), 1), within(&b, 0, 1)), (None, None));
    }

    #[test]
    fn programs_say_their_own_name() {
        let windows = std::env::var("SystemRoot").unwrap();
        assert!(description(&format!(r"{windows}\explorer.exe")).is_some());
        assert_eq!(description(r"C:\nao\existe.exe"), None);
        assert_eq!(
            (short("a.EXE"), short("é"), short("vmmemWSL")),
            ("a".into(), "é".into(), "vmmemWSL".into())
        );
    }
}
