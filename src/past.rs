//! Older versions of the open note.
//!
//! The store keeps one when somebody comes back to a note after ten minutes, and every ten minutes while they write.
//! Here they are looked through with a slider. The page shows a copy that can't be changed, and the note itself waits
//! in `Past::note` until it is back.

use std::collections::HashMap;
use std::ops::Range;

use rune::{Color, Cursor, Drag, El, Key, KeyEvent, Tx, col, el, row, text};

use crate::app::App;
use crate::doc::{Data, Doc};
use crate::library::Undo;
use crate::store::Write;
use crate::theme::{self, Theme};
use crate::{editor, icons, ui, when};

pub struct Past {
    /// When each version was written, the oldest first. The note as it is now comes after them.
    pub times: Vec<i64>,
    pub at: usize,
    /// The note, while the page shows something else.
    note: Doc,
    /// What the shown version has that the one before it had not: the bytes of each block.
    pub new: HashMap<u64, Range<usize>>,
}

/// The clock in the bar.
pub fn open(s: &mut App, tx: &mut Tx) {
    crate::peek::whole(s, tx);
    if s.past.is_some() {
        return close(s, tx);
    }
    let Some(id) = s.open.as_ref().map(|h| h.id) else { return };
    // Saved first, on the same thread, so the versions are those of what is on the page.
    s.save_now();
    s.saver.versions(id);
}

/// The store knows which there are.
pub fn came(s: &mut App, id: u64, times: Vec<i64>, tx: &mut Tx) -> bool {
    if s.past.is_some() || s.open.as_ref().is_none_or(|h| h.id != id) {
        return false;
    }
    if times.is_empty() {
        s.say("No older versions yet. One is kept every ten minutes while you write", None, tx);
        return true;
    }
    s.save_now();
    editor::let_go(s);
    s.picked = None;
    s.link = None;
    s.slash = None;
    s.hang = None;
    s.seek = None;
    let copy = Doc::frozen(s.doc.data());
    s.past = Some(Past { at: times.len(), times, note: std::mem::replace(&mut s.doc, copy), new: HashMap::new() });
    tx.focus_when_shown("past-slider", false);
    true
}

/// Shows version `at`, or the note as it is now.
fn show(s: &mut App, at: usize, tx: &mut Tx) {
    let (Some(p), Some(h)) = (&mut s.past, &s.open) else { return };
    let at = at.min(p.times.len());
    if p.at == at {
        return tx.live_only();
    }
    p.at = at;
    match p.times.get(at) {
        Some(t) => s.saver.version(h.id, *t),
        None => {
            p.new.clear();
            s.doc = Doc::frozen(p.note.data());
        }
    }
}

/// A version was read, with the one before it.
pub fn read(s: &mut App, id: u64, t: i64, now: Vec<Data>, before: Option<Vec<Data>>) -> bool {
    let Some(p) = &mut s.past else { return false };
    // The slider may be somewhere else by now.
    if s.open.as_ref().is_none_or(|h| h.id != id) || p.times.get(p.at) != Some(&t) {
        return false;
    }
    p.new = before.map(|b| added(&b, &now)).unwrap_or_default();
    s.doc = Doc::frozen(now);
    s.code.borrow_mut().clear();
    true
}

/// For pictures: stands at `at`, as if the version before it had less.
pub(crate) fn look(s: &mut App, at: usize) {
    let now = s.doc.data();
    let mut before = now.clone();
    if before.len() > 3 {
        before.remove(2);
        let d = &mut before[1];
        d.text = d.text.split(". ").next().unwrap_or_default().to_owned();
    }
    if let Some(p) = &mut s.past {
        p.at = at;
        p.new = if at < p.times.len() { added(&before, &now) } else { HashMap::new() };
    }
}

/// The words in `now` that are not in `before`.
fn added(before: &[Data], now: &[Data]) -> HashMap<u64, Range<usize>> {
    let old: HashMap<u64, &Data> = before.iter().map(|d| (d.id, d)).collect();
    now.iter().filter_map(|d| {
        let all = 0..d.text.len();
        let Some(o) = old.get(&d.id) else { return Some((d.id, all)) };
        if o.text == d.text {
            return (o.kind != d.kind || o.marks != d.marks).then_some((d.id, all));
        }
        let head: usize = d.text.chars().zip(o.text.chars()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum();
        let most = d.text.len().min(o.text.len()) - head;
        let mut tail = 0;
        for (a, b) in d.text.chars().rev().zip(o.text.chars().rev()) {
            if a != b || tail + a.len_utf8() > most {
                break;
            }
            tail += a.len_utf8();
        }
        if head + tail == d.text.len() {
            return None;
        }
        // Whole words: half a word in green is hard to read.
        let from = d.text[..head].rfind(char::is_whitespace).map_or(0, |i| i + d.text[i..].chars().next().map_or(1, char::len_utf8));
        let end = d.text.len() - tail;
        let end = if d.text[..end].ends_with(char::is_whitespace) { end } else { d.text[end..].find(char::is_whitespace).map_or(d.text.len(), |i| end + i) };
        let end = from + d.text[from..end.max(from)].trim_end().len();
        (from < end).then_some((d.id, from..end))
    }).collect()
}

/// Back to writing.
pub fn close(s: &mut App, tx: &mut Tx) {
    let Some(p) = s.past.take() else { return };
    s.doc = p.note;
    s.picked = None;
    s.seek = None;
    s.code.borrow_mut().clear();
    editor::take_back_after(s, tx);
}

/// Makes the shown version the note. What was there before becomes a version too.
fn restore(s: &mut App, tx: &mut Tx) {
    let Some(h) = &s.open else { return };
    let id = h.id;
    let blocks = s.doc.data();
    if s.past.as_ref().is_none_or(|p| p.at == p.times.len()) {
        return;
    }
    close(s, tx);
    s.saver.write(Write::Keep(id));
    s.doc.become_like(blocks, tx.clock());
    editor::after(s, None, tx);
    s.say("Version restored", Some(Undo::Words), tx);
}

fn on_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(p) = &s.past else { return false };
    let to = match ev.key {
        Key::Left | Key::Down => p.at.saturating_sub(1),
        Key::Right | Key::Up => p.at + 1,
        Key::Home => 0,
        Key::End => p.times.len(),
        Key::Escape => {
            close(s, tx);
            return true;
        }
        _ => return false,
    };
    show(s, to, tx);
    true
}

