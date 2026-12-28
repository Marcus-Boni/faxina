//! O que as limpezas devolveram, o que volta a encher e o que cresceu. Só mostra; quem apaga é a tela de Limpeza.
use super::{heading, para, scroller};
use crate::lang::Lang;
use crate::memory::Trouble;
use crate::state::{Flow, State};
use crate::theme;
use faxina_core::Size;
use rune::{El, Tx, col, el, row, text};
use rune_kit::{Divider, IconButton, IconButtonVariant, Kit, glyphs};

const REFILLS: usize = 8;
const GROWN: usize = 5;
const MONTHS: usize = 12;

pub fn view(s: &State, k: &Kit) -> El {
    let l = s.lang;
    let m = &s.memory;
    let months = m.months();
    let total: u64 = months.iter().map(|(_, b)| b).sum();
    let (title, what) = match months.last() {
        Some((first, _)) => (
            format!(
                "{} {} {}",
                l.size(total),
                l.t("devolvidos desde", "freed since"),
                l.month(first)
            ),
            l.t(
                "Medido no que saiu de cada item, só neste computador. O fim de cada limpeza mostra outro número: o espaço livre do disco, que outros programas também mudam. O Docker não entra: o espaço dele volta para o próprio Docker.",
                "Measured on what left each item, on this computer only. The end of each cleanup shows a different number: free disk space, which other programs also change. Docker is not counted: its space goes back to Docker itself.",
            ),
        ),
        None => (
            l.t("Histórico", "History").to_owned(),
            l.t(
                "Depois de uma limpeza que devolva espaço, aqui aparece quanto voltou e o que mais volta a encher. O Docker não entra: o espaço dele volta para o próprio Docker. O que versões antigas limparam está em Ajustes, Registros.",
                "After a cleanup that frees space, this shows how much came back and what fills up again. Docker is not counted: its space goes back to Docker itself. What older versions cleaned is in Settings, Records.",
            ),
        ),
    };
    let trouble = match m.trouble {
        Some(Trouble::Unread) => Some(l.t(
            r"Não deu para ler o histórico guardado. O arquivo ficou como estava, e o que aparece aqui vale só até você fechar o Faxina. Se isto se repetir, mude o nome de memoria.json, em %APPDATA%\dev.faxina.app, e o histórico recomeça.",
            r"The saved history could not be read. The file was left as it was, and what you see here lasts until you close Faxina. If this keeps happening, rename memoria.json, in %APPDATA%\dev.faxina.app, and the history starts over.",
        )),
        Some(Trouble::Unsaved) => Some(l.t(
            "Não deu para gravar o histórico. O que aparece aqui vale só até você fechar o Faxina.",
            "The history could not be saved. What you see here lasts until you close Faxina.",
        )),
        None if m.started_over() => Some(l.t(
            "O arquivo do histórico estava estragado e o histórico recomeçou. O antigo ficou guardado como memoria.json.bad, ao lado das preferências.",
            "The history file was damaged, so the history started over. The old one was kept as memoria.json.bad, next to the settings.",
        )),
        None => None,
    };

    let room = m.filling();
    let filling = (!room.is_empty()).then(|| {
        let rows = room.iter().map(|f| {
            let (was, now, since) = (l.size(f.was), l.size(f.now), l.day(f.since, &m.today));
            let (name, under) = match l {
                Lang::Pt => (
                    format!("O disco {}: enche em {}", f.letter, l.about(f.days)),
                    format!("Tinha {was} livres em {since} e {now} na última análise."),
                ),
                Lang::En => (
                    format!("Drive {}: will be full in {}", f.letter, l.about(f.days)),
                    format!("It had {was} free on {since} and {now} in the last analysis."),
                ),
            };
            line(k, &name, under, None)
        });
        section(
            k,
            "filling",
            l.t("Se o ritmo continuar", "If the pace continues"),
            "",
            rows.collect(),
        )
    });

    let refills = m.refills();
    let any = !months.is_empty();
    let again = any.then(|| {
        let rows = refills.iter().take(REFILLS).map(|r| {
            let days = if l == Lang::Pt {
                format!(
                    "Limpo em {} dias diferentes · {} depois da primeira vez",
                    r.days,
                    l.size(r.back)
                )
            } else {
                format!(
                    "Cleaned on {} days · {} after the first time",
                    r.days,
                    l.size(r.back)
                )
            };
            let last = format!(
                "{} {}",
                l.t("última em", "last on"),
                l.day(r.last, &m.today)
            );
            let now = s.items.iter().find(|i| i.id == r.id);
            // "Até" é um teto, não o que está lá agora.
            let now = now.and_then(|i| match i.size {
                Size::Exact(b) if b > 0 => Some(b),
                _ => None,
            });
            let now = now.map(|b| format!("{} {}", l.size(b), l.t("agora", "now")));
            let name = l.t(r.pt, r.en);
            linked(
                k,
                name,
                format!("{days} · {last}"),
                now,
                go(s, k, r.id, name),
            )
        });
        section(
            k,
            "refills",
            l.t("O que mais volta a encher", "What fills up again"),
            l.t(
                "Aparece depois que você limpar o mesmo item em dois dias diferentes.",
                "Shows up after you clean the same item on two different days.",
            ),
            rows.collect(),
        )
    });

    let mut grown: Vec<_> = s
        .visible()
        .filter_map(|i| Some((i, m.change(i).filter(|c| c.grew)?)))
        .collect();
    grown.sort_by_key(|g| std::cmp::Reverse(g.1.by));
    let rows = grown.iter().take(GROWN).map(|(i, c)| {
        let (name, size) = (l.text(&i.name), l.size(i.size.bytes()));
        let go = go(s, k, &i.id, name);
        linked(k, name, super::clean::change(s, c), Some(size), go)
    });
    let none = if s.analyzing.is_some() {
        l.t(
            "Espere a análise terminar para ver o que cresceu.",
            "Wait for the analysis to finish to see what grew.",
        )
    } else if matches!(s.flow, Flow::Done(..)) || s.outdated() {
        l.t(
            "Analise de novo, em Limpeza, para ver o que cresceu.",
            "Analyze again, in Clean up, to see what grew.",
        )
    } else {
        l.t(
            "Aparece quando uma análise feita em outro dia encontrar algo 100 MB maior. A comparação recomeça a cada versão nova e quando você muda as pastas protegidas; a dos projetos, também quando muda um prazo.",
            "Shows up when an analysis on another day finds something 100 MB larger. The comparison starts over with each new version and when you change the protected folders; for projects, also when you change a limit.",
        )
    };
    let grown = section(
        k,
        "grown",
        l.t("O que mais cresceu", "What grew the most"),
        none,
        rows.collect(),
    );

    let most = months.iter().map(|(_, b)| *b).max().unwrap_or(0).max(1);
    let by_month = any.then(|| {
        let rows = months.iter().take(MONTHS).map(|(month, b)| {
            row()
                .role("listitem")
                .w_full()
                .h(32.0)
                .gap(14.0)
                .center_y()
                .child(
                    row().w(84.0).child(
                        text(l.month(month))
                            .font(theme::num(theme::body()))
                            .color(k.c.text_base),
                    ),
                )
                .child(
                    row()
                        .grow(1.0)
                        .min_w(0.0)
                        .h(8.0)
                        .radius(3.0)
                        .clip_rounded(3.0)
                        .fill(theme::track(k))
                        .border(1.0, super::edge(k))
                        .a11y_hidden()
                        .child(
                            el().h_full()
                                .w_frac((*b as f64 / most as f64) as f32)
                                .fill(theme::used(k)),
                        ),
                )
                .child(
                    row().w(84.0).justify_end().child(
                        text(l.size(*b))
                            .font(theme::num(theme::strong()))
                            .color(k.c.text_base),
                    ),
                )
        });
        section(
            k,
            "months",
            l.t("Mês a mês", "Month by month"),
            "",
            rows.collect(),
        )
    });

    super::page("history").child(scroller(
        k,
        "history-list",
        col()
            .w_full()
            .max_w(776.0)
            .pb(28.0)
            .child(
                col()
                    .w_full()
                    .gap(4.0)
                    .pb(8.0)
                    .child(heading(k, title))
                    .child(para(k, what))
                    .children(trouble.map(|t| {
                        text(t)
                            .key("trouble")
                            .role("status")
                            .font(theme::small())
                            .color(k.c.danger.fg)
                            .wrap()
                            .pt(6.0)
                    })),
            )
            .children(filling)
            .children(again)
            .child(grown)
            .children(by_month),
    ))
}

