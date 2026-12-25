//! O que ocupa o disco, pasta por pasta. Só mostra; quem apaga é a tela de Limpeza.
use super::{heading, para};
use crate::icons;
use crate::state::State;
use crate::theme;
use faxina_core::disk::tree::Tree;
use rune::{El, GrowthSpec, ScrollSpec, Tx, col, el, icon, row, spacer, text};
use rune_kit::{
    Button, ButtonVariant, Callout, ControlSize, IconButton, IconButtonVariant, Kit, Progress,
    SegmentedControl, glyphs,
};
use std::path::PathBuf;

const ROW: f32 = 44.0;

pub fn view(s: &State, k: &Kit, dark: bool) -> El {
    let l = s.lang;
    let e = &s.explore;
    let names: Vec<String> = s.volumes.iter().map(|v| format!("{}:", v.letter)).collect();
    let picker = (names.len() > 1).then(|| {
        SegmentedControl::new(&names, Some(e.volume))
            .label(l.t("Disco", "Drive"))
            .fit()
            .on_pick(|s: &mut State, i, _tx| {
                if s.explore.scanning.is_none() && s.explore.volume != i {
                    s.explore = crate::state::Explore {
                        volume: i,
                        ..Default::default()
                    }
                }
            })
            .build(k)
            .key("volume")
    });
    let ntfs = s.volumes.get(e.volume).is_some_and(|v| v.ntfs);
    let head = row()
        .w_full()
        .gap(10.0)
        .center_y()
        .child(heading(
            k,
            l.t("O que ocupa o disco", "What takes up space"),
        ))
        .child(spacer())
        .children(picker)
        .children((e.tree.is_some() && e.scanning.is_none()).then(|| {
            Button::new(l.t("Varrer de novo", "Scan again"))
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::Large)
                .icon(&icons::REFRESH)
                .on_press(|s: &mut State| {
                    let t = s.explore.turbo;
                    s.scan(t)
                })
                .build(k)
                .key("rescan")
        }));
    let body = if e.scanning.is_some() {
        scanning(s, k)
    } else if let Some(t) = &e.tree {
        tree(s, k, dark, t)
    } else {
        start(s, k, ntfs)
    };
    super::page("explore")
        .px(28.0)
        .gap(18.0)
        .child(head)
        .child(body)
}

fn start(s: &State, k: &Kit, ntfs: bool) -> El {
    let l = s.lang;
    let option = |key: &'static str, ic, name: &'static str, what: &'static str, act: El| {
        row()
            .key(key)
            .w_full()
            .py(18.0)
            .gap(16.0)
            .center_y()
            .child(icon(ic, 20.0).color(k.c.text_muted))
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(2.0)
                    .child(text(name).font(theme::strong()).color(k.c.text_base))
                    .child(para(k, what)),
            )
            .child(act)
    };
    col().key("start").w_full().max_w(720.0)
        .children(s.explore.error.as_ref().map(|e| Callout::warning().title(l.text(e).to_owned()).build(k)))
        .children(ntfs.then(|| option("turbo", &icons::BOLT, l.t("Varredura turbo", "Turbo scan"),
            l.t("Lê o índice do disco de uma vez. O Windows pede permissão de administrador, usada só para ler.", "Reads the disk index at once. Windows asks for administrator permission, used only to read."),
            Button::new(l.t("Varrer com permissão", "Scan with permission")).skin(theme::primary(k)).control_size(ControlSize::ExtraLarge).icon(&icons::SHIELD)
                .on_press(|s: &mut State| s.scan(true)).build(k).key("go-turbo"))))
        .children(ntfs.then(|| rune_kit::Divider::horizontal().build(k)))
        .child(option("walk", &glyphs::FOLDER, l.t("Varredura comum", "Regular scan"),
            l.t("Abre pasta por pasta, sem permissão especial. Pode levar alguns minutos em um disco cheio.", "Opens folder by folder, with no special permission. May take a few minutes on a full disk."),
            Button::new(l.t("Varrer", "Scan")).variant(ButtonVariant::Outline).control_size(ControlSize::ExtraLarge).on_press(|s: &mut State| s.scan(false)).build(k).key("go-walk")))
}

