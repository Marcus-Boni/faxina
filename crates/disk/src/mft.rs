//! $MFT reader. `parse` and `Volume` are pure and tested with synthetic records; only `read_volume` needs admin.
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;
use windows_sys::Win32::Foundation::GENERIC_READ;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::*;

const STANDARD_INFORMATION: u32 = 0x10;
const FILE_NAME: u32 = 0x30;
const DATA: u32 = 0x80;
const REPARSE_POINT: u32 = 0xC0;
const SECTOR: usize = 512; // the fixup stride is 512 even on 4Kn disks
pub const ROOT: usize = 5;
const NAMED_FROM: u64 = 1 << 20; // files smaller than this keep no name: millions of them

pub fn number(reference: u64) -> usize { (reference & 0xFFFF_FFFF_FFFF) as usize }
fn sequence(reference: u64) -> u16 { (reference >> 48) as u16 }

#[derive(Debug, Default, PartialEq)]
pub struct Rec {
    pub seq: u16,
    pub dir: bool,
    pub base: u64, // 0 for a base record, else the file this extension record belongs to
    pub attrs: u32,
    pub mtime: i64,
    pub tag: u32,
    pub size: u64,  // unnamed $DATA, logical
    pub alloc: u64, // every non-resident attribute: data, alternate streams, directory index
    pub links: Vec<(u64, Box<[u16]>)>, // (parent reference, name), DOS aliases left out
}

#[derive(Debug, PartialEq)]
pub struct Torn; // caught between two sector writes: read it again

fn le<const N: usize>(b: &[u8], at: usize) -> Option<[u8; N]> { b.get(at..)?.first_chunk().copied() }
fn u16a(b: &[u8], at: usize) -> Option<u16> { le(b, at).map(u16::from_le_bytes) }
fn u32a(b: &[u8], at: usize) -> Option<u32> { le(b, at).map(u32::from_le_bytes) }
fn u64a(b: &[u8], at: usize) -> Option<u64> { le(b, at).map(u64::from_le_bytes) }

/// `Ok(None)`: free, never used, or not a record.
pub fn parse(rec: &mut [u8]) -> Result<Option<Rec>, Torn> {
    let head = |r: &[u8]| Some((u16a(r, 4)? as usize, u16a(r, 6)? as usize, u16a(r, 0x16)?));
    let Some((usa, count, flags)) = head(rec) else { return Ok(None) };
    if !rec.starts_with(b"FILE") || flags & 1 == 0 { return Ok(None); }
    if count != rec.len() / SECTOR + 1 || usa + 2 * count > rec.len() { return Ok(None); }
    for i in 1..count {
        let end = i * SECTOR;
        if rec[end - 2..end] != rec[usa..usa + 2] { return Err(Torn); }
        rec.copy_within(usa + 2 * i..usa + 2 * i + 2, end - 2);
    }
    Ok(attributes(rec, flags))
}

fn attributes(rec: &[u8], flags: u16) -> Option<Rec> {
    let mut out = Rec { seq: u16a(rec, 0x10)?, dir: flags & 2 != 0, base: u64a(rec, 0x20)?, ..Default::default() };
    let rec = &rec[..rec.len().min(u32a(rec, 0x18)? as usize)];
    let mut at = u16a(rec, 0x14)? as usize;
    let mut has_data = false;
    while let (Some(kind), Some(len)) = (u32a(rec, at), u32a(rec, at + 4)) {
        if kind == u32::MAX || len < 0x18 { break; }
        let Some(a) = rec.get(at..at + len as usize) else { break };
        at += a.len();
        one_attribute(kind, a, &mut out, &mut has_data); // a malformed attribute is left out, not fatal
    }
    if !out.dir && has_data && out.alloc < NAMED_FROM {
        for l in &mut out.links { l.1 = Box::default(); }
    }
    Some(out)
}

