//! A note or a canvas as something that two devices can change at the same time: a Loro document.
//!
//! The rows in the store stay what the app works with. [`fold`] puts what changed in them into the document and
//! [`note`] and [`things`] read them back out of it. Nothing here touches a file.
//!
//! In a note each block is on its own, with its words as text that merges letter by letter. What a block is and
//! where it is are single values, of which the last change counts. On a canvas that is so for every field of a
//! thing, so one person can move a card while another one writes on it.

use crate::plan::KEYS;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use loro::{Container, ExpandType, LoroDoc, LoroMap, LoroText, LoroValue, StyleConfig, StyleConfigMap, TextDelta, UpdateOptions, ValueOrContainer};
use rune_json::Value;

/// A line of `blocks`, as it is on the disk.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub pos: f64,
    pub kind: String,
    pub text: String,
    pub marks: String,
}

/// A note, without what is worked out from it: its title, the lines in the list, what it links to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Note {
    pub facts: BTreeMap<String, Fact>,
    pub tags: BTreeSet<String>,
    /// Who it is for, by whom and since when.
    pub people: BTreeMap<i64, (i64, i64)>,
    pub rows: BTreeMap<i64, Row>,
}

/// One detail of a note. What isn't there is the same as nothing.
#[derive(Clone, Debug, PartialEq)]
pub enum Fact {
    Is(bool),
    N(i64),
    At(f64),
    Word(String),
}

/// What is on a canvas: for each thing its place among the others, and its fields as JSON.
pub type Things = BTreeMap<i64, (f64, BTreeMap<String, String>)>;

type Res<T> = Result<T, String>;

