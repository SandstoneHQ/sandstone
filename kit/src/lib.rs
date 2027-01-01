//! Make plugins for [Sandstone](https://usesandstone.com), the notes app.
//!
//! A plugin is one small file. It can have a page of its own, a block that goes in notes, and commands. It runs in a
//! sealed box: it can draw, keep what it is told, and do the things it asked for and the person allowed. It can't
//! open files, start programs or reach the internet by itself.
//!
//! ```
//! use sandstone::*;
//!
//! #[derive(Default)]
//! struct Counter {
//!     n: f64,
//! }
//!
//! impl Plugin for Counter {
//!     fn start(app: &mut App) -> Counter {
//!         Counter { n: app.load("n").num() }
//!     }
//!
//!     fn draw(&self, _: &App) -> Piece {
//!         row([title(self.n.to_string()), button("Add one").strong().on("add")]).gap(12.0).pad(20.0)
//!     }
//!
//!     fn event(&mut self, e: Event, app: &mut App) {
//!         if let Event::Press("add") = e {
//!             self.n += 1.0;
//!             app.save("n", self.n);
//!         }
//!     }
//! }
//!
//! let mut t = testing::Test::<Counter>::new();
//! t.press("add");
//! assert!(t.says("1"));
//! ```
//!
//! In a plugin, `sandstone::plugin!(Counter, "../plugin.json");` at the end turns it into one. `GUIDE.md` has the rest.

use std::rc::Rc;

pub mod day;
pub mod json;
pub mod keep;
pub mod piece;
mod tall;
#[cfg(not(target_arch = "wasm32"))]
pub mod testing;

pub use day::Day;
pub use json::Json;
pub use keep::keep;
pub use tall::words_tall;
pub use piece::{Piece, bar, board, button, calendars, card, chart, check, column, coming, cover, picture, dates, dot, entry, field, float, icon,
    ink, lane, layer, line, list, menu, month, name, notes, notes_in, people, people_in, person, pick, place, ring, row, rule, shape,
    sign, small, space, stage, table, tag_menu, task, text, title, todo, tool, undated, week, wire};

/// What something that can be refused gives. The words say why, for the person.
pub type Answer<T> = Result<T, String>;

