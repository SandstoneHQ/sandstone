//! Colours for code. The language isn't known and nobody is asked for it, so this finds only what looks the same in
//! nearly all of them: comments, strings, numbers, common words and the names of functions.

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Comment,
    Text,
    Number,
    Word,
    Name,
}

/// Longer code stays in one colour, so that a letter typed in it is still drawn at once.
const MOST: usize = 60_000;

const WORDS: &[&str] = &[
    "and", "as", "async", "await", "break", "by", "case", "catch", "class", "const", "continue", "create", "def", "default", "defer",
    "delete", "do", "drop", "elif", "else", "end", "enum", "except", "export", "extends", "false", "finally", "fn", "for", "from", "func",
    "function", "go", "group", "if", "impl", "import", "in", "insert", "interface", "into", "is", "join", "lambda", "let", "limit", "loop",
    "match", "mod", "move", "mut", "new", "nil", "not", "null", "of", "on", "or", "order", "package", "pass", "private", "protected", "pub",
    "public", "raise", "range", "ref", "return", "select", "self", "set", "static", "struct", "super", "switch", "table", "then", "this",
    "throw", "trait", "true", "try", "type", "undefined", "update", "use", "values", "var", "void", "when", "where", "while", "with", "yield",
];

fn is_word(w: &str) -> bool {
    // As they are written, or all in capitals as in SQL. `None` and its friends are Python's.
    WORDS.binary_search(&w).is_ok() || matches!(w, "None" | "True" | "False" | "Self")
        || (w.len() > 1 && w.bytes().all(|b| b.is_ascii_uppercase()) && WORDS.binary_search(&w.to_ascii_lowercase().as_str()).is_ok())
}

fn in_word(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_' || c >= 0x80
}

/// The parts of `s` that have a colour of their own, in order and apart from each other.
/// The lines of a dashboard: what a line does in one colour, and what is given to it in others.
pub fn dash(s: &str) -> Vec<(Range<usize>, Part)> {
    let b = s.as_bytes();
    let (mut out, mut i, mut first) = (Vec::new(), 0, true);
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c >= 128;
    if b.len() > MOST { return out }
    while i < b.len() {
        let from = i;
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') && !(i > 0 && b[i - 1] == b':') => {
                while i < b.len() && b[i] != b'\n' { i += 1 }
                out.push((from..i, Part::Comment));
            }
            b'"' => {
                i += 1;
                while i < b.len() && b[i] != b'"' && b[i] != b'\n' { i += if b[i] == b'\\' { 2 } else { 1 } }
                i = (i + 1).min(b.len());
                out.push((from..i, Part::Text));
                first = false;
            }
            c if c.is_ascii_digit() => {
                while i < b.len() && (word(b[i]) || b[i] == b'.') { i += 1 }
                out.push((from..i, Part::Number));
                first = false;
            }
            c if word(c) => {
                while i < b.len() && word(b[i]) { i += 1 }
                let w = &s[from..i];
                if first {
                    out.push((from..i, Part::Word));
                    // The rest of it is an address, where // is no comment.
                    if matches!(w, "get" | "post" | "mcp") { while i < b.len() && b[i] != b'\n' && !(b[i] == b'}' && b[i - 1] == b' ') { i += 1 } }
                } else if b.get(i) == Some(&b'(') { out.push((from..i, Part::Name)) }
                first = false;
            }
            c => {
                if matches!(c, b'\n' | b'{' | b'}' | b';') { first = true } else if c != b' ' { first = false }
                i += 1;
            }
        }
    }
    out.retain(|r| s.is_char_boundary(r.0.start) && s.is_char_boundary(r.0.end));
    out
}

