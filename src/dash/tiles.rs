//! The tiles that are ready: a number, charts, a table, a list, a goal. Each says what is wrong in its own place, so
//! one mistake never takes the whole dashboard away.

use super::lang::{Expr, Line, What, Wrong};
use super::run::{Run, V, field, human, near, order, tint};
use crate::pieces::chart::{Chart, MOST_POINTS, MOST_ROWS, MOST_SERIES, Mark, Series, Table};
use crate::pieces::number::Format;
use crate::pieces::{Align, Is, Len, Piece, Tint};

pub const NAMES: [&str; 15] = ["number", "line", "area", "bar", "stacked", "rank", "pie", "funnel", "heat", "table", "list", "progress", "words", "card", "note"];

type Do<T> = Result<T, Wrong>;

/// How wide each is when nobody says, in twelfths.
pub fn width(l: &Line) -> f32 {
    let said = l.inside.iter().find(|x| x.name == "width").and_then(|x| x.values.first()).and_then(|e| if let What::Number(n, _) = e.what { Some(n as f32) } else { None });
    said.map(|n| n.clamp(1.0, 12.0)).unwrap_or(match l.name.as_str() {
        "number" | "progress" => 3.0,
        "pie" | "rank" | "funnel" | "list" => 6.0,
        _ => 12.0,
    })
}

/// What a tile is made of, after its lines were read.
struct Told<'a> {
    title: String,
    note: String,
    format: Format,
    high: f32,
    tint: Option<Tint>,
    x: Option<&'a Expr>,
    y: Vec<(Option<String>, &'a Expr)>,
    rows: Option<V>,
    columns: Vec<&'a Line>,
    rest: Vec<&'a Line>,
}

/// The lines a tile knows, for when one is misspelled.
const KNOWN: [&str; 22] = ["show", "was", "goal", "good", "trend", "rows", "x", "y", "column", "format", "color", "high", "width", "note", "sort", "most", "name", "by", "link", "let", "empty", "about"];

fn bad<T>(at: usize, why: impl Into<String>) -> Do<T> {
    Err(Wrong::new(at, why))
}

fn told<'a>(r: &mut Run<'a>, l: &'a Line) -> Do<Told<'a>> {
    let mut t = Told { title: String::new(), note: String::new(), format: Format::Plain, high: if l.name == "pie" { 170.0 } else { 190.0 }, tint: None, x: None, y: Vec::new(), rows: None, columns: Vec::new(), rest: Vec::new() };
    if let Some(e) = l.values.first() { t.title = r.words(e)? }
    if let Some(e) = l.values.get(1) { return bad(e.at, "Only a title goes here. The rest goes between { and }.") }
    let one = |x: &'a Line| x.values.first().ok_or_else(|| Wrong::new(x.at, format!("A value for {} is missing.", x.name)));
    for x in &l.inside {
        match x.name.as_str() {
            "note" => t.note = r.words(one(x)?)?,
            "format" => {
                let s = r.word(one(x)?)?.words();
                t.format = Format::read(&s).ok_or_else(|| Wrong::new(x.at, near(&s, &Format::NAMES, "among the formats")))?;
            }
            "high" => t.high = r.eval(one(x)?)?.num().unwrap_or(190.0).clamp(40.0, 1200.0) as f32,
            "color" => { let v = r.word(one(x)?)?; t.tint = Some(tint(&v, x.at)?) }
            "x" | "name" | "by" => t.x = Some(one(x)?),
            "y" | "show" if l.name != "number" && l.name != "progress" => {
                let mut name = None;
                for e in &x.values {
                    if let What::Text(s) = &e.what { name = Some(s.clone()) } else { t.y.push((name.take(), e)) }
                }
            }
            "rows" => {
                let v = r.eval(one(x)?)?;
                if !matches!(v, V::List(_) | V::Nil) { return bad(x.at, "These aren\u{2019}t rows. A list is needed, such as one of campaigns or days.") }
                t.rows = Some(v);
            }
            "column" => t.columns.push(x),
            "width" => {}
            "let" => {
                let Some(e) = x.values.first() else { return bad(x.at, "A value is missing here.") };
                let v = r.eval(e)?;
                r.put(&x.names[0], v);
            }
            n if KNOWN.contains(&n) => t.rest.push(x),
            n => return bad(x.at, near(n, &KNOWN, "for this tile")),
        }
    }
    Ok(t)
}

