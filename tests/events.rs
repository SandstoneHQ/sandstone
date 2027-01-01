//! Events in Calendar: how long they go on, how they come back, and what happens to one of them or to all.
mod common;

use common::*;
use rune::Key;
use sandstone::app::App;
use sandstone::apps::calendar;
use sandstone::popup::Menu;
use sandstone::sample;
use sandstone::store::Head;
use sandstone::times::Remind;
use sandstone::when::{self, Date};

fn settle(p: &mut Page) {
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
    // The page hears of changes at most every 0.7 seconds.
    p.wait(1.0);
    p.frames(3);
}

/// Calendar with room for what is written.
fn open() -> Page {
    let mut p = Page::new(sample::work());
    p.rt = sized(sample::work(), (1440.0, 900.0));
    p.calm = true;
    p.rt.update(|s, _| {
        let all: Vec<u64> = s.notes.iter().filter(|h| h.date.is_some()).map(|h| h.id).collect();
        for id in all { s.set_date(id, None) }
    });
    p.frames(3);
    p.click("side-calendar");
    settle(&mut p);
    p
}

fn today(p: &Page) -> i64 { when::today(p.rt.state.offset) }

/// The first Monday of the month that is shown.
fn monday(p: &Page) -> i64 {
    let (y, m, _) = when::date(today(p));
    let first = when::day(y, m, 1).unwrap();
    (first..first + 7).find(|d| when::weekday(*d) == 0).unwrap()
}

fn head(p: &Page, title: &str) -> Head {
    p.rt.state.notes.iter().find(|h| h.title == title && h.trashed.is_none()).unwrap_or_else(|| panic!("no note {title}")).clone()
}

fn seen(p: &Page, key: &str) -> bool { p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting) }

fn rect(p: &Page, key: &str) -> [f32; 4] {
    p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("{key} is not on screen")).rect
}

fn write(p: &mut Page, day: i64, words: &str) {
    p.click(&format!("day{day}"));
    p.typed(words);
    p.key(Key::Enter);
    settle(p);
}

/// The days on which it is in the calendar, from the start of this month for so many days.
fn days(s: &App, title: &str, from: i64, n: i64) -> Vec<i64> {
    calendar::dated(s, None, &Default::default(), &(from..=from + n)).into_iter()
        .filter(|(_, all)| all.iter().any(|x| matches!(x, calendar::Item::Note(h, _) if h.title == title))).map(|x| x.0).collect()
}

fn drag(p: &mut Page, key: &str, day: i64) {
    let (a, b) = (rect(p, key), rect(p, &format!("cell{day}")));
    let (x, y) = (a[0] + 20.0, a[1] + a[3] / 2.0);
    p.rt.pointer_move(x, y);
    p.rt.pointer_down(x, y);
    p.frames(2);
    for i in 1..=8 {
        let k = i as f32 / 8.0;
        p.rt.pointer_move(x + (b[0] + 30.0 - x) * k, y + (b[1] + b[3] - 20.0 - y) * k);
        p.frames(1);
    }
    p.rt.pointer_up(b[0] + 30.0, b[1] + b[3] - 20.0);
    p.frames(3);
}

#[test]
fn an_event_is_written_with_its_end_and_how_it_repeats() {
    let mut p = open();
    let m = monday(&p);
    p.click(&format!("day{m}"));
    p.typed("Team meeting 10:00 to 11:30 every week");
    p.frames(2);
    let said = p.rt.elements().into_iter().filter_map(|e| e.text).find(|x| x.contains("10:00 to 11:30, every Monday"));
    assert!(said.is_some(), "it says what it understood before it is added");
    p.key(Key::Enter);
    settle(&mut p);
    let h = head(&p, "Team meeting");
    assert_eq!((h.date, h.times.long), (Some(Date { day: m, minute: Some(600) }), 90));
    assert_eq!(days(&p.rt.state, "Team meeting", m, 21), [m, m + 7, m + 14, m + 21]);
    assert!(seen(&p, &format!("n{:x}", h.id)) || seen(&p, &format!("n{:x}-{m}", h.id)), "the first is in the month");
    write(&mut p, m + 1, "Lisbon 3 days");
    let h = head(&p, "Lisbon");
    assert_eq!((h.date, h.times.long), (Some(Date { day: m + 1, minute: None }), 2 * 1440));
    assert_eq!(days(&p.rt.state, "Lisbon", m, 20), [m + 1, m + 2, m + 3]);
}

