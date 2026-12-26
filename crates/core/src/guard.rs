//! O que nunca pode ser apagado, valendo no instante da exclusão.
use crate::entry::{Entry, Meter};
use crate::env::Env;
use crate::measure::subdirs;
use crate::model::{Action, Config};
use faxina_disk::remove::{self, Error, FileKey, Target, What};
use std::io;
use std::path::{Path, PathBuf};

/// Pasta que um programa de nuvem espelha: apagar aqui apagaria lá.
pub(crate) fn is_cloud(name: &str) -> bool {
    let known = [
        "onedrive",
        "dropbox",
        "google drive",
        "googledrive",
        "my drive",
        "meu drive",
        "icloud",
        "iclouddrive",
    ];
    // "OneDrive - Empresa", "Dropbox (Pessoal)"; mas não um projeto chamado "dropbox-clone".
    let name = name.to_lowercase();
    known
        .iter()
        .filter_map(|k| name.strip_prefix(k))
        .any(|rest| rest.is_empty() || rest.starts_with(' '))
}

/// Caminhos reais, já resolvidos.
pub(crate) struct Guard {
    /// As que a pessoa escolheu: nenhuma exceção vale para elas.
    chosen: Vec<PathBuf>,
    always: Vec<PathBuf>,
    personal: Vec<PathBuf>,
    /// Onde programas isolados, sem acesso às pastas da pessoa, escrevem: como se chama e como é de verdade.
    sandboxed: Vec<(PathBuf, PathBuf)>,
}

impl Guard {
    pub fn new(env: &Env, cfg: &Config) -> Self {
        let (home, local, roaming) = (&env.home, &env.local, &env.roaming);
        let vars = [
            "SYSTEMROOT",
            "PROGRAMFILES",
            "PROGRAMFILES(X86)",
            "PROGRAMW6432",
            "PROGRAMDATA",
            "ONEDRIVE",
            "ONEDRIVECONSUMER",
            "ONEDRIVECOMMERCIAL",
            "PNPM_HOME",
        ];
        let mut always: Vec<PathBuf> = vars
            .iter()
            .filter_map(|v| env.vars.get(*v))
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .collect();
        let cloud = |p: &PathBuf| {
            p.file_name()
                .is_some_and(|n| is_cloud(&n.to_string_lossy()))
        };
        always.extend(subdirs(home).into_iter().filter(cloud));
        let secrets = [".ssh", ".aws", ".azure", ".kube", ".gnupg", ".docker"];
        always.extend(secrets.map(|d| home.join(d)));
        always.extend(["pipx", r".claude\plugins"].map(|d| home.join(d)));
        let programs = [
            r"Microsoft\WinGet",
            "pnpm",
            "Docker",
            "Claude-Data",
            "Programs",
        ];
        always.extend(programs.map(|d| local.join(d)));
        always.extend(["npm", "uv"].map(|d| roaming.join(d)));
        always.extend(('A'..='Z').map(|c| PathBuf::from(format!(r"{c}:\.pnpm-store"))));
        // A memória dos projetos mora ao lado do histórico de conversas.
        let claude = env
            .dir("CLAUDE_CONFIG_DIR", home.join(".claude"))
            .join("projects");
        always.extend(subdirs(&claude).into_iter().map(|p| p.join("memory")));
        let sandboxed = [local.with_file_name("LocalLow"), local.join("Packages")];
        Self {
            sandboxed: sandboxed
                .into_iter()
                // Se ela não abre, fica um lugar que nunca confere, e nada dali sai.
                .map(|d| (d.clone(), d.canonicalize().unwrap_or_default()))
                .collect(),
            chosen: finals(&cfg.protected),
            always: finals(&always),
            personal: finals(&env.personal),
        }
    }

