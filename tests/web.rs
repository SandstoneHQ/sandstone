//! A note read as a web page.

mod common;

use common::*;
use rune::{Key, Mark, MarkRange};
use sandstone::app::App;
use sandstone::doc::{Data, Kind};
use sandstone::links;
use sandstone::sample;
use sandstone::store::{Sqlite, Store};

fn read(p: &mut Page) {
    p.click("more");
    p.wait(0.4);
    p.click("m-web");
    p.wait(0.4);
}

fn on_screen(p: &Page, key: &str) -> bool {
    p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn long() -> Page {
    page((0..80).map(|i| text(&format!("Line {i} of a note that is long enough to scroll."))).collect(), 2)
}

#[test]
fn only_the_note_is_there() {
    let mut p = page(vec![text("First."), text("Second.")], 1);
    p.typed(" Just typed.");
    read(&mut p);
    for gone in ["side-inbox", "note-bar", "more", "past-open", "panel", "add-detail"] {
        assert!(!on_screen(&p, gone), "{gone}");
    }
    assert!(on_screen(&p, "web-close"));
    assert_eq!(p.body(), ["p|First. Just typed.", "p|Second."]);
    p.click("web-close");
    p.wait(0.3);
    assert!(on_screen(&p, "note-bar"));
    assert_eq!(p.caret(), (1, 18), "back to where the caret was");
    p.typed("!").ctrl('z').ctrl('z');
    assert_eq!(p.body()[0], "p|First.", "undo goes back to before it");
}

#[test]
fn nothing_changes_it() {
    let mut p = page(vec![text("First."), Data::new(Kind::Todo { level: 0, done: false, plan: sandstone::plan::Plan::NONE }, "Call")], 1);
    read(&mut p);
    let was = p.body();
    let at = p.point(1, 2);
    p.rt.pointer_down(at.0, at.1);
    p.rt.pointer_up(at.0, at.1);
    p.frames(2);
    p.typed("x/\n").key(Key::Backspace);
    for c in ['b', 'x', 'v', 'z', 'd'] {
        p.ctrl(c);
    }
    let tick = format!("tick{:x}", p.rt.state.doc.blocks()[2].id);
    if on_screen(&p, &tick) {
        p.click(&tick);
    }
    assert_eq!(p.body(), was);
    p.key(Key::Escape).frames(3);
    assert!(p.rt.state.web.is_none(), "Esc closes it, also after a click in the words");
    assert_eq!(p.body(), was);
}

#[test]
fn closing_goes_back_to_the_same_place() {
    let mut p = long();
    let (x, y) = p.rt.find("page").unwrap();
    p.rt.wheel(x, y, -700.0);
    p.wait(1.0);
    let was = p.rt.scroll_offset_f64("page").unwrap().1;
    assert!(was > 300.0);
    read(&mut p);
    assert_eq!(p.rt.scroll_offset_f64("web-page").unwrap().1, 0.0);
    p.click("web-close");
    p.wait(0.5);
    let now = p.rt.scroll_offset_f64("page").unwrap().1;
    assert!((now - was).abs() < 60.0, "{was} and then {now}");
}

#[test]
fn keys_turn_the_page() {
    let mut p = long();
    read(&mut p);
    let y = |p: &Page| p.rt.scroll_offset_f64("web-page").expect("the page scrolls").1;
    assert_eq!(y(&p), 0.0);
    p.key(Key::Text(" ".into())).wait(1.0);
    let one = y(&p);
    assert!(one > 400.0, "a page down: {one}");
    p.key(Key::Down).wait(0.5);
    assert!(y(&p) > one);
    p.press(Key::Text(" ".into()), SHIFT).wait(1.0);
    assert!(y(&p) < 100.0);
    p.key(Key::End).wait(1.5);
    assert!(y(&p) > 2000.0);
    p.key(Key::Home).wait(1.5);
    assert_eq!(y(&p), 0.0);
}

#[test]
fn the_bar_says_which_note_it_is_once_the_title_is_gone() {
    let mut p = long();
    p.frames(5);
    assert!(!on_screen(&p, "bar-title"));
    let (x, y) = p.rt.find("page").unwrap();
    p.rt.wheel(x, y, -900.0);
    p.wait(1.0);
    assert!(on_screen(&p, "bar-title"));
    p.click("bar-title");
    p.wait(1.5);
    assert_eq!(p.rt.scroll_offset_f64("page").unwrap().1, 0.0);
    assert!(!on_screen(&p, "bar-title"));
}

#[test]
fn another_note_opens_at_its_top() {
    let mut s = Sqlite::in_memory().unwrap();
    let many = |t: &str| std::iter::once(Data::new(Kind::Title, t)).chain((0..80).map(|i| text(&format!("Line {i}")))).collect::<Vec<_>>();
    sample::fill(&mut s, vec![many("One"), many("Two")]);
    let mut p = Page::new(App::new(Box::new(s) as Box<dyn Store>));
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.wait(0.3);
    let (x, y) = p.rt.find("page").unwrap();
    p.rt.wheel(x, y, -900.0);
    p.wait(1.0);
    assert!(p.rt.scroll_offset_f64("page").unwrap().1 > 100.0);
    p.click("n2");
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.wait(0.5);
    assert_eq!(p.rt.state.open.as_ref().unwrap().id, 2);
    assert_eq!(p.rt.scroll_offset_f64("page").unwrap().1, 0.0);
}

#[test]
fn links_open_with_a_click() {
    let mut s = Sqlite::in_memory().unwrap();
    let link = |to: String| Data::new(Kind::Text, "See the other").marked(vec![MarkRange::new(8..13, Mark::Link(to))]);
    sample::fill(&mut s, vec![
        vec![Data::new(Kind::Title, "One"), link(links::address(2))],
        vec![Data::new(Kind::Title, "other"), text("Here.")],
    ]);
    let mut p = Page::new(App::new(Box::new(s) as Box<dyn Store>));
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.wait(0.3);
    read(&mut p);
    let at = p.point(1, 10);
    p.rt.pointer_down(at.0, at.1);
    p.rt.pointer_up(at.0, at.1);
    p.frames(1);
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(5);
    assert_eq!(p.rt.state.open.as_ref().unwrap().id, 2);
    assert!(p.rt.state.web.is_none(), "it opens to write in");
}

#[test]
fn words_are_found_there_too() {
    let mut p = long();
    read(&mut p);
    p.ctrl('f').frames(3);
    p.typed("line 70");
    p.wait(0.5);
    assert_eq!(p.rt.state.seek.as_ref().unwrap().hits.len(), 1);
    p.key(Key::Escape).frames(3);
    assert!(p.rt.state.seek.is_none());
    assert!(p.rt.state.web.is_some(), "the first Esc closes the bar");
}
