use super::*;
use crate::tree::Mode;

/// Monta um registro como o NTFS grava, com a correção de setor aplicada.
struct B {
    flags: u16,
    seq: u16,
    base: u64,
    attrs: Vec<u8>,
}
impl B {
    fn new(dir: bool, seq: u16) -> Self {
        B {
            flags: 1 | (dir as u16) << 1,
            seq,
            base: 0,
            attrs: vec![],
        }
    }
    fn ext(base: u64) -> Self {
        B {
            base,
            ..Self::new(false, 1)
        }
    }
    fn resident(mut self, kind: u32, stream: &str, v: &[u8]) -> Self {
        let n: Vec<u8> = stream.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let from = (0x18 + n.len()).next_multiple_of(8);
        let mut a = vec![0u8; (from + v.len()).next_multiple_of(8)];
        let len = a.len() as u32;
        a[0..4].copy_from_slice(&kind.to_le_bytes());
        a[4..8].copy_from_slice(&len.to_le_bytes());
        a[9] = (n.len() / 2) as u8;
        a[0x0A] = 0x18;
        a[0x10..0x14].copy_from_slice(&(v.len() as u32).to_le_bytes());
        a[0x14..0x16].copy_from_slice(&(from as u16).to_le_bytes());
        a[0x18..0x18 + n.len()].copy_from_slice(&n);
        a[from..from + v.len()].copy_from_slice(v);
        self.attrs.extend(a);
        self
    }
    fn name(self, parent: u64, name: &str, ns: u8) -> Self {
        let u: Vec<u16> = name.encode_utf16().collect();
        let mut v = vec![0u8; 0x42];
        v[..8].copy_from_slice(&parent.to_le_bytes());
        v[0x40] = u.len() as u8;
        v[0x41] = ns;
        v.extend(u.iter().flat_map(|c| c.to_le_bytes()));
        self.resident(FILE_NAME, "", &v)
    }
    fn big(mut self, kind: u32, vcn: u64, flags: u16, alloc: u64, size: u64, on_disk: u64) -> Self {
        let mut a = vec![0u8; 0x50];
        a[0..4].copy_from_slice(&kind.to_le_bytes());
        a[4..8].copy_from_slice(&0x50u32.to_le_bytes());
        a[8] = 1;
        a[0x0C..0x0E].copy_from_slice(&flags.to_le_bytes());
        for (at, v) in [(0x10, vcn), (0x28, alloc), (0x30, size), (0x40, on_disk)] {
            a[at..at + 8].copy_from_slice(&v.to_le_bytes());
        }
        self.attrs.extend(a);
        self
    }
    fn build(self) -> Vec<u8> {
        let mut r = vec![0u8; 1024];
        r[..4].copy_from_slice(b"FILE");
        let first = 0x38;
        let used = first + self.attrs.len() + 4;
        for (at, v) in [
            (4, 0x30u16),
            (6, 3),
            (0x10, self.seq),
            (0x14, first as u16),
            (0x16, self.flags),
        ] {
            r[at..at + 2].copy_from_slice(&v.to_le_bytes());
        }
        r[0x18..0x1C].copy_from_slice(&(used as u32).to_le_bytes());
        r[0x20..0x28].copy_from_slice(&self.base.to_le_bytes());
        r[first..used - 4].copy_from_slice(&self.attrs);
        r[used - 4..used].copy_from_slice(&u32::MAX.to_le_bytes());
        r[0x30..0x32].copy_from_slice(&[0xAB, 0xCD]);
        for i in 1..3 {
            let e = i * 512;
            r.copy_within(e - 2..e, 0x30 + 2 * i);
            r[e - 2..e].copy_from_slice(&[0xAB, 0xCD]);
        }
        r
    }
    fn rec(self) -> Rec {
        parse(&mut self.build()).unwrap().unwrap()
    }
}
fn re(n: u64, seq: u16) -> u64 {
    n | (seq as u64) << 48
}
#[test]
fn fixups_are_undone_and_torn_records_told_apart() {
    // Um valor que atravessa o fim do primeiro setor: 0x1FE..0x200 tem de voltar como foi escrito.
    let long = vec![0x5A; 600];
    let raw = B::new(false, 1).resident(DATA, "", &long).build();
    assert_eq!(raw[510..512], [0xAB, 0xCD]);
    let mut fixed = raw.clone();
    assert_eq!(parse(&mut fixed).unwrap().unwrap().size, 600);
    assert_eq!(fixed[510..512], [0x5A, 0x5A]);
    let mut torn = raw.clone();
    torn[1023] ^= 1;
    assert_eq!(parse(&mut torn), Err(Torn));
    let mut free = raw;
    free[0x16] = 0;
    assert_eq!(parse(&mut free), Ok(None));
    assert_eq!(parse(&mut [0; 1024]), Ok(None));
}

#[test]
fn sizes() {
    let r = B::new(false, 1).resident(DATA, "", b"tiny").rec();
    assert_eq!((r.size, r.alloc), (4, 0)); // dentro do registro: nenhum cluster
    let r = B::new(false, 1).big(DATA, 0, 0, 8192, 5000, 0).rec();
    assert_eq!((r.size, r.alloc), (5000, 8192));
    let r = B::new(false, 1)
        .big(DATA, 0, 0x8000, 1 << 30, 1 << 30, 65536)
        .rec();
    assert_eq!((r.size, r.alloc), (1 << 30, 65536)); // esparso: buraco não ocupa
    let r = B::new(false, 1)
        .big(DATA, 0, 0x8000, 1 << 20, 1 << 20, 0)
        .resident(DATA, "Zone.Identifier", b"x")
        .rec();
    assert_eq!((r.size, r.alloc), (1 << 20, 0)); // um fluxo com nome nunca troca o tamanho
    let r = B::new(false, 1).big(DATA, 99, 0, 777, 777, 0).rec();
    assert_eq!((r.size, r.alloc), (0, 0)); // pedaço posterior: os tamanhos dali não valem
}

