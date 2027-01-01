//! Everything as files that any other app can read: a folder of Markdown, with pictures and files beside it.
//!
//! It is written on a thread of its own, one note at a time. What is written here is read back by `bring`, and a
//! test does both and compares.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use rune::{FileDialogOptions, Mark, Tx};

use crate::app::App;
use crate::apps::Id;
use crate::apps::canvas::{Canvas, Thing, What, open as drawn_file, words};
use crate::apps::inset::Inset;
use crate::doc::{Data, HIGHLIGHT, Kind};
use crate::stage::{self, Column};
use crate::store::{Folder, Hand, Head};
use crate::tags::many;
use crate::{links, when};

pub struct Exporting {
    done: Receiver<Result<Told, String>>,
}

pub struct Told {
    pub notes: usize,
    pub to: PathBuf,
    /// Files that could not be read.
    pub missing: usize,
}

/// What the thread needs to know, as it was when it began.
struct All {
    notes: Vec<Head>,
    folders: Vec<Folder>,
    /// The name of each space, when there are several.
    spaces: Option<HashMap<crate::spaces::Id, String>>,
    canvases: Vec<Canvas>,
    offset: i64,
    /// The names of everybody some task could be for.
    people: HashMap<i64, String>,
}

/// Asks where, then writes.
pub fn open(s: &mut App, tx: &mut Tx) {
    if s.exporting.is_some() {
        s.say("An export is already running", None, tx);
        return;
    }
    if !s.notes.iter().any(|h| h.trashed.is_none()) {
        s.say("There are no notes to export", None, tx);
        return;
    }
    let o = FileDialogOptions { title: "Choose where to put your notes".into(), ..FileDialogOptions::default() };
    tx.open_folder(o, |s: &mut App, answer, tx| match answer {
        Ok(Some(p)) => begin(s, &p, tx),
        Ok(None) => {}
        Err(_) => s.say("The window for choosing a folder did not open", None, tx),
    });
}

pub fn begin(s: &mut App, at: &Path, tx: &mut Tx) {
    s.save_now();
    let spaces = (!s.spaces.is_empty()).then(|| std::iter::once((None, "Personal".to_owned())).chain(s.spaces.iter().map(|x| (Some(x.id), x.name.clone()))).collect());
    // A private folder is among the others of its space.
    let notes = s.notes.iter().filter(|h| h.trashed.is_none()).map(|h| crate::store::Head { space: s.around(h.space), ..h.clone() }).collect();
    let folders = s.folders.iter().map(|f| Folder { space: s.around(f.space), ..f.clone() }).collect();
    let all = All { notes, folders, spaces, canvases: s.apps.canvas.all.clone(), offset: s.offset, people: s.all_spaces().flat_map(|x| crate::given::in_space(s, x)).map(|p| (p, s.person(p).map_or_else(|| s.called(p), |p| p.name.clone()))).collect() };
    let (hand, wake, at) = (s.saver.hand(), s.saver.waker(), at.to_owned());
    let (tell, done) = channel();
    s.say(format!("Exporting {}", many(all.notes.len())), None, tx);
    std::thread::Builder::new().name("export".into()).spawn(move || {
        let _ = tell.send(write(&all, &hand, &at));
        if let Some(w) = wake { w() }
    }).expect("a thread for writing notes out");
    s.exporting = Some(Exporting { done });
}

pub fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let Some(Ok(end)) = s.exporting.as_ref().map(|e| e.done.try_recv()) else { return false };
    s.exporting = None;
    let words = match end {
        Ok(t) => {
            let name = t.to.file_name().unwrap_or_default().to_string_lossy();
            let missing = match t.missing { 0 => String::new(), 1 => ". One file could not be read".into(), n => format!(". {n} files could not be read") };
            format!("{} {} in \u{201c}{name}\u{201d}{missing}", many(t.notes), if t.notes == 1 { "is" } else { "are" })
        }
        Err(e) => format!("The export stopped. {e}"),
    };
    s.say_for(words, None, 12.0, tx);
    true
}

/// Windows has these for printers and the like, and no file can have them, whatever its ending.
pub(crate) fn reserved(name: &str) -> bool {
    let low = name.split('.').next().unwrap_or_default().trim_end().to_lowercase();
    matches!(low.as_str(), "con" | "prn" | "aux" | "nul") || (low.len() == 4 && (low.starts_with("com") || low.starts_with("lpt")) && low.ends_with(|c: char| c.is_ascii_digit()))
}

