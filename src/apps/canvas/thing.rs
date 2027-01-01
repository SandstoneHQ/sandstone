//! What is on a canvas: shapes with a name, cards, notes, areas, lines drawn by hand, and arrows between them.

use rune_json::Value;

use crate::spaces;

pub type P = [f32; 2];

/// A canvas, without what is on it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Canvas {
    pub id: u64,
    pub name: String,
    pub space: spaces::Id,
    /// The folder it is in, as with a note.
    pub folder: Option<u64>,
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
    /// `room` is the size that somebody gave it. Without one it is as large as its words need.
    Shape { at: P, key: String, name: String, sub: String, room: Option<P> },
    /// `tall` too. A card is never less tall than its words.
    Card { at: P, wide: f32, tall: Option<f32>, words: String, hue: Hue },
    Note { at: P, note: u64, room: Option<P> },
    Area { at: P, size: P, name: String, hue: Hue },
    /// A file in the store, and what it was called.
    Picture { at: P, size: P, file: u64, name: String },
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

/// The largest that anything can be made.
pub const MOST: f32 = 4000.0;
pub const CARD: f32 = 220.0;
pub const NOTE: P = [250.0, 92.0];
/// A note with a picture is taller by this.
pub const PICTURE: f32 = 112.0;
/// No smaller than this can an area be made.
pub const AREA_LEAST: P = [160.0, 110.0];
pub const PICTURE_LEAST: P = [24.0, 24.0];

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

/// How tall a card has to be for these words.
pub fn words_tall(words: &str, across: f32) -> f32 {
    (lines(words, (across - 28.0) / 16.0) as f32 * 22.4 + 24.0).ceil()
}

impl Thing {
    /// The words on it, in one line.
    pub fn said(&self) -> String {
        let all: [&str; 2] = match &self.what {
            What::Shape { name, sub, .. } => [name, sub],
            What::Card { words, .. } | What::Arrow { words, .. } => [words, ""],
            What::Area { name, .. } => [name, ""],
            // The name of a file is nothing that somebody wrote there.
            What::Note { .. } | What::Picture { .. } | What::Pen { .. } => ["", ""],
        };
        all.iter().flat_map(|s| s.split_whitespace()).collect::<Vec<_>>().join(" ")
    }

    /// Its left and top. An arrow has none: it goes where the things are that it joins.
    pub fn at(&self) -> Option<P> {
        match &self.what {
            What::Shape { at, .. } | What::Card { at, .. } | What::Note { at, .. } | What::Area { at, .. } | What::Picture { at, .. } => Some(*at),
            What::Pen { line } => Some([0, 1].map(|k| line.iter().map(|p| p[k]).fold(f32::INFINITY, f32::min))),
            What::Arrow { .. } => None,
        }
    }

    pub fn shift(&mut self, d: P) {
        match &mut self.what {
            What::Shape { at, .. } | What::Card { at, .. } | What::Note { at, .. } | What::Area { at, .. } | What::Picture { at, .. } => *at = [at[0] + d[0], at[1] + d[1]],
            What::Pen { line } => line.iter_mut().for_each(|p| *p = [p[0] + d[0], p[1] + d[1]]),
            What::Arrow { .. } => {}
        }
    }

    /// The size that somebody gave it, when it isn't the usual one.
    pub fn own(&self) -> Option<P> {
        match &self.what {
            What::Shape { room, .. } | What::Note { room, .. } => *room,
            What::Card { wide, tall, .. } => (tall.is_some() || *wide != CARD).then(|| [*wide, tall.unwrap_or(0.0)]),
            _ => None,
        }
    }

    /// Gives it this size, or the usual one again. An area, a picture and a line have none that is usual.
    pub fn give(&mut self, to: Option<P>) {
        match &mut self.what {
            What::Shape { room, .. } | What::Note { room, .. } => *room = to,
            What::Card { wide, tall, .. } => (*wide, *tall) = (to.map_or(CARD, |p| p[0]), to.map(|p| p[1])),
            What::Area { size, .. } | What::Picture { size, .. } => if let Some(p) = to { *size = p },
            What::Pen { .. } | What::Arrow { .. } => {}
        }
    }

