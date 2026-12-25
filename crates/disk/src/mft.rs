//! Leitor da $MFT. `parse` e `Volume` são puros e testados com registros montados à mão; só `read_volume` exige administrador.
use crate::nt;
use crate::tree::{BigFile, Folder, Raw};
use crate::walk::Stats;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::ptr::null_mut;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use windows_sys::Win32::Foundation::GENERIC_READ;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::*;

const STANDARD_INFORMATION: u32 = 0x10;
const FILE_NAME: u32 = 0x30;
const DATA: u32 = 0x80;
const REPARSE_POINT: u32 = 0xC0;
const SECTOR: usize = 512; // o passo da correção é 512 mesmo em discos 4Kn
const ROOT: usize = 5;
const BAD_CLUSTERS: usize = 8;
const NAMED_FROM: u64 = 1 << 20; // arquivos menores ficam sem nome: são milhões

fn number(reference: u64) -> usize {
    (reference & 0xFFFF_FFFF_FFFF) as usize
}
fn sequence(reference: u64) -> u16 {
    (reference >> 48) as u16
}

#[derive(Debug, Default, PartialEq)]
pub struct Rec {
    pub seq: u16,
    pub dir: bool,
    pub base: u64, // 0 no registro principal; senão, o arquivo que esta extensão completa
    pub attrs: u32,
    pub mtime: i64,
    pub tag: u32,
    pub size: u64,                     // $DATA sem nome, lógico
    pub alloc: u64, // todo atributo fora do registro: dados, fluxos alternativos, índice de pasta
    pub links: Vec<(u64, Box<[u16]>)>, // (referência ao pai, nome), sem os apelidos DOS
}

#[derive(Debug, PartialEq)]
pub struct Torn; // lido entre duas gravações de setor: ler de novo

fn le<const N: usize>(b: &[u8], at: usize) -> Option<[u8; N]> {
    b.get(at..)?.first_chunk().copied()
}
fn u16a(b: &[u8], at: usize) -> Option<u16> {
    le(b, at).map(u16::from_le_bytes)
}
fn u32a(b: &[u8], at: usize) -> Option<u32> {
    le(b, at).map(u32::from_le_bytes)
}
fn u64a(b: &[u8], at: usize) -> Option<u64> {
    le(b, at).map(u64::from_le_bytes)
}

/// `Ok(None)`: livre, nunca usado ou não é um registro.
pub fn parse(rec: &mut [u8]) -> Result<Option<Rec>, Torn> {
    let head = |r: &[u8]| Some((u16a(r, 4)? as usize, u16a(r, 6)? as usize, u16a(r, 0x16)?));
    let Some((usa, count, flags)) = head(rec) else {
        return Ok(None);
    };
    if !rec.starts_with(b"FILE") || flags & 1 == 0 {
        return Ok(None);
    }
    if count != rec.len() / SECTOR + 1 || usa + 2 * count > rec.len() {
        return Ok(None);
    }
    for i in 1..count {
        let end = i * SECTOR;
        if rec[end - 2..end] != rec[usa..usa + 2] {
            return Err(Torn);
        }
        rec.copy_within(usa + 2 * i..usa + 2 * i + 2, end - 2);
    }
    Ok(attributes(rec, flags))
}

fn attributes(rec: &[u8], flags: u16) -> Option<Rec> {
    let mut out = Rec {
        seq: u16a(rec, 0x10)?,
        dir: flags & 2 != 0,
        base: u64a(rec, 0x20)?,
        ..Default::default()
    };
    let rec = &rec[..rec.len().min(u32a(rec, 0x18)? as usize)];
    let mut at = u16a(rec, 0x14)? as usize;
    let mut has_data = false;
    while let (Some(kind), Some(len)) = (u32a(rec, at), u32a(rec, at + 4)) {
        if kind == u32::MAX || len < 0x18 {
            break;
        }
        let Some(a) = rec.get(at..at + len as usize) else {
            break;
        };
        at += a.len();
        one_attribute(kind, a, &mut out, &mut has_data); // atributo malformado fica de fora, sem derrubar o resto
    }
    if !out.dir && has_data && out.alloc < NAMED_FROM {
        for l in &mut out.links {
            l.1 = Box::default();
        }
    }
    Some(out)
}

