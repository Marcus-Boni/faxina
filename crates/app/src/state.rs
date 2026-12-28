//! Estado do app e tudo que roda fora da thread da tela.
mod pick;
mod removed;
use pick::Before;
pub use pick::{GOALS, Goal, Order, Preset};
pub use removed::{Removed, rule_name};

use crate::lang::Lang;
use crate::map::{self, Marks, Tile, Why};
use crate::memory::Memory;
use crate::record::{self, Record};
use crate::update::{self, Latest, Release};
use faxina_core::checkup::Checkup;
use faxina_core::disk::{
    tree::{self, Tree},
    walk::Stats,
};
use faxina_core::{
    Action, AnalyzeEvent, Cancel, CleanEvent, Config, DiskChange, Group, Item, Place, Plan, Report,
    Risk, Rule, Size, StepResult, Text, Volume,
};
use rune::prefs::Prefs;
use rune::tok::motion;
use rune::{AppHandle, ColorScheme, LiveRegion, SystemContrast, TextEdit, Tx, WindowPlacement};
use rune_kit::Kit;
use std::collections::{BTreeMap, BTreeSet};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Clean,
    Explore,
    History,
    Checkup,
    Settings,
}

pub enum Flow {
    Pick,
    Simulating,
    Review(Plan),
    Cleaning(Run),
    /// Conserva a capacidade dos discos no momento da limpeza, mesmo se forem removidos.
    Done(Report, Vec<Volume>),
}
pub struct RunStep {
    pub name: Text,
    pub bytes: u64,
    /// O que a simulação garantiu; `bytes` pode ser dividido com outras pastas.
    pub gain: u64,
    pub disk: Option<char>,
}
pub struct Run {
    pub steps: Vec<RunStep>,
    pub results: Vec<Option<StepResult>>,
    pub current: usize,
    /// Liberado pelos passos já encerrados e pelo atual.
    pub freed: u64,
    pub current_freed: u64,
    pub stopping: bool,
    /// O comando acabou e o passo está medindo o que saiu.
    pub checking: bool,
}
impl Run {
    /// (já liberado, ainda por liberar) em um disco.
    pub fn on(&self, letter: char) -> (u64, u64) {
        let (mut freed, mut left) = (0, 0);
        for (i, s) in self.steps.iter().enumerate() {
            if s.disk != Some(letter) {
                continue;
            }
            match &self.results[i] {
                Some(r) => freed += r.freed,
                None if i == self.current => {
                    freed += self.current_freed;
                    left += s.gain.saturating_sub(self.current_freed);
                }
                None => left += s.gain,
            }
        }
        (freed, left)
    }
}

/// Como Explorar mostra o disco.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Show {
    #[default]
    Folders,
    Map,
    Files,
}
impl Show {
    pub const ALL: [Show; 3] = [Show::Folders, Show::Map, Show::Files];
}

#[derive(Default)]
pub struct Explore {
    /// Vale mais que a posição na lista: um disco pode entrar ou sair com o app aberto.
    pub letter: char,
    pub tree: Option<Arc<Tree>>,
    pub at: u32,
    /// O que a Limpeza oferece em cada pasta. `None` = ainda não se sabe.
    pub marks: Option<Marks>,
    pub why: Why,
    /// Varrido antes da última limpeza: os tamanhos já não são estes.
    pub old: bool,
    pub scanning: Option<Cancel>,
    pub turbo: bool,
    pub seen: (u64, u64),
    /// O que o disco tinha em uso no fim da varredura.
    pub used: u64,
    /// Filtro de "Maiores arquivos".
    pub find: TextEdit,
    /// O filtro que veio de "Arquivos soltos nesta pasta": enquanto for este, as subpastas ficam de fora.
    pub loose: Option<String>,
    pub error: Option<Text>,
    /// A varredura que estava na tela, enquanto a nova não termina: ela volta se a pessoa parar ou se der erro.
    pub last: Option<Box<Explore>>,
}

/// O que o botão do Faxina na barra de tarefas mostra.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Signal {
    Busy,
    Idle,
    /// Acabou sozinho: chama quem foi para outra janela.
    Done,
}

pub struct State {
    pub kits: [Kit; 2],
    pub lang: Lang,
    pub scheme: ColorScheme,
    pub prefs: Prefs,
    pub memory: Memory,
    pub placement: Option<WindowPlacement>,
    pub handle: Option<AppHandle<State>>,
    /// Leva o sinal à barra de tarefas. Só existe com janela.
    pub taskbar: Option<Box<dyn Fn(Signal) + Send>>,
    /// O botão da barra de tarefas mostra que há trabalho em curso.
    signaled: bool,
    pub screen: Screen,
    pub check_updates: bool,
    pub latest: Latest,

