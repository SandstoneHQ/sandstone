//! Where dashboards get their numbers. What is in the notes is read as it is. Services are asked from this device, only
//! after somebody allowed exactly that, and only while the note is on the screen. The last numbers stay with the note,
//! so that they are there without a connection and on a device that isn't connected to the service.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};

use rune::Tx;
use rune_json::Value;

use super::board::{self, Ask, Of, Plan, Shared};
use super::mcp::{self, Talk};
use super::run::{Run, V};
use super::web::{self, Call, Stop};
use super::{keys, sign, window};
use crate::app::App;
use crate::doc::{Block, Kind, new_id};
use crate::store::Write;
use crate::sync::book::Comment;
use crate::{plan, when};

/// The dashboard that is being written in the window, which is in no note yet.
pub const DRAFT: u64 = 0;
const ALLOWED: &str = "dash-allowed";
/// The server keeps 64 KB of one thing.
const MOST: usize = 56 << 10;

type Key = (u64, String);

pub enum News {
    Got { key: Key, said: String, got: Result<Value, Stop> },
    /// The page where somebody signs in.
    Show(String),
    Signed { url: String, how: Result<(), Stop> },
    Tools { url: String, how: Result<Vec<mcp::Tool>, Stop> },
    Kept { name: String, how: Result<(), String> },
    Names(Result<Vec<String>, String>),
    /// A key goes to another device, or came from one.
    Hand(super::hand::Done),
}

#[derive(Default)]
struct Feed {
    /// What was asked when this was the answer.
    said: String,
    busy: bool,
    tried: i64,
    /// Somebody wants it now.
    soon: bool,
    /// Not before that, after something went wrong.
    wait: i64,
    fails: u32,
    stop: Option<Stop>,
    got: Option<(i64, V)>,
}

pub struct Dash {
    feeds: HashMap<Key, Feed>,
    news: (Sender<News>, Receiver<News>),
    plans: RefCell<HashMap<u64, (String, Shared)>>,
    /// What may be asked from this device: a hash of the note and of what it says.
    allowed: Option<HashSet<String>>,
    /// Shown as numbers instead of charts.
    pub plain: HashSet<u64>,
    /// A browser is open for this address, and what ends the waiting.
    pub signing: Option<(String, Arc<AtomicBool>)>,
    /// The note whose tasks were read for it.
    tasks: Option<u64>,
    /// The page for that, in case it was closed too early.
    pub page: String,
    /// That page is at another service than the one it is for, which somebody should know before it opens.
    pub far: Option<String>,
    /// Services on this computer are asked, and no others. Only for tests.
    pub near: bool,
    pub hand: super::hand::Hand,
}

impl Default for Dash {
    fn default() -> Dash {
        Dash { feeds: HashMap::new(), news: channel(), plans: RefCell::default(), allowed: None, plain: HashSet::new(), signing: None, tasks: None, page: String::new(), far: None, near: false, hand: Default::default() }
    }
}

/// How the data of one place stands.
#[derive(Clone, Debug, PartialEq)]
pub enum Stand {
    Fine,
    /// Asked for the first time.
    Waits,
    /// Somebody has to allow it on this device.
    Allow,
    Stop(Stop),
}

pub struct Seen {
    pub stand: Stand,
    /// When the numbers are from.
    pub at: Option<i64>,
    /// They came from another device or from somebody else.
    pub theirs: bool,
    pub busy: bool,
}

// What is kept.

/// The numbers of a dashboard, and not something somebody said.
pub fn is_numbers(c: &Comment) -> bool {
    c.data.contains_key("dash")
}

fn word(c: &Comment, k: &str) -> String {
    c.data.get(k).and_then(|v| rune_json::parse_owned(v).ok()).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
}

pub fn came(s: &mut App, c: &Comment) {
    match s.sync.numbers.iter_mut().find(|x| x.id == c.id) {
        Some(x) => x.data = c.data.clone(),
        None => s.sync.numbers.push(c.clone()),
    }
}

