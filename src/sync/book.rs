//! What is on this device and what the server has, side by side in the same file as the notes.
//!
//! - `changed` has every item that was written here and that the server may not have yet. Triggers put it there, so no
//!   way of writing can forget to.
//! - `known` is each item as the server has it, without its words.
//! - `docs` is the document of each note and canvas, and how much of it the server has.
//! - `came` is what arrived and isn't in the notes yet. It is kept before anything else happens with it, together with
//!   how far this device got.
//!
//! Nothing is a list of steps to repeat. [`State::pack`] compares what is here with what the server has, whenever it
//! is asked, and says what is missing. So it doesn't matter when the app was closed or an answer got lost.
//!
//! The window's thread is the only one that knows what somebody is writing right now. What arrived is therefore
//! merged here ([`State::merge`]), shown there, and only then written ([`State::took`]). When something was written in
//! between, it is merged once more.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicI64, Ordering};

use loro::{ExportMode, LoroDoc, VersionVector};
use rune_json::{Value, json};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::shape::{self, Fact, Note, Row, Things};
use super::wire::{self, Data as Details, Me, Role, Say};
use crate::apps::canvas::{Canvas, Thing};
use crate::doc::{Data, Doc, Kind};
use crate::spaces::Space;
use crate::store::{self, Folder, Given, Head, Result};
use crate::who::Card;
use crate::{stage, when};

/// The tables of version 11.
pub const TABLES: &str = "
    CREATE TABLE sync (one INTEGER PRIMARY KEY CHECK (one = 1), live INTEGER NOT NULL, personal INTEGER, me TEXT, secret TEXT, turn INTEGER NOT NULL) STRICT;
    INSERT INTO sync VALUES (1, 0, NULL, NULL, NULL, 0);
    CREATE TABLE changed (item INTEGER PRIMARY KEY, kind TEXT NOT NULL, n INTEGER NOT NULL) STRICT;
    CREATE TABLE known (item INTEGER PRIMARY KEY, kind TEXT NOT NULL, space INTEGER NOT NULL, parent INTEGER NOT NULL, data TEXT NOT NULL, seq INTEGER NOT NULL) STRICT;
    CREATE INDEX known_in ON known(parent);
    CREATE TABLE docs (item INTEGER PRIMARY KEY, data BLOB NOT NULL, sent BLOB NOT NULL, v INTEGER NOT NULL) STRICT;
    CREATE TABLE came (n INTEGER PRIMARY KEY, item INTEGER NOT NULL, folder INTEGER NOT NULL, head TEXT NOT NULL, data BLOB NOT NULL) STRICT;
    CREATE INDEX came_for ON came(item);
    CREATE TABLE reached (space INTEGER PRIMARY KEY, seq INTEGER NOT NULL, let_in TEXT NOT NULL) STRICT;
    CREATE TABLE yields (item INTEGER PRIMARY KEY) STRICT;
    CREATE TABLE stored (file INTEGER NOT NULL, item INTEGER NOT NULL, PRIMARY KEY (file, item)) STRICT, WITHOUT ROWID;
    CREATE TABLE comments (id INTEGER PRIMARY KEY, note INTEGER NOT NULL, by_id INTEGER NOT NULL, at INTEGER NOT NULL, data TEXT NOT NULL) STRICT;
    CREATE INDEX comments_on ON comments(note);";

/// Every write to an item puts it in `changed`, while somebody is signed in. Each time it gets a number that was
/// never there before, so that an answer about an older change is never taken for one about this.
///
/// `kept` for what plugins keep, whose table came with version 21.
pub fn triggers(kept: bool) -> String {
    let mut out = String::new();
    let mut on = |table: &str, what: &str, item: &str, kind: &str| {
        let name = what.split(' ').next().unwrap_or_default().to_lowercase();
        out.push_str(&format!(
            "DROP TRIGGER IF EXISTS {table}_{name}_changed;
             CREATE TRIGGER {table}_{name}_changed AFTER {what} ON {table} WHEN (SELECT live FROM sync) BEGIN
               UPDATE sync SET turn = turn + 1;
               INSERT INTO changed (item, kind, n) VALUES ({item}, '{kind}', (SELECT turn FROM sync)) ON CONFLICT (item) DO UPDATE SET n = excluded.n;
             END;\n",
        ));
    };
    for (table, kind, columns) in [
        ("notes", "note", " OF created, edited, folder, pinned, trashed, tags, people, day, minute, status, place, space, card"), ("folders", "folder", ""), ("canvases", "canvas", ""), ("comments", "comment", ""), ("spaces", "space", ""), ("kept", "kept", ""),
    ].into_iter().filter(|t| kept || t.0 != "kept") {
        on(table, "INSERT", "NEW.id", kind);
        on(table, &format!("UPDATE{columns}"), "NEW.id", kind);
        on(table, "DELETE", "OLD.id", kind);
    }
    for (table, kind, column) in [("blocks", "note", "note"), ("things", "canvas", "canvas")] {
        on(table, "INSERT", &format!("NEW.{column}"), kind);
        on(table, "UPDATE", &format!("NEW.{column}"), kind);
        on(table, "DELETE", &format!("OLD.{column}"), kind);
    }
    out
}

/// An item without its words, as it is here or as the server has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub kind: String,
    pub space: i64,
    pub parent: i64,
    pub data: Details,
    pub seq: i64,
    /// How often it went to another space. Their numbers can't be compared, but this can.
    ///
    /// Below zero, the server lost this because it was put back from a backup, and has something older or nothing.
    /// `OURS` wins over what is in the backup, and `THEIRS` over nothing at all.
    pub moves: i64,
}

const OURS: i64 = -1;
const THEIRS: i64 = -2;

/// Something for the server.
#[derive(Clone, Debug)]
pub struct Out {
    pub item: i64,
    /// Which change of it this is, to know whether there was another one since.
    n: i64,
    pub what: Send,
    /// Nothing more of this item follows, so when it is taken all of it is there.
    last: bool,
}

#[derive(Clone, Debug)]
pub enum Send {
    /// Its details. The bytes are the whole message but for its number.
    Put { head: Value, now: Item },
    Gone { space: i64 },
    /// Changes of its words, and how far they go.
    Up { body: Vec<u8>, through: Vec<u8> },
    NewSpace { name: String, look: String },
    /// Its icon too.
    RenameSpace { name: String, look: String },
    DropSpace,
}

/// Something that arrived, as the app has it.
#[derive(Clone, Debug)]
pub enum Came {
    /// Its blocks too, when they were asked for.
    Note(Box<Head>, Option<Vec<(Data, f64)>>),
    NoNote(u64),
    /// And what was waiting for it: folders and notes that are in it.
    Folder(Folder, Vec<u64>, Vec<u64>),
    NoFolder(u64),
    Canvas(Canvas, Option<Vec<Thing>>),
    NoCanvas(u64),
    Space(Space),
    NoSpace(u64),
    Comment(Comment),
    NoComment(u64),
    Own(Own),
    NoOwn(u64),
    /// Somebody else did something in it since this person looked.
    Fresh(Fresh),
    Home(Home),
}

/// What was in a place that is gone, or that somebody can't see any more, and isn't on the server as it is here.
/// It goes to Personal, so that no words are ever lost.
#[derive(Clone, Debug, Default)]
pub struct Home {
    pub notes: Vec<u64>,
    pub folders: Vec<u64>,
    pub canvases: Vec<u64>,
    /// Notes and canvases that go on under another number, because the server still has the old one for others.
    pub again: Vec<(u64, u64)>,
}

/// What somebody says about a place in a note.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Own {
    pub id: u64,
    pub plugin: String,
    pub key: String,
    /// JSON.
    pub value: String,
    /// When it was written, in milliseconds. The later one counts when two devices made the same thing.
    pub at: i64,
}

pub const PUT_OWN: &str = "INSERT INTO kept (id, plugin, key, value, at) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT (id) DO UPDATE SET plugin = ?2, key = ?3, value = ?4, at = ?5";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Comment {
    pub id: u64,
    pub note: u64,
    /// Who wrote it, by their number. 0 is somebody on this device who isn't signed in.
    pub by: i64,
    pub at: i64,
    pub data: Details,
}

/// What was merged and waits until the window shows it.
struct Wait {
    /// The last of `came` that is in it.
    upto: i64,
    /// `None` when the item is gone.
    now: Option<Item>,
    doc: Option<Ready>,
    /// What was here is worth keeping as an older version.
    aside: bool,
    /// The folder it goes in, with what was changed here.
    parent: i64,
    space: i64,
}

struct Ready {
    doc: LoroDoc,
    sent: VersionVector,
    /// Which one of the disk it was made from.
    v: i64,
    is: Is,
}

#[derive(Clone)]
enum Is {
    Note(Box<Note>),
    Canvas(Things),
}

struct Held {
    item: i64,
    doc: LoroDoc,
    v: i64,
    is: Is,
}

pub struct State {
    /// The number of this run of the app in every document. Never used twice.
    peer: u64,
    /// The last few documents, as they are on the disk.
    held: Vec<Held>,
    waits: HashMap<i64, Wait>,
    /// What was sent and not answered yet.
    away: HashSet<i64>,
    /// What the server refused, as it was then. It is not sent again before it changes.
    refused: HashMap<i64, i64>,
    /// Those where the first part of what is away was refused, so that they count as changed when the rest is taken.
    missed: HashSet<i64>,
    /// Whether everything the server had to say was heard. Before that, a space that is gone may have notes that
    /// are only elsewhere now, so it waits.
    caught: bool,
    /// Whose device this is.
    own: i64,
    /// Something here has to be put together once more, though nothing arrived.
    lacks: bool,
    /// The server was put back from a backup since this device last heard of it.
    went_back: bool,
}

impl Default for State {
    fn default() -> State {
        State { peer: crate::doc::new_id(), held: Vec::new(), waits: HashMap::new(), away: HashSet::new(), refused: HashMap::new(), missed: HashSet::new(), caught: false, own: 0, lacks: false, went_back: false }
    }
}

fn why(e: impl std::fmt::Display) -> String {
    e.to_string()
}

const HELD: usize = 6;

// Reading what is here.

fn note_row(db: &Connection, id: i64) -> Result<Option<Note>> {
    let head = db.prepare_cached("SELECT created, edited, pinned, trashed, tags, day, minute, status, place, people, card FROM notes WHERE id = ?1").map_err(why)?.query_row([id], |r| {
        let mut n = Note::default();
        let mut put = |k: &str, f: Fact| drop(n.facts.insert(k.into(), f));
        put("created", Fact::N(r.get(0)?));
        put("edited", Fact::N(r.get(1)?));
        if r.get(2)? {
            put("pinned", Fact::Is(true));
        }
        if let Some(t) = r.get(3)? {
            put("trashed", Fact::N(t));
        }
        if let Some(day) = r.get::<_, Option<i64>>(5)? {
            put("date", Fact::Word(r.get::<_, Option<i64>>(6)?.map_or(day.to_string(), |m| format!("{day} {m}"))));
        }
        if let Some(s) = r.get(7)? {
            put("status", Fact::Word(s));
        }
        match r.get(8)? {
            0.0 => {}
            p => put("place", Fact::At(p)),
        }
        if let Some(c) = r.get_ref(10)?.as_str_or_null()?.map(Card::read) {
            put("card", Fact::Is(true));
            for (k, v) in [("does", c.does), ("phone", c.phone), ("mail", c.mail)] {
                if !v.is_empty() { put(k, Fact::Word(v)) }
            }
        }
        n.people = store::given(r.get_ref(9)?.as_str()?).into_iter().map(|g| (g.who, (g.by, g.at))).collect();
        n.tags = r.get_ref(4)?.as_str()?.split(' ').filter(|t| !t.is_empty()).map(str::to_owned).collect();
        Ok(n)
    }).optional().map_err(why)?;
    let Some(mut n) = head else { return Ok(None) };
    let mut q = db.prepare_cached("SELECT id, pos, kind, text, marks FROM blocks WHERE note = ?1").map_err(why)?;
    let rows = q.query_map([id], |r| {
        let (text, marks): (String, String) = (r.get(3)?, r.get(4)?);
        Ok((r.get(0)?, Row { pos: r.get(1)?, kind: r.get(2)?, marks: shape::tidy(&marks, &text), text }))
    }).map_err(why)?;
    n.rows = rows.collect::<rusqlite::Result<_>>().map_err(why)?;
    Ok(Some(n))
}

/// What is known of a space: its name, and its icon when it has one.
fn space_data(name: &str, look: &str) -> std::collections::BTreeMap<String, String> {
    [("name", name), ("look", look)].into_iter().filter(|(k, v)| *k == "name" || !v.is_empty()).map(|(k, v)| (k.to_owned(), quoted(v))).collect()
}

