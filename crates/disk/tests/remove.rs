mod common;
use common::{Fixture, junction};
use faxina_disk::lock::who_holds;
use faxina_disk::remove::*;
use faxina_disk::tree::measure;
use std::cell::Cell;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

const KIB: u64 = 1024;
static GO: AtomicBool = AtomicBool::new(false);

fn target(fx: &Fixture, path: &Path, what: What) -> Result<Target, Error> {
    open(path, key_of(path).unwrap(), what, &[fx.to_path_buf()], &[])
}
fn delete(fx: &Fixture, path: &Path, what: What) -> Report {
    target(fx, path, what).unwrap().remove(&GO, &mut |_| {})
}
fn refused(r: Result<Target, Error>) -> Refused {
    match r {
        Err(Error::Refused(r)) => r,
        r => panic!("devia recusar: {r:?}"),
    }
}
/// Segura o arquivo como a maioria dos programas: sem deixar apagar.
fn hold(p: &Path) -> fs::File {
    OpenOptions::new()
        .read(true)
        .share_mode(1 | 2)
        .open(p)
        .unwrap()
}

#[test]
fn whole_folder_with_nested_and_read_only_files() {
    let fx = Fixture::new();
    fx.file("alvo/a.bin", 64);
    let ro = fx.file("alvo/b/c/só leitura.bin", 128);
    let mut p = fs::metadata(&ro).unwrap().permissions();
    p.set_readonly(true);
    fs::set_permissions(&ro, p).unwrap();
    fs::create_dir(fx.join("alvo/vazia")).unwrap();
    fx.file("vizinho/fica.txt", 1);

    let told = Cell::new(0);
    let alvo = fx.join("alvo");
    let m = measure(&alvo, true, &GO).unwrap();
    let r = target(&fx, &alvo, What::Whole)
        .unwrap()
        .remove(&GO, &mut |n| told.set(n));
    assert_eq!(
        (r.freed, r.removed, r.skipped_total),
        (192 * KIB, 6, 0),
        "{r:?}"
    );
    assert_eq!((m.reclaimable, told.get()), (Some(r.freed), r.freed));
    assert!(!alvo.exists() && fx.join("vizinho/fica.txt").exists());
}

#[test]
fn contents_only_keeps_the_folder() {
    let fx = Fixture::new();
    fx.file("temp/a/b.bin", 64);
    fx.file("temp/c.bin", 64);
    let r = delete(&fx, &fx.join("temp"), What::Contents);
    assert_eq!(
        (r.freed, r.removed, r.skipped_total),
        (128 * KIB, 3, 0),
        "{r:?}"
    );
    assert_eq!(fs::read_dir(fx.join("temp")).unwrap().count(), 0);
}

#[test]
fn single_file() {
    let fx = Fixture::new();
    let (a, b) = (fx.file("a.bin", 64), fx.file("b.bin", 64));
    assert_eq!(
        refused(target(&fx, &a, What::Contents)),
        Refused::NotADirectory
    );
    let r = delete(&fx, &a, What::Whole);
    assert_eq!(
        (r.freed, r.removed, r.skipped_total),
        (64 * KIB, 1, 0),
        "{r:?}"
    );
    assert!(!a.exists() && b.exists());
}

/// Quem protege é a abertura sem seguir links (nt::open_at): tirando aquilo, este teste falha.
#[test]
fn links_inside_go_but_what_they_point_to_stays() {
    let fx = Fixture::new();
    let precious = fx.file("fora/precioso.txt", 64);
    fx.file("alvo/a.bin", 64);
    junction(&fx.join("alvo/junction"), &fx.join("fora"));
    let symlinks = std::os::windows::fs::symlink_dir(fx.join("fora"), fx.join("alvo/link-pasta"))
        .and_then(|()| std::os::windows::fs::symlink_file(&precious, fx.join("alvo/link-arquivo")));
    if let Err(e) = &symlinks {
        eprintln!("sem permissão para criar symlink, só a junction foi testada: {e}");
    }
    let r = delete(&fx, &fx.join("alvo"), What::Whole);
    assert!(
        precious.exists(),
        "seguiu o link e apagou o que estava fora"
    );
    assert_eq!(r.freed, 64 * KIB, "{r:?}");
    assert_eq!(
        (r.removed, r.skipped_total),
        (if symlinks.is_ok() { 5 } else { 3 }, 0),
        "{r:?}"
    );
    assert!(!fx.join("alvo").exists());
}

