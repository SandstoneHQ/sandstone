//! Works out what a dashboard shows: its lines, with the data that came, become pieces. It only reckons. It reads no
//! note, asks nobody anything and can't go on forever.

use std::rc::Rc;

use rune_json::Value;

use super::lang::{Expr, Line, Sign, What, Wrong};
use super::tiles;
use crate::pieces::number::Format;
use crate::pieces::{self, Align, Is, Len, Piece, Tint};

#[derive(Clone, Debug, Default)]
pub enum V {
    #[default]
    Nil,
    Bool(bool),
    Num(f64),
    Text(Rc<str>),
    List(Rc<Vec<V>>),
    Map(Rc<Vec<(String, V)>>),
    Fn(Rc<(Vec<String>, Expr)>),
}

impl PartialEq for V {
    fn eq(&self, o: &V) -> bool {
        match (self, o) {
            (V::Nil, V::Nil) => true,
            (V::Bool(a), V::Bool(b)) => a == b,
            (V::Num(a), V::Num(b)) => a == b,
            (V::Text(a), V::Text(b)) => a == b,
            // Some services write numbers as text.
            (V::Text(a), V::Num(b)) | (V::Num(b), V::Text(a)) => a.trim().parse() == Ok(*b),
            (V::List(_), V::List(_)) | (V::Map(_), V::Map(_)) => same(self, o, 0, &mut 5000),
            _ => false,
        }
    }
}

/// Lists that hold the same list many times over are small to keep and endless to go through, so there is an end to it.
fn same(a: &V, b: &V, deep: usize, left: &mut usize) -> bool {
    if *left == 0 || deep > 100 { return false }
    *left -= 1;
    match (a, b) {
        (V::List(a), V::List(b)) => Rc::ptr_eq(a, b) || a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| same(a, b, deep + 1, left)),
        (V::Map(a), V::Map(b)) => Rc::ptr_eq(a, b) || a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| a.0 == b.0 && same(&a.1, &b.1, deep + 1, left)),
        (V::List(_) | V::Map(_), _) | (_, V::List(_) | V::Map(_)) => false,
        _ => a == b,
    }
}

impl V {
    pub fn text(s: impl AsRef<str>) -> V {
        V::Text(s.as_ref().into())
    }

    pub fn of(v: &Value) -> V {
        match v {
            Value::Null => V::Nil,
            Value::Bool(b) => V::Bool(*b),
            Value::String(s) => V::text(s),
            Value::Array(a) => V::List(Rc::new(a.iter().map(V::of).collect())),
            Value::Object(o) => V::Map(Rc::new(o.iter().take(FIELDS).map(|(k, v)| (k.to_string(), V::of(v))).collect())),
            v => v.as_f64().map_or(V::Nil, V::Num),
        }
    }

    /// As a number, if it is one. Text such as "12.5" or "42%" is, because services write numbers that way.
    pub fn num(&self) -> Option<f64> {
        match self {
            V::Num(n) => Some(*n),
            V::Bool(b) => Some(f64::from(u8::from(*b))),
            V::Text(s) => {
                let s = s.trim();
                if s.len() > 60 { return None }
                let (s, k) = s.strip_suffix('%').map_or((s, 1.0), |s| (s, 0.01));
                s.replace(',', "").parse::<f64>().ok().filter(|n| n.is_finite()).map(|n| n * k)
            }
            _ => None,
        }
    }

    pub fn yes(&self) -> bool {
        match self {
            V::Nil => false,
            V::Bool(b) => *b,
            V::Num(n) => *n != 0.0,
            V::Text(s) => !s.is_empty(),
            V::List(a) => !a.is_empty(),
            V::Map(_) | V::Fn(_) => true,
        }
    }

    /// In words, and no more of them than somebody could read.
    pub fn words(&self) -> String {
        self.told(TEXT).0
    }

    /// Up to about so many letters, and how many values that took.
    fn told(&self, most: usize) -> (String, usize) {
        fn go(v: &V, deep: usize, most: usize, out: &mut String, seen: &mut usize) {
            *seen += 1;
            if *seen > 5000 || deep > 100 || out.len() > most { return }
            let mut each = |all: &mut dyn Iterator<Item = &V>, bare: bool| for (i, v) in all.enumerate() {
                if *seen > 5000 || out.len() > most { return }
                let n = out.len();
                if if bare { i > 0 } else { !out.is_empty() && !out.ends_with(", ") } { out.push_str(", ") }
                let full = out.len();
                go(v, deep + 1, most, out, seen);
                if !bare && out.len() == full { out.truncate(n) }
            };
            match v {
                V::Nil | V::Fn(_) => {}
                V::Bool(b) => out.push_str(if *b { "Yes" } else { "No" }),
                V::Num(n) => out.push_str(&Format::Plain.write(*n)),
                V::Text(s) => out.push_str(if s.len() > most { &s[..(0..=most).rev().find(|i| s.is_char_boundary(*i)).unwrap_or(0)] } else { s }),
                V::List(a) => each(&mut a.iter(), true),
                V::Map(m) => each(&mut m.iter().map(|x| &x.1), false),
            }
        }
        let (mut out, mut seen) = (String::new(), 0);
        go(self, 0, most, &mut out, &mut seen);
        (out, seen)
    }

    /// So many lists stand in each other, or more than `most`. Goes through at most `left` of them.
    fn tall(&self, most: usize, left: &mut usize) -> usize {
        let mut each = |all: &mut dyn Iterator<Item = &V>| {
            let mut out = 1;
            for v in all.filter(|v| matches!(v, V::List(_) | V::Map(_))) {
                if out > most || *left == 0 { break }
                *left -= 1;
                out = out.max(1 + v.tall(most.saturating_sub(1), left));
            }
            out
        };
        match self { V::List(a) => each(&mut a.iter()), V::Map(m) => each(&mut m.iter().map(|x| &x.1)), _ => 0 }
    }

    /// The words of one field.
    pub fn words_at(&self, name: &str) -> String {
        field(self, name).map_or_else(String::new, V::words)
    }

    pub fn list(&self) -> &[V] {
        if let V::List(a) = self { a } else { &[] }
    }