fn why(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// A document that nothing is in, or the one in `bytes`.
pub fn doc(bytes: Option<&[u8]>, me: u64) -> Res<LoroDoc> {
    let doc = LoroDoc::new();
    let mut styles = StyleConfigMap::new();
    for (key, expand) in [("b", ExpandType::After), ("i", ExpandType::After), ("u", ExpandType::After), ("s", ExpandType::After), ("m", ExpandType::After), ("c", ExpandType::None), ("a", ExpandType::None)] {
        styles.insert(key.into(), StyleConfig { expand });
    }
    doc.config_text_style(styles);
    doc.set_peer_id(me).map_err(why)?;
    if let Some(b) = bytes {
        doc.import(b).map_err(why)?;
    }
    Ok(doc)
}

fn boxed(kind: &str) -> bool {
    kind.starts_with("todo ") || kind.starts_with("done ")
}

/// The kind of a block, and the plan of a checkbox field by field. Older versions read the kind and leave the rest
/// alone.
fn planned(kind: &str) -> (&str, Vec<(&str, &str)>) {
    let Some(at) = kind.match_indices(' ').nth(1).map(|x| x.0).filter(|_| boxed(kind)) else { return (kind, Vec::new()) };
    (&kind[..at], kind[at + 1..].split(' ').filter_map(|x| x.split_once('=')).filter(|x| KEYS.contains(&x.0)).collect())
}

fn key(id: i64) -> String {
    format!("{:x}", id as u64)
}

fn id(key: &str) -> Option<i64> {
    u64::from_str_radix(key, 16).ok().map(|n| n as i64)
}

// Into the document.

/// What this version knows of a note besides its lines, its tags and its people. A later one may write more, and that stays.
pub const FACTS: [&str; 17] = ["created", "edited", "pinned", "trashed", "date", "status", "place", "card", "does", "phone", "mail", "update", "long", "every", "until", "skip", "remind"];
/// The same for a thing on a canvas.
const FIELDS: [&str; 16] = ["is", "x", "y", "w", "h", "key", "name", "sub", "words", "hue", "note", "line", "from", "to", "dash", "both"];

/// Puts into `doc` what is in `now` and was not in `was`, which is what the document says.
pub fn fold(doc: &LoroDoc, was: &Note, now: &Note) -> Res<()> {
    let facts = doc.get_map("facts");
    for (k, v) in now.facts.iter().filter(|(k, v)| was.facts.get(*k) != Some(v)) {
        facts.insert(k, value(v)).map_err(why)?;
    }
    for k in was.facts.keys().filter(|k| !now.facts.contains_key(*k) && FACTS.contains(&k.as_str())) {
        facts.delete(k).map_err(why)?;
    }
    let tags = doc.get_map("tags");
    for t in now.tags.difference(&was.tags) {
        tags.insert(t, true).map_err(why)?;
    }
    for t in was.tags.difference(&now.tags) {
        tags.delete(t).map_err(why)?;
    }
    let people = doc.get_map("people");
    for (p, (by, at)) in now.people.iter().filter(|(p, v)| was.people.get(*p) != Some(v)) {
        people.insert(&p.to_string(), format!("{by} {at}")).map_err(why)?;
    }
    for p in was.people.keys().filter(|p| !now.people.contains_key(*p)) {
        people.delete(&p.to_string()).map_err(why)?;
    }
    let blocks = doc.get_map("blocks");
    for (id, row) in now.rows.iter().filter(|(id, r)| was.rows.get(id) != Some(r)) {
        let old = was.rows.get(id);
        let b = blocks.ensure_mergeable_map(&key(*id)).map_err(why)?;
        // One that comes back may still have what it had.
        if old.is_none_or(|o| o.pos != row.pos) {
            b.insert("pos", row.pos).map_err(why)?;
        }
        if old.is_none_or(|o| o.kind != row.kind) {
            let ((kind, now), (had, was)) = (planned(&row.kind), old.map_or(("", Vec::new()), |o| planned(&o.kind)));
            if old.is_none() || kind != had {
                b.insert("kind", kind).map_err(why)?;
            }
            // Only what this version knows is touched, so what a later one wrote stays.
            for (k, v) in now.iter().filter(|x| !was.contains(x)) {
                b.insert(&format!(".{k}"), *v).map_err(why)?;
            }
            for (k, _) in was.iter().filter(|(k, _)| !now.iter().any(|x| x.0 == *k)) {
                b.delete(&format!(".{k}")).map_err(why)?;
            }
        }
        if old.is_none_or(|o| o.text != row.text || o.marks != row.marks) {
            let text = b.ensure_mergeable_text("text").map_err(why)?;
            write(&text, &row.text, &spans(&row.marks, &row.text))?;
        }
    }
    for id in was.rows.keys().filter(|id| !now.rows.contains_key(*id)) {
        blocks.delete(&key(*id)).map_err(why)?;
    }
    doc.commit();
    Ok(())
}

/// The same for a canvas.
pub fn fold_things(doc: &LoroDoc, was: &Things, now: &Things) -> Res<()> {
    let all = doc.get_map("things");
    let none = BTreeMap::new();
    for (id, (pos, now)) in now.iter().filter(|(id, x)| was.get(id) != Some(x)) {
        let old = was.get(id);
        let m = all.ensure_mergeable_map(&key(*id)).map_err(why)?;
        if old.is_none_or(|o| o.0 != *pos) {
            m.insert("pos", *pos).map_err(why)?;
        }
        let old = old.map_or(&none, |o| &o.1);
        for (k, v) in now.iter().filter(|(k, v)| old.get(*k) != Some(v)) {
            m.insert(&format!(".{k}"), v.as_str()).map_err(why)?;
        }
        let gone: Vec<String> = m.keys().filter_map(|k| k.strip_prefix('.').map(str::to_owned)).filter(|k| !now.contains_key(k) && FIELDS.contains(&k.as_str())).collect();
        for k in gone {
            m.delete(&format!(".{k}")).map_err(why)?;
        }
    }
    for id in was.keys().filter(|id| !now.contains_key(*id)) {
        all.delete(&key(*id)).map_err(why)?;
    }
    doc.commit();
    Ok(())
}

fn value(f: &Fact) -> LoroValue {
    match f {
        Fact::Is(b) => (*b).into(),
        Fact::N(n) => (*n).into(),
        Fact::At(n) => (*n).into(),
        Fact::Word(s) => s.as_str().into(),
    }
}

/// A mark from one letter to another, as `key` and what it says.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Span {
    from: usize,
    to: usize,
    key: String,
    says: String,
}

/// The marks of a line of `blocks`, in letters. Two that touch and say the same are one.
fn spans(marks: &str, text: &str) -> Vec<Span> {
    let mut by: BTreeMap<(String, String), Vec<(usize, usize)>> = BTreeMap::new();
    for line in marks.lines() {
        let mut p = line.splitn(4, ' ');
        let (Some(name), Some(a), Some(b)) = (p.next(), p.next().and_then(|n| n.parse::<usize>().ok()), p.next().and_then(|n| n.parse::<usize>().ok())) else { continue };
        if a >= b || !text.is_char_boundary(a) || !text.is_char_boundary(b) {
            continue;
        }
        let url = p.next().unwrap_or_default();
        // A link that says the title of a note is `n`, and any other one `a`.
        let (key, says) = if name == "n" || name == "a" { ("a", format!("{name} {url}")) } else { (name, String::new()) };
        by.entry((key.to_owned(), says)).or_default().push((text[..a].chars().count(), text[..b].chars().count()));
    }
    let mut out = Vec::new();
    for ((key, says), mut runs) in by {
        runs.sort();
        let mut at: Option<(usize, usize)> = None;
        for (a, b) in runs {
            at = Some(match at {
                Some((x, y)) if a <= y => (x, y.max(b)),
                Some((from, to)) => {
                    out.push(Span { from, to, key: key.clone(), says: says.clone() });
                    (a, b)
                }
                None => (a, b),
            });
        }
        if let Some((from, to)) = at {
            out.push(Span { from, to, key, says });
        }
    }
    out.sort();
    out
}

