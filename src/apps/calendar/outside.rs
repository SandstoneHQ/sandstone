//! Calendars from elsewhere, by their link: what is on in Google, Outlook or iCloud, beside the notes with a date.
//!
//! They are only read, and nothing is sent but the request for the link itself. It goes from this device straight to
//! whoever has the calendar. The link is a secret, so it stays on this device, as does what it says.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::Arc;
use std::time::Duration;

use rune::{Color, LocalTime, Tx, hex};

use super::ics::{self, Calendar, Event, Time};
use crate::app::App;
use crate::apps::Id;
use crate::doc::{Data, Kind, new_id};
use crate::library::{COLORS, Undo, title};
use crate::store::{Head, Write};
use crate::theme::Theme;
use crate::when;

/// So often it is asked for again, in seconds: while the calendar is open, and otherwise.
const SOON: i64 = 5 * 60;
const LATER: i64 = 30 * 60;
/// Ten years of a busy person are about 5 MB.
const LARGEST: u64 = 30 << 20;
/// So many days around the month that is looked at are worked out at once.
const AROUND: i64 = 500;
/// The setting that says which notes were made from an event.
const MADE: &str = "event-notes";

/// A calendar as it is kept. What it says is beside it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kept {
    pub id: u64,
    pub name: String,
    pub url: String,
    pub color: String,
    /// Not shown now.
    pub off: bool,
    /// What the other side calls the version that is here.
    pub tag: String,
    /// When it was last heard from.
    pub at: i64,
}

pub struct One {
    pub kept: Kept,
    cal: Option<Arc<Calendar>>,
    /// What is on each day, of the days in `Outside::span`.
    days: BTreeMap<i64, Vec<Time>>,
    pub busy: bool,
    /// Why it isn't new.
    pub trouble: Option<String>,
    /// When somebody last tried.
    tried: i64,
    /// What is kept of it was read, so that only what is newer has to come.
    loaded: bool,
}

impl One {
    pub fn event(&self, t: &Time) -> Option<&Event> {
        self.cal.as_ref()?.events.get(t.event)
    }

    pub fn color(&self, t: Theme) -> Color {
        hex(&self.kept.color).unwrap_or(t.soft)
    }
}

enum News {
    /// Its words, and what they say.
    Read { id: u64, cal: Option<Arc<Calendar>>, days: BTreeMap<i64, Vec<Time>>, span: (i64, i64), fresh: Option<Fresh> },
    Same(u64),
    Failed(u64, String),
    /// One that isn't here yet.
    New(Result<Box<(Kept, Arc<Calendar>, Fresh)>, String>),
}

struct Fresh {
    tag: String,
    body: Arc<[u8]>,
}

pub struct Outside {
    pub all: Vec<One>,
    /// The days that are worked out.
    span: (i64, i64),
    news: (Sender<News>, Receiver<News>),
    /// The note that was made from an event, by the day and the name it has in its calendar.
    made: HashMap<u64, u64>,
    read: bool,
    /// The day in the middle of what a plugin asked for last.
    near: Option<i64>,
}

impl Default for Outside {
    fn default() -> Outside {
        Outside { all: Vec::new(), span: (0, 0), news: channel(), made: HashMap::new(), read: false, near: None }
    }
}

/// How many seconds the clock here is ahead of UTC at some moment.
pub fn here(utc: i64) -> i64 {
    i64::from(LocalTime::at(utc.saturating_mul(1000)).offset)
}

fn days(c: &Calendar, span: (i64, i64)) -> BTreeMap<i64, Vec<Time>> {
    let mut out: BTreeMap<i64, Vec<Time>> = BTreeMap::new();
    for t in c.between(span.0, span.1, &here) {
        for d in t.start.day.max(span.0)..=t.last_day().min(span.1) {
            out.entry(d).or_default().push(t);
        }
    }
    out
}

