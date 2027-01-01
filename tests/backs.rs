//! A computer that isn't where it was: put back from a backup of itself, killed at any moment, or copied to a new one with all that is on it.
mod common;
#[path = "common/server.rs"]
mod server;
#[path = "common/thief.rs"]
mod thief;

use common::*;
use sandstone::{app::App, store::Sqlite};
use server::*;
use thief::*;

fn has(d: &Device, title: &str) -> bool { d.app().notes.iter().any(|h| h.title == title && h.trashed.is_none()) }
fn reads(d: &Device, words: &str) -> bool { d.all().concat().contains(words) }
fn folder_of(d: &Device, title: &str) -> Option<u64> { d.app().notes.iter().find(|h| h.title == title).and_then(|h| h.folder) }

/// A new note in Personal.
fn jots(d: &mut Device, words: &str) {
    d.p.rt.update(|s, tx| { s.enter(sandstone::spaces::Within::Only(None)); s.new_note(tx) });
    d.p.wait(0.2);
    d.p.typed(words);
    d.p.wait(0.6);
}

fn two(name: &str) -> Option<(Server, Device, Device)> {
    let s = Server::start(name)?;
    let mut a = Device::of(&s, with(&["Plan", "Old", "Costs"]));
    a.sign_in(&s.pays("ana@example.com"));
    let mut b = Device::new(&s);
    b.sign_in(&s.again("ana@example.com"));
    until(&mut [&mut a, &mut b], "both have it", |d| d.iter().all(|d| d.done() && has(d, "Costs")));
    same(&mut [&mut a, &mut b]);
    Some((s, a, b))
}

/// The whole computer is put back to last week, and most of what the server has came from this very device.
#[test]
fn a_laptop_put_back_from_its_own_backup_catches_up() {
    let Some((s, mut a, mut b)) = two("lastweek") else { return };
    let (file, old, costs) = (s.dir.join("last-week.notes"), id_of(&a, "Old"), id_of(&a, "Costs"));
    a.kept(&file);
    writes(&mut a, "Plan", " zebra");
    a.p.rt.update(move |s, tx| {
        let f = s.add_folder("Money", None);
        s.move_note(costs, Some(f), tx);
        s.trash(old, tx);
        s.delete_for_good(Some(old), tx);
        s.forget_going();
        s.add_space("Rowing");
    });
    jots(&mut a, "Later\nibis");
    until(&mut [&mut a, &mut b], "the other one has all of it", |d| d.iter().all(|d| d.done() && has(d, "Later") && !has(d, "Old") && reads(d, "zebra") && d.app().spaces.len() == 1));
    drop(a);
    writes(&mut b, "Plan", " heron");
    until(&mut [&mut b], "it is sent", |d| d[0].done());
    let mut a = Device::again(&s.url, &file, &b);
    assert!(has(&a, "Old") && !has(&a, "Later"), "it is last week there");
    same(&mut [&mut a, &mut b]);
    for d in [&a, &b] {
        assert!(reads(d, "zebra") && reads(d, "heron") && has(d, "Later") && !has(d, "Old") && d.app().spaces.len() == 1);
        assert_eq!(folder_of(d, "Costs"), d.app().folders.iter().find(|f| f.name == "Money").map(|f| f.id));
    }
    writes(&mut a, "Plan", " okapi");
    until(&mut [&mut a, &mut b], "and it goes on", |d| d.iter().all(|d| reads(d, "okapi") && d.done()));
    same(&mut [&mut a, &mut b]);
}

