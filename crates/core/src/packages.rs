//! Caches de gerenciadores de pacotes. O comando oficial tem preferência; a pasta sai direto quando ele não resolve.
use crate::apps;
use crate::catalog::guide;
use crate::entry::{Entry, Meter};
use crate::env::Env;
use crate::guard::is_leftover;
use crate::measure::{inside, subdirs};
use crate::model::*;
use crate::pieces::{self, cache, pieces};
use crate::projects::holds_clone;
use crate::tools::{self, args};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

const CARGO: (&str, &str) = ("cargo.exe", "cargo");
const RUSTC: (&str, &str) = ("rustc.exe", "rustc");

fn safe(id: &str, pt: &'static str, en: &'static str) -> Entry {
    let again = Text::new(
        "A próxima instalação baixa os pacotes de novo e precisa de internet.",
        "The next install downloads packages again and needs internet.",
    );
    Entry::new(id, Text::new(pt, en), Group::Packages, Risk::Safe, again)
}
fn rebuild(id: impl Into<String>, name: Text, pt: &'static str, en: &'static str) -> Entry {
    Entry::new(id, name, Group::Packages, Risk::Rebuild, Text::new(pt, en))
}

/// O que a ferramenta deixou no lugar de costume depois que a pessoa mudou o cache para outra pasta. O comando dela só
/// conhece o lugar novo.
fn left(id: &str, pt: &'static str, en: &'static str) -> Entry {
    let unused = Text::new(
        "O cache mudou de pasta, e este ficou para trás. A ferramenta não usa mais o que está aqui.",
        "The cache moved to another folder and this one was left behind. The tool no longer uses what is here.",
    );
    Entry::new(id, Text::new(pt, en), Group::Packages, Risk::Safe, unused)
}

fn left_behind(env: &Env) -> Vec<Entry> {
    let mut out = vec![];
    if let Some(npm) = env.left_behind("NPM_CONFIG_CACHE", &env.local.join("npm-cache")) {
        out.push(
            left("npm-old", "Cache antigo do npm", "Old npm cache").delete([npm.join("_cacache")]),
        );
        // Um servidor MCP aberto antes da mudança ainda roda daqui.
        out.push(
            rebuild(
                "npx-old",
                Text::new("Ferramentas antigas abertas com npx", "Old tools opened with npx"),
                "Ficaram na pasta antiga do npm. Feche antes os servidores MCP e outras ferramentas abertas com npx.",
                "Left in the old npm folder. First close MCP servers and other tools opened with npx.",
            )
            .delete(inside(&npm.join("_npx"))),
        );
    }
    if let Some(pip) = env.left_behind("PIP_CACHE_DIR", &env.local.join(r"pip\cache")) {
        out.push(left("pip-old", "Cache antigo do pip", "Old pip cache").delete([pip]));
    }
    out
}

pub(crate) fn all(env: &Env) -> Vec<Entry> {
    let mut out = node(env);
    out.extend(python(env));
    out.extend(left_behind(env));
    out.extend(others(env));
    let rustup = env.dir("RUSTUP_HOME", env.home.join(".rustup"));
    out.extend(versions(
        "rust-versions",
        Text::new("Versões do Rust instaladas pelo rustup", "Rust versions installed by rustup"),
        Text::new(
            "Projetos que pedem a versão removida a baixam de novo na próxima compilação.",
            "Projects that need the removed version download it again on the next build.",
        ),
        Text::new(
            "Veja as versões com rustup toolchain list e remova a que não usa com rustup toolchain uninstall e o nome dela.",
            "See the versions with rustup toolchain list and remove one you don't use with rustup toolchain uninstall and its name.",
        ),
        subdirs(&rustup.join("toolchains")),
        r"bin\rustc.exe",
    ));
    out
}

