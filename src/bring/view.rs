//! The first thing somebody sees, and the window that brings notes in: where from, how far it is, what was left out.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Receiver;

use rune::{El, FileDialogOptions, Tx, col, el, icon, row, text};

use super::{Source, Step, again, start, vaults};
use crate::app::App;
use crate::archie::{self, Words};
use crate::apps::Id;
use crate::apps::canvas::Canvas;
use crate::doc::new_id;
use crate::library::{Scope, Undo};
use crate::over::{self, Over};
use crate::side::thousands;
use crate::spaces::Within;
use crate::store::{Folder, Head, Write};
use crate::tags::many;
use crate::theme::{self, Theme};
use crate::words::fold;
use crate::{icons, ui};
use crate::ui::SoftEdge;

/// Notes on their way in.
pub struct Bringing {
    pub source: Source,
    pub total: usize,
    pub heads: Vec<Head>,
    pub folders: Vec<Folder>,
    pub canvases: Vec<Canvas>,
    pub files: usize,
    /// Folders right in `root` that become spaces.
    teams: Vec<String>,
    /// What it is made from, to know it again.
    origin: u64,
    /// How many files it has looked at before it knows how many notes there are, and where the bar is meanwhile.
    pub looked: usize,
    pub sweep: f32,
    root: Folder,
    steps: Receiver<Step>,
    stop: Arc<AtomicBool>,
}

impl Bringing {
    /// One that stands still, for pictures.
    pub fn shown(done: usize, total: usize, files: usize) -> Bringing {
        let root = Folder { id: 1, name: String::new(), space: None, parent: None, pos: 0.0, color: None, columns: None, section: false, project: None, due: None, templates: false };
        Bringing { source: Source::Evernote, total, heads: vec![Head::default(); done], folders: Vec::new(), canvases: Vec::new(), files, teams: Vec::new(), origin: 0, looked: if total == 0 { 2140 } else { 0 }, sweep: 0.4, root, steps: std::sync::mpsc::channel().1, stop: Arc::default() }
    }
}

/// What the window shows when nothing is on its way.
pub enum Bring {
    From,
    /// Where the file is made in the other app.
    How(Source),
    /// Which of the vaults that Obsidian knows.
    Vaults(Vec<vaults::Vault>),
    /// How many came, what came with them, and what didn't.
    Left { came: usize, also: Vec<String>, left: Vec<String> },
}

pub fn open(s: &mut App, tx: &mut Tx) {
    over::open(s, Over::Bring(Box::new(Bring::From)), None, tx);
    s.press_next = None;
    tx.focus_when_shown("bring-0", tx.by_keys());
}

fn sources() -> Vec<(Source, &'static str)> {
    // Only a Mac has a window where both files and folders can be chosen.
    let mac = cfg!(target_os = "macos");
    let mut all = vec![
        (Source::Evernote, "The .enex files it exports"),
        (Source::Notion, "The .zip it exports, as Markdown and CSV"),
        (Source::Obsidian, if mac { "Your vault" } else { "Your vault, or any folder with Markdown" }),
        (Source::Markdown, if mac { "A folder with notes, or a few files" } else { "A few files, or a .zip of them" }),
    ];
    if mac || std::env::var_os("SANDSTONE_APPLE_NOTES").is_some() {
        all.insert(3, (Source::Apple, "Straight from the app on this Mac"));
    }
    all
}

/// How the file is made in the other app, and what to press here once it is there.
fn steps(source: Source) -> Option<(&'static [&'static str], &'static str)> {
    Some(match source {
        Source::Evernote => (&[
            "In the Evernote app, open Notebooks.",
            "Press \u{2022}\u{2022}\u{2022} beside a notebook, then Export Notebook, and choose ENEX.",
            "Do the same for every notebook you want. You can choose all the files here at once.",
        ], "Choose .enex files"),
        Source::Notion => (&[
            "In Notion, open Settings, then General under Workspace.",
            "Press Export all workspace content and choose Markdown & CSV.",
            "Turn on Include private pages if you see it. Without it they are left out.",
            "Download the .zip from the email Notion sends. For a large workspace that can take a day.",
        ], "Choose the .zip"),
        _ => return None,
    })
}

