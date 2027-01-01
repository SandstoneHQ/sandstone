//! Workspaces of every size, with one person on two devices up to a crowd that reads while others write, and everything that can
//! happen to a connection. Afterwards all devices and a new one have the same, nothing is lost, and the server holds nothing it can read.
//!
//! `cargo test` plays a few. `PART=0 PARTS=1` plays all, and `CASE=thousands/pair/breaks` those with these words in their name. Each says
//! how long it took. One at a time (`SIDE=1`) is needed for numbers to compare.
mod common;
#[path = "common/server.rs"]
mod server;

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::*;
use sandstone::apps::canvas::{Canvas, Thing};
use sandstone::app::App;
use sandstone::doc::{Data, Doc, Kind, new_id};
use sandstone::spaces::Space;
use sandstone::store::{Folder, Head, Save, Sqlite, Store};
use sandstone::sync;
use sandstone::sync::line::Now;
use sandstone::sync::wire::Role;
use server::*;

/// Notes, lines in each, folders in each other, canvases with this many things.
const SIZES: [(&str, usize, usize, usize, usize); 8] = [
    ("empty", 0, 0, 0, 0), ("one", 1, 1, 0, 0), ("fifty", 50, 5, 3, 10), ("hundreds", 500, 4, 5, 50), ("thousands", 3000, 3, 8, 50),
    ("tens-of-thousands", 20_000, 2, 8, 0), ("long", 4, 4000, 1, 2500), ("deep", 60, 2, 30, 0),
];
/// Devices of Ana, other people, and those of them who only read.
const PEOPLE: [(&str, usize, usize, usize); 5] = [("two-devices", 2, 0, 0), ("four-devices", 4, 0, 0), ("pair", 2, 1, 0), ("team", 2, 5, 1), ("crowd", 2, 20, 17)];
const WHEN: [&str; 7] = ["there", "long-away", "breaks", "restart", "new-device", "removed", "killed"];

/// In every note, so that it is somewhere on the server when anything there can be read.
const SECRET: &str = "quagmire";