fn node(env: &Env) -> Vec<Entry> {
    let (home, local) = (&env.home, &env.local);
    let npm = env.dir("NPM_CONFIG_CACHE", local.join("npm-cache"));
    // O npm só esvazia `_cacache`, então a pasta em volta não precisa de prova.
    let mut npm_cache = safe("npm", "Cache do npm", "npm cache");
    npm_cache = match env.which("npm") {
        Some(exe) => npm_cache.command(
            exe,
            args(["cache", "clean", "--force"]),
            [npm.join("_cacache")],
        ),
        None => npm_cache.delete([npm.join("_cacache")]),
    };
    npm_cache.set = Some(("NPM_CONFIG_CACHE", npm.clone()));
    let usual_bun = home.join(r".bun\install\cache");
    let bun = env
        .dir("BUN_INSTALL", home.join(".bun"))
        .join(r"install\cache");
    let usual = home.join(r".cache\puppeteer");
    let puppeteer = env.dir("PUPPETEER_CACHE_DIR", usual.clone());
    let browsers = [
        "chrome",
        "chrome-headless-shell",
        "chromedriver",
        "chromium",
        "firefox",
    ];
    let browsers = browsers.map(|b| pieces(&puppeteer.join(b), &usual.join(b), pieces::puppeteer));
    let usual_cypress = local.join(r"Cypress\Cache");
    let usual_electron = local.join(r"electron\Cache");
    let builder = local.join(r"electron-builder\Cache");
    let low = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    let mut electron = pieces(
        &env.dir("ELECTRON_CONFIG_CACHE", usual_electron.clone()),
        &usual_electron,
        pieces::electron,
    );
    // As duas podem ser a mesma pasta: o que já está em uma não conta de novo.
    electron.retain(|p| !low(p).starts_with(low(&builder)));
    electron.push(builder);
    let mut out = vec![
        npm_cache,
        // `npm cache npx rm` só existe no npm 11 e apaga até o que está rodando. Aqui, a pasta de quem está rodando fica.
        rebuild(
            "npx",
            Text::new("Ferramentas abertas com npx", "Tools opened with npx"),
            "Serão baixadas de novo. Feche antes os servidores MCP e outras ferramentas abertas com npx.",
            "Downloaded again. First close MCP servers and other tools opened with npx.",
        )
        .delete(inside(&npm.join("_npx"))),
        cache(
            safe("yarn", "Cache do Yarn", "Yarn cache"),
            env,
            ("yarn", args(["cache", "clean"])),
            ("YARN_CACHE_FOLDER", local.join(r"Yarn\Cache")),
            pieces::yarn,
        ),
        // `bun pm cache rm` exige um package.json na pasta atual e faz só isto.
        safe("bun", "Cache do Bun", "Bun cache")
            .delete(pieces(&env.dir("BUN_INSTALL_CACHE_DIR", bun), &usual_bun, pieces::bun))
            .meter(Meter::Links),
        rebuild(
            "puppeteer",
            Text::new("Navegadores do Puppeteer", "Puppeteer browsers"),
            "Para usar de novo, rode npx puppeteer browsers install.",
            "To use it again, run npx puppeteer browsers install.",
        )
        .delete(browsers.concat()),
        rebuild(
            "cypress",
            Text::new("Versões do Cypress", "Cypress versions"),
            "Antes de testar de novo, rode npx cypress install no projeto.",
            "Before testing again, run npx cypress install in the project.",
        )
        .delete(pieces(
            &env.dir("CYPRESS_CACHE_FOLDER", usual_cypress.clone()),
            &usual_cypress,
            pieces::cypress,
        )),
        // O electron-builder guarda à parte o que usa para montar instaladores.
        safe("electron", "Pacotes baixados do Electron", "Downloaded Electron packages").delete(
            electron,
        ),
    ];
    out.extend(apps::playwright(env));
    // Só as listas de versões: `dlx` guarda programas inteiros.
    let pnpm = local.join("pnpm-cache");
    let lists = [vec![pnpm.clone()], subdirs(&pnpm)].concat();
    let mut lists: Vec<PathBuf> = lists.iter().flat_map(|d| subdirs(d)).collect();
    lists.retain(|p| {
        p.file_name()
            .map(|n| n.to_string_lossy())
            .is_some_and(|n| n.starts_with("metadata") || is_leftover(&n))
    });
    out.push(
        safe(
            "pnpm-metadata",
            "Listas de versões do pnpm",
            "pnpm version lists",
        )
        .delete(lists),
    );
    out.extend(versions(
        "node-versions",
        Text::new("Versões do Node instaladas pelo nvm", "Node versions installed by nvm"),
        Text::new(
            "Projetos que pedem a versão removida deixam de rodar até você instalar de novo.",
            "Projects that need the removed version stop working until you install it again.",
        ),
        Text::new(
            "Veja as versões com nvm list e remova a que não usa com nvm uninstall e o número dela.",
            "See the versions with nvm list and remove one you don't use with nvm uninstall and its number.",
        ),
        subdirs(&env.dir("NVM_HOME", env.roaming.join("nvm"))),
        "node.exe",
    ));
    out
}

/// Ferramenta com mais de uma versão instalada: quem sabe qual ainda serve é a pessoa.
fn versions(
    id: &str,
    name: Text,
    consequence: Text,
    how: Text,
    mut found: Vec<PathBuf>,
    proof: &str,
) -> Option<Entry> {
    found.retain(|p| p.join(proof).is_file());
    if found.len() < 2 {
        return None;
    }
    guide(id, name, Group::Packages, consequence, how, &found)
}

