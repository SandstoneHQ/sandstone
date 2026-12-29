//! Pages that are drawn by somebody else, such as those of a PDF. They are drawn on a thread of their own, the ones on
//! screen first, and forgotten again when enough others came after them.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::Arc;

use rune::{Pixels, Waker};
#[cfg(target_os = "macos")]
use rune::{PdfPreview, PdfPreviewError};

use super::read::Not;

/// Something with pages.
pub trait Paper: Send {
    fn count(&self) -> usize;
    /// Page `i` with its longer side of so many pixels: its width, its height and four bytes for each.
    fn draw(&self, i: usize, side: u32) -> Option<(u32, u32, Vec<u8>)>;
}

#[cfg(target_os = "macos")]
impl Paper for PdfPreview {
    fn count(&self) -> usize {
        self.page_count()
    }

    fn draw(&self, i: usize, side: u32) -> Option<(u32, u32, Vec<u8>)> {
        self.rasterize(i, side).ok().map(|p| (p.width, p.height, p.rgba))
    }
}

/// A drawing has no pixels of its own, so it is drawn as large as it is shown.
pub struct Drawing(pub Arc<[u8]>);

impl Paper for Drawing {
    fn count(&self) -> usize {
        1
    }

    fn draw(&self, _: usize, side: u32) -> Option<(u32, u32, Vec<u8>)> {
        rune::svg_rgba_with_options(&self.0, &rune::SvgRasterOptions::new(side)).ok()
    }
}

/// Opens a PDF with what the Mac has for it.
#[cfg(target_os = "macos")]
pub fn open(bytes: Arc<[u8]>) -> Result<Box<dyn Paper>, Not> {
    // The Mac doesn't say why it can't open one.
    let locked = bytes.windows(8).any(|w| w == b"/Encrypt");
    match PdfPreview::open(bytes) {
        Ok(p) => Ok(Box::new(p)),
        Err(PdfPreviewError::TooLarge) => Err(Not::Large),
        Err(_) if locked => Err(Not::Locked),
        Err(_) => Err(Not::Damaged),
    }
}

/// Opens a PDF where the system has nothing for it.
#[cfg(not(target_os = "macos"))]
pub fn open(bytes: Arc<[u8]>) -> Result<Box<dyn Paper>, Not> {
    use hayro::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
    // A file can come from anybody, and a broken one must never take the app with it.
    let read = std::panic::catch_unwind(move || Pdf::new(bytes.to_vec()));
    match read {
        Ok(Ok(p)) if !p.pages().is_empty() => Ok(Box::new(Printed(p))),
        Ok(Err(LoadPdfError::Decryption(DecryptionError::PasswordProtected))) => Err(Not::Locked),
        _ => Err(Not::Damaged),
    }
}

#[cfg(not(target_os = "macos"))]
struct Printed(hayro::hayro_syntax::Pdf);

#[cfg(not(target_os = "macos"))]
impl Paper for Printed {
    fn count(&self) -> usize {
        self.0.pages().len()
    }

    fn draw(&self, i: usize, side: u32) -> Option<(u32, u32, Vec<u8>)> {
        use hayro::{PixmapSettings, RenderCache, RenderSettings, render, vello_cpu::color::palette::css::WHITE};
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let page = self.0.pages().get(i)?;
            let (w, h) = page.render_dimensions();
            // The size is cut to whole pixels, and a hair under one would lose a row.
            let by = (side as f32 + 0.01) / w.max(h);
            if !by.is_finite() || w * by < 1.0 || h * by < 1.0 { return None }
            let size = PixmapSettings { x_scale: by, y_scale: by, bg_color: WHITE };
            let p = render(page, &RenderCache::new(), &Default::default(), &RenderSettings::default(), &size);
            Some((p.width().into(), p.height().into(), p.data_as_u8_slice().to_vec()))
        })).ok()?
    }
}

type Page = (u32, u32, Vec<u8>);

struct Have {
    i: usize,
    side: u32,
    turn: u64,
    /// `None` when it could not be drawn.
    pixels: Option<Pixels>,
    bytes: usize,
}

