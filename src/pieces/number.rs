//! Numbers as people read them.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    /// 1,284 and from ten thousand on 12.9K where there is little room.
    #[default]
    Plain,
    Compact,
    /// 0.42 is 42%.
    Percent,
    Dollar,
    Euro,
    Pound,
    Bytes,
    /// Milliseconds: 340 ms, 1.2 s, 3 min.
    Time,
    /// So many digits after the point, always.
    Exact(u8),
}

impl Format {
    pub const NAMES: [&'static str; 8] = ["plain", "compact", "percent", "usd", "eur", "gbp", "bytes", "ms"];

    pub fn read(s: &str) -> Option<Format> {
        Some(match s {
            "plain" | "number" => Format::Plain,
            "compact" => Format::Compact,
            "percent" => Format::Percent,
            "usd" => Format::Dollar,
            "eur" => Format::Euro,
            "gbp" => Format::Pound,
            "bytes" => Format::Bytes,
            "ms" => Format::Time,
            s if s.len() == 1 && s.as_bytes()[0].is_ascii_digit() => Format::Exact((s.as_bytes()[0] - b'0').min(6)),
            _ => return None,
        })
    }

    fn sign(self) -> &'static str {
        match self { Format::Dollar => "$", Format::Euro => "\u{20ac}", Format::Pound => "\u{a3}", _ => "" }
    }

    /// In full.
    pub fn write(self, n: f64) -> String {
        if !n.is_finite() {
            return "\u{2013}".into();
        }
        let minus = if n < 0.0 { "\u{2212}" } else { "" };
        let a = n.abs();
        match self {
            Format::Plain => format!("{minus}{}", thousands(a, if a < 10.0 { 2 } else { usize::from(a < 1000.0) })),
            Format::Compact => self.short(n),
            Format::Exact(d) => { let s = format!("{a:.*}", usize::from(d)); let (w, r) = s.split_at(s.find('.').unwrap_or(s.len())); format!("{minus}{}{r}", thousands(w.parse().unwrap_or(0.0), 0)) }
            Format::Percent => format!("{minus}{}%", thousands(a * 100.0, usize::from(a < 1.0 && a > 0.0))),
            // Money has cents or it hasn't, but never one digit of them.
            Format::Dollar | Format::Euro | Format::Pound => format!("{minus}{}{}", self.sign(), if a < 1000.0 && a.fract() > 0.004 { format!("{a:.2}") } else { thousands(a, 0) }),
            Format::Bytes => format!("{minus}{}", steps(a, 1000.0, &["B", "KB", "MB", "GB", "TB", "PB"])),
            Format::Time => format!("{minus}{}", if a < 1000.0 { format!("{} ms", thousands(a, usize::from(a < 10.0))) } else if a < 60_000.0 { format!("{} s", thousands(a / 1000.0, 1)) } else if a < 3_600_000.0 { format!("{} min", thousands(a / 60_000.0, 1)) } else { format!("{} h", thousands(a / 3_600_000.0, 1)) }),
        }
    }

    /// Where there is little room, such as on an axis or in large letters.
    pub fn short(self, n: f64) -> String {
        let a = n.abs();
        if !n.is_finite() || a < 9_999.5 || matches!(self, Format::Percent | Format::Bytes | Format::Time | Format::Exact(_)) {
            return if self == Format::Compact { Format::Plain.write(n) } else { self.write(n) };
        }
        let (mut k, mut u) = (a / 1e3, 0);
        // 999,950 is 1M and not 1000K.
        while k >= 999.95 && u < 3 {
            (k, u) = (k / 1e3, u + 1);
        }
        format!("{}{}{}{}", if n < 0.0 { "\u{2212}" } else { "" }, self.sign(), thousands(k, usize::from(k < 100.0)), ["K", "M", "B", "T"][u])
    }
}

fn steps(mut n: f64, by: f64, names: &[&str]) -> String {
    let mut i = 0;
    while n >= by * 0.9995 && i + 1 < names.len() {
        (n, i) = (n / by, i + 1);
    }
    format!("{} {}", thousands(n, usize::from(i > 0 && n < 100.0)), names[i])
}

