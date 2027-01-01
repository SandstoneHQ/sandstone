//! Pieces as a plugin writes them. Whatever is in there, something that can be drawn comes out: sizes are kept within
//! reason, names that nobody knows are left out, and a drawing that never ends is cut.

use std::collections::{HashMap, HashSet};

use rune_json::Value;

use super::chart::{self, Chart, MOST_POINTS, MOST_ROWS, MOST_SERIES, Series, Table};
use super::number::Format;
use super::{Edge, Align, By, Is, Len, MOST, Mark, Piece, Row, Rows, Slot, Tint, Which};
use crate::stage::Stage;

/// Deeper than this nobody can see what is in what.
const DEEPEST: usize = 40;
/// Words of one piece.
const LONGEST: usize = 20_000;
/// Points of all lines and shapes together.
const POINTS: usize = 60_000;
/// Cells of all tables and places of all charts together, and all the letters. Each is drawn, however small it was written.
const CELLS: usize = 40_000;
const LETTERS: usize = 4_000_000;
/// Notes on all boards of one drawing. Only some of a long column are drawn at first.
const NOTES: usize = 20_000;
/// Tasks and names of notes in all lists, what is on the days of all months, and notes as rows.
const ROWS: usize = 60_000;

#[derive(Default)]
struct Left<'a> {
    pieces: usize,
    points: usize,
    cells: usize,
    letters: usize,
    notes: usize,
    rows: usize,
    cut: bool,
    /// Pieces of the last drawing, for those that say they are the same, and those of this one.
    was: Option<&'a mut HashMap<String, Same>>,
    now: HashMap<String, Same>,
    missing: bool,
}

/// A piece that may be the same in the next drawing, and what it took: pieces, points, cells, letters, and how deep it goes.
struct Same {
    piece: Piece,
    took: [usize; 4],
    deep: usize,
}

/// What one plugin drew in one place, as far as it may say “the same” about it.
#[derive(Default)]
pub struct Known(HashMap<String, Same>);

fn deep(p: &Piece) -> usize {
    let own: &[Piece] = if let Is::List(r) = &p.is { &r.own } else { &[] };
    1 + p.kids.iter().chain(own).map(deep).max().unwrap_or(0)
}

impl Left<'_> {
    fn all(&self) -> [usize; 4] {
        [self.pieces, self.points, self.cells, self.letters]
    }

    /// So many cells more, or as many as there is room for.
    fn cells(&mut self, n: usize) -> usize {
        let n2 = n.min(self.cells);
        self.cells -= n2;
        self.cut |= n2 < n;
        n2
    }

    fn letters(&mut self, s: String) -> String {
        if s.len() > self.letters {
            self.cut = true;
            return String::new();
        }
        self.letters -= s.len();
        s
    }
}

/// The drawing, and whether something had to be left out.
pub fn piece(v: &Value) -> (Piece, bool) {
    let mut left = Left { pieces: MOST, points: POINTS, cells: CELLS, letters: LETTERS, notes: NOTES, rows: ROWS, ..Left::default() };
    let p = one(v, 0, &mut left).unwrap_or_else(Piece::column);
    (p, left.cut)
}

/// The same for a drawing that leaves out what didn't change. `None` when it speaks of something that isn't known here,
/// and then it has to be drawn whole.
pub fn piece_after(v: &Value, known: &mut Known) -> Option<(Piece, bool)> {
    let mut left = Left { pieces: MOST, points: POINTS, cells: CELLS, letters: LETTERS, notes: NOTES, rows: ROWS, was: Some(&mut known.0), ..Left::default() };
    let p = one(v, 0, &mut left).unwrap_or_else(Piece::column);
    let (cut, missing, now) = (left.cut, left.missing, left.now);
    known.0 = now;
    if missing { known.0.clear() }
    (!missing).then_some((p, cut))
}

