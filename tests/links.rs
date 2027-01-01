//! Links between notes. The sample notes: 1 Design brief, 2 Weekly review, 3 Talk at the school,
//! 4 Stockholm, three days, 5 Coffee machine settings, 6 Library books.

mod common;

use common::*;
use rune::{Key, Mark, MarkRange};
use sandstone::app::App;
use sandstone::doc::{Data, Kind};
use sandstone::store::{Save, Sqlite, Store};
use sandstone::{links, sample};

/// Design brief, with the caret on a new empty line under its first paragraph.
fn open() -> Page {
    let mut p = Page::new(sample::app());
    let b = &p.rt.state.doc.blocks()[1];
    let (id, end) = (b.id, b.edit.text.len());
    p.rt.state.doc.caret(id, end);
    p.rt.invalidate();
    p.frames(2);
    p.key(Key::Enter);
    p
}

fn caret(p: &mut Page, i: usize, at: usize) {
    let id = p.rt.state.doc.blocks()[i].id;
    p.rt.state.doc.caret(id, at);
    p.rt.invalidate();
    p.frames(2);
}

fn settle(p: &mut Page) {
    p.wait(1.2);
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
}

fn on_screen(p: &Page, key: &str) -> bool {
    p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn offered(p: &Page) -> Vec<String> {
    let s = &p.rt.state;
    let Some(f) = s.slash.as_ref().and_then(|m| m.notes.as_ref()) else { return Vec::new() };
    let mut out: Vec<String> = f.notes.iter().map(|id| s.notes.iter().find(|h| h.id == *id).unwrap().title.clone()).collect();
    out.extend(f.new.iter().map(|n| format!("+{n}")));
    out
}

fn go(p: &mut Page, id: u64) {
    p.rt.state.open_note(id);
    settle(p);
    assert_eq!(p.rt.state.open.as_ref().unwrap().id, id);
}

fn link_in(p: &Page, i: usize) -> Option<(String, u64)> {
    let b = &p.rt.state.doc.blocks()[i];
    b.edit.marks().iter().find_map(|m| Some((b.edit.text[m.start..m.end].to_owned(), links::note(m.mark.link_url()?)?)))
}

#[test]
fn two_brackets_offer_the_last_edited_notes() {
    let mut p = open();
    p.typed("see [");
    assert!(offered(&p).is_empty());
    p.typed("[");
    p.frames(2);
    assert_eq!(offered(&p), ["Weekly review", "Talk at the school", "Stockholm, three days", "Coffee machine settings", "Library books"], "not the open one");
    assert!(on_screen(&p, "slash"));
    p.key(Key::Down).key(Key::Enter);
    assert_eq!(p.body()[1], "p|see Talk at the school");
    assert_eq!(link_in(&p, 2), Some(("Talk at the school".into(), 3)));
    p.typed(", soon");
    assert_eq!(link_in(&p, 2).unwrap().0, "Talk at the school", "words after it are not part of it");
    assert!(p.focus_agrees() && !on_screen(&p, "slash"));
}

#[test]
fn letters_find_the_title() {
    let mut p = open();
    p.typed("[[SE");
    assert_eq!(offered(&p), ["Coffee machine settings", "+SE"]);
    p.typed(" cof");
    assert_eq!(offered(&p)[0], "Coffee machine settings", "in any order");
    p.key(Key::Enter);
    assert_eq!(link_in(&p, 2), Some(("Coffee machine settings".into(), 5)));
    p.ctrl('z');
    assert_eq!(p.body()[1], "p|[[SE cof", "one step back is what was typed");
}

#[test]
fn a_note_that_is_not_there_can_be_made() {
    let mut p = open();
    p.typed("[[Glass quote");
    assert_eq!(offered(&p), ["+Glass quote"]);
    p.key(Key::Enter);
    let (words, id) = link_in(&p, 2).unwrap();
    assert_eq!(words, "Glass quote");
    let made = p.rt.state.notes.iter().find(|h| h.id == id).unwrap();
    assert_eq!((made.title.as_str(), made.folder), ("Glass quote", Some(2)), "beside the open one");
    assert_eq!(p.rt.state.open.as_ref().unwrap().id, 1, "which stays open");
    go(&mut p, id);
    assert_eq!(p.rt.state.doc.title(), "Glass quote");
    assert_eq!(p.rt.state.mentioned, [1]);
}

#[test]
fn closing_brackets_link_only_to_a_note_that_is_there() {
    let mut p = open();
    p.typed("[[library books]] and a[[1]]");
    assert_eq!(p.body()[1], "p|Library books and a[[1]]");
    assert_eq!(link_in(&p, 2), Some(("Library books".into(), 6)));
    assert_eq!(p.rt.state.notes.len(), 6, "nothing was made");
}

#[test]
fn escape_code_and_titles_leave_brackets_alone() {
    let mut p = open();
    p.typed("[[wee").key(Key::Escape);
    assert!(offered(&p).is_empty());
    p.typed("k");
    assert_eq!((offered(&p).len(), p.body()[1].as_str()), (0, "p|[[week"));
    let mut p = page(vec![Data::new(Kind::Code, "")], 1);
    p.typed("a[[");
    assert!(p.rt.state.slash.is_none());
}

#[test]
fn the_insert_menu_leads_to_it() {
    let mut p = open();
    p.typed("/link").key(Key::Enter);
    p.frames(2);
    assert_eq!((p.body()[1].as_str(), offered(&p).len()), ("p|[[", 5));
    p.typed("lib").key(Key::Enter);
    assert_eq!(link_in(&p, 2).unwrap().1, 6);
}

#[test]
fn a_click_opens_the_note_and_it_says_where_it_is_mentioned() {
    let mut p = open();
    p.typed("[[Weekly").key(Key::Enter);
    let (x, y) = p.point(2, 4);
    p.rt.pointer_move(x, y);
    p.frames(2);
    assert_eq!(p.rt.state.on_link, p.rt.state.doc.focus(), "the hand shows");
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    settle(&mut p);
    assert_eq!(p.rt.state.open.as_ref().unwrap().title, "Weekly review");
    assert!(on_screen(&p, "from1") && p.rt.state.on_link.is_none());
    p.click("from1");
    settle(&mut p);
    assert_eq!(p.rt.state.open.as_ref().unwrap().title, "Design brief");
    // Without the link, and in the Trash, it isn't mentioned any more.
    caret(&mut p, 2, 0);
    p.press(Key::End, SHIFT).key(Key::Backspace);
    go(&mut p, 2);
    assert!(!on_screen(&p, "mentioned"));
}

#[test]
fn a_link_follows_the_title_but_not_when_its_words_are_your_own() {
    let mut p = open();
    p.typed("[[Weekly").key(Key::Enter);
    p.typed(" and [[Weekly").key(Key::Enter);
    // The second one gets words of its own.
    let end = p.rt.state.doc.blocks()[2].edit.text.len();
    caret(&mut p, 2, end - 1);
    p.key(Key::Backspace);
    assert_eq!(p.body()[1], "p|Weekly review and Weekly reviw");
    go(&mut p, 2);
    caret(&mut p, 0, 0);
    p.typed("Čitav ");
    go(&mut p, 1);
    assert_eq!(p.body()[1], "p|Čitav Weekly review and Weekly reviw");
    let marks = p.rt.state.doc.blocks()[2].edit.marks().to_vec();
    assert_eq!(marks.iter().map(|m| p.body()[1][2..][m.start..m.end].to_owned()).collect::<Vec<_>>(), ["Čitav Weekly review", "Weekly reviw"]);
    assert!(!p.rt.state.doc.has_changes(), "reading it changes nothing");
}

#[test]
fn searching_finds_a_note_by_the_new_title_of_its_link() {
    let mut s = Sqlite::in_memory().unwrap();
    let link = |a: usize, b: usize, to| MarkRange::new(a..b, Mark::Link(links::address(to)));
    sample::fill(&mut s, vec![
        vec![Data::new(Kind::Title, "One"), text("Old name is next").marked(vec![link(0, 8, 2), MarkRange::new(4..12, Mark::Bold)])],
        vec![Data::new(Kind::Title, "Old name")],
    ]);
    // The other note was not there yet when the first was saved.
    let heads = s.list().unwrap();
    let head = |id| heads.iter().find(|h| h.id == id).unwrap().clone();
    let mut doc = sandstone::doc::Doc::new(s.load(1).unwrap().into_iter().map(|r| r.0).collect());
    s.save(&Save { head: head(1), changes: doc.take_changes() }).unwrap();
    assert_eq!(s.search("harbour", 9, &sandstone::private::Shown::all()).unwrap().1, 0);
    let mut two = head(2);
    two.title = "Harbour".into();
    let mut other = sandstone::doc::Doc::load(s.load(2).unwrap());
    let id = other.blocks()[0].id;
    other.select(sandstone::doc::Sel::caret(id, 0), false);
    other.select_all();
    other.type_text("Harbour", 0.0);
    s.save(&Save { head: two, changes: other.take_changes() }).unwrap();
    assert_eq!(s.search("harbour", 9, &sandstone::private::Shown::all()).unwrap().0.iter().map(|h| h.id).collect::<std::collections::BTreeSet<_>>(), [1, 2].into());
    let rows = s.load(1).unwrap();
    let one = &rows.iter().find(|r| r.0.kind == Kind::Text).unwrap().0;
    assert_eq!(one.text, "Harbour is next");
    assert!(one.marks.iter().all(|m| one.text.get(m.start..m.end).is_some()), "{:?}", one.marks);
    assert_eq!((s.mentions(2).unwrap(), s.mentions(1).unwrap()), (vec![1], vec![]));
    s.delete(1).unwrap();
    assert!(s.mentions(2).unwrap().is_empty(), "a deleted note mentions nothing");
}

#[test]
fn ctrl_k_in_a_link_opens_or_removes_it() {
    let mut p = open();
    p.typed("[[Library").key(Key::Enter);
    p.key(Key::Left).ctrl('k');
    p.frames(3);
    assert!(on_screen(&p, "open-link") && p.rt.state.find.is_none());
    p.key(Key::Escape);
    p.frames(2);
    assert!(p.rt.state.link.is_none() && p.focus_agrees());
    p.ctrl('k');
    p.frames(3);
    p.click("unlink");
    assert_eq!((p.body()[1].as_str(), link_in(&p, 2)), ("p|Library books", None));
    p.ctrl('z');
    p.key(Key::Left).ctrl('k');
    p.frames(3);
    let on = p.rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key);
    assert_eq!(on.as_deref(), Some("open-link"), "{:?} {:?}", p.rt.state.doc.selection(), p.rt.state.link.is_some());
    p.key(Key::Enter);
    settle(&mut p);
    assert_eq!(p.rt.state.open.as_ref().unwrap().id, 6, "Return opens it");
}