fn scanning(s: &State, k: &Kit) -> El {
    let l = s.lang;
    let (files, bytes) = s.explore.seen;
    let label = l.t("Varrendo o disco", "Scanning the disk");
    col()
        .key("scanning")
        .w_full()
        .max_w(560.0)
        .py(24.0)
        .gap(14.0)
        .child(
            text(label)
                .role("status")
                .font(theme::strong())
                .color(k.c.text_base),
        )
        .child(
            Progress::new(None)
                .essential(true)
                .height(4.0)
                .color(k.c.bg_accent)
                .build(k)
                .label(label),
        )
        .child(
            text(format!(
                "{} {} · {}",
                l.count(files),
                l.t("arquivos", "files"),
                l.size(bytes)
            ))
            .font(theme::num(theme::body()))
            .color(k.c.text_muted),
        )
        .child(
            row().child(
                Button::new(l.t("Parar", "Stop"))
                    .variant(ButtonVariant::Outline)
                    .control_size(ControlSize::ExtraLarge)
                    .on_press(|s: &mut State| s.stop_scan())
                    .build(k)
                    .key("stop"),
            ),
        )
}

fn tree(s: &State, k: &Kit, dark: bool, t: &std::sync::Arc<Tree>) -> El {
    let l = s.lang;
    let e = &s.explore;
    let here = &t.folders[e.at as usize];
    let mut trail = vec![e.at];
    while let Some(p) = t.folders[*trail.last().unwrap() as usize].parent {
        trail.push(p);
    }
    trail.reverse();
    // Caminho longo: a raiz e os três últimos bastam para voltar.
    let hidden = trail.len().saturating_sub(4);
    let crumbs = trail
        .iter()
        .enumerate()
        .filter(|(i, _)| *i == 0 || *i > hidden)
        .flat_map(|(i, &id)| {
            let name = if id == 0 {
                super::clean::shown(&t.root)
            } else {
                t.folders[id as usize].name.to_string()
            };
            let last = id == e.at;
            let gap = (i > 0).then(|| {
                text(if hidden > 0 && i == hidden + 1 {
                    "…  /"
                } else {
                    "/"
                })
                .key(format!("sep-{i}"))
                .font(theme::body())
                .color(k.c.text_faint)
                .a11y_hidden()
            });
            let link = text(name.clone())
                .key(format!("c-{i}"))
                .font(if last { theme::strong() } else { theme::body() })
                .color(if last { k.c.text_base } else { k.c.text_muted })
                .truncate();
            gap.into_iter().chain([if last {
                link
            } else {
                link.role("button")
                    .focusable(true)
                    .label(name)
                    .px(4.0)
                    .py(2.0)
                    .radius(4.0)
                    .hover(k.c.hover)
                    .on_press(move |s: &mut State| s.explore.at = id)
            }])
        });
    let files = e.files;
    let count = if files {
        t.big.len()
    } else {
        here.children.len() + 1
    };
    let loose = here.physical.saturating_sub(
        here.children
            .iter()
            .map(|&c| t.folders[c as usize].physical)
            .sum(),
    );
    let list = col()
        .key(if files {
            "files".to_owned()
        } else {
            format!("at-{}", e.at)
        })
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .scroll(ScrollSpec::default())
        .child(col().w_full().growth(GrowthSpec::default()).virtual_rows(
            count,
            ROW,
            |_: &State, i| i.to_string().into(),
            move |s: &State, i| {
                let k = &s.kits[dark as usize];
                let Some(t) = &s.explore.tree else {
                    return row();
                };
                if files {
                    return file_row(s, k, t, i);
                }
                let here = &t.folders[s.explore.at as usize];
                match here.children.get(i) {
                    Some(&id) => {
                        let f = &t.folders[id as usize];
                        line(
                            s,
                            k,
                            Line {
                                name: f.name.to_string(),
                                under: None,
                                physical: f.physical,
                                logical: f.logical,
                                of: here.physical,
                                open: Some(id),
                                path: Some(t.path(id)),
                            },
                        )
                    }
                    None => line(
                        s,
                        k,
                        Line {
                            name: s
                                .lang
                                .t(
                                    "Arquivos soltos nesta pasta",
                                    "Files directly in this folder",
                                )
                                .into(),
                            under: None,
                            physical: loose,
                            logical: loose,
                            of: here.physical,
                            open: None,
                            path: None,
                        },
                    ),
                }
            },
        ));
    col()
        .key("tree")
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .gap(12.0)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(
                    SegmentedControl::new(
                        &[
                            l.t("Pastas", "Folders"),
                            l.t("Maiores arquivos", "Largest files"),
                        ],
                        Some(files as usize),
                    )
                    .label(l.t("Mostrar", "Show"))
                    .fit()
                    .on_pick(|s: &mut State, i, _tx| s.explore.files = i == 1)
                    .build(k)
                    .key("tab"),
                )
                .child(
                    row()
                        .key("crumbs")
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(4.0)
                        .center_y()
                        .children((!files).then_some(crumbs).into_iter().flatten()),
                )
                .child(
                    text(l.size(if files {
                        t.folders[0].physical
                    } else {
                        here.physical
                    }))
                    .font(theme::num(theme::strong()))
                    .color(k.c.text_base),
                ),
        )
        .child(k.scroll_bar(list))
        .children((t.unread > 0).then(|| {
            text(format!(
                "{} {}",
                l.count(t.unread),
                l.t(
                    "pastas não puderam ser lidas sem permissão e ficaram fora da conta.",
                    "folders could not be read without permission and are not counted."
                )
            ))
            .font(theme::small())
            .color(k.c.text_muted)
            .wrap()
            .pb(12.0)
        }))
}

