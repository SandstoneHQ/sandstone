//! Plugins on the screen: their page, their block in a note, their cards on the page of apps, and their place in the
//! sidebar.

use rune::{Align as Side, Color, Cursor, El, ElementInfo, Key, KeyEvent, TextEdit, Tx, col, el, icon, row, text, text_input};

use super::about::About;
use super::{At, From, Plug, again, open, our_list, split, tell, window};
use crate::app::App;
use crate::apps::{Page, calendar, lanes, people, table, tasks};
use crate::doc::{Block, Data, Kind, Pos};
use crate::drag::{self, What};
use crate::library::Undo;
use crate::list::{lit, tool};
use crate::menu::line;
use crate::pieces::draw::{self, Ears};
use crate::pieces::{self, Is, Piece, Row, Rows, Tint};
use crate::popup::{self, At as Hangs, Menu, act};
use crate::theme::{self, Theme};
use crate::{carry, editor, icons, pictures, side, ui};

const HEAD: f32 = 42.0;
/// Around a page, on each side.
const PAD: f32 = 28.0;
const WIDEST: f32 = 1060.0;

pub fn page_width(pane: f32, phone: bool) -> f32 {
    (pane - 2.0 * if phone { 20.0 } else { PAD }).clamp(120.0, WIDEST).round()
}

/// What of a page can be seen at once, under what is over it.
pub fn page_height(s: &App) -> f32 {
    let room = s.room.get();
    // On a phone the search is over the end of the page.
    (s.window.get().1 - room.top - if s.phone.get() { 62.0 + crate::phone::end(s) } else { 118.0 + room.bottom }).clamp(240.0, 2400.0).round()
}

/// The tile a plugin is known by.
pub fn tile(a: &About, size: f32) -> El {
    let c = a.color.map_or(Tint::Own([0x55, 0x65, 0x7a]), Tint::Own);
    let i = pieces::icon(&a.icon).unwrap_or(&icons::PLUG);
    // Like the logos of ours: white on a colour. On a light colour the sign is dark.
    let Tint::Own([r, g, b]) = c else { return el() };
    let light = (0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b)) > 186.0;
    el().size(size, size).radius(size * 0.23).center().fill(Color::srgb_u8(r, g, b)).shrink_by(0.0)
        .child(icon(i, size * 0.56).color(if light { Color::srgb_u8(0x16, 0x16, 0x16) } else { Color::WHITE }))
}

/// The words of every line that says something, without the signs of a list before them.
pub(crate) fn lines_of(text: &str) -> Vec<String> {
    if text.lines().take(2).count() < 2 { return Vec::new() }
    crate::clip::from_text(text).into_iter().map(|d| d.text.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()).take(MOST_LINES).collect()
}

/// So many things can be made with one paste.
const MOST_LINES: usize = 200;

/// Empties the fields that Return sends, once the plugin has what was in them.
fn cleared(s: &mut App, e: &Ear, what: &str) {
    let Some(p) = s.plugs.of(&e.id) else { return };
    let Some(piece) = p.drawn(e.at).map(|d| d.piece.clone()) else { return };
    let mut all = Vec::new();
    fields_in(&piece, &mut all);
    for f in all.into_iter().filter(|f| f.clears && f.press == what) {
        if let Some(x) = p.fields.get_mut(&(e.at, f.key.clone())) { let on = x.focused; *x = ui::typing(""); x.focused = on; }
    }
}

/// Hears what is pressed in a drawing, for one plugin in one place.
#[derive(Clone)]
pub struct Ear {
    pub id: String,
    pub at: At,
    /// It can only be looked at, such as in an older version of a note.
    pub deaf: bool,
    /// It is in a menu, which closes when something was chosen.
    pub menu: bool,
}

impl Ear {
    pub fn new(id: String, at: At, deaf: bool) -> Ear {
        Ear { id, at, deaf, menu: false }
    }

    /// The number of something that is dragged.
    pub fn num(&self, drag: &str) -> u64 {
        super::num(&format!("{}/{drag}", self.place()))
    }

    fn place(&self) -> String {
        format!("plug-{}-{}", self.id, self.at.map_or_else(|| "page".into(), |b| format!("{b:x}")))
    }

    fn may_read(&self, s: &App, note: u64) -> bool {
        s.note(note).is_some_and(|h| h.trashed.is_none() && s.note_level(&super::who(&self.id), h) >= crate::agents::Level::Read)
    }

    fn a_task(&self, s: &App, t: Theme, id: u64, level: u8, from: bool) -> El {
        s.apps.tasks.place(id).filter(|i| self.may_read(s, s.apps.tasks.all[*i].note)).map_or_else(el, |i| tasks::one(s, t, i, level, from, !self.deaf))
    }

    fn a_card(&self, s: &App, t: Theme, note: u64, from: bool) -> El {
        s.note(note).filter(|h| self.may_read(s, h.id)).map_or_else(el, |h| tasks::card(s, t, h, from, !self.deaf))
    }

    fn a_name(&self, s: &App, t: Theme, note: u64) -> El {
        if self.may_read(s, note) { tasks::name(s, t, note, !self.deaf) } else { el() }
    }

    fn a_row(&self, s: &App, t: Theme, r: &Rows, i: usize, w: f32) -> El {
        match r.all.get(i) {
            Some(Row::Task { id, level, from }) => self.a_task(s, t, *id, *level, *from),
            Some(Row::Todo { note, from }) => self.a_card(s, t, *note, *from),
            Some(Row::Name(id, above)) => col().w_full().pt(*above).child(self.a_name(s, t, *id)),
            Some(Row::Own(n)) => draw::view(s, t, &r.own[*n], w, self),
            None => el(),
        }
    }

    fn drops(&self) -> String {
        format!("{}:drop:", self.place())
    }

    pub fn field_key(&self, key: &str) -> String {
        format!("{}:field:{key}", self.place())
    }
}