/// What an event is called where a note was made from it.
fn mark(e: &Event, t: &Time) -> u64 {
    // FNV, which is the same in every version.
    e.uid.bytes().chain(t.start.day.to_le_bytes()).fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// The link as a program can read it, from whatever somebody copied.
pub fn link(s: &str) -> Result<String, &'static str> {
    const WRONG: &str = "Paste the link of a calendar. It begins with https:// or webcal://";
    let s = s.trim().trim_matches(['<', '>', '"']);
    let s = ["webcal://", "webcals://", "http://"].iter().find_map(|x| s.get(..x.len()).filter(|p| p.eq_ignore_ascii_case(x)).map(|_| format!("https://{}", &s[x.len()..]))).unwrap_or_else(|| s.to_owned());
    let s = if !s.contains("://") && s.contains('.') && s.contains('/') { format!("https://{s}") } else { s };
    let rest = s.strip_prefix("https://").ok_or(WRONG)?;
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if !host.contains('.') || host.contains('@') || s.contains(char::is_whitespace) {
        return Err(WRONG);
    }
    // The page of a calendar, where the calendar itself is right beside it.
    if host == "calendar.google.com" && !rest.ends_with(".ics") {
        let q = rest.split_once('?').map_or("", |x| x.1);
        let get = |k: &str| q.split('&').find_map(|x| x.strip_prefix(k)?.strip_prefix('='));
        let id = get("src").map(str::to_owned).or_else(|| get("cid").and_then(decode).filter(|x| x.contains('@')).map(|x| x.replace('@', "%40")));
        return id.map(|id| format!("https://calendar.google.com/calendar/ical/{id}/public/basic.ics")).ok_or("That is the page of Google Calendar. Copy the secret address of one calendar, as below");
    }
    if host.starts_with("outlook.") && let Some(x) = s.strip_suffix("/calendar.html") {
        return Ok(format!("{x}/calendar.ics"));
    }
    // A server on this computer has no certificate.
    if ["127.0.0.1", "[::1]"].iter().any(|x| host.strip_prefix(x).is_some_and(|p| p.starts_with(':'))) {
        return Ok(format!("http://{rest}"));
    }
    Ok(s)
}

/// Base64 of words, as Google has it in a link.
fn decode(s: &str) -> Option<String> {
    let (mut out, mut bits, mut n) = (Vec::new(), 0u32, 0);
    for b in s.trim_end_matches("%3D").trim_end_matches('=').bytes() {
        let v = match b { b'A'..=b'Z' => b - b'A', b'a'..=b'z' => b - b'a' + 26, b'0'..=b'9' => b - b'0' + 52, b'+' | b'-' => 62, b'/' | b'_' => 63, _ => return None };
        (bits, n) = (bits << 6 | u32::from(v), n + 6);
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
            bits &= (1 << n) - 1;
        }
    }
    String::from_utf8(out).ok().filter(|s| s.is_ascii() && !s.contains(['/', '?', '#', ' ']))
}

/// Asks for a calendar. None when it is the same as the one with `tag`.
fn fetch(url: &str, tag: &str) -> Result<Option<(Arc<Calendar>, Fresh)>, String> {
    const AWAY: &str = "That calendar can\u{2019}t be reached. Are you online?";
    let agent = ureq::Agent::config_builder().http_status_as_error(false).https_only(!url.starts_with("http://")).max_redirects(5)
        .timeout_connect(Some(Duration::from_secs(15))).timeout_recv_response(Some(Duration::from_secs(60))).timeout_recv_body(Some(Duration::from_secs(120)))
        .user_agent(format!("Sandstone/{}", crate::update::VERSION)).build().new_agent();
    let mut q = agent.get(url).header("Accept", "text/calendar, */*;q=0.5");
    if !tag.is_empty() {
        q = q.header("If-None-Match", tag);
    }
    let mut r = q.call().map_err(|e| match e {
        ureq::Error::BadUri(_) | ureq::Error::Http(_) => "That isn\u{2019}t a link".to_owned(),
        _ => AWAY.to_owned(),
    })?;
    match r.status().as_u16() {
        200 => {}
        304 => return Ok(None),
        401 | 403 | 404 | 410 => return Err("Nothing is at that link any more. Copy it again from your calendar".into()),
        429 | 500.. => return Err("The server of that calendar is busy. Sandstone tries again soon".into()),
        n => return Err(format!("That link gave error {n} instead of a calendar")),
    }
    let tag = r.headers().get("ETag").and_then(|x| x.to_str().ok()).unwrap_or_default().to_owned();
    let body = r.body_mut().with_config().limit(LARGEST).read_to_vec().map_err(|e| if matches!(e, ureq::Error::BodyExceedsLimit(_)) { "That calendar is too large".to_owned() } else { AWAY.to_owned() })?;
    let cal = ics::read(&body).ok_or("That is a page and not a calendar. Copy the address that ends in .ics")?;
    Ok(Some((Arc::new(cal), Fresh { tag, body: body.into() })))
}

