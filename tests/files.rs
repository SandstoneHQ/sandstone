//! Files of any kind in a note.

mod common;

use std::path::PathBuf;
use std::time::Duration;

use common::*;
use rune::Key;
use sandstone::app::App;
use sandstone::doc::Kind;
use sandstone::files::Att;
use sandstone::store::{Sqlite, Store};

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("sandstone-files-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    fn file(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let p = self.0.join(name);
        std::fs::write(&p, bytes).unwrap();
        p
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn att(p: &Page, i: usize) -> Att {
    match p.rt.state.doc.blocks()[i].kind {
        Kind::File(a) => a,
        k => panic!("block {i} is {k:?}"),
    }
}

fn said(p: &Page) -> String {
    p.rt.state.toast.as_ref().map(|t| t.words.clone()).unwrap_or_default()
}

/// "one", then `name`, with the file picked and copies going to a folder of the test.
fn with_file(dir: &Dir, name: &str) -> Page {
    with_file_of(dir, name, b"some bytes")
}

fn with_file_of(dir: &Dir, name: &str, bytes: &[u8]) -> Page {
    let mut p = page(vec![text("one")], 1);
    p.rt.state.opened = dir.0.join("opened");
    let f = dir.file(name, bytes);
    drop_on(&mut p, f);
    p.frames(3);
    p.click(&format!("file-more{:x}", p.rt.state.doc.blocks()[2].id));
    p.frames(2);
    p
}

fn drop_on(p: &mut Page, f: PathBuf) {
    let at = p.point(1, 1);
    p.rt.drag_files_to(Some(at));
    p.frames(2);
    p.rt.drop_files(vec![f], Some(at));
}

/// Runs frames until the thread that hands files over has answered.
fn handed(p: &mut Page) {
    for _ in 0..500 {
        p.frames(1);
        if p.rt.state.handing.is_none() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the file never came");
}

/// Runs frames until what is in the file is on the screen.
fn seen(p: &mut Page) {
    for _ in 0..500 {
        p.frames(1);
        if sandstone::see::ready(&p.rt.state) {
            return p.frames(2);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the file was never read");
}

#[test]
fn any_file_goes_in_and_comes_back_the_same() {
    let dir = Dir::new("in");
    let (a, b) = (dir.file("Lease 2026.PDF", &[7; 1500]), dir.file("Makefile", b""));
    let mut p = page(vec![text("one"), text("two")], 1);
    p.typed(" ").typed("/file").key(Key::Enter);
    p.frames(2);
    p.rt.resolve_file_dialog_files(Some(vec![a, b])).unwrap();
    p.frames(3);
    assert_eq!(p.body(), ["p|one ", "file|Lease 2026", "file|Makefile", "p|two"]);
    assert_eq!((att(&p, 2).size, att(&p, 2).end.as_str(), att(&p, 3).size), (1500, "PDF", 0));
    p.typed("x");
    assert_eq!(p.body()[3], "p|xtwo", "the caret goes on below");
    p.wait(1.2);
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    let got = p.rt.state.saver.fetch(att(&p, 2).file)(usize::MAX).unwrap();
    assert_eq!(&got[..], &[7; 1500]);
}

#[test]
fn opening_hands_over_a_copy_that_cant_be_written() {
    let dir = Dir::new("open");
    let mut p = with_file_of(&dir, "Plan.bin2", &[0, 1, 2, 3, 0, 5, 6, 7, 8, 9]);
    p.click("file-open");
    seen(&mut p);
    for button in ["see-elsewhere", "see-open"] {
        p.click(button);
        handed(&mut p);
        let asked = p.rt.take_path_requests();
        assert_eq!(asked.len(), 1, "also the second time");
        assert_eq!(asked[0].path.file_name().unwrap(), "Plan.bin2");
        assert_eq!(std::fs::read(&asked[0].path).unwrap(), [0, 1, 2, 3, 0, 5, 6, 7, 8, 9]);
        assert!(std::fs::metadata(&asked[0].path).unwrap().permissions().readonly());
    }
}

#[test]
fn programs_are_never_opened() {
    let dir = Dir::new("run");
    for name in ["setup.EXE", "x.desktop", "go.sh", "Tool.app"] {
        let mut p = with_file(&dir, name);
        p.click("file-open");
        seen(&mut p);
        assert!(p.rt.find("see-elsewhere").is_none() && p.rt.find("see-open").is_none(), "{name}");
        p.ctrl('o').frames(3);
        assert!(p.rt.state.handing.is_none() && p.rt.take_path_requests().is_empty(), "{name}");
        assert_eq!(said(&p), "Files that can run are not opened from a note. Save a copy instead");
    }
    assert!(!dir.0.join("opened").exists());
}

#[test]
fn a_copy_is_saved_where_it_was_asked_for() {
    let dir = Dir::new("save");
    let mut p = with_file(&dir, "Plan.pdf");
    p.click("file-save");
    p.frames(2);
    let to = dir.0.join("Copy.pdf");
    p.rt.resolve_file_dialog(Some(to.clone())).unwrap();
    handed(&mut p);
    assert_eq!(std::fs::read(&to).unwrap(), b"some bytes");
    assert_eq!(said(&p), "Saved as \u{201c}Copy.pdf\u{201d}");
}

#[test]
fn a_new_name_keeps_what_it_is() {
    let dir = Dir::new("name");
    let mut p = with_file(&dir, "scan0001.pdf");
    p.click("file-name");
    p.frames(3);
    p.typed("Per");
    assert_eq!(p.body(), ["p|one", "file|Per", "p|"], "the old name was selected");
    p.ctrl('a');
    p.typed("Permit").key(Key::Enter);
    p.frames(2);
    assert_eq!(p.body(), ["p|one", "file|Permit", "p|"], "Return is done with the name and doesn't split it");
    assert_eq!(p.rt.state.picked, Some(p.rt.state.doc.blocks()[2].id));
    assert_eq!(att(&p, 2).end.as_str(), "pdf");
}

#[test]
fn removing_undoing_and_moving() {
    let dir = Dir::new("remove");
    let mut p = with_file(&dir, "Plan.pdf");
    p.click("file-remove");
    p.frames(2);
    assert_eq!((p.body(), said(&p)), (vec!["p|one".to_owned(), "p|".to_owned()], "File removed".into()));
    p.click("undo");
    p.frames(2);
    assert_eq!(p.body(), ["p|one", "file|Plan", "p|"]);
    p.click(&format!("file-more{:x}", p.rt.state.doc.blocks()[2].id));
    p.ctrl('x').frames(2);
    assert_eq!(p.body(), ["p|one", "p|"]);
    p.typed("then").ctrl('v').frames(2);
    assert_eq!(p.body(), ["p|one", "p|then", "file|Plan", "p|"]);
}

#[test]
fn the_keyboard_picks_it_on_the_way() {
    let dir = Dir::new("keys");
    let mut p = with_file(&dir, "Plan.pdf");
    let id = p.rt.state.doc.blocks()[2].id;
    p.key(Key::Down).frames(2);
    assert_eq!((p.rt.state.picked, p.caret()), (None, (3, 0)));
    p.key(Key::Backspace).frames(2);
    assert_eq!((p.rt.state.picked, p.body().len()), (Some(id), 3), "picked first, not gone");
    p.key(Key::Up).frames(2);
    assert_eq!((p.rt.state.picked, p.caret()), (None, (1, 3)));
    p.key(Key::Down).frames(2);
    assert_eq!(p.rt.state.picked, Some(id), "and not into its name");
    p.key(Key::Backspace).frames(2);
    assert_eq!(p.body(), ["p|one", "p|"]);
}

#[test]
fn a_folder_is_refused_with_its_name() {
    let dir = Dir::new("folder");
    let sub = dir.0.join("Drawings");
    std::fs::create_dir_all(&sub).unwrap();
    let mut p = page(vec![text("one")], 1);
    drop_on(&mut p, sub);
    p.frames(2);
    assert_eq!((p.body(), said(&p)), (vec!["p|one".to_owned()], "\u{201c}Drawings\u{201d} is a folder".into()));
}

#[test]
fn nothing_is_left_behind() {
    let dir = Dir::new("left");
    let db = dir.0.join("notes.db");
    let old = dir.0.join("opened/1");
    std::fs::create_dir_all(&old).unwrap();
    std::fs::write(old.join("Plan.pdf"), b"old").unwrap();
    drop(App::at(&db));
    assert!(!dir.0.join("opened").exists(), "copies from the last time");
    let mut s = Sqlite::open(&db).unwrap();
    s.put_file(5, b"x").unwrap();
    s.sweep().unwrap();
    assert!(s.file(5).is_err(), "no note shows it");
}

#[test]
fn a_file_in_a_note_is_never_cleaned_away() {
    let dir = Dir::new("kept");
    let db = dir.0.join("notes.db");
    let mut p = Page::new(App::at(&db));
    p.rt.state.opened = dir.0.join("opened");
    p.ctrl('n').frames(3);
    p.typed("Permit").key(Key::Enter);
    p.typed("From the city.");
    drop_on(&mut p, dir.file("Plan.pdf", b"some bytes"));
    p.wait(1.2);
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    let file = p.rt.state.doc.blocks().iter().find_map(|b| if let Kind::File(a) = b.kind { Some(a.file) } else { None }).expect("it is in the note");
    p.rt.state.close();
    drop(p);
    let mut s = Sqlite::open(&db).unwrap();
    s.sweep().unwrap();
    assert_eq!(s.file(file).unwrap(), b"some bytes");
}