/// One that was made with `keep`: either what is in it, or word that it is as it was.
fn kept(v: &Value, at: usize, left: &mut Left) -> Option<Piece> {
    let key = word(v, "keep");
    if let Some(new) = v.get("in").and_then(|k| k.as_array()) {
        let before = left.all();
        let p = one(new.first()?, at, left)?;
        // One that was cut has to be read again, when there may be more room.
        if left.was.is_some() && !left.cut {
            let after = left.all();
            left.now.insert(key, Same { took: std::array::from_fn(|i| before[i] - after[i]), deep: deep(&p), piece: p.clone() });
        }
        return Some(p);
    }
    // Each is there once, so that a drawing can't grow out of itself.
    let Some(same) = left.was.as_mut().and_then(|w| w.remove(&key)) else {
        left.missing = true;
        return None;
    };
    if at + same.deep > DEEPEST || left.all().iter().zip(same.took).any(|(have, took)| *have < took) {
        left.cut = true;
        return None;
    }
    let [a, b, c, d] = same.took;
    (left.pieces, left.points, left.cells, left.letters) = (left.pieces - a, left.points - b, left.cells - c, left.letters - d);
    let p = same.piece.clone();
    left.now.insert(key, same);
    Some(p)
}

fn num(v: &Value, k: &str, least: f32, most: f32) -> Option<f32> {
    v.get(k)?.as_f64().map(|n| (n as f32).clamp(least, most)).filter(|n| !n.is_nan())
}

fn word(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(s)) if s.len() <= LONGEST => s.clone(),
        Some(Value::String(s)) => s.chars().take(LONGEST / 4).collect(),
        x => x.and_then(Value::as_f64).map(|n| n.to_string()).unwrap_or_default(),
    }
}

fn hex(s: &str) -> Option<u64> {
    u64::from_str_radix(s, 16).ok()
}

/// The id of a note or a folder.
fn id(v: &Value, k: &str) -> Option<u64> {
    hex(v.get(k)?.as_str()?)
}

fn flag(v: &Value, k: &str) -> bool {
    v.get(k).and_then(|x| x.as_bool()).unwrap_or(false)
}

fn tint(v: &Value, k: &str) -> Option<Tint> {
    Tint::named(v.get(k)?.as_str()?)
}

fn pair(v: &Value, most: f32) -> Option<[f32; 2]> {
    let [x, y] = v.as_array()? else { return None };
    let n = |v: &Value| v.as_f64().map(|n| (n as f32).clamp(-most, most)).filter(|n| !n.is_nan());
    Some([n(x)?, n(y)?])
}

/// `120`, or `"50%"` of the room there is.
fn long(v: &Value, k: &str) -> Len {
    match v.get(k) {
        Some(Value::String(s)) => s.strip_suffix('%').and_then(|n| n.trim().parse::<f32>().ok()).filter(|n| n.is_finite()).map_or(Len::Auto, |n| Len::Part((n / 100.0).clamp(0.0, 1.0))),
        _ => num(v, k, 0.0, 20_000.0).map_or(Len::Auto, Len::Points),
    }
}

fn align(v: &Value, k: &str) -> Option<Align> {
    Some(match v.get(k)?.as_str()? {
        "start" => Align::Start,
        "center" => Align::Center,
        "end" => Align::End,
        "between" => Align::Between,
        "stretch" => Align::Stretch,
        _ => return None,
    })
}

fn points(v: &Value, left: &mut Left) -> Vec<[f32; 2]> {
    let all = v.get("points").and_then(|p| p.as_array()).unwrap_or_default();
    let n = all.len().min(left.points);
    left.points -= n;
    left.cut |= n < all.len();
    all[..n].iter().filter_map(|p| pair(p, 100_000.0)).collect()
}

