//! What is on a canvas: shapes with a name, cards, notes, areas, lines drawn by hand, and arrows between them.

use rune_json::Value;

use crate::spaces;

pub type P = [f32; 2];

/// A canvas, without what is on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Canvas {
    pub id: u64,
    pub name: String,
    pub space: spaces::Id,
    pub pos: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub id: u64,
    /// Later ones are over earlier ones.
    pub pos: f64,
    pub what: What,
}

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    Shape { at: P, key: String, name: String, sub: String },
    Card { at: P, wide: f32, words: String, hue: Hue },
    Note { at: P, note: u64 },
    Area { at: P, size: P, name: String, hue: Hue },
    Pen { line: Vec<P> },
    Arrow { from: u64, to: u64, words: String, dash: bool, both: bool },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hue {
    Yellow,
    Green,
    Red,
    Violet,
    Grey,
    Blue,
}

impl Hue {
    pub const ALL: [(Hue, &'static str); 6] = [(Hue::Yellow, "Yellow"), (Hue::Green, "Green"), (Hue::Red, "Red"), (Hue::Violet, "Violet"), (Hue::Grey, "Grey"), (Hue::Blue, "Blue")];
}

pub const CARD: f32 = 220.0;
const NOTE: P = [250.0, 92.0];
/// A note with a picture is taller by this.
pub const PICTURE: f32 = 112.0;
/// No smaller than this can an area be made.
pub const AREA_LEAST: P = [160.0, 110.0];

/// About how wide words are in Figtree, for a size of one. A canvas has to know where everything ends without
/// drawing it, the same on every computer.
pub fn wide(s: &str) -> f32 {
    s.chars().map(|c| match c {
        'i' | 'l' | 'j' | '.' | ',' | '\'' | ':' | ';' | '|' | '!' | ' ' => 0.26,
        't' | 'f' | 'r' | 'I' | '(' | ')' | '-' | '/' => 0.37,
        'm' | 'w' | 'M' | 'W' | '@' => 0.86,
        'A'..='Z' => 0.67,
        ' '..='~' => 0.555,
        '\u{2e80}'.. => 1.0,
        _ => 0.6,
    }).sum()
}

/// How many lines words take in a column that is `room` wide, for a size of one.
fn lines(s: &str, room: f32) -> usize {
    s.split('\n').map(|l| {
        let (mut n, mut x) = (1, 0.0);
        for w in l.split_inclusive(' ') {
            let one = wide(w);
            if x > 0.0 && x + wide(w.trim_end()) > room {
                (n, x) = (n + 1, 0.0);
            }
            // A word that is longer than a line is broken.
            n += (one / room) as usize;
            x += one % room;
        }
        n
    }).sum()
}

impl Thing {
    /// The words on it, in one line.
    pub fn said(&self) -> String {
        let all: [&str; 2] = match &self.what {
            What::Shape { name, sub, .. } => [name, sub],
            What::Card { words, .. } | What::Arrow { words, .. } => [words, ""],
            What::Area { name, .. } => [name, ""],
            What::Note { .. } | What::Pen { .. } => ["", ""],
        };
        all.iter().flat_map(|s| s.split_whitespace()).collect::<Vec<_>>().join(" ")
    }

    /// Its left and top. An arrow has none: it goes where the things are that it joins.
    pub fn at(&self) -> Option<P> {
        match &self.what {
            What::Shape { at, .. } | What::Card { at, .. } | What::Note { at, .. } | What::Area { at, .. } => Some(*at),
            What::Pen { line } => Some([0, 1].map(|k| line.iter().map(|p| p[k]).fold(f32::INFINITY, f32::min))),
            What::Arrow { .. } => None,
        }
    }

    pub fn shift(&mut self, d: P) {
        match &mut self.what {
            What::Shape { at, .. } | What::Card { at, .. } | What::Note { at, .. } | What::Area { at, .. } => *at = [at[0] + d[0], at[1] + d[1]],
            What::Pen { line } => line.iter_mut().for_each(|p| *p = [p[0] + d[0], p[1] + d[1]]),
            What::Arrow { .. } => {}
        }
    }

    pub fn size(&self, pictured: &dyn Fn(u64) -> bool) -> P {
        match &self.what {
            What::Shape { name, sub, .. } => {
                let w = (wide(name) * 15.0 * 1.04).max(wide(sub) * 13.0) + 76.0;
                [(w.clamp(150.0, 270.0) / 10.0).ceil() * 10.0, 64.0]
            }
            What::Card { wide, words, .. } => [*wide, (lines(words, (wide - 28.0) / 16.0) as f32 * 22.4 + 24.0).max(84.0).ceil()],
            What::Note { note, .. } => [NOTE[0], NOTE[1] + if pictured(*note) { PICTURE } else { 0.0 }],
            What::Area { size, .. } => *size,
            What::Pen { line } => {
                let a = self.at().unwrap_or_default();
                [0, 1].map(|k| (line.iter().map(|p| p[k]).fold(f32::NEG_INFINITY, f32::max) - a[k]).max(1.0))
            }
            What::Arrow { .. } => [0.0; 2],
        }
    }

    /// Something an arrow can go to, and has to go around otherwise.
    pub fn solid(&self) -> bool {
        matches!(self.what, What::Shape { .. } | What::Card { .. } | What::Note { .. })
    }

    pub fn joins(&self, id: u64) -> bool {
        matches!(self.what, What::Arrow { from, to, .. } if from == id || to == id)
    }

    pub fn write(&self) -> String {
        let n = |v: f32| Value::Float((f64::from(v) * 10.0).round() / 10.0);
        let s = |v: &str| Value::String(v.to_owned());
        let id = |v: u64| Value::Int(v as i64);
        let hue = |h: Hue| s(Hue::ALL[h as usize].1);
        let mut o: Vec<(&str, Value)> = Vec::new();
        match &self.what {
            What::Shape { at, key, name, sub } => o.extend([("is", s("shape")), ("x", n(at[0])), ("y", n(at[1])), ("key", s(key)), ("name", s(name)), ("sub", s(sub))]),
            What::Card { at, wide, words, hue: h } => o.extend([("is", s("card")), ("x", n(at[0])), ("y", n(at[1])), ("w", n(*wide)), ("words", s(words)), ("hue", hue(*h))]),
            What::Note { at, note } => o.extend([("is", s("note")), ("x", n(at[0])), ("y", n(at[1])), ("note", id(*note))]),
            What::Area { at, size, name, hue: h } => o.extend([("is", s("area")), ("x", n(at[0])), ("y", n(at[1])), ("w", n(size[0])), ("h", n(size[1])), ("name", s(name)), ("hue", hue(*h))]),
            What::Pen { line } => o.extend([("is", s("pen")), ("line", Value::Array(line.iter().flat_map(|p| [n(p[0]), n(p[1])]).collect()))]),
            What::Arrow { from, to, words, dash, both } => {
                o.extend([("is", s("arrow")), ("from", id(*from)), ("to", id(*to)), ("words", s(words)), ("dash", Value::Bool(*dash)), ("both", Value::Bool(*both))]);
            }
        }
        Value::Object(o.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()).to_string()
    }

    /// `None` for what this version doesn't know. It stays where it is kept.
    pub fn read(id: u64, pos: f64, data: &str) -> Option<Thing> {
        let v = rune_json::parse_owned(data).ok()?;
        let n = |k: &str| v.get(k).and_then(Value::as_f64).map(|n| n as f32).filter(|n| n.is_finite());
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_owned();
        let to = |k: &str| v.get(k).and_then(|x| x.as_i64()).map(|n| n as u64);
        let is = |k: &str| v.get(k).and_then(|x| x.as_bool()).unwrap_or(false);
        let at = || Some([n("x")?, n("y")?]);
        let hue = || Hue::ALL.iter().find(|h| h.1 == s("hue")).map_or(Hue::Grey, |h| h.0);
        let what = match s("is").as_str() {
            "shape" => What::Shape { at: at()?, key: s("key"), name: s("name"), sub: s("sub") },
            "card" => What::Card { at: at()?, wide: n("w").unwrap_or(CARD).max(100.0), words: s("words"), hue: hue() },
            "note" => What::Note { at: at()?, note: to("note")? },
            "area" => What::Area { at: at()?, size: [n("w")?.max(AREA_LEAST[0]), n("h")?.max(AREA_LEAST[1])], name: s("name"), hue: hue() },
            "pen" => {
                let all: Vec<f32> = v.get("line")?.as_array()?.iter().filter_map(Value::as_f64).map(|n| n as f32).collect();
                let line: Vec<P> = all.chunks_exact(2).map(|p| [p[0], p[1]]).collect();
                (line.len() > 1).then_some(What::Pen { line })?
            }
            "arrow" => What::Arrow { from: to("from")?, to: to("to")?, words: s("words"), dash: is("dash"), both: is("both") },
            _ => return None,
        };
        Some(Thing { id, pos, what })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thing_reads_back_as_it_was_written() {
        let all = [
            What::Shape { at: [10.5, -4.0], key: "redis".into(), name: "Re\"dis\n".into(), sub: "За́пас".into() },
            What::Card { at: [0.0, 0.0], wide: 220.0, words: "two\nlines".into(), hue: Hue::Violet },
            What::Note { at: [1.0, 2.0], note: u64::MAX >> 1 },
            What::Area { at: [1.0, 2.0], size: [420.0, 260.0], name: "Ours".into(), hue: Hue::Blue },
            What::Pen { line: vec![[1.0, 2.0], [3.0, 4.5]] },
            What::Arrow { from: 3, to: 4, words: "saves".into(), dash: true, both: false },
        ];
        for (i, what) in all.into_iter().enumerate() {
            let t = Thing { id: i as u64, pos: i as f64, what };
            assert_eq!(Thing::read(t.id, t.pos, &t.write()), Some(t));
        }
        for bad in ["", "{}", r#"{"is":"rocket","x":1,"y":2}"#, r#"{"is":"pen","line":[1,2]}"#, r#"{"is":"shape","key":"redis"}"#] {
            assert_eq!(Thing::read(1, 1.0, bad), None, "{bad}");
        }
    }

    #[test]
    fn a_card_is_as_tall_as_its_words() {
        let card = |words: &str| Thing { id: 1, pos: 1.0, what: What::Card { at: [0.0; 2], wide: 220.0, words: words.into(), hue: Hue::Grey } }.size(&|_| false)[1];
        assert_eq!(card(""), 84.0);
        assert_eq!(card("One line"), 84.0);
        assert!(card(&"many words in a card ".repeat(8)) > 180.0);
        assert!(card("a\nb\nc\nd\ne") > 130.0);
        assert!(card(&"w".repeat(100)) > 170.0, "a word without an end is broken");
    }
}
