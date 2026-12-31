//! What the owner of a space decides: who is in it, what each of them may do, and folders that only some of them see.
mod common;
#[path = "common/server.rs"]
mod server;
#[path = "common/thief.rs"]
mod thief;

use common::*;
use rune_json::json;
use sandstone::share::{self, What};
use sandstone::spaces::Within;
use sandstone::store::Sqlite;
use sandstone::app::App;
use sandstone::sync::wire::Level;
use server::*;
use thief::*;

fn has(d: &Device, title: &str) -> bool { d.app().notes.iter().any(|h| h.title == title && h.trashed.is_none()) }
fn folder(d: &Device, name: &str) -> Option<u64> { d.app().folders.iter().find(|f| f.name == name).map(|f| f.id) }
fn reads(d: &Device, words: &str) -> bool { d.all().concat().contains(words) }
fn me(d: &Device) -> i64 { d.app().me().unwrap().id }
fn there(d: &Device, key: &str) -> bool { d.p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting) }
fn is_in(d: &Device, space: u64) -> bool { d.app().me().unwrap().space(space as i64).is_some() }

/// Ana has Studio, and Bo and Cy are members of it. A folder called Bids with a note called Plan is there for everybody.
fn studio(name: &str) -> Option<(Server, Device, Device, Device, u64)> {
    let s = Server::start(name)?;
    let mut all: Vec<Device> = ["ana", "bo", "cy"].iter().map(|who| {
        let mut d = Device::of(&s, with(&[&format!("Diary of {who}")]));
        d.sign_in(&s.pays(&format!("{who}@example.com")));
        d
    }).collect();
    let (mut c, mut b, mut a) = (all.pop()?, all.pop()?, all.pop()?);
    let id = a.p.rt.state.add_space("Studio");
    until(&mut [&mut a], "it is there", |d| d[0].done() && is_in(d[0], id));
    for (d, who) in [(&mut b, "bo@example.com"), (&mut c, "cy@example.com")] {
        a.invites(What::Space(id), Level::Edit, who);
        until(&mut [d], "the invitation came", |d| !d[0].app().me().unwrap().invites.is_empty());
        let i = d.app().me().unwrap().invites[0].id;
        d.joins(i);
    }
    let bids = a.p.rt.state.add_folder_to("Bids", None, Some(id));
    adds(&mut a, id as i64, "Plan\nof the company");
    let plan = id_of(&a, "Plan");
    a.p.rt.update(move |s, tx| s.move_note_to(plan, Some(id), Some(bids), tx));
    until(&mut [&mut a, &mut b, &mut c], "everybody has it", |d| d.iter().all(|d| d.done() && has(d, "Plan") && folder(d, "Bids").is_some()));
    Some((s, a, b, c, id))
}

/// A new private folder with one note in it.
fn numbers(a: &mut Device, id: u64) -> u64 {
    let f = a.p.rt.state.add_private("Ledger", Some(id)).unwrap();
    let x = a.app().folder(f).unwrap().space.unwrap();
    adds(a, id as i64, "Revenue\ngiraffe 48000");
    let n = id_of(a, "Revenue");
    a.p.rt.update(move |s, tx| s.move_note_to(n, Some(x), Some(f), tx));
    until(&mut [a], "it is on the server", |d| d[0].done() && is_in(d[0], x));
    x
}

fn lets_in(a: &mut Device, x: u64, who: &str, level: Level) { a.invites(What::Space(x), level, who); }

/// Nobody hears of a private folder until the owner lets them in, and then it is just there.
#[test]
fn only_who_is_let_in_knows_of_it() {
    let Some((s, mut a, mut b, mut c, id)) = studio("private") else { return };
    let x = numbers(&mut a, id);
    go_on(&mut [&mut a, &mut b, &mut c], 1.0);
    for d in [&b, &c] {
        assert!(!has(d, "Revenue") && folder(d, "Ledger").is_none() && d.app().private.is_empty());
        let said = rune_json::to_string(&d.ask("GET", "/me", None).unwrap()).unwrap();
        assert!(!said.contains(&x.to_string()), "our server doesn’t say that there is one");
    }
    let all = s.dump();
    for w in ["giraffe", "Ledger"] { assert!(!all.contains(w), "{}", all.lines().find(|l| l.contains(w)).unwrap()) }
    // Bo has it without a question, in its place among the folders of Studio.
    lets_in(&mut a, x, "bo@example.com", Level::Edit);
    until(&mut [&mut a, &mut b, &mut c], "Bo has it", |d| has(d[1], "Revenue") && folder(d[1], "Ledger").is_some() && d[1].done());
    assert!(share::asked(b.app()).next().is_none() && b.says("added you to Ledger"));
    assert!(b.app().spaces.len() == 1 && b.app().around(Some(x)) == Some(id) && b.app().is_private(Some(x)));
    writes(&mut b, "Revenue", " okapi");
    until(&mut [&mut a, &mut b, &mut c], "Ana reads it", |d| reads(d[0], "okapi"));
    assert!(!has(&c, "Revenue") && !c.app().is_private(Some(x)));
    assert!(!Thief::with(&c).reads(&s).contains("giraffe"), "Cy’s keys don’t open it");
    // Out again: it is gone, and what is written from then on is closed for them.
    let bo = me(&b);
    a.p.rt.update(move |s, _| share::remove(s, x, bo));
    until(&mut [&mut a, &mut b, &mut c], "Bo has it no more", |d| !has(d[1], "Revenue") && folder(d[1], "Ledger").is_none() && d[1].app().private.is_empty());
    until(&mut [&mut a], "it is done", |d| d[0].done());
    let mut t = Thief::with(&b);
    writes(&mut a, "Revenue", " heron");
    until(&mut [&mut a], "it is sent", |d| d[0].done());
    assert!(!t.reads(&s).contains("heron"));
    assert!(has(&b, "Plan"), "they are still in Studio");
}

/// A folder that everybody has becomes private, by its menu, and is opened again.
#[test]
fn a_folder_becomes_private_and_is_opened_again() {
    let Some((_s, mut a, mut b, mut c, id)) = studio("hidden") else { return };
    let bids = folder(&a, "Bids").unwrap();
    for (d, may) in [(&mut a, true), (&mut b, false)] {
        let f = folder(d, "Bids").unwrap();
        d.p.rt.update(move |s, tx| sandstone::popup::open(s, sandstone::popup::Menu::Folder { id: f, at: sandstone::popup::At::Key(format!("folder{f:x}")) }, tx));
        d.p.wait(0.2);
        assert_eq!(there(d, "m-hide"), may);
    }
    b.p.key(rune::Key::Escape);
    a.p.click("m-hide");
    assert!(a.says("Only you can open Bids now"));
    until(&mut [&mut a, &mut b, &mut c], "the others have it no more", |d| d[0].done() && d[1..].iter().all(|d| !has(d, "Plan") && folder(d, "Bids").is_none()));
    assert!(has(&a, "Plan") && b.app().notes.iter().all(|h| h.title != "Plan"), "not in their Trash either");
    a.p.rt.update(move |s, tx| s.undo_toast(tx));
    until(&mut [&mut a, &mut b, &mut c], "taken back, they have it", |d| d.iter().all(|d| d.done() && has(d, "Plan") && folder(d, "Bids").is_some()));
    a.p.rt.update(move |s, tx| { s.make_private(bids, tx); });
    until(&mut [&mut a, &mut b, &mut c], "it is gone again", |d| d[0].done() && d[1..].iter().all(|d| !has(d, "Plan")));
    // Opening asks first, because nobody can take back what others have read.
    a.p.rt.update(move |s, tx| sandstone::popup::open(s, sandstone::popup::Menu::Folder { id: bids, at: sandstone::popup::At::Key(format!("folder{bids:x}")) }, tx));
    a.p.wait(0.2);
    a.p.click("m-unhide");
    a.p.wait(0.2);
    assert!(a.says("Open Bids to everybody?") && a.says("The 2 other people in Studio"));
    a.p.click("m-unhide-yes");
    until(&mut [&mut a, &mut b, &mut c], "everybody has it", |d| d.iter().all(|d| d.done() && has(d, "Plan")));
    assert_eq!(a.app().folder(bids).unwrap().space, Some(id));
}

