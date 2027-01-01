//! A stage in a plugin: a page without edges, with things that are moved by hand and joined by arrows. The plugin says
//! what is on it. Moving, choosing, zooming and the way of the arrows are done here, with what Canvas does it with, and
//! the plugin hears what came of it. So a stage is as quick as Canvas, however slow the plugin is.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use rune::{ClipboardContent, Color, Cursor, Drag, El, Key, KeyEvent, MagnifyEvent, Mods, Phase, PointerButton, PointerEvent, Tx, WheelEvent, el, col, row, text};
use rune_json::{Value, json};

use super::view::Ear;
use crate::beside;
use super::{num, tell_all};
use crate::app::App;
use crate::apps::canvas::hand::{self, FAR, Side};
use crate::apps::canvas::route::{self, Rect, Route};
use crate::apps::canvas::{Cam, LEAST, MOST, P, Thing, What, around, fit, view as cv};
use crate::apps::canvas::{self, Hue};
use crate::doc::Kind;
use crate::pictures;
use crate::store::MOST_SENT;
use crate::walk::Way;
use crate::pieces::draw::{self, Ears};
use crate::pieces::{Edge, Is, Piece};
use crate::remarks;
use crate::theme::{self, Theme};

/// What something without a size is.
const SIZE: P = [200.0, 64.0];

/// One thing as the plugin drew it.
struct Node {
    id: u64,
    key: String,
    /// Without what is said about the place it has, which is done here.
    piece: Piece,
    /// Where the plugin has it, whatever a hand does here or somewhere else.
    place: Rect,
    press: String,
    moves: bool,
    behind: bool,
    sizes: Option<P>,
}

impl Node {
    /// A line drawn by hand, whose points are seen from its corner.
    fn ink(&self) -> Option<&[P]> {
        if let Is::Line { points, .. } = &self.piece.is { Some(points) } else { None }
    }

    /// Arrows go to it and around it.
    fn solid(&self) -> bool {
        !self.behind && self.ink().is_none()
    }
}

struct Join {
    key: String,
    words: String,
    dash: bool,
    both: bool,
}

/// How far beside a thing the dots are that arrows are pulled from, on the screen.
const OUT: f32 = 20.0;

/// Shift and a press on something else chooses it too, also near the side of what is chosen.
fn shift_adds(g: &Stage, p: P, shift: bool) -> bool {
    shift && g.solid_at(p).is_some_and(|id| !g.sel.contains(&id))
}

enum Does {
    Nothing,
    Pan(Cam),
    Move(HashSet<u64>),
    /// What becomes larger or smaller, the side that is held, and the box around them.
    Size { ids: Vec<u64>, side: Side, around: Rect },
    Draw(Vec<P>),
    Pull { from: u64, start: P, at: P, to: Option<u64> },
    Box { to: P, had: Vec<u64> },
}

struct Hold {
    from: P,
    was: HashMap<u64, Rect>,
    /// What was pressed.
    one: Option<u64>,
    /// It was chosen already, and nothing else was.
    again: bool,
    does: Does,
    moved: bool,
}

/// What somebody else has in their hand, on another device. It is worked out here from what they chose and how far it is
/// moved, so that a message about it is short however much it is.
struct Afar {
    ids: HashSet<u64>,
    /// How far it was moved before this, and that hasn't come yet.
    more: P,
    by: P,
    /// Where it is drawn on the way there.
    now: P,
    size: Option<(u64, P)>,
    /// It was let go. What they did comes by itself, and until then it stays where they put it.
    until: Option<f64>,
    /// What came already, before the message that it was let go.
    had: Option<P>,
}

/// What this person does on a stage, for the others.
#[derive(Default)]
pub struct Mine {
    pub on: Vec<u64>,
    pub point: Option<P>,
    pub by: Option<P>,
    pub size: Option<(u64, P)>,
    pub line: Vec<P>,
    pub view: Rect,
}

/// What tests want to know of a canvas, with the ids of its things. `afar` is how many others hold something on it, and `ways`
/// has where each arrow goes and its middle.
#[doc(hidden)]
pub struct Looks {
    pub canvas: Option<u64>,
    pub cam: Cam,
    pub sel: Vec<u64>,
    pub rects: HashMap<u64, Rect>,
    pub ways: HashMap<u64, (Vec<P>, P)>,
    pub guides: usize,
    pub link: Option<u64>,
    pub afar: usize,
}

#[derive(Default)]
pub struct Stage {
    /// Which canvas it shows, if it shows one. Then the key of a thing is its id.
    pub canvas: Option<u64>,
    afar: HashMap<i64, Afar>,
    /// Where the mouse is on it.
    point: Option<P>,
    /// Where it is going, while somebody is followed.
    goal: Option<Cam>,
    nodes: Vec<Node>,
    joins: HashMap<u64, Join>,
    /// The same as Canvas knows them, for the arrows.
    things: Vec<Thing>,
    rects: HashMap<u64, Rect>,
    routes: Vec<Route>,
    cam: Option<Cam>,
    sel: Vec<u64>,
    /// What was selected when the plugin last had nothing more to say. Until then it may still bring its own tools for it.
    knows: Vec<u64>,
    /// What the plugin chose the last time it drew.
    chose: Vec<String>,
    hold: Option<Hold>,
    guides: Vec<[P; 2]>,
    /// Moved here, and the plugin hasn't drawn it there yet.
    ahead: HashMap<u64, Rect>,
    /// The same for those that have another size now.
    sized: HashMap<u64, P>,
    room: Cell<P>,
    corner: P,
    may_join: bool,
    /// A drag on an empty place draws a line.
    pen: bool,
    /// Pictures can be pasted and dropped on it.
    pictures: bool,
    /// The next press says what this one is joined to.
    link: String,
}

fn len(l: crate::pieces::Len, or: f32) -> f32 {
    if let crate::pieces::Len::Points(n) = l { n.max(8.0) } else { or }
}

impl Stage {
    /// The plugin drew it again. `last` says that it has heard of everything that was done here.
    pub fn drawn(&mut self, p: &Piece, last: bool) {
        (self.may_join, self.pen) = if let Is::Stage { joins, pen, .. } = p.is { (joins, pen) } else { (false, false) };
        self.pictures = matches!(p.is, Is::Stage { pictures: true, .. });
        self.link = if let Is::Stage { link, .. } = &p.is { link.clone() } else { String::new() };
        let canvas = if let Is::Stage { canvas, .. } = &p.is { u64::from_str_radix(canvas, 16).ok() } else { None };
        if canvas != self.canvas {
            // Another one opens with everything on it in sight.
            if self.canvas.is_some() { (self.cam, self.goal, self.hold) = (None, None, None); self.sel.clear(); self.chose.clear(); self.ahead.clear(); self.sized.clear(); self.nodes.clear() }
            self.canvas = canvas;
            self.afar.clear();
        } else if canvas.is_some() { self.stay() }
        let was: HashMap<u64, Rect> = self.nodes.iter().map(|n| (n.id, n.place)).collect();
        if last && !matches!(self.hold.as_ref().map(|h| &h.does), Some(Does::Move(_) | Does::Size { .. })) { self.ahead.clear(); self.sized.clear() }
        let held: HashSet<u64> = match self.hold.as_ref().map(|h| &h.does) { Some(Does::Move(ids)) => ids.clone(), Some(Does::Size { ids, .. }) => { for id in ids { self.sized.insert(*id, self.rects.get(id).map_or(SIZE, |r| [r[2], r[3]])); } ids.iter().copied().collect() } _ => HashSet::new() };
        let mut rects = HashMap::new();
        (self.nodes, self.things) = (Vec::with_capacity(p.kids.len()), Vec::with_capacity(p.kids.len()));
        self.joins.clear();
        for (i, k) in p.kids.iter().enumerate() {
            if matches!(k.is, Is::Float(_) | Is::Bar) { continue }
            if let Is::Wire { from, to, words, dash, both } = &k.is {
                let key = if k.key.is_empty() { format!("{from} > {to}") } else { k.key.clone() };
                let id = num(&format!("wire {key}"));
                self.things.push(Thing { id, pos: i as f64, what: What::Arrow { from: num(from), to: num(to), words: words.clone(), dash: *dash, both: *both } });
                self.joins.insert(id, Join { key, words: words.clone(), dash: *dash, both: *both });
                continue;
            }
            let key = if k.key.is_empty() { format!("{i}") } else { k.key.clone() };
            let id = num(&key);
            // Two of one name: the first is the one.
            if rects.contains_key(&id) { continue }
            let (at, size) = (k.at.unwrap_or_default(), self.sized.get(&id).copied().unwrap_or([len(k.w, SIZE[0]), len(k.h, SIZE[1])]));
            let mine = [at[0], at[1], size[0], size[1]];
            rects.insert(id, self.rects.get(&id).filter(|_| held.contains(&id)).or_else(|| self.ahead.get(&id)).map_or(mine, |r| [r[0], r[1], size[0], size[1]]));
            let what = if matches!(k.is, Is::Line { .. }) { What::Pen { line: vec![at, [at[0] + size[0], at[1] + size[1]]] } } else if k.behind { What::Area { at, size, name: String::new(), hue: Hue::Grey } } else { What::Card { at, wide: size[0], tall: None, words: String::new(), hue: Hue::Grey } };
            self.things.push(Thing { id, pos: i as f64, what });
            let piece = Piece { key: String::new(), press: String::new(), drag: String::new(), drop: String::new(), at: None, ..k.clone() };
            self.nodes.push(Node { id, key, piece, place: mine, press: k.press.clone(), moves: k.moves, behind: k.behind, sizes: k.sizes });
        }
        self.rects = rects;
        // What somebody else moved is here now, so it isn't moved once more.
        let place: HashMap<u64, Rect> = self.nodes.iter().map(|n| (n.id, n.place)).collect();
        self.afar.retain(|_, a| {
            let came = a.ids.iter().any(|id| was.get(id).zip(place.get(id)).is_some_and(|(a, b)| a != b));
            if !came { return true }
            if a.until.is_some() { return false }
            (a.more, a.by, a.now, a.had) = ([0.0; 2], [0.0; 2], [0.0; 2], Some(a.by));
            true
        });
        self.put_afar(false);
        self.routes = route::routes(&self.things, |t| self.rects.get(&t.id).copied());
        let there: HashSet<u64> = self.rects.keys().copied().chain(self.joins.keys().copied()).collect();
        // It chooses something by itself, such as what is new. What a hand chose since then counts more.
        if let Is::Stage { chosen, .. } = &p.is && *chosen != self.chose && last {
            self.chose.clone_from(chosen);
            if self.hold.is_none() { self.sel = chosen.iter().map(|k| num(k)).filter_map(|id| there.contains(&id).then_some(id).or_else(|| self.joins.iter().find(|j| num(&j.1.key) == id).map(|j| *j.0))).collect() }
        }
        self.sel.retain(|id| there.contains(id));
    }

