use crate::lang::Lang;
use crate::scenes;
use crate::state::{Flow, State};
use crate::ui::view;
use faxina_core::{AnalyzeEvent, CleanEvent, Size};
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
        for size in [(860.0, 560.0), (1080.0, 740.0)] {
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
    model.id = "hf-model:x".into();
    s.items.push(model);
    for g in [faxina_core::Group::System, faxina_core::Group::Ai] {
        s.toggle_group(g);
    }
    assert!(
        s.checked.contains("temp")
            && !s.checked.contains("lixeira")
            && !s.checked.contains("claude")
            && !s.checked.contains("hf-model:x")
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
    rt.state.clean(); // sem confirmar não faz nada
    assert!(matches!(rt.state.flow, Flow::Review(_)));
    rt.click("delete");
    rt.frame(1.0 / 60.0);
    assert!(rt.state.confirm);
    rt.settle_all();
    rt.key(KeyEvent::from(Key::Escape));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.confirm && matches!(rt.state.flow, Flow::Review(_)));
}

/// Ninguém confirma um caminho que não pôde ver.
#[test]
fn every_path_can_be_seen_before_confirming() {
    let many = |s: &mut State| {
        scenes::review(s);
        if let Flow::Review(p) = &mut s.flow {
            p.steps.truncate(1);
            let line = p.steps[0].lines[0].clone();
            p.steps[0].lines = (0..250)
                .map(|n| faxina_core::PlanLine {
                    what: format!(r"C:\Temp\item-{n}"),
                    ..line.clone()
                })
                .collect();
        }
    };
    let mut rt = show(many, (1080.0, 740.0), true);
    let mut clicks = 0;
    while rt.find("more").is_some() {
        rt.wheel(640.0, 400.0, -1e6);
        rt.settle_all();
        rt.click("more");
        rt.settle_all();
        clicks += 1;
        assert!(clicks < 5);
    }
    assert_eq!(clicks, 2);
    assert!(rt.state.unfolded[&0] >= 250);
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