/// The same, as the server says it.
fn space_head(id: i64, name: &str, look: &str) -> Value {
    let data = if look.is_empty() { json!({ "name": name }) } else { json!({ "name": name, "look": look }) };
    json!({ "t": "item", "kind": "space", "item": id.to_string(), "space": id.to_string(), "data": data })
}

fn things_of(db: &Connection, canvas: i64) -> Result<Things> {
    let mut q = db.prepare_cached("SELECT id, pos, data FROM things WHERE canvas = ?1").map_err(why)?;
    let rows = q.query_map([canvas], |r| Ok((r.get(0)?, (r.get(1)?, shape::fields(r.get_ref(2)?.as_str()?))))).map_err(why)?;
    rows.collect::<rusqlite::Result<_>>().map_err(why)
}

fn quoted(s: &str) -> String {
    rune_json::to_string(&Value::from(s)).unwrap_or_default()
}

fn number(n: f64) -> String {
    rune_json::to_string(&Value::from(n)).unwrap_or_default()
}

fn says(d: &Details, k: &str) -> Option<String> {
    let v = rune_json::parse_owned(d.get(k)?).ok()?;
    v.as_str().map(str::to_owned)
}

fn at(d: &Details, k: &str) -> f64 {
    d.get(k).and_then(|v| rune_json::parse_owned(v).ok()).and_then(|v| v.as_f64()).filter(|n| n.is_finite()).unwrap_or(1.0)
}

fn known(db: &Connection, id: i64) -> Result<Option<Item>> {
    db.prepare_cached("SELECT kind, space, parent, data, seq, moves FROM known WHERE item = ?1").map_err(why)?.query_row([id], |r| Ok(Item {
        kind: r.get(0)?, space: r.get(1)?, parent: r.get(2)?, data: shape::fields(r.get_ref(3)?.as_str()?), seq: r.get(4)?, moves: r.get(5)?,
    })).optional().map_err(why)
}

fn is_there(db: &Connection, table: &str, id: i64) -> Result<bool> {
    db.prepare_cached(&format!("SELECT 1 FROM {table} WHERE id = ?1")).and_then(|mut q| q.exists([id])).map_err(why)
}

/// An item as it is here, as the server would have it. `None` when it isn't here.
fn here(db: &Connection, id: i64, kind: &str, was: Option<&Item>) -> Result<Option<Item>> {
    let mut i = Item { kind: kind.into(), ..Item::default() };
    let mut put = |k: &str, v: Option<String>| if let Some(v) = v { drop(i.data.insert(k.into(), v)) };
    let found: Option<(Option<i64>, Option<i64>)> = match kind {
        "note" => db.prepare_cached("SELECT space, folder FROM notes WHERE id = ?1").map_err(why)?.query_row([id], |r| Ok((r.get(0)?, r.get(1)?))).optional(),
        "folder" => db.prepare_cached("SELECT space, parent, name, pos, color, columns, section, project FROM folders WHERE id = ?1").map_err(why)?.query_row([id], |r| {
            put("name", Some(quoted(r.get_ref(2)?.as_str()?)));
            put("pos", Some(number(r.get(3)?)));
            put("color", r.get::<_, Option<String>>(4)?.map(|s| quoted(&s)));
            put("columns", r.get::<_, Option<String>>(5)?.map(|s| quoted(&s)));
            put("section", r.get::<_, bool>(6)?.then(|| "true".to_owned()));
            put("project", r.get::<_, Option<String>>(7)?.map(|s| quoted(&s)));
            Ok((r.get(0)?, r.get(1)?))
        }).optional(),
        "canvas" => db.prepare_cached("SELECT space, name, pos FROM canvases WHERE id = ?1").map_err(why)?.query_row([id], |r| {
            put("name", Some(quoted(r.get_ref(1)?.as_str()?)));
            put("pos", Some(number(r.get(2)?)));
            Ok((r.get(0)?, None))
        }).optional(),
        "comment" => db.prepare_cached("SELECT c.note, c.data, coalesce(n.space, v.space) FROM comments c LEFT JOIN notes n ON n.id = c.note LEFT JOIN canvases v ON v.id = c.note WHERE c.id = ?1").map_err(why)?.query_row([id], |r| {
            i.data = shape::fields(r.get_ref(1)?.as_str()?);
            Ok((r.get(2)?, r.get(0)?))
        }).optional(),
        "kept" => db.prepare_cached("SELECT plugin, key, value, at FROM kept WHERE id = ?1").map_err(why)?.query_row([id], |r| {
            put("plugin", Some(quoted(r.get_ref(0)?.as_str()?)));
            put("key", Some(quoted(r.get_ref(1)?.as_str()?)));
            put("value", Some(r.get_ref(2)?.as_str()?.to_owned()));
            put("at", Some(r.get::<_, i64>(3)?.to_string()));
            Ok((None, None))
        }).optional(),
        "space" => db.prepare_cached("SELECT name, look FROM spaces WHERE id = ?1").map_err(why)?.query_row([id], |r| {
            put("name", Some(quoted(r.get_ref(0)?.as_str()?)));
            put("look", Some(r.get_ref(1)?.as_str()?).filter(|l| !l.is_empty()).map(quoted));
            Ok((Some(id), None))
        }).optional(),
        _ => Ok(None),
    }.map_err(why)?;
    let Some((space, parent)) = found else { return Ok(None) };
    i.space = match space {
        Some(s) => s,
        None => db.query_row("SELECT personal FROM sync", [], |r| r.get::<_, Option<i64>>(0)).map_err(why)?.unwrap_or(0),
    };
    i.parent = parent.unwrap_or(0);
    // In a folder that this device doesn't have, as a guest's first folder is.
    if let Some(w) = was
        && i.parent == 0 && w.parent != 0 && w.space == i.space && kind != "comment" && !is_there(db, "folders", w.parent)?
    {
        i.parent = w.parent;
    }
    (i.seq, i.moves) = was.map_or((0, 0), |w| (w.seq, w.moves));
    Ok(Some(i))
}

/// A space as the tables here have it, where one's own is none.
fn home(db: &Connection, space: i64) -> Option<i64> {
    let personal: Option<i64> = db.query_row("SELECT personal FROM sync", [], |r| r.get(0)).ok().flatten();
    (Some(space) != personal).then_some(space)
}

/// Folders and notes that the server has in this folder, and that are in none here because it wasn't there. When it
/// was there all along, one that was taken out of it just now isn't one of them.
fn waiting(db: &Connection, folder: i64, space: Option<u64>, had: bool) -> Result<[Vec<u64>; 2]> {
    let mut all = [Vec::new(), Vec::new()];
    for (i, sql) in [
        "SELECT f.id FROM folders f JOIN known k ON k.item = f.id WHERE k.parent = ?1 AND f.parent IS NULL AND f.space IS ?2 AND (?3 = 0 OR NOT EXISTS (SELECT 1 FROM changed WHERE item = f.id))",
        "SELECT n.id FROM notes n JOIN known k ON k.item = n.id WHERE k.parent = ?1 AND n.folder IS NULL AND n.space IS ?2 AND (?3 = 0 OR NOT EXISTS (SELECT 1 FROM changed WHERE item = n.id))",
    ].iter().enumerate() {
        let mut q = db.prepare_cached(sql).map_err(why)?;
        all[i] = q.query_map(params![folder, space.map(|x| x as i64), had], |r| r.get::<_, i64>(0).map(|n| n as u64)).and_then(Iterator::collect).map_err(why)?;
    }
    Ok(all)
}

/// Whether something waits outside for a folder that is here.
fn holds(db: &Connection, folder: i64) -> Result<bool> {
    let space: Option<Option<i64>> = db.prepare_cached("SELECT space FROM folders WHERE id = ?1").map_err(why)?.query_row([folder], |r| r.get(0)).optional().map_err(why)?;
    Ok(space.map(|s| waiting(db, folder, s.map(|x| x as u64), true)).transpose()?.is_some_and(|all| all.iter().any(|x| !x.is_empty())))
}

/// An item as the server would say it.
fn item_head(id: i64, i: &Item, seq: i64, moves: i64) -> Result<String> {
    rune_json::to_string(&json!({ "t": "item", "kind": i.kind.as_str(), "item": id.to_string(), "space": i.space.to_string(), "parent": i.parent.to_string(),
        "seq": seq, "moves": moves, "data": rune_json::parse_owned(&wire::object(&i.data)).map_err(why)? })).map_err(why)
}

fn head_of(id: i64, i: &Item, was: Option<&Item>) -> Value {
    let mut data: Vec<(String, Value)> = Vec::new();
    for (k, v) in i.data.iter().filter(|(k, v)| was.is_none_or(|w| w.data.get(*k) != Some(v))) {
        data.push((k.clone(), rune_json::parse_owned(v).unwrap_or(Value::Null)));
    }
    for k in was.iter().flat_map(|w| w.data.keys()).filter(|k| !i.data.contains_key(*k)) {
        data.push((k.clone(), Value::Null));
    }
    let mut head = vec![("t".to_owned(), Value::from("put")), ("item".to_owned(), Value::from(id.to_string())), ("space".to_owned(), Value::from(i.space.to_string()))];
    match was {
        None => head.push(("kind".into(), Value::from(i.kind.as_str()))),
        Some(w) => head.push(("had".into(), Value::from(w.seq))),
    }
    if was.is_none_or(|w| w.parent != i.parent || w.space != i.space) {
        head.push(("parent".into(), Value::from(i.parent.to_string())));
    }
    if !data.is_empty() {
        head.push(("data".into(), Value::Object(data.into_iter().collect())));
    }
    Value::Object(head.into_iter().collect())
}

// The account.