/// Says first how the file is made, where that isn't plain.
fn pick(s: &mut App, source: Source, tx: &mut Tx) {
    if steps(source).is_none() {
        let all = if source == Source::Obsidian { s.agents.home.as_deref().map(vaults::known).unwrap_or_default() } else { Vec::new() };
        if all.is_empty() { return choose(s, source, tx) }
        if let Some(Over::Bring(w)) = &mut s.over {
            **w = Bring::Vaults(all);
            tx.focus_when_shown("vault-0", tx.by_keys());
        }
        return;
    }
    if let Some(Over::Bring(w)) = &mut s.over {
        **w = Bring::How(source);
        tx.focus_when_shown("bring-choose", tx.by_keys());
    }
}

/// Asks for the files, then begins.
fn choose(s: &mut App, source: Source, tx: &mut Tx) {
    let options = |title: &str| FileDialogOptions { title: title.into(), ..FileDialogOptions::default() };
    let only = |name: &str, ends: &[&str]| vec![(name.to_owned(), ends.iter().map(|e| (*e).to_owned()).collect())];
    let sorry = "The window for choosing files did not open";
    match source {
        Source::Apple => begin(s, source, Vec::new(), tx),
        Source::Obsidian => tx.open_folder(options("Choose your vault"), move |s: &mut App, answer, tx| match answer {
            Ok(Some(p)) => begin(s, source, vec![p], tx),
            Ok(None) => {}
            Err(_) => s.say(sorry, None, tx),
        }),
        _ => {
            let o = match source {
                Source::Evernote => FileDialogOptions { filters: only("Evernote export", &["enex"]), ..options("Choose .enex files") },
                Source::Notion => FileDialogOptions { filters: only("Notion export", &["zip"]), ..options("Choose the export from Notion") }.allow_directories(true),
                _ => FileDialogOptions { filters: only("Markdown", &["md", "markdown", "txt", "html", "zip"]), ..options(if cfg!(target_os = "macos") { "Choose a folder or files" } else { "Choose files" }) }.allow_directories(true),
            };
            tx.open_files(o, move |s: &mut App, answer, tx| match answer {
                Ok(Some(p)) if !p.is_empty() => begin(s, source, p, tx),
                Ok(_) => {}
                Err(_) => s.say(sorry, None, tx),
            });
        }
    }
}

pub fn begin(s: &mut App, source: Source, from: Vec<PathBuf>, tx: &mut Tx) {
    if s.bringing.is_some() {
        return;
    }
    s.save_now();
    let origin = again::origin(source, &from);
    // A folder of its own, so nothing is written over. What came before makes room when it is all here.
    let base = source.folder();
    let taken = |n: &str| s.folders.iter().any(|f| f.name == n);
    let name = if taken(base) { (2..).map(|n| format!("{base} {n}")).find(|n| !taken(n)).expect("a free name") } else { base.to_owned() };
    let pos = s.folders.iter().map(|f| f.pos).fold(0.0, f64::max).floor() + 1.0;
    let root = Folder { id: new_id(), name, space: s.home(), parent: None, pos, color: None, columns: None, section: false, project: None, due: None, templates: false };
    s.saver.write(Write::Folder(root.clone()));
    let stop = Arc::new(AtomicBool::new(false));
    let steps = start(source, from, root.clone(), s.saver.hand(), s.offset, s.saver.waker(), stop.clone());
    s.bringing = Some(Bringing { source, total: 0, heads: Vec::new(), folders: Vec::new(), canvases: Vec::new(), files: 0, teams: Vec::new(), origin, looked: 0, sweep: 0.0, root, steps, stop });
    if !matches!(s.over, Some(Over::Bring(_))) {
        over::open(s, Over::Bring(Box::new(Bring::From)), None, tx);
    }
    tx.focus_when_shown("bring-hide", false);
}

