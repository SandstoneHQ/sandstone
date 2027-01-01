//! Sandstone on a phone. The library, a list, an app and a note each take the whole screen, one over the other,
//! and going back takes the upper one away. Search and New note are at the bottom, where a thumb is. Menus come
//! up from there as sheets.
//!
//! What is drawn is the same as in a window: a phone only says how large things are ([`Theme::phone`]) and where
//! they go. A window can never be this small, see `spec` in `app.rs`.

use std::time::{Duration, Instant};

use rune::{ScrollSnapAlign, ScrollSnapAxis, ScrollSnapType, BackGestureEvent, Color, Cx, Drag, Edge, El, Icon, KeyboardDismissMode, Phase, Spring, SpringPair, SwipeEdge, Transition, Tx, col, el, icon, row, text};

use crate::plan::Plan;
use crate::app::{App, Under};
use crate::apps::{self, Page};
use crate::doc::Kind;
use crate::library::{Scope, title};
use crate::list::tool;
use crate::popup::{self, At, Menu};
use crate::spaces::Within;
use crate::theme::{self, Theme};
use crate::{account, agents, beside, editor, find, format, icons, list, looks, news, past, pictures, public, quick, remarks, share, side, walk, web};
use crate::ui::SoftEdge;

/// Narrower than this is a phone, and so is one that lies on its side.
const WIDE: f32 = 600.0;
const TALL: f32 = 420.0;

/// The bar with Search and New note, and that with the tools, without what the phone itself takes below them.
const DOCK: f32 = 74.0;
const TOOLS: f32 = 52.0;
/// The bar above a page.
pub const BAR: f32 = 46.0;

/// A screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    Home,
    List(Scope),
    App(Page),
    Note(u64),
}

/// How somebody came to where they are.
pub struct Trail {
    stops: Vec<Stop>,
    /// How far a finger has pulled the screen away.
    pub pull: Option<f32>,
    /// Drawing the screen on top, and not one below it.
    pub top: std::cell::Cell<bool>,
    /// When the last one came or went. What is below it is drawn until it has arrived.
    moved: Option<Instant>,
    /// What was searched for when these notes were found.
    sought: Vec<(u64, crate::way::Sought)>,
}

impl Default for Trail {
    fn default() -> Trail {
        Trail { stops: vec![Stop::Home], pull: None, top: std::cell::Cell::new(true), moved: None, sought: Vec::new() }
    }
}

impl Trail {
    pub fn here(&self) -> Stop {
        self.stops.last().copied().unwrap_or(Stop::Home)
    }

    pub fn stops(&self) -> &[Stop] {
        &self.stops
    }

    /// This note was found by searching, so that is there again on the way back.
    pub(crate) fn found(&mut self, note: u64, x: crate::way::Sought) {
        self.sought.retain(|(n, _)| *n != note && self.stops.contains(&Stop::Note(*n)));
        self.sought.push((note, x));
    }

    /// A screen over the others. Coming round to one that is there already is going back to it.
    fn go(&mut self, to: Stop) {
        if self.here() == to {
            return;
        }
        match self.stops.iter().position(|x| *x == to) {
            Some(i) => self.stops.truncate(i + 1),
            None => self.stops.push(to),
        }
        self.moved = Some(Instant::now());
    }
}

/// What the phone itself takes at each edge, and the keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Room {
    pub top: f32,
    pub bottom: f32,
    pub left: f32,
    pub right: f32,
}

pub fn is(win: (f32, f32)) -> bool {
    win.0 < WIDE || win.1 < TALL
}

impl Room {
    /// From what the system says. A keyboard covers what is kept at the bottom.
    pub fn of(cx: &Cx<App>) -> Room {
        let [top, right, bottom, left] = cx.safe_area();
        Room { top, right, bottom: if cx.keyboard_inset() > 0.0 { 0.0 } else { bottom }, left }
    }

