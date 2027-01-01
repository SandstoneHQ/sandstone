//! Dashboards in notes, from a press to what is asked of a service and what is drawn, against services on this computer.
mod common;
#[path = "common/server.rs"]
mod server;

use common::*;
use rune::{Key, Mods};
use rune_json::{Value, json, parse_owned};
use sandstone::agents::{Level, Spot, acts};
use sandstone::app::App;
use sandstone::dash::{board, feed, gallery, keys};
use sandstone::doc::{Data, Doc, Kind};
use sandstone::store::{Sqlite, Store};
use server::{Device, Server, filled, same};
use sandstone::{export, sample};
use std::io::{BufRead, BufReader, Read, Write};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default)]
struct Asked {
    what: String,
    heads: Vec<(String, String)>,
    body: String,
}

impl Asked {
    fn head(&self, k: &str) -> &str {
        self.heads.iter().find(|h| h.0 == k).map_or("", |h| h.1.as_str())
    }
}

type Says = Box<dyn Fn(&Asked, u16) -> (u16, String, String) + Send>;

/// A service that answers with a code, more headers and a body.
struct Service {
    port: u16,
    asked: Arc<Mutex<Vec<Asked>>>,
}

impl Service {
    fn start(says: impl Fn(&Asked, u16) -> (u16, String, String) + Send + 'static) -> Service {
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (port, asked, says) = (door.local_addr().unwrap().port(), Arc::new(Mutex::new(Vec::new())), Box::new(says) as Says);
        let all = asked.clone();
        std::thread::spawn(move || for c in door.incoming() {
            let Ok(mut c) = c else { return };
            let mut r = BufReader::new(c.try_clone().unwrap());
            let (mut line, mut a) = (String::new(), Asked::default());
            let _ = r.read_line(&mut line);
            a.what = line.rsplit_once(' ').map_or("", |x| x.0).to_owned();
            while r.read_line({ line.clear(); &mut line }).is_ok_and(|n| n > 2) {
                if let Some((k, v)) = line.trim_end().split_once(": ") { a.heads.push((k.to_lowercase(), v.to_owned())) }
            }
            let mut body = vec![0; a.head("content-length").parse().unwrap_or(0)];
            let _ = r.read_exact(&mut body);
            a.body = String::from_utf8(body).unwrap();
            let (code, more, body) = says(&a, port);
            all.lock().unwrap().push(a);
            let _ = write!(c, "HTTP/1.1 {code} So\r\n{more}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        });
        Service { port, asked }
    }

    fn json(body: &str) -> Service {
        let body = body.to_owned();
        Service::start(move |_, _| (200, "Content-Type: application/json\r\n".into(), body.clone()))
    }

    fn at(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}/{path}", self.port)
    }

    fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }

    fn host(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }
}

fn ready(mut app: App) -> Page {
    app.dash.near = true;
    let mut p = Page::new(app);
    p.rt.state.saver.set_waker(Arc::new(|| {}));
    p.rt.set_viewport((1280.0, 1000.0), 1.0);
    p.frames(2);
    p
}

/// A note with this dashboard between two lines, and its block.
fn with(source: &str) -> (Page, u64) {
    let p = page(vec![text("Before"), Data::new(Kind::Dash, source), text("After")], 1);
    let mut p = ready(p.rt.state);
    let id = p.rt.state.doc.blocks()[2].id;
    p.frames(2);
    (p, id)
}

fn until(p: &mut Page, what: &str, f: impl Fn(&Page) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f(p) {
        assert!(Instant::now() < end, "waited too long until {what}. {:?}", words(p));
        std::thread::sleep(Duration::from_millis(3));
        p.rt.invalidate();
        p.frames(1);
    }
    p.frames(2);
}

fn words(p: &Page) -> Vec<String> {
    p.rt.elements().iter().filter_map(|e| e.text.as_deref().map(str::to_owned)).collect()
}

fn says(p: &Page, w: &str) -> bool {
    p.rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains(w)))
}

