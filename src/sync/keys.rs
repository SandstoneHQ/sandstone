//! Which keys this device has, what is sealed with which, and who gets them. `design/END-TO-END.md` has the whole of it, and
//! [`crate::lock`] the sealing.
//!
//! A space has a key, and so has each folder, note and canvas. The key of a thing is among its details, sealed with the key of the
//! folder around it or of the space, so whoever can open a folder can open all that is in it. A new key takes the place of the one
//! before when a thing goes somewhere else, or when somebody was removed. Those from before stay with it, because what was written
//! with them isn't written anew. All of them together are a [`Ring`].
//!
//! Our server passes keys on and can't open them, and nothing it says is taken on trust. A key counts only from somebody who is on
//! the list of the space, and that list is sealed with the key of the space, so our server can't put anybody on it. A new key of
//! something that is known here has to come with the ones it takes the place of, which only those have who could read it before. And
//! whatever would send something out readable, or in another place, needs a word on a sealed list too.

use std::collections::{BTreeMap, BTreeSet};

use rune_base64::STANDARD;
use rune_json::{Value, json};
use rusqlite::{Connection, OptionalExtension, params};

use super::book::{self, Item};
use super::wire::{self, Data as Details, Me, Role, Space};
use super::words::{ItemKind, Word};
use crate::lock::{Key, Pair, Public, Recovery};
use crate::store::Result;

/// The tables of version 22.
pub const TABLES: &str = "
    ALTER TABLE sync ADD COLUMN lock BLOB;
    ALTER TABLE sync ADD COLUMN door BLOB;
    ALTER TABLE sync ADD COLUMN paper TEXT;
    ALTER TABLE known ADD COLUMN lock TEXT NOT NULL DEFAULT '';
    ALTER TABLE came ADD COLUMN lock TEXT;
    CREATE TABLE rings (item INTEGER PRIMARY KEY, ring BLOB NOT NULL, over BLOB NOT NULL, spare BLOB NOT NULL DEFAULT X'') STRICT;
    CREATE TABLE turns (space INTEGER PRIMARY KEY, made BLOB) STRICT;
    CREATE TABLE heard (space INTEGER PRIMARY KEY, key BLOB NOT NULL, fork INTEGER NOT NULL DEFAULT 0) STRICT;
    CREATE TABLE met (space INTEGER NOT NULL, who INTEGER NOT NULL, public TEXT NOT NULL, PRIMARY KEY (space, who)) STRICT, WITHOUT ROWID;
    CREATE TABLE began (space INTEGER PRIMARY KEY) STRICT;
    CREATE TABLE missed (space INTEGER PRIMARY KEY) STRICT;
    CREATE TABLE whole (space INTEGER PRIMARY KEY) STRICT;
    CREATE TABLE shut (n INTEGER PRIMARY KEY, item INTEGER NOT NULL, kind TEXT NOT NULL, head TEXT NOT NULL, data BLOB NOT NULL, old INTEGER NOT NULL, bare INTEGER NOT NULL DEFAULT 0, needs INTEGER NOT NULL) STRICT;
    CREATE INDEX shut_needs ON shut(needs);
    CREATE INDEX shut_item ON shut(item);
    CREATE TABLE said (space INTEGER NOT NULL, what TEXT NOT NULL, value TEXT NOT NULL, told INTEGER NOT NULL, era INTEGER NOT NULL DEFAULT 1, n INTEGER NOT NULL DEFAULT 1, off INTEGER NOT NULL DEFAULT 0, PRIMARY KEY (space, what)) STRICT, WITHOUT ROWID;
    CREATE TABLE file_keys (file INTEGER PRIMARY KEY, key BLOB NOT NULL) STRICT;
    CREATE TABLE asked (item INTEGER NOT NULL, space INTEGER NOT NULL, seq INTEGER NOT NULL, parent INTEGER, data TEXT, PRIMARY KEY (item, space)) STRICT, WITHOUT ROWID;
    CREATE TABLE unsaid (id INTEGER PRIMARY KEY, note INTEGER NOT NULL, by_id INTEGER NOT NULL, at INTEGER NOT NULL, data TEXT NOT NULL) STRICT;
    CREATE TRIGGER comments_unsaid AFTER DELETE ON comments WHEN (SELECT live FROM sync) BEGIN
      INSERT OR REPLACE INTO unsaid VALUES (OLD.id, OLD.note, OLD.by_id, OLD.at, OLD.data);
    END;";

/// Everything that belongs to one account.
pub const NONE: &str = "DELETE FROM rings; DELETE FROM whole; DELETE FROM shut; DELETE FROM said; DELETE FROM file_keys; DELETE FROM turns; DELETE FROM heard; DELETE FROM met; DELETE FROM began; DELETE FROM missed;";

/// What has a key of its own. A comment and what a plugin keeps use the one of what they are in. Whatever there will be one day has one,
/// so an app from before knows that too.

/// What our server has to know of the details: what is in the Trash, and what of a comment anybody may change.
const BARE: [&str; 2] = ["trashed", "done"];
/// How words in a box begin. After it is base64.
const MARK: char = '~';
/// In the place of the key of a thing that has none of its own, once it is sealed.
const SEALED: &str = "-";

fn why(e: impl std::fmt::Display) -> String { e.to_string() }

/// The keys of one thing, the newest first.
#[derive(Clone, Debug, PartialEq)]
pub struct Ring {
    keys: Vec<Key>,
    /// From when two devices made the next one at once, and the other one counted. They only open, and stay on this device.
    spare: Vec<Key>,
}

impl Ring {
    pub fn new() -> Ring { Ring { keys: vec![Key::new()], spare: Vec::new() } }

    pub fn read(b: &[u8]) -> Option<Ring> {
        if b.is_empty() || b.len() % 32 != 0 { return None }
        b.chunks(32).map(Key::from).collect::<Option<_>>().map(|keys| Ring { keys, spare: Vec::new() })
    }

    pub fn bytes(&self) -> Vec<u8> { bytes(&self.keys) }
    pub fn newest(&self) -> &Key { &self.keys[0] }
    pub fn n(&self) -> i64 { self.keys.len() as i64 }
    /// The one with this number, counted from 1.
    fn at(&self, n: i64) -> Option<&Key> { self.keys.get(usize::try_from(self.n() - n).ok()?) }
    /// As it was when that one was the newest.
    fn until(&self, n: i64) -> Option<Ring> { self.keys.get(usize::try_from(self.n() - n).ok()?..).filter(|r| !r.is_empty()).map(|r| Ring { keys: r.to_vec(), spare: Vec::new() }) }

    /// With a new key, and all that were there.
    pub fn grown(&self) -> Ring { Ring { keys: std::iter::once(Key::new()).chain(self.keys.iter().cloned()).collect(), spare: self.spare.clone() } }

    /// Which of them opens it, and what is in it.
    fn find(&self, about: &str, b: &[u8]) -> Option<(&Key, Vec<u8>)> { self.keys.iter().chain(&self.spare).find_map(|k| Some((k, k.open(about, b)?))) }
    pub fn open(&self, about: &str, b: &[u8]) -> Option<Vec<u8>> { self.find(about, b).map(|f| f.1) }

    pub fn words(&self, about: &str, w: &str) -> String { sealed_words(&self.newest().seal(about, w.as_bytes())) }
    pub fn read_words(&self, about: &str, s: &str) -> Option<String> { String::from_utf8(self.open(about, &boxed(s)?)?).ok() }

    /// Whether a key with this mark is among them.
    fn marked(&self, m: &[u8]) -> bool { self.keys.iter().any(|k| mark(k) == m) }

    /// Keeps those that aren't here yet, only to open what was sealed with them. False when none of them is known.
    pub fn spares(&mut self, r: &Ring) -> bool {
        let knows = |has: &Ring, k: &Key| has.keys.contains(k) || has.spare.contains(k);
        if !r.keys.iter().any(|k| knows(self, k)) { return false }
        for k in &r.keys { if !knows(self, k) { self.spare.push(k.clone()) } }
        true
    }

    /// These keys in the place of those that were here. Whoever made them has to have had the ones from before, so `None` when these
    /// have nothing to do with each other, unless that is all right here. Nothing that was here once is ever lost.
    fn over(mut self, had: Option<&Ring>, any: bool) -> Option<Ring> {
        let Some(h) = had else { return Some(self) };
        let has = |r: &Ring, k: &Key| r.keys.contains(k) || r.spare.contains(k);
        if !h.keys.iter().all(|k| has(&self, k)) {
            // Those are from before the ones here.
            if h.keys.ends_with(&self.keys) { return Some(h.clone()) }
            if !any && self.keys.last() != h.keys.last() { return None }
        }
        for k in h.keys.iter().chain(&h.spare) { if !has(&self, k) { self.spare.push(k.clone()) } }
        Some(self)
    }
}

fn bytes(all: &[Key]) -> Vec<u8> { all.iter().flat_map(|k| k.bytes().iter().copied()).collect() }

fn sealed_words(b: &[u8]) -> String { format!("{MARK}{}", STANDARD.encode(b)) }
fn boxed(s: &str) -> Option<Vec<u8>> { STANDARD.decode(s.strip_prefix(MARK)?.as_bytes()).ok() }

/// Which key something was sealed with, without saying the key.
fn mark(k: &Key) -> Vec<u8> { k.of("mark").bytes()[..8].to_vec() }

/// Also one of a kind that only a later version knows. It is kept until this one is that version.
pub fn is_sealed(body: &[u8]) -> bool { body.len() >= crate::lock::MORE && crate::lock::is_kind(body[0]) }

// What each box is about.
fn a_space(space: i64, n: i64) -> String { format!("space {space} {n}") }
fn a_before(space: i64, n: i64) -> String { format!("before {space} {n}") }
fn an_item(item: i64) -> String { format!("item {item}") }
fn all_of(space: i64) -> String { format!("all of {space}") }
fn a_detail(item: i64, k: &str) -> String { format!("item {item} {k}") }
pub fn a_body(item: i64) -> String { format!("body {item}") }
pub fn a_file(file: i64) -> String { format!("file {file}") }
fn a_use(file: i64, item: i64) -> String { format!("file {file} in {item}") }
const DOOR: &str = "door";
const HALF: &str = "half";
const PAPER: &str = "secret";

// What is on the disk.

pub fn secret(db: &Connection) -> Result<Option<Key>> { column(db, "lock") }

fn column(db: &Connection, name: &str) -> Result<Option<Key>> {
    let b: Option<Vec<u8>> = db.query_row(&format!("SELECT {name} FROM sync"), [], |r| r.get(0)).map_err(why)?;
    Ok(b.and_then(|b| Key::from(&b)))
}

/// The letters for the paper belong to one secret, so with another one those from before are nothing. And the keys that are here are
/// from before this person began again, when there was another one.
pub fn keep_secret(db: &Connection, k: &Key) -> Result<()> {
    if secret(db)?.is_some_and(|was| was != *k) { db.execute("INSERT OR IGNORE INTO began (space) SELECT item FROM rings", []).map_err(why)?; }
    db.execute("UPDATE sync SET paper = NULL, lock = ?1, door = NULL", [&k.bytes()[..]]).map(drop).map_err(why)
}

/// No secret and nothing about one.
pub fn no_secret(db: &Connection) -> Result<()> { db.execute("UPDATE sync SET lock = NULL, door = NULL, paper = NULL", []).map(drop).map_err(why) }
/// Whether the secret on this device is the one that belongs to this public half.
pub fn is_theirs(db: &Connection, public: Option<Public>) -> Result<bool> { Ok(secret(db)?.is_some_and(|k| Some(Pair::of(&k).public) == public)) }

/// The pair of this person, when this device has the right one: the server can know a newer one, from another device where they
/// began again.
fn pair(db: &Connection, me: &Me) -> Result<Option<Pair>> { Ok(secret(db)?.map(|k| Pair::of(&k)).filter(|p| Some(p.public) == me.public)) }

/// What the window has to know about the keys here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Held {
    /// Somebody is signed in, and this device has no key for their notes yet.
    pub dark: bool,
    /// People and agents who wait until this person says that they are who they say. See [`strangers`].
    pub strangers: Vec<(i64, i64)>,
    /// The recovery key is on this device, because nobody has said yet that they kept it.
    pub paper: Option<String>,
    /// What this device shows while it asks another one, and whether the answer is there.
    pub letters: Option<String>,
    pub handed: bool,
    /// The notes that somebody here made public, and the spaces whose dates may go to a calendar elsewhere, with 0 for all. What
    /// our server says about that isn't enough to send it anything that can be read.
    pub public: BTreeSet<u64>,
    pub dates: BTreeSet<i64>,
    /// What this person let their agents elsewhere into, here or on another device: the agent, the space and the thing in it.
    pub given: BTreeSet<(i64, i64, i64)>,
    /// Invitations into a private folder from whoever owns the space around it. Those need no answer: this person is in that space already.
    pub own: BTreeSet<i64>,
}

pub fn held(db: &Connection, me: &Me) -> Result<Held> {
    let dark = is_dark(db, me)?;
    let (mut public, mut dates) = (BTreeSet::new(), BTreeSet::new());
    if !dark && !me.is_agent() {
        for s in me.spaces.iter().filter(|s| !s.pages.is_empty()) {
            let all = list(db, s.id)?;
            for p in &s.pages { if all.contains_key(&format!("p {}", p.item)) && is_in(db, p.item as i64, s.id)? { public.insert(p.item); } }
        }
        if !me.links.is_empty() { dates = mine(db, me)?.keys().filter_map(|w| w.strip_prefix("c ")?.parse().ok()).collect() }
    }
    let mut given = BTreeSet::new();
    if !dark && me.agents.iter().any(|a| a.live) {
        given = mine(db, me)?.keys().filter_map(|w| { let mut x = w.strip_prefix("l ")?.split(' ').map(str::parse); Some((x.next()?.ok()?, x.next()?.ok()?, x.next()?.ok()?)) }).collect();
    }
    let mut own = BTreeSet::new();
    if !dark && !me.is_agent() { for i in me.invites.iter().filter(|i| i.within != 0) { if is_from_owner(db, me, i)? { own.insert(i.id); } } }
    Ok(Held { dark, given, own, strangers: strangers(db, me)?, paper: paper(db)?.filter(|_| !dark).map(|r| r.shown()), letters: if dark { letters(db, me)? } else { None }, handed: dark && handed(db, me)?.is_some(), public, dates })
}

/// Our server can't let somebody into anything like this: the key has to come from the owner of the space, who is known here by theirs.
fn is_from_owner(db: &Connection, me: &Me, i: &wire::Invite) -> Result<bool> {
    let Some(s) = me.space(i.within).filter(|s| i.item == 0 && s.role == Role::Member && me.space(i.at).is_none()) else { return Ok(false) };
    let (Some(owner), Some(p)) = (s.people.iter().find(|p| p.role == Role::Owner && p.id == i.who), i.giver) else { return Ok(false) };
    if person(&list(db, s.id)?, owner.id, false) != Some(p) || is_changed(db, s.id, owner.id, &p)? { return Ok(false) }
    Ok(invited_ring(pair(db, me)?.as_ref(), i).is_some())
}

/// Whether something is in this space, as this device knows it.
fn is_in(db: &Connection, item: i64, space: i64) -> Result<bool> {
    let Some(k) = book::known(db, item)?.filter(|k| k.space == space && k.kind != ItemKind::Space) else { return Ok(false) };
    // What was moved out of it here isn't in it any more, whatever the server says until it hears that.
    Ok(book::here(db, item, &k.kind, Some(&k))?.is_none_or(|h| h.space == space))
}

