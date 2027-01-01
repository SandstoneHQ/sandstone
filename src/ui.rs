//! Controls that more than one window uses, as the design system draws them.

use rune::{Align, Color, Cursor, El, Icon, TextEdit, Transition, Tx, col, el, icon, row, text, text_input};

use crate::app::App;
use crate::theme::{self, Theme};

/// For a list inside a window, the sidebar or a menu. Where there is more of it, its edge is soft, so that a row that is half in sight
/// doesn't look broken off.
pub trait SoftEdge {
    fn soft_edge(self) -> Self;
}

impl SoftEdge for El {
    fn soft_edge(self) -> El {
        self.scroll_edge_fade(24.0).scroll_margin(20.0)
    }
}

/// Buttons side by side, of which one is pressed: its key, its name, whether it is on, and what it does.
pub fn seg<const N: usize>(t: Theme, label: &str, all: [(&'static str, &'static str, bool, fn(&mut App, &mut Tx)); N]) -> El {
    sides(t, label).children(all.into_iter().map(|(key, name, on, f)| side(t, key, name, on, f)))
}

/// The row that the choices are in.
pub fn sides(t: Theme, label: &str) -> El {
    row().w_full().h(if t.phone { 42.0 } else { 32.0 }).px(2.0).py(2.0).radius(8.0).fill(t.chosen).role("radiogroup").label(label.to_owned())
}

/// One of them.
pub fn side(t: Theme, key: &'static str, name: &'static str, on: bool, f: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    let b = el().key(key).grow(1.0).flex_basis(0.0).min_w(0.0).h_full().radius(6.0).center().role("radio").label(name).checked(on)
        .focusable(true).focus_ring(2.0, 0.0, t.ink).preserve_focus_on_press(true)
        .on_press(move |s: &mut App, tx: &mut Tx| f(s, tx))
        .child(text(name).font(if on { theme::UI_ON } else { theme::UI }).color(if on { t.ink } else { t.soft }));
    if on { b.fill(t.seg).border(1.0, t.hair).shadow(1.0, 2.0, Color::BLACK.alpha(0.08)) } else { b.hover_fill(t.wash) }
}

/// A switch, with its words before it.
pub fn switch(t: Theme, key: &'static str, name: &'static str, on: bool, f: fn(&mut App, &mut Tx)) -> El {
    row().key(key).h(if t.phone { 44.0 } else { 20.0 }).gap(10.0).items_center().role("switch").label(name).checked(on).cursor(Cursor::Pointer)
        .focusable(true).focus_ring(2.0, 3.0, t.ink).radius(8.0)
        .on_press(move |s: &mut App, tx: &mut Tx| f(s, tx))
        .child(text(name).font(theme::UI).color(t.ink))
        .child(knob(t, on))
}

/// The part of a switch that moves.
pub fn knob(t: Theme, on: bool) -> El {
    let knob = el().absolute(if on { 16.0 } else { 2.0 }, 2.0).size(16.0, 16.0).radius(8.0).fill(if on { t.paper } else { Color::WHITE })
        .shadow(1.0, 2.0, Color::BLACK.alpha(0.2));
    el().size(34.0, 20.0).radius(10.0).fill(if on { t.ink } else { t.line }).child(knob)
}

pub fn button(t: Theme, key: impl Into<String>, name: &str) -> El {
    row().key(key.into()).h(t.tall(32.0)).px(if t.phone { 16.0 } else { 12.0 }).gap(8.0).radius(if t.phone { 10.0 } else { 8.0 }).center().role("button").label(name.to_owned()).focusable(true).focus_ring(2.0, 1.0, t.ink)
}

/// The one that does what the window is for.
pub fn primary(t: Theme, key: impl Into<String>, name: &str) -> El {
    button(t, key, name).fill(t.ink).hover_fill(t.ink.alpha(0.85)).child(text(name.to_owned()).font(theme::UI_ON).color(t.paper))
}

pub fn outline(t: Theme, key: impl Into<String>, name: &str) -> El {
    button(t, key, name).border(1.0, t.line).hover_fill(t.wash).child(text(name.to_owned()).font(theme::UI_ON).color(t.ink))
}

pub fn outline_with(t: Theme, key: impl Into<String>, i: &'static Icon, name: &str) -> El {
    button(t, key, name).border(1.0, t.line).hover_fill(t.wash).child(icon(i, 16.0).color(t.ink))
        .child(text(name.to_owned()).font(theme::UI_ON).color(t.ink))
}

