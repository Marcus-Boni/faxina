//! Casca do app e as peças que mais de uma tela usa.
pub mod checkup;
pub mod clean;
pub use clean::shown;
pub mod explore;
mod flow;
mod history;
mod palette;
pub use palette::Palette;
#[cfg(test)]
pub use palette::{actions, matching};
mod relocate;
pub use relocate::{Guide, movable, placed};
mod settings;

use crate::icons;
use crate::state::{Flow, Screen, State};
use crate::theme;
use faxina_core::{Risk, Volume};
use rune::tok::motion;
use rune::{
    ColorScheme, Cx, El, Icon, TextStyle, Transition, Tx, col, el, icon, row, spacer, text,
};
use rune_kit::{
    Badge, BadgeVariant, Kit, Link, LinkUnderline, LinkVariant, RollingText, TooltipAppearance,
    TooltipStyle, glyphs,
};
use std::collections::BTreeSet;

/// Menor janela em que as telas cabem.
pub const SMALLEST: (f32, f32) = (860.0, 480.0);

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let dark = match s.scheme {
        ColorScheme::Light => false,
        ColorScheme::Dark => true,
        _ => cx.system_dark(),
    };
    let forced = cx
        .system_contrast()
        .or(s.forced)
        .map(|c| theme::contrast(&c));
    let k = forced.as_ref().unwrap_or(&s.kits[dark as usize]);
    // Tamanho do texto pedido no Windows, até onde a janela ainda mostra a tela inteira.
    // `window_size` já vem dividido pelo zoom em vigor: sem desfazer isso, a tela pularia entre dois tamanhos.
    let (w, h) = cx.window_size();
    let whole = |side: f32| (side * s.zoom.get()).round();
    let room = (whole(w) / SMALLEST.0).min(whole(h) / SMALLEST.1);
    s.zoom.set(cx.system_text_scale().min(room).max(1.0));
    cx.zoom(s.zoom.get());
    cx.focus_ring(2.0, 2.0, k.c.bg_accent);
    cx.caption_color(k.c.text_base);
    cx.press_on_return();
    cx.help_look(TooltipStyle::from_kit(k, TooltipAppearance::Compact).help_look());
    let mut layer = vec![];
    let page = match s.screen {
        Screen::Clean => match &s.flow {
            Flow::Pick | Flow::Simulating => clean::view(s, k, &mut layer),
            Flow::Review(p) => flow::review(s, p, k, &mut layer),
            Flow::Cleaning(r) => flow::cleaning(s, r, k),
            Flow::Done(r, _) => flow::done(s, r, k),
        },
        Screen::Explore => {
            if let Some(area) = cx.layout_size("map") {
                s.map_area.set(area);
            }
            explore::view(s, k)
        }
        Screen::History => history::view(s, k),
        Screen::Checkup => checkup::view(s, k),
        Screen::Settings => settings::view(s, k),
    };
    relocate::view(s, k, &mut layer);
    palette::view(s, k, &mut layer);
    let ins = cx.chrome_insets();
    let base = row()
        .w_full()
        .h_full()
        .fill(k.c.page)
        .child(sidebar(s, k))
        .child(
            col()
                .key("main")
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .child(
                    row()
                        .key("titlebar")
                        .h(40.0)
                        .w_full()
                        .pr(ins.trailing)
                        .window_drag(),
                )
                .child(page),
        );
    rune_kit::root(base, layer)
}

fn sidebar(s: &State, k: &Kit) -> El {
    col()
        .key("nav")
        .role("navigation")
        .label(s.lang.t("Principal", "Main"))
        .w(208.0)
        .h_full()
        .fill(k.c.bg_deep)
        .border_sides([0.0, 1.0, 0.0, 0.0], k.c.border_muted)
        .child(
            row()
                .key("brand")
                .h(56.0)
                .w_full()
                .px(16.0)
                .gap(8.0)
                .center_y()
                .window_drag()
                .child(
                    row()
                        .size(24.0, 24.0)
                        .center()
                        .radius(6.0)
                        .fill(k.c.bg_icon_button_contrast)
                        .child(icon(&icons::BRAND, 24.0).color(k.c.submit_icon)),
                )
                .child(text("Faxina").font(theme::strong()).color(k.c.text_base)),
        )
        .child(
            col()
                .w_full()
                .px(10.0)
                .gap(2.0)
                .child(nav(s, k, 0, &icons::CHECKS))
                .child(nav(s, k, 1, &icons::PIE))
                .child(nav(s, k, 2, &glyphs::CLOCK))
                .child(nav(s, k, 3, &icons::PULSE)),
        )
        .child(spacer())
        .child(
            col()
                .w_full()
                .px(10.0)
                .pb(12.0)
                .gap(2.0)
                .children(s.newer().map(|release| {
                    Link::new(release.label(s.lang))
                        .variant(LinkVariant::Muted)
                        .underline(LinkUnderline::Always)
                        .font(theme::small())
                        .trailing_icon(&icons::REVEAL)
                        .href(&release.url)
                        .help(
                            s.lang
                                .t("Ver publicação no GitHub", "View release on GitHub"),
                        )
                        .wrap_anywhere()
                        .build(k)
                        .key("update")
                        .px(10.0)
                        .py(8.0)
                }))
                .child(find(s, k))
                .child(nav(s, k, 4, &icons::SLIDERS)),
        )
}

