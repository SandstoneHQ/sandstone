//! Months on the screen: the days with what is on them, the small one of a phone, one day as a list, and what is coming up. The app
//! Calendar is made with the kit, in `kit/examples/calendar`, and says what is on which day. It, other plugins, a month in a note
//! and the picture of one all come through here, so a month with thousands of things is as quick as any other page. Calendars from
//! elsewhere stay in here, with their links.

pub mod connect;
pub mod ics;
pub mod ours;
pub mod outside;
pub mod week;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::RangeInclusive;

use rune::{Color, El, Tx, col, el, icon, row, text};

use super::inset::folder_of;
use super::tasks::{self, Dated};
use super::{Drop, Id, On, Place, dot, own_key};
use crate::app::App;
use crate::drag::{self, What};
use crate::doc::{Changes, Data, Kind};
use crate::library::title;
use crate::list::{lit, tool};
use crate::pieces::draw::{self, Ears};
use crate::pieces::{Is, Mark, Piece, Tint};
use crate::plug;
use crate::plug::view::Ear;
use crate::menu::{line, sheet};
use crate::popup::{self, At, Menu};
use crate::store::{Head, Save};
use crate::sync::book::Own;
use crate::theme::{self, Theme};
use crate::when::{self, Date};
use crate::{icons, times, ui};
use crate::ui::SoftEdge;

/// The list at the right, and the narrowest page that has room for it.
const SIDE: f32 = 232.0;
const ROOMY: f32 = 760.0;
/// The hours of a week need more, or the names of the days' things are cut off.
const ROOMY_WEEK: f32 = 1000.0;
const HEAD: f32 = 30.0;
/// An entry with the room over it.
const ENTRY: f32 = 24.0;
/// A week where the month is among other things, and all of that.
const WEEK: f32 = 84.0;
pub const TALL: f32 = HEAD + 5.0 * WEEK;
/// The app itself, among the plugins.
pub const APP: &str = "calendar.sandstone";

/// The month so many after this one.
fn month_by(s: &App, by: i64) -> (i64, i64) {
    let (y, m, _) = when::date(when::today(s.offset));
    let all = y * 12 + m - 1 + by;
    (all.div_euclid(12), all.rem_euclid(12) + 1)
}

/// The day that the month or the week on the open page is known by, when a plugin drew one there, and whether it is a week.
fn shown(s: &App) -> Option<(i64, bool)> {
    let p = s.plugs.by(s.plug_page()?).filter(|p| p.stop.is_none())?;
    if let Is::Month { day, week, .. } = p.drawn(None)?.piece.is { Some((i64::from(day), week)) } else { None }
}

/// The first day of its week.
fn monday(day: i64) -> i64 { day - when::weekday(day) as i64 }

fn named((y, m): (i64, i64), short: bool) -> String {
    let name = when::month_name(m);
    format!("{} {y}", if short { &name[..3] } else { name })
}

/// A page that is a month is called like it.
pub fn page_name(s: &App) -> Option<String> {
    let (day, week) = shown(s)?;
    // A phone's width has room for three letters.
    let short = s.pane.get() < 480.0;
    if week { return Some(week::name_of(monday(day), s.pane.get())) }
    let (y, m, _) = when::date(day);
    Some(named((y, m), short))
}

/// The name of the page of Calendar, also while it is only beginning.
pub fn name_of(s: &App) -> String {
    page_name(s).unwrap_or_else(|| month_name(s, 0, s.pane.get() < 480.0))
}

pub fn month_name(s: &App, by: i64, short: bool) -> String {
    named(month_by(s, by), short)
}

// What is hidden. The plugin keeps it, with everything else that plugins keep.

const HIDDEN: &str = "hidden/";
const TASKS: &str = "tasks";

/// What a folder or an Inbox is called where plugins hear of it.
pub fn place_id(p: Place) -> String {
    let id = |x: Option<u64>| x.map_or_else(|| "-".into(), |x| format!("{x:x}"));
    format!("{}/{}", id(p.0), id(p.1))
}

fn place_of(s: &str) -> Option<Place> {
    let (a, b) = s.split_once('/')?;
    let id = |s: &str| u64::from_str_radix(s, 16).ok();
    Some((id(a), id(b)))
}

/// The places that aren't shown in the calendar, and whether tasks are.
pub fn hidden(s: &App) -> (HashSet<Place>, bool) {
    let Some(k) = s.plugs.kept.get(APP) else { return (HashSet::new(), true) };
    let k = k.lock().unwrap();
    let off = k.all.range(HIDDEN.to_owned()..).map_while(|x| x.0.strip_prefix(HIDDEN)).filter_map(place_of).collect();
    (off, k.all.get(TASKS).is_none_or(|o| o.value != "false"))
}

/// What was hidden before Calendar was made with the kit, as the plugin keeps it.
pub(crate) fn hidden_before(old: &str, at: i64) -> Vec<Own> {
    let one = |key: String, value: &str| Own { id: crate::doc::new_id(), plugin: APP.into(), key, value: value.into(), at };
    old.split_whitespace().filter_map(|w| if w == TASKS { Some(one(TASKS.into(), "false")) } else { Some(one(HIDDEN.to_owned() + &place_id(place_of(w)?), "true")) }).collect()
}

/// The notes on each of these days, with the day on which that time of them begins.
pub fn dated<'a>(s: &'a App, folder: Option<u64>, off: &HashSet<Place>, days: &RangeInclusive<i64>) -> Days<'a> {
    let mut out: Days = BTreeMap::new();
    for h in s.notes_in(folder).filter(|h| h.date.is_some() && (folder.is_some() || !off.contains(&(h.space, h.folder)))) {
        for (day, start) in times::days(h, *days.start(), *days.end()) { out.entry(day).or_default().push(Item::Note(h, start)) }
    }
    out
}

/// Something on a day: a note, a task in one, an event of another calendar, or something of a plugin's own.
#[derive(Clone, Copy)]
pub enum Item<'a> {
    /// And the day on which this time of it begins.
    Note(&'a Head, i64),
    Task(Dated<'a>, &'a Head),
    Event(&'a outside::One, &'a ics::Time),
    /// Which one it is of those in this place.
    Own(&'a Piece, &'a Ear, usize),
}

