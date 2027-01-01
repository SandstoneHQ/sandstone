//! What a change is made of. Each part says what was there and what is there now, so it can be shown before it
//! happens, kept, and turned back later, also when somebody has changed other things since.

use std::collections::{HashMap, HashSet};

use rune::Tx;
use rune_json::{Value, json};

use super::{Door, Level};
use crate::app::App;
use crate::apps::{Place, canvas};
use crate::apps::canvas::{Canvas, Thing};
use crate::doc::{Data, Doc, Kind};
use crate::library::{Undo, title};
use crate::project::Health;
use crate::stage::{self, Column, Stage};
use crate::store::{self, Back, Folder, Given, Head, Save, Write};
use crate::when::{self, Date};
use crate::times::Times;
use crate::{editor, past, spaces};

/// Where a note is and what is on it, without its words.
#[derive(Clone, Debug, PartialEq)]
pub struct Fit {
    pub at: Place,
    pub pinned: bool,
    pub trashed: Option<i64>,
    pub tags: Vec<String>,
    pub people: Vec<Given>,
    pub date: Option<Date>,
    /// How long it goes on from there, and how it comes back.
    pub times: Times,
    pub status: Option<String>,
    pub place: f64,
    /// Of a person: how to reach them.
    pub card: Option<crate::who::Card>,
}

impl Fit {
    pub fn of(h: &Head) -> Fit {
        Fit { at: (h.space, h.folder), pinned: h.pinned, trashed: h.trashed, tags: h.tags.clone(), people: h.people.clone(), date: h.date, times: h.times.clone(), status: h.status.clone(), place: h.place, card: h.card.as_deref().cloned() }
    }

    /// Makes `h` as `to` is, where it still is as `self` is. False when something else was there.
    fn turn(&self, to: &Fit, h: &mut Head, folders: &HashSet<u64>) -> bool {
        let mut all = true;
        if self.at != to.at {
            if (h.space, h.folder) == self.at && to.at.1.is_none_or(|f| folders.contains(&f)) { (h.space, h.folder) = to.at } else { all = false }
        }
        if self.trashed.is_some() != to.trashed.is_some() {
            if h.trashed.is_some() == self.trashed.is_some() { h.trashed = to.trashed } else { all = false }
        }
        if self.pinned != to.pinned { h.pinned = to.pinned }
        if self.date != to.date {
            if h.date == self.date { h.date = to.date } else { all = false }
        }
        if self.times != to.times {
            if h.times == self.times { h.times = to.times.clone() } else { all = false }
        }
        if (&self.status, self.place) != (&to.status, to.place) {
            if h.status == self.status { (h.status, h.place) = (to.status.clone(), to.place) } else { all = false }
        }
        if self.card != to.card {
            if h.card.as_deref() == self.card.as_ref() { h.card = to.card.clone().map(Box::new) } else { all = false }
        }
        h.tags.retain(|t| !self.tags.contains(t) || to.tags.contains(t));
        for t in to.tags.iter().filter(|t| !self.tags.contains(t)) {
            if !h.tags.contains(t) { h.tags.push(t.clone()) }
        }
        let has = |all: &[Given], p: &Given| all.iter().any(|x| x.who == p.who);
        h.people.retain(|p| !has(&self.people, p) || has(&to.people, p));
        for p in to.people.iter().filter(|p| !has(&self.people, p)) {
            if !has(&h.people, p) { h.people.push(*p) }
        }
        all
    }

    fn write(&self) -> Value {
        json!({
            "space": self.at.0.map_or(Value::Null, hex), "folder": self.at.1.map_or(Value::Null, hex), "pinned": self.pinned,
            "trashed": self.trashed.map_or(Value::Null, Value::from), "tags": self.tags.join(" "), "people": crate::store::together(&self.people),
            "day": self.date.map_or(Value::Null, |d| Value::from(d.day)), "minute": self.date.and_then(|d| d.minute).map_or(Value::Null, |m| Value::from(i64::from(m))),
            "times": self.times.write().map_or(Value::Null, Value::from),
            "status": self.status.as_deref().map_or(Value::Null, Value::from), "place": self.place, "card": self.card.as_ref().map_or(Value::Null, |c| Value::from(c.write()))
        })
    }

