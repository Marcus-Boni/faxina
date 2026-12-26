use super::*;

fn run(
    lab: &Lab,
    exe: &Path,
    args: &[&str],
    limit: Duration,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, Fail> {
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    tools::run(&lab.env, exe, &args, None, limit, cancel)
}
const LONG: Duration = Duration::from_secs(20);

#[test]
fn runner_reports_failure() {
    let lab = Lab::new();
    let exe = lab.put(
        "bin/fail.cmd",
        "@echo off\r\necho first\r\necho the reason 1>&2\r\nexit /b 7\r\n",
    );
    let Err(Fail::Exit(7, said)) = run(&lab, &exe, &[], LONG, &AtomicBool::new(false)) else {
        panic!()
    };
    assert_eq!(said, "the reason");
    let missing = run(
        &lab,
        &lab.at("bin/none.exe"),
        &[],
        LONG,
        &AtomicBool::new(false),
    );
    assert!(matches!(missing, Err(Fail::Start(_))));
}

/// O Windows termina de encerrar os filhos um instante depois do pedido.
fn soon_free(file: &Path) {
    let start = Instant::now();
    while let Err(e) = fs::remove_file(file) {
        assert!(start.elapsed() < Duration::from_secs(5), "{e}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn runner_kills_the_whole_family() {
    let lab = Lab::new();
    // O ping é neto: quem segura `held.txt` é ele, não o cmd.
    let exe = lab.put(
        "bin/slow.cmd",
        "@ping -n 30 127.0.0.1 > \"%~dp0%~1.txt\"\r\n",
    );
    let start = Instant::now();
    let slow = run(
        &lab,
        &exe,
        &["held"],
        Duration::from_secs(3),
        &AtomicBool::new(false),
    );
    assert!(matches!(slow, Err(Fail::Timeout)));
    soon_free(&lab.at("bin/held.txt"));

    let cancel = AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            while !lab.at("bin/held2.txt").exists() {
                std::thread::sleep(Duration::from_millis(20));
            }
            cancel.store(true, Relaxed);
        });
        assert!(matches!(
            run(&lab, &exe, &["held2"], LONG, &cancel),
            Err(Fail::Cancelled)
        ));
    });
    soon_free(&lab.at("bin/held2.txt"));
    assert!(start.elapsed() < Duration::from_secs(20));
}

#[test]
fn runner_does_not_run_hostile_arguments() {
    let lab = Lab::new();
    let exe = lab.put("bin/echo.cmd", "@echo off\r\necho got %1\r\n");
    let evil = format!("\" & echo x > \"{}\" & \"", lab.at("pwned.txt").display());
    for a in [evil.as_str(), "a\r\necho x > pwned.txt", "%COMSPEC%"] {
        let said = run(&lab, &exe, &[a], LONG, &AtomicBool::new(false)).unwrap_or_default();
        assert!(
            !String::from_utf8_lossy(&said)
                .to_lowercase()
                .contains("system32")
        );
    }
    assert!(!lab.at("pwned.txt").exists() && !lab.at("home/pwned.txt").exists());
}

/// O cmd.exe fala a página de código do console, não UTF-8.
#[test]
fn runner_reads_console_letters() {
    // 0xC6 é "ã" na página 850 e alguma letra em toda página antiga; sozinho nunca é UTF-8.
    let said = tools::tail(b"n\xC6o encontrado");
    // SAFETY: sem argumentos.
    if unsafe { windows_sys::Win32::Globalization::GetOEMCP() } == 850 {
        assert_eq!(said, "não encontrado");
    }
    assert_eq!(tools::tail("não".as_bytes()), "não");
}

/// Quem abriu o app de dentro de um gancho do git deixaria estas apontando para outro repositório.
#[test]
fn runner_hides_inherited_git_variables() {
    let lab = Lab::new();
    let cmd = tools::command(&lab.env, Path::new("x.exe"), &[]);
    for var in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"] {
        assert!(cmd.get_envs().any(|(k, v)| k == var && v.is_none()));
    }
    // Nem avisos de versão nova, que iriam à internet.
    assert!(
        cmd.get_envs()
            .any(|(k, _)| k == "HF_HUB_DISABLE_UPDATE_CHECK")
    );
}

/// O nome solto acharia o programa de verdade no PATH desta máquina.
#[test]
fn runner_refuses_a_bare_name() {
    let lab = Lab::new();
    let limit = Duration::from_secs(9);
    let args = tools::args(["--version"]);
    let r = tools::run(
        &lab.env,
        Path::new("git.exe"),
        &args,
        None,
        limit,
        &AtomicBool::new(false),
    );
    assert!(matches!(r, Err(tools::Fail::Start(_))));
}
