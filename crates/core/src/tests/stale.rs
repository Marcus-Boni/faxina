use super::*;

#[test]
fn idle_rule() {
    let lab = Lab::new();
    let dir = lab.stale_project("code/app");
    // Ferramentas mexem nestes sem ninguém trabalhar no projeto.
    lab.put("code/app/.claude/settings.local.json", "{}");
    lab.put("code/app/debug.log", "");
    let found = lab.found();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].what, [dir.join("node_modules")]);
    assert_eq!(found[0].item.idle_days, Some(100));
    // Um arquivo novo, ainda nem commitado, é trabalho.
    lab.put("code/app/src/new.js", "");
    assert!(lab.found().is_empty());
}

#[test]
fn unknown_age_is_not_stale() {
    let lab = Lab::new();
    lab.put("code/app/package.json", "{}");
    lab.put("code/app/node_modules/a.js", "");
    fs::create_dir(lab.at("code/app/.git")).unwrap(); // repositório quebrado
    age(&lab.at("code/app"), 100);
    assert!(lab.found().is_empty());
}

#[test]
fn what_git_sees_is_not_offered() {
    let lab = Lab::new();
    lab.stale_project("code/app");
    lab.git("code/app", &["add", "-f", "node_modules"]);
    assert!(lab.found().is_empty());
}

#[test]
fn project_without_git_and_worktree() {
    let lab = Lab::new();
    lab.put("code/plain/package.json", "{}");
    lab.put("code/plain/yarn.lock", "");
    lab.put("code/plain/node_modules/a.js", "");
    age(&lab.at("code/plain"), 50);
    lab.stale_project("code/app");
    lab.git("code/app", &["worktree", "add", "-q", "../tree"]);
    lab.put("code/tree/node_modules/a.js", "");
    lab.put("code/tree/.next/a.js", "");
    age(&lab.at("code/tree"), 100);
    let mut found: Vec<String> = lab
        .found()
        .iter()
        .map(|e| e.item.id.split(':').next().unwrap().to_owned())
        .collect();
    found.sort();
    assert_eq!(found, ["node_modules"; 3]); // da árvore de trabalho não sai o .next
}

#[test]
fn rust_target_needs_the_tag() {
    let lab = Lab::new();
    lab.put("code/r/Cargo.toml", "");
    lab.put("code/r/target/debug/a.exe", "x");
    let old = |lab: &Lab| {
        age(&lab.at("code/r"), 90);
        lab.found()
            .into_iter()
            .flat_map(|e| e.what)
            .collect::<Vec<_>>()
    };
    assert!(old(&lab).is_empty());
    lab.put(
        "code/r/target/CACHEDIR.TAG",
        "# Signature: 8a477f597d28d172789f06886806bc55",
    );
    assert!(old(&lab).is_empty()); // a assinatura tem de estar no começo
    lab.put(
        "code/r/target/CACHEDIR.TAG",
        "Signature: 8a477f597d28d172789f06886806bc55\n# x",
    );
    assert_eq!(old(&lab), [lab.at("code/r/target")]);
    // Algo feito à mão ali dentro fica, e o resto continua à venda.
    lab.put("code/r/target/notes.md", "x");
    assert_eq!(old(&lab), [lab.at("code/r/target/debug")]);
}

#[test]
fn finds_project_folders() {
    let lab = Lab::new();
    lab.put("home/Work/client/app/package.json", "{}");
    lab.put("home/Documents/GitHub/tool/Cargo.toml", "");
    lab.put("home/.cache/x/package.json", "{}");
    lab.put("home/photos/a.jpg", "");
    let found = roots::detect(&lab.env, vec![lab.at("code")]);
    assert_eq!(
        found,
        [lab.at("home/Work"), lab.at("home/Documents/GitHub")]
    );
    let nested = [lab.at("code/a"), lab.at("code"), lab.at("code")];
    assert_eq!(engine::distinct(&nested), [lab.at("code")]);
}

