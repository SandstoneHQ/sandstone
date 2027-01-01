//! On a phone: a small screen, fingers, a keyboard that comes up from the bottom, and a way back.

mod common;

use common::{Page, sized};
use rune::{BackGestureEvent, BackSwipeEdge, Key, TouchPhase};
use sandstone::app::App;
use sandstone::apps::Id;
use sandstone::doc::Kind;
use sandstone::library::Scope;
use sandstone::phone::Stop;
use sandstone::sample;

const SIZE: (f32, f32) = (390.0, 844.0);

fn phone(app: App) -> Page {
    let mut p = Page::new(sample::app());
    p.rt = sized(app, SIZE);
    // A note is read from the disk beside the window, and on a slow computer that takes longer than the time that is only played here.
    p.in_step = true;
    p.rt.use_clipboard(&p.clip);
    p.rt.set_safe_area([59.0, 0.0, 34.0, 0.0]);
    p.rt.update(|s, _| sandstone::phone::begin(s));
    p.wait(0.8);
    p
}

fn work() -> Page {
    let mut p = phone(sample::work());
    p.calm = true;
    p.rt.state.saver.settle(std::time::Duration::from_secs(60));
    p.frames(3);
    p
}

/// A finger down on something and up again.
fn tap(p: &mut Page, key: &str) {
    let (x, y) = p.rt.find(key).unwrap_or_else(|| panic!("{key} is not on screen"));
    touch(p, x, y);
}

fn touch(p: &mut Page, x: f32, y: f32) {
    let t = p.rt.clock();
    p.rt.touch(1, TouchPhase::Started, x, y, t);
    p.frames(3);
    let t = p.rt.clock();
    p.rt.touch(1, TouchPhase::Ended, x, y, t);
    p.wait(0.6);
}

/// A finger held still.
fn hold(p: &mut Page, key: &str) {
    let (x, y) = p.rt.find(key).unwrap_or_else(|| panic!("{key} is not on screen"));
    let t = p.rt.clock();
    p.rt.touch(1, TouchPhase::Started, x, y, t);
    p.wait(0.7);
    let t = p.rt.clock();
    p.rt.touch(1, TouchPhase::Ended, x, y, t);
    p.wait(0.5);
}

/// A finger from one place to another in `steps` frames. It stops there before it lets go when `rests`.
fn pull(p: &mut Page, from: (f32, f32), to: (f32, f32), steps: usize, rests: bool) {
    let t = p.rt.clock();
    p.rt.touch(1, TouchPhase::Started, from.0, from.1, t);
    p.frames(1);
    for i in 1..=steps {
        let k = i as f32 / steps as f32;
        let t = p.rt.clock();
        p.rt.touch(1, TouchPhase::Moved, from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k, t);
        p.frames(1);
    }
    if rests {
        for _ in 0..20 {
            let t = p.rt.clock();
            p.rt.touch(1, TouchPhase::Moved, to.0, to.1, t);
            p.frames(1);
        }
    }
    let t = p.rt.clock();
    p.rt.touch(1, TouchPhase::Ended, to.0, to.1, t);
    p.wait(0.7);
}

fn here(p: &Page) -> Stop {
    p.rt.state.trail.here()
}

fn rect(p: &Page, key: &str) -> [f32; 4] {
    p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("{key} is not on screen")).rect
}

fn name(p: &Page) -> String {
    p.rt.state.open.as_ref().map(|h| h.title.clone()).unwrap_or_default()
}

#[test]
fn it_opens_on_the_library_and_every_step_goes_back() {
    let mut p = phone(sample::app());
    assert_eq!(here(&p), Stop::Home);
    assert!(p.rt.state.open.is_none());
    for key in ["space", "themes", "search", "new", "sync-state"] {
        assert!(p.rt.find(key).is_some(), "{key}");
    }
    tap(&mut p, "side-all");
    assert_eq!(here(&p), Stop::List(Scope::All));
    tap(&mut p, "n1");
    assert_eq!((here(&p), name(&p).as_str()), (Stop::Note(1), "Design brief"));
    assert!(p.rt.find("tool-tasks").is_some());
    tap(&mut p, "back");
    assert_eq!(here(&p), Stop::List(Scope::All));
    assert!(p.rt.state.open.is_none(), "nothing is open under a list");
    tap(&mut p, "back");
    assert_eq!(here(&p), Stop::Home);
}

#[test]
fn what_was_read_last_is_one_press_away() {
    let mut p = phone(sample::app());
    tap(&mut p, "last1");
    assert_eq!(here(&p), Stop::Note(1));
    tap(&mut p, "back");
    assert_eq!(here(&p), Stop::Home);
}

