//! Caches de ferramentas: uma variável de ambiente mal apontada, ou um comando que limpa mais do que se mostrou.
use super::*;

/// Nomes comuns em pasta de trabalho que também são nomes de peças de cache.
const WORK: [&str; 10] = [
    "client/src/main.rs",
    "fe/index.js",
    "be/app.py",
    "http/server.go",
    "wheels/car.txt",
    "v1/api.json",
    "8.5/notes.md",
    "site-v2/index.html",
    // Um projeto com o Cypress descompactado dentro.
    "loja/Cypress/Cypress.exe",
    "loja/src/main.js",
];

const ELECTRON: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef/electron-v30.0.0-win32-x64.zip";

/// O que não é cache destas ferramentas fica, mesmo ao lado dele.
#[test]
fn test_browsers_and_electron_packages_leave_alone_what_is_beside_them() {
    let lab = Lab::new();
    let gone = [
        "local/Cypress/Cache/13.6.0/Cypress/Cypress.exe".to_owned(),
        format!("local/electron/Cache/{ELECTRON}"),
        "local/electron-builder/Cache/nsis/nsis-3.0/x".into(),
    ];
    let gone = gone.map(|f| lab.put(&f, "x"));
    let kept = [
        "local/Cypress/outra/x",
        "local/electron/projeto/x",
        "roaming/Cypress/cy/production/x",
    ];
    let kept = kept.map(|f| lab.put(f, "x"));
    for id in ["cypress", "electron"] {
        lab.clean(lab.plan(id, Group::Packages));
    }
    assert!(gone.iter().all(|p| !p.exists()));
    assert!(kept.iter().all(|p| p.exists()));
}

/// As duas ferramentas na mesma pasta: o tamanho não conta duas vezes.
#[test]
fn electron_packages_inside_the_builder_folder_count_once() {
    let mut lab = Lab::new();
    lab.put(&format!("local/electron-builder/Cache/{ELECTRON}"), "x");
    lab.var("ELECTRON_CONFIG_CACHE", "local/Electron-Builder/cache");
    let all = lab.group(Group::Packages);
    let one = all.iter().find(|e| e.item.id == "electron").unwrap();
    assert_eq!(one.what, [lab.at("local/electron-builder/Cache")]);
}

/// Modelos do Ollama dividem arquivos entre si: a tela mostra quanto ocupam e ensina o comando dele.
#[test]
fn ollama_models_are_shown_and_never_deleted() {
    let mut lab = Lab::new();
    lab.var("OLLAMA_MODELS", "home/modelos");
    let model = lab.put("home/modelos/blobs/sha256-1", "x");
    let all = lab.group(Group::Ai);
    let one = all.iter().find(|e| e.item.id == "ollama").unwrap();
    assert!(matches!(one.item.action, Action::Guide(_)) && !one.item.preselect);
    assert_eq!(one.what, [lab.at("home/modelos")]);
    assert_eq!(one.item.risk, Risk::Rebuild);
    assert!(lab.plan("ollama", Group::Ai).steps.is_empty());
    assert!(model.exists());
}

#[test]
fn variable_pointing_to_a_work_folder_wipes_nothing() {
    for (id, var, piece) in [
        ("pip", "PIP_CACHE_DIR", "http-v2/0/a/f"),
        ("go", "GOCACHE", "ab/ab12-d"),
        ("yarn", "YARN_CACHE_FOLDER", "v6/npm-a-1.0/x"),
        ("nuget-http", "NUGET_HTTP_CACHE_PATH", "0c14$ps_api/x.dat"),
        ("bun", "BUN_INSTALL_CACHE_DIR", "@s/a@1.0.0@@@1/x.js"),
        ("gradle", "GRADLE_USER_HOME", "caches/modules-2/x"),
        (
            "cypress",
            "CYPRESS_CACHE_FOLDER",
            "13.6.0/Cypress/Cypress.exe",
        ),
        ("electron", "ELECTRON_CONFIG_CACHE", ELECTRON),
    ] {
        let mut lab = Lab::new();
        lab.var(var, "home/dev");
        let work = match id {
            "gradle" => "home/dev/caches",
            _ => "home/dev",
        };
        let precious = WORK.map(|f| lab.put(&format!("{work}/{f}"), "x"));
        let piece = lab.put(&format!("home/dev/{piece}"), "x");
        lab.clean(lab.plan(id, Group::Packages));
        // O 8.5 é nome de versão do Gradle: ali vale o que há dentro.
        for p in &precious {
            assert!(p.exists(), "{id}: {}", p.display());
        }
        assert!(!piece.exists(), "{id}");
    }
}