fn store(at: Option<&std::path::Path>, notes: usize, lines: usize, deep: usize, things: usize) -> (Sqlite, u64) {
    let mut s = at.map_or_else(|| Sqlite::in_memory().unwrap(), |p| Sqlite::open(p).unwrap());
    let studio = new_id();
    s.put_space(&Space { id: studio, name: format!("Studio {SECRET}"), pos: 1.0, look: String::new(), within: None }).unwrap();
    let mut folders: Vec<u64> = Vec::new();
    for i in 0..deep {
        let id = new_id();
        s.put_folder(&Folder { id, name: format!("Folder {SECRET} {i}"), space: Some(studio), parent: folders.last().copied(), pos: i as f64, color: None, columns: None, section: false, project: None, due: None, templates: false }).unwrap();
        folders.push(id);
    }
    let all: Vec<Save> = (0..notes).map(|i| {
        let mut d = Doc::new(std::iter::once(Data::new(Kind::Title, format!("Note {i} {SECRET}"))).chain((0..lines).map(|l| text(&format!("Line {l} of {i}, {SECRET}")))).collect());
        let folder = (deep > 0).then(|| folders[i % deep]);
        let head = Head { id: new_id(), title: d.title().into(), preview: d.preview(), created: i as i64, edited: i as i64, folder, space: Some(studio), ..Head::default() };
        Save { head, changes: d.take_changes() }
    }).collect();
    s.save_all(&all).unwrap();
    if things > 0 {
        let c = Canvas { id: new_id(), name: format!("Map {SECRET}"), space: Some(studio), pos: 1.0, ..Default::default() };
        s.put_canvas(&c).unwrap();
        let all: Vec<Thing> = (0..things).map(|i| Thing::read(new_id(), i as f64, &format!(r#"{{"is":"card","x":{},"y":{},"w":220,"words":"{SECRET} {i}","hue":"violet"}}"#, i % 50 * 240, i / 50 * 90)).unwrap()).collect();
        s.put_things(c.id, &all, &[]).unwrap();
    }
    (s, studio)
}

/// Like `until`, with as long as this size may take, and a few words when it takes longer.
fn soon(name: &str, all: &mut [&mut Device], secs: u64, what: &str, f: impl Fn(&[&mut Device]) -> bool) -> Duration {
    let (began, tell) = (Instant::now(), std::env::var("TELL").is_ok());
    let mut said = began;
    loop {
        all.iter_mut().for_each(|d| d.step());
        if f(all) { return began.elapsed() }
        if tell && said.elapsed() > Duration::from_secs(3) {
            said = Instant::now();
            for (k, d) in all.iter().enumerate() {
                let left = d.app().saver.hand().with(|x| { let (db, state) = x.sync().unwrap(); Ok((state.left(db)?, db.query_row("SELECT count(*), coalesce(min(n), 0) FROM came", [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))).unwrap(), db.query_row("SELECT group_concat(space || ':' || seq) FROM reached", [], |r| r.get::<_, Option<String>>(0)).unwrap())) });
                println!("TELL {name} {k} {what} {:?} {left:?} trouble {:?}", d.app().sync.now, d.app().sync.trouble);
            }
        }
        if began.elapsed() > Duration::from_secs(secs) {
            let each: Vec<_> = all.iter().map(|d| {
                let s = d.app();
                let left = s.saver.hand().with(|x| { let (db, state) = x.sync().unwrap(); Ok((state.left(db)?, state.has_news(db)?, sync::keys::waits(db)?)) });
                format!("{:?} left, news, keys: {left:?} trouble {:?} {:?} spaces {} folders {} notes {} canvases {}", s.sync.now, s.sync.trouble, s.trouble, s.spaces.len(), s.folders.len(), s.notes.len(), s.apps.canvas.all.len())
            }).collect();
            panic!("{name}: waited {secs} s until {what}\n  {}", each.join("\n  "));
        }
        std::thread::sleep(Duration::from_millis(3));
    }
}

/// Changes many notes and their places, adds some and removes some. Gives the words that have to be there in the end.
fn work(d: &mut Device, studio: u64, who: usize, of: usize, most: usize) -> Vec<String> {
    let mine: Vec<u64> = { let mut n: Vec<_> = d.app().notes.iter().filter(|h| h.space == Some(studio)).map(|h| h.id).collect(); n.sort_unstable(); n.into_iter().skip(who).step_by(of).take(most).collect() };
    let folders: Vec<u64> = d.app().folders.iter().map(|f| f.id).collect();
    for (k, id) in mine.iter().enumerate() {
        match k % 4 {
            0 => d.p.rt.state.add_tag(*id, &format!("tag{who}")),
            1 if !folders.is_empty() => { let (id, to) = (*id, folders[k % folders.len()]); d.p.rt.update(move |s, tx| s.move_note(id, Some(to), tx)) }
            2 if k % 12 == 2 => { let id = *id; d.p.rt.update(move |s, tx| s.trash(id, tx)) }
            _ => {}
        }
    }
    d.p.rt.update(move |s, tx| { s.enter(sandstone::spaces::Within::Only(Some(studio))); s.new_note(tx) });
    let words = format!("written by {who} {SECRET}");
    d.p.typed(&words);
    let id = d.app().open.as_ref().unwrap().id;
    d.p.wait(0.6);
    // The same note for all of them, so that they write in it at once.
    let mut out = vec![words];
    if let Some(all) = d.app().notes.iter().filter(|h| h.space == Some(studio) && h.trashed.is_none() && h.id != id && h.title.starts_with("Note ")).map(|h| h.id).min() {
        d.p.rt.update(move |s, _| s.open_note(all));
        soon("open", &mut [d], 30, "the note is open", |d| d[0].app().open.as_ref().is_some_and(|h| h.id == all));
        let end = d.app().doc.blocks().get(1).map(|b| (b.id, b.edit.text.len())).unwrap();
        d.p.rt.state.doc.caret(end.0, end.1);
        d.step();
        let words = format!(" and{who}too");
        d.p.typed(&words);
        let there = |d: &Device| d.app().doc.blocks().iter().any(|b| b.edit.text.contains(&words));
        assert!(there(d), "the letters went nowhere: open {:?} focus {:?} over {}", d.app().open.as_ref().map(|h| h.id), d.app().doc.focus(), d.app().over.is_some());
        d.p.wait(0.6);
        assert!(there(d), "{who} wrote it, and it went away again on their own device");
        out.push(words);
    }
    out
}

/// What is in this space, on a device.
fn has(d: &Device, studio: u64) -> BTreeSet<String> {
    let s = d.app();
    let mut out: BTreeSet<String> = s.notes.iter().filter(|h| h.space == Some(studio)).map(|h| {
        let mut rows = s.saver.hand().load(h.id).unwrap();
        rows.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.id.cmp(&b.0.id)));
        format!("{} {} {:?} {:?} {} {}", h.id, h.title, h.folder, h.tags, h.trashed.is_some(), rows.iter().map(|r| r.0.text.to_string()).collect::<Vec<_>>().join("\n"))
    }).collect();
    out.extend(s.folders.iter().filter(|f| f.space == Some(studio)).map(|f| format!("folder {} {} {:?}", f.id, f.name, f.parent)));
    out.extend(s.apps.canvas.all.iter().filter(|c| c.space == Some(studio)).map(|c| { let id = c.id; format!("canvas {} {}", c.name, s.saver.hand().with(move |x| x.things(id)).unwrap().iter().map(|t| t.write().to_string()).collect::<BTreeSet<_>>().into_iter().collect::<Vec<_>>().join(" ")) }));
    out
}