/// The newest there are for a place, and whose.
fn kept<'a>(s: &'a App, note: u64, key: &Key) -> Option<(i64, &'a Comment)> {
    let block = format!("{:x}", key.0);
    // From tomorrow they would be the newest for good, whatever anybody else gets.
    let latest = when::now() + 120;
    s.sync.numbers.iter().filter(|c| c.note == note && word(c, "dash") == block && word(c, "of") == key.1).filter_map(|c| Some((c.data.get("at")?.parse::<i64>().ok()?, c))).filter(|x| x.0 <= latest).max_by_key(|x| x.0)
}

/// As little as the dashboard needs, and never more than can be kept.
fn slim(v: &V, p: &Plan) -> V {
    let all = p.takes_all();
    fn cut(v: &V, keep: &dyn Fn(&str, &V) -> bool, most: usize) -> V {
        match v {
            V::Map(m) => V::Map(Rc::new(m.iter().filter(|(k, v)| keep(k, v)).map(|(k, v)| (k.clone(), cut(v, keep, most))).collect())),
            V::List(a) => V::List(Rc::new(a.iter().take(most).map(|v| cut(v, keep, most)).collect())),
            V::Text(t) if t.len() > 2000 => V::text(t.chars().take(500).collect::<String>()),
            v => v.clone(),
        }
    }
    // What a tile speaks of, with whatever that is in. Where one takes all there is, the plain values too.
    fn holds(v: &V, p: &Plan) -> bool {
        match v { V::Map(m) => m.iter().any(|(k, v)| p.mentions(k) || holds(v, p)), V::List(a) => a.first().is_some_and(|v| holds(v, p)), _ => false }
    }
    let keep = |k: &str, v: &V| p.mentions(k) || holds(v, p) || all && !matches!(v, V::Map(_)) ;
    let mut most = 2000;
    loop {
        let out = cut(v, &keep, most);
        if most <= 10 || rune_json::to_string(&board::json(&out)).map_or(0, |s| s.len()) <= MOST { return out }
        most /= 2;
    }
}

fn keep(s: &mut App, note: u64, key: &Key, at: i64, v: &V) {
    let json = rune_json::to_string(&board::json(v)).unwrap_or_default();
    if json.len() > MOST || !s.note(note).is_some_and(|h| s.allowed(h.id, h.space, h.folder) >= crate::sync::wire::Level::Comment) { return }
    let me = s.sync.me.as_ref().map_or(0, |m| m.id);
    let block = format!("{:x}", key.0);
    let quoted = |s: &str| rune_json::to_string(&Value::from(s)).unwrap_or_default();
    let mine = s.sync.numbers.iter().position(|c| c.note == note && (c.by == 0 || s.is_me(c.by)) && word(c, "dash") == block && word(c, "of") == key.1);
    let c = match mine {
        Some(i) => {
            let c = &mut s.sync.numbers[i];
            // The same numbers a little later are no news for the others.
            let was = c.data.get("at").and_then(|a| a.parse::<i64>().ok()).unwrap_or(0);
            if c.data.get("is") == Some(&json) && at - was < 3000 { return }
            c.data.insert("at".into(), at.to_string());
            c.data.insert("is".into(), json);
            c.clone()
        }
        None => {
            let data = [("dash".to_owned(), quoted(&block)), ("of".into(), quoted(&key.1)), ("at".into(), at.to_string()), ("is".into(), json)].into_iter().collect::<std::collections::BTreeMap<String, String>>();
            let c = Comment { id: new_id(), note, by: me, at, data };
            s.sync.numbers.push(c.clone());
            c
        }
    };
    s.saver.write(Write::Comment(c));
}

/// Numbers of dashboards that aren't in the note any more go.
fn tidy(s: &mut App, note: u64) {
    let there: HashSet<String> = s.doc.blocks().iter().filter(|b| b.kind == Kind::Dash).map(|b| format!("{:x}", b.id)).collect();
    let gone: Vec<u64> = s.sync.numbers.iter().filter(|c| c.note == note && (c.by == 0 || s.is_me(c.by)) && !there.contains(&word(c, "dash"))).map(|c| c.id).collect();
    for id in gone {
        s.sync.numbers.retain(|c| c.id != id);
        s.saver.write(Write::DropComment(id));
    }
}

// What is allowed.

