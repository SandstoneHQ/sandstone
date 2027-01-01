//! Things dragged inside the window: a note to a folder, a folder to another place, a part of a note to another
//! place in it.
//!
//! Rune can also hand such drags to the desktop, so that they reach other windows. We don't use that. On some Linux
//! desktops letting go gives the window the keyboard back before the drop arrives, and the drag ends as if the
//! person had gone elsewhere.

use std::time::Duration;

use rune::{Color, Drag, El, Haptic, ImpactStrength, Phase, PointerKind, Tx, el, text};

use crate::app::App;
use crate::apps::{Drop, calendar, inset, lanes};
use crate::doc::Kind;
use crate::popup::{self, At, Menu};
use crate::phone::Stop;
use crate::{carry, picks, planned, shelf, tray};
use crate::library::Scope;
use crate::theme::{self, Theme};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Note(u64),
    Canvas(u64),
    /// The block whose handle it is.
    Block(u64),
    Folder(u64),
    Section(u64),
    /// A checkbox on the page of all tasks.
    Task(u64),
    /// Something in the drawing of a plugin.
    Plug(u64),
}

/// What the pointer carries.
#[derive(Clone, Debug)]
pub struct Hand {
    pub what: What,
    /// Of an event in a month: the day on which that time of it begins, and the one it was taken from.
    pub time: Option<(i64, i64)>,
    pub words: String,
    pub at: [f32; 2],
    /// How far right of where it began.
    pub dx: f32,
    /// Where that was, and how far under its upper edge it was taken, as soon as that is known.
    pub from: [f32; 2],
    pub grab: Option<f32>,
    /// It was let go, and lands as soon as the place under it is known.
    pub down: bool,
    /// A finger holds it and hasn't moved yet. Letting go now opens its menu.
    pub still: bool,
    /// Where a finger took it. A mouse has none.
    pub finger: Option<[f32; 2]>,
    /// When the page under it was last moved, near an edge.
    pub rolled: f64,
    /// Before this a board doesn't go on to its next column.
    pub turned: f64,
}

/// How long a finger rests on something before it is in the hand.
const HOLD: Duration = Duration::from_millis(380);
/// So near to the edge of a page the page moves, and that fast at the edge itself, in a second.
const EDGE: f32 = 72.0;
const FAST: f32 = 900.0;
/// So long a board rests at a column before it goes on to the next one.
const TURN: f64 = 0.8;

/// How far the pointer goes before a press is a drag. Rune doesn't click after this much either.
const FAR: f32 = 5.0;

/// Makes `e` something that can be dragged. `words` are shown at the pointer.
pub fn source(t: Theme, e: El, what: What, words: impl Fn(&App) -> String + 'static) -> El { source_at(t, e, what, None, words) }

/// The same for something in a month: the day on which it begins, and the one it was taken from.
pub fn source_at(t: Theme, e: El, what: What, time: Option<(i64, i64)>, words: impl Fn(&App) -> String + 'static) -> El {
    let words = std::rc::Rc::new(words);
    let name = words.clone();
    // A finger that moves is scrolling, so it rests on something first to take it.
    let e = e.long_press_delay(HOLD).on_long_press_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| held(s, d, what, time, &*name, tx));
    if t.phone {
        return e;
    }
    let e = e.long_press_pointer_kinds([PointerKind::Touch, PointerKind::Pen]);
    // On a larger touch screen it scrolls up and down, and takes the thing along to the side.
    e.touch_drag_axis(true).on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| {
        let at = d.window_point();
        match d.phase {
            Phase::Up if d.cancelled() => return stop(s),
            Phase::Up => match &mut s.hand {
                Some(h) => (h.down, h.at, h.dx) = (true, at, d.dx),
                None => return tx.live_only(),
            },
            Phase::Move => match &mut s.hand {
                Some(h) => (h.at, h.dx) = (at, d.dx),
                None if d.dx.hypot(d.dy) < FAR => return tx.live_only(),
                None => s.hand = Some(Hand { what, time, words: words(s), at, dx: d.dx, from: [at[0] - d.dx, at[1] - d.dy], grab: None, down: false, still: false, finger: None, rolled: 0.0, turned: 0.0 }),
            },
            Phase::Down => return tx.live_only(),
        }
        look(s, tx);
    })
}

