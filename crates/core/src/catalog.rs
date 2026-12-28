//! O catálogo: cada coisa que pode ser limpa, onde fica e o que a pessoa perde.
use crate::engine::volumes;
use crate::entry::{Entry, Meter};
use crate::env::Env;
use crate::guard::Guard;
use crate::measure::{self, DAY, exists, idle, inside, subdirs};
use crate::model::*;
use crate::{ai, apps, docker, packages, projects, roots};
use faxina_disk::tree::Measure;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::AtomicBool;

/// Tudo de um grupo que se acha só olhando pastas conhecidas; nada aqui roda programa.
pub(crate) fn group(env: &Env, g: Group, cancel: &AtomicBool) -> Vec<Entry> {
    let mut all = match g {
        Group::System => system(env, cancel),
        Group::Packages => packages::all(env),
        Group::Projects | Group::Unused => vec![],
        Group::Editors => apps::editors(env),
        Group::Browsers => {
            let mut all = apps::browsers(env);
            all.extend(apps::web_apps(env));
            all.push(apps::updaters(env));
            all
        }
        Group::Containers => docker::disk(env).into_iter().collect(),
        Group::Ai => {
            let mut all = ai::all(env, cancel);
            all.push(apps::agent_browsers(env, cancel));
            all
        }
        Group::Mobile => mobile(env),
    };
    all.retain(|e| !e.what.is_empty() || matches!(e.meter, Meter::Fixed(_)));
    all
}

/// O que já foi procurado nesta rodada: simular dez itens do mesmo grupo não o procura dez vezes.
#[derive(Default)]
pub(crate) struct Memo {
    groups: [OnceLock<Vec<Entry>>; 9],
    temp: OnceLock<Vec<Entry>>,
    pnpm: OnceLock<Vec<Entry>>,
}

/// Acha de novo, no disco e agora, o item que alguém diz querer limpar. O plano nunca é a fonte.
pub(crate) fn lookup(
    env: &Env,
    cfg: &Config,
    item: &Item,
    memo: &Memo,
    cancel: &AtomicBool,
) -> Option<Entry> {
    let pick = |all: &Vec<Entry>| all.iter().find(|e| e.item.id == item.id).cloned();
    let mut e = match item.id.split(':').next()? {
        "user-temp" | "temp-projects" => pick(memo.temp.get_or_init(|| temp(env, cancel))),
        "docker-prune" => docker::prune(env, cancel),
        "pnpm" => pick(memo.pnpm.get_or_init(|| packages::pnpm(env, cancel))),
        _ if item.group == Group::Projects => projects::lookup(env, cfg, &item.id, cancel),
        _ => pick(memo.groups[item.group as usize].get_or_init(|| group(env, item.group, cancel))),
    }?;
    if !Guard::new(env, cfg).admit(&mut e) {
        return None;
    }
    e.settle(env);
    Some(e)
}

