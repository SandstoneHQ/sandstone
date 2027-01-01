//! The keys of the notes: a new device, the recovery key, somebody who helps, beginning again, and what our server can and can't do.
//! By pressing and typing, with the real server.
mod common;
#[path = "common/server.rs"]
mod server;

use common::*;
use rune_json::json;
use sandstone::app::App;
use sandstone::doc::{Data, Kind};
use sandstone::lock::{Key, Pair};
use sandstone::store::Sqlite;
use sandstone::sync::line::Now;
use sandstone::sync::wire::Level;
use server::*;

fn with(titles: &[&str]) -> App {
    let notes = titles.iter().map(|t| vec![Data::new(Kind::Title, *t), text(&format!("words of {t}"))]).collect();
    App::new(Box::new(filled(Sqlite::in_memory().unwrap(), notes)))
}

fn there(d: &Device, key: &str) -> bool { d.p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting) }

fn click(all: &mut [&mut Device], n: usize, key: &str) {
    until(all, key, |d| there(d[n], key));
    all[n].p.wait(0.3);
    all[n].p.click(key);
}

fn titles(d: &Device) -> Vec<String> {
    let mut t: Vec<String> = d.app().notes.iter().map(|h| h.title.clone()).collect();
    t.sort();
    t
}

/// Somebody who looks at letters before they do anything.
fn careful(mut d: Device) -> Device { d.kind = false; d }

fn letters(d: &Device) -> String { d.app().sync.held.letters.clone().expect("this device asks to be let in") }

/// What is under a key on the screen, without the rest.
fn shown(d: &Device, key: &str) -> String {
    let e = d.p.rt.elements();
    e.iter().find(|e| e.key.as_deref() == Some(key)).and_then(|e| e.label.as_deref()).unwrap_or_else(|| panic!("no {key}")).to_owned()
}

fn paper(d: &mut Device) -> String {
    until(&mut [d], "there is a recovery key", |d| d[0].app().sync.held.paper.is_some());
    d.app().sync.held.paper.clone().unwrap()
}

/// Ana with one device that has everything on the server.
fn ana(s: &Server, notes: &[&str]) -> Device {
    let who = s.pays("ana@example.com");
    let mut a = careful(Device::of(s, with(notes)));
    a.sign_in(&who);
    until(&mut [&mut a], "it is all sent", |d| d[0].done());
    a
}

/// Another one of hers, with nothing on it.
fn next(s: &Server, email: &str) -> Device {
    let mut d = careful(Device::new(s));
    d.sign_in(&s.again(email));
    d
}

#[test]
fn a_new_device_is_let_in_by_another_one() {
    let Some(s) = Server::start("letin") else { return };
    let mut a = ana(&s, &["First", "Second"]);
    let mut b = next(&s, "ana@example.com");
    // The window about it is there by itself, and nothing of the notes is.
    until(&mut [&mut a, &mut b], "both show letters", |d| there(d[0], "safe-card") && there(d[1], "safe-letters"));
    assert_eq!(shown(&a, "card-letters"), letters(&b));
    assert_eq!(shown(&b, "safe-letters"), letters(&b));
    assert!(b.says("Approve this device") && titles(&b).is_empty() && !a.app().me().unwrap().doors.is_empty());
    // What is written there meanwhile waits.
    b.p.rt.update(|s, tx| { sandstone::over::close(s, tx); s.new_note(tx) });
    b.p.wait(0.2);
    b.p.typed("Written while it waits");
    b.p.wait(1.0);
    until(&mut [&mut a, &mut b], "the sidebar has the way back", |d| there(d[1], "safe-open"));
    b.p.click("safe-open");
    click(&mut [&mut a, &mut b], 0, "card-yes");
    until(&mut [&mut a, &mut b], "it asks whether they were the same", |d| d[1].says("Are the codes the same?"));
    assert!(titles(&a).len() == 2 && titles(&b).len() == 1, "nothing goes anywhere before that");
    click(&mut [&mut a, &mut b], 1, "safe-same");
    same(&mut [&mut a, &mut b]);
    assert_eq!(titles(&b), ["First", "Second", "Written while it waits"]);
    until(&mut [&mut a, &mut b], "nobody asks any more", |d| d[1].app().over.is_none() && !there(d[0], "safe-card") && d[0].app().me().unwrap().doors.is_empty());
}

#[test]
fn a_device_that_isnt_theirs_is_sent_away() {
    let Some(s) = Server::start("notmine") else { return };
    let mut a = ana(&s, &["Secret"]);
    let mut b = next(&s, "ana@example.com");
    click(&mut [&mut a, &mut b], 0, "card-no");
    until(&mut [&mut a, &mut b], "it is signed out", |d| d[1].app().me().is_none() && d[0].app().me().unwrap().doors.is_empty());
    assert!(titles(&b).is_empty() && a.says("That device is signed out and saw nothing") && !there(&a, "safe-card"));
}

