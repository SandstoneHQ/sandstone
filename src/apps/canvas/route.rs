//! The way of every arrow: straight if it can be, with as few corners as possible, and around what is in the way.

use std::collections::{HashMap, HashSet};

use super::thing::{P, Thing, What};

#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    /// The arrow.
    pub id: u64,
    /// Where it starts, turns and ends.
    pub way: Vec<P>,
    /// The middle of its longest part, where its words go.
    pub mid: P,
}

/// Where something is: its left, top, width and height.
pub type Rect = [f32; 4];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Side {
    Left,
    Right,
    Top,
    Bottom,
    Middle,
}

#[derive(Clone)]
struct Way {
    sides: (Side, Side),
    points: Vec<P>,
    /// Its turn is not half way.
    off: bool,
}

/// Between an arrow and what it points at.
const GAP: f32 = 7.0;

fn ways(a: Rect, b: Rect, da: f32, db: f32) -> Vec<Way> {
    use Side::{Bottom, Left, Middle, Right, Top};
    let mid = |r: Rect| [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0];
    let ([ax, ay], [bx, by]) = (mid(a), mid(b));
    let (right, down) = (bx >= ax, by >= ay);
    let (xa, xb) = if right { (a[0] + a[2], b[0] - GAP) } else { (a[0], b[0] + b[2] + GAP) };
    let (ya, yb) = if down { (a[1] + a[3], b[1] - GAP) } else { (a[1], b[1] + b[3] + GAP) };
    // One straight line, when the two sides face each other.
    let straight = |p: f32, q: f32, k: usize, slack: f32| {
        let (lo, hi) = (a[k].max(b[k]) + 14.0, (a[k] + a[k + 2]).min(b[k] + b[k + 2]) - 14.0);
        (hi >= lo && (p - q).abs() <= slack).then(|| p.clamp(lo, hi))
    };
    let mut out = Vec::new();
    if if right { xb - xa > 16.0 } else { xa - xb > 16.0 } {
        let sides = if right { (Right, Left) } else { (Left, Right) };
        let (y1, y2) = (ay + da, by + db);
        match straight(y1, y2, 1, 26.0) {
            Some(y) => out.push(Way { sides, points: vec![[xa, y], [xb, y]], off: false }),
            None => out.extend([0.5, 0.2, 0.8].map(|t: f32| {
                let m = (xa + (xb - xa) * t).round();
                Way { sides, points: vec![[xa, y1], [m, y1], [m, y2], [xb, y2]], off: t != 0.5 }
            })),
        }
    }
    if if down { yb - ya > 16.0 } else { ya - yb > 16.0 } {
        let sides = if down { (Bottom, Top) } else { (Top, Bottom) };
        let (x1, x2) = (ax + da, bx + db);
        match straight(x1, x2, 0, 70.0) {
            Some(x) => out.push(Way { sides, points: vec![[x, ya], [x, yb]], off: false }),
            None => out.extend([0.5, 0.2, 0.8].map(|t: f32| {
                let m = (ya + (yb - ya) * t).round();
                Way { sides, points: vec![[x1, ya], [x1, m], [x2, m], [x2, yb]], off: t != 0.5 }
            })),
        }
    }
    // One corner.
    if (bx - ax).abs() > a[2] / 2.0 + 24.0 && (by - ay).abs() > b[3] / 2.0 + 24.0 {
        let sides = (if right { Right } else { Left }, if down { Top } else { Bottom });
        out.push(Way { sides, points: vec![[xa, ay + da], [bx + db, ay + da], [bx + db, yb]], off: false });
    }
    if (by - ay).abs() > a[3] / 2.0 + 24.0 && (bx - ax).abs() > b[2] / 2.0 + 24.0 {
        let sides = (if down { Bottom } else { Top }, if right { Left } else { Right });
        out.push(Way { sides, points: vec![[ax + da, ya], [ax + da, by + db], [xb, by + db]], off: false });
    }
    if out.is_empty() {
        out.push(Way { sides: (Middle, Middle), points: vec![[ax, ay], [bx, by]], off: false });
    }
    out
}

