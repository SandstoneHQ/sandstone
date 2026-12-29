//! Evernote's .enex files: one for each notebook, often of several gigabytes, with every picture inside.
//!
//! A file is read twice, a note at a time. The first time finds the titles, because a link in Evernote says
//! an address that is nowhere in the file, and only its words tell which note it meant.

use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use rune::Mark;

use super::{Goes, Into, Note, Refs, Went, html};
use crate::doc::{Data, new_id};
use crate::links;
use crate::when::{self, Date};
use crate::words::fold;

/// Finds `want` in `b` from `from` on.
fn find(b: &[u8], want: &[u8], from: usize) -> Option<usize> {
    let mut i = from;
    while let Some(n) = b.get(i..)?.iter().position(|c| *c == want[0]) {
        i += n;
        if b[i..].starts_with(want) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// Everything between `<note>` and `</note>`, one after another.
struct Notes {
    file: File,
    buf: Vec<u8>,
    ended: bool,
}

impl Notes {
    fn open(p: &Path) -> Result<Notes, String> {
        Ok(Notes { file: File::open(p).map_err(|e| e.to_string())?, buf: Vec::new(), ended: false })
    }

    fn more(&mut self) -> Result<bool, String> {
        if self.ended {
            return Ok(false);
        }
        let had = self.buf.len();
        (&mut self.file).take(4 << 20).read_to_end(&mut self.buf).map_err(|e| e.to_string())?;
        self.ended = self.buf.len() == had;
        Ok(!self.ended)
    }

    fn next(&mut self) -> Result<Option<Vec<u8>>, String> {
        let mut from = 0;
        let begin = loop {
            if let Some(i) = find(&self.buf, b"<note>", from) { break i + 6 }
            let keep = self.buf.len().min(5);
            self.buf.drain(..self.buf.len() - keep);
            from = 0;
            if !self.more()? { return Ok(None) }
        };
        self.buf.drain(..begin);
        from = 0;
        loop {
            if let Some(i) = find(&self.buf, b"</note>", from) {
                let rest = self.buf.split_off(i + 7);
                let mut one = std::mem::replace(&mut self.buf, rest);
                one.truncate(i);
                return Ok(Some(one));
            }
            from = self.buf.len().saturating_sub(6);
            if !self.more()? { return Err("the file ends in the middle of a note".into()) }
        }
    }
}

/// What is between `<name …>` and `</name>`, and where that ends.
fn between<'a>(s: &'a str, name: &str, from: usize) -> Option<(&'a str, usize)> {
    let mut i = from;
    loop {
        i += s.get(i..)?.find(&format!("<{name}"))?;
        let after = &s[i + 1 + name.len()..];
        if after.starts_with(['>', ' ', '\n', '\t', '\r']) { break }
        i += 1;
    }
    let open = i + s[i..].find('>')? + 1;
    let shut = format!("</{name}>");
    let end = open + s[open..].find(&shut)?;
    Some((&s[open..end], end + shut.len()))
}

fn field(s: &str, name: &str) -> Option<String> {
    let v = plain(between(s, name, 0)?.0);
    (!v.trim().is_empty()).then(|| v.trim().to_owned())
}

/// Words in XML, in CDATA or not.
fn plain(s: &str) -> String {
    let s = s.trim();
    match s.strip_prefix("<![CDATA[") {
        Some(c) => c.strip_suffix("]]>").unwrap_or(c).replace("]]]]><![CDATA[>", "]]>"),
        None => html::entities(s),
    }
}

/// `20261226T100000Z`.
fn time(s: &str) -> Option<i64> {
    let n = |a: usize, b: usize| s.get(a..b)?.parse::<i64>().ok();
    Some(when::day(n(0, 4)?, n(4, 6)?, n(6, 8)?)? * 86_400 + n(9, 11).unwrap_or(0) * 3600 + n(11, 13).unwrap_or(0) * 60 + n(13, 15).unwrap_or(0))
}

struct Held {
    name: String,
    bytes: Option<Vec<u8>>,
}

struct Here<'a> {
    into: &'a mut Into,
    files: HashMap<String, Held>,
}

impl Refs for Here<'_> {
    fn media(&mut self, src: &str, words: &str) -> Option<Data> {
        if let Some(h) = self.files.get_mut(&src.to_lowercase()) {
            let bytes = h.bytes.take()?;
            return Some(self.into.file(&h.name, bytes, words));
        }
        // A web clip that was never saved whole.
        src.starts_with("http").then(|| super::pages::remote(src, words))
    }

    fn link(&mut self, to: &str) -> Goes {
        super::pages::outside(to).unwrap_or(Goes::Nowhere)
    }
}