    pub volumes: Vec<Volume>,
    /// No máximo uma leitura em curso e uma atualização pendente para a janela.
    pub reading_drives: bool,
    read_again: bool,
    pub items: Vec<Item>,
    pub checked: BTreeSet<String>,
    /// Itens que a pessoa já marcou ou desmarcou: a análise não mexe mais neles.
    touched: BTreeSet<String>,
    /// Itens que a pessoa desmarcou: a meta de espaço não os marca de volta.
    refused: BTreeSet<String>,
    /// A próxima análise refaz tudo, mas guarda o que a pessoa marcou e desmarcou.
    keep: bool,
    /// A pessoa já mexeu nesta lista: as linhas não trocam mais de lugar sozinhas.
    hands_on: bool,
    pub open: Option<String>,
    pub search: TextEdit,
    pub order: Order,
    pub hidden: BTreeSet<Group>,
    pub compact: bool,
    pub goal: Option<Goal>,
    /// A escolha que uma escolha pronta trocou.
    before: Option<Before>,
    asked_for: Option<Preset>,
    /// O painel "Exibir" está aberto.
    pub options: bool,
    pub analyzing: Option<Cancel>,
    pub progress: (u32, u32),
    /// Descarta avisos de uma análise ou varredura que já foi trocada por outra.
    generation: u64,
    pub flow: Flow,
    /// Quantas linhas de cada passo a simulação mostra, quando a pessoa pede mais.
    pub unfolded: BTreeMap<usize, usize>,
    /// Marcados que a simulação deixou de fora por ainda estarem sendo medidos.
    pub left_out: usize,
    pub confirm: bool,
    /// A busca de ações (Ctrl+K), quando aberta.
    pub palette: Option<crate::ui::Palette>,
    /// O guia para mudar um cache de disco, quando aberto.
    pub moving: Option<crate::ui::Guide>,
    /// Os guias já abertos nesta sessão.
    pub guided: Vec<crate::ui::Guide>,
    /// Os caches que uma variável do Windows já manda para outra pasta.
    pub placed: Vec<(&'static str, PathBuf)>,
    working: Cancel,
    pub close_when_done: bool,
    /// O que a última limpeza ia fazer, para saber o que faltou.
    pub asked: Vec<Item>,
    /// A lista estava inteira quando a limpeza começou.
    whole: bool,
    /// O que sobrou da lista depois da limpeza, para voltar a ela sem analisar tudo de novo.
    pub rest: Option<Vec<Item>>,
    /// A lista na tela é a que sobrou de outra limpeza: as duas contam como uma só em "Igual à última".
    staged: bool,
    /// A simulação aberta tenta de novo o que faltou da última limpeza; não é uma escolha nova.
    pub again: bool,
    /// A lista tem só o que está sendo tentado de novo.
    pub partial: bool,
    /// Um ajuste mudou ou uma análise falhou: a lista ficou velha.
    pub stale: bool,
    /// O que foi mandado para a simulação aberta. Conferir de novo manda o mesmo, e não o que ela devolveu.
    pub sent: Vec<Item>,
    /// A simulação aberta já foi refeita por "Conferir de novo".
    pub rechecked: bool,
    /// Com que ajustes a simulação foi feita. A limpeza usa os mesmos.
    previewed: Option<Config>,
    /// Zoom em vigor, que a tela precisa desfazer para saber o tamanho real da janela.
    pub zoom: std::cell::Cell<f32>,
    /// Uma falha do próprio Faxina interrompeu a análise ou a simulação.
    pub trouble: bool,
    /// Arquivo com o registro da última limpeza.
    pub record: record::Status,

    /// O último check-up desta sessão.
    pub checkup: Option<Checkup>,
    /// Um check-up está em curso.
    pub checking: bool,

    pub explore: Explore,
    /// Fora de `Explore`: outra varredura ou outro disco não mudam o jeito de ver.
    pub show: Show,
    /// Tamanho do mapa na tela, em pontos.
    pub map_area: std::cell::Cell<[f32; 2]>,
    /// Descarta marcas feitas para uma lista ou varredura que já foi trocada.
    paints: u64,
    /// O que já foi varrido nos outros discos.
    pub scans: BTreeMap<char, Explore>,
    /// Tema de contraste imposto por uma cena; no uso normal quem diz é o Windows.
    pub forced: Option<SystemContrast>,
    /// `None` = detectar sozinho.
    pub roots: Option<Vec<PathBuf>>,
    pub detected: Vec<PathBuf>,
    pub stale_days: u32,
    /// Pastas que o Faxina nunca toca.
    pub protected: Vec<PathBuf>,
    /// As protegidas que a última análise não encontrou.
    pub lost: Vec<PathBuf>,
    /// A lista de protegidas não pôde ser gravada.
    pub unsaved: bool,
    /// Prazo próprio, em dias, para os projetos de uma pasta.
    pub limits: Vec<(PathBuf, u32)>,
    /// Os prazos não puderam ser gravados.
    pub unsaved_limits: bool,
    /// Pastas que só a pessoa sabe que são geradas.
    pub rules: Vec<Rule>,
    /// As regras não puderam ser gravadas.
    pub unsaved_rules: bool,
    /// A regra que está sendo escrita em Ajustes.
    pub draft: Draft,
    /// O que dá para desfazer em cada lista de Ajustes.
    pub removed: BTreeMap<&'static str, Removed>,
    /// Pastas com prazo que estão fora das pastas de projetos: não fazem nada.
    pub stray: Vec<PathBuf>,
    /// Os ajustes gravados não puderam ser lidos, e com eles podem ter ido pastas protegidas e prazos longos.
    pub lost_settings: bool,
    /// O arquivo dos ajustes existe e não abriu, preso por outro programa ou sem permissão: pode estar bom.
    pub unread_settings: bool,
}

/// Tudo o que o Faxina grava nas preferências.
const KEYS: [&str; 13] = [
    "atualizacoes",
    "tema",
    "idioma",
    "dias",
    "ordem",
    "compacta",
    "janela",
    "pastas",
    "protegidas",
    "prazos",
    "regras",
    "ocultos",
    "conferido",
];

pub struct Draft {
    pub folder: TextEdit,
    pub beside: TextEdit,
    pub days: u32,
    /// Já tentou adicionar: só então a tela diz o que falta.
    pub tried: bool,
}

impl Default for Draft {
    fn default() -> Self {
        let (folder, beside) = Default::default();
        Self {
            folder,
            beside,
            days: 90,
            tried: false,
        }
    }
}

impl Draft {
    pub fn rule(&self) -> Rule {
        Rule {
            folder: self.folder.text.trim().into(),
            beside: self.beside.text.trim().into(),
            days: self.days,
        }
    }
}

impl State {
    pub fn new(prefs: Prefs, lang: Lang) -> Self {
        let memory = Memory::open(&prefs, record::today());
        Self::with(prefs, memory, lang)
    }
    pub fn with(prefs: Prefs, memory: Memory, lang: Lang) -> Self {
        let scheme = match prefs.get::<String>("tema").as_deref() {
            Some("claro") => ColorScheme::Light,
            Some("escuro") => ColorScheme::Dark,
            _ => ColorScheme::System,
        };
        let lang = match prefs.get::<String>("idioma").as_deref() {
            Some("pt") => Lang::Pt,
            Some("en") => Lang::En,
            _ => lang,
        };
        let stale_days = prefs.get::<u32>("dias").unwrap_or(30).clamp(1, 365);
        let folders = |key: &str| -> Option<Vec<PathBuf>> {
            let v = prefs.get::<Vec<String>>(key)?;
            Some(v.into_iter().map(PathBuf::from).collect())
        };
        let (roots, protected) = (folders("pastas"), folders("protegidas"));
        let limits = prefs.get::<Vec<(String, u32)>>("prazos");
        let rules = prefs.get::<Vec<(String, String, u32)>>("regras");
        // `Prefs` abre vazio, sem dizer nada, o arquivo estragado, que põe de lado, e o que não conseguiu abrir.
        let aside = prefs.path().map(|p| p.with_extension("json.bad"));
        // Vazio de verdade é um arquivo bom, de quem tirou o único ajuste que havia.
        let empty = |p: &std::path::Path| {
            let text = std::fs::read_to_string(p).unwrap_or_default();
            text.split_whitespace().collect::<String>() == "{}"
        };
        let unread_settings = !KEYS.iter().any(|key| prefs.contains(key))
            // Sem permissão na pasta, `exists` diria que o arquivo não existe.
            && prefs.path().is_some_and(|p| !matches!(p.try_exists(), Ok(false)) && !empty(p));
        let [a, b, c] = ["protegidas", "prazos", "regras"].map(|key| prefs.contains(key));
        let lost_settings = unread_settings
            || !prefs.contains("conferido") && aside.is_some_and(|p| p.exists())
            || a && protected.is_none()
            || b && limits.is_none()
            || c && rules.is_none();
        let rules = rules.unwrap_or_default().into_iter();
        let limits = limits.unwrap_or_default().into_iter();
        let away = prefs.get::<Vec<String>>("ocultos").unwrap_or_default();
        let hidden = Group::ALL.into_iter();
        let hidden = hidden
            .filter(|g| away.contains(&format!("{g:?}")))
            .collect();
        let order = Order::from_saved(prefs.get("ordem"));
        let compact = prefs.get("compacta").unwrap_or(false);
        let check_updates = prefs.get("atualizacoes").unwrap_or(!lost_settings);
        Self {
            check_updates,
            latest: Latest::default(),
            kits: [crate::theme::kit(false), crate::theme::kit(true)],
            lang,
            scheme,
            memory,
            prefs,
            placement: None,
            handle: None,
            taskbar: None,
            signaled: false,
            screen: Screen::Clean,
            volumes: vec![],
            reading_drives: false,
            read_again: false,
            items: vec![],
            checked: BTreeSet::new(),
            touched: BTreeSet::new(),
            refused: BTreeSet::new(),
            keep: false,
            hands_on: false,
            open: None,
            search: TextEdit::default(),
            order,
            hidden,
            compact,
            goal: None,
            before: None,
            asked_for: None,
            options: false,
            analyzing: None,
            progress: (0, 0),
            generation: 0,
            flow: Flow::Pick,
            unfolded: BTreeMap::new(),
            left_out: 0,
            confirm: false,
            palette: None,
            moving: None,
            guided: vec![],
            placed: vec![],
            working: Cancel::default(),
            close_when_done: false,
            asked: vec![],
            whole: false,
            rest: None,
            staged: false,
            again: false,
            partial: false,
            stale: false,
            sent: vec![],
            rechecked: false,
            previewed: None,
            zoom: std::cell::Cell::new(1.0),
            trouble: false,
            record: record::Status::Missing,
            checkup: None,
            checking: false,
            explore: Explore::default(),
            show: Show::default(),
            map_area: std::cell::Cell::new([596.0, 280.0]),
            paints: 0,
            scans: BTreeMap::new(),
            forced: None,
            roots,
            detected: vec![],
            stale_days,
            protected: protected.unwrap_or_default(),
            lost: vec![],
            unsaved: false,
            limits: limits.map(|(p, days)| (p.into(), days)).collect(),
            unsaved_limits: false,
            rules: rules
                .map(|(folder, beside, days)| Rule {
                    folder,
                    beside,
                    days,
                })
                .filter(|r| r.trouble().is_none())
                .collect(),
            unsaved_rules: false,
            draft: Draft::default(),
            removed: BTreeMap::new(),
            stray: vec![],
            lost_settings,
            unread_settings,
        }
    }

    /// Falso = não gravou: vale só até fechar.
    pub fn save<T: rune::prefs::ToPrefsValue>(&mut self, key: &str, v: &T) -> bool {
        // Uma lista feita sem ver a antiga a apagaria do arquivo, que pode já ter voltado a abrir.
        if self.unread_settings
            && ["pastas", "protegidas", "prazos", "regras", "ocultos"].contains(&key)
        {
            return false;
        }
        let saved = self.prefs.set(key, v);
        if let Err(e) = &saved {
            eprintln!("preferências: {e}");
        }
        saved.is_ok()
    }

    /// Pasta dos registros, ao lado das preferências.
    pub fn records(&self) -> Option<PathBuf> {
        Some(self.prefs.path()?.parent()?.join("registros"))
    }

    pub fn roots(&self) -> &[PathBuf] {
        self.roots.as_deref().unwrap_or(&self.detected)
    }
    pub fn config(&self) -> Config {
        // Sem saber os prazos que havia, vale o mais longo.
        let (stale_days, limits, rules) = if self.lost_settings {
            (365, vec![], vec![])
        } else {
            (self.stale_days, self.limits.clone(), self.rules.clone())
        };
        Config {
            project_roots: self.roots().to_vec(),
            stale_days,
            limits,
            protected: self.protected.clone(),
            rules,
        }
    }

    // ---- escolha ----

