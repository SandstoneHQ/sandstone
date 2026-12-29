//! What is written in files of Word, Excel, PowerPoint, Pages and LibreOffice. All of them are archives of XML. The words
//! come with their headings, lists, tables and pictures, and not with the exact look of the page.

use std::collections::HashMap;
use std::sync::Arc;

use rune::{Mark, MarkRange};

use super::read::{Sheet, Shown};
use super::xml::{Bit, attr, walk};
use crate::bring::text_of;
use crate::bring::zip::Entry;
use crate::doc::{Data, Kind, MAX_LEVEL};
use crate::pictures::{self, Pic};
use crate::store::Write;
use crate::tables;

pub struct Pack(HashMap<String, Entry>);

/// The bytes of pictures in a document, by the number that its blocks have for them.
pub type Pics = HashMap<u64, Arc<[u8]>>;

/// More than anybody reads, and few enough to be there at once.
pub const MOST_ROWS: usize = 100_000;
const MOST_BLOCKS: usize = 20_000;
/// Every cell on screen is drawn, so a sheet can't be endlessly wide.
pub const MOST_COLS: usize = 200;

impl Pack {
    pub fn new(all: Vec<Entry>) -> Pack {
        Pack(all.into_iter().map(|e| (e.name.clone(), e)).collect())
    }

    pub fn bytes(&self, name: &str) -> Option<Vec<u8>> {
        // A small archive can say that it holds a gigabyte of nothing.
        self.0.get(name).filter(|e| e.size < 200 << 20)?.read().ok()
    }

    pub fn text(&self, name: &str) -> Option<String> {
        Some(text_of(self.bytes(name)?))
    }

    /// What the numbers in a part stand for: other parts beside it, or addresses.
    fn refs(&self, part: &str) -> HashMap<String, String> {
        let (dir, name) = part.rsplit_once('/').unwrap_or(("", part));
        let mut out = HashMap::new();
        walk(&self.text(&format!("{dir}/_rels/{name}.rels")).unwrap_or_default(), |b| if let Bit::Open("Relationship", a) = b {
            let (Some(id), Some(to)) = (attr(a, "Id"), attr(a, "Target")) else { return };
            let to = if attr(a, "TargetMode").as_deref() == Some("External") { to } else { join(dir, &to) };
            out.insert(id, to);
        });
        out
    }

    /// The parts with a number at the end of their name, in the order of those numbers.
    fn numbered(&self, start: &str, end: &str) -> Vec<String> {
        let mut all: Vec<(u32, String)> = self.0.keys().filter_map(|k| Some((k.strip_prefix(start)?.strip_suffix(end)?.parse().ok()?, k.clone()))).collect();
        all.sort();
        all.into_iter().map(|x| x.1).collect()
    }
}

pub fn join(dir: &str, to: &str) -> String {
    if let Some(top) = to.strip_prefix('/') {
        return top.to_owned();
    }
    let mut at: Vec<&str> = dir.split('/').filter(|x| !x.is_empty()).collect();
    for x in to.split('/') {
        match x {
            ".." => drop(at.pop()),
            "." | "" => {}
            x => at.push(x),
        }
    }
    at.join("/")
}

/// Which of them it is. `None` when it is an archive of something else.
pub fn read(p: &Pack) -> Option<Shown> {
    let has = |n: &str| p.0.contains_key(n);
    if has("word/document.xml") {
        return Some(word(p));
    }
    if has("xl/workbook.xml") {
        return Some(Shown::Sheets(sheets(p)));
    }
    if has("ppt/presentation.xml") {
        return Some(slides(p));
    }
    if has("META-INF/container.xml") {
        return Some(book(p));
    }
    if let Some(x) = has("mimetype").then(|| p.text("content.xml")).flatten() {
        return Some(open(p, &x));
    }
    // Pages, Numbers and Keynote keep their own secret format, and a picture of the first page beside it.
    if p.0.keys().any(|k| k.starts_with("Index/") || k == "Index.zip") {
        return ["preview.jpg", "preview-web.jpg", "QuickLook/Thumbnail.jpg"].iter().find_map(|n| {
            let b = p.bytes(n)?;
            let i = rune::probe_raster(&b, rune::ImageLimits::new()).ok()?;
            Some(Shown::First(crate::doc::new_id(), b.into(), i.upright_size.unwrap_or(i.encoded_size).map(|x| x as f32)))
        });
    }
    None
}

