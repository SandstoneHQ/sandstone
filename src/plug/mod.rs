//! Plugins: small programs that somebody else, or we, made. Each runs in a sealed box (`cell.rs`) on a thread of its
//! own, so one that is slow or broken never holds up Sandstone. It says what it wants to do (`about.rs`), and does
//! only what somebody allowed (`asks.rs`). It draws with the same pieces as dashboards. What it keeps is synced to
//! this person's other devices and to nobody else.

pub mod about;
pub mod asks;
pub mod cell;
pub mod cli;
pub mod list;
pub mod stage;
mod things;
pub mod view;
pub mod window;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use rune::{TextEdit, Tx};
use rune_json::{Value, json};

use crate::agents::{Level, Spot};
use crate::app::App;
use crate::apps::canvas::Thing;
use crate::apps::{Id, Page};
use crate::doc::{Data, Kind};
use crate::library::Undo;
use crate::pieces::{self, Piece};
use crate::store::Write;
use crate::sync::book::Own;
use crate::{pictures, spaces, when};
use about::{About, Want};

/// How to make one, for people and for the AI they use.
pub const GUIDE: &str = include_str!("../../kit/GUIDE.md");

/// What a block of a plugin is called in Markdown, before the id of the plugin.
pub const FENCE: &str = "plugin";
/// Agents have ids too, and these are never one of them.
const WHO: &str = "plug:";
/// All that one plugin can keep, and how many things.
pub const ROOM: usize = 2 << 20;
pub const THINGS: usize = 20_000;
const MOST: usize = 60;

/// Ours, which are in Sandstone itself.
pub static OURS: [&[u8]; 4] = [include_bytes!("../../assets/plugins/habits.wasm"), include_bytes!("../../assets/plugins/focus.wasm"), include_bytes!("../../assets/plugins/writing.wasm"), include_bytes!("../../assets/plugins/rates.wasm")];

/// Apps of Sandstone that are made with the kit. They have their place among the apps and what they need, and nobody has to add
/// or allow them.
static APPS: [(Id, &[u8]); 6] = [(Id::Canvas, include_bytes!("../../assets/plugins/canvas.wasm")), (Id::Kanban, include_bytes!("../../assets/plugins/kanban.wasm")),
    (Id::Tasks, include_bytes!("../../assets/plugins/tasks.wasm")), (Id::Calendar, include_bytes!("../../assets/plugins/calendar.wasm")),
    (Id::Table, include_bytes!("../../assets/plugins/table.wasm")), (Id::People, include_bytes!("../../assets/plugins/people.wasm"))];

fn app_list() -> &'static [(Id, &'static [u8], About)] {
    static ALL: std::sync::OnceLock<Vec<(Id, &'static [u8], About)>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| APPS.iter().filter_map(|(id, f)| Some((*id, *f, cell::about(f).ok()?))).collect())
}

/// The plugin that an app is.
pub fn of_app(id: Id) -> Option<&'static str> {
    app_list().iter().find(|a| a.0 == id).map(|a| a.2.id.as_str())
}

/// The app that a plugin is.
pub fn app_of(id: &str) -> Option<Id> {
    app_list().iter().find(|a| a.2.id == id).map(|a| a.0)
}

/// Who stands behind a plugin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    Us,
    /// Somebody else made it, and we looked at it.
    Checked,
    /// Nobody but its maker knows what is in it.
    Nobody,
}

/// What a plugin keeps, for the plugin's thread and for the window.
#[derive(Default)]
pub struct Kept {
    pub all: BTreeMap<String, Own>,
    pub size: usize,
}

impl Kept {
    pub fn put(&mut self, o: Own) {
        self.lose(&o.key.clone());
        self.size += o.key.len() + o.value.len();
        self.all.insert(o.key.clone(), o);
    }

    pub fn lose(&mut self, key: &str) -> Option<Own> {
        let o = self.all.remove(key)?;
        self.size -= o.key.len() + o.value.len();
        Some(o)
    }
}

pub type SharedKept = Arc<Mutex<Kept>>;

/// Where it is drawn: on its page, or in a block of a note.
pub type At = Option<u64>;

/// Everything about a place that a drawing depends on.
#[derive(Clone, Debug, PartialEq)]
struct Place {
    width: f32,
    /// What can be seen from top to bottom. In a note a block is as tall as it is.
    height: f32,
    phone: bool,
    text: String,
    reads: bool,
    day: i32,
    /// The one it is about, for a plugin whose page is of a folder.
    folder: Option<u64>,
}

pub struct Drawn {
    pub piece: Arc<Piece>,
    /// The room it was made for.
    pub width: f32,
    pub cut: bool,
}

/// What somebody moved by hand. It is drawn there at once, before the plugin heard of it.
#[derive(Clone)]
enum Moved {
    Card { at: At, what: String, lane: usize, before: Option<String> },
    Day { what: pieces::Mark, was: i32, now: i32 },
    New { what: pieces::Mark, day: i32 },
    Own { at: At, what: String, day: i32 },
}

impl Moved {
    fn draw(&self, at: At, d: &mut Drawn) {
        use pieces::{Is, Mark};
        fn has(p: &Piece, what: (i32, Mark)) -> bool {
            matches!(&p.is, Is::Dates(all) if all.contains(&what)) || p.kids.iter().any(|k| has(k, what))
        }
        fn redate(p: &mut Piece, what: (i32, Mark), now: i32) {
            if let Is::Dates(all) = &mut p.is && all.contains(&what) {
                for x in Arc::make_mut(all).iter_mut().filter(|x| **x == what) { x.0 = now }
            }
            p.kids.iter_mut().for_each(|k| redate(k, what, now));
        }
        fn add(p: &mut Piece, new: (i32, Mark)) -> bool {
            if let Is::Dates(all) = &mut p.is && all.first().is_some_and(|a| a.0 <= new.0) && all.last().is_some_and(|b| new.0 <= b.0) {
                Arc::make_mut(all).push(new);
                return true;
            }
            p.kids.iter_mut().any(|k| add(k, new))
        }
        fn own(p: &mut Piece, what: &str, day: i32) {
            if let Is::Dates(all) = &mut p.is && let Some(i) = p.kids.iter().position(|k| k.drag == what) {
                for x in Arc::make_mut(all).iter_mut().filter(|x| x.1 == Mark::Own(i)) { x.0 = day }
            }
            p.kids.iter_mut().for_each(|k| own(k, what, day));
        }
        match self {
            Moved::Card { at: a, what, lane, before } => if *a == at { card(Arc::make_mut(&mut d.piece), what, *lane, before.as_deref()) },
            Moved::Day { what, was, now } => if has(&d.piece, (*was, *what)) { redate(Arc::make_mut(&mut d.piece), (*was, *what), *now) },
            Moved::New { what, day } => if !has(&d.piece, (*day, *what)) { add(Arc::make_mut(&mut d.piece), (*day, *what)); },
            Moved::Own { at: a, what, day } => if *a == at { own(Arc::make_mut(&mut d.piece), what, *day) },
        }
    }
}

/// Puts a card into another column of the board in this, or elsewhere in its own.
fn card(p: &mut Piece, what: &str, lane: usize, before: Option<&str>) {
    use pieces::{Is, Slot};
    fn find(p: &mut Piece) -> Option<&mut Piece> {
        if matches!(p.is, Is::Board { .. }) { Some(p) } else { p.kids.iter_mut().find_map(find) }
    }
    let Some(b) = find(p) else { return };
    let mut all: Vec<&mut Piece> = b.kids.iter_mut().filter(|k| matches!(k.is, Is::Lane { .. })).collect();
    let is = |l: &Piece, c: &Slot, what: &str| match c { Slot::Note(n) => format!("{n:x}") == what, Slot::Own(i) => l.kids.get(*i).is_some_and(|k| k.drag == what) };
    let Some((from, i)) = all.iter().enumerate().find_map(|(n, l)| if let Is::Lane { cards, .. } = &l.is { Some((n, cards.iter().position(|c| is(l, c, what))?)) } else { None }) else { return };
    if lane >= all.len() { return }
    let l = &mut *all[from];
    let Is::Lane { cards, .. } = &mut l.is else { return };
    let mut card = cards.remove(i);
    if let Slot::Own(n) = card && from != lane {
        // Another column has its own things.
        let own = l.kids[n].clone();
        all[lane].kids.push(own);
        card = Slot::Own(all[lane].kids.len() - 1);
    }
    let l = &mut *all[lane];
    let to = if let (Is::Lane { cards, .. }, Some(b)) = (&l.is, before) { cards.iter().position(|c| is(l, c, b)) } else { None };
    if let Is::Lane { cards, .. } = &mut l.is { let to = to.unwrap_or(cards.len()); cards.insert(to, card) }
}

