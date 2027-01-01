//! Notes that are files: a folder of Markdown, an Obsidian vault, a Notion export, zipped or not.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rune::{Mark, MarkRange};

use super::{Goes, Into, Note, Refs, Source, Went, html, md, moment, seconds, text_of, zip};
use crate::apps::canvas::open as drawn;
use crate::doc::{Data, Kind, new_id};
use crate::stage::{Column, Stage};
use crate::who::Card;
use crate::words::fold;
use crate::{links, tables, when};

enum At {
    Disk(PathBuf),
    Zip(zip::Entry),
}

struct Page {
    /// Its folders and its name, with `/` between.
    path: String,
    at: At,
    size: u64,
    made: Option<i64>,
    changed: Option<i64>,
}

impl Page {
    fn read(&self) -> Result<Vec<u8>, String> {
        match &self.at {
            At::Disk(p) => std::fs::read(p).map_err(|e| e.to_string()),
            At::Zip(z) => z.read(),
        }
    }

    fn name(&self) -> &str {
        self.path.rsplit('/').next().unwrap_or_default()
    }

    fn dir(&self) -> &str {
        self.path.rsplit_once('/').map_or("", |x| x.0)
    }

    fn end(&self) -> String {
        self.name().rsplit_once('.').map_or(String::new(), |x| x.1.to_ascii_lowercase())
    }

    fn stem(&self) -> &str {
        stem(self.name())
    }
}

fn stem(name: &str) -> &str {
    name.rsplit_once('.').map_or(name, |x| x.0)
}

/// More than this is somebody's whole computer, chosen by mistake.
const MOST: usize = 300_000;

fn walk(dir: &Path, under: &str, out: &mut Vec<Page>, bare: &mut Vec<String>, into: &Into, depth: usize) -> Result<(), String> {
    let mut all: Vec<_> = std::fs::read_dir(dir).map_err(|e| {
        let name = dir.file_name().map_or_else(|| dir.display().to_string(), |n| n.to_string_lossy().into_owned());
        // A Mac asks before an app may look into Documents or iCloud, and somebody said no.
        if e.kind() == std::io::ErrorKind::PermissionDenied { format!("Sandstone isn\u{2019}t allowed to read {name}. Import it again with Choose another folder, and pick it there") } else { format!("{name} could not be read: {e}") }
    })?.flatten().collect();
    all.sort_by_key(|e| natural(&e.file_name().to_string_lossy()));
    // A Mac leaves a hidden file in each folder somebody looked into.
    if !under.is_empty() && all.iter().all(|e| e.file_name().to_string_lossy().starts_with('.')) { bare.push(under.to_owned()) }
    for e in all {
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(kind) = e.file_type() else { continue };
        // Links could lead round in a circle, or out of the folder that was chosen.
        if name.starts_with('.') || kind.is_symlink() || name == "node_modules" {
            continue;
        }
        let path = if under.is_empty() { name } else { format!("{under}/{name}") };
        if kind.is_dir() {
            if depth < 40 { let _ = walk(&e.path(), &path, out, bare, into, depth + 1); }
            continue;
        }
        if out.len() >= MOST {
            return Err("That folder has too many files to be notes. Choose the one with the notes in it".into());
        }
        out.push(disk(e.path(), path));
        if out.len() % 200 == 0 {
            into.looked(out.len());
            if into.stopped().is_err() { return Ok(()) }
        }
    }
    Ok(())
}

fn disk(p: PathBuf, path: String) -> Page {
    let m = std::fs::metadata(&p).ok();
    let at = |t: std::io::Result<SystemTime>| t.ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64);
    Page { path, size: m.as_ref().map_or(0, |m| m.len()), made: m.as_ref().and_then(|m| at(m.created())), changed: m.and_then(|m| at(m.modified())), at: At::Disk(p) }
}

/// "Note 2" before "Note 10".
fn natural(s: &str) -> Vec<(u64, String)> {
    let mut out = vec![(0u64, String::new())];
    let mut digits = false;
    for c in fold(s).chars() {
        if let Some(d) = c.to_digit(10) {
            if !digits { out.push((0, String::new())) }
            let last = out.last_mut().expect("one");
            last.0 = last.0.saturating_mul(10).saturating_add(d.into());
            digits = true;
        } else {
            out.last_mut().expect("one").1.push(c);
            digits = false;
        }
    }
    out
}

/// Notion ends every name with a number of 32 letters.
fn number(name: &str) -> Option<&str> {
    let n = name.get(name.len().checked_sub(32)?..)?;
    n.bytes().all(|b| b.is_ascii_hexdigit()).then_some(n)
}