/// Mostra que existe o Ctrl+K a quem ainda não sabe.
fn find(s: &State, k: &Kit) -> El {
    let label = s.lang.t("Buscar ação", "Find action");
    row()
        .key("find-action")
        .h(36.0)
        .w_full()
        .px(10.0)
        .gap(10.0)
        .center_y()
        .radius(8.0)
        .role("button")
        .focusable(true)
        .label(label)
        .shortcut_hint("Ctrl+K")
        .hover(k.c.hover)
        .on_press(|s: &mut State| palette::toggle(s))
        .child(icon(&glyphs::SEARCH, 16.0).color(k.c.text_muted))
        .child(text(label).font(theme::strong()).color(k.c.text_muted))
        .child(spacer())
        .child(palette::keys(k, "Ctrl+K"))
}

fn nav(s: &State, k: &Kit, i: usize, ic: &'static Icon) -> El {
    let to = palette::SCREENS[i];
    let label = palette::screen(s.lang, to);
    let on = s.screen == to;
    let ink = if on { k.c.text_base } else { k.c.text_muted };
    row()
        .key(format!("nav-{to:?}"))
        .h(36.0)
        .w_full()
        .px(10.0)
        .gap(10.0)
        .center_y()
        .radius(8.0)
        // Um botão com "selecionado" fica sem ação no Windows, e o leitor de tela não consegue trocar de tela.
        .role("tab")
        .a11y_selected(on)
        .focusable(true)
        .label(label)
        .fill(if on {
            k.c.layer_02
        } else {
            k.c.layer_02.alpha(0.0)
        })
        .hover(k.c.hover)
        .border(
            1.0,
            k.c.text_base
                .alpha((on && k.is_increased_contrast()) as u8 as f32),
        )
        .on_press(move |s: &mut State| s.enter(to))
        .help(label)
        .help_keys(["Ctrl", ["1", "2", "3", "4", "5"][i]])
        .child(icon(ic, 16.0).color(ink))
        .child(text(label).font(theme::strong()).color(ink))
}

/// Área rolável com a margem padrão das telas.
pub fn scroller(k: &Kit, key: &'static str, child: El) -> El {
    k.scroll_bar(
        col()
            .key(key)
            .grow(1.0)
            .min_h(0.0)
            .w_full()
            .scroll(rune::ScrollSpec::default())
            .child(child.px(28.0)),
    )
}

/// Tela que entra: sobe 8 pontos e aparece; a que sai só some, mais rápido.
pub fn page(key: &'static str) -> El {
    col()
        .key(key)
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .transition(Transition::asymmetric(
            Transition::opacity().combined(Transition::offset(0.0, 8.0)),
            Transition::opacity(),
        ))
        .motion(motion::QUICK)
}

/// Rodapé fixo com as ações da tela.
pub fn footer(k: &Kit) -> El {
    row()
        .key("footer")
        .h(64.0)
        .w_full()
        .px(28.0)
        .gap(10.0)
        .center_y()
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_muted)
}

/// A barra do disco, em escala real. Azul é o espaço que volta.
struct Disk {
    /// Mostra a letra ao lado dos números.
    named: bool,
    /// Uma linha só, para os discos depois do primeiro.
    slim: bool,
    letter: char,
    total: u64,
    free: u64,
    gain: u64,
}

