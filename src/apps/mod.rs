//! Apps: other ways to look at the same notes. Each has a page of its own, and nothing it shows is kept anywhere but
//! in the notes. Take one away and they are as they were.

pub mod calendar;
pub mod canvas;
pub mod inset;
pub mod kanban;
pub mod lanes;
pub mod people;
pub mod shop;
pub mod table;
pub mod tasks;

use std::collections::{HashMap, HashSet};

use rune::{Color, El, Icon, Tx, col, el, hex, icon, row, text};

use crate::actions::Part;
use crate::app::App;
use crate::library::{COLORS, Scope, Undo};
use crate::list::{lit, tool};
use crate::menu::{item, line};
use crate::popup::{self, At, Menu};
use crate::spaces::Within;
use crate::store::{Head, Write};
use crate::theme::{self, Theme};
use crate::{editor, icons, logos, over, side, spaces, vim};
use crate::ui::SoftEdge;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Id {
    Kanban,
    Calendar,
    Tasks,
    Table,
    Canvas,
    People,
}

pub struct Info {
    pub id: Id,
    pub key: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub logo: &'static Icon,
    /// What it may do with notes. None opens a file by itself.
    pub notes: &'static str,
    pub files: &'static str,
    /// What it connects to, if it does.
    pub net: Option<&'static str>,
    pub part: Part,
    /// The action that opens it.
    pub opens: &'static str,
    /// Somebody new has it.
    first: bool,
}

const NO_FILES: &str = "Never opens any";

pub static ALL: [Info; 6] = [
    Info { id: Id::Kanban, key: "kanban", name: "Board", about: "Move notes across a board.", logo: &logos::KANBAN,
        notes: "Read and change notes in folders you choose", files: NO_FILES, net: None, part: Part::Kanban, opens: "kanban_read", first: true },
    Info { id: Id::Calendar, key: "calendar", name: "Calendar", about: "Events, and notes and tasks with a date.", logo: &logos::CALENDAR,
        notes: "Read and change dates on your notes", files: NO_FILES, net: Some("Only to calendars you add by their link"), part: Part::Calendar, opens: "calendar_read", first: true },
    Info { id: Id::Tasks, key: "tasks", name: "Tasks", about: "Checkboxes and cards that are to do, in one list.", logo: &logos::TASKS,
        notes: "Read and tick checklists in your notes", files: NO_FILES, net: None, part: Part::Tasks, opens: "tasks_read", first: true },
    Info { id: Id::Table, key: "table", name: "Table", about: "See notes as rows and sort them.", logo: &logos::TABLE,
        notes: "Read and change notes in folders you choose", files: NO_FILES, net: None, part: Part::Table, opens: "table_read", first: false },
    Info { id: Id::Canvas, key: "canvas", name: "Canvas", about: "Draw systems and ideas.", logo: &logos::CANVAS,
        notes: "Read notes you place on it", files: NO_FILES, net: None, part: Part::Canvas, opens: "canvas_read", first: false },
    Info { id: Id::People, key: "people", name: "People", about: "Phone numbers, emails and notes about people.", logo: &logos::PEOPLE,
        notes: "Read notes about people, and change their phone and email", files: "Opens a contacts file when you choose one", net: None, part: Part::People, opens: "people_read", first: true },
];

impl Id {
    pub fn info(self) -> &'static Info {
        &ALL[self as usize]
    }

    fn read(s: &str) -> Option<Id> {
        ALL.iter().find(|a| a.key == s).map(|a| a.id)
    }

    /// Whose actions these are.
    pub fn of(p: Part) -> Option<Id> {
        ALL.iter().find(|a| a.part == p).map(|a| a.id)
    }
}

/// What the window shows beside the sidebar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Notes,
    /// Every app there is.
    Apps,
    Agents,
    One(Id),
    /// That of a plugin, by its number.
    Plug(u64),
    /// How one project goes, beside the list of its notes.
    Project(u64),
    /// All of them.
    Projects,
    /// What there is to do and what is on today.
    Today,
}

