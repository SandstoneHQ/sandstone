//! Agents: Claude, Codex, Cursor and others, using Sandstone over MCP.
//!
//! An agent starts `sandstone mcp`, which speaks MCP with it and passes each call to the running app (`wire`). A thread
//! there works the call out (`acts`), and comes to the window's thread only for what needs it, through a [`Door`]. What
//! somebody allows is asked here, each time, so a new choice counts from the next word on.

pub mod acts;
pub mod client;
pub mod far;
pub mod key;
pub mod mcp;
pub mod ops;
pub mod setup;
pub mod view;
pub mod wire;
pub mod write;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};

use rune::{Tx, Waker};
use rune_json::{Value, json};

use crate::app::App;
use crate::library::Undo;
use crate::spaces;
use crate::store::{Back, Did, Hand, Write};
use crate::when;

/// How long what they did is listed.
pub const KEPT: i64 = 30 * 86400;
/// More than anybody has. Without an end, a program with a new name each time would fill the page.
const MOST: usize = 24;
/// A card that came up under the pointer isn't pressed by a click that was meant for something else.
const STILL: f64 = 0.5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    #[default]
    Off,
    Read,
    Ask,
    Change,
}

pub const LEVELS: [Level; 4] = [Level::Off, Level::Read, Level::Ask, Level::Change];

impl Level {
    pub fn id(self) -> &'static str {
        ["off", "read", "ask", "change"][self as usize]
    }

    pub fn name(self) -> &'static str {
        ["Off", "Read", "Ask me", "Change"][self as usize]
    }

    pub fn about(self) -> &'static str {
        ["Can\u{2019}t see it", "Can read, and change nothing", "Can read, and asks before each change", "Can read and change. You can undo it"][self as usize]
    }

    /// For the agent itself.
    pub fn tells(self) -> &'static str {
        ["off", "you can read", "you can read, and changes wait until the person allows them", "you can read and change"][self as usize]
    }

    pub(crate) fn read(s: &str) -> Option<Level> {
        LEVELS.into_iter().find(|l| l.id() == s)
    }
}

/// What a level is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Spot {
    Space(spaces::Id),
    Folder(u64),
}

impl Spot {
    pub fn write(self) -> String {
        match self {
            Spot::Space(None) => "me".into(),
            Spot::Space(Some(id)) => format!("s{id:x}"),
            Spot::Folder(id) => format!("f{id:x}"),
        }
    }

