//! Dates in words, for the list and under the title.

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August",
    "September", "October", "November", "December"];

/// How far from the real time the sample notes are. Only they and a test change it.
static AWAY: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

pub fn now() -> i64 {
    std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_secs() as i64) + AWAY.load(std::sync::atomic::Ordering::Relaxed) + ahead()
}

/// Lets a test live at another moment. Only in a build for testing.
#[cfg(debug_assertions)]
pub fn be(at: i64) {
    pretend(at);
}

/// So many days ahead with `SANDSTONE_DAYS_AHEAD`, so that the tests can be run on any day of a year. Only in a build for testing.
#[cfg(debug_assertions)]
fn ahead() -> i64 {
    static AHEAD: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *AHEAD.get_or_init(|| std::env::var("SANDSTONE_DAYS_AHEAD").ok().and_then(|d| d.parse::<i64>().ok()).unwrap_or(0) * 86_400)
}

#[cfg(not(debug_assertions))]
fn ahead() -> i64 { 0 }

/// Pretends that it is `at`, so that a picture taken next month looks the same.
pub(crate) fn pretend(at: i64) {
    AWAY.store(0, std::sync::atomic::Ordering::Relaxed);
    AWAY.store(at - now(), std::sync::atomic::Ordering::Relaxed);
}

/// Where the person is as services call it, such as `Europe/Berlin`. UTC when the device doesn't say.
pub fn zone() -> &'static str {
    static ZONE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ZONE.get_or_init(|| {
        #[cfg(target_os = "android")]
        let says = std::process::Command::new("getprop").arg("persist.sys.timezone").output().ok().and_then(|o| String::from_utf8(o.stdout).ok());
        #[cfg(not(target_os = "android"))]
        let says = std::fs::canonicalize("/etc/localtime").ok().and_then(|p| Some(p.to_str()?.rsplit_once("zoneinfo/")?.1.to_owned()));
        says.map(|z| z.trim().trim_start_matches("posix/").to_owned()).filter(|z| zoned(z)).unwrap_or_else(|| "UTC".into())
    })
}

/// It is a name like `Europe/Berlin` or `UTC`.
fn zoned(z: &str) -> bool {
    !z.is_empty() && z.len() < 60 && z.starts_with(|c: char| c.is_ascii_alphabetic()) && z.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '_' | '-' | '+'))
}

/// Year, month (1 to 12) and day of a count of days since 1970.
pub fn date(days: i64) -> (i64, i64, i64) {
    // Counted from 1 March 0000, so the leap day comes last.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// Days since 1970 of a date that exists.
pub fn day(y: i64, m: i64, d: i64) -> Option<i64> {
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || !(1..=9999).contains(&y) {
        return None;
    }
    let y2 = y - i64::from(m <= 2);
    let era = y2.div_euclid(400);
    let yoe = y2.rem_euclid(400);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let n = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    (date(n) == (y, m, d)).then_some(n)
}

pub fn today(offset: i64) -> i64 {
    (now() + offset).div_euclid(86_400)
}

/// 0 is Monday.
pub fn weekday(day: i64) -> usize {
    (day + 3).rem_euclid(7) as usize
}

/// A day a note is about, as on a calendar on the wall, and the minute of that day if it has a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub day: i64,
    pub minute: Option<u16>,
}

pub const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

pub fn month_name(m: i64) -> &'static str {
    MONTHS[(m - 1).rem_euclid(12) as usize]
}

/// "Sat 14 Nov", with the year when it could be meant for another one. In December nobody needs it to know which January is next.
pub fn day_words(d: i64, today: i64) -> String {
    let (y, m, n) = date(d);
    let near = (-45..=183).contains(&(d - today));
    let year = if near || y == date(today).0 { String::new() } else { format!(" {y}") };
    format!("{} {n} {}{year}", &DAYS[weekday(d)][..3], &month_name(m)[..3])
}

pub fn clock(minute: u16) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

/// "Sat 14 Nov, 10:00".
pub fn date_words(d: Date, today: i64) -> String {
    let day = day_words(d.day, today);
    d.minute.map_or(day.clone(), |m| format!("{day}, {}", clock(m)))
}