fn bare(name: &str) -> &str {
    match number(name) {
        Some(n) if name.len() > n.len() => name[..name.len() - 32].trim_end_matches([' ', '-', '_']),
        _ => name,
    }
}

fn percent(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = (b[i] == b'%').then(|| s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())).flatten();
        out.push(hex.unwrap_or(b[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

/// Links that lead out of the notes. `None` for one that says where a file is.
pub fn outside(to: &str) -> Option<Goes> {
    let to = to.trim();
    let scheme = to.split_once(':').map(|x| x.0).filter(|s| s.len() > 1 && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')))?;
    Some(match scheme.to_ascii_lowercase().as_str() {
        // These would run something, or show a file that isn't here.
        "javascript" | "data" | "file" | "vbscript" | "blob" => Goes::Nowhere,
        _ => Goes::To(to.to_owned()),
    })
}

/// A picture written into the page itself.
pub fn inline(src: &str) -> Option<(String, Vec<u8>)> {
    let (about, data) = src.trim().strip_prefix("data:")?.split_once(',')?;
    let end = about.split(';').next()?.rsplit('/').next()?.split('+').next()?.replace("jpeg", "jpg");
    let bytes = if about.ends_with("base64") {
        rune_base64::STANDARD.decode(data.bytes().filter(|b| !b.is_ascii_whitespace()).collect::<Vec<_>>()).ok()?
    } else {
        percent(data).into_bytes()
    };
    Some((format!("Picture.{end}"), bytes))
}

pub fn linked(before: &str, url: &str) -> Data {
    let n = before.len();
    Data::new(Kind::Text, format!("{before}{url}")).marked(vec![MarkRange::new(n..n + url.len(), Mark::Link(url.to_owned()))])
}

/// A picture that is on the web and not in the notes. Fetching it would tell somebody that the note was read.
pub fn remote(src: &str, words: &str) -> Data {
    let says = if words.trim().is_empty() { "Picture on the web" } else { words.trim() };
    Data::new(Kind::Text, says).marked(vec![MarkRange::new(0..says.len(), Mark::Link(src.to_owned()))])
}

/// All the files, and how to find one from what a note says about it.
struct Library {
    pages: Vec<Page>,
    by_path: HashMap<String, usize>,
    /// The first with this name, wherever it is.
    by_name: HashMap<String, usize>,
    /// Notes by the number Notion gave them.
    by_number: HashMap<String, usize>,
    ids: HashMap<usize, u64>,
    used: HashSet<usize>,
}

fn is_note(end: &str, source: Source) -> bool {
    matches!(end, "md" | "markdown" | "mdown") || (source != Source::Obsidian && matches!(end, "html" | "htm")) || (source == Source::Markdown && end == "txt")
}

/// `a/b/../c` as `a/c`. Never leaves the folder.
fn tidy(dir: &str, to: &str) -> String {
    let mut out: Vec<&str> = if to.starts_with('/') { Vec::new() } else { dir.split('/').filter(|p| !p.is_empty()).collect() };
    for p in to.split('/') {
        match p {
            "" | "." => {}
            ".." => { out.pop(); }
            p => out.push(p),
        }
    }
    out.join("/")
}

impl Library {
    fn find(&self, dir: &str, to: &str) -> Option<usize> {
        let to = to.split(['#', '?']).next().unwrap_or(to);
        for to in [percent(to), to.to_owned()] {
            if to.trim().is_empty() { return None }
            for at in [tidy(dir, &to), tidy("", &to)] {
                if let Some(i) = self.by_path.get(&fold(&at)) { return Some(*i) }
            }
            if let Some(i) = self.by_name.get(&fold(to.rsplit('/').next().unwrap_or(&to))) { return Some(*i) }
        }
        None
    }

    /// A note by what `[[` said: its name, or the end of its path.
    fn note(&self, dir: &str, name: &str) -> Option<u64> {
        let name = name.trim().trim_end_matches(".md");
        let to = |i: &usize| self.ids.get(i).copied();
        [tidy(dir, name), tidy("", name)].iter().find_map(|p| self.by_path.get(&fold(&format!("{p}.md"))).and_then(to))
            .or_else(|| self.by_name.get(&fold(&format!("{}.md", name.rsplit('/').next().unwrap_or(name)))).and_then(to))
    }
}

struct Here<'a> {
    into: &'a mut Into,
    all: &'a mut Library,
    dir: String,
}

impl Here<'_> {
    fn file(&mut self, i: usize, words: &str) -> Option<Data> {
        let p = &self.all.pages[i];
        self.all.used.insert(i);
        if p.size > crate::store::MOST_KEPT {
            self.into.leave(format!("{}, a file over {}", p.name(), crate::store::MOST_WORDS));
            return None;
        }
        match p.read() {
            Ok(b) => Some(self.into.file(p.name(), b, words)),
            Err(_) => {
                self.into.leave(format!("{}, which could not be read", p.name()));
                None
            }
        }
    }
}

impl Refs for Here<'_> {
    fn media(&mut self, src: &str, words: &str) -> Option<Data> {
        if let Some((name, bytes)) = inline(src) {
            return Some(self.into.file(&name, bytes, words));
        }
        if src.starts_with("http://") || src.starts_with("https://") {
            return Some(remote(src, words));
        }
        let i = self.all.find(&self.dir, src)?;
        if self.all.ids.contains_key(&i) {
            return None;
        }
        self.file(i, words)
    }

    fn link(&mut self, to: &str) -> Goes {
        // Notion says where a page is on its site when the page is somewhere else in the export.
        if to.contains("notion.so/") || to.contains("notion.site/") || to.starts_with('/') {
            let last = to.split(['?', '#']).next().unwrap_or(to).rsplit(['/', '-']).next().unwrap_or("");
            if let Some(id) = number(last).and_then(|n| self.all.by_number.get(n)).and_then(|i| self.all.ids.get(i)) {
                return Goes::To(links::address(*id));
            }
        }
        if let Some(o) = outside(to) {
            return o;
        }
        let Some(i) = self.all.find(&self.dir, to) else { return Goes::Nowhere };
        if let Some(id) = self.all.ids.get(&i) {
            return Goes::To(links::address(*id));
        }
        if self.all.pages[i].end() == "csv" && !self.all.used.contains(&i) {
            return Goes::Nowhere;
        }
        // Linked twice, it is still one file, under the first.
        if self.all.used.contains(&i) { Goes::Nowhere } else { self.file(i, "").map_or(Goes::Nowhere, Goes::File) }
    }

    fn wiki(&mut self, name: &str) -> Option<String> {
        self.all.note(&self.dir, name).map(links::address)
    }
}

/// A database of Notion's: what its pages say about themselves.
#[derive(Default)]
struct Table {
    names: Vec<String>,
    columns: Vec<Column>,
    /// The one that is the date of a note.
    date: Option<String>,
}

impl Table {
    fn read(rows: &[Vec<String>]) -> Table {
        let names = rows.first().cloned().unwrap_or_default();
        // With no plain date, the day of the next step is the one to know about.
        let next = |n: &String| { let n = fold(n); n.trim().ends_with(" date") && ["next", "follow", "due"].iter().any(|w| n.contains(w)) };
        let date = names.iter().find(|n| says(n) == Says::Date).or_else(|| names.iter().find(|n| next(n))).cloned();
        let mut t = Table { names, columns: Vec::new(), date };
        if let Some(i) = t.names.iter().position(|n| says(n) == Says::Status) {
            for v in rows.iter().skip(1).filter_map(|r| r.get(i)) { t.column(v) }
        }
        t
    }

    fn column(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() || self.columns.iter().any(|c| c.name == name) { return }
        self.columns.push(Column { id: format!("c{:x}", new_id() >> 32), name: name.into(), stage: stage_of(name) });
    }
}

/// The teamspaces of a whole workspace: folders at the top that are no page themselves. A page is a file beside its folder.
fn teamspaces(pages: &[Page], source: Source) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in pages.iter().filter(|p| is_note(&p.end(), source) || p.end() == "csv") {
        let Some((top, _)) = p.path.split_once('/') else {
            if p.path == "index.html" { continue }
            return Vec::new();
        };
        if number(top).is_some() { return Vec::new() }
        let top = top.trim();
        // What is only one's own stays where it is imported to.
        if !matches!(fold(top).as_str(), "private & shared" | "private" | "shared") && !out.iter().any(|t| t == top) { out.push(top.into()) }
    }
    out
}

