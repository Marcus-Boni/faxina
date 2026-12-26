//! Escolher o que limpar.
use super::{disks, footer, risk, scroller};
use crate::icons;
use crate::state::{Flow, GOALS, Order, State};
use crate::theme;
use faxina_core::{Action, Group, Item, Size};
use rune::tok::motion;
use rune::{Align, El, Transition, col, icon, row, spacer, text};
use rune_kit::{
    Button, ButtonVariant, Checkbox, ControlSize, Divider, IconButton, IconButtonVariant, Kit,
    Placement, Popover, Progress, SegmentedControl, Skeleton, Switch, TextInput, glyphs,
};
use std::collections::BTreeSet;

pub fn view(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let l = s.lang;
    let busy = s.analyzing.is_some();
    let groups: BTreeSet<Group> = s.rows().map(|i| i.group).collect();
    let nothing = groups.is_empty();
    let list = col()
        .w_full()
        .pb(24.0)
        .children(groups.into_iter().enumerate().map(|(i, g)| {
            group(s, k, g)
                .transition(Transition::opacity().combined(Transition::offset(0.0, 6.0)))
                .motion(motion::DEFAULT)
                .enter_delay(
                    rune::Stagger::new(0.04)
                        .from(rune::StaggerFrom::First)
                        .delay(i.min(5), 6),
                )
        }));
    // Com tudo oculto, a linha dos grupos ocultos já diz o que houve.
    let all_hidden = !s.items.is_empty() && s.visible().next().is_none();
    let empty = (nothing && !all_hidden).then(|| {
        if s.visible().next().is_some() {
            blank(k, "no-match", format!("{} “{}”", l.t("Nada na lista com", "Nothing in the list with"), s.search.text.trim()), None)
                .child(row().pt(6.0).child(
                    Button::new(l.t("Limpar a busca", "Clear the search"))
                        .variant(ButtonVariant::Outline)
                        .control_size(ControlSize::Large)
                        .on_press(clear_search)
                        .build(k)
                        .key("clear-search"),
                ))
        } else if busy {
            loading(k)
        } else {
            blank(k, "empty", l.t("Nada para limpar por aqui", "Nothing to clean here").into(), Some(l.t("Se o disco continua cheio, veja em Explorar quais pastas ocupam mais espaço.", "If the disk is still full, open Explore to see which folders take the most space.")))
        }
    });
    // Uma barra para cada disco com algo na lista, marcado ou não: se ela só surgisse ao marcar, a lista pularia.
    let system = s.volumes.first().map(|v| v.letter);
    let touched = s.visible().filter_map(|i| i.disk).chain(system);
    let head =
        (!s.volumes.is_empty()).then(|| disks(s, k, touched, |v| (v.free, s.gain_on(v.letter))));
    super::page("clean")
        .child(
            col()
                .w_full()
                .px(28.0)
                .pb(20.0)
                .gap(18.0)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .child(super::heading(
                            k,
                            match s.volumes.first() {
                                Some(v) if l == crate::lang::Lang::Pt => {
                                    format!("{} livres no disco {}:", l.size(v.free), v.letter)
                                }
                                Some(v) => {
                                    format!("{} free on drive {}:", l.size(v.free), v.letter)
                                }
                                None => l.t("Limpeza", "Clean up").into(),
                            },
                        ))
                        .child(spacer())
                        .children(busy.then(|| analyzing(s, k))),
                )
                .children(head)
                .children((busy || !s.items.is_empty()).then(|| tools(s, k, layer)))
                .children(s.trouble.then(|| {
                    text(l.t(
                        "O Faxina falhou e parou no meio. Nada foi apagado. Clique em Analisar de novo; se repetir, os detalhes estão na pasta de registros, em Ajustes.",
                        "Faxina failed and stopped halfway. Nothing was deleted. Click Analyze again; if it repeats, the details are in the records folder, under Settings.",
                    ))
                    .key("trouble")
                    .font(theme::small())
                    .color(k.c.danger.fg)
                    .wrap()
                })),
        )
        .child(scroller(
            k,
            "list",
            col()
                .w_full()
                .children(empty)
                .child(list)
                .children(hidden(s, k)),
        ))
        .child(bar(s, k))
}