/// An agent that may read something, and nobody gave it the keys for any of it yet.
pub fn waiting(db: &Connection, me: &Me) -> Result<bool> {
    let mut all = me.spaces.iter().flat_map(|s| s.rules.iter().map(move |r| (s.id, r))).filter(|(_, r)| r.level > crate::agents::Level::Off).peekable();
    if !me.is_agent() || all.peek().is_none() { return Ok(false) }
    for (space, r) in all {
        if ring(db, if r.item == 0 { space } else { r.item })?.is_some() { return Ok(false) }
        if r.item == 0 {
            for l in me.space(space).iter().flat_map(|s| &s.most) { if ring(db, l.item)?.is_some() { return Ok(false) } }
        }
    }
    Ok(true)
}

/// Whether there is something to open and nothing here to open it with.
pub fn is_dark(db: &Connection, me: &Me) -> Result<bool> { Ok(me.public.is_some() && pair(db, me)?.is_none()) }

pub fn ring(db: &Connection, item: i64) -> Result<Option<Ring>> { Ok(stored(db, item)?.map(|r| r.0)) }

fn stored(db: &Connection, item: i64) -> Result<Option<(Ring, Vec<u8>)>> {
    let r: Option<(Vec<u8>, Vec<u8>, Vec<u8>)> = db.prepare_cached("SELECT ring, over, spare FROM rings WHERE item = ?1").map_err(why)?.query_row([item], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional().map_err(why)?;
    Ok(r.and_then(|(r, over, spare)| Some((Ring { spare: Ring::read(&spare).map(|r| r.keys).unwrap_or_default(), ..Ring::read(&r)? }, over))))
}

/// The keys for something new that is written in a thing. `None` while it has to get another one first, because somebody who was
/// removed knows this one, or while there are none.
pub fn to_write(db: &Connection, item: i64) -> Result<Option<Ring>> {
    let Some(r) = ring(db, item)? else { return Ok(None) };
    if let Some(k) = book::known(db, item)? && turning(db, k.space)? { return Ok(None) }
    if let Some(k) = book::known(db, item)?.filter(|k| k.kind.has_key()) && (stale(db, item, holder(&k))? || !stale_around(db, &k)?.is_empty()) { return Ok(None) }
    Ok(Some(r))
}

/// Keeps the keys of a thing, when they come from somebody who had those from before. What waited for them can be read now.
pub fn put_ring(db: &Connection, item: i64, r: &Ring, over: &[u8]) -> Result<()> {
    let was = stored(db, item)?;
    let Some(all) = r.clone().over(was.as_ref().map(|w| &w.0), false) else { return Ok(()) };
    let over = match &was { Some(w) if all.keys != r.keys => &w.1[..], _ => over };
    if was.as_ref().is_some_and(|w| w.0 == all && w.1 == over) { return Ok(()) }
    set_ring(db, item, &all, over)
}

fn set_ring(db: &Connection, item: i64, all: &Ring, over: &[u8]) -> Result<()> {
    db.prepare_cached("INSERT INTO rings (item, ring, over, spare) VALUES (?1, ?2, ?3, ?4) ON CONFLICT (item) DO UPDATE SET ring = ?2, over = ?3, spare = ?4")
        .and_then(|mut q| q.execute(params![item, all.bytes(), over, bytes(&all.spare)])).map_err(why)?;
    free(db, "needs = ?1 OR item = ?1", item)
}

/// Whatever waits is looked at once more. This version may know a kind of box that the one before didn't.
pub fn try_again(db: &Connection) -> Result<()> { free(db, "?1 = 0", 0) }

fn free(db: &Connection, which: &str, item: i64) -> Result<()> {
    let waits: Vec<(i64, i64, ItemKind, String, Vec<u8>, (bool, bool))> = db.prepare_cached(&format!("SELECT n, item, kind, head, data, old, bare FROM shut WHERE {which} ORDER BY n")).map_err(why)?
        .query_map([item], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, (r.get(5)?, r.get(6)?)))).and_then(Iterator::collect).map_err(why)?;
    for (n, item, kind, head, data, old) in waits {
        book::came_as(db, n, item, &kind, &head, &data, old)?;
        db.execute("DELETE FROM shut WHERE n = ?1", [n]).map_err(why)?;
    }
    Ok(())
}

/// Stands for the key around a thing when the server doesn't have its newest one. No key has this mark.
const UNTOLD: &[u8] = b"untold";

/// Whether the server lacks the newest key of a thing.
pub fn is_untold(over: &[u8]) -> bool { over == UNTOLD }

/// Puts something that arrived aside until the keys of `needs` are here.
pub fn shut(db: &Connection, n: i64, kind: &ItemKind, needs: i64) -> Result<()> {
    db.execute("INSERT INTO shut (n, item, kind, head, data, old, bare, needs) SELECT n, item, ?2, head, data, old, bare, ?3 FROM came WHERE n = ?1", params![n, kind, needs]).map_err(why)?;
    db.execute("DELETE FROM came WHERE n = ?1", [n]).map(drop).map_err(why)
}

/// The item is gone, so what waited for its keys is of no use.
pub fn unshut(db: &Connection, item: i64) -> Result<()> { db.prepare_cached("DELETE FROM shut WHERE item = ?1").and_then(|mut q| q.execute([item])).map(drop).map_err(why) }

/// It isn't in this space any more, so what the server said of it there is of no use. What waits for its keys in another place still
/// is, and so are its words, which are the same wherever it is.
pub fn left(db: &Connection, item: i64, space: i64) -> Result<()> {
    db.prepare_cached("DELETE FROM shut WHERE item = ?1 AND json_extract(head, '$.t') = 'item' AND json_extract(head, '$.space') = ?2").and_then(|mut q| q.execute(params![item, space.to_string()])).map_err(why)?;
    db.prepare_cached("DELETE FROM shut WHERE item = ?1 AND NOT EXISTS (SELECT 1 FROM shut WHERE item = ?1 AND json_extract(head, '$.t') = 'item')").and_then(|mut q| q.execute([item])).map(drop).map_err(why)
}

/// The same for everything in a space that is gone.
pub fn all_left(db: &Connection, space: i64) -> Result<()> {
    let all: Vec<i64> = db.prepare_cached("SELECT DISTINCT item FROM shut WHERE json_extract(head, '$.space') = ?1").map_err(why)?.query_map([space.to_string()], |r| r.get(0)).and_then(Iterator::collect).map_err(why)?;
    all.into_iter().try_for_each(|i| left(db, i, space))
}

/// The server has it as this device just sent it, so what it said before that is over.
pub fn sent(db: &Connection, item: i64, space: i64, seq: i64) -> Result<()> {
    let n = db.prepare_cached("DELETE FROM shut WHERE item = ?1 AND json_extract(head, '$.t') = 'item' AND (json_extract(head, '$.space') <> ?2 OR json_extract(head, '$.seq') < ?3)")
        .and_then(|mut q| q.execute(params![item, space.to_string(), seq])).map_err(why)?;
    if n > 0 { free_words(db, item)? }
    Ok(())
}

/// A later word about where the item is and what it is called was opened, so those before it aren't needed. The words that waited
/// behind them are, in their order, and `free_words` lets them go on.
pub fn passed(db: &Connection, item: i64, moves: i64, space: i64, seq: i64) -> Result<bool> {
    db.prepare_cached("DELETE FROM shut WHERE item = ?1 AND json_extract(head, '$.t') = 'item' AND (coalesce(json_extract(head, '$.moves'), 0) < ?2
        OR coalesce(json_extract(head, '$.moves'), 0) = ?2 AND json_extract(head, '$.space') = ?3 AND json_extract(head, '$.seq') <= ?4)")
        .and_then(|mut q| q.execute(params![item, moves, space.to_string(), seq])).map(|n| n > 0).map_err(why)
}

pub fn free_words(db: &Connection, item: i64) -> Result<()> {
    if db.prepare_cached("SELECT 1 FROM shut WHERE item = ?1 AND json_extract(head, '$.t') = 'item'").and_then(|mut q| q.exists([item])).map_err(why)? { return Ok(()) }
    free(db, "item = ?1", item)
}

/// Whether anything that arrived can't be opened yet.
pub fn waits(db: &Connection) -> Result<bool> { db.prepare_cached("SELECT 1 FROM shut").and_then(|mut q| q.exists([])).map_err(why) }

pub fn is_shut(db: &Connection, item: i64) -> Result<bool> { db.prepare_cached("SELECT 1 FROM shut WHERE item = ?1").and_then(|mut q| q.exists([item])).map_err(why) }

/// The spaces with words that weren't taken because they came without a box, and that are in one now. Those words are dropped here, and all of
/// the space has to be heard once more. Only of the notes that `may` allows, which is asked once for each of these words.
pub fn sealed_since(db: &Connection, me: &Me, mut may: impl FnMut(i64) -> bool) -> Result<Vec<i64>> {
    let all: Vec<(i64, i64, i64, Vec<u8>)> = db.prepare_cached("SELECT n, item, CAST(json_extract(head, '$.space') AS INTEGER), data FROM shut WHERE json_extract(head, '$.t') = 'up'").map_err(why)?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).and_then(Iterator::collect).map_err(why)?;
    let mut out = Vec::new();
    for (n, item, space, data) in all {
        let left = |r: &wire::Keys| r.bare.contains(&item);
        if is_sealed(&data) || me.space(space).and_then(|s| s.ring.as_ref()).is_none_or(left) || !may(item) { continue }
        db.prepare_cached("DELETE FROM shut WHERE n = ?1").and_then(|mut q| q.execute([n])).map_err(why)?;
        if !out.contains(&space) { out.push(space) }
    }
    Ok(out)
}

/// Nothing from before there were keys is left in this space, so what comes without a box isn't from anybody in it.
pub fn whole(db: &Connection, space: i64) -> Result<bool> { db.prepare_cached("SELECT 1 FROM whole WHERE space = ?1").and_then(|mut q| q.exists([space])).map_err(why) }

// What arrives.

/// The details of something that arrived.
pub struct Opened {
    pub data: Details,
    /// Its key as the server has it.
    pub lock: String,
    /// Its keys, when they aren't on the disk yet, and which key they were sealed with.
    pub ring: Option<(Ring, Vec<u8>)>,
    /// It came with older keys than the ones here, for another place than the one it is in here. Then how it is here counts, and the server
    /// hears that again.
    pub ours: bool,
    /// The same, and this person isn't in the space any more that it is in here. So it is where the server says, and what was written in the
    /// other place stays out of it.
    pub back: bool,
    /// If it is here too, it never went out from here: it has no key yet, or one that was made here. Another computer has a copy of all that
    /// is on this one, and was faster.
    pub twin: bool,
}

pub enum Head {
    Is(Opened),
    /// It opens once the keys of this are here.
    Needs(i64),
}

/// Reads the details of a thing. `of` knows the keys of others, also of those that arrived a moment ago, and `was` is how it was.
///
/// Our server says where a thing is, and what is written in it next is sealed for whoever can read that place. So a place counts only
/// when the key of the thing is there in a box of that place, and when that key comes with the ones that are known here.
pub fn open(db: &Connection, id: i64, was: Option<&Item>, v: &Value, of: impl Fn(i64) -> Result<Option<Ring>>) -> Result<Head> {
    let (kind, space, parent) = (wire::kind(v), wire::id(v, "space"), wire::id(v, "parent"));
    let all = wire::data(v.get("data"));
    let word = |s: &str| rune_json::parse_owned(s).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default();
    let around = if parent != 0 { parent } else { space };
    let has_box = all.values().any(|v| boxed(&word(v)).is_some());
    let locked = was.is_some_and(|w| !w.lock.is_empty());
    // One that has keys here is never readable again, also when it is said to have been gone in between.
    if !has_box && !locked && !whole(db, space)? && (!kind.has_key() || of(id)?.is_none()) {
        // From before there were keys.
        return Ok(Head::Is(Opened { data: all, lock: String::new(), ring: None, ours: false, back: false, twin: false }));
    }
    let same = was.is_some_and(|w| holder(w) == around);
    // The folder it is in can be in two places too, with other keys in each.
    let stays = same && was.is_some_and(|w| w.space == space);
    let (mut ours, mut back, mut twin) = (false, false, false);
    let (ring, lock, new) = if kind.has_key() {
        let key = all.get("key").map(|k| word(k)).unwrap_or_default();
        let has = of(id)?;
        // Whoever was let into this alone doesn't know what it was sealed with, and does when they are let into what is around it.
        let bound = || Ok::<_, String>(stored(db, id)?.is_none_or(|(_, over)| !over.is_empty()) || of(around)?.is_none_or(|r| boxed(&key).is_none_or(|b| r.find(&a_detail(id, "key"), &b).is_none())));
        if same && !key.is_empty() && was.is_some_and(|w| w.lock == key) && has.is_some() && bound()? {
            (has, key, None)
        } else {
            let Some(b) = boxed(&key) else { return Ok(Head::Needs(id)) };
            let there = of(around)?;
            match there.as_ref().and_then(|r| r.find(&a_detail(id, "key"), &b).and_then(|(k, b)| Some((r, k, Ring::read(&b)?)))) {
                Some((h, k, r)) => {
                    // One that went can also come back in the same place from a computer that was put back to an older copy of itself. It got other
                    // keys there, which have nothing to do with the last ones, in a box of what that copy knew of around it. When that isn't the
                    // newest, this gets another key before anything is written in it. The same when all of the space went and came back.
                    // It can also have been removed and made again in the same place while this computer was away, with a key of its own. Whoever did
                    // that has the newest key of what it is in. Our server could say an old box as if it was that, so here too it gets another
                    // key before anything is written in it.
                    let made = has.is_some() && k == h.newest() && was.is_some_and(|w| w.moves >= 0 && wire::is_remade(w.moves, wire::num(v, "moves")));
                    let remade = stays && made;
                    let any = remade || has.is_some() && (was.is_some_and(|w| w.moves == book::AGAIN) || !locked && was_in(db, id, h)? || !locked && k == h.newest() && is_at_home(db, id, &kind, was, (space, around))?);
                    let theirs = r.n();
                    twin = was.is_none() && has.as_ref().is_none_or(|x| !x.keys.iter().chain(&x.spare).any(|k| r.keys.contains(k)));
                    // Our server can say an old box once more, and whoever could read this then knows the key in it. So without the newest key
                    // that is known here it moves nothing. What is here stays where it is, with its keys, and the server hears so. When there
                    // is nothing here any more, it is there with the keys that came and with none of the others.
                    let strange = remade && has.as_ref().is_some_and(|x| !r.keys.contains(x.newest()));
                    // Hearing the same key once more doesn't make it a good one to write with.
                    let still = has.as_ref().is_some_and(|x| x.newest() == r.newest()) && stored(db, id)?.is_some_and(|(_, over)| is_untold(&over));
                    let old = has.as_ref().is_some_and(|x| !r.keys.contains(x.newest())) && !stays && !any && !was_in(db, id, h)?;
                    let here = old && book::here(db, id, &kind, was)?.is_some();
                    back = here && was.map_or(Ok(false), |w| book::is_out(db, w.space))?;
                    ours = here && !back;
                    // What somebody wrote with that key, who was away and knew one of these, can still be read.
                    // When it was made again there, the others only know the keys from there. So those stay among its keys, or they would refuse
                    // what comes from here, and nobody could read what it is called.
                    if ours && made { adopt(db, id, &r)? } else if ours { spare(db, id, &r)? }
                    if old && !ours { db.prepare_cached("DELETE FROM rings WHERE item = ?1").and_then(|mut q| q.execute([id])).map_err(why)?; }
                    let Some(r) = (if old { Some(r) } else { r.over(has.as_ref(), any) }) else { return Ok(Head::Needs(around)) };
                    // Somebody who was away put it back with the keys they had, and there are newer ones here. What is sealed with those
                    // could be opened by nobody else, so it gets another key that everybody is told, before anything is written in it.
                    let over = if old || strange || still || r.n() > theirs { UNTOLD.to_vec() } else { mark(k) };
                    (Some(r.clone()), key, Some((r, over)))
                }
                // A guest was given the keys of this one, and can't open what it is in.
                // Whoever is in all of it only waits for the key of a new space, which can come later than what is in it.
                None if has.is_some() && there.is_none() && ring(db, space)?.is_none() && is_guest(db, space)? => (has, key, None),
                None => return Ok(Head::Needs(around)),
            }
        }
    } else {
        (of(around)?, SEALED.to_owned(), None)
    };
    let Some(r) = ring else { return Ok(Head::Needs(around)) };
    let (mut data, mut opened) = (Details::new(), kind.has_key());
    // What a plugin keeps has a detail with that name too.
    for (k, v) in all.into_iter().filter(|(k, _)| k != "key" || !kind.has_key()) {
        if BARE.contains(&k.as_str()) {
            data.insert(k, v);
            continue;
        }
        let w = word(&v);
        // Something that a later version lets our server read isn't for this one, and nothing else is ever sent readable.
        if boxed(&w).is_none() { continue }
        match r.read_words(&a_detail(id, &k), &w) {
            Some(v) => drop(data.insert(k, v)),
            None => return Ok(Head::Needs(if kind.has_key() { id } else { around })),
        }
        opened = true;
    }
    // One without a key of its own is somewhere else only when what is in it says so.
    if !opened && was.is_some() && !same { return Ok(Head::Needs(around)) }
    Ok(Head::Is(Opened { data, lock, ring: new.filter(|_| !ours), ours, back, twin }))
}