/// Whoever is signed in, from the last time the server said, and the secret of this device.
pub fn signed_in(db: &Connection) -> Result<Option<(Me, String)>> {
    let (live, me, secret): (bool, Option<String>, Option<String>) = db.query_row("SELECT live, me, secret FROM sync", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(why)?;
    let me = me.and_then(|m| rune_json::parse_owned(&m).ok()).map(|v| Me::read(&v));
    Ok(me.zip(secret).filter(|_| live))
}

impl State {
    fn forget(&mut self) {
        *self = State::default();
    }

    /// Somebody signed in on this device. Everything that is here is theirs from now on.
    pub fn sign_in(&mut self, db: &mut Connection, me: &str, secret: &str) -> Result<()> {
        self.forget();
        let who = rune_json::parse_owned(me).ok().map(|v| Me::read(&v));
        self.own = who.as_ref().map_or(0, |m| m.id);
        let personal = who.and_then(|m| m.personal());
        let t = db.transaction().map_err(why)?;
        t.execute("UPDATE sync SET live = 1, personal = ?1, me = ?2, secret = ?3", params![personal, me, secret]).map_err(why)?;
        t.execute_batch("DELETE FROM changed; DELETE FROM known; DELETE FROM docs; DELETE FROM came; DELETE FROM reached; DELETE FROM yields; DELETE FROM stored; DELETE FROM fresh; DELETE FROM seen; DELETE FROM untold; DELETE FROM dids WHERE who LIKE '@%'; UPDATE sync SET did = 0;
            INSERT INTO changed SELECT id, 'space', 0 FROM spaces;
            INSERT INTO changed SELECT id, 'folder', 0 FROM folders;
            INSERT INTO changed SELECT id, 'note', 0 FROM notes;
            INSERT INTO changed SELECT id, 'canvas', 0 FROM canvases;
            INSERT INTO changed SELECT id, 'comment', 0 FROM comments;
            INSERT INTO changed SELECT id, 'kept', 0 FROM kept;").map_err(why)?;
        t.commit().map_err(why)
    }

    /// The notes stay. Only what is known of the server goes.
    ///
    /// What is in spaces of other people goes from this device. A note there that the server doesn't have as it is
    /// here goes to Personal, so that no words are ever lost. The answer is which ones.
    pub fn sign_out(&mut self, db: &mut Connection, theirs: &[i64]) -> Result<Vec<u64>> {
        self.forget();
        let t = db.transaction().map_err(why)?;
        t.execute("UPDATE sync SET live = 0, personal = NULL, me = NULL, secret = NULL", []).map_err(why)?;
        let mut kept = Vec::new();
        for s in theirs {
            for (table, folder) in [("notes", ", folder = NULL"), ("canvases", "")] {
                let own = format!("SELECT id FROM {table} WHERE space = ?1 AND id IN (SELECT item FROM changed)");
                let ids: Vec<i64> = t.prepare(&own).and_then(|mut q| q.query_map([s], |r| r.get(0)).and_then(Iterator::collect)).map_err(why)?;
                kept.extend(ids.into_iter().map(|i| i as u64));
                t.execute(&format!("UPDATE {table} SET space = NULL{folder} WHERE space = ?1 AND id IN (SELECT item FROM changed)"), [s]).map_err(why)?;
            }
            t.execute("DELETE FROM words WHERE rowid IN (SELECT id FROM notes WHERE space = ?1)", [s]).map_err(why)?;
            t.execute("DELETE FROM comments WHERE note IN (SELECT id FROM notes WHERE space = ?1 UNION SELECT id FROM canvases WHERE space = ?1)", [s]).map_err(why)?;
            for q in ["DELETE FROM notes WHERE space = ?1", "DELETE FROM canvases WHERE space = ?1", "DELETE FROM folders WHERE space = ?1", "DELETE FROM spaces WHERE id = ?1"] {
                t.execute(q, [s]).map_err(why)?;
            }
        }
        t.execute_batch("DELETE FROM changed; DELETE FROM known; DELETE FROM docs; DELETE FROM came; DELETE FROM reached; DELETE FROM yields; DELETE FROM stored; DELETE FROM fresh; DELETE FROM seen; DELETE FROM untold; DELETE FROM dids WHERE who LIKE '@%'; UPDATE sync SET did = 0;").map_err(why)?;
        t.commit().map_err(why)?;
        Ok(kept)
    }

    /// Hears once more what the server said last about this person, now that it has answered to a new name for a space.
    pub fn met_again(&mut self, db: &mut Connection) -> Result<bool> {
        let text: Option<String> = db.query_row("SELECT me FROM sync", [], |r| r.get(0)).map_err(why)?;
        let Some((text, v)) = text.and_then(|t| rune_json::parse_owned(&t).ok().map(|v| (t, v))) else { return Ok(false) };
        self.met(db, &Me::read(&v), &text)
    }

    /// What the server says about somebody. Spaces that came, went or have another name are something that arrived.
    pub fn met(&mut self, db: &mut Connection, me: &Me, text: &str) -> Result<bool> {
        // Whoever paid or made room can have what was refused before.
        self.refused.clear();
        self.own = me.id;
        let old: Option<String> = db.query_row("SELECT me FROM sync", [], |r| r.get(0)).map_err(why)?;
        let old = old.and_then(|s| rune_json::parse_owned(&s).ok()).map(|v| Me::read(&v));
        let t = db.transaction().map_err(why)?;
        if let Some(old) = old.filter(|o| o.id == me.id && o.epoch != me.epoch) {
            lost(&t, &old, me)?;
            self.waits.clear();
            self.went_back = true;
        }
        t.execute("UPDATE sync SET me = ?1, personal = coalesce(?2, personal)", params![text, me.personal()]).map_err(why)?;
        let had: Vec<(i64, Item)> = {
            let mut q = t.prepare_cached("SELECT item, data FROM known WHERE kind = 'space'").map_err(why)?;
            let rows = q.query_map([], |r| Ok((r.get(0)?, Item { data: shape::fields(r.get_ref(1)?.as_str()?), ..Item::default() }))).map_err(why)?;
            rows.collect::<rusqlite::Result<_>>().map_err(why)?
        };
        // This says all there is about spaces, so what was said before and is still waiting counts no more. One that
        // the window is just hearing about is told again.
        t.execute("DELETE FROM came WHERE folder IN (2, -1)", []).map_err(why)?;
        let mut news = false;
        for s in me.spaces.iter().filter(|s| Some(s.id) != me.personal()) {
            let had = had.iter().find(|(id, _)| *id == s.id).map(|(_, h)| h);
            let look = s.look.clone().or_else(|| had.and_then(|h| says(&h.data, "look"))).unwrap_or_default();
            let data = space_data(&s.name, &look);
            if !self.waits.contains_key(&s.id) && had.is_some_and(|h| h.data == data) {
                continue;
            }
            let head = space_head(s.id, &s.name, &look);
            came(&t, s.id, "space", &rune_json::to_string(&head).map_err(why)?, &[])?;
            news = true;
        }
        let told = self.waits.iter().filter(|(_, w)| w.now.as_ref().is_some_and(|k| k.kind == "space")).map(|(id, _)| id);
        let was: HashSet<i64> = had.iter().map(|(id, _)| id).chain(told).copied().collect();
        for id in was.iter().filter(|id| me.space(**id).is_none()) {
            let head = json!({ "t": "item", "kind": "space", "item": id.to_string(), "space": id.to_string(), "gone": true });
            came(&t, *id, "space", &rune_json::to_string(&head).map_err(why)?, &[])?;
            t.execute("DELETE FROM reached WHERE space = ?1", [id]).map_err(why)?;
            news = true;
        }
        t.commit().map_err(why)?;
        Ok(news)
    }

    /// Whether this device has to hear everything from the start, asked once.
    pub fn went_back(&mut self) -> bool {
        std::mem::take(&mut self.went_back)
    }

    /// How far this device got in each space.
    pub fn reached(&self, db: &Connection) -> Result<Vec<(i64, i64, String)>> {
        let mut q = db.prepare_cached("SELECT space, seq, let_in FROM reached").map_err(why)?;
        q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).and_then(Iterator::collect).map_err(why)
    }

    /// What was refused can be sent once more.
    pub fn retry(&mut self) {
        self.refused.clear();
    }

    /// A document was thrown away. If its item ever comes back, others may know changes of it with numbers that this
    /// device doesn't know any more, so from here on it counts under another name.
    fn anew(&mut self) {
        self.peer = crate::doc::new_id();
        self.held.clear();
    }

    /// The connection is gone, and with it every answer that didn't come.
    pub fn cut(&mut self) {
        self.away.clear();
        self.missed.clear();
        self.caught = false;
    }

    /// Everything was heard. True when it is the first time since the connection is there.
    pub fn caught_up(&mut self) -> bool {
        !std::mem::replace(&mut self.caught, true)
    }

    // Out.

    /// The document of an item as it was when it was last here, and what of it the server has.
    fn kept(&mut self, db: &Connection, id: i64, kind: &str) -> Result<(Held, VersionVector)> {
        let (v, sent, data): (i64, Vec<u8>, Vec<u8>) = db.prepare_cached("SELECT v, sent, data FROM docs WHERE item = ?1").map_err(why)?
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(why)?;
        let doc = shape::doc(Some(&data), self.peer)?;
        let is = if kind == "note" { Is::Note(Box::new(shape::note(&doc))) } else { Is::Canvas(shape::things(&doc)) };
        self.held.retain(|h| h.item != id);
        Ok((Held { item: id, doc, v, is }, if sent.is_empty() { VersionVector::default() } else { VersionVector::decode(&sent).map_err(why)? }))
    }

    /// The document of an item with everything in it that is on the disk, and what of it the server has.
    fn folded(&mut self, db: &mut Connection, id: i64, kind: &str) -> Result<Option<(Held, VersionVector)>> {
        let now = if kind == "note" {
            match note_row(db, id)? {
                Some(n) => Is::Note(Box::new(n)),
                None => return Ok(None),
            }
        } else {
            Is::Canvas(things_of(db, id)?)
        };
        let (v, sent) = db.prepare_cached("SELECT v, sent FROM docs WHERE item = ?1").map_err(why)?
            .query_row([id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?))).optional().map_err(why)?.unwrap_or_default();
        let sent = if sent.is_empty() { VersionVector::default() } else { VersionVector::decode(&sent).map_err(why)? };
        let mut held = match self.held.iter().position(|h| h.item == id) {
            Some(i) if self.held[i].v == v => self.held.remove(i),
            i => {
                if let Some(i) = i {
                    self.held.remove(i);
                }
                let bytes: Option<Vec<u8>> = db.prepare_cached("SELECT data FROM docs WHERE item = ?1").map_err(why)?.query_row([id], |r| r.get(0)).optional().map_err(why)?;
                let doc = shape::doc(bytes.as_deref(), self.peer)?;
                let is = if kind == "note" { Is::Note(Box::new(shape::note(&doc))) } else { Is::Canvas(shape::things(&doc)) };
                Held { item: id, doc, v, is }
            }
        };
        let before = held.doc.oplog_vv();
        match (&held.is, &now) {
            (Is::Note(was), Is::Note(now)) => shape::fold(&held.doc, was, now)?,
            (Is::Canvas(was), Is::Canvas(now)) => shape::fold_things(&held.doc, was, now)?,
            _ => return Err("an item can't become another kind".into()),
        }
        held.is = now;
        if held.v == 0 || held.doc.oplog_vv() != before {
            held.v += 1;
            let bytes = held.doc.export(ExportMode::snapshot()).map_err(why)?;
            let kept = db.prepare_cached("INSERT INTO docs (item, data, sent, v) VALUES (?1, ?2, ?3, ?4) ON CONFLICT (item) DO UPDATE SET data = ?2, v = ?4")
                .and_then(|mut q| q.execute(params![id, bytes, sent.encode(), held.v]));
            if let Err(e) = kept {
                // Its changes have numbers that nobody will ever see, and those must not be given out again.
                self.anew();
                return Err(why(e));
            }
        }
        Ok(Some((held, sent)))
    }

    fn hold(&mut self, h: Held) {
        self.held.push(h);
        if self.held.len() > HELD {
            self.held.remove(0);
        }
    }

    /// Up to `most` items that the server doesn't have as they are here. `online` is false while nothing can be sent:
    /// then the documents are only brought up to date, so that they know what was done when.
    ///
    /// `fresh` is whether this device has heard everything the server has. Before that, what it never sent may be
    /// there already, as after signing out and in again.
    pub fn pack(&mut self, db: &mut Connection, me: &Me, most: usize, online: bool, fresh: bool) -> Result<Vec<Out>> {
        let all: Vec<(i64, String, i64)> = {
            let mut q = db.prepare_cached("SELECT item, kind, n FROM changed ORDER BY item").map_err(why)?;
            q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).and_then(Iterator::collect).map_err(why)?
        };
        // The server wants a folder before what is in it.
        let up: HashMap<i64, i64> = {
            let mut q = db.prepare_cached("SELECT id, parent FROM folders WHERE parent IS NOT NULL").map_err(why)?;
            q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).and_then(Iterator::collect).map_err(why)?
        };
        let depth = |id: i64| std::iter::successors(up.get(&id), |p| up.get(p)).take(64).count();
        let mut all = all;
        // What was removed goes last: first everything that was in it has to be out of it.
        all.sort_by_cached_key(|(id, kind, _)| match kind.as_str() {
            "space" if !is_there(db, "spaces", *id).unwrap_or(true) => (6, 0),
            "folder" if !is_there(db, "folders", *id).unwrap_or(true) => (5, 0),
            "space" => (0, 0),
            "folder" => (1, depth(*id)),
            "note" => (2, 0),
            "canvas" => (3, 0),
            _ => (4, 0),
        });
        let mut out = Vec::new();
        let mut done = 0;
        for (id, kind, n) in all {
            if done >= most {
                break;
            }
            if online && (self.away.contains(&id) || self.waits.contains_key(&id) || self.refused.get(&id) == Some(&n)) {
                continue;
            }
            // What arrived for it is put together with it first.
            if db.prepare_cached("SELECT 1 FROM came WHERE item = ?1").and_then(|mut q| q.exists([id])).map_err(why)? {
                continue;
            }
            let was = known(db, id)?;
            let lost = was.as_ref().is_some_and(|w| w.moves < 0);
            if (was.is_none() || lost) && !(online && fresh) {
                continue;
            }
            let now = here(db, id, &kind, was.as_ref())?;
            if lost && now.is_none() {
                // Removed here, and the server doesn't know it any more.
                forget(db, id)?;
                self.anew();
            }
            let was = was.filter(|_| !lost);
            let clean = |db: &Connection| db.prepare_cached("DELETE FROM changed WHERE item = ?1 AND n = ?2").and_then(|mut q| q.execute([id, n])).map_err(why);
            let Some(now) = now else {
                let Some(was) = was else {
                    clean(db)?;
                    continue;
                };
                // The server removes a space with all that is in it. So what was there has to be somewhere else first.
                if kind == "space" && db.prepare_cached("SELECT 1 FROM changed c JOIN known k ON k.item = c.item WHERE k.space = ?1 AND k.kind <> 'space'").and_then(|mut q| q.exists([id])).map_err(why)? {
                    continue;
                }
                if online && me.space(was.space).is_some_and(|s| s.open || kind == "space") {
                    let what = if kind == "space" { Send::DropSpace } else { Send::Gone { space: was.space } };
                    out.push(Out { item: id, n, what, last: true });
                    done += 1;
                }
                continue;
            };
            if kind == "space" {
                match &was {
                    Some(w) if w.data == now.data => drop(clean(db)?),
                    _ if !online || !me.plus => {}
                    w => {
                        let name = says(&now.data, "name").unwrap_or_default();
                        let look = says(&now.data, "look").unwrap_or_default();
                        let what = if w.is_some() { Send::RenameSpace { name, look } } else { Send::NewSpace { name, look } };
                        out.push(Out { item: id, n, what, last: true });
                        done += 1;
                    }
                }
                continue;
            }
            let words = kind == "note" || kind == "canvas";
            if words && !(online && fresh) && !db.prepare_cached("SELECT 1 FROM docs WHERE item = ?1 AND length(sent) > 0").and_then(|mut q| q.exists([id])).map_err(why)? {
                // Its words may be on their way, and then these are put together with those.
                continue;
            }
            let ready = if words { self.folded(db, id, &kind)? } else { None };
            let open = me.space(now.space).is_some_and(|s| s.open);
            if !online || !open {
                if let Some((h, _)) = ready {
                    self.hold(h);
                }
                continue;
            }
            let put = was.as_ref().is_none_or(|w| (w.space, w.parent, &w.data) != (now.space, now.parent, &now.data));
            let mut parts = Vec::new();
            if put {
                parts.push(Send::Put { head: head_of(id, &now, was.as_ref()), now });
            }
            if let Some((h, sent)) = ready {
                let has = h.doc.oplog_vv();
                if !sent.includes_vv(&has) {
                    parts.push(Send::Up { body: h.doc.export(ExportMode::updates(&sent)).map_err(why)?, through: has.encode() });
                }
                self.hold(h);
            }
            if parts.is_empty() {
                // A folder that was removed and brought back before anybody heard of it. What came for it meanwhile
                // found no folder and waits outside.
                if kind == "folder" && let Some(w) = &was && holds(db, id)? {
                    let head = item_head(id, w, w.seq, w.moves)?;
                    came(db, id, &kind, &head, &[])?;
                    self.lacks = true;
                }
                clean(db)?;
                continue;
            }
            done += 1;
            let count = parts.len();
            out.extend(parts.into_iter().enumerate().map(|(i, what)| Out { item: id, n, what, last: i + 1 == count }));
        }
        self.away.extend(out.iter().map(|o| o.item));
        Ok(out)
    }

    /// Whether there is something to merge since the last `pack`.
    pub fn lacks(&mut self) -> bool {
        std::mem::take(&mut self.lacks)
    }

    /// The server took it. True when it has to be put together with what is here once more.
    pub fn sent(&mut self, db: &mut Connection, o: &Out, seq: i64, moves: i64) -> Result<bool> {
        let mut lacks = false;
        if o.last {
            self.away.remove(&o.item);
        }
        let t = db.transaction().map_err(why)?;
        match &o.what {
            Send::Put { now, .. } => {
                put_known(&t, o.item, &Item { seq, moves, ..now.clone() })?;
                // The server says things in the order they happened. So what it said before this was from before it,
                // but for the answer with what somebody else had changed, which has the same number.
                let old: Vec<(i64, String)> = t.prepare_cached("SELECT n, head FROM came WHERE item = ?1").and_then(|mut q| q.query_map([o.item], |r| Ok((r.get(0)?, r.get(1)?))).and_then(Iterator::collect)).map_err(why)?;
                for (n, head) in old {
                    let v = rune_json::parse_owned(&head).map_err(why)?;
                    let up = wire::text(&v, "t") == "up";
                    if up && wire::id(&v, "space") != now.space {
                        // Its words count wherever it is.
                        let head = json!({ "t": "up", "kind": now.kind.as_str(), "item": o.item.to_string(), "space": now.space.to_string(), "parent": now.parent.to_string(), "moves": moves });
                        t.execute("UPDATE came SET head = ?2 WHERE n = ?1", params![n, rune_json::to_string(&head).map_err(why)?]).map_err(why)?;
                    } else if !up && (wire::id(&v, "space") != now.space || wire::num(&v, "seq") < seq) {
                        t.execute("DELETE FROM came WHERE n = ?1", [n]).map_err(why)?;
                    }
                }
                // A folder that was brought back here can have others in it that this device never saw in there.
                if now.kind == "folder" && holds(&t, o.item)? || self.waits.contains_key(&o.item) {
                    // The window is just being told how it was before this answer. It hears this after that.
                    came(&t, o.item, &now.kind, &item_head(o.item, now, seq, moves)?, &[])?;
                    lacks = true;
                }
            }
            Send::Gone { .. } | Send::DropSpace => {
                self.waits.remove(&o.item);
                forget(&t, o.item)?;
                self.anew();
            }
            Send::Up { through, body } => {
                let old: Option<(Vec<u8>, Vec<u8>)> = t.prepare_cached("SELECT sent, data FROM docs WHERE item = ?1").map_err(why)?.query_row([o.item], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(why)?;
                let has = match &old {
                    Some((_, data)) => LoroDoc::decode_import_blob_meta(data, false).map_err(why)?.partial_end_vv,
                    None => VersionVector::default(),
                };
                if !has.includes_vv(&VersionVector::decode(through).map_err(why)?) {
                    // It went and came back while this was on its way, so what came back doesn't have this in it.
                    let at = match known(&t, o.item)? {
                        Some(k) => Some((k.kind, k.space, k.parent, k.moves)),
                        None => {
                            let head: Option<String> = t.prepare_cached("SELECT head FROM came WHERE item = ?1 ORDER BY n DESC LIMIT 1").map_err(why)?.query_row([o.item], |r| r.get(0)).optional().map_err(why)?;
                            let v = head.map(|h| rune_json::parse_owned(&h)).transpose().map_err(why)?;
                            v.filter(|v| !wire::yes(v, "gone") && wire::text(v, "t") != "left").map(|v| (wire::text(&v, "kind"), wire::id(&v, "space"), wire::id(&v, "parent"), wire::num(&v, "moves")))
                        }
                    };
                    if let Some((kind, space, parent, moves)) = at {
                        let head = json!({ "t": "up", "kind": kind.as_str(), "item": o.item.to_string(), "space": space.to_string(), "parent": parent.to_string(), "moves": moves });
                        came(&t, o.item, &kind, &rune_json::to_string(&head).map_err(why)?, body)?;
                        lacks = true;
                    }
                } else if let Some((old, _)) = old {
                    let mut vv = if old.is_empty() { VersionVector::default() } else { VersionVector::decode(&old).map_err(why)? };
                    vv.merge(&VersionVector::decode(through).map_err(why)?);
                    t.execute("UPDATE docs SET sent = ?2 WHERE item = ?1", params![o.item, vv.encode()]).map_err(why)?;
                }
            }
            Send::NewSpace { name, look } | Send::RenameSpace { name, look } => {
                put_known(&t, o.item, &Item { kind: "space".into(), space: o.item, data: space_data(name, look), ..Item::default() })?;
            }
        }
        // Its words can be taken when its place was not.
        if o.last && !self.missed.remove(&o.item) {
            t.execute("DELETE FROM changed WHERE item = ?1 AND n = ?2", [o.item, o.n]).map_err(why)?;
        }
        t.commit().map_err(why)?;
        let place = match &o.what {
            Send::Put { now, .. } => now.kind == "folder",
            Send::NewSpace { .. } => true,
            _ => false,
        };
        if place {
            // What could not go in there before can now.
            self.refused.clear();
        }
        Ok(lacks)
    }

    /// The server did not take it. True when this device has to hear everything of that space again.
    pub fn refused(&mut self, db: &mut Connection, o: &Out, code: &str) -> Result<bool> {
        if o.last {
            self.away.remove(&o.item);
            self.missed.remove(&o.item);
        } else {
            self.missed.insert(o.item);
        }
        self.refused.insert(o.item, o.n);
        // `gone` can also mean the place it was moved to. When the item itself is gone the server says so by itself,
        // so nothing is ever removed here because of an answer.
        if code != "access" {
            return Ok(false);
        }
        // It isn't ours to change, so it goes back to how the server has it.
        let Some(k) = known(db, o.item)? else { return Ok(false) };
        let t = db.transaction().map_err(why)?;
        t.execute("DELETE FROM changed WHERE item = ?1", [o.item]).map_err(why)?;
        if k.kind == "space" {
            let head = space_head(o.item, &says(&k.data, "name").unwrap_or_default(), &says(&k.data, "look").unwrap_or_default());
            t.execute("DELETE FROM known WHERE item = ?1", [o.item]).map_err(why)?;
            came(&t, o.item, "space", &rune_json::to_string(&head).map_err(why)?, &[])?;
            t.commit().map_err(why)?;
            return Ok(false);
        }
        self.anew();
        t.execute("DELETE FROM docs WHERE item = ?1", [o.item]).map_err(why)?;
        t.execute("DELETE FROM known WHERE item = ?1", [o.item]).map_err(why)?;
        t.execute("UPDATE reached SET seq = 0 WHERE space = ?1", [k.space]).map_err(why)?;
        // What was changed here must not win when the server says how it is.
        t.execute("INSERT OR IGNORE INTO yields (item) VALUES (?1)", [o.item]).map_err(why)?;
        t.commit().map_err(why)?;
        Ok(true)
    }

    /// A note as one update in the place of the many that the server has, when nothing is missing in it.
    pub fn snapshot(&mut self, db: &Connection, item: i64) -> Result<Option<Vec<u8>>> {
        let waits = db.prepare_cached("SELECT 1 FROM came WHERE item = ?1").and_then(|mut q| q.exists([item])).map_err(why)?;
        if waits {
            return Ok(None);
        }
        db.prepare_cached("SELECT data FROM docs WHERE item = ?1").map_err(why)?.query_row([item], |r| r.get(0)).optional().map_err(why)
    }

    // In.

    /// Keeps what arrived, and how far that is. True when there is something for the notes in it.
    pub fn keep(&mut self, db: &mut Connection, all: &[(Say, String)]) -> Result<bool> {
        let t = db.transaction().map_err(why)?;
        let mut news = false;
        for (s, head) in all {
            match s.t.as_str() {
                "item" | "left" | "up" => {
                    let kind = if s.t == "left" { known(&t, s.item)?.map(|k| k.kind).unwrap_or_default() } else { s.kind.clone() };
                    came(&t, s.item, &kind, head, &s.body)?;
                    // Only what somebody else did after this device had all of that space can be new to anybody.
                    if s.t == "up" && (s.by == 0 || s.by == self.own || !t.prepare_cached("SELECT 1 FROM reached WHERE space = ?1").and_then(|mut q| q.exists([s.space])).map_err(why)?) {
                        t.execute("UPDATE came SET old = 1 WHERE n = last_insert_rowid()", []).map_err(why)?;
                    }
                    // Others can have the same number, so this one counts as reached only with the next.
                    reach(&t, s.space, s.seq - 1, None)?;
                    news = true;
                }
                "here" => {
                    reach(&t, s.space, s.seq, Some(&s.let_in))?;
                    if let Some(has) = &s.has {
                        // A guest: what isn't in there is not theirs to see any more.
                        let has: HashSet<i64> = has.iter().copied().collect();
                        let had: Vec<(i64, String)> = {
                            let mut q = t.prepare_cached("SELECT item, kind FROM known WHERE space = ?1 AND kind <> 'space' AND kind <> 'comment'").map_err(why)?;
                            q.query_map([s.space], |r| Ok((r.get(0)?, r.get(1)?))).and_then(Iterator::collect).map_err(why)?
                        };
                        for (id, kind) in had.iter().filter(|(id, _)| !has.contains(id)) {
                            let head = json!({ "t": "left", "kind": kind.as_str(), "item": id.to_string(), "space": s.space.to_string() });
                            came(&t, *id, kind, &rune_json::to_string(&head).map_err(why)?, &[])?;
                            news = true;
                        }
                    }
                }
                _ => {}
            }
        }
        t.commit().map_err(why)?;
        Ok(news)
    }

    pub fn has_news(&self, db: &Connection) -> Result<bool> {
        db.prepare_cached("SELECT 1 FROM came WHERE folder >= 0 OR ?1 LIMIT 1").and_then(|mut q| q.exists([self.caught])).map_err(why)
    }

    /// Puts what arrived together with what is here, up to `most` items, without writing any of it. `shown` are
    /// notes and canvases that the window needs all of.
    pub fn merge(&mut self, db: &mut Connection, most: usize, shown: &[u64]) -> Result<Vec<Came>> {
        self.waits.clear();
        let ids: Vec<i64> = {
            // Folders and spaces first, so that what is in them finds them.
            let mut q = db.prepare_cached("SELECT item FROM came GROUP BY item HAVING max(folder) >= 0 OR ?2 ORDER BY max(folder) DESC, min(n) LIMIT ?1").map_err(why)?;
            q.query_map(params![most as i64, self.caught], |r| r.get(0)).and_then(Iterator::collect).map_err(why)?
        };
        let mut out = Vec::new();
        for id in ids {
            match self.merge_one(db, id, shown) {
                Ok(c) => out.extend(c),
                Err(e) => {
                    // One that can't be read must not hold up the others for ever.
                    eprintln!("sandstone: an item that arrived could not be read: {e}");
                    let upto = db.query_row("SELECT max(n) FROM came WHERE item = ?1", [id], |r| r.get(0)).map_err(why)?;
                    db.execute("DELETE FROM came WHERE item = ?1 AND n <= ?2", [id, upto]).map_err(why)?;
                }
            }
        }
        self.nest(&mut out);
        Ok(out)
    }

    /// What is in a folder that arrived together with it goes in there, and a folder comes before those in it.
    fn nest(&self, all: &mut Vec<Came>) {
        let gone: HashSet<u64> = all.iter().filter_map(|c| if let Came::NoFolder(id) = c { Some(*id) } else { None }).collect();
        for c in all.iter_mut() {
            match c {
                Came::Folder(f, ..) => drop(f.parent.take_if(|p| gone.contains(p))),
                Came::Note(h, _) => drop(h.folder.take_if(|p| gone.contains(p))),
                _ => {}
            }
        }
        let new: HashSet<u64> = all.iter().filter_map(|c| if let Came::Folder(f, ..) = c { Some(f.id) } else { None }).collect();
        if new.is_empty() {
            return;
        }
        let to = |id: u64| self.waits.get(&(id as i64)).map(|w| w.parent).map(|p| p as u64).filter(|p| new.contains(p));
        for c in all.iter_mut() {
            match c {
                Came::Folder(f, ..) if f.parent.is_none() => f.parent = to(f.id),
                Came::Note(h, _) if h.folder.is_none() => h.folder = to(h.id),
                _ => {}
            }
        }
        let up: HashMap<u64, u64> = all.iter().filter_map(|c| if let Came::Folder(f, ..) = c { Some((f.id, f.parent?)) } else { None }).collect();
        all.sort_by_key(|c| match c {
            Came::Space(_) => 0,
            Came::Folder(f, ..) => 1 + std::iter::successors(up.get(&f.id), |p| up.get(p)).take(64).count(),
            _ => 100,
        });
    }

    fn merge_one(&mut self, db: &mut Connection, id: i64, shown: &[u64]) -> Result<Vec<Came>> {
        let all: Vec<(i64, String, Vec<u8>, bool)> = {
            let mut q = db.prepare_cached("SELECT n, head, data, old FROM came WHERE item = ?1 ORDER BY n").map_err(why)?;
            q.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).and_then(Iterator::collect).map_err(why)?
        };
        let was = known(db, id)?;
        let mut now = was.clone();
        let (mut ups, mut gone, mut by, mut theirs) = (Vec::new(), false, (0, 0), None);
        for (_, head, body, old) in &all {
            let v = rune_json::parse_owned(head).map_err(why)?;
            let (t, space, seq, moves) = (wire::text(&v, "t"), wire::id(&v, "space"), wire::num(&v, "seq"), wire::num(&v, "moves"));
            match t.as_str() {
                "item" if wire::yes(&v, "gone") => {
                    (gone, now) = (true, None);
                    ups.clear();
                }
                "left" => if now.as_ref().is_none_or(|k| k.space == space) {
                    (gone, now) = (true, None);
                    ups.clear();
                },
                "item" => {
                    by = (wire::id(&v, "by"), wire::num(&v, "at"));
                    gone = false;
                    // Each space counts for itself, and what is heard last of two isn't always the later one.
                    if now.as_ref().is_none_or(|k| moves > k.moves || moves == k.moves && (k.space != space || seq == 0 || seq >= k.seq)) {
                        now = Some(Item { kind: wire::text(&v, "kind"), space, parent: wire::id(&v, "parent"), data: wire::data(v.get("data")), seq, moves });
                    }
                }
                "up" => {
                    if now.is_none() {
                        gone = false;
                        now = Some(Item { kind: wire::text(&v, "kind"), space, parent: wire::id(&v, "parent"), data: Details::new(), seq: 0, moves });
                    }
                    if let Some(k) = now.as_mut().filter(|k| k.space != space && moves >= k.moves) {
                        // Nobody writes in it where it isn't any more, so this is where it is.
                        (k.space, k.parent, k.seq, k.moves) = (space, wire::id(&v, "parent"), 0, moves);
                    }
                    ups.push(body.as_slice());
                    if !old && wire::id(&v, "by") != 0 {
                        theirs = Some((wire::id(&v, "by"), wire::num(&v, "at")));
                    }
                }
                _ => {}
            }
        }
        let upto = all.last().map_or(0, |a| a.0);
        let Some(k) = now.clone() else {
            let kind = was.map(|w| w.kind).unwrap_or_default();
            self.waits.insert(id, Wait { upto, now: None, doc: None, aside: false, parent: 0, space: 0 });
            return if gone { self.gone(db, id, &kind) } else { Ok(Vec::new()) };
        };
        let mut local = here(db, id, &k.kind, was.as_ref())?;
        let yields = db.prepare_cached("SELECT 1 FROM yields WHERE item = ?1").and_then(|mut q| q.exists([id])).map_err(why)?;
        let had = local.is_some();
        if yields {
            local = None;
        }
        if local.is_none() && was.is_some() && db.prepare_cached("SELECT 1 FROM changed WHERE item = ?1").and_then(|mut q| q.exists([id])).map_err(why)? {
            // Removed here, which the server hears next.
            self.waits.insert(id, Wait { upto, now, doc: None, aside: false, parent: 0, space: 0 });
            return Ok(Vec::new());
        }
        // What was changed here and not sent yet stays. Everything else is as the server has it.
        let mut to = k.clone();
        // The server has it as it was in the backup, and nobody changed it since. Everything that is different here is
        // later then, as if it was all changed here.
        let older = was.as_ref().is_some_and(|w| w.moves == OURS) && k.moves >= 0 && {
            let me: Option<String> = db.query_row("SELECT me FROM sync", [], |r| r.get(0)).map_err(why)?;
            let me = me.and_then(|s| rune_json::parse_owned(&s).ok()).map(|v| Me::read(&v));
            me.and_then(|m| m.space(k.space).map(|s| k.seq <= s.back)).unwrap_or(false)
        };
        // It was on its way when the connection went, and moved here since: the server took it, and this device never
        // heard that. In the folder it is in on both sides, it is where that folder is here.
        let ours = was.is_none() && local.as_ref().is_some_and(|l| {
            l.parent != 0 && l.parent == k.parent && l.space != k.space && !matches!(k.kind.as_str(), "comment" | "space")
        }) && local.as_ref().is_some_and(|l| {
            db.prepare_cached("SELECT 1 FROM folders WHERE id = ?1 AND space IS ?2").and_then(|mut q| q.exists(params![l.parent, home(db, l.space)])).unwrap_or(false)
        });
        let base = if older || ours { Some(&k) } else { was.as_ref() };
        if let Some(l) = &local {
            if base.is_some_and(|w| (w.space, w.parent) != (l.space, l.parent)) {
                (to.space, to.parent) = (l.space, l.parent);
            }
            let old = base.map(|w| &w.data);
            for key in l.data.keys().chain(old.into_iter().flat_map(|o| o.keys())) {
                if was.is_some() && old.and_then(|o| o.get(key)) != l.data.get(key) {
                    match l.data.get(key) {
                        Some(v) => drop(to.data.insert(key.clone(), v.clone())),
                        None => drop(to.data.remove(key)),
                    }
                }
            }
        }
        // What a plugin keeps is one thing with a time on it. Without a connection an old one may have waited here for
        // days, and what another device saved since is newer.
        let time = |d: &BTreeMap<String, String>| d.get("at").and_then(|a| a.parse::<i64>().ok()).unwrap_or(0);
        if k.kind == "kept" && local.is_some() && time(&k.data) > local.as_ref().map_or(0, |l| time(&l.data)) { to.data = k.data.clone() }
        let personal: Option<i64> = db.query_row("SELECT personal FROM sync", [], |r| r.get(0)).map_err(why)?;
        let space = (Some(to.space) != personal).then_some(to.space as u64);
        let parent = (to.parent != 0 && is_there(db, "folders", to.parent)?).then_some(to.parent as u64);
        let (mut doc, mut came, mut aside, mut fresh) = (None, Vec::new(), yields && had, None);
        match k.kind.as_str() {
            "folder" => {
                let f = Folder {
                    id: id as u64, name: says(&to.data, "name").unwrap_or_default(), space, parent, pos: at(&to.data, "pos"), color: says(&to.data, "color"),
                    columns: says(&to.data, "columns").map(|c| stage::read(&c)).filter(|c| !c.is_empty()),
                    section: to.data.get("section").is_some_and(|v| v == "true"),
                    project: says(&to.data, "project").map(|p| crate::project::Health::read(&p)),
                };
                let [folders, notes] = waiting(db, id, space, had)?;
                came.push(Came::Folder(f, folders, notes));
            }
            "space" => {
                let pos = db.prepare_cached("SELECT pos FROM spaces WHERE id = ?1").map_err(why)?.query_row([id], |r| r.get(0)).optional().map_err(why)?;
                let pos = match pos {
                    Some(p) => p,
                    None => db.query_row("SELECT coalesce(max(pos), 0) + 1 FROM spaces", [], |r| r.get(0)).map_err(why)?,
                };
                came.push(Came::Space(Space { id: id as u64, name: says(&to.data, "name").unwrap_or_default(), pos, look: says(&to.data, "look").unwrap_or_default() }));
            }
            "kept" => came.push(Came::Own(Own {
                id: id as u64, plugin: says(&to.data, "plugin").unwrap_or_default(), key: says(&to.data, "key").unwrap_or_default(),
                value: to.data.get("value").cloned().unwrap_or_else(|| "null".into()), at: to.data.get("at").and_then(|a| a.parse().ok()).unwrap_or(0),
            })),
            "comment" => came.push(Came::Comment(Comment { id: id as u64, note: to.parent as u64, by: by.0, at: by.1, data: to.data })),
            "note" | "canvas" => {
                let has_doc = db.prepare_cached("SELECT 1 FROM docs WHERE item = ?1").and_then(|mut q| q.exists([id])).map_err(why)?;
                if had && !has_doc && !yields && k.kind == "note" && ups.is_empty() {
                    // It is here and there, and its words are on their way. Both are put together then.
                    self.waits.insert(id, Wait { upto, now, doc: None, aside: false, parent: 0, space: 0 });
                    return Ok(Vec::new());
                }
                let (mut h, mut sent) = match local {
                    Some(_) if has_doc => self.folded(db, id, &k.kind)?.ok_or("it went away")?,
                    None if has_doc && !yields => self.kept(db, id, &k.kind)?,
                    _ => {
                        let is = if k.kind == "note" { Is::Note(Box::default()) } else { Is::Canvas(Things::new()) };
                        (Held { item: id, doc: shape::doc(None, self.peer)?, v: 0, is }, VersionVector::default())
                    }
                };
                // As it was before, to know what is new.
                let before = theirs.filter(|_| local.is_some() && has_doc).map(|_| (note_of(&h.is), shape::things(&h.doc)));
                for b in &ups {
                    let got = h.doc.import(b).map_err(why)?;
                    if got.pending.is_some() {
                        eprintln!("sandstone: a change arrived before what it is based on");
                    }
                    if let Ok(meta) = LoroDoc::decode_import_blob_meta(b, false) {
                        sent.merge(&meta.partial_end_vv);
                    }
                }
                if local.is_some() && !has_doc {
                    // Both have it, and it isn't known what is new in which, as after signing out and in again.
                    if k.kind == "note" {
                        let (mine, theirs) = (note_row(db, id)?.unwrap_or_default(), shape::note(&h.doc));
                        let edited = |n: &Note| if let Some(Fact::N(t)) = n.facts.get("edited") { *t } else { 0 };
                        if theirs.rows.is_empty() || edited(&mine) > edited(&theirs) {
                            shape::fold(&h.doc, &theirs, &mine)?;
                        }
                        aside = mine.rows != theirs.rows;
                    } else {
                        let (mine, theirs) = (things_of(db, id)?, shape::things(&h.doc));
                        let mut both = theirs.clone();
                        for (x, t) in mine {
                            both.entry(x).or_insert(t);
                        }
                        shape::fold_things(&h.doc, &theirs, &both)?;
                    }
                }
                let whole = shown.contains(&(id as u64));
                if k.kind == "note" {
                    let n = shape::note(&h.doc);
                    if local.is_none() && n.facts.is_empty() {
                        // Its words are still on their way. Until then there is nothing to show.
                        self.waits.insert(id, Wait { upto, now, doc: None, aside: false, parent: 0, space: 0 });
                        return Ok(Vec::new());
                    }
                    let (head, rows) = head_from(db, id, &n, space, parent)?;
                    if let Some((by, at)) = theirs {
                        let was = before.as_ref().map(|b| &b.0);
                        if let Some(lines) = was.map_or(Some(Vec::new()), |was| new_in(was, &n)) {
                            fresh = Some(Fresh { item: id as u64, by, at, lines });
                        }
                    }
                    h.is = Is::Note(Box::new(n));
                    came.push(Came::Note(Box::new(head), whole.then_some(rows)));
                } else {
                    let things = shape::things(&h.doc);
                    if let Some((by, at)) = theirs.filter(|_| before.as_ref().is_none_or(|b| b.1 != things)) {
                        fresh = Some(Fresh { item: id as u64, by, at, lines: Vec::new() });
                    }
                    let c = Canvas { id: id as u64, name: says(&to.data, "name").unwrap_or_default(), space, pos: at(&to.data, "pos") };
                    let all = whole.then(|| seen(&things));
                    h.is = Is::Canvas(things);
                    came.push(Came::Canvas(c, all));
                }
                doc = Some(Ready { doc: h.doc, sent, v: h.v, is: h.is });
            }
            // Something from a newer Sandstone. It is left alone, and everything else goes on.
            _ => {}
        }
        came.extend(fresh.map(Came::Fresh));
        self.waits.insert(id, Wait { upto, now: Some(k), doc, aside, parent: to.parent, space: to.space });
        Ok(came)
    }

    /// Whether something was written in an item that the server doesn't have.
    fn unsent(&mut self, db: &mut Connection, id: i64, kind: &str) -> Result<bool> {
        let changed: Option<i64> = db.prepare_cached("SELECT n FROM changed WHERE item = ?1").map_err(why)?.query_row([id], |r| r.get(0)).optional().map_err(why)?;
        let Some(n) = changed else { return Ok(false) };
        if !is_there(db, if kind == "note" { "notes" } else { "canvases" }, id)? {
            return Ok(false);
        }
        if db.prepare_cached("SELECT 1 FROM docs WHERE item = ?1 AND length(sent) = 0").and_then(|mut q| q.exists([id])).map_err(why)? {
            // The server lost what it had, so this can't be compared. It is only marked as changed because of that.
            return Ok(n != 0 || known(db, id)?.is_some_and(|k| k.moves < 0));
        }
        let Some((h, sent)) = self.folded(db, id, kind)? else { return Ok(false) };
        let then = h.doc.fork_at(&h.doc.vv_to_frontiers(&sent)).map_err(why)?;
        Ok(match &h.is {
            Is::Note(n) => shape::note(&then).rows != n.rows,
            Is::Canvas(c) => shape::things(&then) != *c,
        })
    }

    /// What has to happen here when an item is gone on the server, or not for this person to see any more.
    fn gone(&mut self, db: &mut Connection, id: i64, kind: &str) -> Result<Vec<Came>> {
        let u = id as u64;
        Ok(match kind {
            "note" | "canvas" if self.unsent(db, id, kind)? => vec![Came::Home(Home { again: vec![(u, crate::doc::new_id())], ..Home::default() })],
            "note" => vec![Came::NoNote(u)],
            "folder" => vec![Came::NoFolder(u)],
            "canvas" => vec![Came::NoCanvas(u)],
            "comment" => vec![Came::NoComment(u)],
            "kept" => vec![Came::NoOwn(u)],
            "space" => {
                // With all that is in it, as the server has it. What was only on its way there stays.
                let mut all = Vec::new();
                let mut home = Home::default();
                for (table, kind) in [("notes", "note"), ("canvases", "canvas"), ("folders", "folder")] {
                    let mut ids: Vec<i64> = {
                        let mut q = db.prepare_cached(&format!("SELECT id FROM {table} WHERE space = ?1")).map_err(why)?;
                        q.query_map([id], |r| r.get(0)).and_then(Iterator::collect).map_err(why)?
                    };
                    ids.retain(|i| self.waits.get(i).is_none_or(|w| w.doc.is_none() && w.now.is_none()));
                    ids.extend(self.waits.iter().filter(|(_, w)| w.space == id && w.now.as_ref().is_some_and(|k| k.kind == kind)).map(|(i, _)| *i));
                    ids.sort_unstable();
                    ids.dedup();
                    for i in ids {
                        let there = match self.waits.get(&i) {
                            Some(w) => w.now.as_ref().map(|k| k.space),
                            None => known(db, i)?.map(|k| k.space),
                        } == Some(id);
                        match (there, kind) {
                            (true, "folder") => all.push(Came::NoFolder(i as u64)),
                            (true, k) => all.extend(self.gone(db, i, k)?),
                            (false, "note") => home.notes.push(i as u64),
                            (false, "canvas") => home.canvases.push(i as u64),
                            (false, _) => home.folders.push(i as u64),
                        }
                    }
                }
                all.insert(0, Came::Home(home));
                all.push(Came::NoSpace(u));
                all
            }
            _ => Vec::new(),
        })
    }

    /// The window shows it now, so it is written. True when there is more.
    pub fn took(&mut self, db: &mut Connection, all: &[Came]) -> Result<bool> {
        let waits = std::mem::take(&mut self.waits);
        let t = db.transaction().map_err(why)?;
        // These are not changes of this device.
        t.execute("UPDATE sync SET live = 0", []).map_err(why)?;
        let mut keep = Vec::new();
        for c in all {
            // Where these go now is a change of this device.
            let own = matches!(c, Came::Home(_));
            if own {
                t.execute_batch("UPDATE sync SET live = 1; PRAGMA defer_foreign_keys = ON").map_err(why)?;
            }
            write(&t, c, &waits)?;
            if own {
                t.execute("UPDATE sync SET live = 0", []).map_err(why)?;
            }
        }
        // What stays before what goes: a note that left a space that is gone must not go with it.
        let (stay, go): (Vec<_>, Vec<_>) = waits.into_iter().partition(|(_, w)| w.now.is_some());
        for (id, w) in stay.into_iter().chain(go) {
            let mut n = w.upto;
            if let Some(r) = w.doc {
                let (v, sent): (i64, Vec<u8>) = t.prepare_cached("SELECT v, sent FROM docs WHERE item = ?1").map_err(why)?.query_row([id], |r| Ok((r.get(0)?, r.get(1)?))).optional().map_err(why)?.unwrap_or_default();
                let mut r = r;
                if !sent.is_empty() {
                    r.sent.merge(&VersionVector::decode(&sent).map_err(why)?);
                }
                // When there is none any more, this is still all of it.
                if v == r.v || v == 0 {
                    let bytes = r.doc.export(ExportMode::snapshot()).map_err(why)?;
                    t.prepare_cached("INSERT INTO docs (item, data, sent, v) VALUES (?1, ?2, ?3, ?4) ON CONFLICT (item) DO UPDATE SET data = ?2, sent = ?3, v = ?4")
                        .and_then(|mut q| q.execute(params![id, bytes, r.sent.encode(), v + 1])).map_err(why)?;
                    t.prepare_cached("DELETE FROM yields WHERE item = ?1").and_then(|mut q| q.execute([id])).map_err(why)?;
                    if !r.sent.includes_vv(&r.doc.oplog_vv()) {
                        // There is something in it that the server doesn't have, whatever became of it here meanwhile.
                        t.execute("UPDATE sync SET turn = turn + 1", []).map_err(why)?;
                        t.prepare_cached("INSERT OR IGNORE INTO changed (item, kind, n) SELECT ?1, ?2, turn FROM sync")
                            .and_then(|mut q| q.execute(params![id, if matches!(r.is, Is::Note(_)) { "note" } else { "canvas" }])).map_err(why)?;
                    }
                    keep.push(Held { item: id, doc: r.doc, v: v + 1, is: r.is });
                } else {
                    n = 0;
                }
            }
            match &w.now {
                Some(k) => put_known(&t, id, k)?,
                None => {
                    forget(&t, id)?;
                    self.anew();
                }
            }
            t.prepare_cached("DELETE FROM came WHERE item = ?1 AND n <= ?2").and_then(|mut q| q.execute([id, n])).map_err(why)?;
        }
        t.execute("UPDATE sync SET live = 1", []).map_err(why)?;
        t.commit().map_err(why)?;
        if !all.is_empty() {
            // It may fit now.
            self.refused.clear();
        }
        for h in keep {
            self.held.retain(|x| x.item != h.item);
            self.hold(h);
        }
        self.has_news(db)
    }

    /// Something was written while it was being merged.
    pub fn again(&mut self) {
        self.waits.clear();
    }

    /// What is left to send, for the page about it.
    pub fn left(&self, db: &Connection) -> Result<usize> {
        db.query_row("SELECT count(*) FROM changed", [], |r| r.get::<_, i64>(0)).map(|n| n as usize).map_err(why)
    }
}

