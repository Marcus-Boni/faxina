use super::*;

/// Um arquivo grande o bastante para valer o aviso, sem escrever nada nele.
fn big(lab: &Lab, dir: &str, days: u64) {
    sized(lab, dir, days, 100 << 20);
}
fn sized(lab: &Lab, dir: &str, days: u64, size: u64) {
    let file = lab.put(&format!("{dir}/dados/a.bin"), "");
    let f = OpenOptions::new().write(true).open(file).unwrap();
    f.set_len(size).unwrap();
    drop(f);
    age(&lab.at(dir), days);
}
fn ids(lab: &Lab, taken: &[PathBuf]) -> Vec<String> {
    let all = crate::unused::all(&lab.env, taken, &AtomicBool::new(false));
    let mut ids: Vec<_> = all.into_iter().map(|e| e.item.id).collect();
    ids.sort();
    ids
}

#[test]
fn only_big_folders_nobody_touches_are_pointed_out() {
    let lab = Lab::new();
    big(&lab, "roaming/Editor Antigo", 200);
    big(&lab, "roaming/JetBrains/Idea2020", 200);
    // Instalado hoje, com arquivos de data antiga.
    big(&lab, "local/Novo", 0);
    for p in ["local/Novo/dados/a.bin", "local/Novo/dados", "local/Novo"] {
        set_age(&lab.at(p), 200, false);
    }
    // O mesmo nome fora da pasta do fabricante é outra pasta.
    big(&lab, "roaming/Idea2020", 200);
    big(&lab, "local/Recente", 80);
    // A tela diria "99 MB".
    sized(&lab, "local/Quase", 200, 99 << 20);
    // Um arquivo novo basta: o programa está em uso.
    big(&lab, "local/Vivo", 200);
    lab.put("local/Vivo/logs/hoje.log", "x");
    lab.put("local/Pequeno/a.txt", "x");
    age(&lab.at("local/Pequeno"), 200);
    // Programas instalados e lugares do Windows.
    for d in [
        "Programs",
        "Packages",
        "Microsoft",
        "algo-updater",
        "OneDrive",
    ] {
        big(&lab, &format!("local/{d}"), 200);
    }
    let found = [
        "unused:roaming:editor antigo",
        "unused:roaming:idea2020",
        r"unused:roaming:jetbrains\idea2020",
    ];
    assert_eq!(ids(&lab, &[]), found);
    // Protegida, ou com algo dentro que já está na lista.
    let taken = [
        lab.at("ROAMING/editor antigo"),
        lab.at("roaming/JetBrains/Idea2020/dados"),
        lab.at("roaming/Idea2020"),
    ];
    assert!(ids(&lab, &taken).is_empty());
}

#[test]
fn a_pointed_out_folder_is_never_cleaned() {
    let mut lab = Lab::new();
    big(&lab, "roaming/Editor Antigo", 200);
    let seen = |lab: &Lab| {
        let all = Mutex::new(vec![]);
        engine::analyze_in(&lab.env, &lab.cfg, true, &Cancel::default(), &|e| {
            if let AnalyzeEvent::Item(i) = e
                && i.group == Group::Unused
                && i.size != Size::Measuring
            {
                all.lock().unwrap().push(*i);
            }
        });
        all.into_inner().unwrap()
    };
    let items = seen(&lab);
    assert_eq!(items.len(), 1);
    assert!(!items[0].preselect && items[0].idle_days >= Some(199));
    assert_eq!(items[0].places[0].path, lab.at("roaming/Editor Antigo"));
    assert!(lab.simulate(&items).steps.is_empty());
    lab.clean(lab.simulate(&items));
    assert!(lab.at("roaming/Editor Antigo/dados/a.bin").exists());
    lab.cfg.protected = vec![lab.at("roaming/Editor Antigo")];
    assert!(seen(&lab).is_empty());
}