/// Something that an empty page can begin with, and a few words about it. All of the line takes the press.
pub fn first(t: Theme, key: &'static str, i: &'static Icon, name: &'static str, about: &'static str) -> El {
    row().key(key).w_full().px(12.0).py(if t.phone { 12.0 } else { 10.0 }).gap(14.0).items_center().radius(10.0).hover_fill(t.wash).press_fill(t.chosen).cursor(Cursor::Pointer)
        .role("button").label(name).focusable(true).focus_ring(2.0, 0.0, t.ink)
        .child(icon(i, 20.0).color(t.soft).shrink_by(0.0))
        .child(col().grow(1.0).min_w(0.0).gap(1.0).child(text(name).font(theme::UI_ON).color(t.ink)).child(text(about).font(theme::UI).color(t.soft).w_full().wrap()))
}

pub fn plain(t: Theme, key: impl Into<String>, name: &str) -> El {
    button(t, key, name).hover_fill(t.wash).child(text(name.to_owned()).font(theme::UI_ON).color(t.ink))
}

/// One line to type in. Add `on_edit_opt` to it. It is as tall as its box, so that all of the box takes the press.
pub fn input(edit: &TextEdit, key: &'static str, hint: &str, t: Theme) -> El {
    text_input(edit, theme::UI).key(key).grow(1.0).min_w(0.0).h_full().align_y(Align::Center).color(t.ink).single_line().caret(t.accent, t.selection)
        .placeholder(hint.to_owned(), t.soft).label(hint.to_owned())
}

/// The box around an [`input`]. Its edge is darker while it has the keyboard.
pub fn boxed(t: Theme, i: Option<&'static Icon>, on: bool, field: El) -> El {
    row().w_full().h(t.tall(36.0)).px(11.0).gap(9.0).items_center().radius(8.0).border(1.0, if on { t.soft } else { t.line })
        .children(i.map(|i| icon(i, 16.0).color(t.soft)))
        .child(field)
}

/// Text ready to be typed over, with the keyboard.
pub fn typing(words: &str) -> TextEdit {
    let mut e = TextEdit::new(words);
    e.anchor = 0;
    e.focus = e.text.len();
    e.focused = true;
    e
}

pub fn title(t: Theme, s: impl Into<String>) -> El {
    text(s.into()).font(theme::UI_TITLE).color(t.ink)
}

pub fn small(t: Theme, s: impl Into<String>) -> El {
    text(s.into()).font(theme::UI_SMALL).color(t.soft)
}

pub fn label(t: Theme, s: impl Into<String>) -> El {
    text(s.into()).font(theme::UI_LABEL).color(t.soft)
}

/// A window over the app, with a button to close it in the corner. Pressing beside it, or Escape, closes it too.
pub fn window(t: Theme, win: (f32, f32), size: (f32, f32), shade: bool, name: &str, body: El) -> El {
    let edge = if t.phone { 24.0 } else { 40.0 };
    let (at, free) = t.room.free(win);
    let w = size.0.min(free.0 - edge);
    let least = below_lights(t, win, w);
    let h = size.1.min(free.1 - edge.max(least + 20.0));
    let at_x = if t.phone { (w - 48.0, 5.0) } else { (w - 46.0, 14.0) };
    let close = el().absolute(at_x.0, at_x.1).child(crate::list::tool("window-close", &crate::icons::X, "Close", t).help_keys(["Esc"]).on_press(crate::over::close));
    let body = el().child(body.w(w).h(h)).child(close);
    shaded(t, win, shade).child(sheet(t, body.w(w).h(h), name).absolute((at.0 + (free.0 - w) / 2.0).floor(), (at.1 + (free.1 - h) / 2.0).floor().max(least)))
}

