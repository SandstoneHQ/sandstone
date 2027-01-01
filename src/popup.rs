//! Menus and small windows that hang from a button or from where the mouse was: what can be done with
//! a note or a folder, choosing a folder, naming one.

use rune::{Align, Color, El, Icon, Key, KeyEvent, Side, TextEdit, Tx, col, el, hex, icon, row, text, text_input};

use crate::app::App;
use crate::library::{COLORS, Scope, Undo, title};
use crate::spaces::Within;
use crate::menu::{item, line, sheet};
use crate::theme::{self, Theme};
use crate::details::Dating;
use crate::{account, actions, apps, details, editor, icons, looks, past, sections, share, spaces, tables, ui, words};
use crate::ui::SoftEdge;

#[derive(Clone, Debug, PartialEq)]
pub enum At {
    Point([f32; 2]),
    Key(String),
}

pub enum Menu {
    /// The mouse's menu on a note in the list.
    Note { id: u64, at: At },
    /// The open note's, from the bar above it.
    More { at: At },
    Folder { id: u64, at: At },
    Canvas { id: u64, at: At },
    /// Everything that is chosen.
    Picked { at: At },
    /// The rows and columns of the table the caret is in.
    Table { at: At },
    /// How the page of a note looks.
    Look,
    /// A tag of a note.
    Tag { id: u64, tag: String, at: At },
    Status { id: u64, at: At },
    /// Who a note is for.
    People { id: u64, at: At },
    /// A tag or a date for a note.
    Add { id: u64, at: At, edit: TextEdit },
    Date { id: u64, at: At, d: Dating },
    /// How an event comes back, and when it reminds.
    Repeat { id: u64, at: At, o: crate::event::Often },
    Bell { id: u64, at: At },
    /// Which times of it are meant.
    Times { id: u64, start: i64, wish: crate::event::Wish, at: At },
    /// The due date of a project.
    Due { folder: u64, at: At, d: Dating },
    /// Who a task is for, when, and how it comes back.
    Plan { note: u64, block: u64, at: At, d: Dating, every: TextEdit },
    Move { id: u64, at: At, edit: TextEdit, pick: usize },
    /// How to reach somebody.
    Card { id: u64, at: At, f: crate::who::Fields },
    /// Before somebody is removed everywhere.
    Forget { id: u64, at: At, going: Box<crate::who::Going> },
    Name { what: Naming, at: At, edit: TextEdit },
    /// The spaces, from the top of the sidebar.
    /// `keys`: opened from the keyboard, so each says the number that chooses it. To somebody with a mouse they look like counts.
    Spaces { at: At, keys: bool },
    /// The folder that an app shows.
    Which { of: apps::Page, at: At },
    /// What an app is and may do.
    About { app: apps::Id, at: At },
    /// Everything on one day of the calendar.
    Day { day: i64, whose: apps::calendar::Whose, at: At },
    /// An event of another calendar, and the calendar itself.
    Event { id: u64, time: apps::calendar::ics::Time, at: At },
    Outside { id: u64, at: At },
    /// What stands beside a month where there is room, of the plugin with this number.
    Shown { of: u64, at: At },
    /// What a block of the note shows.
    Inset { block: u64, at: At },
    /// A plugin, by its number.
    Plug { of: u64, at: At },
    PlugBlock { block: u64, at: At },
    /// One that a plugin made, by its key in the page or the block.
    PlugMenu { of: u64, place: Option<u64>, menu: String, at: At },
    /// What can be done with a dashboard.
    Dash { block: u64, at: At },
    /// An agent that is connected, and a folder that gets a level of its own for one.
    Agent { who: String, at: At },
    AgentFolder { who: String, space: spaces::Id, at: At },
    /// How it is with syncing, from the foot of the sidebar.
    Sync { at: At },
    /// What others did, from the foot of the sidebar. And until when it was seen before.
    News { at: At, was: i64 },
    /// Who can open a note, a folder or a canvas.
    Share { x: Box<share::Share>, at: At },
    /// Every comment on what is open.
    Remarks { at: At },
    /// The icon of a space, and what happens to all that is in one that goes.
    Badge { space: u64, at: At },
    Unspace { space: u64, at: At },
    /// Whether everybody may see what is in a private folder.
    Unhide { folder: u64, at: At },
    /// A folder that goes to another space.
    Carry { folder: u64, at: At },
    /// A title over folders, and folders that go under one.
    Section { id: u64, at: At },
    Sections { ids: Vec<u64>, at: At },
}

/// What gets a name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Naming {
    /// A new folder: in another one, or in a space, under a section or not.
    New { parent: Option<u64>, space: spaces::Id, section: Option<u64> },
    NewSection(spaces::Id),
    Section(u64),
    Folder(u64),
    Canvas(u64),
    /// In a folder, or in none.
    NewCanvas { space: spaces::Id, folder: Option<u64> },
    NewSpace,
    /// A folder in this space that only those can open who are let in.
    NewPrivate(u64),
    Space(u64),
    /// A calendar from elsewhere.
    Outside(u64),
    /// A new folder that is a project.
    NewProject(spaces::Id),
    /// A new task, in this folder or among those that are in none.
    /// And the day it is for, unless it says another one.
    Task(Option<u64>, Option<i32>),
    /// Something on a day of the calendar, and at which hour and for how many minutes when that was pressed.
    Event { day: i64, whose: apps::calendar::Whose, hour: Option<(u16, u32)> },
}

