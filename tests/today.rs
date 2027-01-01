//! The page Today: what is late, what is on, what there is to do, what others did, and tomorrow.
mod common;

use common::*;
use rune::Key;
use sandstone::apps::{Id, Page as Shown};
use sandstone::doc::{Data, Kind};
use sandstone::plan::Plan;
use sandstone::sample;
use sandstone::store::{Given, Head};
use sandstone::times::Times;
use sandstone::when::{self, Date};

fn scene(name: &str) -> sandstone::app::App {
    let mut s = sample::app();
    sample::SCENES.iter().find(|x| x.0 == name).expect("there is one").1(&mut s);
    s
}

fn day(p: &Page) -> i64 { when::today(p.rt.state.offset) }

fn there(p: &Page, key: &str) -> bool { p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting) }

fn says(p: &Page) -> Vec<String> { p.rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text.map(|t| t.to_string())).collect() }

fn has(p: &Page, words: &str) -> bool { says(p).iter().any(|x| x == words) }

/// How far down some words are.
fn y(p: &Page, words: &str) -> f32 {
    p.rt.elements().into_iter().filter(|e| !e.exiting && e.path.contains("/app/")).find(|e| e.text.as_ref().is_some_and(|t| t.to_string() == words)).unwrap_or_else(|| panic!("no {words}: {:?}", says(p))).rect[1]
}

fn settle(p: &mut Page) {
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
    p.wait(0.3);
    p.frames(3);
}

/// An app with only these notes, each with its date and hour, how long it is, its status and whose it is, and with these tasks.
fn with(notes: &[(&str, i64, Option<u16>, u32, Option<&str>, &[i64])], tasks: &[(&str, Option<i64>, &[i64])]) -> Page {
    let mut p = Page::new(sample::app());
    p.rt = sized(sample::app(), (1200.0, 1100.0));
    p.calm = true;
    let day = day(&p);
    let (notes, tasks): (Vec<_>, Vec<_>) = (notes.iter().map(|n| (n.0.to_owned(), n.1, n.2, n.3, n.4.map(str::to_owned), n.5.to_vec())).collect(), tasks.iter().map(|t| (t.0.to_owned(), t.1, t.2.to_vec())).collect());
    p.rt.update(move |s, _| {
        let space = Some(sample::together(s));
        s.notes.clear();
        for (i, (name, on, minute, long, status, who)) in notes.into_iter().enumerate() {
            let people = who.iter().map(|w| Given { who: *w, by: 2, at: 1 }).collect();
            s.notes.push(Head { id: 9000 + i as u64, title: name, created: 1, edited: 1, space, date: Some(Date { day: day + on, minute }), status, people, times: Times { long, ..Times::default() }, ..Head::default() });
        }
        let head = Head { id: 8000, title: "Shopping".into(), created: 1, edited: 1, space, ..Head::default() };
        s.notes.push(head.clone());
        let all: Vec<Data> = std::iter::once(Data::new(Kind::Title, "Shopping")).chain(tasks.into_iter().map(|(words, on, who)| {
            let mut plan = Plan { day: on.map(|d| (day + d) as i32), ..Plan::NONE };
            who.iter().for_each(|w| { plan.give(*w, true); });
            Data::new(Kind::Todo { level: 0, done: false, plan }, words)
        })).collect();
        s.saver.save(sandstone::store::Save { head, changes: sandstone::doc::Changes { written: all.into_iter().enumerate().map(|(i, d)| (d, i as f64)).collect(), removed: Vec::new() } });
        s.relist();
    });
    p.frames(3);
    p.click("side-today");
    settle(&mut p);
    p
}

#[test]
fn everything_of_today_is_in_its_part() {
    let p = with(&[("Fair", -1, None, 2880, None, &[]), ("Lunch", 0, Some(780), 60, None, &[]), ("Offer", 0, None, 0, Some("todo"), &[]), ("Contract", -3, None, 0, Some("todo"), &[]), ("Finished", -3, None, 0, Some("done"), &[]), ("Dentist", 1, Some(510), 45, None, &[]), ("Later", 5, None, 0, None, &[])],
        &[("Buy milk", Some(0), &[]), ("Pay the rent", Some(-1), &[]), ("Pack", Some(1), &[]), ("Someday", None, &[])]);
    assert_eq!(p.rt.state.apps.page, Shown::Today);
    let (late, events, to_do, next) = (y(&p, "Late"), y(&p, "Events"), y(&p, "To do"), y(&p, "Tomorrow"));
    assert!(late < events && events < to_do && to_do < next);
    let part = |w: &str| { let at = y(&p, w); if at > next { 4 } else if at > to_do { 3 } else if at > events { 2 } else { 1 } };
    assert_eq!(["Contract", "Pay the rent", "Fair", "Lunch", "Offer", "Buy milk", "Dentist", "Pack"].map(part), [1, 1, 2, 2, 3, 3, 4, 4]);
    assert!(has(&p, "2 late, 2 events and 2 to do") && has(&p, "13:00 to 14:00") && has(&p, "1 task without a date"), "{:?}", says(&p));
    // A trip that began before isn't there again tomorrow, and neither is what is done or far away.
    assert_eq!(says(&p).iter().filter(|x| *x == "Fair").count(), 1);
    assert!(!has(&p, "Finished") && !has(&p, "Later") && !has(&p, "Someday"));
}

