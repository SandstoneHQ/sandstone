//! What is on a canvas, as a plugin reads and writes it.

use rune_json::{Value, json};

use crate::agents::Level;
use crate::app::App;
use crate::apps::canvas::{Hue, P, Thing, What, places};
use crate::library::title;

/// So many things in one go.
const MOST: usize = 2000;
/// Words on one thing, and points of a line.
const LONG: usize = 20_000;

fn hue(h: Hue) -> String {
    Hue::ALL.iter().find(|x| x.0 == h).map_or("grey".into(), |x| x.1.to_lowercase())
}

/// Every thing, with the room it takes. A note that the plugin may not read is only a place.
pub fn out(s: &App, who: &str, all: &[Thing]) -> Value {
    let rects = places(s, all);
    Value::from(all.iter().filter_map(|t| {
        let r = rects.get(&t.id).copied();
        let r = if matches!(t.what, What::Arrow { .. }) { [0.0; 4] } else { r? };
        let id = |n: u64| format!("{n:x}");
        let (is, words, more, color, rest) = match &t.what {
            What::Shape { key, name, sub, .. } => ("shape", name.clone(), sub.clone(), String::new(), vec![("sign", Value::from(key.as_str()))]),
            What::Card { words, hue: h, .. } => ("card", words.clone(), String::new(), hue(*h), vec![]),
            What::Area { name, hue: h, .. } => ("area", name.clone(), String::new(), hue(*h), vec![]),
            What::Note { note, .. } => {
                let h = s.note(*note).filter(|h| s.note_level(who, h) >= Level::Read);
                ("note", h.map(|h| title(h).to_owned()).unwrap_or_default(), h.map(|h| h.preview.clone()).unwrap_or_default(), String::new(), h.map(|h| vec![("note", Value::from(id(*note))), ("gone", Value::from(h.trashed.is_some())), ("picture", Value::from(h.picture.is_some()))]).unwrap_or_default())
            }
            What::Picture { file, name, .. } => ("picture", name.clone(), String::new(), String::new(), vec![("file", Value::from(id(*file)))]),
            What::Pen { line } => ("pen", String::new(), String::new(), String::new(), vec![("line", Value::from(line.iter().map(|p| Value::from(vec![Value::from(f64::from(p[0])), Value::from(f64::from(p[1]))])).collect::<Vec<_>>()))]),
            What::Arrow { from, to, words, dash, both } => ("arrow", words.clone(), String::new(), String::new(), vec![("from", Value::from(id(*from))), ("to", Value::from(id(*to))), ("dash", Value::from(*dash)), ("both", Value::from(*both))]),
        };
        let mut v = json!({ "id": id(t.id), "is": is, "words": words, "more": more, "hue": color, "x": f64::from(r[0]), "y": f64::from(r[1]), "w": f64::from(r[2]), "h": f64::from(r[3]) });
        // With the size that it has because of it, which is never less than its words need.
        if t.own().is_some() && let Value::Object(o) = &mut v { o.push(("own".to_owned(), Value::from(vec![Value::from(f64::from(r[2])), Value::from(f64::from(r[3]))]))) }
        if let Value::Object(o) = &mut v { o.extend(rest.into_iter().map(|(k, x)| (k.to_owned(), x))) }
        Some(v)
    }).collect::<Vec<_>>())
}

/// The files of the pictures among these.
pub fn files(all: &[Thing]) -> impl Iterator<Item = u64> + '_ {
    all.iter().filter_map(|t| if let What::Picture { file, .. } = t.what { Some(file) } else { None })
}

/// Every arrow leads from something to something.
pub fn joined(put: &[Thing], there: &[Thing], gone: &std::collections::HashSet<u64>) -> bool {
    let is = |id: u64| !gone.contains(&id) && put.iter().chain(there).any(|t| t.id == id && !matches!(t.what, What::Arrow { .. }));
    put.iter().all(|t| if let What::Arrow { from, to, .. } = t.what { from != to && is(from) && is(to) } else { true })
}

/// Which of these were `known` to be there and aren't any more. An arrow goes with what it joins.
pub fn off(put: &[Value], known: &[Value], there: &[Thing]) -> Vec<bool> {
    let s = |v: &Value, k: &str| v.get(k).and_then(|x| x.as_str()).and_then(|x| u64::from_str_radix(x, 16).ok());
    let gone: std::collections::HashSet<u64> = known.iter().filter_map(|k| u64::from_str_radix(k.as_str()?, 16).ok()).filter(|k| there.iter().all(|t| t.id != *k)).collect();
    put.iter().map(|v| !gone.is_empty() && ["id", "from", "to"].iter().any(|k| s(v, k).is_some_and(|n| gone.contains(&n)))).collect()
}

