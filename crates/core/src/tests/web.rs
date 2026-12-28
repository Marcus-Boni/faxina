//! Aplicativos feitos com o Chromium: só o que eles baixam de novo pode sair.
use super::*;

/// O que o Chromium guarda num perfil e não volta sozinho.
const KEPT: [&str; 9] = [
    "Preferences",
    "Network/Cookies",
    "Local Storage/leveldb/a.log",
    "Session Storage/a.log",
    "IndexedDB/site/a.ldb",
    "Service Worker/Database/a.ldb",
    "WebStorage/1/IndexedDB/a.ldb",
    "WebStorage/QuotaManager",
    "Cache/anotacoes.txt",
];
const CACHE: [&str; 5] = [
    "Cache/Cache_Data/a",
    "Code Cache/js/a",
    "GPUCache/a",
    "DawnGraphiteCache/a",
    "DawnWebGPUCache/a",
];
const OFFLINE: [&str; 2] = [
    "Service Worker/CacheStorage/x/a",
    "WebStorage/1/CacheStorage/a",
];

fn profile(lab: &Lab, dir: &str) {
    for f in KEPT.iter().chain(&CACHE).chain(&OFFLINE) {
        lab.put(&format!("{dir}/{f}"), &"x".repeat(5000));
    }
}
/// (o que sobrou de `files`, quantos havia)
fn left(lab: &Lab, dir: &str, files: &[&str]) -> usize {
    let there = |f: &&&str| lab.at(&format!("{dir}/{f}")).exists();
    files.iter().filter(there).count()
}

#[test]
fn apps_lose_only_what_they_download_again() {
    let lab = Lab::new();
    let view = "local/Packages/123.Chat_abc/LocalCache/Local/Chat/EBWebView";
    let apps = [
        ("roaming/Notion", "roaming/Notion"),
        ("roaming/Notion", "roaming/Notion/Partitions/notion"),
        (
            view,
            "local/Packages/123.Chat_abc/LocalCache/Local/Chat/EBWebView/Default",
        ),
        (
            "local/Microsoft/Olk/EBWebView",
            "local/Microsoft/Olk/EBWebView/Default",
        ),
    ];
    for (data, dir) in apps {
        lab.put(&format!("{data}/Local State"), "{}");
        profile(&lab, dir);
    }
    let found = lab.group(Group::Browsers);
    let by = |start: &str| {
        let of = found.iter().filter(|e| e.item.id.starts_with(start));
        of.map(|e| e.item.clone()).collect::<Vec<_>>()
    };
    let (caches, offline) = (by("app-cache:"), by("app-offline:"));
    let mut named: Vec<_> = caches.iter().map(|i| i.name.pt.to_string()).collect();
    named.sort();
    assert_eq!(named, ["Chat: cache", "Notion: cache", "Outlook: cache"]);
    assert!(offline.len() == 3 && offline.iter().all(|i| i.by_hand && i.risk == Risk::Rebuild));

    let plan = lab.simulate(&caches);
    lab.clean(plan);
    for (_, dir) in apps {
        let left = |files: &[&str]| left(&lab, dir, files);
        assert_eq!(
            (left(&KEPT), left(&CACHE), left(&OFFLINE)),
            (9, 0, 2),
            "{dir}"
        );
    }
    let plan = lab.simulate(&offline);
    lab.clean(plan);
    for (_, dir) in apps {
        assert_eq!(
            (left(&lab, dir, &KEPT), left(&lab, dir, &OFFLINE)),
            (9, 0),
            "{dir}"
        );
    }
}

/// Um perfil interno sem `Preferences` continua sendo um perfil depois que `Code Cache` sai.
#[test]
fn cache_and_offline_copies_leave_in_one_cleanup() {
    let lab = Lab::new();
    let inner = "roaming/Notion/Partitions/notion";
    lab.put("roaming/Notion/Local State", "{}");
    profile(&lab, "roaming/Notion");
    profile(&lab, inner);
    std::fs::remove_file(lab.at(&format!("{inner}/Preferences"))).unwrap();
    let mut both = lab.group(Group::Browsers);
    both.retain(|e| e.item.id.starts_with("app-"));
    let both: Vec<_> = both.into_iter().map(|e| e.item).collect();
    let report = lab.clean(lab.simulate(&both));
    assert!(report.steps.len() == 2 && report.steps.iter().all(|s| s.error.is_none()));
    assert_eq!(
        (left(&lab, inner, &CACHE), left(&lab, inner, &OFFLINE)),
        (0, 0)
    );
}

/// O Spotify tem item próprio, a pasta do Claude guarda dados de outros programas, e uma pasta `Cache` qualquer não
/// prova que o programa é feito com o Chromium.
#[test]
fn folders_that_are_not_ours_to_guess() {
    let lab = Lab::new();
    for dir in [
        "local/Spotify",
        "local/Packages/SpotifyAB.SpotifyMusic_x/LocalCache/Spotify",
        "local/Packages/Claude_x/LocalCache/Local/other/EBWebView",
        "local/Packages/MicrosoftWindows.Client.CBS_x/LocalState/EBWebView",
        "local/Claude-Data/one",
    ] {
        lab.put(&format!("{dir}/Local State"), "{}");
        profile(&lab, dir);
    }
    for f in CACHE {
        lab.put(&format!("roaming/Outro/{f}"), "x");
    }
    let found = lab.group(Group::Browsers);
    let ids: Vec<_> = found.iter().map(|e| &e.item.id).collect();
    assert!(ids.is_empty(), "{ids:?}");
}

