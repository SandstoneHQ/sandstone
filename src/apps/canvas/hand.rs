//! What the mouse and the pen need to know on a canvas.

use super::P;
use super::route::{self, Rect};

/// How far the pointer goes before a press is a drag.
pub(crate) const FAR: f32 = 4.0;
pub fn label_width(words: &str) -> f32 {
    super::thing::wide(words) * 13.0 + 16.0
}

/// Where arrows are pulled from: beside the middle of each side, `out` away from it. The side itself is for the size.
pub fn handles(r: Rect, out: f32) -> [P; 4] {
    [[r[0] + r[2] / 2.0, r[1] - out], [r[0] + r[2] + out, r[1] + r[3] / 2.0], [r[0] + r[2] / 2.0, r[1] + r[3] + out], [r[0] - out, r[1] + r[3] / 2.0]]
}

/// Which side or corner is held: -1 is the left or the top, 1 the right or the bottom, and 0 stays as it is.
pub type Side = [i8; 2];

pub const CORNERS: [Side; 4] = [[-1, -1], [1, -1], [1, 1], [-1, 1]];
pub const SIDES: [Side; 4] = [[0, -1], [1, 0], [0, 1], [-1, 0]];

/// Where a side or corner is.
pub fn side_at(r: Rect, s: Side) -> P {
    [r[0] + r[2] * f32::from(s[0] + 1) / 2.0, r[1] + r[3] * f32::from(s[1] + 1) / 2.0]
}

/// The side or corner of `r` that a point takes hold of. A corner reaches further than a side, and what is too small for
/// both has corners only, so that there is always some of it left to be moved by.
pub fn held(r: Rect, p: P, corner: f32, side: f32) -> Option<Side> {
    let near = CORNERS.into_iter().map(|c| { let q = side_at(r, c); (c, (q[0] - p[0]).hypot(q[1] - p[1])) }).filter(|x| x.1 < corner).min_by(|a, b| a.1.total_cmp(&b.1));
    if let Some((c, _)) = near { return Some(c) }
    let off = |i: usize| [(-1, (p[i] - r[i]).abs()), (1, (p[i] - r[i] - r[i + 2]).abs())].into_iter().filter(|x| x.1 < side).min_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0);
    let along = |i: usize| p[i] > r[i] && p[i] < r[i] + r[i + 2];
    if r[2] > corner * 3.0 && along(0) && let Some(y) = off(1) { return Some([0, y]) }
    if r[3] > corner * 3.0 && along(1) && let Some(x) = off(0) { return Some([x, 0]) }
    None
}

/// `r` with this side pulled by `by`. `keep` keeps its proportions, `middle` its middle. It never becomes smaller than
/// `least`, and what is across from the side stays where it is.
pub fn pulled(r: Rect, s: Side, by: P, keep: bool, middle: bool, least: P) -> Rect {
    let twice = if middle { 2.0 } else { 1.0 };
    let mut to = [0, 1].map(|i| (r[i + 2] + by[i] * f32::from(s[i]) * twice).max(least[i]));
    if keep && r[2] > 0.0 && r[3] > 0.0 {
        let k = [to[0] / r[2], to[1] / r[3]];
        let k = if s[0] == 0 { k[1] } else if s[1] == 0 { k[0] } else { k[0].max(k[1]) };
        let k = k.max(least[0] / r[2]).max(least[1] / r[3]);
        to = [r[2] * k, r[3] * k];
    }
    let at = [0, 1].map(|i| {
        let more = to[i] - r[i + 2];
        if middle || s[i] == 0 { r[i] - more / 2.0 } else if s[i] < 0 { r[i] - more } else { r[i] }
    });
    [at[0], at[1], to[0], to[1]]
}

