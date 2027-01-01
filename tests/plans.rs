//! Tasks with a person, a day and a repeat: typed in a note, set in the window, moved between days and ticked.

mod common;

use common::*;
use rune::{Key, Mods};
use sandstone::app::App;
use sandstone::apps::{Id, tasks};
use sandstone::clip;
use sandstone::doc::{Data, Kind};
use sandstone::plan::{Every, Plan, Stands};
use sandstone::store::Sqlite;
use sandstone::{sample, when};

fn note(lines: Vec<Data>) -> Page {
    let mut p = page(lines, 1);
    p.frames(2);
    p
}

fn todo(words: &str, plan: &str) -> Data {
    Data::new(Kind::Todo { level: 0, done: false, plan: Plan::read(plan) }, words)
}

fn part(words: &str) -> Data {
    Data::new(Kind::Todo { level: 1, done: false, plan: Plan::NONE }, words)
}

/// A piece of Tasks.
fn tk(key: &str) -> String {
    format!("plug-tasks.sandstone-page:{key}")
}

fn settle(p: &mut Page) {
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
}

fn on_screen(p: &Page, key: &str) -> bool {
    p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn plan(p: &Page, i: usize) -> Plan {
    let b = &p.rt.state.doc.blocks()[i];
    p.rt.state.doc.plan(b.id).unwrap_or_default()
}

fn words(p: &Page, i: usize) -> String {
    p.rt.state.doc.blocks()[i].edit.text.clone()
}

fn today(p: &Page) -> i32 {
    p.rt.state.wall().day()
}

fn toast(p: &Page) -> &str {
    p.rt.state.toast.as_ref().map_or("", |t| t.words.as_str())
}

#[test]
fn a_day_is_typed_with_the_task() {
    let mut p = note(vec![todo("", "")]);
    p.typed("Clean the oven every friday at 10");
    p.frames(3);
    assert!(on_screen(&p, "heard"), "what was understood shows under the line");
    p.key(Key::Enter);
    p.frames(3);
    assert_eq!(words(&p, 1), "Clean the oven");
    let x = plan(&p, 1);
    assert_eq!((x.every, x.minute), (Some(Every::Weeks(1, 16)), Some(600)));
    assert!(x.day.is_some_and(|d| when::weekday(i64::from(d)) == 4 && d >= today(&p) && d <= today(&p) + 7));
    assert!(plan(&p, 2).is_none() && words(&p, 2).is_empty(), "the next line is a new task");
    assert!(!on_screen(&p, "heard"));
    // One undo for the line, one for the words.
    p.ctrl('z');
    p.ctrl('z');
    assert_eq!((words(&p, 1), plan(&p, 1).is_none()), ("Clean the oven every friday at 10".into(), true));
}

#[test]
fn escape_leaves_the_words_alone() {
    let mut p = note(vec![todo("", "")]);
    p.typed("Watch The Day After Tomorrow");
    p.frames(3);
    assert!(on_screen(&p, "heard"));
    p.key(Key::Escape);
    p.frames(3);
    assert!(!on_screen(&p, "heard"));
    assert_eq!(p.rt.state.doc.focus(), Some(p.rt.state.doc.blocks()[1].id), "it only closes that");
    p.key(Key::Enter);
    assert_eq!((words(&p, 1).as_str(), plan(&p, 1).is_none()), ("Watch The Day After Tomorrow", true));
}

#[test]
fn a_line_from_before_is_not_understood_again() {
    let mut p = note(vec![todo("Call them tomorrow", ""), text("Meet tomorrow")]);
    let id = p.rt.state.doc.blocks()[1].id;
    p.rt.state.doc.caret(id, 18);
    p.frames(3);
    assert!(!on_screen(&p, "heard"), "only a line that is being typed");
    p.key(Key::Enter);
    assert_eq!(words(&p, 1), "Call them tomorrow");
    // And a paragraph is only words.
    let mut p = note(vec![text("")]);
    p.typed("Meet tomorrow");
    p.frames(3);
    assert!(!on_screen(&p, "heard"));
}

#[test]
fn the_window_sets_the_day_and_how_often() {
    let mut p = note(vec![todo("Water the plants", ""), text("after")]);
    p.press(Key::Text("d".into()), Mods { cmd: true, shift: true, ..Mods::NONE });
    p.frames(3);
    assert!(on_screen(&p, "every"), "the shortcut opens it");
    p.click("every0");
    assert_eq!((plan(&p, 1).every, plan(&p, 1).day), (Some(Every::Days(1)), Some(today(&p))));
    // Typed, half of it changes nothing.
    p.click("every");
    p.ctrl('a');
    p.typed("2 wee");
    assert_eq!(plan(&p, 1).every, Some(Every::Days(1)));
    p.typed("ks");
    let wd = when::weekday(i64::from(today(&p))) as u8;
    assert_eq!(plan(&p, 1).every, Some(Every::Weeks(2, 1 << wd)));
    p.click("no-plan");
    p.frames(3);
    assert!(plan(&p, 1).is_none() && p.rt.state.menu.is_none());
    p.rt.state.doc.undo();
    assert!(plan(&p, 1).planned(), "undo brings it back");
}

#[test]
fn a_list_that_comes_back_is_empty_the_next_time() {
    let mut p = note(vec![todo("Open the gym", "d=1 r=d1"), part("Lights"), part("Till")]);
    let t = today(&p);
    let keys: Vec<String> = p.rt.state.doc.blocks()[1..].iter().map(|b| format!("t{:x}", b.id)).collect();
    p.click(&keys[1]);
    let ticked = |p: &Page| (1..4).map(|i| p.rt.state.doc.ticked(i, p.rt.state.wall())).collect::<Vec<_>>();
    assert_eq!(ticked(&p), [false, true, false]);
    p.click(&keys[2]);
    assert_eq!((ticked(&p), plan(&p, 1).day), (vec![false; 3], Some(t + 1)), "the last part finishes it, and it waits for tomorrow, empty");
    assert!(plan(&p, 1).done.is_some());
    // All at once from the top.
    p.click(&keys[0]);
    assert_eq!(plan(&p, 1).day, Some(t + 2));
    // What is copied says what is seen.
    let blocks = sandstone::plan::settled(&p.rt.state.doc.blocks().iter().map(|b| b.data()).collect::<Vec<_>>(), p.rt.state.wall());
    let out = clip::to_text(&blocks);
    assert!(out.contains("- [ ] Open the gym (Every day)\n  - [ ] Lights\n  - [ ] Till"), "{out}");
}

/// Tasks around today, in two notes.
fn list() -> Page {
    let mut p = Page::new(sample::app());
    p.calm = true;
    let t = p.rt.state.wall().day();
    let mut store = Sqlite::in_memory().unwrap();
    sample::fill(&mut store, vec![
        vec![Data::new(Kind::Title, "Shop"), todo("Pay the rent", &format!("d={}", t - 2)), todo("Bins", &format!("d={t} r=w1.{}", 1 << when::weekday(i64::from(t)))), part("Paper"), part("Glass"), todo("Call Ana", &format!("d={} t=570", t + 1))],
        vec![Data::new(Kind::Title, "Ideas"), todo("Try the blue one", ""), todo("Book the hall", &format!("d={}", t + 40))],
    ]);
    p.rt = runtime(App::new(Box::new(store)));
    p.frames(3);
    p.rt.update(|s, tx| s.open_app(Id::Tasks, tx));
    p.frames(3);
    settle(&mut p);
    p
}

fn id(p: &Page, words: &str) -> u64 {
    p.rt.state.apps.tasks.all.iter().find(|t| t.data.text == words).unwrap_or_else(|| panic!("no task {words}")).data.id
}

fn of(p: &Page, words: &str) -> Plan {
    let t = p.rt.state.apps.tasks.all.iter().find(|t| t.data.text == words).unwrap();
    tasks::plan_of(&p.rt.state, t.note, t.data.id).unwrap()
}

fn y(p: &Page, key: &str) -> f32 {
    p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("{key} is not on screen")).rect[1]
}