pub fn open(s: &mut App, m: Menu, tx: &mut Tx) {
    crate::back::menu(s);
    // What only changes something doesn't open where nothing may be changed.
    let locked = match &m {
        Menu::Tag { id, .. } | Menu::Status { id, .. } | Menu::People { id, .. } | Menu::Add { id, .. } | Menu::Date { id, .. } | Menu::Repeat { id, .. } | Menu::Bell { id, .. } | Menu::Times { id, .. } | Menu::Card { id, .. } | Menu::Plan { note: id, .. } => s.note(*id).is_some_and(|h| !s.may_edit(h)),
        Menu::Move { id, .. } => s.note(*id).map_or_else(|| s.canvas(*id).is_some() && !s.may_take_canvas(*id), |h| !s.may_take(h)),
        Menu::Name { what: Naming::Canvas(id), .. } => !s.may_draw(*id),
        Menu::Name { what: Naming::NewCanvas { space, folder }, .. } => !s.may_add(*space, *folder),
        Menu::Name { what: Naming::Folder(id), .. } | Menu::Due { folder: id, .. } => s.folder(*id).is_some_and(|f| !s.may_change_folder(f)),
        Menu::Carry { folder: id, .. } => s.folder(*id).is_some_and(|f| !s.may_take_folder(f)),
        _ => false,
    };
    if locked {
        return s.refuse();
    }
    // On a phone the keyboard covers half of what there is to choose from, so it waits for a press.
    let field = match &m {
        Menu::Move { .. } | Menu::Date { .. } | Menu::Due { .. } | Menu::Plan { .. } if s.phone.get() => None,
        Menu::Move { .. } => Some("move-to"),
        Menu::Name { .. } => Some("folder-name"),
        Menu::Add { .. } => Some("new-tag"),
        Menu::Card { .. } => Some("card-does"),
        Menu::Date { .. } | Menu::Due { .. } | Menu::Plan { .. } => Some("day"),
        _ => None,
    };
    editor::let_go(s);
    s.menu = Some(m);
    if s.phone.get() && field.is_none() {
        match &mut s.menu {
            Some(Menu::Date { d, .. } | Menu::Due { d, .. } | Menu::Plan { d, .. }) => d.day.focused = false,
            Some(Menu::Move { edit, .. }) => edit.focused = false,
            _ => {}
        }
    }
    if let Some(key) = field {
        tx.focus_when_shown(key, false);
    }
}

pub fn close(s: &mut App, tx: &mut Tx) {
    crate::back::menu(s);
    if s.menu.take().is_some() {
        editor::take_back(s, tx);
    }
}

pub fn name_folder(s: &mut App, folder: Option<u64>, parent: Option<u64>, at: At, tx: &mut Tx) {
    let what = folder.map_or(Naming::New { parent, space: s.home(), section: None }, Naming::Folder);
    name(s, what, at, tx);
}

pub fn name(s: &mut App, what: Naming, at: At, tx: &mut Tx) {
    let edit = ui::typing(match what {
        Naming::Folder(f) => s.folder_name(Some(f)),
        Naming::Canvas(id) => s.canvas(id).map_or("", |c| c.name.as_str()),
        Naming::Space(x) => s.space_name(Some(x)),
        Naming::Section(x) => s.section(x).map_or("", |x| x.name.as_str()),
        Naming::Outside(id) => s.apps.outside.all.iter().find(|x| x.kept.id == id).map_or("", |x| x.kept.name.as_str()),
        _ => "",
    });
    open(s, Menu::Name { what, at, edit }, tx);
}

pub fn move_note(s: &mut App, id: u64, at: At, tx: &mut Tx) {
    s.picks.moving = false;
    let (space, now) = s.place_of(id).unwrap_or_default();
    let pick = s.places("", space).iter().position(|p| p.folder == now).unwrap_or(0);
    open(s, Menu::Move { id, at, edit: ui::typing(""), pick }, tx);
}

/// The same for everything that is chosen.
pub fn move_picked(s: &mut App, at: At, tx: &mut Tx) {
    let Some(id) = s.picks.notes.first().copied() else { return };
    move_note(s, id, at, tx);
    s.picks.moving = true;
}

