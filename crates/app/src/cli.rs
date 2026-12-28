//! A linha de comando: lista e simula. Não apaga, porque ali não haveria a confirmação.
use crate::lang::Lang;
use crate::memory::Memory;
use crate::record;
use crate::state::State;
use crate::ui::shown;
use faxina_core::{Action, Cancel, Item, Plan, Risk, Size};
use rune::prefs::Prefs;
use serde_json::{Value, json};
use std::io::Write;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::Globalization::WideCharToMultiByte;
use windows_sys::Win32::Storage::FileSystem::{FILE_TYPE_PIPE, GetFileType};
use windows_sys::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetConsoleOutputCP, GetStdHandle, STD_ERROR_HANDLE,
    STD_OUTPUT_HANDLE, SetStdHandle,
};

#[derive(PartialEq, Eq, Debug)]
enum Ask {
    Help,
    Version,
    CheckUi,
    List,
    /// Os itens pedidos; vazio = os que o app marcaria sozinho.
    Simulate(Vec<String>),
}

/// O que foi pedido e se a resposta sai em JSON. `Err` traz o que não deu para entender.
fn parse(args: &[String]) -> Result<(Ask, bool), &str> {
    let (mut words, mut json) = (vec![], false);
    for a in &args[1..] {
        match a.as_str() {
            "--json" => json = true,
            a if a.starts_with('-') => return Err(a),
            a => words.push(a.to_owned()),
        }
    }
    let ask = match args[0].as_str() {
        "help" | "--help" | "-h" => Ask::Help,
        "version" | "--version" | "-V" => Ask::Version,
        "check-ui" if args.len() == 1 => Ask::CheckUi,
        "list" => Ask::List,
        "simulate" => return Ok((Ask::Simulate(words), json)),
        other => return Err(other),
    };
    match args[1..].iter().find(|a| words.contains(a)) {
        Some(extra) => Err(extra),
        None => Ok((ask, json)),
    }
}

/// Um comando, ou só a janela? As outras opções com traço são do Rune.
pub fn asked(args: &[String]) -> bool {
    args.first().is_some_and(|a| {
        !a.starts_with('-') || ["--help", "-h", "--version", "-V", "--json"].contains(&a.as_str())
    })
}

/// Zero deu certo, um não deu, dois não entendeu o pedido.
pub fn run(args: &[String], prefs: &Path, system: Lang) -> i32 {
    attach();
    let mut s = settings(prefs, system);
    let l = s.lang;
    let (ask, json) = match parse(args) {
        Ok(asked) => asked,
        Err(what) => {
            complain(&format!(
                "{}: {what}\n\n{}",
                l.t("Não entendi", "Not understood"),
                help(l)
            ));
            return 2;
        }
    };
    let wanted = match ask {
        Ask::Help => return say(help(l)),
        Ask::Version => return say(concat!("Faxina ", env!("CARGO_PKG_VERSION"))),
        Ask::CheckUi => return preview_button(l).map_or(1, |label| say(&label)),
        Ask::List => None,
        Ask::Simulate(ids) => Some(ids),
    };
    if s.lost_settings {
        complain(l.t(
            "Os ajustes não puderam ser lidos. As pastas protegidas podem não estar valendo: abra o Faxina e confira.",
            "Your settings could not be read. Protected folders may not apply: open Faxina and check.",
        ));
        // O app também não marca nada nem simula sem saber o que era protegido.
        if wanted.is_some() {
            return 1;
        }
    }
    if !json {
        complain(l.t("Analisando o disco…", "Analyzing the disk…"));
    }
    let mut cfg = s.config();
    if s.roots.is_none() {
        cfg.project_roots = faxina_core::default_project_roots();
    }
    let (cancel, events) = (Cancel::default(), Mutex::new(vec![]));
    faxina_core::analyze(&cfg, &cancel, &|e| events.lock().unwrap().push(e));
    for e in events.into_inner().unwrap() {
        s.on_analyze(e);
    }
    s.on_analyzed(true);
    let Some(ids) = wanted else {
        s.volumes = faxina_core::volumes();
        return say(&if json {
            ascii(&list_json(&s))
        } else {
            list_text(&s)
        });
    };
    if let Err(id) = choose(&mut s, ids) {
        complain(&format!(
            "{}: {id}",
            l.t(
                "Este item não está na lista ou não pode ser limpo pelo Faxina",
                "This item is not in the list, or Faxina cannot clean it"
            )
        ));
        return 1;
    }
    let items: Vec<Item> = s.chosen().cloned().collect();
    let plan = faxina_core::simulate(&cfg, &items, &cancel);
    say(&if json {
        ascii(&plan_json(l, &items, &plan))
    } else {
        plan_text(l, &plan)
    })
}