#[test]
fn root_that_is_a_link_is_refused() {
    let fx = Fixture::new();
    let precious = fx.file("fora/precioso.txt", 1);
    junction(&fx.join("alvo"), &fx.join("fora"));
    for what in [What::Whole, What::Contents] {
        assert_eq!(refused(target(&fx, &fx.join("alvo"), what)), Refused::Link);
    }
    assert_eq!(measure(&fx.join("alvo"), true, &GO).unwrap().physical, 0);
    assert!(precious.exists());
}

/// Um link no meio do caminho não engana a trava: vale o lugar real.
#[test]
fn guard_sees_through_a_link_in_the_path() {
    let fx = Fixture::new();
    fx.file("protegida/dados/x.bin", 1);
    fs::create_dir(fx.join("permitida")).unwrap();
    junction(&fx.join("permitida/atalho"), &fx.join("protegida"));
    let path = fx.join("permitida/atalho/dados");
    let key = key_of(&path).unwrap();
    let r = open(&path, key, What::Whole, &[fx.join("permitida")], &[]);
    assert!(matches!(refused(r), Refused::OutsideAllowed(_)));
    let r = open(
        &path,
        key,
        What::Whole,
        &[fx.to_path_buf()],
        &[fx.join("permitida/atalho")],
    );
    assert!(matches!(refused(r), Refused::Protected(_)));
}

#[test]
fn protected_inside_above_or_equal_is_refused() {
    let fx = Fixture::new();
    let x = fx.file("proj/node_modules/.ssh/chave", 1);
    let target = fx.join("proj/node_modules");
    // Maiúsculas trocadas de propósito: a trava compara o caminho real.
    let upper = PathBuf::from(fx.join("proj").to_str().unwrap().to_uppercase());
    for protected in [target.join(".ssh"), upper, target.clone(), x.clone()] {
        for what in [What::Whole, What::Contents] {
            let r = open(
                &target,
                key_of(&target).unwrap(),
                what,
                &[fx.to_path_buf()],
                std::slice::from_ref(&protected),
            );
            assert!(matches!(refused(r), Refused::Protected(_)), "{protected:?}");
        }
    }
    // A própria raiz permitida, e um lugar fora dela.
    let key = key_of(&target).unwrap();
    for allowed in [vec![target.clone()], vec![fx.join("outra")], vec![]] {
        assert!(matches!(
            refused(open(&target, key, What::Whole, &allowed, &[])),
            Refused::OutsideAllowed(_)
        ));
    }
    // Uma pasta protegida que não existe não atrapalha.
    open(
        &target,
        key,
        What::Whole,
        &[fx.to_path_buf()],
        &[fx.join("não existe")],
    )
    .unwrap();
    assert!(x.exists());
}

#[test]
fn a_swapped_target_is_refused() {
    let fx = Fixture::new();
    fx.file("alvo/velho.bin", 1);
    let alvo = fx.join("alvo");
    let key = key_of(&alvo).unwrap();
    fs::rename(&alvo, fx.join("movido")).unwrap();
    let new = fx.file("alvo/novo.bin", 1);
    let r = open(&alvo, key, What::Whole, &[fx.to_path_buf()], &[]);
    assert_eq!(refused(r), Refused::Changed);
    assert!(new.exists() && fx.join("movido/velho.bin").exists());
    // Depois de conferido, ninguém mais consegue trocar.
    let held = target(&fx, &alvo, What::Whole).unwrap();
    assert!(fs::rename(&alvo, fx.join("outro")).is_err());
    drop(held);
    fs::rename(&alvo, fx.join("outro")).unwrap();
}

