//! Onde as coisas ficam nesta máquina. Os testes trocam tudo por pastas de mentira.
use crate::measure::Measured;
use crate::measure::exists;
use faxina_disk::lock;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures,
    FOLDERID_Videos, SHGetKnownFolderPath,
};

pub(crate) struct Env {
    pub home: PathBuf,
    pub local: PathBuf,
    pub roaming: PathBuf,
    pub temp: PathBuf,
    /// Pastas pessoais, onde quer que a pessoa as tenha posto.
    pub personal: Vec<PathBuf>,
    /// Nomes em maiúsculas.
    pub vars: HashMap<String, String>,
    pub path: Vec<PathBuf>,
    /// Executáveis abertos agora, em minúsculas.
    pub running: fn() -> Vec<String>,
    pub measured: Arc<Measured>,
}

/// Análise e simulação são chamadas separadas no mesmo processo.
static MEASURED: LazyLock<Arc<Measured>> = LazyLock::new(Arc::default);

impl Env {
    /// `None` quando o Windows não diz onde fica o perfil: sem isso não há o que limpar com segurança.
    pub fn real() -> Option<Self> {
        let vars: HashMap<String, String> = std::env::vars_os()
            .filter_map(|(k, v)| {
                Some((k.into_string().ok()?.to_uppercase(), v.into_string().ok()?))
            })
            .collect();
        let dir = |k: &str| vars.get(k).map(PathBuf::from).filter(|p| p.is_absolute());
        let ids = [
            FOLDERID_Desktop,
            FOLDERID_Documents,
            FOLDERID_Downloads,
            FOLDERID_Music,
            FOLDERID_Pictures,
            FOLDERID_Videos,
        ];
        let cwd = std::env::current_dir().ok();
        let home = dir("USERPROFILE")?;
        Some(Self {
            personal: ids
                .iter()
                .filter_map(known_folder)
                // Movidas para o OneDrive, as pastas antigas costumam continuar no perfil.
                .chain(
                    [
                        "Desktop",
                        "Documents",
                        "Downloads",
                        "Music",
                        "Pictures",
                        "Videos",
                    ]
                    .map(|d| home.join(d)),
                )
                .collect(),
            home,
            local: dir("LOCALAPPDATA")?,
            roaming: dir("APPDATA")?,
            temp: std::env::temp_dir(),
            // A pasta atual fica de fora: um npm.cmd plantado nela rodaria no lugar do verdadeiro.
            path: std::env::split_paths(std::env::var_os("PATH")?.as_os_str())
                .filter(|p| p.is_absolute() && Some(p) != cwd.as_ref())
                .collect(),
            running: || {
                lock::processes()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|p| p.exe.to_lowercase())
                    .collect()
            },
            vars,
            measured: MEASURED.clone(),
        })
    }

    /// A pasta dita por uma variável de ambiente, ou o lugar de costume.
    pub fn dir(&self, var: &str, usual: PathBuf) -> PathBuf {
        self.vars
            .get(var)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or(usual)
    }

    /// O lugar de costume, quando a variável já aponta para outro e o antigo ficou para trás, ocupando espaço.
    pub fn left_behind(&self, var: &str, usual: &Path) -> Option<PathBuf> {
        let now = self.dir(var, usual.into());
        let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
        let real = |p: &Path| p.canonicalize().map_or_else(|_| lower(p), |p| lower(&p));
        // Um dentro do outro ainda é o cache em uso.
        let apart = |a: &Path, b: &Path| !a.starts_with(b) && !b.starts_with(a);
        // Um atalho no lugar antigo leva a uma pasta que não é dele.
        (exists(usual) && apart(&lower(&now), &lower(usual)) && apart(&real(&now), &real(usual)))
            .then(|| usual.into())
    }

    /// Todas as instalações de um programa, na ordem do PATH.
    pub fn which_all(&self, name: &str) -> Vec<PathBuf> {
        let mut found: Vec<PathBuf> = vec![];
        for dir in &self.path {
            let hit = ["exe", "cmd", "bat"]
                .iter()
                .map(|e| dir.join(format!("{name}.{e}")))
                .find(|p| p.is_file());
            if let Some(p) = hit.filter(|p| !found.contains(p)) {
                found.push(p);
            }
        }
        found
    }
    pub fn which(&self, name: &str) -> Option<PathBuf> {
        self.which_all(name).into_iter().next()
    }

    /// Dos programas dados (executável, nome para a pessoa), os nomes dos que estão abertos agora.
    pub fn open_now(&self, programs: &[(String, String)]) -> Vec<String> {
        if programs.is_empty() {
            return vec![];
        }
        let running = (self.running)();
        programs
            .iter()
            .filter(|(exe, _)| running.contains(&exe.to_lowercase()))
            .map(|(_, name)| name.clone())
            .collect()
    }
}

fn known_folder(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    let mut p = std::ptr::null_mut();
    // SAFETY: em caso de sucesso `p` é um texto terminado em zero, que copiamos antes de liberar; liberar nulo é permitido.
    unsafe {
        let ok = SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut p) >= 0;
        let text = ok.then(|| {
            let len = (0..).take_while(|&i| *p.add(i) != 0).count();
            std::os::windows::ffi::OsStringExt::from_wide(std::slice::from_raw_parts(p, len))
        });
        CoTaskMemFree(p.cast());
        text.map(|t: std::ffi::OsString| Path::new(&t).to_path_buf())
    }
}