impl<'a> Item<'a> {
    pub(crate) fn name(self) -> String {
        match self {
            Item::Note(h, _) => title(h).to_owned(),
            Item::Task(d, _) => d.tick.data.text.trim().to_owned(),
            Item::Event(x, t) => x.event(t).map(|e| e.title.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Busy".into()),
            Item::Own(p, ..) => if let Is::Entry { words, .. } = &p.is { words.clone() } else { String::new() },
        }
    }

    pub(crate) fn color(self, s: &App, t: Theme) -> Color {
        match self {
            Item::Note(h, _) => s.tint(h.folder, t),
            Item::Task(d, _) if d.late => t.red,
            Item::Task(_, h) => s.tint(h.folder, t),
            Item::Event(x, _) => x.color(t),
            Item::Own(p, ..) => p.color.unwrap_or(Tint::Accent).color(t),
        }
    }

    /// When it is, on one of its days. One that goes on for days has its time only on the first.
    pub(crate) fn minute(self, day: i64) -> Option<u16> {
        match self { Item::Note(h, start) => h.date?.minute.filter(|_| start == day), Item::Task(d, _) => d.minute, Item::Event(_, t) => t.start.minute.filter(|_| t.start.day == day), Item::Own(..) => None }
    }

    /// The day on which this time of it begins, which is on `day`.
    pub(crate) fn first(self, day: i64) -> i64 {
        match self { Item::Note(_, start) => start, Item::Event(_, t) => t.start.day, _ => day }
    }

    /// From when to when it is on this day in words, and the minute it is over, if that is on this day.
    pub(crate) fn hours(self, day: i64) -> (String, Option<u16>) {
        let (from, to) = match self {
            Item::Note(h, start) => {
                let Some(d) = h.date else { return (String::new(), None) };
                let d = when::Date { day: start, ..d };
                (d, h.times.end(d))
            }
            Item::Event(_, t) => (t.start, Some(t.end)),
            Item::Task(d, _) => (when::Date { day: d.day, minute: d.minute }, None),
            Item::Own(..) => return (String::new(), None),
        };
        let last = self.span().map_or(from.day, |x| x.1);
        let end = to.and_then(|e| e.minute.map(|m| (e.day, m)));
        let over = match end { Some((d, m)) if d == day => Some(m), None => from.minute.filter(|_| from.day == day), _ => None };
        let words = match (from.minute.filter(|_| from.day == day), end) {
            (Some(a), Some((_, b))) => format!("{} to {}", when::clock(a), when::clock(b)),
            (Some(a), None) => when::clock(a),
            (None, Some((d, b))) if d == day => format!("Until {}", when::clock(b)),
            _ if last > day => format!("Until {}", when::day_words(last, day)),
            _ => "All day".to_owned(),
        };
        (words, over)
    }

    /// What names it on the screen. An event is there again on another day.
    pub(crate) fn key(self, day: i64) -> String {
        match self {
            Item::Note(h, start) if start == day && h.date.is_some_and(|d| d.day == start) => format!("n{:x}", h.id),
            Item::Note(h, _) => format!("n{:x}-{day}", h.id),
            Item::Task(d, _) if d.again => format!("ct{:x}-{day}", d.tick.data.id),
            Item::Task(d, _) => format!("ct{:x}", d.tick.data.id),
            Item::Own(.., i) => format!("own{i}-{day}"),
            Item::Event(x, t) => format!("e{:x}-{}-{}-{day}", x.kept.id, t.event, t.start.day),
        }
    }

    /// Its first and its last day, when it goes on over several.
    fn span(self) -> Option<(i64, i64)> {
        let (from, to) = match self {
            Item::Note(h, start) => (start, start + h.times.over(h.date?)),
            Item::Event(_, t) => (t.start.day, t.last_day()),
            _ => return None,
        };
        (to > from).then_some((from, to))
    }

    /// Whether it is the same time of the same thing, on another day.
    fn is(self, other: Item) -> bool {
        match (self, other) {
            (Item::Note(a, x), Item::Note(b, y)) => a.id == b.id && x == y,
            (Item::Event(a, x), Item::Event(b, y)) => a.kept.id == b.kept.id && x == y,
            _ => false,
        }
    }

    pub(crate) fn open(self, at: At) -> impl Fn(&mut App, &mut Tx) + Clone + 'static {
        let (note, block) = match self { Item::Note(h, _) => (h.id, None), Item::Task(d, _) => (d.tick.note, Some(d.tick.data.id)), Item::Event(..) | Item::Own(..) => (0, None) };
        let own = if let Item::Own(p, ear, _) = self { Some((ear.clone(), p.press.clone())) } else { None };
        let event = if let Item::Event(x, t) = self { Some((x.kept.id, *t)) } else { None };
        let start = if let Item::Note(_, start) = self { Some(start) } else { None };
        move |s: &mut App, tx: &mut Tx| match (event, block) {
            _ if let Some((ear, what)) = &own => if !what.is_empty() { ear.pressed(s, what, tx) },
            (Some((id, time)), _) => popup::open(s, Menu::Event { id, time, at: at.clone() }, tx),
            (_, Some(block)) => tasks::go(s, note, block, tx),
            _ => crate::event::look(s, note, start, tx),
        }
    }
}

pub type Days<'a> = BTreeMap<i64, Vec<Item<'a>>>;

/// In the order of a day: what is all day, then by the hour. At the same time notes are first and what a plugin made last.
pub(crate) fn in_order(a: &Item, b: &Item, day: i64) -> std::cmp::Ordering {
    let kind = |x: &Item| match x { Item::Note(..) => 0, Item::Event(..) => 1, Item::Task(..) => 2, Item::Own(..) => 3 };
    a.minute(day).cmp(&b.minute(day)).then(kind(a).cmp(&kind(b))).then_with(|| match (a, b) {
        (Item::Note(a, _), Item::Note(b, _)) => title(a).cmp(title(b)),
        // As they are in their notes.
        (Item::Task(a, _), Item::Task(b, _)) => std::ptr::from_ref(a.tick).cmp(&std::ptr::from_ref(b.tick)),
        _ => std::cmp::Ordering::Equal,
    })
}

/// The first day of the month so many after this one.
pub fn first_day(s: &App, by: i64) -> i64 {
    let (y, m) = month_by(s, by);
    when::day(y, m, 1).unwrap_or_else(|| when::today(s.offset))
}

/// Everything there is on each day of the month around `near`, and soon, of a folder or of all that the calendar shows.
pub fn days(s: &App, folder: Option<u64>, near: i64) -> Days<'_> {
    let (off, with_tasks) = hidden(s);
    let mut out: Days = dated(s, folder, &off, &(near - 40..=near + 45));
    if folder.is_none() {
        let (today, near) = (when::today(s.offset), near - 40..=near + 45);
        let mut all = outside::on(s, *near.start(), *near.end());
        all.extend(outside::on(s, today, today + 45).into_iter().filter(|x| !near.contains(&x.0)));
        for (d, x, t) in all {
            out.entry(d).or_default().push(Item::Event(x, t));
        }
    }
    if with_tasks && !s.apps.tasks.all.is_empty() {
        let notes: HashMap<u64, &Head> = s.notes_in(folder).filter(|h| folder.is_some() || !off.contains(&(h.space, h.folder))).map(|h| (h.id, h)).collect();
        for d in tasks::dated(s, |n| notes.contains_key(&n), near + 45) {
            out.entry(d.day).or_default().push(Item::Task(d, notes[&d.tick.note]));
        }
    }
    for (d, all) in &mut out { all.sort_by(|a, b| in_order(a, b, *d)) }
    out
}

/// The dates in a month or in what is coming up.
fn dates(p: &Piece) -> impl Iterator<Item = (&Piece, &[(i32, Mark)])> {
    p.kids.iter().filter_map(|k| if let Is::Dates(all) = &k.is { Some((k, all.as_slice())) } else { None })
}

/// What a plugin put on these days. What is gone, and what it may not read, is left out.
fn marked<'a>(s: &'a App, p: &'a Piece, ear: &'a Ear, days: &RangeInclusive<i64>) -> Days<'a> {
    let here = || dates(p).enumerate().flat_map(|(n, (k, all))| all.iter().map(move |(d, m)| (i64::from(*d), *m, k, n))).filter(|x| days.contains(&x.0));
    let k = &s.apps.tasks;
    let of = |m: Mark| match m { Mark::Note(id) => Some(id), Mark::Task(id) => k.place(id).map(|i| k.all[i].note), Mark::Again(id) => Some(k.place(id).map_or(id, |i| k.all[i].note)), _ => None };
    // Looked up one by one, a full month would go through all notes for each thing in it.
    let mut notes: HashMap<u64, Option<&Head>> = here().filter_map(|x| Some((of(x.1)?, None))).collect();
    let own = plug::app_of(&ear.id).is_some();
    let who = plug::who(&ear.id);
    if !notes.is_empty() {
        for h in s.notes.iter().filter(|h| h.trashed.is_none()) {
            if let Some(x) = notes.get_mut(&h.id) && (own || s.note_level(&who, h) >= crate::agents::Level::Read) { *x = Some(h) }
        }
    }
    let note = |id: u64| notes.get(&id).copied().flatten();
    let events = s.plugs.get(&ear.id).is_some_and(|p| p.may(&plug::about::Want::Calendars));
    let now = s.wall();
    let mut out: Days = BTreeMap::new();
    // One that comes back or goes on for days is known here on each of them, also when it was changed just now.
    let mut whole: HashSet<u64> = HashSet::new();
    let long = |id: u64| note(id).filter(|h| !h.times.is_none());
    for (day, m, of, n) in here() {
        let x = match m {
            Mark::Note(id) | Mark::Again(id) if let Some(h) = long(id) => {
                if whole.insert(id) {
                    for (day, start) in times::days(h, *days.start(), *days.end()) { out.entry(day).or_default().push(Item::Note(h, start)) }
                }
                None
            }
            Mark::Note(id) => note(id).map(|h| Item::Note(h, day)),
            Mark::Task(id) | Mark::Again(id) => tasks::on_day(s, id, day, matches!(m, Mark::Again(_)), now).and_then(|d| Some(Item::Task(d, note(d.tick.note)?))),
            Mark::Event { of, event, start } => if events { outside::find(s, of, event, i64::from(start), day).map(|(x, t)| Item::Event(x, t)) } else { None },
            Mark::Own(i) => of.kids.get(i).map(|p| Item::Own(p, ear, n * crate::pieces::MOST + i)),
        };
        if let Some(x) = x { out.entry(day).or_default().push(x) }
    }
    for (d, all) in &mut out { all.sort_by(|a, b| in_order(a, b, *d)) }
    out
}