pub fn view(s: &App, t: Theme) -> Option<El> {
    let aa = At::Key("look".into());
    let (at, side, body) = match s.menu.as_ref()? {
        Menu::Look => (&aa, Align::End, looks::page_menu(s, t)),
        Menu::Tag { id, tag, at } => (at, Align::Start, details::tag_menu(t, *id, tag)),
        Menu::People { id, at } => (at, Align::Start, crate::given::menu(s, t, *id)?),
        Menu::Status { id, at } => (at, Align::Start, details::status_menu(s, t, *id)),
        Menu::Add { id, at, edit } => (at, Align::Start, details::add_menu(s, t, *id, at, edit)),
        Menu::Date { id, at, d } => (at, Align::Start, crate::event::date_menu(s, t, *id, d)),
        Menu::Repeat { id, at, o } => (at, Align::Start, crate::event::repeat_menu(s, t, *id, o)?),
        Menu::Bell { id, at } => (at, Align::Start, crate::event::bell_menu(s, t, *id)?),
        Menu::Times { id, start, wish, at } => (at, Align::Start, crate::event::which_menu(s, t, *id, *start, *wish)?),
        Menu::Due { folder, at, d } => (at, Align::Start, details::due_menu(s, t, *folder, d)),
        Menu::Card { at, f, .. } => (at, Align::Start, crate::who::card_menu(t, f)),
        Menu::Forget { id, at, going } => (at, Align::Start, crate::who::forget_menu(s, t, *id, going)?),
        Menu::Plan { note, block, at, d, every } => (at, Align::End, crate::planned::menu(s, t, *note, *block, d, every)?),
        Menu::Note { id, at } => (at, Align::Start, note(s, t, *id, at, true)),
        Menu::More { at } => (at, Align::End, note(s, t, s.open.as_ref()?.id, at, false)),
        Menu::Table { at } => (at, Align::End, tables::menu(s, t)?),
        Menu::Folder { id, at } => (at, Align::End, folder(s, t, *id, at)?),
        Menu::Canvas { id, at } => (at, Align::Start, apps::canvas::place::menu(s, t, *id, at)?),
        Menu::Picked { at } => (at, Align::End, crate::picks::all(s, t, at)),
        Menu::Move { id, at, edit, pick } => (at, Align::End, mover(s, t, *id, edit, *pick)),
        Menu::Name { what, at, edit } => (at, Align::Start, naming(s, t, *what, at, edit)),
        Menu::Spaces { at, keys } => (at, Align::Start, spaces::menu(s, t, at, *keys)),
        Menu::Which { of, at } => (at, Align::Start, apps::which_menu(s, t, *of)),
        Menu::About { app, at } => (at, Align::End, apps::shop::about_menu(s, t, *app)),
        Menu::Day { day, whose, at } => (at, Align::Start, apps::calendar::day_menu(s, t, *day, *whose)?),
        Menu::Event { id, time, at } => (at, Align::Start, apps::calendar::connect::event_menu(s, t, *id, *time)?),
        Menu::Outside { id, at } => (at, Align::End, apps::calendar::connect::calendar_menu(s, t, *id, at)?),
        Menu::Shown { of, at } => (at, Align::End, apps::calendar::shown_menu(s, t, *of)?),
        Menu::Dash { block, at } => { let (side, e) = crate::dash::view::menu(s, t, *block)?; (at, side, e) }
        Menu::Plug { of, at } => (at, Align::End, crate::plug::view::menu(s, t, *of)?),
        Menu::PlugBlock { block, at } => { let (side, e) = crate::plug::view::block_menu(s, t, *block)?; (at, side, e) }
        Menu::PlugMenu { of, place, menu, at } => (at, Align::Start, crate::plug::view::own_menu(s, t, *of, *place, menu)?),
        Menu::Inset { block, at } => (at, Align::Start, apps::inset::menu(s, t, *block)?),
        Menu::Agent { who, at } => (at, Align::End, crate::agents::view::menu(s, t, who)),
        Menu::AgentFolder { who, space, at } => (at, Align::End, crate::agents::view::folder_menu(s, t, who, *space)),
        Menu::News { at, was } => (at, Align::End, crate::news::menu(s, t, *was)),
        Menu::Sync { at } => (at, Align::Start, account::menu(s, t)),
        Menu::Share { x, at } => (at, Align::End, share::menu(s, t, x)?),
        Menu::Remarks { at } => (at, Align::End, crate::remarks::menu(s, t)),
        Menu::Badge { space, at } => (at, Align::Start, crate::badge::menu(s, t, *space)?),
        Menu::Unspace { space, at } => (at, Align::Start, crate::unspace::menu(s, t, *space)?),
        Menu::Unhide { folder, at } => (at, Align::Start, crate::private::ask(s, t, *folder)?),
        Menu::Carry { folder, at } => (at, Align::End, spaces::carry_menu(s, t, *folder)),
        Menu::Section { id, at } => (at, Align::Start, sections::menu(s, t, *id, at)?),
        Menu::Sections { ids, at } => (at, Align::Start, sections::choose(s, t, ids)?),
    };
    if t.phone {
        return Some(crate::phone::sheet(s, t, "menu", body, close));
    }
    // The one of a task is tall. It hangs beside a point under the task, so it goes up as far as it has to and is whole.
    let post = matches!(s.menu, Some(Menu::Plan { .. })).then(|| match at {
        At::Key(k) => el().key("post").size(1.0, 1.0).anchored(k.clone(), Side::Bottom, Align::End, 6.0),
        At::Point([x, y]) => el().key("post").size(1.0, 1.0).absolute(*x, *y),
    });
    // In a low window a long one scrolls.
    let body = body.max_h(s.window.get().1 - 16.0).scroll(rune::ScrollSpec { stick_bottom: false });
    let body = match at {
        // Beside the pointer it leaves the start of the task to be seen.
        At::Point(_) if post.is_some() => body.anchored_fit("post", Side::Right, Align::Start, 2.0),
        _ if post.is_some() => body.anchored_fit("post", Side::Left, Align::Start, -1.0),
        At::Point([x, y]) => body.anchored_rect_fit([*x, *y, 1.0, 1.0], Side::Bottom, Align::Start, 2.0),
        At::Key(k) => body.anchored_fit(k.clone(), Side::Bottom, side, 6.0),
    };
    // Before the menu takes a letter for the start of a name. The arrows are its own.
    let letter = |s: &mut App, ev: &KeyEvent, tx: &mut Tx| {
        if matches!(s.menu, Some(Menu::Spaces { .. })) && ev.mods == rune::Mods::NONE && let Key::Text(n) = &ev.key && let Ok(n) = n.parse() && spaces::number(s, n, tx) {
            return true;
        }
        matches!(ev.key, Key::Text(_)) && !tx.text_focused() && actions::on_key(s, ev, tx)
    };
    let body = body.key("menu").modal_tx(true, close).on_key(letter);
    Some(match post {
        Some(p) => el().absolute(0.0, 0.0).child(p).child(body),
        None => body,
    })
}

type Act = Box<dyn Fn(&mut App, &mut Tx)>;

/// A row that closes the menu and then does something.
pub fn act(key: impl Into<String>, i: &'static Icon, name: impl Into<String>, t: Theme, f: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    does(item(key, i, name, t), f)
}

