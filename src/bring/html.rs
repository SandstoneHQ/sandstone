//! Notes from other apps as they write them in HTML: Evernote's ENML, Notion's pages, Apple's notes.
//!
//! The clipboard has a parser of its own in `clip.rs`. This one keeps what that one can't know: which box was
//! ticked, which picture goes where, and links to other notes that come along.

use rune::{Mark, MarkRange};

use super::{Goes, Refs};
use crate::plan::Plan;
use crate::doc::{Data, Kind, MAX_LEVEL, highlight};
use crate::tables::{self, MOST_COLS};

/// One tag as it was written.
struct Tag<'a> {
    name: String,
    rest: &'a str,
    close: bool,
    alone: bool,
}

impl Tag<'_> {
    fn get(&self, want: &str) -> Option<String> {
        let mut r = self.rest;
        loop {
            r = r.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
            let n = r.find(|c: char| c.is_whitespace() || c == '=' || c == '/').unwrap_or(r.len());
            if n == 0 {
                return None;
            }
            let (name, after) = r.split_at(n);
            let after = after.trim_start();
            let (value, next) = match after.strip_prefix('=').map(str::trim_start) {
                None => ("", after),
                Some(v) => match v.chars().next() {
                    Some(q @ ('"' | '\'')) => match v[1..].find(q) {
                        Some(e) => (&v[1..=e], &v[e + 2..]),
                        None => (&v[1..], ""),
                    },
                    _ => v.split_at(v.find(char::is_whitespace).unwrap_or(v.len())),
                },
            };
            if name.eq_ignore_ascii_case(want) {
                return Some(entities(value));
            }
            r = next;
        }
    }
}