/// The next of them from today on, as many as are wanted.
fn next<'a>(s: &'a App, p: &'a Piece, ear: &'a Ear, most: usize) -> Vec<(i64, Item<'a>)> {
    let today = when::today(s.offset);
    let mut days: Vec<i64> = dates(p).flat_map(|x| x.1).filter(|x| !matches!(x.1, Mark::Again(_))).map(|x| i64::from(x.0)).filter(|d| *d >= today).collect();
    days.sort_unstable();
    let mut out = Vec::new();
    while !days.is_empty() && out.len() < most {
        // Some may be gone, so a few more than that at once.
        let (from, to) = (days[0], days[(2 * most).min(days.len()) - 1]);
        let all = marked(s, p, ear, &(from..=to));
        // What comes back is there once, with its next time.
        let once = |d: i64, x: &Item| match x { Item::Note(h, start) => times::first(h, today, to).is_some_and(|x| x == (d, *start)), Item::Own(..) => true, Item::Task(x, _) => !x.again, Item::Event(_, t) => t.start.day == d || d == today };
        // What goes on for days is there once.
        out.extend(all.into_iter().flat_map(|(d, all)| all.into_iter().map(move |x| (d, x))).filter(|(d, x)| once(*d, x)));
        days.retain(|d| *d > to);
    }
    out.truncate(most);
    out
}

/// The Inbox and the folders of the open space, as the sidebar has them.
pub(crate) fn order(s: &App) -> Vec<Place> {
    s.shown_spaces().into_iter().flat_map(|space| {
        std::iter::once((space, None)).chain(s.tree_in(space, true).into_iter().map(move |(f, _)| (s.kept_in(Some(f), space), Some(f))))
    }).collect()
}

/// The folders and Inboxes of the open space that have notes with a day, or tasks with one, as the sidebar has them.
pub fn places(s: &App, may: impl Fn(Place) -> bool) -> Vec<(Place, bool, bool)> {
    let to_do: HashSet<u64> = s.apps.tasks.all.iter().filter(|t| tasks::plan_in(t.data.kind).day.is_some()).map(|t| t.note).collect();
    let mut have: HashMap<Place, (bool, bool)> = HashMap::new();
    for h in s.notes_in(None) {
        let (a, b) = (h.date.is_some(), to_do.contains(&h.id));
        if a || b { let x = have.entry((h.space, h.folder)).or_default(); *x = (x.0 || a, x.1 || b) }
    }
    order(s).into_iter().filter_map(|p| have.get(&p).filter(|_| may(p)).map(|x| (p, x.0, x.1))).collect()
}

/// The day under the pointer.
pub fn aim(s: &mut App, x: f32, y: f32, all: &[rune::ElementInfo]) -> bool {
    if week::aim(s, x, y, all) { return true }
    let block = s.apps.over;
    let day = all.iter().filter_map(|e| Some((e.visible, own_key(e.key.as_deref()?, block)?.strip_prefix(if s.phone.get() { "day" } else { "cell" })?.parse::<i64>().ok()?)))
        .find(|(r, _)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]);
    s.apps.drop = day.map(|d| Drop::Day(d.1));
    day.is_some()
}

/// Which week of this month has today in it, from 0.
pub fn this_week(s: &App) -> i64 {
    let today = when::today(s.offset);
    let first = first_day(s, 0);
    ((today - first + when::weekday(first) as i64) / 7).clamp(0, 3)
}

/// The month that a plugin drew on the open page, or in this block of the open note.
fn from(s: &App, block: Option<u64>) -> Option<(&Piece, Ear)> {
    let p = match block {
        None => s.plugs.by(s.plug_page().filter(|_| !s.notes_page())?)?,
        Some(b) => s.plugs.get(plug::split(&s.doc.get(b).filter(|b| b.kind == crate::doc::Kind::Plug)?.edit.text).0)?,
    };
    Some((p.month(block)?, Ear::new(p.about.id.clone(), block, false)))
}

/// There is a month on the page that is open.
pub fn on_page(s: &App) -> bool {
    from(s, None).is_some()
}

/// This note is in the month that a plugin drew in this block.
pub fn has(s: &App, block: u64, note: u64) -> bool {
    from(s, Some(block)).is_some_and(|(p, _)| dates(p).any(|x| x.1.iter().any(|m| matches!(m.1, Mark::Note(n) | Mark::Again(n) if n == note))))
}

/// Whose month a day is in: that of a block with this folder, or one that a plugin drew, by its number and where that is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Whose {
    Folder(Option<u64>),
    Plug(u64, Option<u64>),
}

/// A month to draw.
#[derive(Clone, Copy)]
pub struct Sheet {
    on: On,
    /// The year, and the month from 1.
    month: (i64, i64),
    /// Only the week that begins on this Monday.
    week: Option<i64>,
    whose: Whose,
}

impl Sheet {
    /// The one so many after this month.
    pub fn after(s: &App, by: i64, on: On) -> Sheet {
        Sheet { on, month: month_by(s, by), week: None, whose: Whose::Folder(folder_of(s, on.block, Id::Calendar)) }
    }

    fn drawn(day: i32, week: bool, ear: &Ear) -> Sheet {
        let (y, m, _) = when::date(i64::from(day));
        Sheet { on: On { block: ear.at, live: !ear.deaf }, month: (y, m), week: week.then(|| monday(i64::from(day))), whose: Whose::Plug(plug::num(&ear.id), ear.at) }
    }

    fn first(self) -> i64 {
        when::day(self.month.0, self.month.1, 1).unwrap_or(0)
    }

    /// The Monday it begins with, and how many weeks it has.
    fn weeks(self) -> (i64, i64) {
        let start = self.first() - when::weekday(self.first()) as i64;
        (start, if when::date(start + 35).1 == self.month.1 { 6 } else { 5 })
    }

    fn days(self) -> RangeInclusive<i64> {
        if let Some(d) = self.week { return d..=d + 6 }
        let (start, n) = self.weeks();
        start..=start + n * 7 - 1
    }
}

// Drawing.

/// Something stands beside the month, and there is room for that.
fn roomy(t: Theme, w: f32, week: bool) -> bool {
    !t.phone && w >= if week { ROOMY_WEEK } else { ROOMY }
}

/// What a plugin put into a month beside the days.
fn beside(p: &Piece) -> impl Iterator<Item = &Piece> {
    p.kids.iter().filter(|k| !matches!(k.is, Is::Dates(_) | Is::Bar | Is::Float(_)))
}

/// The way to what stands beside the month, for a window with no room there.
pub fn more(s: &App, t: Theme) -> Option<El> {
    let n = s.plug_page()?;
    let p = s.plugs.by(n).filter(|p| p.stop.is_none())?.drawn(None).map(|d| &*d.piece)?;
    let Is::Month { week, .. } = p.is else { return None };
    if roomy(t, s.pane.get(), week) { return None }
    if only(s, n).is_none() && beside(p).all(|k| k.is == Is::Coming) { return None }
    Some(lit(tool("folders-shown", &icons::FILTER, "Choose what is shown", t), matches!(s.menu, Some(Menu::Shown { .. })), t)
        .on_press(move |s: &mut App, tx: &mut Tx| popup::open(s, Menu::Shown { of: n, at: At::Key("folders-shown".into()) }, tx)))
}