fn one_attribute(kind: u32, a: &[u8], out: &mut Rec, has_data: &mut bool) -> Option<()> {
    let unnamed_data = kind == DATA && a[9] == 0;
    if a[8] != 0 {
        // Fora do registro. Um atributo pode se dividir em vários registros; só o pedaço do VCN 0 traz os tamanhos.
        if u64a(a, 0x10)? != 0 {
            return None;
        }
        let squeezed = u16a(a, 0x0C)? & 0x8001 != 0; // comprimido ou esparso: 0x28 conta os buracos, 0x40 não
        out.alloc += if squeezed {
            u64a(a, 0x40)?
        } else {
            u64a(a, 0x28)?
        };
        if unnamed_data {
            out.size = u64a(a, 0x30)?;
            *has_data = true;
        }
        return Some(());
    }
    let from = u16a(a, 0x14)? as usize;
    let v = a.get(from..from.checked_add(u32a(a, 0x10)? as usize)?)?;
    match kind {
        STANDARD_INFORMATION => (out.mtime, out.attrs) = (u64a(v, 8)? as i64, u32a(v, 0x20)?),
        FILE_NAME if *v.get(0x41)? != 2 => {
            let name = v.get(0x42..0x42 + 2 * v[0x40] as usize)?;
            out.links.reserve_exact(1); // o primeiro push reservaria lugar para quatro
            out.links.push((
                u64a(v, 0)?,
                name.as_chunks()
                    .0
                    .iter()
                    .map(|&c| u16::from_le_bytes(c))
                    .collect(),
            ));
        }
        REPARSE_POINT => out.tag = u32a(v, 0)?,
        DATA if unnamed_data => (out.size, *has_data) = (v.len() as u64, true), // mora no registro: 0 clusters
        _ => {}
    }
    Some(())
}

pub struct Volume {
    pub recs: Vec<Option<Rec>>,
    pub torn: usize,
}

impl Volume {
    /// Junta as extensões ao registro principal, só se ele ainda for a mesma encarnação (sequência).
    pub fn new(recs: Vec<Option<Rec>>, torn: usize) -> Self {
        let mut v = Self { recs, torn };
        for i in 0..v.recs.len() {
            if v.recs[i].as_ref().is_none_or(|r| r.base == 0) {
                continue;
            }
            let x = v.recs[i].take().unwrap();
            let Some(Some(b)) = v.recs.get_mut(number(x.base)) else {
                continue;
            };
            if b.seq != sequence(x.base) || b.base != 0 {
                continue;
            }
            b.alloc += x.alloc;
            b.size = b.size.max(x.size);
            if x.tag != 0 {
                b.tag = x.tag;
            }
            b.links.extend(x.links);
        }
        v
    }

    fn parent_ok(&self, r: u64) -> bool {
        matches!(self.recs.get(number(r)), Some(Some(p)) if p.dir && p.base == 0 && p.seq == sequence(r))
    }

    /// Pasta em que está um dos nomes de `n`. `None` = órfão: o pai sumiu ou foi reaproveitado entre duas leituras.
    fn parent(&self, n: usize) -> Option<usize> {
        self.recs[n]
            .as_ref()?
            .links
            .first()
            .filter(|l| self.parent_ok(l.0))
            .map(|l| number(l.0))
    }