/// Whoever leaves the space or is taken out of it is out of its private folders, with another key for each.
#[test]
fn out_of_the_space_is_out_of_its_private_folders() {
    let Some((s, mut a, mut b, mut c, id)) = studio("outofall") else { return };
    let x = numbers(&mut a, id);
    lets_in(&mut a, x, "bo@example.com", Level::Edit);
    lets_in(&mut a, x, "cy@example.com", Level::Read);
    until(&mut [&mut a, &mut b, &mut c], "both have it", |d| has(d[1], "Revenue") && has(d[2], "Revenue"));
    let (bo, mut t) = (me(&b), Thief::with(&b));
    a.p.rt.update(move |s, _| share::remove(s, id, bo));
    until(&mut [&mut a, &mut b, &mut c], "Bo is out of both", |d| !has(d[1], "Revenue") && !has(d[1], "Plan") && d[1].app().private.is_empty() && d[1].app().spaces.is_empty() && d[0].done());
    writes(&mut a, "Revenue", " heron");
    until(&mut [&mut a, &mut b, &mut c], "Cy reads on", |d| reads(d[2], "heron"));
    until(&mut [&mut a], "it is sent", |d| d[0].done());
    assert!(!t.reads(&s).contains("heron"), "Bo’s keys don’t open what is new");
    // Cy goes by themselves.
    let mut t = Thief::with(&c);
    c.p.rt.update(move |s, tx| share::leave(s, id, tx));
    until(&mut [&mut a, &mut c], "Cy is out", |d| !has(d[1], "Revenue") && d[1].app().private.is_empty());
    until(&mut [&mut a], "a new key is there", |d| d[0].done());
    writes(&mut a, "Revenue", " ibis");
    until(&mut [&mut a], "it is sent", |d| d[0].done());
    assert!(!t.reads(&s).contains("ibis"));
    assert!(has(&b, "Diary of bo") && has(&c, "Diary of cy"));
}

/// Bo writes on a train in a folder that becomes private meanwhile.
#[test]
fn it_becomes_private_while_somebody_writes_in_it() {
    let Some((s, mut a, mut b, mut c, id)) = studio("meanwhile") else { return };
    let way = Way::to(&s.url);
    let mut o = Device::at(&way.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    o.sign_in(&s.again("bo@example.com"));
    until(&mut [&mut a, &mut b, &mut o], "their other device has it", |d| has(d[2], "Plan"));
    way.shut();
    writes(&mut o, "Plan", " okapi");
    let bids = folder(&o, "Bids").unwrap();
    adds(&mut o, id as i64, "Trains\nzebra");
    let n = id_of(&o, "Trains");
    o.p.rt.update(move |s, tx| s.move_note_to(n, Some(id), Some(bids), tx));
    a.p.rt.update(move |s, tx| { s.make_private(bids, tx); });
    until(&mut [&mut a, &mut b, &mut c], "it is private", |d| d[0].done() && !has(d[1], "Plan"));
    way.open();
    sandstone::sync::start(&mut o.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut a, &mut b, &mut c, &mut o], "they are done", |d| d.iter().all(|d| d.done()) && folder(d[3], "Bids").is_none());
    go_on(&mut [&mut a, &mut b, &mut c, &mut o], 1.0);
    // The note that is only theirs is not lost, and what they wrote in the other is in their own notes. Nothing of it comes out in Studio.
    assert!(has(&o, "Trains") && reads(&o, "zebra") && reads(&o, "okapi"));
    assert!(o.app().notes.iter().filter(|h| h.title == "Plan").all(|h| h.space.is_none() && h.id != id_of(&a, "Plan")));
    assert!(!has(&c, "Plan") && !reads(&c, "okapi") && !reads(&a, "okapi"));
}

/// Both of Ana's devices make the same folder private at the same time, away from each other.
#[test]
fn both_devices_make_it_private_at_once() {
    let Some((s, mut a, mut b, mut c, id)) = studio("twice") else { return };
    let way = Way::to(&s.url);
    let mut a2 = Device::at(&way.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    a2.sign_in(&s.again("ana@example.com"));
    until(&mut [&mut a, &mut a2], "both have it", |d| has(d[1], "Plan") && d[1].done());
    way.shut();
    let bids = folder(&a, "Bids").unwrap();
    for d in [&mut a, &mut a2] { d.p.rt.update(move |s, tx| { s.make_private(bids, tx); }); }
    adds(&mut a2, id as i64, "Late\nzebra");
    let (n, x) = (id_of(&a2, "Late"), a2.app().folder(bids).unwrap().space);
    a2.p.rt.update(move |s, tx| s.move_note_to(n, x, Some(bids), tx));
    until(&mut [&mut a, &mut b, &mut c], "the first is done", |d| d[0].done() && !has(d[1], "Plan"));
    way.open();
    sandstone::sync::start(&mut a2.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut a, &mut a2, &mut b, &mut c], "all are done", |d| d.iter().all(|d| d.done()) && has(d[0], "Late"));
    // It stands there once. The one that nothing is in goes after a minute.
    for d in [&mut a, &mut a2] { d.p.wait(80.0); }
    until(&mut [&mut a, &mut a2, &mut b, &mut c], "one is left", |d| d[..2].iter().all(|d| d.app().private.len() == 1 && d.done()));
    same(&mut [&mut a, &mut a2]);
    assert!(a.app().folders.iter().filter(|f| f.name == "Bids").count() == 1 && ["Plan", "Late"].iter().all(|t| has(&a, t) && !has(&b, t) && !has(&c, t)));
}

/// A space and a private folder in it are made without a connection, before there is an account of anything.
#[test]
fn made_without_a_connection() {
    let Some(s) = Server::start("offlineprivate") else { return };
    let way = Way::to(&s.url);
    let mut a = Device::at(&way.url, with(&["Diary"]));
    a.sign_in(&s.pays("ana@example.com"));
    until(&mut [&mut a], "it is done", |d| d[0].done());
    way.shut();
    let id = a.p.rt.state.add_space("Studio");
    let f = a.p.rt.state.add_private("Ledger", Some(id)).unwrap();
    let x = a.app().folder(f).unwrap().space;
    adds(&mut a, id as i64, "Revenue\ngiraffe");
    let n = id_of(&a, "Revenue");
    a.p.rt.update(move |s, tx| s.move_note_to(n, x, Some(f), tx));
    way.open();
    sandstone::sync::start(&mut a.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut a], "it is sent", |d| d[0].done());
    let mut a2 = Device::new(&s);
    a2.sign_in(&s.again("ana@example.com"));
    until(&mut [&mut a, &mut a2], "the other one has all", |d| has(d[1], "Revenue") && d[1].done());
    same(&mut [&mut a, &mut a2]);
    assert!(a2.app().is_private(x) && a2.app().folder(f).unwrap().space == x);
}