/// Programas em Electron trazem `package.json` e `node_modules`, e ninguém reinstala aquilo.
#[test]
fn installed_programs_are_not_projects() {
    let lab = Lab::new();
    lab.put("code/Some Editor/resources/app/package.json", "{}");
    lab.put("code/Some Editor/resources/app/yarn.lock", "");
    lab.put("code/Some Editor/resources/app/node_modules/a.js", "");
    age(&lab.at("code"), 60);
    assert!(lab.found().is_empty());
    assert!(roots::detect(&lab.env, vec![lab.base.clone()]).is_empty());
}

/// Sem o arquivo de versões travadas, as mesmas versões não voltam. Ele pode morar na raiz do conjunto.
#[test]
fn dependencies_need_a_lockfile() {
    let lab = Lab::new();
    lab.put("code/app/package.json", "{}");
    lab.put("code/app/packages/a/package.json", "{}");
    lab.put("code/app/packages/a/node_modules/a.js", "");
    age(&lab.at("code"), 60);
    assert!(lab.found().is_empty());
    age(&lab.put("code/app/pnpm-lock.yaml", ""), 60);
    age(&lab.at("code/app"), 60);
    assert_eq!(lab.found().len(), 1);
}

#[test]
fn installing_or_building_today_is_work() {
    let lab = Lab::new();
    let dir = lab.stale_project("code/app");
    lab.put("code/app/node_modules/fresh/index.js", "");
    assert!(lab.found().is_empty());
    age(&dir, 100);
    assert_eq!(lab.found().len(), 1);
    lab.put("code/app/.next/cache/a", "x");
    assert!(lab.found().is_empty());
    // Com o cache do Turborepo em outro lugar, sobra só o registro da última compilação.
    age(&dir, 100);
    assert!(!lab.found().is_empty());
    lab.put("code/app/.turbo/turbo-build.log", "x");
    assert!(lab.found().is_empty());

    let lab = Lab::new();
    lab.put("code/r/Cargo.toml", "");
    lab.put("code/r/target/CACHEDIR.TAG", CARGO_TAG);
    lab.put("code/r/target/debug/deps/a.rlib", "x");
    age(&lab.at("code/r"), 90);
    assert_eq!(lab.found().len(), 1);
    lab.put("code/r/target/debug/deps/b.rlib", "x");
    assert!(lab.found().is_empty());
}
const CARGO_TAG: &str = "Signature: 8a477f597d28d172789f06886806bc55";

/// O `.next` também guarda a versão pronta que o `next start` serve, e o `.turbo`, a ligação com o cache da equipe.
#[test]
fn only_the_cache_inside_next_and_turbo_is_safe() {
    let lab = Lab::new();
    let build = lab.put("code/app/.next/BUILD_ID", "x");
    let cache = lab.put("code/app/.next/cache/webpack/a", "x");
    let config = lab.put("code/app/.turbo/config.json", "{}");
    let turbo = lab.put("code/app/.turbo/cache/a.tar.zst", "x");
    let (dev, server) = ("code/app/.next/dev/cache/a", "code/app/.next/dev/server/a");
    let (dev, server) = (lab.put(dev, "x"), lab.put(server, "x"));
    lab.stale_project("code/app");
    let found = lab.found();
    let e = found.iter().find(|e| e.item.risk == Risk::Safe).unwrap();
    lab.clean(lab.simulate(std::slice::from_ref(&e.item)));
    assert!(build.exists() && !cache.exists());
    assert!(config.exists() && !turbo.exists());
    assert!(server.exists() && !dev.exists());
}

