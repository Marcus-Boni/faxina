//! Os programas que fecham estão saindo da memória? Abre processos do próprio Faxina e confere se o Windows os soltou.
//! Só lê: nada aqui encerra processo, nem os do teste.
use crate::lock::ft;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle, RawHandle};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows_sys::Wdk::Foundation::NtQueryObject;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::ProcessStatus::{K32GetPerformanceInfo, PERFORMANCE_INFORMATION};
use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::Win32::System::SystemInformation::GetTickCount64;
use windows_sys::Win32::System::Threading::*;

/// Quantos processos o teste abre, um de cada vez.
pub const COUNT: usize = 20;
/// Para abrir todos. Passou disso, o computador está ocupado demais para o teste dizer algo.
const OPENING: Duration = Duration::from_secs(20);
/// Para os últimos sumirem: antivírus e afins ainda olham por um instante o processo que acabou.
const SETTLING: Duration = Duration::from_secs(10);
const CHILD: &str = "--checkup-child";

/// Sem `run_child_if_asked` no `main`, cada "processo pequeno" seria o app inteiro.
static READY: AtomicBool = AtomicBool::new(false);

/// Primeira linha do `main`. Verdadeiro = este é um dos processos do teste, que só existem para acabar: saia.
pub fn run_child_if_asked() -> bool {
    READY.store(true, Relaxed);
    std::env::args_os().nth(1).is_some_and(|a| a == CHILD)
}

/// Quantos dos `COUNT` processos acabaram e continuam na memória. Erro = não deu para testar, e nada se conclui.
pub fn stuck() -> io::Result<usize> {
    if !READY.load(Relaxed) {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let exe = std::env::current_exe()?;
    count_stuck(SETTLING, || {
        Command::new(&exe)
            .arg(CHILD)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
    })
}

fn count_stuck(settling: Duration, open: impl Fn() -> io::Result<Child>) -> io::Result<usize> {
    let begun = Instant::now();
    let mut left = vec![];
    for _ in 0..COUNT {
        left.push(Ended::wait(
            open()?,
            OPENING.saturating_sub(begun.elapsed()),
        )?);
    }
    // Logo ao acabar é comum um ainda aparecer.
    std::thread::sleep(Duration::from_millis(100));
    let begun = Instant::now();
    loop {
        let mut still = vec![];
        for p in left {
            if p.is_here()? {
                still.push(p);
            }
        }
        left = still;
        if left.is_empty() || begun.elapsed() >= settling {
            return Ok(left.len());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Um processo que já acabou. O Windows reaproveita números: a hora de início diz se ainda é o mesmo.
struct Ended {
    pid: u32,
    start: u64,
}
impl Ended {
    /// Espera acabar e solta a referência. Se demorar demais, desiste e o deixa acabar sozinho.
    fn wait(mut child: Child, limit: Duration) -> io::Result<Self> {
        // SAFETY: o handle vive em `child`, que só é solto no fim.
        if unsafe { WaitForSingleObject(child.as_raw_handle(), limit.as_millis() as u32) }
            != WAIT_OBJECT_0
        {
            return Err(io::ErrorKind::TimedOut.into());
        }
        if !child.wait()?.success() {
            return Err(io::Error::other("o processo do teste não acabou bem"));
        }
        let me = Self {
            pid: child.id(),
            start: started(child.as_raw_handle())?,
        };
        // Com a nossa referência ainda aberta ele tem de aparecer; senão, "sumiu" não quer dizer nada.
        if !me.is_here()? {
            return Err(io::Error::other(
                "o Windows não mostrou um processo que ainda está aqui",
            ));
        }
        Ok(me)
    }

    fn is_here(&self) -> io::Result<bool> {
        // SAFETY: só números; o handle devolvido é nosso.
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, self.pid) };
        if h.is_null() {
            let e = io::Error::last_os_error();
            // O primeiro diz que esse número não existe. O segundo, que agora ele é de outro programa: o nosso já abriu
            // uma vez.
            return match e.raw_os_error().map(|c| c as u32) {
                Some(ERROR_INVALID_PARAMETER | ERROR_ACCESS_DENIED) => Ok(false),
                _ => Err(e),
            };
        }
        // SAFETY: acabou de ser aberto e ninguém mais o fecha.
        let h = unsafe { OwnedHandle::from_raw_handle(h) };
        Ok(started(h.as_raw_handle())? == self.start)
    }
}

fn started(h: RawHandle) -> io::Result<u64> {
    let mut t = [FILETIME::default(); 4];
    let [c, e, k, u] = &mut t;
    // SAFETY: quem chama mantém o handle aberto e os quatro ponteiros vivem além da chamada.
    if unsafe { GetProcessTimes(h, c, e, k, u) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(ft(t[0]))
}

/// Números do computador inteiro. Oscilam sozinhos: explicam, mas não dizem se há defeito.
#[derive(Clone, Default, Debug)]
pub struct Machine {
    /// Processos que acabaram e o Windows ainda guarda.
    pub kept: Option<u64>,
    /// Memória do Windows e dos drivers, em bytes.
    pub kernel: Option<u64>,
    /// Desde a última vez que o Windows começou do zero. Desligar com a inicialização rápida não zera.
    pub up: Duration,
}

pub fn machine() -> Machine {
    let mut p = PERFORMANCE_INFORMATION {
        cb: size_of::<PERFORMANCE_INFORMATION>() as u32,
        ..Default::default()
    };
    // SAFETY: `cb` diz o tamanho da estrutura.
    let p = (unsafe { K32GetPerformanceInfo(&mut p, p.cb) } != 0).then_some(p);
    let kept = || Some(process_objects()?.saturating_sub(p?.ProcessCount) as u64);
    Machine {
        kept: kept(),
        kernel: p.map(|p| p.KernelTotal as u64 * p.PageSize as u64),
        // SAFETY: não recebe nada.
        up: Duration::from_millis(unsafe { GetTickCount64() }),
    }
}

/// Quantos processos o Windows guarda, vivos ou não. A Microsoft não documenta esta leitura: qualquer estranheza é
/// `None`, e só a linha dela some da tela.
fn process_objects() -> Option<u32> {
    const ALL_TYPES: i32 = 3;
    let mut b = vec![0u64; 1 << 13];
    for _ in 0..4 {
        let size = size_of_val(&b[..]);
        // SAFETY: `b` vale pelo tamanho dito e está alinhado.
        let st = unsafe {
            NtQueryObject(
                null_mut(),
                ALL_TYPES,
                b.as_mut_ptr().cast(),
                size as u32,
                null_mut(),
            )
        };
        if st >= 0 {
            let bytes: Vec<u8> = b.iter().flat_map(|n| n.to_le_bytes()).collect();
            return find_process_type(&bytes);
        }
        if st != STATUS_INFO_LENGTH_MISMATCH {
            return None;
        }
        b.resize(b.len() * 4, 0);
    }
    None
}

/// Quantos tipos há e, para cada um, uma estrutura de tamanho fixo seguida do nome.
fn find_process_type(b: &[u8]) -> Option<u32> {
    const FIXED: usize = 104;
    let n2 = |at: usize| Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize);
    let n4 = |at: usize| Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?));
    let wanted: Vec<u8> = "Process"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let mut at = 8;
    for _ in 0..n4(0)? {
        let (len, room) = (n2(at)?, n2(at + 2)?);
        let name = at + FIXED;
        if b.get(name..name + len)? == wanted {
            return n4(at + 16);
        }
        at = name + room.next_multiple_of(8);
    }
    None
}