#[test]
fn open_app_must_be_closed_first() {
    let lab = Lab::new();
    lab.put("roaming/Notion/Local State", "{}");
    profile(&lab, "roaming/Notion");
    let lock = lab.at("roaming/Notion/lockfile");
    // Como o Chromium abre: para gravar, deixando os outros só lerem.
    let open = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .share_mode(1)
        .open(&lock)
        .unwrap();
    let shown = |lab: &Lab| {
        let mut all = lab.group(Group::Browsers);
        all.retain(|e| e.item.id.starts_with("app-cache:"));
        lab.simulate(&[all.remove(0).item])
    };
    let plan = shown(&lab);
    let seen = &plan.steps[0].item;
    assert!(seen.close_first == ["Notion"] && !seen.preselect);
    assert!(lab.clean(plan).steps[0].error.is_some());
    assert_eq!(left(&lab, "roaming/Notion", &CACHE), 5);
    drop(open);
    // O arquivo pode sobrar depois de uma queda de energia.
    let plan = shown(&lab);
    let seen = &plan.steps[0].item;
    assert!(seen.close_first.is_empty() && seen.preselect);
    assert!(lab.clean(plan).steps[0].error.is_none());
    assert_eq!(left(&lab, "roaming/Notion", &CACHE), 0);
}

#[test]
fn update_waiting_to_install_stays() {
    let lab = Lab::new();
    lab.put("local/notion-updater/installer.exe", "x");
    let waiting = lab.put("local/notion-updater/pending/new.exe", "x");
    let other = lab.put("local/my-updater/data.txt", "x");
    let plan = lab.plan("app-updaters", Group::Browsers);
    assert_eq!(names(&plan), ["installer.exe"]);
    lab.clean(plan);
    assert!(waiting.exists() && other.exists());
}

#[test]
fn agent_browser_in_use_this_week_stays() {
    let lab = Lab::new();
    for (name, days) in [("mcp-chrome-1", 20), ("mcp-chrome-2", 3), ("notas", 20)] {
        lab.put(
            &format!("local/ms-playwright-mcp/{name}/Default/Cookies"),
            "x",
        );
        age(&lab.at(&format!("local/ms-playwright-mcp/{name}")), days);
    }
    let plan = lab.plan("agent-browsers", Group::Ai);
    assert_eq!(names(&plan), ["mcp-chrome-1"]);
    assert_eq!(plan.steps[0].item.risk, Risk::Loss);
}

#[test]
fn pnpm_lists_go_and_programs_stay() {
    let lab = Lab::new();
    for f in [
        "metadata-full-v1.3/a.json",
        "v11/metadata/a.json",
        "v11/metadata-full/a.json",
        // Sozinha na pasta, sem outra lista ao lado.
        "v10/.faxina-00ab00ab00ab00ab/a.json",
        "v11/index/a.json",
        "dlx/tool/a.js",
    ] {
        lab.put(&format!("local/pnpm-cache/{f}"), "x");
    }
    let plan = lab.plan("pnpm-metadata", Group::Packages);
    assert_eq!(
        names(&plan),
        [
            ".faxina-00ab00ab00ab00ab",
            "metadata",
            "metadata-full",
            "metadata-full-v1.3"
        ]
    );
}

#[test]
fn several_versions_are_only_explained() {
    let mut lab = Lab::new();
    lab.var("NVM_HOME", "nvm");
    lab.put("nvm/v22.0.0/node.exe", "x");
    let guides = |lab: &Lab| {
        let mut all = lab.group(Group::Packages);
        all.retain(|e| matches!(e.item.action, Action::Guide(_)));
        all.into_iter().map(|e| e.item.id).collect::<Vec<_>>()
    };
    assert!(guides(&lab).is_empty());
    lab.put("nvm/v24.0.0/node.exe", "x");
    lab.put("home/.rustup/toolchains/1.98/bin/rustc.exe", "x");
    lab.put("home/.rustup/toolchains/1.99/bin/rustc.exe", "x");
    assert_eq!(guides(&lab), ["node-versions", "rust-versions"]);
}

/// Cada emulador e cada imagem com o próprio tamanho: é um deles que a pessoa vai tirar.
#[test]
fn android_lists_each_emulator_and_image() {
    let mut lab = Lab::new();
    lab.var("ANDROID_HOME", "sdk");
    lab.var("ANDROID_AVD_HOME", "avd");
    assert!(lab.group(Group::Mobile).is_empty());
    for f in [
        "avd/a.avd/data.img",
        "avd/a.ini",
        "avd/b.avd/data.img",
        "avd/b.avd/snapshots/x.bin",
        "sdk/system-images/android-35/google_apis/x86_64/system.img",
        "sdk/system-images/android-36/default/x86_64/data/x.bin",
        "sdk/system-images/android-36/default/x86_64/system.img",
        // As mais antigas não têm a pasta do meio.
        "sdk/system-images/android-9/x86/system.img",
        "sdk/ndk/28.2/source.properties",
        "sdk/ndk/28.2/toolchains/clang.exe",
    ] {
        lab.put(f, "x");
    }
    let all = lab.group(Group::Mobile);
    let what: Vec<Vec<PathBuf>> = all.into_iter().map(|e| e.what).collect();
    let at = |all: &[&str]| all.iter().map(|p| lab.at(p)).collect::<Vec<_>>();
    assert_eq!(
        what,
        [
            at(&["avd/a.avd", "avd/b.avd"]),
            at(&[
                "sdk/system-images/android-35/google_apis/x86_64",
                "sdk/system-images/android-36/default/x86_64",
                "sdk/system-images/android-9/x86",
                "sdk/ndk/28.2",
            ]),
        ]
    );
}
