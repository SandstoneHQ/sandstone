//! Undo with the key, outside of words, and after the message that offered it is gone.
mod common;

use common::*;
use sandstone::sample;

fn open() -> Page {
    let mut p = Page::new(sample::app());
    p.frames(3);
    p
}

fn toast(p: &Page) -> &str { p.rt.state.toast.as_ref().map_or("", |t| t.words.as_str()) }

/// Nobody is writing, and every message is gone.
fn later(p: &mut Page) {
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.wait(6.0);
    assert!(p.rt.state.toast.is_none());
}

fn trash(p: &mut Page, title: &str) -> u64 {
    let id = p.rt.state.notes.iter().find(|h| h.title == title).unwrap().id;
    p.rt.update(move |s, tx| s.trash(id, tx));
    p.frames(2);
    assert_eq!(toast(p), "Moved to Trash");
    id
}

fn gone(p: &Page, id: u64) -> bool { p.rt.state.note(id).unwrap().trashed.is_some() }

#[test]
fn the_key_undoes_after_the_message_is_gone() {
    let mut p = open();
    let a = trash(&mut p, "Design brief");
    later(&mut p);
    let b = trash(&mut p, "Weekly review");
    // The second message took the place of the first. Both can be undone.
    let c = trash(&mut p, "Talk at the school");
    later(&mut p);
    p.ctrl('z').frames(2);
    assert_eq!((gone(&p, a), gone(&p, b), gone(&p, c)), (true, true, false), "the newest first");
    assert_eq!(toast(&p), "Undone: Moved to Trash");
    // Pressed again at once, and not only after that message.
    p.ctrl('z').frames(2);
    p.ctrl('z').frames(2);
    assert_eq!((gone(&p, a), gone(&p, b)), (false, false));
    p.ctrl('z').frames(2);
    assert_eq!(toast(&p), "Nothing to undo");
}

#[test]
fn what_changed_since_is_left_alone() {
    let mut p = open();
    let a = trash(&mut p, "Design brief");
    let b = trash(&mut p, "Weekly review");
    later(&mut p);
    // It came back and got a tag, here or on another device. Undoing the old step would take that away.
    p.rt.state.place(b, |h| { h.trashed = None; h.tags = vec!["keep".into()] });
    p.frames(2);
    p.ctrl('z').frames(2);
    assert_eq!(p.rt.state.note(b).unwrap().tags, ["keep"]);
    assert!(!gone(&p, b) && !gone(&p, a), "the one before it is undone");
    // New words in a note are no reason to keep it in the Trash.
    let c = trash(&mut p, "Design brief");
    later(&mut p);
    for h in p.rt.state.notes.iter_mut().filter(|h| h.id == c) { (h.title, h.edited) = ("Brief".into(), h.edited + 5) }
    p.ctrl('z').frames(2);
    assert!(!gone(&p, c));
    assert_eq!(p.rt.state.note(c).unwrap().title, "Brief");
}

#[test]
fn words_and_steps_go_back_in_their_order() {
    let mut p = open();
    let a = trash(&mut p, "Talk at the school");
    later(&mut p);
    let was = p.body();
    let i = p.rt.state.doc.blocks().iter().position(|b| b.edit.text.len() > 20).unwrap();
    let (x, y) = p.point(i, 0);
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    p.frames(2);
    p.typed("New ");
    assert_ne!(p.body(), was);
    p.key(rune::Key::Escape).frames(2);
    later(&mut p);
    p.ctrl('z').frames(2);
    assert_eq!(p.body(), was, "what was written last");
    assert!(gone(&p, a));
    later(&mut p);
    p.key(rune::Key::Escape).frames(2);
    p.ctrl('z').frames(2);
    assert!(!gone(&p, a));
}
