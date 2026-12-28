use crate::lang::Lang;
use crate::record::Record;
use crate::scenes;
use crate::state::{Flow, Screen, Show, State, loose, no_effect};
use crate::ui::{actions, explore::matching, matching as acts, on_key, view};
use faxina_core::{AnalyzeEvent, CleanEvent, Group, Plan, Risk, Size, StepResult, Text};
use rune::prefs::Prefs;
use rune::{Color, Env, Key, KeyEvent, Mods, Runtime};

fn state() -> State {
    State::new(Prefs::memory(), Lang::Pt)
}
/// Uma pasta vazia só deste teste.
fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("faxina-app-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}
fn show(scene: fn(&mut State), size: (f32, f32), dark: bool) -> Runtime<State> {
    let mut s = state();
    scene(&mut s);
    let mut rt = Runtime::new(s, view, size, Env::new(dark, 1.0)).strict_keys(true);
    rt.on_key = Some(on_key);
    rt.frame(0.0);
    rt.settle_all();
    rt
}

#[test]
fn every_scene_is_accessible_and_fits() {
    let check = |name: &str, scene: fn(&mut State), size| {
        let rt = show(scene, size, true);
        let issues = rt.a11y_audit();
        let mut bad: Vec<_> = issues.iter().map(|i| format!("{name}: {i:?}")).collect();
        let twice = rt.duplicate_keys();
        bad.extend(
            twice
                .iter()
                .map(|k| format!("{name}: chave repetida {k:?}")),
        );
        // RollingText relata 4 pontos por dentro, sem efeito na tela.
        let over = rt.overflow_warnings();
        let over = over.iter().map(|w| format!("{name}: {w:?}"));
        bad.extend(over.filter(|w| !w.contains("/lg-")));
        bad
    };
    let mut bad = std::thread::scope(|t| {
        let all = scenes::ALL.chunks(8).map(|some| {
            t.spawn(move || {
                let sizes = [(860.0, 480.0), (1080.0, 660.0)];
                let each = some.iter().flat_map(|x| sizes.map(|size| (x, size)));
                each.flat_map(|((name, scene), size)| check(name, *scene, size))
                    .collect::<Vec<_>>()
            })
        });
        let all: Vec<_> = all.collect();
        all.into_iter()
            .flat_map(|x| x.join().unwrap())
            .collect::<Vec<_>>()
    });
    bad.sort();
    bad.dedup();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn only_safe_items_start_selected_and_blocked_ones_cannot_be_chosen() {
    let mut s = state();
    scenes::results(&mut s);
    assert!(
        s.checked.contains("temp") && !s.checked.contains("p1") && !s.checked.contains("claude")
    );
    for id in ["docker", "avd"] {
        s.toggle(id);
        assert!(!s.checked.contains(id));
    }
}

#[test]
fn select_all_never_picks_what_loses_data() {
    let mut s = state();
    scenes::results(&mut s);
    s.checked.clear();
    let mut model = s.items.iter().find(|i| i.id == "temp").unwrap().clone();
    model.id = "model".into();
    model.by_hand = true;
    s.items.push(model);
    for g in [faxina_core::Group::System, faxina_core::Group::Ai] {
        s.toggle_group(g);
    }
    assert!(
        s.checked.contains("temp")
            && !s.checked.contains("lixeira")
            && !s.checked.contains("claude")
            && !s.checked.contains("model")
    );
}

#[test]
fn a_choice_survives_the_item_being_measured() {
    let mut s = state();
    scenes::results(&mut s);
    s.toggle("temp");
    let mut it = s.items.iter().find(|i| i.id == "temp").unwrap().clone();
    it.size = Size::Exact(1);
    s.on_analyze(AnalyzeEvent::Item(Box::new(it)));
    assert!(!s.checked.contains("temp"));
    assert_eq!(s.items.iter().filter(|i| i.id == "temp").count(), 1);
}

#[test]
fn docker_space_is_not_promised_to_windows() {
    let mut s = state();
    scenes::results(&mut s);
    let d = s.items.iter_mut().find(|i| i.id == "docker").unwrap();
    d.blocked = None;
    d.size = Size::UpTo(9 << 30);
    let before = s.gain_on('C');
    s.toggle("docker");
    assert_eq!(s.gain_on('C'), before);
    assert_eq!(s.gain_on('D'), 0);
}

#[test]
fn deleting_needs_the_confirmation_and_escape_backs_out() {
    let mut rt = show(scenes::review, (1080.0, 740.0), true);
    // Nunca `clean()` aqui: é `approved` que decide se há o que limpar.
    assert!(rt.state.approved().is_none() && matches!(rt.state.flow, Flow::Review(_)));
    rt.click("delete");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.confirm);
    rt.settle_all();
    rt.key(KeyEvent::from(Key::Escape));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.confirm && matches!(rt.state.flow, Flow::Review(_)));
    // A confirmação vale uma vez, e só para a simulação que está na tela.
    rt.state.confirm = true;
    assert!(rt.state.approved().is_some());
    assert!(rt.state.approved().is_none());
    rt.state.confirm = true;
    assert!(rt.state.approved().is_none() && !rt.state.confirm);
}

#[test]
fn closing_waits_for_the_cleanup_to_stop() {
    let mut s = state();
    scenes::review(&mut s);
    assert!(s.can_close());
    scenes::cleaning(&mut s);
    assert!(!s.can_close() && s.close_when_done);
    let Flow::Cleaning(r) = &s.flow else { panic!() };
    assert!(r.stopping);
}

#[test]
fn space_freed_on_one_disk_is_not_credited_to_another() {
    let mut s = state();
    scenes::two_disks(&mut s);
    let Flow::Cleaning(r) = &mut s.flow else {
        panic!()
    };
    let project = r.steps.iter().position(|x| x.disk == Some('D')).unwrap();
    let c = r.on('C');
    // Vale o que a simulação garantiu, não o tamanho da pasta.
    r.steps[project].gain = 900;
    assert_eq!(r.on('D'), (0, 900));
    r.results[project] = Some(faxina_core::StepResult {
        freed: 700,
        ..Default::default()
    });
    assert_eq!((r.on('D'), r.on('C')), ((700, 0), c));
}

/// A linha não sai de baixo do cursor; a ordem por tamanho vem no fim, se ninguém escolheu nada ainda.
#[test]
fn rows_stay_put_while_measuring() {
    let order = |s: &State| s.items.iter().map(|i| i.id.clone()).collect::<Vec<_>>();
    for touched in [false, true] {
        let mut s = state();
        scenes::results(&mut s);
        let before = order(&s);
        if touched {
            s.toggle("temp");
        }
        let mut npm = s.items.iter().find(|i| i.id == "npm").unwrap().clone();
        npm.size = Size::Exact(1 << 40);
        s.on_analyze(AnalyzeEvent::Item(Box::new(npm)));
        assert_eq!(order(&s), before);
        s.on_analyzed(true);
        assert_eq!(order(&s) == before, touched);
    }
}

/// Quem fecha o programa não pode ter de voltar à lista e simular tudo outra vez.
#[test]
fn a_closed_program_can_be_checked_again() {
    let has = |rt: &Runtime<State>, t: &str| format!("{:?}", rt.elements()).contains(t);
    let size = (1080.0, 1400.0);
    // A linha diz o que fechar sem esconder o que se perde, nas duas listas.
    for compact in [false, true] {
        let mut s = state();
        scenes::results(&mut s);
        s.compact = compact;
        let mut rt = Runtime::new(s, view, size, Env::new(true, 1.0));
        rt.frame(0.0);
        rt.settle_all();
        assert!(has(
            &rt,
            "Feche antes: Microsoft Edge. Sites abrem mais devagar"
        ));
    }

    let rt = show(scenes::docker_review, size, true);
    assert!(!has(&rt, "Conferir de novo") && !rt.state.can_recheck());
    let mut rt = show(scenes::open_program, size, true);
    assert!(has(&rt, "Conferir de novo") && !has(&rt, "Ainda há programa aberto"));
    // Confere o que foi simulado, mesmo que a escolha tenha mudado depois.
    rt.state.checked.clear();
    press(&mut rt, Key::Command('r'), false);
    let sent: Vec<_> = rt.state.sent.iter().map(|i| &*i.id).collect();
    assert_eq!(sent, ["edge"]);
    assert!(rt.state.rechecked && has(&rt, "Ainda há programa aberto"));

    // Fechado: a simulação e a lista param de pedir.
    let Flow::Review(plan) = &rt.state.flow else {
        panic!()
    };
    let mut plan = plan.clone();
    plan.steps[0].item.close_first.clear();
    plan.steps[0].waits = false;
    rt.update(|s, _| s.reviewed(plan));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    assert!(!has(&rt, "Conferir de novo") && !has(&rt, "Ainda há programa aberto"));
    let edge = rt.state.items.iter().find(|i| i.id == "edge").unwrap();
    assert!(edge.close_first.is_empty());

    // Com a confirmação aberta, nada troca o plano por baixo dela.
    let mut s = state();
    scenes::open_program(&mut s);
    s.confirm = true;
    s.recheck();
    assert!(!s.rechecked);
}

/// O que o Docker solta não volta para o Windows: "Apagar 0 B" e um visto com 0 B pareciam defeito.
#[test]
fn docker_says_where_the_space_goes() {
    let has = |rt: &Runtime<State>, t: &str| format!("{:?}", rt.elements()).contains(t);
    let size = (1080.0, 900.0);
    let list = show(scenes::docker, size, true);
    assert!(has(&list, "1 item · até 14,1 GB ficam no Docker"));
    let mut rt = show(scenes::docker_review, size, true);
    assert!(has(&rt, "Limpar o Docker") && !has(&rt, "Apagar 0 B"));
    rt.state.confirm = true;
    rt.update(|_, _| {});
    rt.frame(1.0 / 60.0);
    assert!(has(&rt, "Limpar o Docker?"));
    let done = show(scenes::docker_done, size, true);
    assert!(has(&done, "O Docker soltou 9,2 GB"));

    // Com outro item junto, o botão diz quanto volta ao Windows, sem somar o Docker.
    let both = |s: &mut State| {
        scenes::docker(s);
        s.toggle("npm");
    };
    let rt = show(both, size, true);
    assert!(has(
        &rt,
        "2 itens · até 1,6 GB · até 14,1 GB ficam no Docker"
    ));
    let mut s = state();
    both(&mut s);
    assert_eq!(s.chosen_bytes() - s.docker_bytes(), s.gain_on('C'));
}

#[test]
fn a_rough_time_has_no_exact_days() {
    let said = |d| Lang::Pt.about(d);
    assert_eq!(said(0), "menos de um dia");
    assert_eq!(said(1), "cerca de 1 dia");
    assert_eq!(
        [said(13), said(14)],
        ["cerca de 13 dias", "cerca de 2 semanas"]
    );
    assert_eq!(
        [said(59), said(60)],
        ["cerca de 8 semanas", "cerca de 2 meses"]
    );
}

/// A análise leva minutos em um disco cheio: até lá, a lista já diz o que ocupava mais da última vez.
#[test]
fn the_last_size_shows_while_measuring() {
    let mut s = state();
    assert_eq!(s.memory.before("npm"), None);
    scenes::remembered(&mut s);
    let shown = format!("era {}", s.lang.size(s.memory.before("npm").unwrap()));
    let says = |name| {
        let rt = show(scene(name), (1080.0, 1600.0), true);
        format!("{:?}", rt.elements()).contains(&shown)
    };
    assert!(says("analisando-de-novo"), "{shown}");
    // Na primeira análise não há o que lembrar.
    assert!(!says("analisando") && !says("limpeza"));
}

#[test]
fn what_is_measured_can_be_simulated_before_the_rest() {
    let mut s = state();
    scenes::results(&mut s);
    for i in &mut s.items {
        if i.id != "temp" {
            i.size = Size::Measuring;
        }
    }
    assert!(s.measuring() > 0 && s.can_simulate());
    s.toggle("temp");
    assert!(!s.can_simulate());
}

/// Ninguém confirma um caminho que não pôde ver.
#[test]
fn every_path_can_be_seen_before_confirming() {
    let mut rt = show(scenes::long_review, (1080.0, 740.0), true);
    for step in 0..2 {
        let more = format!("more-{step}");
        let mut clicks = 0;
        while rt.find(&more).is_some() {
            rt.wheel(640.0, 400.0, -1e6);
            rt.settle_all();
            rt.click(&more);
            rt.settle_all();
            clicks += 1;
            assert!(clicks < 5);
        }
        assert_eq!(clicks, 2);
        assert!(rt.state.unfolded[&step] >= 250);
    }
}

#[test]
fn progress_adds_up_once_per_step() {
    let mut s = state();
    scenes::cleaning(&mut s);
    let Flow::Cleaning(r) = &s.flow else { panic!() };
    let before = r.freed;
    s.on_clean(CleanEvent::Freed {
        index: 3,
        bytes: 500,
    });
    s.on_clean(CleanEvent::Finished {
        index: 3,
        result: Box::new(faxina_core::StepResult {
            freed: 700,
            ..Default::default()
        }),
    });
    let Flow::Cleaning(r) = &s.flow else { panic!() };
    assert_eq!((r.freed, r.current_freed), (before + 700, 0));
}

/// Trocar "projeto parado" não pode desfazer o que a pessoa já marcou no resto da lista.
#[test]
fn changing_project_settings_keeps_the_other_choices() {
    let mut s = state();
    scenes::results(&mut s);
    let of = |s: &State, projects: bool| {
        let ids = s
            .items
            .iter()
            .filter(|i| (i.group == faxina_core::Group::Projects) == projects);
        ids.map(|i| i.id.clone()).collect::<Vec<_>>()
    };
    let (project, other) = (of(&s, true).remove(0), of(&s, false));
    if !s.checked.contains(&project) {
        s.toggle(&project);
    }
    let before: Vec<bool> = other.iter().map(|id| s.checked.contains(id)).collect();
    s.forget(false);
    assert!(of(&s, true).is_empty() && of(&s, false) == other);
    assert!(!s.checked.contains(&project));
    let after: Vec<bool> = other.iter().map(|id| s.checked.contains(id)).collect();
    assert!(after == before && before.contains(&true));
}

#[test]
fn the_report_says_what_was_left_and_offers_only_that() {
    let mut s = state();
    scenes::done(&mut s);
    let Flow::Done(r, _) = &s.flow else { panic!() };
    let said = s.shortfall(r).unwrap();
    assert_eq!(said, "1 item falhou, 12 arquivos ficaram.");
    let left: Vec<&str> = s.unfinished(r).iter().map(|i| i.id.as_str()).collect();
    assert_eq!(left, [&*s.asked[0].id, &*s.asked[1].id]);

    let mut r = r.clone();
    r.steps.truncate(3);
    assert_eq!(s.unfinished(&r).len(), s.asked.len() - 1);
    assert!(s.shortfall(&r).unwrap().contains("não cheg"));
    for x in &mut r.steps {
        (x.error, x.skipped_total) = (None, 0);
    }
    s.asked.truncate(3);
    assert!(s.shortfall(&r).is_none() && s.unfinished(&r).is_empty());
}

/// Uma falha interna no meio da limpeza não pode prender a tela nem esconder o que já saiu.
#[test]
fn a_crash_while_cleaning_becomes_a_report() {
    let mut s = state();
    scenes::cleaning(&mut s);
    s.asked = s.chosen().cloned().collect();
    let mut now = s.volumes.clone();
    now[0].free += 5 << 30;
    let r = s.broken(&now);
    assert_eq!(r.steps.len(), 4);
    assert!(r.steps[..3].iter().all(|x| x.error.is_none()));
    assert!(r.steps[3].error.is_some() && r.steps[3].freed > 0);
    assert_eq!(r.disks[0].after - r.disks[0].before, 5 << 30);
    assert_eq!(s.unfinished(&r).len(), s.asked.len() - 3);
    assert!(matches!(s.flow, Flow::Pick) && s.can_close());
}