#[test]
fn a_finger_from_the_edge_goes_back() {
    let mut p = phone(sample::app());
    tap(&mut p, "side-all");
    tap(&mut p, "n1");
    // Not far enough, and let go standing still.
    pull(&mut p, (6.0, 400.0), (90.0, 404.0), 12, true);
    assert_eq!(here(&p), Stop::Note(1));
    assert!(p.rt.state.trail.pull.is_none());
    // More than a third of the way.
    pull(&mut p, (6.0, 400.0), (190.0, 404.0), 20, true);
    assert_eq!(here(&p), Stop::List(Scope::All));
    // Or a short one that is quick.
    pull(&mut p, (6.0, 400.0), (110.0, 400.0), 4, false);
    assert_eq!(here(&p), Stop::Home);
    // There is nothing behind the library.
    pull(&mut p, (6.0, 400.0), (250.0, 400.0), 12, false);
    assert_eq!(here(&p), Stop::Home);
}

#[test]
fn the_screen_below_shows_while_a_finger_pulls() {
    let mut p = phone(sample::app());
    tap(&mut p, "side-all");
    tap(&mut p, "n1");
    let t = p.rt.clock();
    p.rt.touch(1, TouchPhase::Started, 6.0, 400.0, t);
    p.frames(1);
    for i in 1..=12 {
        let t = p.rt.clock();
        p.rt.touch(1, TouchPhase::Moved, 6.0 + i as f32 * 15.0, 400.0, t);
        p.frames(1);
    }
    assert!(p.rt.state.trail.pull.is_some_and(|x| x > 120.0));
    let (x, _) = p.rt.find("back").expect("the bar of the note");
    assert!(x > 120.0, "the note went with the finger, {x}");
    assert_eq!(here(&p), Stop::Note(1), "until it lets go");
    let t = p.rt.clock();
    p.rt.touch(1, TouchPhase::Cancelled, 186.0, 400.0, t);
    p.wait(0.6);
    assert_eq!(here(&p), Stop::Note(1));
}

#[test]
fn a_list_stays_where_it_was_read() {
    let mut p = work();
    tap(&mut p, "side-all");
    pull(&mut p, (200.0, 640.0), (200.0, 240.0), 10, true);
    let before = p.rt.find("back").map(|_| p.rt.state.rows.len());
    let shown: Vec<u64> = p.rt.state.notes.iter().map(|h| h.id).filter(|id| p.rt.find(&format!("n{id:x}")).is_some_and(|(_, y)| y > 200.0 && y < 700.0)).collect();
    let at = p.rt.find(&format!("n{:x}", shown[0])).unwrap();
    tap(&mut p, &format!("n{:x}", shown[0]));
    assert_eq!(here(&p), Stop::Note(shown[0]));
    tap(&mut p, "back");
    let now = p.rt.find(&format!("n{:x}", shown[0])).unwrap();
    assert!((now.0 - at.0).abs() < 0.5 && now.1 == at.1, "{at:?} {now:?}");
    assert_eq!(before, Some(p.rt.state.rows.len()));
}

#[test]
fn an_empty_new_note_is_not_kept() {
    let mut p = phone(sample::app());
    let n = p.rt.state.notes.len();
    tap(&mut p, "new");
    assert!(matches!(here(&p), Stop::Note(_)));
    assert_eq!(p.rt.state.doc.focus(), Some(p.rt.state.doc.blocks()[0].id), "ready for a title");
    tap(&mut p, "back");
    assert_eq!((here(&p), p.rt.state.notes.len()), (Stop::Home, n));
    // With one word it stays.
    tap(&mut p, "new");
    p.typed("Tiles");
    tap(&mut p, "back");
    assert_eq!(p.rt.state.notes.len(), n + 1);
    assert_eq!(p.rt.state.notes[0].title, "Tiles");
}

#[test]
fn the_tools_change_the_line() {
    let mut p = phone(sample::app());
    tap(&mut p, "new");
    p.typed("Shopping\n");
    tap(&mut p, "tool-tasks");
    p.typed("Milk\nBread");
    assert_eq!(p.body(), ["todo0|Milk", "todo0|Bread", "p|"]);
    tap(&mut p, "tool-tasks");
    assert_eq!(p.body(), ["todo0|Milk", "p|Bread", "p|"]);
    tap(&mut p, "tool-heading");
    assert!(matches!(p.rt.state.doc.blocks()[2].kind, Kind::Heading));
    // Insert opens the menu on a line of its own.
    tap(&mut p, "tool-insert");
    assert!(p.rt.state.slash.is_some());
    assert!(p.rt.find("slash0").is_some());
    tap(&mut p, "slash0");
    assert!(p.rt.state.slash.is_none());
    assert_eq!(p.body().len(), 4);
    assert!(!p.body()[2].contains('/'));
}

#[test]
fn tools_work_before_the_words_were_touched() {
    let mut p = phone(sample::app());
    tap(&mut p, "last1");
    let n = p.rt.state.doc.len();
    tap(&mut p, "tool-list");
    p.typed("Ask about the lift");
    assert_eq!(p.rt.state.doc.len(), n + 1);
    assert_eq!(p.body().last().map(String::as_str), Some("ul0|Ask about the lift"));
}

