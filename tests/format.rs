mod common;

use common::*;
use rune::{Key, Mark};
use sandstone::doc::{Kind, highlight};
use sandstone::{clip, format};

fn press_on(p: &mut Page, key: &str) {
    let (x, y) = p.rt.find(key).unwrap_or_else(|| panic!("{key} is not on screen"));
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    p.frames(3);
}

fn on_screen(p: &Page, key: &str) -> bool {
    p.rt.find(key).is_some()
}

#[test]
fn slash_opens_a_menu_and_enter_inserts() {
    let mut p = page(vec![text("")], 1);
    p.typed("/");
    p.frames(2);
    assert!(on_screen(&p, "slash"));
    p.key(Key::Down).key(Key::Down).key(Key::Enter);
    p.frames(2);
    assert_eq!(p.body(), ["todo0|"]);
    assert!(!on_screen(&p, "slash"));
    assert!(p.focus_agrees());
    p.typed("tick me");
    assert_eq!(p.body(), ["todo0|tick me"]);
}

#[test]
fn letters_after_the_slash_narrow_the_menu() {
    for (typed, want) in [("/quo", "quote|"), ("/h3", "h3|"), ("/num", "ol0|"), ("/bul", "ul0|"), ("/HEAD", "h2|"), ("/co", "code|")] {
        let mut p = page(vec![text("")], 1);
        p.typed(typed).key(Key::Enter);
        assert_eq!(p.body(), [want], "{typed}");
    }
}

#[test]
fn a_slash_is_only_a_slash_elsewhere() {
    let mut p = page(vec![text("")], 1);
    p.typed("and/or 1/2");
    assert!(p.rt.state.slash.is_none());
    p.typed(" /zzz\nnext");
    assert_eq!(p.body(), ["p|and/or 1/2 /zzz", "p|next"]);
    // Walking back onto one doesn't open the menu.
    let mut p = page(vec![text("a / b")], 1);
    p.key(Key::Left).key(Key::Left);
    assert!(p.rt.state.slash.is_none());
}

#[test]
fn escape_and_backspace_close_the_menu_and_keep_the_words() {
    let mut p = page(vec![text("")], 1);
    p.typed("/he").key(Key::Escape);
    assert!(p.rt.state.slash.is_none());
    p.typed("a");
    assert!(p.rt.state.slash.is_none(), "it stays closed");
    assert_eq!(p.body(), ["p|/hea"]);
    let mut p = page(vec![text("")], 1);
    p.typed("/").key(Key::Backspace);
    assert!(p.rt.state.slash.is_none());
    assert_eq!(p.body(), ["p|"]);
}

#[test]
fn a_line_goes_below_words_and_undo_takes_the_menu_back_out() {
    let mut p = page(vec![text("")], 1);
    p.typed("Before /line").key(Key::Enter);
    assert_eq!(p.body(), ["p|Before ", "rule|", "p|"]);
    assert_eq!(p.caret(), (3, 0));
    p.ctrl('z');
    assert_eq!(p.body(), ["p|Before /line"]);
}

#[test]
fn the_plus_beside_an_empty_line_opens_the_menu() {
    let mut p = page(vec![text(""), text("Words")], 1);
    press_on(&mut p, "plus");
    assert!(on_screen(&p, "slash"));
    press_on(&mut p, "slash0");
    assert_eq!(p.body(), ["h2|", "p|Words"]);
    assert!(p.focus_agrees());
}

#[test]
fn a_selection_brings_the_bar_and_its_buttons_work() {
    let mut p = page(vec![text("Hello world")], 1);
    p.frames(2);
    assert!(!on_screen(&p, "bar"));
    p.press(Key::Home, SHIFT);
    p.frames(2);
    assert!(on_screen(&p, "bar"));
    for (key, mark) in [("bar-bold", Mark::Bold), ("bar-italic", Mark::Italic), ("bar-mark", highlight())] {
        press_on(&mut p, key);
        assert!(p.rt.state.doc.blocks()[1].edit.marks().iter().any(|m| m.mark == mark && (m.start, m.end) == (0, 11)), "{key}");
        assert!(on_screen(&p, "bar"), "it stays for the next one");
    }
    press_on(&mut p, "bar-mark");
    assert!(!p.rt.state.doc.blocks()[1].edit.marks().iter().any(|m| format::is_highlight(&m.mark)), "and off again");
    press_on(&mut p, "bar-heading");
    assert_eq!(p.body(), ["h2|Hello world"]);
    assert_eq!(p.selected(), Some(((1, 0), (1, 11))), "still selected");
    p.key(Key::Right);
    p.frames(2);
    assert!(!on_screen(&p, "bar"));
}

#[test]
fn the_bar_is_on_screen_and_near_the_words() {
    let mut p = page(vec![text("First"), text("Second words")], 2);
    p.press(Key::Home, SHIFT);
    p.frames(2);
    let (x, y) = p.rt.find("bar").unwrap();
    let (_, line) = p.point(2, 0);
    assert!((20.0..80.0).contains(&(line - y)), "bar at {y}, words at {line}");
    assert!(x > 100.0 && x < 1100.0);
}

#[test]
fn the_bar_works_across_blocks_but_not_for_the_title_alone() {
    let mut p = page(vec![text("One"), text("Two")], 1);
    p.ctrl('a');
    p.frames(2);
    assert!(on_screen(&p, "bar"));
    press_on(&mut p, "bar-bold");
    for i in [1, 2] {
        assert!(p.rt.state.doc.blocks()[i].edit.marks().iter().any(|m| m.mark == Mark::Bold));
    }
    let mut p = page(vec![text("One")], 0);
    p.press(Key::Home, SHIFT);
    p.frames(2);
    assert!(!on_screen(&p, "bar"), "titles are plain");
}

#[test]
fn a_link_from_the_bar_opens_beside_the_words() {
    let mut p = page(vec![text("Hello")], 1);
    p.press(Key::Home, SHIFT);
    p.frames(2);
    press_on(&mut p, "bar-link");
    assert!(on_screen(&p, "link-bar") && !on_screen(&p, "bar"));
    p.typed("example.com").key(Key::Enter);
    p.frames(2);
    assert_eq!(p.rt.state.doc.link().as_deref(), Some("https://example.com"));
}

#[test]
fn highlights_survive_the_clipboard() {
    let mut d = text("one two");
    d.marks.push(rune::MarkRange::new(4..7, highlight()));
    let html = clip::to_html(std::slice::from_ref(&d));
    assert!(html.contains("background-color:#ffe99a") && !html.contains(";color:#ffe99a"), "{html}");
    let back = clip::from_html("<p>one <mark>two</mark> <span style=\"color:#ff0000\">red</span></p>");
    assert_eq!(back[0].text, "one two red");
    assert_eq!(back[0].marks.len(), 1, "a highlight, and no colours of other apps");
    let own = clip::from_html(&html);
    assert_eq!((own[0].kind, own[0].marks.clone()), (Kind::Text, d.marks), "{html}");
}