impl Ears for Ear {
    fn pressed(&self, s: &mut App, what: &str, tx: &mut Tx) {
        if what.starts_with("https://") {
            let Some(p) = s.plugs.get(&self.id) else { return };
            let to = crate::dash::board::host(what);
            let known = p.from == From::Us || p.allowed.iter().any(|w| matches!(w, super::about::Want::Web(h) if crate::leave::belongs(to, h))) || crate::leave::belongs(to, crate::dash::board::host(&p.about.site));
            return crate::leave::go(s, &format!("plug {}", self.id), &p.about.name.clone(), what, known, tx);
        }
        if self.deaf { return }
        tell(s, &self.id, self.at, "press", &[("what", what)], tx.clock());
        cleared(s, self, what);
    }

    fn field(&self, s: &App, t: Theme, p: &Piece) -> El {
        let Is::Field { hint, icon: sign, .. } = &p.is else { return el() };
        let Some(e) = s.plugs.get(&self.id).and_then(|x| x.fields.get(&(self.at, p.key.clone()))) else { return el().h(38.0) };
        let (id, at, k) = (self.id.clone(), self.at, p.key.clone());
        let many = p.lines > 1;
        let mut f = text_input(e, theme::UI).key(self.field_key(&p.key)).grow(1.0).min_w(0.0).color(t.ink).caret(t.accent, t.selection)
            .placeholder(hint.clone(), t.soft).label(if hint.is_empty() { p.key.clone() } else { hint.clone() })
            .on_edit_opt(move |s: &mut App| s.plugs.all.iter_mut().find(|p| p.about.id == id)?.fields.get_mut(&(at, k.clone())));
        if p.plain { f = f.font(rune::TextStyle::new(if p.size > 0.0 { p.size } else { 14.0 }, if p.weight > 0.0 { p.weight } else { 450.0 }).lh(if p.size > 0.0 { p.size } else { 14.0 } * 1.42)) }
        let (me, key, tabs, press) = (self.clone(), p.key.clone(), p.tabs, p.press.clone());
        f = f.on_input_key(move |s: &mut App, ev: &KeyEvent, tx: &mut Tx| match ev.key {
            Key::Tab if tabs && !me.deaf => { tell(s, &me.id, me.at, "next", &[("what", &key)], tx.clock()); true }
            Key::Enter if many && !me.deaf && !press.is_empty() && (ev.mods.cmd || ev.mods.ctrl) => { me.pressed(s, &press, tx); true }
            Key::Escape if !me.deaf => { tx.blur(); tell(s, &me.id, me.at, "done", &[("what", &key)], tx.clock()); true }
            _ => false,
        });
        if many { f = f.return_inserts_newline(true) }
        // A list that somebody copied is one thing for each line of it, where a field makes one and is empty again.
        if p.clears && !many && !p.press.is_empty() && !self.deaf {
            let (me, key, what) = (self.clone(), p.key.clone(), p.press.clone());
            f = f.on_input_paste(move |s: &mut App, c: &rune::ClipboardContent, tx: &mut Tx| {
                let mut all = lines_of(c.text());
                if all.len() < 2 { return false }
                // What was typed already is the beginning of the first.
                let had = s.plugs.get(&me.id).and_then(|p| p.fields.get(&(me.at, key.clone()))).map(|x| x.text.trim().to_owned()).unwrap_or_default();
                if !had.is_empty() { all[0] = format!("{had} {}", all[0]) }
                for line in &all {
                    let Some(x) = s.plugs.of(&me.id).and_then(|p| p.fields.get_mut(&(me.at, key.clone()))) else { break };
                    *x = ui::typing(line);
                    me.pressed(s, &what, tx);
                }
                let what = if super::app_of(&me.id) == Some(crate::apps::Id::Tasks) { " tasks" } else { "" };
                s.say(format!("{}{what} added", all.len()), None, tx);
                true
            });
        }
        if p.plain {
            if !many { f = f.single_line() }
            if !many && !p.press.is_empty() && !self.deaf { let (me, what) = (self.clone(), p.press.clone()); f = f.on_submit(move |s: &mut App, tx: &mut Tx| me.pressed(s, &what, tx)) }
            return row().w_full().items_start().cursor(Cursor::Text).child(f);
        }
        if !many { f = f.single_line().h_full().align_y(rune::Align::Center) }
        if !many && !p.press.is_empty() && !self.deaf {
            let (me, what) = (self.clone(), p.press.clone());
            f = f.on_submit(move |s: &mut App, tx: &mut Tx| { me.chose(s, tx); me.pressed(s, &what, tx) });
        }
        let sign = pieces::icon(sign).map(|i| icon(i, 16.0).color(t.soft));
        (if many { row().min_h(24.0 * p.lines as f32).items_start() } else { row().h(t.tall(38.0)).min_w(0.0).items_center() }).gap(9.0).px(if sign.is_some() { 11.0 } else { 12.0 }).py(if many { 9.0 } else { 0.0 }).radius(8.0).fill(t.paper).border(1.0, if e.focused { t.soft } else { t.line }).children(sign).child(f)
    }

    fn drags(&self, s: &App, t: Theme, e: El, p: &Piece) -> El {
        if self.deaf { return e }
        let mut e = e;
        if !p.drop.is_empty() {
            let key = format!("{}{}", self.drops(), p.drop);
            if s.plugs.over.as_deref() == Some(&key) { e = e.border(2.0, t.accent) }
            e = e.key(key);
        }
        if !p.drag.is_empty() {
            let words = if p.label.is_empty() { let mut w = Vec::new(); p.words(&mut w); w.join(" ").chars().take(60).collect() } else { p.label.clone() };
            e = drag::source(t, e, What::Plug(self.num(&p.drag)), move |_| words.clone());
        }
        e
    }

    fn stage(&self, s: &App, t: Theme, p: &Piece, w: f32) -> El {
        super::stage::view(s, t, p, w, self)
    }