/// `&amp;` and the like as the letters they stand for.
pub fn entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_owned();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.char_indices().take(12).find(|(_, c)| *c == ';').map(|x| x.0);
        match end.and_then(|e| Some((one(&rest[1..e])?, e))) {
            Some((c, e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn one(name: &str) -> Option<char> {
    if let Some(n) = name.strip_prefix('#') {
        let n = match n.strip_prefix(['x', 'X']) { Some(h) => u32::from_str_radix(h, 16).ok()?, None => n.parse().ok()? };
        return char::from_u32(n).filter(|c| *c != '\0');
    }
    const LATIN: &str = "nbsp iexcl cent pound curren yen brvbar sect uml copy ordf laquo not shy reg macr deg plusmn sup2 sup3 acute micro para middot \
        cedil sup1 ordm raquo frac14 frac12 frac34 iquest Agrave Aacute Acirc Atilde Auml Aring AElig Ccedil Egrave Eacute Ecirc Euml Igrave Iacute \
        Icirc Iuml ETH Ntilde Ograve Oacute Ocirc Otilde Ouml times Oslash Ugrave Uacute Ucirc Uuml Yacute THORN szlig agrave aacute acirc atilde auml \
        aring aelig ccedil egrave eacute ecirc euml igrave iacute icirc iuml eth ntilde ograve oacute ocirc otilde ouml divide oslash ugrave uacute \
        ucirc uuml yacute thorn yuml";
    Some(match name {
        "amp" => '&', "lt" => '<', "gt" => '>', "quot" => '"', "apos" => '\'',
        "ndash" => '\u{2013}', "mdash" => '\u{2014}', "hellip" => '\u{2026}', "bull" => '\u{2022}', "trade" => '\u{2122}', "euro" => '\u{20ac}',
        "lsquo" => '\u{2018}', "rsquo" => '\u{2019}', "ldquo" => '\u{201c}', "rdquo" => '\u{201d}', "sbquo" => '\u{201a}', "bdquo" => '\u{201e}',
        "larr" => '\u{2190}', "uarr" => '\u{2191}', "rarr" => '\u{2192}', "darr" => '\u{2193}', "check" => '\u{2713}', "infin" => '\u{221e}',
        "ne" => '\u{2260}', "le" => '\u{2264}', "ge" => '\u{2265}', "thinsp" => '\u{2009}', "ensp" => '\u{2002}', "emsp" => '\u{2003}', "zwnj" => '\u{200c}', "zwj" => '\u{200d}',
        _ => char::from_u32(LATIN.split_whitespace().position(|n| n == name)? as u32 + 160)?,
    })
}

/// What an open element does to the words in it.
#[derive(Clone, Copy, PartialEq)]
enum Does {
    Nothing,
    /// Its words begin and end on lines of their own.
    Block,
    Heading,
    Subheading,
    Quote,
    Code,
    List { numbered: bool, boxes: bool },
    Item,
    Cell { span: usize },
    Row,
    Table,
    Skip,
    /// A formula: only what was typed for it counts.
    Formula,
}

struct Open {
    name: String,
    does: Does,
    marks: Vec<(Mark, usize)>,
    link: Option<(Goes, usize)>,
}

/// A table being read, and what was written before it.
struct Table {
    before: Vec<Data>,
    rows: Vec<Vec<Vec<Data>>>,
}

struct Page<'a> {
    refs: &'a mut dyn Refs,
    out: Vec<Data>,
    open: Vec<Open>,
    tables: Vec<Table>,
    line: Data,
    /// The box in front of this line, and whether it is ticked.
    tick: Option<bool>,
    /// The line under way began with the item it is in.
    fresh: bool,
    /// Files that go under this line, and how much of the line only named them.
    under: Vec<Data>,
    named: usize,
    /// Which blocks were the last item, so more lines of it can join.
    item: Option<usize>,
}

pub fn blocks(html: &str, refs: &mut dyn Refs) -> Vec<Data> {
    let mut p = Page { refs, out: Vec::new(), open: Vec::new(), tables: Vec::new(), line: Data::new(Kind::Text, ""), tick: None, fresh: false, under: Vec::new(), named: 0, item: None };
    let mut rest = html;
    while !rest.is_empty() {
        let Some(at) = rest.find('<') else {
            p.words(rest);
            break;
        };
        if at > 0 {
            p.words(&rest[..at]);
        }
        rest = &rest[at..];
        if let Some(r) = rest.strip_prefix("<!--") {
            rest = r.find("-->").map_or("", |e| &r[e + 3..]);
            continue;
        }
        if let Some(r) = rest.strip_prefix("<![CDATA[") {
            let e = r.find("]]>").unwrap_or(r.len());
            p.raw(&r[..e]);
            rest = r.get(e + 3..).unwrap_or("");
            continue;
        }
        let b = rest.as_bytes();
        if !b.get(1).is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, b'/' | b'!' | b'?')) {
            p.words("<");
            rest = &rest[1..];
            continue;
        }
        let end = tag_end(rest);
        let inner = rest[1..end].trim_end_matches('>');
        rest = &rest[end..];
        if inner.starts_with(['!', '?']) {
            continue;
        }
        let (close, inner) = inner.strip_prefix('/').map_or((false, inner), |i| (true, i));
        let n = inner.find(|c: char| c.is_whitespace() || c == '/').unwrap_or(inner.len());
        let t = Tag { name: inner[..n].to_ascii_lowercase(), rest: &inner[n..], close, alone: inner.ends_with('/') };
        if t.close {
            p.close(&t.name);
            continue;
        }
        p.start(&t);
        if t.alone && p.open.last().is_some_and(|o| o.name == t.name) && !void(&t.name) {
            p.pop();
        }
        // What is in these is not HTML.
        if matches!(t.name.as_str(), "script" | "style") && !t.alone {
            let shut = format!("</{}", t.name);
            let low = rest.to_ascii_lowercase();
            rest = low.find(&shut).map_or("", |e| &rest[e..]);
        }
    }
    while !p.open.is_empty() {
        p.pop();
    }
    p.flush();
    while !p.tables.is_empty() {
        p.end_table();
    }
    p.out
}

/// Where the tag at the start of `s` ends. A `>` in quotes is not its end.
fn tag_end(s: &str) -> usize {
    let mut q = None;
    for (i, b) in s.bytes().enumerate() {
        match (q, b) {
            (Some(x), b) if x == b => q = None,
            (None, b'"' | b'\'') => q = Some(b),
            (None, b'>') => return i + 1,
            _ => {}
        }
    }
    // A quote that never ends takes only its own tag with it.
    s.find('>').map_or(s.len(), |i| i + 1)
}

