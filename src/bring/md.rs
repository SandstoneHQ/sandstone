//! Notes from Markdown files, as Obsidian, Notion, Apple Notes and people write them.
//!
//! A line that is pasted is read by `clip.rs`. This one reads whole files: lists in lists, words with several
//! marks, pictures, links to other notes, and the lines at the top that say when a note was made.

use rune::{Mark, MarkRange};

use super::{Goes, Refs, html};
use crate::plan::Plan;
use crate::doc::{Data, Kind, MAX_LEVEL, highlight};
use crate::tables;

/// What is between two `---` at the top of a file: names, and one or more values for each.
pub type Front = Vec<(String, Vec<String>)>;

pub fn front(text: &str) -> (Front, &str) {
    let text = text.trim_start_matches('\u{feff}');
    let Some(rest) = text.strip_prefix("---\n").or_else(|| text.strip_prefix("---\r\n")) else { return (Vec::new(), text) };
    let mut at = 0;
    let mut end = None;
    for l in rest.split_inclusive('\n') {
        if matches!(l.trim_end(), "---" | "...") {
            end = Some((at, at + l.len()));
            break;
        }
        at += l.len();
    }
    let Some((a, b)) = end else { return (Vec::new(), text) };
    let mut out: Front = Vec::new();
    let bare = |s: &str| {
        let s = s.trim();
        let s = s.strip_prefix('"').and_then(|s| s.strip_suffix('"')).or_else(|| s.strip_prefix('\'').and_then(|s| s.strip_suffix('\''))).unwrap_or(s);
        s.replace("\\\"", "\"").replace("\\\\", "\\")
    };
    for l in rest[..a].lines() {
        if let Some(v) = l.trim_start().strip_prefix("- ") {
            if let Some(last) = out.last_mut() { last.1.push(bare(v)) }
            continue;
        }
        let Some((k, v)) = l.split_once(':').filter(|(k, _)| !k.starts_with([' ', '\t', '#']) && !k.is_empty()) else { continue };
        let v = v.trim();
        let all = match v.strip_prefix('[').and_then(|v| v.strip_suffix(']')) {
            Some(list) if !v.starts_with("[[") => list.split(',').map(bare).filter(|v| !v.is_empty()).collect(),
            _ if v.is_empty() => Vec::new(),
            _ => vec![bare(v)],
        };
        out.push((k.trim().to_lowercase(), all));
    }
    (out, &rest[b..])
}

fn indent(l: &str) -> usize {
    l.chars().take_while(|c| matches!(c, ' ' | '\t')).fold(0, |n, c| if c == '\t' { n + 4 - n % 4 } else { n + 1 })
}

/// The line without its first `n` columns of space.
fn dedent(l: &str, n: usize) -> &str {
    let mut at = 0;
    for (i, c) in l.char_indices() {
        if at >= n || !matches!(c, ' ' | '\t') {
            return &l[i..];
        }
        at += if c == '\t' { 4 - at % 4 } else { 1 };
    }
    ""
}

/// The sign that starts an item, how wide it is, and what the item is.
fn item(body: &str) -> Option<(usize, Kind)> {
    let bullet = ["- ", "* ", "+ ", "-\t", "*\t"].iter().any(|p| body.starts_with(p));
    let (n, kind) = if bullet {
        (2, Kind::Bullet(0))
    } else if matches!(body, "-" | "*" | "+") {
        (1, Kind::Bullet(0))
    } else {
        let d = body.bytes().take_while(u8::is_ascii_digit).count();
        let sign = body[d..].starts_with(". ") || body[d..].starts_with(") ");
        if !(1..=9).contains(&d) || !sign { return None }
        (d + 2, Kind::Number(0))
    };
    let rest = body[n..].trim_start();
    for (p, done) in [("[ ]", false), ("[x]", true), ("[X]", true), ("[-]", true), ("[/]", false)] {
        if let Some(r) = rest.strip_prefix(p).filter(|r| r.is_empty() || r.starts_with([' ', '\t'])) {
            return Some((body.len() - r.trim_start().len(), Kind::Todo { level: 0, done, plan: Plan::NONE }));
        }
    }
    Some((n, kind))
}

fn rule(l: &str) -> bool {
    let s: String = l.chars().filter(|c| !c.is_whitespace()).collect();
    s.len() >= 3 && ["-", "*", "_"].iter().any(|c| s.chars().all(|x| x.to_string() == **c))
}

