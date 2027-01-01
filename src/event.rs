//! An event on the screen: which time of it is looked at, the windows that say how long it goes on, how it comes back and when it
//! reminds, and what happens when only one of its times is changed. What all of that means is in `times.rs`.

use rune::{El, TextEdit, Tx, col, el, icon, row, text};

use crate::app::App;
use crate::details::{self, Dating};
use crate::doc::{Changes, new_id};
use crate::drag::{self, What};
use crate::library::{Undo, title};
use crate::menu::{line, sheet};
use crate::plan::{self, Every};
use crate::popup::{self, At, Menu, act, list};
use crate::store::{Head, Save};
use crate::theme::{self, Theme};
use crate::times::{Remind, Times};
use crate::when::{self, Date};
use crate::{icons, ui};

/// What a change is for, of an event that comes back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Which {
    #[default]
    One,
    After,
    All,
}

impl Which {
    pub const ALL: [(Which, &'static str); 3] = [(Which::One, "Only this one"), (Which::After, "This and all after it"), (Which::All, "All of them")];
}

/// What waits for somebody to say which of them they mean.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wish {
    /// To another day, so many later, and to this hour, or to none, when it was let go on one.
    Move(i64, Option<Option<u16>>),
    /// So many minutes long.
    Long(u32),
    Trash,
}

/// Opens an event at the time that begins on `start`.
pub fn look(s: &mut App, id: u64, start: Option<i64>, tx: &mut Tx) {
    s.look_into(id, tx);
    s.time = start.map(|d| (id, d));
}

/// Something in a month that can be taken to another day. `picked` is the day it was taken from, of one that goes on for days.
pub fn source(t: Theme, e: El, id: u64, start: i64, picked: i64, name: String) -> El {
    drag::source_at(t, e, What::Note(id), Some((start, picked)), move |_| name.clone())
}

/// The time of it that is looked at. When nobody chose one it is the next, or the first when all are over.
pub fn shown(s: &App, h: &Head) -> Option<Date> {
    let d = h.date?;
    if !h.times.again() { return Some(d) }
    s.time.filter(|x| x.0 == h.id && h.times.on(d, x.1) == Some(x.1)).map(|x| Date { day: x.1, ..d }).or_else(|| next(s, h))
}

/// The time of it that comes next, or the first when all are over.
pub fn next(s: &App, h: &Head) -> Option<Date> {
    let d = h.date?;
    Some(if h.times.again() { Date { day: h.times.next(d, when::today(s.offset)).unwrap_or(d.day), ..d } } else { d })
}

/// Whether a change has to ask which of its times are meant: it comes back, and one of them was opened.
pub fn asks(s: &App, id: u64) -> Option<i64> {
    let h = s.note(id).filter(|h| h.times.again() && h.trashed.is_none())?;
    let (_, start) = s.time.filter(|x| x.0 == id)?;
    h.times.on(h.date?, start).filter(|x| *x == start)
}

/// Whether anything comes before this one.
fn is_first(h: &Head, d: Date, start: i64) -> bool { h.times.starts(d, d.day, start - 1).iter().all(|x| *x >= start) }

/// Changes when an event is, for the times that are meant. Gives the note that has them now, which is a new one when only some are.
pub fn change(s: &mut App, id: u64, start: i64, which: Which, f: impl FnOnce(&mut Date, &mut Times), tx: &mut Tx) -> Option<u64> {
    let h = s.note(id)?.clone();
    let first = h.date?;
    let which = if !h.times.again() || which == Which::After && is_first(&h, first, start) { Which::All } else { which };
    let mut date = Date { day: start, ..first };
    if which == Which::All {
        let mut times = h.times.clone();
        f(&mut date, &mut times);
        let by = date.day - start;
        let was = s.place(id, |h| {
            h.date = Some(Date { day: first.day + by, ..date });
            h.times = if by == 0 { times } else { times.moved(by as i32, first.day + by) };
        });
        crate::back::note(s, was, "Changed a date");
        if s.time.is_some_and(|x| x.0 == id) { s.time = Some((id, date.day)) }
        return Some(id);
    }
    if !s.may_edit(&h) || !s.may_add(h.space, h.folder) { s.refuse(); return None }
    let mut times = if which == Which::One { Times { long: h.times.long, remind: h.times.remind, ..Times::default() } } else {
        Times { skip: h.times.skip.iter().copied().filter(|d| i64::from(*d) >= start).collect(), ..h.times.clone() }
    };
    f(&mut date, &mut times);
    if date.day != start && which == Which::After { times = times.moved((date.day - start) as i32, date.day) }
    let made = split(s, &h, start, which, date, times, tx)?;
    let words = match which { Which::One => format!("Only {} was changed", when::day_words(start, when::today(s.offset))), _ => format!("Changed from {} on", when::day_words(start, when::today(s.offset))) };
    s.say(words, undo(s, &h, made), tx);
    Some(made)
}

fn undo(s: &App, was: &Head, made: u64) -> Option<Undo> {
    let new = Head { trashed: Some(when::now()), ..s.note(made)?.clone() };
    Some(Undo::notes(vec![was.clone(), new]))
}

/// Takes one time, or it and all after it, out of an event, and makes a note of its own with the same words. What was already said there
/// about who does what stays where it was.
fn split(s: &mut App, h: &Head, start: i64, which: Which, date: Date, times: Times, tx: &mut Tx) -> Option<u64> {
    s.save_now();
    let written = match s.saver.hand().load(h.id) {
        Ok(all) => crate::templates::clean(all, s.wall().day()),
        Err(e) => { s.say(format!("{} could not be read: {e}", title(h)), None, tx); return None }
    };
    leave_out(s, h.id, start, which);
    let now = when::now();
    let head = Head {
        id: new_id(), title: h.title.clone(), preview: h.preview.clone(), created: now, edited: now, folder: h.folder, space: h.space, tags: h.tags.clone(), people: h.people.clone(),
        status: h.status.clone(), place: h.place, picture: h.picture, date: Some(date), times, ..Head::default()
    };
    let made = head.id;
    s.notes.insert(0, head.clone());
    s.saver.save(Save { head, changes: Changes { written, removed: Vec::new() } });
    s.saver.index();
    s.relist();
    s.plugs.put_date(crate::pieces::Mark::Note(made), i32::try_from(date.day).ok()?);
    if s.chosen() == Some(h.id) && s.peek.is_some() { s.swap(made) }
    if s.time.is_some_and(|x| x.0 == h.id) { s.time = Some((made, date.day)) }
    Some(made)
}

fn leave_out(s: &mut App, id: u64, start: i64, which: Which) -> Option<Head> {
    let day = i32::try_from(start).ok()?;
    s.place(id, |h| match which {
        Which::One => { h.times.skip.push(day); h.times.skip.sort_unstable(); h.times.skip.dedup() }
        Which::After => h.times.until = Some(day - 1),
        Which::All => {}
    })
}

/// To the Trash. One that comes back asks which of its times are meant.
pub fn trash(s: &mut App, id: u64, at: At, tx: &mut Tx) {
    match asks(s, id) {
        Some(start) => popup::open(s, Menu::Times { id, start, wish: Wish::Trash, at }, tx),
        None => s.trash(id, tx),
    }
}

/// An event was let go on another day, or at an hour of one. A month doesn't say an hour, and the days over the hours of a week say that
/// it has none.
pub fn dropped(s: &mut App, id: u64, time: Option<(i64, i64)>, day: i64, hour: Option<Option<u16>>, at: At, tx: &mut Tx) {
    let Some((d, times)) = s.note(id).and_then(|h| Some((h.date?, h.times.clone()))) else {
        // It had none until now.
        let date = Date { day, minute: hour.flatten() };
        let was = s.place(id, |h| h.date = Some(date));
        return s.say(moved(s, date), was.map(|w| Undo::notes(vec![w])), tx);
    };
    let (start, picked) = time.unwrap_or((d.day, d.day));
    let by = day - picked;
    let (mut date, mut now) = (d, times.clone());
    date.day += by;
    put_hour(&mut date, &mut now, hour);
    if (date, &now) == (d, &times) { return }
    s.time = Some((id, start));
    if asks(s, id).is_some() { return popup::open(s, Menu::Times { id, start, wish: Wish::Move(by, hour), at }, tx) }
    let was = s.place(id, |h| (h.date, h.times) = (Some(date), now));
    s.say(moved(s, date), was.map(|w| Undo::notes(vec![w])), tx);
}

/// All day and by the hour count differently: days stay days, and what is left of a day is gone without an hour.
fn put_hour(d: &mut Date, t: &mut Times, hour: Option<Option<u16>>) {
    let Some(minute) = hour else { return };
    if d.minute.is_some() != minute.is_some() { t.long = t.long / 1440 * 1440 }
    d.minute = minute;
}

/// Its lower edge was pulled in a week, so it goes on for so many minutes.
pub fn stretched(s: &mut App, id: u64, start: i64, long: u32, at: At, tx: &mut Tx) {
    let Some((d, was)) = s.note(id).and_then(|h| Some((h.date?, h.times.long))) else { return };
    if was == long { return }
    s.time = Some((id, start));
    if asks(s, id).is_some() { return popup::open(s, Menu::Times { id, start, wish: Wish::Long(long), at }, tx) }
    let was = s.place(id, |h| h.times.long = long);
    let hours = Times { long, ..Times::default() }.hours(d).unwrap_or_default();
    s.say(format!("Now {hours}"), was.map(|w| Undo::notes(vec![w])), tx);
}

fn moved(s: &App, d: Date) -> String { format!("Moved to {}", when::date_words(d, when::today(s.offset))) }

/// "Fri 1 Jan", "Fri 1 Jan, 14:00 to 15:00".
pub fn words(day: i64, hour: Option<(u16, u32)>, today: i64) -> String {
    Times { long: hour.map_or(0, |h| h.1), ..Times::default() }.words(Date { day, minute: hour.map(|h| h.0) }, today)
}

/// What was typed for an event at an hour that somebody pressed. What the words say about when counts more.
pub fn read_at(line: &str, day: i64, hour: Option<(u16, u32)>, offset: i64) -> (String, Date, Times) {
    let (name, mut date, mut times) = read(line, day, offset);
    if let Some((minute, long)) = hour && date.minute.is_none() && times.long == 0 { (date.minute, times.long) = (Some(minute), long) }
    (name, date, times)
}

/// Does what waited, for the times that somebody chose.
fn chosen(s: &mut App, id: u64, start: i64, which: Which, wish: Wish, tx: &mut Tx) {
    let Some(was) = s.note(id).cloned() else { return };
    let today = when::today(s.offset);
    match wish {
        Wish::Move(by, hour) => {
            let mut to = None;
            let Some(made) = change(s, id, start, which, |d, t| { d.day += by; put_hour(d, t, hour); to = Some(*d) }, tx) else { return };
            if let Some(to) = to && made == id { s.say(format!("All of them were moved, this one to {}", when::date_words(to, today)), Some(Undo::notes(vec![was])), tx) }
        }
        Wish::Long(long) => {
            let mut hours = None;
            let Some(made) = change(s, id, start, which, |d, t| { t.long = long; hours = t.hours(*d) }, tx) else { return };
            if let Some(hours) = hours && made == id { s.say(format!("All of them are now {hours}"), Some(Undo::notes(vec![was])), tx) }
        }
        Wish::Trash => {
            let first = was.date.is_some_and(|d| is_first(&was, d, start));
            if which == Which::All || which == Which::After && first {
                if s.peek.is_some() && s.chosen() == Some(id) { crate::peek::close(s, tx) }
                return s.trash(id, tx);
            }
            if s.peek.is_some() && s.chosen() == Some(id) { crate::peek::close(s, tx) }
            let old = leave_out(s, id, start, which);
            let day = when::day_words(start, today);
            let words = if which == Which::One { format!("{} on {day} was deleted", title(&was)) } else { format!("{} ends before {day}", title(&was)) };
            s.say(words, old.map(|w| Undo::notes(vec![w])), tx);
        }
    }
}

/// Which of its times are meant.
pub fn which_menu(s: &App, t: Theme, id: u64, start: i64, wish: Wish) -> Option<El> {
    let h = s.note(id)?;
    let today = when::today(s.offset);
    let day = when::day_words(start, today);
    // The days are what to read here, so a long name leaves room for them.
    let name = crate::remind::brief(title(h));
    let minute = h.date.and_then(|d| d.minute);
    let head = match wish {
        Wish::Move(by, hour) => format!("Move {name} from {day} to {}", when::date_words(Date { day: start + by, minute: hour.flatten().or(minute.filter(|_| hour.is_none())) }, today)),
        Wish::Long(long) => format!("{name} on {day} from {}", Times { long, ..Times::default() }.hours(Date { day: start, minute }).unwrap_or_default()),
        Wish::Trash => format!("Delete {name} on {day}"),
    };
    let rows = Which::ALL.into_iter().map(|(which, name)| {
        let key = format!("which{}", which as u8);
        act(key, match which { Which::One => &icons::CALENDAR, Which::After => &icons::RIGHT, Which::All => &icons::RENEW }, name, t, move |s: &mut App, tx: &mut Tx| chosen(s, id, start, which, wish, tx))
    });
    Some(list(t, &head).w(280.0).child(text(head.clone()).font(theme::UI_ON).color(t.ink).w_full().px(10.0).pt(7.0).pb(6.0).wrap().max_lines(3)).child(line(t)).children(rows))
}

// The window for when it is.

/// What the date window of a note begins with.
pub fn dating(s: &App, h: &Head) -> Dating {
    let d = shown(s, h);
    let mut out = Dating::of(d, when::today(s.offset));
    out.end = TextEdit::new(end_words(s, h));
    out.start = d.map(|d| d.day).filter(|_| h.times.again());
    out.which = if s.time.is_some_and(|x| x.0 == h.id) { Which::One } else { Which::All };
    out
}

/// "11:30", "Sun 3 Jan", or "Sat 2 Jan 01:00" when it goes on over midnight.
fn end_words(s: &App, h: &Head) -> String {
    let today = when::today(s.offset);
    let Some(d) = shown(s, h) else { return String::new() };
    match h.times.end(d) {
        Some(Date { day, minute: Some(m) }) if day == d.day => when::clock(m),
        Some(e) => when::date_words(e, today).replace(',', ""),
        None => String::new(),
    }
}

/// How long it goes on, from what was typed about its end: "11:30", "1 hour", "3 days", "Sun 3 Jan". None when that isn't clear.
pub fn read_end(words: &str, d: Date, today: i64) -> Option<u32> {
    let words = words.trim();
    if words.is_empty() { return Some(0) }
    let fits = |n: i64| u32::try_from(n).ok().filter(|n| *n > 0 && i64::from(*n) <= crate::times::LONGEST * i64::from(crate::times::DAY));
    if let Some(n) = read_length(words) {
        return match d.minute {
            Some(_) => fits(n),
            // Three days are two more than the first.
            None => (n % 1440 == 0 && n > 0).then(|| (n - 1440) as u32),
        };
    }
    let Some(from) = d.minute else {
        let last = when::read_day(words, today)?;
        return if last == d.day { Some(0) } else { fits((last - d.day) * 1440) };
    };
    if let Some(m) = when::read_time(words) {
        let n = i64::from(m) - i64::from(from);
        // At the same time or earlier is the day after.
        return fits(if n <= 0 { n + 1440 } else { n });
    }
    let (day, time) = match words.rsplit_once([' ', ',']) {
        Some((day, time)) if let Some(m) = when::read_time(time).filter(|_| time.contains(':') || time.ends_with('m')) => (when::read_day(day, today)?, m),
        _ => (when::read_day(words, today)?, from),
    };
    fits((day - d.day) * 1440 + i64::from(time) - i64::from(from))
}

/// "90 min", "1.5 hours", "1h 30m", "2 days", in minutes.
pub(crate) fn read_length(words: &str) -> Option<i64> {
    let mut all = 0.0;
    let words = words.to_lowercase();
    let mut rest = words.trim();
    while !rest.is_empty() {
        let n = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).filter(|n| *n > 0)?;
        let much: f64 = rest[..n].parse().ok()?;
        rest = rest[n..].trim_start();
        let e = rest.find(|c: char| !c.is_alphabetic()).unwrap_or(rest.len());
        all += much * match &rest[..e] { "m" | "min" | "mins" | "minute" | "minutes" => 1.0, "h" | "hr" | "hrs" | "hour" | "hours" => 60.0, "d" | "day" | "days" => 1440.0, "week" | "weeks" => 10_080.0, _ => return None };
        rest = rest[e..].trim_start_matches([' ', ',']);
        rest = rest.strip_prefix("and ").unwrap_or(rest);
    }
    (all >= 1.0 && all < 1e6).then_some(all.round() as i64)
}