fn one(v: &Value, deep: usize, left: &mut Left) -> Option<Piece> {
    if left.pieces == 0 || deep > DEEPEST {
        left.cut = true;
        return None;
    }
    if let Value::String(s) = v {
        left.pieces -= 1;
        return match short(s)? {
            Row::Task { id, level, from } => Some(Piece::new(Is::Task { id, level, from })),
            Row::Todo { note, from } => Some(Piece::new(Is::Todo { note, from })),
            Row::Name(id, above) => { let mut p = Piece::new(Is::Name(id)); p.pad[0] = above; Some(p) }
            Row::Own(_) => None,
        };
    }
    let kind = v.get("is")?.as_str()?;
    if kind == "kept" { return kept(v, deep + 1, left) }
    left.pieces -= 1;
    let is = match kind {
        "row" => Is::Row,
        "column" => Is::Column,
        "layer" => {
            let [w, h] = v.get("size").and_then(|s| pair(s, 20_000.0)).unwrap_or([100.0, 100.0]);
            Is::Layer([w.max(1.0), h.max(1.0)])
        }
        "stage" => Is::Stage { joins: flag(v, "joins"), pen: flag(v, "pen"), pictures: flag(v, "pictures"), link: word(v, "link"), canvas: v.get("canvas").and_then(|c| c.as_str()).unwrap_or_default().chars().take(20).collect(), chosen: v.get("chosen").and_then(|c| c.as_array()).unwrap_or_default().iter().take(5000).filter_map(|k| Some(k.as_str()?.chars().take(200).collect())).collect() },
        "board" => Is::Board { folder: id(v, "folder") },
        "lane" => Is::Lane { name: left.letters(word(v, "text")).chars().take(120).collect(), stage: Stage::read(&word(v, "stage")), cards: Vec::new() },
        "card" => Is::Card(id(v, "note")?),
        "task" => Is::Task { id: id(v, "task")?, level: num(v, "level", 0.0, 12.0).unwrap_or(0.0) as u8, from: flag(v, "from") },
        "todo" => Is::Todo { note: id(v, "note")?, from: flag(v, "from") },
        "name" => Is::Name(id(v, "note")?),
        "place" => { let p = place(&word(v, "place"))?; Is::Place(p.0, p.1) }
        "list" => Is::List(Default::default()),
        "person" => Is::Person(word(v, "who").parse().ok()?),
        "wire" => Is::Wire { from: word(v, "from"), to: word(v, "to"), words: left.letters(word(v, "text")).chars().take(200).collect(), dash: flag(v, "dash"), both: flag(v, "both") },
        "float" => Is::Float(match word(v, "edge").as_str() { "top" => Edge::Top, "right" => Edge::Right, "middle" => Edge::Middle, "chosen" => Edge::Chosen, _ => Edge::Bottom }),
        "bar" => Is::Bar,
        "tool" => Is::Tool { icon: word(v, "icon"), words: left.letters(word(v, "text")).chars().take(120).collect() },
        "menu" => Is::Menu { icon: word(v, "icon"), words: left.letters(word(v, "text")).chars().take(120).collect() },
        "text" => Is::Text(left.letters(word(v, "text"))),
        "icon" => Is::Icon(word(v, "name")),
        "cover" => Is::Cover(word(v, "note")),
        "picture" => Is::Picture(id(v, "file")?),
        "sign" => Is::Sign(word(v, "name")),
        "rule" => Is::Rule,
        "button" => Is::Button { strong: flag(v, "strong") },
        "check" => Is::Check(flag(v, "ticked")),
        "field" => Is::Field { value: word(v, "value"), hint: word(v, "hint"), icon: word(v, "icon") },
        "dot" => Is::Dot(num(v, "r", 0.5, 500.0)?),
        "line" => Is::Line { points: points(v, left), thick: num(v, "thick", 0.5, 40.0).unwrap_or(2.0), dash: flag(v, "dash") },
        "shape" => Is::Shape(points(v, left)),
        "ring" => Is::Arc { from: num(v, "from", -1.0, 1.0).unwrap_or(0.0), to: num(v, "to", -1.0, 2.0).unwrap_or(1.0), r: num(v, "r", 1.0, 1000.0)?, thick: num(v, "thick", 0.5, 1000.0).unwrap_or(4.0) },
        "chart" => Is::Chart(Box::new(chart(v, left)?)),
        "table" => Is::Table(Box::new(table(v, left))),
        "month" => Is::Month { day: day(v, "month")?, folder: id(v, "folder"), week: flag(v, "week") },
        "dates" => Is::Dates(Default::default()),
        "entry" => Is::Entry { day: day(v, "day")?, words: left.letters(word(v, "text")).chars().take(200).collect() },
        "coming" => Is::Coming,
        "undated" => Is::Undated(id(v, "folder")),
        "calendars" => Is::Calendars,
        "pick" => Is::Pick { words: left.letters(word(v, "text")).chars().take(120).collect(), on: flag(v, "ticked"), place: v.get("place").and_then(|p| place(p.as_str()?)) },
        "notes" => Is::Notes { which: which(v), by: By::read(&word(v, "by")), down: flag(v, "down"), tag: crate::tags::name(&word(v, "tag")) },
        "people" => Is::People { which: which(v), find: word(v, "find") },
        _ => return None,
    };
    let lane = matches!(is, Is::Lane { .. });
    let holds = matches!(is, Is::Board { .. } | Is::Row | Is::Column | Is::Layer(_) | Is::Stage { .. } | Is::Float(_) | Is::Bar | Is::Menu { .. } | Is::Month { .. } | Is::Coming | Is::Notes { .. } | Is::People { .. });
    let mut p = Piece::new(is);
    if kind == "button" { p.kids.push(Piece::text(word(v, "text").chars().take(80).collect::<String>(), 14.0, Tint::Ink)) }
    p.tabs = flag(v, "tabs");
    (p.picked, p.plain, p.lifted, p.closes) = (flag(v, "picked"), flag(v, "plain"), flag(v, "lifted"), flag(v, "closes"));
    (p.focus, p.live, p.clears, p.head, p.keeps) = (flag(v, "focus"), flag(v, "live"), flag(v, "clears"), flag(v, "head"), flag(v, "keeps"));
    (p.key, p.tip, p.label, p.press, p.drag, p.drop) = (word(v, "key"), word(v, "tip"), word(v, "label"), word(v, "on"), word(v, "drag"), word(v, "drop"));
    p.at = v.get("at").and_then(|a| pair(a, 100_000.0));
    (p.w, p.h) = (long(v, "w"), long(v, "h"));
    p.least = num(v, "least", 0.0, 4000.0).unwrap_or(0.0);
    p.grow = num(v, "grow", 0.0, 100.0).unwrap_or(0.0);
    p.gap = num(v, "gap", 0.0, 200.0).unwrap_or(0.0);
    p.radius = num(v, "radius", 0.0, 999.0).unwrap_or(0.0);
    // Smaller than this can't be read.
    p.size = num(v, "size", if kind == "text" { 11.0 } else { 6.0 }, 120.0).unwrap_or(0.0);
    p.weight = num(v, "weight", 300.0, 800.0).unwrap_or(0.0);
    p.faint = num(v, "faint", 0.0, 1.0).unwrap_or(1.0);
    p.lines = num(v, "lines", 0.0, 1000.0).unwrap_or(0.0) as usize;
    p.pad = match v.get("pad") {
        Some(Value::Array(a)) => std::array::from_fn(|i| a.get(i).and_then(Value::as_f64).map_or(0.0, |n| (n as f32).clamp(0.0, 400.0))),
        _ => [num(v, "pad", 0.0, 400.0).unwrap_or(0.0); 4],
    };
    (p.fill, p.border, p.color) = (tint(v, "fill"), tint(v, "border"), tint(v, "color"));
    (p.mono, p.wrap, p.scroll) = (flag(v, "mono"), flag(v, "wrap"), flag(v, "scroll"));
    (p.moves, p.behind) = (flag(v, "moves"), flag(v, "behind"));
    p.sizes = match v.get("sizes").and_then(|x| x.as_array()) {
        Some(l) => Some([0, 1].map(|i| l.get(i).and_then(Value::as_f64).map_or(30.0, |n| (n as f32).clamp(8.0, 4000.0)))),
        None => flag(v, "sizes").then_some([40.0, 30.0]),
    };
    p.align = align(v, "align").unwrap_or_default();
    p.across = align(v, "across");
    if lane {
        let mut cards = Vec::new();
        for k in v.get("in").and_then(|k| k.as_array()).unwrap_or_default() {
            // A note is only its id.
            let k = match k {
                Value::String(n) if left.notes > 0 => { left.notes -= 1; cards.extend(hex(n).map(Slot::Note)); continue }
                Value::String(_) => { left.cut = true; break }
                k => one(k, deep + 1, left),
            };
            let Some(k) = k else { continue };
            match k.is {
                Is::Card(n) => cards.push(Slot::Note(n)),
                Is::Menu { .. } => p.kids.push(k),
                _ => { cards.push(Slot::Own(p.kids.len())); p.kids.push(k) }
            }
        }
        if let Is::Lane { cards: c, .. } = &mut p.is { *c = cards }
    }
    if let Is::Dates(_) = p.is { p.is = Is::Dates(std::sync::Arc::new(dates(v, deep, left, &mut p.kids))) }
    if let Is::List(rows) = &mut p.is { *rows = std::sync::Arc::new(list(v, deep, left)) }
    match &mut p.is {
        Is::Notes { which: Which::These(all), .. } => *all = std::sync::Arc::new(these(v, "in", left)),
        Is::People { which: Which::These(all), .. } => *all = std::sync::Arc::new(these(v, "these", left)),
        _ => {}
    }
    if holds {
        for k in v.get("in").and_then(|k| k.as_array()).unwrap_or_default() {
            // Those are notes, and there already.
            if kind == "notes" && k.as_str().is_some() { continue }
            if left.pieces == 0 {
                left.cut = true;
                break;
            }
            p.kids.extend(one(k, deep + 1, left));
        }
    }
    // Somebody who can't see an icon that does something has to hear what it is.
    if p.label.is_empty() && !p.press.is_empty() && !matches!(p.is, Is::Button { .. }) {
        let mut w = Vec::new();
        p.words(&mut w);
        p.label = if w.is_empty() { p.tip.clone() } else { w.join(" ").chars().take(200).collect() };
        if p.label.is_empty() { p.label = p.press.clone() }
    }
    Some(p)
}

