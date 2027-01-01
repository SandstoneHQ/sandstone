//! Canvas: shapes, cards, notes and areas on a page without edges, joined by arrows that find their own way. A canvas
//! belongs to a space, and can be in a folder of it. It can be written as lines of text and read back from them (`words`).

pub mod hand;
pub mod open;
pub mod place;
pub mod route;
mod shapes;
pub(crate) mod thing;
pub mod view;
pub mod words;

use std::collections::HashMap;
use std::sync::LazyLock;

use rune::{Icon, Tx};

use self::route::{Rect, Route};
use super::Id;
use crate::app::App;
use crate::library::Undo;
use crate::spaces;
use crate::store::Write;
use crate::walk::Way;

/// The same file that the kit has.
#[path = "../../../kit/src/tall.rs"]
mod tall;

pub use tall::{wide, words_tall};
pub use thing::{Canvas, Hue, P, Thing, What, file_of};

/// Something that can be put on a canvas: an icon, or the logo of a product.
pub struct Shape {
    pub key: &'static str,
    pub name: &'static str,
    /// Other words somebody may look for.
    pub also: &'static str,
    /// Of a logo. Without one it has the colour of text.
    pub color: Option<[u8; 3]>,
    pub icon: Icon,
}

pub use shapes::GROUPS;

pub fn all_shapes() -> impl Iterator<Item = &'static Shape> {
    GROUPS.iter().flat_map(|g| g.1)
}

/// Thousands of icons and logos besides our own, made by `tools/icons.py`. They are read the first time somebody looks for
/// one or has one on a canvas, and stay from then on.
static MORE: LazyLock<(Vec<(&'static str, Shape)>, HashMap<&'static str, usize>)> = LazyLock::new(|| {
    let all: Vec<(&str, Shape)> = include_str!("../../../assets/icons.txt").lines().filter_map(|l| {
        let mut p = l.split('\t');
        let (group, key, name, also, color, drawn) = (p.next()?, p.next()?, p.next()?, p.next()?, p.next()?, p.next()?);
        let color = u32::from_str_radix(color, 16).ok().map(|c| [(c >> 16) as u8, (c >> 8) as u8, c as u8]);
        let g = if group == LOGOS { r#"<g fill="currentColor">"# } else { r#"<g fill="none" stroke="currentColor" stroke-width="1.65" stroke-linecap="round" stroke-linejoin="round">"# };
        Some((group, Shape { key, name, also, color, icon: Icon { name: key, view: 24.0, body: Box::leak(format!("{g}{drawn}</g>").into_boxed_str()) } }))
    }).collect();
    let by = all.iter().enumerate().map(|(i, s)| (s.1.key, i)).collect();
    (all, by)
});

const LOGOS: &str = "Logos";
/// What our own shapes are called together, which are first in the list.
const OWN: &str = "Systems";

/// The names of the groups that shapes and icons are in.
pub fn groups() -> Vec<&'static str> {
    let mut all = vec![OWN, LOGOS];
    for (g, _) in &MORE.0 { if !all.contains(g) { all.push(g) } }
    all
}

/// A plain box for one that this version doesn't have.
pub fn shape(key: &str) -> &'static Shape {
    all_shapes().find(|s| s.key == key).or_else(|| MORE.1.get(key).map(|i| &MORE.0[*i].1)).or_else(|| all_shapes().find(|s| s.key == "service")).unwrap_or(&GROUPS[0].1[0])
}

/// Shapes for what somebody types, the likeliest first: our own before others that fit as well, and words from their
/// beginning. `group` can be one of [`groups`]. Without words and a group they are our own.
pub fn find_shapes(words: &str, group: &str) -> Vec<&'static Shape> {
    let w = words.trim().to_lowercase();
    let begins = |s: &str| s.split([' ', '-']).any(|x| x.starts_with(&w));
    let rank = |s: &Shape| {
        let name = s.name.to_lowercase();
        if name == w { Some(0) } else if name.starts_with(&w) { Some(1) } else if begins(&name) { Some(2) } else if begins(s.also) || s.also.contains(&w) && w.contains(' ') { Some(3) } else if w.len() > 2 && (name.contains(&w) || s.key.contains(&w)) { Some(4) } else { None }
    };
    let own = GROUPS.iter().flat_map(|g| g.1.iter().map(|s| (if g.0 == LOGOS { LOGOS } else { OWN }, s)));
    let more = MORE.0.iter().filter(|_| !w.is_empty() || !group.is_empty()).map(|(g, s)| (*g, s));
    let mut all: Vec<(u8, &Shape)> = own.chain(more).filter(|(g, _)| group.is_empty() || *g == group).filter_map(|(_, s)| Some((rank(s)?, s))).collect();
    all.sort_by_key(|x| x.0);
    all.into_iter().map(|x| x.1).collect()
}

