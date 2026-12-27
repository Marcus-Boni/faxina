//! O `faxina.exe` de verdade como processo do check-up.
use std::process::Command;
use std::time::Instant;

/// Se o `main` não reconhecesse o argumento, cada um abriria a janela e nunca acabaria.
#[test]
fn the_real_app_ends_at_once_as_a_test_process() {
    let begun = Instant::now();
    for _ in 0..faxina_core::disk::checkup::COUNT {
        let mut child = Command::new(env!("CARGO_BIN_EXE_faxina"))
            .arg("--checkup-child")
            .spawn()
            .unwrap();
        assert!(child.wait().unwrap().success());
    }
    println!("20 processos em {:?}", begun.elapsed());
}
