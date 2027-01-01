//! Everything the app can do, once. The keyboard, the search box, the shortcuts window and the menus read this list.
//! Keys without Ctrl or Alt only work when nobody is writing.

use rune::{Icon, KeyEvent, Tx};

use crate::app::App;
use crate::apps::{Id, Page, calendar, lanes, table, tasks};
use crate::plug::{self, stage};
use crate::doc::{Kind, Pos};
use crate::library::Scope;
use crate::popup::{self, At, Menu, Naming};
use crate::{back, planned, account, agents, bring, clip, details, editor, export, find, icons, keys, looks, past, project, quick, remarks, seek, share, shortcuts, tags, update, vim, walk, way, web, who};

/// Where it is in the shortcuts window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Everywhere,
    Notes,
    Folders,
    Kanban,
    Calendar,
    Tasks,
    Table,
    Canvas,
    People,
}

#[derive(Debug)]
pub struct Action {
    pub id: &'static str,
    pub name: &'static str,
    pub part: Part,
    /// `mod` is Ctrl, or Command on a Mac. `g i` is G and then I.
    pub keys: &'static str,
    pub also: &'static str,
    /// The search box offers those with an icon.
    pub icon: Option<&'static Icon>,
    /// Works with a window or a menu open, which it closes.
    over: bool,
    /// False when there was nothing for it to do.
    pub run: fn(&mut App, &mut Tx) -> bool,
}

type Run = fn(&mut App, &mut Tx) -> bool;

const fn new(part: Part, id: &'static str, name: &'static str, keys: &'static str, also: &'static str, icon: Option<&'static Icon>, run: Run) -> Action {
    Action { id, name, part, keys, also, icon, over: false, run }
}

const fn over(mut a: Action) -> Action {
    a.over = true;
    a
}

/// On a Mac Alt with a letter types another letter, so Control is held too. And its Delete is Backspace.
const QUICK: &str = if keys::MAC { "ctrl+alt+q" } else { "alt+q" };
const BACK: &str = if keys::MAC { "mod+[" } else { "alt+left" };
const ON: &str = if keys::MAC { "mod+]" } else { "alt+right" };
const DELETE: &str = if keys::MAC { "backspace" } else { "delete" };
const DELETE_TOO: &str = if keys::MAC { "delete" } else { "" };

use Part::{Calendar, Canvas, Everywhere, Folders, Kanban, Notes, People, Table, Tasks};