/// The one folder that Calendar shows. The page of another plugin says it in the bar.
fn only(s: &App, n: u64) -> Option<u64> {
    s.plugs.by(n).filter(|p| p.app() == Some(Id::Calendar)).and_then(|p| s.plug_folder(p))
}

/// Opened from a folder there is only that one, and the way to the rest.
fn only_that(s: &App, t: Theme, f: u64) -> [El; 3] {
    [ui::label(t, "Folder").pt(14.0).pb(4.0),
        row().w_full().h(t.tall(30.0)).gap(10.0).items_center().child(icon(s.folder_icon(f), 16.0).color(s.tint(Some(f), t))).child(text(s.folder_name(Some(f)).to_owned()).font(t.ui()).color(t.ink).grow(1.0).min_w(0.0).truncate()),
        ui::outline(t, "all-folders", "Show all folders").w_full().mt(8.0).on_press(|s: &mut App| s.show_folder(Id::Calendar, None))]
}

/// How tall a line is that a plugin puts over the days.
const OVER: f32 = 46.0;

/// A page that is a month, which gets all of the room.
pub fn page(s: &App, t: Theme, p: &Piece, room: (f32, f32), ear: &Ear) -> El {
    let Is::Month { day, week, .. } = p.is else { return el() };
    let (sheet, only) = (Sheet::drawn(day, week, ear), only(s, plug::num(&ear.id)));
    let all = marked(s, p, ear, &sheet.days());
    // It stays while the days move under it.
    let over: Vec<El> = p.kids.iter().filter(|k| matches!(k.is, Is::Float(_))).flat_map(|k| &k.kids)
        .map(|k| row().w_full().h(if t.phone { 60.0 } else { OVER }).px(if t.phone { 16.0 } else { 12.0 }).items_center().child(draw::view(s, t, k, room.0 - 32.0, ear))).collect();
    if t.phone {
        let month = if week { week::list(s, t, &all, *sheet.days().start(), sheet) } else { grid(s, t, &all, (room.0 - 16.0, 0.0), 0, sheet) };
        // The rest is in a menu. It would be a long way down to it.
        let soon = p.kids.iter().filter(|k| k.is == Is::Coming && !week).map(|k| col().key("cal-soon").w_full().px(20.0).pt(10.0).child(coming(s, t, k, p, ear, true)));
        let days = super::scroll(col().w_full().pb(crate::phone::end(s)).children(only.map(|f| {
            row().key("cal-only").w_full().px(20.0).pb(10.0).gap(10.0).items_center().child(icon(s.folder_icon(f), 18.0).color(s.tint(Some(f), t)))
                .child(text(s.folder_name(Some(f)).to_owned()).font(theme::UI_ON).color(t.ink).grow(1.0).min_w(0.0).truncate())
                .child(ui::outline(t, "all-folders", "Show all").on_press(|s: &mut App| s.show_folder(Id::Calendar, None)))
        })).child(col().key("cal-month").w_full().px(8.0).child(month)).children(soon));
        return if over.is_empty() { days } else { col().w_full().grow(1.0).min_h(0.0).children(over).child(days) };
    }
    let side = roomy(t, room.0, week) && (only.is_some() || beside(p).next().is_some());
    let w = room.0 - if side { SIDE } else { 0.0 };
    let body = match week {
        true if week::listed(t, w) => super::scroll(week::list(s, t, &all, *sheet.days().start(), sheet)),
        true => week::page(s, t, p, w, ear, sheet),
        false => super::scroll(grid(s, t, &all, (w, room.1 - 1.0 - OVER * over.len() as f32), 0, sheet)),
    };
    let list = side.then(|| {
        col().key("cal-side").w(SIDE).h_full().border_sides([0.0, 0.0, 0.0, 1.0], t.hair).scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge()
            .child(col().w_full().px(18.0).pt(8.0).pb(24.0).children(only.into_iter().flat_map(|f| only_that(s, t, f))).children(beside(p).map(|k| draw::view(s, t, k, SIDE - 36.0, ear))))
    });
    row().w_full().grow(1.0).min_h(0.0).border_sides([1.0, 0.0, 0.0, 0.0], t.hair)
        .child(col().grow(1.0).min_w(0.0).h_full().children(over).child(body)).children(list)
}

/// One among other things on a page, or in a note, `w` wide. What else is in it lies under it.
pub fn inside(s: &App, t: Theme, p: &Piece, w: f32, ear: &Ear) -> El {
    let Is::Month { day, week, .. } = p.is else { return el() };
    let sheet = Sheet::drawn(day, week, ear);
    if week {
        return col().w_full().child(week::inside(s, t, p, (w, TALL), ear, sheet)).children(beside(p).map(|k| draw::view(s, t, k, w, ear)));
    }
    let all = marked(s, p, ear, &sheet.days());
    // Narrower than this, the days would lie on each other.
    let month = grid(s, t, &all, (if t.phone { w } else { w.max(308.0) }, TALL), 0, sheet);
    col().w_full().child(el().w_full().scroll_x().child(month)).children(beside(p).map(|k| draw::view(s, t, k, w, ear)))
}

/// The next things from today on, of the dates in `p` or of the month it is in.
pub fn coming(s: &App, t: Theme, p: &Piece, month: &Piece, ear: &Ear, page: bool) -> El {
    let of = if dates(p).next().is_some() { p } else { month };
    soon(s, t, next(s, of, ear, if t.phone && page { 20 } else { 6 }), On { block: ear.at, live: !ear.deaf })
}

/// A month in `w` by `h` points, or as much higher as it has to be, from the week `skip`.
pub fn grid(s: &App, t: Theme, all: &Days, (w, h): (f32, f32), skip: i64, sheet: Sheet) -> El {
    let today = when::today(s.offset);
    let (start, weeks) = sheet.weeks();
    if t.phone {
        return small_grid(s, t, all, w, start + skip * 7..start + weeks * 7, today, sheet);
    }
    // Whole points, with what is left over in the last column.
    let cell_w = |i: i64| if i == 6 { w - 6.0 * (w / 7.0).floor() } else { (w / 7.0).floor() };
    let tall = ((h - HEAD) / weeks as f32).floor().max(WEEK);
    let left = (h - HEAD - tall * weeks as f32).max(0.0);
    let names = row().w_full().children((0..7).map(|i| {
        row().w(cell_w(i)).min_w(cell_w(i)).grow(if i == 6 { 1.0 } else { 0.0 }).h(HEAD).px(11.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.hair)
            .child(ui::small(t, &when::DAYS[i as usize][..3]))
    }));
    col().child(names).children((skip..weeks).map(|week| {
        let tall = if week + 1 == weeks { tall + left } else { tall };
        let first = start + week * 7;
        let bars = bars(all, first);
        // How many lines of bars each day has room for. A name lies over all days of its bar, and lets everything through to them.
        let lines: Vec<usize> = (0..7).map(|i| Room::of(all, first + i, i, tall, &bars).lines).collect();
        let names = bars.iter().enumerate().flat_map(|(n, line)| {
            let there = |i: usize| line[i].filter(|_| n < lines[i]);
            let same = |i: usize| i > 0 && matches!((there(i - 1), there(i)), (Some(a), Some(b)) if a.span().is_some_and(|x| (x.0..=x.1).contains(&(first + i as i64 - 1))) && a.key(0) == b.key(0) && a.span() == b.span());
            (0..7).filter(|i| there(*i).is_some() && !same(*i)).map(|i| {
                let end = (i + 1..7).take_while(|k| same(*k)).last().unwrap_or(i);
                let left: f32 = (0..i as i64).map(cell_w).sum();
                let wide: f32 = (i as i64..=end as i64).map(cell_w).sum();
                (n, i, left, wide)
            }).collect::<Vec<_>>()
        }).filter_map(|(n, i, left, wide)| Some(bar_name(s, t, bars[n][i]?, first + i as i64, (left + 5.0, 31.0 + n as f32 * ENTRY, wide - 11.0), when::date(first + i as i64).1 != sheet.month.1))).collect::<Vec<_>>();
        row().w_full().children((0..7).map(|i| day(s, t, all, start + week * 7 + i, today, (cell_w(i), tall), (i, week + 1 == weeks), &bars, sheet))).children(names)
    }))
}

