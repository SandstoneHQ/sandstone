//! What an event is besides the day and the hour it begins: how long it goes on, how it comes back, and when it reminds.
//!
//! An event that comes back is one note. Its other times are worked out from the first one, so nothing has to be made ahead, and what is
//! written in it is there for all of them. One that somebody changed by itself is left out of the row, and is a note of its own.

use crate::plan::Every;
use crate::store::Head;
use crate::when::{self, Date};

pub const DAY: u32 = 1440;
/// The longest that something goes on, in days.
pub const LONGEST: i64 = 366;
/// How long before its start one with an hour reminds, when nobody chose.
pub const USUAL: i32 = 10;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Times {
    /// In minutes. Without an hour it is so many more days, in minutes too. 0 when nobody said.
    pub long: u32,
    pub every: Option<Every>,
    /// The last day that it can come back on.
    pub until: Option<i32>,
    /// Days that are left out, the first one too.
    pub skip: Vec<i32>,
    pub remind: Remind,
}

/// When it reminds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Remind {
    /// Ten minutes before, or in the morning when it has no hour.
    #[default]
    Usual,
    /// So many minutes before that. One without an hour counts from the morning.
    Before(i32),
    Never,
}

impl Remind {
    fn write(self) -> Option<String> {
        match self { Remind::Usual => None, Remind::Before(n) => Some(n.to_string()), Remind::Never => Some("-".into()) }
    }

    fn read(s: &str) -> Remind {
        if s == "-" { Remind::Never } else { s.parse().ok().filter(|n| (0..=40_320).contains(n)).map_or(Remind::Usual, Remind::Before) }
    }

    /// "10 minutes before", "At the start", "The day before".
    pub fn words(self, hour: bool) -> String {
        match (self, hour) {
            (Remind::Never, _) => "No reminder".into(),
            (Remind::Usual, true) => Remind::Before(USUAL).words(true),
            (Remind::Usual | Remind::Before(0), false) => "In the morning".into(),
            (Remind::Before(0), true) => "At the start".into(),
            (Remind::Before(1440), false) => "The morning before".into(),
            (Remind::Before(n), _) => {
                let some = |n: i32, one: &str| format!("{n} {one}{} before", if n == 1 { "" } else { "s" });
                match n { n if n % 10_080 == 0 => some(n / 10_080, "week"), n if n % 1440 == 0 => some(n / 1440, "day"), n if n % 60 == 0 => some(n / 60, "hour"), n => some(n, "minute") }
            }
        }
    }
}

/// The same in the middle of a sentence.
pub fn small(words: &str) -> String {
    let mut c = words.chars();
    c.next().map_or(String::new(), |f| f.to_lowercase().chain(c).collect())
}

/// The days from `from` to `to` that a note is on, each with the day on which that time of it begins.
pub fn days(h: &Head, from: i64, to: i64) -> Vec<(i64, i64)> {
    let Some(d) = h.date else { return Vec::new() };
    if h.times.is_none() { return if (from..=to).contains(&d.day) { vec![(d.day, d.day)] } else { Vec::new() } }
    let over = h.times.over(d);
    let mut out: Vec<(i64, i64)> = Vec::new();
    for start in h.times.starts(d, from, to) {
        // One that is longer than the time until the next is over when that begins.
        out.retain(|x| x.0 < start);
        out.extend((start.max(from)..=(start + over).min(to)).map(|day| (day, start)));
    }
    out
}

/// The first of them.
pub fn first(h: &Head, from: i64, to: i64) -> Option<(i64, i64)> {
    let start = h.times.next(h.date?, from)?;
    Some((start.max(from), start)).filter(|x| x.0 <= to)
}

/// What the parts are called where a note is kept. Each is on its own there, so that one person can make an event longer while another
/// one lets it come back every week.
pub const FACTS: [&str; 5] = ["long", "every", "until", "skip", "remind"];

impl Times {
    pub fn is_none(&self) -> bool { *self == Times::default() }

    /// Each part that somebody chose, by its name in `FACTS`.
    pub fn parts(&self) -> Vec<(&'static str, String)> {
        let skip: Vec<String> = self.skip.iter().map(i32::to_string).collect();
        let all = [(self.long > 0).then(|| self.long.to_string()), self.every.map(Every::write), self.until.map(|d| d.to_string()), (!skip.is_empty()).then(|| skip.join(",")), self.remind.write()];
        FACTS.into_iter().zip(all).filter_map(|(k, v)| Some((k, v?))).collect()
    }