pub fn read(source: Source, from: &[PathBuf], into: &mut Into) -> Went {
    let (mut pages, mut empty) = (Vec::new(), Vec::new());
    let mut vault = source == Source::Obsidian;
    for p in from {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if p.is_dir() {
            vault |= source == Source::Markdown && p.join(".obsidian").is_dir();
            walk(p, if from.len() > 1 { &name } else { "" }, &mut pages, &mut empty, into, 0)?;
            into.stopped()?;
        } else if name.to_ascii_lowercase().ends_with(".zip") {
            let mut all = zip::open(p).map_err(|e| format!("{name} could not be read: {e}"))?;
            all.sort_by_key(|e| natural(&e.name));
            pages.extend(all.into_iter().filter(|e| !e.name.split('/').any(|p| p.starts_with('.'))).map(|e| {
                let (path, size, changed) = (e.name.trim_start_matches('/').to_owned(), e.size, e.time.map(|t| t - into.offset));
                Page { path, size, made: None, changed, at: At::Zip(e) }
            }));
        } else {
            // Pictures beside a file that was chosen can be found, though nothing else is taken from there.
            pages.push(disk(p.clone(), name));
        }
    }
    let notion = source == Source::Notion || pages.iter().filter(|p| is_note(&p.end(), source)).take(20).filter(|p| number(p.stem()).is_some()).count() > 3;
    if source == Source::Markdown && from.len() == 1 && from[0].is_file() && pages.len() == 1 && let Some(dir) = from[0].parent() {
        beside(dir, &mut pages);
    }
    // One folder around everything is only how it was packed.
    while let Some((top, _)) = pages.first().and_then(|p| p.path.split_once('/')).map(|(a, b)| (format!("{a}/"), b)) {
        if from.len() > 1 || pages.iter().any(|p| !p.path.starts_with(&top)) || (vault && source == Source::Obsidian && from[0].is_dir()) { break }
        for p in &mut pages { p.path.drain(..top.len()); }
    }
    let teams = if notion { teamspaces(&pages, source) } else { Vec::new() };
    if !teams.is_empty() { into.spaces(teams); }
    let csvs: HashSet<String> = pages.iter().filter(|p| p.end() == "csv").map(|p| p.path.clone()).collect();
    let mut all = Library { by_path: HashMap::new(), by_name: HashMap::new(), by_number: HashMap::new(), ids: HashMap::new(), used: HashSet::new(), pages };
    let mut notes = Vec::new();
    // Folders with notes in them, and notes in the folders under those.
    let mut full: HashSet<String> = HashSet::new();
    for (i, p) in all.pages.iter().enumerate() {
        all.by_path.entry(fold(&p.path)).or_insert(i);
        let e = p.end();
        let note = is_note(&e, source) && !(notion && p.path == "index.html");
        if note {
            let mut d = p.dir();
            while !d.is_empty() && full.insert(d.to_owned()) { d = d.rsplit_once('/').map_or("", |x| x.0); }
            all.ids.insert(i, new_id());
            notes.push(i);
            if let Some(n) = number(p.stem()) { all.by_number.insert(n.to_owned(), i); }
        }
        all.by_name.entry(fold(p.name())).or_insert(i);
        if let (true, Some(n)) = (note, number(p.stem())) { all.by_name.entry(fold(&p.name().replacen(n, "", 1).replace(" .", "."))).or_insert(i); }
    }
    // The table of a database is only a note when its rows are not pages of their own.
    let mut bases: HashMap<String, Table> = HashMap::new();
    let mut lone = Vec::new();
    if notion {
        for i in 0..all.pages.len() {
            let p = &all.pages[i];
            if p.end() != "csv" || (!p.stem().ends_with("_all") && csvs.contains(&format!("{}_all.csv", p.path.trim_end_matches(".csv")))) {
                if p.end() == "csv" { all.used.insert(i); }
                continue;
            }
            let s = p.path.trim_end_matches(".csv").trim_end_matches("_all");
            let dir = [s.to_owned(), tidy(p.dir(), bare(s.rsplit('/').next().unwrap_or(s)))].into_iter().find(|d| full.contains(d));
            all.used.insert(i);
            match (dir, p.read()) {
                (Some(d), Ok(b)) => {
                    let t = text_of(b);
                    bases.insert(d, Table::read(&csv(&t, ',')));
                }
                (None, Ok(_)) => lone.push(i),
                _ => {}
            }
        }
    }
    let canvases: Vec<usize> = if notion { Vec::new() } else { (0..all.pages.len()).filter(|i| all.pages[*i].end() == "canvas").collect() };
    if notes.is_empty() && lone.is_empty() && canvases.is_empty() {
        return Err(super::End::Failed(match source {
            Source::Notion => "There are no pages in that file. In Notion, choose Export, then Markdown and CSV".into(),
            Source::Obsidian => "There are no notes in that folder. Choose the folder of your vault".into(),
            _ => "There are no Markdown files there".into(),
        }));
    }
    into.found(notes.len() + lone.len());
    // The columns of a board have to be known before its first note.
    for (n, i) in notes.iter().enumerate() {
        if bases.is_empty() || n % 200 == 0 && into.stop.load(std::sync::atomic::Ordering::Relaxed) { break }
        let p = &all.pages[*i];
        let Some(t) = bases.get_mut(p.dir()).filter(|t| t.names.iter().any(|n| says(n) == Says::Status)) else { continue };
        let Ok(b) = p.read() else { continue };
        let text = text_of(b);
        for (k, v) in about(&text, &t.names).0 {
            if says(&k) == Says::Status { t.column(&v) }
        }
    }
    for (d, t) in &mut bases {
        t.columns.sort_by_key(|c| c.stage as u8);
        if !t.columns.is_empty() { into.columns(&folders(d, notion), t.columns.clone()); }
    }
    let offset = into.offset;
    for (n, i) in notes.into_iter().enumerate() {
        let p = &all.pages[i];
        let (dir, name, end, made, changed) = (p.dir().to_owned(), p.stem().to_owned(), p.end(), p.made, p.changed);
        let text = match p.read() {
            Ok(b) => text_of(b),
            Err(e) => {
                into.leave(format!("{}: {e}", p.path));
                continue;
            }
        };
        let own = if notion { bare(&name) } else { &name }.to_owned();
        let mut note = Note { id: all.ids[&i], title: own.clone(), edited: changed, created: made, folder: folders(&dir, notion), place: n as f64 + 1.0, ..Note::default() };
        // A page with pages in it is a folder here, and itself the first note there.
        let inner = [&name, &own].into_iter().map(|n| tidy(&dir, n)).find(|d| full.contains(d));
        if notion && inner.is_some() { note.folder.push(if own.is_empty() { "Untitled".into() } else { own.clone() }); }
        if notion { (note.edited, note.created) = (None, None); }
        let mut here = Here { into: &mut *into, all: &mut all, dir: dir.clone() };
        if matches!(end.as_str(), "html" | "htm") {
            let body = text.find("<body").map_or(&text[..], |i| &text[i..]);
            let body = body.find("<table class=\"properties\"").and_then(|a| body[a..].find("</table>").map(|b| body[..a].to_owned() + &body[a + b + 8..])).unwrap_or_else(|| body.to_owned());
            note.blocks = html::blocks(&body, &mut here);
            if let Some(t) = text.find("<title>").and_then(|a| text[a + 7..].split("</title>").next()).map(html::entities).filter(|t| !t.trim().is_empty()) { note.title = t.trim().into(); }
        } else if end == "txt" {
            note.blocks = text.lines().filter(|l| !l.trim().is_empty()).map(|l| Data::new(Kind::Text, l.trim_end())).collect();
        } else {
            let (front, mut body) = md::front(&text);
            // What is known of it stands above its words, in a table of its own.
            let mut facts: Vec<Vec<Data>> = Vec::new();
            let person = front.iter().any(|(k, v)| k == "person" && v.first().is_some_and(|v| v == "true"));
            if person { note.card = Some(Box::default()) }
            // An event says it right after its date.
            let when = front.iter().find(|x| matches!(x.0.as_str(), "date" | "due")).and_then(|x| moment(x.1.first()?, when::today(offset))).map(|d| d.0);
            for (k, v) in front {
                let one = v.first().map(String::as_str).unwrap_or_default();
                match k.as_str() {
                    "person" if person => {}
                    "does" | "phone" | "email" if person => {
                        let c = note.card.get_or_insert_default();
                        *match k.as_str() { "does" => &mut c.does, "phone" => &mut c.phone, _ => &mut c.mail } = Card::clean(one);
                    }
                    "tags" | "tag" | "keywords" => note.tags.extend(v.iter().flat_map(|t| t.split(',')).map(|t| t.trim().to_owned())),
                    "title" if !one.is_empty() => note.title = one.into(),
                    "created" | "date created" | "created_at" | "creation date" => note.created = seconds(one, offset).or(note.created),
                    "edited" | "updated" | "modified" | "date modified" | "last modified" | "updated_at" => note.edited = seconds(one, offset).or(note.edited),
                    "date" | "due" => note.date = moment(one, when::today(offset)).map(|d| d.0),
                    "ends" | "end" | "repeats" | "repeat" | "until" | "except" | "reminder" if let Some(d) = when && note.times.read_line(&k, &v.join(", "), d, when::today(offset)) => {}
                    "pinned" => note.pinned = one == "true" || one == "yes",
                    "status" => note.status = usual(one),
                    // Settings of the other app say nothing here.
                    "cssclass" | "cssclasses" | "aliases" | "alias" | "publish" | "permalink" | "kanban-plugin" | "excalidraw-plugin" => {}
                    _ if !one.is_empty() => facts.push(property(&k, &v.join(", "), &mut here)),
                    _ => {}
                }
            }
            let first = body.trim_start().lines().next().unwrap_or("").trim();
            if let Some(h) = first.strip_prefix("# ") {
                let mut held = Vec::new();
                let h = md::words(h.trim_end_matches('#'), &mut here, &mut held).text;
                // In Obsidian the name of the file is the title. Everywhere else the first line is.
                let same = fold(&h) == fold(&note.title);
                if !h.is_empty() && (same || !vault) {
                    note.title = h;
                    body = &body.trim_start()[first.len()..];
                    note.blocks.extend(held);
                }
            }
            let mut given = Vec::new();
            if let Some(t) = bases.get(&dir) {
                let (all, rest) = about(body, &t.names);
                body = rest;
                for (k, v) in all {
                    match says(&k) {
                        Says::Tags => given.extend(v.split(',').map(|t| t.trim().to_owned())),
                        Says::Status => note.status = t.columns.iter().find(|c| c.name == v).map(|c| c.id.clone()),
                        _ if t.date.as_ref() == Some(&k) && note.date.is_none() && moment(&v, when::today(offset)).is_some() => note.date = moment(&v, when::today(offset)).map(|d| d.0),
                        Says::Created => note.created = seconds(&v, offset),
                        Says::Edited => note.edited = seconds(&v, offset),
                        _ if v.is_empty() => {}
                        _ => facts.push(property(&k, &v, &mut here)),
                    }
                }
            }
            if !facts.is_empty() { note.blocks.extend(tables::facts(facts)) }
            note.tags.extend(given);
            note.blocks.extend(md::blocks(body, &mut here));
            if vault || source == Source::Obsidian { note.tags.extend(hashes(&note.blocks)); }
        }
        into.note(note)?;
    }
    for i in lone {
        let p = &all.pages[i];
        let (title, folder) = (bare(p.stem().trim_end_matches("_all")).to_owned(), folders(p.dir(), notion));
        let Ok(b) = p.read() else { continue };
        let rows = csv(&text_of(b.clone()), ',');
        let blocks = if rows.len() > 400 || rows.first().is_some_and(|r| r.len() > tables::MOST_COLS) {
            vec![into.file(p.name(), b, "")]
        } else {
            tables::table(rows.into_iter().map(|r| r.into_iter().map(|c| Data::new(Kind::Text, c)).collect()).collect())
        };
        into.note(Note { title, folder, blocks, ..Note::default() })?;
    }
    for i in canvases {
        let p = &all.pages[i];
        all.used.insert(i);
        let (name, dir) = (p.stem().to_owned(), p.dir().to_owned());
        let Ok(b) = p.read() else {
            into.leave(format!("{}, which could not be read", p.name()));
            continue;
        };
        // Anything that is neither a note nor a picture comes as a note of its own when no other shows it, and its name says
        // which it is.
        let mut file = |f: &str| {
            let name = f.rsplit('/').next().unwrap_or(f).to_owned();
            let Some(i) = all.find("", f).or_else(|| all.find(&dir, f)) else { return drawn::Shows::Words(name) };
            if let Some(id) = all.ids.get(&i) { return drawn::Shows::Note(*id) }
            let pictured = name.rsplit_once('.').is_some_and(|(_, e)| crate::pictures::ENDS.contains(&e.to_lowercase().as_str()));
            if !pictured { return drawn::Shows::Words(name) }
            match (Here { into: &mut *into, all: &mut all, dir: String::new() }).file(i, "").map(|d| d.kind) {
                Some(Kind::Picture(p)) => drawn::Shows::Picture(p.file, name),
                _ => drawn::Shows::Words(name),
            }
        };
        match drawn::read(&text_of(b), &mut file, &plain) {
            Some((things, lost)) => {
                into.canvas(&name, &folders(&dir, false), things)?;
                if lost > 0 { into.leave(format!("{} on the canvas {name}, because {} to a whole group", if lost == 1 { "An arrow".to_owned() } else { format!("{lost} arrows") }, if lost == 1 { "it leads" } else { "they lead" })); }
            }
            None => into.leave(format!("{name}.canvas, which isn\u{2019}t a canvas")),
        }
    }
    // What was kept with the notes and that none of them shows.
    let loose: Vec<usize> = (0..all.pages.len()).filter(|i| !all.used.contains(i) && !all.ids.contains_key(i) && !(notion && all.pages[*i].name() == "index.html")).collect();
    if vault {
        // Obsidian lists them between the notes. Here each is a note with the file in it, in the same folder.
        into.found(all.ids.len() + loose.len());
        let first = all.ids.len();
        for (n, i) in loose.into_iter().enumerate() {
            let p = &all.pages[i];
            let (title, folder, edited, created) = (p.stem().to_owned(), folders(p.dir(), false), p.changed, p.made);
            let Some(file) = (Here { into: &mut *into, all: &mut all, dir: String::new() }).file(i, "") else { continue };
            into.note(Note { title, folder, edited, created, blocks: vec![file], place: (first + n) as f64 + 1.0, ..Note::default() })?;
        }
        for d in empty { into.folder(&folders(&d, false)); }
    } else if !loose.is_empty() && notion {
        let mut here = Here { into: &mut *into, all: &mut all, dir: String::new() };
        let blocks = loose.into_iter().filter_map(|i| here.file(i, "")).collect();
        into.note(Note { title: "Files that no note shows".into(), blocks, ..Note::default() })?;
    } else if !loose.is_empty() && from.iter().any(|p| !p.is_file()) {
        into.leave(if loose.len() == 1 { format!("{}, which no note shows", all.pages[loose[0]].name()) } else { format!("{} files that no note shows", crate::side::thousands(loose.len())) });
    }
    Ok(())
}