fn one_attribute(kind: u32, a: &[u8], out: &mut Rec, has_data: &mut bool) -> Option<()> {
    let unnamed_data = kind == DATA && a[9] == 0;
    if a[8] != 0 {
        // Non-resident. One attribute can be split over several records; only VCN 0's piece has the sizes.
        if u64a(a, 0x10)? != 0 { return None; }
        let squeezed = u16a(a, 0x0C)? & 0x8001 != 0; // compressed or sparse: 0x28 counts holes, 0x40 does not
        out.alloc += if squeezed { u64a(a, 0x40)? } else { u64a(a, 0x28)? };
        if unnamed_data { out.size = u64a(a, 0x30)?; *has_data = true; }
        return Some(());
    }
    let from = u16a(a, 0x14)? as usize;
    let v = a.get(from..from.checked_add(u32a(a, 0x10)? as usize)?)?;
    match kind {
        STANDARD_INFORMATION => (out.mtime, out.attrs) = (u64a(v, 8)? as i64, u32a(v, 0x20)?),
        FILE_NAME if *v.get(0x41)? != 2 => {
            let name = v.get(0x42..0x42 + 2 * v[0x40] as usize)?;
            out.links.reserve_exact(1); // a first push would make room for four
            out.links.push((u64a(v, 0)?, name.as_chunks().0.iter().map(|&c| u16::from_le_bytes(c)).collect()));
        }
        REPARSE_POINT => out.tag = u32a(v, 0)?,
        DATA if unnamed_data => (out.size, *has_data) = (v.len() as u64, true), // lives in the record: 0 clusters
        _ => {}
    }
    Some(())
}

/// Data runs, `(clusters, Some(first cluster) | None = hole)`. Only needed to read $MFT without FSCTL_GET_RETRIEVAL_POINTERS.
#[allow(dead_code)]
pub fn runs(mut b: &[u8]) -> Option<Vec<(u64, Option<u64>)>> {
    let (mut out, mut lcn) = (vec![], 0i64);
    loop {
        let (&h, rest) = b.split_first()?;
        if h == 0 { return Some(out); }
        let (ln, on) = ((h & 15) as usize, (h >> 4) as usize);
        if ln == 0 || ln > 8 || on > 8 { return None; }
        let (l, rest) = rest.split_at_checked(ln)?;
        let (o, rest) = rest.split_at_checked(on)?;
        let mut len = [0; 8];
        len[..ln].copy_from_slice(l);
        out.push((u64::from_le_bytes(len), if on == 0 { None } else {
            let mut d = [if o[on - 1] & 0x80 != 0 { 0xFF } else { 0 }; 8]; // signed delta
            d[..on].copy_from_slice(o);
            lcn = lcn.checked_add(i64::from_le_bytes(d))?;
            Some(u64::try_from(lcn).ok()?)
        }));
        b = rest;
    }
}

pub struct Volume { pub recs: Vec<Option<Rec>>, pub torn: usize }

impl Volume {
    /// Fold extension records into their base, only if it is still the same incarnation (sequence).
    pub fn new(recs: Vec<Option<Rec>>, torn: usize) -> Self {
        let mut v = Self { recs, torn };
        for i in 0..v.recs.len() {
            if v.recs[i].as_ref().is_none_or(|r| r.base == 0) { continue; }
            let x = v.recs[i].take().unwrap();
            let Some(Some(b)) = v.recs.get_mut(number(x.base)) else { continue };
            if b.seq != sequence(x.base) || b.base != 0 { continue; }
            b.alloc += x.alloc;
            b.size = b.size.max(x.size);
            if x.tag != 0 { b.tag = x.tag; }
            b.links.extend(x.links);
        }
        v
    }

    fn parent_ok(&self, r: u64) -> bool {
        matches!(self.recs.get(number(r)), Some(Some(p)) if p.dir && p.base == 0 && p.seq == sequence(r))
    }

    /// Bytes under each directory. A file with several names counts once per directory subtree it is in,
    /// so `reclaimable` (all its names inside) and `shared` (some outside) are told apart.
    pub fn sizes_under(&self, top: usize) -> (u64, u64) {
        let mut inside: HashMap<usize, bool> = HashMap::from([(top, true), (ROOT, top == ROOT)]);
        let (mut reclaimable, mut shared) = (0, 0);
        for (n, r) in self.recs.iter().enumerate() {
            let Some(r) = r else { continue };
            let in_top = if r.dir { usize::from(self.is_inside(n, &mut inside)) } else {
                r.links.iter().filter(|l| self.parent_ok(l.0) && self.is_inside(number(l.0), &mut inside)).count()
            };
            if in_top == 0 { continue; }
            if in_top == r.links.len().max(1) { reclaimable += r.alloc } else { shared += r.alloc }
        }
        (reclaimable, shared)
    }