#[test]
fn file_in_use_stays_and_its_holder_is_named() {
    let fx = Fixture::new();
    fx.file("alvo/a.bin", 64);
    let busy = fx.file("alvo/sub/preso.bin", 64);
    fx.file("alvo/sub/z.bin", 64);
    let held = hold(&busy);
    let r = delete(&fx, &fx.join("alvo"), What::Whole);
    assert_eq!(r.skipped, [(busy.clone(), Why::InUse)]);
    assert_eq!((r.freed, r.removed, r.skipped_total), (128 * KIB, 2, 1));
    assert_eq!(fs::read_dir(fx.join("alvo/sub")).unwrap().count(), 1);

    let me = format!("({})", std::process::id());
    let who = who_holds(&[busy.clone(), busy.clone()]);
    assert_eq!(who.iter().filter(|w| w.contains(&me)).count(), 1, "{who:?}");
    // Uma pasta no meio do lote não pode estragar a resposta sobre o arquivo.
    let who = who_holds(&[fx.join("alvo"), busy.clone()]);
    assert!(who.iter().any(|w| w.contains(&me)), "{who:?}");
    drop(held);
    assert_eq!(who_holds(&[busy]), [] as [String; 0]);
    assert_eq!(delete(&fx, &fx.join("alvo"), What::Whole).skipped_total, 0);
}

/// Um terminal aberto na pasta: apagar a pasta não dá, esvaziar dá.
#[test]
fn folder_that_is_someones_current_directory() {
    let fx = Fixture::new();
    fx.file("temp/a.bin", 64);
    let temp = fx.join("temp");
    let mut child = Command::new("cmd")
        .args(["/c", "echo pronto & set /p x="])
        .current_dir(&temp)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut ready = String::new();
    std::io::BufRead::read_line(
        &mut std::io::BufReader::new(child.stdout.as_mut().unwrap()),
        &mut ready,
    )
    .unwrap();
    let whole = target(&fx, &temp, What::Whole);
    let who = who_holds(std::slice::from_ref(&temp));
    let r = delete(&fx, &temp, What::Contents);
    child.stdin.take().unwrap().write_all(b"\r\n").unwrap();
    child.wait().unwrap();
    assert!(matches!(whole, Err(Error::Io(e)) if e.raw_os_error() == Some(32)));
    assert!(
        who.iter()
            .any(|w| w.contains(&format!("cmd.exe ({})", child.id()))),
        "{who:?}"
    );
    assert_eq!((r.freed, r.skipped_total), (64 * KIB, 0), "{r:?}");
    assert!(temp.exists());
}

#[test]
fn hard_links_free_space_only_with_the_last_name() {
    let fx = Fixture::new();
    let shared = fx.file("alvo/dividido.bin", 128);
    fs::hard_link(&shared, fx.join("fora.bin")).unwrap();
    let twice = fx.file("alvo/duas vezes.bin", 64);
    fs::hard_link(&twice, fx.join("alvo/outro nome.bin")).unwrap();
    let alvo = fx.join("alvo");
    let m = measure(&alvo, true, &GO).unwrap();
    assert_eq!(
        (m.physical, m.logical, m.files, m.reclaimable),
        (192 * KIB, 256 * KIB, 3, Some(64 * KIB))
    );
    assert_eq!(measure(&shared, true, &GO).unwrap().reclaimable, Some(0));
    let r = delete(&fx, &alvo, What::Whole);
    assert_eq!((r.freed, r.skipped_total), (64 * KIB, 0), "{r:?}");
    assert_eq!(fs::read(fx.join("fora.bin")).unwrap().len(), 128 * 1024);
}

#[test]
fn paths_longer_than_260() {
    let fx = Fixture::new();
    let long = format!("alvo/{}", [&*"n".repeat(60); 7].join("/"));
    let f = fx.file(&format!("{long}/fundo.bin"), 64);
    assert!(f.as_os_str().len() > 400);
    assert_eq!(measure(&f, true, &GO).unwrap().physical, 64 * KIB);
    let held = hold(&f);
    let who = who_holds(std::slice::from_ref(&f));
    assert!(
        who.iter()
            .any(|w| w.contains(&std::process::id().to_string())),
        "{who:?}"
    );
    drop(held);
    // O próprio alvo já passa do limite.
    let deep = fx.join(&long);
    assert_eq!(delete(&fx, &deep, What::Whole).freed, 64 * KIB);
    assert!(!deep.exists());
    assert_eq!(delete(&fx, &fx.join("alvo"), What::Whole).skipped_total, 0);
}

