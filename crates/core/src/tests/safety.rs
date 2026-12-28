use super::*;

/// Um leitor de cartão vazio não pode impedir a limpeza dos outros discos.
#[test]
fn a_drive_that_does_not_answer_blocks_nothing() {
    let silent = PathBuf::from(r"\\.\NUL\.pnpm-store");
    let kind = |p: &Path| p.canonicalize().unwrap_err().kind();
    assert_ne!(kind(&silent), std::io::ErrorKind::NotFound);
    let lab = Lab::new();
    let odd = lab.at("a|b"); // o disco responde, o nome é que não abre
    let kept = crate::guard::finals(&[silent, odd]);
    assert_eq!(kept.len(), 1);
}

#[test]
fn cleans_what_it_showed_and_nothing_else() {
    let lab = Lab::new();
    let dir = lab.stale_project("code/app");
    let precious = lab.put("home/precious/thesis.txt", "x");
    let plan = lab.simulate(&[lab.found()[0].item.clone()]);
    assert_eq!(
        plan.steps[0].lines[0].what,
        dir.join("node_modules").display().to_string()
    );
    assert!(plan.estimate > 0);

    // Plano adulterado: o caminho de fora tem até a identidade certa registrada.
    let mut outside = delete_entry("x", &[precious.parent().unwrap()]);
    outside.measure(&lab.env.measured, &AtomicBool::new(false));
    clean::remember(&[outside]);
    let mut forged = plan.clone();
    let Action::Delete { paths } = &mut forged.steps[0].item.action else {
        panic!()
    };
    *paths = vec![precious.parent().unwrap().into(), dir.join("node_modules")];
    let report = lab.clean(forged);
    assert!(precious.exists());
    assert!(!dir.join("node_modules").exists());
    assert_eq!(
        (report.steps[0].skipped_total, report.steps[0].removed),
        (1, 3)
    );
    assert!(report.steps[0].freed >= 9000);
    assert!(dir.join("package.json").exists());
}

#[test]
fn forged_ids_are_refused() {
    let lab = Lab::new();
    lab.stale_project("elsewhere/app"); // fora das raízes da configuração
    lab.stale_project("code/app");
    lab.put("code/app/packages/a/package.json", "{}");
    lab.put("code/app/packages/a/node_modules/a.js", "");
    age(&lab.at("code/app/packages"), 100);
    let gone = |id: String| {
        let item = lab.item(&id, Group::Projects);
        catalog::lookup(
            &lab.env,
            &lab.cfg,
            &item,
            &Default::default(),
            &AtomicBool::new(false),
        )
        .is_none()
    };
    assert!(gone(format!(
        "node_modules:{}",
        lab.at("elsewhere/app").display()
    )));
    assert!(gone(format!(
        r"node_modules:{}\..\elsewhere\app",
        lab.at("code").display()
    )));
    // Um pedaço do repositório escaparia da regra de "parado".
    assert!(gone(format!(
        "node_modules:{}",
        lab.at("code/app/packages/a").display()
    )));
    assert!(!gone(lab.found()[0].item.id.clone()));
}

#[test]
fn swapped_folder_is_refused() {
    let lab = Lab::new();
    let modules = lab.stale_project("code/app").join("node_modules");
    let plan = lab.simulate(&[lab.found()[0].item.clone()]);
    fs::rename(&modules, lab.at("moved")).unwrap();
    lab.put("code/app/node_modules/other.js", "x");
    age(&lab.at("code/app"), 100); // parada como a outra, mas não é a mesma pasta
    let report = lab.clean(plan);
    assert!(modules.join("other.js").exists());
    assert_eq!(report.steps[0].skipped_total, 1);
}

#[test]
fn protected_folder_inside_an_allowed_root_survives() {
    let mut lab = Lab::new();
    let dir = lab.stale_project("code/app");
    let keep = lab.put("code/app/node_modules/lib/keep/a.txt", "x");
    age(&dir, 100);
    let e = lab.found().remove(0);
    let plan = lab.simulate(std::slice::from_ref(&e.item));
    lab.env.personal.push(keep.parent().unwrap().into());
    let target = &e.what[0];
    let refused = Guard::new(&lab.env, &lab.cfg).open(&e, target, key_of(target).unwrap());
    assert!(matches!(
        refused,
        Err(Error::Refused(Refused::Protected(_)))
    ));
    lab.clean(plan);
    assert!(keep.exists());
}