/// Where the page is under the window, and how large it is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cam {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Cam {
    /// A point of the window on the canvas.
    pub fn under(&self, p: P) -> P {
        [(p[0] - self.x) / self.z, (p[1] - self.y) / self.z]
    }

    /// A point of the canvas in the window.
    pub fn over(&self, p: P) -> P {
        [p[0] * self.z + self.x, p[1] * self.z + self.y]
    }

    /// Larger by `k` around a point of the window.
    pub fn zoomed(&self, k: f32, at: P) -> Cam {
        let z = (self.z * k).clamp(LEAST, MOST);
        Cam { x: at[0] - (at[0] - self.x) * z / self.z, y: at[1] - (at[1] - self.y) * z / self.z, z }
    }
}

pub const LEAST: f32 = 0.2;
pub const MOST: f32 = 2.5;

/// A canvas that is only looked at.
pub struct Shown {
    pub things: Vec<Thing>,
    pub rects: HashMap<u64, Rect>,
    pub routes: Vec<Route>,
}

impl Shown {
    pub fn new(s: &App, things: Vec<Thing>) -> Shown {
        let rects = places(s, &things);
        let routes = route::routes(&things, |t| rects.get(&t.id).copied());
        Shown { things, rects, routes }
    }
}

/// What a drawing as text looks like, and the picture of the app.
pub const EXAMPLE: &str = "Phone app -> API\n\n[Our servers]\nAPI -> Worker -> PostgreSQL: saves\nAPI -> Redis\nWorker --> Email: once a day";

/// How large the icon of a shape is in a box of this size.
pub fn sign_size(w: f32, h: f32) -> f32 {
    (h * 0.44).min(w * 0.26).clamp(20.0, 120.0).round()
}

/// How many lines of its name have room.
fn name_lines(h: f32, more: bool) -> usize {
    (((h - if more { 36.0 } else { 16.0 }) / 21.0) as usize).clamp(1, 12)
}

/// The part at the bottom that the tools are over.
const TOOLS: f32 = 76.0;

#[derive(Default)]
pub struct Canvases {
    pub all: Vec<Canvas>,
    /// Canvases that notes show, as they are on the disk. `None` while one is being read.
    pub(crate) shown: HashMap<u64, Option<Shown>>,
    /// How often something on any canvas changed, for the pages that show them.
    pub(crate) changes: u64,
    /// This thing on this canvas is shown as soon as it is there.
    pub(crate) jump: Option<(u64, u64)>,
}

impl Canvases {
    /// A canvas that a note shows, once it was read.
    pub fn seen(&self, id: u64) -> Option<&Shown> {
        self.shown.get(&id)?.as_ref()
    }

    pub fn unread(&self, id: u64) -> bool {
        !self.shown.contains_key(&id)
    }
}

/// Everything in the window, no larger than it is.
pub fn fit(rects: &HashMap<u64, Rect>, room: P) -> Cam {
    let Some(b) = around(rects.values().copied()) else { return Cam { x: 0.0, y: 0.0, z: 1.0 } };
    let pad = if room[0] < 560.0 { 16.0 } else { 32.0 };
    let (w, h) = (room[0], room[1] - TOOLS);
    let z = ((w - pad * 2.0) / b[2]).min((h - pad * 2.0) / b[3]).clamp(LEAST, 1.0);
    Cam { x: ((w - b[2] * z) / 2.0 - b[0] * z).round(), y: ((h - b[3] * z) / 2.0 - b[1] * z).round(), z }
}

/// The smallest place that has all of them in it.
pub fn around(all: impl Iterator<Item = Rect>) -> Option<Rect> {
    all.fold(None, |b: Option<Rect>, r| Some(b.map_or(r, |b| {
        let (x, y) = (b[0].min(r[0]), b[1].min(r[1]));
        [x, y, (b[0] + b[2]).max(r[0] + r[2]) - x, (b[1] + b[3]).max(r[1] + r[3]) - y]
    })))
}

