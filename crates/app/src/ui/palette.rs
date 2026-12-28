//! Ctrl+K: todas as ações pelo teclado, menos apagar.
use super::settings::{DAYS, open_records, open_versions};
use crate::lang::Lang;
use crate::state::{Flow, GOALS, Order, Preset, Screen, Show, State};
use crate::theme;
use faxina_core::Group;
use rune::{ColorScheme, El, Key, KeyEvent, TextEdit, Tx, col, row, spacer, text};
use rune_kit::search::Fold;
use rune_kit::{Dialog, Kit, TextInput, glyphs};

pub struct Palette {
    pub find: TextEdit,
    /// O nome da ação marcada. A posição não serve: a lista muda sozinha quando uma análise ou uma limpeza termina, e o
    /// Enter faria outra coisa.
    pub at: String,
}

impl Palette {
    pub fn open(s: &State, find: &str) -> Self {
        let first = matching(s, find).into_iter().next();
        Self {
            find: TextEdit::new(find),
            at: first.map(|a| a.name).unwrap_or_default(),
        }
    }
}

type Run = Box<dyn Fn(&mut State, &mut Tx)>;
pub struct Action {
    pub name: String,
    /// O atalho que faz o mesmo sem abrir a busca.
    pub keys: &'static str,
    pub run: Run,
}

/// As telas na ordem do menu, com o número do atalho.
pub const SCREENS: [Screen; 5] = [
    Screen::Clean,
    Screen::Explore,
    Screen::History,
    Screen::Checkup,
    Screen::Settings,
];
pub const SCREEN_KEYS: [&str; 5] = ["Ctrl+1", "Ctrl+2", "Ctrl+3", "Ctrl+4", "Ctrl+5"];

pub fn screen(l: Lang, to: Screen) -> &'static str {
    match to {
        Screen::Clean => l.t("Limpeza", "Clean up"),
        Screen::Explore => l.t("Explorar", "Explore"),
        Screen::History => l.t("Histórico", "History"),
        Screen::Checkup => l.t("Check-up", "Checkup"),
        Screen::Settings => l.t("Ajustes", "Settings"),
    }
}