/// How far a side has to go on to be level with others, or for this to be as wide or as tall as one of them, with the
/// lines that say so.
pub fn as_large(others: &[&Rect], b: Rect, s: Side, middle: bool, near: f32) -> (P, Vec<[P; 2]>) {
    let (mut by, mut guides) = ([0.0; 2], Vec::new());
    for i in 0..2 {
        if s[i] == 0 { continue }
        let (sign, twice) = (f32::from(s[i]), if middle { 2.0 } else { 1.0 });
        let edge = if s[i] < 0 { b[i] } else { b[i] + b[i + 2] };
        // The same size comes first when both are as near.
        let mut best: Option<(f32, bool, &Rect)> = None;
        for o in others {
            let size = (o[i + 2] - b[i + 2]) * sign / twice;
            let ends = [o[i], o[i] + o[i + 2] / 2.0, o[i] + o[i + 2]].map(|to| to - edge);
            for (d, same) in std::iter::once((size, true)).chain(ends.map(|d| (d, false))) {
                if d.abs() < near && best.is_none_or(|x| d.abs() < x.0.abs() - 0.01) { best = Some((d, same, o)) }
            }
        }
        let Some((d, same, o)) = best else { continue };
        by[i] = d;
        let j = 1 - i;
        let line = |a: f32, b: f32, at: f32| if i == 0 { [[a, at], [b, at]] } else { [[at, a], [at, b]] };
        if same {
            let new = b[i + 2] + d * sign * twice;
            let from = if middle { b[i] - d * sign } else if s[i] < 0 { b[i] + d } else { b[i] };
            guides.push(line(from, from + new, b[j] + b[j + 2] + near * 1.5));
            guides.push(line(o[i], o[i] + o[i + 2], o[j] + o[j + 2] + near * 1.5));
        } else {
            let (lo, hi) = (b[j].min(o[j]) - 14.0, (b[j] + b[j + 2]).max(o[j] + o[j + 2]) + 14.0);
            guides.push(if i == 0 { [[edge + d, lo], [edge + d, hi]] } else { [[lo, edge + d], [hi, edge + d]] });
        }
    }
    (by, guides)
}

/// Where something that was at `r` is when the box around it and others went from `a` to `b`.
pub fn along_with(r: Rect, a: Rect, b: Rect) -> Rect {
    let k = [0, 1].map(|i| if a[i + 2] > 0.0 { b[i + 2] / a[i + 2] } else { 1.0 });
    [b[0] + (r[0] - a[0]) * k[0], b[1] + (r[1] - a[1]) * k[1], r[2] * k[0], r[3] * k[1]]
}

pub(crate) fn level_with(others: &[&Rect], b: Rect, near: f32) -> (Rect, Vec<[P; 2]>) {
    let mut best: [Option<(f32, f32, &Rect)>; 2] = [None, None];
    for (i, best) in best.iter_mut().enumerate() {
        for o in others {
            for part in [0.0, 0.5, 1.0] {
                let to = o[i] + o[i + 2] * part;
                let d = to - b[i] - b[i + 2] * part;
                if d.abs() < near && best.is_none_or(|x| d.abs() < x.0.abs()) {
                    *best = Some((d, to, o));
                }
            }
        }
    }
    let by = best.map(|x| x.map_or(0.0, |x| x.0));
    let b = [b[0] + by[0], b[1] + by[1], b[2], b[3]];
    let span = |o: &Rect, i: usize| (b[i].min(o[i]) - 14.0, (b[i] + b[i + 2]).max(o[i] + o[i + 2]) + 14.0);
    let mut guides = Vec::new();
    if let Some((_, x, o)) = best[0] {
        let (lo, hi) = span(o, 1);
        guides.push([[x, lo], [x, hi]]);
    }
    if let Some((_, y, o)) = best[1] {
        let (lo, hi) = span(o, 0);
        guides.push([[lo, y], [hi, y]]);
    }
    (b, guides)
}