/// `2026-12-28`
fn day(v: &Value, k: &str) -> Option<i32> {
    let mut p = v.get(k)?.as_str()?.split('-').map(|n| n.parse::<i64>().ok());
    let (y, m, d) = (p.next()??, p.next()??, p.next()??);
    crate::when::day(y, m, d).filter(|_| (1..=9999).contains(&y)).and_then(|d| i32::try_from(d).ok())
}

/// A folder or an Inbox: the space, and the folder, with a dash for none.
fn place(s: &str) -> Option<(crate::spaces::Id, Option<u64>)> {
    let (a, b) = s.split_once('/')?;
    let one = |s: &str| if s == "-" { Some(None) } else { hex(s).map(Some) };
    Some((one(a)?, one(b)?))
}

/// What is on which day. A day is a line: its number, perhaps with more behind a colon, and then a letter and an id for each.
fn dates(v: &Value, deep: usize, left: &mut Left, own: &mut Vec<Piece>) -> Vec<(i32, Mark)> {
    let mut out = Vec::new();
    for k in v.get("in").and_then(|k| k.as_array()).unwrap_or_default() {
        if left.rows == 0 { left.cut = true; break }
        if let Value::String(l) = k {
            let mut w = l.split(' ');
            let Some(day) = w.next().and_then(|d| d.split(':').next()?.parse::<i32>().ok()) else { continue };
            let had = out.len();
            out.extend(w.by_ref().filter_map(Mark::read).take(left.rows).map(|m| (day, m)));
            left.rows -= out.len() - had;
            left.cut |= w.next().is_some();
            continue;
        }
        if left.pieces == 0 { left.cut = true; break }
        let Some(k) = one(k, deep + 1, left) else { continue };
        let Is::Entry { day, .. } = k.is else { continue };
        out.push((day, Mark::Own(own.len())));
        own.push(k);
        left.rows -= 1;
    }
    out
}