// Words with marks.

#[derive(Default)]
pub struct Line {
    pub text: String,
    marks: Vec<MarkRange>,
}

impl Line {
    pub fn add(&mut self, words: &str, marks: &[Mark]) {
        let from = self.text.len();
        self.text.push_str(words);
        let to = self.text.len();
        for m in marks {
            match self.marks.iter_mut().find(|x| x.end == from && x.mark == *m) {
                Some(x) => x.end = to,
                None if to > from => self.marks.push(MarkRange { start: from, end: to, mark: m.clone() }),
                None => {}
            }
        }
    }

    pub fn take(&mut self, kind: Kind) -> Data {
        let l = std::mem::take(self);
        Data::new(kind, l.text).marked(l.marks)
    }
}

/// Tables in tables become lines of the cell they are in.
#[derive(Default)]
pub struct Out {
    pub all: Vec<Data>,
    pub rows: Vec<Vec<Data>>,
    cell: Vec<Data>,
    pub depth: usize,
}

impl Out {
    pub fn push(&mut self, d: Data) {
        if self.depth > 0 { self.cell.push(d) } else if self.all.len() < MOST_BLOCKS { self.all.push(d) }
    }

    pub fn end_cell(&mut self) {
        if self.depth != 1 {
            return;
        }
        let mut l = Line::default();
        for d in std::mem::take(&mut self.cell).into_iter().filter(|d| !d.text.trim().is_empty()) {
            if !l.text.is_empty() { l.text.push('\n') }
            let from = l.text.len();
            l.text.push_str(&d.text);
            l.marks.extend(d.marks.into_iter().map(|m| MarkRange { start: m.start + from, end: m.end + from, mark: m.mark }));
        }
        if self.rows.is_empty() { self.rows.push(Vec::new()) }
        if let Some(r) = self.rows.last_mut().filter(|r| r.len() < 60) { r.push(l.take(Kind::Text)) }
    }

    pub fn end_table(&mut self) {
        self.depth = self.depth.saturating_sub(1);
        if self.depth == 0 {
            let rows: Vec<Vec<Data>> = std::mem::take(&mut self.rows).into_iter().filter(|r| !r.is_empty()).collect();
            if !rows.is_empty() && self.all.len() < MOST_BLOCKS { self.all.extend(tables::table(rows)) }
        }
    }
}

fn on(a: &str) -> bool {
    !matches!(attr(a, "val").as_deref(), Some("0" | "false" | "none" | "off"))
}

fn heading(name: &str) -> Option<Kind> {
    let n = name.to_ascii_lowercase().replace([' ', '_'], "");
    match n.strip_prefix("heading").or_else(|| n.strip_prefix("berschrift")).or_else(|| n.strip_prefix("naslov")) {
        Some("1") => Some(Kind::Heading),
        Some(_) => Some(Kind::Subheading),
        None if n == "title" => Some(Kind::Heading),
        None if n == "subtitle" => Some(Kind::Subheading),
        None if n.contains("quote") => Some(Kind::Quote),
        None => None,
    }
}

