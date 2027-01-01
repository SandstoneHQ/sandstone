//! Pictures in a note: adding them, showing them, and what can be done with one.
//!
//! A picture is a block. Its words are the caption, and its kind says which file it shows and how
//! large that is, so a page never jumps while its pictures are still being read. The files are in
//! the store. Rune reads, shrinks and forgets them on threads of its own.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use rune::{
    ClipboardContent, ClipboardImage, Color, Cursor, El, FileDialogOptions, Image, ImageCache, ImageLimits, Key, KeyEvent, SurfaceFit, Tx,
    col, el, icon, probe_raster, row, text,
};

use crate::app::App;
use crate::doc::{Block, Data, Kind, new_id};
use crate::library::Undo;
use crate::store::{MISSING, MOST_KEPT, MOST_SENT, MOST_WORDS, Write};
use crate::theme::{self, Theme};
use crate::{carry, clip, editor, files, icons, list, menu, ui, vim};

/// How much of the page a picture takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Width {
    #[default]
    Page,
    Wide,
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Pic {
    /// The file in the store.
    pub file: u64,
    /// In pixels, the right way up.
    pub w: u32,
    pub h: u32,
    pub width: Width,
}

/// The width of "Add a caption".
const HINT_W: f32 = 82.0;
pub(crate) const ENDS: [&str; 10] = ["png", "jpg", "jpeg", "gif", "webp", "bmp", "heic", "heif", "avif", "ico"];

pub fn key(block: u64) -> String {
    format!("pic{block:x}")
}

// Adding.

fn limits() -> ImageLimits {
    ImageLimits::new()
}

/// The block that shows a picture, and what to write for it. Or the bytes back, when it isn't one we can show.
pub fn block(bytes: Vec<u8>) -> Result<(Data, Write), Vec<u8>> {
    // One that is too large for the server is a file, which says so.
    if bytes.len() as u64 > MOST_SENT {
        return Err(bytes);
    }
    let Ok(info) = probe_raster(&bytes, limits()) else { return Err(bytes) };
    let [w, h] = info.upright_size.unwrap_or(info.encoded_size);
    let file = new_id();
    Ok((Data::new(Kind::Picture(Pic { file, w, h, width: Width::Page }), ""), Write::File(file, bytes.into())))
}

fn keep(s: &App, bytes: Vec<u8>) -> Result<Data, Vec<u8>> {
    let (d, w) = block(bytes)?;
    s.saver.write(w);
    Ok(d)
}

/// Puts files into the open note, where the caret is.
pub fn add_files(s: &mut App, paths: &[PathBuf], tx: &mut Tx) {
    let mut new = Vec::new();
    let mut wrong: Option<String> = None;
    for p in paths {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let made = match std::fs::metadata(p) {
            Ok(m) if m.len() > MOST_KEPT => Err(format!("\u{201c}{name}\u{201d} is larger than {MOST_WORDS}")),
            Ok(m) if m.is_file() => std::fs::read(p).map_err(|_| format!("\u{201c}{name}\u{201d} could not be read"))
                .map(|b| keep(s, b).unwrap_or_else(|b| files::keep(s, &name, b))),
            Ok(_) => Err(format!("\u{201c}{name}\u{201d} is a folder")),
            Err(_) => Err(format!("\u{201c}{name}\u{201d} could not be read")),
        };
        match made {
            Ok(d) => new.push(d),
            Err(e) => wrong = Some(e),
        }
    }
    insert(s, new, tx);
    if let Some(e) = wrong {
        s.say(e, None, tx);
    }
}

pub fn add_png(s: &mut App, png: &[u8], tx: &mut Tx) {
    match keep(s, png.to_vec()) {
        Ok(d) => insert(s, vec![d], tx),
        Err(_) => s.say("That picture could not be read", None, tx),
    }
}