/// A folder, or the Inbox of a space.
pub type Place = (spaces::Id, Option<u64>);

#[derive(Default)]
pub struct Apps {
    pub page: Page,
    pub projects: crate::project::Projects,
    have: Vec<Id>,
    /// The folder that each app shows. Without one it shows all of them.
    folders: HashMap<Id, u64>,
    /// The one folder that the calendar shows, when it was opened from there.
    pub only: Option<u64>,
    pub outside: calendar::outside::Outside,
    pub ours: calendar::ours::Ours,
    pub tasks: tasks::Tasks,
    pub canvas: canvas::Canvases,
    /// Where a dragged card or entry would go, and the block of the note that is in.
    pub drop: Option<Drop>,
    pub over: Option<u64>,
    /// How many months a calendar in a note is from this one.
    pub turned: HashMap<u64, i64>,
    /// What somebody does with the hours of a week.
    pub week: calendar::week::Week,
    /// Columns that show all of their cards.
    pub long: HashSet<String>,
    /// New cards that somebody is writing the names of, in their column.
    pub adds: Option<Box<lanes::Adds>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Drop {
    /// The column by its place, and the card it would be above.
    Lane(usize, Option<u64>),
    Day(i64),
    /// A day of a week, at this minute, or over its hours.
    Hour(i64, Option<u16>),
}

/// Where a board or a month is drawn. In a note its parts have keys of their own: the list beside it has the same notes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct On {
    pub block: Option<u64>,
    /// Not only a picture.
    pub live: bool,
}

impl On {
    pub const PAGE: On = On { block: None, live: true };
    pub const STILL: On = On { block: None, live: false };

    pub fn key(self, k: impl std::fmt::Display) -> String {
        self.block.map_or_else(|| k.to_string(), |b| format!("{b:x}-{k}"))
    }

    /// Something is dragged over this one.
    fn drop(self, s: &App) -> Option<&Drop> {
        s.apps.drop.as_ref().filter(|_| self.live && s.apps.over == self.block)
    }
}

/// The key of a part of a board or a month as it is on its page, when it is in `block`.
fn own_key(key: &str, block: Option<u64>) -> Option<&str> {
    match block {
        None => Some(key),
        Some(b) => key.split_once('-').filter(|(a, _)| u64::from_str_radix(a, 16) == Ok(b)).map(|x| x.1),
    }
}

/// The part of a page that scrolls, and what is in it.
pub const SCROLL: &str = "app-scroll";
pub const BODY: &str = "app-body";

impl Apps {
    /// From what was kept, or as somebody new has them.
    pub fn read(have: Option<String>, folders: &str) -> Apps {
        let have = match have {
            Some(s) => s.split(' ').filter_map(Id::read).collect(),
            None => ALL.iter().filter(|a| a.first).map(|a| a.id).collect(),
        };
        let folders = folders.lines().filter_map(|l| {
            let (app, folder) = l.split_once(' ')?;
            Some((Id::read(app)?, u64::from_str_radix(folder, 16).ok()?))
        }).collect();
        Apps { have, folders, ..Apps::default() }
    }
}

impl Apps {
    pub fn added(&self) -> &[Id] {
        &self.have
    }
}