/// Keys that open what comes, and that nothing here is written with. Only next to one that is known already, or anybody could write in here.
pub fn spare(db: &Connection, id: i64, r: &Ring) -> Result<()> {
    let Some((mut has, _)) = stored(db, id)? else { return Ok(()) };
    if !has.spares(r) { return Ok(()) }
    db.prepare_cached("UPDATE rings SET spare = ?2 WHERE item = ?1").and_then(|mut q| q.execute(params![id, bytes(&has.spare)])).map(drop).map_err(why)
}

/// Keys of others who made the same thing again. They only open, but go along with the next one, so that all of them have all keys.
fn adopt(db: &Connection, id: i64, r: &Ring) -> Result<()> {
    let Some((mut has, over)) = stored(db, id)? else { return Ok(()) };
    for k in &r.keys { if !has.keys.contains(k) { has.keys.push(k.clone()) } }
    put_ring(db, id, &has, &over)
}

/// The keys that came with an older word about where a thing is, when they can be opened.
pub fn older(id: i64, v: &Value, of: impl Fn(i64) -> Result<Option<Ring>>) -> Result<Option<Ring>> {
    let around = match wire::id(v, "parent") { 0 => wire::id(v, "space"), p => p };
    let Some(b) = wire::data(v.get("data")).get("key").and_then(|k| rune_json::parse_owned(k).ok()).and_then(|k| boxed(k.as_str()?)) else { return Ok(None) };
    Ok(of(around)?.and_then(|r| Ring::read(&r.open(&a_detail(id, "key"), &b)?)))
}

/// Whether the last keys of a thing that were known here are in a box of this place.
fn was_in(db: &Connection, id: i64, around: &Ring) -> Result<bool> { Ok(stored(db, id)?.is_some_and(|(_, over)| !over.is_empty() && around.marked(&over))) }

/// The server never said that it has the keys that this device made for a thing, and now it has it with others. That is right when
/// another device of the same people was first: when it is where it is here, or anywhere in their Personal, as long as nobody has only a
/// part of that.
fn is_at_home(db: &Connection, id: i64, kind: &ItemKind, was: Option<&Item>, (space, holds): (i64, i64)) -> Result<bool> {
    let Some(here) = book::here(db, id, kind, was)?.filter(|i| i.space == space) else { return Ok(false) };
    let own = db.prepare_cached("SELECT 1 FROM sync WHERE personal = ?1").and_then(|mut q| q.exists([space])).map_err(why)?;
    Ok((own || holder(&here) == holds) && !list(db, space)?.keys().any(|w| w.starts_with("l ")))
}

/// Whether words of a thing that isn't known here have to wait until it is said where it is, with its key. Our server alone can't say that.
pub fn is_homeless(db: &Connection, id: i64, space: i64) -> Result<bool> { Ok(whole(db, space)? || ring(db, id)?.is_some()) }

/// Words that arrived. `None` is that this device has no key for them. With `bare` they came while there could still be readable ones.
pub fn body(db: &Connection, item: i64, space: i64, r: Option<&Ring>, b: &[u8], bare: bool) -> Result<Option<Vec<u8>>> {
    if !is_sealed(b) { return Ok((bare || !whole(db, space)?).then(|| b.to_vec())) }
    Ok(r.and_then(|r| r.open(&a_body(item), b)))
}

// What goes out.

/// A change of details, sealed.
pub struct Sealed {
    pub head: Value,
    pub lock: String,
    pub ring: Option<(Ring, Vec<u8>)>,
}

/// Whether a thing needs another key before anything more is written in it: somebody who had the one around it was removed.
fn stale(db: &Connection, id: i64, holder: i64) -> Result<bool> {
    let (Some((_, over)), Some(h)) = (stored(db, id)?, ring(db, holder)?) else { return Ok(false) };
    Ok(!over.is_empty() && over != mark(h.newest()))
}

/// It came to somebody who was let into this alone, so nobody here knows whose key is around it.
fn is_loose(db: &Connection, id: i64) -> Result<bool> { Ok(stored(db, id)?.is_some_and(|(_, over)| over.is_empty())) }

fn holder(i: &Item) -> i64 { if i.parent != 0 { i.parent } else { i.space } }

/// The folders and the note around something that need another key first, the outermost first.
pub fn stale_around(db: &Connection, i: &Item) -> Result<Vec<(i64, ItemKind)>> {
    let mut out = Vec::new();
    let mut at = i.parent;
    for _ in 0..100 {
        let Some(k) = book::known(db, at)?.filter(|_| at != 0) else { break };
        if stale(db, at, holder(&k))? { out.push((at, k.kind.clone())) }
        at = k.parent;
    }
    out.reverse();
    Ok(out)
}

/// Whether a thing has to be sent because of its key alone.
pub fn needs_key(db: &Connection, id: i64, now: &Item, was: Option<&Item>) -> Result<bool> {
    let Some(w) = was else { return Ok(true) };
    Ok(w.lock.is_empty() || now.kind.has_key() && (w.space != now.space || holder(w) != holder(now) || stale(db, id, holder(now))?))
}

/// What the server hears about a thing: what is different since `was`, sealed, with its key when that is new. `None` while the
/// keys of what it is in aren't here.
pub fn seal(db: &Connection, id: i64, i: &Item, was: Option<&Item>) -> Result<Option<Sealed>> {
    if !is_sure(db, i.space)? || turning(db, i.space)? { return Ok(None) }
    let Some(around) = ring(db, holder(i))? else {
        // A guest changes the folder they were let into, and can't open what that is in.
        let own_ring = ring(db, id)?;
        let Some((r, w)) = own_ring.zip(was).filter(|(_, w)| i.kind.has_key() && holder(w) == holder(i) && !w.lock.is_empty()) else { return Ok(None) };
        return Ok(Some(Sealed { head: head(id, i, Some(w), &r, None), lock: w.lock.clone(), ring: None }));
    };
    if !i.kind.has_key() {
        return Ok(Some(Sealed { head: head(id, i, was, &around, None), lock: SEALED.into(), ring: None }));
    }
    let has = ring(db, id)?;
    if !needs_key(db, id, i, was)? && let (Some(r), Some(w)) = (&has, was) {
        return Ok(Some(Sealed { head: head(id, i, was, r, None), lock: w.lock.clone(), ring: None }));
    }
    // One that the server doesn't know yet keeps the key it was given here, however often it is sent. But when that was for another place, or
    // somebody was removed since, there are others who know it, whatever the server says that it never had.
    let r = match has {
        Some(r) if was.is_some_and(|w| !w.lock.is_empty()) || stale(db, id, holder(i))? || is_loose(db, id)? => r.grown(),
        Some(r) => r,
        None => Ring::new(),
    };
    let lock = sealed_words(&around.newest().seal(&a_detail(id, "key"), &r.bytes()));
    let over = mark(around.newest());
    if was.is_none() { put_ring(db, id, &r, &over)? }
    Ok(Some(Sealed { head: head(id, i, was, &r, Some(&lock)), lock, ring: Some((r, over)) }))
}

fn head(id: i64, i: &Item, was: Option<&Item>, r: &Ring, key: Option<&str>) -> Value {
    // From before there were keys: all of it goes once more, in boxes.
    let same = was.filter(|w| !w.lock.is_empty());
    let mut data: Vec<(String, Value)> = Vec::new();
    for (k, v) in i.data.iter().filter(|(k, v)| same.is_none_or(|w| w.data.get(*k) != Some(v))) {
        data.push((k.clone(), if BARE.contains(&k.as_str()) { rune_json::parse_owned(v).unwrap_or(Value::Null) } else { Value::from(r.words(&a_detail(id, k), v)) }));
    }
    for k in was.iter().flat_map(|w| w.data.keys()).filter(|k| !i.data.contains_key(*k)) {
        data.push((k.clone(), Value::Null));
    }
    let mut out = vec![("t".to_owned(), Value::from(Word::Put.as_str())), ("item".to_owned(), Value::from(id.to_string())), ("space".to_owned(), Value::from(i.space.to_string()))];
    match was {
        None => out.push(("kind".into(), Value::from(i.kind.as_str()))),
        Some(w) => out.push(("had".into(), Value::from(w.seq))),
    }
    if was.is_none_or(|w| w.parent != i.parent || w.space != i.space) {
        out.push(("parent".into(), Value::from(i.parent.to_string())));
    }
    if let Some(k) = key {
        data.push(("key".into(), Value::from(k)));
        if let Some(w) = was { out.push(("was".into(), Value::from(w.lock.as_str()))) }
    }
    if !data.is_empty() {
        out.push(("data".into(), Value::Object(data.into_iter().collect())));
    }
    Value::Object(out.into_iter().collect())
}

/// A new space with its first key, or a new name for one.
pub fn space_body(db: &Connection, me: &Me, id: i64, name: &str, look: &str, within: i64, new: bool) -> Result<Option<Value>> {
    let Some(p) = pair(db, me)? else { return Ok(None) };
    let r = match ring(db, id)? {
        Some(r) => r,
        None if new => {
            let r = Ring::new();
            put_ring(db, id, &r, &[])?;
            knows_now(db, id, &r)?;
            db.execute("INSERT OR IGNORE INTO whole (space) VALUES (?1)", [id]).map_err(why)?;
            r
        }
        None => return Ok(None),
    };
    // The server takes no words as nothing said.
    let look = if look.is_empty() { "letter".to_owned() } else { r.words(&a_detail(id, "look"), look) };
    let name = r.words(&a_detail(id, "name"), name);
    if !new { return Ok(Some(json!({ "name": name, "look": look }))) }
    // Said together with it, and not only once the server answers: when this device is gone right after that, the others know which key counts.
    counts_now(db, id)?;
    // One that the server lost has more than one, and those after the first follow.
    let b = r.at(1).and_then(|k| p.wrap(&p.public, &a_space(id, 1), k)).ok_or("that key can\u{2019}t be used")?;
    let mut out = json!({ "id": id.to_string(), "name": name, "look": look, "public": STANDARD.encode(&p.public.0), "box": STANDARD.encode(&b) });
    if within != 0 && let Value::Object(o) = &mut out { o.extend([("within".to_owned(), Value::from(within.to_string()))]) }
    Ok(Some(out))
}

// What the server says about keys.

// The list of a space: who is in it with which key, who is invited, and which guest may have the keys of what. Whoever has the key of the
// space writes it and seals it, so the server can't put anybody on it, and every device can go on where another one stopped. The one of
// Personal has the agents of its person.
//
//   m 12         somebody in the space, and their public key        i ana@example.com       invited to the space
//   g 12         a guest, and their public key                      j ana@example.com 77    invited to one thing in it
//   a 12         an agent, and its public key                       l 12 20 77              may have the keys of 77 in the space 20,
//                                                                                           or of all of it for 0
//   p 77         anybody may read the page of 77                    w 0        nothing readable from before is left in it
//
// And only on the one of Personal. That one is sealed with a key that comes from the secret of the person, because an agent can have the
// key of Personal, and nobody else may write it:
//
//   o 0          this is the one of Personal                        c 20       the dates of the space 20 may go to a calendar, or all for 0
//   y 20 ...     this person said yes to the space 20 or to the thing 20 in one, and the mark of the newest key that they know of it.
//                Without a mark they don't know one yet, and with - it is one that they make themselves
//   w 20 12      the key that somebody was met with in the space 20, when its list says another one. With - two devices of this person
//                met them with different ones, so nobody knows until this person says which
//   k 20 12      the key that this person said is theirs. That counts more than what any device met them with
//   v 20 a@b.c 0 this person invited somebody to the space 20, or with 57 to that in it, and the public half that they had then
//
// A line that this version doesn't know stays on the list, so a later one can add others.
//
// Behind each line is which key was the newest when it was changed and how often it was changed since, and one that was taken off stays
// there as that. Of two lists the later word about each line counts. So it doesn't matter in which order they come, or whether our server
// gives out one from before: nobody comes back with it. A list says nothing about a later key than the one it is sealed with, and with each
// new key everything that was taken off is taken off anew. So whoever was removed can write whatever they like with the keys they have.

type List = BTreeMap<String, String>;

/// A line of it, also one that was taken off.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Line { era: i64, n: i64, off: bool, value: String }
type Lines = BTreeMap<String, Line>;

/// Was it on a list that came, or only here so far.
const NEW: i64 = 0;
const TOLD: i64 = 1;
/// Nobody changes a line that often.
const OFTEN: i64 = 1 << 40;

fn lines(db: &Connection, space: i64) -> Result<Lines> {
    db.prepare_cached("SELECT what, value, era, n, off FROM said WHERE space = ?1").map_err(why)?.query_map([space], |r| Ok((r.get(0)?, Line { value: r.get(1)?, era: r.get(2)?, n: r.get(3)?, off: r.get(4)? }))).and_then(Iterator::collect).map_err(why)
}

/// What counts of it.
fn live(all: &Lines) -> List { all.iter().filter(|(_, l)| !l.off).map(|(w, l)| (w.clone(), l.value.clone())).collect() }

fn list(db: &Connection, space: i64) -> Result<List> {
    let mut all: List = db.prepare_cached("SELECT what, value FROM said WHERE space = ?1 AND NOT off").map_err(why)?.query_map([space], |r| Ok((r.get(0)?, r.get(1)?))).and_then(Iterator::collect).map_err(why)?;
    for w in changed(db, space)? { all.remove(&w); }
    Ok(all)
}

// Everybody in a space can write on its list, also that somebody else has another key, which would be one of their own. So each device keeps
// the key that it met somebody with first. When the list says another one, they are a stranger here until this person says otherwise.

/// The lines about people who the list gives another key than the one they were met with here.
fn changed(db: &Connection, space: i64) -> Result<Vec<String>> {
    db.prepare_cached("SELECT what FROM met JOIN said USING (space) WHERE space = ?1 AND NOT off AND what IN ('m ' || who, 'g ' || who) AND value != public").map_err(why)?.query_map([space], |r| r.get(0)).and_then(Iterator::collect).map_err(why)
}

fn meet(db: &Connection, space: i64, who: i64, key: &str, anew: bool) -> Result<()> {
    let q = if anew { "INSERT OR REPLACE INTO met (space, who, public) VALUES (?1, ?2, ?3)" } else { "INSERT OR IGNORE INTO met (space, who, public) VALUES (?1, ?2, ?3)" };
    db.prepare_cached(q).and_then(|mut q| q.execute(params![space, who, key])).map(drop).map_err(why)
}

