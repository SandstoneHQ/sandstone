//! Days, without hours and without time zones.

use crate::json::Json;

/// A day, counted from 1 January 1970. Add and take away days with `+` and `-`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Day(pub i32);

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const WEEK: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

impl Day {
    pub fn new(year: i32, month: u32, day: u32) -> Day {
        let y = if month <= 2 { year - 1 } else { year };
        let era = y.div_euclid(400);
        let of_era = y.rem_euclid(400);
        let of_year = (153 * ((month as i32 + 9) % 12) + 2) / 5 + day as i32 - 1;
        Day(era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468)
    }

    /// From `2026-12-28`.
    pub fn parse(s: &str) -> Option<Day> {
        let mut p = s.get(..10)?.split('-');
        let (y, m, d) = (p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.parse().ok()?);
        let day = Day::new(y, m, d);
        ((1..=12).contains(&m) && day.parts() == (y, m, d)).then_some(day)
    }

    /// Year, month from 1, and day.
    pub fn parts(self) -> (i32, u32, u32) {
        let z = self.0 + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
        (yoe + era * 400 + i32::from(m <= 2), m as u32, d as u32)
    }

    /// 0 is Monday.
    pub fn weekday(self) -> u32 {
        (self.0 + 3).rem_euclid(7) as u32
    }

    pub fn weekday_name(self) -> &'static str {
        WEEK[self.weekday() as usize]
    }

    pub fn month_name(self) -> &'static str {
        MONTHS[self.parts().1 as usize - 1]
    }

    /// `28 Dec`
    pub fn short(self) -> String {
        format!("{} {}", self.parts().2, &self.month_name()[..3])
    }
}

/// `2026-12-28`
impl std::fmt::Display for Day {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (y, m, d) = self.parts();
        write!(f, "{y:04}-{m:02}-{d:02}")
    }
}

impl std::ops::Add<i32> for Day {
    type Output = Day;
    fn add(self, n: i32) -> Day {
        Day(self.0 + n)
    }
}

impl std::ops::Sub<i32> for Day {
    type Output = Day;
    fn sub(self, n: i32) -> Day {
        Day(self.0 - n)
    }
}

impl std::ops::Sub for Day {
    type Output = i32;
    fn sub(self, other: Day) -> i32 {
        self.0 - other.0
    }
}

impl From<Day> for Json {
    fn from(d: Day) -> Json {
        Json::Str(d.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::Day;

    #[test]
    fn days_are_counted_right() {
        assert_eq!((Day::new(1970, 1, 1).0, Day::new(1970, 1, 1).weekday()), (0, 3));
        let d = Day::parse("2026-12-28").unwrap();
        assert_eq!((d.weekday_name(), d.short().as_str(), (d + 4).to_string().as_str()), ("Monday", "28 Dec", "2027-01-01"));
        for n in (-800_000..800_000).step_by(97) { let (y, m, d) = Day(n).parts(); assert_eq!(Day::new(y, m, d), Day(n)) }
        for s in ["2026-02-30", "2026-13-01", "", "2026-1-1", "x"] { assert_eq!(Day::parse(s), None, "{s}") }
    }
}