#[test]
fn a_menu_comes_up_as_a_sheet_and_goes_down_with_a_finger() {
    let mut p = phone(sample::app());
    tap(&mut p, "last1");
    tap(&mut p, "more");
    assert!(p.rt.state.menu.is_some());
    let r = rect(&p, "menu");
    assert_eq!((r[0], r[2]), (0.0, 390.0), "as wide as the screen");
    assert!((r[1] + r[3] - 844.0).abs() < 1.0, "and down to its end");
    // A little and back, then far.
    pull(&mut p, (195.0, r[1] + 10.0), (195.0, r[1] + 50.0), 10, true);
    assert!(p.rt.state.menu.is_some());
    pull(&mut p, (195.0, r[1] + 10.0), (195.0, r[1] + 180.0), 12, true);
    assert!(p.rt.state.menu.is_none());
    // Or with a press above it.
    tap(&mut p, "more");
    touch(&mut p, 195.0, 90.0);
    assert!(p.rt.state.menu.is_none());
    assert_eq!(here(&p), Stop::Note(1), "that press did nothing else");
}

#[test]
fn a_finger_held_on_a_note_opens_its_menu() {
    let mut p = phone(sample::app());
    tap(&mut p, "side-all");
    hold(&mut p, "n1");
    assert!(p.rt.state.menu.is_some());
    assert_eq!(here(&p), Stop::List(Scope::All), "and doesn't open the note");
    let n = p.rt.state.rows.len();
    tap(&mut p, "m-trash");
    assert!(p.rt.state.menu.is_none());
    assert!(p.rt.state.rows.len() < n);
    tap(&mut p, "undo");
    assert_eq!(p.rt.state.rows.len(), n);
}

#[test]
fn a_note_moved_to_the_trash_goes_off_the_screen() {
    let mut p = phone(sample::app());
    tap(&mut p, "side-all");
    tap(&mut p, "n1");
    tap(&mut p, "more");
    tap(&mut p, "m-trash");
    assert_eq!(here(&p), Stop::List(Scope::All), "not the next note, as beside a list");
    assert!(p.rt.state.open.is_none());
    tap(&mut p, "undo");
    assert!(p.rt.state.note(1).is_some_and(|h| h.trashed.is_none()));
}

#[test]
fn a_note_in_the_trash_says_so_and_for_how_long() {
    let mut p = phone(sample::app());
    tap(&mut p, "side-all");
    tap(&mut p, "n1");
    tap(&mut p, "more");
    tap(&mut p, "m-trash");
    p.rt.update(|s, _| s.go(Scope::Trash));
    p.wait(0.8);
    tap(&mut p, "n1");
    assert!(p.rt.state.open.as_ref().is_some_and(|h| h.id == 1 && h.trashed.is_some()));
    assert!(p.rt.elements().iter().any(|e| !e.exiting && e.text.as_ref().is_some_and(|t| t.to_string() == "In the Trash, 30 days left")), "it says that it is in the Trash");
}

#[test]
fn the_keyboard_leaves_room_for_the_line_and_the_tools() {
    let mut p = phone(sample::app());
    tap(&mut p, "last1");
    p.rt.set_keyboard_inset(336.0);
    p.wait(0.6);
    let r = rect(&p, "tools");
    assert!((r[1] + r[3] - (844.0 - 336.0)).abs() < 1.0, "right above the keyboard, {r:?}");
    let last = p.rt.state.doc.blocks().last().unwrap().id;
    p.rt.update(move |s, tx| {
        s.doc.caret(last, 0);
        tx.focus(sandstone::editor::field_key(last), false);
        sandstone::editor::after(s, None, tx);
    });
    p.wait(0.6);
    let (_, y) = p.rt.find(&sandstone::editor::field_key(last)).unwrap();
    assert!(y > 100.0 && y < 844.0 - 336.0 - 52.0, "the line that is written in shows, {y}");
    // A sheet comes up over the keyboard too.
    tap(&mut p, "more");
    let r = rect(&p, "menu");
    assert!(r[1] + r[3] <= 844.0 - 336.0 + 1.0 && r[1] >= 59.0, "{r:?}");
}

#[test]
fn search_opens_what_was_found_and_comes_back_to_where_it_was() {
    let mut p = phone(sample::app());
    tap(&mut p, "search");
    p.typed("review");
    p.rt.state.saver.settle(std::time::Duration::from_secs(60));
    p.wait(0.3);
    p.key(Key::Enter);
    p.wait(0.6);
    assert_eq!(name(&p), "Weekly review");
    tap(&mut p, "back");
    assert_eq!(here(&p), Stop::Home, "not a list nobody opened");
}

#[test]
fn an_app_opens_a_note_and_comes_back_to_the_app() {
    let mut p = work();
    tap_into_view(&mut p, "side-kanban");
    assert!(p.rt.state.in_app(Id::Kanban));
    let board = here(&p);
    let id = p.rt.state.notes.iter().map(|h| h.id).find(|id| p.rt.find(&format!("n{id:x}")).is_some_and(|(x, y)| x > 60.0 && x < 200.0 && y > 160.0 && y < 600.0)).expect("a card");
    tap(&mut p, &format!("n{id:x}"));
    assert!(here(&p) == board && p.rt.state.peek.is_some() && p.rt.state.chosen() == Some(id), "over the board");
    tap(&mut p, "peek-whole");
    assert_eq!(here(&p), Stop::Note(id));
    tap(&mut p, "back");
    assert_eq!(here(&p), board);
    assert!(p.rt.state.in_app(Id::Kanban) && p.rt.state.peek.is_none());
    tap(&mut p, "back");
    assert_eq!(here(&p), Stop::Home);
    assert!(p.rt.state.in_notes());
}