/// The same marks as a line of `blocks`, always written the same way.
fn marks(spans: &[Span], text: &str) -> String {
    let mut at: Vec<usize> = text.char_indices().map(|c| c.0).collect();
    at.push(text.len());
    let lines: Vec<String> = spans.iter().filter(|s| s.to < at.len()).map(|s| {
        let (name, url) = if s.key == "a" { s.says.split_once(' ').unwrap_or(("a", "")) } else { (s.key.as_str(), "") };
        format!("{name} {} {} {url}", at[s.from], at[s.to])
    }).collect();
    lines.join("\n")
}

/// Marks as the store has them, in the order and the form that they come out of a document.
pub fn tidy(old: &str, text: &str) -> String {
    if old.is_empty() { String::new() } else { marks(&spans(old, text), text) }
}

/// Makes a text of the document say `to`, with these marks.
fn write(text: &LoroText, to: &str, want: &[Span]) -> Res<()> {
    let old = text.to_string();
    if old != to {
        splice(text, &old, to)?;
    }
    let have = read(text).1;
    let keys: BTreeSet<&str> = want.iter().chain(&have).map(|s| s.key.as_str()).collect();
    for key in keys {
        // Between two edges a letter has one value or none, both as it is and as it should be.
        let mut edges: BTreeSet<usize> = BTreeSet::new();
        for s in want.iter().chain(&have).filter(|s| s.key == key) {
            edges.extend([s.from, s.to]);
        }
        let edges: Vec<usize> = edges.into_iter().collect();
        let says = |all: &[Span], at: usize| all.iter().rev().find(|s| s.key == key && s.from <= at && at < s.to).map(|s| s.says.clone());
        let mut run: Option<(usize, usize, Option<String>)> = None;
        let set = |r: Option<(usize, usize, Option<String>)>| match r {
            Some((a, b, Some(v))) if v.is_empty() => text.mark(a..b, key, true).map_err(why),
            Some((a, b, Some(v))) => text.mark(a..b, key, v.as_str()).map_err(why),
            Some((a, b, None)) => text.unmark(a..b, key).map_err(why),
            None => Ok(()),
        };
        for w in edges.windows(2) {
            let to = says(want, w[0]);
            let change = to != says(&have, w[0]);
            run = match run {
                Some((a, b, v)) if change && v == to && b == w[0] => Some((a, w[1], v)),
                r => {
                    set(r)?;
                    change.then_some((w[0], w[1], to))
                }
            };
        }
        set(run)?;
    }
    Ok(())
}

/// Changes the letters that differ. What was typed in one place is one change, and more is compared in detail,
/// but not for long.
fn splice(text: &LoroText, old: &str, new: &str) -> Res<()> {
    let head = old.chars().zip(new.chars()).take_while(|(a, b)| a == b).count();
    let (o, n) = (old.chars().count(), new.chars().count());
    let tail = old.chars().rev().zip(new.chars().rev()).take(o.min(n) - head).take_while(|(a, b)| a == b).count();
    let (gone, come) = (o - head - tail, n - head - tail);
    if gone > 0 && come > 0 && gone.max(come) < 20_000
        && text.update(new, UpdateOptions { timeout_ms: Some(40.0), use_refined_diff: true }).is_ok()
        && text.to_string() == new
    {
        return Ok(());
    }
    // Only one of both, too long to compare, or it was given up halfway.
    let old = text.to_string();
    let head = old.chars().zip(new.chars()).take_while(|(a, b)| a == b).count();
    let o = old.chars().count();
    let tail = old.chars().rev().zip(new.chars().rev()).take(o.min(n) - head).take_while(|(a, b)| a == b).count();
    if o > head + tail {
        text.delete(head, o - head - tail).map_err(why)?;
    }
    if n > head + tail {
        text.insert(head, &new.chars().skip(head).take(n - head - tail).collect::<String>()).map_err(why)?;
    }
    Ok(())
}

// Out of it.

