//! What can still be undone once its message is gone, the newest first.
//!
//! A step is only undone while everything it changed is as it left it. Whatever somebody did to the same things since, here or on
//! another device, is never written over.

use rune::Tx;

use crate::app::App;
use crate::apps::{canvas, tasks};
use crate::library::{Toast, Undo};
use crate::doc::Kind;
use crate::plan::Plan;
use crate::store::{Folder, Head};

/// One of the things a step changed, as it was right after that.
#[derive(Clone, Debug, PartialEq)]
pub enum Seen {
    Note(u64, Option<Box<Head>>),
    Folder(u64, Option<Box<Folder>>),
    Canvas(Option<canvas::Was>),
    Task(u64, Option<Plan>),
    Tick(u64, Option<Kind>),
    /// A task that was added, and whether somebody gave it other words since.
    Added(u64, bool),
    /// The name of a canvas or a space.
    Name(u64, String),
    /// A folder or section that was just made, while nothing is in it.
    New(u64),
}

struct Step {
    words: String,
    undo: Undo,
    seen: Vec<Seen>,
}

#[derive(Default)]
pub struct Back {
    steps: Vec<Step>,
    /// Somebody wrote in the open note after the last step, so that goes back first.
    pub wrote: bool,
    /// How many were made while a message that offers to undo something older is still there.
    late: usize,
    /// The last one was made in a menu that is still open. Every letter of a date changes it, and all of them are one step.
    going: bool,
}

/// How many steps are kept, and how many things in all of them.
const STEPS: usize = 50;
const THINGS: usize = 20_000;

/// Everything this changes back, as it is now. `None` is for what can only be undone from its message.
pub fn look(s: &App, u: &Undo) -> Option<Vec<Seen>> {
    let note = |id: u64| Seen::Note(id, s.note(id).map(|h| {
        // Its words and when they were written have an undo of their own.
        Box::new(Head { title: String::new(), preview: String::new(), edited: 0, picture: None, ..h.clone() })
    }));
    let folder = |id: u64| Seen::Folder(id, s.folder(id).or(s.section(id)).cloned().map(Box::new));
    let drawn = |id: u64| Seen::Canvas(s.canvas(id).map(|c| (c.id, c.space, c.folder)));
    Some(match u {
        Undo::Notes { was, pins: None, .. } => was.iter().map(|h| note(h.id)).collect(),
        Undo::Folders(was) => was.iter().map(|f| folder(f.id)).collect(),
        Undo::Canvases(was) => was.iter().map(|c| drawn(c.0)).collect(),
        Undo::Folder { gone, folders, notes, canvases, .. } => gone.iter().chain(folders).map(|f| folder(f.id))
            .chain(notes.iter().map(|h| note(h.id))).chain(canvases.iter().map(|c| drawn(c.0))).collect(),
        Undo::Board { folder: f, notes, .. } => std::iter::once(folder(*f)).chain(notes.iter().map(|h| note(h.id))).collect(),
        Undo::Task { note, block, .. } => vec![Seen::Task(*block, tasks::plan_of(s, *note, *block))],
        Undo::Ticks { note, was } => was.iter().map(|(b, _)| Seen::Tick(*b, tasks::kind_of(s, *note, *b))).collect(),
        Undo::Added { note, block, words } => vec![Seen::Added(*block, tasks::words_of(s, *note, *block).is_some_and(|w| w != *words))],
        Undo::CanvasName(id, _) => vec![Seen::Name(*id, s.canvas(*id).filter(|_| s.may_draw(*id))?.name.clone())],
        Undo::SpaceName(id, _) => vec![Seen::Name(*id, s.spaces.iter().find(|x| x.id == *id).filter(|_| s.owns(Some(*id)))?.name.clone())],
        Undo::NewFolder(id) => {
            let f = s.folder(*id).or(s.section(*id)).filter(|f| s.is_empty_folder(f) && s.may_take_folder(f))?;
            vec![folder(f.id), Seen::New(f.id)]
        }
        Undo::Look(was) => was.iter().map(|f| folder(f.id)).collect(),
        Undo::All(all) => all.iter().map(|u| look(s, u)).collect::<Option<Vec<_>>>()?.concat(),
        _ => return None,
    })
}

