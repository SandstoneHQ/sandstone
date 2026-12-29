//! Files of Word and Excel from before 2007. Each is a small disk of its own, with files in it that are made of numbers.

use std::collections::HashMap;

use rune::Mark;

use super::office::{Line, Look, Out, Pics, built_in, look, number, trim};
use super::read::{Not, Sheet, Shown};
use super::rtf::latin;
use crate::doc::{Kind, MAX_LEVEL};

fn n8(b: &[u8], at: usize) -> usize {
    b.get(at).map_or(0, |x| usize::from(*x))
}

fn n16(b: &[u8], at: usize) -> usize {
    b.get(at..at.saturating_add(2)).map_or(0, |x| usize::from(u16::from_le_bytes([x[0], x[1]])))
}

fn n32(b: &[u8], at: usize) -> usize {
    b.get(at..at.saturating_add(4)).map_or(0, |x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]) as usize)
}

/// The files in it, by name.
fn disk(b: &[u8]) -> Option<HashMap<String, Vec<u8>>> {
    let big = 1_usize << n16(b, 0x1e).clamp(7, 16);
    let small = 1_usize << n16(b, 0x20).clamp(4, 10);
    let sector = |n: usize| {
        let at = n.checked_add(1)?.checked_mul(big)?;
        b.get(at..at + big)
    };
    // Where the table of what follows what is.
    let mut places: Vec<usize> = (0..109).map(|i| n32(b, 0x4c + i * 4)).collect();
    let mut more = n32(b, 0x44);
    for _ in 0..n32(b, 0x48).min(b.len() / big + 1) {
        let Some(s) = sector(more) else { break };
        places.extend((0..big / 4 - 1).map(|i| n32(s, i * 4)));
        more = n32(s, big - 4);
    }
    let next: Vec<usize> = places.into_iter().filter_map(sector).flat_map(|s| (0..big / 4).map(|i| n32(s, i * 4))).collect();
    let chain = |from: usize| {
        let (mut out, mut at, mut left) = (Vec::new(), from, next.len());
        while let Some(s) = sector(at).filter(|_| left > 0) {
            out.extend_from_slice(s);
            (at, left) = (next.get(at).copied().unwrap_or(usize::MAX), left - 1);
        }
        out
    };
    let dir = chain(n32(b, 0x30));
    let after: Vec<usize> = chain(n32(b, 0x3c)).chunks_exact(4).map(|c| n32(c, 0)).collect();
    let mini = dir.get(..128).map(|root| chain(n32(root, 0x74)))?;
    let mut all = HashMap::new();
    for e in dir.chunks_exact(128).filter(|e| e[0x42] == 2) {
        let name = String::from_utf16_lossy(&(0..(n16(e, 0x40) / 2).saturating_sub(1).min(31)).map(|i| n16(e, i * 2) as u16).collect::<Vec<_>>());
        let (from, size) = (n32(e, 0x74), n32(e, 0x78));
        let mut data = Vec::new();
        if size >= n32(b, 0x38) {
            data = chain(from);
        } else {
            let (mut at, mut left) = (from, after.len());
            while let Some(s) = at.checked_mul(small).and_then(|i| mini.get(i..i + small)).filter(|_| left > 0 && data.len() < size) {
                data.extend_from_slice(s);
                (at, left) = (after.get(at).copied().unwrap_or(usize::MAX), left - 1);
            }
        }
        data.truncate(size);
        all.insert(name, data);
    }
    Some(all)
}

pub fn read(b: &[u8]) -> Result<Shown, Not> {
    let d = disk(b).ok_or(Not::Damaged)?;
    // A new file with a password is put into an old one.
    if d.contains_key("EncryptedPackage") {
        return Err(Not::Locked);
    }
    if let Some(w) = d.get("WordDocument") {
        return word(w, &d);
    }
    if let Some(w) = d.get("Workbook") {
        return sheets(w).map(Shown::Sheets);
    }
    Err(Not::Kind)
}

/// What is known of a paragraph.
#[derive(Clone, Copy, Default)]
struct Para {
    style: usize,
    list: usize,
    level: u8,
    table: bool,
    row: bool,
}