fn mark(note: u64, a: &Ask, changes: bool) -> String {
    let h = ring::digest::digest(&ring::digest::SHA256, format!("{note:x} {}", a.said).as_bytes());
    h.as_ref()[..16].iter().map(|b| format!("{b:02x}")).collect::<String>() + if changes { "+" } else { "" }
}

fn may(s: &App, note: u64, a: &Ask, changes: bool) -> bool {
    s.dash.allowed.as_ref().is_some_and(|x| x.contains(&mark(note, a, changes)) || !changes && x.contains(&mark(note, a, true)))
}

fn load(s: &mut App) {
    if s.dash.allowed.is_none() {
        let kept = s.saver.hand().with(|x| x.setting(ALLOWED)).ok().flatten().unwrap_or_default();
        s.dash.allowed = Some(kept.lines().map(str::to_owned).collect());
    }
}

/// Somebody said yes to what a dashboard asks, on this device and in this note.
pub fn allow(s: &mut App, block: u64, name: &str, changes: bool) {
    load(s);
    let Some((note, a)) = found(s, block, name) else { return };
    let mark = mark(note, &a, changes);
    if let Some(x) = &mut s.dash.allowed {
        x.insert(mark);
        // The draft in the window is allowed until it is a dashboard.
        let mut all: Vec<String> = x.iter().cloned().collect();
        all.sort();
        s.saver.write(Write::Setting(ALLOWED, all.join("\n")));
    }
    again(s, block, name);
}

/// What was tried in the window is allowed in the note it goes to.
pub fn move_draft(s: &mut App, block: u64, text: &str) {
    load(s);
    let (Some(note), Ok(p)) = (s.open.as_ref().map(|h| h.id), board::plan(text)) else { return };
    for a in &p.asks {
        for changes in [false, true] {
            if may(s, DRAFT, a, changes) && s.dash.allowed.as_ref().is_some_and(|x| x.contains(&mark(DRAFT, a, changes))) {
                let m = mark(note, a, changes);
                if let Some(x) = &mut s.dash.allowed { x.insert(m); }
            }
        }
        if let Some(f) = s.dash.feeds.remove(&(DRAFT, a.name.clone())) { s.dash.feeds.insert((block, a.name.clone()), f); }
    }
    if let Some(x) = &s.dash.allowed {
        let mut all: Vec<String> = x.iter().cloned().collect();
        all.sort();
        s.saver.write(Write::Setting(ALLOWED, all.join("\n")));
    }
}

/// What a dashboard is allowed and has got, for the window where it is changed.
pub fn lend(s: &mut App, block: u64) {
    load(s);
    let (Some(note), Some(text)) = (s.open.as_ref().map(|h| h.id), source(s, block)) else { return };
    let plan = plan_of(s, block, &text);
    let Ok(p) = plan.as_ref() else { return };
    let data = data(s, note, block, p);
    for (a, v) in p.asks.iter().zip(data) {
        for changes in [false, true] {
            let have = s.dash.allowed.as_ref().is_some_and(|x| x.contains(&mark(note, a, changes)));
            if have && let Some(x) = &mut s.dash.allowed { x.insert(mark(DRAFT, a, changes)); }
        }
        if a.of.url().is_some() && let Some(at) = seen(s, note, block, a).at {
            s.dash.feeds.insert((DRAFT, a.name.clone()), Feed { said: a.said.clone(), tried: at, got: Some((at, v)), ..Feed::default() });
        }
    }
}

/// For the pictures: numbers that came `ago` seconds ago, or what went wrong.
pub fn pretend(s: &mut App, block: u64, name: &str, ago: i64, how: Result<V, Stop>) {
    let Some((note, a)) = found(s, block, name) else { return };
    let now = when::now();
    let old = s.dash.feeds.remove(&(block, name.to_owned())).and_then(|f| f.got);
    let (stop, got) = match how { Ok(v) => (None, Some((now - ago, v))), Err(e) => (Some(e), old) };
    s.dash.feeds.insert((block, name.to_owned()), Feed { said: a.said.clone(), tried: now, wait: now + 9999, stop, got, ..Feed::default() });
    load(s);
    if let Some(x) = &mut s.dash.allowed { x.insert(mark(note, &a, false)); }
}

