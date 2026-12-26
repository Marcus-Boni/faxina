//! Editores da família do VS Code, navegadores da família do Chromium e os do Playwright.
use crate::entry::Entry;
use crate::env::Env;
use crate::guard::is_leftover;
use crate::measure::{exists, gone, subdirs};
use crate::model::*;
use std::path::{Path, PathBuf};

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
            .delete(caches.map(|c| dir.join(c)))
            .close(&[&exe]),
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
            .close(&[&exe]),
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
            .close(&[&exe]),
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
        let shared = ["ShaderCache", "GrShaderCache", "GraphiteDawnCache"].map(|c| data.join(c));
        let own = [
            "Cache",
            "Code Cache",
            "GPUCache",
            "DawnGraphiteCache",
            "DawnWebGPUCache",
        ];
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
                    .flat_map(|p| own.map(|c| p.join(c)))
                    .chain(shared),
            )
            .close(&[exe]),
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
            .delete(profiles.iter().map(|p| p.join(r"Service Worker\CacheStorage")))
            .by_hand()
            .close(&[exe]),
        );
    }
    out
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