fn word(p: &Pack) -> Shown {
    let part = "word/document.xml";
    let refs = p.refs(part);
    // What the styles are called, and which lists have numbers.
    let mut styles: HashMap<String, Kind> = HashMap::new();
    let mut style = String::new();
    walk(&p.text("word/styles.xml").unwrap_or_default(), |b| match b {
        Bit::Open("style", a) => style = attr(a, "styleId").unwrap_or_default(),
        Bit::Open("name", a) => if let Some(k) = attr(a, "val").and_then(|n| heading(&n)) { styles.insert(style.clone(), k); },
        _ => {}
    });
    let (mut plain, mut lists): (HashMap<(String, u8), bool>, HashMap<String, String>) = Default::default();
    let (mut list, mut level, mut num) = (String::new(), 0_u8, String::new());
    walk(&p.text("word/numbering.xml").unwrap_or_default(), |b| match b {
        Bit::Open("abstractNum", a) => list = attr(a, "abstractNumId").unwrap_or_default(),
        Bit::Open("lvl", a) => level = attr(a, "ilvl").and_then(|l| l.parse().ok()).unwrap_or(0),
        Bit::Open("numFmt", a) => drop(plain.insert((list.clone(), level), attr(a, "val").as_deref() == Some("bullet"))),
        Bit::Open("num", a) => num = attr(a, "numId").unwrap_or_default(),
        Bit::Open("abstractNumId", a) => drop(lists.insert(num.clone(), attr(a, "val").unwrap_or_default())),
        _ => {}
    });
    let (mut out, mut pics) = (Out::default(), Pics::new());
    let (mut line, mut kind, mut marks, mut link): (Line, Kind, Vec<Mark>, Option<Mark>) = (Line::default(), Kind::Text, Vec::new(), None);
    let (mut words, mut run, mut item) = (false, false, (None::<String>, 0_u8));
    // The second way of saying the same, for old programs.
    let mut again = 0_usize;
    walk(&p.text(part).unwrap_or_default(), |b| match b {
        Bit::Open("Fallback", _) => again += 1,
        Bit::Close("Fallback") => again = again.saturating_sub(1),
        _ if again > 0 => {}
        Bit::Open("tbl", _) => out.depth += 1,
        Bit::Close("tbl") => out.end_table(),
        Bit::Open("tr", _) if out.depth == 1 => out.rows.push(Vec::new()),
        Bit::Close("tc") => out.end_cell(),
        Bit::Open("p", _) => (kind, item) = (Kind::Text, (None, 0)),
        Bit::Open("pStyle", a) => if let Some(k) = attr(a, "val").and_then(|v| styles.get(&v).copied().or_else(|| heading(&v))) { kind = k },
        Bit::Open("numId", a) => item.0 = attr(a, "val").filter(|v| v != "0"),
        Bit::Open("ilvl", a) => item.1 = attr(a, "val").and_then(|v| v.parse().ok()).unwrap_or(0),
        Bit::Open("hyperlink", a) => link = attr(a, "id").and_then(|i| refs.get(&i)).filter(|u| u.starts_with("http") || u.starts_with("mailto:")).map(|u| Mark::Link(u.as_str().into())),
        Bit::Close("hyperlink") => link = None,
        Bit::Open("r", _) => (run, marks) = (true, link.iter().cloned().collect()),
        Bit::Close("r") => run = false,
        Bit::Open("b", a) if run && on(a) => marks.push(Mark::Bold),
        Bit::Open("i", a) if run && on(a) => marks.push(Mark::Italic),
        Bit::Open("u", a) if run && on(a) && link.is_none() => marks.push(Mark::Underline),
        Bit::Open("strike", a) if run && on(a) => marks.push(Mark::Strike),
        Bit::Open("t", _) => words = true,
        Bit::Close("t") => words = false,
        Bit::Words(w) if words => line.add(&w, &marks),
        Bit::Open("tab", _) if run => line.add("\t", &[]),
        Bit::Open("br" | "cr", _) if run => line.add("\n", &[]),
        Bit::Open("noBreakHyphen", _) => line.add("-", &marks),
        Bit::Open("blip", a) => if let Some(d) = attr(a, "embed").and_then(|i| refs.get(&i)).and_then(|n| p.bytes(n)).and_then(|b| picture(b, &mut pics)) {
            if !line.text.trim().is_empty() { out.push(line.take(kind)) }
            out.push(d);
        },
        Bit::Close("p") => {
            if kind == Kind::Text && let Some(n) = &item.0 {
                let l = item.1.min(MAX_LEVEL);
                let dots = lists.get(n).and_then(|a| plain.get(&(a.clone(), item.1))).copied().unwrap_or(true);
                kind = if dots { Kind::Bullet(l) } else { Kind::Number(l) };
            }
            if out.depth > 0 || !line.text.trim().is_empty() { out.push(line.take(kind)) } else { line = Line::default() }
        }
        _ => {}
    });
    Shown::words(out.all, pics)
}