    pub fn read(s: &str) -> Option<Spot> {
        let id = |s: &str| u64::from_str_radix(s, 16).ok();
        match s.split_at_checked(1)? {
            _ if s == "me" => Some(Spot::Space(None)),
            ("s", x) => Some(Spot::Space(Some(id(x)?))),
            ("f", x) => Some(Spot::Folder(id(x)?)),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Agent {
    pub id: String,
    pub name: String,
    /// False once somebody disconnected it.
    pub on: bool,
    pub seen: Option<i64>,
    /// Only those that somebody chose. A folder without one has that of the folder around it, and a space is off.
    pub levels: Vec<(Spot, Level)>,
    /// Changes it no longer asks about: the action, and where.
    pub free: Vec<(String, Spot)>,
    /// For one that isn't on this computer.
    pub there: Option<far::There>,
}

/// The ones we know: an id, what it is called, and what the list to connect says.
pub const KNOWN: [(&str, &str, &str); 5] = [
    ("claude", "Claude", "Claude"), ("openai", "Codex", "ChatGPT and Codex"), ("cursor", "Cursor", "Cursor"),
    ("copilot", "Copilot", "Copilot and VS Code"), ("mcp", "Another agent", "Another agent"),
];

/// Which agent a program is that calls itself this, and the name to show.
pub fn known(client: &str) -> (String, String) {
    let clean: String = client.chars().filter(|c| !c.is_control()).take(40).collect();
    let low = clean.to_lowercase();
    let is = |words: &[&str]| words.iter().any(|w| low.contains(w));
    let i = if is(&["claude"]) { 0 } else if is(&["codex", "chatgpt", "openai"]) { 1 } else if is(&["cursor"]) { 2 } else if is(&["copilot", "visual studio code", "vscode"]) { 3 } else { 4 };
    if i < 4 {
        return (KNOWN[i].0.into(), KNOWN[i].1.into());
    }
    let id = low.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join("-");
    if id.is_empty() { ("mcp".into(), "An agent".into()) } else { (id, clean.trim().into()) }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Who,
    Acts,
    Log,
}

/// A change that waits for a yes.
pub struct Ask {
    pub id: u64,
    pub who: String,
    pub tool: &'static acts::Tool,
    pub wants: String,
    pub why: String,
    pub place: String,
    pub show: Vec<ops::Line>,
    /// Every place it touches. "Don't ask again" is offered when that is one.
    pub spots: Vec<crate::apps::Place>,
    /// The box under it is ticked.
    pub always: bool,
    pub since: f64,
    pub(crate) answer: To,
}

/// Who hears the yes or no.
pub enum To {
    Here(Sender<bool>),
    /// An agent elsewhere, with the number of the card on the server.
    There(i64),
}

impl To {
    fn tell(&self, line: Option<&crate::sync::line::Line>, yes: bool) {
        match self {
            To::Here(x) => drop(x.send(yes)),
            To::There(id) => far::answer(line, *id, yes),
        }
    }
}

/// What one of them does right now.
pub struct Busy {
    pub who: String,
    pub changes: bool,
    until: f64,
}

/// For pictures: one that never ends.
pub(crate) fn busy(who: &str, changes: bool) -> Busy {
    Busy { who: who.into(), changes, until: f64::INFINITY }
}

type Job = Box<dyn FnOnce(&mut App, &mut Tx) + Send>;

/// The way from another thread to the app.
#[derive(Clone)]
pub struct Door {
    jobs: Sender<Job>,
    pub hand: Hand,
    wake: std::sync::Arc<std::sync::Mutex<Option<Waker>>>,
}

pub const CLOSING: &str = "Sandstone is closing";

impl Door {
    /// Runs `f` between two frames, and waits for what it gives.
    pub fn app<R: Send + 'static>(&self, f: impl FnOnce(&mut App, &mut Tx) -> R + Send + 'static) -> Result<R, String> {
        let (tell, answer) = channel();
        self.jobs.send(Box::new(move |s, tx| drop(tell.send(f(s, tx))))).map_err(|_| CLOSING)?;
        if let Some(w) = &*self.wake.lock().unwrap() { w() }
        answer.recv().map_err(|_| CLOSING.into())
    }
}

pub struct Agents {
    /// Those on this computer.
    pub all: Vec<Agent>,
    /// Those on servers and on the web, as the server knows them.
    pub others: Vec<Agent>,
    /// What one of those may do is on its way to the server, and was changed again since.
    telling: HashSet<String>,
    changed: HashSet<String>,
    /// This is the copy of an agent itself, without a window.
    pub client: Option<client::Client>,
    /// The names of plugins, which change notes the same way.
    pub plugs: std::collections::HashMap<String, String>,
    /// None of them may do anything.
    pub paused: bool,
    pub tab: Tab,
    /// The oldest first. That one is shown.
    pub asks: Vec<Ask>,
    /// The newest first.
    pub did: Vec<Did>,
    pub busy: Option<Busy>,
    /// Notes that the newest line of the list counts.
    counted: HashSet<u64>,
    /// Where the settings of agents are, which tests keep to themselves.
    pub home: Option<PathBuf>,
    pub door: Door,
    jobs: Receiver<Job>,
    /// Where calls come in, on a copy that somebody opened.
    pub line: Option<wire::Line>,
    /// What stopped that.
    pub trouble: Option<String>,
}

impl Agents {
    pub fn new(kept: Option<String>, did: Vec<Did>, hand: Hand) -> Agents {
        let (all, paused) = kept.as_deref().and_then(read).unwrap_or_default();
        let (tell, jobs) = channel();
        let door = Door { jobs: tell, hand, wake: Default::default() };
        Agents {
            plugs: Default::default(),
            all, others: Vec::new(), telling: HashSet::new(), changed: HashSet::new(), client: None, paused, tab: Tab::Who, asks: Vec::new(), did, busy: None, counted: HashSet::new(),
            home: std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from), door, jobs, line: None, trouble: None,
        }
    }

    pub fn wake(&self, w: Waker) {
        *self.door.wake.lock().unwrap() = Some(w);
    }

    pub fn get(&self, id: &str) -> Option<&Agent> {
        self.all.iter().chain(&self.others).find(|a| a.id == id)
    }

    /// Those that are connected.
    pub fn on(&self) -> impl Iterator<Item = &Agent> {
        self.all.iter().chain(&self.others).filter(|a| a.on)
    }

    /// Which logo it has.
    pub fn kind<'a>(&'a self, id: &'a str) -> &'a str {
        self.get(id).and_then(|a| a.there.as_ref()).map_or(id, |t| t.kind.as_str())
    }

    pub fn name<'a>(&'a self, id: &'a str) -> &'a str {
        if let Some(n) = self.plugs.get(id) { return n }
        self.get(id).map_or_else(|| KNOWN.iter().find(|k| k.0 == id).map_or(id, |k| k.1), |a| a.name.as_str())
    }
}

fn read(s: &str) -> Option<(Vec<Agent>, bool)> {
    let v = rune_json::parse_owned(s).ok()?;
    let word = |v: &Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_owned();
    let pairs = |v: &Value, k: &str| -> Vec<(String, String)> {
        v.get(k).and_then(|x| x.as_object()).unwrap_or_default().iter().filter_map(|(a, b)| Some((a.clone(), b.as_str()?.to_owned()))).collect()
    };
    let all = v.get("agents")?.as_array()?.iter().map(|a| Agent {
        id: word(a, "id"),
        name: word(a, "name"),
        on: a.get("on").and_then(|x| x.as_bool()).unwrap_or(true),
        seen: a.get("seen").and_then(|x| x.as_i64()),
        levels: pairs(a, "levels").iter().filter_map(|(s, l)| Some((Spot::read(s)?, Level::read(l)?))).collect(),
        free: a.get("free").and_then(|x| x.as_array()).unwrap_or_default().iter().filter_map(|x| {
            let (act, at) = x.as_str()?.split_once(' ')?;
            Some((act.to_owned(), Spot::read(at)?))
        }).collect(),
        there: None,
    }).filter(|a| !a.id.is_empty()).collect();
    Some((all, v.get("paused").and_then(|x| x.as_bool()).unwrap_or(false)))
}

fn written(a: &Agents) -> String {
    let all: Vec<Value> = a.all.iter().map(|a| {
        let levels = Value::Object(a.levels.iter().map(|(s, l)| (s.write(), Value::from(l.id()))).collect());
        let free = Value::Array(a.free.iter().map(|(act, at)| Value::from(format!("{act} {}", at.write()))).collect());
        json!({ "id": a.id.as_str(), "name": a.name.as_str(), "on": a.on, "seen": a.seen.map_or(Value::Null, Value::from), "levels": levels, "free": free })
    }).collect();
    rune_json::to_string(&json!({ "agents": Value::Array(all), "paused": a.paused })).unwrap_or_default()
}

impl App {
    pub(crate) fn keep_agents(&self) {
        self.saver.write(Write::Setting("agents", written(&self.agents)));
    }

