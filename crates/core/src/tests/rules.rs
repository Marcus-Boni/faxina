//! Regras da pessoa: o que elas acham e, sobretudo, o que elas nunca podem achar.
use super::*;

fn rule(folder: &str, beside: &str, days: u32) -> Rule {
    Rule {
        folder: folder.into(),
        beside: beside.into(),
        days,
    }
}

impl Lab {
    /// Projeto em git, parado há 100 dias, com uma pasta `gen` que o git ignora ao lado de `a.csproj`.
    fn with_gen(&mut self, dir: &str) {
        self.cfg.rules = vec![rule("gen", "*.csproj", 30)];
        self.put(&format!("{dir}/.gitignore"), "gen\n");
        self.put(&format!("{dir}/app/a.csproj"), "");
        self.put(&format!("{dir}/app/gen/x.bin"), &"x".repeat(9000));
        self.git(dir, &["init", "-q"]);
        self.git(dir, &["add", "."]);
        self.git(dir, &["commit", "-qm", "a"]);
        age(&self.at(dir), 100);
    }
    fn ruled(&self) -> Vec<PathBuf> {
        let all = self.found().into_iter();
        all.filter(|e| e.item.id.starts_with("rule/"))
            .flat_map(|e| e.what)
            .collect()
    }
}

#[test]
fn a_rule_offers_only_the_folder_next_to_its_file() {
    let mut lab = Lab::new();
    lab.with_gen("code/app");
    lab.put("code/app/docs/gen/x.bin", "x");
    age(&lab.at("code/app"), 100);
    let gen_ = lab.at("code/app/app/gen");
    assert_eq!(lab.ruled(), std::slice::from_ref(&gen_));
    let e = &lab.found()[0];
    // Ajustes conta o que cada regra achou por este começo.
    assert!(e.item.id.starts_with("rule/gen/*.csproj:"), "{}", e.item.id);
    assert!(e.item.by_hand && e.item.risk == Risk::Loss && !e.item.preselect);
    assert_eq!(e.min_age, Some(30 * measure::DAY));
    // Sem distinguir maiúsculas, e com o nome inteiro do arquivo.
    lab.cfg.rules = vec![rule("GEN", "A.csproj", 30)];
    assert_eq!(lab.ruled(), [gen_]);
    for other in ["b.csproj", "*.sln", "csproj"] {
        lab.cfg.rules = vec![rule("gen", other, 30)];
        assert!(lab.ruled().is_empty(), "{other}");
    }
}

/// Numa pasta toda ignorada pode morar outro projeto, e o git não diz nada dele: nem se está em uso, nem o que é gerado.
#[test]
fn a_rule_needs_git_to_see_the_file_beside_the_folder() {
    for ignore in ["private\n", "*\n!.gitignore\n!private/\n!private/leia.md\n"] {
        let mut lab = Lab::new();
        lab.with_gen("code/app");
        lab.put("code/app/.gitignore", ignore);
        lab.put("code/app/private/a.csproj", "");
        lab.put("code/app/private/leia.md", "");
        lab.put("code/app/private/gen/x.bin", "x");
        age(&lab.at("code/app"), 100);
        // Em uso hoje.
        lab.put("code/app/private/Program.cs", "x");
        let private = lab.at("code/app/private");
        let found = lab.ruled();
        assert!(!found.iter().any(|p| p.starts_with(&private)), "{ignore}");
    }
    // Uma pasta com o mesmo nome dentro da que já sai não conta duas vezes.
    let mut lab = Lab::new();
    lab.with_gen("code/app");
    lab.put("code/app/app/gen/sub/b.csproj", "");
    lab.put("code/app/app/gen/sub/gen/x.bin", "x");
    age(&lab.at("code/app"), 100);
    assert_eq!(lab.ruled(), [lab.at("code/app/app/gen")]);
}

/// O que o git enxerga pode ser trabalho da pessoa, e sem git não dá para saber.
#[test]
fn a_rule_never_offers_what_git_does_not_ignore() {
    let mut lab = Lab::new();
    lab.with_gen("code/app");
    // Um arquivo commitado lá dentro.
    lab.git("code/app", &["add", "-f", "app/gen/x.bin"]);
    lab.git("code/app", &["commit", "-qm", "b"]);
    age(&lab.at("code/app"), 100);
    assert!(lab.ruled().is_empty());

    let mut lab = Lab::new();
    lab.with_gen("code/app");
    lab.put("code/app/.gitignore", "");
    age(&lab.at("code/app"), 100);
    assert!(lab.ruled().is_empty());
    // Vazia ou só com o que outra regra do git esconde: a própria pasta tem de estar ignorada.
    lab.put("code/app/.gitignore", "*.bin\n");
    age(&lab.at("code/app"), 100);
    assert!(lab.ruled().is_empty());

    let mut lab = Lab::new();
    lab.cfg.rules = vec![rule("gen", "package.json", 30)];
    lab.put("code/app/package.json", "{}");
    lab.put("code/app/gen/x.bin", "x");
    age(&lab.at("code/app"), 100);
    assert!(lab.ruled().is_empty());
}