/// "Today, 14:05", "Yesterday, 14:05" or "22 Dec, 14:05".
fn said(t: i64, now: i64, offset: i64) -> String {
    let today = when::group(t, now, offset) == "Today";
    let day = if today { "Today".into() } else { when::short(t, now, offset) };
    format!("{day}, {}", when::clock(((t + offset).rem_euclid(86_400) / 60) as u16))
}

const W: f32 = 560.0;

pub fn view(s: &App, t: Theme, win: (f32, f32)) -> Option<El> {
    let p = s.past.as_ref()?;
    let n = p.times.len();
    let label = p.times.get(p.at).map_or_else(|| "The note as it is now".to_owned(), |x| {
        let day = said(*x, when::now(), s.offset);
        format!("Version from {}", if day.starts_with("Today") || day.starts_with("Yesterday") { day.to_lowercase() } else { day })
    });
    let about = match p.at {
        at if at == n => "Move the slider left to see older versions",
        0 => "This is the oldest one",
        _ if p.new.is_empty() => "Nothing was added then",
        _ => "What was added then is green",
    };
    let part = p.at as f32 / n as f32;
    let pane = s.paper_w();
    let w = W.min(pane - 24.0);
    // The line leaves room for Restore also where there is nothing to restore, so that it stays under the finger.
    let line = w - 36.0 - 92.0;
    let h = 112.0;
    let knob = 16.0;
    let slider = el().key("past-slider").w(line).h(44.0).cursor(Cursor::Pointer).focusable(true).focus_ring(2.0, 0.0, t.ink).radius(8.0)
        .role("slider").label("Version").a11y_value(label.clone())
        .on_key(|s: &mut App, ev, tx| on_key(s, ev, tx))
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
            let part = ((d.x - knob / 2.0) / (d.w - knob)).clamp(0.0, 1.0);
            show(s, (part * n as f32).round() as usize, tx);
        })
        .child(el().absolute(0.0, 20.5).w(line).h(3.0).radius(1.5).fill(t.line))
        .child(el().absolute((line - knob) * part, 14.0).size(knob, knob).radius(knob / 2.0).fill(t.ink));
    let (edge, low) = if t.phone { (s.room.get().right, 10.0 + s.room.get().bottom) } else { (9.0, 26.0) };
    let (near, far) = if t.dark { (0.4, 0.6) } else { (0.06, 0.14) };
    let done = crate::list::tool("past-done", &icons::X, "Close", t).on_press(close);
    let says = col().grow(1.0).min_w(0.0).gap(1.0).child(text(label).font(theme::UI_STRONG).color(t.ink).w_full().truncate()).child(ui::small(t, about).w_full().truncate());
    let restore = (p.at < n).then(|| ui::primary(t, "past-restore", "Restore").on_press(restore));
    let bar = col().pl(18.0).pr(10.0).pt(10.0).pb(8.0).justify_between()
        .child(row().w_full().gap(12.0).items_center().child(says).child(done))
        .child(row().w_full().gap(12.0).items_center().child(slider).children(restore));
    Some(bar.key("past").instant_changes().absolute(win.0 - edge - pane + (pane - w) / 2.0, win.1 - low - h).w(w).h(h)
        .fill(t.lift).radius(12.0).border(1.0, if t.dark { t.line } else { t.hair })
        .shadow(3.0, 10.0, Color::BLACK.alpha(near)).shadow(14.0, 36.0, Color::BLACK.alpha(far))
        .role("toolbar").label("Older versions"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::Kind;

    #[test]
    fn dates_in_words() {
        let now = 1_798_236_000; // 25 Dec 2026, 22:00
        assert_eq!(said(now - 3600, now, 0), "Today, 21:00");
        assert_eq!(said(now - 86_400, now, 0), "Yesterday, 22:00");
        assert_eq!(said(now - 3 * 86_400, now, 3600), "22 Dec, 23:00");
        assert_eq!(said(now - 400 * 86_400, now, 0), "20 Nov 2025, 22:00");
    }

    #[test]
    fn only_new_words_are_marked() {
        let d = |id, s: &str| Data { id, kind: Kind::Text, text: s.into(), marks: Vec::new() };
        let new = |a: &str, b: &str| added(&[d(1, a)], &[d(1, b)]).get(&1).map(|r| b[r.clone()].to_owned());
        assert_eq!(new("a b", "a b"), None);
        assert_eq!(new("keep the stair", "keep the original stair").as_deref(), Some("original"));
        assert_eq!(new("aa", "aaa").as_deref(), Some("aaa"), "whole words");
        assert_eq!(new("ends here", "ends"), None, "nothing new in what was only made shorter");
        assert_eq!(new("caf\u{e9} one", "caf\u{e8} one").as_deref(), Some("caf\u{e8}"));
        assert_eq!(added(&[], &[d(2, "all")]).get(&2), Some(&(0..3)));
    }
}