/// Uma lista sem linhas diz por quê.
fn blank(k: &Kit, key: &'static str, title: String, what: Option<&'static str>) -> El {
    col()
        .key(key)
        .w_full()
        .py(56.0)
        .gap(6.0)
        .child(
            text(title)
                .role("status")
                .font(theme::strong())
                .color(k.c.text_base)
                .wrap(),
        )
        .children(what.map(|w| super::para(k, w)))
}

/// O que está fora da lista por escolha: sem isto, um grupo oculto há meses parece não existir.
fn hidden(s: &State, k: &Kit) -> Option<El> {
    let l = s.lang;
    let away: BTreeSet<Group> = s.items.iter().map(|i| i.group).collect();
    let away: Vec<_> = away.intersection(&s.hidden).map(|&g| l.group(g)).collect();
    (!away.is_empty()).then(|| {
        row()
            .key("hidden")
            .w_full()
            .px(8.0)
            .pt(12.0)
            .pb(24.0)
            .gap(10.0)
            .center_y()
            .child(
                text(format!(
                    "{} {}",
                    l.t(
                        "Ocultos e fora da limpeza:",
                        "Hidden and left out of the cleanup:"
                    ),
                    away.join(", ")
                ))
                .font(theme::small())
                .color(k.c.text_muted)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
            )
            .child(
                Button::new(l.t("Mostrar todos", "Show all"))
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Large)
                    .on_press(|s: &mut State| s.show_all_groups())
                    .build(k)
                    .key("show-all"),
            )
    })
}

fn clear_search(s: &mut State, tx: &mut rune::Tx) {
    s.search = rune::TextEdit::default();
    tx.focus("search", tx.focus_visible());
}

/// Busca, meta de espaço e o que a lista mostra.
fn tools(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let l = s.lang;
    let find = l.t("Buscar na lista", "Search the list");
    let letter = s.volumes.first().map_or('C', |v| v.letter);
    let free = match l {
        crate::lang::Lang::Pt => format!("Liberar no {letter}:"),
        crate::lang::Lang::En => format!("Free up on {letter}:"),
    };
    let goals = GOALS.map(|b| format!("{} GB", b >> 30));
    let picked = s.goal.as_ref().map(|g| g.target);
    let search = TextInput::new(&s.search)
        .placeholder(find)
        .label(find)
        .leading_icon(&glyphs::SEARCH)
        .width(None)
        // O campo usaria o Esc só para sair; primeiro ele limpa a busca, como fora do campo.
        .on_key_preview(|s: &mut State, e, _tx| {
            let clear = e.key == rune::Key::Escape && !s.search.text.is_empty();
            if clear {
                s.search = rune::TextEdit::default();
            }
            clear
        })
        .on_edit(|s: &mut State| &mut s.search);
    let search = if s.search.text.is_empty() {
        search
    } else {
        search.trailing(
            IconButton::new(k.glyph.close)
                .variant(IconButtonVariant::GhostMuted)
                .label(l.t("Limpar a busca", "Clear the search"))
                .on_press(clear_search)
                .build(k)
                .key("clear"),
        )
    };
    let view = Popover::new("view")
        .trigger(
            Button::new(l.t("Exibir", "View"))
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::Large)
                .icon(&icons::SLIDERS)
                .on_press(|s: &mut State| s.options = !s.options)
                .build(k)
                .key("options"),
        )
        .label(l.t("O que a lista mostra", "What the list shows"))
        .placement(Placement::BottomEnd)
        .width(372.0)
        .padding(16.0)
        .close_on_escape(true)
        .open(s.options)
        .on_close(|s: &mut State| s.options = false)
        .child(options(s, k))
        .build(k, layer);
    col()
        .key("tools")
        .w_full()
        .gap(10.0)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .child(search.build(k).key("search").max_w(260.0)),
                )
                .child(
                    text(free.clone())
                        .font(theme::small())
                        .color(k.c.text_muted)
                        .a11y_hidden(),
                )
                .child(
                    SegmentedControl::new(&goals, GOALS.iter().position(|&b| Some(b) == picked))
                        .label(free)
                        .fit()
                        .aria_disabled(!s.can_aim())
                        .on_pick(|s: &mut State, i, _tx| s.aim(GOALS[i]))
                        .build(k)
                        .key("goal"),
                )
                .child(view),
        )
        .children(goal(s, k, letter))
}

