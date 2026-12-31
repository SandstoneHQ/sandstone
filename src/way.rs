//! The way back: from a note to where it was opened, and on again. A place is remembered as it was, with what it showed, how
//! far it was scrolled and what had the keyboard. The screens of a phone lie on each other, in `phone.rs`, so there it is only
//! asked what was searched for.

use rune::{El, Key, KeyEvent, PointerButton, ScrollAnchor, Tx, el, icon, text};

use crate::app::App;
use crate::apps::{self, Id, Page};
use crate::library::{Scope, title};
use crate::phone::Stop;
use crate::spaces::Within;
use crate::theme::{self, Theme};
use crate::{actions, find, icons, keys};

/// So many steps are remembered.
const MOST: usize = 60;

/// What was searched for, and the one that was chosen.
#[derive(Clone, Debug, PartialEq)]
pub struct Sought {
    pub words: String,
    pub pick: usize,
    pub wide: bool,
}

/// Somewhere, as it was when somebody left it.
#[derive(Clone, Debug)]
pub struct Step {
    page: Page,
    /// The note that was open, on the page of notes.
    note: Option<u64>,
    /// The search was open over it.
    sought: Option<Sought>,
    within: Within,
    scope: Scope,
    /// What an app showed: a folder, or a canvas.
    folder: Option<u64>,
    canvas: Option<u64>,
    at: [f32; 2],
    /// The line of the note at the top.
    line: Option<ScrollAnchor>,
    /// What had the keyboard.
    key: Option<String>,
    /// It was left for something in a list that is still there, so nothing has to say how to come back.
    quiet: bool,
    n: u64,
}

#[derive(Default)]
pub struct Way {
    back: Vec<Step>,
    on: Vec<Step>,
    /// It is going back or on, which isn't another step.
    goes: bool,
    /// The last step was from one note of the list to the next with the keys.
    walks: bool,
    /// How far a page is scrolled once its plugin has drawn it.
    rolls: Option<(Page, [f32; 2])>,
    /// Where a note that is on its way is scrolled to: the line at its top, or how far it is when that is under its last line.
    then: Option<(u64, Option<ScrollAnchor>, f32)>,
    n: u64,
}

impl Way {
    pub fn steps(&self) -> (usize, usize) {
        (self.back.len(), self.on.len())
    }
}

/// The folder that the page of an app shows.
fn folder(s: &App, page: Page) -> Option<u64> {
    match page {
        Page::One(id) => s.app_folder(id),
        Page::Plug(n) => s.plugs.by(n).and_then(|p| s.plug_folder(p)),
        _ => None,
    }
}

fn here(s: &mut App, sought: Option<Sought>, quiet: bool, tx: &mut Tx) -> Step {
    s.way.n += 1;
    let n = s.way.n;
    let notes = s.notes_page();
    let note = if notes { s.chosen() } else { None };
    if let Some(id) = s.open.as_ref().map(|h| h.id).filter(|id| note == Some(*id)) {
        // The line that is at the top now, as it is laid out.
        tx.read_anchors(format!("note{id:x}"), 1, move |s: &mut App, all: Vec<ScrollAnchor>, tx: &mut Tx| {
            let Way { back, on, .. } = &mut s.way;
            if let Some(x) = back.iter_mut().chain(on).find(|x| x.n == n) { x.line = all.into_iter().next() }
            tx.live_only();
        });
    }
    Step {
        page: s.apps.page, note, sought, within: s.within, scope: s.scope, folder: folder(s, s.apps.page), canvas: s.drawing().map(|c| c.0),
        at: if notes { [0.0, s.page_y] } else { s.app_at }, line: None, key: if notes { None } else { tx.focused().map(str::to_owned) }, quiet, n,
    }
}

/// Call it before something else is shown. `quiet` is for what was pressed in the sidebar or the list.
pub fn leave(s: &mut App, quiet: bool, tx: &mut Tx) {
    leave_from(s, None, quiet, tx);
}

