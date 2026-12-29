//! Rich text, as TextEdit and WordPad write it: the words, bold, italic, underlined and struck out, and nothing else.

use rune::Mark;

use super::office::{Line, Out};
use crate::bring::html;
use crate::doc::{Data, Kind, MAX_LEVEL};

/// Groups that hold something else than words.
const NOT_WORDS: &[&str] = &[
    "author", "colortbl", "comment", "expandedcolortbl", "field_inst", "fldinst", "fonttbl", "footer", "footerf", "footerl", "footerr", "footnote", "generator",
    "header", "headerf", "headerl", "headerr", "info", "listoverridetable", "listtable", "nonesttables", "nonshppict", "object", "pict", "stylesheet", "themedata", "xmlnstbl",
];

#[derive(Clone, Default)]
struct Now {
    skip: bool,
    marks: [bool; 4],
    /// Letters that say an unusual one again for old programs.
    again: usize,
}

pub fn blocks(b: &[u8]) -> Vec<Data> {
    let (mut out, mut line, mut held) = (Out::default(), Line::default(), Vec::<Now>::new());
    // Of the paragraph under way: whether it is in a table, how large a heading it is, and how deep in a list.
    let (mut cell, mut head, mut level) = (false, None::<i64>, 0_u8);
    let mut now = Now { again: 1, ..Now::default() };
    let (mut i, mut wait, mut high) = (0, 0_usize, 0_u16);
    let all = [Mark::Bold, Mark::Italic, Mark::Underline, Mark::Strike];
    let add = |now: &Now, line: &mut Line, w: &str| if !now.skip {
        let on: Vec<Mark> = all.iter().zip(now.marks).filter(|(_, on)| *on).map(|(m, _)| m.clone()).collect();
        line.add(w, &on);
    };
    while i < b.len() {
        let c = b[i];
        i += 1;
        match c {
            b'{' if held.len() < 500 => held.push(now.clone()),
            b'}' => now = held.pop().unwrap_or_default(),
            b'\r' | b'\n' => {}
            b'\\' => {
                let Some(&c) = b.get(i) else { break };
                if !c.is_ascii_alphabetic() {
                    i += 1;
                    match c {
                        b'\'' => {
                            let n = b.get(i..i + 2).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
                            i += 2;
                            if wait > 0 { wait -= 1 } else if let Some(n) = n { add(&now, &mut line, latin(n).encode_utf8(&mut [0; 4])) }
                        }
                        b'*' => now.skip = true,
                        b'~' => add(&now, &mut line, "\u{a0}"),
                        b'_' => add(&now, &mut line, "-"),
                        b'\\' | b'{' | b'}' => add(&now, &mut line, (c as char).encode_utf8(&mut [0; 4])),
                        // A Mac writes the end of a line like this.
                        b'\n' | b'\r' if !now.skip => end(&mut out, &mut line, cell, head, level),
                        _ => {}
                    }
                    continue;
                }
                let from = i;
                while b.get(i).is_some_and(u8::is_ascii_alphabetic) { i += 1 }
                let word = std::str::from_utf8(&b[from..i]).unwrap_or_default();
                let from = i;
                if b.get(i) == Some(&b'-') { i += 1 }
                while b.get(i).is_some_and(u8::is_ascii_digit) { i += 1 }
                let n: Option<i64> = std::str::from_utf8(&b[from..i]).ok().and_then(|n| n.parse().ok());
                if b.get(i) == Some(&b' ') { i += 1 }
                let on = n != Some(0);
                match word {
                    "par" | "sect" | "page" if !now.skip => end(&mut out, &mut line, cell, head, level),
                    "cell" if !now.skip => {
                        if out.depth == 0 {
                            out.depth = 1;
                            out.rows.push(Vec::new());
                        }
                        out.push(line.take(Kind::Text));
                        out.end_cell();
                    }
                    "row" if !now.skip => out.rows.push(Vec::new()),
                    "pard" => (cell, head, level) = (false, None, 0),
                    "intbl" => cell = true,
                    "outlinelevel" => head = n.filter(|n| *n < 9),
                    "ilvl" => level = n.unwrap_or(0).clamp(0, i64::from(MAX_LEVEL)) as u8,
                    "line" => add(&now, &mut line, "\n"),
                    "tab" => add(&now, &mut line, "\t"),
                    "b" => now.marks[0] = on,
                    "i" => now.marks[1] = on,
                    "ul" => now.marks[2] = on,
                    "ulnone" => now.marks[2] = false,
                    "strike" => now.marks[3] = on,
                    "plain" => now.marks = [false; 4],
                    "bullet" => add(&now, &mut line, "\u{2022}"),
                    "emdash" => add(&now, &mut line, "\u{2014}"),
                    "endash" => add(&now, &mut line, "\u{2013}"),
                    "lquote" => add(&now, &mut line, "\u{2018}"),
                    "rquote" => add(&now, &mut line, "\u{2019}"),
                    "ldblquote" => add(&now, &mut line, "\u{201c}"),
                    "rdblquote" => add(&now, &mut line, "\u{201d}"),
                    "uc" => now.again = n.unwrap_or(1).clamp(0, 8) as usize,
                    "bin" => i = i.saturating_add(n.unwrap_or(0).max(0) as usize),
                    "u" => {
                        let n = (n.unwrap_or(0) & 0xffff) as u16;
                        wait = now.again;
                        // Rare signs come as two halves.
                        if (0xd800..0xdc00).contains(&n) {
                            high = n;
                        } else {
                            let s = if (0xdc00..0xe000).contains(&n) { String::from_utf16_lossy(&[high, n]) } else { String::from_utf16_lossy(&[n]) };
                            add(&now, &mut line, &s);
                        }
                        continue;
                    }
                    w if NOT_WORDS.contains(&w) => now.skip = true,
                    _ => {}
                }
                wait = 0;
            }
            _ if wait > 0 => wait -= 1,
            _ => add(&now, &mut line, latin(c).encode_utf8(&mut [0; 4])),
        }
    }
    end(&mut out, &mut line, false, head, level);
    out.all
}

