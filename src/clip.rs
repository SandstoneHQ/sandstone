//! Blocks to and from the clipboard: HTML for apps that keep formatting, plain text for the rest.

use rune::{Block as Line, ClipboardContent, HtmlOptions, Mark, MarkRange, TextEdit};

use crate::plan::Plan;
use crate::{store, tables};
use crate::doc::{Data, HIGHLIGHT, Kind, MAX_LEVEL};

const OPEN: &str = "\u{2610} ";
const DONE: &str = "\u{2611} ";

fn keep(m: &MarkRange) -> bool {
    matches!(m.mark, Mark::Bold | Mark::Italic | Mark::Underline | Mark::Strike | Mark::Code | Mark::Link(_)) || m.mark.color_hex() == Some(HIGHLIGHT)
}

/// Blocks from HTML. Rune's parser has no tables, so those are taken out first and their cells read one by one.
pub fn from_html(html: &str) -> Vec<Data> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some((at, inner, end)) = element(rest, "table") {
        let rows = rows_of(inner);
        // One column is not a table but a way to lay out a page, as in mail.
        if rows.iter().map(Vec::len).max().unwrap_or(0) < 2 {
            let (before, after) = (&rest[..at], &rest[end..]);
            out.extend(from_html_lines(before));
            out.extend(from_html(inner));
            rest = after;
            continue;
        }
        out.extend(from_html_lines(&rest[..at]));
        out.extend(tables::table(rows));
        rest = &rest[end..];
    }
    out.extend(from_html_lines(rest));
    out
}

/// The first `<name>` in `html`: where it begins, what is in it and where it ends. One inside another counts as
/// part of the outer one.
fn element<'a>(html: &'a str, name: &str) -> Option<(usize, &'a str, usize)> {
    let at = tag(html, 0, name, false)?;
    let inner = at + html[at..].find('>')? + 1;
    let (mut depth, mut i) = (1, inner);
    loop {
        let close = tag(html, i, name, true);
        let open = tag(html, i, name, false);
        match (open, close) {
            (Some(o), Some(c)) if o < c => {
                depth += 1;
                i = o + 1;
            }
            (_, Some(c)) => {
                depth -= 1;
                i = c + 1;
                if depth == 0 {
                    return Some((at, &html[inner..c], html[c..].find('>').map_or(html.len(), |n| c + n + 1)));
                }
            }
            // Left open: it goes on to the end.
            _ => return Some((at, &html[inner..], html.len())),
        }
    }
}

/// Where the next `<name` or `</name` begins, from byte `from` on.
fn tag(html: &str, from: usize, name: &str, close: bool) -> Option<usize> {
    let b = html.as_bytes();
    let skip = if close { 2 } else { 1 };
    (from..b.len()).find(|&i| {
        b[i] == b'<' && (!close || b.get(i + 1) == Some(&b'/'))
            && b.get(i + skip..i + skip + name.len()).is_some_and(|w| w.eq_ignore_ascii_case(name.as_bytes()))
            && b.get(i + skip + name.len()).is_none_or(|c| !c.is_ascii_alphanumeric())
    })
}

fn rows_of(html: &str) -> Vec<Vec<Data>> {
    let mut rows = Vec::new();
    let mut rest = html;
    while let Some((_, inner, end)) = element(rest, "tr") {
        let mut cells = Vec::new();
        let mut r = inner;
        // The end tags of rows and cells may be left out, so a cell also ends where the next one begins.
        while let Some(at) = tag(r, 0, "td", false).into_iter().chain(tag(r, 0, "th", false)).min() {
            let Some(open) = r[at..].find('>').map(|n| at + n + 1) else { break };
            let head = &r[at..open];
            let to = nested(r, open);
            let span = head.to_ascii_lowercase().split_once("colspan").and_then(|(_, s)| {
                s.trim_start_matches(['=', ' ', '"', '\'']).split(|c: char| !c.is_ascii_digit()).next()?.parse::<usize>().ok()
            }).unwrap_or(1).clamp(1, tables::MOST_COLS);
            cells.push(joined(from_html(&r[open..to])));
            cells.extend((1..span).map(|_| Data::new(Kind::Text, "")));
            r = &r[to..];
        }
        if !cells.is_empty() {
            rows.push(cells);
        }
        rest = &rest[end..];
    }
    rows
}