/// O Yarn, o NuGet e o uv apagam a pasta inteira que a variável diz.
#[test]
fn official_command_never_wipes_a_work_folder() {
    for (id, tool, var, piece) in [
        ("yarn", "yarn", "YARN_CACHE_FOLDER", "v6/npm-a-1.0/x"),
        (
            "nuget-http",
            "dotnet",
            "NUGET_HTTP_CACHE_PATH",
            "0c14$ps_api/x.dat",
        ),
        (
            "nuget-global",
            "dotnet",
            "NUGET_PACKAGES",
            "a/1.0.0/.nupkg.metadata",
        ),
        ("uv-all", "uv", "UV_CACHE_DIR", "wheels-v6/x"),
        ("uv", "uv", "UV_CACHE_DIR", "environments-v2/x"),
    ] {
        let mut lab = Lab::new();
        lab.var(var, "home/dev");
        let wipe = format!("@rd /s /q \"{}\"\r\n", lab.at("home/dev").display());
        lab.put(&format!("bin/{tool}.cmd"), &wipe);
        let piece = lab.put(&format!("home/dev/{piece}"), "x");
        // Só com peças do cache, o comando oficial vale.
        lab.clean(lab.plan(id, Group::Packages));
        assert!(!lab.at("home/dev").exists(), "{id}");
        let precious = WORK.map(|f| lab.put(&format!("home/dev/{f}"), "x"));
        fs::create_dir_all(piece.parent().unwrap()).unwrap();
        fs::write(&piece, "x").unwrap();
        lab.clean(lab.plan(id, Group::Packages));
        assert!(precious.iter().all(|p| p.exists()), "{id}");
        assert!(!piece.exists(), "{id}");
    }
}

#[test]
fn official_command_respects_the_protected_list() {
    let mut lab = Lab::new();
    lab.var("YARN_CACHE_FOLDER", "home/Documents/yarn");
    lab.put("home/Documents/yarn/v6/npm-a-1.0/x", "x");
    lab.put("bin/yarn.cmd", "@exit /b 0\r\n");
    assert!(lab.plan("yarn", Group::Packages).steps.is_empty());
}

/// Quem leva o cache para outro disco fica com o velho no lugar: ele aparece à parte, sem o comando, que só conhece o novo.
#[test]
fn a_moved_cache_shows_what_was_left_behind() {
    for (id, var, usual, piece) in [
        ("npm", "NPM_CONFIG_CACHE", "local/npm-cache", "_cacache/x"),
        ("npx", "NPM_CONFIG_CACHE", "local/npm-cache", "_npx/ab/x"),
        ("pip", "PIP_CACHE_DIR", "local/pip/cache", "http-v2/0/a/f"),
    ] {
        let mut lab = Lab::new();
        let old = lab.put(&format!("{usual}/{piece}"), "x");
        let left = format!("{id}-old");
        let steps = |lab: &Lab| names(&lab.plan(&left, Group::Packages)).len();
        assert_eq!(steps(&lab), 0, "{id}");
        // A mesma pasta escrita de outro jeito, ou uma dentro da outra, ainda é o cache em uso.
        for same in [
            usual.to_uppercase(),
            format!("{usual}/novo"),
            "local".into(),
        ] {
            lab.var(var, &same);
            assert_eq!(steps(&lab), 0, "{id}: {same}");
        }
        junction(&lab.at("atalho"), &lab.at(usual));
        lab.var(var, "atalho");
        assert_eq!(steps(&lab), 0, "{id}");

        lab.var(var, "outro/cache");
        assert_eq!(steps(&lab), 1, "{id}");
        let new = lab.put(&format!("outro/cache/{piece}"), "x");
        assert_eq!(steps(&lab), 1, "{id}");
        lab.clean(lab.plan(&left, Group::Packages));
        assert!(!old.exists() && new.exists(), "{id}");
    }
}