    /// The plugin has heard of everything that was done here, and drew what it wanted to.
    pub fn answered(&mut self) { self.knows.clone_from(&self.sel) }

    /// From now on the page stays where it is, and doesn't make room for what others do.
    fn stay(&mut self) {
        if self.cam.is_none() && !self.nodes.is_empty() && self.room.get()[0] > 1.0 { self.cam = Some(self.cam()) }
    }

    /// Puts what others hold where they have it. Not what this person holds too.
    fn put_afar(&mut self, arrows: bool) {
        let mut moved = HashSet::new();
        for a in self.afar.values() {
            let mine: Option<&HashSet<u64>> = match self.hold.as_ref().map(|h| &h.does) { Some(Does::Move(ids)) => Some(ids), _ => None };
            for n in self.nodes.iter().filter(|n| a.ids.contains(&n.id) && mine.is_none_or(|m| !m.contains(&n.id)) && !self.ahead.contains_key(&n.id)) {
                let Some(r) = self.rects.get_mut(&n.id) else { continue };
                (r[0], r[1]) = (n.place[0] + a.now[0], n.place[1] + a.now[1]);
                if let Some((_, to)) = a.size.filter(|x| x.0 == n.id) { (r[2], r[3]) = (to[0], to[1]) }
                moved.insert(n.id);
            }
        }
        if arrows && !moved.is_empty() { route::renew(&self.things, &self.rects, &mut self.routes, &moved) }
    }

    /// Somebody else chose these and has moved them so far, or let them go.
    pub fn from_afar(&mut self, conn: i64, on: &[u64], by: Option<P>, size: Option<(u64, P)>, clock: f64) {
        if by.is_none() && size.is_none() {
            if let Some(a) = self.afar.get_mut(&conn) && a.until.is_none() {
                if a.had.is_some() { self.afar.remove(&conn); } else { a.until = Some(clock + 4.0) }
            }
            return;
        }
        self.stay();
        let on: Vec<u64> = on.iter().map(|t| num(&format!("{t:x}"))).collect();
        let ids = if let Some((id, _)) = size { HashSet::from([num(&format!("{id:x}"))]) } else { self.along(&on) };
        let size = size.map(|(id, to)| (num(&format!("{id:x}")), to));
        let by = by.unwrap_or_default();
        let a = self.afar.entry(conn).or_insert_with(|| Afar { ids: ids.clone(), more: [0.0; 2], by: [0.0; 2], now: [0.0; 2], size, until: None, had: None });
        if a.until.take().is_some() || a.ids != ids {
            // The next move began before the last one came.
            a.more = if a.ids == ids { [a.more[0] + a.by[0], a.more[1] + a.by[1]] } else { [0.0; 2] };
            if a.ids != ids { a.now = [0.0; 2] }
            a.ids = ids;
        }
        if a.had.is_some_and(|h| h == by) { return }
        (a.had, a.by, a.size) = (None, by, size);
    }

    /// Whoever it was isn't here any more.
    pub fn no_afar(&mut self, conn: i64) {
        if self.afar.remove(&conn).is_some() { self.home() }
    }

    fn home(&mut self) {
        let mut back = HashSet::new();
        for n in &self.nodes {
            if self.ahead.contains_key(&n.id) || matches!(self.hold.as_ref().map(|h| &h.does), Some(Does::Move(ids)) if ids.contains(&n.id)) { continue }
            if let Some(r) = self.rects.get_mut(&n.id) && *r != n.place { *r = n.place; back.insert(n.id); }
        }
        self.put_afar(false);
        route::renew(&self.things, &self.rects, &mut self.routes, &back);
    }

    /// Everything that others move glides there, and so does the page while somebody is followed. `k` is how much of the
    /// way is done in this frame. Says whether anything was moved, and whether there is more to do.
    pub fn glide(&mut self, k: f32, clock: f64) -> (bool, bool) {
        let step = |now: f32, to: f32, near: f32| if (to - now).abs() < near { to } else { now + (to - now) * k };
        let (mut moved, mut more) = (false, false);
        let had = self.afar.len();
        self.afar.retain(|_, a| a.until.is_none_or(|t| clock < t));
        if self.afar.len() != had { self.home(); moved = true }
        for a in self.afar.values_mut() {
            let to = [a.more[0] + a.by[0], a.more[1] + a.by[1]];
            // What gets another size is where its other side stays, so it doesn't glide.
            if a.size.is_some() { moved |= a.now != to; a.now = to }
            if a.now != to { a.now = [step(a.now[0], to[0], 0.3), step(a.now[1], to[1], 0.3)]; moved = true }
            more |= a.now != to || a.until.is_some();
            moved |= a.size.is_some();
        }
        if moved { self.put_afar(true) }
        if let Some(g) = self.goal {
            let c = self.cam();
            let z = step(c.z, g.z, 0.002);
            // The middle of the page glides, so that it doesn't swing while it grows.
            let room = self.room.get();
            let half = [room[0] / 2.0, room[1] / 2.0];
            let (a, b) = (c.under(half), g.under(half));
            let p = [step(a[0], b[0], 0.3), step(a[1], b[1], 0.3)];
            let now = if z == g.z && p == b { g } else { Cam { x: half[0] - p[0] * z, y: half[1] - p[1] * z, z } };
            if now != c || self.cam.is_none() { self.cam = Some(now); moved = true }
            more |= now != g;
        }
        (moved, more)
    }

    /// Looks where somebody else looks: all of what they see, however large their window is.
    pub fn follow(&mut self, v: Option<Rect>) {
        let room = self.room.get();
        self.goal = v.filter(|v| v[2] > 1.0 && v[3] > 1.0 && room[0] > 1.0).map(|v| {
            let z = (room[0] / v[2]).min(room[1] / v[3]).clamp(LEAST, MOST);
            Cam { x: room[0] / 2.0 - (v[0] + v[2] / 2.0) * z, y: room[1] / 2.0 - (v[1] + v[3] / 2.0) * z, z }
        });
    }

    pub fn looks(&self) -> Looks {
        let real = |id: &u64| self.real(*id);
        Looks {
            canvas: self.canvas, cam: self.cam(), sel: self.sel.iter().filter_map(real).collect(), afar: self.afar.len(), guides: self.guides.len(),
            rects: self.rects.iter().filter_map(|(id, r)| Some((real(id)?, *r))).collect(),
            ways: self.routes.iter().filter_map(|r| Some((real(&r.id)?, (r.way.clone(), r.mid)))).collect(),
            link: u64::from_str_radix(&self.link, 16).ok(),
        }
    }

    /// The id of a thing on the canvas.
    fn real(&self, id: u64) -> Option<u64> {
        self.name(id).and_then(|k| u64::from_str_radix(k, 16).ok())
    }

    pub fn mine(&self) -> Mine {
        let (cam, room) = (self.cam(), self.room.get());
        let at = cam.under([0.0; 2]);
        let mut m = Mine { on: self.sel.iter().filter_map(|id| self.real(*id)).collect(), point: self.point, view: [at[0], at[1], room[0] / cam.z, room[1] / cam.z], ..Mine::default() };
        if let Some(h) = self.hold.as_ref().filter(|h| h.moved) {
            match &h.does {
                Does::Move(ids) => m.by = ids.iter().find_map(|id| Some((self.rects.get(id)?, h.was.get(id)?))).map(|(r, w)| [r[0] - w[0], r[1] - w[1]]),
                // Pulled at its left or its top it moves too. Of several others see the end.
                Does::Size { ids, .. } => if let [id] = ids[..] && let (Some(r), Some(w)) = (self.rects.get(&id), h.was.get(&id)) {
                    m.size = self.real(id).map(|id| (id, [r[2], r[3]]));
                    m.by = Some([r[0] - w[0], r[1] - w[1]]);
                },
                Does::Draw(line) => m.line = hand::simple(line, 0.6),
                _ => {}
            }
        }
        m
    }

    /// What a comment would be about, and what that is called.
    pub fn chosen_thing(&self) -> Option<(u64, String)> {
        let id = *self.sel.first()?;
        let words = self.node(id).map(|n| { let mut w = Vec::new(); n.piece.words(&mut w); w.join(" ").chars().take(80).collect::<String>() }).or_else(|| self.joins.get(&id).map(|j| j.words.clone())).unwrap_or_default();
        Some((self.real(id)?, words))
    }

    /// Where a thing of the canvas is on the page.
    pub fn place(&self, thing: u64) -> Option<Rect> {
        self.place_of(num(&format!("{thing:x}"))).or_else(|| self.joins.iter().find(|j| u64::from_str_radix(&j.1.key, 16) == Ok(thing)).and_then(|j| self.place_of(*j.0)))
    }

    fn place_of(&self, id: u64) -> Option<Rect> {
        self.rects.get(&id).copied().or_else(|| self.routes.iter().find(|r| r.id == id).map(|r| [r.mid[0], r.mid[1], 0.0, 0.0]))
    }

    /// Brings it into the middle, unless it can be seen.
    pub fn show(&mut self, thing: u64) {
        if let Some(r) = self.place(thing) { self.see(r) }
    }