fn word(w: &[u8], d: &HashMap<String, Vec<u8>>) -> Result<Shown, Not> {
    let flags = n16(w, 0x0a);
    if flags & 0x100 != 0 {
        return Err(Not::Locked);
    }
    let t = d.get(if flags & 0x200 != 0 { "1Table" } else { "0Table" }).ok_or(Not::Damaged)?;
    // Files from Word 95 and before are laid out differently.
    if n16(w, 2) < 0xc1 {
        return Err(Not::Kind);
    }
    let part = |i: usize| {
        let (at, len) = (n32(w, 0x9a + i * 8), n32(w, 0x9e + i * 8));
        t.get(at..at.saturating_add(len)).unwrap_or_default()
    };
    // Paragraphs, by where in the file they end.
    let mut paras: Vec<(usize, Para)> = Vec::new();
    let table = part(13);
    let n = table.len().saturating_sub(4) / 8;
    for i in 0..n {
        let Some(page) = n32(table, (n + 1 + i) * 4).checked_mul(512).and_then(|at| w.get(at..at + 512)) else { continue };
        let runs = n8(page, 511).min(28);
        for r in 0..runs {
            let at = n8(page, (runs + 1) * 4 + r * 13) * 2;
            let (from, len) = match n8(page, at) {
                0 => (at + 2, n8(page, at + 1) * 2),
                n => (at + 1, n * 2 - 1),
            };
            let end = n32(page, (r + 1) * 4);
            paras.push((end, if at == 0 { Para::default() } else { para(page.get(from..(from + len).min(511)).unwrap_or_default()) }));
        }
    }
    paras.sort_by_key(|p| p.0);
    // The words are in pieces, some with one byte for a letter and some with two.
    let mut clx = part(33);
    while clx.first() == Some(&1) { clx = clx.get(3 + n16(clx, 1)..).unwrap_or_default() }
    if clx.first() != Some(&2) {
        return Err(Not::Damaged);
    }
    let list = clx.get(5..).unwrap_or_default();
    let n = list.len().saturating_sub(4) / 12;
    let most = n32(w, 0x4c);
    let numbered = numbered(t.get(n32(w, 0x9a + 73 * 8)..).unwrap_or_default(), part(74));
    let (mut out, mut line, mut hidden, mut half) = (Out::default(), Line::default(), 0_usize, None::<u16>);
    'all: for i in 0..n {
        let (from, to) = (n32(list, i * 4), n32(list, (i + 1) * 4).min(most));
        let fc = n32(list, (n + 1) * 4 + i * 8 + 2);
        let (at, wide) = if fc & 0x4000_0000 != 0 { ((fc & 0x3fff_ffff) / 2, 1) } else { (fc, 2) };
        for k in 0..to.saturating_sub(from) {
            let place = at + k * wide;
            if place >= w.len() {
                break 'all;
            }
            let c = if wide == 1 { latin(w[place]) as u32 } else { n16(w, place) as u32 };
            match c {
                // A field: how it is made, and after 0x14 what came of it.
                0x13 => hidden += 1,
                0x14 | 0x15 => hidden = hidden.saturating_sub(usize::from(c == 0x14 || hidden > 0 && line.text.is_empty())),
                _ if hidden > 0 => {}
                0x0d | 0x07 | 0x0c => {
                    let p = paras.get(paras.partition_point(|p| p.0 <= place)).map_or(Para::default(), |p| p.1);
                    if p.table || p.row || c == 0x07 {
                        if out.depth == 0 {
                            out.depth = 1;
                            out.rows.push(Vec::new());
                        }
                        if p.row {
                            line = Line::default();
                            out.rows.push(Vec::new());
                        } else {
                            out.push(line.take(Kind::Text));
                            if c == 0x07 { out.end_cell() }
                        }
                        continue;
                    }
                    if out.depth > 0 { out.end_table() }
                    let kind = match p.style {
                        1 => Kind::Heading,
                        2..=9 => Kind::Subheading,
                        _ if p.list > 0 => {
                            let l = p.level.min(MAX_LEVEL);
                            if numbered.get(p.list - 1).is_some_and(|n| n >> p.level.min(8) & 1 == 1) { Kind::Number(l) } else { Kind::Bullet(l) }
                        }
                        _ => Kind::Text,
                    };
                    if line.text.trim().is_empty() { line = Line::default() } else { out.push(line.take(kind)) }
                }
                0x0b => line.add("\n", &[] as &[Mark]),
                0x1e => line.add("-", &[]),
                0x09 => line.add("\t", &[]),
                0..0x20 => {}
                0xd800..0xdc00 => half = Some(c as u16),
                0xdc00..0xe000 => line.add(&String::from_utf16_lossy(&[half.take().unwrap_or(0xfffd), c as u16]), &[]),
                _ => if let Some(c) = char::from_u32(c) { line.add(c.encode_utf8(&mut [0; 4]), &[]) },
            }
        }
    }
    if out.depth > 0 { out.end_table() }
    if !line.text.trim().is_empty() { out.push(line.take(Kind::Text)) }
    Ok(Shown::words(out.all, Pics::new()))
}