/// "10 every week" is an end and how it comes back.
fn apart(after: &str, now: plan::Now) -> (&str, Option<Every>) {
    let every = plan::read(&format!("x {after}"), now, &[]).and_then(|x| x.plan.every).filter(|e| !e.after());
    let cut = after.char_indices().map(|x| x.0).find(|i| after.get(*i..).is_some_and(|w| { let w = w.to_lowercase(); ["every", "daily", "weekly", "monthly", "yearly"].iter().any(|x| w.starts_with(x)) }));
    match (every, cut) { (Some(e), Some(cut)) => (after[..cut].trim().trim_end_matches(','), Some(e)), _ => (after.trim(), None) }
}

/// The same with how it comes back, from the first day that fits.
fn begun(name: String, date: Date, times: Times, every: Option<Every>) -> (String, Date, Times) {
    let every = every.or(times.every);
    let day = every.and_then(|e| Some(i64::from(e.first(i32::try_from(date.day).ok()?)))).unwrap_or(date.day);
    (name, Date { day, ..date }, Times { every, ..times })
}

/// What was typed for a new event on `day`: "Lunch with Ana 13:00 to 14:30", "Standup every Monday 9:00", "Lisbon 2 Jan to 5 Jan".
pub fn read(words: &str, day: i64, offset: i64) -> (String, Date, Times) {
    // Said without a day, an hour is on the day that was pressed.
    let now = plan::Now { at: day * 86_400 - offset, offset };
    let say = |words: &str| plan::read(words, now, &[]).filter(|x| !x.plan.every.is_some_and(Every::after) && !words[..x.at].trim().is_empty()).map(|x| {
        let date = Date { day: x.plan.day.map_or(day, i64::from), minute: x.plan.minute };
        (words[..x.at].trim_end_matches(|c: char| c.is_whitespace() || c == ',').trim().to_owned(), date, Times { every: x.plan.every, ..Times::default() })
    });
    let words = words.trim();
    // "for 3 days", "18:00 90 min" and "Lisbon 3 days" say how long it goes on. "every 3 days" and "in 3 days" are something else.
    let mut long: Vec<(usize, usize)> = words.rfind(" for ").map(|i| (i, i + 5)).into_iter().collect();
    long.extend(words.char_indices().filter(|(i, c)| c.is_ascii_digit() && words[..*i].ends_with(' ')).map(|(i, _)| (i - 1, i)).filter(|(a, _)| {
        let last = words[..*a].split_whitespace().next_back().unwrap_or_default().to_lowercase();
        !["every", "in", "after", "within", "last", "next", "past", "first", "for", "of", "the", "to", "until", "at", "and", "or"].contains(&last.as_str()) && !last.ends_with(|c: char| c.is_ascii_digit() && !words[..*a].contains(':'))
    }));
    let long = long.into_iter().filter_map(|(a, b)| {
        let (after, every) = apart(&words[b..], now);
        let n = read_length(after)?;
        let before = words[..a].trim();
        let (name, date, times) = say(before).or_else(|| (!before.is_empty() && n % 1440 == 0).then(|| (before.to_owned(), Date { day, minute: None }, Times::default())))?;
        Some((a, begun(name, date, Times { long: read_end(after, date, day).filter(|n| *n > 0)?, ..times }, every)))
    });
    // The last "to" or dash that has a start before it and an end after it.
    let ends = [" to ", " until ", "\u{2013}", " - ", "-"].into_iter().filter_map(|by| words.rfind(by).map(|i| (i, i + by.len()))).filter_map(|(a, b)| {
        let (before, after) = (words[..a].trim_end(), words[b..].trim());
        let (name, date, times) = say(before)?;
        let (after, every) = apart(after, now);
        let long = read_end(after, date, day).filter(|n| *n > 0 && !after.is_empty())?;
        Some((a, begun(name, date, Times { long, ..times }, every)))
    }).chain(long).max_by_key(|x| x.0);
    ends.map(|x| x.1).or_else(|| say(words)).unwrap_or_else(|| (words.to_owned(), Date { day, minute: None }, Times::default()))
}