#[test]
fn project_in_documents_is_allowed_but_not_documents() {
    let mut lab = Lab::new();
    lab.stale_project("home/Documents/code/app");
    lab.cfg.project_roots = vec![lab.at("home/Documents/code")];
    let id = format!(
        "node_modules:{}",
        lab.at("home/Documents/code/app").display()
    );
    let plan = lab.simulate(&[lab.item(&id, Group::Projects)]);
    lab.clean(plan);
    assert!(!lab.at("home/Documents/code/app/node_modules").exists());
    let mut e = delete_entry("x", &[&lab.at("home/Documents/code")]);
    Guard::new(&lab.env, &lab.cfg).admit(&mut e);
    assert!(e.what.is_empty());
}

#[test]
fn folder_in_use_stays_whole() {
    let lab = Lab::new();
    let modules = lab.stale_project("code/app").join("node_modules");
    lab.put("code/app/node_modules/other/index.js", "x");
    age(&lab.at("code/app"), 100);
    let plan = lab.simulate(&[lab.found()[0].item.clone()]);
    let open = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(modules.join("lib/index.js"))
        .unwrap();
    let r = lab.clean(plan.clone()).steps.remove(0);
    assert!(modules.join("other/index.js").exists());
    assert_eq!((r.freed, r.removed, r.skipped_total), (0, 0, 1));
    assert!(!r.skipped[0].held_by.is_empty());
    drop(open);
    lab.clean(plan);
    assert!(!modules.exists());
}

#[test]
fn cancel_before_the_first_step() {
    let lab = Lab::new();
    let modules = lab.stale_project("code/app").join("node_modules");
    let plan = lab.simulate(&[lab.found()[0].item.clone()]);
    let cancel = Cancel::default();
    cancel.store(true, Relaxed);
    let report = clean::run(&lab.env, &lab.cfg, plan, &cancel, &|_| {});
    assert!(report.cancelled && report.steps.is_empty() && modules.exists());
}

#[test]
fn temp_keeps_fresh_entries() {
    let lab = Lab::new();
    for p in [
        "old/a.txt",
        "touched/a.txt",
        "mixed/deep/new.txt",
        "unzipped/a.txt",
        "claude/s/a.txt",
        "loose.txt",
    ] {
        let path = lab.put(&format!("Temp/{p}"), "x");
        set_age(&path, 5, !p.starts_with("unzipped"));
    }
    for d in ["old", "touched", "mixed/deep", "mixed", "claude"] {
        set_age(&lab.at(&format!("Temp/{d}")), 5, true);
    }
    lab.put("Temp/mixed/deep/new.txt", "x");
    set_age(&lab.at("Temp/mixed/deep"), 5, true);
    set_age(&lab.at("Temp/mixed"), 5, true);

    let plan = lab.simulate(&[lab.item("user-temp", Group::System)]);
    let mut shown: Vec<&str> = plan.steps[0]
        .lines
        .iter()
        .map(|l| l.what.rsplit('\\').next().unwrap())
        .collect();
    shown.sort();
    assert_eq!(shown, ["loose.txt", "old", "touched"]);
    // Voltou a ser usada entre a simulação e a limpeza.
    lab.put("Temp/touched/now.txt", "x");
    lab.clean(plan);
    for (p, stays) in [
        ("old", false),
        ("loose.txt", false),
        ("touched/a.txt", true),
        ("mixed", true),
    ] {
        assert_eq!(lab.at(&format!("Temp/{p}")).exists(), stays, "{p}");
    }
    assert!(lab.at("Temp/unzipped/a.txt").exists() && lab.at("Temp/claude/s/a.txt").exists());
}

#[test]
fn temp_pointing_to_a_common_folder_is_ignored() {
    let mut lab = Lab::new();
    lab.put("home/precious.txt", "x");
    age(&lab.at("home"), 9);
    lab.env.temp = lab.at("home");
    assert!(catalog::temp(&lab.env, &AtomicBool::new(false)).is_empty());
}