fn system(env: &Env, cancel: &AtomicBool) -> Vec<Entry> {
    // As pastas têm permissões próprias do driver: sai só o conteúdo.
    let shaders = [
        r"NVIDIA\DXCache",
        r"NVIDIA\GLCache",
        r"AMD\DxCache",
        r"AMD\DxcCache",
        "D3DSCache",
    ];
    let mut out = vec![
        Entry::new(
            "gpu-shaders",
            Text::new("Cache da placa de vídeo", "Graphics card cache"),
            Group::System,
            Risk::Safe,
            Text::new(
                "Se refaz sozinho. Jogos e programas podem abrir um pouco mais devagar na primeira vez.",
                "Rebuilds itself. Games and apps may open a little slower once.",
            ),
        )
        .delete(
            shaders
                .iter()
                .map(|d| env.local.join(d))
                // A NVIDIA também usa `AppData\LocalLow`, onde costuma estar a maior parte.
                .chain(
                    [r"NVIDIA\DXCache", r"NVIDIA\PerDriverVersion\DXCache"]
                        .map(|d| env.local.with_file_name("LocalLow").join(d)),
                )
                .flat_map(|d| inside(&d)),
        ),
        Entry::new(
            "crash-dumps",
            Text::new("Registros de programas que travaram", "Crash dumps"),
            Group::System,
            Risk::Safe,
            Text::new(
                "Só os de mais de 14 dias, que servem para investigar um travamento antigo.",
                "Only those over 14 days old, useful to investigate an old crash.",
            ),
        )
        .idle(idle(inside(&env.local.join("CrashDumps")), 14 * DAY, false, cancel), 14 * DAY),
    ];
    let store = subdirs(&env.local.join("Packages"))
        .into_iter()
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("SpotifyAB."))
        });
    out.push(
        Entry::new(
            "spotify",
            Text::new("Músicas guardadas pelo Spotify", "Songs stored by Spotify"),
            Group::System,
            Risk::Loss,
            Text::new(
                "Músicas baixadas para ouvir sem internet podem ser perdidas.",
                "Songs downloaded for offline use may be lost.",
            ),
        )
        .delete(
            store
                .map(|p| p.join(r"LocalCache\Spotify\Data"))
                .chain([env.local.join(r"Spotify\Data")]),
        )
        .close(&[("Spotify.exe", "Spotify")]),
    );
    let drive = env.vars.get("SYSTEMDRIVE").map_or("C:", |s| s.as_str());
    for v in volumes() {
        let trash = trash(v.letter).0;
        if trash < measure::MIN {
            continue;
        }
        let name = if drive.starts_with(v.letter) {
            Text::new("Lixeira", "Recycle Bin")
        } else {
            Text {
                pt: format!("Lixeira do disco {}:", v.letter).into(),
                en: format!("Recycle Bin of drive {}:", v.letter).into(),
            }
        };
        let mut e = Entry::new(
            format!("recycle-bin:{}", v.letter),
            name,
            Group::System,
            Risk::Loss,
            Text::new(
                "Os arquivos da Lixeira não poderão ser recuperados.",
                "Files in the Recycle Bin can't be recovered.",
            ),
        )
        .meter(Meter::Fixed(Size::Exact(trash)));
        e.item.action = Action::RecycleBin { drive: v.letter };
        e.item.logical = trash;
        out.push(e);
    }
    out.extend(guide(
        "hibernation",
        Text::new("Hibernação do Windows", "Windows hibernation"),
        Group::System,
        Text::new(
            "O computador deixa de hibernar. A inicialização rápida continua.",
            "The PC can no longer hibernate. Fast startup keeps working.",
        ),
        Text::new(
            "Para reduzir o arquivo quase à metade, abra o Terminal como administrador e rode: powercfg /h /type reduced. Se já estiver reduzido, nada muda.",
            "To shrink the file to about half, open Terminal as administrator and run: powercfg /h /type reduced. If it is already reduced, nothing changes.",
        ),
        &[PathBuf::from(format!(r"{drive}\hiberfil.sys"))],
    )
    .map(|e| {
        let half = Size::UpTo(e.item.logical / 2);
        e.meter(Meter::Fixed(half))
    }));
    out
}

/// Só ensina o caminho. Arquivo do sistema não se deixa abrir: vale o tamanho da listagem.
pub(crate) fn guide(
    id: &str,
    name: Text,
    group: Group,
    consequence: Text,
    how: Text,
    at: &[PathBuf],
) -> Option<Entry> {
    let mut e = Entry::new(id, name, group, Risk::Loss, consequence);
    e.item.action = Action::Guide(how);
    if at.iter().any(|p| p.is_dir()) {
        e.what = at.iter().filter(|p| exists(p)).cloned().collect();
        return Some(e);
    }
    e.item.logical = at
        .iter()
        .filter_map(|p| p.symlink_metadata().ok())
        .map(|m| m.len())
        .sum();
    e.meter = Meter::Fixed(Size::UpTo(e.item.logical));
    (e.item.logical >= measure::MIN).then_some(e)
}

/// Bytes e itens na Lixeira de um disco.
pub(crate) fn trash(drive: char) -> (u64, i64) {
    use windows_sys::Win32::UI::Shell::{SHQUERYRBINFO, SHQueryRecycleBinW};
    let mut i = SHQUERYRBINFO {
        cbSize: size_of::<SHQUERYRBINFO>() as u32,
        ..Default::default()
    };
    let root = root(drive);
    // SAFETY: o texto termina em zero; a estrutura declara o próprio tamanho.
    let ok = unsafe { SHQueryRecycleBinW(root.as_ptr(), &mut i) } >= 0;
    if ok {
        (i.i64Size.max(0) as u64, i.i64NumItems)
    } else {
        (0, 0)
    }
}

