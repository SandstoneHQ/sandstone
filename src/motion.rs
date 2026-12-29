//! Moving by words, lines and sentences, and finding what is inside quotes or a paragraph: where Vim goes.
//!
//! A line is what ends with Return: a paragraph, a heading, an item, a cell, or one line of code. Long ones are
//! wrapped on the screen and still count as one.

use std::ops::Range;

use unicode_segmentation::UnicodeSegmentation;

use crate::doc::{Doc, Kind};
use crate::words;

/// A block and a byte in its words.
pub type Spot = (usize, usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    pub block: usize,
    pub from: usize,
    pub to: usize,
}

impl Line {
    pub fn is_empty(self) -> bool {
        self.from == self.to
    }
}

/// Every line the cursor can be on. The three dots are not one of them.
pub fn lines(doc: &Doc) -> Vec<Line> {
    let mut out = Vec::with_capacity(doc.len());
    for (block, b) in doc.blocks().iter().enumerate().filter(|(_, b)| b.kind != Kind::Rule) {
        let mut from = 0;
        for l in b.edit.text.split('\n') {
            out.push(Line { block, from, to: from + l.len() });
            from += l.len() + 1;
        }
    }
    out
}

pub fn line_of(all: &[Line], at: Spot) -> usize {
    all.partition_point(|l| (l.block, l.from) <= at).saturating_sub(1)
}

pub fn text(doc: &Doc, block: usize) -> &str {
    &doc.blocks()[block].edit.text
}

fn words_of(doc: &Doc, l: Line) -> &str {
    &text(doc, l.block)[l.from..l.to]
}

/// The start of the letter after the one at `at`. Letters made of several characters count as one.
pub fn after(s: &str, at: usize) -> usize {
    s.get(at..).and_then(|r| r.graphemes(true).next()).map_or(s.len(), |g| at + g.len())
}

pub fn before(s: &str, at: usize) -> usize {
    s.get(..at).and_then(|r| r.graphemes(true).next_back()).map_or(0, |g| at - g.len())
}

/// The line around byte `at` of `s`.
pub fn around(s: &str, at: usize) -> Range<usize> {
    let at = at.min(s.len());
    s[..at].rfind('\n').map_or(0, |i| i + 1)..s[at..].find('\n').map_or(s.len(), |i| at + i)
}

/// On a letter, because past the last one there is nothing for the cursor to be on.
pub fn on_letter(s: &str, at: usize) -> usize {
    let l = around(s, at);
    if at >= l.end && !l.is_empty() { before(s, l.end) } else { at.min(s.len()) }
}

pub fn first_word(s: &str, l: Range<usize>) -> usize {
    let words = &s[l.clone()];
    l.start + words.find(|c: char| !c.is_whitespace()).unwrap_or(0)
}

fn kind(c: char, big: bool) -> u8 {
    if c.is_whitespace() { 0 } else if big || c.is_alphanumeric() || c == '_' { 1 } else { 2 }
}

/// Runs of the same kind of letter in `s`: words, signs and the spaces between.
fn runs(s: &str, big: bool) -> Vec<(Range<usize>, u8)> {
    let mut out: Vec<(Range<usize>, u8)> = Vec::new();
    for (i, c) in s.char_indices() {
        let k = kind(c, big);
        // An accent of its own belongs to the letter before it.
        let k = out.last().filter(|_| ('\u{300}'..='\u{36f}').contains(&c) || c == '\u{200d}' || c == '\u{fe0f}').map_or(k, |l| l.1);
        match out.last_mut().filter(|l| l.1 == k) {
            Some(l) => l.0.end = i + c.len_utf8(),
            None => out.push((i..i + c.len_utf8(), k)),
        }
    }
    out
}