    fn read(v: &Value) -> Option<Fit> {
        Some(Fit {
            at: (id(v, "space"), id(v, "folder")),
            pinned: v.get("pinned")?.as_bool()?,
            trashed: v.get("trashed").and_then(|x| x.as_i64()),
            people: word(v, "people").map(|p| crate::store::given(&p)).unwrap_or_default(),
            tags: word(v, "tags")?.split(' ').filter(|t| !t.is_empty()).map(str::to_owned).collect(),
            date: v.get("day").and_then(|x| x.as_i64()).map(|day| Date { day, minute: v.get("minute").and_then(|x| x.as_i64()).map(|m| m as u16) }),
            times: word(v, "times").map(Times::read).unwrap_or_default(),
            status: word(v, "status").map(str::to_owned),
            place: v.get("place").and_then(Value::as_f64)?,
            card: word(v, "card").map(crate::who::Card::read),
        })
    }
}

/// A block that changed, came or went.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    /// The block before it, for one that has to be put in.
    pub after: Option<u64>,
    pub was: Option<Data>,
    pub now: Option<Data>,
}

#[derive(Clone, Debug)]
pub enum Op {
    Head { id: u64, was: Fit, now: Fit },
    Text { id: u64, steps: Vec<Step> },
    /// A note that wasn't there. It is taken back by moving it to the Trash.
    New { head: Box<Head>, blocks: Vec<Data> },
    Folder { folder: Folder, on: bool },
    Columns { folder: u64, was: Option<Vec<Column>>, now: Option<Vec<Column>> },
    /// Whether a folder has a project page and how it goes, and the day it is due.
    Project { folder: u64, was: (Option<Health>, Option<i32>), now: (Option<Health>, Option<i32>) },
    Canvas { canvas: Canvas, on: bool },
    /// Only things that came, changed or went.
    Things { canvas: u64, was: Vec<Thing>, now: Vec<Thing> },
}

/// A line of the card that asks.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// Something, and what becomes of it.
    Row(String, String),
    /// A card that goes from one column to another.
    Card(String, Option<Stage>, Stage, String),
    Added(String),
    Gone(String),
    /// So many more like these.
    More(usize),
}

/// A change before it happens.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// "move 3 cards"
    pub wants: String,
    /// "Moved 3 cards to Review"
    pub did: String,
    /// What the agent said about it.
    pub why: String,
    pub spots: Vec<Place>,
    pub show: Vec<Line>,
    pub ops: Vec<Op>,
    /// The answer for the agent.
    pub says: String,
}

impl Plan {
    /// What somebody said yes to. The same change planned again a moment later looks the same.
    pub fn looks(&self) -> (String, Vec<Line>, Vec<Place>) {
        (self.wants.clone(), self.show.clone(), self.spots.clone())
    }
}

/// The words of closed notes, and when they were last edited.
pub type Rows = HashMap<u64, (i64, Vec<(Data, f64)>)>;

/// Reads the notes whose words will change. Call it off the window's thread.
pub fn rows(door: &Door, ids: Vec<u64>) -> Result<Rows, String> {
    let closed = door.app(move |s, _| {
        s.save_now();
        let open = s.open.as_ref().map(|h| h.id);
        s.notes.iter().filter(|h| ids.contains(&h.id) && Some(h.id) != open).map(|h| (h.id, h.edited)).collect::<Vec<_>>()
    })?;
    closed.into_iter().map(|(id, edited)| Ok((id, (edited, door.hand.load(id)?)))).collect()
}

