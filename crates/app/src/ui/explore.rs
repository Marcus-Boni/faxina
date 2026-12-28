//! O que ocupa o disco, pasta por pasta. Só mostra; quem apaga é a tela de Limpeza.
use super::{heading, para};
use crate::icons;
use crate::lang::Lang;
use crate::map::{self, Block, Map, Mark, Tile};
use crate::state::{Flow, ROW, Show, State, loose};
use crate::theme;
use faxina_core::disk::tree::{Mode, Tree};
use rune::{El, GrowthSpec, ScrollSpec, Tx, col, el, icon, row, spacer, text};
use rune_kit::{
    Button, ButtonVariant, Callout, ControlSize, IconButton, IconButtonVariant, Kit, Progress,
    SegmentedControl, TextInput, glyphs,
};
use std::path::PathBuf;

pub fn view(s: &State, k: &Kit) -> El {
    let l = s.lang;
    let e = &s.explore;
    let names: Vec<String> = s.volumes.iter().map(|v| format!("{}:", v.letter)).collect();
    let picker = (names.len() > 1).then(|| {
        let now = s.drive().map(|v| v.letter);
        SegmentedControl::new(&names, s.volumes.iter().position(|v| Some(v.letter) == now))
            .label(l.t("Disco", "Drive"))
            .fit()
            .aria_disabled(e.scanning.is_some())
            .on_pick(|s: &mut State, i, _tx| {
                if let Some(v) = s.volumes.get(i) {
                    s.pick_drive(v.letter)
                }
            })
            .build(k)
            .key("volume")
    });
    let ntfs = s.drive().is_some_and(|v| v.ntfs);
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
                .on_press(|s: &mut State, tx: &mut Tx| {
                    let t = s.explore.turbo;
                    s.scan(t, tx)
                })
                .build(k)
                .key("rescan")
        }));
    let body = if e.scanning.is_some() {
        scanning(s, k)
    } else if s.volumes.is_empty() {
        let message = if s.reading_drives {
            l.t("Procurando discos…", "Looking for drives…")
        } else {
            l.t(
                "Nenhum disco disponível. Abra Explorar de novo para tentar outra vez.",
                "No drives available. Reopen Explore to try again.",
            )
        };
        para(k, message).key("drive-status").role("status")
    } else if let Some(t) = &e.tree {
        tree(s, k, t)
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
        .children(trouble(s, k))
        .children(ntfs.then(|| option("turbo", &icons::BOLT, l.t("Varredura turbo", "Turbo scan"),
            l.t("Lê o índice do disco de uma vez. O Windows pede permissão de administrador, usada só para ler.", "Reads the disk index at once. Windows asks for administrator permission, used only to read."),
            Button::new(l.t("Varrer com permissão", "Scan with permission")).skin(theme::primary(k)).control_size(ControlSize::ExtraLarge).icon(&icons::SHIELD)
                .on_press(|s: &mut State, tx: &mut Tx| s.scan(true, tx)).build(k).key("go-turbo"))))
        .children(ntfs.then(|| rune_kit::Divider::horizontal().build(k)))
        .child(option("walk", &glyphs::FOLDER, l.t("Varredura comum", "Regular scan"),
            l.t("Abre pasta por pasta, sem permissão especial. Pode levar alguns minutos em um disco cheio.", "Opens folder by folder, with no special permission. May take a few minutes on a full disk."),
            Button::new(l.t("Varrer", "Scan")).variant(ButtonVariant::Outline).control_size(ControlSize::ExtraLarge).on_press(|s: &mut State, tx: &mut Tx| s.scan(false, tx)).build(k).key("go-walk")))
}

/// Por que a última varredura não veio.
fn trouble(s: &State, k: &Kit) -> Option<El> {
    let e = s.explore.error.as_ref()?;
    let said = s.lang.text(e).to_owned();
    Some(Callout::warning().title(said).build(k).key("scan-error"))
}