fn found(s: &App, block: u64, name: &str) -> Option<(u64, Ask)> {
    let text = source(s, block)?;
    let p = plan_of(s, block, &text);
    let a = p.as_ref().as_ref().ok()?.asks.iter().find(|a| a.name == name)?.clone();
    Some((if block == DRAFT { DRAFT } else { s.open.as_ref()?.id }, a))
}

/// The lines of a dashboard: in the note, or as they are in the window.
pub fn source(s: &App, block: u64) -> Option<String> {
    if block == DRAFT { return window::draft(s).map(str::to_owned) }
    s.doc.get(block).filter(|b| b.kind == Kind::Dash).map(|b| b.edit.text.clone())
}

/// A dashboard as it was read, which is done once for each time it changes.
pub fn plan_of(s: &App, block: u64, text: &str) -> Shared {
    let mut all = s.dash.plans.borrow_mut();
    if let Some((t, p)) = all.get(&block) && t == text { return p.clone() }
    if all.len() > 60 { all.clear() }
    let p: Shared = Rc::new(board::plan(text));
    all.insert(block, (text.to_owned(), p.clone()));
    p
}

/// Asks now, whatever the clock says.
pub fn again(s: &mut App, block: u64, name: &str) {
    if let Some(f) = s.dash.feeds.get_mut(&(block, name.to_owned())) { (f.soon, f.wait, f.fails, f.stop) = (true, 0, 0, None) }
}

pub fn renew(s: &mut App, block: u64) {
    for (k, f) in &mut s.dash.feeds {
        if k.0 == block { (f.soon, f.wait, f.fails) = (true, 0, 0) }
    }
    s.dash.tasks = None;
}

/// After a key or a sign-in is there, everything that waited for it.
fn retry(s: &mut App) {
    for f in s.dash.feeds.values_mut().filter(|f| matches!(f.stop, Some(Stop::Key { .. } | Stop::SignIn))) { (f.soon, f.wait, f.fails, f.stop) = (true, 0, 0, None) }
}

// What a dashboard is drawn with.

pub fn seen(s: &App, note: u64, block: u64, a: &Ask) -> Seen {
    let key = (block, a.name.clone());
    if a.of.url().is_none() { return Seen { stand: Stand::Fine, at: None, theirs: false, busy: false } }
    let f = s.dash.feeds.get(&key).filter(|f| f.said == a.said);
    let own = f.and_then(|f| f.got.as_ref()).map(|g| g.0);
    let other = kept(s, note, &key).map(|x| x.0);
    let at = own.max(other);
    let stand = if !may(s, note, a, false) { Stand::Allow } else { match f { Some(Feed { stop: Some(x), .. }) => Stand::Stop(x.clone()), _ if at.is_none() => Stand::Waits, _ => Stand::Fine } };
    Seen { stand, at, theirs: other > own, busy: f.is_some_and(|f| f.busy) }
}

/// The values for each place, in the order of `asks`.
pub fn data(s: &App, note: u64, block: u64, p: &Plan) -> Vec<V> {
    p.asks.iter().map(|a| match &a.of {
        Of::Is(v) => v.clone(),
        Of::Notes(f) => notes(s, note, f.as_deref()),
        Of::Tasks(f) => tasks(s, f.as_deref()),
        Of::Table => table(s, block),
        Of::Web(_) | Of::Mcp(_) => {
            let key = (block, a.name.clone());
            let own = s.dash.feeds.get(&key).filter(|f| f.said == a.said).and_then(|f| f.got.as_ref());
            match kept(s, note, &key) {
                Some((at, c)) if own.is_none_or(|o| at > o.0) => c.data.get("is").and_then(|v| rune_json::parse_owned(v).ok()).map(|v| V::of(&v)).unwrap_or_default(),
                _ => own.map(|o| o.1.clone()).unwrap_or_default(),
            }
        }
    }).collect()
}

fn iso(day: i64) -> String {
    let (y, m, d) = when::date(day);
    format!("{y:04}-{m:02}-{d:02}")
}

