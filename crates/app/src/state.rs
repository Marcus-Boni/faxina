//! Estado do app e tudo que roda fora da thread da tela.
use crate::lang::Lang;
use faxina_core::disk::{
    tree::{self, Tree},
    walk::Stats,
};
use faxina_core::{
    Action, AnalyzeEvent, Cancel, CleanEvent, Config, Group, Item, Plan, Report, Risk, Size,
    StepResult, Text, Volume,
};
use rune::prefs::Prefs;
use rune::tok::motion;
use rune::{AppHandle, ColorScheme, LiveRegion, Tx, WindowPlacement};
use rune_kit::Kit;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Screen {
    Clean,
    Explore,
    Settings,
}

pub enum Flow {
    Pick,
    Simulating,
    Review(Plan),
    Cleaning(Run),
    Done(Report),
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

#[derive(Default)]
pub struct Explore {
    pub volume: usize,
    pub tree: Option<Arc<Tree>>,
    pub at: u32,
    pub files: bool,
    pub scanning: Option<Cancel>,
    pub turbo: bool,
    pub seen: (u64, u64),
    pub error: Option<Text>,
}

pub struct State {
    pub kits: [Kit; 2],
    pub lang: Lang,
    pub scheme: ColorScheme,
    pub prefs: Prefs,
    pub placement: Option<WindowPlacement>,
    pub handle: Option<AppHandle<State>>,
    pub screen: Screen,

    pub volumes: Vec<Volume>,
    pub items: Vec<Item>,
    pub checked: BTreeSet<String>,
    /// Itens que a pessoa já marcou ou desmarcou: a análise não mexe mais neles.
    touched: BTreeSet<String>,
    pub open: Option<String>,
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
    working: Cancel,
    pub close_when_done: bool,

    pub explore: Explore,
    /// `None` = detectar sozinho.
    pub roots: Option<Vec<PathBuf>>,
    pub detected: Vec<PathBuf>,
    pub stale_days: u32,
}

impl State {
    pub fn new(prefs: Prefs, lang: Lang) -> Self {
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
        let roots = prefs
            .get::<Vec<String>>("pastas")
            .map(|v| v.into_iter().map(PathBuf::from).collect());
        Self {
            kits: [crate::theme::kit(false), crate::theme::kit(true)],
            lang,
            scheme,
            prefs,
            placement: None,
            handle: None,
            screen: Screen::Clean,
            volumes: vec![],
            items: vec![],
            checked: BTreeSet::new(),
            touched: BTreeSet::new(),
            open: None,
            analyzing: None,
            progress: (0, 0),
            generation: 0,
            flow: Flow::Pick,
            unfolded: BTreeMap::new(),
            left_out: 0,
            confirm: false,
            working: Cancel::default(),
            close_when_done: false,
            explore: Explore::default(),
            roots,
            detected: vec![],
            stale_days,
        }
    }

    pub fn save<T: rune::prefs::ToPrefsValue>(&mut self, key: &str, v: &T) {
        if let Err(e) = self.prefs.set(key, v) {
            eprintln!("preferências: {e}");
        }
    }

    pub fn roots(&self) -> &[PathBuf] {
        self.roots.as_deref().unwrap_or(&self.detected)
    }
    fn config(&self) -> Config {
        Config {
            project_roots: self.roots().to_vec(),
            stale_days: self.stale_days,
        }
    }

    // ---- escolha ----

    pub fn chosen(&self) -> impl Iterator<Item = &Item> {
        self.items.iter().filter(|i| self.checked.contains(&i.id))
    }
    pub fn chosen_bytes(&self) -> u64 {
        self.chosen().map(|i| i.size.bytes()).sum()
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
        self.touched.insert(id.to_owned());
        if !self.checked.remove(id) {
            self.checked.insert(id.to_owned());
        }
    }
    /// O que "marcar tudo" alcança: quem perde dados, modelos de IA e dados de sites só entram marcados um a um.
    pub fn in_bulk(i: &Item) -> bool {
        Self::selectable(i) && i.risk != Risk::Loss && !i.by_hand
    }
    pub fn toggle_group(&mut self, g: Group) {
        let ids: Vec<String> = self
            .items
            .iter()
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
            self.touched.insert(id);
        }
    }

    // ---- análise ----

