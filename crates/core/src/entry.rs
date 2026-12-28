//! Um item do catálogo por dentro: o que sai, como se mede e o que precisa estar fechado.
use crate::env::Env;
use crate::guard::is_leftover;
use crate::measure::{Measured, exists, sized, subdirs};
use crate::model::*;
use faxina_disk::lock::{Program, running_in, who_holds};
use faxina_disk::tree::Measure;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// Como a medida das pastas vira o tamanho do item.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Meter {
    /// Tudo que está nas pastas volta.
    All,
    /// Pode haver hard links para fora: só volta o que não é dividido com ninguém.
    Links,
    /// O comando tira só o que não tem outro nome no disco (pnpm).
    Unlinked,
    /// Já se sabe, ou não há como saber.
    Fixed(Size),
}

#[derive(Clone, Debug)]
pub(crate) struct Entry {
    pub item: Item,
    /// O que será apagado, ou as pastas que o comando esvazia.
    pub what: Vec<PathBuf>,
    /// Medida de cada `what`, na mesma ordem; vazio = ainda não medido.
    pub parts: Vec<Measure>,
    pub meter: Meter,
    /// Variável que diz ao comando qual pasta limpar: a que foi mostrada, não a de um .npmrc ou pip.ini.
    pub set: Option<(&'static str, PathBuf)>,
    /// Pastas medidas antes e depois do comando, quando ele mexe em mais do que `what`.
    pub watch: Vec<PathBuf>,
    /// Pastas em que o comando também mexe, fora das medidas acima.
    pub reach: Vec<PathBuf>,
    /// O que o comando apaga e não está em pasta nenhuma: os contêineres parados do Docker.
    pub gone: Vec<String>,
    /// Programas que precisam estar fechados: o executável e o nome dele para a pessoa.
    pub closed: Vec<(String, String)>,
    /// Arquivo que o programa mantém trancado enquanto está aberto, e o nome dele para a pessoa.
    pub locks: Vec<(PathBuf, String)>,
    /// Quem está rodando de dentro do item agora.
    pub busy: Vec<String>,
    /// Conferido de novo logo antes de apagar cada caminho.
    pub min_age: Option<Duration>,
    pub project: Option<PathBuf>,
    /// Um programa rodando daqui também usa o item (o projeto inteiro, para as dependências dele).
    pub workplace: Option<PathBuf>,
}

impl Entry {
    pub fn new(
        id: impl Into<String>,
        name: Text,
        group: Group,
        risk: Risk,
        consequence: Text,
    ) -> Self {
        let item = Item {
            id: id.into(),
            name,
            group,
            risk,
            consequence,
            note: None,
            action: Action::Delete { paths: vec![] },
            places: vec![],
            size: Size::Measuring,
            logical: 0,
            unread: false,
            close_first: vec![],
            blocked: None,
            preselect: false,
            idle_days: None,
            idle_limit: None,
            by_hand: false,
            disk: None,
        };
        Self {
            item,
            what: vec![],
            parts: vec![],
            meter: Meter::All,
            set: None,
            watch: vec![],
            reach: vec![],
            gone: vec![],
            closed: vec![],
            locks: vec![],
            busy: vec![],
            min_age: None,
            project: None,
            workplace: None,
        }
    }