/// Words that are Markdown, for a card that has no bold and no lists.
fn plain(text: &str) -> String {
    struct Far;
    impl Refs for Far {
        fn media(&mut self, src: &str, words: &str) -> Option<Data> {
            Some(Data::new(Kind::Text, if words.trim().is_empty() { src } else { words }))
        }
        fn link(&mut self, to: &str) -> Goes {
            outside(to).unwrap_or(Goes::Nowhere)
        }
    }
    md::blocks(text, &mut Far).into_iter().map(|d| {
        let mut t = d.text;
        let mut links: Vec<(usize, &str)> = d.marks.iter().filter_map(|m| Some((m.end, m.mark.link_url()?))).collect();
        links.sort_by_key(|l| std::cmp::Reverse(l.0));
        // Where a link leads would be lost.
        for (at, url) in links {
            if !t[..at].ends_with(url) { t.insert_str(at, &format!(" ({url})")) }
        }
        match d.kind {
            Kind::Bullet(_) => format!("- {t}"),
            Kind::Todo { done, .. } => format!("{} {t}", if done { "[x]" } else { "[ ]" }),
            _ => t,
        }
    }).collect::<Vec<_>>().join("\n").trim().to_owned()
}

/// Files that may be shown by the one that was chosen: those next to it and in the folders there, but not every note.
fn beside(dir: &Path, pages: &mut Vec<Page>) {
    let mut near = Vec::new();
    let Ok(all) = std::fs::read_dir(dir) else { return };
    for e in all.flatten().take(2000) {
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(kind) = e.file_type() else { continue };
        if name.starts_with('.') { continue }
        if kind.is_file() {
            near.push(disk(e.path(), name));
        } else if kind.is_dir() {
            for e in std::fs::read_dir(e.path()).into_iter().flatten().flatten().take(2000).filter(|e| e.file_type().is_ok_and(|t| t.is_file())) {
                near.push(disk(e.path(), format!("{name}/{}", e.file_name().to_string_lossy())));
            }
        }
    }
    let have = pages[0].path.clone();
    pages.extend(near.into_iter().filter(|p| p.path != have && !is_note(&p.end(), Source::Markdown)));
}

