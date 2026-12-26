use crate::lang::Lang;
use crate::record::Record;
use crate::scenes;
use crate::state::{Flow, State};
use crate::ui::view;
use faxina_core::{AnalyzeEvent, CleanEvent, Plan, Size};
use rune::prefs::Prefs;
use rune::{Env, Key, KeyEvent, Runtime};

fn state() -> State {
    State::new(Prefs::memory(), Lang::Pt)
}
fn show(scene: fn(&mut State), size: (f32, f32), dark: bool) -> Runtime<State> {
    let mut s = state();
    scene(&mut s);
    let mut rt = Runtime::new(s, view, size, Env::new(dark, 1.0)).strict_keys(true);
    rt.frame(0.0);
    rt.settle_all();
    rt
}

#[test]
fn every_scene_is_accessible_and_fits() {
    let mut bad = vec![];
    for (name, scene) in scenes::ALL {
        for size in [(860.0, 480.0), (1080.0, 660.0)] {
            let rt = show(*scene, size, true);
            bad.extend(rt.a11y_audit().iter().map(|i| format!("{name}: {i:?}")));
            bad.extend(
                rt.duplicate_keys()
                    .iter()
                    .map(|k| format!("{name}: chave repetida {k:?}")),
            );
            // RollingText relata 4 pontos por dentro, sem efeito na tela.
            bad.extend(
                rt.overflow_warnings()
                    .iter()
                    .map(|w| format!("{name}: {w:?}"))
                    .filter(|w| !w.contains("/lg-")),
            );
        }
    }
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
        s.on_analyzed();
        assert_eq!(order(&s) == before, touched);
    }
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
    let Flow::Done(r) = &s.flow else { panic!() };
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
    let r = s.broken(now);
    assert_eq!(r.steps.len(), 4);
    assert!(r.steps[..3].iter().all(|x| x.error.is_none()));
    assert!(r.steps[3].error.is_some() && r.steps[3].freed > 0);
    assert_eq!(r.disks[0].after - r.disks[0].before, 5 << 30);
    assert_eq!(s.unfinished(&r).len(), s.asked.len() - 3);
    assert!(matches!(s.flow, Flow::Pick) && s.can_close());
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
    let Flow::Done(report) = &s.flow else {
        panic!()
    };
    report.steps.iter().for_each(|x| r.step(x).unwrap());
    r.end(report).unwrap();
    let text = std::fs::read_to_string(&r.path).unwrap();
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
    assert!(left == 51 && r.path.exists() && last.path.exists());
    drop((r, last));
    std::fs::remove_dir_all(&dir).unwrap();
}
