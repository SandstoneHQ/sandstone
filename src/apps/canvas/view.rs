//! A canvas as a picture: in a note, in what is exported, and small among the apps. Its page is made with the kit.

use std::collections::HashMap;

use rune::{Color, El, StrokeStyle, TextStyle, canvas_with, col, el, icon, row, text};
use rune::Shape as Lines;

use super::hand;
use super::route::{self, Rect, Route};
use super::{Cam, EXAMPLE, Hue, P, Shape, Shown, Thing, What};
use crate::app::App;
use crate::library::title;
use crate::pictures;
use crate::theme::{self, Theme};

const SHAPE_NAME: TextStyle = theme::UI_PART_SMALL;

impl Hue {
    pub fn color(self) -> Color {
        let [r, g, b] = match self {
            Hue::Yellow => [0xe0, 0xa8, 0x00],
            Hue::Green => [0x2f, 0x9e, 0x63],
            Hue::Red => [0xd9, 0x53, 0x4a],
            Hue::Violet => [0x8a, 0x5b, 0xd1],
            Hue::Grey => [0x8a, 0x8f, 0x98],
            Hue::Blue => [0x3d, 0x7e, 0xdb],
        };
        Color::srgb_u8(r, g, b)
    }
}

/// The icon of a shape. A logo has its own colour, lighter on a dark page.
pub fn glyph(s: &'static Shape, size: f32, t: Theme) -> El {
    icon(&s.icon, size).color(sign_color(s.color, t))
}

/// The colour of a logo, or the one of words where it could not be seen: a black one in a dark theme, a white one in a
/// light theme.
pub fn sign_color(color: Option<[u8; 3]>, t: Theme) -> Color {
    let Some([r, g, b]) = color else { return t.ink };
    let up = |c: u8| if t.dark { (f32::from(c) * 0.78 + 255.0 * 0.22).round() as u8 } else { c };
    let c = Color::srgb_u8(up(r), up(g), up(b));
    let seen = |c: Color| { let (a, b) = (c.luminance(), t.lift.luminance()); (a.max(b) + 0.05) / (a.min(b) + 0.05) >= SEEN };
    if seen(c) { return c }
    // Black, white and grey ones have no colour to keep. Of the others as much as can be seen.
    if r.max(g).max(b) - r.min(g).min(b) < 40 { return t.ink }
    (1..10).map(|i| c.mix(t.ink, i as f32 / 10.0)).find(|c| seen(*c)).unwrap_or(t.ink)
}

/// The contrast that a logo needs.
const SEEN: f32 = 1.8;

/// Dots that move with the page, further apart when it is small.
pub(crate) fn dots(t: Theme, c: Cam) -> El {
    let color = t.ink.alpha(if t.dark { 0.17 } else { 0.15 });
    canvas_with(move |[w, h], _| {
        let mut step = 22.0 * c.z;
        while step < 15.0 {
            step *= 2.0;
        }
        let r = (1.1 * c.z.sqrt()).clamp(0.7, 1.5);
        let mut all = Lines::with_capacity(((w / step + 2.0) * (h / step + 2.0)) as usize);
        let mut y = c.y.rem_euclid(step);
        while y < h {
            let mut x = c.x.rem_euclid(step);
            while x < w {
                all = all.rounded_rect([x - r, y - r, r * 2.0, r * 2.0], r, color);
                x += step;
            }
            y += step;
        }
        all
    })
}

/// The things themselves, in points of the canvas.
pub fn draw(s: &App, t: Theme, things: &[Thing], rects: &HashMap<u64, Rect>, routes: &[Route]) -> El {
    let shown = |t: &Thing| rects.get(&t.id).copied();
    let mut out = el().size(1.0, 1.0);
    for x in things {
        if let (What::Area { name, hue, .. }, Some(r)) = (&x.what, shown(x)) { out = out.child(area(t, name, *hue, r)) }
    }
    for r in routes {
        let Some(What::Arrow { dash, both, .. }) = things.iter().find(|x| x.id == r.id).map(|x| &x.what) else { continue };
        out = out.child(arrow(r, around(&r.way), *dash, *both, t.ink.alpha(0.55), 1.6));
    }
    for x in things {
        let Some(r) = shown(x) else { continue };
        let solid = |e: El| el().absolute(r[0], r[1]).w(r[2]).h(r[3]).child(e);
        out = match &x.what {
            What::Pen { line } => out.child(pen(line, r, t.ink, false, t)),
            What::Shape { key, name, sub, .. } => out.child(solid(shape(t, super::shape(key), name, sub, r))),
            What::Card { words, hue, .. } => out.child(solid(card(t, words, *hue, r))),
            What::Note { note, .. } => out.child(solid(note_card(s, t, *note, r))),
            What::Picture { file, .. } => out.child(solid(pictures::lying(s, t, *file, r[2], r[3]))),
            _ => out,
        };
    }
    for r in routes {
        if let Some(What::Arrow { words, .. }) = things.iter().find(|x| x.id == r.id).map(|x| &x.what) && !words.is_empty() { out = out.child(label(t, r, words, false)) }
    }
    out
}