    fn board(&self, s: &App, t: Theme, p: &Piece, w: f32) -> El {
        lanes::inside(s, t, p, w, self)
    }

    fn card(&self, s: &App, t: Theme, note: u64, w: f32) -> El {
        s.note(note).filter(|h| h.trashed.is_none() && s.note_level(&super::who(&self.id), h) >= crate::agents::Level::Read).map_or_else(el, |h| lanes::alone(s, t, h, w, self))
    }

    fn task(&self, s: &App, t: Theme, p: &Piece) -> El {
        match p.is {
            Is::Task { id, level, from } => self.a_task(s, t, id, level, from),
            Is::Todo { note, from } => self.a_card(s, t, note, from),
            Is::Name(id) => self.a_name(s, t, id),
            _ => el(),
        }
    }

    fn list(&self, s: &App, t: Theme, p: &Piece, w: f32) -> El {
        let Is::List(rows) = &p.is else { return el() };
        if self.at.is_some() || self.menu {
            // A note is as tall as what is in it, so there it is only the first of them.
            let more = rows.all.len().saturating_sub(draw::LISTED);
            return col().w_full().children((0..rows.all.len().min(draw::LISTED)).map(|i| self.a_row(s, t, rows, i, w))).children((more > 0).then(|| ui::small(t, format!("And {more} more")).pt(8.0)));
        }
        let (me, place, a, b, c) = (self.clone(), self.place(), rows.clone(), rows.clone(), rows.clone());
        let (tick, name) = (tasks::tall(t), tasks::head_h(t));
        // Long ones are drawn as far as they show.
        col().key(Ears::key(self, &p.key)).w_full().growth(rune::GrowthSpec { spring: rune::Spring::NONE, ..rune::GrowthSpec::default() })
            .scroll_anchor_off_top().virtual_rows(rows.all.len(), tick, move |_: &App, i| match a.all.get(i) {
                Some(Row::Task { id, .. }) => format!("tk{id:x}").into(),
                Some(Row::Todo { note, .. }) => format!("tc{note:x}").into(),
                Some(Row::Name(id, _)) => format!("n{id:x}").into(),
                Some(Row::Own(n)) => { let k = &a.own[*n].key; if k.is_empty() { format!("{place}:row{i}").into() } else { format!("{place}:{k}").into() } }
                None => String::new().into(),
            }, move |s: &App, i| me.a_row(s, t, &b, i, w))
            .virtual_row_estimates(move |_: &App, i| match c.all.get(i) {
                Some(Row::Name(_, above)) => name + above,
                Some(Row::Own(n)) => draw::tall(&c.own[*n], w),
                _ => tick,
            })
    }

    fn month(&self, s: &App, t: Theme, p: &Piece, w: f32) -> El {
        let Some(x) = s.plugs.get(&self.id) else { return el() };
        match p.is {
            Is::Month { .. } => calendar::inside(s, t, p, w, self),
            Is::Coming => calendar::coming(s, t, p, x.month(self.at).unwrap_or(p), self, false),
            Is::Undated(of) => calendar::week::undated(s, t, of, self),
            Is::Calendars if x.may(&super::about::Want::Calendars) && !self.deaf => col().w_full().children(calendar::connect::list(s, t)),
            _ => el(),
        }
    }

    fn notes(&self, s: &App, t: Theme, p: &Piece, w: f32) -> El {
        table::inside(s, t, p, w, self)
    }

    fn people(&self, s: &App, t: Theme, p: &Piece, w: f32) -> El {
        people::inside(s, t, p, w, self, |k| draw::view(s, t, k, 200.0, self))
    }

    fn place(&self, s: &App, t: Theme, (space, folder): (crate::spaces::Id, Option<u64>)) -> Option<(Color, String)> {
        let there = folder.is_none_or(|f| s.folder(f).is_some()) && (super::app_of(&self.id).is_some() || s.level(&super::who(&self.id), space, folder) >= crate::agents::Level::Read);
        there.then(|| (s.tint(folder, t), s.folder_name(folder).to_owned()))
    }

    fn chose(&self, s: &mut App, tx: &mut Tx) {
        if self.menu { popup::close(s, tx) }
    }

    fn cover(&self, s: &App, t: Theme, note: &str, w: f32, h: f32) -> Option<El> {
        let n = s.note(u64::from_str_radix(note, 16).ok()?).filter(|n| s.note_level(&super::who(&self.id), n) >= crate::agents::Level::Read)?;
        Some(pictures::filling(s, t, n.picture?, w, h))
    }

    fn lying(&self, s: &App, t: Theme, file: u64, w: f32, h: f32) -> Option<El> {
        s.plugs.get(&self.id)?.given.contains(&file).then(|| pictures::lying(s, t, file, w, h))
    }

    fn keys(&self, s: &App, what: &str) -> Vec<String> {
        if self.at.is_some() || s.phone.get() { return Vec::new() }
        // Those of our apps are in the list of all keys, where people can change them.
        if let Some(app) = super::app_of(&self.id) {
            let id = format!("{}_{}", app.info().key, if what == "link" { "connect" } else { what });
            return crate::actions::get(&id).map(|a| s.keys.caps(a.id)).unwrap_or_default();
        }
        s.plugs.get(&self.id).and_then(|p| p.about.keys.iter().find(|k| k.1 == what)).map(|k| crate::keys::caps(&k.0)).unwrap_or_default()
    }

    fn opens(&self, s: &mut App, menu: &str, tx: &mut Tx) {
        if self.deaf { return }
        popup::open(s, Menu::PlugMenu { of: super::num(&self.id), place: self.at, menu: menu.to_owned(), at: Hangs::Key(Ears::key(self, menu)) }, tx);
        // Its fields say what they do now, and somebody can write in the one that wants it. The keyboard of a phone would
        // cover the rest.
        let Some(m) = s.plugs.get(&self.id).and_then(|p| p.drawn(self.at)).and_then(|d| in_menu(&d.piece, menu)) else { return };
        let mut all = Vec::new();
        fields_in(m, &mut all);
        let all: Vec<(String, String, bool)> = all.into_iter().filter_map(|x| if let Is::Field { value, .. } = &x.is { Some((x.key.clone(), value.clone(), x.focus && !s.phone.get())) } else { None }).collect();
        for (key, value, focus) in all {
            if focus { tx.focus_when_shown(self.field_key(&key), false) }
            let mut e = ui::typing(&value);
            e.focused = focus;
            if let Some(p) = s.plugs.of(&self.id) { p.fields.insert((self.at, key), e); }
        }
    }