    /// What an agent may do in a folder, or in the Inbox of a space. Nothing, while all of them are paused.
    pub fn level(&self, who: &str, space: spaces::Id, folder: Option<u64>) -> Level {
        if self.is_client() {
            return client::level(self, space, folder);
        }
        if let Some(l) = self.plug_level(who, space, folder) { return l }
        let Some(a) = self.agents.get(who).filter(|a| a.on && !self.agents.paused) else { return Level::Off };
        // Nobody can let an agent do more than they may do themselves.
        self.chosen_level(a, space, folder).min(if self.may_add(space, folder) { Level::Change } else { Level::Read })
    }

    /// The same, whether they are paused or not, as the page shows it.
    pub fn chosen_level(&self, a: &Agent, space: spaces::Id, folder: Option<u64>) -> Level {
        let own = |at: Spot| a.levels.iter().find(|l| l.0 == at).map(|l| l.1);
        folder.and_then(|f| self.path(f).into_iter().rev().find_map(|f| own(Spot::Folder(f)))).or_else(|| own(Spot::Space(space))).unwrap_or_default()
    }

    /// Whether it no longer asks for this in such a place.
    fn is_free(&self, who: &str, act: &str, (space, folder): crate::apps::Place) -> bool {
        let Some(a) = self.agents.get(who) else { return false };
        let path = folder.map(|f| self.path(f)).unwrap_or_default();
        a.free.iter().any(|(x, at)| x == act && match at { Spot::Space(x) => *x == space, Spot::Folder(f) => path.contains(f) })
    }

