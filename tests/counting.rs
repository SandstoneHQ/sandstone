//! Counting copies in use, against a stand-in for the website that writes down every letter it gets.

mod common;

use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use rune::Key;
use sandstone::app::App;
use sandstone::count::{self, Said};
use sandstone::over::Over;
use sandstone::store::{Head, Save, Sqlite, Store};

const DAY: i64 = 86_400;
/// Monday 1 June 2026, noon in UTC.
const MONDAY: i64 = 20_605 * DAY + DAY / 2;

struct Site {
    port: u16,
    got: Arc<Mutex<Vec<(Vec<String>, String)>>>,
    /// What it answers. Nothing at all when it is empty.
    says: Arc<Mutex<String>>,
}

impl Site {
    fn new() -> Site {
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let site = Site { port: door.local_addr().unwrap().port(), got: Arc::default(), says: Arc::new(Mutex::new("204 No Content".into())) };
        let (got, says) = (site.got.clone(), site.says.clone());
        std::thread::spawn(move || {
            let mut held = Vec::new();
            for c in door.incoming() {
                let Ok(mut c) = c else { return };
                let mut r = BufReader::new(c.try_clone().unwrap());
                let (mut heads, mut line) = (Vec::new(), String::new());
                while r.read_line({ line.clear(); &mut line }).is_ok_and(|n| n > 2) { heads.push(line.trim_end().to_owned()) }
                let long = heads.iter().find_map(|h| h.to_lowercase().strip_prefix("content-length: ").and_then(|n| n.parse().ok())).unwrap_or(0);
                let mut body = vec![0; long];
                let _ = r.read_exact(&mut body);
                got.lock().unwrap().push((heads, String::from_utf8(body).unwrap()));
                let says = says.lock().unwrap().clone();
                if says.is_empty() { held.push(c); continue }
                let _ = write!(c, "HTTP/1.1 {says}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
        });
        site
    }

    fn place(&self) -> String { format!("http://127.0.0.1:{}/count", self.port) }
    fn says(&self, x: &str) { *self.says.lock().unwrap() = x.into() }
    /// All that arrived, and the first half of it, which says which copy and when.
    fn all(&self) -> Vec<String> { self.got.lock().unwrap().iter().map(|x| x.1.clone()).collect() }
    fn bodies(&self) -> Vec<String> { self.all().iter().map(|x| x.split_once(",\"notes\"").expect("the numbers").0.to_owned()).collect() }
    /// The other half: notes, minutes, apps, age.
    fn last(&self) -> String { self.all().pop().unwrap().split_once("\"notes\":").unwrap().1.to_owned() }
    fn many(&self) -> usize { self.got.lock().unwrap().len() }
}

fn message(new: bool, week: bool, month: bool) -> String {
    format!(r#"{{"version":"{}","system":"{}","new":{new},"week":{week},"month":{month}"#, env!("CARGO_PKG_VERSION"), std::env::consts::OS)
}

/// A folder with notes in it, so that this isn't the very first screen.
struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Home {
        let at = std::env::temp_dir().join(format!("sandstone-count-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(&at).unwrap();
        let home = Home(at);
        let mut db = Sqlite::open(&home.file()).unwrap();
        db.save(&Save { head: Head { id: 1, title: "A note".into(), created: 1, edited: 1, ..Head::default() }, changes: Default::default() }).unwrap();
        home
    }

    fn file(&self) -> PathBuf { self.0.join("notes.db") }

    fn kept(&self, key: &str) -> String { Sqlite::open(&self.file()).unwrap().setting(key).unwrap().unwrap_or_default() }

    /// A start of a copy that we gave out, at this time.
    fn open(&self, site: &Site, at: i64) -> Page { self.open_as(Some(site.place()), at, false) }

    fn open_as(&self, place: Option<String>, at: i64, barred: bool) -> Page {
        let mut p = Page::new(App::new(Box::new(Sqlite::open(&self.file()).unwrap())));
        set(&mut p, at);
        front(&mut p, true);
        count::begin(&mut p.rt.state, place, barred);
        p.rt.invalidate();
        p.frames(2);
        p
    }
}

impl Drop for Home {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

/// In front of other windows, or behind them.
fn front(p: &mut Page, on: bool) {
    p.rt.window_focus(on);
    p.rt.invalidate();
    p.frames(2);
}

fn set(p: &mut Page, at: i64) { p.rt.state.count.away = at - sandstone::when::now() }

/// As long as it takes to look again, and until nothing is on its way.
fn look(p: &mut Page) {
    for _ in 0..2 {
        p.rt.invalidate();
        p.rt.frame(61.0);
        still(p);
    }
}

fn still(p: &mut Page) {
    let end = Instant::now() + Duration::from_secs(30);
    while !count::quiet(&p.rt.state) {
        assert!(Instant::now() < end, "it still waits for an answer");
        std::thread::sleep(Duration::from_millis(2));
        p.rt.invalidate();
        p.rt.frame(0.001);
    }
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
}

fn says(p: &Page, w: &str) -> bool { p.rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains(w))) }
fn there(p: &Page, key: &str) -> bool { p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting) }

/// Pressed OK and counted once, on that Monday.
fn counted(name: &str) -> (Site, Home, Page) {
    let (site, home) = (Site::new(), Home::new(name));
    let mut p = home.open(&site, MONDAY);
    p.click("count-yes");
    look(&mut p);
    assert_eq!(site.bodies(), [message(true, true, true)]);
    (site, home, p)
}

#[test]
fn nothing_goes_out_before_ok() {
    let (site, home) = (Site::new(), Home::new("ok"));
    let mut p = home.open(&site, MONDAY);
    assert!(there(&p, "count") && says(&p, "We count how it\u{2019}s used"));
    p.wait(3.0);
    look(&mut p);
    assert_eq!(site.many(), 0, "it was only on the screen");
    p.click("count-yes");
    look(&mut p);
    assert!(!there(&p, "count"), "the notice goes");
    assert_eq!(site.bodies(), [message(true, true, true)]);
    assert_eq!(home.kept("count"), "yes 2");
}

#[test]
fn it_says_only_what_we_say_it_says() {
    let (site, _home, _p) = counted("words");
    let (heads, body) = site.got.lock().unwrap()[0].clone();
    assert_eq!(body, message(true, true, true) + r#","notes":5,"minutes":0,"apps":[],"age":"week"}"#);
    let mut heads: Vec<String> = heads.iter().map(|h| h.to_lowercase()).collect();
    assert_eq!(heads.remove(0), "post /count http/1.1");
    heads.sort();
    let long = format!("content-length: {}", body.len());
    let host = format!("host: 127.0.0.1:{}", site.port);
    let known = ["accept: */*", "accept-encoding: gzip", "content-type: application/json", &long, &host, "user-agent: sandstone"];
    assert!(heads.iter().all(|h| known.contains(&h.as_str())), "{heads:?}");
    assert!(heads.contains(&"user-agent: sandstone".to_owned()) && heads.contains(&"content-type: application/json".to_owned()), "{heads:?}");
}

#[test]
fn a_notice_that_was_seen_counts_from_the_next_start() {
    let (site, home) = (Site::new(), Home::new("seen"));
    let mut p = home.open(&site, MONDAY);
    p.wait(4.0);
    drop(p);
    let mut p = home.open(&site, MONDAY + 60);
    p.wait(6.0);
    look(&mut p);
    // It is written beside the window, which doesn't wait for it.
    let end = Instant::now() + Duration::from_secs(30);
    while home.kept("count").is_empty() && Instant::now() < end { std::thread::sleep(Duration::from_millis(5)) }
    assert_eq!((site.many(), home.kept("count").as_str()), (0, "seen 2"), "four seconds are too short, and this start it is only seen");
    drop(p);
    let mut p = home.open(&site, MONDAY + 120);
    assert!(there(&p, "count"), "it stays until there is an answer");
    look(&mut p);
    assert_eq!(site.bodies(), [message(true, true, true)]);
}

#[test]
fn once_a_day_and_what_is_new_about_it() {
    let (site, home, mut p) = counted("days");
    look(&mut p);
    drop(p);
    let mut p = home.open(&site, MONDAY + DAY / 2 - 60);
    look(&mut p);
    assert_eq!(site.many(), 1, "the same day, also after another start");
    // The window stays open over midnight, and then somebody uses it.
    for (days, week, month) in [(1, false, false), (6, false, false), (7, true, false), (29, true, false), (30, false, true), (400, true, true)] {
        set(&mut p, MONDAY + days * DAY);
        look(&mut p);
        look(&mut p);
        assert_eq!(site.bodies().last().unwrap(), &message(false, week, month), "{days} days later");
    }
    assert_eq!(site.many(), 7);
}

#[test]
fn a_window_nobody_looks_at_is_not_used() {
    let (site, _home, mut p) = counted("behind");
    front(&mut p, false);
    set(&mut p, MONDAY + DAY);
    look(&mut p);
    assert_eq!(site.many(), 1, "left open behind the others");
    front(&mut p, true);
    look(&mut p);
    assert_eq!(site.bodies()[1..], [message(false, false, false)]);
}

#[test]
fn off_before_the_notice_is_answered() {
    let (site, home) = (Site::new(), Home::new("off"));
    let mut p = home.open(&site, MONDAY);
    p.click("count-no");
    p.wait(0.4);
    assert!(!there(&p, "count") && says(&p, "Counting is off"));
    look(&mut p);
    drop(p);
    let mut p = home.open(&site, MONDAY + 3 * DAY);
    look(&mut p);
    assert!(!there(&p, "count"));
    assert_eq!((site.many(), home.kept("count").as_str(), home.kept("counted").as_str()), (0, "no", ""));
}

#[test]
fn off_later_and_on_again() {
    let (site, home, mut p) = counted("later");
    let press = |p: &mut Page| { p.rt.state.over = Some(Over::Count); p.rt.invalidate(); p.wait(0.5); p.click("count-on"); p.wait(0.3) };
    p.rt.state.over = Some(Over::Count);
    p.rt.invalidate();
    p.wait(0.5);
    assert!(says(&p, &message(true, true, true)) && says(&p, "Sent on 1 June"), "what was sent, as it was sent");
    p.click("count-on");
    p.wait(0.3);
    assert!(says(&p, "Nothing is sent") && !says(&p, "\"version\""));
    p.rt.state.over = None;
    set(&mut p, MONDAY + DAY);
    look(&mut p);
    assert_eq!((site.many(), home.kept("count").as_str(), home.kept("counted").as_str()), (1, "no", ""), "not even that it was turned off");
    press(&mut p);
    look(&mut p);
    assert_eq!((site.many(), home.kept("count").as_str()), (1, "yes 2"), "this day is over");
    assert!(says(&p, "tomorrow at the earliest"));
    set(&mut p, MONDAY + 2 * DAY);
    look(&mut p);
    assert_eq!(site.bodies()[1..], [message(false, false, false)], "and it is never new again");
}

#[test]
fn without_internet_it_tries_a_few_times() {
    let (site, home) = (Site::new(), Home::new("offline"));
    // Nobody listens there.
    let nowhere = { let d = std::net::TcpListener::bind("127.0.0.1:0").unwrap(); format!("http://127.0.0.1:{}/count", d.local_addr().unwrap().port()) };
    let mut p = home.open_as(Some(nowhere), MONDAY, false);
    p.click("count-yes");
    look(&mut p);
    assert!(home.kept("counted").contains(" 1 "), "{}", home.kept("counted"));
    assert!(p.rt.state.trouble.is_none() && p.rt.state.toast.is_none(), "nobody is told");
    drop(p);
    let mut p = home.open(&site, MONDAY + 600);
    look(&mut p);
    assert_eq!(site.many(), 0, "not again after ten minutes");
    set(&mut p, MONDAY + 1_900);
    look(&mut p);
    assert_eq!(site.bodies(), [message(true, true, true)], "and it is still the first");
}

#[test]
fn only_204_counts_and_nothing_is_followed() {
    let (site, other, home) = (Site::new(), Site::new(), Home::new("refused"));
    let mut p = home.open(&site, MONDAY);
    site.says("500 Broken");
    p.click("count-yes");
    look(&mut p);
    for (i, says) in ["200 OK".to_owned(), format!("302 Found\r\nLocation: {}", other.place()), "429 Slow\r\nSet-Cookie: a=b".into(), "204 No Content".into(), "204 No Content".into()].into_iter().enumerate() {
        site.says(&says);
        set(&mut p, MONDAY + (i as i64 + 1) * 1_900);
        look(&mut p);
    }
    assert_eq!((site.many(), other.many()), (4, 0), "four times in a day, and nowhere else");
    set(&mut p, MONDAY + DAY);
    look(&mut p);
    assert_eq!(site.bodies(), vec![message(true, true, true); 5]);
    assert!(site.got.lock().unwrap().iter().all(|x| x.0.iter().all(|h| !h.to_lowercase().starts_with("cookie"))));
    look(&mut p);
    assert_eq!(site.many(), 5);
}

#[test]
fn a_site_that_hangs_holds_nobody_up() {
    let (site, home) = (Site::new(), Home::new("hangs"));
    site.says("");
    let mut p = home.open(&site, MONDAY);
    p.click("count-yes");
    p.rt.invalidate();
    p.rt.frame(61.0);
    let end = Instant::now() + Duration::from_secs(10);
    while site.many() == 0 { assert!(Instant::now() < end); std::thread::sleep(Duration::from_millis(2)) }
    let began = Instant::now();
    p.click("new");
    p.typed("Written while it hangs");
    assert!(began.elapsed() < Duration::from_secs(5) && says(&p, "Written while it hangs"));
    assert!(!count::quiet(&p.rt.state));
    // Turned off while it waits, and what comes back changes nothing.
    count::no(&mut p.rt.state);
    assert!(count::quiet(&p.rt.state));
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    assert_eq!((home.kept("count").as_str(), home.kept("counted").as_str()), ("no", ""));
}

#[test]
fn two_windows_count_once() {
    let (site, home) = (Site::new(), Home::new("two"));
    let mut a = home.open(&site, MONDAY);
    a.click("count-yes");
    assert!(a.rt.state.saver.settle(Duration::from_secs(60)));
    let mut b = home.open(&site, MONDAY);
    for p in [&mut a, &mut b] { p.rt.invalidate(); p.rt.frame(61.0); }
    still(&mut a);
    still(&mut b);
    look(&mut a);
    look(&mut b);
    assert_eq!(site.many(), 1);
    // One was turned off, and the other still thinks it is on.
    count::no(&mut a.rt.state);
    assert!(a.rt.state.saver.settle(Duration::from_secs(60)));
    set(&mut b, MONDAY + DAY);
    look(&mut b);
    assert_eq!((site.many(), home.kept("counted").as_str()), (1, ""));
}

#[test]
fn a_notice_in_another_window_never_undoes_an_answer() {
    let (site, home) = (Site::new(), Home::new("undo"));
    let (mut a, mut b) = (home.open(&site, MONDAY), home.open(&site, MONDAY));
    a.click("count-no");
    assert!(a.rt.state.saver.settle(Duration::from_secs(60)));
    b.wait(12.0);
    let end = Instant::now() + Duration::from_secs(5);
    while b.rt.state.count.said != Said::Seen && Instant::now() < end { b.wait(0.1) }
    std::thread::sleep(Duration::from_millis(200));
    assert!(b.rt.state.saver.settle(Duration::from_secs(60)));
    assert_eq!(home.kept("count"), "no");
}

#[test]
fn a_clock_that_goes_backwards() {
    let (site, _home, mut p) = counted("clock");
    set(&mut p, MONDAY - 40 * DAY);
    look(&mut p);
    assert_eq!(site.many(), 1, "it was ahead, and nothing is said twice");
    set(&mut p, MONDAY - 39 * DAY);
    look(&mut p);
    assert_eq!(site.bodies()[1..], [message(false, false, false)], "from the next day it goes on");
}

#[test]
fn copies_that_are_never_counted() {
    let (site, home) = (Site::new(), Home::new("never"));
    for (place, barred, words) in [(None, false, "built from the code"), (Some(site.place()), true, "DO_NOT_TRACK is set")] {
        let mut p = home.open_as(place, MONDAY, barred);
        assert!(!there(&p, "count"), "nothing to ask about");
        count::yes(&mut p.rt.state, &mut rune::Tx::default());
        look(&mut p);
        p.rt.state.over = Some(Over::Count);
        p.rt.invalidate();
        p.wait(0.5);
        assert!(says(&p, words) && !there(&p, "count-on"));
    }
    assert_eq!(site.many(), 0);
}

#[test]
fn the_notice_waits_for_the_first_note_and_works_with_keys() {
    let site = Site::new();
    // The very first screen has no notice.
    let mut p = Page::new(App::new(Box::new(Sqlite::in_memory().unwrap())));
    count::begin(&mut p.rt.state, Some(site.place()), false);
    p.rt.invalidate();
    p.wait(1.0);
    assert!(p.rt.state.first() && !there(&p, "count"));
    let home = Home::new("keys");
    let mut p = home.open(&site, MONDAY);
    for _ in 0..80 {
        if p.rt.elements().iter().any(|e| e.focused && e.key.as_deref() == Some("count-no")) { break }
        p.key(Key::Tab);
    }
    p.key(Key::Enter);
    p.wait(0.3);
    assert_eq!(p.rt.state.count.said, Said::No);
}

#[test]
fn what_we_count_is_found_and_in_the_menu() {
    let (site, home) = (Site::new(), Home::new("found"));
    let mut p = home.open(&site, MONDAY);
    p.click("count-see");
    p.wait(0.5);
    assert!(says(&p, "What we count") && says(&p, &message(true, true, true)) && says(&p, "Nothing was sent yet"));
    p.key(Key::Escape);
    p.wait(0.5);
    p.click("sync-state");
    p.wait(0.5);
    assert!(says(&p, &format!("Sandstone {}", sandstone::update::VERSION)));
    p.click("m-count");
    p.wait(0.5);
    assert!(matches!(p.rt.state.over, Some(Over::Count)) && p.rt.state.menu.is_none());
    assert_eq!(site.many(), 0);
}

/// Packing for people turns it on, and packing for this computer doesn't.
#[test]
fn only_what_we_pack_for_people_is_counted() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let read = |f: &str| std::fs::read_to_string(root.join(f)).unwrap();
    let line = read("bin/pack").lines().find(|l| l.contains("SANDSTONE_COUNT")).unwrap().to_owned();
    let run = |own: &str| {
        let out = std::process::Command::new("sh").arg("-euc").arg(format!("{line}; echo \"${{SANDSTONE_COUNT:-none}}\"")).env("OWN", own).env("SANDSTONE_COUNT", "http://127.0.0.1:1").output().unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    assert_eq!((run("").as_str(), run("1").as_str()), ("https://usesandstone.com/count", "none"));
    assert!(read("bin/mac").contains("OWN=1 MAC_KINDS"));
    assert!(option_env!("SANDSTONE_COUNT").is_none(), "tests are never counted");
}

/// Somebody is there for so long, with a key or a move every minute.
fn uses(p: &mut Page, minutes: usize) {
    for _ in 0..minutes { p.rt.invalidate(); p.rt.frame(60.0); }
    still(p);
    // What was used is written on a thread of its own.
    std::thread::sleep(Duration::from_millis(60));
}

#[test]
fn how_long_and_which_apps_on_the_day_before() {
    let (site, home, mut p) = counted("used");
    assert_eq!(site.last(), r#"5,"minutes":0,"apps":[],"age":"week"}"#);
    p.rt.update(|s, tx| { s.open_app(sandstone::apps::Id::Kanban, tx); s.open_app(sandstone::apps::Id::Calendar, tx); s.open_app(sandstone::apps::Id::Kanban, tx) });
    uses(&mut p, 32);
    // Nobody is there for an hour, and then it is behind other windows.
    p.rt.state.count.idle = Some(3_600.0);
    p.rt.invalidate();
    p.rt.frame(3_600.0);
    p.rt.state.count.idle = None;
    front(&mut p, false);
    uses(&mut p, 50);
    drop(p);
    let mut p = home.open(&site, MONDAY + 8 * DAY);
    look(&mut p);
    assert_eq!(site.last(), r#"5,"minutes":35,"apps":["calendar","kanban"],"age":"month"}"#);
    // That was said, and isn't said again.
    drop(p);
    let mut p = home.open(&site, MONDAY + 40 * DAY);
    p.rt.state.over = Some(Over::Count);
    look(&mut p);
    assert_eq!(site.many(), 3);
    assert!(site.last().ends_with(r#""apps":[],"age":"older"}"#), "{}", site.last());
    p.wait(0.5);
    assert!(says(&p, &site.all()[2]), "the window shows every letter of it");
    let mut names: Vec<String> = Vec::new();
    for m in site.all() {
        let v = rune_json::parse_owned(&m).unwrap();
        let rune_json::Value::Object(o) = &v else { panic!("{m}") };
        names.extend(o.iter().map(|(k, _)| k.to_string()));
    }
    names.sort();
    names.dedup();
    assert_eq!(names, ["age", "apps", "minutes", "month", "new", "notes", "system", "version", "week"], "nothing else is ever in there");
}

#[test]
fn others_do_not_count_as_somebody_here() {
    let (site, home, mut p) = counted("others");
    uses(&mut p, 10);
    // Somebody else writes for an hour. The window looks each time, and nobody touches it.
    for minute in 1..=60 {
        p.rt.state.count.idle = Some(minute as f64 * 60.0);
        uses(&mut p, 1);
    }
    p.rt.state.count.idle = Some(0.0);
    uses(&mut p, 5);
    front(&mut p, false);
    uses(&mut p, 1);
    drop(p);
    let mut p = home.open(&site, MONDAY + DAY);
    look(&mut p);
    assert!(site.last().contains(r#""minutes":20,"#), "10, 3 and 5 are 18, and it says {}", site.last());
}

#[test]
fn a_number_of_notes_is_rounded() {
    let (site, home) = (Site::new(), Home::new("round"));
    let mut db = Sqlite::open(&home.file()).unwrap();
    let mut had = 1;
    for (day, (many, said)) in [(9, 10), (38, 40), (104, 100), (105, 110), (417, 420)].into_iter().enumerate() {
        for id in had + 1..=many { db.save(&Save { head: Head { id, title: "Secret".into(), created: 1, edited: 1, ..Head::default() }, changes: Default::default() }).unwrap() }
        had = many;
        let mut p = home.open(&site, MONDAY + day as i64 * DAY);
        if day == 0 { p.click("count-yes") }
        look(&mut p);
        assert!(site.last().starts_with(&format!("{said},")), "{many} notes are said as {}", site.last());
    }
    // One in the Trash isn't counted.
    let head = Head { id: 417, title: "Secret".into(), created: 1, edited: 1, trashed: Some(1), ..Head::default() };
    for id in 410..=417 { db.save(&Save { head: Head { id, ..head.clone() }, changes: Default::default() }).unwrap() }
    let mut p = home.open(&site, MONDAY + 6 * DAY);
    look(&mut p);
    assert!(site.last().starts_with("410,"), "{}", site.last());
    assert!(!site.all().concat().contains("Secret"));
}

#[test]
fn who_said_yes_to_less_is_asked_again() {
    for (before, asked) in [("yes", true), ("seen", true), ("no", false)] {
        let (site, home) = (Site::new(), Home::new(&format!("again-{before}")));
        let mut db = Sqlite::open(&home.file()).unwrap();
        db.put_setting("count", before).unwrap();
        if before != "no" { db.put_setting("counted", &format!("last {}\nsent {{}}\n", MONDAY / DAY - 1)).unwrap() }
        let mut p = home.open(&site, MONDAY);
        look(&mut p);
        p.wait(0.3);
        assert_eq!(there(&p, "count"), asked, "after {before}");
        assert_eq!(site.many(), 0, "nothing goes out before they saw what is new in it");
        assert_eq!(home.kept("used"), "", "and nothing is kept for it");
        if asked {
            p.click("count-yes");
            look(&mut p);
            assert_eq!(site.bodies(), [message(false, true, true)], "it isn't a new copy");
        }
    }
}

#[test]
fn turned_off_nothing_of_what_was_used_stays() {
    let (site, home, mut p) = counted("forgets");
    p.rt.update(|s, tx| s.open_app(sandstone::apps::Id::Kanban, tx));
    uses(&mut p, 10);
    assert!(home.kept("used").contains("kanban"));
    p.rt.update(|s, _| count::no(s));
    uses(&mut p, 10);
    p.rt.update(|s, tx| s.open_app(sandstone::apps::Id::Calendar, tx));
    uses(&mut p, 5);
    assert_eq!((home.kept("used"), home.kept("counted"), site.many()), (String::new(), String::new(), 1));
}