pub static ALL: &[Action] = &[
    new(Everywhere, "go_down", "Down", "j", "down", None, |s, tx| walk::go(s, walk::Way::Down, tx)),
    new(Everywhere, "go_up", "Up", "k", "up", None, |s, tx| walk::go(s, walk::Way::Up, tx)),
    new(Everywhere, "go_left", "Left", "h", "left", None, |s, tx| walk::go(s, walk::Way::Left, tx)),
    new(Everywhere, "go_right", "Right", "l", "right", None, |s, tx| walk::go(s, walk::Way::Right, tx)),
    new(Everywhere, "go_top", "To the top", "g g", "home", None, |s, tx| walk::end(s, false, tx)),
    new(Everywhere, "go_end", "To the end", "shift+g", "end", None, |s, tx| walk::end(s, true, tx)),
    over(new(Everywhere, "go_back", "Back to where you were", BACK, "", None, way::back)),
    over(new(Everywhere, "go_forward", "Forward again", ON, "", None, way::on)),
    over(new(Everywhere, "go_letters", "Show a letter on each button", "f", "", None, walk::letters)),
    new(Everywhere, "go_inbox", "Go to Inbox", "g i", "", Some(&icons::INBOX), |s, _| go(s, Scope::Inbox)),
    new(Everywhere, "go_all", "Go to All notes", "g a", "", Some(&icons::NOTES), |s, _| go(s, Scope::All)),
    new(Everywhere, "go_trash", "Go to Trash", "g x", "", Some(&icons::TRASH), |s, _| go(s, Scope::Trash)),
    new(Everywhere, "go_tags", "All tags", "g l", "", Some(&icons::TAG), |s, tx| yes(tags::open(s, tx))),
    new(Everywhere, "go_today", "Today", "g d", "", Some(&icons::SUN), |s, tx| yes(s.visit(Page::Today, tx))),
    new(Everywhere, "go_projects", "Projects", "g j", "", Some(&icons::FLAG), |s, tx| yes(s.visit(Page::Projects, tx))),
    new(Folders, "projects_create", "New project", "", "", Some(&icons::FLAG), |s, tx| {
        let (at, space) = (At::Key(button(s).into()), s.home());
        yes(popup::name(s, Naming::NewProject(space), at, tx))
    }),
    new(Folders, "projects_template", "New project from a template", "", "", Some(&icons::TEMPLATE), |s, tx| yes(crate::templates::open(s, true, tx))),
    new(Tasks, "task_create", "New task", "", "", Some(&icons::TASKS), |s, tx| {
        let (at, of) = (At::Key(button(s).into()), project::on(s));
        yes(popup::name(s, Naming::Task(of, crate::today::here(s)), at, tx))
    }),
    new(Calendar, "event_create", "New event", "", "", Some(&icons::CALENDAR), |s, tx| {
        let (at, of) = (At::Key(button(s).into()), project::on(s));
        yes(calendar::ask(s, of, at, tx))
    }),
    new(Kanban, "card_create", "New card", "", "", Some(&icons::KANBAN), |s, tx| {
        let of = project::on(s);
        yes(lanes::add_from(s, of, tx))
    }),
    new(People, "person_create", "New person", "", "", Some(&icons::PEOPLE), |s, tx| yes(who::add(s, tx))),
    new(Everywhere, "go_themes", "Themes", "g h", "", Some(&icons::PALETTE), |s, tx| yes(looks::open(s, tx))),
    new(Everywhere, "go_apps", "All apps", "g p", "", Some(&icons::APPS), |s, tx| yes(s.visit(Page::Apps, tx))),
    new(Everywhere, "go_agents", "Agents", "g e", "", Some(&icons::PLUG), |s, tx| yes(agents::open(s, agents::Tab::Who, tx))),
    new(Everywhere, "go_ask", "Answer an agent", "g y", "", None, |s, tx| !s.agents.asks.is_empty() && yes(tx.focus("ask-yes", true))),
    new(Everywhere, "go_account", "Account", "", "", Some(&icons::USER), |s, tx| s.can_sync() && yes(account::open(s, tx))),
    new(Everywhere, "go_panels", "Show or hide sidebars", "mod+\\", "", Some(&icons::PANEL), |s, _| s.web.is_none() && yes(s.next_panels())),
    over(new(Everywhere, "go_keys", "Keyboard shortcuts", "mod+/", "?", Some(&icons::KEYS), shortcuts::toggle)),
    new(Everywhere, "go_vim", "Vim keys in notes, on or off", "", "", Some(&icons::KEYS), |s, tx| yes(vim::toggle(s, tx))),
    new(Everywhere, "go_update", "Check for updates", "", "", Some(&icons::RENEW), |s, tx| yes(update::look(s, tx))),
    new(Everywhere, "go_count", "What we count", "", "", Some(&icons::SHIELD), |s, tx| yes(crate::count::open(s, tx))),
    new(Everywhere, "go_feedback", "Send feedback", "", "", Some(&icons::COMMENT), |s, tx| crate::tell::can(s) && yes(crate::tell::open(s, tx))),
    over(new(Notes, "notes_search", "Search", "mod+k", "/", None, |s, tx| yes(find::open(s, tx)))),
    new(Notes, "notes_read", "Open", "enter", "", None, write),
    over(new(Notes, "notes_create", "New note", "mod+n", "n", Some(&icons::NEW), |s, tx| yes(s.new_note(tx)))),
    new(Notes, "notes_template", "New note from a template", "", "", Some(&icons::TEMPLATE), |s, tx| yes(crate::templates::open(s, false, tx))),
    new(Notes, "notes_write", "Write in the note", "i", "", None, write),
    new(Notes, "notes_seek", "Find in the note", "mod+f", "", Some(&icons::SEARCH), |s, tx| s.open.is_some() && s.in_notes() && {
        s.menu = None;
        yes(seek::open(s, tx))
    }),
    new(Notes, "notes_move", "Move to a folder", "m", "", Some(&icons::FOLDER), |s, tx| {
        if !s.picks.notes.is_empty() { return yes(popup::move_picked(s, At::Key(if s.picks.list { "picks-move" } else { "list-head" }.into()), tx)); }
        let Some((id, at)) = about(s, "crumb", tx) else { return false };
        yes(popup::move_note(s, id, at, tx))
    }),
    new(Notes, "notes_tag", "Add a tag or date", "t", "", Some(&icons::TAG), |s, tx| {
        let Some((id, at)) = about(s, "add-detail", tx) else { return false };
        yes(details::add(s, id, at, tx))
    }),
    new(Notes, "notes_pin", "Pin or unpin", "p", "", Some(&icons::PIN), |s, tx| {
        let Some((id, _)) = about(s, "", tx) else { return false };
        s.pin(id);
        let on = s.note(id).is_some_and(|h| h.pinned);
        yes(s.say(if on { "Pinned to the top" } else { "Unpinned" }, None, tx))
    }),
    new(Notes, "notes_all", "Select all notes in the list", "mod+a", "", None, |s, _| crate::picks::choose_all(s)),
    new(Notes, "notes_trash", "Move to Trash", DELETE, DELETE_TOO, Some(&icons::TRASH), |s, tx| {
        if !s.picks.notes.is_empty() { return yes(crate::picks::delete(s, tx)); }
        let Some((id, _)) = about(s, "", tx) else { return false };
        yes(crate::event::trash(s, id, crate::popup::At::Key("more".into()), tx))
    }),
    new(Notes, "notes_versions", "Older versions", "v", "", Some(&icons::CLOCK), |s, tx| match (s.past.is_some(), about(s, "", tx).filter(|_| s.in_notes())) {
        (true, _) => yes(past::close(s, tx)),
        (false, Some(_)) => yes(past::open(s, tx)),
        _ => false,
    }),
    new(Notes, "notes_web", "Read as a web page", "r", "", Some(&icons::GLOBE), |s, tx| match (s.web.is_some(), s.open.is_some() && s.in_notes() && s.past.is_none()) {
        (true, _) => yes(web::close(s, tx)),
        (_, true) => yes(web::open(s, tx)),
        _ => false,
    }),
    new(Notes, "notes_larger", "Larger text", "mod+=", "mod++", None, |s, _| crate::sizes::step(s, 1)),
    new(Notes, "notes_smaller", "Smaller text", "mod+-", "", None, |s, _| crate::sizes::step(s, -1)),
    new(Notes, "notes_usual", "Normal text size", "mod+0", "", None, |s, _| crate::sizes::usual(s)),
    new(Notes, "notes_copy", "Copy as text", "y", "", Some(&icons::COPY), |s, tx| s.open.is_some() && s.in_notes() && yes(copy(s, tx))),
    over(new(Notes, "notes_quick", "Quick note", QUICK, "q", Some(&icons::QUICK), |s, tx| yes(quick::open(s, tx)))),
    new(Notes, "undo", "Undo", "u", "mod+z", None, undo),
    new(Notes, "notes_share", "Share", "shift+s", "", Some(&icons::SHARE), share::open_here),
    new(Notes, "notes_comment", "Comment", "shift+c", "mod+alt+m", Some(&icons::COMMENT), remarks::start),
    over(new(Notes, "notes_task", "Who does a task, when and how often", "mod+shift+d", "", Some(&icons::CALENDAR), planned::open_here)),
    new(Notes, "notes_import", "Import notes", "", "", Some(&icons::DOWNLOAD), |s, tx| yes(bring::open(s, tx))),
    new(Notes, "notes_export", "Export all notes", "", "", Some(&icons::UPLOAD), |s, tx| yes(export::open(s, tx))),
    new(Folders, "folders_create", "New folder", "shift+f", "", Some(&icons::NEWF), |s, tx| {
        let at = At::Key(button(s).into());
        yes(popup::name_folder(s, None, None, at, tx))
    }),
    new(Folders, "folders_rename", "Rename this note, folder or canvas", "f2", "", Some(&icons::PEN), rename),
    new(Folders, "folders_project", "Turn this folder into a project", "", "", Some(&icons::FLAG), |s, tx| {
        let Some(id) = folder(s, tx).filter(|id| !s.is_project(*id) && !s.is_template(Some(*id))) else { return false };
        yes(project::turn(s, id, tx))
    }),
    new(Folders, "spaces_create", "New space", "", "", Some(&icons::LAYERS), |s, tx| {
        let at = At::Key(if s.side_shown.get() { "space" } else { button(s) }.into());
        yes(popup::name(s, Naming::NewSpace, at, tx))
    }),
    new(Folders, "spaces_switch", "Switch space", "g s", "", None, |s, tx| {
        let at = At::Key(if s.side_shown.get() { "space" } else { button(s) }.into());
        yes(popup::open(s, Menu::Spaces { at, keys: true }, tx))
    }),
    new(Folders, "sections_create", "New section in the sidebar", "", "", Some(&icons::SECTION), |s, tx| {
        let (at, space) = (At::Key(button(s).into()), s.home());
        yes(popup::name(s, Naming::NewSection(space), at, tx))
    }),
    new(Kanban, "kanban_read", "Open Board", "g k", "", Some(&icons::KANBAN), |s, tx| yes(s.open_app(Id::Kanban, tx))),
    new(Kanban, "kanban_add", "New card", "n", "", None, lanes::add_here),
    new(Kanban, "kanban_move", "Move card to the next status", "shift+l", "", None, |s, tx| card(s, tx).is_some_and(|id| lanes::shift(s, id, 1, tx))),
    new(Kanban, "kanban_back", "Move card to the status before", "shift+h", "", None, |s, tx| card(s, tx).is_some_and(|id| lanes::shift(s, id, -1, tx))),
    new(Kanban, "kanban_up", "Move card up", "shift+k", "", None, |s, tx| card(s, tx).is_some_and(|id| lanes::order(s, id, -1, tx))),
    new(Kanban, "kanban_down", "Move card down", "shift+j", "", None, |s, tx| card(s, tx).is_some_and(|id| lanes::order(s, id, 1, tx))),
    new(Calendar, "calendar_read", "Open Calendar", "g c", "", Some(&icons::CALENDAR), |s, tx| yes(s.open_app(Id::Calendar, tx))),
    new(Calendar, "calendar_set", "Set the date", "d", "", Some(&icons::CALENDAR), |s, tx| {
        let Some((id, at)) = about(s, "add-detail", tx) else { return false };
        yes(details::date(s, id, at, tx))
    }),
    new(Calendar, "calendar_others", "Add a calendar from Google, Outlook or iCloud", "", "", Some(&icons::CALENDAR), |s, tx| yes(calendar::connect::open(s, calendar::connect::Side::Here, tx))),
    new(Calendar, "calendar_ours", "Your dates in Google, Outlook or iCloud", "", "", Some(&icons::CALENDAR), |s, tx| s.can_sync() && yes(calendar::connect::open(s, calendar::connect::Side::There, tx))),
    new(Calendar, "calendar_today", "Show today", "t", "", None, |s, tx| crate::plug::does(s, "today", tx)),
    new(Calendar, "calendar_next", "Next month or week", "]", "", None, |s, tx| crate::plug::does(s, "next", tx)),
    new(Calendar, "calendar_prev", "Previous month or week", "[", "", None, |s, tx| crate::plug::does(s, "prev", tx)),
    new(Calendar, "calendar_month", "Show a month", "m", "", None, |s, tx| crate::plug::does(s, "month", tx)),
    new(Calendar, "calendar_week", "Show a week", "w", "", None, |s, tx| crate::plug::does(s, "week", tx)),
    new(Tasks, "tasks_read", "Open Tasks", "g t", "", Some(&icons::TASKS), |s, tx| yes(s.open_app(Id::Tasks, tx))),
    new(Tasks, "tasks_add", "Add a task", "n", "", None, |_, tx| yes(tx.focus_when_shown(plug::view::Ear::new("tasks.sandstone".into(), None, false).field_key("new"), false))),
    new(Tasks, "tasks_tick", "Tick or untick", "x", "", None, tasks::tick_here),
    new(Tasks, "tasks_plan", "Who does it, when and how often", "d", "", None, tasks::plan_here),
    new(Tasks, "tasks_mine", "Only mine, or everybody\u{2019}s", "shift+m", "", None, |s, tx| plug::does(s, "mine", tx)),
    new(Tasks, "tasks_done", "Show or hide done", "shift+d", "", None, |s, tx| plug::does(s, "done", tx)),
    new(Table, "table_read", "Open Table", "g b", "", Some(&icons::TABLE), |s, tx| yes(s.open_app(Id::Table, tx))),
    new(Table, "table_sort", "Sort by this column", "o", "", None, table::sort_here),
    new(People, "people_read", "Open People", "g w", "", Some(&icons::PEOPLE), |s, tx| yes(s.open_app(Id::People, tx))),
    new(People, "people_add", "New person", "n", "", None, |s, tx| yes(who::add(s, tx))),
    new(People, "people_bring", "Add people from a contacts file", "", "", Some(&icons::PEOPLE), |s, tx| yes(who::choose(s, tx))),
    new(Canvas, "canvas_read", "Open Canvas", "g v", "", Some(&icons::CANVAS), |s, tx| yes(s.open_app(Id::Canvas, tx))),
    new(Canvas, "canvas_shape", "Add a shape", "s", "", Some(&icons::SHAPES), |s, tx| plug::does(s, "shape", tx)),
    new(Canvas, "canvas_card", "Add a card", "c", "", Some(&icons::STICKY), |s, tx| plug::does(s, "card", tx)),
    new(Canvas, "canvas_note", "Add a note", "n", "", Some(&icons::NOTES), |s, tx| plug::does(s, "note", tx)),
    new(Canvas, "canvas_picture", "Add a picture", "p", "", Some(&icons::PIC), |s, tx| plug::does(s, "picture", tx)),
    new(Canvas, "canvas_area", "Add an area", "z", "", Some(&icons::AREA), |s, tx| plug::does(s, "area", tx)),
    new(Canvas, "canvas_text", "Add from text", "t", "", Some(&icons::SHAPES), |s, tx| plug::does(s, "text", tx)),
    new(Canvas, "canvas_connect", "Draw an arrow", "a", "", None, |s, tx| plug::does(s, "link", tx)),
    new(Canvas, "canvas_pen", "Draw by hand", "d", "", None, |s, tx| plug::does(s, "pen", tx)),
    new(Canvas, "canvas_write", "Write in it, or open the note", "enter", "", None, |s, tx| stage::does(s, "write", tx)),
    new(Canvas, "canvas_double", "Duplicate", "mod+d", "", None, |s, tx| stage::does(s, "double", tx)),
    new(Canvas, "canvas_copy", "Copy", "mod+c", "", None, |s, tx| stage::does(s, "copy", tx)),
    new(Canvas, "canvas_cut", "Cut", "mod+x", "", None, |s, tx| stage::does(s, "cut", tx)),
    new(Canvas, "canvas_remove", "Remove", "backspace", "delete", None, |s, tx| stage::does(s, "remove", tx)),
    new(Canvas, "canvas_all", "Select everything", "mod+a", "", None, |s, tx| stage::does(s, "all", tx)),
    new(Canvas, "canvas_left", "Push left", "shift+h", "shift+left", None, |s, tx| stage::does(s, "left", tx)),
    new(Canvas, "canvas_right", "Push right", "shift+l", "shift+right", None, |s, tx| stage::does(s, "right", tx)),
    new(Canvas, "canvas_up", "Push up", "shift+k", "shift+up", None, |s, tx| stage::does(s, "up", tx)),
    new(Canvas, "canvas_down", "Push down", "shift+j", "shift+down", None, |s, tx| stage::does(s, "down", tx)),
    new(Canvas, "canvas_front", "Bring to the front", ".", "", None, |s, tx| plug::does(s, "front", tx)),
    new(Canvas, "canvas_back", "Send to the back", ",", "", None, |s, tx| plug::does(s, "back", tx)),
    new(Canvas, "canvas_fit", "Fit everything", "0", "", None, |s, tx| stage::does(s, "fit", tx)),
    new(Canvas, "canvas_in", "Larger", "=", "+", None, |s, tx| stage::does(s, "in", tx)),
    new(Canvas, "canvas_out", "Smaller", "-", "", None, |s, tx| stage::does(s, "out", tx)),
    new(Canvas, "canvas_redo", "Redo", "mod+shift+z", "shift+u", None, |s, tx| stage::does(s, "redo", tx)),
    new(Canvas, "canvas_new", "New canvas", "shift+n", "", Some(&icons::PLUS), |s, tx| plug::does(s, "new", tx)),
];