    /// Pastas e arquivos como a varredura comum entrega. Um arquivo com vários nomes ocupa espaço só no primeiro.
    pub(crate) fn raw(&self) -> Raw {
        const NEW: u32 = u32::MAX;
        const ORPHAN: u32 = u32::MAX - 1;
        let mut raw = Raw {
            folders: vec![Folder::new(None, &[])],
            big: vec![],
            unread: self.torn as u64,
        };
        let mut ids = vec![NEW; self.recs.len()];
        if let Some(root) = ids.get_mut(ROOT) {
            *root = 0;
        }
        let mut trail = vec![];
        for (n, r) in self.recs.iter().enumerate() {
            let Some(r) = r else { continue };
            let link = r.attrs & FILE_ATTRIBUTE_REPARSE_POINT != 0 && nt::is_name_surrogate(r.tag);
            if !r.dir || r.base != 0 || link {
                continue;
            }
            let mut at = n;
            let mut up = loop {
                if ids[at] != NEW {
                    break ids[at];
                }
                ids[at] = ORPHAN; // também corta um ciclo
                trail.push(at);
                match self.parent(at) {
                    Some(p) => at = p,
                    None => break ORPHAN,
                }
            };
            while let Some(t) = trail.pop() {
                let Some(name) = self.recs[t].as_ref().and_then(|r| r.links.first()) else {
                    continue;
                };
                if up != ORPHAN {
                    ids[t] = raw.folders.len() as u32;
                    raw.folders.push(Folder::new(Some(up), &name.1));
                    up = ids[t];
                }
            }
        }
        for (n, r) in self.recs.iter().enumerate() {
            let Some(r) = r else { continue };
            if r.dir {
                if ids[n] < ORPHAN {
                    raw.folders[ids[n] as usize].physical += r.alloc; // o índice da própria pasta
                }
                continue;
            }
            // $BadClus tem um fluxo do tamanho do volume inteiro que não ocupa nada.
            let mut alloc = if n == BAD_CLUSTERS { 0 } else { r.alloc };
            for l in &r.links {
                let Some(&id) = ids
                    .get(number(l.0))
                    .filter(|&&id| id < ORPHAN && self.parent_ok(l.0))
                else {
                    continue;
                };
                let f = &mut raw.folders[id as usize];
                f.files += 1;
                f.logical = f.logical.saturating_add(r.size);
                f.physical = f.physical.saturating_add(alloc);
                if !l.1.is_empty() {
                    BigFile::keep(&mut raw.big, id, &l.1, alloc, r.size);
                }
                alloc = 0;
            }
        }
        raw
    }
}

fn ioctl<I, O: ?Sized>(f: &File, code: u32, input: Option<&I>, out: &mut O) -> io::Result<usize> {
    let (mut got, len) = (0, size_of_val(out) as u32);
    let (ip, il) = input.map_or((null_mut(), 0), |i| {
        ((&raw const *i).cast_mut().cast(), size_of::<I>() as u32)
    });
    // SAFETY: as duas áreas valem pelos tamanhos passados.
    let ok = unsafe {
        DeviceIoControl(
            f.as_raw_handle(),
            code,
            ip,
            il,
            (&raw mut *out).cast(),
            len,
            &mut got,
            null_mut(),
        )
    };
    if ok == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(got as usize)
    }
}