    /// Where a window over the app may be: its corner, and how large that is.
    pub fn free(self, win: (f32, f32)) -> ((f32, f32), (f32, f32)) {
        ((self.left, self.top), (win.0 - self.left - self.right, win.1 - self.top - self.bottom))
    }
}

impl App {
    /// Somebody went somewhere. In a window there is no way back to remember.
    pub fn step(&mut self, to: Stop) {
        if self.phone.get() {
            self.trail.go(to);
        } else {
            self.trail = Trail { stops: vec![Stop::Home, to], ..Trail::default() };
        }
    }

    /// The note on the screen is not the one somebody opened: that went to the Trash, or its space did.
    pub(crate) fn step_off(&mut self, now: Option<u64>) {
        if let Stop::Note(id) = self.trail.here()
            && now != Some(id)
        {
            if self.phone.get() {
                self.trail.stops.pop();
                self.trail.moved = Some(Instant::now());
            } else if let (Some(x), Some(now)) = (self.trail.stops.last_mut(), now) {
                *x = Stop::Note(now);
            }
        }
    }
}

/// Starts as a phone does: with the library, and no note open.
pub fn begin(s: &mut App) {
    s.phone.set(true);
    s.trail = Trail::default();
    s.close_note();
}

/// One screen back. True when there was something to leave.
pub fn back(s: &mut App, tx: &mut Tx) -> bool {
    s.trail.pull = None;
    if s.menu.is_some() {
        popup::close(s, tx);
    } else if s.find.is_some() {
        find::close(s, tx);
    } else if s.quick.here {
        quick::close(s, tx);
    } else if s.remarks.open.is_some() {
        remarks::close(s, tx);
    } else if s.over.is_some() {
        crate::over::close(s, tx);
    } else if s.web.is_some() {
        web::close(s, tx);
    } else if s.past.is_some() {
        past::close(s, tx);
    } else if s.seek.is_some() {
        s.seek = None;
    } else if s.peek.is_some() {
        crate::peek::back(s, tx);
    } else if s.trail.stops.len() > 1 {
        let left = s.trail.stops.pop();
        s.trail.moved = Some(Instant::now());
        arrive(s, left, tx);
    } else {
        return false;
    }
    true
}

/// Shows what is on top now, after `left` went.
fn arrive(s: &mut App, left: Option<Stop>, tx: &mut Tx) {
    let sought = if let Some(Stop::Note(id)) = left { s.trail.sought.iter().position(|x| x.0 == id).map(|i| s.trail.sought.remove(i).1) } else { None };
    if let Some(Stop::Note(id)) = left {
        tx.blur();
        // Nothing was written, so nothing is kept.
        let empty = s.open.as_ref().is_some_and(|h| h.id == id && h.tags.is_empty() && h.date.is_none() && s.may_edit(h)) && s.doc.is_empty() && !s.aside();
        match s.trail.here() {
            // It saves this one first.
            Stop::Note(before) => s.show_note(before),
            _ => s.close_note(),
        }
        if empty {
            s.drop_note(id);
        }
    }
    match s.trail.here() {
        Stop::Home => s.apps.page = Page::Notes,
        Stop::List(scope) => {
            s.apps.page = Page::Notes;
            s.look_in(scope);
        }
        Stop::App(page) => {
            s.apps.page = page;
            s.look_again();
            tx.scroll_to_instant(apps::SCROLL, s.app_at[0], s.app_at[1]);
        }
        Stop::Note(id) => {
            s.apps.page = Page::Notes;
            s.show_note(id);
        }
    }
    if let Some(x) = sought { find::again(s, x, tx) }
}