    /// What isn't understood is left out.
    pub fn from_parts(part: impl Fn(&str) -> Option<String>) -> Times {
        let mut skip: Vec<i32> = part("skip").unwrap_or_default().split(',').filter_map(|d| d.parse().ok()).collect();
        skip.sort_unstable();
        skip.dedup();
        Times {
            long: part("long").and_then(|n| n.parse().ok()).filter(|n| i64::from(*n) <= LONGEST * i64::from(DAY)).unwrap_or(0),
            // Nothing says that an event is done, so none waits for that.
            every: part("every").and_then(|e| Every::read(&e)).filter(|e| !e.after()),
            until: part("until").and_then(|d| d.parse().ok()), skip, remind: part("remind").map_or(Remind::Usual, |r| Remind::read(&r)),
        }
    }

    /// `long=60 every=w1.4`, as the list of notes keeps it. None when nobody chose anything.
    pub fn write(&self) -> Option<String> {
        let all: Vec<String> = self.parts().into_iter().map(|(k, v)| format!("{k}={v}")).collect();
        (!all.is_empty()).then(|| all.join(" "))
    }

    pub fn read(s: &str) -> Times {
        Times::from_parts(|k| s.split(' ').filter_map(|p| p.split_once('=')).find(|p| p.0 == k).map(|p| p.1.to_owned()))
    }

    /// So many more days than the one it begins on.
    pub fn over(&self, d: Date) -> i64 {
        match d.minute {
            // One that ends at midnight isn't there the day after.
            Some(m) => i64::from((u32::from(m) + self.long.max(1) - 1) / DAY),
            None => i64::from(self.long / DAY),
        }
    }

    /// When it ends, if somebody said. Without an hour that is its last day.
    pub fn end(&self, d: Date) -> Option<Date> {
        if self.long == 0 { return None }
        Some(match d.minute {
            Some(m) => { let all = u32::from(m) + self.long; Date { day: d.day + i64::from(all / DAY), minute: Some((all % DAY) as u16) } }
            None => Date { day: d.day + i64::from(self.long / DAY), minute: None },
        })
    }

    /// The days it begins on, of which it touches one from `from` to `to`.
    pub fn starts(&self, d: Date, from: i64, to: i64) -> Vec<i64> {
        let over = self.over(d);
        let fits = |day: i64| day + over >= from && day <= to && !self.skip.iter().any(|s| i64::from(*s) == day);
        let mut out = Vec::new();
        if fits(d.day) { out.push(d.day) }
        let (Some(e), Ok(mut day)) = (self.every, i32::try_from(d.day)) else { return out };
        let last = self.until.map_or(to, |u| i64::from(u).min(to));
        // Years of days that are over aren't gone through one by one.
        let round = match e { Every::Days(n) => i64::from(n.max(1)), Every::Weeks(n, _) => 7 * i64::from(n.max(1)), _ => 0 };
        if round > 0 { day += ((from - over - i64::from(day)).max(0) / round * round) as i32 }
        if i64::from(day) != d.day && i64::from(day) <= last && fits(i64::from(day)) { out.push(i64::from(day)) }
        loop {
            let next = e.next(day);
            if next <= day || i64::from(next) > last { return out }
            day = next;
            if fits(i64::from(day)) { out.push(i64::from(day)) }
        }
    }

    /// The day on which the one begins that is on `day`. Of several, the last to begin.
    pub fn on(&self, d: Date, day: i64) -> Option<i64> { self.starts(d, day, day).pop() }

    /// The first one that isn't over on `day`.
    pub fn next(&self, d: Date, day: i64) -> Option<i64> {
        // The 29th of February comes back after eight years at the most.
        [40, 400, 8 * 366 + 1].into_iter().find_map(|far| self.starts(d, day, day + far).into_iter().next())
    }

    /// Whether it is there more than once.
    pub fn again(&self) -> bool { self.every.is_some() }

    /// "10:00 to 11:30", "10:00", or nothing.
    pub fn hours(&self, d: Date) -> Option<String> {
        let from = when::clock(d.minute?);
        Some(self.end(d).and_then(|e| e.minute).map_or(from.clone(), |to| format!("{from} to {}", when::clock(to))))
    }

    /// "Fri 1 Jan, 10:00 to 11:30", "Fri 1 Jan to Sun 3 Jan".
    pub fn words(&self, d: Date, today: i64) -> String {
        let day = when::day_words(d.day, today);
        match (self.end(d), self.hours(d)) {
            (Some(e), Some(_)) if self.over(d) > 0 => format!("{} to {}", when::date_words(d, today), when::date_words(e, today)),
            (_, Some(hours)) => format!("{day}, {hours}"),
            (Some(e), None) if e.day > d.day => format!("{day} to {}", when::day_words(e.day, today)),
            _ => day,
        }
    }

    /// "Every Tuesday until Fri 26 Feb".
    pub fn every_words(&self, today: i64) -> Option<String> {
        let e = self.every?.words();
        Some(self.until.map_or(e.clone(), |u| format!("{e} until {}", when::day_words(i64::from(u), today))))
    }