/// The end of a paragraph. Empty lines between them are what the space between blocks is for.
fn end(out: &mut Out, line: &mut Line, cell: bool, head: Option<i64>, level: u8) {
    if cell {
        return out.push(line.take(Kind::Text));
    }
    if out.depth > 0 { out.end_table() }
    let mut d = line.take(match head {
        Some(0) => Kind::Heading,
        Some(_) => Kind::Subheading,
        None => Kind::Text,
    });
    // The sign of a list is written out in front of its words.
    if d.kind == Kind::Text && let Some((sign, _)) = d.text.split_once('\t') {
        let (n, bare) = (sign.len() + 1, sign.trim());
        let kind = if matches!(bare, "\u{2022}" | "\u{b7}" | "\u{25aa}" | "\u{25e6}" | "\u{2043}" | "\u{f0b7}" | "o" | "-") { Some(Kind::Bullet(level)) }
            else { bare.strip_suffix(['.', ')']).filter(|x| !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit())).map(|_| Kind::Number(level)) };
        if let Some(k) = kind {
            html::cut(&mut d, n);
            d.kind = k;
        }
    }
    if head.is_some() { d.marks.retain(|m| m.mark != Mark::Bold) }
    if !d.text.trim().is_empty() { out.push(d) }
}

/// A letter as Windows in the west writes it.
pub fn latin(b: u8) -> char {
    const ODD: [char; 32] = [
        '\u{20ac}', '\u{81}', '\u{201a}', '\u{192}', '\u{201e}', '\u{2026}', '\u{2020}', '\u{2021}', '\u{2c6}', '\u{2030}', '\u{160}', '\u{2039}', '\u{152}', '\u{8d}', '\u{17d}', '\u{8f}',
        '\u{90}', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}', '\u{2022}', '\u{2013}', '\u{2014}', '\u{2dc}', '\u{2122}', '\u{161}', '\u{203a}', '\u{153}', '\u{9d}', '\u{17e}', '\u{178}',
    ];
    if (0x80..0xa0).contains(&b) { ODD[b as usize - 0x80] } else { b as char }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_marks_of_rich_text() {
        let s = b"{\\rtf1\\ansi{\\fonttbl{\\f0 Helvetica;}}{\\*\\generator X;}\\f0 A \\b bold\\b0  word\\'e9\\u263 ?.\\par\\par Two\\\n{\\i three} \\{x\\}{\\pict 89504e}}";
        let all = blocks(s);
        assert_eq!(all.iter().map(|d| d.text.as_str()).collect::<Vec<_>>(), ["A bold word\u{e9}\u{107}.", "Two", "three {x}"]);
        assert_eq!((all[0].marks[0].start, all[0].marks[0].end, &all[0].marks[0].mark), (2, 6, &Mark::Bold));
        assert_eq!(all[2].marks[0].mark, Mark::Italic);
    }
}