fn fence(l: &str) -> Option<(&str, usize)> {
    let c = if l.starts_with("```") { "`" } else if l.starts_with("~~~") { "~" } else { return None };
    let n = l.len() - l.trim_start_matches(c).len();
    (!(c == "`" && l[n..].contains('`'))).then_some((c, n))
}

fn heading(l: &str) -> Option<(usize, &str)> {
    let n = l.bytes().take_while(|b| *b == b'#').count();
    let rest = &l[n..];
    ((1..=6).contains(&n) && (rest.is_empty() || rest.starts_with([' ', '\t']))).then(|| {
        let t = rest.trim();
        let cut = t.trim_end_matches('#');
        (n, if cut.is_empty() || cut.ends_with(' ') { cut.trim_end() } else { t })
    })
}

/// The cells of `| a | b |`, also without the outer lines.
fn cells(l: &str) -> Vec<String> {
    let l = l.trim();
    let l = l.strip_prefix('|').unwrap_or(l);
    let l = l.strip_suffix('|').filter(|l| !l.ends_with('\\')).unwrap_or(l);
    let (mut out, mut one, mut code, mut wiki, mut it) = (Vec::new(), String::new(), false, 0, l.chars().peekable());
    while let Some(c) = it.next() {
        match c {
            '\\' if it.peek() == Some(&'|') => one.push(it.next().unwrap_or('|')),
            '`' => { code = !code; one.push(c) }
            '[' | ']' => { wiki = if c == '[' { wiki + 1 } else { 0 }; one.push(c) }
            // The line in `[[note|name]]` ends no cell.
            '|' if code || wiki >= 2 => one.push(c),
            '|' => out.push(std::mem::take(&mut one)),
            c => one.push(c),
        }
    }
    out.push(one);
    out.iter().map(|c| c.trim().to_owned()).collect()
}

fn ruler(l: &str) -> bool {
    l.contains('-') && l.contains('|') && l.chars().all(|c| matches!(c, '-' | ':' | '|' | ' ' | '\t'))
}

const HTML_BLOCKS: [&str; 7] = ["<table", "<div", "<ul", "<ol", "<pre", "<figure", "<dl"];

pub fn blocks(text: &str, refs: &mut dyn Refs) -> Vec<Data> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = Vec::new();
    let lines: Vec<&str> = text.split('\n').collect();
    read(&lines, refs, &mut out, false);
    out.iter_mut().for_each(crate::plan::from_signs);
    out
}

