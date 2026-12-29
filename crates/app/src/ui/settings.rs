use super::{heading, scroller};
use crate::lang::Lang;
use crate::state::{Draft, Flow, State, rule_name};
use crate::theme;
use crate::update::Latest;
use faxina_core::Size;
use rune::{ColorScheme, El, Tx, col, row, text};
use rune_kit::{
    Button, ButtonVariant, ControlSize, Divider, Field, IconButton, IconButtonVariant, Kit,
    SegmentedControl, Switch, TextInput,
};
use std::path::PathBuf;

pub const DAYS: [u32; 4] = [15, 30, 60, 90];

pub fn view(s: &State, k: &Kit) -> El {
    let l = s.lang;
    let setting = |key: &'static str, name: &'static str, what: Option<&str>, control: El| {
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
                                text(w.to_owned())
                                    .font(theme::small())
                                    .color(k.c.text_muted)
                                    .wrap()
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
    let none = s.roots().is_empty() && s.searched();
    let auto = auto.or_else(|| {
        none.then(|| {
            note(
                l.t(
                    "Nenhuma pasta encontrada automaticamente. Adicione a pasta onde ficam seus projetos. As que ficam no OneDrive ou em outra nuvem não entram.",
                    "No folder was found automatically. Add the folder where your projects are. Folders in OneDrive or another cloud are not included.",
                ),
                k.c.text_muted,
            )
        })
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
            remove: State::remove_root,
            each: None,
            note: auto,
            locked: false,
        },
    );
    let locked = matches!(s.flow, Flow::Cleaning(_));
    let wait = || wait(s, k);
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
            remove: State::remove_limit,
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
            remove: State::remove_protected,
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
        .on_press(open_records)
        .build(k)
        .key("records");
    let check = l.t(
        "Verificar atualizações ao abrir",
        "Check for updates at startup",
    );
    let updates = Switch::new(s.check_updates)
        .label(check)
        .hide_label()
        .on_toggle(|s: &mut State| {
            let enabled = !s.check_updates;
            if s.save("atualizacoes", &enabled) {
                s.check_updates = enabled;
            }
        })
        .build(k)
        .py(4.0)
        .key("check-updates");
    let versions = Button::new(l.t("Ver versões", "See versions"))
        .variant(ButtonVariant::Outline)
        .control_size(ControlSize::Large)
        .on_press(open_versions)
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
            .child(rules(s, k))
            .child(Divider::horizontal().build(k))
            .child(protected)
            .child(Divider::horizontal().build(k))
            .child(setting(
                "log",
                l.t("Registros", "Records"),
                Some(l.t(
                    "Os últimos 50 registros ficam neste computador. Se não for possível salvar tudo, o relatório avisa. Os totais ficam em Histórico.",
                    "The last 50 records stay on this computer. The report warns you if anything could not be saved. Totals stay in History.",
                )),
                records,
            ))
            .child(setting(
                "updates",
                check,
                Some(l.t(
                    "Consulta o GitHub uma vez ao abrir a janela. Não envia dados da análise nem baixa atualizações.",
                    "Checks GitHub once when the window opens. No scan data is sent and no updates are downloaded.",
                )),
                updates,
            ))
            .child(setting(
                "version",
                concat!("Faxina ", env!("CARGO_PKG_VERSION")),
                Some(&version(s)),
                versions,
            )),
    ))
}

/// Se esta é a versão mais nova e, se não for, como atualizar.
fn version(s: &State) -> String {
    let l = s.lang;
    let said = match &s.latest {
        _ if !s.check_updates => l.t(
            "A verificação está desligada.",
            "Update checks are turned off.",
        ),
        Latest::Unasked => l.t(
            "O Faxina vai verificar na próxima vez que abrir.",
            "Faxina will check the next time it opens.",
        ),
        Latest::Asking => l.t("Verificando…", "Checking…"),
        Latest::Installed => l.t(
            "Você tem a versão mais nova.",
            "You have the latest version.",
        ),
        Latest::Failed => l.t(
            "Não deu para verificar ao abrir. Confira a internet ou clique em Ver versões.",
            "Could not check at startup. Check your internet connection or click See versions.",
        ),
        Latest::Newer(release) => {
            return format!("{}. {}", release.label(l), how_to_update(l, installed()));
        }
    };
    said.to_owned()
}

fn how_to_update(l: Lang, installed: bool) -> &'static str {
    if installed {
        return l.t(
            "Para atualizar, baixe o instalador novo, feche o Faxina e abra o arquivo. Seus ajustes ficam.",
            "To update, download the new installer, close Faxina and open the file. Your settings stay.",
        );
    }
    // O ZIP cria uma pasta com o número da versão: o atalho antigo continua abrindo a velha.
    l.t(
        "Para atualizar, baixe o ZIP, feche o Faxina e abra o faxina.exe da pasta nova. Seus ajustes ficam.",
        "To update, download the ZIP, close Faxina and open faxina.exe from the new folder. Your settings stay.",
    )
}