    /// What it may do with a change that touches all of these.
    pub fn may(&self, who: &str, act: &str, spots: &[crate::apps::Place]) -> Level {
        spots.iter().map(|p| match self.level(who, p.0, p.1) {
            Level::Ask if self.is_free(who, act, *p) => Level::Change,
            l => l,
        }).min().unwrap_or_default()
    }

    pub fn set_level(&mut self, who: &str, at: Spot, to: Option<Level>) -> Option<Level> {
        let a = self.agents.all.iter_mut().chain(&mut self.agents.others).find(|a| a.id == who)?;
        let was = a.levels.iter().find(|l| l.0 == at).map(|l| l.1);
        a.levels.retain(|l| l.0 != at);
        if let Some(l) = to {
            a.levels.push((at, l));
        }
        if far::is(who) {
            far::give(self, who, at, to.is_some_and(|l| l > Level::Off));
            far::tell(self, who);
        } else { self.keep_agents() }
        settle(self);
        was
    }

    pub fn pause_agents(&mut self, on: bool) {
        if self.agents.paused != on {
            far::pause(self, on);
        }
        self.agents.paused = on;
        self.keep_agents();
        settle(self);
    }

    /// Makes it one of those that are connected, with nothing allowed yet, or as it was.
    pub fn connect_agent(&mut self, id: &str, name: &str) {
        match self.agents.all.iter_mut().find(|a| a.id == id) {
            Some(a) => a.on = true,
            None => self.agents.all.push(Agent { id: id.into(), name: name.into(), on: true, ..Agent::default() }),
        }
        self.keep_agents();
    }