/// Troca o que viria marcado pelos itens pedidos. `Err` é o primeiro que não dá para limpar.
fn choose(s: &mut State, ids: Vec<String>) -> Result<(), String> {
    if ids.is_empty() {
        return Ok(());
    }
    let can = |id: &String| s.visible().any(|i| i.id == *id && State::selectable(i));
    if let Some(bad) = ids.iter().find(|id| !can(id)) {
        return Err(bad.clone());
    }
    s.checked = ids.into_iter().collect();
    Ok(())
}

/// Onde o app guarda os ajustes. `Prefs::open` diria, mas só depois de abrir, e abrir pode mexer no arquivo.
pub fn saved(app: &str) -> PathBuf {
    let base = std::env::var_os("APPDATA").unwrap_or_default();
    Path::new(&base).join(app).join("prefs.json")
}

/// Teste do pacote distribuído. A versão de produção ignora as opções de diagnóstico
/// do Rune. Monta a tela em memória, sem abrir a janela nem iniciar uma análise real.
fn preview_button(lang: Lang) -> Option<String> {
    let mut s = State::new(Prefs::memory(), lang);
    crate::scenes::results(&mut s);
    let mut rt = rune::Runtime::new(
        s,
        crate::ui::view,
        crate::ui::SMALLEST,
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.elements()
        .into_iter()
        .find(|e| {
            e.key.as_deref() == Some("simulate")
                && e.role == "button"
                && !e.disabled
                && e.rect[2] > 0.0
                && e.rect[3] > 0.0
        })?
        .label
}

/// Os ajustes do app, sem gravar nada: `Prefs` põe de lado um arquivo estragado, e aqui só se lê.
fn settings(path: &Path, system: Lang) -> State {
    let good = match std::fs::read(path) {
        Ok(text) => serde_json::from_slice::<serde_json::Map<String, Value>>(&text).is_ok(),
        Err(e) => e.kind() == std::io::ErrorKind::NotFound,
    };
    let prefs = if good {
        Prefs::at(path)
    } else {
        Prefs::memory()
    };
    let memory = Memory::open(&Prefs::memory(), record::today());
    let mut s = State::with(prefs, memory, system);
    s.lost_settings |= !good;
    s
}

fn help(l: Lang) -> &'static str {
    l.t(
        "Uso: faxina <comando> [--json]

  list               Mostra o que pode ser limpo e quanto espaço volta.
  simulate [itens]   Mostra o que seria apagado. Sem itens, vale o que o app já traria marcado.
  help               Mostra esta ajuda.
  version            Mostra a versão.

A linha de comando não apaga nada. Para limpar, abra o Faxina.
No PowerShell, junte com outro comando para esperar a resposta:
  faxina list --json | ConvertFrom-Json",
        "Usage: faxina <command> [--json]

  list               Shows what can be cleaned and how much space comes back.
  simulate [items]   Shows what would be deleted. With no items, uses what the app would preselect.
  help               Shows this help.
  version            Shows the version.

The command line never deletes anything. To clean, open Faxina.
In PowerShell, pipe to another command to wait for the answer:
  faxina list --json | ConvertFrom-Json",
    )
}

fn risk(r: Risk) -> &'static str {
    match r {
        Risk::Safe => "safe",
        Risk::Rebuild => "rebuild",
        Risk::Loss => "loss",
    }
}

fn item_json(l: Lang, i: &Item) -> Value {
    let (action, paths) = match &i.action {
        Action::Delete { paths } => ("delete", paths.iter().map(|p| shown(p)).collect()),
        Action::Command { .. } => ("command", vec![]),
        Action::RecycleBin { .. } => ("recycle_bin", vec![]),
        Action::Guide(_) => ("guide", i.places.iter().map(|p| shown(&p.path)).collect()),
    };
    let size = match i.size {
        Size::Exact(_) => "exact",
        Size::UpTo(_) => "up_to",
        Size::Measuring | Size::Unknown => "unknown",
    };
    json!({
        "id": i.id,
        "name": l.text(&i.name),
        "group": format!("{:?}", i.group).to_lowercase(),
        "risk": risk(i.risk),
        "consequence": l.text(&i.consequence),
        "bytes": i.size.bytes(),
        "size": size,
        "drive": i.disk,
        "idle_days": i.idle_days,
        "action": action,
        "paths": paths,
        "close_first": i.close_first,
        "can_clean": State::selectable(i),
    })
}

