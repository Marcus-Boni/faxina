//! Editores da família do VS Code, navegadores da família do Chromium e os do Playwright.
use crate::entry::Entry;
use crate::env::Env;
use crate::guard::is_leftover;
use crate::measure::{DAY, exists, gone, idle, subdirs};
use crate::model::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

fn name_of(p: &Path) -> String {
    p.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
fn named(app: &str, pt: &str, en: &str) -> Text {
    Text {
        pt: format!("{app}: {pt}").into(),
        en: format!("{app}: {en}").into(),
    }
}

/// O que todo programa feito com o Chromium baixa e refaz sozinho.
const CACHES: [&str; 5] = [
    "Cache",
    "Code Cache",
    "GPUCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
];
const SHADERS: [&str; 3] = ["ShaderCache", "GrShaderCache", "GraphiteDawnCache"];

/// `WebStorage\<número>` também guarda dados de sites: só o `CacheStorage` de cada um é cache.
fn web_storage(profile: &Path) -> impl Iterator<Item = PathBuf> {
    let sites = subdirs(&profile.join("WebStorage")).into_iter();
    sites.map(|s| s.join("CacheStorage"))
}

/// Qualquer pasta de `%APPDATA%` com o desenho do VS Code: Code, Insiders, Cursor, Windsurf, Antigravity...
pub(crate) fn editors(env: &Env) -> Vec<Entry> {
    let mut out = vec![];
    for dir in subdirs(&env.roaming) {
        let spaces = dir.join(r"User\workspaceStorage");
        if !spaces.is_dir() {
            continue;
        }
        let app = name_of(&dir);
        let label = if app == "Code" { "VS Code" } else { &app };
        let exe = format!("{app}.exe");
        let spaces = subdirs(&spaces);
        let caches = [
            "Cache",
            "CachedData",
            "Code Cache",
            "GPUCache",
            "DawnGraphiteCache",
            "DawnWebGPUCache",
            "Crashpad",
        ];
        out.push(
            Entry::new(
                format!("editor-cache:{app}"),
                named(label, "cache", "cache"),
                Group::Editors,
                Risk::Safe,
                Text::new(
                    "O editor abre um pouco mais devagar na primeira vez.",
                    "The editor starts a little slower once.",
                ),
            )
            .delete(
                caches
                    .map(|c| dir.join(c))
                    .into_iter()
                    .chain(web_storage(&dir)),
            )
            .close(&[(&exe, label)]),
        );
        out.push(
            Entry::new(
                format!("editor-vsix:{app}"),
                named(label, "instaladores de extensões", "extension installers"),
                Group::Editors,
                Risk::Safe,
                Text::new(
                    "As extensões continuam instaladas; só o arquivo baixado some.",
                    "Extensions stay installed; only the downloaded file goes.",
                ),
            )
            .delete([dir.join("CachedExtensionVSIXs")]),
        );
        out.push(
            Entry::new(
                format!("editor-biome:{app}"),
                named(label, "cópias repetidas do Biome", "repeated Biome copies"),
                Group::Editors,
                Risk::Rebuild,
                Text::new(
                    "Cópias repetidas de um formatador de código. O editor baixa ou copia de novo se precisar.",
                    "Repeated copies of a code formatter. The editor restores one if needed.",
                ),
            )
            .delete(spaces.iter().map(|s| s.join("biomejs.biome")))
            .by_hand()
            .close(&[(&exe, label)]),
        );
        out.push(
            Entry::new(
                format!("editor-orphans:{app}"),
                named(label, "dados de projetos que não existem mais", "data of projects that no longer exist"),
                Group::Editors,
                Risk::Loss,
                Text::new(
                    "Apaga o histórico de conversas com a IA desses projetos. Não dá para desfazer.",
                    "Deletes AI chat history for these projects. Cannot be undone.",
                ),
            )
            .delete(spaces.into_iter().filter(|s| orphan(s, &env.home) || is_leftover(&name_of(s))))
            .close(&[(&exe, label)]),
        );
    }
    out
}

/// O projeto sumiu mesmo? Pasta remota, disco desconectado ou arquivo que não se entende contam como vivos.
fn orphan(space: &Path, home: &Path) -> bool {
    let project = || {
        let text = std::fs::read(space.join("workspace.json")).ok()?;
        let json: serde_json::Value = serde_json::from_slice(&text).ok()?;
        let uri = json["folder"].as_str().or(json["workspace"].as_str())?;
        Some(PathBuf::from(unescape(uri.strip_prefix("file:///")?)?))
    };
    project().is_some_and(|p| gone(&p, home))
}

/// Desfaz o `%3A` das URIs.
fn unescape(s: &str) -> Option<String> {
    let (mut out, mut rest) = (vec![], s.as_bytes());
    while let [first, tail @ ..] = rest {
        rest = tail;
        if *first == b'%' {
            let hex = std::str::from_utf8(tail.get(..2)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            rest = &tail[2..];
        } else {
            out.push(*first);
        }
    }
    String::from_utf8(out).ok()
}

pub(crate) fn browsers(env: &Env) -> Vec<Entry> {
    let known = [
        ("chrome", "Google Chrome", r"Google\Chrome", "chrome.exe"),
        ("edge", "Microsoft Edge", r"Microsoft\Edge", "msedge.exe"),
        (
            "brave",
            "Brave",
            r"BraveSoftware\Brave-Browser",
            "brave.exe",
        ),
    ];
    let mut out = vec![];
    for (id, app, folder, exe) in known {
        let data = env.local.join(folder).join("User Data");
        let mut profiles = subdirs(&data);
        profiles.retain(|p| exists(&p.join("Preferences")));
        let shared = SHADERS.map(|c| data.join(c));
        out.push(
            Entry::new(
                format!("browser-cache:{id}"),
                named(app, "cache", "cache"),
                Group::Browsers,
                Risk::Safe,
                Text::new(
                    "Sites abrem mais devagar na primeira visita. Senhas e logins ficam.",
                    "Sites load slower once. Passwords and logins stay.",
                ),
            )
            .delete(
                profiles
                    .iter()
                    .flat_map(|p| CACHES.map(|c| p.join(c)))
                    .chain(shared),
            )
            .close(&[(exe, app)]),
        );
        out.push(
            Entry::new(
                format!("browser-sw:{id}"),
                named(app, "sites guardados para uso sem internet", "sites stored for offline use"),
                Group::Browsers,
                Risk::Rebuild,
                Text::new(
                    "Páginas salvas para uso sem internet somem até você visitar o site de novo. Senhas e logins ficam.",
                    "Offline pages are gone until you visit the site again. Passwords and logins stay.",
                ),
            )
            .delete(profiles.iter().flat_map(|p| offline(p)))
            .by_hand()
            .close(&[(exe, app)]),
        );
    }
    out
}

/// Páginas e arquivos que os sites guardaram para abrir sem internet.
fn offline(profile: &Path) -> impl Iterator<Item = PathBuf> {
    [profile.join(r"Service Worker\CacheStorage")]
        .into_iter()
        .chain(web_storage(profile))
}

/// A pasta de dados de um programa feito com o Chromium: a do Electron é o próprio perfil, e a do WebView2 guarda os
/// perfis dentro.
fn is_web_data(dir: &Path) -> bool {
    let own = exists(&dir.join("Preferences")) || exists(&dir.join(r"Default\Preferences"));
    own && exists(&dir.join("Local State")) && !dir.join(r"User\workspaceStorage").is_dir()
}

/// Procura pastas de dados até `depth` níveis abaixo, sem entrar nas que achar.
fn web_data(dir: &Path, depth: u32, found: &mut Vec<PathBuf>) {
    for sub in subdirs(dir) {
        if is_web_data(&sub) {
            found.push(sub);
        } else if depth > 1 {
            web_data(&sub, depth - 1, found);
        }
    }
}

/// Aplicativos feitos com Electron ou WebView2, achados pelo desenho da pasta: Notion, Discord, Teams...
pub(crate) fn web_apps(env: &Env) -> Vec<Entry> {
    // O Spotify só sai no item dele. A pasta do Claude guarda também dados dos programas que ele abre.
    let skip = |name: &str| {
        let parts = ["Spotify", "MicrosoftWindows.", "SpotifyAB.", "Claude_"];
        name == parts[0] || parts[1..].iter().any(|p| name.starts_with(p))
    };
    // (pasta que identifica o aplicativo, nome dele, pastas de dados)
    let mut all: Vec<(PathBuf, String, Vec<PathBuf>)> = vec![];
    for app in subdirs(&env.roaming)
        .into_iter()
        .chain(subdirs(&env.local))
        .chain(subdirs(&env.local.join("Microsoft")))
    {
        let name = name_of(&app);
        let data = [app.clone(), app.join("EBWebView")];
        if let Some(data) = data.into_iter().find(|d| !skip(&name) && is_web_data(d)) {
            let name = name.strip_suffix(".exe").unwrap_or(&name);
            all.push((app, known_as(name), vec![data]));
        }
    }
    for package in subdirs(&env.local.join("Packages")) {
        let name = name_of(&package);
        if skip(&name) {
            continue;
        }
        let mut found = vec![];
        for place in ["LocalCache", "LocalState"] {
            web_data(&package.join(place), 3, &mut found);
        }
        if !found.is_empty() {
            // `5319275A.WhatsAppDesktop_cv1g1gvanyjgm` não diz nada para ninguém.
            let name = name.split_once('_').map_or(&*name, |(name, _)| name);
            let name = known_as(name.rsplit('.').next().unwrap_or(name));
            all.push((package, name, found));
        }
    }
    all.into_iter()
        .flat_map(|(app, name, data)| web_app(env, &app, &name, &data))
        .collect()
}

fn web_app(env: &Env, app: &Path, label: &str, data: &[PathBuf]) -> [Entry; 2] {
    let id = app.strip_prefix(&env.home).unwrap_or(app).display();
    let profiles: Vec<PathBuf> = data
        .iter()
        .flat_map(|d| {
            let named = subdirs(d).into_iter().chain(subdirs(&d.join("Partitions")));
            // Um perfil interno às vezes não tem `Preferences`, e `Code Cache` pode ter acabado de sair.
            let marks = ["Preferences", "Code Cache", "Service Worker", "WebStorage"];
            let named = named.filter(move |p| marks.iter().any(|m| exists(&p.join(m))));
            [d.clone()].into_iter().chain(named)
        })
        .collect();
    // De um aplicativo desconhecido só sai o que o Chromium com certeza criou: a pasta `Cache` pode ter algo dele.
    let caches = CACHES.map(|c| if c == "Cache" { r"Cache\Cache_Data" } else { c });
    let shaders = data.iter().flat_map(|d| SHADERS.map(|c| d.join(c)));
    let mut safe = Entry::new(
        format!("app-cache:{id}"),
        named(label, "cache", "cache"),
        Group::Browsers,
        Risk::Safe,
        Text::new(
            "O aplicativo abre um pouco mais devagar na primeira vez. Seu login e seus dados ficam.",
            "The app starts a little slower once. Your login and data stay.",
        ),
    )
    .delete(profiles.iter().flat_map(|p| caches.map(|c| p.join(c))).chain(shaders));
    let mut sites = Entry::new(
        format!("app-offline:{id}"),
        named(
            label,
            "conteúdo guardado para uso sem internet",
            "content stored for offline use",
        ),
        Group::Browsers,
        Risk::Rebuild,
        Text::new(
            "O aplicativo baixa de novo quando você abrir cada página com internet.",
            "The app downloads it again when you open each page online.",
        ),
    )
    .delete(profiles.iter().flat_map(|p| offline(p)))
    .by_hand();
    for e in [&mut safe, &mut sites] {
        e.locks = data
            .iter()
            .map(|d| (d.join("lockfile"), label.to_owned()))
            .collect();
    }
    [safe, sites]
}

fn known_as(name: &str) -> String {
    match name {
        "MSTeams" => "Microsoft Teams",
        "Olk" => "Outlook",
        "MicrosoftOfficeHub" => "Microsoft 365",
        "WhatsAppDesktop" => "WhatsApp",
        "discord" => "Discord",
        "obsidian" => "Obsidian",
        other => other,
    }
    .into()
}

/// O atualizador do Electron guarda o último instalador para baixar só a diferença na próxima vez. A pasta `pending`
/// fica: pode ser uma atualização esperando o programa fechar.
pub(crate) fn updaters(env: &Env) -> Entry {
    let mut found = subdirs(&env.local);
    found.retain(|p| name_of(p).ends_with("-updater") && p.join("installer.exe").is_file());
    let left = found
        .iter()
        .flat_map(|p| ["installer.exe", "current.blockmap"].map(|f| p.join(f)));
    Entry::new(
        "app-updaters",
        Text::new(
            "Instaladores de atualizações de aplicativos",
            "App update installers",
        ),
        Group::Browsers,
        Risk::Safe,
        Text::new(
            "Os aplicativos continuam instalados. A próxima atualização baixa o arquivo inteiro.",
            "Apps stay installed. The next update downloads the whole file.",
        ),
    )
    .delete(left)
}

/// Um perfil de navegador para cada pasta em que um agente usou o Playwright.
pub(crate) fn agent_browsers(env: &Env, cancel: &AtomicBool) -> Entry {
    let mut found = subdirs(&env.local.join("ms-playwright-mcp"));
    found.retain(|p| name_of(p).starts_with("mcp-") || is_leftover(&name_of(p)));
    Entry::new(
        "agent-browsers",
        Text::new(
            "Navegadores usados por agentes",
            "Browsers used by agents",
        ),
        Group::Ai,
        Risk::Loss,
        Text::new(
            "Logins feitos dentro deles se perdem. O agente cria outro quando precisar. Só os parados há mais de 14 dias.",
            "Logins made inside them are lost. The agent creates another when needed. Only those idle for over 14 days.",
        ),
    )
    .idle(idle(found, 14 * DAY, false, cancel), 14 * DAY)
}

/// Navegadores do Playwright que nenhum projeto instalado pede mais.
pub(crate) fn playwright(env: &Env) -> Option<Entry> {
    let root = env.dir("PLAYWRIGHT_BROWSERS_PATH", env.local.join("ms-playwright"));
    let mut wanted = vec![];
    // Cada link guarda o caminho de um playwright-core que usa estes navegadores. Sem eles, não há como saber.
    for link in std::fs::read_dir(root.join(".links")).ok()? {
        let package = PathBuf::from(std::fs::read_to_string(link.ok()?.path()).ok()?.trim());
        let list = package.join("browsers.json");
        if gone(&list, &env.home) {
            continue; // o projeto foi apagado
        }
        // Não entendeu o que um projeto vivo usa: não oferece nada.
        let json: serde_json::Value = serde_json::from_slice(&std::fs::read(list).ok()?).ok()?;
        for b in json["browsers"].as_array()? {
            let name = b["name"].as_str()?.replace('-', "_");
            wanted.push(format!("{name}-{}", b["revision"].as_str()?));
            let others = b["revisionOverrides"]
                .as_object()
                .into_iter()
                .flat_map(|o| o.values());
            wanted.extend(
                others
                    .filter_map(|r| r.as_str())
                    .map(|r| format!("{name}-{r}")),
            );
        }
    }
    let engine = |n: &str| {
        ["chromium", "firefox", "webkit", "ffmpeg", "winldd"]
            .iter()
            .any(|e| n.starts_with(e))
    };
    let mut stale = subdirs(&root);
    stale.retain(|p| {
        let n = name_of(p);
        is_leftover(&n)
            || engine(&n) && exists(&p.join("INSTALLATION_COMPLETE")) && !wanted.contains(&n)
    });
    let e = Entry::new(
        "playwright-old",
        Text::new(
            "Navegadores antigos do Playwright",
            "Old Playwright browsers",
        ),
        Group::Packages,
        Risk::Rebuild,
        Text::new(
            "Nenhum projeto instalado usa estas versões. Voltam com npx playwright install.",
            "No installed project uses these versions. They return with npx playwright install.",
        ),
    );
    Some(e.delete(stale))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn uris() {
        assert_eq!(
            unescape("c%3A/Users/a%20b").as_deref(),
            Some("c:/Users/a b")
        );
        assert_eq!(unescape("50%"), None);
    }
}