/// Our server gives a new device a key that it made itself, and opens the door with it. The letters are others then, and nothing goes
/// to it before somebody has seen them.
#[test]
fn a_server_that_lies_shows_other_letters() {
    let Some(s) = Server::start("liar") else { return };
    let a = ana(&s, &["Mine"]);
    drop(a);
    let secret = Key::new();
    let fake = Pair::of(&secret);
    let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
    s.sql(&format!("UPDATE users SET public = '\\x{}'", hex(&fake.public.0)));
    let mut b = careful(Device::of(&s, with(&["Only here"])));
    b.sign_in(&s.again("ana@example.com"));
    until(&mut [&mut b], "it asks", |d| d[0].app().me().is_some_and(|m| !m.doors.is_empty()) && d[0].app().sync.held.letters.is_some());
    let door = b.app().me().unwrap().doors[0].clone();
    let sealed = fake.wrap(&door.public.unwrap(), "door", &secret).unwrap();
    s.sql(&format!("UPDATE doors SET box = '\\x{}'", hex(&sealed)));
    // Anything that makes the server say once more what it knows.
    b.ask("PATCH", "/me", Some(&json!({ "name": "Ana B" }))).unwrap();
    until(&mut [&mut b], "it asks about the letters", |d| d[0].says("Are the codes the same?"));
    b.p.wait(1.0);
    assert!(b.app().sync.held.dark && s.sql("SELECT count(*) FROM items WHERE kind = 'note' AND data NOT LIKE '%~%'") == "0");
    let before = letters(&b);
    let sent = s.sql("SELECT count(*) FROM items");
    click(&mut [&mut b], 0, "safe-not");
    until(&mut [&mut b], "it asks with other letters", |d| d[0].app().sync.held.letters.as_ref().is_some_and(|l| *l != before));
    assert!(b.app().sync.held.dark && s.sql("SELECT count(*) FROM items") == sent && b.says("This device was not approved"));
}

#[test]
fn the_recovery_key_opens_everything() {
    let Some(s) = Server::start("paper") else { return };
    let mut a = ana(&s, &["Before the fire"]);
    let key = paper(&mut a);
    a.step();
    assert!(a.says("Save your recovery key"));
    a.p.click("safe-open");
    until(&mut [&mut a], "it is sure that it opens", |d| shown(d[0], "safe-paper") == key);
    a.p.click("safe-copy");
    a.p.wait(0.2);
    assert_eq!(a.p.clip.text().unwrap().to_string(), key);
    // As a file too.
    let file = s.dir.join("key.txt");
    a.p.click("safe-save");
    a.p.rt.resolve_file_dialog(Some(file.clone())).unwrap();
    a.p.wait(0.2);
    assert!(std::fs::read_to_string(&file).unwrap().contains(&key));
    a.p.click("safe-kept");
    until(&mut [&mut a], "it is kept", |d| d[0].app().over.is_none() && d[0].app().me().unwrap().saved && !there(d[0], "safe"));
    // From then on it is nowhere, also not on this device.
    let on = a.app().saver.hand().with(|x| Ok(x.sync().unwrap().0.query_row("SELECT count(paper) FROM sync", [], |r| r.get::<_, i64>(0)).unwrap())).unwrap();
    assert_eq!(on, 0);
    drop(a);
    let mut b = next(&s, "ana@example.com");
    click(&mut [&mut b], 0, "safe-type");
    b.p.wait(0.3);
    b.p.typed(&format!("{}\n", &key[..34]));
    assert!(b.says("4 characters are missing"), "{:?}", key);
    // As somebody types who reads it from paper.
    b.p.ctrl('a');
    b.p.typed(&format!("{}\n", key.to_lowercase().replace('-', " ").replace('0', "o")));
    until(&mut [&mut b], "it is in", |d| d[0].done() && titles(d[0]) == ["Before the fire"]);
    assert!(b.app().over.is_none() && b.says("This device is approved"));
    // A new one ends the one before.
    b.p.rt.update(sandstone::account::open);
    click(&mut [&mut b], 0, "safe-new");
    until(&mut [&mut b], "there is another one", |d| d[0].app().sync.held.paper.is_some() && there(d[0], "safe-paper"));
    let new = paper(&mut b);
    assert_ne!(new, key);
    // The button does nothing until the server has the new one, so they press it until it does.
    let kept = |d: &Device| d.app().me().unwrap().saved && d.app().sync.held.paper.is_none();
    for _ in 0..200 {
        if there(&b, "safe-kept") { b.p.click("safe-kept") }
        b.step();
        std::thread::sleep(std::time::Duration::from_millis(20));
        if kept(&b) { break }
    }
    until(&mut [&mut b], "it is kept too", |d| kept(d[0]));
    drop(b);
    let mut c = next(&s, "ana@example.com");
    click(&mut [&mut c], 0, "safe-type");
    c.p.wait(0.3);
    c.p.typed(&format!("{key}\n"));
    until(&mut [&mut c], "the old one is nothing", |d| d[0].says("This isn\u{2019}t the newest recovery key"));
    // The file does as well.
    std::fs::write(&file, sandstone::safe::page(&new, "ana@example.com")).unwrap();
    c.p.click("safe-file");
    c.p.rt.resolve_file_dialog_files(Some(vec![file])).unwrap();
    until(&mut [&mut c], "it is in", |d| d[0].done() && titles(d[0]) == ["Before the fire"]);
}

