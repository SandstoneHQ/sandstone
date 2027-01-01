//! A week in Calendar, with its hours: what stands where, how it is dragged, pulled and added, and the list of a phone.
mod common;

use common::*;
use rune::Key;
use sandstone::app::App;
use sandstone::popup::Menu;
use sandstone::sample;
use sandstone::store::Head;
use sandstone::times::Times;
use sandstone::when::{self, Date};

const HOUR: f32 = 48.0;

fn settle(p: &mut Page) {
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
    // The page hears of changes at most every 0.7 seconds.
    p.wait(1.0);
    p.frames(3);
}

/// Calendar with only these: a name, how many days after Monday, the minute, and how long.
fn with(all: &[(&str, i64, Option<u16>, u32)]) -> Page {
    let mut p = Page::new(sample::work());
    p.rt = sized(sample::work(), (1440.0, 900.0));
    p.calm = true;
    p.rt.update(|s, _| {
        let old: Vec<u64> = s.notes.iter().filter(|h| h.date.is_some()).map(|h| h.id).collect();
        for id in old { s.set_date(id, None) }
    });
    let first = monday(&p);
    for (i, (name, day, minute, long)) in all.iter().enumerate() {
        let head = Head { id: 9000 + i as u64, title: (*name).into(), created: 1, edited: 1, date: Some(Date { day: first + day, minute: *minute }), times: Times { long: *long, ..Times::default() }, ..Head::default() };
        p.rt.update(move |s, _| s.notes.push(head));
    }
    p.frames(3);
    p.click("side-calendar");
    settle(&mut p);
    p.click("plug-calendar.sandstone-page:week");
    settle(&mut p);
    p
}

fn today(p: &Page) -> i64 { when::today(p.rt.state.offset) }

fn monday(p: &Page) -> i64 { today(p) - when::weekday(today(p)) as i64 }

fn rect(p: &Page, key: &str) -> [f32; 4] {
    p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("{key} is not on screen")).rect
}

fn there(p: &Page, key: &str) -> bool { p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting) }

fn head(p: &Page, name: &str) -> Head { p.rt.state.notes.iter().find(|h| h.title == name).unwrap_or_else(|| panic!("no {name}")).clone() }

/// All that can be read.
fn says(p: &Page) -> String { p.rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text.map(|t| t.to_string())).collect::<Vec<_>>().join("\n") }

fn toast(p: &Page) -> String { p.rt.state.toast.as_ref().map(|t| t.words.clone()).unwrap_or_default() }

/// Where a minute of a day is on the screen.
fn at(p: &Page, day: i64, minute: f32) -> (f32, f32) {
    let r = rect(p, &format!("hours{day}"));
    (r[0] + r[2] / 2.0, r[1] + minute * HOUR / 60.0)
}

fn drag(p: &mut Page, a: (f32, f32), b: (f32, f32)) {
    p.rt.pointer_move(a.0, a.1);
    p.rt.pointer_down(a.0, a.1);
    for i in 1..=10 {
        let k = i as f32 / 10.0;
        p.rt.pointer_move(a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k);
        p.frames(2);
    }
    p.rt.pointer_up(b.0, b.1);
    p.frames(3);
}

/// What the calendar drew before it heard of the new day came after, and put it back for a moment.
#[test]
fn what_is_moved_never_goes_back_to_its_old_day() {
    let mut p = with(&[("Dentist", 1, Some(600), 0)]);
    let (id, first) = (head(&p, "Dentist").id, monday(&p));
    // No frame waits for the calendar here, as on a computer.
    p.calm = false;
    // One with a length looks at its own day. Again and again, so that it happens at every moment of the work.
    for turn in 0..80u64 {
        let to = first + if turn % 2 == 0 { 3 } else { 1 };
        let day = rect(&p, &format!("hours{to}"));
        let lies = |p: &Page| (day[0]..day[0] + day[2]).contains(&rect(p, &format!("n{id:x}"))[0]);
        p.rt.update(|s, tx| for _ in 0..3 { sandstone::plug::tell(s, "calendar.sandstone", None, "changed", &[], tx.clock()) });
        // What it asks for is answered between two frames.
        for _ in 0..1 + turn % 4 { p.frames(1); std::thread::sleep(std::time::Duration::from_micros(turn * 20)) }
        p.rt.update(move |s, _| { s.set_date(id, Some(Date { day: to, minute: Some(600) })); });
        for i in 0..2000 {
            p.frames(1);
            assert!(lies(&p), "on its old day again in turn {turn}, after {i}");
            if i > 2 && !p.rt.state.plugs.busy() { break }
            std::thread::sleep(std::time::Duration::from_micros(300));
        }
    }
}

