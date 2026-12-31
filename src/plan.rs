//! Who a task is for, when, and how it comes back. It is part of the checkbox (`Kind::Todo`), so undo, copying and
//! saving have it without knowing. Nothing here draws.
//!
//! A task that comes back is one line that moves to its next day when it is ticked. Nothing has to run at midnight for
//! that: which day it is about, and whether its parts are empty again, is worked out from what is written each time.
//! So two people who tick the same thing without a connection write the same, and it counts once.

use crate::doc::{Data, Kind};
use crate::when::{self, DAYS};
use crate::words::fold;

/// How many people a line can name.
pub const MOST: usize = 4;

/// The people of a task, as the numbers of their accounts. No account has the number 0.
pub type Who = [i64; MOST];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Plan {
    /// Days since 1970. For one that comes back, the day it is waiting for.
    pub day: Option<i32>,
    pub minute: Option<u16>,
    pub who: Who,
    pub every: Option<Every>,
    /// When it was last ticked, and by whom.
    pub done: Option<(i64, i64)>,
    /// Who gave it to somebody else.
    pub by: i64,
    /// When each of `who` got it, in the same order. 0 when that isn't known.
    pub given: [i64; MOST],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Unit {
    Day,
    Week,
    Month,
    Year,
}

/// How a task comes back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Every {
    Days(u16),
    /// Every so many weeks, on these days: the first bit is Monday.
    Weeks(u16, u8),
    /// On this day of the month. 31 is the last one.
    Months(u16, u8),
    /// The first, second, third or fourth such weekday of the month. 5 is the last one.
    Nth(u16, u8, u8),
    /// This month and day.
    Years(u16, u8, u8),
    /// So long after it was done.
    After(u16, Unit),
}

/// The moment something is asked: seconds since 1970, and how far the clock on the wall is from that.
#[derive(Clone, Copy, Debug)]
pub struct Now {
    pub at: i64,
    pub offset: i64,
}

impl Now {
    pub fn day(self) -> i32 {
        (self.at + self.offset).div_euclid(86_400) as i32
    }

    pub fn minute(self) -> u16 {
        ((self.at + self.offset).rem_euclid(86_400) / 60) as u16
    }

    /// When a day begins here.
    pub(crate) fn start(self, day: i32) -> i64 {
        i64::from(day) * 86_400 - self.offset
    }
}

fn ymd(day: i32) -> (i64, i64, i64) {
    when::date(i64::from(day))
}

/// This day of that month, counted from year 0, or the last day it has.
fn in_month(month: i64, d: u8) -> i32 {
    let (y, m) = (month.div_euclid(12), month.rem_euclid(12) + 1);
    (1..=i64::from(d.max(1))).rev().find_map(|d| when::day(y, m, d)).unwrap_or(0) as i32
}

fn nth(month: i64, n: u8, wd: u8) -> i32 {
    if n >= 5 {
        let last = in_month(month, 31);
        return last - (when::weekday(i64::from(last)) as i32 - i32::from(wd)).rem_euclid(7);
    }
    let first = in_month(month, 1);
    first + (i32::from(wd) - when::weekday(i64::from(first)) as i32).rem_euclid(7) + 7 * (i32::from(n.max(1)) - 1)
}

fn month_of(day: i32) -> i64 {
    let (y, m, _) = ymd(day);
    y * 12 + m - 1
}

/// So much later. The 31st and a month is the last day of the next one.
fn later(day: i32, n: u16, u: Unit) -> i32 {
    let (n, d) = (i32::from(n), ymd(day).2 as u8);
    match u {
        Unit::Day => day + n,
        Unit::Week => day + 7 * n,
        Unit::Month => in_month(month_of(day) + i64::from(n), d),
        Unit::Year => in_month(month_of(day) + 12 * i64::from(n), d),
    }
}

impl Every {
    /// The same so many days later, for one that is on `first` then.
    pub(crate) fn moved(self, by: i32, first: i64) -> Every {
        let (_, m, day) = when::date(first);
        match self {
            Every::Weeks(n, on) => { let by = by.rem_euclid(7) as u32; Every::Weeks(n, (u32::from(on) << by | u32::from(on) >> (7 - by)) as u8 & 0x7f) }
            Every::Months(n, _) => Every::Months(n, day as u8),
            Every::Years(n, ..) => Every::Years(n, m as u8, day as u8),
            e => e,
        }
    }

    /// The next time after `day`, which is one of its days.
    pub(crate) fn next(self, day: i32) -> i32 {
        match self {
            Every::Days(n) => day + i32::from(n.max(1)),
            Every::Weeks(n, on) => {
                let wd = when::weekday(i64::from(day)) as i32;
                let has = |d: &i32| on & (1 << d) != 0;
                match (wd + 1..7).find(has) {
                    Some(d) => day + d - wd,
                    None => day - wd + 7 * i32::from(n.max(1)) + (0..7).find(has).unwrap_or(wd),
                }
            }
            Every::Months(n, d) => in_month(month_of(day) + i64::from(n.max(1)), d),
            Every::Nth(n, k, wd) => nth(month_of(day) + i64::from(n.max(1)), k, wd),
            Every::Years(n, m, d) => in_month((ymd(day).0 + i64::from(n.max(1))) * 12 + i64::from(m) - 1, d),
            Every::After(n, u) => later(day, n.max(1), u),
        }
    }

    /// The first of its days that is `day` or later.
    pub fn first(self, day: i32) -> i32 {
        let of = |a: i32, b: i32| if a >= day { a } else { b };
        let month = month_of(day);
        match self {
            Every::Days(_) | Every::After(..) => day,
            Every::Weeks(_, on) => (day..day + 7).find(|d| on & (1 << when::weekday(i64::from(*d))) != 0).unwrap_or(day),
            Every::Months(_, d) => of(in_month(month, d), in_month(month + 1, d)),
            Every::Nth(_, n, wd) => of(nth(month, n, wd), nth(month + 1, n, wd)),
            Every::Years(_, m, d) => {
                let year = ymd(day).0 * 12 + i64::from(m) - 1;
                of(in_month(year, d), in_month(year + 12, d))
            }
        }
    }

    pub fn after(self) -> bool {
        matches!(self, Every::After(..))
    }

    /// "Every Tuesday", "6 months after it is done".
    pub fn words(self) -> String {
        let some = |n: u16, one: &str| if n < 2 { format!("Every {one}") } else { format!("Every {n} {one}s") };
        match self {
            Every::Days(n) => some(n, "day"),
            Every::Weeks(n, on) => {
                let days: Vec<&str> = (0..7).filter(|d| on & (1 << d) != 0).map(|d| DAYS[d]).collect();
                let on = match (on, &days[..]) {
                    (0b001_1111, _) => "weekday".to_owned(),
                    (0b110_0000, _) => "weekend".to_owned(),
                    (0b111_1111, _) => "day".to_owned(),
                    (_, [one]) => (*one).to_owned(),
                    (_, all) => {
                        let short: Vec<&str> = all.iter().map(|d| &d[..3]).collect();
                        format!("{} and {}", short[..short.len().saturating_sub(1)].join(", "), short.last().copied().unwrap_or_default())
                    }
                };
                if n < 2 { format!("Every {on}") } else { format!("Every {n} weeks on {on}") }
            }
            Every::Months(n, 31) => format!("{} on the last day", some(n, "month")),
            Every::Months(n, d) => format!("{} on the {}", some(n, "month"), ordinal(d)),
            Every::Nth(n, k, wd) => format!("{} on the {} {}", some(n, "month"), ["first", "second", "third", "fourth", "last"][usize::from(k.clamp(1, 5)) - 1], DAYS[usize::from(wd % 7)]),
            Every::Years(n, m, d) => format!("{} on {d} {}", some(n, "year"), &when::month_name(i64::from(m))[..3]),
            Every::After(1, Unit::Day) => "The day after it is done".into(),
            Every::After(n, u) => {
                let u = match u { Unit::Day => "day", Unit::Week => "week", Unit::Month => "month", Unit::Year => "year" };
                format!("{n} {u}{} after it is done", if n == 1 { "" } else { "s" })
            }
        }
    }