/// Names in one folder, none of them twice. Some computers see no difference between "a" and "A".
#[derive(Default)]
struct Names(HashSet<String>);

impl Names {
    fn take(&mut self, name: &str, end: &str) -> String {
        let mut clean: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|#^[]".contains(c) { ' ' } else { c }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
        // As long as a disk allows, with room for a number and an ending.
        let mut cut = clean.len().min(120);
        while !clean.is_char_boundary(cut) { cut -= 1 }
        clean.truncate(cut);
        let clean = clean.trim_matches(|c: char| c == '.' || c == ' ');
        // Windows keeps these for itself.
        let clean = if clean.is_empty() { "Untitled".to_owned() } else if reserved(clean) { format!("{clean} note") } else { clean.to_owned() };
        for n in 1.. {
            let one = if n == 1 { format!("{clean}{end}") } else { format!("{clean} {n}{end}") };
            if self.0.insert(one.to_lowercase()) { return one }
        }
        unreachable!("there is always a next number")
    }
}

fn say(e: &std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::StorageFull => "The disk is full".into(),
        std::io::ErrorKind::PermissionDenied => "That folder can\u{2019}t be written to".into(),
        _ => e.to_string(),
    }
}

fn write(all: &All, hand: &Hand, at: &Path) -> Result<Told, String> {
    let day = when::today(all.offset);
    let (y, m, d) = when::date(day);
    let base = format!("Sandstone export {y}-{m:02}-{d:02}");
    // Never into a folder that is there already.
    let to = (1..1000).map(|n| at.join(if n == 1 { base.clone() } else { format!("{base} {n}") })).find_map(|p| match fs::create_dir(&p) {
        Ok(()) => Some(Ok(p)),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => None,
        Err(e) => Some(Err(say(&e))),
    }).ok_or("That folder has too many exports")??;
    let mut names: HashMap<Vec<String>, Names> = HashMap::new();
    let files_in = names.entry(Vec::new()).or_default().take("Files", "");
    // Where each folder and note goes, before the first is written, so that links know.
    let mut dirs: HashMap<u64, Vec<String>> = HashMap::new();
    let mut tops: HashMap<crate::spaces::Id, Vec<String>> = HashMap::new();
    let mut order: Vec<&Folder> = all.folders.iter().collect();
    order.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    if let Some(s) = &all.spaces {
        let mut s: Vec<_> = s.iter().collect();
        s.sort();
        for (id, name) in s {
            let one = names.entry(Vec::new()).or_default().take(name, "");
            tops.insert(*id, vec![one]);
        }
    }
    let known: HashSet<u64> = all.folders.iter().map(|f| f.id).collect();
    loop {
        let had = dirs.len();
        for f in &order {
            if dirs.contains_key(&f.id) { continue }
            let up = match f.parent.filter(|p| known.contains(p)) {
                Some(p) => match dirs.get(&p) { Some(d) => d.clone(), None => continue },
                None => tops.get(&f.space).cloned().unwrap_or_default(),
            };
            let one = names.entry(up.clone()).or_default().take(&f.name, "");
            dirs.insert(f.id, [up, vec![one]].concat());
        }
        if dirs.len() == had { break }
    }
    let mut places: HashMap<u64, Vec<String>> = HashMap::new();
    for h in &all.notes {
        let dir = h.folder.and_then(|f| dirs.get(&f).cloned()).unwrap_or_else(|| tops.get(&h.space).cloned().unwrap_or_default());
        let one = names.entry(dir.clone()).or_default().take(&h.title, ".md");
        places.insert(h.id, [dir, vec![one]].concat());
    }
    for d in dirs.values().chain(tops.values()) {
        fs::create_dir_all(to.join(d.iter().collect::<PathBuf>())).map_err(|e| say(&e))?;
    }
    let mut told = Told { notes: 0, to: to.clone(), missing: 0 };
    let mut held: HashMap<u64, String> = HashMap::new();
    let mut file_names = Names::default();
    for h in &all.notes {
        let blocks: Vec<Data> = hand.load(h.id)?.into_iter().map(|x| x.0).collect();
        let here = &places[&h.id];
        for d in &blocks {
            let (file, name, end) = match d.kind {
                Kind::Picture(p) => (p.file, if h.title.trim().is_empty() { "Picture" } else { h.title.as_str() }, None),
                Kind::File(a) => (a.file, d.text.as_str(), Some(a.end)),
                _ => continue,
            };
            if held.contains_key(&file) { continue }
            let Ok(bytes) = hand.file(file) else {
                told.missing += 1;
                continue;
            };
            let end = end.map_or_else(|| format!(".{}", kind_of(&bytes)), |e| if e.as_str().is_empty() { String::new() } else { format!(".{}", e.as_str()) });
            let one = file_names.take(name, &end);
            if held.is_empty() { fs::create_dir_all(to.join(&files_in)).map_err(|e| say(&e))?; }
            fs::write(to.join(&files_in).join(&one), bytes).map_err(|e| say(&e))?;
            held.insert(file, one);
        }
        let path = |target: &[String]| relative(&here[..here.len() - 1], target);
        let words = page(h, &blocks, all, &|to| match to {
            Away::Note(id) => places.get(&id).map(|p| path(p)),
            Away::Person => None,
            Away::File(id) => held.get(&id).map(|f| path(&[files_in.clone(), f.clone()])),
            Away::Inset(x) => {
                if let Some(c) = all.canvases.iter().find(|c| x.app == Id::Canvas && c.id == x.of) { return drawing(c, all, hand) }
                Some(shown(x, all, &|id| places.get(&id).map(|p| path(p))))
            }
        });
        let p = to.join(here.iter().collect::<PathBuf>());
        fs::write(&p, words).map_err(|e| say(&e))?;
        // So that a list of files sorted by day is in the order of the notes.
        if let Ok(f) = fs::File::options().write(true).open(&p) {
            let _ = f.set_modified(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(h.edited.max(0) as u64));
        }
        told.notes += 1;
    }
    let things: Vec<(&Canvas, Vec<Thing>)> = all.canvases.iter().filter_map(|c| Some((c, hand.things(c.id).ok().filter(|t| !t.is_empty())?))).collect();
    // Pictures that are only on a canvas are beside those of notes.
    for (c, t) in &things {
        for (file, name) in t.iter().filter_map(|t| if let What::Picture { file, name, .. } = &t.what { Some((*file, name)) } else { None }) {
            if held.contains_key(&file) { continue }
            let Ok(bytes) = hand.file(file) else {
                told.missing += 1;
                continue;
            };
            let stem = name.rsplit_once('.').map_or(name.as_str(), |n| n.0).trim();
            let one = file_names.take(if stem.is_empty() { &c.name } else { stem }, &format!(".{}", kind_of(&bytes)));
            if held.is_empty() { fs::create_dir_all(to.join(&files_in)).map_err(|e| say(&e))?; }
            fs::write(to.join(&files_in).join(&one), bytes).map_err(|e| say(&e))?;
            held.insert(file, one);
        }
    }
    let file = |id: u64| places.get(&id).map(|p| p.join("/"));
    let picture = |id: u64| held.get(&id).map(|f| format!("{files_in}/{f}"));
    let pictured = |id: u64| all.notes.iter().any(|h| h.id == id && h.picture.is_some());
    let drawn: Vec<(&Canvas, String)> = things.iter().map(|(c, t)| (*c, drawn_file::write(t, &file, &picture, &pictured))).collect();
    if !drawn.is_empty() {
        // Those in a folder are beside its notes. The others are together.
        let mut own: Option<String> = None;
        for (c, words) in drawn {
            let dir = match c.folder.and_then(|f| dirs.get(&f)) {
                Some(d) => d.clone(),
                None => vec![own.get_or_insert_with(|| names.entry(Vec::new()).or_default().take("Canvases", "")).clone()],
            };
            let place = to.join(dir.iter().collect::<PathBuf>());
            fs::create_dir_all(&place).map_err(|e| say(&e))?;
            fs::write(place.join(names.entry(dir).or_default().take(&c.name, ".canvas")), words + "\n").map_err(|e| say(&e))?;
        }
    }
    Ok(told)
}