/// Takes a day and an hour from the window.
pub fn set(s: &mut App, id: u64, date: Date, tx: &mut Tx) {
    let Some(Menu::Date { d, .. }) = &s.menu else { return };
    let (start, which) = (d.start, d.which);
    if s.note(id).is_some_and(|h| h.date.is_none()) { s.set_date(id, Some(date)); return refresh(s, id) }
    apply(s, id, start, which, move |d, t| {
        // All day and by the hour count differently: days stay days.
        if d.minute.is_some() != date.minute.is_some() { t.long = t.long / 1440 * 1440 }
        *d = date;
    }, tx);
}

fn set_end(s: &mut App, tx: &mut Tx) {
    let today = when::today(s.offset);
    let Some(Menu::Date { id, d, .. }) = &s.menu else { return };
    let (id, start, which, words) = (*id, d.start, d.which, d.end.text.clone());
    let Some(at) = s.note(id).and_then(|h| shown(s, h)) else { return };
    let Some(long) = read_end(&words, at, today) else { return };
    apply(s, id, start, which, move |_, t| t.long = long, tx);
}

fn apply(s: &mut App, id: u64, start: Option<i64>, which: Which, f: impl FnOnce(&mut Date, &mut Times), tx: &mut Tx) {
    let Some(first) = s.note(id).and_then(|h| h.date) else { return };
    let Some(now) = change(s, id, start.unwrap_or(first.day), which, f, tx) else { return };
    if now != id && let Some(Menu::Date { id, .. }) = &mut s.menu { *id = now }
    refresh(s, now);
}