impl<'a> Told<'a> {
    fn get(&self, name: &str) -> Option<&'a Expr> {
        self.rest.iter().find(|x| x.name == name)?.values.first()
    }

    /// The rows to draw: those it was told, or the only list there is.
    fn rows(&self, r: &mut Run, at: usize) -> Do<Vec<V>> {
        let v = match &self.rows {
            Some(v) => v.clone(),
            None => match r.only_list() { Some(v) => v, None if r.waits => V::Nil, None => return bad(at, "Say which rows to show, such as rows days.") },
        };
        r.more(v.list().len() / 4, at)?;
        let mut all = v.list().to_vec();
        if let Some(e) = self.get("sort") {
            let mut keyed = all.into_iter().map(|x| Ok((inside(r, &x, e)?, x))).collect::<Do<Vec<_>>>()?;
            // Most first is what people mean by sorting numbers.
            keyed.sort_by(|a, b| if a.0.num().is_some() && b.0.num().is_some() { order(&b.0, &a.0) } else { order(&a.0, &b.0) });
            all = keyed.into_iter().map(|x| x.1).collect();
        }
        if let Some(e) = self.get("most") { let n = r.eval(e)?.num().unwrap_or(0.0).max(0.0) as usize; all.truncate(n) }
        Ok(all)
    }
}

/// An expression about one row, whose fields are names.
fn inside(r: &mut Run, row: &V, e: &Expr) -> Do<V> {
    r.with(vec![(String::new(), row.clone()), ("it".into(), row.clone())], |r| r.eval(e))
}

/// The frame around a tile. All of them stand on the same page, so there is a quiet line and no shadow.
fn frame(title: &str, note: &str, body: Vec<Piece>) -> Piece {
    let mut p = Piece { gap: 10.0, pad: [14.0, 16.0, 16.0, 16.0], radius: 10.0, border: Some(Tint::Line), h: Len::Auto, ..Piece::column() };
    if !title.is_empty() || !note.is_empty() {
        let mut head = Piece { gap: 8.0, ..Piece::row() }.with(Piece { weight: 550.0, grow: 1.0, ..Piece::text(title, 13.0, Tint::Ink) });
        if !note.is_empty() { head = head.with(Piece::text(note, 13.0, Tint::Soft)) }
        p.kids.push(head);
    }
    p.kids.extend(body);
    p
}

/// A tile, or what is wrong with it in its place.
pub fn tile<'a>(r: &mut Run<'a>, l: &'a Line) -> Do<Piece> {
    let made = r.with(Vec::new(), |r| draw(r, l));
    match made {
        Ok(p) => Ok(p),
        // A tile that goes on for too long would only do so again in the next one.
        Err(w) if w.why.starts_with("This is too much") => Err(w),
        Err(w) => {
            let title = match l.values.first().map(|e| &e.what) { Some(What::Text(s)) => s.clone(), _ => human(&l.name) };
            r.wrong.push(w.clone());
            Ok(frame(&title, "", vec![Piece { gap: 8.0, across: Some(Align::Start), ..Piece::row() }
                .with(Piece { size: 15.0, color: Some(Tint::Warn), pad: [1.0, 0.0, 0.0, 0.0], ..Piece::new(Is::Icon("notice".into())) })
                .with(Piece { wrap: true, grow: 1.0, ..Piece::text(w.why, 13.0, Tint::Soft) })]))
        }
    }
}