/// What the thread has done since the last time.
pub fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let Some(b) = &mut s.bringing else { return false };
    let mut end = None;
    let mut any = false;
    while let Ok(step) = b.steps.try_recv() {
        any = true;
        match step {
            Step::Looked(n) => b.looked = n,
            Step::Found(n) => b.total = n,
            Step::Came { folders, heads, canvases, files } => {
                b.canvases.extend(canvases);
                b.folders.extend(folders);
                b.heads.extend(heads);
                b.files += files;
            }
            Step::Spaces(names) => b.teams = names,
            Step::Done(left) => end = Some(Ok(left)),
            Step::Failed(e) => end = Some(Err(e)),
        }
    }
    let Some(end) = end else {
        if b.total == 0 {
            // It isn't known how long this takes, so the bar only says that something is happening.
            b.sweep = (tx.clock() / 1.6 + 0.4).fract() as f32;
            tx.wake_at(tx.clock() + 1.0 / 30.0);
            return true;
        }
        return any;
    };
    let b = s.bringing.take().expect("it was there");
    let mut folders: Vec<u64> = b.folders.iter().map(|f| f.id).collect();
    folders.push(b.root.id);
    let stopped = b.stop.load(Ordering::Relaxed);
    if stopped || end.is_err() || (b.heads.is_empty() && b.canvases.is_empty()) {
        for c in &b.canvases { s.saver.write(Write::DropCanvas(c.id)); }
        s.saver.write(Write::Forget { notes: b.heads.iter().map(|h| h.id).collect(), folders });
        s.saver.sweep();
        let why = match end { Err(e) => e, Ok(_) if stopped => "Stopped. Nothing was imported".into(), Ok(_) => "There was nothing to import".into() };
        if let (false, Some(Over::Bring(w))) = (stopped, &mut s.over) { **w = Bring::Left { came: 0, also: Vec::new(), left: vec![why] }; } else { s.say(why, None, tx); }
        return true;
    }
    let left = end.unwrap_or_default();
    let came = b.heads.len();
    let notes: Vec<u64> = b.heads.iter().map(|h| h.id).collect();
    let fresh: HashSet<u64> = notes.iter().copied().collect();
    let teams: Vec<(u64, String)> = b.folders.iter().filter(|f| f.parent == Some(b.root.id) && b.teams.contains(&f.name)).map(|f| (f.id, f.name.clone())).collect();
    let made: HashSet<u64> = b.folders.iter().map(|f| f.id).filter(|id| teams.iter().all(|t| t.0 != *id)).collect();
    let mut also = Vec::new();
    if !made.is_empty() { also.push(if made.len() == 1 { "1 folder".into() } else { format!("{} folders", thousands(made.len())) }) }
    if b.files > 0 { also.push(if b.files == 1 { "1 picture or file".into() } else { format!("{} pictures and files", thousands(b.files)) }) }
    match b.canvases.len() { 0 => {}, 1 => also.push("1 canvas, in Canvas".into()), n => also.push(format!("{n} canvases, in Canvas")) }
    s.welcome = false;
    s.folders.push(b.root.clone());
    s.folders.extend(b.folders);
    s.sort_folders();
    let canvases: Vec<u64> = b.canvases.iter().map(|c| c.id).collect();
    if !canvases.is_empty() {
        s.add_app(Id::Canvas);
        s.apps.canvas.all.extend(b.canvases);
    }
    s.notes.extend(b.heads);
    s.notes.sort_by(|x, y| y.edited.cmp(&x.edited).then(x.id.cmp(&y.id)));
    let (mut before, mut spaces, mut went) = (again::Before::default(), Vec::new(), Vec::new());
    for (folder, name) in &teams {
        let (space, new) = own_space(s, name);
        if new { spaces.push(space) }
        went.push(space);
        before.add(divide(s, b.source, b.origin, *folder, space, &fresh, &made));
    }
    // What was only one's own there is so here, whichever space was shown.
    if !teams.is_empty() && b.root.space.is_some() {
        s.change_folder(b.root.id, |f| f.space = None);
        s.put_in(b.root.id, None);
    }
    let rest = s.inside(b.root.id);
    let bare = !teams.is_empty() && rest.len() == 1 && !s.notes.iter().any(|h| h.folder == Some(b.root.id)) && s.canvases_of(b.root.id).next().is_none();
    if bare {
        s.folders.retain(|f| f.id != b.root.id);
        s.saver.write(Write::DropFolder(b.root.id));
    } else {
        let fresh: HashSet<u64> = s.notes.iter().filter(|h| fresh.contains(&h.id) && h.folder.is_some_and(|f| rest.contains(&f))).map(|h| h.id).collect();
        let made: HashSet<u64> = made.intersection(&rest).copied().collect();
        let paths = again::paths(s, b.root.id, &fresh);
        before.add(again::settle(s, b.source, b.origin, b.root.id, &fresh, &made));
        again::remember(s, b.origin, b.root.id, &fresh, &paths);
    }
    match &spaces[..] { [] => {}, [_] => also.insert(0, "1 new space".into()), all => also.insert(0, format!("{} new spaces", all.len())) }
    if before.replaced > 0 { also.push(format!("The {} from last time {} in Trash", many(before.replaced), if before.replaced == 1 { "is" } else { "are" })) }
    if before.kept > 0 { also.push(format!("{} you changed here {}", many(before.kept), if before.kept == 1 { "was kept too" } else { "were kept too" })) }
    let mut names: Vec<String> = went.iter().map(|x| s.space_name(Some(*x)).to_owned()).collect();
    if !bare { names.push(format!("\u{201c}{}\u{201d}", s.folder_name(Some(b.root.id)))) }
    let name = match &names[..] { [all @ .., last] if !all.is_empty() => format!("{} and {last}", all.join(", ")), _ => names.concat() };
    // Whoever waits for it in its window sees what came. Somebody who went on with a note meanwhile stays where they are.
    let ours = matches!(s.over, Some(Over::Bring(_)));
    if ours || s.open.is_none() {
        match went.first() {
            Some(space) => {
                s.enter(Within::Only(Some(*space)));
                s.go(Scope::All);
            }
            None => s.go(Scope::Folder(b.root.id)),
        }
    }
    s.relist();
    s.saver.index();
    if s.open.is_none() && let Some(id) = s.rows.iter().find_map(|r| if let crate::library::Row::Note(i) = r { Some(s.notes[*i].id) } else { None }) {
        s.open_note(id);
    }
    if ours {
        s.over = Some(Over::Bring(Box::new(Bring::Left { came, also, left })));
    } else if s.over.is_none() && !left.is_empty() {
        over::open(s, Over::Bring(Box::new(Bring::Left { came, also, left })), None, tx);
    }
    let verb = if came == 1 { "is" } else { "are" };
    let drawn = match canvases.len() { 0 => String::new(), 1 => ", and 1 canvas in Canvas".into(), n => format!(", and {n} canvases in Canvas") };
    s.say_for(format!("{} {verb} in {name}{drawn}", many(came)), Some(Undo::Brought { notes, folders, canvases, spaces, before: Box::new(before) }), 30.0, tx);
    true
}

