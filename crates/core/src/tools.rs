//! Roda programas de fora: sem janela, sem entrada, com prazo, e com os filhos presos ao mesmo destino.
use crate::env::Env;
use crate::model::Text;
use std::io::{self, Read};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Globalization::{CP_OEMCP, MultiByteToWideChar};
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::Threading::{CREATE_NO_WINDOW, CREATE_SUSPENDED};

/// Consultas da análise; limpar tem prazo próprio.
pub(crate) const QUERY: Duration = Duration::from_secs(30);
pub(crate) const CLEAN: Duration = Duration::from_secs(15 * 60);

/// Nada de rede, perguntas, cores ou espera longa por trava.
const VARS: &[(&str, &str)] = &[
    ("NO_COLOR", "1"),
    ("UV_LOCK_TIMEOUT", "10"),
    ("COREPACK_ENABLE_NETWORK", "0"),
    ("NPM_CONFIG_UPDATE_NOTIFIER", "false"),
    ("DOTNET_NOLOGO", "1"),
    ("DOTNET_CLI_TELEMETRY_OPTOUT", "1"),
    ("DOTNET_GENERATE_ASPNET_CERTIFICATE", "false"),
    ("HF_HUB_DISABLE_UPDATE_CHECK", "1"),
    // Um clone parcial buscaria sozinho o que falta, pelo programa que a configuração dele escolher.
    ("GIT_ALLOW_PROTOCOL", "none"),
    ("GIT_NO_LAZY_FETCH", "1"),
    // O cmd.exe que abre os .cmd não pode preferir um programa plantado na pasta atual.
    ("NoDefaultCurrentDirectoryInExePath", "1"),
];

#[derive(Debug)]
pub(crate) enum Fail {
    Start(io::Error),
    Timeout,
    Cancelled,
    /// Código de saída e o fim do que o programa disse.
    Exit(i32, String),
}
impl Fail {
    pub fn text(&self) -> Text {
        let (pt, en) = match self {
            Fail::Start(e) => (
                format!("Não foi possível abrir o programa: {e}"),
                format!("Could not start the program: {e}"),
            ),
            Fail::Timeout => (
                "O programa demorou demais e foi encerrado.".into(),
                "The program took too long and was stopped.".into(),
            ),
            Fail::Cancelled => (
                "Interrompido a seu pedido.".into(),
                "Stopped at your request.".into(),
            ),
            Fail::Exit(code, said) => (
                format!("O programa terminou com erro {code}. {said}")
                    .trim()
                    .into(),
                format!("The program failed with code {code}. {said}")
                    .trim()
                    .into(),
            ),
        };
        Text {
            pt: pt.into(),
            en: en.into(),
        }
    }
}

struct Job(OwnedHandle);
impl Job {
    fn new() -> io::Result<Self> {
        // SAFETY: ponteiros nulos pedem um job sem nome e com a segurança padrão.
        let h = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: handle novo, só nosso.
        let job = Self(unsafe { OwnedHandle::from_raw_handle(h) });
        let mut limit = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limit.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: a estrutura é a da classe pedida e o tamanho é o dela.
        let ok = unsafe {
            SetInformationJobObject(
                h,
                JobObjectExtendedLimitInformation,
                (&raw const limit).cast(),
                size_of_val(&limit) as u32,
            )
        };
        if ok == 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(job)
        }
    }

    /// O processo nasce parado e só anda depois de preso ao job: nenhum filho escapa.
    fn take(&self, child: &mut Child) -> io::Result<()> {
        #[link(name = "ntdll", kind = "raw-dylib")]
        unsafe extern "system" {
            fn NtResumeProcess(process: HANDLE) -> i32;
        }
        let process = child.as_raw_handle();
        // SAFETY: os dois handles estão vivos durante as chamadas.
        let ok = unsafe {
            AssignProcessToJobObject(self.0.as_raw_handle(), process) != 0
                && NtResumeProcess(process) >= 0
        };
        if !ok {
            let e = io::Error::last_os_error();
            _ = child.kill();
            return Err(e);
        }
        Ok(())
    }
}

/// `exe` é sempre o caminho completo.
pub(crate) fn command(env: &Env, exe: &Path, args: &[String]) -> Command {
    let mut c = Command::new(exe);
    c.args(args)
        .current_dir(&env.home)
        .envs(VARS.iter().copied());
    // Herdadas de quem abriu o app, fariam o git responder sobre outro repositório.
    for var in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
        c.env_remove(var);
    }
    c
}

/// Roda e espera; devolve a saída padrão. `set` é uma variável a mais só para este programa.
pub(crate) fn run(
    env: &Env,
    exe: &Path,
    args: &[String],
    set: Option<&(&'static str, PathBuf)>,
    limit: Duration,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, Fail> {
    if cancel.load(Relaxed) {
        return Err(Fail::Cancelled);
    }
    // Um nome solto o Windows procuraria no PATH: poderia ser outro programa, que ninguém mostrou na tela.
    if !exe.is_absolute() {
        return Err(Fail::Start(std::io::ErrorKind::InvalidInput.into()));
    }
    let job = Job::new().map_err(Fail::Start)?;
    let mut child = command(env, exe, args)
        .envs(set.map(|(k, v)| (k, v)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED)
        .spawn()
        .map_err(Fail::Start)?;
    job.take(&mut child).map_err(Fail::Start)?;
    let (out, err) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let start = Instant::now();
    let end = loop {
        match child.try_wait() {
            Err(e) => break Err(Fail::Start(e)),
            Ok(Some(status)) => break Ok(status),
            Ok(None) if cancel.load(Relaxed) => break Err(Fail::Cancelled),
            Ok(None) if start.elapsed() > limit => break Err(Fail::Timeout),
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
        }
    };
    // Fecha o job antes de ler o resto: um neto vivo seguraria os canos para sempre.
    drop(job);
    _ = child.wait();
    let (out, err) = (
        out.join().unwrap_or_default(),
        err.join().unwrap_or_default(),
    );
    let status = end?;
    if status.success() {
        return Ok(out);
    }
    Err(Fail::Exit(
        status.code().unwrap_or(-1),
        tail(if err.trim_ascii().is_empty() {
            &out
        } else {
            &err
        }),
    ))
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut all = vec![];
        if let Some(mut p) = pipe {
            _ = p.read_to_end(&mut all);
        }
        all
    })
}

/// As últimas linhas, que é onde os programas dizem o motivo.
pub(crate) fn tail(bytes: &[u8]) -> String {
    let text = std::str::from_utf8(bytes).map_or_else(|_| console(bytes), String::from);
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let said = lines[lines.len().saturating_sub(4)..].join(" ");
    said.chars()
        .skip(said.chars().count().saturating_sub(500))
        .collect()
}

/// O próprio Windows escreve com a página de código do console, não em UTF-8.
fn console(bytes: &[u8]) -> String {
    let n = bytes.len().min(i32::MAX as usize);
    let mut wide = vec![0u16; n]; // nunca sai mais letra do que entrou byte
    // SAFETY: os dois tamanhos são os das áreas passadas.
    let got = unsafe {
        MultiByteToWideChar(
            CP_OEMCP,
            0,
            bytes.as_ptr(),
            n as i32,
            wide.as_mut_ptr(),
            n as i32,
        )
    };
    String::from_utf16_lossy(&wide[..got.max(0) as usize])
}

pub(crate) fn args<const N: usize>(list: [&str; N]) -> Vec<String> {
    list.map(String::from).into()
}