/// The server was put back from a backup. What this device knows of it that is later than that isn't there any more.
/// It hears everything again, and then sends what is missing. Whatever it had from others is sent by them.
fn lost(t: &Connection, old: &Me, me: &Me) -> Result<()> {
    // Between the last time and now it may have gone back twice, and then their numbers say nothing.
    let next = old.epoch == me.before;
    t.execute_batch("DELETE FROM came; UPDATE reached SET seq = 0; UPDATE docs SET sent = X''; DELETE FROM stored;").map_err(why)?;
    let changed = "INSERT OR IGNORE INTO changed (item, kind, n) SELECT k.item, k.kind, 0 FROM known k WHERE k.space = ?1 AND k.kind <> 'space'
        AND CASE k.kind WHEN 'note' THEN k.item IN (SELECT id FROM notes) WHEN 'canvas' THEN k.item IN (SELECT id FROM canvases) WHEN 'folder' THEN k.item IN (SELECT id FROM folders) WHEN 'kept' THEN k.item IN (SELECT id FROM kept)
        ELSE k.item IN (SELECT id FROM comments WHERE by_id = ?2) END";
    for s in &me.spaces {
        let writes = s.role != Role::Guest || s.lets.iter().any(|l| l.level == wire::Level::Edit);
        t.execute("UPDATE known SET seq = 0, moves = CASE WHEN ?3 AND (kind <> 'comment' OR item IN (SELECT id FROM comments WHERE by_id = ?5)) THEN ?6 ELSE ?7 END
            WHERE space = ?1 AND kind <> 'space' AND (seq > ?2 OR NOT ?4)", params![s.id, s.back, writes && next, next, me.id, OURS, THEIRS]).map_err(why)?;
        if writes {
            t.execute(changed, [s.id, me.id]).map_err(why)?;
        }
        if s.role == Role::Owner && !s.personal {
            // Its name is as it is here too.
            t.execute("UPDATE known SET data = ?2 WHERE item = ?1", params![s.id, wire::object(&[("name".to_owned(), quoted(&s.name))].into())]).map_err(why)?;
            t.execute("INSERT OR IGNORE INTO changed (item, kind, n) SELECT id, 'space', 0 FROM spaces WHERE id = ?1 AND name <> ?2", params![s.id, s.name]).map_err(why)?;
        }
    }
    // Spaces of their own that were made since are made again, with all that is in them.
    for s in old.spaces.iter().filter(|s| s.role == Role::Owner && !s.personal && me.space(s.id).is_none()) {
        t.execute("DELETE FROM known WHERE item = ?1", [s.id]).map_err(why)?;
        t.execute("DELETE FROM reached WHERE space = ?1", [s.id]).map_err(why)?;
        t.execute("INSERT OR IGNORE INTO changed (item, kind, n) SELECT id, 'space', 0 FROM spaces WHERE id = ?1", [s.id]).map_err(why)?;
        t.execute("UPDATE known SET seq = 0, moves = ?2 WHERE space = ?1", [s.id, if next { OURS } else { THEIRS }]).map_err(why)?;
        t.execute(changed, [s.id, me.id]).map_err(why)?;
    }
    Ok(())
}

/// The last number that something that arrived was given.
static LAST: AtomicI64 = AtomicI64::new(0);

fn came(t: &Connection, item: i64, kind: &str, head: &str, body: &[u8]) -> Result<()> {
    let folder = match kind {
        // What went from it before it was removed is somewhere else first.
        "space" if head.contains("\"gone\":true") => -1,
        "space" => 2,
        "folder" => 1,
        _ => 0,
    };
    // A number is never used twice. SQLite would give one again when the last row is gone, and what the window was shown
    // before then would count as this one, which nobody saw.
    let top: i64 = t.prepare_cached("SELECT coalesce(max(n), 0) FROM came").and_then(|mut q| q.query_row([], |r| r.get(0))).map_err(why)?;
    let n = LAST.fetch_max(top, Ordering::Relaxed).max(top) + 1;
    LAST.fetch_max(n, Ordering::Relaxed);
    t.prepare_cached("INSERT INTO came (n, item, folder, head, data) VALUES (?1, ?2, ?3, ?4, ?5)").and_then(|mut q| q.execute(params![n, item, folder, head, body])).map(|_| ()).map_err(why)
}

fn reach(t: &Connection, space: i64, seq: i64, let_in: Option<&str>) -> Result<()> {
    match let_in {
        Some(l) => t.prepare_cached("INSERT INTO reached (space, seq, let_in) VALUES (?1, ?2, ?3) ON CONFLICT (space) DO UPDATE SET seq = ?2, let_in = ?3").and_then(|mut q| q.execute(params![space, seq, l])),
        // Before the first `here` it isn't said what this device was let in as, so it would start again anyway.
        None => t.prepare_cached("UPDATE reached SET seq = max(seq, ?2) WHERE space = ?1").and_then(|mut q| q.execute([space, seq])),
    }.map(|_| ()).map_err(why)
}

fn put_known(t: &Connection, id: i64, k: &Item) -> Result<()> {
    t.prepare_cached("INSERT INTO known (item, kind, space, parent, data, seq, moves) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
        ON CONFLICT (item) DO UPDATE SET kind = ?2, space = ?3, parent = ?4, data = ?5, seq = ?6, moves = ?7")
        .and_then(|mut q| q.execute(params![id, k.kind, k.space, k.parent, wire::object(&k.data), k.seq, k.moves])).map(|_| ()).map_err(why)
}

fn forget(t: &Connection, id: i64) -> Result<()> {
    let space: bool = t.prepare_cached("SELECT 1 FROM known WHERE item = ?1 AND kind = 'space'").and_then(|mut q| q.exists([id])).map_err(why)?;
    if space {
        // Not what is just hearing that it is somewhere else.
        t.execute("DELETE FROM docs WHERE item IN (SELECT item FROM known WHERE space = ?1) AND item NOT IN (SELECT item FROM came)", [id]).map_err(why)?;
        t.execute("DELETE FROM known WHERE space = ?1 AND (item = ?1 OR item NOT IN (SELECT item FROM came))", [id]).map_err(why)?;
        t.execute("DELETE FROM reached WHERE space = ?1", [id]).map_err(why)?;
    }
    for sql in ["DELETE FROM known WHERE item = ?1", "DELETE FROM docs WHERE item = ?1", "DELETE FROM yields WHERE item = ?1", "DELETE FROM stored WHERE item = ?1", "DELETE FROM fresh WHERE item = ?1", "DELETE FROM known WHERE parent = ?1 AND kind = 'comment'"] {
        t.prepare_cached(sql).and_then(|mut q| q.execute([id])).map_err(why)?;
    }
    Ok(())
}

/// The line of a note in the list, and its blocks, from what the document says.
fn head_from(db: &Connection, id: i64, n: &Note, space: Option<u64>, folder: Option<u64>) -> Result<(Head, Vec<(Data, f64)>)> {
    let mut rows = Vec::with_capacity(n.rows.len());
    for (id, r) in &n.rows {
        let (text, marks) = store::read_words(db, r.text.clone(), &r.marks).map_err(why)?;
        rows.push((Data { id: *id as u64, kind: store::read_kind(&r.kind), text, marks }, r.pos));
    }
    rows.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.id.cmp(&b.0.id)));
    let doc = Doc::load(rows.clone());
    let num = |k: &str| match n.facts.get(k) {
        Some(Fact::N(v)) => Some(*v),
        Some(Fact::At(v)) => Some(*v as i64),
        _ => None,
    };
    let word = |k: &str| if let Some(Fact::Word(w)) = n.facts.get(k) { Some(w.clone()) } else { None };
    let edited = num("edited").unwrap_or_else(when::now);
    let date = word("date").and_then(|d| {
        let mut p = d.split(' ');
        Some(when::Date { day: p.next()?.parse().ok()?, minute: p.next().and_then(|m| m.parse().ok()) })
    });
    let place = match n.facts.get("place") {
        Some(Fact::At(p)) => *p,
        Some(Fact::N(p)) => *p as f64,
        _ => 0.0,
    };
    let head = Head {
        id: id as u64, title: doc.title().to_owned(), preview: doc.preview(), created: num("created").unwrap_or(edited), edited, folder, space,
        pinned: n.facts.get("pinned") == Some(&Fact::Is(true)), trashed: num("trashed"), tags: n.tags.iter().cloned().collect(), people: n.people.iter().map(|(who, (by, at))| Given { who: *who, by: *by, at: *at }).collect(), date, status: word("status"), place, picture: doc.picture(),
        card: (n.facts.get("card") == Some(&Fact::Is(true))).then(|| Box::new(Card::new(&word("does").unwrap_or_default(), &word("phone").unwrap_or_default(), &word("mail").unwrap_or_default()))),
    };
    Ok((head, rows))
}

