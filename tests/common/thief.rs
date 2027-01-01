//! Somebody with our whole server and some keys, and what Ana does meanwhile. For the tests that look into the boxes.
#![allow(dead_code)]
use std::collections::BTreeSet;

use rune_json::json;
use sandstone::app::App;
use sandstone::doc::{Data, Kind};
use sandstone::lock::{Key, Pair, Public};
use sandstone::share::What;
use sandstone::spaces::Within;
use sandstone::store::Sqlite;
use sandstone::sync::keys;
use sandstone::sync::wire::Level;

use super::common::*;
use super::server::*;

pub fn hex(b: &[u8]) -> String { b.iter().map(|b| format!("{b:02x}")).collect() }
pub fn bytes(s: &str) -> Vec<u8> { (0..s.len() / 2).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap()).collect() }
pub fn public(s: &str) -> Option<Public> { Public::from(&bytes(s)) }
pub fn rows(s: &Server, n: usize, q: &str) -> Vec<Vec<String>> { s.sql(q).lines().filter(|l| !l.is_empty()).map(|l| l.splitn(n, '\t').map(str::to_owned).collect()).collect() }
pub fn unbox(w: &str) -> Option<Vec<u8>> { rune_base64::STANDARD.decode(w.strip_prefix('~')?).ok() }

/// Whoever has the server, and these keys.
#[derive(Default)]
pub struct Thief {
    pub pairs: Vec<Pair>,
    pub keys: BTreeSet<[u8; 32]>,
}

impl Thief {
    /// Everything that is on a device of somebody who works with them.
    pub fn with(d: &Device) -> Thief {
        let mut t = Thief::default();
        t.takes(d);
        t
    }

    pub fn takes(&mut self, d: &Device) {
        let (secret, rings) = d.app().saver.hand().with(|x| {
            let (db, _) = x.sync().unwrap();
            let items: Vec<i64> = db.prepare("SELECT item FROM rings").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
            Ok((keys::secret(db)?, items.into_iter().filter_map(|i| keys::ring(db, i).unwrap()).map(|r| r.bytes()).collect::<Vec<_>>()))
        }).unwrap();
        self.pairs.extend(secret.map(|k| Pair::of(&k)));
        rings.iter().for_each(|r| self.ring(r));
    }

    pub fn ring(&mut self, b: &[u8]) { for k in b.chunks_exact(32) { self.keys.insert(k.try_into().unwrap()); } }

    pub fn sealed_to(&self, from: &str, about: &str, b: &[u8]) -> Option<Vec<u8>> {
        let from = public(from)?;
        self.pairs.iter().find_map(|p| p.open(&from, about, b))
    }

    pub fn opens(&self, about: &str, b: &[u8]) -> Option<Vec<u8>> { self.keys.iter().find_map(|k| Key::from(k).unwrap().open(about, b)) }

    /// All they can read, in one long text: the database as it is, and what is in every box that opens.
    pub fn reads(&mut self, s: &Server) -> String {
        loop {
            let had = self.keys.len();
            for r in rows(s, 4, "SELECT space_id, n, encode(giver, 'hex'), encode(box, 'hex') FROM ring_boxes") {
                if let Some(k) = self.sealed_to(&r[2], &format!("space {} {}", r[0], r[1]), &bytes(&r[3])) { self.ring(&k) }
            }
            for r in rows(s, 3, "SELECT space_id, n, encode(before, 'hex') FROM rings WHERE before IS NOT NULL") {
                if let Some(k) = self.opens(&format!("before {} {}", r[0], r[1]), &bytes(&r[2])) { self.ring(&k) }
            }
            for table in ["guests", "invites"] {
                for r in rows(s, 5, &format!("SELECT space_id, item_id, box_n, encode(giver, 'hex'), encode(box, 'hex') FROM {table} WHERE box IS NOT NULL")) {
                    let about = if r[1] == "0" { format!("space {} {}", r[0], r[2]) } else { format!("item {}", r[1]) };
                    if let Some(k) = self.sealed_to(&r[3], &about, &bytes(&r[4])) { self.ring(&k) }
                }
            }
            // What an agent has, from its person.
            for r in rows(s, 5, "SELECT l.space_id, l.item_id, l.box_n, encode(p.public, 'hex'), encode(l.box, 'hex') FROM lets l JOIN users u ON u.id = l.agent_id JOIN users p ON p.id = u.agent_of WHERE l.box IS NOT NULL") {
                let about = if r[1] == "0" { format!("space {} {}", r[0], r[2]) } else { format!("item {}", r[1]) };
                if let Some(k) = self.sealed_to(&r[3], &about, &bytes(&r[4])) { self.ring(&k) }
            }
            for r in rows(s, 2, "SELECT encode(p.public, 'hex'), encode(d.box, 'hex') FROM doors d JOIN users p ON p.id = d.user_id WHERE d.box IS NOT NULL") {
                if let Some(k) = self.sealed_to(&r[0], "door", &bytes(&r[1])) { self.pairs.push(Pair::of(&Key::from(&k).unwrap())) }
            }
            for r in rows(s, 2, "SELECT id, data::json->>'key' FROM items WHERE data::json->>'key' LIKE '~%'") {
                if let Some(k) = unbox(&r[1]).and_then(|b| self.opens(&format!("item {} key", r[0]), &b)) { self.ring(&k) }
            }
            if self.keys.len() == had { break }
        }
        let mut all = s.dump();
        for r in rows(s, 3, "SELECT i.id, d.key, d.value #>> '{}' FROM items i, json_each(i.data::json) d WHERE d.value #>> '{}' LIKE '~%'") {
            if let Some(w) = unbox(&r[2]).and_then(|b| self.opens(&format!("item {} {}", r[0], r[1]), &b)) { all.push_str(&format!("\n{}", String::from_utf8_lossy(&w))) }
        }
        for r in rows(s, 2, "SELECT item_id, encode(data, 'hex') FROM updates") {
            if let Some(w) = self.opens(&format!("body {}", r[0]), &bytes(&r[1])) { all.push_str(&format!("\n{}", String::from_utf8_lossy(&w))) }
        }
        for r in rows(s, 2, "SELECT id, name FROM spaces WHERE name LIKE '~%'") {
            for about in [format!("item {} name", r[0]), format!("space {} name", r[0])] {
                if let Some(w) = unbox(&r[1]).and_then(|b| self.opens(&about, &b)) { all.push_str(&format!("\n{}", String::from_utf8_lossy(&w))) }
            }
        }
        all
    }
}

