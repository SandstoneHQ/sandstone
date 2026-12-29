//! JSON, as small as it can be, so that a plugin needs nothing else.

use std::fmt::Write;

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Json {
    #[default]
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    List(Vec<Json>),
    /// In the order it was written.
    Map(Vec<(String, Json)>),
}

static NOTHING: Json = Json::Null;

impl Json {
    /// `None` when it isn't JSON.
    pub fn parse(s: &str) -> Option<Json> {
        let mut r = Reader { b: s.as_bytes(), at: 0 };
        let v = r.value(0)?;
        r.space();
        (r.at == r.b.len()).then_some(v)
    }

    pub fn map() -> Json {
        Json::Map(Vec::new())
    }

    /// Sets a field, and gives it back to go on with.
    pub fn with(mut self, key: &str, v: impl Into<Json>) -> Json {
        self.set(key, v);
        self
    }

    pub fn set(&mut self, key: &str, v: impl Into<Json>) {
        if !matches!(self, Json::Map(_)) {
            *self = Json::map();
        }
        if let Json::Map(m) = self {
            let v = v.into();
            match m.iter_mut().find(|x| x.0 == key) {
                Some(x) => x.1 = v,
                None => m.push((key.to_owned(), v)),
            }
        }
    }

    /// A field, or `Null` where there is none, so that `v.get("a").get("b")` never fails.
    pub fn get(&self, key: &str) -> &Json {
        if let Json::Map(m) = self { m.iter().find(|x| x.0 == key).map_or(&NOTHING, |x| &x.1) } else { &NOTHING }
    }

    pub fn at(&self, i: usize) -> &Json {
        self.list().get(i).unwrap_or(&NOTHING)
    }

    pub fn list(&self) -> &[Json] {
        if let Json::List(l) = self { l } else { &[] }
    }

    pub fn fields(&self) -> &[(String, Json)] {
        if let Json::Map(m) = self { m } else { &[] }
    }

    /// The words, or none.
    pub fn str(&self) -> &str {
        if let Json::Str(s) = self { s } else { "" }
    }

    /// The number, or 0. A number written as words counts too.
    pub fn num(&self) -> f64 {
        match self {
            Json::Num(n) => *n,
            Json::Str(s) => s.trim().parse().unwrap_or(0.0),
            Json::Bool(true) => 1.0,
            _ => 0.0,
        }
    }

    pub fn is(&self) -> bool {
        matches!(self, Json::Bool(true))
    }

    pub fn there(&self) -> bool {
        *self != Json::Null
    }

    fn write(&self, out: &mut String) {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Json::Num(n) if !n.is_finite() => out.push_str("null"),
            Json::Num(n) => drop(write!(out, "{n}")),
            Json::Str(s) => quoted(s, out),
            Json::List(l) => {
                out.push('[');
                for (i, v) in l.iter().enumerate() {
                    if i > 0 { out.push(',') }
                    v.write(out);
                }
                out.push(']');
            }
            Json::Map(m) => {
                out.push('{');
                for (i, (k, v)) in m.iter().enumerate() {
                    if i > 0 { out.push(',') }
                    quoted(k, out);
                    out.push(':');
                    v.write(out);
                }
                out.push('}');
            }
        }
    }
}

impl std::fmt::Display for Json {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut s = String::new();
        self.write(&mut s);
        f.write_str(&s)
    }
}