/// What goes on over several days, in the lines of the week that begins on `from`. Each keeps its line on all of its days, so that it
/// is one bar.
fn bars<'a>(all: &Days<'a>, from: i64) -> Vec<[Option<Item<'a>>; 7]> {
    let mut found: Vec<(i64, i64, Item)> = Vec::new();
    for x in (from..from + 7).filter_map(|d| all.get(&d)).flatten() {
        if let Some((a, b)) = x.span() && !found.iter().any(|f| f.2.is(*x)) { found.push((a, b, *x)) }
    }
    // What began first is on top, and of those the longest.
    found.sort_by(|a, b| (a.0, std::cmp::Reverse(a.1)).cmp(&(b.0, std::cmp::Reverse(b.1))).then_with(|| a.2.name().cmp(&b.2.name())));
    let mut out: Vec<[Option<Item>; 7]> = Vec::new();
    for (_, _, x) in found {
        let on: Vec<usize> = (0..7).filter(|i| all.get(&(from + *i as i64)).is_some_and(|d| d.iter().any(|y| y.is(x)))).collect();
        let free = out.iter().position(|l| on.iter().all(|i| l[*i].is_none())).unwrap_or(out.len());
        if free == out.len() { out.push([None; 7]) }
        for i in on { out[free][i] = Some(x) }
    }
    out
}

/// The same for a phone: a dot for each note, and a press on a day shows what they are.
fn small_grid(s: &App, t: Theme, all: &Days, w: f32, days: std::ops::Range<i64>, today: i64, sheet: Sheet) -> El {
    let (on, m) = (sheet.on, sheet.month.1);
    let cell = (w / 7.0).floor();
    let left = ((w - cell * 7.0) / 2.0).floor();
    let names = row().w_full().pl(left).children((0..7).map(|i| el().w(cell).h(HEAD).center().child(ui::small(t, &when::DAYS[i][..2]))));
    col().w_full().child(names).children((days.start..days.end).step_by(7).map(|week| {
        row().w_full().pl(left).children((week..week + 7).map(|d| {
            let (_, mm, n) = when::date(d);
            let some: &[Item] = all.get(&d).map_or(&[], Vec::as_slice);
            let (now, out) = (d == today, mm != m);
            let number = text(n.to_string()).font(if now { theme::UI_STRONG } else { theme::UI }).color(if now { t.on_accent } else if out { t.soft } else { t.ink }).opacity(if out && !now { 0.7 } else { 1.0 });
            let circle = el().size(32.0, 32.0).radius(16.0).center().fill(if now { t.accent } else { Color::TRANSPARENT }).child(number);
            let dots = row().h(6.0).gap(3.0).justify_center().children(some.iter().take(3).map(|x| if let Item::Task(..) = x { el().size(6.0, 6.0).radius(2.0).border(1.2, x.color(s, t)) } else { dot(x.color(s, t), 5.0) }.opacity(if out { 0.6 } else { 1.0 })).collect::<Vec<_>>());
            let words = when::day_words(d, today);
            let says = match some.len() { 0 => words, 1 => format!("{words}, {}", some[0].name()), n => format!("{words}, {n} things") };
            let key = on.key(format_args!("day{d}"));
            let to = on.live && s.apps.drop == Some(Drop::Day(d)) && s.apps.over == on.block;
            let e = col().key(key.clone()).w(cell).h(50.0).border(1.5, if to { t.ink } else { Color::TRANSPARENT }).pt(3.0).gap(3.0).items_center().radius(10.0).child(circle).child(dots);
            if !on.live {
                return e;
            }
            e.press_fill(t.wash).role("button").label(says).focusable(true).focus_ring(2.0, -2.0, t.ink)
                .on_press(move |s: &mut App, tx: &mut Tx| popup::open(s, Menu::Day { day: d, whose: sheet.whose, at: At::Key(key.clone()) }, tx))
        }))
    }))
}

#[allow(clippy::too_many_arguments)]
fn day(s: &App, t: Theme, all: &Days, d: i64, today: i64, (w, h): (f32, f32), (i, last): (i64, bool), bars: &[[Option<Item>; 7]], sheet: Sheet) -> El {
    let (on, m) = (sheet.on, sheet.month.1);
    let live = on.live;
    let (_, mm, n) = when::date(d);
    let out = mm != m;
    let line = |n: usize| bars[n][i as usize];
    let Room { some, lines, shown, left } = Room::of(all, d, i, h, bars);
    let space = Space::of(&some, d, w, h - 38.0 - lines as f32 * ENTRY);
    let words = when::day_words(d, today);
    // The first of another month says which one it is.
    let named = out && (n == 1 || d == sheet.weeks().0);
    let number = text(if named { format!("{n} {}", &when::month_name(mm)[..3]) } else { n.to_string() }).font(if d == today { theme::UI_LABEL } else { theme::UI_SMALL })
        .color(if d == today { t.on_accent } else if out { t.soft } else { t.ink }).opacity(if out && d != today { 0.85 } else { 1.0 });
    let cell = on.key(format_args!("cell{d}"));
    let mut b = el().min_w(24.0).h(24.0).px(5.0).radius(12.0).center().child(number);
    b = if d == today { b.fill(t.accent) } else { b.hover_fill(t.chosen) };
    if live {
        b = b.key(on.key(format_args!("day{d}"))).role("button").label(format!("New event on {words}")).help(format!("New event on {words}"))
            .focusable(true).focus_ring(2.0, 0.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| new_on(s, d, None, sheet.whose, At::Key(cell.clone()), tx));
    }
    let more = (left > 0).then(|| more_on(s, t, d, left, sheet));
    let to = on.drop(s) == Some(&Drop::Day(d));
    let fill = if to { t.chosen } else if out { t.ink.alpha(if t.dark { 0.045 } else { 0.03 }) } else { Color::TRANSPARENT };
    let mut c = col().key(on.key(format_args!("cell{d}"))).w(w).min_w(w).grow(if i == 6 { 1.0 } else { 0.0 }).h(h).px(5.0).pt(5.0).fill(fill)
        .border_sides([0.0, if i == 6 { 0.0 } else { 1.0 }, if last { 0.0 } else { 1.0 }, 0.0], t.hair)
        .child(row().key("number").child(b))
        .children((0..lines).map(|n| line(n).map_or_else(|| el().h(22.0).mt(2.0), |x| bar(s, t, x, d, i, out, on))))
        .children(some[..shown].iter().map(|n| match n { Item::Note(h, start) => entry(s, t, h, *start, (w, space), out, on), Item::Task(x, h) => task(s, t, *x, h, (w, space), out, on), Item::Event(..) | Item::Own(..) => event(s, t, *n, d, (w, space), out, on) })).children(more);
    if live {
        // Also beside the number: the whole day is there to be pressed.
        let at = on.key(format_args!("cell{d}"));
        c = c.cursor(rune::Cursor::Pointer).on_press(move |s: &mut App, tx: &mut Tx| new_on(s, d, None, sheet.whose, At::Key(at.clone()), tx));
        if !to { c = c.hover_fill(t.ink.alpha(0.035)) }
    }
    if to {
        c = c.child(el().key("drop").absolute(0.0, 0.0).w(w - 1.0).h(h - 1.0).border(2.0, t.ink));
    }
    c
}

/// The way to what doesn't fit on a day.
fn more_on(s: &App, t: Theme, d: i64, left: usize, sheet: Sheet) -> El {
    let on = sheet.on;
    let key = on.key(format_args!("more{d}"));
    let open = matches!(&s.menu, Some(Menu::Day { day, at: At::Key(k), .. }) if *day == d && *k == key);
    let words = format!("{left} more");
    row().key(key.clone()).w_full().h(20.0).mt(2.0).px(7.0).items_center().radius(6.0).hover_fill(t.chosen).fill(if open { t.chosen } else { Color::TRANSPARENT })
        .role("button").label(words.clone()).focusable(on.live).focus_ring(2.0, 0.0, t.ink)
        .on_press(move |s: &mut App, tx: &mut Tx| popup::open(s, Menu::Day { day: d, whose: sheet.whose, at: At::Key(key.clone()) }, tx))
        .child(ui::small(t, words))
}

