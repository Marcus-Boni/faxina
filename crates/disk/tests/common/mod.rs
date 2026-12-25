//! Pasta descartável: só o que é criado aqui dentro pode ser apagado pelos testes.
use std::hash::{BuildHasher, RandomState};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{fs, ops::Deref};

pub struct Fixture(PathBuf);
impl Fixture {
    pub fn new() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "faxina-test-{:016x}",
            RandomState::new().hash_one(0)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    /// Cria o arquivo (e as pastas até ele) com `kib` KiB e devolve o caminho.
    pub fn file(&self, name: &str, kib: usize) -> PathBuf {
        let p = self.join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, vec![b'x'; kib * 1024]).unwrap();
        p
    }
}
impl Deref for Fixture {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let r = fs::remove_dir_all(&self.0); // o do std não entra em links
        if !std::thread::panicking() {
            r.unwrap();
        }
    }
}

pub fn run(exe: &str, args: &[&str], paths: &[&Path]) {
    let ok = Command::new(exe)
        .args(args)
        .args(paths)
        .stdout(Stdio::null())
        .status()
        .unwrap()
        .success();
    assert!(ok, "{exe} {args:?}");
}
pub fn junction(at: &Path, to: &Path) {
    let at: PathBuf = at.components().collect(); // o mklink toma "/" por opção
    run("cmd", &["/c", "mklink", "/J"], &[&at, to]);
    assert!(
        fs::read_dir(at).unwrap().count() > 0,
        "a junction precisa mostrar o que há do outro lado"
    );
}