/// O lugar antigo virou um atalho: o que há do outro lado não é resto de nada.
#[test]
fn a_shortcut_in_the_old_place_is_not_left_behind() {
    let mut lab = Lab::new();
    lab.put("terceiro/_cacache/x", "x");
    fs::create_dir_all(lab.at("local")).unwrap();
    junction(&lab.at("local/npm-cache"), &lab.at("terceiro"));
    lab.var("NPM_CONFIG_CACHE", "outro/cache");
    assert!(names(&lab.plan("npm-old", Group::Packages)).is_empty());
}

/// Um .npmrc ou pip.ini pode apontar para outro lugar: a ferramenta recebe a pasta que a tela mostrou.
#[test]
fn the_tool_is_told_which_folder_was_shown() {
    for (id, tool, var, shown) in [
        ("npm", "npm", "NPM_CONFIG_CACHE", "local/npm-cache"),
        ("pip", "pip", "PIP_CACHE_DIR", "local/pip/cache"),
        ("yarn", "yarn", "YARN_CACHE_FOLDER", "local/Yarn/Cache"),
        ("uv-all", "uv", "UV_CACHE_DIR", "local/uv/cache"),
        ("go", "go", "GOCACHE", "local/go-build"),
        (
            "nuget-global",
            "dotnet",
            "NUGET_PACKAGES",
            "home/.nuget/packages",
        ),
    ] {
        let lab = Lab::new();
        lab.put(&format!("{shown}/_cacache/x"), "x");
        lab.put(
            &format!("bin/{tool}.cmd"),
            &format!("@echo %{var}%> \"%~dp0said.txt\"\r\n"),
        );
        let plan = lab.plan(id, Group::Packages);
        let folder = lab.at(shown).display().to_string();
        assert!(plan.steps[0].lines[0].what.contains(&folder), "{id}");
        lab.clean(plan);
        let said = fs::read_to_string(lab.at("bin/said.txt")).unwrap();
        assert_eq!(said.trim(), folder, "{id}");
    }
}

#[test]
fn only_environments_named_by_poetry() {
    let mut lab = Lab::new();
    lab.var("POETRY_VIRTUALENVS_PATH", "home/.virtualenvs");
    let ours = "demo-app-Xy_1-9aB-py3.12";
    for name in ["my-handmade-env", "tools-py3.12", ours] {
        lab.put(&format!("home/.virtualenvs/{name}/pyvenv.cfg"), "");
    }
    // Uma biblioteca clonada para ser editada segura o ambiente.
    lab.put("home/.virtualenvs/lib-Xy_1-9aB-py3.12/pyvenv.cfg", "");
    lab.put(
        "home/.virtualenvs/lib-Xy_1-9aB-py3.12/src/lib/.git/HEAD",
        "",
    );
    let found = lab.group(Group::Packages);
    let found: Vec<&str> = found
        .iter()
        .filter(|e| e.item.by_hand)
        .filter_map(|e| e.item.id.strip_prefix("poetry-venv:"))
        .collect();
    assert_eq!(found, [ours]);
}

/// Baixado por número de versão fixo, o modelo não tem referência nenhuma, e é a única cópia.
#[test]
fn pinned_model_is_not_an_old_version() {
    let lab = Lab::new();
    let hub = "home/.cache/huggingface/hub";
    let exe = lab.put("bin/hf.cmd", "");
    lab.put(&format!("{hub}/models--a--pinned/snapshots/aaa/m.bin"), "x");
    let prune = |lab: &Lab| {
        let all = lab.group(Group::Ai);
        all.into_iter().find(|e| e.item.id == "hf-prune")
    };
    assert!(prune(&lab).is_none());
    lab.put(&format!("{hub}/models--a--live/snapshots/bbb/m.bin"), "x");
    lab.put(&format!("{hub}/models--a--live/snapshots/ccc/m.bin"), "x");
    lab.put(&format!("{hub}/models--a--live/refs/main"), "ccc");
    let e = prune(&lab).unwrap();
    assert_eq!(e.item.risk, Risk::Rebuild);
    let args = tools::args(["cache", "rm", "bbb", "--yes"]);
    assert_eq!(e.item.action, Action::Command { exe, args });
    // A referência aponta para uma versão que nem está aqui: nada prova que a outra é velha.
    lab.put(&format!("{hub}/models--a--live/refs/main"), "ddd");
    assert!(prune(&lab).is_none());
}

