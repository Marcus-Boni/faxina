//! Simulação, confirmação, limpeza e relatório.
use super::{disks, footer, heading, para, risk, scroller};
use crate::icons;
use crate::lang::Lang;
use crate::state::{Run, State};
use crate::theme;
use faxina_core::{Group, Item, Plan, Report, Risk, Size, StepResult};
use rune::tok::motion;
use rune::{El, Transition, Tx, col, icon, row, spacer, text};
use rune_kit::{
    Button, ButtonVariant, Callout, ControlSize, Dialog, Divider, Kit, Spinner, glyphs,
};

fn page(k: &Kit, key: &'static str, head: El, body: El, foot: El) -> El {
    super::page(key)
        .child(head.w_full().px(28.0).pb(20.0))
        .child(scroller(k, "body", body.w_full().pb(24.0)))
        .child(foot)
}

/// Só o Docker vai rodar: nada volta ao Windows agora, e "Apagar 0 B" não diria o que acontece.
fn only_docker(plan: &Plan) -> bool {
    let mut runs = plan.steps.iter().filter(|p| p.runs()).peekable();
    runs.peek().is_some() && runs.all(|p| p.item.group == Group::Containers)
}

pub fn review(s: &State, plan: &Plan, k: &Kit, layer: &mut Vec<El>) -> El {
    let l = s.lang;
    let total = l.size(plan.estimate);
    let docker = only_docker(plan);
    let head = col()
        .gap(18.0)
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(heading(
                    k,
                    l.t("Nada foi apagado ainda", "Nothing has been deleted yet"),
                ))
                .child(para(
                    k,
                    if docker {
                        l.t(
                            "Confira o que será feito, na ordem. O espaço livre do Windows não muda agora.",
                            "Check what will happen, in order. Free space in Windows does not change now.",
                        )
                        .into()
                    } else if l == Lang::Pt {
                        format!("Confira o que será feito, na ordem. Ganho estimado: até {total}.")
                    } else {
                        format!("Check what will happen, in order. Estimated gain: up to {total}.")
                    },
                ))
                .children((s.left_out > 0).then(|| {
                    para(
                        k,
                        match (l, s.left_out) {
                            (Lang::Pt, 1) => {
                                "1 item ainda estava sendo medido e ficou de fora.".into()
                            }
                            (Lang::Pt, n) => {
                                format!("{n} itens ainda estavam sendo medidos e ficaram de fora.")
                            }
                            (_, 1) => "1 item was still being measured and was left out.".into(),
                            (_, n) => {
                                format!("{n} items were still being measured and were left out.")
                            }
                        },
                    )
                }))
                .children((s.rechecked && plan.steps.iter().any(|p| !p.item.close_first.is_empty())).then(|| {
                    para(
                        k,
                        l.t(
                            "Ainda há programa aberto. Fechar a janela pode não bastar: veja também os ícones perto do relógio.",
                            "A program is still open. Closing its window may not be enough: check the icons near the clock too.",
                        ),
                    )
                })),
        )
        .child(disks(
            s,
            k,
            plan.steps.iter().filter_map(|p| p.item.disk),
            |v| {
                let here = plan.steps.iter().filter(|p| p.item.disk == Some(v.letter));
                (v.free, here.map(|p| p.gain).sum())
            },
        ));
    let body = col().children(plan.steps.iter().enumerate().map(|(i, p)| {
        let shown = s.unfolded.get(&i).copied().unwrap_or(8);
        let more = p.lines.len().saturating_sub(shown);
        col()
            .key(format!("s-{i}"))
            .w_full()
            .child(Divider::horizontal().build(k))
            .child(
                col()
                    .w_full()
                    .py(14.0)
                    .gap(8.0)
                    .child(
                        row()
                            .w_full()
                            .gap(12.0)
                            .center_y()
                            .child(
                                text(l.text(&p.item.name).to_owned())
                                    .font(theme::strong())
                                    .color(k.c.text_base)
                                    .truncate(),
                            )
                            .children((p.item.risk != Risk::Safe).then(|| risk(s, k, p.item.risk)))
                            .child(spacer())
                            .children(matches!(p.item.size, Size::UpTo(_)).then(|| {
                                text(l.t("até", "up to"))
                                    .font(theme::small())
                                    .color(k.c.text_muted)
                            }))
                            .child(
                                text(l.size(p.item.size.bytes()))
                                    .font(theme::num(theme::strong()))
                                    .color(k.c.text_base),
                            ),
                    )
                    .children(
                        p.warning
                            .as_ref()
                            .map(|w| Callout::warning().title(l.text(w).to_owned()).build(k)),
                    )
                    .child(
                        col()
                            .w_full()
                            .children(p.lines.iter().take(shown).enumerate().map(|(j, x)| {
                                row()
                                    .key(format!("l-{j}"))
                                    .w_full()
                                    .gap(12.0)
                                    .child(
                                        text(x.what.clone())
                                            .font(theme::mono())
                                            .color(k.c.text_muted)
                                            .truncate_middle()
                                            .grow(1.0)
                                            .min_w(0.0),
                                    )
                                    .children(x.bytes.filter(|_| p.lines.len() > 1).map(|b| {
                                        text(l.size(b))
                                            .font(theme::num(theme::small()))
                                            .color(k.c.text_muted)
                                    }))
                            })),
                    )
                    // De 200 em 200: a pasta temporária pode ter milhares, e tudo que sai pode ser visto.
                    .children((more > 0).then(|| {
                        row().child(
                            Button::new(format!(
                                "{} ({})",
                                l.t("Mostrar mais", "Show more"),
                                l.items(more)
                            ))
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| {
                                s.unfolded.insert(i, shown + 200);
                            })
                            .build(k)
                            .key(format!("more-{i}")),
                        )
                    })),
            )
    }));
    let foot = footer(k)
        .children(plan.steps.iter().any(|p| p.waits).then(|| {
            Button::new(l.t("Conferir de novo", "Check again"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::ExtraLarge)
                .icon(&icons::REFRESH)
                .shortcut("ctrl+r")
                .on_press(|s: &mut State| s.recheck())
                .build(k)
                .key("recheck")
        }))
        .child(spacer())
        .child(
            Button::new(l.t("Voltar", "Back"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::ExtraLarge)
                .on_press(|s: &mut State, tx: &mut Tx| s.back(tx))
                .build(k)
                .key("back"),
        )
        .child(
            Button::new(if docker {
                l.t("Limpar o Docker", "Clean Docker").to_owned()
            } else {
                format!("{} {total}", l.t("Apagar até", "Delete up to"))
            })
            .skin(theme::primary(k))
            .control_size(ControlSize::ExtraLarge)
            .icon(&icons::TRASH)
            // Fechado o programa agora, o número mostrado já não valeria: primeiro, conferir de novo.
            .disabled(!plan.steps.iter().any(|p| p.runs()))
            .on_press(|s: &mut State| s.confirm = true)
            .build(k)
            .key("delete"),
        );
    confirm(s, plan, k, layer);
    page(k, "review", head, body, foot)
}

fn confirm(s: &State, plan: &Plan, k: &Kit, layer: &mut Vec<El>) {
    let l = s.lang;
    let total = l.size(plan.estimate);
    let lost: Vec<_> = plan
        .steps
        .iter()
        .filter(|p| p.item.risk == Risk::Loss)
        .collect();
    let foot = row()
        .w_full()
        .gap(8.0)
        .child(spacer())
        .child(
            Button::new(l.t("Cancelar", "Cancel"))
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::ExtraLarge)
                .on_press(|s: &mut State| s.confirm = false)
                .build(k)
                .key("cancel")
                .autofocus(),
        )
        .child(
            Button::new(l.t("Apagar de vez", "Delete for good"))
                .skin(theme::danger(k))
                .control_size(ControlSize::ExtraLarge)
                .on_press(|s: &mut State, tx: &mut Tx| s.clean(tx))
                .build(k)
                .key("ok"),
        );
    let mut d = Dialog::alert(
        "confirm",
        if only_docker(plan) {
            l.t("Limpar o Docker?", "Clean Docker?").to_owned()
        } else if l == Lang::Pt {
            format!("Apagar até {total}?")
        } else {
            format!("Delete up to {total}?")
        },
    )
    .description(l.t(
        "Os arquivos não vão para a Lixeira e não dá para desfazer.",
        "Files do not go to the Recycle Bin and this cannot be undone.",
    ))
    .width(440.0)
    .fit()
    // Muita coisa a perder não cabe na janela, e tudo precisa poder ser lido antes do sim.
    .body_scrollable(true)
    .open(s.confirm)
    .focus_return("delete")
    .close_button(false)
    .on_close(|s: &mut State| s.confirm = false)
    .footer(foot);
    if !lost.is_empty() {
        d = d.child(
            col()
                .w_full()
                .px(16.0)
                .pb(16.0)
                .gap(8.0)
                .child(
                    text(match lost.len() {
                        1 => l
                            .t("Isto não volta:", "This will not come back:")
                            .to_owned(),
                        n => format!(
                            "{} ({n}):",
                            l.t("Isto não volta", "This will not come back")
                        ),
                    })
                    .font(theme::strong())
                    .color(k.c.text_base),
                )
                .children(lost.into_iter().enumerate().map(|(i, p)| {
                    col()
                        .key(format!("lost-{i}"))
                        .w_full()
                        .child(
                            text(l.text(&p.item.name).to_owned())
                                .font(theme::body())
                                .color(k.c.danger.fg)
                                .wrap(),
                        )
                        .child(
                            text(l.text(&p.item.consequence).to_owned())
                                .font(theme::small())
                                .color(k.c.text_muted)
                                .wrap(),
                        )
                })),
        );
    }
    d.build(k, layer);
}