pub struct Pages {
    pub count: usize,
    /// Height over width of each, as far as it is known. The others are taken to be like the first.
    shapes: RefCell<Vec<f32>>,
    /// Goes up when a shape turns out to be another.
    pub version: Cell<u64>,
    have: RefCell<Vec<Have>>,
    asked: RefCell<HashSet<(usize, u32)>>,
    ask: Sender<(usize, u32)>,
    came: Receiver<(usize, u32, Answer)>,
    turn: Cell<u64>,
}

enum Answer {
    Drawn(Option<Page>),
    /// Others were wanted more.
    Later,
}

const KEEP: usize = 220 << 20;
const SIDES: [u32; 5] = [800, 1200, 1800, 2700, 4000];

impl Pages {
    pub fn new(paper: Box<dyn Paper>, wake: Option<Waker>) -> Pages {
        let (ask, asked) = channel::<(usize, u32)>();
        let (tell, came) = channel();
        let count = paper.count();
        // Pages can hold things within things within things.
        let _ = std::thread::Builder::new().stack_size(16 << 20).spawn(move || {
            let mut all: Vec<(usize, u32)> = Vec::new();
            loop {
                if all.is_empty() {
                    let Ok(x) = asked.recv() else { return };
                    all.push(x);
                }
                all.extend(asked.try_iter());
                // Somebody who scrolls past forty pages doesn't wait for the first of them.
                let old = all.len().saturating_sub(8);
                for (i, side) in all.drain(..old) { let _ = tell.send((i, side, Answer::Later)); }
                let Some((i, side)) = all.pop() else { continue };
                if tell.send((i, side, Answer::Drawn(paper.draw(i, side)))).is_err() {
                    return;
                }
                if let Some(w) = &wake { w() }
            }
        });
        Pages { count, shapes: RefCell::new(vec![0.0; count]), version: Cell::new(0), have: RefCell::default(), asked: RefCell::default(), ask, came, turn: Cell::new(0) }
    }

    /// Takes what was drawn. True when there is something new to see.
    pub fn poll(&self) -> bool {
        let mut new = false;
        for (i, side, a) in self.came.try_iter() {
            self.asked.borrow_mut().remove(&(i, side));
            new = true;
            let Answer::Drawn(p) = a else { continue };
            let mut shapes = self.shapes.borrow_mut();
            if let Some((w, h, _)) = &p {
                let is = *h as f32 / (*w).max(1) as f32;
                if (shapes[i] - is).abs() > 0.002 {
                    shapes[i] = is;
                    self.version.set(self.version.get() + 1);
                }
            }
            let bytes = p.as_ref().map_or(0, |p| p.2.len());
            self.have.borrow_mut().push(Have { i, side, turn: self.turn.get(), pixels: p.map(|(w, h, b)| Pixels::from_rgba(w, h, b)), bytes });
        }
        new
    }

    /// Before each view.
    pub fn turn(&self) {
        let now = self.turn.get() + 1;
        self.turn.set(now);
        let mut have = self.have.borrow_mut();
        have.sort_by_key(|h| std::cmp::Reverse(h.turn));
        let mut total = 0;
        have.retain(|h| {
            total += h.bytes;
            total <= KEEP || h.turn + 2 >= now
        });
    }

    pub fn shape(&self, i: usize) -> f32 {
        let all = self.shapes.borrow();
        let of = |i: usize| all.get(i).copied().filter(|x| *x > 0.0);
        of(i).or_else(|| of(0)).unwrap_or(1.414)
    }

    /// Page `i` for a place whose longer side is so many points. Until it is drawn at that size, another size will do.
    /// `Err` when it can't be drawn at all.
    pub fn get(&self, i: usize, points: f32) -> Result<Option<Pixels>, ()> {
        let want = SIDES.into_iter().find(|s| *s as f32 >= points * 1.9).unwrap_or(SIDES[4]);
        let mut have = self.have.borrow_mut();
        let best = (0..have.len()).filter(|k| have[*k].i == i).min_by_key(|k| (have[*k].side != want, std::cmp::Reverse(have[*k].side)));
        if best.is_none_or(|k| have[k].side != want && have[k].pixels.is_some()) && self.asked.borrow_mut().insert((i, want)) {
            let _ = self.ask.send((i, want));
        }
        let Some(k) = best else { return Ok(None) };
        have[k].turn = self.turn.get();
        have[k].pixels.clone().map(Some).ok_or(())
    }

    /// Nothing that was asked for is still being drawn.
    pub fn ready(&self) -> bool {
        self.asked.borrow().is_empty()
    }
}