/// A block for a picture, whose bytes stay in memory.
pub fn picture(bytes: Vec<u8>, pics: &mut Pics) -> Option<Data> {
    let (d, w) = pictures::block(bytes).ok()?;
    let (Kind::Picture(Pic { file, .. }), Write::File(_, b)) = (d.kind, w) else { return None };
    pics.insert(file, b);
    Some(d)
}

fn slides(p: &Pack) -> Shown {
    let (mut all, mut pics) = (Vec::new(), Pics::new());
    for (i, part) in p.numbered("ppt/slides/slide", ".xml").into_iter().enumerate() {
        let refs = p.refs(&part);
        let (mut line, mut marks, mut words, mut title, mut level, mut named) = (Line::default(), Vec::new(), false, false, 0_u8, false);
        if i > 0 { all.push(Data::new(Kind::Rule, "")) }
        let from = all.len();
        walk(&p.text(&part).unwrap_or_default(), |b| match b {
            Bit::Open("sp", _) => title = false,
            Bit::Open("ph", a) => title = matches!(attr(a, "type").as_deref(), Some("title" | "ctrTitle")),
            Bit::Open("p", _) => level = 0,
            Bit::Open("pPr", a) => level = attr(a, "lvl").and_then(|l| l.parse().ok()).unwrap_or(0).min(MAX_LEVEL),
            Bit::Open("rPr", a) => {
                marks.clear();
                if matches!(attr(a, "b").as_deref(), Some("1" | "true")) { marks.push(Mark::Bold) }
                if matches!(attr(a, "i").as_deref(), Some("1" | "true")) { marks.push(Mark::Italic) }
            }
            Bit::Open("t", _) => words = true,
            Bit::Close("t") => words = false,
            Bit::Words(w) if words => line.add(&w, if title { &[] } else { &marks }),
            Bit::Open("br", _) => line.add("\n", &[]),
            Bit::Open("blip", a) => if let Some(d) = attr(a, "embed").and_then(|i| refs.get(&i)).and_then(|n| p.bytes(n)).and_then(|b| picture(b, &mut pics)) { all.push(d) },
            Bit::Close("p") => {
                marks.clear();
                if line.text.trim().is_empty() {
                    line = Line::default();
                } else if title {
                    named = true;
                    all.insert(from, line.take(Kind::Heading));
                } else {
                    all.push(line.take(if level > 0 { Kind::Bullet(level - 1) } else { Kind::Text }));
                }
            }
            _ => {}
        });
        if !named {
            all.insert(from, Data::new(Kind::Heading, format!("Slide {}", i + 1)));
        }
        if all.len() > MOST_BLOCKS {
            break;
        }
    }
    Shown::words(all, pics)
}

/// An .epub: web pages in the order that a list gives.
fn book(p: &Pack) -> Shown {
    let mut list = String::new();
    walk(&p.text("META-INF/container.xml").unwrap_or_default(), |b| if let Bit::Open("rootfile", a) = b && list.is_empty() { list = attr(a, "full-path").unwrap_or_default() });
    let dir = list.rsplit_once('/').map_or("", |x| x.0);
    let (mut parts, mut order) = (HashMap::new(), Vec::new());
    walk(&p.text(&list).unwrap_or_default(), |b| match b {
        Bit::Open("item", a) => if let (Some(i), Some(h)) = (attr(a, "id"), attr(a, "href")) { parts.insert(i, join(dir, &h)); },
        Bit::Open("itemref", a) => order.extend(attr(a, "idref")),
        _ => {}
    });
    let mut all: Vec<Data> = Vec::new();
    for x in order.iter().filter_map(|i| p.text(parts.get(i)?)) {
        let body = x.find("<body").map_or(x.as_str(), |i| &x[i..]);
        all.extend(crate::bring::html::blocks(body, &mut super::read::Plain));
        if all.len() > MOST_BLOCKS {
            break;
        }
    }
    Shown::words(all, Pics::new())
}