/// With a sign between thousands, and at most so many digits after the point.
fn thousands(n: f64, most: usize) -> String {
    let s = format!("{n:.most$}");
    let (whole, rest) = s.split_once('.').unwrap_or((&s, ""));
    let rest = rest.trim_end_matches('0');
    let mut out = String::with_capacity(s.len() + 4);
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if !rest.is_empty() {
        out.push('.');
        out.push_str(rest);
    }
    out
}

/// Clean steps for an axis that has to reach from `lo` to `hi`: about `n` of them, on 1, 2, 2.5 or 5.
pub fn ticks(lo: f64, hi: f64, n: usize) -> Vec<f64> {
    // Two huge numbers can be further apart than any number says.
    if !(hi - lo).is_finite() || hi - lo < 1e-300 {
        return vec![if lo.is_finite() { lo } else { 0.0 }];
    }
    let rough = (hi - lo) / (n.max(1) as f64 + 0.6);
    let ten = 10f64.powf(rough.log10().floor());
    let step = [1.0, 2.0, 2.5, 5.0, 10.0].into_iter().map(|k| k * ten).find(|s| *s >= rough * 0.999).unwrap_or(ten * 10.0);
    let (a, b) = ((lo / step).floor() as i64, (hi / step - 1e-9).ceil() as i64);
    (a..=b).take(20).map(|i| i as f64 * step).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_as_people_write_them() {
        let all = [(Format::Plain, 1284.0, "1,284"), (Format::Plain, 0.5, "0.5"), (Format::Plain, 3.14159, "3.14"), (Format::Plain, -12_345_678.0, "\u{2212}12,345,678"), (Format::Plain, 42.25, "42.2"),
            (Format::Percent, 0.0423, "4.2%"), (Format::Percent, 1.0, "100%"), (Format::Percent, 0.0, "0%"), (Format::Dollar, 1234.5, "$1,234"), (Format::Dollar, 9.5, "$9.50"), (Format::Euro, 5.0, "\u{20ac}5"),
            (Format::Bytes, 999.0, "999 B"), (Format::Bytes, 1_500_000.0, "1.5 MB"), (Format::Time, 340.0, "340 ms"), (Format::Time, 90_000.0, "1.5 min"), (Format::Plain, f64::NAN, "\u{2013}"), (Format::Exact(4), 1.07, "1.0700"), (Format::Exact(0), 12_345.6, "12,346"), (Format::Exact(2), -1234.5, "\u{2212}1,234.50")];
        for (f, n, s) in all {
            assert_eq!(f.write(n), s, "{f:?} {n}");
        }
        for (n, s) in [(9_999.0, "9,999"), (12_940.0, "12.9K"), (999_960.0, "1M"), (4_200_000.0, "4.2M"), (-150_000.0, "\u{2212}150K"), (7e15, "7,000T")] {
            assert_eq!(Format::Plain.short(n), s, "{n}");
        }
        assert_eq!(Format::Dollar.short(12_940.0), "$12.9K");
    }

    #[test]
    fn an_axis_has_clean_steps() {
        assert_eq!(ticks(0.0, 97.0, 4), [0.0, 25.0, 50.0, 75.0, 100.0]);
        assert_eq!(ticks(0.0, 1.0, 4), [0.0, 0.25, 0.5, 0.75, 1.0]);
        assert_eq!(ticks(-3.0, 8.0, 4), [-5.0, -2.5, 0.0, 2.5, 5.0, 7.5, 10.0]);
        assert_eq!(ticks(0.0, 412.0, 4), [0.0, 100.0, 200.0, 300.0, 400.0, 500.0]);
        assert_eq!(ticks(0.0, 0.0, 4), [0.0]);
        assert!(ticks(0.0, f64::MAX, 4).len() < 21 && ticks(f64::NAN, 1.0, 4).len() == 1);
    }
}