/// Uma placa de vídeo e o driver dela.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Graphics {
    pub name: String,
    pub version: String,
    /// "2026-12-05".
    pub date: Option<String>,
}

pub fn graphics() -> Vec<Graphics> {
    let mut out = vec![];
    // As pastas são numeradas a partir de zero, e as que faltam só não respondem.
    for i in 0..32 {
        let read = |what| display_value(i, what);
        let Some(name) = read("DriverDesc") else {
            continue;
        };
        let one = Graphics {
            name,
            version: read("DriverVersion").unwrap_or_default(),
            date: read("DriverDate").and_then(|d| iso(&d)),
        };
        if !out.contains(&one) {
            out.push(one);
        }
    }
    out
}

fn display_value(i: u32, what: &str) -> Option<String> {
    let w = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let key = w(&format!(
        r"SYSTEM\CurrentControlSet\Control\Class\{{4d36e968-e325-11ce-bfc1-08002be10318}}\{i:04}"
    ));
    let mut b = [0u16; 256];
    let mut size = size_of_val(&b) as u32;
    // SAFETY: os textos terminam em zero e `size` limita a escrita em `b`.
    let st = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            w(what).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            b.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let text = String::from_utf16_lossy(&b[..b.iter().position(|&c| c == 0)?]);
    (st == ERROR_SUCCESS && !text.trim().is_empty()).then(|| text.trim().to_owned())
}

