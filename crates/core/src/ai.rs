//! Conversas de agentes e modelos baixados.
use crate::catalog::guide;
use crate::entry::{Entry, Meter};
use crate::env::Env;
use crate::guard::is_leftover;
use crate::measure::{DAY, children, exists, idle, subdirs};
use crate::model::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

pub(crate) fn all(env: &Env, cancel: &AtomicBool) -> Vec<Entry> {
    let mut out = vec![transcripts(env, cancel)];
    let hub = env
        .dir("HF_HOME", env.home.join(r".cache\huggingface"))
        .join("hub");
    let hub = env.dir("HF_HUB_CACHE", hub);
    let (mut old, mut repos) = (vec![], vec![]);
    for repo in subdirs(&hub) {
        let folder = repo
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let name = match folder.split_once("--") {
            Some(("models" | "datasets" | "spaces", name)) => name.replace("--", "/"),
            _ if is_leftover(&folder) => folder.clone(),
            _ => continue,
        };
        let before = if is_leftover(&folder) {
            vec![]
        } else {
            replaced(&repo)
        };
        if !before.is_empty() {
            old.extend(before);
            repos.push(repo.clone());
        }
        out.push(
            Entry::new(
                format!("hf-model:{folder}"),
                Text::same(format!("Hugging Face: {name}")),
                Group::Ai,
                Risk::Rebuild,
                Text::new(
                    "Precisará ser baixado de novo, e pode ter vários GB.",
                    "It must be downloaded again, and may be several GB.",
                ),
            )
            .only(repo)
            .by_hand(),
        );
    }
    if let Some(hf) = env.which("hf").filter(|_| !old.is_empty()) {
        // Com links simbólicos o peso está em blobs: soma o que cada nome aponta.
        let files = old
            .iter()
            .flat_map(|d| files_in(d))
            .filter_map(|p| p.metadata().ok());
        let size = files.map(|m| m.len()).sum();
        // `hf cache prune` levaria também a única cópia de um modelo baixado por versão fixa: diz uma por uma.
        let versions = old.iter().filter_map(|p| p.file_name()?.to_str());
        let words = ["cache", "rm"].into_iter().chain(versions).chain(["--yes"]);
        let words = words.map(String::from).collect();
        let mut e = Entry::new(
            "hf-prune",
            Text::new(
                "Hugging Face: versões antigas de modelos",
                "Hugging Face: old model versions",
            ),
            Group::Ai,
            Risk::Rebuild,
            Text::new(
                "Versões trocadas por outra mais nova. Um programa que pede uma versão fixa precisará baixar de novo.",
                "Versions replaced by a newer one. A program that asks for a fixed version must download it again.",
            ),
        )
        .command(hf, words, old)
        .meter(Meter::Fixed(Size::UpTo(size)))
        .by_hand();
        e.item.logical = size;
        e.set = Some(("HF_HUB_CACHE", hub));
        e.watch = repos;
        out.push(e);
    }
    // Dois modelos dividem arquivos: só o Ollama sabe o que pode sair com cada um.
    let ollama = guide(
        "ollama",
        Text::new("Modelos do Ollama", "Ollama models"),
        Group::Ai,
        Text::new(
            "Um modelo removido precisa ser baixado de novo, e pode ter vários GB.",
            "A removed model must be downloaded again, and may be several GB.",
        ),
        Text::new(
            "Veja os modelos com ollama ls e remova o que não usa com ollama rm e o nome dele.",
            "See the models with ollama ls and remove one you don't use with ollama rm and its name.",
        ),
        &[env.dir("OLLAMA_MODELS", env.home.join(r".ollama\models"))],
    );
    out.extend(ollama.map(|mut e| {
        e.item.risk = Risk::Rebuild;
        e
    }));
    out
}

/// Os arquivos de uma pasta, inclusive os que são links.
fn files_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(list) = std::fs::read_dir(dir) else {
        return vec![];
    };
    list.flatten()
        .map(|e| e.path())
        .flat_map(|p| if p.is_dir() { files_in(&p) } else { vec![p] })
        .collect()
}

/// Versões que deram lugar a outra: nenhuma referência (`refs/main`, etiquetas...) aponta para elas, e a apontada está
/// aqui. Sem isso, a versão solta foi pedida pelo número e é a que está em uso.
fn replaced(repo: &Path) -> Vec<PathBuf> {
    let refs = files_in(&repo.join("refs"));
    let live: Vec<String> = refs
        .iter()
        .filter_map(|p| std::fs::read_to_string(p).ok())
        .map(|s| s.trim().into())
        .collect();
    let is_live = |p: &PathBuf| {
        live.iter()
            .any(|l| p.file_name().is_some_and(|n| n == l.as_str()))
    };
    let (new, old): (Vec<_>, Vec<_>) = subdirs(&repo.join("snapshots"))
        .into_iter()
        .partition(is_live);
    if new.is_empty() { vec![] } else { old }
}

/// Conversas do Claude Code paradas há mais de 14 dias. `memory/` nunca entra: só `*.jsonl` e a pasta de mesmo nome.
fn transcripts(env: &Env, cancel: &AtomicBool) -> Entry {
    let still = |p: PathBuf| idle(vec![p], 14 * DAY, false, cancel).pop();
    let mut old = vec![];
    for project in subdirs(
        &env.dir("CLAUDE_CONFIG_DIR", env.home.join(".claude"))
            .join("projects"),
    ) {
        for file in children(&project) {
            if cancel.load(Relaxed) {
                break;
            }
            if is_leftover(&file.file_name().unwrap_or_default().to_string_lossy()) {
                old.extend(still(file));
                continue;
            }
            if !file.extension().is_some_and(|x| x == "jsonl") || !file.is_file() {
                continue;
            }
            let folder = Some(file.with_extension("")).filter(|f| {
                f.is_dir()
                    && exists(f)
                    && f.file_name()
                        .is_some_and(|n| !n.eq_ignore_ascii_case("memory"))
            });
            let Some(file) = still(file) else { continue };
            match folder.map(still) {
                Some(None) => {} // a conversa continua na pasta
                Some(Some(folder)) => old.extend([folder, file]),
                None => old.push(file),
            }
        }
    }
    Entry::new(
        "claude-transcripts",
        Text::new("Conversas antigas do Claude Code", "Old Claude Code chats"),
        Group::Ai,
        Risk::Loss,
        Text::new(
            "Conversas paradas há mais de 14 dias não poderão ser retomadas. A memória dos projetos fica.",
            "Chats idle for over 14 days can't be resumed. Project memory stays.",
        ),
    )
    .idle(old, 14 * DAY)
}