fn read(lines: &[&str], refs: &mut dyn Refs, out: &mut Vec<Data>, quoted: bool) {
    // How far in the words of each open item begin.
    let mut lists: Vec<usize> = Vec::new();
    // The item that lines further in still belong to, if nothing came after it.
    let mut last: Option<usize> = None;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let body = line.trim_start();
        if body.is_empty() {
            i += 1;
            continue;
        }
        let deep = indent(line);
        let is_rule = rule(body);
        let li = if is_rule { None } else { item(body) };
        // A line further left is out of the lists it left.
        while lists.last().is_some_and(|w| deep < *w) {
            lists.pop();
        }
        if lists.is_empty() && li.is_none() {
            last = None;
        }
        if let Some((c, n)) = fence(body) {
            let mut code = Vec::new();
            let of = body[n..].trim();
            i += 1;
            while i < lines.len() && !(lines[i].trim_start().starts_with(&c.repeat(n)) && lines[i].trim().trim_start_matches(c).is_empty()) {
                code.push(dedent(lines[i], deep));
                i += 1;
            }
            i += 1;
            out.push(crate::dash::fenced(of, code.join("\n")));
            last = None;
            continue;
        }
        if body.starts_with("$$") {
            let mut math = vec![body.trim_start_matches("$$")];
            let mut open = !body[2..].trim_end().ends_with("$$");
            i += 1;
            while open && i < lines.len() {
                open = !lines[i].trim_end().ends_with("$$");
                math.push(lines[i]);
                i += 1;
            }
            let math = math.join("\n");
            out.push(Data::new(Kind::Code, math.trim_end().trim_end_matches("$$").trim()));
            last = None;
            continue;
        }
        if body.starts_with("%%") && !body[2..].contains("%%") {
            // A comment of Obsidian's, over several lines.
            let end = lines[i + 1..].iter().position(|l| l.contains("%%")).map_or(i, |n| i + 1 + n);
            i = end + 1;
            continue;
        }
        if let Some(q) = body.strip_prefix('>') {
            let mut inner = vec![q.strip_prefix(' ').unwrap_or(q)];
            i += 1;
            while i < lines.len() {
                let l = lines[i].trim_start();
                match l.strip_prefix('>') {
                    Some(q) => inner.push(q.strip_prefix(' ').unwrap_or(q)),
                    // A line without the sign goes on with the sentence before it.
                    None if !l.is_empty() && !inner.last().is_some_and(|x| x.trim().is_empty()) && plain(l) => inner.push(l),
                    None => break,
                }
                i += 1;
            }
            // `[!note] Title`, which Obsidian draws as a box.
            let title = inner[0].trim().strip_prefix("[!").and_then(|s| s.split_once(']')).map(|(kind, t)| {
                let t = t.trim_start_matches(['+', '-']).trim();
                if !t.is_empty() { return t.to_owned() }
                let mut c = kind.chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase()).unwrap_or_default()
            });
            if let Some(t) = title {
                let mut d = words(&t, refs, out);
                d.kind = Kind::Quote;
                if !d.text.is_empty() { d.marks.push(MarkRange::new(0..d.text.len(), Mark::Bold)) }
                out.push(d);
                inner.remove(0);
            }
            read(&inner, refs, out, true);
            last = None;
            continue;
        }
        let low = body.to_ascii_lowercase();
        if low.starts_with("<aside") {
            let end = lines[i..].iter().position(|l| l.to_ascii_lowercase().contains("</aside>")).map_or(lines.len(), |n| i + n);
            let first = body[body.find('>').map_or(body.len(), |n| n + 1)..].trim();
            let mut inner: Vec<&str> = Vec::from_iter((!first.is_empty()).then_some(first).into_iter().chain(lines[(i + 1).min(end)..end].iter().copied()));
            let tail = lines.get(end).map(|l| l.split("</aside>").next().unwrap_or("")).filter(|l| end > i && !l.trim().is_empty());
            inner.extend(tail);
            read(&inner, refs, out, true);
            i = end + 1;
            last = None;
            continue;
        }
        if HTML_BLOCKS.iter().any(|t| low.starts_with(t)) {
            let name = low[1..].split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("");
            let (open, shut) = (format!("<{name}"), format!("</{name}"));
            let (mut n, mut end) = (0i32, i);
            while end < lines.len() {
                let l = lines[end].to_ascii_lowercase();
                n += l.matches(&open).count() as i32 - l.matches(&shut).count() as i32;
                end += 1;
                if n <= 0 { break }
            }
            out.extend(html::blocks(&lines[i..end].join("\n"), refs));
            i = end;
            last = None;
            continue;
        }
        if let Some(s) = low.starts_with("<summary").then(|| body[body.find('>').map_or(body.len(), |n| n + 1)..].split("</").next().unwrap_or("")) {
            let mut d = words(s, refs, out);
            if !d.text.is_empty() {
                d.marks.push(MarkRange::new(0..d.text.len(), Mark::Bold));
                out.push(d);
            }
            i += 1;
            continue;
        }
        if let Some((n, t)) = heading(body).filter(|_| li.is_none()) {
            let mut d = words(t, refs, out);
            d.kind = if quoted { Kind::Quote } else if n <= 2 { Kind::Heading } else { Kind::Subheading };
            if !d.text.is_empty() { out.push(d) }
            i += 1;
            last = None;
            continue;
        }
        if is_rule {
            out.push(Data::new(Kind::Rule, ""));
            i += 1;
            last = None;
            continue;
        }
        if body.contains('|') && lines.get(i + 1).is_some_and(|l| ruler(l)) {
            let mut rows = vec![cells(body)];
            i += 2;
            while i < lines.len() && lines[i].contains('|') && !lines[i].trim().is_empty() {
                rows.push(cells(lines[i]));
                i += 1;
            }
            let mut under = Vec::new();
            // Nothing at the top, so the headings are on the left.
            let side = rows.len() > 1 && rows[0].iter().all(String::is_empty) && rows[1..].iter().all(|r| r.first().is_some_and(|c| !c.is_empty()));
            if side { rows.remove(0); }
            let rows = rows.into_iter().map(|r| r.into_iter().map(|c| words(&c, refs, &mut under)).collect()).collect();
            out.extend(if side { tables::facts(rows) } else { tables::table(rows) });
            out.extend(under);
            last = None;
            continue;
        }
        if let Some((n, kind)) = li {
            let level = (lists.len() as u8).min(MAX_LEVEL);
            // Where the words begin. Lists indented by two under numbers are common, so one sign is enough to be inside.
            lists.push(deep + 2.min(n));
            let at = out.len();
            let mut d = words(&body[n..], refs, out);
            // A picture in an item stands on its own.
            if out.len() > at && d.text.is_empty() {
                last = None;
            } else {
                d.kind = kind.with_level(level);
                last = Some(out.len());
                out.push(d);
            }
            i += 1;
            // Lines right under it belong to it.
            i = go_on(lines, i, refs, out, last);
            continue;
        }
        // A paragraph, up to an empty line or something else.
        let from = i;
        i += 1;
        while i < lines.len() && !lines[i].trim().is_empty() && plain(lines[i].trim_start()) && !lines.get(i + 1).is_some_and(|l| ruler(l)) {
            i += 1;
        }
        let under = lines.get(i).map(|l| l.trim()).filter(|l| !l.is_empty() && i == from + 1);
        if let Some(u) = under.filter(|u| u.chars().all(|c| c == '=') || (u.len() >= 2 && u.chars().all(|c| c == '-'))) {
            let mut d = words(body, refs, out);
            d.kind = if u.starts_with('=') || !quoted { Kind::Heading } else { Kind::Quote };
            out.push(d);
            i += 1;
            continue;
        }
        let text = join(&lines[from..i]);
        let at = out.len();
        let mut d = words(&text, refs, out);
        if d.text.is_empty() {
            continue;
        }
        if let Some(l) = last.filter(|l| !lists.is_empty() && *l + 1 == at && out.len() == at) {
            out[l].push(&Data::new(Kind::Text, "\n"));
            out[l].push(&d);
            continue;
        }
        d.kind = if quoted { Kind::Quote } else { Kind::Text };
        out.push(d);
        last = None;
    }
}