    /// Tudo o que será simulado e limpo passa por aqui.
    pub fn chosen(&self) -> impl Iterator<Item = &Item> {
        self.visible().filter(|i| self.checked.contains(&i.id))
    }
    pub fn chosen_bytes(&self) -> u64 {
        self.chosen().map(|i| i.size.bytes()).sum()
    }
    /// A parte da escolha que fica dentro do Docker, sem voltar para o Windows.
    pub fn docker_bytes(&self) -> u64 {
        let docker = self.chosen().filter(|i| i.group == Group::Containers);
        docker.map(|i| i.size.bytes()).sum()
    }
    /// Quanto do ganho cai no disco mostrado na barra.
    pub fn gain_on(&self, letter: char) -> u64 {
        self.chosen()
            .filter(|i| i.disk == Some(letter))
            .map(|i| i.size.bytes())
            .sum()
    }
    /// Marcados que ainda não têm tamanho.
    pub fn measuring(&self) -> usize {
        self.chosen().filter(|i| i.size == Size::Measuring).count()
    }
    pub fn selectable(i: &Item) -> bool {
        i.blocked.is_none() && !matches!(i.action, Action::Guide(_))
    }

    pub fn toggle(&mut self, id: &str) {
        if !self.items.iter().any(|i| i.id == id && Self::selectable(i)) {
            return;
        }
        let on = !self.checked.remove(id);
        if on {
            self.checked.insert(id.to_owned());
        }
        self.own(id, on);
    }
    /// O que "marcar tudo" alcança: quem perde dados, modelos de IA e dados de sites só entram marcados um a um.
    pub fn in_bulk(i: &Item) -> bool {
        Self::selectable(i) && i.risk != Risk::Loss && !i.by_hand
    }
    /// Só as linhas na tela: com uma busca ligada, o resto do grupo não muda.
    pub fn toggle_group(&mut self, g: Group) {
        let ids: Vec<String> = self
            .rows()
            .filter(|i| i.group == g && Self::in_bulk(i))
            .map(|i| i.id.clone())
            .collect();
        let all = ids.iter().all(|id| self.checked.contains(id));
        for id in ids {
            if all {
                self.checked.remove(&id);
            } else {
                self.checked.insert(id.clone());
            }
            self.own(&id, !all);
        }
    }

    pub fn check_for_update(&mut self) {
        let Some(h) = self.handle.clone() else { return };
        if !self.check_updates {
            return;
        }
        let started = work(
            "faxina-versao",
            h.clone(),
            move || {
                let body = update::latest();
                let latest = body.map_or(Latest::Failed, |body| {
                    update::compare(env!("CARGO_PKG_VERSION"), &body)
                });
                h.update(move |s, tx| s.checked_for_update(latest, tx));
            },
            |s, _| s.latest = Latest::Failed,
        );
        self.latest = if started {
            Latest::Asking
        } else {
            Latest::Failed
        };
    }

    pub fn checked_for_update(&mut self, latest: Latest, tx: &mut Tx) {
        self.latest = latest;
        if let Some(release) = self.newer() {
            tx.announce(release.label(self.lang), LiveRegion::Polite);
        }
    }
    /// A versão nova a oferecer. A verificação pode ter sido desligada no meio da consulta, e religada depois.
    pub fn newer(&self) -> Option<&Release> {
        match &self.latest {
            Latest::Newer(release) if self.check_updates => Some(release),
            _ => None,
        }
    }

    // ---- barra de tarefas ----

    /// Para chamar em todo começo e fim de análise, varredura, limpeza e check-up. `call: false` = a pessoa mandou parar.
    fn signal(&mut self, call: bool) {
        let busy = self.analyzing.is_some()
            || self.explore.scanning.is_some()
            || self.checking
            || matches!(self.flow, Flow::Cleaning(_));
        if std::mem::replace(&mut self.signaled, busy) == busy {
            return;
        }
        if let Some(show) = &self.taskbar {
            show(match busy {
                true => Signal::Busy,
                false if call => Signal::Done,
                false => Signal::Idle,
            });
        }
    }

    // ---- análise ----

    pub fn analyze(&mut self, tx: &mut Tx) {
        self.look(true, tx);
    }
    /// `everything: false` refaz só os projetos e mantém as outras linhas, com o que foi marcado nelas.
    fn look(&mut self, everything: bool, tx: &mut Tx) {
        let Some(h) = self.handle.clone() else { return };
        if !matches!(self.flow, Flow::Pick | Flow::Done(..)) {
            return;
        }
        if let Some(c) = &self.analyzing {
            c.store(true, Relaxed);
        }
        self.flow = Flow::Pick;
        self.forget(everything);
        self.trouble = false;
        self.stale = false;
        self.progress = (0, 0);
        self.placed = crate::ui::placed();
        self.generation += 1;
        self.refresh_drives();
        let (generation, cancel, mut cfg) = (self.generation, Cancel::default(), self.config());
        self.analyzing = Some(cancel.clone());
        self.memory.measuring(&cfg);
        tx.announce(
            self.lang.t("Analisando o disco", "Analyzing the disk"),
            LiveRegion::Polite,
        );
        let detect = self.roots.is_none();
        let started = work(
            "faxina-analise",
            h.clone(),
            move || {
                if detect {
                    cfg.project_roots = faxina_core::default_project_roots();
                    let found = cfg.project_roots.clone();
                    h.update(move |s, _| {
                        if s.generation == generation {
                            s.detected = found;
                        }
                    });
                }
                // Aqui e não na tela: uma pasta de rede que saiu do ar demora a responder.
                let (lost, stray) = no_effect(&cfg);
                h.update(move |s, _| {
                    if s.generation == generation {
                        (s.lost, s.stray) = (lost, stray);
                    }
                });
                let sender = Mutex::new(h.clone());
                let analyze = if everything {
                    faxina_core::analyze
                } else {
                    faxina_core::analyze_projects
                };
                analyze(&cfg, &cancel, &|e| {
                    sender.lock().unwrap().update(move |s, tx| {
                        if s.generation == generation {
                            s.on_analyze(e);
                            tx.motion(motion::SMOOTH);
                        }
                    });
                });
                let complete = everything && !cancel.load(Relaxed);
                h.update(move |s, tx| {
                    if s.generation == generation {
                        s.on_analyzed(true);
                        if complete {
                            s.measured();
                        }
                        tx.announce(
                            s.lang.t("Análise pronta", "Analysis done"),
                            LiveRegion::Polite,
                        );
                    }
                });
            },
            move |s, _| {
                if s.generation == generation {
                    s.on_analyzed(false);
                    s.trouble = true;
                }
            },
        );
        if !started {
            self.analyzing = None;
        }
        self.signal(false);
    }

    pub fn forget(&mut self, everything: bool) {
        self.explore.marks = None;
        self.paints += 1;
        self.open = None;
        self.goal = None;
        self.before = None;
        self.hands_on = false;
        if everything {
            self.again = false;
            self.staged = false;
            self.partial = true;
            self.items.clear();
            if std::mem::take(&mut self.keep) {
                self.checked.retain(|id| self.touched.contains(id));
            } else {
                self.checked.clear();
                self.touched.clear();
                self.refused.clear();
            }
            return;
        }
        self.items.retain(|i| i.group != Group::Projects);
        let left: std::collections::HashSet<&String> = self.items.iter().map(|i| &i.id).collect();
        // O projeto que ficou de fora da escolha continua de fora quando voltar à lista.
        self.touched
            .retain(|id| left.contains(id) || !self.checked.contains(id));
        self.checked.retain(|id| left.contains(id));
    }

    pub fn on_analyze(&mut self, e: AnalyzeEvent) {
        match e {
            AnalyzeEvent::Progress { done, total } => self.progress = (done, total),
            AnalyzeEvent::Item(it) => {
                if !Self::selectable(&it) {
                    self.checked.remove(&it.id);
                } else if it.preselect && !self.lost_settings && !self.touched.contains(&it.id) {
                    self.checked.insert(it.id.clone());
                }
                match self.items.iter_mut().find(|i| i.id == it.id) {
                    Some(old) => *old = *it,
                    None => self.items.push(*it),
                }
                // Só junta os grupos: trocar linhas de lugar a cada medida tiraria o item de baixo do cursor.
                self.items.sort_by_key(|i| i.group);
            }
        }
    }
    /// Terminou de medir: põe na ordem escolhida, se a pessoa ainda não começou a mexer na lista.
    pub fn on_analyzed(&mut self, whole: bool) {
        self.analyzing = None;
        if whole {
            self.partial = false;
        } else {
            self.stale = true; // faltam linhas, e a tela tem de tentar de novo
        }
        if !self.hands_on {
            self.arrange();
        }
        self.paint();
        self.signal(true);
    }

    /// Guarda os tamanhos de uma análise completa. Sem os ajustes, ela mediu com outros prazos e sem as pastas
    /// protegidas: guardar apagaria a comparação que está no arquivo.
    pub fn measured(&mut self) {
        self.memory.today = record::today();
        if !self.unread_settings {
            self.memory.measured(&self.volumes);
            self.memory.saw(&self.items);
        }
    }

    // ---- simular e limpar ----