/// O instalador deixa o desinstalador ao lado do programa. O ZIP, não.
fn installed() -> bool {
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| {
        std::env::current_exe().is_ok_and(|exe| exe.with_file_name("unins000.exe").exists())
    })
}

pub fn open_records(s: &mut State, tx: &mut Tx) {
    let Some(dir) = s.records() else { return };
    // Antes da primeira limpeza ela ainda não existe.
    let _ = std::fs::create_dir_all(&dir);
    if let Err(e) = tx.open_path(&dir) {
        eprintln!("registros: {e:?}");
    }
}

pub fn open_versions(_: &mut State, tx: &mut Tx) {
    if let Err(e) = tx.open_url(crate::update::RELEASES) {
        eprintln!("versões: {e:?}");
    }
}

fn note(what: &'static str, color: rune::Color) -> El {
    text(what)
        .key("note")
        .font(theme::small())
        .color(color)
        .wrap()
}

fn wait(s: &State, k: &Kit) -> El {
    note(
        s.lang.t(
            "Espere a limpeza terminar para mudar esta lista.",
            "Wait for the cleanup to finish to change this list.",
        ),
        k.c.text_muted,
    )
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

/// Dias que uma regra espera, na lista e no formulário.
fn rule_days(
    s: &State,
    k: &Kit,
    days: u32,
    label: String,
    pick: impl Fn(&mut State, u32, &mut Tx) + Clone + 'static,
) -> El {
    SegmentedControl::new(
        &DAYS.map(|d| d.to_string()),
        DAYS.iter().position(|&d| d == days),
    )
    .label(label)
    .fit()
    .aria_disabled(matches!(s.flow, Flow::Cleaning(_)))
    .on_pick(move |s: &mut State, i, tx| pick(s, DAYS[i], tx))
    .build(k)
    .key("rule-days")
}

/// "2 projetos, 1,2 GB": o que uma regra achou na lista de agora.
fn found(s: &State, r: &faxina_core::Rule) -> Option<String> {
    let l = s.lang;
    if s.analyzing.is_some() && !s.lost_settings {
        return Some(l.t("Procurando…", "Searching…").into());
    }
    let all = s.found_by(r)?;
    let n = match all.len() {
        0 => return Some(l.t("Nada para limpar agora", "Nothing to clean now").into()),
        1 => l.t("1 projeto", "1 project").to_owned(),
        n => format!("{n} {}", l.t("projetos", "projects")),
    };
    let exact = all.iter().all(|i| matches!(i.size, Size::Exact(_)));
    let most = if exact { "" } else { l.t("até ", "up to ") };
    let bytes = all.iter().map(|i| i.size.bytes()).sum();
    Some(format!("{n}, {most}{}", l.size(bytes)))
}

/// Regras da pessoa: a lista e a regra que está sendo escrita.
fn rules(s: &State, k: &Kit) -> El {
    let l = s.lang;
    let locked = matches!(s.flow, Flow::Cleaning(_));
    let draft = s.draft.rule();
    let say = |t: faxina_core::Text| l.text(&t).to_owned();
    let folder_wrong = draft.folder_trouble().map(say).or_else(|| {
        let twice = l.t(
            "Esta regra já está na lista.",
            "This rule is already listed.",
        );
        s.repeated(&draft).then(|| twice.to_owned())
    });
    let folder_wrong = folder_wrong.filter(|_| s.draft.tried);
    let beside_wrong = draft.beside_trouble().filter(|_| s.draft.tried).map(say);
    let field = |key: &'static str,
                 name: &'static str,
                 hint: &'static str,
                 wrong: Option<String>,
                 edit: fn(&mut Draft) -> &mut rune::TextEdit,
                 now: &rune::TextEdit| {
        let input = TextInput::new(now)
            .label(name)
            .placeholder(hint)
            .width(None)
            .invalid(wrong.is_some())
            .disabled(locked)
            .on_edit(move |s: &mut State| edit(&mut s.draft))
            .on_submit(|s: &mut State, tx: &mut Tx| s.add_rule(tx))
            .build(k)
            .key(key);
        Field::new()
            .label(name)
            .error_opt(wrong)
            .control(input)
            .build(k)
            .grow(1.0)
            .w(0.0)
            .min_w(0.0)
    };
    let form = col()
        .key("rule-form")
        .w_full()
        .gap(12.0)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .child(field(
                    "rule-folder",
                    l.t("Nome da pasta", "Folder name"),
                    "bin",
                    folder_wrong,
                    |d| &mut d.folder,
                    &s.draft.folder,
                ))
                .child(field(
                    "rule-beside",
                    l.t("Arquivo ao lado dela", "File next to it"),
                    "*.csproj",
                    beside_wrong,
                    |d| &mut d.beside,
                    &s.draft.beside,
                )),
        )
        .child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(
                    text(l.t("Dias parado", "Idle days"))
                        .font(theme::small())
                        .color(k.c.text_muted),
                )
                .child(rule_days(
                    s,
                    k,
                    s.draft.days,
                    l.t("Dias parado da regra nova", "Idle days of the new rule")
                        .into(),
                    |s, days, _| s.draft.days = days,
                ))
                .child(rune::spacer())
                .child(
                    Button::new(l.t("Adicionar regra", "Add rule"))
                        .variant(ButtonVariant::Outline)
                        .control_size(ControlSize::Large)
                        .disabled(locked)
                        .on_press(|s: &mut State, tx: &mut Tx| s.add_rule(tx))
                        .build(k)
                        .key("rules-add"),
                ),
        );
    let line = |(i, r): (usize, &faxina_core::Rule)| {
        let name = l.text(&rule_name(r)).to_owned();
        row()
            .key(format!("rule-{i}"))
            .w_full()
            .h(32.0)
            .gap(10.0)
            .center_y()
            .child(
                text(name.clone())
                    .font(theme::body())
                    .color(k.c.text_muted)
                    .truncate_middle()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .children(found(s, r).map(|t| {
                text(t)
                    .key("found")
                    .font(theme::num(theme::small()))
                    .color(k.c.text_muted)
            }))
            .child(rule_days(
                s,
                k,
                r.days,
                format!("{}: {name}", l.t("Dias parado", "Idle days")),
                move |s, days, tx| {
                    let mut v = s.rules.clone();
                    if let Some(r) = v.get_mut(i) {
                        r.days = days;
                        s.set_rules(v, tx);
                    }
                },
            ))
            .child(
                IconButton::new(k.glyph.close)
                    .variant(IconButtonVariant::GhostMuted)
                    .disabled(locked)
                    .label(format!(
                        "{}: {name}",
                        l.t("Tirar da lista", "Remove from list")
                    ))
                    .on_press(move |s: &mut State, tx: &mut Tx| s.remove_rule(i, tx))
                    .build(k)
                    .key("rm"),
            )
    };
    col()
        .key("rules")
        .w_full()
        .py(16.0)
        .gap(10.0)
        .child(
            col()
                .w_full()
                .gap(2.0)
                .child(
                    text(l.t("Regras suas", "Your rules"))
                        .font(theme::strong())
                        .color(k.c.text_base),
                )
                .child(
                    text(l.t(
                        "Pastas que só você sabe que são geradas. O Faxina procura dentro das pastas de projetos e só mostra o que o git ignora e está parado, tanto a pasta quanto o projeto. Nada disso vem marcado.",
                        "Folders only you know are generated. Faxina looks inside your project folders and only shows what git ignores and has been idle, both the folder and the project. None of it comes selected.",
                    ))
                    .font(theme::small())
                    .color(k.c.text_muted)
                    .wrap(),
                ),
        )
        .children(if s.unsaved_rules {
            Some(not_saved(s, k))
        } else {
            locked.then(|| wait(s, k))
        })
        .children(s.rules.iter().enumerate().map(line))
        .children(undo(s, k, "rules", locked))
        .child(form)
}