fn seen(all: &Things) -> Vec<Thing> {
    let mut out: Vec<Thing> = all.iter().filter_map(|(id, (pos, f))| Thing::read(*id as u64, *pos, &shape::joined(f))).collect();
    out.sort_by(|a, b| a.pos.total_cmp(&b.pos).then(a.id.cmp(&b.id)));
    out
}

/// Writes one thing that arrived to the tables of the notes.
fn write(t: &Transaction, c: &Came, waits: &HashMap<i64, Wait>) -> Result<()> {
    let run = |sql: &str, p: &[&dyn rusqlite::ToSql]| t.prepare_cached(sql).and_then(|mut q| q.execute(p)).map(|_| ()).map_err(why);
    let ready = |id: u64| waits.get(&(id as i64)).and_then(|w| w.doc.as_ref()).map(|r| &r.is);
    match c {
        Came::Note(h, _) => {
            let Some(Is::Note(n)) = ready(h.id) else { return Err("there is no note to write".into()) };
            let id = h.id as i64;
            let mut was: BTreeMap<i64, Row> = BTreeMap::new();
            {
                let mut q = t.prepare_cached("SELECT id, pos, kind, text, marks FROM blocks WHERE note = ?1").map_err(why)?;
                let rows = q.query_map([id], |r| {
                    let (text, marks): (String, String) = (r.get(3)?, r.get(4)?);
                    Ok((r.get(0)?, Row { pos: r.get(1)?, kind: r.get(2)?, marks: shape::tidy(&marks, &text), text }))
                }).map_err(why)?;
                for r in rows {
                    let (id, row) = r.map_err(why)?;
                    was.insert(id, row);
                }
            }
            let gone: Vec<i64> = was.keys().filter(|b| !n.rows.contains_key(*b)).copied().collect();
            let new: Vec<(&i64, &Row)> = n.rows.iter().filter(|(b, r)| was.get(*b) != Some(*r)).collect();
            if waits.get(&id).is_some_and(|w| w.aside) {
                store::keep_as_was(t, id).map_err(why)?;
            } else if !gone.is_empty() || !new.is_empty() {
                store::keep_if_due(t, id, h.edited, gone.len()).map_err(why)?;
            }
            store::put_head(t, h).map_err(why)?;
            for b in &gone {
                run("DELETE FROM blocks WHERE note = ?1 AND id = ?2", &[&id, b])?;
            }
            for (b, r) in &new {
                run("INSERT INTO blocks (note, id, pos, kind, text, marks) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                    ON CONFLICT (note, id) DO UPDATE SET pos = ?3, kind = ?4, text = ?5, marks = ?6", &[&id, b, &r.pos, &r.kind, &r.text, &r.marks])?;
                run("DELETE FROM links WHERE note = ?1 AND block = ?2", &[&id, b])?;
                for m in store::read_marks(&r.marks, &r.text) {
                    if let Some(to) = m.mark.link_url().and_then(crate::links::note) {
                        run("INSERT OR IGNORE INTO links (note, block, target) VALUES (?1, ?2, ?3)", &[&id, b, &(to as i64)])?;
                    }
                }
            }
            if !gone.is_empty() || !new.is_empty() {
                run("UPDATE notes SET indexed = 0 WHERE id = ?1 AND indexed = 1", &[&id])?;
            }
            Ok(())
        }
        Came::NoNote(id) => {
            run("DELETE FROM words WHERE rowid = ?1", &[&(*id as i64)])?;
            run("DELETE FROM comments WHERE note = ?1", &[&(*id as i64)])?;
            run("DELETE FROM notes WHERE id = ?1", &[&(*id as i64)])
        }
        Came::Folder(f, folders, notes) => {
            store::put_folder_in(t, f).map_err(why)?;
            for (sql, ids) in [("UPDATE folders SET parent = ?1 WHERE id = ?2", folders), ("UPDATE notes SET folder = ?1 WHERE id = ?2", notes)] {
                for id in ids {
                    run(sql, &[&(f.id as i64), &(*id as i64)])?;
                    // Where it goes now may not be what the server is just being told.
                    run("UPDATE sync SET turn = turn + 1", &[])?;
                    run("UPDATE changed SET n = (SELECT turn FROM sync) WHERE item = ?1", &[&(*id as i64)])?;
                    run("INSERT OR IGNORE INTO changed (item, kind, n) SELECT item, kind, (SELECT turn FROM sync) FROM known WHERE item = ?1 AND parent <> ?2", &[&(*id as i64), &(f.id as i64)])?;
                }
            }
            Ok(())
        }
        Came::NoFolder(id) => {
            // Those on their way into it go somewhere else now, which the server has to hear, whatever it said to that.
            run("UPDATE sync SET turn = turn + 1", &[])?;
            run("UPDATE changed SET n = (SELECT turn FROM sync) WHERE item IN (SELECT id FROM notes WHERE folder = ?1 UNION SELECT id FROM folders WHERE parent = ?1)", &[&(*id as i64)])?;
            run("UPDATE folders SET parent = NULL WHERE parent = ?1", &[&(*id as i64)])?;
            run("UPDATE notes SET folder = NULL WHERE folder = ?1", &[&(*id as i64)])?;
            run("DELETE FROM folders WHERE id = ?1", &[&(*id as i64)])
        }
        Came::Canvas(c, _) => {
            let Some(Is::Canvas(things)) = ready(c.id) else { return Err("there is no canvas to write".into()) };
            let id = c.id as i64;
            run("INSERT INTO canvases (id, name, space, pos) VALUES (?1, ?2, ?3, ?4) ON CONFLICT (id) DO UPDATE SET name = ?2, space = ?3, pos = ?4", &[&id, &c.name, &c.space.map(|x| x as i64), &c.pos])?;
            let was = things_of(t, id)?;
            for x in was.keys().filter(|x| !things.contains_key(*x)) {
                run("DELETE FROM things WHERE canvas = ?1 AND id = ?2", &[&id, x])?;
            }
            for (x, (pos, f)) in things.iter().filter(|(x, y)| was.get(*x) != Some(*y)) {
                run("INSERT INTO things (canvas, id, pos, data) VALUES (?1, ?2, ?3, ?4) ON CONFLICT (canvas, id) DO UPDATE SET pos = ?3, data = ?4", &[&id, x, pos, &shape::joined(f)])?;
            }
            Ok(())
        }
        Came::NoCanvas(id) => {
            run("DELETE FROM comments WHERE note = ?1", &[&(*id as i64)])?;
            run("DELETE FROM canvases WHERE id = ?1", &[&(*id as i64)])
        }
        Came::Space(x) => run("INSERT INTO spaces (id, name, pos, look) VALUES (?1, ?2, ?3, ?4) ON CONFLICT (id) DO UPDATE SET name = ?2, pos = ?3, look = ?4", &[&(x.id as i64), &x.name, &x.pos, &x.look]),
        Came::NoSpace(id) => run("DELETE FROM spaces WHERE id = ?1", &[&(*id as i64)]),
        Came::Comment(c) => run("INSERT INTO comments (id, note, by_id, at, data) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT (id) DO UPDATE SET data = ?5",
            &[&(c.id as i64), &(c.note as i64), &c.by, &c.at, &wire::object(&c.data)]),
        Came::Fresh(f) => {
            let had = t.prepare_cached("SELECT lines FROM fresh WHERE item = ?1").and_then(|mut q| q.query_row([f.item as i64], |r| r.get::<_, String>(0)).optional()).map_err(why)?;
            let mut f = f.clone();
            f.with(&lines_of(&had.unwrap_or_default()));
            run("INSERT OR REPLACE INTO fresh (item, by_id, at, lines) SELECT ?1, ?2, ?3, ?4 WHERE NOT EXISTS (SELECT 1 FROM seen WHERE item = ?1 AND at >= ?3)",
                &[&(f.item as i64), &f.by, &f.at, &f.lines.iter().map(u64::to_string).collect::<Vec<_>>().join(" ")])
        }
        Came::Own(o) => run(PUT_OWN, &[&(o.id as i64), &o.plugin, &o.key, &o.value, &o.at]),
        Came::NoOwn(id) => run("DELETE FROM kept WHERE id = ?1", &[&(*id as i64)]),
        Came::NoComment(id) => run("DELETE FROM comments WHERE id = ?1", &[&(*id as i64)]),
        Came::Home(h) => {
            for id in &h.folders {
                run("UPDATE folders SET space = NULL WHERE id = ?1", &[&(*id as i64)])?;
            }
            for id in &h.canvases {
                run("UPDATE canvases SET space = NULL WHERE id = ?1", &[&(*id as i64)])?;
            }
            for id in &h.notes {
                run("UPDATE notes SET space = NULL WHERE id = ?1", &[&(*id as i64)])?;
            }
            for (was, now) in &h.again {
                let (was, now) = (*was as i64, *now as i64);
                run("DELETE FROM words WHERE rowid = ?1", &[&was])?;
                run("DELETE FROM comments WHERE note = ?1", &[&was])?;
                run("UPDATE notes SET id = ?2, space = NULL, folder = NULL, indexed = 0 WHERE id = ?1", &[&was, &now])?;
                for t in ["blocks", "links", "versions", "old_blocks"] {
                    run(&format!("UPDATE {t} SET note = ?2 WHERE note = ?1"), &[&was, &now])?;
                }
                run("UPDATE canvases SET id = ?2, space = NULL WHERE id = ?1", &[&was, &now])?;
                run("UPDATE things SET canvas = ?2 WHERE canvas = ?1", &[&was, &now])?;
                run("DELETE FROM changed WHERE item = ?1", &[&was])?;
            }
            // In a folder that didn't come along.
            run("UPDATE folders SET parent = NULL WHERE space IS NULL AND parent IN (SELECT id FROM folders WHERE space IS NOT NULL)", &[])?;
            run("UPDATE notes SET folder = NULL WHERE space IS NULL AND folder IN (SELECT id FROM folders WHERE space IS NOT NULL)", &[])
        }
    }
}