    fn is_open(&self, s: &App, m: &str) -> bool {
        matches!(&s.menu, Some(Menu::PlugMenu { of, place, menu, .. }) if *of == super::num(&self.id) && *place == self.at && menu == m)
    }

    fn key(&self, key: &str) -> String {
        format!("{}:{key}", self.place())
    }
}

// Dragging.

fn find(p: &Piece, place: &str, n: u64) -> Option<String> {
    if !p.drag.is_empty() && super::num(&format!("{place}/{}", p.drag)) == n { return Some(p.drag.clone()) }
    let own: &[Piece] = if let Is::List(r) = &p.is { &r.own } else { &[] };
    p.kids.iter().chain(own).find_map(|k| find(k, place, n))
}

/// Who is dragged, and from where.
fn dragged(s: &App, n: u64) -> Option<(Ear, String)> {
    s.plugs.all.iter().find_map(|p| p.drawn.iter().find_map(|(at, d)| {
        let e = Ear::new(p.about.id.clone(), *at, false);
        find(&d.piece, &e.place(), n).map(|w| (e, w))
    }))
}

/// Finds the smallest place under the pointer that takes something, in the same drawing.
pub fn aim(s: &mut App, n: u64, x: f32, y: f32, all: &[ElementInfo]) {
    (s.plugs.over, s.apps.drop, s.apps.over) = (None, None, None);
    let Some((e, _)) = dragged(s, n) else { return };
    // One of its own cards on a board of its own.
    if s.plugs.get(&e.id).is_some_and(|p| p.board(e.at).is_some_and(|b| b.kids.iter().any(|l| l.kids.iter().any(|k| !k.drag.is_empty() && e.num(&k.drag) == n)))) {
        s.apps.over = e.at;
        lanes::aim(s, n, x, y, all);
        return;
    }
    // Something of its own on a day of a month, which goes to another day.
    if s.plugs.get(&e.id).and_then(|p| p.month(e.at)).is_some_and(|m| find(m, &e.place(), n).is_some()) {
        s.apps.over = e.at;
        calendar::aim(s, x, y, all);
        return;
    }
    let begins = e.drops();
    let inside = |r: [f32; 4]| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3];
    s.plugs.over = all.iter().filter(|x| !x.exiting && x.key.as_deref().is_some_and(|k| k.starts_with(&begins)) && inside(x.rect))
        .min_by(|a, b| (a.rect[2] * a.rect[3]).total_cmp(&(b.rect[2] * b.rect[3]))).and_then(|x| x.key.as_deref().map(str::to_owned));
}

pub fn dropped(s: &mut App, n: u64, tx: &mut Tx) {
    match s.apps.drop.take() {
        Some(crate::apps::Drop::Lane(i, before)) => return lanes::put(s, s.apps.over, n, i, before, tx),
        Some(crate::apps::Drop::Day(d) | crate::apps::Drop::Hour(d, _)) => {
            if let Some((e, what)) = dragged(s, n) { s.plugs.put_on(&e.id, e.at, &what, d as i32); tell(s, &e.id, e.at, "drop", &[("what", &what), ("on", &super::date(d))], tx.clock()) }
            return;
        }
        None => {}
    }
    let Some(to) = s.plugs.over.take() else { return };
    let Some((e, what)) = dragged(s, n) else { return };
    let Some(on) = to.strip_prefix(&e.drops()).map(str::to_owned) else { return };
    tell(s, &e.id, e.at, "drop", &[("what", &what), ("on", &on)], tx.clock());
}

// The drawing.

/// What stopped it, or what it drew. `w` is the room it has.
fn inside(s: &App, t: Theme, p: &Plug, at: At, w: f32, deaf: bool) -> El {
    let id = p.about.id.clone();
    if let Some(why) = &p.stop {
        let key = |k: &str| format!("plug-{k}-{}", at.map_or_else(|| "page".into(), |b| format!("{b:x}")));
        return col().w_full().px(16.0).py(14.0).gap(10.0).radius(10.0).fill(t.wash).role("alert")
            .child(text(format!("{} stopped", p.about.name)).font(theme::UI_STRONG).color(t.ink))
            .child(text(why.clone()).font(theme::UI).color(t.soft).w_full().wrap().selectable(true))
            .children((!deaf).then(|| row().child(ui::outline(t, key("again"), "Start it again").on_press(move |s: &mut App| again(s, &id)))));
    }
    let Some(d) = p.drawn(at) else { return el().w_full().h(60.0) };
    let ear = Ear::new(id, at, deaf);
    // It stays in its own place, with room for the line around what has the keyboard.
    let body = col().mx(-12.0).my(-4.0).px(12.0).py(4.0).clip_corners([0.0; 4]).child(draw::view(s, t, &d.piece, w, &ear).w_full());
    col().w_full().child(body).children(d.cut.then(|| ui::small(t, "There is more than can be shown at once.").pt(8.0)))
}

/// What it wants to do and can't, with the way to change that.
fn strip(t: Theme, p: &Plug, at: At) -> Option<El> {
    let first = p.lacks().next()?;
    let id = p.about.id.clone();
    let more = p.lacks().count() > 1;
    let words = if more { format!("{} may not do everything it asks for.", p.about.name) } else { format!("{} may not {}.", p.about.name, window::does(first)) };
    Some(row().w_full().px(12.0).py(8.0).gap(10.0).items_center().radius(9.0).fill(t.wash)
        .child(icon(&icons::SHIELD, 16.0).color(t.soft)).child(text(words).font(theme::UI_SMALL).color(t.soft).grow(1.0).min_w(0.0).wrap())
        .child(ui::outline(t, format!("plug-may-{}", at.unwrap_or(0)), "Look").on_press(move |s: &mut App, tx: &mut Tx| window::settings(s, &id, tx))))
}

