//! Moving in: notes from Evernote, Notion, Obsidian, Apple Notes and Markdown files.
//!
//! It all happens on a thread of its own, which reads a note, writes it and forgets it, so an archive of many
//! gigabytes needs no more memory than its largest note. The app hears how far it is. Nothing in the other app or in the
//! files is changed, and what could not be brought along is said by name.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use rune::Waker;

use crate::apps::canvas::{Canvas, Thing};
use crate::doc::{Data, Doc, Kind, new_id};
use crate::stage::Column;
use crate::store::{Folder, Hand, Head, Save, Write};
use crate::when::Date;
use crate::who::Card;
use crate::{files, pictures, spaces, tags, when};

pub mod again;
mod apple;
mod evernote;
pub mod html;
pub mod md;
pub mod pages;
pub mod vaults;
pub mod view;
pub mod zip;

pub use view::{Bringing, open, poll};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Evernote,
    Notion,
    Obsidian,
    Apple,
    Markdown,
}

impl Source {
    pub fn name(self) -> &'static str {
        ["Evernote", "Notion", "Obsidian", "Apple Notes", "Markdown files"][self as usize]
    }

    pub fn logo(self) -> &'static rune::Icon {
        use crate::brands::{EVERNOTE, MARKDOWN, NOTION, OBSIDIAN, PAD};
        [&EVERNOTE, &NOTION, &OBSIDIAN, &PAD, &MARKDOWN][self as usize]
    }

    /// The folder everything goes in.
    fn folder(self) -> &'static str {
        ["From Evernote", "From Notion", "From Obsidian", "From Apple Notes", "Imported notes"][self as usize]
    }
}

/// Where a link leads once it is here.
pub enum Goes {
    To(String),
    File(Data),
    Nowhere,
}

/// What a note refers to outside its own words.
pub trait Refs {
    /// The block for a picture or a file, given where it was and what was said about it.
    fn media(&mut self, src: &str, words: &str) -> Option<Data>;
    fn link(&mut self, to: &str) -> Goes;
    /// The address of the note called this.
    fn wiki(&mut self, _name: &str) -> Option<String> {
        None
    }
}

/// A note as it was found.
#[derive(Default)]
pub struct Note {
    pub id: u64,
    pub title: String,
    pub blocks: Vec<Data>,
    pub tags: Vec<String>,
    pub created: Option<i64>,
    pub edited: Option<i64>,
    pub date: Option<Date>,
    /// How long an event goes on, and how it comes back.
    pub times: crate::times::Times,
    pub status: Option<String>,
    pub place: f64,
    pub pinned: bool,
    pub card: Option<Box<Card>>,
    /// The folders it is in, the outermost first.
    pub folder: Vec<String>,
}

pub enum Step {
    /// How many files it has looked at so far.
    Looked(usize),
    /// How many notes there are.
    Found(usize),
    Came { folders: Vec<Folder>, heads: Vec<Head>, canvases: Vec<Canvas>, files: usize },
    /// Folders at the top that were a space of their own in the other app.
    Spaces(Vec<String>),
    /// What could not be brought along.
    Done(Vec<String>),
    Failed(String),
}

/// Notes on their way into the store.
pub struct Into {
    hand: Hand,
    tell: Sender<Step>,
    wake: Option<Waker>,
    stop: Arc<AtomicBool>,
    space: spaces::Id,
    root: Folder,
    /// Folders that were made, by the names that lead to them.
    folders: HashMap<Vec<String>, u64>,
    columns: HashMap<Vec<String>, Vec<Column>>,
    new_folders: Vec<Folder>,
    canvases: Vec<Canvas>,
    notes: Vec<Save>,
    held: usize,
    files: usize,
    drawn: usize,
    pub left: Vec<String>,
    pub offset: i64,
    pub now: i64,
}

/// Why it ended early.
pub enum End {
    Stopped,
    Failed(String),
}

impl From<String> for End {
    fn from(e: String) -> End {
        End::Failed(e)
    }
}

pub type Went<T = ()> = Result<T, End>;

/// Notes, and bytes of files, that are written together. Each time has to wait until the disk says that it has them, which can take a
/// second on one that is nearly full, so there are few of those.
const TOGETHER: usize = 400;
const BYTES: usize = 24 << 20;

impl Into {
    pub fn looked(&self, n: usize) {
        self.say(Step::Looked(n));
    }

    /// Whether somebody pressed Stop.
    pub fn stopped(&self) -> Went {
        if self.stop.load(Ordering::Relaxed) { Err(End::Stopped) } else { Ok(()) }
    }

    pub fn spaces(&self, names: Vec<String>) {
        self.say(Step::Spaces(names));
    }

    pub fn found(&self, n: usize) {
        self.say(Step::Found(n));
    }

