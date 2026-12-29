//! Several devices and the real server.
mod common;
#[path = "common/server.rs"]
mod server;

use common::*;
use rune::Key;
use rune_json::json;
use sandstone::who::Card;
use sandstone::apps::canvas::{Canvas, Thing};
use sandstone::doc::{Data, Doc, Kind, new_id};
use sandstone::store::{Head, Save, Sqlite, Write};
use sandstone::sync::line::{Now, Trouble};
use sandstone::{sample, sync};
use server::*;

fn with(store: Vec<Vec<Data>>) -> sandstone::app::App {
    sandstone::app::App::new(Box::new(filled(Sqlite::in_memory().unwrap(), store)))
}

fn note(title: &str, lines: &[&str]) -> Vec<Data> {
    std::iter::once(Data::new(Kind::Title, title)).chain(lines.iter().map(|l| text(l))).collect()
}

/// Puts the caret at the end of a line.
fn at(d: &mut Device, line: usize) {
    let b = &d.p.rt.state.doc.blocks()[line];
    let (id, end) = (b.id, b.edit.text.len());
    d.p.rt.state.doc.caret(id, end);
    d.step();
}

fn lines(d: &Device) -> Vec<String> {
    d.app().doc.blocks().iter().map(|b| b.edit.text.to_string()).collect()
}

#[test]
fn notes_from_before_come_to_a_new_device() {
    let Some(s) = Server::start("first") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, with(vec![sample::brief(), note("Second", &["b", "c"])]));
    let mut b = Device::new(&s);
    let f = a.p.rt.state.add_folder("Plans", None);
    a.p.rt.state.add_folder("Old", Some(f));
    a.sign_in(&ana);
    let again = s.again("ana@example.com");
    b.sign_in(&again);
    same(&mut [&mut a, &mut b]);
    assert_eq!((b.app().notes.len(), b.app().folders.len()), (2, 2));
    // And what is written in one is in the other.
    let first = b.app().notes[0].id;
    b.p.rt.state.open_note(first);
    until(&mut [&mut b], "it is open", |d| d[0].app().open.is_some());
    at(&mut b, 1);
    b.p.typed(" and more");
    same(&mut [&mut a, &mut b]);
    assert!(a.all().concat().contains("and more"));
}

#[test]
fn two_write_in_the_same_note() {
    let Some(s) = Server::start("both") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, with(vec![note("Shared", &["one", "two", "three"])]));
    let mut b = Device::new(&s);
    a.sign_in(&ana);
    b.sign_in(&s.again("ana@example.com"));
    same(&mut [&mut a, &mut b]);
    let id = a.app().notes[0].id;
    for d in [&mut a, &mut b] {
        d.p.rt.state.open_note(id);
    }
    until(&mut [&mut a, &mut b], "both have it open", |d| d.iter().all(|d| d.app().open.is_some() && d.app().doc.len() == 4));
    at(&mut a, 1);
    at(&mut b, 3);
    for i in 0..12 {
        a.p.typed(&(i % 10).to_string());
        b.p.typed("x");
        a.step();
        b.step();
        std::thread::sleep(std::time::Duration::from_millis(4));
    }
    b.p.key(Key::Enter);
    b.p.typed("new line");
    same(&mut [&mut a, &mut b]);
    assert_eq!(lines(&a), ["Shared", "one012345678901", "two", "threexxxxxxxxxxxx", "new line"]);
    assert_eq!(lines(&b), lines(&a));
    // Where each of them writes hasn't moved.
    assert_eq!((a.p.caret(), b.p.caret()), ((1, 15), (4, 8)));
    // Undo takes back what was done here, and nothing that somebody else did.
    for _ in 0..30 {
        a.p.ctrl('z');
    }
    same(&mut [&mut a, &mut b]);
    assert_eq!(lines(&b), ["Shared", "one", "two", "threexxxxxxxxxxxx", "new line"]);
}

#[test]
fn what_was_written_without_a_connection_comes_together() {
    let Some(mut s) = Server::start("offline") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, with(vec![note("Trip", &["pack", "book"]), note("Other", &["x"])]));
    let mut b = Device::new(&s);
    a.sign_in(&ana);
    b.sign_in(&s.again("ana@example.com"));
    same(&mut [&mut a, &mut b]);
    let id = a.app().notes.iter().find(|h| h.title == "Trip").unwrap().id;
    let other = a.app().notes.iter().find(|h| h.title == "Other").unwrap().id;
    s.down();
    until(&mut [&mut a, &mut b], "both are offline", |d| d.iter().all(|d| d.app().sync.now == Now::Offline));
    for d in [&mut a, &mut b] {
        d.p.rt.state.open_note(id);
    }
    until(&mut [&mut a, &mut b], "both have it open", |d| d.iter().all(|d| d.app().open.as_ref().is_some_and(|h| h.id == id)));
    at(&mut a, 1);
    a.p.typed(" shirts");
    at(&mut b, 1);
    b.p.typed("\ntickets");
    b.p.wait(1.0);
    a.p.wait(1.0);
    // One moves a note into a new folder, the other pins it.
    let f = a.p.rt.state.add_folder("Travel", None);
    a.p.rt.update(|s, tx| s.move_note(other, Some(f), tx));
    b.p.rt.state.pin(other);
    a.step();
    b.step();
    s.back();
    same(&mut [&mut a, &mut b]);
    assert_eq!(lines(&a), ["Trip", "pack shirts", "tickets", "book"]);
    let h = b.app().notes.iter().find(|h| h.id == other).unwrap();
    assert!(h.pinned && h.folder == Some(f), "{h:?}");
}

