//! A note over the page of an app. It is read and written there with the same page as everywhere, and the app stays
//! behind it as it was. Escape, or a press beside it, goes back to that. On a phone it comes up from the bottom, and
//! pulling its top down closes it.

use rune::{Color, Cursor, Drag, Edge, El, Phase, Spring, SpringPair, Transition, Tx, col, el, icon, row, text};

use crate::app::App;
use crate::doc::{Data, Doc, Kind};
use crate::icons;
use crate::list::{lit, tool};
use crate::popup::{self, At, Menu};
use crate::spaces::Within;
use crate::store::Head;
use crate::theme::{self, Theme};
use crate::{editor, vim, when};

pub struct Peek {
    /// What had the keyboard on the page behind it.
    from: Option<String>,
    /// The note that was open before, which is there again in the notes afterwards.
    was: Option<u64>,
    /// A new note as it began. It goes again when nothing was written in it.
    new: Option<Box<Head>>,
    /// The notes that links in it led away from.
    trail: Vec<u64>,
    /// How far a finger has pulled it down.
    pull: f32,
}

/// How wide and how tall it gets at most.
const W: f32 = 700.0;
const H: f32 = 860.0;
const BAR: f32 = 52.0;
/// On a phone: the part a finger pulls, and what stays to be seen of the page behind it.
const GRIP: f32 = 16.0;
const ABOVE: f32 = 36.0;

impl App {
    /// The notes themselves are on the screen, and not the page of an app.
    pub fn notes_page(&self) -> bool {
        self.apps.page == crate::apps::Page::Notes
    }

    /// Opens a note from the page of an app, over it.
    pub fn look_into(&mut self, id: u64, tx: &mut Tx) {
        // What somebody has to do opens over the page they were looked up from.
        if matches!(self.over, Some(crate::over::Over::Mate(_))) { crate::over::close(self, tx) }
        if !self.peeks() { return self.read_note(id, tx) }
        if self.note(id).is_none() { return }
        (self.menu, self.find, self.time) = (None, None, None);
        if self.peek.is_none() {
            self.peek = Some(Peek { from: tx.focused().map(str::to_owned), was: self.chosen().filter(|n| *n != id), new: None, trail: Vec::new(), pull: 0.0 });
        } else {
            let from = self.chosen().filter(|n| *n != id);
            let from = if self.drop_new() { None } else { from };
            if let (Some(p), Some(n)) = (&mut self.peek, from) { p.trail.push(n) }
        }
        self.left = true;
        self.under = Default::default();
        self.bring_here(id);
    }

    /// Notes open over the page that is shown.
    pub fn peeks(&self) -> bool {
        !self.notes_page()
    }

    /// A new note in `place` over the page of an app, ready for its title, as `f` leaves it.
    pub(crate) fn new_over(&mut self, place: crate::apps::Place, f: impl FnOnce(&mut Head), tx: &mut Tx) {
        self.over_with(place, vec![Data::new(Kind::Title, ""), Data::new(Kind::Text, "")], f, tx);
        // Closed without a word in it, it goes away again.
        let new = self.open.as_ref().and_then(|h| self.note(h.id)).cloned().map(Box::new);
        if let Some(p) = &mut self.peek { p.new = new }
        let title = self.doc.blocks()[0].id;
        self.doc.caret(title, 0);
    }

    /// The same with words in it already. The page stays behind it, and writing goes on after the last word.
    pub(crate) fn over_with(&mut self, place: crate::apps::Place, blocks: Vec<Data>, f: impl FnOnce(&mut Head), tx: &mut Tx) -> u64 {
        let (from, was) = match self.peek.take() {
            Some(p) => (p.from, p.was),
            None => (tx.focused().map(str::to_owned), self.chosen()),
        };
        self.save_now();
        (self.menu, self.find, self.welcome) = (None, None, false);
        let now = when::now();
        let folder = place.1.filter(|f| self.may_add(place.0, Some(*f)));
        let head = Head { id: crate::doc::new_id(), created: now, edited: now, folder, space: place.0, ..Head::default() };
        let id = head.id;
        self.doc = Doc::new(blocks);
        self.put_new(head);
        self.closed_note();
        self.changed(tx);
        self.place(id, f);
        self.peek = Some(Peek { from, was, new: None, trail: Vec::new(), pull: 0.0 });
        (self.left, self.under) = (false, Default::default());
        if let Some(last) = self.doc.blocks().last().map(|b| b.id) { self.doc.caret(last, 0) }
        vim::write(self);
        id
    }

    /// Takes the new note away when it is as it began. Whether it did.
    fn drop_new(&mut self) -> bool {
        let Some(new) = self.peek.as_mut().and_then(|p| p.new.take()) else { return false };
        let same = |h: &Head| Head { edited: new.edited, ..h.clone() } == *new;
        if !self.doc.is_empty() || !self.open.as_ref().is_some_and(same) { return false }
        let peek = self.peek.take();
        self.lose_note();
        self.drop_note(new.id);
        self.peek = peek;
        true
    }

