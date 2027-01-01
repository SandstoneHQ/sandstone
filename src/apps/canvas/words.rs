//! A canvas as lines of text, which is the way agents write one:
//!
//! ```text
//! Phone app -> API -> PostgreSQL: saves
//! [Our servers]
//! API --> Email (once a day)
//! ```

use std::collections::{BTreeMap, HashMap};

use super::thing::{Hue, P, Thing, What};
use super::{Shape, all_shapes, shape};
use crate::doc::new_id;

/// The shape that something called this is likely to be.
pub fn guess(name: &str) -> &'static Shape {
    let said: Vec<String> = name.to_lowercase().split(|c: char| !c.is_alphanumeric() && c != '.' && c != '+' && c != '#').filter(|w| !w.is_empty()).map(str::to_owned).collect();
    let has = |words: &str| {
        let want: Vec<&str> = words.split(' ').collect();
        said.windows(want.len()).any(|w| w.iter().zip(&want).all(|(a, b)| a == b))
    };
    let called = all_shapes().filter(|s| has(&s.name.to_lowercase()) || has(s.key)).max_by_key(|s| s.name.len());
    called.or_else(|| all_shapes().find(|s| s.also.split(' ').any(|w| w.len() > 1 && has(w)))).unwrap_or_else(|| shape("service"))
}

struct Node {
    id: u64,
    name: String,
    sub: String,
    area: String,
}

/// A name and what is in brackets after it.
fn parts(s: &str) -> (&str, &str) {
    let s = s.trim();
    match s.strip_suffix(')').and_then(|r| r.rsplit_once('(')) {
        Some((name, sub)) if !name.trim().is_empty() => (name.trim(), sub.trim()),
        _ => (s, ""),
    }
}

const ARROWS: [&str; 4] = ["<->", "-->", "->", "\u{2192}"];

/// The first arrow in `s`, as what is before it, the arrow and what is after it.
fn cut(s: &str) -> Option<(&str, &'static str, &str)> {
    let (at, a) = ARROWS.iter().filter_map(|a| Some((s.find(a)?, *a))).min_by_key(|(at, a)| (*at, std::cmp::Reverse(a.len())))?;
    Some((&s[..at], a, &s[at + a.len()..]))
}

/// What the lines say, laid out from left to right with an area below another.
pub fn read(text: &str) -> Vec<Thing> {
    let mut nodes: Vec<Node> = Vec::new();
    let mut arrows: Vec<Thing> = Vec::new();
    let mut area = String::new();
    let mut node = |s: &str, area: &str, first: bool| -> Option<usize> {
        let (name, sub) = parts(s);
        if name.is_empty() {
            return None;
        }
        let same = name.to_lowercase();
        let i = nodes.iter().position(|n| n.name.to_lowercase() == same).unwrap_or_else(|| {
            nodes.push(Node { id: new_id(), name: name.into(), sub: String::new(), area: area.into() });
            nodes.len() - 1
        });
        if first && nodes[i].area.is_empty() {
            nodes[i].area = area.into();
        }
        if !sub.is_empty() {
            nodes[i].sub = sub.into();
        }
        Some(i)
    };
    let mut joins: Vec<(usize, usize)> = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if let Some(a) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            area = a.trim().to_owned();
            continue;
        }
        let Some((start, mut kind, mut rest)) = cut(line) else {
            node(line, &area, true);
            continue;
        };
        let mut last = node(start, &area, true);
        loop {
            let next = cut(rest);
            // The words after the last colon belong to the last arrow.
            let (to, words) = match next {
                Some((to, ..)) => (to, ""),
                None => rest.split_once(": ").map_or((rest.trim_end().trim_end_matches(':'), ""), |(a, b)| (a, b.trim())),
            };
            let to = node(to, &area, false);
            if let (Some(a), Some(b)) = (last, to) {
                arrows.push(Thing { id: new_id(), pos: 0.0, what: What::Arrow { from: a as u64, to: b as u64, words: words.into(), dash: kind == "-->", both: kind == "<->" } });
                joins.push((a, b));
            }
            last = to.or(last);
            match next {
                Some((_, k, r)) => (kind, rest) = (k, r),
                None => break,
            }
        }
    }
    // Each goes one step further right than what leads to it.
    let n = nodes.len();
    let mut rank = vec![0; n];
    for _ in 0..n {
        let mut moved = false;
        for (a, b) in &joins {
            if rank[*b] < rank[*a] + 1 && rank[*a] + 1 < n {
                (rank[*b], moved) = (rank[*a] + 1, true);
            }
        }
        if !moved {
            break;
        }
    }
    // A circle pushes its things far to the right. They keep their order, without the empty steps.
    let mut used: Vec<usize> = rank.clone();
    used.sort_unstable();
    used.dedup();
    let rank: Vec<usize> = rank.iter().map(|r| used.iter().position(|u| u == r).unwrap_or(0)).collect();
    const STEP: P = [330.0, 88.0];
    const TALL: f32 = 64.0;
    const WIDE: f32 = 220.0;
    let mut bands: Vec<&str> = Vec::new();
    for n in &nodes {
        if !bands.contains(&n.area.as_str()) {
            bands.push(&n.area);
        }
    }
    let (mut areas, mut shapes, mut y) = (Vec::new(), Vec::new(), 60.0);
    for band in bands {
        let mut cols: BTreeMap<usize, Vec<&Node>> = BTreeMap::new();
        for (i, n) in nodes.iter().enumerate().filter(|(_, n)| n.area == band) {
            cols.entry(rank[i]).or_default().push(n);
        }
        let tall = |n: usize| n as f32 * STEP[1] - (STEP[1] - TALL);
        let h = tall(cols.values().map(Vec::len).max().unwrap_or(1));
        let (lo, hi) = (cols.keys().next().copied().unwrap_or(0) as f32, cols.keys().next_back().copied().unwrap_or(0) as f32);
        let named = !band.is_empty();
        let top = y + if named { 56.0 } else { 0.0 };
        if named {
            areas.push(Thing { id: new_id(), pos: 0.0, what: What::Area {
                at: [30.0 + lo * STEP[0], y], size: [(hi - lo) * STEP[0] + WIDE + 60.0, h + 86.0], name: band.into(), hue: Hue::Grey,
            } });
        }
        for (r, col) in &cols {
            for (i, n) in col.iter().enumerate() {
                shapes.push(Thing { id: n.id, pos: 0.0, what: What::Shape {
                    at: [60.0 + *r as f32 * STEP[0], (top + (h - tall(col.len())) / 2.0 + i as f32 * STEP[1]).round()], key: Some(guess(&n.name)).filter(|s| s.key != "service").unwrap_or_else(|| guess(&n.sub)).key.into(), name: n.name.clone(), sub: n.sub.clone(), room: None,
                } });
            }
        }
        y = top + h + if named { 30.0 } else { 0.0 } + 50.0;
    }
    for a in &mut arrows {
        if let What::Arrow { from, to, .. } = &mut a.what {
            (*from, *to) = (nodes[*from as usize].id, nodes[*to as usize].id);
        }
    }
    let mut all: Vec<Thing> = areas.into_iter().chain(shapes).chain(arrows).collect();
    for (i, t) in all.iter_mut().enumerate() {
        t.pos = i as f64 + 1.0;
    }
    all
}