enum Job {
    /// Something happened. Then it is drawn again in these places.
    Tell(Value, Vec<(At, Value)>),
}

pub enum News {
    Drawn { id: String, run: u64, at: At, piece: Piece, cut: bool, width: f32 },
    /// One job is done.
    Done { id: String, run: u64 },
    Stopped { id: String, run: u64, why: String },
    Keep(Own),
    Unkeep(u64),
    Again { id: String, run: u64, seconds: f64 },
    /// The list of plugins came.
    List(Result<list::List, String>),
    File(Result<(Vec<u8>, list::Line), String>),
}

/// One that is running.
struct Run {
    n: u64,
    jobs: Sender<Job>,
    ended: Arc<AtomicBool>,
    /// Until then it may do what only somebody who pressed something can want.
    pressed: Arc<AtomicU64>,
    waits: usize,
    since: f64,
    again: Option<f64>,
}

impl Drop for Run {
    fn drop(&mut self) {
        self.ended.store(true, Ordering::Relaxed);
    }
}

pub struct Plug {
    pub about: About,
    pub from: From,
    pub allowed: Vec<Want>,
    /// Where it may use notes.
    pub spots: Vec<Spot>,
    pub file: Arc<[u8]>,
    /// The file it is made again from while somebody works on it, and when that was last written.
    pub makes: Option<(PathBuf, Option<SystemTime>)>,
    /// Why it isn't running any more.
    pub stop: Option<String>,
    run: Option<Run>,
    drawn: HashMap<At, Drawn>,
    /// What was moved by hand, and how many jobs it had to do before that. What it draws in those doesn't know of it yet.
    moved: Vec<(usize, Moved)>,
    asked: HashMap<At, Place>,
    pub fields: HashMap<(At, String), TextEdit>,
    /// Where people look on its stages, and what they have in their hand.
    pub stages: HashMap<(At, String), stage::Stage>,
    /// The notes it shows as rows, in their order.
    pub rows: HashMap<At, crate::apps::table::Sorted>,
    /// The people it shows.
    pub met: HashMap<At, crate::apps::people::Found>,
    /// What a plugin wrote in fields that aren't drawn yet.
    pub sets: HashMap<String, String>,
    /// What it last heard is in the fields it listens to.
    wrote: HashMap<(At, String), String>,
    /// The notes it may read, as they were when it was last looked whether it has to hear of them, and after how many changes
    /// that was.
    knows: (u64, u64),
    /// After how many changes it asked for something the last time. If that was later, it can know more than that, such as
    /// a note that is gone again since.
    read: u64,
    /// The folder that its page is about, for one of somebody else.
    pub folder: Option<u64>,
    /// A menu of its own that it wants to open.
    opens: Option<String>,
    /// The pictures it was given, by their files: those on canvases it read, and those that somebody put on its stage. It can
    /// show no others.
    pub given: std::collections::HashSet<u64>,
    /// It asked for tasks, so it hears at once when one changes.
    pub tasks: bool,
    /// The same for what is on in calendars from elsewhere.
    pub events: bool,
}

impl Plug {
    fn new(about: About, from: From, allowed: Vec<Want>, spots: Vec<Spot>, file: Arc<[u8]>, makes: Option<(PathBuf, Option<SystemTime>)>) -> Plug {
        Plug { about, from, allowed, spots, file, makes, stop: None, run: None, drawn: HashMap::new(), moved: Vec::new(), asked: HashMap::new(), fields: HashMap::new(), stages: HashMap::new(), rows: HashMap::new(), met: HashMap::new(), sets: HashMap::new(), wrote: HashMap::new(), folder: None, opens: None, given: std::collections::HashSet::new(), tasks: false, events: false, knows: (0, 0), read: 0 }
    }

    fn by_hand(&mut self, m: Moved) {
        for (at, d) in &mut self.drawn { m.draw(*at, d) }
        if let Some(n) = self.run.as_ref().map(|r| r.waits).filter(|n| *n > 0) { self.moved.push((n, m)) }
    }

    pub fn num(&self) -> u64 {
        num(&self.about.id)
    }

    /// One of our own apps, which nobody added.
    pub fn app(&self) -> Option<Id> {
        app_of(&self.about.id)
    }

    /// Where its page is.
    pub fn page(&self) -> Page {
        self.app().map_or(Page::Plug(self.num()), Page::One)
    }

    pub fn may(&self, w: &Want) -> bool {
        self.allowed.iter().any(|a| w.within(a))
    }

    /// What it wants and nobody allowed yet, or somebody said no to.
    pub fn lacks(&self) -> impl Iterator<Item = &Want> {
        self.about.wants.iter().map(|w| &w.0).filter(|w| !self.may(w))
    }

    pub fn drawn(&self, at: At) -> Option<&Drawn> {
        self.drawn.get(&at)
    }

    /// The first of these in what it drew.
    fn first(&self, at: At, is: fn(&pieces::Is) -> bool) -> Option<&Piece> {
        fn find(p: &Piece, is: fn(&pieces::Is) -> bool) -> Option<&Piece> {
            if is(&p.is) { Some(p) } else { p.kids.iter().find_map(|k| find(k, is)) }
        }
        find(&self.drawn.get(&at)?.piece, is)
    }

    /// The board in what it drew. There is one in each place at most.
    pub fn board(&self, at: At) -> Option<&Piece> {
        self.first(at, |i| matches!(i, pieces::Is::Board { .. }))
    }

    /// The month, of which there is one as well.
    pub fn month(&self, at: At) -> Option<&Piece> {
        self.first(at, |i| matches!(i, pieces::Is::Month { .. }))
    }

    /// Notes as rows, once too.
    pub fn notes(&self, at: At) -> Option<&Piece> {
        self.first(at, |i| matches!(i, pieces::Is::Notes { .. }))
    }

    /// And people.
    pub fn people(&self, at: At) -> Option<&Piece> {
        self.first(at, |i| matches!(i, pieces::Is::People { .. }))
    }

    /// Somebody pressed something in it a moment ago.
    fn just_pressed(&self) -> bool {
        self.run.as_ref().is_some_and(|r| r.pressed.load(Ordering::Relaxed) >= when::now() as u64)
    }

    fn state(&self) -> String {
        let words = |all: Vec<String>| Value::from(all.into_iter().map(Value::from).collect::<Vec<_>>());
        rune_json::to_string(&json!({
            "checked": self.from == From::Checked, "allowed": words(self.allowed.iter().map(Want::write).collect()), "spots": words(self.spots.iter().map(|x| x.write()).collect()),
            "folder": self.folder.map_or(Value::Null, |f| Value::from(format!("{f:x}"))),
            "makes": self.makes.as_ref().map_or(Value::Null, |m| Value::from(m.0.to_string_lossy().into_owned()))
        })).unwrap_or_default()
    }

    fn end(&mut self) {
        self.run = None;
        self.drawn.clear();
        self.rows.clear();
        self.met.clear();
        self.asked.clear();
        self.wrote.clear();
    }
}

/// A number for a plugin, always the same.
pub fn num(id: &str) -> u64 {
    id.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
}