pub(crate) fn around(way: &[P]) -> Rect {
    let end = |k: usize, f: fn(f32, f32) -> f32, from: f32| way.iter().map(|p| p[k]).fold(from, f);
    let (x, y) = (end(0, f32::min, f32::INFINITY), end(1, f32::min, f32::INFINITY));
    [x, y, end(0, f32::max, f32::NEG_INFINITY) - x, end(1, f32::max, f32::NEG_INFINITY) - y]
}

/// Room around a line for its width and its point.
const PAD: f32 = 12.0;

fn lines(b: Rect, build: impl Fn(&dyn Fn(P) -> P) -> Lines + 'static) -> El {
    let at = [b[0] - PAD, b[1] - PAD];
    rune::canvas(build(&move |p| [p[0] - at[0], p[1] - at[1]])).absolute(at[0], at[1]).w(b[2] + PAD * 2.0).h(b[3] + PAD * 2.0).inert()
}

fn dashed() -> StrokeStyle {
    StrokeStyle::new().with_dash_array([5.0, 6.0])
}

pub(crate) fn path(way: Vec<P>, b: Rect, c: Color, w: f32, dash: bool) -> El {
    lines(b, move |to| {
        let p: Vec<P> = way.iter().map(|p| to(*p)).collect();
        if dash { Lines::new().stroke_styled(p, false, w, dashed(), c) } else { Lines::new().stroke(p, w, c) }
    })
}

pub(crate) fn arrow(r: &Route, b: Rect, dash: bool, both: bool, c: Color, w: f32) -> El {
    let way = r.way.clone();
    lines(b, move |to| {
        let n = way.len();
        let p: Vec<P> = route::round(&way, 10.0).into_iter().map(to).collect();
        let tip = |from: P, at: P| route::tip(from, at).map(to).to_vec();
        let all = if dash { Lines::new().stroke_styled(p, false, w, dashed(), c) } else { Lines::new().stroke_styled(p, false, w, StrokeStyle::new(), c) };
        let all = all.stroke_styled(tip(way[n - 2], way[n - 1]), false, w, StrokeStyle::new(), c);
        if both { all.stroke_styled(tip(way[1], way[0]), false, w, StrokeStyle::new(), c) } else { all }
    })
}

pub(crate) fn pen(line: &[P], b: Rect, c: Color, on: bool, t: Theme) -> El {
    let way = line.to_vec();
    lines(b, move |to| {
        let p: Vec<P> = way.iter().map(|p| to(*p)).collect();
        let all = if on { Lines::new().stroke_styled(p.clone(), false, 8.0, StrokeStyle::new(), t.selection) } else { Lines::new() };
        all.stroke(p, 2.0, c)
    })
}

fn shape(t: Theme, z: &'static Shape, name: &str, sub: &str, r: Rect) -> El {
    let lines = super::name_lines(r[3], !sub.is_empty());
    let under = (!sub.is_empty()).then(|| text(sub.to_owned()).font(theme::UI_SMALL).color(t.soft).w_full().truncate());
    row().w_full().h_full().px(14.0).gap(13.0).items_center().radius(12.0).fill(t.lift).border(1.0, t.line)
        .shadow(1.0, 3.0, Color::BLACK.alpha(if t.dark { 0.2 } else { 0.06 }))
        .child(glyph(z, super::sign_size(r[2], r[3]), t)).child(col().grow(1.0).min_w(0.0).child(text(name.to_owned()).font(SHAPE_NAME).color(t.ink).w_full().max_lines(lines)).children(under))
}