/// Documents, sheets and slides of LibreOffice.
fn open(p: &Pack, x: &str) -> Shown {
    if x.contains("<office:spreadsheet") {
        return Shown::Sheets(open_sheets(x));
    }
    // What the styles of words stand for, and which lists have numbers at which level.
    let (mut styles, mut numbers): (HashMap<String, Vec<Mark>>, HashMap<(String, u8), bool>) = Default::default();
    let mut name = String::new();
    for part in [x, &p.text("styles.xml").unwrap_or_default()] {
        walk(part, |b| match b {
            Bit::Open("style" | "list-style", a) => name = attr(a, "name").unwrap_or_default(),
            Bit::Open("text-properties", a) => {
                let is = |n: &str, v: &[&str]| attr(a, n).is_some_and(|x| v.contains(&x.as_str()));
                let all = [(is("font-weight", &["bold", "600", "700", "800", "900"]), Mark::Bold), (is("font-style", &["italic", "oblique"]), Mark::Italic),
                    (is("text-underline-style", &["solid"]), Mark::Underline), (is("text-line-through-style", &["solid"]), Mark::Strike)];
                styles.insert(name.clone(), all.into_iter().filter(|x| x.0).map(|x| x.1).collect());
            }
            Bit::Open("list-level-style-number", a) => drop(numbers.insert((name.clone(), attr(a, "level").and_then(|l| l.parse().ok()).unwrap_or(1)), true)),
            _ => {}
        });
    }
    let (mut out, mut pics, mut line, mut kind, mut deep, mut slide) = (Out::default(), Pics::new(), Line::default(), Kind::Text, 0_usize, 0_usize);
    let (mut lists, mut spans, mut link): (Vec<String>, Vec<Vec<Mark>>, Option<Mark>) = Default::default();
    walk(x, |b| match b {
        Bit::Open("table", _) => out.depth += 1,
        Bit::Close("table") => out.end_table(),
        Bit::Open("table-row", _) if out.depth == 1 => out.rows.push(Vec::new()),
        Bit::Close("table-cell") => out.end_cell(),
        Bit::Open("page", _) => {
            if slide > 0 { out.push(Data::new(Kind::Rule, "")) }
            slide += 1;
            out.push(Data::new(Kind::Heading, format!("Slide {slide}")));
        }
        // A list in a list looks like the one around it, unless it says so.
        Bit::Open("list", a) => lists.push(attr(a, "style-name").or_else(|| lists.last().cloned()).unwrap_or_default()),
        Bit::Close("list") => drop(lists.pop()),
        Bit::Open("h", a) => (deep, kind) = (deep + 1, if attr(a, "outline-level").as_deref() == Some("1") { Kind::Heading } else { Kind::Subheading }),
        Bit::Open("p", _) => {
            deep += 1;
            kind = lists.last().map_or(Kind::Text, |n| {
                let l = lists.len().min(usize::from(MAX_LEVEL) + 1) as u8;
                if numbers.contains_key(&(n.clone(), l)) { Kind::Number(l - 1) } else { Kind::Bullet(l - 1) }
            });
        }
        Bit::Open("span", a) => spans.push(attr(a, "style-name").and_then(|n| styles.get(&n).cloned()).unwrap_or_default()),
        Bit::Close("span") => drop(spans.pop()),
        Bit::Open("a", a) => link = attr(a, "href").filter(|u| u.starts_with("http") || u.starts_with("mailto:")).map(|u| Mark::Link(u.as_str().into())),
        Bit::Close("a") => link = None,
        Bit::Open("image", a) => if let Some(d) = attr(a, "href").and_then(|n| p.bytes(&n)).and_then(|b| picture(b, &mut pics)) { out.push(d) },
        Bit::Words(w) if deep > 0 => {
            let marks: Vec<Mark> = spans.iter().flatten().chain(&link).cloned().collect();
            line.add(&w, &marks);
        }
        Bit::Open("s", a) if deep > 0 => line.add(&" ".repeat(attr(a, "c").and_then(|c| c.parse().ok()).unwrap_or(1).min(80)), &[]),
        Bit::Open("tab", _) if deep > 0 => line.add("\t", &[]),
        Bit::Open("line-break", _) if deep > 0 => line.add("\n", &[]),
        Bit::Close("p" | "h") => {
            deep = deep.saturating_sub(1);
            if deep == 0 { if out.depth > 0 || !line.text.trim().is_empty() { out.push(line.take(kind)) } else { line = Line::default() } }
        }
        _ => {}
    });
    Shown::words(out.all, pics)
}