/// The day somebody means: "14 Nov", "14.11.2026", "2026-11-14", "tomorrow", "fri", "in 3 days". Without a year it is
/// the next such day, unless that passed less than two months ago.
pub fn read_day(s: &str, today: i64) -> Option<i64> {
    let s = crate::words::fold(s.trim());
    let parts: Vec<&str> = s.split(|c: char| !c.is_alphanumeric()).filter(|p| !p.is_empty()).collect();
    let begins = |name: &str, p: &str| p.len() >= 3 && name.to_ascii_lowercase().starts_with(p);
    match parts[..] {
        ["today"] => return Some(today),
        ["tomorrow"] => return Some(today + 1),
        ["yesterday"] => return Some(today - 1),
        ["next", "week"] => return Some(today + 7),
        ["in", n, d] if d.starts_with("day") => return Some(today + count(n).filter(|n| *n < 40_000)?),
        ["in", n, d] if d.starts_with("week") => return Some(today + 7 * count(n).filter(|n| *n < 5_000)?),
        ["next", "month"] => return after_months(today, 1),
        ["next", "year"] => return after_months(today, 12),
        ["in", n, d] if d.starts_with("month") => return after_months(today, count(n).filter(|n| *n < 1_200)?),
        ["in", n, d] if d.starts_with("year") => return after_months(today, 12 * count(n).filter(|n| *n < 100)?),
        [w] | ["next", w] if DAYS.iter().any(|d| begins(d, w)) => {
            let at = DAYS.iter().position(|d| begins(d, w))?;
            // Asked for on that very day, it is the one in a week.
            let ahead = (at as i64 - weekday(today) as i64 - 1).rem_euclid(7) + 1;
            return Some(today + ahead);
        }
        _ => {}
    }
    // A weekday in front, as this app writes it, says nothing new.
    let parts = if parts.len() > 2 && DAYS.iter().any(|d| begins(d, parts[0])) { &parts[1..] } else { &parts[..] };
    let num = |p: &str| p.trim_end_matches(|c: char| c.is_ascii_alphabetic()).parse::<i64>().ok();
    let month = |p: &str| (1..=12).find(|m| begins(month_name(*m), p)).or_else(|| p.parse().ok());
    let named = |p: &str| (1..=12).any(|m| begins(month_name(m), p));
    let (y, m, d) = match parts {
        [y, m, d] if y.len() == 4 => (Some(num(y)?), month(m)?, num(d)?),
        [m, d, rest @ ..] if named(m) => (rest.first().and_then(|y| num(y)), month(m)?, num(d)?),
        [d, m, rest @ ..] if rest.len() < 2 => (rest.first().and_then(|y| num(y)), month(m)?, num(d)?),
        _ => return None,
    };
    if let Some(y) = y {
        return day(if y < 100 { y + 2000 } else { y }, m, d);
    }
    let this = date(today).0;
    match day(this, m, d) {
        Some(x) if x >= today - 60 => Some(x),
        // 29 February waits for a year that has it.
        _ => (this + 1..this + 9).find_map(|y| day(y, m, d)),
    }
}

fn count(n: &str) -> Option<i64> {
    if matches!(n, "a" | "an" | "one") { Some(1) } else { n.parse().ok() }
}

/// The same day of a later month, or its last one when that is shorter.
fn after_months(today: i64, n: i64) -> Option<i64> {
    let (y, m, d) = date(today);
    let m = y * 12 + m - 1 + n;
    (0..4).find_map(|less| day(m.div_euclid(12), m.rem_euclid(12) + 1, d - less))
}