/// Over, under or beside everything a straight way would go through.
fn around(a: Rect, b: Rect, da: f32, db: f32, hit: &[Rect]) -> Vec<Way> {
    let mut out = Vec::new();
    for (k, sides) in [(1, [Side::Top, Side::Bottom]), (0, [Side::Left, Side::Right])] {
        let mid = |r: Rect, d: f32| r[1 - k] + r[3 - k] / 2.0 + d;
        let point = |along: f32, level: f32| if k == 1 { [along, level] } else { [level, along] };
        for (far, side) in [false, true].into_iter().zip(sides) {
            let edge = |r: &Rect| if far { r[k] + r[k + 2] } else { r[k] };
            let out_by = if far { 24.0 } else { -24.0 };
            for r in hit.iter().chain([&a, &b]) {
                let level = edge(r) + out_by;
                let clear = |r: Rect| if far { level > edge(&r) + 14.0 } else { level < edge(&r) - 14.0 };
                if clear(a) && clear(b) {
                    let end = edge(&b) + if far { GAP } else { -GAP };
                    out.push(Way { sides: (side, side), points: vec![point(mid(a, da), edge(&a)), point(mid(a, da), level), point(mid(b, db), level), point(mid(b, db), end)], off: false });
                }
            }
        }
    }
    out
}

/// How much of a detour this is. Going through something is worse than any other.
/// Everything that arrows go around, by where it is.
struct Solids {
    at: HashMap<u64, Rect>,
    cells: HashMap<(i32, i32), Vec<(u64, Rect)>>,
}

/// How large a cell of the index is.
const CELL: f32 = 220.0;

fn cell(v: f32) -> i32 {
    (v / CELL).floor() as i32
}

impl Solids {
    fn new(all: impl Iterator<Item = (u64, Rect)>) -> Solids {
        let mut s = Solids { at: all.collect(), cells: HashMap::new() };
        for (id, r) in &s.at {
            for x in cell(r[0])..=cell(r[0] + r[2]) {
                for y in cell(r[1])..=cell(r[1] + r[3]) {
                    s.cells.entry((x, y)).or_default().push((*id, *r));
                }
            }
        }
        s
    }

    /// Everything that a straight piece goes through or comes closer to than `m`. Each is told once.
    fn on(&self, a: P, b: P, m: f32, mut f: impl FnMut(u64, &Rect)) {
        let (x1, x2, y1, y2) = (a[0].min(b[0]) - m, a[0].max(b[0]) + m, a[1].min(b[1]) - m, a[1].max(b[1]) + m);
        let (cx, cy) = (cell(x1), cell(y1));
        for x in cx..=cell(x2) {
            for y in cy..=cell(y2) {
                for (id, r) in self.cells.get(&(x, y)).into_iter().flatten() {
                    if x2 > r[0] && x1 < r[0] + r[2] && y2 > r[1] && y1 < r[1] + r[3] && cell(r[0]).max(cx) == x && cell(r[1]).max(cy) == y {
                        f(*id, r);
                    }
                }
            }
        }
    }

    /// What a way goes through, without its two ends.
    fn through(&self, way: &[P], own: (u64, u64), most: usize, into: &mut Vec<Rect>) {
        let from = into.len();
        for p in way.windows(2) {
            self.on(p[0], p[1], 8.0, |id, r| {
                if id != own.0 && id != own.1 && into.len() < from + most && !into.contains(r) {
                    into.push(*r);
                }
            });
        }
    }
}

