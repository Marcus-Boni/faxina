//! O que abre sozinho quando a pessoa entra no Windows. Só lê: ligar e desligar é na tela do próprio Windows.
use crate::memory::{description, short};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::Registry::*;

/// Um programa que está ligado para abrir com o Windows.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Opens {
    pub name: String,
    /// O executável, sem `.exe`, como em `memory::Using`.
    pub exe: String,
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
/// Onde o Windows anota o que a pessoa desligou. A entrada original continua no lugar dela.
const SWITCHES: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

/// Só os ligados, em ordem alfabética. Ficam de fora os apps da Microsoft Store, os serviços e as tarefas agendadas.
pub fn at_startup() -> Vec<Opens> {
    let mut out = vec![];
    for (root, key, switch) in [
        (HKEY_CURRENT_USER, RUN, "Run"),
        (HKEY_LOCAL_MACHINE, RUN, "Run"),
        (HKEY_LOCAL_MACHINE, RUN_32, "Run32"),
    ] {
        for name in values(root, key) {
            if is_on(root, switch, &name)
                && let Some(line) = text(root, key, &name)
            {
                out.push(opens(&name, &line));
            }
        }
    }
    for (root, base) in [
        (HKEY_CURRENT_USER, "APPDATA"),
        (HKEY_LOCAL_MACHINE, "ProgramData"),
    ] {
        let Some(base) = std::env::var_os(base) else {
            continue;
        };
        let dir = Path::new(&base).join(r"Microsoft\Windows\Start Menu\Programs\Startup");
        for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let file = f.file_name().to_string_lossy().into_owned();
            if file.eq_ignore_ascii_case("desktop.ini") || !is_on(root, "StartupFolder", &file) {
                continue;
            }
            // shortcut: usa o nome do atalho, sem abrir o que ele aponta; ler o alvo se a memória dele fizer falta.
            let name = f
                .path()
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            out.push(Opens {
                exe: name.clone(),
                name,
            });
        }
    }
    out.sort_by_key(|o| o.name.to_lowercase());
    out.dedup();
    out
}

/// A tela do Windows em que se liga e desliga cada um.
pub fn open_settings() -> io::Result<()> {
    let windows = std::env::var_os("SystemRoot").ok_or(io::ErrorKind::NotFound)?;
    let explorer = Path::new(&windows).join("explorer.exe");
    Command::new(explorer)
        .arg("ms-settings:startupapps")
        .spawn()
        .map(drop)
}

/// O primeiro byte é ímpar no que está desligado. Sem anotação, ninguém mexeu: está ligado.
fn is_on(root: HKEY, switch: &str, name: &str) -> bool {
    let mut b = [0u8; 64];
    let read = read(
        root,
        &format!(r"{SWITCHES}\{switch}"),
        name,
        RRF_RT_REG_BINARY,
        &mut b,
    );
    read.is_none_or(|n| on(&b[..n]))
}
fn on(switch: &[u8]) -> bool {
    switch.first().is_none_or(|b| b & 1 == 0)
}

fn opens(entry: &str, line: &str) -> Opens {
    let (exe, args) = split(line, |p| p.is_file());
    let stem = |p: &Path| short(&p.file_name().unwrap_or_default().to_string_lossy());
    // Muitos programas abrem por um atualizador, que diz qual é o de verdade.
    const START: &str = "--processstart ";
    if let Some(i) = args.to_ascii_lowercase().find(START) {
        let real = stem(&split(&args[i + START.len()..], |_| false).0);
        return Opens {
            name: real.clone(),
            exe: real,
        };
    }
    Opens {
        name: description(&exe.to_string_lossy()).unwrap_or_else(|| entry.to_owned()),
        exe: stem(&exe),
    }
}

/// (executável, argumentos). Sem aspas, um caminho com espaços só se resolve como o Windows faz: tentando.
fn split(line: &str, is_file: impl Fn(&Path) -> bool) -> (PathBuf, &str) {
    let line = line.trim();
    if let Some((exe, args)) = line.strip_prefix('"').and_then(|l| l.split_once('"')) {
        return (exe.into(), args);
    }
    let spaces = line.match_indices(' ').map(|(i, _)| i).chain([line.len()]);
    let found = spaces.clone().find(|&i| is_file(Path::new(&line[..i])));
    let end = found.or(spaces.clone().next()).unwrap_or(line.len());
    (line[..end].into(), &line[end..])
}