pub fn cleaning(s: &State, r: &Run, k: &Kit) -> El {
    let l = s.lang;
    let freed = r.freed + r.current_freed;
    let head = col()
        .gap(18.0)
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(heading(
                    k,
                    if r.stopping {
                        l.t("Parando com segurança…", "Stopping safely…")
                    } else {
                        l.t("Limpando", "Cleaning")
                    },
                ))
                .child(
                    para(
                        k,
                        format!(
                            "{} {}{}",
                            l.size(freed),
                            l.t("liberados até agora", "freed so far"),
                            if r.checking {
                                l.t(
                                    ". Conferindo quanto o comando liberou…",
                                    ". Checking how much the command freed…",
                                )
                            } else {
                                ""
                            }
                        ),
                    )
                    .font(theme::num(theme::body())),
                ),
        )
        .child(disks(s, k, r.steps.iter().filter_map(|x| x.disk), |v| {
            let (freed, left) = r.on(v.letter);
            (v.free + freed, left)
        }));
    let body = col().children(r.steps.iter().enumerate().map(|(i, step)| {
        let done = r.results[i].as_ref();
        let mark = match done {
            Some(x) => state_icon(l, k, x),
            None if i == r.current => Spinner::new().essential(true).color(k.c.bg_accent).build(k),
            None => icon(&glyphs::MINUS, 14.0)
                .color(k.c.text_faint)
                .label(l.t("Na fila", "Queued")),
        };
        let bytes = done.map_or(
            if i == r.current {
                r.current_freed
            } else {
                step.bytes
            },
            |x| x.freed,
        );
        let ink = if done.is_some() || i == r.current {
            k.c.text_base
        } else {
            k.c.text_muted
        };
        col()
            .key(format!("s-{i}"))
            .w_full()
            .child(Divider::horizontal().build(k))
            .child(
                row()
                    .h(48.0)
                    .w_full()
                    .gap(14.0)
                    .center_y()
                    .child(
                        row().w(18.0).center().child(
                            mark.key(if done.is_some() {
                                "fim"
                            } else if i == r.current {
                                "agora"
                            } else {
                                "espera"
                            })
                            .transition(Transition::opacity().combined(Transition::scale(0.7)))
                            .motion(motion::POP),
                        ),
                    )
                    .child(
                        text(l.text(&step.name).to_owned())
                            .font(theme::body())
                            .color(ink)
                            .truncate()
                            .grow(1.0)
                            .min_w(0.0),
                    )
                    .child(
                        text(l.size(bytes))
                            .font(theme::num(theme::body()))
                            .color(ink),
                    ),
            )
    }));
    let foot = footer(k).child(spacer()).child(
        Button::new(l.t("Parar", "Stop"))
            .variant(ButtonVariant::Outline)
            .control_size(ControlSize::ExtraLarge)
            .disabled(r.stopping)
            .on_press(|s: &mut State| s.stop())
            .build(k)
            .key("stop"),
    );
    page(k, "cleaning", head, body, foot)
}

