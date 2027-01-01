//! Where something can be put that isn't on the screen: a tray that comes up while it is held. On a phone it has the
//! folders for a note, because they are on another screen. For a task it has the next days, on every screen.

use rune::{Color, Edge, El, Spring, SpringPair, Transition, Tx, col, el, icon, row, text};

use crate::app::App;
use crate::apps::{Id, calendar, tasks};
use crate::drag::{self, What};
use crate::library::{Scope, Undo};
use crate::phone::Stop;
use crate::theme::{self, Theme};
use crate::{icons, shelf, ui, when};

/// What a tile stands for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tile {
    Place(Scope),
    /// The Inbox of a space, when there are several.
    Space(crate::spaces::Id),
    /// Days since 1970, or no day at all.
    Day(Option<i32>),
}

pub const KEY: &str = "tray";
const TILE: f32 = 48.0;
const DAY: f32 = 56.0;

/// Which tray belongs to what is held now.
pub fn wanted(s: &App) -> bool {
    match s.hand.as_ref().filter(|h| !h.still).map(|h| h.what) {
        // A calendar has the days itself.
        Some(What::Task(_)) => !calendar::on_page(s),
        Some(What::Note(_)) => s.in_app(Id::Tasks) || s.phone.get() && matches!(s.trail.here(), Stop::Home | Stop::List(_)),
        _ => false,
    }
}

fn days(s: &App) -> bool {
    match s.hand.as_ref().map(|h| h.what) {
        Some(What::Task(_)) => true,
        // A card among the tasks.
        Some(What::Note(_)) => s.in_app(Id::Tasks),
        _ => false,
    }
}

fn tiles(s: &App) -> Vec<(String, Tile, String, usize)> {
    if days(s) {
        let today = s.wall().day();
        return (0..7).map(|n| (format!("drop-day{n}"), Tile::Day(Some(today + n)), String::new(), 0)).chain([("drop-day-none".into(), Tile::Day(None), "No date".into(), 0)]).collect();
    }
    let all = s.shown_spaces();
    let mut out = Vec::new();
    for x in &all {
        let (key, tile, name) = if all.len() > 1 {
            (format!("drop-{}", shelf::name_key(*x)), Tile::Space(*x), format!("Inbox, {}", s.space_name(*x)))
        } else {
            ("drop-inbox".into(), Tile::Place(Scope::Inbox), "Inbox".into())
        };
        out.push((key, tile, name, 0));
        // Also the folders of those that are closed: nothing can be opened with a note in the hand.
        out.extend(s.tree_of(*x, true).into_iter().map(|(id, depth)| (format!("drop-folder{id:x}"), Tile::Place(Scope::Folder(id)), s.folder_name(Some(id)).to_owned(), depth)));
    }
    out.push(("drop-trash".into(), Tile::Place(Scope::Trash), "Trash".into(), 0));
    out
}

/// The tile with this key.
fn tile(s: &App, key: &str) -> Option<Tile> {
    key.starts_with("drop-").then(|| tiles(s).into_iter().find(|t| t.0 == key).map(|t| t.1)).flatten()
}

fn now(s: &App) -> Option<Tile> {
    s.drop_day.map(Tile::Day).or(s.drop_on.map(Tile::Place)).or(s.drop_space.map(Tile::Space))
}

/// Finds the tile under the pointer.
pub fn over(x: f32, y: f32, tx: &mut Tx) {
    tx.elements_at_in(KEY, x, y, move |s: &mut App, hit, tx| {
        let was = now(s);
        // It may have come up right under the finger, which hasn't chosen anything by that.
        let near = s.hand.as_ref().and_then(|h| h.finger).is_some_and(|f| (x - f[0]).hypot(y - f[1]) < 28.0);
        let to = hit.iter().find_map(|p| tile(s, p.key.as_deref()?)).filter(|_| !near);
        (s.drop_on, s.drop_space, s.drop_day, s.lingers) = (None, None, None, None);
        match to {
            Some(Tile::Place(p)) => s.drop_on = Some(p),
            Some(Tile::Space(x)) => s.drop_space = Some(x),
            Some(Tile::Day(d)) => s.drop_day = Some(d),
            None => {}
        }
        if to != was && to.is_some() {
            tx.haptic(rune::Haptic::Selection);
        }
        drag::landed(s, [x, y], tx);
    });
}

/// A task gets the day it was dropped on. How it comes back stays as it is: only this time is another day.
pub fn put_day(s: &mut App, block: u64, day: Option<i32>, hour: Option<Option<u16>>, tx: &mut Tx) {
    let Some(note) = s.apps.tasks.all.iter().find(|t| t.data.id == block).map(|t| t.note) else { return };
    let Some(was) = tasks::plan_of(s, note, block) else { return };
    if was.due(s.wall().day()) == day && hour.is_none_or(|h| h == was.minute) {
        return;
    }
    s.replan(note, block, tx, |p| {
        p.day = day;
        if let Some(h) = hour { p.minute = h }
        if day.is_none() { (p.minute, p.every) = (None, None) }
    });
    if tasks::plan_of(s, note, block) != Some(was) {
        let words = match (day, hour.flatten()) {
            (Some(d), Some(m)) => format!("Moved to {}", when::date_words(when::Date { day: d.into(), minute: Some(m) }, when::today(s.offset))),
            _ => moved(s, day),
        };
        s.say(words, Some(Undo::Task { note, block, plan: was }), tx);
    }
}