/// The same for one that takes something away.
pub fn red(key: &'static str, i: &'static Icon, name: impl Into<String>, t: Theme, f: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    does(item(key, i, name, t).tint(Some(t.red)), f)
}

/// The same, with the keys of an action beside its name.
fn keyed(key: &'static str, i: &'static Icon, name: &str, id: &str, s: &App, t: Theme, f: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    // On a phone there are no keys.
    does(item(key, i, name, t).end(if t.phone { String::new() } else { s.keys.words(id) }), f)
}

fn does(r: crate::menu::Row, f: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    let f: Act = Box::new(f);
    r.el().focusable(true).on_press(move |s: &mut App, tx: &mut Tx| {
        close(s, tx);
        f(s, tx);
    })
}

pub fn list(t: Theme, label: &str) -> El {
    sheet(t).min_w(212.0).role("menu").label(label.to_owned()).focus_group()
}

fn note(s: &App, t: Theme, id: u64, at: &At, from_list: bool) -> El {
    let Some(h) = s.notes.iter().find(|h| h.id == id) else { return sheet(t) };
    let seek = (!from_list).then(|| {
        item("m-find", &icons::SEARCH, "Find in this note", t).end(if t.phone { String::new() } else { s.keys.words("notes_seek") }).el().focusable(true).on_press(|s: &mut App, tx: &mut Tx| {
            close(s, tx);
            crate::seek::open(s, tx);
        })
    });
    let web = (!from_list).then(|| keyed("m-web", &icons::GLOBE, "Read as a web page", "notes_web", s, t, crate::web::open));
    let copy = (!from_list).then(|| keyed("m-copy", &icons::COPY, "Copy as text", "notes_copy", s, t, crate::actions::copy));
    let open = from_list.then(|| act("m-open", &icons::NOTES, "Open", t, move |s, tx| {
        let list = s.in_notes();
        crate::way::to_note(s, id, list, tx);
        crate::way::as_one(s, |s| s.read_note(id, tx));
    }));
    let several = (from_list && s.with_list()).then(|| act("m-several", &icons::CHECK, "Select several", t, move |s, _| {
        s.picks = crate::picks::Picks { notes: vec![id], each: true, list: true, from_note: Some(id), ..Default::default() };
    }));
    let m = list(t, title(h)).children(open).children(several);
    if h.trashed.is_some() {
        return m.children(s.may_edit(h).then(|| act("m-back", &icons::BACK, "Put back", t, move |s, tx| s.put_back(id, tx)))).children(copy)
            .children(s.may_take(h).then(|| line(t))).children(s.may_take(h).then(|| act("m-forget", &icons::TRASH, "Delete forever", t, move |s, tx| s.delete_for_good(Some(id), tx))));
    }
    if !s.may_edit(h) {
        return m.children(seek).children(web).children(copy);
    }
    let (pin, name) = if h.pinned { (&icons::UNPIN, "Unpin") } else { (&icons::PIN, "Pin to top") };
    let (at, at2, at3, at4, at5) = (at.clone(), at.clone(), at.clone(), at.clone(), at.clone());
    // There is no room for it above the page.
    let older = (t.phone && !from_list).then(|| act("m-past", &icons::CLOCK, "Older versions", t, past::open));
    let people = crate::given::may(s, h).then(|| act("m-people", &icons::PEOPLE, "People", t, move |s, tx| self::open(s, Menu::People { id, at: at3.clone() }, tx)));
    m.child(keyed("m-pin", pin, name, "notes_pin", s, t, move |s, _| s.pin(id)))
        .children(s.may_take(h).then(|| keyed("m-move", &icons::FOLDER, "Move to folder", "notes_move", s, t, move |s, tx| move_note(s, id, at.clone(), tx))))
        .child(keyed("m-tag", &icons::TAG, "Tag or date", "notes_tag", s, t, move |s, tx| details::add(s, id, at2.clone(), tx)))
        .children(people)
        .children(crate::who::rows(s, t, h, &at4))
        .children(older)
        .children(seek)
        .children(web)
        .children(copy)
        .child(if s.is_note_template(h) { act("m-from", &icons::TEMPLATE, "New note from this", t, move |s, tx| crate::templates::from_note(s, id, tx)) } else {
            act("m-template", &icons::TEMPLATE, "Save as template", t, move |s, tx| crate::templates::save_note(s, id, tx))
        })
        .child(line(t))
        .child(keyed("m-trash", &icons::TRASH, "Move to Trash", "notes_trash", s, t, move |s, tx| crate::event::trash(s, id, at5.clone(), tx)))
}

