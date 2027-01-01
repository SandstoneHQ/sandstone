//! Files of any kind in a note: a PDF, a spreadsheet, a recording. Pictures that can be shown are in `pictures.rs`.
//!
//! A file is a block. Its words are its name, so it is found by search. The end of the name, such as `pdf`, is in
//! the kind, so changing the name can't turn the file into something else.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use rune::{Cursor, El, FileDialogOptions, Key, KeyEvent, Tx, col, el, icon, row, text};

use crate::app::App;
use crate::doc::{Block, Data, Kind, Pos, Sel, new_id};
use crate::library::Undo;
use crate::store::Write;
use crate::theme::{self, Theme};
use crate::{carry, clip, editor, icons, list, pictures, seek};

/// The end of a file's name, without the dot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct End([u8; 10]);

impl End {
    /// `None` when it isn't one: too long, or with signs in it.
    pub fn new(s: &str) -> Option<End> {
        let ok = s.len() <= 10 && s.bytes().all(|b| b.is_ascii_alphanumeric());
        let mut e = End::default();
        if ok {
            e.0[..s.len()].copy_from_slice(s.as_bytes());
        }
        ok.then_some(e)
    }

    pub fn as_str(&self) -> &str {
        let n = self.0.iter().position(|b| *b == 0).unwrap_or(10);
        std::str::from_utf8(&self.0[..n]).unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Att {
    /// The file in the store.
    pub file: u64,
    /// In bytes.
    pub size: u64,
    pub end: End,
}

/// What a computer may run rather than show. A note from someone else could hold one, so a click never opens them.
pub const RUNS: &[&str] = &[
    "action", "app", "appimage", "application", "appref", "bat", "bin", "cmd", "com", "command", "cpl", "deb", "desktop", "dll", "dmg", "exe",
    "gadget", "hta", "inf", "jar", "js", "jse", "lnk", "msc", "msi", "msix", "msp", "pkg", "ps1", "py", "pyw", "reg", "rpm", "run", "scpt",
    "scr", "sh", "terminal", "url", "vb", "vbe", "vbs", "webloc", "workflow", "ws", "wsf", "wsh", "xpi",
];

/// What came of handing a file to the computer, which happens on a thread of its own.
pub enum Done {
    Open(PathBuf),
    Said(String),
}

/// The block for a file, and what to write for it.
pub fn block(name: &str, bytes: Vec<u8>) -> (Data, Write) {
    let (stem, end) = split(name);
    let (file, size) = (new_id(), bytes.len() as u64);
    (Data::new(Kind::File(Att { file, size, end }), stem), Write::File(file, bytes.into()))
}

pub fn keep(s: &App, name: &str, bytes: Vec<u8>) -> Data {
    let (d, w) = block(name, bytes);
    s.saver.write(w);
    d
}

fn split(name: &str) -> (&str, End) {
    match name.rsplit_once('.') {
        Some((stem, end)) if !stem.is_empty() && !end.is_empty() => End::new(end).map_or((name, End::default()), |e| (stem, e)),
        _ => (name, End::default()),
    }
}

/// The name for a file on disk. Notes can come from other people, so nothing in it may lead to another folder.
fn full(name: &str, end: End) -> String {
    let clean: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '-' } else { c }).take(120).collect();
    let clean = clean.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let clean = if clean.is_empty() { "File".into() } else if crate::export::reserved(clean) { format!("{clean} file") } else { clean.to_owned() };
    if end.as_str().is_empty() { clean } else { format!("{clean}.{}", end.as_str()) }
}

pub fn size(n: u64) -> String {
    let n = n as f64;
    match n {
        n if n < 1000.0 => format!("{n} bytes"),
        n if n < 999_500.0 => format!("{:.0} KB", n / 1e3),
        n if n < 9_950_000.0 => format!("{:.1} MB", n / 1e6),
        n => format!("{:.0} MB", n / 1e6),
    }
}

const STAYS: &str = ". Files over 100 MB stay on the device where they were added";