fn open_sheets(x: &str) -> Vec<Sheet> {
    let mut all: Vec<Sheet> = Vec::new();
    let (mut row, mut cell, mut times, mut rows, mut inside) = (Vec::<String>::new(), String::new(), 1_usize, 1_usize, false);
    let count = |a: &str, n: &str| attr(a, n).and_then(|c| c.parse().ok()).unwrap_or(1_usize);
    walk(x, |b| match b {
        Bit::Open("table", a) => all.push(Sheet { name: attr(a, "name").unwrap_or_default(), rows: Vec::new(), more: false }),
        Bit::Open("table-row", a) => (row, rows) = (Vec::new(), count(a, "number-rows-repeated")),
        Bit::Open("table-cell" | "covered-table-cell", a) => (cell, times) = (String::new(), count(a, "number-columns-repeated")),
        Bit::Open("p", _) => {
            if !cell.is_empty() { cell.push('\n') }
            inside = true;
        }
        Bit::Close("p") => inside = false,
        Bit::Words(w) if inside => cell.push_str(&w),
        Bit::Close("table-cell" | "covered-table-cell") => for _ in 0..times.min(MOST_COLS.saturating_sub(row.len())) { row.push(cell.clone()) },
        Bit::Close("table-row") => if let Some(s) = all.last_mut() {
            trim(&mut row);
            // Empty rows to the end of the sheet are said as one that repeats a million times.
            let n = if row.is_empty() { rows.min(200) } else { rows };
            for _ in 0..n { s.push(row.clone()) }
        },
        _ => {}
    });
    all.into_iter().map(Sheet::tidy).collect()
}

pub fn trim(row: &mut Vec<String>) {
    while row.last().is_some_and(String::is_empty) { row.pop(); }
}

// Excel.

/// How a number is shown.
#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Plain,
    Date,
    Time,
    Both,
    /// How long something took.
    Hours,
    Percent(usize),
    Places(usize, bool),
}

pub fn look(code: &str) -> Look {
    let mut quoted = false;
    let mut bare = String::new();
    let mut it = code.split(';').next().unwrap_or("").chars();
    while let Some(c) = it.next() {
        match c {
            '"' => quoted = !quoted,
            '\\' | '_' | '*' => drop(it.next()),
            // A colour or a country, or hours that go past 24.
            '[' => {
                let word: String = it.by_ref().take_while(|c| *c != ']').collect();
                if matches!(word.to_ascii_lowercase().as_str(), "h" | "hh") { return Look::Hours }
            }
            c if !quoted => bare.push(c.to_ascii_lowercase()),
            _ => {}
        }
    }
    let day = bare.contains(['y', 'd']);
    let time = bare.contains(['h', 's']);
    let places = bare.split_once('.').map_or(0, |(_, r)| r.chars().take_while(|c| matches!(c, '0' | '#')).count());
    match (day, time) {
        (true, true) => Look::Both,
        (true, false) => Look::Date,
        (false, true) => Look::Time,
        _ if bare.contains('m') && !bare.contains('0') => Look::Date,
        _ if bare.contains('%') => Look::Percent(places),
        _ if bare.contains(['0', '#']) && !bare.contains(['e', '/', '?']) => Look::Places(places, bare.contains(',')),
        _ => Look::Plain,
    }
}