pub struct Plugs {
    pub all: Vec<Plug>,
    pub kept: HashMap<String, SharedKept>,
    news: (Sender<News>, Receiver<News>),
    runs: u64,
    /// When it was looked at them last.
    clock: f64,
    /// The time of the last look at files that somebody works on.
    looked: f64,
    pub list: list::Known,
    /// Services on this computer are asked, and no others. Only for tests.
    pub near: bool,
    /// What they answer is heard once this is off again. Only for tests of what is there before that.
    pub holds: bool,
    pub reminders: Vec<(String, Reminder)>,
    /// They have to be worked out again, once for however many came.
    reminds: bool,
    /// Where links may lead without a word, by the dashboard or plugin they are in.
    pub leaves: HashSet<(String, String)>,
    /// Where something dragged would go, by the key of that.
    pub over: Option<String>,
    /// The last line in the list of what was done, when it is about a canvas: which line, whose, which canvas, when, and
    /// what was there before and after. More of the same by hand goes in the same line.
    pub(crate) line: Option<(u64, String, u64, i64, Vec<Thing>, Vec<Thing>)>,
    /// Notes changed since the plugins heard of it.
    stale: bool,
    /// How often they changed.
    changes: u64,
    told: f64,
    /// A file that somebody named in a terminal, to be offered.
    pub opens: Option<PathBuf>,
}

/// One that a plugin asked for: its own name for it, when, and the words.
#[derive(Clone, Debug, PartialEq)]
pub struct Reminder {
    pub day: i32,
    pub minute: u16,
    pub words: String,
}

/// Reminders are kept like everything else, so that every device says them.
pub const REMINDS: &str = "remind/";
/// So many of one plugin.
pub const REMINDERS: usize = 200;

impl Plugs {
    /// Notes changed, so whoever shows them hears of it soon.
    pub fn changed(&mut self) { (self.stale, self.changes) = (true, self.changes + 1) }

    /// This one asks the app for something, so it knows how things are now.
    fn reads(&mut self, id: &str) {
        let now = self.changes;
        if let Some(p) = self.of(id) { p.read = now }
    }

    pub fn new(files: Vec<(String, String, Vec<u8>)>, own: Vec<Own>, list: Option<String>) -> Plugs {
        let mut kept: HashMap<String, SharedKept> = HashMap::new();
        for o in own { kept.entry(o.plugin.clone()).or_default().lock().unwrap().put(o) }
        let apps = app_list().iter().map(|(_, f, a)| Plug::new(a.clone(), From::Us, a.wants.iter().map(|w| w.0.clone()).collect(), Vec::new(), Arc::from(*f), None));
        let all = files.into_iter().filter(|f| app_of(&f.0).is_none()).filter_map(|(id, state, file)| read(&id, &state, file)).chain(apps).collect();
        Plugs { clock: 0.0, all, kept, news: channel(), runs: 0, looked: 0.0, list: list::Known::read(list), near: false, holds: false, reminders: Vec::new(), reminds: false, leaves: HashSet::new(), over: None, stale: false, changes: 0, told: 0.0, opens: None, line: None }
    }

    /// Those that somebody added.
    pub fn added(&self) -> impl Iterator<Item = &Plug> {
        self.all.iter().filter(|p| p.app().is_none())
    }

    pub fn get(&self, id: &str) -> Option<&Plug> {
        self.all.iter().find(|p| p.about.id == id)
    }

    pub fn by(&self, n: u64) -> Option<&Plug> {
        self.all.iter().find(|p| p.num() == n)
    }

    pub(crate) fn of(&mut self, id: &str) -> Option<&mut Plug> {
        self.all.iter_mut().find(|p| p.about.id == id)
    }

    /// One of them is at work on something that is shown.
    pub fn busy(&self) -> bool {
        self.all.iter().any(|p| p.run.as_ref().is_some_and(|r| r.waits > 0))
    }

    /// A card on a board of this plugin was let go somewhere else. It is drawn there until the plugin says where it stays.
    pub fn moved(&mut self, id: &str, at: At, what: &str, lane: usize, before: Option<&str>) {
        if let Some(p) = self.of(id) { p.by_hand(Moved::Card { at, what: what.to_owned(), lane, before: before.map(str::to_owned) }) }
    }

    /// Something has another day. Where it is on the old one it is drawn on the new one, until the plugin says what is where.
    pub fn redated(&mut self, what: pieces::Mark, was: Option<i32>, now: Option<i32>) {
        let (Some(was), Some(now)) = (was, now) else { return };
        if was == now { return }
        for p in &mut self.all { p.by_hand(Moved::Day { what, was, now }) }
    }

    /// Something new has this day. It is drawn where that day is, until the plugin says so too.
    pub fn put_date(&mut self, what: pieces::Mark, day: i32) {
        for p in self.all.iter_mut().filter(|p| p.app() == Some(crate::apps::Id::Calendar)) { p.by_hand(Moved::New { what, day }) }
    }

    /// Something of its own was let go on a day, and lies there until the plugin draws it.
    pub fn put_on(&mut self, id: &str, at: At, what: &str, day: i32) {
        if let Some(p) = self.of(id) { p.by_hand(Moved::Own { at, what: what.to_owned(), day }) }
    }

    pub fn kept(&mut self, id: &str) -> SharedKept {
        self.kept.entry(id.to_owned()).or_default().clone()
    }
}

/// Ours with this id.
pub fn ours(id: &str) -> Option<(&'static [u8], About)> {
    our_list().iter().find(|x| x.1.id == id).cloned()
}