fn folder(s: &App, t: Theme, id: u64, at: &At) -> Option<El> {
    let f = s.folder(id)?;
    let (a, b, c, d) = (at.clone(), at.clone(), at.clone(), at.clone());
    let sharing = share::folder_row(s, t, id, at);
    let (may, removes) = (s.may_change_folder(f), s.may_take_folder(f));
    let (private, hides, home) = (s.is_private_folder(f), s.may_hide(f) && removes, s.around(f.space));
    let (e, g, inside) = (at.clone(), at.clone(), f.space);
    // Who can open it is said for all of it, and not for a folder in a space that everybody is in.
    let sharing = if private { inside.filter(|_| s.can_sync()).map(|x| act("m-share", &icons::PEOPLE, "People", t, move |s, tx| share::open_people(s, x, tx))) } else { sharing };
    let mut others = s.all_spaces().filter(|x| *x != home);
    let carry = match (others.next(), others.next()) {
        (Some(only), None) => Some(act("m-space", &icons::LAYERS, format!("Move to {}", s.space_name(only)), t, move |s, tx| s.carry_folder(id, only, tx))),
        (Some(_), Some(_)) => Some(act("m-space", &icons::LAYERS, "Move to a space", t, move |s, tx| open(s, Menu::Carry { folder: id, at: c.clone() }, tx))),
        _ => None,
    };
    let shows = [(apps::Id::Kanban, "m-board", &icons::KANBAN, "Open as a board"), (apps::Id::Calendar, "m-cal", &icons::CALENDAR, "Show in the calendar"),
        (apps::Id::Table, "m-table", &icons::TABLE, "Open as a table")].into_iter().filter(|x| s.has_app(x.0) && !s.is_template(Some(id)))
        .map(|(app, key, i, name)| act(key, i, name, t, move |s, tx| apps::show_in(s, app, id, tx))).collect::<Vec<_>>();
    let some = !shows.is_empty();
    let aside = s.is_template(Some(id));
    let full = s.has_children(id) || s.canvases_of(id).next().is_some() || s.notes.iter().any(|h| h.folder == Some(id) && h.trashed.is_none());
    Some(list(t, &f.name).children(shows).children(some.then(|| line(t)))
        .children(sharing)
        .children(hides.then(|| act("m-hide", &icons::FOLDER_LOCK, "Make private", t, move |s, tx| { s.make_private(id, tx); })))
        .children((private && s.may_unhide(f)).then(|| act("m-unhide", &icons::FOLDER, "Open to everybody", t, move |s, tx| if s.others_in(s.around(inside)) == 0 { s.open_private(id, tx) } else { open(s, Menu::Unhide { folder: id, at: e.clone() }, tx) })))
        .children(may.then(|| col().w_full()
        .child(act("m-inside", &icons::NEWF, "New folder inside", t, move |s, tx| name_folder(s, None, Some(id), a.clone(), tx)))
        .children((s.has_app(apps::Id::Canvas) && !aside).then(|| act("m-canvas", &icons::CANVAS, "New canvas", t, move |s, tx| apps::canvas::place::ask(s, inside, Some(id), g.clone(), tx))))
        .children((!aside).then(|| crate::project::folder_row(s, t, id)))
        .children((aside && !f.templates).then(|| act("m-from", &icons::TEMPLATE, "New project from this", t, move |s, tx| crate::templates::from_folder(s, id, tx))))
        .children((full && !aside).then(|| act("m-starter", &icons::COPY, "New from this folder", t, move |s, tx| crate::starter::open(s, id, tx))))
        .children((full && !aside).then(|| act("m-template", &icons::TEMPLATE, "Save as template", t, move |s, tx| crate::templates::save_folder(s, id, tx))))
        .child(act("m-rename", &icons::PEN, "Rename", t, move |s, tx| name_folder(s, Some(id), None, b.clone(), tx)))
        .children(removes.then(|| act("m-section", &icons::SECTION, "Move to a section", t, move |s, tx| open(s, Menu::Sections { ids: vec![id], at: d.clone() }, tx))))
        .children(carry.filter(|_| removes))
        .child(line(t))
        .child(dots(t, f.color.as_deref(), true, move |s, c| crate::back::folder(s, id, "Changed a colour", |f| f.color = c.map(str::to_owned))))))
        .children((may && removes).then(|| col().w_full().child(line(t))
            .child(act("m-several", &icons::CHECK, "Select several", t, move |s, _| s.picks = crate::picks::Picks { ids: vec![id], each: true, ..Default::default() }))
            .children((full && !private).then(|| act("m-remove", &icons::MINUS, "Remove, keep notes", t, move |s, tx| s.remove_folder(id, tx))))
            .child(act("m-delete", &icons::TRASH, crate::picks::with(s, &[id]), t, move |s, tx| s.remove_folders(&[id], true, tx))))))
}

/// The colours there are, and none of them when that is one of the choices too.
pub fn dots(t: Theme, now: Option<&str>, none: bool, f: impl Fn(&mut App, Option<&'static str>) + Clone + 'static) -> El {
    let dot = |i: usize, name: &'static str, c: Option<&'static str>| {
        let (on, f) = (now == c, f.clone());
        let mut d = el().size(18.0, 18.0).radius(9.0).center();
        d = match c.and_then(hex) {
            Some(c) => d.fill(c),
            None => d.border(1.5, t.soft).child(el().w(16.0).h(1.5).fill(t.soft).rotate(-std::f32::consts::FRAC_PI_4)),
        };
        let ring = el().size(26.0, 26.0).radius(13.0).center().child(d);
        el().key(format!("dot{i}")).w(if t.phone { 60.0 } else { 38.0 }).h(t.tall(32.0)).radius(8.0).center().hover_fill(t.wash)
            .role("menuitemradio").label(name).help(name).checked(on).focusable(true).focus_ring(2.0, -2.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                close(s, tx);
                f(s, c);
            })
            .child(if on { ring.border(1.5, t.ink) } else { ring })
    };
    let mut dots: Vec<El> = none.then(|| dot(0, "No colour", None)).into_iter().collect();
    dots.extend(COLORS.iter().enumerate().map(|(i, (name, c))| dot(i + 1, name, Some(c))));
    let mut second = dots.split_off(dots.len().div_ceil(2));
    // Under each other, also when there is one less below.
    if second.len() < dots.len() { second.push(el().w(if t.phone { 60.0 } else { 38.0 })) }
    let line = |all: Vec<El>| row().w_full().justify_between().children(all);
    col().w_full().child(line(dots)).child(line(second))
}