fn draw<'a>(r: &mut Run<'a>, l: &'a Line) -> Do<Piece> {
    let name = l.name.as_str();
    if name == "words" || name == "note" {
        let Some(e) = l.values.first() else { return bad(l.at, "What it says is missing.") };
        let s = r.words(e)?;
        return Ok(if name == "words" { Piece { weight: 700.0, pad: [6.0, 0.0, 0.0, 0.0], wrap: true, ..Piece::text(s, 16.0, Tint::Ink) } } else { Piece { wrap: true, ..Piece::text(s, 14.0, Tint::Soft) } });
    }
    if name == "card" {
        let (mut title, mut note) = (String::new(), String::new());
        if let Some(e) = l.values.first() { title = r.words(e)? }
        let mut body = Vec::new();
        let n = l.inside.iter().position(|x| !matches!(x.name.as_str(), "note" | "width")).unwrap_or(l.inside.len());
        for x in &l.inside[..n] { if x.name == "note" && let Some(e) = x.values.first() { note = r.words(e)? } }
        r.draw(&l.inside[n..], &mut body)?;
        return Ok(frame(&title, &note, body));
    }
    let t = told(r, l)?;
    match name {
        "number" => number(r, l, &t),
        "progress" => progress(r, l, &t),
        "table" => table(r, l, &t),
        "list" => list(r, l, &t),
        _ => chart(r, l, &t),
    }
}

fn number<'a>(r: &mut Run<'a>, l: &'a Line, t: &Told<'a>) -> Do<Piece> {
    let Some(e) = t.get("show") else { return bad(l.at, "What it shows is missing, such as show sent.") };
    let v = r.eval(e)?;
    r.say(&v, e.at)?;
    let says = |v: &V| match v { V::Nil => "\u{2013}".into(), V::Text(s) if v.num().is_none() => s.to_string(), v => v.num().map_or_else(|| v.words(), |n| t.format.short(n)) };
    if matches!(v, V::List(_) | V::Map(_)) { return bad(e.at, "This is more than one value. Use sum, avg, last or count to make it one.") }
    let mut big = Piece { weight: 700.0, tip: v.num().map(|n| t.format.write(n)).filter(|s| *s != says(&v)).unwrap_or_default(), ..Piece::text(says(&v), 30.0, Tint::Ink) };
    if says(&v).chars().count() > 12 { (big.size, big.wrap) = (18.0, true) }
    let mut body = vec![big];
    let up = match t.get("good") { Some(e) => match r.word(e)?.words().as_str() { "down" => Some(false), "none" => None, _ => Some(true) }, None => Some(true) };
    if let Some(e) = t.get("was") {
        let was = r.eval(e)?;
        if let (Some(a), Some(b)) = (v.num(), was.num()) {
            let words = t.format.write(b);
            let (icon, tint, says) = if a == b { (None, Tint::Soft, "The same as before".to_owned()) } else {
                // A share has no share of its own: from 4% to 5% is one point, and not a quarter more.
                let by = if t.format == Format::Percent { format!("{} pt", Format::Plain.write(((a - b).abs() * 1000.0).round() / 10.0)) } else if b != 0.0 { Format::Percent.write(((a - b) / b).abs()) } else { t.format.short((a - b).abs()) };
                (Some(if a > b { "up" } else { "down" }), match up { None => Tint::Soft, Some(u) if (a > b) == u => Tint::Good, _ => Tint::Bad }, by)
            };
            let mut p = Piece { gap: 4.0, wrap: true, tip: format!("{words} before"), ..Piece::row() };
            if let Some(i) = icon { p.kids.push(Piece { size: 14.0, color: Some(tint), label: if i == "up" { "Up".into() } else { "Down".into() }, ..Piece::new(Is::Icon(i.into())) }) }
            p.kids.push(Piece { weight: 550.0, ..Piece::text(says, 13.0, if icon.is_some() { Tint::Ink } else { Tint::Soft }) });
            if icon.is_some() { p.kids.push(Piece::text(format!("from {}", t.format.short(b)), 13.0, Tint::Soft)) }
            body.push(p);
        }
    }
    if let Some(e) = t.get("goal") {
        let goal = r.eval(e)?.num();
        if let (Some(a), Some(g)) = (v.num(), goal.filter(|g| *g > 0.0)) {
            body.push(meter(a, g, t, up != Some(false)));
            body.push(Piece::text(format!("{} of {}", Format::Percent.write((a / g * 100.0).round() / 100.0), t.format.short(g)), 13.0, Tint::Soft));
        }
    }
    // Whoever wants numbers instead of charts has the number already.
    if let Some(e) = t.get("trend").filter(|_| !r.plain) {
        let v = r.eval(e)?;
        let values: Vec<Option<f64>> = v.list().iter().map(V::num).collect();
        let values = values[values.len().saturating_sub(MOST_POINTS)..].to_vec();
        if values.len() > 1 { body.push(Piece::new(Is::Chart(Box::new(Chart { high: 40.0, format: t.format, series: vec![Series { name: String::new(), values, tint: t.tint.unwrap_or(Tint::Series(0)) }], ..Chart::new(Mark::Spark) })))) }
    }
    Ok(frame(&t.title, &t.note, vec![Piece { gap: 5.0, kids: body, ..Piece::column() }]))
}