    /// Basta um marcado com tamanho: o resto fica de fora e a simulação diz quantos. Sem ler os ajustes não há como
    /// saber o que era protegido, e o Faxina só mostra a lista.
    pub fn can_simulate(&self) -> bool {
        matches!(self.flow, Flow::Pick)
            && !self.unread_settings
            && self.chosen().count() > self.measuring()
    }
    pub fn simulate(&mut self) {
        if !self.can_simulate() {
            return;
        }
        let items: Vec<Item> = self
            .chosen()
            .filter(|i| i.size != Size::Measuring)
            .cloned()
            .collect();
        self.left_out = self.measuring();
        self.rechecked = false;
        self.again = false; // é uma escolha nova, mesmo depois de desistir de tentar o que faltou
        self.preview(items);
    }
    /// Há passo parado por causa de um programa, e a pessoa pode ter resolvido isso agora.
    pub fn can_recheck(&self) -> bool {
        !self.confirm && matches!(&self.flow, Flow::Review(p) if p.steps.iter().any(|x| x.waits))
    }
    pub fn recheck(&mut self) {
        if self.can_recheck() {
            self.rechecked = true;
            self.preview(self.sent.clone());
        }
    }
    /// A simulação terminou. A lista aprende com ela o que já foi fechado ou aberto.
    pub fn reviewed(&mut self, plan: Plan) {
        for p in &plan.steps {
            if let Some(i) = self.items.iter_mut().find(|i| i.id == p.item.id) {
                i.close_first.clone_from(&p.item.close_first);
            }
        }
        self.unfolded.clear();
        self.flow = Flow::Review(plan);
    }
    fn preview(&mut self, items: Vec<Item>) {
        self.sent.clone_from(&items);
        let Some(h) = self.handle.clone() else { return };
        self.trouble = false;
        let detect = self.roots.is_none();
        self.flow = Flow::Simulating;
        self.working = Cancel::default();
        let (mut cfg, cancel) = (self.config(), self.working.clone());
        let started = work(
            "faxina-simulacao",
            h.clone(),
            move || {
                if cfg.project_roots.is_empty() && detect {
                    cfg.project_roots = faxina_core::default_project_roots();
                }
                let plan = faxina_core::simulate(&cfg, &items, &cancel);
                h.update(move |s, tx| {
                    if matches!(s.flow, Flow::Simulating) && !cancel.load(Relaxed) {
                        s.reviewed(plan);
                        s.previewed = Some(cfg);
                        tx.focus("back", tx.focus_visible());
                        tx.announce(
                            s.lang.t(
                                "Simulação pronta. Nada foi apagado.",
                                "Simulation ready. Nothing was deleted.",
                            ),
                            LiveRegion::Polite,
                        );
                    }
                });
            },
            |s, _| {
                if matches!(s.flow, Flow::Simulating) {
                    s.flow = Flow::Pick;
                    s.trouble = true;
                }
            },
        );
        if !started {
            self.flow = Flow::Pick;
        }
    }

    /// Desfaz a simulação aberta. Falso = não havia.
    fn discard(&mut self) -> bool {
        if !matches!(self.flow, Flow::Simulating | Flow::Review(_)) {
            return false;
        }
        self.working.store(true, Relaxed);
        self.confirm = false;
        self.flow = Flow::Pick;
        true
    }
    pub fn back(&mut self, tx: &mut Tx) {
        if self.discard() {
            tx.focus("simulate", tx.focus_visible());
            self.catch_up(tx);
        }
    }

    /// De volta à lista: refaz o que falta nela ou o que um ajuste mudou.
    fn catch_up(&mut self, tx: &mut Tx) {
        if self.outdated() {
            self.look(self.partial, tx);
        }
    }
    pub fn outdated(&self) -> bool {
        self.stale || self.partial && self.analyzing.is_none()
    }

    /// A análise terminou inteira e com os ajustes de agora: o que não está na lista não foi achado.
    pub fn searched(&self) -> bool {
        self.analyzing.is_none() && !self.outdated() && !self.trouble && !self.unread_settings
    }
    /// O que uma regra da pessoa achou. `None` = a lista não está na tela inteira para contar.
    pub fn found_by(&self, r: &Rule) -> Option<Vec<&Item>> {
        let listed = matches!(self.flow, Flow::Pick | Flow::Simulating | Flow::Review(_));
        if !listed
            || !self.searched()
            || self.lost_settings
            || self.hidden.contains(&Group::Projects)
        {
            return None;
        }
        let family = format!("rule/{}/{}:", r.folder, r.beside);
        let all = self.items.iter();
        Some(all.filter(|i| i.id.starts_with(&family)).collect())
    }

    /// O que a última limpeza não fez por inteiro.
    pub fn unfinished(&self, r: &Report) -> Vec<&Item> {
        let left = self.asked.iter().filter(|i| !complete(r, &i.id));
        left.filter(|i| !self.hidden.contains(&i.group)).collect()
    }
    /// A lista sem o que saiu por inteiro. O que ficou pela metade tem só um teto: a simulação mede de novo.
    pub fn left(&self, r: &Report) -> Vec<Item> {
        let lower = |p: &std::path::Path| PathBuf::from(p.to_string_lossy().to_lowercase());
        let (gone, mut left): (Vec<_>, Vec<_>) = {
            let all = self.items.iter().cloned();
            all.partition(|i| complete(r, &i.id))
        };
        let gone = gone.iter().flat_map(|i| &i.places).filter(|p| p.whole);
        let gone: Vec<_> = gone.map(|p| lower(&p.path)).collect();
        // Uma pasta dentro de outra que saiu foi com ela, sem passo próprio no relatório.
        left.retain_mut(|i| {
            let had = i.places.len();
            i.places
                .retain(|p| !gone.iter().any(|up| lower(&p.path).starts_with(up)));
            if i.places.len() < had {
                i.size = Size::UpTo(i.places.iter().map(|p| p.bytes).sum());
            }
            had == 0 || !i.places.is_empty()
        });
        for i in &mut left {
            if let Some(x) = r.steps.iter().find(|x| x.id == i.id) {
                i.size = match i.size.bytes().saturating_sub(x.freed) {
                    0 => Size::Unknown,
                    b => Size::UpTo(b),
                };
                // Não se sabe de qual pasta saiu: Explorar não pode pintar de azul o que já foi.
                if x.freed > 0 {
                    i.places.clear();
                }
            }
        }
        left
    }
    /// Só com a lista que estava inteira e se nenhum ajuste mudou depois.
    pub fn can_return(&self) -> bool {
        matches!(self.flow, Flow::Done(..))
            && !self.outdated()
            && self.rest.iter().flatten().any(Self::selectable)
    }
    /// Do relatório para a lista que sobrou, com nada marcado.
    pub fn return_to_list(&mut self, tx: &mut Tx) {
        if !self.can_return() {
            return;
        }
        self.forget(true);
        self.bring_back();
        self.flow = Flow::Pick;
        self.arrange();
        self.paint();
        self.refresh_drives();
        tx.focus("search", tx.focus_visible());
        tx.announce(
            self.lang.t(
                "De volta à lista. Nada está marcado.",
                "Back to the list. Nothing is selected.",
            ),
            LiveRegion::Polite,
        );
    }
    /// Falso = não há lista para trazer de volta.
    fn bring_back(&mut self) -> bool {
        let Some(rest) = self.rest.take() else {
            return false;
        };
        self.items = rest;
        (self.partial, self.staged) = (false, true);
        true
    }
    /// "1 item falhou, 12 arquivos ficaram", ou nada se deu tudo certo.
    pub fn shortfall(&self, r: &Report) -> Option<String> {
        let l = self.lang;
        let failed = r.steps.iter().filter(|x| x.error.is_some()).count();
        let kept: u64 = r.steps.iter().map(|x| x.skipped_total).sum();
        let waiting = self.asked.len().saturating_sub(r.steps.len());
        let mut parts = vec![];
        if failed > 0 {
            let what = match failed {
                1 => l.t("falhou", "failed"),
                _ => l.t("falharam", "failed"),
            };
            parts.push(format!("{} {what}", l.items(failed)));
        }
        if waiting > 0 {
            let what = match waiting {
                1 => l.t("não chegou a rodar", "did not run"),
                _ => l.t("não chegaram a rodar", "did not run"),
            };
            parts.push(format!("{} {what}", l.items(waiting)));
        }
        if kept > 0 {
            let what = match kept {
                1 => l.t("arquivo ficou", "file was kept"),
                _ => l.t("arquivos ficaram", "files were kept"),
            };
            parts.push(format!("{} {what}", l.count(kept)));
        }
        (!parts.is_empty()).then(|| parts.join(", ") + ".")
    }
    /// Volta à simulação só com o que faltou. Nada é apagado sem passar de novo pela confirmação.
    pub fn retry(&mut self) {
        let Flow::Done(r, _) = &self.flow else { return };
        let items: Vec<Item> = self.unfinished(r).into_iter().cloned().collect();
        if items.is_empty() || self.handle.is_none() {
            return;
        }
        self.list_again(&items);
        self.left_out = 0;
        self.rechecked = false;
        self.preview(items);
    }
    /// A lista por trás da nova tentativa: a que sobrou da limpeza ou, sem ela, só o que faltou.
    pub fn list_again(&mut self, items: &[Item]) {
        self.checked = items.iter().map(|i| i.id.clone()).collect();
        self.again = true;
        if self.outdated() || !self.bring_back() {
            self.items = items.to_vec();
            self.partial = true;
        }
    }

