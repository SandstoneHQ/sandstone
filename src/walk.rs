//! Getting around without a mouse: H J K L from thing to thing, letters on everything that can be pressed, and what
//! can come after G.

use rune::{Align, Color, El, ElementInfo, Key, KeyEvent, Mods, Side, Tx, col, el, hex, row, text};

use crate::actions;
use crate::app::App;
use crate::apps::{BODY, Page, SCROLL};
use crate::library::{Row, Scope};
use crate::theme::{self, Theme};
use crate::{keys, ui, web};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Left,
    Right,
    Up,
    Down,
}

/// The note whose row in the list this is in, by its path, or whose card or entry in an app.
pub fn note_in(path: &str) -> Option<u64> {
    let mut parts = path.split('/').skip_while(|p| *p != "list" && *p != "app");
    parts.find_map(|p| u64::from_str_radix(p.strip_prefix('n')?, 16).ok())
}

/// The folder in the sidebar whose row has the keyboard.
pub fn folder_in(path: &str) -> Option<u64> {
    path.split('/').skip_while(|p| *p != "side").find_map(|p| u64::from_str_radix(p.strip_prefix("folder")?, 16).ok())
}

/// The row of the sidebar that is chosen.
pub fn side_row(s: &App) -> String {
    match s.apps.page {
        Page::Apps => return "all-apps".into(),
        Page::Agents => return "agents".into(),
        Page::Projects => return "side-projects".into(),
        Page::Today => return "side-today".into(),
        Page::One(id) => return format!("side-{}", id.info().key),
        Page::Plug(n) => return format!("side-plug{n:x}"),
        Page::Notes | Page::Project(_) => {}
    }
    match s.scope {
        Scope::Inbox => "side-inbox".into(),
        Scope::All => "side-all".into(),
        Scope::Trash => "side-trash".into(),
        Scope::Folder(id) => format!("folder{id:x}"),
        Scope::Tag(t) => format!("side-tag-{t}"),
    }
}

fn covered(s: &App) -> bool {
    s.menu.is_some() || s.over.is_some() || s.drawer
}

pub fn go(s: &mut App, way: Way, tx: &mut Tx) -> bool {
    let down = way == Way::Down;
    if covered(s) {
        near(None, way, tx);
        return true;
    }
    if s.web.is_some() {
        if matches!(way, Way::Up | Way::Down) {
            tx.scroll_by_f64(web::PAGE, None, Some(if down { 60.0 } else { -60.0 }));
        }
        return true;
    }
    if s.aside() {
        return false;
    }
    let side = tx.focus_within("side");
    let list = tx.focus_within("list");
    if s.peek.is_some() {
        near(Some("peek"), way, tx);
        return true;
    }
    if let Some(went) = crate::plug::stage::walk(s, way, tx) {
        if !went && way == Way::Left && s.side_shown.get() {
            let row = side_row(s);
            tx.scroll_into_view(row.clone());
            tx.focus(row, true);
        }
        return true;
    }
    if !side && !s.in_notes() && !(list && way != Way::Right) {
        // Something on the page first, and what is in the bar over it when there is nothing nearer.
        near(Some(if tx.focus_within("app") { "app" } else { BODY }), way, tx);
        return true;
    }
    match way {
        _ if side => near(Some("side"), way, tx),
        Way::Up | Way::Down => return step(s, if down { 1 } else { -1 }, tx),
        Way::Left if !list && s.hide < 2 && s.chosen().is_some() => tx.focus(format!("n{:x}", s.chosen().unwrap_or(0)), true),
        Way::Left if s.side_shown.get() => {
            let row = side_row(s);
            tx.scroll_into_view(row.clone());
            tx.focus(row, true);
        }
        Way::Right if list => tx.focus("add-detail", true),
        _ => return false,
    }
    true
}