/// The canvas as lines. `title` gives the titles of notes.
pub fn write(things: &[Thing], title: impl Fn(u64) -> Option<String>) -> String {
    let one = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut names: HashMap<u64, String> = HashMap::new();
    for t in things {
        let name = match &t.what {
            What::Shape { name, key, .. } => if name.trim().is_empty() { shape(key).name.to_owned() } else { one(name) },
            What::Card { words, .. } => one(words),
            What::Note { note, .. } => title(*note).unwrap_or_default(),
            What::Picture { name, .. } => if name.trim().is_empty() { "Picture".to_owned() } else { one(name) },
            _ => continue,
        };
        // Two that are called the same would be one when it is read again.
        let name = if name.is_empty() { "Card".to_owned() } else { name };
        let same = names.values().filter(|n| **n == name || n.strip_prefix(&name).is_some_and(|r| r.trim_start().parse::<u32>().is_ok())).count();
        names.insert(t.id, if same > 0 { format!("{name} {}", same + 1) } else { name });
    }
    let areas: Vec<(&Thing, P, P, &str)> = things.iter().filter_map(|t| match &t.what {
        What::Area { at, size, name, .. } => Some((t, *at, *size, name.as_str())),
        _ => None,
    }).collect();
    // The smallest area around it: an area can be inside another.
    let inside = |t: &Thing| {
        let p = t.at()?;
        areas.iter().filter(|(_, a, s, _)| p[0] >= a[0] && p[1] >= a[1] && p[0] < a[0] + s[0] && p[1] < a[1] + s[1])
            .min_by(|a, b| (a.2[0] * a.2[1]).total_cmp(&(b.2[0] * b.2[1]))).map(|a| a.0.id)
    };
    let mut out = String::new();
    let mut arrows = String::new();
    for t in things {
        let What::Arrow { from, to, words, dash, both } = &t.what else { continue };
        let (Some(a), Some(b)) = (names.get(from), names.get(to)) else { continue };
        let kind = if *both { "<->" } else if *dash { "-->" } else { "->" };
        arrows.push_str(&format!("{a} {kind} {b}{}\n", if words.trim().is_empty() { String::new() } else { format!(": {}", one(words)) }));
    }
    for area in std::iter::once(None).chain(areas.iter().map(Some)) {
        // The arrows come before the areas: after one, they would say what is in it.
        if area.is_some() && !arrows.is_empty() {
            out.push_str(&format!("{}\n", std::mem::take(&mut arrows)));
        }
        let mine: Vec<&Thing> = things.iter().filter(|t| t.solid() && names.contains_key(&t.id) && inside(t) == area.map(|a| a.0.id)).collect();
        if mine.is_empty() {
            continue;
        }
        if let Some((.., name)) = area {
            out.push_str(&format!("[{}]\n", one(name)));
        }
        for t in mine {
            out.push_str(&names[&t.id]);
            if let What::Shape { sub, .. } = &t.what
                && !sub.trim().is_empty()
            {
                out.push_str(&format!(" ({})", one(sub)));
            }
            out.push('\n');
        }
        out.push('\n');
    }
    out.push_str(&arrows);
    out.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = "Phone app -> API\n\n[Our servers]\nAPI -> Worker -> PostgreSQL: saves\nAPI -> Redis\nWorker --> Email: once a day";

    fn shapes(all: &[Thing]) -> Vec<(String, String)> {
        all.iter().filter_map(|t| if let What::Shape { name, key, .. } = &t.what { Some((name.clone(), key.clone())) } else { None }).collect()
    }

    fn arrows(all: &[Thing]) -> Vec<String> {
        let name = |id: &u64| all.iter().find_map(|t| match &t.what { What::Shape { name, .. } if t.id == *id => Some(name.clone()), _ => None }).unwrap();
        all.iter().filter_map(|t| match &t.what {
            What::Arrow { from, to, words, dash, both } => Some(format!("{}{}{} {words}", name(from), if *both { "<>" } else if *dash { ".." } else { ">" }, name(to)).trim().to_owned()),
            _ => None,
        }).collect()
    }

    #[test]
    fn lines_become_shapes_arrows_and_areas() {
        let all = read(EXAMPLE);
        let s = shapes(&all);
        assert!(s.contains(&("PostgreSQL".into(), "postgresql".into())) && s.contains(&("Redis".into(), "redis".into())), "{s:?}");
        assert!(s.contains(&("Phone app".into(), "phone".into())) && s.contains(&("API".into(), "api".into())), "{s:?}");
        assert_eq!(s.len(), 6);
        assert_eq!(arrows(&all), ["Phone app>API", "API>Worker", "Worker>PostgreSQL saves", "API>Redis", "Worker..Email once a day"]);
        assert_eq!(all.iter().filter(|t| matches!(&t.what, What::Area { name, .. } if name == "Our servers")).count(), 1);
    }

    #[test]
    fn nothing_that_was_laid_out_covers_something_else() {
        let all = read(&format!("{EXAMPLE}\nOne\nTwo\nThree -> One\n[More]\nFour -> Five <-> Six\nFive -> Four"));
        let solid: Vec<[f32; 4]> = all.iter().filter(|t| t.solid()).map(|t| { let (p, s) = (t.at().unwrap(), t.size(&|_| false)); [p[0], p[1], s[0], s[1]] }).collect();
        for (i, a) in solid.iter().enumerate() {
            for b in &solid[i + 1..] {
                assert!(a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1], "{a:?} and {b:?}");
            }
        }
    }

    #[test]
    fn text_comes_back_as_it_was_meant() {
        let once = read("A (first) -> B: says it\nB <-> C\n[Home]\nC --> D");
        let text = write(&once, |_| None);
        let twice = read(&text);
        assert_eq!(arrows(&once), arrows(&twice), "{text}");
        assert_eq!(write(&twice, |_| None), text);
        assert!(text.contains("A (first)") && text.contains("[Home]"), "{text}");
    }

    #[test]
    fn two_with_the_same_name_stay_two() {
        let one = |id, x| Thing { id, pos: id as f64, what: What::Shape { at: [x, 0.0], key: "server".into(), name: "Server".into(), sub: String::new(), room: None } };
        let all = [one(1, 0.0), one(2, 300.0), Thing { id: 3, pos: 3.0, what: What::Arrow { from: 1, to: 2, words: String::new(), dash: false, both: false } }];
        assert_eq!(write(&all, |_| None), "Server\nServer 2\n\nServer -> Server 2");
    }

    #[test]
    fn odd_lines_do_no_harm() {
        for s in ["", "\n\n", "->", "A ->", "-> B", "A -> -> B", "[", "[]", "()", "(x)", "A: b", "A -> B:", "<->", "a -> a", "A -> B: c: d -> e"] {
            let all = read(s);
            assert!(all.iter().all(|t| !matches!(&t.what, What::Shape { name, .. } if name.is_empty())), "{s}");
        }
        assert_eq!(arrows(&read("A \u{2192} B")), ["A>B"]);
    }

    #[test]
    fn names_get_their_shape() {
        for (name, key) in [("Our Redis cluster", "redis"), ("Go", "go"), ("Google Cloud", "googlecloud"), ("Mongodb", "mongodb"), ("Checkout", "service"), ("Customer", "user"), ("Cargo", "service"), ("S3", "bucket")] {
            assert_eq!(guess(name).key, key, "{name}");
        }
    }
}