    /// Moves the page only when this isn't in sight.
    fn see(&mut self, r: Rect) {
        let (c, room) = (self.cam(), self.room.get());
        let (a, b) = (c.over([r[0], r[1]]), c.over([r[0] + r[2], r[1] + r[3]]));
        let seen = a[0] > 0.0 && a[1] > 0.0 && b[0] < room[0] && b[1] < room[1];
        self.goal = None;
        self.cam = Some(if seen { c } else { Cam { x: room[0] / 2.0 - (r[0] + r[2] / 2.0) * c.z, y: room[1] / 2.0 - (r[1] + r[3] / 2.0) * c.z, z: c.z } });
    }

    pub fn cam(&self) -> Cam {
        self.cam.unwrap_or_else(|| fit(&self.rects, self.room.get()))
    }

    fn node(&self, id: u64) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    /// What it is called by the plugin.
    fn name(&self, id: u64) -> Option<&str> {
        self.node(id).map(|n| n.key.as_str()).or_else(|| self.joins.get(&id).map(|j| j.key.as_str()))
    }

    /// The uppermost one at a point that isn't behind.
    fn solid_at(&self, p: P) -> Option<u64> {
        self.nodes.iter().rev().find(|n| n.solid() && inside(self.rects.get(&n.id), p)).map(|n| n.id)
    }

    fn at(&self, p: P) -> Option<u64> {
        let near = 8.0 / self.cam().z.min(1.0);
        self.solid_at(p).or_else(|| self.routes.iter().rev().find(|r| route::off(&r.way, p) < near).map(|r| r.id))
            .or_else(|| self.nodes.iter().rev().find(|n| n.ink().zip(self.rects.get(&n.id)).is_some_and(|(l, r)| {
                let q = [p[0] - r[0], p[1] - r[1]];
                l.len() > 1 && q[0] > -near && q[1] > -near && q[0] < r[2] + near && q[1] < r[3] + near && route::off(l, q) < near
            })).map(|n| n.id))
            .or_else(|| self.nodes.iter().rev().find(|n| n.behind && (n.moves || !n.press.is_empty()) && inside(self.rects.get(&n.id), p)).map(|n| n.id))
    }

    /// Those that move when these do: what lies in one that is behind goes along.
    fn along(&self, ids: &[u64]) -> HashSet<u64> {
        let mut out: HashSet<u64> = ids.iter().copied().filter(|id| self.node(*id).is_some_and(|n| n.moves)).collect();
        for a in ids.iter().filter(|id| out.contains(id) && self.node(**id).is_some_and(|n| n.behind)).copied().collect::<Vec<_>>() {
            let Some(b) = self.rects.get(&a) else { continue };
            out.extend(self.nodes.iter().filter(|n| n.moves && self.rects.get(&n.id).is_some_and(|r| r[0] >= b[0] && r[1] >= b[1] && r[0] + r[2] <= b[0] + b[2] && r[1] + r[3] <= b[1] + b[3])).map(|n| n.id));
        }
        out
    }

    fn shift(&mut self, ids: &HashSet<u64>, from: &HashMap<u64, Rect>, by: P) {
        for id in ids {
            if let (Some(r), Some(f)) = (self.rects.get_mut(id), from.get(id)) { (r[0], r[1]) = ((f[0] + by[0]).round(), (f[1] + by[1]).round()) }
        }
        route::renew(&self.things, &self.rects, &mut self.routes, ids);
    }

    /// Puts them there, with that size.
    fn put(&mut self, all: &[(u64, Rect)]) {
        for (id, to) in all { if let Some(r) = self.rects.get_mut(id) { *r = to.map(f32::round) } }
        route::renew(&self.things, &self.rects, &mut self.routes, &all.iter().map(|x| x.0).collect());
    }

    /// What is chosen and can get another size, when all of it can, with the box around it.
    fn sizes(&self) -> Option<Rect> {
        if self.sel.is_empty() || !self.sel.iter().all(|id| self.node(*id).is_some_and(|n| n.sizes.is_some())) { return None }
        around(self.sel.iter().filter_map(|id| self.rects.get(id).copied()))
    }

    /// Everything goes back to where it was before the mouse was pressed.
    fn back(&mut self, h: Hold) {
        self.guides.clear();
        match h.does {
            Does::Pan(c) => self.cam = Some(c),
            Does::Move(ids) => self.shift(&ids, &h.was, [0.0; 2]),
            Does::Size { ids, .. } => { for id in &ids { self.sized.remove(id); } self.put(&ids.iter().filter_map(|id| Some((*id, *h.was.get(id)?))).collect::<Vec<_>>()) }
            _ => {}
        }
    }

    /// The smallest it can be made when it is this wide. Words that go on in the next line are never cut off.
    fn least(&self, id: u64, across: f32) -> P {
        let Some(n) = self.node(id) else { return [8.0; 2] };
        let least = n.sizes.unwrap_or([8.0; 2]);
        let words = match &n.piece.kids[..] {
            [k] if across > 0.0 && !n.behind => match &k.is { Is::Text(s) if k.wrap => Some(s.as_str()), Is::Field { value, .. } if k.lines > 1 => Some(value.as_str()), _ => None },
            _ => None,
        };
        [least[0], words.map_or(0.0, |w| canvas::words_tall(w, across)).max(least[1])]
    }

    /// What the plugin hears of those that were moved.
    fn moved(&mut self, ids: &HashSet<u64>) -> Value {
        for id in ids { if let Some(r) = self.rects.get(id) { self.ahead.insert(*id, *r); } }
        Value::from(self.nodes.iter().filter(|n| ids.contains(&n.id)).filter_map(|n| self.rects.get(&n.id).map(|r| json!({ "key": n.key.as_str(), "x": f64::from(r[0]), "y": f64::from(r[1]) }))).collect::<Vec<_>>())
    }

    fn names(&self) -> Value {
        Value::from(self.sel.iter().filter_map(|id| self.name(*id)).map(Value::from).collect::<Vec<_>>())
    }
}

fn inside(r: Option<&Rect>, p: P) -> bool {
    r.is_some_and(|r| p[0] >= r[0] && p[1] >= r[1] && p[0] <= r[0] + r[2] && p[1] <= r[1] + r[3])
}

/// Every stage in a drawing, by its key.
pub fn all<'a>(p: &'a Piece, out: &mut Vec<&'a Piece>) {
    if matches!(p.is, Is::Stage { .. }) { return out.push(p) }
    p.kids.iter().for_each(|k| all(k, out));
}

// The hand.

/// A stage on the screen: of which plugin, where, and its key.
#[derive(Clone)]
pub struct Here {
    pub ear: Ear,
    pub key: String,
}