/// What an app can make from everywhere, while it is there.
pub const MAKES: [&str; 4] = ["task_create", "event_create", "card_create", "person_create"];

/// What the Calendar can do from everywhere, while it is there.
const DATES: [&str; 3] = ["calendar_set", "calendar_others", "calendar_ours"];

/// The card that has the keyboard.
fn card(s: &App, tx: &Tx) -> Option<u64> {
    tx.focused_path().and_then(walk::note_in).filter(|id| s.note(*id).is_some())
}

impl Action {
    /// The app it belongs to, for those that only do something on its page.
    pub fn app(&self) -> Option<Id> {
        Id::of(self.part).filter(|_| !self.id.ends_with("_read") && !DATES.contains(&self.id) && !MAKES.contains(&self.id))
    }

    /// Whether these two would get in each other's way with the same keys. The keys of the app on the screen come first.
    pub fn meets(&self, other: &Action) -> bool {
        self.app() == other.app()
    }
}

impl PartialEq for Action {
    fn eq(&self, other: &Action) -> bool {
        self.id == other.id
    }
}

pub fn get(id: &str) -> Option<&'static Action> {
    ALL.iter().find(|a| a.id == id)
}

/// Those that can do something now.
pub fn here(s: &App) -> impl Iterator<Item = &'static Action> {
    let page = s.apps.page;
    // Those of the app on the screen come first.
    let over = s.peek.is_some();
    let mine = ALL.iter().filter(move |a| !over && a.app().is_some_and(|id| page == Page::One(id)));
    mine.chain(ALL.iter().filter(|a| a.app().is_none()))
        .filter(move |a| !MAKES.contains(&a.id) || Id::of(a.part).is_some_and(|id| s.has_app(id)))
        .filter(move |a| (!DATES.contains(&a.id) || s.has_app(Id::Calendar)) && (a.id != "calendar_ours" || s.can_sync()))
        .filter(move |a| a.id != "folders_project" || of_screen(s).is_some_and(|id| !s.is_project(id) && !s.is_template(Some(id))))
}