    pub(crate) fn write(self) -> String {
        match self {
            Every::Days(n) => format!("d{n}"),
            Every::Weeks(n, on) => format!("w{n}.{on}"),
            Every::Months(n, d) => format!("m{n}.{d}"),
            Every::Nth(n, k, wd) => format!("n{n}.{k}.{wd}"),
            Every::Years(n, m, d) => format!("y{n}.{m}.{d}"),
            Every::After(n, u) => format!("a{n}.{}", match u { Unit::Day => 'd', Unit::Week => 'w', Unit::Month => 'm', Unit::Year => 'y' }),
        }
    }

    pub fn read(s: &str) -> Option<Every> {
        let mut p = s.get(1..)?.split('.');
        let n: u16 = p.next()?.parse().ok().filter(|n| (1..=999).contains(n))?;
        let mut small = |min: u8, max: u8| p.next()?.parse::<u8>().ok().filter(|x| (min..=max).contains(x));
        Some(match s.as_bytes()[0] {
            b'd' => Every::Days(n),
            b'w' => Every::Weeks(n, small(1, 127)?),
            b'm' => Every::Months(n, small(1, 31)?),
            b'n' => Every::Nth(n, small(1, 5)?, small(0, 6)?),
            b'y' => Every::Years(n, small(1, 12)?, small(1, 31)?),
            b'a' => Every::After(n, match p.next()? { "d" => Unit::Day, "w" => Unit::Week, "m" => Unit::Month, "y" => Unit::Year, _ => return None }),
            _ => return None,
        })
    }
}

fn ordinal(n: u8) -> String {
    let end = match (n % 10, n % 100) { (_, 11..=13) => "th", (1, _) => "st", (2, _) => "nd", (3, _) => "rd", _ => "th" };
    format!("{n}{end}")
}

/// What the parts of a plan are called where it is kept. Each is a field of its own in a synced note, so that one
/// person can move the day while another gives it to somebody.
pub const KEYS: [&str; 7] = ["d", "t", "w", "r", "x", "g", "h"];

impl Plan {
    pub const NONE: Plan = Plan { day: None, minute: None, who: [0; MOST], every: None, done: None, by: 0, given: [0; MOST] };

    pub fn is_none(&self) -> bool {
        *self == Plan::NONE
    }

    /// It says something that a person planned, more than that it was ticked.
    pub fn planned(&self) -> bool {
        self.day.is_some() || self.every.is_some() || self.who != [0; MOST]
    }

    pub fn people(&self) -> impl Iterator<Item = i64> + use<> {
        self.who.into_iter().filter(|p| *p != 0)
    }

    pub fn give(&mut self, who: i64, on: bool) -> bool {
        let mut all: Vec<(i64, i64)> = self.who.into_iter().zip(self.given).filter(|p| p.0 != 0 && p.0 != who).collect();
        if on {
            all.push((who, 0));
        }
        if all.len() > MOST {
            return false;
        }
        (self.who, self.given) = ([0; MOST], [0; MOST]);
        for (i, (p, at)) in all.into_iter().enumerate() { (self.who[i], self.given[i]) = (p, at) }
        true
    }

    /// When this one of `who` got it.
    pub fn got(&self, who: i64) -> Option<i64> {
        self.who.iter().position(|p| *p == who && who != 0).map(|i| self.given[i]).filter(|at| *at != 0)
    }

    /// Who gave it and when, once its people changed. Those who had it already keep their time.
    pub fn signed(mut self, was: &Plan, me: i64, at: i64) -> Plan {
        if self.who == was.who { return Plan { given: was.given, by: was.by, ..self } }
        self.by = if self.people().any(|x| x != me) { me } else { 0 };
        for (i, p) in self.who.into_iter().enumerate() {
            self.given[i] = if p == 0 || p == me || self.by == 0 { 0 } else if was.who.contains(&p) { was.got(p).unwrap_or(0) } else { at };
        }
        self
    }

    /// ` d=20834 t=600`, with a space in front of each, or nothing.
    pub fn write(&self) -> String {
        let mut out = String::new();
        let mut put = |k: &str, v: String| out.push_str(&format!(" {k}={v}"));
        if let Some(d) = self.day { put("d", d.to_string()) }
        if let Some(m) = self.minute { put("t", m.to_string()) }
        if self.who != [0; MOST] { put("w", self.people().map(|p| p.to_string()).collect::<Vec<_>>().join(",")) }
        if let Some(e) = self.every { put("r", e.write()) }
        if let Some((at, who)) = self.done { put("x", format!("{at},{who}")) }
        if self.by != 0 { put("g", self.by.to_string()) }
        let since: Vec<String> = self.people().filter_map(|p| Some(format!("{p},{}", self.got(p)?))).collect();
        if !since.is_empty() { put("h", since.join(",")) }
        out
    }

