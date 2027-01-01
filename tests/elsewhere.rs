//! Agents that aren't on their person's computer: a real client, without a window, against a real server, and the app
//! of the person beside it. AGENTS-ELSEWHERE.md in the server says what each of these is for.
#![cfg(unix)]
mod common;
#[path = "common/server.rs"]
mod server;

use common::Page;
use rune_json::{Value, json};
use sandstone::agents::{Level, Spot, Tab, take_back};
use sandstone::app::App;
use sandstone::store::{Back, Head, Sqlite};
use sandstone::sync::wire;
use server::*;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

/// A machine with a key on it.
struct Bot {
    key: String,
    /// As the app calls it.
    who: String,
    home: PathBuf,
    url: String,
    serve: Option<Child>,
}

impl Bot {
    /// Somebody makes an agent, and this machine gets its key.
    fn of(d: &mut Device, name: &str) -> Bot {
        let made = std::sync::Arc::new(std::sync::Mutex::new(None));
        let m = made.clone();
        d.p.rt.update(|s, _| sandstone::agents::key::hire(s, name, None, move |_, r, _| *m.lock().unwrap() = Some(r)));
        until(&mut [d], "it is made", |_| made.lock().unwrap().is_some());
        let (id, key) = made.lock().unwrap().take().unwrap().unwrap();
        let who = format!("@{id}");
        until(&mut [d], "the app knows the agent", |d| d[0].app().agents.get(&who).is_some());
        Bot { key, who, home: home(), url: d.url.clone(), serve: None }
    }

    /// Another machine with the same key.
    fn twin(&self) -> Bot {
        Bot { key: self.key.clone(), who: self.who.clone(), home: home(), url: self.url.clone(), serve: None }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_sandstone"));
        c.args(args).env_remove("SANDSTONE_DB").env("SANDSTONE_KEY", &self.key).env("SANDSTONE_SERVER", &self.url).env("XDG_DATA_HOME", &self.home).env("HOME", &self.home).stdin(Stdio::null());
        c
    }

    fn start(&mut self) { self.start_as(&["serve"], "600") }