    fn is_inside(&self, dir: usize, memo: &mut HashMap<usize, bool>) -> bool {
        let (mut trail, mut at) = (vec![], dir);
        let yes = loop {
            if let Some(&k) = memo.get(&at) { break k; }
            memo.insert(at, false); // cuts loops
            trail.push(at);
            match self.recs.get(at).and_then(Option::as_ref).and_then(|r| r.links.first()) {
                Some(l) if self.parent_ok(l.0) => at = number(l.0),
                _ => break false,
            }
        };
        for t in trail { memo.insert(t, yes); }
        yes
    }

    /// `None` for an orphan: a parent gone or reused between two reads.
    pub fn path(&self, n: usize) -> Option<Vec<u16>> {
        let (mut parts, mut at) = (vec![], n);
        while at != ROOT {
            let l = self.recs.get(at)?.as_ref()?.links.first()?;
            if parts.len() > 16_000 || !self.parent_ok(l.0) { return None; }
            parts.push(&l.1);
            at = number(l.0);
        }
        Some(parts.iter().rev().flat_map(|p| std::iter::once(b'\\' as u16).chain(p.iter().copied())).collect())
    }
}

fn ioctl<I, O: ?Sized>(f: &File, code: u32, input: Option<&I>, out: &mut O) -> io::Result<usize> {
    let (mut got, len) = (0, size_of_val(out) as u32);
    let (ip, il) = input.map_or((null_mut(), 0), |i| ((&raw const *i).cast_mut().cast(), size_of::<I>() as u32));
    // SAFETY: both buffers are valid for the lengths passed.
    let ok = unsafe { DeviceIoControl(f.as_raw_handle(), code, ip, il, (&raw mut *out).cast(), len, &mut got, null_mut()) };
    if ok == 0 { Err(io::Error::last_os_error()) } else { Ok(got as usize) }
}

