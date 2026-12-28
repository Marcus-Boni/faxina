//! Docker: o que o comando dele limpa e o disco virtual, que só se ensina a compactar.
use crate::catalog::guide;
use crate::entry::{Entry, Meter};
use crate::env::Env;
use crate::model::*;
use crate::tools::{self, args};
use std::sync::atomic::AtomicBool;

/// Só o Docker desta máquina: um contexto remoto limparia o servidor de alguém.
pub(crate) fn prune(env: &Env, cancel: &AtomicBool) -> Option<Entry> {
    let exe = env.which("docker")?;
    let ask = |a: Vec<String>| tools::run(env, &exe, &a, None, tools::QUERY, cancel);
    let ready = ask(args([
        "context",
        "inspect",
        "--format",
        "{{.Endpoints.docker.Host}}",
    ]))
    .and_then(|host| {
        if !local(&String::from_utf8_lossy(&host)) {
            return Ok(None);
        }
        ask(args(["system", "df", "--format", "json"])).map(Some)
    });
    let (size, blocked) = match ready {
        Ok(Some(df)) => (Size::UpTo(reclaimable(&df)), None),
        Ok(None) => (
            Size::Unknown,
            Some(Text::new(
                "O Docker não está apontando para este computador. Volte para o contexto local antes.",
                "Docker is not pointing to this computer. Switch back to the local context first.",
            )),
        ),
        // Desligado é o mais comum, mas também pode ser permissão ou demora: vale o que ele disse.
        Err(e) => {
            let Text { pt, en } = e.text();
            let blocked = Text {
                pt: format!("O Docker não respondeu. Se estiver desligado, abra o Docker Desktop e analise de novo. {pt}").into(),
                en: format!("Docker did not answer. If it is off, open Docker Desktop and analyze again. {en}").into(),
            };
            (Size::Unknown, Some(blocked))
        }
    };
    let mut e = Entry::new(
        "docker-prune",
        Text::new("Docker: contêineres parados e sobras de compilação", "Docker: stopped containers and build leftovers"),
        Group::Containers,
        Risk::Loss,
        Text::new(
            "Remove contêineres parados e o que foi gravado dentro deles, redes sem uso, imagens sem nome e cache de compilação. Seus volumes de dados ficam.",
            "Removes stopped containers and anything written inside them, unused networks, untagged images and build cache. Data volumes stay.",
        ),
    )
    .note("O espaço volta para o Docker, não direto para o Windows.", "Space returns to Docker, not directly to Windows.")
    .meter(Meter::Fixed(size))
    .command(exe.clone(), args(["system", "prune", "--force"]), []);
    e.item.logical = size.bytes();
    e.item.blocked = blocked;
    if e.item.blocked.is_none() {
        // O que foi gravado dentro de um contêiner some com ele: a pessoa vê quais são antes de confirmar.
        match ask(args([
            "ps",
            "--all",
            "--no-trunc",
            "--filter",
            "status=created",
            "--filter",
            "status=exited",
            "--filter",
            "status=dead",
            "--format",
            "{{.Names}} ({{.Image}}) {{.ID}}",
        ])) {
            Ok(said) => {
                let said = String::from_utf8_lossy(&said);
                e.gone = said
                    .lines()
                    .map(|l| l.trim().to_owned())
                    .filter(|l| !l.is_empty())
                    .collect();
                e.gone.sort();
            }
            Err(why) => e.item.blocked = Some(why.text()),
        }
    }
    Some(e)
}

fn local(host: &str) -> bool {
    let host = host.trim();
    // Nem `tcp://localhost`: pode ser um túnel até um servidor.
    host.starts_with("npipe:////./pipe/")
}

/// `11.63MB (70%)`, do jeito que o Docker escreve.
fn bytes(s: &str) -> Option<u64> {
    let s = s.split_whitespace().next()?;
    let unit = s.find(|c: char| c.is_ascii_alphabetic())?;
    let times = match &s[unit..] {
        "B" => 1.0,
        "kB" => 1e3,
        "MB" => 1e6,
        "GB" => 1e9,
        "TB" => 1e12,
        _ => return None,
    };
    Some((s[..unit].parse::<f64>().ok()? * times) as u64)
}

/// A última linha do `prune`: `Total reclaimed space: 9.264GB`.
pub(crate) fn reclaimed(out: &[u8]) -> Option<u64> {
    let out = String::from_utf8_lossy(out);
    let mut lines = out.lines().rev();
    lines.find_map(|l| bytes(l.trim().strip_prefix("Total reclaimed space:")?))
}

/// Uma linha JSON por tipo: `"Reclaimable":"11.63MB (70%)"`. Volumes ficam de fora: o comando não toca neles.
fn reclaimable(out: &[u8]) -> u64 {
    out.split(|&b| b == b'\n')
        .filter_map(|l| serde_json::from_slice::<serde_json::Value>(l).ok())
        .filter(|v| v["Type"] != "Local Volumes")
        .filter_map(|v| bytes(v["Reclaimable"].as_str()?))
        .sum()
}

pub(crate) fn disk(env: &Env) -> Option<Entry> {
    let wsl = env.local.join(r"Docker\wsl");
    let disk = [r"disk\docker_data.vhdx", r"data\ext4.vhdx"]
        .map(|p| wsl.join(p))
        .into_iter()
        .find(|p| p.exists())?;
    let steps = format!(
        "wsl --shutdown\ndiskpart\nselect vdisk file=\"{}\"\ncompact vdisk\nexit",
        disk.display()
    );
    let how = Text {
        pt: format!(
            "Limpe o Docker, feche o Docker Desktop e rode no Terminal como administrador:\n{steps}"
        )
        .into(),
        en: format!(
            "Clean Docker, quit Docker Desktop and run in Terminal as administrator:\n{steps}"
        )
        .into(),
    };
    guide(
        "docker-disk",
        Text::new("Disco virtual do Docker", "Docker virtual disk"),
        Group::Containers,
        Text::new(
            "Nada se perde: compactar só devolve ao Windows o espaço já livre dentro do Docker.",
            "Nothing is lost: compacting only returns to Windows the space already free inside Docker.",
        ),
        how,
        &[disk],
    )
    // O arquivo inteiro não volta, só a parte livre dentro dele, que daqui não se vê.
    .map(|e| e.meter(Meter::Fixed(Size::Unknown)))
}

#[cfg(test)]
mod tests {
    #[test]
    fn docker_sum_skips_volumes() {
        let out = br#"{"Type":"Images","Reclaimable":"1.5GB (70%)"}
{"Type":"Local Volumes","Reclaimable":"9GB (100%)"}
{"Type":"Build Cache","Reclaimable":"20kB"}
"#;
        assert_eq!(super::reclaimable(out), 1_500_020_000);
    }
    #[test]
    fn docker_total_is_read_only_when_it_is_there() {
        let read = |s: &str| super::reclaimed(s.as_bytes());
        let said = "Deleted Containers:\n1214028ee87f\n\nTotal reclaimed space: 11.6MB\r\n";
        assert_eq!(read(said), Some(11_600_000));
        assert_eq!(read("Total reclaimed space: 0B"), Some(0));
        assert_eq!(read("Total reclaimed space: muito"), None);
        assert_eq!(read(""), None);
    }
}