impl Att {
    /// Whether it is too large for the server.
    pub fn stays(&self) -> bool {
        self.size > crate::store::MOST_SENT
    }
}

fn named(b: &Block) -> &str {
    if b.edit.text.trim().is_empty() { "File" } else { &b.edit.text }
}

// Showing.

const H: f32 = 62.0;
/// On a page narrower than this the buttons go under the name.
const NARROW: f32 = 540.0;

fn stacked(s: &App, t: Theme, id: u64) -> bool {
    s.picked == Some(id) && pictures::column(s, t) < NARROW
}

pub fn height(s: &App, t: Theme, b: &Block) -> f32 {
    H + if stacked(s, t, b.id) { 40.0 } else { 0.0 }
}

pub fn view(s: &App, t: Theme, i: usize, b: &Block, a: Att, field: El) -> El {
    let id = b.id;
    let on = s.picked == Some(id);
    let stacked = stacked(s, t, id);
    let naming = s.doc.focus() == Some(id) && b.edit.focused;
    let end = a.end.as_str();
    let about = format!("{}, {}", if end.is_empty() { "File".into() } else { end.to_uppercase() }, size(a.size)) + if a.stays() && s.me().is_some() { ", not synced" } else { "" };
    let name = if naming { field } else { seek::mark(s, t, b, text(named(b).to_owned()).font(theme::UI_ON).color(t.ink)).w_full().truncate() };
    let what = row().key("file-what").grow(1.0).min_w(0.0).h(H - 2.0).gap(14.0).items_center()
        .child(icon(&icons::FILE, 20.0).color(t.soft))
        .child(col().grow(1.0).min_w(0.0).gap(1.0).child(name).child(text(about.clone()).font(theme::UI_SMALL).color(t.soft).w_full().truncate()));
    let tools = on.then(|| tools(t, id, !s.reads(), if pictures::column(s, t) < 310.0 { 4.0 } else { 10.0 }));
    // A press opens it. What else can be done with it is behind the dots at its end, where it is chosen.
    let more = (!on).then(|| list::tool("file-more", &icons::MORE, "Save a copy, rename or remove", t).key(format!("file-more{id:x}")).preserve_focus_on_press(true).on_press(move |s: &mut App, tx: &mut Tx| pictures::pick(s, id, tx)));
    let fill = if s.doc.covered(i).is_some() { t.selection } else { t.paper };
    let mut hold = col().key(pictures::key(id)).w_full().h(height(s, t, b)).px(16.0).radius(10.0).fill(fill).border(1.0, t.line)
        .cursor(Cursor::Pointer).focusable(true).role("button").label(format!("{}, {about}", named(b)))
        .on_press(move |s: &mut App, tx: &mut Tx| open(s, id, tx))
        .on_secondary_press(move |s: &mut App, _, tx| pictures::pick(s, id, tx))
        .on_key(move |s: &mut App, ev, tx| on_key(s, id, ev, tx));
    if !s.reads() {
        hold = carry::source(t, hold, id);
    }
    if on {
        hold = hold.border(2.0, t.ink);
    } else {
        hold = hold.hover_fill(t.wash);
    }
    if stacked {
        hold.child(row().w_full().items_center().child(what).children(more)).child(row().w_full().pl(if pictures::column(s, t) < 330.0 { 0.0 } else { 26.0 }).children(tools))
    } else {
        hold.child(row().w_full().h_full().gap(12.0).items_center().child(what).children(tools).children(more))
    }
}