    /// (raízes permitidas, protegidas) de um alvo.
    fn limits(&self, e: &Entry, path: &Path) -> io::Result<(Vec<PathBuf>, Vec<PathBuf>)> {
        let root = match &e.project {
            Some(unit) => unit.canonicalize()?,
            None => {
                let dir = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
                let real = dir.canonicalize()?;
                // Um atalho criado ali por um programa isolado faria o Faxina apagar outra coisa por ele.
                let moved = |(named, base): &(PathBuf, PathBuf)| {
                    dir.strip_prefix(named).is_ok_and(|rel| {
                        let expected = base.join(rel);
                        !real.as_os_str().eq_ignore_ascii_case(expected.as_os_str())
                    })
                };
                if self.sandboxed.iter().any(moved) {
                    return Err(io::ErrorKind::PermissionDenied.into());
                }
                real
            }
        };
        if root.iter().any(|n| is_cloud(&n.to_string_lossy())) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        // Um projeto pode morar em Documentos; nada mais dali pode ser tocado.
        let lifted = |p: &&PathBuf| e.project.is_none() || !root.starts_with(p);
        let protected = self
            .chosen
            .iter()
            .chain(&self.always)
            .chain(self.personal.iter().filter(lifted))
            .cloned()
            .collect();
        Ok((vec![root], protected))
    }

    /// Só o que passaria pela trava aparece na tela. Falso = não sobrou nada para oferecer.
    pub fn admit(&self, e: &mut Entry) -> bool {
        let had = !e.what.is_empty();
        // Um comando esvazia tudo ou nada.
        if matches!(e.item.action, Action::Command { .. }) {
            // O do pnpm só tira pacotes sem uso, de um armazém que mora em lugar protegido.
            let ours = self.always.iter().chain(&self.personal);
            let ours = ours.filter(|_| e.meter != Meter::Unlinked);
            let mut all = self.chosen.iter().chain(ours);
            let folders = e.what.iter().chain(&e.watch).chain(&e.reach);
            let Ok(reals) = folders
                .map(|p| p.canonicalize())
                .collect::<Result<Vec<_>, _>>()
            else {
                return false;
            };
            return !all.any(|p| reals.iter().any(|r| r.starts_with(p) || p.starts_with(r)));
        }
        if matches!(e.item.action, Action::Delete { .. }) {
            let was = e.clone();
            // Vizinhos têm os mesmos limites, e uma pasta temporária tem milhares deles.
            let mut last = None;
            e.keep(|p| {
                let (Some(dir), Some(name)) = (p.parent(), p.file_name()) else {
                    return false;
                };
                if last.as_ref().is_none_or(|(d, _)| d != dir) {
                    last = Some((
                        dir.to_path_buf(),
                        dir.canonicalize()
                            .and_then(|real| Ok((real, self.limits(&was, p)?))),
                    ));
                }
                let Some((_, Ok((real, (allowed, protected))))) = &last else {
                    return false;
                };
                remove::guard(&real.join(name), allowed, protected).is_ok()
            });
        }
        !had || !e.what.is_empty()
    }

    /// Abre o alvo já conferido; o que foi conferido é o que será apagado.
    pub fn open(&self, e: &Entry, path: &Path, key: FileKey) -> Result<Target, Error> {
        let (allowed, protected) = self.limits(e, path)?;
        remove::open(path, key, What::Whole, &allowed, &protected)
    }
}

/// O que não existe não precisa de proteção; o que existe e não abre fica protegido pelo nome. Num disco que não
/// responde (leitor vazio, BitLocker trancado) nada pode ser apagado, e o erro dele barraria a exclusão nos outros.
pub(crate) fn finals(paths: &[PathBuf]) -> Vec<PathBuf> {
    paths
        .iter()
        .filter_map(|p| match p.canonicalize() {
            Ok(real) => Some(real),
            Err(e) if e.kind() == io::ErrorKind::NotFound || silent(p) => None,
            Err(_) => Some(format!(r"\\?\{}", p.display()).into()),
        })
        .collect()
}

/// O disco inteiro não responde. Sem permissão na raiz é outra coisa: o disco está lá.
fn silent(p: &Path) -> bool {
    let root = p.ancestors().last().unwrap_or(p);
    root.canonicalize()
        .is_err_and(|e| e.kind() != io::ErrorKind::PermissionDenied)
}

/// `.faxina-<16 hex>`: pasta que uma limpeza interrompida deixou para trás, já fora de uso.
pub(crate) fn is_leftover(name: &str) -> bool {
    name.strip_prefix(".faxina-")
        .is_some_and(|x| x.len() == 16 && x.bytes().all(|b| b.is_ascii_hexdigit()))
}
