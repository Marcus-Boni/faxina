//! One elevated helper process that only reads the $MFT and writes the result to a pipe. The GUI never runs elevated.
use std::fs::{File, OpenOptions};
use std::hash::{BuildHasher, RandomState};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows_sys::Win32::Security::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Com::*;
use windows_sys::Win32::System::Pipes::*;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;

fn w(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
fn ck(ok: i32) -> io::Result<()> { if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(()) } }

fn token_info<T: Default>(class: TOKEN_INFORMATION_CLASS) -> io::Result<T> {
    unsafe {
        let mut t = null_mut();
        ck(OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut t))?;
        let t = OwnedHandle::from_raw_handle(t);
        let (mut v, mut n) = (T::default(), 0);
        ck(GetTokenInformation(t.as_raw_handle(), class, (&raw mut v).cast(), size_of::<T>() as u32, &mut n))?;
        Ok(v)
    }
}
pub fn is_elevated() -> bool { token_info::<TOKEN_ELEVATION>(TokenElevation).is_ok_and(|e| e.TokenIsElevated != 0) }
/// Limited = an admin whose UAC prompt is yes/no. Default and not elevated = a standard user: the prompt asks for
/// ANOTHER account's password, so the helper's profile, %LOCALAPPDATA% and HKCU are not this user's.
pub fn is_split_admin() -> bool { token_info::<TOKEN_ELEVATION_TYPE>(TokenElevationType).is_ok_and(|t| t == TokenElevationTypeLimited) }

fn create_pipe(id: &str) -> io::Result<(OwnedHandle, String)> {
    let name = format!(r"\\.\pipe\faxina-{id}");
    // Owner (us) all, elevated administrators write, nobody else; the helper may be another account.
    unsafe {
        let mut sd = null_mut();
        ck(ConvertStringSecurityDescriptorToSecurityDescriptorW(w("D:P(A;;GA;;;OW)(A;;GRGW;;;BA)").as_ptr(), SDDL_REVISION_1, &mut sd, null_mut()))?;
        let sa = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 };
        let h = CreateNamedPipeW(w(&name).as_ptr(), PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, 1, 0, 1 << 20, 0, &sa);
        let e = io::Error::last_os_error();
        LocalFree(sd);
        if h == INVALID_HANDLE_VALUE { return Err(e); }
        Ok((OwnedHandle::from_raw_handle(h), name))
    }
}

/// GUI side, on a worker thread. Blocks through the UAC prompt; `Ok(None)` when the user says no.
pub fn start_helper(drive: char, owner: isize) -> io::Result<Option<File>> {
    assert!(drive.is_ascii_alphabetic());
    let id = format!("{:016x}{:016x}", RandomState::new().hash_one(1), RandomState::new().hash_one(2));
    let (pipe, name) = create_pipe(&id)?;
    let Some(child) = run_as(&format!("--mft-helper {drive} {id}"), owner)? else { return Ok(None) };
    let pid = unsafe { GetProcessId(child.as_raw_handle()) };
    // If the helper dies before connecting, connect ourselves so ConnectNamedPipe returns; the PID check then refuses.
    std::thread::spawn(move || { unsafe { WaitForSingleObject(child.as_raw_handle(), INFINITE) }; let _ = OpenOptions::new().write(true).open(name); });
    unsafe {
        if ConnectNamedPipe(pipe.as_raw_handle(), null_mut()) == 0 && GetLastError() != ERROR_PIPE_CONNECTED { return Err(io::Error::last_os_error()); }
        let mut client = 0;
        ck(GetNamedPipeClientProcessId(pipe.as_raw_handle(), &mut client))?;
        if pid == 0 || client != pid { return Err(io::Error::new(io::ErrorKind::PermissionDenied, "helper did not connect")); }
    }
    Ok(Some(File::from(pipe)))
}

