//! Older versions of a note: which are kept, looking through them, and going back to one.

mod common;

use std::time::Duration;

use common::*;
use rune::{Key, Mods};
use sandstone::app::App;
use sandstone::doc::{Changes, Data, Kind};
use sandstone::files::{Att, End};
use sandstone::store::{Head, Save, Sqlite, Store};
use sandstone::when;

fn line(id: u64, s: &str) -> Data {
    Data { id, kind: if id == 1 { Kind::Title } else { Kind::Text }, text: s.into(), marks: Vec::new() }
}

/// Saves `lines` as they were `ago` seconds ago, and forgets `gone`.
fn write(s: &mut dyn Store, ago: i64, lines: &[Data], gone: &[u64]) {
    let at = when::now() - ago;
    let head = Head { id: 1, title: lines.iter().find(|d| d.id == 1).map_or("Roof", |d| &d.text).into(), created: when::now() - 40_000_000, edited: at, ..Head::default() };
    let written = lines.iter().map(|d| (d.clone(), d.id as f64)).collect();
    s.save(&Save { head, changes: Changes { written, removed: gone.to_vec() } }).unwrap();
}

fn said(s: &mut dyn Store, n: usize) -> Vec<String> {
    let at = s.versions(1).unwrap()[n];
    s.version(1, at).unwrap().into_iter().map(|d| d.text).collect()
}

/// Three versions and the note as it is.
fn store() -> Sqlite {
    let mut s = Sqlite::in_memory().unwrap();
    write(&mut s, 9000, &[line(1, "Roof"), line(2, "It leaks.")], &[]);
    write(&mut s, 7000, &[line(3, "Call Vesna.")], &[]);
    write(&mut s, 5000, &[line(2, "It leaks by the stair.")], &[]);
    write(&mut s, 3000, &[line(1, "The roof"), line(4, "Fixed.")], &[3]);
    s
}

fn open() -> Page {
    let mut p = Page::new(App::new(Box::new(store())));
    settle(&mut p);
    let id = p.rt.state.doc.blocks()[1].id;
    p.rt.state.doc.caret(id, 8);
    p.rt.invalidate();
    p.frames(2);
    p
}

fn settle(p: &mut Page) {
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    p.frames(3);
}

fn look(p: &mut Page) {
    p.click("past-open");
    settle(p);
}

#[test]
fn one_key_opens_and_closes_them() {
    let mut p = open();
    p.key(Key::Escape);
    p.typed("v");
    settle(&mut p);
    assert!(p.rt.state.past.is_some());
    p.typed("jp");
    settle(&mut p);
    assert!(p.rt.state.past.is_some() && !p.rt.state.open.as_ref().unwrap().pinned, "nothing changes the note meanwhile");
    p.typed("v");
    settle(&mut p);
    assert!(p.rt.state.past.is_none());
    p.typed("p");
    assert!(p.rt.state.open.as_ref().unwrap().pinned, "and nobody is writing: {:?}", words(&p));
}

fn words(p: &Page) -> Vec<String> {
    p.rt.state.doc.blocks().iter().map(|b| b.edit.text.clone()).collect()
}