/// A canvas as the text that makes it again. `None` when nothing is on it.
fn drawing(c: &Canvas, all: &All, hand: &Hand) -> Option<String> {
    let words = words::write(&hand.things(c.id).ok()?, |id| all.notes.iter().find(|h| h.id == id).map(|h| h.title.clone()));
    (!words.is_empty()).then(|| format!("**Canvas, {}**\n\n```canvas\n{words}\n```", escape(&c.name, None)))
}

/// A board or a month as a list of its notes.
fn shown(x: Inset, all: &All, path: &dyn Fn(u64) -> Option<String>) -> String {
    let folder = |id: Option<u64>| all.folders.iter().find(|f| Some(f.id) == id);
    let name = if x.of == 0 { "All folders" } else { folder(x.folder()).map_or("", |f| f.name.as_str()) };
    let mut out = format!("**{}**", escape(&x.words(Some(name).filter(|n| !n.is_empty())), None));
    let inside = |h: &Head| {
        let mut at = folder(h.folder);
        // No folder is deeper than there are folders.
        for _ in 0..=all.folders.len() {
            let Some(f) = at else { break };
            if f.id == x.of { return true }
            at = folder(f.parent);
        }
        x.of == 0
    };
    let mut rows: Vec<(String, &Head)> = Vec::new();
    for h in all.notes.iter().filter(|h| inside(h)) {
        if x.app == Id::Calendar {
            if let Some(first) = h.date {
                // What comes back is there with its next time.
                let today = when::today(all.offset);
                let d = when::Date { day: h.times.next(first, today).filter(|_| h.times.again()).unwrap_or(first.day), ..first };
                let (y, m, day) = when::date(d.day);
                rows.push((format!("{y:04}-{m:02}-{day:02}{}", d.minute.map(|m| format!(" {:02}:{:02}", m / 60, m % 60)).unwrap_or_default()), h));
            }
        } else if let Some(c) = column(h, all) {
            rows.push((c.name.clone(), h));
        }
    }
    let order = |h: &Head| column(h, all).map(|c| c.stage as u8);
    if x.app == Id::Calendar { rows.sort_by(|a, b| a.0.cmp(&b.0)) } else { rows.sort_by(|a, b| order(a.1).cmp(&order(b.1)).then(a.0.cmp(&b.0)).then(a.1.place.total_cmp(&b.1.place))) }
    let mut last = None;
    for (under, h) in &rows {
        out.push_str(if last.is_none() { "\n\n" } else { "\n" });
        if last != Some(under) { out.push_str(&format!("- {}\n", escape(under, None))) }
        last = Some(under);
        let name = escape(crate::library::title(h), None);
        out.push_str(&match path(h.id) { Some(to) => format!("    - [{name}]({to})"), None => format!("    - {name}") });
    }
    out
}