impl Here {
    fn of<'a>(&self, s: &'a mut App) -> Option<&'a mut Stage> {
        s.plugs.of(&self.ear.id)?.stages.get_mut(&(self.ear.at, self.key.clone()))
    }

    fn tell(&self, s: &mut App, is: &str, more: Vec<(&str, Value)>, tx: &mut Tx) {
        if self.ear.deaf { return }
        let more = more.into_iter().chain([("stage", Value::from(self.key.as_str()))]).map(|(k, v)| (k.to_owned(), v)).collect();
        tell_all(s, &self.ear.id, self.ear.at, is, more, tx.clock());
    }

    fn key(&self, what: &str) -> String {
        self.ear.key(&format!("stage {} {what}", self.key))
    }

    /// `on` is the thing the press began on, which has the press instead of the page.
    fn drag(&self, s: &mut App, d: &mut Drag, on: Option<u64>, tx: &mut Tx) {
        let w = d.window_point();
        if d.phase == Phase::Down { beside::let_go(s); }
        let Some(g) = self.of(s) else { return };
        if d.phase == Phase::Down {
            g.corner = match on.and_then(|id| g.rects.get(&id)) {
                Some(r) => { let p = g.cam().over([r[0] + d.x, r[1] + d.y]); [w[0] - p[0], w[1] - p[1]] }
                None => [w[0] - d.x, w[1] - d.y],
            };
        }
        let p = g.cam().under([w[0] - g.corner[0], w[1] - g.corner[1]]);
        // A finger that was lifted points at nothing.
        g.point = (!d.touch() || d.phase != Phase::Up).then_some(p);
        match d.phase {
            Phase::Down => self.down(s, p, d, tx),
            Phase::Move => self.moves(s, p, d, tx),
            Phase::Up if d.cancelled() => if let Some(h) = g.hold.take() { g.back(h) },
            Phase::Up => self.up(s, p, d, tx),
        }
    }

    fn down(&self, s: &mut App, p: P, d: &Drag, tx: &mut Tx) {
        let (shift, middle, deaf) = (tx.mods().shift, tx.button() == PointerButton::Middle, self.ear.deaf);
        tx.blur();
        let Some(g) = self.of(s) else { return };
        let cam = g.cam();
        g.cam = Some(cam);
        let near = if d.touch() { 22.0 } else { 11.0 } / cam.z;
        let hit = g.at(p);
        if !g.link.is_empty() && !deaf && !middle {
            let from = std::mem::take(&mut g.link);
            let to = g.solid_at(p).and_then(|id| g.name(id)).filter(|n| *n != from).map(str::to_owned);
            g.hold = Some(Hold { from: p, was: HashMap::new(), one: None, again: false, does: Does::Nothing, moved: false });
            return match to { Some(to) => self.tell(s, "joined", vec![("from", Value::from(from)), ("to", Value::from(to))], tx), None => self.unlink(s, tx) };
        }
        let (mut had, alone) = (None, hit.is_some_and(|id| g.sel == [id]));
        // Arrows begin beside it, so that all of its sides are there for its size.
        let out = OUT / cam.z;
        let pulls = matches!(g.sel[..], [id] if g.may_join && !deaf && g.node(id).is_some_and(Node::solid) && g.rects.get(&id).is_some_and(|r| hand::handles(*r, out).iter().any(|h| (h[0] - p[0]).hypot(h[1] - p[1]) < near)));
        let sizes = g.sizes().filter(|_| !deaf && !shift_adds(g, p, shift) && !pulls).and_then(|r| Some((hand::held(r, p, near, if d.touch() { 14.0 } else { 6.0 } / cam.z)?, r)));
        let does = if middle { Does::Pan(cam) } else if let Some((side, around)) = sizes { Does::Size { ids: g.sel.clone(), side, around } } else if g.pen && !deaf && !hit.and_then(|id| g.node(id)).is_some_and(Node::solid) {
            if !g.sel.is_empty() { had = Some(std::mem::take(&mut g.sel)) }
            Does::Draw(vec![p])
        } else {
            let pull = if let [id] = g.sel[..] && g.may_join && !deaf && g.node(id).is_some_and(Node::solid) {
                g.rects.get(&id).and_then(|r| hand::handles(*r, out).into_iter().find(|h| (h[0] - p[0]).hypot(h[1] - p[1]) < near)).map(|start| Does::Pull { from: id, start, at: p, to: None })
            } else { None };
            match (pull, hit) {
                (Some(pull), _) => pull,
                (None, Some(id)) if shift => {
                    had = Some(g.sel.clone());
                    if let Some(i) = g.sel.iter().position(|x| *x == id) { g.sel.remove(i); } else { g.sel.push(id) }
                    Does::Nothing
                }
                (None, Some(id)) => {
                    if !g.sel.contains(&id) { had = Some(std::mem::replace(&mut g.sel, vec![id])) }
                    let ids = if deaf { HashSet::new() } else { g.along(&g.sel) };
                    if ids.is_empty() { Does::Pan(cam) } else { Does::Move(ids) }
                }
                (None, None) if shift => Does::Box { to: p, had: g.sel.clone() },
                (None, None) => {
                    if !g.sel.is_empty() { had = Some(std::mem::take(&mut g.sel)) }
                    Does::Pan(cam)
                }
            }
        };
        g.hold = Some(Hold { from: p, was: g.rects.clone(), one: hit, again: alone, does, moved: false });
        if had.is_some() { self.chosen(s, tx) }
    }

    fn chosen(&self, s: &mut App, tx: &mut Tx) {
        let Some(names) = self.of(s).map(|g| g.names()) else { return };
        self.tell(s, "chosen", vec![("list", names)], tx);
    }

    fn moves(&self, s: &mut App, p: P, d: &Drag, tx: &mut Tx) {
        let Some(g) = self.of(s) else { return };
        let z = g.cam().z;
        let Some(mut h) = g.hold.take() else { return tx.live_only() };
        let (keep, middle, free) = (tx.mods().shift, tx.mods().alt, tx.mods().cmd || tx.mods().ctrl);
        if !h.moved && d.dx.hypot(d.dy) < FAR {
            g.hold = Some(h);
            return tx.live_only();
        }
        h.moved = true;
        let by = [p[0] - h.from[0], p[1] - h.from[1]];
        match &mut h.does {
            Does::Nothing => {}
            Does::Pan(c) => g.cam = Some(Cam { x: c.x + d.dx, y: c.y + d.dy, ..*c }),
            Does::Move(ids) => {
                g.guides.clear();
                let whole = ids.iter().any(|id| g.node(*id).is_some_and(|n| n.behind));
                let by = match around(ids.iter().filter_map(|id| h.was.get(id).copied())) {
                    Some(b) => {
                        let to = [(b[0] + by[0]).round(), (b[1] + by[1]).round(), b[2], b[3]];
                        let (to, guides) = if middle || free || whole { (to, Vec::new()) } else {
                            let others: Vec<&Rect> = g.nodes.iter().filter(|n| n.solid() && !ids.contains(&n.id)).filter_map(|n| g.rects.get(&n.id)).collect();
                            hand::level_with(&others, to, 6.0 / z)
                        };
                        g.guides = guides;
                        [to[0] - b[0], to[1] - b[1]]
                    }
                    None => by,
                };
                g.shift(ids, &h.was, by);
            }
            Does::Size { ids, side, around } => {
                g.guides.clear();
                // With Shift, and always when there is a picture among them.
                let keep = keep || ids.iter().any(|id| g.node(*id).is_some_and(|n| n.piece.keeps));
                let least = if let [id] = ids[..] { g.least(id, 0.0) } else { [24.0 * ids.len() as f32, 24.0] };
                let mut to = hand::pulled(*around, *side, by, keep, middle, least);
                if !keep && !free {
                    let others: Vec<&Rect> = g.nodes.iter().filter(|n| n.solid() && !ids.contains(&n.id)).filter_map(|n| g.rects.get(&n.id)).collect();
                    let (more, guides) = hand::as_large(&others, to, *side, middle, 6.0 / z);
                    if more != [0.0; 2] { to = hand::pulled(*around, *side, [by[0] + more[0], by[1] + more[1]], false, middle, least) }
                    g.guides = guides;
                }
                let one = ids.len() == 1;
                let new: Vec<(u64, Rect)> = ids.iter().filter_map(|id| {
                    let mut r = hand::along_with(*h.was.get(id)?, *around, to);
                    // Its words may need more height than that.
                    let least = g.least(*id, r[2]);
                    for i in 0..2 {
                        let more = least[i] - r[i + 2];
                        if more <= 0.0 { continue }
                        r[i + 2] += more;
                        if one && side[i] < 0 { r[i] -= more } else if one && middle { r[i] -= more / 2.0 }
                    }
                    Some((*id, r))
                }).collect();
                for (id, r) in &new { g.sized.insert(*id, [r[2].round(), r[3].round()]); }
                g.put(&new);
            }
            Does::Draw(line) => if line.len() < 8000 && line.last().is_none_or(|q| (q[0] - p[0]).hypot(q[1] - p[1]) > 1.5 / z) { line.push(p) },
            Does::Pull { from, at, to, .. } => (*at, *to) = (p, g.solid_at(p).filter(|id| id != from)),
            Does::Box { to, had } => {
                *to = p;
                let b = [h.from[0].min(p[0]), h.from[1].min(p[1]), (h.from[0] - p[0]).abs(), (h.from[1] - p[1]).abs()];
                let new: Vec<u64> = g.nodes.iter().filter(|n| !had.contains(&n.id) && g.rects.get(&n.id).is_some_and(|r| if n.behind { r[0] >= b[0] && r[1] >= b[1] && r[0] + r[2] <= b[0] + b[2] && r[1] + r[3] <= b[1] + b[3] } else { r[0] < b[0] + b[2] && r[0] + r[2] > b[0] && r[1] < b[1] + b[3] && r[1] + r[3] > b[1] })).map(|n| n.id).collect();
                g.sel.clone_from(had);
                g.sel.extend(new);
            }
        }
        g.hold = Some(h);
    }

    fn up(&self, s: &mut App, p: P, d: &Drag, tx: &mut Tx) {
        let Some(g) = self.of(s) else { return };
        g.guides.clear();
        let Some(h) = g.hold.take() else { return };
        match h.does {
            Does::Move(ids) if h.moved => {
                let list = g.moved(&ids);
                self.tell(s, "moved", vec![("list", list)], tx);
            }
            Does::Size { ids, .. } if h.moved => {
                let list: Vec<Value> = ids.iter().filter_map(|id| {
                    let r = *g.rects.get(id)?;
                    g.ahead.insert(*id, r);
                    g.sized.insert(*id, [r[2], r[3]]);
                    Some(json!({ "key": g.name(*id)?, "x": f64::from(r[0]), "y": f64::from(r[1]), "w": f64::from(r[2]), "h": f64::from(r[3]) }))
                }).collect();
                self.tell(s, "sized", vec![("list", Value::from(list))], tx);
            }
            // Twice on a side: its usual size again.
            Does::Size { .. } if d.clicks >= 2 => { let list = g.names(); self.tell(s, "usual", vec![("list", list)], tx) }
            // A dot is not a drawing.
            Does::Draw(line) if h.moved && line.len() > 2 => {
                let line = hand::simple(&line, 0.6).into_iter().map(|p| Value::from(p.map(|n| Value::from((f64::from(n) * 10.0).round() / 10.0)).to_vec())).collect::<Vec<_>>();
                self.tell(s, "drawn", vec![("list", Value::from(line))], tx);
            }
            // Let go over nothing: the plugin can offer what to put there.
            Does::Pull { from, to: None, at, .. } if h.moved => {
                let Some(a) = g.name(from).map(str::to_owned) else { return };
                self.tell(s, "pulled", vec![("from", Value::from(a)), ("x", Value::from(f64::from(at[0].round()))), ("y", Value::from(f64::from(at[1].round())))], tx);
            }
            Does::Pull { from, to: Some(to), .. } => {
                let (Some(a), Some(b)) = (g.name(from).map(str::to_owned), g.name(to).map(str::to_owned)) else { return };
                self.tell(s, "joined", vec![("from", Value::from(a)), ("to", Value::from(b))], tx);
            }
            Does::Box { .. } if h.moved => self.chosen(s, tx),
            Does::Pan(_) | Does::Move(_) if !h.moved => match h.one {
                Some(id) => {
                    let many = g.sel.len() > 1;
                    if many { g.sel = vec![id] }
                    let press = g.node(id).map(|n| n.press.clone()).unwrap_or_default();
                    if many { self.chosen(s, tx) }
                    if d.clicks >= 2 { return self.enter(s, id, tx) }
                    if h.again && !self.ear.deaf && press.is_empty() && let Some((key, r)) = self.of(s).and_then(|g| Some((g.name(id)?.to_owned(), g.rects.get(&id).copied().unwrap_or([p[0], p[1], 0.0, 0.0])))) {
                        self.tell(s, "again", vec![("what", Value::from(key)), ("x", Value::from(f64::from(p[0] - r[0]))), ("y", Value::from(f64::from(p[1] - r[1])))], tx);
                    }
                    // A line and an arrow have nothing that could have the keyboard, so the page keeps it for them.
                    let own = self.of(s).and_then(|g| g.node(id)).is_some_and(|n| n.ink().is_none());
                    if press.is_empty() { tx.focus(self.key(&if own { format!("{id:x}") } else { "page".into() }), false) } else { self.ear.pressed(s, &press, tx) }
                }
                None if d.clicks >= 2 => self.tell(s, "place", vec![("x", Value::from(f64::from(p[0].round()))), ("y", Value::from(f64::from(p[1].round())))], tx),
                None => tx.focus(self.key("page"), false),
            },
            _ => {}
        }
    }

    /// Where the mouse is, for others who have the canvas open. Nothing on this screen changes with it.
    fn points(&self, s: &mut App, at: Option<P>, tx: &mut Tx) {
        let some = beside::anybody(s);
        if let Some(g) = self.of(s) && g.canvas.is_some() && g.hold.is_none() {
            g.point = at.map(|p| g.cam().under(p));
            if some { tx.request_poll() }
        }
        tx.live_only();
    }

    /// Somebody thought better of an arrow.
    fn unlink(&self, s: &mut App, tx: &mut Tx) {
        self.tell(s, "done", vec![("what", Value::from("link"))], tx);
    }

    /// A double press on something, or Return on it.
    fn enter(&self, s: &mut App, id: u64, tx: &mut Tx) {
        let Some(key) = self.of(s).and_then(|g| g.name(id).map(str::to_owned)) else { return };
        self.tell(s, "enter", vec![("what", Value::from(key))], tx);
    }

    /// Copying, undoing and the like, which only the plugin can do.
    fn does(&self, s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
        let Key::Text(c) = &ev.key else { return false };
        let Some(g) = self.of(s) else { return false };
        let is = match c.to_lowercase().as_str() {
            "a" => {
                g.sel = g.nodes.iter().map(|n| n.id).collect();
                self.chosen(s, tx);
                return true;
            }
            "z" if ev.mods.shift => "redo",
            "z" => "undo",
            "y" => "redo",
            // Nothing is chosen: whatever has the keyboard behind it may have an answer.
            "c" | "x" | "d" if g.sel.is_empty() => return false,
            "c" => "copy",
            "x" => "cut",
            "d" => "double",
            _ => return false,
        };
        if self.ear.deaf && is != "copy" { return false }
        let list = g.names();
        self.tell(s, is, vec![("list", list)], tx);
        true
    }

    fn wheel(&self, s: &mut App, e: &WheelEvent, tx: &Tx) -> bool {
        // In a note the wheel is for the note, unless Ctrl or ⌘ is held.
        let zooms = tx.mods().cmd || tx.mods().ctrl;
        if self.ear.at.is_some() && !zooms { return false }
        beside::let_go(s);
        let Some(g) = self.of(s) else { return false };
        let c = g.cam();
        g.cam = Some(Cam { x: c.x + e.dx, y: c.y + e.dy, ..c });
        true
    }

    fn zoom(&self, s: &mut App, k: f32, at: Option<P>) {
        beside::let_go(s);
        let Some(g) = self.of(s) else { return };
        let room = g.room.get();
        g.cam = Some(g.cam().zoomed(k, at.unwrap_or([room[0] / 2.0, room[1] / 2.0])));
    }

    /// From thing to thing. False when there is nothing that way.
    fn step(&self, s: &mut App, way: Way, tx: &mut Tx) -> bool {
        beside::let_go(s);
        let Some(g) = self.of(s) else { return false };
        let v = canvas::dir(way);
        let mid = |r: &Rect| [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0];
        let all: Vec<(u64, P)> = g.nodes.iter().filter(|n| n.solid()).filter_map(|n| g.rects.get(&n.id).map(|r| (n.id, mid(r)))).collect();
        let from = g.sel.last().and_then(|id| g.rects.get(id).map(mid).or_else(|| g.routes.iter().find(|r| r.id == *id).map(|r| r.mid)));
        let to = match from {
            None => all.iter().min_by(|a, b| (a.1[0] + a.1[1]).total_cmp(&(b.1[0] + b.1[1]))).map(|x| x.0),
            Some(p) => all.iter().filter(|x| !g.sel.contains(&x.0)).filter_map(|(id, q)| {
                let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
                let (on, off) = (dx * v[0] + dy * v[1], (dx * v[1]).abs() + (dy * v[0]).abs());
                (on > 8.0 && off <= on * 2.2).then_some((on + off * 1.6, *id))
            }).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1),
        };
        let Some(id) = to else { return false };
        g.sel = vec![id];
        if let Some(r) = g.rects.get(&id).copied() { g.see(r) }
        self.chosen(s, tx);
        tx.focus(self.key(&format!("{id:x}")), false);
        true
    }

    /// Our apps have their keys in the list of all keys, where people can change them.
    fn on_key(&self, s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
        (super::app_of(&self.ear.id).is_none() || self.ear.at.is_some() || ev.key == Key::Escape) && self.keys(s, ev, tx)
    }

    fn keys(&self, s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
        if ev.mods.cmd || ev.mods.ctrl { return self.does(s, ev, tx) }
        if ev.key == Key::Escape && beside::let_go(s) { return true }
        // While something is held, it is as if nobody had touched it.
        if ev.key == Key::Escape && let Some(g) = self.of(s) && let Some(h) = g.hold.take_if(|h| h.moved) { g.back(h); return true }
        if ev.key == Key::Escape && self.of(s).is_some_and(|g| !std::mem::take(&mut g.link).is_empty()) { self.unlink(s, tx); return true }
        if ev.key == Key::Escape && has_panel(s, &self.ear.id) { self.tell(s, "done", vec![("what", Value::from(""))], tx); return true }
        let deaf = self.ear.deaf;
        let way = match &ev.key { Key::Left => Some(Way::Left), Key::Right => Some(Way::Right), Key::Up => Some(Way::Up), Key::Down => Some(Way::Down), Key::Text(c) => match c.to_lowercase().as_str() { "h" => Some(Way::Left), "l" => Some(Way::Right), "k" => Some(Way::Up), "j" => Some(Way::Down), _ => None }, _ => None };
        if let Some(w) = way.filter(|_| !ev.mods.shift) { return self.step(s, w, tx) }
        let Some(g) = self.of(s) else { return false };
        let by = match &ev.key {
            _ if let Some(w) = way => canvas::dir(w).map(|n| n * 20.0),
            Key::Text(c) if matches!(c.as_str(), "0" | "=" | "+" | "-") => {
                match c.as_str() { "0" => { beside::let_go(s); if let Some(g) = self.of(s) { g.cam = None } } "-" => self.zoom(s, 0.8, None), _ => self.zoom(s, 1.25, None) }
                return true;
            }
            Key::Text(c) if matches!(c.as_str(), "u" | "U") && !deaf => {
                self.tell(s, if c == "U" { "redo" } else { "undo" }, Vec::new(), tx);
                return true;
            }
            Key::Escape if !g.sel.is_empty() => {
                g.sel.clear();
                self.chosen(s, tx);
                return true;
            }
            Key::Enter => {
                let Some(id) = g.sel.last().copied() else { return false };
                // An arrow was begun, and the keys went to where it leads.
                if !g.link.is_empty() && !deaf && let Some(to) = g.node(id).filter(|n| n.solid() && n.key != g.link).map(|n| n.key.clone()) {
                    let from = std::mem::take(&mut g.link);
                    self.tell(s, "joined", vec![("from", Value::from(from)), ("to", Value::from(to))], tx);
                    return true;
                }
                match g.node(id).map(|n| n.press.clone()).filter(|p| !p.is_empty()) { Some(press) => self.ear.pressed(s, &press, tx), None => self.enter(s, id, tx) }
                return true;
            }
            Key::Backspace | Key::Delete if !g.sel.is_empty() && !deaf => {
                let list = g.names();
                self.tell(s, "remove", vec![("list", list)], tx);
                return true;
            }
            _ => return false,
        };
        let ids = g.along(&g.sel);
        if ids.is_empty() || deaf { return false }
        let was = g.rects.clone();
        g.shift(&ids, &was, by);
        let list = g.moved(&ids);
        self.tell(s, "moved", vec![("list", list)], tx);
        true
    }
}