pub fn our_list() -> &'static [(&'static [u8], About)] {
    static ALL: std::sync::OnceLock<Vec<(&'static [u8], About)>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| OURS.iter().filter_map(|f| Some((*f, cell::about(f).ok()?))).collect())
}

/// As it was kept on this device.
fn read(id: &str, state: &str, file: Vec<u8>) -> Option<Plug> {
    let v = rune_json::parse_owned(state).unwrap_or(Value::Null);
    let words = |k: &str| v.get(k).and_then(|a| a.as_array()).unwrap_or_default().iter().filter_map(|x| x.as_str().map(str::to_owned)).collect::<Vec<_>>();
    // Ours comes with Sandstone, and so does its newest version.
    let mine = ours(id);
    let (file, about, from) = match mine {
        Some((f, a)) => (Arc::from(f), a, From::Us),
        None => {
            let a = cell::about(&file).ok().filter(|a| a.id == id)?;
            (Arc::from(file), a, if v.get("checked").and_then(|c| c.as_bool()) == Some(true) { From::Checked } else { From::Nobody })
        }
    };
    let allowed = words("allowed").iter().filter_map(|w| Want::read(w)).collect();
    let makes = v.get("makes").and_then(|m| m.as_str()).map(|p| { let p = PathBuf::from(p); let at = wrote(&p); (p, at) });
    let folder = v.get("folder").and_then(|f| u64::from_str_radix(f.as_str()?, 16).ok());
    Some(Plug { folder, ..Plug::new(about, from, allowed, words("spots").iter().filter_map(|w| Spot::read(w)).collect(), file, makes) })
}

fn wrote(p: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

// Blocks.

/// A block keeps the plugin's id in its first line, and what the plugin wrote there after it.
pub fn split(text: &str) -> (&str, &str) {
    text.split_once('\n').unwrap_or((text, ""))
}

/// The block for a fence that begins with `plugin`.
pub fn fenced(of: &str, words: &str) -> Option<Data> {
    let id = of.trim().strip_prefix(FENCE)?.strip_prefix(' ')?.trim();
    about::is_id(id).then(|| Data::new(Kind::Plug, if words.is_empty() { id.to_owned() } else { format!("{id}\n{words}") }))
}

pub fn title(s: Option<&App>, text: &str) -> String {
    let id = split(text).0;
    s.and_then(|s| s.plugs.get(id)).map(|p| p.about.name.clone()).or_else(|| ours(id).map(|o| o.1.name)).unwrap_or_else(|| "Plugin".into())
}

// Adding and removing.

/// Why a file can't be added, or what it is.
pub fn look(s: &App, file: &[u8]) -> Result<About, String> {
    let a = cell::about(file)?;
    if app_of(&a.id).is_some() { return Err(format!("{} is a part of Sandstone already.", a.name)) }
    if a.id.ends_with(".sandstone") && ours(&a.id).is_none_or(|o| o.0 != file) { return Err("It says it is ours, and it isn\u{2019}t. Don\u{2019}t use this file.".into()) }
    if ours(&a.id).is_none() {
        if about::looks_like_us(&a.by) { return Err("It says it is by Sandstone, and it isn\u{2019}t. Whoever makes it has to put their own name there.".into()) }
        if [&a.name, &a.block].into_iter().chain(a.commands.iter().map(|c| &c.1)).any(|n| about::looks_like_us(n)) { return Err("It uses the name Sandstone as if it were ours. It needs a name of its own.".into()) }
    }
    if s.plugs.get(&a.id).is_none() && s.plugs.added().count() >= MOST { return Err(format!("There can be {MOST} plugins. Remove one first.")) }
    Ok(a)
}

/// Puts it in, or in the place of the one that was there.
pub fn add(s: &mut App, about: About, file: Arc<[u8]>, from: From, allowed: Vec<Want>, spots: Vec<Spot>, makes: Option<PathBuf>) {
    let id = about.id.clone();
    let makes = makes.map(|p| { let at = wrote(&p); (p, at) });
    s.agents.plugs.insert(who(&id), about.name.clone());
    let p = Plug::new(about, from, allowed, spots, file.clone(), makes);
    s.saver.write(Write::Plugin(id.clone(), p.state(), Some(file)));
    match s.plugs.all.iter_mut().find(|x| x.about.id == id) {
        Some(x) => *x = p,
        None => s.plugs.all.push(p),
    }
    remind_again(s);
}

/// Something about it was chosen. It begins again, because it may have been told no before.
pub fn change(s: &mut App, id: &str, f: impl FnOnce(&mut Plug)) {
    let Some(p) = s.plugs.of(id) else { return };
    f(p);
    p.end();
    p.stop = None;
    let state = p.state();
    s.saver.write(Write::Plugin(id.into(), state, None));
    remind_again(s);
}

pub fn remove(s: &mut App, id: &str, tx: &mut Tx) {
    let Some(i) = s.plugs.all.iter().position(|p| p.about.id == id) else { return };
    let mut p = s.plugs.all.remove(i);
    p.end();
    s.saver.write(Write::DropPlugin(id.into()));
    if s.apps.page == Page::Plug(p.num()) { s.visit(Page::Apps, tx) }
    let keeps = s.plugs.kept.get(id).is_some_and(|k| !k.lock().unwrap().all.is_empty());
    let words = format!("{} removed.{}", p.about.name, if keeps { " What it saved is still there if you add it again" } else { " Your notes are unchanged" });
    remind_again(s);
    s.say_for(words, Some(Undo::Plug(Box::new((i, p)))), 8.0, tx);
}

pub fn put_back(s: &mut App, i: usize, p: Plug) {
    s.saver.write(Write::Plugin(p.about.id.clone(), p.state(), Some(p.file.clone())));
    s.plugs.all.insert(i.min(s.plugs.all.len()), p);
    remind_again(s);
}

/// Everything it saved goes, on every device.
pub fn forget(s: &mut App, id: &str, tx: &mut Tx) {
    let all: Vec<Own> = std::mem::take(&mut *s.plugs.kept(id).lock().unwrap()).all.into_values().collect();
    for o in &all { s.saver.write(Write::DropOwn(o.id)) }
    let name = s.plugs.get(id).map_or_else(|| "The plugin".to_owned(), |p| p.about.name.clone());
    if let Some(p) = s.plugs.of(id) { p.end() }
    remind_again(s);
    s.say_for(format!("What {name} saved is deleted"), Some(Undo::Own(all)), 12.0, tx);
}

pub fn remember(s: &mut App, all: Vec<Own>) {
    for o in all {
        // Under another number: the server has already heard that this one is gone.
        let o = Own { id: crate::doc::new_id(), ..o };
        s.saver.write(Write::Own(o.clone()));
        let kept = s.plugs.kept(&o.plugin);
        kept.lock().unwrap().put(o);
    }
    let ids: Vec<String> = s.plugs.all.iter().map(|p| p.about.id.clone()).collect();
    for id in ids { changed(s, &id) }
    remind_again(s);
}

// What it may do.

impl App {
    /// What a plugin may do in a folder. `None` for somebody who isn't one.
    pub(crate) fn plug_level(&self, who: &str, space: spaces::Id, folder: Option<u64>) -> Option<Level> {
        let p = self.plugs.get(who.strip_prefix(WHO)?);
        let Some(p) = p else { return Some(Level::Off) };
        let there = p.app().is_some() || p.spots.iter().any(|x| match x { Spot::Space(x) => *x == space, Spot::Folder(f) => folder.is_some_and(|at| self.path(at).contains(f)) });
        let own = if !there { Level::Off } else if p.may(&Want::Notes { change: true }) { Level::Change } else if p.may(&Want::Notes { change: false }) { Level::Read } else { Level::Off };
        Some(own.max(if p.may(&Want::Every) { Level::Read } else { Level::Off }).min(if self.may_add(space, folder) { Level::Change } else { Level::Read }))
    }
}

impl App {
    /// What a plugin may do with the people of a space. That is allowed by itself, because it is about others.
    pub(crate) fn plug_people(&self, id: &str, space: spaces::Id) -> Level {
        let Some(p) = self.plugs.get(id).filter(|p| p.app().is_some() || p.spots.contains(&Spot::Space(space))) else { return Level::Off };
        if p.may(&Want::People { change: true }) { Level::Change } else if p.may(&Want::People { change: false }) { Level::Read } else { Level::Off }
    }

    /// What an agent or a plugin may do with this note. The page of a person takes a second yes from a plugin: that it may see people.
    /// Our own apps have the notes that the person who uses them has.
    pub(crate) fn note_level(&self, who: &str, h: &crate::store::Head) -> Level {
        let l = self.level(who, h.space, h.folder);
        match who.strip_prefix(WHO) {
            Some(id) if h.card.is_some() && app_of(id).is_none() => l.min(self.plug_people(id, h.space)),
            _ => l,
        }
    }
}

impl App {
    /// What a plugin may do with the canvases of a space, which is something else than its notes.
    pub(crate) fn plug_canvases(&self, id: &str, space: spaces::Id) -> Level {
        let Some(p) = self.plugs.get(id).filter(|p| p.app().is_some() || p.spots.contains(&Spot::Space(space))) else { return Level::Off };
        let own = if p.may(&Want::Canvases { change: true }) { Level::Change } else if p.may(&Want::Canvases { change: false }) { Level::Read } else { Level::Off };
        own.min(if self.may_add(space, None) { Level::Change } else { Level::Read })
    }

    /// The same for one that is there. Somebody may draw in a folder of a space where they can only read.
    pub(crate) fn plug_canvas(&self, id: &str, c: &crate::apps::canvas::Canvas) -> Level {
        let level = self.plug_canvases(id, c.space);
        if level == Level::Off || c.folder.is_none() { return level }
        let own = self.plugs.get(id).is_some_and(|p| p.may(&Want::Canvases { change: true }));
        if own && self.may_draw(c.id) { Level::Change } else { Level::Read }
    }
}

impl App {
    /// The folder that the page of a plugin is about. None is all of them.
    pub(crate) fn plug_folder(&self, p: &Plug) -> Option<u64> {
        if !p.about.folders { return None }
        let Some(f) = p.app().map_or(p.folder, |a| self.app_folder(a)) else { return None };
        self.folder(f).filter(|f| p.app().is_some() || self.level(&who(&p.about.id), f.space, Some(f.id)) >= Level::Read).map(|f| f.id)
    }

    pub(crate) fn show_plug_folder(&mut self, id: &str, folder: Option<u64>, tx: &mut Tx) {
        if let Some(a) = app_of(id) { return self.show_folder(a, folder) }
        let may = folder.and_then(|f| self.folder(f)).is_none_or(|f| self.level(&who(id), f.space, Some(f.id)) >= Level::Read);
        let Some(p) = self.plugs.of(id) else { return };
        if !may { let words = format!("{} may not read that folder. You can change that under What it may do", p.about.name); return self.say(words, None, tx) }
        p.folder = folder;
        let state = p.state();
        self.saver.write(Write::Plugin(id.into(), state, None));
    }

    /// The plugin whose page is open, which may be one of our apps.
    pub(crate) fn plug_page(&self) -> Option<u64> {
        match self.apps.page { Page::Plug(n) => Some(n), Page::One(id) => of_app(id).map(num), _ => None }
    }

    /// The page of a plugin that shows a canvas, when that is on the screen and the plugin may see the canvas.
    pub(crate) fn stage(&self) -> Option<(&Plug, &str, &stage::Stage)> {
        let p = self.plugs.by(self.plug_page()?).filter(|_| !self.notes_page())?;
        p.stages.iter().filter(|x| x.0.0.is_none()).find(|x| x.1.canvas.is_some_and(|c| self.apps.canvas.all.iter().any(|k| k.id == c && self.plug_canvas(&p.about.id, k) >= Level::Read))).map(|x| (p, x.0.1.as_str(), x.1))
    }

    /// The canvas that is on the screen, for tests.
    #[doc(hidden)]
    pub fn stage_of_test(&self) -> Option<stage::Looks> {
        self.stage().map(|x| x.2.looks())
    }

    pub(crate) fn stage_mut(&mut self) -> Option<&mut stage::Stage> {
        let (id, key) = self.stage().map(|(p, k, _)| (p.about.id.clone(), k.to_owned()))?;
        self.plugs.of(&id)?.stages.get_mut(&(None, key))
    }

    /// The same, when no note is over it.
    pub(crate) fn canvas_here(&self) -> Option<(u64, spaces::Id)> {
        self.drawing().filter(|_| self.peek.is_none())
    }

    /// The canvas that is on the screen.
    pub(crate) fn drawing(&self) -> Option<(u64, spaces::Id)> {
        let id = self.stage()?.2.canvas?;
        self.apps.canvas.all.iter().find(|c| c.id == id).map(|c| (c.id, c.space))
    }
}

/// What agents and plugins are told apart by.
pub fn who(id: &str) -> String {
    format!("{WHO}{id}")
}

pub fn is(who: &str) -> bool {
    who.starts_with(WHO)
}

// Running.

/// Every place on the screen where one is drawn.
fn shown(s: &App) -> Vec<(String, At, Place)> {
    let mut out = Vec::new();
    let (phone, day) = (s.phone.get(), s.wall().day());
    if let Some(p) = s.plug_page().and_then(|n| s.plugs.by(n)) {
        out.push((p.about.id.clone(), None, Place { width: view::page_width(s.pane.get(), phone), height: view::page_height(s), phone, text: String::new(), reads: false, day, folder: s.plug_folder(p) }));
    }
    if let Some(_) = s.open.as_ref().filter(|h| s.in_notes() && !s.aside() && h.trashed.is_none()) {
        let width = (pictures::column(s, s.note_theme()) - 2.0).round();
        for b in s.doc.blocks().iter().filter(|b| b.kind == Kind::Plug) {
            let (id, text) = split(&b.edit.text);
            if s.plugs.get(id).is_some_and(|p| !p.about.block.is_empty()) { out.push((id.into(), Some(b.id), Place { width, height: 0.0, phone, text: text.into(), reads: s.reads(), day, folder: None })) }
        }
    }
    out
}

/// `2026-12-28`
pub fn date(day: i64) -> String {
    let (y, m, d) = when::date(day);
    format!("{y:04}-{m:02}-{d:02}")
}

fn now(s: &App) -> Value {
    let w = s.wall();
    json!({ "day": date(i64::from(w.day())), "time": format!("{:02}:{:02}", w.minute() / 60, w.minute() % 60), "seconds": w.at })
}

fn message(s: &App, p: &Plug, at: At, place: &Place, is: &str) -> Value {
    let fields = Value::Object(p.fields.iter().filter(|f| f.0.0 == at).map(|(k, e)| (k.1.clone(), Value::from(e.text.to_string()))).collect());
    json!({
        "is": is, "now": now(s), "fields": fields,
        "place": json!({ "block": at.map_or(Value::Null, |b| Value::from(format!("{b:x}"))), "width": place.width, "height": place.height, "phone": place.phone, "text": place.text.as_str(), "reads": place.reads, "folder": place.folder.map_or(Value::Null, |f| Value::from(format!("{f:x}"))) })
    })
}

/// Starts it when it isn't running, and gives it something to do.
fn give(s: &mut App, id: &str, job: Job, clock: f64) {
    let clock = clock.max(s.plugs.clock);
    let door = s.agents.door.clone();
    let (tell, wake, near) = (s.plugs.news.0.clone(), s.saver.waker(), s.plugs.near);
    let kept = s.plugs.kept(id);
    if s.plugs.get(id).is_some_and(|p| p.run.is_none() && p.stop.is_none()) {
        // One that turned out to be bad stays off, whatever is pressed.
        let bad = s.plugs.get(id).and_then(|p| s.plugs.list.why_bad(&p.about)).map(|w| format!("{} {w}", list::OFF));
        let knows = (notes_mark(s, id).0, s.plugs.changes);
        if let Some(p) = s.plugs.of(id) { (p.stop, p.knows) = (bad, knows) }
    }
    s.plugs.runs += 1;
    let n = s.plugs.runs;
    let Some(p) = s.plugs.of(id).filter(|p| p.stop.is_none()) else { return };
    if p.run.is_none() {
        let (jobs, work) = channel::<Job>();
        let (ended, pressed) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)));
        let news = {
            let tell = tell.clone();
            move |x| { let _ = tell.send(x); if let Some(w) = &wake { w() } }
        };
        let asks = asks::Asks::new(id.to_owned(), n, p.allowed.clone(), door, kept, pressed.clone(), near, Box::new(news.clone()));
        let (file, id, end) = (p.file.clone(), id.to_owned(), ended.clone());
        let made = std::thread::Builder::new().name("plugin".into()).spawn(move || {
            let (draws, spent) = (asks.draws.clone(), asks.spent.clone());
            let mut asks = asks;
            let mut new = true;
            // What it drew in each place, so that it only has to say what is new.
            let mut known: HashMap<At, pieces::read::Known> = HashMap::new();
            let mut c = match cell::Cell::new(&file, Box::new(move |m| asks.answer(m)), end.clone()) {
                Ok(c) => c,
                Err(why) => return news(News::Stopped { id, run: n, why }),
            };
            while let Ok(Job::Tell(m, places)) = work.recv() {
                let drawing = m.get("is").and_then(|x| x.as_str()) == Some("draw");
                // Its first word is never one to draw, because it reads what it needs then.
                if std::mem::take(&mut new) && drawing && let Some(m) = places.first().and_then(|x| opens(&x.1)) && let Err(why) = c.tell(&m) { return news(News::Stopped { id, run: n, why }) }
                let all = (!drawing).then_some((None, m)).into_iter().chain(places.into_iter().map(|(at, v)| (Some(at), v)));
                for (at, m) in all {
                    spent.store(0, Ordering::Relaxed);
                    draws.store(at.is_some(), Ordering::Relaxed);
                    let got = c.tell(&m);
                    if end.load(Ordering::Relaxed) { return }
                    match got {
                        Err(why) => return news(News::Stopped { id, run: n, why }),
                        Ok(v) => if let Some(at) = at {
                            let (piece, cut) = match pieces::read::piece_after(&v, known.entry(at).or_default()) {
                                Some(p) => p,
                                // It left out something that isn't known here, so it draws everything.
                                None => match c.tell(&whole(&m)) {
                                    Err(why) => return news(News::Stopped { id, run: n, why }),
                                    Ok(v) => pieces::read::piece_after(&v, known.entry(at).or_default()).unwrap_or_else(|| pieces::read::piece(&v)),
                                },
                            };
                            let width = m.get("place").and_then(|p| p.get("width")).and_then(Value::as_f64).unwrap_or(0.0) as f32;
                            news(News::Drawn { id: id.clone(), run: n, at, piece, cut, width });
                        },
                    }
                }
                news(News::Done { id: id.clone(), run: n });
            }
        });
        if made.is_err() { return p.stop = Some("There isn\u{2019}t enough free memory to run it.".into()) }
        p.moved.clear();
        p.run = Some(Run { n, jobs, ended, pressed, waits: 0, since: clock, again: None });
    }
    if let Some(r) = &mut p.run {
        if r.waits == 0 { r.since = clock }
        r.waits += 1;
        let _ = r.jobs.send(job);
    }
}