/// The space with this name, if nobody else is in it. What comes in is for nobody else to see.
fn own_space(s: &mut App, name: &str) -> (u64, bool) {
    let same = s.spaces.iter().find(|x| fold(&x.name) == fold(name) && s.others_in(Some(x.id)) == 0).map(|x| x.id);
    same.map_or_else(|| (s.add_space(name), true), |id| (id, false))
}

/// What is in `folder` goes to a space, and the folder itself is gone.
fn divide(s: &mut App, source: Source, origin: u64, folder: u64, space: u64, came: &HashSet<u64>, made: &HashSet<u64>) -> again::Before {
    s.change_folder(folder, |f| (f.parent, f.space) = (None, Some(space)));
    s.put_in(folder, Some(space));
    let inside = s.inside(folder);
    let came: HashSet<u64> = s.notes.iter().filter(|h| came.contains(&h.id) && h.folder.is_some_and(|f| inside.contains(&f))).map(|h| h.id).collect();
    let made: HashSet<u64> = made.intersection(&inside).copied().collect();
    let paths = again::paths(s, folder, &came);
    let before = again::settle(s, source, origin, folder, &came, &made);
    again::remember(s, origin, folder, &came, &paths);
    let tops: Vec<u64> = s.folders.iter().filter(|f| f.parent == Some(folder)).map(|f| f.id).collect();
    for f in tops { s.change_folder(f, |f| f.parent = None); }
    s.place_many(|h| h.folder == Some(folder), |h| h.folder = None);
    let drawn: Vec<u64> = s.canvases_of(folder).map(|c| c.id).collect();
    if !drawn.is_empty() { s.put_canvas_at(&drawn, None) }
    s.folders.retain(|f| f.id != folder);
    s.saver.write(Write::DropFolder(folder));
    before
}