#[test]
fn a_copied_link_still_leads_to_its_note() {
    let mut p = open();
    p.typed("x [[Library").key(Key::Enter);
    p.key(Key::Enter).typed("y");
    let (a, b) = (p.rt.state.doc.blocks()[2].id, p.rt.state.doc.blocks()[3].id);
    use sandstone::doc::{Pos, Sel};
    p.rt.state.doc.select(Sel { anchor: Pos { id: a, at: 0 }, head: Pos { id: b, at: 1 } }, false);
    p.rt.invalidate();
    p.frames(1);
    p.ctrl('c').ctrl('v');
    assert_eq!(link_in(&p, 2), Some(("Library books".into(), 6)));
}

#[test]
fn a_link_to_a_deleted_note_says_so() {
    let mut p = Page::new(App::new(Box::new({
        let mut s = Sqlite::in_memory().unwrap();
        sample::fill(&mut s, vec![vec![Data::new(Kind::Title, "One"), text("gone").marked(vec![MarkRange::new(0..4, Mark::Link(links::address(99)))])]]);
        s
    })));
    p.frames(3);
    let (x, y) = p.point(1, 2);
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    p.frames(2);
    assert_eq!(p.rt.state.toast.as_ref().unwrap().words, "That note is gone");
}

/// A plain click opens the address, on letting go. Words of it can still be selected, and the caret goes where it was pressed.
#[test]
fn an_address_opens_with_one_click() {
    opens(vec![MarkRange::new(4..25, Mark::Link("https://example.com/a".into()))]);
}