fn state_icon(l: Lang, k: &Kit, r: &StepResult) -> El {
    let (glyph, color, label) = if r.error.is_some() {
        (
            &glyphs::CIRCLE_X,
            k.c.danger.fg,
            l.t("Não deu certo", "Failed"),
        )
    } else if r.skipped_total > 0 {
        (
            &glyphs::WARNING,
            k.c.warning.fg,
            l.t(
                "Limpo, com arquivos que ficaram",
                "Cleaned, some files were kept",
            ),
        )
    } else {
        (
            &glyphs::CIRCLE_CHECK,
            k.c.success.fg,
            l.t("Limpo", "Cleaned"),
        )
    };
    icon(glyph, 16.0).color(color).label(label)
}

pub fn done(s: &State, r: &Report, k: &Kit) -> El {
    let l = s.lang;
    // O número que vale é o dos discos, medidos antes e depois; outros programas também escrevem neles.
    let back = r
        .disks
        .iter()
        .map(|d| d.after.saturating_sub(d.before))
        .sum();
    let title = if r.cancelled {
        l.t("Limpeza interrompida", "Cleanup stopped").to_owned()
    } else if l == Lang::Pt {
        format!("{} de volta", l.size(back))
    } else {
        format!("{} back", l.size(back))
    };
    let sub: Vec<_> = r
        .disks
        .iter()
        .map(|d| {
            let (at, before, after) = (d.letter, l.size(d.before), l.size(d.after));
            if l == Lang::Pt {
                format!("O disco {at}: tinha {before} livres e agora tem {after}.")
            } else {
                format!("Drive {at}: had {before} free and now has {after}.")
            }
        })
        .collect();
    let head = col()
        .gap(18.0)
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(heading(k, title))
                .child(para(k, sub.join(" ")))
                .children(s.shortfall(r).map(|t| {
                    text(t)
                        .font(theme::strong())
                        .color(k.c.text_base)
                        .wrap()
                        .pt(4.0)
                })),
        )
        .child(disks(s, k, r.disks.iter().map(|d| d.letter), |v| {
            // O que voltou continua em azul, separado do que já estava livre.
            let mut here = r.disks.iter().filter(|d| d.letter == v.letter);
            let back = here.next().map_or(0, |d| d.after.saturating_sub(d.before));
            let back = back.min(v.free);
            (v.free - back, back)
        }));
    let never = s.asked.iter().skip(r.steps.len()).enumerate();
    let body = col()
        .children(s.record.warning(l).map(|warning| {
            Callout::warning()
                .title(warning)
                .build(k)
                .key("record-warning")
                .label(warning)
        }))
        .children(r.steps.iter().enumerate().map(|(i, x)| result(s, k, i, x)))
        .children(never.map(|(i, x)| not_run(s, k, i, x)));
    // Com algo por terminar, o azul fica em tentar de novo.
    let left = !s.unfinished(r).is_empty();
    let again = Button::new(l.t("Analisar de novo", "Analyze again"))
        .control_size(ControlSize::ExtraLarge)
        .icon(&icons::REFRESH)
        .on_press(|s: &mut State, tx: &mut Tx| s.analyze(tx));
    let again = if left {
        again.variant(ButtonVariant::Outline)
    } else {
        again.skin(theme::primary(k))
    };
    let foot = footer(k)
        .children(s.record.path().map(|_| {
            Button::new(l.t("Abrir registro", "Open record"))
                .variant(ButtonVariant::Ghost)
                .control_size(ControlSize::ExtraLarge)
                .on_press(|s: &mut State, tx: &mut Tx| {
                    if let Some(p) = s.record.path()
                        && let Err(e) = tx.open_path(p)
                    {
                        eprintln!("registro: {e:?}");
                    }
                })
                .build(k)
                .key("record")
        }))
        .child(spacer())
        .children(s.can_return().then(|| {
            Button::new(l.t("Voltar à lista", "Back to the list"))
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::ExtraLarge)
                .on_press(|s: &mut State, tx: &mut Tx| s.return_to_list(tx))
                .build(k)
                .key("return")
        }))
        .child(again.build(k).key("again"))
        .children(left.then(|| {
            Button::new(l.t("Tentar o que faltou", "Retry what is left"))
                .skin(theme::primary(k))
                .control_size(ControlSize::ExtraLarge)
                .on_press(|s: &mut State| s.retry())
                .build(k)
                .key("retry")
        }));
    page(k, "done", head, body, foot)
}

