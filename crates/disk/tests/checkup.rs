//! O check-up inteiro: este programa abre cópias dele mesmo, como faz o app. Sem o executor de testes do Rust, porque o
//! `main` precisa reconhecer as cópias.
use faxina_disk::checkup;
use std::time::Instant;

fn main() {
    if checkup::run_child_if_asked() {
        return;
    }
    let begun = Instant::now();
    let stuck = checkup::stuck().expect("o teste tem de chegar ao fim");
    // Quantos ficam depende do computador, não do código: só mostra.
    println!("{stuck} de {} em {:?}", checkup::COUNT, begun.elapsed());
    assert!(stuck <= checkup::COUNT);
}