/// Como está a meta agora, com o que está marcado neste momento.
fn goal(s: &State, k: &Kit, letter: char) -> Option<El> {
    let (l, g) = (s.lang, s.goal.as_ref()?);
    let pt = l == crate::lang::Lang::Pt;
    let want = format!("{} GB", g.target >> 30);
    let said = match s.missing(g) {
        None if pt => format!(
            "Contando só o que tem tamanho certo, a seleção chega a {want} no disco {letter}. A simulação mostra o número final."
        ),
        None => format!(
            "Counting only exact sizes, your selection reaches {want} on drive {letter}. The preview shows the final number."
        ),
        Some(m) => {
            let left = l.size(m.bytes);
            let short = if pt {
                format!(
                    "Contando só o que tem tamanho certo, faltam {left} para {want} no disco {letter}."
                )
            } else {
                format!("Counting only exact sizes, {left} short of {want} on drive {letter}.")
            };
            let rest = if m.more {
                ""
            } else {
                l.t(" O resto só entra se você marcar: perde dados, pede para fechar um programa, tem tamanho incerto ou foi desmarcado por você.",
                    " The rest is up to you: it loses data, needs an app closed, has an uncertain size or was deselected by you.")
            };
            short + rest
        }
    };
    Some(
        row()
            .key("goal-status")
            .w_full()
            .gap(12.0)
            .center_y()
            .child(
                text(said)
                    .role("status")
                    .font(theme::num(theme::small()))
                    .color(k.c.text_muted)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                Button::new(l.t("Desfazer", "Undo"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut State| s.drop_goal())
                    .build(k)
                    .key("undo-goal"),
            ),
    )
}

fn options(s: &State, k: &Kit) -> El {
    let l = s.lang;
    let title = |t: &'static str| text(t).font(theme::strong()).color(k.c.text_base);
    let groups: BTreeSet<Group> = s.items.iter().map(|i| i.group).collect();
    let groups: BTreeSet<Group> = groups.union(&s.hidden).copied().collect();
    let order = l.t("Ordem dentro do grupo", "Order inside each group");
    col()
        .key("options-body")
        .w_full()
        .shrink()
        .min_h(0.0)
        .scroll(rune::ScrollSpec::default())
        .child(
            col()
                .w_full()
                .gap(16.0)
                .child(
                    col().w_full().gap(8.0).child(title(order)).child(
                        SegmentedControl::new(
                            &[
                                l.t("Tamanho", "Size"),
                                l.t("Nome", "Name"),
                                l.t("Tempo parado", "Idle time"),
                            ],
                            Order::ALL.iter().position(|&o| o == s.order),
                        )
                        .label(order)
                        .fit()
                        .on_pick(|s: &mut State, i, _tx| s.set_order(Order::ALL[i]))
                        .build(k)
                        .key("order"),
                    ),
                )
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .child(title(l.t("Lista compacta", "Compact list")))
                        .child(spacer())
                        .child(
                            Switch::new(s.compact)
                                .label(l.t("Lista compacta", "Compact list"))
                                .hide_label()
                                .on_toggle(|s: &mut State| s.set_compact(!s.compact))
                                .build(k)
                                .py(4.0)
                                .key("compact"),
                        ),
                )
                .child(Divider::horizontal().build(k))
                .child(
                    col()
                        .w_full()
                        .gap(10.0)
                        .child(
                            col()
                                .w_full()
                                .gap(2.0)
                                .child(title(l.t("Grupos", "Groups")))
                                .child(
                                    text(l.t(
                                        "Um grupo oculto também fica fora da limpeza.",
                                        "A hidden group is also left out of the cleanup.",
                                    ))
                                    .font(theme::small())
                                    .color(k.c.text_muted)
                                    .wrap(),
                                ),
                        )
                        .children(groups.into_iter().map(|g| {
                            let on = !s.hidden.contains(&g);
                            Checkbox::new(on)
                                .label(l.group(g))
                                .on_toggle(move |s: &mut State| s.show_group(g, !on))
                                .build(k)
                                .key(format!("show-{g:?}"))
                        })),
                ),
        )
}

