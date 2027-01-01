//! Finding words in the open note.

mod common;

use common::*;
use rune::Key;
use sandstone::app::App;
use sandstone::doc::{Data, Kind, Pos, Sel};
use sandstone::store::{Sqlite, Store};
use sandstone::sample;

fn open() -> Page {
    page(vec![text("The crane, a Crane"), text("nothing"), Data::new(Kind::Code, "crane()"), text("cranes")], 2)
}

fn said(p: &Page) -> (usize, usize) {
    let k = p.rt.state.seek.as_ref().expect("the bar is open");
    (k.at + 1, k.hits.len())
}

fn on_screen(p: &Page, key: &str) -> bool {
    p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

#[test]
fn ctrl_f_finds_from_the_caret_on_and_goes_round() {
    let mut p = open();
    p.ctrl('f').frames(2);
    p.typed("crane");
    assert_eq!(said(&p), (3, 4), "the first one after the caret");
    assert_eq!(p.body()[1], "p|nothing", "letters go into the bar");
    p.key(Key::Enter);
    assert_eq!(said(&p), (4, 4));
    p.key(Key::Enter);
    assert_eq!(said(&p), (1, 4), "round to the top");
    p.press(Key::Enter, SHIFT);
    assert_eq!(said(&p), (4, 4));
    p.click("seek-back");
    assert_eq!(said(&p), (3, 4));
    p.typed("x");
    assert_eq!(said(&p).1, 0);
    assert!(!on_screen(&p, "seek-next"), "nowhere to go");
}

#[test]
fn escape_leaves_the_caret_where_it_was_found() {
    let mut p = open();
    p.ctrl('f').frames(2);
    p.typed("cranes").key(Key::Escape).frames(2);
    assert!(p.rt.state.seek.is_none());
    assert_eq!(p.caret(), (4, 6));
    p.typed("!");
    assert_eq!(p.body()[3], "p|cranes!");
    // Also when the keyboard is in the page.
    p.ctrl('f').frames(2);
    p.typed("nothing");
    let at = p.point(1, 2);
    p.rt.pointer_down(at.0, at.1);
    p.rt.pointer_up(at.0, at.1);
    p.frames(2);
    assert!(on_screen(&p, "seek-bar"), "it stays while you write");
    p.key(Key::Escape).frames(1);
    assert!(!on_screen(&p, "seek-bar"));
}

#[test]
fn selected_words_are_looked_for() {
    let mut p = open();
    let id = p.rt.state.doc.blocks()[1].id;
    p.rt.state.doc.select(Sel { anchor: Pos { id, at: 13 }, head: Pos { id, at: 18 } }, false);
    p.rt.invalidate();
    p.frames(2);
    p.ctrl('f').frames(2);
    assert_eq!(p.rt.state.seek.as_ref().unwrap().edit.text, "Crane");
    assert_eq!(said(&p), (2, 4), "beginning with the selected one");
}

#[test]
fn what_is_found_follows_the_note() {
    let mut p = open();
    p.ctrl('f').frames(2);
    p.typed("crane");
    let at = p.point(2, 0);
    p.rt.pointer_down(at.0, at.1);
    p.rt.pointer_up(at.0, at.1);
    p.frames(2);
    p.typed("crane ");
    assert_eq!(said(&p).1, 5);
    p.ctrl('g').frames(1);
    assert_eq!(said(&p), (4, 5), "Ctrl G goes on while writing");
    // The bar is gone in another note.
    let mut p = Page::new(sample::app());
    p.ctrl('f').frames(2);
    p.rt.state.open_note(3);
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
    assert!(p.rt.state.seek.is_none());
}

#[test]
fn a_place_far_down_is_brought_into_view() {
    let mut blocks = sample::long(4000);
    blocks.push(text("the very zzz last"));
    let mut store = Sqlite::in_memory().unwrap();
    sample::fill(&mut store, vec![blocks]);
    let mut p = Page::new(App::new(Box::new(store) as Box<dyn Store>));
    p.wait(0.3);
    p.ctrl('f').frames(2);
    p.typed("zzz");
    assert_eq!(said(&p), (1, 1));
    p.wait(1.5);
    let last = p.rt.state.doc.blocks().last().unwrap().id;
    let e = p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(sandstone::editor::field_key(last).as_str())).expect("it is drawn");
    let y = e.rect[1];
    assert!(y > 50.0 && y < 780.0, "at {y}");
}