fn quoted(s: &str, out: &mut String) {
    out.push('"');
    if !s.bytes().any(|c| c < 0x20 || matches!(c, b'"' | b'\\')) {
        out.push_str(s);
        out.push('"');
        return;
    }
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => drop(write!(out, "\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
}

macro_rules! from {
    ($($t:ty => $f:expr),* $(,)?) => { $(impl From<$t> for Json { fn from(v: $t) -> Json { $f(v) } })* };
}

from! {
    bool => Json::Bool, f64 => Json::Num, String => Json::Str,
    f32 => |v| Json::Num(f64::from(v)), i32 => |v| Json::Num(f64::from(v)), u32 => |v| Json::Num(f64::from(v)),
    i64 => |v| Json::Num(v as f64), usize => |v| Json::Num(v as f64), &str => |v: &str| Json::Str(v.to_owned()),
    &String => |v: &String| Json::Str(v.clone()),
}

impl<T: Into<Json>> From<Vec<T>> for Json {
    fn from(v: Vec<T>) -> Json {
        Json::List(v.into_iter().map(Into::into).collect())
    }
}

impl<T: Into<Json>> From<Option<T>> for Json {
    fn from(v: Option<T>) -> Json {
        v.map_or(Json::Null, Into::into)
    }
}

struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn space(&mut self) {
        while self.b.get(self.at).is_some_and(|c| matches!(c, b' ' | b'\n' | b'\r' | b'\t')) { self.at += 1 }
    }

    fn eat(&mut self, c: u8) -> Option<()> {
        self.space();
        (self.b.get(self.at) == Some(&c)).then(|| self.at += 1)
    }

    fn word(&mut self, w: &str, v: Json) -> Option<Json> {
        self.b[self.at..].starts_with(w.as_bytes()).then(|| {
            self.at += w.len();
            v
        })
    }

    fn value(&mut self, deep: usize) -> Option<Json> {
        self.space();
        if deep > 100 { return None }
        match *self.b.get(self.at)? {
            b'n' => self.word("null", Json::Null),
            b't' => self.word("true", Json::Bool(true)),
            b'f' => self.word("false", Json::Bool(false)),
            b'"' => self.string().map(Json::Str),
            b'[' => {
                self.at += 1;
                let mut l = Vec::new();
                if self.eat(b']').is_some() { return Some(Json::List(l)) }
                loop {
                    l.push(self.value(deep + 1)?);
                    if self.eat(b']').is_some() { return Some(Json::List(l)) }
                    self.eat(b',')?;
                }
            }
            b'{' => {
                self.at += 1;
                let mut m = Vec::new();
                if self.eat(b'}').is_some() { return Some(Json::Map(m)) }
                loop {
                    self.space();
                    let k = self.string()?;
                    self.eat(b':')?;
                    m.push((k, self.value(deep + 1)?));
                    if self.eat(b'}').is_some() { return Some(Json::Map(m)) }
                    self.eat(b',')?;
                }
            }
            _ => {
                let from = self.at;
                while self.b.get(self.at).is_some_and(|c| matches!(c, b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')) { self.at += 1 }
                std::str::from_utf8(&self.b[from..self.at]).ok()?.parse().ok().map(Json::Num)
            }
        }
    }

    fn four(&mut self) -> Option<u32> {
        let n = u32::from_str_radix(std::str::from_utf8(self.b.get(self.at..self.at + 4)?).ok()?, 16).ok()?;
        self.at += 4;
        Some(n)
    }

    fn string(&mut self) -> Option<String> {
        (self.b.get(self.at) == Some(&b'"')).then_some(())?;
        self.at += 1;
        let mut out = Vec::new();
        loop {
            match *self.b.get(self.at)? {
                b'"' => {
                    self.at += 1;
                    return String::from_utf8(out).ok();
                }
                b'\\' => {
                    self.at += 2;
                    let c = match *self.b.get(self.at - 1)? {
                        b'n' => '\n',
                        b't' => '\t',
                        b'r' => '\r',
                        b'b' => '\u{8}',
                        b'f' => '\u{c}',
                        b'u' => {
                            let a = self.four()?;
                            if (0xd800..0xdc00).contains(&a) && self.b.get(self.at..self.at + 2) == Some(b"\\u") {
                                self.at += 2;
                                let b = self.four()?;
                                char::from_u32(0x10000 + ((a - 0xd800) << 10) + (b.wrapping_sub(0xdc00) & 0x3ff)).unwrap_or('\u{fffd}')
                            } else {
                                char::from_u32(a).unwrap_or('\u{fffd}')
                            }
                        }
                        c @ (b'"' | b'\\' | b'/') => c as char,
                        _ => return None,
                    };
                    out.extend(c.encode_utf8(&mut [0; 4]).as_bytes());
                }
                // Most of it is just letters, so they are taken all at once.
                _ => {
                    let rest = &self.b[self.at..];
                    let n = rest.iter().position(|c| matches!(c, b'"' | b'\\')).unwrap_or(rest.len());
                    out.extend_from_slice(&rest[..n]);
                    self.at += n;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Json;

    #[test]
    fn it_comes_back_as_it_was() {
        for s in [r#"{"a":[1,-2.5,true,null,"x\"y\n\u00e9"],"b":{}}"#, "[]", "\"\\ud83d\\ude00\"", "1e3", " [ 1 , 2 ] "] {
            let v = Json::parse(s).unwrap();
            assert_eq!(Json::parse(&v.to_string()), Some(v), "{s}");
        }
        for s in ["", "{", "[1,]", "{\"a\"}", "nul", "\"\\x\"", "1 2", "\"a"] { assert_eq!(Json::parse(s), None, "{s}") }
        let v = Json::map().with("n", 3).with("w", "hi").with("n", 4);
        assert_eq!((v.get("n").num(), v.get("w").str(), v.get("no").get("deeper").str(), v.to_string().as_str()), (4.0, "hi", "", r#"{"n":4,"w":"hi"}"#));
    }
}