fn meter(v: f64, goal: f64, t: &Told, up: bool) -> Piece {
    // Past a limit it is bad, past a goal it is done.
    let tint = if v > goal && !up { Tint::Bad } else { t.tint.unwrap_or(Tint::Series(0)) };
    Piece { pad: [4.0, 0.0, 2.0, 0.0], ..Piece::new(Is::Chart(Box::new(Chart { target: Some(goal), format: t.format, series: vec![Series { name: String::new(), values: vec![Some(v)], tint }], ..Chart::new(Mark::Meter) }))) }
}

fn progress<'a>(r: &mut Run<'a>, l: &'a Line, t: &Told<'a>) -> Do<Piece> {
    let (Some(e), Some(g)) = (t.get("show"), t.get("goal")) else { return bad(l.at, "It needs what there is and where it should get to, such as show done and goal total.") };
    let (v, g) = (r.eval(e)?.num(), r.eval(g)?.num().filter(|g| *g > 0.0));
    let up = match t.get("good") { Some(e) => match r.word(e)?.words().as_str() { "down" => Some(false), "none" => None, _ => Some(true) }, None => Some(true) };
    let (Some(v), Some(g)) = (v, g) else { return Ok(frame(&t.title, &t.note, vec![nothing("Nothing yet")])) };
    let row = Piece { align: Align::Between, ..Piece::row() }.with(Piece { weight: 700.0, ..Piece::text(Format::Percent.write((v / g * 100.0).round() / 100.0), 22.0, Tint::Ink) }).with(Piece::text(format!("{} of {}", t.format.short(v), t.format.short(g)), 13.0, Tint::Soft));
    Ok(frame(&t.title, &t.note, vec![row, meter(v, g, t, up != Some(false))]))
}

fn nothing(s: &str) -> Piece {
    Piece { pad: [10.0, 0.0, 10.0, 0.0], align: Align::Center, ..Piece::text(s, 13.0, Tint::Soft) }
}

/// Said where there are no rows, in the words of whoever made it.
fn none<'a>(r: &mut Run<'a>, t: &Told<'a>) -> Do<Piece> {
    let s = match t.get("empty") { Some(e) => r.words(e)?, None => "Nothing here yet".into() };
    Ok(nothing(&s))
}