/// A new Mac is filled from the old one, and both are used. To our server they are one device.
#[test]
fn two_computers_that_are_copies_of_each_other_stay_the_same() {
    let Some((s, mut a, mut b)) = two("twins") else { return };
    let file = s.dir.join("twin.notes");
    b.kept(&file);
    let mut c = Device::again(&s.url, &file, &b);
    until(&mut [&mut a, &mut b, &mut c], "all are here", |d| d.iter().all(|d| d.done()));
    writes(&mut b, "Plan", " okapi");
    writes(&mut c, "Plan", " zebra");
    jots(&mut b, "From the old one\ngnu");
    jots(&mut c, "From the new one\nibis");
    let (old, costs) = (id_of(&c, "Old"), id_of(&b, "Costs"));
    c.p.rt.update(move |s, tx| s.trash(old, tx));
    b.p.rt.update(move |s, tx| { let f = s.add_folder("Money", None); s.move_note(costs, Some(f), tx) });
    same(&mut [&mut a, &mut b, &mut c]);
    for d in [&a, &b, &c] {
        let gone: Vec<_> = ["okapi", "zebra", "gnu", "ibis"].into_iter().filter(|w| !reads(d, w)).collect();
        assert!(gone.is_empty() && !has(d, "Old") && folder_of(d, "Costs").is_some(), "without {gone:?}: {:#?}", d.all());
    }
    // One of them signs out. That is the device, so the other one is out as well, and keeps its notes.
    b.p.rt.state.call("DELETE", "/devices/this".into(), None, |_, _, _| {});
    sandstone::sync::sign_out(&mut b.p.rt.state, true);
    until(&mut [&mut b, &mut c], "the other one is out too", |d| d[1].app().me().is_none());
    assert!(has(&c, "Plan") && reads(&c, "okapi"));
}

/// Somebody without the plan has the same notes on the old Mac and on the new one, changes some on each, and then pays. Both begin at once.
#[test]
fn two_copies_that_begin_at_the_same_moment() {
    let Some(s) = Server::start("begin") else { return };
    let titles: Vec<String> = (0..40).map(|k| format!("Note {k}")).collect();
    let mut a = Device::of(&s, with(&titles.iter().map(String::as_str).collect::<Vec<_>>()));
    a.sign_in(&s.enter("ana@example.com"));
    let folders = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let ids: Vec<u64> = titles.iter().map(|t| id_of(&a, t)).collect();
    let (f, all) = (folders.clone(), ids.clone());
    a.p.rt.update(move |s, tx| {
        let x = s.add_space("Rowing");
        let one = s.add_folder("Money", None);
        let two = s.add_folder("Taxes", Some(one));
        let three = s.add_folder_to("Boats", None, Some(x));
        for (k, id) in all.iter().enumerate() { if k % 4 != 0 { s.move_note(*id, Some([one, two, three][k % 4 - 1]), tx) } }
        *f.borrow_mut() = vec![one, two, three];
    });
    let file = s.dir.join("begin.notes");
    a.kept(&file);
    let mut b = Device::again(&s.url, &file, &a);
    // When something was written is known to the second, and what is written now is later than what was copied.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    // Each is changed on one of them, some on both.
    writes(&mut a, "Note 1", " zebra");
    writes(&mut b, "Note 2", " heron");
    writes(&mut a, "Note 3", " okapi");
    writes(&mut b, "Note 3", " gnu");
    let (to, moved) = (folders.borrow()[1], ids[5]);
    b.p.rt.update(move |s, tx| s.move_note(moved, Some(to), tx));
    s.plus("ana@example.com", true);
    a.ask("PATCH", "/me", Some(&rune_json::json!({ "name": "Ana" }))).unwrap();
    until(&mut [&mut a, &mut b], "both know", |d| d.iter().all(|d| d.app().me().is_some_and(|m| m.plus)));
    same(&mut [&mut a, &mut b]);
    let mut c = Device::new(&s);
    c.sign_in(&s.again("ana@example.com"));
    same(&mut [&mut a, &mut b, &mut c]);
    for d in [&a, &b, &c] {
        assert_eq!((d.app().notes.len(), d.app().folders.len(), d.app().spaces.len()), (40, 3, 1), "{:#?}", d.all());
        for (id, t) in ids.iter().zip(&titles) {
            let rows: Vec<String> = d.app().saver.hand().load(*id).unwrap().into_iter().map(|r| r.0.text.to_string()).collect();
            let words = format!("words of {t}");
            assert!(rows[0] == *t && rows.len() == 2 && rows[1].starts_with(&words) && rows[1].matches("words").count() == 1, "{t}: {rows:?}");
            assert!(d.app().note(*id).unwrap().folder.is_some() == (t.strip_prefix("Note ").unwrap().parse::<u32>().unwrap() % 4 != 0), "{t} is where it was");
        }
        let line = |k: usize| d.app().saver.hand().load(ids[k]).unwrap().into_iter().map(|r| r.0.text.to_string()).collect::<Vec<_>>()[1].clone();
        assert_eq!((line(1), line(2)), ("words of Note 1 zebra".into(), "words of Note 2 heron".into()));
        assert!(["words of Note 3 okapi", "words of Note 3 gnu"].contains(&line(3).as_str()), "{}", line(3));
    }
}