#[test]
fn the_report_keeps_the_measured_drives_when_explore_finds_different_ones() {
    let mut rt = show(scenes::cleaning, crate::ui::SMALLEST, true);
    let report = faxina_core::Report {
        disks: rt
            .state
            .volumes
            .iter()
            .map(|v| faxina_core::DiskChange {
                letter: v.letter,
                before: v.free,
                after: v.free + (1 << 30),
            })
            .collect(),
        ..Default::default()
    };
    rt.update(move |s, tx| s.finish(report, tx));
    rt.frame(0.0);
    rt.settle_all();
    let bars = |rt: &Runtime<State>| {
        rt.elements()
            .into_iter()
            .filter(|e| e.key.as_deref() == Some("disk-bar"))
            .filter_map(|e| e.label)
            .collect::<Vec<_>>()
    };
    let before = bars(&rt);
    assert_eq!(before.len(), 2);
    assert!(before[0].contains("1,0 GB de volta, 27,5 GB livres antes"));
    press(&mut rt, Key::Command('2'), false);
    rt.update(|s, _| {
        let mut replaced = s.volumes[0].clone();
        replaced.total *= 2;
        replaced.free = 0;
        s.drives(vec![replaced]);
    });
    press(&mut rt, Key::Command('1'), false);
    assert_eq!(bars(&rt), before);
}

#[test]
fn record_warnings_keep_the_results_and_only_offer_existing_files() {
    use crate::record::Status;
    let mut rt = show(scenes::done, crate::ui::SMALLEST, true);
    assert!(spoken(&rt, "record-warning").is_empty());
    assert_eq!(spoken(&rt, "record"), "Abrir registro");
    for (status, lang, message, button) in [
        (Status::Missing, Lang::Pt, "Registro não salvo", ""),
        (
            Status::Partial("parcial.txt".into()),
            Lang::En,
            "Incomplete record",
            "Open record",
        ),
    ] {
        rt.update(move |s, _| {
            s.lang = lang;
            s.record = status;
        });
        rt.frame(0.0);
        rt.settle_all();
        assert!(spoken(&rt, "record-warning").starts_with(message));
        assert_eq!(spoken(&rt, "record"), button);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("r-0"))
        );
        let Flow::Done(report, _) = &rt.state.flow else {
            panic!()
        };
        assert_eq!(rt.state.unfinished(report).len(), 2);
    }
}

#[test]
fn every_cleanup_leaves_a_record() {
    let dir = std::env::temp_dir().join(format!("faxina-registro-{}", std::process::id()));
    let mut s = state();
    scenes::review(&mut s);
    let Flow::Review(plan) = &s.flow else {
        panic!()
    };
    let mut r = Record::start(&dir, Lang::Pt, plan).unwrap();
    // O plano já está no disco antes de qualquer resultado.
    let text = std::fs::read_to_string(&r.path).unwrap();
    let lines = || plan.steps.iter().flat_map(|p| &p.lines);
    assert!(lines().count() > 0 && lines().all(|l| text.contains(&l.what)));
    assert!(!text.contains("Fim da limpeza"));

    scenes::done(&mut s);
    let Flow::Done(report, _) = &s.flow else {
        panic!()
    };
    report.steps.iter().for_each(|x| r.step(x));
    let crate::record::Status::Complete(path) = r.end(report) else {
        panic!()
    };
    let text = std::fs::read_to_string(&path).unwrap();
    for part in ["chroma.exe", "bun.exe", "uv está em uso", "Fim da limpeza"] {
        assert!(text.contains(part), "{part}");
    }

    std::fs::write(dir.join("minhas-notas.txt"), "x").unwrap();
    for n in 0..60 {
        std::fs::write(dir.join(format!("limpeza-2020-01-01-{n:06}-0.txt")), "x").unwrap();
    }
    let last = Record::start(
        &dir,
        Lang::Pt,
        &Plan {
            steps: vec![],
            estimate: 0,
        },
    )
    .unwrap();
    let left = std::fs::read_dir(&dir).unwrap().count();
    assert!(left == 51 && path.exists() && last.path.exists());
    drop(last);
    std::fs::remove_dir_all(&dir).unwrap();
}

fn focus(rt: &Runtime<State>) -> String {
    let mut all = rt.elements().into_iter();
    all.find(|e| e.focused)
        .and_then(|e| e.key)
        .unwrap_or_default()
}
fn press(rt: &mut Runtime<State>, key: Key, alt: bool) {
    let mods = Mods { alt, ..Mods::NONE };
    rt.key(KeyEvent { key, mods });
    rt.frame(1.0 / 60.0);
    rt.settle_all();
}

#[test]
fn folders_can_be_walked_with_the_keyboard() {
    let mut rt = show(scenes::tree, (1080.0, 660.0), true);
    // Sobe de Users para a raiz: o foco volta para Users, a primeira linha.
    press(&mut rt, Key::Backspace, false);
    assert_eq!(rt.state.explore.at, 0);
    assert_eq!(focus(&rt), "0");
    // Já na raiz, não acontece nada.
    press(&mut rt, Key::Backspace, false);
    assert_eq!(rt.state.explore.at, 0);
    rt.update(|s, tx| s.open_folder(2, tx));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    press(&mut rt, Key::Left, true);
    // Program Files, os arquivos soltos e então Windows.
    assert_eq!(rt.state.explore.at, 0);
    assert_eq!(focus(&rt), "3");
    press(&mut rt, Key::Enter, false);
    assert_eq!(rt.state.explore.at, 2);
}

/// Tirar no X e desfazer deixa a lista e o que está gravado como antes: mesma ordem, mesmos dias, e a detecção ligada.
#[test]
fn removing_from_a_settings_list_can_be_undone() {
    let mut rt = show(scenes::settings, (1080.0, 2400.0), true);
    let rule = |folder: &str, days| faxina_core::Rule {
        folder: folder.into(),
        beside: "*.xyz".into(),
        days,
    };
    let rules = vec![rule("um", 60), rule("dois", 15)];
    let limits = vec![(r"C:\a".into(), 15), (r"C:\b".into(), 60)];
    let folders: Vec<std::path::PathBuf> = vec![r"C:\p".into(), r"C:\q".into()];
    rt.state.detected = folders.clone();
    let (r, l, f) = (rules.clone(), limits.clone(), folders.clone());
    rt.update(move |s, tx| {
        s.set_rules(r, tx);
        s.set_limits(l, tx);
        s.set_protected(f, tx);
    });
    let saved = |s: &State| {
        (
            s.prefs.get::<Vec<(String, String, u32)>>("regras"),
            s.prefs.get::<Vec<(String, u32)>>("prazos"),
            s.prefs.get::<Vec<String>>("protegidas"),
            s.prefs.get::<Vec<String>>("pastas"),
        )
    };
    let before = saved(&rt.state);
    assert!(before.0.is_some() && before.3.is_none());
    rt.update(|s, tx| {
        s.remove_rule(0, tx);
        s.remove_limit(0, tx);
        s.remove_protected(0, tx);
        s.remove_root(0, tx);
    });
    rt.settle_all();
    let s = &rt.state;
    assert_eq!(
        (s.rules.len(), s.limits.len(), s.protected.len()),
        (1, 1, 1)
    );
    assert!(s.roots.as_ref().is_some_and(|v| v.len() == 1));
    assert_ne!(saved(s), before);
    for list in ["rules", "limits", "protected", "roots"] {
        rt.click(&format!("{list}-undo"));
        rt.settle_all();
        assert_eq!(focus(&rt), format!("{list}-add"));
    }
    let s = &rt.state;
    assert!(s.rules == rules && s.limits == limits && s.protected == folders);
    // No automático de novo, e não numa lista escolhida igual à de antes.
    assert!(s.roots.is_none() && s.removed.is_empty());
    assert_eq!(saved(s), before);
}

/// O desfazer devolve a lista inteira: não pode sobrar depois de outra mudança nela, nem ao sair de Ajustes.
#[test]
fn an_undo_in_settings_does_not_outlive_its_list() {
    let mut rt = show(scenes::settings, (1080.0, 2400.0), true);
    let folders = |all: &[&str]| all.iter().map(|&p| p.into()).collect::<Vec<_>>();
    let three = folders(&[r"C:\a", r"C:\b", r"C:\c"]);
    rt.update(move |s, tx| s.set_protected(three, tx));
    // A última linha some e leva o foco junto: ele vai para o desfazer.
    rt.update(|s, tx| s.remove_protected(2, tx));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    assert_eq!(focus(&rt), "protected-undo");
    let add = folders(&[r"C:\a", r"C:\d"]);
    rt.update(move |s, tx| s.set_protected(add, tx));
    assert!(rt.state.removed.is_empty());
    rt.update(|s, tx| s.remove_protected(0, tx));
    // Durante uma limpeza a lista não muda, e o desfazer continua lá para depois.
    let flow = std::mem::replace(&mut rt.state.flow, Flow::Pick);
    scenes::cleaning(&mut rt.state);
    rt.update(|s, tx| {
        s.undo_removal("protected", tx);
        s.remove_protected(0, tx);
    });
    assert_eq!(rt.state.protected, folders(&[r"C:\d"]));
    rt.state.flow = flow;
    rt.state.enter(Screen::Settings);
    assert!(rt.state.removed.contains_key("protected"));
    rt.state.enter(Screen::Clean);
    assert!(rt.state.removed.is_empty());
}