/// Uma barra para cada disco em que o plano mexe; `of` diz (livre, em azul): a liberar ou, no relatório, de volta.
pub fn disks(
    s: &State,
    k: &Kit,
    touched: impl Iterator<Item = char>,
    of: impl Fn(&Volume) -> (u64, u64),
) -> El {
    let touched: BTreeSet<char> = touched.collect();
    let volumes = match &s.flow {
        Flow::Done(_, snapshot) => snapshot,
        _ => &s.volumes,
    };
    let mut shown: Vec<&Volume> = volumes
        .iter()
        .filter(|v| touched.contains(&v.letter))
        .collect();
    // Um pendrive não está em `volumes`: melhor nenhuma barra do que a de outro disco.
    if touched.is_empty() {
        shown.extend(volumes.first());
    }
    let system = volumes.first().map(|v| v.letter);
    let named = shown.len() > 1 || shown.first().map(|v| v.letter) != system;
    col()
        .w_full()
        .gap(16.0)
        .children(shown.iter().enumerate().map(|(i, v)| {
            let (free, gain) = of(v);
            disk(
                s,
                k,
                &Disk {
                    named,
                    slim: i > 0,
                    letter: v.letter,
                    total: v.total,
                    free,
                    gain,
                },
            )
        }))
}

fn disk(s: &State, k: &Kit, d: &Disk) -> El {
    let l = s.lang;
    let gain = d.gain.min(d.total - d.free.min(d.total));
    let used = d.total.saturating_sub(d.free).saturating_sub(gain);
    // No relatório, o azul é o que voltou, e o resto do espaço livre é o que já havia.
    let done = matches!(s.flow, Flow::Done(..));
    let (gain_name, free_name) = match (done, gain > 0) {
        (true, true) => (l.t("De volta", "Back"), l.t("Livre antes", "Free before")),
        (true, false) => (l.t("De volta", "Back"), l.t("Livre", "Free")),
        _ => (l.t("A liberar", "To free"), l.t("Livre", "Free")),
    };
    let share = |b: u64| (b as f64 / d.total.max(1) as f64) as f32;
    let spoken = if done {
        format!(
            "{} {}: {} {}, {} {}, {} {}",
            l.t("Disco", "Drive"),
            d.letter,
            l.size(used),
            l.t("em uso", "in use"),
            l.size(gain),
            l.t("de volta", "back"),
            l.size(d.free),
            if gain > 0 {
                l.t("livres antes", "free before")
            } else {
                l.t("livres", "free")
            }
        )
    } else if l == crate::lang::Lang::Pt {
        format!(
            "Disco {}: {} em uso, {} a liberar, {} livres",
            d.letter,
            l.size(used),
            l.size(gain),
            l.size(d.free)
        )
    } else {
        format!(
            "Drive {}: {} in use, {} to free, {} free",
            d.letter,
            l.size(used),
            l.size(gain),
            l.size(d.free)
        )
    };
    let legend = |key: &'static str, c, name: &'static str, bytes: u64, strong: bool| {
        row()
            .key(key)
            .gap(8.0)
            .center_y()
            .child(el().size(8.0, 8.0).radius(2.0).fill(c).border(1.0, edge(k)))
            .child(text(name).font(theme::small()).color(k.c.text_muted))
            .child(
                RollingText::new(format!("{key}-{}", d.letter), l.size(bytes))
                    .value(bytes as f64)
                    .font(TextStyle {
                        weight: 600.0,
                        ..theme::num(theme::small())
                    })
                    .color(if strong {
                        k.c.text_accent
                    } else {
                        k.c.text_base
                    })
                    .build(k),
            )
    };
    let letter = text(format!("{}:", d.letter))
        .font(TextStyle {
            weight: 600.0,
            ..theme::small()
        })
        .color(k.c.text_base);
    let bar = row()
        .key("disk-bar")
        .role("img")
        .label(spoken)
        .h(if d.slim { 8.0 } else { 16.0 })
        .radius(if d.slim { 3.0 } else { 5.0 })
        .clip_rounded(if d.slim { 3.0 } else { 5.0 })
        .fill(theme::track(k))
        .border(1.0, edge(k))
        .child(
            el().key("used")
                .h_full()
                .w_frac(share(used))
                .fill(theme::used(k))
                .motion(motion::SMOOTH),
        )
        .child(
            el().key("gain")
                .h_full()
                .w_frac(share(gain))
                .fill(k.c.bg_accent)
                .motion(motion::SMOOTH),
        );
    if d.slim {
        return row()
            .key(format!("disk-{}", d.letter))
            .w_full()
            .gap(12.0)
            .center_y()
            .child(letter.w(16.0))
            .child(bar.grow(1.0).min_w(0.0))
            // O zero fica à vista: se a coluna surgisse ao marcar, a barra mudaria de escala.
            .child(row().w(124.0).justify_end().child(legend(
                "lg-gain",
                k.c.bg_accent,
                gain_name,
                gain,
                gain > 0,
            )))
            .child(
                row()
                    .w(if done { 144.0 } else { 108.0 })
                    .justify_end()
                    .child(legend("lg-free", theme::track(k), free_name, d.free, false)),
            );
    }
    // Só ao escolher: depois de simular, a conta seria a de um disco que vai mudar.
    let mut filling = s.memory.filling().into_iter();
    let filling = filling.find(|f| matches!(s.flow, Flow::Pick) && f.letter.starts_with(d.letter));
    col()
        .key(format!("disk-{}", d.letter))
        .w_full()
        .gap(12.0)
        .child(bar.w_full())
        .child(
            row()
                .w_full()
                .gap(24.0)
                .children(d.named.then_some(letter))
                .child(legend(
                    "lg-used",
                    theme::used(k),
                    l.t("Em uso", "In use"),
                    used,
                    false,
                ))
                .children(
                    (gain > 0).then(|| legend("lg-gain", k.c.bg_accent, gain_name, gain, true)),
                )
                .child(legend("lg-free", theme::track(k), free_name, d.free, false))
                .children(filling.map(|f| {
                    let when = l.about(f.days);
                    text(format!("{} {when}", l.t("cheio em", "full in")))
                        .key("filling")
                        .font(theme::small())
                        .color(k.c.text_muted)
                        .truncate()
                        .min_w(0.0)
                })),
        )
}

