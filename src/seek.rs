//! Finding words in the open note.

use std::ops::Range;

use rune::{El, Key, TextEdit, TextHighlight, Tx, el, icon, row, text};

use crate::app::App;
use crate::doc::Block;
use crate::theme::{self, Theme};
use crate::{editor, icons, list, menu, ui, words};

/// The bar at the top of the page, while it is open.
pub struct Seek {
    pub edit: TextEdit,
    /// Every place, in the order of the page: its block and the bytes.
    pub hits: Vec<(u64, Range<usize>)>,
    pub at: usize,
}

const W: f32 = 340.0;
/// The place shown now, by the key of its highlight.
const HERE: &str = "seek-here";

/// Ctrl F. The words that are selected are looked for at once.
pub fn open(s: &mut App, tx: &mut Tx) {
    if s.open.is_none() {
        return;
    }
    let picked = s.doc.selection().filter(|x| x.anchor.id == x.head.id && x.anchor.at != x.head.at).and_then(|x| {
        let (a, b) = (x.anchor.at.min(x.head.at), x.anchor.at.max(x.head.at));
        s.doc.get(x.head.id)?.edit.text.get(a..b).filter(|w| !w.contains('\n') && w.len() < 200).map(str::to_owned)
    });
    let was = s.seek.take().map(|k| k.edit.text.clone());
    let typed = was.is_none() || s.doc.get(s.doc.focus().unwrap_or(0)).is_some_and(|b| b.edit.focused);
    let words = picked.filter(|_| typed).or(was).unwrap_or_default();
    editor::let_go(s);
    s.link = None;
    s.picked = None;
    s.seek = Some(Seek { edit: ui::typing(&words), hits: Vec::new(), at: 0 });
    tx.focus_when_shown("seek", false);
    look(s, tx);
}

/// Back to writing, where it was found.
pub fn close(s: &mut App, tx: &mut Tx) {
    let Some(k) = s.seek.take() else { return };
    if let Some((id, r)) = k.hits.get(k.at).filter(|h| s.doc.get(h.0).is_some()) {
        s.doc.clear_range();
        s.doc.caret(*id, r.end);
    }
    editor::take_back(s, tx);
}

/// Looks again from the start: the words to find are others now.
fn look(s: &mut App, tx: &mut Tx) {
    let hits = all(s);
    // The first one from the caret on.
    let from = s.doc.selection().and_then(|x| s.doc.ordered(x)).map_or((0, 0), |o| o.0);
    let at = hits.iter().position(|(id, r)| s.doc.find(*id).is_some_and(|i| (i, r.start) >= from)).unwrap_or(0);
    let Some(k) = &mut s.seek else { return };
    (k.hits, k.at) = (hits, at);
    show(s, tx);
}

/// The note changed under the bar.
pub fn again(s: &mut App) {
    if s.seek.is_none() {
        return;
    }
    let hits = all(s);
    if let Some(k) = &mut s.seek {
        k.at = k.at.min(hits.len().saturating_sub(1));
        k.hits = hits;
    }
}

fn all(s: &App) -> Vec<(u64, Range<usize>)> {
    let want = s.seek.as_ref().map(|k| words::fold(&k.edit.text)).unwrap_or_default();
    s.doc.blocks().iter().flat_map(|b| words::inside(&b.edit.text, &want).into_iter().map(|r| (b.id, r))).collect()
}

pub fn step(s: &mut App, back: bool, tx: &mut Tx) {
    let Some(k) = &mut s.seek else { return };
    let n = k.hits.len();
    if n > 0 {
        k.at = (k.at + if back { n - 1 } else { 1 }) % n;
        show(s, tx);
    }
}

fn show(s: &App, tx: &mut Tx) {
    if let Some((id, _)) = s.seek.as_ref().and_then(|k| k.hits.get(k.at)) {
        tx.scroll_center_highlight_unless_visible_in("page", editor::row_of(s, *id), HERE);
    }
}

/// Marks what was found in block `b`.
pub fn mark(s: &App, t: Theme, b: &Block, mut field: El) -> El {
    let Some(k) = &s.seek else { return field };
    for (i, (_, r)) in k.hits.iter().enumerate().filter(|(_, h)| h.0 == b.id) {
        let here = i == k.at;
        let h = TextHighlight::new(r.clone(), if here { t.accent.alpha(0.38) } else { t.mark }).pad(1.0).radius(3.0);
        field = field.text_highlight(if here { h.key(HERE) } else { h });
    }
    field
}

pub fn view(s: &App, t: Theme) -> Option<El> {
    let k = s.seek.as_ref()?;
    let n = k.hits.len();
    let said = match n {
        _ if k.edit.text.is_empty() => String::new(),
        0 => "Not found".into(),
        _ => format!("{} of {n}", k.at + 1),
    };
    let field = ui::input(&k.edit, "seek", "Find in this note", t)
        .on_edit_opt(|s: &mut App| s.seek.as_mut().map(|k| &mut k.edit))
        .on_input_change(|s: &mut App, tx| look(s, tx))
        .on_input_key(|s: &mut App, ev, tx| {
            match ev.key {
                Key::Enter => step(s, ev.mods.shift, tx),
                Key::Down => step(s, false, tx),
                Key::Up => step(s, true, tx),
                Key::Escape => close(s, tx),
                _ => return false,
            }
            true
        });
    let (tw, th) = if t.phone { (38.0, 44.0) } else { (28.0, 28.0) };
    let tool = |key, i, name, back| list::tool(key, i, name, t).w(tw).h(th).preserve_focus_on_press(true)
        .on_press(move |s: &mut App, tx: &mut Tx| step(s, back, tx));
    let edge = if t.phone { 8.0 } else { 16.0 };
    let w = if t.phone { s.paper_w() - 16.0 } else { W.min(s.paper_w() - 32.0) };
    Some(menu::float(t).key("seek-bar").absolute(s.paper_w() - w - edge, if t.phone { crate::peek::under_bar(s) } else { 56.0 }).w(w).role("search").label("Find in this note")
        .child(row().w_full().h(t.tall(32.0)).pl(8.0).gap(if t.phone { 0.0 } else { 4.0 }).items_center()
            .child(icon(&icons::SEARCH, 16.0).color(t.soft)).child(el().w(4.0)).child(field)
            .child(text(said).font(theme::UI_SMALL).color(t.soft).px(6.0))
            .children((n > 0).then(|| tool("seek-back", &icons::UP, "Previous", true).help_keys(crate::keys::caps("shift+enter"))))
            .children((n > 0).then(|| tool("seek-next", &icons::DOWN, "Next", false).help_keys(["Return"])))
            .child(list::tool("seek-close", &icons::X, "Close", t).w(tw).h(th).help_keys(["Esc"])
                .on_press(|s: &mut App, tx: &mut Tx| close(s, tx)))))
}