fn work(s: &App, name: &str, f: impl FnOnce(&dyn Fn(News)) + Send + 'static) {
    let (tell, wake) = (s.apps.outside.news.0.clone(), s.saver.waker());
    let _ = std::thread::Builder::new().name(name.into()).spawn(move || f(&|n| {
        let _ = tell.send(n);
        if let Some(w) = &wake { w() }
    }));
}

/// Asks for one again now.
pub fn renew(s: &mut App, id: u64) {
    let span = s.apps.outside.span;
    let Some(x) = s.apps.outside.all.iter_mut().find(|x| x.kept.id == id && !x.busy) else { return };
    (x.busy, x.tried) = (true, when::now());
    // One whose words were lost here has to come whole.
    let (url, tag) = (x.kept.url.clone(), if x.cal.is_some() { x.kept.tag.clone() } else { String::new() });
    work(s, "calendar", move |tell| tell(match fetch(&url, &tag) {
        Ok(Some((cal, fresh))) => News::Read { id, days: days(&cal, span), cal: Some(cal), span, fresh: Some(fresh) },
        Ok(None) => News::Same(id),
        Err(e) => News::Failed(id, e),
    }));
}

/// Works out the days again, from the words that are kept or that were read.
fn count(s: &App, id: u64) {
    let Some(x) = s.apps.outside.all.iter().find(|x| x.kept.id == id) else { return };
    let (cal, span, hand) = (x.cal.clone(), s.apps.outside.span, s.saver.hand());
    work(s, "calendar", move |tell| {
        let cal = cal.or_else(|| ics::read(&hand.with(move |x| x.calendar(id)).ok()??).map(Arc::new));
        let days = cal.as_ref().map(|c| days(c, span)).unwrap_or_default();
        tell(News::Read { id, cal, days, span, fresh: None });
    });
}

/// Asks for a calendar that isn't here yet. The window says how it went.
pub fn try_one(s: &mut App, url: String) {
    let id = new_id();
    work(s, "calendar", move |tell| tell(News::New(match fetch(&url, "") {
        Ok(Some((cal, fresh))) => {
            let host = url.split('/').nth(2).unwrap_or_default().trim_start_matches("www.").to_owned();
            let name = cal.name.clone().filter(|n| !n.contains('@')).unwrap_or(match host.as_str() { "calendar.google.com" => "Google".into(), h if h.starts_with("outlook.") => "Outlook".into(), h if h.ends_with("icloud.com") => "iCloud".into(), _ => host });
            Ok(Box::new((Kept { id, name: name.chars().take(80).collect(), url, tag: fresh.tag.clone(), at: when::now(), ..Kept::default() }, cal, fresh)))
        }
        Ok(None) => Err("There is nothing at that link".into()),
        Err(e) => Err(e),
    })));
}