/// The window goes on with what the event is now. What is being typed stays.
fn refresh(s: &mut App, id: u64) {
    let Some(h) = s.note(id) else { return };
    let (at, again, end) = (shown(s, h), h.times.again(), end_words(s, h));
    if let Some(Menu::Date { d, .. }) = &mut s.menu {
        (d.start, d.which) = (at.map(|x| x.day).filter(|_| again), if again { d.which } else { Which::All });
        if !d.end.focused { d.end = TextEdit::new(end) }
    }
}

/// A day was pressed while the end is written: it is the last one.
pub fn pressed_end(s: &mut App, day: i64, tx: &mut Tx) -> bool {
    let today = when::today(s.offset);
    let Some(Menu::Date { id, d, .. }) = &s.menu else { return false };
    if !d.end.focused { return false }
    let Some(at) = s.note(*id).and_then(|h| shown(s, h)).filter(|x| x.day <= day) else { return false };
    let words = match at.minute { Some(m) => format!("{} {}", when::day_words(day, today), when::clock(s.note(*id).and_then(|h| h.times.end(at)).and_then(|e| e.minute).unwrap_or(m))), None => when::day_words(day, today) };
    if let Some(Menu::Date { d, .. }) = &mut s.menu { d.end = ui::typing(&words) }
    set_end(s, tx);
    true
}