/// Uma lista com título; vazia, diz quando vai ter o que mostrar.
fn section(
    k: &Kit,
    key: &'static str,
    title: &'static str,
    empty: &'static str,
    rows: Vec<El>,
) -> El {
    let none = rows.is_empty();
    col()
        .key(key)
        .w_full()
        .pt(20.0)
        .gap(6.0)
        .child(
            text(title)
                .role("heading")
                .font(theme::strong())
                .color(k.c.text_base),
        )
        .children(none.then(|| {
            text(empty)
                .font(theme::small())
                .color(k.c.text_muted)
                .wrap()
        }))
        .children((!none).then(|| {
            col()
                .key("rows")
                .role("list")
                .label(title)
                .w_full()
                .children(
                    rows.into_iter()
                        .enumerate()
                        .map(|(i, r)| r.key(format!("r-{i}"))),
                )
        }))
}

/// O botão que abre o item na Limpeza. Só com ele na lista de agora.
fn go(s: &State, k: &Kit, id: &str, name: &str) -> Option<El> {
    let listed = matches!(s.flow, Flow::Pick) && s.visible().any(|i| i.id == id);
    listed.then(|| {
        let (what, id) = (s.lang.t("Ver na Limpeza", "See in Clean up"), id.to_owned());
        IconButton::new(&glyphs::CHEVRON_RIGHT)
            .variant(IconButtonVariant::GhostMuted)
            .label(format!("{what}: {name}"))
            .help(what)
            .on_press(move |s: &mut State, tx: &mut Tx| s.open_item(&id, tx))
            .build(k)
            .key("go")
    })
}

pub fn line(k: &Kit, name: &str, under: String, right: Option<String>) -> El {
    linked(k, name, under, right, None)
}
fn linked(k: &Kit, name: &str, under: String, right: Option<String>, go: Option<El>) -> El {
    col()
        .role("listitem")
        .w_full()
        .child(Divider::horizontal().build(k))
        .child(
            row()
                .w_full()
                .min_h(48.0)
                .py(6.0)
                .gap(14.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(name.to_owned())
                                .font(theme::body())
                                .color(k.c.text_base)
                                .truncate(),
                        )
                        .children((!under.is_empty()).then(|| {
                            text(under)
                                .font(theme::num(theme::small()))
                                .color(k.c.text_muted)
                                .wrap()
                        })),
                )
                .children(right.map(|r| {
                    text(r)
                        .font(theme::num(theme::strong()))
                        .color(k.c.text_base)
                }))
                .children(go),
        )
}
