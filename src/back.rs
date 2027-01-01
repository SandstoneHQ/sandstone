//! What can still be undone once its message is gone, the newest first.
//!
//! A step is only undone while everything it changed is as it left it. Whatever somebody did to the same things since, here or on
//! another device, is never written over.

use rune::Tx;

use crate::app::App;
use crate::apps::{canvas, tasks};
use crate::library::{Toast, Undo};
use crate::plan::Plan;
use crate::store::{Folder, Head};

/// One of the things a step changed, as it was right after that.
#[derive(Clone, Debug, PartialEq)]
pub enum Seen {
    Note(u64, Option<Box<Head>>),
    Folder(u64, Option<Box<Folder>>),
    Canvas(Option<canvas::Was>),
    Task(u64, Option<Plan>),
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
    let folder = |id: u64| Seen::Folder(id, s.folder(id).cloned().map(Box::new));
    let drawn = |id: u64| Seen::Canvas(s.canvas(id).map(|c| (c.id, c.space, c.folder)));
    Some(match u {
        Undo::Notes { was, pins: None, .. } => was.iter().map(|h| note(h.id)).collect(),
        Undo::Folders(was) => was.iter().map(|f| folder(f.id)).collect(),
        Undo::Canvases(was) => was.iter().map(|c| drawn(c.0)).collect(),
        Undo::Folder { gone, folders, notes, canvases, .. } => gone.iter().chain(folders).map(|f| folder(f.id))
            .chain(notes.iter().map(|h| note(h.id))).chain(canvases.iter().map(|c| drawn(c.0))).collect(),
        Undo::Board { folder: f, notes, .. } => std::iter::once(folder(*f)).chain(notes.iter().map(|h| note(h.id))).collect(),
        Undo::Task { note, block, .. } => vec![Seen::Task(*block, tasks::plan_of(s, *note, *block))],
        Undo::All(all) => all.iter().map(|u| look(s, u)).collect::<Option<Vec<_>>>()?.concat(),
        _ => return None,
    })
}

/// Takes the message away. What it offered to undo can be undone with the key from now on.
pub fn put_by(s: &mut App) {
    let Some(Toast { words, undo: Some(undo), seen: Some(seen), .. }) = s.toast.take() else { return };
    let all = &mut s.back.steps;
    all.push(Step { words, undo, seen });
    let mut left = THINGS;
    let keep = all.iter().rev().take(STEPS).take_while(|x| { let ok = x.seen.len() <= left; left = left.saturating_sub(x.seen.len()); ok }).count();
    all.drain(..all.len() - keep);
}

/// Undoes the last step that nothing happened to since, and says which one that was.
pub fn undo(s: &mut App, tx: &mut Tx) -> bool {
    while let Some(x) = s.back.steps.pop() {
        if look(s, &x.undo).as_ref() != Some(&x.seen) { continue }
        s.toast = Some(Toast { words: String::new(), undo: Some(x.undo), until: 0.0, seen: None });
        s.undo_toast(tx);
        s.say(format!("Undone: {}", x.words), None, tx);
        return true;
    }
    false
}