fn folders(dir: &str, notion: bool) -> Vec<String> {
    dir.split('/').filter(|p| !p.is_empty()).map(|p| if notion { bare(p) } else { p }.to_owned()).collect()
}

/// Notion's own names for things that notes have here.
#[derive(PartialEq)]
enum Says {
    Tags,
    Status,
    Date,
    Created,
    Edited,
    Else,
}

fn says(name: &str) -> Says {
    match fold(name).trim() {
        "tags" | "tag" | "labels" | "label" => Says::Tags,
        "status" | "stage" | "state" => Says::Status,
        "date" | "due" | "due date" | "deadline" | "when" | "day" => Says::Date,
        "created" | "created time" | "created at" | "date created" => Says::Created,
        "last edited" | "last edited time" | "updated" | "edited" | "last updated" => Says::Edited,
        _ => Says::Else,
    }
}

fn stage_of(name: &str) -> Stage {
    let n = fold(name);
    let has = |all: &[&str]| all.iter().any(|w| n.contains(w));
    if has(&["not started", "backlog", "todo", "to do", "to-do", "idea", "later", "next"]) { Stage::Backlog }
    else if has(&["review", "waiting", "blocked", "test", "feedback"]) { Stage::Review }
    else if n.starts_with("not ") || has(&["done", "complete", "ship", "finish", "closed", "archiv", "published", "cancel", "won", "lost", "paying", "paid", "reject", "declin"]) { Stage::Done }
    else if has(&["progress", "doing", "started", "active", "now", "working", "emailed", "contacted", "followed", "replied", "booked", "sent", "demo", "trial", "call"]) { Stage::Doing }
    else { Stage::Backlog }
}

