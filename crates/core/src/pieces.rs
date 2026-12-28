//! Que cara tem cada cache. Uma variável de ambiente pode apontar para uma pasta de trabalho, e nela só sai o que
//! prova ser peça do cache. Nome sozinho não prova: `fe`, `be`, `http` e `v1` são pastas de projeto comuns.
use crate::entry::Entry;
use crate::env::Env;
use crate::measure::children;
use std::path::{Path, PathBuf};

pub(crate) type Piece = fn(&Path) -> bool;

/// Avulsos que as ferramentas deixam na pasta. Não impedem o comando, mas também não provam nada: um `.gitignore` pode
/// ser da pessoa, e sozinho nunca sai.
const MARKERS: [&str; 6] = [
    "cachedir.tag",
    ".gitignore",
    ".lock",
    "readme",
    "trim.txt",
    "testexpire.txt",
];

/// O comando oficial, se a ferramenta existe; senão o cache órfão sai direto. Alguns desses comandos apagam a pasta
/// inteira que a variável diz: com qualquer outra coisa lá dentro, saem só as peças, uma a uma.
pub(crate) fn cache(
    e: Entry,
    env: &Env,
    (exe, args): (&str, Vec<String>),
    (var, usual): (&'static str, PathBuf),
    piece: Piece,
) -> Entry {
    let folder = env.dir(var, usual.clone());
    let own = pieces(&folder, &usual, piece);
    let known = |p: &PathBuf| piece(p) || MARKERS.contains(&&*name(p));
    let whole = own == [folder.clone()] || !own.is_empty() && children(&folder).iter().all(known);
    match env.which(exe).filter(|_| whole) {
        Some(exe) => {
            let mut e = e.command(exe, args, [folder.clone()]);
            e.set = Some((var, folder));
            e
        }
        None => e.delete(own),
    }
}

/// A pasta inteira no lugar de costume; em outro lugar, só os filhos que são peças do cache.
pub(crate) fn pieces(folder: &Path, usual: &Path, piece: Piece) -> Vec<PathBuf> {
    if folder.as_os_str().eq_ignore_ascii_case(usual) {
        return vec![folder.into()];
    }
    children(folder).into_iter().filter(|p| piece(p)).collect()
}

fn name(p: &Path) -> String {
    let name = p.file_name().unwrap_or_default();
    name.to_string_lossy().to_lowercase()
}
fn hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit())
}
/// Uma pasta com algo dentro, e tudo passa no teste. Conta também os links, que `children` esconde.
fn all(dir: &Path, ok: impl Fn(&Path) -> bool) -> bool {
    let list = std::fs::read_dir(dir).into_iter().flatten().flatten();
    let mut list = list.map(|e| e.path()).peekable();
    list.peek().is_some() && list.all(|p| ok(&p))
}
/// `ab/12...`: pastas com pedaços de um código dentro.
fn hashed(dir: &Path) -> bool {
    all(dir, |p| {
        p.is_dir() && matches!(name(p).len(), 1 | 2) && hex(&name(p), name(p).len())
    })
}
/// `nome-0123456789abcdef`
pub(crate) fn cargo(p: &Path) -> bool {
    name(p).rsplit_once('-').is_some_and(|(_, id)| hex(id, 16))
}
pub(crate) fn pip(p: &Path) -> bool {
    match &*name(p) {
        "http" | "http-v2" | "wheels" => hashed(p),
        n => n.starts_with("selfcheck"),
    }
}
/// `ab/ab...-a` e `ab/ab...-d`
pub(crate) fn go(p: &Path) -> bool {
    let n = name(p);
    let entry = |f: &Path| {
        let f = name(f);
        f.starts_with(&n) && (f.ends_with("-a") || f.ends_with("-d"))
    };
    hex(&n, 2) && all(p, entry)
}
/// `v6/npm-...`
pub(crate) fn yarn(p: &Path) -> bool {
    let version = |n: &str| n.parse::<u32>().is_ok();
    name(p).strip_prefix('v').is_some_and(version)
        && all(p, |c| name(c) == ".tmp" || name(c).starts_with("npm-"))
}
/// `nome@1.0.0@@@1`, `nome/1.0.0@@@1`, `@escopo/...` e `0123456789abcdef.npm`
pub(crate) fn bun(p: &Path) -> bool {
    let n = name(p);
    n.contains("@@@")
        || n.strip_suffix(".npm").is_some_and(|id| hex(id, 16))
        || all(p, |c| {
            name(c).contains("@@@") || n.starts_with('@') && all(c, |c| name(c).contains("@@@"))
        })
}
/// `670c...$ps_api.nuget.org_v3_index.json`
pub(crate) fn nuget_http(p: &Path) -> bool {
    name(p)
        .split_once("$ps")
        .is_some_and(|(id, _)| hex(id, id.len()))
}
/// `pacote/1.0.0/.nupkg.metadata`
pub(crate) fn nuget_packages(p: &Path) -> bool {
    all(p, |v| v.join(".nupkg.metadata").is_file())
}
pub(crate) fn gradle(p: &Path) -> bool {
    let n = name(p);
    let kinds = [
        "modules-",
        "jars-",
        "transforms-",
        "journal-",
        "build-cache-",
    ];
    // Uma pasta por versão do Gradle, com estas dentro.
    let version = n.starts_with(|c: char| c.is_ascii_digit())
        && ["fileHashes", "fileChanges"]
            .iter()
            .any(|d| p.join(d).is_dir());
    version || kinds.iter().any(|k| n.starts_with(k))
}
pub(crate) fn uv(p: &Path) -> bool {
    let kinds = [
        "archive",
        "binaries",
        "builds",
        "built-wheels",
        "environments",
        "flat-index",
        "git",
        "interpreter",
        "python",
        "sdists",
        "simple",
        "wheels",
    ];
    let n = name(p);
    let bucket = |(kind, v): (&str, &str)| kinds.contains(&kind) && v.parse::<u32>().is_ok();
    n.rsplit_once("-v").is_some_and(bucket)
}
/// `ab/cd/...`
pub(crate) fn poetry(p: &Path) -> bool {
    hex(&name(p), 2) && hashed(p)
}
/// `win64-131.0.6778.204`
pub(crate) fn puppeteer(p: &Path) -> bool {
    ["win64-", "win32-"].iter().any(|k| name(p).starts_with(k))
}
/// `13.6.0/Cypress/Cypress.exe`, e mais nada ao lado: um projeto pode ter o Cypress descompactado dentro.
pub(crate) fn cypress(p: &Path) -> bool {
    let own = |c: &Path| matches!(&*name(c), "cypress" | "binary_state.json");
    p.join(r"Cypress\Cypress.exe").is_file() && all(p, own)
}
/// O sha256 do endereço, com o zip dentro.
pub(crate) fn electron(p: &Path) -> bool {
    let zip = |f: &PathBuf| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    hex(&name(p), 64) && crate::measure::inside(p).iter().any(zip)
}
/// `projeto-Ab_1-9Zz-py3.12`: o Poetry só cria e só refaz ambientes com este nome.
pub(crate) fn poetry_venv(n: &str) -> bool {
    let Some((base, version)) = n.rsplit_once("-py") else {
        return false;
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let Some((_, id)) = base
        .len()
        .checked_sub(9)
        .and_then(|at| base.split_at_checked(at))
    else {
        return false;
    };
    let code = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    version
        .split_once('.')
        .is_some_and(|(a, b)| digits(a) && digits(b))
        && base.len() > 9
        && id.starts_with('-')
        && id.bytes().skip(1).all(code)
}