/// A finger from the left edge pulls the screen away.
fn pull(s: &mut App, d: &mut Drag, tx: &mut Tx) {
    let w = s.window.get().0;
    let far = d.dx.clamp(0.0, w);
    match d.phase {
        Phase::Down => {
            if s.trail.stops.len() < 2 || s.web.is_some() || s.past.is_some() || s.peek.is_some() {
                return tx.live_only();
            }
            s.trail.pull = Some(0.0);
            if let Some(Stop::App(_)) = below(s) {
                tx.scroll_to_instant(apps::SCROLL, s.app_at[0], s.app_at[1]);
            }
        }
        Phase::Move if s.trail.pull.is_some() => s.trail.pull = Some(far),
        Phase::Up => {
            let was = s.trail.pull.take();
            let quick = d.velocity()[0];
            if d.cancelled() || quick < -200.0 || !(far > w * 0.35 || quick > 300.0 && far > w * 0.05) {
                return;
            }
            // Without a screen to pull, what lies over the note goes.
            if was.is_some() || s.web.is_some() || s.past.is_some() || s.peek.is_some() {
                back(s, tx);
            }
        }
        _ => tx.live_only(),
    }
}

fn below(s: &App) -> Option<Stop> {
    let n = s.trail.stops.len();
    n.checked_sub(2).map(|i| s.trail.stops[i])
}

/// The way back of an Android phone, which shows where it goes while the finger is still down.
pub fn gesture(s: &mut App, e: BackGestureEvent, tx: &mut Tx) -> bool {
    let over = s.menu.is_some() || s.find.is_some() || s.quick.here || s.over.is_some() || s.web.is_some() || s.past.is_some() || s.seek.is_some() || s.remarks.open.is_some() || s.peek.is_some();
    match e {
        // Not taken, the phone leaves the app.
        BackGestureEvent::Started { .. } => return over || s.trail.stops.len() > 1,
        BackGestureEvent::Progressed { progress, .. } => {
            if !over && s.trail.stops.len() > 1 {
                s.trail.pull = Some(progress * 0.3 * s.window.get().0);
            }
        }
        BackGestureEvent::Committed => return back(s, tx),
        BackGestureEvent::Cancelled => s.trail.pull = None,
    }
    true
}

// The screens.

/// How screens and sheets travel.
const COMES: Spring = Spring::new(0.36, 0.0);
const GOES: Spring = Spring::new(0.3, 0.0);