struct Line {
    name: String,
    under: Option<String>,
    physical: u64,
    logical: u64,
    of: u64,
    open: Option<u32>,
    path: Option<PathBuf>,
}

fn line(s: &State, k: &Kit, x: Line) -> El {
    let l = s.lang;
    let share = (x.physical as f64 / x.of.max(1) as f64) as f32;
    let apparent = (x.logical > x.physical + x.physical / 10).then(|| {
        format!(
            "{} {}",
            l.size(x.logical),
            l.t("no Explorer", "in Explorer")
        )
    });
    let label = [
        Some(x.name.clone()),
        apparent.clone(),
        Some(l.size(x.physical)),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(", ");
    let mut r = row()
        .h(ROW)
        .w_full()
        .px(10.0)
        .gap(14.0)
        .center_y()
        .radius(8.0)
        .child(
            icon(
                if x.open.is_some() {
                    &glyphs::FOLDER
                } else {
                    &glyphs::FILE
                },
                16.0,
            )
            .color(k.c.text_muted),
        )
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(
                    text(x.name.clone())
                        .font(theme::body())
                        .color(k.c.text_base)
                        .truncate(),
                )
                .children(x.under.map(|u| {
                    text(u)
                        .font(theme::small())
                        .color(k.c.text_muted)
                        .truncate_middle()
                        .w_full()
                })),
        )
        .children(apparent.map(|t| {
            text(t)
                .font(theme::num(theme::small()))
                .color(k.c.text_muted)
        }))
        .child(
            row()
                .w(140.0)
                .h(6.0)
                .radius(3.0)
                .clip_rounded(3.0)
                .fill(theme::track(k))
                .a11y_hidden()
                .child(
                    el().h_full()
                        .w_frac(share.clamp(0.0, 1.0))
                        .fill(theme::used(k)),
                ),
        )
        .child(
            row().w(84.0).justify_end().child(
                text(l.size(x.physical))
                    .font(theme::num(theme::strong()))
                    .color(k.c.text_base),
            ),
        );
    r = match x.path {
        Some(p) => r.child(
            IconButton::new(&icons::REVEAL)
                .variant(IconButtonVariant::GhostMuted)
                .label(format!(
                    "{}: {}",
                    l.t("Mostrar no Explorer", "Show in Explorer"),
                    x.name
                ))
                .help(l.t("Mostrar no Explorer", "Show in Explorer"))
                .on_press(move |_s: &mut State, tx: &mut Tx| {
                    if let Err(e) = tx.reveal_path(&p) {
                        eprintln!("abrir pasta: {e}");
                    }
                })
                .build(k)
                .key("reveal"),
        ),
        None => r.child(el().size(24.0, 24.0)),
    };
    match x.open {
        Some(id) => r
            .role("button")
            .focusable(true)
            .label(label)
            .hover(k.c.hover)
            .on_press(move |s: &mut State| s.explore.at = id),
        None => r,
    }
}

fn file_row(s: &State, k: &Kit, t: &Tree, i: usize) -> El {
    let f = &t.big[i];
    let folder = t.path(f.folder);
    line(
        s,
        k,
        Line {
            name: f.name.to_string(),
            under: Some(super::clean::shown(&folder)),
            physical: f.physical,
            logical: f.logical,
            of: t.big[0].physical,
            open: None,
            path: Some(folder.join(&*f.name)),
        },
    )
}
