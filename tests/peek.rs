//! A note over the page of an app: opened, read, written in and closed there, with the page behind it as it was.
mod common;

use common::*;
use rune::Key;
use sandstone::app::App;
use sandstone::apps::{Id, Page as At, kanban};
use sandstone::library::title;
use sandstone::sample;
use sandstone::when;

fn settle(p: &mut Page) {
    p.frames(3);
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(5)));
    p.frames(3);
}

fn start(app: App, size: (f32, f32)) -> Page {
    let mut p = Page::new(sample::app());
    p.rt = sized(app, size);
    p.calm = true;
    settle(&mut p);
    p
}

fn open(app: Id) -> Page {
    let mut p = start(sample::work(), (1120.0, 820.0));
    go(&mut p, app);
    p
}

fn go(p: &mut Page, app: Id) {
    p.rt.update(move |s, tx| { s.add_app(app); s.open_app(app, tx) });
    settle(p);
}

fn has(p: &Page, key: &str) -> bool {
    p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn rect(p: &Page, key: &str) -> [f32; 4] {
    p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("{key} is not on screen")).rect
}

fn focused(p: &Page) -> String {
    p.rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key).unwrap_or_default()
}

fn id(p: &Page, name: &str) -> u64 {
    p.rt.state.notes.iter().find(|h| h.title == name).unwrap_or_else(|| panic!("no note {name}")).id
}

fn card(p: &Page, name: &str) -> String {
    format!("n{:x}", id(p, name))
}

fn name(p: &Page) -> String {
    p.rt.state.open.as_ref().map(|h| title(h).to_owned()).unwrap_or_default()
}

/// It is over the page and not instead of it.
fn over(p: &Page, app: Id, note: &str) {
    assert!(p.rt.state.peek.is_some() && has(p, "peek"), "{note} is over the page");
    assert_eq!((p.rt.state.apps.page, name(p).as_str()), (At::One(app), note));
}

fn shut(p: &Page, app: Id) {
    assert!(p.rt.state.peek.is_none() && !has(p, "peek"), "it is closed");
    assert_eq!(p.rt.state.apps.page, At::One(app));
}

fn press_words(p: &mut Page, words: &str) {
    let e = p.rt.elements().into_iter().filter(|e| !e.exiting).find(|e| e.label.as_deref().is_some_and(|l| l.contains(words)) && e.key.is_some()).unwrap_or_else(|| panic!("{words} is not on screen"));
    p.click(&e.key.unwrap());
    settle(p);
}

fn press(p: &mut Page, x: f32, y: f32) {
    p.rt.pointer_move(x, y);
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    p.frames(2);
}

#[test]
fn a_card_opens_over_its_board_and_the_board_stays_as_it_is() {
    let mut p = open(Id::Kanban);
    let k = card(&p, "Fire strategy");
    let (was, at) = (rect(&p, &k), p.rt.state.app_at);
    p.click(&k);
    settle(&mut p);
    over(&p, Id::Kanban, "Fire strategy");
    assert_eq!(rect(&p, &k), was, "the board didn't move");
    // It is as tall as what is in it, and in the window.
    let r = rect(&p, "peek");
    assert!(r[0] > 0.0 && r[1] > 0.0 && r[0] + r[2] < 1120.0 && r[1] + r[3] < 820.0 && r[3] < 600.0, "{r:?}");
    p.key(Key::Escape);
    settle(&mut p);
    shut(&p, Id::Kanban);
    assert_eq!((rect(&p, &k), p.rt.state.app_at, focused(&p)), (was, at, k));
}

#[test]
fn a_press_beside_it_closes_it_and_one_on_it_does_not() {
    let mut p = open(Id::Kanban);
    let k = card(&p, "Fire strategy");
    p.click(&k);
    settle(&mut p);
    let r = rect(&p, "peek");
    press(&mut p, r[0] + r[2] / 2.0, r[1] + r[3] - 12.0);
    settle(&mut p);
    over(&p, Id::Kanban, "Fire strategy");
    // What is under the shade isn't pressed.
    let other = rect(&p, "side-calendar");
    press(&mut p, other[0] + 10.0, other[1] + 10.0);
    settle(&mut p);
    shut(&p, Id::Kanban);
    p.click(&k);
    settle(&mut p);
    p.click("peek-close");
    settle(&mut p);
    shut(&p, Id::Kanban);
}