fn input(edit: &TextEdit, key: &'static str, hint: &'static str, t: Theme) -> El {
    text_input(edit, theme::UI).key(key).grow(1.0).min_w(0.0).h_full().align_y(rune::Align::Center).color(t.ink).single_line().caret(t.accent, t.selection)
        .placeholder(hint, t.soft).label(hint)
}

fn naming(s: &App, t: Theme, what: Naming, at: &At, edit: &TextEdit) -> El {
    let (label, hint, make) = match what {
        Naming::New { .. } => ("New folder", "Folder name", "Create"),
        Naming::Folder(_) => ("Rename folder", "Folder name", "Rename"),
        Naming::Canvas(_) => ("Rename canvas", "Canvas name", "Rename"),
        Naming::NewCanvas { .. } => ("New canvas", "Canvas name", "Create"),
        Naming::NewSection(_) => ("New section", "Section name", "Create"),
        Naming::Section(_) => ("Rename section", "Section name", "Rename"),
        Naming::NewPrivate(_) => ("New private folder", "Folder name", "Create"),
        Naming::NewSpace => ("New space", "Space name", "Create"),
        Naming::Space(_) => ("Rename space", "Space name", "Rename"),
        Naming::Outside(_) => ("Rename calendar", "Calendar name", "Rename"),
        Naming::NewProject(_) => ("New project", "Project name", "Create"),
        Naming::Task(..) => ("New task", "Call the bank on Friday at 10:00", "Add"),
        Naming::Event { hour: None, .. } => ("New event", "Lunch with Ana at 13:00", "Add"),
        Naming::Event { .. } => ("New event", "Lunch with Ana", "Add"),
    };
    let field = input(edit, "folder-name", hint, t)
        .on_edit_opt(|s: &mut App| match &mut s.menu { Some(Menu::Name { edit, .. }) => Some(edit), _ => None })
        .on_submit(named);
    let at = at.clone();
    let other = |key: &'static str, i: &'static Icon, words: &'static str, help: &'static str, to: Naming| {
        let at = at.clone();
        row().key(key).w_full().h(t.tall(32.0)).px(9.0).gap(10.0).items_center().radius(8.0).hover_fill(t.chosen).press_fill(t.line)
            .role("button").label(words).help(help).focusable(true).focus_ring(2.0, -2.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                let typed = if let Some(Menu::Name { edit, .. }) = &s.menu { edit.text.clone() } else { String::new() };
                name(s, to, at.clone(), tx);
                if let Some(Menu::Name { edit, .. }) = &mut s.menu {
                    // What was typed goes on, so it isn't selected.
                    *edit = ui::typing(&typed);
                    edit.anchor = edit.focus;
                }
            })
            .child(icon(i, 16.0).color(t.soft)).child(text(words).font(theme::UI).color(t.ink))
    };
    let instead = if let Naming::New { parent: None, space, section: None } = what { Some(space) } else { None }.map(|space| col().w_full().pt(6.0)
        .child(other("section-instead", &icons::SECTION, "New section instead", "A title with folders under it", Naming::NewSection(space)))
        .children(space.filter(|_| s.me().is_some() && s.owns(space)).map(|x| other("private-instead", &icons::FOLDER_LOCK, "New private folder instead", "Only people you add can see it", Naming::NewPrivate(x)))));
    let about = match what {
        Naming::NewSpace => Some("Its own folders, tags and Inbox. Nothing personal shows in it.".to_owned()),
        Naming::NewPrivate(_) => Some("Only people you add can see it.".into()),
        Naming::NewProject(_) => Some("A folder with a page that shows its tasks, events, files and people.".into()),
        // What it makes of the words, while they are typed.
        Naming::Event { day, hour, .. } => {
            let (_, date, times) = crate::event::read_at(&edit.text, day, hour, s.offset);
            let today = crate::when::today(s.offset);
            let plain = edit.text.trim().is_empty() || (date, &times) == (crate::when::Date { day, minute: hour.map(|h| h.0) }, &crate::times::Times { long: hour.map_or(0, |h| h.1), ..Default::default() });
            Some(if plain { "You can write when it ends and how often, like 13:00 to 14:30 every week, or 3 days.".into() } else {
                [Some(times.words(date, today)), times.every_words(today).map(|w| crate::times::small(&w))].into_iter().flatten().collect::<Vec<_>>().join(", ")
            })
        }
        Naming::Task(_, on) => Some(apps::tasks::understood(s, &edit.text).map(|x| crate::planned::words(s, &apps::tasks::on(x.plan, on))).filter(|w| !w.is_empty()).unwrap_or_else(|| if on.is_some() { "For today. You can write another day, a time or a name." } else { "You can add a day, a time or a name." }.into())),
        _ => None,
    }.map(|w| text(w).font(theme::UI_SMALL).color(t.soft).w_full().max_lines(2).pt(10.0).px(2.0));
    // The day says which one was pressed.
    let head = if matches!(what, Naming::NewProject(_) | Naming::Task(..)) { Some(row().w_full().pb(12.0).px(2.0).gap(8.0).items_center()
        .child(text(label).font(theme::UI_STRONG).color(t.ink)).child(el().grow(1.0))
        .children(if let Naming::Task(Some(f), _) = what { Some(text(s.folder_name(Some(f)).to_owned()).font(theme::UI).color(t.soft).min_w(0.0).truncate()) } else { None }))
    } else if let Naming::Event { day, hour, .. } = what { Some(row().w_full().pb(12.0).px(2.0).gap(8.0).items_center()
        .child(text("New event").font(theme::UI_STRONG).color(t.ink)).child(el().grow(1.0))
        .child(text(crate::event::words(day, hour, crate::when::today(s.offset))).font(theme::UI).color(t.soft))) } else { None };
    sheet(t).w(if matches!(what, Naming::Event { .. }) { 420.0 } else if head.is_some() { 340.0 } else { 308.0 }).px(14.0).py(14.0).role("dialog").label(label)
        .children(head)
        .child(row().w_full().gap(8.0).items_center()
            .child(row().grow(1.0).min_w(0.0).h(t.tall(38.0)).px(12.0).items_center().radius(8.0).border(1.0, t.line).child(field))
            .child(el().key("make").h(t.tall(38.0)).px(if t.phone { 16.0 } else { 12.0 }).radius(8.0).center().fill(t.ink).hover_fill(t.ink.alpha(0.85))
                .role("button").label(make).focusable(true).focus_ring(2.0, 1.0, t.ink).on_press(named)
                .child(text(make).font(theme::UI_STRONG).color(t.paper))))
        .children(about)
        .children(instead)
}