    fn say(&self, s: Step) {
        let _ = self.tell.send(s);
        if let Some(w) = &self.wake { w() }
    }

    pub fn leave(&mut self, what: impl std::convert::Into<String>) {
        let what = what.into();
        if !self.left.contains(&what) { self.left.push(what) }
    }

    /// Keeps a file, and gives the block that shows it.
    pub fn file(&mut self, name: &str, bytes: Vec<u8>, caption: &str) -> Data {
        self.held += bytes.len();
        self.files += 1;
        let (mut d, w) = match pictures::block(bytes) {
            Ok(x) => x,
            Err(bytes) => files::block(name, bytes),
        };
        self.hand.write(w);
        if matches!(d.kind, Kind::Picture(_)) {
            let c = caption.trim();
            let named = c.rsplit_once('.').is_some_and(|(_, e)| e.len() <= 5 && !e.contains(' ')) || c.eq_ignore_ascii_case(name.rsplit_once('.').map_or(name, |x| x.0));
            if !named && !c.eq_ignore_ascii_case("image") && !c.eq_ignore_ascii_case("untitled") { d.text = c.replace('\n', " ") }
        }
        d
    }

    /// The board of a folder.
    pub fn columns(&mut self, path: &[String], columns: Vec<Column>) {
        self.columns.insert(path.to_vec(), columns);
    }

    fn folder(&mut self, path: &[String]) -> u64 {
        if path.is_empty() {
            return self.root.id;
        }
        if let Some(id) = self.folders.get(path) {
            return *id;
        }
        let parent = self.folder(&path[..path.len() - 1]);
        let name = path[path.len() - 1].trim();
        let f = Folder {
            id: new_id(), name: if name.is_empty() { "Untitled".into() } else { name.into() }, space: self.space, parent: Some(parent),
            pos: self.root.pos + (self.folders.len() + 1) as f64 / 1000.0, color: None, columns: self.columns.get(path).cloned(), section: false, project: None, due: None, templates: false,
        };
        self.folders.insert(path.to_vec(), f.id);
        self.new_folders.push(f.clone());
        self.hand.write(Write::Folder(f));
        self.folders[path]
    }

    pub fn note(&mut self, n: Note) -> Went {
        if self.stop.load(Ordering::Relaxed) {
            return Err(End::Stopped);
        }
        let title = n.title.split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() && n.blocks.is_empty() {
            return Ok(());
        }
        let folder = self.folder(&n.folder);
        let mut all = vec![Data::new(Kind::Title, title.clone())];
        all.extend(n.blocks);
        // Its title again as the first line says nothing new.
        if all.get(1).is_some_and(|d| matches!(d.kind, Kind::Heading | Kind::Subheading) && d.text.trim() == title) { all.remove(1); }
        if all.len() == 1 || all.last().is_some_and(|d| d.kind.fixed()) { all.push(Data::new(Kind::Text, "")) }
        self.held += all.iter().map(|d| d.text.len()).sum::<usize>();
        let mut doc = Doc::new(all);
        let edited = n.edited.or(n.created).unwrap_or(self.now).min(self.now);
        let mut tags: Vec<String> = Vec::new();
        for t in n.tags.iter().map(|t| tags::name(t)).filter(|t| !t.is_empty()) {
            if !tags.contains(&t) { tags.push(t) }
        }
        let head = Head {
            id: if n.id == 0 { new_id() } else { n.id }, title: doc.title().to_owned(), preview: doc.preview(), created: n.created.unwrap_or(edited).min(edited), edited,
            folder: Some(folder), space: self.space, pinned: n.pinned, trashed: None, people: Vec::new(), tags, date: n.date, times: n.times, status: n.status, place: n.place, picture: doc.picture(), card: n.card, update: None,
        };
        self.notes.push(Save { head, changes: doc.take_changes() });
        if self.notes.len() >= TOGETHER || self.held >= BYTES { self.write()? }
        Ok(())
    }

    /// Keeps a canvas in this folder, after the ones there are.
    pub fn canvas(&mut self, name: &str, folder: &[String], things: Vec<Thing>) -> Went {
        if self.stop.load(Ordering::Relaxed) {
            return Err(End::Stopped);
        }
        let folder = Some(self.folder(folder));
        let c = Canvas { id: new_id(), name: name.trim().into(), space: self.space, folder, pos: self.root.pos.max(self.now as f64) + self.drawn as f64 / 1000.0 };
        self.drawn += 1;
        self.hand.write(Write::Canvas(c.clone()));
        self.hand.write(Write::Things { canvas: c.id, put: things, gone: Vec::new() });
        self.canvases.push(c);
        Ok(())
    }