/// The space is removed. What was in its private folder goes to Ana's own notes, and comes back with Undo.
#[test]
fn the_space_goes_and_what_was_private_stays_private() {
    let Some((_s, mut a, mut b, mut c, id)) = studio("spacegoes") else { return };
    let x = numbers(&mut a, id);
    lets_in(&mut a, x, "bo@example.com", Level::Edit);
    until(&mut [&mut a, &mut b, &mut c], "Bo has it", |d| has(d[1], "Revenue"));
    let team = a.p.rt.state.add_space("Team");
    until(&mut [&mut a], "another one is there", |d| d[0].done());
    a.p.rt.update(move |s, tx| s.remove_space(id, Some(team), tx));
    let at = |d: &Device, t: &str| d.app().notes.iter().find(|h| h.title == t).map(|h| h.space);
    assert_eq!((at(&a, "Plan"), at(&a, "Revenue")), (Some(Some(team)), Some(None)));
    assert!(a.app().private.is_empty());
    a.p.rt.update(move |s, tx| s.undo_toast(tx));
    assert_eq!((at(&a, "Plan"), at(&a, "Revenue")), (Some(Some(id)), Some(Some(x))));
    until(&mut [&mut a, &mut b, &mut c], "nothing happened", |d| d.iter().all(|d| d.done()) && has(d[1], "Revenue") && has(d[1], "Plan"));
    a.p.rt.update(move |s, tx| s.remove_space(id, Some(team), tx));
    a.p.wait(12.0);
    until(&mut [&mut a, &mut b, &mut c], "it is gone for the others", |d| d[0].done() && d[1..].iter().all(|d| !has(d, "Revenue") && !has(d, "Plan") && d.app().spaces.is_empty() && d.app().private.is_empty()));
    assert!(has(&a, "Revenue") && has(&a, "Plan"));
}

/// Studio goes to Bo. Bo has to be in every private folder first, and then those are Bo's too.
#[test]
fn another_owner() {
    let Some((_s, mut a, mut b, mut c, id)) = studio("newowner") else { return };
    let (x, bo) = (numbers(&mut a, id), me(&b));
    a.p.rt.update(move |s, tx| share::open_people(s, id, tx));
    a.p.rt.update(move |s, _| share::give(s, id, bo));
    go_on(&mut [&mut a, &mut b, &mut c], 1.0);
    assert!(a.app().owns(Some(id)), "it stays until Bo is in all of them");
    lets_in(&mut a, x, "bo@example.com", Level::Read);
    until(&mut [&mut a, &mut b, &mut c], "Bo has it", |d| has(d[1], "Revenue"));
    a.p.rt.update(move |s, _| share::give(s, id, bo));
    until(&mut [&mut a, &mut b, &mut c], "it is Bo’s", |d| !d[0].app().owns(Some(id)) && d[1].app().owns(Some(id)) && d[1].app().owns(Some(x)) && !d[0].app().owns(Some(x)));
    writes(&mut b, "Revenue", " okapi");
    until(&mut [&mut a, &mut b, &mut c], "Ana reads it", |d| reads(d[0], "okapi"));
    // Bo lets Cy in, without a question there.
    until(&mut [&mut a, &mut b, &mut c], "all is quiet", |d| d.iter().all(|d| d.done()));
    lets_in(&mut b, x, "cy@example.com", Level::Edit);
    until(&mut [&mut a, &mut b, &mut c], "Cy has it", |d| has(d[2], "Revenue"));
}

/// Who may only read or comment: nothing to press, and our server says no.
#[test]
fn what_each_member_may_do() {
    let Some((s, mut a, mut b, mut c, id)) = studio("levels") else { return };
    let (bo, plan) = (me(&b), id_of(&b, "Plan"));
    let may = |d: &Device| d.app().may_add(Some(id), None);
    assert!(may(&b));
    a.p.rt.update(move |s, tx| share::open_people(s, id, tx));
    until(&mut [&mut a], "the people are shown", |d| there(d[0], &format!("person{bo:x}")) || d[0].says("Can edit"));
    a.p.rt.update(move |s, _| share::set_can(s, id, bo, Level::Read));
    until(&mut [&mut a, &mut b, &mut c], "Bo reads", |d| !may(d[1]) && d[0].app().me().unwrap().space(id as i64).unwrap().people.iter().any(|p| p.id == bo && p.level == Level::Read));
    assert!(may(&c));
    // Typing does nothing there, and neither does the server when it is asked past the app.
    b.p.rt.state.open_note(plan);
    until(&mut [&mut b], "it is open", |d| d[0].app().open.as_ref().is_some_and(|h| h.id == plan));
    b.p.typed("xyzzy");
    b.p.wait(0.6);
    go_on(&mut [&mut a, &mut b, &mut c], 0.5);
    assert!(!reads(&a, "xyzzy") && !reads(&b, "xyzzy"));
    assert_eq!(b.ask("POST", &format!("/spaces/{id}/invites"), Some(&json!({ "email": "dee@example.com", "item": plan.to_string(), "level": "read", "box": "", "giver": "" }))).unwrap_err().code / 100, 4);
    // What others write still comes, and Bo's devices go on passing keys.
    writes(&mut c, "Plan", " okapi");
    until(&mut [&mut a, &mut b, &mut c], "Bo reads it", |d| reads(d[1], "okapi"));
    a.p.rt.update(move |s, _| share::set_can(s, id, bo, Level::Comment));
    until(&mut [&mut a, &mut b, &mut c], "Bo comments", |d| d[1].app().me().unwrap().space(id as i64).unwrap().level == Level::Comment);
    assert!(!may(&b));
    a.p.rt.update(move |s, _| share::set_can(s, id, bo, Level::Edit));
    until(&mut [&mut a, &mut b, &mut c], "Bo writes", |d| may(d[1]));
    writes(&mut b, "Plan", " heron");
    until(&mut [&mut a, &mut b, &mut c], "everybody reads it", |d| d.iter().all(|d| reads(d, "heron")));
    drop(s);
}