#[test]
fn it_opens_at_the_hours_that_count() {
    let mut p = with(&[("Swim", 1, Some(360), 45), ("Party", 2, Some(1260), 300)]);
    let top = rect(&p, "app-scroll")[1];
    // Before the first thing, and not at midnight, where the party ends.
    let (_, y) = at(&p, monday(&p), 360.0);
    assert!((0.0..60.0).contains(&(y - top)), "{y} {top}");
    // Another week stays at the hours that somebody looked at.
    p.click("plug-calendar.sandstone-page:next");
    settle(&mut p);
    let first = monday(&p) + 7;
    assert!((0.0..60.0).contains(&(at(&p, first, 360.0).1 - top)));
    assert_eq!(p.rt.state.plugs.get("calendar.sandstone").is_some(), true);
    // Without anything early it is the morning.
    let p = with(&[("Dentist", 1, Some(660), 45)]);
    assert!((0.0..60.0).contains(&(at(&p, monday(&p), 480.0).1 - rect(&p, "app-scroll")[1])));
}

#[test]
fn things_are_as_tall_as_they_are_long_and_beside_each_other() {
    let p = with(&[("Long", 0, Some(600), 180), ("Short", 0, Some(630), 60), ("After", 0, Some(700), 60), ("Alone", 0, Some(840), 60), ("Trip", 1, None, 2 * 1440), ("Night", 4, Some(1320), 240)]);
    let first = monday(&p);
    let k = |p: &Page, name: &str| rect(p, &format!("n{:x}", head(p, name).id));
    let (long, short, after, alone) = (k(&p, "Long"), k(&p, "Short"), k(&p, "After"), k(&p, "Alone"));
    assert!((long[3] - 3.0 * HOUR).abs() < 4.0 && (alone[3] - HOUR).abs() < 4.0, "{long:?} {alone:?}");
    // The one after the short one has its place, and nothing lies on anything.
    assert!(long[0] + long[2] <= short[0] && (short[0] - after[0]).abs() < 1.0 && short[1] + short[3] <= after[1]);
    assert!(alone[2] > 2.0 * long[2] - 4.0 && (alone[1] - at(&p, first, 840.0).1).abs() < 3.0);
    // What goes on for days is over the hours, on each of them.
    let (top, trip) = (rect(&p, "app-scroll")[1], k(&p, "Trip"));
    assert!(trip[1] + trip[3] <= top);
    // Past midnight it is there on both days.
    let night = head(&p, "Night").id;
    let (a, b) = (rect(&p, &format!("n{night:x}")), rect(&p, &format!("n{night:x}-{}", first + 5)));
    assert!((a[3] - 2.0 * HOUR).abs() < 4.0 && (b[3] - 2.0 * HOUR).abs() < 4.0 && (b[1] - at(&p, first + 5, 0.0).1).abs() < 3.0, "{a:?} {b:?}");
}