/// Takes back everything that came. Notes that were changed since stay, in the Inbox.
pub fn take_back(s: &mut App, notes: &[u64], folders: &[u64], canvases: &[u64], spaces: &[u64], before: again::Before, tx: &mut Tx) {
    again::undo(s, before);
    // Also one that is still being read.
    let open = s.chosen().is_some_and(|id| notes.contains(&id));
    if open { s.close_note(); }
    let gone: std::collections::HashSet<u64> = notes.iter().copied().collect();
    s.notes.retain(|h| !gone.contains(&h.id));
    let inside: Vec<u64> = s.notes.iter().filter(|h| h.folder.is_some_and(|f| folders.contains(&f))).map(|h| h.id).collect();
    for id in inside { s.move_note(id, None, tx); }
    // One that somebody put in there since stays, outside of it.
    let drawn: Vec<u64> = folders.iter().flat_map(|f| s.canvases_of(*f)).map(|c| c.id).filter(|c| !canvases.contains(c)).collect();
    if !drawn.is_empty() { s.put_canvas_at(&drawn, None) }
    s.folders.retain(|f| !folders.contains(&f.id));
    s.saver.write(Write::Forget { notes: notes.to_vec(), folders: folders.to_vec() });
    s.apps.canvas.all.retain(|c| !canvases.contains(&c.id));
    for c in canvases { s.saver.write(Write::DropCanvas(*c)); }
    for x in spaces { s.drop_empty_space(*x); }
    s.look_again();
    s.scope = Scope::All;
    s.relist();
    if open && !s.phone.get() { s.show_first() }
    s.say("The import was undone", None, tx);
}

pub fn view(s: &App, w: &Bring, t: Theme, win: (f32, f32)) -> El {
    if let Some(b) = &s.bringing {
        return working(b, t, win);
    }
    match w {
        Bring::From => from(t, win),
        Bring::How(source) => how(*source, t, win),
        Bring::Vaults(all) => which(all, t, win),
        Bring::Left { came, also, left } => told(*came, also, left, t, win),
    }
}

fn body(title: String, under: String, t: Theme) -> El {
    col().w_full().px(26.0).pt(26.0).pb(22.0)
        .child(text(title).font(theme::UI_TITLE).color(t.ink).w_full().wrap().pr(if t.phone { 28.0 } else { 0.0 }))
        .children((!under.is_empty()).then(|| text(under).font(theme::UI).color(t.soft).wrap().w_full().mt(7.0)))
        .child(el().h(16.0))
}

/// One thing to choose from, with what it is under its name.
fn choice(key: String, source: Source, name: &str, about: &str, t: Theme) -> El {
    row().key(key).w_full().min_h(58.0).px(14.0).py(9.0).gap(14.0).items_center().radius(10.0).border(1.0, t.line).hover_fill(t.wash).press_fill(t.chosen)
        .role("button").label(format!("{name}. {about}")).focusable(true).focus_ring(2.0, 1.0, t.ink)
        .child(icon(source.logo(), 34.0))
        .child(col().grow(1.0).min_w(0.0).gap(1.0).child(text(name.to_owned()).font(theme::UI_ON).color(t.ink).w_full().truncate()).child(ui::small(t, about.to_owned()).w_full().wrap()))
        .child(icon(&icons::CHEV, 16.0).color(t.soft))
}

fn from(t: Theme, win: (f32, f32)) -> El {
    let rows = sources().into_iter().enumerate().map(|(i, (source, about))| {
        choice(format!("bring-{i}"), source, source.name(), about, t).on_press(move |s: &mut App, tx: &mut Tx| pick(s, source, tx))
    }).collect::<Vec<_>>();
    let w = body("Import notes".into(), "Your folders, tags, pictures and dates are imported too. Nothing changes in the other app.".into(), t)
        .child(col().w_full().gap(8.0).children(rows))
        .child(row().w_full().pt(18.0).justify_end().child(ui::plain(t, "bring-not", "Not now").on_press(over::close)));
    ui::window_around(t, win, 480.0, "Import notes", w)
}