/// Files that notes show and that the server doesn't have, or that this device doesn't.
#[derive(Clone, Debug, PartialEq)]
pub enum Todo {
    Give { file: i64, item: i64 },
    Get { file: i64 },
    /// All that a note shows, after it stopped showing one.
    Shows { item: i64, files: Vec<i64> },
}

// What agents elsewhere did. A line is written by the agent, and by its person when they undo it.

/// The last line this device has from the server.
pub fn last_did(db: &Connection) -> Result<i64> {
    db.query_row("SELECT did FROM sync", [], |r| r.get(0)).map_err(why)
}

/// Lines that the server doesn't have as they are here, each with a number for this state of it.
pub fn untold(db: &Connection, most: usize) -> Result<Vec<(i64, i64, String)>> {
    let mut q = db.prepare_cached("SELECT u.id, u.n, d.at, d.acts, d.words, d.place, d.no, d.read, d.back, d.undo FROM untold u JOIN dids d ON d.id = u.id ORDER BY d.at, d.id LIMIT ?1").map_err(why)?;
    q.query_map([most as i64], |r| {
        let [acts, words, place] = [r.get::<_, String>(3)?, r.get(4)?, r.get(5)?];
        let [no, undo] = [r.get::<_, Option<String>>(6)?, r.get(9)?].map(|x| x.map_or(Value::Null, Value::from));
        let v = json!({ "at": r.get::<_, i64>(2)?, "acts": acts, "words": words, "place": place, "no": no, "read": r.get::<_, i64>(7)?, "back": r.get::<_, i64>(8)?, "undo": undo });
        Ok((r.get(0)?, r.get(1)?, rune_json::to_string(&v).unwrap_or_default()))
    }).and_then(Iterator::collect).map_err(why)
}

