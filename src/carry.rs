//! Moving parts of a note: by the handle in the margin, or with Alt Shift Up and Down.

use std::ops::Range;

use rune::{Cursor, El, Tx, el, icon};

use crate::app::App;
use crate::doc::{Block, Doc, Kind, Pos, Sel};
use crate::pictures::{Pic, Width};
use crate::theme::Theme;
use crate::drag::{self, What};
use crate::{editor, icons, pictures};

/// A part of the note on its way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Carry {
    pub id: u64,
    /// It would go before the block that is there now.
    pub to: Option<usize>,
}

impl Doc {
    fn level(&self, i: usize) -> Option<u8> {
        self.blocks().get(i)?.kind.level()
    }

    /// Block `i` with what belongs to it: the whole table, or the items under an item.
    fn unit(&self, i: usize) -> Range<usize> {
        if let Some(t) = self.table(i) {
            return t.at..t.end();
        }
        let mut end = i + 1;
        if let Some(l) = self.level(i) {
            while self.level(end).is_some_and(|n| n > l) {
                end += 1;
            }
        }
        i..end
    }

    /// What moves when block `i` does: everything selected, when it is among that.
    pub fn moving(&self, i: usize) -> Range<usize> {
        let picked = self.range().and_then(|r| self.ordered(r)).map(|(a, b)| a.0..b.0 + 1).filter(|r| r.contains(&i));
        let Some(r) = picked else { return self.unit(i) };
        // The title stays, and a table goes as a whole.
        let from = r.start.max(1);
        let from = self.table(from).map_or(from, |t| t.at);
        from..self.unit(r.end - 1).end.max(from)
    }

    /// Moves blocks to before the one at `to`. False when that changes nothing.
    pub fn carry(&mut self, r: Range<usize>, to: usize, now: f64) -> bool {
        let to = to.clamp(1, self.len());
        // Not into a table.
        let to = match self.table(to) {
            Some(t) if to > t.at => if to - t.at < t.end() - to { t.at } else { t.end() },
            _ => to,
        };
        if r.start == 0 || r.is_empty() || r.end > self.len() || (r.start..=r.end).contains(&to) {
            return false;
        }
        let all = r.start.min(to)..r.end.max(to);
        let mut blocks: Vec<_> = self.blocks()[all.clone()].iter().map(Block::data).collect();
        if to < r.start { blocks.rotate_right(r.len()) } else { blocks.rotate_left(r.len()) }
        let first = self.blocks()[r.start].id;
        let sel = self.selection().unwrap_or(Sel { anchor: Pos { id: first, at: 0 }, head: Pos { id: first, at: 0 } });
        self.seal();
        self.step(all.start, all.len(), blocks, sel, now);
        self.seal();
        true
    }

    /// One place up or down, over a whole table or an item with all that is under it.
    fn nudge(&mut self, i: usize, down: bool, now: f64) -> bool {
        let r = self.moving(i);
        if r.start == 0 {
            return false;
        }
        let to = if down {
            if r.end >= self.len() {
                return false;
            }
            self.unit(r.end).end
        } else {
            let mut up = r.start - 1;
            if let Some(l) = self.level(r.start) {
                while up > 1 && self.level(up).is_some_and(|n| n > l) {
                    up -= 1;
                }
            }
            self.table(up).map_or(up, |t| t.at)
        };
        to > 0 && self.carry(r, to, now)
    }
}

/// Alt Shift Up and Down.
pub fn nudge(s: &mut App, id: u64, down: bool, tx: &mut Tx) {
    let Some(i) = s.doc.find(id) else { return };
    let picked = s.picked;
    if s.doc.nudge(i, down, tx.clock()) {
        editor::after(s, None, tx);
    }
    if let Some(id) = picked {
        pictures::pick(s, id, tx);
    }
    tx.scroll_into_view(editor::row_of(s, id));
}

// The handle.

const W: f32 = 22.0;

/// The handle beside block `i`, seen while the pointer is over the block.
pub fn handle(s: &App, t: Theme, b: &Block, pad: f32) -> Option<El> {
    let id = b.id;
    let first = match b.kind {
        Kind::Title => return None,
        Kind::Cell(c) if c.col > 0 || !c.head => return None,
        // It would lie on the picture, which can be dragged itself.
        Kind::Picture(Pic { width: Width::Wide | Width::Full, .. }) => return None,
        // The plus is there.
        Kind::Text if b.edit.text.is_empty() && s.doc.focus() == Some(id) => return None,
        Kind::Picture(_) => 40.0,
        Kind::File(_) => 62.0,
        Kind::Inset(_) | Kind::Dash | Kind::Plug => 42.0,
        Kind::Rule => t.body().line_height,
        Kind::Code => t.words(b.kind).line_height + 32.0,
        Kind::Cell(_) => t.words(b.kind).line_height + 19.0,
        k => t.words(k).line_height,
    };
    // A finger moves a line with the tools under the page.
    if t.phone {
        return None;
    }
    let grip = el().key(format!("move{id:x}")).absolute(-W - 3.0, pad + (first - 26.0) / 2.0).size(W + 3.0, 26.0).pr(3.0).group_opacity(0.004, 1.0)
        // Just above nothing: what can't be seen at all can't be pointed at either.
        .cursor(Cursor::Grab).role("button").label("Move").help("Drag to move, click to select").preserve_focus_on_press(true)
        .on_press(move |s: &mut App, tx: &mut Tx| pick(s, id, tx))
        .child(el().size(W, 26.0).radius(6.0).center().hover_fill(t.wash).child(icon(&icons::GRIP, 15.0).color(t.soft)));
    Some(source(t, grip, id))
}