/// The next note in the list, or the first or last of them.
fn step(s: &mut App, by: isize, tx: &mut Tx) -> bool {
    let all: Vec<u64> = s.rows.iter().filter_map(|r| if let Row::Note(n) = r { s.notes.get(*n).map(|h| h.id) } else { None }).collect();
    let Some(last) = all.len().checked_sub(1) else { return false };
    let to = match all.iter().position(|id| Some(*id) == s.chosen()) {
        Some(i) => i.saturating_add_signed(by).min(last),
        None if by < 0 => last,
        None => 0,
    };
    let key = format!("n{:x}", all[to]);
    if s.chosen() != Some(all[to]) || !s.in_notes() { crate::way::walk(s, tx) }
    s.open_note(all[to]);
    tx.scroll_into_view(key.clone());
    if tx.focus_within("list") {
        tx.focus_when_shown(key, true);
    }
    true
}

pub fn end(s: &mut App, last: bool, tx: &mut Tx) -> bool {
    if s.web.is_some() {
        if last { tx.scroll_to_bottom(web::PAGE) } else { tx.scroll_to_y(web::PAGE, 0.0) }
        return true;
    }
    if s.aside() {
        return false;
    }
    if s.peek.is_some() {
        if last { tx.scroll_to_bottom("page") } else { tx.scroll_to_y("page", 0.0) }
        return true;
    }
    let side = tx.focus_within("side");
    if !side && !s.in_notes() {
        if last { tx.scroll_to_bottom(SCROLL) } else { tx.scroll_to_y(SCROLL, 0.0) }
    } else if !side {
        return step(s, if last { isize::MAX } else { isize::MIN }, tx);
    }
    tx.read_elements(move |_: &mut App, all, tx| {
        let mut some = all.iter().filter(|e| can(e) && within(e, if side { "side-scroll" } else { BODY }));
        if let Some(e) = if last { some.next_back() } else { some.next() } {
            focus(all, e, tx);
        }
    });
    true
}

/// Something the keyboard can be on, wherever it has been scrolled to.
fn can(e: &ElementInfo) -> bool {
    e.focusable && !e.inert && !e.disabled && !e.exiting && e.opacity > 0.1 && e.rect[2] > 0.0 && e.rect[3] > 0.0
}

fn seen(e: &ElementInfo) -> bool {
    let v = e.visible;
    can(e) && v[2] >= 8.0f32.min(e.rect[2]) && v[3] >= 8.0f32.min(e.rect[3])
}

fn within(e: &ElementInfo, zone: &str) -> bool {
    e.path.split('/').any(|p| p == zone)
}

/// By its own key, or that of what it is the first in.
fn focus(all: &[ElementInfo], e: &ElementInfo, tx: &mut Tx) {
    let mut at = Some(e);
    while let Some(x) = at {
        if let Some(k) = &x.key {
            tx.scroll_into_view(k.clone());
            return tx.focus(k.clone(), true);
        }
        at = x.parent.and_then(|p| all.get(p));
    }
}

fn near(zone: Option<&'static str>, way: Way, tx: &mut Tx) {
    tx.read_elements(move |s: &mut App, all, tx| {
        let some: Vec<&ElementInfo> = all.iter().filter(|e| can(e) && zone.is_none_or(|z| within(e, z))).collect();
        let to = match some.iter().find(|e| e.focused) {
            Some(from) => nearest(from.rect, some.iter().filter(|e| !e.focused).map(|e| e.rect), way).map(|i| *some.iter().filter(|e| !e.focused).nth(i).expect("it was counted")),
            None => some.first().copied(),
        };
        match to {
            Some(e) => focus(all, e, tx),
            // From the sidebar on to the list.
            None if zone == Some("app") && way == Way::Left && s.side_shown.get() => {
                let row = side_row(s);
                tx.scroll_into_view(row.clone());
                tx.focus(row, true);
            }
            None if zone == Some("side") && way == Way::Right && !s.in_notes() => near(Some(BODY), way, tx),
            None if zone == Some("side") && way == Way::Right && s.hide < 2 => match s.chosen() {
                Some(id) => tx.focus(format!("n{id:x}"), true),
                None => tx.focus("list", true),
            },
            None => {}
        }
    });
}