/// A folder by its name, or by the names on the way to it with a slash between them. In the space of the note first.
fn folder(s: &App, name: &str) -> Option<u64> {
    let want: Vec<&str> = name.split('/').map(str::trim).collect();
    let fits = |id: u64| {
        let mut at = Some(id);
        want.iter().rev().all(|w| { let Some(f) = at.and_then(|i| s.folder(i)) else { return false }; at = f.parent; f.name.trim().eq_ignore_ascii_case(w) || f.name.trim().to_lowercase() == w.to_lowercase() })
    };
    let space = s.open.as_ref().and_then(|h| h.space);
    let mut all: Vec<&crate::store::Folder> = s.folders.iter().filter(|f| fits(f.id)).collect();
    all.sort_by_key(|f| f.space != space);
    all.first().map(|f| f.id)
}

fn notes(s: &App, own: u64, of: Option<&str>) -> V {
    let f = match of { Some(n) => match folder(s, n) { Some(f) => Some(f), None => return V::List(Rc::default()) }, None => None };
    let space = s.open.as_ref().and_then(|h| h.space);
    let day = |t: i64| V::text(iso((t + s.offset).div_euclid(86_400)));
    let mut all: Vec<&crate::store::Head> = s.notes_in(f).filter(|h| h.id != own && (f.is_some() || h.space == space)).collect();
    all.sort_by_key(|h| std::cmp::Reverse(h.edited));
    V::List(Rc::new(all.into_iter().take(5000).map(|h| {
        let place = h.folder.and_then(|f| s.folder(f));
        let status = h.status.as_deref().and_then(|id| s.columns(h.folder).iter().find(|c| c.id == id)).map(|c| c.name.clone()).unwrap_or_default();
        V::Map(Rc::new(vec![("title".into(), V::text(crate::library::title(h))), ("folder".into(), V::text(place.map_or("Inbox", |f| f.name.as_str()))), ("status".into(), if status.is_empty() { V::Nil } else { V::text(status) }),
            ("date".into(), crate::event::next(s, h).map_or(V::Nil, |d| V::text(iso(d.day)))),
            ("ends".into(), crate::event::next(s, h).and_then(|d| h.times.end(d)).map_or(V::Nil, |d| V::text(iso(d.day)))), ("repeats".into(), h.times.every.map_or(V::Nil, |e| V::text(crate::times::small(&e.words())))), ("tags".into(), V::List(Rc::new(h.tags.iter().map(V::text).collect()))),
            ("people".into(), V::List(Rc::new(h.people.iter().map(|g| V::text(s.called(g.who))).collect()))),
            ("created".into(), day(h.created)), ("edited".into(), day(h.edited)), ("preview".into(), V::text(&h.preview)), ("link".into(), V::text(crate::links::address(h.id)))]))
    }).collect()))
}

fn tasks(s: &App, of: Option<&str>) -> V {
    let f = match of { Some(n) => match folder(s, n) { Some(f) => Some(f), None => return V::List(Rc::default()) }, None => None };
    let within: HashSet<u64> = s.notes_in(f).map(|h| h.id).collect();
    let space = s.open.as_ref().and_then(|h| h.space);
    let all = &s.apps.tasks.all;
    let done = crate::apps::tasks::done(all, s.wall());
    let today = when::today(s.offset);
    V::List(Rc::new(all.iter().zip(done).filter(|(t, _)| within.contains(&t.note) && !t.data.text.trim().is_empty()).filter_map(|(t, done)| {
        let h = s.note(t.note).filter(|h| f.is_some() || h.space == space)?;
        let p: plan::Plan = crate::apps::tasks::plan_in(t.data.kind);
        let day = p.day.map(i64::from);
        Some(V::Map(Rc::new(vec![("text".into(), V::text(t.data.text.trim())), ("done".into(), V::Bool(done)), ("date".into(), day.map_or(V::Nil, |d| V::text(iso(d)))), ("late".into(), V::Bool(!done && day.is_some_and(|d| d < today))),
            ("note".into(), V::text(crate::library::title(h))), ("folder".into(), V::text(h.folder.and_then(|f| s.folder(f)).map_or("Inbox", |f| f.name.as_str()))), ("link".into(), V::text(crate::links::address(h.id)))])))
    }).collect()))
}