    /// Apaga estes caminhos, os que existirem, mais o resto de uma limpeza interrompida ao lado deles.
    pub fn delete(mut self, paths: impl IntoIterator<Item = PathBuf>) -> Self {
        let paths: Vec<PathBuf> = paths.into_iter().collect();
        let mut parents: Vec<&Path> = paths.iter().filter_map(|p| p.parent()).collect();
        parents.dedup();
        let left = |p: &PathBuf| {
            p.file_name()
                .is_some_and(|n| is_leftover(&n.to_string_lossy()))
        };
        let left: Vec<PathBuf> = parents.into_iter().flat_map(subdirs).filter(left).collect();
        self.what = paths
            .into_iter()
            .filter(|p| exists(p) && !left.contains(p))
            .collect();
        self.what.extend(left);
        self.sync();
        self
    }
    /// Roda o comando oficial, que esvazia `folders`.
    pub fn command(
        mut self,
        exe: PathBuf,
        args: Vec<String>,
        folders: impl IntoIterator<Item = PathBuf>,
    ) -> Self {
        self.what = folders.into_iter().filter(|p| exists(p)).collect();
        self.item.action = Action::Command { exe, args };
        self
    }
    /// Só este caminho, sem as sobras ao lado: para itens irmãos, que contariam a mesma sobra várias vezes.
    pub fn only(mut self, path: PathBuf) -> Self {
        self.what = vec![path];
        self.sync();
        self
    }
    /// O que `measure::idle` achou parado; a idade é conferida de novo ao apagar.
    pub fn idle(mut self, found: Vec<(PathBuf, Measure)>, min: Duration) -> Self {
        (self.what, self.parts) = found.into_iter().unzip();
        self.min_age = Some(min);
        self.sync();
        self
    }
    pub fn note(mut self, pt: &'static str, en: &'static str) -> Self {
        self.item.note = Some(Text::new(pt, en));
        self
    }
    pub fn close(mut self, programs: &[(&str, &str)]) -> Self {
        let owned = |&(exe, name): &(&str, &str)| (exe.to_owned(), name.to_owned());
        self.closed = programs.iter().map(owned).collect();
        self
    }
    pub fn by_hand(mut self) -> Self {
        self.item.by_hand = true;
        self
    }
    pub fn meter(mut self, m: Meter) -> Self {
        self.meter = m;
        self
    }

    /// Tira caminhos do item, com as medidas deles.
    pub fn keep(&mut self, mut ok: impl FnMut(&Path) -> bool) {
        let mask: Vec<bool> = self.what.iter().map(|p| ok(p)).collect();
        let mut at = mask.iter();
        self.what.retain(|_| at.next() == Some(&true));
        let mut at = mask.iter();
        self.parts.retain(|_| at.next() == Some(&true));
        self.sync();
    }
    /// `what` mudou: a ação de apagar acompanha.
    pub fn sync(&mut self) {
        if let Action::Delete { paths } = &mut self.item.action {
            paths.clone_from(&self.what);
        }
    }
    /// Programas abertos, marcação inicial e o disco que ganha o espaço.
    pub fn settle(&mut self, env: &Env) {
        // O caminho real: `C:\dev` pode ser um atalho para outro disco.
        let place = self.watch.first().or(self.what.first());
        let place = place.unwrap_or(&env.home);
        self.item.disk = match self.item.action {
            Action::RecycleBin { drive } => Some(drive),
            _ if self.item.group == Group::Containers => None,
            _ => place.canonicalize().ok().and_then(|p| letter(&p)),
        };
        self.item.close_first = env.open_now(&self.closed);
        let locked = self.locks.iter().filter(|(file, _)| is_locked(file));
        self.item
            .close_first
            .extend(locked.map(|(_, name)| name.clone()));
        self.item.close_first.dedup();
        self.item.preselect = self.item.risk == Risk::Safe
            && self.item.blocked.is_none()
            && self.item.close_first.is_empty()
            && !matches!(self.item.action, Action::Guide(_));
    }

    /// Quem está usando este caminho do item.
    pub fn users(&self, path: &Path, open: &[Program]) -> Vec<String> {
        let place = self.workplace.as_deref().unwrap_or(path);
        let mut by = running_in(open, place);
        // Um serviço roda em outra conta e não conta onde está; a pasta sabe quem a tem aberta.
        if by.is_empty() && self.workplace.is_some() {
            let near = path.parent().unwrap_or(place);
            by = who_holds(&[place.into(), near.into()]);
        }
        by
    }
    /// Quem está usando o que o comando pode mexer, não só o que ele promete.
    pub fn command_users(&self, open: &[Program]) -> Vec<String> {
        let mut by: Vec<_> = self
            .what
            .iter()
            .chain(&self.watch)
            .flat_map(|p| self.users(p, open))
            .collect();
        by.sort();
        by.dedup();
        by
    }
    /// Muda quando muda o que um comando sem pasta apagaria.
    pub fn stamp(&self) -> (u64, i64) {
        let mut h = DefaultHasher::new();
        self.gone.hash(&mut h);
        (h.finish(), self.gone.len() as i64)
    }
    /// Tira do plano o que está rodando agora. Um comando limpa tudo ou nada.
    pub fn spare_running(&mut self, open: &[Program]) {
        if matches!(self.item.action, Action::Command { .. }) {
            self.busy = self.command_users(open);
            if !self.busy.is_empty() {
                self.item.blocked = Some(in_use(&self.busy));
            }
            return;
        }
        let users: Vec<_> = self.what.iter().map(|p| self.users(p, open)).collect();
        self.busy = users.concat();
        self.busy.sort();
        self.busy.dedup();
        if self.busy.is_empty() {
            return;
        }
        if matches!(self.item.action, Action::Delete { .. }) {
            let mut users = users.iter();
            self.keep(|_| users.next().is_some_and(Vec::is_empty));
            self.resize();
            if !self.what.is_empty() {
                return;
            }
        }
        self.item.blocked = Some(in_use(&self.busy));
    }

