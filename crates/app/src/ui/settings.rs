use super::{heading, scroller};
use crate::lang::Lang;
use crate::state::{Flow, State};
use crate::theme;
use rune::{ColorScheme, El, Tx, col, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Divider, IconButton, IconButtonVariant, Kit,
    SegmentedControl,
};
use std::path::PathBuf;

const DAYS: [u32; 4] = [15, 30, 60, 90];
const RELEASES: &str = "https://github.com/Marcus-Boni/faxina/releases";

pub fn view(s: &State, k: &Kit) -> El {
    let l = s.lang;
    let setting =
        |key: &'static str, name: &'static str, what: Option<&'static str>, control: El| {
            col()
                .key(key)
                .w_full()
                .child(
                    row()
                        .w_full()
                        .py(16.0)
                        .gap(24.0)
                        .center_y()
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(2.0)
                                .child(text(name).font(theme::strong()).color(k.c.text_base))
                                .children(what.map(|w| {
                                    text(w).font(theme::small()).color(k.c.text_muted).wrap()
                                })),
                        )
                        .child(control),
                )
                .child(Divider::horizontal().build(k))
        };
    let scheme = SegmentedControl::new(
        &[
            l.t("Sistema", "System"),
            l.t("Claro", "Light"),
            l.t("Escuro", "Dark"),
        ],
        Some(match s.scheme {
            ColorScheme::Light => 1,
            ColorScheme::Dark => 2,
            _ => 0,
        }),
    )
    .label(l.t("Tema", "Theme"))
    .fit()
    .on_pick(|s: &mut State, i, tx| {
        s.set_scheme(
            [ColorScheme::System, ColorScheme::Light, ColorScheme::Dark][i],
            tx,
        )
    })
    .build(k)
    .key("scheme");
    let lang = SegmentedControl::new(&["Português", "English"], Some((l == Lang::En) as usize))
        .label(l.t("Idioma", "Language"))
        .fit()
        .on_pick(|s: &mut State, i, _tx| s.set_lang([Lang::Pt, Lang::En][i]))
        .build(k)
        .key("lang");
    let days = SegmentedControl::new(
        &DAYS.map(|d| format!("{d} {}", l.t("dias", "days"))),
        DAYS.iter().position(|&d| d == s.stale_days),
    )
    .label(l.t("Projeto parado", "Idle project"))
    .fit()
    .on_pick(|s: &mut State, i, tx| s.set_days(DAYS[i], tx))
    .build(k)
    .key("days");
    let auto = s.roots.is_some().then(|| {
        row()
            .key("auto")
            .w_full()
            .gap(10.0)
            .center_y()
            .child(
                text(if s.roots().is_empty() {
                    l.t(
                        "Sem pastas, os projetos parados não são procurados.",
                        "With no folders, idle projects are not searched.",
                    )
                } else {
                    l.t("Lista escolhida por você.", "List chosen by you.")
                })
                .font(theme::small())
                .color(k.c.text_muted)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
            )
            .child(
                Button::new(l.t("Detectar sozinho", "Detect automatically"))
                    .variant(ButtonVariant::Ghost)
                    .control_size(ControlSize::Large)
                    .on_press(|s: &mut State, tx: &mut Tx| s.detect_roots(tx))
                    .build(k)
                    .key("detect"),
            )
    });
    let roots = folders(
        s,
        k,
        Folders {
            key: "roots",
            name: l.t("Pastas de projetos", "Project folders"),
            what: l.t(
                "Onde procurar node_modules, target e .venv de projetos parados.",
                "Where to look for node_modules, target and .venv in idle projects.",
            ),
            get: |s| s.roots().to_vec(),
            set: State::set_roots,
            each: None,
            note: auto,
            locked: false,
        },
    );
    let locked = matches!(s.flow, Flow::Cleaning(_));
    let wait = || {
        note(
            l.t(
                "Espere a limpeza terminar para mudar esta lista.",
                "Wait for the cleanup to finish to change this list.",
            ),
            k.c.text_muted,
        )
    };
    let limits = folders(
        s,
        k,
        Folders {
            key: "limits",
            name: l.t("Prazo por pasta", "Limit per folder"),
            what: l.t(
                "Dias parado para os projetos destas pastas, no lugar do que está em Projeto parado. Dentro de um projeto, uma pasta só pode aumentar o prazo dele inteiro.",
                "Idle days for projects in these folders, instead of what is set in Idle project. A folder inside a project can only raise the limit of the whole project.",
            ),
            get: |s| s.limits.iter().map(|x| x.0.clone()).collect(),
            set: State::set_limit_folders,
            each: Some(limit),
            note: if s.unsaved_limits {
                Some(not_saved(s, k))
            } else if locked {
                Some(wait())
            } else {
                let lost = s.limits.iter().any(|x| s.lost.contains(&x.0));
                lost.then(|| {
                    note(
                        l.t(
                            "Uma destas pastas não foi encontrada. Por segurança, o prazo dela vale para os projetos em volta, se for maior que o deles.",
                            "One of these folders was not found. To be safe, its limit applies to the projects around it, if longer than theirs.",
                        ),
                        k.c.text_muted,
                    )
                })
            },
            locked,
        },
    );
    let protected = folders(
        s,
        k,
        Folders {
            key: "protected",
            name: l.t("Pastas protegidas", "Protected folders"),
            what: l.t(
                "O Faxina não oferece limpar o que está dentro delas nem roda comandos que mexeriam ali. Não vale para a Lixeira e o Docker.",
                "Faxina never offers to clean what is inside them or runs commands that would touch them. Does not cover the Recycle Bin or Docker.",
            ),
            get: |s| s.protected.clone(),
            set: State::set_protected,
            each: None,
            note: if s.unsaved {
                Some(not_saved(s, k))
            } else {
                locked.then(wait)
            },
            locked,
        },
    );
    let records = Button::new(l.t("Abrir pasta", "Open folder"))
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Large)
        .on_press(|s: &mut State, tx: &mut Tx| {
            let Some(dir) = s.records() else { return };
            // Antes da primeira limpeza ela ainda não existe.
            let _ = std::fs::create_dir_all(&dir);
            if let Err(e) = tx.open_path(&dir) {
                eprintln!("registros: {e:?}");
            }
        })
        .build(k)
        .key("records");
    let versions = Button::new(l.t("Ver versões", "See versions"))
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Large)
        .on_press(|_: &mut State, tx: &mut Tx| {
            if let Err(e) = tx.open_url(RELEASES) {
                eprintln!("versões: {e:?}");
            }
        })
        .build(k)
        .key("versions");
    super::page("settings").child(scroller(
        k,
        "settings-list",
        col()
            .w_full()
            .max_w(776.0)
            .pb(28.0)
            .child(heading(k, l.t("Ajustes", "Settings")).pb(8.0))
            .child(setting("theme", l.t("Tema", "Theme"), None, scheme))
            .child(setting("language", l.t("Idioma", "Language"), None, lang))
            .child(setting(
                "days",
                l.t("Projeto parado", "Idle project"),
                Some(l.t(
                    "Tempo sem alteração para sugerir apagar as dependências de um projeto.",
                    "Time without changes before suggesting to delete a project's dependencies.",
                )),
                days,
            ))
            .child(roots)
            .child(Divider::horizontal().build(k))
            .child(limits)
            .child(Divider::horizontal().build(k))
            .child(protected)
            .child(Divider::horizontal().build(k))
            .child(setting(
                "log",
                l.t("Registros", "Records"),
                Some(l.t(
                    "O que cada limpeza apagou fica anotado só neste computador. Os 50 registros mais recentes são guardados; os totais ficam em Histórico.",
                    "What each cleanup deleted is written down on this computer only. The latest 50 records are kept; totals stay in History.",
                )),
                records,
            ))
            .child(setting(
                "version",
                concat!("Faxina ", env!("CARGO_PKG_VERSION")),
                Some(l.t(
                    "O Faxina não acessa a internet para procurar versões novas. O botão abre a página delas no navegador.",
                    "Faxina does not go online to look for new versions. The button opens their page in your browser.",
                )),
                versions,
            )),
    ))
}

