//! Formato entre o ajudante elevado e a tela. Linhas em little-endian, cada uma aberta por um byte de tipo:
//! `PROGRESS` a qualquer hora, depois pastas (pai sempre antes do filho), arquivos grandes e `END`.
//! Sem `END`, a varredura falhou no meio. Nada que chega é aceito sem conferir índice e tamanho.
use crate::tree::{BIG_MAX, BigFile, Folder, Raw};
use crate::walk::Stats;
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

const PROGRESS: u8 = 1; // pastas u64, arquivos u64, bytes u64
const FOLDER: u8 = 2; // pai u32 (MAX = raiz), físico u64, lógico u64, arquivos u64, nome
const BIG: u8 = 3; // pasta u32, físico u64, lógico u64, nome
const END: u8 = 4; // ilegíveis u64, nº de pastas u32, nº de arquivos grandes u32
const FAILED: u8 = 5; // código de erro do Windows, i32
/// Nome = tamanho u16 + UTF-8. No NTFS são 255 unidades UTF-16, no máximo 765 bytes.
const NAME_MAX: usize = 765;
/// Teto de memória para uma sequência sem fim: perto de 2 GB.
const FOLDERS_MAX: usize = 16 << 20;

pub(crate) fn progress(w: &mut impl Write, st: &Stats) -> io::Result<()> {
    w.write_all(&[PROGRESS])?;
    [&st.dirs, &st.files, &st.alloc]
        .iter()
        .try_for_each(|c| w.write_all(&c.load(Relaxed).to_le_bytes()))
}

pub(crate) fn result(w: &mut impl Write, r: &io::Result<Raw>) -> io::Result<()> {
    let raw = match r {
        Ok(raw) => raw,
        Err(e) => {
            w.write_all(&[FAILED])?;
            return w.write_all(&e.raw_os_error().unwrap_or(0).to_le_bytes());
        }
    };
    for f in &raw.folders {
        w.write_all(&[FOLDER])?;
        w.write_all(&f.parent.unwrap_or(u32::MAX).to_le_bytes())?;
        [f.physical, f.logical, f.files]
            .iter()
            .try_for_each(|n| w.write_all(&n.to_le_bytes()))?;
        name(w, &f.name)?;
    }
    for b in &raw.big {
        w.write_all(&[BIG])?;
        w.write_all(&b.folder.to_le_bytes())?;
        [b.physical, b.logical]
            .iter()
            .try_for_each(|n| w.write_all(&n.to_le_bytes()))?;
        name(w, &b.name)?;
    }
    w.write_all(&[END])?;
    w.write_all(&raw.unread.to_le_bytes())?;
    w.write_all(&(raw.folders.len() as u32).to_le_bytes())?;
    w.write_all(&(raw.big.len() as u32).to_le_bytes())
}
fn name(w: &mut impl Write, s: &str) -> io::Result<()> {
    w.write_all(&(s.len() as u16).to_le_bytes())?;
    w.write_all(s.as_bytes())
}

fn bad() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "resposta inválida do ajudante")
}
fn get<const N: usize>(r: &mut impl Read) -> io::Result<[u8; N]> {
    let mut b = [0; N];
    r.read_exact(&mut b).map(|()| b)
}
fn num(r: &mut impl Read) -> io::Result<u64> {
    get(r).map(u64::from_le_bytes)
}
fn index(r: &mut impl Read) -> io::Result<u32> {
    get(r).map(u32::from_le_bytes)
}
fn text(r: &mut impl Read) -> io::Result<Box<str>> {
    let n = u16::from_le_bytes(get(r)?) as usize;
    let mut b = [0; NAME_MAX];
    let b = b.get_mut(..n).ok_or_else(bad)?;
    r.read_exact(b)?;
    let s = str::from_utf8(b).map_err(|_| bad())?;
    // Um nome de verdade não tem estes; em `Tree::path`, "C:" ou "\x" trocaria o caminho inteiro.
    Ok(s.replace(['\\', '/', ':'], "\u{FFFD}").into())
}