/// For each list that paragraphs name, a bit for every level that has numbers and not dots.
fn numbered(lists: &[u8], uses: &[u8]) -> Vec<u16> {
    let n = n16(lists, 0);
    let mut at = 2 + n * 28;
    let mut all = HashMap::new();
    for i in 0..n {
        let one = lists.get(2 + i * 28..2 + (i + 1) * 28).unwrap_or_default();
        let simple = n8(one, 26) & 1 == 1;
        let mut bits = 0_u16;
        for l in 0..if simple { 1 } else { 9 } {
            if !matches!(n8(lists, at + 4), 23 | 255) && at + 28 <= lists.len() { bits |= 1 << l }
            at += 28 + n8(lists, at + 24) + n8(lists, at + 25);
            at += 2 + n16(lists, at) * 2;
        }
        all.insert(n32(one, 0), bits);
    }
    (0..n32(uses, 0).min(uses.len() / 16)).map(|i| all.get(&n32(uses, 4 + i * 16)).copied().unwrap_or(0)).collect()
}

fn para(b: &[u8]) -> Para {
    let mut p = Para { style: n16(b, 0), ..Para::default() };
    let mut i = 2;
    while i + 2 < b.len() {
        let op = n16(b, i);
        i += 2;
        let v = n8(b, i);
        match op {
            0x2416 => p.table = v != 0,
            0x2417 => p.row = v != 0,
            0x260a => p.level = v as u8,
            0x460b => p.list = n16(b, i),
            _ => {}
        }
        i += match op >> 13 {
            0 | 1 => 1,
            2 | 4 | 5 => 2,
            3 => 4,
            7 => 3,
            _ if op == 0xd608 => n16(b, i) + 1,
            _ => v + 1,
        };
    }
    p
}

// Excel.

/// Words that may go on in the next record, where each part says again how wide its letters are.
struct Long<'a> {
    parts: Vec<&'a [u8]>,
    part: usize,
    at: usize,
}

impl Long<'_> {
    fn byte(&mut self) -> Option<u8> {
        while self.at >= self.parts.get(self.part)?.len() {
            (self.part, self.at) = (self.part + 1, 0);
        }
        self.at += 1;
        Some(self.parts[self.part][self.at - 1])
    }

    fn two(&mut self) -> Option<usize> {
        Some(usize::from(self.byte()?) | usize::from(self.byte()?) << 8)
    }

    fn words(&mut self) -> Option<String> {
        let (n, mut flags) = (self.two()?, self.byte()?);
        let runs = if flags & 8 != 0 { self.two()? } else { 0 };
        let more = if flags & 4 != 0 { self.two()? | self.two()? << 16 } else { 0 };
        let mut out = Vec::with_capacity(n);
        while out.len() < n {
            if self.at >= self.parts.get(self.part)?.len() {
                (self.part, self.at) = (self.part + 1, 0);
                flags = self.byte()?;
            }
            out.push(if flags & 1 != 0 { self.two()? as u16 } else { u16::from(self.byte()?) });
        }
        for _ in 0..runs * 4 + more { self.byte()?; }
        Some(String::from_utf16_lossy(&out))
    }
}

/// Words in one record. `count` is how many bytes say how long they are.
fn short(b: &[u8], count: usize) -> String {
    let n = if count == 1 { n8(b, 0) } else { n16(b, 0) };
    let wide = n8(b, count) & 1 != 0;
    let b = b.get(count + 1..).unwrap_or_default();
    if wide { String::from_utf16_lossy(&b.chunks_exact(2).take(n).map(|c| n16(c, 0) as u16).collect::<Vec<_>>()) } else { b.iter().take(n).map(|c| *c as char).collect() }
}

fn rk(n: usize) -> f64 {
    let v = if n & 2 != 0 { f64::from((n as u32 as i32) >> 2) } else { f64::from_bits(((n as u64) & 0xffff_fffc) << 32) };
    if n & 1 != 0 { v / 100.0 } else { v }
}

