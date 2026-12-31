//! Calendars from elsewhere, against something on this computer that answers as Google does, and our dates in theirs,
//! against a real server.
mod common;
#[path = "common/server.rs"]
mod server;

use common::Page;
use rune::Key;
use sandstone::app::App;
use sandstone::apps::Id;
use sandstone::apps::calendar::outside::link;
use sandstone::doc::{Data, Kind};
use sandstone::sample;
use sandstone::store::Sqlite;
use sandstone::sync::wire;
use sandstone::when;
use server::*;
use std::io::{BufRead, BufReader, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What it answers, and what it was asked: the address, and the version somebody had.
#[derive(Default)]
struct Says {
    code: u16,
    body: Vec<u8>,
    tag: String,
    to: String,
    asked: Vec<(String, String)>,
}

#[derive(Clone)]
struct Google {
    port: u16,
    says: Arc<Mutex<Says>>,
}

impl Google {
    fn start(body: &str) -> Google {
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let g = Google { port: door.local_addr().unwrap().port(), says: Arc::default() };
        g.is(200, body);
        let says = g.says.clone();
        std::thread::spawn(move || for c in door.incoming() {
            let Ok(mut c) = c else { return };
            let (mut first, mut line, mut has) = (String::new(), String::new(), String::new());
            let mut r = BufReader::new(c.try_clone().unwrap());
            let _ = r.read_line(&mut first);
            while r.read_line({ line.clear(); &mut line }).is_ok_and(|n| n > 2) {
                if let Some(x) = line.to_lowercase().strip_prefix("if-none-match:") { has = x.trim().to_owned() }
            }
            let mut s = says.lock().unwrap();
            let path = first.split(' ').nth(1).unwrap_or_default().to_owned();
            s.asked.push((path.clone(), has.clone()));
            let (code, body): (u16, &[u8]) = if path == "/old.ics" { (302, b"") } else if !s.tag.is_empty() && has == s.tag { (304, b"") } else { (s.code, &s.body) };
            let _ = write!(c, "HTTP/1.1 {code} So\r\nETag: {}\r\nLocation: {}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", s.tag, s.to, body.len());
            let _ = c.write_all(body);
        });
        g
    }

    fn is(&self, code: u16, body: &str) {
        let mut s = self.says.lock().unwrap();
        let n = s.asked.len();
        (s.code, s.body, s.tag) = (code, body.as_bytes().to_vec(), if code == 200 { format!("\"v{n}-{}\"", body.len()) } else { String::new() });
    }

    fn at(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}/{path}", self.port)
    }

    fn asked(&self) -> Vec<(String, String)> {
        self.says.lock().unwrap().asked.clone()
    }
}

fn cal(events: &[(&str, i64, &str, &str)]) -> String {
    let all: String = events.iter().map(|(name, day, hour, more)| {
        let (y, m, d) = when::date(*day);
        format!("BEGIN:VEVENT\r\nUID:{name}\r\nDTSTART:{y:04}{m:02}{d:02}T{hour}00\r\nDURATION:PT1H\r\nSUMMARY:{name}\r\n{more}END:VEVENT\r\n")
    }).collect();
    format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nX-WR-CALNAME:Work\r\n{all}END:VCALENDAR\r\n")
}

fn on(app: App) -> Page {
    let mut p = Page::new(app);
    p.rt.state.saver.set_waker(Arc::new(|| {}));
    shown(&mut p);
    p
}

/// Opens Calendar, and waits until it has drawn itself.
fn shown(p: &mut Page) {
    p.calm = true;
    p.click("side-calendar");
    drawn(p);
}

fn drawn(p: &mut Page) {
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    p.frames(3);
}

/// Lets it go on until this is so.
fn when_so(p: &mut Page, what: &str, f: impl Fn(&Page) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f(p) {
        assert!(Instant::now() < end, "waited too long until {what}");
        std::thread::sleep(Duration::from_millis(3));
        p.rt.invalidate();
        p.frames(1);
    }
    p.frames(2);
}

