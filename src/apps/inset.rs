//! A board, a month or a drawing inside a note. It is a block that says which app draws it and of what, and shows the
//! same notes and canvases as the page of the app.

use std::collections::HashMap;

use rune::{Cursor, El, Key, KeyEvent, Tx, col, el, icon, row, text};

use super::canvas::{Canvas, view as canvas_view};
use super::{Id, On, Page, calendar, kanban, lanes, shop, tool};
use crate::app::App;
use crate::doc::{Block, Kind, new_id};
use crate::library::Undo;
use crate::list::lit;
use crate::menu::{item, line};
use crate::popup::{self, At, Menu, act};
use crate::store::Write;
use crate::theme::{self, Theme};
use crate::{carry, clip, editor, icons, logos, pictures, ui};
use crate::ui::SoftEdge;

/// What a block shows: a folder in Kanban or Calendar, where 0 is all of them, or a canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Inset {
    pub app: Id,
    pub of: u64,
}

impl Inset {
    pub fn write(self) -> String {
        format!("app {} {:x}", self.app.info().key, self.of)
    }

    pub fn read(s: &str) -> Option<Inset> {
        let (app, of) = s.split_once(' ')?;
        let app = Id::read(app).filter(|a| matches!(a, Id::Kanban | Id::Calendar | Id::Canvas))?;
        Some(Inset { app, of: u64::from_str_radix(of, 16).ok()? })
    }

    pub fn folder(self) -> Option<u64> {
        (self.of != 0).then_some(self.of)
    }

    /// As words, where nothing can be drawn.
    pub fn words(self, name: Option<&str>) -> String {
        name.map_or(self.app.info().name.to_owned(), |n| format!("{}, {n}", self.app.info().name))
    }
}

/// A new one for the open note. A canvas is only made when somebody draws on it.
pub fn new(s: &App, app: Id) -> Kind {
    let folder = s.open.as_ref().and_then(|h| h.folder);
    Kind::Inset(Inset { app, of: if app == Id::Canvas { new_id() } else { folder.unwrap_or(0) } })
}

pub fn get(s: &App, block: u64) -> Option<Inset> {
    if let Kind::Inset(x) = s.doc.get(block)?.kind { Some(x) } else { None }
}

/// The folder that a board or a month is of: on its page, or in this block of the note.
pub fn folder_of(s: &App, block: Option<u64>, app: Id) -> Option<u64> {
    match block {
        None => s.app_folder(app),
        Some(b) => get(s, b).and_then(Inset::folder),
    }
}

fn name(s: &App, x: Inset) -> Option<String> {
    match (x.app, x.folder()) {
        (Id::Canvas, _) => s.apps.canvas.all.iter().find(|c| c.id == x.of).map(|c| c.name.clone()),
        (_, None) => Some("All folders".into()),
        (_, Some(f)) => s.folder(f).map(|f| f.name.clone()),
    }
}

// Drawing.

const HEAD: f32 = 42.0;
/// The smallest row of a month that has room for two notes.
const WEEK: f32 = 84.0;
const LANE: f32 = 158.0;

pub fn key(block: u64) -> String {
    pictures::key(block)
}

/// What it will be about as high as, before it was drawn.
pub fn height(s: &App, t: Theme, x: Inset) -> f32 {
    if !s.has_app(x.app) {
        return 70.0;
    }
    if x.app != Id::Canvas && name(s, x).is_none() {
        return HEAD + 2.0 + NOTHING;
    }
    HEAD + 2.0 + match x.app {
        Id::Calendar => 30.0 + 5.0 * WEEK,
        Id::Canvas => s.apps.canvas.seen(x.of).and_then(|c| canvas_view::tall(c, pictures::column(s, t) - 2.0)).unwrap_or(NOTHING),
        _ => 340.0,
    }
}

const NOTHING: f32 = 128.0;

