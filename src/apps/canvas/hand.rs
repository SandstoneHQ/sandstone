//! What the mouse and the pen need to know on a canvas.

use super::P;
use super::route::{self, Rect};

/// How far the pointer goes before a press is a drag.
pub(crate) const FAR: f32 = 4.0;
pub fn label_width(words: &str) -> f32 {
    super::thing::wide(words) * 13.0 + 16.0
}

/// Where arrows are pulled from: the middle of each side.
pub fn handles(r: Rect) -> [P; 4] {
    [[r[0] + r[2] / 2.0, r[1]], [r[0] + r[2], r[1] + r[3] / 2.0], [r[0] + r[2] / 2.0, r[1] + r[3]], [r[0], r[1] + r[3] / 2.0]]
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
    fn a_drawn_line_keeps_its_shape_with_fewer_points() {
        let line: Vec<P> = (0..200).map(|i| [i as f32, (i as f32 / 20.0).sin() * 40.0]).collect();
        let s = simple(&line, 0.6);
        assert!(s.len() < 60, "{}", s.len());
        assert!(line.iter().all(|p| route::off(&s, *p) < 0.7));
        assert_eq!((s[0], s.last()), (line[0], line.last()));
        assert_eq!(simple(&[[1.0, 1.0]], 0.6).len(), 1);
    }
}
