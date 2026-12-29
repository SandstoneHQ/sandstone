//! What stands for a space: the first letter of its name, on a colour of its own, or a small picture.
use crate::app::App;
use crate::pictures;
use crate::popup::{self, At, Menu};
use crate::store::Write;
use crate::theme::{self, Theme};
use crate::themes::{self, Rgb};
use crate::{icons, menu};
use rune::{Color, El, FileDialogOptions, ImageLimits, SurfaceFit, Tx, el, row, text};
use std::sync::Arc;

/// How a space says that it has a picture. The rest is the picture, as text. A colour is `#c96a16`.
const PNG: &str = "png:";
/// Three for each of the 24 points at which it is shown largest.
const SIDE: u32 = 72;
/// The server takes this many letters. Even a photo of this size is far below it.
const MOST: usize = 40_000;
const LARGEST: u64 = 50 << 20;

/// A picture for a badge of any file with one. All of it is in there, so no logo is cut off, and nothing shows
/// through, so it looks the same on a dark page.
pub(crate) fn small(bytes: &[u8]) -> Option<String> {
    let limits = ImageLimits::new();
    let read = |side: u32| rune::raster_rgba_contain(bytes, side, side, limits).or_else(|_| rune::svg_rgba_with_options(bytes, &rune::SvgRasterOptions::new(side))).ok();
    let whole = read(SIDE)?;
    let clear = whole.2.as_chunks::<4>().0.iter().any(|p| p[3] < 250);
    // One with nothing around it stands on a tile, a little away from its edges.
    let (w, h, rgba) = if clear { read(SIDE - 16)? } else { whole };
    if w == 0 || h == 0 || w > SIDE || h > SIDE { return None }
    let px = rgba.as_chunks::<4>().0;
    let behind = if clear {
        let (mut light, mut all) = (0.0, 0.0);
        for [r, g, b, a] in px {
            let a = f32::from(*a);
            light += (0.299 * f32::from(*r) + 0.587 * f32::from(*g) + 0.114 * f32::from(*b)) * a;
            all += a;
        }
        if all == 0.0 { return None }
        // A white logo can't be seen on white.
        if light / all > 200.0 { [0x1d, 0x20, 0x25] } else { [255; 3] }
    } else {
        let [r, g, b, _] = px[0];
        [r, g, b]
    };
    let mut out: Vec<u8> = (0..SIDE * SIDE).flat_map(|_| [behind[0], behind[1], behind[2], 255]).collect();
    let (x0, y0) = ((SIDE - w) / 2, (SIDE - h) / 2);
    for (i, p) in px.iter().enumerate() {
        let (x, y) = (i as u32 % w + x0, i as u32 / w + y0);
        let at = ((y * SIDE + x) * 4) as usize;
        for c in 0..3 {
            let a = u32::from(p[3]);
            out[at + c] = ((u32::from(p[c]) * a + u32::from(behind[c]) * (255 - a) + 127) / 255) as u8;
        }
    }
    let png = rune::encode_png_rgba8(SIDE, SIDE, &out).ok()?;
    let look = format!("{PNG}{}", rune_base64::STANDARD.encode(&png));
    (look.len() <= MOST).then_some(look)
}

/// White letters can be read on it.
fn under_white(c: Rgb) -> Rgb {
    (0..20).map(|k| themes::mix(c, [0; 3], f64::from(k) * 0.05)).find(|c| themes::contrast(*c, [255; 3]) >= 4.5).unwrap_or([0; 3])
}

/// The badge of a space, 20 points wide.
pub fn view(s: &App, t: Theme, id: u64, size: f32) -> El {
    let x = s.spaces.iter().find(|x| x.id == id);
    let (name, look) = x.map_or(("", ""), |x| (x.name.as_str(), x.look.as_str()));
    let e = el().size(size, size).radius(size / 4.0);
    if let Some(packed) = look.strip_prefix(PNG) {
        // Another picture is another one to keep ready.
        let key = packed.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
        let shown = pictures::image_by(s, key, size, || {
            let bytes = rune_base64::STANDARD.decode(packed.as_bytes());
            move |_| bytes.map(Arc::from).map_err(|_| rune::ImageError("this is no picture".into()))
        });
        if let Some(i) = shown.filter(|i| i.error().is_none()) {
            // A hair around it, or a white one has no edges on a light page.
            return e.fill(t.wash).pixels_fit(i.pixels(), SurfaceFit::Fill).child(el().absolute(0.0, 0.0).size(size, size).radius(size / 4.0).border(1.0, t.ink.alpha(0.14)));
        }
    }
    let first: String = name.trim().chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
    let (fill, ink) = themes::parse(look).map_or((t.ink, t.paper), |c| (theme::color(under_white(c)), Color::WHITE));
    e.center().fill(fill).child(text(first).font(theme::UI_LABEL).color(ink))
}

impl App {
    pub fn set_badge(&mut self, id: u64, look: &str) {
        if let Some(x) = self.spaces.iter_mut().find(|x| x.id == id && x.look != look) {
            x.look = look.into();
            self.saver.write(Write::Space(x.clone()));
        }
    }