fn chart<'a>(r: &mut Run<'a>, l: &'a Line, t: &Told<'a>) -> Do<Piece> {
    let mark = match l.name.as_str() { "line" => Mark::Line, "area" => Mark::Area, "stacked" => Mark::Stacked, "rank" => Mark::Rank, "pie" => Mark::Pie, "funnel" => Mark::Funnel, "heat" => Mark::Heat, _ => Mark::Bar };
    let mut rows = t.rows(r, l.at)?;
    if rows.is_empty() { let p = none(r, t)?; return Ok(frame(&t.title, &t.note, vec![p])) }
    let many = matches!(mark, Mark::Line | Mark::Area | Mark::Bar | Mark::Stacked | Mark::Heat);
    // The last ones, which are the newest where it is about time. The first ones, where they are in an order.
    let most = if many { MOST_POINTS } else { 40 };
    if rows.len() > most { if many { rows.drain(..rows.len() - most); } else { rows.truncate(most) } }
    let first = rows[0].clone();
    // Without being told, the first field that isn't a number names them, and those that are get drawn.
    let fields: Vec<(String, bool)> = if let V::Map(m) = &first { m.iter().filter(|x| !matches!(x.1, V::List(_) | V::Map(_))).map(|(k, v)| (k.clone(), v.num().is_some() && !matches!(v, V::Bool(_)))).collect() } else { Vec::new() };
    let namer = if t.x.is_none() { fields.iter().find(|f| !f.1).map(|f| f.0.clone()) } else { None };
    let mut labels = Vec::with_capacity(rows.len());
    for row in &rows {
        labels.push(match (t.x, &namer) { (Some(e), _) => { let v = inside(r, row, e)?; r.day(&v, l.at)? } (None, Some(n)) => match field(row, n) { Some(v) => r.day(v, l.at)?, None => String::new() }, _ => String::new() });
    }
    let mut series: Vec<Series> = Vec::new();
    if t.y.is_empty() {
        r.more(rows.len() * fields.len(), l.at)?;
        for (k, _) in fields.iter().filter(|f| f.1) { series.push(Series { name: human(k), values: rows.iter().map(|x| field(x, k).and_then(V::num)).collect(), tint: Tint::Ink }) }
        if series.is_empty() && first.num().is_some() { series.push(Series { name: String::new(), values: rows.iter().map(V::num).collect(), tint: Tint::Ink }) }
    }
    for (name, e) in &t.y {
        let values = rows.iter().map(|x| Ok(inside(r, x, e)?.num())).collect::<Do<Vec<_>>>()?;
        let name = name.clone().unwrap_or_else(|| match &e.what { What::Word(w) | What::Field(_, w) => human(w), _ => t.title.clone() });
        series.push(Series { name, values, tint: Tint::Ink });
    }
    if series.is_empty() { return bad(l.at, "There is no number in these rows. Say what to draw, such as y sent.") }
    if series.len() > MOST_SERIES { return bad(l.at, format!("{} lines in one chart can\u{2019}t be told apart. {MOST_SERIES} is the most, so make two of them.", series.len())) }
    if !many { series.truncate(1) }
    for (i, s) in series.iter_mut().enumerate() { s.tint = if i == 0 { t.tint.unwrap_or(Tint::Series(0)) } else { Tint::Series(i as u8) } }
    if mark == Mark::Pie {
        let s = &mut series[0];
        if s.values.iter().flatten().any(|v| *v < 0.0) { return bad(l.at, "A pie can\u{2019}t show what is below zero. Use bar.") }
        // Most first, and what is left as one part.
        let mut all: Vec<(String, f64)> = labels.into_iter().zip(s.values.iter().map(|v| v.unwrap_or(0.0))).filter(|x| x.1 > 0.0).collect();
        all.sort_by(|a, b| b.1.total_cmp(&a.1));
        if all.len() > 6 { let rest: f64 = all.drain(5..).map(|x| x.1).sum(); all.push(("The rest".into(), rest)) }
        labels = all.iter().map(|x| x.0.clone()).collect();
        s.values = all.iter().map(|x| Some(x.1)).collect();
        if all.is_empty() { let p = none(r, t)?; return Ok(frame(&t.title, &t.note, vec![p])) }
    }
    let target = match t.get("goal") { Some(e) => r.eval(e)?.num(), None => None };
    let c = Chart { mark, labels, series, format: t.format, high: t.high, target };
    if c.empty() { let p = none(r, t)?; return Ok(frame(&t.title, &t.note, vec![p])) }
    let is = if r.plain { Is::Table(Box::new(c.table())) } else { Is::Chart(Box::new(c)) };
    Ok(frame(&t.title, &t.note, vec![Piece::new(is)]))
}

