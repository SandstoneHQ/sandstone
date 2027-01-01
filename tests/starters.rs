//! Starting a project from an old one.

mod common;

use common::*;
use rune::{Key, Mark, MarkRange};
use sandstone::app::App;
use sandstone::doc::{Changes, Data, Kind};
use sandstone::plan::{Every, Plan};
use sandstone::store::{Save, Sqlite};
use sandstone::{links, sample, starter, tables, when};

fn todo(words: &str, plan: &str) -> Data {
    Data::new(Kind::Todo { level: 0, done: false, plan: Plan::read(plan) }, words)
}

fn done(words: &str) -> Data {
    Data::new(Kind::Todo { level: 0, done: true, plan: Plan::read("x=1700000000,4") }, words)
}

/// A wedding that was some days ago: a brief that points at the menu, a menu with a table, and guests in a folder.
fn wedding() -> (Page, u64) {
    let mut p = Page::new(sample::app());
    let mut store = Sqlite::in_memory().unwrap();
    let t = p.rt.state.wall().day();
    let title = |s: &str| Data::new(Kind::Title, s);
    let mut menu = vec![title("Menu"), text("Fish")];
    menu.extend(tables::table(vec![vec![text("Course"), text("For")], vec![text("Soup"), text("80")]]));
    sample::fill(&mut store, vec![
        vec![title("Ana and Marko brief"), text("See the menu"), done("Book the band"), todo("Taste the cake", &format!("d={} t=600 w=7 g=4", t - 40)), todo("Weekly call", &format!("d={} r=w1.1", t - 60))],
        menu,
        vec![title("Seating"), todo("Send the invitations", &format!("d={}", t - 100))],
        vec![title("Elsewhere"), text("Not in it")],
        vec![title("The day"), text("At noon")],
    ]);
    p.rt = runtime(App::new(Box::new(store)));
    p.frames(3);
    p.rt.update(move |s, _| {
        let of = |s: &App, w: &str| s.notes.iter().find(|h| h.title == w).unwrap().id;
        let a = s.add_folder("Ana and Marko", None);
        let b = s.add_folder("Guests", Some(a));
        s.change_folder(a, |f| f.color = Some("#3b74d1".into()));
        for (n, f) in [("Ana and Marko brief", a), ("Menu", a), ("The day", a), ("Seating", b)] {
            let id = of(s, n);
            s.place(id, |h| { h.folder = Some(f); h.tags = vec!["wedding".into()]; });
        }
        let day = of(s, "The day");
        s.place(day, |h| h.date = Some(when::Date { day: i64::from(t - 10), minute: Some(720) }));
        let brief = of(s, "Ana and Marko brief");
        let last = s.columns(Some(a)).last().unwrap().id.clone();
        s.place(brief, |h| h.status = Some(last));
    });
    let id = folder(&p, "Ana and Marko");
    settle(&mut p);
    // The brief links to the menu, and to a note that isn't in the project.
    let (menu, other) = (id_of(&p, "Menu"), id_of(&p, "Elsewhere"));
    let brief = p.rt.state.notes.iter().find(|h| h.title == "Ana and Marko brief").unwrap().clone();
    let (mut d, at) = p.rt.state.saver.hand().load(brief.id).unwrap().swap_remove(1);
    d.marks = vec![MarkRange::new(0..3, Mark::Link(links::address(other))), MarkRange::new(8..12, Mark::Link(links::address(menu)))];
    p.rt.state.saver.save(Save { head: brief, changes: Changes { written: vec![(d, at)], removed: Vec::new() } });
    settle(&mut p);
    (p, id)
}

fn settle(p: &mut Page) {
    p.frames(3);
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
}

fn id_of(p: &Page, title: &str) -> u64 {
    p.rt.state.notes.iter().find(|h| h.title == title).unwrap_or_else(|| panic!("no note {title}")).id
}

fn blocks(p: &Page, id: u64) -> Vec<Data> {
    p.rt.state.saver.hand().load(id).unwrap().into_iter().map(|x| x.0).collect()
}

fn plan(d: &Data) -> (bool, Plan) {
    match d.kind { Kind::Todo { done, plan, .. } => (done, plan), _ => panic!("{d:?}") }
}

fn folder(p: &Page, name: &str) -> u64 {
    p.rt.state.folders.iter().find(|f| f.name == name).unwrap_or_else(|| panic!("no folder {name}")).id
}

/// The new one's notes, by the folder.
fn within(p: &Page, folder: u64) -> Vec<String> {
    let mut all: Vec<String> = p.rt.state.notes.iter().filter(|h| h.folder == Some(folder) && h.trashed.is_none()).map(|h| h.title.clone()).collect();
    all.sort();
    all
}

