//! Reading a .zip, also one inside another, as Notion makes them. Nothing in here writes to the disk.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// One file in it larger than this is not read.
const MOST: usize = 1 << 30;

/// The bytes of an archive: a file, or one that was packed in another archive.
#[derive(Clone)]
pub enum Bytes {
    Disk(Arc<Mutex<File>>, u64, u64),
    Here(Arc<[u8]>),
}

#[derive(Clone)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    /// When it was changed, as a clock on the wall said.
    pub time: Option<i64>,
    from: Bytes,
    at: u64,
    packed: u64,
    method: u16,
}

fn n16(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2).map_or(0, |x| u16::from_le_bytes([x[0], x[1]]))
}

fn n32(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4).map_or(0, |x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}

fn n64(b: &[u8], at: usize) -> u64 {
    b.get(at..at + 8).map_or(0, |x| u64::from_le_bytes(x.try_into().expect("eight bytes")))
}

impl Bytes {
    fn len(&self) -> u64 {
        match self {
            Bytes::Disk(_, _, n) => *n,
            Bytes::Here(b) => b.len() as u64,
        }
    }

    fn read(&self, at: u64, len: usize) -> Result<Vec<u8>, String> {
        if at.checked_add(len as u64).is_none_or(|end| end > self.len()) {
            return Err("it is cut short".into());
        }
        match self {
            Bytes::Disk(f, base, _) => {
                let mut f = f.lock().unwrap_or_else(|e| e.into_inner());
                let mut out = vec![0; len];
                f.seek(SeekFrom::Start(base + at)).and_then(|_| f.read_exact(&mut out)).map_err(|e| e.to_string())?;
                Ok(out)
            }
            Bytes::Here(b) => Ok(b[at as usize..at as usize + len].to_vec()),
        }
    }
}

pub fn open(path: &Path) -> Result<Vec<Entry>, String> {
    let f = File::open(path).map_err(|e| e.to_string())?;
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    list(&Bytes::Disk(Arc::new(Mutex::new(f)), 0, len), 0)
}

/// What is in one that is already in memory. An archive in it stays closed.
pub fn within(b: Arc<[u8]>) -> Result<Vec<Entry>, String> {
    list(&Bytes::Here(b), 2)
}

fn list(from: &Bytes, depth: usize) -> Result<Vec<Entry>, String> {
    let len = from.len();
    let back = len.min(66_000);
    let tail = from.read(len - back, back as usize)?;
    let end = tail.windows(4).rposition(|w| w == b"PK\x05\x06").ok_or("it isn't a .zip")?;
    let (mut count, mut size, mut at) = (u64::from(n16(&tail, end + 10)), u64::from(n32(&tail, end + 12)), u64::from(n32(&tail, end + 16)));
    if (count == 0xffff || size == 0xffff_ffff || at == 0xffff_ffff) && end >= 20 && tail[end - 20..].starts_with(b"PK\x06\x07") {
        let big = from.read(n64(&tail, end - 20 + 8), 56)?;
        if big.starts_with(b"PK\x06\x06") {
            (count, size, at) = (n64(&big, 32), n64(&big, 40), n64(&big, 48));
        }
    }
    let dir = from.read(at, usize::try_from(size).map_err(|_| "it is too large")?)?;
    let mut out = Vec::new();
    let mut i = 0;
    for _ in 0..count {
        if !dir.get(i..).is_some_and(|d| d.starts_with(b"PK\x01\x02")) {
            return Err("its list of files is damaged".into());
        }
        let (flags, method, clock, day) = (n16(&dir, i + 8), n16(&dir, i + 10), n16(&dir, i + 12), n16(&dir, i + 14));
        let (mut packed, mut size, mut place) = (u64::from(n32(&dir, i + 20)), u64::from(n32(&dir, i + 24)), u64::from(n32(&dir, i + 42)));
        let (names, extra, more) = (n16(&dir, i + 28) as usize, n16(&dir, i + 30) as usize, n16(&dir, i + 32) as usize);
        let name = String::from_utf8_lossy(dir.get(i + 46..i + 46 + names).unwrap_or_default()).replace('\\', "/");
        let mut e = dir.get(i + 46 + names..i + 46 + names + extra).unwrap_or_default();
        while e.len() >= 4 {
            let (id, n) = (n16(e, 0), n16(e, 2) as usize);
            if id == 1 {
                let mut k = 4;
                for v in [&mut size, &mut packed, &mut place] {
                    if *v == 0xffff_ffff {
                        *v = n64(e, k);
                        k += 8;
                    }
                }
            }
            e = e.get(4 + n..).unwrap_or_default();
        }
        i += 46 + names + extra + more;
        if name.ends_with('/') || name.starts_with("__MACOSX/") || flags & 1 == 1 {
            continue;
        }
        let head = from.read(place, 30)?;
        let at = place + 30 + u64::from(n16(&head, 26)) + u64::from(n16(&head, 28));
        let (y, m, d) = (i64::from(day >> 9) + 1980, i64::from(day >> 5 & 15), i64::from(day & 31));
        let time = crate::when::day(y, m, d).map(|x| x * 86_400 + i64::from(clock >> 11) * 3600 + i64::from(clock >> 5 & 63) * 60 + i64::from(clock & 31) * 2);
        let one = Entry { name, size, time, from: from.clone(), at, packed, method };
        if depth < 2 && one.name.to_ascii_lowercase().ends_with(".zip") {
            let inner = match (&one.from, one.method) {
                (Bytes::Disk(f, base, _), 0) => Bytes::Disk(f.clone(), base + one.at, one.packed),
                _ => Bytes::Here(one.read()?.into()),
            };
            if let Ok(all) = list(&inner, depth + 1) {
                out.extend(all);
                continue;
            }
        }
        out.push(one);
    }
    Ok(out)
}

impl Entry {
    pub fn read(&self) -> Result<Vec<u8>, String> {
        let (packed, size) = (usize::try_from(self.packed).unwrap_or(usize::MAX), usize::try_from(self.size).unwrap_or(usize::MAX));
        if packed > MOST || size > MOST {
            return Err("it is too large".into());
        }
        let raw = self.from.read(self.at, packed)?;
        match self.method {
            0 => Ok(raw),
            8 => rune_deflate::decompress_raw_limit(&raw, size.max(1)).map_err(|_| "it is damaged".into()),
            _ => Err("it is packed in a way Sandstone doesn't know".into()),
        }
    }
}