impl App {
    /// In the order they always have.
    pub fn my_apps(&self) -> impl Iterator<Item = &'static Info> {
        ALL.iter().filter(|a| self.has_app(a.id))
    }

    pub fn has_app(&self, id: Id) -> bool {
        // Which ones its person has isn't told to an agent elsewhere.
        self.is_client() || self.apps.have.contains(&id)
    }

    /// A note is on the screen, or would be if one was open.
    pub fn in_notes(&self) -> bool {
        self.notes_page() || self.peek.is_some()
    }

    pub fn in_app(&self, id: Id) -> bool {
        self.apps.page == Page::One(id)
    }

    /// Shows a page instead of the notes.
    pub fn visit(&mut self, to: Page, tx: &mut Tx) {
        if self.peek.is_some() { crate::peek::close(self, tx) }
        (self.find, self.menu, self.over, self.drawer, self.welcome) = (None, None, None, false, false);
        self.keep_prefs();
        let new = self.apps.page != to;
        if new {
            crate::way::leave(self, true, tx);
            self.save_now();
            // The words let go of the keyboard. A row of the sidebar that was pressed keeps it.
            if tx.focus_within("side") {
                editor::let_go(self);
                vim::left(self);
                self.left = true;
            } else {
                editor::leave(self, tx);
            }
            (self.past, self.web, self.seek, self.link, self.picked, self.letters) = (None, None, None, None, None, 0);
            self.apps.page = to;
            self.measure();
            tasks::opened(self);
            // Not when it is there already: Rune adds up the heights of all rows for it, which is felt with thousands.
            if self.app_at != [0.0; 2] { tx.scroll_to_instant(SCROLL, 0.0, 0.0) }
            // It may have been opened from the search or another page, with its row out of sight.
            if self.side_shown.get() && !self.phone.get() { tx.scroll_into_view(crate::walk::side_row(self)) }
        }
        self.step(crate::phone::Stop::App(to));
        self.look_again();
        if new { crate::plug::visited(self, tx) }
        if let (true, Page::One(id)) = (new, to) { crate::count::app(self, id) }
    }

    /// Opens an app, or offers it to somebody who doesn't have it.
    pub fn open_app(&mut self, id: Id, tx: &mut Tx) {
        if id == Id::Calendar { self.apps.only = None }
        if self.has_app(id) { self.visit(Page::One(id), tx) } else { shop::offer(self, id, tx) }
    }

    /// The folder that the open page of an app is of.
    pub fn page_folder(&self) -> Option<u64> {
        if let Page::One(id) = self.apps.page { self.app_folder(id) } else { None }
    }

    /// Notes changed, or something else is shown. Works out again what the open page can't do as it is drawn.
    pub fn look_again(&mut self) {
        crate::project::settle(self);
        self.plugs.changed();
        match self.apps.page {
            Page::Project(_) | Page::Projects => self.ask_projects(),
            Page::Apps | Page::Today => self.ask_tasks(),
            Page::Notes | Page::Agents | Page::Plug(_) | Page::One(_) => {}
        }
        if self.in_notes() {
            crate::who::again(self);
            // A month in the note has tasks in it, and the cards of a board say how many are done.
            if self.doc.blocks().iter().any(|b| matches!(b.kind, crate::doc::Kind::Inset(x) if matches!(x.app, Id::Calendar | Id::Kanban))) { self.ask_tasks() }
        }
        // In a note that is soon enough together with what a plugin hears.
        if !self.notes_page() { table::again(self); people::again(self) }
    }

    /// The same for an app that is only offered.
    pub(crate) fn look_again_at(&mut self, id: Id) {
        match id {
            Id::Tasks | Id::Calendar => self.ask_tasks(),
            _ => {}
        }
    }

    fn keep_apps(&self) {
        let have: Vec<&str> = self.my_apps().map(|a| a.key).collect();
        self.saver.write(Write::Setting("apps", have.join(" ")));
    }

    pub fn add_app(&mut self, id: Id) {
        if !self.has_app(id) {
            self.apps.have.push(id);
            self.keep_apps();
        }
    }

    /// The app goes. The notes stay as they are.
    pub fn drop_app(&mut self, id: Id, tx: &mut Tx) {
        self.lose_app(id);
        if self.in_app(id) {
            self.visit(Page::Apps, tx);
        }
        self.say(format!("{} removed. Your notes are unchanged.", id.info().name), Some(Undo::App(id, true)), tx);
    }

    pub(crate) fn lose_app(&mut self, id: Id) {
        self.apps.have.retain(|x| *x != id);
        self.keep_apps();
    }

    /// The folder an app shows, if it is still there and in the space that is open.
    pub fn app_folder(&self, id: Id) -> Option<u64> {
        let f = self.folder(if id == Id::Calendar { self.apps.only? } else { *self.apps.folders.get(&id)? })?;
        self.shown().has(f.space).then_some(f.id)
    }

    pub fn show_folder(&mut self, id: Id, folder: Option<u64>) {
        if id == Id::Calendar {
            // It keeps which folders are hidden, and has only one while it is open from there.
            self.apps.only = folder;
            return self.look_again();
        }
        match folder {
            Some(f) => self.apps.folders.insert(id, f),
            None => self.apps.folders.remove(&id),
        };
        let mut all: Vec<String> = self.apps.folders.iter().map(|(a, f)| format!("{} {f:x}", a.info().key)).collect();
        all.sort();
        self.saver.write(Write::Setting("app-folders", all.join("\n")));
        self.apps.long.clear();
        self.look_again();
    }

    /// The notes of a folder and those below it, or all that the open space shows.
    pub fn notes_in(&self, folder: Option<u64>) -> impl Iterator<Item = &Head> {
        let inside = folder.map(|f| self.inside(f));
        let aside = self.left_out(folder);
        self.notes.iter().filter(move |h| h.trashed.is_none() && !aside.has(h) && match &inside {
            Some(all) => h.folder.is_some_and(|f| all.contains(&f)),
            None => self.shown().has(h.space),
        })
    }

    /// The colour of a folder where folders are told apart by it. One without a colour gets one that no folder
    /// before it has.
    pub fn tint(&self, folder: Option<u64>, t: Theme) -> Color {
        let Some(id) = folder else { return t.soft };
        let own = |f: &crate::store::Folder| f.color.as_deref().and_then(hex);
        let mut free = COLORS.iter().map(|c| c.1).filter(|c| !self.folders.iter().any(|f| f.color.as_deref() == Some(*c))).collect::<Vec<_>>();
        if free.is_empty() {
            free = COLORS.iter().map(|c| c.1).collect();
        }
        let mut n = 0;
        for f in &self.folders {
            let mine = own(f);
            if f.id == id {
                return mine.or_else(|| hex(free[n % free.len()])).unwrap_or(t.soft);
            }
            n += usize::from(mine.is_none());
        }
        t.soft
    }

    /// A new note in `place`, open for its title, as `f` leaves it.
    pub fn note_at(&mut self, place: Place, f: impl FnOnce(&mut Head), tx: &mut Tx) {
        if self.peeks() { return self.new_over(place, f, tx) }
        crate::way::leave(self, false, tx);
        crate::way::as_one(self, |s| s.new_at(place, f, tx));
    }

    fn new_at(&mut self, place: Place, f: impl FnOnce(&mut Head), tx: &mut Tx) {
        self.reach(place.0);
        // The space comes first: an Inbox is that of the space that is open.
        if self.within == Within::All && place.0.is_some() && place.1.is_none() {
            self.enter(Within::Only(place.0));
        }
        self.look_in(place.1.map_or(Scope::Inbox, Scope::Folder));
        self.new_note(tx);
        if let Some(id) = self.chosen() {
            self.place(id, f);
        }
    }

    /// A new note there that says something already. The caret is in its last line.
    pub fn note_with(&mut self, place: Place, blocks: Vec<crate::doc::Data>, f: impl FnOnce(&mut Head), tx: &mut Tx) -> Option<u64> {
        let list = self.in_notes();
        crate::way::leave(self, list, tx);
        self.reach(place.0);
        if self.within == Within::All && place.0.is_some() && place.1.is_none() {
            self.enter(Within::Only(place.0));
        }
        self.look_in(place.1.map_or(Scope::Inbox, Scope::Folder));
        (self.welcome, self.menu, self.over, self.drawer) = (false, None, None, false);
        self.add(blocks, tx);
        self.left = false;
        let last = self.doc.blocks().last()?.id;
        self.doc.caret(last, 0);
        vim::write(self);
        let id = self.open.as_ref()?.id;
        self.place(id, f);
        Some(id)
    }

    /// The same, over the page of an app when one is open, so that nobody loses their place there.
    pub fn begin_note(&mut self, place: Place, blocks: Vec<crate::doc::Data>, f: impl FnOnce(&mut Head), tx: &mut Tx) -> Option<u64> {
        if self.peeks() { Some(self.over_with(place, blocks, f, tx)) } else { self.note_with(place, blocks, f, tx) }
    }

    /// Opens a note from an app, in a list that has it.
    pub fn read_note(&mut self, id: u64, tx: &mut Tx) {
        let Some((space, folder)) = self.note(id).map(|h| (h.space, h.folder)) else { return };
        crate::way::to_note(self, id, false, tx);
        self.reach(space);
        if !self.rows.iter().any(|r| matches!(r, crate::library::Row::Note(n) if self.notes[*n].id == id)) {
            self.look_in(folder.map_or(Scope::All, Scope::Folder));
        }
        self.open_note(id);
        tx.scroll_into_view(format!("n{id:x}"));
    }
}