    /// O plano, só para quem passou pela simulação e pela confirmação.
    pub fn approved(&mut self) -> Option<Plan> {
        if !std::mem::take(&mut self.confirm) {
            return None;
        }
        match std::mem::replace(&mut self.flow, Flow::Pick) {
            Flow::Review(plan) => {
                self.whole = self.analyzing.is_none() && !self.outdated();
                if !self.again {
                    let ids = plan.steps.iter().map(|p| p.item.id.clone());
                    let mut ids: Vec<String> = ids.collect();
                    if let Some((_, before)) = self.memory.last().filter(|_| self.staged) {
                        let mut before = before.clone();
                        before.retain(|id| !ids.contains(id));
                        ids.extend(before);
                    }
                    self.memory.today = record::today();
                    self.memory.confirmed(ids);
                }
                Some(plan)
            }
            other => {
                self.flow = other;
                None
            }
        }
    }

    pub fn clean(&mut self, tx: &mut Tx) {
        let Some(h) = self.handle.clone() else { return };
        let Some(plan) = self.approved() else { return };
        tx.focus("stop", tx.focus_visible());
        // A análise em andamento leria pastas que estão sendo apagadas.
        if let Some(c) = self.analyzing.take() {
            c.store(true, Relaxed);
        }
        self.generation += 1;
        self.read_again = false;
        self.working = Cancel::default();
        self.asked = plan.steps.iter().map(|p| p.item.clone()).collect();
        self.record = record::Status::Missing;
        let steps: Vec<_> = plan
            .steps
            .iter()
            .map(|p| RunStep {
                name: p.item.name.clone(),
                bytes: p.item.size.bytes(),
                gain: p.gain,
                disk: p.item.disk,
            })
            .collect();
        self.flow = Flow::Cleaning(Run {
            results: steps.iter().map(|_| None).collect(),
            steps,
            current: 0,
            freed: 0,
            current_freed: 0,
            stopping: false,
            checking: false,
        });
        let cfg = self.previewed.take().unwrap_or_else(|| self.config());
        let cancel = self.working.clone();
        let (dir, lang) = (self.records(), self.lang);
        let recovery = h.clone();
        let started = spawn_job(
            "faxina-limpeza",
            move || {
                let before = faxina_core::volumes();
                h.update(move |s, _| s.drives(before));
                // Com o disco cheio pode não dar para gravar, e é aí que a limpeza mais faz falta: segue sem registro.
                let record = dir.and_then(|d| Record::start(&d, lang, &plan).ok());
                if let Some(r) = &record {
                    // Se a limpeza falhar no meio, o plano já gravado continua acessível.
                    let path = r.path.clone();
                    h.update(move |s, _| s.record = record::Status::Partial(path));
                }
                let record = Mutex::new(record);
                let sender = Mutex::new((h.clone(), Instant::now()));
                let report = faxina_core::clean(&cfg, plan, &cancel, &|e| {
                    if let CleanEvent::Finished { result, .. } = &e
                        && let Some(r) = record.lock().unwrap().as_mut()
                    {
                        r.step(result);
                    }
                    let mut s = sender.lock().unwrap();
                    if matches!(e, CleanEvent::Freed { .. }) {
                        if s.1.elapsed() < Duration::from_millis(100) {
                            return;
                        } // milhares por segundo; a tela não precisa
                        s.1 = Instant::now();
                    }
                    s.0.update(move |s, tx| {
                        s.on_clean(e);
                        tx.motion(motion::SMOOTH);
                    });
                });
                let status = record
                    .into_inner()
                    .unwrap()
                    .map_or(record::Status::Missing, |r| r.end(&report));
                h.update(move |s, tx| {
                    s.record = status;
                    s.finish(report, tx);
                });
            },
            move || {
                let after = faxina_core::volumes();
                recovery.update(move |s, tx| {
                    let report = s.broken(&after);
                    s.drives(after);
                    s.finish(report, tx);
                });
            },
        );
        if !started {
            self.flow = Flow::Pick;
        }
        self.signal(false);
    }
    pub fn finish(&mut self, report: Report, tx: &mut Tx) {
        let title = if report.cancelled {
            self.lang.t("Limpeza interrompida.", "Cleanup stopped.")
        } else {
            self.lang.t("Limpeza concluída.", "Cleanup finished.")
        };
        self.memory.today = record::today();
        self.memory.cleaned(&self.asked, &report);
        let touched = report.steps.iter().any(|x| x.removed > 0 || x.freed > 0);
        self.paints += 1;
        for e in self.scans.values_mut().chain([&mut self.explore]) {
            e.marks = None;
            // Uma varredura em andamento viu parte do disco antes da limpeza.
            e.old |= touched && (e.tree.is_some() || e.scanning.is_some());
            if let Some(last) = &mut e.last {
                last.old |= touched;
            }
        }
        let rest = self.shortfall(&report).unwrap_or_default();
        let warning = self.record.warning(self.lang).unwrap_or_default();
        tx.announce(format!("{title} {rest} {warning}"), LiveRegion::Polite);
        // O motor já mediu os discos envolvidos. Não atrasar o relatório por outros discos.
        for d in &report.disks {
            if let Some(v) = self.volumes.iter_mut().find(|v| v.letter == d.letter) {
                v.free = d.after;
            }
        }
        self.rest = std::mem::take(&mut self.whole).then(|| self.left(&report));
        let stopped = report.cancelled;
        self.flow = Flow::Done(report, self.volumes.clone());
        self.signal(!stopped);
        tx.focus("again", tx.focus_visible());
        self.items.clear();
        self.checked.clear();
        self.keep = false;
        if self.close_when_done {
            tx.close_window();
        } else if self.screen == Screen::Explore {
            self.refresh_drives();
        }
    }
    /// O Faxina falhou no meio da limpeza: o relatório vale até onde se sabe.
    pub fn broken(&mut self, now: &[Volume]) -> Report {
        let Flow::Cleaning(r) = std::mem::replace(&mut self.flow, Flow::Pick) else {
            return Report::default();
        };
        let mut steps: Vec<StepResult> = r.results.into_iter().flatten().collect();
        if let Some(i) = self.asked.get(steps.len()) {
            steps.push(StepResult {
                id: i.id.clone(),
                name: i.name.clone(),
                freed: r.current_freed,
                error: Some(Text::new(
                    "O Faxina falhou neste item. Parte dele pode já ter sido apagada.",
                    "Faxina failed on this item. Part of it may already be deleted.",
                )),
                ..Default::default()
            });
        }
        let disks = now.iter().filter_map(|v| {
            let was = self.volumes.iter().find(|w| w.letter == v.letter)?;
            let touched = r.steps.iter().any(|s| s.disk == Some(v.letter));
            touched.then_some(DiskChange {
                letter: v.letter,
                before: was.free,
                after: v.free,
            })
        });
        Report {
            disks: disks.collect(),
            steps,
            cancelled: false,
        }
    }

    pub fn on_clean(&mut self, e: CleanEvent) {
        let Flow::Cleaning(r) = &mut self.flow else {
            return;
        };
        match e {
            CleanEvent::Started { index } => {
                r.current = index;
                r.current_freed = 0;
                r.checking = false;
            }
            CleanEvent::Freed { bytes, .. } => r.current_freed = bytes,
            CleanEvent::Checking => r.checking = true,
            CleanEvent::Finished { index, result } => {
                r.current_freed = 0;
                r.checking = false;
                r.freed += result.freed;
                if let Some(slot) = r.results.get_mut(index) {
                    *slot = Some(*result);
                }
            }
        }
    }

    pub fn stop(&mut self) {
        self.working.store(true, Relaxed);
        if let Flow::Cleaning(r) = &mut self.flow {
            r.stopping = true;
        }
    }
    /// Fechar no meio da limpeza: para no próximo arquivo e só então fecha. Falso = ainda não.
    pub fn can_close(&mut self) -> bool {
        if !matches!(self.flow, Flow::Cleaning(_)) {
            return true;
        }
        self.close_when_done = true;
        self.stop();
        false
    }
    pub fn stop_everything(&mut self) {
        self.working.store(true, Relaxed);
        for c in [&self.analyzing, &self.explore.scanning]
            .into_iter()
            .flatten()
        {
            c.store(true, Relaxed);
        }
    }

    // ---- check-up ----

