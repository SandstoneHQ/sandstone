//! Reminders: what comes when, what is said, and what happens when somebody answers one.

mod common;

use common::*;
use sandstone::app::App;
use sandstone::apps::tasks::Tick;
use sandstone::apps::Id;
use sandstone::doc::{Data, Kind};
use sandstone::plan::{Every, Now, Plan};
use sandstone::remind::{self, Due};
use sandstone::sample;
use sandstone::store::Sqlite;
use sandstone::times::{Remind, Times};
use sandstone::when::Date;

fn todo(words: &str, plan: &str) -> Data {
    Data::new(Kind::Todo { level: 0, done: false, plan: Plan::read(plan) }, words)
}

/// Friday 1 January 2027, 8:00 in a place an hour ahead.
const NOW: Now = Now { at: 20_819 * 86_400 + 7 * 3600, offset: 3600 };
const NINE: u16 = 540;

fn coming(all: Vec<Data>, me: i64) -> Vec<Due> {
    let all: Vec<Tick> = all.into_iter().enumerate().map(|(i, data)| Tick { note: 1, data: Data { id: i as u64 + 1, ..data }, pos: i as f64, gap: None }).collect();
    remind::coming(&all, Vec::new(), |_| Some("Shop".into()), me, NOW, NINE)
}

fn said(all: &[Due]) -> Vec<String> {
    all.iter().map(|x| format!("{} {} {} / {}", x.day - 20_819, x.minute, x.title, x.body)).collect()
}

#[test]
fn a_task_with_an_hour_comes_then_and_the_others_in_the_morning() {
    let all = coming(vec![todo("Call Ana", "d=20819 t=600"), todo("Pay the rent", "d=20820"), todo("Bins", "d=20819"), todo("Oven", "d=20819"), todo("Early", "d=20819 t=420"), todo("No day", "")], 0);
    assert_eq!(said(&all), ["0 540 2 tasks today / Bins and Oven", "0 600 Call Ana / Shop", "1 540 Pay the rent / Today"], "what has passed isn't said");
    let many = coming((0..5).map(|i| todo(&format!("Thing {i}"), "d=20819")).chain([todo("Old", "d=20815")]).collect(), 0);
    assert_eq!(said(&many), ["0 540 5 tasks today / Thing 0, Thing 1 and 3 more. 1 late"]);
}

#[test]
fn only_what_is_for_me_or_for_nobody() {
    let all = vec![todo("Mine", "d=20819 t=600 w=4"), todo("Theirs", "d=20819 t=600 w=7"), todo("Ours", "d=20819 t=600 w=7,4"), todo("Anybody", "d=20819 t=600")];
    let names: Vec<String> = coming(all, 4).into_iter().map(|x| x.title).collect();
    assert_eq!(names, ["Anybody", "Mine", "Ours"]);
}

#[test]
fn one_that_repeats_comes_again_without_opening_the_app() {
    let all = coming(vec![todo("Open the caf\u{e9}", "d=20819 t=450 r=d1"), todo("Bins", "d=20819 t=600 r=w1.16"), todo("Descale", "d=20819 t=600 r=a6.m")], 0);
    let of = |w: &str| all.iter().filter(|x| x.title == w).map(|x| x.day - 20_819).collect::<Vec<_>>();
    assert_eq!(of("Bins"), [0, 7, 14, 21, 28]);
    assert_eq!(of("Open the caf\u{e9}"), (1..14).collect::<Vec<_>>(), "today's hour has passed");
    assert_eq!(of("Descale"), [0], "that depends on when it is done");
    let lots = coming((0..20).map(|i| todo(&format!("T{i}"), "d=20819 t=600 r=d1")).collect(), 0);
    assert!(lots.len() == 60 && lots.last().unwrap().day == 20_821, "the nearest ones, as many as a system keeps");
}