#[test]
fn cancel_stops_midway() {
    let fx = Fixture::new();
    (0..50).for_each(|i| drop(fx.file(&format!("alvo/{i}.bin"), 64)));
    let alvo = fx.join("alvo");
    let cancel = AtomicBool::new(false);
    let r = target(&fx, &alvo, What::Whole)
        .unwrap()
        .remove(&cancel, &mut |_| cancel.store(true, Relaxed));
    assert_eq!((r.freed, r.removed, r.skipped_total), (64 * KIB, 1, 0));
    assert_eq!(fs::read_dir(&alvo).unwrap().count(), 49);
    let r = target(&fx, &fx.join("alvo/7.bin"), What::Whole)
        .unwrap()
        .remove(&cancel, &mut |_| {});
    assert_eq!(r.removed, 0);
}

#[test]
fn set_aside_is_all_or_nothing() {
    let fx = Fixture::new();
    let f = fx.file("proj/node_modules/pkg/a.bin", 64);
    fx.file("proj/node_modules/pkg/b.bin", 64);
    let nm = fx.join("proj/node_modules");
    let names = || {
        fs::read_dir(fx.join("proj"))
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect::<Vec<_>>()
    };

    let held = hold(&f);
    let mut t = target(&fx, &nm, What::Whole).unwrap();
    assert!(t.set_aside(&GO).is_err());
    assert_eq!(names(), ["node_modules"]);
    drop((held, t));

    // Interrompida antes de começar, a pasta volta a ter o nome dela.
    let mut t = target(&fx, &nm, What::Whole).unwrap();
    t.set_aside(&GO).unwrap();
    assert!(!nm.exists() && names()[0].to_str().unwrap().starts_with(".faxina-"));
    let r = t.remove(&AtomicBool::new(true), &mut |_| {});
    assert_eq!((r.removed, r.left), (0, None));
    assert_eq!(names(), ["node_modules"]);

    // Interrompida no meio, não: meia pasta com o nome certo pareceria inteira.
    let cancel = AtomicBool::new(false);
    let mut t = target(&fx, &nm, What::Whole).unwrap();
    t.set_aside(&GO).unwrap();
    let r = t.remove(&cancel, &mut |_| cancel.store(true, Relaxed));
    let left = r.left.unwrap();
    assert_eq!(
        (r.removed, names()),
        (1, vec![left.file_name().unwrap().into()])
    );

    // O que ficou preso aparece onde está agora, não onde estava.
    let busy = fx.file("proj/target/z/busy.bin", 64);
    fx.file("proj/target/a.bin", 64);
    let mut t = target(&fx, &fx.join("proj/target"), What::Whole).unwrap();
    t.set_aside(&GO).unwrap();
    let aside = |fx: &Fixture| {
        let all = fs::read_dir(fx.join("proj"))
            .unwrap()
            .map(|e| e.unwrap().path());
        all.into_iter().find(|p| p.join("z").exists())
    };
    let held = hold(&aside(&fx).unwrap().join("z/busy.bin"));
    let r = t.remove(&GO, &mut |_| {});
    assert!(!busy.exists() && r.skipped[0].0.exists(), "{r:?}");
    drop(held);
}

/// Um programa rodando não impede a troca de nome da pasta dele: quem percebe é a tentativa de gravar no executável.
#[test]
fn folder_of_a_running_program_stays_whole() {
    let fx = Fixture::new();
    let data = fx.file("app/data.zip", 64);
    let exe = fx.join("app/bin/app.exe");
    fs::create_dir(fx.join("app/bin")).unwrap();
    let system = std::env::var("SystemRoot").unwrap();
    fs::copy(format!(r"{system}\System32\PING.EXE"), &exe).unwrap();
    let mut child = Command::new(&exe)
        .args(["-n", "60", "127.0.0.1"])
        .stdout(Stdio::null())
        .current_dir(system)
        .spawn()
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let mut t = target(&fx, &fx.join("app"), What::Whole).unwrap();
    let r = t.set_aside(&GO);
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(r.unwrap_err().raw_os_error(), Some(32));
    assert!(data.exists() && exe.exists());
}

/// Quem abriu deixando apagar (o padrão do Rust) não faria o Windows recusar.
#[test]
fn a_file_anyone_has_open_is_not_a_target() {
    let fx = Fixture::new();
    let db = fx.file("state.db", 64);
    let open = fs::File::open(&db).unwrap();
    let r = target(&fx, &db, What::Whole);
    assert!(matches!(r, Err(Error::Io(e)) if e.raw_os_error() == Some(32)));
    drop(open);
    assert_eq!(delete(&fx, &db, What::Whole).removed, 1);
}