/// Where sentences begin in `s`.
fn sentences(s: &str) -> Vec<usize> {
    let mut out = vec![s.len() - s.trim_start().len()];
    let mut ended = false;
    let mut spaced = false;
    for (i, c) in s.char_indices() {
        if c.is_whitespace() {
            spaced = ended;
        } else if spaced {
            out.push(i);
            (ended, spaced) = (false, false);
        }
        if matches!(c, '.' | '!' | '?' | '\u{2026}') {
            ended = true;
        } else if !c.is_whitespace() && !matches!(c, ')' | ']' | '"' | '\'' | '\u{201d}' | '\u{2019}') {
            ended = false;
        }
    }
    out
}

/// Where a move goes, and what an operator takes on the way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct To {
    pub at: Spot,
    /// The letter it goes to is taken too.
    pub with: bool,
    /// Whole lines are taken.
    pub lines: bool,
}

/// A move: its key, the letter given with it, and the words to look for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Move {
    pub key: String,
    pub letter: Option<char>,
    pub words: String,
}

pub struct Asked<'a> {
    pub m: &'a Move,
    pub n: usize,
    /// A number was typed.
    pub counted: bool,
    /// An operator waits for it.
    pub op: bool,
    /// The column that going up and down keeps to, in letters.
    pub col: usize,
}