#[test]
fn the_page_goes_by_days() {
    let mut p = list();
    let all: Vec<f32> = ["hLate", "hToday", "hNext 7 days", "hLater", "hNo date"].iter().map(|h| y(&p, &tk(&h[1..]))).collect();
    assert!(all.is_sorted(), "{all:?}");
    let at = |p: &Page, w: &str| y(p, &format!("tick{:x}", id(p, w)));
    assert!(at(&p, "Pay the rent") < all[1] && at(&p, "Bins") > all[1]);
    assert!(at(&p, "Bins") < at(&p, "Paper") && at(&p, "Paper") < at(&p, "Glass") && at(&p, "Glass") < all[2], "the parts are with it");
    assert!(at(&p, "Call Ana") > all[2] && at(&p, "Book the hall") > all[3] && at(&p, "Try the blue one") > all[4]);
    // Ticking one that comes back says when, and pressing again takes that back.
    let was = of(&p, "Bins");
    let key = format!("tick{:x}", id(&p, "Bins"));
    p.click(&key);
    assert_eq!(of(&p, "Bins").day, was.day.map(|d| d + 7));
    settle(&mut p);
    assert!(on_screen(&p, &key), "it stays until the next time");
    p.click(&key);
    assert_eq!(of(&p, "Bins"), was);
    // Typed on the page it is understood as well.
    p.click(&tk("field:new"));
    p.typed("Order beans tomorrow");
    p.frames(2);
    assert!(on_screen(&p, &tk("heard")));
    p.key(Key::Enter);
    settle(&mut p);
    assert_eq!(of(&p, "Order beans").day, Some(today(&p) + 1));
}

