//! A note as a page to read: the title, who wrote it and when, and the words. Nothing of the app is around it.
//!
//! As with an older version, the page is a copy that can't be changed (`Doc::frozen`) while the note waits.

use rune::{Color, Key, KeyEvent, ScrollSpec, Tx, col, el, icon, row, text, El};

use crate::app::App;
use crate::doc::Doc;
use crate::theme::{self, Theme};
use crate::{editor, icons, when};

/// What scrolls.
pub const PAGE: &str = "web-page";

pub fn open(s: &mut App, tx: &mut Tx) {
    crate::peek::whole(s, tx);
    if s.web.is_some() || s.open.is_none() {
        return;
    }
    s.save_now();
    clear(s);
    let copy = Doc::frozen(s.doc.data());
    s.web = Some(std::mem::replace(&mut s.doc, copy));
    tx.focus_when_shown("web", false);
}

pub fn close(s: &mut App, tx: &mut Tx) {
    let Some(note) = s.web.take() else { return };
    clear(s);
    s.doc = note;
    editor::take_back_after(s, tx);
    // Where the page was, after the caret has had its say.
    tx.scroll_to_instant("page", 0.0, s.page_y);
}

/// What belongs to the page that is about to go.
fn clear(s: &mut App) {
    editor::let_go(s);
    (s.menu, s.link, s.seek, s.picked, s.press, s.on_link) = (None, None, None, None, None, None);
    s.code.borrow_mut().clear();
}

/// Keys turn the page. True for one that did.
pub fn on_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods.cmd || ev.mods.alt {
        return false;
    }
    match &ev.key {
        Key::Escape if s.seek.is_none() => close(s, tx),
        Key::Down => tx.scroll_by_f64(PAGE, None, Some(60.0)),
        Key::Up => tx.scroll_by_f64(PAGE, None, Some(-60.0)),
        Key::PageDown => tx.scroll_page(PAGE, 1),
        Key::PageUp => tx.scroll_page(PAGE, -1),
        Key::Text(c) if &**c == " " => tx.scroll_page(PAGE, if ev.mods.shift { -1 } else { 1 }),
        Key::Home => tx.scroll_to_y(PAGE, 0.0),
        Key::End => tx.scroll_to_bottom(PAGE),
        _ => return false,
    }
    true
}

/// "You, 25 December".
pub fn by(s: &App, t: Theme) -> Option<El> {
    let h = s.open.as_ref()?;
    let now = when::now();
    let of = |t: i64| when::date((t + s.offset).div_euclid(86_400));
    let (y, m, d) = of(h.edited);
    let year = if y == of(now).0 { String::new() } else { format!(" {y}") };
    let said = format!("You, {d} {}{year}", when::month_name(m));
    Some(row().w_full().pt(20.0).pb(34.0).gap(10.0).items_center()
        .child(el().size(32.0, 32.0).radius(16.0).center().fill(rune::hex("#555555").unwrap_or(t.soft)).child(text("Y").font(theme::UI_STRONG).color(Color::WHITE)))
        .child(text(said).font(theme::UI).color(t.soft)))
}

pub fn view(s: &App, t: Theme, win: (f32, f32)) -> El {
    let lit = s.lights.get() > 0.0;
    let foot = col().w_full().max_w(t.page_w()).px(t.pad()).pt(70.0).pb(60.0)
        .child(el().w_full().h(1.0).fill(t.hair))
        .child(text("Written in Sandstone").font(theme::UI).color(t.soft).pt(20.0));
    let page = col().key(PAGE).instant_changes().w_full().h_full()
        .scroll(ScrollSpec { stick_bottom: false })
        .on_pointer_move_local(editor::drag)
        .child(col().w_full().items_center().pt((win.1 * 0.09).max(56.0) + if t.phone { 0.0 } else { t.room.top }).children(editor::body(s, t)).child(foot));
    let shut = el().key("web-close").absolute(t.room.left + 12.0 + s.lights.get(), t.room.top + if lit { 16.0 } else { 10.0 }).size(32.0, 32.0).radius(8.0).center().fill(t.paper).hover_fill(t.wash).press_fill(t.chosen)
        .role("button").label("Close").help("Close").help_keys(["Esc"]).focusable(true).focus_ring(2.0, 0.0, t.ink)
        .on_press(close).child(icon(&icons::X, 18.0).color(t.soft));
    el().key("web").w_full().h_full().fill(t.paper).focusable(true).role("document").label("The note as a page").on_key(on_key)
        // The words go under it and not under the buttons of a Mac.
        .child(page).children(s.top_band().map(|b| b.fill(t.paper))).child(shut).children(crate::seek::view(s, t))
}