pub fn view(s: &App, cx: &mut Cx<App>) -> El {
    let (w, full) = cx.window_size();
    let keys = cx.keyboard_inset();
    let room = s.room.get();
    let t = s.theme();
    let win = (w, (full - keys).max(120.0));
    let inner = w - room.left - room.right;
    s.images.turn();
    s.window.set(win);
    s.side_shown.set(false);
    s.pane.set(inner);
    s.shown_widths.set(crate::edges::Widths { side: inner, list: inner });

    let over = |root: El| root.children(past::view(s, t, win)).children(beside::view(s)).children(format::view(s, t)).children(crate::planned::view(s, t)).children(remarks::view(s, t, win))
        .children(popup::view(s, t)).children(crate::over::view(s, t, win)).children(find::view(s, t, win)).children(quick::view(s, t, win))
        .children(agents::view::card(s, t, win)).children(crate::safe::card(s, t, win)).children(popup::toast(s, t, win)).children(walk::next_view(s, t, win)).children(walk::letters_view(s, win)).children(crate::tray::view(s, t, win)).children(crate::drag::view(s, t, win));
    let root = el().key("root").w_full().h(win.1).fill(t.paper).on_edge_drag(SwipeEdge::Left, 24.0, pull);
    if s.web.is_some() {
        return over(root.child(web::view(s, t, win)));
    }
    if s.first() {
        return over(root.child(crate::bring::view::welcome(s, t, win).pt(room.top)));
    }
    let stops = s.trail.stops();
    let top = stops.len() - 1;
    let moving = s.trail.pull.is_some() || s.trail.moved.is_some_and(|m| m.elapsed() < Duration::from_millis(600));
    let last_list = stops.iter().rposition(|x| matches!(x, Stop::List(_)));
    let screen = |i: usize| {
        let on = i == top;
        s.trail.top.set(on);
        let what = match stops[i] {
            Stop::Home => Some(home(s, t)),
            // There is one list, and it shows what it showed last.
            Stop::List(_) => (Some(i) == last_list).then(|| list::view(s, t, true)),
            Stop::App(p) => (on || moving && i + 1 == top && p != Page::One(apps::Id::Canvas) && !matches!(stops[top], Stop::App(_))).then(|| apps::view(s, t, p, true, win)),
            // Without any note it says so, and has the way back.
            Stop::Note(id) => (on && s.open.as_ref().is_none_or(|h| h.id == id)).then(|| editor::view(s, t, true, 1.0)),
        };
        let pulled = s.trail.pull.unwrap_or(0.0);
        // What is below follows a little, as if it was further away.
        let x = if on { pulled } else { (pulled - w) * 0.28 };
        let come = Transition::move_edge(Edge::Trailing).fade_last(0.01).springs(SpringPair::new(COMES, GOES));
        let e = col().key(format!("stop{i}")).absolute(0.0, 0.0).w(w).h(win.1).pt(room.top).pl(room.left).pr(room.right).fill(t.paper)
            .instant_entrances().transition(come).offset(x, 0.0).offset_motion(if s.trail.pull.is_some() { Spring::NONE } else { COMES })
            .children(what).hidden(i + 1 < top);
        let e = if on && i > 0 { e.shadow(0.0, 18.0, Color::BLACK.alpha(if t.dark { 0.5 } else { 0.1 })) } else { e };
        if on && s.peek.is_none() { e } else { e.inert().a11y_hidden() }
    };
    // Search and New note stay where they are while lists come and go, and a note comes over them.
    let note = |i: &usize| matches!(stops[*i], Stop::Note(_));
    let root = root.children((0..=top).filter(|i| !note(i)).map(screen)).children((!crate::plug::stage::is_page(s) || matches!(stops[top], Stop::Note(_))).then(|| dock(t, win, room))).children((0..=top).filter(note).map(screen));
    let root = if crate::plug::stage::is_page(s) { root.on_paste_content(|s: &mut App, c: &rune::ClipboardContent, tx: &mut Tx| crate::plug::stage::paste(s, c, tx)) } else { root };
    let root = root.children(crate::peek::view(s, win));
    let root = match &s.link {
        Some(bar) => root.child(editor::link_bar(s, bar, t)),
        None => root,
    };
    over(root)
}

/// Commands that make no sense without a keyboard or without sidebars.
pub fn has(id: &str) -> bool {
    !matches!(id, "go_keys" | "go_vim" | "go_panels" | "go_back" | "go_forward")
}

/// The room at the end of what scrolls, so that nothing stays under the bar.
pub fn end(s: &App) -> f32 {
    DOCK + 26.0 + s.room.get().bottom
}

fn dock(t: Theme, win: (f32, f32), room: Room) -> El {
    let shade = || Color::BLACK.alpha(if t.dark { 0.5 } else { 0.12 });
    let search = row().key("search").h(48.0).grow(1.0).min_w(0.0).px(17.0).gap(10.0).items_center().radius(24.0).fill(t.lift).border(1.0, t.line).shadow(6.0, 24.0, shade())
        .press_fill(t.field_hover).role("button").label("Search").focusable(true).focus_ring(2.0, 1.0, t.ink).on_press(find::open)
        .child(icon(&icons::SEARCH, 19.0).color(t.soft)).child(text("Search").font(theme::UI_FIND).color(t.soft));
    let new = el().key("new").size(48.0, 48.0).radius(24.0).center().fill(t.ink).shadow(6.0, 24.0, shade()).press_fill(t.ink.alpha(0.85)).press_scale(0.94)
        .role("button").label("New note").focusable(true).focus_ring(2.0, 2.0, t.ink).on_press(|s: &mut App, tx: &mut Tx| s.new_note(tx))
        .child(icon(&icons::NEW, 20.0).color(t.paper));
    let h = DOCK + room.bottom;
    let fade = el().absolute(0.0, -26.0).w(win.0).h(h + 26.0).linear_gradient(std::f32::consts::PI, [(0.0, t.paper.alpha(0.0)), (0.55, t.paper.alpha(0.94)), (1.0, t.paper)]).inert();
    el().key("dock").absolute(0.0, win.1 - h).w(win.0).h(h).child(fade)
        .child(row().absolute(0.0, 0.0).w(win.0).pt(12.0).pl(16.0 + room.left).pr(16.0 + room.right).gap(8.0).items_center().child(search).child(new))
}

