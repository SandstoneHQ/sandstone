//! Pictures in a note.

mod common;

use std::path::PathBuf;
use std::time::Duration;

use common::*;
use rune::{ClipboardContent, ClipboardImage, Key, Mods};
use sandstone::app::App;
use sandstone::doc::{Data, Kind};
use sandstone::pictures::{Pic, Width};
use sandstone::store::{Sqlite, Store, Write};
use sandstone::{pictures, sample};

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("sandstone-pictures-{name}-{}", std::process::id()));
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

fn png(w: u32, h: u32) -> ClipboardImage {
    let px: Vec<u8> = (0..w * h).flat_map(|i| [(i % 251) as u8, 90, 160, 255]).collect();
    ClipboardImage::from_rgba(w, h, &px).unwrap()
}

fn settle(p: &mut Page) {
    p.wait(1.2);
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    p.frames(3);
}

fn on_screen(p: &Page, key: &str) -> bool {
    p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn pic(p: &Page, i: usize) -> Pic {
    match p.rt.state.doc.blocks()[i].kind {
        Kind::Picture(x) => x,
        k => panic!("block {i} is {k:?}"),
    }
}

/// "above", a picture, "below", with the caret at the end of block `at`.
fn with_picture(caption: &str, at: usize) -> Page {
    let mut p = page(vec![text("above"), Data::new(Kind::Picture(Pic { file: 5, w: 40, h: 20, width: Width::Page }), caption), text("below")], at);
    p.rt.state.saver.write(Write::File(5, png(40, 20).png().into()));
    p.frames(2);
    p
}

fn pick(p: &mut Page, i: usize) {
    let key = pictures::key(p.rt.state.doc.blocks()[i].id);
    p.click(&key);
    assert_eq!(p.rt.state.picked, Some(p.rt.state.doc.blocks()[i].id));
}

fn said(p: &Page) -> String {
    p.rt.state.toast.as_ref().map(|t| t.words.clone()).unwrap_or_default()
}

#[test]
fn a_pasted_picture_goes_where_the_caret_is_and_is_saved() {
    let dir = Dir::new("paste");
    let db = dir.0.join("notes.db");
    sample::fill(&mut Sqlite::open(&db).unwrap(), vec![vec![Data::new(Kind::Title, "T"), text("one"), text("two")]]);
    let mut p = Page::new(App::at(&db));
    let id = p.rt.state.doc.blocks()[1].id;
    p.rt.state.doc.caret(id, 3);
    p.rt.invalidate();
    p.frames(2);
    p.rt.paste_content(ClipboardContent::new("").with_image(png(30, 20)));
    p.frames(2);
    assert_eq!(p.body(), ["p|one", "pic-page|", "p|two"]);
    assert_eq!((pic(&p, 2).w, pic(&p, 2).h), (30, 20));
    assert_eq!(p.caret(), (3, 0), "writing goes on below it");
    settle(&mut p);
    let file = pic(&p, 2).file;
    assert_eq!(p.rt.state.notes[0].picture, Some(file), "the list shows it");
    drop(p);
    let mut s = Sqlite::open(&db).unwrap();
    assert_eq!(s.list().unwrap()[0].picture, Some(file));
    assert_eq!(s.file(file).unwrap(), png(30, 20).png());
    drop(s);
    let mut p = Page::new(App::at(&db));
    settle(&mut p);
    assert_eq!(p.body(), ["p|one", "pic-page|", "p|two"], "and it is there after opening again");
    p.rt.state.saver.settle(Duration::from_secs(60));
    assert!(Sqlite::open(&db).unwrap().file(file).is_ok(), "the cleaning at the start leaves it");
}

#[test]
fn words_copied_with_a_picture_of_them_are_pasted_as_words() {
    let mut p = page(vec![text("")], 1);
    p.rt.paste_content(ClipboardContent::new("a cell").with_image(png(30, 20)));
    p.frames(2);
    assert_eq!(p.body(), ["p|a cell"]);
}

#[test]
fn the_insert_menu_asks_for_files() {
    let dir = Dir::new("menu");
    let (a, b) = (dir.file("a.png", png(8, 6).png()), dir.file("b.jpg", &sample::photo("coffee")));
    let mut p = page(vec![text("one"), text("")], 2);
    p.typed("/pict").key(Key::Enter);
    p.frames(2);
    assert_eq!(p.body(), ["p|one", "p|"], "what was typed for the menu is gone");
    p.rt.resolve_file_dialog_files(Some(vec![a, b])).unwrap();
    p.frames(3);
    assert_eq!(p.body(), ["p|one", "pic-page|", "pic-page|", "p|"]);
    assert_eq!((pic(&p, 3).w, pic(&p, 3).h), (1400, 738));
    p.ctrl('z');
    assert_eq!(p.body(), ["p|one", "p|"], "one undo takes both out");
    p.typed("/pict").key(Key::Enter);
    p.frames(2);
    p.rt.resolve_file_dialog_files(None).unwrap();
    p.frames(3);
    assert_eq!(p.body(), ["p|one", "p|"], "closing the window for files adds nothing");
}

#[test]
fn files_dropped_on_a_line_go_below_it() {
    let dir = Dir::new("drop");
    let f = dir.file("a.png", png(8, 6).png());
    let mut p = page(vec![text("one"), text("two")], 2);
    let at = p.point(1, 1);
    p.rt.drag_files(vec![f.clone()], Some(at));
    p.frames(1);
    p.rt.drag_files_to(Some(at));
    p.frames(2);
    assert!(on_screen(&p, "drop-line"), "a line shows where they will go");
    p.rt.drop_files(vec![f], Some(at));
    p.frames(3);
    assert_eq!(p.body(), ["p|one", "pic-page|", "p|two"]);
    assert!(!on_screen(&p, "drop-line"));
}

#[test]
fn a_file_that_is_no_picture_goes_in_as_a_file() {
    let dir = Dir::new("wrong");
    let f = dir.file("plan.png", b"not a picture");
    let good = dir.file("good.png", png(8, 6).png());
    let mut p = page(vec![text("")], 1);
    p.typed("/pict").key(Key::Enter);
    p.frames(2);
    p.rt.resolve_file_dialog_files(Some(vec![f, good])).unwrap();
    p.frames(3);
    assert_eq!(p.body(), ["file|plan", "pic-page|", "p|"]);
}

#[test]
fn a_click_picks_it_and_the_bar_changes_its_width() {
    let mut p = with_picture("", 1);
    pick(&mut p, 2);
    assert!(on_screen(&p, "pic-bar"));
    p.typed("x");
    assert_eq!(p.body(), ["p|above", "pic-page|", "p|below"], "letters don't go into the line that had the caret");
    p.click("pic-wide");
    assert_eq!(p.body()[1], "pic-wide|");
    assert!(on_screen(&p, "pic-bar"), "it stays picked");
    p.click("pic-full");
    assert_eq!(p.body()[1], "pic-full|");
    p.ctrl('z');
    assert_eq!(p.body()[1], "pic-wide|");
    let below = p.point(3, 2);
    p.rt.pointer_down(below.0, below.1);
    p.rt.pointer_up(below.0, below.1);
    p.frames(3);
    assert!(p.rt.state.picked.is_none() && !on_screen(&p, "pic-bar"), "a click elsewhere lets it go");
}

#[test]
fn a_caption_is_written_and_left() {
    let mut p = with_picture("", 1);
    pick(&mut p, 2);
    p.click("pic-caption");
    p.typed("South corner");
    assert_eq!(p.body()[1], "pic-page|South corner");
    p.key(Key::Enter).typed("next");
    assert_eq!(p.body(), ["p|above", "pic-page|South corner", "p|next", "p|below"], "Return leaves the caption");
    // Markdown stays words in a caption.
    let id = p.rt.state.doc.blocks()[2].id;
    p.rt.state.doc.caret(id, 0);
    p.rt.invalidate();
    p.frames(2);
    p.typed("# ");
    assert_eq!(p.body()[1], "pic-page|# South corner");
}

#[test]
fn backspace_picks_a_picture_before_it_removes_it() {
    let mut p = with_picture("", 3);
    p.key(Key::Home).key(Key::Backspace);
    assert_eq!(p.body().len(), 3);
    assert!(p.rt.state.picked.is_some());
    p.key(Key::Backspace);
    assert_eq!(p.body(), ["p|above", "p|below"]);
    assert_eq!(p.caret(), (2, 0));
    assert_eq!(said(&p), "Picture removed");
    p.click("undo");
    assert_eq!(p.body(), ["p|above", "pic-page|", "p|below"]);
    // Delete does the same from above.
    let id = p.rt.state.doc.blocks()[1].id;
    p.rt.state.doc.caret(id, 5);
    p.rt.invalidate();
    p.frames(2);
    p.key(Key::Delete);
    assert!(p.rt.state.picked.is_some());
    p.key(Key::Delete);
    assert_eq!(p.body(), ["p|above", "p|below"]);
}

#[test]
fn undo_in_the_message_is_only_for_the_picture() {
    let mut p = with_picture("", 1);
    pick(&mut p, 2);
    p.click("pic-remove");
    assert_eq!(said(&p), "Picture removed");
    p.typed("x");
    assert_eq!(said(&p), "", "something else was changed since");
}

#[test]
fn arrows_go_through_a_picture() {
    let mut p = with_picture("cap", 1);
    let picture = p.rt.state.doc.blocks()[2].id;
    p.key(Key::Down);
    assert_eq!(p.rt.state.picked, Some(picture));
    p.key(Key::Down);
    assert_eq!((p.rt.state.picked, p.caret()), (None, (2, 3)), "its caption");
    p.key(Key::Down);
    assert_eq!(p.caret().0, 3);
    p.key(Key::Up);
    assert_eq!(p.caret().0, 2);
    p.key(Key::Up);
    assert_eq!(p.rt.state.picked, Some(picture));
    p.key(Key::Up);
    assert_eq!((p.rt.state.picked, p.caret()), (None, (1, 5)));
    p.key(Key::Down).key(Key::Enter);
    assert_eq!(p.body(), ["p|above", "pic-page|cap", "p|", "p|below"], "Return makes a line below");
    assert_eq!(p.caret(), (3, 0));
}

#[test]
fn a_picture_that_ends_the_note_can_be_written_below() {
    let mut p = page(vec![Data::new(Kind::Picture(Pic { file: 5, w: 40, h: 20, width: Width::Page }), "")], 0);
    p.rt.state.saver.write(Write::File(5, png(40, 20).png().into()));
    pick(&mut p, 1);
    p.key(Key::Down).typed("more");
    assert_eq!(p.body(), ["pic-page|", "p|more"]);
}

#[test]
fn copying_a_picture_offers_it_to_this_app_and_to_others() {
    let mut p = with_picture("cap", 1);
    pick(&mut p, 2);
    p.ctrl('c');
    for _ in 0..200 {
        if !said(&p).is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
        p.frames(1);
    }
    assert_eq!(said(&p), "Picture copied");
    let c = p.clip.content().expect("something on the clipboard");
    assert_eq!(c.image().expect("the picture itself").size(), (40, 20));
    let id = p.rt.state.doc.blocks()[3].id;
    p.rt.state.picked = None;
    p.rt.state.doc.caret(id, 5);
    p.rt.invalidate();
    p.frames(2);
    p.ctrl('v');
    p.frames(3);
    assert_eq!(p.body()[..4], ["p|above", "pic-page|cap", "p|below", "pic-page|cap"]);
    assert_eq!(pic(&p, 2).file, pic(&p, 4).file, "the file is kept once");
}

#[test]
fn a_selection_over_a_picture_copies_and_deletes_it() {
    let mut p = with_picture("", 1);
    p.key(Key::Home).press(Key::End, CTRL_SHIFT);
    p.ctrl('c');
    p.key(Key::Backspace);
    assert_eq!(p.body(), ["p|"]);
    p.ctrl('v');
    p.frames(2);
    assert_eq!(p.body(), ["p|above", "pic-page|", "p|below"]);
}

#[test]
fn files_no_note_shows_are_forgotten_at_the_next_start() {
    let mut s = Sqlite::in_memory().unwrap();
    s.put_file(5, b"shown").unwrap();
    s.put_file(6, b"not shown").unwrap();
    s.put_file(5, b"never written over").unwrap();
    sample::fill(&mut s, vec![vec![Data::new(Kind::Title, "T"), Data::new(Kind::Picture(Pic { file: 5, w: 1, h: 1, width: Width::Full }), "")]]);
    s.sweep().unwrap();
    assert_eq!(s.file(5).unwrap(), b"shown");
    assert!(s.file(6).is_err());
}

/// A picture that only a canvas shows is one that somebody needs, also when a newer version put it there as something else.
#[test]
fn files_on_a_canvas_are_kept() {
    use sandstone::apps::canvas::{Canvas, Thing, What};
    let dir = Dir::new("drawn");
    let db = dir.0.join("notes.db");
    let mut s = Sqlite::open(&db).unwrap();
    for id in 5..8 { s.put_file(id, b"x").unwrap() }
    s.put_canvas(&Canvas { id: 1, name: "C".into(), ..Canvas::default() }).unwrap();
    s.put_things(1, &[5, 6].map(|file| Thing { id: file, pos: 1.0, what: What::Picture { at: [0.0; 2], size: [40.0; 2], file, name: "A".into() } }), &[]).unwrap();
    rusqlite::Connection::open(&db).unwrap().execute("UPDATE things SET data = replace(data, '\"picture\"', '\"film\"') WHERE id = 6", []).unwrap();
    s.sweep().unwrap();
    assert!(s.file(5).is_ok() && s.file(6).is_ok() && s.file(7).is_err());
    assert_eq!(s.things(1).unwrap().len(), 1, "this version can't show a film");
    s.put_things(1, &[], &[5]).unwrap();
    s.sweep().unwrap();
    assert!(s.file(5).is_err() && s.file(6).is_ok());
}

#[test]
fn a_picture_a_newer_version_wrote_keeps_every_file() {
    let dir = Dir::new("newer");
    let db = dir.0.join("notes.db");
    let mut s = Sqlite::open(&db).unwrap();
    s.put_file(6, b"x").unwrap();
    sample::fill(&mut s, vec![vec![Data::new(Kind::Title, "T"), text("a")]]);
    rusqlite::Connection::open(&db).unwrap().execute_batch("UPDATE blocks SET kind = 'picture ?' WHERE kind <> 'title'").unwrap();
    s.sweep().unwrap();
    assert!(s.file(6).is_ok());
}

#[test]
fn the_list_says_what_is_in_a_note_with_only_a_picture() {
    let mut p = page(vec![text("")], 1);
    p.rt.paste_content(ClipboardContent::new("").with_image(png(30, 20)));
    settle(&mut p);
    assert!(p.rt.state.notes[0].picture.is_some());
    pick(&mut p, 1);
    p.key(Key::Backspace);
    assert!(p.rt.state.notes[0].picture.is_none(), "and forgets it when it is removed");
}

#[test]
fn random_editing_around_pictures_holds_together() {
    from_all(&[11, 101, 109], editing_around_pictures_holds_together);
}

fn editing_around_pictures_holds_together(seed: u64) {
    let mut seed = seed;
    let mut rnd = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let pic = |c: &str| Data::new(Kind::Picture(Pic { file: 5, w: 40, h: 20, width: Width::Page }), c);
    for round in 0..8 {
        let mut p = page(vec![pic("first"), text("one"), pic(""), pic("second"), Data::new(Kind::Bullet(0), "item"), Data::new(Kind::Rule, ""), pic("")], 2);
        p.rt.state.saver.write(Write::File(5, png(40, 20).png().into()));
        let start = p.rt.state.doc.data();
        for step in 0..250 {
            let mods = if rnd(3) == 0 { SHIFT } else { Mods::NONE };
            match rnd(14) {
                0..=3 => { p.typed(["a", " ", "\u{e9}", "日"][rnd(4) as usize]); }
                4 => { p.key(Key::Enter); }
                5 | 6 => { p.key(Key::Backspace); }
                7 => { p.key(Key::Delete); }
                8 => { p.press(if rnd(2) == 0 { Key::Up } else { Key::Down }, mods); }
                9 => { p.press(if rnd(2) == 0 { Key::Left } else { Key::Right }, mods); }
                10 => { p.ctrl(if rnd(2) == 0 { 'z' } else { 'y' }); }
                11 => { p.press(Key::Home, mods); }
                12 => { p.press(Key::End, mods); }
                _ => { p.ctrl(['x', 'v'][rnd(2) as usize]); p.frames(1); }
            }
            let (s, at) = (&p.rt.state, format!("round {round}, step {step}"));
            for (i, b) in s.doc.blocks().iter().enumerate() {
                assert_eq!(s.doc.find(b.id), Some(i), "{at}");
                assert_eq!(b.kind == Kind::Title, i == 0, "{at}");
            }
            assert!(s.picked.is_none_or(|id| s.doc.get(id).is_some_and(|b| matches!(b.kind, Kind::Picture(_)))), "{at}");
            assert!(s.picked.is_some() || s.doc.selection().is_some(), "{at}");
            let base = s.doc.before_all().unwrap_or_else(|e| panic!("{at}: {e}"));
            assert_eq!(base.len(), start.len(), "{at}");
        }
        while p.rt.state.doc.can_undo() {
            p.rt.state.doc.undo();
        }
        let back = p.rt.state.doc.data();
        assert_eq!(back.iter().map(|d| (d.kind, &d.text)).collect::<Vec<_>>(), start.iter().map(|d| (d.kind, &d.text)).collect::<Vec<_>>(), "round {round}");
    }
}

#[test]
fn undo_with_nothing_left_keeps_the_picture_picked() {
    for c in ['z', 'y'] {
        let mut p = page(vec![text("one"), Data::new(Kind::Picture(Pic { file: 5, w: 40, h: 20, width: Width::Page }), "")], 1);
        p.press(Key::End, Mods::NONE).key(Key::Delete);
        p.frames(3);
        let picked = p.rt.state.picked;
        assert!(picked.is_some(), "Delete before a picture picks it");
        p.ctrl(c);
        p.frames(3);
        assert_eq!(p.rt.state.picked, picked);
        p.key(Key::Delete);
        p.frames(3);
        assert!(!p.rt.state.doc.blocks().iter().any(|b| matches!(b.kind, Kind::Picture(_))));
        assert_eq!(p.rt.state.toast.as_ref().unwrap().words, "Picture removed");
    }
}

#[test]
fn delete_never_takes_the_note_from_under_the_caret() {
    let mut p = page(vec![text("one"), text("two")], 1);
    p.frames(3);
    p.rt.update(|_, tx| tx.blur());
    p.frames(3);
    assert!(!p.focus_agrees() && p.rt.state.doc.selection().is_some() && !p.rt.state.left);
    p.key(if cfg!(target_os = "macos") { Key::Backspace } else { Key::Delete });
    p.frames(3);
    assert!(p.rt.state.toast.is_none() && p.focus_agrees(), "only the keyboard comes back");
    // Escape first, and it is about the note.
    p.key(Key::Escape);
    p.frames(3);
    p.key(if cfg!(target_os = "macos") { Key::Backspace } else { Key::Delete });
    p.frames(3);
    assert_eq!(p.rt.state.toast.as_ref().unwrap().words, "Moved to Trash");
}