/// The same with a finger that rested on it.
fn held(s: &mut App, d: &mut Drag, what: What, time: Option<(i64, i64)>, words: &dyn Fn(&App) -> String, tx: &mut Tx) {
    let at = d.window_point();
    match d.phase {
        Phase::Down => {
            tx.haptic(Haptic::Impact(ImpactStrength::Medium));
            s.hand = Some(Hand { what, time, words: words(s), at, dx: 0.0, from: at, grab: None, down: false, still: true, finger: Some(at), rolled: 0.0, turned: 0.0 });
        }
        Phase::Move => {
            let Some(h) = &mut s.hand else { return tx.live_only() };
            if h.still && d.dx.hypot(d.dy) < FAR { return tx.live_only() }
            (h.still, h.at, h.dx) = (false, at, d.dx);
            look(s, tx);
        }
        Phase::Up if d.cancelled() => stop(s),
        Phase::Up => {
            let Some(h) = &mut s.hand else { return tx.live_only() };
            if h.still {
                stop(s);
                return menu(s, what, At::Point(at), tx);
            }
            (h.down, h.at, h.dx) = (true, at, d.dx);
            look(s, tx);
        }
    }
}

/// What a finger gets that rested on something and went away again.
fn menu(s: &mut App, what: What, at: At, tx: &mut Tx) {
    match what {
        What::Note(id) if s.with_list() && !(s.phone.get() && s.trail.here() == Stop::Home) => picks::note_menu(s, id, at, tx),
        What::Note(id) => popup::open(s, Menu::Note { id, at }, tx),
        What::Canvas(id) => popup::open(s, Menu::Canvas { id, at }, tx),
        What::Folder(id) => picks::menu(s, id, at, tx),
        What::Section(id) => popup::open(s, Menu::Section { id, at }, tx),
        What::Block(id) => if let Some(note) = s.open.as_ref().map(|h| h.id).filter(|_| s.doc.plan(id).is_some() && !s.reads()) { planned::open(s, note, id, at, tx) },
        What::Plug(_) => {}
        What::Task(id) => if let Some(note) = s.apps.tasks.all.iter().find(|t| t.data.id == id).map(|t| t.note) { planned::open(s, note, id, at, tx) },
    }
}

/// The page that is under the pointer and can move.
fn page(s: &App, h: &Hand) -> &'static str {
    if tray::wanted(s) && s.phone.get() { return tray::KEY }
    if s.phone.get() {
        if s.peek.is_some() { return "page" }
        return match s.trail.here() { Stop::Home => "home", Stop::App(_) => crate::apps::SCROLL, Stop::Note(_) => "page", Stop::List(_) => "list-scroll" };
    }
    match h.what {
        What::Folder(_) | What::Section(_) => "side-scroll",
        _ if s.side_shown.get() && h.at[0] < s.shown_widths.get().side => "side-scroll",
        _ if s.in_notes() => "page",
        _ => crate::apps::SCROLL,
    }
}

/// Moves the page while a finger holds something near its edge. For a mouse the pages do that themselves.
pub fn poll(s: &mut App, clock: f64, tx: &mut Tx) {
    let days = calendar::on_page(s);
    let Some(h) = s.hand.as_mut().filter(|h| !h.down && !h.still) else { return };
    let Some(from) = h.finger else { return };
    let past = (clock - h.rolled).clamp(0.0, 0.05) as f32;
    if past < 0.004 { return tx.wake_at(h.rolled + 0.004) }
    h.rolled = clock;
    // All of the days are on the screen.
    if matches!(h.what, What::Task(_)) && !days { return }
    let at = h.at;
    let key = s.hand.as_ref().map_or("page", |h| page(s, h));
    tx.read_layout(key, move |s: &mut App, r, tx| {
        let Some([x, y, w, tall]) = r.filter(|_| s.hand.as_ref().is_some_and(|h| h.at == at)) else { return tx.live_only() };
        // On a phone the bar with Search lies over the end of a page.
        let tall = if s.phone.get() && key != tray::KEY { tall - s.room.get().bottom - 40.0 } else { tall };
        let near = |far: f32| ((EDGE - far) / EDGE).clamp(0.0, 1.0);
        // Only in the direction somebody went, so that something picked up near an edge doesn't run away.
        let up = if at[1] < from[1] { near(at[1] - y) } else { 0.0 };
        let down = if at[1] > from[1] { near(y + tall - at[1]) } else { 0.0 };
        let dy = (down * down - up * up) * FAST * past;
        // A board goes on by a column at a time, and waits there for somebody to let go.
        if key == crate::apps::SCROLL && lanes::on_page(s) && dy.abs() < 0.01 {
            let side = if at[0] > from[0] && near(x + w - at[0]) > 0.35 { 1.0 } else if at[0] < from[0] && near(at[0] - x) > 0.35 { -1.0 } else { 0.0 };
            let Some(h) = s.hand.as_mut().filter(|_| side != 0.0) else { return tx.live_only() };
            if clock < h.turned { return tx.wake_at(h.turned) }
            h.turned = clock + TURN;
            tx.scroll_to_x(key, (s.app_at[0] + side * lanes::step(s, w)).max(0.0));
            tx.haptic(Haptic::Selection);
            tx.wake_at(clock + TURN);
            return look(s, tx);
        }
        if dy.abs() < 0.01 { return tx.live_only() }
        tx.scroll_by_f64(key, None, Some(f64::from(dy)));
        tx.request_poll();
        look(s, tx);
    });
}

