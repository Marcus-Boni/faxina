//! O que o plano promete e o que o relatório conta.
use super::*;

fn stop_when(lab: &Lab, plan: Plan, when: fn(&CleanEvent) -> bool) -> Report {
    let cancel = Cancel::default();
    clean::run(&lab.env, &lab.cfg, plan, &cancel, &|e| {
        if when(&e) {
            cancel.store(true, Relaxed)
        }
    })
}

/// Meia pasta com o nome certo engana a ferramenta: o cargo confia no `.cargo-ok` e não vê que falta o código.
#[test]
fn cancelled_midway_does_not_pretend_to_be_whole() {
    let lab = Lab::new();
    let krate = "home/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/a-1.0.0";
    lab.put(&format!("{krate}/.cargo-ok"), "{\"v\":1}");
    for i in 0..50 {
        lab.put(&format!("{krate}/src/{i}.rs"), "x");
    }
    let plan = lab.plan("cargo-src", Group::Packages);
    let r = stop_when(&lab, plan, |e| matches!(e, CleanEvent::Freed { .. }));
    let step = &r.steps[0];
    assert!(r.cancelled && step.removed > 0 && !lab.at("home/.cargo/registry/src").exists());
    assert!(
        step.error.as_ref().unwrap().pt.contains("no meio"),
        "{step:?}"
    );
    // O resto não se perde de vista.
    lab.clean(lab.plan("cargo-src", Group::Packages));
    let rest = fs::read_dir(lab.at("home/.cargo/registry")).unwrap();
    assert_eq!(rest.count(), 0);
}

#[test]
fn cancelled_while_looking_says_so() {
    let lab = Lab::new();
    let modules = lab.stale_project("code/app").join("node_modules");
    let plan = lab.simulate(&[lab.found()[0].item.clone()]);
    let r = stop_when(&lab, plan.clone(), |e| {
        matches!(e, CleanEvent::Started { .. })
    });
    assert_eq!(r.steps[0].error, Some(Fail::Cancelled.text()));
    assert!(modules.exists());
    // Voltou a ser usado: também não é "não há nada aqui".
    lab.put("code/app/src/new.js", "x");
    let said = lab.clean(plan).steps.remove(0).error.unwrap();
    assert!(said.pt.contains("Mudou desde a simulação"));
}

#[test]
fn cancelled_command_never_starts() {
    let lab = Lab::new();
    let stop = AtomicBool::new(true);
    let limit = Duration::from_secs(9);
    // O programa nem existe: tentar abrir daria outro erro.
    let r = tools::run(&lab.env, &lab.at("none.exe"), &[], None, limit, &stop);
    assert!(matches!(r, Err(Fail::Cancelled)));
}

#[test]
fn command_that_was_never_simulated_is_refused() {
    let lab = Lab::new();
    let cache = lab.put("local/pip/cache/a.bin", "x");
    let script = format!("@del \"{}\"\r\n", cache.display());
    let exe = lab.put("bin/pip.cmd", &script);
    let mut item = lab.item("pip", Group::Packages);
    item.action = Action::Command {
        exe,
        args: tools::args(["cache", "purge"]),
    };
    let plan = Plan {
        steps: vec![PlanStep {
            gain: 0,
            item,
            lines: vec![],
            warning: None,
            waits: false,
        }],
        estimate: 0,
    };
    assert!(lab.clean(plan).steps[0].error.is_some() && cache.exists());
}

/// Quem limpa um projeto em D: precisa ver o espaço de D:, não o do disco do Windows.
#[test]
fn every_disk_in_the_plan_is_measured() {
    let lab = Lab::new();
    lab.stale_project("code/app");
    let here = crate::entry::letter(&lab.base).unwrap();
    let mut plan = lab.simulate(&[lab.found()[0].item.clone()]);
    assert_eq!(plan.steps[0].item.disk, Some(here));
    let mut other = plan.steps[0].clone();
    other.item.disk = Some('Q');
    plan.steps.push(other);
    let r = lab.clean(plan);
    let disks: Vec<_> = r.disks.iter().map(|d| d.letter).collect();
    assert_eq!(disks, [here, 'Q']);
    assert!(r.disks[0].before > 0 && r.disks[0].after > 0);
}