/// Whether it is something that happens, and not a card that has to be done by then.
pub fn happens(s: &App, h: &Head) -> bool { h.date.is_some() && (details::date_name(s, h) == "Date" || !h.times.is_none()) }

pub fn date_menu(s: &App, t: Theme, id: u64, d: &Dating) -> El {
    let Some(h) = s.note(id) else { return sheet(t) };
    let (now, today) = (shown(s, h), when::today(s.offset));
    let (name, off) = if details::date_name(s, h) == "Due date" { ("Due date", "Remove due date") } else { ("Date", "Remove date") };
    let days = now.map(|x| (x.day, x.day + h.times.over(x)));
    let happens = happens(s, h);
    let which = d.start.filter(|_| h.times.again()).map(|start| {
        col().w_full().gap(4.0).child(ui::small(t, format!("Change {}", when::day_words(start, today))))
            .child(col().w_full().role("radiogroup").label("Which of them to change").children(Which::ALL.into_iter().map(|(w, name)| {
                let on = d.which == w;
                let ring = el().size(16.0, 16.0).radius(8.0).center().border(1.5, if on { t.ink } else { t.soft.alpha(0.75) }).children(on.then(|| el().size(8.0, 8.0).radius(4.0).fill(t.ink)));
                row().key(format!("which{}", w as u8)).w_full().h(t.tall(28.0)).px(6.0).ml(-6.0).gap(9.0).items_center().radius(6.0).hover_fill(t.wash).cursor(rune::Cursor::Pointer).role("radio").checked(on).label(name).focusable(true).focus_ring(2.0, 0.0, t.ink)
                    .preserve_focus_on_press(true).on_press(move |s: &mut App| if let Some(Menu::Date { d, .. }) = &mut s.menu { d.which = w })
                    .child(ring).child(text(name).font(theme::UI).color(t.ink))
            })))
            .child(el().w_full().pt(8.0).child(rule(t)))
    });
    let unclear = !d.end.text.trim().is_empty() && now.is_some_and(|x| read_end(&d.end.text, x, today).is_none());
    let hour = now.is_some_and(|x| x.minute.is_some());
    let ends = happens.then(|| {
        let field = ui::input(&d.end, "end", if hour { "11:30, or 1 hour" } else { "The same day" }, t)
            .on_edit_opt(|s: &mut App| match &mut s.menu { Some(Menu::Date { d, .. }) => Some(&mut d.end), _ => None })
            .on_input_change(set_end).on_submit(popup::close);
        col().w_full().gap(6.0).child(row().w_full().gap(8.0).items_center().child(text("Ends").font(theme::UI).color(t.soft).w(40.0)).child(ui::boxed(t, None, d.end.focused, field).grow(1.0).min_w(0.0)))
            .children(unclear.then(|| ui::small(t, if hour { "Try 11:30, 1 hour or Sun 3 Jan 12:00. It has to be after the start" } else { "Try Sun 3 Jan or 3 days. It has to be after the first day" }).wrap()))
    });
    let more = |key: &'static str, i: &'static rune::Icon, name: &'static str, value: String, open: fn(&mut App, u64, At, &mut Tx)| {
        row().key(key).w_full().h(t.tall(34.0)).px(8.0).gap(9.0).items_center().radius(7.0).hover_fill(t.wash).cursor(rune::Cursor::Pointer).role("button").label(format!("{name}, {value}")).focusable(true).focus_ring(2.0, -1.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| { let at = at_of(s); open(s, id, at, tx) })
            .child(icon(i, 16.0).color(t.soft)).child(text(name).font(theme::UI).color(t.ink))
            .child(row().grow(1.0).min_w(0.0).justify_end().child(text(value).font(theme::UI).color(t.soft).min_w(0.0).truncate())).child(icon(&icons::RIGHT, 14.0).color(t.soft))
    };
    let rest = happens.then(|| col().w_full().gap(10.0).child(rule(t)).child(col().mx(-8.0).gap(2.0)
        .child(more("d-every", &icons::RENEW, "Repeats", every_words(s, h), repeat))
        .child(more("d-remind", &icons::BELL, "Reminder", h.times.remind.words(hour), bell))));
    details::small(t, 300.0, name).children(which).child(details::calendar(s, t, d, days, true, ends)).children(rest)
        .children(now.is_some().then(|| ui::plain(t, "no-date", off).w_full().on_press(move |s: &mut App, tx: &mut Tx| {
            popup::close(s, tx);
            let was = s.place(id, |h| (h.date, h.times) = (None, Times::default()));
            crate::back::note(s, was, "Removed a date");
        })))
}