/// The column of a usual board with this name or number.
fn usual(s: &str) -> Option<String> {
    crate::stage::usual().iter().find(|c| c.id == s || fold(&c.name) == fold(s)).map(|c| c.id.clone())
}

/// `Name: value` lines at the top of a page in a database, and the rest of the page.
fn about<'a>(text: &'a str, names: &[String]) -> (Vec<(String, String)>, &'a str) {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut at = 0;
    for l in text.split_inclusive('\n') {
        let t = l.trim();
        if t.is_empty() || (out.is_empty() && t.starts_with("# ")) {
            if !out.is_empty() { break }
            at += l.len();
            continue;
        }
        match t.split_once(": ").or_else(|| t.strip_suffix(':').map(|k| (k, ""))).filter(|(k, _)| names.iter().any(|n| n == k)) {
            Some((k, v)) => out.push((k.to_owned(), v.trim().to_owned())),
            None => break,
        }
        at += l.len();
    }
    if out.is_empty() { (out, text) } else { (out, &text[at..]) }
}

/// "Owner" and "Mila", with links to the pages it names.
fn property(name: &str, value: &str, refs: &mut dyn Refs) -> Vec<Data> {
    let mut c = name.chars();
    let name: String = c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default();
    let mut d = Data::new(Kind::Text, "");
    let mut rest = value;
    // `Harbour (../Projects/Harbour%20….md), Pier (…)`, how a page names other pages.
    // A name can have brackets too, and a page that wasn't exported is named by where it is on Notion's site.
    let page = |s: &str| s.ends_with(".md") || s.starts_with("https://www.notion.so/");
    while let Some((i, j)) = rest.match_indices(')').find_map(|(j, _)| rest[..j].rfind(" (").map(|i| (i, j)).filter(|(i, j)| page(&rest[i + 2..*j]))) {
        let (says, to) = (&rest[..i], &rest[i + 2..j]);
        let from = d.text.len() + says.len() - says.trim_start_matches([',', ' ']).len();
        d.text.push_str(says);
        if let Goes::To(url) = refs.link(to) { d.marks.push(MarkRange::new(from..d.text.len(), Mark::Link(url))) }
        rest = &rest[j + 1..];
    }
    let mut held = Vec::new();
    let v = md::words(rest, refs, &mut held);
    let by = d.text.len();
    d.text.push_str(&v.text);
    d.marks.extend(v.marks.into_iter().map(|m| MarkRange::new(m.start + by..m.end + by, m.mark)));
    vec![Data::new(Kind::Text, name), d]
}

