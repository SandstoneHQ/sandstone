//! Canvases as files that other apps read: JSON Canvas 1.0, which Obsidian and others use (jsoncanvas.org).
//!
//! What it has no word for is said in fields of our own, which others leave alone: the logo of a shape, dashed
//! arrows and lines drawn by hand. Read here again, such a file gives the same canvas.

use std::collections::{HashMap, HashSet};

use rune_json::Value;

use super::thing::{AREA_LEAST, CARD, Hue, P, Thing, What};

/// What a file on a canvas is here.
pub enum Shows {
    Note(u64),
    /// A picture, and what it is called.
    Picture(u64, String),
    /// Something else. This says what it is.
    Words(String),
}

fn colour(h: Hue) -> Option<&'static str> {
    match h {
        Hue::Red => Some("1"),
        Hue::Yellow => Some("3"),
        Hue::Green => Some("4"),
        Hue::Blue => Some("5"),
        Hue::Violet => Some("6"),
        Hue::Grey => None,
    }
}

/// The nearest of ours to one of its six colours or to `#a1b2c3`.
fn hue(s: &str) -> Hue {
    match s {
        "1" => return Hue::Red,
        "2" | "3" => return Hue::Yellow,
        "4" => return Hue::Green,
        "5" => return Hue::Blue,
        "6" => return Hue::Violet,
        _ => {}
    }
    let Some(n) = s.strip_prefix('#').filter(|h| h.len() == 6).and_then(|h| u32::from_str_radix(h, 16).ok()) else { return Hue::Grey };
    let [r, g, b] = [16, 8, 0].map(|k| (n >> k & 255) as f32);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let d = most - least;
    if d < 24.0 { return Hue::Grey }
    let turn = if most == r { ((g - b) / d).rem_euclid(6.0) } else if most == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 } * 60.0;
    match turn {
        20.0..75.0 => Hue::Yellow,
        75.0..170.0 => Hue::Green,
        170.0..250.0 => Hue::Blue,
        250.0..335.0 => Hue::Violet,
        _ => Hue::Red,
    }
}

/// The canvas as a file. `file` says where a note is among the files, `picture` where a picture is, and `pictured` whether a
/// note has one.
pub fn write(things: &[Thing], file: &dyn Fn(u64) -> Option<String>, picture: &dyn Fn(u64) -> Option<String>, pictured: &dyn Fn(u64) -> bool) -> String {
    let s = |v: &str| Value::String(v.to_owned());
    let n = |v: f32| Value::Int(v.round() as i64);
    let id = |v: u64| Value::String(format!("{v:016x}"));
    let object = |o: Vec<(&str, Value)>| Value::Object(o.into_iter().map(|(k, v)| (k.to_owned(), v)).collect());
    let (mut nodes, mut edges, mut pens) = (Vec::new(), Vec::new(), Vec::new());
    let mut there = HashSet::new();
    for t in things {
        let size = t.size(pictured);
        let mut o = vec![("id", id(t.id))];
        let mut paint = None;
        match &t.what {
            What::Shape { key, name, sub, .. } => o.extend([("type", s("text")), ("text", s(&if sub.is_empty() { name.clone() } else { format!("{name}\n{sub}") })), ("shape", s(key))]),
            What::Card { words, hue, .. } => {
                o.extend([("type", s("text")), ("text", s(words))]);
                paint = colour(*hue);
            }
            What::Note { note, .. } => {
                let Some(f) = file(*note) else { continue };
                o.extend([("type", s("file")), ("file", s(&f))]);
            }
            What::Picture { file, .. } => {
                let Some(f) = picture(*file) else { continue };
                o.extend([("type", s("file")), ("file", s(&f))]);
            }
            What::Area { name, hue, .. } => {
                o.extend([("type", s("group")), ("label", s(name))]);
                paint = colour(*hue);
            }
            What::Pen { line } => {
                pens.push(Value::Array(line.iter().flatten().map(|v| Value::Float((f64::from(*v) * 10.0).round() / 10.0)).collect()));
                continue;
            }
            What::Arrow { .. } => continue,
        }
        let at = t.at().unwrap_or_default();
        o.extend([("x", n(at[0])), ("y", n(at[1])), ("width", n(size[0])), ("height", n(size[1]))]);
        if let Some(c) = paint { o.push(("color", s(c))) }
        there.insert(t.id);
        nodes.push(object(o));
    }
    for t in things {
        let What::Arrow { from, to, words, dash, both } = &t.what else { continue };
        if !there.contains(from) || !there.contains(to) { continue }
        let mut o = vec![("id", id(t.id)), ("fromNode", id(*from)), ("toNode", id(*to))];
        if *both { o.push(("fromEnd", s("arrow"))) }
        if !words.is_empty() { o.push(("label", s(words))) }
        if *dash { o.push(("dash", Value::Bool(true))) }
        edges.push(object(o));
    }
    let mut all = vec![("nodes", Value::Array(nodes)), ("edges", Value::Array(edges))];
    if !pens.is_empty() { all.push(("pens", Value::Array(pens))) }
    // Words on our cards are only words. Those from elsewhere are Markdown.
    all.push(("plain", Value::Bool(true)));
    rune_json::to_string(&object(all)).unwrap_or_default()
}