/// Scrolls the library until something can be pressed, and presses it.
fn tap_into_view(p: &mut Page, key: &str) {
    for _ in 0..6 {
        if p.rt.find(key).is_some_and(|(_, y)| y > 120.0 && y < 720.0) {
            return tap(p, key);
        }
        pull(p, (300.0, 640.0), (300.0, 340.0), 10, true);
    }
    panic!("{key} never came into view, {:?}", p.rt.find(key));
}

#[test]
fn a_card_moves_with_a_press_and_the_board_goes_a_column_at_a_time() {
    let mut p = work();
    p.rt.update(|s, tx| s.visit(sandstone::apps::Page::One(Id::Kanban), tx));
    p.wait(0.6);
    let id = p.rt.state.notes.iter().map(|h| h.id).find(|id| p.rt.find(&format!("mv{id:x}")).is_some_and(|(x, y)| x < 390.0 && y > 100.0 && y < 700.0)).expect("a card with its button");
    let was = p.rt.state.note(id).and_then(|h| h.status.clone());
    tap(&mut p, &format!("mv{id:x}"));
    assert_ne!(p.rt.state.note(id).and_then(|h| h.status.clone()), was);
    let at = rect(&p, "lane1")[0];
    pull(&mut p, (330.0, 500.0), (150.0, 500.0), 8, false);
    p.wait(0.6);
    let now = rect(&p, "lane1")[0];
    assert!(at > 200.0 && (now - 12.0).abs() < 1.5, "the next column stands where the first one was, {at} {now}");
}

#[test]
fn a_day_of_the_calendar_says_what_is_on_it() {
    let mut p = work();
    p.rt.update(|s, tx| s.visit(sandstone::apps::Page::One(Id::Calendar), tx));
    p.wait(0.6);
    let n = p.rt.state.notes.len();
    let day = p.rt.state.notes.iter().filter_map(|h| h.date).map(|d| d.day).find(|d| p.rt.find(&format!("day{d}")).is_some()).expect("a day with something");
    tap(&mut p, &format!("day{day}"));
    assert!(p.rt.state.menu.is_some());
    assert_eq!(p.rt.state.notes.len(), n, "a press on a day makes nothing");
    tap(&mut p, "day-new");
    p.typed("Dentist at 9:30\n");
    p.wait(0.3);
    assert_eq!(p.rt.state.notes.len(), n + 1);
    let h = p.rt.state.notes.iter().find(|h| h.title.starts_with("Dentist")).unwrap_or_else(|| panic!("{:?}", p.rt.state.notes[0]));
    assert_eq!(h.date.map(|d| (d.day, d.minute)), Some((day, Some(570))));
}

#[test]
fn a_link_to_another_note_goes_there_and_back() {
    let mut p = phone(sample::app());
    tap(&mut p, "last1");
    p.rt.update(|s, _| s.open_note(2));
    p.wait(0.6);
    assert_eq!((here(&p), name(&p).as_str()), (Stop::Note(2), "Weekly review"));
    tap(&mut p, "back");
    assert_eq!((here(&p), name(&p).as_str()), (Stop::Note(1), "Design brief"));
    // Round in a circle is not a way that gets longer.
    p.rt.update(|s, _| s.open_note(2));
    p.rt.update(|s, _| s.open_note(1));
    p.wait(0.6);
    assert_eq!(p.rt.state.trail.stops().len(), 2);
}

#[test]
fn the_way_back_of_android_closes_what_is_open_first() {
    let mut p = phone(sample::app());
    let go = |p: &mut Page| {
        p.rt.back_gesture(BackGestureEvent::Started { touch_y: 300.0, edge: BackSwipeEdge::Left });
        p.rt.back_gesture(BackGestureEvent::Progressed { progress: 0.5, touch_y: 300.0, edge: BackSwipeEdge::Left });
        p.frames(2);
        let done = p.rt.back_gesture(BackGestureEvent::Committed);
        p.wait(0.6);
        done
    };
    tap(&mut p, "last1");
    tap(&mut p, "more");
    go(&mut p);
    assert!(p.rt.state.menu.is_none());
    assert_eq!(here(&p), Stop::Note(1));
    go(&mut p);
    assert_eq!(here(&p), Stop::Home);
    // Given up halfway, it stays.
    tap(&mut p, "last1");
    p.rt.back_gesture(BackGestureEvent::Started { touch_y: 300.0, edge: BackSwipeEdge::Left });
    p.rt.back_gesture(BackGestureEvent::Progressed { progress: 0.8, touch_y: 300.0, edge: BackSwipeEdge::Left });
    p.rt.back_gesture(BackGestureEvent::Cancelled);
    p.wait(0.6);
    assert_eq!(here(&p), Stop::Note(1));
    assert!(p.rt.state.trail.pull.is_none());
}