/// The blocks with these steps made, and how many of them no longer fit.
pub fn turned(now: Vec<Data>, steps: &[Step]) -> (Vec<Data>, usize) {
    let mut left = 0;
    let by: HashMap<u64, &Step> = steps.iter().filter_map(|s| Some((s.was.as_ref()?.id, s))).collect();
    let mut out: Vec<Data> = Vec::with_capacity(now.len());
    for d in now {
        match by.get(&d.id) {
            Some(s) if s.was.as_ref().is_some_and(|w| alike(w, &d)) => out.extend(s.now.clone()),
            Some(_) => {
                left += 1;
                out.push(d);
            }
            None => out.push(d),
        }
    }
    left += by.keys().filter(|id| steps.iter().any(|s| s.was.as_ref().is_some_and(|w| w.id == **id) && s.now.is_some()) && !out.iter().any(|d| d.id == **id)).count();
    for s in steps.iter().filter(|s| s.was.is_none()) {
        let Some(d) = &s.now else { continue };
        if out.iter().any(|x| x.id == d.id) {
            continue;
        }
        // At the end when the one before it has gone since.
        let at = s.after.map_or(0, |a| out.iter().position(|x| x.id == a).map_or(out.len(), |i| i + 1));
        out.insert(at, d.clone());
    }
    (out, left)
}

/// The same words with the same marks, whatever order those are kept in.
pub fn alike(a: &Data, b: &Data) -> bool {
    let marks = |d: &Data| {
        let mut m: Vec<_> = d.marks.iter().map(|m| (m.start, m.end, format!("{:?}", m.mark))).collect();
        m.sort();
        m
    };
    a.kind == b.kind && a.text == b.text && (a.marks == b.marks || marks(a) == marks(b))
}

/// Something is no longer as it was when the change was planned.
pub struct Stale;

/// Makes the changes. With `strict` all of them or none, and otherwise those that still fit: it gives how many did not.
pub fn apply(s: &mut App, ops: &[Op], mut rows: Rows, strict: bool, tx: &mut Tx) -> Result<usize, Stale> {
    let mut left = 0;
    let folders: HashSet<u64> = s.folders.iter().map(|f| f.id).collect();
    s.save_now();
    if let Some(open) = s.open.as_ref().map(|h| h.id).filter(|id| s.past.is_some() && ops.iter().any(|o| matches!(o, Op::Text { id: x, .. } if x == id))) {
        debug_assert!(s.note(open).is_some());
        past::close(s, tx);
    }
    // The words first: they are what may not fit.
    let mut texts: Vec<(u64, Vec<Data>)> = Vec::new();
    for o in ops {
        match o {
            Op::Text { id, steps } => {
                if s.is_loading(*id) {
                    return Err(Stale);
                }
                let now = if s.open.as_ref().is_some_and(|h| h.id == *id) {
                    s.doc.data()
                } else {
                    let Some(h) = s.note(*id) else { if strict { return Err(Stale) } else { left += 1; continue } };
                    let Some((edited, blocks)) = rows.get(id) else { return Err(Stale) };
                    if h.edited != *edited {
                        return Err(Stale);
                    }
                    blocks.iter().map(|r| r.0.clone()).collect()
                };
                let (new, n) = turned(now, steps);
                left += n;
                texts.push((*id, new));
            }
            Op::Head { id, was, .. } if strict && s.note(*id).is_none_or(|h| Fit::of(h) != *was) => return Err(Stale),
            _ => {}
        }
    }
    if strict && left > 0 {
        return Err(Stale);
    }
    let heads: HashMap<u64, (&Fit, &Fit)> = ops.iter().filter_map(|o| if let Op::Head { id, was, now } = o { Some((*id, (was, now))) } else { None }).collect();
    // Folders that come are there before what goes into them.
    let mut known = folders;
    for o in ops {
        match o {
            Op::Folder { folder, on: true } if !known.contains(&folder.id) => {
                known.insert(folder.id);
                s.saver.write(Write::Folder(folder.clone()));
                s.folders.push(folder.clone());
                s.sort_folders();
            }
            Op::Columns { folder, now, .. } => s.change_folder(*folder, |f| f.columns = now.clone()),
            // What somebody chose since then stays.
            Op::Project { folder, was, now } => match s.folder(*folder).map(|f| (f.project, f.due)) {
                Some(x) if x == *was => s.change_folder(*folder, |f| (f.project, f.due) = *now),
                Some(x) if x == *now => {}
                _ if strict => return Err(Stale),
                _ => left += 1,
            },
            _ => {}
        }
    }
    if !heads.is_empty() {
        let missed = std::cell::Cell::new(heads.len());
        s.place_many(|h| heads.contains_key(&h.id), |h| {
            let (was, now) = heads[&h.id];
            if was.turn(now, h, &known) { missed.set(missed.get() - 1) }
        });
        left += missed.get();
        if s.open.as_ref().is_some_and(|h| h.trashed.is_some() && heads.contains_key(&h.id)) && s.scope != crate::library::Scope::Trash {
            s.close_note();
        }
    }
    for (id, new) in texts {
        write(s, id, new, rows.remove(&id).map(|r| r.1), tx);
    }
    for o in ops {
        match o {
            Op::New { head, blocks } => {
                let mut doc = Doc::new(blocks.clone());
                let mut head = (**head).clone();
                (head.title, head.preview, head.picture) = (doc.title().to_owned(), doc.preview(), doc.picture());
                s.notes.insert(0, head.clone());
                s.saver.save(Save { head, changes: doc.take_changes() });
            }
            Op::Folder { folder, on: false } => {
                let used = s.notes.iter().any(|h| h.folder == Some(folder.id) && h.trashed.is_none()) || s.folders.iter().any(|f| f.parent == Some(folder.id)) || s.canvases_of(folder.id).next().is_some();
                if used { left += 1 } else { s.drop_empty_folder(folder.id) }
            }
            Op::Canvas { canvas, on: true } => {
                if s.apps.canvas.all.iter().all(|c| c.id != canvas.id) {
                    s.saver.write(Write::Canvas(canvas.clone()));
                    s.apps.canvas.all.push(canvas.clone());
                }
            }
            Op::Things { canvas, was, now } => canvas::from_agent(s, *canvas, was, now),
            _ => {}
        }
    }
    for o in ops {
        if let Op::Canvas { canvas, on: false } = o {
            canvas::drop_if_empty(s, canvas.id);
        }
    }
    s.saver.index();
    s.relist();
    Ok(left)
}