/// The vaults by name, and the way to one that isn't among them.
fn which(all: &[vaults::Vault], t: Theme, win: (f32, f32)) -> El {
    let rows = all.iter().enumerate().map(|(i, v)| {
        let path = v.path.clone();
        choice(format!("vault-{i}"), Source::Obsidian, &v.name, &v.place, t).on_press(move |s: &mut App, tx: &mut Tx| begin(s, Source::Obsidian, vec![path.clone()], tx))
    }).collect::<Vec<_>>();
    let w = body("Which vault?".into(), "It is only read. Nothing changes in Obsidian.".into(), t)
        .child(col().key("vaults").w_full().max_h((win.1 - 320.0).max(140.0)).scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge().child(col().w_full().gap(8.0).children(rows)))
        .child(row().w_full().pt(18.0).gap(8.0).justify_end()
            .child(ui::plain(t, "bring-back", "Back").on_press(|s: &mut App, tx: &mut Tx| open(s, tx)))
            .child(ui::outline(t, "bring-choose", "Choose another folder").on_press(|s: &mut App, tx: &mut Tx| choose(s, Source::Obsidian, tx))));
    ui::window_around(t, win, 480.0, "Which vault?", w)
}

fn how(source: Source, t: Theme, win: (f32, f32)) -> El {
    let (all, press) = steps(source).unwrap_or_default();
    let under = if t.phone { format!("{} makes the file only on a computer. Send it to this phone afterwards.", source.name()) } else { format!("Nothing changes in {}.{}", source.name(), if source == Source::Notion { " Each teamspace becomes a space here." } else { "" }) };
    let rows = all.iter().enumerate().map(|(i, words)| {
        row().w_full().gap(12.0)
            .child(el().w(24.0).h(24.0).radius(12.0).fill(t.chosen).center().child(text((i + 1).to_string()).font(theme::UI_SMALL).color(t.ink)))
            .child(text(*words).font(theme::UI).color(t.ink).wrap().grow(1.0).min_w(0.0).pt(2.0))
    }).collect::<Vec<_>>();
    let w = col().w_full().px(26.0).pt(26.0).pb(22.0)
        .child(row().w_full().gap(12.0).items_center().pr(if t.phone { 28.0 } else { 0.0 }).child(icon(source.logo(), 34.0)).child(text(format!("Import from {}", source.name())).font(theme::UI_TITLE).color(t.ink).grow(1.0).min_w(0.0).wrap()))
        .child(text(under).font(theme::UI).color(t.soft).wrap().w_full().mt(12.0))
        .child(col().w_full().gap(14.0).mt(20.0).mb(24.0).children(rows))
        .child(row().w_full().gap(8.0).justify_end()
            .child(ui::plain(t, "bring-back", "Back").on_press(|s: &mut App, tx: &mut Tx| open(s, tx)))
            .child(ui::primary(t, "bring-choose", press).on_press(move |s: &mut App, tx: &mut Tx| choose(s, source, tx))));
    ui::window_around(t, win, 480.0, &format!("Import from {}", source.name()), w)
}

/// How far it is, from 0 to 1, and in words.
fn far(b: &Bringing) -> (f32, String) {
    if b.total == 0 {
        return (0.0, if b.looked == 0 { "Reading the files".into() } else { format!("Reading {} files", thousands(b.looked)) });
    }
    let done = b.heads.len().min(b.total);
    (done as f32 / b.total as f32, format!("{} of {}", thousands(done), many(b.total)))
}

fn whence(b: &Bringing) -> String {
    format!("Importing from {}", if b.source == Source::Markdown { "your files" } else { b.source.name() })
}

fn line(b: &Bringing, t: Theme, wide: f32, high: f32) -> El {
    let (part, says) = far(b);
    let track = el().w(wide).h(high).radius(high / 2.0).fill(t.chosen).clip_x().role("progressbar").label(says);
    if b.total == 0 {
        let w = wide * 0.3;
        return track.child(el().absolute(-w + (wide + w) * b.sweep, 0.0).w(w).h(high).radius(high / 2.0).fill(t.ink));
    }
    track.child(el().h(high).w((wide * part).max(high)).radius(high / 2.0).fill(t.ink))
}

fn percent(b: &Bringing) -> String {
    if b.total == 0 { String::new() } else { format!("{}%", (far(b).0 * 100.0) as u32) }
}