/// The same from the search, which is there again on the way back.
pub fn leave_from(s: &mut App, sought: Option<Sought>, quiet: bool, tx: &mut Tx) {
    if s.way.goes { return }
    s.way.walks = false;
    if s.phone.get() {
        // Its screens are the way back.
        (s.way.back, s.way.on) = Default::default();
        return;
    }
    // There was nothing to come back to.
    if s.notes_page() && s.chosen().is_none() && sought.is_none() { return }
    let step = here(s, sought, quiet, tx);
    keep(s, step);
}

fn keep(s: &mut App, step: Step) {
    s.way.back.push(step);
    if s.way.back.len() > MOST { s.way.back.remove(0); }
    s.way.on.clear();
}

/// Another list is chosen. That is a step when another note comes with it, and else only a look at another list.
pub fn to_list(s: &mut App, f: impl FnOnce(&mut App)) {
    let was = s.chosen().filter(|_| !s.way.goes && !s.phone.get() && s.notes_page());
    let step = was.map(|_| here(s, None, true, &mut Tx::default()));
    as_one(s, f);
    if let Some(step) = step && s.chosen() != was {
        s.way.walks = false;
        keep(s, step);
    }
}

/// From one note of the list to the next. All of that is one step.
pub fn walk(s: &mut App, tx: &mut Tx) {
    if s.way.walks && s.notes_page() { return }
    leave(s, true, tx);
    s.way.walks = true;
}

/// What `f` does is one step, or none, however many places it passes through.
pub(crate) fn as_one<T>(s: &mut App, f: impl FnOnce(&mut App) -> T) -> T {
    let was = std::mem::replace(&mut s.way.goes, true);
    let out = f(s);
    s.way.goes = was;
    out
}

/// Before a note is opened, unless it is on the screen already.
pub fn to_note(s: &mut App, id: u64, quiet: bool, tx: &mut Tx) {
    if !s.notes_page() || s.chosen() != Some(id) { leave(s, quiet, tx) }
}

/// The plugins whose pages are one step away. What they drew last stays, so that nothing jumps.
pub(crate) fn near(s: &App) -> Vec<String> {
    let page = |p: Page| match p { Page::One(id) => crate::plug::of_app(id).map(str::to_owned), Page::Plug(n) => s.plugs.by(n).map(|p| p.about.id.clone()), _ => None };
    if s.phone.get() { return s.trail.stops().iter().rev().find_map(|x| if let Stop::App(p) = x { page(*p) } else { None }).into_iter().collect() }
    [&s.way.back, &s.way.on].into_iter().filter_map(|x| x.iter().rev().find(|x| there(s, x))).filter_map(|x| page(x.page)).collect()
}

/// A page that wasn't there any more has something on it now.
pub(crate) fn drawn(s: &mut App, tx: &mut Tx) {
    let Some((page, at)) = s.way.rolls.take() else { return };
    if page == s.apps.page {
        s.app_at = at;
        tx.scroll_to_instant(apps::SCROLL, at[0], at[1]);
    }
}

/// Whether it can be shown again.
fn there(s: &App, x: &Step) -> bool {
    match x.page {
        _ if x.sought.is_some() => true,
        Page::Notes => x.note.and_then(|n| s.note(n)).is_some_and(|h| h.trashed.is_none()),
        Page::One(id) => s.has_app(id),
        Page::Plug(n) => s.plugs.by(n).is_some_and(|p| p.about.page),
        Page::Project(id) => s.is_project(id),
        Page::Projects | Page::Today | Page::Apps | Page::Agents => true,
    }
}

fn name(s: &App, x: &Step) -> String {
    if x.sought.is_some() { return "Search".into() }
    match x.page {
        Page::Notes => x.note.and_then(|n| s.note(n)).map(|h| title(h).to_owned()).unwrap_or_default(),
        page => called(s, page, x.canvas),
    }
}