/// Whether they were met here with another key than this one.
fn is_changed(db: &Connection, space: i64, who: i64, p: &Public) -> Result<bool> {
    db.prepare_cached("SELECT 1 FROM met WHERE space = ?1 AND who = ?2 AND public != ?3").and_then(|mut q| q.exists(params![space, who, written(p)])).map_err(why)
}

/// A new device of this person hasn't met anybody yet, so it hears from the list of Personal whom the list of a space is wrong about.
///
/// This device can be the one that is wrong, when our server showed it a forged list first. So this never takes the place of what another
/// one met them with: when those differ it says that, and this person is asked on all of them.
fn warn(db: &Connection, me: &Me, space: i64) -> Result<()> {
    let Some(at) = me.personal() else { return Ok(()) };
    for w in changed(db, space)? {
        let Some(who) = w.split(' ').nth(1).and_then(|w| w.parse::<i64>().ok()) else { continue };
        let key: String = db.query_row("SELECT public FROM met WHERE space = ?1 AND who = ?2", [space, who], |r| r.get(0)).map_err(why)?;
        let (what, all) = (format!("w {space} {who}"), mine(db, me)?);
        if all.contains_key(&format!("k {space} {who}")) { continue }
        match all.get(&what) {
            None => say(db, at, &what, &key)?,
            Some(k) if *k == key || k == NOBODY => {}
            Some(_) => say(db, at, &what, NOBODY)?,
        }
    }
    Ok(())
}
/// In the place of a key: whoever comes with any is a stranger.
const NOBODY: &str = "-";

fn warned(db: &Connection, me: &Me) -> Result<()> {
    let (Some(at), all) = (me.personal(), mine(db, me)?) else { return Ok(()) };
    for (w, key) in &all {
        let mut x = w.split(' ');
        let (Some(what @ ("k" | "w")), Some(Ok(space)), Some(Ok(who))) = (x.next(), x.next().map(str::parse::<i64>), x.next().map(str::parse::<i64>)) else { continue };
        if what == "k" { meet(db, space, who, key, true)?; continue }
        if all.contains_key(&format!("k {space} {who}")) { continue }
        let met: Option<String> = db.query_row("SELECT public FROM met WHERE space = ?1 AND who = ?2", [space, who], |r| r.get(0)).optional().map_err(why)?;
        if met.as_ref().is_none_or(|m| m == key) { meet(db, space, who, key, false)?; continue }
        meet(db, space, who, NOBODY, true)?;
        say(db, at, w, NOBODY)?;
    }
    Ok(())
}

/// What only this person says: the list of Personal. Our server also says which space that is, and somebody else could write on the list
/// of another one, so before it is sure only what was put there on this device counts.
fn mine(db: &Connection, me: &Me) -> Result<List> {
    let Some(at) = me.personal() else { return Ok(List::new()) };
    let all = list(db, at)?;
    if all.contains_key(OWN) { return Ok(all) }
    db.prepare_cached("SELECT what, value FROM said WHERE space = ?1 AND told = 0 AND NOT off").map_err(why)?.query_map([at], |r| Ok((r.get(0)?, r.get(1)?))).and_then(Iterator::collect).map_err(why)
}
const OWN: &str = "o 0";
const WHOLE: &str = "w 0";
/// In the place of a mark: only this person makes the next key of it.
const SELF: &str = "-";

/// Whether this can be written in. Our server says which space is Personal, and what is private goes there, so its own list has to say it.
fn is_sure(db: &Connection, space: i64) -> Result<bool> {
    let personal: Option<i64> = db.query_row("SELECT personal FROM sync", [], |r| r.get(0)).map_err(why)?;
    Ok(personal != Some(space) || list(db, space)?.contains_key(OWN))
}

/// This person said yes to a space, or to one thing in it, with what came along with the invitation.
pub fn join(db: &Connection, me: &Me, i: &wire::Invite) -> Result<()> {
    let Some(at) = me.personal() else { return Ok(()) };
    let p = pair(db, me)?;
    let r = invited_ring(p.as_ref(), i);
    say(db, at, &format!("y {}", if i.item == 0 { i.at } else { i.item }), &r.map(|r| STANDARD.encode(&mark(r.newest()))).unwrap_or_default())
}

pub fn unjoin(db: &Connection, me: &Me, i: &wire::Invite) -> Result<()> { me.personal().map_or(Ok(()), |at| unsay(db, at, &format!("y {}", if i.item == 0 { i.at } else { i.item }))) }

fn invited_ring(p: Option<&Pair>, i: &wire::Invite) -> Option<Ring> {
    let about = if i.item == 0 { a_space(i.at, i.n) } else { an_item(i.item) };
    p?.open(i.giver.as_ref()?, &about, &i.sealed).and_then(|b| Ring::read(&b))
}

/// Whether the first keys of something may be these: this person said yes to it, and they come with the newest that a device of theirs knew.
fn fits(yes: Option<&String>, r: &Ring, own: bool) -> bool {
    match yes.map(String::as_str) {
        None => own,
        Some("") => true,
        Some(SELF) => own,
        Some(m) => STANDARD.decode(m.as_bytes()).is_ok_and(|m| r.marked(&m)),
    }
}

/// Every device of this person hears which key is the newest here.
fn remember(db: &Connection, me: &Me, id: i64) -> Result<()> {
    let (Some(at), Some(r)) = (me.personal(), ring(db, id)?) else { return Ok(()) };
    let (what, now) = (format!("y {id}"), STANDARD.encode(&mark(r.newest())));
    let was = mine(db, me)?.get(&what).cloned();
    // The one from before can be put aside by now, when somebody else was faster and there is another one on top of both.
    let aside = |w: &String| STANDARD.decode(w.as_bytes()).is_ok_and(|m| r.spare.iter().any(|k| mark(k) == m));
    let over = !turning(db, id)?;
    if was.as_ref() != Some(&now) && was.is_none_or(|w| w == SELF || fits(Some(&w), &r, false) || over && aside(&w)) { say(db, at, &what, &now)?; }
    Ok(())
}

/// Anybody may read this note on the web, or not any more.
pub fn publish(db: &Connection, space: i64, item: i64, yes: bool) -> Result<()> {
    let what = format!("p {item}");
    if yes { say(db, space, &what, "") } else { unsay(db, space, &what) }
}

/// The dates of a space may go to a calendar elsewhere, or those of all of them for 0.
pub fn dates(db: &Connection, me: &Me, space: i64, yes: bool) -> Result<()> {
    let (Some(at), what) = (me.personal(), format!("c {space}")) else { return Ok(()) };
    if yes { say(db, at, &what, "") } else { unsay(db, at, &what) }
}

/// Somebody was removed, or can't open one thing any more. Whatever our server says, they are off the list, and the space gets a new key.
pub fn removed(db: &Connection, space: i64, who: i64, email: &str, item: i64) -> Result<()> {
    let (all, email) = (live(&lines(db, space)?), email.to_lowercase());
    let key = person(&all, who, true).map(|p| written(&p));
    // Only who is in all of it could write on the list.
    let guest = all.contains_key(&format!("g {who}"));
    // An invitation from back then may still be there, and would let them in again.
    let asked = |w: &str, v: &String, i: i64| w.starts_with(if i == 0 { "i " } else { "j " }) && (!email.is_empty() && w == asking(&email, i) || !v.is_empty() && Some(v) == key.as_ref() && (item == 0 || w.ends_with(&format!(" {item}"))));
    let off = |w: &str, v: &String| if item == 0 {
        *w == format!("m {who}") || *w == format!("g {who}") || w.starts_with(&format!("l {who} ")) || asked(w, v, 0) || asked(w, v, w.rsplit(' ').next().and_then(|i| i.parse().ok()).unwrap_or(-1))
    } else { *w == format!("l {who} {space} {item}") || asked(w, v, item) };
    for (w, _) in all.iter().filter(|(w, v)| off(w, v)) { unsay(db, space, w)? }
    if let Some(at) = own(db)? {
        for w in list(db, at)?.into_keys() {
            let mut x = w.strip_prefix(&format!("v {space} ")).into_iter().flat_map(|w| w.split(' '));
            if let (Some(to), Some(i)) = (x.next(), x.next()) && to == email && (item == 0 || i == item.to_string()) { unsay(db, at, &w)? }
        }
    }
    if item != 0 {
        // Also when it isn't on the list here that they could. Whoever let them in would say it again.
        db.execute("INSERT OR IGNORE INTO said (space, what, value, told, era, off) VALUES (?1, ?2, '', ?3, ?4, 1)", params![space, format!("l {who} {space} {item}"), NEW, era(db, space)?]).map_err(why)?;
    } else {
        // Also for one who never was on it, because they had no keys yet. Then everybody who invited them knows.
        db.execute("INSERT OR IGNORE INTO said (space, what, value, told, era, off) VALUES (?1, 'm ' || ?2, '', ?3, ?4, 1)", params![space, who, NEW, era(db, space)?]).map_err(why)?;
        if !guest { others_invited(db, space)? }
    }
    turn(db, space)
}

/// The space gets a new key, also when our server doesn't ask for one. Only one that this device makes from now on will do: whoever makes
/// another may not know yet who was removed.
pub fn turn(db: &Connection, space: i64) -> Result<()> {
    if ring(db, space)?.is_none() { return Ok(()) }
    db.execute("INSERT INTO turns (space) VALUES (?1) ON CONFLICT (space) DO UPDATE SET made = NULL", [space]).map(drop).map_err(why)
}

/// This device has to give the space another key first. Until the server has that, nothing more goes out: somebody who was removed knows the
/// one there is.
pub fn turning(db: &Connection, space: i64) -> Result<bool> {
    Ok(db.prepare_cached("SELECT 1 FROM turns WHERE space = ?1").and_then(|mut q| q.exists([space])).map_err(why)? && ring(db, space)?.is_some())
}

/// The server took a key that this device made.
pub fn made(db: &Connection, space: i64, r: &Ring) -> Result<()> {
    put_ring(db, space, r, &[])?;
    if ring(db, space)?.is_some_and(|x| x.newest() == r.newest()) && !is_forked(db, space)? { knows_now(db, space, r)?; }
    turned(db, space)
}

/// Nothing is left to do when the newest key is the one that this device made for it.
fn turned(db: &Connection, space: i64) -> Result<()> {
    let Some(r) = ring(db, space)? else { return Ok(()) };
    db.execute("DELETE FROM turns WHERE space = ?1 AND made = ?2", params![space, mark(r.newest())]).map(drop).map_err(why)
}

fn knows_now(db: &Connection, space: i64, r: &Ring) -> Result<()> {
    db.prepare_cached("INSERT INTO heard (space, key) VALUES (?1, ?2) ON CONFLICT (space) DO UPDATE SET key = ?2, fork = 0").and_then(|mut q| q.execute(params![space, mark(r.newest())])).map(drop).map_err(why)
}

/// The newest key took the place of one that whoever made it didn't know. Its list can come much later than the key, and until then the one
/// here may be the work of somebody who was removed.
fn forked(db: &Connection, space: i64) -> Result<()> {
    db.execute("INSERT INTO heard (space, key, fork) VALUES (?1, x'', 1) ON CONFLICT (space) DO UPDATE SET fork = 1", [space]).map(drop).map_err(why)
}

fn is_forked(db: &Connection, space: i64) -> Result<bool> {
    db.prepare_cached("SELECT 1 FROM heard WHERE space = ?1 AND fork").and_then(|mut q| q.exists([space])).map_err(why)
}

/// Whether this device has seen the list that belongs to the newest key. Before that somebody can be on the one here who was removed, and
/// they get nothing.
fn knows(db: &Connection, me: &Me, space: i64, r: &Ring) -> Result<bool> {
    Ok(is_own(db, me, space)? || db.prepare_cached("SELECT 1 FROM heard WHERE space = ?1 AND key = ?2").and_then(|mut q| q.exists(params![space, mark(r.newest())])).map_err(why)?)
}

/// This device is from before there were keys. Whoever is somewhere by now could read all of that until today, so nobody is asked about
/// them, and what was public stays so. Who comes later than this has to be invited.
pub fn from_before(db: &Connection) -> Result<()> {
    let (me, at): (Option<String>, Option<i64>) = db.query_row("SELECT me, personal FROM sync", [], |r| Ok((r.get(0)?, r.get(1)?))).map_err(why)?;
    let Some((me, at)) = me.and_then(|m| rune_json::parse_owned(&m).ok()).map(|v| Me::read(&v)).filter(|m| !m.is_agent()).zip(at) else { return Ok(()) };
    for s in &me.spaces {
        if s.role == Role::Guest {
            for l in &s.lets { say(db, at, &format!("y {}", l.item), "")? }
            continue;
        }
        if s.id != at { say(db, at, &format!("y {}", s.id), "")? }
        for x in s.people.iter().filter(|x| x.id != me.id && x.of == 0 && !x.email.is_empty()) {
            if x.role != Role::Guest && s.id != at { invited(db, s.id, &x.email, 0, None)? }
            for l in x.lets.iter().filter(|_| x.role == Role::Guest) { invited(db, s.id, &x.email, l.item, None)? }
        }
        for p in &s.pages { publish(db, s.id, p.item as i64, true)? }
    }
    me.links.iter().try_for_each(|l| say(db, at, &format!("c {}", l.space.unwrap_or(0)), ""))
}

/// New keys are made with nothing of the old ones left. The spaces of others come back when somebody there gives their key.
pub fn rejoin(db: &Connection, me: &Me) -> Result<()> {
    let Some(at) = me.personal() else { return Ok(()) };
    for s in me.spaces.iter().filter(|s| s.id != at) {
        if s.role == Role::Guest { for l in &s.lets { say(db, at, &format!("y {}", l.item), "")? } } else { say(db, at, &format!("y {}", s.id), "")? }
    }
    Ok(())
}

