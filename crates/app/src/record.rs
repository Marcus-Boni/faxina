//! Registro em texto do que cada limpeza apagou. Fica só neste computador. O plano é gravado antes de começar: se a
//! energia cair no meio, ainda dá para saber o que estava sendo apagado.
use crate::lang::Lang;
use faxina_core::{Plan, Report, StepResult};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

const KEEP: usize = 50;
const CLEANUP: &str = "limpeza-";
const CRASH: &str = "falha-";

pub struct Record {
    pub path: PathBuf,
    file: File,
    lang: Lang,
}

/// O dia no fuso da pessoa, como "2026-12-26".
pub fn today() -> String {
    now().0
}

/// (data, hora) no fuso da pessoa.
fn now() -> (String, String) {
    let mut t = Default::default();
    // SAFETY: só preenche a estrutura.
    unsafe { GetLocalTime(&mut t) };
    (
        format!("{:04}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay),
        format!("{:02}:{:02}:{:02}", t.wHour, t.wMinute, t.wSecond),
    )
}

/// Um arquivo novo, sem escrever por cima de outro. Os mais velhos do mesmo tipo saem; o nome ordena pela data.
fn create(dir: &Path, kind: &str) -> io::Result<(PathBuf, File)> {
    fs::create_dir_all(dir)?;
    let mut old: Vec<PathBuf> = fs::read_dir(dir)?
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with(kind) && name.ends_with(".txt")
        })
        .map(|e| e.path())
        .collect();
    old.sort();
    for p in old.iter().rev().skip(KEEP - 1) {
        let _ = fs::remove_file(p);
    }
    let (day, time) = now();
    let stem = format!("{kind}{day}-{}", time.replace(':', ""));
    let mut last = io::ErrorKind::AlreadyExists.into();
    for n in 0..10 {
        let path = dir.join(format!("{stem}-{n}.txt"));
        match File::create_new(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) => last = e,
        }
    }
    Err(last)
}

impl Record {
    pub fn start(dir: &Path, lang: Lang, plan: &Plan) -> io::Result<Self> {
        let (day, time) = now();
        let mut t = format!("Faxina {} · {day} {time}\n\n", env!("CARGO_PKG_VERSION"));
        t += lang.t("O que foi confirmado:\n", "What was confirmed:\n");
        for s in &plan.steps {
            let size = lang.size(s.item.size.bytes());
            let _ = writeln!(t, "\n{} ({size})", lang.text(&s.item.name));
            for l in &s.lines {
                let _ = match l.bytes {
                    Some(b) => writeln!(t, "  {} ({})", l.what, lang.size(b)),
                    None => writeln!(t, "  {}", l.what),
                };
            }
        }
        t += lang.t("\nO que aconteceu:\n", "\nWhat happened:\n");
        let (path, file) = create(dir, CLEANUP)?;
        let mut r = Self { path, file, lang };
        if let Err(e) = r.write(&t) {
            // Sem espaço: melhor nenhum registro do que um cortado que parece inteiro.
            let path = r.path.clone();
            drop(r);
            let _ = fs::remove_file(path);
            return Err(e);
        }
        Ok(r)
    }
    pub fn step(&mut self, x: &StepResult) -> io::Result<()> {
        let l = self.lang;
        let freed = l.t("liberados", "freed");
        let mut t = format!(
            "\n{} {}: {} {freed}\n",
            now().1,
            l.text(&x.name),
            l.size(x.freed)
        );
        if let Some(e) = &x.error {
            let _ = writeln!(t, "  {}", l.text(e));
        }
        if x.skipped_total > 0 {
            let kept = l.t("Arquivos que ficaram", "Files kept");
            let _ = writeln!(t, "  {kept}: {}", l.count(x.skipped_total));
        }
        for s in &x.skipped {
            let who = s.held_by.join("; ");
            let _ = writeln!(t, "    {} · {} {who}", s.path.display(), l.text(&s.reason));
        }
        self.write(&t)
    }
    pub fn end(&mut self, r: &Report) -> io::Result<()> {
        let l = self.lang;
        let mut t = format!(
            "\n{} {}\n",
            now().1,
            if r.cancelled {
                l.t("Limpeza interrompida.", "Cleanup stopped.")
            } else {
                l.t("Fim da limpeza.", "End of cleanup.")
            }
        );
        for d in &r.disks {
            let _ = writeln!(
                t,
                "{}: {} → {}",
                d.letter,
                l.size(d.before),
                l.size(d.after)
            );
        }
        self.write(&t)
    }
    fn write(&mut self, t: &str) -> io::Result<()> {
        self.file.write_all(t.replace('\n', "\r\n").as_bytes())?;
        self.file.sync_data()
    }
}

/// Falha do próprio programa: sem isto ela sumiria, porque a versão publicada não tem terminal.
pub fn log_crashes(dir: PathBuf) {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Ok((_, mut file)) = create(&dir, CRASH) {
            let (day, time) = now();
            let thread = std::thread::current();
            let _ = write!(
                file,
                "Faxina {} · {day} {time} · {}\r\n{info}\r\n",
                env!("CARGO_PKG_VERSION"),
                thread.name().unwrap_or("?"),
            );
        }
        before(info);
    }));
}
