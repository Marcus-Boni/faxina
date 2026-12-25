//! O que está rodando ou aberto fica inteiro, mesmo quando o Windows deixaria apagar.
use super::*;
use std::process::{Child, Stdio};

/// Um processo nosso, encerrado no fim do teste.
struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        _ = self.0.kill();
        _ = self.0.wait();
    }
}
fn start(exe: &Path, args: &[&str]) -> Running {
    let child = Command::new(exe)
        .args(args)
        .current_dir(std::env::var_os("SystemRoot").unwrap())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn();
    std::thread::sleep(Duration::from_millis(300));
    Running(child.unwrap())
}
fn system(exe: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap();
    Path::new(&root).join("System32").join(exe)
}

/// O executável do PyInstaller roda de `%TEMP%\_MEI...` e não segura os próprios arquivos de dados.
#[test]
fn running_program_keeps_its_folder() {
    let lab = Lab::new();
    let data = lab.put("Temp/_MEI123/data/base_library.zip", "x");
    lab.put("Temp/old/a.txt", "x");
    fs::copy(system("PING.EXE"), lab.at("Temp/_MEI123/app.exe")).unwrap();
    age(&lab.at("Temp"), 5);
    let before = lab.plan("user-temp", Group::System);
    let running = start(&lab.at("Temp/_MEI123/app.exe"), &["-n", "60", "127.0.0.1"]);
    // Aberto depois da simulação: vale a conferência na hora de apagar.
    let report = lab.clean(before);
    assert!(data.exists() && !lab.at("Temp/old").exists());
    let skipped = &report.steps[0].skipped;
    assert!(skipped[0].held_by[0].contains("app.exe"), "{skipped:?}");
    // Aberto antes: o plano já avisa e não promete.
    let plan = lab.plan("user-temp", Group::System);
    assert!(
        plan.steps[0]
            .warning
            .as_ref()
            .unwrap()
            .pt
            .contains("app.exe")
    );
    assert_eq!((names(&plan).len(), plan.estimate), (0, 0));
    drop(running);
    lab.clean(lab.plan("user-temp", Group::System));
    assert!(!data.exists());
}

/// O node lê os `.js` e fecha: só a linha de comando diz que a pasta está em uso.
#[test]
fn script_running_from_a_folder_keeps_it() {
    let lab = Lab::new();
    let script = lab.put("local/npm-cache/_npx/abc/node_modules/s/index.js", "x");
    let other = lab.put("local/npm-cache/_npx/abcd/index.js", "x");
    let plan = lab.plan("npx", Group::Packages);
    let slashes = script.display().to_string().replace('\\', "/");
    let running = start(&system("cmd.exe"), &["/k", "rem", &slashes]);
    let report = lab.clean(plan.clone());
    assert!(script.exists() && !other.exists());
    assert!(report.steps[0].skipped[0].held_by[0].contains("cmd.exe"));
    drop(running);
    lab.clean(plan);
    assert!(!script.exists());
}

/// Um servidor do projeto está no ar, mas o caminho que ele mostra é o do projeto, não o das dependências.
#[test]
fn server_running_from_the_project_keeps_its_dependencies() {
    let lab = Lab::new();
    let dir = lab.stale_project("code/app");
    let plan = lab.simulate(&[lab.found()[0].item.clone()]);
    let script = dir.join("server.js").display().to_string();
    let _running = start(&system("cmd.exe"), &["/k", "rem", &script]);
    lab.clean(plan);
    assert!(dir.join("node_modules/lib/index.js").exists());
}

/// Aberto por quem deixa apagar (o padrão do Rust): o Windows não recusaria.
#[test]
fn open_loose_file_stays() {
    let lab = Lab::new();
    let db = lab.put("Temp/state.db", "x");
    age(&db, 5);
    let plan = lab.plan("user-temp", Group::System);
    let open = fs::File::open(&db).unwrap();
    let r = lab.clean(plan.clone()).steps.remove(0);
    assert!(db.exists() && r.skipped_total == 1 && !r.skipped[0].held_by.is_empty());
    drop(open);
    lab.clean(plan);
    assert!(!db.exists());
}
