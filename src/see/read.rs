//! Finds out what a file is and reads it, on a thread of its own. Its bytes say more than the end of its name, but only
//! the end tells Markdown from plain words. Nothing is ever run, and nothing is fetched from the web.

use std::ops::Range;
use std::sync::Arc;

use rune::{ImageLimits, probe_raster};

use super::office::{self, MOST_COLS, MOST_ROWS, Pack, Pics, trim};
use super::pages::{Drawing, Paper};
use super::{old, pages, rtf};
use crate::bring::{Goes, Refs, html, md, pages::csv, text_of, zip};
use crate::code::{self, Part};
use crate::doc::{Data, Kind, new_id};
use crate::files::RUNS;

pub enum Shown {
    Words(Vec<Piece>, Pics),
    Sheets(Vec<Sheet>),
    Lines(Lines),
    /// A picture and its size, by the number it is kept under.
    Picture(u64, Arc<[u8]>, [f32; 2]),
    /// The first page, which is all that can be read of a file from Pages, Numbers or Keynote.
    First(u64, Arc<[u8]>, [f32; 2]),
    Paper(Box<dyn Paper>),
    Sound(Arc<[u8]>),
    Film(Arc<[u8]>),
    Packed(Vec<(String, u64)>),
}

/// A block and the number in front of it, or a row of a table.
pub enum Piece {
    Block(Data, usize),
    Row(Vec<Data>, bool),
}

impl Piece {
    pub fn kind(&self) -> Kind {
        match self {
            Piece::Block(d, _) => d.kind,
            Piece::Row(r, _) => r.first().map_or(Kind::Text, |d| d.kind),
        }
    }
}

#[derive(Default)]
pub struct Sheet {
    pub name: String,
    pub rows: Vec<Vec<String>>,
    /// There was more than anybody reads.
    pub more: bool,
}

pub struct Lines {
    pub text: String,
    /// Each line. A very long one is several.
    pub at: Vec<Range<usize>>,
    pub parts: Vec<(Range<usize>, Part)>,
    /// Code has numbers in front of its lines, for those that begin one.
    pub numbers: Option<Vec<u32>>,
}

/// Why a file isn't shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Not {
    Kind,
    Runs,
    Locked,
    Damaged,
    Large,
}

impl Not {
    pub fn says(self) -> &'static str {
        match self {
            Not::Kind => "This kind of file can\u{2019}t be shown here",
            Not::Runs => "This is a program. Sandstone never runs one from a note",
            Not::Locked => "This file has a password",
            Not::Damaged => "This file is damaged",
            Not::Large => "This file is too large to show here",
        }
    }
}

const FILM: &[&str] = &["avi", "m4v", "mkv", "mov", "mp4", "webm"];
const SOUND: &[&str] = &["aac", "aif", "aiff", "caf", "flac", "m4a", "mp3", "oga", "ogg", "opus", "wav"];
/// Words, not code, even when there is a `#` in them.
const PLAIN: &[&str] = &["", "ics", "log", "srt", "text", "txt", "vcf", "vtt"];
const MOST_TEXT: usize = 40 << 20;
/// A longer line is cut, so that one line of a megabyte can be drawn a part at a time.
const LONG: usize = 1200;

impl Shown {
    pub fn words(all: Vec<Data>, pics: Pics) -> Shown {
        let mut out: Vec<Piece> = Vec::with_capacity(all.len());
        let mut at = [0_usize; 8];
        for d in all {
            if let Kind::Cell(c) = d.kind {
                match out.last_mut() {
                    Some(Piece::Row(r, _)) if c.col > 0 => r.push(d),
                    _ => out.push(Piece::Row(vec![d], c.head)),
                }
                continue;
            }
            let level = d.kind.level().map(|l| usize::from(l).min(7));
            // A list in a list begins again at one, and so does one after other words.
            at[level.map_or(0, |l| l + 1)..].fill(0);
            let n = match (d.kind, level) {
                (Kind::Number(_), Some(l)) => {
                    at[l] += 1;
                    at[l]
                }
                (_, Some(l)) => {
                    at[l] = 0;
                    0
                }
                _ => 0,
            };
            out.push(Piece::Block(d, n));
        }
        Shown::Words(out, pics)
    }
}

