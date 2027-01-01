//! Archie, the arch of the logo with a face. He stands on the first page only, and eats the notes that somebody brings.
//!
//! He is drawn from a few points, as on the website. Nothing waits for him, and with reduced motion he stands still.

use std::cell::Cell;

use rune::{Color, El, Shape, Tx, canvas};

use crate::app::App;
use crate::theme::Theme;

/// How wide he is where he is measured, and how high with his shadow.
const WIDE: f32 = 240.0;
const HIGH: f32 = 272.0;
/// Where the pages fly in, beside him.
const AIR: f32 = 80.0;
/// What he stands on, and what he moves about.
const FEET: P = [120.0, 262.0];
const BLINK_EVERY: f64 = 5.4;
const BLINK: f64 = 0.22;
const CHEW: f64 = 0.62;
const HOP: f64 = 0.4;
/// How long one page flies.
const FLY: f64 = 1.5;
/// How far an eye goes.
const FAR: f32 = 9.0;
const STEP: f64 = 1.0 / 60.0;

type P = [f32; 2];

/// Where the words are, seen from him. The pages come from the side without words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Words {
    Left,
    Below,
}

#[derive(Debug, Default)]
pub struct Archie {
    /// Where he is in the window.
    place: [f32; 4],
    /// Where the pointer is. Without one he looks at the words.
    pointer: Option<P>,
    look: P,
    /// Somebody points at Import notes.
    pub wants: bool,
    /// How far his mouth is open.
    open: f32,
    flying_since: f64,
    chew: Option<f64>,
    hop: Option<f64>,
    blink: Option<f64>,
    looked: f64,
    words: Cell<Option<Words>>,
    /// The system asks for less motion.
    pub still: Cell<bool>,
}

impl Archie {
    pub fn points(&mut self, at: Option<P>, tx: &mut Tx) {
        if self.pointer == at { return }
        self.pointer = at;
        tx.wake_at(self.looked.max(tx.clock()));
    }

    pub fn hungry(&mut self, on: bool, tx: &mut Tx) {
        if on && !self.wants { self.flying_since = self.looked.max(tx.clock()) }
        self.wants = on;
        tx.wake_at(self.looked.max(tx.clock()));
    }

    pub fn eats(&mut self, tx: &mut Tx) {
        let now = self.looked.max(tx.clock());
        self.chew = Some(now);
        tx.wake_at(now);
    }

    pub fn hops(&mut self, tx: &mut Tx) {
        let now = self.looked.max(tx.clock());
        if self.hop.is_none() { self.hop = Some(now) }
        tx.wake_at(now);
    }

    /// Where he looks and how far his mouth is open.
    pub fn face(&self) -> (P, f32) { (self.look, self.open) }

    fn target(&self) -> P {
        let [x, y, w, h] = self.place;
        match self.pointer {
            Some(p) if w > 0.0 => {
                let d = [(p[0] - x - w / 2.0) / w, (p[1] - y - h * 0.3) / w];
                let far = d[0].hypot(d[1]).max(1e-3);
                let go = (far * 1.6).min(1.0) / far * FAR;
                [d[0] * go, d[1] * go]
            }
            _ if self.words.get() == Some(Words::Below) => [2.0, 7.0],
            _ => [-7.0, 4.0],
        }
    }