/// What of a day fits in it: bars first, with the lines that they leave free, and then what is only on this day.
struct Room<'a> {
    some: Vec<Item<'a>>,
    lines: usize,
    shown: usize,
    left: usize,
}

impl<'a> Room<'a> {
    fn of(all: &Days<'a>, d: i64, i: i64, h: f32, bars: &[[Option<Item>; 7]]) -> Room<'a> {
        let there = |n: usize| bars[n][i as usize].is_some();
        let lines = (0..bars.len()).rev().find(|n| there(*n)).map_or(0, |n| n + 1);
        let some: Vec<Item> = all.get(&d).into_iter().flatten().copied().filter(|x| x.span().is_none()).collect();
        let fit = (((h - 36.0) / ENTRY).floor() as usize).max(2);
        let rows = if lines + some.len() > fit { fit - 1 } else { lines + some.len() };
        let (lines, hidden) = (lines.min(rows), (lines.min(rows)..lines).filter(|n| there(*n)).count());
        let shown = rows - lines;
        Room { left: hidden + some.len() - shown, some, lines, shown }
    }
}

/// The name of a bar, as long as the bar is.
fn bar_name(s: &App, t: Theme, x: Item, d: i64, (left, top, w): (f32, f32, f32), out: bool) -> El {
    let time = x.span().filter(|n| n.0 == d).and_then(|_| x.minute(d)).map(when::clock).filter(|_| w >= 110.0);
    let note = matches!(x, Item::Note(..));
    let held = matches!((&s.hand, x), (Some(h), Item::Note(n, _)) if h.what == What::Note(n.id));
    row().key(format!("name-{}", x.key(d))).absolute(left, top).w(w).h(22.0).px(7.0).gap(6.0).items_center().inert().opacity(if held { 0.4 } else if out { 0.75 } else { 1.0 })
        .children(time.map(|x| text(x).font(theme::UI_SMALL).color(t.ink).opacity(0.75)))
        .child(text(x.name()).font(if note { theme::UI_LABEL } else { theme::UI }).color(t.ink).grow(1.0).min_w(0.0).truncate())
}

/// In a day as wide as this the time stands before the name, on a full day and on an empty one. In a narrower one it is under it.
const BESIDE: f32 = 130.0;

/// How much of the things on a day fits in it.
#[derive(Clone, Copy, PartialEq)]
enum Space {
    /// One line for each.
    One,
    /// The time has a line of its own.
    Two,
    /// And a long name goes on, in so many lines.
    All(usize),
}

impl Space {
    fn of(some: &[Item], d: i64, w: f32, room: f32) -> Space {
        // Where the time stands before the name, it takes no line.
        let times = if w >= BESIDE { 0.0 } else { some.iter().filter(|x| x.minute(d).is_some()).count() as f32 };
        let n = some.len() as f32;
        if n * 67.0 + times * 17.0 <= room { Space::All(3) } else if n * 48.0 + times * 17.0 <= room { Space::All(2) } else if n * 28.0 + times * 17.0 <= room { Space::Two } else { Space::One }
    }

    /// Its name, with its time before it or under it.
    fn words(self, t: Theme, name: El, time: Option<String>, w: f32) -> El {
        let time = time.map(|x| text(x).font(theme::UI_SMALL).color(t.ink).opacity(0.75));
        match self {
            Space::One => row().grow(1.0).min_w(0.0).gap(6.0).items_center().children(time.filter(|_| w >= BESIDE)).child(name.grow(1.0).min_w(0.0).truncate()),
            _ if w >= BESIDE => {
                let name = name.grow(1.0).min_w(0.0);
                let name = if let Space::All(lines) = self { name.wrap().wrap_anywhere().max_lines(lines) } else { name.truncate() };
                row().grow(1.0).min_w(0.0).py(2.0).gap(6.0).items_start().children(time.map(|x| el().pt(0.5).child(x))).child(name)
            }
            Space::Two => col().grow(1.0).min_w(0.0).py(2.0).child(name.w_full().truncate()).children(time),
            Space::All(lines) => col().grow(1.0).min_w(0.0).py(2.0).child(name.w_full().wrap().wrap_anywhere().max_lines(lines)).children(time),
        }
    }

