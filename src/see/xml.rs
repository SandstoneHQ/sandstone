//! Just enough XML for the files of Word, Excel, PowerPoint and LibreOffice: names without their prefix, attributes,
//! and the words between them. It never fails; what makes no sense is left out.

use crate::bring::html::entities;

pub enum Bit<'a> {
    Open(&'a str, &'a str),
    /// Also after one that closes itself.
    Close(&'a str),
    Words(String),
}

/// The name without what is before its colon.
fn bare(s: &str) -> &str {
    s.rsplit(':').next().unwrap_or(s)
}

/// Goes through all of it, in order.
pub fn walk<'a>(mut s: &'a str, mut f: impl FnMut(Bit<'a>)) {
    while let Some(at) = s.find('<') {
        if at > 0 {
            f(Bit::Words(entities(&s[..at])));
        }
        s = &s[at..];
        if let Some(r) = s.strip_prefix("<!--") {
            s = r.find("-->").map_or("", |e| &r[e + 3..]);
            continue;
        }
        if let Some(r) = s.strip_prefix("<![CDATA[") {
            let e = r.find("]]>").unwrap_or(r.len());
            f(Bit::Words(r[..e].to_owned()));
            s = r.get(e + 3..).unwrap_or("");
            continue;
        }
        // A `>` can stand inside the quotes of an attribute.
        let mut quote = None;
        let Some(end) = s.bytes().position(|c| match quote {
            Some(q) => {
                if c == q { quote = None }
                false
            }
            None if c == b'"' || c == b'\'' => {
                quote = Some(c);
                false
            }
            None => c == b'>',
        }) else { return };
        let tag = &s[1..end];
        s = &s[end + 1..];
        if tag.starts_with(['?', '!']) {
            continue;
        }
        if let Some(name) = tag.strip_prefix('/') {
            f(Bit::Close(bare(name.trim())));
            continue;
        }
        let shut = tag.ends_with('/');
        let tag = tag.trim_end_matches('/');
        let (name, rest) = tag.split_once(|c: char| c.is_ascii_whitespace()).unwrap_or((tag, ""));
        f(Bit::Open(bare(name), rest));
        if shut {
            f(Bit::Close(bare(name)));
        }
    }
}

/// The value of an attribute, whatever its prefix.
pub fn attr(tag: &str, name: &str) -> Option<String> {
    let mut s = tag;
    loop {
        let (k, r) = s.split_once('=')?;
        let r = r.trim_start();
        let q = r.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let (v, rest) = r[1..].split_once(q)?;
        if bare(k.trim()) == name {
            return Some(entities(v));
        }
        s = rest;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_attributes_and_words() {
        let mut out = String::new();
        walk("<?xml v='1'?><w:p a=\"x > y\"><w:t w:val='1 &amp; 2'>A &lt; B</w:t><br/><!-- no --></w:p><cut", |b| match b {
            Bit::Open(n, a) => out += &format!("[{n} {}]", attr(a, "val").unwrap_or_default()),
            Bit::Close(n) => out += &format!("[/{n}]"),
            Bit::Words(w) => out += &w,
        });
        assert_eq!(out, "[p ][t 1 & 2]A < B[/t][br ][/br][/p]");
    }

    #[test]
    fn anything_at_all_comes_to_an_end() {
        let bits = ["<", ">", "\"", "'", "a", "=", "/", " ", "<!--", "-->", "<![CDATA[", "]]>", "&", "\u{e9}", ":"];
        let mut seed = 7_usize;
        for _ in 0..4000 {
            let s: String = (0..14).map(|_| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                bits[(seed >> 33) % bits.len()]
            }).collect();
            walk(&s, |b| if let Bit::Open(_, a) = b { attr(a, "a"); });
        }
    }
}