fn insert(s: &mut App, new: Vec<Data>, tx: &mut Tx) {
    if new.is_empty() || s.open.is_none() {
        return;
    }
    // After the picked picture, at the caret, or at the end.
    if let Some(i) = s.picked.take().and_then(|id| s.doc.find(id)) {
        let id = s.doc.blocks()[i].id;
        s.doc.add_line_after(id, tx.clock());
    } else if s.doc.selection().is_none() {
        let last = &s.doc.blocks()[s.doc.len() - 1];
        let (id, at) = (last.id, last.edit.text.len());
        s.doc.caret(id, at);
    }
    s.doc.paste(new, tx.clock());
    editor::after(s, None, tx);
}

/// Asks for files. The ones chosen go where the caret is.
pub fn choose(pictures: bool, tx: &mut Tx) {
    chosen(pictures, tx, |s, paths, tx| add_files(s, &paths, tx));
}

/// Asks for pictures, for somewhere else than the open note.
pub fn ask(tx: &mut Tx, then: impl FnOnce(&mut App, Vec<PathBuf>, &mut Tx) + Send + 'static) {
    chosen(true, tx, then);
}

fn chosen(pictures: bool, tx: &mut Tx, then: impl FnOnce(&mut App, Vec<PathBuf>, &mut Tx) + Send + 'static) {
    let options = FileDialogOptions {
        title: if pictures { "Add a picture" } else { "Add a file" }.into(),
        filters: if pictures { vec![("Pictures".into(), ENDS.iter().map(|e| (*e).to_owned()).collect())] } else { Vec::new() },
        ..FileDialogOptions::default()
    };
    tx.open_files(options, |s: &mut App, answer, tx| match answer {
        Ok(Some(paths)) => then(s, paths, tx),
        Ok(None) => {}
        Err(_) => s.say("The window for choosing files did not open", None, tx),
    });
}

/// Finds the line under files that are being dragged over the page.
pub fn aim(x: f32, y: f32, tx: &mut Tx) {
    tx.text_at_in("page", x, y, true, |s: &mut App, hit, tx| {
        let id = hit.and_then(|h| h.key().and_then(|k| u64::from_str_radix(k.strip_prefix('f')?, 16).ok()));
        let to = id.map(|id| (id, true));
        if to == s.dropping {
            tx.live_only();
        }
        s.dropping = to;
    });
}

/// Files dropped on the page go below that line.
pub fn dropped(s: &mut App, paths: &[PathBuf], tx: &mut Tx) {
    if s.reads() {
        s.dropping = None;
        return;
    }
    if let Some(b) = s.dropping.take().and_then(|(id, _)| s.doc.get(id)) {
        let (id, end) = (b.id, b.edit.text.len());
        s.picked = None;
        s.doc.caret(id, end);
    }
    add_files(s, paths, tx);
}

// Showing.

/// The width of the words on the page.
pub fn column(s: &App, t: Theme) -> f32 {
    (s.paper_w().min(t.page_w()) - 2.0 * t.pad()).max(80.0)
}

/// The width of the page's column, of a picture on it, and the picture's height.
fn sizes(s: &App, t: Theme, p: Pic) -> (f32, f32, f32) {
    let pane = s.paper_w();
    let column = column(s, t);
    // A small picture stays small: made larger it only shows its pixels.
    let own = p.w as f32;
    let w = match p.width {
        Width::Page => column.min(own),
        Width::Wide => (pane - 48.0).min(1080.0).max(column).min(own.max(column)),
        Width::Full => pane,
    };
    (column, w, (w * p.h as f32 / p.w.max(1) as f32).max(1.0))
}

pub fn height(s: &App, t: Theme, b: &Block, p: Pic) -> f32 {
    sizes(s, t, p).2 + if b.edit.text.is_empty() { 0.0 } else { 30.0 }
}

/// Pictures read lately. Rune forgets one as soon as nobody holds it, and reading it again for every scroll
/// up and down would show an empty box each time.
#[derive(Default)]
pub struct Kept {
    cache: Option<ImageCache>,
    have: RefCell<Vec<Have>>,
    turn: Cell<u64>,
}