#[test]
fn somebody_they_trust_helps() {
    let Some(s) = Server::start("friend") else { return };
    let mut a = ana(&s, &["Kept by a friend"]);
    let who = s.pays("bo@example.com");
    let mut b = careful(Device::new(&s));
    b.sign_in(&who);
    until(&mut [&mut a, &mut b], "both are there", |d| d.iter().all(|d| d.done()));
    a.p.rt.update(sandstone::account::open);
    click(&mut [&mut a, &mut b], 0, "safe-who");
    a.p.wait(0.3);
    a.p.typed("ana@example.com\n");
    assert!(a.says("That is your own address"));
    a.p.ctrl('a');
    a.p.typed("nobody@example.com\n");
    until(&mut [&mut a, &mut b], "nobody is there", |d| d[0].says("Nobody uses Sandstone with this address yet"));
    a.p.ctrl('a');
    a.p.typed("bo@example.com\n");
    until(&mut [&mut a, &mut b], "it shows their letters", |d| d[0].says("Is it really them?") && there(d[0], "safe-letters"));
    b.p.rt.update(sandstone::account::open);
    click(&mut [&mut a, &mut b], 1, "safe-code");
    until(&mut [&mut a, &mut b], "they see the same", |d| there(d[1], "safe-letters") && shown(d[1], "safe-letters") == shown(d[0], "safe-letters"));
    b.p.rt.update(sandstone::over::close);
    click(&mut [&mut a, &mut b], 0, "safe-same");
    until(&mut [&mut a, &mut b], "it is them", |d| d[0].says("bo@example.com can help you now") && d[0].app().me().unwrap().helper.is_some());
    // Every device is gone. What the server has of the secret opens nothing.
    drop(a);
    let mut c = next(&s, "ana@example.com");
    click(&mut [&mut b, &mut c], 1, "safe-help");
    until(&mut [&mut b, &mut c], "Bo is asked", |d| there(d[0], "safe-card") && d[1].says("was asked too"));
    assert_eq!(shown(&b, "card-letters"), letters(&c));
    click(&mut [&mut b, &mut c], 0, "card-yes");
    click(&mut [&mut b, &mut c], 1, "safe-same");
    until(&mut [&mut b, &mut c], "she is in", |d| d[1].done() && titles(d[1]) == ["Kept by a friend"]);
    assert!(titles(&b).is_empty() && !there(&b, "safe-card"), "Bo sees nothing of hers");
}