    /// Waits until everything so far is on the disk. Reading is faster than writing, and what waits is in memory.
    fn write(&mut self) -> Went {
        let notes = std::mem::take(&mut self.notes);
        let heads = notes.iter().map(|s| s.head.clone()).collect();
        self.hand.write(Write::Notes(notes));
        self.held = 0;
        // Said before it is certain: what might be on the disk has to be known to whoever takes it away again.
        let (folders, files) = (std::mem::take(&mut self.new_folders), std::mem::take(&mut self.files));
        let canvases = std::mem::take(&mut self.canvases);
        self.say(Step::Came { folders, heads, canvases, files });
        Ok(self.hand.settle()?)
    }
}

/// Begins. `root` is on the disk already.
pub fn start(source: Source, from: Vec<PathBuf>, root: Folder, hand: Hand, offset: i64, wake: Option<Waker>, stop: Arc<AtomicBool>) -> Receiver<Step> {
    let (tell, steps) = channel();
    let mut into = Into {
        hand, tell, wake, stop, space: root.space, root, folders: HashMap::new(), columns: HashMap::new(), new_folders: Vec::new(), canvases: Vec::new(), notes: Vec::new(), drawn: 0,
        held: 0, files: 0, left: Vec::new(), offset, now: when::now(),
    };
    std::thread::Builder::new().name("import".into()).spawn(move || {
        let went = match source {
            Source::Evernote => evernote::read(&from, &mut into),
            Source::Apple => apple::read(&mut into),
            _ => pages::read(source, &from, &mut into),
        };
        let last = went.and_then(|()| into.write());
        // Folders whose notes never came.
        let folders = std::mem::take(&mut into.new_folders);
        let canvases = std::mem::take(&mut into.canvases);
        into.say(Step::Came { folders, heads: Vec::new(), canvases, files: 0 });
        let left = std::mem::take(&mut into.left);
        into.say(match last {
            Ok(()) | Err(End::Stopped) => Step::Done(left),
            Err(End::Failed(e)) => Step::Failed(e),
        });
    }).expect("a thread for bringing notes in");
    steps
}

/// The words of a file, whatever it was written in. Old ones are not always UTF-8.
pub fn text_of(b: Vec<u8>) -> String {
    let wide = |b: &[u8], big: bool| String::from_utf16_lossy(&b.chunks_exact(2).map(|p| if big { u16::from_be_bytes([p[0], p[1]]) } else { u16::from_le_bytes([p[0], p[1]]) }).collect::<Vec<_>>());
    match b.get(..2) {
        Some([0xff, 0xfe]) => return wide(&b[2..], false),
        Some([0xfe, 0xff]) => return wide(&b[2..], true),
        _ => {}
    }
    match String::from_utf8(b) {
        Ok(s) => s.trim_start_matches('\u{feff}').to_owned(),
        Err(e) => e.into_bytes().iter().map(|b| *b as char).collect(),
    }
}

/// A day and a time as apps write them: `2026-12-26T10:00:00Z`, `December 26, 2026 10:00 AM`, `2026/12/26 10:00`. True
/// when it was said in UTC.
pub fn moment(s: &str, today: i64) -> Option<(Date, bool)> {
    let s = s.split('\u{2192}').next().unwrap_or(s).trim();
    let s = s.split('(').next().unwrap_or(s).trim().trim_start_matches('@');
    let utc = s.ends_with('Z');
    let iso = s.len() > 11 && s.as_bytes()[10] == b'T' && s.as_bytes()[4] == b'-';
    let s = if iso { s.replacen('T', " ", 1) } else { s.to_owned() };
    let mut time = None;
    let mut day = Vec::new();
    let mut it = s.split_whitespace().peekable();
    while let Some(w) = it.next() {
        if time.is_none() && w.contains(':') {
            let clock: Vec<&str> = w.trim_end_matches('Z').split(['+', '-', '.']).next().unwrap_or(w).split(':').take(2).collect();
            let half = it.next_if(|n| n.eq_ignore_ascii_case("am") || n.eq_ignore_ascii_case("pm")).unwrap_or("");
            time = when::read_time(&format!("{}{half}", clock.join(":")));
        } else {
            day.push(w);
        }
    }
    when::read_day(&day.join(" "), today).map(|day| (Date { day, minute: time }, utc))
}

/// The same as seconds since 1970.
pub fn seconds(s: &str, offset: i64) -> Option<i64> {
    let (d, utc) = moment(s, when::today(offset))?;
    // `10:05:23`
    let last = s.split_whitespace().chain(s.split('T')).find(|w| w.matches(':').count() == 2 && w.is_ascii()).and_then(|w| w.rsplit(':').next()?.get(..2)?.parse::<i64>().ok()).filter(|n| *n < 60);
    Some(d.day * 86_400 + i64::from(d.minute.unwrap_or(0)) * 60 + last.unwrap_or(0) - if utc { 0 } else { offset })
}