pub fn poll(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    if s.is_client() {
        return false;
    }
    let mut shown = false;
    if !std::mem::replace(&mut s.apps.outside.read, true) {
        let (all, made) = s.saver.hand().with(|x| Ok((x.calendars()?, x.setting(MADE)?))).unwrap_or_default();
        s.apps.outside.made = made.unwrap_or_default().lines().filter_map(|l| l.split_once(' ')).filter_map(|(a, b)| Some((u64::from_str_radix(a, 16).ok()?, u64::from_str_radix(b, 16).ok()?))).collect();
        s.apps.outside.all.extend(all.into_iter().map(|kept| One { kept, cal: None, days: BTreeMap::new(), busy: false, trouble: None, tried: 0, loaded: false }));
    }
    while let Ok(n) = s.apps.outside.news.1.try_recv() {
        shown = true;
        let now = when::now();
        fn find(s: &mut App, id: u64) -> Option<&mut One> {
            s.apps.outside.all.iter_mut().find(|x| x.kept.id == id)
        }
        match n {
            News::New(r) => {
                let r = r.map(|x| {
                    let (mut kept, cal, fresh) = *x;
                    kept.color = free(s);
                    look(s);
                    let days = days(&cal, s.apps.outside.span);
                    put(s, One { kept, cal: Some(cal), days, busy: false, trouble: None, tried: now, loaded: true }, fresh)
                });
                super::connect::tried(s, r, tx);
            }
            News::Same(id) => if let Some(x) = find(s, id) {
                (x.busy, x.trouble, x.kept.at) = (false, None, now);
                let kept = x.kept.clone();
                s.saver.write(Write::Calendar(kept, None));
            },
            News::Failed(id, why) => if let Some(x) = find(s, id) {
                (x.busy, x.trouble) = (false, Some(why));
            },
            News::Read { id, cal, days, span, fresh } => {
                let wanted = s.apps.outside.span;
                let mut again = false;
                if let Some(x) = s.apps.outside.all.iter_mut().find(|x| x.kept.id == id) {
                    x.days = days;
                    x.loaded = true;
                    x.cal = cal.or(x.cal.take());
                    // Somebody turned to another year since.
                    again = span != wanted;
                    if let Some(f) = fresh {
                        (x.busy, x.trouble, x.kept.at, x.kept.tag) = (false, None, now, f.tag);
                        s.saver.write(Write::Calendar(x.kept.clone(), Some(f.body)));
                    }
                }
                if again {
                    count(s, id);
                }
            }
        }
    }
    // Those that show what is on hear that there is something new.
    if shown { crate::plug::events_changed(s) }
    let open = crate::plug::shows_events(s);
    if s.apps.outside.all.is_empty() || !(open || s.has_app(Id::Calendar)) {
        return shown;
    }
    look(s);
    let now = when::now();
    let every = if open { SOON } else { LATER };
    // The window that was closed for a night is behind when it is opened again.
    let due = |x: &One| x.kept.at.min(now).max(x.tried) + every;
    let late: Vec<u64> = s.apps.outside.all.iter().filter(|x| x.loaded && !x.busy && due(x) <= now).map(|x| x.kept.id).collect();
    for id in late {
        renew(s, id);
    }
    if let Some(next) = s.apps.outside.all.iter().filter(|x| x.loaded && !x.busy).map(due).min() {
        tx.wake_at(clock + (next - now).max(1) as f64);
    }
    shown
}

/// How far from today there is anything at all.
const FAR: i64 = 3660;

/// A plugin shows these days, so they are worked out now or soon.
pub fn reach(s: &mut App, from: i64, to: i64) {
    let have = s.apps.outside.span;
    if from >= have.0 && to <= have.1 { return }
    // Something that is on every day would be a lot of work in a hundred years.
    let today = when::today(s.offset);
    s.apps.outside.near = Some(((from + to) / 2).clamp(today - FAR, today + FAR));
    if s.apps.outside.read { look(s) }
}

/// The device is in another time zone, where everything has another hour and some of it another day.
pub fn moved(s: &mut App) {
    if !s.apps.outside.read { return }
    let all: Vec<u64> = s.apps.outside.all.iter().map(|x| x.kept.id).collect();
    for id in all { count(s, id) }
}

/// Has the days around the month on the screen worked out.
fn look(s: &mut App) {
    let today = when::today(s.offset);
    let mid = s.apps.outside.near.unwrap_or(today);
    let have = s.apps.outside.span;
    // From today when that is near, so that what is coming up is there too.
    let mid = if (mid - today).abs() < AROUND - 60 { today } else { mid };
    if have.0 + 45 <= mid - 45 && mid + 45 <= have.1 - 45 && have.0 <= today && have.1 >= today + 45 {
        return;
    }
    s.apps.outside.span = (mid.min(today) - AROUND, mid.max(today) + AROUND);
    let all: Vec<u64> = s.apps.outside.all.iter().map(|x| x.kept.id).collect();
    for id in all {
        count(s, id);
    }
}

/// A colour that no other calendar has.
fn free(s: &App) -> String {
    let have: HashSet<&str> = s.apps.outside.all.iter().map(|x| x.kept.color.as_str()).chain(s.folders.iter().filter_map(|f| f.color.as_deref())).collect();
    let n = s.apps.outside.all.len();
    // From the other end than folders begin.
    COLORS.iter().rev().map(|c| c.1).find(|c| !have.contains(c)).unwrap_or(COLORS[n % COLORS.len()].1).to_owned()
}

fn put(s: &mut App, x: One, fresh: Fresh) -> String {
    s.saver.write(Write::Calendar(x.kept.clone(), Some(fresh.body)));
    let name = x.kept.name.clone();
    s.apps.outside.all.push(x);
    name
}

pub fn change(s: &mut App, id: u64, f: impl FnOnce(&mut Kept)) {
    if let Some(x) = s.apps.outside.all.iter_mut().find(|x| x.kept.id == id) {
        f(&mut x.kept);
        s.saver.write(Write::Calendar(x.kept.clone(), None));
        crate::plug::events_changed(s);
    }
}