    /// Reads what it knows and leaves out the rest.
    pub fn read(s: &str) -> Plan {
        let mut p = Plan::NONE;
        let mut since = "";
        for (k, v) in s.split(' ').filter_map(|x| x.split_once('=')) {
            match k {
                // From 1970 to the year 9999, so that nothing below can go too far.
                "d" => p.day = v.parse().ok().filter(|d| (0..2_932_897).contains(d)),
                "t" => p.minute = v.parse().ok().filter(|m| *m < 1440),
                "w" => for x in v.split(',').filter_map(|x| x.parse().ok()).filter(|x| *x != 0) { p.give(x, true); },
                "r" => p.every = Every::read(v),
                "x" => p.done = v.split_once(',').and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))),
                "g" => p.by = v.parse().unwrap_or(0),
                "h" => since = v,
                _ => {}
            }
        }
        let all: Vec<i64> = since.split(',').map(|x| x.parse().unwrap_or(0)).collect();
        for x in all.chunks_exact(2) {
            if let Some(i) = p.who.iter().position(|w| *w == x[0] && x[0] != 0) { p.given[i] = x[1] }
        }
        p
    }

    /// The day it is about now. Of days that were missed it is the last one: they never pile up.
    pub fn due(&self, today: i32) -> Option<i32> {
        let mut d = self.day?;
        let Some(e) = self.every.filter(|e| !e.after()) else { return Some(d) };
        if let Every::Days(n) = e {
            let n = i32::from(n.max(1));
            return Some(if d < today { d + (today - d) / n * n } else { d });
        }
        loop {
            let next = e.next(d);
            if next > today || next <= d {
                return Some(d);
            }
            d = next;
        }
    }

    /// Ticks from this moment and before are of the time before.
    fn since(&self, now: Now) -> i64 {
        let Some(_) = self.every else { return i64::MIN };
        let rolled = self.due(now.day()).filter(|d| Some(*d) != self.day).map_or(i64::MIN, |d| now.start(d) - 1);
        self.done.map_or(i64::MIN, |x| x.0).max(rolled)
    }

    /// The day after this one was done.
    fn advance(&mut self, now: Now) {
        let Some(e) = self.every else { return };
        let today = now.day();
        if e.after() {
            self.day = Some(e.next(today));
            return;
        }
        let mut d = self.due(today).unwrap_or(today);
        loop {
            let next = e.next(d);
            if next <= d {
                break;
            }
            d = next;
            if d > today {
                break;
            }
        }
        self.day = Some(d);
    }

    /// How it stands against now.
    pub fn stands(&self, now: Now) -> Stands {
        let today = now.day();
        match self.due(today) {
            None => Stands::Free,
            Some(d) if d < today => Stands::Late(today - d),
            Some(d) if d == today && self.minute.is_some_and(|m| m < now.minute()) => Stands::Late(0),
            Some(d) if d == today => Stands::Today,
            Some(d) => Stands::In(d - today),
        }
    }

    /// "3 days late", "Today, 16:00", "Tomorrow", "Fri 15 Jan".
    pub fn day_words(&self, now: Now) -> Option<String> {
        let today = now.day();
        let d = self.due(today)?;
        let time = self.minute.map(when::clock);
        let with = |s: String| time.as_ref().map_or(s.clone(), |t| format!("{s}, {t}"));
        Some(match self.stands(now) {
            Stands::Late(0) => with("Late today".into()),
            Stands::Late(1) => with("Yesterday".into()),
            Stands::Late(n) if n < 100 => format!("{n} days late"),
            Stands::Today => with("Today".into()),
            Stands::In(1) => with("Tomorrow".into()),
            _ => with(when::day_words(i64::from(d), i64::from(today))),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    /// So many days. None are hours.
    Late(i32),
    Today,
    In(i32),
    /// It has no day.
    Free,
}

// Lists. A task that is followed by tasks further in has those as its parts.

/// The tasks that `i` is a part of, the nearest first.
fn over(kinds: &[Kind], i: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let Some(Kind::Todo { mut level, .. }) = kinds.get(i).copied() else { return out };
    for j in (0..i).rev() {
        if level == 0 {
            break;
        }
        match kinds[j].level() {
            None => break,
            Some(l) if l < level => {
                level = l;
                if matches!(kinds[j], Kind::Todo { .. }) {
                    out.push(j);
                }
            }
            _ => {}
        }
    }
    out
}

fn parts(kinds: &[Kind], i: usize) -> impl Iterator<Item = usize> + '_ {
    let level = kinds[i].level().unwrap_or(0);
    (i + 1..kinds.len()).take_while(move |j| kinds[*j].level().is_some_and(|l| l > level)).filter(|j| matches!(kinds[*j], Kind::Todo { .. }))
}

fn plan(k: Kind) -> Plan {
    if let Kind::Todo { plan, .. } = k { plan } else { Plan::NONE }
}

/// Whether a task is ticked now. Under one that comes back it is empty again each time.
pub fn ticked(kinds: &[Kind], i: usize, now: Now) -> bool {
    let Some(Kind::Todo { done: true, plan: p, .. }) = kinds.get(i).copied() else { return false };
    let since = over(kinds, i).into_iter().map(|j| plan(kinds[j]).since(now)).max().unwrap_or(i64::MIN);
    since == i64::MIN || p.done.is_some_and(|x| x.0 > since)
}

/// Everybody who has a task: those it names, or else those of the task it is a part of.
pub fn people(kinds: &[Kind], i: usize) -> Who {
    std::iter::once(i).chain(over(kinds, i)).map(|j| plan(kinds[j]).who).find(|w| *w != [0; MOST]).unwrap_or_default()
}

/// What changes when a task is ticked, or unticked. The last part that is ticked ticks what it is a part of, when that
/// has a day, a person or comes back.
pub fn tick(kinds: &[Kind], i: usize, now: Now, me: i64) -> Vec<(usize, Kind)> {
    let mut all = kinds.to_vec();
    let above = over(kinds, i);
    let Some(Kind::Todo { level, plan: mut p, .. }) = kinds.get(i).copied() else { return Vec::new() };
    let put = |all: &mut Vec<Kind>, j: usize| {
        let Kind::Todo { level, mut plan, .. } = all[j] else { return };
        // Never at the moment something above it was emptied, or it would be empty as well.
        let since = over(all, j).into_iter().map(|k| self::plan(all[k]).since(now)).max().unwrap_or(i64::MIN);
        plan.done = Some((now.at.max(since.saturating_add(1)), me));
        plan.advance(now);
        all[j] = Kind::Todo { level, done: plan.every.is_none(), plan };
    };
    if ticked(kinds, i, now) {
        p.done = None;
        all[i] = Kind::Todo { level, done: false, plan: p };
        for j in above {
            // It was done because of this one.
            if let Kind::Todo { level, done: true, mut plan } = all[j]
                && plan.planned()
            {
                plan.done = None;
                all[j] = Kind::Todo { level, done: false, plan };
            }
        }
    } else {
        // Who did it and when is only written where somebody will ask.
        if p.planned() || above.iter().any(|j| plan(kinds[*j]).planned()) {
            put(&mut all, i);
        } else {
            all[i] = Kind::Todo { level, done: true, plan: p };
        }
        for j in above {
            if !plan(all[j]).planned() {
                continue;
            }
            if !parts(&all, j).all(|k| ticked(&all, k, now)) {
                break;
            }
            put(&mut all, j);
        }
    }
    all.into_iter().enumerate().filter(|(j, k)| kinds[*j] != *k).collect()
}

/// The same blocks, with every checkbox ticked or empty as it is now. For what is written somewhere else.
pub fn settled(blocks: &[Data], now: Now) -> Vec<Data> {
    let mut out = blocks.to_vec();
    if out.iter().any(|d| matches!(d.kind, Kind::Todo { done: true, .. })) {
        let kinds: Vec<Kind> = blocks.iter().map(|d| d.kind).collect();
        for (i, d) in out.iter_mut().enumerate() {
            if let Kind::Todo { done, .. } = &mut d.kind { *done = *done && ticked(&kinds, i, now) }
        }
    }
    out
}

// In words and signs, for what leaves the app and comes in. Tasks in Obsidian have a sign for each part of a plan, at the
// end of the line, and other apps know them too.

const REPEAT: char = '\u{1f501}';
const DAY: char = '\u{1f4c5}';
const DONE: char = '\u{2705}';
const TIME: char = '\u{23f0}';
/// Those that also stand before a day there. The first two are used when there is no other day.
const SIGNS: [char; 5] = ['\u{23f3}', '\u{1f6eb}', '\u{2795}', '\u{274c}', '\u{1f194}'];

fn iso(day: i32) -> String {
    let (y, m, d) = ymd(day);
    format!("{y:04}-{m:02}-{d:02}")
}

fn from_iso(s: &str) -> Option<i32> {
    let mut p = s.get(..10)?.split('-').map(|x| x.parse::<i64>().ok());
    when::day(p.next()??, p.next()??, p.next()??).filter(|d| (0..2_932_897).contains(d)).map(|d| d as i32)
}

impl Every {
    /// As Obsidian writes it.
    fn rule(self) -> String {
        match self {
            Every::After(n, u) => {
                let u = match u { Unit::Day => "day", Unit::Week => "week", Unit::Month => "month", Unit::Year => "year" };
                if n == 1 { format!("every {u} when done") } else { format!("every {n} {u}s when done") }
            }
            e => e.words().replacen("Every", "every", 1),
        }
    }

    fn read_rule(s: &str, day: i32) -> Option<Every> {
        let low = fold(s.trim());
        match low.strip_suffix(" when done") {
            Some(r) => match read_every(r, day)? {
                Every::Days(n) => Some(Every::After(n, Unit::Day)),
                Every::Weeks(n, _) => Some(Every::After(n, Unit::Week)),
                Every::Months(n, _) | Every::Nth(n, ..) => Some(Every::After(n, Unit::Month)),
                Every::Years(n, ..) => Some(Every::After(n, Unit::Year)),
                e => Some(e),
            },
            None => read_every(&low.replace("on the last", "on the last day").replace("last day day", "last day"), day).or_else(|| read_every(&low, day)),
        }
    }
}

impl Plan {
    /// When and how often in words that stay true: "Every Friday, 10:00" or "Fri 1 Jan 2027".
    pub fn said(&self, done: bool) -> Option<String> {
        let time = self.minute.map(|m| format!(", {}", when::clock(m))).unwrap_or_default();
        match (self.every, self.day) {
            (Some(e), _) => Some(e.words() + &time),
            (None, Some(d)) if !done => Some(when::day_words(i64::from(d), 0) + &time),
            _ => None,
        }
    }

    /// With a space in front, or nothing.
    pub fn signs(&self, done: bool, offset: i64) -> String {
        let mut out = String::new();
        if let Some(m) = self.minute { out.push_str(&format!(" {TIME} {}", when::clock(m))) }
        if let Some(e) = self.every { out.push_str(&format!(" {REPEAT} {}", e.rule())) }
        if let Some(d) = self.day { out.push_str(&format!(" {DAY} {}", iso(d))) }
        if let Some((at, _)) = self.done.filter(|_| done) { out.push_str(&format!(" {DONE} {}", iso(Now { at, offset }.day()))) }
        out
    }
}

/// Takes the signs out of the words of a checkbox and into its plan. What isn't understood stays in the words.
pub fn from_signs(d: &mut Data) {
    let Kind::Todo { level, done, plan: mut p } = d.kind else { return };
    if !d.text.contains([DAY, REPEAT, DONE, TIME, SIGNS[0], SIGNS[1]]) {
        return;
    }
    // The words of a sign end where the next one begins.
    let piece = |text: &str, sign: char| {
        let a = text.find(sign)?;
        let from = a + sign.len_utf8();
        let rest = &text[from..];
        let end = rest.find(|c: char| [DAY, REPEAT, DONE, TIME].contains(&c) || SIGNS.contains(&c) || matches!(c, '\n' | '#')).unwrap_or(rest.len());
        // Some have a mark behind them that makes them coloured.
        let skip = rest[..end].len() - rest[..end].trim_start_matches(['\u{fe0f}', ' ']).len();
        Some((a, from + skip, from + end))
    };
    let cut = |d: &mut Data, a: usize, b: usize| {
        let a = d.text[..a].trim_end_matches(' ').len();
        d.remove(a..b);
    };
    for sign in [DAY, SIGNS[0], SIGNS[1]] {
        if p.day.is_none() && let Some((a, from, _)) = piece(&d.text, sign) && let Some(x) = from_iso(&d.text[from..]) {
            p.day = Some(x);
            cut(d, a, from + 10);
        }
    }
    if let Some((a, from, end)) = piece(&d.text, REPEAT) && let Some(e) = Every::read_rule(&d.text[from..end], p.day.unwrap_or(0)) {
        let end = from + d.text[from..end].trim_end().len();
        // One that is done came back as another line.
        if !done {
            p.every = Some(e);
        }
        cut(d, a, end);
    }
    if let Some((a, from, end)) = piece(&d.text, TIME) {
        let word = d.text[from..end].split(' ').next().unwrap_or_default();
        if let Some(m) = when::read_time(word).filter(|_| p.day.is_some() && word.contains(':')) {
            let end = from + word.len();
            p.minute = Some(m);
            cut(d, a, end);
        }
    }
    if let Some((a, from, _)) = piece(&d.text, DONE).filter(|_| done) && let Some(x) = from_iso(&d.text[from..]) {
        p.done = Some((i64::from(x) * 86_400 + 43_200, 0));
        cut(d, a, from + 10);
    }
    if p.every.is_some() && p.day.is_none() { p.every = None }
    d.kind = Kind::Todo { level, done, plan: p };
}

// Reading a line as it is typed.

/// What was understood at the end of a line, and where that begins.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub at: usize,
    pub plan: Plan,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Piece {
    Day(i32),
    Minute(u16),
    Every(Raw),
    Who(i64),
}

/// How often, before it is known from which day.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Raw {
    n: u16,
    unit: Unit,
    on: On,
    minute: Option<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum On {
    /// The day it begins.
    Same,
    Week(u8),
    Month(u8),
    Nth(u8, u8),
    Year(u8, u8),
    After,
}

impl Raw {
    fn from(self, day: i32) -> Every {
        let (_, m, d) = ymd(day);
        let n = self.n;
        match (self.unit, self.on) {
            (u, On::After) => Every::After(n, u),
            (_, On::Week(on)) => Every::Weeks(n, on),
            (_, On::Month(d)) => Every::Months(n, d),
            (_, On::Nth(k, wd)) => Every::Nth(n, k, wd),
            (_, On::Year(m, d)) => Every::Years(n, m, d),
            (Unit::Day, _) => Every::Days(n),
            (Unit::Week, _) => Every::Weeks(n, 1 << when::weekday(i64::from(day))),
            (Unit::Month, _) => Every::Months(n, d as u8),
            (Unit::Year, _) => Every::Years(n, m as u8, d as u8),
        }
    }
}

fn number(s: &str) -> Option<u16> {
    const WORDS: [&str; 12] = ["one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve"];
    s.parse().ok().or_else(|| WORDS.iter().position(|w| *w == s).map(|i| i as u16 + 1)).or((s == "a" || s == "an").then_some(1)).filter(|n| (1..=999).contains(n))
}

fn unit(s: &str) -> Option<Unit> {
    Some(match s.strip_suffix('s').unwrap_or(s) {
        "day" => Unit::Day,
        "week" => Unit::Week,
        "month" => Unit::Month,
        "year" => Unit::Year,
        _ => return None,
    })
}

/// "mon", "tues", "wednesday", "fridays".
fn weekday(s: &str) -> Option<u8> {
    let s = if s.len() > 5 { s.strip_suffix('s').unwrap_or(s) } else { s };
    DAYS.iter().position(|d| s.len() >= 3 && d.to_ascii_lowercase().starts_with(s)).map(|i| i as u8)
}

fn monthday(s: &str) -> Option<u8> {
    let n = ["st", "nd", "rd", "th"].iter().find_map(|e| s.strip_suffix(e)).unwrap_or(s);
    n.parse().ok().filter(|d| (1..=31).contains(d))
}

fn which(s: &str) -> Option<u8> {
    [("first", 1), ("1st", 1), ("second", 2), ("2nd", 2), ("third", 3), ("3rd", 3), ("fourth", 4), ("4th", 4), ("last", 5)].iter().find(|x| x.0 == s).map(|x| x.1)
}

/// "every 2 weeks on tuesday", "daily", "6 months after it is done".
fn often(w: &[&str]) -> Option<Raw> {
    let raw = |n, unit, on| Some(Raw { n, unit, on, minute: None });
    let at = |minute| Some(Raw { n: 1, unit: Unit::Day, on: On::Same, minute: Some(minute) });
    match w {
        ["daily"] => return raw(1, Unit::Day, On::Same),
        ["weekly"] => return raw(1, Unit::Week, On::Same),
        ["monthly"] => return raw(1, Unit::Month, On::Same),
        ["yearly"] => return raw(1, Unit::Year, On::Same),
        [n, u, "after", rest @ ..] | ["every", n, u, "after", rest @ ..] if number(n).is_some() && matches!(rest, ["done" | "that"] | ["it", "is" | "was", "done"] | ["it's" | "it\u{2019}s" | "its" | "being", "done"] | ["the", "last", "one" | "time"]) =>
            return raw(number(n)?, unit(u)?, On::After),
        _ => {}
    }
    let ["every" | "each", rest @ ..] = w else { return None };
    let (n, rest) = match rest {
        ["other", ..] => (2, &rest[1..]),
        [n, u, ..] if unit(u).is_some() => match number(n) { Some(n) => (n, &rest[1..]), None => (1, rest) },
        _ => (1, rest),
    };
    // Weekdays in a row, with commas and "and" between them.
    let days = |w: &[&str]| -> Option<u8> {
        let mut on = 0;
        for x in w.iter().filter(|x| !matches!(**x, "and" | "&" | "on")) {
            on |= match *x { "weekday" | "weekdays" => 0b001_1111, "weekend" | "weekends" => 0b110_0000, x => 1 << weekday(x)? };
        }
        (on != 0).then_some(on)
    };
    match rest {
        ["day"] | ["days"] => raw(n, Unit::Day, On::Same),
        ["morning"] => at(8 * 60),
        ["noon"] => at(12 * 60),
        ["afternoon"] => at(15 * 60),
        ["evening"] => at(18 * 60),
        ["night"] => at(21 * 60),
        ["week" | "weeks", "on", days_ @ ..] => raw(n, Unit::Week, On::Week(days(days_)?)),
        ["month" | "months", "on", "the", "last", "day"] | ["last", "day", "of", "the", "month"] => raw(n, Unit::Month, On::Month(31)),
        ["month" | "months", "on", "the", k, d] | [k, d, "of", "the" | "each" | "every", "month"] if which(k).is_some() => raw(n, Unit::Month, On::Nth(which(k)?, weekday(d)?)),
        ["month" | "months", "on", "the", d] | ["month" | "months", "on", d] => raw(n, Unit::Month, On::Month(monthday(d)?)),
        [d, "of", "the", "month"] => raw(n, Unit::Month, On::Month(monthday(d)?)),
        [d] if d.as_bytes()[0].is_ascii_digit() && d.len() > 2 => raw(1, Unit::Month, On::Month(monthday(d)?)),
        ["year" | "years", "on", d @ ..] | d @ [_, _] if !d.is_empty() && days(d).is_none() => {
            // A leap year has every day there is.
            let (_, m, d) = when::date(when::read_day(&d.join(" "), when::day(2028, 1, 1)?)?);
            raw(n, Unit::Year, On::Year(m as u8, d as u8))
        }
        [u] if unit(u).is_some() => raw(n, unit(u)?, On::Same),
        all => raw(n, Unit::Week, On::Week(days(all)?)),
    }
}

/// How often, typed into a field: with or without "every".
pub fn read_every(s: &str, day: i32) -> Option<Every> {
    let s = fold(&s.replace(',', " "));
    let w: Vec<&str> = s.split_whitespace().collect();
    if w.is_empty() || w.len() > 12 {
        return None;
    }
    let with: Vec<&str> = std::iter::once("every").chain(w.iter().copied()).collect();
    often(&w).or_else(|| often(&with)).map(|r| r.from(day))
}

/// A few words that say one thing. `w` is folded; `raw` is as typed.
fn piece(w: &[&str], raw: &str, today: i32, names: &[(i64, String)]) -> Option<Piece> {
    if let Some(name) = raw.strip_prefix('@').or_else(|| raw.strip_prefix("for @")) {
        let name = fold(name);
        if name.is_empty() {
            return None;
        }
        // All of a name, or its first word when only one person has that.
        let whole = names.iter().find(|n| fold(&n.1) == name);
        let mut firsts = names.iter().filter(|n| fold(&n.1).split(' ').next() == Some(name.as_str()));
        return whole.or_else(|| firsts.next().filter(|_| firsts.next().is_none())).map(|n| Piece::Who(n.0));
    }
    if let Some(r) = often(w) {
        return Some(Piece::Every(r));
    }
    let time = |s: &str| (s.contains(':') || s.ends_with("am") || s.ends_with("pm")).then(|| when::read_time(s)).flatten();
    match w {
        ["at", "noon"] => return Some(Piece::Minute(720)),
        ["at", rest @ ..] if rest.len() < 3 => return when::read_time(&rest.concat()).map(Piece::Minute),
        [t] if time(t).is_some() => return time(t).map(Piece::Minute),
        [n, "am" | "pm"] => return when::read_time(&format!("{n}{}", w[1])).map(Piece::Minute),
        ["on", "the", d] if d.as_bytes()[0].is_ascii_digit() => return monthday(d).map(|d| Piece::Day(Every::Months(1, d).first(today))),
        _ => {}
    }
    let (sure, rest) = match w { ["on" | "by" | "until" | "from" | "starting" | "before", rest @ ..] => (true, rest), _ => (false, w) };
    let named = |p: &&str| p.len() >= 3 && (1..=12).any(|m| fold(when::month_name(m)).starts_with(*p));
    let clear = match rest {
        ["today" | "tomorrow"] | ["next", "week"] => true,
        // "sat" and "sun" are words as well.
        [d] if weekday(d).is_some() => sure || d.len() > 5,
        ["next" | "this", d] => weekday(d).is_some(),
        ["in", n, u] => number(n).is_some() && unit(u).is_some(),
        [a, b] | [a, b, _] if named(a) || named(b) => true,
        [_, a, b] | [_, a, b, _] if weekday(rest[0]).is_some() => named(a) || named(b),
        [one] => sure && one.contains(['.', '/', '-']) && one.as_bytes()[0].is_ascii_digit() || one.len() == 10 && one.matches('-').count() == 2,
        _ => false,
    };
    if !clear {
        return None;
    }
    if let ["in", n, u] = rest {
        return Some(Piece::Day(later(today, number(n)?, unit(u)?)));
    }
    let s = if let ["this", d] = rest { (*d).to_owned() } else { rest.join(" ") };
    when::read_day(&s, i64::from(today)).filter(|d| (i64::from(today) - 60..2_932_897).contains(d)).map(|d| Piece::Day(d as i32))
}

/// Who, when and how often, from the end of what is typed: "Clean the oven @Teo every friday at 10". `names` are those
/// who could have it.
pub fn read(text: &str, now: Now, names: &[(i64, String)]) -> Option<Said> {
    let end = text.trim_end().len();
    // Long texts don't end in a plan, and only their end is looked at.
    let mut from = end.saturating_sub(160);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut at = None;
    for (i, c) in text[from..end].char_indices().map(|(i, c)| (i + from, c)).chain([(end, ' ')]) {
        if c.is_whitespace() || c == ',' {
            if let Some(a) = at.take() { spans.push((a, i)) }
        } else if at.is_none() {
            at = Some(i);
        }
    }
    let folded: Vec<String> = spans.iter().map(|(a, b)| fold(&text[*a..*b])).collect();
    let words: Vec<&str> = folded.iter().map(String::as_str).collect();
    let today = now.day();
    let (mut left, mut found) = (words.len(), Vec::<Piece>::new());
    'more: while left > 0 {
        for n in (1..=left.min(12)).rev() {
            let a = left - n;
            if words[a..left].iter().any(|w| w.is_empty()) {
                continue;
            }
            let Some(p) = piece(&words[a..left], &text[spans[a].0..spans[left - 1].1], today, names) else { continue };
            let again = found.iter().any(|f| std::mem::discriminant(f) == std::mem::discriminant(&p) && (!matches!(p, Piece::Who(_)) || *f == p));
            if again || found.iter().filter(|f| matches!(f, Piece::Who(_))).count() == MOST {
                break 'more;
            }
            found.push(p);
            left = a;
            continue 'more;
        }
        break;
    }
    // Something has to be left to do.
    if found.is_empty() || left == 0 || !text[..spans[left - 1].1].chars().any(char::is_alphanumeric) {
        return None;
    }
    let mut plan = Plan::NONE;
    let (mut day, mut raw) = (None, None);
    for p in found.into_iter().rev() {
        match p {
            Piece::Day(d) => day = Some(d),
            Piece::Minute(m) => plan.minute = Some(m),
            Piece::Every(r) => raw = Some(r),
            Piece::Who(w) => { plan.give(w, true); }
        }
    }
    plan.minute = plan.minute.or(raw.and_then(|r| r.minute));
    if day.is_some() || raw.is_some() || plan.minute.is_some() {
        // A time that is over today is tomorrow's.
        let over = plan.minute.is_some_and(|m| m <= now.minute());
        let d = day.unwrap_or(today + i32::from(over));
        plan.every = raw.map(|r| r.from(d));
        plan.day = Some(plan.every.map_or(d, |e| e.first(d)));
    }
    Some(Said { at: spans[left - 1].1, plan })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sunday 27 December 2026, 10:00 in a place one hour ahead.
    const NOW: Now = Now { at: 1_798_362_000, offset: 3600 };

    fn on(y: i64, m: i64, d: i64) -> i32 {
        when::day(y, m, d).unwrap() as i32
    }

    fn at(day: i32) -> Now {
        Now { at: NOW.start(day) + 10 * 3600, offset: NOW.offset }
    }

    fn todo(level: u8, plan: Plan) -> Kind {
        Kind::Todo { level, done: false, plan }
    }

    fn put(k: &mut [Kind], i: usize, now: Now, me: i64) {
        for (j, x) in tick(k, i, now, me) {
            k[j] = x;
        }
    }

    fn all(k: &[Kind], now: Now) -> Vec<bool> {
        (0..k.len()).map(|i| ticked(k, i, now)).collect()
    }

    #[test]
    fn a_plan_goes_out_in_signs_and_comes_back() {
        for every in [Every::Days(1), Every::Days(3), Every::Weeks(1, 16), Every::Weeks(2, 18), Every::Weeks(1, 31), Every::Months(1, 25), Every::Months(3, 31), Every::Nth(1, 5, 4), Every::Nth(2, 1, 0), Every::Years(1, 9, 4),
            Every::After(6, Unit::Month), Every::After(1, Unit::Week), Every::After(2, Unit::Day), Every::After(1, Unit::Year)] {
            let plan = Plan { day: Some(20_820), minute: Some(600), every: Some(every), ..Plan::NONE };
            let mut d = Data::new(todo(1, Plan::NONE), format!("Clean the oven{}", plan.signs(false, 3600)));
            from_signs(&mut d);
            assert_eq!((d.text.as_str(), d.kind), ("Clean the oven", todo(1, plan)), "{every:?} as {}", plan.signs(false, 3600));
        }
        // As other apps write them.
        for (line, words, says) in [
            ("Pay the rent \u{1f501} every month on the 1st \u{1f4c5} 2027-01-01 #home", "Pay the rent #home", "d=20819 r=m1.1"),
            ("Swim \u{1f501} every week on Tuesday, Friday \u{23f3} 2027-01-01", "Swim", "d=20819 r=w1.18"),
            ("Filter \u{1f53c} \u{1f501} every 3 months when done \u{1f4c5}\u{fe0f} 2027-01-01", "Filter \u{1f53c}", "d=20819 r=a3.m"),
            ("Read \u{1f4c5} someday", "Read \u{1f4c5} someday", ""),
            ("Sing \u{1f501} when it rains", "Sing \u{1f501} when it rains", ""),
        ] {
            let mut d = Data::new(todo(0, Plan::NONE), line);
            from_signs(&mut d);
            assert_eq!((d.text.as_str(), plan(d.kind).write().trim()), (words, says), "{line}");
        }
        let mut d = Data::new(Kind::Todo { level: 0, done: true, plan: Plan::NONE }, "Old \u{1f501} every day \u{1f4c5} 2026-12-01 \u{2705} 2026-12-02");
        from_signs(&mut d);
        assert_eq!(d.text, "Old");
        assert!(plan(d.kind).every.is_none() && plan(d.kind).done.is_some(), "a done one came back as another line");
    }

    #[test]
    fn the_end_of_a_line_is_understood() {
        assert_eq!((NOW.day(), NOW.minute()), (on(2026, 12, 27), 600));
        let names = [(4, "Teo Hall".to_owned()), (7, "Ana".to_owned()), (9, "Mina Berg".to_owned()), (10, "Mina Olsen".to_owned())];
        for (typed, keeps, says) in [
            ("Clean the oven @Teo every friday", "Clean the oven", "d=20819 w=4 r=w1.16"),
            ("Clean the oven every friday at 10, @ana", "Clean the oven", "d=20819 t=600 w=7 r=w1.16"),
            ("Call Mina @mina olsen @Teo tomorrow 9:30", "Call Mina", "d=20815 t=570 w=10,4"),
            ("Rotate the milk every morning", "Rotate the milk", "d=20815 t=480 r=d1"),
            ("Descale the ice machine 6 months after it is done", "Descale the ice machine", "d=20814 r=a6.m"),
            ("Descale it every six months after done", "Descale it", "d=20814 r=a6.m"),
            ("Payroll closes every month on the 25th", "Payroll closes", "d=20843 r=m1.25"),
            ("Payroll every 25th", "Payroll", "d=20843 r=m1.25"),
            ("Rent every last day of the month", "Rent", "d=20818 r=m1.31"),
            ("Staff meeting every first monday of the month", "Staff meeting", "d=20822 r=n1.1.0"),
            ("Bins every other tuesday", "Bins", "d=20816 r=w2.2"),
            ("Bins every 2 weeks on tue and fri", "Bins", "d=20816 r=w2.18"),
            ("Open the gym every weekday", "Open the gym", "d=20815 r=w1.31"),
            ("Train every mon, wed and fri at 7am", "Train", "d=20815 t=420 r=w1.21"),
            ("Birthday of Ana every 4 september", "Birthday of Ana", "d=21065 r=y1.9.4"),
            ("Insurance every year on 29 feb", "Insurance", "d=20877 r=y1.2.29"),
            ("Sandwich shopping weekly", "Sandwich shopping", "d=20814 r=w1.64"),
            ("Send the price on Friday", "Send the price", "d=20819"),
            ("Send the price by fri", "Send the price", "d=20819"),
            ("Send it 14 Jan 2027 at 9", "Send it", "d=20832 t=540"),
            ("Send it in two weeks", "Send it", "d=20828"),
            ("Send it on the 3rd", "Send it", "d=20821"),
            ("Bake at 8pm", "Bake", "d=20814 t=1200"),
            ("Bake at 8", "Bake", "d=20815 t=480"),
            ("Çok güzel İş tomorrow", "Çok güzel İş", "d=20815"),
        ] {
            let got = read(typed, NOW, &names).unwrap_or_else(|| panic!("{typed} is not understood"));
            assert_eq!((&typed[..got.at], got.plan.write().trim_start()), (keeps, says), "{typed}");
        }
        for plain in ["", "Friday", "tomorrow", "@Teo", "Read about every day life", "Sit in the sun", "Cut it to 1/2", "Buy 10", "Call @nobody", "Ask @mina",
            "mail ana@example.com", "The day after tomorrowland", "Every little thing", "Take the 9", "March", "Every", "every every every", "Walk 5", "Look at", "- every friday"] {
            assert_eq!(read(plain, NOW, &names), None, "{plain}");
        }
        // Whatever is typed, nothing breaks.
        let bits = ["every", "@", "@Teo", "at", "on", "the", "31", "é", "İ", "fri", ",", "of", "month", "after", "done", "0", "999", "next", "in", "-", "last", "day", "2", "weeks", "it", "is", "\u{301}", "\n", "feb"];
        let mut n = 7_u64;
        for _ in 0..20_000 {
            let mut s = String::from("do ");
            for _ in 0..6 {
                n = n.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
                s.push_str(bits[(n >> 33) as usize % bits.len()]);
                if n >> 40 & 3 != 0 { s.push(' ') }
            }
            if let Some(x) = read(&s, NOW, &names) {
                assert!(s.is_char_boundary(x.at) && Plan::read(&x.plan.write()) == x.plan, "{s}");
                assert!(x.plan.day.is_none_or(|d| d >= NOW.day() - 60), "{s}");
            }
        }
    }

    #[test]
    fn a_field_for_how_often_needs_no_every() {
        let d = on(2027, 1, 14);
        for (s, want) in [("2 weeks", "Every 2 weeks on Thursday"), ("every day", "Every day"), ("tuesday", "Every Tuesday"), ("mon, wed, fri", "Every Mon, Wed and Fri"), ("month", "Every month on the 14th"),
            ("month on the last day", "Every month on the last day"), ("3 months after it's done", "3 months after it is done"), ("1 day after done", "The day after it is done"), ("other month", "Every 2 months on the 14th"),
            ("last friday of the month", "Every month on the last Friday"), ("year", "Every year on 14 Jan"), ("weekend", "Every weekend"), ("22nd", "Every month on the 22nd")] {
            assert_eq!(read_every(s, d).map(Every::words).as_deref(), Some(want), "{s}");
        }
        for s in ["", "sometimes", "0 days", "1000 days", "every"] {
            assert_eq!(read_every(s, d), None, "{s}");
        }
    }

    #[test]
    fn it_is_kept_as_it_was() {
        let full = Plan { day: Some(20_834), minute: Some(600), who: [12, 15, 0, 0], every: Some(Every::Weeks(2, 18)), done: Some((1_798_000_000, 12)), by: 3, given: [0; MOST] };
        assert_eq!(full.write(), " d=20834 t=600 w=12,15 r=w2.18 x=1798000000,12 g=3");
        assert_eq!(Plan::read(&full.write()), full);
        assert_eq!((Plan::NONE.write(), Plan::read("")), (String::new(), Plan::NONE));
        // Something from later, or broken, is left out and hurts nothing.
        assert_eq!(Plan::read("d=1 q=9 r=z4 t=1440 x=1 w=,a,0"), Plan { day: Some(1), ..Plan::NONE });
        for r in ["w1.0", "w0.3", "m1.32", "n1.6.0", "n1.1.7", "y1.13.1", "a1.q", "d", "", "d1000"] {
            assert_eq!(Plan::read(&format!("r={r}")).every, None, "{r}");
        }
        let mut p = full;
        assert!(p.give(20, true) && p.give(21, true) && !p.give(22, true) && p.give(12, false));
        assert_eq!(p.people().collect::<Vec<_>>(), [15, 20, 21]);
    }

    #[test]
    fn the_next_days_are_right() {
        let run = |e: Every, from: i32, n: usize| {
            let mut out = vec![e.first(from)];
            while out.len() < n { out.push(e.next(*out.last().unwrap())) }
            out.into_iter().map(|d| { let (_, m, d) = ymd(d); (m, d) }).collect::<Vec<_>>()
        };
        let d = on(2027, 1, 28);
        assert_eq!(run(Every::Months(1, 31), d, 4), [(1, 31), (2, 28), (3, 31), (4, 30)]);
        assert_eq!(run(Every::Months(1, 29), d, 3), [(1, 29), (2, 28), (3, 29)], "a short month doesn't make the next one shorter");
        assert_eq!(run(Every::Weeks(2, 0b10010), on(2027, 1, 13), 4), [(1, 15), (1, 26), (1, 29), (2, 9)]);
        assert_eq!(run(Every::Nth(1, 5, 4), d, 3), [(1, 29), (2, 26), (3, 26)]);
        assert_eq!(run(Every::Nth(2, 1, 0), d, 3), [(2, 1), (4, 5), (6, 7)]);
        assert_eq!(run(Every::Years(1, 2, 29), d, 3), [(2, 28), (2, 29), (2, 28)]);
        assert_eq!((later(on(2027, 1, 31), 1, Unit::Month), later(on(2028, 2, 29), 1, Unit::Year)), (on(2027, 2, 28), on(2029, 2, 28)));
    }

    #[test]
    fn missed_ones_do_not_pile_up() {
        let tue = on(2027, 1, 5);
        let mut k = vec![todo(0, Plan { day: Some(tue), every: Some(Every::Weeks(1, 2)), ..Plan::NONE })];
        // Two Tuesdays later it is about the last one, and once ticked about the next.
        let now = at(tue + 16);
        assert_eq!((plan(k[0]).due(now.day()), plan(k[0]).stands(now)), (Some(tue + 14), Stands::Late(2)));
        put(&mut k, 0, now, 5);
        assert_eq!((plan(k[0]).day, plan(k[0]).done, all(&k, now)), (Some(tue + 21), Some((now.at, 5)), vec![false]));
        // Done early, it is the one after the one that was done.
        put(&mut k, 0, at(tue + 19), 5);
        assert_eq!(plan(k[0]).day, Some(tue + 28));
        // One that counts from when it was done.
        let mut k = vec![todo(0, Plan { day: Some(tue), every: Some(Every::After(6, Unit::Month)), ..Plan::NONE })];
        assert_eq!(plan(k[0]).stands(now), Stands::Late(16));
        put(&mut k, 0, now, 5);
        assert_eq!(plan(k[0]).day, Some(on(2027, 7, 21)));
        // Every day is never late, only today.
        let p = Plan { day: Some(tue), every: Some(Every::Days(1)), ..Plan::NONE };
        assert_eq!(p.stands(at(tue + 400)), Stands::Today);
        assert_eq!(Plan { day: Some(0), every: Some(Every::Days(3)), ..Plan::NONE }.due(20_000), Some(19_998));
    }

    #[test]
    fn two_ticks_without_a_connection_count_once() {
        let fri = on(2027, 1, 8);
        for every in [Every::Weeks(1, 16), Every::Days(1), Every::Months(1, 8), Every::After(6, Unit::Month)] {
            let k = vec![todo(0, Plan { day: Some(fri), every: Some(every), ..Plan::NONE })];
            let day = |me, at| tick(&k, 0, at, me).into_iter().map(|x| plan(x.1).day).collect::<Vec<_>>();
            assert_eq!(day(4, at(fri)), day(7, Now { at: at(fri).at + 3000, ..NOW }), "{every:?}");
        }
    }

    #[test]
    fn a_whole_list_comes_back_empty() {
        let mon = on(2027, 1, 4);
        // Opening the gym, every morning, with three parts, and something else after it.
        let mut k = vec![todo(0, Plan { day: Some(mon), every: Some(Every::Days(1)), ..Plan::NONE }), todo(1, Plan::NONE), todo(1, Plan::NONE), todo(2, Plan::NONE), todo(0, Plan::NONE)];
        put(&mut k, 1, at(mon), 4);
        put(&mut k, 2, at(mon), 7);
        assert_eq!(all(&k, at(mon)), [false, true, true, false, false]);
        assert_eq!(plan(k[1]).done, Some((at(mon).at, 4)), "who, and when");
        // Nobody finished it. The next morning it is empty, without anything having run.
        assert_eq!(all(&k, at(mon + 1)), [false; 5]);
        put(&mut k, 1, at(mon + 1), 4);
        put(&mut k, 2, at(mon + 1), 4);
        assert_eq!(all(&k, at(mon + 1)), [false, true, true, false, false]);
        // The last part finishes it, and it waits for the next day with nothing ticked.
        put(&mut k, 3, at(mon + 1), 4);
        assert_eq!((all(&k, at(mon + 1)), plan(k[0]).day), (vec![false; 5], Some(mon + 2)));
        assert_eq!(plan(k[0]).done, Some((at(mon + 1).at, 4)));
        // A part ticked in that same second still counts.
        put(&mut k, 1, at(mon + 1), 4);
        assert_eq!(all(&k, at(mon + 1)), [false, true, false, false, false]);
        assert_eq!(all(&k, at(mon + 2)), [false, true, false, false, false], "done early for tomorrow");
        assert_eq!(all(&k, at(mon + 3)), [false; 5]);
        // Taken back.
        put(&mut k, 1, at(mon + 2), 4);
        assert_eq!(all(&k, at(mon + 2)), [false; 5]);
    }

    #[test]
    fn everybody_ticks_their_own_part() {
        let mut k = vec![todo(0, Plan { day: Some(on(2027, 1, 25)), who: [7, 0, 0, 0], ..Plan::NONE }), todo(1, Plan { who: [4, 0, 0, 0], ..Plan::NONE }), todo(1, Plan::NONE)];
        assert_eq!((people(&k, 1)[0], people(&k, 2)[0], people(&k, 0)[0]), (4, 7, 7), "a part without a name is for whoever has the whole");
        put(&mut k, 1, NOW, 4);
        assert_eq!(all(&k, NOW), [false, true, false]);
        put(&mut k, 2, NOW, 9);
        assert_eq!((all(&k, NOW), plan(k[0]).done.unwrap().1), (vec![true; 3], 9));
        // One that wasn't done after all opens the whole again.
        put(&mut k, 1, NOW, 4);
        assert_eq!(all(&k, NOW), [false, false, true]);
        // Lists without a plan are ticked line by line, as always, and nothing is written about who did it.
        let mut k = vec![todo(0, Plan::NONE), todo(1, Plan::NONE)];
        put(&mut k, 1, NOW, 4);
        assert_eq!((all(&k, NOW), plan(k[1])), (vec![false, true], Plan::NONE));
        // A line of words between them ends the list.
        let k = vec![todo(0, Plan { who: [7, 0, 0, 0], ..Plan::NONE }), Kind::Text, todo(1, Plan::NONE)];
        assert_eq!(people(&k, 2), [0; MOST]);
    }

    #[test]
    fn it_is_kept_who_got_it_when() {
        let mut p = Plan::NONE;
        p.give(7, true);
        let p = p.signed(&Plan::NONE, 3, 100);
        assert_eq!((p.by, p.got(7), p.write().as_str()), (3, Some(100), " w=7 g=3 h=7,100"));
        assert_eq!(Plan::read(&p.write()), p);
        // Somebody else gets it too, and somebody goes.
        let mut q = p;
        q.give(9, true);
        let q = q.signed(&p, 3, 200);
        assert_eq!((q.got(7), q.got(9)), (Some(100), Some(200)));
        let mut r = q;
        r.give(7, false);
        let r = r.signed(&q, 3, 300);
        assert_eq!((r.got(7), r.got(9)), (None, Some(200)));
        // Only the day changed.
        assert_eq!(Plan { day: Some(5), ..q }.signed(&q, 4, 400), Plan { day: Some(5), ..q });
        // For oneself it says nothing, and what an older version wrote has no time.
        let mut m = Plan::NONE;
        m.give(3, true);
        assert_eq!((m.signed(&Plan::NONE, 3, 100).by, m.signed(&Plan::NONE, 3, 100).got(3)), (0, None));
        assert_eq!((Plan::read(" w=7,9 g=3").got(7), Plan::read(" w=7,9 g=3 h=8,5,x,9,9,60").got(9)), (None, Some(60)));
    }

    #[test]
    fn days_are_said_as_people_say_them() {
        let d = NOW.day();
        let words = |day: i32, minute: Option<u16>| Plan { day: Some(day), minute, ..Plan::NONE }.day_words(NOW).unwrap();
        assert_eq!([words(d, None), words(d, Some(960)), words(d, Some(480)), words(d + 1, Some(960)), words(d + 5, None), words(d - 1, None), words(d - 3, Some(3))],
            ["Today", "Today, 16:00", "Late today, 08:00", "Tomorrow, 16:00", "Fri 1 Jan", "Yesterday", "3 days late"]);
    }
}