/// The library: what was read last, and then everything the sidebar has.
fn home(s: &App, t: Theme) -> El {
    let name = s.shown_name().to_owned();
    let title_el = row().key("space").min_w(0.0).shrink().h(48.0).gap(6.0).items_center().child(text(name.clone()).font(theme::UI_BIG).color(t.ink).min_w(0.0).truncate());
    let title_el = title_el.child(icon(&icons::DOWN, 20.0).color(t.soft)).role("button").label(format!("Space: {name}")).focusable(true).focus_ring(2.0, 2.0, t.ink)
        .on_press(|s: &mut App, tx: &mut Tx| popup::open(s, Menu::Spaces { at: At::Key("space".into()), keys: false }, tx));
    let people = match s.within {
        Within::Only(Some(id)) if s.can_sync() => Some(tool("space-people", &icons::PEOPLE, "People", t).on_press(move |s: &mut App, tx: &mut Tx| share::open_people(s, id, tx))),
        _ => None,
    };
    let head = row().w_full().h(52.0).mt(6.0).items_center().child(row().grow(1.0).min_w(0.0).child(title_el))
        .child(row().mr(-11.0).children(people).children(news::bell(s, t)).child(tool("themes", &icons::PALETTE, "Themes", t).on_press(looks::open)));
    let last: Vec<El> = s.notes.iter().filter(|h| h.trashed.is_none() && s.shown().has(h.space)).take(3).map(|h| recent(s, t, h)).collect();
    let last = (!last.is_empty()).then(|| col().w_full().child(label(t, "Recent")).children(last));
    let st = account::state(s);
    let sync = row().key("sync-state").w_full().h(44.0).gap(12.0).items_center().role("button").label(st.words).focusable(true).focus_ring(2.0, -2.0, t.ink)
        .on_press(|s: &mut App, tx: &mut Tx| popup::open(s, Menu::Sync { at: At::Key("sync-state".into()) }, tx))
        .child(el().w(20.0).center().children(st.icon.map(|i| icon(i, 20.0).color(if st.wrong { t.red } else { t.ink }))))
        .child(text(st.words).font(t.ui()).color(t.ink));
    let agents = row().key("agents").w_full().h(44.0).gap(12.0).items_center().role("button").label("Agents").focusable(true).focus_ring(2.0, -2.0, t.ink)
        .on_press(|s: &mut App, tx: &mut Tx| agents::open(s, agents::Tab::Who, tx))
        .child(icon(&icons::PLUG, 20.0).color(t.ink)).child(text("Agents").font(t.ui()).color(t.ink));
    let busy = agents::view::busy(s, t).map(|b| row().w_full().h(44.0).items_center().child(b));
    let body = col().w_full().px(20.0).pb(end(s)).child(head).children(crate::picks::bar(s, t, false)).children(crate::bring::view::progress(s, t)).children(last).children(crate::safe::notice(s, t).or_else(|| crate::count::notice(s, t))).child(label(t, "Library")).child(side::rows(s, t))
        .child(col().w_full().pt(20.0).children(busy).child(agents).child(sync).children(crate::tell::line(s, t)));
    col().key("home").w_full().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).always_bounce_y(true).child(body)
}

/// Over a part of the library.
pub fn label(t: Theme, name: &str) -> El {
    row().w_full().h(30.0).mt(20.0).items_center().child(text(name.to_owned()).font(theme::UI_LABEL).color(t.soft))
}