/// Where the cell that opened before byte `from` ends.
fn nested(html: &str, from: usize) -> usize {
    let mut i = from;
    loop {
        let next = [tag(html, i, "td", false), tag(html, i, "th", false), tag(html, i, "td", true), tag(html, i, "th", true)].into_iter().flatten().min().unwrap_or(html.len());
        // Cells of a table inside this one don't count.
        match tag(html, i, "table", false).filter(|t| *t < next).and_then(|t| element(&html[t..], "table").map(|e| t + e.2)) {
            Some(end) => i = end,
            None => return next,
        }
    }
}

/// The lines of a cell, as one block.
pub(crate) fn joined(lines: Vec<Data>) -> Data {
    let mut out = Data::new(Kind::Text, "");
    for (i, d) in lines.into_iter().filter(|d| !d.text.is_empty()).enumerate() {
        if i > 0 {
            out.push(&Data::new(Kind::Text, "\n"));
        }
        out.push(&d);
    }
    out
}

/// Blocks from HTML without tables, as Rune's sanitising parser reads it.
fn from_html_lines(html: &str) -> Vec<Data> {
    if html.trim().is_empty() {
        return Vec::new();
    }
    // Highlighted words are `<mark>` everywhere else and a colour in here.
    let html = html.replace("<mark", &format!("<span style=\"color:{HIGHLIGHT}\"")).replace("</mark>", "</span>")
        .replace(&format!("background-color:{HIGHLIGHT}"), &format!("color:{HIGHLIGHT}"))
        // How Chromium and Firefox write the same after a copy of ours went through them.
        .replace("background-color: rgb(255, 233, 154)", &format!("color:{HIGHLIGHT}"));
    let e = TextEdit::from_html_with(&html, HtmlOptions::new().allow_color(true));
    let soft = e.soft_breaks();
    let mut out: Vec<Data> = Vec::new();
    let mut from = 0;
    for (i, line) in e.text.split('\n').enumerate() {
        let to = from + line.len();
        let marks: Vec<MarkRange> = e.marks().iter().filter(|m| keep(m)).filter_map(|m| {
            let (a, b) = (m.start.max(from), m.end.min(to));
            (a < b).then(|| MarkRange::new(a - from..b - from, m.mark.clone()))
        }).collect();
        from = to + 1;
        let kind = match e.blocks().get(i).copied().unwrap_or_default() {
            Line::Heading(1 | 2) => Kind::Heading,
            Line::Heading(_) => Kind::Subheading,
            Line::Bullet(l) => Kind::Bullet(l.min(MAX_LEVEL)),
            Line::Numbered(l) => Kind::Number(l.min(MAX_LEVEL)),
            Line::Quote => Kind::Quote,
            Line::Code => Kind::Code,
            Line::Rule => Kind::Rule,
            _ => Kind::Text,
        };
        let joins = soft.contains(&(i as u32)) || kind == Kind::Code;
        if let Some(last) = out.last_mut().filter(|l| joins && l.kind == kind) {
            let by = last.text.len() + 1;
            last.text.push('\n');
            last.text.push_str(line);
            if kind != Kind::Code {
                last.marks.extend(marks.into_iter().map(|m| MarkRange::new(m.start + by..m.end + by, m.mark)));
            }
            continue;
        }
        if line.trim().is_empty() && matches!(kind, Kind::Text | Kind::Heading | Kind::Subheading) {
            continue;
        }
        let mut d = Data::new(kind, line);
        if kind != Kind::Code {
            d.marks = marks;
        }
        out.push(ticked(d));
    }
    out
}