// Drawing.

/// The page of an app, where the list and the note are otherwise.
pub fn view(s: &App, t: Theme, page: Page, narrow: bool, win: (f32, f32)) -> El {
    // Under the bar, inside the line around the sheet.
    let room = (s.pane.get(), if t.phone { win.1 - s.room.get().top - crate::phone::BAR } else { win.1 - s.room.get().top - s.room.get().bottom - 16.0 - 2.0 - BAR });
    let body = match page {
        Page::Notes => el(),
        Page::Apps => shop::view(s, t, room),
        Page::Agents => crate::agents::view::view(s, t, room),
        Page::Plug(n) => crate::plug::view::page(s, t, n, room),
        Page::Project(id) => crate::project::view(s, t, id, room),
        Page::Projects => crate::project::overview(s, t, room),
        Page::Today => crate::today::view(s, t, room),
        Page::One(id) => crate::plug::view::page(s, t, crate::plug::of_app(id).map_or(0, crate::plug::num), room),
    };
    col().key("app").instant_changes().grow(1.0).min_w(0.0).h_full().child(bar(s, t, page, narrow)).child(body)
}

const BAR: f32 = 48.0;

/// The room under the bar, which scrolls.
pub(crate) fn scroll(body: El) -> El {
    col().key(SCROLL).w_full().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false })
        .scroll_drag_auto_scroll(rune::DragAutoScroll::default().on_pointer_drag(true))
        .on_scroll_offset_state(|s: &mut App, at, tx| {
            s.app_at = at.offset;
            tx.live_only();
        })
        .child(body.key(BODY))
}