/// The message to draw as one that says it was opened.
fn opens(m: &Value) -> Option<Value> {
    Some(Value::Object(m.as_object()?.iter().map(|(k, v)| (k.clone(), if k == "is" { Value::from("open") } else { v.clone() })).collect()))
}

/// The same message, but nothing may be left out of the drawing.
fn whole(m: &Value) -> Value {
    let mut m = m.clone();
    if let Value::Object(o) = &mut m { o.push(("again".to_owned(), Value::from(true))) }
    m
}

/// Something happened that it should hear about, and then it is drawn again.
pub fn tell(s: &mut App, id: &str, at: At, is: &str, more: &[(&str, &str)], clock: f64) {
    tell_all(s, id, at, is, more.iter().map(|(k, v)| ((*k).to_owned(), Value::from(*v))).collect(), clock);
}

/// Things that somebody did by hand, after which it may do what needs a press.
const BY_HAND: [&str; 22] = ["pictures", "again", "pulled", "next", "done", "press", "command", "drop", "moved", "joined", "place", "remove", "chosen", "sized", "drawn", "enter", "copy", "cut", "paste", "double", "undo", "redo"];

pub(crate) fn tell_all(s: &mut App, id: &str, at: At, is: &str, more: Vec<(String, Value)>, clock: f64) {
    // Whoever presses Return right after a letter has written that letter first, also while the plugin is busy.
    if BY_HAND.contains(&is) || is == "closed" {
        for (_, at, key, text) in written(s, |p| p.about.id == id) {
            if let Some(p) = s.plugs.of(id) { p.wrote.insert((at, key.clone()), text); }
            tell(s, id, at, "write", &[("what", &key)], clock);
        }
    }
    let places: Vec<(At, Place)> = shown(s).into_iter().filter(|x| x.0 == id).map(|x| (x.1, x.2)).collect();
    let Some(p) = s.plugs.get(id) else { return };
    let here = places.iter().find(|x| x.0 == at).map(|x| x.1.clone()).unwrap_or(Place { width: 0.0, height: 0.0, phone: s.phone.get(), text: String::new(), reads: true, day: 0, folder: None });
    let mut m = message(s, p, at, &here, is);
    if let Value::Object(o) = &mut m { o.extend(more) }
    let draws = places.iter().map(|(a, x)| (*a, message(s, p, *a, x, "draw"))).collect();
    if let Some(p) = s.plugs.of(id) {
        for (a, x) in places { p.asked.insert(a, x); }
        if let Some(r) = p.run.as_ref().filter(|_| BY_HAND.contains(&is)) { r.pressed.store(when::now() as u64 + 5, Ordering::Relaxed) }
    }
    give(s, id, Job::Tell(m, draws), clock);
    if BY_HAND.contains(&is) && let Some(r) = s.plugs.get(id).and_then(|p| p.run.as_ref()) { r.pressed.store(when::now() as u64 + 5, Ordering::Relaxed) }
}