/// Gives a note other words. What it said before is kept as an older version.
fn write(s: &mut App, id: u64, new: Vec<Data>, rows: Option<Vec<(Data, f64)>>, tx: &mut Tx) {
    s.saver.write(Write::Keep(id));
    if s.open.as_ref().is_some_and(|h| h.id == id) {
        if s.doc.merge(new, tx.clock()) {
            editor::after(s, s.doc.focus(), tx);
            s.save_now();
        }
        return;
    }
    let Some(i) = s.notes.iter().position(|h| h.id == id) else { return };
    let mut doc = Doc::load(rows.unwrap_or_default());
    if !doc.merge(new, 0.0) {
        return;
    }
    let mut head = s.notes.remove(i);
    (head.title, head.preview, head.picture, head.edited) = (doc.title().to_owned(), doc.preview(), doc.picture(), when::now());
    s.notes.insert(0, head.clone());
    s.saver.save(Save { head, changes: doc.take_changes() });
}

// Turning back.

impl Op {
    fn at_home(mut self, own: spaces::Id) -> Op {
        let fix = |x: &mut spaces::Id| if x.is_some() && *x == own { *x = None };
        match &mut self {
            Op::Head { was, now, .. } => [was, now].into_iter().for_each(|f| fix(&mut f.at.0)),
            Op::Folder { folder, .. } => fix(&mut folder.space),
            Op::Canvas { canvas, .. } => fix(&mut canvas.space),
            Op::New { head, .. } => fix(&mut head.space),
            Op::Text { .. } | Op::Columns { .. } | Op::Project { .. } | Op::Things { .. } => {}
        }
        self
    }