/// The one that is nearest that way, where being beside it counts more than being close.
fn nearest(a: [f32; 4], all: impl Iterator<Item = [f32; 4]>, way: Way) -> Option<usize> {
    let sideways = matches!(way, Way::Left | Way::Right);
    let mut best: Option<(f32, usize)> = None;
    for (i, b) in all.enumerate() {
        let gap = match way {
            Way::Left => a[0] - (b[0] + b[2]),
            Way::Right => b[0] - (a[0] + a[2]),
            Way::Up => a[1] - (b[1] + b[3]),
            Way::Down => b[1] - (a[1] + a[3]),
        };
        if gap < -4.0 {
            continue;
        }
        let apart = |k: usize| (a[k].max(b[k]) - (a[k] + a[k + 2]).min(b[k] + b[k + 2])).max(0.0);
        let (beside, off) = if sideways {
            (apart(1), (a[1] + a[3] / 2.0 - b[1] - b[3] / 2.0).abs())
        } else {
            (apart(0), (a[0] - b[0]).abs())
        };
        let far = gap.max(0.0) + beside * 2.4 + off * 0.25;
        if best.is_none_or(|b| far < b.0) {
            best = Some((far, i));
        }
    }
    best.map(|b| b.1)
}

/// The letters on everything.
pub struct Letters {
    all: Vec<Letter>,
    typed: String,
}

impl Letters {
    /// Each with what it is on: a key, `title`, or `text`.
    pub fn named(&self) -> Vec<(String, String)> {
        self.all.iter().map(|l| (l.keys.clone(), match &l.to {
            To::Press(k) | To::Type(k) => k.clone(),
            To::Write(_, title) => if *title { "title" } else { "text" }.into(),
        })).collect()
    }
}

struct Letter {
    keys: String,
    at: [f32; 2],
    to: To,
}

#[derive(Clone)]
enum To {
    /// A button, which is pressed.
    Press(String),
    /// A line to type in, which gets the keyboard.
    Type(String),
    /// The note.
    Write(u64, bool),
}

/// Easy to reach, and none that look alike.
const LETTERS: &[u8] = b"asdfghjklweruiocvnm";

pub fn letters(s: &mut App, tx: &mut Tx) -> bool {
    if s.letters_on.take().is_some() {
        return true;
    }
    s.seq = None;
    let win = s.window.get();
    tx.read_elements(move |s: &mut App, all, _| {
        let mut found: Vec<([f32; 2], To)> = Vec::new();
        let mut body = false;
        for e in all.iter().filter(|e| seen(e)) {
            let Some(key) = std::iter::successors(Some(e), |x| x.parent.and_then(|p| all.get(p))).find_map(|x| x.key.clone()) else { continue };
            let v = e.visible;
            let block = s.doc.blocks().iter().position(|b| crate::editor::field_key(b.id) == key);
            let to = match block {
                // The title and the first line that shows are enough: from there the arrows are quicker.
                Some(0) => To::Write(s.doc.blocks()[0].id, true),
                Some(i) if !body && !s.doc.blocks()[i].kind.fixed() => {
                    body = true;
                    To::Write(s.doc.blocks()[i].id, false)
                }
                Some(i) if !s.doc.blocks()[i].kind.fixed() => continue,
                _ if matches!(e.role, "textbox" | "text_input" | "searchbox") => To::Type(key.clone()),
                _ => To::Press(key.clone()),
            };
            if matches!(to, To::Write(..)) && s.reads() {
                continue;
            }
            let note = key.starts_with('n') && within(e, "list");
            let x = v[0] + if v[2] > 150.0 { if note { -6.0 } else { 6.0 } } else { v[2] / 2.0 - 11.0 };
            let y = v[1] + v[3].min(44.0) / 2.0 - 10.0;
            found.push(([x.clamp(2.0, win.0 - 32.0), y.clamp(2.0, win.1 - 22.0)], to));
        }
        let n = LETTERS.len();
        found.truncate(n * n);
        let two = found.len() > n;
        let all: Vec<Letter> = found.into_iter().enumerate().map(|(i, (at, to))| {
            let one = |i: usize| char::from(LETTERS[i]);
            let keys = if two { [one(i / n), one(i % n)].iter().collect() } else { one(i).to_string() };
            Letter { keys, at, to }
        }).collect();
        s.letters_on = (!all.is_empty()).then(|| Letters { all, typed: String::new() });
    });
    true
}

