//! A pasta temporária e outras de que só sai o que está parado.
use super::*;

const ICACLS: &str = "*S-1-1-0";

/// Um repositório esquecido em Temp pode ter trabalho que não existe em mais lugar nenhum.
#[test]
fn work_left_in_temp_is_never_preselected() {
    let lab = Lab::new();
    lab.put("Temp/repo/.git/HEAD", "x");
    let work = lab.put("Temp/repo/src/uncommitted.js", "x");
    lab.put("Temp/tree/a/b/.git", "gitdir: x");
    lab.put("Temp/site/package.json", "{}");
    lab.put("Temp/junk/a.txt", "x");
    lab.put("Temp/junk2/node_modules/x/package.json", "x");
    age(&lab.at("Temp"), 2);
    let safe = lab.plan("user-temp", Group::System);
    assert_eq!(names(&safe), ["junk", "junk2"]);
    lab.clean(safe);
    assert!(work.exists());
    let apart = lab.plan("temp-projects", Group::System);
    assert_eq!(names(&apart), ["repo", "site", "tree"]);
    let item = &apart.steps[0].item;
    assert!(item.risk == Risk::Loss && !item.preselect);
}

/// Mover no mesmo disco conserva as datas antigas.
#[test]
fn folder_just_moved_into_temp_is_not_idle() {
    let lab = Lab::new();
    lab.put("home/work/a.txt", "x");
    age(&lab.at("home/work"), 200);
    fs::rename(lab.at("home/work"), lab.at("Temp/work")).unwrap();
    assert!(lab.plan("user-temp", Group::System).steps.is_empty());
}

#[test]
fn unreadable_subfolder_means_unknown_age() {
    let lab = Lab::new();
    lab.put("Temp/x/secret/new.txt", "x");
    lab.put("Temp/x/old.txt", "x");
    age(&lab.at("Temp/x"), 5);
    let icacls = |args: &[&str]| {
        let secret = lab.at("Temp/x/secret");
        let ok = Command::new("icacls").arg(secret).args(args).output();
        assert!(ok.unwrap().status.success());
    };
    icacls(&["/deny", &format!("{ICACLS}:(RD)")]);
    set_age(&lab.at("Temp/x/secret"), 5, true);
    let plan = lab.plan("user-temp", Group::System);
    icacls(&["/remove:d", ICACLS]);
    assert!(plan.steps.is_empty());
}

#[test]
fn temp_must_be_named_temp_and_live_away_from_the_profile() {
    let mut lab = Lab::new();
    let none = |lab: &Lab| lab.plan("user-temp", Group::System).steps.is_empty();
    for (dir, refused) in [
        ("home/Templates", true),
        ("home/temp", true),
        ("tmpuser", true),
        ("other/TMP", false),
    ] {
        lab.put(&format!("{dir}/contract/base.docx"), "x");
        age(&lab.at(dir), 9);
        lab.env.temp = lab.at(dir);
        assert_eq!(none(&lab), refused, "{dir}");
    }
    // Um atalho chamado Temp para uma pasta qualquer.
    lab.put("other/work/thesis/a.txt", "x");
    age(&lab.at("other/work"), 9);
    fs::create_dir(lab.at("link")).unwrap();
    junction(&lab.at("link/Temp"), &lab.at("other/work"));
    lab.env.temp = lab.at("link/Temp");
    assert!(none(&lab));
}

/// C:\\Temp é pasta de gente: pode sair, mas só se a pessoa marcar.
#[test]
fn temp_outside_the_profile_is_never_preselected() {
    let mut lab = Lab::new();
    for (dir, risk) in [("local/Temp", Risk::Safe), ("disk/Temp", Risk::Loss)] {
        lab.put(&format!("{dir}/contract.docx"), "x");
        age(&lab.at(dir), 9);
        lab.env.temp = lab.at(dir);
        let plan = lab.plan("user-temp", Group::System);
        assert!(plan.steps[0].item.risk == risk, "{dir}");
    }
}

/// Arquivos divididos com um cache (bunx, pnpm dlx) não devolvem espaço.
#[test]
fn shared_files_in_temp_are_not_promised() {
    let lab = Lab::new();
    let store = lab.put("store/big.bin", &"x".repeat(500_000));
    fs::create_dir(lab.at("Temp/bunx")).unwrap();
    fs::hard_link(&store, lab.at("Temp/bunx/big.bin")).unwrap();
    age(&lab.at("Temp/bunx"), 5);
    let plan = lab.plan("user-temp", Group::System);
    assert!(matches!(plan.steps[0].item.size, Size::UpTo(_)));
    assert_eq!(plan.estimate, 0);
}

#[test]
fn recent_crash_dumps_stay() {
    let lab = Lab::new();
    let old = lab.put("local/CrashDumps/old.dmp", "x");
    age(&old, 20);
    let new = lab.put("local/CrashDumps/new.dmp", "x");
    lab.clean(lab.plan("crash-dumps", Group::System));
    assert!(new.exists() && !old.exists());
}

#[test]
fn cache_folder_that_is_a_link_is_left_alone() {
    let lab = Lab::new();
    let thesis = lab.put("home/work/thesis/a.txt", "x");
    age(&lab.at("home/work"), 40);
    junction(&lab.at("local/CrashDumps"), &lab.at("home/work"));
    junction(&lab.at("local/D3DSCache"), &lab.at("home/work"));
    for id in ["crash-dumps", "gpu-shaders"] {
        lab.clean(lab.plan(id, Group::System));
        assert!(thesis.exists(), "{id}");
    }
}

/// A sobra de uma limpeza interrompida acabou de mudar de nome: esperar a idade a esconderia.
#[test]
fn leftovers_are_offered_at_once() {
    let lab = Lab::new();
    let left = ".faxina-00ab00ab00ab00ab";
    lab.put("home/.claude/projects/p/x.md", "");
    for (dir, id, group) in [
        ("Temp", "user-temp", Group::System),
        ("home/.claude/projects/p", "claude-transcripts", Group::Ai),
        ("local/ms-playwright", "playwright-old", Group::Packages),
        (
            "home/.cache/huggingface/hub",
            "hf-model:.faxina-00ab00ab00ab00ab",
            Group::Ai,
        ),
        (
            "roaming/Code/User/workspaceStorage",
            "editor-orphans:Code",
            Group::Editors,
        ),
    ] {
        let dead = lab.at("code/dead/playwright-core");
        lab.put(
            "local/ms-playwright/.links/none",
            &dead.display().to_string(),
        );
        let file = lab.put(&format!("{dir}/{left}/a.txt"), "x");
        lab.clean(lab.plan(id, group));
        assert!(!file.exists(), "{id}");
    }
}