/// The same in the sidebar while the window is closed. It opens the window again.
pub fn progress(s: &App, t: Theme) -> Option<El> {
    let b = s.bringing.as_ref().filter(|_| !matches!(s.over, Some(Over::Bring(_))))?;
    let (_, says) = far(b);
    let wide = if t.phone { s.shown_widths.get().side - 40.0 } else { s.shown_widths.get().side - 38.0 };
    Some(col().key("bringing").w_full().px(if t.phone { 0.0 } else { 19.0 }).py(10.0).gap(7.0).hover_fill(t.wash).press_fill(t.chosen)
        .role("button").label(format!("{}, {says}", whence(b))).focusable(true).focus_ring(2.0, -2.0, t.ink).on_press(open)
        .child(row().w_full().gap(8.0).child(text(whence(b)).font(t.ui_small()).color(t.ink).grow(1.0).min_w(0.0).truncate()).child(text(percent(b)).font(t.ui_small()).color(t.soft)))
        .child(line(b, t, wide, 4.0))
        .child(text(says).font(t.ui_small()).color(t.soft).truncate()))
}

fn working(b: &Bringing, t: Theme, win: (f32, f32)) -> El {
    let (_, says) = far(b);
    let held = if b.files == 0 { String::new() } else if b.files == 1 { "1 picture or file".into() } else { format!("{} pictures and files", thousands(b.files)) };
    let wide = 428.0f32.min(win.0 - 76.0);
    let w = body(whence(b), "You can close this and keep writing. The sidebar shows the progress.".into(), t)
        .child(line(b, t, wide, 8.0).key("bar"))
        .child(row().w_full().mt(10.0).gap(8.0).child(ui::small(t, says).grow(1.0).min_w(0.0).wrap()).children((!t.phone).then(|| ui::small(t, held.clone()))).child(text(percent(b)).font(theme::UI_SMALL).color(t.ink)))
        .children((t.phone && !held.is_empty()).then(|| ui::small(t, held).pt(2.0)))
        .child(row().w_full().pt(24.0).gap(8.0).justify_end()
            .child(ui::plain(t, "bring-stop", "Stop").on_press(|s: &mut App, _: &mut Tx| if let Some(b) = &s.bringing { b.stop.store(true, Ordering::Relaxed) }))
            .child(ui::outline(t, "bring-hide", "Close").on_press(over::close)));
    ui::window_around(t, win, 480.0, "Importing", w)
}

fn told(came: usize, also: &[String], left: &[String], t: Theme, win: (f32, f32)) -> El {
    let title = if came == 0 { "Nothing was imported".to_owned() } else { format!("{} imported", many(came)) };
    let lines = left.iter().take(200).map(|l| text(l.clone()).font(theme::UI).color(t.ink).wrap().w_full().selectable(true)).collect::<Vec<_>>();
    let with = also.iter().map(|x| row().w_full().gap(10.0).items_center().child(icon(&icons::CHECK, 15.0).color(t.soft)).child(text(x.clone()).font(theme::UI).color(t.ink).grow(1.0).min_w(0.0).wrap())).collect::<Vec<_>>();
    let both = came > 0 && !left.is_empty();
    let mut w = body(title, String::new(), t)
        .children((!also.is_empty()).then(|| col().w_full().gap(10.0).children(with)))
        .children(both.then(|| text("These could not be imported").font(theme::UI_ON).color(t.ink).mt(if also.is_empty() { 0.0 } else { 18.0 }).mb(10.0)));
    if !left.is_empty() { w = w.child(col().key("left").w_full().max_h(300.0).scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge().child(col().w_full().gap(10.0).children(lines))) }
    w = w.child(row().w_full().pt(20.0).gap(8.0).justify_end()
        .children((came == 0).then(|| ui::plain(t, "bring-back", "Back").on_press(|s: &mut App, tx: &mut Tx| open(s, tx))))
        .child(ui::primary(t, "bring-fine", if came == 0 { "Close" } else { "Done" }).on_press(over::close)));
    ui::window_around(t, win, 480.0, "Import", w)
}

/// From how wide a window Archie stands beside the words.
const BESIDE: f32 = 700.0;