pub fn parts(s: &str) -> Vec<(Range<usize>, Part)> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    if b.len() > MOST {
        return out;
    }
    let line_end = |i: usize| b[i..].iter().position(|c| *c == b'\n').map_or(b.len(), |n| i + n);
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let before = i.checked_sub(1).map_or(b'\n', |p| b[p]);
        let next = b.get(i + 1).copied().unwrap_or(b'\n');
        let (end, part) = match c {
            // Not the `//` of an address.
            b'/' if next == b'/' && before != b':' => (line_end(i), Part::Comment),
            b'/' if next == b'*' => (s[i + 2..].find("*/").map_or(b.len(), |n| i + n + 4), Part::Comment),
            b'<' if s[i..].starts_with("<!--") => (s[i..].find("-->").map_or(b.len(), |n| i + n + 3), Part::Comment),
            // `# note`, but not `#fff`, `#include` or `#[derive]`.
            b'#' if before.is_ascii_whitespace() && matches!(next, b' ' | b'!' | b'\n' | b'#') => (line_end(i), Part::Comment),
            // `-- note`, but not `i--` or `--flag`.
            b'-' if next == b'-' && before.is_ascii_whitespace() && b.get(i + 2).is_none_or(u8::is_ascii_whitespace) => (line_end(i), Part::Comment),
            b'"' | b'\'' | b'`' => match string_end(b, i) {
                // The one in `don't` ends nothing.
                Some(e) if c != b'\'' || !in_word(before) => (e, Part::Text),
                _ => {
                    i += 1;
                    continue;
                }
            },
            _ if in_word(c) => {
                let mut e = i + b[i..].iter().position(|c| !in_word(*c)).unwrap_or(b.len() - i);
                if c.is_ascii_digit() {
                    // `1.65`, but not the `1..` of a range.
                    if b.get(e) == Some(&b'.') && b.get(e + 1).is_some_and(u8::is_ascii_digit) {
                        e += 1 + b[e + 1..].iter().position(|c| !in_word(*c)).unwrap_or(b.len() - e - 1);
                    }
                    if b.get(e) == Some(&b'%') {
                        e += 1;
                    }
                    (e, Part::Number)
                } else if is_word(&s[i..e]) && before != b'.' {
                    (e, Part::Word)
                } else if b.get(e) == Some(&b'(') || (b.get(e) == Some(&b'!') && b.get(e + 1) == Some(&b'(')) {
                    (e, Part::Name)
                } else {
                    i = e;
                    continue;
                }
            }
            _ => {
                i += 1;
                continue;
            }
        };
        out.push((i..end, part));
        i = end;
    }
    out
}

/// Where the string that opens at byte `i` ends: on the same line, except between backticks.
fn string_end(b: &[u8], i: usize) -> Option<usize> {
    let quote = b[i];
    let mut j = i + 1;
    while j < b.len() {
        match b[j] {
            b'\\' => j += 1,
            b'\n' if quote != b'`' => return None,
            c if c == quote => return Some(j + 1),
            _ => {}
        }
        j += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(s: &str) -> Vec<(&str, Part)> {
        parts(s).into_iter().map(|(r, p)| (&s[r], p)).collect()
    }

    #[test]
    fn the_words_are_in_order() {
        assert!(WORDS.windows(2).all(|w| w[0] < w[1]), "or some are never found");
    }

    #[test]
    fn common_things_in_many_languages() {
        use Part::*;
        assert_eq!(of("let n = max(1.5, 20); // most"), [("let", Word), ("max", Name), ("1.5", Number), ("20", Number), ("// most", Comment)]);
        assert_eq!(of("SELECT name FROM t -- all\nWHERE a = 'x'"), [("SELECT", Word), ("FROM", Word), ("-- all", Comment), ("WHERE", Word), ("'x'", Text)]);
        assert_eq!(of("def go():  # start\n  return None"), [("def", Word), ("go", Word), ("# start", Comment), ("return", Word), ("None", Word)]);
        assert_eq!(of("a { color: #fff; width: 50% } /* two\nlines */"), [("50%", Number), ("/* two\nlines */", Comment)]);
        assert_eq!(of("`a\nb` \"c\\\"d\""), [("`a\nb`", Text), ("\"c\\\"d\"", Text)]);
    }

    #[test]
    fn what_only_looks_like_one_is_left_alone() {
        assert_eq!(of("git push --force"), []);
        assert_eq!(of("i-- don't"), []);
        assert_eq!(of("https://example.com"), []);
        assert_eq!(of("form.select"), [], "a field, not a word of the language");
        assert_eq!(of("\u{17e}urka \u{201c}x\u{201d} \"open"), []);
        assert_eq!(of("0..10").len(), 2);
    }

    #[test]
    fn any_text_gives_parts_in_order_on_whole_letters() {
        let bits = ["\"", "'", "`", "/*", "*/", "//", "#", "\\", "\n", "\u{65e5}", "a", "1.", "(", "<!--", "-- ", " ", "\u{e9}"];
        let mut seed = 3_usize;
        for _ in 0..4000 {
            let mut s = String::new();
            for _ in 0..12 {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                s.push_str(bits[(seed >> 33) % bits.len()]);
            }
            let mut from = 0;
            for (r, _) in parts(&s) {
                assert!(r.start >= from && r.end > r.start && s.get(r.clone()).is_some(), "{s:?} {r:?}");
                from = r.end;
            }
        }
    }
}
