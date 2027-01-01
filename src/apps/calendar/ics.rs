//! Reads a calendar as Google, Outlook and Apple hand it out by link (iCalendar, RFC 5545), and says what is on which
//! day. What can't be read is left out, and never stops the rest.
//!
//! A time is seconds since 1970, either in UTC or as the clock on the wall shows it. What repeats is worked out on the
//! wall of its own zone, because a meeting at nine stays at nine when the clocks change.

use std::collections::{BTreeSet, HashMap, HashSet};

use rune_i18n::IanaTimeZone;

use crate::when::{self, Date};

const DAY: i64 = 86_400;
/// Not more than this of one calendar is shown, in the years around today.
const MOST: usize = 20_000;
/// Repeats are followed for so many rounds, which is a century of days.
const ROUNDS: i64 = 40_000;

#[derive(Default)]
pub struct Calendar {
    pub name: Option<String>,
    pub events: Vec<Event>,
    zones: Vec<Zone>,
}

#[derive(Clone, Debug, Default)]
pub struct Event {
    pub uid: String,
    pub title: String,
    pub place: String,
    pub who: Vec<String>,
    /// Where it happens online.
    pub join: Option<String>,
    start: Option<At>,
    /// In seconds. A whole day has at least one.
    long: i64,
    rule: Option<Rule>,
    more: Vec<At>,
    not: Vec<At>,
    /// This one stands in for the one that would be then.
    instead: Option<At>,
    cancelled: bool,
}

/// One time that an event happens, on the wall here. A whole day has no minute, and `end` is then its last day.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Time {
    pub start: Date,
    pub end: Date,
    pub event: usize,
}

impl Time {
    /// How many minutes it goes on, and how many more days in minutes when it has no hour.
    pub fn long(&self) -> u32 {
        let m = |d: Date| d.day * 1440 + i64::from(d.minute.unwrap_or(0));
        u32::try_from((m(self.end) - m(self.start)).clamp(0, crate::times::LONGEST * 1440)).unwrap_or(0)
    }

