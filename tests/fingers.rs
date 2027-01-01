//! Things carried with a finger: it rests on something, takes it, and lets it go somewhere else.

mod common;

use common::{Page, sized};
use rune::TouchPhase;
use sandstone::app::App;
use sandstone::apps::{self, Id, kanban};
use sandstone::doc::Kind;
use sandstone::library::Scope;
use sandstone::phone::{self, Stop};
use sandstone::{sample, when};

fn phone(app: App) -> Page {
    let mut p = Page::new(sample::app());
    p.rt = sized(app, (390.0, 844.0));
    p.rt.set_safe_area([59.0, 0.0, 34.0, 0.0]);
    p.rt.update(|s, _| phone::begin(s));
    p.wait(0.8);
    p
}

fn work() -> Page {
    let mut p = phone(sample::work());
    p.calm = true;
    settle(&mut p);
    p
}

fn settle(p: &mut Page) {
    p.rt.state.saver.settle(std::time::Duration::from_secs(60));
    p.frames(3);
}

fn moved(p: &mut Page, to: (f32, f32)) {
    let t = p.rt.clock();
    p.rt.touch(1, TouchPhase::Moved, to.0, to.1, t);
    p.frames(1);
}

/// Scrolls until it can be reached above the bar at the bottom.
fn reach(p: &mut Page, key: &str) {
    for _ in 0..12 {
        let y = mid(p, key).1;
        if y < 700.0 && y > 130.0 { return }
        scroll(p, (y - 420.0).clamp(-300.0, 300.0));
    }
}

/// Rests on something until it is in the hand.
fn take(p: &mut Page, key: &str) -> (f32, f32) {
    let r = rect(p, key);
    let at = (r[0] + (r[2] / 2.0).min(90.0), r[1] + r[3] / 2.0);
    let t = p.rt.clock();
    p.rt.touch(1, TouchPhase::Started, at.0, at.1, t);
    p.wait(0.5);
    assert!(p.rt.state.hand.as_ref().is_some_and(|h| h.still), "{key} is in the hand {r:?} {:?} {:?}", p.rt.state.hand, p.rt.state.toast.as_ref().map(|t| &t.words));
    at
}

fn carry(p: &mut Page, from: (f32, f32), to: (f32, f32)) {
    for i in 1..=12 {
        let k = i as f32 / 12.0;
        moved(p, (from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k));
    }
    p.frames(2);
}

fn scroll(p: &mut Page, by: f32) {
    let t = p.rt.clock();
    p.rt.touch(1, TouchPhase::Started, 370.0, 500.0, t);
    for i in 1..=8 { moved(p, (370.0, 500.0 - by * i as f32 / 8.0)) }
    for _ in 0..12 { moved(p, (370.0, 500.0 - by)) }
    let t = p.rt.clock();
    p.rt.touch(1, TouchPhase::Ended, 370.0, 500.0 - by, t);
    p.wait(0.4);
}

fn let_go(p: &mut Page, at: (f32, f32)) {
    let t = p.rt.clock();
    p.rt.touch(1, TouchPhase::Ended, at.0, at.1, t);
    p.wait(0.5);
    assert!(p.rt.state.hand.is_none());
}

fn drag(p: &mut Page, key: &str, to: (f32, f32)) {
    let from = take(p, key);
    carry(p, from, to);
    let_go(p, to);
}

fn tap(p: &mut Page, key: &str) {
    let (x, y) = p.rt.find(key).unwrap_or_else(|| panic!("{key} is not on screen"));
    let t = p.rt.clock();
    p.rt.touch(1, TouchPhase::Started, x, y, t);
    p.frames(3);
    let t = p.rt.clock();
    p.rt.touch(1, TouchPhase::Ended, x, y, t);
    p.wait(0.6);
}

fn rect(p: &Page, key: &str) -> [f32; 4] {
    p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("{key} is not on screen")).rect
}