fn bar(s: &App, t: Theme, page: Page, narrow: bool) -> El {
    let panel = tool("panel", &icons::PANEL, "Show or hide sidebars", t).help_keys(s.keys.caps("go_panels"))
        .on_press(move |s: &mut App| if narrow { s.drawer = !s.drawer } else { s.next_panels() });
    let panel = panel.children(crate::news::hidden(s, t, narrow));
    let bar = row().key("app-bar").w_full().items_center();
    let bar = if t.phone { bar.h(crate::phone::BAR).px(6.0).child(crate::phone::back_button(s, t)) } else { s.moves_window(bar.h(BAR).pl(s.beside_lights(s.bar_first(), 10.0)).pr(10.0).gap(4.0).child(panel)) };
    let head = |i: &'static Icon, name: String| {
        row().px(6.0).gap(9.0).items_center().children((!t.phone).then(|| icon(i, 20.0))).child(text(name).font(theme::UI_HEAD).color(t.ink))
    };
    if let Page::Plug(n) = page {
        let a = s.plugs.by(n).map(|p| p.about.clone()).unwrap_or_default();
        let name = row().px(6.0).gap(9.0).items_center().children((!t.phone).then(|| crate::plug::view::tile(&a, 20.0))).child(text(if let Some(m) = calendar::page_name(s) { m } else if a.name.is_empty() { "Plugin".into() } else { a.name }).font(theme::UI_HEAD).color(t.ink).min_w(0.0).truncate());
        let on = s.drawing().is_some();
        let bar = bar.child(row().key("bar-lead").grow(1.0).min_w(0.0).items_center().child(name).children(choose(s, t, page)).children(crate::plug::view::lead(s, t, n))).children(crate::plug::view::tail(s, t, n)).children(calendar::more(s, t)).children(if on { crate::beside::faces(s, t, narrow) } else { None }).children(if on { crate::remarks::button(s, t) } else { None }).children(if on { crate::share::button(s, t, narrow) } else { None });
        return bar.children(crate::plug::view::bar(s, t, n));
    }
    let Page::One(id) = page else {
        let name = match page { Page::Agents => "Agents", Page::Projects => "Projects", Page::Today => "Today", Page::Project(_) => "", _ => "Apps" };
        let tools = match page { Page::Project(id) => crate::project::tools(s, t, id), Page::Projects if s.projects().next().is_some() => Some(crate::project::new_button(s, t)), _ => None };
        return bar.child(row().px(if name.is_empty() { 0.0 } else { 6.0 }).child(text(name).font(theme::UI_HEAD).color(t.ink))).children(tools.map(|b| row().grow(1.0).justify_end().child(b)));
    };
    let info = id.info();
    let name = if id == Id::Calendar { calendar::name_of(s) } else { info.name.to_owned() };
    let kit = crate::plug::of_app(id).map(crate::plug::num);
    let folder = choose(s, t, page).or_else(|| kit.and_then(|n| crate::plug::view::lead(s, t, n)));
    let more = tool("app-more", &icons::MORE, "About this app", t)
        .on_press(move |s: &mut App, tx: &mut Tx| popup::open(s, Menu::About { app: id, at: At::Key("app-more".into()) }, tx));
    // A phone has its way back, and little room.
    let views = s.page_folder().filter(|_| !t.phone && VIEWS.iter().any(|v| v.0 == id)).and_then(|f| views(s, t, f, s.pane.get() < 780.0));
    bar.child(row().key("bar-lead").grow(1.0).min_w(0.0).items_center().child(head(info.logo, name)).children(folder.map(|f| row().key("bar-folder").min_w(0.0).shrink().items_center().child(f))).children(views.map(|v| el().key("bar-views").ml(10.0).child(v))))
        .children(kit.and_then(|n| crate::plug::view::tail(s, t, n)))
        .children(if id == Id::Calendar { kit.and_then(|n| calendar::button(s, t, n)) } else { None })
        .children(calendar::more(s, t))
        .children(if id == Id::Canvas { crate::beside::faces(s, t, narrow) } else { None })
        .children(if id == Id::Canvas { crate::remarks::button(s, t) } else { None })
        .children(if id == Id::Canvas && s.drawing().is_some() { crate::share::button(s, t, narrow) } else { None })
        .child(lit(more, matches!(s.menu, Some(Menu::About { .. })), t))
}