    fn pose(&self) -> Pose {
        let now = self.looked;
        let since = |from: Option<f64>, long: f64| from.map(|t| ((now - t) / long) as f32).filter(|u| (0.0..1.0).contains(u));
        let chew = since(self.chew, CHEW);
        let open = if self.still.get() { f32::from(u8::from(self.wants)) } else { self.open };
        let mouth = chew.map_or([0.8 + 0.3 * open, 0.6 + 0.38 * open], |u| between(&CHEWS, u));
        let pages = if open < 0.02 || chew.is_some() { [None; 3] } else if self.still.get() { [Some(0.2), Some(0.45), Some(0.72)] } else {
            [0.0, 1.0, 2.0].map(|i| {
                let u = (now - self.flying_since) / FLY - i / 3.0;
                (u >= 0.0 && self.wants).then(|| u.fract() as f32)
            })
        };
        Pose {
            look: if self.still.get() { self.target() } else { self.look },
            body: chew.map_or([1.0, 1.0], |u| between(&CHOMPS, u)),
            up: since(self.hop, HOP).map_or(0.0, |u| 9.0 * (u * std::f32::consts::PI).sin()),
            lid: 3.0 + 15.0 * open,
            eye: since(self.blink, BLINK).map_or(1.0, |u| 1.0 - 0.92 * (u * std::f32::consts::PI).sin()),
            mouth,
            pages,
        }
    }
}

/// Whether he moved, and when he moves next.
pub fn poll(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    if !s.first() { return false }
    let covered = s.over.is_some() || s.find.is_some();
    let a = &mut s.archie;
    let past = (clock - a.looked).clamp(0.0, 0.1) as f32;
    a.looked = clock;
    if covered { a.wants = false }
    for (at, long) in [(&mut a.chew, CHEW), (&mut a.hop, HOP)] {
        if at.is_some_and(|t| clock >= t + long) { *at = None }
    }
    if a.still.get() {
        (a.chew, a.hop, a.blink) = (None, None, None);
        return true;
    }
    let blink = *a.blink.get_or_insert(clock + BLINK_EVERY);
    if clock >= blink + BLINK { a.blink = Some(clock + BLINK_EVERY) }
    let (to, near) = (a.target(), |fast: f32| 1.0 - (-past * fast).exp());
    for i in 0..2 { a.look[i] += (to[i] - a.look[i]) * near(20.0) }
    let want = f32::from(u8::from(a.wants));
    a.open += (want - a.open) * near(18.0);
    if (want - a.open).abs() < 0.01 { a.open = want }
    let looks = (to[0] - a.look[0]).hypot(to[1] - a.look[1]) > 0.05;
    if !looks { a.look = to }
    let moves = looks || a.wants || a.open != want || a.chew.is_some() || a.hop.is_some() || (blink..blink + BLINK).contains(&clock);
    tx.wake_at(if moves { clock + STEP } else { a.blink.unwrap_or(blink) });
    true
}

/// He, `w` wide without the air beside him.
pub fn view(s: &App, t: Theme, w: f32, words: Words) -> El {
    s.archie.words.set(Some(words));
    let k = w / WIDE;
    let left = if words == Words::Left { AIR } else { 0.0 };
    canvas(draw(&s.archie.pose(), t, k, left)).key("archie").size((WIDE + AIR) * k, HIGH * k).shrink_by(0.0)
        .on_layout_tx(move |s: &mut App, [x, y, _, h]: [f32; 4], tx: &mut Tx| {
            let first = s.archie.place[2] == 0.0;
            s.archie.place = [x + left * k, y, w, h];
            if first { s.archie.look = s.archie.target() }
            tx.wake_at(s.archie.looked.max(tx.clock()));
        })
}

/// How wide he is when he and the air beside him take this much.
pub fn across(room: f32) -> f32 { room * WIDE / (WIDE + AIR) }

/// How wide he may be when this much height is left for him. Too little, and he stays away.
pub fn fits(room: f32, most: f32) -> Option<f32> {
    let w = (room * WIDE / HIGH).min(most);
    (w >= 84.0).then_some(w)
}

#[derive(Debug, PartialEq)]
struct Pose {
    look: P,
    body: P,
    up: f32,
    lid: f32,
    eye: f32,
    mouth: P,
    /// How far each page is on its way.
    pages: [Option<f32>; 3],
}