#[test]
fn what_can_be_pressed_is_large_enough_for_a_finger() {
    let mut p = work();
    let mut small = Vec::new();
    let mut check = |p: &Page, what: &str| {
        for e in p.rt.elements() {
            let Some(key) = e.key.as_deref() else { continue };
            // Words, days and faces inside something larger, and what is drawn small in a picture.
            if !matches!(e.role, "button" | "checkbox" | "switch" | "radio" | "menuitem") || e.inert || e.visible[2] <= 0.0 || e.visible[3] < e.rect[3] - 0.5 {
                continue;
            }
            if e.rect[3] < 33.5 || e.rect[2] < 29.5 {
                small.push(format!("{what}: {key} {:.0}x{:.0}", e.rect[2], e.rect[3]));
            }
        }
    };
    check(&p, "library");
    tap(&mut p, "side-all");
    check(&p, "list");
    tap(&mut p, "back");
    tap(&mut p, "new");
    check(&p, "note");
    tap(&mut p, "more");
    check(&p, "menu");
    p.rt.update(|s, tx| { sandstone::phone::back(s, tx); });
    for id in [Id::Kanban, Id::Calendar, Id::Tasks, Id::Table] {
        p.rt.update(move |s, tx| {
            s.add_app(id);
            s.visit(sandstone::apps::Page::One(id), tx);
        });
        p.wait(0.6);
        check(&p, id.info().name);
    }
    assert!(small.is_empty(), "{small:#?}");
}

#[test]
fn a_phone_on_its_side_and_the_smallest_one_still_fit() {
    for size in [(320.0, 568.0), (844.0, 390.0), (430.0, 932.0)] {
        let mut p = phone(sample::app());
        p.rt = sized(sample::app(), size);
        p.rt.update(|s, _| sandstone::phone::begin(s));
        p.wait(0.6);
        assert!(p.rt.state.phone.get(), "{size:?}");
        tap(&mut p, "last1");
        for key in ["back", "look", "more", "tool-heading", "tool-insert"] {
            let r = rect(&p, key);
            assert!(r[0] >= 0.0 && r[0] + r[2] <= size.0 + 0.5 && r[1] >= 0.0 && r[1] + r[3] <= size.1 + 0.5, "{key} at {size:?} is {r:?}");
        }
    }
}

#[test]
fn the_tools_to_the_side_undo_indent_and_move() {
    let mut p = phone(sample::app());
    tap(&mut p, "new");
    p.typed("Trip\nTent");
    tap(&mut p, "tool-list");
    p.typed("\nPegs");
    assert_eq!(p.body()[..2], ["ul0|Tent", "ul0|Pegs"]);
    // Every one of them is whole, on both pages, wherever a finger lets go.
    let whole = |p: &Page| {
        let mut n = 0;
        for e in p.rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("tool")) && e.role == "button" && e.visible[2] > 0.0) {
            assert!(e.rect[0] >= 0.0 && e.rect[0] + e.rect[2] <= SIZE.0, "{:?} at {:?}", e.key, e.rect);
            n += 1;
        }
        n
    };
    let y = rect(&p, "tools")[1] + 26.0;
    assert_eq!(whole(&p), 7);
    pull(&mut p, (330.0, y), (90.0, y), 10, true);
    assert_eq!(whole(&p), 6);
    tap(&mut p, "tool-deeper");
    assert_eq!(p.body()[..2], ["ul0|Tent", "ul1|Pegs"]);
    tap(&mut p, "tool-shallower");
    assert_eq!(p.body()[..2], ["ul0|Tent", "ul0|Pegs"]);
    tap(&mut p, "tools-back");
    p.wait(0.6);
    assert_eq!(whole(&p), 7);
    tap(&mut p, "tool-undo");
    assert_eq!(p.body()[1], "ul1|Pegs");
    tap(&mut p, "tools-on");
    p.wait(0.6);
    assert_eq!(whole(&p), 6);
    tap(&mut p, "tool-redo");
    assert_eq!(p.body()[1], "ul0|Pegs");
    tap(&mut p, "tool-raise");
    assert_eq!(p.body()[..2], ["ul0|Pegs", "ul0|Tent"]);
    tap(&mut p, "tool-lower");
    assert_eq!(p.body()[..2], ["ul0|Tent", "ul0|Pegs"]);
}

#[test]
fn a_finger_scrolls_wherever_it_starts() {
    let mut p = work();
    // On a folder, on a note and on a card, which a mouse would take along.
    pull(&mut p, (200.0, 640.0), (200.0, 340.0), 10, true);
    assert_eq!(p.rt.scroll_offset_f64("home"), Some((0.0, 300.0)));
    p.rt.update(|s, _| s.go(Scope::All));
    p.wait(0.7);
    pull(&mut p, (200.0, 640.0), (200.0, 340.0), 10, true);
    assert_eq!(p.rt.scroll_offset_f64("list-scroll"), Some((0.0, 300.0)));
    assert!(p.rt.state.hand.is_none());
    // A sideways one doesn't either.
    pull(&mut p, (300.0, 400.0), (100.0, 400.0), 10, true);
    assert_eq!((here(&p), p.rt.state.hand.is_none()), (Stop::List(Scope::All), true));
}

