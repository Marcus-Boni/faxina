//! Um processo ajudante elevado que só lê a $MFT e escreve o resultado num pipe. A tela nunca roda elevada.
//! Aqui não pode existir nenhum caminho que apague ou grave arquivo.
use crate::tree::Raw;
use crate::walk::Stats;
use crate::{lock, mft, nt, wire};
use std::fs::{File, OpenOptions};
use std::hash::{BuildHasher, RandomState};
use std::io::{self, BufWriter, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsHandle, AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW,
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    DACL_SECURITY_INFORMATION, GetKernelObjectSecurity, SECURITY_ATTRIBUTES,
    SetKernelObjectSecurity,
};
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Com::*;
use windows_sys::Win32::System::Pipes::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn ck(ok: i32) -> io::Result<()> {
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn create_pipe(id: &str) -> io::Result<(OwnedHandle, String)> {
    let name = format!(r"\\.\pipe\faxina-{id}");
    // Dono (nós): tudo; administradores elevados: escrever; mais ninguém. O ajudante pode ser de outra conta.
    // SAFETY: os textos terminam em zero e vivem até o fim; `sd` é liberado aqui e o handle é nosso.
    unsafe {
        let mut sd = null_mut();
        ck(ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w("D:P(A;;GA;;;OW)(A;;GRGW;;;BA)").as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        ))?;
        let sa = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };
        let h = CreateNamedPipeW(
            w(&name).as_ptr(),
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            0,
            1 << 20,
            0,
            &sa,
        );
        let e = io::Error::last_os_error();
        LocalFree(sd);
        if h == INVALID_HANDLE_VALUE {
            return Err(e);
        }
        Ok((OwnedHandle::from_raw_handle(h), name))
    }
}

/// Lado da tela, fora da thread dela. Bloqueia durante o pedido do Windows; `Ok(None)` se a pessoa recusar.
pub(crate) fn start_helper(drive: char, owner: isize) -> io::Result<Option<File>> {
    if !READY.load(Relaxed) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "main sem run_helper_if_asked",
        ));
    }
    assert!(drive.is_ascii_alphabetic());
    let id = format!(
        "{:016x}{:016x}",
        RandomState::new().hash_one(1),
        RandomState::new().hash_one(2)
    );
    let (pipe, name) = create_pipe(&id)?;
    // Só faz falta com a senha de outra conta: se não der, a varredura na própria conta segue.
    let _ = let_administrators_identify_us();
    let Some(child) = run_as(&format!("--mft-helper {drive} {id}"), owner)? else {
        return Ok(None);
    };
    // SAFETY: o handle do processo está aberto.
    let pid = unsafe { GetProcessId(child.as_raw_handle()) };
    // Se o ajudante morrer antes de conectar, conectamos nós mesmos para ConnectNamedPipe voltar; o PID então recusa.
    std::thread::spawn(move || {
        // SAFETY: o handle é desta thread.
        unsafe { WaitForSingleObject(child.as_raw_handle(), INFINITE) };
        let _ = OpenOptions::new().write(true).open(name);
    });
    // SAFETY: o pipe está aberto e `client` vive além da chamada.
    unsafe {
        if ConnectNamedPipe(pipe.as_raw_handle(), null_mut()) == 0
            && GetLastError() != ERROR_PIPE_CONNECTED
        {
            return Err(io::Error::last_os_error());
        }
        let mut client = 0;
        ck(GetNamedPipeClientProcessId(
            pipe.as_raw_handle(),
            &mut client,
        ))?;
        if pid == 0 || client != pid {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "o ajudante não conectou",
            ));
        }
    }
    Ok(Some(File::from(pipe)))
}

/// O ajudante confere quem é a tela, mas com a senha de outra conta ele não teria permissão nem para perguntar.
/// Acrescenta só isso, e só para administradores: ver o nome do nosso programa.
fn let_administrators_identify_us() -> io::Result<()> {
    let dacl = own_dacl()?;
    if dacl.contains(";;;BA)") {
        return Ok(());
    }
    set_own_dacl(&format!(
        "{dacl}(A;;0x{PROCESS_QUERY_LIMITED_INFORMATION:x};;;BA)"
    ))
}
fn set_own_dacl(dacl: &str) -> io::Result<()> {
    // SAFETY: o texto termina em zero e vive até o fim; `sd` é liberado aqui.
    unsafe {
        let mut sd = null_mut();
        ck(ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w(dacl).as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            null_mut(),
        ))?;
        let done = ck(SetKernelObjectSecurity(
            GetCurrentProcess(),
            DACL_SECURITY_INFORMATION,
            sd,
        ));
        LocalFree(sd);
        done
    }
}
/// As permissões deste processo, em texto: `D:(A;;...;;;quem)...`.
fn own_dacl() -> io::Result<String> {
    // SAFETY: cada destino vai com o próprio tamanho; o texto devolvido termina em zero e é liberado aqui.
    unsafe {
        let (me, what, mut need) = (GetCurrentProcess(), DACL_SECURITY_INFORMATION, 0);
        GetKernelObjectSecurity(me, what, null_mut(), 0, &mut need);
        let mut sd = vec![0u64; (need as usize).div_ceil(8)];
        let at = sd.as_mut_ptr().cast();
        ck(GetKernelObjectSecurity(me, what, at, need, &mut need))?;
        let (mut text, mut len) = (null_mut(), 0);
        ck(ConvertSecurityDescriptorToStringSecurityDescriptorW(
            at,
            SDDL_REVISION_1,
            what,
            &mut text,
            &mut len,
        ))?;
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(text, len as usize));
        LocalFree(text.cast());
        Ok(s.trim_end_matches('\0').into())
    }
}