fn page_with(all: Vec<Data>) -> Page {
    let mut p = Page::new(sample::app());
    let mut store = Sqlite::in_memory().unwrap();
    let mut blocks = vec![Data::new(Kind::Title, "Shop")];
    blocks.extend(all);
    sample::fill(&mut store, vec![blocks, vec![Data::new(Kind::Title, "Other"), text("Words")]]);
    p.rt = runtime(App::new(Box::new(store)));
    p.rt.state.remind.trying = true;
    p.wait(0.1);
    settle(&mut p);
    p
}

/// Until the tasks were read again.
fn settle(p: &mut Page) {
    p.wait(2.0);
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.wait(0.2);
}

fn next(p: &Page) -> Vec<String> {
    p.rt.state.remind.next.iter().map(|x| x.title.clone()).collect()
}

fn plan(p: &Page, words: &str) -> (bool, Plan) {
    let t = p.rt.state.apps.tasks.all.iter().find(|t| t.data.text == words).unwrap();
    match t.data.kind { Kind::Todo { done, plan, .. } => (done, plan), _ => unreachable!() }
}

#[test]
fn what_is_written_changes_what_comes() {
    let day = sample::app().wall().day();
    let mut p = page_with(vec![todo("Call Ana", &format!("d={} t=600", day + 1)), todo("Bins", &format!("d={} t=700", day + 2))]);
    assert_eq!(next(&p), ["Call Ana", "Bins"]);
    let note = p.rt.state.notes.iter().find(|h| h.title == "Shop").unwrap().id;
    p.rt.state.open_note(note);
    settle(&mut p);
    let block = p.rt.state.doc.blocks()[1].id;
    p.rt.update(move |s, tx| { s.doc.caret(block, 8); tx.focus(sandstone::editor::field_key(block), false); });
    p.frames(2);
    p.typed(" back");
    settle(&mut p);
    assert_eq!(next(&p), ["Call Ana back", "Bins"]);
    p.click(&format!("t{block:x}"));
    settle(&mut p);
    assert_eq!(next(&p), ["Bins"], "done isn't said");
    p.rt.update(move |s, tx| s.trash(note, tx));
    settle(&mut p);
    assert!(next(&p).is_empty(), "nor what is in the Trash");
}

#[test]
fn answering_one() {
    let mut p = page_with(vec![todo("Open the caf\u{e9}", "d=1 t=1 r=d1"), todo("Call Ana", "d=1 t=600")]);
    let today = p.rt.state.wall().day();
    let find = |p: &Page, w: &str| { let t = p.rt.state.apps.tasks.all.iter().find(|t| t.data.text == w).unwrap(); (t.note, t.data.id) };
    let answer = |p: &mut Page, id: String, what: Option<&'static str>| {
        p.rt.update(move |s, tx| { let at = s.wall().at; remind::answer(s, &id, what, at, tx) });
        settle(p);
    };
    // Done on the notification is done in the note, and goes to the next day once, however often it is pressed.
    let (note, block) = find(&p, "Open the caf\u{e9}");
    let id = format!("task.{note:x}.{block:x}.{today}.1");
    answer(&mut p, id.clone(), Some(remind::DONE));
    assert_eq!(plan(&p, "Open the caf\u{e9}").1.day, Some(today + 1));
    answer(&mut p, id, Some(remind::DONE));
    assert_eq!(plan(&p, "Open the caf\u{e9}").1.day, Some(today + 1));
    // An hour later it is said again.
    let (note, block) = find(&p, "Call Ana");
    let id = format!("task.{note:x}.{block:x}.1.600");
    answer(&mut p, id.clone(), Some(remind::HOUR));
    let x = p.rt.state.remind.next.iter().find(|x| x.title == "Call Ana").expect("it comes again").clone();
    let now = p.rt.state.wall();
    let away = (x.day - now.day()) * 1440 + i32::from(x.minute) - i32::from(now.minute());
    assert!((59..=60).contains(&away), "{away}");
    // Pressing it opens the note at the task.
    answer(&mut p, id.clone(), None);
    assert_eq!((p.rt.state.open.as_ref().map(|h| h.id), p.rt.state.doc.focus()), (Some(note), Some(block)));
    answer(&mut p, id.clone(), Some(remind::DONE));
    assert!(plan(&p, "Call Ana").0);
    answer(&mut p, id, Some(remind::DONE));
    assert!(plan(&p, "Call Ana").0, "a second press doesn't take it back");
    assert!(next(&p).iter().all(|t| t != "Call Ana"));
}