fn named(s: &mut App, tx: &mut Tx) {
    let Some(Menu::Name { what, edit, .. }) = &s.menu else { return };
    let (what, name) = (*what, edit.text.trim().to_owned());
    if name.is_empty() {
        return;
    }
    close(s, tx);
    match what {
        Naming::Folder(id) => crate::back::folder(s, id, "Renamed a folder", |f| f.name = name),
        Naming::Canvas(id) => if let Some(was) = s.canvas(id).map(|c| c.name.clone()).filter(|w| *w != name) {
            s.rename_canvas(id, &name);
            crate::back::keep(s, "Renamed a canvas", Undo::CanvasName(id, was));
        },
        Naming::NewCanvas { space, folder } => if let Some(id) = s.add_canvas(&name, space, folder) { apps::canvas::go(s, id, None, tx) },
        Naming::New { parent, space, section } => {
            let id = s.add_folder_to(&name, parent, space);
            if section.is_some() && s.folder(id).is_some_and(|f| f.space == space) {
                let after = s.end_of(space, section, &[id]);
                s.settle(id, space, None, after);
                s.sort_folders();
            }
            crate::back::keep(s, format!("Added the folder {}", crate::back::named(&name)), Undo::NewFolder(id));
            s.go(Scope::Folder(id));
        }
        Naming::NewPrivate(space) => if let Some(id) = s.add_private(&name, Some(space)) {
            s.relist();
            s.go(crate::library::Scope::Folder(id));
        },
        Naming::Space(id) => if let Some(was) = s.spaces.iter().find(|x| x.id == id).map(|x| x.name.clone()).filter(|w| *w != name) {
            s.rename_space(id, &name);
            crate::back::keep(s, "Renamed a space", Undo::SpaceName(id, was));
        },
        Naming::Section(id) => crate::back::folder(s, id, "Renamed a section", |f| f.name = name),
        Naming::NewSection(space) => if let Some(id) = s.add_section(&name, space) {
            crate::back::keep(s, format!("Added the section {}", crate::back::named(&name)), Undo::NewFolder(id));
            tx.scroll_into_view(sections::key(id));
        },
        Naming::Outside(id) => apps::calendar::outside::change(s, id, |c| c.name = name),
        Naming::NewProject(space) => {
            let id = s.add_folder_to(&name, None, space);
            s.change_folder(id, |f| f.project = Some(crate::project::Health::Unsaid));
            crate::back::keep(s, format!("Added the project {}", crate::back::named(&name)), Undo::NewFolder(id));
            crate::project::to(s, id, tx)
        }
        Naming::Task(of, on) => apps::tasks::add_from(s, &name, of, on, tx),
        Naming::Event { day, whose, hour } => apps::calendar::add(s, &name, day, hour, whose, tx),
        Naming::NewSpace => {
            let id = s.add_space(&name);
            s.enter(Within::Only(Some(id)));
        }
    }
}

/// The name to make a folder with, when nothing in `space` is called exactly that.
fn new_name(s: &App, word: &str, space: spaces::Id) -> Option<String> {
    let word = word.trim();
    let same = |a: &str| words::fold(a) == words::fold(word);
    (!word.is_empty() && !same("Inbox") && !s.folders.iter().any(|f| f.space == space && same(&f.name))).then(|| word.to_owned())
}