/// Bloqueia até `END`. O ajudante manda progresso várias vezes por segundo, então `cancel` é visto logo;
/// ao soltar `r` o ajudante perde o destino e encerra sozinho.
pub(crate) fn read(r: &mut impl Read, st: &Stats, cancel: &AtomicBool) -> io::Result<Raw> {
    let mut raw = Raw::default();
    while !cancel.load(Relaxed) {
        let [kind] = get(r)?;
        match kind {
            PROGRESS => {
                for c in [&st.dirs, &st.files, &st.alloc] as [&AtomicU64; 3] {
                    c.store(num(r)?, Relaxed);
                }
            }
            FOLDER => {
                let (up, here) = (index(r)?, raw.folders.len());
                let parent = (up != u32::MAX).then_some(up);
                // Só a raiz não tem pai, e o pai já chegou: não existe ciclo nem índice para fora.
                if here >= FOLDERS_MAX
                    || parent.is_none() != (here == 0)
                    || parent.is_some_and(|p| p as usize >= here)
                {
                    return Err(bad());
                }
                let (physical, logical, files) = (num(r)?, num(r)?, num(r)?);
                raw.folders.push(Folder {
                    parent,
                    name: text(r)?,
                    physical,
                    logical,
                    files,
                    children: vec![],
                });
            }
            BIG => {
                let folder = index(r)?;
                if raw.big.len() >= 2 * BIG_MAX || folder as usize >= raw.folders.len() {
                    return Err(bad());
                }
                let (physical, logical) = (num(r)?, num(r)?);
                raw.big.push(BigFile {
                    folder,
                    name: text(r)?,
                    physical,
                    logical,
                });
            }
            END => {
                raw.unread = num(r)?;
                let whole =
                    (index(r)? as usize, index(r)? as usize) == (raw.folders.len(), raw.big.len());
                return if whole && !raw.folders.is_empty() {
                    Ok(raw)
                } else {
                    Err(bad())
                };
            }
            FAILED => {
                return Err(match i32::from_le_bytes(get(r)?) {
                    0 => bad(),
                    code => io::Error::from_raw_os_error(code),
                });
            }
            _ => return Err(bad()),
        }
    }
    Err(io::ErrorKind::Interrupted.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::Mode;

    fn sample() -> Raw {
        let folder = |parent, name: &str, n| Folder {
            parent,
            name: name.into(),
            physical: n,
            logical: n + 1,
            files: 2,
            children: vec![],
        };
        let big = BigFile {
            folder: 2,
            name: "módulo 😀.bin".into(),
            physical: 5 << 20,
            logical: 6 << 20,
        };
        Raw {
            folders: vec![
                folder(None, "", 1),
                folder(Some(0), "Área", 10),
                folder(Some(1), "x", 100),
                folder(Some(0), "y", 500),
            ],
            big: vec![big],
            unread: 3,
        }
    }
    fn bytes(raw: Raw) -> Vec<u8> {
        let (mut v, st) = (vec![], Stats::default());
        st.files.store(77, Relaxed);
        progress(&mut v, &st).unwrap();
        result(&mut v, &Ok(raw)).unwrap();
        v
    }
    fn decode(mut b: &[u8]) -> io::Result<Raw> {
        read(&mut b, &Stats::default(), &AtomicBool::new(false))
    }

    #[test]
    fn round_trip_and_progress() {
        let st = Stats::default();
        let raw = read(&mut &bytes(sample())[..], &st, &AtomicBool::new(false)).unwrap();
        assert_eq!(st.files.load(Relaxed), 77);
        assert_eq!(raw, sample());
        let t = raw.finish("C:\\".into(), Mode::Mft);
        assert_eq!((t.folders[0].physical, t.folders[0].files), (611, 8));
        assert_eq!(t.folders[0].children, [3, 1]);
        assert_eq!(t.path(2), std::path::Path::new(r"C:\Área\x"));
    }

    #[test]
    fn a_cut_stream_is_an_error() {
        let b = bytes(sample());
        for n in 0..b.len() {
            assert!(decode(&b[..n]).is_err(), "cortado em {n}");
        }
    }

    /// Nenhum byte trocado causa pânico, e o que ainda for aceito continua sendo uma árvore válida.
    #[test]
    fn a_corrupted_stream_never_panics() {
        let good = bytes(sample());
        for at in 0..good.len() {
            for x in 0..=255 {
                let mut b = good.clone();
                b[at] = x;
                if let Ok(raw) = decode(&b) {
                    let t = raw.finish("C:\\".into(), Mode::Mft);
                    for i in 0..t.folders.len() {
                        assert!(t.path(i as u32).starts_with("C:\\"));
                    }
                }
            }
        }
    }

    #[test]
    fn hostile_values_are_refused() {
        let row = |kind: u8, up: u32, name_len: u16| {
            let mut v = vec![kind];
            v.extend(up.to_le_bytes());
            v.extend([0; 24]);
            v.extend(name_len.to_le_bytes());
            v.extend([b'a'; 2000]);
            v
        };
        let refused =
            |b: &[u8]| assert_eq!(decode(b).unwrap_err().kind(), io::ErrorKind::InvalidData);
        refused(&row(FOLDER, u32::MAX, u16::MAX)); // nome maior que o limite
        refused(&row(FOLDER, 0, 1)); // primeira pasta com pai: ela mesma
        refused(&row(BIG, 0, 1)); // arquivo antes de qualquer pasta
        refused(&row(99, 0, 1));
        refused(&bytes(Raw::default())); // terminou sem nem a raiz
        let mut two_roots = sample();
        two_roots.folders[2].parent = None;
        refused(&bytes(two_roots));
        let mut forward = sample();
        forward.folders[1].parent = Some(2);
        refused(&bytes(forward));
        let mut huge = sample();
        huge.folders.iter_mut().for_each(|f| f.physical = u64::MAX);
        assert_eq!(
            decode(&bytes(huge))
                .unwrap()
                .finish("C:\\".into(), Mode::Mft)
                .folders[0]
                .physical,
            u64::MAX
        );
        let mut absolute = sample();
        absolute.folders[1].name = r"D:\Windows".into();
        let t = decode(&bytes(absolute))
            .unwrap()
            .finish("C:\\".into(), Mode::Mft);
        assert!(t.path(1).starts_with("C:\\"));
    }

    #[test]
    fn errors_and_cancel() {
        let mut v = vec![];
        result(&mut v, &Err(io::Error::from_raw_os_error(5))).unwrap();
        assert_eq!(decode(&v).unwrap_err().raw_os_error(), Some(5));
        let r = read(
            &mut &bytes(sample())[..],
            &Stats::default(),
            &AtomicBool::new(true),
        );
        assert_eq!(r.unwrap_err().kind(), io::ErrorKind::Interrupted);
    }
}