/// The folder that a page is of, and the way to another.
fn choose(s: &App, t: Theme, page: Page) -> Option<El> {
    let plug = match page { Page::Plug(n) => s.plugs.by(n), Page::One(id) => crate::plug::of_app(id).and_then(|p| s.plugs.get(p)), _ => None };
    // Calendar has its own way to choose, and Canvas is of no folder.
    if page == Page::One(Id::Calendar) || plug.is_some_and(|p| !p.about.folders) { return None }
    let now = match page { Page::One(id) => s.app_folder(id), _ => plug.and_then(|p| s.plug_folder(p)) };
    let open = matches!(&s.menu, Some(Menu::Which { .. }));
    let name = now.map_or("All folders", |f| s.folder_name(Some(f)));
    let b = row().key("app-folder").min_w(0.0).shrink().h(t.tall(28.0)).pl(7.0).pr(5.0).gap(3.0).items_center().radius(6.0).hover_fill(t.wash).role("button")
        .label(format!("Folder, {name}")).help("Choose a folder").focusable(true).focus_ring(2.0, 0.0, t.ink)
        .on_press(move |s: &mut App, tx: &mut Tx| popup::open(s, Menu::Which { of: page, at: At::Key("app-folder".into()) }, tx))
        .child(text(name.to_owned()).font(theme::UI).color(t.soft).max_w(220.0).truncate()).child(icon(&icons::DOWN, 14.0).color(t.soft));
    Some(row().gap(1.0).min_w(0.0).shrink().items_center().child(text("/").font(theme::UI).color(t.soft)).child(lit(b, open, t)))
}