    /// Another note takes the place of the one that is open over an app.
    pub(crate) fn swap(&mut self, id: u64) {
        editor::let_go(self);
        self.bring_here(id);
    }

    /// The note comes to the page, whatever else is on the screen.
    fn bring_here(&mut self, id: u64) {
        if self.open.as_ref().is_some_and(|h| h.id == id) { return self.loading = None }
        self.save_now();
        self.loading = Some(id);
        self.saver.load(id);
    }
}

/// Back to the page behind it, as it was.
pub fn close(s: &mut App, tx: &mut Tx) {
    editor::let_go(s);
    vim::left(s);
    (s.left, s.link, s.seek, s.remarks.open) = (true, None, None, None);
    if !s.drop_new() { s.save_now() }
    s.time = None;
    let Some(p) = s.peek.take() else { return };
    match p.was.filter(|n| s.note(*n).is_some()) {
        // Behind the page of an app a phone has no note open.
        _ if s.phone.get() => s.close_note(),
        Some(n) => s.bring_here(n),
        None => {}
    }
    if let Some(k) = p.from { tx.focus_when_shown(k, true) } else { tx.blur() }
    s.look_again();
}

/// The note that a link led here from, or the page behind it.
pub fn back(s: &mut App, tx: &mut Tx) {
    let Some(id) = before(s) else { return close(s, tx) };
    if let Some(p) = &mut s.peek { while p.trail.pop().is_some_and(|n| n != id) {} }
    editor::let_go(s);
    vim::left(s);
    (s.left, s.link, s.seek, s.remarks.open, s.under) = (true, None, None, None, Default::default());
    s.bring_here(id);
}

fn before(s: &App) -> Option<u64> {
    s.peek.as_ref()?.trail.iter().rev().copied().find(|n| s.note(*n).is_some_and(|h| h.trashed.is_none()))
}

/// The same note as a page of its own.
pub fn whole(s: &mut App, tx: &mut Tx) {
    if s.peek.is_none() { return }
    let Some(id) = s.chosen() else { return close(s, tx) };
    let left = s.left;
    let from = s.peek.take().and_then(|p| p.from);
    s.read_note(id, tx);
    crate::way::came_from(s, from);
    s.left = left;
    editor::take_back(s, tx);
}

/// How tall the page in it can be. It begins at the same height however long the note is, so that it doesn't move while somebody writes.
pub fn tall(s: &App) -> f32 {
    let free = s.theme().room.free(s.window.get()).1.1;
    H.min(free - top(free) - 32.0) - BAR
}

fn top(free: f32) -> f32 {
    (free * 0.1).clamp(32.0, 96.0)
}

fn width(win: f32) -> f32 {
    W.min(win - 48.0)
}

impl App {
    /// How wide the page of the note is, which is less over an app than beside the list.
    pub fn paper_w(&self) -> f32 {
        let room = self.room.get();
        if self.peek.is_some() { width(self.window.get().0 - room.left - room.right) } else { self.pane.get() }
    }
}

/// How far below the top of the note the window to find something in it is.
pub fn under_bar(s: &App) -> f32 {
    if s.peek.is_some() { GRIP + BAR } else { crate::phone::BAR }
}

/// On a phone.
fn sheet(s: &App, t: Theme, win: (f32, f32), pull: f32) -> El {
    let top = t.room.top + ABOVE;
    let comes = Transition::move_edge(Edge::Bottom).fade_last(0.01).springs(SpringPair::new(Spring::new(0.34, 0.0), Spring::new(0.24, 0.0)));
    let grip = el().w_full().h(GRIP).justify_center().items_start().pt(8.0).child(el().size(36.0, 4.0).radius(2.0).fill(t.line));
    let head = col().key("peek-head").w_full().claims_drag_axis(false).on_drag(|s: &mut App, d: &mut Drag, tx: &mut Tx| {
        let Some(p) = &mut s.peek else { return };
        match d.phase {
            Phase::Move if d.touch() => p.pull = d.dy.max(0.0),
            Phase::Up if p.pull > 0.0 => {
                let far = std::mem::take(&mut p.pull);
                let quick = d.velocity()[1];
                if !d.cancelled() && quick > -100.0 && (far > 120.0 || quick > 500.0) { close(s, tx) }
            }
            _ => tx.live_only(),
        }
    }).child(grip).child(bar(s, t, win.0));
    let writes = !s.left;
    let sheet = col().key("peek").instant_changes().absolute(0.0, top).w(win.0).h((win.1 - top).max(120.0)).pl(t.room.left).pr(t.room.right).clip_corners([20.0, 20.0, 0.0, 0.0]).fill(t.paper)
        .transition(comes).offset(0.0, pull).offset_motion(if pull > 0.0 { Spring::NONE } else { Spring::new(0.3, 0.0) })
        .role("dialog").label(s.open.as_ref().map_or("Note", |h| crate::library::title(h)).to_owned()).on_escape(close).on_press(|_: &mut App| {})
        .child(head).child(crate::phone::page(editor::paper(s, t))).children(writes.then(|| crate::phone::tools(s, t)).flatten()).children(crate::seek::view(s, t));
    let shade = el().key("peek-shade").absolute(0.0, 0.0).w(win.0).h(win.1).fill(Color::BLACK.alpha(if t.dark { 0.58 } else { 0.24 })).role("presentation").on_press(close);
    el().key("peek-over").absolute(0.0, 0.0).w(win.0).h(win.1).child(shade).child(sheet)
}