/// The page of this one shows at once what was just done on it, and doesn't wait for its turn.
pub(crate) fn changed(s: &mut App, id: &str) {
    if s.plugs.get(id).is_some_and(|p| p.run.is_some()) { tell(s, id, None, "changed", &[], 0.0) }
}

/// Every page that is shown asks again, since today is another day.
pub fn new_day(s: &mut App) {
    let ids: HashSet<String> = shown(s).into_iter().map(|x| x.0).collect();
    for id in ids { changed(s, &id) }
}

/// Stops it, and says why.
pub fn end(s: &mut App, id: &str, why: String) {
    if let Some(p) = s.plugs.of(id) {
        p.end();
        p.stop = Some(why);
    }
}

/// Runs it again after it stopped.
pub fn again(s: &mut App, id: &str) {
    if let Some(p) = s.plugs.of(id) {
        p.end();
        p.stop = None;
    }
}

pub fn open(s: &mut App, n: u64, tx: &mut Tx) {
    if let Some(page) = s.plugs.by(n).map(Plug::page) { s.visit(page, tx) }
}

/// Another page is open. When it is one of a plugin that runs already, that hears of it before it draws anything.
pub(crate) fn visited(s: &mut App, tx: &Tx) {
    let Some(id) = s.plug_page().and_then(|n| s.plugs.by(n)).filter(|p| p.run.is_some()).map(|p| p.about.id.clone()) else { return };
    tell(s, &id, None, "open", &[], tx.clock());
}

/// Does this in an app that is made with the kit, when its page is open.
pub fn does(s: &mut App, what: &str, tx: &mut Tx) -> bool {
    let Some(n) = s.plug_page() else { return false };
    command(s, n, what, tx);
    true
}

/// Does one of its commands. The page is opened first, so that somebody sees what it does.
pub fn command(s: &mut App, n: u64, what: &str, tx: &mut Tx) {
    let Some((id, page)) = s.plugs.by(n).map(|p| (p.about.id.clone(), p.about.page.then(|| p.page()))) else { return };
    if let Some(page) = page { s.visit(page, tx) }
    tell(s, &id, None, "command", &[("what", what)], tx.clock());
}

/// The longest that somebody waits without a word about it.
const SLOW: f64 = 0.6;

impl Plug {
    /// It has been busy for so long that somebody wonders.
    pub fn slow(&self, clock: f64) -> bool {
        self.run.as_ref().is_some_and(|r| r.waits > 0 && clock - r.since > SLOW)
    }
}

pub fn poll(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    if s.is_client() { return false }
    s.plugs.clock = clock;
    let mut new = false;
    while !s.plugs.holds && let Ok(n) = s.plugs.news.1.try_recv() {
        new = true;
        heard(s, n, clock, tx);
    }
    if std::mem::take(&mut s.plugs.reminds) { remind_again(s) }
    crate::apps::people::poll(s);
    list::poll(s, clock, tx);
    if s.over.is_none() && let Some(f) = s.plugs.opens.take() { window::from_file(s, &f, true, tx) }
    if s.plugs.all.is_empty() { return new }
    remakes(s, clock, tx);
    if s.plugs.stale {
        if clock >= s.plugs.told + 0.7 {
            (s.plugs.stale, s.plugs.told) = (false, clock);
            notes_changed(s);
        } else { tx.wake_at(s.plugs.told + 0.71) }
    }
    let places = shown(s);
    let here: HashSet<(&str, At)> = places.iter().map(|x| (x.0.as_str(), x.1)).collect();
    let left: Vec<(String, At)> = s.plugs.all.iter().filter(|p| p.run.is_some()).flat_map(|p| p.asked.keys().map(|at| (p.about.id.clone(), *at))).filter(|x| !here.contains(&(x.0.as_str(), x.1))).collect();
    let near = crate::way::near(s);
    for p in &mut s.plugs.all {
        let id = p.about.id.clone();
        p.asked.retain(|at, _| here.contains(&(id.as_str(), *at)));
        // The page that the way back leads to is there at once, as it was, until the plugin has drawn it again.
        p.drawn.retain(|at, _| here.contains(&(id.as_str(), *at)) || at.is_none() && near.contains(&id));
        p.rows.retain(|at, _| here.contains(&(id.as_str(), *at)) || at.is_none() && near.contains(&id));
        p.met.retain(|at, _| here.contains(&(id.as_str(), *at)) || at.is_none() && near.contains(&id));
    }
    for (id, at) in left { tell(s, &id, at, "closed", &[], clock) }
    let mut draws: Vec<(String, Vec<(At, Value)>)> = Vec::new();
    // Those that are about another folder now have to read what is in it first.
    let turned: Vec<String> = places.iter().filter(|(id, at, x)| s.plugs.get(id).and_then(|p| p.asked.get(at)).is_some_and(|was| was.folder != x.folder)).map(|x| x.0.clone()).collect();
    for id in turned { tell(s, &id, None, "changed", &[], clock); new = true; }
    for (id, at, place) in &places {
        let Some(p) = s.plugs.get(id).filter(|p| p.stop.is_none() && p.asked.get(at) != Some(place)) else { continue };
        let m = message(s, p, *at, place, "draw");
        match draws.iter_mut().find(|d| d.0 == *id) { Some(d) => d.1.push((*at, m)), None => draws.push((id.clone(), vec![(*at, m)])) }
        if let Some(p) = s.plugs.of(id) { p.asked.insert(*at, place.clone()); }
    }
    for (id, all) in draws {
        new = true;
        give(s, &id, Job::Tell(json!({ "is": "draw" }), all), clock);
    }
    for (id, at, key, text) in written(s, |p| p.run.as_ref().is_some_and(|r| r.waits == 0)) {
        if let Some(p) = s.plugs.of(&id) { p.wrote.insert((at, key.clone()), text); }
        tell(s, &id, at, "write", &[("what", &key)], clock);
        new = true;
    }
    // Those that wanted to hear again after some time, while they are on the screen.
    let mut due = Vec::new();
    for p in &mut s.plugs.all {
        let Some(r) = &mut p.run else { continue };
        if r.waits > 0 && clock - r.since <= SLOW { tx.wake_at(r.since + SLOW + 0.01) }
        if let Some(at) = r.again {
            if !places.iter().any(|x| x.0 == p.about.id) { continue }
            if clock + 1e-4 >= at { r.again = None; due.push(p.about.id.clone()) } else { tx.wake_at(at) }
        }
    }
    for id in due { tell(s, &id, None, "time", &[], clock) }
    new
}