    /// The smallest it can be made when it is this wide, so that nothing in it is cut off.
    pub fn least(&self, across: f32) -> P {
        match &self.what {
            What::Shape { sub, .. } => [96.0, if sub.is_empty() { 44.0 } else { 56.0 }],
            What::Card { words, .. } => [80.0, words_tall(words, across.max(80.0)).max(44.0)],
            What::Note { .. } => [140.0, 56.0],
            What::Area { .. } => AREA_LEAST,
            What::Picture { .. } => PICTURE_LEAST,
            What::Pen { .. } | What::Arrow { .. } => [8.0; 2],
        }
    }

    pub fn size(&self, pictured: &dyn Fn(u64) -> bool) -> P {
        if let Some(p) = self.own() {
            let p = [p[0].clamp(self.least(0.0)[0], MOST), p[1]];
            // Without a height of its own a card is as tall as one of the usual width would be.
            let low = if matches!(self.what, What::Card { tall: None, .. }) { 84.0 } else { 0.0 };
            return [p[0], p[1].min(MOST).max(self.least(p[0])[1]).max(low)];
        }
        match &self.what {
            What::Shape { name, sub, .. } => {
                let w = (wide(name) * 15.0 * 1.04).max(wide(sub) * 13.0) + 76.0;
                [(w.clamp(150.0, 270.0) / 10.0).ceil() * 10.0, 64.0]
            }
            What::Card { wide, words, .. } => [*wide, words_tall(words, *wide).max(84.0)],
            What::Note { note, .. } => [NOTE[0], NOTE[1] + if pictured(*note) { PICTURE } else { 0.0 }],
            What::Area { size, .. } | What::Picture { size, .. } => *size,
            What::Pen { line } => {
                let a = self.at().unwrap_or_default();
                [0, 1].map(|k| (line.iter().map(|p| p[k]).fold(f32::NEG_INFINITY, f32::max) - a[k]).max(1.0))
            }
            What::Arrow { .. } => [0.0; 2],
        }
    }