#[test]
fn a_shared_space_and_leaving_it() {
    let Some(s) = Server::start("shared") else { return };
    let (ana, bo) = (s.pays("ana@example.com"), s.pays("bo@example.com"));
    let mut a = Device::of(&s, with(vec![note("Ours", &["hello"]), note("Mine", &["private"])]));
    let mut b = Device::of(&s, with(vec![note("Bo\u{2019}s own", &["private too"])]));
    a.sign_in(&ana);
    b.sign_in(&bo);
    let studio = a.p.rt.state.add_space("Studio");
    let ours = a.app().notes.iter().find(|h| h.title == "Ours").unwrap().id;
    a.p.rt.update(|s, tx| s.move_note_to(ours, Some(studio), None, tx));
    until(&mut [&mut a, &mut b], "both are done", |d| d.iter().all(|d| d.done()));
    a.ask("POST", &format!("/spaces/{studio}/invites"), Some(&json!({ "email": "bo@example.com" }))).unwrap();
    until(&mut [&mut a, &mut b], "the invitation is there", |d| !d[1].app().sync.me.as_ref().unwrap().invites.is_empty());
    let i = b.app().sync.me.as_ref().unwrap().invites[0].id;
    b.ask("POST", &format!("/invites/{i}"), None).unwrap();
    until(&mut [&mut a, &mut b], "the note is there", |d| d[1].app().notes.len() == 2 && d[1].done());
    let all = b.all().concat();
    assert!(all.contains("Ours in Studio/-") && all.contains("hello") && !all.contains("Mine"), "{all}");
    // Bo writes there, and Ana sees it.
    b.p.rt.state.open_note(ours);
    until(&mut [&mut b], "it is open", |d| d[0].app().open.as_ref().is_some_and(|h| h.id == ours));
    at(&mut b, 1);
    b.p.typed(" from Bo");
    until(&mut [&mut a, &mut b], "Ana has it", |d| d[0].all().concat().contains("hello from Bo"));
    // Bo is taken out while the note is open.
    let id = b.app().sync.me.as_ref().unwrap().id;
    a.ask("DELETE", &format!("/spaces/{studio}/people/{id}"), None).unwrap();
    until(&mut [&mut a, &mut b], "it is gone", |d| d[1].app().notes.len() == 1 && d[1].app().spaces.is_empty() && d[1].app().open.is_none() && d[1].done());
    assert!(a.all().concat().contains("hello from Bo"));
}

#[test]
fn pictures_come_too() {
    let Some(s) = Server::start("files") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, with(vec![note("Photos", &["here"])]));
    let mut b = Device::new(&s);
    a.sign_in(&ana);
    b.sign_in(&s.again("ana@example.com"));
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/pictures");
    let png = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()).find(|f| f.extension().is_some_and(|e| e == "jpg")).unwrap();
    let png = std::fs::read(png).unwrap();
    at(&mut a, 1);
    a.p.rt.update({ let png = png.clone(); move |s, tx| sandstone::pictures::add_png(s, &png, tx) });
    same(&mut [&mut a, &mut b]);
    let file = a.app().doc.blocks().iter().find_map(|b| if let Kind::Picture(p) = b.kind { Some(p.file) } else { None }).unwrap();
    until(&mut [&mut a, &mut b], "the picture is there", |d| d[1].app().saver.hand().file(file).is_ok_and(|x| x[..] == png[..]));
}

