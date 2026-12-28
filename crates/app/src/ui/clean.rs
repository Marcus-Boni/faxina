//! Escolher o que limpar.
use super::{disks, footer, risk, scroller};
use crate::icons;
use crate::memory::Change;
use crate::state::{Flow, GOALS, Order, Preset, Screen, State};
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
                .child(row().pt(6.0).child(
                    Button::new(l.t("Abrir Explorar", "Open Explore"))
                        .variant(ButtonVariant::Outline)
                        .control_size(ControlSize::Large)
                        .on_press(|s: &mut State| s.enter(Screen::Explore))
                        .build(k)
                        .key("open-explore"),
                ))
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
                .pb(8.0)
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
                }))
                .children(s.lost_settings.then(|| lost_settings(s, k))),
        )
        .child(scroller(
            k,
            "list",
            col()
                .w_full()
                .children(empty)
                .child(list)
                .children(hidden(s, k))
                .children(no_projects(s, k)),
        ))
        .child(bar(s, k))
}

fn lost_settings(s: &State, k: &Kit) -> El {
    let l = s.lang;
    let what = if s.unread_settings {
        l.t(
            r"Não deu para abrir os ajustes guardados: outro programa pode estar com o arquivo. Sem saber quais pastas você protegeu, o Faxina não limpa nada nem guarda mudanças em listas e grupos. Feche e abra o Faxina para tentar de novo. Se isto se repetir, mude o nome de prefs.json, em %APPDATA%\dev.faxina.app, e os ajustes recomeçam do zero.",
            r"Your saved settings could not be opened: another program may be holding the file. Without knowing which folders you protected, Faxina will not clean anything or save changes to lists and groups. Close and open Faxina to try again. If this keeps happening, rename prefs.json, in %APPDATA%\dev.faxina.app, and the settings start over.",
        )
    } else {
        l.t(
            "Os ajustes guardados não puderam ser lidos, e parte deles pode ter voltado ao padrão. Confira em Ajustes os prazos, as regras, as pastas de projetos e as protegidas e, em Exibir, os grupos ocultos. Até você confirmar, nada vem marcado e só entram projetos parados há 365 dias.",
            "Your saved settings could not be read, and some may be back to the default. Check the limits, rules, project folders and protected folders in Settings, and the hidden groups in View. Until you confirm, nothing comes selected and only projects idle for 365 days are offered.",
        )
    };
    row()
        .key("lost-settings")
        .w_full()
        .gap(16.0)
        .center_y()
        .child(
            text(what)
                .role("status")
                .font(theme::small())
                .color(k.c.danger.fg)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
        .children((!s.unread_settings).then(|| {
            Button::new(l.t("Já conferi", "I checked"))
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::Large)
                .on_press(|s: &mut State, tx: &mut rune::Tx| s.settings_checked(tx))
                .build(k)
                .key("checked")
        }))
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
        let what = format!(
            "{} {}",
            l.t(
                "Ocultos e fora da limpeza:",
                "Hidden and left out of the cleanup:"
            ),
            away.join(", ")
        );
        let all = Button::new(l.t("Mostrar todos", "Show all"))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Large)
            .on_press(|s: &mut State| s.show_all_groups())
            .build(k)
            .key("show-all");
        left_out(k, "hidden", what, all)
    })
}

/// Sem uma pasta onde procurar, o grupo dos projetos não aparece, e parece que não há nada neles.
fn no_projects(s: &State, k: &Kit) -> Option<El> {
    let l = s.lang;
    let none = s.searched() && s.roots().is_empty() && !s.hidden.contains(&Group::Projects);
    none.then(|| {
        let what = l.t(
            "Sem pastas de projetos: os projetos parados ficaram de fora.",
            "No project folders: idle projects were left out.",
        );
        let pick = Button::new(l.t("Escolher pasta", "Choose folder"))
            .variant(ButtonVariant::Ghost)
            .control_size(ControlSize::Large)
            .on_press(|s: &mut State, tx: &mut rune::Tx| {
                s.enter(Screen::Settings);
                tx.focus_when_shown_in("settings-list", "roots-add", tx.focus_visible());
            })
            .build(k)
            .key("pick-roots");
        left_out(k, "no-projects", what.into(), pick)
    })
}