#[test]
fn claude_memory_survives() {
    let lab = Lab::new();
    let p = "home/.claude/projects/p";
    for f in [
        "memory/MEMORY.md",
        "memory.jsonl",
        "old.jsonl",
        "old/tool.txt",
        "half.jsonl",
        "half/new.txt",
        "notes.md",
    ] {
        lab.put(&format!("{p}/{f}"), "x");
    }
    age(&lab.at(p), 40);
    lab.put(&format!("{p}/half/new.txt"), "x");
    lab.put(&format!("{p}/new.jsonl"), "x");
    let plan = lab.simulate(&[lab.item("claude-transcripts", Group::Ai)]);
    lab.clean(plan);
    for f in [
        "memory/MEMORY.md",
        "half.jsonl",
        "half/new.txt",
        "new.jsonl",
        "notes.md",
    ] {
        assert!(lab.at(p).join(f).exists(), "{f}");
    }
    assert!(!lab.at(p).join("old.jsonl").exists() && !lab.at(p).join("old").exists());

    // Nem um plano que a peça pelo nome.
    let mut item = lab.item("claude-transcripts", Group::Ai);
    let memory = lab.at(p).join("memory");
    let mut e = delete_entry("x", &[&memory]);
    e.measure(&lab.env.measured, &AtomicBool::new(false));
    clean::remember(&[e]);
    lab.put(&format!("{p}/again.jsonl"), "x");
    age(&lab.at(p), 40);
    item.action = Action::Delete {
        paths: vec![memory.clone()],
    };
    lab.clean(Plan {
        steps: vec![PlanStep {
            gain: 0,
            item,
            lines: vec![],
            warning: None,
            waits: false,
        }],
        estimate: 0,
    });
    assert!(memory.join("MEMORY.md").exists());
}

#[test]
fn plan_orders_and_counts_nested_paths_once() {
    let lab = Lab::new();
    lab.put("a/in/x.bin", "x");
    let sized = |mut e: Entry, n: u64| {
        let m = Measure {
            physical: n,
            logical: n,
            reclaimable: Some(n),
            ..Default::default()
        };
        e.parts = vec![m; e.what.len()];
        e.resize();
        e
    };
    let command = |id: &str, group, size| {
        let e = Entry::new(id, Text::default(), group, Risk::Safe, Text::default());
        sized(
            e.command("x.exe".into(), vec![], [])
                .meter(Meter::Fixed(size)),
            0,
        )
    };
    let plan = engine::plan(vec![
        command("pnpm:x", Group::Packages, Size::Exact(5)),
        command("npm", Group::Packages, Size::Exact(5)),
        command("docker-prune", Group::Containers, Size::UpTo(1000)),
        sized(delete_entry("inner", &[&lab.at("a/in")]), 40),
        sized(delete_entry("outer", &[&lab.at("a")]), 100),
        sized(delete_entry("same", &[&lab.at("a")]), 100),
    ]);
    let ids: Vec<&str> = plan.steps.iter().map(|s| &*s.item.id).collect();
    assert_eq!(ids, ["outer", "docker-prune", "npm", "pnpm:x"]);
    assert_eq!(plan.estimate, 100 + 5 + 5); // o do Docker não volta para o Windows
}

#[test]
fn shared_files_are_not_promised() {
    let lab = Lab::new();
    let dir = lab.stale_project("code/app");
    let store = lab.put("store/big.bin", &"x".repeat(500_000));
    fs::hard_link(&store, dir.join("node_modules/big.bin")).unwrap();
    lab.put("code/app/node_modules/.modules.yaml", "");
    age(&dir, 100);
    let plan = lab.simulate(&[lab.found()[0].item.clone()]);
    assert!(matches!(plan.steps[0].item.size, Size::UpTo(n) if n >= 500_000));
    assert!(plan.estimate < 50_000);
    assert!(plan.steps[0].warning.is_some());
}