    /// A limpeza abre e fecha programas e ocupa o disco: o teste não diria nada de confiável.
    pub fn can_check_up(&self) -> bool {
        !self.checking && !matches!(self.flow, Flow::Cleaning(_))
    }
    pub fn check_up(&mut self, tx: &mut Tx) {
        let Some(h) = self.handle.clone() else { return };
        if !self.can_check_up() {
            return;
        }
        self.checkup = None;
        tx.announce(
            self.lang.t("Fazendo o check-up", "Running the checkup"),
            LiveRegion::Polite,
        );
        self.checking = work(
            "faxina-checkup",
            h.clone(),
            move || {
                let found = Checkup::run();
                h.update(move |s, tx| s.checked_up(found, tx));
            },
            |s, tx| {
                s.checked_up(Checkup::default(), tx);
            },
        );
        self.signal(false);
    }
    pub fn checked_up(&mut self, found: Checkup, tx: &mut Tx) {
        let (title, what) = crate::ui::checkup::outcome(self.lang, &found);
        tx.announce(format!("{title}. {what}"), LiveRegion::Polite);
        self.checking = false;
        self.checkup = Some(found);
        self.signal(true);
    }

    // ---- explorar ----

    pub fn enter(&mut self, to: Screen) {
        self.screen = to;
        self.options = false;
        if to != Screen::Settings {
            self.removed.clear();
        }
        if to == Screen::Explore {
            self.refresh_drives();
        }
    }
    fn refresh_drives(&mut self) {
        self.read_drives(faxina_core::volumes);
    }
    fn read_drives(&mut self, read: impl FnOnce() -> Vec<Volume> + Send + 'static) {
        let Some(h) = self.handle.clone() else { return };
        // A limpeza tem medições próprias antes e depois de apagar.
        if matches!(self.flow, Flow::Cleaning(_)) {
            return;
        }
        if self.reading_drives {
            self.read_again = true;
            return;
        }
        let generation = self.generation;
        self.reading_drives = work(
            "faxina-discos",
            h.clone(),
            move || {
                let now = read();
                h.update(move |s, _| s.drives_read(generation, Some(now)));
            },
            move |s, _| s.drives_read(generation, None),
        );
    }
    fn drives_read(&mut self, generation: u64, now: Option<Vec<Volume>>) {
        self.reading_drives = false;
        if self.generation == generation
            && let Some(now) = now
        {
            self.drives(now);
        }
        if std::mem::take(&mut self.read_again) {
            self.refresh_drives();
        }
    }
    pub fn drives(&mut self, now: Vec<Volume>) {
        let here = |c: char| now.iter().any(|v| v.letter == c);
        self.scans.retain(|&c, _| here(c));
        if self.explore.scanning.is_none() && !here(self.explore.letter) {
            self.explore = Explore::default();
        }
        self.volumes = now;
    }
    /// O disco em Explorar; sem escolha, o do Windows.
    pub fn drive(&self) -> Option<&Volume> {
        let chosen = |v: &&Volume| v.letter == self.explore.letter;
        self.volumes
            .iter()
            .find(chosen)
            .or_else(|| self.volumes.first())
    }
    /// Troca de disco e guarda a varredura do que sai.
    pub fn pick_drive(&mut self, letter: char) {
        let now = self.drive().map(|v| v.letter);
        if self.explore.scanning.is_some() || now == Some(letter) {
            return;
        }
        let next = self.scans.remove(&letter).unwrap_or(Explore {
            letter,
            ..Explore::default()
        });
        let old = std::mem::replace(&mut self.explore, next);
        self.scans
            .extend(now.map(|c| (c, Explore { letter: c, ..old })));
        self.paint();
    }
    /// Refaz as marcas do que a Limpeza oferece. Sem a lista inteira, nenhuma marca: metade delas pareceria tudo.
    pub fn paint(&mut self) {
        self.paints += 1;
        self.explore.marks = None;
        self.explore.why = Why::default();
        let Some(t) = self.explore.tree.clone() else {
            return;
        };
        if self.explore.old || self.items.is_empty() || self.analyzing.is_some() || self.outdated()
        {
            return;
        }
        // Azul não convida a perder dados.
        let shown = self.visible();
        let shown = shown.filter(|i| Self::selectable(i) && i.risk != Risk::Loss);
        let places: Vec<(String, Vec<Place>)> =
            shown.map(|i| (i.id.clone(), i.places.clone())).collect();
        let Some(h) = self.handle.clone() else {
            let (marks, why) = map::marks(&t, &places);
            (self.explore.marks, self.explore.why) = (Some(marks), why);
            return;
        };
        let turn = self.paints;
        work(
            "faxina-mapa",
            h.clone(),
            move || {
                let (marks, why) = map::marks(&t, &places);
                h.update(move |s, _| {
                    if s.paints == turn {
                        (s.explore.marks, s.explore.why) = (Some(marks), why);
                    }
                });
            },
            |_, _| {},
        );
    }
    /// A Limpeza só com o que está na pasta aberta em Explorar. Não marca nada.
    pub fn list_folder(&mut self, tx: &mut Tx) {
        let Some(t) = &self.explore.tree else { return };
        let path = crate::ui::clean::shown(&t.path(self.explore.at));
        self.search = TextEdit::new(&path);
        self.enter(Screen::Clean);
        tx.focus_when_shown("search", tx.focus_visible());
    }
    /// Os detalhes de um item na Limpeza. Não marca nada.
    pub fn open_item(&mut self, id: &str, tx: &mut Tx) {
        self.search = TextEdit::default();
        self.open = Some(id.to_owned());
        self.enter(Screen::Clean);
        tx.focus_when_shown_in(format!("i-{id}"), "more", tx.focus_visible());
        tx.scroll_into_view(format!("i-{id}"));
    }
    /// Abre uma pasta. O foco vai para o começo ou, na volta, para a pasta de onde se saiu.
    pub fn open_folder(&mut self, id: u32, tx: &mut Tx) {
        let from = std::mem::replace(&mut self.explore.at, id);
        self.explore.error = None; // já foi lido
        let Some(t) = &self.explore.tree else { return };
        let mut up = Some(from);
        while let Some(c) = up
            && t.folders[c as usize].parent != Some(id)
        {
            up = t.folders[c as usize].parent;
        }
        match self.show {
            Show::Map => self.focus_map(up, tx),
            _ => self.focus_row(up, tx),
        }
    }
    fn focus_row(&self, child: Option<u32>, tx: &mut Tx) {
        let Some(t) = &self.explore.tree else { return };
        let id = self.explore.at;
        let (loose, bytes) = loose(t, id);
        let kids = &t.folders[id as usize].children;
        let row = child
            .and_then(|c| kids.iter().position(|&k| k == c))
            .map_or(0, |i| i + (bytes > 0 && i >= loose) as usize);
        let list = self.explore.list();
        if row > 0 {
            let y = row.saturating_sub(2) as f32 * ROW;
            tx.scroll_to_instant(list.clone(), 0.0, y);
        }
        tx.focus_when_shown_in(list, row.to_string(), tx.focus_visible());
    }
    fn focus_map(&self, child: Option<u32>, tx: &mut Tx) {
        let Some(t) = &self.explore.tree else { return };
        let m = map::layout(t, self.explore.at, self.map_area.get());
        let tile = |want: Tile| m.blocks.iter().map(|b| b.tile).find(|t| *t == want);
        let first = || m.blocks.iter().map(|b| b.tile).find(|t| *t != Tile::Loose);
        // A pasta de onde se saiu pode ser uma das que não couberam.
        let from = child.and_then(|c| tile(Tile::Folder(c)).or(tile(Tile::Rest)));
        match from.or_else(first) {
            Some(t) => tx.focus_when_shown_in("map", t.key(), tx.focus_visible()),
            None => tx.focus("tab-map", tx.focus_visible()),
        }
    }
    /// Quais são os arquivos soltos da pasta aberta, em "Maiores arquivos".
    pub fn list_loose(&mut self, tx: &mut Tx) {
        let Some(t) = &self.explore.tree else { return };
        let path = crate::ui::clean::shown(&t.path(self.explore.at));
        self.explore.find = TextEdit::new(&path);
        self.explore.loose = Some(path);
        self.show = Show::Files;
        tx.focus_when_shown("find", tx.focus_visible());
    }
    /// Do mapa para a lista, na primeira pasta que não coube nele.
    pub fn list_rest(&mut self, shown: usize, tx: &mut Tx) {
        let Some(t) = &self.explore.tree else { return };
        let first = t.folders[self.explore.at as usize].children.get(shown);
        self.show = Show::Folders;
        self.focus_row(first.copied(), tx);
    }
    /// Uma pasta acima. Falso = já está na raiz, ou não há pastas na tela.
    pub fn up(&mut self, tx: &mut Tx) -> bool {
        let e = &self.explore;
        if self.screen != Screen::Explore || self.show == Show::Files || e.scanning.is_some() {
            return false;
        }
        let parent = e
            .tree
            .as_ref()
            .and_then(|t| t.folders[e.at as usize].parent);
        if let Some(p) = parent {
            self.open_folder(p, tx);
        }
        parent.is_some()
    }