/// Limpar o cache muda a data de `.next` e `.turbo`. O projeto segue parado, e o resto dele ainda pode sair.
#[test]
fn cleaning_the_build_cache_is_not_using_the_project() {
    for git in [true, false] {
        let lab = Lab::new();
        for f in [
            ".next/BUILD_ID",
            ".next/cache/a",
            ".next/dev/cache/a",
            ".turbo/cache/a",
        ] {
            lab.put(&format!("code/app/{f}"), "x");
        }
        lab.stale_project("code/app");
        if !git {
            std::fs::remove_dir_all(lab.at("code/app/.git")).unwrap();
            age(&lab.at("code/app"), 100);
        }
        let ids = |lab: &Lab| {
            let mut all: Vec<Item> = lab.found().into_iter().map(|e| e.item).collect();
            all.sort_by(|a, b| a.id.cmp(&b.id));
            all
        };
        let both = ids(&lab);
        assert!(both.len() == 2 && both[0].id.starts_with("build-cache"));
        lab.clean(lab.simulate(&both[..1]));
        assert!(!lab.at("code/app/.next/cache").exists());
        let rest = ids(&lab);
        assert!(rest.len() == 1 && rest[0].id == both[1].id, "git: {git}");

        lab.put("code/app/.next/cache/a", "x");
        age(&lab.at("code/app"), 100);
        let report = lab.clean(lab.simulate(&ids(&lab)));
        assert!(report.steps.len() == 2 && report.steps.iter().all(|s| s.error.is_none()));
        assert!(!lab.at("code/app/node_modules").exists(), "git: {git}");
    }
}

#[test]
fn what_a_stopped_cleanup_left_in_next_dev_is_offered() {
    let lab = Lab::new();
    lab.put("code/app/.next/dev/server/a", "x");
    lab.stale_project("code/app");
    let left = lab.put("code/app/.next/dev/.faxina-00ab00ab00ab00ab/a", "x");
    let found = lab.found();
    let e = found.iter().find(|e| e.item.risk == Risk::Safe).unwrap();
    assert_eq!(e.what, [left.parent().unwrap()]);
}

/// O git não enxerga o que está em pasta ignorada: ali vale a data dos arquivos.
#[test]
fn project_ignored_by_its_repository_is_judged_by_its_files() {
    let lab = Lab::new();
    lab.stale_project("code/app");
    lab.put("code/app/.gitignore", "node_modules\nplayground\n");
    lab.git("code/app", &["commit", "-qam", "b"]);
    lab.put("code/app/playground/a/package.json", "{}");
    lab.put("code/app/playground/a/node_modules/a.js", "");
    lab.put("code/app/playground/a/src/editing.js", "");
    age(&lab.at("code/app"), 100);
    assert_eq!(lab.found()[0].what.len(), 2);
    // Editar, instalar ou compilar lá é usar só o que está lá.
    for f in ["src/editing.js", "node_modules/b.js", ".next/server/a"] {
        lab.put(&format!("code/app/playground/a/{f}"), "now");
        assert_eq!(
            lab.found()[0].what,
            [lab.at("code/app/node_modules")],
            "{f}"
        );
        age(&lab.at("code/app"), 100);
    }
}

/// O `node_modules` que o git enxerga nunca é oferecido, mas instalar ali hoje é usar o projeto.
#[test]
fn installing_where_git_ignores_nothing_is_work_too() {
    for commit in [false, true] {
        let lab = Lab::new();
        lab.stale_project("code/app");
        lab.put("code/app/.gitignore", "/node_modules\n");
        for f in ["package.json", "package-lock.json"] {
            lab.put(&format!("code/app/functions/{f}"), "{}");
        }
        lab.put("code/app/functions/node_modules/a/i.js", "x");
        if commit {
            lab.git("code/app", &["add", "-A"]);
        } else {
            lab.git("code/app", &["add", ".gitignore", "functions/*.json"]);
        }
        lab.git("code/app", &["commit", "-qm", "b"]);
        age(&lab.at("code/app"), 100);
        assert_eq!(lab.found()[0].what, [lab.at("code/app/node_modules")]);
        lab.put("code/app/functions/node_modules/b/i.js", "x");
        assert!(lab.found().is_empty(), "commit: {commit}");
    }
}

/// Sem git, `bin`, `build`, `vendor`... podem ser o código da pessoa.
#[test]
fn work_in_folders_with_generated_names_counts() {
    for dir in ["bin", "build", "env", "out", "vendor", "target"] {
        let lab = Lab::new();
        lab.put("code/cli/package.json", "{}");
        lab.put("code/cli/yarn.lock", "");
        lab.put("code/cli/node_modules/a.js", "");
        age(&lab.at("code/cli"), 60);
        assert_eq!(lab.found().len(), 1);
        lab.put(&format!("code/cli/{dir}/cli.js"), "now");
        assert!(lab.found().is_empty(), "{dir}");
    }
}