#[test]
fn letters() {
    let of = |p: &str| crate::entry::letter(Path::new(p));
    assert_eq!((of(r"c:\a"), of(r"\\?\D:\a")), (Some('C'), Some('D')));
    assert_eq!((of(r"\\server\share\a"), of("a")), (None, None));
}

/// Nunca passa por `clean`: a Lixeira é a de verdade.
#[test]
fn recycle_bin_must_be_as_it_was_shown() {
    let bin = |drive| Action::RecycleBin { drive };
    let shown = [(bin('C'), (100, 2))];
    assert!(clean::was_shown(&shown, &bin('C'), (100, 2)));
    assert!(!clean::was_shown(&shown, &bin('C'), (150, 3)));
    assert!(!clean::was_shown(&shown, &bin('D'), (100, 2)));
    assert!(!clean::was_shown(&[], &bin('C'), (100, 2)));
}

/// O espaço livre do disco muda por causa de outros programas; vale o que saiu da pasta.
#[test]
fn freed_comes_from_the_folder_the_command_empties() {
    let lab = Lab::new();
    let cache = "local/uv/cache";
    let gone = lab.put(&format!("{cache}/wheels-v6/a.bin"), &"x".repeat(400_000));
    let shared = lab.put(&format!("{cache}/archive-v0/b.bin"), &"x".repeat(900_000));
    fs::hard_link(&shared, lab.at("home/venv.bin")).unwrap();
    lab.put(&format!("{cache}/environments-v2/c.bin"), "x");
    let noise = lab.put("home/noise.bin", &"x".repeat(30_000_000));
    let script = format!(
        "@del \"{}\" \"{}\" \"{}\"\r\n",
        gone.display(),
        shared.display(),
        noise.display()
    );
    lab.put("bin/uv.cmd", &script);
    let freed = |id| {
        lab.clean(lab.plan(id, Group::Packages))
            .steps
            .remove(0)
            .freed
    };
    let expected = 400_000..450_000;
    assert!(expected.contains(&freed("uv")));
    fs::write(&gone, "x".repeat(400_000)).unwrap();
    fs::hard_link(lab.at("home/venv.bin"), &shared).unwrap();
    assert!(expected.contains(&freed("uv-all")));
}

#[test]
fn uv_does_not_promise_shared_files() {
    let lab = Lab::new();
    lab.put("bin/uv.cmd", "");
    let env = lab.put("local/uv/cache/environments-v2/a.bin", &"x".repeat(500_000));
    fs::create_dir(lab.at("local/uv/cache/archive-v0")).unwrap();
    fs::hard_link(&env, lab.at("local/uv/cache/archive-v0/a.bin")).unwrap();
    assert_eq!(lab.plan("uv", Group::Packages).estimate, 0);
}

/// O que o Docker solta fica dentro do disco virtual dele.
#[test]
fn docker_does_not_claim_windows_space() {
    let lab = Lab::new();
    let noise = lab.put("home/noise.bin", &"x".repeat(30_000_000));
    let script = format!(
        "@if \"%1\"==\"context\" (echo npipe:////./pipe/x) else if \"%2\"==\"prune\" (del \"{}\"& echo Total reclaimed space: 9.264GB) else (echo {{}})\r\n",
        noise.display()
    );
    lab.put("bin/docker.cmd", &script);
    let plan = lab.plan("docker-prune", Group::Containers);
    // Zero sem explicação parece defeito: a simulação diz para onde o espaço vai.
    let said = plan.steps[0].warning.as_ref().unwrap();
    assert!(said.pt.contains("volta para o Docker"), "{said:?}");
    let r = lab.clean(plan);
    assert!(!noise.exists() && r.steps[0].error.is_none());
    assert_eq!(
        (r.steps[0].freed, r.steps[0].inside),
        (0, Some(9_264_000_000))
    );
}