/// The level goes down while Bo writes on a train.
#[test]
fn a_level_goes_down_while_they_write() {
    let Some((s, mut a, mut b, mut c, id)) = studio("lowered") else { return };
    let bo = me(&b);
    let way = Way::to(&s.url);
    let mut o = Device::at(&way.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    o.sign_in(&s.again("bo@example.com"));
    until(&mut [&mut a, &mut b, &mut o], "their other device has it", |d| has(d[2], "Plan") && d[2].done());
    way.shut();
    writes(&mut o, "Plan", " okapi");
    assert!(reads(&o, "okapi"));
    adds(&mut o, id as i64, "Trains\nzebra");
    a.p.rt.update(move |s, _| share::set_can(s, id, bo, Level::Read));
    until(&mut [&mut a, &mut b, &mut c], "Bo reads", |d| !d[1].app().may_add(Some(id), None));
    way.open();
    sandstone::sync::start(&mut o.p.rt.state, std::sync::Arc::new(|| {}));
    // What they wrote is in their own notes, on both devices, and nothing waits. The note in Studio is as everybody has it.
    until(&mut [&mut a, &mut b, &mut c, &mut o], "it is in their own notes", |d| [&*d[1], &*d[3]].iter().all(|d| d.done() && d.app().notes.iter().filter(|h| h.space.is_none() && ["Plan", "Trains"].contains(&&*h.title)).count() == 2 && d.app().notes.iter().filter(|h| h.title == "Plan").count() == 2));
    same(&mut [&mut b, &mut o]);
    assert!(o.says("You can only read Studio now") && reads(&o, "okapi") && reads(&o, "zebra") && o.says("Synced"));
    for d in [&a, &c] { assert!(!reads(d, "zebra") && !reads(d, "okapi") && has(d, "Plan")); }
    writes(&mut a, "Plan", " heron");
    until(&mut [&mut a, &mut b, &mut c, &mut o], "what is new still comes", |d| reads(d[3], "heron"));
    a.p.rt.update(move |s, _| share::set_can(s, id, bo, Level::Edit));
    until(&mut [&mut a, &mut b, &mut c, &mut o], "they may write again", |d| d[3].app().may_add(Some(id), None));
    adds(&mut o, id as i64, "Again\nibis");
    until(&mut [&mut a, &mut b, &mut c, &mut o], "everybody has it", |d| d.iter().all(|d| has(d, "Again")));
}

/// Bo takes a folder with all that is in it to a space of their own on a train, and writes in it. By then they may only read where it was.
#[test]
fn a_folder_that_cant_be_taken_along_goes_back_whole() {
    let Some((s, mut a, mut b, _c, id)) = studio("whole") else { return };
    let made = std::rc::Rc::new(std::cell::Cell::new((0, 0)));
    let m = made.clone();
    a.p.rt.update(move |s, _| { let f = s.add_folder_to("Trips", None, Some(id)); m.set((f, s.add_folder_to("Maps", Some(f), Some(id)))) });
    let (trips, maps) = made.get();
    for title in ["Sea", "Hills"] { adds(&mut a, id as i64, &format!("{title}\nof the year")); }
    let (sea, hills) = (id_of(&a, "Sea"), id_of(&a, "Hills"));
    a.p.rt.update(move |s, tx| { s.move_note(sea, Some(trips), tx); s.move_note(hills, Some(maps), tx) });
    let way = Way::to(&s.url);
    let mut o = Device::at(&way.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    o.sign_in(&s.again("bo@example.com"));
    o.p.rt.state.add_space("Bo\u{2019}s own");
    let at = |d: &Device, note: u64| d.app().notes.iter().find(|h| h.id == note).map(|h| (h.space, h.folder));
    until(&mut [&mut a, &mut b, &mut o], "their other device has it", |d| at(d[2], hills) == Some((Some(id), Some(maps))) && at(d[2], sea) == Some((Some(id), Some(trips))) && d.iter().all(|d| d.done()));
    let (bo, own) = (me(&b), o.app().spaces.iter().find(|x| x.id != id).unwrap().id);
    way.shut();
    o.p.rt.update(move |s, tx| s.move_folder_to(trips, Some(own), None, None, tx));
    writes(&mut o, "Hills", " okapi");
    assert_eq!(at(&o, hills), Some((Some(own), Some(maps))));
    a.p.rt.update(move |s, _| share::set_can(s, id, bo, Level::Read));
    until(&mut [&mut a, &mut b], "Bo reads", |d| !d[1].app().may_add(Some(id), None));
    way.open();
    sandstone::sync::start(&mut o.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut a, &mut b, &mut o], "all of it is where it was, and what they wrote is theirs", |d| {
        d.iter().all(|d| d.done() && at(d, hills) == Some((Some(id), Some(maps))) && at(d, sea) == Some((Some(id), Some(trips)))) && d[1..].iter().all(|d| reads(d, "okapi"))
    });
    same(&mut [&mut b, &mut o]);
    assert!(!reads(&a, "okapi"));
}

/// The level goes down in the same moment as Bo types. The last letters aren't on the disk yet when this device hears of it.
#[test]
fn a_level_goes_down_between_two_letters() {
    let Some((_s, mut a, mut b, mut c, id)) = studio("letters") else { return };
    let bo = me(&b);
    until(&mut [&mut a, &mut b, &mut c], "all have it", |d| d.iter().all(|d| has(d, "Plan") && d.done()));
    writes(&mut b, "Plan", " gnu");
    until(&mut [&mut a, &mut b, &mut c], "all read it", |d| d.iter().all(|d| reads(d, "gnu") && d.done()));
    b.p.typed(" okapi");
    a.p.rt.update(move |s, _| share::set_can(s, id, bo, Level::Read));
    until(&mut [&mut a], "it went down", |d| d[0].app().shared(Some(id)).is_some_and(|x| x.people.iter().any(|p| p.id == bo && p.level == Level::Read)));
    // It is on its way to Bo's window, which stood still.
    std::thread::sleep(std::time::Duration::from_secs(1));
    assert!(b.app().doc.has_changes());
    until(&mut [&mut a, &mut b, &mut c], "the letters are in their own notes", |d| d[1].done() && d[1].app().notes.iter().filter(|h| h.title == "Plan").count() == 2);
    assert!(reads(&b, "okapi") && !reads(&a, "okapi") && !reads(&c, "okapi"));
    writes(&mut a, "Plan", " heron");
    until(&mut [&mut a, &mut b, &mut c], "what is new still comes", |d| d.iter().all(|d| reads(d, "heron") && d.done()));
}

/// Members see who is in the space, and only the owner asks others in.
#[test]
fn only_the_owner_asks_others_in() {
    let Some((_s, mut a, mut b, _c, id)) = studio("asks") else { return };
    for (d, may) in [(&mut a, true), (&mut b, false)] {
        d.p.rt.update(move |s, tx| share::open_people(s, id, tx));
        until(&mut [d], "the people are shown", |d| d[0].says("cy@example.com"));
        assert_eq!(there(d, "share-who"), may);
        assert_eq!(d.says("invites people here"), !may);
    }
    assert_eq!(b.ask("POST", &format!("/spaces/{id}/invites"), Some(&json!({ "email": "dee@example.com" }))).unwrap_err().code / 100, 4);
    b.p.key(rune::Key::Escape);
    // A folder can still be shared with a guest by a member who can edit.
    let bids = folder(&b, "Bids").unwrap();
    b.invites(What::Folder(bids), Level::Read, "dee@example.com");
}

/// Our server says that an invitation of Cy's came from the owner. The key in it is not the owner's, so it is asked about like any other.
#[test]
fn a_made_up_invitation_is_asked_about() {
    let Some((s, mut a, mut b, mut c, id)) = studio("madeup") else { return };
    let x = numbers(&mut a, id);
    s.sql(&format!("CREATE FUNCTION swap() RETURNS trigger AS $$ BEGIN NEW.giver := (SELECT public FROM users WHERE id = {}); RETURN NEW; END $$ LANGUAGE plpgsql", me(&c)));
    s.sql("CREATE TRIGGER swap BEFORE INSERT ON invites FOR EACH ROW EXECUTE FUNCTION swap()");
    a.invites(What::Space(x), Level::Edit, "bo@example.com");
    until(&mut [&mut a, &mut b, &mut c], "it is there", |d| !d[1].app().me().unwrap().invites.is_empty());
    go_on(&mut [&mut a, &mut b, &mut c], 1.5);
    assert!(!b.app().is_private(Some(x)) && share::asked(b.app()).count() == 1, "they are asked");
}

fn get(url: &str) -> u16 {
    use std::io::{Read, Write};
    let rest = url.strip_prefix("http://").unwrap();
    let (host, path) = rest.split_at(rest.find('/').unwrap());
    let mut c = std::net::TcpStream::connect(host).unwrap();
    write!(c, "GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").unwrap();
    let mut all = Vec::new();
    c.read_to_end(&mut all).unwrap();
    String::from_utf8_lossy(&all).split(' ').nth(1).unwrap().parse().unwrap()
}

/// A folder with a guest in it and a public note becomes private. "Only you can open it" is true from then on.
#[test]
fn a_guest_and_a_public_link_end_when_it_becomes_private() {
    let Some((s, mut a, mut b, _c, _)) = studio("closedweb") else { return };
    let mut g = Device::new(&s);
    g.sign_in(&s.enter("gus@example.com"));
    let (bids, plan) = (folder(&a, "Bids").unwrap(), id_of(&a, "Plan"));
    a.invites(What::Folder(bids), Level::Edit, "gus@example.com");
    until(&mut [&mut a, &mut g], "the invitation came", |d| !d[1].app().me().unwrap().invites.is_empty());
    let i = g.app().me().unwrap().invites[0].id;
    g.joins(i);
    until(&mut [&mut a, &mut b, &mut g], "the guest has it", |d| has(d[2], "Plan"));
    a.p.rt.state.open_note(plan);
    a.p.rt.update(|s, tx| { share::open_here(s, tx); });
    a.p.wait(0.2);
    a.p.click("page-on");
    until(&mut [&mut a, &mut b, &mut g], "it is public", |d| sandstone::public::of(d[0].app(), plan).is_some());
    let url = format!("{}/p/{}", s.url, sandstone::public::of(a.app(), plan).unwrap().slug);
    assert_eq!(get(&url), 200);
    a.p.key(rune::Key::Escape);
    a.p.rt.update(move |s, tx| { s.make_private(bids, tx); });
    assert!(a.app().toast.as_ref().is_some_and(|t| t.words.contains("The public link in it is off")));
    until(&mut [&mut a, &mut b, &mut g], "nobody else has it", |d| d[0].done() && !has(d[1], "Plan") && !has(d[2], "Plan") && folder(d[2], "Bids").is_none());
    assert_eq!(get(&url), 404);
    let mut t = Thief::with(&g);
    writes(&mut a, "Plan", " heron");
    until(&mut [&mut a], "it is sent", |d| d[0].done());
    assert!(!t.reads(&s).contains("heron"));
    // Opened again, it is there for those in Studio only.
    a.p.rt.update(move |s, tx| s.open_private(bids, tx));
    until(&mut [&mut a, &mut b, &mut g], "Bo has it", |d| d[0].done() && has(d[1], "Plan"));
    go_on(&mut [&mut a, &mut b, &mut g], 1.0);
    assert!(!has(&g, "Plan") && get(&url) == 404 && sandstone::public::of(a.app(), plan).is_none());
}

/// Whoever may only read now made a whole folder and a canvas on a train. All of it is in their own notes, and nothing waits.
#[test]
fn a_new_folder_and_a_canvas_where_they_may_only_read() {
    let Some((s, mut a, mut b, _c, id)) = studio("loweredfolder") else { return };
    let bo = me(&b);
    let way = Way::to(&s.url);
    let mut o = Device::at(&way.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    o.sign_in(&s.again("bo@example.com"));
    until(&mut [&mut a, &mut b, &mut o], "their other device has it", |d| has(d[2], "Plan") && d[2].done());
    way.shut();
    let trips = o.p.rt.state.add_folder_to("Trips", None, Some(id));
    let inner = o.p.rt.state.add_folder_to("May", Some(trips), Some(id));
    adds(&mut o, id as i64, "Trains\nzebra");
    let n = id_of(&o, "Trains");
    o.p.rt.update(move |s, tx| s.move_note_to(n, Some(id), Some(inner), tx));
    let map = sandstone::apps::canvas::Canvas { id: sandstone::doc::new_id(), name: "Map".into(), space: Some(id), pos: 1.0, ..Default::default() };
    o.p.rt.state.saver.write(sandstone::store::Write::Canvas(map.clone()));
    o.p.rt.state.apps.canvas.all.push(map);
    a.p.rt.update(move |s, _| share::set_can(s, id, bo, Level::Read));
    until(&mut [&mut a, &mut b], "Bo reads", |d| !d[1].app().may_add(Some(id), None));
    way.open();
    sandstone::sync::start(&mut o.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut a, &mut b, &mut o], "all of it is in their own notes", |d| d[2].done() && has(d[1], "Trains") && d[1].app().folders.iter().filter(|f| f.space.is_none() && ["Trips", "May"].contains(&&*f.name)).count() == 2);
    same(&mut [&mut b, &mut o]);
    let h = b.app().notes.iter().find(|h| h.title == "Trains").unwrap();
    assert!(h.space.is_none() && h.folder == folder(&b, "May") && b.app().folder(h.folder.unwrap()).unwrap().parent == folder(&b, "Trips"));
    assert!(!has(&a, "Trains") && folder(&a, "Trips").is_none());
    for d in [&b, &o] { assert!(d.app().apps.canvas.all.iter().any(|c| c.name == "Map" && c.space.is_none()), "{:#?}", d.all()) }
    assert!(a.app().apps.canvas.all.iter().all(|c| c.name != "Map"));
}

/// Whoever may only read now removed a folder on a train, once with what is in it and once without. The server says no to that and to every
/// note that came out of it, and all of it is back where it was. Nothing goes round and round.
#[test]
fn a_folder_removed_where_they_may_only_read() {
    for with_all in [false, true] {
        let Some((s, mut a, mut b, _c, id)) = studio(if with_all { "loweredgone" } else { "loweredout" }) else { return };
        let bids = folder(&a, "Bids").unwrap();
        let inner = a.p.rt.state.add_folder_to("May", Some(bids), Some(id));
        for (n, to) in [("Trains", inner), ("Boats", bids), ("Planes", bids)] {
            adds(&mut a, id as i64, n);
            let n = id_of(&a, n);
            a.p.rt.update(move |s, tx| s.move_note_to(n, Some(id), Some(to), tx));
        }
        let way = Way::to(&s.url);
        let mut o = Device::at(&way.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
        o.sign_in(&s.again("bo@example.com"));
        until(&mut [&mut a, &mut b, &mut o], "their other device has it", |d| d.iter().all(|d| d.done()) && d[2].all() == d[1].all() && has(d[2], "Planes") && has(d[2], "Trains") && folder(d[2], "May").is_some());
        let (was, bo) = (b.all(), me(&b));
        way.shut();
        o.p.rt.update(move |s, tx| s.remove_folders(&[bids], with_all, tx));
        o.p.wait(0.3);
        assert!(folder(&o, "Bids").is_none());
        a.p.rt.update(move |s, _| share::set_can(s, id, bo, Level::Read));
        until(&mut [&mut a, &mut b], "Bo reads", |d| !d[1].app().may_add(Some(id), None));
        way.open();
        sandstone::sync::start(&mut o.p.rt.state, std::sync::Arc::new(|| {}));
        until(&mut [&mut a, &mut b, &mut o], "it is all back", |d| d.iter().all(|d| d.done()) && d[2].all() == was);
        assert!(b.all() == was && has(&a, "Trains"));
    }
}

/// Ana, with an account and Studio, which has two folders for everybody and a private one with a note in it. Without a server.
fn at_home() -> (Page, u64, u64, u64, u64) {
    let mut p = Page::new(sandstone::sample::work());
    let mut at = (0, 0, 0);
    p.rt.update(|s, tx| {
        let id = sandstone::sample::together(s);
        s.enter(Within::Only(Some(id)));
        let f = s.add_private("Ledger", Some(id)).unwrap();
        let n = s.notes.iter().find(|h| h.folder == Some(3)).unwrap().id;
        s.move_note(n, Some(f), tx);
        at = (id, f, n);
    });
    let (id, f, n) = at;
    p.frames(3);
    let x = p.rt.state.folder(f).unwrap().space.unwrap();
    (p, id, f, x, n)
}

fn toast(p: &Page) -> String { p.rt.state.toast.as_ref().map(|t| t.words.clone()).unwrap_or_default() }

/// This computer removed a private folder, and it comes back because another one put something into it. What is in it is here before it is.
/// A folder in there can't be made private: that would be one inside the other, which our server never takes.
#[test]
fn none_is_made_inside_one_that_is_coming_back() {
    let (mut p, id, f, x, _) = at_home();
    p.rt.update(move |s, tx| {
        let inner = s.add_folder("Old ones", Some(f));
        assert_eq!(s.folder(inner).unwrap().space, Some(x));
        let all = std::mem::take(&mut s.private);
        assert!(!s.may_hide(&s.folder(inner).unwrap().clone()) && !s.make_private(inner, tx) && s.private.is_empty());
        assert!(s.add_private("Another", Some(x)).is_none() && s.private.is_empty());
        s.private = all;
        assert!(!s.may_hide(&s.folder(inner).unwrap().clone()) && s.add_private("Another", Some(id)).is_some());
    });
}

/// In and out of it, and among the others. Whenever something comes out, it says who sees it from then on.
#[test]
fn in_and_out_of_a_private_folder() {
    let (mut p, id, f, x, n) = at_home();
    let place = |p: &Page, n: u64| p.rt.state.note(n).map(|h| (h.space, h.folder)).unwrap();
    assert_eq!(place(&p, n), (Some(x), Some(f)));
    p.rt.update(|s, tx| s.move_note(n, None, tx));
    assert_eq!(place(&p, n), (Some(id), None));
    assert!(toast(&p).contains("Everybody in Studio can see it now"), "{}", toast(&p));
    p.rt.update(|s, tx| s.undo_toast(tx));
    assert_eq!(place(&p, n), (Some(x), Some(f)));
    // Not into another folder. In another place among them it stays private.
    p.rt.update(|s, tx| s.move_folder(f, Some(2), None, tx));
    assert!(toast(&p) == sandstone::private::STAYS && p.rt.state.folder(f).unwrap().parent.is_none());
    p.rt.update(|s, tx| s.move_folder(f, None, Some(2), tx));
    assert!(p.rt.state.is_private_folder(p.rt.state.folder(f).unwrap()));
    // What goes into it is as private, with all that is in it, and what comes out isn't.
    let inside = p.rt.state.notes.iter().filter(|h| h.folder == Some(2)).map(|h| h.id).collect::<Vec<_>>();
    p.rt.update(|s, tx| s.move_folder(2, Some(f), None, tx));
    assert!(p.rt.state.folder(2).unwrap().space == Some(x) && !inside.is_empty() && inside.iter().all(|n| place(&p, *n).0 == Some(x)));
    p.rt.update(|s, tx| s.move_folder(2, None, None, tx));
    assert!(p.rt.state.folder(2).unwrap().space == Some(id) && inside.iter().all(|n| place(&p, *n).0 == Some(id)) && toast(&p).contains("Everybody in Studio can see it now"), "{}", toast(&p));
    // It isn't taken apart, because its notes would be there for everybody then.
    p.rt.update(|s, tx| s.remove_folder(f, tx));
    assert!(p.rt.state.folder(f).is_some() && toast(&p).contains("This folder is private"));
    // To their own notes it goes as a folder like any other.
    p.rt.update(|s, tx| s.move_folder_to(f, None, None, None, tx));
    assert!(p.rt.state.folder(f).unwrap().space.is_none() && place(&p, n) == (None, Some(f)));
}

/// Removed with what is in it, and back out of the Trash: it is as private as before.
#[test]
fn out_of_the_trash_into_a_private_folder() {
    let (mut p, _, f, x, n) = at_home();
    p.rt.update(|s, tx| s.remove_folders(&[f], true, tx));
    assert!(p.rt.state.folder(f).is_none() && p.rt.state.note(n).unwrap().trashed.is_some());
    p.rt.update(|s, tx| s.undo_toast(tx));
    assert!(p.rt.state.folder(f).unwrap().space == Some(x) && p.rt.state.note(n).unwrap().trashed.is_none());
    p.rt.update(|s, tx| s.remove_folders(&[f], true, tx));
    p.wait(12.0);
    p.rt.update(|s, tx| s.put_back(n, tx));
    let (h, s) = (p.rt.state.note(n).unwrap(), &p.rt.state);
    assert!(h.trashed.is_none() && h.space == Some(x) && s.is_private(h.space), "{h:?}");
    assert!(h.folder.is_some_and(|f| s.folder(f).is_some_and(|f| s.is_private_folder(f))), "it is in a folder where it is found");
}

/// Everything about Studio has it, for those who are in it. An agent that may read Studio doesn't, until it is let into the folder.
#[test]
fn a_private_folder_is_found_and_hidden_from_agents() {
    use sandstone::agents::{Level as Of, Spot, acts};
    let (mut p, id, f, x, n) = at_home();
    let title = p.rt.state.note(n).unwrap().title.clone();
    assert!(p.rt.state.shown().has(Some(x)) && !p.rt.state.seen_in(Within::Only(None)).has(Some(x)));
    let found = p.rt.state.saver.hand().with({ let (q, w) = (title.clone(), p.rt.state.shown()); move |s| s.search(&q, 50, &w) }).unwrap().0;
    assert!(found.iter().any(|h| h.id == n));
    p.rt.update(move |s, _| { s.connect_agent("claude", "Claude"); s.set_level("claude", Spot::Space(Some(id)), Some(Of::Read)); });
    let asks = |p: &mut Page, tool: &'static str| {
        let door = p.rt.state.agents.door.clone();
        let t = std::thread::spawn(move || acts::run(&door, "claude", "Claude", tool, json!({}), &|| false));
        while !t.is_finished() { p.frames(1); std::thread::sleep(std::time::Duration::from_millis(1)) }
        t.join().unwrap().unwrap()
    };
    let all = asks(&mut p, "folders_list");
    assert!(all.contains("Canal Houses") && !all.contains("Ledger"), "{all}");
    assert_eq!(p.rt.state.level("claude", Some(x), Some(f)), Of::Off);
    p.rt.update(move |s, _| { s.set_level("claude", Spot::Folder(f), Some(Of::Read)); });
    let all = asks(&mut p, "folders_list");
    assert!(all.contains("Ledger"), "{all}");
    // Turned off for Studio, it still has only the folder.
    p.rt.update(move |s, _| { s.set_level("claude", Spot::Space(Some(id)), Some(Of::Off)); });
    let all = asks(&mut p, "folders_list");
    assert!(all.contains("Ledger") && !all.contains("Canal Houses"), "{all}");
}

/// Bo writes a comment on this note, on the word at the start of it.
fn remarks(d: &mut Device, title: &str, words: &str) {
    let n = id_of(d, title);
    d.p.rt.state.open_note(n);
    until(&mut [d], "it is open", |d| d[0].app().open.as_ref().is_some_and(|h| h.id == n) && d[0].app().doc.blocks().len() > 1);
    let line = d.app().doc.blocks()[1].id;
    d.p.rt.state.doc.select(sandstone::doc::Sel { anchor: sandstone::doc::Pos { id: line, at: 0 }, head: sandstone::doc::Pos { id: line, at: 2 } }, false);
    d.p.rt.invalidate();
    d.p.frames(2);
    d.p.rt.update(|s, tx| { sandstone::remarks::start(s, tx); });
    d.p.wait(0.2);
    d.p.typed(words).key(rune::Key::Enter);
    d.p.wait(0.3);
}
fn remarked(d: &Device, words: &str) -> bool { d.app().sync.comments.iter().any(|c| format!("{:?}", c.data).contains(words)) }

/// Ana makes a folder private on one computer while the other one, on a train, has new words and a new note in it.
#[test]
fn it_becomes_private_while_the_owner_writes_elsewhere() {
    let Some((s, mut a, mut b, mut c, id)) = studio("train") else { return };
    let way = Way::to(&s.url);
    let mut o = Device::at(&way.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    o.sign_in(&s.again("ana@example.com"));
    until(&mut [&mut a, &mut b, &mut c, &mut o], "their other device has it", |d| has(d[3], "Plan") && d[3].done());
    way.shut();
    let bids = folder(&o, "Bids").unwrap();
    writes(&mut o, "Plan", " okapi");
    adds(&mut o, id as i64, "Costs\nzebra");
    let n = id_of(&o, "Costs");
    o.p.rt.update(move |s, tx| s.move_note_to(n, Some(id), Some(bids), tx));
    o.p.wait(0.3);
    a.p.rt.update(move |s, tx| { s.make_private(bids, tx); });
    until(&mut [&mut a, &mut b, &mut c], "the others have it no more", |d| d[0].done() && d[1..].iter().all(|d| !has(d, "Plan")));
    let x = a.app().folder(bids).unwrap().space;
    way.open();
    sandstone::sync::start(&mut o.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut a, &mut b, &mut c, &mut o], "both have all of it, and it is private", |d| [&*d[0], &*d[3]].iter().all(|d| d.done() && reads(d, "okapi") && ["Plan", "Costs"].iter().all(|t| d.app().notes.iter().any(|h| h.title == *t && h.space == x && h.folder == Some(bids)))));
    same(&mut [&mut a, &mut o]);
    go_on(&mut [&mut a, &mut b, &mut c, &mut o], 1.0);
    for d in [&b, &c] { assert!(!has(d, "Plan") && !has(d, "Costs") && !reads(d, "zebra") && !reads(d, "okapi")) }
    for w in ["zebra", "okapi"] { assert!(!s.dump().contains(w)) }
}

/// A comment of somebody who may only read by now stays with them. It isn't lost and nothing waits, and when they may comment again it is sent.
#[test]
fn a_comment_where_they_may_only_read_now() {
    let Some((s, mut a, mut b, _c, id)) = studio("remark") else { return };
    let x = numbers(&mut a, id);
    lets_in(&mut a, x, "bo@example.com", Level::Comment);
    let way = Way::to(&s.url);
    let mut o = Device::at(&way.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    o.sign_in(&s.again("bo@example.com"));
    until(&mut [&mut a, &mut b, &mut o], "both their devices have it", |d| d[1..].iter().all(|d| has(d, "Revenue") && d.done()));
    let bo = me(&b);
    remarks(&mut o, "Revenue", "Is it a zebra");
    until(&mut [&mut a, &mut b, &mut o], "Ana reads it", |d| remarked(d[0], "Is it a zebra"));
    way.shut();
    remarks(&mut o, "Revenue", "Or an okapi");
    a.p.rt.update(move |s, _| share::set_can(s, x, bo, Level::Read));
    until(&mut [&mut a, &mut b], "Bo reads", |d| d[1].app().me().unwrap().space(x as i64).unwrap().level == Level::Read);
    way.open();
    sandstone::sync::start(&mut o.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut a, &mut b, &mut o], "nothing waits", |d| d[2].done() && d[2].app().me().unwrap().space(x as i64).unwrap().level == Level::Read);
    go_on(&mut [&mut a, &mut b, &mut o], 1.0);
    assert!(o.done() && remarked(&o, "Or an okapi") && !remarked(&a, "Or an okapi") && !remarked(&b, "Or an okapi"));
    a.p.rt.update(move |s, _| share::set_can(s, x, bo, Level::Comment));
    until(&mut [&mut a, &mut b, &mut o], "it is sent after all", |d| d.iter().all(|d| d.done() && remarked(d, "Or an okapi")));
}

/// Our server loses what it had, and the backup is from before the folder was private. It stays private, and what was written in it since is closed.
#[test]
fn a_backup_from_before_it_was_private() {
    let Some((mut s, mut a, mut b, mut c, _)) = studio("restored") else { return };
    let bids = folder(&a, "Bids").unwrap();
    s.backup();
    a.p.rt.update(move |s, tx| { s.make_private(bids, tx); });
    until(&mut [&mut a, &mut b, &mut c], "the others have it no more", |d| d[0].done() && d[1..].iter().all(|d| !has(d, "Plan")));
    let x = a.app().folder(bids).unwrap().space.unwrap();
    writes(&mut a, "Plan", " okapi");
    lets_in(&mut a, x, "bo@example.com", Level::Edit);
    until(&mut [&mut a, &mut b, &mut c], "Bo has it", |d| d.iter().all(|d| d.done()) && reads(d[1], "okapi"));
    let mut t = Thief::with(&c);
    s.restore();
    until(&mut [&mut a, &mut b, &mut c], "it is private again", |d| d.iter().all(|d| d.done()) && is_in(d[0], x) && has(d[0], "Plan") && !has(d[2], "Plan") && folder(d[2], "Bids").is_none());
    go_on(&mut [&mut a, &mut b, &mut c], 1.5);
    assert!(a.app().folder(bids).unwrap().space == Some(x) && a.app().is_private(Some(x)) && reads(&a, "okapi"));
    assert!(!has(&c, "Plan") && !reads(&c, "okapi") && !t.reads(&s).contains("okapi"));
    // Whoever was let in after the backup is let in again, and then all is as before.
    if !has(&b, "Plan") { lets_in(&mut a, x, "bo@example.com", Level::Edit) }
    until(&mut [&mut a, &mut b, &mut c], "Bo has it", |d| d.iter().all(|d| d.done()) && reads(d[1], "okapi"));
    writes(&mut b, "Plan", " heron");
    until(&mut [&mut a, &mut b, &mut c], "Ana reads it", |d| reads(d[0], "heron"));
    assert!(!reads(&c, "heron"));
}

/// Somebody is let in while the space goes, or while they are taken out of the space. They end up with nothing of it, and nothing waits.
#[test]
fn let_in_while_it_goes() {
    let Some((s, mut a, mut b, mut c, id)) = studio("letgo") else { return };
    let x = numbers(&mut a, id);
    let (bo, cy) = (me(&b), me(&c));
    lets_in(&mut a, x, "bo@example.com", Level::Edit);
    a.p.rt.update(move |s, _| share::remove(s, id, bo));
    until(&mut [&mut a, &mut b, &mut c], "Bo is out of all of it", |d| d.iter().all(|d| d.done()) && d[1].app().spaces.is_empty() && d[1].app().private.is_empty() && !has(d[1], "Revenue"));
    let mut t = Thief::with(&b);
    writes(&mut a, "Revenue", " okapi");
    until(&mut [&mut a], "it is sent", |d| d[0].done());
    assert!(!t.reads(&s).contains("okapi") && b.app().me().unwrap().invites.is_empty());
    // Let in and out again before their device could say yes.
    lets_in(&mut a, x, "cy@example.com", Level::Edit);
    a.p.rt.update(move |s, _| share::remove(s, x, cy));
    go_on(&mut [&mut a, &mut b, &mut c], 1.5);
    // They may have been in before Ana took them out, and otherwise there was nobody to take out yet.
    if has(&c, "Revenue") { a.p.rt.update(move |s, _| share::remove(s, x, cy)) }
    until(&mut [&mut a, &mut b, &mut c], "Cy is out", |d| !has(d[2], "Revenue") && d[0].done() && d[2].done());
    lets_in(&mut a, x, "cy@example.com", Level::Read);
    a.p.rt.update(move |s, tx| s.remove_space(id, None, tx));
    until(&mut [&mut a, &mut b, &mut c], "the space is gone", |d| d.iter().all(|d| d.done() && d.app().spaces.is_empty() && d.app().private.is_empty()));
    assert!(!has(&c, "Revenue") && !has(&c, "Plan") && c.app().me().unwrap().invites.is_empty());
    assert!(has(&a, "Revenue") && has(&a, "Plan"), "removed with “keep what is in it”: it is Ana’s own now");
}

/// One computer makes a private folder and loses its connection before anything is in it. The other one leaves it alone.
#[test]
fn a_new_one_is_left_alone_until_something_is_in_it() {
    let Some((s, a, mut b, mut c, _)) = studio("young") else { return };
    let mut a = a;
    let way = Way::to(&s.url);
    let mut o = Device::at(&way.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    o.sign_in(&s.again("ana@example.com"));
    until(&mut [&mut a, &mut b, &mut c, &mut o], "their other device has it", |d| has(d[3], "Plan") && d[3].done());
    let bids = folder(&o, "Bids").unwrap();
    o.p.rt.update(move |s, tx| { s.make_private(bids, tx); });
    let since = std::time::Instant::now();
    while s.sql("SELECT count(*) FROM spaces WHERE within IS NOT NULL").trim() != "1" { o.p.frames(1); assert!(since.elapsed().as_secs() < 20) }
    way.shut();
    go_on(&mut [&mut a, &mut b], 1.0);
    a.p.wait(150.0);
    go_on(&mut [&mut a, &mut b], 1.0);
    assert_eq!(s.sql("SELECT count(*) FROM spaces WHERE within IS NOT NULL").trim(), "1", "it is still there");
    assert!(!a.says("that you removed"));
    way.open();
    sandstone::sync::start(&mut o.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut a, &mut b, &mut c, &mut o], "it is private on both", |d| d.iter().all(|d| d.done()) && [&*d[0], &*d[3]].iter().all(|d| has(d, "Plan") && d.app().is_private(d.app().folder(bids).unwrap().space)) && !has(d[1], "Plan"));
    // Opened again, nothing is in it any more. It goes by itself after a while, on one of the two, and nobody hears anything of that.
    a.p.rt.update(move |s, tx| s.open_private(bids, tx));
    until(&mut [&mut a, &mut b, &mut c, &mut o], "everybody has it", |d| d.iter().all(|d| d.done() && has(d, "Plan")));
    for _ in 0..3 { a.p.wait(40.0); o.p.wait(40.0); }
    until(&mut [&mut a, &mut b, &mut c, &mut o], "it is gone", |d| s.sql("SELECT count(*) FROM spaces WHERE within IS NOT NULL").trim() == "0" && d.iter().all(|d| d.done() && has(d, "Plan") && d.app().private.is_empty()));
    assert!(!a.says("that you removed") && !o.says("that you removed"));
}

/// Somebody who can only comment does that in a note that nobody touched since Cy left. It needs another key first, which they can't give it.
#[test]
fn a_comment_after_somebody_left() {
    let Some((s, mut a, mut b, mut c, id)) = studio("talks") else { return };
    let (bo, cy) = (me(&b), me(&c));
    a.p.rt.update(move |s, _| share::set_can(s, id, bo, Level::Comment));
    until(&mut [&mut a, &mut b, &mut c], "Bo comments", |d| d[1].app().me().unwrap().space(id as i64).unwrap().level == Level::Comment);
    let mut t = Thief::with(&c);
    a.p.rt.update(move |s, _| share::remove(s, id, cy));
    until(&mut [&mut a, &mut b, &mut c], "Cy is out", |d| !has(d[2], "Plan") && d.iter().all(|d| d.done()));
    remarks(&mut b, "Plan", "Is it a zebra");
    until(&mut [&mut a, &mut b, &mut c], "Ana reads it", |d| remarked(d[0], "Is it a zebra") && d[1].done());
    assert!(!t.reads(&s).contains("zebra"), "with a key that Cy doesn’t have");
    writes(&mut a, "Plan", " heron");
    until(&mut [&mut a, &mut b], "Bo reads on", |d| reads(d[1], "heron") && d.iter().all(|d| d.done()));
}

/// Bo wrote in a note on a train, commented on it and took it with them, and another one too. By then they may only read.
#[test]
fn a_level_goes_down_while_they_take_it_along() {
    let Some((s, mut a, mut b, _c, id)) = studio("along") else { return };
    adds(&mut a, id as i64, "Costs\nof the year");
    let way = Way::to(&s.url);
    let mut o = Device::at(&way.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    o.sign_in(&s.again("bo@example.com"));
    until(&mut [&mut a, &mut b, &mut o], "their other device has it", |d| has(d[2], "Plan") && has(d[2], "Costs") && d[2].done());
    let (bo, plan, costs) = (me(&b), id_of(&o, "Plan"), id_of(&o, "Costs"));
    way.shut();
    remarks(&mut o, "Plan", "Or an okapi");
    writes(&mut o, "Plan", " zebra");
    o.p.rt.update(move |s, tx| { s.move_note_to(plan, None, None, tx); s.move_note_to(costs, None, None, tx) });
    o.p.wait(0.3);
    a.p.rt.update(move |s, _| share::set_can(s, id, bo, Level::Read));
    until(&mut [&mut a, &mut b], "Bo reads", |d| !d[1].app().may_add(Some(id), None));
    way.open();
    sandstone::sync::start(&mut o.p.rt.state, std::sync::Arc::new(|| {}));
    let at = |d: &Device, title: &str, space: Option<u64>| d.app().notes.iter().find(|h| h.title == title && h.space == space).map(|h| h.id);
    until(&mut [&mut a, &mut b, &mut o], "Studio has its notes, and Bo what they wrote", |d| d.iter().all(|d| d.done() && at(d, "Plan", Some(id)) == Some(plan) && at(d, "Costs", Some(id)) == Some(costs)) && d[1..].iter().all(|d| at(d, "Plan", None).is_some()));
    same(&mut [&mut b, &mut o]);
    for d in [&b, &o] {
        let own = at(d, "Plan", None).unwrap();
        assert!(reads(d, "zebra") && at(d, "Costs", None).is_none());
        assert!(d.app().sync.comments.iter().any(|c| c.note == own && format!("{:?}", c.data).contains("Or an okapi")), "the comment is on their copy: {:?}", d.app().sync.comments);
    }
    assert!(!reads(&a, "zebra") && !remarked(&a, "Or an okapi"));
}