fn run_as(args: &str, owner: isize) -> io::Result<Option<OwnedHandle>> {
    let exe: Vec<u16> = std::env::current_exe()?.as_os_str().encode_wide().chain([0]).collect();
    let (verb, args) = (w("runas"), w(args));
    unsafe {
        let com = CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
        let mut i = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            hwnd: owner as HWND, // brings the UAC prompt to the front instead of a blinking taskbar button
            lpVerb: verb.as_ptr(), lpFile: exe.as_ptr(), lpParameters: args.as_ptr(), nShow: SW_HIDE,
            ..Default::default()
        };
        let r = ck(ShellExecuteExW(&mut i));
        if com >= 0 { CoUninitialize(); }
        match r {
            Err(e) if e.raw_os_error() == Some(ERROR_CANCELLED as i32) => Ok(None),
            Err(e) => Err(e),
            Ok(()) if i.hProcess.is_null() => Err(io::ErrorKind::NotFound.into()),
            Ok(()) => Ok(Some(OwnedHandle::from_raw_handle(i.hProcess))),
        }
    }
}

/// Helper side: first thing in `main`, before any GUI code. `None` = not a helper launch.
pub fn helper_args() -> Option<(char, String)> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    parse_helper(&a.iter().map(String::as_str).collect::<Vec<_>>())
}
fn parse_helper(a: &[&str]) -> Option<(char, String)> {
    let ["--mft-helper", d, id] = a else { return None };
    let d = d.parse::<char>().ok().filter(char::is_ascii_alphabetic)?;
    (id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())).then(|| (d, id.to_string()))
}

/// The elevated end. It writes to the pipe only: never to a file, whose folder the user (or malware as the user) controls.
pub fn connect(id: &str) -> io::Result<File> {
    let f = OpenOptions::new().write(true)
        .security_qos_flags(SECURITY_IDENTIFICATION) // the unelevated server must not be able to impersonate this token
        .open(format!(r"\\.\pipe\faxina-{id}"))?;
    unsafe {
        let mut pid = 0;
        ck(GetNamedPipeServerProcessId(f.as_raw_handle(), &mut pid))?;
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() { return Err(io::Error::last_os_error()); }
        let h = OwnedHandle::from_raw_handle(h);
        let mut b = vec![0u16; 32768];
        let mut n = b.len() as u32;
        ck(QueryFullProcessImageNameW(h.as_raw_handle(), PROCESS_NAME_WIN32, b.as_mut_ptr(), &mut n))?;
        let theirs = PathBuf::from(String::from_utf16_lossy(&b[..n as usize]));
        if theirs.canonicalize()? != std::env::current_exe()?.canonicalize()? { return Err(io::ErrorKind::PermissionDenied.into()); }
    }
    Ok(f)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_exact_helper_line_is_accepted() {
        let id = "0123456789abcdef0123456789abcdef";
        assert_eq!(parse_helper(&["--mft-helper", "C", id]), Some(('C', id.into())));
        for bad in [&["--mft-helper", "C:", id][..], &["--mft-helper", "C", r"..\x"], &["--mft-helper", "C"], &["--mft-helper", "C", id, "x"], &[]] {
            assert_eq!(parse_helper(bad), None);
        }
    }
    #[test]
    fn token_queries_work() { let (e, l) = (is_elevated(), is_split_admin()); assert!(!(e && l)); }
    /// Same user, same exe, no elevation: the ACL, the peer check and the end of file.
    #[test]
    fn pipe_round_trip() {
        use std::io::{Read, Write};
        let id = "00000000000000000000000000abcdef";
        let (server, _) = create_pipe(id).unwrap();
        assert!(create_pipe(id).is_err()); // FIRST_PIPE_INSTANCE: a squatted name fails
        let t = std::thread::spawn(move || connect(id).unwrap().write_all(&[7; 100_000]).unwrap());
        unsafe { ConnectNamedPipe(server.as_raw_handle(), null_mut()) };
        let (mut f, mut v) = (File::from(server), vec![]);
        f.read_to_end(&mut v).unwrap();
        t.join().unwrap();
        assert_eq!(v, [7; 100_000]);
    }
}