fn run_as(args: &str, owner: isize) -> io::Result<Option<OwnedHandle>> {
    let exe: Vec<u16> = std::env::current_exe()?
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect();
    let (verb, args) = (w("runas"), w(args));
    // SAFETY: os textos terminam em zero e vivem além da chamada; `hProcess` devolvido é nosso.
    unsafe {
        let com = CoInitializeEx(
            null(),
            (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
        );
        let mut i = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            hwnd: owner as HWND, // traz o pedido para a frente, em vez de piscar na barra
            lpVerb: verb.as_ptr(),
            lpFile: exe.as_ptr(),
            lpParameters: args.as_ptr(),
            nShow: SW_HIDE,
            ..Default::default()
        };
        let r = ck(ShellExecuteExW(&mut i));
        if com >= 0 {
            CoUninitialize();
        }
        match r {
            Err(e) if e.raw_os_error() == Some(ERROR_CANCELLED as i32) => Ok(None),
            Err(e) => Err(e),
            Ok(()) if i.hProcess.is_null() => Err(io::ErrorKind::NotFound.into()),
            Ok(()) => Ok(Some(OwnedHandle::from_raw_handle(i.hProcess))),
        }
    }
}

/// Sem `run_helper_if_asked` no `main`, o "ajudante" seria o app inteiro aberto com poder de administrador.
static READY: AtomicBool = AtomicBool::new(false);

/// Primeira linha do `main`, antes de qualquer coisa da tela. Verdadeiro = este processo era o ajudante e já terminou:
/// saia. Também liga a visão dos arquivos de nuvem para o processo inteiro.
pub fn run_helper_if_asked() -> bool {
    READY.store(true, Relaxed);
    nt::expose_cloud_placeholders();
    // args_os: `args` entra em pânico com um argumento que não é Unicode.
    let a: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into())
        .collect();
    let a: Vec<&str> = a.iter().map(String::as_str).collect();
    if a.first() != Some(&"--mft-helper") {
        return false;
    }
    // Pedido malformado também para aqui: seguir adiante abriria a tela com poder de administrador.
    if let Some((drive, id)) = parse_helper(&a) {
        // Sem a quem contar um erro: a tela percebe pela falta do fim da resposta.
        let _ = connect(&id)
            .and_then(|pipe| serve(pipe, |c, st| Ok(mft::read_volume(drive, c, st)?.raw())));
    }
    true
}