/// The apps in the sidebar.
pub fn side(s: &App, t: Theme) -> El {
    let all = s.apps.page == Page::Apps;
    let (head, plus) = if t.phone { (row().w_full().h(44.0).mt(14.0), (44.0, 44.0)) } else { (row().w_full().h(28.0).mt(16.0).pl(9.0).pr(4.0), (24.0, 24.0)) };
    let head = head.items_center()
        .child(text("Apps").font(theme::UI_LABEL).color(t.soft).grow(1.0))
        .child(el().key("all-apps").size(plus.0, plus.1).mr(if t.phone { -12.0 } else { 0.0 }).radius(6.0).center().fill(if all { t.chosen } else { Color::TRANSPARENT }).hover_fill(t.chosen)
            .role("button").label("All apps").help("All apps").help_keys(s.keys.caps("go_apps")).focusable(true).focus_ring(2.0, 0.0, t.ink)
            .on_press(|s: &mut App, tx: &mut Tx| s.visit(Page::Apps, tx))
            .child(icon(&icons::PLUS, t.pic()).color(t.soft)));
    let one = |a: &'static Info| {
        let on = s.in_app(a.id) && !t.phone;
        side::frame(t, format!("side-{}", a.key))
            .fill(if on { t.chosen } else { Color::TRANSPARENT }).hover_fill(if on { t.chosen } else { t.wash })
            .role("button").label(a.name).focusable(true).focus_ring(2.0, -2.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| s.open_app(a.id, tx))
            .on_secondary_press(move |s: &mut App, p, tx| popup::open(s, Menu::About { app: a.id, at: At::Point([p.x, p.y]) }, tx))
            .child(icon(a.logo, if t.phone { 20.0 } else { 18.0 }))
            .child(text(a.name).font(if on { theme::UI_ON } else { t.ui() }).color(t.ink).grow(1.0).min_w(0.0).truncate())
    };
    col().w_full().child(head).children(s.my_apps().map(one)).children(crate::plug::view::rows(s, t))
}

/// The folders an app can show.
pub fn which_menu(s: &App, t: Theme, of: Page) -> El {
    let id = if let Page::Plug(n) = of { s.plugs.by(n).map(|p| p.about.id.clone()).unwrap_or_default() } else { String::new() };
    let n = crate::plug::num(&id);
    match of {
        Page::One(app) => folders_menu(s, t, s.app_folder(app), move |s, to, _| s.show_folder(app, to)),
        _ => folders_menu(s, t, s.plugs.by(n).and_then(|p| s.plug_folder(p)), move |s, to, tx| if let Some(id) = s.plugs.by(n).map(|p| p.about.id.clone()) { s.show_plug_folder(&id, to, tx) }),
    }
}