/// It dies in the middle of sending and of getting, again and again. What was saved is there, and it goes on where it was.
#[test]
fn a_computer_that_dies_all_the_time() {
    let Some((s, _, mut b)) = two("dies") else { return };
    let mut way = Way::to(&s.url);
    let mut a = Device::at(&way.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    a.sign_in(&s.again("ana@example.com"));
    until(&mut [&mut a, &mut b], "it has all", |d| d.iter().all(|d| d.done() && has(d, "Costs")));
    for k in 0..12 {
        writes(&mut b, "Plan", &format!(" b{k}"));
        jots(&mut b, &format!("Bird {k}\nibis"));
        writes(&mut a, "Costs", &format!(" a{k}"));
        jots(&mut a, &format!("Ape {k}\ngnu"));
        for _ in 0..k * 3 { a.step(); b.step(); std::thread::sleep(std::time::Duration::from_millis(3)); }
        let file = s.dir.join(format!("dead-{k}.notes"));
        // What it sent until now can be there. After that it is dead, and says nothing more.
        way.shut();
        a.kept(&file);
        way = Way::to(&s.url);
        a = Device::again(&way.url, &file, &a);
    }
    same(&mut [&mut a, &mut b]);
    for d in [&a, &b] {
        let gone: Vec<String> = (0..12).flat_map(|k| [(format!(" b{k}"), reads(d, &format!(" b{k}"))), (format!(" a{k}"), reads(d, &format!(" a{k}"))), (format!("Bird {k}"), has(d, &format!("Bird {k}"))), (format!("Ape {k}"), has(d, &format!("Ape {k}")))]).filter(|x| !x.1).map(|x| x.0).collect();
        assert!(gone.is_empty(), "without {gone:?}: {:#?}", d.all());
    }
}

/// The window that lets a device in opens by itself. It never does so between two letters, or it would get the second one.
#[test]
fn letters_dont_go_into_a_window_that_opens() {
    let Some(s) = Server::start("letters") else { return };
    let mut a = Device::new(&s);
    a.sign_in(&s.pays("ana@example.com"));
    until(&mut [&mut a], "it is in", |d| d[0].done());
    let mut b = Device::of(&s, with(&["Plan"]));
    let id = id_of(&b, "Plan");
    b.p.rt.state.open_note(id);
    b.p.wait(0.2);
    b.p.rt.update(|s, _| { let x = s.doc.blocks().last().unwrap(); let (id, end) = (x.id, x.edit.text.len()); s.doc.caret(id, end) });
    b.sign_in(&s.again("ana@example.com"));
    let mut words = String::from("words of Plan");
    let mut told = 0;
    // It hears that it has to be let in while they write.
    for k in 0..400 {
        let c = if k % 7 == 6 { ' ' } else { 'x' };
        b.p.typed(&c.to_string());
        words.push(c);
        b.step();
        std::thread::sleep(std::time::Duration::from_millis(5));
        if b.app().sync.held.letters.is_some() { told += 1; }
        if told > 40 { break }
    }
    assert!(told > 40, "it was told while they wrote");
    assert_eq!(b.app().doc.blocks().last().unwrap().edit.text.to_string(), words);
    assert!(b.app().over.is_none());
    // And once they pause it is there.
    until(&mut [&mut b], "the window is open", |d| matches!(d[0].app().over, Some(sandstone::over::Over::Safe(_))));
}

/// A space goes and comes back while a laptop is closed, and more is put in it. It counts its changes from the beginning then, so what comes
/// first has numbers that the laptop has heard already, of the one before. It still hears all of it.
#[test]
fn a_space_that_came_back_while_a_laptop_was_closed() {
    let Some((s, mut a, _)) = two("closed") else { return };
    let way = Way::to(&s.url);
    let mut b = Device::at(&way.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    b.sign_in(&s.again("ana@example.com"));
    let x = std::rc::Rc::new(std::cell::Cell::new(0));
    let y = x.clone();
    a.p.rt.update(move |s, tx| { y.set(s.add_space("Rowing")); s.enter(sandstone::spaces::Within::Only(Some(y.get()))); s.new_note(tx) });
    let x = x.get();
    a.p.typed("Boats\noars");
    until(&mut [&mut a], "it is sent", |d| d[0].done());
    same(&mut [&mut a, &mut b]);
    way.shut();
    a.p.rt.update(move |s, tx| s.remove_space(x, None, tx));
    until(&mut [&mut a], "it is gone", |_| s.sql(&format!("SELECT count(*) FROM spaces WHERE id = {x}")).trim() == "0");
    a.p.typed(" sails");
    a.p.rt.update(|s, tx| s.undo_toast(tx));
    until(&mut [&mut a], "it is back", |d| d[0].done() && has(d[0], "Boats") && d[0].app().spaces.iter().any(|y| y.id == x));
    for k in 0..8 {
        a.p.rt.update(move |s, _| { s.add_folder_to(&format!("Folder {k}"), None, Some(x)); });
        until(&mut [&mut a], "it is sent", |d| d[0].done());
    }
    way.open();
    same(&mut [&mut a, &mut b]);
    assert!(reads(&b, "oars sails"));
    // It wasn't put right afterwards because the two differed. It was told at once.
    let healed = b.app().saver.hand().with(|d| Ok(d.sync().unwrap().0.query_row("SELECT count(*) FROM settings WHERE key LIKE 'healed %'", [], |r| r.get::<_, i64>(0)).unwrap())).unwrap();
    assert_eq!(healed, 0);
}

/// A computer is put back from a backup in which a space wasn't sent yet. Since then it was sent, and removed again. The old computer brings it
/// back, with a key of its own, because the backup has none. Nobody has the first key any more, but the list still says that it counts. So whoever
/// makes a space also says which key it has now, or a new computer would never open it.
#[test]
fn a_space_made_again_by_a_computer_from_an_old_backup() {
    let Some((s, _, mut b)) = two("remade") else { return };
    let way = Way::to(&s.url);
    let mut a = Device::at(&way.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    a.sign_in(&s.again("ana@example.com"));
    same(&mut [&mut a, &mut b]);
    way.shut();
    let x = std::rc::Rc::new(std::cell::Cell::new(0));
    let y = x.clone();
    a.p.rt.update(move |s, _| y.set(s.add_space("Rowing")));
    let x = x.get();
    a.p.wait(0.3);
    let file = s.dir.join("old.notes");
    a.kept(&file);
    way.open();
    until(&mut [&mut a, &mut b], "both have it", |d| d.iter().all(|d| d.done() && d.app().spaces.iter().any(|y| y.id == x)));
    b.p.rt.update(move |s, tx| s.remove_space(x, None, tx));
    until(&mut [&mut a, &mut b], "it is gone", |d| d.iter().all(|d| d.done() && d.app().spaces.iter().all(|y| y.id != x)));
    // It hears what the others know before it brings the space back, because it can't do that until this is paid for again.
    s.plus("ana@example.com", false);
    let mut c = Device::again(&s.url, &file, &a);
    drop((a, b));
    for _ in 0..60 { c.step(); std::thread::sleep(std::time::Duration::from_millis(10)); }
    s.plus("ana@example.com", true);
    c.ask("PATCH", "/me", Some(&rune_json::json!({ "name": "Ana" }))).unwrap();
    until(&mut [&mut c], "it is back", |d| d[0].done() && d[0].app().spaces.iter().any(|y| y.id == x));
    c.p.rt.update(move |s, tx| { s.enter(sandstone::spaces::Within::Only(Some(x))); s.new_note(tx) });
    c.p.typed("Boats\noars");
    until(&mut [&mut c], "it is sent", |d| d[0].done());
    let mut d = Device::new(&s);
    d.sign_in(&s.again("ana@example.com"));
    same(&mut [&mut c, &mut d]);
    assert!(has(&d, "Boats") && reads(&d, "oars"));
}

/// A space is removed, and a computer that was put back to an older copy of itself makes it again, with another key. All that while a laptop is
/// closed. When it opens it takes the new key, what is new in there, and what was taken out of the first one on it isn't lost.
#[test]
fn a_space_is_removed_and_made_again_while_a_laptop_is_closed() {
    use sandstone::spaces::Within;
    let Some((s, _, mut b)) = two("madeagain") else { return };
    let (way, lid) = (Way::to(&s.url), Way::to(&s.url));
    let fresh = |way: &Way| { let mut d = Device::at(&way.url, App::new(Box::new(Sqlite::in_memory().unwrap()))); d.sign_in(&s.again("ana@example.com")); d };
    let mut a = fresh(&way);
    same(&mut [&mut a, &mut b]);
    let mut c = fresh(&lid);
    same(&mut [&mut a, &mut b, &mut c]);
    way.shut();
    let x = std::rc::Rc::new(std::cell::Cell::new(0));
    let y = x.clone();
    a.p.rt.update(move |s, _| y.set(s.add_space("Rowing")));
    let x = x.get();
    // This one comes back with the space, so the laptop hears of something that it knows, with a key that it doesn't.
    a.p.rt.update(move |s, _| { s.add_folder_to("Kit", None, Some(x)); });
    a.p.wait(0.3);
    let file = s.dir.join("before.notes");
    a.kept(&file);
    way.open();
    let writes = |d: &mut Device, words: &str| {
        d.p.rt.update(move |s, tx| { s.enter(Within::Only(Some(x))); s.new_note(tx) });
        d.p.wait(0.2);
        d.p.typed(words);
        d.p.wait(0.6);
    };
    until(&mut [&mut a, &mut b, &mut c], "all have it", |d| d.iter().all(|d| d.done() && d.app().spaces.iter().any(|y| y.id == x)));
    let folder = |d: &Device, name: &str| d.app().folders.iter().find(|f| f.name == name).map(|f| (f.id, f.space));
    a.p.rt.update(move |s, _| { s.add_folder_to("Taken", None, Some(x)); s.add_folder_to("Stays", None, Some(x)); });
    a.p.wait(0.3);
    until(&mut [&mut a, &mut b, &mut c], "all have the folders", |d| d.iter().all(|d| d.done() && folder(d, "Taken").is_some() && folder(d, "Stays").is_some()));
    lid.shut();
    let taken = folder(&c, "Taken").unwrap().0;
    c.p.rt.update(move |s, tx| s.move_folder_to(taken, None, None, None, tx));
    c.p.wait(0.5);
    b.p.rt.update(move |s, tx| s.wipe_space(x, tx));
    until(&mut [&mut a, &mut b], "it is gone", |d| d.iter().all(|d| d.done() && d.app().spaces.iter().all(|y| y.id != x)));
    let mut a = Device::again(&s.url, &file, &a);
    until(&mut [&mut a, &mut b], "it is back", |d| d.iter().all(|d| d.done() && d.app().spaces.iter().any(|y| y.id == x)));
    writes(&mut a, "Boats\noars");
    until(&mut [&mut a, &mut b], "there is something in it", |d| d.iter().all(|d| d.done() && has(d, "Boats") && reads(d, "oars")));
    lid.open();
    until(&mut [&mut a, &mut b, &mut c], "the laptop has it too", |d| d.iter().all(|d| d.done() && has(d, "Boats") && reads(d, "oars") && folder(d, "Taken") == Some((taken, None)) && folder(d, "Stays").is_none() && folder(d, "Kit").is_some_and(|f| f.1 == Some(x))));
    writes(&mut c, "Crew\nfour of them");
    until(&mut [&mut a, &mut b, &mut c], "all read what the laptop writes there", |d| d.iter().all(|d| d.done() && has(d, "Crew") && reads(d, "four of them")));
    same(&mut [&mut a, &mut b, &mut c]);
}