pub fn view(s: &App, t: Theme, i: usize, b: &Block, x: Inset) -> El {
    let (id, w) = (b.id, pictures::column(s, t) - 2.0);
    let (on, writes) = (s.picked == Some(id), !s.reads());
    let info = x.app.info();
    let of = name(s, x);
    let covered = s.doc.covered(i).is_some();
    let hold = col().key(key(id)).w_full().radius(10.0).clip_corners([10.0; 4]).fill(if covered { t.selection } else { t.paper }).border(if on { 2.0 } else { 1.0 }, if on { t.ink } else { t.line })
        .focusable(true).role("group").label(x.words(of.as_deref())).on_key(move |s: &mut App, ev, tx| on_key(s, id, ev, tx));
    if !s.has_app(x.app) {
        let add = || ui::outline(t, format!("inset-get{id:x}"), "Add it").on_press(move |s: &mut App, tx: &mut Tx| shop::offer(s, x.app, tx));
        let head = row().w_full().px(14.0).py(14.0).gap(12.0).items_center().cursor(Cursor::Pointer).on_press(move |s: &mut App, tx: &mut Tx| pictures::pick(s, id, tx))
            .children((w >= 200.0).then(|| icon(info.logo, 34.0)))
            .child(col().grow(1.0).min_w(0.0).child(text(info.name).font(theme::UI_STRONG).color(t.ink)).child(text(format!("This block needs the {} app.", info.name)).font(theme::UI).color(t.soft).w_full().wrap()))
            .children((writes && w >= 300.0).then(add));
        // Under the words where there is no room beside them.
        return hold.child(if writes { carry::source(t, head, id) } else { head }).children((writes && w < 300.0).then(|| row().px(14.0).pb(14.0).child(add())));
    }
    // Which folder or canvas it is, and the way to another.
    let words = of.clone().unwrap_or_else(|| if x.app == Id::Canvas { "Drawing".into() } else { "A folder that is gone".into() });
    let which = {
        let k = format!("inset-of{id:x}");
        let open = matches!(&s.menu, Some(Menu::Inset { block, .. }) if *block == id);
        let shown = text(words.clone()).font(theme::UI_STRONG).color(t.ink).min_w(0.0).truncate();
        let r = row().h(t.tap(28.0)).px(7.0).gap(3.0).items_center().radius(6.0).min_w(0.0).shrink();
        if writes {
            lit(r.key(k.clone()).hover_fill(t.wash).role("button").label(format!("{}, {words}", if x.app == Id::Canvas { "Canvas" } else { "Folder" })).focusable(true).focus_ring(2.0, 0.0, t.ink)
                .on_press(move |s: &mut App, tx: &mut Tx| popup::open(s, Menu::Inset { block: id, at: At::Key(k.clone()) }, tx)).child(shown).child(icon(&icons::DOWN, 14.0).color(t.soft)), open, t)
        } else {
            r.child(shown)
        }
    };
    let by = s.apps.turned.get(&id).copied().unwrap_or(0);
    let small = w < 460.0;
    let nav = (x.app == Id::Calendar).then(|| {
        let turn = |k: &str, i, words, by: i64| tool(format!("{k}{id:x}"), i, words, t).on_press(move |s: &mut App| *s.apps.turned.entry(id).or_default() += by);
        row().gap(1.0).items_center().children((w >= 200.0).then(|| text(calendar::month_name(s, by, small).chars().take(if w < 330.0 { 3 } else { 99 }).collect::<String>()).font(theme::UI).color(t.soft).px(6.0)))
            .children(writes.then(|| turn("inset-prev", &icons::BACK, "Previous month", -1))).children(writes.then(|| turn("inset-next", &icons::CHEV, "Next month", 1)))
    });
    let button = |k: String, name: &'static str| el().key(k).h(t.tap(28.0)).px(9.0).radius(6.0).center().hover_fill(t.wash).press_fill(t.chosen).role("button").label(format!("{name} {}", info.name)).focusable(true)
        .focus_ring(2.0, 0.0, t.ink).preserve_focus_on_press(true).child(text(name).font(theme::UI).color(t.soft));
    let head = row().key("inset-head").w_full().h(HEAD).pl(12.0).pr(6.0).gap(4.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.hair).cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| pictures::pick(s, id, tx)).on_double_press(move |s: &mut App, tx: &mut Tx| open(s, id, tx))
        .child(icon(info.logo, 18.0)).child(row().grow(1.0).min_w(0.0).child(which)).children(nav)
        .children((writes && w >= if x.app == Id::Calendar { 360.0 } else { 200.0 } && (of.is_some() || x.app == Id::Canvas)).then(|| button(format!("inset-open{id:x}"), "Open").on_press(move |s: &mut App, tx: &mut Tx| open(s, id, tx))))
        .children((on && writes).then(|| tool(format!("inset-remove{id:x}"), &icons::TRASH, "Remove block", t).preserve_focus_on_press(true).on_press(move |s: &mut App, tx: &mut Tx| remove(s, id, tx))));
    let place = On { block: Some(id), live: writes };
    let body = match x.app {
        Id::Kanban | Id::Calendar if of.is_none() => col().w_full().h(NOTHING).center().child(text("This folder is gone. Choose another one above.").font(theme::UI).color(t.soft)),
        Id::Kanban => {
            let b = kanban::board(s, x.folder());
            let n = b.lanes.len() as f32;
            let lane = ((w - 16.0 - (n - 1.0) * 6.0) / n).floor().clamp(LANE, 300.0);
            el().key(format!("inset-body{id:x}")).w_full().scroll_x().child(lanes::draw(s, t, &lanes::of_notes(s, &b), lane, place).px(8.0).py(8.0))
        }
        Id::Calendar => {
            let all = calendar::days(s, x.folder(), calendar::first_day(s, by));
            // Narrower than this, the days would lie on each other.
            el().key(format!("inset-body{id:x}")).w_full().scroll_x().child(calendar::grid(s, t, &all, (if t.phone { w } else { w.max(308.0) }, calendar::TALL), 0, calendar::Sheet::after(s, by, place)))
        }
        _ => drawing(s, t, id, x.of, w, writes),
    };
    hold.child(if writes { carry::source(t, head, id) } else { head }).child(body)
}