// On the screen.

/// One among other things.
pub fn view(s: &App, t: Theme, p: &Piece, w: f32, ear: &Ear) -> El {
    stage(s, t, p, [w, len(p.h, draw::STAGE)], false, ear)
}

/// One that is the whole page.
pub fn whole(s: &App, t: Theme, p: &Piece, room: P, ear: &Ear) -> El {
    stage(s, t, p, room, true, ear)
}

/// How wide what floats at the right is, when the plugin doesn't say.
const PANEL: f32 = 300.0;

fn sheet(t: Theme, e: El) -> El {
    let e = e.fill(t.lift).border(1.0, if t.dark { t.line } else { t.hair });
    e.shadow(3.0, 10.0, Color::BLACK.alpha(if t.dark { 0.4 } else { 0.06 })).shadow(12.0, 32.0, Color::BLACK.alpha(if t.dark { 0.5 } else { 0.12 }))
}

fn edge_of(p: &Piece) -> Option<Edge> {
    if let Is::Float(e) = p.is { Some(e) } else { None }
}

/// Only the signs of the tools, when there is no room for their names.
fn slim(p: &Piece) -> Piece {
    let mut p = p.clone();
    if let Is::Tool { icon, words } = &mut p.is && !icon.is_empty() { words.clear() }
    p.kids = p.kids.iter().map(slim).collect();
    p
}