    /// The same the other way round. A note that came is moved to the Trash.
    fn back(self) -> Op {
        match self {
            Op::Head { id, was, now } => Op::Head { id, was: now, now: was },
            // Put in again in the order they had, after a block that is there by then.
            Op::Text { id, steps } => Op::Text { id, steps: steps.into_iter().map(|s| Step { after: s.after, was: s.now, now: s.was }).collect() },
            Op::New { head, .. } => {
                let was = Fit::of(&head);
                Op::Head { id: head.id, now: Fit { trashed: Some(when::now()), ..was.clone() }, was }
            }
            Op::Folder { folder, on } => Op::Folder { folder, on: !on },
            Op::Columns { folder, was, now } => Op::Columns { folder, was: now, now: was },
            Op::Project { folder, was, now } => Op::Project { folder, was: now, now: was },
            Op::Canvas { canvas, on } => Op::Canvas { canvas, on: !on },
            Op::Things { canvas, was, now } => Op::Things { canvas, was: now, now: was },
        }
    }
}

/// Two changes of one canvas, one after the other, as one. Beyond a size it isn't worth it.
pub fn together(a: (Vec<Thing>, Vec<Thing>), b: (&[Thing], &[Thing])) -> Option<(Vec<Thing>, Vec<Thing>)> {
    let ((mut was, now), (was2, now2)) = (a, b);
    if was.len() + now.len() + was2.len() + now2.len() > 400 { return None }
    let has = |l: &[Thing], id: u64| l.iter().any(|t| t.id == id);
    was.extend(was2.iter().filter(|t| !has(&now, t.id)).cloned().collect::<Vec<_>>().into_iter().filter(|t| !has(&was, t.id)).collect::<Vec<_>>());
    let mut out: Vec<Thing> = now.into_iter().filter(|t| !has(was2, t.id) && !has(now2, t.id)).collect();
    out.extend(now2.iter().cloned());
    Some((was, out))
}

/// What takes them back, to keep.
pub fn undo_of(ops: &[Op]) -> String {
    let back: Vec<Value> = ops.iter().rev().cloned().map(|o| o.back().write()).collect();
    rune_json::to_string(&Value::Array(back)).unwrap_or_default()
}

/// Whether taking this back moves notes only between places where that agent may change something. What takes the changes of an agent
/// elsewhere back was written on its machine. It could say that a private note was in a folder that it reads. When it was turned off since,
/// notes still go home to where nobody else is.
fn may_go(s: &App, who: &str, ops: &[Op]) -> bool {
    if !super::far::is(who) { return true }
    let level = |x: &super::Agent, (space, folder): Place| s.chosen_level(x, space, folder);
    // What it may do our server says, so the list of what this person let it into has to say it too.
    let own = s.me().and_then(|m| m.personal());
    let given = |a: &super::Agent, (space, folder): Place| a.there.as_ref().zip(space.map(|x| x as i64).or(own)).is_some_and(|(t, space)| {
        let around = folder.map(|f| s.path(f)).unwrap_or_default();
        s.sync.held.given.iter().any(|(who, at, what)| *who == t.item && *at == space && (*what == 0 || around.contains(&(*what as u64)) || folder == Some(*what as u64)))
    });
    let mine = |at: Place| s.agents.get(who).is_some_and(|a| level(a, at) >= Level::Ask && given(a, at));
    let alone = |id: u64, at: Place| at.0.is_none() && !s.is_shared(id, at.0, at.1) && s.agents.others.iter().all(|a| level(a, at) == Level::Off);
    ops.iter().all(|o| match o {
        Op::Head { id, was, now } if was.at != now.at => mine(was.at) && mine(now.at) || alone(*id, now.at),
        _ => true,
    })
}