/// Where the window that is open hangs, for the one that takes its place.
fn at_of(s: &App) -> At {
    match &s.menu { Some(Menu::Date { at, .. } | Menu::Repeat { at, .. } | Menu::Bell { at, .. }) => at.clone(), _ => At::Key("date".into()) }
}

/// "Never", or "Every Friday until 26 Feb".
pub fn every_words(s: &App, h: &Head) -> String { h.times.every_words(when::today(s.offset)).unwrap_or_else(|| "Never".into()) }

// How it comes back.

/// What is typed about that.
pub struct Often {
    pub every: TextEdit,
    pub until: TextEdit,
}

pub fn repeat(s: &mut App, id: u64, at: At, tx: &mut Tx) {
    let Some(h) = s.note(id).filter(|h| h.date.is_some()) else { return };
    let still = TextEdit::new;
    let o = Often { every: still(h.times.every.filter(|e| h.date.is_some_and(|d| !often(d.day).contains(e))).map(Every::words).unwrap_or_default()), until: still(h.times.until.map(|d| when::day_words(i64::from(d), when::today(s.offset))).unwrap_or_default()) };
    popup::open(s, Menu::Repeat { id, at, o }, tx);
}

/// All of them come back like this. The first is on the first day that fits.
fn set_every(s: &mut App, id: u64, e: Option<Every>) {
    let was = s.place(id, |h| {
        h.times.every = e;
        match (e, &mut h.date) {
            (Some(e), Some(d)) => if let Ok(day) = i32::try_from(d.day) { d.day = i64::from(e.first(day)) },
            _ => (h.times.until, h.times.skip) = (None, Vec::new()),
        }
        // What was left out of the old days says nothing about the new ones.
        if e.is_some() { h.times.skip.clear() }
    });
    crate::back::note(s, was, "Changed when it repeats");
}

fn typed_every(s: &mut App) {
    let Some(Menu::Repeat { id, o, .. }) = &s.menu else { return };
    let (id, said) = (*id, o.every.text.trim().to_owned());
    let Some(from) = s.note(id).and_then(|h| i32::try_from(h.date?.day).ok()) else { return };
    let e = plan::read_every(&said, from).filter(|e| !e.after());
    // An empty field says nothing: what was chosen in the list stays.
    if e.is_some() && s.note(id).is_some_and(|h| h.times.every != e) { set_every(s, id, e) }
}