fn yes(_: ()) -> bool {
    true
}

fn go(s: &mut App, to: Scope) -> bool {
    if s.aside() {
        return false;
    }
    s.go(to);
    true
}

/// What a small window hangs from when nothing nearer is on the screen.
fn button(s: &App) -> &'static str {
    if s.side_shown.get() { "search" } else { "panel" }
}

/// The note a key is about, and what its menu hangs from: the row that has the keyboard, or the open note.
fn about(s: &App, key: &str, tx: &Tx) -> Option<(u64, At)> {
    if s.aside() {
        return None;
    }
    let row = tx.focused_path().and_then(walk::note_in);
    let (id, at) = match row.filter(|id| s.note(*id).is_some()) {
        Some(id) => (id, format!("n{id:x}")),
        None if !s.in_notes() => return None,
        None => (s.chosen()?, key.to_owned()),
    };
    s.note(id).filter(|h| h.trashed.is_none()).map(|h| (h.id, At::Key(at)))
}

/// The folder on the screen, if this person may change it.
fn of_screen(s: &App) -> Option<u64> {
    let open = if let Scope::Folder(id) = s.scope && s.notes_page() { Some(id) } else { project::on(s).or(s.page_folder()) };
    open.and_then(|id| s.folder(id)).filter(|f| s.may_change_folder(f)).map(|f| f.id)
}