fn void(name: &str) -> bool {
    matches!(name, "br" | "hr" | "img" | "input" | "meta" | "link" | "wbr" | "col" | "en-media" | "en-todo" | "source" | "track" | "area" | "base" | "embed")
}

fn level(open: &[Open]) -> u8 {
    let n = open.iter().filter(|o| matches!(o.does, Does::List { .. })).count();
    (n.saturating_sub(1) as u8).min(MAX_LEVEL)
}

impl Page<'_> {
    fn within(&self, f: impl Fn(Does) -> bool) -> bool {
        // A cell begins afresh: a list around the table says nothing about its words.
        self.open.iter().rev().take_while(|o| !matches!(o.does, Does::Cell { .. })).any(|o| f(o.does))
    }

    fn words(&mut self, s: &str) {
        self.raw(&entities(s));
    }

    fn raw(&mut self, s: &str) {
        if self.open.iter().any(|o| o.does == Does::Skip) || (!self.tables.is_empty() && !self.open.iter().any(|o| matches!(o.does, Does::Cell { .. }))) {
            return;
        }
        if self.open.iter().any(|o| o.does == Does::Formula) && self.open.last().is_none_or(|o| o.name != "annotation") {
            return;
        }
        if self.within(|d| d == Does::Code) {
            self.line.text.push_str(&s.replace('\u{a0}', " ").replace("\r\n", "\n"));
            return;
        }
        for c in s.chars() {
            let c = if c.is_whitespace() { ' ' } else { c };
            if c == ' ' && (self.line.text.is_empty() || self.line.text.ends_with([' ', '\n'])) || matches!(c, '\u{200b}' | '\u{feff}') {
                continue;
            }
            self.line.text.push(c);
        }
    }

    fn block(&mut self) {
        if self.within(|d| d == Does::Code) {
            if !self.line.text.is_empty() && !self.line.text.ends_with('\n') {
                self.line.text.push('\n');
            }
        } else {
            self.flush();
        }
    }

    fn start(&mut self, t: &Tag) {
        let style = t.get("style").unwrap_or_default().to_ascii_lowercase();
        let class = t.get("class").unwrap_or_default();
        let has = |c: &str| class.split_whitespace().any(|x| x == c);
        let on = |k: &str| style.split(';').any(|p| p.split_once(':').is_some_and(|(a, b)| a.trim() == k && b.trim() == "true"));
        match t.name.as_str() {
            "br" => {
                if self.within(|d| d == Does::Code) || !self.line.text.is_empty() {
                    let n = self.line.text.trim_end_matches(' ').len();
                    self.line.text.truncate(n);
                    self.line.text.push('\n');
                }
                return;
            }
            "hr" => {
                self.flush();
                self.out.push(Data::new(Kind::Rule, ""));
                self.item = None;
                return;
            }
            "en-todo" => {
                if !self.line.text.trim().is_empty() {
                    self.flush();
                }
                self.tick = Some(t.get("checked").as_deref() == Some("true"));
                return;
            }
            "input" => {
                if t.get("type").is_some_and(|x| x.eq_ignore_ascii_case("checkbox")) && self.line.text.trim().is_empty() {
                    self.tick = Some(t.get("checked").is_some_and(|c| c != "false"));
                }
                return;
            }
            "img" | "en-media" => {
                let src = t.get(if t.name == "img" { "src" } else { "hash" }).unwrap_or_default();
                let words = t.get("alt").unwrap_or_default();
                if let Some(d) = self.refs.media(&src, &words) {
                    self.held(d);
                }
                return;
            }
            // A page put inside a page is a link to it here.
            "iframe" | "embed" => {
                if let Some(src) = t.get("src").filter(|s| s.starts_with("http")) {
                    self.flush();
                    let n = src.len();
                    self.out.push(Data::new(Kind::Text, src.clone()).marked(vec![MarkRange::new(0..n, Mark::Link(src))]));
                }
                return;
            }
            n if void(n) => return,
            _ => {}
        }
        let does = match t.name.as_str() {
            "script" | "style" | "head" | "title" | "template" | "svg" | "noscript" | "colgroup" => Does::Skip,
            _ if has("katex") || t.name == "math" => Does::Formula,
            "h1" | "h2" => Does::Heading,
            "h3" | "h4" | "h5" | "h6" => Does::Subheading,
            "blockquote" | "aside" => Does::Quote,
            _ if has("callout") => Does::Quote,
            "pre" => Does::Code,
            "div" if on("--en-codeblock") || on("-en-codeblock") => Does::Code,
            "ul" | "menu" => Does::List { numbered: false, boxes: on("--en-todo") || has("to-do-list") },
            "ol" => Does::List { numbered: true, boxes: false },
            "li" => Does::Item,
            "table" => Does::Table,
            "tr" => Does::Row,
            "td" | "th" => Does::Cell { span: t.get("colspan").and_then(|n| n.parse().ok()).unwrap_or(1).clamp(1, MOST_COLS) },
            "p" | "div" | "section" | "article" | "header" | "footer" | "main" | "figure" | "figcaption" | "details" | "summary" | "dl" | "dt" | "dd"
            | "center" | "address" | "nav" | "form" | "fieldset" | "body" | "html" | "en-note" | "caption" => Does::Block,
            _ => Does::Nothing,
        };
        // What HTML lets people leave open.
        match does {
            Does::Item => self.shut(|o| o.does == Does::Item, |o| matches!(o.does, Does::List { .. })),
            Does::Cell { .. } => self.shut(|o| matches!(o.does, Does::Cell { .. }), |o| o.does == Does::Table),
            Does::Row => self.shut(|o| o.does == Does::Row, |o| o.does == Does::Table),
            Does::Nothing | Does::Skip | Does::Formula => {}
            _ => self.shut(|o| o.name == "p", |o| o.does != Does::Nothing && o.name != "p"),
        }
        if !matches!(does, Does::Nothing | Does::Skip | Does::Formula) {
            self.block();
        }
        match does {
            Does::Table => {
                self.item = None;
                self.tables.push(Table { before: std::mem::take(&mut self.out), rows: Vec::new() });
            }
            Does::Row => if let Some(t) = self.tables.last_mut() { t.rows.push(Vec::new()) },
            Does::Cell { .. } => self.out = Vec::new(),
            Does::Item => {
                self.fresh = true;
                self.item = None;
                let boxes = self.open.iter().rev().find_map(|o| if let Does::List { boxes, .. } = o.does { Some(boxes) } else { None }).unwrap_or(false);
                let ticked = on("--en-checked") || has("checked") || t.get("data-checked").as_deref() == Some("true");
                let said = style.contains("--en-checked") || t.get("data-checked").is_some();
                self.tick = (boxes || said).then_some(ticked);
            }
            _ => {}
        }
        let at = self.line.text.len();
        let mut marks: Vec<(Mark, usize)> = Vec::new();
        let mut mark = |m: Mark| if !marks.iter().any(|x| x.0 == m) { marks.push((m, at)) };
        match t.name.as_str() {
            "b" | "strong" | "summary" | "dt" => mark(Mark::Bold),
            "i" | "em" | "cite" => mark(Mark::Italic),
            "u" | "ins" => mark(Mark::Underline),
            "s" | "strike" | "del" => mark(Mark::Strike),
            "code" | "kbd" | "samp" | "tt" | "annotation" => mark(Mark::Code),
            "mark" => mark(highlight()),
            _ => {}
        }
        for part in style.split(';') {
            let Some((k, v)) = part.split_once(':') else { continue };
            let v = v.trim();
            match k.trim() {
                "font-weight" if v == "bold" || v == "bolder" || v.parse::<u32>().is_ok_and(|n| n >= 600) => mark(Mark::Bold),
                "font-style" if v.starts_with("italic") => mark(Mark::Italic),
                "text-decoration" | "text-decoration-line" => {
                    if v.contains("underline") && t.name != "a" { mark(Mark::Underline) }
                    if v.contains("line-through") { mark(Mark::Strike) }
                }
                "--en-highlight" | "-evernote-highlight" if !v.is_empty() => mark(highlight()),
                "background-color" if t.name == "span" && !matches!(v, "transparent" | "white" | "#fff" | "#ffffff" | "inherit" | "initial" | "rgb(255, 255, 255)" | "rgba(0, 0, 0, 0)") => mark(highlight()),
                _ => {}
            }
        }
        let link = t.get("href").filter(|_| t.name == "a").map(|h| (self.refs.link(&h), at));
        self.open.push(Open { name: t.name.clone(), does, marks, link });
    }

    /// Closes what is still open up to the nearest that `is`, unless something it `stops` at is nearer.
    fn shut(&mut self, is: impl Fn(&Open) -> bool, stops: impl Fn(&Open) -> bool) {
        for i in (0..self.open.len()).rev() {
            if is(&self.open[i]) {
                while self.open.len() > i {
                    self.pop();
                }
                return;
            }
            if stops(&self.open[i]) {
                return;
            }
        }
    }

    fn close(&mut self, name: &str) {
        // Nothing in a cell closes what is around the table.
        let cell = matches!(name, "table" | "tr" | "td" | "th" | "tbody" | "thead" | "tfoot");
        for i in (0..self.open.len()).rev() {
            if self.open[i].name == name {
                while self.open.len() > i {
                    self.pop();
                }
                return;
            }
            if !cell && matches!(self.open[i].does, Does::Cell { .. }) {
                return;
            }
        }
    }

    fn pop(&mut self) {
        let Some(o) = self.open.pop() else { return };
        let end = self.line.text.len();
        for (m, at) in o.marks {
            if at < end { self.line.marks.push(MarkRange::new(at..end, m)) }
        }
        if let Some((to, at)) = o.link {
            match to {
                Goes::To(url) if at < end => self.line.marks.push(MarkRange::new(at..end, Mark::Link(url))),
                Goes::File(d) => {
                    self.named += end.saturating_sub(at);
                    self.under.push(d);
                }
                _ => {}
            }
        }
        match o.does {
            Does::Code => {
                let words = std::mem::replace(&mut self.line, Data::new(Kind::Text, "")).text;
                let words = words.trim_end().trim_start_matches('\n');
                if !words.is_empty() {
                    self.out.push(Data::new(Kind::Code, words));
                }
                self.item = None;
            }
            Does::Nothing | Does::Skip | Does::Formula => {}
            does => {
                // The line is still what this element made of it.
                self.open.push(Open { name: String::new(), does, marks: Vec::new(), link: None });
                self.block();
                self.open.pop();
            }
        }
        match o.does {
            Does::Item => {
                self.item = None;
                self.tick = None;
                self.fresh = false;
            }
            Does::Cell { span } => {
                let cell = std::mem::take(&mut self.out);
                self.item = None;
                if let Some(t) = self.tables.last_mut() {
                    if t.rows.is_empty() { t.rows.push(Vec::new()) }
                    let row = t.rows.last_mut().expect("a row");
                    row.push(cell);
                    row.extend((1..span).map(|_| Vec::new()));
                }
            }
            Does::Table => self.end_table(),
            _ => {}
        }
    }

    fn end_table(&mut self) {
        let Some(t) = self.tables.pop() else { return };
        self.out = t.before;
        self.item = None;
        let mut rows = t.rows;
        rows.retain(|r| !r.is_empty());
        // One column is a way to lay out a page. What is in it goes on the page.
        if rows.iter().map(Vec::len).max().unwrap_or(0) < 2 {
            self.out.extend(rows.into_iter().flatten().flatten());
            return;
        }
        // A cell holds words. Pictures and files in it go under the table.
        let mut under = Vec::new();
        let cells = rows.into_iter().map(|r| r.into_iter().map(|c| {
            let (held, words): (Vec<Data>, Vec<Data>) = c.into_iter().partition(|d| d.kind.held());
            under.extend(held);
            crate::clip::joined(words)
        }).collect()).collect();
        self.out.extend(tables::table(cells));
        self.out.extend(under);
    }

    /// A picture or a file, on a line of its own.
    fn held(&mut self, d: Data) {
        if self.open.iter().any(|o| o.does == Does::Skip) {
            return;
        }
        let (tick, fresh) = (self.tick, self.fresh);
        let empty = self.line.text.trim().is_empty();
        self.flush();
        if empty {
            (self.tick, self.fresh) = (tick, fresh);
        }
        self.out.push(d);
        self.item = None;
    }

    /// Ends the line, and makes a block of it if there is anything on it.
    fn flush(&mut self) {
        let mut d = std::mem::replace(&mut self.line, Data::new(Kind::Text, ""));
        let (under, named) = (std::mem::take(&mut self.under), std::mem::take(&mut self.named));
        // Elements that are still open go on in the next line.
        for o in &mut self.open {
            for (m, at) in &mut o.marks {
                if *at < d.text.len() { d.marks.push(MarkRange::new(*at..d.text.len(), m.clone())) }
                *at = 0;
            }
            if let Some((to, at)) = &mut o.link {
                if let Goes::To(url) = to && *at < d.text.len() { d.marks.push(MarkRange::new(*at..d.text.len(), Mark::Link(url.clone()))) }
                *at = 0;
            }
        }
        let only_named = !under.is_empty() && d.text.trim().len() <= named;
        trim(&mut d);
        let boxed = match d.text.chars().next() {
            Some('\u{2610}') => Some(false),
            Some('\u{2611}' | '\u{2612}') => Some(true),
            _ => None,
        };
        if boxed.is_some() {
            self.tick = self.tick.or(boxed);
            cut(&mut d, '\u{2610}'.len_utf8());
            trim(&mut d);
        }
        if (!d.text.is_empty() || (self.tick.is_some() && !self.fresh)) && !only_named {
            self.put(d);
        }
        if !under.is_empty() {
            self.out.extend(under);
            self.item = None;
        }
    }

    fn put(&mut self, mut d: Data) {
        let list = self.open.iter().rev().take_while(|o| !matches!(o.does, Does::Cell { .. })).find_map(|o| if let Does::List { numbered, .. } = o.does { Some(numbered) } else { None });
        let level = level(&self.open);
        let tick = self.tick.take();
        let head = self.open.iter().rev().take_while(|o| !matches!(o.does, Does::Cell { .. })).find_map(|o| match o.does {
            Does::Heading => Some(Kind::Heading),
            Does::Subheading => Some(Kind::Subheading),
            _ => None,
        });
        // The second line of an item belongs to it.
        if list.is_some() && tick.is_none() && !self.fresh && let Some(at) = self.item && at + 1 == self.out.len() {
            self.out[at].push(&Data::new(Kind::Text, "\n"));
            self.out[at].push(&d);
            return;
        }
        d.kind = match (tick, list) {
            (Some(done), _) => Kind::Todo { level, done, plan: Plan::NONE },
            (None, Some(numbered)) if self.fresh => if numbered { Kind::Number(level) } else { Kind::Bullet(level) },
            _ => match head {
                Some(k) => k,
                None if self.within(|d| d == Does::Quote) => Kind::Quote,
                None => Kind::Text,
            },
        };
        self.item = (self.fresh && d.kind.level().is_some()).then_some(self.out.len());
        self.fresh = false;
        self.out.push(d);
    }
}

/// Drops `n` bytes from the front.
pub fn cut(d: &mut Data, n: usize) {
    d.text.drain(..n);
    for m in &mut d.marks {
        (m.start, m.end) = (m.start.saturating_sub(n), m.end.saturating_sub(n));
    }
    d.marks.retain(|m| m.start < m.end);
}

/// Drops space at both ends.
pub fn trim(d: &mut Data) {
    let end = d.text.trim_end().len();
    d.text.truncate(end);
    for m in &mut d.marks {
        m.end = m.end.min(end);
    }
    let front = d.text.len() - d.text.trim_start().len();
    cut(d, front);
}