fn recent(s: &App, t: Theme, h: &crate::store::Head) -> El {
    let id = h.id;
    let words = text(if h.preview.is_empty() { "No words yet" } else { h.preview.as_str() }).font(t.ui_small()).color(t.soft).w_full().truncate();
    let name = title(h).to_owned();
    let r = row().key(format!("last{id:x}")).w_full().h(67.0).gap(14.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], t.hair).press_fill(t.wash)
        .role("button").label(title(h).to_owned()).focusable(true).focus_ring(2.0, -2.0, t.ink).on_press(move |s: &mut App| s.open_note(id))
        .on_secondary_press(move |s: &mut App, p, tx| popup::open(s, Menu::Note { id, at: At::Point([p.x, p.y]) }, tx))
        .child(col().grow(1.0).min_w(0.0).gap(1.0).child(text(title(h).to_owned()).font(t.ui_strong()).color(t.ink).w_full().truncate()).child(words))
        .children(h.picture.map(|f| pictures::small(s, t, f)));
    crate::drag::source(t, r, crate::drag::What::Note(id), move |_| name.clone())
}

/// The button that goes back, at the left of every bar.
pub fn back_button(s: &App, t: Theme) -> El {
    let found = matches!(s.trail.here(), Stop::Note(id) if s.trail.sought.iter().any(|x| x.0 == id));
    let to = match below(s) {
        _ if found => "Search".into(),
        Some(Stop::List(Scope::All)) => "All notes".into(),
        Some(Stop::List(_)) => "the list".into(),
        Some(Stop::App(p)) => crate::way::called(s, p, None),
        Some(Stop::Note(id)) => s.note(id).map_or("the note before", title).to_owned(),
        _ => "Library".into(),
    };
    el().key(if s.trail.top.get() { "back" } else { "back-below" }).w(42.0).h(44.0).center().radius(8.0).press_fill(t.wash).role("button").label(format!("Back to {to}")).focusable(true).focus_ring(2.0, -2.0, t.ink)
        .on_press(|s: &mut App, tx: &mut Tx| { back(s, tx); }).child(icon(&icons::BACK, 22.0).color(t.ink))
}

/// The bar above a note.
pub fn note_bar(s: &App, t: Theme) -> El {
    let bar = row().key("note-bar").instant_changes().w_full().h(BAR).px(6.0).items_center().child(back_button(s, t));
    let Some(h) = &s.open else { return bar };
    let id = h.id;
    let gone = h.trashed.is_some();
    let may = s.allowed(id, h.space, h.folder);
    let name = if s.under == Under::Title {
        el().key("bar-title").h(44.0).grow(1.0).min_w(0.0).justify_center().role("button").label("Back to the top").on_press(|_: &mut App, tx: &mut Tx| tx.scroll_to_y("page", 0.0))
            .child(text(title(h).to_owned()).font(t.ui_strong()).color(t.ink).w_full().truncate())
    } else {
        el().grow(1.0).min_w(0.0)
    };
    let only = (may != crate::sync::wire::Level::Edit)
        .then(|| el().size(30.0, 44.0).center().role("img").label(share::can(may)).child(icon(&icons::EYE, 18.0).color(t.soft)));
    let aa = el().key("look").w(42.0).h(44.0).radius(8.0).center().press_fill(t.wash).role("button").label("How the page looks").focusable(true).focus_ring(2.0, 0.0, t.ink)
        .on_press(|s: &mut App, tx: &mut Tx| popup::open(s, Menu::Look, tx)).child(text("Aa").font(t.ui_strong()).color(t.soft));
    let more = tool("more", &icons::MORE, "More", t).on_press(|s: &mut App, tx: &mut Tx| popup::open(s, Menu::More { at: At::Key("more".into()) }, tx));
    let put = gone.then(|| crate::ui::outline(t, "put-back", "Put back").h(34.0).on_press(move |s: &mut App, tx: &mut Tx| s.put_back(id, tx)));
    let open = public::of(s, id).is_some();
    let share = (s.can_sync() && !gone).then(|| {
        let b = crate::ui::outline(t, "share", "Share").h(34.0).px(12.0).radius(8.0).mr(2.0).on_press(|s: &mut App, tx: &mut Tx| { share::open_here(s, tx); });
        if open { b.gap(6.0).child(icon(&icons::GLOBE, 14.0).color(t.soft)) } else { b }
    });
    let bar = if s.under == Under::Nothing { bar } else { bar.border_sides([0.0, 0.0, 1.0, 0.0], t.hair) };
    bar.child(name).children(beside::faces(s, t, true)).children(remarks::button(s, t)).children(only).children(put).children(share).child(aa).child(more)
}