/// What a way costs, or nothing when that is more than `most`.
fn cost(w: &Way, solid: &Solids, own: (u64, u64), most: f32) -> Option<f32> {
    let long: f32 = w.points.windows(2).map(|p| far(p[0], p[1])).sum();
    let mut c = long + (w.points.len() - 2) as f32 * 60.0 + if w.off { 25.0 } else { 0.0 };
    for p in w.points.windows(2) {
        if c >= most {
            return None;
        }
        let mut hits = 0;
        solid.on(p[0], p[1], 8.0, |id, r| {
            // It touches what it joins, and only counts when it goes inside.
            let inside = || p[0][0].max(p[1][0]) > r[0] + 2.0 && p[0][0].min(p[1][0]) < r[0] + r[2] - 2.0 && p[0][1].max(p[1][1]) > r[1] + 2.0 && p[0][1].min(p[1][1]) < r[1] + r[3] - 2.0;
            hits += i32::from((id != own.0 && id != own.1) || inside());
        });
        c += hits as f32 * 2000.0;
    }
    (c < most).then_some(c)
}

pub fn routes(things: &[Thing], rect: impl Fn(&Thing) -> Option<Rect>) -> Vec<Route> {
    some_routes(things, rect, |_, _, _| true)
}

/// The routes of the arrows that `which` wants, by their id and what they join.
pub fn some_routes(things: &[Thing], rect: impl Fn(&Thing) -> Option<Rect>, which: impl Fn(u64, u64, u64) -> bool) -> Vec<Route> {
    let solid = Solids::new(things.iter().filter(|t| t.solid()).filter_map(|t| Some((t.id, rect(t)?))));
    let at = &solid.at;
    let best = |a: u64, b: u64, da: f32, db: f32, sides: Option<(Side, Side)>| {
        let (from, to) = (at[&a], at[&b]);
        let least = |best: &mut Option<(f32, Way)>, all: Vec<Way>| {
            for w in all.into_iter().filter(|w| sides.is_none_or(|s| w.sides == s)) {
                if let Some(c) = cost(&w, &solid, (a, b), best.as_ref().map_or(f32::INFINITY, |x| x.0)) {
                    *best = Some((c, w));
                }
            }
        };
        let mut best = None;
        least(&mut best, ways(from, to, da, db));
        // Going around one thing can lead through the next, which it then goes around too.
        let mut hit: Vec<Rect> = Vec::new();
        for _ in 0..4 {
            let Some((c, w)) = &best else { break };
            if *c < 2000.0 {
                break;
            }
            let n = hit.len();
            solid.through(&w.points, (a, b), 8, &mut hit);
            for w in around(from, to, da, db, &hit[n..]) {
                solid.through(&w.points, (a, b), 4, &mut hit);
            }
            if hit.len() == n {
                break;
            }
            least(&mut best, around(from, to, da, db, &hit[n..]));
        }
        best.map(|x| x.1)
    };
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    enum Goes {
        Out,
        In,
        Both,
    }
    let mut ports: HashMap<(u64, Side), HashSet<Goes>> = HashMap::new();
    let mut first = Vec::new();
    for t in things {
        let What::Arrow { from, to, both, .. } = &t.what else { continue };
        if from == to || !at.contains_key(from) || !at.contains_key(to) || !which(t.id, *from, *to) {
            continue;
        }
        let Some(w) = best(*from, *to, 0.0, 0.0, None) else { continue };
        ports.entry((*from, w.sides.0)).or_default().insert(if *both { Goes::Both } else { Goes::Out });
        ports.entry((*to, w.sides.1)).or_default().insert(if *both { Goes::Both } else { Goes::In });
        first.push((t.id, *from, *to, *both, w));
    }
    // What goes out and what comes in keep to their own place on a side, so that two arrows between the same things
    // are beside each other.
    let off = |id: u64, s: Side, g: Goes| if ports.get(&(id, s)).is_none_or(|p| p.len() < 2) { 0.0 } else {
        let out = if matches!(s, Side::Left | Side::Top) { 11.0 } else { -11.0 };
        match g { Goes::Out => out, Goes::In => -out, Goes::Both => 0.0 }
    };
    first.into_iter().map(|(id, a, b, both, w)| {
        let (da, db) = (off(a, w.sides.0, if both { Goes::Both } else { Goes::Out }), off(b, w.sides.1, if both { Goes::Both } else { Goes::In }));
        let way = if da == 0.0 && db == 0.0 { w.points } else { best(a, b, da, db, Some(w.sides)).unwrap_or(w).points };
        let long = way.windows(2).max_by(|p, q| far(p[0], p[1]).total_cmp(&far(q[0], q[1]))).map_or([way[0]; 2], |p| [p[0], p[1]]);
        Route { id, mid: [(long[0][0] + long[1][0]) / 2.0, (long[0][1] + long[1][1]) / 2.0], way }
    }).collect()
}