/// What lies over the page and doesn't move with it.
fn floats(s: &App, t: Theme, p: &Piece, g: &Stage, cam: Cam, room: P, here: &Here) -> Vec<El> {
    let small = room[0] < 640.0;
    let low = if here.ear.at.is_none() { s.room.get().bottom } else { 0.0 };
    let find = |e: Edge| p.kids.iter().filter(move |k| edge_of(k) == Some(e));
    let draws = |k: &Piece, w: f32| draw::view(s, t, k, w, &here.ear);
    let panel = find(Edge::Right).next();
    let side = if panel.is_some() && !small { panel.map_or(0.0, |p| len(p.w, PANEL)) + 14.0 } else { 0.0 };
    let wide = room[0] - side;
    let mut out: Vec<El> = find(Edge::Middle).filter(|_| panel.is_none()).map(|f| col().absolute(0.0, 0.0).w(wide).h(room[1] - 60.0).center().gap(14.0).children(f.kids.iter().map(|k| draws(k, wide)))).collect();
    if let Some(e) = over_chosen(s, t, p, g, cam, room, wide, here) { out.push(e) }
    out.extend(find(Edge::Top).map(|f| row().absolute(0.0, 14.0).w(wide).justify_center().child(sheet(t, row()).h(t.tall(36.0)).px(14.0).gap(8.0).items_center().radius(9.0).role("status").children(f.kids.iter().map(|k| draws(k, wide))))));
    let h = if t.phone { 54.0 } else if small { 46.0 } else { 40.0 };
    out.extend(find(Edge::Bottom).map(|f| {
        let few = f.kids.iter().map(|k| draw::wide(k) + 2.0).sum::<f32>() + 80.0 > wide - 16.0;
        let mut f = if few || small { slim(f) } else { f.clone() };
        // Fingers want large ones, but none of them may be cut off.
        let tools = f.kids.iter().filter(|k| k.is != Is::Rule).count() as f32;
        // Most phones have no room for the lines between them.
        let tiny = wide < 430.0;
        if tiny { f.kids.retain(|k| k.is != Is::Rule) }
        let each = ((wide - if tiny { 68.0 } else { 90.0 } - (f.kids.len() as f32 - tools) * 11.0) / tools.max(1.0) - 2.0).floor();
        if few || small { for k in f.kids.iter_mut().filter(|k| matches!(k.is, Is::Tool { .. }) && each < t.tall(32.0)) { k.w = crate::pieces::Len::Points(each.max(28.0)) } }
        let bar = sheet(t, row()).h(h).px(4.0).gap(2.0).items_center().radius(12.0).max_w(wide - 12.0).key("plug-tools").role("toolbar").label("Tools")
            .children(f.kids.iter().map(|k| if k.is == Is::Rule { el().w(1.0).h(18.0).mx(4.0).fill(t.line).shrink_by(0.0) } else { draws(k, wide) }))
            .child(zoom(t, cam, here).min_w(if tiny { 44.0 } else { 56.0 }).px(if tiny { 2.0 } else { 8.0 }));
        row().absolute(0.0, room[1] - 62.0 - low).w(wide).h(if t.phone { 54.0 } else { 46.0 }).center().child(bar)
    }));
    out.extend(panel.map(|f| {
        let (w, h, at) = if small { (room[0], (room[1] * 0.62).round(), [0.0, room[1] - (room[1] * 0.62).round()]) } else { (side - 14.0, room[1] - 28.0, [room[0] - side, 14.0]) };
        sheet(t, col()).absolute(at[0], at[1]).w(w).h(h).radius(12.0).clip_corners([12.0; 4]).px(10.0).pt(10.0).pb(10.0 + if small { low } else { 0.0 }).gap(f.gap.max(8.0)).key("plug-panel").role("dialog").label(if f.label.is_empty() { "More".to_owned() } else { f.label.clone() })
            .children(f.kids.iter().map(|k| draws(k, w - 20.0)))
    }));
    out
}

/// What can be done with what is chosen: over it, or under it where that covers less.
#[allow(clippy::too_many_arguments)]
fn over_chosen(s: &App, t: Theme, p: &Piece, g: &Stage, c: Cam, room: P, right: f32, here: &Here) -> Option<El> {
    let f = p.kids.iter().find(|k| edge_of(k) == Some(Edge::Chosen))?;
    let Is::Stage { chosen, .. } = &p.is else { return None };
    // Not while it is moved, and not what was for something else.
    if g.sel.is_empty() || g.hold.as_ref().is_some_and(|h| h.moved) || g.sel.len() != chosen.len() || !g.sel.iter().all(|id| g.name(*id).is_some_and(|n| chosen.iter().any(|c| c == n))) { return None }
    let says = g.canvas.is_some() && here.ear.at.is_none() && remarks::may(s) && matches!(g.sel[..], [id] if g.real(id).is_some() && g.node(id).is_some_and(|n| n.ink().is_none())) && remarks::about(s).is_none();
    if f.kids.is_empty() && !says { return None }
    let each = |k: &Piece| if t.phone && matches!(k.is, Is::Tool { .. }) { draw::wide(k).max(44.0) } else if k.is == Is::Rule { 7.0 } else { draw::wide(k) } + 2.0;
    let slims;
    let f = if t.phone { slims = slim(f); &slims } else { f };
    let all = f.kids.iter().map(each).sum::<f32>() + if says { t.tall(32.0) + 2.0 } else { 0.0 } + 8.0;
    let wide = all.min(room[0] - 16.0);
    let lines = (all / wide).ceil().max(1.0);
    let tall = lines * t.tall(32.0) + 8.0;
    let r = around(g.sel.iter().filter_map(|id| g.rects.get(id).copied().or_else(|| g.routes.iter().find(|r| r.id == *id).map(|r| [r.mid[0], r.mid[1] - 14.0, 0.0, 28.0]))))?;
    let bar = sheet(t, row()).h(tall).max_w(room[0] - 16.0).px(4.0).py(3.0).gap(2.0).items_center().radius(10.0).key("plug-over").role("toolbar").label("Change it");
    let bar = if lines > 1.0 { bar.w(wide).flex_wrap() } else { bar };
    let bar = bar.children(f.kids.iter().map(|k| if k.is == Is::Rule { el().w(1.0).h(18.0).mx(3.0).fill(t.line) } else { draw::view(s, t, k, wide, &here.ear) })).children(says.then(|| remarks::tool(s, t)));
    let (a, b) = (c.over([r[0], r[1]]), c.over([r[0] + r[2], r[1] + r[3]]));
    // The dots for arrows are beside it.
    let gap = if matches!(g.sel[..], [id] if g.may_join && g.node(id).is_some_and(Node::solid)) { OUT + 14.0 } else { 14.0 };
    let (mid, over, under) = ((a[0] + b[0]) / 2.0, a[1] - tall - gap, b[1] + gap);
    let covers = |y: f32| g.nodes.iter().filter(|n| n.solid() && !g.sel.contains(&n.id)).filter_map(|n| g.rects.get(&n.id)).map(|r| {
        let (a, b) = (c.over([r[0], r[1]]), c.over([r[0] + r[2], r[1] + r[3]]));
        ((mid + wide / 2.0).min(b[0]) - (mid - wide / 2.0).max(a[0])).max(0.0) * ((y + tall).min(b[1]) - y.max(a[1])).max(0.0)
    }).sum::<f32>();
    let low = room[1] - 70.0 - tall - if here.ear.at.is_none() { s.room.get().bottom } else { 0.0 };
    // An arrow that goes up or down has room beside it.
    if let [id] = g.sel[..] && let (Some(j), Some(way)) = (g.joins.get(&id), g.routes.iter().find(|r| r.id == id)) {
        let across = way.way.windows(2).map(|p| ((p[0][0] - p[1][0]).abs(), (p[0][1] - p[1][1]).abs())).max_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1))).is_some_and(|d| d.0 > d.1);
        let side = c.over(way.mid)[0] + (hand::label_width(&j.words) / 2.0 + 16.0) * c.z + 10.0;
        if !across && side + wide < right - 8.0 { return Some(bar.absolute(side.round(), (c.over(way.mid)[1] - tall / 2.0).clamp(8.0, low.max(8.0)).round())) }
    }
    let y = if over < 8.0 || (under < low && covers(under) < covers(over)) { under } else { over };
    // Its own middle stays over the middle of what is chosen, however wide it is in the end.
    let x = (mid - wide / 2.0).min(right - wide - 8.0).max(8.0);
    Some(row().absolute(x.round(), y.clamp(8.0, low.max(8.0)).round()).w(wide).justify_center().child(bar.shrink_by(0.0)))
}

fn zoom(t: Theme, cam: Cam, here: &Here) -> El {
    let e = here.clone();
    row().h(t.tall(32.0)).center().radius(8.0).hover_fill(t.wash).key(here.key("fit")).role("button").label("Fit everything").help("Fit everything").focusable(true).focus_ring(2.0, 1.0, t.ink).preserve_focus_on_press(true).cursor(Cursor::Pointer).shrink_by(0.0)
        .on_press(move |s: &mut App| { beside::let_go(s); if let Some(g) = e.of(s) { g.cam = None } })
        .child(text(format!("{}%", (cam.z * 100.0).round())).font(theme::UI).color(t.ink))
}