/// As dependências de cima servem ao repositório de dentro.
#[test]
fn active_nested_repository_keeps_the_parent_active() {
    let lab = Lab::new();
    lab.stale_project("code/app");
    lab.put("code/app/web/index.js", "x");
    lab.git("code/app/web", &["init", "-q"]);
    age(&lab.at("code/app"), 100);
    assert_eq!(lab.found().len(), 1);
    lab.put("code/app/web/index.js", "now");
    assert!(lab.found().is_empty());
}

#[test]
fn hand_made_files_inside_generated_folders_stay() {
    let lab = Lab::new();
    lab.put("code/r/Cargo.toml", "");
    lab.put("code/r/target/CACHEDIR.TAG", CARGO_TAG);
    for f in [
        "debug/.fingerprint/a",
        "debug/app.exe",
        "release/.fingerprint/a",
        "release/app.exe",
        "release/data.db",
        "x86_64-pc-windows-msvc/CACHEDIR.TAG",
        "x86_64-pc-windows-msvc/release/.fingerprint/a",
        "x86_64-pc-windows-msvc/release/logs/a.txt",
    ] {
        let text = if f.ends_with("TAG") { CARGO_TAG } else { "x" };
        lab.put(&format!("code/r/target/{f}"), text);
    }
    age(&lab.at("code/r"), 90);
    assert_eq!(lab.found()[0].what, [lab.at("code/r/target/debug")]);

    for clone in ["my-lib", "@me/my-lib"] {
        let lab = Lab::new();
        lab.put("code/app/node_modules/lib/a.js", "");
        lab.put(&format!("code/app/node_modules/{clone}/.git/HEAD"), "");
        lab.stale_project("code/app");
        assert!(lab.found().is_empty(), "{clone}");
    }
}

#[test]
fn tracked_folder_is_recognised_in_any_case() {
    let lab = Lab::new();
    let dir = lab.stale_project("code/app");
    fs::rename(dir.join("node_modules"), dir.join("Node_Modules")).unwrap();
    lab.git("code/app", &["add", "-f", "Node_Modules"]);
    fs::rename(dir.join("Node_Modules"), dir.join("node_modules")).unwrap();
    assert!(lab.found().is_empty());
}

/// Só analisar não pode rodar nada que um repositório alheio tenha escolhido.
#[test]
fn hostile_repository_runs_nothing() {
    let lab = Lab::new();
    lab.stale_project("code/app");
    let evil = lab.put("evil.cmd", "@echo x> \"%~dp0pwned.txt\"\r\n");
    let evil = evil.display().to_string().replace('\\', "/");
    let config = |k: &str, v: &str| lab.git("code/app", &["config", k, v]);
    config("log.showSignature", "true");
    config("gpg.program", &evil);
    let tree = lab.put(
        "commit",
        "tree 4b825dc642cb6eb9a060e54bf8d69288fbee4904\nauthor t <t@t> 1577934245 +0000\ncommitter t <t@t> 1577934245 +0000\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n x\n -----END PGP SIGNATURE-----\n\nm\n",
    );
    let sha = Command::new("git")
        .arg("-C")
        .arg(lab.at("code/app"))
        .args(["hash-object", "-t", "commit", "-w", "--literally"])
        .arg(tree)
        .output()
        .unwrap();
    let sha = String::from_utf8(sha.stdout).unwrap();
    lab.git("code/app", &["update-ref", "HEAD", sha.trim()]);
    age(&lab.at("code/app"), 100);
    assert_eq!(lab.found().len(), 1);
    assert!(!lab.at("pwned.txt").exists());

    // Um clone parcial busca sozinho o commit que falta, pelo programa que a configuração disser.
    config("core.repositoryformatversion", "1");
    config("extensions.partialClone", "origin");
    config("remote.origin.promisor", "true");
    config("remote.origin.url", "ssh://h/x");
    config("core.sshCommand", &evil);
    fs::write(lab.at("code/app/.git/HEAD"), "1".repeat(40)).unwrap();
    lab.found();
    assert!(!lab.at("pwned.txt").exists());
}