impl Sheet {
    pub fn push(&mut self, mut row: Vec<String>) {
        if self.rows.len() >= MOST_ROWS {
            self.more = true;
            return;
        }
        if row.len() > MOST_COLS {
            self.more = true;
            row.truncate(MOST_COLS);
        }
        self.rows.push(row);
    }

    /// Without the empty rows at its end.
    pub fn tidy(mut self) -> Sheet {
        while self.rows.last().is_some_and(Vec::is_empty) { self.rows.pop(); }
        self
    }
}

/// A file on its own has nothing around it: its pictures are elsewhere, and only addresses on the web lead anywhere.
pub struct Plain;

impl Refs for Plain {
    fn media(&mut self, _: &str, words: &str) -> Option<Data> {
        (!words.trim().is_empty()).then(|| Data::new(Kind::Text, words.trim()))
    }

    fn link(&mut self, to: &str) -> Goes {
        if ["http://", "https://", "mailto:"].iter().any(|s| to.starts_with(s)) { Goes::To(to.to_owned()) } else { Goes::Nowhere }
    }
}

pub fn read(end: &str, bytes: Arc<[u8]>) -> Result<Shown, Not> {
    let end = end.to_ascii_lowercase();
    let is = |all: &[&str]| all.contains(&end.as_str());
    if bytes.get(..1024.min(bytes.len())).is_some_and(|b| b.windows(5).any(|w| w == b"%PDF-")) && !is(PLAIN) {
        return pages::open(bytes).map(Shown::Paper);
    }
    if is(FILM) {
        return Ok(Shown::Film(bytes));
    }
    if is(SOUND) {
        return Ok(Shown::Sound(bytes));
    }
    if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") {
        let all = zip::within(bytes).map_err(|_| Not::Damaged)?;
        // An .apk or .jar is an archive too, and looking into one is harmless.
        let names = all.iter().map(|e| (e.name.clone(), e.size)).collect();
        return Ok(office::read(&Pack::new(all)).unwrap_or(Shown::Packed(names)));
    }
    if bytes.starts_with(&[0xd0, 0xcf, 0x11, 0xe0]) {
        return old::read(&bytes);
    }
    if bytes.starts_with(b"{\\rtf") {
        return Ok(Shown::words(rtf::blocks(&bytes), Pics::new()));
    }
    if let Ok(i) = probe_raster(&bytes, ImageLimits::new()) {
        return Ok(Shown::Picture(new_id(), bytes, i.upright_size.unwrap_or(i.encoded_size).map(|x| x as f32)));
    }
    if end == "svg" && is_text(&bytes) {
        let d = Drawing(bytes);
        return if d.draw(0, 64).is_some() { Ok(Shown::Paper(Box::new(d))) } else { Err(Not::Damaged) };
    }
    if !is_text(&bytes) {
        return Err(if is(RUNS) { Not::Runs } else { Not::Kind });
    }
    if bytes.len() > MOST_TEXT {
        return Err(Not::Large);
    }
    let text = text_of(bytes.to_vec());
    drop(bytes);
    Ok(match end.as_str() {
        "md" | "markdown" | "mdown" => Shown::words(planned(md::blocks(md::front(&text).1, &mut Plain)), Pics::new()),
        "html" | "htm" | "xhtml" => Shown::words(html::blocks(&text, &mut Plain), Pics::new()),
        "csv" | "tsv" | "tab" => Shown::Sheets(vec![table(&text, &end)]),
        _ => Shown::Lines(lines(text, !is(PLAIN))),
    })
}

/// Words have no zeros in them, unless each letter takes two bytes and says so at the beginning.
fn is_text(b: &[u8]) -> bool {
    b.starts_with(&[0xff, 0xfe]) || b.starts_with(&[0xfe, 0xff]) || {
        let some = &b[..b.len().min(8192)];
        let odd = some.iter().filter(|c| **c < 9 || (14..27).contains(*c)).count();
        !some.contains(&0) && odd * 100 <= some.len()
    }
}

