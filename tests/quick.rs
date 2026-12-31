//! The quick note.

mod common;

use common::*;
use rune::{Key, Mods};
use sandstone::app::App;
use sandstone::sample;
use sandstone::spaces::Within;
use sandstone::store::Sqlite;

const ALT: Mods = Mods { alt: true, ..Mods::NONE };

fn open() -> Page {
    let mut p = page(vec![text("The words.")], 1);
    ask(&mut p);
    p
}

fn ask(p: &mut Page) {
    if cfg!(target_os = "macos") {
        p.press(Key::Text("q".into()), Mods { ctrl: true, ..ALT });
    } else {
        p.press(Key::Text("q".into()), ALT);
    }
    p.frames(3);
}

fn done(p: &mut Page) {
    p.press(Key::Enter, CTRL);
    p.frames(3);
}

#[test]
fn saved_without_leaving_the_note() {
    let mut p = open();
    p.typed("Ask Ines\n- [ ] About the ladder\nBefore Friday");
    done(&mut p);
    let s = &p.rt.state;
    assert!(!s.quick.here);
    let h = s.notes.iter().find(|h| h.title == "Ask Ines").unwrap();
    assert_eq!((h.folder, h.space, h.preview.contains("Before Friday")), (None, None, true));
    assert_eq!(s.toast.as_ref().unwrap().words, "Saved to Inbox");
    assert_eq!(s.open.as_ref().unwrap().title, "Title", "the open note stays");
    let id = h.id;
    p.typed("!");
    assert_eq!(p.body(), ["p|The words.!"]);
    p.rt.state.open_note(id);
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
    assert_eq!(p.body(), ["todo0|About the ladder", "p|Before Friday"]);
}

#[test]
fn closing_keeps_the_words() {
    let mut p = open();
    p.typed("Half a tho").key(Key::Escape);
    p.frames(2);
    assert!(!p.rt.state.quick.here && p.rt.state.notes.len() == 1);
    assert!(p.focus_agrees(), "the note has the keyboard again");
    ask(&mut p);
    p.typed("ught");
    done(&mut p);
    assert!(p.rt.state.notes.iter().any(|h| h.title == "Half a thought"));
}

#[test]
fn closing_the_app_makes_a_note() {
    let dir = std::env::temp_dir().join(format!("sandstone-quick-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let at = dir.join("notes.db");
    let mut p = Page::new(App::new(Box::new(Sqlite::open(&at).unwrap())));
    ask(&mut p);
    p.typed("Buy basil");
    p.rt.state.close();
    drop(p);
    let s = App::new(Box::new(Sqlite::open(&at).unwrap()));
    assert_eq!(s.notes.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(), ["Buy basil"]);
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn goes_to_the_space_that_is_shown() {
    let mut p = Page::new(sample::app());
    let id = sample::spaces(&mut p.rt.state);
    p.rt.state.enter(Within::Only(Some(id)));
    p.rt.invalidate();
    ask(&mut p);
    p.typed("Office keys");
    done(&mut p);
    assert_eq!(p.rt.state.notes[0].space, Some(id));
    assert_eq!(p.rt.state.toast.as_ref().unwrap().words, "Saved to Inbox in Studio");
}

#[test]
fn nothing_makes_no_note() {
    let mut p = open();
    p.typed("  \n ");
    done(&mut p);
    assert_eq!(p.rt.state.notes.len(), 1);
    assert!(p.rt.state.toast.is_none() && !p.rt.state.quick.here);
}
