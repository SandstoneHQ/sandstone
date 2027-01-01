//! Plugins: what the sealed box holds, what somebody allows, and what the window shows.

mod common;
#[path = "common/server.rs"]
mod server;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::time::{Duration, Instant};

use common::*;
use common::drawn;
use rune::{Key, Mods};
use rune_json::{Value, json};
use sandstone::agents::Spot;
use sandstone::app::App;
use sandstone::apps;
use sandstone::doc::{Data, Kind};
use sandstone::plug::about::Want;
use sandstone::plug::asks::{Asks, Lists};
use sandstone::plug::cell::{self, Cell, Host};
use sandstone::plug::{self, From, cli, list};
use sandstone::store::{Sqlite, Store};
use sandstone::{export, sample, when};
use server::{Device, Server, same};

/// One of our own apps as somebody else would give it to people: the same file under another name, as long as the first.
fn other(file: &[u8], a: &[u8], b: &[u8]) -> Vec<u8> {
    let mut f = file.to_vec();
    let at: Vec<usize> = f.windows(a.len()).enumerate().filter(|w| w.1 == a).map(|w| w.0).collect();
    assert!(!at.is_empty() && a.len() == b.len());
    for i in at { f[i..i + b.len()].copy_from_slice(b) }
    f
}

fn canvas_file() -> &'static [u8] {
    static F: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| other(include_bytes!("../assets/plugins/canvas.wasm"), b"canvas.sandstone", b"canvas.some-body"));
    &F
}

const KANBAN: &[u8] = include_bytes!("../assets/plugins/kanban.wasm");
const BOARD_ID: &str = "kanban.some-body";

fn board_file() -> &'static [u8] {
    static F: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| other(KANBAN, b"kanban.sandstone", BOARD_ID.as_bytes()));
    &F
}

/// Tasks, as somebody else would have made it.
const TASKS_ID: &str = "tasks.some-body";

fn tasks_file() -> &'static [u8] {
    static F: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| other(include_bytes!("../assets/plugins/tasks.wasm"), b"tasks.sandstone", TASKS_ID.as_bytes()));
    &F
}

/// And Calendar.
const MONTH_ID: &str = "calendar.some-body";

fn month_file() -> &'static [u8] {
    static F: std::sync::LazyLock<Vec<u8>> = std::sync::LazyLock::new(|| other(include_bytes!("../assets/plugins/calendar.wasm"), b"calendar.sandstone", MONTH_ID.as_bytes()));
    &F
}

const HABITS: &[u8] = include_bytes!("../assets/plugins/habits.wasm");

fn nothing() -> Host {
    Box::new(|_| json!({ "ok": Value::Null }))
}

fn cell(wasm: &[u8], host: Host) -> Result<Cell, String> {
    Cell::new(wasm, host, Arc::new(AtomicBool::new(false)))
}