/// While they show, every key is for them.
fn letter(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(l) = &mut s.letters_on else { return false };
    let k = keys::pressed(ev, tx.key_base(), keys::place(tx.physical_key()));
    match k.as_deref() {
        Some("backspace") => {
            l.typed.pop();
        }
        Some(k) if k.len() == 1 => l.typed.push_str(k),
        // The keys of the app still work, and take the letters away.
        k => {
            let goes_on = k.is_some_and(keys::free);
            s.letters_on = None;
            return !goes_on;
        }
    }
    let typed = l.typed.clone();
    if let Some(l) = l.all.iter().find(|l| l.keys == typed) {
        let to = l.to.clone();
        s.letters_on = None;
        press(s, to, tx);
    } else if !l.all.iter().any(|l| l.keys.starts_with(&typed)) {
        s.letters_on = None;
    }
    true
}

fn press(s: &mut App, to: To, tx: &mut Tx) {
    match to {
        // A thing on a canvas is only chosen.
        To::Press(key) if key.starts_with("th") => tx.focus(key, true),
        To::Press(key) => {
            tx.focus(key.clone(), true);
            s.press_next = Some(key);
            tx.request_poll();
        }
        To::Type(key) => tx.focus(key, true),
        To::Write(id, title) => {
            let at = if title { s.doc.title().len() } else { 0 };
            s.doc.caret(id, at);
            actions::write(s, tx);
        }
    }
}

/// Return for the button that just got the keyboard.
pub fn pressed(s: &mut App, tx: &mut Tx) {
    if s.press_next.take().is_some() {
        tx.send_key(KeyEvent { key: Key::Enter, mods: Mods::NONE });
    }
}

/// Belongs to whatever is open, which takes every press outside it.
fn above(s: &App, body: El, rect: [f32; 4], side: Side, align: Align) -> El {
    let body = body.anchored_rect(rect, side, align, 0.0).anchored_margin(0.0);
    match (&s.over, &s.menu) {
        (Some(_), _) => body.anchored_scope("window"),
        (_, Some(_)) => body.anchored_scope("menu"),
        _ => body,
    }
}

pub fn letters_view(s: &App, win: (f32, f32)) -> Option<El> {
    let l = s.letters_on.as_ref()?;
    let (paper, ink) = (hex("#ffd84d").unwrap_or(Color::WHITE), hex("#1a1a1a").unwrap_or(Color::BLACK));
    let labels = l.all.iter().filter(|x| x.keys.starts_with(&l.typed)).map(|x| {
        let keys = x.keys.to_uppercase();
        let (done, rest) = keys.split_at(l.typed.len());
        let letter = |s: &str| text(s.to_owned()).font(theme::UI_LETTER).color(ink);
        row().absolute(x.at[0], x.at[1]).h(20.0).px(5.0).items_center().radius(6.0).fill(paper).border(1.0, Color::BLACK.alpha(0.18))
            .shadow(2.0, 6.0, Color::BLACK.alpha(0.18))
            .children((!done.is_empty()).then(|| letter(done).opacity(0.4))).child(letter(rest))
    });
    let body = el().key("letters").w(win.0).h(win.1).key_layer(letter).on_press(|s: &mut App| s.letters_on = None).children(labels.collect::<Vec<_>>());
    Some(above(s, body, [0.0; 4], Side::Bottom, Align::Start))
}