/// Where things are, without the notes that are gone.
pub fn places(s: &App, things: &[Thing]) -> HashMap<u64, Rect> {
    let mut notes: HashMap<u64, bool> = things.iter().filter_map(|t| if let What::Note { note, .. } = t.what { Some((note, false)) } else { None }).collect();
    if !notes.is_empty() {
        notes = s.notes.iter().filter(|h| notes.contains_key(&h.id)).map(|h| (h.id, h.picture.is_some())).collect();
    }
    things.iter().filter(|t| if let What::Note { note, .. } = t.what { notes.contains_key(&note) } else { true }).filter_map(|t| {
        let (p, z) = (t.at()?, t.size(&|n| notes.get(&n) == Some(&true)));
        Some((t.id, [p[0], p[1], z[0], z[1]]))
    }).collect()
}

// Which canvas is open.

/// A canvas, and the space and the folder it was in.
pub type Was = (u64, spaces::Id, Option<u64>);

impl App {
    pub fn canvases_in(&self, space: spaces::Id) -> impl Iterator<Item = &Canvas> {
        self.apps.canvas.all.iter().filter(move |c| c.space == space)
    }

    /// The page of Canvas shows this one, now or when it is opened.
    pub fn show_canvas(&mut self, id: u64) {
        if let Some(p) = crate::plug::of_app(Id::Canvas) { crate::plug::tell(self, p, None, "show", &[("what", &format!("{id:x}"))], 0.0) }
    }

    pub fn rename_canvas(&mut self, id: u64, name: &str) {
        if !self.may_draw(id) {
            return self.refuse();
        }
        if let Some(c) = self.apps.canvas.all.iter_mut().find(|c| c.id == id) {
            c.name = name.into();
            self.saver.write(Write::Canvas(c.clone()));
            touched(self);
            self.relist();
        }
    }

    /// Goes with everything on it. The message about it brings it back.
    pub(crate) fn take_canvas(&mut self, id: u64, things: Vec<Thing>, tx: &mut Tx) {
        let Some(at) = self.apps.canvas.all.iter().position(|c| c.id == id) else { return };
        let canvas = self.apps.canvas.all.remove(at);
        self.apps.canvas.shown.remove(&id);
        touched(self);
        self.saver.write(Write::DropCanvas(id));
        self.relist();
        self.say(format!("{} removed", canvas.name), Some(Undo::Canvas(canvas, things)), tx);
    }

    pub(crate) fn restore_canvas(&mut self, c: Canvas, things: Vec<Thing>) {
        let id = c.id;
        self.put_canvas(c, things);
        self.show_canvas(id);
    }

    /// One that was removed is there again.
    pub(crate) fn put_canvas(&mut self, c: Canvas, things: Vec<Thing>) {
        let id = c.id;
        touched(self);
        self.saver.write(Write::Canvas(c.clone()));
        self.saver.write(Write::Things { canvas: id, put: things, gone: Vec::new() });
        self.apps.canvas.shown.remove(&id);
        self.apps.canvas.all.retain(|x| x.id != id);
        self.apps.canvas.all.push(c);
        self.apps.canvas.all.sort_by(|a, b| a.pos.total_cmp(&b.pos).then(a.id.cmp(&b.id)));
        self.relist();
    }

    /// Everything in one space goes to another. Gives the canvases that did.
    pub(crate) fn move_canvases(&mut self, which: impl Fn(&Canvas) -> bool, to: spaces::Id) -> Vec<u64> {
        touched(self);
        let own: std::collections::HashSet<u64> = self.folders.iter().filter(|f| f.space == to).map(|f| f.id).collect();
        let all: Vec<Canvas> = self.apps.canvas.all.iter_mut().filter(|c| which(c)).map(|c| {
            c.space = to;
            // A folder that stays where it is can't have it any more.
            c.folder.take_if(|f| !own.contains(f));
            c.clone()
        }).collect();
        all.into_iter().map(|c| {
            let id = c.id;
            self.saver.write(Write::Canvas(c));
            id
        }).collect()
    }
}

/// What is on a canvas that a note shows, read from the disk.
pub fn came(s: &mut App, canvas: u64, things: Vec<Thing>) -> bool {
    if !matches!(s.apps.canvas.shown.get(&canvas), Some(None)) { return false }
    let shown = Shown::new(s, things);
    s.apps.canvas.shown.insert(canvas, Some(shown));
    true
}

/// Opens a canvas, with this thing chosen and in sight.
pub(crate) fn go(s: &mut App, canvas: u64, thing: Option<u64>, tx: &mut Tx) {
    // From one canvas to another is a step too.
    if s.drawing().map(|d| d.0) != Some(canvas) { crate::way::leave(s, true, tx) }
    if let Some(space) = s.apps.canvas.all.iter().find(|c| c.id == canvas).map(|c| c.space) {
        s.reach(space);
    }
    crate::way::as_one(s, |s| s.visit(super::Page::One(Id::Canvas), tx));
    s.apps.canvas.jump = thing.map(|t| (canvas, t));
    s.show_canvas(canvas);
    tx.request_poll();
}