#[test]
fn a_canvas_with_fingers() {
    use common::drawn::{self, key, looks, part, rest, things};
    let mut p = work();
    p.rt.state.saver.set_waker(std::sync::Arc::new(|| {}));
    drawn::shows(&mut p, 900);
    p.wait(0.6);
    // One finger on nothing moves the page.
    let cam = looks(&p).cam;
    pull(&mut p, (200.0, 640.0), (240.0, 560.0), 10, true);
    let now = looks(&p).cam;
    assert!((now.x - cam.x - 40.0).abs() < 1.0 && (now.y - cam.y + 80.0).abs() < 1.0, "{} {}", now.x - cam.x, now.y - cam.y);
    // Two make it larger, and nothing on it moves.
    let before = things(&p);
    let t = p.rt.clock();
    p.rt.touch(1, TouchPhase::Started, 180.0, 300.0, t);
    p.rt.touch(2, TouchPhase::Started, 220.0, 300.0, t);
    p.frames(1);
    for i in 1..=10 {
        let t = p.rt.clock();
        p.rt.touch(1, TouchPhase::Moved, 180.0 - i as f32 * 5.0, 300.0, t);
        p.rt.touch(2, TouchPhase::Moved, 220.0 + i as f32 * 5.0, 300.0, t);
        p.frames(1);
    }
    let t = p.rt.clock();
    p.rt.touch(1, TouchPhase::Ended, 130.0, 300.0, t);
    p.rt.touch(2, TouchPhase::Ended, 270.0, 300.0, t);
    p.wait(0.5);
    rest(&mut p);
    assert!(looks(&p).cam.z > now.z * 1.8, "{} from {}", looks(&p).cam.z, now.z);
    assert!(things(&p) == before);
    // A press selects a card. Its bar is on screen, whole, and large enough.
    let id = 5;
    let q = drawn::mid(&p, id);
    p.rt.wheel_event(rune::WheelEvent::new(195.0 - q.0, 380.0 - q.1).precise(true).at(200.0, 400.0));
    p.wait(0.4);
    let (x, y) = drawn::mid(&p, id);
    touch(&mut p, x, y);
    rest(&mut p);
    assert_eq!(looks(&p).sel, [id]);
    let bar = rect(&p, "plug-over");
    assert!(bar[0] >= 0.0 && bar[0] + bar[2] <= 390.0, "{bar:?}");
    for key in [part("link"), part("double"), "cv-comment".into(), part("remove")] {
        let r = rect(&p, &key);
        assert!(r[2] >= 44.0 && r[3] >= 44.0 && r[0] >= bar[0] && r[0] + r[2] <= bar[0] + bar[2] && r[1] + r[3] <= bar[1] + bar[3], "{key} {r:?} in {bar:?}");
    }
    // They are in one line, and the colors open in their place.
    assert!(bar[3] < 60.0, "{bar:?}");
    tap(&mut p, &part("hues"));
    rest(&mut p);
    let bar = rect(&p, "plug-over");
    for h in ["yellow", "green", "red", "violet", "grey", "blue"] {
        let r = rect(&p, &part(&format!("hue {h}")));
        assert!(r[2] >= 44.0 && r[3] >= 44.0 && r[0] >= bar[0] && r[0] + r[2] <= bar[0] + bar[2] && bar[3] < 60.0, "{h} {r:?} in {bar:?}");
    }
    tap(&mut p, &part("hue green"));
    rest(&mut p);
    assert!(matches!(drawn::what(&p, id), sandstone::apps::canvas::What::Card { hue: sandstone::apps::canvas::Hue::Green, .. }));
    assert!(p.rt.find(&part("hues")).is_some() && p.rt.find(&part("hue red")).is_none());
    // The tools are all there, none of them cut off, and a finger can hit them.
    let tools = rect(&p, "plug-tools");
    assert!(tools[0] >= 0.0 && tools[0] + tools[2] <= 390.0, "{tools:?}");
    for k in ["tool pen", "tool shape", "tool card", "tool note", "tool picture", "tool area", "undo", "stage page fit"] {
        let r = rect(&p, &part(k));
        assert!(r[2] >= 43.5 && r[3] >= 44.0 && r[0] >= tools[0] && r[0] + r[2] <= tools[0] + tools[2], "{k} {r:?} in {tools:?}");
    }
    // A finger takes it along.
    let was = drawn::place(&p, id);
    pull(&mut p, (x, y), (x + 60.0, y + 40.0), 10, true);
    rest(&mut p);
    let is = drawn::place(&p, id);
    assert!(is[0] > was[0] + 5.0 && is[1] > was[1] + 5.0, "{was:?} {is:?}");
    let n = things(&p).len();
    tap(&mut p, &part("double"));
    rest(&mut p);
    assert_eq!(things(&p).len(), n + 1);
    assert!(drawn::on_screen(&p, &key(id)));
    // And from the edge of the screen it goes back, wherever the page is.
    pull(&mut p, (6.0, 200.0), (220.0, 200.0), 12, true);
    assert_eq!(here(&p), Stop::Home);
}

