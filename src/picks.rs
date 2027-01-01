//! Several folders and notes at once: chosen with Ctrl, Cmd or Shift, or one by one from the menu of one of them. What
//! is done with them then is one thing, with one Undo.

use std::collections::HashSet;

use rune::{El, Tx, col, row, text};

use crate::app::App;
use crate::library::{Row, Scope, Undo};
use crate::popup::{self, At, Menu, act, list};
use crate::theme::Theme;
use crate::list::tool;
use crate::menu::line;
use crate::{icons, tags::many};

#[derive(Clone, Debug, Default)]
pub struct Picks {
    /// Folders.
    pub ids: Vec<u64>,
    pub notes: Vec<u64>,
    /// It began in the list of notes, so what can be done with them is shown there.
    pub list: bool,
    /// A press alone adds one or takes it out again, until somebody is done.
    pub each: bool,
    pub from: Option<u64>,
    pub from_note: Option<u64>,
    /// The menu of folders that is open is for all of them.
    pub moving: bool,
}

impl Picks {
    pub fn any(&self) -> bool {
        self.each || !self.ids.is_empty() || !self.notes.is_empty()
    }

    /// Whether what is done with this note is done with others too.
    pub fn has_note(&self, id: u64) -> bool {
        self.notes.contains(&id) && self.notes.len() + self.ids.len() > 1
    }

    pub fn has_folder(&self, id: u64) -> bool {
        self.ids.contains(&id) && self.notes.len() + self.ids.len() > 1
    }

    /// "2 folders and 3 notes"
    pub fn words(&self) -> String {
        count(self.ids.len(), self.notes.len())
    }
}

fn count(folders: usize, notes: usize) -> String {
    let f = if folders == 1 { "1 folder".into() } else { format!("{folders} folders") };
    match (folders, notes) {
        (_, 0) => f,
        (0, n) => many(n),
        (_, n) => format!("{f}, {}", many(n)),
    }
}

/// A folder in the sidebar was pressed.
pub fn press(s: &mut App, id: u64, tx: &mut Tx) {
    let m = tx.mods();
    let here = match s.scope {
        Scope::Folder(f) if s.with_list() => Some(f),
        _ => None,
    };
    if m.shift && let Some(from) = s.picks.from.or(here) {
        let all: Vec<u64> = s.tree(false).into_iter().map(|x| x.0).collect();
        if let (Some(a), Some(b)) = (all.iter().position(|x| *x == from), all.iter().position(|x| *x == id)) {
            s.picks.ids = all[a.min(b)..=a.max(b)].to_vec();
            s.picks.from = Some(from);
            return;
        }
    }
    if m.cmd || m.shift || s.picks.each {
        // The one that is open is chosen already, as it looks.
        if !s.picks.any() && let Some(f) = here && f != id { s.picks.ids.push(f) }
        match s.picks.ids.iter().position(|x| *x == id) {
            Some(i) => drop(s.picks.ids.remove(i)),
            None => s.picks.ids.push(id),
        }
        s.picks.from = Some(id);
        return;
    }
    s.picks = Picks::default();
    s.go(Scope::Folder(id));
}

/// The notes of the list, from top to bottom.
fn listed(s: &App) -> Vec<u64> {
    s.rows.iter().filter_map(|r| if let Row::Note(i) = r { Some(s.notes[*i].id) } else { None }).collect()
}

/// A note in the list was pressed. Says whether that only chose it.
pub fn press_note(s: &mut App, id: u64, tx: &mut Tx) -> bool {
    let m = tx.mods();
    let open = s.chosen().filter(|_| !s.phone.get());
    if m.shift && let Some(from) = s.picks.from_note.or(open) {
        let all = listed(s);
        if let (Some(a), Some(b)) = (all.iter().position(|x| *x == from), all.iter().position(|x| *x == id)) {
            s.picks.notes = all[a.min(b)..=a.max(b)].to_vec();
            (s.picks.from_note, s.picks.list) = (Some(from), true);
            return true;
        }
    }
    if m.cmd || m.shift || s.picks.each {
        if !s.picks.any() && let Some(o) = open && o != id && listed(s).contains(&o) { s.picks.notes.push(o) }
        match s.picks.notes.iter().position(|x| *x == id) {
            Some(i) => drop(s.picks.notes.remove(i)),
            None => s.picks.notes.push(id),
        }
        (s.picks.from_note, s.picks.list) = (Some(id), true);
        return true;
    }
    s.picks = Picks::default();
    false
}

/// The menu of a note in the list, or of all that are chosen when it is one of them.
pub fn note_menu(s: &mut App, id: u64, at: At, tx: &mut Tx) {
    let some = s.picks.has_note(id);
    if !some { s.picks = Picks::default() }
    popup::open(s, if some { Menu::Picked { at } } else { Menu::Note { id, at } }, tx);
}