/// When, how wide, how high.
type Frame = (f32, P);
const CHEWS: [Frame; 8] = [(0.0, [1.1, 0.98]), (0.16, [1.02, 0.16]), (0.3, [1.02, 0.16]), (0.44, [0.8, 0.5]), (0.58, [0.96, 0.16]), (0.68, [0.96, 0.16]), (0.82, [0.82, 0.52]), (1.0, [0.8, 0.6])];
const CHOMPS: [Frame; 6] = [(0.0, [1.0, 1.0]), (0.18, [1.09, 0.88]), (0.4, [0.96, 1.05]), (0.62, [1.05, 0.95]), (0.82, [0.99, 1.015]), (1.0, [1.0, 1.0])];

fn between(all: &[Frame], u: f32) -> P {
    let i = all.partition_point(|f| f.0 <= u).clamp(1, all.len() - 1);
    let ((a, from), (b, to)) = (all[i - 1], all[i]);
    let v = ((u - a) / (b - a)).clamp(0.0, 1.0);
    [from[0] + (to[0] - from[0]) * v, from[1] + (to[1] - from[1]) * v]
}

fn draw(p: &Pose, t: Theme, k: f32, left: f32) -> Shape {
    let c = |hex: u32| Color::srgb_u8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
    let out = |q: P| [(q[0] + left) * k, q[1] * k];
    let body = |q: P| { let q = about(q, FEET, p.body); out([q[0], q[1] - p.up]) };
    let all = |points: Vec<P>, to: &dyn Fn(P) -> P| points.into_iter().map(to).collect::<Vec<P>>();

    let shade = if t.dark { Color::srgb_u8(0, 0, 0).alpha(0.35) } else { t.ink.alpha(0.08) };
    let mut s = Shape::new().fill(all(oval([120.0, 263.0], [124.0, 7.0]), &out), shade);

    let arch = arch(8.0, 232.0, 118.0, 262.0, 8.0);
    // Under where two layers meet, so the page doesn't shine through there. Not up to the edge, where it would be seen.
    for (y, side, hex) in [(230.0, 10.0, 0xc23a17), (190.0, 10.0, 0xee5a24), (146.0, 10.0, 0xff8a4c), (50.0, 34.0, 0xffc48a)] {
        s = s.fill(all(soft([side, y - 1.0, WIDE - 2.0 * side, 2.0], 0.0), &body), c(hex));
    }
    for (from, to, hex) in [(230.0, 262.0, 0x8b210f), (190.0, 230.0, 0xc23a17), (146.0, 190.0, 0xee5a24), (50.0, 146.0, 0xff8a4c), (0.0, 50.0, 0xffc48a)] {
        s = s.fill(all(cut(&cut(&arch, 1, from, false), 1, to, true), &body), c(hex));
    }
    s = s.fill(all(cut(&arch, 0, 204.0, false), &body), c(0x5c0f06).alpha(0.16));

    let hole = self::arch(62.0, 178.0, 178.0, 262.0, 0.0);
    let mouth = |q: P| body(about(q, FEET, p.mouth));
    s = s.fill(all(hole.clone(), &mouth), c(0x2a0704));
    s = s.fill(all(cut(&oval([120.0, 266.0], [44.0, 26.0]), 1, 262.0, true), &mouth), c(0xff5d6c));
    for tooth in [soft([84.0, 112.0, 72.0, 23.0], 0.0), soft([84.0, 112.0, 34.0, 33.0], 5.0), soft([122.0, 112.0, 34.0, 33.0], 5.0)] {
        s = s.fill(all(within(&tooth, &hole), &mouth), c(0xfff8ec));
    }

    for x in [82.0, 158.0] {
        let eye = oval([x, 82.0], [25.0, 29.0]);
        let shut = |q: P| body(about(q, [x, 87.8], [1.0, p.eye]));
        let at = [x + p.look[0], 84.0 + p.look[1]];
        s = s.fill(all(eye.clone(), &shut), Color::WHITE);
        s = s.fill(all(within(&oval(at, [13.0, 16.0]), &eye), &shut), c(0x1c0603));
        s = s.fill(all(within(&oval([at[0] + 5.0, at[1] - 7.0], [4.6, 4.6]), &eye), &shut), Color::WHITE);
        let lid: Vec<P> = (0..=12).map(|i| { let u = i as f32 / 6.0 - 1.0; [x + 29.0 * u, 97.0 + 7.0 * u * u + p.lid] }).chain([[x + 29.0, 130.0], [x - 29.0, 130.0]]).collect();
        // A little wider than the eye, or a white line stays around it.
        s = s.fill(all(within(&lid, &oval([x, 82.0], [25.8, 29.8])), &body), c(0xff8a4c).alpha(if p.eye < 0.99 { 0.0 } else { 1.0 }));
    }

    for u in p.pages.into_iter().flatten() {
        let (v, side) = (u * u * (3.0 - 2.0 * u), if left > 0.0 { 1.0 } else { -1.0 });
        let seen = (u / 0.2).min((1.0 - u) / 0.18).clamp(0.0, 1.0);
        let small = 1.0 - 0.7 * ((v - 0.55) / 0.45).clamp(0.0, 1.0);
        // From beside him into his mouth.
        let from = if left > 0.0 { -48.0 } else { 288.0 };
        let mid = [from + (121.0 - from) * v, 49.0 + 148.0 * v];
        let (sin, cos) = (side * (-14.0 + 34.0 * v)).to_radians().sin_cos();
        let page = |q: P| { let q = [(q[0] - 23.0) * small, (q[1] - 29.0) * small]; out([mid[0] + q[0] * cos - q[1] * sin, mid[1] + q[0] * sin + q[1] * cos]) };
        s = s.fill(all(soft([-0.8, -0.8, 47.6, 59.6], 5.8), &page), c(0xd4d4d4).alpha(seen)).fill(all(soft([0.8, 0.8, 44.4, 56.4], 4.4), &page), Color::WHITE.alpha(seen));
        for (y, to) in [(15.0, 31.0), (25.0, 37.0), (34.0, 37.0), (43.0, 26.0)] {
            s = s.fill(all(soft([7.5, y - 1.75, to - 6.0, 3.5], 1.75), &page), c(0xc9c9c9).alpha(seen));
        }
    }
    s
}