fn python(env: &Env) -> Vec<Entry> {
    let local = &env.local;
    let usual = local.join(r"pypoetry\Cache");
    let poetry = env.dir("POETRY_CACHE_DIR", usual.clone());
    let mut out = vec![
        cache(
            safe("pip", "Cache do pip", "pip cache"),
            env,
            ("pip", args(["cache", "purge"])),
            ("PIP_CACHE_DIR", local.join(r"pip\cache")),
            pieces::pip,
        ),
        safe(
            "poetry-artifacts",
            "Pacotes baixados pelo Poetry",
            "Packages downloaded by Poetry",
        )
        .delete(pieces(
            &poetry.join("artifacts"),
            &usual.join("artifacts"),
            pieces::poetry,
        )),
    ];
    for venv in subdirs(&env.dir("POETRY_VIRTUALENVS_PATH", poetry.join("virtualenvs"))) {
        let name = venv
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        // A pasta pode ser dividida com ambientes feitos à mão, que nenhum `poetry install` refaz.
        let ours = pieces::poetry_venv(&name) && venv.join("pyvenv.cfg").is_file();
        if !ours && !is_leftover(&name) {
            continue;
        }
        // O Poetry baixa em `src` a biblioteca que a pessoa pediu para editar.
        if ours
            && [r"src", r"Lib\site-packages"]
                .iter()
                .any(|d| holds_clone(&venv.join(d)))
        {
            continue;
        }
        let title = Text {
            pt: format!("Ambiente Python do Poetry: {name}").into(),
            en: format!("Poetry Python environment: {name}").into(),
        };
        out.push(
            rebuild(
                format!("poetry-venv:{name}"),
                title,
                "O ambiente Python do projeto deixa de existir até você rodar poetry install. O que você mudou nele à mão se perde.",
                "The project's Python environment is gone until you run poetry install. Anything you changed in it by hand is lost.",
            )
            .only(venv)
            .by_hand()
            .meter(Meter::Links),
        );
    }
    let all = cache(
        rebuild(
            "uv-all",
            Text::new("Cache inteiro do uv", "Entire uv cache"),
            "A próxima instalação baixa tudo de novo e precisa de internet.",
            "The next install downloads everything again and needs internet.",
        ),
        env,
        ("uv", args(["cache", "clean"])),
        ("UV_CACHE_DIR", local.join(r"uv\cache")),
        pieces::uv,
    )
    .meter(Meter::Links);
    if env.which("uv").is_none() {
        return out;
    }
    // Os ambientes temporários saem sempre; o resto só o uv sabe, e ele não tem simulação.
    let folder = env.dir("UV_CACHE_DIR", local.join(r"uv\cache"));
    let temporary = [folder.join("environments-v2")];
    let some = safe("uv", "Sobras do uv", "uv leftovers");
    let mut some = match &all.item.action {
        Action::Command { exe, .. } => some
            .command(exe.clone(), args(["cache", "prune"]), temporary)
            .note(
                "Conta só os ambientes temporários; o uv pode achar mais.",
                "Counts temporary environments only; uv may find more.",
            ),
        // `uv cache prune` apaga toda pasta que não reconhece: com algo alheio ali, ele não roda.
        _ => some.delete(temporary),
    }
    .meter(Meter::Links);
    some.set.clone_from(&all.set);
    some.watch = vec![folder];
    out.extend([some, all]);
    out
}

fn others(env: &Env) -> Vec<Entry> {
    let (home, local) = (&env.home, &env.local);
    let usual = home.join(".cargo");
    let cargo = env.dir("CARGO_HOME", usual.clone());
    let cargo = |a: &str, b: &str| {
        [a, b]
            .map(|d| pieces(&cargo.join(d), &usual.join(d), pieces::cargo))
            .concat()
    };
    let usual = home.join(r".gradle\caches");
    let gradle = env
        .dir("GRADLE_USER_HOME", home.join(".gradle"))
        .join("caches");
    vec![
        cache(
            safe("nuget-http", "Cache de download do NuGet", "NuGet download cache"),
            env,
            ("dotnet", args(["nuget", "locals", "http-cache", "--clear"])),
            ("NUGET_HTTP_CACHE_PATH", local.join(r"NuGet\v3-cache")),
            pieces::nuget_http,
        ),
        cache(
            Entry::new(
                "go",
                Text::new("Cache de compilação do Go", "Go build cache"),
                Group::Packages,
                Risk::Safe,
                Text::new("A próxima compilação demora mais.", "The next build takes longer."),
            ),
            env,
            ("go", args(["clean", "-cache"])),
            ("GOCACHE", local.join("go-build")),
            pieces::go,
        ),
        Entry::new(
            "cargo-src",
            Text::new("Pacotes do Rust já extraídos", "Unpacked Rust packages"),
            Group::Packages,
            Risk::Safe,
            Text::new("O cargo extrai de novo na próxima compilação.", "Cargo unpacks them again on the next build."),
        )
        .delete(cargo(r"registry\src", r"git\checkouts"))
        .close(&[CARGO, RUSTC, ("rust-analyzer.exe", "rust-analyzer")]),
        safe("cargo-crates", "Pacotes baixados do Rust", "Downloaded Rust packages")
            .delete(cargo(r"registry\cache", r"git\db"))
            .close(&[CARGO, RUSTC]),
        safe("gradle", "Cache do Gradle", "Gradle cache").delete(pieces(&gradle, &usual, pieces::gradle)),
        Entry::new(
            "maven",
            Text::new("Repositório local do Maven", "Maven local repository"),
            Group::Packages,
            Risk::Loss,
            Text::new(
                "Pacotes públicos baixam de novo; os que você instalou à mão (mvn install) se perdem.",
                "Public packages download again; ones you installed by hand (mvn install) are lost.",
            ),
        )
        .delete([home.join(r".m2\repository")]),
        cache(
            rebuild(
                "nuget-global",
                Text::new("Pacotes do NuGet", "NuGet packages"),
                "Todos os projetos .NET baixam os pacotes de novo.",
                "Every .NET project downloads its packages again.",
            ),
            env,
            ("dotnet", args(["nuget", "locals", "global-packages", "--clear"])),
            ("NUGET_PACKAGES", home.join(r".nuget\packages")),
            pieces::nuget_packages,
        ),
    ]
}