#[test]
fn what_is_for_somebody_else_is_not_there() {
    let p = with(&[("Theirs", 0, None, 0, Some("todo"), &[2]), ("Mine", 0, None, 0, Some("todo"), &[1])], &[("Their task", Some(0), &[2]), ("My task", Some(0), &[1, 2]), ("Their late task", Some(-2), &[3])]);
    assert!(has(&p, "Mine") && has(&p, "My task") && has(&p, "2 to do"), "{:?}", says(&p));
    assert!(!has(&p, "Theirs") && !has(&p, "Their task") && !has(&p, "Their late task") && !has(&p, "Late"));
}

#[test]
fn a_tick_stays_until_the_page_is_left() {
    let mut p = with(&[("Offer", 0, None, 0, Some("todo"), &[])], &[("Buy milk", Some(0), &[])]);
    let id = p.rt.state.apps.tasks.all.iter().find(|t| t.data.text == "Buy milk").unwrap().data.id;
    p.click(&format!("tick{id:x}"));
    p.click("done2328");
    settle(&mut p);
    assert!(has(&p, "Buy milk") && has(&p, "Offer"));
    assert!(p.rt.state.apps.tasks.all.iter().any(|t| t.data.id == id && matches!(t.data.kind, Kind::Todo { done: true, .. })));
    p.click("side-all");
    settle(&mut p);
    p.click("side-today");
    settle(&mut p);
    assert!(!has(&p, "Buy milk") && !has(&p, "Offer"), "{:?}", says(&p));
    assert!(says(&p).iter().any(|x| x.starts_with("Nothing planned for today")));
}

#[test]
fn what_is_added_here_is_for_today() {
    let mut p = with(&[], &[]);
    let day = day(&p);
    let plan = |p: &Page, words: &str| { let t = p.rt.state.apps.tasks.all.iter().find(|t| t.data.text == words).unwrap_or_else(|| panic!("no {words}")); let Kind::Todo { plan, .. } = t.data.kind else { panic!() }; plan };
    for (typed, words, on, minute) in [("Buy bread", "Buy bread", 0, None), ("Call Ana tomorrow", "Call Ana", 1, None)] {
        p.click("today-task");
        assert!(has(&p, "For today. You can write another day, a time or a name."));
        p.typed(typed);
        p.key(Key::Enter);
        settle(&mut p);
        let x = plan(&p, words);
        assert_eq!((x.day.map(i64::from), x.minute), (Some(day + on), minute));
    }
    assert!(y(&p, "Buy bread") < y(&p, "Tomorrow") && y(&p, "Call Ana") > y(&p, "Tomorrow"));
    p.click("today-event");
    p.typed("Lunch at 13:00");
    p.key(Key::Enter);
    settle(&mut p);
    let h = p.rt.state.notes.iter().find(|h| h.title == "Lunch").unwrap();
    assert_eq!(h.date, Some(Date { day, minute: Some(780) }));
    // It is looked at in a pop-up, and this page stays.
    let id = h.id;
    p.click(&format!("today-n{id:x}"));
    p.wait(0.5);
    assert!(p.rt.state.peek.is_some() && p.rt.state.apps.page == Shown::Today);
}

#[test]
fn the_note_of_today_is_begun_once() {
    let mut p = with(&[], &[]);
    let name = sandstone::today::note_name(day(&p));
    let before = sandstone::today::note_name(day(&p) - 1);
    let folder = p.rt.state.folders.iter().find(|f| f.space == p.rt.state.notes[0].space).unwrap().id;
    // The one from yesterday was moved to a folder, so this one begins there.
    let space = p.rt.state.notes[0].space;
    p.rt.update(move |s, _| { s.notes.push(Head { id: 7000, title: before, created: 1, edited: 1, space, folder: Some(folder), ..Head::default() }); s.relist() });
    p.click("today-note");
    settle(&mut p);
    let all = |p: &Page| p.rt.state.notes.iter().filter(|h| h.title == name).map(|h| (h.id, h.folder)).collect::<Vec<_>>();
    let one = all(&p);
    assert!(one.len() == 1 && one[0].1 == Some(folder), "{one:?}");
    assert_eq!(p.rt.state.open.as_ref().map(|h| h.id), Some(one[0].0));
    // It lies over the page, and closing it is enough to go back.
    assert!(p.rt.state.peek.is_some() && p.rt.state.apps.page == Shown::Today);
    p.typed("Slept well");
    p.click("peek-close");
    settle(&mut p);
    assert!(p.rt.state.peek.is_none() && p.rt.state.apps.page == Shown::Today);
    p.click("today-note");
    settle(&mut p);
    assert_eq!(all(&p).len(), 1);
    assert!(p.rt.state.doc.blocks().iter().any(|b| b.edit.text == "Slept well"));
}

#[test]
fn what_is_new_is_there_until_it_was_read() {
    let mut p = Page::new(sample::app());
    p.rt = sized(scene("light-today"), (1200.0, 1400.0));
    p.calm = true;
    settle(&mut p);
    assert!(there(&p, "new0") && has(&p, "New for you"));
    p.click("today-seen");
    settle(&mut p);
    assert!(!there(&p, "new0") && !has(&p, "New for you") && !sandstone::news::unread(&p.rt.state));
}

#[test]
fn the_keys_and_the_apps_that_are_there() {
    let mut p = with(&[], &[]);
    p.click("side-all");
    p.frames(2);
    p.key(Key::Escape);
    p.typed("gd");
    p.frames(3);
    assert_eq!(p.rt.state.apps.page, Shown::Today, "G D from anywhere");
    // Without an app there is no button for what it does.
    p.rt.update(|s, tx| s.drop_app(Id::Tasks, tx));
    p.frames(3);
    assert!(!there(&p, "today-task") && there(&p, "today-event"));
}