pub fn risk(s: &State, k: &Kit, r: Risk) -> El {
    Badge::new(s.lang.risk(r))
        .variant(match r {
            Risk::Safe => BadgeVariant::Neutral,
            Risk::Rebuild => BadgeVariant::Warning,
            Risk::Loss => BadgeVariant::Danger,
        })
        .build(k)
}

/// Contorno das barras, só nos temas de contraste: ali o trilho tem a cor do fundo.
pub fn edge(k: &Kit) -> rune::Color {
    k.c.text_base.alpha(k.is_increased_contrast() as u8 as f32)
}

pub fn heading(k: &Kit, t: impl Into<String>) -> El {
    text(t.into())
        .role("heading")
        .font(theme::title())
        .color(k.c.text_base)
        .wrap()
}
pub fn para(k: &Kit, t: impl Into<String>) -> El {
    text(t.into())
        .font(theme::body())
        .color(k.c.text_muted)
        .wrap()
}

/// "Maiores arquivos" está na tela, com o campo de filtro.
fn filtering(s: &State) -> bool {
    s.screen == Screen::Explore && s.show == crate::state::Show::Files && s.explore.tree.is_some()
}

pub fn on_key(s: &mut State, e: &rune::KeyEvent, tx: &mut Tx) -> bool {
    // Com a busca de ações aberta, os atalhos da tela de trás não valem.
    if s.palette.is_some() {
        let close = matches!(e.key, rune::Key::Command('k') | rune::Key::Escape);
        if close {
            s.palette = None;
        }
        return close;
    }
    // Confirmar ou desistir: nada mais.
    if s.confirm {
        return false;
    }
    if s.moving.is_some() {
        let close = e.key == rune::Key::Escape;
        if close {
            s.moving = None;
        }
        return close;
    }
    match &e.key {
        rune::Key::Command('k') => {
            palette::toggle(s);
            true
        }
        rune::Key::Command(c @ '1'..='5') => {
            s.enter(palette::SCREENS[*c as usize - '1' as usize]);
            true
        }
        rune::Key::Command('r') if s.screen == Screen::Clean && matches!(s.flow, Flow::Pick) => {
            s.analyze(tx);
            true
        }
        rune::Key::Command('r') if s.screen == Screen::Clean && s.can_recheck() => {
            s.recheck();
            true
        }
        rune::Key::Command('f') if s.screen == Screen::Clean && matches!(s.flow, Flow::Pick) => {
            tx.focus("search", true);
            true
        }
        // Só com o filtro na tela: em outra aba, o Esc não pode mexer no que não se vê.
        rune::Key::Command('f') if filtering(s) => {
            tx.focus("find", true);
            true
        }
        rune::Key::Escape if filtering(s) && !s.explore.find.text.is_empty() => {
            s.explore.find = rune::TextEdit::default();
            true
        }
        rune::Key::Escape
            if s.screen == Screen::Clean
                && matches!(s.flow, Flow::Pick)
                && !s.search.text.is_empty() =>
        {
            s.search = rune::TextEdit::default();
            true
        }
        rune::Key::Escape
            if s.screen == Screen::Clean
                && matches!(s.flow, Flow::Review(_) | Flow::Simulating) =>
        {
            s.back(tx);
            true
        }
        rune::Key::Backspace => s.up(tx),
        rune::Key::Left if e.mods.alt => s.up(tx),
        _ => false,
    }
}