    pub fn analyze(&mut self, tx: &mut Tx) {
        self.look(true, tx);
    }
    /// `everything: false` refaz só os projetos e mantém as outras linhas, com o que foi marcado nelas.
    fn look(&mut self, everything: bool, tx: &mut Tx) {
        let Some(h) = self.handle.clone() else { return };
        if !matches!(self.flow, Flow::Pick | Flow::Done(_)) {
            return;
        }
        if let Some(c) = &self.analyzing {
            c.store(true, Relaxed);
        }
        self.flow = Flow::Pick;
        self.forget(everything);
        self.progress = (0, 0);
        self.volumes = faxina_core::volumes();
        self.generation += 1;
        let (generation, cancel, mut cfg) = (self.generation, Cancel::default(), self.config());
        self.analyzing = Some(cancel.clone());
        tx.announce(
            self.lang.t("Analisando o disco", "Analyzing the disk"),
            LiveRegion::Polite,
        );
        let detect = self.roots.is_none();
        let spawned = std::thread::Builder::new()
            .name("faxina-analise".into())
            .spawn(move || {
                if detect {
                    cfg.project_roots = faxina_core::default_project_roots();
                    let found = cfg.project_roots.clone();
                    h.update(move |s, _| s.detected = found);
                }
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
                h.update(move |s, tx| {
                    if s.generation == generation {
                        s.on_analyzed();
                        tx.announce(
                            s.lang.t("Análise pronta", "Analysis done"),
                            LiveRegion::Polite,
                        );
                    }
                });
            });
        if spawned.is_err() {
            self.analyzing = None;
        }
    }

    pub fn forget(&mut self, everything: bool) {
        self.open = None;
        if everything {
            self.items.clear();
            self.checked.clear();
            self.touched.clear();
            return;
        }
        self.items.retain(|i| i.group != Group::Projects);
        let left: std::collections::HashSet<&String> = self.items.iter().map(|i| &i.id).collect();
        self.checked.retain(|id| left.contains(id));
        self.touched.retain(|id| left.contains(id));
    }

