//! A conta que está usando o Windows agora.
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{CloseHandle, LocalFree};
use windows_sys::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

/// O número da conta (SID). Ao contrário do nome, não muda com o idioma nem precisa de aspas num comando.
pub fn sid() -> Option<String> {
    // Alinhado como a estrutura que o Windows escreve no começo dele.
    let mut buf = [0u64; 32];
    let mut token = null_mut();
    // SAFETY: `buf` vai com o próprio tamanho e vive até o texto ser copiado; o token e o texto são soltos aqui.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let (at, len) = (buf.as_mut_ptr().cast(), size_of_val(&buf) as u32);
        let read = GetTokenInformation(token, TokenUser, at, len, &mut 0) != 0;
        CloseHandle(token);
        let mut text = null_mut();
        let user = buf.as_ptr().cast::<TOKEN_USER>();
        if !read || ConvertSidToStringSidW((*user).User.Sid, &mut text) == 0 {
            return None;
        }
        let len = (0..).take_while(|&i| *text.add(i) != 0).count();
        let sid = String::from_utf16(std::slice::from_raw_parts(text, len)).ok();
        LocalFree(text.cast());
        sid
    }
}

#[cfg(test)]
#[test]
fn the_account_has_a_number() {
    let sid = sid().unwrap();
    assert!(sid.starts_with("S-1-") && !sid.contains(['"', '$', '%', ' ']));
}