/// Tags that Obsidian finds in the words: `#garden`, `#garden/roses`, and not `#1`.
fn hashes(blocks: &[Data]) -> Vec<String> {
    let mut out = Vec::new();
    for d in blocks.iter().filter(|d| !matches!(d.kind, Kind::Code)) {
        for (i, _) in d.text.match_indices('#') {
            if d.text[..i].chars().next_back().is_some_and(|c| !c.is_whitespace()) || d.marks.iter().any(|m| m.start <= i && i < m.end && (m.mark == Mark::Code || m.mark.link_url().is_some())) {
                continue;
            }
            let t: String = d.text[i + 1..].chars().take_while(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '/')).collect();
            if t.chars().any(|c| !c.is_ascii_digit()) && !t.is_empty() { out.push(t) }
        }
    }
    out
}

/// Rows of a .csv, with quotes and lines inside cells, and `by` between them.
pub fn csv(s: &str, by: char) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut cell, mut quoted) = (Vec::new(), Vec::new(), String::new(), false);
    let mut it = s.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' if quoted && it.peek() == Some(&'"') => { it.next(); cell.push('"') }
            '"' if quoted || cell.is_empty() => quoted = !quoted,
            c if c == by && !quoted => row.push(std::mem::take(&mut cell)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
    rows
}