fn stop(s: &mut App) {
    s.hand = None;
    s.carry = None;
    s.drop_on = None;
    (s.apps.drop, s.apps.over) = (None, None);
    (s.drop_space, s.drop_day) = (None, None);
    s.gap = None;
    s.lingers = None;
    s.plugs.over = None;
}

/// Finds what is under the pointer, also after the page scrolled below it.
pub fn look(s: &mut App, tx: &mut Tx) {
    let Some(h) = &s.hand else { return };
    let [x, y] = h.at;
    if tray::wanted(s) {
        return tray::over(x, y, tx);
    }
    match h.what {
        What::Task(_) if calendar::on_page(s) => tx.read_elements(move |s: &mut App, all, tx| {
            (s.apps.drop, s.apps.over) = (None, None);
            calendar::aim(s, x, y, all);
            landed(s, [x, y], tx);
        }),
        What::Task(_) => {}
        What::Plug(n) => tx.read_elements(move |s: &mut App, all, tx| {
            crate::plug::view::aim(s, n, x, y, all);
            landed(s, [x, y], tx);
        }),
        What::Block(id) => carry::over(s, id, x, y, tx),
        What::Folder(id) | What::Section(id) => {
            let dx = h.dx;
            shelf::over(s, id, x, y, dx, tx);
        }
        // On the page of an app, unless it is over the sidebar.
        What::Note(id) if !s.with_list() && (!s.side_shown.get() || x > s.shown_widths.get().side) => tx.read_elements(move |s: &mut App, all, tx| {
            (s.drop_on, s.drop_space, s.lingers, s.apps.drop, s.apps.over) = (None, None, None, None, None);
            if calendar::on_page(s) { calendar::aim(s, x, y, all); } else if lanes::on_page(s) { lanes::aim(s, id, x, y, all); }
            landed(s, [x, y], tx);
        }),
        // Over the note, which can have a board or a month in it.
        What::Note(id) if s.in_notes() && !s.picks.has_note(id) && x > s.shown_widths.get().side && s.doc.blocks().iter().any(|b| matches!(b.kind, Kind::Inset(_) | Kind::Plug)) => tx.read_elements(move |s: &mut App, all, tx| {
            (s.drop_on, s.drop_space, s.lingers, s.apps.drop, s.apps.over) = (None, None, None, None, None);
            inset::aim(s, id, x, y, all);
            landed(s, [x, y], tx);
        }),
        // The list has the folders in the open one.
        What::Note(_) | What::Canvas(_) => tx.elements_at_in(if !s.phone.get() && s.with_list() && (!s.side_shown.get() || x > s.shown_widths.get().side) { "list" } else { "side" }, x, y, move |s: &mut App, hit, tx| {
            s.apps.drop = None;
            let drawn = matches!(s.hand, Some(Hand { what: What::Canvas(_), .. }));
            let to = hit.iter().find_map(|p| scope(s, p.key.as_deref()?)).filter(|to| if drawn { matches!(to, Scope::Folder(_)) } else { *to != Scope::Trash || s.scope != Scope::Trash });
            s.drop_on = to;
            s.drop_space = if to.is_some() { None } else { hit.iter().find_map(|p| space(s, p.key.as_deref()?)) };
            shelf::linger(s, tx);
            landed(s, [x, y], tx);
        }),
    }
}

/// The place in the sidebar with this key, if a note can go there.
fn scope(s: &App, key: &str) -> Option<Scope> {
    match key {
        "side-inbox" => Some(Scope::Inbox),
        "side-trash" => Some(Scope::Trash),
        k => s.folders.iter().find(|f| k.strip_prefix("folder").or(k.strip_prefix("into")).is_some_and(|n| n == format!("{:x}", f.id))).map(|f| Scope::Folder(f.id)),
    }
}