/// Anything that makes the server say once more what it knows.
pub fn poke(d: &mut Device) { let name = format!("Ana {}", sandstone::doc::new_id() % 1000); d.ask("PATCH", "/me", Some(&json!({ "name": name }))).unwrap(); }

/// They go on for a while, whatever becomes of it.
pub fn go_on(all: &mut [&mut Device], secs: f64) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs_f64(secs);
    while std::time::Instant::now() < end { all.iter_mut().for_each(|d| d.step()); std::thread::sleep(std::time::Duration::from_millis(5)) }
}

pub fn id_of(d: &Device, title: &str) -> u64 { d.app().notes.iter().find(|h| h.title == title).unwrap_or_else(|| panic!("no {title} in {:?}", d.app().notes.iter().map(|h| &h.title).collect::<Vec<_>>())).id }

/// A new note in a space.
pub fn adds(d: &mut Device, space: i64, words: &str) {
    d.p.rt.update(move |s, tx| { s.enter(Within::Only(Some(space as u64))); s.new_note(tx) });
    d.p.wait(0.2);
    d.p.typed(words);
    d.p.wait(0.6);
}

/// Writes at the end of a note, as somebody does.
pub fn writes(d: &mut Device, title: &str, words: &str) {
    let id = id_of(d, title);
    d.p.rt.state.open_note(id);
    until(&mut [d], "the note is open", |d| d[0].app().open.as_ref().is_some_and(|h| h.id == id));
    // A window about their keys may be there, and has the typing. They see it and close it first.
    if d.app().over.is_some() { d.p.key(rune::Key::Escape); d.p.wait(0.3); }
    assert!(d.app().over.is_none(), "nothing is over the note");
    d.p.rt.update(|s, _| { let b = s.doc.blocks().last().unwrap(); let (id, end) = (b.id, b.edit.text.len()); s.doc.caret(id, end) });
    d.p.typed(words);
    d.p.wait(0.6);
}

pub fn with(titles: &[&str]) -> App {
    let notes = titles.iter().map(|t| vec![Data::new(Kind::Title, *t), text(&format!("words of {t}"))]).collect();
    App::new(Box::new(filled(Sqlite::in_memory().unwrap(), notes)))
}

pub fn personal(d: &Device) -> i64 { d.app().me().unwrap().personal().unwrap() }

/// Ana with these notes in Personal, and Mallory, who has an account and works with whoever has the server.
pub fn two(name: &str, notes: &[&str]) -> Option<(Server, Device, Device)> {
    let s = Server::start(name)?;
    let mut a = Device::of(&s, with(notes));
    a.sign_in(&s.pays("ana@example.com"));
    let mut m = Device::new(&s);
    m.sign_in(&s.pays("mallory@example.com"));
    until(&mut [&mut a, &mut m], "both are there", |d| d.iter().all(|d| d.done()));
    Some((s, a, m))
}

/// A space of Ana with Mallory in it, who she let in herself.
pub fn shared(a: &mut Device, m: &mut Device) -> i64 {
    let id = a.p.rt.state.add_space("Studio") as i64;
    until(&mut [a], "it is there", |d| d[0].done() && d[0].app().me().unwrap().space(id).is_some());
    a.invites(What::Space(id as u64), Level::Edit, "mallory@example.com");
    until(&mut [m], "the invitation came", |d| !d[0].app().me().unwrap().invites.is_empty());
    let i = m.app().me().unwrap().invites[0].id;
    m.joins(i);
    until(&mut [a, m], "both are in it", |d| d.iter().all(|d| d.done()) && d[0].app().me().unwrap().space(id).is_some_and(|x| x.people.len() == 2));
    id
}

pub fn who(s: &Server, email: &str) -> String { s.sql(&format!("SELECT id FROM users WHERE email = '{email}'")) }

pub fn safe(t: &mut Thief, s: &Server, m: Option<&Device>, words: &[&str]) {
    if let Some(m) = m { t.takes(m) }
    let all = t.reads(s);
    for w in words { assert!(!all.contains(w), "they read “{w}”") }
    if let Some(m) = m { for w in words { assert!(!m.all().concat().contains(w), "“{w}” is on Mallory’s screen") } }
}