/// The name of a page, and of the canvas on it.
pub(crate) fn called(s: &App, page: Page, canvas: Option<u64>) -> String {
    match page {
        Page::Notes => "Notes".into(),
        Page::One(Id::Canvas) => canvas.and_then(|c| s.apps.canvas.all.iter().find(|k| k.id == c)).map_or("Canvas", |c| c.name.as_str()).to_owned(),
        Page::One(id) => id.info().name.into(),
        Page::Plug(n) => s.plugs.by(n).map(|p| p.about.name.clone()).unwrap_or_default(),
        Page::Project(id) => s.folder_name(Some(id)).to_owned(),
        Page::Projects => "Projects".into(),
        Page::Today => "Today".into(),
        Page::Apps => "Apps".into(),
        Page::Agents => "Agents".into(),
    }
}

/// Where the button leads, when the open note wasn't opened from the list beside it. What is gone since is passed over.
fn to(s: &App) -> Option<&Step> {
    if s.phone.get() || !s.notes_page() || s.way.back.last()?.quiet { return None }
    s.way.back.iter().rev().find(|x| there(s, x))
}

/// The page of this project is where the button leads, so nothing else has to.
pub fn leads_to_project(s: &App, id: u64) -> bool {
    to(s).is_some_and(|x| x.sought.is_none() && x.page == Page::Project(id))
}

/// How wide it is, in a bar with so much room.
pub fn width(s: &App, pane: f32) -> f32 {
    if to(s).is_some() { most(pane) + 40.0 } else { 0.0 }
}

fn most(pane: f32) -> f32 {
    (pane * 0.2).clamp(44.0, 150.0)
}

pub fn button(s: &App, t: Theme, pane: f32) -> Option<El> {
    let name = name(s, to(s)?);
    Some(rune::row().key("way-back").h(28.0).shrink_by(0.0).pl(5.0).pr(9.0).gap(4.0).items_center().radius(8.0).hover_fill(t.wash).press_fill(t.chosen)
        .role("button").label(format!("Back to {name}")).help(format!("Back to {name}")).help_keys(s.keys.caps("go_back")).focusable(true).focus_ring(2.0, 0.0, t.ink)
        .on_press(|s: &mut App, tx: &mut Tx| { back(s, tx); })
        .child(el().shrink_by(0.0).child(icon(&icons::BACK, 18.0).color(t.ink)))
        .child(text(name).font(theme::UI_ON).color(t.ink).max_w(most(pane)).min_w(0.0).truncate()))
}

pub fn back(s: &mut App, tx: &mut Tx) -> bool {
    if s.phone.get() { return crate::phone::back(s, tx) }
    turn(s, false, tx)
}

pub fn on(s: &mut App, tx: &mut Tx) -> bool {
    !s.phone.get() && turn(s, true, tx)
}

/// Its keys come before what a text does with them: on Linux Alt and an arrow is one word further there, as Ctrl and an arrow is too.
pub fn on_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !matches!(ev.key, Key::Left | Key::Right) && !(ev.mods.cmd || ev.mods.alt || ev.mods.ctrl) { return false }
    let Some(k) = keys::pressed(ev, tx.key_base(), keys::place(tx.physical_key())).filter(|k| keys::free(k)) else { return false };
    let Some(a) = actions::ALL.iter().find(|a| matches!(a.id, "go_back" | "go_forward") && s.keys.has(a, &k)) else { return false };
    if s.over.is_some() || s.quick.here || s.first() { return false }
    if !tx.key_repeat() { (a.run)(s, tx); }
    true
}

/// What has the keyboard when the step that was just made is taken back.
pub fn came_from(s: &mut App, key: Option<String>) {
    if let Some(x) = s.way.back.last_mut().filter(|x| x.page != Page::Notes) { x.key = key }
}

/// The buttons at the side of a mouse.
pub fn mouse(s: &mut App, b: PointerButton, tx: &mut Tx) -> bool {
    match b {
        PointerButton::Back => { back(s, tx); true }
        PointerButton::Forward => { on(s, tx); true }
        _ => false,
    }
}