fn list_json(s: &State) -> Value {
    let item = |i: &Item| {
        let mut v = item_json(s.lang, i);
        v["preselected"] = s.checked.contains(&i.id).into();
        v
    };
    let drives = s
        .volumes
        .iter()
        .map(|v| json!({ "drive": v.letter, "label": v.label, "total": v.total, "free": v.free }));
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "settings_read": !s.lost_settings,
        "drives": drives.collect::<Vec<_>>(),
        "items": s.visible().map(item).collect::<Vec<_>>(),
    })
}

fn plan_json(l: Lang, asked: &[Item], plan: &Plan) -> Value {
    let steps = plan.steps.iter().map(|p| {
        let lines = p.lines.iter();
        json!({
            "id": p.item.id,
            "name": l.text(&p.item.name),
            "risk": risk(p.item.risk),
            "consequence": l.text(&p.item.consequence),
            "bytes": p.gain,
            "lines": lines.map(|x| json!({ "what": x.what, "bytes": x.bytes })).collect::<Vec<_>>(),
            "warning": p.warning.as_ref().map(|w| l.text(w)),
        })
    });
    let planned = |i: &&Item| !plan.steps.iter().any(|p| p.item.id == i.id);
    let out = asked.iter().filter(planned).map(|i| &i.id);
    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "deleted": false,
        "bytes": plan.estimate,
        "steps": steps.collect::<Vec<_>>(),
        "left_out": out.collect::<Vec<_>>(),
    })
}

fn list_text(s: &State) -> String {
    let l = s.lang;
    let (mut out, mut last) = (String::new(), None);
    for i in s.visible() {
        if last.replace(i.group) != Some(i.group) {
            out += &format!("\n{}\n", l.group(i.group));
        }
        let size = match i.size {
            Size::Exact(b) => l.size(b),
            Size::UpTo(b) => format!("{} {}", l.t("até", "up to"), l.size(b)),
            _ => "?".into(),
        };
        let mark = if s.checked.contains(&i.id) { 'x' } else { ' ' };
        let what = match i.risk {
            Risk::Safe => String::new(),
            r => format!(" · {}", l.risk(r)),
        };
        out += &format!(
            "[{mark}] {size:>13}  {}{what}  ({})\n",
            l.text(&i.name),
            i.id
        );
    }
    if last.is_none() {
        out += l.t("Nada para limpar por aqui.\n", "Nothing to clean here.\n");
    }
    out + &format!(
        "\n{}: {}. {}",
        l.t("Marcados", "Selected"),
        l.size(s.chosen_bytes()),
        l.t("Nada foi apagado.", "Nothing was deleted.")
    )
}

fn plan_text(l: Lang, plan: &Plan) -> String {
    let mut out = String::new();
    for p in &plan.steps {
        out += &format!("\n{}  {}\n", l.size(p.gain), l.text(&p.item.name));
        out += &format!("  {}\n", l.text(&p.item.consequence));
        if let Some(w) = &p.warning {
            out += &format!("  ! {}\n", l.text(w));
        }
        for x in &p.lines {
            out += &format!("    {}\n", x.what);
        }
    }
    out + &format!(
        "\n{} {}. {}",
        l.t("Voltariam", "Would free"),
        l.size(plan.estimate),
        l.t("Nada foi apagado.", "Nothing was deleted.")
    )
}

/// O PowerShell lê a saída dos programas na página de código do console: só o ASCII chega inteiro a qualquer um.
fn ascii(v: &Value) -> String {
    let mut out = String::new();
    for c in format!("{v:#}").chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            let mut units = [0; 2];
            for u in c.encode_utf16(&mut units) {
                out += &format!("\\u{u:04x}");
            }
        }
    }
    out
}

/// Quem lia pode ter fechado: não é motivo para o programa quebrar.
fn say(what: &str) -> i32 {
    let out = spoken(&std::io::stdout(), &format!("{what}\n"));
    std::io::stdout().write_all(&out).is_err() as i32
}
fn complain(what: &str) {
    let out = spoken(&std::io::stderr(), &format!("{what}\n"));
    _ = std::io::stderr().write_all(&out);
}