/// Takes the message away. What it offered to undo can be undone with the key from now on.
pub fn put_by(s: &mut App) {
    let late = std::mem::take(&mut s.back.late);
    let Some(Toast { words, undo: Some(undo), seen: Some(seen), .. }) = s.toast.take() else { return };
    let at = s.back.steps.len().saturating_sub(late);
    s.back.steps.insert(at, Step { words, undo, seen });
    short(s);
}

/// Remembers a step that shows by itself what it did, as a tick does, and so has no message.
pub fn keep(s: &mut App, words: impl Into<String>, undo: Undo) {
    let Some(seen) = look(s, &undo) else { return };
    let words = words.into();
    s.back.wrote = false;
    let going = std::mem::replace(&mut s.back.going, s.menu.is_some());
    let same = |x: &Step| x.words == words && x.seen.len() == seen.len() && x.seen.iter().zip(&seen).all(|(a, b)| a.id() == b.id());
    if going && let Some(x) = s.back.steps.last_mut().filter(|x| same(x)) {
        x.seen = seen;
        return;
    }
    if s.toast.as_ref().is_some_and(|t| t.undo.is_some()) { s.back.late += 1 }
    s.back.steps.push(Step { words, undo, seen });
    short(s);
}

/// The name of something in such a message, which has room for a few words.
pub fn named(words: &str) -> String {
    let words = words.trim();
    let short: String = words.chars().take(40).collect();
    format!("\u{201c}{}{}\u{201d}", short.trim_end(), if short.len() < words.len() { "\u{2026}" } else { "" })
}

/// The same for what a note was before, if anything of it changed.
pub fn note(s: &mut App, was: Option<Head>, words: impl Into<String>) {
    if let Some(was) = was.filter(|w| s.note(w.id).is_some_and(|h| h != w)) { keep(s, words, Undo::notes(vec![was])) }
}

/// Notes that were just made: undone they are in the Trash.
pub fn made(s: &App, ids: &[u64]) -> Undo {
    Undo::notes(ids.iter().filter_map(|id| Some(Head { trashed: Some(crate::when::now()), ..s.note(*id)?.clone() })).collect())
}

/// Changes how a folder looks or when it is due, and remembers what it was.
pub fn folder(s: &mut App, id: u64, words: impl Into<String>, f: impl FnOnce(&mut Folder)) {
    let Some(was) = s.folder(id).or(s.section(id)).cloned() else { return };
    s.change_folder(id, f);
    if s.folder(id).or(s.section(id)).is_some_and(|x| *x != was) { keep(s, words, Undo::Look(vec![was])) }
}

/// A menu opened or closed: what is changed from now on is another step.
pub fn menu(s: &mut App) { s.back.going = false }

/// Whether the last step is newer than the one that the message offers to undo.
pub fn newer(s: &App) -> bool { s.back.late > 0 }

impl Seen {
    fn id(&self) -> u64 {
        match self {
            Seen::Note(id, _) | Seen::Folder(id, _) | Seen::Task(id, _) | Seen::Tick(id, _) | Seen::Added(id, _) | Seen::Name(id, _) | Seen::New(id) => *id,
            Seen::Canvas(c) => c.map_or(0, |c| c.0),
        }
    }
}

fn short(s: &mut App) {
    let all = &mut s.back.steps;
    let mut left = THINGS;
    let keep = all.iter().rev().take(STEPS).take_while(|x| { let ok = x.seen.len() <= left; left = left.saturating_sub(x.seen.len()); ok }).count();
    all.drain(..all.len() - keep);
}

/// Undoes the last step that nothing happened to since, and says which one that was.
pub fn undo(s: &mut App, tx: &mut Tx) -> bool {
    loop {
        // What the message offers is next once nothing newer is left.
        if !newer(s) && s.toast.as_ref().is_some_and(|t| t.undo.is_some()) { s.undo_toast(tx); return true }
        let Some(x) = s.back.steps.pop() else { return false };
        s.back.late = s.back.late.saturating_sub(1);
        if look(s, &x.undo).as_ref() != Some(&x.seen) { continue }
        // A message that is there offers something older. That can still be undone after this.
        put_by(s);
        s.toast = Some(Toast { words: String::new(), undo: Some(x.undo), until: 0.0, seen: None });
        s.undo_toast(tx);
        s.say(format!("Undone: {}", x.words), None, tx);
        return true;
    }
}