/// Without admin, through the root folder's handle: record count for a progress bar, cluster size.
pub fn volume_data(drive: char) -> io::Result<NTFS_VOLUME_DATA_BUFFER> {
    let f = OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(format!(r"{drive}:\"))?;
    let mut d = NTFS_VOLUME_DATA_BUFFER::default();
    ioctl(&f, FSCTL_GET_NTFS_VOLUME_DATA, None::<&()>, &mut d)?;
    Ok(d)
}

/// `(byte offset in $MFT, byte offset on the volume, length)`, from RETRIEVAL_POINTERS_BUFFER words.
fn reads(words: &[u64], cluster: u64, valid: u64, chunk: u64) -> Option<Vec<(u64, u64, usize)>> {
    let (&[count, start], ext) = words.split_first_chunk::<2>()?;
    if start != 0 { return None; }
    let (mut out, mut vcn) = (vec![], 0u64);
    for &[next, lcn] in ext.as_chunks::<2>().0.get(..count as u32 as usize)? {
        let (mut at, end) = (vcn.checked_mul(cluster)?, next.checked_mul(cluster)?.min(valid.next_multiple_of(cluster)));
        let disk = i64::try_from(lcn).ok()? as u64 * cluster; // -1 = hole, never in $MFT
        while at < end {
            let n = chunk.min(end - at);
            out.push((at, disk + (at - vcn * cluster), n as usize));
            at += n;
        }
        vcn = next;
    }
    (vcn * cluster >= valid).then_some(out)
}

/// Admin only. `drive` is a letter; the volume must be NTFS (ReFS/Dev Drive and FAT fail at the first ioctl).
pub fn read_volume(drive: char, cancel: &AtomicBool, done: &AtomicUsize) -> io::Result<Volume> {
    let bad = |m: &str| io::Error::new(io::ErrorKind::InvalidData, m.to_owned());
    let dev = format!(r"\\.\{drive}:");
    let open = || OpenOptions::new().access_mode(GENERIC_READ).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_NO_BUFFERING).open(&dev);
    let mut d = NTFS_VOLUME_DATA_BUFFER::default();
    ioctl(&open()?, FSCTL_GET_NTFS_VOLUME_DATA, None::<&()>, &mut d)?;
    let (cluster, size, valid) = (d.BytesPerCluster as u64, d.BytesPerFileRecordSegment as usize, d.MftValidDataLength as u64);
    const CHUNK: usize = 4 << 20;
    if !matches!(size, 1024 | 4096) || cluster == 0 || !(CHUNK as u64).is_multiple_of(cluster) { return Err(bad("NTFS geometry")); }

    let mft = OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS).open(format!(r"{dev}\$MFT"))?;
    let mut words = vec![0u64; 1 << 17];
    let got = ioctl(&mft, FSCTL_GET_RETRIEVAL_POINTERS, Some(&0i64), &mut words[..])?;
    let plan = reads(&words[..got / 8], cluster, valid, CHUNK as u64).ok_or_else(|| bad("$MFT extents"))?;

    let count = valid as usize / size;
    let (next, torn) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let recs: Mutex<Vec<Option<Rec>>> = Mutex::new((0..count).map(|_| None).collect());
    std::thread::scope(|s| {
        let hs: Vec<_> = (0..4).map(|_| s.spawn(|| -> io::Result<()> {
            let f = open()?;
            let mut raw = vec![0u8; CHUNK + 4096]; // unbuffered reads want a sector-aligned buffer
            let skip = raw.as_ptr().align_offset(4096);
            let raw = &mut raw[skip..skip + CHUNK];
            while let Some(&(at, disk, len)) = plan.get(next.fetch_add(1, Relaxed)) {
                if cancel.load(Relaxed) { return Err(io::ErrorKind::Interrupted.into()); }
                let first = at as usize / size;
                let mut batch = vec![];
                for attempt in 0..3 {
                    let buf = &mut raw[..len];
                    if f.seek_read(buf, disk)? != len { return Err(io::ErrorKind::UnexpectedEof.into()); }
                    batch.clear();
                    let mut bad = 0;
                    for (i, r) in buf.chunks_exact_mut(size).enumerate() {
                        match parse(r) { Ok(Some(r)) => batch.push((first + i, r)), Ok(None) => {} Err(Torn) => bad += 1 }
                    }
                    if bad == 0 { break; }
                    if attempt == 2 { torn.fetch_add(bad, Relaxed); }
                }
                let mut all = recs.lock().unwrap();
                for (n, r) in batch { if n < count { all[n] = Some(r); } }
                drop(all);
                done.fetch_add(len / size, Relaxed);
            }
            Ok(())
        })).collect();
        hs.into_iter().try_for_each(|h| h.join().unwrap())
    })?;
    Ok(Volume::new(recs.into_inner().unwrap(), torn.into_inner()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds one on-disk record, fixups applied, the way NTFS writes it.
    struct B { flags: u16, seq: u16, base: u64, attrs: Vec<u8> }
    impl B {
        fn new(dir: bool, seq: u16) -> Self { B { flags: 1 | (dir as u16) << 1, seq, base: 0, attrs: vec![] } }
        fn ext(base: u64) -> Self { B { base, ..Self::new(false, 1) } }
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
            for (at, v) in [(0x10, vcn), (0x28, alloc), (0x30, size), (0x40, on_disk)] { a[at..at + 8].copy_from_slice(&v.to_le_bytes()); }
            self.attrs.extend(a);
            self
        }
        fn build(self) -> Vec<u8> {
            let mut r = vec![0u8; 1024];
            r[..4].copy_from_slice(b"FILE");
            let first = 0x38;
            let used = first + self.attrs.len() + 4;
            for (at, v) in [(4, 0x30u16), (6, 3), (0x10, self.seq), (0x14, first as u16), (0x16, self.flags)] { r[at..at + 2].copy_from_slice(&v.to_le_bytes()); }
            r[0x18..0x1C].copy_from_slice(&(used as u32).to_le_bytes());
            r[0x20..0x28].copy_from_slice(&self.base.to_le_bytes());
            r[first..used - 4].copy_from_slice(&self.attrs);
            r[used - 4..used].copy_from_slice(&u32::MAX.to_le_bytes());
            r[0x30..0x32].copy_from_slice(&[0xAB, 0xCD]);
            for i in 1..3 { let e = i * 512; r.copy_within(e - 2..e, 0x30 + 2 * i); r[e - 2..e].copy_from_slice(&[0xAB, 0xCD]); }
            r
        }
        fn rec(self) -> Rec { parse(&mut self.build()).unwrap().unwrap() }
    }
    fn re(n: u64, seq: u16) -> u64 { n | (seq as u64) << 48 }
    fn w(s: &str) -> Vec<u16> { s.encode_utf16().collect() }

    #[test]
    fn fixups_are_undone_and_torn_records_told_apart() {
        // A value that crosses the first sector's end: 0x1FE..0x200 must come back as written.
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
        assert_eq!((r.size, r.alloc), (4, 0)); // resident: no clusters
        let r = B::new(false, 1).big(DATA, 0, 0, 8192, 5000, 0).rec();
        assert_eq!((r.size, r.alloc), (5000, 8192));
        let r = B::new(false, 1).big(DATA, 0, 0x8000, 1 << 30, 1 << 30, 65536).rec();
        assert_eq!((r.size, r.alloc), (1 << 30, 65536)); // sparse: holes are free
        let r = B::new(false, 1).big(DATA, 0, 0x8000, 1 << 20, 1 << 20, 0).resident(DATA, "Zone.Identifier", b"x").rec();
        assert_eq!((r.size, r.alloc), (1 << 20, 0)); // a named stream never replaces the size
        let r = B::new(false, 1).big(DATA, 99, 0, 777, 777, 0).rec();
        assert_eq!((r.size, r.alloc), (0, 0)); // later extent: sizes there are not valid
    }

    #[test]
    fn dos_names_are_dropped_and_extension_records_merge() {
        let big = 8 << 20;
        let mut v: Vec<Option<Rec>> = (0..40).map(|_| None).collect();
        v[5] = Some(B::new(true, 5).name(re(5, 5), ".", 3).rec());
        v[20] = Some(B::new(true, 2).name(re(5, 5), "proj", 1).big(0xA0, 0, 0, 4096, 4096, 0).rec());
        v[21] = Some(B::new(true, 1).name(re(5, 5), "store", 1).rec());
        // Base holds names, its $DATA is in an extension record (that is what $ATTRIBUTE_LIST means).
        v[30] = Some(B::new(false, 7).name(re(20, 2), "a-long-name.bin", 1).name(re(20, 2), "A-LONG~1.BIN", 2).rec());
        v[31] = Some(B::ext(re(30, 7)).big(DATA, 0, 0, big, big, 0).rec());
        v[32] = Some(B::ext(re(30, 6)).big(DATA, 0, 0, 999, 999, 0).rec()); // stale incarnation
        // Hard link: one name in proj, one in store.
        v[33] = Some(B::new(false, 1).name(re(20, 2), "x", 1).name(re(21, 1), "x", 1).big(DATA, 0, 0, 4096, 10, 0).rec());
        // Parent reference whose sequence no longer matches: orphan.
        v[34] = Some(B::new(false, 1).name(re(20, 1), "ghost", 1).big(DATA, 0, 0, big, big, 0).rec());
        let v = Volume::new(v, 0);
        assert_eq!(v.recs[30].as_ref().unwrap().links.len(), 1);
        assert_eq!(v.recs[30].as_ref().unwrap().alloc, big);
        assert_eq!(v.path(30).unwrap(), w(r"\proj\a-long-name.bin"));
        assert_eq!(v.path(34), None);
        assert_eq!(v.sizes_under(20), (big + 4096, 4096)); // data + its own index, and the shared link apart
        assert_eq!(v.sizes_under(ROOT), (big + 8192, 0)); // on the whole disk both names are inside
    }

    #[test]
    fn no_corrupted_byte_panics() {
        let raw = B::new(false, 1).name(re(5, 5), "abc", 1).big(DATA, 0, 0x8000, 9, 9, 9).resident(REPARSE_POINT, "", &[1; 12]).build();
        for at in 0..raw.len() { for x in [0u8, 1, 0x7F, 0x80, 0xFF] {
            let mut r = raw.clone(); r[at] = x; let _ = parse(&mut r);
        } }
        for n in 0..raw.len() { let _ = parse(&mut raw[..n].to_vec()); }
    }

    #[test]
    fn data_runs() {
        // 0x18 clusters at 0x5634, a hole of 0x10, then 0x20 clusters 0x100 before the last one
        let b = [0x21, 0x18, 0x34, 0x56, 0x01, 0x10, 0x21, 0x20, 0x00, 0xFF, 0x00];
        assert_eq!(runs(&b), Some(vec![(0x18, Some(0x5634)), (0x10, None), (0x20, Some(0x5534))]));
        assert_eq!(runs(&[0x21, 0x18]), None);
    }

    #[test]
    fn extents_become_reads() {
        // 2 extents: VCN 0..3 at LCN 100, VCN 3..8 at LCN 50; 7.5 clusters valid
        let w = [2, 0, 3, 100, 8, 50];
        assert_eq!(reads(&w, 4096, 30_720, 8192).unwrap(), [(0, 409_600, 8192), (8192, 417_792, 4096), (12_288, 204_800, 8192), (20_480, 212_992, 8192), (28_672, 221_184, 4096)]);
        assert_eq!(reads(&[1, 0, 3, 100], 4096, 30_720, 8192), None); // extents do not cover the valid data
    }
}