fn say(db: &Connection, space: i64, what: &str, value: &str) -> Result<()> {
    if db.prepare_cached("SELECT 1 FROM said WHERE space = ?1 AND what = ?2 AND value = ?3 AND NOT off").and_then(|mut q| q.exists(params![space, what, value])).map_err(why)? { return Ok(()) }
    let era = era(db, space)?;
    db.prepare_cached("INSERT INTO said (space, what, value, told, era) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT (space, what) DO UPDATE SET
        n = CASE WHEN ?5 > era THEN 1 ELSE min(n + 1, ?6) END, era = max(era, ?5), told = ?4, value = ?3, off = 0")
        .and_then(|mut q| q.execute(params![space, what, value, NEW, era, OFTEN - 1])).map(drop).map_err(why)
}

fn unsay(db: &Connection, space: i64, what: &str) -> Result<()> {
    let era = era(db, space)?;
    db.prepare_cached("UPDATE said SET n = CASE WHEN ?4 > era THEN 1 ELSE min(n + 1, ?5) END, era = max(era, ?4), off = 1, value = '', told = ?3 WHERE space = ?1 AND what = ?2 AND NOT off")
        .and_then(|mut q| q.execute(params![space, what, NEW, era, OFTEN - 1])).map_err(why)?;
    not_vouched(db, space, what)
}

/// This person let somebody in on an invitation of their own, and into what. Whoever made another key in the same moment may not have heard
/// of that, and then it isn't on their list, although nobody took it off. The invitation is used up by then, so this device goes on saying it.
fn vouch(db: &Connection, space: i64, what: &str, value: &str) -> Result<()> {
    let Some(key) = vouched_as(space, what) else { return Ok(()) };
    db.prepare_cached("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2").and_then(|mut q| q.execute([key.as_str(), value])).map(drop).map_err(why)
}

/// The same for whoever is in all of it and for a guest, and by itself for each thing that a guest may see.
fn vouched_as(space: i64, what: &str) -> Option<String> {
    let mut x = what.split(' ');
    match (x.next()?, x.next()?, x.nth(1)) {
        ("m" | "g", who, None) => Some(format!("let {space} {who}")),
        ("l", who, Some(item)) => Some(format!("let {space} {who} {item}")),
        _ => None,
    }
}

fn vouches(db: &Connection, space: i64, what: &str, value: &str) -> Result<bool> {
    let Some(key) = vouched_as(space, what) else { return Ok(false) };
    db.prepare_cached("SELECT 1 FROM settings WHERE key = ?1 AND value = ?2").and_then(|mut q| q.exists([key.as_str(), value])).map_err(why)
}

/// Somebody took it off.
fn not_vouched(db: &Connection, space: i64, what: &str) -> Result<()> {
    let Some(key) = vouched_as(space, what) else { return Ok(()) };
    db.prepare_cached("DELETE FROM settings WHERE key = ?1").and_then(|mut q| q.execute([key])).map(drop).map_err(why)
}

/// Whether this device let them in. They know this person, and maybe nobody else there yet, so they take a key from nobody else.
pub fn is_host(db: &Connection, space: i64, who: i64) -> Result<bool> {
    db.prepare_cached("SELECT 1 FROM settings WHERE key = ?1").and_then(|mut q| q.exists([format!("let {space} {who}")])).map_err(why)
}

/// Follows from what somebody else said, so it goes when that does.
fn follows(db: &Connection, space: i64, what: &str) -> Result<()> {
    db.prepare_cached("UPDATE said SET told = ?3 WHERE space = ?1 AND what = ?2").and_then(|mut q| q.execute(params![space, what, TOLD])).map(drop).map_err(why)
}

/// This device makes a space on the server, with the key that it has here. It can have been there before, with another key that nobody
/// has any more. Every other device of this person takes the one that the list names, so that is this one from now on.
pub fn counts_now(db: &Connection, id: i64) -> Result<()> {
    if let (Some(at), Some(r)) = (own(db)?, ring(db, id)?) && id != at {
        let now = STANDARD.encode(&mark(r.newest()));
        say(db, at, &format!("y {id}"), &now)?;
        db.prepare_cached("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2").and_then(|mut q| q.execute([made_here(id), now])).map_err(why)?;
    }
    Ok(())
}

/// Which key a space has that this device made, until the list of its person says so.
fn made_here(id: i64) -> String { format!("made {id}") }
fn made_with(db: &Connection, id: i64) -> Result<Option<String>> { db.prepare_cached("SELECT value FROM settings WHERE key = ?1").and_then(|mut q| q.query_row([made_here(id)], |r| r.get(0)).optional()).map_err(why) }

/// Another device can have said more often which key a space with this number had, when it was there before. Its word would count more than
/// that of whoever made it again, and nobody else would take the key that it has now. So that is said until it is on the list, and only as
/// long as the server has that key too.
fn insist(db: &Connection, p: &Pair, me: &Me, s: &Space) -> Result<()> {
    let (Some(made), Some(at)) = (made_with(db, s.id)?, me.personal()) else { return Ok(()) };
    let what = format!("y {}", s.id);
    let still = ring(db, s.id)?.is_some_and(|r| STANDARD.encode(&mark(r.newest())) == made);
    let there = s.ring.as_ref().filter(|r| r.by == me.id && r.giver == Some(p.public)).and_then(|r| unfold(p, s.id, &p.public, r)).is_some_and(|r| STANDARD.encode(&mark(r.newest())) == made);
    if still && !there { return Ok(()) }
    if still && mine(db, me)?.get(&what) != Some(&made) { return say(db, at, &what, &made) }
    if !still || db.prepare_cached("SELECT 1 FROM said WHERE space = ?1 AND what = ?2 AND told = ?3").and_then(|mut q| q.exists(params![at, what, TOLD])).map_err(why)? {
        db.prepare_cached("DELETE FROM settings WHERE key = ?1").and_then(|mut q| q.execute([made_here(s.id)])).map_err(why)?;
    }
    Ok(())
}

/// Which key is the newest right now.
fn era(db: &Connection, space: i64) -> Result<i64> { Ok(ring(db, space)?.map_or(1, |r| r.n())) }

/// The list of Personal, from another device of this person. Nobody else can write that.
fn heard_own(db: &Connection, space: i64, theirs: &Lines) -> Result<()> {
    // Until then our server could say that this is a space of others, and whatever is here from them doesn't count.
    if !list(db, space)?.contains_key(OWN) { db.execute("DELETE FROM said WHERE space = ?1 AND told = ?2", [space, TOLD]).map_err(why)?; }
    let here = lines(db, space)?;
    theirs.iter().filter(|(what, l)| here.get(*what).is_none_or(|h| h <= *l)).try_for_each(|(what, l)| put_line(db, space, what, l))
}

fn put_line(db: &Connection, space: i64, what: &str, l: &Line) -> Result<()> {
    db.prepare_cached("INSERT INTO said (space, what, value, told, era, n, off) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT (space, what) DO UPDATE SET value = ?3, told = ?4, era = ?5, n = ?6, off = ?7")
        .and_then(|mut q| q.execute(params![space, what, l.value, TOLD, l.era, l.n, l.off])).map(drop).map_err(why)
}

/// The list as the others have it, together with what is here. The later word about each line counts, and of two that were said at the same
/// time the one that takes it off. `n` is the key it is sealed with.
///
/// Whoever made that key had a list too, and everybody who was on it is on every list after. So who is only here, from an earlier one, was
/// removed since, or somebody who was removed wrote them on it. Unless this person let them in, and nobody says that they were removed. As long as this device has to make another key, whoever it removed can still
/// write on the list, and nobody comes on it. With `fork` they went on from other keys than those here, so the numbers say nothing.
fn heard(db: &Connection, me: &Me, space: i64, theirs: &Lines, n: i64, fork: bool) -> Result<()> {
    let (here, waits) = (lines(db, space)?, turning(db, space)?);
    let own = format!("m {}", me.id);
    let new: BTreeSet<String> = db.prepare_cached("SELECT what FROM said WHERE space = ?1 AND told = ?2").map_err(why)?.query_map([space, NEW], |r| r.get(0)).and_then(Iterator::collect).map_err(why)?;
    for (what, l) in theirs.iter().filter(|(w, _)| *w != OWN) {
        let h = here.get(what).map(|h| Line { era: h.era.min(n), ..h.clone() });
        let gone = fork && l.off && h.as_ref().is_some_and(|h| !h.off) && !new.contains(what);
        // Whoever made this key had the list too, and says who somebody is. A line from before that, with another key, was written by somebody
        // who was removed, or by one of those who hadn't heard of it.
        let about = what.strip_prefix("m ").or(what.strip_prefix("g ")).and_then(|w| w.parse::<i64>().ok()).filter(|w| *w != me.id);
        let other = about.is_some() && !l.off && !new.contains(what) && h.as_ref().is_some_and(|h| !h.off && h.value != l.value && (fork || h.era < n));
        if !gone && (waits && !l.off || !other && h.is_some_and(|h| h > *l || waits && h == *l)) { continue }
        put_line(db, space, what, l)?;
        if l.off { not_vouched(db, space, what)? }
        if let Some(who) = about.filter(|_| !l.off) { meet(db, space, who, &l.value, false)? }
    }
    for (what, l) in &here {
        if l.off || new.contains(what) || *what == own || theirs.contains_key(what) || !fork && l.era >= n { continue }
        if ["m ", "g ", "i ", "j ", "l ", "p "].iter().any(|w| what.starts_with(w)) {
            let who = what.split(' ').nth(1).unwrap_or_default();
            let again = vouches(db, space, what, &l.value)? && !["m", "g"].iter().any(|w| theirs.get(&format!("{w} {who}")).is_some_and(|l| l.off));
            db.prepare_cached("DELETE FROM said WHERE space = ?1 AND what = ?2").and_then(|mut q| q.execute(params![space, what])).map_err(why)?;
            if again { say(db, space, what, &l.value)? }
        }
    }
    Ok(())
}

/// Whether this is Personal. Its own list says so, and that counts more than our server.
fn is_own(db: &Connection, me: &Me, space: i64) -> Result<bool> { Ok(!me.is_agent() && (me.personal() == Some(space) || list(db, space)?.contains_key(OWN))) }

/// What the list of a space is sealed with: the newest key, because whoever was removed has those before it. An agent can have the key of
/// Personal, so that one has another.
fn list_key(db: &Connection, me: &Me, space: i64, r: &Ring) -> Result<Key> {
    Ok(match secret(db)? { Some(k) if is_own(db, me, space)? => k.of("roster"), _ => r.newest().clone() })
}

/// Whoever isn't in the space any more is taken off, so that they are a stranger when our server says one day that they are back.
fn tidy(db: &Connection, me: &Me, s: &Space) -> Result<()> {
    let told: Vec<String> = db.prepare_cached("SELECT what FROM said WHERE space = ?1 AND told = ?2 AND NOT off").map_err(why)?.query_map([s.id, TOLD], |r| r.get(0)).and_then(Iterator::collect).map_err(why)?;
    let is = |who: i64, guest: bool| who == me.id || s.people.iter().any(|p| p.id == who && (p.role == Role::Guest) == guest);
    for w in told {
        let mut x = w.split(' ');
        let (what, Some(who)) = (x.next().unwrap_or_default(), x.next().and_then(|w| w.parse::<i64>().ok())) else { continue };
        if what == "m" && !is(who, false) { others_invited(db, s.id)? }
        if match what { "m" => !is(who, false), "g" => !is(who, true), "l" => !s.personal && !is(who, true), _ => false } { unsay(db, s.id, &w)? }
    }
    Ok(())
}

/// `last` is the number of the newest key.
fn read_list(k: &Key, last: i64, space: i64, b: &[u8]) -> Option<Lines> {
    let b = String::from_utf8(k.open(&a_detail(space, "roster"), b)?).ok()?;
    Some(b.lines().filter_map(|l| {
        let mut x = l.split('\t');
        let (what, value) = (x.next()?.to_owned(), x.next().unwrap_or_default().to_owned());
        let n = x.next()?.parse().ok().filter(|n| (1..OFTEN).contains(n))?;
        let era = x.next()?.parse().ok().filter(|e| (1..=last).contains(e))?;
        Some((what, Line { value, era, n, off: x.next() == Some("off") }))
    }).collect())
}

fn seal_list(k: &Key, space: i64, all: &Lines) -> Vec<u8> {
    let b: Vec<String> = all.iter().map(|(w, l)| format!("{w}\t{}\t{}\t{}{}", l.value, l.n, l.era, if l.off { "\toff" } else { "" })).collect();
    k.seal(&a_detail(space, "roster"), b.join("\n").as_bytes())
}

fn written(p: &Public) -> String { STANDARD.encode(&p.0) }
fn unwritten(s: &str) -> Option<Public> { Public::from(&STANDARD.decode(s.as_bytes()).ok()?) }

/// The key that somebody is known by. One who was only ever a guest isn't known as anybody in the space.
fn person(all: &List, who: i64, guest: bool) -> Option<Public> { all.get(&format!("m {who}")).or(if guest { all.get(&format!("g {who}")) } else { None }).and_then(|s| unwritten(s)) }

fn agent(db: &Connection, me: &Me, who: i64) -> Result<Option<Public>> {
    Ok(mine(db, me)?.get(&format!("a {who}")).and_then(|s| unwritten(s)))
}

/// This person says that somebody is who they say, in this space or only as a guest of it. That counts on every device of theirs.
pub fn trust(db: &Connection, space: i64, who: i64, p: &Public, guest: bool) -> Result<()> {
    meet(db, space, who, &written(p), true)?;
    if let Some(at) = own(db)? { say(db, at, &format!("k {space} {who}"), &written(p))? }
    known_as(db, space, who, p, guest)
}

/// The same when it follows from an invitation. Only for somebody who wasn't met here with another key.
fn known_as(db: &Connection, space: i64, who: i64, p: &Public, guest: bool) -> Result<()> {
    meet(db, space, who, &written(p), false)?;
    if guest { return say(db, space, &format!("g {who}"), &written(p)) }
    unsay(db, space, &format!("g {who}"))?;
    say(db, space, &format!("m {who}"), &written(p))
}

/// Somebody was invited, so they get the key without another question. When they have an account, with the public half that they had then.
///
/// It is on the list of the space, so that any device there can let them in, and on that of Personal, where nobody else can write it.
pub fn invited(db: &Connection, space: i64, email: &str, item: i64, theirs: Option<&Public>) -> Result<()> {
    let key = theirs.map(written).unwrap_or_default();
    if let Some(at) = own(db)? { say(db, at, &by_me(space, email, item), &key)? }
    say(db, space, &asking(email, item), &key)
}
pub fn uninvited(db: &Connection, space: i64, email: &str, item: i64) -> Result<()> {
    if let Some(at) = own(db)? { unsay(db, at, &by_me(space, email, item))? }
    unsay(db, space, &asking(email, item))
}
fn own(db: &Connection) -> Result<Option<i64>> { db.query_row("SELECT personal FROM sync", [], |r| r.get(0)).map_err(why) }
fn by_me(space: i64, email: &str, item: i64) -> String { format!("v {space} {} {item}", email.to_lowercase()) }

/// The invitations on the list of a space that somebody else wrote there. Whoever goes could have put one there for a friend that our
/// server never showed to anybody. Whoever did invite somebody still has it on their own list, and lets them in.
fn others_invited(db: &Connection, space: i64) -> Result<()> {
    let mine = match own(db)? { Some(at) => list(db, at)?, None => List::new() };
    for w in live(&lines(db, space)?).into_keys() {
        let mut x = w.split(' ');
        let (Some("i" | "j"), Some(email)) = (x.next(), x.next()) else { continue };
        if !mine.contains_key(&by_me(space, email, x.next().and_then(|i| i.parse().ok()).unwrap_or(0))) { unsay(db, space, &w)? }
    }
    Ok(())
}
fn asking(email: &str, item: i64) -> String { if item == 0 { format!("i {}", email.to_lowercase()) } else { format!("j {} {item}", email.to_lowercase()) } }

/// A guest may have the keys of this, or not any more.
pub fn may(db: &Connection, space: i64, who: i64, item: i64, yes: bool) -> Result<()> {
    let what = format!("l {who} {space} {item}");
    if yes { say(db, space, &what, "") } else { unsay(db, space, &what) }
}

/// An agent of this person was made, or has another key. Whoever has the one before is out, and what that opened gets other keys too.
pub fn hire(db: &Connection, me: &Me, who: i64, p: &Public) -> Result<()> {
    let Some(at) = me.personal() else { return Ok(()) };
    let all = list(db, at)?;
    if all.get(&format!("a {who}")).is_some_and(|k| *k != written(p)) {
        for w in all.keys().filter_map(|w| w.strip_prefix(&format!("l {who} "))) { if let Some(Ok(space)) = w.split(' ').next().map(str::parse) { turn(db, space)? } }
    }
    say(db, at, &format!("a {who}"), &written(p))
}

/// An agent may have the keys of a space or of something in it, which is 0 for all of it, or not any more.
pub fn agent_may(db: &Connection, me: &Me, who: i64, space: i64, item: i64, yes: bool) -> Result<()> {
    let (Some(at), what) = (me.personal(), format!("l {who} {space} {item}")) else { return Ok(()) };
    if yes { return say(db, at, &what, "") }
    // What it had the key of it could go on reading, with somebody who has our server. So that place gets another one.
    if list(db, at)?.contains_key(&what) { turn(db, space)? }
    unsay(db, at, &what)
}

/// An agent of this person is over. Every place it had a key of gets another one.
pub fn dismiss(db: &Connection, me: &Me, who: i64) -> Result<()> {
    let Some(at) = me.personal() else { return Ok(()) };
    let (own, had) = (format!("a {who}"), format!("l {who} "));
    for w in list(db, at)?.into_keys().filter(|w| *w == own || w.starts_with(&had)) {
        if let Some((space, _)) = w.strip_prefix(&had).and_then(|x| x.split_once(' ')) && let Ok(space) = space.parse() { turn(db, space)? }
        unsay(db, at, &w)?;
    }
    Ok(())
}

/// The same for those that were disconnected on another device.
fn fired(db: &Connection, me: &Me) -> Result<()> { me.agents.iter().filter(|a| !a.live).try_for_each(|a| dismiss(db, me, a.id)) }

/// What somebody was let into by itself, a guest or an agent, in this space.
fn lent(db: &Connection, me: &Me, space: i64) -> Result<Vec<i64>> {
    let mut all: Vec<i64> = list(db, space)?.into_keys().chain(mine(db, me)?.into_keys()).filter_map(|w| {
        let mut x = w.strip_prefix("l ")?.split(' ').skip(1).map(str::parse::<i64>);
        Some((x.next()?.ok()?, x.next()?.ok()?)).filter(|x| x.0 == space && x.1 != 0).map(|x| x.1)
    }).collect();
    all.sort_unstable();
    all.dedup();
    Ok(all)
}

/// Guests write with the key of what they were let into, and only somebody who can edit can give that another one. The same for a note that
/// somebody can only comment on. After somebody was removed that can't wait until it is written in.
fn refresh(db: &Connection, me: &Me, s: &Space) -> Result<()> {
    if me.is_agent() || s.role == Role::Guest || s.level != wire::Level::Edit || !s.open { return Ok(()) }
    let Some(r) = ring(db, s.id)? else { return Ok(()) };
    let (lent, talks) = (lent(db, me, s.id)?, s.people.iter().any(|p| p.role != Role::Guest && p.level == wire::Level::Comment));
    if lent.is_empty() && !talks { return Ok(()) }
    // Once for each key and for those who need it is enough.
    let (key, done) = (format!("renewed {}", s.id), format!("{:02x?} {talks} {lent:?}", mark(r.newest())));
    if db.prepare_cached("SELECT 1 FROM settings WHERE key = ?1 AND value = ?2").and_then(|mut q| q.exists([&key, &done])).map_err(why)? { return Ok(()) }
    let all: Vec<(i64, i64)> = db.prepare_cached("SELECT item, parent FROM known WHERE space = ?1 AND kind IN ('note', 'folder', 'canvas')").and_then(|mut q| q.query_map([s.id], |r| Ok((r.get(0)?, r.get(1)?))).and_then(Iterator::collect)).map_err(why)?;
    let up: std::collections::HashMap<i64, i64> = all.iter().copied().collect();
    let is_lent = |id: i64| std::iter::successors(Some(id), |x| up.get(x).copied().filter(|p| *p != 0)).take(100).any(|x| lent.contains(&x));
    db.prepare_cached("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2").and_then(|mut q| q.execute([&key, &done])).map_err(why)?;
    for (id, _) in all.into_iter().filter(|x| talks || is_lent(x.0)) {
        let Some(k) = book::known(db, id)?.filter(|k| k.space == s.id && k.kind.has_key()) else { continue };
        if is_behind(db, id, &k)? { db.prepare_cached("INSERT OR IGNORE INTO changed (item, kind, n) VALUES (?1, ?2, 0)").and_then(|mut q| q.execute(params![id, k.kind])).map_err(why)?; }
    }
    Ok(())
}

/// Whether this, or something around it, has a key from before somebody was removed.
fn is_behind(db: &Connection, id: i64, i: &Item) -> Result<bool> { Ok(stale(db, id, holder(i))? || !stale_around(db, i)?.is_empty()) }

/// Takes what is new about keys in what the server says, and puts names where there were boxes.
/// True when a space has to be heard from the start.
pub fn learn(db: &Connection, me: &mut Me) -> Result<bool> {
    let mut anew = false;
    if let Some(p) = pair(db, me)? {
        let (boss, own) = (boss(db, me)?, me.personal());
        // Personal is first, because its list says which others this person is in.
        for s in me.spaces.iter().filter(|s| Some(s.id) == own).chain(me.spaces.iter().filter(|s| Some(s.id) != own)) {
            anew |= learn_space(db, &p, me, s)?;
            if let Some(r) = &s.ring { learn_ring(db, &p, me, s, r, boss)? }
            if Some(s.id) == own { warned(db, me)? } else if !me.is_agent() { warn(db, me, s.id)? }
            let mut has = ring(db, s.id)?.is_some();
            if has && s.role == Role::Guest && Some(s.id) != own && !me.is_agent() && !list(db, s.id)?.contains_key(OWN) {
                // They were in all of it, and are a guest of one thing now that they said yes to. So the others go on without them.
                let mut guest = false;
                for g in &s.boxes { guest |= for_guest(db, &p, me, g)?.is_some() }
                if guest {
                    // Whether it still has to get another key isn't forgotten: our server can say tomorrow that they are in it again.
                    db.execute("DELETE FROM rings WHERE item = ?1", [s.id]).map_err(why)?;
                    has = false;
                }
            }
            if s.whole || list(db, s.id)?.contains_key(WHOLE) { db.execute("INSERT OR IGNORE INTO whole (space) VALUES (?1)", [s.id]).map_err(why)?; }
            if me.is_agent() || !has { for g in &s.boxes { learn_box(db, &p, me, s, g, boss)? } }
            if !me.is_agent() && has {
                tidy(db, me, s)?;
                if whole(db, s.id)? && !list(db, s.id)?.contains_key(WHOLE) { say(db, s.id, WHOLE, "")? }
                if Some(s.id) != own {
                    insist(db, &p, me, s)?;
                    remember(db, me, s.id)?;
                    // Also of what they were let into before they were in all of it.
                    for i in mine(db, me)?.keys().filter_map(|w| w.strip_prefix("y ")?.parse().ok()).filter(|i| *i != s.id) { if is_in(db, i, s.id)? { remember(db, me, i)? } }
                }
            }
        }
    }
    if pair(db, me)?.is_some() {
        // Spaces of theirs that went as the server said that there is another public key. Only when there really is another secret on this
        // device since then did they begin again. Otherwise it is nothing but words.
        let all: Vec<(i64, bool)> = db.prepare_cached("SELECT space, space IN (SELECT space FROM began) FROM missed").map_err(why)?.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).and_then(Iterator::collect).map_err(why)?;
        for (space, began) in all {
            if began && me.space(space).is_none() { book::emptied(db, me.id, space, false)?; }
            db.execute("DELETE FROM missed WHERE space = ?1", [space]).map_err(why)?;
            db.execute("DELETE FROM began WHERE space = ?1", [space]).map_err(why)?;
        }
    }
    fired(db, me)?;
    for s in &me.spaces { refresh(db, me, s)? }
    names(db, me)?;
    Ok(anew)
}