/// Lines right under an item, without a sign of their own.
fn go_on(lines: &[&str], mut i: usize, refs: &mut dyn Refs, out: &mut Vec<Data>, last: Option<usize>) -> usize {
    while let Some(l) = last.filter(|l| *l + 1 == out.len())
        && i < lines.len() && !lines[i].trim().is_empty() && plain(lines[i].trim_start()) && !lines.get(i + 1).is_some_and(|l| ruler(l))
    {
        let d = words(lines[i].trim(), refs, out);
        if !d.text.is_empty() && out.len() == l + 1 {
            out[l].push(&Data::new(Kind::Text, "\n"));
            out[l].push(&d);
        }
        i += 1;
    }
    i
}

/// Doesn't begin anything but a paragraph.
fn plain(l: &str) -> bool {
    let low = l.get(..8.min(l.len())).unwrap_or(l).to_ascii_lowercase();
    !(l.starts_with('>') || l.starts_with("$$") || l.starts_with("%%") || rule(l) || item(l).is_some() || fence(l).is_some() || heading(l).is_some()
        || low.starts_with("<aside") || low.starts_with("<summary") || low.starts_with("</aside") || HTML_BLOCKS.iter().any(|t| low.starts_with(t))
        || l.chars().all(|c| c == '=') && l.len() > 1)
}

/// The lines of a paragraph. In a file whose lines were all broken at one width they are one line again.
fn join(lines: &[&str]) -> String {
    let wide = lines.len() > 1 && lines[..lines.len() - 1].iter().all(|l| (60..=100).contains(&l.chars().count()) && !l.ends_with("  ") && !l.ends_with('\\'));
    lines.iter().map(|l| l.trim().trim_end_matches('\\')).collect::<Vec<_>>().join(if wide { " " } else { "\n" })
}

// Words.