/// What it wants to be there. One without an id is new. A note on a canvas can be moved, and put there by its id.
pub fn read(all: &[Value], there: &[Thing]) -> Result<Vec<Thing>, String> {
    if all.len() > MOST { return Err(format!("Up to {MOST} things at once.")) }
    let mut top = there.iter().map(|t| t.pos).fold(0.0, f64::max);
    all.iter().map(|v| {
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().chars().take(LONG).collect::<String>();
        let n = |k: &str| v.get(k).and_then(Value::as_f64).map(|n| (n as f32).clamp(-1e6, 1e6)).filter(|n| !n.is_nan());
        let id = |k: &str| v.get(k).and_then(|x| x.as_str()).and_then(|x| u64::from_str_radix(x, 16).ok());
        let on = |k: &str| v.get(k).and_then(|x| x.as_bool()).unwrap_or(false);
        let old = id("id").and_then(|i| there.iter().find(|t| t.id == i));
        let at: P = [n("x").unwrap_or(0.0), n("y").unwrap_or(0.0)];
        let h = Hue::ALL.iter().find(|x| x.1.eq_ignore_ascii_case(&s("hue"))).map_or(Hue::Grey, |x| x.0);
        // Its own size, as `[w, h]`. A plugin from before there was one doesn't know it, and doesn't take it away.
        let room = match v.get("own") {
            Some(o) => o.as_array().and_then(|o| Some([0, 1].map(|i| o.get(i).and_then(Value::as_f64).map(|n| (n as f32).clamp(8.0, 4000.0)))).and_then(|[w, h]| Some([w?, h?]))),
            None => old.and_then(Thing::own).filter(|_| s("is") != "card"),
        };
        // One that was made before there were pictures sees a card, and the picture stays one.
        let pictured = old.and_then(|t| if let What::Picture { file, name, .. } = &t.what { Some((*file, name.clone())) } else { None });
        let what = match s("is").as_str() {
            "picture" | "card" if s("is") == "picture" || pictured.is_some() => {
                let side = |k: &str| n(k).unwrap_or(240.0).clamp(24.0, 4000.0);
                let (file, name) = id("file").map(|f| (f, s("words"))).or(pictured).ok_or("A picture has a file.")?;
                What::Picture { at, size: [side("w"), side("h")], file, name }
            }
            "shape" => What::Shape { at, key: s("sign"), name: s("words"), sub: s("more"), room },
            "card" => What::Card { at, wide: room.map_or_else(|| n("w").filter(|w| *w > 0.0).unwrap_or(220.0).max(140.0), |r| r[0]).clamp(80.0, 4000.0), tall: room.map(|r| r[1]).filter(|h| (h - crate::apps::canvas::words_tall(&s("words"), room.map_or(220.0, |r| r[0])).max(84.0)).abs() > 1.0), words: s("words"), hue: h },
            "area" => What::Area { at, size: [n("w").unwrap_or(420.0).max(160.0), n("h").unwrap_or(280.0).max(110.0)], name: s("words"), hue: h },
            // Which note it is stays as it was, when the plugin may not know.
            "note" => What::Note { at, note: id("note").or(match old.map(|t| &t.what) { Some(What::Note { note, .. }) => Some(*note), _ => None }).ok_or("That note isn\u{2019}t there.")?, room },
            "pen" => {
                let line: Vec<P> = v.get("line").and_then(|l| l.as_array()).unwrap_or_default().iter().take(LONG).filter_map(|p| { let p = p.as_array()?; Some([p.first()?.as_f64()? as f32, p.get(1)?.as_f64()? as f32]) }).filter(|p| p[0].is_finite() && p[1].is_finite()).collect();
                if line.len() < 2 { return Err("A line has at least two points.".to_owned()) }
                What::Pen { line }
            }
            "arrow" => What::Arrow { from: id("from").ok_or("An arrow goes from one thing to another.")?, to: id("to").ok_or("An arrow goes from one thing to another.")?, words: s("words"), dash: on("dash"), both: on("both") },
            x => return Err(format!("Nobody knows what \u{201c}{x}\u{201d} is on a canvas.")),
        };
        let pos = old.map_or_else(|| { top += 1.0; top }, |t| t.pos);
        Ok(Thing { id: id("id").unwrap_or_else(crate::doc::new_id), pos, what })
    }).collect()
}