fn card(t: Theme, words: &str, hue: Hue, r: Rect) -> El {
    let base = el().w_full().h_full().radius(10.0).fill(t.lift).shadow(1.0, 3.0, Color::BLACK.alpha(if t.dark { 0.2 } else { 0.06 }));
    let base = if hue == Hue::Grey { base.border(1.0, t.line) } else {
        base.child(el().absolute(0.0, 0.0).w(r[2]).h(r[3]).radius(10.0).fill(hue.color().alpha(if t.dark { 0.26 } else { 0.2 })))
    };
    base.child(el().absolute(14.0, 12.0).w(r[2] - 28.0).child(text(words.to_owned()).font(theme::UI_FIND).color(t.ink).w_full().wrap()))
}

fn note_card(s: &App, t: Theme, note: u64, r: Rect) -> El {
    let Some(h) = s.note(note) else { return el() };
    // The picture has what the words leave.
    let left = r[3] - super::thing::NOTE[1];
    let pic = h.picture.filter(|_| left > 40.0).map(|f| pictures::filling(s, t, f, r[2], left).radius(8.0));
    let lines = if pic.is_some() { 2 } else { (((r[3] - 48.0) / 19.0) as usize).clamp(1, 30) };
    let gone = h.trashed.is_some();
    let under = if gone { "In the Trash".to_owned() } else { h.preview.clone() };
    col().w_full().h_full().radius(8.0).clip_corners([8.0; 4]).fill(t.lift).border(1.0, t.line).shadow(1.0, 4.0, Color::BLACK.alpha(if t.dark { 0.2 } else { 0.07 }))
        .children(pic)
        .child(col().w_full().px(14.0).pt(12.0).gap(2.0).opacity(if gone { 0.6 } else { 1.0 })
            .child(text(title(h).to_owned()).font(theme::UI_STRONG).color(t.ink).w_full().truncate())
            .child(text(under).font(theme::UI_SMALL).color(t.soft).w_full().max_lines(lines)))
}

fn area(t: Theme, name: &str, hue: Hue, r: Rect) -> El {
    let c = hue.color();
    el().absolute(r[0], r[1]).w(r[2]).h(r[3]).radius(16.0).fill(c.alpha(if t.dark { 0.1 } else { 0.07 })).border(1.5, c.alpha(if t.dark { 0.42 } else { 0.34 }))
        .child(el().absolute(20.0, 13.0).w((r[2] - 40.0).max(20.0)).child(text(name.to_owned()).font(theme::UI_STRONG).color(t.ink).w_full().truncate()))
}

pub(crate) fn label(t: Theme, r: &Route, words: &str, on: bool) -> El {
    let wide = hand::label_width(words) + 8.0;
    row().absolute(r.mid[0] - wide / 2.0 - 8.0, r.mid[1] - 12.0).w(wide + 16.0).h(24.0).center()
        .child(row().h(24.0).px(7.0).items_center().radius(6.0).fill(t.paper).border(1.0, if on { t.line } else { Color::TRANSPARENT }).child(text(words.to_owned()).font(theme::UI_SMALL).color(if on { t.ink } else { t.soft })))
}

/// Things that aren't on a canvas yet, no larger than fits in `room`.
pub fn still(s: &App, t: Theme, things: &[Thing], room: P, pad: f32) -> El {
    shown(s, t, &Shown::new(s, things.to_vec()), room, pad)
}

/// How high a canvas is that is `w` wide in a note. `None` when nothing is on it.
pub fn tall(c: &Shown, w: f32) -> Option<f32> {
    let b = super::around(c.rects.values().copied())?;
    let z = ((w - 48.0) / b[2]).min(1.0);
    Some((b[3] * z + 48.0).clamp(140.0, 460.0).round())
}

/// A canvas that is only looked at.
pub fn shown(s: &App, t: Theme, c: &Shown, room: P, pad: f32) -> El {
    let Some(b) = super::around(c.rects.values().copied()) else { return el().w(room[0]).h(room[1]) };
    let z = ((room[0] - pad * 2.0) / b[2]).min((room[1] - pad * 2.0) / b[3]).min(1.0);
    let at = [(room[0] - b[2] * z) / 2.0 - b[0] * z, (room[1] - b[3] * z) / 2.0 - b[1] * z];
    el().w(room[0]).h(room[1]).clip_rounded(0.0).inert().child(dots(t, Cam { x: at[0], y: at[1], z }).absolute(0.0, 0.0).w(room[0]).h(room[1]))
        .child(el().absolute(at[0], at[1]).size(1.0, 1.0).child(draw(s, t, &c.things, &c.rects, &c.routes).scale(z).origin(0.0, 0.0)))
}

/// A small one for the page with every app.
pub fn picture(s: &App, t: Theme, room: P) -> El {
    still(s, t, &super::words::read(EXAMPLE), room, 16.0)
}