#[test]
fn an_event_goes_to_another_hour_and_back() {
    let mut p = with(&[("Review", 1, Some(600), 90), ("Lunch", 1, Some(780), 60)]);
    let first = monday(&p);
    let id = head(&p, "Review").id;
    // Taken in its middle it stays under the pointer as it was.
    let (from, to) = (at(&p, first + 1, 640.0), at(&p, first + 3, 640.0 + 125.0));
    p.rt.pointer_move(from.0, from.1);
    p.rt.pointer_down(from.0, from.1);
    for i in 1..=10 {
        let k = i as f32 / 10.0;
        p.rt.pointer_move(from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k);
        p.frames(2);
    }
    // It says where it would go.
    assert!(there(&p, "to-hours") && says(&p).contains("12:00 to 13:30"), "{}", says(&p));
    p.rt.pointer_up(to.0, to.1);
    p.frames(3);
    let date = |p: &Page| { let h = p.rt.state.note(id).unwrap(); (h.date.unwrap().day - first, h.date.unwrap().minute, h.times.long) };
    assert_eq!(date(&p), (3, Some(720), 90));
    assert!(toast(&p).ends_with("12:00"), "{}", toast(&p));
    p.click("undo");
    assert_eq!(date(&p), (1, Some(600), 90));
    settle(&mut p);
    // Over the hours it has none, and what is left of a day is gone.
    let (from, over) = (at(&p, first + 1, 640.0), rect(&p, &format!("cell{}", first + 2)));
    drag(&mut p, from, (over[0] + 40.0, over[1] + over[3] / 2.0));
    assert_eq!(date(&p), (2, None, 0));
    settle(&mut p);
    // And from there it goes to an hour again.
    let k = rect(&p, &format!("n{id:x}"));
    let to = at(&p, first, 660.0);
    drag(&mut p, (k[0] + 30.0, k[1] + 11.0), (to.0, to.1 + 11.0));
    // On the way there the page may have moved under the pointer, and what counts is what is under it.
    let minute = ((to.1 - at(&p, first, 0.0).1) * 60.0 / HOUR / 15.0).round() as u16 * 15;
    assert_eq!(date(&p), (0, Some(minute), 0));
}

#[test]
fn the_lower_edge_makes_it_longer() {
    let mut p = with(&[("Review", 1, Some(600), 60), ("Party", 2, Some(1380), 120)]);
    let first = monday(&p);
    let (id, party) = (head(&p, "Review").id, head(&p, "Party").id);
    let long = |p: &Page, id: u64| p.rt.state.note(id).unwrap().times.long;
    let a = at(&p, first + 1, 660.0);
    drag(&mut p, (a.0, a.1 - 3.0), (a.0, a.1 - 3.0 + 1.25 * HOUR));
    assert_eq!(long(&p, id), 135);
    assert_eq!(toast(&p), "Now 10:00 to 12:15");
    p.click("undo");
    assert_eq!(long(&p, id), 60);
    settle(&mut p);
    // Never shorter than a quarter of an hour.
    drag(&mut p, (a.0, a.1 - 3.0), (a.0, a.1 - 3.0 - 3.0 * HOUR));
    assert_eq!(long(&p, id), 15);
    // What goes on past midnight is pulled on the day that it ends.
    p.rt.update(|_, tx| tx.scroll_to_instant("app-scroll", 0.0, 0.0));
    p.frames(3);
    let a = at(&p, first + 3, 60.0);
    drag(&mut p, (a.0, a.1 - 3.0), (a.0, a.1 - 3.0 + HOUR));
    assert_eq!(long(&p, party), 180);
}

#[test]
fn an_empty_hour_is_pressed_or_drawn_over() {
    let mut p = with(&[("Review", 1, Some(600), 60)]);
    let first = monday(&p);
    // A press is for an hour, from the half hour it is in.
    let a = at(&p, first + 2, 800.0);
    p.rt.pointer_move(a.0, a.1);
    p.rt.pointer_down(a.0, a.1);
    p.rt.pointer_up(a.0, a.1);
    p.frames(3);
    assert!(there(&p, "new-hours") && says(&p).contains("13:00 to 14:00"));
    p.typed("Lunch with Ana");
    p.key(Key::Enter);
    p.frames(3);
    let h = head(&p, "Lunch with Ana");
    assert_eq!((h.date, h.times.long), (Some(Date { day: first + 2, minute: Some(780) }), 60));
    settle(&mut p);
    // Drawn from below to above it is the same.
    let (a, b) = (at(&p, first + 4, 725.0), at(&p, first + 4, 600.0));
    drag(&mut p, a, b);
    assert!(says(&p).contains("10:00 to 12:00"), "{}", says(&p));
    p.typed("Interview");
    p.key(Key::Enter);
    p.frames(3);
    let h = head(&p, "Interview");
    assert_eq!((h.date, h.times.long), (Some(Date { day: first + 4, minute: Some(600) }), 120));
    settle(&mut p);
    // What the words say counts more.
    let a = at(&p, first + 3, 800.0);
    p.rt.pointer_move(a.0, a.1);
    p.rt.pointer_down(a.0, a.1);
    p.rt.pointer_up(a.0, a.1);
    p.frames(3);
    p.typed("Gym 18:00 to 19:30");
    p.key(Key::Enter);
    p.frames(3);
    let h = head(&p, "Gym");
    assert_eq!((h.date, h.times.long), (Some(Date { day: first + 3, minute: Some(1080) }), 90));
    // The name of a day adds something for all of it.
    p.click(&format!("day{}", first + 5));
    p.typed("Birthday");
    p.key(Key::Enter);
    p.frames(3);
    assert_eq!(head(&p, "Birthday").date, Some(Date { day: first + 5, minute: None }));
    // Escape leaves nothing behind.
    let n = p.rt.state.notes.len();
    let (a, b) = (at(&p, first, 600.0), at(&p, first, 700.0));
    drag(&mut p, a, b);
    p.key(Key::Escape);
    p.frames(3);
    assert!(!there(&p, "new-hours") && p.rt.state.notes.len() == n);
}