pub fn read(from: &[PathBuf], into: &mut Into) -> Went {
    let mut titles: HashMap<String, u64> = HashMap::new();
    let mut ids = Vec::new();
    for p in from {
        let mut all = Notes::open(p).map_err(|e| why(p, &e))?;
        // One that is cut short still gives the notes before that.
        while let Ok(Some(n)) = all.next() {
            let title = field(&String::from_utf8_lossy(&n[..n.len().min(8192)]), "title").unwrap_or_default();
            let id = new_id();
            titles.entry(fold(&title)).or_insert(id);
            ids.push(id);
        }
        into.found(ids.len());
    }
    if ids.is_empty() {
        return Err(super::End::Failed("There are no notes in that file. Evernote makes one with Export, as an .enex file".into()));
    }
    let mut ids = ids.into_iter();
    for p in from {
        let notebook = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let mut all = Notes::open(p).map_err(|e| why(p, &e))?;
        loop {
            let one = match all.next() {
                Ok(Some(n)) => n,
                Ok(None) => break,
                Err(_) => {
                    into.leave(format!("The end of {notebook}.enex, which is cut short"));
                    break;
                }
            };
            let xml = String::from_utf8(one).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
            note(&xml, &notebook, ids.next().unwrap_or_else(new_id), &titles, into)?;
        }
    }
    Ok(())
}

fn why(p: &Path, e: &str) -> String {
    format!("{} could not be read: {e}", p.file_name().unwrap_or_default().to_string_lossy())
}

fn note(xml: &str, notebook: &str, id: u64, titles: &HashMap<String, u64>, into: &mut Into) -> Went {
    let (content, after) = match between(xml, "content", 0) { Some((c, end)) => (plain(c), end), None => (String::new(), 0) };
    let before = &xml[..xml.find("<content").unwrap_or(0)];
    // Everything but the words and the files.
    let mut about = before.to_owned();
    let mut files = HashMap::new();
    let mut order = Vec::new();
    let mut tasks: Vec<(String, f64, String, bool)> = Vec::new();
    let mut at = after;
    while at < xml.len() {
        let next = ["resource", "task"].iter().filter_map(|n| {
            let mut i = at;
            loop {
                i += xml[i..].find(&format!("<{n}"))?;
                if xml[i + 1 + n.len()..].starts_with(['>', ' ', '\n', '\r', '\t']) { return Some((i, *n)) }
                i += 1;
            }
        }).min();
        let Some((i, name)) = next else { break };
        about.push_str(&xml[at..i]);
        let Some((inner, end)) = between(xml, name, i) else { break };
        at = end;
        if name == "task" {
            tasks.push((field(inner, "taskGroupNoteLevelID").unwrap_or_default(), 0.0, field(inner, "title").unwrap_or_default(), field(inner, "taskStatus").as_deref() == Some("completed")));
            if let Some(w) = field(inner, "sortWeight") { tasks.last_mut().expect("one").1 = weight(&w) }
            continue;
        }
        let Some((data, rest)) = between(inner, "data", 0) else { continue };
        let packed: Vec<u8> = data.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        let Ok(bytes) = rune_base64::STANDARD.decode(&packed) else { continue };
        let mime = field(&inner[rest..], "mime").unwrap_or_default();
        let name = field(&inner[rest..], "file-name").unwrap_or_else(|| format!("File.{}", end_of(&mime)));
        let hash = md5(&bytes);
        if bytes.len() as u64 > crate::store::MOST_KEPT {
            into.leave(format!("{name}, a file over {}", crate::store::MOST_WORDS));
            continue;
        }
        order.push(hash.clone());
        files.insert(hash, Held { name, bytes: Some(bytes) });
    }
    about.push_str(&xml[at.min(xml.len())..]);
    let title = field(before, "title").unwrap_or_default();
    let mut content = content;
    tasks.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut loose = String::new();
    for group in tasks.chunk_by(|a, b| a.0 == b.0) {
        let list: String = group.iter().map(|t| format!("<li style=\"--en-checked:{}\">{}</li>", t.3, t.2.replace('&', "&amp;").replace('<', "&lt;"))).collect();
        let list = format!("<ul style=\"--en-todo:true\">{list}</ul>");
        match content.find(&group[0].0).filter(|_| !group[0].0.is_empty()).and_then(|i| content[i..].find('>').map(|e| i + e + 1)) {
            Some(i) => content.insert_str(i, &list),
            None => loose.push_str(&list),
        }
    }
    while let Some(i) = content.find("<en-crypt") {
        let end = content[i..].find("</en-crypt>").map_or(content.len(), |e| i + e + 11);
        content.replace_range(i..end, "[Encrypted in Evernote]");
        into.leave(format!("Encrypted words in \u{201c}{}\u{201d}. Decrypt them in Evernote and copy them over", if title.is_empty() { "Untitled" } else { &title }));
    }
    let mut here = Here { into, files };
    let mut blocks = html::blocks(&content, &mut here);
    blocks.extend(html::blocks(&loose, &mut here));
    for h in order {
        // Attached, but nowhere in the words.
        blocks.extend(here.media(&h, ""));
    }
    for d in &mut blocks {
        let text = d.text.clone();
        d.marks.retain_mut(|m| {
            let Some(url) = m.mark.link_url().filter(|u| u.starts_with("evernote:") || u.contains("evernote.com/shard/")) else { return true };
            let ours = url.starts_with("evernote:");
            match titles.get(&fold(&text[m.start..m.end])) {
                Some(id) => {
                    m.mark = Mark::Link(links::address(*id));
                    true
                }
                None => !ours,
            }
        });
    }
    if let Some(url) = field(&about, "source-url").filter(|u| u.starts_with("http")) {
        blocks.push(super::pages::linked("Saved from ", &url));
    }
    let date = field(&about, "reminder-time").and_then(|t| time(&t)).filter(|_| field(&about, "reminder-done-time").is_none()).map(|t| {
        let t = t + into.offset;
        Date { day: t.div_euclid(86_400), minute: Some((t.rem_euclid(86_400) / 60) as u16) }
    });
    let mut tags = Vec::new();
    let mut at = 0;
    while let Some((t, end)) = between(&about, "tag", at) {
        tags.push(plain(t));
        at = end;
    }
    let made = |n: &str| field(&about, n).and_then(|t| time(&t));
    let n = Note { id, title: title.clone(), blocks, tags, created: made("created"), edited: made("updated"), date, folder: vec![notebook.to_owned()], ..Note::default() };
    into.note(n)
}

