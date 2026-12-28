//! Só consulta a publicação estável. O navegador abre a página por ação da pessoa.
use crate::lang::Lang;
use serde_json::Value;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Networking::WinHttp::*;
use windows_sys::core::w;

pub const RELEASES: &str = "https://github.com/Marcus-Boni/faxina/releases";

#[derive(Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub url: String,
}

impl Release {
    pub fn label(&self, lang: Lang) -> String {
        match lang {
            Lang::Pt => format!("Versão {} disponível", self.version),
            Lang::En => format!("Version {} available", self.version),
        }
    }
}

/// O que se sabe da versão publicada.
#[derive(Debug, Default, PartialEq, Eq)]
pub enum Latest {
    /// Ainda sem consulta desde que o app abriu.
    #[default]
    Unasked,
    Asking,
    Installed,
    Newer(Release),
    /// Sem resposta, ou com uma que não dá para entender.
    Failed,
}

// O Faxina publica versões estáveis no formato vX.Y.Z.
fn numbers(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.split('.');
    let mut result = [0; 3];
    for n in &mut result {
        let part = parts.next()?;
        if !part.bytes().all(|b| b.is_ascii_digit()) || part.len() > 1 && part.starts_with('0') {
            return None;
        }
        *n = part.parse().ok()?;
    }
    parts.next().is_none().then_some(result)
}

pub fn compare(installed: &str, body: &[u8]) -> Latest {
    read(installed, body).unwrap_or(Latest::Failed)
}
fn read(installed: &str, body: &[u8]) -> Option<Latest> {
    let data: Value = serde_json::from_slice(body).ok()?;
    if data["draft"] != false || data["prerelease"] != false {
        return None;
    }
    let tag = data["tag_name"].as_str()?;
    let version = tag.strip_prefix('v').unwrap_or(tag);
    if numbers(version)? <= numbers(installed)? {
        return Some(Latest::Installed);
    }
    // Nunca abrir um endereço arbitrário vindo da resposta.
    Some(Latest::Newer(Release {
        version: version.into(),
        url: format!("{RELEASES}/tag/{tag}"),
    }))
}

struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void) -> Option<Self> {
        (!raw.is_null()).then(|| Self(raw))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: este é o único dono do handle retornado pelo WinHTTP.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Uma consulta por abertura, fora da thread da janela. Sem rede, segue sem aviso.
pub fn latest() -> Option<Vec<u8>> {
    // SAFETY: chamadas síncronas, strings terminadas em zero e buffers com o tamanho
    // indicado. Os handles vivem até o fim da consulta e fecham na ordem inversa.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("Faxina"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(session.0, 3000, 3000, 3000, 5000) == 0 {
            return None;
        }
        let connection = Handle::new(WinHttpConnect(
            session.0,
            w!("api.github.com"),
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        ))?;
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("GET"),
            w!("/repos/Marcus-Boni/faxina/releases/latest"),
            null(),
            null(),
            null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let disable =
            WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_AUTHENTICATION;
        if WinHttpSetOption(
            request.0,
            WINHTTP_OPTION_DISABLE_FEATURE,
            (&raw const disable).cast(),
            size_of::<u32>() as u32,
        ) == 0
            || WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(request.0, null_mut()) == 0
        {
            return None;
        }
        let mut status = 0u32;
        let mut len = size_of::<u32>() as u32;
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            null(),
            (&raw mut status).cast(),
            &mut len,
            null_mut(),
        ) == 0
            || status != HTTP_STATUS_OK
        {
            return None;
        }
        let mut body = Vec::new();
        let mut buf = [0u8; 8192];
        loop {
            let mut read = 0;
            if WinHttpReadData(
                request.0,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut read,
            ) == 0
                || body.len() + read as usize > 256 * 1024
            {
                return None;
            }
            if read == 0 {
                return Some(body);
            }
            body.extend_from_slice(&buf[..read as usize]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_newer_stable_releases_are_offered() {
        let check = |tag: &str| {
            let json = serde_json::json!({"tag_name": tag, "draft": false, "prerelease": false});
            compare("0.9.2", json.to_string().as_bytes())
        };
        for tag in ["v0.9.3", "0.10.0", "v1.0.0"] {
            assert!(matches!(check(tag), Latest::Newer(_)), "{tag}");
        }
        for tag in ["v0.9.2", "v0.8.10"] {
            assert_eq!(check(tag), Latest::Installed, "{tag}");
        }
        // O que não se entende não é "você está em dia".
        for tag in [
            "v0.10",
            "v0.10.0-rc.1",
            "v01.0.0",
            "v1.0.0/..",
            "v1.0.0.0",
            "v1.0.+1",
            "v1.0.18446744073709551616",
        ] {
            assert_eq!(check(tag), Latest::Failed, "{tag}");
        }
        for body in [
            "",
            "{}",
            "not json",
            r#"{"tag_name":"v1.0.0"}"#,
            r#"{"tag_name":"v1.0.0","draft":true,"prerelease":false}"#,
            r#"{"tag_name":"v1.0.0","draft":false,"prerelease":true}"#,
        ] {
            assert_eq!(compare("0.5.0", body.as_bytes()), Latest::Failed);
        }
    }
}