fn stage(s: &App, t: Theme, p: &Piece, room: P, whole: bool, ear: &Ear) -> El {
    let [w, h] = room;
    let here = Here { ear: ear.clone(), key: p.key.clone() };
    let base = el().w(w).h(h).fill(t.paper);
    let base = if whole { base.clip_rounded(0.0) } else { base.radius(12.0).border(1.0, t.line).clip_corners([12.0; 4]) };
    let Some(g) = s.plugs.get(&ear.id).and_then(|x| x.stages.get(&(ear.at, p.key.clone()))) else { return base };
    g.room.set([w, h]);
    let cam = g.cam();
    let cursor = match &g.hold { Some(h) if h.moved && matches!(h.does, Does::Pan(_) | Does::Move(_)) => Cursor::Grabbing, Some(Hold { does: Does::Pull { .. } | Does::Draw(_), .. }) => Cursor::Crosshair, _ if g.pen || !g.link.is_empty() => Cursor::Crosshair, _ => Cursor::Grab };
    let (a, b, c, d, f) = (here.clone(), here.clone(), here.clone(), here.clone(), here.clone());
    let (m, n, live) = (here.clone(), here.clone(), g.canvas.is_some() && ear.at.is_none());
    let watched = beside::watched(s).filter(|_| live);
    let base = if live {
        base.on_pointer_move_local(move |s: &mut App, p: PointerEvent, tx: &mut Tx| m.points(s, (!p.touch()).then_some([p.x, p.y]), tx))
            .on_hover_change(move |s: &mut App, on, tx: &mut Tx| if on { tx.live_only() } else { n.points(s, None, tx) })
    } else { base };
    let base = if g.pictures && !ear.deaf {
        let n = here.clone();
        base.accepts_files(|_| true).on_drop_files(move |s: &mut App, paths: &[PathBuf], tx: &mut Tx| n.dropped(s, paths, tx))
    } else { base };
    let bare = !p.kids.iter().any(|k| edge_of(k) == Some(Edge::Bottom));
    let page = base.key(here.key("page")).focusable(true).cursor(cursor).label(if p.label.is_empty() { "Canvas".to_owned() } else { p.label.clone() })
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| a.drag(s, d, None, tx)).pointer_buttons([PointerButton::Middle])
        .on_wheel(move |s: &mut App, e: WheelEvent, tx: &mut Tx| b.wheel(s, &e, tx))
        .on_magnify(move |s: &mut App, e: MagnifyEvent, _: &mut Tx| { c.zoom(s, 1.0 + e.delta, Some([e.x, e.y])); true })
        .on_key(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| d.on_key(s, ev, tx))
        .on_paste_content(move |s: &mut App, c: &ClipboardContent, tx: &mut Tx| f.pasted(s, c, tx))
        .child(cv::dots(t, cam).absolute(0.0, 0.0).w(w).h(h).inert())
        .child(el().absolute(cam.x, cam.y).size(1.0, 1.0).child(things(s, t, g, cam, [w, h], &here, p.kids.iter().any(|k| edge_of(k) == Some(Edge::Chosen))).scale(cam.z).origin(0.0, 0.0)))
        .children(watched.as_ref().map(|x| el().absolute(0.0, 0.0).w(w).h(h).radius(if whole { 0.0 } else { 12.0 }).border(3.0, x.1).inert()));
    // What floats isn't a part of the page, so that a press on it isn't one on the page.
    // The comments open beside this, as large as everywhere else, however small the canvas is.
    let about = remarks::about(s).filter(|_| live).and_then(|x| g.nodes.iter().map(|n| n.id).chain(g.joins.keys().copied()).find(|n| g.real(*n) == Some(x))).and_then(|n| g.place_of(n)).map(|r| {
        let (a, b) = (cam.over([r[0], r[1]]), cam.over([r[0] + r[2], r[1] + r[3]]));
        el().key(remarks::ON).absolute(a[0], a[1]).w((b[0] - a[0]).max(1.0)).h((b[1] - a[1]).max(1.0)).inert()
    });
    el().w(w).h(h).child(page.absolute(0.0, 0.0)).children(about).children(floats(s, t, p, g, cam, room, &here))
        .children(bare.then(|| zoom(t, cam, &here).absolute(w - 66.0, h - t.tall(32.0) - 10.0).w(56.0).fill(t.lift).border(1.0, t.line)))
        .children(watched.map(|(name, c)| row().absolute(0.0, 10.0).w(w).justify_center().child(beside::chip(t, &name, c))))
}

/// `bar` says that something floats over what is chosen, where the comments are too.
fn things(s: &App, t: Theme, g: &Stage, cam: Cam, room: P, here: &Here, bar: bool) -> El {
    let seen = |r: Rect| {
        let (a, b) = (cam.over([r[0], r[1]]), cam.over([r[0] + r[2], r[1] + r[3]]));
        b[0] > -60.0 && b[1] > -60.0 && a[0] < room[0] + 60.0 && a[1] < room[1] + 60.0
    };
    let on: HashSet<u64> = g.sel.iter().copied().collect();
    let target = match g.hold.as_ref().map(|h| &h.does) { Some(Does::Pull { to, .. }) => *to, _ => None };
    let hand = match &g.hold { Some(h) if h.moved => if matches!(h.does, Does::Pull { .. } | Does::Draw(_)) { Cursor::Crosshair } else { Cursor::Grabbing }, _ => Cursor::Pointer };
    let one = |n: &Node| {
        let r = g.rects.get(&n.id).copied().filter(|r| on.contains(&n.id) || seen(*r))?;
        let (id, h, h2) = (n.id, here.clone(), here.clone());
        if let Some(l) = n.ink() {
            let line: Vec<P> = l.iter().map(|p| [p[0] + r[0], p[1] + r[1]]).collect();
            let ink = n.piece.color.map_or(t.ink, |c| c.color(t));
            return (line.len() > 1).then(|| cv::pen(&line, cv::around(&line), ink, on.contains(&id), t));
        }
        let mut label = n.piece.label.clone();
        if label.is_empty() {
            let mut w = Vec::new();
            n.piece.words(&mut w);
            label = if w.is_empty() { n.key.clone() } else { w.join(" ").chars().take(200).collect() };
        }
        let edge = (on.contains(&id) || target == Some(id)).then(|| el().absolute(-1.0, -1.0).w(r[2] + 2.0).h(r[3] + 2.0).radius(n.piece.radius + 1.0).border(2.0, if target == Some(id) { t.accent } else { t.ink }).inert());
        Some(el().absolute(r[0], r[1]).w(r[2]).h(r[3]).key(here.key(&format!("{id:x}"))).role("button").label(label).a11y_selected(on.contains(&id)).focusable(true).preserve_focus_on_press(true).cursor(hand)
            .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| h.drag(s, d, Some(id), tx)).pointer_buttons([PointerButton::Middle])
            .on_focus_change(move |s: &mut App, has, tx: &mut Tx| {
                let new = h2.of(s).is_some_and(|g| has && g.hold.is_none() && !g.sel.contains(&id) && { g.sel = vec![id]; true });
                if new { h2.chosen(s, tx) }
            })
            .child(draw::view(s, t, &as_large(&n.piece, n.sizes.is_some(), r), r[2], &here.ear)).children(edge))
    };
    let mut out = el().size(1.0, 1.0).children(g.nodes.iter().filter(|n| n.behind).filter_map(one));
    let ink = t.ink.alpha(0.55);
    for r in &g.routes {
        let (Some(j), b) = (g.joins.get(&r.id), cv::around(&r.way)) else { continue };
        if seen(b) { out = out.child(cv::arrow(r, b, j.dash, j.both, if on.contains(&r.id) { t.ink } else { ink }, if on.contains(&r.id) { 2.4 } else { 1.6 })) }
    }
    out = out.children(g.nodes.iter().filter(|n| !n.behind).filter_map(one));
    for r in &g.routes {
        if let Some(j) = g.joins.get(&r.id).filter(|j| !j.words.is_empty() && seen([r.mid[0], r.mid[1], 1.0, 1.0])) { out = out.child(cv::label(t, r, &j.words, on.contains(&r.id)).inert()) }
    }
    if g.canvas.is_some() && here.ear.at.is_none() { out = out.children(together(s, t, g, cam, bar)) }
    for l in &g.guides { out = out.child(cv::path(l.to_vec(), cv::around(l), t.accent, 1.0 / cam.z, false)) }
    if !here.ear.deaf { out = out.children(handles(t, g, cam, here)) }
    match g.hold.as_ref().filter(|h| h.moved).map(|h| (&h.does, h.from)) {
        Some((Does::Pull { start, at, .. }, _)) => out.child(cv::path(vec![*start, *at], cv::around(&[*start, *at]), t.ink, 1.6, true)),
        Some((Does::Draw(line), _)) if line.len() > 1 => out.child(cv::pen(line, cv::around(line), t.ink, false, t)),
        Some((Does::Box { to, .. }, from)) => {
            let b = cv::around(&[from, *to]);
            out.child(el().absolute(b[0], b[1]).w(b[2]).h(b[3]).fill(t.selection.alpha(0.35)).border(1.0 / cam.z, t.accent).inert())
        }
        _ => out,
    }
}

/// What to pull at what is chosen: its corners and sides for its size, and the dots beside it for arrows. They are as large
/// however far away the page is, and over everything else on it.
fn handles(t: Theme, g: &Stage, cam: Cam, here: &Here) -> Vec<El> {
    let back = 1.0 / cam.z;
    let mut out = Vec::new();
    let held = g.hold.as_ref().filter(|h| h.moved).map(|h| &h.does);
    let still = held.is_none();
    let cursor = |s: Side| match s { [0, _] => Cursor::ResizeNs, [_, 0] => Cursor::ResizeEw, [x, y] if x == y => Cursor::ResizeNwse, _ => Cursor::ResizeNesw };
    if let Some(r) = g.sizes().filter(|_| still || matches!(held, Some(Does::Size { .. }))) {
        if g.sel.len() > 1 { out.push(el().absolute(r[0], r[1]).w(r[2]).h(r[3]).border(1.0 * back, t.ink.alpha(0.5)).inert()) }
        if still {
            let wide = 12.0 * back;
            for s in hand::SIDES {
                let p = hand::side_at(r, s);
                let e = if s[0] == 0 { el().absolute(r[0], p[1] - wide / 2.0).w(r[2]).h(wide) } else { el().absolute(p[0] - wide / 2.0, r[1]).w(wide).h(r[3]) };
                out.push(e.cursor(cursor(s)));
            }
        }
        for s in hand::CORNERS {
            let p = hand::side_at(r, s);
            out.push(el().key(here.key(&format!("corner {} {}", s[0], s[1]))).absolute(p[0], p[1]).size(1.0, 1.0).scale(back).origin(0.0, 0.0)
                .child(el().absolute(-10.0, -10.0).size(20.0, 20.0).center().cursor(cursor(s)).child(el().size(10.0, 10.0).radius(3.0).fill(t.lift).border(2.0, t.ink).inert())));
        }
    }
    if let [id] = g.sel[..] && still && g.may_join && g.node(id).is_some_and(Node::solid) && let Some(r) = g.rects.get(&id) {
        for (i, p) in hand::handles(*r, OUT * back).into_iter().enumerate() {
            out.push(el().key(here.key(&format!("arrow {i}"))).absolute(p[0], p[1]).size(1.0, 1.0).scale(back).origin(0.0, 0.0)
                .child(el().absolute(-10.0, -10.0).size(20.0, 20.0).center().cursor(Cursor::Crosshair).help("Drag to draw an arrow").child(el().size(9.0, 9.0).radius(4.5).fill(t.accent).inert())));
        }
    }
    out
}

/// A sign without a size of its own is as large as the box it stands in lets it be.
fn as_large(p: &Piece, sizes: bool, r: Rect) -> Piece {
    let mut p = p.clone();
    if sizes {
        (p.w, p.h) = (crate::pieces::Len::Points(r[2]), crate::pieces::Len::Points(r[3]));
        for k in &mut p.kids { if matches!(k.is, Is::Sign(_)) && k.size <= 0.0 { k.size = canvas::sign_size(r[2], r[3]) } }
    }
    p
}