fn drawing(s: &App, t: Theme, id: u64, canvas: u64, w: f32, writes: bool) -> El {
    let seen = s.apps.canvas.seen(canvas);
    let there = s.apps.canvas.all.iter().any(|c| c.id == canvas);
    let e = el().key(format!("inset-body{id:x}")).w_full();
    if let Some((c, h)) = seen.filter(|_| there).and_then(|c| Some((c, canvas_view::tall(c, w)?))) {
        return e.h(h).cursor(Cursor::Pointer).on_press(move |s: &mut App, tx: &mut Tx| pictures::pick(s, id, tx)).on_double_press(move |s: &mut App, tx: &mut Tx| open(s, id, tx))
            .child(canvas_view::shown(s, t, c, [w, h], 24.0));
    }
    // Still being read.
    if there && seen.is_none() {
        return e.h(NOTHING);
    }
    e.child(col().w_full().h(NOTHING).center().gap(12.0).child(text("There is no drawing here yet").font(theme::UI).color(t.soft))
        .children(writes.then(|| ui::outline(t, format!("inset-draw{id:x}"), "Draw").on_press(move |s: &mut App, tx: &mut Tx| open(s, id, tx)))))
}

// What can be done with one.

fn on_key(s: &mut App, id: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.picked != Some(id) {
        return false;
    }
    match (ev.edit_command(), &ev.key) {
        (Some('x'), _) | (None, Key::Backspace | Key::Delete) if s.reads() => {}
        (Some(c @ ('c' | 'x')), _) => {
            let Some(d) = s.doc.get(id).map(Block::data) else { return false };
            tx.copy_rich(clip::content(&[d]));
            if c == 'x' { remove(s, id, tx) } else { s.say("Block copied", None, tx) }
        }
        (None, Key::Backspace | Key::Delete) => remove(s, id, tx),
        _ if ev.is_command('o') => open(s, id, tx),
        // There are no words in it to write.
        (None, Key::Text(k)) if matches!(k.as_str(), "i" | "a") => {}
        (None, Key::Text(k)) if matches!(k.as_str(), "x" | "d") && crate::vim::on(s) && !s.reads() => remove(s, id, tx),
        _ => return pictures::on_key(s, id, ev, tx),
    }
    true
}

fn remove(s: &mut App, id: u64, tx: &mut Tx) {
    s.picked = None;
    s.doc.remove(id, tx.clock());
    editor::after(s, None, tx);
    s.say("Block removed", Some(Undo::Words), tx);
}

/// Opens the page of the app, on the same folder or canvas.
pub fn open(s: &mut App, id: u64, tx: &mut Tx) {
    let Some(x) = get(s, id) else { return };
    match x.app {
        Id::Canvas => {
            if !s.apps.canvas.all.iter().any(|c| c.id == x.of) {
                let name = Some(s.doc.title().trim()).filter(|n| !n.is_empty()).unwrap_or("Drawing").to_owned();
                let pos = s.apps.canvas.all.iter().map(|c| c.pos).fold(0.0, f64::max) + 1.0;
                // It is where its note is, so whoever is let into the folder has both.
                let (space, folder) = s.open.as_ref().map_or((None, None), |h| (h.space, h.folder));
                let folder = folder.filter(|f| s.folder(*f).is_some() && s.may_add(space, Some(*f)));
                let c = Canvas { id: x.of, name, space, folder, pos };
                s.saver.write(Write::Canvas(c.clone()));
                s.apps.canvas.all.push(c);
            }
            super::canvas::go(s, x.of, None, tx);
        }
        app => match x.folder().filter(|f| s.folder(*f).is_some()) {
            Some(f) => super::show_in(s, app, f, tx),
            None => {
                if app == Id::Kanban {
                    s.show_folder(app, None);
                }
                s.visit(Page::One(app), tx);
            }
        },
    }
}

