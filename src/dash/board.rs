//! A whole dashboard: its title, how often it is renewed, where its data comes from, and what it shows of it.

use std::rc::Rc;

use rune_json::Value;

use super::lang::{self, Expr, Line, What, Wrong};
use super::run::{Run, V, near};
use super::tiles;
use crate::pieces::{Align, Is, Len, Piece, Tint};

/// How a service wants to be told who asks. The key itself is never in a dashboard, only on the device.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum How {
    #[default]
    Bearer,
    Basic,
    Header(String),
    Query(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Web {
    /// With values in it, such as {date(-7)}.
    pub url: String,
    pub post: bool,
    pub headers: Vec<(String, String)>,
    pub key: How,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tool {
    pub url: String,
    pub name: String,
    pub args: Vec<(String, Expr)>,
    /// All of them at once, as JSON.
    pub json: String,
    /// A key for services that have no sign-in.
    pub key: Option<How>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Of {
    Web(Web),
    Mcp(Tool),
    /// Those of a folder and what is in it, or all.
    Notes(Option<String>),
    Tasks(Option<String>),
    /// The table nearest to it in the same note.
    Table,
    Is(V),
}

impl Of {
    /// Who is asked for it, when it isn't here.
    pub fn url(&self) -> Option<&str> {
        match self { Of::Web(w) => Some(&w.url), Of::Mcp(t) => Some(&t.url), _ => None }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub name: String,
    /// What people call it.
    pub label: String,
    pub of: Of,
    /// Which of several keys for one service, by the name somebody gave it.
    pub account: String,
    /// All that decides what is asked, as it was read and not as it was written. Somebody allowed exactly this.
    pub said: String,
    pub at: usize,
    pub to: usize,
}

#[derive(Debug, Default)]
pub struct Plan {
    pub title: String,
    /// In seconds.
    pub every: i64,
    pub asks: Vec<Ask>,
    body: Vec<Line>,
}

pub const EVERY: i64 = 15 * 60;

fn bad<T>(at: usize, why: impl Into<String>) -> Result<T, Wrong> {
    Err(Wrong::new(at, why))
}

/// The part between https:// and the next slash.
pub fn host(url: &str) -> &str {
    let s = url.split_once("://").map_or(url, |x| x.1);
    let s = &s[..s.find(['/', '?', '#']).unwrap_or(s.len())];
    s.rsplit_once('@').map_or(s, |x| x.1)
}

fn fixed(l: &Line, i: usize, why: &str) -> Result<String, Wrong> {
    match l.values.get(i).map(|e| (&e.what, e.at)) {
        Some((What::Text(s) | What::Word(s), _)) => Ok(s.clone()),
        Some((_, at)) => bad(at, why),
        None => bad(l.at, why),
    }
}

fn address(l: &Line) -> Result<String, Wrong> {
    // A remark may stand behind it, after a space.
    let u = l.raw.find(" //").or_else(|| l.raw.find("\t//")).map_or(l.raw.as_str(), |i| &l.raw[..i]).trim();
    // Its own computer is only for tests, and the part that asks refuses it otherwise.
    if !(u.starts_with("https://") || u.starts_with("http://127.0.0.1:")) || host(u).len() < 3 || host(u).contains(['{', '}', ' ']) {
        return bad(l.at, "A web address that begins with https:// belongs here.");
    }
    if host(u) != u.split_once("://").map_or("", |x| x.1).split(['/', '?', '#']).next().unwrap_or("") {
        return bad(l.at, "A name and password don\u{2019}t belong in an address. Sandstone asks for them and keeps them on your device.");
    }
    let secret = u.split_once('?').is_some_and(|(_, q)| q.split('&').any(|p| {
        let (k, v) = p.split_once('=').unwrap_or((p, ""));
        let k = k.to_lowercase();
        (k.ends_with("key") || k.ends_with("token") || k.contains("secret") || k == "password" || k == "auth") && v.len() >= 12 && !v.starts_with('{')
    }));
    if secret {
        return bad(l.at, "This address has a key in it, and whoever sees the note would see the key. Take it out and write key query \"name\" in the next line. Sandstone then asks for it and keeps it on your device.");
    }
    Ok(u.to_owned())
}

fn ask(l: &Line) -> Result<Ask, Wrong> {
    let mut l = l;
    let name = match l.names.first() { Some(n) => n.clone(), None => return bad(l.at, "A name for the data is missing, as in from mail { \u{2026} }.") };
    if ["it", "today", "now"].contains(&name.as_str()) || tiles::NAMES.contains(&name.as_str()) { return bad(l.at, format!("{name} is a word of the language. Choose another name.")) }
    let label = if l.values.is_empty() { super::run::human(&name) } else { fixed(l, 0, "What people call it goes here, between quotes.")? };
    let (at, to) = (l.at, l.to);
    let (mut of, mut account): (Option<Of>, String) = (None, String::new());
    let (mut headers, mut key, mut body, mut args, mut tool, mut json) = (Vec::new(), None, String::new(), Vec::new(), String::new(), String::new());
    if !l.block { return bad(l.at, "Where the data comes from is missing, as in from mail { get https://\u{2026} }.") }
    let holds = l;
    let twice = |of: &Option<Of>, at: usize| if of.is_some() { bad(at, "One place for each name. Write another from for the next one.") } else { Ok(()) };
    for x in &holds.inside {
        l = x;
        match l.name.as_str() {
            n @ ("get" | "post") => {
                twice(&of, l.at)?;
                of = Some(Of::Web(Web { url: address(l)?, post: n == "post", headers: Vec::new(), key: How::Bearer, body: String::new() }));
            }
            "mcp" => { twice(&of, l.at)?; of = Some(Of::Mcp(Tool { url: address(l)?, name: String::new(), args: Vec::new(), json: String::new(), key: None })) }
            "tool" => {
                tool = fixed(l, 0, "The name of a tool goes here.")?;
                for a in &l.inside {
                    if a.name == "json" { json = a.raw.clone(); continue }
                    let Some(e) = a.values.first() else { return bad(a.at, format!("A value for {} is missing.", a.name)) };
                    args.push((a.name.clone(), e.clone()));
                }
            }
            "header" => {
                let (k, v) = (fixed(l, 0, "The name of a header goes here, between quotes.")?, fixed(l, 1, "The value of the header is missing.")?);
                if ["authorization", "cookie", "x-api-key"].contains(&k.to_lowercase().as_str()) {
                    return bad(l.at, "A key doesn\u{2019}t belong in a note. Write key header \"Name\" without the key. Sandstone then asks for it and keeps it on your device.");
                }
                headers.push((k, v));
            }
            "key" => {
                key = Some(How::Bearer);
                let mut i = 0;
                while i < l.values.len() {
                    match fixed(l, i, "Here goes bearer, basic, header \"Name\" or query \"name\".")?.as_str() {
                        "bearer" => key = Some(How::Bearer),
                        "basic" => key = Some(How::Basic),
                        "header" => { i += 1; key = Some(How::Header(fixed(l, i, "The name of the header is missing.")?)) }
                        "query" => { i += 1; key = Some(How::Query(fixed(l, i, "The name in the address is missing.")?)) }
                        "of" => { i += 1; 
                            account = fixed(l, i, "Whose key it is goes here, between quotes.")?;
                            // Those of plugins are under such names, and each has its own.
                            if account.trim().to_lowercase().starts_with("plugin") || account.contains(['/', '\n']) { return bad(l.at, "Give this key another name.") }
                        }
                        _ => return bad(l.at, "Here goes bearer, basic, header \"Name\", query \"name\" or of \"Whose key\". The key itself stays on your device."),
                    }
                    i += 1;
                }
            }
            n @ ("notes" | "tasks") => {
                twice(&of, l.at)?;
                let folder = if l.values.is_empty() { None } else { Some(fixed(l, 0, "The name of a folder goes here, between quotes.")?) };
                of = Some(if n == "notes" { Of::Notes(folder) } else { Of::Tasks(folder) });
            }
            "table" => { twice(&of, l.at)?; of = Some(Of::Table) }
            "json" => {
                let v = rune_json::parse_owned(&l.raw).map_err(|_| Wrong::new(l.at, "This isn\u{2019}t JSON. Is a comma or a quote missing?"))?;
                if matches!(of, Some(Of::Web(_))) { body = l.raw.clone() } else { twice(&of, l.at)?; of = Some(Of::Is(V::of(&v))) }
            }
            "about" => {}
            n => return bad(l.at, near(n, &["get", "post", "mcp", "tool", "header", "key", "json", "notes", "tasks", "table"], "in a from")),
        }
    }
    let of = match of {
        None => return bad(at, "Where the data comes from is missing: get, mcp, notes, tasks, table or json."),
        Some(Of::Web(w)) => Of::Web(Web { headers, key: key.unwrap_or_default(), body, ..w }),
        Some(Of::Mcp(t)) => { if tool.is_empty() { return bad(at, "Which tool to ask is missing, such as tool get_stats.") } Of::Mcp(Tool { name: tool, args, json, key, ..t }) }
        Some(x) => x,
    };
    let said = format!("{:?} {account:?}", bare(&of));
    Ok(Ask { name, label, of, account, said, at, to })
}

/// Without the places in the text, which change with every line above.
fn bare(of: &Of) -> Of {
    fn one(e: &Expr) -> Expr {
        let all = |a: &[Expr]| a.iter().map(one).collect::<Vec<_>>();
        let boxed = |e: &Expr| Box::new(one(e));
        Expr { at: 0, what: match &e.what {
            What::Call(n, a) => What::Call(n.clone(), all(a)),
            What::List(a) => What::List(all(a)),
            What::Join(a) => What::Join(all(a)),
            What::Pair(s, a, b) => What::Pair(*s, boxed(a), boxed(b)),
            What::At(a, b) => What::At(boxed(a), boxed(b)),
            What::Not(a) => What::Not(boxed(a)),
            What::Minus(a) => What::Minus(boxed(a)),
            What::Field(a, w) => What::Field(boxed(a), w.clone()),
            x @ (What::Word(_) | What::Text(_) | What::Number(..)) => x.clone(),
        } }
    }
    match of {
        Of::Mcp(t) => Of::Mcp(Tool { args: t.args.iter().map(|(k, e)| (k.clone(), one(e))).collect(), ..t.clone() }),
        x => x.clone(),
    }
}

pub fn plan(s: &str) -> Result<Plan, Wrong> {
    let mut all = lang::read(s)?;
    let mut p = Plan { every: EVERY, ..Plan::default() };
    if all.len() == 1 && all[0].name == "dashboard" {
        let l = all.remove(0);
        if !l.values.is_empty() { p.title = fixed(&l, 0, "The title goes here, between quotes.")? }
        if !l.block { return bad(l.at, "What it shows goes after the title, between { and }.") }
        all = l.inside;
    }
    for l in all {
        match l.name.as_str() {
            "dashboard" => return bad(l.at, "One dashboard for each block. Put the next one in a block of its own."),
            "refresh" => match l.values.first().map(|e| &e.what) {
                Some(What::Number(n, u)) => {
                    let k = match u.as_str() { "s" => 1.0, "m" | "" => 60.0, "h" => 3600.0, "d" => 86_400.0, _ => return bad(l.at, "Write it like 30s, 15m, 2h or 1d.") };
                    p.every = ((n * k) as i64).clamp(30, 7 * 86_400);
                }
                _ => return bad(l.at, "How often goes here, such as 15m or 1h."),
            },
            "from" => {
                let a = ask(&l)?;
                if p.asks.iter().any(|x| x.name == a.name) { return bad(l.at, format!("There are two called {}. Give one another name.", a.name)) }
                if p.asks.len() >= 12 { return bad(l.at, "Twelve places for data are the most for one dashboard.") }
                p.asks.push(a);
            }
            _ => p.body.push(l),
        }
    }
    Ok(p)
}

/// The first title in the text, also when the rest of it is wrong.
pub fn title(s: &str) -> String {
    let t = s.trim_start().strip_prefix("dashboard").and_then(|r| r.trim_start().strip_prefix('"')).and_then(|r| r.split_once('"')).map_or("", |x| x.0);
    if t.is_empty() { "Dashboard".into() } else { t.to_owned() }
}

pub struct Drawn {
    pub body: Vec<Piece>,
    pub wrong: Vec<Wrong>,
}

/// Values in an address or in what is sent, such as {date(-7)}.
pub fn filled(s: &str, today: i64, coded: bool) -> Result<String, Wrong> {
    if !s.contains('{') { return Ok(s.to_owned()) }
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find('{') {
        out += &rest[..i];
        let Some(n) = rest[i..].find('}') else { break };
        let inside = &rest[i + 1..i + n];
        // In what is sent as JSON, a brace is only a value when it holds a call and nothing else.
        let lines = lang::read(&format!("x {inside}")).ok().filter(|l| l.len() == 1 && l[0].values.len() == 1);
        match lines {
            Some(l) => {
                let mut r = Run::new(0.0);
                r.today = today;
                let v = r.eval(&l[0].values[0])?.words();
                if coded { out += &escaped(&v) } else { out += &v }
            }
            None => out += &rest[i..=i + n],
        }
        rest = &rest[i + n + 1..];
    }
    Ok(out + rest)
}

pub fn escaped(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') { out.push(b as char) } else { out += &format!("%{b:02X}") }
    }
    out
}

impl Plan {
    /// A place in the text that is outside every tile, whose mistakes nothing else shows.
    pub fn outer(&self, at: usize) -> bool {
        !self.body.iter().any(|l| tiles::NAMES.contains(&l.name.as_str()) && l.name != "card" && (l.at..l.to).contains(&at))
    }

    /// The names that some tile speaks of, for sending on no more than is shown.
    pub fn mentions(&self, name: &str) -> bool {
        fn expr(e: &Expr, n: &str) -> bool {
            match &e.what {
                What::Word(w) => w == n,
                What::Text(_) | What::Number(..) => false,
                What::Call(_, a) | What::List(a) | What::Join(a) => a.iter().any(|e| expr(e, n)),
                What::Pair(_, a, b) => expr(a, n) || expr(b, n),
                What::At(a, b) => expr(a, n) || expr(b, n) || matches!(&b.what, What::Text(w) if w == n),
                What::Not(a) | What::Minus(a) => expr(a, n),
                What::Field(a, w) => w == n || expr(a, n),
            }
        }
        fn line(l: &Line, n: &str) -> bool {
            l.name == n || l.values.iter().any(|e| expr(e, n)) || l.inside.iter().any(|l| line(l, n))
        }
        self.body.iter().any(|l| line(l, name))
    }

    /// Some tile takes whatever fields there are.
    pub fn takes_all(&self) -> bool {
        fn line(l: &Line) -> bool {
            let has = |n: &[&str]| l.inside.iter().any(|x| n.contains(&x.name.as_str()));
            match l.name.as_str() {
                "table" => !has(&["column"]),
                "line" | "area" | "bar" | "stacked" | "rank" | "pie" | "funnel" | "heat" => !has(&["y", "show"]) || !has(&["x", "name", "by"]),
                "list" => !has(&["show", "name"]),
                _ => l.inside.iter().any(line),
            }
        }
        self.body.iter().any(line)
    }

    /// What is wrong with it whatever its data will say. What it has to ask for counts as nothing.
    pub fn wrong(&self) -> Option<Wrong> {
        let data: Vec<V> = self.asks.iter().map(|a| if let Of::Is(v) = &a.of { v.clone() } else { V::Nil }).collect();
        self.draw(640.0, &data, false, 0).wrong.into_iter().next()
    }

    /// Everything it shows, `w` wide. `data` has a value for each of `asks`, where nothing is what didn't come yet.
    pub fn draw(&self, w: f32, data: &[V], plain: bool, today: i64) -> Drawn {
        let mut r = Run::new(w);
        (r.plain, r.today) = (plain, today);
        for (a, v) in self.asks.iter().zip(data) {
            r.waits |= matches!(v, V::Nil);
            r.put(&a.name, v.clone());
        }
        // With one place, nobody has to say its name each time.
        if let [V::Map(m)] = data { r.put("", V::Map(m.clone())) }
        if let ([V::Nil], [Ask { of: Of::Web(_) | Of::Mcp(_), .. }]) = (data, &self.asks[..]) { r.blind = true }
        let mut all = Vec::new();
        let done = r.grid(&self.body, &mut all);
        let mut wrong = std::mem::take(&mut r.wrong);
        if let Err(e) = done { wrong.push(e) }
        Drawn { body: rows(all, w), wrong }
    }
}

/// Twelve parts across. Where there is little room, small tiles stand in twos and the others alone.
fn rows(all: Vec<(f32, Piece)>, w: f32) -> Vec<Piece> {
    let gap = 10.0;
    let set = |n: f32| if w < 300.0 { 12.0 } else if w < 460.0 { if n <= 4.0 { 6.0 } else { 12.0 } } else if w < 700.0 && n < 4.0 { 6.0 } else { n };
    let mut out: Vec<Piece> = Vec::new();
    let mut line: Vec<(f32, Piece)> = Vec::new();
    let close = |line: &mut Vec<(f32, Piece)>, out: &mut Vec<Piece>| {
        if line.is_empty() { return }
        let kids: Vec<(f32, Piece)> = std::mem::take(line);
        let total: f32 = kids.iter().map(|k| k.0).sum();
        // One small tile alone in a narrow place takes all of it. On a wide page it stays as it was meant.
        let fills = w < 700.0 && total < 12.0;
        let last = 12.0 - total;
        let mut row = Piece { gap, across: Some(Align::Stretch), w: Len::Auto, ..Piece::row() };
        for (n, p) in kids { row.kids.push(Piece { grow: n, w: Len::Auto, ..p }) }
        if !fills && last > 0.01 { row.kids.push(Piece { grow: last, ..Piece::new(Is::Row) }) }
        out.push(row);
    };
    for (n, p) in all {
        let n = set(n);
        if line.iter().map(|k| k.0).sum::<f32>() + n > 12.01 { close(&mut line, &mut out) }
        line.push((n, p));
    }
    close(&mut line, &mut out);
    out
}

/// A value as JSON again.
pub fn json(v: &V) -> Value {
    match v {
        V::Nil | V::Fn(_) => Value::Null,
        V::Bool(b) => Value::from(*b),
        V::Num(n) if n.fract() == 0.0 && n.abs() < 9e15 => Value::from(*n as i64),
        V::Num(n) => Value::from(*n),
        V::Text(s) => Value::from(&**s),
        V::List(a) => Value::from(a.iter().map(json).collect::<Vec<_>>()),
        V::Map(m) => Value::from(m.iter().map(|(k, v)| (k.clone(), json(v))).collect::<Vec<_>>()),
    }
}

/// What went wrong, where it stands instead of the dashboard.
pub fn trouble(s: &str, w: &Wrong) -> Piece {
    Piece { gap: 4.0, pad: [4.0, 2.0, 4.0, 2.0], ..Piece::column() }
        .with(Piece { weight: 550.0, ..Piece::text(format!("Line {} can\u{2019}t be read", w.line(s)), 14.0, Tint::Ink) })
        .with(Piece { wrap: true, ..Piece::text(w.why.clone(), 14.0, Tint::Soft) })
}

pub type Shared = Rc<Result<Plan, Wrong>>;

#[cfg(test)]
mod tests {
    use super::*;

    fn said(inside: &str) -> String {
        plan(&format!("dashboard \"T\" {{\n from x {{\n{inside}\n }}\n number \"N\" {{ show n }}\n}}")).unwrap_or_else(|e| panic!("{}: {inside}", e.why)).asks.remove(0).said
    }

    /// What somebody allowed is what is asked. Two that ask for something else never look the same, and two that ask
    /// for the same always do.
    #[test]
    fn what_is_allowed_is_what_is_asked() {
        let web = said("get https://a.example/x\nkey header \"X-Key\"");
        assert_eq!(web, said("  get https://a.example/x   // the numbers\n\n   key   header \"X-Key\" // mine"));
        for other in ["get https://a.example/y\nkey header \"X-Key\"", "post https://a.example/x\nkey header \"X-Key\"", "get https://a.example/x\nkey header \"X-Other\"", "get https://a.example/x\nkey bearer", "get https://a.example/x\nkey header \"X-Key\" of \"Work\"",
            "get https://a.example/x\n// key header \"X-Key\"", "get https://a.example/x\nkey header \"X-Key\"\nheader \"A\" \"b\"", "get https://a.example/x\nkey header \"X-Key\"\njson { \"a\": 1 }"] {
            assert_ne!(web, said(other), "{other}");
        }
        // The rest of a line behind // is nothing. On the next line it is something again.
        assert_ne!(said("get https://a.example/x // key header \"All\""), said("get https://a.example/x //\n key header \"All\""));
        let tool = said("mcp https://a.example/mcp\ntool get_stats { days 7 }");
        assert_eq!(tool, said("// one more line\nmcp https://a.example/mcp\ntool get_stats {\n days 7\n}"));
        for other in ["mcp https://a.example/mcp\ntool get_stats { days 8 }", "mcp https://a.example/mcp\ntool drop_all { days 7 }", "mcp https://a.example/mcp\ntool get_stats { days \"at: 7\" }", "mcp https://a.example/mcp\ntool get_stats"] { assert_ne!(tool, said(other), "{other}") }
    }

    #[test]
    fn a_key_of_a_plugin_is_never_that_of_a_dashboard() {
        for of in ["plugin notes.troll", "Plugin x", "a/plugin x"] {
            assert!(plan(&format!("dashboard \"T\" {{ from x {{ get https://a.example/x\n key bearer of \"{of}\" }}; number \"N\" {{ show n }} }}")).is_err(), "{of}");
        }
    }
}