/// New things under what is there, as they lie on a canvas that may not be open.
pub fn below(s: &App, there: &[Thing], mut new: Vec<Thing>) -> Vec<Thing> {
    let shown = Shown::new(s, there.to_vec());
    let low = shown.rects.values().map(|r| r[1] + r[3]).fold(f32::NEG_INFINITY, f32::max);
    let mut top = there.iter().map(|t| t.pos).fold(0.0, f64::max) + 1.0;
    for t in &mut new {
        if low.is_finite() {
            t.shift([0.0, (low + 20.0).round()]);
        }
        (t.pos, top) = (top, top + 1.0);
    }
    new
}

/// The canvas is gone, because somebody removed it elsewhere.
pub(crate) fn lost(s: &mut App, canvas: u64) {
    s.apps.canvas.all.retain(|c| c.id != canvas);
    s.apps.canvas.shown.remove(&canvas);
}

/// What an agent or a plugin put on a canvas, changed or took off.
pub(crate) fn from_agent(s: &mut App, canvas: u64, was: &[Thing], now: &[Thing]) {
    if s.apps.canvas.all.iter().all(|c| c.id != canvas) {
        return;
    }
    let gone: Vec<u64> = was.iter().map(|t| t.id).filter(|id| now.iter().all(|t| t.id != *id)).collect();
    s.saver.write(Write::Things { canvas, put: now.to_vec(), gone });
    s.apps.canvas.shown.remove(&canvas);
    touched(s);
}

/// Whatever shows canvases looks again.
pub(crate) fn touched(s: &mut App) {
    s.apps.canvas.changes += 1;
    s.plugs.changed();
}

/// A canvas that an agent made goes when that is undone, unless somebody drew on it since.
pub(crate) fn drop_if_empty(s: &mut App, canvas: u64) {
    if s.saver.hand().things(canvas).is_ok_and(|t| t.is_empty()) {
        lost(s, canvas);
        s.saver.write(Write::DropCanvas(canvas));
        touched(s);
    }
}

/// Reads the canvases that the open note shows.
pub fn ask(s: &mut App) {
    for id in super::inset::wanted(s) {
        s.apps.canvas.shown.insert(id, None);
        s.saver.things(id);
    }
}

pub(crate) fn dir(way: Way) -> P {
    match way { Way::Left => [-1.0, 0.0], Way::Right => [1.0, 0.0], Way::Up => [0.0, -1.0], Way::Down => [0.0, 1.0] }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_logo_is_seen_in_every_theme() {
        for p in crate::themes::all() {
            let t = crate::theme::Theme::new(p, Default::default());
            for s in all_shapes().chain(MORE.0.iter().map(|x| &x.1)) {
                let (a, b) = (view::sign_color(s.color, t).luminance(), t.lift.luminance());
                assert!((a.max(b) + 0.05) / (a.min(b) + 0.05) >= 1.79, "{} in {}", s.key, p.id);
            }
        }
    }

    #[test]
    fn thousands_of_icons_are_found_by_what_people_call_them() {
        assert!(MORE.0.len() > 2500 && MORE.0.len() == MORE.1.len(), "every key is there once: {} {}", MORE.0.len(), MORE.1.len());
        assert!(MORE.0.iter().all(|(_, s)| !s.name.is_empty() && all_shapes().all(|o| o.key != s.key)));
        let first = |w: &str| find_shapes(w, "").first().map_or("", |s| s.key);
        // Our own first, and what begins with the words before what only has them inside.
        assert_eq!((first("database"), first("notion"), first("rocket"), first("bun")), ("database", "logo-notion", "icon-rocket", "bun"));
        for w in ["car", "coffee", "heart", "house", "calendar", "arrow", "hospital", "dog", "tree", "money", "star"] { assert!(find_shapes(w, "").len() > 1, "{w}"); }
        assert!(find_shapes("car", "").iter().all(|s| s.name != "Scarf"));
        for g in groups() { assert!(find_shapes("", g).len() > 40, "{g}"); }
        assert_eq!(find_shapes("", "").len(), all_shapes().count());
        assert_eq!((shape("icon-rocket").name, shape("nobody knows it").key), ("Rocket", "service"));
    }
}