fn show(s: &mut App, block: u64, of: u64, tx: &mut Tx) {
    let Some(x) = get(s, block) else { return };
    s.doc.set_held(block, Kind::Inset(Inset { of, ..x }), tx.clock());
    s.changed(tx);
}

/// The folders or the canvases that a block can show.
pub fn menu(s: &App, t: Theme, block: u64) -> Option<El> {
    let x = get(s, block)?;
    if x.app != Id::Canvas {
        return Some(super::folders_menu(s, t, x.folder(), move |s, to, tx| show(s, block, to.unwrap_or(0), tx)));
    }
    let rows: Vec<El> = s.shown_spaces().into_iter().flat_map(|space| s.canvases_in(space)).map(|c| {
        let id = c.id;
        let r = item(format!("in{id:x}"), &logos::CANVAS, c.name.clone(), t).el().focusable(true).on_press(move |s: &mut App, tx: &mut Tx| {
            popup::close(s, tx);
            show(s, block, id, tx);
        });
        let r = r.children(c.folder.map(|f| rune::text(s.folder_name(Some(f)).to_owned()).font(crate::theme::UI_SMALL).color(t.soft).max_w(110.0).truncate()));
        if x.of == id { r.child(icon(&icons::CHECK, 15.0).color(t.soft)) } else { r }
    }).collect();
    let any = !rows.is_empty();
    Some(popup::list(t, "Canvas").w(260.0)
        .children(any.then(|| col().key("in-list").w_full().max_h(340.0).scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge().child(col().w_full().children(rows))))
        .children(any.then(|| line(t)))
        .child(act("in-new", &icons::PLUS, "New canvas", t, move |s, tx| {
            show(s, block, new_id(), tx);
            open(s, block, tx);
        })))
}

/// The block of the note under the pointer that shows notes, and what a dragged one would do there.
pub fn aim(s: &mut App, note: u64, x: f32, y: f32, all: &[rune::ElementInfo]) -> bool {
    let blocks: HashMap<String, (u64, Option<Inset>)> = s.doc.blocks().iter().filter_map(|b| match b.kind { Kind::Inset(x) => Some((key(b.id), (b.id, Some(x)))), Kind::Plug => Some((key(b.id), (b.id, None))), _ => None }).collect();
    let on = all.iter().filter(|e| !e.exiting).find_map(|e| {
        let r = e.visible;
        (x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]).then(|| blocks.get(e.key.as_deref()?)).flatten()
    });
    let Some((id, inset)) = on.copied() else { return false };
    let Some(inset) = inset else {
        // A board or a month that a plugin drew takes what is on it.
        s.apps.over = Some(id);
        return if calendar::has(s, id, note) { calendar::aim(s, x, y, all) } else { lanes::has(s, id, note) && lanes::aim(s, note, x, y, all) };
    };
    // Only what the block shows can be moved in it.
    if !s.has_app(inset.app) || !s.notes_in(inset.folder()).any(|h| h.id == note) {
        return false;
    }
    s.apps.over = Some(id);
    match inset.app {
        Id::Kanban => lanes::aim(s, note, x, y, all),
        Id::Calendar => calendar::aim(s, x, y, all),
        _ => false,
    }
}

/// The canvases that the open note shows and nobody read yet.
pub fn wanted(s: &App) -> Vec<u64> {
    if !s.in_notes() || !s.has_app(Id::Canvas) {
        return Vec::new();
    }
    let all = &s.apps.canvas.all;
    s.doc.blocks().iter().filter_map(|b| match b.kind {
        Kind::Inset(x) if x.app == Id::Canvas && s.apps.canvas.unread(x.of) && all.iter().any(|c| c.id == x.of) => Some(x.of),
        _ => None,
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_reads_back_as_it_was_written() {
        for x in [Inset { app: Id::Kanban, of: 0 }, Inset { app: Id::Calendar, of: 42 }, Inset { app: Id::Canvas, of: u64::MAX }] {
            assert_eq!(x.write().strip_prefix("app ").and_then(Inset::read), Some(x));
        }
        assert_eq!(["kanban", "tasks 1", "kanban x", "later 1", ""].map(Inset::read), [None; 5]);
    }
}
