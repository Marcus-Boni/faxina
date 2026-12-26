//! Prazo por pasta. Nada aqui apaga: todos os testes param no que seria oferecido.
use super::*;

impl Lab {
    /// Quantos itens aparecem com estes prazos e 30 dias para o resto.
    fn with_limits(&mut self, limits: &[(&str, u32)]) -> usize {
        let limits = limits.iter().map(|(p, days)| (self.at(p), *days));
        self.cfg.limits = limits.collect();
        self.found().len()
    }
}

#[test]
fn the_closest_folder_wins_in_any_order() {
    let mut lab = Lab::new();
    lab.stale_project("code/tests/app"); // parado há 100 dias
    assert_eq!(lab.with_limits(&[]), 1);
    assert_eq!(lab.found()[0].item.idle_limit, None);
    let (long, short) = (("code", 200), ("code/tests", 15));
    assert_eq!(lab.with_limits(&[long]), 0);
    assert_eq!(lab.with_limits(&[long, short]), 1);
    assert_eq!(lab.with_limits(&[short, long]), 1);
    assert_eq!(lab.found()[0].item.idle_limit, Some(15));
    assert_eq!(lab.with_limits(&[("code", 15), ("code/tests", 200)]), 0);
    // A mesma pasta duas vezes: vale o maior.
    assert_eq!(lab.with_limits(&[("code", 200), ("code", 15)]), 0);
    // Uma pasta de nome parecido não é a mesma.
    lab.put("code/test/a", "");
    assert_eq!(lab.with_limits(&[("code/test", 200)]), 1);
}

#[test]
fn a_shorter_limit_offers_what_the_general_one_would_not() {
    let mut lab = Lab::new();
    lab.stale_project("code/tests/app");
    lab.cfg.stale_days = 200;
    assert_eq!(lab.with_limits(&[]), 0);
    assert_eq!(lab.with_limits(&[("code/tests", 15)]), 1);
    // Mas não o que mudou dentro dele.
    lab.put("code/tests/app/new.js", "");
    assert_eq!(lab.with_limits(&[("code/tests", 15)]), 0);
}

/// O projeto é julgado e limpo inteiro: a subpasta com prazo longo sairia junto.
#[test]
fn a_longer_limit_inside_a_project_holds_all_of_it() {
    let mut lab = Lab::new();
    lab.stale_project("code/app");
    lab.put("code/app/clients/a.txt", "");
    lab.git("code/app", &["add", "."]);
    lab.git("code/app", &["commit", "-qm", "b"]);
    age(&lab.at("code/app"), 100);
    assert_eq!(lab.with_limits(&[("code/app", 15)]), 1);
    let inside = ("code/app/clients", 200);
    assert_eq!(lab.with_limits(&[inside]), 0);
    assert_eq!(lab.with_limits(&[("code/app", 15), inside]), 0);
    // Um prazo curto lá dentro não encurta o do projeto.
    assert_eq!(
        lab.with_limits(&[("code/app", 200), ("code/app/clients", 15)]),
        0
    );
}

#[test]
fn a_limit_works_through_a_shortcut_and_in_capitals() {
    let mut lab = Lab::new();
    lab.stale_project("code/app");
    junction(&lab.at("shortcut"), &lab.at("code"));
    assert_eq!(lab.with_limits(&[("shortcut/app", 200)]), 0);
    assert_eq!(lab.with_limits(&[("CODE/APP", 200)]), 0);
}

/// Pasta renomeada: o prazo longo passa a valer em volta dela, e o curto não encurta nada.
#[test]
fn a_missing_folder_never_shortens_a_limit() {
    let mut lab = Lab::new();
    lab.stale_project("code/clients-2/app");
    assert_eq!(lab.with_limits(&[("code/clients/sub", 200)]), 0);
    assert_eq!(
        lab.with_limits(&[("code/clients/sub", 200), ("code/clients-2", 15)]),
        0
    );
    lab.cfg.stale_days = 200;
    assert_eq!(lab.with_limits(&[("code/clients/sub", 15)]), 0);
}

#[test]
fn zero_days_is_not_a_limit() {
    let mut lab = Lab::new();
    lab.put("code/plain/package.json", "{}");
    lab.put("code/plain/yarn.lock", "");
    lab.put("code/plain/node_modules/a.js", "");
    assert_eq!(lab.with_limits(&[("code", 0)]), 0);
    lab.cfg.stale_days = 0;
    assert_eq!(lab.with_limits(&[]), 0);
}

/// O prazo também vale na simulação e, pelo mesmo caminho, no instante de apagar.
#[test]
fn a_longer_limit_after_the_analysis_takes_the_project_out() {
    let mut lab = Lab::new();
    lab.stale_project("code/app");
    let items: Vec<Item> = lab.found().into_iter().map(|e| e.item).collect();
    assert_eq!(lab.simulate(&items).steps.len(), 1);
    lab.with_limits(&[("code/app", 200)]);
    assert!(lab.simulate(&items).steps.is_empty());
}