/// `MSYSTEM` vem do Git Bash, mas passa para o PowerShell e o Prompt abertos de dentro dele, que leem de outro jeito.
fn git_bash() -> bool {
    let all = faxina_core::disk::lock::processes().unwrap_or_default();
    let of = |pid| all.iter().find(|p| p.pid == pid);
    let parent = of(std::process::id()).and_then(|p| of(p.ppid));
    std::env::var_os("MSYSTEM").is_some() && !parent.is_some_and(|p| windows_shell(&p.exe))
}
fn windows_shell(exe: &str) -> bool {
    let all = ["powershell.exe", "pwsh.exe", "cmd.exe"];
    all.iter().any(|x| exe.eq_ignore_ascii_case(x))
}

/// O texto como o outro lado vai ler: outro programa do terminal espera a página de código do console, e o Git Bash e os
/// arquivos, UTF-8.
fn spoken(to: &impl AsRawHandle, text: &str) -> Vec<u8> {
    // SAFETY: só consultas; o handle é o da saída, aberto enquanto o programa vive.
    let (kind, page) = unsafe { (GetFileType(to.as_raw_handle()), GetConsoleOutputCP()) };
    if kind != FILE_TYPE_PIPE || page == 0 || git_bash() {
        return text.into();
    }
    paged(text, page)
}
fn paged(text: &str, page: u32) -> Vec<u8> {
    let wide: Vec<u16> = text.encode_utf16().collect();
    // O máximo de bytes por letra em qualquer página do Windows.
    let mut out = vec![0; wide.len() * 4];
    let (from, len) = (wide.as_ptr(), wide.len() as i32);
    // SAFETY: os dois textos vão com o próprio tamanho.
    let n = unsafe {
        let to = out.as_mut_ptr();
        WideCharToMultiByte(page, 0, from, len, to, out.len() as i32, null(), null_mut())
    };
    if n == 0 {
        return text.into();
    }
    out.truncate(n as usize);
    out
}