#[test]
fn what_is_written_there_is_in_the_note_and_on_the_card() {
    let mut p = open(Id::Kanban);
    let note = id(&p, "Fire strategy");
    p.click(&card(&p, "Fire strategy"));
    settle(&mut p);
    let at = p.point(0, 13);
    press(&mut p, at.0, at.1);
    p.frames(2);
    p.key(Key::End);
    p.typed(" for the lobby\nAsk the engineer. ");
    p.key(Key::Escape);
    settle(&mut p);
    shut(&p, Id::Kanban);
    assert_eq!(p.rt.state.note(note).unwrap().title, "Fire strategy for the lobby");
    assert!(p.rt.elements().iter().any(|e| e.key.as_deref() == Some(&format!("n{note:x}")) && e.label.as_deref().is_some_and(|l| l.contains("for the lobby"))));
    p.click(&format!("n{note:x}"));
    settle(&mut p);
    assert!(p.body().iter().any(|l| l.contains("Ask the engineer.")), "{:?}", p.body());
}

#[test]
fn a_day_a_task_and_a_row_open_the_same_way() {
    let mut p = open(Id::Calendar);
    press_words(&mut p, "Structural survey");
    over(&p, Id::Calendar, "Structural survey");
    p.key(Key::Escape);
    settle(&mut p);
    shut(&p, Id::Calendar);
    go(&mut p, Id::Table);
    let row = format!("tt{:x}", id(&p, "Fire strategy"));
    let k = p.rt.elements().into_iter().filter_map(|e| e.key).find(|k| k.ends_with(&row)).unwrap();
    p.click(&k);
    settle(&mut p);
    over(&p, Id::Table, "Fire strategy");
    p.key(Key::Escape);
    settle(&mut p);
    shut(&p, Id::Table);
}

#[test]
fn open_note_goes_to_the_whole_note_and_back_leads_to_the_board() {
    let mut p = open(Id::Kanban);
    p.click(&card(&p, "Fire strategy"));
    settle(&mut p);
    p.click("peek-whole");
    settle(&mut p);
    assert!(p.rt.state.peek.is_none() && p.rt.state.apps.page == At::Notes && name(&p) == "Fire strategy");
    p.click("way-back");
    settle(&mut p);
    shut(&p, Id::Kanban);
}

#[test]
fn the_menu_over_it_closes_first_and_the_trash_closes_both() {
    let mut p = open(Id::Kanban);
    let note = id(&p, "Fire strategy");
    p.click(&card(&p, "Fire strategy"));
    settle(&mut p);
    p.click("more");
    p.frames(3);
    assert!(p.rt.state.menu.is_some());
    p.key(Key::Escape);
    settle(&mut p);
    assert!(p.rt.state.menu.is_none());
    over(&p, Id::Kanban, "Fire strategy");
    p.click("more");
    p.frames(3);
    p.click("m-trash");
    settle(&mut p);
    shut(&p, Id::Kanban);
    assert!(p.rt.state.note(note).unwrap().trashed.is_some());
    p.click("undo");
    settle(&mut p);
    assert!(p.rt.state.note(note).unwrap().trashed.is_none() && p.rt.state.apps.page == At::One(Id::Kanban));
}

#[test]
fn a_link_in_it_opens_in_the_same_place() {
    let mut p = open(Id::Kanban);
    let brief = id(&p, "Design brief");
    p.click(&card(&p, "Fire strategy"));
    settle(&mut p);
    p.rt.update(move |s, tx| sandstone::links::follow(s, brief, tx));
    settle(&mut p);
    over(&p, Id::Kanban, "Design brief");
    // The way back is to the first note, and then to the board.
    assert!(p.rt.elements().iter().any(|e| e.key.as_deref() == Some("peek-back") && e.label.as_deref() == Some("Back to Fire strategy")));
    p.click("peek-back");
    settle(&mut p);
    over(&p, Id::Kanban, "Fire strategy");
    assert!(!has(&p, "peek-back"));
    p.press(Key::Left, rune::Mods::ALT);
    settle(&mut p);
    shut(&p, Id::Kanban);
}

#[test]
fn a_new_card_is_written_there_and_an_empty_one_goes_again() {
    let mut p = open(Id::Kanban);
    p.click("app-folder");
    p.click("wh2");
    settle(&mut p);
    let n = p.rt.state.notes.len();
    p.click("new2");
    settle(&mut p);
    assert!(p.rt.state.peek.is_some() && p.rt.state.notes.len() == n + 1);
    p.key(Key::Escape);
    settle(&mut p);
    shut(&p, Id::Kanban);
    assert_eq!(p.rt.state.notes.len(), n, "nothing was written, so nothing is left");
    p.click("new2");
    settle(&mut p);
    p.typed("Lift shaft");
    p.key(Key::Escape);
    settle(&mut p);
    shut(&p, Id::Kanban);
    let b = kanban::board(&p.rt.state, Some(2));
    assert_eq!(b.lanes[2].cards.last().unwrap().title, "Lift shaft");
}