/// O que dá para fazer agora. "Apagar" e "Já conferi" ficam de fora: os dois pedem que a pessoa olhe a tela.
pub fn actions(s: &State) -> Vec<Action> {
    let l = s.lang;
    let mut all: Vec<Action> = vec![];
    let mut add = |name: String, keys, run: Run| all.push(Action { name, keys, run });
    let pick = matches!(s.flow, Flow::Pick);
    let cleaning = matches!(s.flow, Flow::Cleaning(_));

    if matches!(s.flow, Flow::Review(_) | Flow::Simulating) {
        let name = l.t("Voltar da simulação para a lista", "Back from the preview");
        let run = |s: &mut State, tx: &mut Tx| {
            s.enter(Screen::Clean);
            s.back(tx);
        };
        add(name.into(), "Esc", Box::new(run));
    }
    if s.can_recheck() {
        let name = l.t("Conferir a simulação de novo", "Check the preview again");
        let run = |s: &mut State, _: &mut Tx| {
            s.enter(Screen::Clean);
            s.recheck();
        };
        add(name.into(), "Ctrl+R", Box::new(run));
    }
    if pick || matches!(s.flow, Flow::Done(..)) {
        let run = |s: &mut State, tx: &mut Tx| {
            s.enter(Screen::Clean);
            s.analyze(tx);
        };
        let keys = if pick { "Ctrl+R" } else { "" };
        let name = l.t("Analisar de novo", "Analyze again");
        add(name.into(), keys, Box::new(run));
    }
    if matches!(&s.flow, Flow::Cleaning(r) if !r.stopping) {
        let run = |s: &mut State, _: &mut Tx| {
            s.enter(Screen::Clean);
            s.stop();
        };
        let name = l.t("Parar a limpeza", "Stop the cleanup");
        add(name.into(), "", Box::new(run));
    }
    if s.can_simulate() {
        let run = |s: &mut State, _: &mut Tx| {
            s.enter(Screen::Clean);
            s.simulate();
        };
        let name = l.t("Simular limpeza", "Preview cleanup");
        add(name.into(), "", Box::new(run));
    }
    if matches!(&s.flow, Flow::Done(r, _) if !s.unfinished(r).is_empty()) {
        let run = |s: &mut State, _: &mut Tx| {
            s.enter(Screen::Clean);
            s.retry();
        };
        let name = l.t("Tentar de novo o que faltou", "Retry what is left");
        add(name.into(), "", Box::new(run));
    }
    if s.can_return() {
        let run = |s: &mut State, tx: &mut Tx| {
            s.enter(Screen::Clean);
            s.return_to_list(tx);
        };
        let name = l.t("Voltar à lista da limpeza", "Back to the cleanup list");
        add(name.into(), "", Box::new(run));
    }
    if pick {
        let run = |s: &mut State, tx: &mut Tx| {
            s.enter(Screen::Clean);
            tx.focus("search", true);
        };
        let name = l.t("Buscar na lista", "Search the list");
        add(name.into(), "Ctrl+F", Box::new(run));
    }
    for (to, keys) in SCREENS.into_iter().zip(SCREEN_KEYS) {
        if to != s.screen {
            let name = format!("{} {}", l.t("Ir para", "Go to"), screen(l, to));
            add(name, keys, Box::new(move |s, _| s.enter(to)));
        }
    }
    for (p, name) in Preset::ALL.into_iter().zip([
        l.t("Marcar: rápida", "Select: quick"),
        l.t("Marcar: igual à última", "Select: same as last time"),
    ]) {
        if s.can_choose(p) && s.chosen_preset() != Some(p) {
            let run = move |s: &mut State, _: &mut Tx| {
                s.enter(Screen::Clean);
                s.choose(p);
            };
            add(name.into(), "", Box::new(run));
        }
    }
    if s.can_undo_choice() {
        let run = |s: &mut State, _: &mut Tx| {
            s.enter(Screen::Clean);
            s.undo_choice();
        };
        let name = l.t(
            "Desfazer a troca da seleção",
            "Undo the change of selection",
        );
        add(name.into(), "", Box::new(run));
    }
    if s.can_aim() {
        let letter = s.volumes.first().map_or('C', |v| v.letter);
        for g in GOALS {
            let name = match l {
                Lang::Pt => format!("Meta: liberar {} GB no {letter}:", g >> 30),
                Lang::En => format!("Goal: free up {} GB on {letter}:", g >> 30),
            };
            let run = move |s: &mut State, _: &mut Tx| {
                s.enter(Screen::Clean);
                s.aim(g);
            };
            add(name, "", Box::new(run));
        }
        if s.goal.is_some() {
            let name = l.t("Tirar a meta de espaço", "Remove the space goal");
            add(name.into(), "", Box::new(|s, _| s.drop_goal()));
        }
    }
    if pick {
        for (o, name) in Order::ALL.into_iter().zip([
            l.t("Ordenar por tamanho", "Sort by size"),
            l.t("Ordenar por nome", "Sort by name"),
            l.t("Ordenar por tempo parado", "Sort by idle time"),
        ]) {
            if o != s.order {
                add(name.into(), "", Box::new(move |s, _| s.set_order(o)));
            }
        }
        let name = if s.compact {
            l.t("Lista normal", "Regular list")
        } else {
            l.t("Lista compacta", "Compact list")
        };
        add(name.into(), "", Box::new(|s, _| s.set_compact(!s.compact)));
        for g in Group::ALL {
            let on = s.hidden.contains(&g);
            let verb = if on {
                l.t("Mostrar", "Show")
            } else {
                l.t("Ocultar", "Hide")
            };
            let name = format!("{verb}: {}", l.group(g));
            add(name, "", Box::new(move |s, _| s.show_group(g, on)));
        }
    }
    if pick {
        for m in super::movable(s) {
            let run = move |s: &mut State, _: &mut Tx| {
                s.enter(Screen::Clean);
                super::Guide::open(s, m);
            };
            add(m.name(l), "", Box::new(run));
        }
    }
    explore(s, &mut add);
    if s.can_check_up() {
        let run = |s: &mut State, tx: &mut Tx| {
            s.enter(Screen::Checkup);
            tx.focus("go-checkup", tx.focus_visible());
            s.check_up(tx);
        };
        let name = l.t("Fazer check-up da memória", "Run the memory checkup");
        add(name.into(), "", Box::new(run));
    }
    for (scheme, name) in [
        (
            ColorScheme::System,
            l.t("Tema igual ao do Windows", "Use the Windows theme"),
        ),
        (ColorScheme::Light, l.t("Tema claro", "Light theme")),
        (ColorScheme::Dark, l.t("Tema escuro", "Dark theme")),
    ] {
        if scheme != s.scheme {
            let run = move |s: &mut State, tx: &mut Tx| s.set_scheme(scheme, tx);
            add(name.into(), "", Box::new(run));
        }
    }
    // O nome do outro idioma, nele mesmo: quem procura talvez só leia aquele.
    let (other, name) = match l {
        Lang::Pt => (Lang::En, "English (idioma)"),
        Lang::En => (Lang::Pt, "Português (language)"),
    };
    add(name.into(), "", Box::new(move |s, _| s.set_lang(other)));
    if !cleaning {
        for d in DAYS.into_iter().filter(|&d| d != s.stale_days) {
            let name = match l {
                Lang::Pt => format!("Projeto parado depois de {d} dias"),
                Lang::En => format!("Project is idle after {d} days"),
            };
            add(name, "", Box::new(move |s, tx| s.set_days(d, tx)));
        }
        for (key, name) in [
            (
                "roots-add",
                l.t("Adicionar uma pasta de projetos", "Add a project folder"),
            ),
            (
                "limits-add",
                l.t("Dar outro prazo a uma pasta", "Give a folder its own limit"),
            ),
            (
                "protected-add",
                l.t("Proteger uma pasta", "Protect a folder"),
            ),
            (
                "rule-folder",
                l.t("Criar uma regra sua", "Create a rule of your own"),
            ),
        ] {
            let run = move |s: &mut State, tx: &mut Tx| {
                s.enter(Screen::Settings);
                tx.focus_when_shown_in("settings-list", key, true);
            };
            add(name.into(), "", Box::new(run));
        }
        if s.roots.is_some() {
            let name = l.t(
                "Detectar as pastas de projetos sozinho",
                "Detect project folders automatically",
            );
            add(name.into(), "", Box::new(|s, tx| s.detect_roots(tx)));
        }
    }
    let name = l.t("Abrir a pasta de registros", "Open the records folder");
    add(name.into(), "", Box::new(open_records));
    let name = l.t(
        "Atualizar o Faxina: ver versões no navegador",
        "Update Faxina: see versions in the browser",
    );
    add(name.into(), "", Box::new(open_versions));
    all
}