    pub fn on_analyze(&mut self, e: AnalyzeEvent) {
        match e {
            AnalyzeEvent::Progress { done, total } => self.progress = (done, total),
            AnalyzeEvent::Item(it) => {
                if !Self::selectable(&it) {
                    self.checked.remove(&it.id);
                } else if it.preselect && !self.touched.contains(&it.id) {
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
    /// Terminou de medir: do maior para o menor dentro do grupo, se a pessoa ainda não começou a escolher.
    pub fn on_analyzed(&mut self) {
        self.analyzing = None;
        if self.touched.is_empty() {
            self.items.sort_by(|a, b| {
                a.group
                    .cmp(&b.group)
                    .then(b.size.bytes().cmp(&a.size.bytes()))
                    .then_with(|| a.id.cmp(&b.id))
            });
        }
    }

    // ---- simular e limpar ----

    /// Basta um marcado com tamanho: o resto fica de fora e a simulação diz quantos.
    pub fn can_simulate(&self) -> bool {
        matches!(self.flow, Flow::Pick) && self.chosen().count() > self.measuring()
    }
    pub fn simulate(&mut self) {
        let Some(h) = self.handle.clone() else { return };
        if !self.can_simulate() {
            return;
        }
        let items: Vec<Item> = self
            .chosen()
            .filter(|i| i.size != Size::Measuring)
            .cloned()
            .collect();
        self.left_out = self.measuring();
        self.flow = Flow::Simulating;
        self.working = Cancel::default();
        let (cfg, cancel) = (self.config(), self.working.clone());
        let spawned = std::thread::Builder::new()
            .name("faxina-simulacao".into())
            .spawn(move || {
                let plan = faxina_core::simulate(&cfg, &items, &cancel);
                h.update(move |s, tx| {
                    if matches!(s.flow, Flow::Simulating) && !cancel.load(Relaxed) {
                        s.flow = Flow::Review(plan);
                        s.unfolded.clear();
                        tx.announce(
                            s.lang.t(
                                "Simulação pronta. Nada foi apagado.",
                                "Simulation ready. Nothing was deleted.",
                            ),
                            LiveRegion::Polite,
                        );
                    }
                });
            });
        if spawned.is_err() {
            self.flow = Flow::Pick;
        }
    }

    pub fn back(&mut self) {
        if matches!(self.flow, Flow::Simulating | Flow::Review(_)) {
            self.working.store(true, Relaxed);
            self.confirm = false;
            self.flow = Flow::Pick;
        }
    }

    /// O plano, só para quem passou pela simulação e pela confirmação.
    pub fn approved(&mut self) -> Option<Plan> {
        if !std::mem::take(&mut self.confirm) {
            return None;
        }
        match std::mem::replace(&mut self.flow, Flow::Pick) {
            Flow::Review(plan) => Some(plan),
            other => {
                self.flow = other;
                None
            }
        }
    }

    pub fn clean(&mut self) {
        let Some(h) = self.handle.clone() else { return };
        let Some(plan) = self.approved() else { return };
        // A análise em andamento leria pastas que estão sendo apagadas.
        if let Some(c) = self.analyzing.take() {
            c.store(true, Relaxed);
        }
        self.generation += 1;
        self.volumes = faxina_core::volumes();
        self.working = Cancel::default();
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
        let (cfg, cancel) = (self.config(), self.working.clone());
        let back = h.clone();
        let spawned = std::thread::Builder::new()
            .name("faxina-limpeza".into())
            .spawn(move || {
                let sender = Mutex::new((h.clone(), Instant::now()));
                let report = faxina_core::clean(&cfg, plan, &cancel, &|e| {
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
                h.update(move |s, tx| {
                    s.volumes = faxina_core::volumes();
                    s.flow = Flow::Done(report);
                    s.items.clear();
                    s.checked.clear();
                    tx.announce(
                        s.lang.t("Limpeza concluída", "Cleanup finished"),
                        LiveRegion::Polite,
                    );
                    if s.close_when_done {
                        tx.close_window();
                    }
                });
            });
        if spawned.is_err() {
            back.update(|s, _| s.flow = Flow::Pick);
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

    // ---- explorar ----

    pub fn scan(&mut self, turbo: bool) {
        let (Some(h), Some(v)) = (self.handle.clone(), self.volumes.get(self.explore.volume))
        else {
            return;
        };
        if self.explore.scanning.is_some() {
            return;
        }
        let letter = v.letter;
        let cancel = Cancel::default();
        self.explore = Explore {
            volume: self.explore.volume,
            scanning: Some(cancel.clone()),
            turbo,
            ..Explore::default()
        };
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
        std::thread::spawn(move || {
            let r = if turbo {
                tree::turbo_tree(letter, 0, &cancel, &stats)
            } else {
                tree::walk_tree(&PathBuf::from(format!("{letter}:\\")), &cancel, &stats).map(Some)
            };
            finished.store(true, Relaxed);
            let stopped = cancel.load(Relaxed);
            h.update(move |s, tx| {
                if stopped { return; } // quem parou já pode ter começado outra
                s.explore.scanning = None;
                match r {
                    Ok(Some(t)) => { s.explore.tree = Some(Arc::new(t)); tx.announce(s.lang.t("Varredura pronta", "Scan finished"), LiveRegion::Polite); }
                    Ok(None) => s.explore.error = Some(Text::new("Você não deu a permissão de administrador. A varredura comum funciona sem ela.", "Administrator permission was not granted. The regular scan works without it.")),
                    Err(e) => s.explore.error = Some(Text { pt: format!("Não consegui ler o disco: {e}. Tente a varredura comum.").into(), en: format!("Could not read the disk: {e}. Try the regular scan.").into() }),
                }
            });
        });
    }
    pub fn stop_scan(&mut self) {
        if let Some(c) = self.explore.scanning.take() {
            c.store(true, Relaxed);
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
    /// Refaz a lista com o ajuste novo, sem derrubar uma simulação, limpeza ou relatório na tela.
    fn refresh(&mut self, tx: &mut Tx) {
        if matches!(self.flow, Flow::Pick) {
            // No meio de uma análise ainda falta medir o resto.
            self.look(self.analyzing.is_some(), tx);
        }
    }
    pub fn set_roots(&mut self, roots: Vec<PathBuf>, tx: &mut Tx) {
        let v: Vec<String> = roots.iter().map(|p| p.display().to_string()).collect();
        self.save("pastas", &v);
        self.roots = Some(roots);
        self.refresh(tx);
    }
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