fn says(p: &Page, words: &str) -> bool {
    p.rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains(words)))
}

/// Something that can be pressed and begins with this.
fn named(p: &Page, name: &str) -> Vec<String> {
    p.rt.elements().into_iter().filter(|e| e.label.as_deref().is_some_and(|l| l.starts_with(name))).filter_map(|e| e.key).collect()
}

fn add(p: &mut Page, link: &str) {
    p.click("cal-add");
    p.typed(link);
    p.key(Key::Enter);
}

fn all(p: &Page) -> &[sandstone::apps::calendar::outside::One] {
    &p.rt.state.apps.outside.all
}

fn settle(p: &mut Page) {
    when_so(p, "nothing is on its way", |p| !all(p).iter().any(|x| x.busy));
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
}

/// What the calendar hides was a setting of the device before it was made with the kit.
#[test]
fn what_was_hidden_before_an_update_stays_hidden() {
    use sandstone::store::{Sqlite, Store};
    let dir = std::env::temp_dir().join(format!("sandstone-hidden-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("notes.db");
    let open = || on(App::new(Box::new(Sqlite::open(&file).unwrap())));
    {
        let mut s = Sqlite::open(&file).unwrap();
        for (id, name) in [(1, "Garden"), (2, "House")] { s.put_folder(&sandstone::store::Folder { id, name: name.into(), space: None, parent: None, pos: id as f64, color: None, columns: None, section: false, project: None, due: None, templates: false }).unwrap() }
        s.put_setting("calendar-off", "-/2 -/- tasks").unwrap();
    }
    let hidden = |p: &Page| { let (h, tasks) = sandstone::apps::calendar::hidden(&p.rt.state); (h.contains(&(None, Some(2))), h.contains(&(None, None)), h.len(), tasks) };
    let mut p = open();
    assert_eq!(hidden(&p), (true, true, 2, false));
    p.rt.update(|s, tx| sandstone::plug::tell(s, "calendar.sandstone", None, "press", &[("what", "hide -/2")], tx.clock()));
    drawn(&mut p);
    assert_eq!(hidden(&p), (false, true, 1, false));
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    drop(p);
    // It is only taken over once.
    let p = open();
    assert_eq!(hidden(&p), (false, true, 1, false));
    drop(p);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_calendar_comes_by_its_link_and_an_event_becomes_a_note() {
    let today = when::today(sample::work().offset);
    let g = Google::start(&cal(&[("Budget", today + 1, "1400", "LOCATION:Room 4\r\nATTENDEE;CN=Marta Kowal:mailto:marta@example.com\r\n")]));
    let mut p = on(sample::work());
    let notes = p.rt.state.notes.len();
    add(&mut p, &g.at("work.ics"));
    when_so(&mut p, "it is there", |p| all(p).len() == 1);
    assert!(p.rt.state.over.is_none() && says(&p, "Work is in your calendar") && all(&p)[0].kept.name == "Work");
    settle(&mut p);
    // What is on is in the month or at least below what is coming up.
    let e = named(&p, "Budget").pop().expect("the event is there");
    p.click(&e);
    assert!(says(&p, "Room 4") && says(&p, "Marta Kowal"));
    p.click("event-note");
    p.frames(4);
    // The calendar is still there behind it.
    assert!(p.rt.state.peek.is_some() && p.rt.state.apps.page == sandstone::apps::Page::One(sandstone::apps::Id::Calendar));
    assert_eq!(p.body(), ["p|With Marta Kowal", "p|At Room 4", "p|"]);
    let id = p.rt.state.open.as_ref().unwrap().id;
    p.typed("Bring the plan");
    p.frames(2);
    let h = p.rt.state.note(id).unwrap();
    assert!(h.title == "Budget" && h.date == Some(when::Date { day: today + 1, minute: Some(14 * 60) }) && h.times.long == 60 && p.rt.state.notes.len() == notes + 1);
    // It is there once now, and it is the note.
    p.click("peek-close");
    when_so(&mut p, "the note stands for the event", |p| { let n = named(p, "Budget"); !n.is_empty() && n.iter().all(|k| k.starts_with('n') || k.starts_with("soon")) });
    let n = named(&p, "Budget");
    assert!(!n.is_empty() && n.iter().all(|k| !k.contains('-') || k.starts_with("soon") && !k.starts_with("soon-")), "{n:?}");
    // The note has another name and another day. The event knows it still.
    let was = p.rt.state.notes.len();
    // With the note gone, the notes are as they were before it. What was edited in the last two seconds is always told, and
    // once that hid that the calendar wasn't told of this one.
    std::thread::sleep(Duration::from_millis(2_500));
    p.rt.update(move |s, tx| s.trash(id, tx));
    when_so(&mut p, "the event is back", |p| named(p, "Budget").iter().any(|k| k.contains('-')));
    assert_eq!(p.rt.state.notes.iter().filter(|h| h.trashed.is_none()).count(), was - 1);
    // Nothing of it goes to our server, and its server was asked for nothing but the link.
    assert!(g.asked().iter().all(|x| x.0 == "/work.ics"));
}

#[test]
fn what_a_calendar_said_is_there_the_next_time_without_asking() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("cal-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let db = dir.join("notes.db");
    let today = when::today(sample::work().offset);
    let g = Google::start(&cal(&[("Budget", today + 1, "1400", "")]));
    let mut first = Sqlite::open(&db).unwrap();
    sample::fill(&mut first, vec![vec![Data::new(Kind::Title, "One")]]);
    drop(first);
    let open = || on(App::new(Box::new(Sqlite::open(&db).unwrap())));
    let mut p = open();
    add(&mut p, &g.at("work.ics"));
    when_so(&mut p, "it is there", |p| all(p).len() == 1);
    settle(&mut p);
    // Off, a name of one's own, another colour.
    let id = all(&p)[0].kept.id;
    p.click(&format!("co{id:x}-more"));
    p.click("m-rename");
    p.ctrl('a');
    p.typed("Office\n");
    p.click(&format!("co{id:x}-more"));
    p.click("dot3");
    p.click(&format!("co{id:x}"));
    assert!(named(&p, "Budget").is_empty(), "it is turned off");
    settle(&mut p);
    let kept = all(&p)[0].kept.clone();
    assert!(kept.name == "Office" && kept.off && !kept.tag.is_empty());
    drop(p);
    let n = g.asked().len();
    g.is(500, "");
    let mut p = open();
    when_so(&mut p, "it is read", |p| all(p).len() == 1);
    assert_eq!(all(&p)[0].kept, kept);
    p.click(&format!("co{id:x}"));
    when_so(&mut p, "it is there", |p| !named(p, "Budget").is_empty());
    assert_eq!(g.asked().len(), n, "it was heard from a moment ago, so nobody is asked again");
    drop(p);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_calendar_is_asked_only_for_what_is_new_and_trouble_keeps_what_there_was() {
    let today = when::today(sample::work().offset);
    let g = Google::start(&cal(&[("Budget", today + 1, "1400", "")]));
    let mut p = on(sample::work());
    g.says.lock().unwrap().to = g.at("work.ics");
    add(&mut p, &g.at("old.ics"));
    when_so(&mut p, "it is there", |p| all(p).len() == 1);
    settle(&mut p);
    let id = all(&p)[0].kept.id;
    let renew = |p: &mut Page| {
        p.click(&format!("co{id:x}-more"));
        p.click("m-renew");
        settle(p);
    };
    renew(&mut p);
    let last = g.asked().pop().unwrap();
    assert!(last.0 == "/work.ics" && last.1.starts_with("\"v"), "it says which one it has: {last:?}");
    assert!(all(&p)[0].trouble.is_none() && !named(&p, "Budget").is_empty());
    // Moved, and one more.
    g.is(200, &cal(&[("Budget", today + 2, "1400", ""), ("Review", today + 1, "0900", "")]));
    renew(&mut p);
    assert!(!named(&p, "Review").is_empty() && !named(&p, "Budget").is_empty());
    for (code, body, words) in [(404, "", "Copy it again"), (503, "", "busy"), (200, "<html>Sign in</html>", "not a calendar"), (418, "", "418")] {
        g.is(code, body);
        renew(&mut p);
        assert!(all(&p)[0].trouble.as_deref().is_some_and(|t| t.contains(words)), "{:?}", all(&p)[0].trouble);
        assert!(!named(&p, "Review").is_empty(), "what was there stays");
        p.click(&format!("co{id:x}-more"));
        assert!(says(&p, words) && says(&p, "As of"));
        p.key(Key::Escape);
    }
    g.is(200, &cal(&[("Later", today + 1, "1000", "")]));
    renew(&mut p);
    assert!(all(&p)[0].trouble.is_none() && named(&p, "Review").is_empty() && !named(&p, "Later").is_empty());
    // Removed, and back as it was.
    p.click(&format!("co{id:x}-more"));
    p.click("m-remove");
    assert!(all(&p).is_empty() && named(&p, "Later").is_empty());
    p.click("undo");
    settle(&mut p);
    assert!(!named(&p, "Later").is_empty() && all(&p)[0].kept.id == id);
}

#[test]
fn a_link_that_is_no_calendar_says_why_and_stays_in_the_window() {
    let g = Google::start("<!doctype html><title>Calendar</title>");
    let mut p = on(sample::work());
    let wrong = |p: &mut Page, link: &str, words: &str| {
        p.ctrl('a');
        p.typed(link);
        p.click("calendar-add");
        when_so(p, words, |p| says(p, words));
        assert!(all(p).is_empty() && p.rt.state.over.is_some());
    };
    p.click("cal-add");
    wrong(&mut p, "hello", "It begins with https://");
    wrong(&mut p, "https://calendar.google.com/calendar/u/0/r", "the page of Google Calendar");
    wrong(&mut p, &g.at("x"), "not a calendar");
    g.is(404, "");
    wrong(&mut p, &g.at("x"), "Nothing is at that link");
    // Nobody is there at all.
    let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    wrong(&mut p, &format!("http://{door}/x.ics"), "can\u{2019}t be reached");
    // Without end, it stops by itself.
    g.is(200, &("BEGIN:VCALENDAR\r\n".to_owned() + &"X-A:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\r\n".repeat(500_000)));
    wrong(&mut p, &g.at("x"), "too large");
    g.is(200, &cal(&[]));
    p.click("calendar-add");
    when_so(&mut p, "it is there", |p| all(p).len() == 1);
    add(&mut p, &g.at("x"));
    assert!(says(&p, "here already"));
}

#[test]
fn links_are_understood_however_they_were_copied() {
    for (from, to) in [
        ("webcal://p01-caldav.icloud.com/published/2/abc", "https://p01-caldav.icloud.com/published/2/abc"),
        (" <WEBCAL://example.com/a.ics> ", "https://example.com/a.ics"),
        ("example.com/a.ics", "https://example.com/a.ics"),
        ("https://calendar.google.com/calendar/ical/me%40gmail.com/private-1f/basic.ics", "https://calendar.google.com/calendar/ical/me%40gmail.com/private-1f/basic.ics"),
        ("https://calendar.google.com/calendar/embed?src=me%40gmail.com&ctz=Europe%2FWarsaw", "https://calendar.google.com/calendar/ical/me%40gmail.com/public/basic.ics"),
        ("https://calendar.google.com/calendar/u/0?cid=bWVAZ21haWwuY29t", "https://calendar.google.com/calendar/ical/me%40gmail.com/public/basic.ics"),
        ("https://outlook.live.com/owa/calendar/1/2/cid-3/calendar.html", "https://outlook.live.com/owa/calendar/1/2/cid-3/calendar.ics"),
        ("https://outlook.office365.com/owa/calendar/a@b.com/c/calendar.ics", "https://outlook.office365.com/owa/calendar/a@b.com/c/calendar.ics"),
    ] {
        assert_eq!(link(from).as_deref(), Ok(to), "{from}");
    }
    for bad in ["", "hello", "https://", "file:///etc/passwd", "https://me:secret@example.com/a.ics", "https://a.b/c d.ics", "ftp://example.com/a.ics", "https://calendar.google.com/calendar/r?x=1"] {
        assert!(link(bad).is_err(), "{bad}");
    }
}

/// The calendar as whoever has the link gets it.
fn get(url: &str) -> (u16, String) {
    let mut r = ureq::Agent::config_builder().http_status_as_error(false).build().new_agent().get(url).call().unwrap();
    (r.status().as_u16(), r.body_mut().read_to_string().unwrap())
}

#[test]
fn our_dates_are_in_their_calendar_while_there_is_a_link() {
    let Some(s) = Server::start("dates") else { return };
    let ana = s.pays("ana@example.com");
    let titles = ["Weekly review", "Lisbon", "Talk", "Deleted", "Without a day"];
    let mut a = Device::of(&s, App::new(Box::new(filled(Sqlite::in_memory().unwrap(), titles.iter().map(|t| vec![Data::new(Kind::Title, *t), Data::new(Kind::Text, "Only in the note")]).collect()))));
    let today = when::today(a.app().offset);
    let of = |a: &Device, t: &str| a.app().notes.iter().find(|h| h.title == t).unwrap().id;
    for (t, day, minute) in [("Weekly review", 3, Some(600)), ("Lisbon", 200, None), ("Talk", -400, Some(1439)), ("Deleted", 1, None)] {
        let id = of(&a, t);
        a.p.rt.state.place(id, |h| h.date = Some(when::Date { day: today + day, minute }));
    }
    let gone = of(&a, "Deleted");
    a.p.rt.update(move |s, tx| s.trash(gone, tx));
    a.sign_in(&ana);
    until(&mut [&mut a], "it is up to date", |d| d[0].done());
    let kept = |s: &Server| Some(s.sql("SELECT data, at FROM dates")).filter(|x| !x.is_empty());
    assert!(kept(&s).is_none(), "nothing goes there before somebody wants it");
    shown(&mut a.p);
    a.p.click("cal-ours");
    a.p.click("cal-make0");
    until(&mut [&mut a], "there is a link", |d| !d[0].app().me().unwrap().links.is_empty());
    a.p.frames(3);
    a.p.click("cal-copy0");
    let url = a.app().me().unwrap().links[0].url.clone();
    assert!(a.p.clip.text().is_some_and(|x| *x == url));
    a.p.key(Key::Escape);
    until(&mut [&mut a], "the dates are there", |_| kept(&s).is_some());
    let (code, body) = get(&url);
    // Every note with a date and no other, and what they say isn't in it.
    let dated = a.app().notes.iter().filter(|h| h.trashed.is_none() && h.date.is_some()).count();
    assert!(code == 200 && dated == 3 && body.matches("BEGIN:VEVENT").count() == dated && !body.contains("Only in"), "{code} {dated} {body}");
    let h = a.app().notes.iter().find(|h| h.title == "Weekly review").unwrap().clone();
    let d = h.date.unwrap();
    // The clock on the wall that day, which may not be as far from UTC as it is today.
    let wall = d.day * 86_400 + i64::from(d.minute.unwrap()) * 60;
    let utc = wall - i64::from(rune::LocalTime::at((wall - i64::from(a.app().offset)) * 1000).offset);
    let (y, m, day) = when::date(utc.div_euclid(86_400));
    let clock = utc.rem_euclid(86_400) / 60;
    assert!(body.contains(&format!("UID:{}@sandstone", h.id)) && body.contains(&format!("DTSTART:{y:04}{m:02}{day:02}T{:02}{:02}00Z", clock / 60, clock % 60)), "{body}");
    // A second computer has the same and doesn't send it again.
    let was = s.sql("SELECT count(*) FROM dates WHERE at > 0");
    let mut b = Device::new(&s);
    b.sign_in(&s.again("ana@example.com"));
    until(&mut [&mut a, &mut b], "both are up to date", |d| d.iter().all(|x| x.done()) && d[0].app().notes.len() == d[1].app().notes.len());
    let before = kept(&s).unwrap();
    // More than the time it waits after a change.
    for _ in 0..15 { a.p.wait(1.0); b.p.wait(1.0); std::thread::sleep(Duration::from_millis(5)) }
    assert_eq!((was, kept(&s).unwrap()), ("1".into(), before));
    // Changed on the second one, it is changed there.
    let id = h.id;
    b.p.rt.update(move |s, tx| s.trash(id, tx));
    until(&mut [&mut a, &mut b], "it is out of there", |_| !get(&url).1.contains(&format!("UID:{id}@")));
    // Stopped, nobody has it any more.
    a.p.click("cal-ours");
    a.p.click("cal-stop0");
    until(&mut [&mut a], "it is stopped", |d| d[0].app().me().unwrap().links.is_empty());
    assert!(get(&url).0 == 404 && kept(&s).is_none());
}

/// What comes back is there each time with its end, and a day that was left out isn't.
#[test]
fn our_events_repeat_in_their_calendar() {
    let Some(s) = Server::start("repeats") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, App::new(Box::new(filled(Sqlite::in_memory().unwrap(), ["Choir", "Trip"].iter().map(|t| vec![Data::new(Kind::Title, *t)]).collect()))));
    let of = |a: &Device, t: &str| a.app().notes.iter().find(|h| h.title == t).unwrap().id;
    // Whole years are sent, so it says the same on every day of this one.
    let (y, _, _) = when::date(when::today(a.app().offset));
    let day = when::day(y, 12, 1).unwrap();
    let (choir, trip) = (of(&a, "Choir"), of(&a, "Trip"));
    a.p.rt.state.place(choir, |h| {
        h.date = Some(when::Date { day, minute: Some(1140) });
        h.times.long = 90;
        h.times.every = sandstone::plan::read_every("every week", day as i32);
        h.times.until = Some(day as i32 + 28);
        h.times.skip = vec![day as i32 + 14];
    });
    a.p.rt.state.place(trip, |h| (h.date, h.times.long) = (Some(when::Date { day, minute: None }), 2 * 1440));
    a.sign_in(&ana);
    until(&mut [&mut a], "it is up to date", |d| d[0].done());
    shown(&mut a.p);
    a.p.click("cal-ours");
    a.p.click("cal-make0");
    until(&mut [&mut a], "there is a link", |d| !d[0].app().me().unwrap().links.is_empty());
    let url = a.app().me().unwrap().links[0].url.clone();
    until(&mut [&mut a], "the events are there", |_| s.sql("SELECT data FROM dates").contains("Choir"));
    let body = get(&url).1;
    assert_eq!(body.matches("SUMMARY:Choir").count(), 4, "{body}");
    for d in [7, 21, 28] { assert!(body.contains(&format!("UID:{choir}-{}@sandstone", day + d)), "{body}") }
    assert!(!body.contains(&format!("UID:{choir}-{}@", day + 14)));
    // From 1 to 3 December, and the end is the day after.
    assert!(body.contains(&format!("DTSTART;VALUE=DATE:{y}1201\r\nDTEND;VALUE=DATE:{y}1204")), "{body}");
    let all: Vec<&str> = body.lines().filter(|l| l.starts_with("UID:")).collect();
    assert_eq!(all.len(), all.iter().collect::<std::collections::HashSet<_>>().len(), "each is an entry of its own");
}

#[test]
fn somebody_without_plus_is_told_what_it_is_part_of() {
    let Some(s) = Server::start("dates-free") else { return };
    let mut a = Device::of(&s, sample::work());
    shown(&mut a.p);
    a.p.click("cal-ours");
    assert!(a.says("This is part of Plus, $5 a month") && a.says("Sign in first"));
    a.p.click("calendar-plus");
    assert!(a.app().over.is_some() && a.app().in_app(Id::Calendar));
    let _ = wire::SPEAKS;
}