#[test]
fn they_can_be_turned_off_and_come_at_another_hour() {
    let day = sample::app().wall().day();
    let mut p = page_with(vec![todo("Bins", &format!("d={}", day + 1))]);
    assert_eq!(p.rt.state.remind.next[0].minute, NINE);
    p.rt.update(|s, tx| s.open_app(Id::Tasks, tx));
    p.frames(3);
    p.click("app-more");
    p.wait(0.3);
    p.click("morning7");
    settle(&mut p);
    assert_eq!(p.rt.state.remind.next[0].minute, 420);
    p.click("remind");
    settle(&mut p);
    assert!(next(&p).is_empty());
    assert!(p.rt.find("morning7").is_none());
    let kept = p.rt.state.saver.hand().with(|s| s.setting("remind")).unwrap();
    let k = remind::Remind::read(kept.as_deref());
    assert_eq!((k.on, k.morning), (false, 420), "and it stays so");
}

/// The part for Android, which is Kotlin, played on this computer when it has the compiler: `KOTLINC`.
#[test]
fn a_phone_says_them_at_the_time_on_the_wall() {
    let Some(kotlinc) = std::env::var_os("KOTLINC") else { return eprintln!("KOTLINC isn't set, so this was skipped") };
    let at = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("pocket");
    std::fs::create_dir_all(&at).unwrap();
    let here = |f: &str| format!("{}/{f}", env!("CARGO_MANIFEST_DIR"));
    let jar = at.join("check.jar");
    let made = std::process::Command::new(kotlinc).env("TZ", "UTC").args(["-nowarn", "-include-runtime", "-d"]).arg(&jar).args([here("android/kotlin/Plan.kt"), here("tests/data/pocket/Check.kt")]).output().unwrap();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    // Sunday 28 March 2027 has no 2:30 in Belgrade, and from then on it is two hours ahead.
    let file = at.join("reminders");
    std::fs::write(&file, "20904\t600\ttask.1.2.20904.600\tSaturday\tShop\n20905\t600\ttask.1.2.20905.600\tSunday\tShop\nhalf a li").unwrap();
    let play = |zone: &str, last: i64, now: i64| {
        let o = std::process::Command::new("java").env("TZ", "UTC").arg("-jar").arg(&jar).arg(&file).args([zone, &last.to_string(), &now.to_string()]).output().unwrap();
        String::from_utf8(o.stdout).unwrap()
    };
    let (sat, sun) = (20_904 * 86_400 + 9 * 3600, 20_905 * 86_400 + 8 * 3600);
    assert_eq!(play("Europe/Belgrade", sat - 60, sat), format!("{sat} {sun}\nSaturday then {sun}\ntrue\n"));
    assert_eq!(play("Europe/Belgrade", sat, sun + 5), format!("{sat} {sun}\nSunday then nothing\ntrue\n"), "nothing is said twice");
    assert_eq!(play("America/New_York", 0, sat).lines().next().unwrap(), format!("{} {}", sat + 5 * 3600, sun + 6 * 3600), "ten in the morning is ten there");
}

#[test]
fn a_name_is_only_what_sandstone_wrote() {
    let mut p = page_with(vec![todo("Bins", "d=1")]);
    for id in ["", "task.", "task.zz.1.1.1", "task.1.1", "day.", "task.1.2.3.4", "\u{1f4a5}", "day.9999999999999999"] {
        for what in [None, Some(remind::DONE), Some(remind::HOUR), Some("else")] {
            p.rt.update(move |s, tx| remind::answer(s, id, what, 0, tx));
            p.frames(1);
        }
    }
    assert!(!plan(&p, "Bins").0);
}