/// A file that the server wouldn't take stays here, keeps nothing else waiting, and the other device says where it is.
#[test]
fn a_file_too_large_for_the_server_stays_where_it_is() {
    let Some(s) = Server::start("largefile") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, with(vec![note("Films", &["here"])]));
    let mut b = Device::new(&s);
    a.sign_in(&ana);
    b.sign_in(&s.again("ana@example.com"));
    let dir = std::env::temp_dir().join(format!("sandstone-largefile-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (film, small) = (dir.join("Film.mov"), dir.join("Small.bin"));
    std::fs::File::create(&film).unwrap().set_len((100 << 20) + 1).unwrap();
    std::fs::write(&small, [1, 0, 2]).unwrap();
    at(&mut a, 1);
    a.p.rt.update(move |s, tx| sandstone::pictures::add_files(s, &[film, small], tx));
    std::fs::remove_dir_all(&dir).unwrap();
    same(&mut [&mut a, &mut b]);
    let atts: Vec<_> = a.app().doc.blocks().iter().filter_map(|b| if let Kind::File(a) = b.kind { Some(a) } else { None }).collect();
    assert_eq!(atts.len(), 2);
    until(&mut [&mut a, &mut b], "the small one is there", |d| d[1].app().saver.hand().file(atts[1].file).is_ok());
    assert!(b.app().saver.hand().file(atts[0].file).is_err() && a.app().saver.hand().file(atts[0].file).is_ok());
    a.p.frames(3);
    assert!(a.p.rt.elements().iter().any(|e| e.text.as_deref() == Some("MOV, 105 MB, not synced")));
    let id = named(&b, "Films");
    open(&mut b, id);
    b.p.rt.update(move |s, tx| sandstone::see::open(s, "Film".into(), atts[0], tx));
    until(&mut [&mut b], "it says where the film is", |d| d[0].p.rt.elements().iter().any(|e| e.text.as_deref() == Some("Files over 100 MB stay on the device where they were added")));
}

/// Opens a note and waits until it is there.
fn open(d: &mut Device, id: u64) {
    d.p.rt.state.open_note(id);
    until(&mut [d], "it is open", |d| d[0].app().open.as_ref().is_some_and(|h| h.id == id));
}

fn named(d: &Device, title: &str) -> u64 {
    d.app().notes.iter().find(|h| h.title == title).unwrap_or_else(|| panic!("no {title}")).id
}

/// The answer to a new name can come after somebody else has given the space another one. The last one counts everywhere.
#[test]
fn two_names_for_a_space_at_the_same_time_are_one_in_the_end() {
    let Some(s) = Server::start("names") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, with(vec![note("One", &["1"])]));
    let mut b = Device::at(&late(&s.url, "PATCH ", std::time::Duration::from_secs(1)), sandstone::app::App::new(Box::new(Sqlite::in_memory().unwrap())));
    let x = a.p.rt.state.add_space("Studio");
    a.sign_in(&ana);
    b.sign_in(&s.again("ana@example.com"));
    same(&mut [&mut a, &mut b]);
    let name = |d: &Device| d.app().spaces.iter().find(|y| y.id == x).unwrap().name.clone();
    // The window of the second device is busy, so both names are there before it looks at either.
    for other in ["Studio", "Workshop"] {
        b.p.rt.state.rename_space(x, "Office");
        until(&mut [&mut a], "the first name is there", |d| name(d[0]) == "Office");
        a.p.rt.state.rename_space(x, other);
        until(&mut [&mut a], "the second one is sent", |d| d[0].done());
        std::thread::sleep(std::time::Duration::from_millis(100));
        assert!(!b.done(), "it hasn't heard yet that its name was taken");
        same(&mut [&mut a, &mut b]);
        assert_eq!((name(&a), name(&b)), (other.to_owned(), other.to_owned()));
    }
    // And once more, where nobody is in between.
    b.p.rt.state.rename_space(x, "Yard");
    same(&mut [&mut a, &mut b]);
    assert_eq!((name(&a), name(&b)), ("Yard".to_owned(), "Yard".to_owned()));
}

