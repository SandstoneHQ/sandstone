//! What tests do on a canvas: its page is made with the kit, so what it did has to be waited for.

use std::time::{Duration, Instant};

use rune::{Key, Mods};
use sandstone::app::App;
use sandstone::apps::Id;
use sandstone::apps::canvas::{Thing, What};
use sandstone::plug::{self, stage::Looks};

use super::{Page, SHIFT};

pub const PAGE: &str = "plug-canvas.sandstone-page:stage page page";

/// Something of the page that isn't on the canvas: a tool, a button, a field.
pub fn part(name: &str) -> String {
    format!("plug-canvas.sandstone-page:{name}")
}

pub fn field(name: &str) -> String {
    part(&format!("field:{name}"))
}

/// A thing on the canvas, by its id.
pub fn key(id: u64) -> String {
    part(&format!("stage page {:x}", plug::num(&format!("{id:x}"))))
}

pub fn until(p: &mut Page, what: &str, f: impl Fn(&App) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f(&p.rt.state) {
        assert!(Instant::now() < end, "waited too long until {what}");
        std::thread::sleep(Duration::from_millis(1));
        p.rt.invalidate();
        p.frames(1);
    }
    p.frames(2);
}

/// Until nothing is at work any more, and all of it is drawn and on the disk.
pub fn rest(p: &mut Page) {
    for _ in 0..2 {
        p.rt.invalidate();
        p.frames(2);
        until(p, "the page is done", |s| !s.plugs.busy());
        assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    }
    p.frames(2);
}

pub fn shows(p: &mut Page, id: u64) {
    p.rt.update(move |s, tx| {
        s.add_app(Id::Canvas);
        s.open_app(Id::Canvas, tx);
        s.show_canvas(id);
    });
    rest(p);
    assert_eq!(now(p), id);
}

pub fn looks(p: &Page) -> Looks {
    p.rt.state.stage_of_test().expect("a canvas on the screen")
}

pub fn now(p: &Page) -> u64 {
    looks(p).canvas.expect("a canvas")
}

pub fn name(p: &Page) -> &str {
    let id = now(p);
    p.rt.state.apps.canvas.all.iter().find(|c| c.id == id).map_or("", |c| c.name.as_str())
}

/// What is on it, on the disk.
pub fn things(p: &Page) -> Vec<Thing> {
    p.rt.state.saver.hand().things(now(p)).unwrap()
}

pub fn what(p: &Page, id: u64) -> What {
    things(p).into_iter().find(|t| t.id == id).unwrap_or_else(|| panic!("no thing {id}")).what
}

pub fn sel(p: &Page) -> Vec<u64> {
    looks(p).sel
}

pub fn place(p: &Page, id: u64) -> [f32; 4] {
    looks(p).rects[&id]
}

pub fn on_screen(p: &Page, key: &str) -> bool {
    p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

pub fn rect(p: &Page, key: &str) -> [f32; 4] {
    p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("{key} is not on screen")).rect
}

/// Where a point of the canvas is in the window.
pub fn at(p: &Page, q: [f32; 2]) -> (f32, f32) {
    let (r, c) = (rect(p, PAGE), looks(p).cam.over(q));
    (r[0] + c[0], r[1] + c[1])
}

/// Where a side or a corner of a thing is in the window: -1 for the left or the top, 1 for the right or the bottom.
pub fn side(p: &Page, id: u64, s: [i8; 2]) -> (f32, f32) {
    at(p, sandstone::apps::canvas::hand::side_at(place(p, id), s))
}

/// The dot that arrows are pulled from, beside the middle of this side.
pub fn dot(p: &Page, id: u64, s: [i8; 2]) -> (f32, f32) {
    let q = side(p, id, s);
    (q.0 + 20.0 * f32::from(s[0]), q.1 + 20.0 * f32::from(s[1]))
}

/// The middle of a thing, or of an arrow.
pub fn mid(p: &Page, id: u64) -> (f32, f32) {
    let l = looks(p);
    at(p, l.rects.get(&id).map_or_else(|| l.ways[&id].1, |r| [r[0] + r[2] / 2.0, r[1] + r[3] / 2.0]))
}

/// A press, long enough after the last one not to be the second of two.
pub fn tap(p: &mut Page, q: (f32, f32)) {
    p.wait(0.8);
    again(p, q);
}

pub fn again(p: &mut Page, (x, y): (f32, f32)) {
    p.rt.pointer_move(x, y);
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    rest(p);
}

pub fn drag(p: &mut Page, a: (f32, f32), b: (f32, f32)) {
    p.wait(0.8);
    p.rt.pointer_move(a.0, a.1);
    p.rt.pointer_down(a.0, a.1);
    for i in 1..=10 {
        let k = i as f32 / 10.0;
        p.rt.pointer_move(a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k);
        p.frames(1);
    }
    p.rt.pointer_up(b.0, b.1);
    rest(p);
}

/// Holds these keys down until the next call.
pub fn hold(p: &mut Page, mods: Mods) {
    p.rt.physical_input(rune::PhysicalInput::Modifiers(mods));
}

/// Presses these, and nothing else is chosen.
pub fn select(p: &mut Page, ids: &[u64]) {
    p.key(Key::Escape);
    rest(p);
    if !sel(p).is_empty() { p.key(Key::Escape); rest(p) }
    for (i, id) in ids.iter().enumerate() {
        if i > 0 { hold(p, SHIFT) }
        // An area is pressed at its name, as something may lie on its middle.
        let q = match what(p, *id) { What::Area { .. } => { let r = place(p, *id); at(p, [r[0] + 40.0, r[1] + 22.0]) } _ => mid(p, *id) };
        tap(p, q);
        hold(p, Mods::NONE);
    }
    assert_eq!(sel(p), ids);
}

pub fn press(p: &mut Page, name: &str) {
    p.click(&part(name));
    rest(p);
}

pub fn arrows(p: &Page) -> Vec<(u64, u64)> {
    things(p).iter().filter_map(|t| if let What::Arrow { from, to, .. } = t.what { Some((from, to)) } else { None }).collect()
}