fn drag(p: &mut Page, words: &str, to: &str) {
    let key = format!("tick{:x}", id(p, words));
    drag_from(p, &key, to);
}

fn drag_from(p: &mut Page, key: &str, to: &str) {
    let r = p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key)).unwrap_or_else(|| panic!("{key} is not on screen")).rect;
    let a = (r[0] + 60.0, r[1] + 14.0);
    p.rt.pointer_move(a.0, a.1);
    p.rt.pointer_down(a.0, a.1);
    for i in 1..=4 {
        p.rt.pointer_move(a.0 + 6.0 * i as f32, a.1 + 6.0 * i as f32);
        p.frames(2);
    }
    p.wait(0.5);
    let b = p.rt.find(to).unwrap_or_else(|| panic!("{to} is not on screen"));
    for i in 1..=8 {
        let k = i as f32 / 8.0;
        p.rt.pointer_move(a.0 + 24.0 + (b.0 - a.0 - 24.0) * k, a.1 + 24.0 + (b.1 - a.1 - 24.0) * k);
        p.frames(2);
    }
    p.rt.pointer_up(b.0, b.1);
    p.wait(0.5);
}

#[test]
fn a_task_is_dragged_to_another_day() {
    let mut p = list();
    let t = today(&p);
    assert!(!on_screen(&p, "tray"));
    drag(&mut p, "Pay the rent", "drop-day1");
    assert_eq!(of(&p, "Pay the rent").day, Some(t + 1));
    assert_eq!(toast(&p), "Moved to tomorrow");
    assert!(!on_screen(&p, "tray"), "the days go when it is let go");
    p.click("undo");
    assert_eq!(of(&p, "Pay the rent").day, Some(t - 2));
    // One that comes back is moved this time, and stays what it is.
    let was = of(&p, "Bins");
    drag(&mut p, "Bins", "drop-day3");
    assert_eq!((of(&p, "Bins").day, of(&p, "Bins").every), (Some(t + 3), was.every));
    drag(&mut p, "Call Ana", "drop-day-none");
    assert_eq!((of(&p, "Call Ana").day, of(&p, "Call Ana").minute), (None, None));
    assert!(y(&p, &format!("tick{:x}", id(&p, "Call Ana"))) > y(&p, &tk("No date")));
    // One without a day gets one, also with its note open.
    drag(&mut p, "Try the blue one", "drop-day0");
    assert_eq!(of(&p, "Try the blue one").stands(p.rt.state.wall()), Stands::Today);
    settle(&mut p);
    let note = p.rt.state.notes.iter().find(|h| h.title == "Ideas").unwrap().id;
    p.rt.state.open_note(note);
    settle(&mut p);
    assert_eq!(plan(&p, 1).day, Some(t), "it is in the note");
}

#[test]
fn a_dragged_task_let_go_elsewhere_stays() {
    let mut p = list();
    let was = of(&p, "Call Ana");
    drag(&mut p, "Call Ana", &tk("done"));
    assert_eq!(of(&p, "Call Ana"), was);
    assert!(p.rt.elements().iter().any(|e| e.key.as_deref() == Some(&tk("done")) && e.label.as_deref() == Some("Show done")), "and what it was let go on isn't pressed");
}