struct Have {
    file: u64,
    step: u32,
    turn: u64,
    image: Image,
}

/// How much of them is kept beyond what is on screen.
const KEEP_BYTES: u64 = 160 << 20;

impl Kept {
    pub fn start(&mut self, wake: rune::Waker) {
        self.cache.get_or_insert_with(|| ImageCache::new(wake));
    }

    /// Before each view.
    pub fn turn(&self) {
        let now = self.turn.get() + 1;
        self.turn.set(now);
        let mut have = self.have.borrow_mut();
        have.sort_by_key(|h| std::cmp::Reverse(h.turn));
        let mut total = 0;
        have.retain(|h| {
            total += h.image.size().map_or(0, |[w, h]| u64::from(w) * u64::from(h) * 4);
            total <= KEEP_BYTES || h.turn + 2 >= now
        });
    }

    /// A file that wasn't here is now, so it is read again.
    pub fn came(&self, file: u64) {
        self.have.borrow_mut().retain(|h| h.file != file);
    }

    /// Everything the last view asked for is there, or never will be.
    pub fn ready(&self) -> bool {
        self.have.borrow().iter().all(|h| h.turn < self.turn.get() || h.image.is_ready() || h.image.error().is_some())
    }
}

/// The picture, small enough for `side` points. It is read when it is first asked for.
fn image(s: &App, file: u64, side: f32) -> Option<Image> {
    image_by(s, file, side, || s.saver.fetch(file))
}

/// The same, of bytes that need not be in the store.
pub fn image_by<F>(s: &App, file: u64, side: f32, fetch: impl FnOnce() -> F) -> Option<Image>
where
    F: FnOnce(usize) -> Result<Arc<[u8]>, rune::ImageError> + Send + 'static,
{
    let step = [64.0, 800.0, 1200.0, 1600.0, 2400.0].into_iter().find(|x| *x >= side).unwrap_or(3200.0);
    let (cache, turn) = (s.images.cache.as_ref()?, s.images.turn.get());
    let mut have = s.images.have.borrow_mut();
    let i = have.iter().position(|h| h.file == file && h.step == step as u32).unwrap_or_else(|| {
        let mut id = [0; 32];
        id[..8].copy_from_slice(&file.to_le_bytes());
        have.push(Have { file, step: step as u32, turn, image: cache.fetch_keyed_scaled(id, step, 2.0, fetch()) });
        have.len() - 1
    });
    have[i].turn = turn;
    let own = have[i].image.clone();
    if own.is_ready() || own.error().is_some() {
        return Some(own);
    }
    // Until it is there, another size of it will do.
    let other = have.iter_mut().filter(|h| h.file == file && h.image.is_ready()).max_by_key(|h| h.step);
    Some(other.map_or(own, |h| {
        h.turn = turn;
        h.image.clone()
    }))
}

/// The small picture beside a note in the list.
pub fn small(s: &App, t: Theme, file: u64) -> El {
    let (w, h) = if t.phone { (62.0, 45.0) } else { (56.0, 40.0) };
    let e = el().w(w).h(h).radius(4.0).fill(t.wash);
    match image(s, file, 64.0) {
        Some(i) if i.error().is_none() => dim(e.pixels_fit(i.pixels(), SurfaceFit::Fill), t, w, h, 4.0),
        _ => e,
    }
}

/// The picture filling a place of this size.
pub fn filling(s: &App, t: Theme, file: u64, w: f32, h: f32) -> El {
    let e = el().w(w).h(h).fill(t.wash);
    match image(s, file, w.max(h)) {
        Some(i) if i.error().is_none() => dim(e.pixels_fit(i.pixels(), SurfaceFit::Fill), t, w, h, 0.0),
        _ => e,
    }
}