/// The space with this name over its folders.
fn space(s: &App, key: &str) -> Option<crate::spaces::Id> {
    let all = s.shown_spaces();
    (all.len() > 1).then(|| all.into_iter().find(|x| shelf::name_key(*x) == key)).flatten()
}

/// Puts it down, if it was let go at `at`. What was found for a point before that may only come now, when the pointer is
/// somewhere else already, and doesn't count.
pub fn landed(s: &mut App, at: [f32; 2], tx: &mut Tx) {
    let Some(Hand { what, time, down: true, at: now, .. }) = s.hand else { return };
    if at != now {
        return;
    }
    let to = s.drop_on;
    match what {
        What::Block(_) => carry::dropped(s, tx),
        What::Folder(id) => shelf::dropped(s, id, tx),
        What::Task(id) => match (s.apps.drop.take(), s.drop_day) {
            (Some(Drop::Day(d)), _) => tray::put_day(s, id, i32::try_from(d).ok(), None, tx),
            (Some(Drop::Hour(d, m)), _) => tray::put_day(s, id, i32::try_from(d).ok(), Some(m), tx),
            (_, Some(day)) => tray::put_day(s, id, day, None, tx),
            _ => {}
        },
        What::Plug(n) => crate::plug::view::dropped(s, n, tx),
        What::Canvas(id) => match (to, s.drop_space) {
            (Some(Scope::Folder(f)), _) => {
                let space = s.folder(f).and_then(|f| f.space);
                s.move_canvas_to(id, space, Some(f), tx);
            }
            (_, Some(space)) => s.move_canvas_to(id, space, None, tx),
            _ => {}
        },
        What::Section(id) => if let Some(g) = s.gap { s.move_section(id, g.after) },
        What::Note(id) if s.drop_day.is_some() => if let Some(day) = s.drop_day { tray::put_card_day(s, id, day, tx) },
        What::Note(id) if s.apps.drop.is_some() => match s.apps.drop.take() {
            Some(Drop::Lane(i, before)) => lanes::put(s, s.apps.over, id, i, before, tx),
            Some(Drop::Day(d)) => crate::event::dropped(s, id, time, d, None, At::Point(at), tx),
            Some(Drop::Hour(d, m)) => crate::event::dropped(s, id, time, d, Some(m), At::Point(at), tx),
            None => {}
        },
        What::Note(id) if s.picks.has_note(id) => match to {
            Some(Scope::Trash) => picks::delete(s, tx),
            Some(Scope::Folder(f)) => {
                let space = s.folder(f).and_then(|f| f.space);
                picks::move_to(s, space, Some(f), tx);
            }
            Some(Scope::Inbox) => {
                let space = s.note(id).and_then(|h| h.space);
                picks::move_to(s, space, None, tx);
            }
            _ => if let Some(space) = s.drop_space { picks::move_to(s, space, None, tx) }
        },
        What::Note(id) => match to {
            Some(Scope::Inbox) => s.move_note(id, None, tx),
            Some(Scope::Folder(f)) => s.move_note(id, Some(f), tx),
            Some(Scope::Trash) => {
                if let Some((start, _)) = time { s.time = Some((id, start)) }
                crate::event::trash(s, id, At::Point(at), tx);
            }
            _ => if let Some(space) = s.drop_space { s.move_note_to(id, space, None, tx) }
        },
    }
    stop(s);
}

pub fn view(s: &App, t: Theme, win: (f32, f32)) -> Option<El> {
    // Over the hours of a week it is drawn where it would go.
    let h = s.hand.as_ref().filter(|_| !matches!(s.apps.drop, Some(Drop::Hour(_, Some(_)))))?;
    let [x, y] = h.at;
    // Above a finger, which would cover it.
    let (x, y) = if t.phone { ((x - 60.0).clamp(12.0 + t.room.left, (win.0 - 252.0 - t.room.right).max(12.0 + t.room.left)), (y - 62.0).max(s.room.get().top + 8.0)) } else { ((x + 14.0).min((win.0 - 252.0).max(0.0)), y + 12.0) };
    Some(el().key("hand").absolute(x, y).max_w(240.0).px(10.0).py(6.0).radius(8.0).fill(t.lift)
        .border(1.0, t.line).shadow(4.0, 14.0, Color::BLACK.alpha(if t.dark { 0.45 } else { 0.12 })).a11y_hidden()
        .child(text(h.words.clone()).font(theme::UI_SMALL).color(t.ink).truncate()))
}