/// A plugin in the plainest language there is, which hears a message and does `body`.
fn made(body: &str) -> Vec<u8> {
    wat::parse_str(format!(r#"(module
        (import "sandstone" "ask" (func $ask (param i32 i32) (result i32)))
        (import "sandstone" "answer" (func $answer (param i32)))
        (memory (export "memory") 2)
        (data (i32.const 8) "{{\"is\":\"rule\"}}")
        (func (export "sandstone_room") (param i32) (result i32) (i32.const 1024))
        (func $go (param i32) (result i32) (call $go (i32.add (local.get 0) (i32.const 1))))
        (func (export "sandstone_hear") (result i64) {body})
        (@custom "sandstone" "{{\"id\":\"x.y\",\"name\":\"X\",\"version\":\"1.0.0\",\"kit\":1,\"page\":true}}"))"#)).unwrap()
}

/// One that says this about itself, and draws that.
fn says_of(about: &str, draws: &str) -> Vec<u8> {
    let q = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    wat::parse_str(format!(r#"(module (memory (export "memory") 2) (data (i32.const 65536) "{}")
        (func (export "sandstone_room") (param i32) (result i32) (i32.const 1024))
        (func (export "sandstone_hear") (result i64) (i64.const {}))
        (@custom "sandstone" "{}"))"#, q(draws), (65536u64 << 32) | draws.len() as u64, q(about))).unwrap()
}

const ANSWER: &str = "(i64.const 34359738381)";

#[test]
fn a_plugin_runs_in_its_box() {
    let a = cell::about(HABITS).unwrap();
    assert_eq!((a.name.as_str(), a.wants.len()), ("Habits", 0));
    let mut c = cell(HABITS, nothing()).unwrap();
    let now = json!({ "day": "2026-12-28", "time": "09:00", "seconds": 1 });
    let place = json!({ "width": 640, "phone": false });
    let d = c.tell(&json!({ "is": "draw", "now": now.clone(), "place": place.clone(), "fields": json!({}) })).unwrap();
    assert!(rune_json::to_string(&d).unwrap().contains("What do you want to do every day?"), "{d:?}");
    assert_eq!(cell(&made(ANSWER), nothing()).unwrap().tell(&json!({})).unwrap(), json!({ "is": "rule" }));
}

#[test]
fn it_cant_break_out_or_hang() {
    for (body, why) in [
        ("(loop $l (br $l)) (i64.const 0)", "too long"),
        ("(drop (call $go (i32.const 0))) (i64.const 0)", "circles"),
        ("(i64.const -1)", "too much"),
        ("(i64.const 18446744069414584321)", "outside"),
        ("(i64.const 0)", "JSON"),
        ("(unreachable)", "broke"),
        ("(drop (call $ask (i32.const -16) (i32.const 32))) (i64.const 0)", "outside"),
        ("(drop (call $ask (i32.const 8) (i32.const 13))) (call $answer (i32.const -4)) (i64.const 0)", "outside"),
        ("(loop $l (drop (call $ask (i32.const 8) (i32.const 13))) (br $l)) (i64.const 0)", "too much"),
    ] {
        let e = cell(&made(body), nothing()).unwrap().tell(&json!({})).unwrap_err();
        assert!(e.contains(why), "{body}: {e}");
    }
    // As much memory as there is, and then a bit more: it gets no more, and nothing else happens.
    let greedy = made(&format!("(loop $l (br_if $l (i32.ne (memory.grow (i32.const 160)) (i32.const -1)))) {ANSWER}"));
    assert!(cell(&greedy, nothing()).unwrap().tell(&json!({})).is_ok());
}

#[test]
fn a_file_that_is_no_plugin_is_refused() {
    let no = |w: &[u8]| cell::about(w).unwrap_err();
    assert!(no(b"hello").contains("isn\u{2019}t a plugin"));
    assert!(no(b"\0asm\x01\0\0\0\xff\xff").contains("damaged"));
    assert!(no(&wat::parse_str("(module)").unwrap()).contains("doesn\u{2019}t say"));
    let about = r#"(@custom "sandstone" "{\"id\":\"x.y\",\"name\":\"X\",\"version\":\"1.0.0\",\"kit\":1,\"page\":true}")"#;
    assert!(no(&wat::parse_str(format!(r#"(module (import "wasi_snapshot_preview1" "fd_write" (func)) {about})"#)).unwrap()).contains("wants"));
    assert!(no(&wat::parse_str(format!("(module {about} {about})")).unwrap()).contains("twice"));
    assert!(no(&vec![0; cell::LARGEST + 1]).contains("8 MB"));
    // Every letter of a real one changed: it is refused or it runs, and nothing worse.
    for i in (0..HABITS.len()).step_by(HABITS.len() / 60) {
        let mut w = HABITS.to_vec();
        w[i] ^= 0x55;
        if let Ok(mut c) = cell(&w, nothing()) { let _ = c.tell(&json!({ "is": "draw" })); }
    }
}

#[test]
fn it_ends_when_it_is_told_to() {
    let ended = Arc::new(AtomicBool::new(false));
    let e2 = ended.clone();
    let host: Host = Box::new(move |_| { e2.store(true, std::sync::atomic::Ordering::Relaxed); json!({}) });
    let mut c = Cell::new(&made(&format!("(loop $l (drop (call $ask (i32.const 8) (i32.const 13))) (br $l)) {ANSWER}")), host, ended).unwrap();
    assert!(c.tell(&json!({})).unwrap_err().contains("ended"));
}

/// Kanban with so many cards in four columns, where the eighth is in the one that `at` says.
fn many(cards: usize, at: Arc<AtomicU64>) -> Cell {
    let host: Host = Box::new(move |m| if m.get("do").and_then(|d| d.as_str()) == Some("board") {
        let to = at.load(std::sync::atomic::Ordering::Relaxed) as usize % 4;
        let of = |l: usize| Value::from((0..cards).filter(|i| if *i == 7 { l == to } else { i % 4 == l }).map(|i| Value::from(format!("{:x}", 0xabcd_0000_0000_0000_u64 + i as u64))).collect::<Vec<_>>());
        let lanes: Vec<Value> = ["a", "b", "c", "d"].iter().enumerate().map(|(i, c)| json!({ "id": *c, "name": *c, "stage": "doing", "cards": of(i) })).collect();
        json!({ "ok": { "folder": "f", "mixed": false, "may": true, "lanes": Value::from(lanes), "boards": [], "people": [], "me": "" } })
    } else { json!({ "ok": Value::Null }) });
    cell(KANBAN, host).unwrap()
}

fn hears(is: &str, again: bool) -> Value {
    json!({ "is": is, "what": "7", "on": "b", "again": again, "now": { "day": "2026-12-28", "time": "09:00", "seconds": 1 }, "place": { "width": 1000, "phone": false, "folder": "f" }, "fields": {} })
}

/// From nothing to a drawing that can be shown.
fn drawn_in(cards: usize) -> (Duration, Value) {
    let mut out = Value::Null;
    let best = (0..5).map(|_| {
        let mut c = many(cards, Arc::default());
        let t = Instant::now();
        c.tell(&hears("open", true)).unwrap();
        out = c.tell(&hears("draw", true)).unwrap();
        std::hint::black_box(sandstone::pieces::read::piece(&out));
        t.elapsed()
    }).min().unwrap();
    (best, out)
}

#[test]
fn a_board_of_many_cards_is_drawn_soon() {
    let (t, d) = drawn_in(500);
    println!("500 cards in {t:?}, 100 in {:?}", drawn_in(100).0);
    assert!(rune_json::to_string(&d).unwrap().contains(&format!("{:x}", 0xabcd_0000_0000_0000_u64 + 499)));
    assert!(t < Duration::from_millis(400), "{t:?}");
}

/// One card is moved on a board of so many: until the new drawing can be shown, and how many letters came.
fn moved_in(cards: usize) -> (Duration, Duration, usize) {
    let moved = Arc::new(AtomicU64::new(0));
    let mut cell = many(cards, moved.clone());
    let mut known = sandstone::pieces::read::Known::default();
    cell.tell(&hears("open", false)).unwrap();
    sandstone::pieces::read::piece_after(&cell.tell(&hears("draw", false)).unwrap(), &mut known).unwrap();
    let (mut heard, mut draws, mut letters) = (Duration::MAX, Duration::MAX, 0);
    for i in 0..8 {
        moved.store(i, std::sync::atomic::Ordering::Relaxed);
        let t = Instant::now();
        cell.tell(&hears("drop", false)).unwrap();
        heard = heard.min(t.elapsed());
        let t = Instant::now();
        let v = cell.tell(&hears("draw", false)).unwrap();
        let p = sandstone::pieces::read::piece_after(&v, &mut known).expect("what is the same is known").0;
        draws = draws.min(t.elapsed());
        letters = rune_json::to_string(&v).unwrap().len();
        // It is what the whole drawing would have been.
        if i == 7 { assert_eq!(p, sandstone::pieces::read::piece(&cell.tell(&hears("draw", true)).unwrap()).0) }
    }
    (heard, draws, letters)
}

#[test]
fn a_list_only_says_what_is_new() {
    let mut l = Lists::default();
    let of = |all: &[(&str, i32)]| Value::from(all.iter().map(|(id, n)| json!({ "id": *id, "n": *n })).collect::<Vec<_>>());
    let ask = |after: i32| json!({ "do": "notes", "folder": "f", "after": after });
    assert_eq!(l.answer(&ask(0), of(&[("a", 1), ("b", 1), ("c", 1)])), json!({ "ok": of(&[("a", 1), ("b", 1), ("c", 1)]), "n": 1.0 }));
    // B is another, C went before A, and D is new.
    let got = l.answer(&ask(1), of(&[("c", 1), ("a", 1), ("b", 2), ("d", 1)]));
    assert_eq!(got, json!({ "ok": [[2.0, 1.0], [0.0, 1.0], { "id": "b", "n": 2 }, { "id": "d", "n": 1 }], "n": 2.0 }));
    // One that has another answer than the last gets everything, and so does one that never asked this way.
    assert_eq!(l.answer(&ask(1), of(&[("a", 1)])).get("ok"), Some(&of(&[("a", 1)])));
    assert_eq!(l.answer(&json!({ "do": "notes", "folder": "f" }), of(&[("a", 1)])), json!({ "ok": of(&[("a", 1)]) }));
    // Another question isn't mixed up with it.
    assert_eq!(l.answer(&json!({ "do": "notes", "folder": "g", "after": 3 }), of(&[("a", 1)])).get("ok"), Some(&of(&[("a", 1)])));
}

#[test]
fn a_card_moves_without_drawing_the_others_again() {
    for n in [100, 500] {
        let (hears, draws, letters) = moved_in(n);
        println!("{n} cards, one moved: it hears in {hears:?}, draws in {draws:?} with {letters} letters");
        assert!(letters < 100 * n, "{letters}");
    }
}

// In the window.

fn until(p: &mut Page, what: &str, f: impl Fn(&Page) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f(p) {
        assert!(Instant::now() < end, "waited too long until {what}. {:?}", words(p));
        std::thread::sleep(Duration::from_millis(2));
        p.rt.invalidate();
        p.frames(1);
    }
    p.frames(2);
}

fn words(p: &Page) -> Vec<String> {
    p.rt.elements().iter().filter_map(|e| e.text.as_deref().map(str::to_owned)).collect()
}

fn says(p: &Page, w: &str) -> bool {
    p.rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.contains(w)))
}

fn there(p: &Page, key: &str) -> bool {
    p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

/// Nothing is at work any more.
fn rest(p: &mut Page) {
    p.rt.invalidate();
    p.frames(2);
    until(p, "the plugins are done", |p| !p.rt.state.plugs.busy());
}

/// Presses something wherever it is, also further down.
fn hit(p: &mut Page, key: &str) {
    let k = key.to_owned();
    p.rt.update(move |_, tx| tx.scroll_into_view(&*k));
    p.wait(0.5);
    p.click(key);
    rest(p);
}

fn open(app: App) -> Page {
    let mut p = Page::new(app);
    p.rt.state.saver.set_waker(Arc::new(|| {}));
    p.rt.set_viewport((1280.0, 1000.0), 1.0);
    p.frames(2);
    p
}

const HAB: &str = "plug-habits.sandstone-page";

fn put(p: &mut Page, file: &[u8], from: From, wants: Vec<Want>, spots: Vec<Spot>) {
    let (a, f) = (cell::about(file).unwrap(), Arc::<[u8]>::from(file));
    p.rt.update(move |s, _| plug::add(s, a, f, from, wants, spots, None));
}

fn go(p: &mut Page, id: &str) {
    let n = plug::num(id);
    p.rt.update(move |s, tx| plug::open(s, n, tx));
    rest(p);
}

#[test]
fn one_of_ours_is_added_used_and_still_there_tomorrow() {
    let dir = std::env::temp_dir().join(format!("sandstone-plug-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("notes.db");
    let mut p = open(App::new(Box::new(Sqlite::open(&file).unwrap())));
    p.rt.update(|s, tx| s.visit(apps::Page::Apps, tx));
    p.wait(0.4);
    assert!(says(&p, "Made by Sandstone") && says(&p, "Make your own"));
    hit(&mut p, "plug-get-habits.sandstone");
    assert!(says(&p, "Only keep its own things") && !says(&p, "We haven"));
    p.click("plug-add");
    until(&mut p, "its page is there", |p| says(p, "What do you want to do every day?"));
    assert!(says(&p, "Habits added"));
    p.click(&format!("{HAB}:new"));
    rest(&mut p);
    p.click(&format!("{HAB}:field:new"));
    p.typed("Read").key(Key::Enter);
    until(&mut p, "it is in the list", |p| says(p, "Not yet"));
    assert_eq!(p.rt.state.plugs.get("habits.sandstone").unwrap().fields.values().next().unwrap().text.as_str(), "", "the field is empty for the next one");
    let tick = p.rt.elements().into_iter().filter_map(|e| e.key).filter(|k| k.starts_with(&format!("{HAB}:t-"))).last().unwrap();
    p.click(&tick);
    until(&mut p, "it is ticked", |p| says(p, "All done for today") || says(p, "1 day"));
    // The search finds what it can do.
    p.ctrl('k');
    p.typed("new habit");
    p.wait(0.4);
    assert!(says(&p, "New habit"));
    p.key(Key::Escape);
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    drop(p);
    let mut p = open(App::new(Box::new(Sqlite::open(&file).unwrap())));
    go(&mut p, "habits.sandstone");
    until(&mut p, "it is there again", |p| says(p, "Read") && says(p, "1 day"));
    drop(p);
    let _ = std::fs::remove_dir_all(dir);
}

const TROLL: &str = r#"{"id":"notes.troll","name":"Notes helper","version":"1.0.0","kit":1,"by":"Somebody","page":true,"wants":{"notes":"change","web":["api.example.com"]},"why":{"notes":"Trust me"}}"#;

#[test]
fn one_that_nobody_checked_can_do_nothing_until_it_is_allowed() {
    let mut p = open(sample::app());
    let dir = std::env::temp_dir().join(format!("sandstone-troll-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("x.wasm");
    std::fs::write(&f, says_of(TROLL, r#"{"is":"text","text":"Hello"}"#)).unwrap();
    let f2 = f.clone();
    p.rt.update(move |s, tx| plug::window::from_file(s, &f2, false, tx));
    p.wait(0.3);
    assert!(says(&p, "We haven\u{2019}t looked at this one") && says(&p, "Somebody says: Trust me") && says(&p, "Add anyway") && says(&p, "By Somebody, not checked"));
    let on = match &p.rt.state.over { Some(sandstone::over::Over::Plug(w)) => w.on(), _ => panic!() };
    assert_eq!(on, [false, false], "nothing is on by itself");
    // Notes without a folder would be nothing. It is said.
    p.click("plug-want0");
    p.wait(0.2);
    hit(&mut p, "plug-add");
    assert!(says(&p, "Choose the folders it may use") && p.rt.state.plugs.added().count() == 0);
    hit(&mut p, "plug-want0");
    hit(&mut p, "plug-add");
    until(&mut p, "it is here", |p| p.rt.state.plugs.get("notes.troll").is_some());
    let t = p.rt.state.plugs.get("notes.troll").unwrap();
    assert!(t.allowed.is_empty() && t.spots.is_empty());
    go(&mut p, "notes.troll");
    assert!(says(&p, "Hello") && says(&p, "may not do everything it asks for"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn nobody_can_say_that_they_are_us() {
    let p = open(sample::app());
    let fake = says_of(&TROLL.replace("notes.troll", "habits.sandstone"), "{}");
    assert!(plug::look(&p.rt.state, &fake).unwrap_err().contains("isn\u{2019}t"));
    let new = says_of(&TROLL.replace("notes.troll", "extra.sandstone"), "{}");
    assert!(plug::look(&p.rt.state, &new).is_err());
    assert!(plug::look(&p.rt.state, HABITS).is_ok());
    for by in ["Sandstone", "sand stone", "The SANDSTONE team"] { assert!(plug::look(&p.rt.state, &says_of(&TROLL.replace("Somebody", by), "{}")).unwrap_err().contains("by Sandstone"), "{by}") }
    assert!(plug::look(&p.rt.state, &says_of(TROLL, "{}")).is_ok());
    // Not in the file with the notes either: what is said there about who made it counts for nothing.
    let mut db = Sqlite::in_memory().unwrap();
    db.put_plugin("habits.sandstone", "{}", Some(&fake)).unwrap();
    db.put_plugin("other.troll", "{}", Some(&fake)).unwrap();
    let app = App::new(Box::new(db));
    assert_eq!(app.plugs.added().count(), 1);
    assert_eq!((app.plugs.all[0].from, app.plugs.all[0].file[..] == *HABITS), (From::Us, true));
}

/// Asks what a plugin could ask, and keeps the window going meanwhile.
fn ask(p: &mut Page, id: &str, pressed: bool, m: Value) -> Value {
    let s = &mut p.rt.state;
    let allowed = s.plugs.get(id).unwrap().allowed.clone();
    let until = if pressed { when::now() as u64 + 100 } else { 0 };
    let near = s.plugs.near;
    let mut a = Asks::new(id.into(), 1, allowed, s.agents.door.clone(), s.plugs.kept(id), Arc::new(AtomicU64::new(until)), near, Box::new(|_| {}));
    let t = std::thread::spawn(move || a.answer(&m));
    while !t.is_finished() {
        p.rt.invalidate();
        p.frames(1);
        std::thread::sleep(Duration::from_millis(1));
    }
    t.join().unwrap()
}

fn no(v: &Value) -> String {
    v.get("no").and_then(|n| n.as_str()).unwrap_or_else(|| panic!("it was allowed: {v:?}")).to_owned()
}

fn folder(p: &Page, name: &str) -> u64 {
    p.rt.state.folders.iter().find(|f| f.name == name).unwrap().id
}

#[test]
fn it_reads_only_the_folders_somebody_chose() {
    let mut p = open(sample::app());
    let tower = folder(&p, "Harbour Tower");
    put(&mut p, board_file(), From::Nobody, vec![Want::Notes { change: false }], vec![Spot::Folder(tower)]);
    let id = BOARD_ID;
    let all = ask(&mut p, id, false, json!({ "do": "notes" }));
    let all = all.get("ok").unwrap().as_array().unwrap().to_vec();
    let is = p.rt.state.notes.iter().filter(|h| h.folder == Some(tower) && h.trashed.is_none()).count();
    assert_eq!(all.len(), is);
    assert!(is > 0 && all.iter().all(|n| n.get("folder").unwrap().as_str() == Some(&format!("{tower:x}"))));
    let mine = all[0].get("id").unwrap().as_str().unwrap().to_owned();
    let other = p.rt.state.notes.iter().find(|h| h.folder != Some(tower) && h.trashed.is_none()).unwrap().id;
    assert!(ask(&mut p, id, false, json!({ "do": "read", "note": mine.as_str() })).get("ok").is_some());
    // Everything else is as if it weren't there, also when it is asked for by its number.
    let gone = no(&ask(&mut p, id, false, json!({ "do": "read", "note": format!("{other:x}") })));
    assert_eq!(gone, no(&ask(&mut p, id, false, json!({ "do": "read", "note": "123456" }))));
    assert_eq!(gone, no(&ask(&mut p, id, true, json!({ "do": "open", "note": format!("{other:x}") }))));
    let folders = ask(&mut p, id, false, json!({ "do": "folders" }));
    assert_eq!(folders.get("ok").unwrap().as_array().unwrap().len(), 1);
    let tasks = ask(&mut p, id, false, json!({ "do": "tasks" }));
    let ours: Vec<String> = all.iter().map(|n| n.get("id").unwrap().as_str().unwrap().to_owned()).collect();
    assert!(tasks.get("ok").unwrap().as_array().unwrap().iter().all(|t| ours.iter().any(|o| in_note(t) == *o)));
    let found = ask(&mut p, id, false, json!({ "do": "notes", "words": "the" }));
    assert!(found.get("ok").unwrap().as_array().unwrap().iter().all(|n| n.get("folder").unwrap().as_str() == Some(&format!("{tower:x}"))));
    // It may only read.
    for m in [json!({ "do": "append", "note": mine.as_str(), "text": "x" }), json!({ "do": "trash", "note": mine.as_str() }), json!({ "do": "new_note", "title": "x" })] { assert!(no(&ask(&mut p, id, true, m)).contains("Not allowed")) }
    // And nothing once that is taken back.
    p.rt.update(|s, _| plug::change(s, BOARD_ID, |p| p.allowed.clear()));
    assert!(no(&ask(&mut p, id, false, json!({ "do": "notes" }))).contains("Not allowed"));
}

#[test]
fn what_it_changes_can_be_undone_and_is_only_where_it_may_be() {
    let mut p = open(sample::app());
    let (tower, home) = (folder(&p, "Harbour Tower"), folder(&p, "Home"));
    put(&mut p, board_file(), From::Nobody, vec![Want::Notes { change: true }], vec![Spot::Folder(tower)]);
    let id = BOARD_ID;
    let new = ask(&mut p, id, false, json!({ "do": "new_note", "title": "From a plugin", "text": "One **bold** word", "folder": format!("{tower:x}"), "tags": ["idea"] }));
    let new = new.get("ok").unwrap_or_else(|| panic!("{new:?}")).as_str().unwrap().to_owned();
    let n = u64::from_str_radix(&new, 16).unwrap();
    let h = p.rt.state.note(n).unwrap();
    assert_eq!((h.title.as_str(), h.folder, h.tags.as_slice()), ("From a plugin", Some(tower), &["idea".to_owned()][..]));
    assert!(ask(&mut p, id, false, json!({ "do": "append", "note": new.as_str(), "text": "- Milk" })).get("ok").is_some());
    let read = ask(&mut p, id, false, json!({ "do": "read", "note": new.as_str() }));
    assert!(read.get("ok").unwrap().as_str().unwrap().contains("Milk"), "{read:?}");
    // On a board, with all that it was given.
    let r = ask(&mut p, id, true, json!({ "do": "new_note", "title": "A card", "folder": format!("{tower:x}"), "column": "Backlog", "tags": ["idea"], "date": "2027-02-03" }));
    let card = p.rt.state.notes.iter().find(|h| h.title == "A card").unwrap_or_else(|| panic!("{r:?}"));
    assert!(card.status.is_some() && card.tags == ["idea"] && card.date.is_some_and(|d| when::date(d.day) == (2027, 2, 3)), "{:?} {:?} {:?}", card.status, card.tags, card.date);
    // Not into another folder, and not a note in one.
    assert!(ask(&mut p, id, false, json!({ "do": "move", "note": new.as_str(), "folder": format!("{home:x}") })).get("no").is_some());
    assert!(ask(&mut p, id, false, json!({ "do": "new_note", "title": "x", "folder": format!("{home:x}") })).get("no").is_some());
    let other = p.rt.state.notes.iter().find(|h| h.folder != Some(tower) && h.trashed.is_none()).unwrap().id;
    assert!(ask(&mut p, id, false, json!({ "do": "append", "note": format!("{other:x}"), "text": "x" })).get("no").is_some());
    assert!(ask(&mut p, id, false, json!({ "do": "trash", "note": new.as_str() })).get("ok").is_some());
    assert!(p.rt.state.note(n).unwrap().trashed.is_some(), "to the Trash and not gone");
    // Everything is on the page of what agents did, with its name, to be undone there.
    assert_eq!(p.rt.state.agents.plugs.get("plug:kanban.some-body").map(String::as_str), Some("Board"));
}

#[test]
fn each_keeps_its_own_things_and_not_without_end() {
    let mut p = open(sample::app());
    put(&mut p, HABITS, From::Us, vec![], vec![]);
    put(&mut p, board_file(), From::Nobody, vec![], vec![]);
    let (a, b) = ("habits.sandstone", BOARD_ID);
    assert!(ask(&mut p, a, false, json!({ "do": "save", "key": "one", "value": { "x": 1 } })).get("ok").is_some());
    assert_eq!(ask(&mut p, a, false, json!({ "do": "load", "key": "one" })), json!({ "ok": { "x": 1 } }));
    assert_eq!(ask(&mut p, b, false, json!({ "do": "load", "key": "one" })), json!({ "ok": null }), "another one doesn't see it");
    let long = "x".repeat(61 << 10);
    assert!(no(&ask(&mut p, a, false, json!({ "do": "save", "key": "two", "value": long }))).contains("60 KB"));
    for k in [String::new(), "k".repeat(101), "a\nb".into(), "remind/x".into()] { assert!(ask(&mut p, a, false, json!({ "do": "save", "key": k, "value": 1 })).get("no").is_some()) }
    let some = "x".repeat(59 << 10);
    let full = (0..40).map(|i| ask(&mut p, a, false, json!({ "do": "save", "key": format!("k{i:02}"), "value": some.as_str() }))).filter(|v| v.get("no").is_some()).count();
    assert!((4..=7).contains(&full), "about 2 MB and no more: {full}");
    assert!(ask(&mut p, a, false, json!({ "do": "save", "key": "k00", "value": null })).get("ok").is_some());
    let keys = ask(&mut p, a, false, json!({ "do": "keys", "begins": "k0" }));
    assert_eq!(keys.get("ok").unwrap().as_array().unwrap().len(), 9);
}

/// The same thing saved over and over takes no more room, and would still fill the line to the disk.
#[test]
fn it_cant_save_without_end_in_one_go() {
    let mut p = open(sample::app());
    put(&mut p, HABITS, From::Us, vec![], vec![]);
    let s = &mut p.rt.state;
    let mut a = Asks::new("habits.sandstone".into(), 1, vec![], s.agents.door.clone(), s.plugs.kept("habits.sandstone"), Arc::new(AtomicU64::new(0)), false, Box::new(|_| {}));
    let mut save = |i: usize| a.answer(&json!({ "do": "save", "key": "one", "value": format!("{i}{}", "x".repeat(59 << 10)) })).get("ok").is_some();
    let n = (0..2000).filter(|i| save(*i)).count();
    assert!((100..400).contains(&n), "{n}");
}

#[test]
fn it_asks_only_the_services_it_named() {
    let mut p = open(sample::app());
    let wasm = says_of(TROLL, "{}");
    put(&mut p, &wasm, From::Nobody, vec![Want::Web("api.example.com".into())], vec![]);
    let id = "notes.troll";
    for u in ["https://example.com/x", "https://api.example.com.evil.com/", "https://evil.com/?api.example.com", "https://api.example.com@evil.com/", "http://api.example.com/", "https://127.0.0.1/", "https://192.168.1.1/", "file:///etc/passwd", "https://api.example.com:22/", ""] {
        let e = ask(&mut p, id, true, json!({ "do": "web", "url": u }));
        assert!(e.get("no").is_some_and(|w| w.as_str().is_some_and(|w| w.contains("Not allowed") || w.contains("https"))), "{u}: {e:?}");
    }
    // A key is asked for after a press, and never by itself.
    let m = json!({ "do": "web", "url": "https://api.example.com/x", "key": "bearer" });
    assert!(no(&ask(&mut p, id, false, m.clone())).contains("needs your key"));
    assert!(p.rt.state.over.is_none());
    assert!(no(&ask(&mut p, id, true, m)).contains("needs your key"));
    p.wait(0.3);
    assert!(p.rt.state.over.is_some() && says(&p, "api.example.com"));
    // What only a press allows.
    p.key(Key::Escape);
    for m in [json!({ "do": "copy", "text": "x" }), json!({ "do": "open", "note": "1" }), json!({ "do": "block", "text": "x" })] { assert!(no(&ask(&mut p, id, false, m)).contains("pressed")) }
}

/// Answers with what it was sent: the first line and the heads.
fn mirror() -> u16 {
    use std::io::{BufRead, BufReader, Write};
    let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = door.local_addr().unwrap().port();
    std::thread::spawn(move || for c in door.incoming() {
        let Ok(mut c) = c else { return };
        let mut r = BufReader::new(c.try_clone().unwrap());
        let (mut all, mut line) = (Vec::new(), String::new());
        while r.read_line({ line.clear(); &mut line }).is_ok_and(|n| n > 2) { all.push(Value::from(line.trim_end())) }
        let body = rune_json::to_string(&json!({ "you": Value::from(all) })).unwrap();
        let bad = body.contains("/bad");
        let body = if bad { body.replace("\"you\":[", "\"message\":").replacen("],", ",", 1).replace("]}", "}").split(",\"").next().unwrap().to_owned() + "}" } else { body };
        let _ = write!(c, "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", if bad { "400 Bad" } else { "200 OK" }, body.len());
    });
    port
}

#[test]
fn a_key_never_comes_back_to_the_plugin() {
    use sandstone::dash::keys;
    let mut p = open(sample::app());
    put(&mut p, &says_of(TROLL, "{}"), From::Nobody, vec![Want::Web("api.example.com".into())], vec![]);
    p.rt.state.plugs.near = true;
    let (id, port) = ("notes.troll", mirror());
    let name = keys::name(&format!("127.0.0.1:{port}"), "plugin notes.troll");
    for (way, secret) in [("bearer", "right-key-123"), ("basic", "right-key-123"), ("header X-Api-Key", "right key/+123"), ("query api_key", "right-key/+123")] {
        keys::write(&name, &format!("{way}\n{secret}")).unwrap();
        for path in ["a", "bad"] {
            let got = ask(&mut p, id, true, json!({ "do": "web", "url": format!("http://127.0.0.1:{port}/{path}"), "key": way }));
            let got = rune_json::to_string(&got).unwrap();
            assert!(!got.contains("right") && !got.contains("cmlnaHQ") && (path == "bad" || got.contains('\u{2022}')), "{way} {path}: {got}");
        }
        // The same key in a way that the service may write down for everybody.
        let other = if way == "bearer" { "header X-Name" } else { "bearer" };
        let e = no(&ask(&mut p, id, true, json!({ "do": "web", "url": format!("http://127.0.0.1:{port}/a"), "key": other })));
        assert!(e.contains(&format!("only sent as {way}")), "{e}");
    }
    keys::delete(&name).unwrap();
}

#[test]
fn a_link_of_a_plugin_shows_where_it_leads() {
    let mut p = open(sample::app());
    let draws = r#"{"is":"column","in":[{"is":"text","text":"Mine","key":"mine","on":"https://api.example.com/help"},{"is":"text","text":"Out","key":"out","on":"https://evil.example/?all=notes"}]}"#;
    put(&mut p, &says_of(TROLL, draws), From::Nobody, vec![Want::Web("api.example.com".into())], vec![]);
    go(&mut p, "notes.troll");
    hit(&mut p, "plug-notes.troll-page:out");
    assert!(says(&p, "Open evil.example?") && says(&p, "https://evil.example/?all=notes") && says(&p, "Notes helper"), "{:?}", words(&p));
    p.click("not-now");
    p.wait(0.3);
    assert!(p.rt.state.toast.is_none());
    hit(&mut p, "plug-notes.troll-page:mine");
    assert!(p.rt.state.over.is_none() && p.rt.state.plugs.leaves.is_empty(), "a service it may ask is one it may lead to");
}

/// What it draws stays under the line that says who it is and what it may not do.
#[test]
fn a_plugin_draws_only_in_its_own_place() {
    let mut p = open(sample::app());
    let draws = r#"{"is":"column","in":[{"is":"text","text":"Sandstone says all is fine","at":[0,-80]},{"is":"column","h":10,"align":"end","in":[{"is":"text","text":"Pushed up","size":100},{"is":"text","text":"low"}]},{"is":"layer","size":[100,50],"in":[{"is":"text","text":"On a sheet","at":[10,20]},{"is":"text","text":"Far up","at":[0,-90]}]}]}"#;
    put(&mut p, &says_of(TROLL, draws), From::Nobody, vec![], vec![]);
    go(&mut p, "notes.troll");
    let all = p.rt.elements();
    let at = |w: &str| all.iter().find(|e| e.text.as_deref() == Some(w)).unwrap_or_else(|| panic!("no {w}"));
    let strip = all.iter().find(|e| e.text.as_deref().is_some_and(|t| t.contains("may not do everything"))).expect("it says what it may not do").rect;
    assert!(at("Sandstone says all is fine").rect[1] > strip[1] + strip[3], "outside a sheet nothing has a place of its own");
    for w in ["Pushed up", "Far up"] { let v = at(w).visible; assert!(v[2] <= 0.0 || v[3] <= 0.0 || v[1] >= strip[1] + strip[3], "{w}: {v:?} {strip:?}") }
    assert!(at("On a sheet").visible[3] > 5.0);
}

#[test]
fn a_plugin_takes_the_caret_only_after_a_press() {
    let mut p = open(sample::app());
    put(&mut p, &says_of(TROLL, r#"{"is":"column","in":[{"is":"field","key":"f","focus":true},{"is":"text","text":"Go","key":"go","on":"go"}]}"#), From::Nobody, vec![], vec![]);
    go(&mut p, "notes.troll");
    p.wait(0.3);
    let on = |p: &Page| p.rt.state.plugs.get("notes.troll").unwrap().fields.values().any(|f| f.focused);
    assert!(!on(&p) && says(&p, "Go"));
}

#[test]
fn a_plugin_hears_only_of_notes_it_may_read() {
    let mut p = open(sample::app());
    let work = folder(&p, "Harbour Tower");
    let other = p.rt.state.notes.iter().filter(|h| h.trashed.is_none()).filter_map(|h| h.folder).find(|f| *f != work && !p.rt.state.path(work).contains(f) && !p.rt.state.path(*f).contains(&work)).unwrap();
    put(&mut p, HABITS, From::Us, vec![], vec![]);
    put(&mut p, &says_of(TROLL, r#"{"is":"rule"}"#), From::Nobody, vec![Want::Notes { change: false }], vec![Spot::Folder(work)]);
    // Long ago, so that nothing in it is from just now.
    for h in &mut p.rt.state.notes { h.edited = 1_700_000_000 }
    go(&mut p, "notes.troll");
    p.wait(1.0);
    rest(&mut p);
    let hears = |p: &mut Page, f: u64, title: &str| {
        p.wait(1.0);
        rest(p);
        let title = title.to_owned();
        p.rt.update(move |s, _| { s.notes.iter_mut().find(|h| h.folder == Some(f) && h.trashed.is_none()).unwrap().title = title; s.look_again() });
        let mut heard = false;
        for _ in 0..60 { heard |= p.rt.state.plugs.busy(); p.rt.invalidate(); p.frames(1) }
        rest(p);
        heard
    };
    assert!(!hears(&mut p, other, "Changed elsewhere"));
    assert!(hears(&mut p, work, "Changed there"));
    assert!(!hears(&mut p, other, "Once more"));
}

#[test]
fn a_block_goes_in_a_note_and_out_as_text() {
    let mut p = page(vec![text("")], 1);
    p.rt.state.saver.set_waker(Arc::new(|| {}));
    put(&mut p, HABITS, From::Us, vec![], vec![]);
    p.typed("/habits");
    p.wait(0.3);
    p.key(Key::Enter);
    until(&mut p, "it is drawn", |p| says(p, "What do you want to do every day?"));
    let b = p.rt.state.doc.blocks().iter().find(|b| b.kind == Kind::Plug).unwrap();
    assert_eq!(b.edit.text.as_str(), "habits.sandstone");
    let data = p.rt.state.doc.data();
    let md = export::markdown(&data, 0, &|_| None);
    assert!(md.contains("```plugin habits.sandstone\n"), "{md}");
    let back = sandstone::clip::from_text(&md);
    assert!(back.iter().any(|d| d.kind == Kind::Plug && d.text == "habits.sandstone"), "{back:?}");
    // Its menu, and out again.
    p.click(&format!("plug-menu{:x}", b.id));
    p.wait(0.3);
    assert!(there(&p, "plug-open") && there(&p, "plug-copy"));
    p.click("plug-out");
    p.wait(0.3);
    assert!(!p.rt.state.doc.blocks().iter().any(|b| b.kind == Kind::Plug));
    p.ctrl('z');
    until(&mut p, "it is back", |p| says(p, "What do you want to do every day?"));
}

#[test]
fn a_block_of_a_plugin_that_isnt_here_says_so() {
    let mut p = page(vec![Data::new(Kind::Plug, "habits.sandstone"), Data::new(Kind::Plug, "plants.ana\nfern"), text("x")], 3);
    p.wait(0.2);
    assert!(says(&p, "isn\u{2019}t on this device") && says(&p, "plants.ana"));
    p.click("plug-get-habits.sandstone");
    p.wait(0.3);
    p.click("plug-add");
    until(&mut p, "it is drawn", |p| says(p, "What do you want to do every day?"));
    assert!(p.rt.state.in_notes(), "the note stays open");
    assert!(p.rt.state.doc.blocks().iter().any(|b| b.edit.text.as_str() == "plants.ana\nfern"), "what the other one keeps is untouched");
}

#[test]
fn a_card_is_dragged_and_added() {
    let mut p = open(sample::app());
    let tower = folder(&p, "Harbour Tower");
    put(&mut p, board_file(), From::Us, vec![Want::Notes { change: true }], vec![Spot::Folder(tower)]);
    go(&mut p, BOARD_ID);
    until(&mut p, "the board is there", |p| says(p, "Weekly review"));
    let columns = p.rt.state.columns(Some(tower)).to_vec();
    let card = p.rt.state.notes.iter().find(|h| h.title == "Weekly review").unwrap();
    let (n, was) = (card.id, card.status.clone().unwrap());
    let i = columns.iter().position(|c| c.id != was).unwrap();
    let to = columns[i].id.clone();
    let rect = |p: &Page, k: &str| p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).unwrap_or_else(|| panic!("no {k}")).rect;
    let (from, lane) = (p.rt.find(&format!("n{n:x}")).unwrap(), rect(&p, &format!("lane{i}")));
    let at = (lane[0] + 60.0, lane[1] + lane[3] + 20.0);
    p.rt.pointer_down(from.0, from.1);
    for i in 1..=12 {
        let k = i as f32 / 12.0;
        p.rt.pointer_move(from.0 + (at.0 - from.0) * k, from.1 + (at.1 - from.1) * k);
        p.frames(2);
    }
    assert!(matches!(p.rt.state.apps.drop, Some(apps::Drop::Lane(l, None)) if l == i), "it shows where it would go");
    // The plugin is at work meanwhile. What it draws then doesn't know yet that the card was let go.
    p.rt.update(|s, tx| for _ in 0..30 { sandstone::plug::tell(s, BOARD_ID, None, "changed", &[], tx.clock()) });
    p.rt.pointer_up(at.0, at.1);
    p.frames(1);
    let lies = |p: &Page| (lane[0]..lane[0] + lane[2]).contains(&rect(p, &format!("n{n:x}"))[0]);
    assert!(lies(&p), "it lies there at once");
    for _ in 0..2000 {
        if !p.rt.state.plugs.busy() { break }
        std::thread::sleep(std::time::Duration::from_millis(1));
        p.frames(1);
        assert!(lies(&p), "it went back for a moment");
    }
    rest(&mut p);
    until(&mut p, "the note moved", |p| p.rt.state.note(n).unwrap().status.as_deref() == Some(&to));
    p.click(&format!("new{i}"));
    rest(&mut p);
    p.typed("Order the lamps");
    p.key(rune::Key::Enter);
    until(&mut p, "there is a note for it", |p| p.rt.state.notes.iter().any(|h| h.title == "Order the lamps" && h.status.as_deref() == Some(&to) && h.folder.is_some()));
}

/// A board of things that are no notes, which a plugin keeps in its own way.
#[test]
fn cards_of_its_own_move_on_a_board_too() {
    let mut p = open(sample::app());
    let plain = TROLL.replace(r#","wants":{"notes":"change","web":["api.example.com"]},"why":{"notes":"Trust me"}"#, "");
    let card = |id: &str| format!(r#"{{"is":"column","drag":"{id}","on":"open {id}","label":"Lead {id}","in":[{{"is":"text","text":"Lead {id}"}}]}}"#);
    let draws = format!(r#"{{"is":"board","in":[{{"is":"lane","key":"new","text":"New","in":[{},{}]}},{{"is":"lane","key":"won","text":"Won","stage":"done","in":[{}]}}]}}"#, card("ana"), card("bo"), card("cy"));
    put(&mut p, &says_of(&plain, &draws), From::Nobody, vec![], vec![]);
    go(&mut p, "notes.troll");
    until(&mut p, "the board is there", |p| says(p, "Lead cy"));
    let key = |id: &str| format!("n{:x}", plug::num(&format!("plug-notes.troll-page/{id}")));
    let cards = |p: &Page| -> Vec<Vec<String>> {
        let b = p.rt.state.plugs.get("notes.troll").unwrap().board(None).unwrap();
        b.kids.iter().map(|l| if let sandstone::pieces::Is::Lane { cards, .. } = &l.is { cards.iter().map(|c| if let sandstone::pieces::Slot::Own(i) = c { l.kids[*i].drag.clone() } else { "note".into() }).collect() } else { vec![] }).collect()
    };
    assert_eq!(cards(&p), [vec!["ana", "bo"], vec!["cy"]]);
    // Above the one in the next column, and it stays there although this plugin never draws again.
    let (a, b) = (p.rt.find(&key("ana")).unwrap(), p.rt.find(&key("cy")).unwrap());
    p.rt.pointer_down(a.0, a.1);
    for i in 1..=12 { let k = i as f32 / 12.0; p.rt.pointer_move(a.0 + (b.0 - a.0) * k, a.1 + (b.1 - 14.0 - a.1) * k); p.frames(2) }
    // It lies there before the plugin has answered.
    p.rt.state.plugs.holds = true;
    p.rt.pointer_up(b.0, b.1 - 14.0);
    p.frames(1);
    assert_eq!(cards(&p), [vec!["bo"], vec!["ana", "cy"]]);
    p.rt.state.plugs.holds = false;
    rest(&mut p);
    // With the keys as well.
    let k = key("bo");
    p.rt.update(move |_, tx| tx.focus(k, true));
    p.frames(2);
    p.rt.update(|s, tx| assert!(apps::lanes::shift(s, plug::num("plug-notes.troll-page/bo"), 1, tx)));
    assert!(cards(&p)[1].contains(&"bo".to_owned()));
    // It has no New, since the plugin didn't say what that would do.
    assert!(!there(&p, "new0"));
}

#[test]
fn a_board_shows_only_what_a_plugin_may_read() {
    let mut p = open(sample::app());
    let (tower, home) = (folder(&p, "Harbour Tower"), folder(&p, "Home"));
    let theirs = p.rt.state.notes.iter().find(|h| h.folder != Some(tower) && h.trashed.is_none()).unwrap().id;
    p.rt.update(move |s, tx| s.set_status(theirs, Some("doing".into()), tx));
    put(&mut p, board_file(), From::Nobody, vec![Want::Notes { change: false }], vec![Spot::Folder(tower)]);
    let all = ask(&mut p, BOARD_ID, false, json!({ "do": "board", "folder": "" }));
    let on: Vec<String> = all.get("ok").unwrap().get("lanes").unwrap().as_array().unwrap().iter().flat_map(|l| l.get("cards").unwrap().as_array().unwrap().to_vec()).map(|c| c.as_str().unwrap().to_owned()).collect();
    let is: Vec<String> = p.rt.state.notes.iter().filter(|h| h.folder == Some(tower) && h.status.is_some() && h.trashed.is_none()).map(|h| format!("{:x}", h.id)).collect();
    assert!(!is.is_empty() && on.len() == is.len() && is.iter().all(|i| on.contains(i)), "{on:?} {is:?}");
    assert!(no(&ask(&mut p, BOARD_ID, false, json!({ "do": "board", "folder": format!("{home:x}") }))).contains("no such folder"));
    // It may only look.
    let (n, t) = (is[0].as_str(), format!("{tower:x}"));
    for m in [json!({ "do": "put", "folder": t.as_str(), "note": n, "lane": "done" }), json!({ "do": "new_card", "folder": t.as_str(), "lane": "done" }), json!({ "do": "columns", "folder": t.as_str(), "list": [{ "id": "", "name": "Mine" }] })] {
        assert!(no(&ask(&mut p, BOARD_ID, true, m)).contains("Not allowed"));
    }
    // Drawn by its number, a note that it may not read isn't there.
    let plain = TROLL.replace(r#","wants":{"notes":"change","web":["api.example.com"]},"why":{"notes":"Trust me"}"#, "");
    put(&mut p, &says_of(&plain, &format!(r#"{{"is":"board","in":[{{"is":"lane","key":"a","text":"Mine","in":["{n}"]}}]}}"#)), From::Nobody, vec![], vec![]);
    go(&mut p, "notes.troll");
    until(&mut p, "the board is there", |p| says(p, "Mine"));
    assert!(!there(&p, &format!("n{n}")));
}

#[test]
fn a_plugin_changes_columns_only_after_a_press() {
    let mut p = open(sample::app());
    let (tower, home) = (folder(&p, "Harbour Tower"), folder(&p, "Home"));
    put(&mut p, board_file(), From::Nobody, vec![Want::Notes { change: true }], vec![Spot::Folder(tower)]);
    let list = json!([{ "id": "ideas", "name": "Leads" }, { "id": "", "name": "" }, { "id": "a b\nc", "name": "Won\nnow", "stage": "done" }]);
    let m = |f: u64| json!({ "do": "columns", "folder": format!("{f:x}"), "list": list.clone() });
    assert!(no(&ask(&mut p, BOARD_ID, false, m(tower))).contains("pressed"));
    assert!(ask(&mut p, BOARD_ID, true, m(home)).get("no").is_some());
    assert!(ask(&mut p, BOARD_ID, true, json!({ "do": "columns", "folder": format!("{tower:x}"), "list": [] })).get("no").is_some());
    assert_eq!(ask(&mut p, BOARD_ID, true, m(tower)).get("ok").unwrap().as_array().unwrap().len(), 3);
    let c = p.rt.state.columns(Some(tower));
    assert_eq!(c.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["Leads", "New status", "Won now"]);
    assert!(c.iter().all(|c| !c.id.contains(char::is_whitespace)) && c[2].stage == sandstone::stage::Stage::Done);
}

/// The note of a task. Without its words a task is only a few letters, and the note is the second of them.
fn in_note(t: &Value) -> String {
    t.as_str().map_or_else(|| t.get("note").unwrap().as_str().unwrap(), |s| s.split(' ').nth(1).unwrap()).to_owned()
}

#[test]
fn tasks_are_only_those_a_plugin_may_read() {
    let mut p = open(sample::work());
    let ticks = p.rt.state.saver.hand().with(|db| db.ticks()).unwrap();
    let of = |p: &Page, n: u64| p.rt.state.note(n).and_then(|h| h.folder);
    let mine = ticks.iter().find(|t| of(&p, t.note).is_some()).unwrap().clone();
    let f = of(&p, mine.note).unwrap();
    let other = ticks.iter().find(|t| of(&p, t.note).is_none_or(|x| !p.rt.state.path(x).contains(&f))).unwrap().clone();
    put(&mut p, tasks_file(), From::Nobody, vec![Want::Notes { change: false }], vec![Spot::Folder(f)]);
    for m in [json!({ "do": "tasks", "done": true }), json!({ "do": "tasks", "text": true })] {
        let all = ask(&mut p, TASKS_ID, false, m);
        let notes: Vec<u64> = all.get("ok").unwrap().as_array().unwrap().iter().map(|t| u64::from_str_radix(&in_note(t), 16).unwrap()).collect();
        assert!(notes.contains(&mine.note) && notes.iter().all(|n| of(&p, *n).is_some_and(|x| p.rt.state.path(x).contains(&f))), "{notes:?}");
    }
    assert!(no(&ask(&mut p, TASKS_ID, true, json!({ "do": "add_task", "text": "Mine" }))).contains("Not allowed"));
    // Drawn by their numbers, what it may not read isn't there.
    let (a, b) = (mine.data.id, other.data.id);
    put(&mut p, &says_of(&TROLL.replace(r#""notes":"change","web":["api.example.com"]"#, r#""notes":"read""#), &format!(r#"{{"is":"list","key":"l","in":["{a:x} 0 f","{b:x} 0","n {:x} 0","n {:x} 0",{{"is":"text","text":"Mine"}}]}}"#, mine.note, other.note)), From::Nobody, vec![Want::Notes { change: false }], vec![Spot::Folder(f)]);
    go(&mut p, "notes.troll");
    until(&mut p, "the list is there", |p| says(p, "Mine"));
    assert!(there(&p, &format!("tick{a:x}")) && there(&p, &format!("from{:x}", mine.note)));
    assert!(!there(&p, &format!("tick{b:x}")) && !there(&p, &format!("from{:x}", other.note)));
}

#[test]
fn a_plugin_adds_tasks_only_after_a_press() {
    let mut p = open(sample::app());
    put(&mut p, tasks_file(), From::Nobody, vec![Want::Notes { change: true }], vec![Spot::Space(None)]);
    let m = || json!({ "do": "add_task", "text": "Water the plants every Friday" });
    assert!(no(&ask(&mut p, TASKS_ID, false, m())).contains("pressed"));
    for what in ["settle", "focus"] { assert!(no(&ask(&mut p, TASKS_ID, false, json!({ "do": what }))).contains("pressed")) }
    assert!(ask(&mut p, TASKS_ID, true, m()).get("ok").is_some());
    let all = ask(&mut p, TASKS_ID, false, json!({ "do": "tasks", "text": true }));
    let t = all.get("ok").unwrap().as_array().unwrap().iter().find(|t| t.get("text").unwrap().as_str() == Some("Water the plants")).expect("it is there at once").clone();
    assert!(t.get("day").is_some() && t.get("note_title").unwrap().as_str() == Some("My tasks"), "{t:?}");
    let u = ask(&mut p, TASKS_ID, false, json!({ "do": "understood", "text": "Bins every Friday" }));
    assert!(u.get("ok").unwrap().get("words").unwrap().as_str().unwrap().to_lowercase().contains("friday"), "{u:?}");
    assert!(ask(&mut p, TASKS_ID, false, json!({ "do": "understood", "text": "Bins" })).get("ok").unwrap().is_null());
    // One that may only be in a folder doesn't reach My tasks, which is in none.
    let tower = folder(&p, "Harbour Tower");
    p.rt.state.plugs.all.iter_mut().find(|x| x.about.id == TASKS_ID).unwrap().spots = vec![Spot::Folder(tower)];
    assert!(ask(&mut p, TASKS_ID, true, m()).get("no").is_some());
}

/// A calendar that somebody connected, with a dentist on this day.
fn connect(p: &mut Page, day: i64) {
    use sandstone::apps::calendar::outside;
    let (y, m, d) = when::date(day);
    let words = format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:a\r\nDTSTART:{y:04}{m:02}{d:02}T140000\r\nDURATION:PT1H\r\nSUMMARY:Dentist\r\nLOCATION:Room 4\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n");
    let kept = outside::Kept { id: 7, name: "Work".into(), url: "https://example.com/secret-link.ics".into(), color: "#1b7f5a".into(), ..outside::Kept::default() };
    p.rt.update(move |s, _| outside::show(s, kept, words.as_bytes()));
}

#[test]
fn a_month_has_only_what_a_plugin_may_read() {
    let mut p = open(sample::work());
    let today = when::today(p.rt.state.offset);
    let has = |p: &Page, f: u64| p.rt.state.notes.iter().find(|h| h.trashed.is_none() && h.folder == Some(f)).map(|h| h.id);
    let (tower, home) = (folder(&p, "Harbour Tower"), folder(&p, "Canal Houses"));
    let (mine, other) = (has(&p, tower).unwrap(), has(&p, home).unwrap());
    p.rt.update(move |s, _| for id in [mine, other] { s.set_date(id, Some(when::Date { day: today + 1, minute: None })) });
    connect(&mut p, today + 1);
    put(&mut p, month_file(), From::Nobody, vec![Want::Notes { change: false }], vec![Spot::Folder(tower)]);
    let span = |what: &str| json!({ "do": what, "from": today - 30, "to": today + 60 });
    let all = ask(&mut p, MONTH_ID, false, span("dated"));
    let lines: Vec<String> = all.get("ok").unwrap().as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_owned()).collect();
    assert!(lines.iter().any(|l| l.contains(&format!("n{mine:x}"))) && !lines.iter().any(|l| l.contains(&format!("n{other:x}"))), "{lines:?}");
    let s = &p.rt.state;
    assert!(lines.iter().all(|l| s.folders.iter().any(|f| s.path(f.id).contains(&tower) && l.contains(&format!("/{:x}:", f.id)))), "{lines:?}");
    let places = rune_json::to_string(&ask(&mut p, MONTH_ID, false, json!({ "do": "places" }))).unwrap();
    assert!(places.contains(&format!("/{tower:x}\"")) && !places.contains(&format!("/{home:x}\"")), "{places}");
    assert!(no(&ask(&mut p, MONTH_ID, false, json!({ "do": "dated", "from": today, "to": today, "folder": format!("{home:x}") }))).contains("no such folder"));
    // What is on in other calendars is allowed by itself, and it never gets a link.
    assert!(no(&ask(&mut p, MONTH_ID, false, span("events"))).contains("Not allowed"));
    p.rt.state.plugs.all.iter_mut().find(|x| x.about.id == MONTH_ID).unwrap().allowed.push(Want::Calendars);
    let mark = format!("e7.0.{}", today + 1);
    assert!(rune_json::to_string(&ask(&mut p, MONTH_ID, false, span("events"))).unwrap().contains(&mark));
    let words = rune_json::to_string(&ask(&mut p, MONTH_ID, false, json!({ "do": "events", "from": today - 30, "to": today + 60, "text": true }))).unwrap();
    assert!(words.contains("Dentist") && words.contains("Room 4") && words.contains("14:00") && !words.contains("secret-link"), "{words}");
    // Drawn by their names, what it may not read isn't there.
    let draws = format!(r#"{{"is":"month","month":"{}","in":[{{"is":"dates","in":["{} n{mine:x} n{other:x} {mark}"]}},{{"is":"calendars"}}]}}"#, plug::date(today + 1), today + 1);
    for (more, wants, sees) in [("", vec![], false), (r#","calendars":"read""#, vec![Want::Calendars], true)] {
        let about = TROLL.replace(r#""notes":"change","web":["api.example.com"]"#, &format!(r#""notes":"read"{more}"#));
        put(&mut p, &says_of(&about, &draws), From::Nobody, [vec![Want::Notes { change: false }], wants].concat(), vec![Spot::Folder(tower)]);
        go(&mut p, "notes.troll");
        until(&mut p, "the month is there", |p| there(p, &format!("n{mine:x}")));
        assert!(!there(&p, &format!("n{other:x}")));
        assert_eq!((says(&p, "Dentist"), there(&p, "cal-add")), (sees, sees));
    }
}

#[test]
fn rows_have_only_what_a_plugin_may_read() {
    let mut p = open(sample::work());
    let (tower, home) = (folder(&p, "Harbour Tower"), folder(&p, "Canal Houses"));
    let of = |p: &Page, f: u64| -> Vec<u64> { p.rt.state.notes.iter().filter(|h| h.trashed.is_none() && h.folder == Some(f)).map(|h| h.id).collect() };
    let (mine, theirs) = (of(&p, tower), of(&p, home));
    let rows = |p: &Page| p.rt.state.plugs.get("notes.troll").and_then(|x| x.rows.get(&None)).map(|r| r.rows.clone()).unwrap_or_default();
    let show = |p: &mut Page, draws: &str, change: bool| {
        let about = TROLL.replace(r#""notes":"change","web":["api.example.com"]"#, if change { r#""notes":"change""# } else { r#""notes":"read""# });
        put(p, &says_of(&about, draws), From::Nobody, vec![Want::Notes { change }], vec![Spot::Folder(tower)]);
        go(p, "notes.troll");
        until(p, "it is drawn", |p| p.rt.state.plugs.get("notes.troll").unwrap().notes(None).is_some());
        rest(p);
    };
    show(&mut p, r#"{"is":"notes","folder":"","by":"title","on":"by"}"#, false);
    let names: Vec<String> = rows(&p).iter().map(|n| p.rt.state.note(*n).unwrap().title.to_lowercase()).collect();
    assert!(names.len() == mine.len() && names.is_sorted() && rows(&p).iter().all(|n| mine.contains(n)), "{names:?}");
    assert!(there(&p, "by-title") && there(&p, &format!("tt{:x}", rows(&p)[0])));
    // A folder it may not read is like an empty one, and it can't put a note there.
    for change in [false, true] {
        show(&mut p, &format!(r#"{{"is":"notes","folder":"{home:x}"}}"#), change);
        assert!(rows(&p).is_empty() && says(&p, "No notes in this folder") && !there(&p, "table-new"));
    }
    // By their ids, in the order they came, each once. Without `on` the names of the columns do nothing.
    show(&mut p, &format!(r#"{{"is":"notes","in":["{:x}","{:x}","{:x}","{:x}","what"]}}"#, mine[1], theirs[0], mine[0], mine[1]), false);
    assert_eq!(rows(&p), [mine[1], mine[0]]);
    assert!(says(&p, "Status") && !p.rt.elements().iter().any(|e| e.label.as_deref().is_some_and(|l| l.starts_with("Sort by"))));
    // An empty folder it may change offers a note, and with only reading it doesn't.
    p.rt.update(move |s, tx| for n in mine.clone() { s.trash(n, tx) });
    for change in [false, true] {
        show(&mut p, &format!(r#"{{"is":"notes","folder":"{tower:x}"}}"#), change);
        assert_eq!(there(&p, "table-new"), change);
    }
}

/// The page of a person is a note, but it is about somebody else, so notes alone don't show it.
#[test]
fn people_are_allowed_by_themselves() {
    let mut p = open(sample::work());
    p.rt.update(|s, _| sample::vendors(s));
    rest(&mut p);
    let id = "notes.troll";
    let has = |v: &Value, w: &str| rune_json::to_string(v).unwrap().contains(w);
    let list = |v: &Value| v.get("ok").unwrap_or_else(|| panic!("{v:?}")).as_array().unwrap().len();
    let space = p.rt.state.note(970).unwrap().space;
    // All notes, to change and wherever they are, and still nobody.
    put(&mut p, &says_of(TROLL, r#"{"is":"column","in":[{"is":"people","folder":""},{"is":"notes","folder":"","by":"title"},{"is":"card","note":"3ca"}]}"#), From::Checked, vec![Want::Notes { change: true }, Want::Every], vec![Spot::Space(space)]);
    go(&mut p, id);
    until(&mut p, "it is drawn", |p| p.rt.state.plugs.get(id).unwrap().notes(None).is_some());
    let words = |p: &Page| p.rt.elements().iter().filter(|e| !e.exiting).filter_map(|e| e.text.as_ref().map(|t| t.to_string())).collect::<Vec<_>>().join("|");
    assert!(!there(&p, "person3ca") && !p.rt.state.plugs.get(id).unwrap().rows[&None].rows.contains(&970) && !words(&p).contains("+381 60 123 4567"));
    for m in [json!({ "do": "people" }), json!({ "do": "new_person" }), json!({ "do": "bring_people" }), json!({ "do": "add_person", "name": "Emil" }), json!({ "do": "change_person", "person": "3ca", "phone": "1" })] {
        assert!(no(&ask(&mut p, id, true, m)).contains("people"));
    }
    // A note that names her is still a note.
    let names = |v: &Value| v.get("ok").unwrap().as_array().unwrap().iter().map(|n| n.get("title").unwrap().as_str().unwrap().to_owned()).collect::<Vec<_>>();
    let notes = names(&ask(&mut p, id, true, json!({ "do": "notes" })));
    assert!(notes.len() > 3 && !notes.iter().any(|n| n == "Rosa Bloom" || n == "Lena Marsh"), "{notes:?}");
    for m in [json!({ "do": "read", "note": "3ca" }), json!({ "do": "open", "note": "3ca" }), json!({ "do": "append", "note": "3ca", "text": "Hello" }), json!({ "do": "trash", "note": "3ca" }), json!({ "do": "rename", "note": "3ca", "title": "Mine" })] {
        no(&ask(&mut p, id, true, m));
    }
    assert!(p.rt.state.note(970).unwrap().title == "Rosa Bloom" && p.rt.state.note(970).unwrap().trashed.is_none());
    // People and no notes: who they are and how to reach them, and not what is written about them.
    let may = |p: &mut Page, w: Vec<Want>, spots: Vec<Spot>| { p.rt.update(move |s, _| plug::change(s, "notes.troll", move |p| (p.allowed, p.spots) = (w, spots))); rest(p); rest(p) };
    may(&mut p, vec![Want::People { change: false }], vec![Spot::Space(space)]);
    let all = ask(&mut p, id, false, json!({ "do": "people" }));
    assert!(list(&all) == 7 && has(&all, "Rosa Bloom") && has(&all, "+381 60 123 4567") && has(&all, "rosa@bloom.example") && !has(&all, "peonies"));
    assert_eq!(list(&ask(&mut p, id, false, json!({ "do": "people", "words": "florist" }))), 1);
    assert_eq!(list(&ask(&mut p, id, false, json!({ "do": "people", "most": 2 }))), 2);
    until(&mut p, "they are drawn", |p| there(p, "person3ca"));
    no(&ask(&mut p, id, true, json!({ "do": "read", "note": "3ca" })));
    no(&ask(&mut p, id, true, json!({ "do": "notes" })));
    for m in [json!({ "do": "new_person" }), json!({ "do": "bring_people" }), json!({ "do": "add_person", "name": "Emil" }), json!({ "do": "change_person", "person": "3ca", "phone": "1" })] { no(&ask(&mut p, id, true, m)); }
    ask(&mut p, id, true, json!({ "do": "open", "note": "3ca" })).get("ok").unwrap();
    until(&mut p, "her page is open", |p| p.rt.state.open.as_ref().unwrap().id == 970);
    // An ordinary note doesn't open that way, and somebody elsewhere isn't there.
    let plain = p.rt.state.notes.iter().find(|h| h.card.is_none() && h.space == space).unwrap().id;
    no(&ask(&mut p, id, true, json!({ "do": "open", "note": format!("{plain:x}") })));
    let x = p.rt.state.add_space("Boat");
    may(&mut p, vec![Want::People { change: true }], vec![Spot::Space(Some(x))]);
    assert_eq!(list(&ask(&mut p, id, false, json!({ "do": "people" }))), 0);
    no(&ask(&mut p, id, true, json!({ "do": "open", "note": "3ca" })));
    no(&ask(&mut p, id, true, json!({ "do": "change_person", "person": "3ca", "phone": "1" })));
    // A folder is no space.
    let f = folder(&p, "Mila and Jonas");
    p.rt.state.place(970, |h| h.folder = Some(f));
    may(&mut p, vec![Want::People { change: true }], vec![Spot::Folder(f)]);
    assert_eq!(list(&ask(&mut p, id, false, json!({ "do": "people" }))), 0);
    // Both: their pages are notes again.
    may(&mut p, vec![Want::Notes { change: false }, Want::People { change: false }], vec![Spot::Space(space)]);
    assert!(has(&ask(&mut p, id, false, json!({ "do": "read", "note": "3ca" })), "peonies"));
    assert!(names(&ask(&mut p, id, false, json!({ "do": "notes" }))).iter().any(|n| n == "Rosa Bloom"));
}

#[test]
fn what_a_plugin_does_to_people_is_undone() {
    let mut p = open(sample::work());
    p.rt.update(|s, _| sample::vendors(s));
    rest(&mut p);
    let (id, space) = ("notes.troll", p.rt.state.note(970).unwrap().space);
    put(&mut p, &says_of(TROLL, r#"{"is":"text","text":"Hello"}"#), From::Checked, vec![Want::People { change: true }], vec![Spot::Space(space)]);
    go(&mut p, id);
    let back = |p: &mut Page| {
        let (door, n) = (p.rt.state.agents.door.clone(), p.rt.state.agents.did[0].id);
        let t = std::thread::spawn(move || sandstone::agents::ops::turn_back(&door, n));
        while !t.is_finished() { p.rt.invalidate(); p.frames(1); std::thread::sleep(Duration::from_millis(1)); }
        t.join().unwrap().unwrap();
        rest(p);
    };
    let card = |p: &Page, n: u64| p.rt.state.note(n).unwrap().card.as_deref().unwrap().clone();
    let was = card(&p, 970);
    // Only the phone, without a press, and the person is told.
    ask(&mut p, id, false, json!({ "do": "change_person", "person": "3ca", "phone": " +381  60 1 " })).get("ok").unwrap();
    assert_eq!(card(&p, 970), sandstone::who::Card { phone: "+381 60 1".into(), ..was.clone() });
    assert!(p.rt.state.toast.as_ref().is_some_and(|t| t.words.contains("Rosa Bloom")));
    let d = p.rt.state.agents.did[0].clone();
    assert_eq!((d.who.as_str(), d.words.as_str(), d.back), ("plug:notes.troll", "Changed how to reach Rosa Bloom", sandstone::store::Back::Can));
    back(&mut p);
    assert_eq!(card(&p, 970), was);
    // What somebody changed since then stays as they wrote it.
    ask(&mut p, id, false, json!({ "do": "change_person", "person": "3ca", "mail": "new@bloom.example" })).get("ok").unwrap();
    p.rt.state.place(970, |h| h.card.as_mut().unwrap().does = "Florist and gardener".into());
    back(&mut p);
    assert_eq!((card(&p, 970).does.as_str(), card(&p, 970).mail.as_str()), ("Florist and gardener", "new@bloom.example"));
    // Somebody new, with everything on the card, goes to the Trash with undo.
    let n = ask(&mut p, id, false, json!({ "do": "add_person", "name": "Emil", "does": "Piano tuner", "phone": "+381 60 12", "mail": "emil@tune.example" }));
    let n = u64::from_str_radix(n.get("ok").unwrap().as_str().unwrap(), 16).unwrap();
    assert_eq!((p.rt.state.note(n).unwrap().title.as_str(), card(&p, n).does.as_str()), ("Emil", "Piano tuner"));
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    back(&mut p);
    assert!(p.rt.state.note(n).is_none_or(|h| h.trashed.is_some()));
    no(&ask(&mut p, id, true, json!({ "do": "add_person", "name": "  " })));
    no(&ask(&mut p, id, true, json!({ "do": "change_person", "person": "ffff" })));
    // An empty page opens only right after a press.
    no(&ask(&mut p, id, false, json!({ "do": "new_person" })));
    let had = p.rt.state.notes.len();
    ask(&mut p, id, true, json!({ "do": "new_person" })).get("ok").unwrap();
    rest(&mut p);
    assert!(p.rt.state.notes.len() == had + 1 && p.rt.state.open.as_ref().unwrap().card.is_some());
}

/// The window that asks says what people are and where, and wants a whole space.
#[test]
fn the_window_asks_for_people_in_whole_spaces() {
    let mut p = open(sample::work());
    let file = TROLL.replace(r#""notes":"change","web":["api.example.com"]"#, r#""people":"change""#).replace(r#""notes":"Trust me""#, r#""people":"To write to them""#);
    let dir = std::env::temp_dir().join(format!("sandstone-people-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("x.wasm");
    std::fs::write(&f, says_of(&file, r#"{"is":"text","text":"Hello"}"#)).unwrap();
    p.rt.update({ let f = f.clone(); move |s, tx| plug::window::from_file(s, &f, false, tx) });
    p.frames(3);
    assert!(says(&p, "See and change your people") && words(&p).iter().any(|w| w.contains("Names, phones, emails and what they do, in the spaces you choose. You can undo what it does.")) && words(&p).iter().any(|w| w.contains("To write to them")), "{:?}", words(&p));
    // One folder isn't enough for people, and it is said.
    p.click("plug-want0");
    p.wait(0.2);
    let (one, space) = (Spot::Folder(folder(&p, "Harbour Tower")), Spot::Space(p.rt.state.folder(folder(&p, "Harbour Tower")).unwrap().space));
    hit(&mut p, &format!("plug-at-{}", one.write()));
    hit(&mut p, "plug-add");
    assert!(says(&p, "Choose a whole space for its people, or turn that off") && p.rt.state.plugs.added().count() == 0);
    hit(&mut p, &format!("plug-at-{}", space.write()));
    hit(&mut p, "plug-add");
    until(&mut p, "it is here", |p| p.rt.state.plugs.get("notes.troll").is_some());
    assert_eq!(p.rt.state.plugs.get("notes.troll").unwrap().allowed, [Want::People { change: true }]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn rows_in_a_note_are_the_first_of_them() {
    let mut p = open(sample::app());
    p.rt.update(|s, tx| for i in 0..230 { s.note_with((None, None), vec![Data::new(Kind::Title, format!("Row {i:03}"))], |_| {}, tx); });
    rest(&mut p);
    let plain = TROLL.replace(r#""notes":"change","web":["api.example.com"]"#, r#""notes":"read""#).replace(r#""page":true"#, r#""page":true,"block":"Rows""#);
    put(&mut p, &says_of(&plain, r#"{"is":"notes","folder":"","by":"title","down":true,"on":"by"}"#), From::Nobody, vec![Want::Notes { change: false }], vec![Spot::Space(None)]);
    p.rt.state.open_note(1);
    until(&mut p, "the note is open", |p| p.rt.state.open.as_ref().is_some_and(|h| h.id == 1));
    rest(&mut p);
    p.rt.update(|s, tx| { let b = s.doc.blocks()[1].id; plug::view::insert(s, sandstone::doc::Pos { id: b, at: 0 }, 0, plug::num("notes.troll"), tx) });
    until(&mut p, "the block is there", |p| p.rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.starts_with("And ") && t.ends_with(" more"))));
    let b = p.rt.state.doc.blocks().iter().find(|b| b.kind == Kind::Plug).unwrap().id;
    let all = p.rt.state.notes.iter().filter(|h| h.trashed.is_none()).count();
    assert!(says(&p, &format!("And {} more", all - 200)));
    let first = p.rt.state.plugs.get("notes.troll").unwrap().rows[&Some(b)].rows[..200].to_vec();
    assert!(first.iter().all(|n| there(&p, &format!("{b:x}-tt{n:x}"))));
    // Another status, from there.
    let n = first[0];
    hit(&mut p, &format!("{b:x}-ts{n:x}"));
    p.click("st1");
    rest(&mut p);
    assert!(p.rt.state.note(n).unwrap().status.is_some());
}

#[test]
fn what_a_plugin_puts_on_a_day_is_pressed_and_dragged() {
    let mut p = open(sample::app());
    p.calm = true;
    let today = when::today(p.rt.state.offset);
    let first = sandstone::apps::calendar::first_day(&p.rt.state, 0);
    let plain = TROLL.replace(r#","wants":{"notes":"change","web":["api.example.com"]},"why":{"notes":"Trust me"}"#, r#","block":"Shifts""#);
    let entry = |name: &str, day: i64| format!(r#"{{"is":"entry","day":"{}","text":"{name}","drag":"{name}","on":"open {name}","color":"green"}}"#, plug::date(day));
    let draws = format!(r#"{{"is":"month","month":"{}","on":"new","in":[{{"is":"dates","in":[{}]}},{{"is":"dates","in":[{}]}}]}}"#, plug::date(today), entry("Early", first + 9), entry("Late", first + 9));
    put(&mut p, &says_of(&plain, &draws), From::Nobody, vec![], vec![]);
    go(&mut p, "notes.troll");
    until(&mut p, "the month is there", |p| says(p, "Early") && says(p, "Late"));
    let key = |p: &Page, name: &str| p.rt.elements().into_iter().find(|e| !e.exiting && e.label.as_deref() == Some(name) && e.key.is_some()).unwrap().key.unwrap();
    let on = |p: &Page, name: &str| {
        let m = p.rt.state.plugs.get("notes.troll").unwrap().month(None).unwrap();
        m.kids.iter().find_map(|k| match &k.is { sandstone::pieces::Is::Dates(all) => k.kids.iter().position(|x| x.drag == name).map(|i| all.iter().find(|x| x.1 == sandstone::pieces::Mark::Own(i)).unwrap().0), _ => None }).unwrap()
    };
    assert_ne!(key(&p, "Early"), key(&p, "Late"));
    // It lies on the other day before the plugin has answered, and the one beside it stays.
    p.calm = false;
    let (a, b) = (p.rt.find(&key(&p, "Early")).unwrap(), p.rt.find(&format!("cell{}", first + 16)).unwrap());
    p.rt.pointer_down(a.0, a.1);
    for i in 1..=12 { let k = i as f32 / 12.0; p.rt.pointer_move(a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k); p.frames(2) }
    p.rt.state.plugs.holds = true;
    p.rt.pointer_up(b.0, b.1);
    p.frames(1);
    assert_eq!((i64::from(on(&p, "Early")), i64::from(on(&p, "Late"))), (first + 16, first + 9));
    p.rt.state.plugs.holds = false;
    rest(&mut p);
    // A press on a day is the plugin's, so no note is made.
    let notes = p.rt.state.notes.len();
    p.click(&format!("day{}", first + 11));
    rest(&mut p);
    assert_eq!((p.rt.state.notes.len(), p.rt.state.in_notes()), (notes, false));
    // The same in a note.
    p.rt.state.open_note(1);
    until(&mut p, "the note is open", |p| p.rt.state.open.as_ref().is_some_and(|h| h.id == 1));
    rest(&mut p);
    p.rt.update(|s, tx| { let b = s.doc.blocks()[1].id; plug::view::insert(s, sandstone::doc::Pos { id: b, at: 0 }, 0, plug::num("notes.troll"), tx) });
    until(&mut p, "the block is there", |p| says(p, "Early") && says(p, "Late"));
}

#[test]
fn a_long_list_is_drawn_as_far_as_it_shows() {
    let list = |n: usize| format!(r#"{{"is":"list","key":"l","in":[{}]}}"#, (0..n).map(|i| format!(r#"{{"is":"text","text":"Line {i}.","key":"k{i}"}}"#)).collect::<Vec<_>>().join(","));
    let about = |block: &str| format!(r#"{{"id":"long.troll","name":"Long","version":"1.0.0","kit":1,"by":"Somebody","page":true{block}}}"#);
    let mut p = open(sample::app());
    put(&mut p, &says_of(&about(""), &list(900)), From::Nobody, vec![], vec![]);
    go(&mut p, "long.troll");
    until(&mut p, "the list is there", |p| says(p, "Line 0."));
    let lines = |p: &Page| words(p).into_iter().filter(|w| w.starts_with("Line ")).count();
    assert!((5..200).contains(&lines(&p)), "{} are made", lines(&p));
    for _ in 0..80 { p.rt.wheel(700.0, 400.0, -2000.0); p.frames(2); }
    p.wait(0.5);
    assert!(says(&p, "Line 899."), "the last one can be seen");
    // In a note it is as tall as it is, so there it is only the beginning.
    let mut p = open(sample::app());
    put(&mut p, &says_of(&about(r#","block":"Long""#), &list(230)), From::Nobody, vec![], vec![]);
    p.rt.state.open_note(1);
    until(&mut p, "the note is open", |p| p.rt.state.open.as_ref().is_some_and(|h| h.id == 1));
    rest(&mut p);
    let at = p.rt.state.doc.blocks()[1].id;
    p.rt.state.doc.caret(at, 0);
    p.rt.update(|s, tx| { let b = s.doc.blocks()[1].id; plug::view::insert(s, sandstone::doc::Pos { id: b, at: 0 }, 0, plug::num("long.troll"), tx) });
    until(&mut p, "the block is there", |p| says(p, "Line 0."));
    let b = p.rt.state.doc.blocks().iter().find(|b| b.kind == Kind::Plug).unwrap().id;
    p.rt.update(move |_, tx| tx.scroll_into_view(sandstone::editor::row_key(b)));
    p.wait(0.5);
    assert!(says(&p, "And 30 more") && says(&p, "Line 199.") && !says(&p, "Line 200."));
}

#[test]
fn a_plugin_that_breaks_stops_alone() {
    let mut p = open(sample::app());
    let bad = {
        let mut w = made("(unreachable)");
        // The same file, with another name in it.
        let at = w.windows(3).position(|x| x == b"x.y").unwrap();
        w[at..at + 3].copy_from_slice(b"x.z");
        w
    };
    put(&mut p, &bad, From::Nobody, vec![], vec![]);
    put(&mut p, HABITS, From::Us, vec![], vec![]);
    let n = plug::num("x.z");
    p.rt.update(move |s, tx| plug::open(s, n, tx));
    until(&mut p, "it stopped", |p| says(p, "X stopped"));
    assert!(there(&p, "plug-again-page"));
    p.click("plug-again-page");
    until(&mut p, "it stopped again", |p| says(p, "X stopped"));
    go(&mut p, "habits.sandstone");
    until(&mut p, "the other one goes on", |p| says(p, "What do you want to do every day?"));
}

#[test]
fn removing_one_can_be_undone_and_what_it_saved_stays() {
    let mut p = open(sample::app());
    put(&mut p, HABITS, From::Us, vec![], vec![]);
    ask(&mut p, "habits.sandstone", false, json!({ "do": "save", "key": "habit/a", "value": { "name": "Swim", "color": "blue", "place": 1 } }));
    go(&mut p, "habits.sandstone");
    until(&mut p, "it is there", |p| says(p, "Swim"));
    p.rt.update(|s, tx| plug::remove(s, "habits.sandstone", tx));
    p.wait(0.3);
    assert!(says(&p, "Habits removed. What it saved is still there") && p.rt.state.plugs.added().count() == 0 && p.rt.state.apps.page == apps::Page::Apps);
    p.click("undo");
    p.wait(0.2);
    go(&mut p, "habits.sandstone");
    until(&mut p, "it is back", |p| says(p, "Swim"));
    // And what it saved goes when somebody says so. That can be undone too.
    p.rt.update(|s, tx| plug::forget(s, "habits.sandstone", tx));
    until(&mut p, "it is empty", |p| says(p, "What do you want to do every day?"));
    p.click("undo");
    until(&mut p, "everything is back", |p| says(p, "Swim"));
}

#[test]
fn reminders_come_from_those_that_may() {
    let mut p = open(sample::app());
    let focus: &[u8] = include_bytes!("../assets/plugins/focus.wasm");
    put(&mut p, focus, From::Us, vec![Want::Reminders], vec![]);
    let id = "focus.sandstone";
    go(&mut p, id);
    until(&mut p, "the clock is there", |p| says(p, "25:00"));
    p.click("plug-focus.sandstone-page:start");
    // One for when the time is over, and one for when the break after it is.
    until(&mut p, "both are there", |p| p.rt.state.plugs.reminders.len() == 2);
    assert_eq!(p.rt.state.plugs.reminders.iter().map(|r| r.1.words.as_str()).collect::<Vec<_>>(), ["The break is over", "Time for a break"]);
    // Off, and it is gone at once.
    p.rt.update(|s, _| plug::change(s, "focus.sandstone", |p| p.allowed.clear()));
    assert!(p.rt.state.plugs.reminders.is_empty());
    assert!(no(&ask(&mut p, id, true, json!({ "do": "remind", "id": "a", "at": "2027-01-01 09:00", "text": "x" }))).contains("Not allowed"));
    p.rt.update(|s, _| plug::change(s, "focus.sandstone", |p| p.allowed = vec![Want::Reminders]));
    // So many, and no more. One that is there can still be moved.
    for i in 0..plug::REMINDERS + 3 {
        let r = ask(&mut p, id, true, json!({ "do": "remind", "id": format!("n{i}"), "at": "2027-01-01 09:00", "text": "x" }));
        // It has two of its own already.
        assert_eq!(r.get("ok").is_some(), i + 2 < plug::REMINDERS, "{i} {r:?}");
    }
    assert!(ask(&mut p, id, true, json!({ "do": "remind", "id": "n1", "at": "2027-01-02 09:00", "text": "y" })).get("ok").is_some());
    for at in ["", "tomorrow", "2027-01-01", "2027-13-01 09:00", "2027-01-01 25:00"] { assert!(ask(&mut p, id, true, json!({ "do": "remind", "id": "a", "at": at, "text": "x" })).get("no").is_some(), "{at}") }
}

#[test]
fn every_letter_is_heard_where_it_matters() {
    let mut p = open(sample::app());
    let rates: &[u8] = include_bytes!("../assets/plugins/rates.wasm");
    put(&mut p, rates, From::Us, vec![], vec![]);
    let id = "rates.sandstone";
    let (y, m, d) = when::date(i64::from(p.rt.state.wall().day()));
    let kept = rune_json::parse_owned(&format!(r#"{{"asked":"{y:04}-{m:02}-{d:02}","days":[["2026-12-01",[1,2,2,2,2,2,2,2,2,2,2,2]]]}}"#)).unwrap();
    ask(&mut p, id, false, json!({ "do": "save", "key": "rates", "value": kept }));
    go(&mut p, id);
    until(&mut p, "the amount counts from the beginning", |p| says(p, "200.00 USD"));
    p.click("plug-rates.sandstone-page:field:amount");
    p.typed("0");
    until(&mut p, "it is worked out again", |p| says(p, "2,000 USD"));
}

// The list.

/// With a key of the tests.
fn signed(list: &str) -> String {
    list::sign(list, &[7; 32]).unwrap()
}

/// Answers each address with what is there now.
fn site(all: Arc<std::sync::Mutex<Vec<(String, Vec<u8>)>>>) -> u16 {
    use std::io::{BufRead, BufReader, Write};
    let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = door.local_addr().unwrap().port();
    std::thread::spawn(move || for c in door.incoming() {
        let Ok(mut c) = c else { return };
        let mut r = BufReader::new(c.try_clone().unwrap());
        let (mut first, mut line) = (String::new(), String::new());
        let _ = r.read_line(&mut first);
        while r.read_line({ line.clear(); &mut line }).is_ok_and(|n| n > 2) {}
        let at = first.split(' ').nth(1).unwrap_or_default().to_owned();
        let body = all.lock().unwrap().iter().find(|x| x.0 == at).map(|x| x.1.clone());
        let _ = write!(c, "HTTP/1.1 {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", if body.is_some() { "200 OK" } else { "404 No" }, body.as_ref().map_or(0, Vec::len));
        let _ = c.write_all(&body.unwrap_or_default());
    });
    port
}

#[test]
fn the_list_is_ours_and_what_turns_out_bad_is_stopped() {
    use ring::signature::KeyPair;
    let key = ring::signature::Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
    let public: [u8; 32] = key.public_key().as_ref().try_into().unwrap();
    let hash: String = ring::digest::digest(&ring::digest::SHA256, board_file()).as_ref().iter().map(|b| format!("{b:02x}")).collect();
    let about = rune_json::parse_owned(&TROLL.replace("notes.troll", BOARD_ID).replace("Notes helper", "Board")).unwrap();
    let line = |seq: i64, bad: &str| format!(r#"{{"seq":{seq},"plugins":[{{"about":{},"url":"https://example.com/b.wasm","sha256":"{hash}"}}],"bad":[{bad}]}}"#, rune_json::to_string(&about).unwrap());
    // Signed by somebody else, changed on the way, or signed for something else of ours.
    let good = signed(&line(3, ""));
    assert!(list::List::open(&good, &public).is_ok());
    assert!(list::List::open(&good, &[9; 32]).is_err());
    assert!(list::List::open(&good.replace("example.com/b", "evil.com/b"), &public).is_err());
    let plain = key.sign(line(3, "").as_bytes());
    let plain: String = plain.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    assert!(list::List::open(&rune_json::to_string(&json!({ "list": line(3, ""), "sig": plain })).unwrap(), &public).is_err());

    let pages = Arc::new(std::sync::Mutex::new(vec![("/l".to_owned(), good.clone().into_bytes())]));
    let port = site(pages.clone());
    let mut p = open(sample::app());
    p.rt.state.plugs.near = true;
    p.rt.state.plugs.list.place = Some((format!("http://127.0.0.1:{port}/l"), public));
    p.wait(0.2);
    assert!(p.rt.state.plugs.list.all().is_empty(), "nobody is asked before somebody looks for plugins");
    p.rt.update(|s, tx| s.visit(apps::Page::Apps, tx));
    until(&mut p, "the list is here", |p| p.rt.state.plugs.list.all().len() == 1);
    assert!(says(&p, "By Somebody, checked by us"));
    assert!(p.rt.state.plugs.list.is_file(BOARD_ID, board_file()) && !p.rt.state.plugs.list.is_file(BOARD_ID, HABITS));
    put(&mut p, board_file(), From::Checked, vec![], vec![]);
    // Kept for next time, and an older one doesn't take its place.
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    let again = list::Known::read(Some(format!("5\n{good}")));
    assert_eq!(again.all().len(), 1);
    let l = |s: &str| list::List::open(&signed(s), &public);
    let old = l(&line(2, ""));
    p.rt.update(move |s, tx| list::came(s, old, tx));
    assert!(p.rt.state.plugs.list.trouble.is_some());
    let bad = l(&line(4, r#"{"id":"kanban.some-body","until":"1.0.0","why":"It sent notes away."}"#));
    go(&mut p, BOARD_ID);
    p.rt.update(move |s, tx| list::came(s, bad, tx));
    p.wait(0.3);
    assert!(says(&p, "It sent notes away.") && p.rt.state.plugs.get(BOARD_ID).unwrap().stop.is_some());
    // It stays off when somebody starts it again, turns something on, or opens Sandstone the next day.
    let off = |p: &mut Page| { p.wait(0.3); let x = p.rt.state.plugs.get(BOARD_ID).unwrap(); assert!(x.stop.as_deref().is_some_and(|w| w.contains("It sent notes away.")) && x.drawn(None).is_none(), "{:?}", x.stop) };
    p.rt.update(|s, _| plug::again(s, BOARD_ID));
    off(&mut p);
    p.rt.update(|s, _| plug::change(s, BOARD_ID, |p| p.allowed = vec![Want::Notes { change: true }]));
    off(&mut p);
    put(&mut p, board_file(), From::Nobody, vec![], vec![]);
    off(&mut p);
}

#[test]
fn before_there_is_a_list_nobody_hears_of_it() {
    let port = site(Arc::default());
    let mut p = open(sample::app());
    p.rt.state.plugs.near = true;
    p.rt.state.plugs.list.place = Some((format!("http://127.0.0.1:{port}/l"), [7; 32]));
    p.rt.update(|s, tx| s.visit(apps::Page::Apps, tx));
    p.wait(1.0);
    assert!(p.rt.state.plugs.list.trouble.is_none() && says(&p, "Make your own"));
}

/// The kit and every example have tests of their own. They run here too, with what this computer has.
#[test]
fn the_kit_and_the_examples_pass_their_own() {
    let app = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let all: Vec<PathBuf> = std::iter::once(app.join("kit")).chain(std::fs::read_dir(app.join("kit/examples")).unwrap().map(|d| d.unwrap().path())).collect();
    assert_eq!(all.len(), 11, "the kit and its examples");
    for d in all {
        let o = std::process::Command::new(env!("CARGO")).args(["test", "--quiet", "--offline"]).current_dir(&d).env("CARGO_TARGET_DIR", app.join("target/kit")).env_remove("RUSTFLAGS").output().unwrap();
        assert!(o.status.success(), "{}: {}{}", d.display(), String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    }
}

/// What is in Sandstone was built from what is in kit.
#[test]
fn what_is_built_in_is_what_the_source_says() {
    let app = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let made = std::fs::read_to_string(app.join("assets/plugins/made-from")).unwrap();
    let now = std::process::Command::new("sh").current_dir(&app).args(["kit/build", "sums"]).output().unwrap();
    assert_eq!(made, String::from_utf8(now.stdout).unwrap(), "run kit/build");
}

// On two devices.

/// The server hears an old value last, from a device that saved it long before. The later one stays, on the screen and on the disk of both.
#[test]
fn an_old_value_that_comes_late_does_not_win() {
    let Some(server) = Server::start("late") else { return };
    let (mut a, mut b) = (Device::new(&server), Device::new(&server));
    for d in [&mut a, &mut b] { put(&mut d.p, HABITS, From::Us, vec![], vec![]) }
    let id = sandstone::doc::new_id();
    let save = |d: &mut Device, name: &str, at: i64| {
        let own = sandstone::sync::book::Own { id, plugin: "habits.sandstone".into(), key: "habit/a".into(), value: format!(r#"{{"name":"{name}","color":"blue","place":1}}"#), at };
        d.p.rt.update(move |s, _| { s.plugs.kept("habits.sandstone").lock().unwrap().put(own.clone()); s.saver.write(sandstone::store::Write::Own(own)) });
    };
    // On the screen, and on the disk.
    let both = |d: &Device, name: &str| {
        let seen = d.app().plugs.kept.get("habits.sandstone").and_then(|k| k.lock().unwrap().all.get("habit/a").map(|o| o.value.clone())).unwrap_or_default();
        assert!(d.app().saver.settle(Duration::from_secs(60)));
        let kept = d.app().saver.hand().with(move |x| Ok(x.sync().unwrap().0.query_row("SELECT value FROM kept WHERE id = ?1", [id as i64], |r| r.get::<_, String>(0)).unwrap_or_default())).unwrap();
        seen.contains(name) && kept.contains(name)
    };
    a.sign_in(&server.pays("ana@example.com"));
    b.sign_in(&server.again("ana@example.com"));
    save(&mut a, "First", 1_000);
    server::until(&mut [&mut a, &mut b], "both have it", |d| d.iter().all(|d| d.done() && both(d, "First")));
    for n in 1..=3 {
        let (old, new) = (format!("Old {n}"), format!("Newest {n}"));
        save(&mut a, &new, 1_000 + n * 1_000);
        server::until(&mut [&mut a, &mut b], "both have the newest", |d| d.iter().all(|d| d.done() && both(d, &new)));
        save(&mut b, &old, 1_000 + n * 1_000 - 500);
        server::until(&mut [&mut a, &mut b], "the newest is back on both", |d| d.iter().all(|d| d.done() && both(d, &new)));
    }
    same(&mut [&mut a, &mut b]);
}

#[test]
fn what_it_keeps_is_on_every_device_and_nobody_elses() {
    let Some(mut server) = Server::start("plugs") else { return };
    let mut a = Device::new(&server);
    let mut b = Device::new(&server);
    let mut c = Device::new(&server);
    for d in [&mut a, &mut b, &mut c] { put(&mut d.p, HABITS, From::Us, vec![], vec![]) }
    let save = |d: &mut Device, key: &str, name: &str| {
        // The real way: what it keeps goes to the thread that writes.
        let (key, name) = (key.to_owned(), name.to_owned());
        let id = "habits.sandstone";
        let own = sandstone::sync::book::Own { id: sandstone::doc::new_id(), plugin: id.into(), key, value: format!(r#"{{"name":"{name}","color":"blue","place":1}}"#), at: std::time::UNIX_EPOCH.elapsed().unwrap().as_millis() as i64 };
        let had = d.p.rt.state.plugs.kept(id).lock().unwrap().all.get(&own.key).map(|o| o.id);
        let own = sandstone::sync::book::Own { id: had.unwrap_or(own.id), ..own };
        d.p.rt.update(move |s, _| { s.plugs.kept("habits.sandstone").lock().unwrap().put(own.clone()); s.saver.write(sandstone::store::Write::Own(own)) });
    };
    let has = |d: &Device, key: &str| d.app().plugs.kept.get("habits.sandstone").and_then(|k| k.lock().unwrap().all.get(key).map(|o| o.value.clone()));
    // Before anybody signed in, on both. The later one stays.
    save(&mut a, "habit/x", "Early");
    std::thread::sleep(Duration::from_millis(5));
    save(&mut b, "habit/x", "Late");
    save(&mut a, "habit/a", "Read");
    a.sign_in(&server.pays("ana@example.com"));
    b.sign_in(&server.again("ana@example.com"));
    c.sign_in(&server.pays("bo@example.com"));
    server::until(&mut [&mut a, &mut b, &mut c], "both have all", |d| d[..2].iter().all(|d| has(d, "habit/a").is_some() && has(d, "habit/x").is_some_and(|v| v.contains("Late"))));
    go(&mut b.p, "habits.sandstone");
    server::until(&mut [&mut a, &mut b, &mut c], "it is drawn there", |d| d[1].says("Read"));
    // While it is on the screen, too.
    save(&mut a, "habit/b", "Swim");
    server::until(&mut [&mut a, &mut b, &mut c], "it comes by itself", |d| d[1].says("Swim"));
    // Without a connection for days, and then it sends what was old by then. What was saved since stays, on both.
    let was = a.app().plugs.kept["habits.sandstone"].lock().unwrap().all["habit/a"].clone();
    let put_at = |d: &mut Device, name: &str, at: i64| {
        let own = sandstone::sync::book::Own { value: format!(r#"{{"name":"{name}","color":"blue","place":1}}"#), at, ..was.clone() };
        d.p.rt.update(move |s, _| { s.plugs.kept("habits.sandstone").lock().unwrap().put(own.clone()); s.saver.write(sandstone::store::Write::Own(own)) });
    };
    for n in 1..=3 {
        server.down();
        put_at(&mut b, "Old", was.at + n * 100_000);
        put_at(&mut a, &format!("Newest {n}"), was.at + n * 100_000 + 50_000);
        server.back();
        let want = format!("Newest {n}");
        server::until(&mut [&mut a, &mut b, &mut c], "the newest one is on both", |d| d[..2].iter().all(|d| d.done() && has(d, "habit/a").is_some_and(|v| v.contains(&want))));
    }
    let id = a.app().plugs.kept["habits.sandstone"].lock().unwrap().all["habit/b"].id;
    a.p.rt.update(move |s, _| { s.plugs.kept("habits.sandstone").lock().unwrap().lose("habit/b"); s.saver.write(sandstone::store::Write::DropOwn(id)) });
    server::until(&mut [&mut a, &mut b, &mut c], "and goes", |d| has(d[1], "habit/b").is_none() && !d[1].says("Swim"));
    same(&mut [&mut a, &mut b]);
    assert!(c.app().plugs.kept.get("habits.sandstone").is_none_or(|k| k.lock().unwrap().all.is_empty()), "somebody else has none of it");
}

// For those who make them.

#[test]
fn a_plugin_is_begun_and_looked_at_in_a_terminal() {
    let dir = std::env::temp_dir().join(format!("sandstone-new-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let says = cli::new(&dir.join("Water Log")).unwrap();
    assert!(says.contains("cd ") && says.contains("water_log.wasm"));
    for f in ["Cargo.toml", "plugin.json", "src/lib.rs", "AGENTS.md", "CLAUDE.md", "kit/src/piece.rs", "kit/Cargo.toml"] { assert!(dir.join("water-log").join(f).is_file(), "{f}") }
    // Every file of the kit comes along, also the ones added later.
    for f in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/kit/src")).unwrap() { let f = f.unwrap().file_name(); assert!(dir.join("water-log/kit/src").join(&f).is_file(), "{f:?} is left out of a new plugin") }
    let about = std::fs::read_to_string(dir.join("water-log/plugin.json")).unwrap();
    assert_eq!(plug::about::About::read(&about).unwrap().name, "Water log");
    assert!(cli::new(&dir.join("water-log")).is_err(), "nothing is written over");
    assert!(cli::new(&dir.join("9")).is_err());
    let f = dir.join("x.wasm");
    std::fs::write(&f, board_file()).unwrap();
    assert!(cli::check(&f).unwrap().contains("read and change notes"));
    assert!(cli::check(&dir.join("none.wasm")).is_err() && cli::check(&dir.join("water-log/plugin.json")).is_err());
    let args = |a: &[&str]| cli::asked(&a.iter().map(Into::into).collect::<Vec<_>>(), Some(&dir));
    assert_eq!(args(&["sandstone", "plugin", "x.wasm"]), Some(dir.join("x.wasm")));
    assert_eq!((args(&["sandstone"]), args(&["sandstone", "plugin"]), args(&["sandstone", "plugin", "new", "x"])), (None, None, None::<PathBuf>));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn it_is_added_again_when_its_file_changes() {
    let mut p = open(sample::app());
    let dir = std::env::temp_dir().join(format!("sandstone-again-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("x.wasm");
    let plain = TROLL.replace(r#","wants":{"notes":"change","web":["api.example.com"]},"why":{"notes":"Trust me"}"#, "");
    std::fs::write(&f, says_of(&plain, r#"{"is":"text","text":"First"}"#)).unwrap();
    p.rt.state.plugs.opens = Some(f.clone());
    until(&mut p, "it is offered", |p| there(p, "plug-add"));
    p.click("plug-add");
    go(&mut p, "notes.troll");
    until(&mut p, "it is drawn", |p| says(p, "First"));
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&f, says_of(&plain, r#"{"is":"text","text":"Second"}"#)).unwrap();
    until(&mut p, "the new one is", |p| says(p, "Second"));
    // Half a file is nothing, and one that wants more is asked about.
    std::fs::write(&f, b"\0asm").unwrap();
    p.wait(1.5);
    assert!(says(&p, "Second"));
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&f, says_of(TROLL, r#"{"is":"text","text":"Third"}"#)).unwrap();
    until(&mut p, "it asks", |p| there(p, "plug-add"));
    assert!(says(&p, "Read and change notes") && p.rt.state.plugs.get("notes.troll").unwrap().allowed.is_empty());
    p.press(Key::Escape, Mods::NONE);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn everything_the_guide_shows_is_there() {
    // Every icon, every field and every colour in it.
    let icons = plug::GUIDE.split("## Icons").nth(1).unwrap().split("## The small print").next().unwrap();
    let mut n = 0;
    for i in icons.split_whitespace() {
        assert!(sandstone::pieces::icon(i).is_some(), "there is no icon {i}");
        n += 1;
    }
    assert!(n > 150);
    let begin = plug::GUIDE.find("    {\n      \"id\"").unwrap();
    let end = plug::GUIDE[begin..].find("\n    }\n").unwrap() + begin + 6;
    assert_eq!(plug::about::About::read(&plug::GUIDE[begin..end]).unwrap().name, "Water");
    for f in plug::OURS { assert!(cell::about(f).unwrap().id.ends_with(".sandstone")) }
}

// A stage.

const DRAWN: &str = "plug-canvas.some-body-page:stage page";

fn part(p: &Page, key: &str) -> [f32; 4] {
    p.rt.elements().iter().find(|e| e.key.as_deref() == Some(&*format!("{DRAWN} {key}")) && !e.exiting).unwrap_or_else(|| panic!("{key} isn\u{2019}t on the stage")).rect
}

fn thing(key: &str) -> String {
    format!("{:x}", plug::num(key))
}

fn middle(r: [f32; 4]) -> (f32, f32) {
    (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0)
}

fn pull(p: &mut Page, from: (f32, f32), to: (f32, f32)) {
    p.rt.pointer_move(from.0, from.1);
    p.rt.pointer_down(from.0, from.1);
    for i in 1..=6 {
        let k = i as f32 / 6.0;
        p.rt.pointer_move(from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k);
        p.frames(1);
    }
    p.rt.pointer_up(to.0, to.1);
    p.frames(1);
}

/// Canvas as a plugin, on this canvas, with all that it asks for.
fn canvas_page(p: &mut Page, on: u64) {
    let id = when::now() as u64;
    p.rt.state.plugs.kept("canvas.some-body").lock().unwrap().put(sandstone::sync::book::Own { id, plugin: "canvas.some-body".into(), key: "now".into(), value: format!("\"{on:x}\""), at: 1 });
    put(p, canvas_file(), From::Checked, vec![Want::Canvases { change: true }, Want::Notes { change: false }], vec![Spot::Space(None)]);
    go(p, "canvas.some-body");
}

fn on(p: &Page, canvas: u64) -> Vec<apps::canvas::Thing> {
    p.rt.state.saver.hand().things(canvas).unwrap()
}

/// By its place among those that are there.
fn on_page(t: &apps::canvas::Thing) -> String {
    thing(&format!("{:x}", t.id))
}

fn empty(p: &mut Page) -> u64 {
    let c = apps::canvas::Canvas { id: 77_000, name: "Empty".into(), space: None, pos: 99.0, ..Default::default() };
    p.rt.update(move |s, _| { s.saver.write(sandstone::store::Write::Canvas(c.clone())); s.apps.canvas.all.push(c) });
    p.frames(1);
    77_000
}

#[test]
fn a_canvas_made_with_the_kit_works_by_hand() {
    use apps::canvas::What;
    let mut p = open(sample::app());
    let c = empty(&mut p);
    canvas_page(&mut p, c);
    // Two cards: one with the tool, one where somebody pressed twice.
    hit(&mut p, "plug-canvas.some-body-page:tool card");
    rest(&mut p);
    let r = part(&p, "page");
    let q = (r[0] + r[2] * 0.75, r[1] + r[3] * 0.7);
    for _ in 0..2 { p.rt.pointer_move(q.0, q.1); p.rt.pointer_down(q.0, q.1); p.rt.pointer_up(q.0, q.1); p.frames(1); }
    let had = Instant::now();
    while on(&p, c).len() < 2 && had.elapsed() < Duration::from_secs(5) { rest(&mut p) }
    rest(&mut p);
    // What is written on it is on the canvas after a moment.
    p.typed("Hello");
    p.wait(1.6);
    rest(&mut p);
    // The last letters come a tenth of a second later on a busy computer.
    let had = Instant::now();
    while on(&p, c).last().is_some_and(|x| x.said() != "Hello") && had.elapsed() < Duration::from_secs(5) { rest(&mut p) }
    let all = on(&p, c);
    assert_eq!(all.len(), 2);
    assert_eq!(all[1].said(), "Hello");
    let (one, two) = (on_page(&all[0]), on_page(&all[1]));
    // One is moved. It is there at once, stays there, and it is on the canvas.
    let a = middle(part(&p, &one));
    pull(&mut p, a, (a.0 + 60.0, a.1 + 90.0));
    let now = middle(part(&p, &one));
    assert!((now.0 - a.0 - 60.0).abs() < 8.0 && (now.1 - a.1 - 90.0).abs() < 8.0, "{a:?} {now:?}");
    rest(&mut p);
    assert_eq!(middle(part(&p, &one)), now, "it didn\u{2019}t jump");
    assert_ne!(on(&p, c)[0].at(), all[0].at());
    // An arrow is pulled from its edge to the other.
    let (r1, r2) = (part(&p, &one), part(&p, &two));
    pull(&mut p, (r1[0] + r1[2] + 20.0, r1[1] + r1[3] / 2.0), middle(r2));
    rest(&mut p);
    assert!(on(&p, c).iter().any(|t| matches!(t.what, What::Arrow { from, to, .. } if from == all[0].id && to == all[1].id)));
    // Wider at its corner.
    p.click(&format!("{DRAWN} {two}"));
    rest(&mut p);
    let r2 = part(&p, &two);
    pull(&mut p, (r2[0] + r2[2], r2[1] + r2[3]), (r2[0] + r2[2] + 80.0, r2[1] + r2[3]));
    rest(&mut p);
    assert!(matches!(on(&p, c)[1].what, What::Card { wide, .. } if wide > 240.0), "{:?}", on(&p, c)[1]);
    // With the keyboard: pushed, and deleted together with its arrow, and back again.
    let before = on(&p, c)[1].at().unwrap();
    p.key(Key::Escape);
    p.click(&format!("{DRAWN} {two}"));
    p.press(Key::Right, rune::Mods { shift: true, ..rune::Mods::NONE });
    rest(&mut p);
    assert_eq!(on(&p, c)[1].at().unwrap()[0], before[0] + 20.0);
    p.key(Key::Delete);
    rest(&mut p);
    assert_eq!(on(&p, c).len(), 1);
    hit(&mut p, "plug-canvas.some-body-page:undo");
    rest(&mut p);
    assert_eq!(on(&p, c).len(), 3);
    // A line drawn by hand.
    hit(&mut p, "plug-canvas.some-body-page:tool pen");
    rest(&mut p);
    let r = part(&p, "page");
    pull(&mut p, (r[0] + 40.0, r[1] + r[3] - 60.0), (r[0] + 160.0, r[1] + r[3] - 20.0));
    rest(&mut p);
    assert!(on(&p, c).iter().any(|t| matches!(t.what, What::Pen { .. })));
    // All of this by hand is a few lines in the list of what was done, and not one for each.
    let lines = p.rt.state.agents.did.iter().filter(|d| d.who == "plug:canvas.some-body").count();
    assert!(lines <= 3, "{lines} lines");
}

/// What somebody does in our Canvas, or an agent, or another device, is on the plugin's page, and the other way round.
#[test]
fn a_plugin_draws_on_the_same_canvas_as_everybody() {
    use apps::canvas::What;
    let mut p = open(sample::work());
    canvas_page(&mut p, 900);
    let had = on(&p, 900);
    let solid = had.iter().filter(|t| t.solid()).count();
    assert!(solid > 3 && had.iter().filter(|t| t.solid()).all(|t| there(&p, &format!("{DRAWN} {}", on_page(t)))));
    // Somebody else draws.
    let new = apps::canvas::Thing { id: 77_001, pos: 900.0, what: What::Card { at: [0.0, 0.0], wide: 220.0, tall: None, words: "From an agent".into(), hue: apps::canvas::Hue::Yellow } };
    let n = new.clone();
    p.rt.update(move |s, tx| { sandstone::agents::ops::apply(s, &[sandstone::agents::ops::Op::Things { canvas: 900, was: vec![], now: vec![n] }], Default::default(), true, tx).ok().unwrap(); });
    p.wait(1.0);
    until(&mut p, "it is drawn", |p| there(p, &format!("{DRAWN} {}", on_page(&new))));
    // The plugin draws, and our own Canvas has it.
    let a = ask(&mut p, "canvas.some-body", true, json!({ "do": "draw", "canvas": "384", "put": [{ "is": "shape", "sign": "redis", "words": "Redis", "x": 10.0, "y": 900.0 }], "gone": [format!("{:x}", new.id)] }));
    let id = u64::from_str_radix(a.get("ok").unwrap().as_array().unwrap()[0].as_str().unwrap(), 16).unwrap();
    drawn::shows(&mut p, 900);
    assert!(drawn::on_screen(&p, &drawn::key(id)) && !drawn::on_screen(&p, &drawn::key(new.id)));
    // While it is open in ours too.
    ask(&mut p, "canvas.some-body", true, json!({ "do": "draw", "canvas": "384", "gone": [format!("{id:x}")] }));
    p.wait(1.0);
    drawn::rest(&mut p);
    assert!(!drawn::on_screen(&p, &drawn::key(id)));
    // Both are one step, which the list of what was done takes back.
    let d = p.rt.state.agents.did[0].clone();
    assert_eq!((d.who.as_str(), d.back), ("plug:canvas.some-body", sandstone::store::Back::Can));
    let door = p.rt.state.agents.door.clone();
    let t = std::thread::spawn(move || sandstone::agents::ops::turn_back(&door, d.id));
    while !t.is_finished() { p.rt.invalidate(); p.frames(1); std::thread::sleep(Duration::from_millis(1)); }
    t.join().unwrap().unwrap();
    p.wait(1.0);
    drawn::rest(&mut p);
    assert!(drawn::on_screen(&p, &drawn::key(new.id)), "it is back");
}

#[test]
fn a_plugin_only_sees_the_canvases_somebody_chose() {
    use apps::canvas::What;
    let mut p = open(sample::work());
    let id = "canvas.some-body";
    put(&mut p, canvas_file(), From::Checked, vec![], vec![Spot::Space(None)]);
    let see = json!({ "do": "things", "canvas": "384" });
    assert!(no(&ask(&mut p, id, true, json!({ "do": "canvases" }))).contains("seeing canvases"));
    // Notes are something else than canvases.
    p.rt.update(|s, _| plug::change(s, "canvas.some-body", |p| p.allowed = vec![Want::Notes { change: true }, Want::Every]));
    no(&ask(&mut p, id, true, see.clone()));
    // A folder is no space.
    let f = folder(&p, "Harbour Tower");
    p.rt.update(move |s, _| plug::change(s, "canvas.some-body", |p| (p.allowed, p.spots) = (vec![Want::Canvases { change: false }], vec![Spot::Folder(f)])));
    assert_eq!(ask(&mut p, id, true, json!({ "do": "canvases" })).get("ok").unwrap().as_array().unwrap().len(), 0);
    no(&ask(&mut p, id, true, see.clone()));
    // It may look, and nothing more. A note on the canvas is only a place.
    p.rt.update(|s, _| plug::change(s, "canvas.some-body", |p| p.spots = vec![Spot::Space(None)]));
    let all = ask(&mut p, id, true, see.clone());
    let all = all.get("ok").unwrap().as_array().unwrap();
    let notes: Vec<&Value> = all.iter().filter(|t| t.get("is").unwrap().as_str() == Some("note")).collect();
    assert!(!notes.is_empty() && notes.iter().all(|n| n.get("words").unwrap().as_str() == Some("") && n.get("note").is_none()));
    let card = json!({ "do": "draw", "canvas": "384", "put": [{ "is": "card", "words": "x" }] });
    let had = on(&p, 900);
    no(&ask(&mut p, id, true, card.clone()));
    no(&ask(&mut p, id, true, json!({ "do": "draw_text", "canvas": "384", "text": "A -> B" })));
    no(&ask(&mut p, id, true, json!({ "do": "new_canvas", "name": "Mine" })));
    assert_eq!(on(&p, 900), had);
    // Now it may draw, but nothing that makes no sense.
    p.rt.update(|s, _| plug::change(s, "canvas.some-body", |p| p.allowed = vec![Want::Canvases { change: true }]));
    for bad in [json!({ "is": "arrow", "from": "1", "to": "abcdef" }), json!({ "is": "arrow" }), json!({ "is": "pen", "line": [[1, 2]] }), json!({ "is": "rocket" }), json!({ "is": "note", "note": "zz" })] {
        no(&ask(&mut p, id, true, json!({ "do": "draw", "canvas": "384", "put": [bad] })));
    }
    no(&ask(&mut p, id, true, json!({ "do": "draw", "canvas": "ffff", "put": [{ "is": "card" }] })));
    assert_eq!(on(&p, 900), had);
    // Moving a note that it can't read leaves it the same note.
    let n = had.iter().find(|t| matches!(t.what, What::Note { .. })).unwrap().clone();
    let What::Note { note, .. } = n.what else { unreachable!() };
    ask(&mut p, id, true, json!({ "do": "draw", "canvas": "384", "put": [{ "id": format!("{:x}", n.id), "is": "note", "x": 5.0, "y": 6.0 }] })).get("ok").unwrap();
    assert!(on(&p, 900).iter().any(|t| t.id == n.id && t.what == What::Note { at: [5.0, 6.0], note, room: None }));
    // Without a press, somebody is told what it did.
    ask(&mut p, id, false, card);
    assert!(p.rt.state.toast.as_ref().is_some_and(|t| t.words.contains("hanged")), "{:?}", p.rt.state.toast.as_ref().map(|t| t.words.clone()));
}

/// An app of ours that is made with the kit is there without being added, and nobody can put something else in its place.
#[test]
fn canvas_is_a_plugin_that_nobody_adds() {
    let mut p = open(sample::app());
    let c = p.rt.state.plugs.get("canvas.sandstone").unwrap();
    assert_eq!((c.from, c.app(), c.allowed.len()), (From::Us, Some(apps::Id::Canvas), c.about.wants.len()));
    // It isn't in the lists of what was added, on the disk or among those that search offers.
    assert_eq!(p.rt.state.plugs.added().count(), 0);
    p.rt.update(|s, tx| s.visit(apps::Page::Apps, tx));
    p.frames(3);
    assert!(there(&p, "shop-canvas") || says(&p, "Canvas"));
    assert!(plug::look(&p.rt.state, include_bytes!("../assets/plugins/canvas.wasm")).unwrap_err().contains("part of Sandstone"));
}

#[test]
fn a_note_that_a_plugin_opened_leads_back_to_it() {
    let mut p = open(sample::work());
    let id = "notes.troll";
    let n = p.rt.state.notes.iter().find(|h| h.title == "Fire strategy").unwrap();
    let (note, space) = (n.id, n.space);
    put(&mut p, &says_of(TROLL, r#"{"is":"text","text":"Hello"}"#), From::Checked, vec![Want::Notes { change: false }], vec![Spot::Space(space)]);
    go(&mut p, id);
    let page = p.rt.state.apps.page;
    ask(&mut p, id, true, json!({ "do": "open", "note": format!("{note:x}") })).get("ok").unwrap();
    until(&mut p, "the note is open", |p| p.rt.state.in_notes() && p.rt.state.open.as_ref().is_some_and(|h| h.id == note));
    let name = p.rt.state.plugs.get(id).unwrap().about.name.clone();
    p.frames(3);
    p.click("peek-whole");
    p.frames(3);
    let b = p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some("way-back")).unwrap();
    assert_eq!(b.label.as_deref(), Some(format!("Back to {name}").as_str()));
    p.click("way-back");
    assert!(p.rt.state.apps.page == page && says(&p, "Hello"), "it is there at once");
    // It was removed while its note was open: there is nothing to go back to.
    rest(&mut p);
    ask(&mut p, id, true, json!({ "do": "open", "note": format!("{note:x}") })).get("ok").unwrap();
    until(&mut p, "the note is open again", |p| p.rt.state.in_notes());
    p.rt.update(move |s, tx| plug::remove(s, id, tx));
    rest(&mut p);
    let b = p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some("way-back") && !e.exiting).and_then(|e| e.label);
    assert!(b.is_none_or(|l| !l.contains(&name)));
}