/// Letters that sort as Evernote means them to, as a number.
fn weight(s: &str) -> f64 {
    s.bytes().take(8).enumerate().map(|(i, b)| f64::from(b) / 256f64.powi(i as i32)).sum()
}

fn end_of(mime: &str) -> &str {
    match mime.split(';').next().unwrap_or(mime).trim() {
        "image/jpeg" => "jpg",
        "application/pdf" => "pdf",
        "audio/mpeg" => "mp3",
        "audio/x-m4a" | "audio/mp4" => "m4a",
        "text/plain" => "txt",
        "image/svg+xml" => "svg",
        "application/msword" => "doc",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document" => "docx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet" => "xlsx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation" => "pptx",
        m => m.rsplit_once('/').map(|x| x.1).filter(|e| e.len() <= 5 && e.bytes().all(|b| b.is_ascii_alphanumeric())).unwrap_or("bin"),
    }
}

/// How Evernote names a file in the words of a note.
fn md5(data: &[u8]) -> String {
    const S: [u32; 16] = [7, 12, 17, 22, 5, 9, 14, 20, 4, 11, 16, 23, 6, 10, 15, 21];
    let k: Vec<u32> = (1..=64).map(|i| (f64::from(i).sin().abs() * 4_294_967_296.0) as u32).collect();
    let mut h = [0x6745_2301u32, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    let mut last = data[data.len() - data.len() % 64..].to_vec();
    last.push(0x80);
    while last.len() % 64 != 56 { last.push(0) }
    last.extend((data.len() as u64).wrapping_mul(8).to_le_bytes());
    for part in data.chunks_exact(64).chain(last.chunks_exact(64)) {
        let m: Vec<u32> = part.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let [mut a, mut b, mut c, mut d] = h;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), 7 * i % 16),
            };
            let x = a.wrapping_add(f).wrapping_add(k[i]).wrapping_add(m[g]);
            (a, d, c) = (d, c, b);
            b = b.wrapping_add(x.rotate_left(S[i / 16 * 4 + i % 4]));
        }
        h = [h[0].wrapping_add(a), h[1].wrapping_add(b), h[2].wrapping_add(c), h[3].wrapping_add(d)];
    }
    h.iter().flat_map(|x| x.to_le_bytes()).map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn files_are_named_as_evernote_names_them() {
        assert_eq!(super::md5(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(super::md5(b"The quick brown fox jumps over the lazy dog"), "9e107d9d372bb6826bd81d3542a419d6");
        assert_eq!(super::md5(&[b'a'; 200]), "887f30b43b2867f4a9accceee7d16e6c");
    }
}