#[test]
fn official_command_runs_as_shown_or_not_at_all() {
    let lab = Lab::new();
    let cache = lab.put("local/pip/cache/a.bin", &"x".repeat(100_000));
    let script = format!(
        "@echo off\r\nif not \"%1 %2\"==\"cache purge\" exit /b 9\r\ndel \"{}\"\r\n",
        cache.display()
    );
    let exe = lab.put("bin/pip.cmd", &script);
    let plan = lab.simulate(&[lab.item("pip", Group::Packages)]);
    assert_eq!(
        plan.steps[0].lines[0].what,
        format!(
            "PIP_CACHE_DIR={} \"{}\" cache purge",
            lab.at("local/pip/cache").display(),
            exe.display()
        )
    );
    let mut forged = plan.clone();
    let Action::Command { args, .. } = &mut forged.steps[0].item.action else {
        panic!()
    };
    args.push("--all".into());
    assert!(lab.clean(forged).steps[0].error.is_some() && cache.exists());
    let told = Mutex::new(vec![]);
    let r = clean::run(&lab.env, &lab.cfg, plan, &Cancel::default(), &|e| {
        told.lock().unwrap().push(match e {
            CleanEvent::Started { .. } => "started",
            CleanEvent::Freed { .. } => "freed",
            CleanEvent::Checking => "checking",
            CleanEvent::Finished { .. } => "finished",
        });
    })
    .steps
    .remove(0);
    let told = told.into_inner().unwrap();
    assert_eq!(told, ["started", "checking", "freed", "finished"]);
    assert!(
        r.error.is_none() && !cache.exists() && r.freed >= 100_000,
        "{r:?}"
    );
}

#[test]
fn open_program_blocks_the_step() {
    let mut lab = Lab::new();
    let page = "local/Google/Chrome/User Data/Default/Cache/a.bin";
    let page = lab.put(page, &"x".repeat(100_000));
    lab.put("local/Google/Chrome/User Data/Default/Preferences", "{}");
    let plan = lab.simulate(&[lab.item("browser-cache:chrome", Group::Browsers)]);
    assert!(plan.steps[0].warning.is_none() && plan.steps[0].item.preselect);
    lab.env.running = || vec!["chrome.exe".into()];
    assert!(lab.clean(plan.clone()).steps[0].error.is_some() && page.exists());
    let plan2 = lab.simulate(&[plan.steps[0].item.clone()]);
    assert!(plan2.steps[0].warning.is_some() && !plan2.steps[0].item.preselect);
    // Quem não vai rodar não promete espaço.
    assert!(plan.estimate > 0 && plan.steps[0].gain == plan.estimate);
    assert_eq!((plan2.steps[0].gain, plan2.estimate), (0, 0));
    lab.env.running = Vec::new;
    lab.clean(plan);
    assert!(!page.exists());
}

#[test]
fn analysis_shows_first_and_measures_later() {
    let lab = Lab::new();
    lab.put("local/pip/cache/big.bin", &"x".repeat(11_000_000));
    lab.put("local/Yarn/Cache/small.bin", "x");
    let seen = Mutex::new(vec![]);
    engine::analyze_in(&lab.env, &lab.cfg, true, &Cancel::default(), &|e| {
        if let AnalyzeEvent::Item(i) = e {
            seen.lock().unwrap().push((i.id.clone(), i.size));
        }
    });
    // A Lixeira é a de verdade, só consultada.
    let seen: Vec<_> = seen
        .into_inner()
        .unwrap()
        .into_iter()
        .filter(|s| !s.0.starts_with("recycle-bin:"))
        .collect();
    assert_eq!(seen[0], ("pip".into(), Size::Measuring));
    assert!(matches!(&seen[1], (id, Size::Exact(n)) if id == "pip" && *n >= 11_000_000));
    assert_eq!(seen.len(), 2);
}

#[test]
fn stale_playwright_and_orphan_workspace() {
    let lab = Lab::new();
    for b in [
        "chromium-1",
        "chromium-2",
        "chromium_headless_shell-2",
        "mcp-chrome-1",
    ] {
        lab.put(
            &format!("local/ms-playwright/{b}/INSTALLATION_COMPLETE"),
            "",
        );
    }
    let json = r#"{"browsers":[{"name":"chromium","revision":"2"},{"name":"chromium-headless-shell","revision":"2"}]}"#;
    let core = lab.put("code/core/browsers.json", json);
    lab.put(
        "local/ms-playwright/.links/a",
        &core.parent().unwrap().display().to_string(),
    );
    let stale = crate::apps::playwright(&lab.env).unwrap();
    assert_eq!(stale.what, [lab.at("local/ms-playwright/chromium-1")]);
    fs::write(&core, "broken").unwrap();
    assert!(crate::apps::playwright(&lab.env).is_none());

    let spaces = "roaming/Cursor/User/workspaceStorage";
    let uri = |p: &str| {
        format!(
            r#"{{"folder":"file:///{}"}}"#,
            lab.at(p)
                .display()
                .to_string()
                .replace('\\', "/")
                .replace(':', "%3A")
        )
    };
    lab.put(&format!("{spaces}/gone/workspace.json"), &uri("code/gone"));
    lab.put(&format!("{spaces}/alive/workspace.json"), &uri("code/core"));
    lab.put(
        &format!("{spaces}/remote/workspace.json"),
        r#"{"folder":"vscode-remote://ssh/home/x"}"#,
    );
    let editors = lab.group(Group::Editors);
    let orphans = editors
        .iter()
        .find(|e| e.item.id == "editor-orphans:Cursor")
        .unwrap();
    assert_eq!(orphans.what, [lab.at(spaces).join("gone")]);
}