/// What the calendar has on a day, with a star for a later time of one that comes back.
fn in_calendar(p: &Page, day: i32) -> Vec<String> {
    use sandstone::apps::calendar::{Item, days};
    let all = days(&p.rt.state, None, i64::from(today(p)));
    all.get(&i64::from(day)).into_iter().flatten().filter_map(|x| if let Item::Task(d, _) = x { Some(format!("{}{}", d.tick.data.text, if d.again { "*" } else { "" })) } else { None }).collect()
}

#[test]
fn tasks_are_on_their_days_in_the_calendar() {
    let mut p = list();
    let t = today(&p);
    p.rt.update(|s, tx| s.open_app(Id::Calendar, tx));
    settle(&mut p);
    // Those with a day of their own. One that comes back is there each time, and its parts aren't there.
    assert_eq!([t - 2, t, t + 1, t + 7, t + 14, t + 40].map(|d| in_calendar(&p, d)), [vec!["Pay the rent".to_owned()], vec!["Bins".into()], vec!["Call Ana".into()], vec!["Bins*".into()], vec!["Bins*".into()], vec!["Book the hall".into()]]);
    let bins = format!("ct{:x}", id(&p, "Bins"));
    // The box ticks it. It stays, so that a press by mistake can be taken back.
    let was = of(&p, "Bins");
    p.click(&format!("{bins}-box"));
    p.frames(3);
    assert_eq!((of(&p, "Bins").day, on_screen(&p, &bins)), (Some(t + 7), true));
    assert!(p.rt.state.open.as_ref().is_none_or(|h| h.title != "Shop") || !p.rt.state.in_notes(), "the note doesn't open");
    p.click(&format!("{bins}-box"));
    assert_eq!(of(&p, "Bins"), was);
    // Dragged to another day, which isn't one of the tiles that Tasks has.
    let to = if p.rt.find(&format!("cell{}", t + 1)).is_some() { t + 1 } else { t - 1 };
    drag_from(&mut p, &bins, &format!("cell{to}"));
    assert_eq!((of(&p, "Bins").day, of(&p, "Bins").every), (Some(to), was.every));
    p.click("undo");
    p.frames(3);
    assert_eq!(of(&p, "Bins"), was);
    // Without tasks, also the next time.
    p.rt.set_viewport((1500.0, 900.0), 1.0);
    p.frames(3);
    p.click("plug-calendar.sandstone-page:tasks");
    settle(&mut p);
    assert!(in_calendar(&p, t).is_empty() && !on_screen(&p, &bins));
    p.click("plug-calendar.sandstone-page:tasks");
    settle(&mut p);
    // A press on its words goes to it.
    p.rt.state.remind.trying = true;
    p.click(&bins);
    settle(&mut p);
    p.wait(0.3);
    let s = &p.rt.state;
    assert_eq!((s.open.as_ref().map(|h| h.title.as_str()), s.doc.focus(), s.in_notes()), (Some("Shop"), Some(s.doc.blocks()[2].id), true));
}

#[test]
fn a_day_on_a_phone_has_its_tasks() {
    let mut p = list();
    let t = today(&p);
    let mut store = Sqlite::in_memory().unwrap();
    sample::fill(&mut store, vec![vec![Data::new(Kind::Title, "Shop"), todo("Bins", &format!("d={t}"))]]);
    p.rt = sized(App::new(Box::new(store)), (390.0, 844.0));
    p.rt.update(|s, tx| s.open_app(Id::Calendar, tx));
    p.wait(0.5);
    settle(&mut p);
    let bins = format!("ct{:x}", id(&p, "Bins"));
    p.click(&format!("day{t}"));
    p.wait(0.5);
    p.click(&format!("on-{bins}-box"));
    p.frames(3);
    assert!(p.rt.state.menu.is_some(), "the day stays open");
    assert!(of(&p, "Bins").done.is_some());
}