#[test]
fn the_note_that_was_open_is_there_again_in_the_notes() {
    let mut p = start(sample::work(), (1120.0, 820.0));
    let brief = id(&p, "Design brief");
    p.rt.update(move |s, tx| s.read_note(brief, tx));
    settle(&mut p);
    go(&mut p, Id::Kanban);
    p.click(&card(&p, "Fire strategy"));
    settle(&mut p);
    p.key(Key::Escape);
    settle(&mut p);
    assert_eq!(name(&p), "Design brief");
}

#[test]
fn its_status_date_and_tags_are_changed_there() {
    let mut p = open(Id::Kanban);
    let note = id(&p, "Fire strategy");
    p.click(&card(&p, "Fire strategy"));
    settle(&mut p);
    assert!(p.rt.elements().iter().any(|e| e.key.as_deref() == Some("date") && e.label.as_deref() == Some("Due date, none")));
    p.click("status");
    p.frames(3);
    p.click("st1");
    settle(&mut p);
    assert_eq!(p.rt.state.note(note).unwrap().status.as_deref(), Some("doing"));
    p.click("date");
    p.frames(3);
    p.typed("yesterday");
    p.key(Key::Enter);
    settle(&mut p);
    let today = when::today(p.rt.state.offset);
    assert_eq!(p.rt.state.note(note).unwrap().date.map(|d| d.day), Some(today - 1));
    assert!(sandstone::details::late(&p.rt.state, p.rt.state.note(note).unwrap()), "a card that isn't done is late");
    p.click("add-detail");
    p.frames(3);
    p.typed("safety\n");
    settle(&mut p);
    assert_eq!(p.rt.state.note(note).unwrap().tags, ["safety"]);
    over(&p, Id::Kanban, "Fire strategy");
}

#[test]
fn letters_go_to_the_note_and_not_to_the_board_behind_it() {
    let mut p = open(Id::Kanban);
    p.click(&card(&p, "Fire strategy"));
    settle(&mut p);
    let was = kanban::board(&p.rt.state, None).lanes.iter().map(|l| l.cards.iter().map(|c| c.id).collect::<Vec<_>>()).collect::<Vec<_>>();
    for k in ["n", "j", "l", "h", "L", "H", "]"] { p.typed(k); p.frames(2); }
    settle(&mut p);
    let now = kanban::board(&p.rt.state, None).lanes.iter().map(|l| l.cards.iter().map(|c| c.id).collect::<Vec<_>>()).collect::<Vec<_>>();
    assert_eq!(was, now);
    // The keyboard stays in it.
    let r = rect(&p, "peek");
    for _ in 0..30 {
        p.key(Key::Tab);
        p.frames(1);
        if let Some(e) = p.rt.elements().into_iter().find(|e| e.focused) {
            assert!(e.rect[0] >= r[0] - 1.0 && e.rect[0] + e.rect[2] <= r[0] + r[2] + 1.0, "{:?} is behind it", e.key);
        }
    }
    over(&p, Id::Kanban, "Fire strategy");
}

#[test]
fn a_small_window_holds_all_of_it_and_a_phone_has_a_screen_for_it() {
    let mut p = start(sample::work(), (760.0, 480.0));
    go(&mut p, Id::Kanban);
    let brief = id(&p, "Design brief");
    p.rt.update(move |s, tx| s.look_into(brief, tx));
    settle(&mut p);
    let r = rect(&p, "peek");
    assert!(r[0] >= 16.0 && r[1] >= 16.0 && r[0] + r[2] <= 744.0 && r[1] + r[3] <= 464.0, "{r:?}");
    let mut p = start(sample::work(), (400.0, 860.0));
    p.rt.state.phone.set(true);
    go(&mut p, Id::Kanban);
    let brief = id(&p, "Design brief");
    p.rt.update(move |s, tx| s.look_into(brief, tx));
    settle(&mut p);
    assert!(p.rt.state.peek.is_none() && p.rt.state.apps.page == At::Notes && name(&p) == "Design brief");
}