fn mid(p: &Page, key: &str) -> (f32, f32) {
    let r = rect(p, key);
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

fn shown(p: &Page) -> Vec<String> {
    let s = &p.rt.state;
    s.tree(false).into_iter().map(|(id, d)| format!("{}{}", "  ".repeat(d), s.folder_name(Some(id)))).collect()
}

fn folder(p: &Page, name: &str) -> u64 {
    p.rt.state.folders.iter().find(|f| f.name == name).unwrap_or_else(|| panic!("no folder {name}")).id
}

fn row(p: &Page, name: &str) -> String {
    format!("folder{:x}", folder(p, name))
}

#[test]
fn a_folder_is_carried_into_another_and_between_others() {
    let mut p = phone(sample::app());
    let start = shown(&p);
    assert_eq!(start, ["Studio", "  Harbour Tower", "  Canal Houses", "Home", "Writing"]);
    let key = row(&p, "Writing");
    reach(&mut p, &key);
    let to = mid(&p, &row(&p, "Home"));
    drag(&mut p, &key, to);
    let home = folder(&p, "Home");
    assert_eq!(p.rt.state.folder(folder(&p, "Writing")).unwrap().parent, Some(home));
    assert_eq!(p.rt.state.trail.here(), Stop::Home, "letting go opens nothing");
    tap(&mut p, "undo");
    assert_eq!(p.rt.state.folder(folder(&p, "Writing")).unwrap().parent, None);
    // On the line between two, which shows while it is held there.
    let r = rect(&p, &row(&p, "Home"));
    let from = take(&mut p, &key);
    carry(&mut p, from, (from.0, r[1] + 2.0));
    assert!(p.rt.find("gap").is_some());
    let_go(&mut p, (from.0, r[1] + 2.0));
    assert_eq!(p.rt.state.folders.iter().filter(|f| f.parent.is_none()).map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Studio", "Writing", "Home"]);
}

#[test]
fn a_section_is_carried_with_its_folders() {
    let mut p = phone(sample::app());
    let home = folder(&p, "Home");
    p.rt.update(|s, tx| {
        let id = s.add_section("Clients", None);
        s.add_section("Mine", None);
        s.put_in_section(&[home], id, tx);
    });
    p.wait(0.4);
    let names = |p: &Page| p.rt.state.sections.iter().map(|x| x.name.clone()).collect::<Vec<_>>();
    let key = |p: &Page, n: &str| format!("section{:x}", p.rt.state.sections.iter().find(|x| x.name == n).unwrap().id);
    assert_eq!(names(&p), ["Clients", "Mine"]);
    let mine = key(&p, "Mine");
    reach(&mut p, &mine);
    let to = rect(&p, &key(&p, "Clients"));
    drag(&mut p, &mine, (100.0, to[1] + 4.0));
    assert_eq!(names(&p), ["Mine", "Clients"]);
    assert_eq!(p.rt.state.section_of(home), p.rt.state.sections.iter().find(|x| x.name == "Clients").map(|x| x.id), "its folders stay with it");
    // A folder goes from one to the other.
    let home_row = row(&p, "Home");
    reach(&mut p, &home_row);
    let to = mid(&p, &key(&p, "Mine"));
    drag(&mut p, &home_row, (to.0, to.1 + 14.0));
    assert_eq!(p.rt.state.section_of(home), p.rt.state.sections.iter().find(|x| x.name == "Mine").map(|x| x.id));
}

#[test]
fn letting_go_without_moving_opens_the_menu() {
    let mut p = phone(sample::app());
    for key in [row(&p, "Home"), "last1".to_owned()] {
        if p.rt.find(&key).is_none() { continue }
        reach(&mut p, &key);
        let at = take(&mut p, &key);
        let_go(&mut p, at);
        assert!(p.rt.state.menu.is_some(), "{key}");
        assert_eq!(p.rt.state.trail.here(), Stop::Home);
        p.rt.update(|s, tx| { phone::back(s, tx); });
        p.wait(0.5);
    }
}

#[test]
fn a_note_is_carried_to_a_folder_in_the_tray() {
    let mut p = phone(sample::app());
    tap(&mut p, "side-all");
    assert!(p.rt.find("tray").is_none());
    let was = p.rt.state.note(1).unwrap().folder;
    let writing = format!("drop-{}", row(&p, "Writing"));
    let from = take(&mut p, "n1");
    // The tray comes up when it moves, or already while it is held.
    carry(&mut p, from, (from.0 + 20.0, from.1 + 20.0));
    p.wait(0.5);
    let to = mid(&p, &writing);
    carry(&mut p, (from.0 + 20.0, from.1 + 20.0), to);
    assert_eq!(p.rt.state.drop_on, Some(Scope::Folder(folder(&p, "Writing"))));
    let_go(&mut p, to);
    assert_eq!(p.rt.state.note(1).unwrap().folder, Some(folder(&p, "Writing")));
    assert!(p.rt.find("tray").is_none(), "the tray goes");
    assert_eq!(p.rt.state.trail.here(), Stop::List(Scope::All));
    tap(&mut p, "undo");
    assert_eq!(p.rt.state.note(1).unwrap().folder, was);
    // Let go above the tray nothing happens.
    let from = take(&mut p, "n1");
    carry(&mut p, from, (200.0, 130.0));
    let_go(&mut p, (200.0, 130.0));
    assert_eq!((p.rt.state.note(1).unwrap().folder, p.rt.state.menu.is_some()), (was, false));
}

#[test]
fn several_notes_go_together() {
    let mut p = phone(sample::app());
    tap(&mut p, "side-all");
    let ids: Vec<u64> = p.rt.state.notes.iter().filter(|h| h.trashed.is_none()).take(3).map(|h| h.id).collect();
    p.rt.update(|s, _| (s.picks.notes, s.picks.list) = (ids.clone(), true));
    p.frames(3);
    let from = take(&mut p, &format!("n{:x}", ids[1]));
    assert_eq!(p.rt.state.hand.as_ref().unwrap().words, "3 notes");
    carry(&mut p, from, (from.0 + 20.0, from.1 + 20.0));
    p.wait(0.5);
    let to = mid(&p, &format!("drop-{}", row(&p, "Home")));
    carry(&mut p, (from.0 + 20.0, from.1 + 20.0), to);
    let_go(&mut p, to);
    let home = folder(&p, "Home");
    assert!(ids.iter().all(|id| p.rt.state.note(*id).unwrap().folder == Some(home)));
}

#[test]
fn the_library_scrolls_while_something_is_held_at_its_edge() {
    let mut p = phone(sample::app());
    for i in 0..30 {
        p.rt.update(|s, _| { s.add_folder(&format!("Folder {i:02}"), None); });
    }
    p.wait(0.5);
    let key = row(&p, "Studio");
    let from = take(&mut p, &key);
    carry(&mut p, from, (from.0, 800.0));
    let before = rect(&p, "side-all")[1];
    p.wait(1.0);
    let after = rect(&p, "side-all")[1];
    assert!(after < before - 200.0, "it scrolls under a finger that is still, {before} {after}");
    carry(&mut p, (from.0, 800.0), (from.0, 420.0));
    let rest = rect(&p, "side-all")[1];
    p.wait(0.5);
    assert_eq!(rect(&p, "side-all")[1], rest, "in the middle it stands still");
    let_go(&mut p, (from.0, 420.0));
}

#[test]
fn a_card_goes_to_the_next_column_and_the_board_comes_along() {
    let mut p = work();
    p.rt.update(|s, tx| s.visit(apps::Page::One(Id::Kanban), tx));
    p.wait(0.6);
    let lanes = |p: &Page| kanban::board(&p.rt.state, None).lanes.iter().map(|l| l.cards.iter().map(|c| c.id).collect::<Vec<_>>()).collect::<Vec<_>>();
    let id = lanes(&p)[0][0];
    let from = take(&mut p, &format!("n{id:x}"));
    carry(&mut p, from, (382.0, from.1));
    p.wait(0.5);
    let x = rect(&p, "lane1")[0];
    assert!((x - 12.0).abs() < 2.0, "one column further, and it waits there, {x}");
    let there = rect(&p, "lane1");
    let to = (there[0] + 100.0, from.1);
    carry(&mut p, (382.0, from.1), to);
    p.wait(0.4);
    let_go(&mut p, to);
    assert!(lanes(&p)[1].contains(&id) && !lanes(&p)[0].contains(&id), "{:?}", lanes(&p));
}

#[test]
fn an_entry_goes_to_another_day() {
    let mut p = work();
    p.rt.update(|s, tx| s.visit(apps::Page::One(Id::Calendar), tx));
    p.wait(0.6);
    let today = when::today(p.rt.state.offset);
    // The entries are listed under the month.
    let (id, was) = p.rt.state.notes.iter().filter_map(|h| Some((h.id, h.date?))).find(|(id, _)| p.rt.find(&format!("soon{id:x}")).is_some_and(|(_, y)| y < 740.0)).expect("something that is coming up");
    let to = (today - 25..today + 25).find(|d| *d != was.day && p.rt.find(&format!("day{d}")).is_some()).unwrap();
    let at = mid(&p, &format!("day{to}"));
    drag(&mut p, &format!("soon{id:x}"), at);
    let now = p.rt.state.note(id).unwrap().date.unwrap();
    assert_eq!((now.day, now.minute), (to, was.minute));
    tap(&mut p, "undo");
    assert_eq!(p.rt.state.note(id).unwrap().date, Some(was));
}

#[test]
fn a_line_of_a_list_is_carried_by_its_box() {
    let mut p = phone(sample::app());
    p.rt.state.open_note(1);
    settle(&mut p);
    let words = |p: &Page| p.rt.state.doc.blocks().iter().filter(|b| matches!(b.kind, Kind::Todo { .. })).map(|b| b.edit.text.clone()).collect::<Vec<_>>();
    let (was, ids) = (words(&p), p.rt.state.doc.blocks().iter().filter(|b| matches!(b.kind, Kind::Todo { .. })).map(|b| b.id).collect::<Vec<_>>());
    assert!(was.len() > 2);
    for _ in 0..12 {
        if p.rt.find(&format!("t{:x}", ids[2])).is_some_and(|(_, y)| y < 600.0) { break }
        scroll(&mut p, 150.0);
    }
    let below = rect(&p, &format!("t{:x}", ids[2]));
    drag(&mut p, &format!("t{:x}", ids[0]), (60.0, below[1] + 2.0));
    assert_eq!(words(&p)[..3], [was[1].clone(), was[0].clone(), was[2].clone()]);
    assert!(p.rt.state.doc.undo());
    assert_eq!(words(&p), was);
    // Only a press still ticks it.
    let ticked = |p: &Page| p.rt.state.doc.ticked(p.rt.state.doc.find(ids[0]).unwrap(), p.rt.state.wall());
    let before = ticked(&p);
    p.frames(3);
    tap(&mut p, &format!("t{:x}", ids[0]));
    assert_eq!(ticked(&p), !before);
}

/// A card in the same list goes to a day in the same way.
#[test]
fn a_card_among_the_tasks_is_carried_to_a_day() {
    let mut p = work();
    p.rt.update(|s, tx| s.visit(apps::Page::One(Id::Tasks), tx));
    settle(&mut p);
    p.wait(0.6);
    let (today, find) = (p.rt.state.wall().day(), |p: &Page| p.rt.state.notes.iter().find(|h| h.title == "Kitchens").map(|h| (h.id, h.date, h.status.clone(), h.folder)).unwrap());
    let was = find(&p);
    let key = format!("done{:x}", was.0);
    for (drop, day) in [("drop-day2", Some(today + 2)), ("drop-day0", Some(today)), ("drop-day-none", None)] {
        reach(&mut p, &key);
        p.wait(1.0);
        let from = take(&mut p, &key);
        carry(&mut p, from, (from.0 + 20.0, from.1 - 30.0));
        p.wait(0.5);
        let to = mid(&p, drop);
        carry(&mut p, (from.0 + 20.0, from.1 - 30.0), to);
        let_go(&mut p, to);
        settle(&mut p);
        let now = find(&p);
        assert_eq!(now.1.map(|d| d.day), day.map(i64::from));
        assert_eq!((&now.2, now.3), (&was.2, was.3), "only its day is another one");
        assert!(p.rt.state.peek.is_none());
        // It says so for as long as after a click, with a way back.
        let clock = p.rt.clock();
        assert!(p.rt.state.toast.as_ref().is_some_and(|t| t.undo.is_some() && t.until > clock + 3.0), "{drop} {clock} {:?}", p.rt.state.toast.as_ref().map(|t| t.until));
        p.wait(0.8);
        settle(&mut p);
    }
    assert!(p.rt.find(&key).is_none(), "nobody has it and it has no date, so it is only on its board");
}

#[test]
fn a_task_is_carried_to_a_day() {
    let mut p = work();
    p.rt.update(|s, tx| s.visit(apps::Page::One(Id::Tasks), tx));
    settle(&mut p);
    p.wait(0.6);
    let id = p.rt.state.apps.tasks.all.iter().find(|t| t.data.text == "Confirm the window supplier").unwrap().data.id;
    reach(&mut p, &format!("tick{id:x}"));
    p.wait(1.0);
    let note = p.rt.state.apps.tasks.all.iter().find(|t| t.data.id == id).unwrap().note;
    let from = take(&mut p, &format!("tick{id:x}"));
    assert!(p.rt.find("tray").is_none(), "nothing comes up before it moves");
    carry(&mut p, from, (from.0 + 20.0, from.1 - 30.0));
    p.wait(0.5);
    let to = mid(&p, "drop-day2");
    carry(&mut p, (from.0 + 20.0, from.1 - 30.0), to);
    let_go(&mut p, to);
    let plan = apps::tasks::plan_of(&p.rt.state, note, id).unwrap();
    assert_eq!(plan.day, Some(p.rt.state.wall().day() + 2));
    // Held and let go it opens the window for its day.
    reach(&mut p, &format!("tick{id:x}"));
    p.wait(1.0);
    let at = take(&mut p, &format!("tick{id:x}"));
    let_go(&mut p, at);
    assert!(p.rt.state.menu.is_some());
}