#[test]
fn loose_files_open_the_list_of_what_is_directly_in_the_folder() {
    let mut rt = show(scenes::tree, (1080.0, 660.0), true);
    rt.update(|s, tx| s.open_folder(0, tx));
    rt.frame(1.0);
    rt.settle_all();
    // Users, Program Files e os arquivos soltos.
    rt.click("2");
    rt.frame(1.0);
    rt.settle_all();
    let total = |rt: &Runtime<State>| {
        let mut all = rt.elements().into_iter();
        let total = all.find(|e| e.key.as_deref() == Some("total")).unwrap();
        total.text.unwrap()
    };
    assert_eq!(rt.state.show, Show::Files);
    assert_eq!(rt.state.explore.find.text, r"C:\");
    assert_eq!(focus(&rt), "input");
    assert!(total(&rt).starts_with("1 arquivo · "), "{}", total(&rt));
    // Varrer o mesmo disco mantém o filtro. Em outro, este caminho não existe e a lista viria vazia.
    rt.state.explore.letter = 'C';
    for (letter, find) in [('C', r"C:\"), ('D', "")] {
        let tree = rt.state.explore.tree.clone();
        rt.update(move |s, tx| {
            s.start_scan(letter, false, Default::default());
            s.explore.tree = tree;
            s.scanned(tx);
        });
        assert_eq!(rt.state.explore.find.text, find);
    }
    rt.state.explore.find = rune::TextEdit::new(r"C:\");
    // O mesmo texto escrito pela pessoa filtra como sempre, com as subpastas.
    rt.state.explore.loose = None;
    rt.frame(1.0);
    assert!(total(&rt).starts_with("2 arquivos · "), "{}", total(&rt));
    // Uma pasta sem nenhum dos maiores arquivos não leva a uma lista vazia.
    let mut rt = show(scenes::tree, (1080.0, 660.0), true);
    let t = rt.state.explore.tree.as_ref().unwrap();
    let at = (0..t.folders.len() as u32)
        .find(|&i| loose(t, i).1 > 0 && !t.big.iter().any(|f| f.folder == i));
    let row = loose(t, at.unwrap()).0.to_string();
    rt.state.explore.at = at.unwrap();
    rt.frame(1.0);
    rt.settle_all();
    rt.click(&row);
    assert_eq!(rt.state.show, Show::Folders);
}

#[test]
fn the_file_filter_answers_to_the_same_keys_as_the_list_search() {
    let mut rt = show(scenes::tree, (1080.0, 660.0), true);
    let typed = |rt: &Runtime<State>| rt.state.explore.find.text.clone();
    rt.state.explore.find = rune::TextEdit::new("hiber");
    // Em Pastas o filtro não está na tela: as teclas não mexem nele.
    press(&mut rt, Key::Escape, false);
    press(&mut rt, Key::Command('f'), false);
    assert_eq!(typed(&rt), "hiber");
    assert_ne!(focus(&rt), "input");
    rt.state.show = Show::Files;
    rt.frame(1.0);
    press(&mut rt, Key::Escape, false);
    assert_eq!(typed(&rt), "");
    press(&mut rt, Key::Command('f'), false);
    assert_eq!(focus(&rt), "input");
    // A primeira letra faz aparecer o botão de limpar, e o Esc o tira: o campo não perde o foco em nenhum dos dois.
    press(&mut rt, Key::Text("h".into()), false);
    press(&mut rt, Key::Text("i".into()), false);
    assert_eq!((typed(&rt).as_str(), &*focus(&rt)), ("hi", "input"));
    press(&mut rt, Key::Escape, false);
    assert_eq!((typed(&rt).as_str(), &*focus(&rt)), ("", "input"));
    rt.state.explore.find = rune::TextEdit::new("hiber");
    rt.frame(1.0);
    rt.click("clear");
    assert_eq!(typed(&rt), "");
    // Com uma simulação aberta na Limpeza, o Esc daqui não a descarta.
    scenes::review(&mut rt.state);
    (rt.state.screen, rt.state.show) = (Screen::Explore, Show::Files);
    rt.state.explore.find = rune::TextEdit::new("hiber");
    rt.frame(1.0);
    // No campo, o primeiro limpa e o segundo sai dele. Fora do campo, quem responde é a tela.
    for _ in 0..2 {
        press(&mut rt, Key::Escape, false);
        assert!(typed(&rt).is_empty() && matches!(rt.state.flow, Flow::Review(_)));
    }
    assert_ne!(focus(&rt), "input");
    rt.state.explore.find = rune::TextEdit::new("hiber");
    rt.frame(1.0);
    for _ in 0..2 {
        press(&mut rt, Key::Escape, false);
        assert!(typed(&rt).is_empty() && matches!(rt.state.flow, Flow::Review(_)));
    }
}

/// Quem vai tirar um emulador vê primeiro o que mais pesa. Com um caminho só, o tamanho já está na linha.
#[test]
fn guides_show_the_size_of_each_place() {
    let mut rt = show(scenes::results, (1080.0, 900.0), true);
    let mut sizes = |id: &str| {
        rt.update(|s, tx| s.open_item(id, tx));
        rt.frame(1.0);
        rt.settle_all();
        let all = rt.elements().into_iter();
        let all = all.filter(|e| e.key.as_deref() == Some("bytes"));
        all.filter_map(|e| e.text.clone()).collect::<Vec<_>>()
    };
    assert_eq!(sizes("avd"), ["4,1 GB", "2,4 GB"]);
    assert!(sizes("unused:roaming:editor-antigo").is_empty());
    // Só seis cabem: a última linha diz quanto somam as outras, para a conta fechar com o total.
    let avd = rt.state.items.iter_mut().find(|i| i.id == "avd").unwrap();
    let small = faxina_core::Place {
        bytes: 1 << 30,
        ..avd.places[0].clone()
    };
    avd.places.extend(vec![small; 6]);
    rt.update(|s, tx| s.open_item("avd", tx));
    rt.frame(1.0);
    rt.settle_all();
    let mut all = rt.elements().into_iter().filter_map(|e| e.text);
    assert!(all.any(|t| t == "+ 2 itens · 2,0 GB"));
}

#[test]
fn backspace_edits_the_filter_instead_of_leaving_the_folder() {
    let mut rt = show(scenes::tree, (1080.0, 660.0), true);
    rt.state.show = Show::Files;
    rt.state.explore.find = rune::TextEdit::new("hiberx");
    rt.update(|_, tx| tx.focus("find", true));
    rt.frame(1.0 / 60.0);
    press(&mut rt, Key::Backspace, false);
    assert_eq!(rt.state.explore.find.text, "hiber");
    // A lista troca a cada letra, e o campo continua com o foco.
    press(&mut rt, Key::Backspace, false);
    assert_eq!(rt.state.explore.find.text, "hibe");
    assert_eq!(rt.state.explore.at, 1);
}

#[test]
fn loose_files_are_placed_by_size_and_large_files_are_found_by_name_or_folder() {
    let mut s = state();
    scenes::tree(&mut s);
    let t = s.explore.tree.as_ref().unwrap();
    assert_eq!((loose(t, 0).0, loose(t, 1).0), (2, 1));
    assert_eq!(matching(t, " HIBER ", false), [1]);
    assert_eq!(matching(t, "appdata", false), [0]);
    assert_eq!(matching(t, "", false), [0, 1]);
    assert!(matching(t, "xyz", false).is_empty());
}

#[test]
fn each_disk_keeps_its_scan_until_it_is_gone() {
    let mut s = state();
    scenes::tree(&mut s);
    let both = s.volumes.clone();
    s.explore.letter = 'C';
    s.drives(both.clone());
    assert!(s.explore.tree.is_some());
    s.pick_drive('D');
    assert!(s.explore.tree.is_none() && s.drive().unwrap().letter == 'D');
    // Um disco novo na frente não troca o escolhido.
    let mut more = both.clone();
    more.insert(
        0,
        faxina_core::Volume {
            letter: 'B',
            ..both[1].clone()
        },
    );
    s.drives(more);
    assert_eq!(s.drive().unwrap().letter, 'D');
    s.pick_drive('C');
    assert!(s.explore.tree.is_some() && s.explore.at == 1);
    // Durante uma varredura o disco não muda.
    s.explore.scanning = Some(Default::default());
    s.pick_drive('D');
    assert_eq!(s.drive().unwrap().letter, 'C');
    s.explore.scanning = None;
    s.drives(both[1..].to_vec());
    assert!(s.explore.tree.is_none() && s.drive().unwrap().letter == 'D');
}

#[test]
fn focus_follows_the_stages() {
    let mut rt = show(scenes::review, (1080.0, 740.0), true);
    press(&mut rt, Key::Escape, false);
    assert!(matches!(rt.state.flow, Flow::Pick));
    assert_eq!(focus(&rt), "simulate");
}

/// A tela informa o próprio tamanho já dividido pelo zoom. Sem desfazer isso, ela pula entre dois tamanhos.
#[test]
fn text_size_does_not_flicker() {
    for scale in [1.25, 1.5, 2.25] {
        let mut rt = show(scenes::results, (1080.0, 660.0), true);
        rt.set_system_text_scale(scale);
        rt.update(|_, _| {});
        rt.frame(1.0 / 60.0);
        let first = rt.zoom();
        assert!(first > 1.1, "{scale}: {first}");
        for _ in 0..6 {
            rt.update(|s, _| s.unfolded.clear());
            rt.frame(1.0 / 60.0);
            assert_eq!(rt.zoom(), first, "{scale}");
        }
    }
}

/// Um ajuste só pode refazer tudo se a lista estiver pela metade, e fecha a simulação aberta com o ajuste antigo.
#[test]
fn a_setting_changed_at_any_moment_reaches_the_list() {
    let mut s = state();
    scenes::results(&mut s);
    assert!(!s.partial && !s.outdated());
    // Só os projetos: uma segunda mudança no meio não refaz o resto, nem depois de uma falha.
    s.forget(false);
    assert!(!s.partial);
    s.on_analyzed(false);
    assert!(!s.partial && s.outdated());
    s.stale = false;
    // Tudo: até terminar bem, a lista está pela metade.
    s.forget(true);
    assert!(s.partial);
    s.on_analyzed(false);
    assert!(s.partial && s.outdated());
    s.stale = false;
    s.on_analyzed(true);
    assert!(!s.partial && !s.outdated());

    let mut rt = show(scenes::review, (1080.0, 740.0), true);
    rt.state.confirm = true;
    rt.update(|s, tx| s.set_days(90, tx));
    assert!(matches!(rt.state.flow, Flow::Pick) && rt.state.outdated());
    // Nada sai pelo ajuste antigo, nem com a confirmação já aberta.
    assert!(!rt.state.confirm && rt.state.approved().is_none());
}

#[test]
fn the_end_of_a_scan_keeps_the_focus_on_the_page() {
    let mut rt = show(scenes::scanning, (1080.0, 660.0), true);
    rt.update(|_, tx| tx.focus("stop", true));
    rt.frame(1.0 / 60.0);
    assert_eq!(focus(&rt), "stop");
    rt.update(|s, tx| s.stop_scan(tx));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    assert_eq!(focus(&rt), "go-walk");

    let mut rt = show(scenes::tree, (1080.0, 660.0), true);
    rt.update(|s, tx| s.focus_explore(tx));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    assert_eq!(focus(&rt), "0");

    // A lista de arquivos não tem linhas de pasta: o foco vai para a busca dela.
    rt.state.show = Show::Files;
    rt.frame(1.0 / 60.0);
    rt.update(|s, tx| s.focus_explore(tx));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    assert_eq!(focus(&rt), "input");
}

/// A varredura leva minutos: parar outra no meio, recusar a permissão ou dar erro não pode apagar a que já veio.
#[test]
fn an_unfinished_scan_gives_back_the_one_on_screen() {
    let scan = |rt: &mut Runtime<State>, end: fn(&mut State, &mut rune::Tx)| {
        rt.update(|s, tx| {
            s.start_scan('C', true, Default::default());
            tx.focus("stop", true);
        });
        rt.frame(1.0 / 60.0);
        assert!(rt.state.explore.tree.is_none());
        rt.update(end);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
    };
    let failed: fn(&mut State, &mut rune::Tx) = |s, tx| {
        s.explore.error = Some(Text::same("sem permissão"));
        s.scanned(tx);
    };
    let warned = |rt: &Runtime<State>| {
        let all = rt.elements();
        all.iter().any(|e| e.key.as_deref() == Some("scan-error"))
    };
    for end in [|s: &mut State, tx: &mut rune::Tx| s.stop_scan(tx), failed] {
        let mut rt = show(scenes::tree, (1080.0, 660.0), true);
        rt.state.explore.at = 7;
        scan(&mut rt, end);
        let e = &rt.state.explore;
        assert!(e.tree.is_some() && e.scanning.is_none() && e.at == 7 && !e.turbo);
        assert_eq!(warned(&rt), rt.state.explore.error.is_some());
        assert_eq!(focus(&rt), "0");
    }
    // O aviso já lido não acompanha a pessoa de pasta em pasta.
    let mut rt = show(scenes::tree, (1080.0, 660.0), true);
    scan(&mut rt, failed);
    assert!(warned(&rt));
    rt.update(|s, tx| s.open_folder(5, tx));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    assert!(!warned(&rt));

    // Uma limpeza que termina no meio envelhece também a varredura guardada.
    let mut rt = show(scenes::tree, (1080.0, 660.0), true);
    scan(&mut rt, |s, tx| {
        let step = StepResult {
            removed: 1,
            ..Default::default()
        };
        let report = faxina_core::Report {
            steps: vec![step],
            ..Default::default()
        };
        s.finish(report, tx);
        s.stop_scan(tx);
    });
    assert!(rt.state.explore.tree.is_some() && rt.state.explore.old);
}

/// Varrer de novo é para ver o que mudou ali, não para começar da raiz outra vez.
#[test]
fn a_new_scan_opens_the_same_folder() {
    let ended = |change: fn(&mut faxina_core::disk::tree::Tree)| {
        let mut rt = show(scenes::tree, (1080.0, 660.0), true);
        rt.state.explore.at = 9; // Users\ana\AppData\Local
        rt.state.explore.find = rune::TextEdit::new("hiber");
        let mut new = (**rt.state.explore.tree.as_ref().unwrap()).clone();
        change(&mut new);
        rt.update(|s, tx| {
            s.start_scan('C', false, Default::default());
            s.explore.tree = Some(std::sync::Arc::new(new));
            s.scanned(tx);
        });
        let e = &rt.state.explore;
        assert!(e.last.is_none() && e.find.text == "hiber");
        (e.at, e.tree.as_ref().unwrap().path(e.at))
    };
    // As pastas mudam de número de uma varredura para outra; o caminho não.
    let (at, path) = ended(|t| {
        let mut moved = t.folders[9].clone();
        moved.children.clear();
        t.folders.push(moved);
        let last = t.folders.len() as u32 - 1;
        t.folders[7].children = vec![10, 11, last];
    });
    assert!(
        at == 17 && path.ends_with(r"Users\ana\AppData\Local"),
        "{path:?}"
    );
    // Sumiu: vale a de cima.
    let (at, _) = ended(|t| t.folders[7].children = vec![10, 11]);
    assert_eq!(at, 7);
}

/// Outro disco e outro filtro são outras listas: começam do maior.
#[test]
fn a_new_list_starts_at_the_top() {
    let mut s = state();
    scenes::tree(&mut s);
    let mut t = (**s.explore.tree.as_ref().unwrap()).clone();
    let one = t.big[0].clone();
    t.big = (0..2000)
        .map(|n| {
            let mut f = one.clone();
            f.name = format!("{}-{n}.bin", ["a", "b"][n % 2]).into();
            f
        })
        .collect();
    s.show = Show::Files;
    s.explore.tree = Some(std::sync::Arc::new(t));
    let mut rt = Runtime::new(s, view, (1080.0, 660.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.update(|_, tx| tx.scroll_to_instant("files-", 0.0, 60_000.0));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    let top = |rt: &Runtime<State>| rt.elements().iter().any(|e| e.key.as_deref() == Some("0"));
    assert!(!top(&rt));
    rt.update(|s, _| s.explore.find = rune::TextEdit::new("a-"));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    assert!(top(&rt));

    let mut s = state();
    scenes::tree(&mut s);
    s.explore.letter = 'C';
    let c = s.explore.list();
    s.explore.letter = 'D';
    assert_ne!(s.explore.list(), c);
}

/// A consulta automática não abre o navegador.
#[test]
fn versions_open_in_the_browser_and_only_on_request() {
    let mut rt = show(scenes::settings, (1080.0, 1200.0), true);
    assert!(rt.take_url_requests().is_empty());
    rt.click("versions");
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.take_url_requests(),
        ["https://github.com/Marcus-Boni/faxina/releases"]
    );
}

#[test]
fn update_does_not_take_focus_and_opens_only_its_release() {
    let url = "https://github.com/Marcus-Boni/faxina/releases/tag/v0.6.0";
    for dark in [true, false] {
        let mut rt = show(scenes::results, crate::ui::SMALLEST, dark);
        rt.update(|_, tx| tx.focus("simulate", true));
        rt.frame(0.0);
        assert_eq!(focus(&rt), "simulate");
        assert!(spoken(&rt, "update").is_empty());
        let body = br#"{"tag_name":"v0.6.0","draft":false,"prerelease":false,"html_url":"https://example.org"}"#;
        let latest = crate::update::compare("0.5.0", body);
        rt.update(move |s, tx| s.checked_for_update(latest, tx));
        rt.frame(0.0);
        rt.settle_all();
        assert_eq!(spoken(&rt, "update"), "Versão 0.6.0 disponível");
        assert_eq!(focus(&rt), "simulate");
        assert!(rt.take_url_requests().is_empty());
        rt.click("update");
        rt.frame(0.0);
        assert_eq!(rt.take_url_requests(), [url]);
        rt.update(|s, tx| {
            s.lang = Lang::En;
            tx.focus("update", true);
        });
        rt.frame(0.0);
        assert_eq!(spoken(&rt, "update"), "Version 0.6.0 available");
        press(&mut rt, Key::Enter, false);
        assert_eq!(rt.take_url_requests(), [url]);
    }
}

#[test]
fn disabling_update_checks_persists_and_hides_a_late_response() {
    use crate::update::Latest;
    let mut rt = show(scenes::settings, (1080.0, 1600.0), true);
    rt.update(|s, _| s.latest = Latest::Asking);
    assert!(rt.state.check_updates);
    rt.click("check-updates");
    rt.frame(0.0);
    assert!(!rt.state.check_updates);
    let mut sample = state();
    scenes::update(&mut sample);
    rt.update(move |s, tx| s.checked_for_update(sample.latest, tx));
    let seen = |rt: &mut Runtime<State>| {
        rt.frame(1.0);
        rt.settle_all();
        format!("{:?}", rt.elements())
    };
    let off = seen(&mut rt);
    assert!(off.contains("A verificação está desligada.") && !off.contains("99.0.0"));
    // Religar traz o que já se sabia, na lateral e em Ajustes.
    rt.click("check-updates");
    let on = seen(&mut rt);
    assert_eq!(spoken(&rt, "update"), "Versão 99.0.0 disponível");
    assert!(on.contains("Versão 99.0.0 disponível. Para atualizar, baixe o ZIP"));
    rt.click("check-updates");
    rt.frame(0.0);
    let prefs = std::mem::replace(&mut rt.state.prefs, Prefs::memory());
    assert!(!State::new(prefs, Lang::Pt).check_updates);
}

#[test]
fn settings_tell_a_failed_check_from_the_latest_version() {
    use crate::update::Latest;
    let mut rt = show(scenes::settings, (1080.0, 1600.0), true);
    for (latest, said) in [
        (Latest::Unasked, "na próxima vez que abrir"),
        (Latest::Asking, "Verificando…"),
        (Latest::Installed, "Você tem a versão mais nova."),
        (Latest::Failed, "Não deu para verificar ao abrir."),
    ] {
        rt.update(move |s, _| s.latest = latest);
        rt.frame(1.0);
        assert!(format!("{:?}", rt.elements()).contains(said), "{said}");
    }
    // Quem procura "atualizar" no Ctrl+K acha o caminho mesmo sem versão nova.
    let found = crate::ui::matching(&rt.state, "atualizar");
    assert_eq!(found.len(), 1);
}

#[test]
#[ignore = "consulta a publicação real no GitHub"]
fn update_from_github_opens_the_published_page() {
    let body = crate::update::latest().expect("GitHub indisponível");
    let data: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let latest = crate::update::compare("0.5.0", &body);
    let mut rt = show(scenes::results, crate::ui::SMALLEST, true);
    rt.update(move |s, tx| s.checked_for_update(latest, tx));
    rt.frame(0.0);
    rt.settle_all();
    let label = spoken(&rt, "update");
    assert!(label.contains(data["tag_name"].as_str().unwrap().trim_start_matches('v')));
    assert!(rt.take_url_requests().is_empty());
    rt.click("update");
    rt.frame(0.0);
    let urls = rt.take_url_requests();
    assert_eq!(urls, [data["html_url"].as_str().unwrap()]);
    println!("0.5.0 → {label} → {}", urls[0]);
}

#[test]
fn an_empty_checkbox_stands_out_from_the_page() {
    for dark in [true, false] {
        let k = crate::theme::kit(dark);
        let ring = k.metrics.checkbox.unwrap().unchecked_border.unwrap();
        let light = |c: Color| c.luminance() + 0.05;
        let (a, b) = (light(ring), light(k.c.page));
        assert!(a.max(b) / a.min(b) >= 3.0, "{}", ring.hex());
    }
}

#[test]
fn larger_text_still_fits() {
    let check = |name: &str, scene: fn(&mut State), size| {
        let mut rt = show(scene, size, true);
        rt.set_system_text_scale(2.25);
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        let bad = rt.overflow_warnings();
        let mut bad = bad.iter().map(|w| format!("{w:?}"));
        let bad = bad.find(|w| !w.contains("/lg-"));
        assert!(bad.is_none(), "{name} {size:?}: {bad:?}");
    };
    // Na janela mínima não sobra espaço para aumentar: é o mesmo caso do teste de cima.
    std::thread::scope(|t| {
        for some in scenes::ALL.chunks(8) {
            t.spawn(move || {
                for (name, scene) in some {
                    check(name, *scene, (1080.0, 660.0));
                    check(name, *scene, (1920.0, 1080.0));
                }
            });
        }
    });
}

fn picked(s: &State) -> Vec<&str> {
    s.chosen().map(|i| i.id.as_str()).collect()
}
fn clear(s: &mut State) {
    for id in picked(s).into_iter().map(String::from).collect::<Vec<_>>() {
        s.checked.remove(&id);
    }
}
const GB: u64 = 1 << 30;

/// Nada sai do disco sem ter aparecido na lista.
#[test]
fn a_hidden_group_is_left_out_of_everything() {
    use faxina_core::Group;
    let mut s = state();
    scenes::results(&mut s);
    let (before, gain) = (picked(&s).len(), s.gain_on('C'));
    assert!(s.checked.contains("biome"));
    s.show_group(Group::Editors, false);
    assert_eq!(picked(&s).len(), before - 1);
    assert!(!picked(&s).contains(&"biome") && s.gain_on('C') < gain);
    // Nem pela meta, nem por "marcar tudo".
    s.checked.clear();
    s.toggle_group(Group::Editors);
    s.aim(30 * GB);
    assert!(!s.checked.contains("biome") && s.checked.contains("temp"));
    // Nem por "Tentar o que faltou".
    s.asked = s.items.clone();
    let nothing = faxina_core::Report::default();
    assert!(!s.unfinished(&nothing).iter().any(|i| i.id == "biome"));
    s.checked.insert("biome".into());
    s.show_all_groups();
    assert!(s.unfinished(&nothing).iter().any(|i| i.id == "biome"));

    // Esconder com a simulação aberta derruba a simulação, que ainda tinha o grupo.
    scenes::review(&mut s);
    s.show_group(Group::Editors, false);
    assert!(matches!(s.flow, Flow::Pick));
}

#[test]
fn the_search_hides_rows_but_not_choices() {
    use faxina_core::Group;
    let mut s = state();
    scenes::results(&mut s);
    let before = s.checked.clone();
    s.search = rune::TextEdit::new("PNPM");
    let rows: Vec<_> = s.rows().map(|i| i.id.as_str()).collect();
    assert_eq!(rows, ["pnpm"]);
    assert!(s.checked == before && s.out_of_search() == before.len() - 1);
    // "Marcar tudo" só alcança o que está na tela.
    s.toggle_group(Group::Packages);
    assert!(!s.checked.contains("pnpm") && s.checked.contains("uv") && s.checked.contains("npm"));
    // Sem acento, pelo nome do grupo ou pela pasta do projeto.
    let project = s.items.iter_mut().find(|i| i.id == "p1").unwrap();
    project.id = r"cargo-target:C:\clientes\acme\api".into();
    for (text, some) in [
        ("temporarios", true),
        ("editores", true),
        ("acme", true),
        ("nada disso", false),
    ] {
        s.search = rune::TextEdit::new(text);
        assert_eq!(s.rows().next().is_some(), some, "{text}");
    }
    // A meta marca itens da lista toda: a busca sai para eles aparecerem.
    s.aim(10 * GB);
    assert!(s.search.text.is_empty());
}

#[test]
fn a_goal_goes_from_the_safest_and_never_picks_what_it_should_not() {
    let mut s = state();
    scenes::results(&mut s);
    let of = |s: &State, id: &str| s.items.iter().find(|i| i.id == id).unwrap().clone();
    let mut other = of(&s, "biome");
    (other.id, other.disk) = ("outro-disco".into(), Some('D'));
    let mut hand = of(&s, "biome");
    (hand.id, hand.by_hand) = ("a-mao".into(), true);
    s.items.extend([other, hand]);
    clear(&mut s);
    // Um seguro basta para 8 GB; para 20 entram também os projetos, e o parado há mais tempo vem antes.
    s.aim(8 * GB);
    assert_eq!(picked(&s), ["biome"]);
    s.aim(13 * GB);
    let missing = |s: &State| s.missing(s.goal.as_ref().unwrap());
    assert!(s.checked.contains("p2") && s.checked.contains("p1") && missing(&s).is_none());
    s.aim((12.4 * GB as f64) as u64);
    assert!(s.checked.contains("p2") && !s.checked.contains("p1"));
    // Sem alcançar: diz quanto falta e não apela para o que perde dados, só promete ou é de outro disco.
    s.aim(30 * GB);
    let short = missing(&s).unwrap();
    let sum: u64 = s.chosen().map(|i| i.size.bytes()).sum();
    assert!(short.bytes == 30 * GB - sum && !short.more);
    // Só o que a meta marcaria com o programa fechado.
    assert_eq!(short.closing, of(&s, "edge").size.bytes());
    for id in [
        "claude",
        "lixeira",
        "pnpm",
        "uv",
        "edge",
        "docker",
        "avd",
        "outro-disco",
        "a-mao",
    ] {
        assert!(!s.checked.contains(id), "{id}");
    }
    // O que a pessoa marca à mão conta, se tiver tamanho certo.
    s.toggle("claude");
    assert_eq!(
        missing(&s).unwrap().bytes,
        short.bytes - of(&s, "claude").size.bytes()
    );
    s.toggle("uv");
    assert_eq!(
        missing(&s).unwrap().bytes,
        short.bytes - of(&s, "claude").size.bytes()
    );
}

#[test]
fn a_goal_never_touches_what_the_person_chose() {
    let mut s = state();
    scenes::results(&mut s);
    let start = s.checked.clone();
    s.toggle("claude");
    s.toggle("npm");
    s.aim(30 * GB);
    // Desmarcado pela pessoa não volta, e ela é avisada do que falta.
    assert!(!s.checked.contains("npm") && s.checked.contains("p1"));
    // Uma meta menor tira o que a maior pôs, e só isso.
    s.aim(10 * GB);
    assert!(!s.checked.contains("p1") && s.checked.contains("claude"));
    s.aim(30 * GB);
    // Tirou e pôs de volta: passou a ser escolha dela.
    s.toggle("p1");
    s.toggle("p1");
    s.drop_goal();
    let mut wanted = start;
    wanted.remove("npm");
    wanted.extend(["claude".into(), "p1".into()]);
    assert_eq!(s.checked, wanted);
    // Com a lista ainda sendo medida, a soma não vale.
    s.analyzing = Some(Default::default());
    s.aim(10 * GB);
    assert!(s.goal.is_none());
}

#[test]
fn the_chosen_order_is_used_now_and_after_the_next_analysis() {
    use crate::state::Order;
    let ids = |s: &State| {
        let mut g = s
            .items
            .iter()
            .filter(|i| i.group == faxina_core::Group::Projects);
        [g.next().unwrap().id.clone(), g.next().unwrap().id.clone()]
    };
    let mut s = state();
    scenes::results(&mut s);
    assert_eq!(ids(&s), ["p1", "p2"]);
    // Vale na hora mesmo depois de marcar; o grupo continua junto.
    s.toggle("temp");
    s.set_order(Order::Idle);
    assert_eq!(ids(&s), ["p2", "p1"]);
    assert!(s.items.is_sorted_by_key(|i| i.group));
    s.set_order(Order::Name);
    assert_eq!(ids(&s), ["p1", "p2"]);
    let packages: Vec<_> = s
        .items
        .iter()
        .filter(|i| i.group == faxina_core::Group::Packages)
        .collect();
    assert!(packages.is_sorted_by_key(|i| &i.name.pt));
    // Escolhida no meio de uma análise, vale para as linhas que ainda vão chegar.
    s.forget(true);
    s.toggle("temp");
    s.set_order(Order::Idle);
    for (id, days) in [("a", 10), ("b", 90)] {
        let mut s2 = state();
        scenes::results(&mut s2);
        let mut it = s2.items.iter().find(|i| i.id == "p1").unwrap().clone();
        (it.id, it.idle_days) = (id.into(), Some(days));
        s.on_analyze(AnalyzeEvent::Item(Box::new(it)));
    }
    s.on_analyzed(true);
    assert_eq!(ids(&s), ["b", "a"]);
}

#[test]
fn what_the_list_shows_is_remembered() {
    use crate::state::Order;
    use faxina_core::Group;
    let mut p = Prefs::memory();
    p.set("ocultos", &vec!["Mobile".to_owned(), "Sumiu".into()])
        .unwrap();
    p.set("ordem", &"parado".to_owned()).unwrap();
    p.set("compacta", &true).unwrap();
    p.set("protegidas", &vec![r"C:\meu".to_owned()]).unwrap();
    let mut s = State::new(p, Lang::Pt);
    assert!(s.hidden.iter().eq([&Group::Mobile]));
    assert!(s.order == Order::Idle && s.compact);
    assert_eq!(s.protected, [std::path::PathBuf::from(r"C:\meu")]);
    s.show_group(Group::Ai, false);
    s.set_order(Order::Name);
    s.set_compact(false);
    let saved = |k: &str| s.prefs.get::<Vec<String>>(k).unwrap();
    assert_eq!(saved("ocultos"), ["Ai", "Mobile"]);
    assert_eq!(s.prefs.get::<String>("ordem").unwrap(), "nome");
    assert!(!s.prefs.get::<bool>("compacta").unwrap());
}

/// Proteger uma pasta refaz a lista toda, sem perder o que a pessoa escolheu e sem mexer numa limpeza em andamento.
#[test]
fn protecting_a_folder_redoes_the_list_and_keeps_the_choices() {
    let mut rt = show(scenes::review, (1080.0, 740.0), true);
    rt.state.confirm = true;
    rt.state.toggle("npm");
    rt.update(|s, tx| s.set_protected(vec![r"C:\meu".into()], tx));
    let s = &mut rt.state;
    assert!(matches!(s.flow, Flow::Pick) && s.approved().is_none());
    assert!(s.partial && s.outdated() && s.protected.len() == 1);
    assert_eq!(
        s.prefs.get::<Vec<String>>("protegidas").unwrap(),
        [r"C:\meu"]
    );
    s.forget(true);
    assert!(s.checked.iter().eq(["claude", "p1"]));
    let npm = {
        let mut fresh = state();
        scenes::results(&mut fresh);
        fresh.items.into_iter().find(|i| i.id == "npm").unwrap()
    };
    s.on_analyze(AnalyzeEvent::Item(Box::new(npm)));
    assert!(!s.checked.contains("npm"));
    // "Analisar de novo" continua começando do zero.
    s.forget(true);
    assert!(s.checked.is_empty());

    // Uma limpeza no meio encerra o assunto: o que foi marcado antes dela não volta.
    let mut rt = show(scenes::results, (1080.0, 740.0), true);
    rt.state.toggle("claude");
    rt.update(|s, tx| s.set_protected(vec![r"C:\meu".into()], tx));
    rt.update(|s, tx| s.finish(faxina_core::Report::default(), tx));
    rt.state.checked.insert("claude".into());
    rt.state.forget(true);
    assert!(rt.state.checked.is_empty());

    let mut rt = show(scenes::cleaning, (1080.0, 740.0), true);
    rt.update(|s, tx| s.set_protected(vec![r"C:\meu".into()], tx));
    assert!(rt.state.protected.is_empty() && matches!(rt.state.flow, Flow::Cleaning(_)));
}

#[test]
fn every_disk_in_the_list_has_a_bar_before_anything_is_checked() {
    let mut rt = show(scenes::more_on_d, (1080.0, 740.0), true);
    let bars =
        |rt: &Runtime<State>| ["C", "D", "E"].map(|d| rt.find(&format!("disk-{d}")).is_some());
    assert_eq!(bars(&rt), [true; 3]);
    assert_eq!(rt.state.gain_on('D'), 0);
    rt.update(|s, _| s.toggle("p1"));
    assert!(rt.state.gain_on('D') > 0);
    // Sem nada na lista em E:, a barra dele não aparece.
    rt.update(|s, _| s.items.retain(|i| i.disk != Some('E')));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    assert_eq!(bars(&rt), [true, true, false]);
}

#[test]
fn the_search_works_from_the_keyboard() {
    let mut rt = show(scenes::results, (1080.0, 660.0), true);
    press(&mut rt, Key::Command('f'), false);
    press(&mut rt, Key::Text("npm".into()), false);
    assert_eq!(rt.state.search.text, "npm");
    press(&mut rt, Key::Escape, false);
    assert!(rt.state.search.text.is_empty());
    // O cursor fica no campo, para digitar outra coisa.
    assert_eq!(focus(&rt), "input");
    // Também com o cursor fora do campo.
    press(&mut rt, Key::Escape, false);
    rt.state.search = rune::TextEdit::new("npm");
    press(&mut rt, Key::Escape, false);
    assert!(rt.state.search.text.is_empty());
}

/// Na lista compacta a frase pode ser cortada na largura, mas nunca some.
#[test]
fn the_compact_list_still_says_what_is_lost() {
    let mut rt = show(scenes::results, (860.0, 480.0), true);
    let whole = "Os arquivos da Lixeira não poderão ser recuperados.";
    for compact in [false, true] {
        rt.update(|s, _| s.set_compact(compact));
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        let seen = format!("{:?}", rt.elements());
        assert!(seen.contains(whole), "{compact}");
    }
}

/// Uma proteção que não ficou gravada sumiria na próxima abertura sem ninguém saber.
#[test]
fn a_protected_list_that_was_not_saved_says_so() {
    let settings: fn(&mut State) = |s| s.screen = crate::state::Screen::Settings;
    let mut rt = show(settings, (1080.0, 740.0), true);
    let warned = |rt: &mut Runtime<State>| {
        rt.frame(1.0 / 60.0);
        rt.settle_all();
        let shown = format!("{:?}", rt.elements());
        shown.matches("Não deu para gravar esta lista").count()
    };
    rt.update(|s, tx| s.set_protected(vec![r"C:\meu".into()], tx));
    rt.update(|s, tx| s.set_limits(vec![(r"C:\meu".into(), 90)], tx));
    let none = warned(&mut rt);
    // Um arquivo no lugar da pasta: gravar ali falha sempre.
    rt.state.prefs = Prefs::at(concat!(env!("CARGO_MANIFEST_DIR"), r"\Cargo.toml\p.json"));
    rt.update(|s, tx| s.set_protected(vec![r"C:\meu".into()], tx));
    let one = warned(&mut rt);
    rt.update(|s, tx| s.set_limits(vec![(r"C:\meu".into(), 90)], tx));
    let both = warned(&mut rt);
    assert_eq!((none, 2 * one), (0, both));
    assert!(one > 0 && rt.state.protected.len() == 1 && rt.state.limits.len() == 1);
}

/// O prazo da pasta só protege se chegar ao motor, e uma simulação feita com o prazo antigo não pode ser confirmada.
#[test]
fn a_limit_reaches_the_engine_and_closes_the_preview() {
    let mut rt = show(scenes::review, (1080.0, 740.0), true);
    rt.state.confirm = true;
    rt.update(|s, tx| s.set_limits(vec![(r"C:\clientes".into(), 90)], tx));
    let s = &mut rt.state;
    assert!(matches!(s.flow, Flow::Pick) && s.approved().is_none());
    assert_eq!(s.config().limits, [(r"C:\clientes".into(), 90)]);
    assert_eq!(s.config().stale_days, 30);
}

/// "Detectar sozinho" refaz as pastas de projetos; o prazo de 90 dias do cliente não pode ir junto.
#[test]
fn limits_are_remembered_and_survive_detecting_folders() {
    let dir = scratch("prazos");
    let open = || State::new(Prefs::at(dir.join("p.json")), Lang::Pt);
    let mut rt = Runtime::new(open(), view, (1080.0, 740.0), Env::new(true, 1.0));
    let folders = |of: &[&str]| of.iter().map(std::path::PathBuf::from).collect();
    rt.update(|s, tx| s.set_limits(vec![(r"C:\clientes".into(), 60)], tx));
    rt.update(|s, tx| s.set_limit_folders(folders(&[r"C:\clientes", r"C:\testes"]), tx));
    let both = [(r"C:\clientes".into(), 60), (r"C:\testes".into(), 90)];
    assert_eq!(rt.state.limits, both);
    rt.update(|s, tx| s.detect_roots(tx));
    assert_eq!(open().limits, both);
    // Um prazo geral mais longo vale também para a pasta nova.
    rt.update(|s, tx| s.set_days(200, tx));
    rt.update(|s, tx| s.set_limit_folders(folders(&[r"C:\nova"]), tx));
    assert_eq!(rt.state.limits, [(r"C:\nova".into(), 200)]);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Sem os ajustes, o Faxina não sabe mais o que era protegido: oferece menos e avisa, até a pessoa conferir.
#[test]
fn unreadable_settings_offer_less_until_checked() {
    let dir = scratch("perdidos");
    let file = dir.join("p.json");
    let open = || State::new(Prefs::at(&file), Lang::Pt);
    let npm = {
        let mut s = state();
        scenes::results(&mut s);
        s.items.into_iter().find(|i| i.id == "npm").unwrap()
    };
    let found = |s: &mut State| {
        s.on_analyze(AnalyzeEvent::Item(Box::new(npm.clone())));
        s.checked.contains("npm")
    };
    assert!(!open().lost_settings);
    // O arquivo inteiro, e depois cada lista sozinha.
    let broken = [
        "{ quebrado",
        r#"{"prazos": 3}"#,
        r#"{"protegidas": "x"}"#,
        r#"{"regras": [["obj"]]}"#,
    ];
    for text in broken {
        std::fs::write(&file, text).unwrap();
        let mut rt = Runtime::new(open(), view, (1080.0, 740.0), Env::new(true, 1.0));
        rt.state.limits = vec![(r"C:\testes".into(), 15)];
        rt.state.rules = vec![rule("obj", "*.csproj", 15)];
        rt.frame(0.0);
        let warned = |rt: &Runtime<State>| format!("{:?}", rt.elements()).contains("Já conferi");
        assert!(warned(&rt), "{text}");
        let cfg = rt.state.config();
        assert_eq!((cfg.stale_days, cfg.limits.len()), (365, 0));
        assert!(cfg.rules.is_empty());
        assert!(!found(&mut rt.state));
        rt.update(|s, tx| s.settings_checked(tx));
        rt.frame(1.0);
        rt.settle_all();
        assert!(!warned(&rt));
        let cfg = rt.state.config();
        assert_eq!((cfg.stale_days, cfg.limits.len()), (30, 1));
        assert_eq!(cfg.rules.len(), 1);
        assert!(found(&mut rt.state));
        assert!(!open().lost_settings, "{text}");
        assert_eq!(open().limits.len(), 1);
    }
    // Refazer as listas não é confirmar: falta conferir o resto, e o aviso continua na próxima abertura.
    std::fs::write(&file, "{ quebrado").unwrap();
    let mut rt = Runtime::new(open(), view, (1080.0, 740.0), Env::new(true, 1.0));
    rt.update(|s, tx| s.set_protected(vec![r"C:\meu".into()], tx));
    assert!(open().lost_settings);
    rt.update(|s, tx| s.set_limits(vec![(r"C:\meu".into(), 90)], tx));
    assert!(open().lost_settings);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Um arquivo que outro programa segura pode estar bom: o Faxina não limpa sem saber o que era protegido, nem grava
/// uma lista por cima da antiga.
#[test]
fn settings_held_by_another_program_are_never_written_over() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = scratch("presos");
    let file = dir.join("p.json");
    let good = r#"{"protegidas": ["C:\\meu"], "dias": 90, "pastas": ["C:\\dev"]}"#;
    std::fs::write(&file, good).unwrap();
    let mut alone = std::fs::OpenOptions::new();
    let held = alone.read(true).share_mode(0).open(&file).unwrap();
    let s = State::new(Prefs::at(&file), Lang::Pt);
    assert!(s.unread_settings && s.lost_settings && s.config().stale_days == 365);
    drop(held);

    let mut rt = Runtime::new(s, view, (1080.0, 740.0), Env::new(true, 1.0));
    rt.frame(0.0);
    let shown = format!("{:?}", rt.elements());
    assert!(shown.contains("Feche e abra o Faxina") && !shown.contains("Já conferi"));
    rt.update(|s, tx| s.set_protected(vec![r"C:\outra".into()], tx));
    rt.update(|s, tx| s.set_limits(vec![(r"C:\outra".into(), 90)], tx));
    rt.update(|s, tx| s.set_rules(vec![rule("obj", "*.csproj", 15)], tx));
    rt.update(|s, tx| s.set_roots(vec![r"C:\outra".into()], tx));
    rt.update(|s, tx| s.detect_roots(tx));
    assert!(rt.state.unsaved && rt.state.unsaved_limits && rt.state.unsaved_rules);
    rt.state.screen = crate::state::Screen::Settings;
    rt.frame(1.0);
    let shown = format!("{:?}", rt.elements());
    assert!(shown.contains("os ajustes guardados não abriram"));
    assert!(!shown.contains("Ela vale até você fechar"));
    scenes::results(&mut rt.state);
    rt.state.toggle("temp");
    assert!(rt.state.chosen().count() == 1 && !rt.state.can_simulate());
    // A posição da janela é gravada em toda saída, sem tocar no resto.
    rt.state.save("janela", &1u32);
    let s = State::new(Prefs::at(&file), Lang::Pt);
    assert!(!s.unread_settings && !s.lost_settings && s.limits.is_empty() && s.rules.is_empty());
    assert_eq!((s.stale_days, s.protected.len()), (90, 1));
    assert!(s.protected[0].ends_with("meu") && s.roots()[0].ends_with("dev"));
    std::fs::remove_dir_all(dir).unwrap();
}

/// Um nome que o Windows recusa falha como uma pasta sem permissão: não dá para dizer que o arquivo não existe.
#[test]
fn settings_that_cannot_be_reached_are_unread_not_missing() {
    let dir = scratch("negado");
    let open = |name: &str| State::new(Prefs::at(dir.join(name)), Lang::Pt);
    assert!(open("p?.json").unread_settings);
    assert!(!open("novo.json").unread_settings);
    assert!(!open("pasta-nova/p.json").unread_settings);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_analysis_without_the_settings_does_not_touch_the_history() {
    let dir = scratch("sem-ajustes");
    std::fs::write(dir.join("p.json"), r#"{"dias": 30}"#).unwrap();
    let kept = dir.join("memoria.json");
    let mut s = State::new(Prefs::at(dir.join("p.json")), Lang::Pt);
    scenes::results(&mut s);
    s.unread_settings = true;
    s.measured();
    assert!(!kept.exists());
    s.unread_settings = false;
    s.measured();
    // O espaço livre de cada disco vai junto: é dele que sai a previsão.
    let all = std::fs::read_to_string(&kept).unwrap();
    let all: serde_json::Value = serde_json::from_str(&all).unwrap();
    let free = s.volumes[0].free;
    assert_eq!(all["livre"][s.volumes[0].letter.to_string()][0][1], free);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Tirar o único ajuste gravado deixa o arquivo vazio, mas bom: não é motivo para deixar de limpar.
#[test]
fn an_empty_settings_file_is_not_an_unread_one() {
    let dir = scratch("vazio");
    let file = dir.join("p.json");
    std::fs::write(&file, r#"{"pastas": ["C:\\dev"]}"#).unwrap();
    let open = || State::new(Prefs::at(&file), Lang::Pt);
    let mut rt = Runtime::new(open(), view, (1080.0, 740.0), Env::new(true, 1.0));
    rt.update(|s, tx| s.detect_roots(tx));
    assert!(file.exists());
    let mut s = open();
    assert!(!s.unread_settings && !s.lost_settings);
    scenes::results(&mut s);
    assert!(s.can_simulate());
    std::fs::remove_dir_all(dir).unwrap();
}

/// Um prazo aceito no meio da limpeza pareceria valer para o que ainda está na fila.
#[test]
fn limits_do_not_change_during_a_cleanup() {
    let mut rt = show(scenes::cleaning, (1080.0, 740.0), true);
    rt.state.limits = vec![(r"C:\clientes".into(), 15)];
    rt.update(|s, tx| s.set_limits(vec![], tx));
    assert_eq!(rt.state.limits.len(), 1);
    rt.state.screen = crate::state::Screen::Settings;
    rt.frame(1.0);
    let wait = "Espere a limpeza terminar para mudar esta lista.";
    let notes = rt.elements().into_iter();
    // Uma nota nos prazos, outra nas regras e outra nas pastas protegidas.
    let notes = notes.filter(|e| format!("{e:?}").contains(wait)).count();
    assert_eq!(notes, 3);
    rt.state.rules = vec![rule("obj", "*.csproj", 15)];
    rt.state.draft.folder = rune::TextEdit::new("bin");
    rt.state.draft.beside = rune::TextEdit::new("*.csproj");
    rt.update(|s, tx| s.set_rules(vec![], tx));
    rt.update(|s, tx| s.add_rule(tx));
    assert_eq!(rt.state.rules.len(), 1);
}

/// Tudo o que não volta pode ser lido antes do sim, mesmo quando não cabe na janela.
#[test]
fn the_confirmation_shows_everything_that_will_be_lost() {
    let many = scenes::ALL
        .iter()
        .find(|s| s.0 == "confirmar-muitos")
        .unwrap()
        .1;
    let mut rt = show(many, (860.0, 480.0), true);
    rt.update(|_, tx| tx.scroll_to_instant("lost-0", 0.0, 60_000.0));
    rt.frame(1.0 / 60.0);
    rt.settle_all();
    let at = |end: &str| {
        let mut all = rt.elements().into_iter();
        all.find(|e| e.key.as_deref().is_some_and(|k| k.ends_with(end)))
            .unwrap_or_else(|| panic!("{end}"))
            .rect
    };
    let (last, foot) = (at("lost-12"), at("cancel"));
    assert!(last[1] + last[3] <= foot[1], "{last:?} {foot:?}");
}

/// O guia só existe quando mudar ajuda, e ensina o comando com a pasta do disco que ele diz.
#[test]
fn moving_a_cache_is_offered_only_when_it_helps() {
    let mut s = state();
    scenes::results(&mut s);
    let found = |s: &State| crate::ui::movable(s);
    assert_eq!(found(&s).len(), 1);
    let mut guide = crate::ui::Guide {
        of: found(&s)[0],
        folder: r"D:\npm-cache".into(),
        account: "S-1-5-21-1".into(),
        copied: false,
    };
    // A variável só muda se a pasta nasceu e foi fechada para as outras contas.
    assert_eq!(
        guide.command(),
        r#"cmd /c "md D:\npm-cache && icacls D:\npm-cache /inheritance:r /grant:r *S-1-5-21-1:(OI)(CI)F *S-1-5-18:(OI)(CI)F && setx NPM_CONFIG_CACHE D:\npm-cache""#
    );
    // Sem permissão por pasta não dá para fechá-la.
    s.volumes[1].ntfs = false;
    assert!(found(&s).is_empty());
    s.volumes[1].ntfs = true;
    let named = |s: &State| crate::ui::matching(s, "levar cache npm").len();
    assert_eq!(named(&s), 1);
    // Já está no outro disco.
    let npm = |s: &State| s.items.iter().position(|i| i.id == "npm").unwrap();
    let at = npm(&s);
    s.items[at].disk = Some('D');
    assert!(found(&s).is_empty() && named(&s) == 0);
    // Foi a variável que o pôs lá: o guia ensina a volta, e o comando apaga a variável.
    s.placed = vec![("npm", r"D:\npm-cache".into())];
    guide.of = found(&s)[0];
    assert_eq!(
        guide.of.name(Lang::Pt),
        "Trazer o cache do npm de volta para o disco C:"
    );
    assert_eq!(
        guide.command(),
        r#"powershell -NoProfile -Command "[Environment]::SetEnvironmentVariable('NPM_CONFIG_CACHE', '', 'User')""#
    );
    // Logo depois da mudança o cache novo está vazio e fora da lista, e a volta continua à mão.
    let item = s.items.remove(at);
    assert_eq!(found(&s), [guide.of]);
    // As palavras que o guia manda procurar.
    for (l, find) in [(Lang::En, "npm cache"), (Lang::Pt, "cache do npm")] {
        s.lang = l;
        let all = crate::ui::matching(&s, find);
        assert!(all.iter().any(|a| a.name == guide.of.name(l)), "{find}");
    }
    s.items.insert(at, item);
    // Quem escolheu outra pasta no C: perderia essa escolha, e a rede não é um disco.
    s.items[at].disk = Some('C');
    for own in [r"c:\meu-cache", r"\\servidor\cache"] {
        s.placed = vec![("npm", own.into())];
        assert!(found(&s).is_empty() && named(&s) == 0, "{own}");
    }
    s.placed.clear();
    // O outro disco está mais cheio, ou não há outro.
    s.volumes[1].free = 1;
    assert!(found(&s).is_empty());
    s.volumes.truncate(1);
    assert!(found(&s).is_empty());
    s.volumes.clear();
    assert!(found(&s).is_empty());
}

#[test]
fn the_move_guide_opens_copies_and_closes() {
    let mut rt = show(
        |s| {
            scenes::results(s);
            s.open = Some("npm".into());
            s.items.retain(|i| i.id == "npm");
        },
        (1080.0, 740.0),
        true,
    );
    rt.click("move-npm");
    rt.frame(1.0);
    rt.settle_all();
    assert!(rt.state.moving.is_some());
    // Os atalhos da tela de trás não valem, nem a busca de ações abre por cima.
    press(&mut rt, rune::Key::Command('4'), false);
    press(&mut rt, rune::Key::Command('k'), false);
    assert!(rt.state.screen == crate::state::Screen::Clean && rt.state.palette.is_none());
    assert!(!format!("{:?}", rt.elements()).contains("Copiado"));
    rt.click("copy-command");
    rt.frame(1.0);
    assert!(format!("{:?}", rt.elements()).contains("Copiado"));
    press(&mut rt, rune::Key::Escape, false);
    assert!(rt.state.moving.is_none());
    // Reaberto, mostra a mesma pasta, mesmo que ela já exista.
    let folder = rt.state.guided[0].folder.clone();
    rt.state.guided[0].folder = format!("{folder}-criada");
    rt.click("move-npm");
    assert_eq!(
        rt.state.moving.as_ref().unwrap().folder,
        format!("{folder}-criada")
    );
}

/// A lista de ações muda sozinha quando uma limpeza termina: o Enter faz a que estava marcada, ou nada.
#[test]
fn the_marked_action_stays_the_same_when_the_list_changes() {
    let mut rt = show(scenes::cleaning, (1080.0, 740.0), true);
    let open = |rt: &mut Runtime<State>| {
        press(rt, rune::Key::Command('k'), false);
        rt.frame(1.0);
        rt.settle_all();
    };
    open(&mut rt);
    let first = |s: &State| crate::ui::matching(s, "")[0].name.clone();
    assert_eq!(first(&rt.state), "Parar a limpeza");
    press(&mut rt, rune::Key::Down, false);
    rt.update(|s, _| scenes::results(s));
    rt.update(|s, _| s.flow = Flow::Pick);
    rt.frame(1.0);
    assert_eq!(first(&rt.state), "Analisar de novo");
    press(&mut rt, rune::Key::Enter, false);
    assert!(rt.state.screen == crate::state::Screen::Explore && rt.state.palette.is_none());

    // A marcada sumiu.
    let mut rt = show(scenes::cleaning, (1080.0, 740.0), true);
    open(&mut rt);
    rt.update(|s, _| s.flow = Flow::Pick);
    rt.frame(1.0);
    press(&mut rt, rune::Key::Enter, false);
    assert!(rt.state.palette.is_some() && rt.state.analyzing.is_none());
    press(&mut rt, rune::Key::Escape, false);

    // Parar vale daqui, e uma vez só.
    let mut rt = show(scenes::cleaning, (1080.0, 740.0), true);
    open(&mut rt);
    press(&mut rt, rune::Key::Enter, false);
    assert!(matches!(&rt.state.flow, Flow::Cleaning(r) if r.stopping));
    assert!(crate::ui::matching(&rt.state, "parar a limpeza").is_empty());
}

/// "Proteger uma pasta" e as outras levam ao botão certo dos Ajustes, sem abrir a janela de escolher.
#[test]
fn folder_actions_land_on_their_button() {
    for (find, key) in [
        ("adicionar projetos", "roots-add"),
        ("outro prazo", "limits-add"),
        ("proteger", "protected-add"),
        ("criar regra", "input"),
    ] {
        let mut rt = show(scenes::results, (1080.0, 740.0), true);
        rt.update(|s, _| s.palette = Some(crate::ui::Palette::open(s, find)));
        rt.frame(1.0);
        rt.settle_all();
        assert_eq!(crate::ui::matching(&rt.state, find).len(), 1, "{find}");
        press(&mut rt, rune::Key::Enter, false);
        rt.frame(1.0);
        rt.settle_all();
        assert_eq!(focus(&rt), key, "{find}");
    }
}

/// Trocar de tela pelo teclado fecha o painel Exibir.
#[test]
fn leaving_the_screen_closes_the_view_panel() {
    let mut rt = show(scenes::results, (1080.0, 740.0), true);
    rt.update(|s, _| s.options = true);
    press(&mut rt, rune::Key::Command('4'), false);
    assert!(!rt.state.options);
}

fn rule(folder: &str, beside: &str, days: u32) -> faxina_core::Rule {
    faxina_core::Rule {
        folder: folder.into(),
        beside: beside.into(),
        days,
    }
}

/// Escrever, adicionar e abrir de novo. O que está errado fica no campo, com o motivo, e não entra na lista.
#[test]
fn a_rule_is_written_checked_and_remembered() {
    let dir = scratch("regras");
    let open = || State::new(Prefs::at(dir.join("p.json")), Lang::Pt);
    let mut rt = Runtime::new(open(), view, (1080.0, 740.0), Env::new(true, 1.0));
    rt.state.screen = crate::state::Screen::Settings;
    let write = |rt: &mut Runtime<State>, folder: &str, beside: &str| {
        rt.state.draft.folder = rune::TextEdit::new(folder);
        rt.state.draft.beside = rune::TextEdit::new(beside);
        rt.update(|s, tx| s.add_rule(tx));
        rt.frame(1.0);
        format!("{:?}", rt.elements())
    };
    let seen = write(&mut rt, "src/bin", "*.csproj");
    assert!(seen.contains("Escreva só o nome da pasta") && rt.state.rules.is_empty());
    let seen = write(&mut rt, "bin", "*");
    assert!(seen.contains("Escreva o arquivo que fica ao lado") && rt.state.rules.is_empty());
    let seen = write(&mut rt, " bin ", "*.csproj");
    assert!(seen.contains("bin ao lado de *.csproj") && !seen.contains("Escreva"));
    assert!(rt.state.draft.folder.text.is_empty());
    let seen = write(&mut rt, "BIN", "*.csproj");
    assert!(seen.contains("Esta regra já está na lista"));
    assert_eq!(rt.state.rules, [rule("bin", "*.csproj", 90)]);
    assert_eq!(open().rules, rt.state.rules);
    assert_eq!(open().config().rules, rt.state.rules);
    std::fs::remove_dir_all(dir).unwrap();
}

/// O motor só diz "sua regra" e risco de perda. Nada na tela pode marcar esse item sozinho.
#[test]
fn nothing_checks_a_rule_item_but_the_person() {
    let mut s = state();
    scenes::results(&mut s);
    let mut it = s.items[0].clone();
    it.id = r"rule/obj/*.csproj:C:\dev\loja".into();
    it.group = faxina_core::Group::Projects;
    (it.risk, it.by_hand, it.preselect) = (faxina_core::Risk::Loss, true, false);
    let id = it.id.clone();
    s.on_analyze(AnalyzeEvent::Item(Box::new(it)));
    assert!(s.items.iter().any(|i| i.id == id) && !s.checked.contains(&id));
    s.toggle_group(faxina_core::Group::Projects);
    assert!(!s.checked.contains(&id));
    s.aim(500 << 30);
    assert!(!s.checked.contains(&id));
    for p in crate::state::Preset::ALL {
        s.choose(p);
        assert!(!s.checked.contains(&id));
    }
    s.toggle(&id);
    assert!(s.checked.contains(&id));
}

#[test]
fn a_folder_with_a_limit_says_when_it_does_nothing() {
    let dir = scratch("fora");
    for d in ["projetos/cliente", "outra"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    let mut cfg = state().config();
    cfg.project_roots = vec![dir.join("projetos")];
    cfg.protected = vec![dir.join("sumiu")];
    // Dentro da pasta de projetos, em volta dela, com outra caixa, fora e inexistente.
    let of = ["projetos/cliente", "", "PROJETOS", "outra", "apagada"];
    cfg.limits = of.map(|d| (dir.join(d), 15)).into();
    let (lost, stray) = no_effect(&cfg);
    assert_eq!(lost, [dir.join("sumiu"), dir.join("apagada")]);
    assert_eq!(stray, [dir.join("outra")]);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_row_says_which_limit_was_used() {
    let mut rt = show(scenes::results, (1080.0, 740.0), true);
    let said = |rt: &Runtime<State>| format!("{:?}", rt.elements()).contains("parado · prazo 15");
    assert!(!said(&rt));
    let idle = rt.state.items.iter_mut().find(|i| i.idle_days.is_some());
    idle.unwrap().idle_limit = Some(15);
    rt.frame(1.0);
    assert!(said(&rt));
}

/// O tamanho com "até" é um teto: dizer "4,1 GB agora" prometeria o que ninguém mediu.
#[test]
fn the_history_shows_only_exact_sizes_as_current() {
    let rt = show(scenes::history, (1080.0, 740.0), true);
    let shown = format!("{:?}", rt.elements());
    let now = |id: &str| {
        let i = rt.state.items.iter().find(|i| i.id == id).unwrap();
        shown.contains(&format!("{} agora", rt.state.lang.size(i.size.bytes())))
    };
    assert!(now("temp") && !now("uv"));
}

#[test]
fn a_preset_never_picks_what_needs_a_decision() {
    use crate::state::Preset;
    use faxina_core::Group;
    let mut s = state();
    scenes::results(&mut s);
    assert!(!s.can_choose(Preset::Last));
    s.items.iter_mut().find(|i| i.id == "npm").unwrap().by_hand = true;
    s.show_group(Group::Editors, false);
    let mut ids: Vec<String> = s.items.iter().map(|i| i.id.clone()).collect();
    ids.push("sumiu".into());
    s.memory.confirmed(ids);
    s.choose(Preset::Last);
    // Fora: lixeira e claude perdem dados, npm só à mão, docker bloqueado, avd e o editor antigo são só aviso, biome está oculto.
    assert_eq!(
        s.checked.iter().collect::<Vec<_>>(),
        ["edge", "p1", "p2", "pnpm", "temp", "uv"]
    );
    let r = s.returned();
    assert_eq!((r.on, r.by_hand, r.barred, r.gone), (6, 3, 4, 1));
    s.choose(Preset::Quick);
    assert_eq!(s.checked.iter().collect::<Vec<_>>(), ["pnpm", "temp", "uv"]);
}

#[test]
fn a_preset_replaces_the_choice_and_undo_brings_it_back() {
    use crate::state::Preset;
    let mut s = state();
    scenes::results(&mut s);
    // Ao abrir, o que vem marcado é a escolha rápida.
    assert_eq!(s.chosen_preset(), Some(Preset::Quick));
    s.memory.confirmed(vec!["npm".into(), "p1".into()]);
    s.toggle("claude");
    s.toggle("npm");
    assert_eq!(s.chosen_preset(), None);
    let mine = s.checked.clone();
    s.search = rune::TextEdit::new("npm");
    s.choose(Preset::Last);
    assert!(s.checked.iter().eq(["npm", "p1"]) && s.search.text.is_empty());
    assert_eq!(s.chosen_preset(), Some(Preset::Last));
    s.undo_choice();
    assert!(s.checked == mine && !s.can_undo_choice());
    // Desmarcado pela pessoa antes da troca continua recusado: a meta não o marca.
    s.aim(30 * GB);
    assert!(!s.checked.contains("npm") && s.chosen_preset().is_none());

    // Trocar com uma meta ligada também tira o que a meta marcou, e mexer numa linha encerra o "Desfazer".
    s.choose(Preset::Quick);
    assert!(s.goal.is_none() && !s.checked.contains("claude") && !s.checked.contains("p1"));
    assert!(s.can_undo_choice());
    s.toggle("p2");
    assert!(!s.can_undo_choice());
    // Com a lista ainda sendo medida não há o que trocar.
    s.analyzing = Some(Default::default());
    s.choose(Preset::Last);
    assert!(s.checked.contains("p2"));
}

/// Mudar um ajuste refaz a lista; o que a escolha pronta deixou de fora não volta marcado.
#[test]
fn a_preset_survives_the_list_being_redone() {
    use crate::state::Preset;
    let mut rt = show(scenes::results, (1080.0, 740.0), true);
    let items = rt.state.items.clone();
    rt.state.memory.confirmed(vec!["npm".into(), "p1".into()]);
    rt.state.choose(Preset::Last);
    rt.update(|s, tx| s.set_protected(vec![r"C:\meu".into()], tx));
    let s = &mut rt.state;
    s.forget(true);
    for i in items {
        s.on_analyze(AnalyzeEvent::Item(Box::new(i)));
    }
    s.on_analyzed(true);
    assert!(s.checked.iter().eq(["npm", "p1"]));
}

/// O cache de compilação de um projeto vem marcado sozinho: refazer a lista por outro prazo não pode desfazer a recusa.
#[test]
fn another_limit_never_selects_again_what_was_left_out() {
    let mut rt = show(scenes::results, (1080.0, 740.0), true);
    let cache = rt.state.items.iter_mut().find(|i| i.id == "p2").unwrap();
    (cache.risk, cache.preselect) = (faxina_core::Risk::Safe, true);
    let items = rt.state.items.clone();
    // Refaz a lista como a análise faria: inteira, ou só os projetos.
    let redo = |s: &mut State, whole: bool| {
        s.forget(whole);
        for i in &items {
            if whole || i.group == faxina_core::Group::Projects {
                s.on_analyze(AnalyzeEvent::Item(Box::new(i.clone())));
            }
        }
        s.on_analyzed(true);
    };
    let has = |rt: &Runtime<State>, id: &str| rt.state.checked.contains(id);
    // Marcado, volta marcado.
    rt.state.toggle("p2");
    rt.update(|s, tx| s.set_limits(vec![(r"C:\a".into(), 60)], tx));
    redo(&mut rt.state, false);
    assert!(has(&rt, "p2"));
    // Recusado, continua recusado, também para a meta de espaço.
    rt.state.toggle("p2");
    rt.update(|s, tx| s.set_limits(vec![(r"C:\a".into(), 90)], tx));
    redo(&mut rt.state, false);
    assert!(!has(&rt, "p2"));
    rt.state.aim(30 * GB);
    assert!(!has(&rt, "p2"));
    rt.state.drop_goal();
    // No meio da primeira análise, a lista toda recomeça, e as escolhas ficam.
    assert!(has(&rt, "temp"));
    rt.state.toggle("temp");
    rt.state.partial = true;
    rt.update(|s, tx| s.set_days(60, tx));
    redo(&mut rt.state, true);
    assert!(!has(&rt, "temp") && !has(&rt, "p2") && has(&rt, "uv"));
    // "Analisar de novo", sim, começa do zero.
    rt.update(|s, tx| s.set_days(30, tx));
    redo(&mut rt.state, true);
    assert!(has(&rt, "temp") && has(&rt, "p2"));
}

/// "Tentar de novo" guarda só o que faltou. Mudar um ajuste ali não pode trazer de volta escolhas de antes da limpeza.
#[test]
fn a_setting_changed_while_trying_again_starts_a_new_list() {
    let mut rt = show(scenes::results, (1080.0, 740.0), true);
    let temp = rt.state.items.iter().find(|i| i.id == "temp").unwrap();
    let temp = Box::new(temp.clone());
    rt.state.toggle("temp");
    rt.state.toggle("temp");
    rt.update(|s, tx| s.finish(Default::default(), tx));
    (rt.state.partial, rt.state.again) = (true, true);
    rt.state.flow = Flow::Pick;
    rt.state.checked.insert("temp".into());
    rt.update(|s, tx| s.set_days(60, tx));
    rt.state.forget(true);
    assert!(rt.state.checked.is_empty());
    rt.state.on_analyze(AnalyzeEvent::Item(temp));
    assert!(rt.state.checked.contains("temp"));
}

#[test]
fn a_ready_choice_with_nothing_to_select_says_why() {
    let mut rt = show(scenes::results, (1080.0, 740.0), true);
    let why = "Nada na lista pode ser marcado assim agora.";
    let said = |rt: &Runtime<State>| format!("{:?}", rt.elements()).contains(why);
    assert!(!said(&rt));
    // Enquanto simula, escolher não faz nada: o controle não pode parecer ativo.
    let off = |rt: &Runtime<State>| {
        let mut all = rt.elements().into_iter();
        all.find(|e| e.key.as_deref() == Some("preset-0"))
            .unwrap()
            .disabled
    };
    assert!(!off(&rt));
    rt.update(|s, _| s.flow = Flow::Simulating);
    rt.frame(1.0);
    assert!(off(&rt) && !said(&rt));
    rt.update(|s, _| {
        s.flow = Flow::Pick;
        s.items.iter_mut().for_each(|i| i.preselect = false);
    });
    rt.frame(1.0);
    assert!(said(&rt));
}

/// Medidas e escolhas guardadas não dizem nada enquanto falta analisar: a tela tem de dizer que falta.
#[test]
fn an_empty_growth_list_says_what_is_missing() {
    let mut rt = show(scenes::history, (1080.0, 740.0), true);
    let mut said = |change: fn(&mut State), what: &str| {
        rt.update(|s, _| change(s));
        rt.frame(1.0);
        format!("{:?}", rt.elements()).contains(what)
    };
    let none = "Aparece quando uma análise feita em outro dia";
    assert!(said(|s| s.items.clear(), none));
    let again = "Analise de novo, em Limpeza, para ver o que cresceu.";
    assert!(said(|s| s.partial = true, again));
    let wait = "Espere a análise terminar para ver o que cresceu.";
    assert!(said(|s| s.analyzing = Some(Default::default()), wait));
}

#[test]
fn a_cleanup_is_remembered_when_confirmed_and_when_it_ends() {
    let mut rt = show(scenes::review, (1080.0, 740.0), true);
    // Olhar a simulação não é escolher.
    assert!(rt.state.approved().is_none() && rt.state.memory.last().is_none());
    rt.state.confirm = true;
    let plan = rt.state.approved().unwrap();
    let ids: Vec<_> = plan.steps.iter().map(|p| p.item.id.clone()).collect();
    assert_eq!(rt.state.memory.last().unwrap().1, ids);

    // Tentar de novo o que faltou não troca a escolha pelo pedaço que falhou.
    let mut s = state();
    scenes::review(&mut s);
    s.memory.confirmed(vec!["a".into(), "b".into()]);
    (s.again, s.confirm) = (true, true);
    assert!(s.approved().is_some());
    assert_eq!(s.memory.last().unwrap().1, ["a", "b"]);

    let mut rt = show(scenes::done, (1080.0, 740.0), true);
    let Flow::Done(r, _) = std::mem::replace(&mut rt.state.flow, Flow::Pick) else {
        panic!()
    };
    let freed: u64 = r.steps.iter().map(|x| x.freed).sum();
    assert!(freed > 0 && rt.state.memory.months().is_empty());
    rt.update(|s, tx| s.finish(r, tx));
    assert_eq!(rt.state.memory.months()[0].1, freed);
}

fn scene(name: &str) -> fn(&mut State) {
    scenes::ALL.iter().find(|x| x.0 == name).unwrap().1
}
/// O que o leitor de tela diz do elemento com esta chave.
fn spoken(rt: &Runtime<State>, key: &str) -> String {
    let mut all = rt.elements().into_iter();
    all.find(|e| e.key.as_deref() == Some(key))
        .and_then(|e| e.label)
        .unwrap_or_default()
}

#[test]
fn the_map_is_walked_with_the_keyboard() {
    let mut rt = show(scene("mapa"), (1080.0, 740.0), true);
    // Sobe de AppData: o foco fica no bloco de onde se saiu.
    press(&mut rt, Key::Backspace, false);
    assert_eq!((rt.state.explore.at, focus(&rt)), (5, "m-7".into()));
    // Desce de novo: o foco vai para o maior bloco que abre, e as setas andam entre eles.
    press(&mut rt, Key::Enter, false);
    assert_eq!((rt.state.explore.at, focus(&rt)), (7, "m-9".into()));
    press(&mut rt, Key::Right, false);
    assert_eq!(focus(&rt), "m-10");
    // Em uma pasta sem subpastas o foco não se perde.
    press(&mut rt, Key::Enter, false);
    assert_eq!((rt.state.explore.at, focus(&rt)), (10, "tab-map".into()));
    press(&mut rt, Key::Left, true);
    assert_eq!((rt.state.explore.at, focus(&rt)), (7, "m-10".into()));
    // Outro disco e outra varredura não trocam o jeito de ver.
    rt.state.pick_drive('D');
    assert_eq!(rt.state.show, Show::Map);
}

#[test]
fn the_rest_opens_the_list_where_the_map_stopped() {
    let equal = |s: &mut State| {
        scenes::many_folders(s, 90);
        let t = std::sync::Arc::make_mut(s.explore.tree.as_mut().unwrap());
        t.folders[2].physical = 90 << 20;
        for id in t.folders[2].children.clone() {
            t.folders[id as usize].physical = 1 << 20;
        }
        // Uma pasta vazia não conta, e a última que ocupa espaço está na lista da Limpeza.
        let last = t.folders[2].children[89];
        let mut empty = t.folders[last as usize].clone();
        empty.physical = 0;
        t.folders.push(empty);
        t.folders[2].children.push(last + 1);
        let mark = crate::map::Mark {
            bytes: 1 << 20,
            whole: true,
        };
        s.explore.marks = Some([(last, mark)].into());
    };
    let mut rt = show(equal, (1080.0, 740.0), true);
    let m = crate::map::layout(
        rt.state.explore.tree.as_ref().unwrap(),
        2,
        rt.state.map_area.get(),
    );
    assert!(m.shown > 10 && m.rest == Some((90 - m.shown, (90 - m.shown as u64) << 20)));
    assert_eq!(
        spoken(&rt, "m-rest"),
        format!(
            "Mais {0} pastas, {0} MB, até 1,0 MB dá para limpar",
            90 - m.shown
        )
    );
    rt.update(|_, tx| tx.focus("m-rest", true));
    rt.frame(1.0 / 60.0);
    press(&mut rt, Key::Enter, false);
    assert_eq!(rt.state.show, Show::Folders);
    assert_eq!(focus(&rt), m.shown.to_string());
}

#[test]
fn folders_left_out_offer_the_scan_that_reads_them() {
    let seen = |of: fn(&mut State)| {
        let rt = show(of, (1080.0, 740.0), true);
        let button = rt
            .elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("rescan-turbo"));
        (format!("{:?}", rt.elements()), button)
    };
    let (said, button) = seen(scenes::missing);
    assert!(said.contains("214 pastas") && said.contains("Cerca de 20,0 GB") && button);
    // Sem diferença que valha dizer, ou com tamanhos de antes de uma limpeza, só a contagem.
    assert!(!seen(scenes::tree).0.contains("Cerca de"));
    let old = |s: &mut State| {
        scenes::missing(s);
        s.explore.old = true;
    };
    assert!(!seen(old).0.contains("Cerca de"));
    // Com permissão, o que falta não é permissão.
    let (said, button) = seen(scene("pastas-com-permissao"));
    assert!(said.contains("3 registros do disco") && !said.contains("permissão") && !button);
    // Só o índice de um disco NTFS pode ser lido assim.
    let fat = |s: &mut State| {
        scenes::missing(s);
        s.volumes[0].ntfs = false;
    };
    assert!(!seen(fat).1);
}

/// Confirma a simulação e termina a limpeza como na cena "relatorio": "temp" pela metade, "uv" com erro, o resto inteiro.
fn cleaned(before: fn(&mut State)) -> Runtime<State> {
    let mut rt = show(scenes::review, (1080.0, 1700.0), true);
    rt.update(move |s, tx| {
        before(s);
        s.confirm = true;
        let plan = s.approved().unwrap();
        s.asked = plan.steps.into_iter().map(|p| p.item).collect();
        let mut sample = state();
        scenes::done(&mut sample);
        let Flow::Done(report, _) = sample.flow else {
            unreachable!()
        };
        s.analyzing = None;
        s.finish(report, tx);
    });
    rt.frame(1.0);
    rt.settle_all();
    rt
}
fn listed(s: &State) -> Vec<&str> {
    let mut ids: Vec<&str> = s.items.iter().map(|i| i.id.as_str()).collect();
    ids.sort();
    ids
}

#[test]
fn the_list_comes_back_after_a_cleanup_without_what_left() {
    // O npm saiu inteiro e levou o que estava dentro dele; do temp saiu só uma parte.
    let mut rt = cleaned(|s| {
        let at = |path: &str, whole| faxina_core::Place {
            path: path.into(),
            bytes: 1 << 30,
            whole,
        };
        let mut put = |id: &str, places| {
            s.items.iter_mut().find(|i| i.id == id).unwrap().places = places;
        };
        put("npm", vec![at(r"C:\npm", true)]);
        put("lixeira", vec![at(r"c:\NPM\sub", true)]);
        put("edge", vec![at(r"C:\npm\a", true), at(r"C:\npm2", true)]);
        put("temp", vec![at(r"C:\temp", true)]);
    });
    assert!(rt.state.items.is_empty() && rt.state.can_return());
    rt.click("return");
    rt.frame(1.0);
    rt.settle_all();
    let s = &rt.state;
    assert!(matches!(s.flow, Flow::Pick) && s.checked.is_empty() && !s.outdated());
    let left = [
        "avd",
        "docker",
        "edge",
        "p2",
        "temp",
        "unused:roaming:editor-antigo",
        "uv",
    ];
    assert_eq!(listed(s), left);
    let one = |id: &str| s.items.iter().find(|i| i.id == id).unwrap();
    assert_eq!(one("edge").size, Size::UpTo(1 << 30));
    assert!(one("edge").places.len() == 1 && one("temp").places.is_empty());
    // O que ficou pela metade só tem um teto, até a simulação medir de novo.
    let size = |id: &str| s.items.iter().find(|i| i.id == id).unwrap().size;
    assert!(!matches!(size("temp"), Size::Exact(_)) && matches!(size("p2"), Size::Exact(_)));
    // As duas etapas são uma limpeza só em "Igual à última".
    rt.update(|s, _| {
        s.toggle("p2");
        assert!(s.can_simulate());
        s.flow = Flow::Review(Plan {
            steps: vec![],
            estimate: 0,
        });
        s.confirm = true;
        s.approved().unwrap();
    });
    let last = &rt.state.memory.last().unwrap().1;
    assert!(last.contains(&"npm".into()) && last.contains(&"biome".into()));
}

#[test]
fn an_unfinished_or_outdated_list_does_not_come_back() {
    assert!(
        !cleaned(|s| s.analyzing = Some(Default::default()))
            .state
            .can_return()
    );
    assert!(!cleaned(|s| s.partial = true).state.can_return());
    let mut rt = cleaned(|_| {});
    rt.update(|s, tx| s.set_days(60, tx));
    assert!(!rt.state.can_return());
    rt.update(|s, tx| s.return_to_list(tx));
    assert!(matches!(rt.state.flow, Flow::Done(..)));
}

#[test]
fn giving_up_a_retry_leaves_the_whole_list() {
    let mut rt = cleaned(|_| {});
    rt.update(|s, _| {
        let Flow::Done(r, _) = &s.flow else {
            unreachable!()
        };
        let items: Vec<_> = s.unfinished(r).into_iter().cloned().collect();
        s.list_again(&items);
    });
    let s = &rt.state;
    assert!(s.items.len() == 8 && s.checked.len() == 2 && !s.outdated() && s.again);
    // Com um ajuste novo a lista não vale mais: fica só o que faltou, como antes.
    let mut rt = cleaned(|_| {});
    rt.update(|s, tx| {
        s.set_days(60, tx);
        let one = s.asked[..1].to_vec();
        s.list_again(&one);
    });
    assert!(rt.state.items.len() == 1 && rt.state.partial);
}

#[test]
fn missing_project_folders_are_told_and_lead_to_settings() {
    let row = |rt: &Runtime<State>| {
        let mut all = rt.elements().into_iter();
        all.any(|e| e.key.as_deref() == Some("pick-roots"))
    };
    let mut rt = show(scenes::without_projects, (1080.0, 1700.0), true);
    assert!(row(&rt));
    // Só depois de procurar, e só para quem quer ver os projetos.
    type Change = fn(&mut State);
    let hide: [(Change, Change); 4] = [
        (
            |s| s.analyzing = Some(Default::default()),
            |s| s.analyzing = None,
        ),
        (|s| s.stale = true, |s| s.stale = false),
        (
            |s| s.show_group(Group::Projects, false),
            |s| s.show_all_groups(),
        ),
        (
            |s| s.detected = vec!["C:/projetos".into()],
            |s| s.detected.clear(),
        ),
    ];
    for (on, off) in hide {
        rt.update(move |s, _| on(s));
        rt.frame(1.0);
        rt.settle_all();
        assert!(!row(&rt));
        rt.update(move |s, _| off(s));
        rt.frame(1.0);
        rt.settle_all();
        assert!(row(&rt));
    }
    rt.click("pick-roots");
    rt.frame(0.0);
    rt.settle_all();
    assert_eq!(focus(&rt), "roots-add");
    let said = |rt: &Runtime<State>| {
        format!("{:?}", rt.elements()).contains("Nenhuma pasta encontrada automaticamente.")
    };
    assert!(said(&rt));
    // Tirar todas as pastas é escolha da pessoa: ali a frase é outra.
    rt.update(|s, _| s.roots = Some(vec![]));
    rt.frame(1.0);
    assert!(!said(&rt));
}

#[test]
fn a_rule_says_what_it_found() {
    let mut rt = show(scenes::rules, (1080.0, 1700.0), true);
    let seen = |rt: &mut Runtime<State>, change: fn(&mut State)| {
        rt.update(move |s, _| change(s));
        rt.frame(1.0);
        format!("{:?}", rt.elements())
    };
    let said = seen(&mut rt, |_| {});
    assert!(said.contains("2 projetos, 1,2 GB") && said.contains("Nada para limpar agora"));
    let said = seen(&mut rt, |s| {
        let it = s.items.iter_mut().find(|i| i.id.starts_with("rule/"));
        it.unwrap().size = Size::UpTo(GB);
    });
    assert!(said.contains("2 projetos, até 1,3 GB"));
    let said = seen(&mut rt, |s| s.analyzing = Some(Default::default()));
    assert!(said.contains("Procurando…") && !said.contains("projetos, até"));
    // Com a lista incompleta, "nada" seria mentira.
    let quiet: [fn(&mut State); 3] = [
        |s| (s.analyzing, s.stale) = (None, true),
        |s| {
            s.stale = false;
            s.hidden.insert(Group::Projects);
        },
        |s| {
            s.hidden.clear();
            s.flow = Flow::Done(Default::default(), vec![]);
        },
    ];
    for change in quiet {
        let said = seen(&mut rt, change);
        assert!(!said.contains("projetos, até") && !said.contains("Nada para limpar agora"));
    }
}

/// O nome da pasta de cada marca, com quanto dela pode sair.
fn painted(s: &State) -> Vec<(String, u64)> {
    let t = s.explore.tree.as_ref().unwrap();
    let all = s.explore.marks.iter().flatten();
    let mut all: Vec<_> = all
        .map(|(id, m)| (t.folders[*id as usize].name.to_string(), m.bytes))
        .collect();
    all.sort();
    all
}

#[test]
fn what_loses_data_or_cannot_be_picked_has_no_mark() {
    let mut s = state();
    scene("mapa")(&mut s);
    let has = |s: &State, name: &str| painted(s).iter().any(|x| x.0 == name);
    assert!(has(&s, "Temp") && has(&s, "Microsoft") && has(&s, "Roaming"));
    s.show_group(Group::Browsers, false);
    assert!(has(&s, "Temp") && !has(&s, "Microsoft"));
    s.show_all_groups();
    for i in &mut s.items {
        match i.id.as_str() {
            "temp" => i.blocked = Some(Text::same("x")),
            "biome" => i.risk = Risk::Loss,
            _ => {}
        }
    }
    s.paint();
    assert!(has(&s, "Microsoft") && !has(&s, "Temp") && !has(&s, "Roaming"));
}

#[test]
fn an_unfinished_list_paints_nothing() {
    let mut s = state();
    scene("mapa")(&mut s);
    assert!(!painted(&s).is_empty());
    s.forget(true);
    assert!(s.explore.marks.is_none());
    let mut s = state();
    scene("mapa")(&mut s);
    s.analyzing = Some(Default::default());
    s.paint();
    assert!(s.explore.marks.is_none());
    // Quando a análise termina, a varredura que já estava aberta ganha as cores.
    let mut s = state();
    scenes::tree(&mut s);
    scenes::results(&mut s);
    assert!(!painted(&s).is_empty());
}

#[test]
fn a_cleanup_makes_every_scan_old() {
    let after = |freed: u64| {
        let mut rt = show(scene("mapa"), (1080.0, 740.0), true);
        rt.state.explore.letter = 'C';
        rt.state.pick_drive('D');
        scenes::tree(&mut rt.state);
        let step = StepResult {
            freed,
            ..Default::default()
        };
        let report = faxina_core::Report {
            steps: vec![step],
            ..Default::default()
        };
        rt.update(|s, tx| s.finish(report, tx));
        rt.state
    };
    let mut s = after(1);
    assert!(s.explore.old && s.explore.marks.is_none() && s.scans[&'C'].old);
    // Nem com a lista refeita: os tamanhos do mapa continuam os de antes.
    scenes::results(&mut s);
    assert!(s.explore.marks.is_none());
    // Uma varredura no meio da limpeza viu parte do disco antes dela.
    let mut rt = show(scenes::scanning, (1080.0, 740.0), true);
    let step = StepResult {
        removed: 1,
        ..Default::default()
    };
    let report = faxina_core::Report {
        steps: vec![step],
        ..Default::default()
    };
    rt.update(|s, tx| s.finish(report, tx));
    assert!(rt.state.explore.old);
    // Uma limpeza que não tirou nada não muda tamanho nenhum.
    let s = after(0);
    assert!(!s.explore.old && !s.scans[&'C'].old);
}

#[test]
fn the_list_says_what_the_map_paints() {
    let at = |name: &str| show(scene(name), (1080.0, 740.0), true);
    let (map, list) = (at("mapa"), at("pastas-limpaveis"));
    let said = spoken(&map, "m-9");
    assert_eq!(said, "Local, 104,0 GB, até 17,9 GB dá para limpar");
    assert!(spoken(&list, "0").ends_with("104,0 GB, até 17,9 GB dá para limpar"));
    // E escrito na tela, não só dito.
    for rt in [&map, &list] {
        let seen = format!("{:?}", rt.elements());
        assert!(seen.contains("\"até 17,9 GB dá para limpar\""));
    }
    // Sem nada para limpar, nada é prometido.
    assert_eq!(spoken(&map, "m-11"), "LocalLow, 1,2 GB");
}

#[test]
fn the_blue_leads_to_its_items_in_the_list() {
    let mut rt = show(scene("mapa"), (1080.0, 740.0), true);
    let before = rt.state.checked.clone();
    // A pasta aberta no Explorar e o que a Limpeza tem nela.
    let blue = rt.state.explore.marks.as_ref().unwrap();
    assert!(blue.contains_key(&rt.state.explore.at));
    let named = format!("{:?}", rt.elements());
    assert!(
        named.contains("dá para limpar · Cópias repetidas do Biome"),
        "{named}"
    );
    rt.click("to-clean");
    rt.frame(1.0);
    rt.settle_all();
    assert_eq!(focus(&rt), "input");
    let s = &rt.state;
    assert!(s.screen == Screen::Clean && s.checked == before);
    let rows: Vec<&str> = s.rows().map(|i| i.id.as_str()).collect();
    assert!(rows.contains(&"temp") && rows.contains(&"biome") && rows.len() < s.items.len());
    // Vale o caminho inteiro de uma pasta, e não um pedaço do nome dela.
    let found = |s: &mut State, path: &str| {
        s.search = rune::TextEdit::new(path);
        s.rows().any(|i| i.id == "temp")
    };
    let s = &mut rt.state;
    assert!(found(s, r"c:\users\ANA\AppData\Local\Temp\bun-1234\"));
    assert!(!found(s, r"C:\Users\ana\AppData\Local\Tem"));
}

#[test]
fn only_a_folder_with_blue_and_an_open_list_lead_to_clean_up() {
    let has = |change: fn(&mut State)| {
        let mut rt = show(scene("mapa"), (1080.0, 740.0), true);
        rt.update(move |s, _| change(s));
        rt.frame(1.0);
        let mut all = rt.elements().into_iter();
        all.any(|e| e.key.as_deref() == Some("to-clean"))
    };
    assert!(has(|_| {}));
    assert!(!has(|s| s.explore.marks = Some([].into())));
    assert!(!has(|s| s.explore.marks = None));
    assert!(!has(|s| s.flow = Flow::Done(Default::default(), vec![])));
    assert!(!has(|s| s.show = Show::Files));
}

#[test]
fn history_opens_the_item_in_the_list() {
    let mut rt = show(scenes::history, (1080.0, 1600.0), true);
    let before = rt.state.checked.clone();
    rt.click("go");
    rt.frame(1.0);
    rt.settle_all();
    assert_eq!(focus(&rt), "more");
    let s = &rt.state;
    let open = s.open.clone().unwrap();
    assert!(s.screen == Screen::Clean && s.checked == before);
    assert!(s.rows().any(|i| i.id == open));
    // Na menor janela o item fica bem abaixo do começo da lista.
    let mut rt = show(scenes::history, crate::ui::SMALLEST, true);
    rt.click("go");
    rt.frame(1.0);
    rt.settle_all();
    let rect = |key: &str| {
        let mut all = rt.elements().into_iter();
        all.find(|e| e.key.as_deref() == Some(key)).unwrap().rect
    };
    let ([_, y, _, h], [_, top, _, tall]) = (rect(&format!("i-{open}")), rect("list"));
    assert!(
        y >= top - 1.0 && y + h <= top + tall + 1.0,
        "{y} {h} em {top} {tall}"
    );
    // O que não está na lista de agora não leva a lugar nenhum.
    let mut rt = show(scenes::history, (1080.0, 1600.0), true);
    rt.update(|s, _| s.items.clear());
    rt.frame(1.0);
    let mut all = rt.elements().into_iter();
    assert!(!all.any(|e| e.key.as_deref() == Some("go")));
}

#[test]
fn the_map_can_be_read_in_both_themes() {
    for dark in [true, false] {
        let k = crate::theme::kit(dark);
        let apart = |a: Color, b: Color, min: f32| {
            let light = |c: Color| c.luminance() + 0.05;
            let (a, b) = (light(a), light(b));
            assert!(a.max(b) / a.min(b) >= min, "escuro: {dark}, {}", a / b);
        };
        let (gray, blue) = (crate::theme::track(&k), k.c.bg_icon_button_contrast);
        for on in [blue, crate::theme::pointed(&k, true)] {
            apart(k.c.submit_fg, on, 4.5);
        }
        for on in [gray, crate::theme::pointed(&k, false)] {
            apart(k.c.text_muted, on, 4.5);
        }
        apart(k.c.bg_accent, gray, 3.0);
    }
}

/// Uma pasta com estas subpastas e o resto em arquivos soltos, aberta no mapa.
fn mapped(s: &mut State, sizes: &[u64], loose: u64) {
    scenes::many_folders(s, sizes.len() as u32);
    let t = std::sync::Arc::make_mut(s.explore.tree.as_mut().unwrap());
    t.folders[2].physical = sizes.iter().sum::<u64>() + loose;
    for (id, bytes) in t.folders[2].children.clone().into_iter().zip(sizes) {
        t.folders[id as usize].physical = *bytes;
    }
}

#[test]
fn a_sliver_of_loose_files_stays_inside_the_map() {
    for sizes in [&[9 * GB, 5 * GB, 2 * GB][..], &[40 * GB, 3 * GB]] {
        let rt = show(|_| {}, (1080.0, 740.0), true);
        let mut rt = rt;
        rt.update(|s, _| mapped(s, sizes, 3000));
        rt.frame(1.0);
        rt.settle_all();
        let rect = |key: &str| {
            let mut all = rt.elements().into_iter();
            all.find(|e| e.key.as_deref() == Some(key)).unwrap().rect
        };
        let ([x, y, w, h], [mx, my, mw, mh]) = (rect("m-loose"), rect("map"));
        assert!(
            x + w <= mx + mw + 1.0 && y + h <= my + mh + 1.0,
            "{sizes:?}"
        );
    }
}

#[test]
fn folders_too_small_to_draw_become_one_block() {
    let mut rt = show(|_| {}, (1080.0, 740.0), true);
    rt.update(|s, _| mapped(s, &[1 << 20; 3000], 0));
    rt.frame(1.0);
    assert_eq!(spoken(&rt, "m-rest"), "3.000 pastas, 2,9 GB");
}

/// Uma subpasta vazia sai com a pasta, mas "até 0 B dá para limpar" não diz nada.
#[test]
fn an_empty_folder_offers_nothing() {
    let mut rt = show(scenes::tree, (1080.0, 740.0), true);
    rt.update(|s, _| {
        let t = std::sync::Arc::make_mut(s.explore.tree.as_mut().unwrap());
        t.folders[16].physical = 0;
        (s.explore.at, s.show) = (12, Show::Folders);
        let (bytes, whole) = (12 * GB, true);
        s.explore.marks = Some([(12, crate::map::Mark { bytes, whole })].into());
    });
    rt.frame(1.0);
    let shown = format!("{:?}", rt.elements());
    assert!(shown.contains("npm-cache") && !shown.contains("0 B dá para limpar"));
    assert!(shown.contains("Esta pasta inteira está na lista da Limpeza."));
    // Sem nada para apagar ali, a tela não diz que a Limpeza não conhece a pasta.
    rt.update(|s, _| s.explore.marks = Some([].into()));
    rt.frame(1.0);
    let shown = format!("{:?}", rt.elements());
    assert!(shown.contains("O que perde dados ou está bloqueado aparece só em Limpeza."));
}

/// A busca de ações faz tudo, menos apagar: em nenhuma tela ela confirma, começa uma limpeza ou marca um item que perde
/// dados.
#[test]
fn no_action_deletes_or_confirms_from_any_screen() {
    let losing = |s: &State| -> Vec<String> {
        let lose = |i: &&faxina_core::Item| i.risk == faxina_core::Risk::Loss || i.by_hand;
        s.chosen().filter(lose).map(|i| i.id.clone()).collect()
    };
    for (scene, of) in scenes::ALL {
        let mut names = vec![];
        for i in 0.. {
            let mut s = state();
            of(&mut s);
            let mut rt = Runtime::new(s, view, (860.0, 480.0), Env::new(true, 1.0));
            let (confirm, before) = (rt.state.confirm, losing(&rt.state));
            let cleaning = matches!(rt.state.flow, Flow::Cleaning(_));
            let mut all = actions(&rt.state);
            if i >= all.len() {
                break;
            }
            let a = all.swap_remove(i);
            names.push(a.name.clone());
            // Estas duas só abrem outro programa.
            let opens = ["registros", "records", "vers"];
            if opens.iter().any(|x| a.name.contains(x)) {
                continue;
            }
            rt.update(move |s, tx| (a.run)(s, tx));
            let s = &rt.state;
            let was = format!("{scene}: {}", names[i]);
            assert!(confirm || !s.confirm, "{was}");
            assert_eq!(matches!(s.flow, Flow::Cleaning(_)), cleaning, "{was}");
            let new = losing(s).into_iter().find(|id| !before.contains(id));
            assert!(
                new.is_none() || names[i].contains("esfazer"),
                "{was}: {new:?}"
            );
        }
        let total = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), total, "nomes repetidos em {scene}");
        let deletes = |n: &&String| n.contains("pagar") || n.to_lowercase().contains("delete");
        assert_eq!(names.iter().find(deletes), None);
    }
}

#[test]
fn the_action_search_works_from_the_keyboard_alone() {
    let mut rt = show(scenes::results, (860.0, 480.0), true);
    let at = |rt: &Runtime<State>| {
        let p = rt.state.palette.as_ref()?;
        let mut shown = crate::ui::matching(&rt.state, &p.find.text).into_iter();
        shown.position(|a| a.name == p.at)
    };
    press(&mut rt, Key::Command('k'), false);
    rt.frame(1.0);
    rt.settle_all();
    assert_eq!(at(&rt), Some(0));
    // A seta para cima dá a volta, e a linha marcada fica à vista.
    press(&mut rt, Key::Up, false);
    rt.frame(2.0);
    rt.settle_all();
    let last = actions(&rt.state).len() - 1;
    assert_eq!(at(&rt), Some(last));
    let rect = |rt: &Runtime<State>, key: &str| {
        let mut all = rt.elements().into_iter();
        all.find(|e| e.key.as_deref() == Some(key)).unwrap().rect
    };
    let (line, list) = (rect(&rt, &format!("act-{last}")), rect(&rt, "palette-list"));
    assert!(
        line[1] + line[3] <= list[1] + list[3] + 1.0,
        "{line:?} {list:?}"
    );
    // Uma letra ainda deixa mais linhas do que cabem: a marcada volta ao começo, à vista.
    press(&mut rt, Key::Text("a".into()), false);
    rt.frame(2.5);
    rt.settle_all();
    let (line, list) = (rect(&rt, "act-0"), rect(&rt, "palette-list"));
    assert!(
        at(&rt) == Some(0) && line[1] >= list[1] - 1.0,
        "{line:?} {list:?}"
    );
    press(&mut rt, Key::Backspace, false);
    // Escrever procura, sem acento e fora de ordem, e volta ao começo.
    for c in "historico ir".chars() {
        press(&mut rt, Key::Text(c.to_string()), false);
    }
    rt.frame(3.0);
    assert_eq!(at(&rt), Some(0));
    press(&mut rt, Key::Enter, false);
    assert!(rt.state.palette.is_none());
    assert_eq!(rt.state.screen, crate::state::Screen::History);
}

/// Atrás da busca aberta há uma simulação e uma pasta: Esc, Backspace e os atalhos não podem mexer nelas.
#[test]
fn keys_stay_inside_the_action_search_and_the_confirmation() {
    let mut rt = show(scenes::review, (860.0, 480.0), true);
    press(&mut rt, Key::Command('k'), false);
    rt.frame(1.0);
    press(&mut rt, Key::Command('1'), false);
    press(&mut rt, Key::Backspace, false);
    press(&mut rt, Key::Escape, false);
    assert!(rt.state.palette.is_none() && matches!(rt.state.flow, Flow::Review(_)));
    // Por cima da confirmação, nada abre nem troca de tela.
    rt.state.confirm = true;
    rt.frame(2.0);
    for c in ['k', '2', 'r'] {
        press(&mut rt, Key::Command(c), false);
    }
    let s = &rt.state;
    assert!(s.palette.is_none() && s.screen == crate::state::Screen::Clean && s.confirm);

    let mut rt = show(scenes::results, (860.0, 480.0), true);
    press(&mut rt, Key::Command('5'), false);
    assert_eq!(rt.state.screen, crate::state::Screen::Settings);
}

/// Uma ação que deixou de valer entre a tela e o Enter não faz nada.
#[test]
fn what_cannot_be_done_now_is_not_offered() {
    let has = |s: &State, find: &str| !acts(s, find).is_empty();
    let mut rt = show(scenes::cleaning, (860.0, 480.0), true);
    let s = &mut rt.state;
    for no in ["analisar", "simular", "meta", "ocultar", "parado depois"] {
        assert!(!has(s, no), "{no}");
    }
    assert!(has(s, "ir explorar") && has(s, "tema"));
    let mut s = state();
    scenes::results(&mut s);
    assert!(has(&s, "simular") && has(&s, "analisar"));
    s.checked.clear();
    assert!(!has(&s, "simular"));
}

fn found(rt: &mut Runtime<State>, stuck: Option<usize>) {
    let c = faxina_core::checkup::Checkup {
        stuck,
        ..Default::default()
    };
    rt.update(|s, tx| s.checked_up(c, tx));
    rt.frame(1.0);
    rt.settle_all();
}

/// O resultado só diz o que o teste provou, e só ensina a resolver quando há o que resolver.
#[test]
fn the_checkup_says_only_what_it_found() {
    let mut rt = show(scene("checkup"), (1080.0, 740.0), true);
    let has = |rt: &Runtime<State>, key: &str| {
        let mut all = rt.elements().into_iter();
        all.any(|e| e.key.as_deref() == Some(key))
    };
    assert!(!has(&rt, "result"));
    for (stuck, title, todo) in [
        (Some(0), "Os programas que fecham saem da memória", false),
        (
            Some(3),
            "Ainda não dá para dizer se os programas saem",
            false,
        ),
        (
            Some(18),
            "Programas que já fecharam continuam na memória",
            true,
        ),
        (None, "Não deu para testar agora", false),
    ] {
        rt.state.checking = true;
        found(&mut rt, stuck);
        assert!(!rt.state.checking && has(&rt, "result"), "{stuck:?}");
        assert!(format!("{:?}", rt.elements()).contains(title), "{title}");
        assert_eq!(has(&rt, "todo"), todo, "{stuck:?}");
    }
}

/// O nome interno não diz nada a ninguém, e `wsl --shutdown` fecha mais do que parece: a tela avisa.
#[test]
fn the_checkup_names_what_uses_memory() {
    let rt = show(scene("checkup-certo"), (1080.0, 1500.0), true);
    let all = format!("{:?}", rt.elements());
    for there in [
        "WSL, o Linux",
        "Docker Desktop",
        "Microsoft Defender",
        "usava 380 MB",
    ] {
        assert!(all.contains(there), "{there}");
    }
    assert!(!all.contains("vmmemWSL") && !all.contains("MsMpEng"));
    // Só os primeiros: o sétimo aparece uma vez, no que abre com o Windows.
    assert!(!all.contains("4 processos"));
}

#[test]
fn a_disk_about_to_fill_is_told_on_both_screens() {
    for (name, there) in [
        ("enchendo", "cheio em cerca de"),
        ("historico-enchendo", "enche em cerca de"),
    ] {
        let rt = show(scene(name), (1080.0, 900.0), true);
        assert!(format!("{:?}", rt.elements()).contains(there), "{name}");
    }
}

/// Durante a limpeza ou outro check-up não começa um novo, nem pelo botão, nem pela busca de ações.
#[test]
fn a_checkup_waits_for_the_cleanup() {
    let offered = |s: &State| acts(s, "fazer check-up").len();
    let mut s = state();
    scenes::results(&mut s);
    assert!(s.can_check_up() && offered(&s) == 1);
    s.checking = true;
    assert!(!s.can_check_up() && offered(&s) == 0);
    s.checking = false;
    scenes::cleaning(&mut s);
    assert!(!s.can_check_up() && offered(&s) == 0);
}

#[test]
fn time_since_the_last_restart() {
    use crate::ui::checkup::lasting;
    let minutes = |n: u64| std::time::Duration::from_secs(n * 60);
    for (n, pt, en) in [
        (0, "0 minutos", "0 minutes"),
        (1, "1 minuto", "1 minute"),
        (60, "1 hora", "1 hour"),
        (125, "2 horas e 5 minutos", "2 hours and 5 minutes"),
        (1440 + 8 * 60 + 9, "1 dia e 8 horas", "1 day and 8 hours"),
        (3 * 1440, "3 dias", "3 days"),
    ] {
        assert_eq!(lasting(Lang::Pt, minutes(n)), pt);
        assert_eq!(lasting(Lang::En, minutes(n)), en);
    }
}

/// O que a tela diz, em todas as linhas de texto e rótulos.
fn says(rt: &Runtime<State>, what: &str) -> bool {
    format!("{:?}", rt.elements()).contains(what)
}

/// O relatório mostra em azul só o que voltou, e as três partes somam o disco.
#[test]
fn the_report_shows_what_came_back_apart_from_what_was_free() {
    let size = (1080.0, 900.0);
    let rt = show(scenes::done, size, true);
    assert!(says(
        &rt,
        "Disco C: 423,9 GB em uso, 23,6 GB de volta, 27,5 GB livres antes"
    ));
    // Nada voltou, ou o disco até encheu: sem azul, e todo o espaço livre numa parte só.
    let none = |s: &mut State| {
        scenes::done(s);
        let Flow::Done(r, _) = &mut s.flow else {
            panic!()
        };
        r.disks[0].before = r.disks[0].after + GB;
    };
    let rt = show(none, size, true);
    assert!(says(&rt, "0 B de volta, 51,1 GB livres") && !says(&rt, "Livre antes"));
}

/// A estimativa é um teto: o botão e a confirmação não podem prometer o número cheio.
#[test]
fn deleting_never_promises_the_whole_estimate() {
    let mut rt = show(scenes::review, (1080.0, 900.0), true);
    assert!(says(&rt, "Apagar até 28,1 GB") && !says(&rt, "Apagar 28,1 GB"));
    rt.click("delete");
    rt.frame(1.0 / 60.0);
    assert!(says(&rt, "Apagar até 28,1 GB?") && !says(&rt, "Apagar 28,1 GB?"));
}

#[test]
fn an_empty_list_leads_to_explore() {
    let empty = scenes::ALL.iter().find(|x| x.0 == "vazio").unwrap().1;
    let mut rt = show(empty, (1080.0, 740.0), true);
    assert!(says(&rt, "Nada marcado") && !says(&rt, "Marque o que quer limpar"));
    rt.click("open-explore");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.screen == Screen::Explore);
}