pub(crate) fn root(drive: char) -> Vec<u16> {
    measure::wide(Path::new(&format!(r"{drive}:\")))
}

/// Filhos diretos da pasta temporária em que ninguém mexe há um dia. O que parece projeto vai em outro item,
/// que nunca vem marcado: ali pode haver trabalho que não existe em mais lugar nenhum.
pub(crate) fn temp(env: &Env, cancel: &AtomicBool) -> Vec<Entry> {
    if !real_temp(env) {
        return vec![];
    }
    let mut all = measure::children(&env.temp);
    // Rascunhos de sessões abertas do Claude, e os nossos.
    all.retain(|p| {
        let name = name_of(p).to_lowercase();
        name != "claude" && !name.starts_with("faxina")
    });
    // Alguns programas dividem arquivos daqui com o cache deles: `true` pergunta o que volta de verdade.
    let (work, junk): (Vec<_>, Vec<_>) = idle(all, DAY, true, cancel)
        .into_iter()
        .partition(|(p, _)| holds_work(p));
    // Uma pasta C:\Temp feita à mão também costuma guardar coisas da pessoa: ali ela escolhe.
    let own = |p: &Path| p.canonicalize().ok();
    let windows_made = own(&env.temp)
        .zip(own(&env.local))
        .is_some_and(|(temp, local)| temp.starts_with(local));
    let risk = if windows_made { Risk::Safe } else { Risk::Loss };
    let make = |id: &str, name, risk, consequence, found: Vec<(PathBuf, Measure)>| {
        let e = Entry::new(id, name, Group::System, risk, consequence);
        e.idle(found, DAY).meter(Meter::Links)
    };
    let mut out = vec![
        make(
            "user-temp",
            Text::new("Arquivos temporários", "Temporary files"),
            risk,
            Text::new(
                "Só o que está parado há mais de um dia. Se você guardou algo seu na pasta temporária, tire antes.",
                "Only what sat unused for over a day. If you keep something of yours in the temporary folder, move it first.",
            ),
            junk,
        ),
        make(
            "temp-projects",
            Text::new(
                "Projetos esquecidos na pasta temporária",
                "Projects left in the temporary folder",
            ),
            Risk::Loss,
            Text::new(
                "O que você mudou neles e não enviou para outro lugar se perde.",
                "Anything you changed in them and didn't send elsewhere is lost.",
            ),
            work,
        ),
    ];
    out.retain(|e| !e.what.is_empty());
    out
}

/// TEMP apontando para uma pasta comum (C:\, o perfil, Templates...) faria tudo ali parecer lixo.
fn real_temp(env: &Env) -> bool {
    let (Ok(temp), Ok(home)) = (env.temp.canonicalize(), env.home.canonicalize()) else {
        return false;
    };
    ["temp", "tmp"].contains(&&*name_of(&temp).to_lowercase())
        && !home.starts_with(&temp)
        && temp.parent() != Some(&home)
}

/// Repositório ou projeto até três níveis abaixo. Pasta grande demais para olhar conta como trabalho.
fn holds_work(dir: &Path) -> bool {
    let marks = [".git", "package.json", "Cargo.toml", "pyproject.toml"];
    let open = |p: &Path| name_of(p) != "node_modules";
    roots::holds(dir, 3, &marks, &open).unwrap_or(true)
}

fn name_of(p: &Path) -> String {
    let name = p.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// Cada pacote do SDK do Android: a primeira pasta que tem arquivos. `system-images` guarda os dela três níveis abaixo.
fn packages(dir: &Path) -> Vec<PathBuf> {
    let (all, folders) = (measure::children(dir), subdirs(dir));
    if all.is_empty() || all.len() > folders.len() {
        return vec![dir.to_owned()];
    }
    folders.iter().flat_map(|d| packages(d)).collect()
}

fn mobile(env: &Env) -> Vec<Entry> {
    let avd = env
        .dir("ANDROID_USER_HOME", env.home.join(".android"))
        .join("avd");
    let sdk = env.dir("ANDROID_HOME", env.local.join(r"Android\Sdk"));
    let avd = guide(
        "android-avd",
        Text::new("Emuladores do Android", "Android emulators"),
        Group::Mobile,
        Text::new(
            "Os aplicativos e dados dentro do emulador se perdem.",
            "Apps and data inside the emulator are lost.",
        ),
        Text::new(
            "No Android Studio, abra Device Manager e apague os emuladores que não usa.",
            "In Android Studio, open Device Manager and delete the emulators you don't use.",
        ),
        // Um por emulador. Ficam de fora os .ini ao lado deles, que só dizem onde cada um está.
        &subdirs(&env.dir("ANDROID_AVD_HOME", avd)),
    );
    let sdk = guide(
        "android-sdk",
        Text::new(
            "Imagens e compiladores do Android",
            "Android images and compilers",
        ),
        Group::Mobile,
        Text::new(
            "Será preciso baixar de novo para usar o emulador ou compilar código nativo.",
            "You must download them again to use the emulator or build native code.",
        ),
        Text::new(
            "No Android Studio, abra SDK Manager e desmarque as versões que não usa em SDK Platforms e SDK Tools (NDK).",
            "In Android Studio, open SDK Manager and uncheck the versions you don't use under SDK Platforms and SDK Tools (NDK).",
        ),
        &["system-images", "ndk"]
            .map(|d| packages(&sdk.join(d)))
            .concat(),
    );
    avd.into_iter().chain(sdk).collect()
}
