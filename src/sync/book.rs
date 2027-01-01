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

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::atomic::{AtomicI64, Ordering};

use loro::{ExportMode, LoroDoc, VersionVector};
use rune_json::{Value, json};
use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::keys::{self, Ring};
use super::shape::{self, Fact, Note, Row, Things};
use super::wire::{self, Data as Details, Me, Role, Say};
use super::words::{ItemKind, Why, Word};
use crate::apps::canvas::{Canvas, Thing};
use crate::doc::{Data, Doc, Kind};
use crate::spaces::Space;
use crate::store::{self, Folder, Given, Head, Result};
use crate::who::Card;
use crate::times::Times;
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
    let mut on = |table: &str, what: &str, item: &str, kind: &ItemKind| {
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
        ("notes", ItemKind::Note, " OF created, edited, folder, pinned, trashed, tags, people, day, minute, status, place, space, card, said, times"), ("folders", ItemKind::Folder, ""), ("canvases", ItemKind::Canvas, ""), ("comments", ItemKind::Comment, ""), ("spaces", ItemKind::Space, ""), ("kept", ItemKind::Kept, ""),
    ].into_iter().filter(|t| kept || t.0 != "kept") {
        on(table, "INSERT", "NEW.id", &kind);
        on(table, &format!("UPDATE{columns}"), "NEW.id", &kind);
        on(table, "DELETE", "OLD.id", &kind);
    }
    for (table, kind, column) in [("blocks", ItemKind::Note, "note"), ("things", ItemKind::Canvas, "canvas")] {
        on(table, "INSERT", &format!("NEW.{column}"), &kind);
        on(table, "UPDATE", &format!("NEW.{column}"), &kind);
        on(table, "DELETE", &format!("OLD.{column}"), &kind);
    }
    out
}

/// An item without its words, as it is here or as the server has it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub kind: ItemKind,
    pub space: i64,
    pub parent: i64,
    pub data: Details,
    pub seq: i64,
    /// How often it went to another space. Their numbers can't be compared, but this can.
    ///
    /// Below zero, the server lost this because it was put back from a backup, and has something older or nothing.
    /// `OURS` wins over what is in the backup, and `THEIRS` over nothing at all.
    pub moves: i64,
    /// Its key as the server has it, which is sealed. Nothing for one from before there were keys.
    pub lock: String,
}

const OURS: i64 = -1;
const THEIRS: i64 = -2;
/// It was in a space that is gone, and another one has the number of that now.
pub const AGAIN: i64 = -3;

/// Something for the server.
#[derive(Clone, Debug)]
pub struct Out {
    pub item: i64,
    /// Which change of it this is, to know whether there was another one since.
    n: i64,
    pub what: Send,
    /// Nothing more of this item follows, so when it is taken all of it is there.
    last: bool,
    /// Its words follow once this was taken, because they are sealed with the key that is in it.
    more: bool,
}

#[derive(Clone, Debug)]
pub enum Send {
    /// Its details. The bytes are the whole message but for its number.
    Put { head: Value, now: Item, ring: Option<(Ring, Vec<u8>)> },
    /// `through` is how far this device has heard. The server keeps it when somebody wrote in it since.
    Gone { space: i64, through: i64 },
    /// Changes of its words, and how far they go. `first` when the server has none of this device, as far as that is known here.
    Up { body: Vec<u8>, through: Vec<u8>, first: bool },
    /// `body` is what the server is asked, with both in boxes.
    NewSpace { name: String, look: String, within: i64, body: Value },
    /// Its icon too.
    RenameSpace { name: String, look: String, within: i64, body: Value },
    DropSpace,
}

/// Something that arrived, as the app has it.
#[derive(Clone, Debug)]
pub enum Came {
    /// Its blocks too, when they were asked for.
    Note(Box<Head>, Option<Vec<(Data, f64)>>),
    NoNote(u64),
    /// And what was waiting for it: folders, notes and canvases that are in it.
    Folder(Folder, [Vec<u64>; 3]),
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
    /// It was removed here, and there are words in it that nobody here has seen. So it is there again.
    Stays(u64),
    Home(Home),
    /// It goes on under another number, where it is, because the server has the old one for something that this person doesn't see any more.
    Anew { kind: ItemKind, was: u64, now: u64, said: Vec<(u64, Comment)> },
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
    /// What this person said about those that the server doesn't have either, by the number it had.
    pub said: Vec<(u64, Comment)>,
    /// They may not write in this space any more, so the server didn't take what they wrote there while it couldn't be reached.
    pub closed: Option<u64>,
}