fn analyzing(s: &State, k: &Kit) -> El {
    let (done, total) = s.progress;
    let label = if total == 0 {
        s.lang
            .t("Procurando caches…", "Looking for caches…")
            .to_owned()
    } else {
        format!("{} {done}/{total}", s.lang.t("Medindo", "Measuring"))
    };
    row()
        .key("analyzing")
        .gap(12.0)
        .center_y()
        .transition(Transition::opacity())
        .child(
            text(label.clone())
                .font(theme::num(theme::small()))
                .color(k.c.text_muted),
        )
        .child(
            col().w(120.0).child(
                Progress::new((total > 0).then(|| done as f64 as f32 / total as f32))
                    .essential(true)
                    .height(4.0)
                    .color(k.c.bg_accent)
                    .build(k)
                    .label(label),
            ),
        )
}

fn loading(k: &Kit) -> El {
    col()
        .key("loading")
        .w_full()
        .a11y_hidden()
        .children((0..6).map(|i| {
            row()
                .key(format!("sk-{i}"))
                .h(60.0)
                .w_full()
                .gap(14.0)
                .center_y()
                .child(Skeleton::new().size(16.0, 16.0).build(k))
                .child(
                    col()
                        .gap(8.0)
                        .child(Skeleton::new().size(180.0, 12.0).build(k))
                        .child(Skeleton::new().size(320.0, 10.0).build(k)),
                )
                .child(spacer())
                .child(Skeleton::new().size(64.0, 12.0).build(k))
        }))
}

fn group(s: &State, k: &Kit, g: Group) -> El {
    let l = s.lang;
    let items: Vec<&Item> = s.rows().filter(|i| i.group == g).collect();
    let can: Vec<_> = items.iter().filter(|i| State::in_bulk(i)).collect();
    let any = items.iter().any(|i| s.checked.contains(&i.id));
    let on = can.iter().filter(|i| s.checked.contains(&i.id)).count();
    let total: u64 = items
        .iter()
        .filter(|i| State::selectable(i))
        .map(|i| i.size.bytes())
        .sum();
    let name = l.group(g);
    col()
        .key(format!("g-{g:?}"))
        .w_full()
        .pt(12.0)
        .child(
            row()
                .h(36.0)
                .w_full()
                .px(8.0)
                .gap(10.0)
                .center_y()
                .child(if can.is_empty() {
                    row().w(24.0)
                } else {
                    Checkbox::new(on == can.len())
                        .indeterminate(any && on < can.len())
                        .label(format!("{}: {name}", l.t("Marcar tudo", "Select all")))
                        .hide_label()
                        .on_toggle(move |s: &mut State| s.toggle_group(g))
                        .build(k)
                        .px(4.0)
                        .py(4.0)
                        .key("all")
                })
                .child(
                    text(name)
                        .role("heading")
                        .font(theme::strong())
                        .color(k.c.text_base),
                )
                .child(spacer())
                .children((total > 0).then(|| {
                    text(l.size(total))
                        .font(theme::num(theme::small()))
                        .color(k.c.text_muted)
                        .pr(34.0)
                })),
        )
        .children(items.into_iter().map(|i| item(s, k, i)))
}