/// The table nearest above it in the note, or below when there is none. Its first row has the names.
fn table(s: &App, block: u64) -> V {
    let all = s.doc.blocks();
    let i = if block == DRAFT { window::place(s).and_then(|id| s.doc.find(id)).unwrap_or(all.len()) } else { s.doc.find(block).unwrap_or(all.len()) };
    let is = |b: &Block| matches!(b.kind, Kind::Cell(_));
    let Some(at) = all[..i.min(all.len())].iter().rposition(is).or_else(|| all[i.min(all.len())..].iter().position(is).map(|j| i + j)) else { return V::Nil };
    let Some(t) = s.doc.table(at) else { return V::Nil };
    let words = |i: usize| all.get(i).map_or("", |b| b.edit.text.trim());
    let value = |w: &str| {
        // As somebody writes it in a table: $1,200 and 45 % are numbers.
        let n: String = w.chars().filter(|c| !matches!(c, '$' | '\u{20ac}' | '\u{a3}' | ' ' | '\u{a0}')).collect();
        let is = n.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '.')) && n.trim_end_matches('%').chars().all(|c| c.is_ascii_digit() || matches!(c, '-' | '.' | ','));
        V::text(&n).num().filter(|_| is && !crate::dash::run::is_day(&n)).map_or_else(|| if w.is_empty() { V::Nil } else { V::text(w) }, V::Num)
    };
    let cell = |r: usize, c: usize| words(t.at + r * t.cols + c);
    if t.side {
        // Facts: each line is a name and what it is.
        return V::Map(Rc::new((0..t.rows).map(|r| (cell(r, 0).to_owned(), value(cell(r, 1)))).filter(|x| !x.0.is_empty()).collect()));
    }
    let heads: Vec<String> = (0..t.cols).map(|c| match cell(0, c) { "" => format!("column {}", c + 1), h => h.to_owned() }).collect();
    V::List(Rc::new((1..t.rows).filter(|r| (0..t.cols).any(|c| !cell(*r, c).is_empty())).map(|r| V::Map(Rc::new(heads.iter().enumerate().map(|(c, h)| (h.clone(), value(cell(r, c)))).collect()))).collect()))
}

// Asking.

pub(super) fn work(s: &App, f: impl FnOnce(&dyn Fn(News)) + Send + 'static) {
    let (tell, wake) = (s.dash.news.0.clone(), s.saver.waker());
    let _ = std::thread::Builder::new().name("dashboard".into()).spawn(move || f(&|n| {
        let _ = tell.send(n);
        if let Some(w) = &wake { w() }
    }));
}

/// The dashboards on the screen: of the open note, and the one in the window.
fn shown(s: &App) -> Vec<(u64, u64, Shared)> {
    let mut out = Vec::new();
    if let Some(t) = window::draft(s) { out.push((DRAFT, DRAFT, plan_of(s, DRAFT, t))) }
    if let Some(h) = s.open.as_ref().filter(|h| s.in_notes() && !s.aside() && h.trashed.is_none()) {
        out.extend(s.doc.blocks().iter().filter(|b| b.kind == Kind::Dash).map(|b| (h.id, b.id, plan_of(s, b.id, &b.edit.text))));
    }
    out
}