/// The ones that a file only has by their number.
pub fn built_in(i: u32) -> Look {
    match i {
        1 => Look::Places(0, false),
        2 => Look::Places(2, false),
        3 | 37 | 38 => Look::Places(0, true),
        4 | 39 | 40 | 43 | 44 => Look::Places(2, true),
        9 => Look::Percent(0),
        10 => Look::Percent(2),
        14..=17 => Look::Date,
        18..=21 | 45..=47 => Look::Time,
        22 => Look::Both,
        _ => Look::Plain,
    }
}

pub fn number(v: &str, l: Look, old: bool) -> String {
    let Ok(n) = v.parse::<f64>() else { return v.to_owned() };
    let grouped = |s: String| {
        let (whole, rest) = s.split_once('.').map_or((s.as_str(), None), |(a, b)| (a, Some(b)));
        let (minus, digits) = whole.strip_prefix('-').map_or(("", whole), |d| ("-", d));
        let mut out = minus.to_owned();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) { out.push(',') }
            out.push(c);
        }
        rest.map_or(out.clone(), |r| format!("{out}.{r}"))
    };
    let secs = (n.rem_euclid(1.0) * 86_400.0).round() as i64;
    // Days since the end of 1899, with a 29 February 1900 that never was. Old Macs began in 1904.
    let day = || {
        let d = n.floor() as i64 + if old { 1462 } else { 0 } - 25_569;
        let (y, m, d) = crate::when::date(d);
        format!("{y}-{m:02}-{d:02}")
    };
    let clock = || format!("{:02}:{:02}", secs / 3600 % 24, secs / 60 % 60);
    let real = (0.0..2_958_466.0).contains(&n);
    match l {
        Look::Date if real => day(),
        Look::Time if real => clock(),
        Look::Both if real => format!("{} {}", day(), clock()),
        Look::Hours if n >= 0.0 => format!("{}:{:02}", (n * 24.0 + 1e-6) as u64, secs / 60 % 60),
        Look::Percent(p) => format!("{:.p$}%", n * 100.0),
        Look::Places(p, true) => grouped(format!("{n:.p$}")),
        Look::Places(p, false) => format!("{n:.p$}"),
        // What a computer makes of 0.1 + 0.2 is nothing to show.
        _ if n.fract() != 0.0 => format!("{}", format!("{n:.10}").trim_end_matches('0').parse::<f64>().unwrap_or(n)),
        _ if n.abs() < 1e15 => format!("{n:.0}"),
        _ => v.to_owned(),
    }
}