/// The server has it, or will never take it.
pub fn told(db: &Connection, id: i64, n: i64) -> Result<()> {
    db.execute("DELETE FROM untold WHERE id = ?1 AND n = ?2", [id, n]).map(drop).map_err(why)
}

/// Keeps a line from the server. Nothing, when this device has something newer to say about it.
pub fn came_did(db: &Connection, s: &Say) -> Result<Option<store::Did>> {
    let v = std::str::from_utf8(&s.body).ok().and_then(|b| rune_json::parse_owned(b).ok()).unwrap_or(Value::Null);
    let word = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_owned);
    db.execute("UPDATE sync SET did = max(did, ?1)", [s.did]).map_err(why)?;
    let (Some(acts), Some(words)) = (word("acts"), word("words")) else { return Ok(None) };
    if is_there(db, "untold", s.item)? {
        return Ok(None);
    }
    // Its clock can be wrong, but nothing was done later than the server heard of it.
    let at = match wire::num(&v, "at") { 0 => s.at, at => at.min(s.at) };
    let back = match wire::num(&v, "back") { 1 => store::Back::Can, 2 => store::Back::Undone, _ => store::Back::None };
    let d = store::Did { id: s.item as u64, at, who: format!("@{}", s.by), acts, words, place: word("place").unwrap_or_default(), no: word("no"), read: wire::num(&v, "read").max(0) as usize, back, undo: word("undo") };
    db.execute("INSERT OR REPLACE INTO dids (id, at, who, acts, words, place, no, read, back, undo) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![s.item, d.at, d.who, d.acts, d.words, d.place, d.no, d.read as i64, d.back as i64, d.undo]).map_err(why)?;
    Ok(Some(store::Did { undo: None, ..d }))
}