/// A line with only the points that make a difference (Ramer, Douglas and Peucker).
pub(crate) fn simple(line: &[P], most: f32) -> Vec<P> {
    let (Some(a), Some(b)) = (line.first(), line.last()) else { return Vec::new() };
    let far = line.iter().enumerate().map(|(i, p)| (route::off(&[*a, *b], *p), i)).max_by(|x, y| x.0.total_cmp(&y.0));
    match far {
        Some((d, i)) if d > most && i > 0 && i + 1 < line.len() => {
            let mut out = simple(&line[..=i], most);
            out.pop();
            out.extend(simple(&line[i..], most));
            out
        }
        _ if line.len() > 1 => vec![*a, *b],
        _ => line.to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_side_is_pulled_and_the_other_one_stays() {
        let r = [100.0, 100.0, 200.0, 80.0];
        for (s, by, new) in [
            ([1, 0], [30.0, 99.0], [100.0, 100.0, 230.0, 80.0]), ([-1, 0], [30.0, 99.0], [130.0, 100.0, 170.0, 80.0]),
            ([0, -1], [99.0, -20.0], [100.0, 80.0, 200.0, 100.0]), ([-1, -1], [-10.0, -20.0], [90.0, 80.0, 210.0, 100.0]),
            // No further than its least size, and never through itself.
            ([1, 1], [-900.0, -900.0], [100.0, 100.0, 60.0, 40.0]), ([-1, -1], [900.0, 900.0], [240.0, 140.0, 60.0, 40.0]),
        ] { assert_eq!(pulled(r, s, by, false, false, [60.0, 40.0]), new, "{s:?} {by:?}"); }
        assert_eq!(pulled(r, [1, 1], [200.0, 0.0], true, false, [60.0, 40.0]), [100.0, 100.0, 400.0, 160.0], "in proportion");
        assert_eq!(pulled(r, [1, 0], [100.0, 0.0], true, false, [60.0, 40.0]), [100.0, 80.0, 300.0, 120.0], "a side in proportion grows both ways");
        assert_eq!(pulled(r, [1, 0], [10.0, 0.0], false, true, [60.0, 40.0]), [90.0, 100.0, 220.0, 80.0], "from its middle");
        assert_eq!(pulled(r, [1, 1], [-900.0, -900.0], true, false, [60.0, 40.0]), [100.0, 100.0, 100.0, 40.0], "small, and still in proportion");
    }

    #[test]
    fn a_point_takes_hold_of_a_corner_before_a_side() {
        let r = [0.0, 0.0, 200.0, 80.0];
        for (p, s) in [([199.0, 79.0], Some([1, 1])), ([-3.0, -3.0], Some([-1, -1])), ([100.0, 3.0], Some([0, -1])), ([202.0, 40.0], Some([1, 0])), ([100.0, 40.0], None), ([100.0, -9.0], None), ([230.0, 40.0], None)] {
            assert_eq!(held(r, p, 11.0, 6.0), s, "{p:?}");
        }
        assert_eq!(held([0.0, 0.0, 20.0, 20.0], [10.0, 1.0], 6.0, 6.0), Some([0, -1]));
        assert_eq!(held([0.0, 0.0, 17.0, 17.0], [8.5, 1.0], 6.0, 6.0), None, "too small for sides");
    }

    #[test]
    fn it_becomes_as_large_as_its_neighbour() {
        let (o, b) = ([0.0, 0.0, 300.0, 120.0], [500.0, 200.0, 296.0, 80.0]);
        let (by, guides) = as_large(&[&o], b, [1, 0], false, 6.0);
        assert_eq!((by, guides.len()), ([4.0, 0.0], 2));
        assert_eq!(as_large(&[&o], b, [-1, 0], false, 6.0).0, [-4.0, 0.0]);
        assert_eq!(as_large(&[&o], [498.0, 200.0, 296.0, 80.0], [1, 0], true, 6.0).0, [2.0, 0.0]);
        // Level with the side of another one.
        let (by, guides) = as_large(&[&o], [100.0, 200.0, 197.0, 80.0], [1, 0], false, 6.0);
        assert_eq!((by, &guides[..]), ([3.0, 0.0], &[[[300.0, -14.0], [300.0, 294.0]]][..]));
        assert!(as_large(&[&o], [500.0, 200.0, 200.0, 80.0], [1, 1], false, 6.0).1.is_empty());
    }

    #[test]
    fn a_drawn_line_keeps_its_shape_with_fewer_points() {
        let line: Vec<P> = (0..200).map(|i| [i as f32, (i as f32 / 20.0).sin() * 40.0]).collect();
        let s = simple(&line, 0.6);
        assert!(s.len() < 60, "{}", s.len());
        assert!(line.iter().all(|p| route::off(&s, *p) < 0.7));
        assert_eq!((s[0], s.last()), (line[0], line.last()));
        assert_eq!(simple(&[[1.0, 1.0]], 0.6).len(), 1);
    }
}