pub fn page(s: &App, t: Theme, n: u64, room: (f32, f32)) -> El {
    let w = page_width(s.pane.get(), t.phone);
    let Some(p) = s.plugs.by(n) else {
        return crate::apps::scroll(col().w_full().px(PAD).py(40.0).child(text("This plugin isn\u{2019}t here any more.").font(theme::UI).color(t.soft)));
    };
    let ear = Ear::new(p.about.id.clone(), None, false);
    if let Some(x) = p.drawn(None).map(|d| &*d.piece).filter(|x| p.stop.is_none() && matches!(x.is, Is::Board { .. } | Is::Month { .. } | Is::Notes { .. })) {
        let page = match x.is { Is::Month { .. } => calendar::page(s, t, x, room, &ear), Is::Notes { .. } => table::page(s, t, x, room, &ear), _ => lanes::page(s, t, x, room, &ear) };
        return match strip(t, p, None) { Some(e) => col().w_full().grow(1.0).min_h(0.0).child(row().w_full().px(14.0).py(8.0).child(e)).child(page), None => page };
    }
    if let Some(x) = whole(p) {
        let over = strip(t, p, None).map(|e| row().w_full().px(14.0).py(10.0).child(e));
        return col().w_full().grow(1.0).min_h(0.0).border_sides([1.0, 0.0, 0.0, 0.0], t.hair).child(super::stage::whole(s, t, x, [room.0, room.1], &ear)).children(over.map(|e| e.absolute(0.0, 0.0)));
    }
    let body = col().w(w).pt(if t.phone { 14.0 } else { 20.0 }).pb(if t.phone { crate::phone::end(s) } else { 40.0 }).gap(16.0).children(strip(t, p, None)).child(inside(s, t, p, None, w, false));
    crate::apps::scroll(row().w_full().justify_center().child(body))
}

/// What the plugin has beside its name in the bar over the page.
pub fn lead(s: &App, t: Theme, n: u64) -> Option<El> {
    let p = s.plugs.by(n)?;
    let ear = Ear::new(p.about.id.clone(), None, false);
    let of = p.drawn(None)?.piece.kids.iter().filter(|k| k.is == Is::Bar && k.align != crate::pieces::Align::End).flat_map(|b| &b.kids).map(|k| draw::view(s, t, k, 260.0, &ear)).collect::<Vec<_>>();
    if of.is_empty() || p.stop.is_some() { return None }
    Some(row().key("bar-plug").gap(1.0).items_center().min_w(0.0).shrink().child(text("/").font(theme::UI).color(t.soft)).children(of))
}

/// What it has at the other end of the bar.
pub fn tail(s: &App, t: Theme, n: u64) -> Option<El> {
    let p = s.plugs.by(n).filter(|p| p.stop.is_none())?;
    let ear = Ear::new(p.about.id.clone(), None, false);
    // A board and a table have them over their columns there.
    if t.phone && (p.board(None).is_some() || p.notes(None).is_some()) { return None }
    let of: Vec<&Piece> = p.drawn(None)?.piece.kids.iter().filter(|k| k.is == Is::Bar && k.align == crate::pieces::Align::End).flat_map(|b| &b.kids).take(24).collect();
    if of.is_empty() { return None }
    // On a phone what is beside the name needs the room more. The rest comes from the side.
    let room = ((s.window.get().0 - 250.0) / 31.0).floor().max(1.0) + 0.6;
    let hold = row().gap(1.0).px(4.0).items_center();
    let wide: f32 = of.iter().map(|k| draw::wide(k)).sum();
    let hold = if t.phone && wide > room * 31.0 { hold.key("bar-tail").w(room * (t.tap(30.0) + 1.0) + 4.0).shrink_by(0.0).scroll_x() } else { hold };
    Some(hold.role("group").children(of.into_iter().map(|k| draw::view(s, t, k, 260.0, &ear))))
}

/// The three dots over a page.
pub fn bar(s: &App, t: Theme, n: u64) -> Option<El> {
    s.plugs.by(n)?;
    Some(lit(tool("plug-more", &icons::MORE, "About this plugin", t), matches!(s.menu, Some(Menu::Plug { .. })), t)
        .on_press(move |s: &mut App, tx: &mut Tx| popup::open(s, Menu::Plug { of: n, at: Hangs::Key("plug-more".into()) }, tx)))
}

// In a note.

pub fn height(s: &App, t: Theme, b: &Block) -> f32 {
    let w = pictures::column(s, t) - 26.0;
    let p = s.plugs.get(split(&b.edit.text).0);
    HEAD + 26.0 + p.and_then(|p| p.drawn(Some(b.id))).map_or(80.0, |d| draw::tall(&d.piece, w))
}