    /// As on our own server: it goes when nobody called for so many seconds.
    fn start_as(&mut self, args: &[&str], quiet: &str) {
        self.serve = Some(self.command(args).env("SANDSTONE_QUIET", quiet).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().unwrap());
        let end = Instant::now() + Duration::from_secs(20);
        while std::os::unix::net::UnixStream::connect(self.copy().join("notes.sock")).is_err() {
            assert!(Instant::now() < end, "the client didn't start");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The power goes.
    fn kill(&mut self) {
        if let Some(mut c) = self.serve.take() {
            c.kill().unwrap();
            c.wait().unwrap();
        }
    }

    fn copy(&self) -> PathBuf {
        let mark = sandstone::sync::line::hash(format!("{} {}", self.url, self.key).as_bytes());
        self.home.join("sandstone/agents").join(&mark[..16])
    }

    fn begin(&self, tool: &str, args: Value) -> Receiver<Result<String, String>> {
        let (tell, answer) = channel();
        let mut c = self.command(&["call", tool, &rune_json::to_string(&args).unwrap()]);
        std::thread::spawn(move || {
            let o = c.output().unwrap();
            let text = |b: Vec<u8>| String::from_utf8(b).unwrap().trim_end().to_owned();
            tell.send(if o.status.success() { Ok(text(o.stdout)) } else { Err(text(o.stderr)) })
        });
        answer
    }
}

impl Drop for Bot {
    fn drop(&mut self) {
        self.kill();
        if let Some(pid) = pid(self) {
            let _ = Command::new("kill").arg(pid).status();
        }
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

/// The client that an agent started by itself.
fn pid(b: &Bot) -> Option<String> {
    let of = b.copy().join("notes.lock");
    let pid = std::fs::read_to_string(of).ok()?.trim().to_owned();
    // Never somebody else who has that number now.
    let line = std::fs::read_to_string(format!("/proc/{pid}/cmdline")).ok()?;
    line.contains("serve").then_some(pid)
}

fn home() -> PathBuf {
    // Short, because the way to a socket can't be long.
    let p = std::env::temp_dir().join(format!("sst-{:x}", sandstone::doc::new_id() >> 24));
    std::fs::create_dir_all(&p).unwrap();
    p
}

/// The app goes on until the agent has its answer.
fn end(all: &mut [&mut Device], a: &Receiver<Result<String, String>>) -> Result<String, String> {
    // Longer than the client waits for the notes to arrive, so that it says itself what was missing.
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        all.iter_mut().for_each(|d| d.step());
        if let Ok(x) = a.try_recv() {
            return x;
        }
        assert!(Instant::now() < end, "the agent heard nothing");
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn ok(d: &mut Device, b: &Bot, tool: &str, args: Value) -> String {
    let a = b.begin(tool, args);
    end(&mut [d], &a).unwrap_or_else(|e| panic!("{tool}: {e}"))
}

fn no(d: &mut Device, b: &Bot, tool: &str, args: Value) -> String {
    let a = b.begin(tool, args);
    match end(&mut [d], &a) { Ok(x) => panic!("{tool} was done: {x}"), Err(e) => e }
}

/// Asks until the answer has this in it: what was chosen a moment ago is on its way to that machine.
fn soon(d: &mut Device, b: &Bot, tool: &str, args: Value, has: &str) -> String {
    let from = Instant::now();
    loop {
        let a = b.begin(tool, args.clone());
        let x = end(&mut [d], &a);
        let text = match &x { Ok(t) | Err(t) => t.clone() };
        if text.contains(has) {
            return text;
        }
        assert!(from.elapsed() < Duration::from_secs(10), "{tool} never said {has:?}: {x:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Chooses what it may do, as on the page, and waits until the server knows.
fn may(d: &mut Device, b: &Bot, at: Spot, l: Level) {
    let who = b.who.clone();
    let w = who.clone();
    d.p.rt.update(move |s, _| { s.set_level(&w, at, Some(l)); });
    until(&mut [d], "the server knows", |d| {
        let me = d[0].app().sync.me.as_ref().unwrap();
        me.agents.iter().find(|a| format!("@{}", a.id) == who).unwrap().rules.iter().any(|r| r.level == l && match at {
            Spot::Folder(f) => r.item as u64 == f,
            Spot::Space(x) => r.item == 0 && Some(r.space) == x.map(|x| x as i64).or(me.personal()),
        })
    });
}

fn note(d: &Device, title: &str) -> Option<Head> {
    d.app().notes.iter().find(|h| h.title == title).cloned()
}

fn words(d: &Device, title: &str) -> String {
    let h = note(d, title).unwrap_or_else(|| panic!("no note {title}"));
    let mut rows = d.app().saver.hand().load(h.id).unwrap();
    rows.sort_by(|a, b| a.1.total_cmp(&b.1));
    rows.iter().skip(1).map(|r| r.0.text.clone()).collect::<Vec<_>>().join("|")
}

/// Ana, who pays, with a folder Work that has the note Plan, and the note Diary in no folder.
fn ana(s: &Server) -> Device {
    use sandstone::doc::{Data, Kind};
    use sandstone::store::{Folder, Store};
    let who = s.pays("ana@example.com");
    let page = |t: &str, x: &str| vec![Data::new(Kind::Title, t), Data::new(Kind::Text, x)];
    let mut db = filled(Sqlite::in_memory().unwrap(), vec![page("Plan", "First we measure."), page("Diary", "Nobody reads this.")]);
    db.put_folder(&Folder { id: 7001, name: "Work".into(), space: None, parent: None, pos: 1.0, color: None, columns: None, section: false, project: None, due: None, templates: false }).unwrap();
    let mut d = Device::of(s, App::new(Box::new(db)));
    d.p.rt.update(|s, tx| {
        s.agents.home = None;
        let id = s.notes.iter().find(|h| h.title == "Plan").unwrap().id;
        s.move_note(id, Some(7001), tx);
    });
    d.sign_in(&who);
    until(&mut [&mut d], "all of it is on the server", |d| d[0].done());
    d
}

const PERSONAL: Spot = Spot::Space(None);
const WORK: Spot = Spot::Folder(7001);

/// How our own server runs one for an agent on the web. The copy that it could read is gone soon after the last call, but never before
/// everything in it is sent.
#[test]
fn no_copy_stays_on_our_server() {
    let Some(mut s) = Server::start("wiped") else { return };
    let mut d = ana(&s);
    let mut b = Bot::of(&mut d, "Claude");
    let gone = |b: &mut Bot| b.serve.as_mut().unwrap().try_wait().unwrap();
    let ended = |d: &mut Device, b: &mut Bot| {
        let b = std::cell::RefCell::new(b);
        until(&mut [d], "it goes by itself", |_| gone(&mut b.borrow_mut()).is_some());
    };
    b.start_as(&["serve", "--idle", "--clean"], "3");
    may(&mut d, &b, PERSONAL, Level::Change);
    soon(&mut d, &b, "folders_list", json!({}), "Inbox");
    ok(&mut d, &b, "notes_create", json!({ "title": "Progress", "text": "Half of it is done." }));
    assert!(b.copy().join("notes.db").exists() || std::fs::read_dir(b.copy()).unwrap().count() > 1, "while it works there is one");
    ended(&mut d, &mut b);
    assert!(gone(&mut b).unwrap().success() && !b.copy().exists(), "nothing of it is left");
    until(&mut [&mut d], "its words are here", |d| note(d[0], "Progress").is_some());

    // It is called again, and has everything again.
    b.start_as(&["serve", "--idle", "--clean"], "3");
    let got = soon(&mut d, &b, "notes_read", json!({ "notes": ["Progress"] }), "Half of it");
    assert!(got.contains("Half of it is done."), "{got}");
    // The rest of our server is away as it writes. It waits with that, however long nobody calls.
    s.down();
    let said = ok(&mut d, &b, "notes_write", json!({ "note": "Progress", "append": "And the rest." }));
    assert!(said.contains("kept on this machine"), "{said}");
    let end = Instant::now() + Duration::from_secs(6);
    until(&mut [&mut d], "some time passes", |_| Instant::now() > end);
    assert!(gone(&mut b).is_none() && b.copy().exists(), "what wasn\u{2019}t sent is not thrown away");
    s.back();
    until(&mut [&mut d], "it is here", |d| { let _ = note(d[0], "Progress"); words(d[0], "Progress").contains("And the rest.") });
    ended(&mut d, &mut b);
    assert!(!b.copy().exists());
}

#[test]
fn an_agent_on_a_server_reads_and_writes() {
    let Some(s) = Server::start("elsewhere") else { return };
    let mut d = ana(&s);
    let mut b = Bot::of(&mut d, "Claude");
    b.start();
    // Nothing, before Ana chooses.
    let why = no(&mut d, &b, "folders_list", json!({}));
    assert!(why.contains("may not see anything"), "{why}");
    may(&mut d, &b, WORK, Level::Read);
    let got = soon(&mut d, &b, "notes_search", json!({}), "Plan");
    assert!(!got.contains("Diary"), "{got}");
    let got = ok(&mut d, &b, "notes_read", json!({ "notes": ["Plan"] }));
    assert!(got.contains("First we measure.") && got.contains("Personal / Work"), "{got}");
    let why = no(&mut d, &b, "notes_write", json!({ "note": "Plan", "append": "No." }));
    assert!(why.contains("change nothing there"), "{why}");
    let why = no(&mut d, &b, "notes_read", json!({ "notes": ["Diary"] }));
    assert!(why.contains("There is no note"), "{why}");

    // It may change things. What it hears as done is on the server at that moment.
    may(&mut d, &b, PERSONAL, Level::Change);
    may(&mut d, &b, WORK, Level::Change);
    soon(&mut d, &b, "folders_list", json!({}), "Inbox");
    let said = ok(&mut d, &b, "notes_write", json!({ "note": "Plan", "append": "- [x] Measured" }));
    assert!(!said.contains("kept on this machine"), "{said}");
    // It has the key at once, however quickly the two choices followed each other.
    let said = ok(&mut d, &b, "notes_create", json!({ "title": "Progress", "text": "Half of it is done." }));
    assert!(!said.contains("kept on this machine"), "{said}");
    b.kill();
    let mut other = Device::new(&s);
    other.sign_in(&s.again("ana@example.com"));
    until(&mut [&mut d, &mut other], "it is on another device", |d| note(d[1], "Progress").is_some() && d[1].done());
    assert_eq!(words(&other, "Plan"), "First we measure.|Measured");
    // In Personal, and not in a space beside it.
    assert_eq!(note(&other, "Progress").unwrap().space, None);

    // Both devices list what it did, with its name, and the undo works on the one that wasn't there.
    until(&mut [&mut d, &mut other], "both have the list", |all| all.iter().all(|d| d.app().agents.did.len() == all[0].app().agents.did.len() && d.app().agents.did.first().is_some_and(|x| x.words.contains("Progress"))));
    let line = other.app().agents.did[0].clone();
    assert_eq!((line.who.as_str(), line.back, other.app().agents.name(&line.who)), (b.who.as_str(), Back::Can, "Claude"));
    let wrote = other.app().agents.did.iter().find(|x| x.words.contains("Plan") && x.back == Back::Can).unwrap().id;
    other.p.rt.update(move |s, _| take_back(s, wrote));
    until(&mut [&mut d, &mut other], "it is undone on both", |all| all.iter().all(|d| d.app().agents.did.iter().any(|x| x.id == wrote && x.back == Back::Undone) && words(d, "Plan") == "First we measure."));
    let made = line.id;
    d.p.rt.update(move |s, _| take_back(s, made));
    until(&mut [&mut d, &mut other], "the new note is in the Trash", |all| all.iter().all(|d| note(d, "Progress").is_some_and(|h| h.trashed.is_some())));

    // The page says who it is and when it was here.
    d.p.rt.update(|s, tx| sandstone::agents::open(s, Tab::Who, tx));
    d.step();
    assert!(d.says("Claude") && d.says("Last used today"));
}

#[test]
fn a_machine_without_a_connection_keeps_what_an_agent_did() {
    let Some(mut s) = Server::start("cut") else { return };
    let mut d = ana(&s);
    let mut b = Bot::of(&mut d, "Claude");
    may(&mut d, &b, PERSONAL, Level::Change);
    b.start();
    ok(&mut d, &b, "notes_read", json!({ "notes": ["Plan"] }));
    s.down();
    // It reads what it has, and is told how old that is.
    let got = soon(&mut d, &b, "notes_read", json!({ "notes": ["Plan"] }), "has no connection to Sandstone");
    assert!(got.contains("First we measure."), "{got}");
    // It writes, and is told that nobody has that yet.
    let said = ok(&mut d, &b, "notes_write", json!({ "note": "Plan", "append": "Second we cut." }));
    assert!(said.contains("kept on this machine") && said.contains("don't do it again"), "{said}");
    // The power goes, and comes back before the server does. Nothing is lost.
    b.kill();
    b.start();
    let got = ok(&mut d, &b, "notes_read", json!({ "notes": ["Plan"] }));
    assert!(got.contains("Second we cut.") && got.contains("has no connection"), "{got}");
    s.back();
    until(&mut [&mut d], "Ana has it", |d| words(d[0], "Plan") == "First we measure.|Second we cut." && d[0].done());
    until(&mut [&mut d], "and the line about it", |d| d[0].app().agents.did.iter().any(|x| x.back == Back::Can && x.words.contains("Plan")));
}

#[test]
fn a_machine_that_never_had_a_connection_says_so() {
    let Some(mut s) = Server::start("never") else { return };
    let mut d = ana(&s);
    let mut b = Bot::of(&mut d, "Claude");
    may(&mut d, &b, PERSONAL, Level::Read);
    s.down();
    b.start();
    let why = no(&mut d, &b, "folders_list", json!({}));
    assert!(why.contains("can\u{2019}t be reached from this machine"), "{why}");
    // It goes on trying by itself.
    s.back();
    soon(&mut d, &b, "folders_list", json!({}), "Work");
}

#[test]
fn a_person_and_two_machines_write_in_one_note() {
    let Some(s) = Server::start("together") else { return };
    let mut d = ana(&s);
    let mut b = Bot::of(&mut d, "Claude");
    let mut c = b.twin();
    may(&mut d, &b, PERSONAL, Level::Change);
    b.start();
    c.start();
    for x in [&b, &c] { ok(&mut d, x, "notes_read", json!({ "notes": ["Plan"] })); }
    // All at the same time, again and again.
    for i in 0..6 {
        let asked = [&b, &c].map(|x| x.begin("notes_write", json!({ "note": "Plan", "append": format!("{} {i}", if x.home == b.home { "One" } else { "Two" }) })));
        d.p.rt.update(move |s, _| {
            let id = s.notes.iter().find(|h| h.title == "Plan").unwrap().id;
            s.open_note(id);
        });
        for a in &asked { end(&mut [&mut d], a).unwrap(); }
    }
    until(&mut [&mut d], "all twelve lines are here", |d| d[0].done() && words(d[0], "Plan").split('|').count() == 13);
    let all = words(&d, "Plan");
    for i in 0..6 { assert!(all.contains(&format!("One {i}")) && all.contains(&format!("Two {i}")), "{all}"); }
    // An agent can't write over what it has not seen.
    let id = note(&d, "Plan").unwrap().id;
    d.p.rt.update(move |s, _| s.open_note(id));
    let why = no(&mut d, &b, "notes_write", json!({ "note": "Plan", "old": "First we guess.", "new": "x" }));
    assert!(why.contains("Read it again"), "{why}");
}

#[test]
fn many_agents_on_one_machine_start_one_client() {
    let Some(s) = Server::start("many") else { return };
    let mut d = ana(&s);
    let b = Bot::of(&mut d, "Claude");
    may(&mut d, &b, PERSONAL, Level::Change);
    // Nothing runs yet. Six of them begin at the same moment.
    let all: Vec<_> = (0..6).map(|i| b.begin("notes_create", json!({ "title": format!("Note {i}") }))).collect();
    for a in &all { end(&mut [&mut d], a).unwrap(); }
    until(&mut [&mut d], "all six are here", |d| (0..6).all(|i| note(d[0], &format!("Note {i}")).is_some()));
    let running = std::fs::read_dir("/proc").unwrap().flatten().filter(|p| {
        std::fs::read(p.path().join("environ")).is_ok_and(|e| String::from_utf8_lossy(&e).contains(&b.key)) && std::fs::read_to_string(p.path().join("cmdline")).is_ok_and(|c| c.contains("serve"))
    }).count();
    assert_eq!(running, 1);
    assert!(pid(&b).is_some(), "it says which program it is");
}

#[test]
fn an_agent_asks_its_person_wherever_they_are() {
    let Some(mut s) = Server::start("asks") else { return };
    let mut d = ana(&s);
    let mut b = Bot::of(&mut d, "Claude");
    may(&mut d, &b, PERSONAL, Level::Ask);
    b.start();
    ok(&mut d, &b, "folders_list", json!({}));
    let mut other = Device::new(&s);
    other.sign_in(&s.again("ana@example.com"));
    until(&mut [&mut d, &mut other], "the other device is ready", |d| d[1].done() && note(d[1], "Plan").is_some());

    let write = |x: &str| json!({ "note": "Plan", "append": x, "why": "You asked for it" });
    let card = |d: &Device| d.app().agents.asks.first().map(|a| (a.wants.clone(), a.why.clone(), a.place.clone()));
    // Yes, on one of them. The card goes away on the other.
    let a = b.begin("notes_write", write("Yes."));
    until(&mut [&mut d, &mut other], "both show the card", |all| all.iter().all(|d| card(d).is_some()));
    let (wants, why, place) = card(&other).unwrap();
    assert!(wants.contains("Plan") && why == "You asked for it" && place.contains("Work"), "{wants} {why} {place}");
    assert!(d.says("Claude wants to") && d.says("Yes."));
    assert!(!d.says("Don\u{2019}t ask again"), "the server asks each time, so that can't be offered");
    d.p.wait(0.6);
    d.p.rt.update(|s, tx| sandstone::agents::answer(s, true, tx));
    end(&mut [&mut d, &mut other], &a).unwrap();
    until(&mut [&mut d, &mut other], "both have it", |all| all.iter().all(|d| words(d, "Plan").ends_with("Yes.") && card(d).is_none()));

    // No.
    let a = b.begin("notes_write", write("No."));
    until(&mut [&mut d, &mut other], "both show the card", |all| all.iter().all(|d| card(d).is_some()));
    other.p.wait(0.6);
    other.p.rt.update(|s, tx| sandstone::agents::answer(s, false, tx));
    let why = end(&mut [&mut d, &mut other], &a).unwrap_err();
    assert!(why.contains("said no"), "{why}");
    until(&mut [&mut d, &mut other], "no card is left", |all| all.iter().all(|d| card(d).is_none()));

    // The server goes away while the card is there. It comes back with it.
    let a = b.begin("notes_write", write("After all."));
    until(&mut [&mut d, &mut other], "both show the card", |all| all.iter().all(|d| card(d).is_some()));
    s.down();
    until(&mut [&mut d, &mut other], "nobody could answer it", |all| all.iter().all(|d| card(d).is_none()));
    s.back();
    until(&mut [&mut d, &mut other], "it is asked again", |all| all.iter().all(|d| card(d).is_some()));
    d.p.wait(0.6);
    d.p.rt.update(|s, tx| sandstone::agents::answer(s, true, tx));
    end(&mut [&mut d, &mut other], &a).unwrap();
    until(&mut [&mut d], "it is done", |d| words(d[0], "Plan").ends_with("After all."));

    // The agent goes. So does its card.
    let mut c = b.command(&["call", "notes_write", &rune_json::to_string(&write("Gone.")).unwrap()]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    until(&mut [&mut d, &mut other], "both show the card", |all| all.iter().all(|d| card(d).is_some()));
    c.kill().unwrap();
    c.wait().unwrap();
    until(&mut [&mut d, &mut other], "the card is gone", |all| all.iter().all(|d| card(d).is_none()));

    // A new choice answers what waits.
    let a = b.begin("notes_write", write("By choice."));
    until(&mut [&mut d], "the card", |d| card(d[0]).is_some());
    may(&mut d, &b, PERSONAL, Level::Change);
    end(&mut [&mut d, &mut other], &a).unwrap();
    until(&mut [&mut d], "it is done", |d| words(d[0], "Plan").ends_with("By choice."));
}

#[test]
fn a_key_that_was_taken_back_is_over_at_once() {
    let Some(s) = Server::start("taken") else { return };
    let mut d = ana(&s);
    let mut b = Bot::of(&mut d, "Claude");
    may(&mut d, &b, PERSONAL, Level::Ask);
    b.start();
    ok(&mut d, &b, "folders_list", json!({}));
    assert!(b.copy().join("notes.db").exists());
    // In the middle of a call.
    let a = b.begin("notes_write", json!({ "note": "Plan", "append": "No." }));
    until(&mut [&mut d], "the card", |d| !d[0].app().agents.asks.is_empty());
    d.ask("DELETE", &format!("/agents/{}", &b.who[1..]), None).unwrap();
    let why = end(&mut [&mut d], &a).unwrap_err();
    assert!(why.contains("doesn\u{2019}t work any more") || why.contains("Sandstone was closed") || why.contains("is closing"), "{why}");
    // The client ends by itself, and takes the notes on that machine with it.
    let end = Instant::now() + Duration::from_secs(10);
    let how = loop {
        if let Some(x) = b.serve.as_mut().unwrap().try_wait().unwrap() { break x; }
        assert!(Instant::now() < end, "it goes on");
        d.step();
        std::thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(how.code(), Some(1));
    assert!(!b.copy().exists(), "the notes are still there");
    b.serve = None;
    let why = no(&mut d, &b, "folders_list", json!({}));
    assert!(why.contains("doesn\u{2019}t work any more"), "{why}");
    until(&mut [&mut d], "it is off the page", |d| d[0].app().agents.on().next().is_none());
}

#[test]
fn an_old_client_says_how_to_update_it() {
    let Some(mut s) = Server::start("outdated") else { return };
    let mut d = ana(&s);
    let mut b = Bot::of(&mut d, "Claude");
    may(&mut d, &b, PERSONAL, Level::Read);
    b.start();
    ok(&mut d, &b, "folders_list", json!({}));
    s.asks_for("9");
    soon(&mut d, &b, "folders_list", json!({}), "is too old. Update it with: curl");
    // The copy stays, for after the update.
    b.kill();
    assert!(b.copy().join("notes.db").exists());
}

#[test]
fn a_client_goes_on_after_the_server_was_put_back() {
    let Some(mut s) = Server::start("putback") else { return };
    let mut d = ana(&s);
    let mut b = Bot::of(&mut d, "Claude");
    may(&mut d, &b, PERSONAL, Level::Change);
    b.start();
    ok(&mut d, &b, "notes_create", json!({ "title": "Before" }));
    s.backup();
    ok(&mut d, &b, "notes_create", json!({ "title": "After" }));
    s.restore();
    // What it made after the backup is only on its own machine and on Ana's device. Nothing of it is lost.
    until(&mut [&mut d], "all is well again", |d| d[0].done() && note(d[0], "Before").is_some() && note(d[0], "After").is_some());
    let mut other = Device::new(&s);
    other.sign_in(&s.again("ana@example.com"));
    until(&mut [&mut d, &mut other], "a new device has both", |all| note(all[1], "Before").is_some() && note(all[1], "After").is_some());
    let got = soon(&mut d, &b, "notes_search", json!({}), "After");
    assert!(got.contains("Before"), "{got}");
    ok(&mut d, &b, "notes_write", json!({ "note": "After", "append": "Still here." }));
    until(&mut [&mut d], "it goes on", |d| words(d[0], "After") == "Still here.");
}

#[test]
fn an_agent_that_calls_without_end_is_slowed_down() {
    let Some(s) = Server::start("wild") else { return };
    let mut d = ana(&s);
    let mut b = Bot::of(&mut d, "Claude");
    may(&mut d, &b, PERSONAL, Level::Read);
    b.start();
    ok(&mut d, &b, "folders_list", json!({}));
    let all: Vec<_> = (0..64).map(|_| b.begin("folders_list", json!({}))).collect();
    let no = all.iter().filter(|a| end(&mut [&mut d], a).is_err_and(|e| e.contains("more than 60 calls in a minute") || e.contains("busy with other calls"))).count();
    assert!(no >= 5, "{no}");
}

#[test]
fn all_agents_stop_at_one_press() {
    let Some(s) = Server::start("stops") else { return };
    let mut d = ana(&s);
    let mut b = Bot::of(&mut d, "Claude");
    may(&mut d, &b, PERSONAL, Level::Change);
    b.start();
    ok(&mut d, &b, "folders_list", json!({}));
    let mut other = Device::new(&s);
    other.sign_in(&s.again("ana@example.com"));
    until(&mut [&mut d, &mut other], "ready", |d| d[1].done());
    d.p.rt.update(|s, _| s.pause_agents(true));
    until(&mut [&mut d, &mut other], "the other device shows it", |all| all[1].app().agents.paused);
    let why = soon(&mut d, &b, "folders_list", json!({}), "has paused all agents");
    assert!(why.contains("under Agents"));
    other.p.rt.update(|s, _| s.pause_agents(false));
    until(&mut [&mut d, &mut other], "both go on", |all| !all[0].app().agents.paused);
    soon(&mut d, &b, "folders_list", json!({}), "Work");
}

#[test]
fn an_agent_speaks_the_protocol_with_a_key() {
    use std::io::{BufRead, BufReader, Write};
    let Some(s) = Server::start("protocol") else { return };
    let mut d = ana(&s);
    let b = Bot::of(&mut d, "Claude");
    may(&mut d, &b, PERSONAL, Level::Change);
    // The way an agent starts it: one program, with the key around it.
    let mut c = b.command(&["mcp"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let mut to = c.stdin.take().unwrap();
    let (tell, hear) = channel();
    let out = BufReader::new(c.stdout.take().unwrap());
    std::thread::spawn(move || out.lines().map_while(Result::ok).try_for_each(|l| tell.send(l)));
    let mut n = 0;
    let mut say = |d: &mut Device, method: &str, params: Value| {
        n += 1;
        writeln!(to, "{}", rune_json::to_string(&json!({ "jsonrpc": "2.0", "id": n, "method": method, "params": params })).unwrap()).unwrap();
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            d.step();
            if let Ok(l) = hear.try_recv() && l.contains(&format!("\"id\":{n}")) { return l; }
            assert!(Instant::now() < end, "{method} heard nothing");
            std::thread::sleep(Duration::from_millis(3));
        }
    };
    let hello = say(&mut d, "initialize", json!({ "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "claude-code", "version": "1" } }));
    assert!(hello.contains("2025-06-18"), "{hello}");
    assert!(say(&mut d, "tools/list", json!({})).contains("notes_write"));
    let got = say(&mut d, "tools/call", json!({ "name": "notes_read", "arguments": { "notes": ["Plan"] } }));
    assert!(got.contains("First we measure."), "{got}");
    // “me” is the person and not the agent.
    say(&mut d, "tools/call", json!({ "name": "notes_people", "arguments": { "notes": ["Plan"], "add": ["me"] } }));
    until(&mut [&mut d], "Ana has the note", |d| note(d[0], "Plan").unwrap().people.len() == 1);
    let me = d.app().sync.me.as_ref().unwrap().id;
    let a: i64 = b.who[1..].parse().unwrap();
    assert_eq!(note(&d, "Plan").unwrap().people.iter().map(|g| (g.who, g.by)).collect::<Vec<_>>(), [(me, a)]);
    drop(say);
    drop(to);
    assert!(c.wait().unwrap().success());
}

#[test]
fn an_agent_goes_no_further_than_its_guest() {
    let Some(s) = Server::start("guests") else { return };
    let mut a = ana(&s);
    let x = a.p.rt.state.add_space("Studio");
    let f = a.p.rt.state.add_folder_to("Shown", None, Some(x));
    let (plan, diary) = (note(&a, "Plan").unwrap().id, note(&a, "Diary").unwrap().id);
    a.p.rt.update(move |s, tx| {
        s.move_note_to(plan, Some(x), Some(f), tx);
        s.move_note_to(diary, Some(x), None, tx);
    });
    until(&mut [&mut a], "it is sent", |d| d[0].done());
    let mut b = Device::new(&s);
    b.sign_in(&s.pays("bo@example.com"));
    a.invites(server::What::Folder(f), server::Level::Read, "bo@example.com");
    until(&mut [&mut a, &mut b], "the invitation is there", |d| !d[1].app().sync.me.as_ref().unwrap().invites.is_empty());
    let i = b.app().sync.me.as_ref().unwrap().invites[0].id;
    b.joins(i);
    until(&mut [&mut a, &mut b], "the note is there", |d| note(d[1], "Plan").is_some());

    let bot = Bot::of(&mut b, "Codex");
    may(&mut b, &bot, Spot::Space(Some(x)), Level::Change);
    let got = soon(&mut b, &bot, "notes_search", json!({}), "Plan");
    assert!(!got.contains("Diary"), "{got}");
    let why = no(&mut b, &bot, "notes_write", json!({ "note": "Plan", "append": "No." }));
    assert!(why.contains("only read") || why.contains("change nothing") || why.contains("may read"), "{why}");
    // Bo may change it now, and so may the agent. Then Bo is out, and so is the agent.
    let who = b.app().sync.me.as_ref().unwrap().id;
    a.ask("PATCH", &format!("/spaces/{x}/people/{who}"), Some(&json!({ "item": f.to_string(), "level": "edit" }))).unwrap();
    until(&mut [&mut a, &mut b], "Bo may write", |d| note(d[1], "Plan").is_some_and(|h| d[1].app().may_edit(&h)));
    soon(&mut b, &bot, "notes_write", json!({ "note": "Plan", "append": "From Bo\u{2019}s agent." }), "Plan");
    until(&mut [&mut a, &mut b], "Ana reads it", |d| words(d[0], "Plan").ends_with("From Bo\u{2019}s agent."));
    // It is an agent on Ana's side too, and Ana can't change what it may do.
    assert!(a.app().agents.on().next().is_none());
    a.ask("DELETE", &format!("/spaces/{x}/people/{who}"), None).unwrap();
    until(&mut [&mut a, &mut b], "Bo is out", |d| note(d[1], "Plan").is_none());
    let why = no(&mut b, &bot, "notes_read", json!({ "notes": ["Plan"] }));
    assert!(!why.contains("measure"), "{why}");
}

#[test]
fn a_key_is_made_and_taken_back_on_the_page() {
    use sandstone::agents::key::Step;
    use sandstone::over::Over;
    let Some(s) = Server::start("page") else { return };
    let mut d = ana(&s);
    let made = |d: &Device| match &d.app().over { Some(Over::Key(k)) => match &k.step { Step::Made { key, .. } => Some(key.clone()), _ => None }, _ => None };
    d.p.rt.update(|s, tx| sandstone::agents::open(s, Tab::Who, tx));
    d.p.wait(0.4);
    assert!(d.says("On a server") && d.says("On the web"));
    d.p.click("far-server");
    d.p.wait(0.4);
    // Without a name nothing is made.
    d.p.click("key-make");
    d.p.wait(0.2);
    assert!(d.says("Give it a name first"));
    d.p.typed("Claude on the build machine");
    d.p.click("key-make");
    until(&mut [&mut d], "the key is shown", |d| made(d[0]).is_some());
    let key = made(&d).unwrap();
    d.p.wait(0.2);
    assert!(key.starts_with("sand_") && d.says(&key));
    d.p.click("key-done");
    d.p.wait(0.4);
    let who = d.app().agents.on().next().unwrap().id.clone();
    assert!(d.says("Claude on the build machine") && d.says("used yet") && !d.says(&key), "the key is gone from the screen");
    assert_eq!(d.app().agents.kind(&who), "claude");
    // It works, and the page says from where.
    let b = Bot { key, who: who.clone(), home: home(), url: d.url.clone(), serve: None };
    may(&mut d, &b, PERSONAL, Level::Read);
    soon(&mut d, &b, "folders_list", json!({}), "Work");
    // A new key, and the old one is over.
    d.p.click(&format!("agent-{who}"));
    d.p.wait(0.3);
    d.p.click("ag-key");
    until(&mut [&mut d], "another key", |d| made(d[0]).is_some_and(|k| k != b.key));
    let new = Bot { key: made(&d).unwrap(), who: who.clone(), home: home(), url: d.url.clone(), serve: None };
    // That machine hears it a moment after the app does, and answered from its own copy until then.
    let from = Instant::now();
    loop {
        let a = b.begin("folders_list", json!({}));
        match end(&mut [&mut d], &a) {
            Err(why) if why.contains("doesn\u{2019}t work any more") || why.contains("clos") => break,
            x => assert!(from.elapsed() < Duration::from_secs(3), "{x:?}"),
        }
    }
    soon(&mut d, &new, "folders_list", json!({}), "Work");
    d.p.click("key-done");
    d.p.wait(0.4);
    d.p.click(&format!("agent-{who}"));
    d.p.wait(0.3);
    d.p.click("ag-off");
    // The server can say so before it answers.
    until(&mut [&mut d], "it is disconnected, and it says so", |d| d[0].app().agents.on().next().is_none() && d[0].app().toast.as_ref().is_some_and(|t| t.words.contains("is disconnected")));
}

/// Somebody's browser, or a program on the web. It keeps cookies and follows nothing.
#[derive(Default)]
struct Browser {
    at: String,
    cookies: std::collections::BTreeMap<String, String>,
    token: String,
}

struct Page2 {
    status: u16,
    to: String,
    body: String,
}

fn plain(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

fn form(all: &[(&str, &str)]) -> String {
    all.iter().map(|(k, v)| format!("{}={}", plain(k), plain(v))).collect::<Vec<_>>().join("&")
}

impl Browser {
    fn ask(&mut self, method: &str, path: &str, kind: &str, body: &str) -> Page2 {
        use std::io::{Read, Write};
        let mut c = std::net::TcpStream::connect(&self.at).unwrap();
        c.set_read_timeout(Some(Duration::from_secs(40))).unwrap();
        let cookies = self.cookies.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join("; ");
        let mut head = format!("{method} {path} HTTP/1.0\r\nHost: {}\r\nSec-Fetch-Site: same-origin\r\nAccept: application/json, text/event-stream\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n", self.at, body.len());
        if !cookies.is_empty() { head += &format!("Cookie: {cookies}\r\n") }
        if !self.token.is_empty() { head += &format!("Authorization: Bearer {}\r\n", self.token) }
        write!(c, "{head}\r\n{body}").unwrap();
        let mut all = Vec::new();
        c.read_to_end(&mut all).unwrap();
        let all = String::from_utf8(all).unwrap();
        let (head, body) = all.split_once("\r\n\r\n").unwrap();
        let mut to = String::new();
        for l in head.lines() {
            let Some((k, v)) = l.split_once(": ") else { continue };
            match k.to_lowercase().as_str() {
                "location" => to = v.into(),
                "set-cookie" => {
                    let (k, v) = v.split(';').next().unwrap().split_once('=').unwrap();
                    self.cookies.insert(k.into(), v.into());
                }
                _ => {}
            }
        }
        Page2 { status: head[9..12].parse().unwrap(), to, body: body.into() }
    }

    fn post(&mut self, path: &str, all: &[(&str, &str)]) -> Page2 {
        self.ask("POST", path, "application/x-www-form-urlencoded", &form(all))
    }

    fn json(&mut self, path: &str, v: &Value) -> Page2 {
        self.ask("POST", path, "application/json", &rune_json::to_string(v).unwrap())
    }

    /// Calls an action, while the apps go on.
    fn call(&mut self, all: &mut [&mut Device], id: i64, tool: &str, args: Value) -> String {
        let (at, token) = (self.at.clone(), self.token.clone());
        let (tell, hear) = channel();
        let m = json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": tool, "arguments": args } });
        std::thread::spawn(move || {
            let p = Browser { at, token, ..Browser::default() }.json("/mcp", &m);
            tell.send(if p.status == 200 { Ok(p.body) } else { Err(format!("{} {}", p.status, p.body)) })
        });
        end(all, &hear).unwrap()
    }
}

/// Lets an agent on the web in, as somebody does in their browser.
fn on_the_web(s: &Server, d: &mut Device, email: &str, level: &str) -> Browser {
    let mut b = Browser { at: s.url.replace("http://", ""), ..Browser::default() };
    let back = "http://127.0.0.1:9/back";
    let made = b.json("/connect/register", &json!({ "client_name": "Web tool", "redirect_uris": [back] }));
    let program = wire::text(&rune_json::parse_owned(&made.body).unwrap(), "client_id");
    // The secret and its mark, from the standard.
    let (secret, mark) = ("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk", "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
    let q = form(&[("response_type", "code"), ("client_id", &program), ("redirect_uri", back), ("code_challenge", mark), ("code_challenge_method", "S256"), ("state", "s")]);
    assert!(b.ask("GET", &format!("/connect?{q}"), "", "").body.contains("Web tool wants to use your notes"));
    // Not more than two codes in a minute go to one address, and that was one for the app.
    assert_eq!(b.post(&format!("/connect/code?{q}"), &[("email", email)]).status, 303);
    let code = s.code(email);
    let p = b.post(&format!("/connect/enter?{q}"), &[("code", &code)]);
    assert_eq!(p.status, 303, "{}", p.body);
    let page = b.ask("GET", &format!("/connect?{q}"), "", "").body;
    let space = page.split("name=\"space.").nth(1).unwrap().split('"').next().unwrap().to_owned();
    let p = b.post(&format!("/connect/allow?{q}"), &[("answer", "yes"), (&format!("space.{space}"), level)]);
    let code = p.to.split("code=").nth(1).unwrap().split('&').next().unwrap().to_owned();
    let p = b.post("/connect/token", &[("grant_type", "authorization_code"), ("client_id", &program), ("redirect_uri", back), ("code", &code), ("code_verifier", secret)]);
    assert_eq!(p.status, 200, "{}", p.body);
    until(&mut [d], "the app shows it", |d| d[0].app().agents.on().any(|a| a.name == "Web tool") && !d[0].app().sync.held.strangers.is_empty());
    // It was let in in a browser. Its person says so in the app too, and only then has it the keys.
    let all = d.app().sync.held.strangers.clone();
    for (_, who) in all.into_iter().filter(|x| x.0 == 0) {
        let a = d.app().me().unwrap().agents.iter().find(|a| a.id == who).unwrap().clone();
        sandstone::safe::trust_agent(&mut d.p.rt.state, &a);
    }
    until(&mut [d], "it has the keys", |d| d[0].app().sync.held.strangers.is_empty() && d[0].app().me().unwrap().agents.iter().filter(|a| a.live && a.web).all(|a| a.boxes.iter().all(|b| b.2 > 0)));
    Browser { at: b.at, token: wire::text(&rune_json::parse_owned(&p.body).unwrap(), "access_token"), ..Browser::default() }
}

#[test]
fn an_agent_on_the_web_reads_and_writes() {
    let Some(s) = Server::start("web") else { return };
    let mut d = ana(&s);
    let mut b = on_the_web(&s, &mut d, "ana@example.com", "ask");
    let v = json!({ "protocolVersion": "2025-11-25", "capabilities": {}, "clientInfo": { "name": "x", "version": "1" } });
    let hello = b.json("/mcp", &json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": v })).body;
    assert!(hello.contains("2025-11-25") && hello.contains("keeps their notes"), "{hello}");
    assert!(b.json("/mcp", &json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })).body.contains("notes_write"));
    let got = b.call(&mut [&mut d], 3, "notes_read", json!({ "notes": ["Plan"] }));
    assert!(got.contains("First we measure.") && !got.contains("event:"), "{got}");

    // It asks, and the answer becomes a stream until Ana says yes.
    let from = Instant::now();
    let mut one = Browser { at: b.at.clone(), token: b.token.clone(), ..Browser::default() };
    let (tell, hear) = channel();
    std::thread::spawn(move || tell.send(Ok(one.json("/mcp", &json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "notes_write", "arguments": { "note": "Plan", "append": "From the web." } } })).body)));
    until(&mut [&mut d], "the card", |d| !d[0].app().agents.asks.is_empty());
    while from.elapsed() < Duration::from_millis(2500) { d.step(); }
    d.p.wait(0.6);
    d.p.rt.update(|s, tx| sandstone::agents::answer(s, true, tx));
    let said = end(&mut [&mut d], &hear).unwrap();
    assert!(said.contains("event: message") && said.contains("\"isError\":false"), "{said}");
    until(&mut [&mut d], "it is there", |d| words(d[0], "Plan").ends_with("From the web.") && d[0].app().agents.did.iter().any(|x| x.back == Back::Can));

    // One copy of it runs, with little memory.
    let dir = std::fs::read_dir(Server::agents(s.port)).unwrap().flatten().next().unwrap().path();
    let pid = std::fs::read_to_string(dir.join("notes.lock")).unwrap();
    let kb: u64 = std::fs::read_to_string(format!("/proc/{}/status", pid.trim())).unwrap().lines().find(|l| l.starts_with("VmRSS")).unwrap().split_whitespace().nth(1).unwrap().parse().unwrap();
    eprintln!("a client takes {} MB", kb / 1024);
    assert!(kb < 150 * 1024, "{kb}");
    // It is killed, and the next call gets another with the same notes. Nothing comes twice.
    assert!(Command::new("kill").arg("-9").arg(pid.trim()).status().unwrap().success());
    while std::path::Path::new(&format!("/proc/{}", pid.trim())).exists() { std::thread::sleep(Duration::from_millis(5)); }
    let got = b.call(&mut [&mut d], 5, "notes_read", json!({ "notes": ["Plan"] }));
    assert!(got.contains("From the web."), "{got}");

    // Disconnected in the app, it is out, and its copy is gone.
    let who = d.app().agents.on().next().unwrap().id.clone();
    d.p.rt.update(move |s, tx| sandstone::agents::key::disconnect(s, &who, tx));
    until(&mut [&mut d], "it is out", |d| d[0].app().agents.on().next().is_none() && !dir.exists());
    assert_eq!(b.json("/mcp", &json!({ "jsonrpc": "2.0", "id": 6, "method": "tools/list" })).status, 401);
}