fn mover(s: &App, t: Theme, id: u64, edit: &TextEdit, pick: usize) -> El {
    let now = s.place_of(id);
    // What is in no folder is in the Inbox. A canvas is not.
    let drawn = s.canvas(id).is_some();
    let home = now.and_then(|n| n.0);
    let field = input(edit, "move-to", "Move to", t)
        .on_edit_opt(|s: &mut App| match &mut s.menu { Some(Menu::Move { edit, .. }) => Some(edit), _ => None })
        .on_input_change(|s: &mut App, _| if let Some(Menu::Move { pick, .. }) = &mut s.menu { *pick = 0 })
        .on_input_key(|s: &mut App, ev, tx| {
            let Some(Menu::Move { id, edit, .. }) = &s.menu else { return false };
            let home = s.place_of(*id).and_then(|p| p.0);
            let n = s.places(&edit.text, home).len() + usize::from(new_name(s, &edit.text, home).is_some());
            let Some(Menu::Move { pick, .. }) = &mut s.menu else { return false };
            match ev.key {
                Key::Down if n > 0 => *pick = (*pick + 1) % n,
                Key::Up if n > 0 => *pick = (*pick + n - 1) % n,
                _ => return false,
            }
            tx.scroll_into_view(format!("to{pick}"));
            true
        })
        .on_submit(|s: &mut App, tx| if let Some(Menu::Move { pick, .. }) = &s.menu { moved(s, *pick, tx) });
    let places = s.places(&edit.text, home);
    let (many, typed) = (!s.spaces.is_empty(), !words::terms(&edit.text).is_empty());
    let n = places.len();
    let rows = places.into_iter().enumerate().flat_map(|(i, p)| {
        let (to, depth) = (p.folder, p.depth);
        let over = (many && !typed && to.is_none()).then(|| {
            row().w_full().h(t.row(32.0)).pl(7.0).pr(9.0).gap(8.0).items_center().child(spaces::mark(s, t, Within::Only(p.space)))
                .child(text(s.space_name(p.space).to_owned()).font(theme::UI_LABEL).color(t.soft).grow(1.0).min_w(0.0).truncate())
        });
        let color = to.and_then(|f| s.folder(f)).and_then(|f| f.color.as_deref()).and_then(hex);
        let mut el = item(format!("to{i}"), to.map_or(if drawn { &icons::CANVAS } else { &icons::INBOX }, |f| s.folder_icon(f)), if drawn && to.is_none() { "Not in a folder" } else { s.folder_name(to) }, t)
            .chosen(i == pick).tint(color).end(if many && typed { s.space_name(p.space) } else { "" }).el().pl(9.0 + depth as f32 * 16.0)
            .preserve_focus_on_press(true).on_press(move |s: &mut App, tx: &mut Tx| moved(s, i, tx));
        if now == Some((p.space, to)) {
            el = el.child(icon(&icons::CHECK, 15.0).color(t.soft));
        }
        over.into_iter().chain([el])
    });
    let new = new_name(s, &edit.text, home).map(|w| {
        item(format!("to{n}"), &icons::NEWF, format!("New folder \u{201c}{w}\u{201d}"), t).chosen(pick == n)
            .el().preserve_focus_on_press(true).on_press(move |s: &mut App, tx: &mut Tx| moved(s, n, tx))
    });
    sheet(t).w(300.0).role("dialog").label("Move to folder")
        .child(row().w_full().h(t.tall(36.0)).px(9.0).items_center().child(field))
        .child(line(t))
        .child(col().key("places").w_full().max_h(t.most(272.0)).scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge()
            .child(col().w_full().children(rows).children(new)))
}

fn moved(s: &mut App, i: usize, tx: &mut Tx) {
    let Some(Menu::Move { id, edit, .. }) = &s.menu else { return };
    let home = s.place_of(*id).and_then(|p| p.0);
    let (id, places, new) = (*id, s.places(&edit.text, home), new_name(s, &edit.text, home));
    let (space, to) = match (places.get(i), new) {
        (Some(p), _) => (p.space, p.folder),
        (None, Some(name)) => (home, Some(s.add_folder_to(&name, None, home))),
        _ => return,
    };
    close(s, tx);
    if std::mem::take(&mut s.picks.moving) { crate::picks::move_to(s, space, to, tx) } else if s.canvas(id).is_some() { s.move_canvas_to(id, space, to, tx) } else { s.move_note_to(id, space, to, tx) }
}

/// A plain row for the sidebar.
pub fn quiet_row(key: &'static str, i: &'static Icon, name: &'static str, t: Theme) -> El {
    crate::side::frame(t, key.into()).hover_fill(t.wash)
        .role("button").label(name).focusable(true).focus_ring(2.0, -2.0, t.ink)
        .child(icon(i, t.pic()).color(t.soft)).child(text(name).font(t.ui()).color(t.soft))
}

pub fn toast(s: &App, t: Theme, win: (f32, f32)) -> Option<El> {
    let m = s.toast.as_ref()?;
    let name = match m.undo { Some(Undo::Agents) => "Choose", Some(Undo::SendKey) => "Send it", Some(Undo::Restart) => "Restart", _ => "Undo" };
    let undo = m.undo.is_some().then(|| {
        el().key("undo").h(t.tall(38.0)).px(2.0).center().role("button").label(name).focusable(true).focus_ring(2.0, -4.0, t.on_over)
            .preserve_focus_on_press(true)
            .on_press(|s: &mut App, tx: &mut Tx| s.undo_toast(tx))
            .child(text(name).font(theme::UI_STRONG).color(t.on_over))
    });
    let body = row().key("toast").h(t.tall(38.0)).px(14.0).gap(14.0).items_center().radius(8.0).fill(t.over)
        .shadow(6.0, 24.0, Color::BLACK.alpha(0.27)).role("status").label(m.words.clone())
        .child(text(m.words.as_str()).font(theme::UI).color(t.on_over).max_w(if t.phone { win.0 - 120.0 } else { 420.0 }).truncate())
        .children(undo);
    // Not over the tools of a canvas.
    let (mid, low) = if crate::plug::stage::is_page(s) && s.over.is_none() { (win.0 - s.pane.get() / 2.0 - 8.0, 76.0 + t.room.bottom) } else { (win.0 / 2.0, 18.0 + t.room.bottom) };
    let (mid, low) = if t.phone { (win.0 / 2.0, if s.in_notes() && s.over.is_none() { 84.0 } else { 134.0 } + s.room.get().bottom) } else { (mid, low) };
    // Nor under the card of an agent.
    let mid = if s.agents.asks.is_empty() || win.0 < 900.0 { mid } else { mid.min((win.0 - 430.0 + if s.side_shown.get() { s.shown_widths.get().side } else { 0.0 }) / 2.0) };
    let body = body.anchored_rect([mid, win.1 - low, 0.0, 0.0], Side::Top, Align::Center, 0.0);
    // What is open takes every press outside it, so the message belongs to it.
    Some(if s.over.is_some() { body.anchored_scope("window") } else { body })
}
