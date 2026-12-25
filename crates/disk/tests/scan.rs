mod common;
use common::{Fixture, junction, run};
use faxina_disk::tree::{Mode, measure, walk_tree};
use faxina_disk::walk::Stats;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

const KIB: u64 = 1024;
static GO: AtomicBool = AtomicBool::new(false);

#[test]
fn tree_adds_up_and_sorts() {
    let fx = Fixture::new();
    fx.file("pequena/a.bin", 64);
    fx.file("grande/dentro/b.bin", 2048);
    let big = fx.file("grande/c.bin", 3072);
    fs::hard_link(&big, fx.join("grande/dentro/c de novo.bin")).unwrap();
    fx.file("solto.bin", 128);
    junction(&fx.join("pequena/atalho"), &fx.join("grande"));

    let st = Stats::default();
    let t = walk_tree(&fx, &GO, &st).unwrap();
    let root = &t.folders[0];
    assert_eq!((t.mode, t.unread, t.folders.len()), (Mode::Walk, 0, 4));
    assert_eq!(
        (root.physical, root.logical, root.files),
        (5312 * KIB, 8384 * KIB, 5)
    );
    assert_eq!(
        (st.files.load(Relaxed), st.alloc.load(Relaxed)),
        (5, 5312 * KIB)
    );
    let names: Vec<_> = root.children.iter().map(|&c| t.path(c)).collect();
    assert_eq!(names, [fx.join("grande"), fx.join("pequena")]);
    let sizes: Vec<_> = t.big.iter().map(|b| b.physical).collect();
    assert_eq!(sizes, [3072 * KIB, 2048 * KIB]); // o hard link não aparece duas vezes
    assert!(t.path(t.big[1].folder).join(&*t.big[1].name).is_file());
}

#[test]
fn measure_folder_and_file() {
    let fx = Fixture::new();
    let a = fx.file("x/a.bin", 64);
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(86_400);
    fs::File::options()
        .write(true)
        .open(&a)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let one = measure(&a, false, &GO).unwrap();
    assert_eq!(
        (one.physical, one.logical, one.files, one.reclaimable),
        (64 * KIB, 64 * KIB, 1, Some(64 * KIB))
    );
    let b = fx.file("x/y/b.bin", 128);
    let dir = measure(&fx.join("x"), false, &GO).unwrap();
    assert_eq!(
        (dir.physical, dir.logical, dir.files, dir.reclaimable),
        (192 * KIB, 192 * KIB, 2, None)
    );
    assert_eq!(dir.newest, measure(&b, false, &GO).unwrap().newest);
    assert!(dir.newest > one.newest && dir.key.is_some());
    assert_eq!(
        measure(&fx.join("não existe"), false, &GO)
            .unwrap_err()
            .kind(),
        ErrorKind::NotFound
    );
}

/// A listagem de uma pasta guarda o tamanho de quando o arquivo foi mexido por aquele nome.
#[test]
fn hard_link_that_grew_through_another_name() {
    use std::io::Write;
    let fx = Fixture::new();
    let a = fx.file("a/x.bin", 64);
    fs::create_dir(fx.join("b")).unwrap();
    fs::hard_link(&a, fx.join("b/x.bin")).unwrap();
    let mut f = fs::File::options().append(true).open(&a).unwrap();
    f.write_all(&vec![b'x'; 1 << 20]).unwrap();
    drop(f);
    let m = measure(&fx.join("b"), true, &GO).unwrap();
    assert_eq!((m.physical, m.logical), (1088 * KIB, 1088 * KIB));
}

#[test]
fn a_move_and_an_unreadable_folder_show_in_the_measure() {
    let fx = Fixture::new();
    fx.file("x/negada/a.bin", 64);
    let before = measure(&fx.join("x"), false, &GO).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(50));
    fs::rename(fx.join("x"), fx.join("y")).unwrap();
    let after = measure(&fx.join("y"), false, &GO).unwrap();
    assert!(after.changed > before.changed && after.newest == before.newest);
    let denied = fx.join("y/negada");
    let who = Path::new("*S-1-1-0");
    run(
        "icacls",
        &[],
        &[&denied, Path::new("/deny"), Path::new("*S-1-1-0:(RD)")],
    );
    let m = measure(&fx.join("y"), false, &GO);
    run("icacls", &[], &[&denied, Path::new("/remove:d"), who]);
    assert_eq!((before.unread, m.unwrap().unread), (0, 1));
}

/// CompactOS: a listagem diz 0 bytes.
#[test]
fn compact_os_files_have_their_real_size() {
    let fx = Fixture::new();
    let mut n = 1u32;
    let noise: Vec<u8> = std::iter::repeat_with(|| {
        n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (n >> 24) as u8 & 0x0F // metade dos bits: comprime, mas não some
    })
    .take(1 << 20)
    .collect();
    let f = fx.join("programa.bin");
    fs::write(&f, noise).unwrap();
    run("compact", &["/c", "/exe:lzx", "/q"], &[&f]);
    let (file, dir) = (
        measure(&f, true, &GO).unwrap(),
        measure(&fx, true, &GO).unwrap(),
    );
    assert!((256 * KIB..900 * KIB).contains(&file.physical), "{file:?}");
    assert_eq!(
        (dir.physical, dir.reclaimable),
        (file.physical, file.reclaimable)
    );
}

#[test]
fn unreadable_folder_is_counted() {
    let fx = Fixture::new();
    fx.file("negada/a.bin", 64);
    fx.file("b.bin", 64);
    let denied = fx.join("negada");
    run(
        "icacls",
        &[],
        &[&denied, Path::new("/deny"), Path::new("*S-1-1-0:(RD)")],
    );
    let t = walk_tree(&fx, &GO, &Stats::default());
    let alone = walk_tree(&denied, &GO, &Stats::default());
    run(
        "icacls",
        &[],
        &[&denied, Path::new("/remove:d"), Path::new("*S-1-1-0")],
    );
    let t = t.unwrap();
    assert_eq!((t.unread, t.folders[0].physical), (1, 64 * KIB));
    assert_eq!(alone.unwrap_err().kind(), ErrorKind::PermissionDenied);
}

#[test]
fn cancelled_scan_is_not_a_result() {
    let fx = Fixture::new();
    fx.file("a.bin", 64);
    let stop = AtomicBool::new(true);
    assert_eq!(
        walk_tree(&fx, &stop, &Stats::default()).unwrap_err().kind(),
        ErrorKind::Interrupted
    );
    assert_eq!(
        measure(&fx, true, &stop).unwrap_err().kind(),
        ErrorKind::Interrupted
    );
}