fn sheets(p: &Pack) -> Vec<Sheet> {
    let part = "xl/workbook.xml";
    let refs = p.refs(part);
    // Words are kept once and pointed at.
    let mut shared: Vec<String> = Vec::new();
    let (mut inside, mut sound) = (false, false);
    walk(&p.text("xl/sharedStrings.xml").unwrap_or_default(), |b| match b {
        Bit::Open("si", _) => shared.push(String::new()),
        Bit::Open("rPh", _) => sound = true,
        Bit::Close("rPh") => sound = false,
        Bit::Open("t", _) => inside = !sound,
        Bit::Close("t") => inside = false,
        Bit::Words(w) if inside => if let Some(l) = shared.last_mut() { l.push_str(&w) },
        _ => {}
    });
    let mut own: HashMap<u32, Look> = HashMap::new();
    let mut looks: Vec<Look> = Vec::new();
    let mut cells = false;
    walk(&p.text("xl/styles.xml").unwrap_or_default(), |b| match b {
        Bit::Open("numFmt", a) => if let (Some(i), Some(c)) = (attr(a, "numFmtId").and_then(|i| i.parse().ok()), attr(a, "formatCode")) { own.insert(i, look(&c)); },
        Bit::Open("cellXfs", _) => cells = true,
        Bit::Close("cellXfs") => cells = false,
        Bit::Open("xf", a) if cells => {
            let i: u32 = attr(a, "numFmtId").and_then(|i| i.parse().ok()).unwrap_or(0);
            looks.push(own.get(&i).copied().unwrap_or_else(|| built_in(i)));
        }
        _ => {}
    });
    let (mut names, mut old) = (Vec::new(), false);
    walk(&p.text(part).unwrap_or_default(), |b| match b {
        Bit::Open("workbookPr", a) => old = matches!(attr(a, "date1904").as_deref(), Some("1" | "true")),
        Bit::Open("sheet", a) if attr(a, "state").is_none_or(|s| s == "visible") => names.push((attr(a, "name").unwrap_or_default(), attr(a, "id").and_then(|i| refs.get(&i).cloned()))),
        _ => {}
    });
    names.into_iter().map(|(name, part)| {
        let mut out = Sheet { name, rows: Vec::new(), more: false };
        let (mut row, mut at, mut kind, mut is, mut v, mut inside) = (Vec::<String>::new(), 0_usize, String::new(), Look::Plain, String::new(), false);
        walk(&part.and_then(|n| p.text(&n)).unwrap_or_default(), |b| match b {
            Bit::Open("row", a) => {
                row = Vec::new();
                // Rows with nothing in them are left out of the file.
                let n = attr(a, "r").and_then(|r| r.parse::<usize>().ok()).unwrap_or(out.rows.len() + 1);
                while out.rows.len() + 1 < n && !out.more { out.push(Vec::new()) }
            }
            Bit::Open("c", a) => {
                at = attr(a, "r").map_or(row.len(), |r| r.bytes().take_while(u8::is_ascii_alphabetic).fold(0_usize, |n, c| n.saturating_mul(26).saturating_add((c.to_ascii_uppercase() - b'A') as usize + 1)).saturating_sub(1));
                kind = attr(a, "t").unwrap_or_default();
                is = attr(a, "s").and_then(|s| looks.get(s.parse::<usize>().ok()?).copied()).unwrap_or(Look::Plain);
                v.clear();
            }
            Bit::Open("v" | "t", _) => inside = true,
            Bit::Close("v" | "t") => inside = false,
            Bit::Words(w) if inside => v.push_str(&w),
            Bit::Close("c") if at < MOST_COLS => {
                let said = match kind.as_str() {
                    "s" => v.parse::<usize>().ok().and_then(|i| shared.get(i).cloned()).unwrap_or_default(),
                    "b" => if v == "1" { "TRUE".into() } else { "FALSE".into() },
                    "str" | "inlineStr" | "e" | "d" => std::mem::take(&mut v),
                    _ if v.is_empty() => String::new(),
                    _ => number(&v, is, old),
                };
                if row.len() <= at { row.resize(at + 1, String::new()) }
                row[at] = said;
            }
            Bit::Close("row") => {
                trim(&mut row);
                out.push(std::mem::take(&mut row));
            }
            _ => {}
        });
        out.tidy()
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_look_as_they_do_in_a_sheet() {
        let say = |v: &str, code: &str| number(v, look(code), false);
        assert_eq!(say("46382", "dd.mm.yyyy"), "2026-12-26");
        assert_eq!(say("46382.75", "yyyy-mm-dd hh:mm"), "2026-12-26 18:00");
        assert_eq!([say("0.5", "hh:mm"), say("0.5", "[h]:mm"), say("1.75", "[h]:mm:ss")], ["12:00", "12:00", "42:00"]);
        assert_eq!(say("0.256", "0.0%"), "25.6%");
        assert_eq!(say("1234567.891", "#,##0.00 \"dinars\""), "1,234,567.89");
        assert_eq!(say("-1234", "#,##0"), "-1,234");
        assert_eq!(say("12", "\"day\" 0"), "12", "words in quotes don't make it a date");
        assert_eq!(say("0.30000000000000004", "General"), "0.3");
        assert_eq!(say("152000", "General"), "152000");
        assert_eq!(number("0", Look::Date, true), "1904-01-01");
    }

    #[test]
    fn where_a_part_is() {
        assert_eq!(join("word", "media/a.png"), "word/media/a.png");
        assert_eq!(join("ppt/slides", "../media/a.png"), "ppt/media/a.png");
        assert_eq!(join("xl", "/xl/worksheets/sheet1.xml"), "xl/worksheets/sheet1.xml");
        assert_eq!(join("xl", "../../../etc"), "etc");
    }
}