/// The same for a card of a board.
pub fn put_card_day(s: &mut App, id: u64, day: Option<i32>, tx: &mut Tx) {
    let Some(h) = s.note(id) else { return };
    if !s.may_edit(h) { return s.refuse() }
    let date = day.map(|d| when::Date { day: i64::from(d), minute: h.date.and_then(|d| d.minute) });
    if h.date == date { return }
    let was = s.place(id, |h| h.date = date);
    let words = moved(s, day);
    s.say(words, was.map(|w| Undo::notes(vec![w])), tx);
}

fn moved(s: &App, day: Option<i32>) -> String {
    match day {
        Some(d) => match d - s.wall().day() {
            0 => "Moved to today".into(),
            1 => "Moved to tomorrow".into(),
            _ => format!("Moved to {}", when::day_words(i64::from(d), i64::from(s.wall().day()))),
        },
        None => "It has no date now".into(),
    }
}

pub fn view(s: &App, t: Theme, win: (f32, f32)) -> Option<El> {
    if !wanted(s) {
        return None;
    }
    let on = now(s);
    let shade = Color::BLACK.alpha(if t.dark { 0.5 } else { 0.14 });
    let mark = |e: El, tile: &Tile| if on == Some(*tile) { e.fill(t.chosen).border(1.5, t.ink) } else { e.fill(t.paper).border(1.0, t.line) };
    let come = Transition::move_edge(Edge::Bottom).springs(SpringPair::new(Spring::new(0.32, 0.0), Spring::new(0.24, 0.0)));
    let safe = s.room.get().bottom;
    // The box of a phone goes from edge to edge, and what is in it stays beside the camera.
    let side = if t.phone { (t.room.left, t.room.right) } else { (0.0, 0.0) };
    let all = tiles(s);
    if days(s) {
        let today = s.wall().day();
        let name = |tile: &Tile| -> (String, String) {
            let Tile::Day(Some(d)) = tile else { return ("No date".into(), String::new()) };
            let day = i64::from(*d);
            let first = match d - today { 0 => "Today".into(), 1 => "Tomorrow".into(), _ => when::DAYS[when::weekday(day)][..3].to_owned() };
            let (_, m, n) = when::date(day);
            (first, format!("{n} {}", &when::month_name(m)[..3]))
        };
        let one = |(key, tile, ..): &(String, Tile, String, usize)| {
            let (a, b) = name(tile);
            mark(col().key(key.clone()).grow(1.0).min_w(0.0).h(DAY).radius(9.0).center().gap(1.0).label(format!("{a} {b}").trim_end().to_owned()), tile)
                .child(text(a).font(theme::UI_ON).color(t.ink).truncate()).children((!b.is_empty()).then(|| ui::small(t, b)))
        };
        // Two rows of four under a thumb, one row under a mouse.
        let (w, h, body) = if t.phone {
            let mut rows = col().w_full().gap(8.0);
            for r in all.chunks(4) { rows = rows.child(row().w_full().gap(8.0).children(r.iter().map(one))) }
            (win.0, 2.0 * DAY + 8.0 + 26.0 + safe, rows)
        } else {
            ((s.pane.get() - 48.0).min(760.0), DAY + 26.0, row().w_full().gap(8.0).children(all.iter().map(one)))
        };
        let left = if t.phone { 0.0 } else { win.0 - t.room.right - s.pane.get() + (s.pane.get() - w) / 2.0 };
        let up = if t.phone { 0.0 } else { 18.0 + safe };
        return Some(el().key("tray-box").absolute(left, win.1 - h - up).w(w).h(h).pl(13.0 + side.0).pr(13.0 + side.1).pt(13.0).fill(t.lift).border(1.0, t.line).shadow(8.0, 30.0, shade).radius(if t.phone { 18.0 } else { 14.0 }).transition(come)
            .role("group").label("Drop it on a day").child(col().key(KEY).w_full().child(body)));
    }
    let one = |(key, tile, name, depth): &(String, Tile, String, usize)| {
        let (pic, tint) = match tile {
            Tile::Place(Scope::Trash) => (&icons::TRASH, None),
            Tile::Place(Scope::Folder(f)) => (s.folder_icon(*f), s.folder(*f).and_then(|f| f.color.as_deref()).and_then(rune::hex)),
            _ => (&icons::INBOX, None),
        };
        let tile = mark(row().key(key.clone()).w_full().h(TILE - 6.0).px(12.0).gap(11.0).items_center().radius(9.0).label(name.clone()), tile)
            .child(icon(pic, 18.0).color(tint.unwrap_or(t.ink))).child(text(name.clone()).font(t.ui()).color(t.ink).min_w(0.0).truncate());
        el().w_full().pl(*depth as f32 * 16.0).child(tile)
    };
    let need = all.len() as f32 * TILE + 24.0 + safe;
    let h = need.min(win.1 * 0.52);
    Some(el().key("tray-box").absolute(0.0, win.1 - h).w(win.0).h(h).fill(t.lift).border(1.0, t.line).shadow(8.0, 30.0, shade).radius(18.0).transition(come).role("group").label("Drop it in a folder")
        .child(col().key(KEY).w_full().h(h).pl(13.0 + side.0).pr(13.0 + side.1).pt(13.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(col().w_full().gap(6.0).pb(11.0 + safe).children(all.iter().map(one)))))
}

/// On its page, a task is being held.
pub fn holds(s: &App, block: u64) -> bool {
    s.in_app(Id::Tasks) && s.hand.as_ref().is_some_and(|h| h.what == What::Task(block))
}