/// `q`, stretched about `m`.
fn about(q: P, m: P, by: P) -> P { [m[0] + (q[0] - m[0]) * by[0], m[1] + (q[1] - m[1]) * by[1]] }

fn oval(m: P, r: P) -> Vec<P> {
    (0..48).map(|i| { let (sin, cos) = (i as f32 / 48.0 * std::f32::consts::TAU).sin_cos(); [m[0] + r[0] * cos, m[1] + r[1] * sin] }).collect()
}

/// A rectangle with round corners.
fn soft([x, y, w, h]: [f32; 4], r: f32) -> Vec<P> {
    if r == 0.0 { return vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]] }
    let corner = |cx: f32, cy: f32, from: f32| (0..=5).map(move |i| { let (sin, cos) = (from + i as f32 / 5.0 * std::f32::consts::FRAC_PI_2).sin_cos(); [cx + r * cos, cy + r * sin] });
    let q = std::f32::consts::FRAC_PI_2;
    corner(x + w - r, y + h - r, 0.0).chain(corner(x + r, y + h - r, q)).chain(corner(x + r, y + r, 2.0 * q)).chain(corner(x + w - r, y + r, 3.0 * q)).collect()
}

/// Half a circle on two straight sides, with the lower corners a little round.
fn arch(x0: f32, x1: f32, spring: f32, ground: f32, r: f32) -> Vec<P> {
    let (m, half) = ((x0 + x1) / 2.0, (x1 - x0) / 2.0);
    let mut out: Vec<P> = (0..=40).map(|i| { let (sin, cos) = (std::f32::consts::PI * (1.0 + i as f32 / 40.0)).sin_cos(); [m + half * cos, spring + half * sin] }).collect();
    if r == 0.0 { out.extend([[x1, ground], [x0, ground]]); return out }
    let q = std::f32::consts::FRAC_PI_2;
    for (cx, from) in [(x1 - r, 0.0), (x0 + r, q)] {
        out.extend((0..=5).map(|i| { let (sin, cos) = (from + i as f32 / 5.0 * q).sin_cos(); [cx + r * cos, ground - r + r * sin] }));
    }
    out
}