const PAIRS: [(char, char); 6] = [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>'), ('\u{201c}', '\u{201d}'), ('\u{ab}', '\u{bb}')];

/// The column of a place in its line, in letters.
pub fn column(doc: &Doc, at: Spot) -> usize {
    let s = text(doc, at.0);
    s[around(s, at.1).start..at.1.min(s.len())].graphemes(true).count()
}

pub fn at_column(doc: &Doc, l: Line, col: usize) -> Spot {
    let s = text(doc, l.block);
    let at = words_of(doc, l).grapheme_indices(true).nth(col).map_or(l.to, |(i, _)| l.from + i);
    (l.block, on_letter(s, at))
}

/// The line below or above, which in a table is the one in the same column.
fn next_line(doc: &Doc, all: &[Line], i: usize, down: bool) -> Option<usize> {
    let l = all[i];
    let near = if down { i + 1 } else { i.checked_sub(1)? };
    let next = all.get(near)?;
    if next.block == l.block {
        return Some(near);
    }
    let first = |b: usize| all.iter().position(|x| x.block == b);
    let last = |b: usize| all.iter().rposition(|x| x.block == b);
    if let Some(t) = doc.table(l.block) {
        let (r, _) = t.place(l.block);
        return if down {
            if r + 1 < t.rows { first(l.block + t.cols) } else { last(t.end() - 1).map(|x| x + 1).filter(|x| *x < all.len()) }
        } else if r > 0 {
            last(l.block - t.cols)
        } else {
            first(t.at)?.checked_sub(1)
        };
    }
    match doc.table(next.block) {
        // From below into the first cell of the last row.
        Some(t) if !down => first(t.end() - t.cols),
        _ => Some(near),
    }
}

/// Every place `want` is in the note, in order.
fn found(doc: &Doc, want: &str) -> Vec<(Spot, usize)> {
    let want = words::fold(want);
    if want.is_empty() {
        return Vec::new();
    }
    doc.blocks().iter().enumerate().flat_map(|(b, x)| words::inside(&x.edit.text, &want).into_iter().map(move |r| ((b, r.start), r.end))).collect()
}

/// The sign that goes with the one at or after `at`.
fn pair(s: &str, at: usize) -> Option<usize> {
    let l = around(s, at);
    let (from, c) = s[at..l.end].char_indices().map(|(i, c)| (at + i, c)).find(|(_, c)| PAIRS.iter().any(|p| p.0 == *c || p.1 == *c))?;
    let p = PAIRS.iter().find(|p| p.0 == c || p.1 == c)?;
    let mut deep = 0;
    let mut step = |x: char, near: char, far: char| {
        if x == near { deep += 1 } else if x == far { deep -= 1 }
        deep == 0
    };
    if c == p.0 {
        s[from..].char_indices().find(|(_, x)| step(*x, p.0, p.1)).map(|(i, _)| from + i)
    } else {
        s[..from + c.len_utf8()].char_indices().rev().find(|(_, x)| step(*x, p.1, p.0)).map(|(i, _)| i)
    }
}

/// `None` when there is nowhere to go.
pub fn go(doc: &Doc, all: &[Line], from: Spot, a: &Asked) -> Option<To> {
    let i = line_of(all, from);
    let l = all[i];
    let (b, at) = from;
    let s = text(doc, b);
    let n = a.n.max(1);
    let to = |at: Spot| Some(To { at, with: false, lines: false });
    let with = |at: Spot| Some(To { at, with: true, lines: false });
    let whole = |at: Spot| Some(To { at, with: false, lines: true });
    let start = |x: usize| (all[x].block, first_word(text(doc, all[x].block), all[x].from..all[x].to));
    let key = a.m.key.as_str();
    match key {
        "h" | "<left>" | "<bs>" => {
            let mut x = at;
            for _ in 0..n {
                if x > l.from { x = before(s, x) }
            }
            (x != at).then_some(()).and(to((b, x)))
        }
        "l" | "<right>" | " " => {
            let mut x = at;
            for _ in 0..n {
                if x < l.to { x = after(s, x) }
            }
            if !a.op { x = on_letter(s, x) }
            (x != at).then_some(()).and(to((b, x)))
        }
        "0" | "<home>" => to((b, l.from)),
        "^" => to((b, first_word(s, l.from..l.to))),
        "_" => whole(start((i + n - 1).min(all.len() - 1))),
        "$" | "<end>" => {
            let x = all[(i + n - 1).min(all.len() - 1)];
            if x.is_empty() { to((x.block, x.from)) } else { with((x.block, before(text(doc, x.block), x.to))) }
        }
        "g_" => with((b, l.from + before(words_of(doc, l), words_of(doc, l).trim_end().len()))),
        "|" => to(at_column(doc, l, n - 1)),
        "j" | "k" | "<down>" | "<up>" | "+" | "-" | "<cr>" => {
            let down = matches!(key, "j" | "<down>" | "+" | "<cr>");
            let mut x = i;
            for _ in 0..n {
                x = match next_line(doc, all, x, down) {
                    Some(x) => x,
                    None if x == i => return None,
                    None => break,
                };
            }
            whole(if matches!(key, "+" | "-" | "<cr>") { start(x) } else { at_column(doc, all[x], a.col) })
        }
        "G" | "gg" => whole(start(match (a.counted, key) {
            (true, _) => n.min(all.len()) - 1,
            (_, "G") => all.len() - 1,
            _ => 0,
        })),
        "}" | "{" => {
            let mut x = b;
            for _ in 0..n {
                let near = |y: &Line| if key == "}" { y.block > x } else { y.block < x };
                let next = if key == "}" { all.iter().find(|y| near(y)) } else { all.iter().rev().find(|y| near(y)) };
                match next {
                    Some(y) => x = y.block,
                    None if key == "}" => return if at < s.len() { with((b, before(s, s.len()))) } else { None },
                    None => break,
                }
            }
            (x != b || at > 0).then_some(()).and(to((x, 0)))
        }
        "w" | "W" => {
            let mut p = from;
            for left in (0..n).rev() {
                let x = line_of(all, p);
                let l = all[x];
                let next = runs(words_of(doc, l), key == "W").into_iter().find(|(r, k)| *k > 0 && l.from + r.start > p.1);
                p = match next {
                    Some((r, _)) => (l.block, l.from + r.start),
                    // An operator stops where the line does.
                    None if a.op && left == 0 => (l.block, l.to),
                    None if x + 1 < all.len() => start(x + 1),
                    None => (l.block, if a.op { l.to } else { on_letter(text(doc, l.block), l.to) }),
                };
            }
            (p != from).then_some(()).and(to(p))
        }
        "e" | "E" => {
            let mut p = from;
            for _ in 0..n {
                let mut x = line_of(all, p);
                let mut past = p.1;
                p = loop {
                    let l = all[x];
                    let s = text(doc, l.block);
                    let end = runs(words_of(doc, l), key == "E").into_iter().filter(|r| r.1 > 0).map(|(r, _)| before(s, l.from + r.end)).find(|e| *e > past || past == usize::MAX);
                    match end {
                        Some(e) => break (l.block, e),
                        None if x + 1 < all.len() => (x, past) = (x + 1, usize::MAX),
                        None => break (l.block, on_letter(s, l.to)),
                    }
                };
            }
            (p != from || a.op).then_some(()).and(with(p))
        }
        "b" | "B" | "ge" | "gE" => {
            let end = key.starts_with('g');
            let mut p = from;
            for _ in 0..n {
                let mut x = line_of(all, p);
                let mut until = p.1;
                p = loop {
                    let l = all[x];
                    let s = text(doc, l.block);
                    let near = runs(words_of(doc, l), matches!(key, "B" | "gE")).into_iter().rev().filter(|r| r.1 > 0)
                        .map(|(r, _)| if end { before(s, l.from + r.end) } else { l.from + r.start }).find(|w| *w < until);
                    match near {
                        Some(w) => break (l.block, w),
                        None if x > 0 => (x, until) = (x - 1, usize::MAX),
                        None => break (l.block, l.from),
                    }
                };
            }
            (p != from).then_some(()).and(Some(To { at: p, with: end, lines: false }))
        }
        ")" => {
            let mut p = from;
            for _ in 0..n {
                let x = line_of(all, p);
                let l = all[x];
                let next = sentences(words_of(doc, l)).into_iter().map(|q| l.from + q).find(|q| *q > p.1 && *q < l.to);
                p = match next {
                    Some(q) => (l.block, q),
                    None if a.op => (l.block, l.to),
                    None if x + 1 < all.len() => start(x + 1),
                    None => (l.block, on_letter(text(doc, l.block), l.to)),
                };
            }
            (p != from).then_some(()).and(to(p))
        }
        "(" => {
            let mut p = from;
            for _ in 0..n {
                let mut x = line_of(all, p);
                let mut until = p.1;
                p = loop {
                    let l = all[x];
                    match sentences(words_of(doc, l)).into_iter().rev().map(|q| l.from + q).find(|q| *q < until) {
                        Some(q) => break (l.block, q),
                        None if x > 0 => (x, until) = (x - 1, usize::MAX),
                        None => break (l.block, l.from),
                    }
                };
            }
            (p != from).then_some(()).and(to(p))
        }
        "f" | "t" | "F" | "T" => {
            let c = a.m.letter?;
            let same = |x: &(usize, char)| x.1 == c;
            let up = matches!(key, "f" | "t");
            let hit = if up {
                let first = after(s, at);
                s.get(first..l.to)?.char_indices().filter(same).nth(n - 1).map(|(i, _)| first + i)
            } else {
                s[l.from..at].char_indices().rev().filter(same).nth(n - 1).map(|(i, _)| l.from + i)
            }?;
            Some(To { at: (b, match key { "t" => before(s, hit), "T" => after(s, hit), _ => hit }), with: up, lines: false })
        }
        "%" => with((b, pair(s, at)?)),
        "/" | "?" => {
            let all = found(doc, &a.m.words);
            let first = if key == "/" {
                all.iter().position(|h| h.0 > from).unwrap_or(0)
            } else {
                all.iter().rposition(|h| h.0 < from).unwrap_or(all.len().checked_sub(1)?)
            };
            let len = all.len();
            let i = if key == "/" { first + n - 1 } else { first + len * n - (n - 1) };
            to(all.get(i.checked_rem(len)?)?.0)
        }
        _ => None,
    }
}

/// What `iw`, `a"`, `ip` and the like stand for: from, up to, and whether that is whole lines.
pub fn part(doc: &Doc, all: bool, what: char, at: Spot) -> Option<(Spot, Spot, bool)> {
    let (b, at) = at;
    let s = text(doc, b);
    let l = around(s, at);
    let give = |r: Range<usize>| Some(((b, r.start), (b, r.end), false));
    match what {
        'p' => Some(((b, 0), (b, s.len()), true)),
        'w' | 'W' => {
            let r = runs(&s[l.clone()], what == 'W');
            let i = r.iter().position(|(r, _)| r.contains(&(at - l.start)))?;
            let (mut from, mut to) = (r[i].0.start, r[i].0.end);
            if all {
                // With the space after it, or else the one before.
                match r.get(i + 1) {
                    Some(next) if (next.1 == 0) != (r[i].1 == 0) => to = next.0.end,
                    _ if i > 0 && r[i - 1].1 == 0 => from = r[i - 1].0.start,
                    _ => {}
                }
            }
            give(l.start + from..l.start + to)
        }
        's' => {
            let line = &s[l.clone()];
            let starts = sentences(line);
            let i = starts.partition_point(|x| *x <= at - l.start).saturating_sub(1);
            let (from, end) = (starts[i], starts.get(i + 1).copied().unwrap_or(line.len()));
            let to = from + line[from..end].trim_end().len();
            if !all {
                return give(l.start + from..l.start + to);
            }
            let from = if end == to { line[..from].trim_end().len() } else { from };
            give(l.start + from..l.start + end)
        }
        '"' | '\'' | '`' => {
            let line = &s[l.clone()];
            let here = at - l.start;
            let signs: Vec<usize> = line.match_indices(what).map(|x| x.0).collect();
            let pair = signs.chunks_exact(2).map(|p| (p[0], p[1])).find(|p| here <= p.1);
            let Some((from, to)) = pair else {
                // Quotes as they are printed.
                return match what {
                    '"' => part(doc, all, '\u{201c}', (b, at)),
                    '\'' => part(doc, all, '\u{2018}', (b, at)),
                    _ => None,
                };
            };
            give(if all { l.start + from..l.start + to + 1 } else { l.start + from + 1..l.start + to })
        }
        '\u{2018}' | '\u{2019}' => around_pair(s, at, '\u{2018}', '\u{2019}', all).and_then(give),
        '\u{201c}' | '\u{201d}' => around_pair(s, at, '\u{201c}', '\u{201d}', all).and_then(give),
        '(' | ')' | 'b' => around_pair(s, at, '(', ')', all).and_then(give),
        '[' | ']' => around_pair(s, at, '[', ']', all).and_then(give),
        '{' | '}' | 'B' => around_pair(s, at, '{', '}', all).and_then(give),
        '<' | '>' => around_pair(s, at, '<', '>', all).and_then(give),
        _ => None,
    }
}

fn around_pair(s: &str, at: usize, open: char, close: char, all: bool) -> Option<Range<usize>> {
    let mut deep = 0;
    let here = s[at..].chars().next();
    let inside = if here == Some(open) { Some(at) } else {
        s[..at].char_indices().rev().find(|(_, c)| {
            if *c == close { deep += 1 } else if *c == open { deep -= 1 }
            deep < 0
        }).map(|x| x.0)
    };
    // Outside of any, the next one on the line will do.
    let from = inside.or_else(|| s[at..around(s, at).end].find(open).map(|i| at + i))?;
    deep = 0;
    let to = s[from..].char_indices().find(|(_, c)| {
        if *c == open { deep += 1 } else if *c == close { deep -= 1 }
        deep == 0
    }).map(|x| from + x.0)?;
    Some(if all { from..to + close.len_utf8() } else { from + open.len_utf8()..to })
}