/// What can come next, for whoever stops to think.
pub fn next_view(s: &App, t: Theme, win: (f32, f32)) -> Option<El> {
    let q = s.seq.as_ref().filter(|q| q.shown)?;
    let start = format!("{} ", q.keys);
    let some: Vec<(&'static actions::Action, String)> = actions::here(s).filter_map(|a| Some((a, s.keys.of(a.id).strip_prefix(&start)?.to_owned()))).collect();
    // All of them, also on a small phone, where the names have less room then.
    let (room, low) = (s.room.get(), 22.0);
    let most = ((win.1 - room.top - room.bottom - 2.0 * low - 20.0) / 34.0).max(1.0) as usize;
    let usual = match win.0 { w if w < 460.0 => 1, w if w < 640.0 => 2, w if w < 760.0 => 3, _ => 4 };
    let across = usual.max(some.len().div_ceil(most));
    let down = some.len().div_ceil(across);
    let wide = (across > usual).then(|| ((win.0 - 32.0 - (across as f32 - 1.0) * 6.0) / across as f32).floor());
    let one = |(a, k): &(&'static actions::Action, String)| {
        let run = a.run;
        let name = a.name.strip_prefix("Go to ").unwrap_or(a.name);
        row().key(format!("next-{}", a.id)).h(32.0).pl(8.0).pr(if wide.is_some() { 2.0 } else { 12.0 }).gap(if wide.is_some() { 5.0 } else { 10.0 }).items_center().radius(8.0).hover_fill(t.wash)
            .role("button").label(name).preserve_focus_on_press(true)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                s.seq = None;
                run(s, tx);
            })
            .child(ui::caps(t, &keys::caps(k))).child(if wide.is_some() { text(name).font(theme::UI).color(t.ink).shrink().min_w(0.0).truncate() } else { text(name).font(theme::UI).color(t.ink) })
    };
    let columns = (0..across).map(|c| wide.map_or_else(col, |w| col().w(w)).gap(2.0).children((0..down).filter_map(|r| some.get(r * across + c)).map(one).collect::<Vec<_>>()));
    let (near, far) = if t.dark { (0.4, 0.6) } else { (0.06, 0.14) };
    let body = row().key("next").gap(6.0).px(10.0).py(10.0).radius(12.0).fill(t.lift).border(1.0, if t.dark { t.line } else { t.hair })
        .shadow(3.0, 10.0, Color::BLACK.alpha(near)).shadow(14.0, 36.0, Color::BLACK.alpha(far))
        .role("status").label("What can come next").children(columns.collect::<Vec<_>>());
    Some(above(s, body, [win.0 / 2.0, win.1 - low - room.bottom, 0.0, 0.0], Side::Top, Align::Center))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beside_counts_more_than_close() {
        let from = [100.0, 100.0, 50.0, 20.0];
        let all = [[100.0, 200.0, 50.0, 20.0], [300.0, 125.0, 50.0, 20.0], [160.0, 100.0, 50.0, 20.0], [100.0, 60.0, 50.0, 20.0]];
        let to = |way| nearest(from, all.into_iter(), way);
        assert_eq!([to(Way::Down), to(Way::Right), to(Way::Up), to(Way::Left)], [Some(0), Some(2), Some(3), None]);
    }

    #[test]
    fn a_row_says_which_note_it_is() {
        assert_eq!(note_in("root/sheet/list/list-scroll/rows/n1f/0"), Some(0x1f));
        assert_eq!(note_in("root/side/note-bar"), None);
        assert_eq!(note_in("root/sheet/main/n1f"), None);
    }
}