pub fn block(s: &App, t: Theme, i: usize, b: &Block) -> El {
    let id = b.id;
    let (on, writes) = (s.picked == Some(id), !s.reads());
    let covered = s.doc.covered(i).is_some();
    let of = split(&b.edit.text).0.to_owned();
    let p = s.plugs.get(&of);
    let title = super::title(Some(s), &b.edit.text);
    let k = format!("plug-menu{id:x}");
    let lit_up = matches!(&s.menu, Some(Menu::PlugBlock { block, .. }) if *block == id);
    let about = p.map(|p| p.about.clone()).or_else(|| super::ours(&of).map(|o| o.1)).unwrap_or_default();
    let head = row().key("plug-head").w_full().h(HEAD).pl(12.0).pr(6.0).gap(9.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.hair).cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| pictures::pick(s, id, tx))
        .child(tile(&about, 20.0)).child(text(title.clone()).font(theme::UI_STRONG).color(t.ink).grow(1.0).min_w(0.0).truncate())
        .children((!s.aside()).then(|| lit(tool(k.clone(), &icons::MORE, "More for this block", t).preserve_focus_on_press(true), lit_up, t).on_press(move |s: &mut App, tx: &mut Tx| popup::open(s, Menu::PlugBlock { block: id, at: Hangs::Key(k.clone()) }, tx))));
    let w = pictures::column(s, t) - 2.0 - 24.0;
    let body = match p {
        Some(p) if s.aside() => ui::small(t, format!("What {} shows is only drawn in the note as it is now.", p.about.name)).w_full().wrap(),
        Some(p) => col().w_full().gap(10.0).children(strip(t, p, Some(id))).child(inside(s, t, p, Some(id), w, false)),
        None => missing(s, t, &of, w),
    };
    col().key(pictures::key(id)).w_full().radius(12.0).clip_corners([12.0; 4]).fill(if covered { t.selection } else { t.paper }).border(if on { 2.0 } else { 1.0 }, if on { t.ink } else { t.line })
        .focusable(true).role("group").label(format!("Plugin, {title}")).on_key(move |s: &mut App, ev, tx| on_key(s, id, ev, tx))
        .child(if writes { carry::source(t, head, id) } else { head }).child(col().w_full().px(12.0).py(12.0).child(body))
}

/// A block of a plugin that isn't on this device, such as in a note somebody shared.
fn missing(s: &App, t: Theme, id: &str, w: f32) -> El {
    let known = super::ours(id).is_some() || s.plugs.list.get(id).is_some();
    let words = if known { "This part of the note is made with a plugin that isn\u{2019}t on this device.".to_owned() } else { format!("This part of the note is made with the plugin {id}, which isn\u{2019}t on this device. Whoever put it here can give you its file.") };
    let of = id.to_owned();
    let words = text(words).font(theme::UI).color(t.soft).wrap();
    let b = (known && !s.aside()).then(|| ui::outline(t, format!("plug-get-{id}"), "Add it").on_press(move |s: &mut App, tx: &mut Tx| window::get(s, &of, tx)));
    if w < 420.0 { col().w_full().gap(10.0).child(words.w_full()).children(b.map(|b| row().child(b))) } else { row().w_full().gap(14.0).items_center().child(words.grow(1.0).min_w(0.0)).children(b) }
}

fn on_key(s: &mut App, id: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.picked != Some(id) { return false }
    match (ev.edit_command(), &ev.key) {
        (Some('x'), _) | (None, Key::Backspace | Key::Delete) if s.reads() => {}
        (Some(c @ ('c' | 'x')), _) => {
            copy(s, id, tx);
            if c == 'x' { take_out(s, id, tx) }
        }
        (None, Key::Backspace | Key::Delete) => take_out(s, id, tx),
        (None, Key::Text(k)) if matches!(k.as_str(), "x" | "d") && crate::vim::on(s) && !s.reads() => take_out(s, id, tx),
        _ => return pictures::on_key(s, id, ev, tx),
    }
    true
}

fn copy(s: &mut App, id: u64, tx: &mut Tx) {
    if let Some(b) = s.doc.get(id) { tx.copy_rich(crate::clip::content(&[b.data()])) }
}

fn take_out(s: &mut App, id: u64, tx: &mut Tx) {
    if s.reads() { return s.refuse() }
    s.picked = None;
    s.doc.remove(id, tx.clock());
    editor::after(s, None, tx);
    s.say("Taken out of this note", Some(Undo::Words), tx);
}

/// Puts a block of a plugin in place of what was typed for it.
pub fn insert(s: &mut App, at: Pos, len: usize, n: u64, tx: &mut Tx) {
    let Some(id) = s.plugs.by(n).map(|p| p.about.id.clone()) else { return };
    let new = s.doc.insert_source(at, len, Data::new(Kind::Plug, id), tx.clock());
    editor::after(s, None, tx);
    if let Some(b) = new { tx.scroll_into_view(editor::row_key(b)) }
}

// Menus.

pub fn block_menu(s: &App, t: Theme, block: u64) -> Option<(Side, El)> {
    let id = split(&s.doc.get(block)?.edit.text).0.to_owned();
    let p = s.plugs.get(&id);
    let writes = !s.reads();
    let (n, page) = p.map_or((0, false), |p| (p.num(), p.about.page));
    Some((Side::End, popup::list(t, "Plugin").w(230.0)
        .children(page.then(|| act("plug-open", &icons::OUTSIDE, "Open its page", t, move |s, tx| open(s, n, tx))))
        .children(p.map(|_| { let id = id.clone(); act("plug-settings", &icons::SHIELD, "What it may do", t, move |s, tx| window::settings(s, &id, tx)) }))
        .child(act("plug-copy", &icons::COPY, "Copy", t, move |s, tx| copy(s, block, tx)))
        .children(writes.then(|| line(t)))
        .children(writes.then(|| act("plug-out", &icons::TRASH, "Remove from this note", t, move |s, tx| take_out(s, block, tx))))))
}

pub fn menu(s: &App, t: Theme, n: u64) -> Option<El> {
    let p = s.plugs.by(n)?;
    let (a, id, id2) = (&p.about, p.about.id.clone(), p.about.id.clone());
    let commands: Vec<El> = a.commands.iter().map(|(c, name)| { let c = c.clone(); act(format!("plug-do-{c}"), &icons::RIGHT, name, t, move |s, tx| super::command(s, n, &c, tx)) }).collect();
    let some = !commands.is_empty();
    Some(popup::list(t, "Plugin").w(250.0)
        .child(row().w_full().px(9.0).py(8.0).gap(11.0).items_center().child(tile(a, 32.0)).child(col().grow(1.0).min_w(0.0).child(text(a.name.clone()).font(theme::UI_STRONG).color(t.ink).truncate()).child(ui::small(t, format!("{} \u{b7} {}", who(p.from, &a.by), a.number())).truncate())))
        .child(line(t)).children(commands).children(some.then(|| line(t)))
        .child(act("plug-settings", &icons::SHIELD, "What it may do", t, move |s, tx| window::settings(s, &id, tx)))
        .child(act("plug-remove", &icons::TRASH, "Remove", t, move |s, tx| super::remove(s, &id2, tx))))
}