/// The folder a command is about: the one in the sidebar that has the keyboard, or the one on the screen.
fn folder(s: &App, tx: &Tx) -> Option<u64> {
    match tx.focused_path().and_then(walk::folder_in) {
        Some(id) => s.folder(id).filter(|f| s.may_change_folder(f)).map(|f| f.id),
        None => of_screen(s),
    }
}

/// What is being looked at gets another name. A note has its name in its first line.
fn rename(s: &mut App, tx: &mut Tx) -> bool {
    if s.aside() { return false }
    let side = tx.focused_path().and_then(walk::folder_in).is_some();
    if !side && s.apps.page == Page::One(Id::Canvas) { return plug::does(s, "rename", tx) }
    if !side && s.in_notes() && !s.reads() && s.chosen().is_some() && s.chosen() == s.open.as_ref().map(|h| h.id) {
        let title = &s.doc.blocks()[0];
        let (id, end) = (title.id, title.edit.text.len());
        s.doc.select(crate::doc::Sel { anchor: Pos { id, at: 0 }, head: Pos { id, at: end } }, false);
        s.left = false;
        editor::take_back(s, tx);
        return true;
    }
    let Some(id) = folder(s, tx) else { return false };
    let at = At::Key(if side { format!("folder{id:x}") } else if s.in_notes() { "list-head".into() } else { button(s).into() });
    yes(popup::name_folder(s, Some(id), None, at, tx))
}