pub fn view(s: &App, win: (f32, f32)) -> Option<El> {
    let pull = s.peek.as_ref()?.pull;
    let t = s.note_theme();
    if t.phone { return Some(sheet(s, t, win, pull)) }
    let free = t.room.free(win).1;
    let w = width(free.0);
    let shade = el().key("peek-shade").absolute(0.0, 0.0).w(win.0).h(win.1).fill(Color::BLACK.alpha(if t.dark { 0.5 } else { 0.16 })).role("presentation").on_press(close);
    let (near, far) = if t.dark { (0.4, 0.6) } else { (0.08, 0.2) };
    let sheet = col().key("peek").instant_changes().w(w).radius(16.0).clip_corners([16.0; 4]).fill(t.paper).border(1.0, if t.dark { t.line } else { t.hair })
        .shadow(3.0, 10.0, Color::BLACK.alpha(near)).shadow(18.0, 48.0, Color::BLACK.alpha(far))
        .role("dialog").label(s.open.as_ref().map_or("Note", |h| crate::library::title(h)).to_owned()).on_escape(close)
        // What is beside the words of the page is not beside the window.
        .on_press(|_: &mut App| {})
        .child(bar(s, t, w)).child(editor::paper(s, t)).children(crate::seek::view(s, t));
    Some(el().key("peek-over").absolute(0.0, 0.0).w(win.0).h(win.1).child(shade)
        .child(el().absolute((win.0 + t.room.left - t.room.right - w) / 2.0, t.room.top + top(free.1)).child(sheet)))
}

fn bar(s: &App, t: Theme, w: f32) -> El {
    let bar = row().key("peek-bar").w_full().h(BAR).pl(if t.phone { 14.0 } else { 22.0 }).pr(if t.phone { 4.0 } else { 12.0 }).gap(if t.phone { 2.0 } else { 6.0 }).items_center();
    let bar = if s.under == crate::app::Under::Nothing { bar } else { bar.border_sides([0.0, 0.0, 1.0, 0.0], t.hair) };
    let close = tool("peek-close", &icons::X, "Close", t).help_keys(["Esc"]).on_press(close);
    let whole = crate::ui::outline(t, "peek-whole", "Open note").h(if t.phone { 36.0 } else { 30.0 }).gap(6.0).on_press(whole);
    let Some(h) = s.open.as_ref().filter(|h| s.chosen() == Some(h.id)) else { return bar.child(el().grow(1.0)).child(whole).child(close) };
    let id = h.id;
    let space = h.space.filter(|_| s.within == Within::All && !(t.phone && h.folder.is_some())).map(|_| s.space_name(h.space).to_owned());
    let place = space.map_or_else(|| s.home_of(h).to_owned(), |x| if h.folder.is_some() { format!("{x} / {}", s.home_of(h)) } else { x });
    let back = before(s).and_then(|n| s.note(n)).map(|h| {
        let name = format!("Back to {}", crate::library::title(h));
        tool("peek-back", &icons::BACK, name, t).help_keys(s.keys.caps("go_back")).ml(-8.0).on_press(back)
    });
    let place = row().key("crumb").h(t.tall(28.0)).min_w(0.0).shrink().px(6.0).gap(6.0).radius(6.0).items_center().hover_fill(t.wash).cursor(Cursor::Pointer).role("button").label(place.clone())
        .help("Move to folder").focusable(true).focus_ring(2.0, 0.0, t.ink).on_press(move |s: &mut App, tx: &mut Tx| popup::move_note(s, id, At::Key("crumb".into()), tx))
        .child(icon(h.folder.map_or(&icons::INBOX, |f| s.folder_icon(f)), 16.0).color(s.tint(h.folder, t))).child(text(place).font(theme::UI).color(t.soft).min_w(0.0).truncate());
    let more = tool("more", &icons::MORE, "More", t).on_press(|s: &mut App, tx: &mut Tx| popup::open(s, Menu::More { at: At::Key("more".into()) }, tx));
    let only = s.allowed(id, h.space, h.folder);
    let only = (only != crate::sync::wire::Level::Edit).then(|| text(crate::share::can(only)).font(theme::UI_SMALL).color(t.soft).px(6.0));
    let bar = bar.children(back).child(row().grow(1.0).min_w(0.0).items_center().child(place));
    // The rest is in the note itself, which is one press away.
    if t.phone { return bar.children(crate::remarks::button(s, t)).child(more).child(whole).child(close) }
    bar.children(vim::chip(s, t)).children(crate::beside::faces(s, t, w < 520.0)).children(crate::remarks::button(s, t)).children(only)
        .children(crate::share::button(s, t, w < 520.0).filter(|_| h.trashed.is_none())).child(lit(more, matches!(s.menu, Some(Menu::More { .. })), t))
        .child(whole).child(close)
}