/// The menu with this key in a drawing.
pub fn in_menu<'a>(p: &'a Piece, key: &str) -> Option<&'a Piece> {
    if matches!(p.is, Is::Menu { .. }) && p.key == key { Some(p) } else { p.kids.iter().find_map(|k| in_menu(k, key)) }
}

fn fields_in<'a>(p: &'a Piece, out: &mut Vec<&'a Piece>) {
    if matches!(p.is, Is::Field { .. }) { out.push(p) }
    p.kids.iter().for_each(|k| fields_in(k, out));
}

/// What a plugin put into a menu of its own.
pub fn own_menu(s: &App, t: Theme, n: u64, place: At, key: &str) -> Option<El> {
    let p = s.plugs.by(n)?;
    let ear = Ear { menu: true, ..Ear::new(p.about.id.clone(), place, false) };
    let m = in_menu(&p.drawn(place)?.piece, key)?;
    let name = if let Is::Menu { words, .. } = &m.is { words.as_str() } else { "" };
    Some(popup::list(t, name).w(if let pieces::Len::Points(w) = m.w { w.clamp(160.0, 360.0) } else { 260.0 }).children(m.kids.iter().enumerate().map(|(i, k)| match &k.is {
        Is::Rule => line(t),
        Is::Text(w) => row().w_full().min_h(30.0).px(9.0).items_center().child(text(w.clone()).font(theme::UI_LABEL).color(t.soft).w_full().wrap()),
        Is::Tool { icon: i2, words } => {
            let (ear, to) = (ear.clone(), k.press.clone());
            let keys = Ears::keys(&ear, s, &to).join(" ");
            let r = crate::menu::item(ear.key(&format!("{key} {}", if !k.key.is_empty() { k.key.clone() } else if !to.is_empty() { to.clone() } else { i.to_string() })), pieces::icon(i2).unwrap_or(&icons::RIGHT), if words.is_empty() { k.label.clone() } else { words.clone() }, t)
                .tint(k.color.map(|c| c.color(t))).end(keys).el().focusable(true).on_press(move |s: &mut App, tx: &mut Tx| { popup::close(s, tx); ear.pressed(s, &to, tx) });
            if k.picked { r.child(icon(&icons::CHECK, 15.0).color(t.soft)) } else { r }
        }
        _ => draw::view(s, t, k, 240.0, &ear),
    })))
}

/// The page is one stage, which gets all of the room.
pub fn whole(p: &Plug) -> Option<&Piece> {
    p.drawn(None).map(|d| &*d.piece).filter(|x| p.stop.is_none() && matches!(x.is, Is::Stage { .. }))
}

/// Who made it, in a few words.
pub fn who(from: From, by: &str) -> String {
    match (from, by) {
        (From::Us, _) => "Made by Sandstone".into(),
        (_, "") => "By somebody who gives no name".into(),
        (_, by) => format!("By {by}"),
    }
}

// The sidebar.

pub fn rows(s: &App, t: Theme) -> Vec<El> {
    s.plugs.added().filter(|p| p.about.page).map(|p| {
        let n = p.num();
        let on = s.apps.page == Page::Plug(n) && !t.phone;
        side::frame(t, format!("side-plug{n:x}")).fill(if on { t.chosen } else { Color::TRANSPARENT }).hover_fill(if on { t.chosen } else { t.wash })
            .role("button").label(p.about.name.clone()).focusable(true).focus_ring(2.0, -2.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| open(s, n, tx))
            .on_secondary_press(move |s: &mut App, p, tx| popup::open(s, Menu::Plug { of: n, at: Hangs::Point([p.x, p.y]) }, tx))
            .child(tile(&p.about, if t.phone { 20.0 } else { 18.0 }))
            .child(text(p.about.name.clone()).font(if on { theme::UI_ON } else { t.ui() }).color(t.ink).grow(1.0).min_w(0.0).truncate())
            .children(p.stop.is_some().then(|| el().size(7.0, 7.0).radius(3.5).fill(t.yellow).label("Stopped")))
    }).collect()
}

// The page of apps.

fn line_of(t: Theme, a: &About, from: From, wide: f32, end: El, press: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    let about = if a.about.is_empty() { a.name.clone() } else { a.about.clone() };
    // All of it is one press, and only what is at its end does something else.
    row().key(format!("plug-card-{}", a.id)).w(wide).min_h(76.0).px(14.0).py(13.0).gap(13.0).items_center().radius(12.0).fill(t.lift).border(1.0, t.hair).hover_border(t.line)
        .role("button").label(format!("About {}", a.name)).cursor(Cursor::Pointer).focusable(true).focus_ring(2.0, 0.0, t.ink).on_press(move |s: &mut App, tx: &mut Tx| press(s, tx))
        .child(row().grow(1.0).min_w(0.0).gap(13.0).items_center()
            .child(tile(a, 40.0))
            .child(col().grow(1.0).min_w(0.0).gap(1.0).child(text(a.name.clone()).font(theme::UI_PART_SMALL).color(t.ink).truncate()).child(ui::small(t, about).w_full().max_lines(2)).child(label(t, from, &a.by))))
        .child(el().shrink_by(0.0).child(end))
}