#[test]
fn removing_and_undo_reach_everybody() {
    let Some(s) = Server::start("removing") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, with(vec![note("One", &["1"]), note("Two", &["2"])]));
    let mut b = Device::new(&s);
    let f = a.p.rt.state.add_folder("Plans", None);
    let inner = a.p.rt.state.add_folder("Inner", Some(f));
    let (one, two) = (named(&a, "One"), named(&a, "Two"));
    a.p.rt.update(|s, tx| s.move_note(one, Some(f), tx));
    a.p.rt.update(|s, tx| s.move_note(two, Some(inner), tx));
    a.sign_in(&ana);
    b.sign_in(&s.again("ana@example.com"));
    same(&mut [&mut a, &mut b]);
    let before = b.all();
    // A folder, then Undo.
    a.p.rt.update(|s, tx| s.remove_folder(f, tx));
    same(&mut [&mut a, &mut b]);
    assert!(b.app().folders.iter().all(|x| x.id != f), "{:#?}", b.all());
    a.p.click("undo");
    same(&mut [&mut a, &mut b]);
    assert_eq!(b.all(), before);
    // A space, then Undo.
    let x = a.p.rt.state.add_space("Studio");
    a.p.rt.update(|s, tx| s.move_note_to(one, Some(x), None, tx));
    same(&mut [&mut a, &mut b]);
    let before = b.all();
    assert_eq!(b.app().spaces.len(), 1);
    a.p.rt.update(|s, tx| s.remove_space(x, None, tx));
    same(&mut [&mut a, &mut b]);
    assert!(b.app().spaces.is_empty() && b.app().notes.iter().all(|h| h.space.is_none()));
    a.p.click("undo");
    same(&mut [&mut a, &mut b]);
    assert_eq!(b.all(), before);
    // Its icon, a new name and the letter again.
    let look = |d: &Device| d.app().spaces.iter().map(|x| (x.name.clone(), x.look.clone())).collect::<Vec<_>>();
    a.p.rt.state.set_badge(x, "#c96a16");
    same(&mut [&mut a, &mut b]);
    assert_eq!(look(&b), [("Studio".to_owned(), "#c96a16".to_owned())]);
    b.p.rt.state.rename_space(x, "Office");
    same(&mut [&mut a, &mut b]);
    assert_eq!(look(&a), [("Office".to_owned(), "#c96a16".to_owned())]);
    a.p.rt.state.set_badge(x, "");
    a.p.rt.state.rename_space(x, "Studio");
    same(&mut [&mut a, &mut b]);
    assert_eq!(look(&b), [("Studio".to_owned(), String::new())]);
    // With everything in it, then Undo.
    let folder = a.p.rt.state.add_folder("Site", Some(x).and(None));
    a.p.rt.update(|s, tx| s.carry_folder(folder, Some(x), tx));
    same(&mut [&mut a, &mut b]);
    let before = b.all();
    a.p.rt.update(|s, tx| s.wipe_space(x, tx));
    same(&mut [&mut a, &mut b]);
    assert!(b.app().spaces.is_empty() && b.app().folder(folder).is_none() && b.app().note(one).unwrap().trashed.is_some(), "{:#?}", b.all());
    a.p.click("undo");
    same(&mut [&mut a, &mut b]);
    assert_eq!(b.all(), before);
    // Sections, with a folder that goes to one, and the title that goes and comes back.
    let work = a.p.rt.state.add_section("Work", None).unwrap();
    a.p.rt.state.add_section("House", None).unwrap();
    a.p.rt.update(|s, tx| s.put_in_section(&[f], Some(work), tx));
    same(&mut [&mut a, &mut b]);
    // Which folders are open is up to each device.
    let tops = |d: &Device| d.app().lines(None).into_iter().filter(|l| !matches!(l, sandstone::sections::Line::Folder(_, 1..))).collect::<Vec<_>>();
    let before = tops(&b);
    assert_eq!((b.app().sections.len(), b.app().section_of(f), &before), (2, Some(work), &tops(&a)));
    b.p.rt.update(|s, tx| s.remove_section(work, tx));
    same(&mut [&mut a, &mut b]);
    assert_eq!((a.app().sections.len(), a.app().section_of(f)), (1, None));
    b.p.click("undo");
    same(&mut [&mut a, &mut b]);
    assert_eq!(tops(&a), before);
    // A folder that is a project, with the word about it, and one that isn't any more.
    a.p.rt.state.change_folder(f, |x| x.project = Some(sandstone::project::Health::Careful));
    same(&mut [&mut a, &mut b]);
    assert_eq!(b.app().folder(f).unwrap().project, Some(sandstone::project::Health::Careful));
    b.p.rt.state.change_folder(f, |x| x.project = None);
    same(&mut [&mut a, &mut b]);
    assert!(!a.app().is_project(f));
    // Somebody's page, whose phone is changed on one device and email on the other.
    let card = |d: &Device| d.app().note(two).unwrap().card.as_deref().cloned();
    a.p.rt.state.place(two, |h| h.card = Some(Box::new(Card::new("Florist", "1", "a@b.example"))));
    same(&mut [&mut a, &mut b]);
    assert_eq!(card(&b), Some(Card::new("Florist", "1", "a@b.example")));
    a.p.rt.state.place(two, |h| h.card = Some(Box::new(Card::new("Florist", "222", "a@b.example"))));
    b.p.rt.state.place(two, |h| h.card = Some(Box::new(Card::new("Florist", "1", "new@b.example"))));
    same(&mut [&mut a, &mut b]);
    assert_eq!((card(&a), card(&b)), (Some(Card::new("Florist", "222", "new@b.example")), Some(Card::new("Florist", "222", "new@b.example"))));
    a.p.rt.state.place(two, |h| h.card = None);
    same(&mut [&mut a, &mut b]);
    assert_eq!(card(&b), None);
    // Trash, while the other has it open, and then for good.
    open(&mut b, two);
    a.p.rt.update(|s, tx| s.trash(two, tx));
    same(&mut [&mut a, &mut b]);
    assert!(b.app().open.is_none());
    a.p.rt.update(|s, tx| s.delete_for_good(Some(two), tx));
    a.p.wait(12.0);
    same(&mut [&mut a, &mut b]);
    assert_eq!(b.app().notes.len(), 1);
}