    fn kind(&self) -> &'static str {
        match self { V::Nil => "nothing", V::Bool(_) => "yes or no", V::Num(_) => "a number", V::Text(_) => "a text", V::List(_) => "a list", V::Map(_) => "a group of values", V::Fn(_) => "a function" }
    }
}

type Do<T> = Result<T, Wrong>;

/// So much work and no more, whatever is written. Two hundred rows of twenty tiles take a hundredth of it.
const WORK: u32 = 400_000;
const DEEPEST: u32 = 80;
/// The longest text that is made, and how many fields a thing has at most.
const TEXT: usize = 64 << 10;
const FIELDS: usize = 1000;
/// Lists in each other, in something that has a name, and names at one time.
const TALLEST: usize = 150;
const NAMES: usize = 2000;

/// Names that mean themselves where a colour, a side or a format is asked for.
const WORDS: [&str; 24] = ["usd", "eur", "gbp", "percent", "compact", "plain", "bytes", "ms", "up", "down", "left", "center", "right", "start", "end", "between", "stretch", "bold", "medium", "regular", "red", "auto", "full", "none"];

pub struct Run<'a> {
    names: Vec<(String, V)>,
    parts: Vec<(String, &'a [Line])>,
    /// What stands in the block of a component that is being drawn.
    slots: Vec<Option<&'a [Line]>>,
    work: u32,
    deep: u32,
    pieces: usize,
    /// How wide the drawing is.
    pub w: f32,
    /// Show every chart as its numbers.
    pub plain: bool,
    /// Some of the data isn't here yet.
    pub waits: bool,
    /// What is worked out now is about something that isn't here, so a name that nobody knows may be in there.
    pub blind: bool,
    /// The day it is, for `date(-7)`.
    pub today: i64,
    /// How many twelfths of the page the last thing drawn wants. Only `grid` asks.
    wide: Option<Vec<f32>>,
    /// What was wrong in one tile, whose place says so.
    pub wrong: Vec<Wrong>,
}

fn bad<T>(at: usize, why: impl Into<String>) -> Do<T> {
    Err(Wrong::new(at, why))
}

/// "openRate" and "open_rate" are Open rate.
pub fn human(s: &str) -> String {
    let mut out = String::new();
    let mut low = false;
    for c in s.chars() {
        if matches!(c, '_' | '-' | '.') {
            if !out.ends_with(' ') { out.push(' ') }
        } else if c.is_uppercase() && low {
            out.push(' ');
            out.extend(c.to_lowercase());
        } else {
            out.push(c);
        }
        low = c.is_lowercase();
    }
    let out = out.trim();
    let mut c = out.chars();
    c.next().map_or(String::new(), |a| a.to_uppercase().collect::<String>() + c.as_str())
}