    /// The folder that every place is in, or the first of them.
    pub fn place_words(&self, spots: &[crate::apps::Place]) -> String {
        match spots {
            [] => String::new(),
            [(space, folder)] => {
                let folder = folder.map_or("Inbox", |f| self.folder_name(Some(f)));
                if self.spaces.is_empty() { folder.into() } else { format!("{folder}, {}", self.space_name(*space)) }
            }
            all => format!("{} folders", all.len()),
        }
    }
}

/// Runs what other threads want done here.
pub fn poll(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    let mut shown = false;
    while let Ok(job) = s.agents.jobs.try_recv() {
        job(s, tx);
        shown = true;
    }
    // The next card, when the one before it was answered by a new choice.
    next(s, clock);
    if let Some(b) = &s.agents.busy {
        if clock + 1e-4 >= b.until {
            s.agents.busy = None;
            shown = true;
        } else {
            tx.wake_at(b.until);
        }
    }
    shown
}

/// An agent is here with a call. It is told no when somebody disconnected it or paused all of them.
pub(crate) fn meet(s: &mut App, who: &str, name: &str, changes: bool, tx: &mut Tx) -> Result<(), String> {
    if s.is_client() {
        return client::meet(s, changes);
    }
    let now = when::now();
    let name = s.agents.get(who).map_or_else(|| name.to_owned(), |a| a.name.clone());
    if s.agents.get(who).is_none() {
        if s.agents.all.len() >= MOST {
            return Err("Too many agents are connected to Sandstone".into());
        }
        s.connect_agent(who, &name);
        s.say_for(format!("{name} is connected. Choose what it may do"), Some(Undo::Agents), 12.0, tx);
    }
    if s.agents.paused {
        return Err("The person has paused all agents in Sandstone. They can turn this back on under Agents".into());
    }
    let Some(a) = s.agents.all.iter_mut().find(|a| a.id == who) else { return Err(CLOSING.into()) };
    if !a.on {
        return Err(format!("{name} is disconnected in Sandstone. The person can connect it again under Agents"));
    }
    let late = a.seen.is_none_or(|t| now - t > 60);
    a.seen = Some(now);
    let blind = a.levels.iter().all(|l| l.1 == Level::Off);
    if late {
        s.keep_agents();
    }
    if blind {
        return Err(format!("{name} may not see anything in Sandstone yet. The person chooses what it may read and change under Agents, for each space or folder"));
    }
    let until = tx.clock() + 2.5;
    s.agents.busy = Some(Busy { who: who.into(), changes, until });
    tx.wake_at(until);
    Ok(())
}

/// What is written in the list.
pub struct Entry {
    pub who: String,
    pub act: &'static str,
    pub words: String,
    pub place: String,
    pub no: Option<String>,
    /// The notes it read, for a line that only says how many.
    pub read: Vec<u64>,
    pub undo: Option<String>,
}

/// Adds to the list, or to its newest line when the agent goes on reading.
pub(crate) fn log(s: &mut App, e: Entry) -> u64 {
    let now = when::now();
    let reads = e.undo.is_none() && e.no.is_none();
    if let Some(d) = s.agents.did.first_mut().filter(|d| d.who == e.who && now - d.at < 600 && d.no.is_none() == e.no.is_none() && d.back == Back::None && e.undo.is_none()) {
        let counts = reads && d.read > 0 && !e.read.is_empty();
        let looked = reads && d.read == 0 && d.words.starts_with("Searched") && (!e.read.is_empty() || e.words.starts_with("Searched"));
        let passes = reads && d.read > 0 && e.words.starts_with("Searched");
        let same = d.words == e.words && d.no == e.no;
        if counts || looked || same || passes {
            if looked {
                s.agents.counted.clear();
            }
            s.agents.counted.extend(&e.read);
            if !d.acts.split(' ').any(|a| a == e.act) {
                d.acts = format!("{} {}", d.acts, e.act);
            }
            if counts || looked {
                if d.place != e.place {
                    d.place = if looked { e.place } else { "several places".into() };
                }
                d.read = s.agents.counted.len();
                d.words = match d.read { 0 | 1 => e.words, n => format!("Read {n} notes") };
            }
            d.at = now;
            let (id, d) = (d.id, d.clone());
            s.saver.write(Write::Did(Box::new(d)));
            return id;
        }
    }
    s.agents.counted = e.read.iter().copied().collect();
    let last = s.agents.did.first().map_or(0, |d| d.id);
    let ms = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis() as u64);
    let back = if e.undo.is_some() { Back::Can } else { Back::None };
    let mut d = Did { id: ms.max(last + 1), at: now, who: e.who, acts: e.act.into(), words: e.words, place: e.place, no: e.no, read: e.read.len(), back, undo: e.undo };
    if let Some(me) = s.sync.me.as_ref().filter(|m| m.is_agent()) {
        client::new_line(&mut d, me.id);
    }
    s.saver.write(Write::Did(Box::new(d.clone())));
    d.undo = None;
    let id = d.id;
    s.agents.did.insert(0, d);
    s.agents.did.truncate(1000);
    id
}