#[test]
fn dos_names_are_dropped_and_extension_records_merge() {
    let big = 8 << 20;
    let mut v: Vec<Option<Rec>> = (0..40).map(|_| None).collect();
    v[5] = Some(B::new(true, 5).name(re(5, 5), ".", 3).rec());
    v[20] = Some(
        B::new(true, 2)
            .name(re(5, 5), "proj", 1)
            .big(0xA0, 0, 0, 4096, 4096, 0)
            .rec(),
    );
    v[21] = Some(B::new(true, 1).name(re(5, 5), "store", 1).rec());
    // O principal tem os nomes; o $DATA está numa extensão.
    v[30] = Some(
        B::new(false, 7)
            .name(re(20, 2), "a-long-name.bin", 1)
            .name(re(20, 2), "A-LONG~1.BIN", 2)
            .rec(),
    );
    v[31] = Some(B::ext(re(30, 7)).big(DATA, 0, 0, big, big, 0).rec());
    v[32] = Some(B::ext(re(30, 6)).big(DATA, 0, 0, 999, 999, 0).rec()); // encarnação antiga
    // Hard link: um nome em proj, outro em store.
    v[33] = Some(
        B::new(false, 1)
            .name(re(20, 2), "x", 1)
            .name(re(21, 1), "x", 1)
            .big(DATA, 0, 0, 4096, 10, 0)
            .rec(),
    );
    // Referência ao pai com sequência que não bate mais: órfão.
    v[34] = Some(
        B::new(false, 1)
            .name(re(20, 1), "ghost", 1)
            .big(DATA, 0, 0, big, big, 0)
            .rec(),
    );
    // Um ciclo de pastas não prende a leitura, e uma junction não vira pasta.
    v[35] = Some(B::new(true, 1).name(re(36, 1), "a", 1).rec());
    v[36] = Some(B::new(true, 1).name(re(35, 1), "b", 1).rec());
    let mut junction = B::new(true, 1)
        .name(re(5, 5), "atalho", 1)
        .resident(REPARSE_POINT, "", &0xA000_0003u32.to_le_bytes())
        .rec();
    junction.attrs = FILE_ATTRIBUTE_REPARSE_POINT;
    v[37] = Some(junction);
    v[8] = Some(
        B::new(false, 8)
            .name(re(5, 5), "$BadClus", 3)
            .big(DATA, 0, 0, 1 << 40, 1 << 40, 0)
            .rec(),
    );
    // Filha com número menor que o da mãe.
    v[19] = Some(B::new(true, 1).name(re(21, 1), "dentro", 1).rec());
    let v = Volume::new(v, 2);
    assert_eq!(v.recs[30].as_ref().unwrap().links.len(), 1);
    assert_eq!(v.recs[30].as_ref().unwrap().alloc, big);

    let t = v.raw().finish("C:\\".into(), Mode::Mft);
    let folder = |p: &str| {
        let f = (0..t.folders.len())
            .find(|&i| t.path(i as u32) == std::path::Path::new(p))
            .unwrap();
        (
            t.folders[f].physical,
            t.folders[f].logical,
            t.folders[f].files,
        )
    };
    assert_eq!(t.folders.len(), 4);
    assert_eq!(folder(r"C:\proj"), (big + 8192, big + 10, 2)); // dados + o índice dela + o hard link, contado aqui
    assert_eq!(folder(r"C:\store"), (0, 10, 1)); // o segundo nome aparece, mas não ocupa de novo
    assert_eq!(folder(r"C:\store\dentro"), (0, 0, 0));
    assert_eq!(folder(r"C:\"), (big + 8192, big + 20 + (1 << 40), 4));
    assert_eq!(
        (t.big.len(), &*t.big[0].name, t.unread),
        (1, "a-long-name.bin", 2)
    );
}

#[test]
fn no_corrupted_byte_panics() {
    let raw = B::new(false, 1)
        .name(re(5, 5), "abc", 1)
        .big(DATA, 0, 0x8000, 9, 9, 9)
        .resident(REPARSE_POINT, "", &[1; 12])
        .build();
    for at in 0..raw.len() {
        for x in [0u8, 1, 0x7F, 0x80, 0xFF] {
            let mut r = raw.clone();
            r[at] = x;
            let _ = parse(&mut r);
        }
    }
    for n in 0..raw.len() {
        let _ = parse(&mut raw[..n].to_vec());
    }
}

#[test]
fn extents_become_reads() {
    // 2 pedaços: VCN 0..3 no LCN 100, VCN 3..8 no LCN 50; 7,5 clusters válidos
    let w = [2, 0, 3, 100, 8, 50];
    assert_eq!(
        reads(&w, 4096, 30_720, 8192).unwrap(),
        [
            (0, 409_600, 8192),
            (8192, 417_792, 4096),
            (12_288, 204_800, 8192),
            (20_480, 212_992, 8192),
            (28_672, 221_184, 4096)
        ]
    );
    assert_eq!(reads(&[1, 0, 3, 100], 4096, 30_720, 8192), None); // os pedaços não cobrem os dados
}