fn item(s: &State, k: &Kit, it: &Item) -> El {
    let l = s.lang;
    let on = s.checked.contains(&it.id);
    let open = s.open.as_deref() == Some(it.id.as_str());
    let can = State::selectable(it);
    let (id, id2, id3) = (it.id.clone(), it.id.clone(), it.id.clone());
    let name = l.text(&it.name).to_owned();
    let lead = if matches!(it.action, Action::Guide(_)) {
        row()
            .w(24.0)
            .center()
            .child(icon(&glyphs::INFO, 14.0).color(k.c.text_muted))
            .a11y_hidden()
    } else {
        Checkbox::new(on)
            .disabled(!can)
            .label(name.clone())
            .hide_label()
            .on_toggle(move |s: &mut State| s.toggle(&id))
            .build(k)
            .px(4.0)
            .py(4.0)
            .key("check")
    };
    let under = it.blocked.as_ref().unwrap_or(&it.consequence);
    let toggle_open = move |s: &mut State| {
        s.open = if s.open.as_deref() == Some(id3.as_str()) {
            None
        } else {
            Some(id3.clone())
        }
    };
    let ink = if can { k.c.text_base } else { k.c.text_muted };
    let title = text(name.clone()).font(theme::body()).color(ink).truncate();
    let what = text(l.text(under).to_owned())
        .font(theme::small())
        .color(k.c.text_muted);
    let (height, words) = if s.compact {
        // O que se perde continua na mesma linha; cortado, aparece inteiro ao parar o mouse e nos detalhes.
        let words = row().gap(10.0).center_y().child(title.max_w(260.0)).child(
            what.truncate()
                .help_when_truncated(l.text(under).to_owned())
                .grow(1.0)
                .min_w(0.0),
        );
        (36.0, words)
    } else {
        (60.0, col().gap(2.0).child(title).child(what.wrap()))
    };
    col()
        .key(format!("i-{}", it.id))
        .w_full()
        .child(Divider::horizontal().build(k))
        .child(
            row()
                .key("row")
                .min_h(height)
                .w_full()
                .px(8.0)
                .py(if s.compact { 2.0 } else { 8.0 })
                .gap(10.0)
                .center_y()
                .radius(8.0)
                .hover(k.c.hover)
                .on_press(move |s: &mut State| {
                    if can {
                        s.toggle(&id2)
                    }
                })
                .child(lead)
                .child(words.grow(1.0).min_w(0.0))
                .children(it.idle_days.map(|d| {
                    text(format!("{d} {}", l.t("dias parado", "days idle")))
                        .font(theme::num(theme::small()))
                        .color(k.c.text_muted)
                }))
                .children((it.risk != faxina_core::Risk::Safe && can).then(|| risk(s, k, it.risk)))
                .child(size(s, k, it))
                .child(
                    IconButton::new(if open {
                        &glyphs::CHEVRON_UP
                    } else {
                        &glyphs::CHEVRON_DOWN
                    })
                    .variant(IconButtonVariant::GhostMuted)
                    .label(format!("{}: {name}", l.t("Detalhes", "Details")))
                    .on_press(toggle_open)
                    .build(k)
                    .key("more")
                    .expanded(open),
                ),
        )
        .child(
            col()
                .key("details")
                .w_full()
                .animated_height_auto(open, motion::QUICK)
                .children(open.then(|| details(s, k, it))),
        )
}

fn size(s: &State, k: &Kit, it: &Item) -> El {
    let l = s.lang;
    let cell = row().w(104.0).justify_end().center_y();
    let num = |t: String| {
        text(t)
            .font(theme::num(theme::strong()))
            .color(k.c.text_base)
    };
    match it.size {
        Size::Measuring => cell.child(Skeleton::new().size(56.0, 12.0).build(k)),
        Size::Exact(b) => cell.child(num(l.size(b))),
        Size::UpTo(b) => cell
            .gap(5.0)
            .child(
                text(l.t("até", "up to"))
                    .font(theme::small())
                    .color(k.c.text_muted),
            )
            .child(num(l.size(b))),
        Size::Unknown => cell.child(
            text(l.t("não medido", "not measured"))
                .font(theme::small())
                .color(k.c.text_muted),
        ),
    }
}