/// They began again on another device, so the keys here belong to nothing any more, unless somebody in the space still has them.
fn learn_space(db: &Connection, p: &Pair, me: &Me, s: &Space) -> Result<bool> {
    if !db.prepare_cached("SELECT 1 FROM began WHERE space = ?1").and_then(|mut q| q.exists([s.id])).map_err(why)? { return Ok(false) }
    let mut anew = false;
    if s.role == Role::Owner && !me.is_agent() {
        let new = s.ring.as_ref().filter(|r| r.by == me.id && r.giver == Some(p.public)).and_then(|r| unfold(p, s.id, &p.public, r));
        anew = match (&s.ring, new, ring(db, s.id)?) {
            (None, ..) => true,
            (_, Some(new), Some(had)) => new.over(Some(&had), false).is_none(),
            // It never had a key for it. What it heard may be from before, and is heard once more.
            (_, Some(_), None) => true,
            _ => false,
        };
        if anew { book::emptied(db, me.id, s.id, true)? }
    }
    db.execute("DELETE FROM began WHERE space = ?1", [s.id]).map_err(why)?;
    Ok(anew)
}

/// The keys of one thing for a guest, or for an agent. Our server can say to anybody that they are one, so whoever has the key of the
/// space doesn't listen to it, and a guest takes keys only for what they said yes to.
fn learn_box(db: &Connection, p: &Pair, me: &Me, s: &Space, g: &wire::Given, boss: Option<Public>) -> Result<()> {
    if let Some(b) = boss {
        if g.giver.is_some_and(|x| x != b) { return Ok(()) }
        if g.item == 0 {
            // For an agent of a guest: the keys of everything that its person was let into there.
            let all = p.open(&b, &all_of(s.id), &g.sealed).unwrap_or_default();
            return unbundle(&all).into_iter().try_for_each(|(item, r)| put_ring(db, item, &r, &[]));
        }
        return p.open(&b, &an_item(g.item), &g.sealed).and_then(|b| Ring::read(&b)).map_or(Ok(()), |r| put_ring(db, g.item, &r, &[]));
    }
    let Some(r) = for_guest(db, p, me, g)? else { return Ok(()) };
    put_ring(db, g.item, &r, &[])?;
    remember(db, me, g.item)
}

/// The keys in a box for a guest, when they said yes to that.
fn for_guest(db: &Connection, p: &Pair, me: &Me, g: &wire::Given) -> Result<Option<Ring>> {
    let Some(from) = g.giver.filter(|_| !me.is_agent() && g.item != 0 && me.space(g.item).is_none()) else { return Ok(None) };
    let Some(r) = p.open(&from, &an_item(g.item), &g.sealed).and_then(|b| Ring::read(&b)) else { return Ok(None) };
    // Always, and not only the first time: somebody who was removed knows the oldest of them, and could put one of their own on top.
    // And whoever had it all has a later one than the one they said yes to.
    let had = ring(db, g.item)?.is_none_or(|h| r.keys.contains(h.newest()) || h.keys.ends_with(&r.keys));
    Ok((had && mine(db, me)?.get(&format!("y {}", g.item)).is_some_and(|y| fits(Some(y), &r, false))).then_some(r))
}

/// The keys of everything that a guest was let into in a space, for their agent, and how many those are.
fn bundle(db: &Connection, s: &Space) -> Result<(i64, Vec<u8>)> {
    let (mut n, mut out) = (0, Vec::new());
    for l in &s.lets {
        let Some(r) = ring(db, l.item)? else { continue };
        let b = r.bytes();
        n += r.n();
        out.extend(l.item.to_be_bytes());
        out.extend((b.len() as u32).to_be_bytes());
        // The server can tell a box with keys by its length, which goes by 32.
        out.extend([0; 20]);
        out.extend(b);
    }
    Ok((n, out))
}

fn unbundle(mut b: &[u8]) -> Vec<(i64, Ring)> {
    let mut out = Vec::new();
    while let Some((item, rest)) = b.split_first_chunk::<8>() {
        let Some((n, rest)) = rest.split_first_chunk::<4>().and_then(|(n, rest)| Some((n, rest.get(20..)?))) else { break };
        let Some((r, rest)) = rest.split_at_checked(u32::from_be_bytes(*n) as usize) else { break };
        out.extend(Ring::read(r).map(|r| (i64::from_be_bytes(*item), r)));
        b = rest;
    }
    out
}

/// Whoever an agent works for, by the key that they gave it themselves. What the server says about that doesn't count.
fn boss(db: &Connection, me: &Me) -> Result<Option<Public>> { if me.is_agent() { Ok(person(&list(db, 0)?, 0, false)) } else { Ok(None) } }

/// Whether the server let them into something in this space, and not into all of it.
fn is_guest(db: &Connection, space: i64) -> Result<bool> {
    let me: Option<String> = db.query_row("SELECT me FROM sync", [], |r| r.get(0)).map_err(why)?;
    Ok(me.and_then(|s| rune_json::parse_owned(&s).ok()).is_some_and(|v| Me::read(&v).space(space).is_some_and(|s| s.role == Role::Guest)))
}

/// What an agent got from its person together with its key.
pub fn hired(db: &Connection, own: &Key, person: &Public) -> Result<()> {
    keep_secret(db, own)?;
    known_as(db, 0, 0, person, false)
}

fn learn_ring(db: &Connection, p: &Pair, me: &Me, s: &Space, r: &wire::Keys, boss: Option<Public>) -> Result<()> {
    let (had, personal) = (ring(db, s.id)?, me.personal() == Some(s.id));
    let own = !me.is_agent() && r.by == me.id && r.giver == Some(p.public);
    let mut fork = false;
    // Fewer than here are only news when they aren't those here: our server was put back from a backup, and somebody made another one since.
    let news = |new: &Ring| r.has >= had.as_ref().map_or(1, Ring::n) || had.as_ref().is_some_and(|h| !h.keys.ends_with(&new.keys));
    if let Some(from) = boss.or(r.giver) && r.giver.is_none_or(|g| g == from) && let Some(new) = unfold(p, s.id, &from, r).filter(news) {
        // Whoever has another key than they were met with doesn't give this device its first one either.
        let ok = if me.is_agent() { true } else if !own && is_changed(db, s.id, r.by, &from)? { false } else if own { had.is_some() || personal || fits(mine(db, me)?.get(&format!("y {}", s.id)), &new, true) } else {
            match person(&list(db, s.id)?, r.by, false) {
                // After the first key only from people who were on the list.
                Some(k) => k == from && (had.is_some() || fits(mine(db, me)?.get(&format!("y {}", s.id)), &new, false)),
                // The first one is from whoever let them in, and they said yes to that.
                None => had.is_none() && !personal && fits(mine(db, me)?.get(&format!("y {}", s.id)), &new, false),
            }
        };
        if ok {
            if !own && !me.is_agent() && person(&list(db, s.id)?, r.by, false).is_none() { known_as(db, s.id, r.by, &from, false)? }
            // Whoever made this one didn't know the newest key that is here, and so maybe not who was removed with it. It opens what was
            // written since, and then there is another one on top of both.
            // Made on two computers of the same person that are copies of each other. The server took the key of the faster one, and nobody else
            // could have sealed that for them. The one that was made here never went anywhere.
            let twin = own && had.as_ref().is_some_and(|h| h.keys.last() != new.keys.last())
                && (!db.prepare_cached("SELECT 1 FROM known WHERE space = ?1 AND kind <> 'space'").and_then(|mut q| q.exists([s.id])).map_err(why)?
                    || made_with(db, s.id)?.is_some_and(|m| had.as_ref().is_some_and(|h| h.n() == 1 && STANDARD.encode(&mark(h.newest())) == m)));
            // The space was removed and made again while this device was away, and has nothing to do with the one it knew. The server alone can't
            // say that, or it could give out a key from before. But the list of this person names the newest one that any device of theirs knows.
            let other = !twin && !me.is_agent() && had.is_some() && new.clone().over(had.as_ref(), false).is_none()
                && mine(db, me)?.get(&format!("y {}", s.id)).is_some_and(|y| !y.is_empty() && y != SELF && fits(Some(y), &new, false));
            // Who was in that one says nothing about this one.
            if other { db.execute("DELETE FROM said WHERE space = ?1 AND told = ?2", [s.id, TOLD]).map_err(why)?; }
            let aside = !twin && !other && !me.is_agent() && had.as_ref().is_some_and(|h| !new.keys.contains(h.newest()));
            if twin || other { set_ring(db, s.id, &new.clone().over(had.as_ref(), true).unwrap_or(new.clone()), &[])? } else { put_ring(db, s.id, &new, &[])? }
            fork = aside && ring(db, s.id)?.is_some_and(|r| r.newest() == new.newest());
            if fork { turn(db, s.id)?; forked(db, s.id)? } else { turned(db, s.id)? }
        }
    }
    let Some(has) = ring(db, s.id)?.filter(|x| x.n() == r.n) else { return Ok(()) };
    if !me.is_agent() && let Some(l) = read_list(&list_key(db, me, s.id, &has)?, has.n(), s.id, &r.roster) {
        if is_own(db, me, s.id)? { heard_own(db, s.id, &l)? } else { let fork = fork || is_forked(db, s.id)?; heard(db, me, s.id, &l, has.n(), fork)?; knows_now(db, s.id, &has)? }
    }
    // Whatever is still readable there is sent again, sealed.
    for id in &r.bare {
        let Some(k) = book::known(db, *id)? else { continue };
        db.prepare_cached("DELETE FROM stored WHERE item = ?1").and_then(|mut q| q.execute([id])).map_err(why)?;
        if k.lock.is_empty() || k.kind.has_key() && stale(db, *id, holder(&k))? {
            db.prepare_cached("INSERT OR IGNORE INTO changed (item, kind, n) VALUES (?1, ?2, 0)").and_then(|mut q| q.execute(params![id, k.kind])).map_err(why)?;
        }
    }
    Ok(())
}