/// Nobody looks at Sandstone from now on, or it closes. Those that are on the screen keep what they haven't kept yet.
pub fn closes(s: &mut App, clock: f64) {
    for (id, at, _) in shown(s) { if s.plugs.get(&id).is_some_and(|p| p.run.is_some()) { tell(s, &id, at, "closed", &[], clock) } }
}

/// The app is closing: the last letters and what they do are kept, unless a plugin takes too long for that.
pub fn finish(s: &mut App) {
    let clock = s.plugs.clock;
    let end = std::time::Instant::now() + std::time::Duration::from_secs(1);
    let waits = |s: &mut App| loop {
        let mut tx = Tx::default();
        poll(s, clock, &mut tx);
        crate::agents::poll(s, clock, &mut tx);
        if !s.plugs.busy() || std::time::Instant::now() > end { break }
        std::thread::sleep(std::time::Duration::from_millis(1));
    };
    if shown(s).iter().all(|x| s.plugs.get(&x.0).is_none_or(|p| p.run.is_none())) { return }
    waits(s);
    closes(s, clock);
    waits(s);
}

/// Fields that these plugins listen to, with something else in them than they heard. One that is busy hears of it later,
/// and then only what is there by then, unless somebody presses something first.
fn written(s: &App, who: impl Fn(&Plug) -> bool) -> Vec<(String, At, String, String)> {
    fn find(p: &Piece, out: &mut Vec<String>) {
        if p.live && matches!(p.is, pieces::Is::Field { .. }) { out.push(p.key.clone()) }
        p.kids.iter().for_each(|k| find(k, out));
    }
    s.plugs.all.iter().filter(|p| p.run.is_some() && who(p)).flat_map(|p| p.drawn.iter().flat_map(|(at, d)| {
        let mut keys = Vec::new();
        find(&d.piece, &mut keys);
        keys.into_iter().filter_map(|k| {
            let k = (*at, k);
            let text = p.fields.get(&k)?.text.to_string();
            (p.wrote.get(&k) != Some(&text)).then(|| (p.about.id.clone(), k.0, k.1, text))
        }).collect::<Vec<_>>()
    })).collect()
}

fn heard(s: &mut App, n: News, clock: f64, tx: &mut Tx) {
    fn runs<'a>(s: &'a mut App, id: &str, n: u64) -> Option<&'a mut Plug> {
        s.plugs.of(id).filter(|p| p.run.as_ref().is_some_and(|r| r.n == n))
    }
    match n {
        News::Drawn { id, run, at, piece, cut, width } => if let Some(p) = runs(s, &id, run) {
            let mut d = Drawn { piece: Arc::new(piece), width, cut };
            for (_, m) in &p.moved { m.draw(at, &mut d) }
            p.drawn.insert(at, d);
            view::fields(p, at, tx);
            view::stages(p, at);
            p.sets.clear();
            let menu = p.opens.take().filter(|_| p.just_pressed());
            stage::land(s, &id, tx);
            crate::apps::table::drawn(s, &id, at);
            crate::apps::people::drawn(s, &id, at);
            if at.is_none() { crate::way::drawn(s, tx) }
            if let Some(m) = menu { crate::pieces::draw::Ears::opens(&view::Ear::new(id, at, false), s, &m, tx) }
        },
        News::Done { id, run } => if let Some(p) = runs(s, &id, run) && let Some(r) = p.run.as_mut() {
            r.waits = r.waits.saturating_sub(1);
            r.since = clock;
            p.moved.retain_mut(|m| { m.0 -= 1; m.0 > 0 });
            if r.waits == 0 { for g in p.stages.values_mut() { g.answered() } }
        },
        News::Stopped { id, run, why } => if let Some(p) = runs(s, &id, run) {
            p.end();
            p.stop = Some(why);
        },
        News::Again { id, run, seconds } => if let Some(r) = runs(s, &id, run).and_then(|p| p.run.as_mut()) { r.again = Some(clock + seconds.clamp(0.2, 86_400.0)) },
        News::Keep(o) => {
            let reminds = o.key.starts_with(REMINDS);
            s.saver.write(Write::Own(o));
            s.plugs.reminds |= reminds;
        }
        News::Unkeep(id) => {
            s.saver.write(Write::DropOwn(id));
            s.plugs.reminds = true;
        }
        News::List(l) => list::came(s, l, tx),
        News::File(f) => list::file_came(s, f, tx),
    }
}

/// A plugin that somebody works on is added again as soon as its file is written, when it wants nothing new.
fn remakes(s: &mut App, clock: f64, tx: &mut Tx) {
    if s.plugs.all.iter().all(|p| p.makes.is_none()) { return }
    if clock < s.plugs.looked + 1.0 { return tx.wake_at(s.plugs.looked + 1.0) }
    s.plugs.looked = clock;
    tx.wake_at(clock + 1.0);
    let new: Vec<(String, PathBuf)> = s.plugs.all.iter().filter_map(|p| { let (path, at) = p.makes.as_ref()?; let now = wrote(path)?; (Some(now) != *at).then(|| (p.about.id.clone(), path.clone())) }).collect();
    for (id, path) in new {
        let at = wrote(&path);
        if let Some(m) = s.plugs.of(&id).and_then(|p| p.makes.as_mut()) { m.1 = at }
        // It may be half written. Then it is written again, and looked at again.
        let Ok(file) = std::fs::read(&path) else { continue };
        let Ok(a) = look(s, &file) else { continue };
        let Some(p) = s.plugs.get(&id).filter(|p| a.id == p.about.id && p.file[..] != file[..]) else { continue };
        let had: Vec<Want> = p.about.wants.iter().map(|w| w.0.clone()).collect();
        if a.more_than(&had).next().is_some() {
            window::offer(s, a, file.into(), From::Nobody, Some(path), tx);
        } else {
            let (allowed, spots, name) = (p.allowed.clone(), p.spots.clone(), a.name.clone());
            add(s, a, file.into(), From::Nobody, allowed, spots, Some(path));
            s.say(format!("{name} is up to date with its file"), None, tx);
        }
    }
}

// What came from another device.