fn typed_until(s: &mut App) {
    let today = when::today(s.offset);
    let Some(Menu::Repeat { id, o, .. }) = &s.menu else { return };
    let (id, said) = (*id, o.until.text.trim().to_owned());
    let Some(first) = s.note(id).and_then(|h| h.date).map(|d| d.day) else { return };
    let day = when::read_day(&said, today).filter(|d| *d >= first).and_then(|d| i32::try_from(d).ok());
    if said.is_empty() || day.is_some() {
        let was = s.place(id, |h| h.times.until = day);
        crate::back::note(s, was, "Changed when it repeats");
    }
}

/// What people choose most, for something that begins on `day`.
fn often(day: i64) -> [Every; 6] {
    let ((_, m, n), weekday) = (when::date(day), when::weekday(day));
    [Every::Days(1), Every::Weeks(1, 0b001_1111), Every::Weeks(1, 1 << weekday), Every::Weeks(2, 1 << weekday), Every::Months(1, n as u8), Every::Years(1, m as u8, n as u8)]
}

pub fn repeat_menu(s: &App, t: Theme, id: u64, o: &Often) -> Option<El> {
    let h = s.note(id)?;
    let d = h.date?;
    let from = i32::try_from(d.day).ok()?;
    let often = often(d.day);
    let pick = |key: String, name: String, on: bool, e: Option<Every>| {
        row().key(key).w_full().h(t.row(32.0)).px(10.0).gap(11.0).items_center().radius(8.0).hover_fill(t.chosen).cursor(rune::Cursor::Pointer).role("radio").checked(on).label(name.clone()).focusable(true).focus_ring(2.0, -2.0, t.ink).preserve_focus_on_press(true)
            .on_press(move |s: &mut App| {
                set_every(s, id, e);
                if let Some(Menu::Repeat { o, .. }) = &mut s.menu {
                    o.every = TextEdit::default();
                    if e.is_none() { o.until = TextEdit::default() }
                }
            })
            .child(text(name).font(t.ui()).color(t.ink).grow(1.0).min_w(0.0).truncate()).children(on.then(|| icon(&icons::CHECK, 15.0).color(t.soft)))
    };
    let field = ui::input(&o.every, "every", "Or write every 3 weeks", t)
        .on_edit_opt(|s: &mut App| match &mut s.menu { Some(Menu::Repeat { o, .. }) => Some(&mut o.every), _ => None }).on_input_change(|s: &mut App, _: &mut Tx| typed_every(s)).on_submit(popup::close);
    let unclear = !o.every.text.trim().is_empty() && plan::read_every(&o.every.text, from).is_none_or(Every::after);
    let until = h.times.again().then(|| {
        let field = ui::input(&o.until, "until", "No last day", t)
            .on_edit_opt(|s: &mut App| match &mut s.menu { Some(Menu::Repeat { o, .. }) => Some(&mut o.until), _ => None }).on_input_change(|s: &mut App, _: &mut Tx| typed_until(s)).on_submit(popup::close);
        let today = when::today(s.offset);
        let wrong = !o.until.text.trim().is_empty() && when::read_day(&o.until.text, today).is_none_or(|x| x < d.day);
        col().w_full().gap(6.0).child(row().w_full().gap(8.0).items_center().child(text("Last day").font(theme::UI).color(t.soft).w(64.0)).child(ui::boxed(t, None, o.until.focused, field).grow(1.0).min_w(0.0)))
            .children(wrong.then(|| ui::small(t, "Try 26 Feb or in 3 months. It has to be after the first one").wrap()))
    });
    Some(details::small(t, 300.0, "Repeats")
        .child(row().w_full().gap(6.0).items_center().child(back(t, id)).child(text("Repeats").font(theme::UI_STRONG).color(t.ink).grow(1.0))
            // Somebody looks at one of them, and the days to choose from are counted from the first.
            .children(h.times.again().then(|| { let today = when::today(s.offset); ui::small(t, format!("{} {}", if d.day >= today { "From" } else { "Since" }, when::day_words(d.day, today))) })))
        .child(col().w_full().mx(-6.0).role("radiogroup").label("How often").child(pick("every-no".into(), "Never".into(), h.times.every.is_none(), None))
            .children(often.into_iter().enumerate().map(|(i, e)| pick(format!("every{i}"), e.words(), h.times.every == Some(e), Some(e)))))
        .child(ui::boxed(t, Some(&icons::RENEW), o.every.focused, field))
        .children(unclear.then(|| ui::small(t, "Try every friday, 2 weeks or the last day of the month").wrap()))
        .children(until))
}

fn rule(t: Theme) -> El { el().w_full().h(1.0).fill(t.hair) }

fn back(t: Theme, id: u64) -> El {
    crate::list::tool("to-date", &icons::BACK, "Back to the date", t).ml(-6.0).on_press(move |s: &mut App, tx: &mut Tx| { let at = at_of(s); details::date(s, id, at, tx) })
}

// When it reminds.

pub fn bell(s: &mut App, id: u64, at: At, tx: &mut Tx) { popup::open(s, Menu::Bell { id, at }, tx) }