/// The newest key of a space, and from it each one before.
fn unfold(p: &Pair, space: i64, from: &Public, r: &wire::Keys) -> Option<Ring> {
    let mut all = vec![p.unwrap(from, &a_space(space, r.has), &r.sealed)?];
    for n in (2..=r.has).rev() {
        let k = all.last()?.unwrap(&a_before(space, n), r.before.get(usize::try_from(n - 2).ok()?)?)?;
        all.push(k);
    }
    Some(Ring { keys: all, spare: Vec::new() })
}

/// Puts names in the place of boxes, as far as this device can.
pub fn names(db: &Connection, me: &mut Me) -> Result<()> {
    let p = pair(db, me)?;
    for s in &mut me.spaces {
        let r = ring(db, s.id)?;
        let read = |k: &str, w: &str| r.as_ref().and_then(|r| r.read_words(&a_detail(s.id, k), w));
        if s.name.starts_with(MARK) {
            let name = read("name", &s.name);
            // Whoever isn't in all of a space can't know its name, and one who waits for the key can't yet.
            s.dark = name.is_none() && s.role != Role::Guest;
            s.name = name.unwrap_or_else(|| s.people.iter().find(|p| p.role == Role::Owner).map_or_else(|| "Shared with you".into(), |p| format!("From {}", p.name)));
        }
        if let Some(l) = s.look.take_if(|l| l.starts_with(MARK)) { s.look = Some(read("look", &l).unwrap_or_default()) }
        if s.ring.as_ref().is_some_and(|_| r.is_none()) && !s.personal && s.role != Role::Guest { s.dark = true }
    }
    for i in &mut me.invites {
        let r = invited_ring(p.as_ref(), i);
        let (space, name) = if i.item == 0 { (r, None) } else { (None, r) };
        if i.space.starts_with(MARK) { i.space = space.and_then(|r| r.read_words(&a_detail(i.at, "name"), &i.space)).unwrap_or_default() }
        if i.name.starts_with(MARK) { i.name = name.and_then(|r| r.read_words(&a_detail(i.item, "name"), &i.name)).unwrap_or_default() }
    }
    Ok(())
}

// Getting in with a new device.

/// The pair that this device asks with.
pub fn door(db: &Connection) -> Result<Option<Pair>> { Ok(column(db, "door")?.map(|k| Pair::of(&k))) }

/// What came through the door, from another device of theirs or the person they trust.
fn handed(db: &Connection, me: &Me) -> Result<Option<Key>> {
    let (Some(d), Some(public)) = (door(db)?, me.public) else { return Ok(None) };
    let Some(a) = me.doors.iter().find(|a| a.public == Some(d.public)) else { return Ok(None) };
    let halves = || Some(d.unwrap(me.helper.as_ref()?.public.as_ref()?, DOOR, &a.helped)?.join(&Key::from(&a.half)?));
    // Whatever came has to be the secret that belongs to the public half. The letters were about that one too.
    Ok(d.unwrap(&public, DOOR, &a.sealed).or_else(halves).filter(|k| Pair::of(k).public == public))
}

/// Takes it, once somebody has seen the same letters on both. Without that our server could hand over a secret of its own, and read
/// what is written here from then on. True when this device is in.
pub fn enter(db: &Connection, me: &Me) -> Result<bool> {
    let (k, d): (_, Option<Vec<u8>>) = (handed(db, me)?, db.query_row("SELECT door FROM sync", [], |r| r.get(0)).map_err(why)?);
    if let Some(k) = &k {
        keep_secret(db, k)?;
        // The server hears that nobody asks any more, and until then it is known here which one that was.
        db.execute("UPDATE sync SET door = ?1", [d]).map_err(why)?;
    }
    Ok(k.is_some())
}

/// The letters that this device shows while it asks.
fn letters(db: &Connection, me: &Me) -> Result<Option<String>> { Ok(door(db)?.zip(me.public).map(|(d, p)| d.public.letters(&p))) }

/// It asks with another pair the next time.
pub fn no_door(db: &Connection) -> Result<()> { db.execute("UPDATE sync SET door = NULL", []).map(drop).map_err(why) }

/// New keys, when nothing of the old ones is left. They count once the server took this, and until then nothing here uses them.
pub fn again(db: &Connection, email: &str) -> Result<Value> {
    let (k, r) = (Key::new(), Recovery::new());
    let door: Option<Vec<u8>> = db.query_row("SELECT door FROM sync", [], |r| r.get(0)).map_err(why)?;
    keep_secret(db, &k)?;
    let me: Option<String> = db.query_row("SELECT me FROM sync", [], |r| r.get(0)).map_err(why)?;
    let me = me.and_then(|s| rune_json::parse_owned(&s).ok()).map(|v| Me::read(&v));
    for s in me.iter().flat_map(|m| &m.spaces) { db.execute("INSERT OR IGNORE INTO began (space) VALUES (?1)", [s.id]).map_err(why)?; }
    put_paper(db, Some(&r))?;
    // Another device can still answer when this goes wrong.
    db.execute("UPDATE sync SET door = ?1", [door]).map_err(why)?;
    Ok(json!({ "public": STANDARD.encode(&Pair::of(&k).public.0), "recovery": STANDARD.encode(&r.key().wrap(PAPER, &k)), "again": email }))
}

/// With the letters on paper, and the box that belongs to them.
pub fn recover(db: &Connection, me: &Me, r: &Recovery, sealed: &[u8]) -> Result<bool> {
    let d: Option<Vec<u8>> = db.query_row("SELECT door FROM sync", [], |r| r.get(0)).map_err(why)?;
    let k = r.key().unwrap(PAPER, sealed).filter(|k| Some(Pair::of(k).public) == me.public);
    if let Some(k) = &k {
        keep_secret(db, k)?;
        db.execute("UPDATE sync SET door = ?1", [d]).map_err(why)?;
    }
    Ok(k.is_some())
}

/// Other letters for the paper. They are on the disk before the server hears of them, so they can't get lost after that. The ones before
/// open nothing once it has this.
pub fn new_paper(db: &Connection) -> Result<Option<Vec<u8>>> {
    let Some(k) = secret(db)? else { return Ok(None) };
    let r = Recovery::new();
    put_paper(db, Some(&r))?;
    Ok(Some(r.key().wrap(PAPER, &k)))
}

/// Whether the letters here open what the server has. Another device may have made others, or the server never heard of these.
/// When they don't they are of no use, and are thrown away.
pub fn check_paper(db: &Connection, sealed: &[u8]) -> Result<bool> {
    let ok = paper(db)?.zip(secret(db)?).is_some_and(|(r, k)| r.key().unwrap(PAPER, sealed) == Some(k));
    if !ok { put_paper(db, None)? }
    Ok(ok)
}

/// The letters that somebody hasn't said yet that they have kept. They are here until then and not any longer.
pub fn paper(db: &Connection) -> Result<Option<Recovery>> {
    let s: Option<String> = db.query_row("SELECT paper FROM sync", [], |r| r.get(0)).map_err(why)?;
    Ok(s.and_then(|s| Recovery::read(&s).ok()))
}

pub fn put_paper(db: &Connection, r: Option<&Recovery>) -> Result<()> { db.execute("UPDATE sync SET paper = ?1", [r.map(Recovery::shown)]).map(drop).map_err(why) }

/// Lets a device in that asked, or helps somebody who trusts this person. `d` and `own` are what they were shown and said yes to, and
/// not what the server says by now. The answer is what the server is told.
pub fn approve(db: &Connection, me: &Me, d: &wire::Door, own: bool) -> Result<Option<Value>> {
    let (Some(k), Some(p), Some(to)) = (secret(db)?, pair(db, me)?, d.public) else { return Ok(None) };
    let what = if own { Some(k) } else { d.person.as_ref().and_then(|from| p.unwrap(from, HALF, &d.helped)) };
    let Some(b) = what.and_then(|k| p.wrap(&to, DOOR, &k)) else { return Ok(None) };
    Ok(Some(json!({ "public": STANDARD.encode(&to.0), "box": STANDARD.encode(&b) })))
}

/// Makes somebody the person who can help.
pub fn helper(db: &Connection, me: &Me, email: &str, theirs: &Public) -> Result<Option<Value>> {
    let (Some(k), Some(p)) = (secret(db)?, pair(db, me)?) else { return Ok(None) };
    let [one, other] = k.halves();
    Ok(p.wrap(theirs, HALF, &one).map(|b| json!({ "email": email, "public": STANDARD.encode(&theirs.0), "box": STANDARD.encode(&b), "half": STANDARD.encode(other.bytes()) })))
}

/// What goes with an invitation, so that whoever says yes can read everything at once: the keys of the thing, and its name in a box.
pub fn invitation(db: &Connection, me: &Me, space: i64, item: i64, name: &str, theirs: Option<&Public>) -> Result<Value> {
    let Some(r) = ring(db, if item == 0 { space } else { item })? else { return Ok(json!({})) };
    let mut out = vec![("name", Value::from(if item == 0 { String::new() } else { r.words(&a_detail(item, "name"), name) }))];
    if let (Some(p), Some(t)) = (pair(db, me)?, theirs) {
        let b = if item == 0 { p.wrap(t, &a_space(space, r.n()), r.newest()) } else { p.seal(t, &an_item(item), &r.bytes()) };
        if let Some(b) = b { out.extend([("public", Value::from(STANDARD.encode(&t.0))), ("box", Value::from(STANDARD.encode(&b))), ("n", Value::from(r.n()))]) }
    }
    Ok(Value::Object(out.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()))
}

// What this device does for others and for itself, without anybody asking.

/// One thing that is left to do about keys.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Duty {
    /// The first keys of this person.
    Begin,
    /// This device has none and asks the others.
    Knock,
    /// It is in now.
    Close(i64),
    /// The first key of a space, or the next one after somebody was removed.
    Turn(i64, i64),
    /// The key of a space for somebody in it.
    Give { space: i64, who: i64 },
    /// The keys of one thing for a guest or an agent.
    Let { space: i64, item: i64, who: i64 },
    /// The list of who is in it isn't as it is here.
    Roster(i64),
}

/// Everything there is to do. `caught` is whether this device has heard all that the server has.
pub fn duties(db: &Connection, me: &Me, caught: bool) -> Result<Vec<Duty>> {
    let mut out = Vec::new();
    let agent = me.is_agent();
    if me.public.is_none() {
        if !agent { out.push(Duty::Begin) }
        return Ok(out);
    }
    if pair(db, me)?.is_none() {
        if !agent && door(db)?.is_none_or(|d| !me.doors.iter().any(|a| a.public == Some(d.public))) { out.push(Duty::Knock) }
        return Ok(out);
    }
    if agent { return Ok(out) }
    if let Some(d) = door(db)? && let Some(a) = me.doors.iter().find(|a| a.public == Some(d.public)) { out.push(Duty::Close(a.id)) }
    let mine = mine(db, me)?;
    for s in me.spaces.iter().filter(|s| s.role != Role::Guest) {
        let (has, personal) = (ring(db, s.id)?, me.personal() == Some(s.id));
        // Personal has its list also when nothing of theirs is synced: a new device goes by that to know where they are a member or a guest.
        let open = s.open || personal;
        // One that the server lost, because it was put back from a backup, is given to it again.
        let n = s.ring.as_ref().map_or(0, |r| r.n);
        if n == 0 || has.as_ref().is_some_and(|h| h.n() > n) {
            // Another device of theirs has known a key of it, so there is one, whatever the server says.
            let known = has.is_none() && mine.get(&format!("y {}", s.id)).is_some_and(|y| !y.is_empty() && y != SELF);
            // And whoever hasn't seen the list of the newest one doesn't know who may have it.
            let knows = match &has { Some(h) => knows(db, me, s.id, h)?, None => true };
            if caught && open && !known && knows && quiet(db)? { out.push(Duty::Turn(s.id, n + 1)) }
            continue;
        }
        let (Some(r), Some(has)) = (&s.ring, has.filter(|x| x.n() == n)) else { continue };
        if !knows(db, me, s.id, &has)? { continue }
        let waits = turning(db, s.id)?;
        if (r.turn || waits) && caught && open { out.push(Duty::Turn(s.id, r.n + 1)); }
        if waits || r.turn && caught && open { continue }
        let (mut all, own) = (list(db, s.id)?, me.personal().unwrap_or(0));
        // Whom this person invited themselves, also when the line about that was taken off the list as somebody else went.
        let asked: Vec<(&String, &str, i64, &String)> = mine.iter().filter_map(|(w, v)| {
            let (email, item) = w.strip_prefix(&format!("v {} ", s.id))?.split_once(' ')?;
            Some((w, email, item.parse().ok()?, v))
        }).collect();
        let went: BTreeSet<String> = lines(db, s.id)?.into_iter().filter(|(_, l)| l.off).map(|(w, _)| w).collect();
        for x in s.people.iter().filter(|x| x.id != me.id) {
            let Some(p) = x.public else { continue };
            let (guest, email) = (x.role == Role::Guest, x.email.to_lowercase());
            // Whoever had an account when they were invited has the key that they had then.
            let same = |v: &String| !email.is_empty() && (v.is_empty() || *v == written(&p));
            // Not for one who was let in with that and removed since, which this person may never have heard of.
            let left = went.contains(&format!("m {}", x.id)) || went.contains(&format!("g {}", x.id));
            let by_me: Vec<(&String, i64)> = asked.iter().filter(|a| a.1 == email && same(a.3)).map(|a| (a.0, a.2)).collect();
            let mut things: Vec<(String, i64)> = all.iter().filter(|(_, v)| same(v)).filter_map(|(w, _)| Some((w.clone(), w.strip_prefix("j ")?.strip_prefix(&email)?.strip_prefix(' ')?.parse().ok()?))).collect();
            if !left { for (_, item) in by_me.iter().filter(|b| b.1 != 0) { if !things.iter().any(|t| t.1 == *item) { things.push((asking(&email, *item), *item)) } } }
            if person(&all, x.id, guest) != Some(p) {
                let member = !guest && (all.get(&asking(&email, 0)).is_some_and(same) || !left && by_me.iter().any(|b| b.1 == 0));
                // Whoever has another key than before is somebody else until this person says otherwise.
                if person(&all, x.id, true).is_some_and(|k| k != p) || is_changed(db, s.id, x.id, &p)? || !member && (!guest || things.is_empty()) { continue }
                known_as(db, s.id, x.id, &p, !member)?;
                follows(db, s.id, &format!("{} {}", if member { "m" } else { "g" }, x.id))?;
                if member { unsay(db, s.id, &asking(&email, 0))? }
            }
            // Whichever device wrote them on the list, it was this person who asked them in.
            if !left && !by_me.is_empty() && person(&list(db, s.id)?, x.id, guest) == Some(p) { vouch(db, s.id, &format!("m {}", x.id), &written(&p))? }
            // They are in it, so nothing is left of the invitation, whichever device let them in.
            if !guest && all.get(&asking(&email, 0)).is_some_and(same) { unsay(db, s.id, &asking(&email, 0))? }
            for (w, item) in &by_me { if !guest && *item == 0 || x.boxes.iter().any(|b| b.0 == *item) { unsay(db, own, w)? } }
            if guest {
                for (w, item) in things.iter().filter(|(_, item)| x.boxes.iter().any(|b| b.0 == *item)) {
                    may(db, s.id, x.id, *item, true)?;
                    follows(db, s.id, &format!("l {} {} {item}", x.id, s.id))?;
                    if !left && by_me.iter().any(|b| b.1 == *item) { vouch(db, s.id, &format!("l {} {} {item}", x.id, s.id), "")? }
                    unsay(db, s.id, w)?;
                }
                all = list(db, s.id)?;
                for (item, n) in &x.boxes {
                    if all.contains_key(&format!("l {} {} {item}", x.id, s.id)) && is_in(db, *item, s.id)? && ring(db, *item)?.is_some_and(|r| r.n() > *n) { out.push(Duty::Let { space: s.id, item: *item, who: x.id }) }
                }
            } else if x.has < has.n() {
                out.push(Duty::Give { space: s.id, who: x.id });
            }
        }
        if (!personal || is_sure(db, s.id)?) && read_list(&list_key(db, me, s.id, &has)?, n, s.id, &r.roster).as_ref() != Some(&listed(db, me, s, n)?) { out.push(Duty::Roster(s.id)) }
    }
    for a in me.agents.iter().filter(|a| a.live && a.public.is_some() && mine.get(&format!("a {}", a.id)) == a.public.as_ref().map(written).as_ref()) {
        for (space, item, n) in &a.boxes {
            let has = match me.space(*space).filter(|s| *item == 0 && s.role == Role::Guest) {
                Some(s) => bundle(db, s)?.0,
                None => ring(db, if *item == 0 { *space } else { *item })?.map_or(0, |r| r.n()),
            };
            if has > *n && mine.contains_key(&format!("l {} {space} {item}", a.id)) { out.push(Duty::Let { space: *space, item: *item, who: a.id }) }
        }
    }
    Ok(out)
}