    fn shape(self, e: El) -> El {
        if self == Space::One { e.h(22.0).items_center() } else { e.min_h(22.0).items_start() }
    }
}

fn note_of(x: Item) -> bool { matches!(x, Item::Note(..)) }

/// The part of something longer that is on this day. It goes to the edge of the day on the side where it goes on.
fn bar(s: &App, t: Theme, x: Item, d: i64, i: i64, out: bool, on: On) -> El {
    let (from, to) = x.span().unwrap_or((d, d));
    let (before, after) = (d > from && i > 0, d < to && i < 6);
    // The part that the keyboard reaches is where it begins, and again in each week.
    let named = d == from || i == 0;
    let c = x.color(s, t);
    let held = matches!((&s.hand, x), (Some(h), Item::Note(n, _)) if h.what == What::Note(n.id));
    let round = |on: bool| if on { 0.0 } else { 6.0 };
    let key = on.key(x.key(d));
    let name = x.name();
    let corners = [round(before), round(after), round(after), round(before)];
    // The line between two days would show through.
    let under = el().h(22.0).mt(2.0).ml(if before { -5.0 } else { 0.0 }).mr(if after { -5.0 } else { 0.0 }).corners(corners)
        .fill(if note_of(x) { if out { t.paper.mix(t.ink, if t.dark { 0.045 } else { 0.03 }) } else { t.paper } } else { Color::TRANSPARENT });
    let e = row().key(key.clone()).w_full().h(22.0).corners(corners)
        .opacity(if held { 0.4 } else if out { 0.75 } else { 1.0 });
    let note = note_of(x);
    // What isn't a note has an edge instead of being filled, as everywhere in the month.
    let e = if note { e.fill(c.alpha(if t.dark { 0.28 } else { 0.15 })).hover_fill(c.alpha(if t.dark { 0.58 } else { 0.26 })) } else {
        e.border_sides([1.0, if after { 0.0 } else { 1.0 }, 1.0, if before { 0.0 } else { 1.0 }], c.alpha(if t.dark { 0.55 } else { 0.4 })).hover_fill(c.alpha(if t.dark { 0.3 } else { 0.12 }))
    };
    if !on.live { return under.child(e) }
    let today = when::today(s.offset);
    let label = match x {
        Item::Note(h, start) => format!("{name}, {}", h.times.words(Date { day: start, minute: h.date.and_then(|d| d.minute) }, today)),
        _ => format!("{name}, {} to {}", when::day_words(from, today), when::day_words(to, today)),
    };
    // Only one part of it is reached with the keyboard.
    let e = e.role("button").label(label.clone()).help(label).focusable(named).focus_ring(2.0, 0.0, t.ink).on_press(x.open(At::Key(key)));
    let Item::Note(h, start) = x else { return under.child(e) };
    let id = h.id;
    let e = e.on_secondary_press(move |s: &mut App, p, tx| {
            s.time = Some((id, start));
            popup::open(s, Menu::Note { id, at: At::Point([p.x, p.y]) }, tx);
        });
    under.child(crate::event::source(t, e, id, start, d, name))
}

fn entry(s: &App, t: Theme, h: &Head, start: i64, (w, space): (f32, Space), out: bool, on: On) -> El {
    let live = on.live;
    let id = h.id;
    let c = s.tint(h.folder, t);
    let name = title(h).to_owned();
    let time = h.date.and_then(|d| d.minute).map(when::clock);
    let label = h.date.and_then(|d| h.times.hours(d)).map_or(name.clone(), |x| format!("{name}, {x}"));
    let held = matches!(&s.hand, Some(h) if h.what == What::Note(id));
    let x = Item::Note(h, start);
    // In a narrow day the words need the room more.
    let e = space.shape(row()).key(on.key(x.key(start))).w_full().mt(2.0).px(if w < 100.0 { 5.0 } else { 7.0 }).radius(6.0)
        .fill(c.alpha(if t.dark { 0.28 } else { 0.15 })).hover_fill(c.alpha(if t.dark { 0.58 } else { 0.26 }))
        .opacity(if held { 0.4 } else if out { 0.75 } else { 1.0 })
        .child(space.words(t, text(name.clone()).font(theme::UI_LABEL).color(t.ink), time, w));
    if !live {
        return e;
    }
    let e = e.role("button").label(label.clone()).help(label).focusable(true).focus_ring(2.0, 0.0, t.ink)
        .on_press(x.open(At::Key(String::new())))
        .on_secondary_press(move |s: &mut App, p, tx| {
            s.time = Some((id, start));
            popup::open(s, Menu::Note { id, at: At::Point([p.x, p.y]) }, tx);
        });
    crate::event::source(t, e, id, start, start, name)
}

/// The box of a task, which ticks it.
fn check(s: &App, t: Theme, d: Dated, h: &Head, key: String, size: f32, live: bool) -> El {
    let c = if d.done { t.soft } else { Item::Task(d, h).color(s, t) };
    let b = el().size(size, size).radius(size * 0.32).center();
    let b = if d.done { b.fill(c).child(icon(&icons::CHECK, size * 0.75).color(t.paper)) } else { b.border(1.5, c).opacity(if d.again { 0.55 } else { 1.0 }) };
    if !live || d.again || !s.may_edit(h) {
        return b;
    }
    let (id, words) = (d.tick.data.id, d.tick.data.text.clone());
    // As large as the finger or the pointer needs, around a small box.
    let reach = if t.phone { 14.0 } else { 4.0 };
    el().size(size, size).child(b).child(el().key(key).absolute(-reach, -reach).size(size + 2.0 * reach, size + 2.0 * reach).radius(6.0).role("checkbox").label(words).checked(d.done)
        .focusable(true).focus_ring(2.0, -2.0, t.ink).preserve_focus_on_press(true).on_press(move |s: &mut App, tx: &mut Tx| tasks::tick(s, id, tx)))
}

/// Its words go through when it was ticked just now.
fn words_of(t: Theme, d: Dated, name: &str, font: rune::TextStyle) -> El {
    let e = text(name.to_owned()).font(font).color(if d.done || d.again { t.soft } else { t.ink });
    if d.done { e.strike(0, name.len(), None) } else { e }
}

/// A task: a box and its words, with nothing behind them, so that it isn't taken for a note.
fn task(s: &App, t: Theme, d: Dated, h: &Head, (w, space): (f32, Space), out: bool, on: On) -> El {
    let (x, id) = (Item::Task(d, h), d.tick.data.id);
    let (name, time) = (x.name(), d.minute.map(when::clock));
    let label = time.as_ref().map_or(name.clone(), |x| format!("{name}, {x}"));
    let key = on.key(x.key(d.day));
    let held = matches!(&s.hand, Some(h) if h.what == What::Task(id)) && !d.again;
    let e = space.shape(row()).key(key.clone()).w_full().mt(2.0).pl(6.0).pr(5.0).gap(7.0).radius(6.0).hover_fill(t.wash)
        .opacity(if held { 0.4 } else if out { 0.75 } else { 1.0 })
        .child(el().mt(if space == Space::One { 0.0 } else { 5.0 }).child(check(s, t, d, h, format!("{key}-box"), 13.0, on.live)))
        .child(space.words(t, words_of(t, d, &name, theme::UI), time, w));
    if !on.live {
        return e;
    }
    let note = d.tick.note;
    let e = e.role("button").label(label.clone()).help(label).focusable(true).focus_ring(2.0, 0.0, t.ink).on_press(x.open(At::Key(key.clone())));
    if d.again || !s.may_edit(h) {
        return e;
    }
    let e = e.on_secondary_press(move |s: &mut App, p, tx| crate::planned::open(s, note, id, At::Point([p.x, p.y]), tx));
    // In a note there is only one kind of thing to put on a day.
    if on.block.is_some() { e } else { drag::source(t, e, What::Task(id), move |_| name.clone()) }
}

/// An event of another calendar, or something that a plugin made. It has an edge instead of being filled, because it isn't a note.
fn event(s: &App, t: Theme, x: Item, d: i64, (w, space): (f32, Space), out: bool, on: On) -> El {
    let (c, name, time) = (x.color(s, t), x.name(), x.minute(d).map(when::clock));
    let label = time.as_ref().map_or(name.clone(), |x| format!("{name}, {x}"));
    let key = on.key(x.key(d));
    let e = space.shape(row()).key(key.clone()).w_full().mt(2.0).pl(5.0).pr(7.0).gap(6.0).radius(6.0).border(1.0, c.alpha(if t.dark { 0.55 } else { 0.4 })).hover_fill(c.alpha(if t.dark { 0.3 } else { 0.12 })).opacity(if out { 0.75 } else { 1.0 })
        .child(el().w(3.0).h(12.0).mt(if space == Space::One { 0.0 } else { 5.0 }).radius(1.5).fill(c))
        .child(space.words(t, text(name).font(theme::UI).color(t.ink), time, w));
    if !on.live {
        return e;
    }
    if let Item::Own(p, ear, _) = x && p.press.is_empty() { return ear.drags(s, t, e.role("group").label(label.clone()).help(label), p) }
    let e = e.role("button").label(label.clone()).help(label).focusable(true).focus_ring(2.0, 0.0, t.ink).on_press(x.open(At::Key(key)));
    if let Item::Own(p, ear, _) = x { ear.drags(s, t, e, p) } else { e }
}

/// What is coming up, as a list.
fn soon(s: &App, t: Theme, next: Vec<(i64, Item)>, on: On) -> El {
    let today = when::today(s.offset);
    let none = next.is_empty().then(|| text("Nothing with a date").font(theme::UI).color(t.soft).pt(4.0));
    col().w_full().child(ui::label(t, "Coming up").pt(14.0).pb(4.0)).children(none).children(next.into_iter().map(|(d, x)| {
        let name = x.name();
        let when = match x {
            Item::Note(h, start) => h.times.words(Date { day: start, minute: h.date.and_then(|d| d.minute) }, today),
            _ => when::date_words(Date { day: d, minute: x.minute(d) }, today),
        };
        let key = on.key(match x { Item::Note(h, _) => format!("soon{:x}", h.id), _ => format!("soon-{}", x.key(d)) });
        let r = row().key(key.clone());
        let r = if t.phone || on.block.is_some() { r.w_full().mr(-9.0) } else { r.w(SIDE - 20.0) };
        let r = r.ml(-9.0).px(9.0).py(7.0).gap(9.0).items_start().radius(8.0).hover_fill(t.wash)
            .role("button").label(format!("{name}, {when}")).focusable(true).focus_ring(2.0, -1.0, t.ink)
            .on_press(x.open(At::Key(key.clone())))
            .child(if let Item::Task(d, h) = x { el().pt(3.0).ml(-3.0).mr(-3.0).child(check(s, t, d, h, format!("{key}-box"), 14.0, on.live)) } else { el().pt(6.0).child(dot(x.color(s, t), 8.0)) })
            .child(col().grow(1.0).min_w(0.0).child(if let Item::Task(d, _) = x { words_of(t, d, &name, theme::UI_ON) } else { text(name.clone()).font(theme::UI_ON).color(t.ink) }.w_full().truncate()).child(ui::small(t, when)));
        if !on.live { return r }
        // From here it goes to a day as well. On a phone the days themselves are too small to take something from.
        match x {
            Item::Note(h, start) => crate::event::source(t, r.opacity(if s.hand.as_ref().is_some_and(|x| x.what == What::Note(h.id)) { 0.4 } else { 1.0 }), h.id, start, start, name),
            Item::Task(d, h) if on.block.is_none() && s.may_edit(h) => {
                let id = d.tick.data.id;
                drag::source(t, r.opacity(if s.hand.as_ref().is_some_and(|x| x.what == What::Task(id)) { 0.4 } else { 1.0 }), What::Task(id), move |_| name.clone())
            }
            _ => r,
        }
    }))
}

/// The box before the name of what is shown, in its colour.
pub fn tick(c: Color, on: bool) -> El {
    let b = el().size(16.0, 16.0).radius(5.0).center();
    if on { b.fill(c).child(icon(&icons::CHECK, 12.0).color(theme::over(c))) } else { b.border(1.5, c) }
}

/// What stands beside the month, for a window with no room there. On a phone what is coming up is below it already.
pub fn shown_menu(s: &App, t: Theme, of: u64) -> Option<El> {
    let p = s.plugs.by(of)?;
    let ear = Ear::new(p.about.id.clone(), None, false);
    let mut all: Vec<El> = only(s, of).into_iter().flat_map(|f| only_that(s, t, f)).chain(beside(&p.drawn(None)?.piece).filter(|k| k.is != Is::Coming).map(|k| draw::view(s, t, k, 242.0, &ear))).collect();
    if all.is_empty() {
        all.push(text("Nothing with a date").font(theme::UI).color(t.soft).py(8.0));
    }
    Some(sheet(t).w(264.0).role("dialog").label(format!("What {} shows", p.about.name)).child(col().w_full().px(11.0).pb(10.0).children(all)))
}

/// Everything on one day.
pub fn day_menu(s: &App, t: Theme, day: i64, whose: Whose) -> Option<El> {
    let ear;
    let all = match whose {
        Whose::Folder(f) => days(s, f, day),
        Whose::Plug(n, at) => {
            let p = s.plugs.by(n)?;
            ear = Ear::new(p.about.id.clone(), at, false);
            marked(s, p.month(at)?, &ear, &(day..=day))
        }
    };
    let today = when::today(s.offset);
    let words = when::day_words(day, today);
    // In a window a press on the day itself does this.
    let from = match &s.menu { Some(Menu::Day { at, .. }) => at.clone(), _ => At::Key(format!("day{day}")) };
    let new = t.phone.then(|| popup::act("day-new", &icons::PLUS, "New event", t, move |s, tx| new_on(s, day, None, whose, from.clone(), tx)));
    Some(popup::list(t, &words).w(320.0).child(ui::label(t, words.clone()).px(9.0).py(6.0)).child(line(t))
        .child(col().key("day-list").w_full().max_h(t.most(320.0)).scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge()
            .child(col().w_full().children(all.get(&day).into_iter().flatten().map(|x| {
                let name = x.name();
                let key = match x { Item::Note(h, _) => format!("on{:x}", h.id), _ => format!("on-{}", x.key(day)) };
                let first = if let Item::Task(d, h) = x { check(s, t, *d, h, format!("{key}-box"), 15.0, true) } else { dot(x.color(s, t), 8.0) };
                let words = if let Item::Task(d, _) = x { words_of(t, *d, &name, t.ui()) } else { text(name.clone()).font(t.ui()).color(t.ink) };
                // The menu it is in goes, so the next one is where that was.
                let open = x.open(match &s.menu { Some(Menu::Day { at, .. }) => at.clone(), _ => At::Key(key.clone()) });
                row().key(key).w_full().h(t.row(32.0)).px(if t.phone { 11.0 } else { 9.0 }).gap(if t.phone { 15.0 } else { 10.0 }).items_center().radius(8.0).hover_fill(t.chosen)
                    .role("menuitem").label(name.clone()).focusable(true).focus_ring(2.0, -2.0, t.ink)
                    .on_press(move |s: &mut App, tx: &mut Tx| {
                        popup::close(s, tx);
                        open(s, tx);
                    })
                    .child(if t.phone { el().w(17.0).center().child(first) } else { first }).child(words.grow(1.0).min_w(0.0).truncate())
                    .children(when_on(*x, day, today).map(|w| ui::small(t, w).shrink_by(0.0)))
            }))))
        .children(new))
}

/// "09:15 to 09:30", or until when it goes on when that is another day.
fn when_on(x: Item, day: i64, today: i64) -> Option<String> {
    let last = x.span().filter(|n| n.1 > day).map(|n| format!("until {}", when::day_words(n.1, today)));
    let hours = match x { Item::Note(h, start) if start == day && last.is_none() => h.date.and_then(|d| h.times.hours(d)), _ => x.minute(day).map(when::clock) };
    match (hours, last) { (Some(a), Some(b)) => Some(format!("{a}, {b}")), (a, b) => a.or(b) }
}

/// Asks what is on this day, or at this hour of it. A plugin that listens for it does something else.
fn new_on(s: &mut App, day: i64, hour: Option<(u16, u32)>, whose: Whose, at: At, tx: &mut Tx) {
    if let Whose::Plug(n, place) = whose {
        let Some(p) = s.plugs.by(n) else { return };
        let Some(m) = p.month(place) else { return };
        if !m.press.is_empty() {
            let (ear, what) = (Ear::new(p.about.id.clone(), place, false), format!("{} {}{}", m.press, plug::date(day), hour.map(|h| format!(" {}", when::clock(h.0))).unwrap_or_default()));
            return ear.pressed(s, &what, tx);
        }
    }
    popup::name(s, popup::Naming::Event { day, whose, hour }, at, tx);
}

/// Asks for a new event from anywhere: today, unless it says another day, and in this folder.
pub fn ask(s: &mut App, of: Option<u64>, at: At, tx: &mut Tx) {
    popup::name(s, popup::Naming::Event { day: when::today(s.offset), whose: Whose::Folder(of), hour: None }, at, tx);
}

/// Puts what was typed on its day, in the folder of the month if it has one: "Lunch with Ana at 13:00".
pub fn add(s: &mut App, words: &str, day: i64, hour: Option<(u16, u32)>, whose: Whose, tx: &mut Tx) {
    let of = match whose {
        Whose::Folder(f) => f,
        Whose::Plug(n, at) => s.plugs.by(n).and_then(|p| p.month(at)).and_then(|m| if let Is::Month { folder, .. } = m.is { folder } else { None }),
    };
    let (space, folder) = of.and_then(|f| s.folder(f)).map_or((s.home(), None), |f| (f.space, Some(f.id)));
    if !s.may_add(space, folder) { return s.refuse() }
    let (name, date, times) = crate::event::read_at(words, day, hour, s.offset);
    let now = when::now();
    let head = Head { id: crate::doc::new_id(), title: name.clone(), created: now, edited: now, space, folder, date: Some(date), times, ..Head::default() };
    let (id, called) = (head.id, crate::back::named(&name));
    s.notes.insert(0, head.clone());
    s.saver.save(Save { head, changes: Changes { written: vec![(Data::new(Kind::Title, name), 0.0), (Data::new(Kind::Text, ""), 1.0)], removed: Vec::new() } });
    s.saver.index();
    s.relist();
    let undo = crate::back::made(s, &[id]);
    if date.day != day { s.say(format!("Added to {}", when::day_words(date.day, when::today(s.offset))), Some(undo), tx) } else { crate::back::keep(s, format!("Added {called}"), undo) }
}

/// The button over the page, for who doesn't know that a day can be pressed.
pub fn button(s: &App, t: Theme, n: u64) -> Option<El> {
    if t.phone { return None }
    let whose = Whose::Plug(n, None);
    let today = when::today(s.offset);
    let (day, week) = shown(s)?;
    let ((y, m, _), (ty, tm, _)) = (when::date(day), when::date(today));
    let day = match week {
        true if monday(day) == monday(today) => today,
        true => monday(day),
        false if (y, m) == (ty, tm) => today,
        false => when::day(y, m, 1)?,
    };
    Some(ui::outline(t, "new-event", "New event").mr(6.0).on_press(move |s: &mut App, tx: &mut Tx| new_on(s, day, None, whose, At::Key("new-event".into()), tx)))
}