impl<'a> Run<'a> {
    pub fn new(w: f32) -> Run<'a> {
        Run { names: Vec::new(), parts: Vec::new(), slots: Vec::new(), work: 0, deep: 0, pieces: 0, w, plain: false, waits: false, blind: false, today: crate::when::today(0), wide: None, wrong: Vec::new() }
    }

    pub fn put(&mut self, name: impl Into<String>, v: V) {
        self.names.push((name.into(), v));
    }

    fn step(&mut self, at: usize) -> Do<()> {
        self.work += 1;
        if self.work > WORK { bad(at, "This is too much work for one dashboard. Is there a loop in a loop?") } else { Ok(()) }
    }

    /// As much work as so many steps.
    pub fn more(&mut self, n: usize, at: usize) -> Do<()> {
        self.work = self.work.saturating_add(n.min(1 << 30) as u32);
        self.step(at)
    }

    /// In words. A long text is as much work as many short ones.
    pub fn say(&mut self, v: &V, at: usize) -> Do<String> {
        let (s, seen) = v.told(TEXT);
        self.more(seen + s.len() / 64, at)?;
        if s.len() > TEXT { bad(at, "This text is too long for a dashboard.") } else { Ok(s) }
    }

    pub fn words(&mut self, e: &Expr) -> Do<String> {
        let v = self.eval(e)?;
        self.say(&v, e.at)
    }

    /// As it stands under a chart or in a table.
    pub fn day(&mut self, v: &V, at: usize) -> Do<String> {
        if let V::Num(_) = v { self.step(at)?; Ok(day(v)) } else { let s = self.say(v, at)?; Ok(day_of(s)) }
    }

    fn made(&mut self, s: String, at: usize) -> Do<V> {
        self.more(s.len() / 64, at)?;
        if s.len() > TEXT { bad(at, "This text is too long for a dashboard.") } else { Ok(V::text(s)) }
    }

    /// Something that gets a name can be put in something else that gets a name, and so on. There is an end to that.
    fn fits(&mut self, v: &V, at: usize) -> Do<()> {
        let mut left = 100_000;
        let tall = v.tall(TALLEST, &mut left);
        self.more((100_000 - left) / 64, at)?;
        if tall > TALLEST || self.names.len() > NAMES { bad(at, "Too many things are inside each other for one dashboard.") } else { Ok(()) }
    }

    /// With these names as well, for as long as `f` runs.
    pub fn with<T>(&mut self, more: Vec<(String, V)>, f: impl FnOnce(&mut Self) -> Do<T>) -> Do<T> {
        let n = self.names.len();
        self.names.extend(more);
        let out = f(self);
        self.names.truncate(n);
        out
    }

    fn deeper<T>(&mut self, at: usize, f: impl FnOnce(&mut Self) -> Do<T>) -> Do<T> {
        self.deep += 1;
        if self.deep > DEEPEST {
            self.deep -= 1;
            return bad(at, "This goes around in circles.");
        }
        let out = f(self);
        self.deep -= 1;
        out
    }

    fn find(&self, name: &str) -> Option<&V> {
        // The fields of a row, without its name in front of them.
        self.names.iter().rev().find_map(|(n, v)| if n == name { Some(v) } else if n.is_empty() { field(v, name) } else { None })
    }

    /// The only list that came, also when it is inside something: then nobody has to say which rows are meant.
    pub fn only_list(&self) -> Option<V> {
        fn lists<'v>(v: &'v V, deep: usize, out: &mut Vec<&'v V>) {
            match v {
                V::List(a) if a.iter().any(|x| matches!(x, V::Map(_) | V::Num(_))) => out.push(v),
                V::Map(m) if deep > 0 => m.iter().for_each(|x| lists(&x.1, deep - 1, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        self.names.iter().filter(|n| !n.0.is_empty() && !matches!(n.1, V::Fn(_))).for_each(|n| lists(&n.1, 3, &mut out));
        out.dedup();
        if out.len() == 1 { out.first().map(|v| (*v).clone()) } else { None }
    }

    fn missing(&self, name: &str) -> String {
        let mut have: Vec<&str> = Vec::new();
        for (n, v) in self.names.iter().rev() {
            if n.is_empty() { if let V::Map(m) = v { have.extend(m.iter().map(|x| x.0.as_str())) } } else { have.push(n) }
        }
        have.retain(|n| !matches!(*n, "w" | "h"));
        have.dedup();
        near(name, &have, "in the data")
    }

    pub fn eval(&mut self, e: &Expr) -> Do<V> {
        self.more(self.names.len() / 64, e.at)?;
        self.deeper(e.at, |r| r.value(e))
    }

    fn value(&mut self, e: &Expr) -> Do<V> {
        Ok(match &e.what {
            What::Number(n, u) => match u.as_str() {
                "" | "s" => V::Num(*n),
                "%" => V::Num(n / 100.0),
                "m" => V::Num(n * 60.0),
                "h" => V::Num(n * 3600.0),
                "d" => V::Num(n * 86_400.0),
                "k" | "K" => V::Num(n * 1e3),
                "M" => V::Num(n * 1e6),
                _ => return bad(e.at, format!("{u} isn\u{2019}t a unit. There are s, m, h, d, k, M and %.")),
            },
            What::Text(s) => V::text(s),
            What::Word(s) => match self.find(s) {
                Some(v) => v.clone(),
                None => match s.as_str() {
                    "yes" | "true" => V::Bool(true),
                    "no" | "false" => V::Bool(false),
                    "nothing" | "null" => V::Nil,
                    _ if Tint::named(s).is_some() || WORDS.contains(&s.as_str()) => V::text(s),
                    _ if self.blind => V::Nil,
                    _ => return bad(e.at, self.missing(s)),
                },
            },
            What::List(a) => V::List(Rc::new(a.iter().map(|x| self.eval(x)).collect::<Do<_>>()?)),
            What::Join(a) => {
                let mut out = String::new();
                for x in a {
                    let v = self.eval(x)?;
                    out += &self.say(&v, e.at)?;
                    if out.len() > TEXT { break }
                }
                self.made(out, e.at)?
            }
            What::Not(a) => V::Bool(!self.eval(a)?.yes()),
            What::Minus(a) => match self.eval(a)? {
                V::Nil => V::Nil,
                v => V::Num(-v.num().ok_or_else(|| Wrong::new(e.at, format!("This is {}, and a number is needed.", v.kind())))?),
            },
            What::Field(a, name) => {
                let v = self.eval(a)?;
                match &v {
                    V::Nil => V::Nil,
                    // Of a list, that of each thing in it.
                    V::List(all) if name != "count" => {
                        self.more(all.len(), e.at)?;
                        if !all.is_empty() && !all.iter().any(|x| field(x, name).is_some()) {
                            return bad(e.at, near(name, &keys(&all[0]), "in these rows"));
                        }
                        V::List(Rc::new(all.iter().map(|x| field(x, name).cloned().unwrap_or_default()).collect()))
                    }
                    V::List(all) => V::Num(all.len() as f64),
                    V::Map(_) => match field(&v, name) { Some(x) => x.clone(), None => return bad(e.at, near(name, &keys(&v), "in it")) },
                    v => return bad(e.at, format!("This is {}, so it has no {name}.", v.kind())),
                }
            }
            What::At(a, i) => {
                let (v, i) = (self.eval(a)?, self.eval(i)?);
                match (&v, &i) {
                    (V::List(a), i) => {
                        let Some(n) = i.num() else { return bad(e.at, "The place in a list is a number. The first is 0.") };
                        // From the end, when it is below zero.
                        let n = if n < 0.0 { a.len() as f64 + n } else { n };
                        if n < 0.0 { V::Nil } else { a.get(n as usize).cloned().unwrap_or_default() }
                    }
                    (V::Map(_), V::Text(k)) => field(&v, k).cloned().unwrap_or_default(),
                    _ => V::Nil,
                }
            }
            What::Pair(s, a, b) => {
                let left = self.eval(a)?;
                match s {
                    Sign::Or => return if left.yes() { Ok(left) } else { self.eval(b) },
                    Sign::And => return if left.yes() { self.eval(b) } else { Ok(left) },
                    Sign::Else => return if matches!(left, V::Nil) { self.eval(b) } else { Ok(left) },
                    _ => {}
                }
                let right = self.eval(b)?;
                match s {
                    Sign::Is | Sign::Not => {
                        if matches!((&left, &right), (V::List(_), V::List(_)) | (V::Map(_), V::Map(_))) { self.more(500, e.at)? }
                        V::Bool((left == right) == (*s == Sign::Is))
                    }
                    Sign::Less | Sign::Most | Sign::More | Sign::Least => {
                        let o = order(&left, &right);
                        V::Bool(match s { Sign::Less => o.is_lt(), Sign::Most => o.is_le(), Sign::More => o.is_gt(), _ => o.is_ge() })
                    }
                    Sign::Add if matches!((&left, &right), (V::Text(_), _) | (_, V::Text(_))) && (left.num().is_none() || right.num().is_none()) => { let s = self.say(&left, e.at)? + &self.say(&right, e.at)?; self.made(s, e.at)? }
                    _ => {
                        // Nothing stays nothing, so that a day without numbers isn't a day with zero.
                        if matches!(left, V::Nil) || matches!(right, V::Nil) { return Ok(V::Nil) }
                        let need = |v: &V| v.num().ok_or_else(|| Wrong::new(e.at, format!("This is {}, and a number is needed.", v.kind())));
                        let (x, y) = (need(&left)?, need(&right)?);
                        let n = match s { Sign::Add => x + y, Sign::Sub => x - y, Sign::Mul => x * y, Sign::Div => x / y, _ => x.rem_euclid(y) };
                        if n.is_finite() { V::Num(n) } else { V::Nil }
                    }
                }
            }
            What::Call(name, args) => self.call(e, name, args)?,
        })
    }

    fn call(&mut self, e: &Expr, name: &str, args: &[Expr]) -> Do<V> {
        if let Some(V::Fn(f)) = self.find(name).cloned() {
            if f.0.len() != args.len() { return bad(e.at, format!("{name} takes {} values.", f.0.len())) }
            let args: Vec<V> = args.iter().map(|a| self.eval(a)).collect::<Do<_>>()?;
            for a in args.iter().filter(|a| matches!(a, V::List(_) | V::Map(_))) { self.fits(a, e.at)? }
            return self.with(f.0.iter().cloned().zip(args).collect(), |r| r.eval(&f.1));
        }
        // Said first, or what is given to it would be wrong as well.
        if !FUNCTIONS.contains(&name) { return bad(e.at, near(name, &FUNCTIONS, "among the functions, or it takes other values")) }
        // These look at each row, with its fields as names.
        if matches!(name, "where" | "each" | "sort" | "group" | "sum" | "avg" | "count" | "min" | "max") && args.len() == 2 {
            let first = self.eval(&args[0])?;
            if let V::List(all) = &first {
                let mut got = Vec::with_capacity(all.len());
                for x in all.iter() {
                    got.push((x.clone(), self.with(vec![(String::new(), x.clone()), ("it".into(), x.clone())], |r| r.eval(&args[1]))?));
                }
                return Ok(match name {
                    "where" => V::List(Rc::new(got.into_iter().filter(|x| x.1.yes()).map(|x| x.0).collect())),
                    "count" => V::Num(got.iter().filter(|x| x.1.yes()).count() as f64),
                    "each" => V::List(Rc::new(got.into_iter().map(|x| x.1).collect())),
                    "sort" => {
                        self.more(got.len() * 4, e.at)?;
                        got.sort_by(|a, b| order(&a.1, &b.1));
                        V::List(Rc::new(got.into_iter().map(|x| x.0).collect()))
                    }
                    "group" => {
                        let mut out: Vec<(V, Vec<V>)> = Vec::new();
                        for (x, k) in got {
                            self.more(out.len() * if matches!(k, V::List(_) | V::Map(_)) { 50 } else { 1 }, e.at)?;
                            match out.iter_mut().find(|g| g.0 == k) { Some(g) => g.1.push(x), None => out.push((k, vec![x])) }
                        }
                        V::List(Rc::new(out.into_iter().map(|(k, v)| V::Map(Rc::new(vec![("name".into(), k), ("count".into(), V::Num(v.len() as f64)), ("rows".into(), V::List(Rc::new(v)))]))).collect()))
                    }
                    _ => many(name, got.iter().map(|x| &x.1)),
                });
            }
            if matches!(first, V::Nil) {
                // Looked at once without a row, because a function that doesn't exist is wrong whatever comes.
                let was = std::mem::replace(&mut self.blind, true);
                let of = self.with(vec![("it".into(), V::Nil)], |r| r.eval(&args[1]));
                self.blind = was;
                let of = of?;
                return Ok(match name { "where" | "each" | "sort" | "group" => V::Nil, "count" => V::Num(0.0), _ => many(name, [first, of].iter()) });
            }
        }
        let a: Vec<V> = args.iter().map(|a| self.eval(a)).collect::<Do<_>>()?;
        // What goes through all of a list is work for each thing in it.
        self.more(a.iter().map(|v| match v { V::List(l) => l.len() / 4, V::Text(s) => s.len() / 64, _ => 0 }).sum(), e.at)?;
        let num = |i: usize| a.get(i).and_then(V::num);
        let soon = self.waits || self.blind;
        let need = |i: usize| num(i).or_else(|| (soon && matches!(a.get(i), Some(V::Nil))).then_some(0.0)).ok_or_else(|| Wrong::new(e.at, format!("{name} needs a number here.")));
        let one = |f: fn(f64) -> f64| -> Do<V> { if matches!(a.first(), Some(V::Nil)) { Ok(V::Nil) } else { Ok(V::Num(f(need(0)?))) } };
        Ok(match (name, a.len()) {
            ("sum" | "avg" | "min" | "max" | "count", 1) if matches!(a[0], V::List(_) | V::Nil) => many(name, a[0].list().iter()),
            ("sum" | "avg" | "min" | "max", 1..) => many(name, a.iter()),
            ("round", 1) => return one(f64::round),
            ("floor", 1) => return one(f64::floor),
            ("ceil", 1) => return one(f64::ceil),
            ("abs", 1) => return one(f64::abs),
            ("sqrt", 1) => return one(f64::sqrt),
            ("sin", 1) => return one(f64::sin),
            ("cos", 1) => return one(f64::cos),
            ("round" | "clamp", 2..) if matches!(a[0], V::Nil) => V::Nil,
            ("round", 2) => { let k = 10f64.powi(need(1)?.clamp(0.0, 9.0) as i32); V::Num((need(0)? * k).round() / k) }
            ("clamp", 3) => { let (v, lo, hi) = (need(0)?, need(1)?, need(2)?); V::Num(v.min(hi).max(lo)) }
            ("range", 1) => { let n = need(0)?.clamp(0.0, 5000.0) as u32; self.more(n as usize, e.at)?; V::List(Rc::new((0..n).map(|i| V::Num(f64::from(i))).collect())) }
            ("len", 1) => V::Num(match &a[0] { V::Text(s) => s.chars().count(), v => v.list().len() } as f64),
            ("first" | "last" | "reverse", 1) => {
                let l = a[0].list();
                match name { "first" => l.first().cloned().unwrap_or_default(), "last" => l.last().cloned().unwrap_or_default(), _ => V::List(Rc::new(l.iter().rev().cloned().collect())) }
            }
            // The first so many, or the last when it is below zero.
            ("take", 2) => {
                let (l, n) = (a[0].list(), need(1)?);
                let k = (n.abs() as usize).min(l.len());
                V::List(Rc::new(if n < 0.0 { l[l.len() - k..].to_vec() } else { l[..k].to_vec() }))
            }
            ("if", 3) => a[if a[0].yes() { 1 } else { 2 }].clone(),
            ("lower", 1) => { let s = self.say(&a[0], e.at)?.to_lowercase(); self.made(s, e.at)? }
            ("upper", 1) => { let s = self.say(&a[0], e.at)?.to_uppercase(); self.made(s, e.at)? }
            ("human", 1) => { let s = human(&self.say(&a[0], e.at)?); self.made(s, e.at)? }
            ("has", 2) => V::Bool(match &a[0] {
                V::List(l) => { if matches!(a[1], V::List(_) | V::Map(_)) { self.more(l.len() * 50, e.at)? } l.contains(&a[1]) }
                v => { let (x, y) = (self.say(v, e.at)?, self.say(&a[1], e.at)?); x.to_lowercase().contains(&y.to_lowercase()) }
            }),
            ("cut", 2) => { let (s, n) = (self.say(&a[0], e.at)?, need(1)?.clamp(0.0, 1e6) as usize); V::text(if s.chars().count() > n { s.chars().take(n.saturating_sub(1)).collect::<String>().trim_end().to_owned() + "\u{2026}" } else { s }) }
            ("format", 2) => match Format::read(&a[1].words()) { Some(f) => V::text(num(0).map_or_else(|| "\u{2013}".into(), |n| f.write(n))), None => return bad(e.at, near(&a[1].words(), &Format::NAMES, "among the formats")) },
            ("day", 1) => V::text(day(&a[0])),
            // Today is date(0), and a week ago is date(-7).
            ("date", 1) => { let (y, m, d) = crate::when::date(self.today + need(0)?.clamp(-40_000.0, 40_000.0) as i64); V::text(format!("{y:04}-{m:02}-{d:02}")) }
            // Where the person is, such as Europe/Berlin, for a service that has to know when their day begins.
            ("zone", 0) => V::text(crate::when::zone()),
            ("ramp", 1) => V::text(format!("ramp {}", need(0)?)),
            ("series", 1) => V::text(format!("series {}", need(0)?.max(0.0) as u64 % 8)),
            _ => return bad(e.at, near(name, &FUNCTIONS, "among the functions, or it takes other values")),
        })
    }

    /// The lines of a block as pieces.
    pub fn draw(&mut self, all: &'a [Line], out: &mut Vec<Piece>) -> Do<()> {
        let n = (self.names.len(), self.parts.len());
        let mut done = true;
        for l in all {
            self.step(l.at)?;
            match l.name.as_str() {
                "let" => {
                    let Some(e) = l.values.first() else { return bad(l.at, "A value is missing here.") };
                    let v = if l.names.len() > 1 { V::Fn(Rc::new((l.names[1..].to_vec(), e.clone()))) } else { self.eval(e)? };
                    self.fits(&v, l.at)?;
                    self.put(&l.names[0], v);
                }
                "component" => self.parts.push((l.names[0].clone(), &l.inside)),
                "prop" => {}
                "if" | "else" => {
                    if l.name == "else" && done { continue }
                    let yes = match l.values.first() { Some(e) => self.eval(e)?.yes(), None if l.name == "else" => true, None => return bad(l.at, "The condition is missing here.") };
                    done = yes;
                    if yes { self.deeper(l.at, |r| r.draw(&l.inside, out))? }
                }
                "for" => {
                    let Some(e) = l.values.first() else { return bad(l.at, "The list to go through is missing here.") };
                    let v = self.eval(e)?;
                    if !matches!(v, V::List(_) | V::Nil) { return bad(l.at, format!("This is {}, and a list is needed.", v.kind())) }
                    self.fits(&v, l.at)?;
                    for (i, x) in v.list().iter().enumerate() {
                        let mut names = vec![(l.names[0].clone(), x.clone())];
                        if let Some(n) = l.names.get(1) { names.push((n.clone(), V::Num(i as f64))) }
                        self.with(names, |r| r.deeper(l.at, |r| r.draw(&l.inside, out)))?;
                    }
                }
                "slot" => if let Some(lines) = self.slots.pop() {
                    let r = lines.map_or(Ok(()), |all| self.draw(all, out));
                    self.slots.push(lines);
                    r?;
                },
                name => if let Some(p) = {
                    // What is inside something else isn't on the grid.
                    let wide = self.wide.take();
                    let p = self.one(name, l);
                    self.wide = wide;
                    p
                }? {
                    if let Some(all) = &mut self.wide { all.push(tiles::width(l)) }
                    self.pieces += 1;
                    if self.pieces > pieces::MOST { return bad(l.at, "There are too many things in this dashboard to look at.") }
                    out.push(p);
                },
            }
            if !matches!(l.name.as_str(), "if" | "else") { done = true }
        }
        self.names.truncate(n.0);
        self.parts.truncate(n.1);
        Ok(())
    }

    /// The same, with how wide each of them is, in twelfths.
    pub fn grid(&mut self, all: &'a [Line], out: &mut Vec<(f32, Piece)>) -> Do<()> {
        self.wide = Some(Vec::new());
        let mut kids = Vec::new();
        let r = self.draw(all, &mut kids);
        let wide = self.wide.take().unwrap_or_default();
        out.extend(wide.into_iter().zip(kids));
        r
    }

    fn one(&mut self, name: &str, l: &'a Line) -> Do<Option<Piece>> {
        if let Some(lines) = self.parts.iter().rev().find(|p| p.0 == name).map(|p| p.1) {
            return self.own(l, lines).map(Some);
        }
        if tiles::NAMES.contains(&name) {
            return tiles::tile(self, l).map(Some);
        }
        let mut p = match name {
            "row" => Piece::row(),
            "column" => Piece::column(),
            "box" => Piece { w: Len::Auto, ..Piece::column() },
            "layer" => {
                let (w, h) = (self.number(l, 0)?, self.number(l, 1)?);
                Piece::new(Is::Layer([w.clamp(1.0, 5000.0), h.clamp(1.0, 5000.0)]))
            }
            "text" => { let v = self.first(l)?; let s = self.say(&v, l.at)?; Piece::text(s, 14.0, Tint::Ink) }
            "icon" => { let s = self.first(l)?.words(); if pieces::icon(&s).is_none() { return bad(l.at, format!("There is no icon called {s}.")) } Piece::new(Is::Icon(s)) }
            "stroke" => Piece::new(Is::Line { points: self.points(l)?, thick: 2.0, dash: false }),
            "shape" => Piece::new(Is::Shape(self.points(l)?)),
            "arc" => Piece::new(Is::Arc { from: self.number(l, 0)?, to: self.number(l, 1)?, r: 40.0, thick: 12.0 }),
            "dot" => Piece::new(Is::Dot(4.0)),
            "rule" => Piece::new(Is::Rule),
            "space" => Piece { grow: 1.0, ..Piece::new(Is::Row) },
            _ => {
                let mut have: Vec<&str> = tiles::NAMES.to_vec();
                have.extend(["row", "column", "box", "layer", "text", "icon", "stroke", "shape", "arc", "dot", "rule", "space", "for", "if", "let", "component"]);
                have.extend(self.parts.iter().map(|p| p.0.as_str()));
                return bad(l.at, near(name, &have, "to draw with"));
            }
        };
        let skip = match name { "layer" | "arc" => 2, "text" | "icon" | "stroke" | "shape" => 1, _ => 0 };
        self.props(&mut p, l, skip)?;
        Ok(Some(p))
    }

    fn first(&mut self, l: &Line) -> Do<V> {
        match l.values.first() { Some(e) => self.eval(e), None => bad(l.at, format!("What {} shows is missing.", l.name)) }
    }

    fn number(&mut self, l: &Line, i: usize) -> Do<f32> {
        match l.values.get(i) {
            Some(e) => match self.eval(e)? {
                V::Nil if self.waits => Ok(0.0),
                v => v.num().map(|n| n as f32).ok_or_else(|| Wrong::new(e.at, "A number is needed here.")),
            },
            None => bad(l.at, format!("{} needs another number.", l.name)),
        }
    }

    fn points(&mut self, l: &Line) -> Do<Vec<[f32; 2]>> {
        let v = self.first(l)?;
        let out: Vec<[f32; 2]> = v.list().iter().filter_map(|p| Some([p.list().first()?.num()? as f32, p.list().get(1)?.num()? as f32])).take(5000).collect();
        self.more(out.len(), l.at)?;
        if out.is_empty() && !self.waits { bad(l.at, "Points are needed here, such as [[0, 0], [10, 20]].") } else { Ok(out) }
    }

    /// A component somebody wrote: what is given to it by name, and what stands in its block.
    fn own(&mut self, l: &'a Line, lines: &'a [Line]) -> Do<Piece> {
        let mut given: Vec<(String, V)> = Vec::new();
        for p in lines.iter().filter(|x| x.name == "prop") {
            let v = match p.values.first() { Some(e) => self.eval(e)?, None => V::Nil };
            given.push((p.names[0].clone(), v));
        }
        let mut set = |n: &str, v: V, at: usize| match given.iter_mut().find(|g| g.0 == n) {
            Some(g) => { g.1 = v; Ok(()) }
            None => bad(at, format!("{} has no {n}.", l.name)),
        };
        let mut i = 0;
        while i < l.values.len() {
            let e = &l.values[i];
            if let What::Word(n) = &e.what && let Some(x) = l.values.get(i + 1) {
                let v = self.eval(x)?;
                set(n, v, e.at)?;
                i += 2;
            } else {
                let v = self.eval(e)?;
                set("title", v, e.at)?;
                i += 1;
            }
        }
        for g in &given { self.fits(&g.1, l.at)? }
        let mut out = Vec::new();
        self.slots.push(l.block.then_some(&l.inside[..]));
        let r = self.with(given, |r| r.deeper(l.at, |r| r.draw(lines, &mut out)));
        self.slots.pop();
        r?;
        Ok(if out.len() == 1 { out.remove(0) } else { Piece { kids: out, ..Piece::column() } })
    }

    /// What is said about a piece, behind it and in its block, and what is in it.
    fn props(&mut self, p: &mut Piece, l: &'a Line, skip: usize) -> Do<()> {
        let mut i = skip;
        while i < l.values.len() {
            let e = &l.values[i];
            let What::Word(n) = &e.what else { return bad(e.at, "The name of what this is for is missing, such as size or color.") };
            if matches!(n.as_str(), "wrap" | "mono" | "dash" | "bold") && !matches!(l.values.get(i + 1).map(|e| &e.what), Some(What::Word(w)) if matches!(w.as_str(), "yes" | "no")) {
                self.prop(p, n, V::Bool(true), e.at)?;
                i += 1;
                continue;
            }
            let Some(x) = l.values.get(i + 1) else { return bad(e.at, format!("A value for {n} is missing.")) };
            let v = self.word(x)?;
            self.prop(p, n, v, x.at)?;
            i += 2;
        }
        let kids = l.inside.iter().position(|x| x.block || !PROPS.contains(&x.name.as_str())).unwrap_or(l.inside.len());
        for x in &l.inside[..kids] {
            let v = if x.values.len() > 1 { V::List(Rc::new(x.values.iter().map(|e| self.word(e)).collect::<Do<_>>()?)) } else { match x.values.first() { Some(e) => self.word(e)?, None => V::Bool(true) } };
            self.prop(p, &x.name, v, x.at)?;
        }
        let mut out = Vec::new();
        self.deeper(l.at, |r| r.draw(&l.inside[kids..], &mut out))?;
        p.kids = out;
        Ok(())
    }

    /// A value where names of colours and sides mean themselves, whatever the data calls its fields.
    pub fn word(&mut self, e: &Expr) -> Do<V> {
        match &e.what {
            What::Word(s) if Tint::named(s).is_some() || WORDS.contains(&s.as_str()) => Ok(V::text(s)),
            _ => self.eval(e),
        }
    }

    fn prop(&mut self, p: &mut Piece, name: &str, v: V, at: usize) -> Do<()> {
        // It says nothing yet about how this looks.
        if self.waits && matches!(v, V::Nil) && PROPS.contains(&name) { return Ok(()) }
        let n = v.num().map(|n| n as f32);
        let need = || n.filter(|n| n.is_finite()).map(|n| n.clamp(-5000.0, 5000.0)).ok_or_else(|| Wrong::new(at, format!("{name} needs a number.")));
        let len = || -> Do<Len> { match &v { V::Text(s) if &**s == "auto" => Ok(Len::Auto), V::Text(s) if &**s == "full" => Ok(Len::Part(1.0)), V::Text(s) if s.ends_with('%') => Ok(Len::Part(need()?)), _ => { let n = need()?; Ok(if n > 0.0 && n <= 1.0 { Len::Part(n) } else { Len::Points(n.max(0.0)) }) } } };
        let align = || match v.words().as_str() { "left" | "start" | "up" => Ok(Align::Start), "center" => Ok(Align::Center), "right" | "end" | "down" => Ok(Align::End), "between" => Ok(Align::Between), "stretch" => Ok(Align::Stretch), o => bad(at, format!("{o} isn\u{2019}t a side. There are left, center, right, between and stretch.")) };
        match name {
            "x" => p.at = Some([need()?, p.at.map_or(0.0, |a| a[1])]),
            "y" => p.at = Some([p.at.map_or(0.0, |a| a[0]), need()?]),
            "w" => p.w = len()?,
            "h" => p.h = len()?,
            "grow" => p.grow = need()?.max(0.0),
            "gap" => p.gap = need()?.max(0.0),
            "pad" => p.pad = match v.list() {
                [] => [need()?; 4],
                l => { let n: Vec<f32> = l.iter().filter_map(V::num).map(|n| n.clamp(0.0, 1000.0) as f32).collect(); match n[..] { [a, b] => [a, b, a, b], [a, b, c, d] => [a, b, c, d], _ => return bad(at, "pad takes one, two or four numbers.") } }
            },
            "fill" => p.fill = Some(tint(&v, at)?),
            "border" => p.border = Some(tint(&v, at)?),
            "color" => p.color = Some(tint(&v, at)?),
            "radius" => p.radius = need()?.max(0.0),
            "size" => p.size = need()?.clamp(6.0, 200.0),
            "weight" => p.weight = match &v { V::Text(s) => match &**s { "bold" => 700.0, "medium" => 550.0, "regular" => 450.0, _ => need()? }, _ => need()? }.clamp(300.0, 900.0),
            "bold" => p.weight = if v.yes() { 700.0 } else { 450.0 },
            "mono" => p.mono = v.yes(),
            "wrap" => p.wrap = v.yes(),
            "lines" => p.lines = need()?.max(0.0) as usize,
            "align" => p.align = align()?,
            "across" => p.across = Some(align()?),
            "opacity" => p.faint = need()?.clamp(0.0, 1.0),
            "tip" => p.tip = self.say(&v, at)?,
            "label" => p.label = self.say(&v, at)?,
            "link" => { let s = self.say(&v, at)?; if s.starts_with("https://") { p.press = s } else if !s.is_empty() { return bad(at, "A link begins with https://") } }
            "r" => match &mut p.is { Is::Dot(r) | Is::Arc { r, .. } => *r = need()?.max(0.5), _ => p.radius = need()?.max(0.0) },
            "thick" => match &mut p.is { Is::Line { thick, .. } | Is::Arc { thick, .. } => *thick = need()?.max(0.25), _ => return bad(at, "Only stroke and arc are thick.") },
            "dash" => if let Is::Line { dash, .. } = &mut p.is { *dash = v.yes() },
            _ => return bad(at, near(name, &PROPS, "to say about this")),
        }
        Ok(())
    }
}

const FUNCTIONS: [&str; 35] = ["sum", "avg", "min", "max", "count", "where", "each", "sort", "group", "take", "first", "last", "reverse", "range", "round", "floor", "ceil", "abs", "sqrt", "sin", "cos", "clamp", "len", "if", "has", "lower", "upper", "human", "cut", "format", "day", "date", "zone", "ramp", "series"];

const PROPS: [&str; 27] = ["x", "y", "w", "h", "grow", "gap", "pad", "fill", "border", "color", "radius", "size", "weight", "bold", "mono", "wrap", "lines", "align", "across", "opacity", "tip", "label", "link", "r", "thick", "dash", "about"];

pub fn tint(v: &V, at: usize) -> Do<Tint> {
    let s = v.words();
    match Tint::named(&s) { Some(t) => Ok(t), None => bad(at, near(&s, &Tint::NAMES, "among the colours")) }
}

pub fn field<'v>(v: &'v V, name: &str) -> Option<&'v V> {
    if let V::Map(m) = v { m.iter().find(|x| x.0 == name).map(|x| &x.1) } else { None }
}