/// On a canvas. One that isn't on this device yet says so, when there is room for it.
pub fn lying(s: &App, t: Theme, file: u64, w: f32, h: f32) -> El {
    let shown = image(s, file, w.max(h));
    let wrong = shown.as_ref().and_then(|i| i.error()).map(|e| if e.0 == MISSING { s.not_here(true) } else { "This picture could not be read" });
    let e = filling(s, t, file, w, h).radius(8.0);
    let e = if wrong.is_some() { e.fill(theme::solid(t.wash, t.paper)) } else { e };
    match wrong {
        Some(words) if w > 120.0 && h > 50.0 => e.center().px(10.0).child(text(words).font(theme::UI_SMALL).color(t.soft).wrap().align(rune::Align::Center)),
        _ => e,
    }
}

/// The same over the words of a card, with round corners above.
pub fn cover(s: &App, t: Theme, file: u64, w: f32, h: f32, r: f32) -> El {
    let e = el().w(w).h(h).corners([r, r, 0.0, 0.0]).fill(t.wash);
    match image(s, file, w.max(h)) {
        Some(i) if i.error().is_none() => {
            let e = e.pixels_fit(i.pixels(), SurfaceFit::Fill);
            if t.dark { e.child(el().absolute(0.0, 0.0).w(w).h(h).corners([r, r, 0.0, 0.0]).fill(Color::BLACK.alpha(0.08))) } else { e }
        }
        _ => e,
    }
}

/// Bright pictures are a little quieter on a dark page.
pub fn dim(e: El, t: Theme, w: f32, h: f32, r: f32) -> El {
    if t.dark { e.child(el().absolute(0.0, 0.0).w(w).h(h).radius(r).fill(Color::BLACK.alpha(0.08))) } else { e }
}

pub fn view(s: &App, t: Theme, i: usize, b: &Block, p: Pic, caption: El) -> El {
    let id = b.id;
    let (column, w, h) = sizes(s, t, p);
    let r = if p.width == Width::Full { 0.0 } else { 8.0 };
    let shown = image(s, p.file, w.max(h));
    let failed = shown.as_ref().and_then(|i| i.error()).map(|e| if e.0 == MISSING { s.not_here(true) } else { "This picture could not be read" });
    let mut pic = el().w(w).h(h).radius(r).fill(t.wash);
    if let Some(why) = failed {
        pic = pic.center().clip_x().child(row().gap(9.0).items_center().child(icon(&icons::PIC, 18.0).color(t.soft))
            .child(text(why).font(theme::UI).color(t.soft)));
    } else if let Some(i) = &shown {
        pic = dim(pic.pixels(i.pixels()), t, w, h, r);
    }
    if s.doc.covered(i).is_some() {
        pic = pic.child(el().absolute(0.0, 0.0).w(w).h(h).radius(r).fill(t.selection));
    }
    let on = s.picked == Some(id);
    let mut hold = el().key(key(id)).w(w).h(h).ml((column - w) / 2.0)
        .role("img").label(if b.edit.text.is_empty() { "Picture".to_owned() } else { b.edit.text.clone() })
        .child(pic);
    if s.web.is_none() {
        hold = hold.cursor(Cursor::Pointer).focusable(true).on_press(move |s: &mut App, tx: &mut Tx| pick(s, id, tx))
            .on_secondary_press(move |s: &mut App, _, tx| pick(s, id, tx))
            .on_key(move |s: &mut App, ev, tx| on_key(s, id, ev, tx));
    }
    if !s.reads() {
        hold = carry::source(t, hold, id);
    }
    if on && !s.reads() {
        let inside = p.width == Width::Full;
        let o = if inside { 0.0 } else { 4.0 };
        hold = hold.child(el().absolute(-o, -o).w(w + 2.0 * o).h(h + 2.0 * o).radius(if inside { 0.0 } else { r + 4.0 }).border(2.0, t.ink))
            .child(col().absolute(0.0, 0.0).w(w).h(h).items_center().child(bar(t, id, p.width, t.phone || w < 360.0).sticky_top(10.0).mt(10.0)));
    }
    // The hint is centred as words are, but with the caret before it and not in its middle.
    let hint = if b.edit.text.is_empty() { ((column - HINT_W) / 2.0).max(0.0) } else { 0.0 };
    let words = !b.edit.text.is_empty() || (s.doc.focus() == Some(id) && b.edit.focused);
    col().w_full().child(hold).children(words.then(|| el().w_full().pt(10.0).pl(hint).child(caption)))
}