/// "10", "10:30", "10.30", "1030", "9pm".
pub fn read_time(s: &str) -> Option<u16> {
    let s = s.trim().to_lowercase().replace(' ', "");
    let (s, add) = match (s.strip_suffix("pm"), s.strip_suffix("am")) {
        (Some(s), _) => (s, Some(12)),
        (_, Some(s)) => (s, Some(0)),
        _ => (s.as_str(), None),
    };
    let (h, m) = match s.split_once([':', '.', 'h']) {
        Some((h, "")) => (h, "0"),
        Some(x) => x,
        None if s.len() > 2 && s.is_ascii() => s.split_at(s.len() - 2),
        None => (s, "0"),
    };
    let (mut h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
    if let Some(add) = add {
        if !(1..=12).contains(&h) {
            return None;
        }
        h = h % 12 + add;
    }
    (h < 24 && m < 60).then(|| h * 60 + m)
}

/// "14:05" today, "Yesterday", "12 Nov", or "12 Nov 2025". In January nobody needs the year to know which December was last.
pub fn short(t: i64, now: i64, offset: i64) -> String {
    let (t, now) = (t + offset, now + offset);
    let (day, today) = (t.div_euclid(86_400), now.div_euclid(86_400));
    if day == today {
        let s = t.rem_euclid(86_400);
        return format!("{:02}:{:02}", s / 3600, s / 60 % 60);
    }
    if day + 1 == today {
        return "Yesterday".into();
    }
    let (y, m, d) = date(day);
    let month = &MONTHS[m as usize - 1][..3];
    if y == date(today).0 || (0..=183).contains(&(today - day)) { format!("{d} {month}") } else { format!("{d} {month} {y}") }
}

/// The heading a note is under in a list.
pub fn group(t: i64, now: i64, offset: i64) -> &'static str {
    match (now + offset).div_euclid(86_400) - (t + offset).div_euclid(86_400) {
        ..=0 => "Today",
        1 => "Yesterday",
        2..=7 => "This week",
        8..=30 => "This month",
        _ => "Earlier",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_is_understood_however_it_is_written() {
        let today = day(2026, 12, 25).unwrap();
        assert_eq!(DAYS[weekday(today)], "Friday");
        let read = |s: &str| read_day(s, today).map(date);
        for s in ["14 Nov", "Sat 14 Nov", "nov 14", "14.11.", "14/11/2026", "2026-11-14", "14 November 2026", "14.11.26"] {
            assert_eq!(read(s), Some((2026, 11, 14)), "{s}");
        }
        for (s, want) in [("today", (2026, 12, 25)), ("Tomorrow", (2026, 12, 26)), ("fri", (2027, 1, 1)), ("sat", (2026, 12, 26)), ("in 3 days", (2026, 12, 28)),
            ("in 2 weeks", (2027, 1, 8)), ("in 3 months", (2027, 3, 25)), ("in a month", (2027, 1, 25)), ("in 2 years", (2028, 12, 25)), ("next month", (2027, 1, 25)), ("3 jan", (2027, 1, 3)), ("1 mar", (2027, 3, 1)), ("29 feb", (2028, 2, 29)), ("1st may", (2027, 5, 1))] {
            assert_eq!(read(s), Some(want), "{s}");
        }
        for s in ["", "soon", "31 feb", "13/13/2026", "99999999999999999999 may", "in 99999999999 days", "in 99999999999999999999 months", "in 5000 years", "fr", "14"] {
            assert_eq!(read(s), None, "{s}");
        }
        assert_eq!(read_day("in 1 month", day(2027, 1, 31).unwrap()), day(2027, 2, 28), "a shorter one ends sooner");
        for d in [-800_000, -1, 0, 59, 60, 20_000, 60_000] {
            let (y, m, n) = date(d);
            assert_eq!(day(y, m, n), if y > 0 { Some(d) } else { None });
        }
        assert_eq!(day_words(day(2027, 1, 2).unwrap(), today), "Sat 2 Jan", "the next January needs no year");
        assert_eq!(day_words(day(2027, 11, 2).unwrap(), today), "Tue 2 Nov 2027");
        assert_eq!(day_words(day(2025, 8, 4).unwrap(), today), "Mon 4 Aug 2025");
    }

    #[test]
    fn a_time_is_understood_however_it_is_written() {
        for (s, want) in [("10", 600), ("10:30", 630), ("10.30", 630), ("1030", 630), ("930", 570), ("9pm", 1260), ("12 am", 0), ("12pm", 720), ("0:05", 5), ("8h", 480)] {
            assert_eq!(read_time(s), Some(want), "{s}");
        }
        for s in ["", "24", "10:60", "13pm", "noon", "éé", "éé30"] {
            assert_eq!(read_time(s), None, "{s}");
        }
        assert_eq!(date_words(Date { day: 0, minute: Some(605) }, 1), "Thu 1 Jan, 10:05");
    }

    #[test]
    fn dates_read_as_people_write_them() {
        let noon = 1_798_200_000; // 25 December 2026, 12:00 UTC
        assert_eq!([0, 1, 2, 7, 8, 30, 31].map(|d| group(noon - d * 86_400, noon, 0)),
            ["Today", "Yesterday", "This week", "This week", "This month", "This month", "Earlier"]);
        assert_eq!(short(noon, noon + 60, 3600), "13:00");
        assert_eq!(short(noon - 86_400, noon, 0), "Yesterday");
        assert_eq!(short(noon - 40 * 86_400, noon, 0), "15 Nov");
        assert_eq!(short(951_782_400, noon, 0), "29 Feb 2000");
        // On 1 January the last days are still without a year, and half a year back they get one.
        let new_year = noon + 7 * 86_400;
        assert_eq!(short(noon, new_year, 0), "25 Dec");
        assert_eq!(short(new_year - 183 * 86_400, new_year, 0), "2 Jul");
        assert_eq!(short(new_year - 184 * 86_400, new_year, 0), "1 Jul 2026");
    }
}