/// Typed or pasted into a line, it is a link without anybody making one.
#[test]
fn a_plain_address_opens_with_one_click_too() {
    opens(Vec::new());
}

fn opens(marks: Vec<MarkRange>) {
    let to = "https://example.com/a";
    let mut store = Sqlite::in_memory().unwrap();
    sample::fill(&mut store, vec![vec![Data::new(Kind::Title, "One"), text("See https://example.com/a there").marked(marks)]]);
    let mut p = Page::new(App::new(Box::new(store)));
    settle(&mut p);
    p.wait(0.3);
    let (x, y) = p.point(1, 10);
    p.rt.pointer_move(x, y);
    p.frames(2);
    assert!(p.rt.state.on_link.is_some(), "the hand shows");
    p.rt.pointer_down(x, y);
    p.frames(1);
    assert!(p.rt.take_url_requests().is_empty(), "not before it is let go");
    p.rt.pointer_up(x, y);
    p.frames(2);
    assert_eq!(p.rt.take_url_requests(), [to]);
    // Dragging over it selects.
    p.wait(1.0);
    let (a, b) = (p.point(1, 6), p.point(1, 16));
    p.rt.pointer_down(a.0, a.1);
    p.rt.pointer_move(b.0, b.1);
    p.frames(2);
    p.rt.pointer_up(b.0, b.1);
    p.frames(2);
    assert!(p.rt.take_url_requests().is_empty() && p.selected().is_some());
    // Beside it, it is only words.
    p.wait(1.0);
    let (x, y) = p.point(1, 1);
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    p.frames(2);
    assert!(p.rt.take_url_requests().is_empty());
}