fn note(what: &'static str, color: rune::Color) -> El {
    text(what)
        .key("note")
        .font(theme::small())
        .color(color)
        .wrap()
}

fn not_saved(s: &State, k: &Kit) -> El {
    let what = if s.unread_settings {
        s.lang.t(
            "Esta lista não foi gravada: os ajustes guardados não abriram. Feche e abra o Faxina.",
            "This list was not saved: your saved settings could not be opened. Close and open Faxina.",
        )
    } else {
        s.lang.t(
            "Não deu para gravar esta lista. Ela vale até você fechar o Faxina.",
            "This list could not be saved. It works until you close Faxina.",
        )
    };
    note(what, k.c.danger.fg)
}

/// O prazo de uma linha de "Prazo por pasta".
fn limit(s: &State, k: &Kit, i: usize) -> El {
    let (folder, days) = &s.limits[i];
    let l = s.lang;
    SegmentedControl::new(
        &DAYS.map(|d| d.to_string()),
        DAYS.iter().position(|d| d == days),
    )
    .label(format!(
        "{}: {}",
        l.t("Dias parado", "Idle days"),
        super::clean::shown(folder)
    ))
    .fit()
    .aria_disabled(matches!(s.flow, Flow::Cleaning(_)))
    .on_pick(move |s: &mut State, day, tx| {
        let mut v = s.limits.clone();
        if let Some(x) = v.get_mut(i) {
            x.1 = DAYS[day];
            s.set_limits(v, tx);
        }
    })
    .build(k)
    .key("limit")
}