pub trait Plugin: std::marker::Sized + 'static {
    /// When Sandstone opens, or when somebody added the plugin.
    fn start(app: &mut App) -> Self;

    /// What is on its page, or in its block when [`App::block`] is one. It is asked for after every event, so it only
    /// draws what is known already.
    fn draw(&self, app: &App) -> Piece;

    /// Something happened.
    fn event(&mut self, e: Event, app: &mut App);
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event<'a> {
    /// Somebody pressed what has `.on("…")` with these words.
    Press(&'a str),
    /// One of the commands in `plugin.json`, by its id.
    Command(&'a str),
    /// Something with `.drag("…")` was dropped on something with `.drop("…")`, or a card on a [`lane`]. A note is its id, and a
    /// lane too. On a board `before` is the card that it lies above now, and `None` when it is the last.
    Drop { what: &'a str, on: &'a str, before: Option<&'a str> },
    /// Things on a [`stage`] were moved to where they are now.
    Moved(&'a [Moved]),
    /// Somebody pulled an arrow from one thing on a stage to another.
    Joined { from: &'a str, to: &'a str },
    /// Somebody pulled an arrow from this thing to an empty place. You can offer what to put there.
    Pulled { from: &'a str, x: f32, y: f32 },
    /// A double press on an empty place of a stage.
    Place { x: f32, y: f32 },
    /// Things on a stage have another size now. Pulled at the left or the top they are somewhere else too.
    Sized(&'a [Sized]),
    /// A double press on a side of these on a stage: they should have their usual size again.
    Usual(&'a [String]),
    /// A line was drawn by hand on a stage with [`Piece::pen`].
    Drawn(&'a [(f32, f32)]),
    /// A double press on this thing on a stage, or Return on it. The usual answer is a [`field`] in it.
    Enter(&'a str),
    /// The shortcuts for these, on a stage, with what is chosen. Copy with [`App::copy`].
    Copy(&'a [String]),
    Cut(&'a [String]),
    /// Make the same again beside it.
    Double(&'a [String]),
    /// These words were pasted on a stage.
    Paste(&'a str),
    /// Pictures were pasted, dropped or chosen for a stage with [`Piece::pictures`], and their middle should be here.
    Pictures { all: &'a [Photo], x: f32, y: f32 },
    Undo,
    Redo,
    /// These are chosen on a stage now, by their keys. None when it is empty.
    Chosen(&'a [String]),
    /// Somebody pressed Delete with these chosen.
    Remove(&'a [String]),
    /// Somebody wrote in a field with `.live()`, which has this key. It also comes once when the field is new.
    Write(&'a str),
    /// A press on a thing of a stage that was chosen already, and where on it. For writing on it, for instance.
    Again { key: &'a str, x: f32, y: f32 },
    /// Tab in a field with `.tabs()`, which has this key.
    Next(&'a str),
    /// Escape in a field, which has this key. On a page that is one stage it is empty when nobody wrote: close what is open.
    Done(&'a str),
    /// Somebody wants to see this canvas, by its id, such as from the search.
    Show(&'a str),
    /// Its page or its block was opened.
    Open,
    /// Its page or its block isn't looked at any more, or Sandstone closes. Keep what isn't kept yet.
    Closed,
    /// Notes, people or canvases it may read were changed, or what it saved came from another device. Read again what you need.
    Changed,
    /// A new day began, or the time from [`App::again_in`] is over.
    Time,
}

/// Somebody in People. Their page is a note with the same id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Contact {
    pub id: String,
    pub name: String,
    /// Their work, such as `Florist`.
    pub does: String,
    pub phone: String,
    pub mail: String,
    /// Empty when they are in none, or in one that you may not see.
    pub folder: String,
    pub folder_name: String,
}

impl Contact {
    fn read(c: &Json) -> Contact {
        let s = |k: &str| c.get(k).str().to_owned();
        Contact { id: s("id"), name: s("name"), does: s("does"), phone: s("phone"), mail: s("mail"), folder: s("folder"), folder_name: s("folder_name") }
    }

    fn json(&self) -> Json {
        Json::map().with("id", &self.id).with("name", &self.name).with("does", &self.does).with("phone", &self.phone).with("mail", &self.mail).with("folder", &self.folder).with("folder_name", &self.folder_name)
    }
}

/// Something on a stage, and where its upper left corner is now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moved {
    pub key: String,
    pub x: f32,
    pub y: f32,
}

/// Something on a stage with another size, and where its upper left corner is now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sized {
    pub key: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// Sandstone, as a plugin sees it.
#[derive(Clone, Debug)]
pub struct App {
    now: Json,
    place: Json,
    fields: Json,
}

/// A note, without all of its words. [`App::read`] gives those.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Note {
    pub id: String,
    pub title: String,
    /// The id of its folder. Empty in an Inbox.
    pub folder: String,
    pub folder_name: String,
    pub tags: Vec<String>,
    pub day: Option<Day>,
    /// After midnight.
    pub minute: Option<u32>,
    /// The id of its column in Kanban, and its name.
    pub column: String,
    pub column_name: String,
    pub pinned: bool,
    /// Seconds since 1970.
    pub edited: i64,
    pub created: i64,
    /// How it begins.
    pub begins: String,
}

/// Which notes to look for. `Find::default()` finds all it may read.
#[derive(Clone, Debug, Default)]
pub struct Find {
    /// The id of a folder. Those inside it count too.
    pub folder: String,
    pub tag: String,
    /// Every one of these words is in the note.
    pub words: String,
    /// So many at most. 0 is as many as there are, up to 5,000.
    pub most: u32,
}

#[derive(Clone, Debug, Default)]
pub struct NewNote {
    pub title: String,
    /// Markdown.
    pub text: String,
    /// The id of a folder.
    pub folder: String,
    pub tags: Vec<String>,
    pub day: Option<Day>,
    /// The name of a column in Kanban.
    pub column: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Folder {
    pub id: String,
    pub name: String,
    /// The folder it is in. Empty at the top.
    pub inside: String,
    /// What the workspace is called.
    pub space: String,
    /// The columns of its board.
    pub columns: Vec<Column>,
}

/// A column of the board of a folder.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Column {
    /// Empty for a new one.
    pub id: String,
    pub name: String,
    /// How far things in it are: `ideas doing review done`.
    pub stage: String,
}

/// The notes of a folder that are on its board, see [`App::board`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Board {
    /// Empty when it is of all folders. It is another one than you asked for when only one folder in there has a board.
    pub folder: String,
    /// Folders with columns of their own are on it, so it has the four usual ones.
    pub mixed: bool,
    /// The columns can be changed.
    pub may_change: bool,
    pub lanes: Vec<Lane>,
    /// The boards that are in a mixed one: the id of the folder, and its name.
    pub boards: Vec<(String, String)>,
    /// Everybody who has a card here, by the ids that [`person`] takes. Whoever looks at it comes first.
    pub people: Vec<String>,
    /// The id of whoever looks at it, when they have a card.
    pub me: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Lane {
    pub column: Column,
    pub cards: Vec<Card>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Card {
    /// The id of the note.
    pub note: String,
    /// Who it is for.
    pub people: Vec<String>,
    /// Its tags, without the sign before them.
    pub tags: Vec<String>,
}

impl Column {
    fn json(&self) -> Json {
        Json::map().with("id", &self.id).with("name", &self.name).with("stage", &self.stage)
    }

    fn read(j: &Json) -> Column {
        Column { id: j.get("id").str().into(), name: j.get("name").str().into(), stage: j.get("stage").str().into() }
    }
}

/// A checkbox in a note.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Task {
    pub id: String,
    pub note: String,
    pub note_title: String,
    pub text: String,
    pub done: bool,
    /// Its own, or that of the one it is a part of.
    pub day: Option<Day>,
    pub minute: Option<u32>,
    /// How many steps in it is, in its note.
    pub level: u32,
    /// The one with a day that it is a part of. It goes by that day.
    pub part_of: String,
    /// It is for whoever looks at it, or for nobody.
    pub mine: bool,
    /// It is for somebody.
    pub given: bool,
    pub late: bool,
    /// It was ticked a moment ago on the page that is open. Leave it where it is until the page is opened again, so that nothing jumps
    /// away under the pointer.
    pub just_ticked: bool,
    /// Only from [`App::work_in`]: it is a card of a board, and its id is that of its note. Draw it with [`todo`].
    pub card: bool,
    /// Only from [`App::work_in`]: whom it is for, by the ids for [`person`]. Whoever looks at it comes first.
    pub people: Vec<String>,
    /// Only from [`App::work_in`]: the id of the folder or Inbox of its note, for [`place`].
    pub place: String,
}

/// A line of [`App::work_in`]. What isn't there is a dash.
fn read_work(t: &Json) -> Task {
    let mut w = t.str().split(' ');
    let mut next = || w.next().filter(|x| *x != "-").unwrap_or_default();
    let (id, note, level, is) = (next().to_owned(), next().to_owned(), next().parse().unwrap_or(0), next());
    let is = |c: char| is.contains(c);
    Task {
        id, note, level, card: is('c'), done: is('d'), just_ticked: is('j'), late: is('l'), mine: !is('t'), given: is('g'), day: next().parse().ok().map(Day), minute: next().parse().ok(), part_of: next().into(),
        people: next().split(',').filter(|p| !p.is_empty()).map(str::to_owned).collect(), place: next().into(), ..Task::default()
    }
}

fn read_task(t: &Json) -> Task {
    // Without words it is only a few letters, because there can be thousands: the id, the note, how far in, what is so, the day, the
    // minute, and what it is a part of.
    if let Json::Str(s) = t {
        let mut w = s.split(' ');
        let mut next = || w.next().unwrap_or_default();
        let (id, note, level, is) = (next().to_owned(), next().to_owned(), next().parse().unwrap_or(0), next());
        let is = |c: char| is.contains(c);
        return Task { id, note, level, done: is('d'), just_ticked: is('j'), late: is('l'), mine: !is('t'), given: is('g'), day: next().parse().ok().map(Day), minute: next().parse().ok(), part_of: next().into(), ..Task::default() };
    }
    let s = |k: &str| t.get(k).str().to_owned();
    Task {
        id: s("id"), note: s("note"), note_title: s("note_title"), text: s("text"), done: t.get("done").is(), day: Day::parse(t.get("day").str()), minute: minute(t.get("time")),
        level: t.get("level").num() as u32, part_of: s("part_of"), mine: !t.get("theirs").is(), given: t.get("given").is(), late: t.get("late").is(), just_ticked: t.get("ticked").is(), ..Task::default()
    }
}

/// What is on one day in one folder, see [`App::dated`]. Notes and tasks are apart.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Dated {
    pub day: Day,
    /// The folder or Inbox, by the id of a [`Place`]. Empty for events.
    pub place: String,
    /// These are tasks.
    pub tasks: bool,
    /// All of them in the few letters that [`dates`] takes, because there can be thousands.
    pub line: String,
}

impl Dated {
    fn read(j: &Json) -> Dated {
        let line = j.str().to_owned();
        let mut w = line.split(' ').next().unwrap_or_default().split(':');
        let (day, place, kind) = (w.next().and_then(|d| d.parse().ok()).unwrap_or(0), w.next().unwrap_or_default().to_owned(), w.next().unwrap_or_default());
        Dated { day: Day(day), place, tasks: kind == "t", line }
    }

    /// Each with a letter before its id: `n` a note, `t` a task, `a` a later time of a task that comes back, `e` an event.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.line.split(' ').skip(1)
    }
}

/// A folder, or the Inbox of a workspace, with something that has a day.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Place {
    pub id: String,
    /// What the workspace is called. Empty when there is only one.
    pub space: String,
    /// It has notes with a day.
    pub notes: bool,
    /// It has tasks with a day.
    pub tasks: bool,
}

/// Something in a calendar that somebody connected, on one of its days.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Appointment {
    /// For a line of [`dates`].
    pub id: String,
    pub day: Day,
    /// When it begins. Nothing when it is all day, or began on a day before.
    pub minute: Option<u32>,
    pub title: String,
    /// Where it is.
    pub at: String,
    /// What the calendar is called.
    pub calendar: String,
}

/// What [`App::understood`] found in some words.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Understood {
    /// Who and when, in words, such as `Tomorrow, 09:00`.
    pub words: String,
    pub repeats: bool,
}

/// One of the canvases of the app Canvas, which people and agents draw on together.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Canvas {
    pub id: String,
    pub name: String,
    /// What the workspace is called.
    pub space: String,
    /// The folder it is in. Empty when it is in none.
    pub folder: String,
    /// It can be looked at and not changed.
    pub reads: bool,
}

/// A picture that somebody put on a stage. It is kept as soon as it is on a canvas, as a [`Kind::Picture`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Photo {
    /// For [`picture`].
    pub file: String,
    pub name: String,
    /// In pixels, the right way up.
    pub w: u32,
    pub h: u32,
}

/// Something on a canvas.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thing {
    /// Empty for a new one.
    pub id: String,
    pub is: Kind,
    /// What is written on it. For a note it is its title, and empty when it may not be read.
    pub words: String,
    /// The second line of a shape. For a note it is how it begins.
    pub more: String,
    /// The note is in the Trash.
    pub gone: bool,
    /// The note has a picture, for [`cover`].
    pub picture: bool,
    /// Of a card or an area: `yellow green red violet grey blue`.
    pub hue: String,
    pub x: f32,
    pub y: f32,
    /// How large it is now. For an area this is its size. For the others see `own`.
    pub w: f32,
    pub h: f32,
    /// The width and height that somebody gave it. Without them a shape, a card and a note are as large as what is in them
    /// needs, and `w` and `h` say how large that is.
    pub own: Option<(f32, f32)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Kind {
    #[default]
    Card,
    /// With this [`sign`].
    Shape(String),
    Area,
    /// The id of the note, when it may be read.
    Note(String),
    /// The id of its file, for [`picture`]. `words` is what it is called. New ones come from people, see [`Event::Pictures`].
    Picture(String),
    Pen(Vec<(f32, f32)>),
    Arrow { from: String, to: String, dash: bool, both: bool },
}

impl std::hash::Hash for Thing {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        // What a plugin can't change isn't in there, and is drawn all the same.
        (self.json().to_string(), self.gone, self.picture).hash(h);
    }
}

impl Thing {
    fn json(&self) -> Json {
        let j = Json::map().with("id", &self.id).with("words", &self.words).with("more", &self.more).with("hue", &self.hue).with("x", self.x).with("y", self.y).with("w", self.w).with("h", self.h)
            .with("own", self.own.map_or_else(|| Json::List(Vec::new()), |(w, h)| Json::from(vec![w, h])));
        match &self.is {
            Kind::Card => j.with("is", "card"),
            Kind::Shape(s) => j.with("is", "shape").with("sign", s),
            Kind::Area => j.with("is", "area"),
            Kind::Note(n) => j.with("is", "note").with("note", n),
            Kind::Picture(f) => j.with("is", "picture").with("file", f),
            Kind::Pen(l) => j.with("is", "pen").with("line", Json::List(l.iter().map(|p| Json::from(vec![p.0, p.1])).collect())),
            Kind::Arrow { from, to, dash, both } => j.with("is", "arrow").with("from", from).with("to", to).with("dash", *dash).with("both", *both),
        }
    }

    fn read(j: &Json) -> Thing {
        let (s, n) = (|k: &str| j.get(k).str().to_owned(), |k: &str| j.get(k).num() as f32);
        let is = match j.get("is").str() {
            "shape" => Kind::Shape(s("sign")),
            "area" => Kind::Area,
            "note" => Kind::Note(s("note")),
            "picture" => Kind::Picture(s("file")),
            "pen" => Kind::Pen(pairs(j.get("line"))),
            "arrow" => Kind::Arrow { from: s("from"), to: s("to"), dash: j.get("dash").is(), both: j.get("both").is() },
            _ => Kind::Card,
        };
        Thing { id: s("id"), is, words: s("words"), more: s("more"), hue: s("hue"), x: n("x"), y: n("y"), w: n("w"), h: n("h"), gone: j.get("gone").is(), picture: j.get("picture").is(),
            own: Some(j.get("own").list()).filter(|l| l.len() == 2).map(|l| (l[0].num() as f32, l[1].num() as f32)) }
    }

    /// Moves it there. A line drawn by hand goes with all of its points.
    pub fn move_to(&mut self, x: f32, y: f32) {
        if let Kind::Pen(l) = &mut self.is { for p in l { *p = (p.0 + x - self.x, p.1 + y - self.y) } }
        (self.x, self.y) = (x, y);
    }
}

fn pairs(j: &Json) -> Vec<(f32, f32)> {
    j.list().iter().map(|p| (p.at(0).num() as f32, p.at(1).num() as f32)).collect()
}

/// Something to ask of an address. The person has to allow the address, which is in `plugin.json` under `web`.
#[derive(Clone, Debug, Default)]
pub struct Web {
    pub url: String,
    /// Sent with POST when there is one.
    pub body: Option<String>,
    pub headers: Vec<(String, String)>,
    /// How the service wants its key: `bearer`, `basic`, `header X-Api-Key` or `query key`. Sandstone asks the person
    /// for it, keeps it in the secure storage of their device and adds it. Your plugin never sees it.
    pub key: String,
}

thread_local! {
    /// What the last lists were: what was asked, the number of the answer, and what was in it.
    static LISTS: std::cell::RefCell<Vec<(String, f64, Box<dyn std::any::Any>)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn ids(j: &Json) -> Vec<String> {
    j.list().iter().map(|x| x.str().to_owned()).collect()
}

fn minute(j: &Json) -> Option<u32> {
    let (h, m) = j.str().split_once(':')?;
    Some(h.parse::<u32>().ok()? * 60 + m.parse::<u32>().ok()?)
}

fn when(day: Day, minute: Option<u32>) -> String {
    minute.map_or_else(|| day.to_string(), |m| format!("{day} {:02}:{:02}", m / 60 % 24, m % 60))
}

impl App {
    fn ask(&self, what: &str, with: Json) -> Answer<Json> {
        let a = host::ask(with.with("do", what));
        match a.get("no") {
            Json::Str(why) => Err(why.clone()),
            _ => Ok(a.get("ok").clone()),
        }
    }

    // Canvases, with `"canvases"` in `wants`.

    /// The canvases it may see.
    pub fn canvases(&self) -> Answer<Vec<Canvas>> {
        self.list("canvases", Json::map(), |c| Canvas { id: c.get("id").str().into(), name: c.get("name").str().into(), space: c.get("space").str().into(), folder: c.get("folder").str().into(), reads: c.get("reads").is() })
    }

    /// Everything on a canvas, the lowest first.
    pub fn things(&self, canvas: &str) -> Answer<Vec<Thing>> {
        self.list("things", Json::map().with("canvas", canvas), Thing::read)
    }

    /// Puts these on a canvas and takes those off it, as one step. A thing with an id that is there is changed, and one
    /// without is new. The answer has the ids of all that were put, in the same order. Everybody who has it open sees it.
    pub fn put(&mut self, canvas: &str, put: &[Thing], gone: &[String]) -> Answer<Vec<String>> {
        Ok(ids(&self.ask("draw", Json::map().with("canvas", canvas).with("put", Json::List(put.iter().map(Thing::json).collect())).with("gone", gone.to_vec()))?))
    }

    /// The same for a canvas that others work on too. `known` are the ids of those that were on it when you last looked. One of them that
    /// somebody took off since then stays off, with the arrows to it, and the answer has an empty id for it. With [`put`](App::put) it
    /// would come back, which is right for undoing.
    pub fn put_known(&mut self, canvas: &str, put: &[Thing], gone: &[String], known: &[String]) -> Answer<Vec<String>> {
        Ok(ids(&self.ask("draw", Json::map().with("canvas", canvas).with("put", Json::List(put.iter().map(Thing::json).collect())).with("gone", gone.to_vec()).with("known", known.to_vec()))?))
    }

    /// Draws lines of text such as `Phone -> API -> PostgreSQL: saves`, below what is there.
    pub fn put_text(&mut self, canvas: &str, text: &str) -> Answer<()> {
        self.ask("draw_text", Json::map().with("canvas", canvas).with("text", text)).map(drop)
    }

    /// Makes a canvas in this workspace, or in the first where it may. The answer is its id.
    pub fn new_canvas(&mut self, name: &str, space: &str) -> Answer<String> {
        self.ask("new_canvas", Json::map().with("name", name).with("space", space)).map(|j| j.str().to_owned())
    }

    pub fn rename_canvas(&mut self, canvas: &str, name: &str) -> Answer<()> {
        self.act("rename_canvas", Json::map().with("canvas", canvas).with("name", name))
    }

    /// Shows the folders it can go to, and the person chooses one. Only after somebody pressed something.
    pub fn move_canvas(&mut self, canvas: &str) -> Answer<()> {
        self.act("move_canvas", Json::map().with("canvas", canvas))
    }

    /// Asks the person for pictures on their device. [`Event::Pictures`] comes with those they chose, on a page that is one
    /// stage. Only after somebody pressed something.
    pub fn choose_pictures(&mut self) -> Answer<()> {
        self.act("choose_pictures", Json::map())
    }

    /// Only after somebody pressed something. Sandstone says that it is gone and offers to bring it back.
    pub fn drop_canvas(&mut self, canvas: &str) -> Answer<()> {
        self.act("drop_canvas", Json::map().with("canvas", canvas))
    }

    /// Puts these over all others, or under them.
    pub fn raise(&mut self, canvas: &str, things: &[String], front: bool) -> Answer<()> {
        self.act("raise", Json::map().with("canvas", canvas).with("list", things.to_vec()).with("front", front))
    }

    /// Signs and logos whose names have these words, for [`sign`]: what to call them, and their names.
    pub fn signs(&self, words: &str) -> Vec<(String, String)> {
        self.signs_in("", words)
    }

    /// The names of the groups they are in, such as `Logos`.
    pub fn sign_groups(&self) -> Vec<String> {
        self.ask("sign_groups", Json::map()).map(|l| l.list().iter().map(|s| s.str().to_owned()).collect()).unwrap_or_default()
    }

    /// Those of one group, up to 240 of them.
    pub fn signs_in(&self, group: &str, words: &str) -> Vec<(String, String)> {
        self.ask("signs", Json::map().with("words", words).with("group", group)).map(|l| l.list().iter().map(|s| (s.at(0).str().to_owned(), s.at(1).str().to_owned())).collect()).unwrap_or_default()
    }

    fn list<T: Clone + 'static>(&self, what: &str, with: Json, read: impl Fn(&Json) -> T) -> Answer<Vec<T>> {
        self.shared(what, with, read).map(Rc::unwrap_or_clone)
    }

    /// A list that is asked for again and again. Only what changed since the last time comes, and the rest is still here.
    fn shared<T: Clone + 'static>(&self, what: &str, with: Json, read: impl Fn(&Json) -> T) -> Answer<Rc<Vec<T>>> {
        let name = format!("{what} {with}");
        self.shared_as(name, what, with, read)
    }

    /// The same list of other days has a lot in common with the last one, so it has the same name.
    fn between<T: Clone + 'static>(&self, what: &str, with: Json, from: Day, to: Day, read: impl Fn(&Json) -> T) -> Answer<Rc<Vec<T>>> {
        let with = with.with("words", if from == self.today() { "next" } else { "" });
        let name = format!("{what} {with}");
        self.shared_as(name, what, with.with("from", f64::from(from.0)).with("to", f64::from(to.0)), read)
    }

    fn shared_as<T: Clone + 'static>(&self, name: String, what: &str, with: Json, read: impl Fn(&Json) -> T) -> Answer<Rc<Vec<T>>> {
        let had = LISTS.with_borrow_mut(|l| l.iter().position(|x| x.0 == name).map(|i| l.remove(i)));
        let (n, old) = had.map(|x| (x.1, x.2)).and_then(|(n, all)| Some((n, *all.downcast::<Rc<Vec<T>>>().ok()?))).unwrap_or_default();
        let a = host::ask(with.with("do", what).with("after", n));
        if let Json::Str(why) = a.get("no") { return Err(why.clone()) }
        // All as it was is the same list, so that whoever keeps it sees that at once.
        let same = matches!(a.get("ok").list(), [Json::List(l)] if l.len() == 2 && l[0].num() == 0.0 && l[1].num() as usize == old.len());
        let mut all = Vec::with_capacity(old.len());
        for x in a.get("ok").list().iter().filter(|_| !same) {
            match x {
                // So many that are as they were, from there on.
                Json::List(l) => {
                    let at = |i: usize| l.get(i).map_or(0, |n| n.num() as usize);
                    all.extend(old.iter().skip(at(0)).take(at(1)).cloned());
                }
                x => all.push(read(x)),
            }
        }
        let all = if same { old } else { Rc::new(all) };
        if a.get("n").there() {
            LISTS.with_borrow_mut(|l| {
                if l.len() >= 8 { l.remove(0); }
                l.push((name, a.get("n").num(), Box::new(all.clone())));
            });
        }
        Ok(all)
    }

    // The place it is drawn in.

    /// The day it is for the person.
    pub fn today(&self) -> Day {
        Day::parse(self.now.get("day").str()).unwrap_or_default()
    }

    /// Minutes after midnight.
    pub fn minute(&self) -> u32 {
        minute(self.now.get("time")).unwrap_or(0)
    }

    /// Seconds since 1970.
    pub fn seconds(&self) -> i64 {
        self.now.get("seconds").num() as i64
    }

    /// How much room there is from left to right. A phone has about 350.
    pub fn width(&self) -> f32 {
        self.place.get("width").num() as f32
    }

    /// How much of its page can be seen at once, for something that fills it: `stage(…).height(app.height() - 60.0)`.
    /// In a note it is 0, because a block is as tall as it is.
    pub fn height(&self) -> f32 {
        self.place.get("height").num() as f32
    }

    pub fn phone(&self) -> bool {
        self.place.get("phone").is()
    }

    /// The folder that somebody chose for the page, for a plugin with `"folders": true`. Empty is all of them. You hear
    /// [`Event::Changed`] when it is another one.
    pub fn folder(&self) -> &str {
        self.place.get("folder").str()
    }

    /// Only after somebody pressed something.
    pub fn show_folder(&mut self, folder: &str) -> Answer<()> {
        self.act("show_folder", Json::map().with("folder", folder))
    }

    /// Somebody can write in this [`field`] of the page now. For after a press or a command.
    pub fn focus(&mut self, field: &str) -> Answer<()> {
        self.act("focus", Json::map().with("key", field))
    }

    /// Opens the [`menu`] with this key, which can be one that is only drawn after this. Only after somebody pressed something.
    pub fn open_menu(&mut self, key: &str) -> Answer<()> {
        self.act("menu", Json::map().with("key", key))
    }

    /// The block in a note that this is about, or `None` on its page.
    pub fn block(&self) -> Option<&str> {
        Some(self.place.get("block").str()).filter(|b| !b.is_empty())
    }

    /// The words that this block keeps in the note. They travel with the note, also to people it is shared with.
    pub fn block_text(&self) -> &str {
        self.place.get("text").str()
    }

    /// Whether somebody may change the note that this block is in.
    pub fn block_reads_only(&self) -> bool {
        self.place.get("reads").is()
    }

    pub fn set_block_text(&mut self, words: impl Into<String>) -> Answer<()> {
        let words = words.into();
        self.ask("block", Json::map().with("text", words.as_str()))?;
        self.place.set("text", words);
        Ok(())
    }

    /// What is written in a [`field`].
    pub fn field(&self, key: &str) -> &str {
        self.fields.get(key).str()
    }

    pub fn set_field(&mut self, key: &str, words: &str) {
        self.fields.set(key, words);
        let _ = self.ask("field", Json::map().with("key", key).with("text", words));
    }

    // What it keeps. It is on all of the person's devices, and nobody else's.

    /// `Json::Null` when there is nothing.
    pub fn load(&self, key: &str) -> Json {
        self.ask("load", Json::map().with("key", key)).unwrap_or_default()
    }

    /// Keys can be 100 letters long, what is kept under one 60 KB, and all of it 2 MB. Use one key for each thing, such as a
    /// day, so that two devices never write over each other. `Json::Null` takes it away.
    pub fn save(&mut self, key: &str, v: impl Into<Json>) -> bool {
        self.ask("save", Json::map().with("key", key).with("value", v)).is_ok()
    }

    /// The keys that begin with these letters, in order.
    pub fn keys(&self, begins: &str) -> Vec<String> {
        self.ask("keys", Json::map().with("begins", begins)).map(|k| ids(&k)).unwrap_or_default()
    }

    // Notes, for a plugin that asked for them.

    pub fn notes(&self, f: &Find) -> Answer<Vec<Note>> {
        self.list("notes", Json::map().with("folder", &f.folder).with("tag", &f.tag).with("words", &f.words).with("most", f.most), |n| {
            let s = |k: &str| n.get(k).str().to_owned();
            Note {
                id: s("id"), title: s("title"), folder: s("folder"), folder_name: s("folder_name"), tags: ids(n.get("tags")), day: Day::parse(n.get("day").str()), minute: minute(n.get("time")),
                column: s("column"), column_name: s("column_name"), pinned: n.get("pinned").is(), edited: n.get("edited").num() as i64, created: n.get("created").num() as i64, begins: s("begins"),
            }
        })
    }

    /// All of a note, as Markdown.
    pub fn read(&self, note: &str) -> Answer<String> {
        self.ask("read", Json::map().with("note", note)).map(|t| t.str().to_owned())
    }

    pub fn folders(&self) -> Answer<Vec<Folder>> {
        self.list("folders", Json::map(), |f| Folder {
            id: f.get("id").str().into(), name: f.get("name").str().into(), inside: f.get("in").str().into(), space: f.get("space").str().into(),
            columns: f.get("columns").list().iter().map(Column::read).collect(),
        })
    }

    /// The board of a folder, or of all of them when `folder` is empty.
    pub fn board(&self, folder: &str) -> Answer<Board> {
        let b = self.ask("board", Json::map().with("folder", folder))?;
        let card = |c: &Json| {
            let mut all = if let Json::Str(n) = c { vec![n.clone()] } else { ids(c) };
            if all.is_empty() { return Card::default() }
            let note = all.remove(0);
            Card { tags: ids(b.get("tags").get(&note)), note, people: all }
        };
        Ok(Board {
            folder: b.get("folder").str().into(), mixed: b.get("mixed").is(), may_change: b.get("may").is(), people: ids(b.get("people")), me: b.get("me").str().into(),
            lanes: b.get("lanes").list().iter().map(|l| Lane { column: Column::read(l), cards: l.get("cards").list().iter().map(card).collect() }).collect(),
            boards: b.get("boards").list().iter().map(|x| (x.at(0).str().to_owned(), x.at(1).str().to_owned())).collect(),
        })
    }

    /// The tags of the notes in a folder and in those below it, or of all when `folder` is empty, and how many have each. The most used is first.
    pub fn tags(&self, folder: &str) -> Answer<Vec<(String, usize)>> {
        self.list("tags", Json::map().with("folder", folder), |t| (t.get("tag").str().to_owned(), t.get("notes").num() as usize))
    }

    /// Every checkbox in the notes it may read, as they are in their notes, by the names of those.
    pub fn tasks(&self) -> Answer<Vec<Task>> {
        self.list("tasks", Json::map().with("text", true), read_task)
    }

    /// Those of a folder and what is in it, or of all when `folder` is empty, without their words and the names of their notes. For a
    /// [`list`] of [`task`]s, which has those by itself, and quicker with thousands. What is ticked is left out unless `done`, but for
    /// the parts of something that is still open and what was [ticked just now](Task::just_ticked).
    pub fn tasks_in(&self, folder: &str, done: bool) -> Answer<Rc<Vec<Task>>> {
        self.shared("tasks", Json::map().with("folder", folder).with("done", done), read_task)
    }

    /// The same with the cards of boards that are something to do: somebody has them, or they have a due date. They come folder by folder as
    /// in the sidebar, and each says [whom it is for](Task::people) and [where it is](Task::place).
    pub fn work_in(&self, folder: &str, done: bool) -> Answer<Rc<Vec<Task>>> {
        self.shared("tasks", Json::map().with("folder", folder).with("done", done).with("cards", true), read_work)
    }

    /// Notes and tasks that have a day, on these days, for a [`month`] of [`dates`]. Of a folder and what is in it, or of all when
    /// `folder` is empty. A line for each day and folder, in the order of the days. A task that comes back is there each time
    /// when that is up to 400 days, and once when it is more.
    pub fn dated(&self, from: Day, to: Day, folder: &str) -> Answer<Rc<Vec<Dated>>> {
        self.between("dated", Json::map().with("folder", folder), from, to, Dated::read)
    }

    /// Where there is something with a day, whenever that is, in the order of the sidebar.
    pub fn places(&self) -> Answer<Rc<Vec<Place>>> {
        self.shared("places", Json::map(), |p| Place { id: p.get("id").str().into(), space: p.get("space").str().into(), notes: p.get("notes").is(), tasks: p.get("tasks").is() })
    }

    // People, with `"people"` in `wants`. They are others, so they are allowed by themselves: without it you don't see their pages either.

    /// The people in a folder and those below it by their names, or all that it may see when it is empty. `words` finds by name, work,
    /// phone or email. For showing them [`people_in`] is enough, and quicker.
    pub fn people(&self, folder: &str, words: &str) -> Answer<Vec<Contact>> {
        self.list("people", Json::map().with("folder", folder).with("words", words), Contact::read)
    }

    /// The first of them, without asking for the others.
    pub fn first_person(&self, folder: &str, words: &str) -> Answer<Option<Contact>> {
        self.list("people", Json::map().with("folder", folder).with("words", words).with("most", 1.0), Contact::read).map(|mut p| p.pop())
    }

    /// Opens an empty page for somebody new, in this folder or in none. Only after somebody pressed something.
    pub fn new_person(&mut self, folder: &str) -> Answer<()> {
        self.act("new_person", Json::map().with("folder", folder))
    }

    /// The window that takes people from a contacts file, where the person chooses whom. Only after somebody pressed something.
    pub fn bring_people(&mut self) -> Answer<()> {
        self.act("bring_people", Json::map())
    }

    /// Makes a page for somebody, in the folder of `c` or in none, and gives its id. The person can undo it.
    pub fn add_person(&mut self, c: &Contact) -> Answer<String> {
        self.ask("add_person", c.json()).map(|x| x.str().to_owned())
    }

    /// Changes what somebody does and how to reach them, by its id. The person can undo it. A name is the title of a page, and
    /// [`App::rename`] changes it.
    pub fn change_person(&mut self, c: &Contact) -> Answer<()> {
        self.act("change_person", Json::map().with("person", &c.id).with("does", &c.does).with("phone", &c.phone).with("mail", &c.mail))
    }

    // Calendars that somebody connected, with `"calendars": "read"` in `wants`. It hears `Event::Changed` when there is something new.

    /// What is on in them on these days. One that goes on for days is there on each. What somebody made a note of is left out, and so
    /// are calendars that they hide. Up to 400 days at a time, within ten years from today.
    pub fn events(&self, from: Day, to: Day) -> Answer<Vec<Appointment>> {
        let s = |j: &Json, k: &str| j.get(k).str().to_owned();
        self.between("events", Json::map().with("text", true), from, to, |e| Appointment { id: s(e, "event"), day: Day::parse(e.get("day").str()).unwrap_or_default(), minute: minute(e.get("time")), title: s(e, "title"), at: s(e, "at"), calendar: s(e, "calendar") }).map(Rc::unwrap_or_clone)
    }

    /// The same as lines for [`dates`], which is quicker.
    pub fn events_in(&self, from: Day, to: Day) -> Answer<Rc<Vec<Dated>>> {
        self.between("events", Json::map(), from, to, Dated::read)
    }

    /// What Sandstone reads in the words of a new task about who and when, such as `every Friday`. Nothing when there is no such thing.
    pub fn understood(&self, words: &str) -> Answer<Option<Understood>> {
        let u = self.ask("understood", Json::map().with("text", words))?;
        Ok(u.there().then(|| Understood { words: u.get("words").str().into(), repeats: u.get("repeats").is() }))
    }

    // Changing notes. The person can undo each of these.

    /// Gives the id of the note.
    pub fn new_note(&mut self, n: &NewNote) -> Answer<String> {
        let mut a = Json::map().with("title", &n.title).with("text", &n.text).with("folder", &n.folder).with("tags", n.tags.clone()).with("column", &n.column);
        if let Some(d) = n.day { a.set("date", d) }
        self.ask("new_note", a).map(|x| x.str().to_owned())
    }

    fn act(&mut self, what: &str, with: Json) -> Answer<()> {
        self.ask(what, with).map(drop)
    }

    /// Adds Markdown at the end.
    pub fn append(&mut self, note: &str, text: &str) -> Answer<()> {
        self.act("append", Json::map().with("note", note).with("text", text))
    }

    /// Replaces words that are in the note once, as [`App::read`] gives them.
    pub fn replace(&mut self, note: &str, old: &str, new: &str) -> Answer<()> {
        self.act("replace", Json::map().with("note", note).with("old", old).with("new", new))
    }

    pub fn rename(&mut self, note: &str, title: &str) -> Answer<()> {
        self.act("rename", Json::map().with("note", note).with("title", title))
    }

    pub fn tag(&mut self, note: &str, add: &[&str], remove: &[&str]) -> Answer<()> {
        self.act("tag", Json::map().with("note", note).with("add", add.to_vec()).with("remove", remove.to_vec()))
    }

    pub fn move_to(&mut self, note: &str, folder: &str) -> Answer<()> {
        self.act("move", Json::map().with("note", note).with("folder", folder))
    }

    /// `None` takes the day off.
    pub fn set_day(&mut self, note: &str, day: Option<Day>, minute: Option<u32>) -> Answer<()> {
        self.act("day", Json::map().with("note", note).with("date", day.map_or_else(String::new, |d| when(d, minute))))
    }

    /// Puts it in a column of the board of its folder, last, or above the note `before`.
    pub fn set_column(&mut self, note: &str, column: &str, before: Option<&str>) -> Answer<()> {
        self.act("column", Json::map().with("note", note).with("column", column).with("before", before))
    }

    /// Puts a note in a lane of the board of this folder, above the note `before`, or last. The folder and the lane are those
    /// of [`App::board`]. On a mixed board it goes to the column of its own folder that is as far.
    pub fn put_card(&mut self, folder: &str, note: &str, lane: &str, before: Option<&str>) -> Answer<()> {
        self.act("put", Json::map().with("folder", folder).with("note", note).with("lane", lane).with("before", before))
    }

    /// Lets somebody write the names of new cards at the end of that lane, each of which is a note. On a phone, and where no such
    /// lane is on the page, it makes one and opens it. Only after they pressed something.
    pub fn new_card(&mut self, folder: &str, lane: &str) -> Answer<()> {
        self.act("new_card", Json::map().with("folder", folder).with("lane", lane))
    }

    /// Changes the columns of a folder to these, in this order. One without an id is new. The cards of one that is left out go to
    /// the one beside it, and the person can undo that. The answer has the ids. Only after somebody pressed something.
    pub fn set_columns(&mut self, folder: &str, columns: &[Column]) -> Answer<Vec<String>> {
        Ok(ids(&self.ask("columns", Json::map().with("folder", folder).with("list", Json::List(columns.iter().map(Column::json).collect())))?))
    }

    pub fn trash(&mut self, note: &str) -> Answer<()> {
        self.act("trash", Json::map().with("note", note))
    }

    /// Adds a task to the note My tasks, with the day and the person that its words say.
    pub fn add_task(&mut self, words: &str) -> Answer<()> {
        self.act("add_task", Json::map().with("text", words))
    }

    /// What was [ticked just now](Task::just_ticked) counts as ticked from here on, such as after somebody chose to see something else.
    pub fn settle_ticks(&mut self) -> Answer<()> {
        self.act("settle", Json::map())
    }

    pub fn tick(&mut self, task: &str, done: bool) -> Answer<()> {
        self.act("tick", Json::map().with("task", task).with("done", done))
    }

    // The internet and reminders, for a plugin that asked for them.

    /// Waits for the answer. The plugin doesn't hear anything else meanwhile, and Sandstone goes on.
    pub fn web(&self, w: &Web) -> Answer<String> {
        let headers = Json::List(w.headers.iter().map(|(k, v)| Json::from(vec![k.as_str(), v.as_str()])).collect());
        self.ask("web", Json::map().with("url", &w.url).with("body", w.body.clone()).with("headers", headers).with("key", &w.key)).map(|t| t.str().to_owned())
    }

    /// Reminds the person at that time, also when Sandstone is closed. One with the same id is replaced.
    pub fn remind(&mut self, id: &str, day: Day, minute: u32, words: &str) -> Answer<()> {
        self.act("remind", Json::map().with("id", id).with("at", when(day, Some(minute))).with("text", words))
    }

    pub fn forget(&mut self, id: &str) -> Answer<()> {
        self.act("forget", Json::map().with("id", id))
    }

    // The person.

    /// A line at the bottom that goes away by itself.
    pub fn say(&mut self, words: &str) {
        let _ = self.act("say", Json::map().with("text", words));
    }

    /// Only after somebody pressed something.
    pub fn open_note(&mut self, note: &str) -> Answer<()> {
        self.act("open", Json::map().with("note", note))
    }

    /// Only after somebody pressed something.
    pub fn copy(&mut self, words: &str) -> Answer<()> {
        self.act("copy", Json::map().with("text", words))
    }

    /// [`Event::Time`] comes after so many seconds, at least 0.2, while the plugin is on the screen.
    pub fn again_in(&mut self, seconds: impl Into<f64>) {
        let _ = self.act("again", Json::map().with("seconds", seconds.into()));
    }
}

/// Turns one message from Sandstone into what the plugin does.
#[doc(hidden)]
pub fn heard<P: Plugin>(it: &mut Option<P>, m: &Json) -> Json {
    let mut app = App { now: m.get("now").clone(), place: m.get("place").clone(), fields: m.get("fields").clone() };
    if it.is_none() {
        *it = Some(P::start(&mut app));
    }
    let Some(p) = it else { return Json::Null };
    let what = m.get("what").str();
    let keys = ids(m.get("list"));
    let line = if m.get("is").str() == "drawn" { pairs(m.get("list")) } else { Vec::new() };
    let moved: Vec<Moved> = m.get("list").list().iter().map(|x| Moved { key: x.get("key").str().into(), x: x.get("x").num() as f32, y: x.get("y").num() as f32 }).collect();
    let sized: Vec<Sized> = if m.get("is").str() == "sized" { m.get("list").list().iter().map(|x| { let n = |k: &str| x.get(k).num() as f32; Sized { key: x.get("key").str().into(), x: n("x"), y: n("y"), w: n("w"), h: n("h") } }).collect() } else { Vec::new() };
    let photos: Vec<Photo> = if m.get("is").str() == "pictures" { m.get("list").list().iter().map(|x| Photo { file: x.get("file").str().into(), name: x.get("name").str().into(), w: x.get("w").num() as u32, h: x.get("h").num() as u32 }).collect() } else { Vec::new() };
    let e = match m.get("is").str() {
        "draw" => {
            keep::begins(&app.place, app.now.get("day"), m.get("again").is());
            let drawn = p.draw(&app).0;
            keep::ends();
            return drawn;
        }
        "press" => Event::Press(what),
        "command" => Event::Command(what),
        "drop" => Event::Drop { what, on: m.get("on").str(), before: Some(m.get("before").str()).filter(|b| !b.is_empty()) },
        "moved" => Event::Moved(&moved),
        "joined" => Event::Joined { from: m.get("from").str(), to: m.get("to").str() },
        "pulled" => Event::Pulled { from: m.get("from").str(), x: m.get("x").num() as f32, y: m.get("y").num() as f32 },
        "again" => Event::Again { key: what, x: m.get("x").num() as f32, y: m.get("y").num() as f32 },
        "next" => Event::Next(what),
        "done" => Event::Done(what),
        "show" => Event::Show(what),
        "place" => Event::Place { x: m.get("x").num() as f32, y: m.get("y").num() as f32 },
        "chosen" => Event::Chosen(&keys),
        "remove" => Event::Remove(&keys),
        "sized" => Event::Sized(&sized),
        "usual" => Event::Usual(&keys),
        "drawn" => Event::Drawn(&line),
        "enter" => Event::Enter(what),
        "copy" => Event::Copy(&keys),
        "cut" => Event::Cut(&keys),
        "double" => Event::Double(&keys),
        "paste" => Event::Paste(m.get("text").str()),
        "pictures" => Event::Pictures { all: &photos, x: m.get("x").num() as f32, y: m.get("y").num() as f32 },
        "undo" => Event::Undo,
        "redo" => Event::Redo,
        "write" => Event::Write(what),
        "open" => Event::Open,
        "closed" => Event::Closed,
        "changed" => Event::Changed,
        "time" => Event::Time,
        _ => return Json::Null,
    };
    p.event(e, &mut app);
    Json::Null
}

#[cfg(target_arch = "wasm32")]
#[doc(hidden)]
pub mod host {
    use crate::json::Json;

    #[link(wasm_import_module = "sandstone")]
    unsafe extern "C" {
        #[link_name = "ask"]
        fn ask_for(at: *const u8, len: usize) -> usize;
        fn answer(at: *mut u8);
        fn broke(at: *const u8, len: usize);
    }

    pub fn ask(m: Json) -> Json {
        let s = m.to_string();
        // Sandstone reads `s`, says how long the answer is, and writes that many letters into `a`.
        let a = unsafe {
            let mut a = vec![0u8; ask_for(s.as_ptr(), s.len())];
            answer(a.as_mut_ptr());
            a
        };
        String::from_utf8(a).ok().and_then(|a| Json::parse(&a)).unwrap_or_default()
    }

    /// Says why it stopped, which a sealed box has no other way to do.
    pub fn listen() {
        std::panic::set_hook(Box::new(|p| {
            let s = p.to_string();
            unsafe { broke(s.as_ptr(), s.len()) }
        }));
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[doc(hidden)]
pub mod host {
    pub use crate::testing::ask;
}

/// Makes a plugin of a type. The second is where `plugin.json` is, seen from the file this is in.
#[macro_export]
macro_rules! plugin {
    ($p:ty, $about:literal) => {
        #[cfg(target_arch = "wasm32")]
        mod sandstone_plugin {
            use super::*;

            const ABOUT: &[u8] = include_bytes!($about);
            #[unsafe(link_section = "sandstone")]
            #[used]
            static KEPT: [u8; ABOUT.len()] = *include_bytes!($about);

            thread_local! {
                static IT: ::std::cell::RefCell<Option<$p>> = const { ::std::cell::RefCell::new(None) };
                static ROOM: ::std::cell::RefCell<Vec<u8>> = const { ::std::cell::RefCell::new(Vec::new()) };
            }

            /// Room for a message of so many letters.
            #[unsafe(no_mangle)]
            pub extern "C" fn sandstone_room(len: usize) -> *mut u8 {
                ROOM.with_borrow_mut(|r| {
                    r.clear();
                    r.resize(len, 0);
                    r.as_mut_ptr()
                })
            }

            /// Takes the message from there and leaves the answer there: where it is and how long.
            #[unsafe(no_mangle)]
            pub extern "C" fn sandstone_hear() -> u64 {
                $crate::host::listen();
                let m = ROOM.with_borrow_mut(::std::mem::take);
                let m = ::std::string::String::from_utf8(m).ok().and_then(|m| $crate::Json::parse(&m)).unwrap_or_default();
                let out = IT.with_borrow_mut(|it| $crate::heard::<$p>(it, &m)).to_string().into_bytes();
                ROOM.with_borrow_mut(|r| {
                    *r = out;
                    (r.as_ptr() as u64) << 32 | r.len() as u64
                })
            }
        }
    };
}