/// Of which folder, or which by their ids. A folder that can't be one is empty, and not all there is.
fn which(v: &Value) -> Which {
    match v.get("folder").and_then(|f| f.as_str()) { Some("") => Which::Folder(None), Some(f) => Which::Folder(Some(hex(f).unwrap_or(0))), None => Which::These(Default::default()) }
}

/// The notes of some rows, by their ids, each once.
fn these(v: &Value, key: &str, left: &mut Left) -> Vec<u64> {
    let mut had = HashSet::new();
    let mut out = Vec::new();
    for n in v.get(key).and_then(|k| k.as_array()).unwrap_or_default().iter().filter_map(|k| hex(k.as_str()?)).filter(|n| had.insert(*n)) {
        if left.rows == 0 { left.cut = true; break }
        left.rows -= 1;
        out.push(n);
    }
    out
}

/// A task or the name of a note in a few letters.
fn short(s: &str) -> Option<Row> {
    let mut w = s.split(' ');
    match w.next()? {
        "n" => Some(Row::Name(hex(w.next()?)?, w.next().and_then(|a| a.parse().ok()).filter(|a: &f32| a.is_finite()).unwrap_or(0.0).clamp(0.0, 200.0))),
        "k" => Some(Row::Todo { note: hex(w.next()?)?, from: w.next().is_some() }),
        id => Some(Row::Task { id: hex(id)?, level: w.next()?.parse().unwrap_or(0).min(12), from: w.next().is_some() }),
    }
}