/// Não exige administrador (vai pelo handle da pasta raiz). Falha se o volume não é NTFS.
pub fn volume_data(drive: char) -> io::Result<NTFS_VOLUME_DATA_BUFFER> {
    let f = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(format!(r"{drive}:\"))?;
    let mut d = NTFS_VOLUME_DATA_BUFFER::default();
    ioctl(&f, FSCTL_GET_NTFS_VOLUME_DATA, None::<&()>, &mut d)?;
    Ok(d)
}

/// `(posição na $MFT, posição no volume, tamanho)`, das palavras de um RETRIEVAL_POINTERS_BUFFER.
fn reads(words: &[u64], cluster: u64, valid: u64, chunk: u64) -> Option<Vec<(u64, u64, usize)>> {
    let (&[count, start], ext) = words.split_first_chunk::<2>()?;
    if start != 0 {
        return None;
    }
    let (mut out, mut vcn) = (vec![], 0u64);
    for &[next, lcn] in ext.as_chunks::<2>().0.get(..count as u32 as usize)? {
        let (mut at, end) = (
            vcn.checked_mul(cluster)?,
            next.checked_mul(cluster)?
                .min(valid.next_multiple_of(cluster)),
        );
        let disk = i64::try_from(lcn).ok()? as u64 * cluster; // -1 = buraco, que não existe na $MFT
        while at < end {
            let n = chunk.min(end - at);
            out.push((at, disk + (at - vcn * cluster), n as usize));
            at += n;
        }
        vcn = next;
    }
    (vcn * cluster >= valid).then_some(out)
}

/// Só administrador e só NTFS: ReFS (Dev Drive) e FAT falham na primeira consulta.
pub fn read_volume(drive: char, cancel: &AtomicBool, stats: &Stats) -> io::Result<Volume> {
    let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidData, m.to_owned());
    let dev = format!(r"\\.\{drive}:");
    let open = || {
        OpenOptions::new()
            .access_mode(GENERIC_READ)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_NO_BUFFERING)
            .open(&dev)
    };
    let mut d = NTFS_VOLUME_DATA_BUFFER::default();
    ioctl(&open()?, FSCTL_GET_NTFS_VOLUME_DATA, None::<&()>, &mut d)?;
    let (cluster, size, valid) = (
        d.BytesPerCluster as u64,
        d.BytesPerFileRecordSegment as usize,
        d.MftValidDataLength as u64,
    );
    const CHUNK: usize = 4 << 20;
    if !matches!(size, 1024 | 4096) || cluster == 0 || !(CHUNK as u64).is_multiple_of(cluster) {
        return Err(bad("NTFS geometry"));
    }

    let mft = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS)
        .open(format!(r"{dev}\$MFT"))?;
    let mut words = vec![0u64; 1 << 17];
    let got = ioctl(
        &mft,
        FSCTL_GET_RETRIEVAL_POINTERS,
        Some(&0i64),
        &mut words[..],
    )?;
    let plan = reads(&words[..got / 8], cluster, valid, CHUNK as u64)
        .ok_or_else(|| bad("$MFT extents"))?;

    let count = valid as usize / size;
    let (next, torn) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let recs: Mutex<Vec<Option<Rec>>> = Mutex::new((0..count).map(|_| None).collect());
    std::thread::scope(|s| {
        let hs: Vec<_> = (0..4)
            .map(|_| {
                s.spawn(|| -> io::Result<()> {
                    let f = open()?;
                    let mut raw = vec![0u8; CHUNK + 4096]; // leitura sem cache exige área alinhada ao setor
                    let skip = raw.as_ptr().align_offset(4096);
                    let raw = &mut raw[skip..skip + CHUNK];
                    while let Some(&(at, disk, len)) = plan.get(next.fetch_add(1, Relaxed)) {
                        if cancel.load(Relaxed) {
                            return Err(io::ErrorKind::Interrupted.into());
                        }
                        let first = at as usize / size;
                        let mut batch = vec![];
                        for attempt in 0..3 {
                            let buf = &mut raw[..len];
                            if f.seek_read(buf, disk)? != len {
                                return Err(io::ErrorKind::UnexpectedEof.into());
                            }
                            batch.clear();
                            let mut bad = 0;
                            for (i, r) in buf.chunks_exact_mut(size).enumerate() {
                                match parse(r) {
                                    Ok(Some(r)) => batch.push((first + i, r)),
                                    Ok(None) => {}
                                    Err(Torn) => bad += 1,
                                }
                            }
                            if bad == 0 {
                                break;
                            }
                            if attempt == 2 {
                                torn.fetch_add(bad, Relaxed);
                            }
                        }
                        for (_, r) in batch.iter().filter(|b| b.1.base == 0) {
                            if r.dir { &stats.dirs } else { &stats.files }.fetch_add(1, Relaxed);
                        }
                        stats
                            .alloc
                            .fetch_add(batch.iter().map(|b| b.1.alloc).sum(), Relaxed);
                        let mut all = recs.lock().unwrap();
                        for (n, r) in batch {
                            if n < count {
                                all[n] = Some(r);
                            }
                        }
                        drop(all);
                    }
                    Ok(())
                })
            })
            .collect();
        hs.into_iter().try_for_each(|h| h.join().unwrap())
    })?;
    Ok(Volume::new(recs.into_inner().unwrap(), torn.into_inner()))
}

#[cfg(test)]
mod tests;