fn tools(t: Theme, id: u64, writes: bool, side: f32) -> El {
    let button = |key: &'static str, name: &'static str| el().key(key).h(32.0).px(side).radius(8.0).center().hover_fill(t.wash).press_fill(t.chosen)
        .role("button").label(name).focusable(true).focus_ring(2.0, 0.0, t.ink).preserve_focus_on_press(true)
        .child(text(name).font(theme::UI_ON).color(t.ink));
    row().key("file-bar").role("toolbar").label("File").gap(2.0).items_center().cursor(Cursor::Default)
        .on_press(|_: &mut App, tx: &mut Tx| tx.live_only())
        .child(button("file-open", "Open").on_press(move |s: &mut App, tx: &mut Tx| open(s, id, tx)))
        .child(button("file-save", "Save a copy").on_press(move |s: &mut App, tx: &mut Tx| save(s, id, tx)))
        .children(writes.then(|| button("file-name", "Rename").on_press(move |s: &mut App, tx: &mut Tx| rename(s, id, tx))))
        .children(writes.then(|| list::tool("file-remove", &icons::TRASH, "Remove file", t).preserve_focus_on_press(true)
            .on_press(move |s: &mut App, tx: &mut Tx| remove(s, id, tx))))
}

// What can be done with one.

fn on_key(s: &mut App, id: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.picked != Some(id) {
        return false;
    }
    match (ev.edit_command(), &ev.key) {
        (Some('x'), _) | (None, Key::Backspace | Key::Delete) if s.reads() => {}
        (Some(c @ ('c' | 'x')), _) => {
            let Some(d) = s.doc.get(id).map(Block::data) else { return false };
            tx.copy_rich(clip::content(&[d]));
            if c == 'x' { remove(s, id, tx) } else { s.say("File copied", None, tx) }
        }
        (None, Key::Backspace | Key::Delete) => remove(s, id, tx),
        _ if ev.is_command('o') => open(s, id, tx),
        _ => return pictures::on_key(s, id, ev, tx),
    }
    true
}

fn remove(s: &mut App, id: u64, tx: &mut Tx) {
    s.picked = None;
    s.doc.remove(id, tx.clock());
    editor::after(s, None, tx);
    s.say("File removed", Some(Undo::Words), tx);
}

fn get(s: &App, id: u64) -> Option<(String, Att)> {
    let b = s.doc.get(id)?;
    if let Kind::File(a) = b.kind { Some((named(b).to_owned(), a)) } else { None }
}

fn rename(s: &mut App, id: u64, tx: &mut Tx) {
    pictures::caption(s, id, tx);
    select_name(s, id);
}

pub fn select_name(s: &mut App, id: u64) {
    if let Some(end) = s.doc.get(id).map(|b| b.edit.text.len()) {
        s.doc.select(Sel { anchor: Pos { id, at: 0 }, head: Pos { id, at: end } }, true);
    }
}

/// Shows what is in it.
fn open(s: &mut App, id: u64, tx: &mut Tx) {
    if let Some((name, a)) = get(s, id) { crate::see::open(s, name, a, tx) }
}

pub fn runs(a: Att) -> bool {
    RUNS.contains(&a.end.as_str().to_ascii_lowercase().as_str())
}

/// Hands a copy to the app that opens such files. It can only be read, so that nobody writes in a copy that this
/// note knows nothing about.
pub fn outside(s: &mut App, name: String, a: Att, tx: &mut Tx) {
    if runs(a) {
        return s.say("Files that can run are not opened from a note. Save a copy instead", None, tx);
    }
    let dir = s.opened.join(format!("{:x}", a.file));
    hand(s, a, name.clone(), move |bytes| {
        let to = dir.join(full(&name, a.end));
        if std::fs::metadata(&to).is_ok_and(|m| m.len() == bytes.len() as u64) {
            return Ok(Done::Open(to));
        }
        private(&dir)?;
        let _ = std::fs::remove_file(&to);
        let mut f = std::fs::File::create_new(&to)?;
        f.write_all(bytes)?;
        let mut may = f.metadata()?.permissions();
        may.set_readonly(true);
        std::fs::set_permissions(&to, may)?;
        Ok(Done::Open(to))
    });
}

/// A folder only this person can look into.
fn private(dir: &Path) -> std::io::Result<()> {
    let mut make = std::fs::DirBuilder::new();
    make.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut make, 0o700);
    make.create(dir)
}