fn play(name: &str, [size, people, when]: [&str; 3]) -> String {
    let &(_, notes, lines, deep, things) = SIZES.iter().find(|x| x.0 == size).unwrap();
    let &(_, own, others, read) = PEOPLE.iter().find(|x| x.0 == people).unwrap();
    let secs = 60 + notes as u64 / 40 + lines as u64 / 40;
    let mut s = Server::start(&format!("m-{}", name.replace('/', "-"))).unwrap();
    let ways: Vec<Way> = (0..own + others).map(|_| Way::to(&s.url)).collect();
    let file = s.dir.join("second.notes");
    let (db, studio) = store(None, notes, lines, deep, things);
    let ana = s.meets("ana@example.com");
    let began = Instant::now();
    let mut a = Device::at(&ways[0].url, App::new(Box::new(db)));
    a.sign_in(&ana);
    let sent = soon(name, &mut [&mut a], secs, "all is sent", |d| d[0].done());
    let mut all = vec![a];
    for w in &ways[1..own] {
        let k = all.len();
        let app = if k == 1 && when == "killed" { App::at(&file) } else { App::new(Box::new(Sqlite::in_memory().unwrap())) };
        let mut d = Device::at(&w.url, app);
        d.sign_in(&s.again("ana@example.com"));
        all.push(d);
    }
    for (k, w) in ways[own..].iter().enumerate() {
        let email = format!("bo{k}@example.com");
        let mut d = Device::at(&w.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
        d.sign_in(&s.meets(&email));
        all[0].invites(What::Space(studio), Level::Edit, &email);
        let (first, _) = all.split_at_mut(1);
        soon(name, &mut [&mut first[0], &mut d], 60, "they are asked", |d| d[1].app().me().is_some_and(|m| !m.invites.is_empty()));
        d.joins(d.app().me().unwrap().invites[0].id);
        all.push(d);
    }
    let whole = |d: &Device| d.done() && d.app().notes.iter().filter(|h| h.space == Some(studio)).count() == notes && d.app().folders.len() == deep && d.app().spaces.len() == 1;
    let came = soon(name, &mut all.iter_mut().collect::<Vec<_>>(), secs * 2, "everybody has all of it", |d| d.iter().all(|d| whole(d)));

    // Whoever only reads has a note open and looks at it.
    let writers = own + others - read;
    let most = (notes / 5).min(200);
    let gone = when == "removed" && others > 0;
    let mut words = Vec::new();
    let again = |d: &mut Device| sync::start(&mut d.p.rt.state, Arc::new(|| {}));
    let writing = Instant::now();
    let left_out = all.len() - 1;
    match when {
        "long-away" | "killed" => {
            ways[1].shut();
            soon(name, &mut [&mut all[1]], 30, "it is away", |d| d[0].app().sync.now == Now::Offline);
            for k in 0..writers { words.extend(work(&mut all[k], studio, k, writers, most)); }
            let mut there: Vec<_> = all.iter_mut().enumerate().filter(|(k, _)| *k != 1).map(|x| x.1).collect();
            soon(name, &mut there, secs, "the others are done", |d| d.iter().all(|d| d.done()));
            if when == "killed" {
                soon(name, &mut [&mut all[1]], 30, "it is on the disk", |d| d[0].app().saver.settle(Duration::from_secs(60)));
                let (url, secret) = (all[1].url.clone(), all[1].secret.clone());
                all[1] = Device::at(&s.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
                all[1] = Device::at(&url, App::at(&file));
                all[1].secret = secret;
            }
            ways[1].open();
            again(&mut all[1]);
        }
        "breaks" => for k in 0..writers {
            words.extend(work(&mut all[k], studio, k, writers, most));
            // One after the other loses its line in the middle of something, for a moment.
            for (j, w) in ways.iter().enumerate() {
                if (j + k) % 3 == 0 { w.shut() }
            }
            for _ in 0..10 { all.iter_mut().for_each(|d| d.step()); std::thread::sleep(Duration::from_millis(5)) }
            ways.iter().for_each(Way::open);
            all.iter_mut().for_each(again);
            for _ in 0..k * 7 % 30 { all.iter_mut().for_each(|d| d.step()); std::thread::sleep(Duration::from_millis(3)) }
        },
        "restart" => {
            for k in 0..writers {
                words.extend(work(&mut all[k], studio, k, writers, most));
                if k == writers / 2 { s.down() }
            }
            for _ in 0..20 { all.iter_mut().for_each(|d| d.step()); std::thread::sleep(Duration::from_millis(5)) }
            s.back();
            all.iter_mut().for_each(again);
        }
        _ => {
            if when == "new-device" {
                let mut d = Device::at(&s.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
                d.sign_in(&s.again("ana@example.com"));
                all.push(d);
            }
            for k in 0..writers {
                // Who is removed writes too, until it happens.
                let w = work(&mut all[k], studio, k, writers, most);
                if !gone || k != left_out { words.extend(w) }
                all.iter_mut().for_each(|d| d.step());
                if gone && k == writers / 2 {
                    let person = all[left_out].app().me().unwrap().id;
                    all[0].p.rt.update(move |s, _| sandstone::share::remove(s, studio, person));
                }
            }
        }
    }
    if gone {
        soon(name, &mut all.iter_mut().collect::<Vec<_>>(), secs, "they are out", |d| d[left_out].app().spaces.is_empty() && d[left_out].done());
        assert!(all[left_out].app().notes.iter().all(|h| h.space.is_none()), "{name}: they still have some of it");
        all.remove(left_out);
    }
    let still = soon(name, &mut all.iter_mut().collect::<Vec<_>>(), secs * 2, "all are done", |d| d.iter().all(|d| d.done()));
    // Everybody is done, and what somebody sent a moment ago may still be on its way to the others.
    let mut same = false;
    let end = Instant::now() + Duration::from_secs(secs);
    while !same {
        let first = has(&all[0], studio);
        same = all.iter().all(|d| d.done()) && all[1..].iter().all(|d| has(d, studio) == first);
        if !same && Instant::now() > end {
            let far: Vec<String> = all[1..].iter().enumerate().flat_map(|(k, d)| { let h = has(d, studio); h.symmetric_difference(&first).map(|x| format!("{}: {}", k + 1, x.chars().take(160).collect::<String>().replace('\n', " / "))).take(4).collect::<Vec<_>>() }).collect();
            panic!("{name}: not the same after {secs} s\n  {}", far.join("\n  "));
        }
        for _ in 0..5 { all.iter_mut().for_each(|d| d.step()); std::thread::sleep(Duration::from_millis(3)) }
    }
    let wrote = writing.elapsed();
    let all_of_it = has(&all[0], studio).into_iter().collect::<String>();
    for w in words.iter().filter(|w| w.starts_with("written")) { assert_eq!(all_of_it.matches(w.as_str()).count(), 2, "{name}: \u{201c}{w}\u{201d} isn\u{2019}t there once") }
    // These were typed at the end of the same line at the same moment, so letters of one can be between those of another. None is missing.
    let same: Vec<&String> = words.iter().filter(|w| !w.starts_with("written")).collect();
    if !same.is_empty() {
        let line = all_of_it.lines().filter(|l| l.contains("Line 0 of ")).max_by_key(|l| l.len()).unwrap();
        let line = &line[line.find("Line 0 of ").unwrap()..];
        let begin = line.find(SECRET).unwrap() + SECRET.len();
        for w in &same {
            let mut rest = line[begin..].chars();
            assert!(w.chars().all(|c| rest.any(|x| x == c)), "{name}: letters of \u{201c}{w}\u{201d} are missing in \u{201c}{line}\u{201d}");
        }
        assert!(line.len() - begin >= same.iter().map(|w| w.len()).sum(), "{name}: letters are missing in \u{201c}{line}\u{201d}");
    }
    let mut z = Device::at(&s.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    z.sign_in(&s.again("ana@example.com"));
    let (first, _) = all.split_at_mut(1);
    let new = soon(name, &mut [&mut first[0], &mut z], secs * 2, "a new device has it", |d| d.iter().all(|d| d.done()) && d[1].app().notes.len() == d[0].app().notes.len());
    assert!(has(&z, studio) == has(&all[0], studio), "{name}: a new device has something else");
    assert!(all.iter().chain([&z]).all(|d| d.app().trouble.is_none() && d.app().sync.trouble.is_none()), "{name}: somebody is told of trouble");
    assert_eq!(all[0].app().me().unwrap().spaces.iter().filter(|x| x.role == Role::Owner).count(), 2);
    // As text, and as bytes the way Postgres writes them down.
    let dump = s.dump();
    let bytes: String = SECRET.bytes().map(|b| format!("{b:02x}")).collect();
    assert!(!dump.contains(SECRET) && !dump.contains(&bytes), "{name}: the server can read it");
    let ms = |d: Duration| d.as_millis();
    format!("{name:44} sent {:>6} ms   all have it {:>6} ms   changes {:>6} ms (settled {:>5} ms)   new device {:>6} ms   whole {:>4} s", ms(sent), ms(came), ms(wrote), ms(still), ms(new), began.elapsed().as_secs())
}

#[test]
fn every_size_with_everybody_and_every_connection() {
    let only = std::env::var("CASE").unwrap_or_default();
    let part = |name: &str, or: usize| std::env::var(name).ok().and_then(|x| x.parse::<usize>().ok()).unwrap_or(or);
    let mut cases = Vec::new();
    for (size, notes, ..) in SIZES {
        for (people, _, others, _) in PEOPLE {
            for when in WHEN {
                if when == "removed" && others == 0 || notes > 10_000 && others > 1 { continue }
                let name = format!("{size}/{people}/{when}");
                if only.split('/').all(|w| w.is_empty() || name.split('/').any(|x| x == w)) { cases.push((name, [size, people, when], notes)) }
            }
        }
    }
    // A few of the small ones, unless somebody says otherwise.
    let (k, of) = if only.is_empty() { (part("PART", 0), part("PARTS", 24)) } else { (0, 1) };
    if of > 1 { cases.retain(|c| c.2 <= 500) }
    let mut cases: Vec<_> = cases.into_iter().enumerate().filter(|(i, _)| i % of == k % of).map(|x| x.1).collect();
    // The large ones first, so that none of them is alone at the end.
    cases.sort_by_key(|c| std::cmp::Reverse(c.2));
    if Server::start("matrix").is_none() { return }
    let (next, failed) = (AtomicUsize::new(0), std::sync::Mutex::new(Vec::new()));
    std::thread::scope(|t| for _ in 0..part("SIDE", 6).min(cases.len()) {
        t.spawn(|| loop {
            let Some((name, case, _)) = cases.get(next.fetch_add(1, Ordering::SeqCst)) else { return };
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| play(name, *case))) {
                Ok(says) => println!("{says}"),
                Err(e) => failed.lock().unwrap().push(e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|x| x.to_string())).unwrap_or_else(|| name.clone())),
            }
        });
    });
    let most = std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find(|l| l.starts_with("VmHWM")).map(|l| l[6..].trim().to_owned())).unwrap_or_default();
    println!("{} cases, {most} of memory at most", cases.len());
    let failed = failed.into_inner().unwrap();
    assert!(failed.is_empty(), "{} of {} went wrong\n{}", failed.len(), cases.len(), failed.join("\n"));
}