#[test]
fn a_new_one_is_as_the_old_one_was_before_anybody_began() {
    let (mut p, old) = wedding();
    let t = p.rt.state.wall().day();
    p.rt.update(move |s, tx| starter::open(s, old, tx));
    p.frames(3);
    p.typed("Eva and Luka");
    p.click("start-day");
    p.typed("in 200 days");
    p.frames(2);
    p.click("start-go");
    settle(&mut p);
    let new = folder(&p, "Eva and Luka");
    assert_eq!(within(&p, new), ["Eva and Luka brief", "Menu", "The day"]);
    let s = &p.rt.state;
    let f = s.folder(new).unwrap();
    assert_eq!(f.color.as_deref(), Some("#3b74d1"));
    let guests = s.folders.iter().find(|f| f.name == "Guests" && f.parent == Some(new)).unwrap().id;
    assert_eq!(within(&p, guests), ["Seating"]);
    // Days are as far from the last one as they were.
    let by = 200 + 10;
    let brief = s.notes.iter().find(|h| h.title == "Eva and Luka brief").unwrap().clone();
    let day = s.notes.iter().find(|h| h.title == "The day" && h.folder == Some(new)).unwrap();
    assert_eq!(day.date, Some(when::Date { day: i64::from(t + 200), minute: Some(720) }));
    assert_eq!((brief.tags.clone(), s.column(&brief).map(|c| c.id.clone())), (vec!["wedding".to_owned()], Some(s.columns(Some(new))[0].id.clone())));
    let b = blocks(&p, brief.id);
    assert_eq!(b[0].text, "Eva and Luka brief");
    assert_eq!(plan(&b[2]), (false, Plan::NONE), "nobody has booked the band");
    let (_, cake) = plan(&b[3]);
    assert_eq!((cake.day, cake.minute, cake.people().count(), cake.by), (Some(t - 40 + by), Some(600), 0, 0));
    let (_, call) = plan(&b[4]);
    assert_eq!(call.every, Some(Every::Weeks(1, 1)));
    assert!(call.day.is_some_and(|d| when::weekday(i64::from(d)) == 0 && d >= t - 60 + by && d < t - 60 + by + 7), "a Monday again");
    // A link to something in it leads to the copy, and one to something else stays.
    let to: Vec<_> = b[1].marks.iter().filter_map(|m| match &m.mark { Mark::Link(a) => links::note(a), _ => None }).collect();
    let menu = p.rt.state.notes.iter().find(|h| h.title == "Menu" && h.folder == Some(new)).unwrap().id;
    assert_eq!(to, [id_of(&p, "Elsewhere"), menu]);
    let table = blocks(&p, menu);
    assert_eq!(table.iter().filter(|d| matches!(d.kind, Kind::Cell(_))).count(), 4);
    // The old one is as it was, and nothing is in both.
    assert_eq!(within(&p, old), ["Ana and Marko brief", "Menu", "The day"]);
    let was = blocks(&p, id_of(&p, "Ana and Marko brief"));
    assert!(plan(&was[2]).0 && was.iter().all(|a| b.iter().all(|c| a.id != c.id)));
}

#[test]
fn parts_can_stay_behind_and_undo_takes_all_of_it_back() {
    let (mut p, old) = wedding();
    let n = p.rt.state.notes.len();
    p.rt.update(move |s, tx| starter::open(s, old, tx));
    p.frames(3);
    // The brief, the day and the menu, then the folder with the seating.
    p.click("part3");
    p.click("part1");
    p.click("start-go");
    settle(&mut p);
    let new = folder(&p, "Ana and Marko 2");
    assert_eq!(within(&p, new).len(), 2);
    assert!(p.rt.state.folders.iter().all(|f| f.parent != Some(new)), "a folder that stays takes its notes with it");
    // Without a last day nothing has one.
    let all: Vec<_> = p.rt.state.notes.iter().filter(|h| h.folder == Some(new)).cloned().collect();
    for h in &all {
        assert_eq!(h.date, None);
        for d in blocks(&p, h.id) {
            if let Kind::Todo { plan, .. } = d.kind { assert!(plan.every.is_some() || plan.day.is_none()) }
        }
    }
    p.click("undo");
    settle(&mut p);
    assert!(p.rt.state.folders.iter().all(|f| f.name != "Ana and Marko 2"));
    assert_eq!(p.rt.state.notes.iter().filter(|h| h.trashed.is_none()).count(), n);
}

#[test]
fn choosing_one_in_a_folder_that_stays_brings_the_folder() {
    let (mut p, old) = wedding();
    p.rt.update(move |s, tx| starter::open(s, old, tx));
    p.frames(3);
    p.click("part3");
    p.click("part4");
    p.click("start-day");
    p.typed("no such day");
    p.frames(2);
    p.click("start-go");
    assert!(p.rt.state.over.is_some(), "a day it can't read isn't taken for none");
    p.click("start-day");
    p.ctrl('a');
    p.typed("in 5 days");
    p.key(Key::Enter);
    settle(&mut p);
    let new = folder(&p, "Ana and Marko 2");
    let t = p.rt.state.wall().day();
    assert!(p.rt.state.folders.iter().any(|f| f.parent == Some(new)));
    // There are only five days for what took a hundred. None of it is late, and it is in the same order.
    let of = |p: &Page, title: &str, i: usize| {
        let h = p.rt.state.notes.iter().find(|h| h.title == title && h.id != id_of_old(p, title, old)).unwrap();
        plan(&blocks(p, h.id)[i]).1.day.unwrap()
    };
    let (invite, cake) = (of(&p, "Seating", 1), of(&p, "Ana and Marko 2 brief", 3));
    assert!(t <= invite && invite < cake && cake < t + 5, "{invite} {cake} {t}");
}

fn id_of_old(p: &Page, title: &str, old: u64) -> u64 {
    let inside = |f: Option<u64>| f == Some(old) || f.and_then(|f| p.rt.state.folder(f)).is_some_and(|f| f.parent == Some(old));
    p.rt.state.notes.iter().find(|h| h.title == title && inside(h.folder)).map_or(0, |h| h.id)
}

#[test]
fn days_are_counted_back_from_the_last_one() {
    let go = |old: &[i32], last, to, today| { let m = starter::moved(old, last, to, today); old.iter().map(|d| m[d]).collect::<Vec<_>>() };
    assert_eq!(go(&[10, 50, 100], 100, 300, 200), [210, 250, 300]);
    assert_eq!(go(&[10, 20, 30, 100], 100, 250, 200), [200, 216, 233, 250], "what would be late is spread until what isn't");
    assert_eq!(go(&[10, 100], 100, 150, 200), [200, 200], "a last day that is over");
    assert!(go(&[], 0, 10, 5).is_empty());
}