/// The same while some things are being moved: only the arrows that go to them or through them look for another way.
pub fn renew(things: &[Thing], rects: &HashMap<u64, Rect>, routes: &mut Vec<Route>, moved: &HashSet<u64>) {
    let on: Vec<Rect> = things.iter().filter(|t| moved.contains(&t.id) && t.solid()).filter_map(|t| rects.get(&t.id).copied()).collect();
    let blocked: HashSet<u64> = routes.iter().filter(|r| on.iter().any(|b| crosses(&r.way, b, 8.0))).map(|r| r.id).collect();
    let new = some_routes(things, |t| rects.get(&t.id).copied(), |id, a, b| blocked.contains(&id) || moved.contains(&a) || moved.contains(&b));
    let mut new: HashMap<u64, Route> = new.into_iter().map(|r| (r.id, r)).collect();
    for r in routes.iter_mut() {
        if let Some(n) = new.remove(&r.id) { *r = n }
    }
    routes.extend(new.into_values());
}

/// Whether a way goes through this, or closer to it than `m`.
pub fn crosses(way: &[P], r: &Rect, m: f32) -> bool {
    way.windows(2).any(|p| p[0][0].max(p[1][0]) > r[0] - m && p[0][0].min(p[1][0]) < r[0] + r[2] + m && p[0][1].max(p[1][1]) > r[1] - m && p[0][1].min(p[1][1]) < r[1] + r[3] + m)
}

fn far(a: P, b: P) -> f32 {
    (a[0] - b[0]).abs() + (a[1] - b[1]).abs()
}

/// The same way with round corners, as many short lines.
pub fn round(way: &[P], r: f32) -> Vec<P> {
    let mut out = vec![way[0]];
    for w in way.windows(3) {
        let [a, b, c] = [w[0], w[1], w[2]];
        let toward = |v: P| {
            let l = (v[0] - b[0]).hypot(v[1] - b[1]).max(0.01);
            let k = r.min(l / 2.0) / l;
            [b[0] + (v[0] - b[0]) * k, b[1] + (v[1] - b[1]) * k]
        };
        let (p, q) = (toward(a), toward(c));
        out.extend((0..=8).map(|i| {
            let t = i as f32 / 8.0;
            [0, 1].map(|k| (1.0 - t) * (1.0 - t) * p[k] + 2.0 * (1.0 - t) * t * b[k] + t * t * q[k])
        }));
    }
    out.extend(way.last());
    out
}

/// The point of an arrow that comes from `from` and ends at `to`.
pub fn tip(from: P, to: P) -> [P; 3] {
    let a = (to[1] - from[1]).atan2(to[0] - from[0]);
    let side = |k: f32| [to[0] - (a + k).cos() * 7.5, to[1] - (a + k).sin() * 7.5];
    [side(0.62), to, side(-0.62)]
}