/// O que se faz na tela Explorar.
fn explore(s: &State, add: &mut dyn FnMut(String, &'static str, Run)) {
    let l = s.lang;
    let e = &s.explore;
    let now = s.drive();
    if e.scanning.is_some() {
        let run = |s: &mut State, tx: &mut Tx| {
            s.enter(Screen::Explore);
            s.stop_scan(tx);
        };
        let name = l.t("Parar a varredura", "Stop the scan");
        add(name.into(), "", Box::new(run));
    } else if let Some(v) = now {
        let scan = |turbo: bool| {
            move |s: &mut State, tx: &mut Tx| {
                s.enter(Screen::Explore);
                s.scan(turbo, tx);
            }
        };
        let name = l.t("Explorar: varrer o disco", "Explore: scan drive");
        add(format!("{name} {}:", v.letter), "", Box::new(scan(false)));
        if v.ntfs {
            let how = l.t("com permissão, mais rápido", "with permission, faster");
            let name = format!("{name} {}: ({how})", v.letter);
            add(name, "", Box::new(scan(true)));
        }
        for x in s.volumes.iter().filter(|x| x.letter != v.letter) {
            let to = x.letter;
            let name = format!(
                "{} {to}:",
                l.t("Explorar: ver o disco", "Explore: show drive")
            );
            let run = move |s: &mut State, _: &mut Tx| {
                s.enter(Screen::Explore);
                s.pick_drive(to);
            };
            add(name, "", Box::new(run));
        }
    }
    if e.tree.is_some() {
        for (show, name) in Show::ALL.into_iter().zip([
            l.t("Explorar: pastas", "Explore: folders"),
            l.t("Explorar: mapa", "Explore: map"),
            l.t("Explorar: maiores arquivos", "Explore: largest files"),
        ]) {
            if s.screen != Screen::Explore || s.show != show {
                let run = move |s: &mut State, _: &mut Tx| {
                    s.enter(Screen::Explore);
                    s.show = show;
                };
                add(name.into(), "", Box::new(run));
            }
        }
    }
}

/// As ações que têm todas as palavras digitadas, em qualquer ordem.
pub fn matching(s: &State, find: &str) -> Vec<Action> {
    let mut v = actions(s);
    v.retain(|a| {
        find.split_whitespace()
            .all(|word| Fold::default().contains(&a.name, word))
    });
    v
}

/// Por cima da confirmação ela não abre: ali só se confirma ou desiste.
pub fn toggle(s: &mut State) {
    s.options = false;
    s.palette = match s.palette {
        None if !s.confirm => Some(Palette::open(s, "")),
        _ => None,
    };
}

/// Faz a ação com este nome, se ela ainda puder ser feita: a lista muda enquanto a análise anda.
fn run(s: &mut State, name: &str, tx: &mut Tx) {
    s.palette = None;
    if let Some(a) = actions(s).into_iter().find(|a| a.name == name) {
        (a.run)(s, tx);
    }
}

fn on_key(s: &mut State, e: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(p) = &s.palette else { return false };
    let shown = matching(s, &p.find.text);
    let last = shown.len().max(1) - 1;
    let marked = shown.iter().position(|a| a.name == p.at);
    let at = marked.unwrap_or(0);
    let to = match e.key {
        // A ação marcada sumiu: a seta marca a primeira.
        Key::Down | Key::Up if marked.is_none() => 0,
        Key::Down if at == last => 0,
        Key::Down => at + 1,
        Key::Up if at == 0 => last,
        Key::Up => at - 1,
        Key::PageDown => (at + 8).min(last),
        Key::PageUp => at.saturating_sub(8),
        Key::Enter => {
            if marked.is_some() {
                run(s, &shown[at].name, tx);
            }
            return true;
        }
        _ => return false,
    };
    tx.scroll_into_view(format!("act-{to}"));
    if let (Some(p), Some(a)) = (&mut s.palette, shown.get(to)) {
        p.at = a.name.clone();
    }
    true
}

pub fn view(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let Some(p) = &s.palette else { return };
    let l = s.lang;
    let shown = matching(s, &p.find.text);
    let at = shown.iter().position(|a| a.name == p.at);
    let find = l.t("O que você quer fazer?", "What do you want to do?");
    let input = TextInput::new(&p.find)
        .placeholder(find)
        .label(find)
        .leading_icon(&glyphs::SEARCH)
        .width(None)
        .active_descendant(at.map(|i| format!("act-{i}")))
        .on_key_preview(on_key)
        // Outra busca é outra lista: a marca volta ao começo.
        .on_change(|s: &mut State, tx: &mut Tx| {
            tx.scroll_into_view("act-0");
            if let Some(p) = &s.palette {
                let first = matching(s, &p.find.text).into_iter().next();
                let first = first.map(|a| a.name).unwrap_or_default();
                s.palette.as_mut().unwrap().at = first;
            }
        })
        .on_edit_opt(|s: &mut State| s.palette.as_mut().map(|p| &mut p.find))
        .build(k)
        .key("palette-find")
        .autofocus();
    let line = |(i, a): (usize, Action)| {
        let name = a.name.clone();
        let mut line = row()
            .key(format!("act-{i}"))
            .role("option")
            .a11y_selected(at == Some(i))
            .label(a.name.clone())
            .h(36.0)
            .w_full()
            .px(12.0)
            .gap(12.0)
            .center_y()
            .radius(8.0)
            .fill(if at == Some(i) {
                k.c.layer_02
            } else {
                k.c.layer_02.alpha(0.0)
            })
            .border(
                1.0,
                k.c.text_base
                    .alpha((at == Some(i) && k.is_increased_contrast()) as u8 as f32),
            )
            .hover(k.c.hover)
            .on_press(move |s: &mut State, tx: &mut Tx| run(s, &name, tx))
            .child(
                text(a.name)
                    .font(theme::body())
                    .color(k.c.text_base)
                    .truncate(),
            )
            .child(spacer());
        if !a.keys.is_empty() {
            line = line.shortcut_hint(a.keys).child(keys(k, a.keys));
        }
        line
    };
    let empty = shown.is_empty().then(|| {
        text(l.t(
            "Nenhuma ação com esse nome agora. Para apagar, simule a limpeza e confirme na tela.",
            "No action with that name right now. To delete, preview the cleanup and confirm on screen.",
        ))
        .role("status")
        .font(theme::small())
        .color(k.c.text_muted)
        .wrap()
        .px(12.0)
        .py(8.0)
    });
    let list = k.scroll_bar(
        col()
            .key("palette-list")
            .role("listbox")
            .label(l.t("Ações", "Actions"))
            .grow(1.0)
            .min_h(0.0)
            .w_full()
            .scroll(rune::ScrollSpec::default())
            .child(
                col()
                    .w_full()
                    .px(8.0)
                    .pb(8.0)
                    .children(shown.into_iter().enumerate().map(line))
                    .children(empty),
            ),
    );
    Dialog::new("palette", l.t("Ações", "Actions"))
        .header(false)
        .body_padded(false)
        .body_scrollable(false)
        .width(560.0)
        // Altura fixa: a janela não pula enquanto a busca encurta a lista.
        .height(400.0)
        .open(true)
        .on_close(|s: &mut State| s.palette = None)
        .child(
            col()
                .w_full()
                .h_full()
                .child(col().w_full().padding(12.0).child(input))
                .child(list),
        )
        .build(k, layer);
}

/// Um atalho escrito como no teclado.
pub fn keys(k: &Kit, keys: &'static str) -> El {
    text(keys)
        .font(theme::small())
        .color(k.c.text_muted)
        .a11y_hidden()
}