/// O que exatamente vai acontecer com este item.
fn details(s: &State, k: &Kit, it: &Item) -> El {
    let l = s.lang;
    let line = |t: String| {
        text(t)
            .font(theme::small())
            .color(k.c.text_muted)
            .wrap()
            .w_full()
    };
    let mut lines: Vec<String> = match &it.action {
        Action::Delete { paths } => paths.iter().map(|p| shown(p)).collect(),
        Action::Command { exe, args } => vec![command(exe, args)],
        Action::RecycleBin { .. } => vec![],
        Action::Guide(_) => vec![],
    };
    let more = lines.len().saturating_sub(6);
    lines.truncate(6);
    col().w_full().pl(42.0).pr(48.0).pb(14.0).gap(6.0)
        .children(it.blocked.as_ref().filter(|_| s.compact).map(|b| line(l.text(b).to_owned())))
        .children((s.compact || it.blocked.is_some()).then(|| line(l.text(&it.consequence).to_owned())))
        .children(it.note.as_ref().map(|n| line(l.text(n).to_owned())))
        .children(if let Action::Guide(g) = &it.action { Some(line(l.text(g).to_owned())) } else { None })
        .children((it.logical > it.size.bytes() && it.size != Size::Measuring && it.size != Size::Unknown).then(|| line(if l == crate::lang::Lang::Pt {
            format!("O Explorer mostra {}, mas parte é compartilhada com outras pastas e não volta.", l.size(it.logical))
        } else { format!("Explorer shows {}, but part of it is shared with other folders and stays.", l.size(it.logical)) })))
        .children((!it.close_first.is_empty()).then(|| line(format!("{} {}", l.t("Feche antes:", "Close first:"), it.close_first.join(", ")))))
        .children(lines.into_iter().enumerate().map(|(i, p)| text(p).key(format!("p-{i}")).font(theme::mono()).color(k.c.text_muted).truncate_middle().w_full().align(Align::Start)))
        .children((more > 0).then(|| line(format!("+ {}", l.items(more)))))
}

pub fn shown(p: &std::path::Path) -> String {
    let t = p.display().to_string();
    t.strip_prefix(r"\\?\").unwrap_or(&t).to_owned()
}
pub fn command(exe: &std::path::Path, args: &[String]) -> String {
    format!(
        "{} {}",
        exe.file_stem()
            .map_or(String::new(), |e| e.to_string_lossy().into_owned()),
        args.join(" ")
    )
}

fn bar(s: &State, k: &Kit) -> El {
    let l = s.lang;
    let n = s.chosen().count();
    let measuring = s.measuring();
    let simulating = matches!(s.flow, Flow::Simulating);
    let summary = if n == 0 {
        l.t("Marque o que quer limpar", "Select what to clean")
            .to_owned()
    } else {
        let mut t = format!(
            "{} · {} {}",
            l.items(n),
            l.t("até", "up to"),
            l.size(s.chosen_bytes())
        );
        if measuring > 0 {
            t += &format!(" · {} {measuring}", l.t("falta medir", "still measuring"));
        }
        let out = s.out_of_search();
        if out > 0 {
            t += &format!(" · {out} {}", l.t("fora da busca", "outside the search"));
        }
        t
    };
    footer(k)
        .child(
            text(summary)
                .role("status")
                .font(theme::num(theme::body()))
                .color(k.c.text_muted),
        )
        .child(spacer())
        .child(
            Button::new(l.t("Analisar de novo", "Analyze again"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::ExtraLarge)
                .icon(&icons::REFRESH)
                .disabled(simulating)
                .shortcut("ctrl+r")
                .on_press(|s: &mut State, tx: &mut rune::Tx| s.analyze(tx))
                .build(k)
                .key("again"),
        )
        .child(
            Button::new(if simulating {
                l.t("Simulando…", "Simulating…")
            } else {
                l.t("Simular limpeza", "Preview cleanup")
            })
            .skin(theme::primary(k))
            .control_size(ControlSize::ExtraLarge)
            .disabled(!s.can_simulate())
            .on_press(|s: &mut State| s.simulate())
            .build(k)
            .key("simulate"),
        )
}