/// What such a file holds, and how many arrows had to stay behind because they lead to a whole area. `None` when it
/// isn't one. `words` makes plain words of Markdown.
pub fn read(text: &str, file: &mut dyn FnMut(&str) -> Shows, words: &dyn Fn(&str) -> String) -> Option<(Vec<Thing>, usize)> {
    if text.trim().is_empty() {
        // What Obsidian makes of a new one.
        return Some((Vec::new(), 0));
    }
    let v = rune_json::parse_owned(text).ok()?;
    let str_of = |o: &Value, k: &str| o.get(k).and_then(|x| x.as_str()).map(str::to_owned);
    let num = |o: &Value, k: &str| o.get(k).and_then(Value::as_f64).map(|n| n as f32).filter(|n| n.is_finite() && n.abs() < 1e7);
    let list = |k: &str| v.get(k).and_then(|x| x.as_array()).map(<[Value]>::to_vec).unwrap_or_default();
    if !matches!(v, Value::Object(_)) { return None }
    let plain = v.get("plain").and_then(|x| x.as_bool()).unwrap_or(false);
    let mut out: Vec<Thing> = Vec::new();
    let (mut ids, mut areas) = (HashMap::new(), HashSet::new());
    let mut add = |what: What| {
        let id = out.len() as u64 + 1;
        out.push(Thing { id, pos: id as f64, what });
        id
    };
    for o in list("nodes") {
        let (Some(name), Some(x), Some(y)) = (str_of(&o, "id"), num(&o, "x"), num(&o, "y")) else { continue };
        let at: P = [x, y];
        let (w, h) = (num(&o, "width").unwrap_or(CARD), num(&o, "height").unwrap_or(0.0));
        let hue = str_of(&o, "color").map_or(Hue::Grey, |c| hue(&c));
        let card = |words: String| What::Card { at, wide: w.clamp(80.0, 4000.0), tall: None, words, hue };
        let text = str_of(&o, "text").unwrap_or_default();
        let what = match str_of(&o, "type").as_deref() {
            Some("group") => What::Area { at, size: [w.max(AREA_LEAST[0]), h.max(AREA_LEAST[1])], name: str_of(&o, "label").unwrap_or_default(), hue },
            Some("file") => match file(&str_of(&o, "file").unwrap_or_default()) {
                Shows::Note(note) => What::Note { at, note, room: None },
                Shows::Picture(file, name) => What::Picture { at, size: [w, if h > 0.0 { h } else { w }].map(|n| n.clamp(24.0, 4000.0)), file, name },
                Shows::Words(w) => card(w),
            },
            Some("link") => card(str_of(&o, "url").unwrap_or_default()),
            Some("text") => match str_of(&o, "shape") {
                Some(key) => {
                    let (name, sub) = text.split_once('\n').unwrap_or((&text, ""));
                    What::Shape { at, key, name: name.into(), sub: sub.into(), room: None }
                }
                None => card(if plain { text } else { words(&text) }),
            },
            _ => continue,
        };
        let area = matches!(what, What::Area { .. });
        // Drawn larger or smaller than usual, it stays that way. A note is taller with a picture, which isn't known here.
        let mut t = Thing { id: 0, pos: 0.0, what };
        let near = |of: P| (of[0] - w).abs() <= 1.0 && (of[1] - h).abs() <= 1.0;
        if h > 0.0 && !near(t.size(&|_| false)) && !near(t.size(&|_| true)) { t.give(Some([w, h])) }
        let id = add(t.what);
        if area { areas.insert(id); }
        ids.insert(name, id);
    }
    let mut lost = 0;
    for o in list("edges") {
        let end = |k: &str| str_of(&o, k).and_then(|n| ids.get(&n).copied());
        let (Some(mut from), Some(mut to)) = (end("fromNode"), end("toNode")) else { continue };
        if from == to || areas.contains(&from) || areas.contains(&to) {
            lost += 1;
            continue;
        }
        let tip = |k: &str, usual: bool| str_of(&o, k).map_or(usual, |e| e == "arrow");
        let (back, on) = (tip("fromEnd", false), tip("toEnd", true));
        if back && !on { std::mem::swap(&mut from, &mut to) }
        add(What::Arrow { from, to, words: str_of(&o, "label").unwrap_or_default(), dash: o.get("dash").and_then(|x| x.as_bool()).unwrap_or(false), both: back && on });
    }
    for p in list("pens") {
        let all: Vec<f32> = p.as_array().into_iter().flatten().filter_map(Value::as_f64).map(|n| n as f32).filter(|n| n.is_finite()).collect();
        let line: Vec<P> = all.chunks_exact(2).map(|p| [p[0], p[1]]).collect();
        if line.len() > 1 { add(What::Pen { line }); }
    }
    Some((out, lost))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plainly(s: &str) -> String {
        s.replace("**", "")
    }

    #[test]
    fn a_canvas_goes_out_and_comes_back_the_same() {
        let all: Vec<Thing> = [
            What::Area { at: [0.0, 0.0], size: [420.0, 260.0], name: "Ours".into(), hue: Hue::Blue },
            What::Shape { at: [10.0, -4.0], key: "redis".into(), name: "Redis".into(), sub: "sessions".into(), room: None },
            What::Card { at: [0.0, 300.0], wide: 220.0, tall: None, words: "**two**\nlines".into(), hue: Hue::Violet },
            What::Note { at: [1.0, 2.0], note: 77, room: None },
            What::Picture { at: [500.0, 20.0], size: [320.0, 213.0], file: 78, name: "Yard.jpg".into() },
            What::Arrow { from: 2, to: 3, words: "saves".into(), dash: true, both: false },
            What::Arrow { from: 3, to: 4, words: String::new(), dash: false, both: true },
            What::Pen { line: vec![[1.0, 2.0], [3.0, 4.5]] },
        ].into_iter().enumerate().map(|(i, what)| Thing { id: i as u64 + 1, pos: i as f64 + 1.0, what }).collect();
        let text = write(&all, &|n| (n == 77).then(|| "A folder/The note.md".into()), &|n| (n == 78).then(|| "Files/Yard.jpg".into()), &|_| false);
        let (back, lost) = read(&text, &mut |f| match f { "A folder/The note.md" => Shows::Note(77), "Files/Yard.jpg" => Shows::Picture(78, "Yard.jpg".into()), _ => Shows::Words(f.into()) }, &plainly).unwrap();
        assert_eq!((back, lost), (all, 0));
        // A note that stays here takes its arrows with it.
        let (back, _) = read(&write(&back_of(&text), &|_| None, &|_| None, &|_| false), &mut |f| Shows::Words(f.into()), &plainly).unwrap();
        assert_eq!(back.iter().filter(|t| matches!(t.what, What::Arrow { .. })).count(), 1);
    }

    fn back_of(text: &str) -> Vec<Thing> {
        read(text, &mut |_| Shows::Note(77), &plainly).unwrap().0
    }

    #[test]
    fn one_from_obsidian_is_read() {
        let text = r##"{"nodes":[
            {"id":"g","type":"group","x":-20,"y":-40,"width":900,"height":500,"label":"Plan","color":"5"},
            {"id":"a","type":"text","text":"**Buy** seeds","x":0,"y":0,"width":250,"height":60,"color":"#e0a020"},
            {"id":"b","type":"file","file":"Places/Shed.md","x":400,"y":0,"width":400,"height":400},
            {"id":"c","type":"link","url":"https://example.com","x":0,"y":200,"width":400,"height":400},
            {"id":"d","type":"rocket","x":0,"y":0,"width":1,"height":1}],
            "edges":[{"id":"1","fromNode":"a","fromSide":"right","toNode":"b","toSide":"left","label":"in"},
            {"id":"2","fromNode":"a","toNode":"g"},{"id":"3","fromNode":"b","toNode":"c","fromEnd":"arrow","toEnd":"none"},{"id":"4","fromNode":"a","toNode":"nowhere"}]}"##;
        let (all, lost) = read(text, &mut |f| if f.ends_with("Shed.md") { Shows::Note(5) } else { Shows::Words(f.into()) }, &plainly).unwrap();
        let what: Vec<What> = all.into_iter().map(|t| t.what).collect();
        assert_eq!(what, [
            What::Area { at: [-20.0, -40.0], size: [900.0, 500.0], name: "Plan".into(), hue: Hue::Blue },
            What::Card { at: [0.0, 0.0], wide: 250.0, tall: Some(60.0), words: "Buy seeds".into(), hue: Hue::Yellow },
            // As large as it was drawn there.
            What::Note { at: [400.0, 0.0], note: 5, room: Some([400.0, 400.0]) },
            What::Card { at: [0.0, 200.0], wide: 400.0, tall: Some(400.0), words: "https://example.com".into(), hue: Hue::Grey },
            What::Arrow { from: 2, to: 3, words: "in".into(), dash: false, both: false },
            What::Arrow { from: 4, to: 3, words: String::new(), dash: false, both: false },
        ]);
        assert_eq!(lost, 1, "the one to the area");
    }

    #[test]
    fn what_is_not_a_canvas_is_said() {
        let no = |s: &str| read(s, &mut |f| Shows::Words(f.into()), &plainly).map(|x| x.0.len());
        assert_eq!((no("not json"), no("[1]"), no(""), no("{}")), (None, None, Some(0), Some(0)));
        // Numbers that no canvas has, and fields of another kind.
        assert_eq!(no(r#"{"nodes":[{"id":"a","type":"text","x":1e300,"y":0},{"id":3,"x":"1"},7],"edges":{"a":1},"pens":[[1],"x"]}"#), Some(0));
    }

    #[test]
    fn colours_go_to_the_nearest() {
        for (c, h) in [("#ff3030", Hue::Red), ("#fb923c", Hue::Yellow), ("#22c55e", Hue::Green), ("#0ea5e9", Hue::Blue), ("#a855f7", Hue::Violet), ("#808080", Hue::Grey), ("#e11d48", Hue::Red), ("nonsense", Hue::Grey)] {
            assert_eq!(hue(c), h, "{c}");
        }
    }
}