/// Instead of everything else, until there is a note.
pub fn welcome(s: &App, t: Theme, win: (f32, f32)) -> El {
    let big = |e: El| e.h(44.0).px(20.0);
    let syncs = s.me().is_some_and(|m| m.spaces.iter().any(|x| x.open));
    let dark = s.sync.held.dark;
    let (title, words) = match s.me() {
        _ if dark => ("Your notes are locked", "They are encrypted, and this device can\u{2019}t open them yet. Approve it on another device, or use your recovery key."),
        _ if s.arriving() => ("Getting your notes", "They show up here as they download. You can keep writing."),
        Some(_) if syncs && s.sync.away => ("You are offline", "Your notes download when you are online again. You can keep writing."),
        Some(_) if syncs => ("You are signed in", "What you write here syncs to your other devices."),
        Some(_) => ("You are signed in", "Your notes are saved on this device. With Plus they are on your other devices too."),
        None if !s.can_sync() => ("Welcome to Sandstone", "Your notes are saved on this device. You don\u{2019}t need an account, and every app is free."),
        None => ("Welcome to Sandstone", "Your notes are saved on this device. You can add an account later if you want them on your other devices too."),
    };
    let buttons = row().gap(10.0)
        .children(dark.then(|| big(ui::primary(t, "first-let-in", "Approve")).on_press(|s: &mut App, tx: &mut Tx| crate::safe::open(s, crate::safe::Step::Door, tx))))
        .child(big(if dark { ui::outline(t, "first-new", "New note") } else { ui::primary(t, "first-new", "New note") }).on_press(|s: &mut App, tx: &mut Tx| s.new_note(tx))
            .on_hover_change(|s: &mut App, on, tx: &mut Tx| if on { s.archie.hops(tx) }))
        .children((!dark).then(|| big(ui::outline(t, "first-bring", "Import notes")).on_press(|s: &mut App, tx: &mut Tx| { s.archie.eats(tx); open(s, tx) })
            .on_hover_change(|s: &mut App, on, tx: &mut Tx| s.archie.hungry(on, tx))
            .on_pressing_change(|s: &mut App, on, tx: &mut Tx| s.archie.hungry(on, tx))));
    // Archie stands beside the words, or over them where the window is narrow. In a low window there is only room for the words.
    // A phone on its side has its camera at one end.
    let room = s.room.get();
    let free = win.0 - room.left - room.right;
    let beside = free >= BESIDE;
    let he = if beside { archie::fits(win.1 - 120.0, 216.0f32.min(archie::across(free - 48.0 - 430.0 - 16.0))) } else { archie::fits(win.1 - 430.0 - room.top, 148.0) };
    let wide = if beside { 430.0 } else { 440.0f32.min(free - 48.0) };
    let words = col().w(wide)
        .child(text(title).font(theme::UI_BIG).color(t.ink).w_full().wrap())
        .child(text(words).font(theme::UI_LEAD).color(t.soft).wrap().w_full().mt(12.0).mb(24.0))
        .child(buttons)
        .children((s.me().is_none() && s.can_sync()).then(|| row().key("first-account").w_full().mt(26.0).ml(-8.0).items_center()
            .child(el().key("first-sign-in").h(32.0).px(8.0).radius(8.0).center().hover_fill(t.wash).press_fill(t.chosen)
                .role("button").label("Sign in").focusable(true).focus_ring(2.0, 0.0, t.ink).on_press(crate::account::open)
                .child(row().gap(5.0).child(text("Have notes in Sandstone already?").font(theme::UI).color(t.soft)).child(text("Sign in").font(theme::UI_ON).color(t.ink))))));
    let inner = if beside {
        row().items_center().gap(16.0).child(words).children(he.map(|w| archie::view(s, t, w, Words::Left)))
    } else {
        col().gap(28.0).children(he.map(|w| archie::view(s, t, w, Words::Below))).child(words)
    };
    col().key("root").w_full().h_full().fill(t.paper).pl(room.left).pr(room.right).center().child(inner).child(el().h(win.1 * 0.08)).children(s.top_band())
        .on_pointer_move_local(|s: &mut App, p, tx: &mut Tx| s.archie.points(Some([p.window_x, p.window_y]), tx))
        .on_hover_change(|s: &mut App, on, tx: &mut Tx| if !on { s.archie.points(None, tx) })
}