/// O registro guarda "mês-dia-ano", sem zeros.
fn iso(d: &str) -> Option<String> {
    let mut p = d.split('-').map(|n| n.parse::<u32>().ok());
    let (m, d, y) = (p.next()??, p.next()??, p.next()??);
    ((1..=12).contains(&m) && (1..=31).contains(&d) && p.next().is_none())
        .then(|| format!("{y:04}-{m:02}-{d:02}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn short() -> io::Result<Child> {
        Command::new("cmd").args(["/d", "/c", "exit"]).spawn()
    }

    /// O defeito de verdade, sem estragar nada: segura as referências, como faz o programa culpado, e depois solta.
    #[test]
    fn processes_someone_still_holds_are_counted_and_vanish_when_released() {
        let held = RefCell::new(vec![]);
        let seen = RefCell::new(vec![]);
        let stuck = count_stuck(Duration::from_millis(300), || {
            let c = short()?;
            // SAFETY: só números; o handle devolvido é nosso.
            unsafe {
                let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, c.id());
                assert!(!h.is_null());
                let h = OwnedHandle::from_raw_handle(h);
                seen.borrow_mut().push(Ended {
                    pid: c.id(),
                    start: started(h.as_raw_handle())?,
                });
                held.borrow_mut().push(h);
            }
            Ok(c)
        });
        assert_eq!(stuck.unwrap(), COUNT);
        held.borrow_mut().clear();
        let begun = Instant::now();
        while seen.borrow().iter().any(|p| p.is_here().unwrap()) {
            assert!(begun.elapsed() < Duration::from_secs(30));
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    #[test]
    fn a_reused_number_is_another_process() {
        let me = Ended {
            pid: std::process::id(),
            // SAFETY: é o handle fixo deste processo.
            start: started(unsafe { GetCurrentProcess() }).unwrap(),
        };
        assert!(me.is_here().unwrap());
        let before = Ended {
            start: me.start - 1,
            ..me
        };
        assert!(!before.is_here().unwrap());
        // O número foi para um processo que o Windows não nos deixa abrir: o 0 não existe e o 4 é o próprio sistema.
        for pid in [0, 4] {
            assert!(!Ended { pid, start: 1 }.is_here().unwrap());
        }
    }

    /// Nem um processo que não abre, nem um que falha, nem um que não acaba viram "está tudo certo".
    #[test]
    fn a_test_that_did_not_run_says_nothing() {
        let run = |open: &dyn Fn() -> io::Result<Child>| count_stuck(Duration::ZERO, open);
        assert!(run(&|| Err(io::ErrorKind::NotFound.into())).is_err());
        assert!(run(&|| Command::new("cmd").args(["/d", "/c", "exit 1"]).spawn()).is_err());
        let slow = Command::new("cmd")
            .args(["/d", "/c", "pause"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn();
        let mut slow = slow.unwrap();
        let input = slow.stdin.take();
        let e = Ended::wait(slow, Duration::from_millis(50)).err().unwrap();
        assert_eq!(e.kind(), io::ErrorKind::TimedOut);
        drop(input); // a entrada fecha e ele acaba sozinho
        // Aqui ninguém passou pelo `main` do app.
        assert_eq!(stuck().unwrap_err().kind(), io::ErrorKind::Unsupported);
    }

    #[test]
    fn a_strange_answer_about_objects_is_no_answer() {
        let entry = |name: &str, objects: u32| {
            let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let mut b = vec![0; 104];
            b[..2].copy_from_slice(&(name.len() as u16).to_le_bytes());
            b[2..4].copy_from_slice(&(name.len() as u16 + 2).to_le_bytes());
            b[16..20].copy_from_slice(&objects.to_le_bytes());
            b.extend(&name);
            b.resize(104 + (name.len() + 2).next_multiple_of(8), 0);
            b
        };
        let all = [
            vec![2, 0, 0, 0, 0, 0, 0, 0],
            entry("Directory", 7),
            entry("Process", 42),
        ]
        .concat();
        assert_eq!(find_process_type(&all), Some(42));
        assert_eq!(find_process_type(&all[..150]), None);
        assert_eq!(find_process_type(&[0xff; 64]), None);
        assert_eq!(find_process_type(&[]), None);
        // Neste Windows a leitura responde, e nunca com menos do que os abertos.
        let m = machine();
        assert!(m.kernel.unwrap() > 0 && m.up > Duration::ZERO);
        assert!(process_objects().unwrap() > 10);
    }

    #[test]
    fn driver_dates() {
        assert_eq!(iso("12-5-2026").as_deref(), Some("2026-12-05"));
        for bad in ["", "2026-12-05", "13-1-2026", "1-2", "1-2-2026-4", "a-b-c"] {
            assert_eq!(iso(bad), None, "{bad}");
        }
    }
}