/// A bullet that starts with a box is a checklist item.
fn ticked(mut d: Data) -> Data {
    let (Kind::Bullet(level), true) = (d.kind, d.text.starts_with([OPEN, DONE].map(|s| s.chars().next().unwrap()))) else { return d };
    let done = d.text.starts_with(DONE.trim_end());
    let cut = d.text.len() - d.text[OPEN.trim_end().len()..].trim_start().len();
    d.text.drain(..cut);
    d.marks.retain_mut(|m| {
        m.start = m.start.saturating_sub(cut);
        m.end = m.end.saturating_sub(cut);
        m.start < m.end
    });
    d.kind = Kind::Todo { level, done, plan: Plan::NONE };
    d
}

/// Blocks from plain text: a line is a block, and the usual Markdown is understood, as `**bold**` from an agent.
pub fn from_text(text: &str) -> Vec<Data> { read(text, Data::read_signs) }

/// The same, with every sign inside of a line as it is.
pub fn from_plain(text: &str) -> Vec<Data> { read(text, |d| d) }

fn read(text: &str, signs: fn(Data) -> Data) -> Vec<Data> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    if !text.trim_end_matches('\n').contains('\n') {
        // One line goes into the sentence it is pasted in.
        let one = text.trim_end_matches('\n');
        return if one.is_empty() { Vec::new() } else { vec![signs(Data::new(Kind::Text, one))] };
    }
    let mut out = Vec::new();
    let mut code: Option<Vec<&str>> = None;
    let mut of = "";
    let mut lines = text.split('\n').peekable();
    while let Some(line) = lines.next() {
        if code.is_none() && piped(line).is_some() && lines.peek().and_then(|l| piped(l)).is_some_and(|c| c.iter().all(|c| ruler(c))) {
            let mut rows = vec![piped(line).unwrap_or_default()];
            lines.next();
            while let Some(r) = lines.peek().and_then(|l| piped(l)) {
                rows.push(r);
                lines.next();
            }
            out.extend(tables::table(rows.into_iter().map(|r| r.into_iter().map(|c| signs(Data::new(Kind::Text, c))).collect()).collect()));
            continue;
        }
        if line.trim_start().starts_with("```") {
            match code.take() {
                Some(lines) => out.push(crate::dash::fenced(std::mem::take(&mut of), lines.join("\n"))),
                None => (code, of) = (Some(Vec::new()), line.trim().trim_start_matches('`')),
            }
            continue;
        }
        if let Some(lines) = &mut code {
            lines.push(line);
            continue;
        }
        if line.trim().is_empty() {
            continue;
        }
        let mut d = signs(markdown_line(line));
        crate::plan::from_signs(&mut d);
        out.push(d);
    }
    if let Some(lines) = code {
        out.push(crate::dash::fenced(of, lines.join("\n")));
    }
    out
}

/// The cells of a line like `| a | b |`.
fn piped(line: &str) -> Option<Vec<String>> {
    let l = line.trim().strip_prefix('|')?;
    let l = l.strip_suffix('|').filter(|l| !l.ends_with('\\')).unwrap_or(l);
    let l = l.replace("\\|", "\u{1}");
    Some(l.split('|').map(|c| c.trim().replace('\u{1}', "|").replace("<br>", "\n")).collect())
}

/// `---`, `:--:` and so on, which stand under the headings.
fn ruler(c: &str) -> bool {
    c.contains('-') && c.chars().all(|c| matches!(c, '-' | ':' | ' '))
}