/// What there is of others on a canvas: what they have selected, where there are comments, and their pointers.
fn together(s: &App, t: Theme, g: &Stage, cam: Cam, bar: bool) -> Vec<El> {
    let mut out = Vec::new();
    let back = 1.0 / cam.z;
    let still = g.hold.as_ref().is_none_or(|h| !h.moved);
    let of = |id: u64| g.real(id).zip(g.place_of(id));
    for (thing, r) in g.nodes.iter().map(|n| n.id).chain(g.joins.keys().copied()).filter_map(of) {
        let corner = |e: El| el().absolute(r[0] + r[2] - 14.0, r[1] - 12.0).child(e).scale(back).origin(0.0, 0.0);
        if let Some(e) = remarks::on_thing(s, t, thing) { out.push(corner(e)) }
        else if still && !bar && g.knows == g.sel && g.link.is_empty() && remarks::may(s) && matches!(g.sel[..], [id] if g.real(id) == Some(thing)) && remarks::about(s) != Some(thing) { out.push(corner(remarks::first(t))) }
        if let Some((c, name)) = beside::on_thing(s, thing) {
            let w = 2.0 / cam.z.min(1.0);
            out.push(el().key(format!("held{thing:x}")).absolute(r[0] - w, r[1] - w).w(r[2] + 2.0 * w).h(r[3] + 2.0 * w).radius(12.0).border(w, c).inert());
            out.push(el().absolute(r[0] - w, r[1] - w - 20.0).inert().child(beside::tag(name, c)).scale(back).origin(0.0, 1.0));
        }
    }
    out.extend(beside::drawing(s).map(|(line, c)| cv::pen(line, cv::around(line), c, false, t)));
    out.extend(beside::pointers(s, back));
    out
}

/// The stage that is the whole page now, which has the keys and what is pasted.
fn here(s: &App) -> Option<Here> {
    let p = s.plugs.by(s.plug_page()?).filter(|_| s.over.is_none() && s.menu.is_none())?;
    let x = super::view::whole(p)?;
    Some(Here { ear: Ear::new(p.about.id.clone(), None, false), key: x.key.clone() })
}

/// The page is one stage, which has all of the room.
pub fn is_page(s: &App) -> bool {
    s.plug_page().and_then(|n| s.plugs.by(n)).is_some_and(|p| super::view::whole(p).is_some())
}

/// The keyboard is somewhere beside the page: in the sidebar, in a bar or a list.
fn elsewhere(tx: &Tx) -> bool {
    ["side", "app-bar", "plug-tools", "plug-over", "plug-panel"].iter().any(|k| tx.focus_within(*k))
}

/// A key that nothing had, while the page is one stage.
pub fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let arrow = matches!(ev.key, Key::Left | Key::Right | Key::Up | Key::Down) || matches!(&ev.key, Key::Text(c) if "hjklHJKL".contains(c.as_str()));
    !(arrow && elsewhere(tx)) && here(s).is_some_and(|h| h.on_key(s, ev, tx))
}

/// Something is open at the right of the page.
pub fn has_panel(s: &App, id: &str) -> bool {
    s.plugs.get(id).and_then(super::view::whole).is_some_and(|p| p.kids.iter().any(|k| edge_of(k) == Some(Edge::Right)))
}

/// What the list of keys calls it, on the page that is one stage.
pub fn does(s: &mut App, what: &str, tx: &mut Tx) -> bool {
    let Some(h) = here(s) else { return false };
    let (with, shift) = (Mods { cmd: true, ..Mods::NONE }, Mods { shift: true, ..Mods::NONE });
    let c = |c: &str| Key::Text(c.into());
    let (key, mods) = match what {
        "write" => (Key::Enter, Mods::NONE), "double" => (c("d"), with), "copy" => (c("c"), with), "cut" => (c("x"), with), "all" => (c("a"), with), "remove" => (Key::Delete, Mods::NONE),
        "left" => (Key::Left, shift), "right" => (Key::Right, shift), "up" => (Key::Up, shift), "down" => (Key::Down, shift),
        "fit" => (c("0"), Mods::NONE), "in" => (c("="), Mods::NONE), "out" => (c("-"), Mods::NONE), "undo" => (c("u"), Mods::NONE), "redo" => (c("U"), Mods::NONE),
        _ => return false,
    };
    h.keys(s, &KeyEvent { key, mods }, tx)
}

/// The thing that somebody wants to see is chosen and in sight, once its canvas is drawn.
pub(super) fn land(s: &mut App, id: &str, tx: &mut Tx) {
    let Some((canvas, thing)) = s.apps.canvas.jump else { return };
    let Some((at, g)) = s.plugs.of(id).and_then(|p| p.stages.iter_mut().find(|x| x.0.0.is_none() && x.1.canvas == Some(canvas))) else { return };
    let (key, name) = (at.1.clone(), g.nodes.iter().map(|n| n.id).chain(g.joins.keys().copied()).find(|n| g.real(*n) == Some(thing)));
    s.apps.canvas.jump = None;
    let Some(n) = name else { return };
    g.sel = vec![n];
    g.show(thing);
    Here { ear: Ear::new(id.to_owned(), None, false), key }.chosen(s, tx);
}

/// From thing to thing, and from the sidebar to the first. `None` when the keyboard is for something else.
pub fn walk(s: &mut App, way: Way, tx: &mut Tx) -> Option<bool> {
    let h = here(s)?;
    if tx.focus_within("side") && way == Way::Right {
        tx.blur();
        if h.of(s).is_some_and(|g| g.sel.is_empty()) { h.step(s, way, tx); }
        return Some(true);
    }
    if elsewhere(tx) { None } else { Some(h.step(s, way, tx)) }
}

pub fn paste(s: &mut App, c: &ClipboardContent, tx: &mut Tx) {
    if let Some(h) = here(s).filter(|_| !tx.text_focused()) { h.pasted(s, c, tx) }
}

// Pictures that somebody puts on it.

/// What it is called in a message, and the bytes of it or why there are none.
type Came = (String, Result<Vec<u8>, String>);

fn on_disk(p: &Path) -> Came {
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let got = match std::fs::metadata(p) {
        Ok(m) if m.is_dir() => Err(format!("\u{201c}{name}\u{201d} is a folder")),
        Ok(m) if m.len() > MOST_SENT => Err(format!("\u{201c}{name}\u{201d} is larger than {} MB", MOST_SENT >> 20)),
        Ok(_) => std::fs::read(p).map_err(|_| format!("\u{201c}{name}\u{201d} could not be read")),
        Err(_) => Err(format!("\u{201c}{name}\u{201d} could not be read")),
    };
    (name, got)
}

/// Asks for pictures, for the stage that is the page of this plugin.
pub fn choose(s: &mut App, id: &str, tx: &mut Tx) {
    let Some(h) = here(s).filter(|h| h.ear.id == id) else { return };
    let was = h.of(s).and_then(|g| g.canvas);
    pictures::ask(tx, move |s: &mut App, paths, tx| {
        // Another canvas may be open by now, or none.
        if here(s).is_none_or(|n| n.ear.id != h.ear.id) || h.of(s).is_none_or(|g| g.canvas != was) { return s.say("Nothing was added, because that canvas isn\u{2019}t open any more", None, tx) }
        h.put_there(s, paths.iter().map(|p| on_disk(p)).collect(), None, tx);
    });
}

impl Here {
    /// Pictures lie on the stage, and everything else is words for the plugin.
    fn pasted(&self, s: &mut App, c: &ClipboardContent, tx: &mut Tx) {
        let words = c.text();
        if !self.ear.deaf && self.of(s).is_some_and(|g| g.pictures) {
            if !c.files().is_empty() { return self.put_there(s, c.files().iter().map(|p| on_disk(p)).collect(), None, tx) }
            // Words copied in an office app come with a picture of them.
            if let Some(i) = c.image().filter(|_| words.trim().is_empty()) { return self.put_there(s, vec![("Picture".into(), Ok(i.png().to_vec()))], None, tx) }
        }
        self.tell(s, "paste", vec![("text", Value::from(words.replace("\r\n", "\n").chars().take(20_000).collect::<String>()))], tx);
    }

    fn dropped(&self, s: &mut App, paths: &[PathBuf], tx: &mut Tx) {
        let at = tx.drop_point().and_then(|p| self.of(s).map(|g| g.cam().under([p.x, p.y])));
        self.put_there(s, paths.iter().map(|p| on_disk(p)).collect(), at, tx);
    }

    /// Keeps them and tells the plugin where they should lie. Without a place that is the middle of what is in sight.
    fn put_there(&self, s: &mut App, all: Vec<Came>, at: Option<P>, tx: &mut Tx) {
        let (mut new, mut wrong, mut given) = (Vec::new(), None, Vec::new());
        for (name, bytes) in all {
            match bytes.and_then(|b| pictures::block(b).map_err(|_| format!("\u{201c}{name}\u{201d} can\u{2019}t be shown as a picture"))) {
                Ok((d, w)) => if let Kind::Picture(p) = d.kind {
                    s.saver.write(w);
                    given.push(p.file);
                    new.push(json!({ "file": format!("{:x}", p.file), "name": name, "w": i64::from(p.w), "h": i64::from(p.h) }));
                },
                Err(why) => wrong = Some(why),
            }
        }
        if let Some(p) = s.plugs.of(&self.ear.id) { p.given.extend(given) }
        let Some(g) = self.of(s) else { return };
        // An empty canvas would move to have the first one in its middle, away from where it was dropped.
        g.cam = Some(g.cam());
        let at = at.unwrap_or_else(|| { let [w, h] = g.room.get(); g.cam().under([w / 2.0, (h - 60.0) / 2.0]) });
        if !new.is_empty() { self.tell(s, "pictures", vec![("list", Value::from(new)), ("x", Value::from(f64::from(at[0].round()))), ("y", Value::from(f64::from(at[1].round())))], tx) }
        if let Some(why) = wrong { s.say(why, None, tx) }
    }
}