    /// A picture from a file.
    pub fn badge_of(&mut self, id: u64, path: &std::path::Path, tx: &mut Tx) {
        let bytes = std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= LARGEST).then(|| std::fs::read(path).ok()).flatten();
        match bytes.and_then(|b| small(&b)) {
            Some(look) => self.set_badge(id, &look),
            None => self.say("That picture could not be read", None, tx),
        }
    }
}

fn choose(id: u64, tx: &mut Tx) {
    let ends = pictures::ENDS.iter().copied().chain(["svg"]).map(str::to_owned).collect();
    let options = FileDialogOptions { title: "Choose an icon".into(), filters: vec![("Pictures".into(), ends)], ..FileDialogOptions::default() };
    tx.open_files(options, move |s: &mut App, answer, tx| match answer {
        Ok(Some(paths)) => if let Some(p) = paths.first() { s.badge_of(id, p, tx) },
        Ok(None) => {}
        Err(_) => s.say("The window for choosing files did not open", None, tx),
    });
}

/// In the menu of the spaces.
pub fn act(t: Theme, id: u64, at: At) -> El {
    popup::act("m-badge", &icons::PIC, "Change icon", t, move |s, tx| popup::open(s, Menu::Badge { space: id, at: at.clone() }, tx))
}

pub fn menu(s: &App, t: Theme, id: u64) -> Option<El> {
    let x = s.spaces.iter().find(|x| x.id == id)?;
    let pictured = x.look.starts_with(PNG);
    let now = if pictured { Some("") } else { Some(x.look.as_str()).filter(|l| !l.is_empty()) };
    Some(popup::list(t, "Icon").w(264.0)
        .child(row().w_full().px(9.0).pt(8.0).pb(6.0).gap(11.0).items_center()
            .child(view(s, t, id, 24.0))
            .child(text(x.name.clone()).font(theme::UI_STRONG).color(t.ink).grow(1.0).min_w(0.0).truncate()))
        .child(popup::act("m-picture", &icons::PIC, if pictured { "Choose another picture" } else { "Choose a picture" }, t, move |_, tx| choose(id, tx)))
        .child(menu::line(t))
        .child(text("Letter on a colour").font(theme::UI_SMALL).color(t.soft).px(9.0).pt(4.0).pb(2.0))
        .child(popup::dots(t, now, true, move |s, c| s.set_badge(id, c.unwrap_or_default()))))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let px: Vec<u8> = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| f(x, y)).collect();
        rune::encode_png_rgba8(w, h, &px).unwrap()
    }

    fn at(look: &str, x: u32, y: u32) -> [u8; 4] {
        let bytes = rune_base64::STANDARD.decode(look.strip_prefix(PNG).unwrap().as_bytes()).unwrap();
        let (w, h, px) = rune::raster_rgba_contain(&bytes, SIDE, SIDE, ImageLimits::new()).unwrap();
        assert_eq!((w, h), (SIDE, SIDE));
        px.as_chunks::<4>().0[(y * SIDE + x) as usize]
    }

    #[test]
    fn a_picture_is_whole_and_nothing_shows_through() {
        // A wide one keeps its ends, on the colour that is at its edge.
        let wide = small(&png(300, 100, |x, _| if (10..20).contains(&x) || x > 280 { [200, 0, 0, 255] } else { [20, 30, 40, 255] })).unwrap();
        assert_eq!(at(&wide, 36, 2), [20, 30, 40, 255]);
        assert!(at(&wide, 70, 36)[0] > 150, "its right end is there");
        // A logo with nothing around it stands on white, and a white one on dark.
        let ring = |c: [u8; 3]| small(&png(200, 200, move |x, y| if (50..150).contains(&x) && (50..150).contains(&y) { [c[0], c[1], c[2], 255] } else { [0; 4] })).unwrap();
        assert_eq!((at(&ring([180, 60, 0]), 1, 1), at(&ring([180, 60, 0]), 36, 36)), ([255; 4], [180, 60, 0, 255]));
        assert_eq!((at(&ring([255; 3]), 1, 1), at(&ring([255; 3]), 36, 36)), ([0x1d, 0x20, 0x25, 255], [255; 4]));
        let svg = small(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" fill="#0000ff"/></svg>"##).unwrap();
        assert_eq!(at(&svg, 36, 36), [0, 0, 255, 255]);
        assert!(small(b"not a picture").is_none() && small(&png(9, 9, |_, _| [0; 4])).is_none());
    }

    #[test]
    fn the_worst_picture_still_fits() {
        // Nothing is as large as noise.
        let noise = small(&png(400, 400, |x, y| { let n = (x * 7919 + y * 104_729).wrapping_mul(2_654_435_761); [n as u8, (n >> 8) as u8, (n >> 16) as u8, 255] })).unwrap();
        assert!(noise.len() <= MOST, "{}", noise.len());
    }

    #[test]
    fn letters_can_be_read_on_every_colour() {
        for (name, c) in crate::library::COLORS {
            assert!(themes::contrast(under_white(themes::parse(c).unwrap()), [255; 3]) >= 4.5, "{name}");
        }
    }
}