#[test]
fn starting_again_with_nothing_left() {
    let Some(s) = Server::start("anew") else { return };
    let mut a = ana(&s, &["Only on the old laptop", "For the studio"]);
    let bo = s.pays("bo@example.com");
    let mut b = careful(Device::new(&s));
    b.sign_in(&bo);
    let studio = a.p.rt.state.add_space("Studio");
    a.p.rt.state.add_space("Alone");
    let ours = a.app().notes.iter().find(|h| h.title == "For the studio").unwrap().id;
    a.p.rt.update(move |s, tx| s.move_note_to(ours, Some(studio), None, tx));
    until(&mut [&mut a, &mut b], "all is sent", |d| d.iter().all(|d| d.done()));
    a.invites(What::Space(studio), Level::Edit, "bo@example.com");
    until(&mut [&mut a, &mut b], "he is invited", |d| !d[1].app().me().unwrap().invites.is_empty());
    let id = b.app().me().unwrap().invites[0].id;
    b.p.rt.update(move |s, tx| sandstone::share::accept(s, id, tx));
    until(&mut [&mut a, &mut b], "he has it", |d| d.iter().all(|d| d.done()) && titles(d[1]) == ["For the studio"]);
    // The old laptop lies in a drawer.
    a.kind = true;
    let place = a.app().sync.place.clone();
    a.p.rt.update(|s, _| s.sync.line = None);
    let mut c = careful(Device::of(&s, with(&["On the new laptop"])));
    c.sign_in(&s.again("ana@example.com"));
    click(&mut [&mut b, &mut c], 1, "safe-again");
    c.p.wait(0.3);
    c.p.typed("ana@example.org\n");
    assert!(c.says("That isn\u{2019}t the address of this account"));
    c.p.ctrl('a');
    c.p.typed("ana@example.com\n");
    until(&mut [&mut b, &mut c], "there is a new recovery key, and the notes here go", |d| there(d[1], "safe-paper") && d[1].app().sync.held.paper.is_some() && !d[1].app().sync.held.dark && d[1].app().sync.now == Now::Here);
    click(&mut [&mut b, &mut c], 1, "safe-kept");
    until(&mut [&mut b, &mut c], "Bo is asked about her", |d| there(d[0], "safe-card") && d[0].says("for Studio?"));
    assert!(titles(&c) == ["On the new laptop"], "{:?}", titles(&c));
    c.p.rt.update(sandstone::account::open);
    click(&mut [&mut b, &mut c], 1, "safe-code");
    until(&mut [&mut b, &mut c], "she sees the same letters", |d| there(d[1], "safe-letters") && shown(d[1], "safe-letters") == shown(d[0], "card-letters"));
    c.p.rt.update(sandstone::over::close);
    click(&mut [&mut b, &mut c], 0, "card-yes");
    until(&mut [&mut b, &mut c], "the studio is back", |d| d.iter().all(|d| d.done()) && titles(d[1]) == ["For the studio", "On the new laptop"]);
    assert_eq!(s.sql("SELECT count(*) FROM items i JOIN spaces p ON p.id = i.space_id WHERE p.personal AND i.kind = 'note' AND NOT i.gone"), "1", "what nobody can open is gone");
    // Then somebody finds the old laptop. What is only there comes back, and nothing is there twice.
    a.p.rt.update(move |s, _| { s.sync.place = place; sandstone::sync::start(s, std::sync::Arc::new(|| {})) });
    click(&mut [&mut a, &mut b, &mut c], 2, "card-yes");
    until(&mut [&mut a, &mut b, &mut c], "all are there", |d| d.iter().all(|d| d.done()) && titles(d[2]).len() == 3);
    same(&mut [&mut a, &mut c]);
    assert_eq!(titles(&c), ["For the studio", "On the new laptop", "Only on the old laptop"]);
    assert!(c.app().spaces.iter().any(|x| x.name == "Alone") && c.app().spaces.len() == 2, "{:?}", c.app().spaces);
    // Writing goes on between all of them.
    b.p.rt.update(move |s, _| s.open_note(ours));
    assert!(b.p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    b.p.wait(0.2);
    let (x, y) = b.p.point(1, 5);
    b.p.rt.pointer_down(x, y);
    b.p.rt.pointer_up(x, y);
    b.p.frames(2);
    b.p.typed(" and more");
    until(&mut [&mut a, &mut b, &mut c], "it arrives", |d| d.iter().all(|d| d.done() && d.all().iter().any(|l| l.contains("and more"))));
}

/// Two new devices wait. One starts again with new keys, and lets the other in. What that one had heard until then was sealed with the old ones.
#[test]
fn one_waits_while_another_starts_again() {
    let Some(s) = Server::start("waited") else { return };
    let mut a = ana(&s, &["Only on the old laptop"]);
    a.p.rt.state.add_space("Alone");
    until(&mut [&mut a], "all is sent", |d| d[0].done());
    drop(a);
    let mut b = careful(Device::of(&s, with(&["On the tablet"])));
    let mut c = careful(Device::of(&s, with(&["On the new laptop"])));
    for d in [&mut b, &mut c] {
        d.sign_in(&s.again("ana@example.com"));
        until(&mut [d], "it waits", |d| d[0].app().sync.held.dark);
    }
    b.p.wait(0.5);
    click(&mut [&mut b, &mut c], 1, "safe-again");
    c.p.wait(0.3);
    c.p.typed("ana@example.com\n");
    until(&mut [&mut b, &mut c], "there is a new recovery key", |d| there(d[1], "safe-paper"));
    click(&mut [&mut b, &mut c], 1, "safe-kept");
    until(&mut [&mut b, &mut c], "the other one asks", |d| there(d[1], "safe-card"));
    click(&mut [&mut b, &mut c], 1, "card-yes");
    until(&mut [&mut b, &mut c], "it is asked whether they are the same", |d| there(d[0], "safe-same"));
    click(&mut [&mut b, &mut c], 0, "safe-same");
    until(&mut [&mut b, &mut c], "both have both", |d| d.iter().all(|d| d.done() && titles(d) == ["On the new laptop", "On the tablet"]));
    same(&mut [&mut b, &mut c]);
}

/// The two of them, both in.
fn both_in(s: &Server) -> (Device, Device) {
    let mut a = ana(s, &["First"]);
    let mut b = next(s, "ana@example.com");
    click(&mut [&mut a, &mut b], 0, "card-yes");
    click(&mut [&mut a, &mut b], 1, "safe-same");
    same(&mut [&mut a, &mut b]);
    until(&mut [&mut a, &mut b], "the window goes", |d| d[1].app().over.is_none());
    (a, b)
}

/// Types letters on a new device.
fn types(s: &Server, key: &str) -> Device {
    let mut c = next(s, "ana@example.com");
    click(&mut [&mut c], 0, "safe-type");
    c.p.wait(0.3);
    c.p.typed(&format!("{key}\n"));
    c
}

/// The laptop with the first recovery key fell into the sea, and nobody ever wrote that key down. The phone is about to be signed out too.
#[test]
fn the_last_device_signs_out_and_never_had_the_recovery_key() {
    let Some(s) = Server::start("lastone") else { return };
    let (mut a, mut b) = both_in(&s);
    let first = paper(&mut a);
    drop(a);
    assert!(b.app().sync.held.paper.is_none());
    b.p.rt.update(sandstone::account::open);
    click(&mut [&mut b], 0, "account-out");
    until(&mut [&mut b], "it shows a new one before that", |d| there(d[0], "safe-paper") && d[0].app().sync.held.paper.is_some() && d[0].says("I saved it, sign out"));
    let new = paper(&mut b);
    assert!(new != first && b.app().me().is_some());
    click(&mut [&mut b], 0, "safe-kept");
    until(&mut [&mut b], "it is signed out", |d| d[0].app().me().is_none());
    drop(b);
    let mut c = types(&s, &new);
    until(&mut [&mut c], "the new one opens everything", |d| d[0].done() && titles(d[0]) == ["First"]);
    drop(c);
    let mut c = types(&s, &first);
    until(&mut [&mut c], "the first is nothing", |d| d[0].says("This isn\u{2019}t the newest recovery key"));
}

/// Both show a recovery key at the same time. Only one of them can count, and nobody keeps the other.
#[test]
fn two_devices_show_a_recovery_key() {
    let Some(s) = Server::start("twokeys") else { return };
    let (mut a, mut b) = both_in(&s);
    a.p.click("safe-open");
    until(&mut [&mut a, &mut b], "the first shows its own", |d| there(d[0], "safe-paper") && d[0].says("Save as a file") && d[0].app().sync.held.paper.is_some());
    a.p.wait(0.5);
    b.p.rt.update(sandstone::account::open);
    click(&mut [&mut a, &mut b], 1, "safe-show");
    until(&mut [&mut a, &mut b], "the second shows another", |d| there(d[1], "safe-paper") && d[1].app().sync.held.paper.is_some());
    let (old, new) = (paper(&mut a), paper(&mut b));
    assert_ne!(old, new);
    click(&mut [&mut a, &mut b], 0, "safe-kept");
    until(&mut [&mut a, &mut b], "it says that there is a newer one", |d| d[0].says("There is a newer recovery key"));
    assert!(!a.app().me().unwrap().saved && a.app().sync.held.paper.is_none(), "nobody has kept anything yet");
    click(&mut [&mut a, &mut b], 1, "safe-kept");
    until(&mut [&mut a, &mut b], "that one is kept", |d| d.iter().all(|d| d.app().me().unwrap().saved));
    drop((a, b));
    let mut c = types(&s, &new);
    until(&mut [&mut c], "it opens everything", |d| d[0].done() && titles(d[0]) == ["First"]);
}

/// The only device is signed out on our side, writes on, and signs in again. It still has its key and asks nobody.
#[test]
fn a_device_signed_out_elsewhere_comes_back() {
    let Some(s) = Server::start("cameback") else { return };
    let mut a = ana(&s, &["First"]);
    s.sql("DELETE FROM devices");
    a.p.rt.update(|s, _| s.sync.line = None);
    let place = s.url.clone();
    a.p.rt.update(move |s, _| { s.sync.place = Some(place); sandstone::sync::start(s, std::sync::Arc::new(|| {})) });
    until(&mut [&mut a], "it is out", |d| d[0].app().me().is_none());
    a.p.rt.update(|s, tx| { sandstone::over::close(s, tx); s.new_note(tx) });
    a.p.wait(0.2);
    a.p.typed("Written meanwhile");
    a.p.wait(0.8);
    a.sign_in(&s.again("ana@example.com"));
    until(&mut [&mut a], "it goes on", |d| d[0].done());
    assert!(!a.app().sync.held.dark && a.app().sync.held.letters.is_none(), "it asks nobody to be let in");
    let mut b = next(&s, "ana@example.com");
    click(&mut [&mut a, &mut b], 0, "card-yes");
    click(&mut [&mut a, &mut b], 1, "safe-same");
    same(&mut [&mut a, &mut b]);
    assert_eq!(titles(&b), ["First", "Written meanwhile"]);
}

/// Everything there is, with words that are easy to find, and then a look into every table and every file of the server.
#[test]
fn nothing_readable_is_on_the_server() {
    let Some(s) = Server::start("dark") else { return };
    let mut a = ana(&s, &["Zebra title"]);
    let studio = a.p.rt.state.add_space("Zebra space");
    a.p.rt.update(move |s, tx| {
        let f = s.add_folder_to("Zebra folder", None, Some(studio));
        let id = s.notes[0].id;
        s.add_tag(id, "zebratag");
        s.move_note_to(id, Some(studio), Some(f), tx);
    });
    a.p.rt.update(|s, tx| s.new_note(tx));
    a.p.wait(0.2);
    a.p.typed("Zebra words that somebody typed\n");
    let px: Vec<u8> = (0..60 * 40 * 4).map(|i| (i * 7 % 251) as u8).collect();
    a.p.rt.paste_content(rune::ClipboardContent::new("").with_image(rune::ClipboardImage::from_rgba(60, 40, &px).unwrap()));
    a.p.wait(0.5);
    // The picture comes after the words, and until then a part of it is in a file beside its place.
    until(&mut [&mut a], "all is sent", |d| d[0].done() && s.sql("SELECT count(*) FROM files WHERE stored") == "1");
    let dump = s.dump().to_lowercase();
    assert!(dump.contains("ana@example.com"), "the dump has what it should have");
    for at in dump.match_indices("zebra").map(|(i, _)| i) { panic!("{}", &dump[at.saturating_sub(200)..(at + 100).min(dump.len())]) }
    // Files are beside it.
    let mut left = vec![s.dir.join("storage/app")];
    let mut files = 0;
    while let Some(d) = left.pop() {
        for f in std::fs::read_dir(d).unwrap().flatten() {
            if f.path().is_dir() { left.push(f.path()); continue }
            files += 1;
            let b = std::fs::read(f.path()).unwrap();
            assert!(b[0] == 1 && !b.windows(4).any(|w| w == b"\x89PNG" || w == b"IHDR"), "{:?} can be read", f.path());
        }
    }
    assert!(files > 0, "the picture is there");
}

/// What the last version without keys left, opened with this one. `more` changes it before that.
fn from_before(s: &Server, old: &std::path::Path, name: &str, more: &str) -> Device {
    let to = s.dir.join(name);
    std::fs::copy(old.join(name), &to).unwrap();
    rusqlite::Connection::open(&to).unwrap().execute_batch(more).unwrap();
    let mut d = careful(Device::of(s, App::at(&to)));
    d.secret = d.app().saver.hand().with(|x| Ok(x.sync().unwrap().0.query_row("SELECT secret FROM sync", [], |r| r.get::<_, String>(0)).unwrap())).unwrap();
    d
}

/// What the last version without keys and its server left behind, in `data/before`, opened with this one.
#[test]
fn notes_from_before_there_were_keys() {
    let old = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/before");
    let Some(s) = Server::with("before", Some(&old)) else { return };
    let open = |name: &str| from_before(&s, &old, name, "");
    let readable = || s.dump().to_lowercase().matches("old ").count() + s.sql("SELECT count(*) FROM updates WHERE get_byte(data, 0) <> 1").parse::<usize>().unwrap() + s.sql("SELECT count(*) FROM uses WHERE box IS NULL").parse::<usize>().unwrap();
    assert!(readable() > 5, "there is something to seal");
    let (mut a, mut b) = (open("ana.notes"), open("bo.notes"));
    let was = a.all();
    assert!(was.len() == 6 && !b.all().is_empty());
    until(&mut [&mut a, &mut b], "nothing can be read there any more", |d| d.iter().all(|d| d.done() && d.app().me().unwrap().spaces.iter().all(|x| x.ring.as_ref().is_some_and(|r| r.bare.is_empty() && r.has > 0))));
    a.p.wait(1.0);
    until(&mut [&mut a, &mut b], "it is quiet", |d| d.iter().all(|d| d.done()));
    assert_eq!(readable(), 0, "{}", s.dump().lines().filter(|l| l.to_lowercase().contains("old ")).collect::<Vec<_>>().join("\n"));
    // Nobody was asked anything, nothing changed, and both go on together.
    assert_eq!(a.all(), was);
    assert!(!there(&a, "safe-card") && !there(&b, "safe-card") && a.app().sync.held.strangers.is_empty() && b.app().sync.held.strangers.is_empty());
    let ours = b.app().notes[0].id;
    b.p.rt.update(move |s, _| s.open_note(ours));
    assert!(b.p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    b.p.wait(0.2);
    let (x, y) = b.p.point(1, 5);
    b.p.rt.pointer_down(x, y);
    b.p.rt.pointer_up(x, y);
    b.p.frames(2);
    b.p.key(rune::Key::End).typed(" and after");
    until(&mut [&mut a, &mut b], "she sees it", |d| d.iter().all(|d| d.done()) && d[0].all().iter().any(|l| l.contains("by both of us and after")));
    // Their phone was somewhere without a connection, with the last version and something written meanwhile. It asks to be let in
    // and keeps all of it.
    let mut c = open("phone.notes");
    until(&mut [&mut a, &mut b, &mut c], "it asks", |d| d[2].app().sync.held.letters.is_some() && there(d[0], "safe-card"));
    assert!(titles(&c).contains(&"Old train".to_owned()) && !titles(&a).contains(&"Old train".to_owned()));
    if !there(&c, "safe-same") { c.p.rt.update(|s, tx| sandstone::safe::open(s, sandstone::safe::Step::Door, tx)); }
    click(&mut [&mut a, &mut b, &mut c], 0, "card-yes");
    click(&mut [&mut a, &mut b, &mut c], 2, "safe-same");
    until(&mut [&mut a, &mut b, &mut c], "all of it is everywhere", |d| d.iter().all(|d| d.done()) && titles(d[0]).contains(&"Old train".to_owned())
        && d.iter().all(|d| d.all().iter().any(|l| l.contains("and after") && l.contains("and on the train"))));
    same(&mut [&mut a, &mut c]);
    assert_eq!(readable(), 0);
    // The picture is sealed too, and a new device gets it.
    let mut e = next(&s, "ana@example.com");
    click(&mut [&mut a, &mut c, &mut e], 0, "card-yes");
    click(&mut [&mut a, &mut c, &mut e], 2, "safe-same");
    let pic = a.app().notes.iter().find_map(|h| h.picture).unwrap();
    until(&mut [&mut a, &mut c, &mut e], "the picture is there", |d| d[2].app().saver.hand().with(move |x| Ok(x.file(pic).is_ok_and(|b| b.starts_with(b"\x89PNG")))).unwrap());
}

/// Before there were keys the server let somebody remove a folder with things still in it. On the devices they are outside, but the server
/// goes on saying that they are in it. Nobody will ever have a key of that folder, and they get theirs all the same.
#[test]
fn things_in_a_folder_that_went_before_there_were_keys() {
    let old = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/before");
    let Some(s) = Server::with("went", Some(&old)) else { return };
    let (note, his) = (1, 2);
    let id = |what: &str| s.sql(&format!("SELECT id FROM items WHERE kind = '{what}'")).trim().to_owned();
    let (folder, canvas) = (id("folder"), id("canvas"));
    // One had the folder of the first note in it and the canvas, the other one a note of the shared space.
    let inside = [(77_001, format!("{folder}, {canvas}")), (77_002, his.to_string())];
    for (gone, all) in &inside {
        s.sql(&format!("INSERT INTO items (id, space_id, kind, parent, data, gone, by_id, at, seq, moves) SELECT {gone}, space_id, 'folder', 0, '{{}}', true, by_id, at, 1, 1 FROM items WHERE id IN ({all}) LIMIT 1;
            UPDATE items SET parent = {gone} WHERE id IN ({all})"));
    }
    let moved = inside.iter().map(|(gone, all)| format!("UPDATE known SET parent = {gone} WHERE item IN ({all});")).collect::<String>();
    let open = |name: &str| from_before(&s, &old, name, &moved);
    let (mut a, mut b) = (open("ana.notes"), open("bo.notes"));
    let (was, theirs) = (a.all(), b.all());
    until(&mut [&mut a, &mut b], "all of it is sealed", |d| d.iter().all(|d| d.done() && d.app().me().unwrap().spaces.iter().all(|x| x.ring.as_ref().is_some_and(|r| r.bare.is_empty() && r.has > 0))));
    assert_eq!(s.sql("SELECT count(*) FROM updates WHERE get_byte(data, 0) <> 1").trim(), "0");
    let parent = |id: &str| s.sql(&format!("SELECT parent FROM items WHERE id = {id}")).trim().to_owned();
    assert_eq!([&folder, &canvas, &his.to_string()].map(|x| parent(x)), ["0", "0", "0"], "the server has them outside too");
    assert_eq!(parent(&note.to_string()), folder, "what is in a folder that is there stays in it");
    assert!(a.all() == was && b.all() == theirs, "nothing changed");
    // A new device gets all of it, at the same places.
    let mut e = next(&s, "ana@example.com");
    click(&mut [&mut a, &mut b, &mut e], 0, "card-yes");
    click(&mut [&mut a, &mut b, &mut e], 2, "safe-same");
    until(&mut [&mut a, &mut b, &mut e], "the new one has all", |d| d.iter().all(|d| d.done()) && d[2].all() == was);
}

/// One of two updates, and puts a shared note into a folder there. The other one updates later, and has it as it was before there were keys.
#[test]
fn a_note_that_was_moved_before_the_other_one_updated() { moved_as_they_update("later", false) }

/// The same while both update at the same moment, so the other one is just giving that note a key too.
#[test]
fn a_note_that_was_moved_while_both_update() { moved_as_they_update("both", true) }

fn moved_as_they_update(name: &str, together: bool) {
    let old = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/before");
    let Some(s) = Server::with(name, Some(&old)) else { return };
    let mut b = from_before(&s, &old, "bo.notes", "");
    let first = together.then(|| from_before(&s, &old, "ana.notes", ""));
    let sealed = |d: &Device| d.done() && d.app().me().unwrap().spaces.iter().all(|x| x.ring.as_ref().is_some_and(|r| r.bare.is_empty() && r.has > 0));
    if !together { until(&mut [&mut b], "his is sealed", |d| sealed(d[0])) }
    let studio = b.app().notes[0].space.unwrap();
    let folder = b.p.rt.state.add_folder_to("Moved", None, Some(studio));
    b.p.rt.update(move |s, tx| s.move_note_to(2, Some(studio), Some(folder), tx));
    if !together { until(&mut [&mut b], "it is there", |d| d[0].done()) }
    let mut a = first.unwrap_or_else(|| from_before(&s, &old, "ana.notes", ""));
    until(&mut [&mut a, &mut b], "both are done", |d| d.iter().all(|d| sealed(d)) && d[0].app().notes.iter().any(|n| n.id == 2 && n.folder == Some(folder)));
    let one = |d: &Device| d.all().into_iter().filter(|l| l.contains("by both of us")).collect::<Vec<_>>();
    assert!(one(&a).len() == 1 && one(&a) == one(&b), "{:?} {:?}", one(&a), one(&b));
}

/// Whoever says yes to a card knows everything that they said yes to.
#[test]
fn a_card_names_everything_it_gives() {
    let Some(s) = Server::start("names") else { return };
    let mut a = careful(ana(&s, &["Mine"]));
    let mut all: Vec<u64> = (1..=14).map(|i| a.p.rt.state.add_folder(&format!("Folder{i}"), None)).collect();
    until(&mut [&mut a], "they are there", |d| d[0].done());
    // One that this device never heard of.
    all.insert(3, 4242);
    let (at, me) = (a.app().me().unwrap().personal().unwrap(), s.sql("SELECT id FROM users WHERE email = 'ana@example.com'"));
    let public: String = Pair::new().public.0.iter().map(|b| format!("{b:02x}")).collect();
    s.sql(&format!("INSERT INTO users (id, email, name, created_at, public, agent_of) VALUES (900001, 'agent900001', 'Claude', 1, '\\x{public}', {me}); INSERT INTO agents (user_id, kind, web) VALUES (900001, 'claude', true)"));
    for item in &all { s.sql(&format!("INSERT INTO lets (agent_id, space_id, item_id, level) VALUES (900001, {at}, {item}, 1)")); }
    let given = |d: &Device| d.app().sync.held.given.iter().map(|x| x.2 as u64).collect::<Vec<_>>();
    let known = |a: &mut Device| a.ask("PATCH", "/me", Some(&json!({ "name": "Ana B" }))).unwrap();
    known(&mut a);
    let mut had = Vec::new();
    for many in [12, 3] {
        until(&mut [&mut a], "the card", |d| there(d[0], "safe-card") && given(d[0]).len() == had.len());
        a.p.wait(0.5);
        let named: Vec<u64> = all.iter().copied().filter(|id| match a.app().folder(*id) {
            // Followed by what stands after a name in a sentence, so that Folder1 isn't found in Folder12.
            Some(f) => [",", ".", " and", "?"].iter().any(|e| a.says(&format!("{}{e}", f.name))),
            None => a.says("something that isn\u{2019}t on this device"),
        }).collect();
        assert_eq!(named.len(), many, "{named:?}");
        click(&mut [&mut a], 0, "card-yes");
        until(&mut [&mut a], "it is given", |d| given(d[0]).len() == had.len() + many);
        had.extend(named);
        had.sort_unstable();
        let mut now = given(&a);
        now.sort_unstable();
        assert_eq!(now, had, "something was given that the card didn\u{2019}t name");
    }
    a.p.wait(1.0);
    assert!(!there(&a, "safe-card"));
}

/// The same with thousands of notes, which the last version without keys left in `BEFORE`. See docs/releasing.md.
#[test]
fn a_large_account_from_before_there_were_keys() {
    let Some(old) = std::env::var_os("BEFORE").map(std::path::PathBuf::from) else { return };
    let Some(s) = Server::with("large", Some(&old)) else { return };
    let open = |name: &str| {
        let to = s.dir.join(name);
        std::fs::copy(old.join(name), &to).unwrap();
        let t = std::time::Instant::now();
        let mut d = careful(Device::of(&s, App::at(&to)));
        eprintln!("{name} opens in {:?}", t.elapsed());
        d.secret = d.app().saver.hand().with(|x| Ok(x.sync().unwrap().0.query_row("SELECT secret FROM sync", [], |r| r.get::<_, String>(0)).unwrap())).unwrap();
        d
    };
    // Everything in a note, a folder and a space, in an order that doesn't depend on who asks.
    let long = |all: &mut [&mut Device], what: &str, f: &dyn Fn(&[&mut Device]) -> bool| {
        let t = std::time::Instant::now();
        while !f(all) {
            assert!(t.elapsed().as_secs() < 400, "{what}: {:?}", all.iter().map(|d| (d.app().notes.len(), d.app().sync.left, d.app().sync.now.clone())).collect::<Vec<_>>());
            for d in all.iter_mut() { d.step() }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        eprintln!("{what}: {:.1} s", t.elapsed().as_secs_f32());
    };
    let readable = || s.sql("SELECT (SELECT count(*) FROM updates WHERE get_byte(data, 0) <> 1) + (SELECT count(*) FROM uses WHERE box IS NULL) + (SELECT count(*) FROM items WHERE data::text LIKE '%Old %')").parse::<usize>().unwrap();
    let (mut a, mut b) = (open("ana.notes"), open("bo.notes"));
    let (was, his) = (a.all(), b.all());
    let there_was = readable();
    eprintln!("{} notes with Ana, {} with Bo, {there_was} things to seal", was.len(), his.len());
    assert!(there_was >= a.app().notes.len(), "there is something to seal");
    let sealed = |d: &Device| d.done() && d.app().me().is_some_and(|m| m.spaces.iter().all(|x| x.ring.as_ref().is_some_and(|r| r.bare.is_empty() && r.has > 0)));
    long(&mut [&mut a, &mut b], "all of it is sealed", &|d| d.iter().all(|d| sealed(d)));
    a.p.wait(1.0);
    long(&mut [&mut a, &mut b], "it is quiet", &|d| d.iter().all(|d| d.done()));
    assert_eq!(readable(), 0);
    assert!(a.all() == was && b.all() == his, "nothing changed");
    // Her laptop was closed since before the update. It is let in once, and has the same.
    let mut c = open("laptop.notes");
    long(&mut [&mut a, &mut b, &mut c], "the laptop asks", &|d| d[2].app().sync.held.letters.is_some() && there(d[0], "safe-card"));
    if !there(&c, "safe-same") { c.p.rt.update(|s, tx| sandstone::safe::open(s, sandstone::safe::Step::Door, tx)); }
    click(&mut [&mut a, &mut b, &mut c], 0, "card-yes");
    click(&mut [&mut a, &mut b, &mut c], 2, "safe-same");
    long(&mut [&mut a, &mut b, &mut c], "the laptop has all", &|d| d.iter().all(|d| d.done()) && d[2].app().sync.held.letters.is_none());
    assert!(c.all() == was, "the laptop has the same");
    // And a new one gets everything from the server.
    let mut n = next(&s, "ana@example.com");
    click(&mut [&mut a, &mut b, &mut n], 0, "card-yes");
    click(&mut [&mut a, &mut b, &mut n], 2, "safe-same");
    long(&mut [&mut a, &mut b, &mut n], "a new computer has all", &|d| d[2].done() && d[2].app().notes.len() == d[0].app().notes.len());
    assert!(n.all() == was, "the new one has the same");
    assert_eq!(readable(), 0);
}

/// Accounts of two people that were left by the last version without keys after random work, in `BEFORE_ALL/NUMBER`. See docs/releasing.md.
#[test]
fn accounts_from_before_after_anything_at_all() {
    if let Some(all) = std::env::var_os("BEFORE_ALL").map(std::path::PathBuf::from) {
        let seed = std::env::var("SEED").unwrap();
        return updates(&all.join(&seed), &seed);
    }
    // Four in which something was moved while there was no connection, and that didn't get through once.
    let all = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/messy");
    for seed in ["1", "3", "11", "35"] { updates(&all.join(seed), seed) }
}

fn updates(old: &std::path::Path, seed: &str) {
    let Some(s) = Server::with(&format!("any{seed}"), Some(old)) else { return };
    let sealed = |d: &Device| d.done() && d.app().me().is_some_and(|m| m.spaces.iter().all(|x| x.ring.as_ref().is_some_and(|r| r.bare.is_empty() && r.has > 0)));
    let (mut a, mut b) = (from_before(&s, old, "ana.notes", ""), from_before(&s, old, "bo.notes", ""));
    let (was, his) = (a.all(), b.all());
    until(&mut [&mut a, &mut b], "all of it is sealed", |d| d.iter().all(|d| sealed(d)));
    a.p.wait(1.0);
    until(&mut [&mut a, &mut b], "it is quiet", |d| d.iter().all(|d| sealed(d)));
    // The server tells of a note that came in from another space a second later.
    until(&mut [&mut a, &mut b], "nothing can be read there", |d| d.iter().all(|d| sealed(d)) && s.sql("SELECT count(*) FROM updates WHERE get_byte(data, 0) <> 1").trim() == "0");
    // Odd ones had something that wasn't sent, so there is news for the others.
    // Every word. The title and the first words that a list shows can have been a letter behind.
    let words = |all: Vec<String>| all.iter().map(|l| match l.split_once(" preview ") { Some((_, rest)) => format!("{} {}", l.split(' ').nth(1).unwrap(), rest.split_once('\n').map_or("", |x| x.1)), None => l.clone() }).collect::<std::collections::BTreeSet<_>>();
    if seed.parse::<u64>().unwrap() % 2 == 0 {
        let (was, his) = (words(was), words(his));
        // The last version could lose a shared note on one computer, and that one comes back.
        for (now, then) in [(words(a.all()), &was), (words(b.all()), &his)] {
            assert_eq!(then.difference(&now).collect::<Vec<_>>(), Vec::<&String>::new(), "gone");
            assert_eq!(now.iter().filter(|l| !was.contains(*l) && !his.contains(*l)).collect::<Vec<_>>(), Vec::<&String>::new(), "nobody had that");
        }
    }
    let mut c = from_before(&s, old, "laptop.notes", "");
    until(&mut [&mut a, &mut b, &mut c], "the laptop asks", |d| d[2].app().sync.held.letters.is_some() && there(d[0], "safe-card"));
    if !there(&c, "safe-same") { c.p.rt.update(|s, tx| sandstone::safe::open(s, sandstone::safe::Step::Door, tx)); }
    click(&mut [&mut a, &mut b, &mut c], 0, "card-yes");
    click(&mut [&mut a, &mut b, &mut c], 2, "safe-same");
    until(&mut [&mut a, &mut b, &mut c], "the laptop has all", |d| d.iter().all(|d| d.done()) && words(d[0].all()) == words(d[2].all()));
    let mut n = next(&s, "ana@example.com");
    click(&mut [&mut a, &mut b, &mut n], 0, "card-yes");
    click(&mut [&mut a, &mut b, &mut n], 2, "safe-same");
    until(&mut [&mut a, &mut b, &mut c, &mut n], "a new computer has all", |d| d.iter().all(|d| d.done()) && words(d[0].all()) == words(d[3].all()) && words(d[0].all()) == words(d[2].all()));
    // What they share is the same for both.
    let shared = |d: &Device| words(d.all()).into_iter().filter(|l| l.contains(" in Studio")).collect::<Vec<_>>();
    assert_eq!(shared(&a), shared(&b));
}