pub fn markdown_line(line: &str) -> Data {
    let body = line.trim_start();
    let indent: usize = line[..line.len() - body.len()].chars().map(|c| if c == '\t' { 4 } else { 1 }).sum();
    let level = (indent / 2).min(MAX_LEVEL as usize) as u8;
    let is = |p: &str| body.strip_prefix(p);
    for (p, done) in [("- [ ] ", false), ("- [x] ", true), ("- [X] ", true), ("[ ] ", false), ("[x] ", true), (OPEN, false), (DONE, true)] {
        if let Some(s) = is(p) {
            return Data::new(Kind::Todo { level, done, plan: Plan::NONE }, s);
        }
    }
    for (p, kind) in [
        ("# ", Kind::Heading), ("## ", Kind::Heading), ("### ", Kind::Subheading), ("#### ", Kind::Subheading),
        ("- ", Kind::Bullet(level)), ("* ", Kind::Bullet(level)), ("\u{2022} ", Kind::Bullet(level)), ("> ", Kind::Quote),
    ] {
        if let Some(s) = is(p) {
            return Data::new(kind, s);
        }
    }
    if matches!(body.trim_end(), "---" | "***" | "* * *") {
        return Data::new(Kind::Rule, "");
    }
    let digits = body.bytes().take_while(u8::is_ascii_digit).count();
    if (1..=3).contains(&digits)
        && let Some(s) = body[digits..].strip_prefix(". ")
    {
        return Data::new(Kind::Number(level), s);
    }
    Data::new(Kind::Text, body)
}

pub fn to_text(blocks: &[Data]) -> String {
    let mut out = String::new();
    let mut n = [0usize; MAX_LEVEL as usize + 1];
    for (i, d) in blocks.iter().enumerate() {
        if i > 0 {
            let list = d.kind.level().is_some() && blocks[i - 1].kind.level().is_some();
            out.push_str(match d.kind {
                Kind::Cell(c) if c.col > 0 => "",
                Kind::Cell(c) if !c.head => "\n",
                _ if list => "\n",
                _ => "\n\n",
            });
        }
        let level = d.kind.level().unwrap_or(0) as usize;
        if let Kind::Number(_) = d.kind {
            n[level] += 1;
        } else if d.kind.level().is_none() {
            n = [0; MAX_LEVEL as usize + 1];
        }
        n[level + 1..].fill(0);
        out.push_str(&"  ".repeat(level));
        match d.kind {
            _ if blocks.len() == 1 => {}
            Kind::Bullet(_) => out.push_str("- "),
            Kind::Number(_) => out.push_str(&format!("{}. ", n[level])),
            Kind::Todo { done, .. } => out.push_str(if done { "- [x] " } else { "- [ ] " }),
            Kind::Quote => out.push_str("> "),
            Kind::Rule => out.push_str("---"),
            _ => {}
        }
        if let Kind::Inset(x) = d.kind {
            out.push_str(x.app.info().name);
            continue;
        }
        if d.kind == Kind::Dash {
            out.push_str(&format!("```dashboard\n{}\n```", d.text));
            continue;
        }
        if d.kind == Kind::Plug {
            let (id, own) = crate::plug::split(&d.text);
            out.push_str(&format!("```plugin {id}\n{own}{}```", if own.is_empty() { "" } else { "\n" }));
            continue;
        }
        let Kind::Cell(c) = d.kind else {
            out.push_str(&d.text);
            if let Kind::Todo { done, plan, .. } = d.kind && blocks.len() > 1 && let Some(w) = plan.said(done) { out.push_str(&format!(" ({w})")) }
            continue;
        };
        if c.side && c.head && c.col == 0 { out.push_str(&tables::no_heads(c.cols)) }
        out.push_str(if c.col == 0 { "| " } else { " | " });
        out.push_str(&d.text.replace('|', "\\|").replace('\n', "<br>"));
        if c.col + 1 == c.cols {
            out.push_str(" |");
            if c.head && !c.side {
                out.push_str(&format!("\n|{}", " --- |".repeat(c.cols as usize)));
            }
        }
    }
    out
}

/// How blocks are written for this app alone, with what HTML has no word for.
const OURS: &str = "application/x-sandstone-blocks";