/// Every folder, and all of them. `f` hears which was chosen.
pub(crate) fn folders_menu(s: &App, t: Theme, now: Option<u64>, f: impl Fn(&mut App, Option<u64>, &mut Tx) + Copy + 'static) -> El {
    let one = |key: String, i: &'static Icon, tint: Option<Color>, name: &str, depth: usize, to: Option<u64>| {
        let mut r = item(key, i, name.to_owned(), t).tint(tint).el().pl(9.0 + depth as f32 * 16.0).focusable(true)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                popup::close(s, tx);
                f(s, to, tx);
            });
        if now == to {
            r = r.child(icon(&icons::CHECK, 15.0).color(t.soft));
        }
        r
    };
    let many = s.shown_spaces().len() > 1;
    let rows = s.shown_spaces().into_iter().flat_map(|space| {
        let over = many.then(|| row().w_full().h(30.0).px(9.0).items_center().child(text(s.space_name(space).to_owned()).font(theme::UI_LABEL).color(t.soft)));
        let rows: Vec<El> = s.tree_in(space, true).into_iter().filter_map(|(id, depth)| {
            let f = s.folder(id)?;
            Some(one(format!("wh{id:x}"), s.folder_icon(id), f.color.as_deref().and_then(hex), &f.name, depth, Some(id)))
        }).collect();
        over.filter(|_| !rows.is_empty()).into_iter().chain(rows)
    });
    let rows: Vec<El> = rows.collect();
    popup::list(t, "Folder").w(260.0)
        .child(one("wh-all".into(), &icons::LAYERS, None, "All folders", 0, None))
        .children((!rows.is_empty()).then(|| line(t)))
        .child(col().key("wh-list").w_full().max_h(340.0).scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge().child(col().w_full().children(rows)))
}

/// What a folder can be seen as.
const VIEWS: [(Id, &str, &str); 4] = [(Id::Kanban, "board", "Board"), (Id::Calendar, "month", "Calendar"), (Id::Table, "table", "Table"), (Id::Tasks, "tasks", "Tasks")];

/// The ways to see a folder: over the list of its notes, and on the page of an app that shows it, where Notes leads back.
pub fn views(s: &App, t: Theme, folder: u64, few: bool) -> Option<El> {
    let at = if let Page::One(id) = s.apps.page { Some(id) } else { None };
    let one = |key: &str, name: &'static str, on: bool| {
        let e = el().key(format!("as-{key}")).h(t.tall(26.0)).px(if t.phone { 14.0 } else { 8.0 }).center().radius(if t.phone { 10.0 } else { 7.0 }).border(1.0, if on { t.chosen } else { t.line })
            .role("tab").label(name).a11y_selected(on).focusable(true).focus_ring(2.0, 0.0, t.ink).child(text(name).font(t.ui_small()).color(t.ink));
        if on { e.fill(t.chosen) } else { e.hover_fill(t.wash).press_fill(t.chosen) }
    };
    let have: Vec<El> = VIEWS.iter().filter(|v| s.has_app(v.0) && !few).map(|&(id, key, name)| {
        one(key, name, at == Some(id)).on_press(move |s: &mut App, tx: &mut Tx| show_in(s, id, folder, tx))
    }).collect();
    let notes = at.map(|_| one("notes", "Notes", false).on_press(move |s: &mut App| s.go(Scope::Folder(folder))));
    (notes.is_some() || !have.is_empty()).then(|| row().key("views").gap(if t.phone { 8.0 } else { 5.0 }).flex_wrap().items_center().role("tablist").label("Show this folder as").children(notes).children(have))
}

/// Opens one of these from a menu, on this folder.
pub fn show_in(s: &mut App, id: Id, folder: u64, tx: &mut Tx) {
    if id == Id::Calendar {
        s.apps.only = Some(folder);
    } else {
        s.show_folder(id, Some(folder));
    }
    s.visit(Page::One(id), tx);
}

/// A small dot in the colour of a folder.
pub(crate) fn dot(c: Color, size: f32) -> El {
    el().size(size, size).radius(size / 2.0).fill(c)
}

pub(crate) fn close_offer(s: &mut App, tx: &mut Tx) {
    over::close(s, tx);
}