fn keys(v: &V) -> Vec<&str> {
    if let V::Map(m) = v { m.iter().map(|x| x.0.as_str()).collect() } else { Vec::new() }
}

/// There is no “sentt” in the data. Did you mean “sent”?
pub fn near(name: &str, have: &[&str], place: &str) -> String {
    let far = |a: &str| {
        let (a, b): (Vec<char>, Vec<char>) = (a.to_lowercase().chars().take(40).collect(), name.to_lowercase().chars().take(40).collect());
        let mut row: Vec<usize> = (0..=b.len()).collect();
        for (i, x) in a.iter().enumerate() {
            let mut last = row[0];
            row[0] = i + 1;
            for (j, y) in b.iter().enumerate() {
                let was = row[j + 1];
                row[j + 1] = (last + usize::from(x != y)).min(row[j] + 1).min(was + 1);
                last = was;
            }
        }
        row[b.len()]
    };
    let best = have.iter().map(|h| (far(h), *h)).min();
    let end = match best {
        Some((d, h)) if d <= (name.chars().count() / 3).max(1) => format!(" Did you mean \u{201c}{h}\u{201d}?"),
        _ if have.is_empty() => String::new(),
        _ => {
            let few: Vec<&str> = have.iter().copied().take(8).collect();
            format!(" You can use {}{}.", few.join(", "), if have.len() > 8 { " and more" } else { "" })
        }
    };
    format!("There is no \u{201c}{name}\u{201d} {place}.{end}")
}