fn column<'a>(h: &Head, all: &'a All) -> Option<&'a Column> {
    let own = h.folder.and_then(|f| all.folders.iter().find(|x| x.id == f)).and_then(|f| f.columns.as_deref());
    own.unwrap_or(stage::usual()).iter().find(|c| Some(&c.id) == h.status.as_ref())
}

pub(crate) fn kind_of(b: &[u8]) -> &'static str {
    match b {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [0xff, 0xd8, ..] => "jpg",
        [b'G', b'I', b'F', ..] => "gif",
        [b'B', b'M', ..] => "bmp",
        [0, 0, 1, 0, ..] => "ico",
        _ if b.get(8..12) == Some(b"WEBP") => "webp",
        _ if b.get(4..12).is_some_and(|x| x == b"ftypavif") => "avif",
        _ if b.get(4..8) == Some(b"ftyp") => "heic",
        _ => "png",
    }
}

/// From one folder to a file, as a link says it.
fn relative(from: &[String], to: &[String]) -> String {
    let same = from.iter().zip(&to[..to.len() - 1]).take_while(|(a, b)| a == b).count();
    let mut out = vec!["..".to_owned(); from.len() - same];
    out.extend(to[same..].iter().map(|p| {
        p.bytes().map(|b| if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
    }));
    out.join("/")
}

pub enum Away {
    Note(u64),
    File(u64),
    /// Somebody with an account.
    Person,
    /// What a board, a month or a drawing shows, as words.
    Inset(Inset),
}

fn stamp(t: i64) -> String {
    let (y, m, d) = when::date(t.div_euclid(86_400));
    let s = t.rem_euclid(86_400);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", s / 3600, s / 60 % 60, s % 60)
}

fn quoted(s: &str) -> String {
    let plain = s.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '/' | ' ')) && s.starts_with(char::is_alphabetic) && s.trim() == s
        && !matches!(s.to_lowercase().as_str(), "true" | "false" | "yes" | "no" | "null" | "on" | "off");
    if plain { s.to_owned() } else { format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")) }
}