#[test]
fn a_canvas_comes_together() {
    let Some(s) = Server::start("canvas") else { return };
    let ana = s.pays("ana@example.com");
    let (mut a, mut b) = (Device::new(&s), Device::new(&s));
    a.sign_in(&ana);
    b.sign_in(&s.again("ana@example.com"));
    let c = Canvas { id: new_id(), name: "Map".into(), space: None, pos: 1.0 };
    let thing = |t: &str, x: f64| Thing::read(new_id(), x, &format!(r##"{{"is":"card","x":{x},"y":0,"w":160,"words":"{t}","hue":"grey"}}"##)).expect("a thing");
    let (p, q) = (thing("a", 1.0), thing("b", 2.0));
    a.p.rt.state.saver.write(Write::Canvas(c.clone()));
    a.p.rt.state.apps.canvas.all.push(c.clone());
    a.p.rt.state.saver.write(Write::Things { canvas: c.id, put: vec![p.clone()], gone: vec![] });
    same(&mut [&mut a, &mut b]);
    // Each adds or moves something at the same time.
    a.p.rt.state.saver.write(Write::Things { canvas: c.id, put: vec![q.clone()], gone: vec![] });
    let mut moved = p.clone();
    moved.pos = 5.0;
    b.p.rt.state.saver.write(Write::Things { canvas: c.id, put: vec![moved], gone: vec![] });
    same(&mut [&mut a, &mut b]);
    let all = b.app().saver.hand().with(move |x| x.things(c.id)).unwrap();
    assert_eq!(all.len(), 2, "{all:?}");
    assert!(all.iter().any(|t| t.id == p.id && t.pos == 5.0));
}

#[test]
fn without_plus_changes_wait() {
    let Some(s) = Server::start("plus") else { return };
    let ana = s.enter("ana@example.com");
    let mut a = Device::of(&s, with(vec![note("Waits", &["here"])]));
    a.sign_in(&ana);
    until(&mut [&mut a], "it is connected", |d| d[0].app().sync.now == Now::Here && d[0].app().sync.left > 0);
    assert!(!a.app().sync.me.as_ref().unwrap().plus);
    s.plus("ana@example.com", true);
    // As when the app comes back from the page where they paid. A server that was told by Polar says it by itself.
    let me = a.ask("GET", "/me", None).unwrap();
    assert!(sync::wire::Me::read(&me).plus);
    a.p.rt.state.sync.line.as_ref().unwrap().now();
    a.ask("PATCH", "/me", Some(&json!({ "name": "Ana" }))).unwrap();
    until(&mut [&mut a], "it is sent", |d| d[0].done());
    assert_eq!(a.app().sync.me.as_ref().unwrap().name, "Ana");
    // The 10 GB are full.
    s.sql("UPDATE users SET bytes = 10737418240");
    let id = named(&a, "Waits");
    open(&mut a, id);
    at(&mut a, 1);
    a.p.typed(" more");
    until(&mut [&mut a], "it says that it is full", |d| d[0].app().sync.trouble == Some(Trouble::Full));
    assert_eq!(a.app().sync.left, 1);
    s.sql("UPDATE users SET bytes = 100");
    a.ask("PATCH", "/me", Some(&json!({ "name": "Ana K" }))).unwrap();
    until(&mut [&mut a], "it is sent now", |d| d[0].done() && d[0].app().sync.trouble.is_none());
}

#[test]
fn signing_out_and_in_again_loses_nothing() {
    let Some(s) = Server::start("again") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, with(vec![note("Kept", &["first"])]));
    let mut b = Device::new(&s);
    a.sign_in(&ana);
    b.sign_in(&s.again("ana@example.com"));
    same(&mut [&mut a, &mut b]);
    let id = named(&a, "Kept");
    sync::sign_out(&mut a.p.rt.state);
    a.step();
    assert_eq!(a.app().notes.len(), 1);
    // Both go on writing, and neither knows of the other.
    open(&mut a, id);
    open(&mut b, id);
    at(&mut a, 1);
    a.p.typed(" here");
    a.p.wait(1.0);
    std::thread::sleep(std::time::Duration::from_millis(1100));
    at(&mut b, 1);
    b.p.typed(" there");
    until(&mut [&mut b], "it is sent", |d| d[0].done());
    a.sign_in(&s.again("ana@example.com"));
    same(&mut [&mut a, &mut b]);
    // What the server has can come in two parts. Then both are put together, and there is nothing to keep beside.
    if a.all().concat().contains("first here there") {
        return;
    }
    // Otherwise the later one counts, and the other is an older version.
    assert!(a.all().concat().contains("first there"), "{:#?}", a.all());
    let old = a.app().saver.hand().with(move |x| { let (db, _) = x.sync().unwrap(); db.query_row("SELECT count(*) FROM versions WHERE note = ?1", [id as i64], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string()) }).unwrap();
    assert!(old > 0);
}

#[test]
fn a_device_signed_out_elsewhere_keeps_its_notes() {
    let Some(s) = Server::start("revoked") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, with(vec![note("Still here", &["yes"])]));
    let mut b = Device::new(&s);
    a.sign_in(&ana);
    b.sign_in(&s.again("ana@example.com"));
    same(&mut [&mut a, &mut b]);
    let all = b.ask("GET", "/devices", None).unwrap();
    let other = all.as_array().unwrap().iter().find(|d| !sync::wire::yes(d, "this")).map(|d| sync::wire::text(d, "id")).unwrap();
    b.ask("DELETE", &format!("/devices/{other}"), None).unwrap();
    until(&mut [&mut a], "it is signed out", |d| d[0].app().sync.me.is_none());
    assert!(a.app().sync.line.is_none() && a.app().notes.len() == 1);
}

#[test]
fn a_guest_who_may_only_read() {
    let Some(s) = Server::start("guest") else { return };
    let ana = s.pays("ana@example.com");
    let bo = s.enter("bo@example.com");
    let mut a = Device::of(&s, with(vec![note("Plan", &["as agreed"]), note("Secret", &["not for Bo"])]));
    let mut b = Device::new(&s);
    a.sign_in(&ana);
    b.sign_in(&bo);
    let x = a.p.rt.state.add_space("Studio");
    let f = a.p.rt.state.add_folder_to("Shown", None, Some(x));
    let (plan, secret) = (named(&a, "Plan"), named(&a, "Secret"));
    a.p.rt.update(|s, tx| s.move_note_to(plan, Some(x), Some(f), tx));
    a.p.rt.update(|s, tx| s.move_note_to(secret, Some(x), None, tx));
    until(&mut [&mut a], "it is sent", |d| d[0].done());
    a.ask("POST", &format!("/spaces/{x}/invites"), Some(&json!({ "email": "bo@example.com", "item": f.to_string(), "level": "read", "name": "Shown" }))).unwrap();
    until(&mut [&mut a, &mut b], "the invitation is there", |d| !d[1].app().sync.me.as_ref().unwrap().invites.is_empty());
    let i = b.app().sync.me.as_ref().unwrap().invites[0].id;
    b.ask("POST", &format!("/invites/{i}"), None).unwrap();
    until(&mut [&mut a, &mut b], "the note is there", |d| d[1].app().notes.len() == 1 && d[1].done());
    let h = b.app().notes[0].clone();
    assert!(!b.app().may_edit(&h) && a.app().may_edit(&h));
    // Somebody whose app was changed writes all the same. It goes back to how it was.
    let mut wrong = b.app().saver.hand().load(plan).unwrap();
    wrong[1].0.text = "as I like it".into();
    let mut doc = Doc::new(wrong.into_iter().map(|w| w.0).collect());
    b.p.rt.state.saver.write(Write::Note(Save { head: h, changes: doc.take_changes() }));
    until(&mut [&mut a, &mut b], "it is as it was", |d| d[1].done() && d[1].all().concat().contains("as agreed") && !d[1].all().concat().contains("as I like it"));
    assert!(a.all().concat().contains("as agreed"));
    // The note goes where a guest can't see it.
    a.p.rt.update(|s, tx| s.move_note_to(plan, Some(x), None, tx));
    until(&mut [&mut a, &mut b], "it is gone", |d| d[1].app().notes.is_empty());
}