    /// The lines of it over a note that leaves as a file, which `read_line` understands.
    pub fn lines(&self, d: Date) -> String {
        let day = |d: i64| { let (y, m, day) = when::date(d); format!("{y:04}-{m:02}-{day:02}") };
        let mut out = String::new();
        if let Some(e) = self.end(d) { out += &format!("ends: {}{}\n", day(e.day), e.minute.map(|m| format!(" {}", when::clock(m))).unwrap_or_default()) }
        if let Some(e) = self.every { out += &format!("repeats: {}\n", small(&e.words())) }
        if let Some(u) = self.until { out += &format!("until: {}\n", day(i64::from(u))) }
        if !self.skip.is_empty() { out += &format!("except: {}\n", self.skip.iter().map(|s| day(i64::from(*s))).collect::<Vec<_>>().join(", ")) }
        match self.remind { Remind::Usual => {} Remind::Never => out += "reminder: none\n", Remind::Before(n) => out += &format!("reminder: {n} minutes before\n") }
        out
    }

    /// Takes one of those lines. False when it isn't one, or can't be read.
    pub fn read_line(&mut self, key: &str, value: &str, d: Date, today: i64) -> bool {
        let day = |s: &str| when::read_day(s, today).and_then(|d| i32::try_from(d).ok());
        match key {
            "ends" | "end" => match crate::event::read_end(value, d, today) { Some(n) => self.long = n, None => return false },
            "repeats" | "repeat" => match i32::try_from(d.day).ok().and_then(|from| crate::plan::read_every(value, from)).filter(|e| !e.after()) { Some(e) => self.every = Some(e), None => return false },
            "until" => match day(value) { Some(u) => self.until = Some(u), None => return false },
            "except" => { self.skip = value.split(',').filter_map(|x| day(x.trim())).collect(); self.skip.sort_unstable() }
            "reminder" => {
                let words = value.trim().to_lowercase();
                self.remind = if matches!(words.as_str(), "none" | "no" | "never" | "off") { Remind::Never } else {
                    match crate::event::read_length(words.trim_end_matches("before").trim()).and_then(|n| i32::try_from(n).ok()) { Some(n) => Remind::Before(n), None if words.starts_with('0') || words.starts_with("at the") => Remind::Before(0), None => return false }
                };
            }
            _ => return false,
        }
        true
    }

    /// What these are after the date went from one to the other: without a date there is nothing that goes on or comes back, and on another
    /// day what was left out and the last day go along.
    pub fn after(&self, was: Option<Date>, now: Option<Date>) -> Times {
        match (was, now) {
            _ if was == now || self.is_none() => self.clone(),
            (Some(a), Some(b)) => {
                let by = i32::try_from(b.day - a.day).unwrap_or(0);
                let mut t = if by == 0 { self.clone() } else { self.moved(by, b.day) };
                // Only whole days stay when the hour comes or goes.
                if a.minute.is_some() != b.minute.is_some() { t.long = t.long / 1440 * 1440 }
                t
            }
            _ => Times::default(),
        }
    }