#[test]
fn shortcuts_can_be_read_on_a_small_screen() {
    let mut p = work();
    p.rt.update(|s, tx| sandstone::shortcuts::open_at(s, sandstone::shortcuts::Tab::Vim, tx));
    p.wait(0.6);
    let of = |p: &Page, key: &str| p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key}")).rect;
    let (places, list, close) = (of(&p, "keys-tabs"), of(&p, "keys-list"), of(&p, "window-close"));
    assert!(list[2] > 340.0, "the list is as wide as the window: {list:?}");
    assert!(places[1] + places[3] <= list[1] + 1.0, "below the places");
    assert!(close[1] + close[3] <= places[1], "nothing under the button that closes it");
    tap(&mut p, "keys-Notes");
    let says = |words: &str| p.rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains(words)));
    assert!(says("Pin or unpin") && !says("Sentence forward, back"));
    tap(&mut p, "window-close");
    assert!(p.rt.state.over.is_none());
}

#[test]
fn a_folder_shows_its_calendar_and_back() {
    let mut p = work();
    p.rt.update(|s, _| s.go(Scope::Folder(2)));
    p.wait(1.0);
    tap(&mut p, "as-month");
    p.wait(1.0);
    let s = &p.rt.state;
    assert_eq!((here(&p), s.page_folder()), (Stop::App(sandstone::apps::Page::One(Id::Calendar)), Some(2)));
    // It says which one, and has a way to all of them.
    tap(&mut p, "all-folders");
    assert!(p.rt.state.page_folder().is_none());
    tap(&mut p, "back");
    p.wait(1.0);
    assert_eq!(here(&p), Stop::List(Scope::Folder(2)));
}

#[test]
fn a_page_without_a_note_says_so_and_leads_on() {
    let mut p = work();
    p.rt.update(|s, _| { let id = s.notes[0].id; s.open_note(id) });
    p.wait(0.8);
    p.rt.update(|s, _| s.open = None);
    p.wait(0.3);
    assert!(p.rt.elements().iter().any(|e| e.text.as_deref() == Some("No note is open")));
    tap(&mut p, "nothing-new");
    assert!(p.rt.state.open.as_ref().is_some_and(|h| h.title.is_empty()));
}

/// The board on a phone with one of its cards open over it.
fn over_a_board() -> (Page, u64) {
    let mut p = work();
    p.rt.update(|s, tx| { s.add_app(Id::Kanban); s.visit(sandstone::apps::Page::One(Id::Kanban), tx) });
    p.wait(1.0);
    let id = p.rt.state.notes.iter().find(|h| h.title == "Fire strategy").unwrap().id;
    p.rt.update(move |s, tx| s.look_into(id, tx));
    p.wait(1.0);
    (p, id)
}

fn is_over(p: &Page) -> bool {
    let board = here(p) == Stop::App(sandstone::apps::Page::One(Id::Kanban));
    assert!(board, "{:?}", here(p));
    p.rt.state.peek.is_some()
}

#[test]
fn a_card_slides_up_over_its_board() {
    let (mut p, id) = over_a_board();
    assert!(is_over(&p) && name(&p) == "Fire strategy");
    let r = rect(&p, "peek");
    assert!(r[0] == 0.0 && r[2] == SIZE.0 && r[1] > 59.0 + 20.0 && (r[1] + r[3] - SIZE.1).abs() < 1.0, "{r:?}");
    // Each way to close it: the button, the page behind it, the way back of the phone, and a finger from the edge.
    for way in 0..4 {
        match way {
            0 => tap(&mut p, "peek-close"),
            1 => touch(&mut p, 200.0, 74.0),
            2 => {
                p.rt.back_gesture(BackGestureEvent::Started { touch_y: 300.0, edge: BackSwipeEdge::Left });
                assert!(p.rt.back_gesture(BackGestureEvent::Committed));
                p.wait(0.6);
            }
            _ => pull(&mut p, (6.0, 500.0), (260.0, 500.0), 12, false),
        }
        assert!(!is_over(&p) && p.rt.state.open.is_none(), "way {way}");
        p.rt.update(move |s, tx| s.look_into(id, tx));
        p.wait(1.0);
        assert!(is_over(&p), "after way {way}");
    }
}

#[test]
fn pulling_its_top_down_closes_it() {
    let (mut p, _) = over_a_board();
    let r = rect(&p, "peek");
    let top = (r[2] / 2.0, r[1] + 8.0);
    pull(&mut p, top, (top.0, top.1 + 60.0), 12, true);
    assert!(is_over(&p) && rect(&p, "peek") == r, "a little is not enough");
    // It begins on a button and is still a pull.
    let more = p.rt.find("more").unwrap();
    pull(&mut p, more, (more.0, more.1 + 260.0), 16, true);
    assert!(!is_over(&p) && p.rt.state.menu.is_none());
}