/// What the window has agrees with itself, and with the disk when there is nothing left to write.
/// The lines of a note as the editor shows them, with one to click on when there is only a title.
fn on_screen(mut all: Vec<String>) -> Vec<String> {
    if all.len() == 1 {
        all.push(String::new());
    }
    all
}

fn sound(d: &Device, at: &str) {
    let s = d.app();
    let Some(h) = &s.open else { return };
    assert_eq!(h.preview, s.doc.preview(), "the open note, {at}");
    assert_eq!(s.note(h.id), Some(h), "its line in the list, {at}");
    if s.doc.has_changes() {
        return;
    }
    let mut rows = s.saver.hand().load(h.id).unwrap();
    rows.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.id.cmp(&b.0.id)));
    assert_eq!(on_screen(lines(d)), on_screen(rows.iter().map(|r| r.0.text.clone()).collect()), "its lines, {at}");
}

/// Three devices do anything at all, sometimes without a connection, and end up with the same. `SEED=5` does only that
/// one, and `SEEDS=200` as many, a few at a time.
#[test]
fn anything_at_once_ends_the_same() {
    let of = |name| std::env::var(name).ok().and_then(|s| s.parse::<u64>().ok());
    if let Some(seed) = of("SEED") {
        return anything(seed);
    }
    let next = std::sync::atomic::AtomicU64::new(1);
    let last = of("SEEDS").unwrap_or(6);
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| loop {
                let seed = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if seed > last {
                    return;
                }
                anything(seed);
            });
        }
    });
}

fn anything(seed: u64) {
    let Some(mut s) = Server::start(&format!("anything{seed}")) else { return };
    let ana = s.pays("ana@example.com");
    let mut all: Vec<Device> = Vec::new();
    all.push(Device::of(&s, with((0..5).map(|i| note(&format!("Note {i}"), &["alpha", "beta", "gamma"])).collect())));
    all.push(Device::new(&s));
    all.push(Device::new(&s));
    all[0].sign_in(&ana);
    for d in &mut all[1..] {
        d.sign_in(&s.again("ana@example.com"));
    }
    let mut n = seed;
    let mut rnd = move |most: usize| {
        n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (n >> 33) as usize % most.max(1)
    };
    for round in 0..6 {
        if round % 3 == 2 {
            s.down();
        }
        for step in 0..60 {
            let d = &mut all[rnd(3)];
            let notes: Vec<u64> = d.app().notes.iter().map(|h| h.id).collect();
            let folders: Vec<u64> = d.app().folders.iter().map(|f| f.id).collect();
            let spaces: Vec<Option<u64>> = d.app().all_spaces().collect();
            let some = |v: &[u64], i: usize| v.get(i % v.len().max(1)).copied();
            match rnd(16) {
                0..=5 => if d.app().open.is_some() {
                    let line = rnd(d.app().doc.len());
                    at(d, line);
                    d.p.typed(["x", "yz", "\n", "word "][rnd(4)]);
                },
                6 => if d.app().open.is_some() { d.p.key(Key::Backspace); },
                7 => if d.app().open.is_some() { d.p.ctrl('z'); },
                8 => if let Some(id) = some(&notes, rnd(99)) { d.p.rt.state.open_note(id); d.p.wait(0.1); },
                9 => d.p.rt.update(|s, tx| s.new_note(tx)),
                10 => if let Some(id) = some(&notes, rnd(99)) { d.p.rt.state.pin(id) },
                11 => if let Some(id) = some(&notes, rnd(99)) {
                    let to = some(&folders, rnd(99));
                    d.p.rt.update(move |s, tx| s.move_note(id, to, tx));
                },
                12 => { let up = some(&folders, rnd(99)).filter(|_| rnd(2) == 0); d.p.rt.state.add_folder(&format!("F{}", rnd(100)), up); }
                13 => if let Some(id) = some(&folders, rnd(99)).filter(|_| rnd(3) == 0) { d.p.rt.update(move |s, tx| s.remove_folder(id, tx)); },
                14 => if spaces.len() < 3 { d.p.rt.state.add_space(&format!("S{}", rnd(100))); } else if rnd(3) == 0 {
                    if let Some(id) = spaces.iter().flatten().next().copied() { d.p.rt.update(move |s, tx| s.remove_space(id, None, tx)); }
                },
                _ => if let Some(id) = some(&notes, rnd(99)) {
                    let to = spaces[rnd(spaces.len())];
                    d.p.rt.update(move |s, tx| s.move_note_to(id, to, None, tx));
                },
            }
            let i = rnd(3);
            all[i].p.wait(0.05 * rnd(12) as f64);
            for d in &all {
                sound(d, &format!("seed {seed}, round {round}, step {step}"));
            }
        }
        if round % 3 == 2 {
            s.back();
        }
        let [a, b, c] = &mut all[..] else { unreachable!() };
        same(&mut [a, b, c]);
        // What is on the screen is what is on the disk.
        for d in &all {
            let kept = d.app().saver.hand().with(|x| x.list()).unwrap();
            // Those of the same second can be in another order.
            let by = |mut v: Vec<Head>| { v.sort_by_key(|h| h.id); v };
            assert_eq!(by(d.app().notes.clone()), by(kept), "seed {seed}");
            if let Some(h) = &d.app().open {
                let mut rows = d.app().saver.hand().load(h.id).unwrap();
                rows.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.id.cmp(&b.0.id)));
                assert_eq!(on_screen(lines(d)), on_screen(rows.iter().map(|r| r.0.text.clone()).collect()), "seed {seed}");
            }
        }
    }
}

