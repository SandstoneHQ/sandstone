//! Our dates in somebody's own calendar: a private link that Google, Outlook or Apple asks for now and then.
//!
//! The server doesn't know how notes are put together, so while there is such a link the app sends the titles and days
//! of the notes with a date, and nothing else of them. Without a link nothing is sent, and the server forgets the list.

use rune::Tx;
use rune_json::{Value, json};

use super::outside::here;
use super::ics::moment;
use crate::app::App;
use crate::library::title;
use crate::store::{Head, Write};
use crate::when;
use crate::sync::line::Now;
use crate::sync::wire::Link;

/// The setting with the mark of what this device sent last.
const SENT: &str = "calendar-sent";
/// So long after a change it is sent, so that somebody who is typing a title sends it once.
const AFTER: f64 = 10.0;
/// As many as the server takes.
const MOST: usize = 20_000;

#[derive(Default)]
pub struct Ours {
    /// Something may have changed, and since when.
    pub late: Option<f64>,
    /// What was last sent from here, and whether that was read from the disk.
    sent: Option<String>,
    read: bool,
    busy: bool,
    /// As it was when somebody last looked: the version of the list, and the links.
    seen: Option<(u64, usize)>,
}

/// Whether the dates of this space may go to a calendar elsewhere. Somebody chose that on a device, and what the server says isn't enough.
fn goes(s: &App, space: crate::spaces::Id) -> bool {
    let all = &s.sync.held.dates;
    all.contains(&0) || s.shared(space).is_some_and(|x| all.contains(&x.id))
}

/// Every note with a day. A time is sent as the moment it is here, so nobody else has to know where that is.
pub fn dates(s: &App) -> Value {
    let aside = s.left_out(None);
    let mut all: Vec<&Head> = s.notes.iter().filter(|h| h.trashed.is_none() && !aside.has(h) && h.date.is_some() && goes(s, h.space)).collect();
    all.sort_by_key(|h| (h.date, h.id));
    // The newest are what somebody looks for.
    let skip = all.len().saturating_sub(MOST);
    // Of what comes back, all times from last year to the next. Whole years, so that what is sent isn't different every day.
    let year = when::date(when::today(s.offset)).0;
    let span = (when::day(year - 1, 1, 1).unwrap_or(0), when::day(year + 1, 12, 31).unwrap_or(0));
    let mut room = MOST;
    Value::from(all[skip..].iter().flat_map(|h| {
        let Some(d) = h.date else { return Vec::new() };
        let words: String = title(h).chars().take(300).collect();
        // Each time by itself: a rule would be an hour off for half of the year, because the clock here is set twice.
        let starts = if h.times.again() { h.times.starts(d, d.day.max(span.0), span.1.max(d.day)) } else { vec![d.day] };
        let starts: Vec<i64> = starts.into_iter().take(room.min(800)).collect();
        room -= starts.len();
        starts.into_iter().map(|day| {
            let mut v = vec![("note".to_owned(), Value::from(h.id.to_string())), ("title".to_owned(), Value::from(words.as_str())), ("day".to_owned(), Value::from(day))];
            v.extend(d.minute.map(|m| ("at".to_owned(), Value::from(moment(day * 86_400 + i64::from(m) * 60, &here)))));
            if h.times.long > 0 { v.push(("long".to_owned(), Value::from(i64::from(h.times.long)))) }
            if day != d.day { v.push(("again".to_owned(), Value::from(true))) }
            Value::from(v)
        }).collect()
    }).collect::<Vec<_>>())
}

pub fn links(s: &App) -> &[Link] {
    s.me().map_or(&[], |m| &m.links)
}

pub fn poll(s: &mut App, clock: f64, tx: &mut Tx) {
    let n = links(s).len();
    if n == 0 || s.sync.held.dates.is_empty() || s.is_client() || !s.me().is_some_and(|m| m.covered()) {
        s.apps.ours.seen = None;
        return;
    }
    // A device that is behind would send what was there before.
    if s.sync.now != Now::Here || s.sync.is_merging() || s.apps.ours.busy {
        return;
    }
    let now = Some((s.rows_version, n));
    if s.apps.ours.seen != now {
        s.apps.ours.seen = now;
        s.apps.ours.late.get_or_insert(clock + if s.apps.ours.read { AFTER } else { 1.0 });
    }
    let Some(at) = s.apps.ours.late else { return };
    if clock + 1e-4 < at {
        tx.wake_at(at);
        return;
    }
    s.apps.ours.late = None;
    if !std::mem::replace(&mut s.apps.ours.read, true) {
        s.apps.ours.sent = s.saver.hand().with(|x| x.setting(SENT)).ok().flatten();
    }
    send(s);
}

/// Sends them if they are not what was sent last. Another device sends the same, so nothing goes back and forth.
fn send(s: &mut App) {
    let all = dates(s);
    let who: String = links(s).iter().map(|l| format!("{} ", l.id)).collect();
    let mark = crate::sync::line::hash(format!("{who}{}", rune_json::to_string(&all).unwrap_or_default()).as_bytes());
    if s.apps.ours.sent.as_ref() == Some(&mark) {
        return;
    }
    s.apps.ours.busy = true;
    s.call("PUT", "/calendars/dates".into(), Some(json!({ "dates": all })), move |s, r, tx| {
        s.apps.ours.busy = false;
        match r {
            Ok(_) => {
                s.saver.write(Write::Setting(SENT, mark.clone()));
                s.apps.ours.sent = Some(mark);
                tx.request_poll();
            }
            // Nobody answers, or something is wrong there. It is tried again.
            Err(f) if f.code == 0 || f.code >= 500 || f.code == 429 => {
                let at = tx.clock() + 60.0;
                s.apps.ours.late = Some(at);
                tx.wake_at(at);
            }
            Err(_) => {}
        }
    });
}

/// Makes a link for all spaces, or for one.
pub fn make(s: &mut App, space: Option<i64>) {
    s.call("POST", "/calendars".into(), Some(json!({ "space": space.unwrap_or(0).to_string() })), move |s, r, tx| {
        super::connect::made(s, r.as_ref().err().map(|f| f.words.clone()));
        if let Ok(v) = r {
            // The server tells it too, a moment later.
            let l = Link { id: crate::sync::wire::id(&v, "id"), space, url: crate::sync::wire::text(&v, "url") };
            if let Some(m) = s.sync.me.as_mut() {
                m.links.retain(|x| x.id != l.id);
                m.links.push(l);
            }
            choose(s, space, true);
            tx.request_poll();
        }
    });
}

fn choose(s: &mut App, space: Option<i64>, yes: bool) {
    let space = space.unwrap_or(0);
    if yes { s.sync.held.dates.insert(space); } else { s.sync.held.dates.remove(&space); }
    s.with_keys(move |db, me| crate::sync::keys::dates(db, me, space, yes));
}

pub fn unmake(s: &mut App, id: i64) {
    s.call("DELETE", format!("/calendars/{id}"), None, move |s, r, tx| match r {
        Ok(_) => {
            let space = links(s).iter().find(|l| l.id == id).map(|l| l.space);
            if let Some(m) = s.sync.me.as_mut() { m.links.retain(|x| x.id != id) }
            if let Some(space) = space.filter(|x| !links(s).iter().any(|l| l.space == *x)) { choose(s, space, false) }
            s.say("Nobody can use that link any more", None, tx);
        }
        Err(f) => s.say(f.words, None, tx),
    });
}