/// Dragging `e` moves block `id`.
pub fn source(t: Theme, e: El, id: u64) -> El {
    drag::source(t, e, What::Block(id), move |s| s.doc.find(id).map(|i| preview(s, i)).unwrap_or_default())
}

/// The first words of what moves, for the label at the pointer.
fn preview(s: &App, i: usize) -> String {
    let n = s.doc.moving(i);
    let b = &s.doc.blocks()[i];
    let words = |b: &Block| b.edit.text.split_whitespace().take(6).collect::<Vec<_>>().join(" ");
    match b.kind {
        Kind::Cell(_) => "Table".into(),
        _ if s.doc.covered(i).is_some() => format!("{} lines", n.len()),
        Kind::Picture(_) if b.edit.text.is_empty() => "Picture".into(),
        Kind::Rule => "Line".into(),
        Kind::Dash => "Dashboard".into(),
        Kind::Plug => crate::plug::title(Some(s), &b.edit.text),
        Kind::Inset(x) => x.app.info().name.into(),
        _ if words(b).is_empty() => "Empty line".into(),
        _ => words(b),
    }
}

/// A click on the handle selects the block.
fn pick(s: &mut App, id: u64, tx: &mut Tx) {
    let Some(i) = s.doc.find(id) else { return };
    if s.doc.blocks()[i].kind.held() {
        return pictures::pick(s, id, tx);
    }
    let r = s.doc.moving(i);
    let last = &s.doc.blocks()[r.end - 1];
    s.picked = None;
    s.doc.select(Sel { anchor: Pos { id, at: 0 }, head: Pos { id: last.id, at: last.edit.text.len() } }, false);
    tx.focus(editor::field_key(s.doc.focus().unwrap_or(id)), false);
    crate::format::follow(s, false, tx);
}

/// Finds where it would land.
pub fn over(s: &mut App, id: u64, x: f32, y: f32, tx: &mut Tx) {
    if s.carry.is_none_or(|c| c.id != id) {
        s.carry = Some(Carry { id, to: None });
    }
    tx.text_at_in("page", x, y, true, move |s: &mut App, hit, tx| {
        let near = hit.and_then(|h| h.key().and_then(|k| u64::from_str_radix(k.strip_prefix('f')?, 16).ok())).and_then(|id| s.doc.find(id));
        let Some(near) = near else { return drag::landed(s, [x, y], tx) };
        // Pictures have no words to be near to, so the ones around are measured too. The nearest edge wins.
        s.edges.clear();
        let (from, end) = (near.saturating_sub(4).max(1), (near + 5).min(s.doc.len()));
        for i in from..end {
            let last = i + 1 == end;
            tx.read_layout(editor::row_key(s.doc.blocks()[i].id), move |s: &mut App, r, tx| {
                if let Some([_, top, _, h]) = r.filter(|r| r[3] > 0.0) {
                    s.edges.push((top, i));
                    s.edges.push((top + h, i + 1));
                }
                if last { land(s, [x, y], tx) } else { tx.live_only() }
            });
        }
        tx.live_only();
    });
}

fn land(s: &mut App, at: [f32; 2], tx: &mut Tx) {
    let y = at[1];
    let best = s.edges.iter().min_by(|a, b| (a.0 - y).abs().total_cmp(&(b.0 - y).abs())).map(|e| e.1);
    let Some(c) = &mut s.carry else { return tx.live_only() };
    let r = s.doc.find(c.id).map(|i| s.doc.moving(i));
    let to = best.map(|to| match s.doc.table(to) {
        Some(t) if to > t.at => if to - t.at < t.end() - to { t.at } else { t.end() },
        _ => to,
    }).filter(|to| r.is_some_and(|r| !(r.start..=r.end).contains(to)));
    c.to = to;
    drag::landed(s, at, tx);
}

pub fn dropped(s: &mut App, tx: &mut Tx) {
    let Some(Carry { id, to: Some(to) }) = s.carry.take() else { return };
    let Some(r) = s.doc.find(id).map(|i| s.doc.moving(i)) else { return };
    let picked = s.picked;
    if s.doc.carry(r, to, tx.clock()) {
        editor::after(s, None, tx);
    }
    if let Some(id) = picked {
        pictures::pick(s, id, tx);
    }
}

/// Whether block `i` is being moved, and whether the line of where it goes is under it.
pub fn seen(s: &App, i: usize) -> (bool, bool) {
    let Some(c) = s.carry else { return (false, false) };
    let going = s.doc.find(c.id).is_some_and(|k| s.doc.moving(k).contains(&i));
    (going, c.to == Some(i + 1))
}