/// With four others in Studio, and a note of theirs that is open.
fn studio() -> Page {
    let mut p = Page::new(sample::app());
    p.calm = true;
    p.rt.update(|s, _| { sample::together(s); });
    p.frames(3);
    let space = p.rt.state.sync.me.as_ref().unwrap().spaces[1].id as u64;
    let id = p.rt.state.notes.iter().find(|h| h.space == Some(space) && h.trashed.is_none()).unwrap().id;
    p.rt.state.open_note(id);
    settle(&mut p);
    let last = p.rt.state.doc.blocks().last().unwrap();
    let (last, end) = (last.id, last.edit.text.len());
    p.rt.update(move |s, tx| {
        s.doc.caret(last, end);
        tx.focus(sandstone::editor::field_key(last), false);
    });
    p.frames(2);
    p.key(Key::Enter);
    p.frames(2);
    p.rt.update(|s, tx| { s.doc.set_kind(Kind::Todo { level: 0, done: false, plan: Plan::NONE }, tx.clock()); });
    p.frames(2);
    p
}

/// A list from an email was one long task.
#[test]
fn a_pasted_list_is_a_task_for_each_line() {
    let mut p = list();
    let key = &tk("field:new");
    p.click(key);
    p.paste("- Order the lamps tomorrow\n- [ ] Call the printer\r\n\n  \u{2022} Pay   the rent again\n");
    settle(&mut p);
    settle(&mut p);
    let all = |p: &Page| p.rt.state.apps.tasks.all.iter().map(|t| t.data.text.clone()).collect::<Vec<_>>();
    let new = all(&p);
    for x in ["Order the lamps", "Call the printer", "Pay the rent again"] { assert_eq!(new.iter().filter(|t| *t == x).count(), 1, "{x}: {new:?}") }
    assert_eq!(of(&p, "Order the lamps").day, Some(today(&p) + 1), "what it says about the day counts");
    assert_eq!(toast(&p), "3 tasks added");
    // One line goes into the field and waits there for Return.
    let n = new.len();
    p.click(key);
    p.paste("Sweep the yard\n");
    settle(&mut p);
    assert_eq!(all(&p).len(), n);
    p.key(Key::Enter);
    settle(&mut p);
    assert_eq!(all(&p).iter().filter(|t| *t == "Sweep the yard").count(), 1);
}

/// Čeda was after Zoran.
#[test]
fn people_are_in_order_of_the_alphabet_with_their_accents() {
    let mut p = studio();
    let me = p.rt.state.sync.me.as_mut().unwrap();
    let space = me.spaces[1].id as u64;
    let others: Vec<&mut _> = me.spaces[1].people.iter_mut().filter(|x| x.id != 1).collect();
    assert!(others.len() >= 3);
    for (x, name) in others.into_iter().zip(["Zoran", "Čeda", "Dragan"]) { x.name = name.into() }
    let s = &p.rt.state;
    let all: Vec<String> = sandstone::given::in_space(s, Some(space)).into_iter().map(|id| s.called(id)).collect();
    let at = |n: &str| all.iter().position(|x| x == n).unwrap_or_else(|| panic!("no {n} in {all:?}"));
    assert!(at("Čeda") < at("Dragan") && at("Dragan") < at("Zoran"), "{all:?}");
}

#[test]
fn a_task_is_given_to_somebody() {
    let mut p = studio();
    let i = p.rt.state.doc.find(p.rt.state.doc.focus().unwrap()).unwrap();
    p.typed("Send the price @ves");
    p.frames(2);
    assert!(!on_screen(&p, "heard"), "half a name is nobody");
    p.typed("na tomorrow");
    p.frames(2);
    p.key(Key::Enter);
    let x = plan(&p, i);
    assert_eq!((words(&p, i).as_str(), x.people().collect::<Vec<_>>(), x.by, x.day), ("Send the price", vec![2], 1, Some(today(&p) + 1)), "it knows who gave it");
    // Somebody else as well, from the window. Then only oneself, which nobody gave.
    let id = p.rt.state.doc.blocks()[i].id;
    p.click(&format!("plan{id:x}"));
    p.click("for3");
    assert_eq!(plan(&p, i).people().collect::<Vec<_>>(), [2, 3]);
    p.click("for2");
    p.click("for3");
    p.click("for1");
    assert_eq!((plan(&p, i).people().collect::<Vec<_>>(), plan(&p, i).by), (vec![1], 0));
    for who in ["for2", "for3", "for4", "for5"] { p.click(who) }
    assert_eq!(plan(&p, i).people().count(), 4, "four at most");
    assert!(toast(&p).starts_with("A task can be for 4 people"), "{}", toast(&p));
}