/// The tools where Search and New note were: what a line is, and what goes into the note.
pub fn tools(s: &App, t: Theme) -> Option<El> {
    if s.reads() || s.open.as_ref().is_none_or(|h| h.trashed.is_some()) {
        return None;
    }
    // Two pages, each as wide as the screen and with whole tools only. An arrow at the end leads to the other one.
    let page = s.pane.get();
    let wide = ((page - 12.0) / 7.0).floor();
    let one = |key: &'static str, i: &'static Icon, name: &'static str, f: fn(&mut App, &mut Tx)| {
        el().key(key).w(wide).min_w(wide).h(44.0).radius(8.0).center().press_fill(t.wash).role("button").label(name).focusable(true).focus_ring(2.0, -2.0, t.ink)
            .preserve_focus_on_press(true).on_press(move |s: &mut App, tx: &mut Tx| f(s, tx)).child(icon(i, 20.0).color(t.ink))
    };
    let side = |key: &'static str| row().key(key).w(page).min_w(page).justify_center().scroll_snap_align(ScrollSnapAlign::Start);
    let first = side("tools-first")
        .child(one("tool-heading", &icons::HEAD, "Heading", |s, tx| kind(s, Kind::Heading, tx)))
        .child(one("tool-tasks", &icons::TASKS, "Checklist", |s, tx| kind(s, Kind::Todo { level: 0, done: false, plan: Plan::NONE }, tx)))
        .child(one("tool-list", &icons::LIST, "List", |s, tx| kind(s, Kind::Bullet(0), tx)))
        .child(one("tool-picture", &icons::PIC, "Picture", |s, tx| {
            caret(s, tx);
            pictures::choose(true, tx);
        }))
        .child(one("tool-insert", &icons::PLUS, "Insert", insert))
        .child(one("tool-undo", &icons::UNDO, "Undo", |s, tx| if s.doc.undo() { editor::after(s, None, tx) }))
        .child(one("tools-on", &icons::CHEV, "More tools", |s, tx| tx.scroll_to("tools-row", s.pane.get(), 0.0)));
    let second = side("tools-second")
        .child(one("tools-back", &icons::BACK, "First tools", |_, tx| tx.scroll_to("tools-row", 0.0, 0.0)))
        .child(one("tool-redo", &icons::REDO, "Redo", |s, tx| if s.doc.redo() { editor::after(s, None, tx) }))
        .child(one("tool-shallower", &icons::SHALLOWER, "Less indented", |s, tx| indent(s, false, tx)))
        .child(one("tool-deeper", &icons::DEEPER, "More indented", |s, tx| indent(s, true, tx)))
        .child(one("tool-raise", &icons::RAISE, "Move the line up", |s, tx| nudge(s, false, tx)))
        .child(one("tool-lower", &icons::LOWER, "Move the line down", |s, tx| nudge(s, true, tx)));
    Some(el().w_full().h(TOOLS + s.room.get().bottom).border_sides([1.0, 0.0, 0.0, 0.0], t.hair).fill(t.paper).role("toolbar").label("Tools").key("tools")
        .child(row().key("tools-row").w_full().h(TOOLS).pt(4.0).scroll_x().scroll_snap_type(ScrollSnapType::Mandatory(ScrollSnapAxis::X)).child(first).child(second)))
}

fn indent(s: &mut App, deeper: bool, tx: &mut Tx) {
    if s.doc.focus().is_some() && s.doc.indent(deeper, tx.clock()) {
        editor::after(s, None, tx);
    }
}