    /// Something an arrow can go to, and has to go around otherwise.
    pub fn solid(&self) -> bool {
        matches!(self.what, What::Shape { .. } | What::Card { .. } | What::Note { .. } | What::Picture { .. })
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
            What::Shape { at, key, name, sub, room } => {
                o.extend([("is", s("shape")), ("x", n(at[0])), ("y", n(at[1])), ("key", s(key)), ("name", s(name)), ("sub", s(sub))]);
                if let Some(p) = room { o.extend([("w", n(p[0])), ("h", n(p[1]))]) }
            }
            What::Card { at, wide, tall, words, hue: h } => {
                o.extend([("is", s("card")), ("x", n(at[0])), ("y", n(at[1])), ("w", n(*wide)), ("words", s(words)), ("hue", hue(*h))]);
                if let Some(h) = tall { o.push(("h", n(*h))) }
            }
            What::Note { at, note, room } => {
                o.extend([("is", s("note")), ("x", n(at[0])), ("y", n(at[1])), ("note", id(*note))]);
                if let Some(p) = room { o.extend([("w", n(p[0])), ("h", n(p[1]))]) }
            }
            What::Area { at, size, name, hue: h } => o.extend([("is", s("area")), ("x", n(at[0])), ("y", n(at[1])), ("w", n(size[0])), ("h", n(size[1])), ("name", s(name)), ("hue", hue(*h))]),
            What::Picture { at, size, file, name } => o.extend([("is", s("picture")), ("x", n(at[0])), ("y", n(at[1])), ("w", n(size[0])), ("h", n(size[1])), ("file", id(*file)), ("name", s(name))]),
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
        let room = || Some([n("w")?, n("h")?]);
        let hue = || Hue::ALL.iter().find(|h| h.1 == s("hue")).map_or(Hue::Grey, |h| h.0);
        let what = match s("is").as_str() {
            "shape" => What::Shape { at: at()?, key: s("key"), name: s("name"), sub: s("sub"), room: room() },
            "card" => What::Card { at: at()?, wide: n("w").unwrap_or(CARD).max(80.0), tall: n("h"), words: s("words"), hue: hue() },
            "note" => What::Note { at: at()?, note: to("note")?, room: room() },
            "area" => What::Area { at: at()?, size: [n("w")?.max(AREA_LEAST[0]), n("h")?.max(AREA_LEAST[1])], name: s("name"), hue: hue() },
            "picture" => What::Picture { at: at()?, size: [n("w")?.clamp(PICTURE_LEAST[0], MOST), n("h")?.clamp(PICTURE_LEAST[1], MOST)], file: to("file")?, name: s("name") },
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

/// The file that something on a canvas shows, as it is kept. Also of a kind that this version doesn't know, so that nobody
/// throws it away.
pub fn file_of(data: &str) -> Option<u64> {
    if !data.contains("\"file\"") { return None }
    rune_json::parse_owned(data).ok()?.get("file")?.as_i64().map(|n| n as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_thing_reads_back_as_it_was_written() {
        let all = [
            What::Shape { at: [10.5, -4.0], key: "redis".into(), name: "Re\"dis\n".into(), sub: "За́пас".into(), room: None },
            What::Shape { at: [10.5, -4.0], key: "bun".into(), name: "Bun".into(), sub: String::new(), room: Some([315.0, 143.0]) },
            What::Card { at: [0.0, 0.0], wide: 220.0, tall: None, words: "two\nlines".into(), hue: Hue::Violet },
            What::Card { at: [0.0, 0.0], wide: 360.0, tall: Some(200.0), words: String::new(), hue: Hue::Violet },
            What::Note { at: [1.0, 2.0], note: u64::MAX >> 1, room: None },
            What::Note { at: [1.0, 2.0], note: 4, room: Some([300.0, 120.0]) },
            What::Area { at: [1.0, 2.0], size: [420.0, 260.0], name: "Ours".into(), hue: Hue::Blue },
            What::Picture { at: [1.5, -2.0], size: [320.0, 213.3], file: u64::MAX >> 1, name: "The \"yard\".jpg".into() },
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
        let card = |words: &str| Thing { id: 1, pos: 1.0, what: What::Card { at: [0.0; 2], wide: 220.0, tall: None, words: words.into(), hue: Hue::Grey } }.size(&|_| false)[1];
        assert_eq!(card(""), 84.0);
        assert_eq!(card("One line"), 84.0);
        assert!(card(&"many words in a card ".repeat(8)) > 180.0);
        assert!(card("a\nb\nc\nd\ne") > 130.0);
        assert!(card(&"w".repeat(100)) > 170.0, "a word without an end is broken");
    }

    #[test]
    fn a_thing_has_the_size_somebody_gave_it_and_its_words_still_fit() {
        let size = |t: &Thing| t.size(&|_| false);
        let mut t = Thing { id: 1, pos: 1.0, what: What::Shape { at: [0.0; 2], key: "bun".into(), name: "Bun".into(), sub: String::new(), room: None } };
        let usual = size(&t);
        t.give(Some([315.0, 143.0]));
        assert_eq!(size(&t), [315.0, 143.0]);
        t.give(Some([1.0, 1.0]));
        assert_eq!(size(&t), [96.0, 44.0]);
        t.give(None);
        assert_eq!((size(&t), t.own()), (usual, None));
        let mut c = Thing { id: 1, pos: 1.0, what: What::Card { at: [0.0; 2], wide: CARD, tall: None, words: "many words in a card ".repeat(8), hue: Hue::Grey } };
        let words = size(&c)[1];
        c.give(Some([CARD, 60.0]));
        assert_eq!(size(&c), [CARD, words], "never less tall than its words");
        c.give(Some([600.0, 300.0]));
        assert_eq!(size(&c), [600.0, 300.0]);
        c.give(None);
        assert_eq!((size(&c)[1], c.own()), (words, None));
    }
}