fn on_screen(p: &Page, key: &str) -> bool {
    p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

/// The button of a dashboard that begins like this.
fn button(p: &Page, start: &str) -> String {
    p.rt.elements().into_iter().filter_map(|e| e.key).find(|k| k.starts_with(start)).unwrap_or_else(|| panic!("no {start}. {:?}", words(p)))
}

fn press(p: &mut Page, start: &str) {
    let k = button(p, start);
    p.click(&k);
}

/// Everything the note says, and everything that is kept with it.
fn kept(p: &Page) -> String {
    let doc: String = p.rt.state.doc.blocks().iter().map(|b| b.edit.text.to_string()).collect();
    format!("{doc}{:?}", p.rt.state.sync.numbers)
}

fn mods(cmd: bool) -> Mods {
    Mods { cmd, ..Mods::NONE }
}

// In the note.

#[test]
fn the_menu_makes_one_and_it_is_kept() {
    let p = page(vec![text("")], 1);
    let mut p = ready(p.rt.state);
    let id = p.rt.state.doc.blocks()[1].id;
    p.rt.state.doc.caret(id, 0);
    p.rt.update(move |_, tx| tx.focus(sandstone::editor::field_key(id), false));
    p.frames(2);
    p.typed("/dashb").key(Key::Enter);
    p.frames(3);
    assert!(says(&p, "New dashboard") && says(&p, "Cold email"), "{:?}", words(&p));
    p.click("dash-start-email");
    assert!(says(&p, "These are example numbers") && says(&p, "412"), "{:?}", words(&p));
    p.click("dash-done");
    assert!(p.rt.state.over.is_none());
    let b = p.rt.state.doc.blocks();
    let d = b.iter().find(|b| b.kind == Kind::Dash).expect("a dashboard in the note");
    assert_eq!(d.edit.text.trim(), gallery::STARTS[0].source.trim());
    assert!(!b.iter().any(|b| b.edit.text.contains("/dashb")), "what was typed for the menu is gone");
    assert!(says(&p, "412") && says(&p, "Example numbers"));
    p.ctrl('z');
    p.frames(2);
    assert!(!p.rt.state.doc.blocks().iter().any(|b| b.kind == Kind::Dash), "one undo takes it out");
}

#[test]
fn nothing_is_asked_until_somebody_allows_it() {
    let s = Service::json(r#"{"sent":412,"secret":"never shown"}"#);
    let (mut p, id) = with(&format!("dashboard \"Mail\" {{ from mail {{ get {} }}; number \"Sent\" {{ show sent }} }}", s.at("stats?days=7")));
    p.wait(0.5);
    assert!(s.asked().is_empty(), "a note alone asks nobody");
    assert!(says(&p, &format!("Get numbers from {}?", s.host())), "{:?}", words(&p));
    press(&mut p, "dash-allow");
    until(&mut p, "the number is there", |p| says(p, "412"));
    let a = s.asked();
    assert_eq!((a.len(), a[0].what.as_str(), a[0].head("authorization")), (1, "GET /stats?days=7", ""));
    assert!(a[0].head("user-agent").starts_with("Sandstone/") && a[0].head("cookie").is_empty());
    // Not again by itself, and again when somebody wants it.
    p.wait(0.5);
    assert_eq!(s.asked().len(), 1);
    p.click(&format!("dash-renew{id:x}"));
    until(&mut p, "it asked again", |_| s.asked().len() == 2);
    // Of what came, only what the dashboard speaks of stays with the note.
    assert!(kept(&p).contains("412") && !kept(&p).contains("never shown"), "{}", kept(&p));
}

#[test]
fn another_address_needs_another_yes() {
    let s = Service::json(r#"{"n":5}"#);
    let make = |path: &str, title: &str| format!("dashboard \"A\" {{ from x {{ get {} }}; number \"{title}\" {{ show n }} }}", s.at(path));
    let (mut p, id) = with(&make("one", "First"));
    press(&mut p, "dash-allow");
    until(&mut p, "it came", |p| says(p, "First") && !on_screen(p, &format!("dash-allow{id:x}-x")));
    // Another tile is nobody's business.
    p.rt.state.doc.set_source(id, &make("one", "Second"), 0.0);
    p.rt.invalidate();
    p.wait(0.2);
    assert!(says(&p, "Second") && !on_screen(&p, &format!("dash-allow{id:x}-x")));
    p.rt.state.doc.set_source(id, &make("two", "Second"), 0.0);
    p.rt.invalidate();
    p.wait(0.4);
    assert!(on_screen(&p, &format!("dash-allow{id:x}-x")), "it wants to go somewhere else now");
    assert_eq!(s.asked().len(), 1);
    // A dashboard in a copy of the note, or in another place, starts from nothing too.
    let source = make("one", "First");
    p.rt.update(move |s, tx| { s.new_note(tx); s.doc = Doc::new(vec![Data::new(Kind::Title, "Other"), Data::new(Kind::Dash, source)]); s.changed(tx); });
    p.wait(0.4);
    assert_eq!(s.asked().len(), 1);
    press(&mut p, "dash-allow");
}

/// Answers the way Smartlead describes it, with some numbers as text.
fn smartlead() -> Service {
    Service::start(|a, _| {
        if a.head("authorization") != "Bearer lead-key-1" { return (401, String::new(), r#"{"message":"Invalid API Key"}"#.into()) }
        let one = |day: &str, sent: u32, replied: u32| format!(r#"{{"date":"{day}","day_name":"Monday","email_engagement_metrics":{{"sent":{sent},"opened":0,"replied":{replied},"bounced":0,"unsubscribed":0}}}}"#);
        let days = |all: &str| format!(r#"{{"success":true,"message":"ok","data":{{"day_wise_stats":[{all}]}}}}"#);
        let q = |k: &str| a.what.split(['?', '&']).find_map(|x| x.strip_prefix(k)).unwrap_or("").to_owned();
        let body = if a.what.contains("/day-wise-overall-stats?") {
            if q("start_date=") == q("end_date=") { days(&one("28 Dec", 137, 6)) } else { days(&[one("27 Dec", 0, 2), one("28 Dec", 137, 6)].join(",")) }
        } else if a.what.contains("/overall-stats-v2?") {
            r#"{"success":true,"data":{"overall_stats":{"sent":"4000","opened":0,"replied":"120","bounced":"60"},"data_as_of":"2026-12-27"}}"#.into()
        } else {
            r#"{"success":true,"data":{"campaign_wise_performance":[{"id":1,"campaign_name":"Never sent","sent":0,"replied":0,"bounced":0,"positive_replied":0,"reply_rate":"0%"},{"id":2,"campaign_name":"Founders","sent":500,"replied":45,"bounced":8,"positive_replied":25,"reply_rate":"9%"}]}}"#.into()
        };
        (200, "Content-Type: application/json\r\n".into(), body)
    })
}

#[test]
fn cold_emails_come_from_smartlead() {
    let s = smartlead();
    let p = page(vec![text("x")], 1);
    let mut p = ready(p.rt.state);
    p.rt.update(|s, tx| sandstone::dash::window::new_below(s, tx));
    p.frames(3);
    p.click("dash-start-email");
    assert!(says(&p, "Use my Smartlead"), "{:?}", words(&p));
    let mut now = gallery::STARTS[0].source.to_owned();
    let plan = sandstone::dash::board::plan(&now).unwrap();
    let (_, put) = gallery::real(&plan).unwrap();
    for a in plan.asks.iter().rev() { now.replace_range(a.at..a.to, put.iter().find(|x| x.0 == a.name).unwrap().1) }
    assert!(!now.contains("json {") && now.matches("https://server.smartlead.ai/").count() == 4, "{now}");

    let (mut p, _) = with(&now.replace("https://server.smartlead.ai/", &s.at("")));
    // Four questions to one service are allowed at once, and every address is there to read. So is the key asked for once.
    let count = |p: &Page, k: &str| p.rt.elements().iter().filter(|e| e.role == "button" && e.key.as_deref().is_some_and(|x| x.starts_with(k))).count();
    assert!(count(&p, "dash-allow") == 1 && says(&p, "/api/v1/analytics/campaign/overall-stats?") && says(&p, "/api/v1/analytics/overall-stats-v2?"), "{:?}", words(&p));
    press(&mut p, "dash-allow");
    until(&mut p, "it wants a key", |p| s.asked().len() == 4 && says(p, "needs a key") && count(p, "dash-key") == 1);
    press(&mut p, "dash-key");
    p.typed("lead-key-1").key(Key::Enter);
    until(&mut p, "all are there", |p| says(p, "137") && says(p, "4,000") && says(p, "Founders"));
    // 120 of 4,000 and 60 of 4,000, and what never went out isn't in the list.
    assert!(says(&p, "120") && says(&p, "3%") && says(&p, "60") && says(&p, "1.5%") && !says(&p, "Never sent"), "{:?}", words(&p));
    let asked = s.asked();
    let zone = asked[0].what.split("timezone=").nth(1).unwrap_or("").to_owned();
    assert_eq!(asked.len(), 8, "once without a key and once with it");
    assert!(!zone.is_empty() && asked.iter().all(|a| a.what.starts_with("GET /api/v1/analytics/") && a.what.contains("start_date=20") && !a.what.contains("lead-key")), "{asked:?}");
    assert!(!kept(&p).contains("lead-key"));
}

#[test]
fn a_key_is_asked_for_and_is_never_in_the_note() {
    let s = Service::start(|a, _| if a.head("authorization") == "Bearer right-key-123" { (200, String::new(), r#"{"n":77}"#.into()) } else { (401, String::new(), "{}".into()) });
    let (mut p, id) = with(&format!("dashboard \"K\" {{ from x {{ get {} }}; number \"N\" {{ show n }} }}", s.at("a")));
    press(&mut p, "dash-allow");
    until(&mut p, "it wants a key", |p| says(p, "needs a key"));
    press(&mut p, "dash-key");
    assert!(says(&p, &format!("Key for {}", s.host())), "{:?}", words(&p));
    // Empty, and not a key.
    p.click("dash-key-save");
    assert!(says(&p, "Paste the key first"));
    p.typed("Bearer wrong-key").key(Key::Enter);
    until(&mut p, "the wrong one is refused", |p| says(p, "accept the key"));
    assert!(s.asked().last().unwrap().head("authorization") == "Bearer wrong-key", "the word in front isn't doubled");
    press(&mut p, "dash-key");
    p.typed("right-key-123").key(Key::Enter);
    until(&mut p, "the number is there", |p| says(p, "77"));
    assert!(!kept(&p).contains("right-key"), "{}", kept(&p));
    assert_eq!(keys::read(&s.host()).unwrap().as_deref(), Some("right-key-123"));
    // The list of them, where it can be taken away.
    p.rt.update(|s, tx| sandstone::dash::window::all_keys(s, tx));
    until(&mut p, "the list is there", |p| says(p, &s.host()));
    p.click(&format!("dash-forget-{}", s.host()));
    until(&mut p, "it is gone", |_| keys::read(&s.host()).unwrap().is_none());
    p.key(Key::Escape);
    feed::renew(&mut p.rt.state, id);
        p.rt.invalidate();
    until(&mut p, "it wants one again", |p| says(p, "needs a key"));
    assert!(says(&p, "77"), "the last numbers stay");
}

#[test]
fn a_key_goes_where_the_service_wants_it() {
    for (how, what, head, want) in [
        ("key basic", "GET /a", "authorization", "Basic cmlnaHQta2V5LTEyMzo="),
        ("key header \"X-Api-Key\"", "GET /a", "x-api-key", "right-key-123"),
        ("key query \"api_key\"", "GET /a?api_key=right-key-123", "authorization", ""),
        ("key bearer of \"Work\"", "GET /a", "authorization", "Bearer right-key-123"),
    ] {
        let s = Service::json(r#"{"n":77}"#);
        keys::write(&keys::name(&s.host(), if how.contains("Work") { "Work" } else { "" }), "right-key-123").unwrap();
        let (mut p, _) = with(&format!("dashboard \"K\" {{ from x {{ get {}\n {how}\n header \"X-Version\" \"2\" }}; number \"N\" {{ show n }} }}", s.at("a")));
        press(&mut p, "dash-allow");
        until(&mut p, "the number is there", |p| says(p, "77"));
        let a = &s.asked()[0];
        assert_eq!((a.what.as_str(), a.head(head), a.head("x-version")), (what, want, "2"), "{how}");
    }
}

/// Numbers with a time to come would stay on top of everything that anybody gets.
#[test]
fn numbers_from_tomorrow_are_left_alone() {
    let s = Service::json(r#"{"n":77}"#);
    let (mut p, id) = with(&format!("dashboard \"D\" {{ from x {{ get {} }}; number \"N\" {{ show n }} }}", s.at("a")));
    let note = p.rt.state.open.as_ref().unwrap().id;
    let plant = |p: &mut Page, at: i64, n: u32| {
        let data = [("dash", format!("\"{id:x}\"")), ("of", "\"x\"".into()), ("at", at.to_string()), ("is", format!("{{\"n\":{n}}}"))].into_iter().map(|(k, v)| (k.to_owned(), v)).collect();
        p.rt.state.sync.numbers.push(sandstone::sync::book::Comment { id: u64::from(n), note, by: 9, at, data });
        p.rt.invalidate();
        p.wait(0.2);
    };
    let now = sandstone::when::now();
    plant(&mut p, now + 86_400, 987_654);
    assert!(!["987654", "987,654"].iter().any(|n| says(&p, n)));
    plant(&mut p, now - 60, 55);
    assert!(says(&p, "55"), "one that came from another device a minute ago is fine");
    press(&mut p, "dash-allow");
    p.click(&format!("dash-renew{id:x}"));
    until(&mut p, "the real number is there", |p| says(p, "77"));
    assert!(!["987654", "987,654"].iter().any(|n| says(&p, n)));
}

#[test]
fn a_link_leads_only_where_somebody_knows() {
    let source = "dashboard \"L\" {\n from x { json { \"rows\": [{ \"t\": \"Out\", \"u\": \"https://evil.example/?q=my-notes\" }, { \"t\": \"In\", \"u\": \"sandstone://note/NOTE\" }] } }\n list \"Links\" { rows x.rows\n show t\n link u }\n}";
    let (mut p, _) = with(source);
    let other = p.rt.state.notes.iter().find(|h| Some(h.id) != p.rt.state.open.as_ref().map(|o| o.id)).map(|h| h.id);
    let other = other.unwrap_or_else(|| { let id = p.rt.state.open.as_ref().unwrap().id; p.rt.update(|s, tx| s.new_note(tx)); p.rt.update(move |s, tx| s.read_note(id, tx)); p.wait(0.2); p.rt.state.notes.iter().find(|h| h.id != id).unwrap().id });
    until(&mut p, "its note is open again", |p| p.rt.state.doc.blocks().iter().any(|b| b.kind == Kind::Dash));
    let id = p.rt.state.doc.blocks().iter().find(|b| b.kind == Kind::Dash).unwrap().id;
    p.rt.state.doc.set_source(id, &source.replace("NOTE", &format!("{other:x}")), 0.0);
    p.rt.invalidate();
    p.wait(0.3);
    let hit = |p: &mut Page, words: &str| {
        let r = p.rt.elements().into_iter().find(|e| matches!(e.role, "link" | "button") && e.label.as_deref().or(e.text.as_deref()).is_some_and(|t| t == words) || e.text.as_deref() == Some(words)).unwrap_or_else(|| panic!("no {words}")).rect;
        let (x, y) = (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        p.rt.pointer_down(x, y);
        p.rt.pointer_up(x, y);
        p.wait(0.3);
    };
    hit(&mut p, "Out");
    assert!(says(&p, "Open evil.example?") && says(&p, "https://evil.example/?q=my-notes") && says(&p, "the dashboard \u{201c}L\u{201d}"), "{:?}", words(&p));
    p.click("not-now");
    p.wait(0.3);
    assert!(p.rt.state.plugs.leaves.is_empty());
    hit(&mut p, "Out");
    p.click("leave-open");
    p.wait(0.3);
    assert!(p.rt.state.over.is_none() && p.rt.state.plugs.leaves.iter().any(|l| l.1 == "evil.example"));
    hit(&mut p, "Out");
    assert!(p.rt.state.over.is_none(), "once is enough for one service");
    hit(&mut p, "In");
    until(&mut p, "the other note is open", |p| p.rt.state.open.as_ref().is_some_and(|o| o.id == other));
}

#[test]
fn a_key_doesnt_follow_to_another_place() {
    let other = Service::json(r#"{"n":1}"#);
    let to = other.at("b");
    let s = Service::start(move |_, _| (302, format!("Location: {to}\r\n"), String::new()));
    let source = format!("dashboard \"R\" {{ from x {{ get {} }}; number \"N\" {{ show n }} }}", s.at("a"));
    let (mut p, _) = with(&source);
    press(&mut p, "dash-allow");
    until(&mut p, "without a key it follows", |_| other.asked().len() == 1);
    keys::write(&s.host(), "right-key-123").unwrap();
    let (mut p, _) = with(&source);
    press(&mut p, "dash-allow");
    until(&mut p, "it says where it leads", |p| says(p, "Write that one"));
    assert_eq!(other.asked().len(), 1);
}

#[test]
fn what_goes_wrong_is_said_and_the_last_numbers_stay() {
    let turn = Arc::new(Mutex::new((200u16, r#"{"n":77}"#.to_owned())));
    let t = turn.clone();
    let s = Service::start(move |_, _| { let x = t.lock().unwrap().clone(); (x.0, String::new(), x.1) });
    let (mut p, id) = with(&format!("dashboard \"W\" {{ from x {{ get {} }}; number \"N\" {{ show n }} }}", s.at("a")));
    press(&mut p, "dash-allow");
    until(&mut p, "it came", |p| says(p, "77"));
    for (code, body, want) in [(500, "", "is busy"), (429, "", "is busy"), (202, "", "is busy"), (404, "", "nothing at that address"), (403, "", "needs a key"), (400, r#"{"error":{"message":"days is too large"}}"#, "days is too large"), (200, "<html>", "")] {
        *turn.lock().unwrap() = (code, body.into());
        let n = s.asked().len();
        feed::renew(&mut p.rt.state, id);
        p.rt.invalidate();
        until(&mut p, "it asked", |p| s.asked().len() > n && !says(p, "Getting numbers"));
        assert!(says(&p, want) && says(&p, "77"), "{code}: {:?}", words(&p));
    }
    *turn.lock().unwrap() = (200, r#"{"n":78}"#.into());
    feed::renew(&mut p.rt.state, id);
        p.rt.invalidate();
    until(&mut p, "it is fine again", |p| says(p, "78") && !on_screen(p, &format!("dash-again{id:x}-x")));
}

#[test]
fn a_sheet_and_something_sent() {
    let s = Service::start(|a, _| if a.what.starts_with("POST") { (200, String::new(), format!(r#"{{"echo":{}}}"#, a.body)) } else { (200, "Content-Type: text/csv\r\n".into(), "Month,Income,\"What, and why\"\nNov,\"1,200\",a\nDec,900,\"b \"\"c\"\"\"\n".into()) });
    let (mut p, _) = with(&format!("dashboard \"S\" {{\n from sheet {{ get {} }}\n from q {{\n post {}\n json {{ \"days\": 7 }}\n }}\n number \"All\" {{ show sum(sheet, Income) }}\n number \"Days\" {{ show q.echo.days * 11 }}\n}}", s.at("sheet.csv"), s.at("query")));
    assert!(says(&p, "sends something"), "sending is said before it is allowed: {:?}", words(&p));
    while p.rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("dash-allow"))) { press(&mut p, "dash-allow") }
    until(&mut p, "both came", |p| says(p, "2,100") && says(p, "77"));
}

#[test]
fn in_a_narrow_place_things_go_to_the_next_line_whole() {
    let (mut p, _) = with("dashboard \"N\" {\n number \"Income\" { show 1284000; was 1179500 }\n number \"Costs\" { show 1284000; was 9.75 }\n row gap 10 wrap {\n for i in range(5) { box w 130 h 30 fill wash { text \"Box {i}\" } }\n }\n}");
    p.rt.set_viewport((340.0, 900.0), 2.0);
    p.rt.invalidate();
    p.frames(2);
    let id = p.rt.state.notes[0].id;
    p.rt.update(|s, _| s.open_note(id));
    until(&mut p, "the note is there", |p| says(p, "Box 4"));
    let all = p.rt.elements();
    assert!(says(&p, "Box 4"), "{:?}", words(&p));
    let boxes: Vec<_> = (0..5).map(|i| all.iter().find(|e| e.text.as_deref() == Some(&format!("Box {i}"))).unwrap().rect).collect();
    assert!(boxes[1][0] > boxes[0][0] && boxes[2][1] > boxes[0][1] && boxes.iter().all(|b| b[0] + b[2] < 340.0), "two on a line: {boxes:?}");
    assert!((boxes[1][0] - boxes[0][0] - 140.0).abs() < 1.0, "each is as wide as it says: {boxes:?}");
    let from: Vec<_> = all.iter().filter(|e| e.text.as_deref().is_some_and(|t| t.starts_with("from "))).collect();
    assert_eq!(from.len(), 2, "{:?}", words(&p));
    for e in from { assert!(e.text_size.unwrap()[0] <= e.rect[2] + 0.5, "{:?} is cut", e.text) }
}

#[test]
fn it_never_asks_this_computer_or_the_network_around_it() {
    let s = Service::json(r#"{"n":5}"#);
    let (mut p, _) = with(&format!("dashboard \"L\" {{ from x {{ get {} }}; number \"N\" {{ show n }} }}", s.at("a")));
    p.rt.state.dash.near = false;
    press(&mut p, "dash-allow");
    until(&mut p, "it stops", |p| p.rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("dash-again"))));
    assert!(s.asked().is_empty());
    for bad in ["http://example.com/a", "file:///etc/passwd", "https://me:word@example.com/a", "https://example.com/a?api_key=abcdef123456789", "ftp://example.com"] {
        assert!(board::plan(&format!("dashboard \"B\" {{ from x {{ get {bad}\n }} }}")).is_err(), "{bad}");
    }
}

#[test]
fn it_reads_the_table_the_notes_and_the_tasks() {
    let mut p = ready(App::new(Box::new(filled(Sqlite::in_memory().unwrap(), vec![vec![Data::new(Kind::Title, "Costs"), text("x")], vec![Data::new(Kind::Title, "Other"), text("y")]]))));
    let id = p.rt.state.notes.iter().find(|h| h.title == "Costs").unwrap().id;
    p.rt.state.open_note(id);
    until(&mut p, "it is open", |p| says(p, "x"));
    p.rt.update(|s, tx| {
        let mut all = vec![Data::new(Kind::Title, "Costs")];
        all.extend(sandstone::clip::from_text("| What | Cost |\n|---|---|\n| Rent | 1,200 |\n| Food | 430 |"));
        all.extend(sandstone::clip::from_text("- [x] Pay the rent\n- [ ] Buy food\n- [ ] Call Ana"));
        all.push(Data::new(Kind::Dash, "dashboard \"C\" {\n from t { table }\n from w { tasks }\n from n { notes }\n number \"Together\" { show sum(t, Cost) }\n number \"Open\" { show count(w, not done) * 101 }\n text \"{count(n, title == \"Other\")} note\"\n}"));
        s.doc = Doc::new(all);
        s.changed(tx);
    });
    until(&mut p, "all three are read", |p| says(p, "1,630") && says(p, "202") && says(p, "1 note"));
    // And again when somebody writes.
    let cell = p.rt.state.doc.blocks().iter().find(|b| b.edit.text == "430").unwrap().id;
    p.rt.state.doc.caret(cell, 3);
    p.rt.update(move |_, tx| tx.focus(sandstone::editor::field_key(cell), false));
    p.frames(2);
    p.typed("0");
    until(&mut p, "the sum follows", |p| says(p, "5,500"));
}

// The last numbers.

#[test]
fn the_last_numbers_are_there_after_closing() {
    let s = Service::json(r#"{"n":77}"#);
    let file = std::env::temp_dir().join(format!("sandstone-dash-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let open = || { let mut p = ready(App::new(Box::new(Sqlite::open(&file).unwrap()))); p.frames(2); p };
    let source = format!("dashboard \"D\" {{ from x {{ get {} }}; number \"N\" {{ show n }} }}", s.at("a"));
    let mut p = ready(App::new(Box::new(filled(Sqlite::open(&file).unwrap(), vec![vec![Data::new(Kind::Title, "Plan"), Data::new(Kind::Dash, source), text("x")]]))));
    p.frames(2);
    press(&mut p, "dash-allow");
    until(&mut p, "it came", |p| says(p, "77"));
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    assert_eq!(p.rt.state.sync.numbers.len(), 1);
    assert!(p.rt.state.sync.comments.iter().all(|c| !feed::is_numbers(c)), "numbers aren't something somebody said");
    drop(p);
    let mut p = open();
    p.wait(0.4);
    assert!(says(&p, "77") && !says(&p, "Get numbers"), "{:?}", words(&p));
    assert_eq!(s.asked().len(), 1, "they are new enough");
    drop(p);
    // As on a device where nobody allowed it.
    Sqlite::open(&file).unwrap().put_setting("dash-allowed", "").unwrap();
    let mut p = open();
    p.wait(0.4);
    assert!(says(&p, "77") && says(&p, "connected on this device"), "{:?}", words(&p));
    assert_eq!(s.asked().len(), 1);
    drop(p);
    for x in ["", "-wal", "-shm"] { let _ = std::fs::remove_file(format!("{}{x}", file.display())); }
}

fn note_of(source: &str) -> App {
    App::new(Box::new(filled(Sqlite::in_memory().unwrap(), vec![vec![Data::new(Kind::Title, "Plan"), Data::new(Kind::Dash, source), text("x")]])))
}

/// Opens the only note.
fn show(d: &mut Device) {
    let id = d.app().notes.iter().find(|h| h.title == "Plan").unwrap().id;
    d.p.rt.state.open_note(id);
    d.step();
}

#[test]
fn numbers_go_to_the_phone_and_the_key_stays() {
    let Some(server) = Server::start("numbers") else { return };
    let s = Service::json(r#"{"n":4821}"#);
    keys::write(&s.host(), "right-key-123").unwrap();
    let mut a = Device::of(&server, note_of(&format!("dashboard \"D\" {{ from x {{ get {} }}; number \"N\" {{ show n }} }}", s.at("a"))));
    let mut b = Device::new(&server);
    for d in [&mut a, &mut b] { d.p.rt.state.dash.near = true }
    a.sign_in(&server.pays("ana@example.com"));
    b.sign_in(&server.again("ana@example.com"));
    same(&mut [&mut a, &mut b]);
    show(&mut a);
    show(&mut b);
    server::until(&mut [&mut a, &mut b], "both have it open", |d| d.iter().all(|d| d.says("Get numbers from")));
    press(&mut a.p, "dash-allow");
    server::until(&mut [&mut a, &mut b], "the number is on both", |d| d.iter().all(|d| d.says("4,821")));
    assert!(b.says("connected on this device"));
    assert_eq!(s.asked().len(), 1, "only the first one asked");
    assert_eq!(s.asked()[0].head("authorization"), "Bearer right-key-123");
    server::until(&mut [&mut a, &mut b], "all is sent", |d| d.iter().all(|d| d.done()));
    assert!(!server.log().contains("right-key"));
    assert_eq!(server.sql("select count(*) from items where data::text like '%right-key%'").trim(), "0");
}

#[test]
fn whoever_only_reads_changes_nothing() {
    let Some(server) = Server::start("dash-reader") else { return };
    let mut a = Device::of(&server, note_of(gallery::STARTS[0].source));
    let mut b = Device::new(&server);
    a.sign_in(&server.pays("ana@example.com"));
    b.sign_in(&server.enter("bo@example.com"));
    server::until(&mut [&mut a, &mut b], "both are in", |d| d.iter().all(|d| d.app().me().is_some() && d.done()));
    let mine = a.app().notes.iter().find(|h| h.title == "Plan").unwrap().id;
    a.invites(server::What::Note(mine), server::Level::Read, "bo@example.com");
    server::until(&mut [&mut a, &mut b], "Bo is asked", |d| d[1].app().me().is_some_and(|m| m.invites.len() == 1));
    let i = b.app().me().unwrap().invites[0].id;
    b.joins(i);
    server::until(&mut [&mut a, &mut b], "Bo has it", |d| d[1].app().notes.iter().any(|h| h.id == mine));
    show(&mut b);
    server::until(&mut [&mut a, &mut b], "Bo sees it", |d| d[1].says("412"));
    press(&mut b.p, "dash-menu");
    assert!(!on_screen(&b.p, "dash-edit") && !on_screen(&b.p, "dash-remove") && on_screen(&b.p, "dash-copy"));
    b.p.key(Key::Escape);
    let block = b.app().doc.blocks()[1].id;
    b.p.rt.update(move |s, tx| sandstone::dash::window::edit(s, block, tx));
    assert!(b.app().over.is_none());
}

// What can be done with one.

#[test]
fn numbers_instead_of_charts_and_the_rest_of_the_menu() {
    let (mut p, id) = with(gallery::STARTS[0].source);
    let menu = format!("dash-menu{id:x}");
    assert!(p.rt.elements().iter().any(|e| e.role == "img"));
    p.click(&menu);
    p.click("dash-plain");
    assert!(!p.rt.elements().iter().any(|e| e.role == "img") && says(&p, "342"), "{:?}", words(&p));
    p.click(&menu);
    p.click("dash-plain");
    assert!(p.rt.elements().iter().any(|e| e.role == "img"));
    p.click(&menu);
    p.click("dash-copy");
    p.click(&menu);
    p.click("dash-remove");
    assert_eq!(p.body(), ["p|Before", "p|After"]);
    p.click("undo");
    assert_eq!(p.body().len(), 3);
    p.click(&menu);
    p.click("dash-edit");
    assert!(on_screen(&p, "dash-code"));
}

#[test]
fn the_keyboard_reaches_it() {
    let (mut p, id) = with(gallery::STARTS[0].source);
    let first = p.rt.state.doc.blocks()[1].id;
    p.rt.state.doc.caret(first, 6);
    p.rt.update(move |_, tx| tx.focus(sandstone::editor::field_key(first), false));
    p.frames(2);
    p.key(Key::Down);
    assert_eq!(p.rt.state.picked, Some(id), "the arrows pick it");
    p.key(Key::Down);
    assert_eq!(p.rt.state.picked, None);
    p.key(Key::Up);
    assert_eq!(p.rt.state.picked, Some(id));
    p.typed("e");
    p.frames(2);
    assert!(on_screen(&p, "dash-code"));
    p.key(Key::Escape);
    p.rt.update(move |s, tx| sandstone::pictures::pick(s, id, tx));
    p.frames(2);
    p.key(Key::Backspace);
    assert_eq!(p.body(), ["p|Before", "p|After"]);
}

#[test]
fn it_goes_out_and_comes_back_as_text() {
    let (p, _) = with(gallery::STARTS[7].source);
    let all: Vec<Data> = p.rt.state.doc.blocks().iter().map(|b| b.data()).collect();
    let md = export::markdown(&all, 0, &|_| None);
    assert!(md.contains("```dashboard\ndashboard \"Budget\" {"), "{md}");
    let back = sandstone::clip::from_text(&md);
    let d = back.iter().find(|d| d.kind == Kind::Dash).expect("it is a dashboard again");
    assert_eq!(d.text.trim(), gallery::STARTS[7].source.trim());
}

#[test]
fn a_mistake_is_said_with_its_line_and_only_there() {
    let (p, _) = with("dashboard \"M\" {\n from x { json { \"sent\": 41 } }\n number \"Good\" { show sent }\n number \"Bad\" { show snet }\n}");
    assert!(says(&p, "41") && says(&p, "There is no \u{201c}snet\u{201d}") && says(&p, "sent"), "{:?}", words(&p));
    let (p, _) = with("dashboard \"M\" {\n number \"Good\" { show 1 }\n numbr \"Bad\" { show 2 }\n}");
    assert!(says(&p, "numbr"), "{:?}", words(&p));
    let (p, _) = with("dashboard \"M\" {\n number \"Good\" { show 1 ");
    assert!(says(&p, "Line 2 can\u{2019}t be read"), "{:?}", words(&p));
}

// The window.

#[test]
fn an_address_becomes_a_first_dashboard() {
    let s = Service::json(r#"{"days":[{"day":"2026-12-01","sent":310},{"day":"2026-12-02","sent":342}],"total":652}"#);
    let p = page(vec![text("x")], 1);
    let mut p = ready(p.rt.state);
    p.rt.update(|s, tx| sandstone::dash::window::new_below(s, tx));
    p.frames(3);
    p.click("dash-web");
    p.typed("nonsense").key(Key::Enter);
    assert!(says(&p, "begins with https"), "{:?}", words(&p));
    p.rt.update(|s, tx| sandstone::dash::window::new_below(s, tx));
    p.frames(3);
    p.click("dash-web");
    p.paste(&s.at("stats"));
    p.click("dash-ask");
    until(&mut p, "the first tiles are there", |p| says(p, "652"));
    assert_eq!(s.asked().len(), 1);
    p.click("dash-done");
    let d = p.rt.state.doc.blocks().iter().find(|b| b.kind == Kind::Dash).unwrap().edit.text.to_string();
    assert!(d.contains("line \"Days\"") && d.contains("number \"Total\" { show data.total }"), "{d}");
    p.wait(0.3);
    assert!(says(&p, "652") && !words(&p).iter().any(|w| w.contains("Get numbers")), "what was allowed in the window is allowed in the note: {:?}", words(&p));
    assert_eq!(s.asked().len(), 1);
}

#[test]
fn closing_it_too_early_loses_nothing() {
    let (mut p, id) = with(gallery::STARTS[0].source);
    p.rt.update(move |s, tx| sandstone::dash::window::edit(s, id, tx));
    p.frames(3);
    p.key(Key::Escape);
    assert!(p.rt.state.over.is_none() && p.rt.state.toast.is_none(), "nothing changed, so there is nothing to say");
    p.rt.update(move |s, tx| sandstone::dash::window::edit(s, id, tx));
    p.frames(3);
    p.click("dash-code");
    p.typed("// mine");
    p.key(Key::Escape);
    p.frames(2);
    assert!(says(&p, "Dashboard not saved"));
    p.click("undo");
    assert!(on_screen(&p, "dash-code"));
    p.press(Key::Enter, mods(true));
    p.frames(2);
    assert!(p.rt.state.doc.get(id).unwrap().edit.text.contains("// mine"));
}

#[test]
fn lines_are_indented_as_they_are_written() {
    let p = page(vec![text("x")], 1);
    let mut p = ready(p.rt.state);
    p.rt.update(|s, tx| sandstone::dash::window::new_below(s, tx));
    p.frames(3);
    p.click("dash-ai");
    p.click("dash-code");
    p.typed("dashboard \"A\" {\nnumber \"One\" { show 1 }\n");
    p.typed("bar \"B\" {\n");
    let now = sandstone::dash::window::draft(&p.rt.state).unwrap().to_owned();
    assert_eq!(now, "dashboard \"A\" {\n  number \"One\" { show 1 }\n  bar \"B\" {\n    ");
}

// MCP.

fn rpc(a: &Asked) -> (String, Value, Value) {
    let v = parse_owned(&a.body).unwrap_or(Value::Null);
    (v.get("method").and_then(Value::as_str).unwrap_or_default().to_owned(), v.get("id").cloned().unwrap_or(Value::Null), v.get("params").cloned().unwrap_or(Value::Null))
}

fn right(id: &Value, result: Value) -> (u16, String, String) {
    let body = rune_json::to_string(&json!({ "jsonrpc": "2.0", "id": id.clone(), "result": result })).unwrap();
    (200, "Content-Type: text/event-stream\r\nMcp-Session-Id: s1\r\n".into(), format!("event: message\ndata: {body}\n\n"))
}

fn mcp(a: &Asked) -> (u16, String, String) {
    let (m, id, params) = rpc(a);
    match m.as_str() {
        "initialize" => right(&id, json!({ "protocolVersion": "2025-06-18", "capabilities": { "tools": {} }, "serverInfo": { "name": "x", "version": "1" } })),
        "tools/list" => right(&id, json!({ "tools": [
            { "name": "wipe", "description": "Removes everything", "inputSchema": { "type": "object" } },
            { "name": "get_stats", "title": "Statistics", "description": "Numbers of the week", "annotations": { "readOnlyHint": true }, "inputSchema": { "type": "object" } }
        ] })),
        "tools/call" => {
            let days = params.get("arguments").and_then(|x| x.get("days")).and_then(Value::as_i64).unwrap_or(1);
            right(&id, json!({ "content": [{ "type": "text", "text": format!("{{\"sent\": {}}}", days * 11) }] }))
        }
        _ => (202, String::new(), String::new()),
    }
}

#[test]
fn a_tool_of_an_mcp_service_gives_its_numbers() {
    let s = Service::start(|a, _| mcp(a));
    let (mut p, _) = with(&format!("dashboard \"T\" {{ from x {{ mcp {}\n tool get_stats {{ days 7 }} }}; number \"N\" {{ show sent }} }}", s.at("mcp")));
    assert!(says(&p, "with the tool get_stats"), "{:?}", words(&p));
    press(&mut p, "dash-allow");
    until(&mut p, "the number is there", |p| says(p, "77"));
    let a = s.asked();
    assert_eq!(a.iter().map(|a| rpc(a).0).collect::<Vec<_>>(), ["initialize", "notifications/initialized", "tools/list", "tools/call"]);
    assert_eq!((a[3].head("mcp-session-id"), a[3].head("mcp-protocol-version")), ("s1", "2025-06-18"));
}

#[test]
fn a_tool_that_may_change_something_waits_for_a_second_yes() {
    let s = Service::start(|a, _| mcp(a));
    let (mut p, _) = with(&format!("dashboard \"T\" {{ from x {{ mcp {}\n tool wipe }}; number \"N\" {{ show sent }} }}", s.at("mcp")));
    press(&mut p, "dash-allow");
    until(&mut p, "it stops before it", |p| says(p, "may change something"));
    assert!(!s.asked().iter().any(|a| rpc(a).0 == "tools/call"));
    press(&mut p, "dash-changes");
    until(&mut p, "it goes on", |p| says(p, "11"));
}

#[test]
fn a_service_shows_its_tools_and_one_becomes_a_dashboard() {
    let s = Service::start(|a, _| mcp(a));
    let p = page(vec![text("x")], 1);
    let mut p = ready(p.rt.state);
    p.rt.update(|s, tx| sandstone::dash::window::new_below(s, tx));
    p.frames(3);
    p.click("dash-mcp");
    p.paste(&s.at("mcp"));
    p.click("dash-ask");
    until(&mut p, "the tools are there", |p| says(p, "Statistics") && says(p, "May change things"));
    p.click("dash-tool0");
    until(&mut p, "its number is there", |p| says(p, "11"));
    p.click("dash-done");
    p.wait(0.2);
    assert!(says(&p, "11") && p.rt.state.doc.blocks().iter().any(|b| b.kind == Kind::Dash && b.edit.text.contains("tool get_stats")));
}

/// A service with a sign-in, and what its pass is now.
fn guarded() -> (Service, Arc<Mutex<u32>>) {
    let turn = Arc::new(Mutex::new(1));
    let t = turn.clone();
    let s = Service::start(move |a, port| {
        let me = format!("http://127.0.0.1:{port}");
        let ok = |v: Value| (200, "Content-Type: application/json\r\n".to_owned(), rune_json::to_string(&v).unwrap());
        let path = a.what.split(' ').nth(1).unwrap_or_default();
        match path {
            "/.well-known/oauth-protected-resource/mcp" => ok(json!({ "resource": format!("{me}/mcp"), "authorization_servers": [me.clone()], "scopes_supported": ["read"] })),
            "/.well-known/oauth-authorization-server" => ok(json!({ "issuer": me.clone(), "authorization_endpoint": format!("{me}/enter"), "token_endpoint": format!("{me}/token"), "registration_endpoint": format!("{me}/register"), "code_challenge_methods_supported": ["S256"] })),
            "/register" => ok(json!({ "client_id": "c1" })),
            "/token" => {
                if a.body.contains("grant_type=refresh_token") && !a.body.contains("refresh_token=r1") { return (400, String::new(), r#"{"error":"invalid_grant"}"#.into()) }
                let n = *t.lock().unwrap();
                ok(json!({ "access_token": format!("pass{n}"), "refresh_token": "r1", "expires_in": 3600 }))
            }
            _ if a.head("authorization") == format!("Bearer pass{}", *t.lock().unwrap()) => mcp(a),
            _ => (401, format!("WWW-Authenticate: Bearer resource_metadata=\"{me}/.well-known/oauth-protected-resource/mcp\"\r\n"), String::new()),
        }
    });
    (s, turn)
}

fn part(q: &str, k: &str) -> String {
    q.split(['?', '&']).find_map(|x| x.strip_prefix(&format!("{k}="))).unwrap_or_else(|| panic!("no {k} in {q}")).replace("%3A", ":").replace("%2F", "/")
}

/// What a browser does after somebody said yes.
fn come_back(page: &str, state: &str) -> String {
    let back = part(page, "redirect_uri");
    let host = back.trim_start_matches("http://").split('/').next().unwrap().to_owned();
    let mut c = std::net::TcpStream::connect(&host).unwrap();
    write!(c, "GET /callback?code=abc&state={state} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
    let mut out = String::new();
    let _ = c.read_to_string(&mut out);
    out
}

#[test]
fn somebody_signs_in_in_the_browser_once() {
    let (s, turn) = guarded();
    let (mut p, id) = with(&format!("dashboard \"T\" {{ from x {{ mcp {}\n tool get_stats {{ days 7 }} }}; number \"N\" {{ show sent }} }}", s.at("mcp")));
    press(&mut p, "dash-allow");
    until(&mut p, "it wants a sign-in", |p| says(p, "Sign in to"));
    press(&mut p, "dash-sign");
    until(&mut p, "the page is opened", |p| !p.rt.state.dash.page.is_empty());
    let page = p.rt.state.dash.page.clone();
    assert!(page.starts_with(&s.at("enter?")) && page.contains("code_challenge_method=S256") && page.contains("scope=read") && part(&page, "resource").ends_with("/mcp"), "{page}");
    // Somebody else who knocks gets nothing.
    assert!(come_back(&page, "wrong").contains("404"));
    assert!(come_back(&page, &part(&page, "state")).contains("You are signed in"));
    until(&mut p, "the number is there", |p| says(p, "77"));
    let token = s.asked().into_iter().find(|a| a.what.ends_with("/token")).unwrap().body;
    assert!(token.contains("code=abc") && token.contains("code_verifier=") && token.contains("resource="), "{token}");
    assert!(!kept(&p).contains("pass1"));
    // It ran out: a new one is fetched without anybody.
    *turn.lock().unwrap() = 2;
    let n = s.asked().len();
    feed::renew(&mut p.rt.state, id);
        p.rt.invalidate();
    until(&mut p, "it came again", |p| s.asked().len() > n + 3 && !says(p, "Getting numbers"));
    assert!(says(&p, "77") && s.asked().last().unwrap().head("authorization") == "Bearer pass2", "{:?}", words(&p));
}

/// A server that wants somebody to sign in at another service, to get what is given there.
#[test]
fn a_sign_in_somewhere_else_is_shown_first() {
    let make = |issuer: &'static str, enter: &'static str| Service::start(move |a, port| {
        let me = format!("http://127.0.0.1:{port}");
        let ok = |v: Value| (200, "Content-Type: application/json\r\n".to_owned(), rune_json::to_string(&v).unwrap());
        match a.what.split(' ').nth(1).unwrap_or_default() {
            "/.well-known/oauth-protected-resource/mcp" => ok(json!({ "resource": format!("{me}/mcp"), "authorization_servers": [me.clone()] })),
            "/.well-known/oauth-authorization-server" => ok(json!({ "issuer": if issuer.is_empty() { me.clone() } else { issuer.to_owned() }, "authorization_endpoint": enter, "token_endpoint": format!("{me}/token"), "registration_endpoint": format!("{me}/register") })),
            "/register" => ok(json!({ "client_id": "c1" })),
            _ => (401, String::new(), String::new()),
        }
    });
    let start = |s: &Service| {
        let (mut p, _) = with(&format!("dashboard \"T\" {{ from x {{ mcp {}\n tool get_stats }}; number \"N\" {{ show sent }} }}", s.at("mcp")));
        press(&mut p, "dash-allow");
        until(&mut p, "it wants a sign-in", |p| says(p, "Sign in to"));
        press(&mut p, "dash-sign");
        p
    };
    let s = make("", "https://bank.example/authorize");
    let mut p = start(&s);
    until(&mut p, "it says where that is", |p| says(p, "sends you to bank.example"));
    assert!(p.rt.state.dash.far.is_some(), "nothing was opened");
    press(&mut p, "dash-sign");
    p.wait(0.2);
    assert!(p.rt.state.dash.far.is_none() && says(&p, "Sign in with your browser"));
    // One that says it is somebody else.
    let s = make("https://bank.example", "https://bank.example/authorize");
    let mut p = start(&s);
    until(&mut p, "it stops", |p| says(p, "belongs to another service"));
}

// Agents and others.

/// With an agent that may change everything.
fn agents_page() -> Page {
    let mut p = Page::new(sample::work());
    p.rt.update(|s, _| {
        s.connect_agent("claude", "Claude");
        for x in s.all_spaces().collect::<Vec<_>>() { s.set_level("claude", Spot::Space(x), Some(Level::Change)); }
    });
    p.frames(3);
    p
}

fn call(p: &mut Page, tool: &str, args: Value) -> Result<String, String> {
    let (tell, answer) = channel();
    let (door, tool) = (p.rt.state.agents.door.clone(), tool.to_owned());
    std::thread::spawn(move || tell.send(acts::run(&door, "claude", "Claude", &tool, args, &|| false)));
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        p.frames(1);
        if let Ok(x) = answer.try_recv() { return x }
        assert!(Instant::now() < end, "no answer");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn an_agent_learns_the_language_and_hears_what_is_wrong() {
    let mut p = agents_page();
    let mut call = |tool: &str, args: Value| call(&mut p, tool, args);
    assert!(call("dashboards_guide", json!({})).unwrap().contains("## Tiles"));
    let make = |line: &str| json!({ "title": "Numbers", "text": format!("Here they are.\n\n```dashboard\ndashboard \"A\" {{\n  {line}\n}}\n```") });
    let e = call("notes_create", make("numbr \"X\" { show 1 }")).unwrap_err();
    assert!(e.contains("Line 2") && e.contains("numbr") && e.contains("dashboards_guide"), "{e}");
    call("notes_create", make("number \"X\" { show 1 }")).unwrap();
    let id = p.rt.state.notes.iter().find(|h| h.title == "Numbers").unwrap().id;
    p.rt.state.open_note(id);
    until(&mut p, "it is open", |p| p.rt.state.doc.blocks().iter().any(|b| b.kind == Kind::Dash));
}

/// An agent writes a dashboard before anything was asked for it.
#[test]
fn an_agent_adds_every_ready_dashboard() {
    let mut p = agents_page();
    let n = p.rt.state.notes.len();
    let make = |source: &str| json!({ "title": "Numbers", "text": format!("Here they are.\n\n```dashboard\n{source}\n```") });
    for s in &gallery::STARTS {
        if let Err(e) = call(&mut p, "notes_create", make(s.source)) { panic!("{}: {e}", s.key) }
        // Also with the real place in it, which has not said anything yet.
        let Some((_, put)) = s.real else { continue };
        let plan = board::plan(s.source).unwrap();
        let mut asks: Vec<_> = plan.asks.iter().filter_map(|a| Some((a, put.iter().find(|x| x.0 == a.name)?.1))).collect();
        asks.sort_by_key(|a| std::cmp::Reverse(a.0.at));
        let mut now = s.source.to_owned();
        for (a, real) in asks { now.replace_range(a.at..a.to, real) }
        if let Err(e) = call(&mut p, "notes_create", make(&now)) { panic!("{} with its real place: {e}", s.key) }
    }
    assert!(p.rt.state.notes.len() > n + gallery::STARTS.len());
    // What data can't change is said as before.
    let with = |line: &str| make(&format!("dashboard \"A\" {{\n  from n {{ notes }}\n  from t {{ tasks }}\n  {line}\n}}"));
    for (line, says) in [
        ("number \"X\" { show count(wher(n, status == \"doing\")) }", "wher"), ("number \"X\" { show count(nn, status == \"doing\") }", "nn"),
        ("number \"X\" { show count(n, rond(edited) > 1) }", "rond"), ("number \"X\" { shw 1 }", "shw"), ("number \"X\" { show 1", "Line"),
    ] {
        let e = call(&mut p, "notes_create", with(line)).expect_err(line);
        assert!(e.contains(says) && e.contains("dashboards_guide"), "{line}: {e}");
    }
    for line in ["number \"X\" { show round(max(n, edited) / 2, 1) }", "bar \"X\" { rows group(where(t, not done), note); x name; y count }", "for x in sort(n, edited) { text x.title }"] {
        if let Err(e) = call(&mut p, "notes_create", with(line)) { panic!("{line}: {e}") }
    }
}

/// A page with a lot of them has to open and scroll without a stutter.
#[test]
fn many_are_fast() {
    let mut all = vec![text("Start")];
    for i in 0..30 { all.push(Data::new(Kind::Dash, gallery::STARTS[i % 5].source)); all.push(text("Between")) }
    let p = page(all, 1);
    let mut p = ready(p.rt.state);
    p.frames(10);
    let from = worked();
    p.frames(60);
    let each = (worked() - from).as_secs_f64() * 1000.0 / 60.0;
    assert!(each < if cfg!(debug_assertions) { 12.0 } else { 6.0 }, "{each:.1} ms for a frame");
}

#[test]
fn a_key_goes_to_the_phone_with_a_code() {
    let Some(server) = Server::start("hand") else { return };
    let mut a = Device::new(&server);
    let mut b = Device::new(&server);
    let mut c = Device::new(&server);
    a.sign_in(&server.pays("ana@example.com"));
    b.sign_in(&server.again("ana@example.com"));
    c.sign_in(&server.pays("bo@example.com"));
    let all = |d: &[&mut Device]| d.iter().all(|d| d.app().sync.now == sandstone::sync::line::Now::Here);
    server::until(&mut [&mut a, &mut b, &mut c], "all are connected", all);
    keys::write("api.hand.example", "right-key-456").unwrap();
    // The phone wants one, and shows a code.
    b.p.rt.update(|s, tx| sandstone::dash::window::ask_key(s, "api.hand.example", "", tx));
    b.p.wait(0.4);
    b.p.click("hand-get");
    server::until(&mut [&mut a, &mut b, &mut c], "the other one hears of it", |d| d[0].says("asks for the key for api.hand.example"));
    assert!(!c.says("asks for"), "nobody else does");
    let code = b.app().dash.hand.wait.as_ref().unwrap().code.clone();
    // Another message takes its place, and it is back after that one.
    a.p.rt.update(|s, tx| s.say("Something else", None, tx));
    assert_eq!(a.app().toast.as_ref().unwrap().words, "Something else");
    // The app has a message of its own as well when its notes arrive, which can come between the look and the press.
    for _ in 0..3 {
        server::until(&mut [&mut a, &mut b, &mut c], "it asks again", |d| d[0].says("asks for the key for api.hand.example"));
        if a.p.rt.find("undo").is_some() { a.p.click("undo") }
        a.p.wait(0.4);
        if a.says("Type the code that is on its screen") { break }
    }
    assert!(a.says("Type the code that is on its screen"));
    // Not enough of it, then the wrong one, then the right one as people type it.
    a.p.typed(&code[..5]).key(Key::Enter);
    a.p.wait(0.1);
    assert!(a.says("The code has 12 letters and numbers"));
    a.p.ctrl('a');
    let wrong: String = code.chars().rev().collect();
    a.p.typed(&if wrong == code { "A".repeat(12) } else { wrong }).key(Key::Enter);
    server::until(&mut [&mut a, &mut b], "nobody opened it", |d| d[0].says("No device opened it"));
    assert!(b.app().dash.hand.wait.is_some());
    a.p.ctrl('a');
    a.p.typed(&sandstone::dash::hand::shown(&code).to_lowercase()).key(Key::Enter);
    server::until(&mut [&mut a, &mut b], "it is there", |d| d[1].says("Key kept on this device") && d[0].says("has the key now"));
    assert!(a.app().over.is_none() && b.app().over.is_none() && b.app().dash.hand.wait.is_none());
    // The server passed it on, and neither saw nor kept it.
    assert!(!server.log().contains("right-key") && !server.log().contains(&code));
    // Nothing more is asked for once somebody goes back.
    b.p.rt.update(|s, tx| sandstone::dash::window::ask_key(s, "api.none.example", "", tx));
    b.p.wait(0.4);
    b.p.click("hand-get");
    b.p.wait(0.1);
    b.p.click("hand-back");
    b.p.wait(0.1);
    assert!(b.app().dash.hand.wait.is_none() && b.says("Key for api.none.example"));
    keys::delete("api.hand.example").unwrap();
}

/// Without an account there is no other device to ask.
#[test]
fn nothing_about_other_devices_without_an_account() {
    let mut p = ready(sample::app());
    p.rt.update(|s, tx| sandstone::dash::window::ask_key(s, "api.example.com", "", tx));
    p.wait(0.4);
    assert!(says(&p, "Key for api.example.com") && !on_screen(&p, "hand-get"));
}