impl Home {
    fn is_empty(&self) -> bool { self.notes.is_empty() && self.folders.is_empty() && self.canvases.is_empty() && self.again.is_empty() }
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

pub const PUT_SPACE: &str = "INSERT INTO spaces (id, name, pos, look, within) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT (id) DO UPDATE SET name = ?2, pos = ?3, look = ?4, within = ?5";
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

/// Who said it, when that isn't who the server has it from: it came along when somebody took the note with them.
const BY: &str = "by";

/// What was merged and waits until the window shows it.
struct Wait {
    /// What of `came` is in it.
    seen: Vec<i64>,
    /// `None` when the item is gone.
    now: Option<Item>,
    doc: Option<Ready>,
    /// What was here is worth keeping as an older version.
    aside: bool,
    /// The folder it goes in, with what was changed here.
    parent: i64,
    space: i64,
    /// Its keys, when they came with it.
    ring: Option<(Ring, Vec<u8>)>,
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
    /// Those that are here and there, of which the words from there didn't come yet. All of them come before a connection is `fresh`, and
    /// on it a moment after the thing itself.
    unheard: HashSet<i64>,
    /// Whose first words the server had from another device already.
    second: HashSet<i64>,
    /// Whether everything the server had to say was heard. Before that, a space that is gone may have notes that
    /// are only elsewhere now, so it waits.
    caught: bool,
    /// Whose device this is.
    own: i64,
    /// Something here has to be put together once more, though nothing arrived.
    lacks: bool,
    /// Comments on what this person may only read now. They stay here, and go out if that changes.
    mute: HashSet<i64>,
    /// Something here was put aside, and the server has to say once more what it has in that place.
    retell: bool,
    /// The same, and of these spaces everything from the start, with words that this device heard long ago and doesn't count on any more.
    anew: HashSet<i64>,
    /// Words without a box were just put aside in a space where all is in one. They can be from before that, and heard after this device was
    /// told that nothing like it is left, so nothing more would come of them.
    bare: bool,
    /// The notes that were heard once more because of that. Once is enough, whatever the server sends then.
    reheard: HashSet<i64>,
    stale: bool,
    /// The server was put back from a backup since this device last heard of it.
    went_back: bool,
    /// Something may be in a folder that is gone.
    lost: bool,
    /// Something may be in another space than its folder.
    apart: bool,
    /// How often what is gone had been moved, and the space it went in. While a device hears of several spaces at once, one can still say
    /// that it is there, from before it moved on and went.
    graves: HashMap<i64, Grave>,
    /// The last number that something had when a space was seen to be gone, or to have started again. What was removed from it before
    /// says nothing about what comes now, because the server counts from none again.
    ended: HashMap<i64, i64>,
    /// Spaces that this device asked the server to remove, and the number of that change. When one is here again by the time that it goes, it
    /// was taken back.
    dropped: HashMap<i64, i64>,
    /// How far the words of something that was removed here have been heard, from the server's answer that there were others.
    heard: HashMap<i64, i64>,
    /// Which line to the server this belongs to.
    line: u64,
    /// Spaces that something left for another one, which this device has yet to hear of. Until then they count as reached only up to
    /// there, and not as far as they really are.
    aside: HashMap<i64, Aside>,
    /// What the server said is in each space, as long as nothing changed since.
    sums: HashMap<i64, String>,
    /// Notes and canvases that are known in a space and aren't here, as it was when that space had been heard.
    empty: Vec<(i64, i64)>,
}

/// Something that is gone: how often it had been moved, the space it went in, and the number under which that was heard.
struct Grave {
    moves: i64,
    space: i64,
    n: i64,
}

impl Grave {
    /// Whether it says more than somebody who has it in `space`. What is said of one space comes in the order it happened, so in there
    /// the later word is the one that is right, however often it was moved.
    fn counts(&self, space: i64, moves: i64, ended: &HashMap<i64, i64>) -> bool {
        self.space != space && moves < self.moves && ended.get(&self.space).is_none_or(|n| self.n > *n)
    }
}

struct Aside {
    from: i64,
    to: i64,
}

impl Default for State {
    fn default() -> State {
        State { peer: crate::doc::new_id(), held: Vec::new(), empty: Vec::new(), bare: false, reheard: HashSet::new(), waits: HashMap::new(), away: HashSet::new(), refused: HashMap::new(), missed: HashSet::new(), unheard: HashSet::new(), second: HashSet::new(), caught: false, own: 0, lacks: false, retell: false, anew: HashSet::new(), mute: HashSet::new(), stale: false, went_back: false, lost: true, apart: true, graves: HashMap::new(), ended: HashMap::new(), dropped: HashMap::new(), heard: HashMap::new(), aside: HashMap::new(), sums: HashMap::new(), line: 0 }
    }
}

fn why(e: impl std::fmt::Display) -> String {
    e.to_string()
}

const HELD: usize = 6;

// Reading what is here.

/// What versions after the first one learned about a note. A device that was updated has it in the document of a note that somebody
/// with a later version wrote, and not in its own list yet. Those are in `unread`, until they were looked at once.
const LEARNED: [&str; 6] = ["update", "long", "every", "until", "skip", "remind"];

/// Notes that may say something which this version is the first to understand: everything in a project.
pub const UNREAD: &str = "CREATE TABLE IF NOT EXISTS unread (item INTEGER PRIMARY KEY) STRICT;
    WITH RECURSIVE p(id) AS (SELECT id FROM folders WHERE project IS NOT NULL UNION SELECT f.id FROM folders f JOIN p ON f.parent = p.id)
      INSERT OR IGNORE INTO unread SELECT d.item FROM docs d JOIN notes n ON n.id = d.item WHERE n.folder IN (SELECT id FROM p);";

fn is_unread(db: &Connection, id: i64) -> Result<bool> { db.prepare_cached("SELECT 1 FROM unread WHERE item = ?1").and_then(|mut q| q.exists([id])).map_err(why) }

/// Takes what this version just learned from the document of a note. True when there was something.
fn learn(now: &mut Note, doc: &Note) -> bool {
    let mut some = false;
    for (k, v) in doc.facts.iter().filter(|(k, _)| LEARNED.contains(&k.as_str())) {
        if !now.facts.contains_key(k) { some = true; now.facts.insert(k.clone(), v.clone()); }
    }
    some
}

fn note_row(db: &Connection, id: i64) -> Result<Option<Note>> {
    let head = db.prepare_cached("SELECT created, edited, pinned, trashed, tags, day, minute, status, place, people, card, said, times FROM notes WHERE id = ?1").map_err(why)?.query_row([id], |r| {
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
        if let Some(u) = r.get(11)? { put("update", Fact::Word(u)) }
        if let Some(t) = r.get_ref(12)?.as_str_or_null()? { for (k, v) in Times::read(t).parts() { put(k, Fact::Word(v)) } }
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

/// For a private folder, the space it is in.
const WITHIN: &str = "within";

fn within(d: &Details) -> i64 { says(d, WITHIN).and_then(|w| w.parse().ok()).unwrap_or(0) }

/// What is known of a space: its name, and its icon when it has one.
fn space_data(name: &str, look: &str, within: i64) -> std::collections::BTreeMap<String, String> {
    let around = if within == 0 { String::new() } else { within.to_string() };
    [("name", name), ("look", look), (WITHIN, around.as_str())].into_iter().filter(|(k, v)| *k == "name" || !v.is_empty()).map(|(k, v)| (k.to_owned(), quoted(v))).collect()
}

/// The same, as the server says it.
fn space_head(id: i64, name: &str, look: &str, within: i64) -> Value {
    let around = if within == 0 { String::new() } else { within.to_string() };
    let data = Value::Object([("name", name), ("look", look), (WITHIN, around.as_str())].into_iter().filter(|(k, v)| *k == "name" || !v.is_empty()).map(|(k, v)| (k.to_owned(), Value::from(v))).collect());
    json!({ "t": Word::Item.as_str(), "kind": ItemKind::Space.as_str(), "item": id.to_string(), "space": id.to_string(), "data": data })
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

pub fn known(db: &Connection, id: i64) -> Result<Option<Item>> {
    db.prepare_cached("SELECT kind, space, parent, data, seq, moves, lock FROM known WHERE item = ?1").map_err(why)?.query_row([id], |r| Ok(Item {
        kind: r.get(0)?, space: r.get(1)?, parent: r.get(2)?, data: shape::fields(r.get_ref(3)?.as_str()?), seq: r.get(4)?, moves: r.get(5)?, lock: r.get(6)?,
    })).optional().map_err(why)
}

fn is_there(db: &Connection, table: &str, id: i64) -> Result<bool> {
    db.prepare_cached(&format!("SELECT 1 FROM {table} WHERE id = ?1")).and_then(|mut q| q.exists([id])).map_err(why)
}

/// The folder of a canvas once more, among its details. A version from before canvases were in folders says that one is in none whenever
/// somebody draws on it there, and leaves this as it is.
const IN: &str = "in";

/// All the details that this version has a place for, but for those of comments, which are kept as they are.
const KNOWN: [&str; 15] = ["name", "look", WITHIN, IN, "pos", "color", "columns", "section", "project", "due", "templates", "plugin", "key", "value", "at"];

/// An item as it is here, as the server would have it. `None` when it isn't here.
pub fn here(db: &Connection, id: i64, kind: &ItemKind, was: Option<&Item>) -> Result<Option<Item>> {
    if let ItemKind::Later(_) = kind {
        // Nothing here knows what it is. It is how the server has it, and goes along with the folder it is in.
        let Some(mut i) = was.cloned() else { return Ok(None) };
        let with: Option<Option<i64>> = db.prepare_cached("SELECT space FROM folders WHERE id = ?1").map_err(why)?.query_row([i.parent], |r| r.get(0)).optional().map_err(why)?;
        if let Some(space) = with { i.space = match space { Some(s) => s, None => personal(db)?.unwrap_or(0) } }
        return Ok(Some(i));
    }
    let mut i = Item { kind: kind.clone(), ..Item::default() };
    let mut put = |k: &str, v: Option<String>| if let Some(v) = v { drop(i.data.insert(k.into(), v)) };
    let found: Option<(Option<i64>, Option<i64>)> = match kind {
        ItemKind::Note => db.prepare_cached("SELECT space, folder FROM notes WHERE id = ?1").map_err(why)?.query_row([id], |r| Ok((r.get(0)?, r.get(1)?))).optional(),
        ItemKind::Folder => db.prepare_cached("SELECT space, parent, name, pos, color, columns, section, project, due, templates FROM folders WHERE id = ?1").map_err(why)?.query_row([id], |r| {
            put("name", Some(quoted(r.get_ref(2)?.as_str()?)));
            put("pos", Some(number(r.get(3)?)));
            put("color", r.get::<_, Option<String>>(4)?.map(|s| quoted(&s)));
            put("columns", r.get::<_, Option<String>>(5)?.map(|s| quoted(&s)));
            put("section", r.get::<_, bool>(6)?.then(|| "true".to_owned()));
            put("project", r.get::<_, Option<String>>(7)?.map(|s| quoted(&s)));
            put("due", r.get::<_, Option<i32>>(8)?.map(|d| d.to_string()));
            put("templates", r.get::<_, bool>(9)?.then(|| "true".to_owned()));
            Ok((r.get(0)?, r.get(1)?))
        }).optional(),
        ItemKind::Canvas => db.prepare_cached("SELECT space, name, pos, folder FROM canvases WHERE id = ?1").map_err(why)?.query_row([id], |r| {
            put("name", Some(quoted(r.get_ref(1)?.as_str()?)));
            put("pos", Some(number(r.get(2)?)));
            Ok((r.get(0)?, r.get(3)?))
        }).optional(),
        ItemKind::Comment => db.prepare_cached("SELECT c.note, c.data, coalesce(n.space, v.space) FROM comments c LEFT JOIN notes n ON n.id = c.note LEFT JOIN canvases v ON v.id = c.note WHERE c.id = ?1").map_err(why)?.query_row([id], |r| {
            i.data = shape::fields(r.get_ref(1)?.as_str()?);
            Ok((r.get(2)?, r.get(0)?))
        }).optional(),
        ItemKind::Kept => db.prepare_cached("SELECT plugin, key, value, at FROM kept WHERE id = ?1").map_err(why)?.query_row([id], |r| {
            put("plugin", Some(quoted(r.get_ref(0)?.as_str()?)));
            put("key", Some(quoted(r.get_ref(1)?.as_str()?)));
            put("value", Some(r.get_ref(2)?.as_str()?.to_owned()));
            put("at", Some(r.get::<_, i64>(3)?.to_string()));
            Ok((None, None))
        }).optional(),
        ItemKind::Space => db.prepare_cached("SELECT name, look, within FROM spaces WHERE id = ?1").map_err(why)?.query_row([id], |r| {
            put("name", Some(quoted(r.get_ref(0)?.as_str()?)));
            put("look", Some(r.get_ref(1)?.as_str()?).filter(|l| !l.is_empty()).map(quoted));
            put(WITHIN, r.get::<_, Option<i64>>(2)?.map(|w| quoted(&w.to_string())));
            Ok((Some(id), None))
        }).optional(),
        ItemKind::Later(_) | ItemKind::None => Ok(None),
    }.map_err(why)?;
    let Some((space, parent)) = found else { return Ok(None) };
    // Something that a later version put there. This one doesn't know what it is and leaves it as it is.
    if *kind != ItemKind::Comment && let Some(w) = was {
        for (k, v) in w.data.iter().filter(|(k, _)| !KNOWN.contains(&k.as_str())) { i.data.entry(k.clone()).or_insert_with(|| v.clone()); }
    }
    i.space = match space {
        Some(s) => s,
        None => personal(db)?.unwrap_or(0),
    };
    // One that is neither here nor anywhere else is none.
    i.parent = parent.unwrap_or(0);
    if i.parent != 0 && *kind != ItemKind::Comment && !is_there(db, "folders", i.parent)? && known(db, i.parent)?.is_none() { i.parent = 0 }
    // In a folder that this device doesn't have, as a guest's first folder is. One that was removed here is another thing: what was in it
    // was taken out of it, and is there too before that folder goes.
    if let Some(w) = was
        && i.parent == 0 && w.parent != 0 && w.space == i.space && *kind != ItemKind::Comment && !is_there(db, "folders", w.parent)?
        && !(known(db, w.parent)?.is_some() && is_changed(db, w.parent, -1)?)
    {
        i.parent = w.parent;
    }
    if *kind == ItemKind::Canvas && i.parent != 0 { i.data.insert(IN.into(), quoted(&i.parent.to_string())); }
    (i.seq, i.moves) = was.map_or((0, 0), |w| (w.seq, w.moves));
    Ok(Some(i))
}

/// Whether it is in a folder that is gone everywhere. Its key is in a box of that folder, which a new device never hears of, so
/// whoever still has the keys puts it outside. Before there were keys the server let a folder go with things still in it. Those never
/// had a key and wait for one of that folder, so whoever has the key of the space, and so hears of every folder in it, puts them outside too.
fn is_lost(db: &Connection, w: &Item) -> Result<bool> {
    if w.parent == 0 || known(db, w.parent)?.is_some() || keys::ring(db, w.space)?.is_none() { return Ok(false) }
    if !w.lock.is_empty() { return Ok(keys::ring(db, w.parent)?.is_some()) }
    // One that is here, or on its way, isn't gone.
    Ok(w.kind != ItemKind::Comment && !is_there(db, "folders", w.parent)?
        && !db.prepare_cached("SELECT 1 FROM came WHERE item = ?1 UNION ALL SELECT 1 FROM shut WHERE item = ?1").and_then(|mut q| q.exists([w.parent])).map_err(why)?)
}

/// A space as the tables here have it, where one's own is none.
fn home(db: &Connection, space: i64) -> Option<i64> {
    let personal: Option<i64> = db.query_row("SELECT personal FROM sync", [], |r| r.get(0)).ok().flatten();
    (Some(space) != personal).then_some(space)
}

/// Folders, notes and canvases that the server has in this folder, and that are in none here because it wasn't there. When it
/// was there all along, one that was taken out of it just now isn't one of them.
fn waiting(db: &Connection, folder: i64, space: Option<u64>, had: bool) -> Result<[Vec<u64>; 3]> {
    let mut all = [Vec::new(), Vec::new(), Vec::new()];
    for (i, sql) in [
        "SELECT f.id FROM folders f JOIN known k ON k.item = f.id WHERE k.parent = ?1 AND f.parent IS NULL AND f.space IS ?2 AND (?3 = 0 OR NOT EXISTS (SELECT 1 FROM changed WHERE item = f.id))",
        "SELECT n.id FROM notes n JOIN known k ON k.item = n.id WHERE k.parent = ?1 AND n.folder IS NULL AND n.space IS ?2 AND (?3 = 0 OR NOT EXISTS (SELECT 1 FROM changed WHERE item = n.id))",
        "SELECT n.id FROM canvases n JOIN known k ON k.item = n.id WHERE k.parent = ?1 AND n.folder IS NULL AND n.space IS ?2 AND (?3 = 0 OR NOT EXISTS (SELECT 1 FROM changed WHERE item = n.id))",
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
    rune_json::to_string(&json!({ "t": Word::Item.as_str(), "kind": i.kind.as_str(), "item": id.to_string(), "space": i.space.to_string(), "parent": i.parent.to_string(),
        "seq": seq, "moves": moves, "data": rune_json::parse_owned(&wire::object(&i.data)).map_err(why)? })).map_err(why)
}

// The account.

/// Which space is Personal, as it was when they signed in here.
fn personal(db: &Connection) -> Result<Option<i64>> { db.query_row("SELECT personal FROM sync", [], |r| r.get(0)).map_err(why) }

/// Whoever is signed in, from the last time the server said, and the secret of this device.
pub fn signed_in(db: &Connection) -> Result<Option<(Me, String)>> {
    let (live, me, secret): (bool, Option<String>, Option<String>) = db.query_row("SELECT live, me, secret FROM sync", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(why)?;
    let mut me = me.and_then(|m| rune_json::parse_owned(&m).ok()).map(|v| Me::read(&v));
    if let Some(m) = &mut me {
        m.pin(personal(db)?);
        keys::names(db, m)?;
    }
    Ok(me.zip(secret).filter(|_| live))
}

/// Everything that is only known of the server.
const APART: &str = "DELETE FROM changed; DELETE FROM known; DELETE FROM docs; DELETE FROM came; DELETE FROM reached; DELETE FROM yields; DELETE FROM stored; DELETE FROM fresh; DELETE FROM seen; DELETE FROM untold; DELETE FROM asked; DELETE FROM unsaid; DELETE FROM dids WHERE who LIKE '@%'; DELETE FROM settings WHERE key LIKE 'renewed %'; UPDATE sync SET did = 0;";

impl State {
    fn forget(&mut self) {
        *self = State { line: self.line, ..State::default() };
    }

    /// Somebody signed in on this device. Everything that is here is theirs from now on.
    pub fn sign_in(&mut self, db: &mut Connection, me: &str, secret: &str) -> Result<()> {
        self.forget();
        let who = rune_json::parse_owned(me).ok().map(|v| Me::read(&v));
        self.own = who.as_ref().map_or(0, |m| m.id);
        let public = who.as_ref().and_then(|m| m.public);
        let personal = who.and_then(|m| m.personal());
        let t = db.transaction().map_err(why)?;
        t.execute("UPDATE sync SET live = 1, personal = ?1, me = ?2, secret = ?3", params![personal, me, secret]).map_err(why)?;
        t.execute_batch(APART).and_then(|()| t.execute_batch(keys::NONE)).map_err(why)?;
        // This device was signed out without anybody asking for it, and the same person is back.
        if !keys::is_theirs(&t, public)? { keys::no_secret(&t)? }
        t.execute_batch("INSERT INTO changed SELECT id, 'space', 0 FROM spaces;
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
    ///
    /// The secret stays when they didn't choose this, because it may be the only one that is left.
    pub fn sign_out(&mut self, db: &mut Connection, theirs: &[i64], chosen: bool) -> Result<Vec<u64>> {
        self.forget();
        let t = db.transaction().map_err(why)?;
        t.execute("UPDATE sync SET live = 0, personal = NULL, me = NULL, secret = NULL", []).map_err(why)?;
        let mut kept = Vec::new();
        for s in theirs {
            for (table, folder) in [("notes", ", folder = NULL"), ("canvases", ", folder = NULL")] {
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
        t.execute_batch(APART).and_then(|()| t.execute_batch(keys::NONE)).map_err(why)?;
        if chosen { keys::no_secret(&t)? }
        t.commit().map_err(why)?;
        Ok(kept)
    }

    /// Hears once more what the server said last about this person, now that it has answered to a new name for a space, or that
    /// there are keys here that open more of it.
    pub fn met_again(&mut self, db: &mut Connection) -> Result<Option<(Me, bool)>> {
        let text: Option<String> = db.query_row("SELECT me FROM sync", [], |r| r.get(0)).map_err(why)?;
        let Some((text, v)) = text.and_then(|t| rune_json::parse_owned(&t).ok().map(|v| (t, v))) else { return Ok(None) };
        let mut me = Me::read(&v);
        let news = self.met(db, &mut me, &text)?;
        Ok(Some((me, news)))
    }

    /// What the server says about somebody. Spaces that came, went or have another name are something that arrived. `me` has the
    /// names that this device can open after it.
    pub fn met(&mut self, db: &mut Connection, me: &mut Me, text: &str) -> Result<bool> {
        // Whoever paid or made room can have what was refused before.
        self.refused.clear();
        self.own = me.id;
        let old: Option<String> = db.query_row("SELECT me FROM sync", [], |r| r.get(0)).map_err(why)?;
        let mut old = old.and_then(|s| rune_json::parse_owned(&s).ok()).map(|v| Me::read(&v));
        let t = db.transaction().map_err(why)?;
        // What is private goes to Personal, so our server can't say that it is another space from now on.
        t.execute("UPDATE sync SET personal = coalesce(personal, ?1)", [me.personal()]).map_err(why)?;
        let personal = personal(&t)?;
        for m in old.iter_mut().chain([&mut *me]) { m.pin(personal) }
        if let Some(old) = old.as_ref().filter(|o| o.id == me.id && o.epoch != me.epoch) {
            lost(&t, old, me)?;
            self.waits.clear();
            self.went_back = true;
        }
        let others: Vec<i64> = old.iter().filter(|o| o.id == me.id).flat_map(|o| &o.spaces).filter(|s| s.role != Role::Owner).map(|s| s.id).collect();
        if let Some(old) = old.filter(|o| o.id == me.id && o.public.is_some() && me.public.is_some() && o.public != me.public) {
            // Somebody began again, or our server only says so. What that means for a space is looked at once this device has another secret.
            for s in old.spaces.iter().filter(|s| s.role == Role::Owner && me.space(s.id).is_none()) { t.execute("INSERT OR IGNORE INTO missed (space) VALUES (?1)", [s.id]).map_err(why)?; }
            // One that has no secret yet has no keys to lose, and what it heard so far was for the pair from before.
            if keys::secret(&t)?.is_none() {
                for s in old.spaces.iter().filter(|s| s.role == Role::Owner) { t.execute("INSERT OR IGNORE INTO began (space) VALUES (?1)", [s.id]).map_err(why)?; }
            }
            self.waits.clear();
            self.went_back = true;
        }
        t.execute("UPDATE sync SET me = ?1", params![text]).map_err(why)?;
        // Before anything of it is heard, and before its key is looked at.
        for s in me.spaces.iter().filter(|s| !s.made.is_empty() && Some(s.id) != personal) {
            let was: Option<String> = t.prepare_cached("SELECT let_in FROM reached WHERE space = ?1").and_then(|mut q| q.query_row([s.id], |r| r.get(0)).optional()).map_err(why)?;
            if was.is_some_and(|l| !made_at(&l).is_empty() && made_at(&l) != s.made) {
                self.ended.insert(s.id, LAST.load(Ordering::Relaxed));
                is_another(&t, s.id)?;
                self.waits.clear();
            }
        }
        if keys::learn(&t, me)? {
            self.waits.clear();
            self.went_back = true;
        }
        // Words from before there were keys that came with a note from another space. By now somebody has sealed them.
        for space in keys::sealed_since(&t, me, |_| true)? {
            self.waits.clear();
            self.went_back = true;
            t.execute("UPDATE reached SET seq = -1 WHERE space = ?1", [space]).map_err(why)?;
        }
        let had: Vec<(i64, Item)> = {
            let mut q = t.prepare_cached("SELECT item, data FROM known WHERE kind = 'space'").map_err(why)?;
            let rows = q.query_map([], |r| Ok((r.get(0)?, Item { data: shape::fields(r.get_ref(1)?.as_str()?), ..Item::default() }))).map_err(why)?;
            rows.collect::<rusqlite::Result<_>>().map_err(why)?
        };
        // This says all there is about spaces, so what was said before and is still waiting counts no more. One that
        // the window is just hearing about is told again.
        // A name that the server refused is on its way back like that too, and until then the space counts as not known.
        // And one that is going, which the window does once everything was heard. When this comes twice before that, it still goes.
        let on_the_way: Vec<i64> = t.prepare_cached("SELECT DISTINCT item FROM came WHERE folder IN (?1, ?2)").and_then(|mut q| q.query_map([A_SPACE, NO_SPACE], |r| r.get(0)).and_then(Iterator::collect)).map_err(why)?;
        // What this device said itself stays, unless the space is there again: the server doesn't tell of one that isn't known here any more.
        t.execute("DELETE FROM came WHERE folder = ?1 OR folder = ?2 AND json_extract(head, '$.' || ?3) IS NULL", params![A_SPACE, NO_SPACE, MINE]).map_err(why)?;
        for s in &me.spaces { t.prepare_cached("DELETE FROM came WHERE item = ?1 AND folder = ?2").and_then(|mut q| q.execute([s.id, NO_SPACE])).map_err(why)?; }
        let mut news = false;
        // One that this device has no key for is told once it can be read. Until then its name would be a wrong one.
        for s in me.spaces.iter().filter(|s| Some(s.id) != me.personal() && !s.dark) {
            let had = had.iter().find(|(id, _)| *id == s.id).map(|(_, h)| h);
            let look = s.look.clone().or_else(|| had.and_then(|h| says(&h.data, "look"))).unwrap_or_default();
            let data = space_data(&s.name, &look, s.within);
            if !self.waits.contains_key(&s.id) && had.is_some_and(|h| h.data == data) {
                continue;
            }
            let head = space_head(s.id, &s.name, &look, s.within);
            came(&t, s.id, &ItemKind::Space, &rune_json::to_string(&head).map_err(why)?, &[]).and_then(|n| opened(&t, n, ""))?;
            news = true;
        }
        let told = self.waits.iter().filter(|(_, w)| w.now.as_ref().is_some_and(|k| k.kind == ItemKind::Space)).map(|(id, _)| id);
        let missed: HashSet<i64> = t.prepare_cached("SELECT space FROM missed").and_then(|mut q| q.query_map([], |r| r.get(0)).and_then(Iterator::collect)).map_err(why)?;
        // The keys of a space of others go with it. When they are let in again, they get the ones from then.
        for s in others.iter().filter(|id| me.space(**id).is_none()) { t.execute("DELETE FROM rings WHERE item = ?1", [s]).map_err(why)?; }
        let was: HashSet<i64> = had.iter().map(|(id, _)| id).chain(told).chain(&on_the_way).copied().collect();
        for id in was.iter().filter(|id| me.space(**id).is_none() && !missed.contains(id)) {
            let head = json!({ "t": Word::Item.as_str(), "kind": ItemKind::Space.as_str(), "item": id.to_string(), "space": id.to_string(), "gone": true });
            came(&t, *id, &ItemKind::Space, &rune_json::to_string(&head).map_err(why)?, &[])?;
            t.execute("DELETE FROM reached WHERE space = ?1", [id]).map_err(why)?;
            self.ended.insert(*id, LAST.load(Ordering::Relaxed));
            news = true;
        }
        // A key that came with this may be the one that something has waited for.
        news |= self.has_news(&t)?;
        t.commit().map_err(why)?;
        Ok(news)
    }

    /// Whether this device has to hear everything from the start, asked once.
    pub fn went_back(&mut self) -> bool {
        std::mem::take(&mut self.went_back)
    }

    /// How far this device got in each space.
    ///
    /// The server doesn't say what this device did itself, it only answers. When the connection went before that answer, whatever
    /// others did since was heard already, and this would never be. So it is told from where it was when it asked.
    pub fn reached(&mut self, db: &Connection) -> Result<Vec<(i64, i64, String)>> {
        self.heard.clear();
        db.execute("UPDATE reached SET seq = min(seq, (SELECT min(seq) FROM asked WHERE space = reached.space)) WHERE space IN (SELECT space FROM asked)", []).map_err(why)?;
        db.execute("UPDATE reached SET seq = 0 WHERE seq < 0", []).map_err(why)?;
        // One where the first time was cut off in the middle is named too, so that the server says what went since. To a new device it doesn't.
        // Also when all that came of it is still on its way into the notes, or waits for a key: it will be here, and nobody would take it away.
        let mut q = db.prepare_cached("SELECT space, seq, let_in FROM reached UNION ALL SELECT DISTINCT space, 0, '' FROM (SELECT space FROM known WHERE kind <> 'space'
            UNION ALL SELECT CAST(json_extract(head, '$.space') AS INTEGER) FROM came WHERE folder NOT IN (?1, ?2) UNION ALL SELECT CAST(json_extract(head, '$.space') AS INTEGER) FROM shut WHERE kind <> 'space')
            WHERE space <> 0 AND space NOT IN (SELECT space FROM reached)").map_err(why)?;
        q.query_map([A_SPACE, NO_SPACE], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).and_then(Iterator::collect).map_err(why)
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
        self.aside.clear();
        self.sums.clear();
        self.empty.clear();
        self.missed.clear();
        self.unheard.clear();
        self.caught = false;
    }

    /// A line begins, in place of the one before. Whichever of the two gets here first, the later one stays.
    pub fn taken_over(&mut self, line: u64) {
        if line > self.line {
            self.line = line;
            self.cut();
        }
    }

    pub fn is_line(&self, line: u64) -> bool { self.line == line }

    /// Everything was heard. True when it is the first time since the connection is there.
    pub fn caught_up(&mut self) -> bool {
        !std::mem::replace(&mut self.caught, true)
    }

    /// Everything was heard, so also where the things are that went to another space. When that space goes before this device hears of
    /// it, the line ends and this isn't reached. The space that they left doesn't count as heard up to there then, so the server is
    /// asked once more, and says that they left. Nothing is removed here because of a guess.
    pub fn settle(&mut self, db: &mut Connection) -> Result<()> {
        for (space, a) in std::mem::take(&mut self.aside) { reach(db, space, a.to, None)? }
        Ok(())
    }

    // Out.

    /// The document of an item as it was when it was last here, and what of it the server has.
    fn kept(&mut self, db: &Connection, id: i64, kind: &ItemKind) -> Result<(Held, VersionVector)> {
        let (v, sent, data): (i64, Vec<u8>, Vec<u8>) = db.prepare_cached("SELECT v, sent, data FROM docs WHERE item = ?1").map_err(why)?
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(why)?;
        let doc = shape::doc(Some(&data), self.peer)?;
        let is = if *kind == ItemKind::Note { Is::Note(Box::new(shape::note(&doc))) } else { Is::Canvas(shape::things(&doc)) };
        self.held.retain(|h| h.item != id);
        Ok((Held { item: id, doc, v, is }, if sent.is_empty() { VersionVector::default() } else { VersionVector::decode(&sent).map_err(why)? }))
    }

    /// The document of an item with everything in it that is on the disk, and what of it the server has.
    fn folded(&mut self, db: &mut Connection, id: i64, kind: &ItemKind) -> Result<Option<(Held, VersionVector)>> {
        let now = if *kind == ItemKind::Note {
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
                let is = if *kind == ItemKind::Note { Is::Note(Box::new(shape::note(&doc))) } else { Is::Canvas(shape::things(&doc)) };
                Held { item: id, doc, v, is }
            }
        };
        let mut now = now;
        if let (Is::Note(was), Is::Note(now)) = (&held.is, &mut now) && is_unread(db, id)? { learn(now, was); }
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

    /// After an update: notes that say something which the version before didn't know are put together once more, so that it is shown.
    fn read_again(&mut self, db: &mut Connection) -> Result<()> {
        let all: Vec<i64> = db.prepare_cached("SELECT item FROM unread WHERE item NOT IN (SELECT item FROM came) AND item NOT IN (SELECT item FROM shut) LIMIT 200").map_err(why)?
            .query_map([], |r| r.get(0)).and_then(Iterator::collect).map_err(why)?;
        for id in all {
            let doc: Option<Vec<u8>> = db.prepare_cached("SELECT data FROM docs WHERE item = ?1").and_then(|mut q| q.query_row([id], |r| r.get(0)).optional()).map_err(why)?;
            let now = note_row(db, id)?;
            let new = match (now, &doc) { (Some(mut now), Some(doc)) => learn(&mut now, &shape::note(&shape::doc(Some(doc), self.peer)?)), _ => false };
            match known(db, id)?.filter(|_| new) {
                Some(k) => {
                    let n = came(db, id, &k.kind, &item_head(id, &k, k.seq, k.moves)?, &[])?;
                    opened(db, n, &k.lock)?;
                    self.lacks = true;
                }
                None => drop(db.prepare_cached("DELETE FROM unread WHERE item = ?1").and_then(|mut q| q.execute([id])).map_err(why)?),
            }
        }
        Ok(())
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
        self.read_again(db)?;
        if online && fresh {
            // Asked before the connection went, and by now it is clear what became of it.
            db.execute("DELETE FROM asked WHERE item NOT IN (SELECT item FROM changed) AND item NOT IN (SELECT item FROM came) AND item NOT IN (SELECT item FROM shut)", []).map_err(why)?;
        }
        if online && fresh && std::mem::take(&mut self.lost) {
            let all: Vec<i64> = db.prepare_cached("SELECT item FROM known k WHERE parent <> 0 AND lock <> '' AND kind NOT IN ('comment', 'kept', 'space') AND NOT EXISTS (SELECT 1 FROM known WHERE item = k.parent)").map_err(why)?
                .query_map([], |r| r.get(0)).and_then(Iterator::collect).map_err(why)?;
            for id in all {
                let Some(k) = known(db, id)? else { continue };
                if is_lost(db, &k)? { db.execute("INSERT OR IGNORE INTO changed (item, kind, n) VALUES (?1, ?2, 0)", params![id, k.kind]).map_err(why)?; }
            }
        }
        let all: Vec<(i64, ItemKind, i64)> = {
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
        all.sort_by_cached_key(|(id, kind, _)| match kind {
            // Private folders before the space they are in, and the other way round where they are made.
            ItemKind::Space if !is_there(db, "spaces", *id).unwrap_or(true) => (6, usize::from(known(db, *id).ok().flatten().is_none_or(|k| within(&k.data) == 0))),
            // What is inside before what is around it.
            ItemKind::Folder if !is_there(db, "folders", *id).unwrap_or(true) => (5, 64 - std::iter::successors(known(db, *id).ok().flatten(), |k| known(db, k.parent).ok().flatten()).take(64).count()),
            ItemKind::Space => (0, usize::from(here(db, *id, kind, None).ok().flatten().is_some_and(|k| within(&k.data) != 0))),
            ItemKind::Folder => (1, depth(*id)),
            ItemKind::Note => (2, 0),
            ItemKind::Canvas => (3, 0),
            _ => (4, 0),
        });
        let mut out = Vec::new();
        let mut done = 0;
        for (id, kind, n) in all {
            if done >= most {
                break;
            }
            // The server refuses a comment on a note that went. That can come before the note is gone from here, and then nothing else comes
            // that this would be looked at again for. The same when it is gone from here together with its note, and only the mark is left.
            let alone = || Ok::<_, String>(match here(db, id, &kind, None)? {
                Some(c) => kind == ItemKind::Comment && !is_there(db, "notes", c.parent)? && !is_there(db, "canvases", c.parent)?,
                None => known(db, id)?.is_none(),
            });
            if online && (self.away.contains(&id) || self.waits.contains_key(&id) || self.unheard.contains(&id) || self.refused.get(&id) == Some(&n) && !alone()?) {
                continue;
            }
            // What arrived for it is put together with it first.
            if db.prepare_cached("SELECT 1 FROM came WHERE item = ?1").and_then(|mut q| q.exists([id])).map_err(why)? {
                continue;
            }
            // Its keys are not all here, so nothing here is written over what this device can't read.
            if keys::is_shut(db, id)? {
                continue;
            }
            let was = known(db, id)?;
            // The server has it in a place where it isn't here, and its words come next. Until then it isn't known whether it was moved here,
            // or there while this device was signed out, and in the second case it would take what is private back to where others read it.
            if kind.has_words() && here(db, id, &kind, was.as_ref())?.is_some() && db.prepare_cached("SELECT 1 FROM yields WHERE item = ?1").and_then(|mut q| q.exists([id])).map_err(why)? {
                // The one that put it there can be gone before it sent the words, and then they never come. Where nobody else reads it these
                // can be the first. If the others come after all, the server takes only one of both.
                let own = was.as_ref().and_then(|w| me.space(w.space)).is_some_and(|s| s.people.iter().all(|p| p.id == me.id));
                if !(online && fresh && own && kind == ItemKind::Note) { continue }
                db.prepare_cached("DELETE FROM yields WHERE item = ?1").and_then(|mut q| q.execute([id])).map_err(why)?;
            }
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
            let Some(mut now) = now else {
                let Some(was) = was else {
                    clean(db)?;
                    continue;
                };
                // What was said about a note goes with it, or stays with it when the server says that it does.
                if kind == ItemKind::Comment && !is_there(db, "notes", was.parent)? && db.prepare_cached("SELECT 1 FROM changed WHERE item = ?1").and_then(|mut q| q.exists([was.parent])).map_err(why)? {
                    continue;
                }
                // The server removes a space with all that is in it. So what was there has to be somewhere else first. A folder that came
                // into it as it was removed here never goes anywhere, and what is in that waits for it. Then the server is asked at once: it
                // says no, and the space is back with the folder.
                if kind == ItemKind::Space && db.prepare_cached("SELECT 1 FROM changed c JOIN known k ON k.item = c.item WHERE k.space = ?1 AND k.kind <> 'space' AND NOT EXISTS (SELECT 1 FROM folders WHERE space = ?1)").and_then(|mut q| q.exists([id])).map_err(why)? {
                    continue;
                }
                // Its private folders went with it, and each has to be gone first. One that is back brings this one back too: the server says no.
                if kind == ItemKind::Space && private(db, id)?.into_iter().any(|x| !is_there(db, "spaces", x).unwrap_or(true)) { continue }
                // What was in it here is taken out of it there first. Its key is in a box of this folder, and when this device is gone before that
                // is done, nobody else may be able to open it. What can't be sent anyway is not waited for. Whoever may only read there by now
                // takes nothing out of it: the server says no, and it is all back.
                if kind == ItemKind::Folder && level(db, me, id, &was)? == wire::Level::Edit {
                    // What somebody put in there since it was removed here is out of it here too, and nobody was told.
                    let since = db.prepare_cached("INSERT OR IGNORE INTO changed (item, kind, n) SELECT k.item, k.kind, 0 FROM known k WHERE k.parent = ?1 AND k.item NOT IN (SELECT item FROM shut) AND k.item NOT IN (SELECT item FROM came)
                        AND (k.kind = 'note' AND k.item IN (SELECT id FROM notes) OR k.kind = 'folder' AND k.item IN (SELECT id FROM folders) OR k.kind = 'canvas' AND k.item IN (SELECT id FROM canvases))").and_then(|mut q| q.execute([id])).map_err(why)?;
                    if since > 0 { self.stale = true }
                    // And what is just arriving is looked at first.
                    if db.prepare_cached("SELECT 1 FROM came WHERE json_extract(head, '$.parent') = ?1").and_then(|mut q| q.exists([id.to_string()])).map_err(why)? { continue }
                    let inside: Vec<(i64, i64)> = db.prepare_cached("SELECT k.item, c.n FROM known k JOIN changed c ON c.item = k.item WHERE k.parent = ?1 AND k.kind IN ('note', 'folder', 'canvas') AND k.item NOT IN (SELECT item FROM shut)")
                        .and_then(|mut q| q.query_map([id], |r| Ok((r.get(0)?, r.get(1)?))).and_then(Iterator::collect)).map_err(why)?;
                    if inside.iter().any(|(i, n)| self.refused.get(i) != Some(n)) { continue }
                }
                if online && me.space(was.space).is_some_and(|s| s.open || kind == ItemKind::Space) {
                    if kind == ItemKind::Space { self.dropped.insert(id, n); }
                    let what = if kind == ItemKind::Space { Send::DropSpace } else { self.removal(db, id, was.space)? };
                    out.push(Out { item: id, n, what, last: true, more: false });
                    done += 1;
                }
                continue;
            };
            // It leaves the space, and there is no room for it on the server where it goes.
            if let Some(w) = was.as_ref().filter(|w| carried(me, id, w, &now)) {
                if online && fresh {
                    out.push(Out { item: id, n, what: self.removal(db, id, w.space)?, last: true, more: false });
                    done += 1;
                }
                continue;
            }
            // Its note went away just as this was written here. It went with that, unless the note is on its way back.
            if kind == ItemKind::Comment && !is_there(db, "notes", now.parent)? && !is_there(db, "canvases", now.parent)? {
                let back = db.prepare_cached("SELECT 1 FROM came WHERE item = ?1 UNION ALL SELECT 1 FROM shut WHERE item = ?1").and_then(|mut q| q.exists([now.parent])).map_err(why)?;
                if online && fresh && !back {
                    came(db, id, &kind, &rune_json::to_string(&json!({ "t": Word::Item.as_str(), "kind": kind.as_str(), "item": id.to_string(), "gone": true })).map_err(why)?, &[])?;
                    self.lacks = true;
                }
                continue;
            }
            if was.as_ref().is_some_and(|w| w.parent == now.parent && w.space == now.space) && is_lost(db, was.as_ref().unwrap_or(&now))? { now.parent = 0 }
            if kind == ItemKind::Space {
                match &was {
                    Some(w) if w.data == now.data => drop(clean(db)?),
                    _ if !online || !pays(me, id, within(&now.data)) => {}
                    // The server has to know what it is in.
                    None if within(&now.data) != 0 && known(db, within(&now.data))?.is_none() => {}
                    // Another device of theirs made it already, with a key that isn't here yet. The server would keep that one and only say yes,
                    // and what is sealed with another one then could be opened by nobody else.
                    None if keys::ring(db, id)?.is_none() && (has_ring(me, id) || on_server(db, id)?) => {}
                    w => {
                        let name = says(&now.data, "name").unwrap_or_default();
                        let look = says(&now.data, "look").unwrap_or_default();
                        let around = within(&now.data);
                        let Some(body) = keys::space_body(db, me, id, &name, &look, around, w.is_none())? else { continue };
                        let what = if w.is_some() { Send::RenameSpace { name, look, within: around, body } } else { Send::NewSpace { name, look, within: around, body } };
                        out.push(Out { item: id, n, what, last: true, more: false });
                        done += 1;
                    }
                }
                continue;
            }
            let words = kind.has_words();
            if words && !(online && fresh) && self.nothing_heard(db, id)? {
                // Its words may be on their way, and then these are put together with those.
                continue;
            }
            let ready = if words { self.folded(db, id, &kind)? } else { None };
            // Nothing goes out with a key that somebody knows who was removed. The space gets another one first.
            let open = me.space(now.space).is_some_and(|s| s.open) && !keys::turning(db, now.space)?;
            if !online || !open {
                if let Some((h, _)) = ready {
                    self.hold(h);
                }
                continue;
            }
            let level = if kind == ItemKind::Comment { level(db, me, now.parent, was.as_ref().unwrap_or(&now))? } else { level(db, me, id, was.as_ref().unwrap_or(&now))? };
            if n == 0 && kind != ItemKind::Comment && level != wire::Level::Edit {
                // Only marked because it may need another key, or because the server may lack it. Somebody who can edit it does that.
                if let Some((h, _)) = ready { self.hold(h) }
                clean(db)?;
                continue;
            }
            let put = keys::needs_key(db, id, &now, was.as_ref())? || was.as_ref().is_none_or(|w| (w.space, w.parent, &w.data) != (now.space, now.parent, &now.data));
            let news = ready.as_ref().is_some_and(|(h, sent)| !sent.includes_vv(&h.doc.oplog_vv()));
            // Its folder is new too and isn't on its way: another device was faster, and the key of that one is on its way here.
            let early = was.is_none() && now.parent != 0 && kind.has_key() && known(db, now.parent)?.is_none() && !self.away.contains(&now.parent) && !out.iter().any(|o: &Out| o.item == now.parent);
            if early {
                if let Some((h, _)) = ready { self.hold(h) }
                continue;
            }
            if put && now.parent != 0 && kind.has_key() && known(db, now.parent)?.is_some_and(|p| p.space != now.space) {
                // Its folder is on its way to another space and gets another key there. This one is sealed with that, on the next round.
                self.apart = true;
                if let Some((h, _)) = ready { self.hold(h) }
                continue;
            }
            // Also when this device only marked it because it may need another key.
            if put || news || n == 0 && kind.has_key() {
                // Somebody was removed who has the keys of what is around it. Those come first, and this on the next round.
                let around = keys::stale_around(db, &now)?;
                // A comment waits until the device of somebody who can edit the note has done that. What they may not write is refused anyway.
                if !around.is_empty() && level == wire::Level::Comment && kind == ItemKind::Comment { continue }
                if !around.is_empty() && level == wire::Level::Edit {
                    for (at, kind) in around {
                        db.prepare_cached("INSERT OR IGNORE INTO changed (item, kind, n) VALUES (?1, ?2, 0)").and_then(|mut q| q.execute(params![at, kind])).map_err(why)?;
                        self.stale = true;
                    }
                    if let Some((h, _)) = ready { self.hold(h) }
                    continue;
                }
            }
            let mut parts = Vec::new();
            let mut more = false;
            if put {
                let Some(x) = keys::seal(db, id, &now, was.as_ref())? else {
                    // The keys of where it goes aren't here yet, or there are none.
                    if let Some((h, _)) = ready { self.hold(h) }
                    continue;
                };
                more = x.ring.is_some() && was.is_some();
                parts.push(Send::Put { head: x.head, now: Item { lock: x.lock, ..now }, ring: x.ring });
            }
            if let Some((h, sent)) = ready {
                if news && !more {
                    let Some(r) = keys::ring(db, id)? else { self.hold(h); continue };
                    let body = h.doc.export(ExportMode::updates(&sent)).map_err(why)?;
                    parts.push(Send::Up { body: r.newest().seal(&keys::a_body(id), &body), through: h.doc.oplog_vv().encode(), first: sent.is_empty() });
                }
                self.hold(h);
            }
            if parts.is_empty() {
                // A folder that was removed and brought back before anybody heard of it. What came for it meanwhile
                // found no folder and waits outside.
                if kind == ItemKind::Folder && let Some(w) = &was && holds(db, id)? {
                    let head = item_head(id, w, w.seq, w.moves)?;
                    came(db, id, &kind, &head, &[]).and_then(|n| opened(db, n, &w.lock))?;
                    self.lacks = true;
                }
                clean(db)?;
                continue;
            }
            done += 1;
            let count = parts.len();
            out.extend(parts.into_iter().enumerate().map(|(i, what)| Out { item: id, n, what, last: i + 1 == count, more }));
        }
        self.away.extend(out.iter().map(|o| o.item));
        let mut asks = Vec::new();
        for o in &out {
            match &o.what {
                Send::Put { now, .. } => {
                    asks.push((o.item, now.space, Some((now.parent, wire::object(&now.data)))));
                    if let Some(w) = known(db, o.item)?.filter(|w| w.space != now.space) { asks.push((o.item, w.space, None)) }
                }
                Send::Gone { space, .. } => asks.push((o.item, *space, None)),
                _ => {}
            }
        }
        if !asks.is_empty() {
            let t = db.unchecked_transaction().map_err(why)?;
            for (item, space, how) in asks {
                let (parent, data) = how.unzip();
                t.prepare_cached("INSERT INTO asked (item, space, seq, parent, data) SELECT ?1, space, seq, ?3, ?4 FROM reached WHERE space = ?2 ON CONFLICT (item, space) DO UPDATE SET parent = ?3, data = ?4").and_then(|mut q| q.execute(params![item, space, parent, data])).map_err(why)?;
            }
            t.commit().map_err(why)?;
        }
        Ok(out)
    }

    /// That something is removed, with how far this device has heard of it.
    fn removal(&self, db: &Connection, id: i64, space: i64) -> Result<Send> {
        let at: Option<i64> = db.prepare_cached("SELECT seq FROM reached WHERE space = ?1").and_then(|mut q| q.query_row([space], |r| r.get(0)).optional()).map_err(why)?;
        Ok(Send::Gone { space, through: at.max(self.heard.get(&id).copied()).unwrap_or_default().max(1) })
    }

    /// The key of something around what is to be sent has to be changed first, so `pack` has more to give at once.
    pub fn stale(&mut self) -> bool {
        std::mem::take(&mut self.stale)
    }

    /// Notes and canvases whose words the server still has as they were before there were keys. They go once more, in one box.
    pub fn bare(&mut self, db: &Connection, all: &[i64]) -> Result<Vec<(i64, i64, Vec<u8>)>> {
        let mut out = Vec::new();
        for id in all {
            let Some(k) = known(db, *id)?.filter(|k| k.kind.has_words() && !k.lock.is_empty()) else { continue };
            let seq: Option<i64> = db.query_row("SELECT max(seq, 0) FROM reached WHERE space = ?1", [k.space], |r| r.get(0)).optional().map_err(why)?;
            if let Some((seq, b)) = seq.zip(self.snapshot(db, *id)?) { out.push((*id, seq, b)) }
        }
        Ok(out)
    }

    /// Whether something is missing here, or still here that is gone. Only when all that arrived is in the notes and nothing is on its
    /// way, or there would always be a difference. Then everything of that space is told once more, as after a backup: what others
    /// removed goes, and what the server doesn't know is sent again. So nothing is ever removed only because it is missing there.
    /// That should never happen, so when it doesn't help it isn't done again on the same day.
    pub fn amiss(&mut self, db: &Connection, now: i64) -> Result<bool> {
        if self.sums.is_empty() || !self.away.is_empty() || !self.waits.is_empty() || !keys::quiet(db)? || keys::waits(db)? { return Ok(false) }
        let mut found = false;
        for (space, theirs) in std::mem::take(&mut self.sums) {
            self.empty.extend(wordless(db, space)?.into_iter().map(|id| (id, space)));
            let ours = sum(db, space)?;
            if ours == theirs { continue }
            let key = format!("healed {space}");
            let last: Option<i64> = db.prepare_cached("SELECT value FROM settings WHERE key = ?1").and_then(|mut q| q.query_row([&key], |r| r.get::<_, String>(0)).optional()).map_err(why)?.and_then(|v| v.parse().ok());
            if last.is_some_and(|l| (0..86_400).contains(&(now - l))) { continue }
            eprintln!("sandstone: a space isn\u{2019}t as the server has it ({ours} here, {theirs} there), so all of it is told again");
            db.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2", params![key, now.to_string()]).map_err(why)?;
            let t = db.unchecked_transaction().map_err(why)?;
            t.execute("UPDATE docs SET sent = X'' WHERE item IN (SELECT item FROM known WHERE space = ?1)", [space]).map_err(why)?;
            t.execute("UPDATE known SET seq = 0, moves = ?2 WHERE space = ?1 AND kind <> 'space'", [space, THEIRS]).map_err(why)?;
            t.execute("UPDATE reached SET seq = -1 WHERE space = ?1", [space]).map_err(why)?;
            t.execute(ITS, [space, self.own]).map_err(why)?;
            t.commit().map_err(why)?;
            found = true;
        }
        Ok(found)
    }

    /// Whether this device knew of notes without having them when it had heard everything. Mostly their words are just on their way.
    pub fn has_empty(&self) -> bool { !self.empty.is_empty() }

    /// A while later. When one of them is still nowhere to be seen, everything in its space is heard once more, at most once a day: somebody may
    /// have made it and gone before its words went out. Whether that is so for any.
    pub fn hears_empty(&mut self, db: &Connection, now: i64) -> Result<bool> {
        // As long as something is on its way it is asked again after the same time.
        if !self.away.is_empty() || !self.waits.is_empty() || keys::waits(db)? { return Ok(false) }
        let was = std::mem::take(&mut self.empty);
        let mut found = false;
        for space in was.iter().map(|w| w.1).collect::<BTreeSet<_>>() {
            if !wordless(db, space)?.iter().any(|id| was.contains(&(*id, space))) { continue }
            let key = format!("wordless {space}");
            let last: Option<i64> = db.prepare_cached("SELECT value FROM settings WHERE key = ?1").and_then(|mut q| q.query_row([&key], |r| r.get::<_, String>(0)).optional()).map_err(why)?.and_then(|v| v.parse().ok());
            if last.is_some_and(|l| (0..86_400).contains(&(now - l))) { continue }
            db.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2", params![key, now.to_string()]).map_err(why)?;
            db.execute("UPDATE reached SET seq = -1 WHERE space = ?1", [space]).map_err(why)?;
            eprintln!("sandstone: a note is known and not here, so its space is heard once more");
            found = true;
        }
        Ok(found)
    }

    /// Whether there is something to merge since the last `pack`.
    pub fn retells(&mut self, db: &Connection) -> Result<bool> {
        if std::mem::take(&mut self.bare) {
            let me: Option<String> = db.query_row("SELECT me FROM sync", [], |r| r.get(0)).map_err(why)?;
            if let Some(me) = me.and_then(|s| rune_json::parse_owned(&s).ok()).map(|v| Me::read(&v)) {
                let once = std::mem::take(&mut self.reheard);
                let mut now = HashSet::new();
                self.anew.extend(keys::sealed_since(db, &me, |id| !once.contains(&id) && { now.insert(id); true })?);
                self.reheard = &once | &now;
            }
        }
        // Only now, because what arrived since then counted on.
        for space in std::mem::take(&mut self.anew) {
            db.execute("UPDATE reached SET seq = -1 WHERE space = ?1", [space]).map_err(why)?;
            self.retell = true;
        }
        Ok(std::mem::take(&mut self.retell))
    }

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
        if matches!(o.what, Send::Put { .. } | Send::Gone { .. }) { answered(&t, o.item)?; self.sums.clear() }
        match &o.what {
            Send::Put { now, ring, .. } => {
                put_known(&t, o.item, &Item { seq, moves, ..now.clone() })?;
                if let Some((r, over)) = ring { keys::put_ring(&t, o.item, r, over)? }
                if now.kind == ItemKind::Folder {
                    // What is in it that this version doesn't know. Nothing else here would take that along.
                    t.prepare_cached("INSERT OR IGNORE INTO changed (item, kind, n) SELECT item, kind, 0 FROM known WHERE parent = ?1 AND space <> ?2 AND kind NOT IN ('note', 'folder', 'canvas', 'comment', 'kept', 'space')")
                        .and_then(|mut q| q.execute([o.item, now.space])).map_err(why)?;
                }
                // The server says things in the order they happened. So what it said before this was from before it,
                // but for the answer with what somebody else had changed, which has the same number.
                keys::sent(&t, o.item, now.space, seq)?;
                let old: Vec<(i64, String)> = t.prepare_cached("SELECT n, head FROM came WHERE item = ?1").and_then(|mut q| q.query_map([o.item], |r| Ok((r.get(0)?, r.get(1)?))).and_then(Iterator::collect)).map_err(why)?;
                // That answer is how it is now, and nothing that is written down here comes after it.
                let mut told = false;
                for (n, head) in old {
                    let v = rune_json::parse_owned(&head).map_err(why)?;
                    let up = wire::word(&v) == Word::Up;
                    told |= !up && wire::id(&v, "space") == now.space && wire::num(&v, "seq") == seq;
                    if up && wire::id(&v, "space") != now.space {
                        // Its words count wherever it is.
                        let head = json!({ "t": Word::Up.as_str(), "kind": now.kind.as_str(), "item": o.item.to_string(), "space": now.space.to_string(), "parent": now.parent.to_string(), "moves": moves });
                        t.execute("UPDATE came SET head = ?2 WHERE n = ?1", params![n, rune_json::to_string(&head).map_err(why)?]).map_err(why)?;
                    } else if !up && (wire::id(&v, "space") != now.space || wire::num(&v, "seq") < seq) {
                        t.execute("DELETE FROM came WHERE n = ?1", [n]).map_err(why)?;
                    }
                }
                // A folder that was brought back here can have others in it that this device never saw in there.
                if told {
                    lacks = true;
                } else if now.kind == ItemKind::Folder && holds(&t, o.item)? || self.waits.contains_key(&o.item) {
                    // The window is just being told how it was before this answer. It hears this after that.
                    came(&t, o.item, &now.kind, &item_head(o.item, now, seq, moves)?, &[]).and_then(|n| opened(&t, n, &now.lock))?;
                    lacks = true;
                }
            }
            Send::Gone { .. } | Send::DropSpace => {
                if let Send::Gone { space, .. } = &o.what { keys::left(&t, o.item, *space)? }
                self.lost = true;
                self.waits.remove(&o.item);
                let was = known(&t, o.item)?;
                // It was asked to go because it went into another space here, whoever pays for that by now.
                let took = match &was { Some(w) => is_kept(&w.kind) && here(&t, o.item, &w.kind, Some(w))?.is_some_and(|h| h.space != w.space), None => false };
                // Somebody may have said something about it while it was still there for them. That went with it.
                let said: Vec<i64> = t.prepare_cached("SELECT id FROM comments WHERE note = ?1 UNION SELECT id FROM unsaid WHERE note = ?1").and_then(|mut q| q.query_map([o.item], |r| r.get(0)).and_then(Iterator::collect)).map_err(why)?;
                for c in said.into_iter().filter(|_| !took) {
                    came(&t, c, &ItemKind::Comment, &rune_json::to_string(&json!({ "t": Word::Item.as_str(), "kind": ItemKind::Comment.as_str(), "item": c.to_string(), "gone": true })).map_err(why)?, &[])?;
                    lacks = true;
                }
                forget(&t, o.item)?;
                self.anew();
                // A list from just before it went may have put it here once more. It goes again, unless somebody brought it back since.
                if matches!(o.what, Send::DropSpace) && !is_changed(&t, o.item, o.n)? {
                    came(&t, o.item, &ItemKind::Space, &rune_json::to_string(&json!({ "t": Word::Item.as_str(), "kind": ItemKind::Space.as_str(), "item": o.item.to_string(), "space": o.item.to_string(), "gone": true, MINE: true })).map_err(why)?, &[])?;
                    lacks = true;
                }
                // Theirs goes on under a number that the server doesn't know.
                if let Some(kind) = was.map(|w| w.kind).filter(|_| took) {
                    came(&t, o.item, &kind, &rune_json::to_string(&json!({ "t": Word::Anew.as_str(), "kind": kind.as_str(), "item": o.item.to_string() })).map_err(why)?, &[])?;
                    lacks = true;
                }
            }
            Send::Up { through, body, .. } => {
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
                            let head: Option<String> = t.prepare_cached("SELECT head FROM (SELECT n, item, head FROM came UNION ALL SELECT n, item, head FROM shut) WHERE item = ?1 ORDER BY n DESC LIMIT 1").map_err(why)?.query_row([o.item], |r| r.get(0)).optional().map_err(why)?;
                            let v = head.map(|h| rune_json::parse_owned(&h)).transpose().map_err(why)?;
                            v.filter(|v| !wire::yes(v, "gone") && wire::word(v) != Word::Left).map(|v| (wire::kind(&v), wire::id(&v, "space"), wire::id(&v, "parent"), wire::num(&v, "moves")))
                        }
                    };
                    if let Some((kind, space, parent, moves)) = at {
                        let head = json!({ "t": Word::Up.as_str(), "kind": kind.as_str(), "item": o.item.to_string(), "space": space.to_string(), "parent": parent.to_string(), "moves": moves });
                        came(&t, o.item, &kind, &rune_json::to_string(&head).map_err(why)?, body)?;
                        lacks = true;
                    }
                } else if let Some((old, _)) = old {
                    let mut vv = if old.is_empty() { VersionVector::default() } else { VersionVector::decode(&old).map_err(why)? };
                    vv.merge(&VersionVector::decode(through).map_err(why)?);
                    t.execute("UPDATE docs SET sent = ?2 WHERE item = ?1", params![o.item, vv.encode()]).map_err(why)?;
                }
            }
            Send::NewSpace { name, look, within, .. } | Send::RenameSpace { name, look, within, .. } => {
                put_known(&t, o.item, &Item { kind: ItemKind::Space, space: o.item, data: space_data(name, look, *within), ..Item::default() })?;
                if matches!(o.what, Send::NewSpace { .. }) {
                    keys::counts_now(&t, o.item)?;
                    self.dropped.remove(&o.item);
                }
            }
        }
        // Its words can be taken when its place was not.
        if o.last && !self.missed.remove(&o.item) && !o.more {
            t.execute("DELETE FROM changed WHERE item = ?1 AND n = ?2", [o.item, o.n]).map_err(why)?;
        }
        t.commit().map_err(why)?;
        let place = match &o.what {
            Send::Put { now, .. } => now.kind == ItemKind::Folder,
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
    pub fn refused(&mut self, db: &mut Connection, o: &Out, code: &Why, seq: i64) -> Result<bool> {
        // Whether its place was refused just before its words. The server says no to those too then, and that says nothing about them.
        let astray = o.last && self.missed.remove(&o.item);
        if o.last { self.away.remove(&o.item); } else { self.missed.insert(o.item); }
        if *code == Why::Gone && matches!(o.what, Send::Put { .. }) {
            // The server may have taken what was asked before this one, that it goes from where it was, and that answer never came here.
            db.execute("DELETE FROM asked WHERE item = ?1 AND data IS NOT NULL", [o.item]).map_err(why)?;
        } else if matches!(o.what, Send::Put { .. } | Send::Gone { .. }) { answered(db, o.item)? }
        if matches!(o.what, Send::DropSpace) { self.dropped.remove(&o.item); }
        // Another device was first, with its key or with its words, and those are on their way here. Until then nothing more goes out for it,
        // or both would have counted the same words, each in its own way.
        if *code == Why::Key {
            // They can be here already, and only not put in their place yet.
            let here = self.waits.contains_key(&o.item) || db.prepare_cached("SELECT 1 FROM came WHERE item = ?1 UNION ALL SELECT 1 FROM shut WHERE item = ?1").and_then(|mut q| q.exists([o.item])).map_err(why)?;
            if here || astray || !matches!(o.what, Send::Up { first: true, .. }) || !self.nothing_heard(db, o.item)? { return Ok(false) }
            self.unheard.insert(o.item);
            if self.second.insert(o.item) { return Ok(false) }
            // They didn't come, although the server has them.
            self.second.remove(&o.item);
            let Some(k) = known(db, o.item)? else { return Ok(false) };
            db.execute("UPDATE reached SET seq = -1 WHERE space = ?1", [k.space]).map_err(why)?;
            return Ok(true);
        }
        // Somebody wrote in what was removed here. Those words came before this answer, and when they are new here it stays. Otherwise
        // it is removed once more, with everything up to there heard.
        if *code == Why::Again && matches!(o.what, Send::Gone { .. }) && seq > 0 {
            self.heard.insert(o.item, seq);
            return Ok(false);
        }
        // It went while this was on its way, and that was heard before this. What is here now goes as something new.
        if *code == Why::Gone && matches!(&o.what, Send::Put { head, .. } if head.get("kind").is_none()) && known(db, o.item)?.is_none() { return Ok(false) }
        if *code == Why::Gone && let Send::Put { head, now, .. } = &o.what && head.get("kind").is_some() && matches!(now.kind, ItemKind::Note | ItemKind::Folder | ItemKind::Canvas) && known(db, o.item)?.is_none() {
            // It is new for the server, which doesn't take it although the place for it is there. So the server has it somewhere else, where
            // this person can't see it any more, as when they took it with them and were removed from that space meanwhile.
            let me: Option<String> = db.query_row("SELECT me FROM sync", [], |r| r.get(0)).map_err(why)?;
            let there = me.and_then(|s| rune_json::parse_owned(&s).ok()).is_some_and(|v| Me::read(&v).space(now.space).is_some_and(|s| s.open));
            if there && (now.parent == 0 || known(db, now.parent)?.is_some_and(|p| p.space == now.space)) {
                came(db, o.item, &now.kind, &rune_json::to_string(&json!({ "t": Word::Anew.as_str(), "kind": now.kind.as_str(), "item": o.item.to_string() })).map_err(why)?, &[])?;
                self.lacks = true;
                return Ok(false);
            }
        }
        // It was refused in a space where it isn't any more: a comment goes along when its note is taken elsewhere, and that can be heard
        // before this answer. So it is told again, where it is now.
        if let Send::Put { now, .. } = &o.what {
            let was = known(db, o.item)?;
            if here(db, o.item, &now.kind, was.as_ref())?.is_some_and(|h| h.space != now.space) { return Ok(false) }
        }
        self.refused.insert(o.item, o.n);
        // `gone` can also mean the place it was moved to. When the item itself is gone the server says so by itself,
        // so nothing is ever removed here because of an answer.
        if *code != Why::Access {
            return Ok(false);
        }
        let new = if let Send::Put { now, .. } = &o.what { Some(now.kind.clone()) } else { None };
        // A folder that can't go to another space stays where it is with all that is in it. What moved along would wait for it for ever.
        let mut along = known(db, o.item)?.filter(|k| k.kind == ItemKind::Folder).map(|k| went_along(db, o.item, k.space)).transpose()?.unwrap_or_default();
        // Whoever may only read there by now gets the same answer about everything else they did there. All of it goes back at once: a note
        // can't go back into a folder that they removed, and would be taken out of it over and over.
        if let Some(k) = known(db, o.item)?.filter(|k| k.kind != ItemKind::Space) {
            let me: Option<String> = db.query_row("SELECT me FROM sync", [], |r| r.get(0)).map_err(why)?;
            if let Some(me) = me.and_then(|s| rune_json::parse_owned(&s).ok()).map(|v| Me::read(&v)) && level(db, &me, o.item, &k)? != wire::Level::Edit {
                let all: Vec<i64> = db.prepare_cached("SELECT k.item FROM known k JOIN changed c ON c.item = k.item WHERE k.space = ?1 AND k.kind IN ('note', 'folder', 'canvas')")
                    .and_then(|mut q| q.query_map([k.space], |r| r.get(0)).and_then(Iterator::collect)).map_err(why)?;
                for id in all {
                    if id != o.item && !along.contains(&id) && let Some(k) = known(db, id)? && level(db, &me, id, &k)? != wire::Level::Edit { along.push(id) }
                }
            }
        }
        let mut again = self.put_back(db, o.item, new)?;
        for id in along { again |= self.put_back(db, id, None)? }
        Ok(again)
    }

    /// Whether the server never took words of it from this device, and none came from there.
    fn nothing_heard(&self, db: &Connection, id: i64) -> Result<bool> {
        Ok(db.prepare_cached("SELECT 1 FROM docs WHERE item = ?1 AND length(sent) > 1").and_then(|mut q| q.exists([id])).map(|x| !x).map_err(why)?)
    }

    /// It isn't theirs to change, so it goes back to how the server has it. What they wrote in it goes to their own notes, because they
    /// could write there as they did it, and so does something new. True when the server has to say it once more.
    fn put_back(&mut self, db: &mut Connection, id: i64, new: Option<ItemKind>) -> Result<bool> {
        let k = known(db, id)?;
        let Some(kind) = k.as_ref().map(|k| k.kind.clone()).or(new) else { return Ok(false) };
        if k.is_none() && kind == ItemKind::Comment { self.mute.insert(id); }
        let place = here(db, id, &kind, k.as_ref())?.map(|h| h.space);
        let own: Option<i64> = db.query_row("SELECT personal FROM sync", [], |r| r.get(0)).map_err(why)?;
        if !self.is_agent(db)? && place.is_some() && (place != own || k.as_ref().is_some_and(|k| Some(k.space) != own)) && if k.is_some() { kind.has_words() && self.unsent(db, id, &kind)? } else { matches!(kind, ItemKind::Note | ItemKind::Folder | ItemKind::Canvas) } {
            came(db, id, &kind, &rune_json::to_string(&json!({ "t": Word::Home.as_str(), "kind": kind.as_str(), "item": id.to_string() })).map_err(why)?, &[])?;
            self.lacks = true;
            return Ok(false);
        }
        let Some(k) = k else { return Ok(false) };
        // They aren't in that space any more, and that it goes was heard before this answer. Its old name isn't put over that.
        if k.kind == ItemKind::Space {
            let me: Option<String> = db.query_row("SELECT me FROM sync", [], |r| r.get(0)).map_err(why)?;
            if me.and_then(|s| rune_json::parse_owned(&s).ok()).is_some_and(|v| Me::read(&v).space(id).is_none()) { return Ok(false) }
        }
        let t = db.transaction().map_err(why)?;
        t.execute("DELETE FROM changed WHERE item = ?1", [id]).map_err(why)?;
        if k.kind == ItemKind::Space {
            let head = space_head(id, &says(&k.data, "name").unwrap_or_default(), &says(&k.data, "look").unwrap_or_default(), within(&k.data));
            t.execute("DELETE FROM known WHERE item = ?1", [id]).map_err(why)?;
            came(&t, id, &ItemKind::Space, &rune_json::to_string(&head).map_err(why)?, &[]).and_then(|n| opened(&t, n, ""))?;
            t.commit().map_err(why)?;
            return Ok(false);
        }
        self.anew();
        t.execute("DELETE FROM docs WHERE item = ?1", [id]).map_err(why)?;
        t.execute("DELETE FROM known WHERE item = ?1", [id]).map_err(why)?;
        t.execute("UPDATE reached SET seq = -1 WHERE space = ?1", [k.space]).map_err(why)?;
        // What was changed here must not win when the server says how it is.
        t.execute("INSERT OR IGNORE INTO yields (item) VALUES (?1)", [id]).map_err(why)?;
        t.commit().map_err(why)?;
        Ok(true)
    }

    /// A note as one update in the place of the many that the server has, when nothing is missing in it.
    ///
    /// It is sealed, as all that leaves this device.
    pub fn snapshot(&mut self, db: &Connection, item: i64) -> Result<Option<Vec<u8>>> {
        let Some(r) = keys::to_write(db, item)?.filter(|_| !keys::is_shut(db, item).unwrap_or(true)) else { return Ok(None) };
        let waits = db.prepare_cached("SELECT 1 FROM came WHERE item = ?1").and_then(|mut q| q.exists([item])).map_err(why)?;
        if waits {
            return Ok(None);
        }
        let all: Option<Vec<u8>> = db.prepare_cached("SELECT data FROM docs WHERE item = ?1").map_err(why)?.query_row([item], |r| r.get(0)).optional().map_err(why)?;
        Ok(all.map(|b| r.newest().seal(&keys::a_body(item), &b)))
    }

    // In.

    /// Keeps what arrived, and how far that is. True when there is something for the notes in it.
    pub fn keep(&mut self, db: &mut Connection, all: &[(Say, String)]) -> Result<bool> {
        let t = db.transaction().map_err(why)?;
        let mut news = false;
        for (s, head) in all {
            match s.t {
                // What spaces there are is only in what it says about the person.
                Word::Item | Word::Left | Word::Up if s.kind != ItemKind::Space => {
                    // It can have come from any of the others, which nobody says when it is seen here.
                    if s.t == Word::Left || s.moves % wire::A_MOVE != 0 && s.t == Word::Item { self.sums.clear() } else if s.t == Word::Item { self.sums.remove(&s.space); }
                    let kind = if s.t == Word::Left { known(&t, s.item)?.map(|k| k.kind).unwrap_or_default() } else { s.kind.clone() };
                    let n = came(&t, s.item, &kind, head, &s.body)?;
                    // Somebody else can seal the last of that space before this is looked at. It is from before that all the same.
                    if s.t == Word::Up && !keys::is_sealed(&s.body) && !keys::whole(&t, s.space)? { t.prepare_cached("UPDATE came SET bare = 1 WHERE n = ?1").and_then(|mut q| q.execute([n])).map_err(why)?; }
                    // Only what somebody else did after this device had all of that space can be new to anybody.
                    if s.t == Word::Up && (s.by == 0 || s.by == self.own || !t.prepare_cached("SELECT 1 FROM reached WHERE space = ?1").and_then(|mut q| q.exists([s.space])).map_err(why)?) {
                        t.execute("UPDATE came SET old = 1 WHERE n = last_insert_rowid()", []).map_err(why)?;
                    }
                    // Others can have the same number, so this one counts as reached only with the next.
                    let seq = self.aside.get_mut(&s.space).map_or(s.seq - 1, |a| { a.to = a.to.max(s.seq - 1); a.from });
                    reach(&t, s.space, seq, None)?;
                    news = true;
                }
                Word::Away => {
                    let a = self.aside.entry(s.space).or_insert(Aside { from: s.seq - 1, to: s.seq - 1 });
                    reach(&t, s.space, a.from, None)?;
                }
                Word::Here => {
                    // It was removed and made again, and this device only saw what there was after that.
                    let was: Option<(i64, String)> = t.prepare_cached("SELECT seq, let_in FROM reached WHERE space = ?1").and_then(|mut q| q.query_row([s.space], |r| Ok((r.get(0)?, r.get(1)?))).optional()).map_err(why)?;
                    if was.is_some_and(|(seq, l)| seq > s.seq || !l.is_empty() && made_at(&l) != made_at(&s.let_in)) { self.ended.insert(s.space, LAST.load(Ordering::Relaxed)); }
                    news |= left_behind(&t, s.space)?;
                    let seq = self.aside.get_mut(&s.space).map_or(s.seq, |a| { a.to = a.to.max(s.seq); a.from });
                    reach(&t, s.space, seq, Some(&s.let_in))?;
                    if !s.sum.is_empty() { self.sums.insert(s.space, s.sum.clone()); }
                    if let Some(has) = &s.has {
                        // A guest: what isn't in there is not theirs to see any more.
                        let has: HashSet<i64> = has.iter().copied().collect();
                        let had: Vec<(i64, ItemKind)> = {
                            let mut q = t.prepare_cached("SELECT item, kind FROM known WHERE space = ?1 AND kind <> 'space' AND kind <> 'comment'").map_err(why)?;
                            q.query_map([s.space], |r| Ok((r.get(0)?, r.get(1)?))).and_then(Iterator::collect).map_err(why)?
                        };
                        for (id, kind) in had.iter().filter(|(id, _)| !has.contains(id)) {
                            let head = json!({ "t": Word::Left.as_str(), "kind": kind.as_str(), "item": id.to_string(), "space": s.space.to_string() });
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

    /// What is in a folder that arrived together with it goes in there, and a folder comes before those in it. A space goes last, so
    /// that whatever is still in it then can come home.
    fn nest(&self, all: &mut Vec<Came>) {
        all.sort_by_key(|c| matches!(c, Came::NoSpace(_)));
        let gone: HashSet<u64> = all.iter().filter_map(|c| if let Came::NoFolder(id) = c { Some(*id) } else { None }).collect();
        // A folder that gets another number takes what is in it along, also what arrived together with that.
        let anew: HashMap<u64, u64> = all.iter().filter_map(|c| if let Came::Anew { kind: ItemKind::Folder, was, now, .. } = c { Some((*was, *now)) } else { None }).collect();
        for c in all.iter_mut() {
            let up = match c {
                Came::Folder(f, ..) => Some(&mut f.parent),
                Came::Note(h, ..) => Some(&mut h.folder),
                Came::Canvas(c, _) => Some(&mut c.folder),
                _ => None,
            };
            if let Some(up) = up && let Some(now) = up.and_then(|p| anew.get(&p)) { *up = Some(*now) }
            match c {
                Came::Folder(f, ..) => drop(f.parent.take_if(|p| gone.contains(p))),
                Came::Note(h, _) => drop(h.folder.take_if(|p| gone.contains(p))),
                Came::Canvas(c, _) => drop(c.folder.take_if(|p| gone.contains(p))),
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
                Came::Canvas(c, _) if c.folder.is_none() => c.folder = to(c.id),
                _ => {}
            }
        }
        let up: HashMap<u64, u64> = all.iter().filter_map(|c| if let Came::Folder(f, ..) = c { Some((f.id, f.parent?)) } else { None }).collect();
        all.sort_by_key(|c| match c {
            Came::Space(_) => 0,
            Came::Folder(f, ..) => 1 + std::iter::successors(up.get(&f.id), |p| up.get(p)).take(64).count(),
            Came::NoSpace(_) => 101,
            _ => 100,
        });
    }

    fn merge_one(&mut self, db: &mut Connection, id: i64, shown: &[u64]) -> Result<Vec<Came>> {
        let all: Vec<(i64, String, Vec<u8>, bool, Option<String>, bool)> = {
            let mut q = db.prepare_cached("SELECT n, head, data, old, lock, bare FROM came WHERE item = ?1 ORDER BY n").map_err(why)?;
            q.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))).and_then(Iterator::collect).map_err(why)?
        };
        let was = known(db, id)?;
        let mut now = was.clone();
        // The server forgets all of a space that is removed, also how often something in it was moved. What was taken out of it just
        // before that is new there, and begins at none again.
        let mut mine = None;
        let mut over = |db: &Connection, space: i64| -> Result<bool> {
            if mine.is_none() {
                let me: Option<String> = db.query_row("SELECT me FROM sync", [], |r| r.get(0)).map_err(why)?;
                mine = Some(me.and_then(|s| rune_json::parse_owned(&s).ok()).map(|v| Me::read(&v)));
            }
            Ok(mine.iter().flatten().any(|m| m.space(space).is_none()))
        };
        let (mut ups, mut gone, mut by, mut theirs) = (Vec::new(), false, (0, 0), None);
        let mut ring: Option<(Ring, Vec<u8>)> = None;
        let mut twin = false;
        let (mut merged, mut passed, mut anew, mut ours, mut out, mut ended) = (Vec::new(), false, None, false, false, None);
        // What it is, when the server only ever said that it is gone.
        let mut went = ItemKind::default();
        let (mut homes, mut mine, mut remade) = (None, false, false);
        for (n, head, body, old, own, bare) in &all {
            let v = rune_json::parse_owned(head).map_err(why)?;
            let (t, space, seq, moves) = (wire::word(&v), wire::id(&v, "space"), wire::num(&v, "seq"), wire::num(&v, "moves"));
            match t {
                Word::Item if wire::yes(&v, "gone") => {
                    (gone, now, ended) = (true, None, Some(space));
                    if wire::kind(&v) != ItemKind::None { went = wire::kind(&v) }
                    ups.clear();
                    keys::unshut(db, id)?;
                    mine = wire::yes(&v, MINE);
                    if !mine { self.graves.insert(id, Grave { moves, space, n: *n }); }
                }
                Word::Anew => anew = Some(wire::kind(&v)),
                Word::Home => homes = Some(wire::kind(&v)),
                Word::Left => if now.as_ref().is_none_or(|k| k.space == space) {
                    (gone, now, ended) = (true, None, None);
                    remade = wire::yes(&v, REMADE);
                    ups.clear();
                    keys::left(db, id, space)?;
                },
                Word::Item => {
                    if now.is_none() && let Some(g) = self.graves.get(&id) && g.counts(space, moves, &self.ended) && !over(db, g.space)? {
                        merged.push(*n);
                        continue;
                    }
                    let kind = wire::kind(&v);
                    // Each space counts for itself, and what is heard last of two isn't always the later one.
                    let later = now.as_ref().is_none_or(|k| moves > k.moves || moves == k.moves && (k.space != space || seq == 0 || seq >= k.seq))
                        || now.as_ref().is_some_and(|k| moves < k.moves && k.space != space) && over(db, now.as_ref().map_or(0, |k| k.space))? && !over(db, space)?;
                    // A computer that was put back to an older copy of itself hears all of it again, also where this was before it came where it
                    // is. The keys from then may open words that are still on their way, but they don't take the place of the later ones.
                    if own.is_none() && !later && kind.has_key() && now.as_ref().is_some_and(|k| !k.lock.is_empty()) && (ring.is_some() || keys::ring(db, id)?.is_some()) {
                        let waits = &self.waits;
                        let of = |i: i64| match waits.get(&i).and_then(|w| w.ring.as_ref()) { Some(r) => Ok(Some(r.0.clone())), None => keys::ring(db, i) };
                        if let Some(r) = keys::older(id, &v, of)? {
                            match &mut ring { Some((has, _)) => drop(has.spares(&r)), None => keys::spare(db, id, &r)? }
                        }
                        passed |= keys::passed(db, id, moves, space, seq)?;
                        merged.push(*n);
                        continue;
                    }
                    let x = if let Some(lock) = own {
                        // This device wrote it down itself.
                        keys::Opened { data: wire::data(v.get("data")), lock: lock.clone(), ring: None, ours: false, back: false, twin: false }
                    } else {
                        let waits = &self.waits;
                        let of = |i: i64| if i == id && ring.is_some() { Ok(ring.as_ref().map(|r| r.0.clone())) } else {
                            match waits.get(&i).and_then(|w| w.ring.as_ref()) { Some(r) => Ok(Some(r.0.clone())), None => keys::ring(db, i) }
                        };
                        match keys::open(db, id, now.as_ref(), &v, of)? {
                            keys::Head::Is(x) => x,
                            // What is known is later than this, so there is nothing in it to wait for.
                            // And what was found not to be so a moment ago isn't waited for either, when it is told twice.
                            keys::Head::Needs(_) if !later || ours && now.as_ref().is_some_and(|k| (k.seq, k.moves, k.space) == (seq, moves, space)) => {
                                merged.push(*n);
                                continue;
                            }
                            keys::Head::Needs(needs) => {
                                keys::shut(db, *n, &kind, needs)?;
                                continue;
                            }
                        }
                    };
                    if x.ring.is_some() { ring = x.ring }
                    twin |= x.twin;
                    if own.is_none() { passed |= keys::passed(db, id, moves, space, seq)? }
                    by = (wire::id(&v, "by"), wire::num(&v, "at"));
                    gone = false;
                    if later {
                        // The same can be told twice, when the connection went in between. What was found the first time still holds.
                        if own.is_some() || x.lock.is_empty() || now.as_ref().is_none_or(|k| k.lock != x.lock) { (ours, out) = (x.ours, x.back) }
                        now = Some(Item { kind, space, parent: wire::id(&v, "parent"), data: x.data, seq, moves, lock: x.lock });
                    }
                }
                Word::Up => {
                    if now.is_none() && let Some(g) = self.graves.get(&id) && g.counts(space, moves, &self.ended) && !over(db, g.space)? {
                        merged.push(*n);
                        continue;
                    }
                    // Words from before there were keys that this device has itself, because it took the note along to this space. They say nothing
                    // new, and refusing them would keep it from sealing them.
                    if !*bare && !keys::is_sealed(body) && keys::whole(db, space)? && has_words(db, id, body)? {
                        merged.push(*n);
                        continue;
                    }
                    // One before this waits for its keys, and this one can build on that. And where a note is comes with a key, never with
                    // its words. Otherwise our server could put it with others, and what is written next would be sealed for them.
                    let unsealed = !*bare && !keys::is_sealed(body);
                    if keys::is_shut(db, id)? || now.is_none() && keys::is_homeless(db, id, space)? {
                        self.bare |= unsealed;
                        keys::shut(db, *n, &wire::kind(&v), id)?;
                        continue;
                    }
                    let stored = if ring.is_none() { keys::ring(db, id)? } else { None };
                    let Some(words) = keys::body(db, id, space, ring.as_ref().map(|r| &r.0).or(stored.as_ref()), body, *bare)? else {
                        self.bare |= unsealed;
                        keys::shut(db, *n, &wire::kind(&v), id)?;
                        continue;
                    };
                    if now.is_none() {
                        gone = false;
                        now = Some(Item { kind: wire::kind(&v), space, parent: wire::id(&v, "parent"), data: Details::new(), seq: 0, moves, lock: String::new() });
                    }
                    if let Some(k) = now.as_mut().filter(|k| k.lock.is_empty() && k.space != space && moves >= k.moves) && !keys::is_homeless(db, id, space)? {
                        // Nobody writes in it where it isn't any more, so this is where it is.
                        (k.space, k.parent, k.seq, k.moves) = (space, wire::id(&v, "parent"), 0, moves);
                    }
                    ups.push(words);
                    if !old && wire::id(&v, "by") != 0 {
                        theirs = Some((wire::id(&v, "by"), wire::num(&v, "at")));
                    }
                }
                _ => {}
            }
            merged.push(*n);
        }
        if passed && ring.is_none() { keys::free_words(db, id)? }
        if !ups.is_empty() || gone {
            self.unheard.remove(&id);
            self.second.remove(&id);
        }
        if merged.is_empty() {
            // All of it waits for its keys.
            return Ok(Vec::new());
        }
        // The space it was in is gone, and what is in the one that has its number now never had this. Here it was taken somewhere else before that
        // was heard, so it is new there, as when this device had seen the space go.
        if now.is_none() && gone && remade && anew.is_none() && let Some(w) = &was && here(db, id, &w.kind, Some(w))?.is_some_and(|h| h.space != w.space) {
            self.waits.insert(id, Wait { seen: merged, now: None, doc: None, aside: false, parent: 0, space: 0, ring: None });
            db.prepare_cached("INSERT OR IGNORE INTO changed (item, kind, n) SELECT ?1, ?2, 0 WHERE ?2 <> 'comment' OR EXISTS (SELECT 1 FROM comments WHERE id = ?1 AND by_id = ?3)").and_then(|mut q| q.execute(params![id, w.kind, self.own])).map_err(why)?;
            forget(db, id)?;
            self.anew();
            return Ok(Vec::new());
        }
        // It is gone from a space that they took it out of, for themselves. What they have stays, whoever removed it there.
        if now.is_none() && gone && anew.is_none() && let Some(w) = &was && took_out(db, id, w, ended == Some(w.space))? { anew = Some(w.kind.clone()) }
        if let Some(kind) = anew.filter(|_| now.is_none()) {
            self.waits.insert(id, Wait { seen: merged, now: None, doc: None, aside: false, parent: 0, space: 0, ring: None });
            let now = crate::doc::new_id();
            return Ok(vec![Came::Anew { kind, was: id as u64, now, said: self.along(db, id, now)? }]);
        }
        // Unless the server just said that it is gone, which does the same.
        if let Some(kind) = homes.filter(|_| !gone) && let Some(at) = here(db, id, &kind, was.as_ref())?.map(|h| h.space) {
            let known = was.is_some();
            let mut h = Home { closed: Some(was.as_ref().map_or(at, |w| w.space) as u64), ..Home::default() };
            if known {
                if self.unsent(db, id, &kind)? { self.copies(db, id, &mut h)? }
            } else {
                match kind {
                    ItemKind::Note => h.notes.push(id as u64),
                    ItemKind::Canvas => h.canvases.push(id as u64),
                    _ => (h.folders, h.notes, h.canvases) = untold_in(db, id)?,
                }
            }
            if !known || !h.again.is_empty() {
                self.waits.insert(id, Wait { seen: merged, now: None, doc: None, aside: false, parent: 0, space: 0, ring: None });
                return Ok(vec![Came::Home(h)]);
            }
        }
        let Some(k) = now.clone() else {
            let kind = was.map_or(went, |w| w.kind);
            self.waits.insert(id, Wait { seen: merged, now: None, doc: None, aside: false, parent: 0, space: 0, ring: ring.clone() });
            // This device removed it, and somebody brought it back since. It is made again.
            if mine && known(db, id)?.is_none() && is_changed(db, id, -1)? { return Ok(Vec::new()) }
            // The same, when the server says so before it answers this device.
            if gone && kind == ItemKind::Space && let Some(n) = self.dropped.get(&id) && is_there(db, "spaces", id)? && is_changed(db, id, *n)? {
                forget(db, id)?;
                self.anew();
                return Ok(Vec::new());
            }
            return if gone { self.gone(db, id, &kind) } else { Ok(Vec::new()) };
        };
        let mut local = here(db, id, &k.kind, was.as_ref())?;
        // In a folder that is gone everywhere is the same as outside, where somebody else just put it.
        if let Some((l, w)) = local.as_mut().zip(was.as_ref()) && l.parent == w.parent && w.lock.is_empty() && is_lost(db, w)? { l.parent = 0 }
        if k.kind.has_words() && (twin || !ups.is_empty() && self.nothing_heard(db, id)? && is_apart(db, id, &ups)?) {
            // What was counted here has nothing to do with how the other one counted the same words. Put together they would be there twice.
            let n = db.prepare_cached("DELETE FROM docs WHERE item = ?1").and_then(|mut q| q.execute([id])).map_err(why)?;
            if n > 0 { self.anew() }
        }
        let yields = db.prepare_cached("SELECT 1 FROM yields WHERE item = ?1").and_then(|mut q| q.exists([id])).map_err(why)?;
        let had = local.is_some();
        // It is here from before somebody signed in, and nothing says yet that both are the same. When the server has it in another
        // place, what is here isn't put in there for others to read. It stays in the history of the note.
        // This device put it there and never heard that the server took it. Whatever is different here is later than that, and nothing
        // is somewhere that this person didn't put it.
        let sent = db.prepare_cached("SELECT parent, data FROM asked WHERE item = ?1 AND space = ?2 AND data IS NOT NULL").and_then(|mut q| q.query_row([id, k.space], |r| Ok((r.get::<_, i64>(0)?, shape::fields(r.get_ref(1)?.as_str()?)))).optional()).map_err(why)?
            .map(|(parent, data)| Item { parent, data, ..k.clone() });
        let place = |i: &Item| (i.space, i.parent);
        let strange = sent.is_none() && k.kind.has_key() && keys::ring(db, id)?.is_none() && local.as_ref().is_some_and(|l| place(l) != place(&k));
        // The same for one that was known before there were keys, or before somebody began again: nothing says that who has it there may
        // read what is here. It is a new one then, or it is looked at once more as if it had never been known.
        let unkeyed = strange && !k.lock.is_empty() && was.as_ref().is_some_and(|w| w.lock.is_empty() && place(w) != place(&k));
        // It was in a space that this person isn't in any more, and our server has it as it was somewhere else before, because a backup took its
        // place. Nothing that was written in there since belongs where it is now.
        if out {
            // Its words begin anew, so that what isn't in them doesn't look as if somebody had removed it. And the window can ask for this once
            // more, after it heard that the space is gone.
            self.anew();
            db.prepare_cached("DELETE FROM docs WHERE item = ?1").and_then(|mut q| q.execute([id])).map_err(why)?;
            db.prepare_cached("INSERT OR IGNORE INTO yields (item) VALUES (?1)").and_then(|mut q| q.execute([id])).map_err(why)?;
        }
        let yields = yields || strange && was.is_none() || out;
        let (apart, again) = (Wait { seen: Vec::new(), now: None, doc: None, aside: false, parent: 0, space: 0, ring: None }, |kind: &ItemKind| vec![Came::Anew { kind: kind.clone(), was: id as u64, now: crate::doc::new_id(), said: Vec::new() }]);
        if unkeyed || yields && had && k.kind == ItemKind::Folder {
            let stays = match k.kind {
                // What is in it stays where it is, in a folder of its own, unless all of that comes too, is waiting for the key of the folder,
                // or has come before it.
                ItemKind::Folder => db.prepare_cached("SELECT 1 FROM (SELECT id FROM notes WHERE folder = ?1 UNION ALL SELECT id FROM canvases WHERE folder = ?1 UNION ALL SELECT id FROM folders WHERE parent = ?1) WHERE id NOT IN (SELECT item FROM came)
                    AND id NOT IN (SELECT item FROM shut) AND id NOT IN (SELECT item FROM known WHERE parent = ?1 AND lock <> '')").and_then(|mut q| q.exists([id])).map_err(why)?,
                ItemKind::Note | ItemKind::Canvas => self.unsent(db, id, &k.kind)?,
                _ => false,
            };
            if stays && k.kind == ItemKind::Folder && !self.caught {
                // What is in it can still be on its way, so this is looked at once everything is here.
                db.execute("UPDATE came SET folder = ?2 WHERE item = ?1", [id, WAITS]).map_err(why)?;
                return Ok(Vec::new());
            }
            if stays || unkeyed {
                // The words that the server has in it may have come before there were keys, and then they don't come again by themselves.
                if unkeyed && k.kind.has_words() { self.anew.insert(k.space); }
                self.waits.insert(id, apart);
                return Ok(if stays { again(&k.kind) } else { Vec::new() });
            }
        }
        if yields {
            local = None;
        }
        let asked = was.is_none() && db.prepare_cached("SELECT 1 FROM asked WHERE item = ?1").and_then(|mut q| q.exists([id])).map_err(why)?;
        // Somebody wrote in it before they could hear that it was removed here. Then it stays, in the Trash.
        let mut stays = false;
        // One that gives way to what the server has isn't removed here, although nothing of it counts.
        if !had && (was.is_some() || asked && !yields) && db.prepare_cached("SELECT 1 FROM changed WHERE item = ?1").and_then(|mut q| q.exists([id])).map_err(why)? {
            stays = k.kind.has_words() && !yields && self.unseen(db, id, &k.kind, &ups)?;
        }
        if !had && !stays && (was.is_some() || asked && !yields) && db.prepare_cached("SELECT 1 FROM changed WHERE item = ?1").and_then(|mut q| q.exists([id])).map_err(why)? {
            // Removed here, which the server hears next.
            self.waits.insert(id, Wait { seen: merged, now, doc: None, aside: false, parent: 0, space: 0, ring: ring.clone() });
            return Ok(Vec::new());
        }
        // What was changed here and not sent yet stays. Everything else is as the server has it.
        let mut to = k.clone();
        // The server has it as it was in the backup, and nobody changed it since. Everything that is different here is
        // later then, as if it was all changed here.
        let older = ours || was.as_ref().is_some_and(|w| w.moves == OURS) && k.moves >= 0 && {
            let me: Option<String> = db.query_row("SELECT me FROM sync", [], |r| r.get(0)).map_err(why)?;
            let me = me.and_then(|s| rune_json::parse_owned(&s).ok()).map(|v| Me::read(&v));
            me.and_then(|m| m.space(k.space).map(|s| k.seq <= s.back)).unwrap_or(false)
        };
        // It was on its way when the connection went, and moved here since: the server took it, and this device never
        // heard that. In the folder it is in on both sides, it is where that folder is here.
        let back = was.as_ref().is_some_and(|w| w.moves == OURS && local.as_ref().is_some_and(|l| l.space == w.space && l.space != k.space));
        let along = (was.is_none() || back) && local.as_ref().is_some_and(|l| {
            l.parent != 0 && l.parent == k.parent && l.space != k.space && !matches!(k.kind, ItemKind::Comment | ItemKind::Space)
        }) && local.as_ref().is_some_and(|l| {
            if back && let Some(w) = self.waits.get(&l.parent) && w.now.is_some() { return w.space == l.space }
            db.prepare_cached("SELECT 1 FROM folders WHERE id = ?1 AND space IS ?2").and_then(|mut q| q.exists(params![l.parent, home(db, l.space)])).unwrap_or(false)
        });
        // And nothing comes out of a private folder because a backup is from before it was one, whatever others did there since.
        let hidden = back && db.prepare_cached("SELECT 1 FROM spaces WHERE id = ?1 AND within IS NOT NULL").and_then(|mut q| q.exists([was.as_ref().map(|w| w.space)])).map_err(why)?;
        if let Some(l) = &local {
            // What the server says counts when it is news: not as this device knew it, nor as it sent it. Otherwise, and when it
            // was changed here as well, what is here is later.
            let (was, sent) = (was.as_ref(), sent.as_ref());
            let stays = |all: bool, same: &dyn Fn(&Item, &Item) -> bool| {
                all || [was, sent].into_iter().flatten().any(|w| same(w, &k)) || was.or(sent).is_some_and(|w| !same(w, l))
            };
            if stays(older || along || hidden, &|a, b| (a.space, a.parent) == (b.space, b.parent)) { (to.space, to.parent) = (l.space, l.parent) }
            let all: BTreeSet<&String> = l.data.keys().chain([Some(&k), was, sent].into_iter().flatten().flat_map(|w| w.data.keys())).collect();
            for key in all {
                if stays(older, &|a, b| a.data.get(key) == b.data.get(key)) {
                    match l.data.get(key) {
                        Some(v) => drop(to.data.insert(key.clone(), v.clone())),
                        None => drop(to.data.remove(key)),
                    }
                }
            }
        }
        // An older Sandstone said that this canvas is in no folder, and left word of the one it is in.
        if k.kind == ItemKind::Canvas && k.parent == 0 && to.parent == 0 && let Some(f) = says(&k.data, IN).and_then(|f| f.parse::<i64>().ok())
            && db.prepare_cached("SELECT 1 FROM folders WHERE id = ?1 AND space IS ?2").and_then(|mut q| q.exists(params![f, home(db, to.space)])).map_err(why)? {
            to.parent = f;
        }
        // What a plugin keeps is one thing with a time on it, and the later one counts, whichever the server heard last. Without a connection an old
        // one may have waited here for days, or on the device that sent this.
        let mut late = false;
        if let Some(l) = local.as_ref().filter(|_| k.kind == ItemKind::Kept) {
            let time = |d: &BTreeMap<String, String>| d.get("at").and_then(|a| a.parse::<i64>().ok()).unwrap_or(0);
            match time(&k.data).cmp(&time(&l.data)) {
                std::cmp::Ordering::Greater => {
                    // The old one may be on its way from here right now, and then it would be the last that the server hears.
                    late = db.prepare_cached("SELECT 1 FROM changed WHERE item = ?1").and_then(|mut q| q.exists([id])).map_err(why)?;
                    to.data = k.data.clone();
                }
                std::cmp::Ordering::Less => to.data = l.data.clone(),
                std::cmp::Ordering::Equal => {}
            }
        }
        if local.is_some() && (to.space != k.space || to.parent != k.parent || to.data != k.data || late) {
            // The server has to hear that it is different here. It may not be marked any more: moved, sent, and moved back before the
            // answer, it was as it was known. And when it is marked, words of it can be on their way, whose answer is not about this.
            db.execute("UPDATE sync SET turn = turn + 1", []).map_err(why)?;
            db.prepare_cached("INSERT INTO changed (item, kind, n) SELECT ?1, ?2, turn FROM sync WHERE true ON CONFLICT (item) DO UPDATE SET n = excluded.n").and_then(|mut q| q.execute(params![id, k.kind])).map_err(why)?;
        }
        let personal: Option<i64> = db.query_row("SELECT personal FROM sync", [], |r| r.get(0)).map_err(why)?;
        let space = (Some(to.space) != personal).then_some(to.space as u64);
        let parent = (to.parent != 0 && is_there(db, "folders", to.parent)?).then_some(to.parent as u64);
        let (mut doc, mut came, mut aside, mut fresh) = (None, Vec::new(), yields && had, None);
        match k.kind {
            ItemKind::Folder => {
                let f = Folder {
                    id: id as u64, name: says(&to.data, "name").unwrap_or_default(), space, parent, pos: at(&to.data, "pos"), color: says(&to.data, "color"),
                    columns: says(&to.data, "columns").map(|c| stage::read(&c)).filter(|c| !c.is_empty()),
                    section: to.data.get("section").is_some_and(|v| v == "true"),
                    project: says(&to.data, "project").map(|p| crate::project::Health::read(&p)),
                    due: to.data.get("due").and_then(|d| d.parse().ok()),
                    templates: to.data.get("templates").is_some_and(|v| v == "true"),
                };
                came.push(Came::Folder(f, waiting(db, id, space, had)?));
            }
            ItemKind::Space => {
                let pos = db.prepare_cached("SELECT pos FROM spaces WHERE id = ?1").map_err(why)?.query_row([id], |r| r.get(0)).optional().map_err(why)?;
                let pos = match pos {
                    Some(p) => p,
                    None => db.query_row("SELECT coalesce(max(pos), 0) + 1 FROM spaces", [], |r| r.get(0)).map_err(why)?,
                };
                came.push(Came::Space(Space { id: id as u64, name: says(&to.data, "name").unwrap_or_default(), pos, look: says(&to.data, "look").unwrap_or_default(), within: Some(within(&to.data)).filter(|w| *w != 0).map(|w| w as u64) }));
            }
            ItemKind::Kept => came.push(Came::Own(Own {
                id: id as u64, plugin: says(&to.data, "plugin").unwrap_or_default(), key: says(&to.data, "key").unwrap_or_default(),
                value: to.data.get("value").cloned().unwrap_or_else(|| "null".into()), at: to.data.get("at").and_then(|a| a.parse().ok()).unwrap_or(0),
            })),
            // Only this person writes in Personal, so there it can be believed.
            ItemKind::Comment => {
                let who = says(&to.data, BY).and_then(|b| b.parse().ok()).filter(|_| personal == Some(k.space)).unwrap_or(by.0);
                came.push(Came::Comment(Comment { id: id as u64, note: to.parent as u64, by: who, at: by.1, data: to.data }));
            }
            ItemKind::Note | ItemKind::Canvas => {
                let has_doc = db.prepare_cached("SELECT 1 FROM docs WHERE item = ?1").and_then(|mut q| q.exists([id])).map_err(why)?;
                if had && !has_doc && !yields && k.kind == ItemKind::Note && ups.is_empty() {
                    // It is here and there, and its words are on their way. Both are put together then.
                    self.waits.insert(id, Wait { seen: merged, now, doc: None, aside: false, parent: 0, space: 0, ring: ring.clone() });
                    return Ok(Vec::new());
                }
                let (mut h, mut sent) = match local {
                    Some(_) if has_doc => self.folded(db, id, &k.kind)?.ok_or("it went away")?,
                    None if has_doc && !yields => self.kept(db, id, &k.kind)?,
                    _ => {
                        let is = if k.kind == ItemKind::Note { Is::Note(Box::default()) } else { Is::Canvas(Things::new()) };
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
                    if k.kind == ItemKind::Note {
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
                if yields && had && k.kind == ItemKind::Canvas {
                    // A canvas has no history where that could stay.
                    let theirs = shape::things(&h.doc);
                    if things_of(db, id)?.iter().any(|(x, t)| theirs.get(x) != Some(t)) {
                        self.waits.insert(id, apart);
                        return Ok(again(&k.kind));
                    }
                }
                let whole = shown.contains(&(id as u64));
                if k.kind == ItemKind::Note {
                    let n = shape::note(&h.doc);
                    if local.is_none() && n.facts.is_empty() {
                        // Its words are still on their way. Until then there is nothing to show, and what is here still gives way to them.
                        if yields && had { db.prepare_cached("INSERT OR IGNORE INTO yields (item) VALUES (?1)").and_then(|mut q| q.execute([id])).map_err(why)?; }
                        self.waits.insert(id, Wait { seen: merged, now, doc: None, aside: false, parent: 0, space: 0, ring: ring.clone() });
                        return Ok(Vec::new());
                    }
                    let (mut head, rows) = head_from(db, id, &n, space, parent)?;
                    if stays { head.trashed = Some(head.trashed.unwrap_or_else(when::now)) }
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
                    let c = Canvas { id: id as u64, name: says(&to.data, "name").unwrap_or_default(), space, folder: parent, pos: at(&to.data, "pos") };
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
        if stays {
            self.refused.remove(&id);
            let mut q = db.prepare_cached("SELECT id, by_id, at, data FROM unsaid WHERE note = ?1").map_err(why)?;
            for c in q.query_map([id], |r| Ok(Comment { id: r.get::<_, i64>(0)? as u64, note: id as u64, by: r.get(1)?, at: r.get(2)?, data: shape::fields(r.get_ref(3)?.as_str()?) })).map_err(why)? {
                came.push(Came::Comment(c.map_err(why)?));
            }
            came.push(Came::Stays(id as u64));
        }
        self.waits.insert(id, Wait { seen: merged, now: Some(k), doc, aside, parent: to.parent, space: to.space, ring });
        Ok(came)
    }

    /// A note goes on as one of their own, with what they said about it that nobody else ever got.
    fn copies(&self, db: &Connection, id: i64, h: &mut Home) -> Result<()> {
        let now = crate::doc::new_id();
        h.again.push((id as u64, now));
        let mut said = self.along(db, id, now)?;
        let mut q = db.prepare_cached("SELECT 1 FROM known WHERE item = ?1").map_err(why)?;
        let mut old = Vec::new();
        for (was, c) in &said { if q.exists([*was as i64]).map_err(why)? { old.push((*was, c.id)) } }
        said.retain(|(was, _)| !old.iter().any(|o| o.0 == *was));
        // An answer to somebody else's stands by itself there.
        for (_, c) in &mut said { if c.to().is_some_and(|t| old.iter().any(|o| o.1 == t)) { c.data.remove("to"); } }
        h.said.extend(said);
        Ok(())
    }

    /// What was said about something that gets another number, to go on with that. The server knows the numbers of these too. It will say
    /// that whoever sends them wrote them, so those of others say themselves who it was.
    fn along(&self, db: &Connection, id: i64, now: u64) -> Result<Vec<(u64, Comment)>> {
        let mut q = db.prepare_cached("SELECT id, by_id, at, data FROM comments WHERE note = ?1").map_err(why)?;
        let mut all: Vec<(u64, Comment)> = q.query_map([id], |r| Ok((r.get::<_, i64>(0)? as u64, Comment { id: crate::doc::new_id(), note: now, by: r.get(1)?, at: r.get(2)?, data: shape::fields(r.get_ref(3)?.as_str()?) }))).and_then(Iterator::collect).map_err(why)?;
        let new: HashMap<u64, u64> = all.iter().map(|(old, c)| (*old, c.id)).collect();
        for (_, c) in &mut all {
            if let Some(n) = c.to().and_then(|t| new.get(&t)) { c.data.insert("to".into(), quoted(&format!("{n:x}"))); }
            if c.by != 0 && c.by != self.own { c.data.entry(BY.to_owned()).or_insert_with(|| quoted(&c.by.to_string())); }
        }
        Ok(all)
    }

    /// Whether these have words that weren't in it when it was removed here.
    fn unseen(&mut self, db: &Connection, id: i64, kind: &ItemKind, ups: &[Vec<u8>]) -> Result<bool> {
        if ups.is_empty() || !db.prepare_cached("SELECT 1 FROM docs WHERE item = ?1").and_then(|mut q| q.exists([id])).map_err(why)? { return Ok(!ups.is_empty()) }
        let (h, _) = self.kept(db, id, kind)?;
        for b in ups { h.doc.import(b).map_err(why)?; }
        Ok(match &h.is {
            Is::Note(n) => shape::note(&h.doc).rows != n.rows,
            Is::Canvas(c) => shape::things(&h.doc) != *c,
        })
    }

    /// Whether something was written in an item that the server doesn't have.
    fn unsent(&mut self, db: &mut Connection, id: i64, kind: &ItemKind) -> Result<bool> {
        let changed: Option<i64> = db.prepare_cached("SELECT n FROM changed WHERE item = ?1").map_err(why)?.query_row([id], |r| r.get(0)).optional().map_err(why)?;
        let Some(n) = changed else { return Ok(false) };
        if !is_there(db, if *kind == ItemKind::Note { "notes" } else { "canvases" }, id)? {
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
    fn gone(&mut self, db: &mut Connection, id: i64, kind: &ItemKind) -> Result<Vec<Came>> {
        let u = id as u64;
        Ok(match kind {
            ItemKind::Note | ItemKind::Canvas if self.unsent(db, id, kind)? => {
                let mut h = Home::default();
                self.copies(db, id, &mut h)?;
                vec![Came::Home(h)]
            }
            ItemKind::Note => vec![Came::NoNote(u)],
            ItemKind::Folder => vec![Came::NoFolder(u)],
            ItemKind::Canvas => vec![Came::NoCanvas(u)],
            ItemKind::Comment => vec![Came::NoComment(u)],
            ItemKind::Kept => vec![Came::NoOwn(u)],
            ItemKind::Space => {
                // With all that is in it, as the server has it. What was only on its way there stays.
                let mut all = Vec::new();
                let mut home = Home::default();
                for (table, kind) in [("notes", ItemKind::Note), ("canvases", ItemKind::Canvas), ("folders", ItemKind::Folder)] {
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
                        match (there, &kind) {
                            (true, ItemKind::Folder) => all.push(Came::NoFolder(i as u64)),
                            (true, k) => all.extend(self.gone(db, i, k)?),
                            (false, ItemKind::Note) => home.notes.push(i as u64),
                            (false, ItemKind::Canvas) => home.canvases.push(i as u64),
                            (false, _) => home.folders.push(i as u64),
                        }
                    }
                }
                // A private folder that was just made in it, so that the server never heard of it. It would have nothing to be in.
                let new: Vec<i64> = db.prepare_cached("SELECT id FROM spaces WHERE within = ?1 AND id NOT IN (SELECT item FROM known)").and_then(|mut q| q.query_map([id], |r| r.get(0)).and_then(Iterator::collect)).map_err(why)?;
                for x in new {
                    let h = left_in(db, x)?;
                    home.notes.extend(h.notes);
                    home.folders.extend(h.folders);
                    home.canvases.extend(h.canvases);
                    all.push(Came::NoSpace(x as u64));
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
            if let Came::NoSpace(id) = c {
                // Made in there while its going was on the way to the window.
                let home = left_in(&t, *id as i64)?;
                if !home.is_empty() {
                    t.execute_batch("UPDATE sync SET live = 1; PRAGMA defer_foreign_keys = ON").map_err(why)?;
                    write(&t, &Came::Home(home), &waits)?;
                    t.execute("UPDATE sync SET live = 0", []).map_err(why)?;
                }
                // Another list came while the window took it away, and the space is on that one. Then it was looked at as if it was still here.
                if !waits.contains_key(&(*id as i64)) && let Some(k) = known(&t, *id as i64)? && is_listed(&t, *id as i64)? {
                    let head = space_head(*id as i64, &says(&k.data, "name").unwrap_or_default(), &says(&k.data, "look").unwrap_or_default(), within(&k.data));
                    t.execute("DELETE FROM known WHERE item = ?1", [*id as i64]).map_err(why)?;
                    came(&t, *id as i64, &ItemKind::Space, &rune_json::to_string(&head).map_err(why)?, &[]).and_then(|n| opened(&t, n, ""))?;
                }
            }
            if let Came::Home(h) = c && h.closed.is_some() && !h.again.is_empty() { self.retell = true }
            // Where these go now is a change of this device.
            let own = matches!(c, Came::Home(_) | Came::Anew { .. });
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
            let mut seen = w.seen;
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
                            .and_then(|mut q| q.execute(params![id, if matches!(r.is, Is::Note(_)) { ItemKind::Note } else { ItemKind::Canvas }])).map_err(why)?;
                    }
                    keep.push(Held { item: id, doc: r.doc, v: v + 1, is: r.is });
                } else {
                    seen.clear();
                }
            }
            self.lost |= w.now.as_ref().is_none_or(|k| k.parent != 0 && k.kind != ItemKind::Comment);
            self.apart |= w.now.as_ref().is_some_and(|k| k.kind == ItemKind::Folder || k.parent != 0 && k.kind != ItemKind::Comment);
            match &w.now {
                Some(k) => {
                    put_known(&t, id, k)?;
                    if !k.kind.has_words() { t.prepare_cached("DELETE FROM yields WHERE item = ?1").and_then(|mut q| q.execute([id])).map_err(why)?; }
                    // What is known now is what counts from here on, and no longer what was sent before.
                    t.prepare_cached("UPDATE asked SET parent = NULL, data = NULL WHERE item = ?1").and_then(|mut q| q.execute([id])).map_err(why)?;
                    if let Some((r, over)) = &w.ring { keys::put_ring(&t, id, r, over)? }
                    // Words that came before it was said where this is.
                    keys::free_words(&t, id)?;
                    if let Some((_, over)) = &w.ring && keys::is_untold(over) && let Some(k) = &w.now {
                        t.execute("UPDATE sync SET turn = turn + 1", []).map_err(why)?;
                        t.prepare_cached("INSERT INTO changed (item, kind, n) SELECT ?1, ?2, turn FROM sync WHERE true ON CONFLICT (item) DO UPDATE SET n = excluded.n").and_then(|mut q| q.execute(params![id, k.kind])).map_err(why)?;
                    }
                }
                None => {
                    forget(&t, id)?;
                    self.anew();
                }
            }
            for n in seen { t.prepare_cached("DELETE FROM came WHERE n = ?1").and_then(|mut q| q.execute([n])).map_err(why)?; }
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

    /// What is in another space than its folder here, and whether it was changed on this device. `None` when nothing came that can change it.
    pub fn astray(&mut self, db: &Connection) -> Result<Option<Vec<(u64, bool)>>> {
        if !std::mem::take(&mut self.apart) { return Ok(None) }
        let all: Vec<(u64, bool)> = db.prepare_cached("SELECT x.id, EXISTS (SELECT 1 FROM changed WHERE item = x.id) FROM (SELECT id, folder AS up, space FROM notes WHERE folder IS NOT NULL UNION ALL SELECT id, folder, space FROM canvases WHERE folder IS NOT NULL UNION ALL SELECT id, parent, space FROM folders WHERE parent IS NOT NULL) x
            JOIN folders f ON f.id = x.up WHERE f.space IS NOT x.space ORDER BY x.id").map_err(why)?
            .query_map([], |r| Ok((r.get::<_, i64>(0)? as u64, r.get(1)?))).and_then(Iterator::collect).map_err(why)?;
        // As long as there is one, each round looks again.
        self.apart = !all.is_empty();
        Ok(Some(all))
    }

    fn is_agent(&self, db: &Connection) -> Result<bool> {
        let me: Option<String> = db.query_row("SELECT me FROM sync", [], |r| r.get(0)).map_err(why)?;
        Ok(me.and_then(|s| rune_json::parse_owned(&s).ok()).is_some_and(|v| Me::read(&v).is_agent()))
    }

    /// What is left to send, for the page about it. What stays on this device, because nobody pays for syncing the space it is in, isn't.
    pub fn left(&self, db: &Connection) -> Result<usize> {
        let mut quiet = 0;
        for id in self.mute.iter().filter(|x| self.refused.contains_key(x)) { quiet += usize::from(db.prepare_cached("SELECT 1 FROM changed WHERE item = ?1").and_then(|mut q| q.exists([id])).map_err(why)?) }
        Ok(self.unsent_in_all(db)?.saturating_sub(quiet))
    }

    fn unsent_in_all(&self, db: &Connection) -> Result<usize> {
        let all = db.query_row("SELECT count(*) FROM changed", [], |r| r.get::<_, i64>(0)).map_err(why)? as usize;
        if all == 0 { return Ok(0) }
        let me: Option<String> = db.query_row("SELECT me FROM sync", [], |r| r.get(0)).map_err(why)?;
        let Some(me) = me.and_then(|s| rune_json::parse_owned(&s).ok()).map(|v| Me::read(&v)) else { return Ok(all) };
        if me.plus && me.spaces.iter().all(|s| s.open) { return Ok(all) }
        // A private folder that was just made is paid for with the space it is in.
        let new: Vec<i64> = db.prepare_cached("SELECT id, within FROM spaces WHERE within IS NOT NULL").and_then(|mut q| q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))).and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>))
            .map_err(why)?.into_iter().filter(|(id, around)| me.space(*id).is_none() && pays(&me, *id, *around)).map(|x| x.0).collect();
        let some = |open: bool| me.spaces.iter().filter(|s| s.open == open).map(|s| s.id).chain(new.iter().copied().filter(|_| open)).map(|id| id.to_string()).collect::<Vec<_>>().join(",");
        // With Plus also one that was just made, which the server hasn't heard of.
        let syncs = if me.plus { format!("NOT IN ({})", some(false)) } else { format!("IN ({})", some(true)) };
        let own = "(SELECT coalesce(personal, 0) FROM sync)";
        let (note, folder, canvas, comment, kept, space) = (ItemKind::Note, ItemKind::Folder, ItemKind::Canvas, ItemKind::Comment, ItemKind::Kept, ItemKind::Space);
        db.query_row(&format!("SELECT count(*) FROM changed c WHERE EXISTS (SELECT 1 FROM known k WHERE k.item = c.item AND k.space {syncs})
            OR c.kind = '{space}' AND EXISTS (SELECT 1 FROM known k WHERE k.item = c.item) AND NOT EXISTS (SELECT 1 FROM spaces WHERE id = c.item)
            OR CASE c.kind WHEN '{note}' THEN (SELECT coalesce(space, {own}) FROM notes WHERE id = c.item)
                WHEN '{folder}' THEN (SELECT coalesce(space, {own}) FROM folders WHERE id = c.item)
                WHEN '{canvas}' THEN (SELECT coalesce(space, {own}) FROM canvases WHERE id = c.item)
                WHEN '{comment}' THEN (SELECT coalesce(n.space, v.space, {own}) FROM comments x LEFT JOIN notes n ON n.id = x.note LEFT JOIN canvases v ON v.id = x.note WHERE x.id = c.item)
                WHEN '{kept}' THEN {own}
                WHEN '{space}' THEN (SELECT id FROM spaces WHERE id = c.item) END {syncs}"), [], |r| r.get::<_, i64>(0)).map(|n| n as usize).map_err(why)
    }
}

/// The private folders in a space, as far as the server has them.
fn private(db: &Connection, space: i64) -> Result<Vec<i64>> {
    let mut q = db.prepare_cached("SELECT item, data FROM known WHERE kind = 'space'").map_err(why)?;
    let all: Vec<(i64, Details)> = q.query_map([], |r| Ok((r.get(0)?, shape::fields(r.get_ref(1)?.as_str()?)))).and_then(Iterator::collect).map_err(why)?;
    Ok(all.into_iter().filter(|(_, d)| within(d) == space).map(|x| x.0).collect())
}

/// Whether the server has a key for this space, also while this device is still hearing what is in there.
fn on_server(db: &Connection, space: i64) -> Result<bool> {
    let me: Option<String> = db.query_row("SELECT me FROM sync", [], |r| r.get(0)).map_err(why)?;
    Ok(me.and_then(|s| rune_json::parse_owned(&s).ok()).is_some_and(|v| has_ring(&Me::read(&v), space)))
}
/// Whether this space is on the last list of theirs.
fn is_listed(db: &Connection, space: i64) -> Result<bool> {
    let me: Option<String> = db.query_row("SELECT me FROM sync", [], |r| r.get(0)).map_err(why)?;
    Ok(me.and_then(|s| rune_json::parse_owned(&s).ok()).is_some_and(|v| Me::read(&v).space(space).is_some()))
}
fn has_ring(me: &Me, space: i64) -> bool { me.space(space).and_then(|s| s.ring.as_ref()).is_some_and(|r| r.n > 0) }

/// Whether somebody pays for this space. A private folder has no bill of its own.
fn pays(me: &Me, id: i64, around: i64) -> bool {
    me.plus || me.space(id).is_some_and(|x| x.open) || me.space(around).is_some_and(|x| x.open && x.role == Role::Owner)
}

fn answered(db: &Connection, item: i64) -> Result<()> { db.prepare_cached("DELETE FROM asked WHERE item = ?1").and_then(|mut q| q.execute([item])).map(drop).map_err(why) }

/// What the server had in this space the last time it said something about each thing.
fn sum(db: &Connection, space: i64) -> Result<String> {
    let mut q = db.prepare_cached("SELECT item, parent FROM known WHERE space = ?1 AND kind NOT IN ('space', 'comment')").map_err(why)?;
    let all = q.query_map([space], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))).map_err(why)?;
    let (mut n, mut x) = (0, 0);
    for a in all {
        let (id, parent) = a.map_err(why)?;
        (n, x) = (n + 1, x ^ id ^ (parent << 1) ^ (parent >> 1));
    }
    Ok(format!("{n}.{x}"))
}

/// The notes and canvases of a space that this device knows and doesn't have. They are nowhere to be seen here, and nothing says so. One that was
/// just removed here isn't meant.
fn wordless(db: &Connection, space: i64) -> Result<Vec<i64>> {
    db.prepare_cached("SELECT item FROM known WHERE space = ?1 AND (kind = 'note' AND item NOT IN (SELECT id FROM notes) OR kind = 'canvas' AND item NOT IN (SELECT id FROM canvases))
        AND item NOT IN (SELECT item FROM changed)").map_err(why)?.query_map([space], |r| r.get(0)).and_then(Iterator::collect).map_err(why)
}

/// What this person may do with something, or with the note that a comment is on, where the server has it.
fn level(db: &Connection, me: &Me, id: i64, at: &Item) -> Result<wire::Level> {
    let Some(s) = me.space(at.space).filter(|s| !me.is_agent() && !s.personal && s.role != Role::Owner) else { return Ok(wire::Level::Edit) };
    if s.role != Role::Guest { return Ok(s.level) }
    let (mut all, mut up) = (vec![id], if id == at.parent { known(db, id)?.map_or(0, |k| k.parent) } else { at.parent });
    while up != 0 && all.len() < 100 {
        all.push(up);
        up = known(db, up)?.map_or(0, |k| k.parent);
    }
    Ok(s.lets.iter().filter(|l| all.contains(&l.item)).map(|l| l.level).max().unwrap_or(wire::Level::Read))
}

/// Whether somebody takes something out of a space into their own notes, which aren't synced because nobody pays for that. So the server
/// can't be told where it goes, only that it went.
///
/// A guest takes something out of a folder that they were let into. That folder itself, or one note that was shown to them, stays where it is.
fn carried(me: &Me, id: i64, was: &Item, now: &Item) -> bool {
    !me.is_agent() && is_kept(&now.kind) && now.space != was.space && me.personal() == Some(now.space)
        && !me.space(now.space).is_some_and(|s| s.open) && me.space(was.space).is_some_and(|s| s.open && (s.role != Role::Guest || was.parent != 0 && !s.lets.iter().any(|l| l.item == id)))
}

/// Whether this has a place of its own, so that somebody can take it elsewhere.
fn is_kept(k: &ItemKind) -> bool { matches!(k, ItemKind::Note | ItemKind::Folder | ItemKind::Canvas) }

/// The same for something that is only just hearing that it is gone from there. `gone` is when it is gone altogether, and not only taken
/// somewhere else.
fn took_out(db: &Connection, id: i64, was: &Item, gone: bool) -> Result<bool> {
    let Some(now) = here(db, id, &was.kind, Some(was))? else { return Ok(false) };
    if now.space == was.space || !is_kept(&was.kind) { return Ok(false) }
    // This device asked for that and never got the answer. Who pays can be somebody else by now.
    let asked = "SELECT 1 FROM asked WHERE item = ?1 AND space = ?2 AND data IS NULL AND (?3 OR NOT EXISTS (SELECT 1 FROM asked WHERE item = ?1 AND data IS NOT NULL))";
    if db.prepare_cached(asked).and_then(|mut q| q.exists(params![id, was.space, gone])).map_err(why)? { return Ok(true) }
    let me: Option<String> = db.query_row("SELECT me FROM sync", [], |r| r.get(0)).map_err(why)?;
    Ok(me.and_then(|s| rune_json::parse_owned(&s).ok()).is_some_and(|v| carried(&Me::read(&v), id, was, &now)))
}

/// Everything the server has is told once more after the next connection.
pub fn hear_all(db: &Connection) -> Result<()> { db.execute("UPDATE reached SET seq = -1", []).map(drop).map_err(why) }

/// The server was put back from a backup. What this device knows of it that is later than that isn't there any more.
/// It hears everything again, and then sends what is missing. Whatever it had from others is sent by them.
/// What can be sent of a space, with the space as `?1` and this person as `?2`.
const ITS: &str = "INSERT OR IGNORE INTO changed (item, kind, n) SELECT k.item, k.kind, 0 FROM known k WHERE k.space = ?1 AND k.kind <> 'space'
    AND CASE k.kind WHEN 'note' THEN k.item IN (SELECT id FROM notes) WHEN 'canvas' THEN k.item IN (SELECT id FROM canvases) WHEN 'folder' THEN k.item IN (SELECT id FROM folders) WHEN 'kept' THEN k.item IN (SELECT id FROM kept)
    ELSE k.item IN (SELECT id FROM comments WHERE by_id = ?2 OR json_extract(data, '$.by') IS NOT NULL) END";

/// Somebody began again, and the server removed what was in this space of theirs, because nobody had a key for it any more. What is
/// here is sent once more, with the new keys. What another device sent meanwhile stays as it is there.
pub fn emptied(t: &Connection, me: i64, space: i64, there: bool) -> Result<()> {
    // Only they themselves make the keys that come now.
    t.execute_batch(&format!("DELETE FROM rings WHERE item = {space} OR item IN (SELECT item FROM known WHERE space = {space});
        DELETE FROM whole WHERE space = {space}; DELETE FROM turns WHERE space = {space}; DELETE FROM heard WHERE space = {space}; DELETE FROM said WHERE space = {space} AND NOT (told = 0 AND what LIKE 'y %');
        INSERT INTO said (space, what, value, told) SELECT personal, 'y {space}', '-', 0 FROM sync WHERE personal <> {space} ON CONFLICT (space, what) DO UPDATE SET value = '-', told = 0, n = n + 1, off = 0;
        DELETE FROM shut WHERE json_extract(head, '$.space') = '{space}';
        DELETE FROM stored WHERE item IN (SELECT item FROM known WHERE space = {space});
        UPDATE docs SET sent = X'' WHERE item IN (SELECT item FROM known WHERE space = {space});
        UPDATE known SET seq = 0, moves = {THEIRS}, lock = '' WHERE space = {space} AND kind <> 'space';")).map_err(why)?;
    if there {
        t.execute("UPDATE reached SET seq = -1 WHERE space = ?1", [space]).map_err(why)?;
    } else {
        t.execute("DELETE FROM known WHERE item = ?1", [space]).map_err(why)?;
        t.execute("DELETE FROM reached WHERE space = ?1", [space]).map_err(why)?;
        t.execute("INSERT OR IGNORE INTO changed (item, kind, n) SELECT id, 'space', 0 FROM spaces WHERE id = ?1", [space]).map_err(why)?;
    }
    t.execute(ITS, [space, me]).map(drop).map_err(why)
}

fn lost(t: &Connection, old: &Me, me: &Me) -> Result<()> {
    // Between the last time and now it may have gone back twice, and then their numbers say nothing.
    let next = old.epoch == me.before;
    t.execute_batch("DELETE FROM came; DELETE FROM shut; UPDATE reached SET seq = -1; UPDATE docs SET sent = X''; DELETE FROM stored; DELETE FROM settings WHERE key LIKE 'renewed %';").map_err(why)?;
    for s in &me.spaces {
        let writes = s.role != Role::Guest && s.level == wire::Level::Edit || s.lets.iter().any(|l| l.level == wire::Level::Edit);
        t.execute("UPDATE known SET seq = 0, moves = CASE WHEN ?3 AND (kind <> 'comment' OR item IN (SELECT id FROM comments WHERE by_id = ?5)) THEN ?6 ELSE ?7 END
            WHERE space = ?1 AND kind <> 'space' AND (seq > ?2 OR NOT ?4)", params![s.id, s.back, writes && next, next, me.id, OURS, THEIRS]).map_err(why)?;
        if writes {
            t.execute(ITS, [s.id, me.id]).map_err(why)?;
        }
        if s.role == Role::Owner && !s.personal {
            // Its name is as it is here too.
            t.execute("UPDATE known SET data = ?2 WHERE item = ?1", params![s.id, wire::object(&space_data(&s.name, "", s.within))]).map_err(why)?;
            t.execute("INSERT OR IGNORE INTO changed (item, kind, n) SELECT id, 'space', 0 FROM spaces WHERE id = ?1 AND name <> ?2", params![s.id, s.name]).map_err(why)?;
        }
    }
    // Spaces of their own that were made since are made again, with all that is in them.
    for s in old.spaces.iter().filter(|s| s.role == Role::Owner && !s.personal && me.space(s.id).is_none()) {
        t.execute("DELETE FROM known WHERE item = ?1", [s.id]).map_err(why)?;
        t.execute("DELETE FROM reached WHERE space = ?1", [s.id]).map_err(why)?;
        t.execute("INSERT OR IGNORE INTO changed (item, kind, n) SELECT id, 'space', 0 FROM spaces WHERE id = ?1", [s.id]).map_err(why)?;
        t.execute("UPDATE known SET seq = 0, moves = ?2 WHERE space = ?1", [s.id, if next { OURS } else { THEIRS }]).map_err(why)?;
        t.execute(ITS, [s.id, me.id]).map_err(why)?;
    }
    Ok(())
}

/// The last number that something that arrived was given.
static LAST: AtomicI64 = AtomicI64::new(0);

/// This person isn't in this space any more, which the window hasn't heard yet. What is here of it can't stay in there. A space that this
/// device makes, also once more after a backup, is never that.
pub fn is_out(db: &Connection, space: i64) -> Result<bool> {
    db.prepare_cached("SELECT 1 FROM came WHERE item = ?1 AND folder = ?2").and_then(|mut q| q.exists([space, NO_SPACE])).map_err(why)
}

/// What is looked at first of all that arrived, in the column `folder`. Those below 0 are only looked at once everything was heard.
const A_SPACE: i64 = 2;
/// One that is gone.
const NO_SPACE: i64 = -1;

/// It was in a space that is gone, and another one has the number of that now.
const REMADE: &str = "remade";

/// A space was removed and another one has its number now. The server forgot the first one with all that was in it, so it says nothing of that.
/// What comes back in the new one has other keys and other numbers, and what this device knew of it doesn't count against that.
fn is_another(t: &Connection, space: i64) -> Result<()> {
    t.execute("UPDATE docs SET sent = X'' WHERE item IN (SELECT item FROM known WHERE space = ?1)", [space]).map_err(why)?;
    t.execute("UPDATE known SET seq = 0, moves = ?2 WHERE space = ?1 AND kind <> 'space'", [space, AGAIN]).map_err(why)?;
    t.execute("DELETE FROM came WHERE folder NOT IN (?1, ?2) AND json_extract(head, '$.space') = ?3 AND json_extract(head, '$.t') IN ('item', 'up')", params![A_SPACE, NO_SPACE, space.to_string()]).map_err(why)?;
    t.execute("DELETE FROM shut WHERE json_extract(head, '$.space') = ?1 AND json_extract(head, '$.t') IN ('item', 'up')", [space.to_string()]).map_err(why)?;
    t.execute("DELETE FROM asked WHERE space = ?1", [space]).map_err(why)?;
    t.execute("DELETE FROM reached WHERE space = ?1", [space]).map(drop).map_err(why)
}

/// All that was in the one before, and that didn't come back in the new one. When it is somewhere else that is said too, so this is looked at
/// once everything was heard. True when there is any.
fn left_behind(t: &Connection, space: i64) -> Result<bool> {
    let all: Vec<(i64, ItemKind)> = t.prepare_cached("SELECT item, kind FROM known WHERE space = ?1 AND moves = ?2
        AND item NOT IN (SELECT item FROM came WHERE json_extract(head, '$.t') IN ('item', 'left')) AND item NOT IN (SELECT item FROM shut WHERE json_extract(head, '$.t') = 'item')")
        .and_then(|mut q| q.query_map([space, AGAIN], |r| Ok((r.get(0)?, r.get(1)?))).and_then(Iterator::collect)).map_err(why)?;
    for (id, kind) in &all {
        let head = json!({ "t": Word::Left.as_str(), "kind": kind.as_str(), "item": id.to_string(), "space": space.to_string(), REMADE: true });
        let n = came(t, *id, kind, &rune_json::to_string(&head).map_err(why)?, &[])?;
        t.prepare_cached("UPDATE came SET folder = ?2 WHERE n = ?1").and_then(|mut q| q.execute([n, WAITS])).map_err(why)?;
    }
    Ok(!all.is_empty())
}

/// Said by this device itself, not by the server.
const MINE: &str = "mine";

/// Something was done with it here that isn't sent yet, but for what has this number.
fn is_changed(db: &Connection, id: i64, but: i64) -> Result<bool> { db.prepare_cached("SELECT 1 FROM changed WHERE item = ?1 AND n <> ?2").and_then(|mut q| q.exists([id, but])).map_err(why) }
/// A folder, for what is in the one that is here.
const WAITS: i64 = -2;

/// Keeps something that arrived, and gives its number.
pub fn came(t: &Connection, item: i64, kind: &ItemKind, head: &str, body: &[u8]) -> Result<i64> {
    // A number is never used twice. SQLite would give one again when the last row is gone, and what the window was shown
    // before then would count as this one, which nobody saw.
    let top: i64 = t.prepare_cached("SELECT max((SELECT coalesce(max(n), 0) FROM came), (SELECT coalesce(max(n), 0) FROM shut))").and_then(|mut q| q.query_row([], |r| r.get(0))).map_err(why)?;
    let n = LAST.fetch_max(top, Ordering::Relaxed).max(top) + 1;
    LAST.fetch_max(n, Ordering::Relaxed);
    came_as(t, n, item, kind, head, body, (false, false))?;
    Ok(n)
}

/// What waited for its keys comes back where it was in the row, before everything that was heard after it.
pub fn came_as(t: &Connection, n: i64, item: i64, kind: &ItemKind, head: &str, body: &[u8], (old, bare): (bool, bool)) -> Result<()> {
    let folder = match kind {
        // What went from it before it was removed is somewhere else first.
        ItemKind::Space if head.contains("\"gone\":true") => NO_SPACE,
        ItemKind::Space => A_SPACE,
        ItemKind::Folder => 1,
        _ => 0,
    };
    t.prepare_cached("INSERT INTO came (n, item, folder, head, data, old, bare) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)").and_then(|mut q| q.execute(params![n, item, folder, head, body, old, bare])).map(drop).map_err(why)
}

/// This one was written here and not by the server, so its details are open, and its key is the one that this device knows.
fn opened(t: &Connection, n: i64, lock: &str) -> Result<()> {
    t.prepare_cached("UPDATE came SET lock = ?2 WHERE n = ?1").and_then(|mut q| q.execute(params![n, lock])).map(drop).map_err(why)
}

/// Which space it was of those that had this number, one after the other. The server puts that behind what somebody was let in as.
fn made_at(let_in: &str) -> &str { let_in.rsplit_once('@').map_or("", |x| x.1) }

/// Whether everything in these words is in the note as it is on the disk here.
fn has_words(db: &Connection, item: i64, words: &[u8]) -> Result<bool> {
    let data: Option<Vec<u8>> = db.prepare_cached("SELECT data FROM docs WHERE item = ?1").and_then(|mut q| q.query_row([item], |r| r.get(0)).optional()).map_err(why)?;
    let end = |b: &[u8]| LoroDoc::decode_import_blob_meta(b, false).map(|m| m.partial_end_vv);
    Ok(data.and_then(|d| end(&d).ok()).zip(end(words).ok()).is_some_and(|(has, new)| has.includes_vv(&new)))
}

/// Keeps how far this device got. One that has to be heard from the start is at -1 until the next connection says so to the server: what still
/// comes on the one from before is no reason to go on from there.
fn reach(t: &Connection, space: i64, seq: i64, let_in: Option<&str>) -> Result<()> {
    match let_in {
        Some(l) => t.prepare_cached("INSERT INTO reached (space, seq, let_in) VALUES (?1, ?2, ?3) ON CONFLICT (space) DO UPDATE SET seq = CASE WHEN seq < 0 THEN seq ELSE ?2 END, let_in = ?3").and_then(|mut q| q.execute(params![space, seq, l])),
        // Before the first `here` it isn't said what this device was let in as, so it would start again anyway.
        None => t.prepare_cached("UPDATE reached SET seq = max(seq, ?2) WHERE space = ?1 AND seq >= 0").and_then(|mut q| q.execute([space, seq])),
    }.map(|_| ()).map_err(why)
}

fn put_known(t: &Connection, id: i64, k: &Item) -> Result<()> {
    t.prepare_cached("INSERT INTO known (item, kind, space, parent, data, seq, moves, lock) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
        ON CONFLICT (item) DO UPDATE SET kind = ?2, space = ?3, parent = ?4, data = ?5, seq = ?6, moves = ?7, lock = ?8")
        .and_then(|mut q| q.execute(params![id, k.kind, k.space, k.parent, wire::object(&k.data), k.seq, k.moves, k.lock])).map(|_| ()).map_err(why)
}

fn forget(t: &Connection, id: i64) -> Result<()> {
    let kind: Option<ItemKind> = t.prepare_cached("SELECT kind FROM known WHERE item = ?1").and_then(|mut q| q.query_row([id], |r| r.get(0)).optional()).map_err(why)?;
    let space = match kind {
        Some(k) => k == ItemKind::Space,
        // It isn't known while its old name is on the way back, but what is in it is.
        None => t.prepare_cached("SELECT 1 FROM known WHERE space = ?1").and_then(|mut q| q.exists([id])).map_err(why)?,
    };
    if space {
        // Not what is just hearing that it is somewhere else.
        t.execute("DELETE FROM docs WHERE item IN (SELECT item FROM known WHERE space = ?1) AND item NOT IN (SELECT item FROM came) AND item NOT IN (SELECT item FROM shut)", [id]).map_err(why)?;
        t.execute("DELETE FROM known WHERE space = ?1 AND (item = ?1 OR item NOT IN (SELECT item FROM came) AND item NOT IN (SELECT item FROM shut))", [id]).map_err(why)?;
        t.execute("DELETE FROM reached WHERE space = ?1", [id]).map_err(why)?;
        keys::all_left(t, id)?;
    }
    for sql in ["DELETE FROM known WHERE item = ?1", "DELETE FROM docs WHERE item = ?1", "DELETE FROM yields WHERE item = ?1", "DELETE FROM stored WHERE item = ?1", "DELETE FROM fresh WHERE item = ?1", "DELETE FROM known WHERE parent = ?1 AND kind = 'comment'", "DELETE FROM unsaid WHERE id = ?1 OR note = ?1"] {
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
        update: word("update").and_then(|u| crate::project::Update::read(&u)), times: Times::from_parts(word),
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
            run("DELETE FROM unread WHERE item = ?1", &[&id])?;
            for b in &gone {
                run("DELETE FROM blocks WHERE note = ?1 AND id = ?2", &[&id, b])?;
            }
            for (b, r) in &new {
                run("INSERT INTO blocks (note, id, pos, kind, text, marks) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                    ON CONFLICT (note, id) DO UPDATE SET pos = ?3, kind = ?4, text = ?5, marks = ?6", &[&id, b, &r.pos, &r.kind, &r.text, &r.marks])?;
                store::put_links(t, id, **b, &store::read_marks(&r.marks, &r.text)).map_err(why)?;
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
        Came::Folder(f, [folders, notes, canvases]) => {
            store::put_folder_in(t, f).map_err(why)?;
            for (sql, ids) in [("UPDATE folders SET parent = ?1 WHERE id = ?2", folders), ("UPDATE notes SET folder = ?1 WHERE id = ?2", notes), ("UPDATE canvases SET folder = ?1 WHERE id = ?2", canvases)] {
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
            run("UPDATE changed SET n = (SELECT turn FROM sync) WHERE item IN (SELECT id FROM notes WHERE folder = ?1 UNION SELECT id FROM canvases WHERE folder = ?1 UNION SELECT id FROM folders WHERE parent = ?1)", &[&(*id as i64)])?;
            run("UPDATE folders SET parent = NULL WHERE parent = ?1", &[&(*id as i64)])?;
            run("UPDATE notes SET folder = NULL WHERE folder = ?1", &[&(*id as i64)])?;
            run("UPDATE canvases SET folder = NULL WHERE folder = ?1", &[&(*id as i64)])?;
            run("DELETE FROM folders WHERE id = ?1", &[&(*id as i64)])
        }
        Came::Canvas(c, _) => {
            let Some(Is::Canvas(things)) = ready(c.id) else { return Err("there is no canvas to write".into()) };
            let id = c.id as i64;
            store::put_canvas_in(t, c).map_err(why)?;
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
        Came::Space(x) => run(PUT_SPACE, &[&(x.id as i64), &x.name, &x.pos, &x.look, &x.within.map(|w| w as i64)]),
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
        Came::Stays(id) => {
            run("DELETE FROM changed WHERE item IN (SELECT id FROM unsaid WHERE note = ?1)", &[&(*id as i64)])?;
            run("DELETE FROM unsaid WHERE note = ?1", &[&(*id as i64)])
        }
        Came::NoComment(id) => run("DELETE FROM comments WHERE id = ?1", &[&(*id as i64)]),
        Came::Anew { kind, was, now, said } => {
            let (was, now) = (*was as i64, *now as i64);
            if *kind == ItemKind::Folder {
                run("UPDATE folders SET id = ?2 WHERE id = ?1", &[&was, &now])?;
                run("UPDATE folders SET parent = ?2 WHERE parent = ?1", &[&was, &now])?;
                run("UPDATE notes SET folder = ?2 WHERE folder = ?1", &[&was, &now])?;
                run("UPDATE canvases SET folder = ?2 WHERE folder = ?1", &[&was, &now])?;
            } else {
                for (old, c) in said {
                    run("UPDATE comments SET id = ?2, note = ?3, data = ?4 WHERE id = ?1", &[&(*old as i64), &(c.id as i64), &now, &wire::object(&c.data)])?;
                    run("DELETE FROM known WHERE item = ?1", &[&(*old as i64)])?;
                    run("DELETE FROM changed WHERE item = ?1", &[&(*old as i64)])?;
                }
                // Said just now, so the server doesn't know the number of it.
                if !said.is_empty() { run("UPDATE comments SET note = ?2 WHERE note = ?1", &[&was, &now])?; }
                renumber(t, was, now)?;
            }
            run("DELETE FROM changed WHERE item = ?1", &[&was])
        }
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
            for (old, c) in &h.said {
                run("UPDATE comments SET id = ?2, note = ?3, data = ?4 WHERE id = ?1", &[&(*old as i64), &(c.id as i64), &(c.note as i64), &wire::object(&c.data)])?;
                run("DELETE FROM changed WHERE item = ?1", &[&(*old as i64)])?;
            }
            for (was, now) in &h.again {
                let (was, now) = (*was as i64, *now as i64);
                renumber(t, was, now)?;
                run("UPDATE notes SET folder = CASE WHEN space IS NULL THEN folder END, space = NULL WHERE id = ?1", &[&now])?;
                run("UPDATE canvases SET folder = CASE WHEN space IS NULL THEN folder END, space = NULL WHERE id = ?1", &[&now])?;
                run("DELETE FROM changed WHERE item = ?1", &[&was])?;
            }
            if let Some(space) = h.closed.filter(|_| !h.again.is_empty()) { run("UPDATE reached SET seq = -1 WHERE space = ?1", &[&(space as i64)])? }
            // Out of a folder that didn't come along. Only these: something else can be in a folder that is still on its way here.
            for id in &h.folders {
                run("UPDATE folders SET parent = NULL WHERE id = ?1 AND parent NOT IN (SELECT id FROM folders WHERE space IS NULL)", &[&(*id as i64)])?;
            }
            for id in h.notes.iter().chain(h.again.iter().map(|(_, now)| now)) {
                run("UPDATE notes SET folder = NULL WHERE id = ?1 AND folder NOT IN (SELECT id FROM folders WHERE space IS NULL)", &[&(*id as i64)])?;
            }
            for id in h.canvases.iter().chain(h.again.iter().map(|(_, now)| now)) {
                run("UPDATE canvases SET folder = NULL WHERE id = ?1 AND folder NOT IN (SELECT id FROM folders WHERE space IS NULL)", &[&(*id as i64)])?;
            }
            Ok(())
        }
    }
}

/// Whether these words and those here were counted from the beginning by two who didn't know of each other.
fn is_apart(db: &Connection, id: i64, ups: &[Vec<u8>]) -> Result<bool> {
    let data: Option<Vec<u8>> = db.prepare_cached("SELECT data FROM docs WHERE item = ?1").and_then(|mut q| q.query_row([id], |r| r.get(0)).optional()).map_err(why)?;
    let Some(data) = data else { return Ok(false) };
    let own = LoroDoc::decode_import_blob_meta(&data, false).map_err(why)?.partial_end_vv;
    let doc = LoroDoc::new();
    for b in ups { if doc.import(b).map_err(why)?.pending.is_some() { return Ok(false) } }
    Ok(!doc.oplog_vv().keys().any(|p| own.contains_key(p)))
}

/// What is in this folder here, and with it in another space than the one where the server has it.
fn went_along(db: &Connection, id: i64, space: i64) -> Result<Vec<i64>> {
    db.prepare_cached("WITH RECURSIVE f (id) AS (SELECT ?1 UNION SELECT x.id FROM folders x JOIN f ON x.parent = f.id),
        x (id, space) AS (SELECT id, space FROM folders WHERE id IN (SELECT id FROM f) AND id <> ?1 UNION ALL SELECT id, space FROM notes WHERE folder IN (SELECT id FROM f) UNION ALL SELECT id, space FROM canvases WHERE folder IN (SELECT id FROM f))
        SELECT x.id FROM x JOIN known k ON k.item = x.id WHERE k.space = ?2 AND coalesce(x.space, (SELECT personal FROM sync)) <> ?2 ORDER BY x.id")
        .and_then(|mut q| q.query_map([id, space], |r| r.get(0)).and_then(Iterator::collect)).map_err(why)
}

/// A folder that the server doesn't have, with all in it that it doesn't have either.
fn untold_in(db: &Connection, id: i64) -> Result<(Vec<u64>, Vec<u64>, Vec<u64>)> {
    let all = |sql: &str| -> Result<Vec<u64>> {
        db.prepare_cached(&format!("WITH RECURSIVE f (id) AS (SELECT ?1 UNION SELECT x.id FROM folders x JOIN f ON x.parent = f.id WHERE x.id NOT IN (SELECT item FROM known)) {sql}"))
            .and_then(|mut q| q.query_map([id], |r| r.get::<_, i64>(0).map(|i| i as u64)).and_then(Iterator::collect)).map_err(why)
    };
    Ok((all("SELECT id FROM f")?, all("SELECT id FROM notes WHERE folder IN (SELECT id FROM f) AND id NOT IN (SELECT item FROM known)")?,
        all("SELECT id FROM canvases WHERE folder IN (SELECT id FROM f) AND id NOT IN (SELECT item FROM known)")?))
}

/// What is still in a space that goes now, although everything that was known to be there is out of it.
fn left_in(t: &Connection, space: i64) -> Result<Home> {
    let all = |table: &str| -> Result<Vec<u64>> {
        t.prepare_cached(&format!("SELECT id FROM {table} WHERE space = ?1")).and_then(|mut q| q.query_map([space], |r| r.get::<_, i64>(0).map(|i| i as u64)).and_then(Iterator::collect)).map_err(why)
    };
    Ok(Home { notes: all("notes")?, folders: all("folders")?, canvases: all("canvases")?, ..Home::default() })
}

/// Gives a note or a canvas another number, with all that is in it.
fn renumber(t: &Transaction, was: i64, now: i64) -> Result<()> {
    let run = |sql: &str, p: &[&dyn rusqlite::ToSql]| t.prepare_cached(sql).and_then(|mut q| q.execute(p)).map(drop).map_err(why);
    run("DELETE FROM words WHERE rowid = ?1", &[&was])?;
    run("DELETE FROM comments WHERE note = ?1", &[&was])?;
    run("UPDATE notes SET id = ?2, indexed = 0 WHERE id = ?1", &[&was, &now])?;
    for t in ["blocks", "links", "versions", "old_blocks"] {
        run(&format!("UPDATE {t} SET note = ?2 WHERE note = ?1"), &[&was, &now])?;
    }
    run("UPDATE canvases SET id = ?2 WHERE id = ?1", &[&was, &now])?;
    run("UPDATE things SET canvas = ?2 WHERE canvas = ?1", &[&was, &now])
}

/// Files that notes show and that the server doesn't have, or that this device doesn't.
#[derive(Clone, Debug, PartialEq)]
pub enum Todo {
    Give { file: i64, item: i64 },
    /// `sealed` when no note that shows it is from before there were keys.
    Get { file: i64, sealed: bool },
    /// All that a note shows, after it stopped showing one.
    Shows { item: i64, files: Vec<i64> },
}

// What agents elsewhere did. A line is written by the agent, and by its person when they undo it.

/// The last line this device has from the server.
pub fn last_did(db: &Connection) -> Result<i64> {
    db.query_row("SELECT did FROM sync", [], |r| r.get(0)).map_err(why)
}

/// Lines that the server doesn't have as they are here, each with a number for this state of it, and sealed for the person.
pub fn untold(db: &Connection, me: &Me, most: usize) -> Result<Vec<(i64, i64, Vec<u8>)>> {
    let mut q = db.prepare_cached("SELECT u.id, u.n, d.at, d.acts, d.words, d.place, d.no, d.read, d.back, d.undo FROM untold u JOIN dids d ON d.id = u.id ORDER BY d.at, d.id LIMIT ?1").map_err(why)?;
    q.query_map([most as i64], |r| {
        let [acts, words, place] = [r.get::<_, String>(3)?, r.get(4)?, r.get(5)?];
        let [no, undo] = [r.get::<_, Option<String>>(6)?, r.get(9)?].map(|x| x.map_or(Value::Null, Value::from));
        let v = json!({ "at": r.get::<_, i64>(2)?, "acts": acts, "words": words, "place": place, "no": no, "read": r.get::<_, i64>(7)?, "back": r.get::<_, i64>(8)?, "undo": undo });
        Ok((r.get(0)?, r.get(1)?, rune_json::to_string(&v).unwrap_or_default()))
    }).and_then(Iterator::collect::<rusqlite::Result<Vec<(i64, i64, String)>>>).map_err(why)?
        .into_iter().filter_map(|(id, n, line)| keys::for_person(db, me, &a_line(id), line.as_bytes()).map(|b| Some((id, n, b?))).transpose()).collect()
}

fn a_line(id: i64) -> String { format!("did {id}") }

/// The server has it, or will never take it.
pub fn told(db: &Connection, id: i64, n: i64) -> Result<()> {
    db.execute("DELETE FROM untold WHERE id = ?1 AND n = ?2", [id, n]).map(drop).map_err(why)
}

/// Keeps a line from the server. Nothing, when this device has something newer to say about it.
///
/// One that can't be opened yet is asked for again after this device has keys.
pub fn came_did(db: &Connection, me: &Me, s: &Say) -> Result<Option<store::Did>> {
    if keys::secret(db)?.is_none() { return Ok(None) }
    let body = keys::from_agent(db, me, s.by, &a_line(s.item), &s.body)?.unwrap_or_default();
    let v = std::str::from_utf8(&body).ok().and_then(|b| rune_json::parse_owned(b).ok()).unwrap_or(Value::Null);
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
        // Pictures on canvases, one of them perhaps twice.
        let mut q = db.prepare_cached("SELECT canvas, data FROM things WHERE data LIKE '%\"file\"%'").map_err(why)?;
        let mut rows = q.query([]).map_err(why)?;
        while let Some(r) = rows.next().map_err(why)? {
            let Some(file) = crate::apps::canvas::file_of(r.get_ref(1).and_then(|k| Ok(k.as_str()?)).map_err(why)?) else { continue };
            let of = shown.entry(r.get(0).map_err(why)?).or_default();
            if !of.contains(&(file as i64)) { of.push(file as i64) }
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
                    out.push(Todo::Get { file: *f, sealed: keys::whole(db, k.space)? });
                }
            } else if !has.contains(f) && !k.lock.is_empty() && role.is_some_and(|s| s.open && (s.role != Role::Guest && s.level == wire::Level::Edit || !s.lets.is_empty())) {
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
    let other = was.tags != now.tags || was.people != now.people || ["date", "status", "trashed", "card", "does", "phone", "mail", "update", "long", "every", "until", "skip"].into_iter().any(fact) || was.rows.keys().any(|id| !now.rows.contains_key(id));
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