fn not_run(s: &State, k: &Kit, i: usize, x: &Item) -> El {
    let l = s.lang;
    let row = row()
        .w_full()
        .py(12.0)
        .gap(14.0)
        .center_y()
        .child(
            row().w(18.0).center().child(
                icon(&glyphs::MINUS, 14.0)
                    .color(k.c.text_faint)
                    .a11y_hidden(),
            ),
        )
        .child(
            text(l.text(&x.name).to_owned())
                .font(theme::strong())
                .color(k.c.text_muted)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            text(l.t("Não chegou a rodar", "Did not run"))
                .font(theme::small())
                .color(k.c.text_muted),
        );
    col()
        .key(format!("n-{i}"))
        .w_full()
        .child(Divider::horizontal().build(k))
        .child(row)
}

fn result(s: &State, k: &Kit, i: usize, x: &StepResult) -> El {
    let l = s.lang;
    let small = |t: String| {
        text(t)
            .font(theme::small())
            .color(k.c.text_muted)
            .wrap()
            .w_full()
    };
    let kept = (x.skipped_total > 0).then(|| {
        let n = l.count(x.skipped_total);
        small(match (l, x.skipped_total) {
            (Lang::Pt, 1) => "1 arquivo ficou:".into(),
            (Lang::Pt, _) => format!("{n} arquivos ficaram. Alguns deles:"),
            (_, 1) => "1 file was kept:".into(),
            _ => format!("{n} files were kept. Some of them:"),
        })
    });
    col()
        .key(format!("r-{i}"))
        .w_full()
        .child(Divider::horizontal().build(k))
        .child(
            col()
                .w_full()
                .py(12.0)
                .gap(6.0)
                .child(
                    row()
                        .w_full()
                        .gap(14.0)
                        .center_y()
                        .child(row().w(18.0).center().child(state_icon(l, k, x)))
                        .child(
                            text(l.text(&x.name).to_owned())
                                .font(theme::strong())
                                .color(k.c.text_base)
                                .truncate()
                                .grow(1.0)
                                .min_w(0.0),
                        )
                        .child(
                            text(l.size(x.freed))
                                .font(theme::num(theme::strong()))
                                .color(k.c.text_base),
                        ),
                )
                .child(
                    col()
                        .w_full()
                        .pl(32.0)
                        .gap(4.0)
                        .children(x.error.as_ref().map(|e| {
                            text(l.text(e).to_owned())
                                .font(theme::small())
                                .color(k.c.danger.fg)
                                .wrap()
                                .w_full()
                        }))
                        .children(crate::record::inside_docker(l, x).map(small))
                        .children(kept)
                        .children(x.skipped.iter().take(5).enumerate().map(|(j, p)| {
                            let held = if p.held_by.is_empty() {
                                String::new()
                            } else {
                                format!(
                                    " {} {}",
                                    l.t("Quem está usando:", "In use by:"),
                                    p.held_by.join("; ")
                                )
                            };
                            col()
                                .key(format!("k-{j}"))
                                .w_full()
                                .child(
                                    text(super::clean::shown(&p.path))
                                        .font(theme::mono())
                                        .color(k.c.text_base)
                                        .truncate_middle()
                                        .w_full(),
                                )
                                .child(small(format!("{}{held}", l.text(&p.reason))))
                        })),
                ),
        )
}