fn nudge(s: &mut App, down: bool, tx: &mut Tx) {
    if let Some(id) = s.doc.focus() {
        crate::carry::nudge(s, id, down, tx);
    }
}

/// Before anybody touched the words, the tools work at the end of them.
fn caret(s: &mut App, tx: &mut Tx) {
    s.picked = None;
    s.left = false;
    let there = s.doc.selection().is_some_and(|x| s.doc.find(x.head.id).is_some_and(|i| i > 0));
    if !there && let Some(b) = s.doc.blocks().last() {
        let (id, end, fixed) = (b.id, b.edit.text.len(), b.kind.fixed() || s.doc.len() == 1);
        if fixed || end > 0 {
            s.doc.add_line_after(id, tx.clock());
        } else {
            s.doc.caret(id, end);
        }
    }
    if let Some(id) = s.doc.focus() {
        tx.focus(editor::field_key(id), false);
    }
}

fn kind(s: &mut App, k: Kind, tx: &mut Tx) {
    caret(s, tx);
    s.doc.set_kind(k, tx.clock());
    editor::after(s, None, tx);
}

/// The same menu as `/`, on a line of its own.
fn insert(s: &mut App, tx: &mut Tx) {
    caret(s, tx);
    let Some(id) = s.doc.focus() else { return };
    if s.slash.is_some() {
        return;
    }
    if s.doc.get(id).is_some_and(|b| !b.edit.text.is_empty() || !b.kind.takes_marks()) {
        s.doc.add_line_after(id, tx.clock());
    }
    s.doc.type_text("/", tx.clock());
    editor::after(s, Some(id), tx);
    format::follow(s, true, tx);
}

/// The page of a note lets go of the keyboard when a finger pulls it down.
pub fn page(e: El) -> El {
    e.keyboard_dismiss_mode(KeyboardDismissMode::Interactive).always_bounce_y(true)
}

// Sheets.

/// A menu as it comes up from the bottom. Pulling it down, or a press above it, closes it.
pub fn sheet(s: &App, t: Theme, key: &'static str, body: El, close: fn(&mut App, &mut Tx)) -> El {
    let (win, room) = (s.window.get(), s.room.get());
    let grip = el().w_full().h(22.0).justify_center().items_start().pt(8.0).child(el().size(36.0, 4.0).radius(2.0).fill(t.line));
    let most = (win.1 - room.top) * 0.86;
    let up = Transition::move_edge(Edge::Bottom).fade_last(0.01).springs(SpringPair::new(Spring::new(0.32, 0.0), Spring::new(0.22, 0.0)));
    let y = s.sheet.max(0.0);
    let body = col().key(key).instant_changes().pin(Some(0.0), None, None, Some(0.0)).w(win.0).max_h(most).fill(t.lift).clip_corners([20.0, 20.0, 0.0, 0.0])
        .transition(up).offset(0.0, y).offset_motion(if y > 0.0 { Spring::NONE } else { GOES }).claims_drag_axis(false)
        .on_drag(move |s: &mut App, d: &mut Drag, tx: &mut Tx| match d.phase {
            Phase::Move if d.touch() => s.sheet = d.dy.max(0.0),
            Phase::Up if s.sheet > 0.0 => {
                let quick = d.velocity()[1];
                let far = std::mem::take(&mut s.sheet);
                if !d.cancelled() && quick > -100.0 && (far > 90.0 || quick > 500.0) {
                    close(s, tx);
                }
            }
            _ => tx.live_only(),
        })
        .child(grip)
        .child(col().key("sheet-scroll").w_full().shrink().min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge()
            .child(col().w(win.0).pb(12.0 + room.bottom).pl(6.0 + room.left).pr(6.0 + room.right).child(body.w_full())));
    let shade = Color::BLACK.alpha(if t.dark { 0.58 } else { 0.18 });
    el().key(format!("{key}-shade")).absolute(0.0, 0.0).w(win.0).h(win.1).fill(shade).child(body.modal_tx(true, close))
}