#[test]
fn one_time_of_an_event_is_moved_and_the_others_stay() {
    let mut p = open();
    let m = monday(&p);
    write(&mut p, m, "Stand-up 9:15 to 9:30 every week");
    let id = head(&p, "Stand-up").id;
    drag(&mut p, &format!("n{id:x}-{}", m + 7), m + 9);
    assert!(matches!(p.rt.state.menu, Some(Menu::Times { start, .. }) if start == m + 7), "it asks which of them are meant");
    p.click("which0");
    settle(&mut p);
    assert_eq!(days(&p.rt.state, "Stand-up", m, 21), [m, m + 9, m + 14, m + 21]);
    assert_eq!(p.rt.state.notes.iter().filter(|h| h.title == "Stand-up").count(), 2, "that one is a note of its own now");
    p.click("undo");
    settle(&mut p);
    assert_eq!(days(&p.rt.state, "Stand-up", m, 21), [m, m + 7, m + 14, m + 21]);
    // All of them.
    drag(&mut p, &format!("n{id:x}-{}", m + 7), m + 8);
    p.click("which2");
    settle(&mut p);
    assert_eq!(days(&p.rt.state, "Stand-up", m, 21), [m + 1, m + 8, m + 15]);
    p.click("undo");
    settle(&mut p);
    // And from one on.
    drag(&mut p, &format!("n{id:x}-{}", m + 14), m + 17);
    p.click("which1");
    settle(&mut p);
    assert_eq!(days(&p.rt.state, "Stand-up", m, 31), [m, m + 7, m + 17, m + 24, m + 31]);
}

#[test]
fn one_time_of_an_event_is_deleted_and_the_others_stay() {
    let mut p = open();
    let m = monday(&p);
    write(&mut p, m, "Stand-up 9:15 to 9:30 every week");
    let id = head(&p, "Stand-up").id;
    let delete = |p: &mut Page, day: i64, which: &str| {
        let r = rect(p, &format!("n{id:x}-{day}"));
        p.rt.secondary_down(r[0] + 10.0, r[1] + 8.0);
        p.rt.secondary_up(r[0] + 10.0, r[1] + 8.0);
        p.frames(3);
        p.click("m-trash");
        p.frames(3);
        p.click(which);
        settle(p);
    };
    delete(&mut p, m + 7, "which0");
    assert_eq!(days(&p.rt.state, "Stand-up", m, 21), [m, m + 14, m + 21]);
    p.click("undo");
    settle(&mut p);
    assert_eq!(days(&p.rt.state, "Stand-up", m, 21), [m, m + 7, m + 14, m + 21]);
    delete(&mut p, m + 14, "which1");
    assert_eq!(days(&p.rt.state, "Stand-up", m, 60), [m, m + 7]);
    p.click("undo");
    settle(&mut p);
    delete(&mut p, m + 7, "which2");
    assert!(p.rt.state.note(id).unwrap().trashed.is_some());
    p.click("undo");
    settle(&mut p);
    assert_eq!(days(&p.rt.state, "Stand-up", m, 14), [m, m + 7, m + 14]);
}