pub fn poll(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    if s.is_client() { return false }
    let mut new = false;
    while let Ok(n) = s.dash.news.1.try_recv() {
        new = true;
        heard(s, n, tx);
    }
    super::hand::poll(s, clock, tx);
    let all = shown(s);
    if all.is_empty() { return new }
    load(s);
    let now = when::now();
    let mut next: Option<i64> = None;
    for (note, block, p) in all {
        let Ok(p) = p.as_ref() else { continue };
        if p.asks.iter().any(|a| matches!(a.of, Of::Tasks(_))) && s.dash.tasks != Some(note) {
            s.dash.tasks = Some(note);
            s.ask_tasks();
        }
        for a in p.asks.iter().filter(|a| a.of.url().is_some()) {
            let key = (block, a.name.clone());
            if !may(s, note, a, false) { continue }
            let from = kept(s, note, &key).map_or(0, |k| k.0);
            let f = s.dash.feeds.entry(key.clone()).or_default();
            if f.said != a.said { *f = Feed { said: a.said.clone(), ..Feed::default() } }
            if f.busy || !f.soon && matches!(f.stop, Some(Stop::Key { .. } | Stop::SignIn | Stop::Changes(_))) { continue }
            // What another device just got is as good.
            let have = f.got.as_ref().map_or(0, |g| g.0).max(if f.tried == 0 && f.fails == 0 && f.stop.is_none() { from.min(now) } else { 0 });
            let due = if f.soon { 0 } else if f.wait > 0 { f.wait } else if f.tried == 0 && block == DRAFT { 0 } else { have.max(f.tried) + p.every };
            if due > now {
                next = Some(next.map_or(due, |n| n.min(due)));
                continue;
            }
            (f.busy, f.tried, f.wait, f.soon) = (true, now, 0, false);
            new = true;
            start(s, note, key, a.clone());
        }
    }
    if let Some(n) = next { tx.wake_at(clock + (n - now).max(1) as f64) }
    new
}

fn start(s: &App, note: u64, key: Key, a: Ask) {
    let (near, today, changes) = (s.dash.near, when::today(s.offset), may(s, note, &a, true));
    let said = a.said.clone();
    let filled = |x: &str, coded| board::filled(x, today, coded).map_err(|w| Stop::Wrong(w.why));
    match a.of {
        Of::Web(w) => {
            let made = (|| Ok(Call { url: filled(&w.url, true)?, post: w.post, headers: w.headers.iter().map(|(k, v)| Ok((k.clone(), filled(v, false)?))).collect::<Result<_, Stop>>()?, body: filled(&w.body, false)?.into_bytes() }))();
            work(s, move |tell| {
                let got = made.and_then(|c| {
                    let k = keys::read(&keys::name(board::host(&c.url), &a.account)).map_err(Stop::Wrong)?;
                    web::get(c, &w.key, k.as_deref(), near)
                });
                tell(News::Got { key, said, got });
            });
        }
        Of::Mcp(t) => {
            let args = (|| {
                if !t.json.is_empty() { return rune_json::parse_owned(&filled(&t.json, false)?).map_err(|_| Stop::Wrong("What is given to the tool isn\u{2019}t JSON.".into())) }
                let mut r = Run::new(0.0);
                r.today = today;
                Ok(Value::from(t.args.iter().map(|(k, e)| Ok((k.clone(), board::json(&r.word(e).map_err(|w| Stop::Wrong(w.why))?)))).collect::<Result<Vec<_>, Stop>>()?))
            })();
            work(s, move |tell| {
                let got = args.and_then(|args| {
                    let mut c = Talk::open(&t.url, &a.account, t.key.clone(), near)?;
                    if !changes {
                        let all = c.tools()?;
                        match all.iter().find(|x| x.name == t.name) {
                            None => return Err(Stop::Wrong(super::run::near(&t.name, &all.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), "among its tools"))),
                            Some(x) if !x.reads => return Err(Stop::Changes(x.title.clone())),
                            _ => {}
                        }
                    }
                    c.call(&t.name, args)
                });
                tell(News::Got { key, said, got });
            });
        }
        _ => {}
    }
}