    /// One that ends at midnight isn't on the next day.
    pub fn last_day(&self) -> i64 { if self.end.day > self.start.day && self.end.minute == Some(0) { self.end.day - 1 } else { self.end.day } }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum At {
    Day(i64),
    Utc(i64),
    /// On the wall of a zone, or of wherever somebody is.
    Wall(i64, Option<usize>),
}

struct Zone {
    name: String,
    rules: Rules,
}

enum Rules {
    Known(IanaTimeZone),
    /// As the calendar describes it: from when, in UTC, it is so many seconds ahead. And what it was before all of them.
    Told(Vec<(i64, i64)>, i64),
}

impl Zone {
    fn ahead(&self, utc: i64) -> i64 {
        match &self.rules {
            Rules::Known(z) => z.offset_secs_at(utc).map_or(0, i64::from),
            Rules::Told(all, before) => all[..all.partition_point(|x| x.0 <= utc)].last().map_or(*before, |x| x.1),
        }
    }
}

/// The moment when the clock on a wall shows this. When it shows it twice, the first one. When it skips it, as much
/// later as it skips.
pub fn moment(wall: i64, ahead: &dyn Fn(i64) -> i64) -> i64 {
    let (before, after) = (ahead(wall - DAY), ahead(wall + DAY));
    let (a, b) = (wall - before, wall - after);
    if ahead(a) != before && ahead(b) == after { b } else { a }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Every {
    Day,
    Week,
    Month,
    Year,
}

#[derive(Clone, Debug)]
struct Rule {
    every: Every,
    step: i64,
    count: Option<i64>,
    until: Option<At>,
    /// Which one of the month or year, 0 for each, and the weekday from Monday.
    days: Vec<(i64, i64)>,
    dates: Vec<i64>,
    months: Vec<i64>,
    year_days: Vec<i64>,
    pick: Vec<i64>,
    week_from: i64,
}

// Reading.

/// A line: its name, what it says about itself, and its value.
struct Line {
    name: String,
    about: Vec<(String, String)>,
    value: String,
}

impl Line {
    fn read(s: &str) -> Option<Line> {
        let (mut quoted, mut cuts, mut colon) = (false, vec![], None);
        for (i, c) in s.char_indices() {
            match c {
                '"' => quoted = !quoted,
                ';' if !quoted => cuts.push(i),
                ':' if !quoted => {
                    colon = Some(i);
                    break;
                }
                _ => {}
            }
        }
        let colon = colon?;
        cuts.push(colon);
        let about = cuts.windows(2).filter_map(|w| s[w[0] + 1..w[1]].split_once('=')).map(|(k, v)| (k.trim().to_ascii_uppercase(), v.trim_matches('"').to_owned())).collect();
        Some(Line { name: s[..cuts[0]].trim().to_ascii_uppercase(), about, value: s[colon + 1..].to_owned() })
    }

    fn get(&self, key: &str) -> Option<&str> {
        self.about.iter().find(|x| x.0 == key).map(|x| x.1.as_str())
    }

    /// Words, on one line.
    fn words(&self) -> String {
        let mut out = String::with_capacity(self.value.len());
        let mut all = self.value.chars();
        while let Some(c) = all.next() {
            match c {
                '\\' => match all.next() {
                    Some('n' | 'N') | None => out.push(' '),
                    Some(c) => out.push(c),
                },
                c if c.is_control() => out.push(' '),
                c => out.push(c),
            }
        }
        out.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

/// `20261228`, `20261228T093000` or `20261228T093000Z`: the seconds on the wall, whether it has a time, and whether it
/// is in UTC.
fn stamp(s: &str) -> Option<(i64, bool, bool)> {
    let s = s.trim();
    let n = |a: usize, b: usize| s.get(a..b).filter(|x| x.bytes().all(|b| b.is_ascii_digit()))?.parse::<i64>().ok();
    let day = when::day(n(0, 4)?, n(4, 6)?, n(6, 8)?)? * DAY;
    if s.len() == 8 {
        return Some((day, false, false));
    }
    let (h, m, sec) = (n(9, 11)?, n(11, 13)?, n(13, 15).unwrap_or(0));
    (s.as_bytes()[8] == b'T' && h < 24 && m < 60).then_some((day + h * 3600 + m * 60 + sec.min(59), true, s.ends_with('Z')))
}

/// `PT1H30M`, `P1D`, `P2W`.
fn length(s: &str) -> Option<i64> {
    let (mut all, mut n) = (0i64, 0i64);
    for c in s.trim().strip_prefix('+').unwrap_or(s.trim()).strip_prefix('P')?.chars() {
        let unit = match c {
            '0'..='9' => {
                n = n.checked_mul(10)?.checked_add(i64::from(c as u8 - b'0'))?;
                continue;
            }
            'T' => continue,
            'W' => 7 * DAY,
            'D' => DAY,
            'H' => 3600,
            'M' => 60,
            'S' => 1,
            _ => return None,
        };
        all = all.checked_add(n.checked_mul(unit)?)?;
        n = 0;
    }
    Some(all)
}

/// `+0100` or `-033000`.
fn ahead(s: &str) -> Option<i64> {
    let s = s.trim();
    let (sign, n) = if let Some(n) = s.strip_prefix('-') { (-1, n) } else { (1, s.strip_prefix('+').unwrap_or(s)) };
    let n: i64 = n.get(..n.len().min(4)).filter(|x| x.len() == 4)?.parse().ok()?;
    Some(sign * (n / 100 * 3600 + n % 100 * 60))
}

const DAYS: [&str; 7] = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];

impl Rule {
    /// None for what this can't follow. Only the first one is shown then.
    fn read(s: &str, zone: Option<usize>) -> Option<Rule> {
        let mut r = Rule { every: Every::Day, step: 1, count: None, until: None, days: vec![], dates: vec![], months: vec![], year_days: vec![], pick: vec![], week_from: 0 };
        let mut known = false;
        for (k, v) in s.split(';').filter_map(|x| x.split_once('=')) {
            let all = || v.split(',').filter_map(|n| n.trim().parse::<i64>().ok()).collect::<Vec<_>>();
            match k.trim().to_ascii_uppercase().as_str() {
                "FREQ" => {
                    known = true;
                    r.every = match v.to_ascii_uppercase().as_str() { "DAILY" => Every::Day, "WEEKLY" => Every::Week, "MONTHLY" => Every::Month, "YEARLY" => Every::Year, _ => return None };
                }
                "INTERVAL" => r.step = v.parse().ok().filter(|n| (1..10_000).contains(n))?,
                "COUNT" => r.count = Some(v.parse().ok()?),
                "UNTIL" => r.until = Some(match stamp(v)? { (t, false, _) => At::Day(t / DAY), (t, _, true) => At::Utc(t), (t, ..) => At::Wall(t, zone) }),
                "BYDAY" => r.days = v.split(',').filter_map(|d| {
                    let d = d.trim().to_ascii_uppercase();
                    let cut = d.len().checked_sub(2).filter(|i| d.is_char_boundary(*i))?;
                    let day = DAYS.iter().position(|x| *x == &d[cut..])? as i64;
                    Some((if cut == 0 { 0 } else { d[..cut].parse().ok()? }, day))
                }).collect(),
                "BYMONTHDAY" => r.dates = all(),
                "BYMONTH" => r.months = all(),
                "BYYEARDAY" => r.year_days = all(),
                "BYSETPOS" => r.pick = all(),
                "WKST" => r.week_from = DAYS.iter().position(|x| x.eq_ignore_ascii_case(v))? as i64,
                "BYWEEKNO" => return None,
                _ => {}
            }
        }
        known.then_some(r)
    }

    /// The days of the nth month or year or week or day from the first one, in order.
    fn round(&self, first: i64, n: i64) -> Vec<i64> {
        let (y, m, d) = when::date(first);
        let by = n * self.step;
        let in_month = |x: i64| self.months.is_empty() || self.months.contains(&when::date(x).1);
        let on_date = |x: i64| {
            let (y, m, d) = when::date(x);
            self.dates.is_empty() || self.dates.contains(&d) || self.dates.contains(&(d - 1 - last(y, m)))
        };
        let on_day = |x: i64| self.days.is_empty() || self.days.iter().any(|w| w.1 == when::weekday(x) as i64);
        let mut out: Vec<i64> = match self.every {
            Every::Day => Some(first + by).filter(|x| in_month(*x) && on_date(*x) && on_day(*x)).into_iter().collect(),
            Every::Week => {
                let week = first - (when::weekday(first) as i64 - self.week_from).rem_euclid(7) + by * 7;
                (week..week + 7).filter(|x| in_month(*x) && if self.days.is_empty() { when::weekday(*x) == when::weekday(first) } else { on_day(*x) }).collect()
            }
            Every::Month => {
                let all = y * 12 + m - 1 + by;
                let (y, m) = (all.div_euclid(12), all.rem_euclid(12) + 1);
                if self.months.is_empty() || self.months.contains(&m) { self.month(y, m, d) } else { vec![] }
            }
            Every::Year => {
                let y = y + by;
                let Some(new_year) = when::day(y, 1, 1) else { return vec![] };
                let long = 337 + last(y, 2);
                if !self.year_days.is_empty() {
                    self.year_days.iter().map(|n| if *n < 0 { new_year + long + n } else { new_year + n - 1 }).filter(|x| (new_year..new_year + long).contains(x) && in_month(*x) && on_date(*x) && on_day(*x)).collect()
                } else if self.months.is_empty() && self.dates.is_empty() && !self.days.is_empty() {
                    self.nth(new_year, long)
                } else if self.months.is_empty() && self.dates.is_empty() {
                    self.month(y, m, d)
                } else if self.months.is_empty() {
                    (1..=12).flat_map(|m| self.month(y, m, d)).collect()
                } else {
                    self.months.iter().flat_map(|m| self.month(y, *m, d)).collect()
                }
            }
        };
        out.sort_unstable();
        out.dedup();
        if !self.pick.is_empty() {
            let n = out.len() as i64;
            let mut some: Vec<i64> = self.pick.iter().filter_map(|p| out.get(usize::try_from(if *p < 0 { n + p } else { p - 1 }).ok()?).copied()).collect();
            some.sort_unstable();
            some.dedup();
            return some;
        }
        out
    }

    fn month(&self, y: i64, m: i64, d: i64) -> Vec<i64> {
        let Some(first) = when::day(y, m, 1) else { return vec![] };
        let long = last(y, m);
        if !self.dates.is_empty() {
            return self.dates.iter().map(|n| if *n < 0 { long + n + 1 } else { *n }).filter(|n| (1..=long).contains(n)).map(|n| first + n - 1)
                .filter(|x| self.days.is_empty() || self.days.iter().any(|w| w.1 == when::weekday(*x) as i64)).collect();
        }
        if !self.days.is_empty() {
            return self.nth(first, long);
        }
        if d <= long { vec![first + d - 1] } else { vec![] }
    }

    /// Its weekdays in so many days from `first`, each of them or the nth.
    fn nth(&self, first: i64, long: i64) -> Vec<i64> {
        self.days.iter().flat_map(|(n, w)| {
            let one = first + (w - when::weekday(first) as i64).rem_euclid(7);
            let all: Vec<i64> = (one..first + long).step_by(7).collect();
            let at = match n { 0 => return all, n if *n < 0 => all.len() as i64 + n, n => n - 1 };
            usize::try_from(at).ok().and_then(|i| all.get(i).copied()).into_iter().collect()
        }).collect()
    }

    /// The days from `from` to `to` that it falls on, when `first` is the first. `may` says whether one is not too late.
    fn days(&self, first: i64, from: i64, to: i64, may: &dyn Fn(i64) -> bool) -> Vec<i64> {
        let mut out = Vec::new();
        // Counting needs all of them. Otherwise it begins a round before the first that matters.
        let skip = if self.count.is_some() || from <= first { 0 } else {
            let apart = match self.every { Every::Day => 1, Every::Week => 7, Every::Month => 31, Every::Year => 366 } * self.step;
            ((from - first) / apart - 1).max(0)
        };
        let mut n = 0;
        // The first one counts, also when the rule doesn't fit it.
        if skip == 0 {
            n = 1;
            if may(first) && first >= from && first <= to && self.count != Some(0) {
                out.push(first);
            }
        }
        for i in skip..skip + ROUNDS {
            let days = self.round(first, i);
            let begins = match self.every {
                Every::Day => first + i * self.step,
                Every::Week => first + (i * self.step - 1) * 7,
                Every::Month => first + (i * self.step - 1) * 28,
                Every::Year => first + (i * self.step - 1) * 365,
            };
            if begins > to {
                break;
            }
            for d in days.into_iter().filter(|d| *d > first) {
                n += 1;
                if d > to || self.count.is_some_and(|c| n > c) || !may(d) {
                    return out;
                }
                if d >= from {
                    out.push(d);
                }
            }
            if out.len() > MOST {
                break;
            }
        }
        out
    }
}

/// The last day of a month.
fn last(y: i64, m: i64) -> i64 {
    match m { 2 => if y % 4 == 0 && (y % 100 != 0 || y % 400 == 0) { 29 } else { 28 }, 4 | 6 | 9 | 11 => 30, _ => 31 }
}

/// The hosts of meetings, so that one can be joined from here.
const MEET: [&str; 8] = ["meet.google.com", "zoom.us", "teams.microsoft.com", "teams.live.com", "webex.com", "whereby.com", "meet.jit.si", "facetime.apple.com"];

fn meeting(s: &str) -> Option<String> {
    s.match_indices("https://").find_map(|(i, _)| {
        let url: String = s[i..].chars().take_while(|c| c.is_ascii_graphic() && !matches!(c, '"' | '<' | '>' | '\\' | ')' | ']')).collect();
        let host = url[8..].split(['/', '?', '#', ':']).next()?.to_ascii_lowercase();
        // Not a sign-in in front of it that only looks like one of them.
        (!host.contains('@') && MEET.iter().any(|m| host == *m || host.strip_suffix(m).is_some_and(|x| x.ends_with('.')))).then(|| url.trim_end_matches(['.', ',', ';']).to_owned())
    })
}

/// Reads a whole file. None when it isn't a calendar.
pub fn read(bytes: &[u8]) -> Option<Calendar> {
    // Long lines are cut, also in the middle of a letter, so they are put together first.
    let mut whole: Vec<u8> = Vec::with_capacity(bytes.len());
    let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
    for (i, line) in bytes.split(|b| *b == b'\n').enumerate() {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        match line.first() {
            Some(b' ' | b'\t') => whole.extend(&line[1..]),
            _ => {
                if i > 0 { whole.push(b'\n') }
                whole.extend(line);
            }
        }
    }
    let all = String::from_utf8_lossy(&whole);
    let lines: Vec<Line> = all.lines().filter_map(Line::read).collect();
    lines.iter().find(|l| !l.name.is_empty()).filter(|l| l.name == "BEGIN" && l.value.trim().eq_ignore_ascii_case("VCALENDAR"))?;
    let mut c = Calendar { zones: zones(&lines), ..Calendar::default() };
    // What is inside an event, such as an alarm, has lines of the same names.
    let mut inside: Vec<String> = Vec::new();
    let mut e: Option<Vec<&Line>> = None;
    for l in &lines {
        let what = l.value.trim().to_ascii_uppercase();
        match l.name.as_str() {
            "BEGIN" => {
                if what == "VEVENT" { e = Some(Vec::new()) }
                inside.push(what);
            }
            "END" => {
                inside.pop();
                if what == "VEVENT" && let Some(all) = e.take() { c.events.extend(event(&all, &mut c.zones)) }
            }
            _ if inside.last().is_some_and(|x| x == "VEVENT") => if let Some(e) = &mut e { e.push(l) },
            "X-WR-CALNAME" | "NAME" if inside.len() == 1 && c.name.is_none() => c.name = Some(l.words()).filter(|n| !n.is_empty()),
            _ => {}
        }
    }
    Some(c)
}

/// The zones that a calendar describes itself, as Outlook has to: its names are nobody else's.
fn zones(lines: &[Line]) -> Vec<Zone> {
    let (mut out, mut name, mut parts, mut part) = (Vec::new(), String::new(), Vec::new(), None::<Vec<&Line>>);
    for l in lines {
        let what = l.value.trim().to_ascii_uppercase();
        match (l.name.as_str(), what.as_str()) {
            ("BEGIN", "VTIMEZONE") => (name, parts) = (String::new(), Vec::new()),
            ("BEGIN", "STANDARD" | "DAYLIGHT") => part = Some(Vec::new()),
            ("END", "STANDARD" | "DAYLIGHT") => parts.extend(part.take()),
            ("END", "VTIMEZONE") => out.extend(rules(&name, &parts).map(|rules| Zone { name: std::mem::take(&mut name), rules })),
            ("TZID", _) if part.is_none() => name = l.value.trim().to_owned(),
            _ => if let Some(p) = &mut part { p.push(l) },
        }
    }
    out
}

fn known(name: &str) -> Option<Rules> {
    // Some put a place of their own in front: /freeassociation.sourceforge.net/Europe/Berlin.
    let parts: Vec<&str> = name.trim_matches('/').split('/').collect();
    (0..parts.len()).filter(|i| parts.len() - i <= 3).find_map(|i| IanaTimeZone::parse(&parts[i..].join("/")).ok()).map(Rules::Known)
}

fn rules(name: &str, parts: &[Vec<&Line>]) -> Option<Rules> {
    if let Some(r) = known(name) {
        return Some(r);
    }
    let (from, to) = (when::day(1970, 1, 1)?, when::day(2100, 1, 1)?);
    let mut all = Vec::new();
    let mut before: Option<(i64, i64)> = None;
    for p in parts {
        let get = |k: &str| p.iter().find(|l| l.name == k).map(|l| l.value.as_str());
        let (Some(was), Some(is), Some((start, ..))) = (get("TZOFFSETFROM").and_then(ahead), get("TZOFFSETTO").and_then(ahead), get("DTSTART").and_then(stamp)) else { continue };
        let (day, time) = (start.div_euclid(DAY), start.rem_euclid(DAY));
        let mut days = match get("RRULE").and_then(|r| Rule::read(r, None)) {
            Some(r) => {
                let until = r.until;
                r.days(day, from.max(day), to, &|d| match until { None => true, Some(At::Day(u)) => d <= u, Some(At::Utc(u)) => d * DAY + time - was <= u, Some(At::Wall(u, _)) => d * DAY + time <= u })
            }
            None => vec![day],
        };
        days.extend(p.iter().filter(|l| l.name == "RDATE").flat_map(|l| l.value.split(',')).filter_map(stamp).map(|x| x.0.div_euclid(DAY)));
        all.extend(days.into_iter().map(|d| (d * DAY + time - was, is)));
        if before.is_none_or(|b| start < b.0) { before = Some((start, was)) }
    }
    all.sort_unstable();
    // One that began before all that is worked out, such as in 1601, holds until the first of them.
    before.map(|b| Rules::Told(all, b.1))
}

fn event(all: &[&Line], zones: &mut Vec<Zone>) -> Option<Event> {
    let mut at = |l: &Line, s: &str| -> Option<At> {
        let (t, timed, utc) = stamp(s)?;
        if !timed { return Some(At::Day(t / DAY)) }
        if utc { return Some(At::Utc(t)) }
        let Some(name) = l.get("TZID") else { return Some(At::Wall(t, None)) };
        let i = zones.iter().position(|z| z.name == name).or_else(|| {
            zones.push(Zone { name: name.to_owned(), rules: known(name)? });
            Some(zones.len() - 1)
        });
        Some(At::Wall(t, i))
    };
    let mut e = Event::default();
    let (mut end, mut long, mut rule) = (None, None, None);
    for l in all {
        match l.name.as_str() {
            "UID" => e.uid = l.value.trim().to_owned(),
            "SUMMARY" => e.title = l.words(),
            "LOCATION" => e.place = l.words(),
            "STATUS" => e.cancelled = l.value.trim().eq_ignore_ascii_case("CANCELLED"),
            "DTSTART" => e.start = at(l, &l.value),
            "DTEND" => end = at(l, &l.value),
            "DURATION" => long = length(&l.value),
            "RRULE" => rule = Some(l),
            "RDATE" => e.more.extend(l.value.split(',').filter_map(|s| at(l, s.split('/').next()?))),
            "EXDATE" => e.not.extend(l.value.split(',').filter_map(|s| at(l, s))),
            "RECURRENCE-ID" => e.instead = at(l, &l.value),
            "ATTENDEE" | "ORGANIZER" if !matches!(l.get("CUTYPE"), Some("RESOURCE" | "ROOM")) => {
                let mail = l.value.trim();
                let mail = mail.get(..7).filter(|x| x.eq_ignore_ascii_case("mailto:")).map_or(mail, |_| &mail[7..]);
                let name = l.get("CN").map(str::trim).filter(|n| !n.is_empty()).unwrap_or(mail).to_owned();
                if e.who.len() < 100 && !name.is_empty() && !e.who.contains(&name) { e.who.push(name) }
            }
            _ => {}
        }
    }
    let start = e.start?;
    let zone = match start { At::Wall(_, z) => z, _ => None };
    e.rule = rule.and_then(|l| Rule::read(&l.value, zone));
    e.long = match (start, end) {
        (At::Day(a), Some(At::Day(b))) => (b - a).max(1) * DAY,
        (At::Day(_), _) => long.unwrap_or(DAY).max(DAY),
        (_, Some(b)) => {
            let ahead = |z: Option<usize>| move |utc: i64, zones: &[Zone]| z.and_then(|i| zones.get(i)).map_or(0, |z| z.ahead(utc));
            let utc = |a: At| match a { At::Day(d) => d * DAY, At::Utc(t) => t, At::Wall(t, z) => moment(t, &|u| ahead(z)(u, zones)) };
            (utc(b) - utc(start)).max(0)
        }
        _ => long.unwrap_or(0).max(0),
    };
    let link = |name: &str| all.iter().filter(|l| l.name == name).find_map(|l| meeting(&l.value.replace("\\n", " ").replace("\\,", ",").replace("\\;", ";")));
    e.join = ["X-GOOGLE-CONFERENCE", "X-MICROSOFT-SKYPETEAMSMEETINGURL", "URL", "LOCATION", "DESCRIPTION"].iter().find_map(|n| link(n));
    // The room is on the line below then, as a button.
    if e.join.as_deref().is_some_and(|j| e.place.contains(j)) { e.place.clear() }
    Some(e)
}

// What is on which day.

impl Calendar {
    fn utc(&self, a: At, here: &dyn Fn(i64) -> i64) -> i64 {
        match a {
            At::Day(d) => d * DAY,
            At::Utc(t) => t,
            At::Wall(t, None) => moment(t, here),
            At::Wall(t, Some(z)) => moment(t, &|u| self.zones[z].ahead(u)),
        }
    }

    /// Everything from one day to another, in order. `here` says how many seconds the clock on this wall is ahead of
    /// UTC at some moment.
    pub fn between(&self, from: i64, to: i64, here: &dyn Fn(i64) -> i64) -> Vec<Time> {
        let mut moved: HashMap<&str, HashSet<i64>> = HashMap::new();
        for e in &self.events {
            if let Some(a) = e.instead {
                moved.entry(&e.uid).or_default().insert(self.utc(a, here));
            }
        }
        let mut out = Vec::new();
        for (i, e) in self.events.iter().enumerate().filter(|(_, e)| !e.cancelled) {
            let Some(start) = e.start else { continue };
            let not: HashSet<i64> = e.not.iter().map(|a| self.utc(*a, here)).collect();
            // Somebody took out a day, and not a time of it.
            let not_days: HashSet<i64> = e.not.iter().filter_map(|a| match a { At::Day(d) => Some(*d), _ => None }).collect();
            let moved = moved.get(e.uid.as_str()).filter(|_| e.instead.is_none());
            // On the wall where it repeats.
            let (wall, zone) = match start { At::Day(d) => (d * DAY, None), At::Utc(t) => (t, None), At::Wall(t, z) => (t, z) };
            let (day, time) = (wall.div_euclid(DAY), wall.rem_euclid(DAY));
            let put = |d: i64| match start { At::Day(_) => At::Day(d), At::Utc(_) => At::Utc(d * DAY + time), At::Wall(..) => At::Wall(d * DAY + time, zone) };
            // Something long may have begun before, and the day can be another one here.
            let (a, b) = (from - e.long / DAY - 2, to + 2);
            let mut all: BTreeSet<i64> = BTreeSet::new();
            match &e.rule {
                None => drop(all.insert(self.utc(start, here))),
                Some(r) => {
                    let until = r.until.map(|u| match u { At::Day(d) => d * DAY + DAY - 1, u => self.utc(u, here) });
                    // A day that ends it is a day where it repeats.
                    let by_day = matches!(r.until, Some(At::Day(_)));
                    let may = |d: i64| until.is_none_or(|u| if by_day { d * DAY <= u } else { self.utc(put(d), here) <= u });
                    all.extend(r.days(day, a, b, &may).into_iter().map(|d| self.utc(put(d), here)));
                }
            }
            all.extend(e.more.iter().map(|x| self.utc(*x, here)));
            for t in all {
                if not.contains(&t) || moved.is_some_and(|m| m.contains(&t)) {
                    continue;
                }
                let x = if let At::Day(_) = start {
                    let d = t / DAY;
                    Time { start: Date { day: d, minute: None }, end: Date { day: d + e.long / DAY - 1, minute: None }, event: i }
                } else {
                    let on = |t: i64| {
                        let t = t + here(t);
                        Date { day: t.div_euclid(DAY), minute: Some((t.rem_euclid(DAY) / 60) as u16) }
                    };
                    Time { start: on(t), end: on(t + e.long), event: i }
                };
                if !not_days.is_empty() && not_days.contains(&x.start.day) || x.end.day < from || x.start.day > to {
                    continue;
                }
                out.push(x);
            }
            if out.len() > MOST {
                break;
            }
        }
        out.sort_unstable();
        out
    }
}

#[cfg(test)]
#[path = "ics_tests.rs"]
mod tests;