/// Um contêiner parado depois da simulação não foi mostrado: o comando o levaria junto.
#[test]
fn docker_containers_must_be_the_ones_shown() {
    let lab = Lab::new();
    let pruned = lab.at("home/pruned");
    let docker = |containers: &str| {
        let script = format!(
            "@if \"%1\"==\"context\" (echo npipe:////./pipe/x) else if \"%1\"==\"ps\" ({containers}) else if \"%2\"==\"prune\" (echo x>\"{}\") else (echo {{}})\r\n",
            pruned.display()
        );
        lab.put("bin/docker.cmd", &script);
    };
    docker("echo old");
    let plan = lab.plan("docker-prune", Group::Containers);
    assert!(plan.steps[0].lines.iter().any(|l| l.what == "old"));
    docker("echo old& echo database");
    let r = lab.clean(plan);
    assert!(r.steps[0].error.is_some() && !pruned.exists());
    let r = lab.clean(lab.plan("docker-prune", Group::Containers));
    assert!(r.steps[0].error.is_none() && pruned.exists());
}

#[test]
fn open_program_is_not_in_the_estimate() {
    let mut lab = Lab::new();
    lab.put(
        "local/Google/Chrome/User Data/Default/Cache/a.bin",
        &"x".repeat(90_000),
    );
    lab.put("local/Google/Chrome/User Data/Default/Preferences", "{}");
    lab.env.running = || vec!["chrome.exe".into()];
    let plan = lab.plan("browser-cache:chrome", Group::Browsers);
    // Quem lê conhece o programa pelo nome, não por "chrome.exe".
    assert_eq!(plan.steps[0].item.close_first, ["Google Chrome"]);
    let said = &plan.steps[0].warning.as_ref().unwrap().pt;
    assert!(said.contains("Feche antes: Google Chrome.") && plan.steps[0].waits);
    assert_eq!(plan.estimate, 0);
    lab.env.running = Vec::new;
    // Fechar o programa depois não muda o que foi confirmado: "este passo não será feito".
    let cache = lab.at("local/Google/Chrome/User Data/Default/Cache/a.bin");
    let r = lab.clean(plan);
    let said = r.steps[0].error.as_ref().unwrap();
    assert!(said.pt.contains("Google Chrome estava aberto") && cache.exists());
    let plan = lab.plan("browser-cache:chrome", Group::Browsers);
    assert!(!plan.steps[0].waits);
    assert!(lab.clean(plan).steps[0].error.is_none() && !cache.exists());
}

/// Medir de novo o que a análise acabou de medir dobraria a espera.
#[test]
fn simulation_reuses_what_the_analysis_measured() {
    let lab = Lab::new();
    lab.put("local/pip/cache/big.bin", &"x".repeat(11_000_000));
    engine::analyze_in(&lab.env, &lab.cfg, true, &Cancel::default(), &|_| {});
    lab.put("local/pip/cache/more.bin", &"x".repeat(1_000_000));
    let size = |lab: &Lab| lab.plan("pip", Group::Packages).estimate;
    assert!(size(&lab) < 11_500_000);
    // Outra pasta com o mesmo nome não herda a medida.
    fs::rename(lab.at("local/pip/cache"), lab.at("local/pip/moved")).unwrap();
    lab.put("local/pip/cache/new.bin", &"x".repeat(200_000));
    assert!(size(&lab) < 300_000);
}

/// Só consulta: a Lixeira é a desta máquina, e nenhum teste pode esvaziá-la. Pequena demais, nem aparece no catálogo.
#[test]
fn recycle_bin_as_shown_is_accepted() {
    let lab = Lab::new();
    let mut found = lab.group(Group::System);
    found.retain(|e| matches!(e.item.action, Action::RecycleBin { .. }));
    for e in &mut found {
        e.measure(&lab.env.measured, &AtomicBool::new(false));
    }
    clean::remember(&found);
    let asked = clean::ASKED.lock().unwrap();
    for e in &found {
        let Action::RecycleBin { drive } = e.item.action else {
            unreachable!()
        };
        assert_eq!(e.item.disk, Some(drive));
        assert!(clean::was_shown(
            &asked,
            &e.item.action,
            catalog::trash(drive)
        ));
    }
}