#[test]
fn a_task_without_a_date_goes_to_an_hour() {
    let mut p = with(&[]);
    let first = monday(&p);
    let k = p.rt.elements().into_iter().find_map(|e| e.key.as_deref().filter(|k| k.starts_with("un") && u64::from_str_radix(&k[2..], 16).is_ok()).map(str::to_owned)).expect("a task without a date");
    let id = u64::from_str_radix(&k[2..], 16).unwrap();
    let (r, to) = (rect(&p, &k), at(&p, first + 3, 840.0));
    drag(&mut p, (r[0] + 60.0, r[1] + 12.0), (to.0, to.1 + 11.0));
    settle(&mut p);
    let t = p.rt.state.apps.tasks.all.iter().find(|t| t.data.id == id).unwrap().note;
    let plan = sandstone::apps::tasks::plan_of(&p.rt.state, t, id).unwrap();
    assert_eq!((plan.day.map(i64::from), plan.minute), (Some(first + 3), Some(840)));
    assert!(!there(&p, &k) && (rect(&p, &format!("ct{id:x}"))[1] - at(&p, first + 3, 840.0).1).abs() < 3.0);
    assert!(toast(&p).ends_with("14:00"), "{}", toast(&p));
    p.click("undo");
    settle(&mut p);
    assert!(there(&p, &k) && !there(&p, &format!("ct{id:x}")));
}

#[test]
fn one_that_repeats_asks_which_of_them() {
    let mut p = with(&[("Standup", 0, Some(600), 30)]);
    let first = monday(&p);
    let id = head(&p, "Standup").id;
    p.rt.update(move |s, _| { s.place(id, |h| h.times.every = Some(sandstone::plan::Every::Days(1))); });
    settle(&mut p);
    let a = at(&p, first + 2, 630.0);
    drag(&mut p, (a.0, a.1 - 3.0), (a.0, a.1 - 3.0 + HOUR / 2.0));
    assert!(matches!(&p.rt.state.menu, Some(Menu::Times { .. })) && says(&p).contains("10:00 to 11:00"), "{}", says(&p));
    p.click("which2");
    assert_eq!((head(&p, "Standup").times.long, toast(&p).as_str()), (60, "All of them are now 10:00 to 11:00"));
    settle(&mut p);
    // One of them to another hour of its day.
    let (a, b) = (at(&p, first + 2, 620.0), at(&p, first + 2, 740.0));
    drag(&mut p, a, b);
    assert!(says(&p).contains("12:00"), "{}", says(&p));
    p.click("which0");
    settle(&mut p);
    let one = p.rt.state.notes.iter().find(|h| h.title == "Standup" && h.id != id).unwrap();
    assert_eq!((one.date, one.times.long), (Some(Date { day: first + 2, minute: Some(720) }), 60));
    assert!(p.rt.state.note(id).unwrap().times.skip.contains(&((first + 2) as i32)));
}