fn bar(t: Theme, id: u64, width: Width, small: bool) -> El {
    let button = |key: &'static str, name: &'static str| el().key(key).h(t.tall(32.0)).px(if small { 6.0 } else { 12.0 }).radius(8.0).center().hover_fill(t.wash).press_fill(t.chosen)
        .role("button").label(name).focusable(true).focus_ring(2.0, 0.0, t.ink).preserve_focus_on_press(true)
        .child(text(name).font(theme::UI_ON).color(t.ink));
    menu::float(t).key("pic-bar").role("toolbar").label("Picture").cursor(Cursor::Default)
        // A press between the buttons stays here and doesn't reach the picture.
        .on_press(|_: &mut App, tx: &mut Tx| tx.live_only())
        .child(row().gap(4.0).items_center()
            .child(el().w(if small { 158.0 } else { 232.0 }).child(ui::seg(t, "Width", [
                ("pic-page", if small { "Page" } else { "Text width" }, width == Width::Page, |s, tx| set_width(s, Width::Page, tx)),
                ("pic-wide", "Wide", width == Width::Wide, |s, tx| set_width(s, Width::Wide, tx)),
                ("pic-full", "Full", width == Width::Full, |s, tx| set_width(s, Width::Full, tx)),
            ])))
            .child(button("pic-caption", "Caption").on_press(move |s: &mut App, tx: &mut Tx| caption(s, id, tx)))
            .child(list::tool("pic-remove", &icons::TRASH, "Remove picture", t).preserve_focus_on_press(true)
                .on_press(move |s: &mut App, tx: &mut Tx| remove(s, id, tx))))
}

// What can be done with one.

pub fn pick(s: &mut App, id: u64, tx: &mut Tx) {
    editor::let_go(s);
    s.link = None;
    s.doc.clear_range();
    s.doc.seal();
    s.picked = Some(id);
    tx.focus(key(id), false);
    tx.scroll_into_view(editor::row_key(id));
}

fn set_width(s: &mut App, width: Width, tx: &mut Tx) {
    let Some(b) = s.picked.and_then(|id| s.doc.get(id)) else { return };
    let (id, Kind::Picture(p)) = (b.id, b.kind) else { return };
    s.doc.set_picture(id, Pic { width, ..p }, tx.clock());
    s.changed(tx);
}

pub fn caption(s: &mut App, id: u64, tx: &mut Tx) {
    s.picked = None;
    let Some(end) = s.doc.get(id).map(|b| b.edit.text.len()) else { return };
    s.doc.caret(id, end);
    tx.focus_when_shown(editor::field_key(id), false);
    editor::after(s, None, tx);
}

fn remove(s: &mut App, id: u64, tx: &mut Tx) {
    s.picked = None;
    s.doc.remove(id, tx.clock());
    editor::after(s, None, tx);
    s.say("Picture removed", Some(Undo::Words), tx);
}