/// Says what an agent changed, unless somebody could still press Undo for something of their own.
pub(crate) fn tell(s: &mut App, who: &str, words: &str, id: u64, tx: &mut Tx) {
    if s.is_client() {
        return;
    }
    if s.toast.as_ref().is_none_or(|t| matches!(t.undo, None | Some(Undo::Agent(_) | Undo::Agents))) {
        let mut c = words.chars();
        let words = c.next().map(|a| a.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default();
        let words = format!("{} {words}", s.agents.name(who));
        s.say(words, Some(Undo::Agent(id)), tx);
    }
}

// Asking.

/// Puts a card in the corner. The thread that wants the change waits on the other end of `answer`.
pub(crate) fn ask(s: &mut App, mut a: Ask, tx: &mut Tx) {
    a.since = if s.agents.asks.is_empty() { tx.clock() } else { f64::INFINITY };
    if !s.focused.get() && s.installed {
        let n = rune_notify::Notification::new(ASKS, format!("{} wants to {}", s.agents.name(&a.who), a.wants)).body(if a.why.is_empty() { a.place.clone() } else { a.why.clone() });
        rune_notify::post(&n);
    }
    s.agents.asks.push(a);
}

/// The id of the notification about them.
const ASKS: &str = "sandstone-asks";

pub(crate) fn new_ask(id: u64, who: &str, tool: &'static acts::Tool, p: &ops::Plan, place: String, answer: To) -> Ask {
    Ask { id, who: who.into(), tool, wants: p.wants.clone(), why: p.why.clone(), place, show: p.show.clone(), spots: p.spots.clone(), always: false, since: 0.0, answer }
}

/// Takes a card away, with nobody having answered it.
pub(crate) fn withdraw(s: &mut App, id: u64, tx: &mut Tx) {
    s.agents.asks.retain(|a| a.id != id);
    next(s, tx.clock());
}

fn next(s: &mut App, clock: f64) {
    match s.agents.asks.first_mut() {
        Some(a) if a.since.is_infinite() => a.since = clock,
        _ => {}
    }
}

/// Yes or no to the card on the screen.
pub fn answer(s: &mut App, yes: bool, tx: &mut Tx) {
    let clock = tx.clock();
    if s.agents.asks.first().is_none_or(|a| clock - a.since < STILL) {
        return;
    }
    let a = s.agents.asks.remove(0);
    a.answer.tell(s.sync.line.as_ref(), yes);
    if yes && a.always {
        if let [(space, folder)] = a.spots[..] {
            let at = folder.map_or(Spot::Space(space), Spot::Folder);
            if let Some(g) = s.agents.all.iter_mut().find(|g| g.id == a.who) {
                g.free.push((a.tool.id.into(), at));
            }
            s.keep_agents();
        }
    } else if !yes {
        let words = format!("{} was told no", s.agents.name(&a.who));
        s.say(words, None, tx);
    }
    settle(s);
    next(s, clock);
    if s.agents.asks.is_empty() {
        if s.installed {
            rune_notify::remove(&[ASKS]);
        }
        crate::editor::take_back(s, tx);
    }
}

/// Answers the cards that a new choice has answered already.
fn settle(s: &mut App) {
    let asks = std::mem::take(&mut s.agents.asks);
    for a in asks {
        match s.may(&a.who, a.tool.id, &a.spots) {
            Level::Ask => s.agents.asks.push(a),
            l => a.answer.tell(s.sync.line.as_ref(), l == Level::Change),
        }
    }
}

/// Stops asking for no longer: the change is asked about again.
pub fn ask_again(s: &mut App, who: &str, act: &str, at: Spot) {
    if let Some(a) = s.agents.all.iter_mut().find(|a| a.id == who) {
        a.free.retain(|x| x.0 != act || x.1 != at);
    }
    s.keep_agents();
}

/// Takes back what an agent did, or does it again when that was taken back.
pub fn take_back(s: &mut App, id: u64) {
    let door = s.agents.door.clone();
    std::thread::Builder::new().name("undo".into()).spawn(move || {
        if let Err(e) = ops::turn_back(&door, id) {
            let _ = door.app(move |s, tx| s.say(e, None, tx));
        }
    }).expect("a thread to undo on");
}

pub fn open(s: &mut App, tab: Tab, tx: &mut Tx) {
    s.agents.tab = tab;
    // It asked for this page.
    if s.toast.as_ref().is_some_and(|t| matches!(t.undo, Some(Undo::Agents))) {
        s.toast = None;
    }
    s.visit(crate::apps::Page::Agents, tx);
}
