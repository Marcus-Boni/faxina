//! Contrato entre o motor e a tela.
use std::borrow::Cow;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

pub type Cancel = Arc<AtomicBool>;

/// Texto nos dois idiomas do app.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Text {
    pub pt: Cow<'static, str>,
    pub en: Cow<'static, str>,
}
impl Text {
    pub const fn new(pt: &'static str, en: &'static str) -> Self {
        Self {
            pt: Cow::Borrowed(pt),
            en: Cow::Borrowed(en),
        }
    }
    /// Nome próprio, igual nos dois idiomas.
    pub fn same(s: impl Into<String>) -> Self {
        let s: String = s.into();
        Self {
            pt: s.clone().into(),
            en: s.into(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Group {
    System,
    Packages,
    Projects,
    Editors,
    Browsers,
    Containers,
    Ai,
    Mobile,
    /// Programas em que nada muda há meses: só aviso.
    Unused,
}
impl Group {
    pub const ALL: [Group; 9] = [
        Group::System,
        Group::Packages,
        Group::Projects,
        Group::Editors,
        Group::Browsers,
        Group::Containers,
        Group::Ai,
        Group::Mobile,
        Group::Unused,
    ];
}

/// Quanto dói apagar. Só `Safe` pode vir marcado.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Risk {
    /// Cache que se refaz sozinho.
    Safe,
    /// Volta com trabalho: baixar, instalar ou compilar de novo.
    Rebuild,
    /// Perde algo que não volta (histórico, downloads offline).
    Loss,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Apagar por dentro do Faxina, com todas as travas.
    Delete { paths: Vec<PathBuf> },
    /// Rodar o comando oficial da ferramenta.
    Command { exe: PathBuf, args: Vec<String> },
    /// Cada disco tem a sua.
    RecycleBin { drive: char },
    /// O Faxina não mexe; só ensina o caminho.
    Guide(Text),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
    Measuring,
    /// O que deve voltar ao disco.
    Exact(u64),
    /// No máximo isso: a ferramenta decide, ou há arquivos compartilhados.
    UpTo(u64),
    Unknown,
}
impl Size {
    pub fn bytes(self) -> u64 {
        match self {
            Size::Exact(b) | Size::UpTo(b) => b,
            _ => 0,
        }
    }
}

/// Uma pasta ou um arquivo que o item limpa.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub path: PathBuf,
    /// No máximo isto volta.
    pub bytes: u64,
    /// Sai inteira. Falso: só uma parte, que a ferramenta escolhe.
    pub whole: bool,
}

#[derive(Clone, Debug)]
pub struct Item {
    /// Estável entre análises.
    pub id: String,
    pub name: Text,
    pub group: Group,
    pub risk: Risk,
    /// O que a pessoa perde, em uma frase.
    pub consequence: Text,
    /// Observação sobre o ganho ou a ordem ("volta só depois do pnpm store prune").
    pub note: Option<Text>,
    pub action: Action,
    /// De onde sai cada parte do tamanho. Só para mostrar: o que será apagado é `action`.
    pub places: Vec<Place>,
    pub size: Size,
    /// Tamanho lógico, como o Explorer mostra.
    pub logical: u64,
    /// Alguma pasta não abriu: o tamanho real pode ser maior.
    pub unread: bool,
    /// Programas abertos que precisam fechar antes, pelo nome que a pessoa conhece.
    pub close_first: Vec<String>,
    /// Impede marcar (ex.: Docker desligado), com o que fazer.
    pub blocked: Option<Text>,
    pub preselect: bool,
    /// Dias sem alteração, para projetos parados.
    pub idle_days: Option<u32>,
    /// O prazo que valeu para o projeto, quando não é o geral.
    pub idle_limit: Option<u32>,
    /// "Marcar tudo" pula: custa caro refazer, e a pessoa decide um a um.
    pub by_hand: bool,
    /// Disco do Windows que ganha o espaço. O que o Docker solta fica no disco virtual dele.
    pub disk: Option<char>,
}

#[derive(Clone, Debug)]
pub struct Config {
    /// Pastas onde procurar projetos.
    pub project_roots: Vec<PathBuf>,
    pub stale_days: u32,
    /// Prazo próprio, em dias, para os projetos de uma pasta.
    pub limits: Vec<(PathBuf, u32)>,
    /// Pastas que a pessoa mandou nunca tocar, nem o que está dentro nem o que está em volta.
    pub protected: Vec<PathBuf>,
    /// Pastas que só a pessoa sabe que são geradas.
    pub rules: Vec<Rule>,
}

/// "`folder` ao lado de `beside`, sem mudar há `days` dias." Vale nas pastas de projetos, e só para o que o git ignora.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Rule {
    /// O nome da pasta, não o caminho.
    pub folder: String,
    /// O arquivo que tem de estar ao lado dela: um nome ou `*.csproj`. É ele que diz de quem a pasta é.
    pub beside: String,
    /// Nunca encurta o prazo do projeto.
    pub days: u32,
}

impl Rule {
    /// Um nome só, do jeito que o Windows guarda: sem caminho, curinga nem ponto ou espaço sobrando no fim.
    fn plain(n: &str) -> bool {
        !n.trim_matches(['.', ' ']).is_empty()
            && n.trim() == n
            && !n.ends_with('.')
            && !n.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|'])
            && !n.contains(char::is_control)
    }
    /// Por que esta regra não vale. Uma regra lida dos ajustes passa por aqui também.
    pub fn trouble(&self) -> Option<Text> {
        self.folder_trouble().or(self.beside_trouble())
    }
    pub fn folder_trouble(&self) -> Option<Text> {
        let history = [".git", ".hg", ".svn", ".jj"];
        if !Self::plain(&self.folder) {
            Some(Text::new(
                "Escreva só o nome da pasta, como bin. Não vale caminho nem *.",
                "Write only the folder name, like bin. No paths or *.",
            ))
        } else if history.iter().any(|h| self.folder.eq_ignore_ascii_case(h)) {
            Some(Text::new(
                "Esta pasta guarda o histórico do projeto. O Faxina nunca a apaga.",
                "This folder keeps the project's history. Faxina never deletes it.",
            ))
        } else if crate::guard::is_leftover(&self.folder) {
            Some(Text::new(
                "Este nome é usado pelo próprio Faxina.",
                "Faxina itself uses this name.",
            ))
        } else {
            None
        }
    }
    pub fn beside_trouble(&self) -> Option<Text> {
        let name = self.beside.strip_prefix("*.").unwrap_or(&self.beside);
        (!Self::plain(name)).then(|| {
            Text::new(
                "Escreva o arquivo que fica ao lado da pasta, como package.json ou *.csproj.",
                "Write the file that sits next to the folder, like package.json or *.csproj.",
            )
        })
    }
    /// Procuram a mesma coisa, ainda que o prazo seja outro.
    pub fn same(&self, other: &Rule) -> bool {
        self.folder.to_lowercase() == other.folder.to_lowercase()
            && self.beside.to_lowercase() == other.beside.to_lowercase()
    }
    /// É este o arquivo que fica ao lado?
    pub(crate) fn beside(&self, file: &str) -> bool {
        let (want, file) = (self.beside.to_lowercase(), file.to_lowercase());
        match want.strip_prefix('*') {
            // `.csproj` sozinho não é um arquivo com nome.
            Some(end) => file.len() > end.len() && file.ends_with(end),
            None => file == want,
        }
    }
}

#[derive(Clone, Debug)]
pub enum AnalyzeEvent {
    /// Item novo ou atualizado (mesmo `id` substitui o anterior).
    Item(Box<Item>),
    Progress {
        done: u32,
        total: u32,
    },
}

#[derive(Clone, Debug)]
pub struct PlanLine {
    /// Caminho ou comando, exatamente como será apagado ou executado.
    pub what: String,
    pub bytes: Option<u64>,
}
#[derive(Clone, Debug)]
pub struct PlanStep {
    /// O que este passo devolve com certeza ao disco; zero se ele não vai rodar.
    pub gain: u64,
    pub item: Item,
    pub lines: Vec<PlanLine>,
    pub warning: Option<Text>,
    /// Fechar ou abrir um programa mudaria este passo: vale conferir de novo antes de limpar.
    pub waits: bool,
}
impl PlanStep {
    /// Do jeito que está agora, a limpeza vai fazer este passo.
    pub fn runs(&self) -> bool {
        self.item.blocked.is_none() && self.item.close_first.is_empty()
    }
}
/// O resultado da simulação. `clean` só aceita isto: nada é apagado sem ter sido mostrado.
#[derive(Clone, Debug)]
pub struct Plan {
    pub steps: Vec<PlanStep>,
    pub estimate: u64,
}

#[derive(Clone, Debug)]
pub enum CleanEvent {
    Started {
        index: usize,
    },
    /// Bytes liberados até agora no passo.
    Freed {
        index: usize,
        bytes: u64,
    },
    /// O comando terminou; falta medir quanto saiu, o que pode levar um minuto.
    Checking,
    Finished {
        index: usize,
        result: Box<StepResult>,
    },
}

#[derive(Clone, Debug)]
pub struct Skipped {
    pub path: PathBuf,
    pub reason: Text,
    /// Quem segura, com o processo pai: "bun.exe (claude-mem) ← claude.exe".
    pub held_by: Vec<String>,
}
#[derive(Clone, Debug, Default)]
pub struct StepResult {
    pub id: String,
    pub name: Text,
    pub freed: u64,
    pub removed: u64,
    /// Amostra do que ficou (no máximo 50); o total está em `skipped_total`.
    pub skipped: Vec<Skipped>,
    pub skipped_total: u64,
    pub error: Option<Text>,
    /// O que o Docker disse que soltou. Fica no disco virtual dele: não entra em `freed`.
    pub inside: Option<u64>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DiskChange {
    pub letter: char,
    /// Bytes livres.
    pub before: u64,
    pub after: u64,
}
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// Cada disco em que o plano mexe, medido antes e depois.
    pub disks: Vec<DiskChange>,
    pub steps: Vec<StepResult>,
    pub cancelled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Volume {
    pub letter: char,
    pub label: String,
    pub total: u64,
    pub free: u64,
    pub ntfs: bool,
}