fn sheets(w: &[u8]) -> Result<Vec<Sheet>, Not> {
    let records = |mut at: usize| std::iter::from_fn(move || {
        let (kind, len) = (n16(w, at), n16(w, at + 2));
        let b = w.get(at + 4..at + 4 + len)?;
        at += 4 + len;
        Some((kind, b))
    });
    let (mut names, mut shared, mut own, mut looks, mut old) = (Vec::new(), Vec::new(), HashMap::<usize, Look>::new(), Vec::new(), false);
    let mut long: Option<Long> = None;
    for (kind, b) in records(0) {
        match kind {
            0x2f => return Err(Not::Locked),
            0x22 => old = n16(b, 0) == 1,
            0x85 if n8(b, 4) == 0 && n8(b, 5) == 0 => names.push((short(b.get(6..).unwrap_or_default(), 1), n32(b, 0))),
            0x41e => drop(own.insert(n16(b, 0), look(&short(b.get(2..).unwrap_or_default(), 2)))),
            0xe0 => looks.push(n16(b, 2)),
            0xfc => long = Some(Long { parts: vec![b], part: 0, at: 8 }),
            0x3c => if let Some(l) = &mut long { l.parts.push(b) },
            0x0a => break,
            _ => {}
        }
        // The end of the shared words is only known by what comes after them.
        if !matches!(kind, 0xfc | 0x3c) && let Some(mut l) = long.take() {
            while let Some(x) = l.words() { shared.push(x) }
        }
    }
    let say = |v: f64, xf: usize| {
        let i = looks.get(xf).copied().unwrap_or(0);
        number(&v.to_string(), own.get(&i).copied().unwrap_or_else(|| built_in(i as u32)), old)
    };
    Ok(names.into_iter().map(|(name, at)| {
        let mut cells: HashMap<usize, Vec<String>> = HashMap::new();
        let mut last = None;
        let mut deep = 0;
        for (kind, b) in records(at) {
            // A chart in the sheet has a beginning and an end of its own.
            match kind {
                0x809 => deep += 1,
                0x0a if deep <= 1 => break,
                0x0a => deep -= 1,
                _ => {}
            }
            if deep > 1 {
                continue;
            }
            let (r, c, xf) = (n16(b, 0), n16(b, 2), n16(b, 4));
            let mut set = |c: usize, v: String| {
                let row = cells.entry(r).or_default();
                if row.len() <= c { row.resize(c + 1, String::new()) }
                row[c] = v;
            };
            let real = |at: usize| b.get(at..at + 8).map_or(0.0, |x| f64::from_le_bytes(x.try_into().expect("eight bytes")));
            let truth = |v: usize, wrong: bool| if wrong { "#ERROR".to_owned() } else if v == 1 { "TRUE".into() } else { "FALSE".into() };
            match kind {
                0xfd => set(c, shared.get(n32(b, 6)).cloned().unwrap_or_default()),
                0x204 => set(c, short(b.get(6..).unwrap_or_default(), 2)),
                0x203 => set(c, say(real(6), xf)),
                0x27e => set(c, say(rk(n32(b, 6)), xf)),
                0xbd => for i in 0..b.len().saturating_sub(6) / 6 { set(c + i, say(rk(n32(b, 6 + i * 6)), n16(b, 4 + i * 6))) },
                0x205 => set(c, truth(n8(b, 6), n8(b, 7) == 1)),
                0x06 if n16(b, 12) != 0xffff => set(c, say(real(6), xf)),
                0x06 => match n8(b, 6) {
                    0 => last = Some((r, c)),
                    3 => {}
                    k => set(c, truth(n8(b, 8), k == 2)),
                },
                // What a formula that makes words made.
                0x207 => if let Some((r, c)) = last.take() {
                    let row = cells.entry(r).or_default();
                    if row.len() <= c { row.resize(c + 1, String::new()) }
                    row[c] = short(b, 2);
                },
                _ => {}
            }
        }
        let mut out = Sheet { name, ..Sheet::default() };
        for i in 0..cells.keys().max().map_or(0, |m| m + 1) {
            let mut r = cells.remove(&i).unwrap_or_default();
            trim(&mut r);
            out.push(r);
        }
        out.tidy()
    }).collect())
}