#[test]
fn what_goes_on_for_days_is_one_bar_and_is_taken_along() {
    let mut p = open();
    let m = monday(&p);
    write(&mut p, m, "Ferry 3 days");
    let id = head(&p, "Ferry").id;
    let r = rect(&p, &format!("name-n{id:x}"));
    let day = rect(&p, &format!("cell{m}"));
    assert!(r[2] > day[2] * 2.5, "its name has all three days, {} wide in a day of {}", r[2], day[2]);
    // One bar without a gap.
    let parts = [format!("n{id:x}"), format!("n{id:x}-{}", m + 1), format!("n{id:x}-{}", m + 2)].map(|k| rect(&p, &k));
    assert!(parts.windows(2).all(|x| (x[0][0] + x[0][2] - x[1][0]).abs() < 0.6), "{parts:?}");
    // Taken two days on, wherever it was held.
    drag(&mut p, &format!("n{id:x}"), m + 2);
    settle(&mut p);
    assert_eq!(days(&p.rt.state, "Ferry", m, 20), [m + 2, m + 3, m + 4]);
    p.click("undo");
    settle(&mut p);
    assert_eq!(days(&p.rt.state, "Ferry", m, 20), [m, m + 1, m + 2]);
}

#[test]
fn the_end_the_repeating_and_the_reminder_are_set_in_the_pop_up() {
    let mut p = open();
    let m = monday(&p);
    write(&mut p, m, "Yoga 18:00");
    let id = head(&p, "Yoga").id;
    p.click(&format!("n{id:x}"));
    p.frames(5);
    assert!(p.rt.state.peek.is_some() && !p.rt.state.notes_page(), "it opens over the calendar");
    p.rt.update(move |s, tx| sandstone::event::repeat(s, id, sandstone::popup::At::Key("date".into()), tx));
    p.frames(3);
    p.click("every2");
    p.frames(3);
    assert_eq!(p.rt.state.note(id).unwrap().times.every_words(m).as_deref(), Some("Every Monday"));
    // It says which day the first one is on, since any of them can be the one that was opened.
    let now = when::today(p.rt.state.offset);
    let since = format!("{} {}", if m >= now { "From" } else { "Since" }, when::day_words(m, now));
    assert!(p.rt.elements().iter().any(|e| e.text.as_deref() == Some(since.as_str())), "{since}");
    // Something that isn't in the list is written.
    p.click("every");
    p.typed("every 3 weeks");
    p.key(Key::Enter);
    p.frames(3);
    p.rt.update(move |s, tx| sandstone::event::bell(s, id, sandstone::popup::At::Key("date".into()), tx));
    p.frames(3);
    p.click("bell0");
    settle(&mut p);
    let h = p.rt.state.note(id).unwrap();
    assert_eq!(h.times.every.map(|e| e.words()).as_deref(), Some("Every 3 weeks on Monday"));
    assert_eq!(h.times.remind, Remind::Before(0));
}

#[test]
fn an_event_is_the_same_after_the_file_it_leaves_in() {
    let day = when::day(2027, 1, 4).unwrap();
    let every = sandstone::plan::read_every("every monday", day as i32);
    let was = sandstone::times::Times { long: 90, every, until: Some(day as i32 + 70), skip: vec![day as i32 + 7, day as i32 + 21], remind: Remind::Before(30) };
    let d = Date { day, minute: Some(600) };
    let mut now = sandstone::times::Times::default();
    for l in was.lines(d).lines() {
        let (k, v) = l.split_once(": ").unwrap();
        assert!(now.read_line(k, v, d, day), "{l}");
    }
    assert_eq!(now, was);
    // Over days, and with a reminder at the moment itself or none.
    for (long, remind) in [(3 * 1440, Remind::Never), (600, Remind::Before(0)), (25 * 60, Remind::Before(1440))] {
        let was = sandstone::times::Times { long, remind, ..Default::default() };
        let mut now = sandstone::times::Times::default();
        for l in was.lines(d).lines() { let (k, v) = l.split_once(": ").unwrap(); assert!(now.read_line(k, v, d, day), "{l}") }
        assert_eq!(now, was);
    }
}
