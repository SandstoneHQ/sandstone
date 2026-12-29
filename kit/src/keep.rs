//! Pieces that are the same as the last time. They aren't made again and don't travel again, so that a page with
//! hundreds of things is as quick as one with ten.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use crate::json::Json;
use crate::piece::Piece;

/// What the last drawing of one place was made of: each key with what it stood for, and the drawing it was last in.
#[derive(Default)]
struct Kept {
    place: String,
    all: HashMap<String, HashMap<String, (u64, u32)>>,
    drawing: u32,
    /// The room there is, and the day. When they change, everything is made again.
    base: u64,
}

thread_local! {
    static KEPT: RefCell<Kept> = RefCell::default();
}

/// Short and quick. It only has to tell apart what one plugin draws in one place.
struct Quick(u64);

impl Hasher for Quick {
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 29)
    }

    fn write(&mut self, b: &[u8]) {
        let mut parts = b.chunks_exact(8);
        for p in &mut parts { self.write_u64(u64::from_le_bytes(p.try_into().unwrap_or_default())) }
        let rest = parts.remainder();
        if !rest.is_empty() { self.write_u64(rest.iter().fold(rest.len() as u64, |n, b| n << 8 | u64::from(*b))) }
    }

    fn write_u8(&mut self, n: u8) {
        self.write_u64(u64::from(n));
    }

    fn write_u32(&mut self, n: u32) {
        self.write_u64(u64::from(n));
    }

    fn write_usize(&mut self, n: usize) {
        self.write_u64(n as u64);
    }

    fn write_u64(&mut self, n: u64) {
        self.0 = (self.0.rotate_left(23) ^ n).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
}

fn number(base: u64, of: &impl Hash) -> u64 {
    let mut h = Quick(base);
    of.hash(&mut h);
    h.finish()
}

/// Makes a piece only when `of` isn't what it was in the last drawing. `of` is everything the piece shows, and `key` is
/// a name of its own on the page. The room there is and the day count by themselves.
///
/// ```
/// # use sandstone::*;
/// # let notes: Vec<Note> = Vec::new();
/// column(notes.iter().map(|n| keep(&n.id, n, || row([text(&n.title)]).on(format!("open {}", n.id)))));
/// ```
///
/// Whatever is said about the piece is said inside, not after `keep(…)`.
pub fn keep(key: impl Into<String>, of: impl Hash, make: impl FnOnce() -> Piece) -> Piece {
    let key = key.into();
    let seen = KEPT.with_borrow_mut(|k| {
        let (now, stamp) = (k.drawing, number(k.base, &of));
        let here = k.all.entry(k.place.clone()).or_default();
        match here.get_mut(&key) {
            // Two of one name in one drawing: the second is made like any other.
            Some(x) if x.1 == now => None,
            Some(x) => {
                let same = x.0 == stamp;
                *x = (stamp, now);
                Some(same)
            }
            None => {
                here.insert(key.clone(), (stamp, now));
                Some(false)
            }
        }
    });
    let kept = Json::map().with("is", "kept").with("keep", key);
    match seen {
        None => make(),
        Some(true) => Piece(kept),
        Some(false) => Piece(kept.with("in", Json::List(vec![make().0]))),
    }
}

/// Before a drawing. With `again` nothing counts as known.
pub(crate) fn begins(place: &Json, day: &Json, again: bool) {
    KEPT.with_borrow_mut(|k| {
        k.place = place.get("block").str().to_owned();
        k.drawing = k.drawing.wrapping_add(1);
        k.base = number(0, &((place.get("width").num() as f32).to_bits(), (place.get("height").num() as f32).to_bits(), place.get("phone").is(), day.str()));
        if again { k.all.remove(&k.place); }
    });
}

/// After it: what wasn't in it is forgotten, here and in Sandstone.
pub(crate) fn ends() {
    KEPT.with_borrow_mut(|k| {
        let now = k.drawing;
        if let Some(here) = k.all.get_mut(&k.place) { here.retain(|_, x| x.1 == now) }
    });
}