#[test]
fn what_is_written_in_it_stays_and_open_note_fills_the_screen() {
    let (mut p, id) = over_a_board();
    assert!(p.rt.find("tool-tasks").is_none(), "nobody writes yet");
    let line = p.rt.state.doc.blocks()[1].id;
    p.rt.update(move |s, tx| { s.doc.caret(line, 0); s.left = false; tx.focus(sandstone::editor::field_key(line), false) });
    p.frames(3);
    assert!(p.rt.find("tool-tasks").is_some());
    p.typed("Two stairs. ");
    p.wait(0.5);
    tap(&mut p, "peek-whole");
    p.wait(0.5);
    assert!(p.rt.state.peek.is_none() && here(&p) == Stop::Note(id) && p.body().iter().any(|l| l.contains("Two stairs. ")), "{:?}", p.body());
    tap(&mut p, "back");
    p.wait(0.6);
    assert!(!is_over(&p));
    p.rt.update(move |s, tx| s.look_into(id, tx));
    p.wait(1.0);
    assert!(p.body().iter().any(|l| l.contains("Two stairs. ")));
}

/// The key is 39 characters with its dashes, more than one line on a phone. All of it is seen, and Return goes on.
#[test]
fn all_of_the_recovery_key_is_seen() {
    const KEY: &str = "YPRK-2TBG-ANS9-JAF7-QGBD-5SKB-CJ0A-S0B";
    let mut app = sample::app();
    sample::SCENES.iter().find(|x| x.0 == "light-recovery-type").unwrap().1(&mut app);
    if let Some(sandstone::over::Over::Safe(w)) = &mut app.over { (w.edit, w.wrong) = (rune::TextEdit::new(""), None) }
    app.phone.set(true);
    let mut p = phone(app);
    tap(&mut p, "safe-field");
    p.typed("YPRK").frames(2);
    let tall = |p: &Page| p.rt.elements().iter().find(|e| e.key.as_deref() == Some("safe-field")).map(|e| e.rect[3]).unwrap();
    let before = tall(&p);
    p.typed(&KEY[4..]).frames(2);
    assert_eq!(tall(&p), before, "nothing moves while it is typed");
    p.key(Key::Enter).frames(3);
    let Some(sandstone::over::Over::Safe(w)) = &p.rt.state.over else { panic!("it stays open") };
    assert_eq!((w.edit.text.as_str(), w.wrong.as_deref()), (KEY, Some("One character is missing")));
    // In one line it would be wider than the field.
    let wide = p.rt.elements().iter().find(|e| e.key.as_deref() == Some("safe-field")).map(|e| e.rect[2]).unwrap();
    assert!(wide < 39.0 * 8.0 && before >= 2.0 * 18.0, "{wide} wide and {before} tall");
}

/// However long a window is, the button it is for is on the screen of a small phone from the beginning, and nothing is behind it.
#[test]
fn the_button_a_window_is_for_is_always_there() {
    for (scene, key) in [("light-starter", "start-go"), ("light-plug-offer", "plug-add"), ("light-plug-settings", "plug-done"), ("light-key-made", "key-done"), ("light-key", "key-make")] {
        let mut app = sample::app();
        sample::SCENES.iter().find(|x| x.0 == scene).unwrap().1(&mut app);
        app.phone.set(true);
        let mut p = phone(app);
        p.rt.set_safe_area([0.0; 4]);
        p.rt.set_viewport((360.0, 640.0), 1.0);
        p.wait(0.5);
        let at = |key: &str| p.rt.elements().iter().find(|e| e.key.as_deref() == Some(key)).map(|e| e.rect).unwrap_or_else(|| panic!("{scene} has {key}"));
        let (go, last) = (at(key), at("window-scroll"));
        assert!(go[1] + go[3] <= 640.0 - 13.0, "{scene}: it ends at {}", go[1] + go[3]);
        assert!(last[1] + last[3] <= go[1] + 0.5, "{scene}: something is behind it, {last:?} and {go:?}");
    }
}

#[test]
fn a_new_space_says_what_to_begin_with_on_a_phone() {
    let mut app = sample::app();
    sample::SCENES.iter().find(|x| x.0 == "light-space-empty").unwrap().1(&mut app);
    let mut p = phone(app);
    p.rt.update(|s, tx| { s.visit(sandstone::apps::Page::Notes, tx); s.go(Scope::All) });
    p.wait(0.8);
    for k in ["begin-note", "begin-project", "begin-import"] {
        let r = rect(&p, k);
        assert!(r[2] > 300.0 && r[3] >= 44.0 && r[0] >= 0.0 && r[0] + r[2] <= SIZE.0, "{k} {r:?}");
    }
    tap(&mut p, "begin-project");
    p.wait(0.5);
    p.typed("Summer party");
    tap(&mut p, "make");
    p.wait(1.0);
    assert!(p.rt.state.folders.iter().any(|f| f.name == "Summer party" && f.project.is_some()));
}