struct Folders {
    key: &'static str,
    name: &'static str,
    what: &'static str,
    get: fn(&State) -> Vec<PathBuf>,
    set: fn(&mut State, Vec<PathBuf>, &mut Tx),
    remove: fn(&mut State, usize, &mut Tx),
    /// O que cada linha tem entre a pasta e o botão de tirar.
    each: Option<fn(&State, &Kit, usize) -> El>,
    note: Option<El>,
    locked: bool,
}

/// O que acabou de sair da lista, com o caminho de volta. Da altura de uma linha: a tela não pula com o clique no X.
fn undo(s: &State, k: &Kit, list: &'static str, locked: bool) -> Option<El> {
    let l = s.lang;
    let was = s.removed.get(list)?;
    let said = format!(
        "{}: {}",
        l.t("Tirada da lista", "Removed from the list"),
        l.text(&was.what)
    );
    Some(
        row()
            .key(format!("{list}-removed"))
            .w_full()
            .h(32.0)
            .gap(10.0)
            .center_y()
            .child(
                text(said.clone())
                    .font(theme::small())
                    .color(k.c.text_muted)
                    .truncate_middle()
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(
                Button::new(l.t("Desfazer", "Undo"))
                    .variant(ButtonVariant::Ghost)
                    .disabled(locked)
                    .on_press(move |s: &mut State, tx: &mut Tx| s.undo_removal(list, tx))
                    .build(k)
                    .label(format!("{}. {said}", l.t("Desfazer", "Undo")))
                    .key(format!("{list}-undo")),
            ),
    )
}

/// Uma lista de pastas que a pessoa aumenta e diminui.
fn folders(s: &State, k: &Kit, f: Folders) -> El {
    let l = s.lang;
    let (get, set, remove, locked) = (f.get, f.set, f.remove, f.locked);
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
                        .key(format!("{}-add", f.key)),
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
                        .on_press(move |s: &mut State, tx: &mut Tx| remove(s, i, tx))
                        .build(k)
                        .key("rm"),
                )
        }))
        .children(undo(s, k, f.key, locked))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_installed_copy_is_told_to_use_the_installer() {
        assert!(how_to_update(Lang::Pt, true).contains("instalador"));
        assert!(!how_to_update(Lang::En, true).contains("ZIP"));
        assert!(how_to_update(Lang::En, false).contains("ZIP"));
    }
}