/// The note with this title becomes an event or a card.
fn dated(title: &str, p: &mut Page, day: i32, minute: Option<u16>, times: Times) -> u64 {
    let id = p.rt.state.notes.iter().find(|h| h.title == title).unwrap().id;
    p.rt.state.place(id, move |h| { h.date = Some(Date { day: i64::from(day), minute }); });
    p.rt.state.place(id, move |h| h.times = times);
    id
}

#[test]
fn an_event_reminds_before_it_begins() {
    let day = sample::app().wall().day();
    let mut p = page_with(vec![todo("Bins", &format!("d={} t=700", day + 1))]);
    let long = Times { long: 90, every: Every::read("d1"), until: Some(day + 3), skip: vec![day + 2], ..Default::default() };
    let shop = dated("Shop", &mut p, day + 1, Some(600), long.clone());
    settle(&mut p);
    let all = |p: &Page| p.rt.state.remind.next.iter().map(|x| format!("{} {} {} / {}", x.day - day, x.minute, x.title, x.body)).collect::<Vec<_>>();
    assert_eq!(all(&p), ["1 590 Shop / 10:00 to 11:30", "1 700 Bins / Shop", "3 590 Shop / 10:00 to 11:30"], "ten minutes before each time, but not the one that was taken out");
    // A day before, and not at all.
    p.rt.state.place(shop, |h| h.times.remind = Remind::Before(1440));
    settle(&mut p);
    // The first of them is today at ten, which has passed when this runs later in the day.
    let ahead: Vec<_> = all(&p).into_iter().filter(|x| !x.starts_with("0 ")).collect();
    assert_eq!(ahead, ["1 700 Bins / Shop", "2 600 Shop / Tomorrow, 10:00 to 11:30"]);
    // Pressing it opens the event at that time of it.
    let id = p.rt.state.remind.next.iter().find(|x| x.title == "Shop" && x.day == day + 2).unwrap().id();
    p.rt.update(move |s, tx| remind::answer(s, &id, None, 0, tx));
    p.frames(3);
    assert_eq!((p.rt.state.open.as_ref().map(|h| h.id), p.rt.state.time), (Some(shop), Some((shop, i64::from(day) + 3))));
    p.rt.state.place(shop, |h| h.times.remind = Remind::Never);
    settle(&mut p);
    assert_eq!(next(&p), ["Bins"]);
    p.rt.state.place(shop, |h| h.times.remind = Remind::Usual);
    settle(&mut p);
    assert_eq!(next(&p).len(), 3);
    p.rt.update(move |s, tx| s.trash(shop, tx));
    settle(&mut p);
    assert!(next(&p).is_empty(), "nothing from the Trash");
}

#[test]
fn what_has_no_hour_comes_together_in_the_morning() {
    let day = sample::app().wall().day();
    let mut p = page_with(vec![todo("Bins", &format!("d={}", day + 1))]);
    let trip = dated("Shop", &mut p, day + 1, None, Times { long: 3 * 1440, ..Default::default() });
    let card = dated("Other", &mut p, day + 1, None, Times::default());
    p.rt.state.place(card, |h| h.status = Some("doing".into()));
    settle(&mut p);
    let all = |p: &Page| p.rt.state.remind.next.iter().map(|x| format!("{} {} {} / {}", x.day - day, x.minute, x.title, x.body)).collect::<Vec<_>>();
    assert_eq!(all(&p), ["1 540 1 task, 1 event and 1 card today / Shop, Other and Bins"]);
    // A card that is done has nothing to say, and a trip can be said the day before.
    p.rt.state.place(card, |h| h.status = Some("done".into()));
    p.rt.state.place(trip, |h| h.times.remind = Remind::Before(1440));
    p.rt.state.place(trip, move |h| h.date = Some(Date { day: i64::from(day) + 3, minute: None }));
    settle(&mut p);
    assert_eq!(all(&p), ["1 540 Bins / Today", "2 540 Shop / Tomorrow"]);
}
