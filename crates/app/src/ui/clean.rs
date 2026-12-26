//! Escolher o que limpar.
use super::{Disk, disk, footer, risk, scroller};
use crate::icons;
use crate::state::{Flow, State};
use crate::theme;
use faxina_core::{Action, Group, Item, Size};
use rune::tok::motion;
use rune::{Align, El, Transition, col, icon, row, spacer, text};
use rune_kit::{
    Button, ButtonVariant, Checkbox, ControlSize, Divider, IconButton, IconButtonVariant, Kit,
    Progress, Skeleton, glyphs,
};

pub fn view(s: &State, k: &Kit) -> El {
    let l = s.lang;
    let busy = s.analyzing.is_some();
    let groups: Vec<Group> = {
        let mut g: Vec<_> = s.items.iter().map(|i| i.group).collect();
        g.dedup();
        g
    };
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
    let empty = s.items.is_empty().then(|| {
        if busy { loading(k) } else {
            col().key("empty").w_full().py(56.0).gap(6.0).center_y()
                .child(text(l.t("Nada para limpar por aqui", "Nothing to clean here")).font(theme::strong()).color(k.c.text_base))
                .child(super::para(k, l.t("Se o disco continua cheio, veja em Explorar quais pastas ocupam mais espaço.", "If the disk is still full, open Explore to see which folders take the most space.")))
        }
    });
    let head = s.volumes.first().map(|v| {
        disk(
            s,
            k,
            &Disk {
                named: false,
                letter: v.letter,
                total: v.total,
                free: v.free,
                gain: s.gain_on(v.letter),
            },
        )
    });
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
            col().w_full().children(empty).child(list),
        ))
        .child(bar(s, k))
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
    let items: Vec<&Item> = s.items.iter().filter(|i| i.group == g).collect();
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
    col()
        .key(format!("i-{}", it.id))
        .w_full()
        .child(Divider::horizontal().build(k))
        .child(
            row()
                .key("row")
                .min_h(60.0)
                .w_full()
                .px(8.0)
                .py(8.0)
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
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(name.clone())
                                .font(theme::body())
                                .color(if can { k.c.text_base } else { k.c.text_muted })
                                .truncate(),
                        )
                        .child(
                            text(l.text(under).to_owned())
                                .font(theme::small())
                                .color(k.c.text_muted)
                                .wrap(),
                        ),
                )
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
        .children(it.blocked.is_some().then(|| line(l.text(&it.consequence).to_owned())))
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