#[test]
fn an_app_that_is_too_old_is_told_to_be_updated() {
    let Some(mut s) = Server::start("old") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, with(vec![note("One", &["1"])]));
    a.sign_in(&ana);
    same(&mut [&mut a]);
    s.asks_for("2");
    until(&mut [&mut a], "it says so", |d| d[0].app().sync.trouble == Some(Trouble::Old) && d[0].says("Update"));
    // Nothing is lost, and nobody is signed out.
    let one = named(&a, "One");
    open(&mut a, one);
    at(&mut a, 1);
    a.p.typed(" and 2");
    a.p.wait(2.0);
    assert!(a.app().sync.me.is_some() && a.all().concat().contains("1 and 2"));
    assert_eq!(a.ask("GET", "/me", None).unwrap_err().words, "Update Sandstone to go on syncing");
    // As after an update.
    s.asks_for("1");
    sync::start(&mut a.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut a], "it is well again", |d| d[0].app().sync.trouble.is_none() && d[0].done());
    let mut b = Device::new(&s);
    b.sign_in(&s.again("ana@example.com"));
    same(&mut [&mut a, &mut b]);
    assert!(b.all().concat().contains("1 and 2"));
}

#[test]
fn what_came_for_a_folder_that_was_gone_for_a_moment() {
    use sandstone::store::Store;
    use sandstone::sync::{book::{Came, State}, wire};
    let mut store = Sqlite::in_memory().unwrap();
    let hear = |words: &str| wire::unpack(&wire::pack(words, &[])).unwrap();
    let me = r#"{"id":"1","email":"ana@example.com","name":"Ana","plus":true,"spaces":[{"id":"10","name":"","personal":true,"role":"owner","open":true,"people":[]}]}"#;
    let who = wire::Me::read(&rune_json::parse_owned(me).unwrap());
    let mut state = State::default();
    let (db, _) = store.sync().unwrap();
    state.sign_in(db, me, "secret").unwrap();
    let folder = |id: u64, parent: u64, seq: i64| hear(&format!(r#"{{"t":"item","kind":"folder","item":"{id}","space":"10","parent":"{parent}","seq":{seq},"data":{{"name":"F{id}","pos":1.0}}}}"#));
    let merge = |state: &mut State, db: &mut rusqlite::Connection| {
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
        all
    };
    state.keep(db, &[folder(7, 0, 1), folder(8, 0, 2)]).unwrap();
    merge(&mut state, db);
    let up = |db: &rusqlite::Connection| db.query_row("SELECT parent FROM folders WHERE id = 8", [], |r| r.get::<_, Option<i64>>(0)).unwrap();
    assert_eq!(up(db), None);
    // 7 is removed here. Before the server hears that, somebody puts 8 into it, and then the removing is undone.
    db.execute("DELETE FROM folders WHERE id = 7", []).unwrap();
    state.keep(db, &[folder(8, 7, 3)]).unwrap();
    merge(&mut state, db);
    assert_eq!(up(db), None);
    db.execute("INSERT INTO folders (id, name, pos) VALUES (7, 'F7', 1.0)", []).unwrap();
    assert!(state.pack(db, &who, 10, true, true).unwrap().is_empty(), "the server has it like that already");
    assert!(state.lacks());
    let all = merge(&mut state, db);
    assert!(matches!(&all[..], [Came::Folder(f, inside, _)] if f.id == 7 && inside == &[8]), "{all:?}");
    assert_eq!(up(db), Some(7));
    assert_eq!(state.left(db).unwrap(), 0);
}

#[test]
fn what_moved_while_it_was_on_its_way_stays_where_it_went() {
    use sandstone::store::Store;
    use sandstone::sync::{book::{Came, State}, wire};
    let mut store = Sqlite::in_memory().unwrap();
    let hear = |words: &str| wire::unpack(&wire::pack(words, &[])).unwrap();
    let space = |id: &str, personal: bool| format!(r#"{{"id":"{id}","name":"S","personal":{personal},"role":"owner","open":true,"people":[]}}"#);
    let me = format!(r#"{{"id":"1","email":"ana@example.com","name":"Ana","plus":true,"spaces":[{},{}]}}"#, space("10", true), space("20", false));
    let who = wire::Me::read(&rune_json::parse_owned(&me).unwrap());
    let mut state = State::default();
    let (db, _) = store.sync().unwrap();
    state.sign_in(db, &me, "secret").unwrap();
    let hear_all = |state: &mut State, db: &mut rusqlite::Connection, words: &str| {
        state.keep(db, &[hear(words)]).unwrap();
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
        all.iter().filter_map(|c| if let Came::Folder(f, ..) = c { Some((f.space, f.parent)) } else { None }).collect::<Vec<_>>()
    };
    hear_all(&mut state, db, r#"{"t":"item","kind":"space","item":"20","space":"20","data":{"name":"S"}}"#);
    hear_all(&mut state, db, r#"{"t":"item","kind":"folder","item":"77","space":"20","seq":1,"data":{"name":"Board","pos":1.0}}"#);
    // 8 is made in there and sent. The connection goes before the answer comes, and the folder goes to Personal with it.
    db.execute("INSERT INTO folders (id, name, pos, parent, space) VALUES (8, 'Card', 1.0, 77, 20)", []).unwrap();
    assert_eq!(state.pack(db, &who, 10, true, true).unwrap().len(), 1);
    db.execute("UPDATE folders SET space = NULL WHERE id IN (8, 77)", []).unwrap();
    // The server has it as it was sent, and says so.
    let card = r#"{"t":"item","kind":"folder","item":"8","space":"20","parent":"77","seq":2,"data":{"name":"Card","pos":1.0}}"#;
    assert_eq!(hear_all(&mut state, db, card), [(None, Some(77))]);
    assert_eq!(db.query_row("SELECT count(*) FROM changed WHERE item = 8", [], |r| r.get::<_, i64>(0)).unwrap(), 1, "the server hears where it is");
}

#[test]
fn old_news_of_another_space_does_not_move_a_note_back() {
    use sandstone::store::Store;
    use sandstone::sync::{book::{Came, State}, wire};
    // Without a server, because this has to come in exactly this order.
    let mut store = Sqlite::in_memory().unwrap();
    let hear = |words: &str| wire::unpack(&wire::pack(words, &[])).unwrap();
    let space = |id: &str, personal: bool| format!(r#"{{"id":"{id}","name":"S","personal":{personal},"role":"owner","open":true,"people":[]}}"#);
    let me = format!(r#"{{"id":"1","email":"ana@example.com","name":"Ana","plus":true,"spaces":[{},{}]}}"#, space("10", true), space("20", false));
    let mut state = State::default();
    let (db, _) = store.sync().unwrap();
    state.sign_in(db, &me, "secret").unwrap();
    let folder = |space: u64, moves: i64, seq: i64| hear(&format!(r#"{{"t":"item","kind":"folder","item":"77","space":"{space}","seq":{seq},"moves":{moves},"data":{{"name":"Plans","pos":1.0}}}}"#));
    let hear_all = |state: &mut State, db: &mut rusqlite::Connection, said: Vec<(wire::Say, String)>| {
        state.keep(db, &said).unwrap();
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
        all.iter().filter_map(|c| if let Came::Folder(f, ..) = c { Some(f.space) } else { None }).collect::<Vec<_>>()
    };
    hear_all(&mut state, db, vec![hear(r#"{"t":"item","kind":"space","item":"20","space":"20","data":{"name":"S"}}"#)]);
    assert_eq!(hear_all(&mut state, db, vec![folder(20, 0, 5)]), [Some(20)]);
    // It is in Personal now, and then what was read before that arrives, in one go or later.
    assert_eq!(hear_all(&mut state, db, vec![folder(10, 1, 3), folder(20, 0, 5)]), [None]);
    assert_eq!(hear_all(&mut state, db, vec![folder(20, 0, 5)]), [None]);
    // Going there again counts.
    assert_eq!(hear_all(&mut state, db, vec![folder(20, 2, 6)]), [Some(20)]);
}

#[test]
fn a_name_that_comes_while_the_one_before_is_being_shown_is_not_lost() {
    use sandstone::store::Store;
    use sandstone::sync::{book::{Came, State}, wire};
    let mut store = Sqlite::in_memory().unwrap();
    let me = |name: &str| format!(r#"{{"id":"1","email":"ana@example.com","name":"Ana","plus":true,"spaces":[{{"id":"10","name":"","personal":true,"role":"owner","open":true,"people":[]}},{{"id":"20","name":"{name}","look":"","personal":false,"role":"owner","open":true,"people":[]}}]}}"#);
    let mut state = State::default();
    let (db, _) = store.sync().unwrap();
    state.sign_in(db, &me("Studio"), "secret").unwrap();
    let met = |state: &mut State, db: &mut rusqlite::Connection, name: &str| state.met(db, &wire::Me::read(&rune_json::parse_owned(&me(name)).unwrap()), &me(name)).unwrap();
    let names = |all: &[Came]| all.iter().filter_map(|c| if let Came::Space(x) = c { Some(x.name.clone()) } else { None }).collect::<Vec<_>>();
    assert!(met(&mut state, db, "Studio"));
    // The window is given one name. Before it says that it shows it, the server says another.
    let all = state.merge(db, 100, &[]).unwrap();
    assert_eq!(names(&all), ["Studio"]);
    assert!(met(&mut state, db, "Office"));
    assert!(state.took(db, &all).unwrap(), "there is more");
    let all = state.merge(db, 100, &[]).unwrap();
    assert_eq!(names(&all), ["Office"]);
    assert!(!state.took(db, &all).unwrap());
}
