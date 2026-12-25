//! Who is using a path: Restart Manager for a batch of files, FileProcessIdsUsingFile for one handle (dirs too).
use std::io;
use std::mem::offset_of;
use std::os::windows::io::{AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::ptr::{null, null_mut};
use windows_sys::Wdk::Storage::FileSystem::{FileProcessIdsUsingFileInformation, NtQueryInformationFile};
use windows_sys::Wdk::System::SystemServices::FILE_PROCESS_IDS_USING_FILE_INFORMATION;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
use windows_sys::Win32::System::IO::IO_STATUS_BLOCK;
use windows_sys::Win32::System::RestartManager::*;
use windows_sys::Win32::System::Threading::*;

/// PIDs holding this exact file or directory object open (a process's current directory counts).
pub fn pids_using(h: BorrowedHandle) -> io::Result<Vec<u32>> {
    let mut buf = vec![0usize; 512];
    loop {
        let mut iosb = IO_STATUS_BLOCK::default();
        // SAFETY: `buf` is pointer-aligned and valid for the length passed.
        let st = unsafe { NtQueryInformationFile(h.as_raw_handle(), &mut iosb, buf.as_mut_ptr().cast(), (buf.len() * size_of::<usize>()) as u32, FileProcessIdsUsingFileInformation) };
        if st == STATUS_INFO_LENGTH_MISMATCH && buf.len() < 1 << 20 { buf.resize(buf.len() * 4, 0); continue; }
        if st < 0 { return Err(io::Error::from_raw_os_error(unsafe { RtlNtStatusToDosError(st) } as i32)); }
        let first = offset_of!(FILE_PROCESS_IDS_USING_FILE_INFORMATION, ProcessIdList) / size_of::<usize>();
        let n = buf[0] as u32 as usize;
        return Ok(buf[first..].iter().take(n).map(|&p| p as u32).collect());
    }
}

#[derive(Debug, Clone)]
pub struct Holder { pub pid: u32, pub started: u64, pub app: String, pub service: String, pub kind: RM_APP_TYPE }

struct Session(u32);
impl Drop for Session { fn drop(&mut self) { unsafe { RmEndSession(self.0) }; } }

/// Processes using any of `files` (plain absolute paths, files only: a directory makes RmGetList fail).
/// Never call RmShutdown/RmRestart: this only asks.
pub fn holders(files: &[Vec<u16>]) -> io::Result<Vec<Holder>> {
    debug_assert!(files.iter().all(|f| f.last() == Some(&0)));
    let ck = |e: u32| if e == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(e as i32)) };
    let (mut s, mut key) = (0u32, [0u16; CCH_RM_SESSION_KEY as usize + 1]);
    unsafe {
        ck(RmStartSession(&mut s, 0, key.as_mut_ptr()))?;
        let s = Session(s);
        let ptrs: Vec<_> = files.iter().map(|f| f.as_ptr()).collect();
        ck(RmRegisterResources(s.0, ptrs.len() as u32, ptrs.as_ptr(), 0, null(), 0, null()))?;
        let mut info: Vec<RM_PROCESS_INFO> = vec![Default::default(); 16];
        for _ in 0..5 {
            let (mut needed, mut got, mut reasons) = (0, info.len() as u32, 0);
            match RmGetList(s.0, &mut needed, &mut got, info.as_mut_ptr(), &mut reasons) {
                ERROR_MORE_DATA => info.resize(needed as usize + 8, Default::default()), // list can grow between calls
                0 => return Ok(info[..got as usize].iter().map(|p| Holder {
                    pid: p.Process.dwProcessId,
                    started: ft(p.Process.ProcessStartTime),
                    app: wide(&p.strAppName),
                    service: wide(&p.strServiceShortName),
                    kind: p.ApplicationType,
                }).collect()),
                e => ck(e)?,
            }
        }
    }
    Err(io::Error::from_raw_os_error(ERROR_MORE_DATA as i32))
}

pub struct Proc { pub pid: u32, pub ppid: u32, pub exe: String }

pub fn processes() -> io::Result<Vec<Proc>> {
    unsafe {
        let h = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if h == INVALID_HANDLE_VALUE { return Err(io::Error::last_os_error()); }
        let h = OwnedHandle::from_raw_handle(h);
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let (mut out, mut ok) = (vec![], Process32FirstW(h.as_raw_handle(), &mut e));
        while ok != 0 {
            out.push(Proc { pid: e.th32ProcessID, ppid: e.th32ParentProcessID, exe: wide(&e.szExeFile) });
            ok = Process32NextW(h.as_raw_handle(), &mut e);
        }
        Ok(out)
    }
}

/// Creation time (FILETIME ticks); None when the process is gone or protected.
pub fn started(pid: u32) -> Option<u64> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h == null_mut() { return None; }
        let h = OwnedHandle::from_raw_handle(h);
        let mut t = [FILETIME::default(); 4];
        let [c, e, k, u] = &mut t;
        (GetProcessTimes(h.as_raw_handle(), c, e, k, u) != 0).then(|| ft(t[0]))
    }
}

/// [holder, parent, grandparent...]. Windows reuses PIDs and never clears ppid: a "parent" younger than its child is a stranger.
pub fn chain<'a>(procs: &'a [Proc], pid: u32, started: impl Fn(u32) -> Option<u64>) -> Vec<&'a Proc> {
    let mut out: Vec<&Proc> = vec![];
    let mut cur = pid;
    while let Some(p) = procs.iter().find(|p| p.pid == cur) {
        if cur == 0 || out.iter().any(|q| q.pid == cur) { break; }
        if let Some(child) = out.last() {
            match (started(cur), started(child.pid)) { (Some(a), Some(b)) if a <= b => {} _ => break }
        }
        out.push(p);
        cur = p.ppid;
    }
    out
}

fn ft(t: FILETIME) -> u64 { (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64 }
fn wide(s: &[u16]) -> String { String::from_utf16_lossy(&s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())]) }

#[cfg(test)]
mod tests {
    use super::*;
    fn p(pid: u32, ppid: u32) -> Proc { Proc { pid, ppid, exe: String::new() } }
    #[test]
    fn chain_stops_at_reused_pid_and_cycles() {
        let v = [p(10, 20), p(20, 30), p(30, 10)];
        let ids = |t: fn(u32) -> Option<u64>| chain(&v, 10, t).iter().map(|p| p.pid).collect::<Vec<_>>();
        assert_eq!(ids(|p| Some(100 - p as u64)), [10, 20, 30]); // older up the chain, cycle cut
        assert_eq!(ids(|p| Some(p as u64)), [10]); // "parent" younger than the child
    }
    #[test]
    fn own_chain_is_live() {
        let all = processes().unwrap();
        assert!(chain(&all, std::process::id(), started).len() >= 2);
    }
}