pub fn remove(s: &mut App, id: u64, tx: &mut Tx) {
    let Some(i) = s.apps.outside.all.iter().position(|x| x.kept.id == id) else { return };
    let x = s.apps.outside.all.remove(i);
    s.saver.write(Write::DropCalendar(id));
    crate::plug::events_changed(s);
    s.say(format!("{} removed. It is unchanged where it came from.", x.kept.name), Some(Undo::Outside(x.kept)), tx);
}

/// Puts back one that was removed. Its words are fetched again.
pub fn put_back(s: &mut App, kept: Kept) {
    let id = kept.id;
    s.saver.write(Write::Calendar(kept.clone(), None));
    s.apps.outside.all.push(One { kept, cal: None, days: BTreeMap::new(), busy: false, trouble: None, tried: 0, loaded: true });
    renew(s, id);
}

// With the notes.

impl App {
    /// The note that was made from an event, or that says the same.
    pub fn note_of(&self, x: &One, t: &Time) -> Option<&Head> {
        let e = x.event(t)?;
        let there = |h: &&Head| h.trashed.is_none();
        let made = self.apps.outside.made.get(&mark(e, t)).and_then(|id| self.note(*id)).filter(there);
        made.or_else(|| self.notes.iter().find(|h| h.trashed.is_none() && h.date == Some(t.start) && title(h).eq_ignore_ascii_case(&e.title)))
    }
}

/// What is on those days. One that has a note is left out where the note itself is there.
pub fn on(s: &App, from: i64, to: i64) -> Vec<(i64, &One, &Time)> {
    let mut out = Vec::new();
    for x in s.apps.outside.all.iter().filter(|x| !x.kept.off) {
        for (d, all) in x.days.range(from..=to) {
            for t in all {
                let shown = s.note_of(x, t).is_some_and(|h| h.date.is_some_and(|n| n.day == *d) && s.shown().has(h.space));
                if !shown { out.push((*d, x, t)) }
            }
        }
    }
    out
}

/// One of them, by the calendar, its place in there and the day it begins, when it is on `day`.
pub fn find(s: &App, of: u64, event: usize, start: i64, day: i64) -> Option<(&One, &Time)> {
    let x = s.apps.outside.all.iter().find(|x| x.kept.id == of && !x.kept.off)?;
    Some((x, x.days.get(&day)?.iter().find(|t| t.event == event && t.start.day == start)?))
}

/// Makes a note for an event, with its day, who is coming and where, or opens the one there is.
pub fn write(s: &mut App, id: u64, t: Time, tx: &mut Tx) {
    let Some(x) = s.apps.outside.all.iter().find(|x| x.kept.id == id) else { return };
    if let Some(h) = s.note_of(x, &t).map(|h| h.id) {
        return s.look_into(h, tx);
    }
    let Some(e) = x.event(&t) else { return };
    let mut blocks = vec![Data::new(Kind::Title, e.title.clone())];
    if !e.who.is_empty() {
        blocks.push(Data::new(Kind::Text, format!("With {}", e.who.join(", "))));
    }
    if !e.place.is_empty() {
        blocks.push(Data::new(Kind::Text, format!("At {}", e.place)));
    }
    blocks.push(Data::new(Kind::Text, ""));
    let mark = mark(e, &t);
    let place = (s.home(), None);
    let Some(note) = s.begin_note(place, blocks, |h| (h.date, h.times.long) = (Some(t.start), t.long()), tx) else { return };
    s.apps.outside.made.insert(mark, note);
    // Those whose note is gone are of no use.
    let all: Vec<String> = s.apps.outside.made.iter().filter(|(_, n)| s.note(**n).is_some()).map(|(k, n)| format!("{k:x} {n:x}")).collect();
    s.saver.write(Write::Setting(MADE, all.join("\n")));
}

/// For the pictures and the tests: a calendar that is there without asking anybody.
pub fn show(s: &mut App, kept: Kept, words: &[u8]) {
    s.apps.outside.read = true;
    look_first(s);
    let cal = ics::read(words).map(Arc::new);
    let days = cal.as_ref().map(|c| days(c, s.apps.outside.span)).unwrap_or_default();
    let now = when::now();
    s.apps.outside.all.push(One { kept: Kept { at: now, ..kept }, cal, days, busy: false, trouble: None, tried: now, loaded: true });
}

fn look_first(s: &mut App) {
    let today = when::today(s.offset);
    s.apps.outside.span = (today - AROUND, today + AROUND);
}