#[test]
fn the_page_can_show_the_work_of_one_person() {
    let mut p = studio();
    p.typed("For Vesna @vesna");
    p.key(Key::Enter);
    p.typed("For me @me");
    p.key(Key::Enter);
    p.typed("For nobody");
    p.rt.update(|s, tx| s.open_app(Id::Tasks, tx));
    settle(&mut p);
    let there = |p: &Page, w: &str| p.rt.state.apps.tasks.all.iter().any(|t| t.data.text == w) && on_screen(p, &format!("tick{:x}", id(p, w)));
    assert!(there(&p, "For Vesna") && there(&p, "For me"));
    p.click(&tk("only 1"));
    p.frames(3);
    assert!(!there(&p, "For Vesna") && there(&p, "For me") && !there(&p, "For nobody"));
    p.click(&tk("only 2"));
    p.frames(3);
    assert!(there(&p, "For Vesna") && !there(&p, "For me"));
    p.click(&tk("only 2"));
    p.frames(3);
    assert!(there(&p, "For Vesna") && there(&p, "For me") && there(&p, "For nobody"), "a second press shows all of it");
}

#[test]
fn the_window_is_whole_in_any_window() {
    for h in [900.0, 700.0, 480.0] {
        let mut p = studio();
        p.typed("Send the price");
        p.rt.set_viewport((1100.0, h), 1.0);
        p.press(Key::Text("d".into()), Mods { cmd: true, shift: true, ..Mods::NONE });
        p.click("every1");
        p.wait(0.3);
        let r = p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some("menu")).unwrap().rect;
        assert!(r[1] >= 7.0 && r[1] + r[3] <= h - 7.0, "{r:?} in {h}");
        let end = p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some("no-plan")).unwrap().rect;
        assert!(h < 700.0 || end[1] + end[3] <= r[1] + r[3], "{end:?} is out of {r:?}");
    }
}

/// From the list of tasks as well, where the note of it isn't open. It opens over the list, with the words marked.
#[test]
fn a_task_can_be_talked_about() {
    use sandstone::remarks;
    let mut p = studio();
    p.typed("Send the price @vesna");
    p.key(Key::Enter);
    p.typed("For nobody");
    let note = p.rt.state.open.as_ref().unwrap().id;
    p.rt.update(|s, tx| s.open_app(Id::Tasks, tx));
    settle(&mut p);
    let task = id(&p, "Send the price");
    p.click(&format!("plan{task:x}"));
    p.click("task-remark");
    settle(&mut p);
    p.wait(0.4);
    assert!(p.rt.state.peek.is_some() && p.rt.state.apps.page == sandstone::apps::Page::One(Id::Tasks), "the list is still there behind it");
    p.typed("Is it the new one?").key(Key::Enter);
    p.wait(0.2);
    let said: Vec<_> = remarks::threads(&p.rt.state, note).filter(|c| c.text() == "Is it the new one?").map(|c| (c.words(), c.whole())).collect();
    assert_eq!(said, [("Send the price".to_owned(), false)]);
    assert_eq!(p.rt.state.doc.blocks().iter().filter(|b| b.edit.text == "Send the price").count(), 1, "nothing of it went into the note");
    p.key(Key::Escape);
    p.wait(0.2);
    p.click("peek-close");
    settle(&mut p);
    // Another time the same button shows what was said.
    p.click(&format!("plan{task:x}"));
    assert!(p.rt.elements().iter().any(|e| e.text.as_deref() == Some("Show comments")));
    p.click("task-remark");
    settle(&mut p);
    p.wait(0.4);
    assert!(p.rt.elements().iter().any(|e| e.text.as_deref() == Some("Is it the new one?")));
    assert_eq!(remarks::threads(&p.rt.state, note).filter(|c| c.words() == "Send the price").count(), 1);
}

/// Where nobody else reads it, there is nobody to say it to.
#[test]
fn a_task_of_ones_own_has_no_comments() {
    let mut p = note(vec![todo("Water the plants", ""), text("after")]);
    p.press(Key::Text("d".into()), Mods { cmd: true, shift: true, ..Mods::NONE });
    p.frames(3);
    assert!(on_screen(&p, "every0") && !on_screen(&p, "task-remark"));
}