/// What is left to do with files. Only for notes that the server has, in spaces that somebody can write in.
pub fn files(db: &Connection, me: &Me) -> Result<Vec<Todo>> {
    // An agent reads words. Pictures would only fill the machine it is on.
    if me.is_agent() {
        return Ok(Vec::new());
    }
    let mut shown: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
    {
        let mut q = db.prepare_cached("SELECT b.note, b.kind FROM blocks b WHERE (b.kind >= 'picture ' AND b.kind < 'picture!') OR (b.kind >= 'file ' AND b.kind < 'file!')").map_err(why)?;
        let mut rows = q.query([]).map_err(why)?;
        while let Some(r) = rows.next().map_err(why)? {
            let file = match store::read_kind(r.get_ref(1).and_then(|k| Ok(k.as_str()?)).map_err(why)?) {
                Kind::Picture(p) => p.file,
                Kind::File(a) if a.size <= store::MOST_SENT => a.file,
                _ => continue,
            };
            shown.entry(r.get(0).map_err(why)?).or_default().push(file as i64);
        }
    }
    let mut stored: BTreeMap<i64, Vec<i64>> = BTreeMap::new();
    let mut q = db.prepare_cached("SELECT item, file FROM stored").map_err(why)?;
    for r in q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(why)? {
        let (item, file): (i64, i64) = r.map_err(why)?;
        stored.entry(item).or_default().push(file);
    }
    let mut out = Vec::new();
    let mut asked = HashSet::new();
    let none = Vec::new();
    for (item, files) in &shown {
        let Some(k) = known(db, *item)? else { continue };
        let role = me.space(k.space);
        let has = stored.get(item).unwrap_or(&none);
        for f in files {
            if !is_there(db, "files", *f)? {
                if role.is_some() && asked.insert(*f) {
                    out.push(Todo::Get { file: *f });
                }
            } else if !has.contains(f) && role.is_some_and(|s| s.open && (s.role != Role::Guest || !s.lets.is_empty())) {
                out.push(Todo::Give { file: *f, item: *item });
            }
        }
    }
    for (item, had) in &stored {
        let now = shown.get(item).unwrap_or(&none);
        if had.iter().any(|f| !now.contains(f)) && known(db, *item)?.is_some_and(|k| me.space(k.space).is_some_and(|s| s.open)) {
            out.push(Todo::Shows { item: *item, files: now.clone() });
        }
    }
    Ok(out)
}

/// The server has it, or knows that a note shows only these.
pub fn stored(db: &Connection, item: i64, file: Option<i64>, only: Option<&[i64]>) -> Result<()> {
    if let Some(f) = file {
        db.execute("INSERT OR IGNORE INTO stored (file, item) VALUES (?1, ?2)", [f, item]).map_err(why)?;
    }
    if let Some(only) = only {
        let has: Vec<i64> = db.prepare_cached("SELECT file FROM stored WHERE item = ?1").and_then(|mut q| q.query_map([item], |r| r.get(0)).and_then(Iterator::collect)).map_err(why)?;
        for f in has.iter().filter(|f| !only.contains(f)) {
            db.execute("DELETE FROM stored WHERE file = ?1 AND item = ?2", [*f, item]).map_err(why)?;
        }
    }
    Ok(())
}

/// What others did in an item, that nobody has looked at on this device or on another one of theirs.
#[derive(Clone, Debug, PartialEq)]
pub struct Fresh {
    pub item: u64,
    /// The last of them, and when.
    pub by: i64,
    pub at: i64,
    /// The lines they wrote in. None of them when all of it is new.
    pub lines: Vec<u64>,
}

impl Fresh {
    /// Together with those from before.
    pub fn with(&mut self, lines: &[u64]) {
        self.lines.extend(lines);
        self.lines.sort_unstable();
        self.lines.dedup();
        self.lines.truncate(500);
    }
}

fn lines_of(s: &str) -> Vec<u64> {
    s.split(' ').filter_map(|n| n.parse().ok()).collect()
}

fn note_of(is: &Is) -> Note {
    if let Is::Note(n) = is { (**n).clone() } else { Note::default() }
}

/// The lines that are new or say something else, when anything did that is worth telling somebody.
fn new_in(was: &Note, now: &Note) -> Option<Vec<u64>> {
    let lines: Vec<u64> = now.rows.iter().filter(|(id, r)| was.rows.get(id).is_none_or(|w| (&w.text, &w.kind) != (&r.text, &r.kind))).map(|(id, _)| *id as u64).collect();
    let fact = |k: &str| was.facts.get(k) != now.facts.get(k);
    let other = was.tags != now.tags || was.people != now.people || ["date", "status", "trashed", "card", "does", "phone", "mail"].into_iter().any(fact) || was.rows.keys().any(|id| !now.rows.contains_key(id));
    (!lines.is_empty() || other).then_some(lines)
}

/// What is new, and how far everything was seen.
pub fn fresh(db: &Connection) -> Result<(HashMap<u64, Fresh>, HashMap<u64, i64>)> {
    let old = when::now() - 90 * 86_400;
    let mut q = db.prepare("SELECT item, by_id, at, lines FROM fresh WHERE at > ?1").map_err(why)?;
    let fresh = q.query_map([old], |r| {
        let item = r.get::<_, i64>(0)? as u64;
        Ok((item, Fresh { item, by: r.get(1)?, at: r.get(2)?, lines: lines_of(r.get_ref(3)?.as_str()?) }))
    }).and_then(Iterator::collect).map_err(why)?;
    let mut q = db.prepare("SELECT item, at FROM seen WHERE at > ?1 OR item = 0").map_err(why)?;
    let seen = q.query_map([old], |r| Ok((r.get::<_, i64>(0)? as u64, r.get(1)?))).and_then(Iterator::collect).map_err(why)?;
    Ok((fresh, seen))
}

pub fn put_seen(db: &Connection, all: &[(u64, i64)]) -> Result<()> {
    for (item, at) in all {
        db.prepare_cached("INSERT INTO seen (item, at) VALUES (?1, ?2) ON CONFLICT (item) DO UPDATE SET at = max(at, ?2)").and_then(|mut q| q.execute([*item as i64, *at])).map_err(why)?;
        db.prepare_cached("DELETE FROM fresh WHERE item = ?1 AND at <= ?2").and_then(|mut q| q.execute([*item as i64, *at])).map_err(why)?;
    }
    Ok(())
}

pub fn comments(db: &Connection) -> Result<Vec<Comment>> {
    let mut q = db.prepare("SELECT id, note, by_id, at, data FROM comments ORDER BY at, id").map_err(why)?;
    let rows = q.query_map([], |r| Ok(Comment { id: r.get::<_, i64>(0)? as u64, note: r.get::<_, i64>(1)? as u64, by: r.get(2)?, at: r.get(3)?, data: shape::fields(r.get_ref(4)?.as_str()?) })).map_err(why)?;
    rows.collect::<rusqlite::Result<_>>().map_err(why)
}