fn table(s: &str, end: &str) -> Sheet {
    // Where a comma is part of a number, the cells are apart by semicolons.
    let first = s.lines().next().unwrap_or_default();
    let count = |c: char| first.matches(c).count();
    let by = if end != "csv" { '\t' } else if count(';') > count(',') { ';' } else if count('\t') > count(',') { '\t' } else { ',' };
    let mut out = Sheet::default();
    for mut r in csv(s, by) {
        trim(&mut r);
        out.push(r);
    }
    out.tidy()
}

fn lines(text: String, code: bool) -> Lines {
    let parts = if code { code::parts(&text) } else { Vec::new() };
    let (mut at, mut numbers, mut from) = (Vec::new(), Vec::new(), 0);
    for (n, l) in text.split_inclusive('\n').enumerate() {
        let end = from + l.trim_end_matches(['\n', '\r']).len();
        let (mut i, mut first) = (from, true);
        loop {
            let mut to = end;
            if end - i > LONG {
                to = i + LONG;
                while !text.is_char_boundary(to) { to -= 1 }
                // Between words, if there is a gap close by.
                if let Some(gap) = text[i + LONG / 2..to].rfind(' ').filter(|_| !code) { to = i + LONG / 2 + gap + 1 }
            }
            at.push(i..to);
            numbers.push(if first { n as u32 + 1 } else { 0 });
            (i, first) = (to, false);
            if to >= end {
                break;
            }
        }
        from += l.len();
    }
    Lines { text, at, parts, numbers: code.then_some(numbers) }
}

/// A page that is only looked at says in words when its tasks are.
fn planned(mut all: Vec<Data>) -> Vec<Data> {
    for d in &mut all {
        if let Kind::Todo { done, plan, .. } = d.kind && let Some(w) = plan.said(done) { d.text.push_str(&format!(" ({w})")) }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lines_are_cut_and_nothing_is_lost() {
        let long = "\u{e9}t\u{e9} ".repeat(900);
        for code in [true, false] {
            let l = lines(format!("one\r\n\n{long}\nlast"), code);
            assert!(l.at.iter().all(|r| r.len() <= LONG));
            assert_eq!(l.at.iter().map(|r| &l.text[r.clone()]).collect::<String>(), format!("one{long}last"));
        }
        assert_eq!(lines("a\nb".into(), true).numbers, Some(vec![1, 2]));
    }

    #[test]
    fn the_sign_between_cells_is_found() {
        let of = |s, e| table(s, e).rows;
        assert_eq!(of("a;b\n1,5;2\n", "csv"), [["a", "b"], ["1,5", "2"]]);
        assert_eq!(of("a,b;c\n\"x,y\",2\n", "csv"), [["a", "b;c"], ["x,y", "2"]]);
        assert_eq!(of("a\tb\n", "tsv"), [["a", "b"]]);
    }

    #[test]
    fn numbers_in_front_of_a_list() {
        let d = |k| Data::new(k, "x");
        let Shown::Words(all, _) = Shown::words(vec![d(Kind::Number(0)), d(Kind::Number(1)), d(Kind::Number(1)), d(Kind::Number(0)), d(Kind::Number(1)), d(Kind::Text), d(Kind::Number(0))], Pics::new()) else { panic!() };
        assert_eq!(all.iter().map(|p| if let Piece::Block(_, n) = p { *n } else { 9 }).collect::<Vec<_>>(), [1, 1, 2, 2, 1, 0, 1]);
    }

    #[test]
    fn anything_at_all_is_read_or_refused() {
        // The beginnings of what is known, and then nonsense.
        let heads: [&[u8]; 7] = [b"%PDF-1.4", b"PK\x03\x04", &[0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1], b"{\\rtf1", b"\x89PNG\r\n", b"<svg ", b""];
        let mut seed = 11_u64;
        for i in 0..1400 {
            let mut b = heads[i % heads.len()].to_vec();
            b.extend((0..600).map(|_| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (seed >> 40) as u8
            }));
            for end in ["", "svg", "md", "csv", "doc"] { drop(read(end, b.clone().into())); }
        }
    }
}