#[test]
fn docker_on_this_computer_and_its_real_error() {
    let lab = Lab::new();
    let docker = |host: &str, df: &str| {
        let script = format!("@if \"%1\"==\"context\" (echo {host}) else ({df})\r\n");
        lab.put("bin/docker.cmd", &script);
        let plan = lab.plan("docker-prune", Group::Containers);
        plan.steps[0].item.blocked.clone()
    };
    let ok = r#"echo {"Type":"Images","Reclaimable":"1GB"}"#;
    let here = "npipe:////./pipe/docker_engine";
    assert_eq!(docker(here, ok), None);
    for host in [
        "tcp://localhost:2375",
        "tcp://server:2375",
        "tcp://localhost.evil.com:2375",
        "ssh://me@box",
    ] {
        assert!(docker(host, ok).is_some(), "{host}");
    }
    let said = docker(here, "echo access denied 1>&2 & exit /b 1");
    assert!(said.unwrap().pt.contains("access denied"));
}

/// O mapa pinta só o que sai: do armazém do pnpm, os pacotes sem dono, e nunca a pasta vizinha que o comando também lê.
#[test]
fn places_say_how_much_can_leave_each_folder() {
    let lab = Lab::new();
    let big = "x".repeat(50_000);
    let used = lab.put("local/store/usado", &big);
    lab.put("local/store/orfao", &big);
    fs::hard_link(used, lab.at("code/usado")).unwrap();
    let places = |meter: Meter, tool: bool| {
        let e = Entry::new(
            "x",
            Text::default(),
            Group::Packages,
            Risk::Safe,
            Text::default(),
        );
        let store = [lab.at("local/store")];
        let mut e = if tool {
            e.command(lab.at("bin/x.exe"), vec![], store)
        } else {
            e.delete(store)
        };
        e.watch = vec![lab.at("local")];
        let mut e = e.meter(meter);
        e.measure(&Default::default(), &AtomicBool::new(false));
        assert_eq!(e.item.places.len(), 1);
        e.item.places.remove(0)
    };
    let all = places(Meter::All, false);
    assert!(all.whole && all.path == lab.at("local/store") && all.bytes >= 100_000);
    assert_eq!(places(Meter::Links, true), all);
    let some = places(Meter::Unlinked, true);
    assert!(!some.whole && some.bytes >= 50_000 && some.bytes < 100_000);
}

/// O histórico não pode chamar de crescimento o que só não deu para ler da outra vez.
#[test]
fn a_folder_that_did_not_open_is_told_apart_from_an_empty_one() {
    let lab = Lab::new();
    lab.put("local/x/a", "1");
    let read = |folders: [&str; 2]| {
        let e = Entry::new(
            "x",
            Text::default(),
            Group::Packages,
            Risk::Safe,
            Text::default(),
        );
        let mut e = e.delete([lab.at("local/x")]);
        e.what = folders.map(|p| lab.at(p)).to_vec();
        e.measure(&Default::default(), &AtomicBool::new(false));
        e.item.unread
    };
    assert!(!read(["local/x", "local/x/a"]));
    assert!(read(["local/x", "local/sumiu"]));
}

#[test]
fn a_shortcut_is_not_itself() {
    let lab = Lab::new();
    lab.put("real/files/00/x", "");
    junction(&lab.at("link"), &lab.at("real"));
    // A pasta temporária pode vir com nome abreviado (RUNNER~1).
    let root = lab.at("").canonicalize().unwrap();
    let root = PathBuf::from(root.to_str().unwrap().trim_start_matches(r"\\?\"));
    let itself = |p: &str| crate::packages::is_itself(&root.join(p));
    assert!(itself(r"real\files"));
    assert!(!itself(r"link\files"));
    junction(&lab.at("real/files/01"), &lab.at("link"));
    assert!(!itself(r"real\files"));
}