/// To the block above or below: the next picture is picked, anything else gets the caret.
fn step(s: &mut App, id: u64, down: bool, tx: &mut Tx) {
    let Some(i) = s.doc.find(id) else { return };
    // Its own caption comes first on the way down.
    let b = &s.doc.blocks()[i];
    if down && matches!(b.kind, Kind::Picture(_)) && !b.edit.text.is_empty() {
        return caption(s, id, tx);
    }
    let Some(j) = editor::neighbour(s, i, down) else {
        if down {
            s.picked = None;
            s.doc.add_line_after(id, tx.clock());
            editor::after(s, None, tx);
        }
        return;
    };
    let b = &s.doc.blocks()[j];
    let (to, end) = (b.id, b.edit.text.len());
    if b.kind.held() && (down || end == 0 || matches!(b.kind, Kind::File(_) | Kind::Dash | Kind::Plug)) {
        return pick(s, to, tx);
    }
    s.picked = None;
    s.doc.caret(to, if down { 0 } else { end });
    tx.focus(editor::field_key(to), false);
    tx.scroll_into_view(editor::row_key(to));
}

pub fn on_key(s: &mut App, id: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.picked != Some(id) {
        return false;
    }
    if let Some(c) = ev.edit_command() {
        match c {
            'c' => copy(s, id),
            'x' | 'v' | 'z' | 'y' if s.reads() => {}
            'x' => {
                copy(s, id);
                remove(s, id, tx);
            }
            'z' | 'y' => {
                // With nothing left to undo the picture stays picked, or nobody would have the keyboard.
                if if c == 'y' || ev.mods.shift { s.doc.redo() } else { s.doc.undo() } {
                    s.picked = None;
                    editor::after(s, None, tx);
                }
            }
            'v' => tx.read_clipboard(|s: &mut App, c, tx| editor::paste(s, c, false, tx)),
            _ => return false,
        }
        return true;
    }
    match ev.key {
        Key::Up | Key::Down if ev.mods.alt && ev.mods.shift => carry::nudge(s, id, ev.key == Key::Down, tx),
        Key::Up | Key::Left => step(s, id, false, tx),
        Key::Down | Key::Right => step(s, id, true, tx),
        Key::Text(ref c) if vim::on(s) && !ev.mods.cmd && !ev.mods.alt => match c.as_str() {
            "k" | "h" => step(s, id, false, tx),
            "j" | "l" => step(s, id, true, tx),
            "x" | "d" => remove(s, id, tx),
            "i" | "a" => {
                caption(s, id, tx);
                vim::write(s);
            }
            _ => {}
        },
        Key::Backspace | Key::Delete | Key::Enter if s.reads() => {}
        Key::Backspace | Key::Delete => remove(s, id, tx),
        Key::Enter => {
            s.picked = None;
            s.doc.add_line_after(id, tx.clock());
            editor::after(s, None, tx);
        }
        Key::Escape => {
            s.picked = None;
            editor::take_back(s, tx);
        }
        _ => return false,
    }
    true
}

/// Copies the picture itself for other apps, and its block for this one. Making the picture ready takes a
/// moment, so that happens on a thread of its own.
fn copy(s: &mut App, id: u64) {
    let Some(d) = s.doc.get(id).map(Block::data) else { return };
    let Kind::Picture(p) = d.kind else { return };
    let (tell, ready) = channel();
    let (fetch, wake) = (s.saver.fetch(p.file), s.saver.waker());
    std::thread::spawn(move || {
        let blocks = [d];
        let mut c = clip::content(&blocks);
        if let Ok(bytes) = fetch(usize::MAX) {
            let png = ClipboardImage::from_png(bytes.clone()).or_else(|| {
                let (w, h, rgba) = rune::raster_rgba_contain(&bytes, 4096, 4096, limits()).ok()?;
                ClipboardImage::from_rgba(w, h, &rgba)
            });
            if let Some(i) = png {
                c = c.with_image(i);
            }
        }
        let _ = tell.send(c);
        if let Some(w) = wake {
            w();
        }
    });
    s.copying = Some(ready);
}

pub fn copied(s: &mut App, tx: &mut Tx) -> bool {
    let Some(c) = s.copying.as_ref().and_then(|r: &Receiver<ClipboardContent>| r.try_recv().ok()) else { return false };
    s.copying = None;
    tx.copy_rich(c);
    s.say("Picture copied", None, tx);
    true
}