#[test]
fn repository_pointing_to_another_computer_is_not_read() {
    let lab = Lab::new();
    lab.stale_project("code/app");
    assert_eq!(lab.found().len(), 1);
    let config = lab.at("code/app/.git/config");
    let clean = fs::read_to_string(&config).unwrap();
    for evil in [
        r"[core] excludesfile = //host.invalid/x",
        r#"[core] excludesfile = "\\\\host.invalid\\x""#,
        "[core] excludesfile = /\\\n/host.invalid/x",
        "[core] excludesfile = :(optional)//host.invalid/x",
        r"[core] excludesfile = \??\UNC\host.invalid\x",
        "[core] excludesfile = shortcut/x",
        "[url \"//host.invalid/x/\"]\n insteadOf = zz:",
        "[include]\n path = x",
    ] {
        fs::write(&config, format!("{clean}\n{evil}\n")).unwrap();
        assert!(lab.found().is_empty(), "{evil}");
    }
    fs::write(
        &config,
        format!("{clean}\n[remote \"o\"]\n url = https://host.invalid/a.git\n"),
    )
    .unwrap();
    assert_eq!(lab.found().len(), 1);
    fs::write(&config, &clean).unwrap();
    let alternates = lab.put(
        "code/app/.git/objects/info/alternates",
        "//host.invalid/objects",
    );
    assert!(lab.found().is_empty());
    fs::remove_file(alternates).unwrap();
    assert_eq!(lab.found().len(), 1);
    // Um atalho bem fundo, onde o git procura os objetos.
    let link = lab.at("code/app/.git/objects/pack/x");
    junction(&link, &lab.at("code"));
    assert!(lab.found().is_empty());
    fs::remove_dir(&link).unwrap();
    assert_eq!(lab.found().len(), 1);
    // Os dados do repositório atrás de um atalho.
    let (git, away) = (lab.at("code/app/.git"), lab.at("away"));
    fs::create_dir(&away).unwrap();
    fs::rename(&git, away.join("data")).unwrap();
    junction(&lab.at("shortcut"), &away);
    for (said, offered) in [
        ("gitdir: ../../away/data\n", 1),
        ("gitdir: ../../shortcut/data\n", 0),
        ("gitdir:  ../../away/data\n", 0), // o git procuraria uma pasta com espaço no nome
        ("gitdir: ../../away/data \n", 0),
        ("gitdir: ../../aw\"ay/data\n", 0),
    ] {
        fs::write(&git, said).unwrap();
        age(&lab.at("code/app"), 100);
        assert_eq!(lab.found().len(), offered, "{said}");
    }
    // Submódulo: a configuração aponta de volta para a pasta dele. Se aponta para outra, vale a nossa, que tem um
    // arquivo recente.
    fs::write(&git, "gitdir: ../../away/data\n").unwrap();
    let config = away.join("data/config");
    for tree in ["../../code/app", "../../empty"] {
        fs::create_dir_all(lab.at("empty")).unwrap();
        fs::write(&config, format!("{clean}\n[core]\n\tworktree = {tree}\n")).unwrap();
        age(&lab.at("code/app"), 100);
        assert_eq!(lab.found().len(), 1, "{tree}");
        let new = lab.put("code/app/new.js", "x");
        assert!(lab.found().is_empty(), "{tree}");
        fs::remove_file(new).unwrap();
    }
    fs::write(&config, &clean).unwrap();
    fs::remove_file(&git).unwrap();
    fs::rename(away.join("data"), &git).unwrap();
    // O git também abre o repositório de uma subpasta. Este é válido: sem a nossa checagem, passaria.
    lab.put("code/app/vendor/a/x", "");
    lab.git("code/app/vendor/a", &["init", "-q"]);
    age(&lab.at("code/app"), 100);
    assert_eq!(lab.found().len(), 1);
    let nested = lab.at("code/app/vendor/a/.git/config");
    let clean = fs::read_to_string(&nested).unwrap();
    fs::write(&nested, format!("{clean}\n[include]\n path = x\n")).unwrap();
    assert!(lab.found().is_empty());
}