enum Bit {
    Text(String),
    /// A sign that may open or close, and which one of the others it belongs to.
    Sign { s: &'static str, open: bool, close: bool, with: Option<usize> },
    Marked(Data),
}

fn mark_of(s: &str) -> Vec<Mark> {
    match s {
        "**" | "__" | "<b>" | "<strong>" => vec![Mark::Bold],
        "***" | "___" => vec![Mark::Bold, Mark::Italic],
        "*" | "_" | "<i>" | "<em>" => vec![Mark::Italic],
        "~~" | "<s>" | "<del>" => vec![Mark::Strike],
        "<u>" | "<ins>" => vec![Mark::Underline],
        "==" | "<mark>" => vec![highlight()],
        _ => vec![Mark::Code],
    }
}

const TAGS: [&str; 12] = ["<b>", "<strong>", "<i>", "<em>", "<s>", "<del>", "<u>", "<ins>", "<mark>", "<kbd>", "<code>", "<samp>"];

/// One stretch of words with its marks. Pictures and files in it go to `out`.
pub fn words(s: &str, refs: &mut dyn Refs, out: &mut Vec<Data>) -> Data {
    let mut bits: Vec<Bit> = Vec::new();
    let mut text = String::new();
    let mut i = 0;
    fn put(bits: &mut Vec<Bit>, text: &mut String) {
        if !text.is_empty() { bits.push(Bit::Text(std::mem::take(text))) }
    }
    fn marked(bits: &mut Vec<Bit>, text: &mut String, d: Data) {
        put(bits, text);
        bits.push(Bit::Marked(d));
    }
    while i < s.len() {
        let rest = &s[i..];
        let c = rest.chars().next().expect("a letter");
        let before = s[..i].chars().next_back();
        match c {
            '\\' => {
                let n = rest[1..].chars().next();
                match n {
                    Some(n) if n.is_ascii_punctuation() => {
                        text.push(n);
                        i += 2;
                    }
                    _ => {
                        text.push('\\');
                        i += 1;
                    }
                }
                continue;
            }
            '`' => {
                let n = rest.len() - rest.trim_start_matches('`').len();
                let shut = "`".repeat(n);
                let mut from = n;
                let end = loop {
                    let Some(e) = rest[from..].find(&shut).map(|e| from + e) else { break None };
                    let run = rest[e..].len() - rest[e..].trim_start_matches('`').len();
                    if run == n { break Some(e) }
                    from = e + run;
                };
                if let Some(e) = end {
                    let code = &rest[n..e];
                    let code = if code.starts_with(' ') && code.ends_with(' ') && code.trim() != "" { &code[1..code.len() - 1] } else { code };
                    if !code.is_empty() {
                        marked(&mut bits, &mut text, Data::new(Kind::Text, code).marked(vec![MarkRange::new(0..code.len(), Mark::Code)]));
                    }
                    i += e + n;
                } else {
                    text.push_str(&shut);
                    i += n;
                }
                continue;
            }
            '!' | '[' if rest.starts_with("![[") || rest.starts_with("[[") => {
                let embed = c == '!';
                let from = if embed { 3 } else { 2 };
                if let Some(e) = rest[from..].find("]]").filter(|e| !rest[from..from + e].contains('\n')) {
                    let inner = &rest[from..from + e];
                    let (to, name) = inner.split_once('|').map_or((inner, None), |(a, b)| (a.trim_end_matches('\\'), Some(b)));
                    // `|300` is how wide a picture is.
                    let caption = name.filter(|n| !n.chars().all(|c| c.is_ascii_digit() || c == 'x')).unwrap_or("");
                    let held = embed.then(|| refs.media(to.trim(), caption)).flatten();
                    if let Some(d) = held {
                        out.push(d);
                    } else {
                        let note = to.split('#').next().unwrap_or(to).trim();
                        let says = name.map(str::trim).filter(|n| !n.is_empty()).map_or_else(|| to.trim().trim_start_matches('#').replace('#', ", ").replace('^', ""), str::to_owned);
                        let link = if note.is_empty() { None } else { refs.wiki(note) };
                        let n = says.len();
                        let d = Data::new(Kind::Text, says);
                        marked(&mut bits, &mut text, match link { Some(to) if n > 0 => d.marked(vec![MarkRange::new(0..n, Mark::Link(to))]), _ => d });
                    }
                    i += from + e + 2;
                    continue;
                }
            }
            _ => {}
        }
        if let Some((name, to, n)) = (c == '[' || rest.starts_with("![")).then(|| link(&rest[usize::from(c == '!')..])).flatten() {
            let to = html::entities(&to);
            if c == '!' {
                // Obsidian writes the width of a picture after its name.
                let alt = name.split('|').next().unwrap_or("");
                match refs.media(&to, alt) {
                    Some(d) => out.push(d),
                    None if !alt.is_empty() => text.push_str(alt),
                    None => {}
                }
                i += n + 1;
                continue;
            }
            let at = out.len();
            let mut d = words(&name, refs, out);
            match refs.link(&to) {
                Goes::File(f) => {
                    // A picture that is also a link was already put there.
                    if out.len() == at { out.push(f) }
                    // Words that only name the file are on it already.
                    if !s.trim_matches(['*', '_', ' ']).eq(&rest[..n]) { marked(&mut bits, &mut text, d) }
                }
                Goes::To(url) => {
                    if d.text.is_empty() && out.len() == at { d = Data::new(Kind::Text, url.clone()) }
                    if !d.text.is_empty() {
                        d.marks.retain(|m| m.mark.link_url().is_none());
                        d.marks.push(MarkRange::new(0..d.text.len(), Mark::Link(url)));
                        marked(&mut bits, &mut text, d);
                    }
                }
                Goes::Nowhere => marked(&mut bits, &mut text, d),
            }
            i += n;
            continue;
        }
        if rest.starts_with("[^") && let Some(e) = rest.find(']') && !rest[..e].contains(char::is_whitespace) {
            text.push_str(&format!("[{}]", &rest[2..e]));
            i += e + 1;
            continue;
        }
        if c == '<' {
            if let Some(e) = rest.find('>') {
                let inner = &rest[1..e];
                if inner.starts_with("http://") || inner.starts_with("https://") || (inner.contains('@') && !inner.contains([' ', '=', '"'])) {
                    let to = if inner.contains("://") || inner.starts_with("mailto:") { inner.to_owned() } else { format!("mailto:{inner}") };
                    let says = inner.trim_start_matches("mailto:");
                    marked(&mut bits, &mut text, Data::new(Kind::Text, says).marked(vec![MarkRange::new(0..says.len(), Mark::Link(to))]));
                    i += e + 1;
                    continue;
                }
                let low = inner.to_ascii_lowercase();
                let name = low.trim_start_matches('/').split(|c: char| c.is_whitespace() || c == '/').next().unwrap_or("");
                if !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric()) && name.as_bytes()[0].is_ascii_alphabetic() && tag_name(name) {
                    if name == "br" {
                        text.push('\n');
                    } else if name == "img" {
                        out.extend(html::blocks(&rest[..=e], refs));
                    } else if name == "a" && !low.starts_with('/') {
                        // The whole link is HTML.
                        let end = rest.to_ascii_lowercase().find("</a>").map_or(e + 1, |x| x + 4);
                        for d in html::blocks(&rest[..end], refs) {
                            if d.kind.held() { out.push(d) } else { marked(&mut bits, &mut text, d) }
                        }
                        i += end;
                        continue;
                    } else if let Some(t) = TAGS.iter().find(|t| t[1..t.len() - 1] == *name) {
                        put(&mut bits, &mut text);
                        bits.push(Bit::Sign { s: t, open: !low.starts_with('/'), close: low.starts_with('/'), with: None });
                    }
                    i += e + 1;
                    continue;
                }
            }
        }
        // What Obsidian hides.
        if rest.starts_with("%%") && let Some(e) = rest[2..].find("%%") {
            i += e + 4;
            continue;
        }
        if (rest.starts_with("https://") || rest.starts_with("http://")) && !before.is_some_and(char::is_alphanumeric) {
            let mut e = rest.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '|' | '`')).unwrap_or(rest.len());
            loop {
                let u = &rest[..e];
                let loose = u.ends_with(')') && u.matches(')').count() > u.matches('(').count();
                if !(u.ends_with(['.', ',', ';', ':', '!', '?', '\'', '*', ']']) || loose) { break }
                e -= 1;
            }
            let u = &rest[..e];
            if u.len() > 8 {
                marked(&mut bits, &mut text, Data::new(Kind::Text, u).marked(vec![MarkRange::new(0..u.len(), Mark::Link(u.to_owned()))]));
                i += e;
                continue;
            }
        }
        if c == '&' {
            let e = rest.char_indices().take(12).find(|x| x.1 == ';').map(|x| x.0 + 1);
            if let Some(e) = e {
                let one = html::entities(&rest[..e]);
                if one.len() < e { text.push_str(&one); i += e; continue }
            }
        }
        if matches!(c, '*' | '_' | '~' | '=') {
            let n = rest.len() - rest.trim_start_matches(c).len();
            let sign = match (c, n) {
                ('*', 1) => "*", ('*', 2) => "**", ('*', 3) => "***",
                ('_', 1) => "_", ('_', 2) => "__", ('_', 3) => "___",
                ('~', 2) => "~~", ('=', 2) => "==",
                _ => "",
            };
            let after = rest[n..].chars().next();
            let (gap_before, gap_after) = (before.is_none_or(char::is_whitespace), after.is_none_or(char::is_whitespace));
            let inside = c == '_' && before.is_some_and(char::is_alphanumeric) && after.is_some_and(char::is_alphanumeric);
            if sign.is_empty() || inside || (gap_before && gap_after) {
                text.push_str(&rest[..n]);
            } else {
                put(&mut bits, &mut text);
                bits.push(Bit::Sign { s: sign, open: !gap_after, close: !gap_before, with: None });
            }
            i += n;
            continue;
        }
        text.push(c);
        i += c.len_utf8();
    }
    put(&mut bits, &mut text);
    // Each sign that closes takes the nearest one like it that is open. Between those two nothing else stays open.
    let mut stack: Vec<usize> = Vec::new();
    for i in 0..bits.len() {
        let Bit::Sign { s, open, close, .. } = bits[i] else { continue };
        let from = close.then(|| stack.iter().rposition(|j| matches!(bits[*j], Bit::Sign { s: x, .. } if x == s))).flatten();
        if let Some(p) = from {
            let j = stack[p];
            stack.truncate(p);
            for (a, b) in [(i, j), (j, i)] {
                if let Bit::Sign { with, .. } = &mut bits[a] { *with = Some(b) }
            }
        } else if open {
            stack.push(i);
        }
    }
    let mut d = Data::new(Kind::Text, "");
    let mut began = vec![0; bits.len()];
    for (i, b) in bits.iter().enumerate() {
        match b {
            Bit::Text(t) => d.text.push_str(t),
            Bit::Marked(m) => {
                let by = d.text.len();
                d.text.push_str(&m.text);
                d.marks.extend(m.marks.iter().map(|m| MarkRange::new(m.start + by..m.end + by, m.mark.clone())));
            }
            Bit::Sign { with: Some(j), .. } if *j > i => began[i] = d.text.len(),
            Bit::Sign { s, with: Some(j), .. } => {
                let r = began[*j]..d.text.len();
                if !r.is_empty() { d.marks.extend(mark_of(s).into_iter().map(|m| MarkRange::new(r.clone(), m))) }
            }
            // A sign without its other half is only a sign. A tag is nothing.
            Bit::Sign { s, with: None, .. } => if !s.starts_with('<') { d.text.push_str(s) },
        }
    }
    html::trim(&mut d);
    d
}