fn save(s: &mut App, id: u64, tx: &mut Tx) {
    if let Some((name, a)) = get(s, id) { save_as(name, a, tx) }
}

pub fn save_as(name: String, a: Att, tx: &mut Tx) {
    let options = FileDialogOptions { title: "Save a copy".into(), file_name: Some(full(&name, a.end)), ..FileDialogOptions::default() };
    tx.save_file(options, move |s: &mut App, answer, tx| match answer {
        Ok(Some(to)) => hand(s, a, name, move |bytes| {
            std::fs::write(&to, bytes)?;
            Ok(Done::Said(format!("Saved as \u{201c}{}\u{201d}", to.file_name().unwrap_or_default().to_string_lossy())))
        }),
        Ok(None) => {}
        Err(_) => s.say("The window for saving files did not open", None, tx),
    });
}

/// Reads the file and gives it to `f`, away from the window.
fn hand(s: &mut App, a: Att, name: String, f: impl FnOnce(&[u8]) -> std::io::Result<Done> + Send + 'static) {
    let (tell, done) = channel();
    let (fetch, wake, coming) = (s.saver.fetch(a.file), s.saver.waker(), s.me().is_some() && s.sync.now != crate::sync::line::Now::Offline);
    std::thread::spawn(move || {
        let said = match fetch(usize::MAX) {
            Ok(bytes) => f(&bytes).unwrap_or_else(|e| Done::Said(format!("\u{201c}{name}\u{201d} could not be saved: {e}"))),
            Err(e) if e.0 == crate::store::MISSING => Done::Said(format!("\u{201c}{name}\u{201d} is not on this device{}", if a.stays() { STAYS } else if coming { " yet. It is downloading" } else { "" })),
            Err(_) => Done::Said(format!("\u{201c}{name}\u{201d} could not be read")),
        };
        let _ = tell.send(said);
        if let Some(w) = wake {
            w();
        }
    });
    s.handing = Some(done);
}

pub fn handed(s: &mut App, tx: &mut Tx) -> bool {
    let Some(d) = s.handing.as_ref().and_then(|r: &Receiver<Done>| r.try_recv().ok()) else { return false };
    s.handing = None;
    match d {
        Done::Said(m) => s.say(m, None, tx),
        Done::Open(p) => {
            if tx.open_path(&p).is_err() {
                s.say("No app on this computer opens such files", None, tx);
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_their_ends() {
        let of = |s| { let (a, e) = split(s); (a.to_owned(), e.as_str().to_owned()) };
        assert_eq!(of("Lease 2026.pdf"), ("Lease 2026".into(), "pdf".into()));
        assert_eq!(of(".profile"), (".profile".into(), "".into()));
        assert_eq!(of("v1.0 final"), ("v1.0 final".into(), "".into()));
        assert_eq!(of("backup.tar.gz"), ("backup.tar".into(), "gz".into()));
    }

    #[test]
    fn a_name_never_leads_to_another_folder() {
        let pdf = End::new("pdf").unwrap();
        for bad in ["../../.bashrc", "..", "a/b", "C:\\x", "\n", "", "  . "] {
            let f = full(bad, pdf);
            assert_eq!(Path::new(&f).components().count(), 1, "{f}");
            assert!(f.ends_with(".pdf") && !f.starts_with('.') && !f.contains(['/', '\\', ':', '\n']), "{f}");
        }
        assert_eq!(full("../..", End::default()), "-");
        // Windows has these for printers and the like.
        assert_eq!([full("CON", pdf), full("lpt1", End::default()), full("Console", pdf)], ["CON file.pdf", "lpt1 file", "Console.pdf"]);
        assert!(End::new("pd/f").is_none() && End::new("averyveryend").is_none());
    }

    #[test]
    fn sizes_are_short() {
        assert_eq!([size(12), size(1500), size(2_430_000), size(48_000_000)], ["12 bytes", "2 KB", "2.4 MB", "48 MB"]);
        assert!(RUNS.is_sorted());
    }
}