/// Takes back what an agent did, or does it again. Call it off the window's thread.
pub fn turn_back(door: &Door, id: u64) -> Result<(), String> {
    let gone = "That is too long ago to undo";
    let text = door.hand.with(move |db| db.did_undo(id))?.ok_or(gone)?;
    let all = rune_json::parse_owned(&text).map_err(|e| e.to_string())?;
    let ops: Vec<Op> = all.as_array().unwrap_or_default().iter().map(Op::read).collect::<Option<_>>().ok_or(gone)?;
    // An agent elsewhere has a number for its person's Personal, and here it is the one without.
    let own = door.app(|s, _| s.me().and_then(|m| m.personal()))?.map(|x| x as u64);
    let ops: Vec<Op> = ops.into_iter().map(|o| o.at_home(own)).collect();
    let (who, moves) = (id, ops.clone());
    if !door.app(move |s, _| s.agents.did.iter().find(|d| d.id == who).is_none_or(|d| may_go(s, &d.who, &moves)))? {
        return Err("This would move notes to where that agent wasn\u{2019}t let in, so nothing was changed. Move them yourself if they belong there".into());
    }
    let texts: Vec<u64> = ops.iter().filter_map(|o| if let Op::Text { id, .. } = o { Some(*id) } else { None }).collect();
    for _ in 0..20 {
        let (rows, ops) = (rows(door, texts.clone())?, ops.clone());
        let done = door.app(move |s, tx| {
            let back = s.agents.did.iter().find(|d| d.id == id)?.back;
            if back == Back::None {
                return Some(());
            }
            let left = apply(s, &ops, rows, false, tx).ok()?;
            // From here on it goes the other way.
            let again = undo_of(&ops);
            let d = s.agents.did.iter_mut().find(|d| d.id == id)?;
            d.back = if back == Back::Can { Back::Undone } else { Back::Can };
            let d = d.clone();
            let mut words = d.words.chars();
            let words = words.next().map(|c| c.to_lowercase().collect::<String>() + words.as_str()).unwrap_or_default();
            let words = match (d.back, left) {
                (Back::Undone, 0) => format!("Undone: {words}"),
                (Back::Undone, _) => "Undone, but not where something changed since".to_owned(),
                _ => format!("Done again: {words}"),
            };
            s.saver.write(Write::Did(Box::new(store::Did { undo: Some(again), ..d })));
            s.say(words, Some(Undo::Agent(id)), tx);
            Some(())
        })?;
        if done.is_some() {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Err("That could not be undone. Try again in a moment".into())
}

// Keeping.

fn hex(id: u64) -> Value {
    Value::from(format!("{id:x}"))
}

fn id(v: &Value, k: &str) -> Option<u64> {
    u64::from_str_radix(v.get(k)?.as_str()?, 16).ok()
}

fn word<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k)?.as_str()
}

fn put_data(d: &Data) -> Value {
    let marks = store::write_marks_with(d, |_| Ok::<_, ()>(None)).unwrap_or_default();
    json!({ "id": hex(d.id), "kind": store::write_kind(d.kind), "text": d.text.as_str(), "marks": marks })
}

fn get_data(v: &Value) -> Option<Data> {
    let text = word(v, "text")?.to_owned();
    Some(Data { id: id(v, "id")?, kind: store::read_kind(word(v, "kind")?), marks: store::read_marks(word(v, "marks")?, &text), text })
}

fn put_things(all: &[Thing]) -> Value {
    Value::Array(all.iter().map(|t| json!({ "id": hex(t.id), "pos": t.pos, "is": t.write() })).collect())
}

fn get_things(v: Option<&Value>) -> Option<Vec<Thing>> {
    v?.as_array()?.iter().map(|t| Thing::read(id(t, "id")?, t.get("pos").and_then(Value::as_f64)?, word(t, "is")?)).collect()
}