fn scanning(s: &State, k: &Kit) -> El {
    let l = s.lang;
    let (files, bytes) = s.explore.seen;
    let label = l.t("Varrendo o disco", "Scanning the disk");
    // O que a permissão não deixa ler fica de fora, por isso a barra não promete chegar ao fim.
    let used = s.drive().map_or(0, |v| v.total - v.free.min(v.total));
    let done = (bytes > 0 && used > 0).then(|| (bytes as f64 / used as f64).min(0.99) as f32);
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
            Progress::new(done)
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
                    .on_press(|s: &mut State, tx: &mut Tx| s.stop_scan(tx))
                    .build(k)
                    .key("stop"),
            ),
        )
}

fn tree(s: &State, k: &Kit, t: &std::sync::Arc<Tree>) -> El {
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
                    .min_w(24.0)
                    .px(4.0)
                    .py(2.0)
                    .radius(4.0)
                    .hover(k.c.hover)
                    .on_press(move |s: &mut State, tx: &mut Tx| s.open_folder(id, tx))
            }])
        });
    let files = s.show == Show::Files;
    let found = if files {
        matching(t, &e.find.text, e.only_loose())
    } else {
        vec![]
    };
    let filtered = files && !e.find.text.trim().is_empty();
    let total = if filtered {
        let bytes = found.iter().map(|&i| t.big[i].physical).sum();
        let n = match found.len() {
            1 => l.t("1 arquivo", "1 file").to_owned(),
            n => format!("{} {}", l.count(n as u64), l.t("arquivos", "files")),
        };
        format!("{n} · {}", l.size(bytes))
    } else if files {
        l.size(t.folders[0].physical)
    } else {
        l.size(here.physical)
    };
    let (loose_at, loose) = loose(t, e.at);
    let count = if files {
        found.len()
    } else {
        here.children.len() + (loose > 0) as usize
    };
    let empty = (count == 0).then(|| {
        para(
            k,
            if files {
                l.t(
                    "Nenhum arquivo grande com esse nome.",
                    "No large file with that name.",
                )
            } else {
                l.t("Esta pasta está vazia.", "This folder is empty.")
            },
        )
        .py(24.0)
    });
    let kit = k.clone();
    let list = col()
        .key(if files {
            // Outro filtro é outra lista, que começa do maior.
            format!("files-{}", e.find.text)
        } else {
            e.list()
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
                let k = &kit;
                let Some(t) = &s.explore.tree else {
                    return row();
                };
                if files {
                    return found.get(i).map_or(row(), |&i| file_row(s, k, t, i));
                }
                let here = &t.folders[s.explore.at as usize];
                let soft = loose > 0 && i == loose_at;
                let kid = i - (loose > 0 && i > loose_at) as usize;
                match here.children.get(kid).filter(|_| !soft) {
                    Some(&id) => {
                        let f = &t.folders[id as usize];
                        line(
                            s,
                            k,
                            Line {
                                name: f.name.to_string(),
                                under: None,
                                mark: mark_of(s, t, Tile::Folder(id), 0),
                                who: owner(s, t, Tile::Folder(id)),
                                physical: f.physical,
                                logical: f.logical,
                                of: here.physical,
                                open: Some(Tile::Folder(id)),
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
                            mark: mark_of(s, t, Tile::Loose, loose),
                            who: owner(s, t, Tile::Loose),
                            physical: loose,
                            logical: loose,
                            of: here.physical,
                            // Só entram na outra lista os maiores do disco: sem nenhum deles aqui, ela viria vazia.
                            open: (t.big.iter().any(|f| f.folder == s.explore.at))
                                .then_some(Tile::Loose),
                            path: Some(t.path(s.explore.at)),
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
        .children(trouble(s, k))
        .child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(
                    SegmentedControl::new(
                        &[
                            l.t("Pastas", "Folders"),
                            l.t("Mapa", "Map"),
                            l.t("Maiores arquivos", "Largest files"),
                        ],
                        Show::ALL.iter().position(|x| *x == s.show),
                    )
                    .segment_key(1, "tab-map")
                    .label(l.t("Mostrar", "Show"))
                    // Cada aba do tamanho do próprio texto: o caminho ao lado precisa do lugar.
                    .width(Some(260.0))
                    .on_pick(|s: &mut State, i, _tx| s.show = Show::ALL[i])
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
                        .children((!files).then_some(crumbs).into_iter().flatten())
                        .children(files.then(|| {
                            let name = l.t("Filtrar por nome ou pasta", "Filter by name or folder");
                            let find = TextInput::new(&e.find)
                                .placeholder(name)
                                .label(name)
                                .width(None)
                                // O campo usaria o Esc só para sair; primeiro ele limpa o filtro, como fora do campo.
                                .on_key_preview(|s: &mut State, e, tx| {
                                    let clear = e.key == rune::Key::Escape
                                        && !s.explore.find.text.is_empty();
                                    if clear {
                                        clear_find(s, tx);
                                    }
                                    clear
                                })
                                .on_edit(|s: &mut State| &mut s.explore.find);
                            let find = if e.find.text.is_empty() {
                                find
                            } else {
                                find.trailing(
                                    IconButton::new(k.glyph.close)
                                        .variant(IconButtonVariant::GhostMuted)
                                        .label(l.t("Limpar o filtro", "Clear the filter"))
                                        .on_press(clear_find)
                                        .build(k)
                                        .key("clear"),
                                )
                            };
                            find.build(k).key("find").max_w(280.0)
                        })),
                )
                .child(
                    text(total)
                        .key("total")
                        .font(theme::num(theme::strong()))
                        .color(k.c.text_base),
                ),
        )
        .children(empty)
        .child(match s.show {
            Show::Map => blocks(s, k, t),
            _ => k.scroll_bar(list),
        })
        .children(legend(s, k, t).map(|said| {
            let blue = e.marks.as_ref().and_then(|m| map::mark(t, m, e.at));
            let go = blue.is_some() && matches!(s.flow, Flow::Pick);
            row()
                .w_full()
                // A altura do botão, com ou sem ele: a lista e o mapa não mudam de tamanho de uma pasta para outra.
                .min_h(28.0)
                .gap(16.0)
                .center_y()
                .child(
                    text(said)
                        .key("legend")
                        .role("status")
                        .font(theme::small())
                        .color(k.c.text_muted)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .children(go.then(|| {
                    Button::new(l.t("Ver na Limpeza", "See in Clean up"))
                        .variant(ButtonVariant::Outline)
                        .control_size(ControlSize::Large)
                        .on_press(|s: &mut State, tx: &mut Tx| s.list_folder(tx))
                        .build(k)
                        .key("to-clean")
                }))
        }))
        .children((t.unread > 0).then(|| unread(s, k, t)))
        .pb(12.0)
}

/// O que ficou fora da conta e, se for por falta de permissão, o botão que resolve.
fn unread(s: &State, k: &Kit, t: &Tree) -> El {
    let l = s.lang;
    let walked = t.mode == Mode::Walk;
    let mut said = match (t.unread, walked) {
        (1, true) => l
            .t(
                "1 pasta não pôde ser lida sem permissão e ficou fora da conta.",
                "1 folder could not be read without permission and is not counted.",
            )
            .to_owned(),
        (n, true) => format!(
            "{} {}",
            l.count(n),
            l.t(
                "pastas não puderam ser lidas sem permissão e ficaram fora da conta.",
                "folders could not be read without permission and are not counted."
            )
        ),
        // A varredura com permissão lê o índice do disco: o que falta é registro estragado, não pasta fechada.
        (1, false) => l
            .t(
                "1 registro do disco não pôde ser lido e ficou fora da conta.",
                "1 disk record could not be read and is not counted.",
            )
            .to_owned(),
        (n, false) => format!(
            "{} {}",
            l.count(n),
            l.t(
                "registros do disco não puderam ser lidos e ficaram fora da conta.",
                "disk records could not be read and are not counted."
            )
        ),
    };
    let missing = s.explore.used.saturating_sub(t.folders[0].physical);
    if walked && !s.explore.old && missing >= 1 << 30 {
        let size = l.size(missing);
        said += &match l {
            Lang::Pt => format!(" Cerca de {size} em uso no disco não aparecem nesta varredura."),
            Lang::En => format!(" About {size} in use on the drive is missing from this scan."),
        };
    }
    let ntfs = s.drive().is_some_and(|v| v.ntfs);
    row()
        .key("unread")
        .w_full()
        .gap(16.0)
        .center_y()
        .child(
            text(said)
                .font(theme::small())
                .color(k.c.text_muted)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
        .children((walked && ntfs).then(|| {
            Button::new(l.t("Varrer com permissão", "Scan with permission"))
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::Large)
                .icon(&icons::SHIELD)
                .on_press(|s: &mut State, tx: &mut Tx| s.scan(true, tx))
                .build(k)
                .key("rescan-turbo")
        }))
}

/// Uma linha que diz o que o azul quer dizer nesta pasta, ou por que ainda não há azul.
fn legend(s: &State, k: &Kit, t: &Tree) -> Option<String> {
    let l = s.lang;
    let e = &s.explore;
    // Num tema de contraste, a cor é a que a pessoa escolheu no Windows.
    let blue = if k.is_increased_contrast() {
        l.t("destaque", "the highlight color")
    } else {
        l.t("azul", "blue")
    };
    let pt = l == Lang::Pt;
    if e.old {
        let said = l.t(
            "Esta varredura é de antes da última limpeza. Varra de novo para ver os tamanhos de agora.",
            "This scan is from before the last cleanup. Scan again to see current sizes.",
        );
        return Some(said.into());
    }
    if s.show == Show::Files {
        return None;
    }
    let Some(marks) = &e.marks else {
        return Some(match (s.analyzing.is_some(), pt) {
            (true, true) => {
                format!("O que dá para limpar aparece em {blue} quando a análise terminar.")
            }
            (true, false) => {
                format!("What can be cleaned shows in {blue} when the analysis finishes.")
            }
            // Fazendo a conta: a linha guarda o lugar da frase.
            _ if !s.items.is_empty() && !s.outdated() => String::new(),
            (_, true) => {
                format!("Analise de novo, em Limpeza, para ver em {blue} o que dá para limpar.")
            }
            _ => format!("Analyze again, in Clean up, to see in {blue} what can be cleaned."),
        });
    };
    Some(match map::mark(t, marks, e.at) {
        Some(m) if m.whole => l
            .t(
                "Esta pasta inteira está na lista da Limpeza.",
                "This whole folder is on the Clean up list.",
            )
            .into(),
        Some(m) if pt => format!(
            "Em {blue}, o que a Limpeza oferece: até {} nesta pasta. O que perde dados não é marcado.",
            l.size(m.bytes)
        ),
        Some(m) => format!(
            "In {blue}, what Clean up offers: up to {} in this folder. What loses data is not marked.",
            l.size(m.bytes)
        ),
        None if pt => format!(
            "Nada em {blue} aqui. O que perde dados ou está bloqueado aparece só em Limpeza."
        ),
        None => {
            format!("Nothing in {blue} here. What loses data or is blocked shows only in Clean up.")
        }
    })
}

/// "até 32,4 GB dá para limpar · Cache do Edge"
fn offer(s: &State, m: Mark, who: Option<String>) -> String {
    let l = s.lang;
    let (a, b) = (l.t("até", "up to"), l.t("dá para limpar", "can be cleaned"));
    let who = who.map(|w| format!(" · {w}")).unwrap_or_default();
    format!("{a} {} {b}{who}", l.size(m.bytes))
}

/// O nome do item da Limpeza que explica o azul de uma linha ou de um bloco, quando é um só.
fn owner(s: &State, t: &Tree, tile: Tile) -> Option<String> {
    let at = match tile {
        Tile::Folder(id) => id,
        Tile::Loose => s.explore.at,
        Tile::Rest => return None,
    };
    let id = map::owner(t, s.explore.marks.as_ref()?, &s.explore.why, at)?;
    let it = s.items.iter().find(|i| i.id == id)?;
    Some(s.lang.text(&it.name).to_owned())
}

/// O que a Limpeza oferece em uma linha ou em um bloco com `bytes` bytes.
fn mark_of(s: &State, t: &Tree, tile: Tile, bytes: u64) -> Option<Mark> {
    let marks = s.explore.marks.as_ref()?;
    match tile {
        Tile::Folder(id) => map::mark(t, marks, id).filter(|m| m.bytes > 0),
        // Destes só se sabe quando a pasta inteira sai.
        _ => map::mark(t, marks, s.explore.at)
            .filter(|m| m.whole)
            .map(|m| Mark { bytes, ..m }),
    }
}

/// A pasta aberta em blocos, cada um do tamanho do que ocupa.
fn blocks(s: &State, k: &Kit, t: &Tree) -> El {
    let l = s.lang;
    let area = s.map_area.get();
    let m = map::layout(t, s.explore.at, area);
    let label = format!(
        "{} {}",
        l.t("Mapa de", "Map of"),
        super::clean::shown(&t.path(s.explore.at))
    );
    let told = m.blocks.iter().any(|b| b.tile == Tile::Rest);
    let rest = m.rest.filter(|_| !told).map(|(n, bytes)| {
        let (n, size) = (n as u64, l.size(bytes));
        match (l, n) {
            (Lang::Pt, 1) => format!("Pequena demais para o mapa: 1 pasta, {size}."),
            (Lang::Pt, _) => format!(
                "Pequenas demais para o mapa: {} pastas, {size} ao todo.",
                l.count(n)
            ),
            (_, 1) => format!("Too small for the map: 1 folder, {size}."),
            _ => format!(
                "Too small for the map: {} folders, {size} in total.",
                l.count(n)
            ),
        }
    });
    let nothing = m.blocks.is_empty() && m.rest.is_none();
    let nothing = nothing.then(|| {
        l.t(
            "Nada aqui ocupa espaço no disco.",
            "Nothing here takes up disk space.",
        )
        .to_owned()
    });
    col()
        .grow(1.0)
        .min_h(0.0)
        .w_full()
        .gap(6.0)
        .child(
            col()
                .key("map")
                .grow(1.0)
                .min_h(0.0)
                .w_full()
                .role("group")
                .label(label)
                .focus_group()
                .focus_group_wrap(false)
                .focus_group_memory(true)
                .children(m.blocks.iter().map(|b| block(s, k, t, b, &m))),
        )
        // Sempre com a altura de uma linha: se ela mudasse o mapa de tamanho, o mapa poderia mudar a linha de volta.
        .child(
            text(rest.or(nothing).unwrap_or_default())
                .key("rest")
                .font(theme::small())
                .color(k.c.text_muted)
                .h(16.0),
        )
}

fn block(s: &State, k: &Kit, t: &Tree, b: &Block, m: &Map) -> El {
    let l = s.lang;
    let shown = m.shown;
    let ([x, y, w, h], area) = (b.at, s.map_area.get());
    let (wide, tall) = (w * area[0], h * area[1]);
    // "Mais N pastas" soma o que sai de cada uma.
    let inside = || {
        // Antes da conta: ela passa por todas as que não couberam, e cada bloco sem marca chega aqui.
        if b.tile != Tile::Rest {
            return None;
        }
        let left = &t.folders[s.explore.at as usize].children[shown..];
        let each = left
            .iter()
            .filter_map(|&c| mark_of(s, t, Tile::Folder(c), 0));
        let bytes = each.map(|m| m.bytes).sum();
        let whole = false;
        (bytes > 0).then_some(Mark { bytes, whole })
    };
    let mark = mark_of(s, t, b.tile, b.bytes).or_else(inside);
    let whole = mark.is_some_and(|m| m.whole);
    // Só contorno: não abre nada.
    let still = b.tile == Tile::Loose && !whole;
    let [fill, ink, soft, ring] = if whole {
        let ink = k.c.submit_fg;
        [k.c.bg_icon_button_contrast, ink, ink, ink]
    } else {
        [
            theme::track(k),
            k.c.text_base,
            k.c.text_muted,
            k.c.bg_accent,
        ]
    };
    let name = match b.tile {
        Tile::Folder(id) => t.folders[id as usize].name.to_string(),
        Tile::Loose => l
            .t(
                "Arquivos soltos nesta pasta",
                "Files directly in this folder",
            )
            .into(),
        Tile::Rest => match m.rest.unwrap_or_default().0 {
            1 => l.t("Mais 1 pasta", "1 more folder").into(),
            // Nenhuma tem tamanho para um bloco seu.
            n if m.shown == 0 => {
                format!("{} {}", l.count(n as u64), l.t("pastas", "folders"))
            }
            n if l == Lang::Pt => format!("Mais {} pastas", l.count(n as u64)),
            n => format!("{} more folders", l.count(n as u64)),
        },
    };
    let offer = mark.map(|m| offer(s, m, owner(s, t, b.tile)));
    let full = [Some(name.clone()), Some(l.size(b.bytes)), offer.clone()];
    let full = full.into_iter().flatten().collect::<Vec<_>>().join(", ");
    let line = |t: String, font, ink| text(t).font(font).color(ink).truncate().w_full();
    let part = mark.filter(|m| !m.whole).map(|m| {
        el().pin(Some(0.0), None, None, Some(0.0))
            .h(6.0)
            .w_frac((m.bytes as f64 / b.bytes.max(1) as f64) as f32)
            .min_w(4.0)
            .fill(k.c.bg_accent)
    });
    let e = col()
        .key(b.tile.key())
        .absolute_frac(x, y)
        .w_frac(w)
        .h_frac(h)
        // Sem texto, sem margem: ela daria a um bloco fino uma largura que ele não tem, para fora do mapa.
        .px(if wide >= 48.0 { 8.0 } else { 0.0 })
        .py(if tall >= 32.0 { 5.0 } else { 0.0 })
        .radius(4.0)
        .clip_rounded(4.0)
        .fill(if still { k.c.page } else { fill })
        // Da cor da página, faz o espaço entre os blocos.
        .border(
            1.0,
            if k.is_increased_contrast() {
                super::edge(k)
            } else if still {
                fill
            } else {
                k.c.page
            },
        )
        .label(full.clone())
        .help(full)
        .children((wide >= 48.0 && tall >= 32.0).then(|| line(name, theme::small(), ink)))
        .children(
            (wide >= 64.0 && tall >= 52.0)
                .then(|| line(l.size(b.bytes), theme::num(theme::strong()), ink)),
        )
        .children(
            offer
                .filter(|_| wide >= 150.0 && tall >= 78.0)
                .map(|t| line(t, theme::small(), soft)),
        )
        .children(part);
    let press = |e: El| {
        e.role("button")
            .focusable(true)
            .hover(theme::pointed(k, whole))
            .focus_ring(2.0, -3.0, ring)
    };
    match b.tile {
        Tile::Folder(id) => {
            press(e).on_press(move |s: &mut State, tx: &mut Tx| s.open_folder(id, tx))
        }
        Tile::Rest => press(e).on_press(move |s: &mut State, tx: &mut Tx| s.list_rest(shown, tx)),
        Tile::Loose => e.role("img"),
    }
}

fn clear_find(s: &mut State, tx: &mut Tx) {
    s.explore.find = rune::TextEdit::default();
    tx.focus("find", tx.focus_visible());
}

/// Quais dos maiores arquivos têm o texto no nome ou no caminho. `loose` = só os que estão direto nesta pasta.
pub fn matching(t: &Tree, find: &str, loose: bool) -> Vec<usize> {
    let find = find.trim().to_lowercase();
    let has = |i: &usize| {
        let f = &t.big[*i];
        if loose {
            return super::clean::shown(&t.path(f.folder)).to_lowercase() == find;
        }
        find.is_empty()
            || f.name.to_lowercase().contains(&find)
            || super::clean::shown(&t.path(f.folder))
                .to_lowercase()
                .contains(&find)
    };
    (0..t.big.len()).filter(has).collect()
}

struct Line {
    name: String,
    under: Option<String>,
    mark: Option<Mark>,
    /// O item da Limpeza por trás da marca.
    who: Option<String>,
    physical: u64,
    logical: u64,
    of: u64,
    open: Option<Tile>,
    path: Option<PathBuf>,
}

fn line(s: &State, k: &Kit, x: Line) -> El {
    let l = s.lang;
    let share = |b: u64| (b as f64 / x.of.max(1) as f64).clamp(0.0, 1.0) as f32;
    let blue = x.mark.map_or(0, |m| m.bytes);
    let offer = x.mark.map(|m| offer(s, m, x.who));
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
        offer.clone(),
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
                if matches!(x.open, Some(Tile::Folder(_))) {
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
                .children(
                    x.under
                        .map(|u| text(u).truncate_middle())
                        .or_else(|| {
                            // O nome do item vem por último: é o que pode ser cortado.
                            offer.map(|o| text(o).truncate())
                        })
                        .map(|u| u.font(theme::small()).color(k.c.text_muted).w_full()),
                ),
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
                .border(1.0, super::edge(k))
                .a11y_hidden()
                .child(
                    el().h_full()
                        .w_frac(share(x.physical - blue.min(x.physical)))
                        .fill(theme::used(k)),
                )
                .child(el().h_full().w_frac(share(blue)).fill(k.c.bg_accent)),
        )
        .child(
            row().w(84.0).justify_end().child(
                text(l.size(x.physical))
                    .font(theme::num(theme::strong()))
                    .color(k.c.text_base),
            ),
        );
    if let Some(p) = x.path {
        let act = |ic, key: &'static str, what: &'static str| {
            (
                IconButton::new(ic)
                    .variant(IconButtonVariant::GhostMuted)
                    .label(format!("{what}: {}", x.name))
                    .help(what),
                key,
            )
        };
        let (copy, copy_key) = act(&glyphs::COPY, "copy", l.t("Copiar caminho", "Copy path"));
        let (show, show_key) = act(
            &icons::REVEAL,
            "reveal",
            l.t("Mostrar no Explorer", "Show in Explorer"),
        );
        let full = super::clean::shown(&p);
        r = r
            .child(
                copy.on_press(move |s: &mut State, tx: &mut Tx| {
                    tx.copy(full.clone());
                    let said = s.lang.t("Caminho copiado", "Path copied");
                    tx.announce(said, rune::LiveRegion::Polite);
                })
                .build(k)
                .key(copy_key),
            )
            .child(
                show.on_press(move |_s: &mut State, tx: &mut Tx| {
                    if let Err(e) = tx.reveal_path(&p) {
                        eprintln!("abrir pasta: {e}");
                    }
                })
                .build(k)
                .key(show_key),
            );
    }
    match x.open {
        Some(what) => r
            .role("button")
            .focusable(true)
            .label(label)
            .hover(k.c.hover)
            // Para dentro: a lista corta o que passa da borda dela.
            .focus_ring(2.0, -2.0, k.c.bg_accent)
            .on_press(move |s: &mut State, tx: &mut Tx| match what {
                Tile::Folder(id) => s.open_folder(id, tx),
                _ => s.list_loose(tx),
            }),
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
            mark: None,
            who: None,
            physical: f.physical,
            logical: f.logical,
            of: t.big[0].physical,
            open: None,
            path: Some(folder.join(&*f.name)),
        },
    )
}