/// Nothing that arrived waits to be put together with what is here.
pub fn quiet(db: &Connection) -> Result<bool> { db.prepare_cached("SELECT 1 FROM came").and_then(|mut q| q.exists([])).map(|x| !x).map_err(why) }

/// The list as it is here, without those who are gone, to be sealed with the key that has this number.
fn listed(db: &Connection, me: &Me, s: &Space, n: i64) -> Result<Lines> {
    let mut all = lines(db, s.id)?;
    all.retain(|w, l| {
        if l.off { return true }
        // A line that isn't about anybody, or one of a later version, stays.
        let Some((what, who)) = w.split_once(' ') else { return true };
        let who = who.split(' ').next().and_then(|w| w.parse::<i64>().ok());
        let is = |guest: bool| s.people.iter().any(|p| Some(p.id) == who && (p.role == Role::Guest) == guest);
        let agent = || s.personal && me.agents.iter().any(|a| a.live && Some(a.id) == who);
        match what { "m" => is(false), "g" => is(true), "a" => agent(), "l" => is(true) || agent(), _ => true }
    });
    if let Some(p) = me.public.as_ref().map(written) {
        let l = all.entry(format!("m {}", me.id)).or_insert(Line { era: n, n: 0, off: false, value: String::new() });
        if l.off || l.value != p { *l = Line { era: l.era.max(n), n: if n > l.era { 1 } else { (l.n + 1).min(OFTEN - 1) }, off: false, value: p } }
    }
    // Our server was put back from a backup, and there are fewer keys now.
    for l in all.values_mut() { l.era = l.era.min(n) }
    Ok(all)
}

/// A request, and the key of a space that counts once the server took it.
pub struct Ask {
    pub method: &'static str,
    pub path: String,
    pub body: Option<Value>,
    pub ring: Option<(i64, Ring)>,
}

/// What the server is asked for a duty. `None` when it is none any more.
pub fn ask(db: &Connection, me: &Me, d: &Duty) -> Result<Option<Ask>> { Ok(asked(db, me, d)?.map(|(method, path, body, ring)| Ask { method, path, body: Some(body).filter(|b| *b != Value::Null), ring })) }

type Asked = (&'static str, String, Value, Option<(i64, Ring)>);

fn asked(db: &Connection, me: &Me, d: &Duty) -> Result<Option<Asked>> {
    let b64 = |b: &[u8]| STANDARD.encode(b);
    if *d == Duty::Begin {
        let k = match secret(db)? {
            Some(k) => k,
            None => { let k = Key::new(); keep_secret(db, &k)?; k }
        };
        let r = match paper(db)? {
            Some(r) => r,
            None => { let r = Recovery::new(); put_paper(db, Some(&r))?; r }
        };
        return Ok(Some(("PUT", "/keys".into(), json!({ "public": b64(&Pair::of(&k).public.0), "recovery": b64(&r.key().wrap(PAPER, &k)) }), None)));
    }
    if *d == Duty::Knock {
        if door(db)?.is_none() { db.execute("UPDATE sync SET door = ?1", [&Key::new().bytes()[..]]).map_err(why)?; }
        let Some(p) = door(db)? else { return Ok(None) };
        return Ok(Some(("POST", "/doors".into(), json!({ "public": b64(&p.public.0) }), None)));
    }
    if let Duty::Close(id) = d { return Ok(Some(("DELETE", format!("/doors/{id}"), Value::Null, None))) }
    let Some(p) = pair(db, me)? else { return Ok(None) };
    let boxes = |s: &Space, k: &Key, n: i64, all: &Lines, only: Option<i64>| -> Vec<Value> {
        let all = &live(all);
        s.people.iter().filter(|x| x.role != Role::Guest && only.is_none_or(|o| o == x.id)).filter_map(|x| {
            let to = person(all, x.id, false).filter(|p| x.id == me.id || !is_changed(db, s.id, x.id, p).unwrap_or(true))?;
            Some(json!({ "user": x.id.to_string(), "public": b64(&to.0), "box": b64(&p.wrap(&to, &a_space(s.id, n), k)?) }))
        }).collect()
    };
    // The server takes a list only from whoever has seen the one before it.
    let before = |s: &Space| s.ring.as_ref().map(|r| &r.roster).filter(|r| !r.is_empty()).map_or_else(String::new, |r| super::line::hash(r));
    let space = |id: i64| me.space(id).ok_or("that space is gone");
    Ok(match d {
        Duty::Begin | Duty::Knock | Duty::Close(_) => None,
        Duty::Turn(id, n) => {
            let s = space(*id)?;
            let had = ring(db, *id)?;
            if had.is_none() && me.personal() == Some(*id) {
                db.execute("DELETE FROM said WHERE space = ?1 AND told = ?2", [*id, TOLD]).map_err(why)?;
                say(db, *id, OWN, "")?;
            }
            // One that the server lost. Somebody who was removed since may have it, so what is said now isn't sealed with it.
            let lost = had.as_ref().filter(|h| h.n() >= *n);
            let new = match (&had, lost) {
                (_, Some(h)) => h.until(*n).ok_or("that key isn\u{2019}t there")?,
                (Some(h), _) => h.grown(),
                _ => Ring::new(),
            };
            if new.n() != *n { return Ok(None) }
            if lost.is_none() {
                // Whoever isn't who they were here doesn't get this one, nor from anybody who comes later.
                for w in changed(db, *id)? { db.execute("UPDATE said SET off = 1, value = '', told = ?3 WHERE space = ?1 AND what = ?2", params![id, w, NEW]).map_err(why)?; }
                db.execute("UPDATE said SET n = 1, era = ?2 WHERE space = ?1 AND off AND era < ?2", [id, n]).map_err(why)?;
                db.execute("UPDATE turns SET made = ?2 WHERE space = ?1", params![id, mark(new.newest())]).map_err(why)?;
            }
            let all = listed(db, me, s, *n)?;
            let with = lost.unwrap_or(&new);
            let mut body = vec![("n", Value::from(*n)), ("for", Value::Array(boxes(s, new.newest(), *n, &all, None).into_iter().collect()))];
            if lost.is_none() { body.extend([("roster", Value::from(b64(&seal_list(&list_key(db, me, *id, &new)?, *id, &all)))), ("had", Value::from(before(s)))]) }
            if let Some(h) = new.at(*n - 1) {
                body.push(("before", Value::from(b64(&new.newest().wrap(&a_before(*id, *n), h)))));
            } else {
                let seq: i64 = db.query_row("SELECT coalesce((SELECT max(seq, 0) FROM reached WHERE space = ?1), 0)", [id], |r| r.get(0)).map_err(why)?;
                body.push(("seq", Value::from(seq)));
            }
            if !s.personal {
                body.push(("name", Value::from(with.words(&a_detail(*id, "name"), &s.name))));
                if let Some(l) = s.look.as_ref().filter(|l| !l.is_empty()) { body.push(("look", Value::from(with.words(&a_detail(*id, "look"), l)))) }
            }
            let fresh = lost.is_none().then_some((*id, new));
            Some(("POST", format!("/spaces/{id}/keys"), object(body), fresh))
        }
        Duty::Give { space: id, who } => {
            let (s, Some(r)) = (space(*id)?, ring(db, *id)?) else { return Ok(None) };
            let all = listed(db, me, s, r.n())?;
            Some(("POST", format!("/spaces/{id}/keys"), json!({ "n": r.n(), "for": Value::Array(boxes(s, r.newest(), r.n(), &all, Some(*who)).into_iter().collect()), "roster": b64(&seal_list(&list_key(db, me, *id, &r)?, *id, &all)), "had": before(s) }), None))
        }
        Duty::Roster(id) => {
            let (s, Some(r)) = (space(*id)?, ring(db, *id)?) else { return Ok(None) };
            Some(("POST", format!("/spaces/{id}/keys"), json!({ "n": r.n(), "for": Value::Array(Default::default()), "roster": b64(&seal_list(&list_key(db, me, *id, &r)?, *id, &listed(db, me, s, r.n())?)), "had": before(s) }), None))
        }
        Duty::Let { space: id, item, who } => {
            let to = if me.agents.iter().any(|a| a.id == *who) { agent(db, me, *who)? } else { person(&list(db, *id)?, *who, true) };
            let Some(to) = to else { return Ok(None) };
            // Whoever is in a space can write on its list, and our server says what a guest was let into. Only what is in it goes to a guest of it.
            if !me.agents.iter().any(|a| a.id == *who) && !is_in(db, *item, *id)? { return Ok(None) }
            if let Some(s) = me.space(*id).filter(|s| *item == 0 && s.role == Role::Guest) {
                let (n, all) = bundle(db, s)?;
                let Some(b) = p.seal(&to, &all_of(*id), &all) else { return Ok(None) };
                return Ok(Some(("POST", format!("/spaces/{id}/guests/keys"), json!({ "user": who.to_string(), "item": "0", "n": n, "public": b64(&to.0), "box": b64(&b) }), None)));
            }
            let Some(r) = ring(db, if *item == 0 { *id } else { *item })? else { return Ok(None) };
            let b = if *item == 0 { p.wrap(&to, &a_space(*id, r.n()), r.newest()) } else { p.seal(&to, &an_item(*item), &r.bytes()) };
            b.map(|b| ("POST", format!("/spaces/{id}/guests/keys"), json!({ "user": who.to_string(), "item": item.to_string(), "n": r.n(), "public": b64(&to.0), "box": b64(&b) }), None))
        }
    })
}

fn object(all: Vec<(&str, Value)>) -> Value { Value::Object(all.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()) }

/// People whose key is another one than before, or who joined and weren't invited, and agents that this person didn't make on a device:
/// somebody has to say whether they are who they say. By space, with 0 for agents.
pub fn strangers(db: &Connection, me: &Me) -> Result<Vec<(i64, i64)>> {
    let mut out = Vec::new();
    if me.is_agent() || is_dark(db, me)? { return Ok(out) }
    for s in me.spaces.iter().filter(|s| s.role != Role::Guest && s.ring.is_some()) {
        if ring(db, s.id)?.is_none() {
            // On a new device that has the word of another one of theirs that whoever gives it the first key had another one.
            if let Some(x) = s.ring.as_ref().and_then(|r| s.people.iter().find(|x| x.id == r.by && x.id != me.id && r.giver.is_some() && x.public == r.giver)) && let Some(p) = &x.public && is_changed(db, s.id, x.id, p)? { out.push((s.id, x.id)) }
            continue;
        }
        let all = list(db, s.id)?;
        out.extend(s.people.iter().filter(|x| x.id != me.id && x.public.is_some_and(|p| person(&all, x.id, x.role == Role::Guest) != Some(p))).map(|x| (s.id, x.id)));
    }
    for a in me.agents.iter().filter(|a| a.live && a.public.is_some()) {
        // One on the web was let into more there, in a browser. That counts once this person says so here.
        let all = mine(db, me)?;
        let more = a.web && a.rules.iter().any(|r| r.level > crate::agents::Level::Off && !all.contains_key(&format!("l {} {} {}", a.id, r.space, r.item)));
        if more || agent(db, me, a.id)? != a.public { out.push((0, a.id)) }
    }
    Ok(out)
}

// Files.

/// The key of a file, when this device has it.
pub fn file_key(db: &Connection, file: i64) -> Result<Option<Key>> {
    let b: Option<Vec<u8>> = db.query_row("SELECT key FROM file_keys WHERE file = ?1", [file], |r| r.get(0)).optional().map_err(why)?;
    Ok(b.and_then(|b| Key::from(&b)))
}

pub fn put_file_key(db: &Connection, file: i64, k: &Key) -> Result<()> {
    db.execute("INSERT INTO file_keys (file, key) VALUES (?1, ?2) ON CONFLICT (file) DO UPDATE SET key = ?2", params![file, &k.bytes()[..]]).map(drop).map_err(why)
}

/// Out of the boxes that the server has for it, one for each note that shows it.
pub fn find_file_key(db: &Connection, file: i64, boxes: &Value) -> Result<Option<Key>> {
    for b in boxes.as_array().unwrap_or_default() {
        let item = wire::id(b, "item");
        let Some(r) = ring(db, item)? else { continue };
        if let Some(k) = STANDARD.decode(wire::text(b, "box").as_bytes()).ok().and_then(|b| Key::from(&r.open(&a_use(file, item), &b)?)) { return Ok(Some(k)) }
    }
    Ok(None)
}

pub fn file_box(db: &Connection, file: i64, item: i64, k: &Key) -> Result<Option<String>> {
    Ok(to_write(db, item)?.map(|r| STANDARD.encode(&r.newest().wrap(&a_use(file, item), k))))
}

// What an agent asks and what it did, which is between it and its person.

/// Sealed for the person, by an agent of theirs or by one of their own devices.
pub fn for_person(db: &Connection, me: &Me, about: &str, words: &[u8]) -> Result<Option<Vec<u8>>> {
    let Some(p) = pair(db, me)? else { return Ok(None) };
    let to = if me.is_agent() { boss(db, me)? } else { Some(p.public) };
    Ok(to.and_then(|to| p.seal(&to, about, words)))
}

pub fn from_agent(db: &Connection, me: &Me, by: i64, about: &str, b: &[u8]) -> Result<Option<Vec<u8>>> {
    let Some(p) = pair(db, me)? else { return Ok(None) };
    let theirs = agent(db, me, by)?;
    Ok([theirs, Some(p.public)].into_iter().flatten().find_map(|from| p.open(&from, about, b)))
}