/// The menu of a folder, or of all that are chosen when it is one of them.
pub fn menu(s: &mut App, id: u64, at: At, tx: &mut Tx) {
    let some = s.picks.has_folder(id);
    if !some { s.picks = Picks::default() }
    popup::open(s, if some { Menu::Picked { at } } else { Menu::Folder { id, at } }, tx);
}

pub fn done(s: &mut App) -> bool {
    std::mem::take(&mut s.picks).any()
}

/// The folders that are chosen and in no other that is, and the notes that are in none of them.
fn both(s: &App, p: &Picks) -> (Vec<u64>, Vec<u64>) {
    let folders = s.outermost(&p.ids);
    let inside: HashSet<u64> = folders.iter().flat_map(|f| s.inside(*f)).collect();
    let notes = s.notes.iter().filter(|h| p.notes.contains(&h.id) && !h.folder.is_some_and(|f| inside.contains(&f))).map(|h| h.id).collect();
    (folders, notes)
}

/// One message for what was two things, and one Undo.
fn say(s: &mut App, words: String, all: Vec<Option<Undo>>, tx: &mut Tx) {
    let mut all: Vec<Undo> = all.into_iter().flatten().collect();
    let undo = if all.len() > 1 { Some(Undo::All(all)) } else { all.pop() };
    s.say(words, undo, tx);
}

fn said(s: &mut App) -> Option<Undo> {
    s.toast.take().and_then(|t| t.undo)
}

/// Everything that is chosen goes to the Trash.
pub fn delete(s: &mut App, tx: &mut Tx) {
    let p = std::mem::take(&mut s.picks);
    let (folders, notes) = both(s, &p);
    let notes: Vec<u64> = notes.into_iter().filter(|id| s.note(*id).is_some_and(|h| h.trashed.is_none())).collect();
    if notes.is_empty() {
        return s.remove_folders(&folders, true, tx);
    }
    s.toast = None;
    let was = s.trash_many(&notes);
    let first = (!was.0.is_empty()).then_some(Undo::Notes { was: was.0, open: was.1, pins: None });
    if folders.is_empty() {
        return say(s, format!("{} moved to Trash", many(notes.len())), vec![first], tx);
    }
    s.remove_folders(&folders, true, tx);
    let second = said(s);
    say(s, format!("{} deleted. The notes are in Trash", count(folders.len(), notes.len())), vec![first, second], tx);
}

/// Everything that is chosen goes to a folder of `space`, or to its Inbox. Folders can't be in the Inbox, and stay.
pub fn move_to(s: &mut App, space: crate::spaces::Id, to: Option<u64>, tx: &mut Tx) {
    if s.lost_space(space, tx) { return }
    let p = std::mem::take(&mut s.picks);
    let (folders, notes) = both(s, &p);
    let folders = if to.is_some() { folders } else { Vec::new() };
    // Not into one of themselves.
    if to.is_some_and(|t| s.path(t).iter().any(|x| folders.contains(x))) {
        s.picks = p;
        return;
    }
    s.toast = None;
    let last = s.folders.iter().rev().find(|f| f.parent == to && !folders.contains(&f.id)).map(|f| f.id);
    let first = if folders.is_empty() { None } else { s.move_folders(&folders, space, to, last, tx); said(s) };
    let was = s.place_many(|h| notes.contains(&h.id) && (h.folder != to || h.space != space || h.trashed.is_some()), |h| (h.folder, h.space, h.trashed) = (to, space, None));
    s.relist();
    let second = (!was.is_empty()).then(|| Undo::notes(was));
    if first.is_none() && second.is_none() { return }
    let mut place = s.folder_name(to).to_owned();
    if to.is_none() && !s.spaces.is_empty() { place = format!("{place} in {}", s.space_name(space)) }
    say(s, format!("{} moved to {place}", count(folders.len(), notes.len())), vec![first, second], tx);
}

/// Out of the Trash, each to where it was.
fn put_back(s: &mut App, tx: &mut Tx) {
    let ids = std::mem::take(&mut s.picks).notes;
    let have: HashSet<u64> = s.folders.iter().map(|f| f.id).collect();
    let was = s.place_many(|h| ids.contains(&h.id) && h.trashed.is_some(), |h| (h.trashed, h.folder) = (None, h.folder.filter(|f| have.contains(f))));
    s.relist();
    s.say(format!("{} put back", many(was.len())), Some(Undo::notes(was)), tx);
}

fn keep(s: &mut App, tx: &mut Tx) {
    let ids = std::mem::take(&mut s.picks).ids;
    s.remove_folders(&ids, false, tx);
}

fn move_menu(s: &mut App, at: At, tx: &mut Tx) {
    popup::move_picked(s, at, tx);
}

/// Every note of the list, or none when all of them are.
fn every(s: &mut App) {
    let all = listed(s);
    s.picks.notes = if s.picks.notes.len() == all.len() { Vec::new() } else { all };
    (s.picks.list, s.picks.each) = (true, true);
}