    pub fn measure(&mut self, seen: &Measured, cancel: &AtomicBool) {
        if self.parts.is_empty() {
            let links = matches!(self.meter, Meter::Links | Meter::Unlinked);
            // Uma pasta que não abre entra como zero: melhor prometer menos.
            let nothing = Measure {
                unread: 1,
                ..Default::default()
            };
            let one = |p: &PathBuf| sized(p, links, seen, cancel).unwrap_or(nothing);
            self.parts = self.what.iter().map(one).collect();
        }
        self.resize();
    }
    pub fn resize(&mut self) {
        let sum = |f: fn(&Measure) -> u64| self.parts.iter().map(f).sum::<u64>();
        let physical = sum(|m| m.physical);
        let alone = self
            .parts
            .iter()
            .map(|m| m.reclaimable)
            .sum::<Option<u64>>();
        self.item.size = match (self.meter, alone) {
            (Meter::Fixed(size), _) => size,
            (Meter::All, _) => Size::Exact(physical),
            (Meter::Unlinked, Some(n)) => Size::Exact(n),
            (Meter::Links, Some(n)) if n >= physical / 10 * 9 => Size::Exact(n),
            (Meter::Links | Meter::Unlinked, _) => Size::UpTo(physical),
        };
        self.item.unread = self.parts.iter().any(|m| m.unread > 0);
        if !matches!(self.meter, Meter::Fixed(_)) {
            self.item.logical = sum(|m| m.logical);
        }
        let whole = self.meter != Meter::Unlinked;
        let place = |(p, m): (&PathBuf, &Measure)| Place {
            path: p.clone(),
            bytes: m.reclaimable.filter(|_| !whole).unwrap_or(m.physical),
            whole,
        };
        self.item.places = self.what.iter().zip(&self.parts).map(place).collect();
    }
    /// O que volta ao disco logo depois deste passo, sem contar o que depende de outro.
    pub fn sure(&self) -> u64 {
        match self.meter {
            // Este passo nem vai rodar.
            _ if self.item.blocked.is_some() || !self.item.close_first.is_empty() => 0,
            // Fica dentro do disco virtual do Docker.
            _ if self.item.group == Group::Containers => 0,
            Meter::Links => self.parts.iter().filter_map(|m| m.reclaimable).sum(),
            _ => self.item.size.bytes(),
        }
    }
}

/// `C` de `C:\...` ou de `\\?\C:\...`; pasta de rede não tem.
pub(crate) fn letter(p: &Path) -> Option<char> {
    match p.components().next()? {
        Component::Prefix(x) => match x.kind() {
            Prefix::Disk(c) | Prefix::VerbatimDisk(c) => Some(c.to_ascii_uppercase() as char),
            _ => None,
        },
        _ => None,
    }
}

/// Outro programa está com este arquivo aberto para gravar.
fn is_locked(file: &Path) -> bool {
    const SHARING_VIOLATION: i32 = 32;
    const SHARE_READ_DELETE: u32 = 1 | 4;
    let mut read = std::fs::OpenOptions::new();
    let opened = read.read(true).share_mode(SHARE_READ_DELETE).open(file);
    opened.is_err_and(|e| e.raw_os_error() == Some(SHARING_VIOLATION))
}

pub(crate) fn in_use(by: &[String]) -> Text {
    let by = by.join(", ");
    Text {
        pt: format!("Em uso agora por {by}. Feche e tente de novo.").into(),
        en: format!("In use now by {by}. Close it and try again.").into(),
    }
}