fn on_screen(p: &Page, key: &str) -> bool {
    p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

/// Something on the screen begins with these words.
fn says(p: &Page, words: &str) -> bool {
    p.rt.elements().iter().any(|e| !e.exiting && e.text.as_ref().is_some_and(|t| t.to_string().starts_with(words)))
}

const NOW: [&str; 3] = ["The roof", "It leaks by the stair.", "Fixed."];

#[test]
fn one_is_kept_every_ten_minutes() {
    let mut s = store();
    assert_eq!(s.versions(1).unwrap().len(), 3);
    assert_eq!(said(&mut s, 0), ["Roof", "It leaks."]);
    assert_eq!(said(&mut s, 1), ["Roof", "It leaks.", "Call Vesna."]);
    assert_eq!(said(&mut s, 2), ["Roof", "It leaks by the stair.", "Call Vesna."]);
    // Writing on for a while adds one for what was there before, and then none.
    for ago in (2500..2900).rev().step_by(20) {
        write(&mut s, ago, &[line(4, &format!("Fixed {ago}"))], &[]);
    }
    assert_eq!(s.versions(1).unwrap().len(), 4);
    assert_eq!(said(&mut s, 3), ["The roof", "It leaks by the stair.", "Fixed."]);
}

#[test]
fn much_that_goes_at_once_is_kept_first() {
    let mut s = Sqlite::in_memory().unwrap();
    write(&mut s, 700, &[line(1, "Roof"), line(2, "a"), line(3, "b"), line(4, "c")], &[]);
    write(&mut s, 60, &[line(2, "aa")], &[]);
    let before = s.versions(1).unwrap().len();
    write(&mut s, 30, &[], &[2, 3, 4]);
    assert_eq!(s.versions(1).unwrap().len(), before + 1);
    assert_eq!(said(&mut s, before), ["Roof", "aa", "b", "c"]);
}

#[test]
fn old_ones_thin_out() {
    let mut s = Sqlite::in_memory().unwrap();
    // One write every 20 minutes for 40 days.
    let step = 1200;
    let n = 40 * 86_400 / step;
    for i in 0..n {
        write(&mut s, (n - i) * step, &[line(1, "Roof"), line(2, &format!("take {i}"))], &[]);
    }
    let all = s.versions(1).unwrap();
    let now = when::now();
    let day = all.iter().filter(|t| now - **t < 86_000).count();
    let month = all.iter().filter(|t| (90_000..2_590_000).contains(&(now - **t))).count();
    let older = all.iter().filter(|t| now - **t > 2_600_000).count();
    assert!((68..=73).contains(&day), "all of the last day: {day}");
    assert!((680..=710).contains(&month), "one an hour: {month}");
    assert!((9..=12).contains(&older), "one a day: {older}");
    for t in all {
        assert_eq!(s.version(1, t).unwrap().len(), 2, "none lost a line");
    }
}

#[test]
fn files_of_older_versions_stay() {
    let mut s = Sqlite::in_memory().unwrap();
    let file = Data { kind: Kind::File(Att { file: 7, size: 3, end: End::new("pdf").unwrap() }), ..line(2, "Lease") };
    s.put_file(7, b"abc").unwrap();
    s.put_file(8, b"nobody").unwrap();
    let others = [Kind::Heading, Kind::Number(0), Kind::Quote].into_iter().zip(5..).map(|(kind, id)| Data { kind, ..line(id, "x") });
    let first: Vec<Data> = [line(1, "Roof"), file].into_iter().chain(others).collect();
    write(&mut s, 9000, &first, &[]);
    write(&mut s, 5000, &[line(3, "gone")], &[2]);
    s.sweep().unwrap();
    assert_eq!(s.file(7).unwrap(), b"abc");
    assert!(s.file(8).is_err());
    s.delete(1).unwrap();
    assert!(s.versions(1).unwrap().is_empty());
    s.sweep().unwrap();
    assert!(s.file(7).is_err(), "it goes with the note");
}

#[test]
fn the_slider_goes_through_them() {
    let mut p = open();
    look(&mut p);
    assert_eq!(words(&p), NOW);
    assert!(!on_screen(&p, "past-restore"), "this is the current one");
    assert!(says(&p, "The note as it is now") && says(&p, "Move the slider left to see older versions"));
    p.key(Key::Left);
    settle(&mut p);
    assert_eq!(words(&p), ["Roof", "It leaks by the stair.", "Call Vesna."]);
    let new = &p.rt.state.past.as_ref().unwrap().new;
    assert_eq!(new.len(), 1);
    assert_eq!(&p.rt.state.doc.blocks()[1].edit.text[new[&2].clone()], "leaks by the stair.");
    assert!(on_screen(&p, "past-restore"));
    assert!(says(&p, "Version from ") && says(&p, "What was added then is green"));
    p.key(Key::Home);
    settle(&mut p);
    assert_eq!(words(&p), ["Roof", "It leaks."]);
    assert!(says(&p, "This is the oldest one"));
    p.key(Key::Left).key(Key::Right).key(Key::Right).key(Key::Left);
    settle(&mut p);
    assert_eq!(words(&p), ["Roof", "It leaks.", "Call Vesna."], "the last one asked for");
    // By mouse, to the right end.
    let (x, y) = p.rt.find("past-slider").unwrap();
    p.rt.pointer_down(x, y);
    p.rt.pointer_move(x + 400.0, y);
    p.rt.pointer_up(x + 400.0, y);
    settle(&mut p);
    assert_eq!(words(&p), NOW);
    // And back to where the caret was.
    p.key(Key::Escape).frames(3);
    assert!(p.rt.state.past.is_none());
    assert_eq!(p.caret(), (1, 8));
    p.typed("!");
    assert_eq!(words(&p)[1], "It leaks! by the stair.");
}

#[test]
fn restoring_can_be_undone() {
    let mut p = open();
    look(&mut p);
    p.key(Key::Home);
    settle(&mut p);
    p.click("past-restore");
    p.wait(1.2);
    settle(&mut p);
    assert!(p.rt.state.past.is_none());
    assert_eq!(words(&p), ["Roof", "It leaks."]);
    assert_eq!(p.rt.state.notes[0].title, "Roof", "the list says so too");
    p.click("undo");
    p.wait(1.2);
    settle(&mut p);
    assert_eq!(words(&p), NOW);
    // Both what was there before and what was restored are versions now.
    look(&mut p);
    assert_eq!(p.rt.state.past.as_ref().unwrap().times.len(), 5);
    p.key(Key::Left);
    settle(&mut p);
    assert_eq!(words(&p), ["Roof", "It leaks."]);
    p.key(Key::Left);
    settle(&mut p);
    assert_eq!(words(&p), NOW);
}

#[test]
fn an_older_version_cant_be_changed() {
    let mut p = open();
    look(&mut p);
    p.key(Key::Left);
    settle(&mut p);
    let was = words(&p);
    let at = p.point(1, 3);
    p.rt.pointer_down(at.0, at.1);
    p.rt.pointer_up(at.0, at.1);
    p.frames(2);
    p.typed("x/\n").commit("y");
    p.paste_html("<b>pasted</b>", "pasted");
    for c in ['b', 'i', 'u', 'k', 'x', 'v', 'z', 'y', '1', '2', 'd'] {
        p.ctrl(c).key(Key::Backspace);
        p.press(Key::Command(c), CTRL_SHIFT);
    }
    for k in [Key::Backspace, Key::Delete, Key::Tab, Key::Enter, Key::Up] {
        p.key(k.clone()).press(k.clone(), SHIFT);
        p.press(k, Mods { alt: true, shift: true, ..Mods::NONE });
    }
    p.wait(1.5);
    if p.rt.state.past.is_some() {
        assert_eq!(words(&p), was);
        p.click("past-done");
    }
    settle(&mut p);
    assert_eq!(words(&p), NOW);
}

#[test]
fn words_typed_just_before_are_there_after() {
    let mut p = open();
    p.typed(" Badly");
    look(&mut p);
    p.key(Key::Home);
    settle(&mut p);
    p.click("past-done");
    assert_eq!(words(&p)[1], "It leaks Badly by the stair.");
    p.ctrl('z');
    assert_eq!(words(&p), NOW, "undo still goes back");
}

#[test]
fn a_new_note_has_none() {
    let mut p = open();
    p.ctrl('n').frames(3);
    p.typed("Fresh");
    look(&mut p);
    assert!(p.rt.state.past.is_none());
    assert!(p.rt.state.toast.as_ref().unwrap().words.starts_with("No older versions yet"));
    p.typed("er");
    assert_eq!(words(&p)[0], "Fresher");
}

#[test]
fn another_note_ends_it() {
    let mut p = open();
    look(&mut p);
    p.key(Key::Home);
    settle(&mut p);
    p.ctrl('n').frames(3);
    settle(&mut p);
    assert!(p.rt.state.past.is_none());
    p.typed("Other").wait(1.2);
    p.rt.state.open_note(1);
    settle(&mut p);
    assert_eq!(words(&p), NOW, "looking changed nothing");
}