fn page(h: &Head, blocks: &[Data], all: &All, away: &dyn Fn(Away) -> Option<String>) -> String {
    let mut out = format!("---\ncreated: {}\nedited: {}\n", stamp(h.created), stamp(h.edited));
    if !h.tags.is_empty() {
        out.push_str("tags:\n");
        for t in &h.tags { out.push_str(&format!("  - {}\n", quoted(t))) }
    }
    if let Some(d) = h.date {
        let (y, m, day) = when::date(d.day);
        out.push_str(&format!("date: {y:04}-{m:02}-{day:02}"));
        if let Some(m) = d.minute { out.push_str(&format!(" {:02}:{:02}", m / 60, m % 60)) }
        out.push('\n');
        out.push_str(&h.times.lines(d));
    }
    if let Some(c) = column(h, all) { out.push_str(&format!("status: {}\n", quoted(&c.name))) }
    if h.pinned { out.push_str("pinned: true\n") }
    if let Some(c) = &h.card {
        out.push_str("person: true\n");
        for (k, v) in [("does", &c.does), ("phone", &c.phone), ("email", &c.mail)] {
            if !v.is_empty() { out.push_str(&format!("{k}: {}\n", quoted(v))) }
        }
    }
    out.push_str("---\n\n");
    let mut blocks = crate::plan::settled(blocks, crate::plan::Now { at: when::now(), offset: all.offset });
    for d in &mut blocks {
        if let Kind::Todo { plan, .. } = d.kind {
            for name in plan.people().filter_map(|p| all.people.get(&p)) { d.text.push_str(&format!(" @{name}")) }
        }
    }
    out.push_str(&markdown(&blocks, all.offset, away));
    out
}

/// `offset` is how far the clock on the wall is from UTC.
pub fn markdown(blocks: &[Data], offset: i64, away: &dyn Fn(Away) -> Option<String>) -> String {
    let mut out = String::new();
    let mut n = [0usize; crate::doc::MAX_LEVEL as usize + 1];
    // An item can't be further in than one step under the one before it.
    let mut deep: Option<usize> = None;
    for (i, d) in blocks.iter().enumerate() {
        let level = d.kind.level().map(|l| (l as usize).min(deep.map_or(0, |d| d + 1)));
        let before = i.checked_sub(1).map(|i| &blocks[i].kind);
        let blank = d.text.trim().is_empty();
        if blank && matches!(d.kind, Kind::Text | Kind::Title | Kind::Heading | Kind::Subheading | Kind::Quote) {
            continue;
        }
        if !out.is_empty() {
            out.push_str(match d.kind {
                Kind::Cell(c) if c.col > 0 => "",
                Kind::Cell(c) if !c.head => "\n",
                Kind::Quote if matches!(before, Some(Kind::Quote)) => "\n>\n",
                _ if level.is_some() && deep.is_some() => "\n",
                _ => "\n\n",
            });
        }
        deep = level;
        match (level, &d.kind) {
            (Some(l), Kind::Number(_)) => {
                n[l] += 1;
                n[l + 1..].fill(0);
            }
            (Some(l), _) => n[l..].fill(0),
            _ => n.fill(0),
        }
        let pad = "    ".repeat(level.unwrap_or(0));
        let item = |sign: &str| format!("{pad}{sign}{}", lines(d, away, &format!("{pad}  ")));
        match d.kind {
            Kind::Title => out.push_str(&format!("# {}", one_line(d, away))),
            Kind::Heading => out.push_str(&format!("## {}", one_line(d, away))),
            Kind::Subheading => out.push_str(&format!("### {}", one_line(d, away))),
            Kind::Text => out.push_str(&start(&lines(d, away, ""))),
            Kind::Quote => out.push_str(&format!("> {}", start(&lines(d, away, "> ")))),
            Kind::Bullet(_) => out.push_str(&item("- ")),
            Kind::Number(_) => out.push_str(&item(&format!("{}. ", n[level.unwrap_or(0)]))),
            Kind::Todo { done, plan, .. } => {
                out.push_str(&item(if done { "- [x] " } else { "- [ ] " }));
                out.push_str(&plan.signs(done, offset));
            }
            Kind::Rule => out.push_str("---"),
            Kind::Code | Kind::Dash | Kind::Plug => {
                let (of, words) = match d.kind { Kind::Dash => (crate::dash::FENCE.to_owned(), d.text.as_str()), Kind::Plug => { let (id, own) = crate::plug::split(&d.text); (format!("{} {id}", crate::plug::FENCE), own) } _ => (String::new(), d.text.as_str()) };
                let most = d.text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
                let f = "`".repeat((most + 1).max(3));
                out.push_str(&if words.is_empty() && d.kind == Kind::Plug { format!("{f}{of}\n{f}") } else { format!("{f}{of}\n{words}\n{f}") });
            }
            Kind::Picture(p) => match away(Away::File(p.file)) {
                Some(to) => out.push_str(&format!("![{}]({to})", escape(&d.text.replace('\n', " "), None))),
                None => out.push_str(&start(&lines(d, away, ""))),
            },
            Kind::Inset(x) => out.push_str(&away(Away::Inset(x)).unwrap_or_else(|| x.words(None))),
            Kind::File(a) => {
                let name = if a.end.as_str().is_empty() { d.text.clone() } else { format!("{}.{}", d.text, a.end.as_str()) };
                let name = escape(&name, None);
                out.push_str(&match away(Away::File(a.file)) { Some(to) => format!("[{name}]({to})"), None => name });
            }
            Kind::Cell(c) => {
                if c.side && c.head && c.col == 0 { out.push_str(&crate::tables::no_heads(c.cols)) }
                let t = inline(d, away).replace('|', "\\|").replace('\n', "<br>");
                out.push_str(&format!("{}{t}", if c.col == 0 { "| " } else { " | " }));
                if c.col + 1 == c.cols {
                    out.push_str(" |");
                    // The first row is always the heading there.
                    if c.head && !c.side { out.push_str(&format!("\n|{}", " --- |".repeat(c.cols as usize))) }
                }
            }
        }
    }
    out.push('\n');
    out
}