/// Nothing first, then numbers, then words as people sort them.
pub fn order(a: &V, b: &V) -> std::cmp::Ordering {
    match (a, b) {
        (V::Nil, V::Nil) => std::cmp::Ordering::Equal,
        (V::Nil, _) => std::cmp::Ordering::Less,
        (_, V::Nil) => std::cmp::Ordering::Greater,
        _ => match (a.num(), b.num()) {
            (Some(x), Some(y)) => x.total_cmp(&y),
            // The first letters say which is first.
            _ => { let w = |v: &V| v.told(200).0.to_lowercase(); w(a).cmp(&w(b)) }
        },
    }
}

fn many<'v>(name: &str, all: impl Iterator<Item = &'v V>) -> V {
    if name == "count" { return V::Num(all.count() as f64) }
    let n: Vec<f64> = all.filter_map(V::num).collect();
    match name {
        "sum" => V::Num(n.iter().sum()),
        _ if n.is_empty() => V::Nil,
        "avg" => V::Num(n.iter().sum::<f64>() / n.len() as f64),
        "min" => V::Num(n.iter().copied().fold(f64::INFINITY, f64::min)),
        _ => V::Num(n.iter().copied().fold(f64::NEG_INFINITY, f64::max)),
    }
}

/// It is a date the way services write it, and not a number.
pub fn is_day(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 7 && b[4] == b'-' && b[..4].iter().all(u8::is_ascii_digit)
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// A date as it stands under a chart: 2026-12-28 and longer ones are 28 Dec, and seconds or milliseconds are too.
pub fn day(v: &V) -> String {
    match v {
        V::Num(n) if *n > 1e8 && *n < 1e14 => {
            let secs = if *n > 1e11 { n / 1000.0 } else { *n };
            let (_, m, d) = crate::when::date((secs / 86_400.0).floor() as i64);
            format!("{d} {}", MONTHS[(m - 1).clamp(0, 11) as usize])
        }
        v => day_of(v.words()),
    }
}

fn day_of(s: String) -> String {
    let b = s.as_bytes();
    let n = |r: std::ops::Range<usize>| s.get(r).and_then(|x| x.parse::<usize>().ok());
    if b.len() >= 7 && b[4] == b'-' && n(0..4).is_some() && let Some(m) = n(5..7).filter(|m| (1..=12).contains(m)) {
        match (b.get(7), n(8..10)) {
            (None, _) => return format!("{} {}", MONTHS[m - 1], &s[..4]),
            (Some(b'-'), Some(d)) if b.get(10).is_none_or(|c| matches!(c, b'T' | b' ')) => return format!("{d} {}", MONTHS[m - 1]),
            _ => {}
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::super::board;
    use super::*;
    use std::time::{Duration, Instant};

    fn drawn(s: &str) -> (Vec<Piece>, Vec<String>) {
        let p = board::plan(s).unwrap_or_else(|e| panic!("{}: {s}", e.why));
        let data = vec![V::Nil; p.asks.len()];
        let d = p.draw(600.0, &data, false, 20_000);
        (d.body, d.wrong.into_iter().map(|w| w.why).collect())
    }

    fn size(p: &Piece) -> usize {
        let mut w = Vec::new();
        p.words(&mut w);
        w.iter().map(String::len).sum()
    }

    /// A shared note must not be able to take the memory or the time of everybody who opens it.
    #[test]
    fn what_doubles_itself_comes_to_an_end() {
        let twice = |first: &str, next: &str, n: usize, end: &str| {
            let mut s = format!("dashboard \"T\" {{\n let a0 = {first}\n");
            for i in 0..n { s += &format!(" let a{} = {}\n", i + 1, next.replace('$', &format!("a{i}"))) }
            s + &format!(" {}\n}}", end.replace('$', &format!("a{n}")))
        };
        let all = [
            twice("\"0123456789\"", "$ + $", 60, "text $"),
            twice("\"0123456789\"", "\"{$}{$}\"", 60, "text $"),
            twice("[1]", "[$, $]", 60, "text $"),
            twice("[1]", "[$, $]", 60, "text (if($ == [$, 1], \"a\", \"b\"))"),
            twice("[1]", "[$, $]", 60, "text (has([$, 2], [$, 3]))"),
            twice("[1]", "[$, $]", 60, "number \"N\" { show len($) }"),
            twice("[[1]]", "[$, $]", 60, "table \"N\" { rows $\n column \"A\" it }"),
            twice("[]", "[$, $, $, $]", 60, "text \"{$}\""),
            twice("[1]", "[$]", 1500, "text $"),
            twice("[1]", "group([$, $], it)", 60, "text $"),
            twice("\"0123456789\"", "upper(lower($) + $)", 60, "text $"),
            format!("dashboard \"T\" {{\n let a = range(5000)\n let b = each(a, reverse(a))\n let c = each(b, len(reverse(it)))\n text (sum(c)) }}"),
            format!("dashboard \"T\" {{\n let t = \"{}\"\n for i in range(5000) {{ text \"{{t}}{{t}}{{t}}\" }} }}", "x".repeat(20_000)),
        ];
        for s in all {
            let from = Instant::now();
            let (body, _) = drawn(&s);
            assert!(from.elapsed() < Duration::from_secs(3), "{:?} {}", from.elapsed(), &s[..200.min(s.len())]);
            assert!(body.iter().map(size).sum::<usize>() < 40 << 20, "{}", &s[..200.min(s.len())]);
        }
        // What people write is far below all of that.
        let (body, wrong) = drawn("dashboard \"T\" {\n let days = each(range(400), [it, it * 2])\n let all = [days, days]\n text \"{sum(range(100))} and {upper(\"yes\")}\"\n table \"All\" { rows range(200)\n column \"N\" it\n column \"Twice\" it * 2 } }");
        assert!(wrong.is_empty(), "{wrong:?}");
        assert!(size(&body[0]) > 5);
    }

    #[test]
    fn values_in_words_are_joined_with_commas() {
        let m = |all: &[(&str, V)]| V::Map(Rc::new(all.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect()));
        let l = |all: &[V]| V::List(Rc::new(all.to_vec()));
        assert_eq!(l(&[V::Num(1.0), V::text("b"), m(&[("x", V::Nil), ("y", V::text("c")), ("z", l(&[V::Bool(true), V::Num(2.0)]))])]).words(), "1, b, c, Yes, 2");
        assert_eq!(V::text("\u{e9}".repeat(60_000)).words().len(), TEXT);
        assert_eq!((V::text("12").num(), V::text("1".repeat(200)).num()), (Some(12.0), None));
    }
}