#[test]
fn measure_of_a_missing_folder_promises_nothing() {
    let lab = Lab::new();
    let mut e = delete_entry("x", &[&lab.at("Temp")]);
    fs::remove_dir(lab.at("Temp")).unwrap();
    assert!(tree::measure(&lab.at("Temp"), false, &AtomicBool::new(false)).is_err());
    e.measure(&lab.env.measured, &AtomicBool::new(false));
    assert_eq!(e.item.size, Size::Exact(0));
}

#[test]
fn every_pnpm_store_is_found_once() {
    let mut lab = Lab::new();
    for (bin, store) in [("bin", "v11"), ("bin2", "v10"), ("bin3", "v10")] {
        let files = lab.put(&format!("store/{store}/files/a.bin"), "x");
        let store = files.parent().unwrap().parent().unwrap();
        let exe = lab.put(
            &format!("{bin}/pnpm.cmd"),
            &format!("@echo {}\r\n", store.display()),
        );
        lab.env.path.push(exe.parent().unwrap().into());
    }
    let found = crate::packages::pnpm(&lab.env, &AtomicBool::new(false));
    let what: Vec<_> = found.iter().flat_map(|e| e.what.clone()).collect();
    assert_eq!(what, [lab.at("store/v11/files"), lab.at("store/v10/files")]);
}

#[test]
fn neighbour_of_a_cache_is_refused() {
    let lab = Lab::new();
    let settings = lab.put("roaming/Code/User/settings.json", "{}");
    lab.put("roaming/Code/User/workspaceStorage/a/state.db", "x");
    lab.put("roaming/Code/CachedData/a.bin", "x");
    let mut plan = lab.simulate(&[lab.item("editor-cache:Code", Group::Editors)]);
    // Mesmo pai do cache, identidade registrada: só o catálogo separa os dois.
    let mut user = delete_entry("x", &[settings.parent().unwrap()]);
    user.measure(&lab.env.measured, &AtomicBool::new(false));
    let Action::Delete { paths } = &mut plan.steps[0].item.action else {
        panic!()
    };
    paths.extend(user.what.clone());
    clean::remember(&[user]);
    lab.clean(plan);
    assert!(settings.exists() && !lab.at("roaming/Code/CachedData").exists());
}

#[test]
fn age_is_checked_again_for_each_path() {
    let lab = Lab::new();
    let dir = lab.put("Temp/x/a.txt", "x").parent().unwrap().to_owned();
    age(&dir, 5);
    let e = catalog::temp(&lab.env, &AtomicBool::new(false)).remove(0);
    clean::remember(std::slice::from_ref(&e));
    // O passo já começou quando alguém voltou a usar a pasta.
    lab.put("Temp/x/a.txt", "y");
    let (guard, mut r) = (Guard::new(&lab.env, &lab.cfg), StepResult::default());
    clean::delete(
        &guard,
        &e,
        &dir,
        &[],
        &AtomicBool::new(false),
        &|_| {},
        &mut r,
    );
    assert!(dir.join("a.txt").exists() && r.skipped_total == 1);
}