    pub fn scan(&mut self, turbo: bool, tx: &mut Tx) {
        let (Some(h), Some(v)) = (self.handle.clone(), self.drive()) else {
            return;
        };
        if self.explore.scanning.is_some() {
            return;
        }
        let letter = v.letter;
        let cancel = Cancel::default();
        self.start_scan(letter, turbo, cancel.clone());
        tx.focus("stop", tx.focus_visible());
        let stats = Arc::new(Stats::default());
        let (ticker, tick_stats, tick_cancel) = (h.clone(), stats.clone(), cancel.clone());
        let finished = Cancel::default();
        let tick_end = finished.clone();
        std::thread::spawn(move || {
            while !tick_end.load(Relaxed) && !tick_cancel.load(Relaxed) {
                std::thread::sleep(Duration::from_millis(120));
                let seen = (
                    tick_stats.files.load(Relaxed),
                    tick_stats.alloc.load(Relaxed),
                );
                ticker.update(move |s, _| {
                    if s.explore.scanning.is_some() {
                        s.explore.seen = seen;
                    }
                });
            }
        });
        let (broken, after) = (cancel.clone(), h.clone());
        let started = work(
            "faxina-varredura",
            after,
            move || {
                let root = PathBuf::from(format!("{letter}:\\"));
                let r = if turbo {
                    tree::turbo_tree(letter, 0, &cancel, &stats)
                } else {
                    tree::walk_tree(&root, &cancel, &stats).map(Some)
                };
                let (free, total) = faxina_core::space(&root);
                finished.store(true, Relaxed);
                let stopped = cancel.load(Relaxed);
                h.update(move |s, tx| {
                if stopped { return; } // quem parou já pode ter começado outra
                match r {
                    Ok(Some(t)) => { s.explore.tree = Some(Arc::new(t)); s.explore.used = total.saturating_sub(free); tx.announce(s.lang.t("Varredura pronta", "Scan finished"), LiveRegion::Polite); }
                    Ok(None) => s.explore.error = Some(Text::new("Você não deu a permissão de administrador. A varredura comum funciona sem ela.", "Administrator permission was not granted. The regular scan works without it.")),
                    Err(e) => s.explore.error = Some(Text { pt: format!("Não consegui ler o disco: {e}. Tente a varredura comum.").into(), en: format!("Could not read the disk: {e}. Try the regular scan.").into() }),
                }
                s.scanned(tx);
            });
            },
            move |s, tx| {
                if broken.swap(true, Relaxed) {
                    return;
                }
                s.explore.error = Some(Text::new(
                    "O Faxina falhou ao ler o disco. Tente de novo; se repetir, os detalhes estão na pasta de registros, em Ajustes.",
                    "Faxina failed while reading the disk. Try again; if it repeats, the details are in the records folder, under Settings.",
                ));
                s.scanned(tx);
            },
        );
        if !started {
            self.stop_scan(tx);
        }
    }
    pub fn start_scan(&mut self, letter: char, turbo: bool, cancel: Cancel) {
        let new = Explore {
            letter,
            scanning: Some(cancel),
            turbo,
            ..Explore::default()
        };
        let last = std::mem::replace(&mut self.explore, new);
        self.explore.last = last.tree.is_some().then(|| Box::new(last));
        self.signal(false);
    }
    /// Fim de uma varredura: com pastas, com erro ou parada. O disco pode ter saído no meio dela.
    pub fn scanned(&mut self, tx: &mut Tx) {
        self.explore.scanning = None;
        if let Some(last) = self.explore.last.take() {
            match &self.explore.tree {
                Some(t) => {
                    // O caminho dos arquivos soltos é do outro disco: neste, a lista viria vazia.
                    if !(last.only_loose() && last.letter != self.explore.letter) {
                        (self.explore.find, self.explore.loose) = (last.find, last.loose);
                    }
                    self.explore.at = last.tree.map_or(0, |was| same_folder(&was, last.at, t));
                }
                None => {
                    let error = self.explore.error.take();
                    self.explore = Explore { error, ..*last };
                }
            }
        }
        self.signal(true);
        self.paint();
        self.refresh_drives();
        self.focus_explore(tx);
    }
    /// O botão "Parar" sumiu, e o foco iria parar no menu.
    pub fn focus_explore(&self, tx: &mut Tx) {
        if self.screen != Screen::Explore {
            return;
        }
        match self.explore.tree {
            Some(_) if self.show == Show::Map => self.focus_map(None, tx),
            Some(_) if self.show == Show::Files => tx.focus("find", tx.focus_visible()),
            Some(_) => tx.focus_when_shown_in(self.explore.list(), "0", tx.focus_visible()),
            None => tx.focus("go-walk", tx.focus_visible()),
        }
    }
    pub fn stop_scan(&mut self, tx: &mut Tx) {
        if let Some(c) = self.explore.scanning.take() {
            c.store(true, Relaxed);
            self.signal(false);
            self.scanned(tx);
        }
    }

    // ---- ajustes ----

    pub fn set_scheme(&mut self, scheme: ColorScheme, tx: &mut Tx) {
        self.scheme = scheme;
        tx.set_color_scheme(scheme);
        tx.color_motion(motion::CALM);
        let v = match scheme {
            ColorScheme::Light => "claro",
            ColorScheme::Dark => "escuro",
            _ => "sistema",
        }
        .to_owned();
        self.save("tema", &v);
    }
    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
        system_labels(lang);
        if self.order == Order::Name {
            self.arrange();
        }
        self.save(
            "idioma",
            &if lang == Lang::Pt { "pt" } else { "en" }.to_owned(),
        );
    }
    pub fn set_days(&mut self, days: u32, tx: &mut Tx) {
        self.stale_days = days;
        self.save("dias", &days);
        self.refresh(tx);
    }
    pub fn set_limits(&mut self, limits: Vec<(PathBuf, u32)>, tx: &mut Tx) {
        // Uma limpeza em andamento segue com o prazo que foi confirmado.
        if matches!(self.flow, Flow::Cleaning(_)) {
            return;
        }
        let v: Vec<(String, u32)> = limits
            .iter()
            .map(|(p, days)| (p.display().to_string(), *days))
            .collect();
        self.removed.remove("limits");
        self.unsaved_limits = !self.save("prazos", &v);
        self.limits = limits;
        self.refresh(tx);
    }
    /// Quem já estava na lista mantém o prazo. Uma pasta nova começa com o mais longo: diminuir é decisão da pessoa.
    pub fn set_limit_folders(&mut self, folders: Vec<PathBuf>, tx: &mut Tx) {
        let known = |p: &PathBuf| self.limits.iter().find(|l| l.0 == *p).map(|l| l.1);
        let first = self.stale_days.max(90);
        let limits = folders
            .into_iter()
            .map(|p| (known(&p).unwrap_or(first), p))
            .map(|(days, p)| (p, days))
            .collect();
        self.set_limits(limits, tx);
    }
    pub fn set_rules(&mut self, rules: Vec<Rule>, tx: &mut Tx) {
        if matches!(self.flow, Flow::Cleaning(_)) {
            return;
        }
        let v: Vec<(String, String, u32)> = rules
            .iter()
            .map(|r| (r.folder.clone(), r.beside.clone(), r.days))
            .collect();
        self.removed.remove("rules");
        self.unsaved_rules = !self.save("regras", &v);
        self.rules = rules;
        self.refresh(tx);
    }
    /// A regra igual a esta que já está na lista.
    pub fn repeated(&self, rule: &Rule) -> bool {
        self.rules.iter().any(|r| r.same(rule))
    }
    pub fn add_rule(&mut self, tx: &mut Tx) {
        if matches!(self.flow, Flow::Cleaning(_)) {
            return;
        }
        let rule = self.draft.rule();
        self.draft.tried = true;
        if rule.folder_trouble().is_some() || self.repeated(&rule) {
            return tx.focus("rule-folder", true);
        }
        if rule.beside_trouble().is_some() {
            return tx.focus("rule-beside", true);
        }
        self.draft = Draft::default();
        let rules = self.rules.iter().cloned().chain([rule]).collect();
        self.set_rules(rules, tx);
        tx.focus("rule-folder", true);
    }
    /// A pessoa conferiu os ajustes: grava que conferiu, com as listas como estão, e refaz a análise.
    pub fn settings_checked(&mut self, tx: &mut Tx) {
        self.lost_settings = false;
        self.set_limits(self.limits.clone(), tx);
        self.set_protected(self.protected.clone(), tx);
        self.set_rules(self.rules.clone(), tx);
        self.save("conferido", &true);
    }
    /// Refaz a lista com o ajuste novo, sem derrubar uma limpeza ou relatório na tela. A simulação aberta cai: apagar
    /// pelo ajuste antigo levaria um projeto que a pessoa acabou de proteger.
    fn refresh(&mut self, tx: &mut Tx) {
        self.stale = true;
        self.discard();
        // Se a lista inteira vai ser refeita, o que a pessoa já escolheu continua escolhido. Depois de uma limpeza não
        // há escolha para guardar, nem com a nova tentativa aberta: a lista começa de novo.
        self.keep = self.partial && !self.again && !matches!(self.flow, Flow::Done(..));
        if matches!(self.flow, Flow::Pick) {
            self.catch_up(tx);
        }
    }
    pub fn set_roots(&mut self, roots: Vec<PathBuf>, tx: &mut Tx) {
        let v: Vec<String> = roots.iter().map(|p| p.display().to_string()).collect();
        self.removed.remove("roots");
        self.save("pastas", &v);
        self.roots = Some(roots);
        self.refresh(tx);
    }
    /// Volta a procurar sozinho as pastas de projetos.
    pub fn detect_roots(&mut self, tx: &mut Tx) {
        if !self.unread_settings
            && let Err(e) = self.prefs.remove("pastas")
        {
            eprintln!("preferências: {e}");
        }
        self.removed.remove("roots");
        self.roots = None;
        self.refresh(tx);
    }
}