pub fn came(s: &mut App, o: &Own) {
    let kept = s.plugs.kept(&o.plugin);
    let mut k = kept.lock().unwrap();
    // It may have had another key before.
    let was = k.all.values().find(|x| x.id == o.id).map(|x| x.key.clone()).filter(|x| *x != o.key);
    if let Some(key) = was { k.lose(&key); }
    // Two devices made the same thing without knowing of each other. The later one stays, on both.
    let gone = match k.all.get(&o.key) {
        // What was saved here a moment ago is on its way to where the older one was read.
        Some(x) if x.id == o.id && x.at > o.at => None,
        Some(x) if x.id != o.id && (x.at, x.id) > (o.at, o.id) => Some(o.id),
        Some(x) if x.id != o.id => { let id = x.id; k.put(o.clone()); Some(id) }
        _ => { k.put(o.clone()); None }
    };
    drop(k);
    if let Some(id) = gone { s.saver.write(Write::DropOwn(id)) }
    changed(s, &o.plugin);
    s.plugs.reminds |= o.key.starts_with(REMINDS);
}

pub fn lost(s: &mut App, id: u64) {
    let found = s.plugs.kept.iter().find_map(|(p, k)| { let mut k = k.lock().unwrap(); let key = k.all.values().find(|o| o.id == id)?.key.clone(); k.lose(&key); Some((p.clone(), key)) });
    if let Some((p, key)) = found {
        changed(s, &p);
        s.plugs.reminds |= key.starts_with(REMINDS);
    }
}

/// Somebody gave a key for a service. The plugin it is for asks again.
pub fn has_key(s: &mut App, name: &str, tx: &mut Tx) {
    let Some(id) = name.split_once("/plugin ").map(|x| x.1.to_owned()) else { return };
    if s.plugs.get(&id).is_some() { tell(s, &id, None, "open", &[], tx.clock()) }
}

/// Whether something on the screen shows tasks.
pub fn shows_tasks(s: &App) -> bool {
    s.plugs.all.iter().any(|p| p.tasks && !p.asked.is_empty())
}

/// A task was ticked, planned or added, or a minute has passed.
pub fn tasks_changed(s: &mut App) {
    let ids: HashSet<String> = shown(s).into_iter().map(|x| x.0).filter(|id| s.plugs.get(id).is_some_and(|p| p.tasks)).collect();
    for id in ids { changed(s, &id) }
}

/// Whether something on the screen shows what is on in calendars from elsewhere.
pub fn shows_events(s: &App) -> bool {
    s.plugs.all.iter().any(|p| p.events && !p.asked.is_empty())
}

/// Something came from one of them, or one was added, hidden or taken away.
pub fn events_changed(s: &mut App) {
    let ids: HashSet<String> = shown(s).into_iter().map(|x| x.0).filter(|id| s.plugs.get(id).is_some_and(|p| p.events)).collect();
    for id in ids { changed(s, &id) }
}

/// The first task on the page that is open.
pub fn first_task(s: &App) -> Option<u64> {
    fn first(p: &Piece) -> Option<u64> {
        match &p.is {
            pieces::Is::Task { id, .. } => Some(*id),
            pieces::Is::List(r) => r.all.iter().find_map(|x| match x { pieces::Row::Task { id, .. } => Some(*id), pieces::Row::Own(i) => first(&r.own[*i]), pieces::Row::Name(..) | pieces::Row::Todo { .. } => None }),
            _ => p.kids.iter().find_map(first),
        }
    }
    first(&s.plugs.by(s.plug_page()?)?.drawn(None)?.piece)
}

/// Notes were changed, by whomever. Those that may read some look again, when they are on the screen.
pub fn notes_changed(s: &mut App) {
    if s.notes_page() { crate::apps::table::again(s); crate::apps::people::again(s) }
    let ids: HashSet<String> = shown(s).into_iter().map(|x| x.0).filter(|id| s.plugs.get(id).is_some_and(|p| p.run.is_some() && p.allowed.iter().any(|w| matches!(w, Want::Notes { .. } | Want::Every | Want::People { .. } | Want::Canvases { .. })))).collect();
    for id in ids {
        // One that may read a single folder doesn't hear when something else is written.
        let (mark, fresh) = notes_mark(s, &id);
        let now = s.plugs.changes;
        let same = s.plugs.of(&id).is_none_or(|p| { let was = std::mem::replace(&mut p.knows, (mark, now)); was.0 == mark && p.read <= was.1 });
        if !same || fresh { changed(s, &id) }
    }
}

/// Everything a plugin could learn about the notes it may read, as one number, and whether one was changed just now.
fn notes_mark(s: &App, id: &str) -> (u64, bool) {
    use std::hash::{Hash, Hasher};
    let who = who(id);
    let mut h = std::hash::DefaultHasher::new();
    let mut last = 0;
    if app_of(id).is_some() { format!("{:?}", s.within).hash(&mut h) }
    if let Some(p) = s.plugs.get(id) && p.may(&Want::Canvases { change: false }) {
        s.apps.canvas.changes.hash(&mut h);
        for c in s.apps.canvas.all.iter().filter(|c| s.plug_canvas(id, c) >= Level::Read) { (c.id, &c.name, c.space, c.folder.map(|f| s.folder_name(Some(f)))).hash(&mut h) }
    }
    if s.plugs.get(id).is_some_and(|p| p.may(&Want::People { change: false })) {
        for n in s.notes.iter().filter(|n| n.card.is_some() && n.trashed.is_none() && s.plug_people(id, n.space) >= Level::Read) {
            let c = n.card.as_deref();
            (n.id, n.space, n.folder, &n.title, c.map(|c| (&c.does, &c.phone, &c.mail))).hash(&mut h);
        }
        if app_of(id).is_some() { for p in crate::apps::people::mates(s) { (p.id, &p.name, &p.email).hash(&mut h) } }
    }
    if s.plugs.get(id).is_none_or(|p| !p.allowed.iter().any(|w| matches!(w, Want::Notes { .. } | Want::Every))) { return (h.finish(), false) }
    for f in s.folders.iter().filter(|f| s.level(&who, f.space, Some(f.id)) >= Level::Read) { (f.id, &f.name, f.parent).hash(&mut h); for c in s.columns(Some(f.id)) { (&c.id, &c.name, c.stage as u8).hash(&mut h) } }
    for n in s.notes.iter().filter(|n| n.trashed.is_none() && s.note_level(&who, n) >= Level::Read) {
        (n.id, n.edited, n.folder, n.pinned, &n.title, &n.preview, &n.tags, &n.status, n.place.to_bits(), n.date.map(|d| (d.day, d.minute))).hash(&mut h);
        for g in &n.people { g.who.hash(&mut h) }
        last = last.max(n.edited);
    }
    (h.finish(), last >= when::now() - 2)
}

/// Works out which reminders there are, of those that may have some.
fn remind_again(s: &mut App) {
    let mut all = Vec::new();
    for p in s.plugs.all.iter().filter(|p| p.may(&Want::Reminders)) {
        let Some(k) = s.plugs.kept.get(&p.about.id) else { continue };
        for (key, o) in k.lock().unwrap().all.range(REMINDS.to_owned()..).take_while(|x| x.0.starts_with(REMINDS)).take(REMINDERS) {
            let v = rune_json::parse_owned(&o.value).unwrap_or(Value::Null);
            let (Some(day), Some(minute)) = (v.get("day").and_then(|d| d.as_i64()), v.get("minute").and_then(|m| m.as_i64())) else { continue };
            let words = v.get("text").and_then(|t| t.as_str()).unwrap_or_default().to_owned();
            all.push((format!("{} {key}", p.about.id), Reminder { day: day as i32, minute: minute.clamp(0, 1439) as u16, words }));
        }
    }
    if all != s.plugs.reminders {
        s.plugs.reminders = all;
        crate::remind::look(s);
    }
}

/// When Sandstone opens.
pub fn start(s: &mut App) {
    remind_again(s);
    for p in &s.plugs.all { s.agents.plugs.insert(who(&p.about.id), p.about.name.clone()); }
}