fn read(text: &LoroText) -> (String, Vec<Span>) {
    let mut words = String::new();
    let mut at = 0;
    let mut runs: HashMap<String, Span> = HashMap::new();
    let mut out = Vec::new();
    for d in text.to_delta() {
        let TextDelta::Insert { insert, attributes } = d else { continue };
        let to = at + insert.chars().count();
        let mut on: BTreeMap<String, String> = BTreeMap::new();
        for (k, v) in attributes.iter().flatten() {
            match v {
                LoroValue::Bool(true) => drop(on.insert(k.to_string(), String::new())),
                LoroValue::String(s) => drop(on.insert(k.to_string(), s.to_string())),
                _ => {}
            }
        }
        let ended: Vec<String> = runs.iter().filter(|(k, s)| on.get(*k) != Some(&s.says)).map(|(k, _)| k.clone()).collect();
        out.extend(ended.iter().filter_map(|k| runs.remove(k)));
        for (key, says) in on {
            runs.entry(key.clone()).or_insert(Span { from: at, to, key, says }).to = to;
        }
        words.push_str(&insert);
        at = to;
    }
    out.extend(runs.into_values());
    out.sort();
    (words, out)
}

fn map(v: Option<ValueOrContainer>) -> Option<LoroMap> {
    match v? {
        ValueOrContainer::Container(Container::Map(m)) => Some(m),
        _ => None,
    }
}

fn plain(m: &LoroMap, k: &str) -> Option<LoroValue> {
    match m.get(k)? {
        ValueOrContainer::Value(v) => Some(v),
        ValueOrContainer::Container(_) => None,
    }
}

fn number(v: &LoroValue) -> Option<f64> {
    match v {
        LoroValue::Double(n) if n.is_finite() => Some(*n),
        LoroValue::I64(n) => Some(*n as f64),
        _ => None,
    }
}

/// The note that a document says.
pub fn note(doc: &LoroDoc) -> Note {
    let mut n = Note::default();
    let facts = doc.get_map("facts");
    for k in facts.keys() {
        let f = match plain(&facts, &k) {
            Some(LoroValue::Bool(b)) => Fact::Is(b),
            Some(LoroValue::I64(i)) => Fact::N(i),
            Some(LoroValue::Double(d)) if d.is_finite() => Fact::At(d),
            Some(LoroValue::String(s)) => Fact::Word(s.to_string()),
            _ => continue,
        };
        n.facts.insert(k.to_string(), f);
    }
    n.tags = doc.get_map("tags").keys().map(|k| k.to_string()).collect();
    let people = doc.get_map("people");
    n.people = people.keys().filter_map(|k| {
        let v = if let Some(LoroValue::String(s)) = plain(&people, &k) { s.to_string() } else { String::new() };
        let mut v = v.split(' ').map(|n| n.parse().unwrap_or(0));
        Some((k.parse().ok()?, (v.next().unwrap_or(0), v.next().unwrap_or(0))))
    }).collect();
    let blocks = doc.get_map("blocks");
    for k in blocks.keys() {
        let (Some(id), Some(b)) = (id(&k), map(blocks.get(&k))) else { continue };
        let Some(LoroValue::String(kind)) = plain(&b, "kind") else { continue };
        let mut kind = kind.to_string();
        if boxed(&kind) {
            for k in KEYS {
                if let Some(LoroValue::String(v)) = plain(&b, &format!(".{k}")) {
                    kind.push_str(&format!(" {k}={}", v.as_str()));
                }
            }
        }
        let (text, marks_) = match b.get("text") {
            Some(ValueOrContainer::Container(Container::Text(t))) => read(&t),
            _ => Default::default(),
        };
        let pos = plain(&b, "pos").as_ref().and_then(number).unwrap_or(0.0);
        n.rows.insert(id, Row { pos, kind, marks: marks(&marks_, &text), text });
    }
    n
}

pub fn things(doc: &LoroDoc) -> Things {
    let all = doc.get_map("things");
    let mut out = Things::new();
    for k in all.keys() {
        let (Some(id), Some(m)) = (id(&k), map(all.get(&k))) else { continue };
        let fields: BTreeMap<String, String> = m.keys().filter_map(|k| match plain(&m, &k) {
            Some(LoroValue::String(s)) => Some((k.strip_prefix('.')?.to_owned(), s.to_string())),
            _ => None,
        }).collect();
        if !fields.is_empty() {
            out.insert(id, (plain(&m, "pos").as_ref().and_then(number).unwrap_or(0.0), fields));
        }
    }
    out
}

/// A thing as the store has it, field by field.
pub fn fields(data: &str) -> BTreeMap<String, String> {
    let v = rune_json::parse_owned(data).unwrap_or(Value::Null);
    let Value::Object(all) = &v else { return BTreeMap::new() };
    all.iter().filter_map(|(k, v)| Some((k.to_string(), rune_json::to_string(v).ok()?))).collect()
}

/// And back.
pub fn joined(fields: &BTreeMap<String, String>) -> String {
    let all: Vec<String> = fields.iter().map(|(k, v)| format!("{}:{v}", rune_json::to_string(&Value::from(k.as_str())).unwrap_or_default())).collect();
    format!("{{{}}}", all.join(","))
}