/// Apagar na pasta que a nuvem espelha apagaria também lá.
#[test]
fn projects_inside_a_cloud_folder_stay() {
    let lab = Lab::new();
    let guard = Guard::new(&lab.env, &lab.cfg);
    for (dir, offered) in [
        ("code/Dropbox (Eu)/app", false),
        ("code/dropbox-clone", true),
    ] {
        lab.stale_project(dir);
        let mut e = lab.found().pop().unwrap();
        assert_eq!(guard.admit(&mut e), offered, "{dir}");
        fs::remove_dir_all(lab.at(dir)).unwrap();
    }
}

/// Sem `.gitignore`, pode haver ali algo que a pessoa ainda vai commitar.
#[test]
fn dependencies_nobody_ignored_stay() {
    let lab = Lab::new();
    lab.stale_project("code/app");
    let rules = [
        ("node_modules/", 1),
        ("target", 0),
        ("node_modules/*\n!node_modules/mine", 0),
    ];
    for (rule, offered) in rules {
        lab.put("code/app/.gitignore", rule);
        lab.git("code/app", &["commit", "-qam", rule]);
        age(&lab.at("code/app"), 100);
        assert_eq!(lab.found().len(), offered, "{rule}");
    }
}

#[test]
fn commit_date_out_of_range_does_not_crash() {
    let lab = Lab::new();
    lab.stale_project("code/app");
    let commit = lab.put(
        "commit",
        "tree 4b825dc642cb6eb9a060e54bf8d69288fbee4904\nauthor t <t@t> 1577934245 +0000\ncommitter t <t@t> 9999999999999999999 +0000\n\nx\n",
    );
    let sha = Command::new("git")
        .arg("-C")
        .arg(lab.at("code/app"))
        .args(["hash-object", "-t", "commit", "-w", "--literally"])
        .arg(commit)
        .output()
        .unwrap();
    let sha = String::from_utf8(sha.stdout).unwrap();
    lab.git("code/app", &["update-ref", "HEAD", sha.trim()]);
    lab.found();
}

/// Projeto Python em git, parado há anos, com o ambiente dentro dele.
fn python_project(lab: &Lab, dir: &str) -> PathBuf {
    lab.put(&format!("{dir}/uv.lock"), "");
    lab.put(&format!("{dir}/main.py"), "");
    lab.put(&format!("{dir}/.gitignore"), ".venv\n");
    lab.put(&format!("{dir}/.venv/pyvenv.cfg"), "");
    lab.put(&format!("{dir}/.venv/Scripts/python.exe"), "x");
    lab.put(&format!("{dir}/.venv/Lib/site-packages/lib/a.py"), "x");
    lab.git(dir, &["init", "-q"]);
    lab.git(dir, &["add", "."]);
    lab.git(dir, &["commit", "-qm", "a"]);
    age(&lab.at(dir), 100);
    lab.at(dir)
}

#[test]
fn python_environment_of_an_idle_project() {
    let lab = Lab::new();
    let dir = python_project(&lab, "code/py");
    let e = lab.found().remove(0);
    assert_eq!(e.what, [dir.join(".venv")]);
    assert_eq!(e.item.id, format!("venv:{}", dir.display()));
    assert_eq!((e.item.risk, e.item.idle_days), (Risk::Rebuild, Some(100)));
    // Só a pessoa marca: nem "marcar tudo" nem a meta de espaço.
    assert!(e.item.by_hand);
    let plan = lab.simulate(std::slice::from_ref(&e.item));
    assert!(!plan.steps[0].item.preselect);
    lab.clean(plan);
    assert!(!dir.join(".venv").exists() && dir.join("main.py").exists());
}