/// Cada pnpm instalado usa o próprio armazém; olhar só o primeiro do PATH deixaria o maior para trás.
/// Nenhum pedaço do caminho é atalho, nem nada direto dentro dele.
pub(crate) fn is_itself(path: &Path) -> bool {
    let plain = format!(r"\\?\{}", path.display());
    let link = |dir: &Path| {
        fs::read_dir(dir).map_or(true, |mut all| {
            all.any(|e| {
                e.and_then(|e| e.file_type())
                    .map_or(true, |t| t.is_symlink())
            })
        })
    };
    path.canonicalize()
        .is_ok_and(|real| real.as_os_str().eq_ignore_ascii_case(plain))
        && !link(path)
}

pub(crate) fn pnpm(env: &Env, cancel: &AtomicBool) -> Vec<Entry> {
    let mut out: Vec<Entry> = vec![];
    // Projeto em outro disco tem o armazém na raiz dele: hard link não atravessa discos.
    let drives = ('A'..='Z').map(|c| format!(r"{c}:\.pnpm-store"));
    let drives: Vec<String> = drives.filter(|d| Path::new(d).is_dir()).collect();
    let installs = env.which_all("pnpm");
    let stores = installs.iter().flat_map(|exe| {
        let other = |d: &String| ["--store-dir".into(), d.clone()].to_vec();
        let options = [vec![]].into_iter().chain(drives.iter().map(other));
        options.map(move |o| (exe.clone(), o))
    });
    for (exe, option) in stores {
        let with = |verb| [args(["store", verb]), option.clone()].concat();
        let Ok(said) = tools::run(env, &exe, &with("path"), None, tools::QUERY, cancel) else {
            continue;
        };
        let store = PathBuf::from(String::from_utf8_lossy(&said).trim());
        let files = store.join("files");
        if !store.is_absolute() || !files.is_dir() || out.iter().any(|e| e.what.contains(&files)) {
            continue;
        }
        // Qualquer conta pode criar pastas na raiz de um disco: ali o armazém não pode ser atalho para outro lugar.
        if drives.iter().any(|d| store.starts_with(d)) && !is_itself(&files) {
            continue;
        }
        let version = store.file_name().unwrap_or_default().to_string_lossy();
        let title = Text {
            pt: format!("Pacotes sem uso do pnpm ({version})").into(),
            en: format!("Unused pnpm packages ({version})").into(),
        };
        // O comando também limpa as listas de versões e as ferramentas antigas do `pnpm dlx`. O lugar vai escrito nele
        // porque a pessoa pode ter mudado na configuração do pnpm, e a trava conferiria outro.
        let cache = match env.dir("XDG_CACHE_HOME", PathBuf::new()) {
            xdg if xdg.is_absolute() => xdg.join("pnpm"),
            _ => env.local.join("pnpm-cache"),
        };
        let mut prune = with("prune");
        prune.push(format!("--config.cache-dir={}", cache.display()));
        let mut e = Entry::new(
            format!("pnpm:{}", store.display()),
            title,
            Group::Packages,
            Risk::Safe,
            Text::new(
                "Remove só pacotes que nenhum projeto usa.",
                "Removes only packages no project uses.",
            ),
        )
        .command(exe, prune, [files])
        .meter(Meter::Unlinked);
        e.reach = vec![store, cache.join("dlx"), cache];
        // Um atalho fica: o que vale é o lugar para onde ele leva.
        e.reach.retain(|p| p.symlink_metadata().is_ok());
        out.push(e);
    }
    out
}