/// Every note of the list, from the keyboard. False when there is no list to choose from.
pub fn choose_all(s: &mut App) -> bool {
    if !s.with_list() { return false }
    let all = listed(s);
    if all.is_empty() { return false }
    s.picks.ids.clear();
    (s.picks.notes, s.picks.list) = (all, true);
    // The keyboard is about the list now, so Delete isn't for the words.
    s.left = true;
    true
}

/// What goes to the Trash with these folders.
pub fn with(s: &App, ids: &[u64]) -> String {
    let all: HashSet<u64> = ids.iter().flat_map(|id| s.inside(*id)).collect();
    match s.notes.iter().filter(|h| h.trashed.is_none() && h.folder.is_some_and(|f| all.contains(&f))).count() {
        0 => "Delete".into(),
        n => format!("Delete with {}", many(n)),
    }
}

/// How many are chosen and what can be done with them, at the foot of the sidebar or of the list.
pub fn bar(s: &App, t: Theme, list: bool) -> Option<El> {
    let p = &s.picks;
    // Beside an app there is no list.
    if !p.any() || (p.list && s.with_list()) != list { return None }
    let some = !p.ids.is_empty() || !p.notes.is_empty();
    let words = if some { p.words() } else if list { "Press each note".into() } else { "Press each folder".into() };
    let back = list && s.scope == Scope::Trash;
    let edge = if t.phone { 0.0 } else { 10.0 };
    Some(row().key("picks").w_full().h(t.tall(44.0)).pl(if t.phone && !list { 0.0 } else { 18.0 }).pr(edge).gap(if list { 2.0 } else { 4.0 }).items_center()
        .child(text(words).font(t.ui_small()).color(t.ink).grow(1.0).min_w(0.0).truncate())
        .children(list.then(|| tool("picks-every", &icons::CHECK, "Select all", t).on_press(every)))
        .children((some && back).then(|| tool("picks-back", &icons::BACK, "Put back", t).on_press(put_back)))
        .children((some && !back && !p.notes.is_empty()).then(|| tool("picks-move", &icons::FOLDER, "Move to folder", t).on_press(|s: &mut App, tx: &mut Tx| move_menu(s, At::Key("picks-move".into()), tx))))
        .children((some && p.notes.is_empty()).then(|| tool("picks-new", &icons::NEWF, "Move to a new folder", t).on_press(gather)))
        .children((some && p.notes.is_empty()).then(|| tool("picks-keep", &icons::MINUS, "Remove, keep notes", t).on_press(keep)))
        .children((some && !back).then(|| tool("picks-delete", &icons::TRASH, if p.ids.is_empty() { "Move to Trash".into() } else { with(s, &p.ids) }, t).on_press(delete)))
        .child(tool("picks-done", &icons::X, "Done", t).on_press(|s: &mut App| { done(s); })))
}

/// The menu of all of them.
pub fn all(s: &App, t: Theme, at: &At) -> El {
    let (p, at, at2) = (&s.picks, at.clone(), at.clone());
    let m = list(t, &p.words());
    if s.scope == Scope::Trash && p.list {
        return m.child(act("m-back", &icons::BACK, "Put back", t, put_back));
    }
    let only = p.notes.is_empty();
    m.child(col().w_full()
        .children((!only).then(|| act("m-move", &icons::FOLDER, "Move to folder", t, move |s, tx| move_menu(s, at.clone(), tx))))
        .children(only.then(|| act("m-gather", &icons::NEWF, "Move to a new folder", t, gather)))
        .children(only.then(|| act("m-section", &icons::SECTION, "Move to a section", t, move |s, tx| {
            let ids = s.picks.ids.clone();
            popup::open(s, Menu::Sections { ids, at: at2.clone() }, tx);
        })))
        .child(line(t))
        .children(only.then(|| act("m-remove", &icons::MINUS, "Remove, keep notes", t, keep)))
        .child(act("m-delete", &icons::TRASH, if p.ids.is_empty() { "Move to Trash".into() } else { with(s, &p.ids) }, t, delete)))
}

/// Puts them in a folder that is made for them, where the first of them was.
fn gather(s: &mut App, tx: &mut Tx) {
    let ids = std::mem::take(&mut s.picks).ids;
    let ids = s.outermost(&ids);
    let Some(first) = ids.first().and_then(|id| s.folder(*id)).cloned() else { return };
    let to = s.add_folder_to("New folder", first.parent, s.around(first.space));
    let before = s.before(first.id).filter(|x| *x != to);
    s.move_folder(to, first.parent, before, tx);
    s.move_folders(&ids, first.space, Some(to), None, tx);
    s.toast = None;
    s.go(Scope::Folder(to));
    popup::name_folder(s, Some(to), None, At::Key(format!("folder{to:x}")), tx);
}