/// Who stands behind it. Always in words, and for one that nobody checked with a sign too.
pub fn label(t: Theme, from: From, by: &str) -> El {
    let (words, warns) = match from {
        From::Us => ("Made by Sandstone".to_owned(), false),
        From::Checked => (format!("{}, checked by us", who(from, by)), false),
        From::Nobody => (format!("{}, not checked", who(from, by)), true),
    };
    row().w_full().pt(3.0).gap(5.0).items_center().min_w(0.0).children(warns.then(|| icon(&icons::NOTICE, 13.0).color(t.yellow)))
        .child(text(words).font(theme::UI_SMALL).color(if warns { t.ink } else { t.soft }).grow(1.0).min_w(0.0).wrap())
}

/// Everything about plugins on the page of apps.
pub fn shelf(s: &App, t: Theme, w: f32) -> El {
    let n = ((w + 18.0) / 360.0).floor().max(1.0);
    let wide = ((w - (n - 1.0) * 18.0) / n).floor();
    let title = |words: &str| text(words.to_owned()).font(theme::UI_PART).color(t.ink).pt(26.0).pb(4.0);
    let have = s.plugs.added().map(|p| {
        let (n, key) = (p.num(), format!("plug-about-{}", p.about.id));
        let new = s.plugs.list.newer(p);
        let end = if new {
            let id = p.about.id.clone();
            ui::primary(t, format!("plug-new-{id}"), "Update").label(format!("Update {}", p.about.name)).on_press(move |s: &mut App, tx: &mut Tx| window::get(s, &id, tx))
        } else {
            let k = key.clone();
            lit(tool(key.clone(), &icons::MORE, "About this plugin", t), matches!(&s.menu, Some(Menu::Plug { of, .. }) if *of == n), t).on_press(move |s: &mut App, tx: &mut Tx| popup::open(s, Menu::Plug { of: n, at: Hangs::Key(k.clone()) }, tx))
        };
        let (page, id) = (p.about.page, p.about.id.clone());
        line_of(t, &p.about, p.from, wide, end, move |s, tx| if page { open(s, n, tx) } else { window::settings(s, &id, tx) })
    });
    let get = |a: &About, from: From| {
        let (id, id2) = (a.id.clone(), a.id.clone());
        let busy = s.plugs.list.getting.as_deref() == Some(&a.id);
        let end = ui::primary(t, format!("plug-get-{}", a.id), if busy { "Getting it\u{2026}" } else { "Add" }).label(format!("Add {}", a.name)).opacity(if busy { 0.6 } else { 1.0 }).on_press(move |s: &mut App, tx: &mut Tx| window::get(s, &id, tx));
        line_of(t, a, from, wide, end, move |s, tx| window::get(s, &id2, tx))
    };
    let ours = our_list().iter().filter(|o| s.plugs.get(&o.1.id).is_none()).map(|o| get(&o.1, From::Us));
    let others = s.plugs.list.all().iter().filter(|l| s.plugs.get(&l.about.id).is_none() && !s.plugs.list.is_bad(&l.about)).map(|l| get(&l.about, From::Checked));
    let all: Vec<El> = have.chain(ours).chain(others).collect();
    let file = ui::outline_with(t, "plug-file", &icons::UPLOAD, "Add from a file").on_press(|s: &mut App, tx: &mut Tx| window::choose(s, tx));
    let make = ui::outline_with(t, "plug-make", &icons::COPY, "Copy the guide for your AI").on_press(|s: &mut App, tx: &mut Tx| {
        tx.copy(super::GUIDE);
        s.say("Copied. Paste it to your AI and say what you want", None, tx);
    });
    col().w_full()
        .child(title("Plugins")).child(ui::small(t, "Small programs that add something new. Each can only do what you allow.").w_full().wrap().pb(12.0))
        .child(row().w_full().flex_wrap().gap(18.0).children(all))
        .child(col().w_full().mt(18.0).px(18.0).py(16.0).gap(12.0).radius(12.0).fill(t.wash)
            .child(col().w_full().gap(3.0).child(text("Make your own").font(theme::UI_PART_SMALL).color(t.ink))
                .child(text("Ask your agent, or any AI that writes code, to make you a plugin. The guide has everything it needs. It gives you one file, and you add that here.").font(theme::UI).color(t.soft).w_full().wrap()))
            .child(row().w_full().flex_wrap().gap(8.0).child(file).child(make)))
}

/// Everything its fields need: those that are new have what the plugin wrote in them, and those that went are gone.
pub fn fields(p: &mut Plug, at: At, tx: &mut Tx) {
    let pressed = p.just_pressed();
    let Some(piece) = p.drawn.get(&at).map(|d| d.piece.clone()) else { return };
    let mut now = Vec::new();
    fields_in(&piece, &mut now);
    p.fields.retain(|k, _| k.0 != at || now.iter().any(|x| x.key == k.1));
    for x in now {
        let Is::Field { value, .. } = &x.is else { continue };
        let k = (at, x.key.clone());
        if p.fields.contains_key(&k) { continue }
        let mut e = TextEdit::new(p.sets.get(&x.key).unwrap_or(value));
        (e.anchor, e.focus) = (e.text.len(), e.text.len());
        p.fields.insert(k, e);
        // Not while somebody writes somewhere else.
        if x.focus && pressed { tx.focus_when_shown(Ear::new(p.about.id.clone(), at, false).field_key(&x.key), false) }
    }
}

/// What is on its stages now. Where people look stays as it is.
pub fn stages(p: &mut Plug, at: At) {
    let last = p.run.as_ref().is_none_or(|r| r.waits <= 1);
    let Some(piece) = p.drawn.get(&at).map(|d| d.piece.clone()) else { return };
    let mut now = Vec::new();
    super::stage::all(&piece, &mut now);
    p.stages.retain(|k, _| k.0 != at || now.iter().any(|x| x.key == k.1));
    for x in now { p.stages.entry((at, x.key.clone())).or_default().drawn(x, last) }
}

/// Something new for whoever sees the toast: undoing it.
pub fn undo(s: &mut App, u: Undo) {
    match u {
        Undo::Plug(x) => { let (i, p) = *x; super::put_back(s, i, p) }
        Undo::Own(all) => super::remember(s, all),
        _ => {}
    }
}