fn heard(s: &mut App, n: News, tx: &mut Tx) {
    let now = when::now();
    match n {
        News::Hand(d) => super::hand::done(s, d, tx),
        News::Got { key, said, got } => {
            let Some(f) = s.dash.feeds.get_mut(&key).filter(|f| f.said == said) else { return };
            f.busy = false;
            match got {
                Ok(v) => {
                    let v = V::of(&v);
                    (f.got, f.stop, f.fails) = (Some((now, v.clone())), None, 0);
                    if key.0 == DRAFT { return window::got(s, &key.1, tx) }
                    let Some(note) = s.open.as_ref().map(|h| h.id).filter(|_| s.doc.get(key.0).is_some()) else { return };
                    let Some(text) = source(s, key.0) else { return };
                    if let Ok(p) = plan_of(s, key.0, &text).as_ref() {
                        let v = slim(&v, p);
                        keep(s, note, &key, now, &v);
                        tidy(s, note);
                    }
                }
                Err(e) => {
                    f.fails += 1;
                    let rest = match &e { Stop::Busy(Some(n)) => (*n).clamp(5, 3600), _ => (30 << f.fails.min(6)).min(1800) };
                    f.wait = now + rest;
                    f.stop = Some(e);
                }
            }
        }
        News::Show(url) => {
            let far = board::host(&url).to_owned();
            let near = s.dash.signing.as_ref().is_some_and(|x| crate::leave::belongs(&far, board::host(&x.0)));
            s.dash.page = url;
            s.dash.far = (!near).then_some(far);
            if near { show(s, tx) }
        }
        News::Signed { url, how } => {
            if s.dash.signing.as_ref().is_some_and(|x| x.0 == url) { (s.dash.signing, s.dash.far) = (None, None) }
            match how {
                Ok(()) => {
                    s.say(format!("Connected to {}", board::host(&url)), None, tx);
                    retry(s);
                    window::signed(s, &url);
                }
                // Somebody changed their mind.
                Err(Stop::SignIn) => {}
                Err(e) => s.say(words(&e, board::host(&url)), None, tx),
            }
        }
        News::Tools { url, how } => window::tools(s, &url, how),
        News::Kept { name, how } => match how {
            Ok(()) => {
                retry(s);
                window::kept(s, &name, tx);
                crate::plug::has_key(s, &name, tx);
            }
            Err(e) => window::not_kept(s, e),
        },
        News::Names(all) => window::names(s, all),
    }
}

/// What somebody reads when there is no data.
pub fn words(e: &Stop, host: &str) -> String {
    match e {
        Stop::Wrong(w) => w.clone(),
        Stop::Key { had: false } => format!("{host} needs a key."),
        Stop::Key { had: true } => format!("{host} doesn\u{2019}t accept the key on this device."),
        Stop::SignIn => format!("Sign in to {host} to see this."),
        Stop::Changes(t) => format!("\u{201c}{t}\u{201d} may change something at {host}. Only allow it if you know that it doesn\u{2019}t, or that it should."),
        Stop::Busy(_) => format!("{host} is busy. Sandstone tries again soon."),
    }
}

fn show(s: &mut App, tx: &mut Tx) {
    s.dash.far = None;
    if tx.open_url_redacted(&s.dash.page).is_err() {
        if let Some((_, stop)) = s.dash.signing.take() { stop.store(true, Ordering::Relaxed) }
        s.say("The browser could not be opened", None, tx);
    }
}

/// Opens the browser to sign in, or the same page once more.
pub fn connect(s: &mut App, url: &str, tx: &mut Tx) {
    if s.dash.signing.as_ref().is_some_and(|x| x.0 == url) && !s.dash.page.is_empty() { return show(s, tx) }
    s.dash.page.clear();
    s.dash.far = None;
    if let Some((_, stop)) = s.dash.signing.take() { stop.store(true, Ordering::Relaxed) }
    let stop = Arc::new(AtomicBool::new(false));
    s.dash.signing = Some((url.to_owned(), stop.clone()));
    let (url, near) = (url.to_owned(), s.dash.near);
    work(s, move |tell| {
        let how = sign::enter(&url, near, &stop, |page| tell(News::Show(page)));
        tell(News::Signed { url, how });
    });
}

pub fn put_key(s: &App, name: String, secret: String) {
    work(s, move |tell| {
        let how = keys::write(&name, &secret);
        tell(News::Kept { name, how });
    });
}

pub fn drop_key(s: &App, name: String) {
    work(s, move |tell| {
        let how = keys::delete(&name).and_then(|()| keys::list());
        tell(News::Names(how));
    });
}

pub fn ask_names(s: &App) {
    work(s, move |tell| tell(News::Names(keys::list())));
}

/// Which tools a server has, for the window.
pub fn ask_tools(s: &App, url: String, how: Option<board::How>, account: String) {
    let near = s.dash.near;
    work(s, move |tell| {
        let got = Talk::open(&url, &account, how, near).and_then(|mut c| c.tools());
        tell(News::Tools { url, how: got });
    });
}