impl Explore {
    /// O filtro mostra só o que está direto na pasta.
    pub fn only_loose(&self) -> bool {
        self.loose.as_ref() == Some(&self.find.text)
    }
    /// Nome da lista de pastas na tela. Cada pasta de cada disco guarda a própria rolagem.
    pub fn list(&self) -> String {
        format!("at-{}-{}", self.letter, self.at)
    }
}

/// Este item saiu por inteiro.
fn complete(r: &Report, id: &str) -> bool {
    let mut steps = r.steps.iter().filter(|x| x.id == id);
    steps.any(|x| x.error.is_none() && x.skipped_total == 0)
}

/// Altura de uma linha em Explorar.
pub const ROW: f32 = 44.0;

/// Os arquivos soltos de uma pasta entram na lista pelo tamanho, como as subpastas: (posição, bytes).
pub fn loose(t: &Tree, at: u32) -> (usize, u64) {
    let here = &t.folders[at as usize];
    let size = |&c: &u32| t.folders[c as usize].physical;
    let bytes = here
        .physical
        .saturating_sub(here.children.iter().map(size).sum());
    (here.children.partition_point(|c| size(c) >= bytes), bytes)
}

/// A mesma pasta em outra varredura do mesmo disco, ou a mais próxima acima dela que ainda existe.
fn same_folder(was: &Tree, at: u32, now: &Tree) -> u32 {
    let up = |&id: &u32| was.folders[id as usize].parent;
    let path: Vec<u32> = std::iter::successors(Some(at), up).collect();
    let mut here = 0;
    for id in path.into_iter().rev().skip(1) {
        let name = &was.folders[id as usize].name;
        let kids = &now.folders[here as usize].children;
        match kids
            .iter()
            .find(|&&k| now.folders[k as usize].name == *name)
        {
            Some(&k) => here = k,
            None => break,
        }
    }
    here
}

/// Pastas de Ajustes que não existem agora, e as que têm prazo mas estão fora das pastas de projetos.
pub fn no_effect(cfg: &Config) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let with_limit = || cfg.limits.iter().map(|l| &l.0);
    let lost = cfg.protected.iter().chain(with_limit());
    let lost = lost.filter(|p| !p.exists()).cloned().collect();
    let real = |p: &PathBuf| p.canonicalize().ok();
    let roots: Vec<PathBuf> = cfg.project_roots.iter().filter_map(real).collect();
    let apart = |p: PathBuf| !roots.iter().any(|r| r.starts_with(&p) || p.starts_with(r));
    let stray = with_limit().filter(|p| real(p).is_some_and(apart));
    (lost, stray.cloned().collect())
}

/// Roda fora da tela. Se o trabalho falhar no meio, `broke` devolve a tela a um estado que responde.
fn work(
    name: &str,
    h: AppHandle<State>,
    job: impl FnOnce() + Send + 'static,
    broke: impl FnOnce(&mut State, &mut Tx) + Send + 'static,
) -> bool {
    spawn_job(name, job, move || h.update(broke))
}

/// A recuperação também roda fora da janela, inclusive ao medir o que ficou após uma falha.
fn spawn_job(
    name: &str,
    job: impl FnOnce() + Send + 'static,
    on_panic: impl FnOnce() + Send + 'static,
) -> bool {
    let run = move || {
        if catch_unwind(AssertUnwindSafe(job)).is_err() {
            on_panic();
        }
    };
    std::thread::Builder::new()
        .name(name.into())
        .spawn(run)
        .is_ok()
}

/// Rótulos que o próprio Rune desenha (botões da janela, fechar diálogo).
pub fn system_labels(lang: Lang) {
    rune::set_labels(move |l| {
        if lang == Lang::En {
            return None;
        }
        Some(
            match l {
                rune::Label::Close => "Fechar",
                rune::Label::Minimize => "Minimizar",
                rune::Label::Maximize => "Maximizar",
                rune::Label::Restore => "Restaurar",
                rune::Label::Loading => "Carregando",
                rune::Label::Clear => "Limpar",
                rune::Label::Cancel => "Cancelar",
                rune::Label::Copy => "Copiar",
                _ => return None,
            }
            .into(),
        )
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui;
    use rune::{App, AppSpec, Env, Key, KeyEvent};
    use std::sync::mpsc::channel;

    /// A barra de tarefas não fica presa em ocupado, e só chama quem não mandou parar.
    #[test]
    fn the_taskbar_shows_work_and_calls_only_when_it_ends_by_itself() {
        use Signal::*;
        let app = App::new(AppSpec::without_init("Faxina", ui::SMALLEST, ui::view));
        let mut rt = app
            .init(|| State::new(Prefs::memory(), Lang::Pt))
            .headless_runtime(ui::SMALLEST, Env::new(true, 1.0));
        let (sent, got) = channel();
        rt.state.taskbar = Some(Box::new(move |x| sent.send(x).unwrap()));
        let mut check = |what: &str, act: fn(&mut State, &mut Tx), want: &[Signal]| {
            rt.update(act);
            assert_eq!(got.try_iter().collect::<Vec<_>>(), want, "{what}");
        };
        check(
            "varredura",
            |s, _| s.start_scan('C', false, Cancel::default()),
            &[Busy],
        );
        check("parada pela pessoa", |s, tx| s.stop_scan(tx), &[Idle]);
        check(
            "outra varredura",
            |s, _| s.start_scan('C', false, Cancel::default()),
            &[Busy],
        );
        check(
            "análise junto",
            |s, _| {
                s.analyzing = Some(Cancel::default());
                s.signal(false);
            },
            &[],
        );
        check("a varredura acaba antes", |s, tx| s.scanned(tx), &[]);
        check("e depois a análise", |s, _| s.on_analyzed(true), &[Done]);
        check(
            "limpeza",
            |s, _| {
                crate::scenes::cleaning(s);
                s.signal(false);
            },
            &[Busy],
        );
        check(
            "limpeza pronta",
            |s, tx| s.finish(Report::default(), tx),
            &[Done],
        );
        check(
            "limpeza interrompida",
            |s, tx| {
                crate::scenes::cleaning(s);
                s.signal(false);
                let report = Report {
                    cancelled: true,
                    ..Default::default()
                };
                s.finish(report, tx);
            },
            &[Busy, Idle],
        );
        check(
            "check-up",
            |s, tx| {
                s.checking = true;
                s.signal(false);
                s.checked_up(Checkup::default(), tx);
            },
            &[Busy, Done],
        );
    }

    #[test]
    fn a_slow_drive_does_not_block_navigation_or_override_a_newer_measurement() {
        let app = App::new(AppSpec {
            on_key: Some(ui::on_key),
            ..AppSpec::without_init("Faxina", ui::SMALLEST, ui::view)
        });
        let handle = app.handle();
        let mut rt = app
            .init(move || {
                let mut s = State::new(Prefs::memory(), Lang::Pt);
                s.handle = Some(handle);
                s.screen = Screen::Explore;
                s
            })
            .headless_runtime(ui::SMALLEST, Env::new(true, 1.0));
        let timeout = Duration::from_secs(5);
        let (started, wait) = channel();
        let (resume, blocked) = channel();
        rt.state.read_drives(move || {
            started.send(std::thread::current().id()).unwrap();
            blocked.recv_timeout(timeout).unwrap();
            vec![Volume {
                letter: 'D',
                label: "SSD".into(),
                total: 100,
                free: 42,
                ntfs: true,
            }]
        });
        assert_ne!(
            wait.recv_timeout(timeout).unwrap(),
            std::thread::current().id()
        );
        rt.frame(0.0);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("drive-status"))
        );
        rt.key(KeyEvent::from(Key::Command('5')));
        rt.frame(0.0);
        assert_eq!(rt.state.screen, Screen::Settings);
        assert!(rt.state.reading_drives);

        // Antes de o disco responder, a limpeza já fez a medição dela.
        rt.state.generation += 1;
        crate::scenes::done(&mut rt.state);
        let free = rt.state.volumes[0].free;
        resume.send(()).unwrap();
        let start = Instant::now();
        while rt.state.reading_drives {
            assert!(start.elapsed() < timeout);
            rt.frame(1.0 / 60.0);
            std::thread::yield_now();
        }
        assert_eq!(rt.state.volumes[0].letter, 'C');
        assert_eq!(rt.state.volumes[0].free, free);
    }
}