#[test]
fn a_rule_waits_for_the_project_and_for_the_folder() {
    let mut lab = Lab::new();
    lab.with_gen("code/app");
    lab.cfg.rules[0].days = 200;
    assert!(lab.ruled().is_empty());
    // A regra não encurta o prazo do projeto.
    lab.cfg.rules[0].days = 1;
    lab.cfg.stale_days = 200;
    assert!(lab.ruled().is_empty());
    lab.cfg.stale_days = 30;
    assert_eq!(lab.ruled().len(), 1);
    // Mudou ontem, e o git não conta: ele ignora a pasta.
    lab.put("code/app/app/gen/new.bin", "x");
    assert!(lab.ruled().is_empty());
    age(&lab.at("code/app/app/gen"), 100);
    lab.put("code/app/app/a.csproj", "novo");
    assert!(lab.ruled().is_empty());
}

#[test]
fn a_rule_spares_repositories_and_protected_folders() {
    let mut lab = Lab::new();
    lab.with_gen("code/app");
    lab.put("code/app/app/gen/lib/.git/HEAD", "x");
    age(&lab.at("code/app"), 100);
    assert!(lab.ruled().is_empty());

    let mut lab = Lab::new();
    lab.with_gen("code/app");
    let item = lab.found().remove(0).item;
    assert_eq!(
        lab.simulate(std::slice::from_ref(&item)).steps[0]
            .lines
            .len(),
        1
    );
    lab.cfg.protected = vec![lab.at("code/app/app/gen")];
    assert!(names(&lab.simulate(&[item])).is_empty());
}

/// Tirar ou mudar a regra entre a lista e o clique tira o item do plano.
#[test]
fn a_rule_that_is_gone_cleans_nothing() {
    let mut lab = Lab::new();
    lab.with_gen("code/app");
    let item = lab.found().remove(0).item;
    lab.cfg.rules = vec![rule("gen", "*.sln", 30)];
    assert!(names(&lab.simulate(std::slice::from_ref(&item))).is_empty());
    lab.cfg.rules = vec![];
    assert!(names(&lab.simulate(&[item])).is_empty());
}

#[test]
fn a_rule_deletes_the_folder_and_nothing_around_it() {
    let mut lab = Lab::new();
    lab.with_gen("code/app");
    let plan = lab.simulate(&[lab.found().remove(0).item]);
    let report = lab.clean(plan);
    assert!(report.steps[0].error.is_none(), "{:?}", report.steps[0]);
    assert!(!lab.at("code/app/app/gen").exists());
    assert!(lab.at("code/app/app/a.csproj").exists() && lab.at("code/app/.git/HEAD").exists());
}

/// Entre simular e apagar, alguém voltou a usar a pasta.
#[test]
fn a_rule_checks_the_age_again_before_deleting() {
    let mut lab = Lab::new();
    lab.with_gen("code/app");
    let plan = lab.simulate(&[lab.found().remove(0).item]);
    lab.put("code/app/app/gen/new.bin", "x");
    lab.clean(plan);
    assert!(lab.at("code/app/app/gen/new.bin").exists());
}

#[test]
fn a_rule_never_changes_what_was_already_offered() {
    let mut lab = Lab::new();
    lab.stale_project("code/app");
    let shape = |lab: &Lab| -> Vec<_> {
        let all = lab.found().into_iter();
        all.map(|e| (e.item.id, e.what, e.item.risk, e.item.idle_days))
            .collect()
    };
    let before = shape(&lab);
    assert_eq!(before.len(), 1);
    // A mesma pasta que o Faxina já oferece, e uma pasta mexida hoje.
    lab.cfg.rules = vec![
        rule("node_modules", "package.json", 1),
        rule("target", "package.json", 1),
    ];
    lab.put("code/app/target/x", "");
    assert_eq!(shape(&lab), before);
}

#[test]
fn equal_rules_become_one_with_the_longest_wait() {
    let mut lab = Lab::new();
    lab.with_gen("code/app");
    lab.cfg.rules = vec![rule("gen", "*.csproj", 1), rule("Gen", "*.CSPROJ", 200)];
    assert!(lab.ruled().is_empty());
    lab.cfg.rules[1].days = 2;
    assert_eq!(lab.found().len(), 1);
}

#[test]
fn a_bad_rule_is_refused_and_ignored() {
    let bad = [
        "",
        ".",
        "..",
        " ",
        "a/b",
        r"a\b",
        "C:",
        "*",
        "b?n",
        "bin.",
        "bin ",
        " bin",
        ".git",
        ".GIT",
        ".hg",
        ".faxina-0123456789abcdef",
        "a\nb",
    ];
    for folder in bad {
        assert!(rule(folder, "a.txt", 30).trouble().is_some(), "{folder:?}");
    }
    for beside in ["", "*", "*.", "*.*", "a/b", "..", "*a.txt", "a.txt "] {
        assert!(rule("bin", beside, 30).trouble().is_some(), "{beside:?}");
    }
    for (folder, beside) in [
        ("bin", "*.csproj"),
        (".cache", "package.json"),
        ("saída nova", "a b.txt"),
    ] {
        assert_eq!(rule(folder, beside, 30).trouble(), None);
    }
    // Escrita à mão no arquivo de ajustes, também não vale.
    let mut lab = Lab::new();
    lab.with_gen("code/app");
    lab.cfg.rules = vec![rule(".git", ".gitignore", 1), rule("gen", "*", 1)];
    assert!(lab.ruled().is_empty());
}
