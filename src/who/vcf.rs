//! Contacts as every phone and address book writes them to a file: vCard 2.1, 3 and 4. Only a name, what they do, one
//! phone and one email are read. Pictures, birthdays, addresses and notes are left where they are.

use super::Card;

/// A name before the colon, its parameters, and what comes after.
struct Line<'a> {
    name: String,
    with: String,
    value: &'a str,
}

/// Long lines are folded: the next one begins with a space, or in 2.1 the first one ends with `=`.
fn whole(s: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut soft = false;
    for l in s.lines() {
        let l = l.strip_suffix('\r').unwrap_or(l);
        match out.last_mut() {
            Some(last) if soft => {
                last.pop();
                last.push_str(l.trim_start());
            }
            Some(last) if l.starts_with([' ', '\t']) => last.push_str(&l[1..]),
            _ => out.push(l.to_owned()),
        }
        soft = out.last().is_some_and(|l| l.ends_with('=') && l.split(':').next().is_some_and(|h| h.to_ascii_uppercase().contains("QUOTED-PRINTABLE")));
    }
    out
}

fn split(l: &str) -> Option<Line<'_>> {
    // A colon inside quotes belongs to a parameter.
    let mut quoted = false;
    let at = l.char_indices().find(|(_, c)| { if *c == '"' { quoted = !quoted } *c == ':' && !quoted })?.0;
    let head = l[..at].to_ascii_uppercase();
    let (name, with) = head.split_once(';').map_or((head.as_str(), ""), |(a, b)| (a, b));
    // "item1.TEL" is how one of them groups what belongs together.
    let name = name.rsplit('.').next().unwrap_or(name).to_owned();
    Some(Line { name, with: with.to_owned(), value: &l[at + 1..] })
}

/// `=C3=A9` to é.
fn quoted(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        match (b[i], b.get(i + 1).and_then(|c| hex(*c)), b.get(i + 2).and_then(|c| hex(*c))) {
            (b'=', Some(x), Some(y)) => {
                out.push((x * 16 + y) as u8);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The parts between `;`, without the backslashes that keep one inside a part.
fn parts(s: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut all = s.chars();
    while let Some(c) = all.next() {
        let last = out.last_mut().expect("one part");
        match c {
            '\\' => match all.next() {
                Some('n' | 'N') => last.push(' '),
                Some(c) => last.push(c),
                None => {}
            },
            ';' => out.push(String::new()),
            c => last.push(c),
        }
    }
    out.into_iter().map(|p| Card::clean(&p)).collect()
}

pub fn read(s: &str) -> Vec<(String, Card)> {
    #[derive(Default)]
    struct One {
        shown: String,
        name: String,
        title: String,
        org: String,
        /// The number, and how much it is wanted: one of a mobile, or the one somebody prefers.
        phone: (String, u8),
        mail: (String, u8),
    }
    let mut out = Vec::new();
    let mut now: Option<One> = None;
    for l in whole(s.trim_start_matches('\u{feff}')) {
        let Some(l) = split(&l).map(|x| (x.name, x.with, x.value.to_owned())) else { continue };
        let (name, with, raw) = l;
        if name == "BEGIN" {
            now = Some(One::default());
            continue;
        }
        let Some(x) = &mut now else { continue };
        let value = if with.contains("QUOTED-PRINTABLE") { quoted(&raw) } else { raw };
        let p = parts(&value);
        let at = |i: usize| p.get(i).cloned().unwrap_or_default();
        let wanted = |more: bool| 1 + u8::from(more) + 2 * u8::from(with.contains("PREF"));
        match name.as_str() {
            "FN" => x.shown = Card::clean(&p.join(" ")),
            // Family name, given name, others, title before it.
            "N" => x.name = Card::clean(&[at(1), at(2), at(0)].join(" ")),
            "TITLE" => x.title = at(0),
            "ORG" => x.org = at(0),
            "TEL" => {
                let n = wanted(with.contains("CELL"));
                let v = at(0).trim_start_matches("tel:").to_owned();
                if n > x.phone.1 && !v.is_empty() { x.phone = (v, n) }
            }
            "EMAIL" => {
                let n = wanted(false);
                if n > x.mail.1 && !at(0).is_empty() { x.mail = (at(0), n) }
            }
            "END" => {
                let Some(x) = now.take() else { continue };
                let name = [&x.shown, &x.name, &x.org, &x.mail.0, &x.phone.0].into_iter().find(|n| !n.is_empty()).cloned();
                let does = match (x.title.is_empty(), x.org.is_empty()) {
                    (false, false) => format!("{}, {}", x.title, x.org),
                    (false, true) => x.title,
                    _ => x.org,
                };
                if let Some(name) = name { out.push((name.clone(), Card::new(if does == name { "" } else { &does }, &x.phone.0, &x.mail.0))) }
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kind_of_card_is_read() {
        let s = "BEGIN:VCARD\r\nVERSION:3.0\r\nN:Bloom;Rosa;;;\r\nFN:Rosa Bloom\r\nORG:Bloom \\& Co\\; Flowers;Shop\r\nTITLE:Florist\r\nitem1.TEL;type=HOME:011 222\r\nTEL;type=CELL;type=pref:+381 60 1\r\n 23 45\r\nEMAIL;TYPE=INTERNET:rosa@bloom.rs\r\nPHOTO;ENCODING=b:AAAA\r\n BBBB\r\nEND:VCARD\r\n\
BEGIN:VCARD\nVERSION:2.1\nN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=50=65=74=72=6F=76=69=C4=87;=\n=C4=90or=C4=91e;;;\nTEL;CELL:060 7\nEND:VCARD\n\
BEGIN:VCARD\nVERSION:4.0\nFN:Oak Hill\nORG:Oak Hill\nTEL;VALUE=uri;TYPE=\"voice,home\":tel:+1-555\nEND:VCARD\nBEGIN:VCARD\nVERSION:3.0\nEND:VCARD\n";
        let all = read(s);
        assert_eq!(all.len(), 3, "a card without anything on it is nobody: {all:?}");
        assert_eq!(all[0], ("Rosa Bloom".into(), Card::new("Florist, Bloom & Co; Flowers", "+381 60 123 45", "rosa@bloom.rs")));
        assert_eq!(all[1], ("\u{110}or\u{111}e Petrovi\u{107}".into(), Card::new("", "060 7", "")));
        assert_eq!(all[2], ("Oak Hill".into(), Card::new("", "+1-555", "")));
    }

    #[test]
    fn a_broken_file_is_nobody() {
        for s in ["", "hello", "BEGIN:VCARD", "END:VCARD", "BEGIN:VCARD\nFN", "\u{feff}BEGIN:VCARD\nTEL:=\n=\n;;:\nEND:VCARD"] {
            let _ = read(s);
        }
        assert!(read("FN:Rosa\nEND:VCARD").is_empty());
    }
}