impl Op {
    fn write(&self) -> Value {
        let project = |p: (Option<Health>, Option<i32>)| json!({ "is": p.0.map_or(Value::Null, |h| Value::from(h.write())), "due": p.1.map_or(Value::Null, |d| Value::from(i64::from(d))) });
        let columns = |c: &Option<Vec<Column>>| c.as_deref().map_or(Value::Null, |c| Value::from(stage::write(c)));
        match self {
            Op::Head { id, was, now } => json!({ "op": "head", "id": hex(*id), "was": was.write(), "now": now.write() }),
            Op::Text { id, steps } => {
                let steps = steps.iter().map(|s| {
                    let one = |d: &Option<Data>| d.as_ref().map_or(Value::Null, put_data);
                    json!({ "after": s.after.map_or(Value::Null, hex), "was": one(&s.was), "now": one(&s.now) })
                }).collect();
                json!({ "op": "text", "id": hex(*id), "steps": Value::Array(steps) })
            }
            // Never kept: it is turned into a note that goes to the Trash.
            Op::New { .. } => Value::Null,
            Op::Folder { folder: f, on } => json!({
                "op": "folder", "on": *on, "id": hex(f.id), "name": f.name.as_str(), "space": f.space.map_or(Value::Null, hex), "parent": f.parent.map_or(Value::Null, hex), "pos": f.pos,
                "columns": columns(&f.columns), "color": f.color.as_deref().map_or(Value::Null, Value::from), "project": project((f.project, f.due))
            }),
            Op::Project { folder, was, now } => json!({ "op": "project", "id": hex(*folder), "was": project(*was), "now": project(*now) }),
            Op::Columns { folder, was, now } => json!({ "op": "columns", "id": hex(*folder), "was": columns(was), "now": columns(now) }),
            Op::Canvas { canvas: c, on } => json!({ "op": "canvas", "on": *on, "id": hex(c.id), "name": c.name.as_str(), "space": c.space.map_or(Value::Null, hex), "folder": c.folder.map_or(Value::Null, hex), "pos": c.pos }),
            Op::Things { canvas, was, now } => json!({ "op": "things", "id": hex(*canvas), "was": put_things(was), "now": put_things(now) }),
        }
    }

    fn read(v: &Value) -> Option<Op> {
        let on = || v.get("on")?.as_bool();
        let pos = || v.get("pos").and_then(Value::as_f64);
        let columns = |k: &str| word(v, k).map(stage::read);
        let project = |k: &str| v.get(k).map_or((None, None), |p| (word(p, "is").map(Health::read), p.get("due").and_then(Value::as_i64).and_then(|d| i32::try_from(d).ok())));
        let of = id(v, "id")?;
        Some(match word(v, "op")? {
            "head" => Op::Head { id: of, was: Fit::read(v.get("was")?)?, now: Fit::read(v.get("now")?)? },
            "text" => Op::Text { id: of, steps: v.get("steps")?.as_array()?.iter().map(|s| {
                Some(Step { after: id(s, "after"), was: s.get("was").and_then(get_data), now: s.get("now").and_then(get_data) })
            }).collect::<Option<_>>()? },
            "folder" => Op::Folder { on: on()?, folder: Folder { id: of, name: word(v, "name")?.into(), space: id(v, "space"), parent: id(v, "parent"), pos: pos()?, color: word(v, "color").map(Into::into), columns: columns("columns"), section: false, project: project("project").0, due: project("project").1, templates: false } },
            "project" => Op::Project { folder: of, was: project("was"), now: project("now") },
            "columns" => Op::Columns { folder: of, was: columns("was"), now: columns("now") },
            "canvas" => Op::Canvas { on: on()?, canvas: Canvas { id: of, name: word(v, "name")?.into(), space: id(v, "space"), folder: id(v, "folder"), pos: pos()? } },
            "things" => Op::Things { canvas: of, was: get_things(v.get("was"))?, now: get_things(v.get("now"))? },
            _ => return None,
        })
    }
}

/// How a block looks on the card: its words, with the sign of what it is.
pub fn shown(d: &Data) -> String {
    let words = d.text.as_str();
    match d.kind {
        Kind::Bullet(_) => format!("\u{2022} {words}"),
        Kind::Todo { done, plan, .. } => format!("{} {words}{}", if done { "\u{2611}" } else { "\u{2610}" }, plan.said(done).map(|w| format!(" ({w})")).unwrap_or_default()),
        Kind::Rule => "\u{2014}\u{2014}\u{2014}".into(),
        Kind::Picture(_) if words.is_empty() => "A picture".into(),
        Kind::Inset(x) => x.words(None),
        Kind::Dash => format!("Dashboard: {}", crate::dash::title(words)),
        Kind::Plug => format!("A block of the plugin {}", crate::plug::title(None, words)),
        _ => words.to_owned(),
    }
}

pub fn name(h: &Head) -> String {
    title(h).to_owned()
}