/// A window for something large: nearly all of a computer's, and all of a phone's screen. `view` makes what is in it, for the
/// room there is.
pub fn whole(s: &crate::app::App, t: Theme, win: (f32, f32), most: f32, name: &str, view: impl FnOnce((f32, f32)) -> El) -> El {
    if t.phone {
        let r = s.room.get();
        let size = (win.0 - r.left - r.right, win.1 - r.top - r.bottom);
        return col().key("window").instant_changes().absolute(0.0, 0.0).w(win.0).h(win.1).pt(r.top).pl(r.left).fill(t.paper)
            .role("dialog").label(name.to_owned()).modal_tx(true, crate::over::close).child(view(size).w(size.0).h(size.1));
    }
    let (at, free) = t.room.free(win);
    let w = most.min(free.0 - 40.0);
    let least = below_lights(t, win, w).max(20.0);
    let h = free.1 - least - 20.0;
    shaded(t, win, true).child(sheet(t, view((w, h)).w(w).h(h), name).absolute((at.0 + (free.0 - w) / 2.0).floor(), at.1 + least))
}

/// Where a window over the app has to begin, so that it isn't under the three buttons of a Mac.
fn below_lights(t: Theme, win: (f32, f32), w: f32) -> f32 {
    if t.lights && (win.0 - w) / 2.0 < 96.0 { crate::app::UNDER_LIGHTS } else { 0.0 }
}

/// The same, as tall as what is in it. It scrolls when there is no room for that, and has a button to close it.
pub fn window_around(t: Theme, win: (f32, f32), w: f32, name: &str, page: El) -> El {
    window_with(t, win, w, name, page, None)
}

/// The same, with something under the page that never scrolls away: the button that does what the window is for.
pub fn window_with(t: Theme, win: (f32, f32), w: f32, name: &str, page: El, end: Option<El>) -> El {
    let free = t.room.free(win).1;
    let w = w.min(free.0 - if t.phone { 24.0 } else { 40.0 });
    let least = below_lights(t, win, w);
    let most = free.1 - if t.phone { 26.0 } else { 42.0f32.max(least + 22.0) };
    let scrolls = col().key("window-scroll").w_full().scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge().child(page);
    let body = match end {
        None => scrolls.max_h(most),
        Some(e) => col().w_full().max_h(most).child(scrolls.shrink().min_h(0.0)).child(e.shrink_by(0.0)),
    };
    let close = el().absolute(if t.phone { w - 50.0 } else { w - 46.0 }, if t.phone { 6.0 } else { 14.0 }).child(crate::list::tool("window-close", &crate::icons::X, "Close", t).on_press(crate::over::close));
    shaded(t, win, true).pt(t.room.top + least).pr(t.room.right).pb(t.room.bottom).pl(t.room.left).center().child(sheet(t, col().w(w).child(body).child(close), name))
}

fn shaded(t: Theme, win: (f32, f32), shade: bool) -> El {
    let dim = if shade { Color::BLACK.alpha(if t.dark { 0.58 } else { 0.18 }) } else { Color::TRANSPARENT };
    el().key("window-shade").absolute(0.0, 0.0).w(win.0).h(win.1).fill(dim)
}

fn sheet(t: Theme, body: El, name: &str) -> El {
    let (near, far) = if t.dark { (0.4, 0.6) } else { (0.08, 0.2) };
    body.key("window").instant_changes().radius(16.0).clip_corners([16.0; 4]).fill(t.lift)
        .border(1.0, if t.dark { t.line } else { t.hair })
        .shadow(3.0, 10.0, Color::BLACK.alpha(near)).shadow(18.0, 48.0, Color::BLACK.alpha(far))
        .transition(Transition::none()).role("dialog").label(name.to_owned())
        .modal_tx(true, crate::over::close)
}

/// A row of a list in a window: chosen by the keyboard, or by pointing at it.
pub fn choice(t: Theme, key: String, on: bool, h: f32) -> El {
    row().key(key).w_full().h(h).px(10.0).gap(12.0).items_center().radius(8.0).fill(if on { t.chosen } else { Color::TRANSPARENT })
        .hover_fill(if on { t.chosen } else { t.wash }).role("option").a11y_selected(on).preserve_focus_on_press(true)
}

/// Keys, one cap each.
pub fn caps(t: Theme, keys: &[String]) -> El {
    row().gap(3.0).items_center().children(keys.iter().map(|k| {
        el().h(20.0).min_w(20.0).px(5.0).radius(6.0).center().fill(t.wash).border(1.0, t.hair).child(text(k.clone()).font(theme::UI_LABEL).color(t.soft))
    }).collect::<Vec<_>>())
}

pub fn hair(t: Theme) -> El {
    el().w_full().h(1.0).fill(t.hair)
}

pub fn scroll(key: &'static str, body: El) -> El {
    col().key(key).w_full().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge().child(body)
}