/// Um texto do registro, já com as variáveis de ambiente trocadas.
pub(crate) fn text(root: HKEY, key: &str, name: &str) -> Option<String> {
    let mut b = [0u8; 8192];
    let n = read(root, key, name, RRF_RT_REG_SZ, &mut b)?;
    let all: Vec<u16> = b[..n]
        .as_chunks()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .collect();
    Some(crate::lock::wide(&all).trim().to_owned()).filter(|t| !t.is_empty())
}

fn read(
    root: HKEY,
    key: &str,
    name: &str,
    kind: REG_ROUTINE_FLAGS,
    to: &mut [u8],
) -> Option<usize> {
    let mut size = to.len() as u32;
    let (key, name) = (w(key), w(name));
    // SAFETY: os textos terminam em zero e `size` limita a escrita em `to`.
    let st = unsafe {
        let to = to.as_mut_ptr().cast();
        RegGetValueW(
            root,
            key.as_ptr(),
            name.as_ptr(),
            kind,
            null_mut(),
            to,
            &mut size,
        )
    };
    (st == ERROR_SUCCESS).then_some(size as usize)
}

/// Os nomes do que há em uma chave do registro.
fn values(root: HKEY, key: &str) -> Vec<String> {
    let (mut h, mut out) = (null_mut(), vec![]);
    // SAFETY: a chave aberta é nossa e fecha no fim; `n` limita a escrita no nome, que tem no máximo 16383 letras.
    unsafe {
        if RegOpenKeyExW(root, w(key).as_ptr(), 0, KEY_QUERY_VALUE, &mut h) != ERROR_SUCCESS {
            return out;
        }
        let mut b = vec![0u16; 16384];
        for i in 0.. {
            let mut n = b.len() as u32;
            if RegEnumValueW(
                h,
                i,
                b.as_mut_ptr(),
                &mut n,
                null(),
                null_mut(),
                null_mut(),
                null_mut(),
            ) != ERROR_SUCCESS
            {
                break;
            }
            out.push(String::from_utf16_lossy(&b[..n as usize]));
        }
        RegCloseKey(h);
    }
    out
}

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_is_found_with_and_without_quotes() {
        let there = |p: &Path| p == Path::new(r"C:\Meus Programas\Um App.exe");
        let cut = |line| {
            let (exe, args) = split(line, there);
            (exe.to_string_lossy().into_owned(), args.trim().to_owned())
        };
        let want = (
            r"C:\Meus Programas\Um App.exe".to_owned(),
            "--quieto".to_owned(),
        );
        assert_eq!(cut(r#""C:\Meus Programas\Um App.exe" --quieto"#), want);
        assert_eq!(cut(r"C:\Meus Programas\Um App.exe --quieto"), want);
        assert_eq!(cut(r"C:\sumiu.exe -x").0, r"C:\sumiu.exe");
        assert_eq!(cut("").0, "");
    }

    #[test]
    fn a_program_turned_off_in_windows_is_left_out() {
        assert!(on(&[]) && on(&[2, 0, 0]) && on(&[6]));
        assert!(!on(&[3, 0, 0]) && !on(&[7]));
    }

    #[test]
    fn an_updater_gives_the_name_of_the_real_program() {
        let got = opens(
            "Conversa",
            r#""C:\nada\Update.exe" --processStart "Conversa.exe""#,
        );
        assert_eq!(
            (got.name.as_str(), got.exe.as_str()),
            ("Conversa", "Conversa")
        );
        let got = opens(
            "App",
            r#""C:\nada\Update.exe" --processStart "Meu App.exe" --process-start-args "-x""#,
        );
        assert_eq!(
            (got.name.as_str(), got.exe.as_str()),
            ("Meu App", "Meu App")
        );
        let got = opens("Relógio", r"C:\nada\relogio.exe -m");
        assert_eq!(
            (got.name.as_str(), got.exe.as_str()),
            ("Relógio", "relogio")
        );
    }
}
