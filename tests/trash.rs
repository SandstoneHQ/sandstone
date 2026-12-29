//! Deleting for good.

mod common;

use std::time::Duration;

use common::*;
use sandstone::app::App;
use sandstone::doc::{Data, Kind};
use sandstone::library::Scope;
use sandstone::store::{Head, Sqlite, Store};
use sandstone::{sample, when};

struct Dir(std::path::PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("sandstone-trash-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        Dir(d)
    }

    fn db(&self) -> std::path::PathBuf {
        self.0.join("notes.db")
    }

    fn notes(&self) -> Vec<Head> {
        Sqlite::open(&self.db()).unwrap().list().unwrap()
    }

    fn has(&self) -> Vec<String> {
        let mut all: Vec<String> = self.notes().into_iter().map(|h| h.title).collect();
        all.sort();
        all
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Four notes, with B, C and D in the Trash.
fn open(dir: &Dir) -> Page {
    let mut s = Sqlite::open(&dir.db()).unwrap();
    sample::fill(&mut s, ["A", "B", "C", "D"].iter().map(|t| vec![Data::new(Kind::Title, *t), text(&format!("Words of {t}."))]).collect());
    drop(s);
    let mut p = Page::new(App::at(&dir.db()));
    settle(&mut p);
    for id in 2..=4 {
        p.rt.state.trash_now(id);
    }
    p.rt.invalidate();
    p.frames(2);
    p.click("side-trash");
    p
}

fn settle(p: &mut Page) {
    assert!(p.rt.state.saver.settle(Duration::from_secs(5)));
    p.frames(3);
}

fn on_screen(p: &Page, key: &str) -> bool {
    p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn toast(p: &Page) -> &str {
    p.rt.state.toast.as_ref().map_or("", |t| t.words.as_str())
}

#[test]
fn all_of_it_goes_once_the_message_has_gone() {
    let dir = Dir::new("all");
    let mut p = open(&dir);
    p.click("n2");
    settle(&mut p);
    p.click("delete-all");
    assert_eq!(toast(&p), "3 notes deleted for good");
    assert!(p.rt.state.rows.is_empty() && p.rt.state.open.is_none());
    settle(&mut p);
    assert_eq!(dir.has(), ["A", "B", "C", "D"], "still on the disk while there is an Undo");
    p.wait(9.0);
    assert_eq!(toast(&p), "3 notes deleted for good");
    p.wait(1.5);
    settle(&mut p);
    assert_eq!(toast(&p), "");
    assert_eq!(dir.has(), ["A"]);
    assert!(!on_screen(&p, "delete-all"));
}

#[test]
fn undo_brings_them_back() {
    let dir = Dir::new("undo");
    let mut p = open(&dir);
    p.click("n3");
    settle(&mut p);
    p.click("delete-all");
    p.wait(3.0);
    p.click("undo");
    settle(&mut p);
    assert_eq!(p.rt.state.rows.iter().filter(|r| matches!(r, sandstone::library::Row::Note(_))).count(), 3);
    assert_eq!(p.rt.state.open.as_ref().unwrap().title, "C");
    p.wait(12.0);
    settle(&mut p);
    assert_eq!(dir.has(), ["A", "B", "C", "D"]);
}

#[test]
fn one_goes_and_the_next_opens() {
    let dir = Dir::new("one");
    let mut p = open(&dir);
    p.click("n2");
    settle(&mut p);
    p.click("more");
    p.wait(0.3);
    p.click("m-forget");
    settle(&mut p);
    assert_eq!(toast(&p), "B deleted for good");
    assert_ne!(p.rt.state.open.as_ref().unwrap().title, "B");
    // Deleting another ends the Undo of the first.
    let id = p.rt.state.open.as_ref().unwrap().id;
    p.rt.state.delete_for_good(Some(id), &mut rune::Tx::default());
    settle(&mut p);
    assert_eq!(dir.notes().len(), 3);
    // Closing the app doesn't leave the second one behind.
    p.rt.state.close();
    assert_eq!(dir.notes().len(), 2);
}

#[test]
fn a_note_outside_the_trash_is_never_deleted() {
    let dir = Dir::new("safe");
    let mut p = open(&dir);
    p.rt.state.delete_for_good(Some(1), &mut rune::Tx::default());
    assert_eq!(p.rt.state.notes.len(), 4);
    p.rt.state.go(Scope::All);
    p.rt.invalidate();
    p.frames(2);
    assert!(!on_screen(&p, "delete-all"));
    p.click("more");
    p.wait(0.3);
    assert!(!on_screen(&p, "m-forget") && on_screen(&p, "m-trash"));
}

#[test]
fn after_thirty_days_they_go_by_themselves() {
    let dir = Dir::new("days");
    let mut p = open(&dir);
    let now = when::now();
    p.rt.state.place(2, |h| h.trashed = Some(now - 31 * 86_400));
    p.rt.state.place(3, |h| h.trashed = Some(now - 29 * 86_400));
    p.rt.state.close();
    drop(p);
    let mut p = Page::new(App::at(&dir.db()));
    settle(&mut p);
    assert_eq!(dir.has(), ["A", "C", "D"]);
    assert_eq!(p.rt.state.notes.len(), 3);
}