/// Tags that people use inside Markdown. Anything else in `<` and `>` is words.
fn tag_name(n: &str) -> bool {
    TAGS.iter().any(|t| t[1..t.len() - 1] == *n) || matches!(n, "br" | "img" | "a" | "span" | "div" | "p" | "font" | "sub" | "sup" | "small" | "big" | "center"
        | "details" | "summary" | "section" | "figure" | "figcaption" | "strike" | "abbr" | "cite" | "q" | "wbr" | "aside" | "blockquote")
}

/// `[words](address "title")`: the words, the address, and how long it all is.
fn link(s: &str) -> Option<(String, String, usize)> {
    let mut deep = 0;
    let mut end = None;
    let mut skip = false;
    for (i, c) in s.char_indices() {
        if std::mem::take(&mut skip) { continue }
        match c {
            '\\' => skip = true,
            '[' => deep += 1,
            ']' => {
                deep -= 1;
                if deep == 0 { end = Some(i); break }
            }
            _ => {}
        }
    }
    let end = end?;
    let rest = s[end + 1..].strip_prefix('(')?;
    let (to, n) = if let Some(r) = rest.strip_prefix('<') {
        let e = r.find('>')?;
        (&r[..e], e + 2 + r[e + 1..].find(')')?)
    } else {
        let (mut deep, mut e) = (1, None);
        for (i, c) in rest.char_indices() {
            match c {
                '(' => deep += 1,
                ')' => {
                    deep -= 1;
                    if deep == 0 { e = Some(i); break }
                }
                '\n' => return None,
                _ => {}
            }
        }
        let e = e?;
        let to = rest[..e].trim();
        // A title in quotes after the address.
        let to = match to.find([' ', '\t']) {
            Some(i) if to[i..].trim_start().starts_with(['"', '\'']) => &to[..i],
            _ => to,
        };
        (to, e)
    };
    Some((s[1..end].to_owned(), to.to_owned(), end + 1 + 1 + n + 1))
}