pub fn bell_menu(s: &App, t: Theme, id: u64) -> Option<El> {
    let h = s.note(id)?;
    let hour = h.date?.minute.is_some();
    let usual = if hour { Remind::Before(crate::times::USUAL) } else { Remind::Before(0) };
    let now = if h.times.remind == Remind::Usual { usual } else { h.times.remind };
    let mut all: Vec<Remind> = if hour { [0, 5, 10, 30, 60, 120, 1440].map(Remind::Before).to_vec() } else { [0, 1440, 2880, 10_080].map(Remind::Before).to_vec() };
    if !all.contains(&now) && now != Remind::Never { all.push(now) }
    all.push(Remind::Never);
    let rows = all.into_iter().enumerate().map(|(i, r)| {
        let (on, name) = (r == now, r.words(hour));
        row().key(format!("bell{i}")).w_full().h(t.row(32.0)).px(10.0).gap(11.0).items_center().radius(8.0).hover_fill(t.chosen).cursor(rune::Cursor::Pointer).role("radio").label(name.clone()).checked(on).focusable(true).focus_ring(2.0, -2.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                popup::close(s, tx);
                let was = s.place(id, |h| h.times.remind = if r == usual { Remind::Usual } else { r });
                crate::back::note(s, was, "Changed a reminder");
                if r != Remind::Never { crate::remind::wanted(s) }
            })
            .child(text(name).font(t.ui()).color(t.ink).grow(1.0).min_w(0.0).truncate()).children(on.then(|| icon(&icons::CHECK, 15.0).color(t.soft)))
    });
    let morning = (!hour).then(|| ui::small(t, format!("In the morning is {}, with your tasks", when::clock(s.remind.morning))));
    Some(details::small(t, 300.0, "Reminder")
        .child(row().w_full().gap(6.0).items_center().child(back(t, id)).child(text("Reminder").font(theme::UI_STRONG).color(t.ink)))
        .child(col().w_full().mx(-6.0).role("radiogroup").label("When to remind").children(rows)).children(morning))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_understood() {
        let day = 20_815;
        let one = |w: &str| { let (n, d, t) = read(w, day, 0); (n, d.day - day, d.minute, t.write().unwrap_or_default()) };
        for (words, name, by, minute, times) in [
            ("Lunch", "Lunch", 0, None, ""), ("Lunch at 13:00", "Lunch", 0, Some(780), ""), ("Lunch with Ana 13:00 to 14:30", "Lunch with Ana", 0, Some(780), "long=90"), ("Lunch 13:00-14:00", "Lunch", 0, Some(780), "long=60"),
            ("Party 22:00 until 2:00", "Party", 0, Some(1320), "long=240"), ("Lisbon 2 Jan to 5 Jan", "Lisbon", 5, None, "long=4320"), ("Standup every Monday 9:00", "Standup", 0, Some(540), "every=w1.1"),
            ("Standup every Monday 9:00 to 9:15", "Standup", 0, Some(540), "long=15 every=w1.1"), ("Standup 9:00 to 9:15 every Monday", "Standup", 0, Some(540), "long=15 every=w1.1"),
            ("Flight to Lisbon", "Flight to Lisbon", 0, None, ""), ("Drive to Novi Sad tomorrow 9:00", "Drive to Novi Sad", 1, Some(540), ""), ("Lisbon 3 days", "Lisbon", 0, None, "long=2880"), ("Lisbon for a week", "Lisbon for a week", 0, None, ""), ("Lisbon for 1 week", "Lisbon", 0, None, "long=8640"), ("Yoga 18:00 90 min", "Yoga", 0, Some(1080), "long=90"), ("Yoga 18:00 for 1 hour every week", "Yoga", 0, Some(1080), "long=60 every=w1.1"),
            ("Water the plants every 3 days", "Water the plants", 0, None, "every=d3"), ("Room 3 days off", "Room 3 days off", 0, None, ""), ("Look at the last 3 days", "Look at the last 3 days", 0, None, ""), ("Bring 2 chairs", "Bring 2 chairs", 0, None, ""), ("Call for 30 min", "Call for 30 min", 0, None, ""), ("Follow-up call", "Follow-up call", 0, None, ""), ("Talk to Ana", "Talk to Ana", 0, None, ""),
        ] { assert_eq!(one(words), (name.to_owned(), by, minute, times.to_owned()), "{words}") }
    }

    #[test]
    fn an_end_is_understood() {
        // Monday 28 December 2026, at ten.
        let (day, today) = (20_815, 20_815);
        let at = |w: &str| read_end(w, Date { day, minute: Some(600) }, today);
        for (words, long) in [("", 0), ("11:30", 90), ("11", 60), ("1pm", 180), ("9:00", 1380), ("90 min", 90), ("1h 30m", 90), ("1.5 hours", 90), ("2 hours and 5 min", 125), ("tomorrow 9:00", 1380), ("Wed 30 Dec 12:00", 3000), ("30 Dec", 2880)] {
            assert_eq!(at(words), Some(long), "{words}");
        }
        for words in ["soon", "27 Dec", "1 parsec", "0 min"] { assert_eq!(at(words), None, "{words}") }
        let all_day = |w: &str| read_end(w, Date { day, minute: None }, today);
        assert_eq!(["", "28 Dec", "Wed 30 Dec", "3 days", "1 day", "1 week"].map(all_day), [Some(0), Some(0), Some(2880), Some(2880), Some(0), Some(8640)]);
        assert_eq!(["27 Dec", "2 hours", "11:30"].map(all_day), [None; 3]);
    }
}