fn one_line(d: &Data, away: &dyn Fn(Away) -> Option<String>) -> String {
    inline(d, away).replace('\n', " ")
}

/// The words of a block, each line of it with `pad` in front.
fn lines(d: &Data, away: &dyn Fn(Away) -> Option<String>, pad: &str) -> String {
    let s = inline(d, away);
    if s.split('\n').any(|l| l.trim().is_empty()) && s.contains('\n') {
        return s.replace('\n', "<br>");
    }
    let mut out = String::new();
    for (i, l) in s.split('\n').enumerate() {
        if i > 0 { out.push_str("  \n"); out.push_str(pad); }
        if i > 0 { out.push_str(&start(l)) } else { out.push_str(l) }
    }
    out
}

/// A line of words that would otherwise begin a list, a heading or something else.
fn start(s: &str) -> String {
    let digits = s.bytes().take_while(u8::is_ascii_digit).count();
    if digits > 0 && s[digits..].starts_with(['.', ')']) {
        return format!("{}\\{}", &s[..digits], &s[digits..]);
    }
    if s.starts_with(['#', '>', '-', '+', '=', '~', '$', '%', '|']) { format!("\\{s}") } else { s.to_owned() }
}

/// Words that Markdown would read as signs get a `\`. `near` is the letter before these.
fn escape(s: &str, near: Option<char>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut before = near;
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let next = it.peek().map(|x| x.1);
        let sign = match c {
            '\\' => next.is_none_or(|n| n.is_ascii_punctuation()),
            '`' | '*' | '[' | ']' => true,
            '_' => !(before.is_some_and(char::is_alphanumeric) && next.is_some_and(char::is_alphanumeric)),
            '~' | '=' | '$' | '%' => next == Some(c) || before == Some(c),
            '<' => next.is_none_or(|n| n.is_ascii_alphabetic() || matches!(n, '/' | '!' | '?')),
            '&' => s[i..].char_indices().take(12).any(|x| x.1 == ';'),
            _ => false,
        };
        if sign { out.push('\\') }
        out.push(c);
        before = Some(c);
    }
    out
}

/// Signs around marked words, the outermost first.
#[derive(Clone, PartialEq)]
enum Sign {
    Link(String),
    Bold,
    Strike,
    High,
    Under,
    Italic,
    Code,
}

