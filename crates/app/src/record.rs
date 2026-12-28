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

#[derive(Debug, PartialEq, Eq)]
pub enum Status {
    Missing,
    Partial(PathBuf),
    Complete(PathBuf),
}

impl Status {
    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::Missing => None,
            Self::Partial(p) | Self::Complete(p) => Some(p),
        }
    }

    pub fn warning(&self, l: Lang) -> Option<&'static str> {
        match self {
            Self::Missing => Some(l.t(
                "Registro não salvo. Confira os resultados abaixo antes de sair desta tela.",
                "Record not saved. Check the results below before leaving this screen.",
            )),
            Self::Partial(_) => Some(l.t(
                "Registro incompleto. Confira os resultados abaixo antes de sair desta tela.",
                "Incomplete record. Check the results below before leaving this screen.",
            )),
            Self::Complete(_) => None,
        }
    }
}

pub struct Record {
    pub path: PathBuf,
    file: File,
    lang: Lang,
    failed: bool,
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

/// Para onde foi o espaço que o Docker soltou: os 0 B da linha, sozinhos, pareceriam falha.
pub fn inside_docker(l: Lang, x: &StepResult) -> Option<String> {
    if x.id != "docker-prune" || x.error.is_some() {
        return None;
    }
    let much = x.inside.map(|b| l.size(b));
    Some(match (l, much) {
        (Lang::Pt, Some(b)) => format!(
            "O Docker soltou {b}, que ficam no disco virtual dele. Para devolver ao Windows, é preciso compactar esse disco."
        ),
        (Lang::Pt, None) => "O que o Docker soltou fica no disco virtual dele. Para devolver ao Windows, é preciso compactar esse disco.".into(),
        (_, Some(b)) => format!(
            "Docker released {b}, which stays in its virtual disk. To return it to Windows, that disk must be compacted."
        ),
        _ => "What Docker released stays in its virtual disk. To return it to Windows, that disk must be compacted.".into(),
    })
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
        let mut r = Self {
            path,
            file,
            lang,
            failed: false,
        };
        if let Err(e) = r.write(&t) {
            // Sem espaço: melhor nenhum registro do que um cortado que parece inteiro.
            let path = r.path.clone();
            drop(r);
            let _ = fs::remove_file(path);
            return Err(e);
        }
        Ok(r)
    }
    pub fn step(&mut self, x: &StepResult) {
        // Depois de uma falha, não anexar um fim normal a um arquivo cortado.
        if self.failed {
            return;
        }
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
        if let Some(where_to) = inside_docker(l, x) {
            let _ = writeln!(t, "  {where_to}");
        }
        if x.skipped_total > 0 {
            let kept = l.t("Arquivos que ficaram", "Files kept");
            let _ = writeln!(t, "  {kept}: {}", l.count(x.skipped_total));
        }
        for s in &x.skipped {
            let who = s.held_by.join("; ");
            let _ = writeln!(t, "    {} · {} {who}", s.path.display(), l.text(&s.reason));
        }
        self.failed = self.write(&t).is_err();
    }
    pub fn end(mut self, r: &Report) -> Status {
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
        if self.failed || self.write(&t).is_err() {
            Status::Partial(self.path)
        } else {
            Status::Complete(self.path)
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_write_never_leaves_a_complete_record() {
        let dir = std::env::temp_dir().join(format!("faxina-write-{}", std::process::id()));
        let plan = Plan {
            steps: vec![],
            estimate: 0,
        };
        let report = Report::default();
        for fail_at_step in [true, false] {
            let mut r = Record::start(&dir, Lang::Pt, &plan).unwrap();
            let path = r.path.clone();
            // Um arquivo no lugar da pasta impede criar o registro.
            assert!(Record::start(&path, Lang::Pt, &plan).is_err());
            let read_only = File::open(&path).unwrap();
            if fail_at_step {
                let writable = std::mem::replace(&mut r.file, read_only);
                r.step(&StepResult::default());
                // Mesmo que volte a gravar, já perdemos uma etapa.
                r.file = writable;
            } else {
                r.step(&StepResult::default());
                r.file = read_only;
            }
            assert_eq!(r.end(&report), Status::Partial(path.clone()));
            let text = fs::read_to_string(path).unwrap();
            assert!(text.contains("O que foi confirmado"));
            assert!(!text.contains("Fim da limpeza"));
        }
        fs::remove_dir_all(dir).unwrap();
    }
}