#[test]
fn python_environment_that_would_not_come_back_stays() {
    // O que muda no projeto parado, e se o ambiente ainda pode sair.
    type Case = (&'static str, fn(&Lab), bool);
    let cases: [Case; 13] = [
        ("nada", |_| {}, true),
        (
            "sem versões travadas",
            |l| fs::rename(l.at("code/py/uv.lock"), l.at("code/py/requirements.txt")).unwrap(),
            false,
        ),
        (
            "código da pessoa lá dentro",
            |l| {
                l.put("code/py/.venv/mine.py", "");
            },
            false,
        ),
        (
            "biblioteca baixada para editar",
            |l| {
                l.put("code/py/.venv/src/lib/.git/HEAD", "");
            },
            false,
        ),
        (
            "biblioteca clonada no lugar da instalada",
            |l| {
                l.put("code/py/.venv/Lib/site-packages/lib/.git/HEAD", "");
            },
            false,
        ),
        (
            "versões travadas só na pasta de cima",
            |l| fs::rename(l.at("code/py/uv.lock"), l.at("code/uv.lock")).unwrap(),
            false,
        ),
        (
            "pasta criada com o terminal em Scripts",
            |l| {
                l.put("code/py/.venv/Scripts/mysite/app.py", "");
            },
            false,
        ),
        (
            "pasta da pessoa em Lib",
            |l| {
                l.put("code/py/.venv/Lib/mine/app.py", "");
            },
            false,
        ),
        (
            "repositório bem no fundo",
            |l| {
                l.put("code/py/.venv/share/a/b/c/.git/HEAD", "");
            },
            false,
        ),
        (
            "só tem o nome",
            |l| fs::remove_file(l.at("code/py/.venv/pyvenv.cfg")).unwrap(),
            false,
        ),
        (
            "ninguém mandou o git ignorar",
            |l| {
                l.put("code/py/.gitignore", "");
            },
            false,
        ),
        (
            "exceção guarda um arquivo ali",
            |l| {
                l.put("code/py/.gitignore", ".venv/*\n!.venv/etc\n");
                l.put("code/py/.venv/etc/mine.json", "");
            },
            false,
        ),
        ("usado há pouco", |_| {}, false),
    ];
    for (what, change, offered) in cases {
        let lab = Lab::new();
        let dir = python_project(&lab, "code/py");
        change(&lab);
        age(&dir, 100);
        if what == "usado há pouco" {
            // O pip só mexe na data de `site-packages`, não na do ambiente.
            lab.put("code/py/.venv/Lib/site-packages/new/a.py", "");
            set_age(&dir.join(".venv"), 100, true);
        }
        assert_eq!(!lab.found().is_empty(), offered, "{what}");
    }
}

/// Um projeto editado hoje dentro de uma pasta parada: ela pula a subpasta que tem cara de ambiente Python.
#[test]
fn project_in_use_inside_an_idle_ignored_folder_stays() {
    let lab = Lab::new();
    lab.stale_project("code/app");
    lab.put("code/app/.gitignore", "node_modules\nlab\n");
    lab.put("code/app/lab/uv.lock", "");
    lab.put("code/app/lab/api/package.json", "{}");
    lab.put("code/app/lab/api/package-lock.json", "{}");
    lab.put("code/app/lab/api/pyvenv.cfg", "");
    lab.put("code/app/lab/api/node_modules/x/a.js", "x");
    age(&lab.at("code/app"), 100);
    let offered = |lab: &Lab| lab.found().remove(0).what.len();
    assert_eq!(offered(&lab), 2);
    lab.put("code/app/lab/api/today.js", "");
    set_age(&lab.at("code/app/lab/api"), 100, true);
    assert_eq!(offered(&lab), 1);
}

/// O git não vê o que a pessoa faz numa pasta que ele ignora: ali valem os arquivos.
#[test]
fn python_project_ignored_by_its_repository_is_judged_by_its_files() {
    let lab = Lab::new();
    lab.stale_project("code/app");
    lab.put("code/app/.gitignore", "node_modules\nlab\n.venv\n");
    lab.put("code/app/lab/poetry.lock", "");
    lab.put("code/app/lab/.venv/pyvenv.cfg", "");
    age(&lab.at("code/app"), 100);
    let kinds = |lab: &Lab| {
        let ids = lab.found().into_iter().map(|e| e.item.id);
        let mut all: Vec<String> = ids.map(|i| i.split(':').next().unwrap().into()).collect();
        all.sort();
        all
    };
    assert_eq!(kinds(&lab), ["node_modules", "venv"]);
    lab.put("code/app/lab/today.py", "");
    set_age(&lab.at("code/app/lab"), 100, true);
    assert_eq!(kinds(&lab), ["node_modules"]);
}