/// What is in a list. A task is only its id and how far in it is, and the name of a note its id and the room above it.
fn list(v: &Value, deep: usize, left: &mut Left) -> Rows {
    let mut r = Rows::default();
    let mut there = HashSet::new();
    for k in v.get("in").and_then(|k| k.as_array()).unwrap_or_default() {
        if left.rows == 0 { left.cut = true; break }
        let new = if let Value::String(x) = k { short(x) } else {
            if left.pieces == 0 { left.cut = true; break }
            one(k, deep + 1, left).map(|k| match k.is {
                Is::Task { id, level, from } => Row::Task { id, level, from },
                Is::Todo { note, from } => Row::Todo { note, from },
                Is::Name(id) => Row::Name(id, k.pad[0]),
                _ => { r.own.push(k); Row::Own(r.own.len() - 1) }
            })
        };
        // Each is there once.
        let Some(new) = new.filter(|n| match n { Row::Task { id, .. } => there.insert((0, *id)), Row::Name(id, _) => there.insert((1, *id)), Row::Todo { note, .. } => there.insert((2, *note)), Row::Own(_) => true }) else { continue };
        left.rows -= 1;
        r.all.push(new);
    }
    r
}

fn chart(v: &Value, left: &mut Left) -> Option<Chart> {
    use chart::Mark;
    let mut c = Chart::new(match v.get("kind")?.as_str()? {
        "bars" => Mark::Bar,
        "stack" => Mark::Stacked,
        "line" => Mark::Line,
        "area" => Mark::Area,
        "pie" => Mark::Pie,
        "rank" => Mark::Rank,
        "funnel" => Mark::Funnel,
        "heat" => Mark::Heat,
        "spark" => Mark::Spark,
        "meter" => Mark::Meter,
        _ => return None,
    });
    let list = |v: &Value, k: &str| v.get(k).and_then(|l| l.as_array()).map_or(0, <[Value]>::len);
    let wants = list(v, "labels").max(v.get("series").and_then(|l| l.as_array()).unwrap_or_default().iter().take(MOST_SERIES).map(|s| list(s, "values")).max().unwrap_or(0)).min(MOST_POINTS);
    let lines = list(v, "series").min(MOST_SERIES) + 1;
    let places = left.cells(wants * lines) / lines;
    c.labels = v.get("labels").and_then(|l| l.as_array()).unwrap_or_default().iter().take(places).map(|l| l.as_str().unwrap_or_default().chars().take(200).collect()).collect();
    c.series = v.get("series").and_then(|l| l.as_array()).unwrap_or_default().iter().take(MOST_SERIES).enumerate().map(|(i, s)| Series {
        name: word(s, "name"),
        values: s.get("values").and_then(|l| l.as_array()).unwrap_or_default().iter().take(places).map(|n| n.as_f64().filter(|n| n.is_finite())).collect(),
        tint: tint(s, "color").unwrap_or(Tint::Series(i as u8)),
    }).collect();
    // A place without a name, or a name without a place, would be drawn beside the others.
    let most = c.series.iter().map(|s| s.values.len()).max().unwrap_or(0);
    c.labels.resize(most, String::new());
    for s in &mut c.series { s.values.resize(most, None) }
    c.format = v.get("format").and_then(|f| f.as_str()).and_then(Format::read).unwrap_or_default();
    c.high = num(v, "high", 24.0, 1200.0).unwrap_or(c.high);
    c.target = v.get("target").and_then(Value::as_f64).filter(|n| n.is_finite());
    Some(c)
}