/// What is on one side of a line across (`axis` 1) or down (`axis` 0).
fn cut(points: &[P], axis: usize, at: f32, less: bool) -> Vec<P> {
    halve(points, |q| if less { at - q[axis] } else { q[axis] - at })
}

/// What of `points` is in `hole`, which has no dents and goes round clockwise.
fn within(points: &[P], hole: &[P]) -> Vec<P> {
    let mut out = points.to_vec();
    for (i, a) in hole.iter().enumerate() {
        let b = hole[(i + 1) % hole.len()];
        out = halve(&out, |q| (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]));
    }
    out
}

fn halve(points: &[P], side: impl Fn(P) -> f32) -> Vec<P> {
    let mut out = Vec::with_capacity(points.len() + 2);
    for (i, &a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        let (da, db) = (side(a), side(b));
        if da >= 0.0 { out.push(a) }
        if (da > 0.0 && db < 0.0) || (da < 0.0 && db > 0.0) {
            let u = da / (da - db);
            out.push([a[0] + (b[0] - a[0]) * u, a[1] + (b[1] - a[1]) * u]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pose() -> Pose { Pose { look: [0.0, 0.0], body: [1.0, 1.0], up: 0.0, lid: 3.0, eye: 1.0, mouth: [0.8, 0.6], pages: [None; 3] } }

    #[test]
    fn what_is_cut_stays_inside() {
        let eye = oval([82.0, 82.0], [25.0, 29.0]);
        for look in [[9.0, 0.0], [-9.0, 0.0], [0.0, 9.0], [0.0, -9.0], [6.4, 6.4]] {
            let pupil = within(&oval([82.0 + look[0], 84.0 + look[1]], [13.0, 16.0]), &eye);
            assert!(pupil.len() > 20, "{look:?}");
            assert!(pupil.iter().all(|q| ((q[0] - 82.0) / 25.0).hypot((q[1] - 82.0) / 29.0) < 1.01), "{look:?}");
        }
        let band = cut(&cut(&arch(8.0, 232.0, 118.0, 262.0, 8.0), 1, 50.0, false), 1, 147.0, true);
        assert!(band.iter().all(|q| (50.0..=147.0).contains(&q[1]) && (8.0..=232.0).contains(&q[0])));
        assert!(within(&oval([400.0, 400.0], [5.0, 5.0]), &eye).is_empty());
    }

    #[test]
    fn he_stands_still_with_reduced_motion() {
        let mut a = Archie::default();
        a.still.set(true);
        (a.chew, a.hop, a.blink) = (None, None, None);
        let rests = a.pose();
        a.looked = 2.7;
        assert_eq!(a.pose(), rests);
        a.wants = true;
        let eats = a.pose();
        a.looked = 9.1;
        assert_eq!(a.pose(), eats, "the pages stand in the air");
        assert!(eats.pages.iter().all(Option::is_some) && eats.mouth[1] > rests.mouth[1]);
    }

    #[test]
    fn a_movement_ends_as_it_began() {
        assert_eq!(between(&CHEWS, 1.0), pose().mouth);
        assert_eq!((between(&CHOMPS, 0.0), between(&CHOMPS, 1.0)), ([1.0, 1.0], [1.0, 1.0]));
        assert!((between(&CHEWS, 0.23)[1] - 0.16).abs() < 1e-5);
    }
}