struct Folders {
    key: &'static str,
    name: &'static str,
    what: &'static str,
    get: fn(&State) -> Vec<PathBuf>,
    set: fn(&mut State, Vec<PathBuf>, &mut Tx),
    /// O que cada linha tem entre a pasta e o botão de tirar.
    each: Option<fn(&State, &Kit, usize) -> El>,
    note: Option<El>,
    locked: bool,
}

/// Uma lista de pastas que a pessoa aumenta e diminui.
fn folders(s: &State, k: &Kit, f: Folders) -> El {
    let l = s.lang;
    let (get, set, locked) = (f.get, f.set, f.locked);
    col()
        .key(f.key)
        .w_full()
        .py(16.0)
        .gap(10.0)
        .child(
            row()
                .w_full()
                .gap(24.0)
                .center_y()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(f.name).font(theme::strong()).color(k.c.text_base))
                        .child(
                            text(f.what)
                                .font(theme::small())
                                .color(k.c.text_muted)
                                .wrap(),
                        ),
                )
                .child(
                    Button::new(l.t("Adicionar pasta", "Add folder"))
                        .variant(ButtonVariant::Outline)
                        .control_size(ControlSize::Large)
                        .disabled(locked)
                        .on_press(move |_s: &mut State, tx: &mut Tx| {
                            tx.open_folder(
                                rune::FileDialogOptions::default(),
                                move |s: &mut State, picked, tx| {
                                    if let Ok(Some(p)) = picked {
                                        let mut v = get(s);
                                        if !v.contains(&p) {
                                            v.push(p);
                                            set(s, v, tx);
                                        }
                                    }
                                },
                            );
                        })
                        .build(k)
                        .key("add"),
                ),
        )
        .children(f.note)
        .children(get(s).iter().enumerate().map(|(i, p)| {
            let shown = super::clean::shown(p);
            row()
                .key(format!("folder-{i}"))
                .w_full()
                .h(32.0)
                .gap(10.0)
                .center_y()
                .child(
                    text(shown.clone())
                        .font(theme::mono())
                        .color(k.c.text_muted)
                        .truncate_middle()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .children(
                    match f.key {
                        "protected" if s.lost.contains(p) => Some(l.t(
                            "Não encontrada, sem efeito por enquanto",
                            "Not found, no effect for now",
                        )),
                        "limits" if s.lost.contains(p) => Some(l.t("Não encontrada", "Not found")),
                        "limits" if s.stray.contains(p) => Some(l.t(
                            "Fora dos projetos, sem efeito",
                            "Outside projects, no effect",
                        )),
                        _ => None,
                    }
                    .map(|t| text(t).font(theme::small()).color(k.c.text_muted)),
                )
                .children(f.each.map(|each| each(s, k, i)))
                .child(
                    IconButton::new(k.glyph.close)
                        .variant(IconButtonVariant::GhostMuted)
                        .disabled(locked)
                        .label(format!(
                            "{}: {shown}",
                            l.t("Tirar da lista", "Remove from list")
                        ))
                        .on_press(move |s: &mut State, tx: &mut Tx| {
                            let mut v = get(s);
                            if i < v.len() {
                                v.remove(i);
                                set(s, v, tx);
                            }
                        })
                        .build(k)
                        .key("rm"),
                )
        }))
}