fn table(v: &Value, left: &mut Left) -> Table {
    let list = |k: &str| v.get(k).and_then(|l| l.as_array()).unwrap_or_default();
    let heads: Vec<(String, bool)> = list("heads").iter().take(40).map(|h| { let h = h.as_str().unwrap_or_default(); (h.trim_start_matches('#').to_owned(), h.starts_with('#')) }).collect();
    let all = list("rows");
    let wide = heads.len().max(1);
    let shown = left.cells(all.len().min(MOST_ROWS) * wide) / wide;
    let rows = all.iter().take(shown).map(|r| {
        let mut r: Vec<String> = r.as_array().unwrap_or_default().iter().take(heads.len()).map(|c| c.as_str().map_or_else(|| c.as_f64().map(|n| Format::Plain.write(n)).unwrap_or_default(), |s| s.chars().take(500).collect())).collect();
        r.resize(heads.len(), String::new());
        r
    }).collect();
    Table { heads, rows, more: all.len() - shown }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(s: &str) -> (Piece, bool) {
        piece(&rune_json::parse_owned(s).unwrap())
    }

    #[test]
    fn a_drawing_is_read_as_it_was_written() {
        let (p, cut) = read(r##"{"is":"column","gap":8,"pad":[1,2,3,4],"in":[
            {"is":"text","text":"Hi","size":20,"weight":650,"color":"accent"},{"is":"button","text":"Go","strong":true,"on":"go"},
            {"is":"field","key":"name","hint":"Name"},{"is":"check","ticked":true,"on":"t","label":"Done"},{"is":"row","grow":1,"w":"50%"},
            {"is":"chart","kind":"bars","labels":["a","b"],"series":[{"name":"n","values":[1,2,3]}]},{"is":"table","heads":["Name","#Cost"],"rows":[["Rent",1200],["x"]]}]}"##);
        assert!(!cut);
        assert_eq!((p.kids.len(), p.gap, p.pad), (7, 8.0, [1.0, 2.0, 3.0, 4.0]));
        assert_eq!((&p.kids[0].is, p.kids[0].size, p.kids[0].color), (&Is::Text("Hi".into()), 20.0, Some(Tint::Accent)));
        assert_eq!((&p.kids[1].is, p.kids[1].press.as_str()), (&Is::Button { strong: true }, "go"));
        assert_eq!(p.kids[4].w, Len::Part(0.5));
        let Is::Chart(c) = &p.kids[5].is else { panic!() };
        assert_eq!((c.labels.len(), c.series[0].values.len()), (3, 3), "every place has a name");
        let Is::Table(t) = &p.kids[6].is else { panic!() };
        assert_eq!((t.heads[1].clone(), t.rows[0][1].as_str(), t.rows[1].len()), (("Cost".into(), true), "1,200", 2));
    }

    #[test]
    fn whatever_somebody_writes_can_be_drawn() {
        for s in ["null", "3", "[]", "{}", r#"{"is":7}"#, r#"{"is":"nope"}"#, r#"{"is":"dot"}"#, r#"{"is":"layer","size":[0,-5]}"#, r#"{"is":"chart"}"#, r#"{"is":"text","text":7,"size":1e300,"pad":-4,"w":-9,"gap":1e99,"faint":7}"#,
            r#"{"is":"line","points":[[1],[1,2,3],["a",2],[1e99,2],[3,4]]}"#, r#"{"is":"chart","kind":"pie","series":[{"values":["x",null,1e308]}]}"#, r#"{"is":"table","rows":[7,["a"]]}"#, r#"{"is":"row","w":"x%","h":"9999999%"}"#] {
            let (p, _) = read(s);
            assert!(p.size <= 120.0 && p.gap <= 200.0 && p.pad[0] >= 0.0 && p.faint <= 1.0, "{s}");
        }
        // Deeper and more than anybody can look at.
        let deep = format!("{}{}", r#"{"is":"row","in":["#.repeat(50), r#"{"is":"rule"}"#.to_owned() + &"]}".repeat(50));
        assert!(read(&deep).1);
        let many = format!(r#"{{"is":"column","in":[{}]}}"#, vec![r#"{"is":"rule"}"#; 9000].join(","));
        let (p, cut) = read(&many);
        assert!(cut && p.count() <= MOST);
    }

    #[test]
    fn many_small_tables_and_charts_are_not_more_than_one_can_draw() {
        fn cells(p: &Piece) -> usize {
            p.kids.iter().map(cells).sum::<usize>() + match &p.is { Is::Table(t) => t.rows.len() * t.heads.len(), Is::Chart(c) => c.series.iter().map(|s| s.values.len()).sum(), _ => 0 }
        }
        let heads = vec!["\"\""; 40].join(",");
        let table = format!(r#"{{"is":"table","heads":[{heads}],"rows":[{}]}}"#, vec!["[]"; 200].join(","));
        let chart = format!(r#"{{"is":"chart","kind":"line","series":[{{"values":[{}]}},{{}},{{}},{{}},{{}},{{}},{{}},{{}}]}}"#, vec!["1"; 400].join(","));
        for one in [table, chart] {
            let (p, cut) = read(&format!(r#"{{"is":"column","in":[{}]}}"#, vec![one; 300].join(",")));
            assert!(cut && cells(&p) <= CELLS, "{}", cells(&p));
        }
    }

    #[test]
    fn what_can_be_pressed_has_a_name() {
        for (s, name) in [(r#"{"is":"icon","name":"plus","on":"add","tip":"Add one"}"#, "Add one"), (r#"{"is":"row","on":"open","in":[{"is":"text","text":"Rent"}]}"#, "Rent"), (r#"{"is":"icon","name":"plus","on":"add"}"#, "add")] {
            assert_eq!(read(s).0.label, name);
        }
    }

    fn after(s: &str, known: &mut Known) -> Option<(Piece, bool)> {
        piece_after(&rune_json::parse_owned(s).unwrap(), known)
    }

    #[test]
    fn what_is_the_same_is_taken_from_the_last_drawing() {
        let mut k = Known::default();
        let new = r#"{"is":"column","in":[{"is":"kept","keep":"a","in":[{"is":"text","text":"One"}]},{"is":"kept","keep":"b","in":[{"is":"text","text":"Two"}]}]}"#;
        let first = after(new, &mut k).unwrap();
        assert_eq!(first, after(r#"{"is":"column","in":[{"is":"kept","keep":"a"},{"is":"kept","keep":"b"}]}"#, &mut k).unwrap());
        // B wasn't in one drawing, so it is no longer known in the next.
        assert!(after(r#"{"is":"column","in":[{"is":"kept","keep":"a"}]}"#, &mut k).is_some());
        assert!(after(r#"{"is":"column","in":[{"is":"kept","keep":"b"}]}"#, &mut k).is_none());
        // Without a last drawing nothing is known.
        assert!(after(r#"{"is":"kept","keep":"a"}"#, &mut Known::default()).is_none());
    }

    #[test]
    fn a_drawing_cant_grow_out_of_itself() {
        let mut k = Known::default();
        assert!(after(r#"{"is":"kept","keep":"a","in":[{"is":"row","in":[{"is":"text","text":"x"}]}]}"#, &mut k).is_some());
        // The same one twice is not known the second time.
        assert!(after(r#"{"is":"row","in":[{"is":"kept","keep":"a"},{"is":"kept","keep":"a"}]}"#, &mut k).is_none());
        // Deeper by one in each drawing: it ends where every drawing does.
        let mut k = Known::default();
        after(r#"{"is":"kept","keep":"a","in":[{"is":"row"}]}"#, &mut k).unwrap();
        let mut last = 0;
        for _ in 0..200 {
            let Some((p, _)) = after(r#"{"is":"kept","keep":"a","in":[{"is":"row","in":[{"is":"kept","keep":"a"}]}]}"#, &mut k) else { break };
            last = last.max(super::deep(&p));
        }
        assert!(last > 1 && last <= DEEPEST + 2, "{last}");
    }
}