fn turn(s: &mut App, on: bool, tx: &mut Tx) -> bool {
    // What lies over the note stays where it is, with its own way out.
    if s.over.is_some() || s.quick.here || s.first() { return false }
    // An older version or the web page of a note is over it too, and before that was the note.
    if !on && s.web.is_some() { crate::web::close(s, tx); return true }
    if !on && s.past.is_some() { crate::past::close(s, tx); return true }
    if !on && s.peek.is_some() && s.find.is_some() { find::close(s, tx); return true }
    if !on && s.peek.is_some() { crate::peek::back(s, tx); return true }
    let step = loop {
        let Some(x) = (if on { s.way.on.pop() } else { s.way.back.pop() }) else { return false };
        if there(s, &x) { break x }
    };
    let sought = s.find.as_ref().map(find::sought);
    // Whether the button is there again is up to how this step was made.
    let now = here(s, sought, step.quiet, tx);
    if on { s.way.back.push(now) } else { s.way.on.push(now) }
    (s.way.goes, s.way.walks) = (true, false);
    show(s, step, tx);
    s.way.goes = false;
    true
}

fn show(s: &mut App, x: Step, tx: &mut Tx) {
    s.save_now();
    if s.find.is_some() { find::close(s, tx) }
    // It is at the top when it comes, so nothing has to bring it there first.
    s.app_at = [0.0; 2];
    (s.menu, s.drawer, s.past, s.web, s.seek) = (None, false, None, None, None);
    let known = match x.within { Within::All => true, Within::Only(id) => id.is_none_or(|id| s.spaces.iter().any(|k| k.id == id)) };
    if known && s.within != x.within {
        s.change_within(x.within);
        s.relist();
    }
    let there_too = match x.scope { Scope::Folder(f) => s.folder(f).is_some_and(|f| s.shown().has(f.space)), Scope::Tag(t) => s.tags.iter().any(|k| k.0 == t), _ => true };
    let page = if there(s, &Step { sought: None, ..x.clone() }) { x.page } else { Page::Notes };
    let was = s.apps.page;
    if there_too && s.scope != x.scope {
        s.look_in(x.scope);
        s.apps.page = was;
    }
    match page {
        Page::Notes => {
            if let Some(id) = x.note.filter(|n| s.note(*n).is_some_and(|h| h.trashed.is_none())) {
                s.way.then = Some((id, x.line, x.at[1]));
                if s.open.as_ref().is_some_and(|h| h.id == id) { came(s, id, tx); }
                s.open_note(id);
                tx.scroll_into_view(format!("n{id:x}"));
            }
            s.apps.page = Page::Notes;
        }
        Page::Project(id) => {
            crate::project::show(s, id);
            crate::project::stay(s);
            s.step(Stop::App(page));
        }
        _ => {
            match page {
                Page::One(id) if s.app_folder(id) != x.folder && x.folder.is_none_or(|f| s.folder(f).is_some()) => s.show_folder(id, x.folder),
                Page::Plug(n) if folder(s, page) != x.folder && x.folder.is_none_or(|f| s.folder(f).is_some()) => {
                    if let Some(id) = s.plugs.by(n).map(|p| p.about.id.clone()) { s.show_plug_folder(&id, x.folder, tx) }
                }
                _ => {}
            }
            s.visit(page, tx);
            if let Some(c) = x.canvas.filter(|c| s.drawing().map(|d| d.0) != Some(*c) && s.apps.canvas.all.iter().any(|k| k.id == *c)) { apps::canvas::go(s, c, None, tx) }
        }
    }
    if page != Page::Notes {
        // It is drawn there from the first frame on.
        s.app_at = x.at;
        tx.scroll_to_instant(apps::SCROLL, x.at[0], x.at[1]);
        s.way.rolls = s.plug_page().and_then(|n| s.plugs.by(n)).filter(|p| p.drawn(None).is_none()).map(|_| (page, x.at));
        if let Some(k) = x.key { tx.focus_when_shown(k, true) }
    }
    if let Some(f) = x.sought { find::again(s, f, tx) }
}

/// The note is on the page now. True when this says where it is scrolled to.
pub(crate) fn came(s: &mut App, id: u64, tx: &mut Tx) -> bool {
    match s.way.then.take() {
        Some((n, Some(a), _)) if n == id => { tx.scroll_to_anchor(a); true }
        Some((n, None, y)) if n == id && y > 0.0 => { tx.scroll_to_instant("page", 0.0, y); true }
        _ => false,
    }
}