fn orphans(lab: &Lab) -> Vec<PathBuf> {
    let all = lab.group(Group::Editors);
    let e = all
        .into_iter()
        .find(|e| e.item.id.starts_with("editor-orphans"));
    e.map_or(vec![], |e| e.what)
}
fn workspace(lab: &Lab, name: &str, folder: &str) -> PathBuf {
    let uri = folder.replace('\\', "/").replace(':', "%3A");
    let json = format!(r#"{{"folder":"file:///{uri}"}}"#);
    let file = lab.put(
        &format!("roaming/Code/User/workspaceStorage/{name}/workspace.json"),
        &json,
    );
    file.parent().unwrap().into()
}
/// Uma letra sem disco nenhum.
fn missing_drive() -> String {
    // SAFETY: sem argumentos.
    let mask = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
    let free = (0..26).rev().find(|i| mask >> i & 1 == 0).unwrap();
    format!(r"{}:\", (b'A' + free as u8) as char)
}

/// O disco externo onde a junction aponta não está montado: o projeto existe, só não dá para ver.
#[test]
fn unreachable_project_is_not_gone() {
    let lab = Lab::new();
    lab.put("disk/proj/a.txt", "x");
    junction(&lab.at("dev"), &lab.at("disk"));
    let project = lab.at("dev/proj").display().to_string();
    let away = workspace(&lab, "a", &project);
    let other = format!("{}proj", missing_drive());
    workspace(&lab, "b", &other);
    assert!(orphans(&lab).is_empty());
    fs::rename(lab.at("disk"), lab.at("unplugged")).unwrap();
    assert!(orphans(&lab).is_empty());
    fs::rename(lab.at("unplugged"), lab.at("disk")).unwrap();
    fs::remove_dir_all(lab.at("disk/proj")).unwrap();
    assert_eq!(orphans(&lab), [away]);
}

#[test]
fn playwright_browsers_need_proof_that_nobody_uses_them() {
    let lab = Lab::new();
    lab.put("local/ms-playwright/chromium-9/INSTALLATION_COMPLETE", "");
    let offered = || crate::apps::playwright(&lab.env).is_some_and(|e| !e.what.is_empty());
    assert!(!offered()); // sem `.links` não há como saber
    let link = |to: &str| {
        lab.put("local/ms-playwright/.links/a", to);
    };
    link(&format!(
        r"{}proj\node_modules\playwright-core",
        missing_drive()
    ));
    assert!(!offered());
    link(r"\\servidor-inexistente.invalid\x\playwright-core");
    assert!(!offered());
    link(
        &lab.at("deleted/node_modules/playwright-core")
            .display()
            .to_string(),
    );
    assert!(offered());
}

/// Programas isolados escrevem em `Packages` e `LocalLow`: um atalho ali não pode levar a limpeza para outro lugar.
#[test]
fn a_shortcut_in_an_app_package_leads_nowhere() {
    let lab = Lab::new();
    let app = "local/Packages/1.Chat_a/LocalCache/Local/Chat/EBWebView";
    lab.put(&format!("{app}/Local State"), "{}");
    lab.put(&format!("{app}/Default/Preferences"), "{}");
    let work = lab.put("work/book/Code Cache/novel.txt", "x");
    let found = || {
        let all = lab.group(Group::Browsers);
        let cache = all.iter().find(|e| e.item.id.starts_with("app-cache:"));
        !names(&lab.simulate(&[cache.unwrap().item.clone()])).is_empty()
    };
    let link = lab.at(&format!("{app}/Partitions"));
    junction(&link, &lab.at("work"));
    assert!(!found() && work.exists());
    fs::remove_dir(&link).unwrap();
    fs::rename(lab.at("work"), &link).unwrap();
    assert!(found());
}

#[test]
fn a_sandbox_that_could_not_be_checked_gives_nothing() {
    let lab = Lab::new();
    // Não existe quando a trava nasce, então ela não sabe onde a pasta fica de verdade.
    let guard = Guard::new(&lab.env, &lab.cfg);
    lab.put("work/a.txt", "x");
    fs::create_dir_all(lab.at("LocalLow")).unwrap();
    junction(&lab.at("LocalLow/NVIDIA"), &lab.at("work"));
    let mut e = delete_entry("gpu-shaders", &[&lab.at("LocalLow/NVIDIA/a.txt")]);
    assert!(!guard.admit(&mut e));
}

#[test]
fn a_shortcut_in_local_low_leads_nowhere() {
    let lab = Lab::new();
    let work = lab.put("work/DXCache/novel.txt", "x");
    let shaders = |lab: &Lab| names(&lab.plan("gpu-shaders", Group::System));
    fs::create_dir_all(lab.at("LocalLow")).unwrap();
    junction(&lab.at("LocalLow/NVIDIA"), &lab.at("work"));
    assert!(shaders(&lab).is_empty() && work.exists());
    fs::remove_dir(lab.at("LocalLow/NVIDIA")).unwrap();
    lab.put("LocalLow/NVIDIA/DXCache/a.nvph", "x");
    assert_eq!(shaders(&lab), ["a.nvph"]);
}

#[test]
fn projects_alone_can_be_looked_at_again() {
    let lab = Lab::new();
    lab.put("local/pip/cache/big.bin", &"x".repeat(11_000_000));
    lab.stale_project("code/app");
    let big = "x".repeat(11_000_000);
    lab.put("code/app/node_modules/lib/big.js", &big);
    age(&lab.at("code/app"), 100);
    let seen = |everything: bool| {
        let seen = Mutex::new(vec![]);
        engine::analyze_in(&lab.env, &lab.cfg, everything, &Cancel::default(), &|e| {
            if let AnalyzeEvent::Item(i) = e {
                seen.lock().unwrap().push(i.group);
            }
        });
        seen.into_inner().unwrap()
    };
    let all = seen(true);
    assert!(all.contains(&Group::Packages) && all.contains(&Group::Projects));
    let some = seen(false);
    assert!(!some.is_empty() && some.iter().all(|g| *g == Group::Projects));
}

/// A pasta escolhida vale mesmo onde as proteções do Faxina abrem exceção: projeto em Documentos e armazém do pnpm.
#[test]
fn a_folder_the_person_protected_is_never_offered() {
    let mut lab = Lab::new();
    lab.stale_project("code/app");
    lab.stale_project("code/app2");
    lab.stale_project("home/Documents/code/doc");
    lab.cfg.project_roots = vec![lab.at("code"), lab.at("home/Documents/code")];
    let offered = |lab: &Lab| {
        let ids = ["code/app", "code/app2", "home/Documents/code/doc"];
        let items = ids.map(|p| {
            let id = format!("node_modules:{}", lab.at(p).display());
            lab.item(&id, Group::Projects)
        });
        let plan = lab.simulate(&items);
        let root = |s: &PlanStep| s.item.id.rsplit('\\').next().unwrap().to_owned();
        plan.steps.iter().map(root).collect::<Vec<_>>()
    };
    assert_eq!(offered(&lab), ["app", "app2", "doc"]);
    // Vizinho de nome parecido continua na lista, e o Windows não distingue maiúsculas.
    let shouted = lab.at("code/app").display().to_string().to_uppercase();
    lab.cfg.protected = vec![shouted.into(), lab.at("home/Documents")];
    assert_eq!(offered(&lab), ["app2"]);
    // Uma pasta lá no fundo segura a que está em volta dela.
    lab.cfg.protected = vec![lab.at("code/app2/node_modules/lib")];
    assert_eq!(offered(&lab), ["app", "doc"]);
    // Só o que se pediu: proteger o código não segura as dependências ao lado.
    lab.put("code/app/src/a.js", "");
    age(&lab.at("code/app/src"), 100);
    lab.git("code/app", &["add", "."]);
    lab.git("code/app", &["commit", "-qm", "b"]);
    age(&lab.at("code/app"), 100);
    lab.cfg.protected = vec![lab.at("code/app/src"), lab.at("does-not-exist")];
    assert_eq!(offered(&lab), ["app", "app2", "doc"]);
}

#[test]
fn commands_that_reach_a_protected_folder_do_not_run() {
    let mut lab = Lab::new();
    let store = lab.put("store/v10/files/a.bin", "x");
    let store = store.parent().unwrap().parent().unwrap().to_owned();
    lab.put("store/v10/index/a.json", "{}");
    lab.put("local/pnpm-cache/dlx/a.js", "x");
    lab.put("bin/pnpm.cmd", &format!("@echo {}\r\n", store.display()));
    lab.put("local/pip/cache/a.bin", "x");
    lab.put("bin/pip.cmd", "@exit /b 0\r\n");
    let offered = |lab: &Lab| {
        let pnpm = crate::packages::pnpm(&lab.env, &AtomicBool::new(false));
        let pip = lab.group(Group::Packages);
        let mut all: Vec<_> = pnpm.into_iter().chain(pip).collect();
        all.retain(|e| ["pip", "pnpm"].contains(&e.item.id.split(':').next().unwrap()));
        assert_eq!(all.len(), 2);
        let guard = Guard::new(&lab.env, &lab.cfg);
        all.retain_mut(|e| guard.admit(e));
        all.iter()
            .map(|e| e.item.name.pt.clone())
            .collect::<Vec<_>>()
    };
    let (pnpm, pip) = ("Pacotes sem uso do pnpm (v10)", "Cache do pip");
    assert_eq!(offered(&lab), [pnpm, pip]);
    for (folder, left) in [
        ("store", pip),
        ("store/v10/files", pip),
        ("store/v10/index", pip),
        ("local/pnpm-cache/dlx", pip),
        ("local/pip", pnpm),
        ("local/pip/cache", pnpm),
    ] {
        lab.cfg.protected = vec![lab.at(folder)];
        assert_eq!(offered(&lab), [left], "{folder}");
    }
}

/// O comando do pnpm também limpa o cache dele, que pode morar em outro lugar.
#[test]
fn pnpm_cache_moved_into_a_protected_folder_is_not_touched() {
    let mut lab = Lab::new();
    let store = lab.put("store/v10/files/a.bin", "x");
    let store = store.parent().unwrap().parent().unwrap().to_owned();
    lab.put("bin/pnpm.cmd", &format!("@echo {}\r\n", store.display()));
    lab.put("moved/pnpm/dlx/a.js", "x");
    lab.cfg.protected = vec![lab.at("moved")];
    let offered = |lab: &Lab| {
        let mut e = crate::packages::pnpm(&lab.env, &AtomicBool::new(false)).remove(0);
        let Action::Command { args, .. } = &e.item.action else {
            panic!()
        };
        // O lugar conferido é o mesmo que o comando recebe.
        let cache = e.reach.last().unwrap().display().to_string();
        let told = args.last().unwrap() == &format!("--config.cache-dir={cache}");
        (Guard::new(&lab.env, &lab.cfg).admit(&mut e), told)
    };
    lab.put("local/pnpm-cache/dlx/a.js", "x");
    assert_eq!(offered(&lab), (true, true));
    lab.var("XDG_CACHE_HOME", "moved");
    assert_eq!(offered(&lab), (false, true));
    lab.env.vars.clear();
    fs::rename(lab.at("local/pnpm-cache"), lab.at("old")).unwrap();
    junction(&lab.at("local/pnpm-cache"), &lab.at("moved/pnpm"));
    assert_eq!(offered(&lab), (false, true));
    // Só uma parte dele, por um atalho.
    fs::remove_dir(lab.at("local/pnpm-cache")).unwrap();
    fs::rename(lab.at("old"), lab.at("local/pnpm-cache")).unwrap();
    assert_eq!(offered(&lab), (true, true));
    fs::remove_dir_all(lab.at("local/pnpm-cache/dlx")).unwrap();
    junction(&lab.at("local/pnpm-cache/dlx"), &lab.at("moved/pnpm/dlx"));
    assert_eq!(offered(&lab), (false, true));
}

/// Protegida depois da simulação: a trava vale no instante de apagar, não só na tela.
#[test]
fn a_folder_protected_after_the_preview_stays() {
    let mut lab = Lab::new();
    let modules = lab.stale_project("code/app").join("node_modules");
    let cache = lab.put("local/pip/cache/a.bin", "x");
    lab.put("bin/pip.cmd", &format!("@del \"{}\"\r\n", cache.display()));
    let project = lab.found()[0].item.clone();
    let plan = lab.simulate(&[project, lab.item("pip", Group::Packages)]);
    assert_eq!(plan.steps.len(), 2);
    let e = lab.found().remove(0);
    let key = key_of(&modules).unwrap();

    lab.cfg.protected = vec![lab.at("code"), lab.at("local/pip/cache")];
    let refused = Guard::new(&lab.env, &lab.cfg).open(&e, &modules, key);
    assert!(matches!(
        refused,
        Err(Error::Refused(Refused::Protected(_)))
    ));
    let report = lab.clean(plan.clone());
    assert!(
        report
            .steps
            .iter()
            .all(|s| s.error.is_some() && s.freed == 0)
    );
    assert!(modules.join("lib/index.js").exists() && cache.exists());

    // Sem a proteção, o mesmo plano apaga: foi ela que segurou.
    lab.cfg.protected.clear();
    lab.clean(plan);
    assert!(!modules.exists() && !cache.exists());
}