/// Everything a copy offers: for this app, for apps that keep formatting, and for the rest.
pub fn content(blocks: &[Data]) -> ClipboardContent {
    let mut own = String::new();
    for d in blocks {
        let marks = store::write_marks_with(d, |_| Ok::<_, ()>(None)).unwrap_or_default();
        for part in [store::write_kind(d.kind).as_str(), &d.text, &marks] {
            own.push_str(&part.replace('\\', "\\\\").replace('\n', "\\n"));
            own.push('\n');
        }
    }
    ClipboardContent::new(to_text(blocks)).with_html(to_html(blocks)).with_type(OURS, own.into_bytes())
}

/// Blocks that this app copied.
pub fn ours(c: &ClipboardContent) -> Vec<Data> {
    let Some(own) = c.custom_type(OURS).and_then(|b| std::str::from_utf8(b).ok()) else { return Vec::new() };
    let lines: Vec<String> = own.lines().map(|l| {
        let mut out = String::with_capacity(l.len());
        let mut it = l.chars();
        while let Some(c) = it.next() {
            out.push(if c != '\\' { c } else if it.next() == Some('n') { '\n' } else { '\\' });
        }
        out
    }).collect();
    lines.chunks_exact(3).map(|p| Data::new(store::read_kind(&p[0]), p[1].as_str()).marked(store::read_marks(&p[2], &p[1]))).collect()
}

pub fn to_html(blocks: &[Data]) -> String {
    let mut out = String::new();
    for run in blocks.chunk_by(|a, b| matches!(a.kind, Kind::Cell(_)) == matches!(b.kind, Kind::Cell(_))) {
        if !matches!(run[0].kind, Kind::Cell(_)) {
            out.push_str(&lines_to_html(run));
            continue;
        }
        for (i, d) in run.iter().enumerate() {
            let Kind::Cell(c) = d.kind else { continue };
            if c.head && c.col == 0 {
                out.push_str(if i == 0 { "<table>" } else { "</table><table>" });
            }
            if c.col == 0 {
                out.push_str("<tr>");
            }
            let (open, close) = if c.names() { ("<th>", "</th>") } else { ("<td>", "</td>") };
            out.push_str(open);
            out.push_str(&lines_to_html(&[d.clone().with_kind(Kind::Text)]));
            out.push_str(close);
            if c.col + 1 == c.cols {
                out.push_str("</tr>");
            }
        }
        out.push_str("</table>");
    }
    out
}

fn lines_to_html(blocks: &[Data]) -> String {
    let mut text = String::new();
    let (mut marks, mut lines, mut soft) = (Vec::new(), Vec::new(), Vec::new());
    for d in blocks {
        if !lines.is_empty() {
            text.push('\n');
        }
        let line = match d.kind {
            Kind::Title => Line::Heading(1),
            Kind::Heading => Line::Heading(2),
            Kind::Subheading => Line::Heading(3),
            Kind::Bullet(l) | Kind::Todo { level: l, .. } => Line::Bullet(l),
            Kind::Number(l) => Line::Numbered(l),
            Kind::Quote => Line::Quote,
            Kind::Code => Line::Code,
            Kind::Rule => Line::Rule,
            Kind::Text | Kind::Picture(_) | Kind::File(_) | Kind::Inset(_) | Kind::Cell(_) => Line::Paragraph,
            Kind::Dash | Kind::Plug => Line::Code,
        };
        if let Kind::Todo { done, .. } = d.kind {
            text.push_str(if done { DONE } else { OPEN });
        }
        let by = text.len();
        text.push_str(if let Kind::Inset(x) = d.kind { x.app.info().name } else { &d.text });
        marks.extend(d.marks.iter().map(|m| MarkRange::new(m.start + by..m.end + by, m.mark.clone())));
        for k in 0..=d.text.matches('\n').count() {
            if k > 0 && line != Line::Code {
                soft.push(lines.len() as u32);
            }
            lines.push(line);
        }
    }
    TextEdit::from_parts(text, marks, lines).with_soft_breaks(soft).to_html()
        .replace(&format!("color:{HIGHLIGHT}"), &format!("background-color:{HIGHLIGHT}"))
        .replace(&format!("color: {HIGHLIGHT}"), &format!("background-color:{HIGHLIGHT}"))
}