/// Puts the caret back where it was, or at the first words.
pub fn write(s: &mut App, tx: &mut Tx) -> bool {
    if s.reads() || !s.in_notes() || s.open.is_none() || s.chosen() != s.open.as_ref().map(|h| h.id) {
        return false;
    }
    if s.doc.selection().is_none() {
        let all = s.doc.blocks();
        let empty = all[0].edit.text.is_empty();
        let to = all.iter().skip(1).find(|b| !b.kind.fixed() && !matches!(b.kind, Kind::Title)).filter(|_| !empty).unwrap_or(&all[0]);
        let at = Pos { id: to.id, at: 0 };
        s.doc.caret(at.id, at.at);
    }
    s.left = false;
    editor::take_back(s, tx);
    // An empty note is only there to be written in.
    if s.doc.is_empty() {
        vim::write(s);
    }
    true
}

pub fn copy(s: &mut App, tx: &mut Tx) {
    let blocks: Vec<_> = s.doc.blocks().iter().map(crate::doc::Block::data).collect();
    tx.copy(clip::to_text(&crate::plan::settled(&blocks, s.wall())));
    s.say("Copied", None, tx);
}

/// The message that offers it, or else what was done last: to the open note, or to notes and folders.
fn undo(s: &mut App, tx: &mut Tx) -> bool {
    if s.toast.as_ref().is_some_and(|t| t.undo.is_some()) && !back::newer(s) {
        s.undo_toast(tx);
    } else if s.in_app(Id::Canvas) {
        return stage::does(s, "undo", tx);
    } else if !(s.back.wrote && undo_words(s, tx) || back::undo(s, tx) || undo_words(s, tx)) {
        s.say("Nothing to undo", None, tx);
    }
    true
}