    /// The same so many days later, when it begins on `first` then.
    pub fn moved(&self, by: i32, first: i64) -> Times {
        Times { every: self.every.map(|e| e.moved(by, first)), until: self.until.map(|u| u + by), skip: self.skip.iter().map(|s| s + by).collect(), ..self.clone() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Monday 28 December 2026.
    const MON: i64 = 20_815;

    fn at(day: i64, minute: impl Into<Option<u16>>) -> Date { Date { day, minute: minute.into() } }

    #[test]
    fn it_is_kept_as_it_was() {
        let t = Times { long: 90, every: Some(Every::Weeks(2, 0b10)), until: Some(20_900), skip: vec![20_830, 20_844], remind: Remind::Before(60) };
        assert_eq!(t.write().as_deref(), Some("long=90 every=w2.2 until=20900 skip=20830,20844 remind=60"));
        assert_eq!(Times::read(&t.write().unwrap()), t);
        assert_eq!((Times::default().write(), Times::read("")), (None, Times::default()));
        // What makes no sense is left out, and the rest counts.
        assert_eq!(Times::read("long=-5 every=x until=soon skip=20830,,a,20830 remind=- more=1"), Times { skip: vec![20_830], remind: Remind::Never, ..Times::default() });
        assert_eq!(Times::read("every=a2.d").every, None, "nothing says that an event is done");
    }

    #[test]
    fn it_comes_back_on_its_days() {
        assert_eq!(when::weekday(MON), 0);
        let weekly = Times { every: Some(Every::Weeks(1, 1)), ..Times::default() };
        assert_eq!(weekly.starts(at(MON, 600), MON, MON + 21), [MON, MON + 7, MON + 14, MON + 21]);
        // Years later as soon as at once.
        assert_eq!(weekly.starts(at(MON, 600), MON + 70_001, MON + 70_014), [MON + 70_007, MON + 70_014]);
        let some = Times { until: Some(MON as i32 + 14), skip: vec![MON as i32, MON as i32 + 7], ..weekly.clone() };
        assert_eq!(some.starts(at(MON, None), MON - 5, MON + 90), [MON + 14]);
        assert_eq!((some.next(at(MON, None), MON), some.next(at(MON, None), MON + 15)), (Some(MON + 14), None));
        // Two weekdays every second week.
        let two = Times { every: Some(Every::Weeks(2, 0b1001)), ..Times::default() };
        assert_eq!(two.starts(at(MON, None), MON, MON + 20), [MON, MON + 3, MON + 14, MON + 17]);
        assert_eq!(two.starts(at(MON, None), MON + 15, MON + 31), [MON + 17, MON + 28, MON + 31]);
        let daily = Times { every: Some(Every::Days(3)), ..Times::default() };
        assert_eq!(daily.starts(at(MON, None), MON + 4, MON + 9), [MON + 6, MON + 9]);
        // The 31st is the last day of each month.
        let monthly = Times { every: Some(Every::Months(1, 31)), ..Times::default() };
        assert_eq!(monthly.starts(at(MON + 3, None), MON, MON + 70).into_iter().map(|d| when::date(d).2).collect::<Vec<_>>(), [31, 31, 28]);
        // Before it begins there is nothing.
        assert!(weekly.starts(at(MON, None), MON - 30, MON - 1).is_empty());
    }

    #[test]
    fn it_goes_on_over_days() {
        let trip = Times { long: 2 * DAY, ..Times::default() };
        assert_eq!((trip.over(at(MON, None)), trip.end(at(MON, None))), (2, Some(at(MON + 2, None))));
        for (day, on) in [(-1, None), (0, Some(MON)), (2, Some(MON)), (3, None)] { assert_eq!(trip.on(at(MON, None), MON + day), on) }
        assert_eq!(trip.words(at(MON, None), MON), "Mon 28 Dec to Wed 30 Dec");
        // Until midnight is one day, and a minute more is two.
        let night = |long: u32| Times { long, ..Times::default() };
        assert_eq!([night(120), night(121), night(0)].map(|t| t.over(at(MON, 22 * 60))), [0, 1, 0]);
        assert_eq!(night(90).words(at(MON, 600), MON), "Mon 28 Dec, 10:00 to 11:30");
        assert_eq!(night(300).words(at(MON, 22 * 60), MON), "Mon 28 Dec, 22:00 to Tue 29 Dec, 03:00");
        assert_eq!(night(0).words(at(MON, 600), MON), "Mon 28 Dec, 10:00");
        // Three days every week, seen from the middle of one.
        let shift = Times { long: 2 * DAY, every: Some(Every::Weeks(1, 1)), ..Times::default() };
        assert_eq!(shift.starts(at(MON, None), MON + 8, MON + 8), [MON + 7]);
    }

    #[test]
    fn it_goes_along_with_its_date() {
        let monday = when::day(2027, 3, 1).unwrap();
        let on = |day: i64, minute| Some(Date { day, minute });
        let t = Times { long: 1500, every: crate::plan::read_every("every monday", monday as i32), until: Some(monday as i32 + 28), skip: vec![monday as i32 + 7], ..Times::default() };
        assert_eq!(t.after(on(monday, Some(600)), on(monday, Some(600))), t);
        let later = t.after(on(monday, Some(600)), on(monday + 1, Some(600)));
        assert_eq!((later.until, later.skip.clone()), (Some(monday as i32 + 29), vec![monday as i32 + 8]));
        assert_eq!(later.starts(Date { day: monday + 1, minute: Some(600) }, monday, monday + 40), [monday + 1, monday + 15, monday + 22, monday + 29]);
        assert_eq!(later.after(on(monday + 1, Some(600)), on(monday, Some(600))), t, "and back");
        assert_eq!(t.after(on(monday, Some(600)), on(monday, None)).long, 1440);
        assert!(t.after(on(monday, Some(600)), None).is_none() && t.after(None, on(monday, None)).is_none(), "without a date nothing comes back");
    }

    #[test]
    fn it_says_when_it_reminds() {
        let says = |r: Remind, hour| r.words(hour);
        assert_eq!(says(Remind::Usual, true), "10 minutes before");
        assert_eq!(says(Remind::Usual, false), "In the morning");
        assert_eq!(says(Remind::Before(0), true), "At the start");
        assert_eq!([60, 120, 1440, 10_080].map(|n| says(Remind::Before(n), true)), ["1 hour before", "2 hours before", "1 day before", "1 week before"]);
        assert_eq!(says(Remind::Before(1440), false), "The morning before");
        assert_eq!(says(Remind::Never, true), "No reminder");
    }
}