fn table<'a>(r: &mut Run<'a>, l: &'a Line, t: &Told<'a>) -> Do<Piece> {
    let mut rows = t.rows(r, l.at)?;
    if rows.is_empty() { let p = none(r, t)?; return Ok(frame(&t.title, &t.note, vec![p])) }
    let more = rows.len().saturating_sub(MOST_ROWS);
    rows.truncate(MOST_ROWS);
    let mut out = Table { more, ..Table::default() };
    if t.columns.is_empty() {
        let V::Map(m) = &rows[0] else { return bad(l.at, "These rows have no fields. Say what to show, such as column \"Name\" it.") };
        let keys: Vec<String> = m.iter().filter(|x| !matches!(x.1, V::List(_) | V::Map(_))).map(|x| x.0.clone()).take(8).collect();
        let nums: Vec<bool> = keys.iter().map(|k| rows.iter().filter_map(|x| field(x, k)).all(|v| matches!(v, V::Num(_) | V::Nil))).collect();
        out.heads = keys.iter().zip(&nums).map(|(k, n)| (human(k), *n)).collect();
        out.rows = rows.iter().map(|x| keys.iter().zip(&nums).map(|(k, n)| match field(x, k) { None => Ok(String::new()), Some(v) => if *n { r.say(v, l.at) } else { r.day(v, l.at) } }).collect()).collect::<Do<_>>()?;
        return Ok(frame(&t.title, &t.note, vec![Piece::new(Is::Table(Box::new(out)))]));
    }
    let mut cells: Vec<Vec<(String, bool)>> = vec![Vec::new(); rows.len()];
    for c in &t.columns {
        // `column "Open rate" opens / sent format percent`
        let mut v = c.values.iter();
        let first = v.next().ok_or_else(|| Wrong::new(c.at, "What to show is missing, such as column \"Name\" name."))?;
        let (head, e) = match (&first.what, v.next()) {
            (What::Text(s), Some(e)) => (s.clone(), e),
            (What::Word(w) | What::Field(_, w), None) => (human(w), first),
            (_, None) => return bad(c.at, "What to show is missing, such as column \"Name\" name."),
            (_, Some(_)) => return bad(c.at, "The name of a column comes first, between quotes."),
        };
        let mut format = None;
        let mut also = c.inside.iter().filter(|x| x.name == "format").filter_map(|x| x.values.first()).chain(match v.next() { Some(Expr { what: What::Word(w), .. }) if w == "format" => v.next(), Some(e) => return bad(e.at, "After what to show only format goes here."), None => None });
        if let Some(f) = also.next() {
            let s = r.word(f)?.words();
            format = Some(Format::read(&s).ok_or_else(|| Wrong::new(f.at, near(&s, &Format::NAMES, "among the formats")))?);
        }
        let mut num = format.is_some();
        for (i, x) in rows.iter().enumerate() {
            let v = inside(r, x, e)?;
            num |= matches!(v, V::Num(_));
            cells[i].push(match (format, v.num()) { (Some(f), Some(n)) => (f.write(n), true), _ => (r.day(&v, c.at)?, false) });
        }
        out.heads.push((head, num));
    }
    out.rows = cells.into_iter().map(|c| c.into_iter().map(|x| x.0).collect()).collect();
    Ok(frame(&t.title, &t.note, vec![Piece::new(Is::Table(Box::new(out)))]))
}

fn list<'a>(r: &mut Run<'a>, l: &'a Line, t: &Told<'a>) -> Do<Piece> {
    let mut rows = t.rows(r, l.at)?;
    if rows.is_empty() { let p = none(r, t)?; return Ok(frame(&t.title, &t.note, vec![p])) }
    let more = rows.len().saturating_sub(20);
    rows.truncate(20);
    let mut all = Piece { gap: 0.0, ..Piece::column() };
    let last = rows.len() - 1;
    for (i, x) in rows.iter().enumerate() {
        let main = match t.y.first().map(|y| y.1).or(t.x) { Some(e) => { let v = inside(r, x, e)?; r.say(&v, l.at)? } None => match x { V::Map(m) => match m.first() { Some(x) => r.say(&x.1, l.at)?, None => String::new() }, v => r.say(v, l.at)? } };
        let side = match t.y.get(1) { Some(y) => { let v = inside(r, x, y.1)?; if let V::Num(n) = v { t.format.write(n) } else { r.day(&v, l.at)? } } None => String::new() };
        let mut p = Piece { gap: 12.0, pad: [6.0, 0.0, 6.0, 0.0], radius: 6.0, ..Piece::row() }.with(Piece { grow: 1.0, ..Piece::text(main, 14.0, Tint::Ink) });
        if !side.is_empty() { p = p.with(Piece::text(side, 13.0, Tint::Soft)) }
        if let Some(e) = t.get("link") { let v = inside(r, x, e)?; let s = r.say(&v, e.at)?; if s.starts_with("https://") || s.starts_with("sandstone://note/") { p.press = s } }
        all = all.with(p);
        if i < last { all = all.with(Piece::new(Is::Rule)) }
    }
    if more > 0 { all = all.with(Piece { pad: [8.0, 0.0, 0.0, 0.0], ..Piece::text(format!("And {} more", Format::Plain.write(more as f64)), 13.0, Tint::Soft) }) }
    Ok(frame(&t.title, &t.note, vec![all]))
}