/// Manda progresso enquanto `work` roda e depois o resultado. Se a tela sumir ou desistir, a escrita falha e cancela.
fn serve(
    out: File,
    work: impl FnOnce(&AtomicBool, &Stats) -> io::Result<Raw> + Send,
) -> io::Result<()> {
    let (cancel, st) = (AtomicBool::new(false), Stats::default());
    let mut out = BufWriter::with_capacity(1 << 16, out);
    let r = std::thread::scope(|s| {
        let job = s.spawn(|| work(&cancel, &st));
        while !job.is_finished() {
            if wire::progress(&mut out, &st)
                .and_then(|()| out.flush())
                .is_err()
            {
                cancel.store(true, Relaxed);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        job.join()
            .unwrap_or_else(|_| Err(io::ErrorKind::Other.into()))
    });
    wire::result(&mut out, &r)?;
    out.flush()
}

fn parse_helper(a: &[&str]) -> Option<(char, String)> {
    let ["--mft-helper", d, id] = a else {
        return None;
    };
    let d = d.parse::<char>().ok().filter(char::is_ascii_alphabetic)?;
    (id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())).then(|| (d, id.to_string()))
}

/// A ponta elevada. Só escreve no pipe, nunca em arquivo: a pasta seria controlada pelo usuário, ou por um vírus como ele.
fn connect(id: &str) -> io::Result<File> {
    let f = OpenOptions::new()
        .write(true)
        .security_qos_flags(SECURITY_IDENTIFICATION) // o lado sem poder não pode se passar por este
        .open(format!(r"\\.\pipe\faxina-{id}"))?;
    // SAFETY: os handles são nossos e `n` limita a escrita em `b`.
    unsafe {
        let mut pid = 0;
        ck(GetNamedPipeServerProcessId(f.as_raw_handle(), &mut pid))?;
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        let h = OwnedHandle::from_raw_handle(h);
        let theirs = PathBuf::from(lock::image(h.as_handle())?);
        if theirs.canonicalize()? != std::env::current_exe()?.canonicalize()? {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
    }
    Ok(f)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_exact_helper_line_is_accepted() {
        let id = "0123456789abcdef0123456789abcdef";
        assert_eq!(
            parse_helper(&["--mft-helper", "C", id]),
            Some(('C', id.into()))
        );
        for bad in [
            &["--mft-helper", "C:", id][..],
            &["--mft-helper", "C", r"..\x"],
            &["--mft-helper", "C"],
            &["--mft-helper", "C", id, "x"],
            &[],
        ] {
            assert_eq!(parse_helper(bad), None);
        }
    }
    /// Mesmo usuário, mesmo exe, sem elevação: a permissão do pipe, a conferência da outra ponta e o formato inteiro.
    fn talk<T>(
        id: &'static str,
        helper: impl FnOnce(File) + Send + 'static,
        gui: impl FnOnce(File) -> T,
    ) -> T {
        let (server, _) = create_pipe(id).unwrap();
        assert!(create_pipe(id).is_err()); // FIRST_PIPE_INSTANCE: não dá para tomar o nome antes
        let t = std::thread::spawn(move || helper(connect(id).unwrap()));
        // SAFETY: o handle vive além da chamada.
        unsafe { ConnectNamedPipe(server.as_raw_handle(), null_mut()) };
        let r = gui(File::from(server));
        t.join().unwrap();
        r
    }
    fn sample() -> Raw {
        let mut raw = Raw {
            folders: vec![crate::tree::Folder::new(None, &[])],
            ..Default::default()
        };
        raw.folders
            .extend((0..50_000).map(|_| crate::tree::Folder::new(Some(0), &[b'a' as u16; 40])));
        raw
    }

    #[test]
    fn progress_then_result_through_the_pipe() {
        let work = |_: &AtomicBool, st: &Stats| {
            st.files.store(42, Relaxed);
            std::thread::sleep(Duration::from_millis(250));
            Ok(sample())
        };
        let st = Stats::default();
        let raw = talk(
            "00000000000000000000000000abcde1",
            move |f| serve(f, work).unwrap(),
            |f| wire::read(&mut io::BufReader::new(f), &st, &AtomicBool::new(false)),
        );
        assert_eq!(raw.unwrap(), sample());
        assert_eq!(st.files.load(Relaxed), 42);
    }
    #[test]
    fn helper_stops_when_the_window_gives_up() {
        let work = |cancel: &AtomicBool, _: &Stats| {
            while !cancel.load(Relaxed) {
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(io::ErrorKind::Interrupted.into())
        };
        // `talk` só volta se o ajudante terminar.
        talk(
            "00000000000000000000000000abcde2",
            move |f| assert!(serve(f, work).is_err()),
            drop,
        );
    }
    /// Só a permissão, lida de volta; o ajudante em outra conta precisa de uma pessoa para digitar a senha.
    #[test]
    fn administrators_may_ask_who_we_are() {
        // Uma conta comum não traz a permissão; a de quem é administrador já traz, e então não há o que fazer.
        let before = own_dacl().unwrap();
        let at = before.find('(').unwrap_or(before.len());
        let aces = before[at..].split_inclusive(')');
        let common: String = aces.filter(|a| !a.ends_with(";;;BA)")).collect();
        let common = format!("{}{common}", &before[..at]);
        set_own_dacl(&common).unwrap();
        assert!(!own_dacl().unwrap().contains(";;;BA)"));
        let_administrators_identify_us().unwrap();
        let after = own_dacl().unwrap();
        assert_eq!(after, format!("{common}(A;;0x1000;;;BA)"));
        let_administrators_identify_us().unwrap();
        assert_eq!(own_dacl().unwrap(), after);
    }
    /// Neste processo de teste ninguém chamou `run_helper_if_asked`: nem chega a pedir permissão.
    #[test]
    fn no_prompt_when_main_cannot_be_the_helper() {
        assert_eq!(
            start_helper('C', 0).unwrap_err().kind(),
            io::ErrorKind::Unsupported
        );
    }
    /// O caminho real do ajudante; sem poder de administrador, a recusa do Windows chega à tela.
    #[test]
    fn without_admin_the_refusal_reaches_the_window() {
        if OpenOptions::new().read(true).open(r"\\.\C:").is_ok() {
            return; // teste rodando como administrador
        }
        let raw = talk(
            "00000000000000000000000000abcde3",
            |f| serve(f, |c, st| Ok(mft::read_volume('C', c, st)?.raw())).unwrap(),
            |f| {
                wire::read(
                    &mut io::BufReader::new(f),
                    &Stats::default(),
                    &AtomicBool::new(false),
                )
            },
        );
        assert_eq!(raw.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }
}