/// How far a point is from a way.
pub fn off(way: &[P], p: P) -> f32 {
    way.windows(2).map(|w| {
        let (dx, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
        let t = (((p[0] - w[0][0]) * dx + (p[1] - w[0][1]) * dy) / (dx * dx + dy * dy).max(0.01)).clamp(0.0, 1.0);
        (p[0] - w[0][0] - dx * t).hypot(p[1] - w[0][1] - dy * t)
    }).fold(f32::INFINITY, f32::min)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(id: u64, x: f32, y: f32) -> Thing {
        Thing { id, pos: id as f64, what: What::Shape { at: [x, y], key: "service".into(), name: String::new(), sub: String::new(), room: None } }
    }

    fn arrow(id: u64, from: u64, to: u64) -> Thing {
        Thing { id, pos: id as f64, what: What::Arrow { from, to, words: String::new(), dash: false, both: false } }
    }

    fn way(all: &[Thing]) -> Vec<P> {
        routes(all, |t| t.at().map(|p| [p[0], p[1], 150.0, 64.0])).remove(0).way
    }

    #[test]
    fn an_arrow_is_straight_between_things_that_face_each_other() {
        assert_eq!(way(&[at(1, 0.0, 0.0), at(2, 300.0, 10.0), arrow(9, 1, 2)]), [[150.0, 32.0], [293.0, 32.0]]);
        assert_eq!(way(&[at(1, 0.0, 0.0), at(2, 20.0, 200.0), arrow(9, 1, 2)]), [[75.0, 64.0], [75.0, 193.0]]);
    }

    #[test]
    fn an_arrow_goes_around_what_is_in_the_way() {
        let all = [at(1, 0.0, 0.0), at(2, 600.0, 200.0), at(3, 300.0, 0.0), arrow(9, 1, 2)];
        let solid = [300.0 - 8.0, -8.0, 166.0, 80.0];
        for p in way(&all).windows(2) {
            let hits = p[0][0].max(p[1][0]) > solid[0] && p[0][0].min(p[1][0]) < solid[0] + solid[2] && p[0][1].max(p[1][1]) > solid[1] && p[0][1].min(p[1][1]) < solid[1] + solid[3];
            assert!(!hits, "{p:?} goes through");
        }
    }

    #[test]
    fn an_arrow_goes_over_what_stands_in_a_row() {
        for all in [[at(1, 0.0, 0.0), at(3, 300.0, 0.0), at(2, 600.0, 0.0), arrow(9, 1, 2)], [at(1, 0.0, 0.0), at(3, 0.0, 200.0), at(2, 0.0, 400.0), arrow(9, 1, 2)]] {
            let w = way(&all);
            let p = all[1].at().unwrap();
            assert!(!crosses(&w, &[p[0], p[1], 150.0, 64.0], 4.0), "{w:?}");
            assert_eq!(w.len(), 4);
        }
    }

    #[test]
    fn going_around_one_thing_does_not_lead_through_the_next() {
        // Two above each other stand before a third, and the arrow goes past all of them.
        let all = [at(1, 0.0, 50.0), at(3, 300.0, 0.0), at(4, 300.0, 100.0), at(5, 600.0, 50.0), at(2, 900.0, 50.0), arrow(9, 1, 2)];
        let w = way(&all);
        for t in &all[1..4] {
            let p = t.at().unwrap();
            assert!(!crosses(&w, &[p[0], p[1], 150.0, 64.0], 4.0), "{w:?}");
        }
    }

    #[test]
    fn what_goes_out_and_what_comes_in_are_apart() {
        let all = [at(1, 0.0, 0.0), at(2, 300.0, 0.0), arrow(8, 1, 2), arrow(9, 2, 1)];
        let r = routes(&all, |t| t.at().map(|p| [p[0], p[1], 150.0, 64.0]));
        assert!((r[0].way[0][1] - r[1].way[0][1]).abs() > 1.0, "{r:?}");
    }

    #[test]
    fn an_arrow_to_nothing_or_to_itself_is_not_drawn() {
        assert!(routes(&[at(1, 0.0, 0.0), arrow(8, 1, 7), arrow(9, 1, 1)], |t| t.at().map(|p| [p[0], p[1], 10.0, 10.0])).is_empty());
    }

    #[test]
    fn corners_are_round_and_the_ends_stay() {
        let w = [[0.0, 0.0], [100.0, 0.0], [100.0, 100.0]];
        let r = round(&w, 10.0);
        assert_eq!((r[0], *r.last().unwrap()), (w[0], w[2]));
        assert!(r.iter().all(|p| far(*p, w[1]) >= 4.9), "{r:?}");
        assert_eq!(off(&w, [50.0, 6.0]), 6.0);
    }
}