#[test]
fn on_a_phone_a_week_is_a_list() {
    let app: App = sample::work();
    app.phone.set(true);
    let mut p = Page::new(sample::app());
    p.rt = sized(app, (390.0, 844.0));
    p.rt.update(|s, _| sandstone::phone::begin(s));
    p.wait(0.8);
    p.calm = true;
    p.frames(3);
    let first = monday(&p);
    p.rt.update(move |s, _| for i in 0..210 {
        // So many that a Sunday fills a phone too, and can stand at the top.
        s.notes.push(Head { id: 9000 + i, title: format!("Visit {i}"), created: 1, edited: 1, date: Some(Date { day: first + i as i64 / 30, minute: Some(600) }), ..Head::default() });
    });
    p.rt.update(|s, tx| s.visit(sandstone::apps::Page::One(sandstone::apps::Id::Calendar), tx));
    settle(&mut p);
    p.click("plug-calendar.sandstone-page:week");
    settle(&mut p);
    let (first, now) = (monday(&p), today(&p));
    assert!(!there(&p, "hours") && there(&p, &format!("cell{first}")) && says(&p).contains("Today, "));
    // It begins with today.
    let y = rect(&p, &format!("cell{now}"))[1] - rect(&p, "app-scroll")[1];
    assert!(y.abs() < 6.0, "{y}");
    p.click(&format!("day{now}"));
    p.typed("Water the plants");
    p.key(Key::Enter);
    p.frames(3);
    assert_eq!(head(&p, "Water the plants").date, Some(Date { day: now, minute: None }));
    // A month is as it was, and a phone keeps for itself what it shows.
    p.click("plug-calendar.sandstone-page:month");
    settle(&mut p);
    assert!(there(&p, &format!("day{now}")) && !there(&p, &format!("cell{now}")));
}

#[test]
fn keys_turn_a_month_into_a_week_and_go_on() {
    let mut p = with(&[("Review", 1, Some(600), 60)]);
    let first = monday(&p);
    let week = |p: &Page, day: i64| there(p, &format!("hours{day}"));
    p.key(Key::Escape);
    p.typed("]");
    settle(&mut p);
    assert!(week(&p, first + 7));
    p.typed("[[");
    settle(&mut p);
    assert!(week(&p, first - 7));
    p.typed("t");
    settle(&mut p);
    assert!(week(&p, first));
    p.typed("m");
    settle(&mut p);
    assert!(!week(&p, first) && there(&p, &format!("cell{first}")));
    p.typed("w");
    settle(&mut p);
    assert!(week(&p, first));
}

#[test]
fn in_a_month_the_time_stands_before_the_name_on_full_and_empty_days() {
    // One thing on a day, two with a long name, and more than fit.
    let all = [("Dentist", 0, 541, 0), ("Structural survey of the old roof", 1, 542, 0), ("Tea", 1, 603, 0),
        ("One", 2, 544, 0), ("Two", 2, 605, 0), ("Three", 2, 666, 0), ("Four", 2, 727, 0), ("Five", 2, 788, 0), ("Six", 2, 849, 0), ("Seven", 2, 910, 0)];
    let mut p = with(&all.map(|(n, d, m, l)| (n, d, Some(m), l)));
    p.click("plug-calendar.sandstone-page:month");
    settle(&mut p);
    let text = |p: &Page, w: &str, near: Option<[f32; 4]>| p.rt.elements().into_iter().filter(|e| !e.exiting && e.text.as_ref().is_some_and(|t| t.to_string() == w)).map(|e| e.rect)
        .find(|r| near.is_none_or(|n| (r[1] - n[1]).abs() < 4.0 && r[0] >= n[0] + n[2] && r[0] < n[0] + n[2] + 12.0));
    let mut seen = 0;
    for (name, _, minute, _) in all {
        let Some(time) = text(&p, &when::clock(minute), None) else { continue };
        assert!(text(&p, name, Some(time)).is_some(), "{name} isn't right after its time");
        seen += 1;
    }
    // All of the first two days, and some of the full one.
    assert!(seen >= 5, "only {seen} have a time");

    // In a narrow day the words need the whole width, so there it is under them.
    p.rt.set_viewport((1000.0, 900.0), 1.0);
    settle(&mut p);
    let (time, name) = (text(&p, &when::clock(541), None).expect("the time"), text(&p, "Dentist", None).expect("the name"));
    assert!(time[1] > name[1] + 10.0 && (time[0] - name[0]).abs() < 4.0, "{time:?} {name:?}");
}