/// Uma linha no fim da lista, com o que ficou fora dela e o botão que resolve.
fn left_out(k: &Kit, key: &'static str, what: String, act: El) -> El {
    row()
        .key(key)
        .w_full()
        .px(8.0)
        .pt(12.0)
        .pb(24.0)
        .gap(10.0)
        .center_y()
        .child(
            text(what)
                .font(theme::small())
                .color(k.c.text_muted)
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(act)
}

fn clear_search(s: &mut State, tx: &mut rune::Tx) {
    s.search = rune::TextEdit::default();
    tx.focus("search", tx.focus_visible());
}

/// Primeiro o que a lista mostra; embaixo, os dois jeitos de marcar de uma vez.
fn tools(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let l = s.lang;
    let find = l.t("Buscar na lista", "Search the list");
    let search = TextInput::new(&s.search)
        .placeholder(find)
        .label(find)
        .leading_icon(&glyphs::SEARCH)
        .width(None)
        // O campo usaria o Esc só para sair; primeiro ele limpa a busca, como fora do campo.
        .on_key_preview(|s: &mut State, e, tx| {
            let clear = e.key == rune::Key::Escape && !s.search.text.is_empty();
            if clear {
                clear_search(s, tx);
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
                .child(view),
        )
        .children((s.analyzing.is_some() || s.visible().next().is_some()).then(|| presets(s, k)))
}

/// Escolhas prontas e meta de espaço: marcam de uma vez, dentro da mesma trava de "marcar tudo".
fn presets(s: &State, k: &Kit) -> El {
    let l = s.lang;
    let busy = s.analyzing.is_some();
    let now = s.chosen_preset();
    let letter = s.volumes.first().map_or('C', |v| v.letter);
    let free = match l {
        crate::lang::Lang::Pt => format!("Liberar no {letter}:"),
        crate::lang::Lang::En => format!("Free up on {letter}:"),
    };
    let goals = GOALS.map(|b| format!("{} GB", b >> 30));
    let picked = s.goal.as_ref().map(|g| g.target);
    let title = |t: String| {
        text(t)
            .font(theme::small())
            .color(k.c.text_muted)
            .a11y_hidden()
    };
    let mut pick = SegmentedControl::new(
        &[
            l.t("Rápida", "Quick"),
            l.t("Igual à última", "Same as last"),
        ],
        now.and_then(|p| Preset::ALL.iter().position(|&x| x == p)),
    )
    .label(l.t("Marcar de uma vez", "Select at once"))
    .fit()
    // A seta do teclado só anda: trocar a seleção inteira pede Enter ou espaço.
    .no_focus_follows()
    .segment_key(0, "preset-0")
    .aria_disabled(busy || !matches!(s.flow, Flow::Pick))
    .on_pick(|s: &mut State, i, _tx| s.choose(Preset::ALL[i]));
    let last = s.memory.last();
    if !busy && s.preset(Preset::Quick).is_empty() {
        let why = l.t(
            "Nada na lista pode ser marcado assim agora.",
            "Nothing on the list can be selected this way now.",
        );
        pick = pick.segment_aria_disabled(0, true).help(0, why);
    }
    if !busy && s.preset(Preset::Last).is_empty() {
        let why = if last.is_none() {
            l.t(
                "Aparece depois da próxima limpeza.",
                "Available after your next cleanup.",
            )
        } else {
            l.t(
                "Nada da última limpeza pode ser marcado de uma vez agora.",
                "Nothing from the last cleanup can be selected at once now.",
            )
        };
        pick = pick.segment_aria_disabled(1, true).help(1, why);
    }
    let said = match now {
        _ if busy => l
            .t(
                "Dá para trocar a seleção quando a análise terminar.",
                "You can change the selection when the analysis finishes.",
            )
            .to_owned(),
        Some(Preset::Quick) => l
            .t(
                "Só o que é seguro apagar, sem nada para fechar antes.",
                "Only what is safe to delete, with nothing to close first.",
            )
            .to_owned(),
        Some(Preset::Last) => same_as_last(s),
        None if s.chosen().next().is_some() => {
            l.t("Escolhida por você.", "Picked by you.").to_owned()
        }
        None => String::new(),
    };
    // A meta e a escolha pronta nunca valem ao mesmo tempo: uma linha só diz como está a que vale.
    let status = goal(s, k, letter).unwrap_or_else(|| {
        row()
            .key("preset-status")
            .w_full()
            .min_h(28.0)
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
            .children(s.can_undo_choice().then(|| {
                Button::new(l.t("Desfazer", "Undo"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut State, tx: &mut rune::Tx| {
                        s.undo_choice();
                        tx.focus("preset-0", tx.focus_visible());
                    })
                    .build(k)
                    .label(l.t(
                        "Desfazer a troca da seleção",
                        "Undo the change of selection",
                    ))
                    .key("undo-preset")
            }))
    });
    col()
        .key("presets")
        .w_full()
        .gap(6.0)
        .child(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(title(l.t("Marcar:", "Select:").into()))
                .child(pick.build(k).key("preset"))
                .child(spacer())
                .child(title(free.clone()))
                .child(
                    SegmentedControl::new(&goals, GOALS.iter().position(|&b| Some(b) == picked))
                        .label(free)
                        .fit()
                        .aria_disabled(!s.can_aim())
                        .on_pick(|s: &mut State, i, _tx| s.aim(GOALS[i]))
                        .build(k)
                        .key("goal"),
                ),
        )
        .child(status)
}

/// Quantos itens da última limpeza voltaram marcados, e por que os outros não.
fn same_as_last(s: &State) -> String {
    let l = s.lang;
    let pt = l == crate::lang::Lang::Pt;
    let Some((day, ids)) = s.memory.last() else {
        return String::new();
    };
    let (day, r) = (l.day(day, &s.memory.today), s.returned());
    let head = if pt {
        format!("Da limpeza de {day}, {} de {} marcados.", r.on, ids.len())
    } else {
        format!(
            "From the {day} cleanup, {} of {} selected.",
            r.on,
            ids.len()
        )
    };
    let part = |n: usize, one: &'static str, many: &'static str| {
        (n > 0).then(|| format!("{n} {}", if n == 1 { one } else { many }))
    };
    let parts = [
        part(
            r.by_hand,
            l.t(
                "perde dados ou depende da sua decisão",
                "loses data or needs your decision",
            ),
            l.t(
                "perdem dados ou dependem da sua decisão",
                "lose data or need your decision",
            ),
        ),
        part(
            r.barred,
            l.t("está bloqueado ou oculto", "is blocked or hidden"),
            l.t("estão bloqueados ou ocultos", "are blocked or hidden"),
        ),
        part(
            r.gone,
            l.t("não apareceu desta vez", "did not show up this time"),
            l.t("não apareceram desta vez", "did not show up this time"),
        ),
    ];
    let left: Vec<String> = parts.into_iter().flatten().collect();
    if left.is_empty() {
        head
    } else {
        format!("{head} {}.", left.join(", "))
    }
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
                l.t(" O resto só entra se você marcar, porque perde dados ou depende da sua decisão.",
                    " The rest is up to you: it loses data or needs your decision.")
            };
            let closing = l.size(m.closing);
            let closing = match m.closing {
                0 => String::new(),
                _ if pt => format!(" Outros {closing} dependem de fechar programas abertos."),
                _ => format!(" Another {closing} needs open programs to be closed."),
            };
            short + &closing + rest
        }
    };
    Some(
        row()
            .key("goal-status")
            .w_full()
            .min_h(28.0)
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
    let under = l.text(it.blocked.as_ref().unwrap_or(&it.consequence));
    let under = if it.blocked.is_some() || it.close_first.is_empty() {
        under.to_owned()
    } else {
        format!("{} {under}", close_first(s, it))
    };
    let toggle_open = move |s: &mut State| {
        s.open = if s.open.as_deref() == Some(id3.as_str()) {
            None
        } else {
            Some(id3.clone())
        }
    };
    let ink = if can { k.c.text_base } else { k.c.text_muted };
    let title = text(name.clone()).font(theme::body()).color(ink).truncate();
    let what = text(under.clone())
        .font(theme::small())
        .color(k.c.text_muted);
    let (height, words) = if s.compact {
        // O que se perde continua na mesma linha; cortado, aparece inteiro ao parar o mouse e nos detalhes.
        let words = row().gap(10.0).center_y().child(title.max_w(260.0)).child(
            what.truncate()
                .help_when_truncated(under)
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
                    let limit = it.idle_limit.map_or(String::new(), |n| {
                        format!(" · {} {n}", l.t("prazo", "limit"))
                    });
                    let days = if it.group == Group::Unused {
                        l.t("dias sem mudanças", "days unchanged")
                    } else {
                        l.t("dias parado", "days idle")
                    };
                    text(format!("{d} {days}{limit}"))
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
        Size::Measuring => {
            let before = s.memory.before(&it.id).filter(|_| !s.compact);
            cell.child(
                col()
                    .gap(4.0)
                    .child(
                        row()
                            .w_full()
                            .justify_end()
                            .child(Skeleton::new().size(56.0, 12.0).build(k)),
                    )
                    .children(before.map(|b| {
                        row().w_full().justify_end().child(
                            text(format!("{} {}", l.t("era", "was"), l.size(b)))
                                .key("before")
                                .font(theme::num(theme::small()))
                                .color(k.c.text_muted),
                        )
                    })),
            )
        }
        Size::Exact(b) => {
            let grew = s.memory.change(it).filter(|c| c.grew && !s.compact);
            cell.child(
                col()
                    .child(row().w_full().justify_end().child(num(l.size(b))))
                    .children(
                        grew.map(|c| {
                            text(format!("+{}", l.size(c.by)))
                                .key("grew")
                                .font(theme::num(theme::small()))
                                .color(k.c.text_muted)
                                .label(change(s, &c))
                                .help(change(s, &c))
                        })
                        .map(|t| row().w_full().justify_end().child(t)),
                    ),
            )
        }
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

/// "Cresceu 2,3 GB desde 12 dez."
pub fn change(s: &State, c: &Change) -> String {
    let l = s.lang;
    let what = if c.grew {
        l.t("Cresceu", "Grew")
    } else {
        l.t("Diminuiu", "Shrank by")
    };
    let since = l.day(c.since, &s.memory.today);
    format!("{what} {} {} {since}.", l.size(c.by), l.t("desde", "since"))
}

fn close_first(s: &State, it: &Item) -> String {
    let before = s.lang.t("Feche antes:", "Close first:");
    format!("{before} {}.", it.close_first.join(", "))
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
    let mut lines: Vec<(String, Option<u64>)> = match &it.action {
        Action::Delete { paths } => paths.iter().map(|p| (shown(p), None)).collect(),
        Action::Command { exe, args } => vec![(command(exe, args), None)],
        Action::RecycleBin { .. } => vec![],
        // Quem vai tirar uma versão ou um emulador precisa saber qual pesa mais.
        Action::Guide(_) => {
            let mut all: Vec<_> = it.places.iter().collect();
            all.sort_by_key(|p| std::cmp::Reverse(p.bytes));
            let several = all.len() > 1;
            let line = |p: &faxina_core::Place| (shown(&p.path), several.then_some(p.bytes));
            all.into_iter().map(line).collect()
        }
    };
    let more = lines.split_off(lines.len().min(6));
    col().w_full().pl(42.0).pr(48.0).pb(14.0).gap(6.0)
        .children(it.blocked.as_ref().filter(|_| s.compact).map(|b| line(l.text(b).to_owned())))
        .children((s.compact || it.blocked.is_some()).then(|| line(l.text(&it.consequence).to_owned())))
        .children(s.memory.change(it).map(|c| line(change(s, &c))))
        .children(it.note.as_ref().map(|n| line(l.text(n).to_owned())))
        .children(if let Action::Guide(g) = &it.action { Some(line(l.text(g).to_owned())) } else { None })
        .children((it.logical > it.size.bytes() && it.size != Size::Measuring && it.size != Size::Unknown).then(|| line(if l == crate::lang::Lang::Pt {
            format!("O Explorer mostra {}, mas parte é compartilhada com outras pastas e não volta.", l.size(it.logical))
        } else { format!("Explorer shows {}, but part of it is shared with other folders and stays.", l.size(it.logical)) })))
        // O tamanho do arquivo não é o que volta, mas diz se vale o trabalho.
        .children((matches!(it.action, Action::Guide(_)) && it.size == Size::Unknown && it.logical > 0).then(|| line(if l == crate::lang::Lang::Pt {
            format!("O arquivo ocupa {}. Só volta a parte livre dentro dele.", l.size(it.logical))
        } else { format!("The file takes {}. Only the free part inside it comes back.", l.size(it.logical)) })))
        .children((s.compact && !it.close_first.is_empty()).then(|| line(close_first(s, it))))
        .children(lines.into_iter().enumerate().map(|(i, (p, bytes))| {
            row().key(format!("p-{i}")).w_full().gap(12.0)
                .child(text(p).font(theme::mono()).color(k.c.text_muted).truncate_middle().align(Align::Start).grow(1.0).min_w(0.0))
                .children(bytes.map(|b| text(l.size(b)).key("bytes").font(theme::num(theme::small())).color(k.c.text_muted)))
        }))
        .children((!more.is_empty()).then(|| {
            // Com o que ficou de fora, os tamanhos somam o total da linha.
            let bytes: Option<u64> = more.iter().map(|m| m.1).sum();
            let bytes = bytes.map_or(String::new(), |b| format!(" · {}", l.size(b)));
            line(format!("+ {}{bytes}", l.items(more.len())))
        }))
        .children(it.places.first().filter(|_| it.group == Group::Unused).map(|p| {
            let path = p.path.clone();
            row().w_full().pt(4.0).child(
                Button::new(l.t("Mostrar no Explorer", "Show in Explorer"))
                    .variant(ButtonVariant::Outline)
                    .control_size(ControlSize::Large)
                    .on_press(move |_: &mut State, tx: &mut rune::Tx| {
                        if let Err(e) = tx.reveal_path(&path) {
                            eprintln!("abrir pasta: {e}");
                        }
                    })
                    .build(k)
                    .key("reveal"),
            )
        }))
        .children(super::relocate::button(s, k, &it.id).map(|b| row().w_full().pt(4.0).child(b)))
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
    let summary = if n == 0 && !s.visible().any(State::selectable) {
        l.t("Nada marcado", "Nothing selected").to_owned()
    } else if n == 0 {
        l.t("Marque o que quer limpar", "Select what to clean")
            .to_owned()
    } else {
        let docker = s.docker_bytes();
        let windows = s.chosen_bytes() - docker;
        let mut t = l.items(n);
        if windows > 0 || docker == 0 {
            t += &format!(" · {} {}", l.t("até", "up to"), l.size(windows));
        }
        if docker > 0 {
            let stay = l.t("ficam no Docker", "stay in Docker");
            t += &format!(" · {} {} {stay}", l.t("até", "up to"), l.size(docker));
        }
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