fn undo_words(s: &mut App, tx: &mut Tx) -> bool {
    if s.reads() || !s.in_notes() || !s.doc.undo() { return false }
    // It is looked at, not written in.
    editor::let_go(s);
    s.changed(tx);
    true
}

/// Keys that came after others, as G and then I.
pub struct Seq {
    pub keys: String,
    /// What can come next is on the screen.
    pub shown: bool,
    pub until: f64,
}

/// People who know the keys never see what comes next.
const WAIT: f64 = 0.35;
const SHOWN: f64 = 6.0;

pub fn waited(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    let Some(q) = &mut s.seq else { return false };
    if clock + 1e-4 < q.until {
        tx.wake_at(q.until);
        return false;
    }
    if q.shown {
        s.seq = None;
    } else {
        (q.shown, q.until) = (true, clock + SHOWN);
        tx.wake_at(q.until);
    }
    true
}

/// A key that nothing on the screen took.
pub fn on_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(k) = keys::pressed(ev, tx.key_base(), keys::place(tx.physical_key())) else { return false };
    if s.seek.is_some() && (k == "mod+g" || k == "mod+shift+g") {
        seek::step(s, ev.mods.shift, tx);
        return true;
    }
    let open = s.menu.is_some() || s.over.is_some() || s.find.is_some() || s.quick.here || s.drawer;
    if !keys::free(&k) {
        if tx.text_focused() || s.find.is_some() || s.quick.here {
            return false;
        }
        if let Some(q) = s.seq.take() {
            if k == "escape" {
                return true;
            }
            let both = format!("{} {k}", q.keys);
            let next = here(s).find(|a| s.keys.has(a, &both));
            if let Some(a) = next {
                (a.run)(s, tx);
            }
            return true;
        }
        if k == "escape" && !open && s.hand.is_none() && crate::picks::done(s) {
            return true;
        }
        if k == "escape" && !open && s.hand.is_none() && s.peek.is_none() && stage::key(s, ev, tx) {
            return true;
        }
        if k == "escape" {
            // The keyboard lets go of a row or a button.
            if open || s.hand.is_some() || tx.focused().is_none() {
                return false;
            }
            tx.blur();
            return true;
        }
    } else {
        s.seq = None;
    }
    // The page of a plugin has keys of its own, as our apps do.
    if !open && s.peek.is_none() && !tx.text_focused() && s.seq.is_none() && !keys::free(&k) {
        if let Page::Plug(n) = s.apps.page && let Some(c) = s.plugs.by(n).and_then(|p| p.about.keys.iter().find(|x| x.0 == k)).map(|x| x.1.clone()) {
            if !tx.key_repeat() { crate::plug::command(s, n, &c, tx) }
            return true;
        }
        if !matches!(ev.key, rune::Key::Escape) && crate::plug::stage::key(s, ev, tx) { return true }
    }
    let found = here(s).find(|a| s.keys.has(a, &k));
    let Some(a) = found else {
        if open || keys::free(&k) || !s.keys.leads(&k) {
            return false;
        }
        let until = s.now(tx) + WAIT;
        s.seq = Some(Seq { keys: k, shown: false, until });
        tx.wake_at(until);
        return true;
    };
    let moves = matches!(a.id, "go_down" | "go_up" | "go_left" | "go_right");
    // One letter in a menu is only for getting around in it.
    if open && !moves && !(if keys::free(&k) { a.over } else { a.id == "go_letters" }) {
        return false;
    }
    // Somebody is in the middle of a text that the keyboard slipped away from. They mean a letter, not the note.
    if a.id == "notes_trash" && !open && !s.left && s.picked.is_none() && tx.focused().is_none() && s.in_notes() && s.doc.selection().is_some() {
        editor::take_back(s, tx);
        return true;
    }
    // Over a board the letter for a new card is not for a new note, which would leave the board.
    if a.id == "notes_create" && !open && s.peek.is_some() && !keys::free(&k) {
        return true;
    }
    // A key that is held down does its thing once.
    if tx.key_repeat() && !moves {
        return true;
    }
    (a.run)(s, tx)
}