fn inline(d: &Data, away: &dyn Fn(Away) -> Option<String>) -> String {
    let t = &d.text;
    let mut marks: Vec<(usize, usize, Sign)> = Vec::new();
    let mut cuts = vec![0, t.len()];
    for m in &d.marks {
        let sign = match &m.mark {
            Mark::Bold => Sign::Bold,
            Mark::Italic => Sign::Italic,
            Mark::Underline => Sign::Under,
            Mark::Strike => Sign::Strike,
            Mark::Code => Sign::Code,
            // Only an agent is told who is meant, so that a line it writes back still says so.
            Mark::Link(url) if crate::mention::is(url) => match away(Away::Person) { Some(_) => Sign::Link(url.clone()), None => continue },
            Mark::Link(url) => match links::note(url) {
                Some(id) => match away(Away::Note(id)) { Some(to) => Sign::Link(to), None => continue },
                None => Sign::Link(url.replace(' ', "%20").replace('(', "%28").replace(')', "%29").replace('<', "%3C").replace('>', "%3E")),
            },
            x if x.color_hex() == Some(HIGHLIGHT) => Sign::High,
            _ => continue,
        };
        // Signs must stand right at the words, and never go over a line.
        let mut at = m.start;
        for part in t[m.start..m.end].split_inclusive('\n') {
            let (from, to) = (at + part.len() - part.trim_start().len(), at + part.trim_end().len());
            at += part.len();
            if from < to {
                marks.push((from, to, sign.clone()));
                cuts.extend([from, to]);
            }
        }
    }
    cuts.sort_unstable();
    cuts.dedup();
    let mut out = String::new();
    let mut open: Vec<(Sign, String)> = Vec::new();
    for w in cuts.windows(2) {
        let (from, to) = (w[0], w[1]);
        let mut on: Vec<Sign> = marks.iter().filter(|m| m.0 <= from && to <= m.1).map(|m| m.2.clone()).collect();
        on.sort_by_key(rank);
        on.dedup();
        let same = open.iter().zip(&on).take_while(|(a, b)| a.0 == **b).count();
        // Signs stand right at the words, so a space between goes outside them.
        let mut gap = String::new();
        while open.len() > same {
            let (sign, end) = open.pop().expect("one");
            if sign != Sign::Code {
                let n = out.trim_end().len();
                gap.insert_str(0, &out.split_off(n));
            }
            out.push_str(&end);
        }
        out.push_str(&gap);
        let mut part = &t[from..to];
        if on.len() > same && !on.contains(&Sign::Code) {
            let n = part.len() - part.trim_start().len();
            out.push_str(&part[..n]);
            part = &part[n..];
        }
        if part.is_empty() { continue }
        let near = t[..from].chars().next_back();
        for sign in on.drain(same..) {
            let end = marks.iter().filter(|m| m.2 == sign && m.0 <= from && to <= m.1).map(|m| m.1).max().unwrap_or(to);
            let after = t[end..].chars().next();
            let tight = near.is_some_and(char::is_alphanumeric) || after.is_some_and(char::is_alphanumeric) || out.ends_with(['*', '_']);
            let (a, b) = match &sign {
                Sign::Link(url) => ("[".into(), format!("]({url})")),
                Sign::Bold => ("**".into(), "**".into()),
                Sign::Strike => ("~~".into(), "~~".into()),
                Sign::High => ("==".into(), "==".into()),
                Sign::Under => ("<u>".into(), "</u>".into()),
                Sign::Italic if tight => ("<em>".into(), "</em>".into()),
                Sign::Italic => ("_".into(), "_".into()),
                Sign::Code => {
                    let whole = &t[from..end];
                    let most = whole.split(|c| c != '`').map(str::len).max().unwrap_or(0);
                    let f = "`".repeat(most + 1);
                    let gap = if whole.starts_with(['`', ' ']) || whole.ends_with(['`', ' ']) { " " } else { "" };
                    (format!("{f}{gap}"), format!("{gap}{f}"))
                }
            };
            out.push_str(&a);
            open.push((sign, b));
        }
        let bare = open.iter().any(|o| o.0 == Sign::Code) || open.iter().any(|o| matches!(&o.0, Sign::Link(u) if u == part)) && !part.contains(['[', ']']);
        out.push_str(&if bare { part.to_owned() } else { escape(part, near) });
    }
    while let Some((_, b)) = open.pop() { out.push_str(&b) }
    out
}

fn rank(s: &Sign) -> u8 {
    match s {
        Sign::Link(_) => 0,
        Sign::Bold => 1,
        Sign::Strike => 2,
        Sign::High => 3,
        Sign::Under => 4,
        Sign::Italic => 5,
        Sign::Code => 6,
    }
}