/// shortcut: o terminal não espera um programa de janela terminar quando a saída vai para a tela; quem precisar disso
/// exige um segundo executável, só de console.
///
/// O Faxina é um programa de janela e nasce sem console. Uma saída que já vai para um arquivo ou outro programa
/// fica como está.
fn attach() {
    let all = [STD_OUTPUT_HANDLE, STD_ERROR_HANDLE];
    // SAFETY: só consulta e troca as saídas deste processo; os valores devolvidos são os que o Windows deu.
    unsafe {
        let had = all.map(|id| GetStdHandle(id));
        if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
            return;
        }
        for (id, h) in all.into_iter().zip(had) {
            if !h.is_null() && h != INVALID_HANDLE_VALUE {
                SetStdHandle(id, h);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenes;

    fn words(line: &str) -> Vec<String> {
        line.split_whitespace().map(String::from).collect()
    }
    fn sample() -> State {
        let mut s = State::new(Prefs::memory(), Lang::Pt);
        scenes::results(&mut s);
        s
    }

    #[test]
    fn package_check_uses_the_real_preview_button_in_both_languages() {
        assert_eq!(parse(&words("check-ui")), Ok((Ask::CheckUi, false)));
        assert!(parse(&words("check-ui --json")).is_err());
        assert_eq!(preview_button(Lang::Pt).as_deref(), Some("Simular limpeza"));
        assert_eq!(preview_button(Lang::En).as_deref(), Some("Preview cleanup"));
    }

    #[test]
    fn nothing_on_the_command_line_deletes() {
        assert_eq!(parse(&words("list --json")), Ok((Ask::List, true)));
        let both = Ask::Simulate(words("npm pip"));
        assert_eq!(parse(&words("simulate npm --json pip")), Ok((both, true)));
        assert_eq!(parse(&words("-h")), Ok((Ask::Help, false)));
        for (line, bad) in [
            ("clean", "clean"),
            ("limpar npm", "limpar"),
            ("delete", "delete"),
            ("list npm", "npm"),
            ("simulate --yes", "--yes"),
            ("simulate npm --force", "--force"),
            ("--json list", "--json"),
        ] {
            assert_eq!(parse(&words(line)), Err(bad), "{line}");
        }
        // Uma palavra solta nunca abre a janela calada; as opções do Rune seguem com ele.
        for line in ["clean", "--version", "--json list"] {
            assert!(asked(&words(line)), "{line}");
        }
        assert!(!asked(&words("--scene limpeza")) && !asked(&[]));
    }

    /// 850 é a página do console num Windows em português.
    #[test]
    fn accents_arrive_as_the_terminal_reads_them() {
        assert_eq!(paged("até é\n", 850), b"at\x82 \x82\n");
        assert_eq!(paged("até", 65001), "até".as_bytes());
        assert!(paged("", 850).is_empty());
    }

    #[test]
    fn only_what_the_app_would_let_you_pick_can_be_simulated() {
        let mut s = sample();
        let before = s.checked.clone();
        assert_eq!(choose(&mut s, vec![]), Ok(()));
        assert_eq!(s.checked, before);
        // O Docker está bloqueado na cena, e `avd` só ensina o caminho.
        for bad in ["docker", "avd", "nada-disso"] {
            assert_eq!(
                choose(&mut s, words(&format!("npm {bad}"))),
                Err(bad.into())
            );
        }
        s.show_group(faxina_core::Group::Packages, false);
        assert_eq!(choose(&mut s, words("npm")), Err("npm".into()));
        s.show_all_groups();
        assert_eq!(choose(&mut s, words("npm")), Ok(()));
        assert!(s.chosen().map(|i| i.id.as_str()).eq(["npm"]));
    }

    #[test]
    fn the_json_survives_any_code_page_and_leaves_hidden_groups_out() {
        let mut s = sample();
        s.show_group(faxina_core::Group::Browsers, false);
        let text = ascii(&list_json(&s));
        assert!(text.is_ascii());
        let v: Value = serde_json::from_str(&text).unwrap();
        let items = v["items"].as_array().unwrap();
        assert_eq!(items.len(), s.visible().count());
        assert!(items.iter().all(|i| i["group"] != "browsers"));
        // O que só orienta também diz onde está.
        let guide = |i: &&Item| matches!(i.action, Action::Guide(_)) && !i.places.is_empty();
        let one = s.visible().find(guide).unwrap();
        let it = items.iter().find(|i| i["id"] == one.id.as_str()).unwrap();
        assert_eq!(it["paths"][0], json!(shown(&one.places[0].path)));
        assert_eq!(it["can_clean"], json!(false));
        let temp = items.iter().find(|i| i["id"] == "temp").unwrap();
        assert_eq!(
            (&temp["risk"], &temp["size"]),
            (&json!("safe"), &json!("exact"))
        );
        assert_eq!(temp["preselected"], json!(true));
        assert!(
            temp["consequence"]
                .as_str()
                .unwrap()
                .contains("Você não perde nada")
        );

        scenes::review(&mut s);
        let crate::state::Flow::Review(plan) = &s.flow else {
            panic!()
        };
        let v = plan_json(Lang::En, &s.items, plan);
        assert_eq!(v["bytes"], json!(plan.estimate));
        assert_eq!(v["steps"].as_array().unwrap().len(), plan.steps.len());
        let out = s.items.len() - plan.steps.len();
        assert_eq!(v["left_out"].as_array().unwrap().len(), out);
        assert!(plan_text(Lang::En, plan).ends_with("Nothing was deleted."));
    }

    /// Só de leitura vale também para os ajustes: nem trava, nem arquivo posto de lado.
    #[test]
    fn reading_the_settings_leaves_the_folder_as_it_was() {
        let dir = std::env::temp_dir().join(format!("faxina-cli-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("prefs.json");
        let all = || -> Vec<(PathBuf, Vec<u8>)> {
            let files = std::fs::read_dir(&dir).unwrap().flatten();
            let mut v: Vec<_> = files
                .map(|e| (e.path(), std::fs::read(e.path()).unwrap()))
                .collect();
            v.sort();
            v
        };
        let app = "dev.faxina.teste";
        assert_eq!(Prefs::open(app).path(), Some(&*saved(app)));
        assert!(!settings(&file, Lang::Pt).lost_settings && all().is_empty());
        std::fs::write(dir.join("memoria.json"), "{ quebrado").unwrap();
        let good = r#"{"protegidas": ["C:\\meu"], "dias": 90, "idioma": "en", "ocultos": ["Ai"]}"#;
        for (text, lost) in [
            (good, false),
            ("{}", false),
            ("{ quebrado", true),
            ("", true),
        ] {
            std::fs::write(&file, text).unwrap();
            let before = all();
            let s = settings(&file, Lang::Pt);
            assert_eq!(s.lost_settings, lost, "{text}");
            assert_eq!(all(), before, "{text}");
            if text == good {
                assert_eq!((s.lang, s.hidden.len()), (Lang::En, 1));
                assert_eq!(s.config().protected, [PathBuf::from(r"C:\meu")]);
                assert_eq!(s.config().stale_days, 90);
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
