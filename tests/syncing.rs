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
    a.invites(server::What::Space(studio as u64), server::Level::Edit, "bo@example.com");
    until(&mut [&mut a, &mut b], "the invitation is there", |d| !d[1].app().sync.me.as_ref().unwrap().invites.is_empty());
    let i = b.app().sync.me.as_ref().unwrap().invites[0].id;
    b.joins(i);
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

/// The words are out long before the picture. Until it has arrived too, nothing says that all is in sync.
#[cfg(unix)]
#[test]
fn it_says_so_while_a_picture_is_on_its_way() {
    use std::os::unix::fs::PermissionsExt;
    let Some(s) = Server::start("onitsway") else { return };
    let mut a = Device::of(&s, with(vec![note("Photos", &["here"])]));
    a.sign_in(&s.pays("ana@example.com"));
    until(&mut [&mut a], "the note is out", |d| d[0].done());
    // The place for files takes nothing for a while.
    let place = s.dir.join("storage/app/private");
    let may = |x| std::fs::set_permissions(&place, std::fs::Permissions::from_mode(x)).unwrap();
    may(0o555);
    at(&mut a, 1);
    let px: Vec<u8> = (0..60 * 40 * 4).map(|i| (i * 7 % 251) as u8).collect();
    a.p.rt.paste_content(rune::ClipboardContent::new("").with_image(rune::ClipboardImage::from_rgba(60, 40, &px).unwrap()));
    until(&mut [&mut a], "the words are out, and it says that a picture isn't", |d| {
        let s = &d[0].app().sync;
        s.left == 0 && s.files == 1 && sandstone::account::state(d[0].app()).long.starts_with("Sending a picture")
    });
    may(0o755);
    until(&mut [&mut a], "it is there, and it says so", |d| d[0].app().sync.files == 0 && sandstone::account::state(d[0].app()).words == "Synced");
    assert_eq!(s.sql("SELECT count(*) FROM files WHERE stored"), "1");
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
    let _ = std::fs::remove_dir_all(&dir);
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

/// A picture on a canvas comes to the other device, sealed like those in notes, and the server forgets it when it is taken off.
#[test]
fn a_picture_on_a_canvas_is_on_both_devices() {
    use sandstone::apps::canvas::{Thing, What};
    use sandstone::store::Write;
    let Some(s) = Server::start("drawnfile") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, with(vec![note("One", &["1"])]));
    let mut b = Device::new(&s);
    a.sign_in(&ana);
    b.sign_in(&s.again("ana@example.com"));
    same(&mut [&mut a, &mut b]);
    let bytes = sandstone::sample::photo("coffee").to_vec();
    let space = a.app().note(named(&a, "One")).unwrap().space;
    let id = a.p.rt.state.add_canvas("Plan", space, None).unwrap();
    let thing = Thing { id: 7, pos: 1.0, what: What::Picture { at: [10.0, 20.0], size: [320.0, 200.0], file: 77, name: "Coffee.jpg".into() } };
    a.app().saver.write(Write::File(77, bytes.clone().into()));
    a.app().saver.write(Write::Things { canvas: id, put: vec![thing.clone()], gone: Vec::new() });
    let uses = || s.sql("SELECT count(*) FROM uses u JOIN files f ON f.id = u.file_id WHERE f.stored AND u.box IS NOT NULL");
    until(&mut [&mut a, &mut b], "it is there", |d| d[1].app().saver.hand().file(77).is_ok());
    assert_eq!(b.app().saver.hand().file(77).unwrap(), bytes);
    assert_eq!(b.app().saver.hand().things(id).unwrap(), [thing]);
    assert_eq!(uses(), "1");
    // Into another space and back out of the canvas.
    let x = a.p.rt.state.add_space("Studio");
    a.p.rt.update(move |s, tx| s.move_canvas_to(id, Some(x), None, tx));
    until(&mut [&mut a, &mut b], "it is in the other space", |d| d[1].app().canvas(id).is_some_and(|c| c.space == Some(x)) && d[0].done() && uses() == "1");
    let mut c = Device::new(&s);
    c.sign_in(&s.again("ana@example.com"));
    until(&mut [&mut a, &mut b, &mut c], "a new device has it too", |d| d[2].app().saver.hand().file(77).is_ok());
    assert_eq!(c.app().saver.hand().file(77).unwrap(), bytes);
    b.app().saver.write(Write::Things { canvas: id, put: Vec::new(), gone: vec![7] });
    until(&mut [&mut a, &mut b, &mut c], "nothing shows it any more", |_| uses() == "0");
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
    let mut b = Device::at(&late(&s.url, "PATCH ", std::time::Duration::from_secs(3)), sandstone::app::App::new(Box::new(Sqlite::in_memory().unwrap())));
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
    let c = Canvas { id: new_id(), name: "Map".into(), space: None, pos: 1.0, ..Default::default() };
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

/// A canvas is in a folder as a note is: another device has it there, whoever is let into the folder can draw on it and sees no other, and it
/// goes along when the folder goes to another space. When the folder is deleted the canvas stays.
#[test]
fn a_canvas_goes_with_its_folder() {
    let Some(s) = Server::start("canvasfolder") else { return };
    let (mut a, mut b, mut bo) = (Device::new(&s), Device::new(&s), Device::new(&s));
    a.sign_in(&s.pays("ana@example.com"));
    b.sign_in(&s.again("ana@example.com"));
    bo.sign_in(&s.enter("bo@example.com"));
    let studio = a.p.rt.state.add_space("Studio");
    let trips = a.p.rt.state.add_folder_to("Trips", None, Some(studio));
    let (map, other) = (a.p.rt.state.add_canvas("Map", None, Some(trips)).unwrap(), a.p.rt.state.add_canvas("Other", Some(studio), None).unwrap());
    let at = |d: &Device, id: u64| d.app().canvas(id).map(|c| (c.space, c.folder));
    let card = |words: &str| Thing::read(new_id(), 1.0, &format!(r##"{{"is":"card","x":1,"y":0,"w":160,"words":"{words}","hue":"grey"}}"##)).unwrap();
    a.p.rt.state.saver.write(Write::Things { canvas: map, put: vec![card("Lisbon")], gone: vec![] });
    same(&mut [&mut a, &mut b]);
    assert_eq!((at(&b, map), at(&b, other)), (Some((Some(studio), Some(trips))), Some((Some(studio), None))));
    // Somebody is let into the folder only.
    a.invites(What::Folder(trips), Level::Edit, "bo@example.com");
    until(&mut [&mut a, &mut b, &mut bo], "they are asked", |d| d[2].app().me().is_some_and(|m| m.invites.len() == 1));
    let i = bo.app().me().unwrap().invites[0].id;
    bo.joins(i);
    until(&mut [&mut a, &mut b, &mut bo], "they have the canvas", |d| d.iter().all(|d| d.done()) && at(d[2], map) == Some((Some(studio), Some(trips))));
    assert_eq!(at(&bo, other), None, "nobody let them see this one");
    assert!(bo.app().may_draw(map));
    bo.p.rt.state.saver.write(Write::Things { canvas: map, put: vec![card("Porto")], gone: vec![] });
    until(&mut [&mut a, &mut b, &mut bo], "it is on it everywhere", |d| d.iter().all(|d| d.done() && d.app().saver.hand().with(move |x| x.things(map)).is_ok_and(|t| t.len() == 2)));
    // Out of the folder it is not theirs to see any more. Back in it, it is.
    a.p.rt.update(move |s, tx| s.move_canvas_to(map, Some(studio), None, tx));
    until(&mut [&mut a, &mut b, &mut bo], "it is out", |d| d.iter().all(|d| d.done()) && at(d[1], map) == Some((Some(studio), None)) && at(d[2], map).is_none());
    a.p.rt.update(|s, tx| s.undo_toast(tx));
    until(&mut [&mut a, &mut b, &mut bo], "it is back", |d| d.iter().all(|d| d.done()) && at(d[1], map) == Some((Some(studio), Some(trips))) && at(d[2], map).is_some());
    // The folder goes to Personal with everything in it.
    b.p.rt.update(move |s, tx| s.move_folder_to(trips, None, None, None, tx));
    until(&mut [&mut a, &mut b, &mut bo], "it went along", |d| d.iter().all(|d| d.done()) && at(d[0], map) == Some((None, Some(trips))) && at(d[2], map).is_none());
    // The folder is deleted. There is no Trash for canvases, so this one stays.
    a.p.rt.update(move |s, tx| s.remove_folders(&[trips], true, tx));
    assert_eq!(a.app().toast.as_ref().unwrap().words, "Trips deleted. Its canvas is still in Canvas");
    until(&mut [&mut a, &mut b], "the folder is gone", |d| d.iter().all(|d| d.done()) && d[1].app().folder(trips).is_none() && at(d[1], map) == Some((None, None)));
    a.p.rt.update(|s, tx| s.undo_toast(tx));
    until(&mut [&mut a, &mut b], "all is back", |d| d.iter().all(|d| d.done()) && d[1].app().folder(trips).is_some() && at(d[1], map) == Some((None, Some(trips))));
    same(&mut [&mut a, &mut b]);
}

#[test]
fn without_plus_changes_wait() {
    let Some(s) = Server::start("plus") else { return };
    let ana = s.enter("ana@example.com");
    let mut a = Device::of(&s, with(vec![note("Waits", &["here"])]));
    a.sign_in(&ana);
    until(&mut [&mut a], "it is connected", |d| d[0].app().sync.now == Now::Here);
    assert!(!a.app().sync.me.as_ref().unwrap().plus);
    // It is remembered that the note never went out, and nothing says that it is on its way.
    assert_eq!(a.app().saver.hand().with(|x| Ok(x.sync().unwrap().0.query_row("SELECT count(*) FROM changed", [], |r| r.get::<_, i64>(0)).unwrap())).unwrap(), 1);
    assert_eq!(a.app().sync.left, 0);
    s.plus("ana@example.com", true);
    // As when the app comes back from the page where they paid. A server that was told by Polar says it by itself.
    let me = a.ask("GET", "/me", None).unwrap();
    assert!(sync::wire::Me::read(&me).plus);
    a.p.rt.state.sync.line.as_ref().unwrap().now();
    a.ask("PATCH", "/me", Some(&json!({ "name": "Ana" }))).unwrap();
    until(&mut [&mut a], "it is sent", |d| d[0].done() && d[0].app().sync.me.as_ref().unwrap().name == "Ana");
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
    sync::sign_out(&mut a.p.rt.state, true);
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

/// The laptop is signed out, and meanwhile a folder is moved into another one on the phone. When the laptop signs in again, the notes in the
/// folder come long before the folder does.
#[test]
fn a_folder_moved_while_signed_out_stays_one() {
    let Some(s) = Server::start("onefolder") else { return };
    let mut all: Vec<_> = (0..8).map(|i| note(&format!("Trip {i}"), &["a day"])).collect();
    all.extend((0..500).map(|i| note(&format!("Other {i}"), &["words"])));
    let mut a = Device::of(&s, with(all));
    let mut b = Device::new(&s);
    a.sign_in(&s.pays("ana@example.com"));
    b.sign_in(&s.again("ana@example.com"));
    same(&mut [&mut a, &mut b]);
    // The phone made it, so the laptop knows it only from there.
    let (f, g) = (b.p.rt.state.add_folder("Trips", None), b.p.rt.state.add_folder("Archive", None));
    for i in 0..8 { let id = named(&b, &format!("Trip {i}")); b.p.rt.update(|s, tx| s.move_note(id, Some(f), tx)); }
    same(&mut [&mut a, &mut b]);
    // The other notes are changed after those in the folder.
    for i in 0..500 { let id = named(&a, &format!("Other {i}")); a.p.rt.state.add_tag(id, "later"); }
    same(&mut [&mut a, &mut b]);
    sync::sign_out(&mut a.p.rt.state, true);
    a.step();
    b.p.rt.update(move |s, tx| s.move_folder(f, Some(g), None, tx));
    until(&mut [&mut b], "it is sent", |d| d[0].done());
    a.sign_in(&s.again("ana@example.com"));
    same(&mut [&mut a, &mut b]);
    for d in [&a, &b] {
        let mut names: Vec<_> = d.app().folders.iter().map(|f| f.name.clone()).collect();
        names.sort();
        assert_eq!(names, ["Archive", "Trips"]);
        assert_eq!((d.app().folder(f).unwrap().parent, d.app().notes.iter().filter(|h| h.folder == Some(f)).count()), (Some(g), 8));
    }
}

/// The same, one word of the server after another. First the folder comes long before what is in it, and then what is in it comes first and
/// waits for the key of the folder.
#[test]
fn a_folder_waits_for_what_is_in_it() {
    use sandstone::store::Store;
    use sandstone::sync::book::Came;
    for first in [false, true] {
        let Alone { mut store, mut state, other, .. } = alone();
        let (db, _) = store.sync().unwrap();
        // They are here from before somebody signed in, without anything that says where the server has them.
        db.execute("INSERT INTO folders (id, name, pos) VALUES (8, 'Trips', 1.0), (77, 'Archive', 2.0)", []).unwrap();
        db.execute("INSERT INTO folders (id, name, pos, parent) VALUES (9, 'Rome', 1.0, 8)", []).unwrap();
        db.execute("INSERT OR IGNORE INTO yields (item) VALUES (8), (9), (77)", []).unwrap();
        let (archive, trips, rome) = (other.folder(77, "Archive", (10, 0), (1, 0)), other.folder(8, "Trips", (10, 77), (3, 0)), other.folder(9, "Rome", (10, 8), (2, 0)));
        let mut new = Vec::new();
        let mut hear = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection, said: Vec<(sandstone::sync::wire::Say, String)>| {
            state.keep(db, &said).unwrap();
            for _ in 0..4 {
                let all = state.merge(db, 100, &[]).unwrap();
                new.extend(all.iter().filter_map(|c| if let Came::Anew { was, .. } = c { Some(*was) } else { None }));
                state.took(db, &all).unwrap();
            }
        };
        hear(&mut state, db, vec![archive]);
        if first {
            hear(&mut state, db, vec![rome]);
            state.caught_up();
            hear(&mut state, db, vec![trips]);
        } else {
            hear(&mut state, db, vec![trips]);
            hear(&mut state, db, vec![rome]);
            state.caught_up();
            hear(&mut state, db, vec![]);
        }
        assert!(new.is_empty(), "one of them got another number: {new:?}, what is in it first: {first}");
        let all: String = db.query_row("SELECT group_concat(id || ' in ' || coalesce(parent, 0), ', ') FROM (SELECT * FROM folders ORDER BY id)", [], |r| r.get(0)).unwrap();
        assert_eq!(all, "8 in 77, 9 in 8, 77 in 0", "what is in it first: {first}");
    }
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
    a.invites(server::What::Folder(f), server::Level::Read, "bo@example.com");
    until(&mut [&mut a, &mut b], "the invitation is there", |d| !d[1].app().sync.me.as_ref().unwrap().invites.is_empty());
    let i = b.app().sync.me.as_ref().unwrap().invites[0].id;
    b.joins(i);
    until(&mut [&mut a, &mut b], "the note is there", |d| d[1].app().notes.len() == 1 && d[1].done());
    let h = b.app().notes[0].clone();
    assert!(!b.app().may_edit(&h) && a.app().may_edit(&h));
    // Somebody whose app was changed writes all the same. The note goes back to how it was, and what they wrote is in one of their own.
    let mut wrong = b.app().saver.hand().load(plan).unwrap();
    wrong[1].0.text = "as I like it".into();
    let mut doc = Doc::new(wrong.into_iter().map(|w| w.0).collect());
    b.p.rt.state.saver.write(Write::Note(Save { head: h, changes: doc.take_changes() }));
    until(&mut [&mut a, &mut b], "it is as it was", |d| d[1].done() && d[1].app().notes.iter().any(|h| h.id == plan) && d[1].app().notes.len() == 2);
    let own = b.app().notes.iter().find(|h| h.id != plan).unwrap();
    let words = |id| b.app().saver.hand().load(id).unwrap().iter().map(|(d, _)| d.text.to_string()).collect::<Vec<_>>().concat();
    assert!(own.space.is_none() && words(own.id).contains("as I like it") && words(plan).contains("as agreed"));
    assert!(a.all().concat().contains("as agreed"));
    // The note goes where a guest can't see it.
    a.p.rt.update(|s, tx| s.move_note_to(plan, Some(x), None, tx));
    until(&mut [&mut a, &mut b], "it is gone", |d| d[1].app().notes.iter().all(|h| h.id != plan));
    assert!(!a.all().concat().contains("as I like it"));
}

/// What the window has agrees with itself, and with the disk when there is nothing left to write.
/// The lines of a note as the editor shows them, with one to click on when there is only a title.
fn on_screen(mut all: Vec<String>) -> Vec<String> {
    if all.len() == 1 {
        all.push(String::new());
    }
    all
}

/// Whether everything is in the space of its folder.
fn whole(d: &Device) -> bool {
    let s = d.app();
    let fits = |up: Option<u64>, space| up.is_none_or(|p| s.folder(p).is_some_and(|f| f.space == space));
    let odd: Vec<_> = s.notes.iter().filter(|h| !fits(h.folder, h.space)).map(|h| (h.id, h.space, h.folder)).chain(s.folders.iter().filter(|f| !fits(f.parent, f.space)).map(|f| (f.id, f.space, f.parent)))
        .chain(s.apps.canvas.all.iter().filter(|c| !fits(c.folder, c.space)).map(|c| (c.id, c.space, c.folder))).collect();
    if !odd.is_empty() { eprintln!("in no folder that is here: {odd:?}") }
    odd.is_empty()
}

fn sound(d: &Device, at: &str) {
    let s = d.app();
    // Where everything is, on the screen and on the disk. One that nothing was written in yet is only on the screen.
    let places: Vec<_> = s.notes.iter().chain(&s.going).map(|h| (h.id, h.space, h.folder)).collect();
    for h in s.saver.hand().with(|x| x.list()).unwrap() {
        assert!(places.contains(&(h.id, h.space, h.folder)), "where {h:?} is, {at}: {:?}", s.note(h.id));
    }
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
    // From HIDES on they make folders private too, and open them. Those before stay as they were, so that one that went wrong once can be played again.
    let many = of("SEEDS").unwrap_or(6);
    let last = many * 2 + many.div_ceil(2);
    std::thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| loop {
                let seed = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                if seed > last {
                    return;
                }
                anything(match seed.saturating_sub(many) { 0 => seed, k if k > many => DRAWS + k - many, k if k > many / 2 => BACKS + k - many / 2, k => HIDES + k });
            });
        }
    });
}

const HIDES: u64 = 20_000;
/// From here on a device is also put back from a backup of itself, or killed.
const BACKS: u64 = 40_000;
/// And from here on there are canvases, in folders and outside of them.
const DRAWS: u64 = 60_000;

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
            // Its notes are kept now and then, and later it is put back to that, or dies on the spot.
            if seed > BACKS {
                let file = s.dir.join(format!("kept-{}.notes", d.secret));
                match rnd(30) {
                    0 => d.kept(&file),
                    1 => if file.exists() { let to = s.dir.join(format!("{}-{round}-{step}.notes", d.secret)); std::fs::copy(&file, &to).unwrap(); *d = Device::again(&s.url, &to, d); },
                    2 => { let to = s.dir.join(format!("{}-{round}-{step}.notes", d.secret)); d.kept(&to); *d = Device::again(&s.url, &to, d); }
                    _ => {}
                }
            }
            let notes: Vec<u64> = d.app().notes.iter().map(|h| h.id).collect();
            let folders: Vec<u64> = d.app().folders.iter().map(|f| f.id).collect();
            let spaces: Vec<Option<u64>> = d.app().all_spaces().collect();
            let some = |v: &[u64], i: usize| v.get(i % v.len().max(1)).copied();
            match rnd(if seed > DRAWS { 27 } else if seed > HIDES { 21 } else { 18 }) {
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
                // With all that is in it, to another space or into another folder.
                15 | 16 => if let Some(id) = some(&folders, rnd(99)) {
                    let (to, up) = (spaces[rnd(spaces.len())], some(&folders, rnd(99)).filter(|_| rnd(3) == 0));
                    d.p.rt.update(move |s, tx| s.move_folder_to(id, to, up, None, tx));
                },
                18 | 19 => if let Some(id) = some(&folders, rnd(99)) { d.p.rt.update(move |s, tx| { if s.folder(id).is_some_and(|f| s.may_hide(f)) { s.make_private(id, tx); } }); }
                21 => { let up = some(&folders, rnd(99)).filter(|_| rnd(3) > 0); d.p.rt.state.add_canvas(&format!("C{}", rnd(100)), None, up); }
                22 | 23 => if let Some(id) = some(&d.app().apps.canvas.all.iter().map(|c| c.id).collect::<Vec<_>>(), rnd(99)) {
                    let up = some(&folders, rnd(99)).filter(|_| rnd(4) > 0);
                    let to = up.map_or(spaces[rnd(spaces.len())], |f| d.app().folder(f).and_then(|f| f.space));
                    d.p.rt.update(move |s, tx| s.move_canvas_to(id, to, up, tx));
                },
                24 => if let Some(id) = some(&d.app().apps.canvas.all.iter().map(|c| c.id).collect::<Vec<_>>(), rnd(99)) { d.p.rt.state.rename_canvas(id, &format!("C{}", rnd(100))) },
                25 => if let Some(id) = some(&d.app().apps.canvas.all.iter().map(|c| c.id).collect::<Vec<_>>(), rnd(99)) {
                    let t = Thing::read(new_id(), 1.0, r##"{"is":"card","x":1,"y":0,"w":160,"words":"c","hue":"grey"}"##).unwrap();
                    d.p.rt.state.saver.write(Write::Things { canvas: id, put: vec![t], gone: vec![] });
                },
                26 => if let Some(id) = some(&folders, rnd(99)).filter(|_| rnd(3) == 0) { d.p.rt.update(move |s, tx| { s.remove_folders(&[id], true, tx); if s.toast.as_ref().is_some_and(|t| t.undo.is_some()) && id % 2 == 0 { s.undo_toast(tx) } }); },
                20 => if let Some(id) = d.app().folders.iter().filter(|f| d.app().may_unhide(f)).map(|f| f.id).nth(rnd(2)) { d.p.rt.update(move |s, tx| s.open_private(id, tx)) },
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
        until(&mut [a, b, c], "all is in the space of its folder", |all| all.iter().all(|d| d.done() && whole(d)) && all.windows(2).all(|w| w[0].all() == w[1].all()));
        // What is on the screen is what is on the disk.
        for d in &all {
            let kept = d.app().saver.hand().with(|x| x.list()).unwrap();
            let drawn = d.app().saver.hand().with(|x| x.canvases()).unwrap();
            let sorted = |mut v: Vec<Canvas>| { v.sort_by_key(|c| c.id); v };
            assert_eq!(sorted(d.app().apps.canvas.all.clone()), sorted(drawn), "seed {seed}");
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

/// What a template is belongs to its folder, so it is one on every device.
#[test]
fn a_template_is_one_on_every_device() {
    let Some(s) = Server::start("templates") else { return };
    let mut a = Device::of(&s, with(vec![note("Weekly review", &["What went well"])]));
    let mut b = Device::new(&s);
    a.sign_in(&s.pays("ana@example.com"));
    b.sign_in(&s.again("ana@example.com"));
    let review = named(&a, "Weekly review");
    let fair = a.p.rt.state.add_folder("Fair", None);
    a.p.rt.update(move |s, tx| { s.new_note(tx); let id = s.open.as_ref().unwrap().id; s.move_note(id, Some(fair), tx) });
    a.p.typed("Tents");
    same(&mut [&mut a, &mut b]);
    a.p.rt.update(move |s, tx| { sandstone::templates::save_note(s, review, tx); sandstone::templates::save_folder(s, fair, tx) });
    same(&mut [&mut a, &mut b]);
    for d in [&a, &b] {
        let s = d.app();
        let of: Vec<u64> = s.folders.iter().filter(|f| f.templates).map(|f| f.id).collect();
        assert_eq!(of.len(), 1);
        assert_eq!(s.notes.iter().filter(|h| s.is_note_template(h)).count(), 1);
        assert!(s.folders.iter().any(|f| f.name == "Fair" && f.parent == Some(of[0]) && s.is_template(Some(f.id))));
        assert_eq!(s.notes_in(None).count(), 2, "those that aren't templates");
    }
}

/// Two devices put the same folder somewhere else at the same moment, and the slower one writes a new note in it before it hears of that. The
/// server says no to its folder, and with that to the note and to its words. That isn't because somebody else wrote in the note.
#[test]
fn a_new_note_in_a_folder_that_another_device_just_moved() {
    let Some(s) = Server::start("movedfirst") else { return };
    let mut a = Device::new(&s);
    a.sign_in(&s.pays("ana@example.com"));
    let mut b = Device::at(&slow(&s.url, std::time::Duration::from_millis(700)), sandstone::app::App::new(Box::new(Sqlite::in_memory().unwrap())));
    b.sign_in(&s.again("ana@example.com"));
    let folder = a.p.rt.state.add_folder("Trips", None);
    let (one, two) = (a.p.rt.state.add_folder("One", None), a.p.rt.state.add_folder("Two", None));
    same(&mut [&mut a, &mut b]);
    a.p.rt.update(move |s, tx| s.move_folder_to(folder, None, Some(one), None, tx));
    // All of it goes out before the server said anything about the folder.
    b.p.rt.update(move |s, tx| {
        s.new_note(tx);
        let note = s.open.as_ref().unwrap().id;
        s.move_folder_to(folder, None, Some(two), None, tx);
        s.move_note(note, Some(folder), tx);
        s.save_now();
    });
    b.p.typed("Lisbon");
    same(&mut [&mut a, &mut b]);
    assert!(a.all().concat().contains("Lisbon"));
    // Nothing was heard a second time for it.
    assert!(a.app().sync.trouble.is_none() && b.app().sync.trouble.is_none());
}

/// One device makes a space every moment, and each time the server lets the other one come back. It is slow, so it never gets to hear all of it
/// in between. It still comes back soon each time, and not later and later as when nobody answers.
#[test]
fn many_spaces_in_a_row_while_another_device_is_slow() {
    let Some(s) = Server::start("inarow") else { return };
    let mut a = Device::new(&s);
    a.sign_in(&s.pays("ana@example.com"));
    let mut b = Device::at(&slow(&s.url, std::time::Duration::from_millis(250)), sandstone::app::App::new(Box::new(Sqlite::in_memory().unwrap())));
    b.sign_in(&s.again("ana@example.com"));
    same(&mut [&mut a, &mut b]);
    for i in 0..9 {
        a.p.rt.state.add_space(&format!("S{i}"));
        let since = std::time::Instant::now();
        while since.elapsed().as_millis() < 900 { a.step(); b.step(); std::thread::sleep(std::time::Duration::from_millis(5)); }
    }
    let since = std::time::Instant::now();
    until(&mut [&mut a, &mut b], "it has all of them", |d| d.iter().all(|d| d.done() && d.app().spaces.len() == 9));
    assert!(since.elapsed().as_secs() < 12, "it took {:?}", since.elapsed());
}

/// Its notes are sealed with the key that the folder has in the new place, so they go after it. Nobody has to connect again for that.
#[test]
fn a_folder_goes_to_another_space_with_all_that_is_in_it() {
    let Some(s) = Server::start("carried") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, with((0..40).map(|i| note(&format!("Note {i}"), &["words"])).collect()));
    let mut b = Device::new(&s);
    a.sign_in(&ana);
    b.sign_in(&s.again("ana@example.com"));
    let notes: Vec<u64> = a.app().notes.iter().map(|h| h.id).collect();
    let outer = a.p.rt.state.add_folder("Outer", None);
    let inner = a.p.rt.state.add_folder("Inner", Some(outer));
    let deep = a.p.rt.state.add_folder("Deep", Some(inner));
    for (i, id) in notes.into_iter().enumerate() { let to = [outer, inner, deep][i % 3]; a.p.rt.update(move |s, tx| s.move_note(id, Some(to), tx)); }
    let studio = a.p.rt.state.add_space("Studio");
    same(&mut [&mut a, &mut b]);
    for to in [Some(studio), None, Some(studio)] {
        a.p.rt.update(move |s, tx| s.move_folder_to(outer, to, None, None, tx));
        let at = to.map_or_else(|| a.app().me().unwrap().personal().unwrap(), |x| x as i64);
        same(&mut [&mut a, &mut b]);
        assert_eq!(s.sql(&format!("SELECT count(*) FROM items WHERE space_id = {at} AND kind IN ('note', 'folder') AND NOT gone")), "43");
        assert!(a.app().sync.trouble.is_none());
    }
}

#[test]
fn an_app_that_is_too_old_is_told_to_be_updated() {
    let Some(mut s) = Server::start("old") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, with(vec![note("One", &["1"])]));
    a.sign_in(&ana);
    same(&mut [&mut a]);
    let speaks: u32 = sync::wire::SPEAKS.parse().unwrap();
    s.asks_for(&(speaks + 1).to_string());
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
    s.asks_for(&speaks.to_string());
    sync::start(&mut a.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut a], "it is well again", |d| d[0].app().sync.trouble.is_none() && d[0].done());
    let mut b = Device::new(&s);
    b.sign_in(&s.again("ana@example.com"));
    same(&mut [&mut a, &mut b]);
    assert!(b.all().concat().contains("1 and 2"));
}

/// Another device of somebody, which seals folders as the app does. Both have the keys of these spaces.
struct Other(rusqlite::Connection);

impl Other {
    fn new(db: &rusqlite::Connection, spaces: &[i64]) -> Other {
        use sandstone::{store::Store, sync::keys::{Ring, put_ring}};
        let mut store = Sqlite::in_memory().unwrap();
        let other = store.sync().unwrap().0;
        for id in spaces {
            let r = Ring::new();
            put_ring(db, *id, &r, &[]).unwrap();
            put_ring(other, *id, &r, &[]).unwrap();
        }
        Other(std::mem::replace(other, rusqlite::Connection::open_in_memory().unwrap()))
    }

    /// One more, with the same keys of these spaces and with none of the folders.
    fn one_more(&self, spaces: &[i64]) -> Other {
        use sandstone::{store::Store, sync::keys};
        let mut store = Sqlite::in_memory().unwrap();
        let other = store.sync().unwrap().0;
        for id in spaces { keys::put_ring(other, *id, &keys::ring(&self.0, *id).unwrap().unwrap(), &[]).unwrap() }
        Other(std::mem::replace(other, rusqlite::Connection::open_in_memory().unwrap()))
    }

    /// What the server says about a folder that this device has put there.
    fn folder(&self, id: i64, name: &str, (space, parent): (i64, i64), (seq, moves): (i64, i64)) -> (sync::wire::Say, String) {
        use sandstone::sync::{book::Item, keys};
        let data = [("name".to_owned(), rune_json::to_string(&json!(name)).unwrap()), ("pos".to_owned(), "1.0".to_owned())].into_iter().collect();
        let x = keys::seal(&self.0, id, &Item { kind: "folder".into(), space, parent, data, ..Item::default() }, None).unwrap().unwrap();
        let data = x.head.get("data").unwrap().clone();
        let v = json!({ "t": "item", "kind": "folder", "item": id.to_string(), "space": space.to_string(), "parent": parent.to_string(), "seq": seq, "moves": moves, "data": data });
        sync::wire::unpack(&sync::wire::pack(&rune_json::to_string(&v).unwrap(), &[])).unwrap()
    }
}

#[test]
fn what_came_for_a_folder_that_was_gone_for_a_moment() {
    use sandstone::store::Store;
    use sandstone::sync::{book::{Came, State}, wire};
    let mut store = Sqlite::in_memory().unwrap();
    let me = r#"{"id":"1","email":"ana@example.com","name":"Ana","plus":true,"spaces":[{"id":"10","name":"","personal":true,"role":"owner","open":true,"people":[]}]}"#;
    let who = wire::Me::read(&rune_json::parse_owned(me).unwrap());
    let mut state = State::default();
    let (db, _) = store.sync().unwrap();
    state.sign_in(db, me, "secret").unwrap();
    let other = Other::new(db, &[10]);
    let folder = |id: i64, parent: i64, seq: i64| other.folder(id, &format!("F{id}"), (10, parent), (seq, 0));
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
    assert!(matches!(&all[..], [Came::Folder(f, [inside, ..])] if f.id == 7 && inside == &[8]), "{all:?}");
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
    let other = Other::new(db, &[10, 20]);
    let hear_all = |state: &mut State, db: &mut rusqlite::Connection, said: (wire::Say, String)| {
        state.keep(db, &[said]).unwrap();
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
        all.iter().filter_map(|c| if let Came::Folder(f, ..) = c { Some((f.space, f.parent)) } else { None }).collect::<Vec<_>>()
    };
    hear_all(&mut state, db, hear(r#"{"t":"item","kind":"space","item":"20","space":"20","data":{"name":"S"}}"#));
    hear_all(&mut state, db, other.folder(77, "Board", (20, 0), (1, 0)));
    // 8 is made in there and sent. The connection goes before the answer comes, and the folder goes to Personal with it.
    db.execute("INSERT INTO folders (id, name, pos, parent, space) VALUES (8, 'Card', 1.0, 77, 20)", []).unwrap();
    assert_eq!(state.pack(db, &who, 10, true, true).unwrap().len(), 1);
    db.execute("UPDATE folders SET space = NULL WHERE id IN (8, 77)", []).unwrap();
    // The server has it as it was sent, and says so.
    let card = other.folder(8, "Card", (20, 77), (2, 0));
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
    let other = Other::new(db, &[10, 20]);
    let folder = |space: i64, moves: i64, seq: i64| other.folder(77, "Plans", (space, 0), (seq, moves));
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
    let met = |state: &mut State, db: &mut rusqlite::Connection, name: &str| state.met(db, &mut wire::Me::read(&rune_json::parse_owned(&me(name)).unwrap()), &me(name)).unwrap();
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

/// Ana with a Personal space, 10, and two shared ones, 20 and 30, on a device that plays the server by hand.
struct Alone { store: Sqlite, state: sandstone::sync::book::State, who: sandstone::sync::wire::Me, other: Other }

const SHARED: &str = r#",{"id":"20","name":"S","look":"","personal":false,"role":"owner","open":true,"people":[]},{"id":"30","name":"T","look":"","personal":false,"role":"owner","open":true,"people":[]}"#;

fn ana(more: &str) -> String {
    format!(r#"{{"id":"1","email":"ana@example.com","name":"Ana","plus":true,"spaces":[{{"id":"10","name":"","personal":true,"role":"owner","open":true,"people":[]}}{more}]}}"#)
}

fn alone() -> Alone {
    use sandstone::store::Store;
    use sandstone::sync::{book::State, wire};
    let (mut store, mut state) = (Sqlite::in_memory().unwrap(), State::default());
    let who = wire::Me::read(&rune_json::parse_owned(&ana(SHARED)).unwrap());
    let (db, _) = store.sync().unwrap();
    state.sign_in(db, &ana(SHARED), "secret").unwrap();
    let other = Other::new(db, &[10, 20, 30]);
    let mut me = who.clone();
    state.met(db, &mut me, &ana(SHARED)).unwrap();
    let all = state.merge(db, 100, &[]).unwrap();
    state.took(db, &all).unwrap();
    Alone { store, state, who, other }
}

#[test]
fn what_is_made_in_a_space_that_goes_at_that_moment_comes_home() {
    use sandstone::store::Store;
    use sandstone::sync::{book::Came, wire};
    let Alone { mut store, mut state, other, .. } = alone();
    let (db, _) = store.sync().unwrap();
    state.keep(db, &[other.folder(77, "Plans", (20, 0), (1, 0)), other.folder(78, "Old", (30, 0), (1, 0))]).unwrap();
    let all = state.merge(db, 100, &[]).unwrap();
    state.took(db, &all).unwrap();
    state.caught_up();
    // Another folder was put in there and not sent yet, and it gets a new name at the same time.
    db.execute("UPDATE folders SET space = 20 WHERE id = 78", []).unwrap();
    state.keep(db, &[other.folder(78, "New", (30, 0), (2, 0))]).unwrap();
    // She is taken out of it. Before the window shows that, she makes a folder and a note in there.
    let left = ana(&format!(",{{{}", SHARED.rsplit_once(",{").unwrap().1));
    let mut me = wire::Me::read(&rune_json::parse_owned(&left).unwrap());
    state.met(db, &mut me, &left).unwrap();
    let all = state.merge(db, 100, &[]).unwrap();
    assert!(all.iter().any(|c| matches!(c, Came::NoSpace(20))), "{all:?}");
    db.execute("INSERT INTO folders (id, name, pos, parent, space) VALUES (8, 'Mine', 1.0, 77, 20)", []).unwrap();
    db.execute("INSERT INTO notes (id, title, preview, created, edited, folder, space) VALUES (9, 'Note', '', 1, 1, 8, 20)", []).unwrap();
    state.took(db, &all).unwrap();
    let place = |db: &rusqlite::Connection, q: &str| db.query_row(q, [], |r| Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, Option<i64>>(1)?))).unwrap();
    assert_eq!(place(db, "SELECT space, parent FROM folders WHERE id = 8"), (None, None));
    assert_eq!(place(db, "SELECT space, folder FROM notes WHERE id = 9"), (None, Some(8)), "it stays in the folder that came along");
    assert_eq!(place(db, "SELECT count(*), 0 FROM folders WHERE id = 77"), (Some(0), Some(0)));
    let named: (Option<i64>, String) = db.query_row("SELECT space, name FROM folders WHERE id = 78", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(named, (None, "New".into()));
    let left: String = db.query_row("SELECT group_concat(item, ' ') FROM (SELECT item FROM changed ORDER BY item)", [], |r| r.get(0)).unwrap();
    assert_eq!(left, "8 9 78", "the server hears of all three");
}

/// A folder and a note of hers are in one that is still in another space here, and on its way to them. A space that goes meanwhile has nothing to
/// do with that.
#[test]
fn what_waits_for_its_folder_stays_in_it_while_a_space_goes() {
    use sandstone::store::Store;
    use sandstone::sync::{book::Came, wire};
    let Alone { mut store, mut state, other, .. } = alone();
    let (db, _) = store.sync().unwrap();
    state.keep(db, &[other.folder(77, "Plans", (20, 0), (1, 0)), other.folder(78, "Old", (30, 0), (1, 0))]).unwrap();
    let all = state.merge(db, 100, &[]).unwrap();
    state.took(db, &all).unwrap();
    state.caught_up();
    db.execute("INSERT INTO folders (id, name, pos, parent) VALUES (5, 'Inner', 1.0, 77)", []).unwrap();
    db.execute("INSERT INTO notes (id, title, preview, created, edited, folder) VALUES (6, 'Note', '', 1, 1, 77)", []).unwrap();
    // She is out of the third one, where she has made something. That comes home, out of the folder that goes.
    let left = ana(SHARED.rsplit_once(",{").unwrap().0);
    let mut me = wire::Me::read(&rune_json::parse_owned(&left).unwrap());
    state.met(db, &mut me, &left).unwrap();
    db.execute("INSERT INTO folders (id, name, pos, parent, space) VALUES (8, 'Mine', 1.0, 78, 30)", []).unwrap();
    let all = state.merge(db, 100, &[]).unwrap();
    assert!(all.iter().any(|c| matches!(c, Came::NoSpace(30))), "{all:?}");
    state.took(db, &all).unwrap();
    let up = |db: &rusqlite::Connection, q: &str| db.query_row(q, [], |r| r.get::<_, Option<i64>>(0)).unwrap();
    assert_eq!(up(db, "SELECT parent FROM folders WHERE id = 5"), Some(77));
    assert_eq!(up(db, "SELECT folder FROM notes WHERE id = 6"), Some(77));
    assert_eq!((up(db, "SELECT parent FROM folders WHERE id = 8"), up(db, "SELECT space FROM folders WHERE id = 8")), (None, None));
}

#[test]
fn a_comment_that_was_refused_goes_where_its_note_went() {
    use sandstone::store::Store;
    use sandstone::sync::{book::Send, words::Why};
    let Alone { mut store, mut state, who, .. } = alone();
    let (db, _) = store.sync().unwrap();
    db.execute("INSERT INTO notes (id, title, preview, created, edited, space) VALUES (5, 'Note', '', 1, 1, 20)", []).unwrap();
    db.execute(r#"INSERT INTO comments (id, note, by_id, at, data) VALUES (6, 5, 1, 1, '{"text":"What about this"}')"#, []).unwrap();
    let mut seq = 0;
    let comment = |all: Vec<sandstone::sync::book::Out>| all.into_iter().find(|o| o.item == 6);
    let place = |o: &sandstone::sync::book::Out| if let Send::Put { now, .. } = &o.what { now.space } else { 0 };
    // The server takes all that is sent but for the comment, until that is sent too.
    let mut next = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection| (0..6).find_map(|_| {
        let all = state.pack(db, &who, 10, true, true).unwrap();
        for o in all.iter().filter(|o| o.item != 6) { seq += 1; state.sent(db, o, seq, 0).unwrap(); }
        comment(all)
    });
    let first = next(&mut state, db).expect("it is sent");
    assert_eq!(place(&first), 20);
    // The note goes to the other space while the comment is on its way, so there is no such note in that space any more.
    db.execute("UPDATE notes SET space = 30 WHERE id = 5", []).unwrap();
    state.refused(db, &first, &Why::Gone, 0).unwrap();
    let again = next(&mut state, db).expect("it is sent again");
    assert_eq!(place(&again), 30);
    // Refused in the same place twice, it isn't sent over and over.
    state.refused(db, &again, &Why::Gone, 0).unwrap();
    assert!(next(&mut state, db).is_none());
}

#[test]
fn a_new_line_sends_what_the_one_before_had_on_its_way() {
    use sandstone::store::Store;
    let Alone { mut store, mut state, who, .. } = alone();
    let (db, _) = store.sync().unwrap();
    state.taken_over(1);
    db.execute("INSERT INTO folders (id, name, pos, space) VALUES (8, 'Mine', 1.0, 20)", []).unwrap();
    assert_eq!(state.pack(db, &who, 10, true, true).unwrap().len(), 1);
    assert!(state.pack(db, &who, 10, true, true).unwrap().is_empty(), "it is on its way");
    state.taken_over(2);
    assert!(state.is_line(2) && !state.is_line(1));
    assert_eq!(state.pack(db, &who, 10, true, true).unwrap().len(), 1, "nobody waits for the answer to the first one");
    // The one before starts late. It doesn't get anything back.
    state.taken_over(1);
    assert!(state.is_line(2));
}

#[test]
fn moved_and_back_before_the_answer_is_told() {
    use sandstone::store::Store;
    use sandstone::sync::book::Send;
    let Alone { mut store, mut state, who, other } = alone();
    let (db, _) = store.sync().unwrap();
    let hear = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection, said| {
        state.keep(db, &[said]).unwrap();
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
    };
    // Everything in both spaces was heard.
    for space in ["20", "30"] {
        hear(&mut state, db, sync::wire::unpack(&sync::wire::pack(&format!(r#"{{"t":"here","space":"{space}","seq":0}}"#), &[])).unwrap());
    }
    hear(&mut state, db, other.folder(77, "Plans", (20, 0), (1, 0)));
    // It goes to the other space. The server takes it, and the line breaks before the answer. It is moved back.
    db.execute("UPDATE folders SET space = 30 WHERE id = 77", []).unwrap();
    assert_eq!(state.pack(db, &who, 10, true, true).unwrap().len(), 1);
    state.cut();
    db.execute("UPDATE folders SET space = 20 WHERE id = 77", []).unwrap();
    // The next one is there, and what happened meanwhile wasn't heard yet.
    assert!(state.pack(db, &who, 10, true, false).unwrap().is_empty());
    hear(&mut state, db, other.folder(77, "Plans", (30, 0), (1, 1)));
    assert_eq!(db.query_row("SELECT space FROM folders WHERE id = 77", [], |r| r.get::<_, i64>(0)).unwrap(), 20, "where it was put last");
    let out = state.pack(db, &who, 10, true, true).unwrap();
    assert!(matches!(&out[..], [o] if matches!(&o.what, Send::Put { now, .. } if now.space == 20)), "and everybody hears that: {out:?}");
}

/// What our server could say of a thing with these keys, if it had them in a box of `around`.
fn said_of(kind: &str, id: i64, (around, ring): (&sync::keys::Ring, &sync::keys::Ring), (space, parent): (i64, i64), (seq, moves): (i64, i64)) -> (sync::wire::Say, String) {
    let sealed = |r: &sync::keys::Ring, k: &str, b: &[u8]| format!("~{}", rune_base64::STANDARD.encode(&r.newest().seal(&format!("item {id} {k}"), b)));
    let data = json!({ "key": sealed(around, "key", &ring.bytes()), "name": sealed(ring, "name", b"\"Plans\""), "pos": sealed(ring, "pos", b"1.0") });
    let v = json!({ "t": "item", "kind": kind, "item": id.to_string(), "space": space.to_string(), "parent": parent.to_string(), "seq": seq, "moves": moves, "data": data });
    sync::wire::unpack(&sync::wire::pack(&rune_json::to_string(&v).unwrap(), &[])).unwrap()
}

/// Whoever has our server keeps every box it ever got, and somebody who was let in once knows an old key. They say that a private folder is
/// back in the shared space, or that it has other keys now. What is written in it next must not be sealed for them.
#[test]
fn an_old_box_moves_nothing_to_where_it_was() {
    use sandstone::store::Store;
    use sandstone::sync::book::Send;
    use sandstone::sync::keys::{Ring, ring};
    for how in ["old", "gone-old", "fork", "gone-fork", "strange", "real"] {
        let Alone { mut store, mut state, who, other } = alone();
        let (db, _) = store.sync().unwrap();
        let hear = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection, said: Vec<_>| {
            state.keep(db, &said).unwrap();
            let all = state.merge(db, 100, &[]).unwrap();
            state.took(db, &all).unwrap();
        };
        let here = |space: i64| sync::wire::unpack(&sync::wire::pack(&format!(r#"{{"t":"here","space":"{space}","seq":1}}"#), &[])).unwrap();
        let (own, shared) = (ring(&other.0, 30).unwrap().unwrap(), ring(&other.0, 20).unwrap().unwrap());
        let first = Ring::new();
        let second = first.grown();
        hear(&mut state, db, vec![here(10), here(20), here(30), said_of("folder", 77, (&shared, &first), (20, 0), (1, 0))]);
        hear(&mut state, db, vec![said_of("folder", 77, (&own, &second), (30, 0), (2, 1))]);
        let at = |db: &rusqlite::Connection| db.query_row("SELECT space FROM folders WHERE id = 77", [], |r| r.get::<_, Option<i64>>(0)).ok();
        assert_eq!((at(db), ring(db, 77).unwrap().unwrap().n()), (Some(Some(30)), 2), "it is where only she is now");
        if how.starts_with("gone") {
            hear(&mut state, db, vec![sync::wire::unpack(&sync::wire::pack(r#"{"t":"item","kind":"folder","item":"77","space":"20","seq":8,"moves":4,"gone":true}"#, &[])).unwrap()]);
        }
        let ends = match how { "real" => second.grown(), "strange" => Ring::new(), h if h.ends_with("fork") => first.grown(), _ => first.clone() };
        // It is said twice when the connection went in between. That changes nothing.
        let said = said_of("folder", 77, (&shared, &ends), (20, 0), (9, 5));
        hear(&mut state, db, vec![said.clone(), said]);
        let has = ring(db, 77).unwrap().unwrap();
        let sent: Vec<_> = state.pack(db, &who, 10, true, true).unwrap().into_iter().filter(|o| o.item == 77).collect();
        if how == "real" {
            assert_eq!((at(db), sent.len()), (Some(Some(20)), 0), "with the newest key it is really there: {sent:?}");
            continue;
        }
        let Some(Send::Put { now, head, ring: Some((new, _)) }) = sent.first().map(|o| &o.what) else { panic!("{how}: {sent:?}") };
        assert!(new.newest() != has.newest() && sent.len() == 1);
        let key = rune_base64::STANDARD.decode(head.get("data").and_then(|d| d.get("key")).unwrap().as_str().unwrap().trim_start_matches('~')).unwrap();
        let opens = |r: &Ring| r.newest().open("item 77 key", &key);
        if how.starts_with("gone") {
            // There is nothing of it here any more. It is there again as they say, with the keys that came, one more, and none from when it
            // was private.
            assert_eq!(at(db), Some(Some(20)));
            let all = opens(&shared).unwrap();
            assert!(!all.windows(32).any(|w| w == &second.bytes()[..32]), "{how}: a key from when it was private goes to them");
        } else {
            // It stays, and the server hears so, with another key that is only for this place.
            assert_eq!((at(db), now.space), (Some(Some(30)), 30), "{how}: it isn\u{2019}t there because our server says so");
            assert!(has.newest() == second.newest() && opens(&own).is_some() && opens(&shared).is_none(), "{how}");
            // What another device of hers wrote with its own next key, while it was away, can be read. From somebody who knew none of them
            // nothing can.
            let words = ends.newest().seal("body 77", b"x");
            assert_eq!(has.open("body 77", &words).is_some(), how != "strange", "{how}");
        }
    }
}

/// A folder is removed, and what was in it is still here. Its key is in a box of the folder, so the server hears first that it is somewhere
/// else, also when somebody put it in there after the folder was removed here, and that it is there is only just arriving.
#[test]
fn a_folder_goes_after_what_was_in_it() {
    use sandstone::store::Store;
    use sandstone::sync::{book::Send, keys::{Ring, ring}, wire};
    for how in ["taken out", "put in since", "just arriving", "refused", "may only read"] {
        let Alone { mut store, mut state, mut who, other } = alone();
        let (db, _) = store.sync().unwrap();
        let hear = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection, said: Vec<_>| {
            state.keep(db, &said).unwrap();
            let all = state.merge(db, 100, &[]).unwrap();
            state.took(db, &all).unwrap();
        };
        let here = |space: i64| wire::unpack(&wire::pack(&format!(r#"{{"t":"here","space":"{space}","seq":1}}"#), &[])).unwrap();
        let shared = ring(&other.0, 20).unwrap().unwrap();
        let (outer, inner) = (Ring::new(), Ring::new());
        let inside = said_of("folder", 78, (&outer, &inner), (20, 77), (2, 0));
        hear(&mut state, db, vec![here(10), here(20), here(30), said_of("folder", 77, (&shared, &outer), (20, 0), (1, 0))]);
        if how != "just arriving" { hear(&mut state, db, vec![inside.clone()]) }
        db.execute("UPDATE folders SET parent = NULL WHERE id = 78", []).unwrap();
        db.execute("DELETE FROM folders WHERE id = 77", []).unwrap();
        // Nothing is written down about it here, as when it came into the folder after that was gone.
        if how == "put in since" { db.execute("DELETE FROM changed WHERE item = 78", []).unwrap(); }
        if how == "just arriving" { state.keep(db, &[inside]).unwrap(); }
        if how == "may only read" {
            // Since they were away. The server says no to all of it, so nothing is taken out of there, over and over.
            who = wire::Me::read(&rune_json::parse_owned(&ana(&SHARED.replacen(r#""role":"owner""#, r#""role":"member","level":"read""#, 1))).unwrap());
            db.execute("DELETE FROM changed WHERE item = 78", []).unwrap();
        }
        let is_gone = |all: &[sandstone::sync::book::Out]| all.iter().any(|o| o.item == 77 && matches!(o.what, Send::Gone { .. }));
        let (mut went, mut gone) = (Vec::new(), false);
        for _ in 0..4 {
            let out = state.pack(db, &who, 10, true, true).unwrap();
            if is_gone(&out) {
                gone = true;
                break;
            }
            if let Some(o) = out.iter().find(|o| o.item == 78) {
                let Send::Put { now, .. } = &o.what else { panic!("{how}: {o:?}") };
                assert_eq!(now.parent, 0, "{how}");
                went.push(o.item);
                if how == "refused" { state.refused(db, o, &sync::words::Why::Access, 0).unwrap(); } else { state.sent(db, o, 5, 0).unwrap(); }
            }
            let all = state.merge(db, 100, &[]).unwrap();
            state.took(db, &all).unwrap();
        }
        assert_eq!(went.len(), usize::from(how != "may only read"), "{how}: it is out of the folder first");
        assert!(gone, "{how}: then the folder goes");
    }
}

/// Two computers have the same note. One of them put it on the server and is gone before it sent the words, so the other one waits for them.
/// Where nobody else reads the note it sends its own. Where others do it doesn't, because it may have been taken out of there meanwhile.
#[test]
fn words_that_never_came_are_sent_by_who_has_them() {
    use sandstone::store::Store;
    use sandstone::sync::{book::Send, keys::{Ring, ring}, wire};
    for (space, others) in [(10, ""), (20, ""), (20, r#"{"id":"1","name":"Ana","role":"owner"},{"id":"2","name":"Bo","role":"member"}"#)] {
        let Alone { mut store, mut state, other, .. } = alone();
        let (db, _) = store.sync().unwrap();
        let who = wire::Me::read(&rune_json::parse_owned(&ana(&SHARED.replacen(r#""people":[]"#, &format!(r#""people":[{others}]"#), 1))).unwrap());
        let here = |space: i64| wire::unpack(&wire::pack(&format!(r#"{{"t":"here","space":"{space}","seq":1}}"#), &[])).unwrap();
        let around = ring(&other.0, space).unwrap().unwrap();
        state.keep(db, &[here(10), here(20), here(30), said_of("note", 5, (&around, &Ring::new()), (space, 0), (1, 0))]).unwrap();
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
        db.execute_batch(&format!("INSERT OR REPLACE INTO notes (id, title, preview, created, edited, space) VALUES (5, 'Note', '', 1, 1, {});
            INSERT OR REPLACE INTO blocks (note, id, pos, kind, text, marks) VALUES (5, 1, 1.0, 'title', 'Note', '');
            INSERT INTO said (space, what, value, told) VALUES (10, 'o 0', '', 0); INSERT OR IGNORE INTO yields (item) VALUES (5); INSERT OR IGNORE INTO changed (item, kind, n) VALUES (5, 'note', 900);", if space == 10 { "NULL" } else { "20" })).unwrap();
        // Not before everything is heard, because they can still be on their way.
        let sends = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection, fresh| state.pack(db, &who, 10, true, fresh).unwrap().iter().any(|o| o.item == 5 && matches!(o.what, Send::Up { .. }));
        assert!(!sends(&mut state, db, false), "{space} {others}");
        assert_eq!(sends(&mut state, db, true), others.is_empty(), "{space} {others}");
    }
}

/// Everybody updates at once. Somebody else seals the last of a shared space while words from before that are still waiting to be looked at
/// here. They came when such words were right, so they are taken. What comes readable after that isn't from anybody in the space.
#[test]
fn words_from_just_before_everything_was_sealed_are_taken() {
    use sandstone::store::Store;
    use sandstone::sync::{keys::{Ring, is_shut}, wire};
    for late in [false, true] {
        let Alone { mut store, mut state, other, .. } = alone();
        let (db, _) = store.sync().unwrap();
        let here = |space: i64| wire::unpack(&wire::pack(&format!(r#"{{"t":"here","space":"{space}","seq":1}}"#), &[])).unwrap();
        let around = sync::keys::ring(&other.0, 20).unwrap().unwrap();
        let doc = loro::LoroDoc::new();
        doc.get_map("words").insert("a", 1).unwrap();
        let words = doc.export(loro::ExportMode::all_updates()).unwrap();
        let up = wire::unpack(&wire::pack(r#"{"t":"up","kind":"note","item":"5","space":"20","seq":2,"moves":0,"by":"2","at":5}"#, &words)).unwrap();
        db.execute("DELETE FROM whole", []).unwrap();
        state.keep(db, &[here(20), said_of("note", 5, (&around, &Ring::new()), (20, 0), (1, 0))]).unwrap();
        if !late { state.keep(db, std::slice::from_ref(&up)).unwrap(); }
        db.execute("INSERT INTO whole (space) VALUES (20)", []).unwrap();
        if late { state.keep(db, &[up]).unwrap(); }
        for _ in 0..3 {
            let all = state.merge(db, 100, &[]).unwrap();
            state.took(db, &all).unwrap();
        }
        assert_eq!(is_shut(db, 5).unwrap(), late, "came after everything was sealed: {late}");
    }
}

/// The same moment, and this device is told that everything is sealed just before it looks at the words from before that. It takes them no more, so
/// it has to hear that note again: nobody will tell it once more by themselves. Only once, or a server that goes on like that keeps it busy.
#[test]
fn words_from_before_that_are_looked_at_after_everything_was_sealed() {
    use sandstone::store::Store;
    use sandstone::sync::{keys::{Ring, is_shut}, wire};
    for told_first in [true, false] {
        let Alone { mut store, mut state, other, .. } = alone();
        let (db, _) = store.sync().unwrap();
        let around = sync::keys::ring(&other.0, 20).unwrap().unwrap();
        let words = { let doc = loro::LoroDoc::new(); doc.get_map("words").insert("a", 1).unwrap(); doc.export(loro::ExportMode::all_updates()).unwrap() };
        let up = |seq: i64| wire::unpack(&wire::pack(&format!(r#"{{"t":"up","kind":"note","item":"5","space":"20","seq":{seq},"moves":0,"by":"2","at":5}}"#), &words)).unwrap();
        let met = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection, bare: &str| {
            let me = ana(&SHARED.replacen(r#""open":true"#, &format!(r#""open":true,"ring":{{"n":1,"has":1,"bare":[{bare}]}}"#), 1));
            state.met(db, &mut wire::Me::read(&rune_json::parse_owned(&me).unwrap()), &me).unwrap();
        };
        let merge = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection| for _ in 0..3 { let all = state.merge(db, 100, &[]).unwrap(); state.took(db, &all).unwrap(); };
        let from = |db: &rusqlite::Connection| db.query_row("SELECT seq FROM reached WHERE space = 20", [], |r| r.get::<_, i64>(0)).unwrap();
        db.execute("INSERT OR IGNORE INTO whole (space) VALUES (20)", []).unwrap();
        met(&mut state, db, r#""5""#);
        state.keep(db, &[wire::unpack(&wire::pack(r#"{"t":"here","space":"20","seq":3}"#, &[])).unwrap(), said_of("note", 5, (&around, &Ring::new()), (20, 0), (1, 0)), up(2)]).unwrap();
        if told_first { met(&mut state, db, "") }
        merge(&mut state, db);
        assert!(told_first || is_shut(db, 5).unwrap() && !state.retells(db).unwrap(), "they aren't sealed yet, so there is nothing to hear");
        if told_first {
            assert!(state.retells(db).unwrap(), "it hears them again");
        } else {
            met(&mut state, db, "");
            assert!(state.went_back(), "it hears them again");
        }
        assert_eq!((from(db), is_shut(db, 5).unwrap()), (-1, false));
        if !told_first { continue }
        state.keep(db, &[up(4)]).unwrap();
        merge(&mut state, db);
        assert!(is_shut(db, 5).unwrap() && !state.retells(db).unwrap(), "not for ever");
    }
}

/// A folder goes to a new space, and that is heard before the key of that space comes. Whoever is in the whole space waits for it. Only a
/// guest, who never gets that key, goes on with what they have.
#[test]
fn a_folder_in_a_new_space_waits_for_the_key_of_it() {
    use sandstone::store::Store;
    use sandstone::sync::{keys::{Ring, put_ring, ring}, wire};
    for role in ["member", "guest"] {
        let Alone { mut store, mut state, other, .. } = alone();
        let (db, _) = store.sync().unwrap();
        let here = |space: i64| wire::unpack(&wire::pack(&format!(r#"{{"t":"here","space":"{space}","seq":1}}"#), &[])).unwrap();
        let shared = ring(&other.0, 20).unwrap().unwrap();
        let (first, new) = (Ring::new(), Ring::new());
        let second = first.grown();
        state.keep(db, &[here(10), here(20), here(30), said_of("folder", 77, (&shared, &first), (20, 0), (1, 0))]).unwrap();
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
        let more = format!(r#"{SHARED},{{"id":"40","name":"N","look":"","personal":false,"role":"{role}","open":true,"people":[]}}"#);
        let mut me = wire::Me::read(&rune_json::parse_owned(&ana(&more)).unwrap());
        state.met(db, &mut me, &ana(&more)).unwrap();
        // Only its key is new in there. The name is as it was, sealed with the one before.
        let mut said = said_of("folder", 77, (&new, &second), (40, 0), (2, 1));
        let before = said_of("folder", 77, (&new, &first), (40, 0), (2, 1));
        let part = |s: &str, k: &str| rune_json::parse_owned(s).unwrap().get("data").and_then(|d| d.get(k)).unwrap().as_str().unwrap().to_owned();
        for k in ["name", "pos"] { said.1 = said.1.replace(&part(&said.1, k), &part(&before.1, k)) }
        state.keep(db, &[here(40), said]).unwrap();
        for _ in 0..2 {
            let all = state.merge(db, 100, &[]).unwrap();
            state.took(db, &all).unwrap();
        }
        let has = |db: &rusqlite::Connection| ring(db, 77).unwrap().unwrap().n();
        assert_eq!(has(db), 1, "{role}");
        assert_eq!(db.query_row("SELECT count(*) FROM shut WHERE item = 77", [], |r| r.get::<_, i64>(0)).unwrap(), i64::from(role == "member"), "{role}");
        if role == "guest" { continue }
        put_ring(db, 40, &new, &[]).unwrap();
        state.retry();
        for _ in 0..3 {
            let all = state.merge(db, 100, &[]).unwrap();
            state.took(db, &all).unwrap();
        }
        assert_eq!(has(db), 2, "what is written in it next can be read");
    }
}

/// A folder was just made here, and the server never said that it has it. Somebody who has the key of another folder says that it is in there,
/// with keys of their own.
#[test]
fn a_new_folder_takes_no_keys_from_another_place() {
    use sandstone::store::Store;
    use sandstone::sync::keys::{Ring, ring};
    for (parent, takes) in [(79, false), (0, true)] {
        let Alone { mut store, mut state, who, other } = alone();
        let (db, _) = store.sync().unwrap();
        for space in ["10", "20", "30"] {
            state.keep(db, &[sync::wire::unpack(&sync::wire::pack(&format!(r#"{{"t":"here","space":"{space}","seq":0}}"#), &[])).unwrap()]).unwrap();
        }
        state.keep(db, &[other.folder(79, "Open", (20, 0), (1, 0))]).unwrap();
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
        db.execute("INSERT INTO folders (id, name, pos, space) VALUES (77, 'New', 2.0, 20)", []).unwrap();
        assert_eq!(state.pack(db, &who, 10, true, true).unwrap().len(), 1);
        let (mine, theirs) = (ring(db, 77).unwrap().unwrap(), Ring::new());
        let around = ring(db, if parent == 0 { 20 } else { parent }).unwrap().unwrap();
        state.cut();
        state.keep(db, &[said_of("folder", 77, (&around, &theirs), (20, parent), (3, 0))]).unwrap();
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
        // In the place where it is here it was another device of hers that was first. Both have the same keys then.
        assert_eq!(ring(db, 77).unwrap().unwrap().newest() == theirs.newest(), takes, "in {parent}");
        assert!(takes || ring(db, 77).unwrap().unwrap().newest() == mine.newest());
    }
}

/// The server says that a private note is gone, and then sends words of it again as if they were in the shared space. A place comes with a key,
/// never with words. When it does, the words that waited are there.
#[test]
fn words_alone_dont_say_where_a_note_is() {
    use sandstone::store::Store;
    use sandstone::sync::book::Send;
    let Alone { store, mut state, who, .. } = alone();
    let mut store = filled(store, vec![note("Diary", &["tiger"])]);
    let (db, _) = store.sync().unwrap();
    for space in ["10", "20", "30"] {
        state.keep(db, &[sync::wire::unpack(&sync::wire::pack(&format!(r#"{{"t":"here","space":"{space}","seq":0}}"#), &[])).unwrap()]).unwrap();
    }
    // Only she is in that one.
    db.execute("UPDATE notes SET space = 30", []).unwrap();
    let id: i64 = db.query_row("SELECT id FROM notes", [], |r| r.get(0)).unwrap();
    let (mut data, mut words) = (None, None);
    for n in 1..6 {
        for o in state.pack(db, &who, 10, true, true).unwrap() {
            match &o.what {
                Send::Put { head, .. } => data = head.get("data").cloned(),
                Send::Up { body, .. } => words = Some(body.clone()),
                x => panic!("{x:?}"),
            }
            state.sent(db, &o, n, 0).unwrap();
        }
    }
    let (data, words) = (data.expect("its details"), words.expect("its words"));
    let hear = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection, v: rune_json::Value, body: &[u8]| {
        state.keep(db, &[sync::wire::unpack(&sync::wire::pack(&rune_json::to_string(&v).unwrap(), body)).unwrap()]).unwrap();
        for _ in 0..2 {
            let all = state.merge(db, 100, &[]).unwrap();
            state.took(db, &all).unwrap();
        }
    };
    let id_ = id.to_string();
    let there = |db: &rusqlite::Connection| db.query_row("SELECT space FROM notes WHERE id = ?1", [id], |r| r.get::<_, Option<i64>>(0)).ok();
    assert_eq!(there(db), Some(Some(30)));
    hear(&mut state, db, json!({ "t": "item", "kind": "note", "item": id_.clone(), "space": "20", "seq": 7, "moves": 0, "gone": true }), &[]);
    hear(&mut state, db, json!({ "t": "up", "kind": "note", "item": id_.clone(), "space": "20", "parent": "0", "seq": 8, "moves": 0 }), &words);
    assert_eq!(there(db), None, "it isn't in the shared space");
    // Nor when its details come without any box.
    hear(&mut state, db, json!({ "t": "item", "kind": "note", "item": id_.clone(), "space": "20", "parent": "0", "seq": 9, "moves": 0, "data": { "title": "\"Diary\"" } }), &[]);
    assert_eq!(there(db), None, "it isn't in the shared space");
    assert!(!state.pack(db, &who, 10, true, true).unwrap().iter().any(|o| o.item == id));
    // The real one, from her own space.
    hear(&mut state, db, json!({ "t": "item", "kind": "note", "item": id_.clone(), "space": "30", "parent": "0", "seq": 10, "moves": 1, "data": data }), &[]);
    assert_eq!(there(db), Some(Some(30)));
    assert_eq!(db.query_row("SELECT count(*) FROM blocks WHERE note = ?1 AND text = 'tiger'", [id], |r| r.get::<_, i64>(0)).unwrap(), 1, "and its words are there");
}

/// Somebody was away while a folder got a newer key and was deleted. They put it back with the keys they have. What is written in it
/// after that has to be readable for them, and for a device that never saw any of it.
#[test]
fn a_folder_that_was_put_back_with_an_older_key_gets_a_new_one() {
    use sandstone::store::Store;
    use sandstone::sync::{book::Send, keys::{Ring, put_ring, ring}};
    let Alone { mut store, mut state, who, other } = alone();
    let (db, _) = store.sync().unwrap();
    for space in ["10", "20", "30"] {
        state.keep(db, &[sync::wire::unpack(&sync::wire::pack(&format!(r#"{{"t":"here","space":"{space}","seq":0}}"#), &[])).unwrap()]).unwrap();
    }
    let hear = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection, said| {
        state.keep(db, &[said]).unwrap();
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
    };
    hear(&mut state, db, other.folder(77, "Plans", (20, 0), (1, 0)));
    let old = ring(db, 77).unwrap().unwrap();
    {
        let over: Vec<u8> = db.query_row("SELECT over FROM rings WHERE item = 77", [], |r| r.get(0)).unwrap();
        put_ring(db, 77, &old.grown(), &over).unwrap();
    }
    let newer = ring(db, 77).unwrap().unwrap();
    assert_eq!((old.n(), newer.n()), (1, 2));
    hear(&mut state, db, sync::wire::unpack(&sync::wire::pack(r#"{"t":"item","kind":"folder","item":"77","space":"20","seq":5,"moves":0,"gone":true}"#, &[])).unwrap());
    hear(&mut state, db, other.folder(77, "Plans", (20, 0), (9, 0)));
    // Something new is put in it at once. The folder goes first, with a key that is in the box the server gets.
    db.execute("INSERT INTO folders (id, name, pos, space, parent) VALUES (79, 'Inside', 1.0, 20, 77)", []).unwrap();
    let out = state.pack(db, &who, 10, true, true).unwrap();
    let Some(o) = out.iter().find(|o| o.item == 77) else { panic!("the folder is sent again: {out:?}") };
    let Send::Put { head, .. } = &o.what else { panic!("{o:?}") };
    let key: String = head.get("data").and_then(|d| d.get("key")).and_then(|k| k.as_str()).expect("with its keys").to_owned();
    let around = ring(&other.0, 20).unwrap().unwrap();
    let theirs = Ring::read(&around.open("item 77 key", &rune_base64::STANDARD.decode(key.strip_prefix('~').unwrap()).unwrap()).unwrap()).unwrap();
    state.sent(db, o, 10, 0).unwrap();
    assert_eq!(theirs.newest().bytes(), ring(db, 77).unwrap().unwrap().newest().bytes(), "what is sealed here from now on opens there");
    let all = state.pack(db, &who, 10, true, true).unwrap();
    assert!(all.iter().chain(&out).any(|o| o.item == 79), "and what is in it goes then");
    for o in all.iter().filter(|o| o.item == 79) { state.sent(db, o, 11, 0).unwrap(); }
    assert!(!state.pack(db, &who, 10, true, true).unwrap().iter().any(|o| o.item == 77), "once is enough");
}

/// A space is removed with everything in it, and Undo makes it again. The server counts from none then, so the folder that comes back was
/// moved fewer times than the one that went.
#[test]
fn what_comes_back_with_its_space_is_news() {
    use sandstone::store::Store;
    let said = |words: &str| sync::wire::unpack(&sync::wire::pack(words, &[])).unwrap();
    let here = |space: i64, seq: i64| said(&format!(r#"{{"t":"here","space":"{space}","seq":{seq}}}"#));
    let gone = || said(r#"{"t":"item","kind":"folder","item":"77","space":"20","seq":9,"moves":1,"gone":true}"#);
    let is = |db: &rusqlite::Connection| db.query_row("SELECT space FROM folders WHERE id = 77", [], |r| r.get::<_, Option<i64>>(0)).ok();
    // In the space that came back, and in another one that it was taken to right after. All at once, or one after the other.
    for (to, moves) in [(20, 0), (30, 0)] {
        for each in [true, false] {
            let Alone { mut store, mut state, who: _, other } = alone();
            let (db, _) = store.sync().unwrap();
            let mut hear = |all: Vec<_>, db: &mut rusqlite::Connection| {
                for some in all.chunks(if each { 1 } else { 100 }) {
                    state.keep(db, some).unwrap();
                    let all = state.merge(db, 100, &[]).unwrap();
                    state.took(db, &all).unwrap();
                }
            };
            hear(vec![here(20, 8), here(30, 0), other.folder(77, "Site", (20, 0), (8, 1))], db);
            assert_eq!(is(db), Some(Some(20)));
            hear(vec![gone(), here(20, 9)], db);
            assert_eq!(is(db), None);
            hear(vec![here(20, 1), other.folder(77, "Site", (to, 0), (2, moves))], db);
            assert_eq!(is(db), Some(Some(to)), "to {to}, one at a time {each}");
        }
    }
    // But one that is said to be somewhere from before it went on and was removed there stays away.
    let Alone { mut store, mut state, who: _, other } = alone();
    let (db, _) = store.sync().unwrap();
    for said in [vec![here(20, 8), here(30, 0)], vec![gone()], vec![other.folder(77, "Site", (30, 0), (2, 0))]] {
        state.keep(db, &said).unwrap();
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
    }
    assert_eq!(is(db), None);
}

/// A comment is written to the disk a moment after its note went where this person can't see it. It went with the note then, and doesn't
/// wait for ever to be sent.
#[test]
fn a_comment_whose_note_just_went_goes_with_it() {
    use sandstone::store::Store;
    let Alone { mut store, mut state, who, other: _ } = alone();
    let (db, _) = store.sync().unwrap();
    for space in ["10", "20", "30"] {
        state.keep(db, &[sync::wire::unpack(&sync::wire::pack(&format!(r#"{{"t":"here","space":"{space}","seq":0}}"#), &[])).unwrap()]).unwrap();
    }
    let count = |db: &rusqlite::Connection, what: &str| db.query_row(&format!("SELECT count(*) FROM {what}"), [], |r| r.get::<_, i64>(0)).unwrap();
    let left = count(db, "changed");
    db.execute("INSERT INTO comments (id, note, by_id, at, data) VALUES (91, 90, 1, 1, '{}')", []).unwrap();
    assert_eq!(count(db, "changed"), left + 1);
    for _ in 0..2 {
        assert!(!state.pack(db, &who, 10, true, true).unwrap().iter().any(|o| o.item == 91));
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
    }
    assert_eq!((count(db, "comments"), count(db, "changed WHERE item = 91"), count(db, "came")), (0, 0, 0));
}

/// She renames a space that isn't hers, and is taken out of it at the same moment. The old name is on its way back when she hears that.
#[test]
fn a_space_goes_while_its_old_name_comes_back() {
    use sandstone::store::Store;
    use sandstone::sync::{book::Came, wire};
    let Alone { mut store, mut state, mut who, .. } = alone();
    let (db, _) = store.sync().unwrap();
    let secret = sandstone::lock::Key::new();
    sync::keys::keep_secret(db, &secret).unwrap();
    who.public = Some(sandstone::lock::Pair::of(&secret).public);
    for space in ["10", "20", "30"] {
        state.keep(db, &[wire::unpack(&wire::pack(&format!(r#"{{"t":"here","space":"{space}","seq":0}}"#), &[])).unwrap()]).unwrap();
    }
    db.execute("UPDATE spaces SET name = 'Hers' WHERE id = 20", []).unwrap();
    let out = state.pack(db, &who, 10, true, true).unwrap();
    let o = out.iter().find(|o| o.item == 20).unwrap_or_else(|| panic!("the name is sent: {out:?} {:?}", db.query_row("SELECT group_concat(item || ' ' || kind) FROM changed", [], |r| r.get::<_, Option<String>>(0))));
    state.refused(db, o, &sync::words::Why::Access, 0).unwrap();
    let left = ana(&format!(",{{{}", SHARED.rsplit_once(",{").unwrap().1));
    state.met(db, &mut wire::Me::read(&rune_json::parse_owned(&left).unwrap()), &left).unwrap();
    state.caught_up();
    let all = state.merge(db, 100, &[]).unwrap();
    assert!(all.iter().any(|c| matches!(c, Came::NoSpace(20))), "{all:?}");
}

/// The server refuses a comment because its note went, and that comes while the note is still here. Nothing more comes after it.
#[test]
fn a_refused_comment_goes_when_its_note_does() {
    use sandstone::store::Store;
    for together in [false, true] {
        let Alone { mut store, mut state, who, other } = alone();
        let (db, _) = store.sync().unwrap();
        state.keep(db, &[other.folder(77, "Plans", (20, 0), (1, 0))]).unwrap();
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
        let count = |db: &rusqlite::Connection, what: &str| db.query_row(&format!("SELECT count(*) FROM {what}"), [], |r| r.get::<_, i64>(0)).unwrap();
        for space in ["10", "20", "30"] {
            state.keep(db, &[sync::wire::unpack(&sync::wire::pack(&format!(r#"{{"t":"here","space":"{space}","seq":1}}"#), &[])).unwrap()]).unwrap();
        }
        db.execute("INSERT INTO notes (id, title, preview, created, edited, folder, space) VALUES (90, 'Draft', '', 1, 1, 77, 20)", []).unwrap();
        for n in 2..6 { for o in state.pack(db, &who, 10, true, true).unwrap() { state.sent(db, &o, n, 0).unwrap(); } }
        db.execute("INSERT INTO comments (id, note, by_id, at, data) VALUES (91, 90, 1, 1, '{}')", []).unwrap();
        let out = state.pack(db, &who, 10, true, true).unwrap();
        let o = out.iter().find(|o| o.item == 91).expect("the comment is sent");
        state.refused(db, o, &sync::words::Why::Gone, 0).unwrap();
        assert!(!state.pack(db, &who, 10, true, true).unwrap().iter().any(|o| o.item == 91), "not again while the note is here");
        // Either only the note is gone by then, or the comment with it.
        db.execute("UPDATE sync SET live = 0", []).unwrap();
        if together { db.execute("DELETE FROM comments WHERE id = 91", []).unwrap(); }
        db.execute("DELETE FROM notes WHERE id = 90", []).unwrap();
        db.execute("UPDATE sync SET live = 1", []).unwrap();
        db.execute("DELETE FROM changed WHERE item = 90", []).unwrap();
        for _ in 0..2 {
            assert!(!state.pack(db, &who, 10, true, true).unwrap().iter().any(|o| o.item == 91));
            let all = state.merge(db, 100, &[]).unwrap();
            state.took(db, &all).unwrap();
        }
        assert_eq!((count(db, "comments"), count(db, "changed WHERE item = 91"), count(db, "came")), (0, 0, 0));
    }
}

/// Words of a note are on their way when it turns out that something else of it is different too. The answer is only about the words.
#[test]
fn an_answer_settles_only_what_it_was_about() {
    use sandstone::store::Store;
    let Alone { mut store, mut state, who, other } = alone();
    let (db, _) = store.sync().unwrap();
    state.keep(db, &[other.folder(77, "Plans", (20, 0), (1, 0))]).unwrap();
    let all = state.merge(db, 100, &[]).unwrap();
    state.took(db, &all).unwrap();
    db.execute("UPDATE folders SET name = 'Mine' WHERE id = 77", []).unwrap();
    let turn = |db: &rusqlite::Connection| db.query_row("SELECT n FROM changed WHERE item = 77", [], |r| r.get::<_, i64>(0)).ok();
    let out = state.pack(db, &who, 10, true, true).unwrap();
    let sent = turn(db).unwrap();
    assert_eq!(out.len(), 1);
    // Before the answer comes, the server says again how it has it, and that isn't how it is here.
    state.keep(db, &[other.folder(77, "Plans", (20, 0), (2, 0))]).unwrap();
    let all = state.merge(db, 100, &[]).unwrap();
    state.took(db, &all).unwrap();
    state.sent(db, &out[0], 3, 0).unwrap();
    assert!(turn(db).is_some_and(|n| n > sent), "it is looked at once more");
    // When that finds nothing, it is done.
    assert!(state.pack(db, &who, 10, true, true).unwrap().is_empty() && turn(db).is_none());
}

#[test]
fn a_folder_that_came_into_a_space_as_it_was_removed_brings_it_back() {
    use sandstone::store::Store;
    use sandstone::sync::{book::Send, words::Why};
    let Alone { mut store, mut state, who, other } = alone();
    let (db, _) = store.sync().unwrap();
    let show = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection| {
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
    };
    for space in ["10", "20", "30"] {
        state.keep(db, &[sync::wire::unpack(&sync::wire::pack(&format!(r#"{{"t":"here","space":"{space}","seq":0}}"#), &[])).unwrap()]).unwrap();
    }
    state.keep(db, &[other.folder(77, "Plans", (20, 0), (1, 0)), other.folder(79, "Mine", (20, 0), (2, 0))]).unwrap();
    show(&mut state, db);
    // The space is removed here, and what was in it goes home. Plans came at that moment, so it is still in there, with Mine in it.
    db.execute("UPDATE folders SET space = NULL, parent = 77 WHERE id = 79", []).unwrap();
    db.execute("DELETE FROM spaces WHERE id = 20", []).unwrap();
    let out = state.pack(db, &who, 10, true, true).unwrap();
    let [o] = &out[..] else { panic!("the server is asked, and nothing waits for the other: {out:?}") };
    assert!(matches!(o.what, Send::DropSpace) && o.item == 20, "{out:?}");
    // It says that there is something in it.
    state.refused(db, o, &Why::Access, 0).unwrap();
    show(&mut state, db);
    let name: String = db.query_row("SELECT name FROM spaces WHERE id = 20", [], |r| r.get(0)).unwrap();
    assert_eq!(name, "S", "the space is back, with the folder");
    assert_eq!(db.query_row("SELECT space FROM folders WHERE id = 77", [], |r| r.get::<_, i64>(0)).unwrap(), 20);
}

/// A space is removed here, and what the server said just before puts it here once more. The server takes the removal and says nothing more of it.
#[test]
fn a_list_from_before_doesnt_bring_a_removed_space_back() {
    use sandstone::store::Store;
    use sandstone::sync::{book::{Came, Send}, wire};
    for back in [false, true] {
        let Alone { mut store, mut state, who, .. } = alone();
        let (db, _) = store.sync().unwrap();
        for space in ["10", "20", "30"] {
            state.keep(db, &[wire::unpack(&wire::pack(&format!(r#"{{"t":"here","space":"{space}","seq":0}}"#), &[])).unwrap()]).unwrap();
        }
        let old = sandstone::spaces::Space { id: 20, name: "S".into(), pos: 1.0, look: String::new(), within: None };
        db.execute("DELETE FROM spaces WHERE id = 20", []).unwrap();
        let out = state.pack(db, &who, 10, true, true).unwrap();
        let [o] = &out[..] else { panic!("{out:?}") };
        assert!(matches!(o.what, Send::DropSpace) && o.item == 20);
        state.took(db, &[Came::Space(old)]).unwrap();
        // Somebody presses Undo before the answer comes.
        if back { db.execute("INSERT INTO changed (item, kind, n) VALUES (20, 'space', 999) ON CONFLICT (item) DO UPDATE SET n = 999", []).unwrap(); }
        state.sent(db, o, 0, 0).unwrap();
        // The connection goes and comes, and the server lists the spaces without it.
        state.cut();
        let without = SHARED.split_once(r#",{"id":"30""#).map(|(_, x)| format!(r#",{{"id":"30"{x}"#)).unwrap();
        let mut me = wire::Me::read(&rune_json::parse_owned(&ana(&without)).unwrap());
        state.met(db, &mut me, &ana(&without)).unwrap();
        state.caught_up();
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
        assert_eq!(db.query_row("SELECT count(*) FROM spaces WHERE id = 20", [], |r| r.get::<_, i64>(0)).unwrap(), i64::from(back), "brought back: {back}");
        // What Undo did is still to be sent, and nothing stands in its way.
        assert_eq!(db.query_row("SELECT count(*) FROM changed WHERE item = 20", [], |r| r.get::<_, i64>(0)).unwrap(), i64::from(back));
        assert!(!state.has_news(db).unwrap());
    }
}

/// This device has to hear a space from the start, because it got other keys or something was missing. What still comes on the connection from
/// before doesn't make it go on from there, or whatever came in between would never be heard again.
#[test]
fn from_the_start_is_from_the_start() {
    use sandstone::store::Store;
    use sandstone::sync::{book, wire};
    let Alone { mut store, mut state, other, .. } = alone();
    let (db, _) = store.sync().unwrap();
    let hear = |words: &str| wire::unpack(&wire::pack(words, &[])).unwrap();
    let far = |state: &mut book::State, db: &rusqlite::Connection| state.reached(db).unwrap().into_iter().find(|x| x.0 == 20).map(|x| x.1);
    state.keep(db, &[other.folder(77, "Plans", (20, 0), (2, 0)), hear(r#"{"t":"here","space":"20","seq":3,"as":"m"}"#)]).unwrap();
    assert_eq!(far(&mut state, db), Some(3));
    for late in [hear(r#"{"t":"up","space":"20","item":"99","kind":"note","seq":6}"#), hear(r#"{"t":"here","space":"20","seq":6,"as":"m"}"#), hear(r#"{"t":"away","item":"77","space":"20","seq":6}"#)] {
        book::hear_all(db).unwrap();
        state.keep(db, &[late]).unwrap();
        state.cut();
        assert_eq!(far(&mut state, db), Some(0));
        // With the next connection it goes on as always.
        state.keep(db, &[hear(r#"{"t":"here","space":"20","seq":6,"as":"m"}"#)]).unwrap();
        assert_eq!(far(&mut state, db), Some(6));
    }
}

/// The same with the answers the other way around: the list without the space is here before the server says that it took the removal. Undo was
/// pressed before both, or after the list came and before it was put in its place. And without Undo it goes, like one that somebody else removed.
#[test]
fn undo_holds_when_the_list_is_faster_than_the_answer() {
    use sandstone::store::Store;
    use sandstone::sync::{book::{Came, Send}, wire};
    for (undo, lost) in [("before", false), ("before", true), ("after", false), ("after", true), ("never", false), ("never", true)] {
        let Alone { mut store, mut state, who, .. } = alone();
        let (db, _) = store.sync().unwrap();
        for space in ["10", "20", "30"] {
            state.keep(db, &[wire::unpack(&wire::pack(&format!(r#"{{"t":"here","space":"{space}","seq":0}}"#), &[])).unwrap()]).unwrap();
        }
        let old = sandstone::spaces::Space { id: 20, name: "S".into(), pos: 1.0, look: String::new(), within: None };
        let back = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection| {
            state.took(db, &[Came::Space(old.clone())]).unwrap();
            db.execute("INSERT INTO changed (item, kind, n) VALUES (20, 'space', 999) ON CONFLICT (item) DO UPDATE SET n = 999", []).unwrap();
        };
        db.execute("DELETE FROM spaces WHERE id = 20", []).unwrap();
        let out = state.pack(db, &who, 10, true, true).unwrap();
        let [o] = &out[..] else { panic!("{out:?}") };
        assert!(matches!(o.what, Send::DropSpace) && o.item == 20);
        if undo == "before" { back(&mut state, db) }
        // With the connection gone the answer never comes.
        if lost { state.cut() }
        let without = SHARED.split_once(r#",{"id":"30""#).map(|(_, x)| format!(r#",{{"id":"30"{x}"#)).unwrap();
        let mut me = wire::Me::read(&rune_json::parse_owned(&ana(&without)).unwrap());
        state.met(db, &mut me, &ana(&without)).unwrap();
        state.caught_up();
        if undo == "after" { back(&mut state, db) }
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
        if !lost { state.sent(db, o, 0, 0).unwrap(); }
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
        let there = undo != "never";
        assert_eq!(db.query_row("SELECT count(*) FROM spaces WHERE id = 20", [], |r| r.get::<_, i64>(0)).unwrap(), i64::from(there), "Undo {undo}, answer lost: {lost}");
        // It is still to be made on the server, as one that isn't there. What went for good isn't asked for once more.
        assert!(state.pack(db, &who, 10, true, true).unwrap().is_empty());
        let left = |sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(left("SELECT count(*) FROM changed WHERE item = 20"), i64::from(there), "Undo {undo}, answer lost: {lost}");
        assert_eq!(left("SELECT count(*) FROM known WHERE item = 20"), 0, "Undo {undo}, answer lost: {lost}");
        assert!(!state.has_news(db).unwrap());
    }
}

/// The server says that a folder is in another space now, and before it gets to that space, the space is gone with all that was in it.
#[test]
fn what_went_elsewhere_and_is_gone_there_too_is_gone_here() {
    use sandstone::store::Store;
    use sandstone::sync::wire;
    let hear = |words: &str| wire::unpack(&wire::pack(words, &[])).unwrap();
    let away = hear(r#"{"t":"away","item":"77","space":"20","seq":5}"#);
    let here = |space: i64, seq: i64| hear(&format!(r#"{{"t":"here","space":"{space}","seq":{seq},"as":"m"}}"#));
    for case in ["gone there", "it is there", "it came back"] {
        let Alone { mut store, mut state, other, .. } = alone();
        let (db, _) = store.sync().unwrap();
        let reached = |db: &rusqlite::Connection| db.query_row("SELECT seq FROM reached WHERE space = 20", [], |r| r.get::<_, i64>(0)).unwrap();
        let place = |db: &rusqlite::Connection| db.query_row("SELECT space FROM folders WHERE id = 77", [], |r| r.get::<_, i64>(0)).ok();
        let merge = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection| { let all = state.merge(db, 100, &[]).unwrap(); state.took(db, &all).unwrap() };
        state.keep(db, &[other.folder(77, "Plans", (20, 0), (2, 0)), here(20, 2)]).unwrap();
        state.caught_up();
        merge(&mut state, db);
        assert_eq!((place(db), reached(db)), (Some(20), 2));
        state.cut();
        // It comes back. There is more to hear in the space after that.
        state.keep(db, &[away.clone(), other.folder(78, "Later", (20, 0), (8, 0)), here(20, 9)]).unwrap();
        merge(&mut state, db);
        assert_eq!((place(db), reached(db)), (Some(20), 4), "it isn't known yet, so nothing goes, and the space isn't counted as heard");
        match case {
            // The other space goes, so the line ends before anything was said of it. Then the server knows better.
            "gone there" => {
                state.cut();
                assert_eq!(reached(db), 4);
                state.keep(db, &[hear(r#"{"t":"left","item":"77","space":"20","seq":5}"#), other.folder(78, "Later", (20, 0), (8, 0)), here(20, 9)]).unwrap();
            }
            "it is there" => drop(state.keep(db, &[other.folder(77, "Plans", (30, 0), (4, 1))]).unwrap()),
            _ => drop(state.keep(db, &[other.folder(77, "Plans", (20, 0), (10, 2)), here(20, 10)]).unwrap()),
        }
        state.keep(db, &[here(30, 6)]).unwrap();
        assert!(state.caught_up());
        state.settle(db).unwrap();
        merge(&mut state, db);
        let (is, far) = match case { "gone there" => (None, 9), "it is there" => (Some(30), 9), _ => (Some(20), 10) };
        assert_eq!((place(db), reached(db)), (is, far), "{case}");
        assert_eq!(db.query_row("SELECT count(*) FROM folders WHERE id = 78", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    }
}

#[test]
fn what_is_in_a_folder_that_gets_another_number_stays_in_it() {
    use sandstone::store::Store;
    let Alone { mut store, mut state, who, other } = alone();
    let (db, _) = store.sync().unwrap();
    state.keep(db, &[other.folder(79, "Inside", (20, 0), (1, 0))]).unwrap();
    let all = state.merge(db, 100, &[]).unwrap();
    state.took(db, &all).unwrap();
    // Somebody else took folder 77 to where this person can't see it, and here it was changed meanwhile. So it becomes one of its own.
    // What is in it gets another name in the same moment.
    db.execute("INSERT INTO folders (id, name, pos, space) VALUES (77, 'Mine', 1.0, 20)", []).unwrap();
    db.execute("UPDATE folders SET parent = 77 WHERE id = 79", []).unwrap();
    let all = state.pack(db, &who, 10, true, true).unwrap();
    let it = all.iter().find(|o| o.item == 77).expect("the folder is sent");
    state.refused(db, it, &sandstone::sync::words::Why::Gone, 0).unwrap();
    for o in all.iter().filter(|o| o.item != 77) { state.refused(db, o, &sandstone::sync::words::Why::Slow, 0).unwrap(); }
    state.keep(db, &[other.folder(79, "Renamed", (20, 0), (2, 0))]).unwrap();
    let all = state.merge(db, 100, &[]).unwrap();
    state.took(db, &all).unwrap();
    let new: i64 = db.query_row("SELECT id FROM folders WHERE name = 'Mine'", [], |r| r.get(0)).unwrap();
    assert_ne!(new, 77);
    let inside: (String, i64) = db.query_row("SELECT name, parent FROM folders WHERE id = 79", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(inside, ("Renamed".into(), new));
}

/// Somebody makes a note, and their connection goes before its words are sent. The others know of it and wait. That is nothing to repair, and when the
/// words come they are there. A device that asks for all of it again doesn't do so with every connection.
#[test]
fn a_note_whose_words_come_later_is_waited_for() {
    use sandstone::store::Store;
    use sandstone::sync::{keys::Ring, wire};
    let Alone { mut store, mut state, who, other } = alone();
    let (db, _) = store.sync().unwrap();
    let around = sync::keys::ring(&other.0, 20).unwrap().unwrap();
    let hear = |s: &str| wire::unpack(&wire::pack(s, &[])).unwrap();
    let from = |db: &rusqlite::Connection| db.query_row("SELECT seq FROM reached WHERE space = 20", [], |r| r.get::<_, i64>(0)).unwrap();
    let knows = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection, item: i64, seq: i64| {
        // As when all of the space had been heard again.
        db.execute("UPDATE reached SET seq = ?1 WHERE space = 20", [seq]).unwrap();
        // The sum is right, so nothing else is amiss.
        let sum = |n: i64, all: i64| format!(r#"{{"t":"here","space":"20","seq":{seq},"sum":"{n}.{all}"}}"#);
        state.keep(db, &[said_of("note", item, (&around, &Ring::new()), (20, 0), (seq, 0))]).unwrap();
        for _ in 0..3 { let all = state.merge(db, 100, &[]).unwrap(); state.took(db, &all).unwrap(); }
        let known: Vec<i64> = db.prepare("SELECT item FROM known WHERE space = 20 AND kind = 'note'").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        state.keep(db, &[hear(&sum(known.len() as i64, known.iter().fold(0, |x, i| x ^ i)))]).unwrap();
        state.caught_up();
        assert!(!state.amiss(db, 1_000_000).unwrap(), "nothing is told again at once");
        state.pack(db, &who, 10, true, true).unwrap();
    };
    knows(&mut state, db, 5, 1);
    assert!(state.has_empty() && from(db) != -1);
    // A while later it still isn't here.
    assert!(state.hears_empty(db, 1_000_010).unwrap());
    assert_eq!((from(db), state.has_empty()), (-1, false));
    // The same with the next connection on that day, and on the next day.
    knows(&mut state, db, 6, 2);
    assert!(!state.hears_empty(db, 1_000_900).unwrap() && from(db) != -1);
    knows(&mut state, db, 7, 3);
    // In the meantime they came, or somebody removed them here.
    db.execute_batch("UPDATE sync SET live = 0; INSERT INTO notes (id, title, preview, created, edited) VALUES (5, 'a', '', 1, 1), (6, 'b', '', 1, 1), (7, 'c', '', 1, 1); UPDATE sync SET live = 1").unwrap();
    assert!(!state.hears_empty(db, 1_100_000).unwrap() && from(db) != -1);
}

/// A device knows that a note is there and in which folder, and never got its words. The last version without keys could end like that, and so could
/// a computer that was put back to an older copy. Nothing waits then, and the list of notes just has one less.
#[test]
fn a_note_that_never_got_its_words_comes_back() {
    let Some(mut s) = Server::start("wordless") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, with((0..4).map(|i| note(&format!("Note {i}"), &["alpha", "beta"])).collect()));
    let file = s.dir.join("b.notes");
    let mut b = Device::of(&s, sandstone::app::App::at(&file));
    a.sign_in(&ana);
    b.sign_in(&s.again("ana@example.com"));
    same(&mut [&mut a, &mut b]);
    let (lost, mine) = (named(&b, "Note 3") as i64, named(&b, "Note 2"));
    drop(b);
    {
        let db = rusqlite::Connection::open(&file).unwrap();
        db.execute_batch(&format!("UPDATE sync SET live = 0; DELETE FROM notes WHERE id = {lost}; DELETE FROM docs WHERE item = {lost}; UPDATE sync SET live = 1")).unwrap();
    }
    // Removing one here while there is no connection is something else, and stays like that.
    s.down();
    let mut b = Device::of(&s, sandstone::app::App::at(&file));
    b.p.rt.update(move |s, tx| s.trash(mine, tx));
    b.p.rt.update(move |s, tx| s.delete_for_good(Some(mine), tx));
    b.p.wait(1.0);
    assert_eq!(b.app().notes.len(), 2);
    s.back();
    until(&mut [&mut a, &mut b], "it is there again, and the other one is gone", |d| d.iter().all(|d| d.done() && d.app().notes.len() == 3) && d[0].all() == d[1].all());
    assert!(b.all().concat().contains("Note 3") && !a.all().concat().contains("Note 2"));
    s.down();
}

/// Whatever went wrong, a device finds out by itself and is as the others again. Nothing may be needed for that but a connection.
#[test]
fn a_device_that_missed_something_finds_out() {
    let Some(mut s) = Server::start("amiss") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, with((0..6).map(|i| note(&format!("Note {i}"), &["alpha", "beta"])).collect()));
    let file = s.dir.join("b.notes");
    let mut b = Device::of(&s, sandstone::app::App::at(&file));
    a.sign_in(&ana);
    b.sign_in(&s.again("ana@example.com"));
    let (folder, ghost) = (a.p.rt.state.add_folder("Plans", None), a.p.rt.state.add_folder("Ghost", None) as i64);
    a.p.rt.update(move |s, tx| s.move_note(s.notes.iter().find(|h| h.title == "Note 1").unwrap().id, Some(folder), tx));
    same(&mut [&mut a, &mut b]);
    a.p.rt.update(move |s, tx| { s.remove_folder(ghost as u64, tx); s.forget_going() });
    same(&mut [&mut a, &mut b]);
    let (lost, up) = (named(&b, "Note 3") as i64, named(&b, "Note 1") as i64);
    let healed = || rusqlite::Connection::open(&file).unwrap().query_row("SELECT count(*) FROM settings WHERE key LIKE 'healed%'", [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(healed(), 0, "nothing was wrong");
    // On this device one note is missing, one is in another place than anywhere else, and a folder that was deleted long ago is still there.
    drop(b);
    {
        let db = rusqlite::Connection::open(&file).unwrap();
        db.execute_batch(&format!("UPDATE sync SET live = 0; DELETE FROM notes WHERE id = {lost}; DELETE FROM known WHERE item = {lost}; DELETE FROM docs WHERE item = {lost};
            UPDATE notes SET folder = NULL WHERE id = {up}; UPDATE known SET parent = 0 WHERE item = {up};
            INSERT INTO folders (id, name, pos) VALUES ({ghost}, 'Ghost', 9.0);
            INSERT INTO known (item, kind, space, parent, data, seq, moves, lock) SELECT {ghost}, 'folder', personal, 0, '{{}}', 1, 0, '' FROM sync; UPDATE sync SET live = 1")).unwrap();
    }
    // And the server lost a note that both have. That one must never go because of it.
    let kept = named(&a, "Note 5");
    s.sql(&format!("DELETE FROM items WHERE id = {kept}"));
    let mut b = Device::of(&s, sandstone::app::App::at(&file));
    assert!(b.app().folders.iter().any(|f| f.name == "Ghost") && b.app().notes.len() == 5);
    until(&mut [&mut a, &mut b], "it is as the other one", |d| d[0].all() == d[1].all());
    assert_eq!(healed(), 1);
    assert_eq!((named(&b, "Note 5"), b.app().notes.len()), (kept, 6));
    until(&mut [&mut a, &mut b], "the server has it again", |_| s.sql(&format!("SELECT count(*) FROM items WHERE id = {kept}")).contains('1'));
    assert!(b.app().sync.trouble.is_none());
    s.down();
}

#[test]
fn a_space_that_went_while_its_menu_was_open() {
    let mut p = Page::new(with(vec![note("Draft", &["first"])]));
    p.wait(0.2);
    let s = &mut p.rt.state;
    let (studio, note) = (s.add_space("Studio"), s.notes[0].id);
    let folder = s.add_folder_to("Plans", None, None);
    // Somebody removes it while the menu with its name is open, and then that is chosen.
    let _ = s.saver.hand().with(move |x| x.drop_space(studio));
    s.spaces.retain(|x| x.id != studio);
    p.rt.update(move |s, tx| s.move_note_to(note, Some(studio), None, tx));
    assert!(p.rt.state.toast.as_ref().is_some_and(|t| t.words == "That space isn\u{2019}t there any more"));
    p.rt.update(move |s, tx| s.move_folder_to(folder, Some(studio), None, None, tx));
    // An agent was allowed to do the same before it went.
    p.rt.state.place(note, |h| h.space = Some(studio));
    let s = &p.rt.state;
    assert!(s.notes[0].space.is_none() && s.folder(folder).unwrap().space.is_none());
    let kept = s.saver.hand().with(|x| x.list()).unwrap();
    assert!(kept.iter().all(|h| h.space.is_none()));
}

/// Somebody signs in on a device with notes from before. The server says that a private one of them is in a shared space, in words that were
/// never sealed. Nothing that was written here goes there.
#[test]
fn a_note_from_before_goes_nowhere_without_a_key() {
    use sandstone::store::Store;
    let Alone { store, mut state, who, .. } = alone();
    let mut store = filled(store, vec![note("Diary", &["tiger"])]);
    let (db, _) = store.sync().unwrap();
    let say = |v: rune_json::Value, body: &[u8]| sync::wire::unpack(&sync::wire::pack(&rune_json::to_string(&v).unwrap(), body)).unwrap();
    let here = |s: &str, n: i64| say(json!({ "t": "here", "space": s, "seq": n }), &[]);
    state.keep(db, &[here("10", 0), here("20", 0), here("30", 0)]).unwrap();
    db.execute("UPDATE notes SET space = 30", []).unwrap();
    for n in 1..6 { for o in state.pack(db, &who, 10, true, true).unwrap() { state.sent(db, &o, n, 0).unwrap(); } }
    let id: i64 = db.query_row("SELECT id FROM notes", [], |r| r.get(0)).unwrap();
    // How it was then, readable. After that something else was written in it.
    let words: Vec<u8> = db.query_row("SELECT data FROM docs WHERE item = ?1", [id], |r| r.get(0)).unwrap();
    db.execute("UPDATE blocks SET text = 'zebra' WHERE text = 'tiger'", []).unwrap();
    db.execute("UPDATE notes SET space = NULL, edited = edited + 1000", []).unwrap();

    state.sign_in(db, &ana(SHARED), "secret").unwrap();
    for id in [10, 20, 30] { sync::keys::put_ring(db, id, &sync::keys::Ring::new(), &[]).unwrap(); }
    state.met(db, &mut who.clone(), &ana(SHARED)).unwrap();
    let head = json!({ "t": "item", "kind": "note", "item": id.to_string(), "space": "20", "parent": "0", "seq": 1, "moves": 0, "data": { "title": "\"Diary\"" } });
    let up = json!({ "t": "up", "kind": "note", "item": id.to_string(), "space": "20", "parent": "0", "seq": 2, "moves": 0 });
    state.keep(db, &[say(head, &[]), say(up, &words), here("10", 0), here("20", 2), here("30", 0)]).unwrap();
    for _ in 0..2 {
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
    }
    let has = |db: &rusqlite::Connection, w: &str| db.query_row("SELECT count(*) FROM blocks b JOIN notes n ON n.id = b.note WHERE n.space = 20 AND b.text = ?1", [w], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!((has(db, "tiger"), has(db, "zebra")), (1, 0), "what was only here is in the shared space");
}

/// What is private here has no key yet: it is from before there were keys, somebody began again, or they signed out and drew on. Our server
/// says that it is in a shared space, with a key that somebody there made. All that was written here stays private, and nothing of it is lost.
#[test]
fn what_has_no_key_yet_goes_to_nobody() {
    use sandstone::store::Store;
    use sandstone::sync::keys::{Ring, ring};
    for how in ["before", "began", "signed out"] {
        for kind in ["note", "canvas", "folder"] {
            let Alone { store, mut state, who, .. } = alone();
            let mut store = filled(store, vec![note("Diary", &["tiger"])]);
            let (db, _) = store.sync().unwrap();
            let say = |v: rune_json::Value| sync::wire::unpack(&sync::wire::pack(&rune_json::to_string(&v).unwrap(), &[])).unwrap();
            let here = |s: &str| say(json!({ "t": "here", "space": s, "seq": 0 }));
            state.keep(db, &[here("10"), here("20"), here("30")]).unwrap();
            db.execute_batch("INSERT INTO folders (id, name, pos, space) VALUES (77, 'Secrets', 1.0, 30); INSERT INTO canvases (id, name, space, pos) VALUES (78, 'Map', 30, 1.0);
                INSERT INTO things (canvas, id, pos, data) VALUES (78, 5, 1.0, '{\"text\":\"\\\"tiger\\\"\"}'); UPDATE notes SET space = 30, folder = 77").unwrap();
            for n in 1..8 { for o in state.pack(db, &who, 10, true, true).unwrap() { state.sent(db, &o, n, 0).unwrap(); } }
            assert_eq!(state.left(db).unwrap(), 0, "{how} {kind}");
            let of_note: i64 = db.query_row("SELECT id FROM notes", [], |r| r.get(0)).unwrap();
            let id = match kind { "note" => of_note, "canvas" => 78, _ => 77 };
            let write = |db: &rusqlite::Connection| db.execute_batch("UPDATE blocks SET text = 'zebra' WHERE text = 'tiger'; UPDATE notes SET edited = edited + 1000; INSERT INTO things (canvas, id, pos, data) VALUES (78, 6, 2.0, '{\"text\":\"\\\"zebra\\\"\"}')").unwrap();
            match how {
                "before" => { db.execute_batch("DELETE FROM rings WHERE item NOT IN (10, 20, 30); UPDATE known SET lock = '' WHERE kind <> 'space'").unwrap(); write(db) }
                "began" => { write(db); sync::book::emptied(db, 1, 30, true).unwrap(); sync::keys::put_ring(db, 30, &Ring::new(), &[]).unwrap() }
                _ => {
                    write(db);
                    state.sign_in(db, &ana(SHARED), "secret").unwrap();
                    for id in [10, 20, 30] { sync::keys::put_ring(db, id, &Ring::new(), &[]).unwrap(); }
                    state.met(db, &mut who.clone(), &ana(SHARED)).unwrap();
                }
            }
            let around = ring(db, 20).unwrap().unwrap();
            state.keep(db, &[said_of(kind, id, (&around, &Ring::new()), (20, 0), (1, 1))]).unwrap();
            state.caught_up();
            for _ in 0..4 {
                let all = state.merge(db, 100, &[]).unwrap();
                state.took(db, &all).unwrap();
            }
            let count = |db: &rusqlite::Connection, q: &str| db.query_row(q, [], |r| r.get::<_, i64>(0)).unwrap();
            let words = |db: &rusqlite::Connection, w: &str| count(db, &format!("SELECT count(*) FROM notes n JOIN blocks b ON b.note = n.id WHERE n.space {w} AND b.text = 'zebra'"));
            let drawn = |db: &rusqlite::Connection, w: &str| count(db, &format!("SELECT count(*) FROM canvases c JOIN things t ON t.canvas = c.id WHERE c.space {w}"));
            assert_eq!((words(db, "= 20"), drawn(db, "= 20")), (0, 0), "{how} {kind}: it is in the shared space");
            // A note that changed nothing the server didn't have can come back as the server has it. This one changed.
            if kind != "note" || how != "signed out" { assert_eq!(words(db, "= 30"), 1, "{how} {kind}: words are lost"); }
            assert_eq!(drawn(db, "= 30"), 2, "{how} {kind}: what was drawn is lost");
            assert_eq!(count(db, "SELECT count(*) FROM notes n JOIN folders f ON f.id = n.folder WHERE f.space IS NOT n.space"), 0, "{how} {kind}: a private note is in a folder of others");
            if kind == "folder" { assert_eq!(count(db, "SELECT count(*) FROM notes n JOIN folders f ON f.id = n.folder WHERE f.space = 30 AND f.name = 'Secrets' AND f.id <> 77"), 1, "{how}: its folder is gone"); }
            // And nothing of it goes there later.
            for n in 10..16 {
                for o in state.pack(db, &who, 10, true, true).unwrap() {
                    state.sent(db, &o, n, 0).unwrap();
                }
            }
            assert_eq!((words(db, "= 20"), drawn(db, "= 20")), (0, 0), "{how} {kind}: it went there after all");
        }
    }
}

#[test]
fn what_was_taken_out_stays_out_when_the_words_come_later() {
    use sandstone::store::Store;
    use sandstone::sync::{keys::{Ring, ring, a_body}, book::Send};
    for apart in [false, true] {
        let Alone { store, mut state, who, .. } = alone();
        let mut store = filled(store, vec![note("Diary", &["tiger"])]);
        let (db, _) = store.sync().unwrap();
        let say = |v: rune_json::Value, b: &[u8]| sync::wire::unpack(&sync::wire::pack(&rune_json::to_string(&v).unwrap(), b)).unwrap();
        let here = |s: &str, n: i64| say(json!({ "t": "here", "space": s, "seq": n }), &[]);
        state.keep(db, &[here("10", 0), here("20", 0), here("30", 0)]).unwrap();
        db.execute("UPDATE notes SET space = 20", []).unwrap();
        for n in 1..6 { for o in state.pack(db, &who, 10, true, true).unwrap() { state.sent(db, &o, n, 0).unwrap(); } }
        let id: i64 = db.query_row("SELECT id FROM notes", [], |r| r.get(0)).unwrap();
        // "tiger" stands for what she wrote on the phone after she took it out; here is an older text.
        let words: Vec<u8> = db.query_row("SELECT data FROM docs WHERE item = ?1", [id], |r| r.get(0)).unwrap();
        db.execute("UPDATE blocks SET text = 'as it was' WHERE text = 'tiger'", []).unwrap();
        state.sign_in(db, &ana(SHARED), "secret").unwrap();
        for id in [10, 20, 30] { sync::keys::put_ring(db, id, &Ring::new(), &[]).unwrap(); }
        state.met(db, &mut who.clone(), &ana(SHARED)).unwrap();
        let (around, own) = (ring(db, 10).unwrap().unwrap(), Ring::new());
        let up = json!({ "t": "up", "kind": "note", "item": id.to_string(), "space": "10", "parent": "0", "seq": 2, "moves": 1 });
        let body = own.newest().seal(&a_body(id), &words);
        let merge = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection| for _ in 0..3 { let all = state.merge(db, 100, &[]).unwrap(); state.took(db, &all).unwrap(); };
        state.keep(db, &[said_of("note", id, (&around, &own), (10, 0), (1, 1))]).unwrap();
        if apart { merge(&mut state, db) }
        state.keep(db, &[say(up, &body), here("10", 2), here("20", 0), here("30", 0)]).unwrap();
        state.caught_up();
        merge(&mut state, db);
        let mut to = Vec::new();
        for n in 10..14 { for o in state.pack(db, &who, 10, true, true).unwrap() { if let Send::Put { now, .. } = &o.what { to.push(now.space) } state.sent(db, &o, n, 2).unwrap(); } }
        assert!(!to.contains(&20), "apart {apart}: what she wrote for herself goes to the others");
    }
}

#[test]
fn a_folder_that_waits_is_not_forgotten() {
    use sandstone::store::Store;
    use sandstone::sync::wire;
    let Alone { mut store, mut state, other, .. } = alone();
    let (db, _) = store.sync().unwrap();
    db.execute("INSERT INTO folders (id, name, pos) VALUES (8, 'Trips', 1.0)", []).unwrap();
    db.execute("INSERT INTO folders (id, name, pos, parent) VALUES (50, 'Mine', 2.0, 8)", []).unwrap();
    db.execute("INSERT OR IGNORE INTO yields (item) VALUES (8), (50)", []).unwrap();
    let merge = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection| for _ in 0..4 { let all = state.merge(db, 100, &[]).unwrap(); state.took(db, &all).unwrap(); };
    state.keep(db, &[other.folder(8, "Trips", (20, 0), (2, 0))]).unwrap();
    merge(&mut state, db);
    let mut me = wire::Me::read(&rune_json::parse_owned(&ana(SHARED)).unwrap());
    state.met(db, &mut me, &ana(SHARED)).unwrap();
    state.caught_up();
    merge(&mut state, db);
    let n: i64 = db.query_row("SELECT count(*) FROM folders WHERE id = 8 AND space = 20", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 1, "the folder that the server has in S isn't here, and never comes again");
}

/// Somebody without $5 takes a folder out of a space, and the connection breaks before the answer. Then they pay, so it is sent like any
/// other, and the server doesn't know it any more. It says so before or after it says that the folder is gone.
#[test]
fn the_answer_that_it_went_is_lost_and_then_they_pay() {
    use sandstone::store::Store;
    use sandstone::sync::{book::{Came, Send}, wire, words::Why};
    for first in [true, false] {
        let Alone { mut store, mut state, other, who: rich, .. } = alone();
        let (db, _) = store.sync().unwrap();
        let mut poor = rich.clone();
        poor.plus = false;
        for s in &mut poor.spaces { s.open = s.id != 10 }
        // As its own list says, or nothing private would go there.
        db.execute("INSERT INTO said (space, what, value, told) VALUES (10, 'o 0', '', 0)", []).unwrap();
        let here = wire::unpack(&wire::pack(r#"{"t":"here","space":"20","seq":2}"#, &[])).unwrap();
        state.keep(db, &[other.folder(8, "Trips", (20, 0), (2, 0)), here]).unwrap();
        state.caught_up();
        let merge = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection| { let all = state.merge(db, 100, &[]).unwrap(); state.took(db, &all).unwrap(); all };
        merge(&mut state, db);
        db.execute("UPDATE folders SET space = NULL WHERE id = 8", []).unwrap();
        let out = state.pack(db, &poor, 10, true, true).unwrap();
        assert!(matches!(out[..], [ref o] if matches!(o.what, Send::Gone { space: 20, .. })), "{out:?}");
        state.cut();
        state.caught_up();
        let out = state.pack(db, &rich, 10, true, true).unwrap();
        assert!(matches!(out[..], [ref o] if matches!(o.what, Send::Put { .. })), "{out:?}");
        let gone = wire::unpack(&wire::pack(r#"{"t":"item","kind":"folder","item":"8","space":"20","seq":3,"gone":true}"#, &[])).unwrap();
        if first { state.refused(db, &out[0], &Why::Gone, 0).unwrap(); }
        state.keep(db, &[gone]).unwrap();
        let all = merge(&mut state, db);
        assert!(matches!(all[..], [Came::Anew { was: 8, .. }]), "{first}: {all:?}");
        if !first { state.refused(db, &out[0], &Why::Gone, 0).unwrap(); }
        assert_eq!(db.query_row("SELECT count(*) FROM folders WHERE name = 'Trips' AND id <> 8 AND space IS NULL", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
        let out = state.pack(db, &rich, 10, true, true).unwrap();
        assert!(matches!(out[..], [ref o] if o.item != 8 && matches!(&o.what, Send::Put { now, .. } if now.space == 10)), "{out:?}");
    }
}

/// Somebody gives a space another name in the moment in which they are taken out of it. The server says that it went before it says no to the
/// name, or after that, and the window has heard of it by then or not. The space goes each time.
#[test]
fn a_space_that_goes_as_it_gets_another_name() {
    use sandstone::store::Store;
    use sandstone::sync::{book::Send, wire, words::Why};
    // The connection can break right after the list, and then the list comes twice before anything of it was looked at.
    for (before, seen, twice) in (0..8).map(|n| (n & 1 == 0, n & 2 > 0, n & 4 > 0)) {
        let Alone { mut store, mut state, other, mut who } = alone();
        let (db, _) = store.sync().unwrap();
        let secret = sandstone::lock::Key::new();
        sync::keys::keep_secret(db, &secret).unwrap();
        who.public = Some(sandstone::lock::Pair::of(&secret).public);
        state.keep(db, &[other.folder(77, "Plans", (20, 0), (1, 0))]).unwrap();
        for space in ["10", "20", "30"] {
            state.keep(db, &[wire::unpack(&wire::pack(&format!(r#"{{"t":"here","space":"{space}","seq":1}}"#), &[])).unwrap()]).unwrap();
        }
        state.caught_up();
        let merge = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection| { let all = state.merge(db, 100, &[]).unwrap(); state.took(db, &all).unwrap(); };
        merge(&mut state, db);
        db.execute("UPDATE spaces SET name = 'New' WHERE id = 20", []).unwrap();
        db.execute("UPDATE folders SET name = 'Newer' WHERE id = 77", []).unwrap();
        let out = state.pack(db, &who, 10, true, true).unwrap();
        let name = out.iter().find(|o| matches!(o.what, Send::RenameSpace { .. })).unwrap_or_else(|| panic!("{out:?}"));
        let folder = out.iter().find(|o| o.item == 77).unwrap();
        let left = ana(&format!(",{{{}", SHARED.rsplit_once(",{").unwrap().1));
        let mut me = wire::Me::read(&rune_json::parse_owned(&left).unwrap());
        if !before { state.refused(db, name, &Why::Access, 0).unwrap(); }
        if !before && seen { merge(&mut state, db); }
        state.met(db, &mut me, &left).unwrap();
        if twice { state.met(db, &mut me, &left).unwrap(); }
        if before && seen { merge(&mut state, db); }
        state.refused(db, folder, &Why::Gone, 0).unwrap();
        if before { state.refused(db, name, &Why::Access, 0).unwrap(); }
        merge(&mut state, db);
        state.retry();
        assert!(state.pack(db, &me, 10, true, true).unwrap().is_empty());
        let n = |q: &str| db.query_row(q, [], |r| r.get::<_, i64>(0)).unwrap();
        let left: Option<String> = db.query_row("SELECT group_concat(item || ' ' || kind || ' ' || n) FROM changed", [], |r| r.get(0)).unwrap();
        assert_eq!(left, None, "heard before {before}, seen {seen}, twice {twice}");
        assert_eq!((n("SELECT count(*) FROM spaces WHERE id = 20"), n("SELECT count(*) FROM folders WHERE id = 77")), (0, 0), "heard before {before}, seen {seen}, twice {twice}");
    }
}

/// A new device hears of the first things, and the connection breaks before they are in the notes. When it comes back it says that it has
/// something of that space, or the server takes it for an empty one, and doesn't tell it what was removed meanwhile.
#[test]
fn the_first_time_breaks_off_before_anything_is_in_the_notes() {
    use sandstone::store::Store;
    for how in ["arrived", "merging", "there", "no key"] {
        let Alone { mut store, mut state, other, .. } = alone();
        let (db, _) = store.sync().unwrap();
        assert!(state.reached(db).unwrap().is_empty());
        if how == "no key" { db.execute("DELETE FROM rings WHERE item = 20", []).unwrap(); }
        state.keep(db, &[other.folder(77, "Plans", (20, 0), (4, 0))]).unwrap();
        if how != "arrived" {
            let all = state.merge(db, 100, &[]).unwrap();
            if how != "merging" { state.took(db, &all).unwrap(); }
        }
        state.cut();
        let n = |t: &str| db.query_row(&format!("SELECT count(*) FROM {t} WHERE item = 77"), [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!((n("came"), n("known"), n("shut")), match how { "there" => (0, 1, 0), "no key" => (0, 0, 1), _ => (1, 0, 0) }, "{how}");
        assert_eq!(state.reached(db).unwrap(), [(20, 0, String::new())], "{how}");
    }
}

/// A computer is put back to an older copy of itself, in which a folder was just made that went since. It makes it again, with another key and
/// inside a box of the older key that the copy knew of the folder around it. The others remember the last key of it from the same place.
#[test]
fn an_older_copy_makes_a_folder_again_that_went() {
    use sandstone::store::Store;
    use sandstone::sync::{book::Send, keys::{Ring, ring}, wire};
    for how in ["went", "still here"] {
        let Alone { mut store, mut state, who, other } = alone();
        let (db, _) = store.sync().unwrap();
        let hear = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection, said: Vec<_>| {
            state.keep(db, &said).unwrap();
            let all = state.merge(db, 100, &[]).unwrap();
            state.took(db, &all).unwrap();
        };
        let say = |v: String| wire::unpack(&wire::pack(&v, &[])).unwrap();
        let shared = ring(&other.0, 20).unwrap().unwrap();
        let first = Ring::new();
        let outer = first.grown();
        let (was, again) = (Ring::new(), Ring::new());
        let here = |space: i64| say(format!(r#"{{"t":"here","space":"{space}","seq":1}}"#));
        hear(&mut state, db, vec![here(10), here(20), here(30), said_of("folder", 77, (&shared, &outer), (20, 0), (1, 0)), said_of("folder", 78, (&outer, &was), (20, 77), (2, 0))]);
        hear(&mut state, db, vec![say(r#"{"t":"item","kind":"folder","item":"78","space":"20","seq":3,"moves":0,"gone":true}"#.into())]);
        let there = |db: &rusqlite::Connection| db.query_row("SELECT space, parent FROM folders WHERE id = 78", [], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))).ok();
        assert_eq!(there(db), None, "{how}");
        assert!(ring(db, 78).unwrap().is_some_and(|r| r.newest() == was.newest()), "its last key is remembered, for words that are still on their way");
        // Undo puts it back here in the same moment.
        if how == "still here" { db.execute("INSERT INTO folders (id, name, parent, pos, space) VALUES (78, 'Mine', 77, 1.0, 20)", []).unwrap(); }
        let said = said_of("folder", 78, (&first, &again), (20, 77), (4, 1));
        hear(&mut state, db, vec![said.clone(), said]);
        assert_eq!(there(db), Some((20, 77)), "{how}");
        assert!(!sync::keys::waits(db).unwrap(), "{how}: nothing waits for a key that nobody has");
        // Now something is written in it.
        db.execute("UPDATE folders SET name = 'Next' WHERE id = 78", []).unwrap();
        let sent: Vec<_> = state.pack(db, &who, 10, true, true).unwrap().into_iter().filter(|o| o.item == 78).collect();
        let Some(Send::Put { head, .. }) = sent.first().map(|o| &o.what) else { panic!("{how}: {sent:?}") };
        let key = rune_base64::STANDARD.decode(head.get("data").and_then(|d| d.get("key")).unwrap_or_else(|| panic!("{how}: {sent:?}")).as_str().unwrap().trim_start_matches('~')).unwrap();
        let all = outer.newest().open("item 78 key", &key).expect("in a box of the newest key around it");
        let has = |r: &Ring| all.windows(32).any(|w| w == &r.bytes()[..32]);
        assert!(sent.len() == 1 && all[..32] != again.bytes()[..32] && all[..32] != was.bytes()[..32], "{how}: it gets a key that nobody had");
        assert_eq!((has(&again), has(&was)), (true, false), "{how}");
        // What somebody wrote with the last key it had, while they were away, can still be read.
        assert!(ring(db, 78).unwrap().unwrap().open("body 78", &was.newest().seal("body 78", b"x")).is_some(), "{how}");
        // The server has it, and nothing is left to say.
        state.sent(db, &sent[0], 5, 1).unwrap();
        assert!(state.pack(db, &who, 10, true, true).unwrap().iter().all(|o| o.item != 78), "{how}");
    }
}

/// A computer that was put back to an older copy of itself hears again all that happened, and from two spaces at once. So it can hear where a
/// folder is first, with its newest keys, and after that where it was before, with fewer. What was written since has to open all the same.
#[test]
fn older_news_of_a_place_brings_no_older_keys() {
    use sandstone::store::Store;
    use sandstone::sync::{keys::{Ring, ring}, wire};
    for how in ["at once", "one after the other"] {
        let Alone { mut store, mut state, other, .. } = alone();
        let (db, _) = store.sync().unwrap();
        let (home, shared) = (ring(&other.0, 10).unwrap().unwrap(), ring(&other.0, 20).unwrap().unwrap());
        let first = Ring::new();
        let last = first.grown();
        let hear = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection, said: Vec<_>| {
            state.keep(db, &said).unwrap();
            let all = state.merge(db, 100, &[]).unwrap();
            state.took(db, &all).unwrap();
        };
        let (now, before) = (said_of("folder", 77, (&home, &last), (10, 0), (9, 3)), said_of("folder", 77, (&shared, &first), (20, 0), (4, 2)));
        if how == "at once" { hear(&mut state, db, vec![now, before]) } else { hear(&mut state, db, vec![now]); hear(&mut state, db, vec![before]) }
        // Something in it, which only opens with the newest.
        let say = |v: String| wire::unpack(&wire::pack(&v, &[])).unwrap();
        hear(&mut state, db, vec![said_of("folder", 78, (&last, &Ring::new()), (10, 77), (10, 0)), say(r#"{"t":"here","space":"10","seq":10}"#.into())]);
        assert!(!sync::keys::waits(db).unwrap(), "{how}: nothing waits");
        assert_eq!(db.query_row("SELECT space, parent FROM folders WHERE id = 78", [], |r| Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, Option<i64>>(1)?))).unwrap(), (None, Some(77)), "{how}");
        let r = ring(db, 77).unwrap().unwrap();
        assert!(r.newest() == last.newest() && r.n() == 2, "{how}: it has its newest keys");
        assert_eq!(db.query_row("SELECT over FROM rings WHERE item = 77", [], |r| r.get::<_, Vec<u8>>(0)).map(|o| sync::keys::is_untold(&o)).unwrap(), false, "{how}: and the server knows them");
    }
}

/// A space is removed and made again while a computer is away. The server forgot the first one with all that was in it, so it says nothing of that.
#[test]
fn what_was_in_a_space_that_was_made_again() {
    use sandstone::store::Store;
    use sandstone::sync::{book::Send, wire};
    let Alone { mut store, mut state, who, other } = alone();
    let (db, _) = store.sync().unwrap();
    let say = |v: String| wire::unpack(&wire::pack(&v, &[])).unwrap();
    let here = |space: i64, seq: i64, made: i64| say(format!(r#"{{"t":"here","space":"{space}","seq":{seq},"as":"m@{made}"}}"#));
    let hear = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection, said: Vec<_>| {
        state.keep(db, &said).unwrap();
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
    };
    let folder = |id: i64, space: i64, seq: i64, moves: i64| other.folder(id, &format!("F{id}"), (space, 0), (seq, moves));
    hear(&mut state, db, vec![here(10, 0, 1), folder(71, 20, 1, 0), folder(72, 20, 2, 0), folder(73, 20, 3, 0), folder(74, 20, 4, 0), here(20, 4, 1), here(30, 0, 1)]);
    state.caught_up();
    // Away, 72 is put into the other space.
    db.execute("UPDATE folders SET space = 30 WHERE id = 72", []).unwrap();
    // Which one it is comes first of all that the server says.
    let meets = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection| {
        let me = ana(&SHARED.replace(r#""id":"20","#, r#""id":"20","made":2,"#));
        state.met(db, &mut wire::Me::read(&rune_json::parse_owned(&me).unwrap()), &me).unwrap();
    };
    // The connection is there again. 71 is gone, 73 went to 30 before the space was removed, and 74 was put into the new one.
    state.taken_over(1);
    meets(&mut state, db);
    hear(&mut state, db, vec![folder(74, 20, 1, 0), here(20, 1, 2)]);
    let all = |db: &rusqlite::Connection| db.query_row("SELECT group_concat(id || ' ' || space, ', ') FROM (SELECT id, space FROM folders ORDER BY id)", [], |r| r.get::<_, String>(0)).unwrap();
    assert_eq!(all(db), "71 20, 72 30, 73 20, 74 20", "nothing goes before everything was heard");
    hear(&mut state, db, vec![folder(73, 30, 1, 1), here(30, 1, 1), here(10, 0, 1)]);
    state.caught_up();
    hear(&mut state, db, vec![]);
    assert_eq!(all(db), "72 30, 73 30, 74 20");
    // The one that was taken elsewhere is new for the server.
    let sent = state.pack(db, &who, 10, true, true).unwrap();
    let Some(Send::Put { head, .. }) = sent.first().map(|o| &o.what) else { panic!("{sent:?}") };
    assert_eq!((sent.len(), sent[0].item, head.get("kind").and_then(|k| k.as_str()), head.get("space").and_then(|k| k.as_str())), (1, 72, Some("folder"), Some("30")));
    // And the same once more changes nothing.
    state.sent(db, &sent[0], 2, 0).unwrap();
    state.taken_over(2);
    meets(&mut state, db);
    hear(&mut state, db, vec![here(10, 0, 1), here(20, 1, 2), here(30, 2, 1)]);
    state.caught_up();
    hear(&mut state, db, vec![]);
    assert_eq!(all(db), "72 30, 73 30, 74 20");
    assert!(state.pack(db, &who, 10, true, true).unwrap().is_empty());
}

/// A folder is removed, and somebody makes it again in the same place with a key of its own. A computer that was put back to an older copy of
/// itself only knows the key from before. It takes the new one, and writes nothing with it before the folder has yet another one, because our
/// server could also say an old word of the folder once more.
#[test]
fn a_folder_that_was_made_again_in_its_place() {
    use sandstone::{store::Store, sync::{keys, wire}};
    let Alone { mut store, mut state, who, other } = alone();
    let (db, _) = store.sync().unwrap();
    let (before, after, later) = (1_798_642_277_257_000, 1_798_642_283_931_000, 1_798_642_299_000_000);
    let hear = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection, said: (wire::Say, String)| {
        state.keep(db, &[said]).unwrap();
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
    };
    let ring = |db: &rusqlite::Connection| keys::ring(db, 71).unwrap().unwrap();
    let waits = |db: &rusqlite::Connection| db.query_row("SELECT count(*) FROM shut", [], |r| r.get::<_, i64>(0)).unwrap();
    let place = other.one_more(&[20]);
    let untold = |db: &rusqlite::Connection| keys::is_untold(&db.query_row("SELECT over FROM rings WHERE item = 71", [], |r| r.get::<_, Vec<u8>>(0)).unwrap());
    hear(&mut state, db, other.folder(71, "Rowing", (20, 0), (1, before)));
    state.caught_up();
    let first = ring(db);
    // The same count of moves, so nobody made it again. This is somebody who has nothing to do with it.
    hear(&mut state, db, place.folder(71, "Not this one", (20, 0), (2, before + 1)));
    assert_eq!(waits(db), 1, "a strange key is still refused");
    hear(&mut state, db, place.folder(71, "Rowing again", (20, 0), (9, after)));
    assert_eq!(waits(db), 0, "nothing waits for a key that never comes");
    let name: String = db.query_row("SELECT name FROM folders WHERE id = 71", [], |r| r.get(0)).unwrap();
    assert_eq!(name, "Rowing again");
    let second = ring(db);
    assert!(second != first);
    // What is written in it goes out with a third key.
    assert!(untold(db), "it gets another key before anything is written in it");
    // Heard once more as it was, that still holds.
    hear(&mut state, db, place.folder(71, "Rowing again", (20, 0), (9, after)));
    assert!(untold(db), "also when it is told the same twice");
    // Our server says the first word again, as if that was the latest. Whoever could read the folder then may still have that key.
    hear(&mut state, db, other.folder(71, "Rowing", (20, 0), (12, later)));
    assert!(untold(db), "nothing is ever written with a key from before");
    db.execute("UPDATE folders SET name = 'Rowing in May' WHERE id = 71", []).unwrap();
    db.execute("INSERT OR REPLACE INTO changed (item, kind, n) VALUES (71, 'folder', 900)", []).unwrap();
    let sent = state.pack(db, &who, 10, true, true).unwrap();
    let Some(sandstone::sync::book::Send::Put { head, .. }) = sent.iter().find(|o| o.item == 71).map(|o| &o.what) else { panic!("{sent:?}") };
    let third = keys::older(71, head, |_| keys::ring(db, 20)).unwrap().expect("its new keys go with it");
    assert!(third.newest() != first.newest() && third.newest() != second.newest(), "a third key");
}

/// The same, but it was made again in another space. Here it stays where it is, because only our server says that it moved. The others get the
/// keys of both then, and can go on reading it.
#[test]
fn a_folder_that_was_made_again_elsewhere() {
    use sandstone::{store::Store, sync::{book::Send, keys, wire}};
    let Alone { mut store, mut state, who, other } = alone();
    let (db, _) = store.sync().unwrap();
    let hear = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection, said: (wire::Say, String)| {
        state.keep(db, &[said]).unwrap();
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
    };
    let place = other.one_more(&[20, 30]);
    hear(&mut state, db, other.folder(71, "Rowing", (20, 0), (1, 1_798_642_277_257_000)));
    state.caught_up();
    hear(&mut state, db, place.folder(71, "Rowing", (30, 0), (9, 1_798_642_283_931_001)));
    assert_eq!(db.query_row("SELECT space FROM folders WHERE id = 71", [], |r| r.get::<_, i64>(0)).unwrap(), 20, "nothing goes to others because our server says so");
    let sent = state.pack(db, &who, 10, true, true).unwrap();
    let Some(Send::Put { head, now, .. }) = sent.iter().find(|o| o.item == 71).map(|o| &o.what) else { panic!("{sent:?}") };
    assert_eq!(now.space, 20);
    let goes = keys::older(71, head, |_| keys::ring(db, 20)).unwrap().expect("its keys go with it");
    let has = |r: &keys::Ring| r.bytes().chunks(32).all(|k| goes.bytes().chunks(32).any(|x| x == k));
    let (first, second) = (keys::ring(&other.0, 71).unwrap().unwrap(), keys::ring(&place.0, 71).unwrap().unwrap());
    assert!(has(&first) && has(&second), "everybody finds the keys that they know");
    assert!(goes.newest() != first.newest() && goes.newest() != second.newest(), "and what is written next is for nobody who was let into the other place");
}

/// A space goes and comes back. The list on which it is again arrives while the window is still taking it away.
#[test]
fn a_space_that_comes_back_while_it_goes() {
    use sandstone::store::Store;
    use sandstone::sync::{book::Came, wire};
    let Alone { mut store, mut state, .. } = alone();
    let (db, _) = store.sync().unwrap();
    let meets = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection, list: &str| {
        let me = ana(list);
        state.met(db, &mut wire::Me::read(&rune_json::parse_owned(&me).unwrap()), &me).unwrap();
    };
    let there = |db: &rusqlite::Connection| db.query_row("SELECT count(*) FROM spaces WHERE id = 20", [], |r| r.get::<_, i64>(0)).unwrap();
    meets(&mut state, db, SHARED);
    let all = state.merge(db, 100, &[]).unwrap();
    state.took(db, &all).unwrap();
    assert_eq!(there(db), 1);
    let gone = SHARED.replace(r#""id":"20""#, r#""id":"21""#);
    meets(&mut state, db, &gone);
    state.caught_up();
    let goes = state.merge(db, 100, &[]).unwrap();
    assert!(goes.iter().any(|c| matches!(c, Came::NoSpace(20))), "{goes:?}");
    // A new key came with the list too, so whatever was looked at before that is looked at again.
    state.again();
    meets(&mut state, db, SHARED);
    state.took(db, &goes).unwrap();
    let all = state.merge(db, 100, &[]).unwrap();
    state.took(db, &all).unwrap();
    assert_eq!(there(db), 1, "it is on the list, so it is here");
    assert!(all.iter().any(|c| matches!(c, Came::Space(s) if s.id == 20)), "and the window shows it: {all:?}");
}

/// The server says yes to whoever makes a space that is there already, and keeps the key of whoever was first. What the second one sealed with a
/// key of its own could be opened by nobody.
#[test]
fn a_space_that_another_device_made_already_is_not_made_twice() {
    use sandstone::store::Store;
    let Alone { mut store, mut state, mut who, .. } = alone();
    let (db, _) = store.sync().unwrap();
    let secret = sandstone::lock::Key::new();
    sync::keys::keep_secret(db, &secret).unwrap();
    who.public = Some(sandstone::lock::Pair::of(&secret).public);
    // From a copy of this computer in which it was never sent.
    db.execute("INSERT INTO spaces (id, name, pos, look) VALUES (40, 'Rowing', 9.0, '')", []).unwrap();
    let makes = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection, who: &sync::wire::Me| state.pack(db, who, 10, true, true).unwrap().iter().any(|o| o.item == 40);
    assert!(makes(&mut state, db, &who), "nobody has it");
    db.execute("DELETE FROM rings WHERE item = 40", []).unwrap();
    let mut there = who.space(20).unwrap().clone();
    (there.id, there.ring) = (40, Some(sync::wire::Keys { n: 1, has: 1, ..Default::default() }));
    who.spaces.push(there);
    state.cut();
    assert!(!makes(&mut state, db, &who), "another one has made it");
    // While it still hears what is in there, that space isn't among those it sends to. It is on the server all the same.
    let mut said = rune_json::parse_owned(&ana(SHARED)).unwrap();
    said.get_mut("spaces").unwrap().as_array_mut().unwrap().push(json!({ "id": "40", "role": "owner", "ring": { "n": 1, "has": 1 } }));
    db.execute("UPDATE sync SET me = ?1", [rune_json::to_string(&said).unwrap()]).unwrap();
    who.spaces.retain(|s| s.id != 40);
    state.cut();
    assert!(!makes(&mut state, db, &who), "nor while that one is on its way");
    assert!(sync::keys::ring(db, 40).unwrap().is_none(), "and this one makes no key for it");
}

/// The space was made again with another key while this device was away. The server alone can't say that, or it could give out a key from before
/// to everybody. The list of this person says it, and whoever made the space sees to that.
#[test]
fn another_key_counts_only_when_the_own_list_names_it() {
    use rune_base64::STANDARD;
    use sandstone::{lock::{Key, Pair}, store::Store, sync::{keys::{self, Ring, ring}, wire}};
    let mark = |r: &Ring| STANDARD.encode(&Key::from(&r.newest().of("mark").bytes()[..]).unwrap().bytes()[..8]);
    for how in ["the list names it", "the list names the old one", "this device made the old one", "this device made it", "another list came"] {
        let Alone { mut store, mut state, other, .. } = alone();
        let (db, _) = store.sync().unwrap();
        let secret = Key::new();
        keys::keep_secret(db, &secret).unwrap();
        let p = Pair::of(&secret);
        let own = ring(&other.0, 10).unwrap().unwrap();
        let (old, new) = (ring(&other.0, 20).unwrap().unwrap(), Ring::new());
        // Something is known in there, so this isn't just a copy of this computer that was faster.
        state.keep(db, &[other.folder(77, "Plans", (20, 0), (1, 0))]).unwrap();
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
        let says = |db: &rusqlite::Connection, what: &str, value: &str, n: i64| { db.execute("INSERT INTO said (space, what, value, told, n) VALUES (10, ?1, ?2, 1, ?3) ON CONFLICT (space, what) DO UPDATE SET value = ?2, told = 1, n = ?3", rusqlite::params![what, value, n]).unwrap(); };
        says(db, "o 0", "", 1);
        let ours = how == "this device made it" || how == "another list came";
        if ours { db.execute("UPDATE rings SET ring = ?1 WHERE item = 20", [new.bytes()]).unwrap(); }
        if ours || how == "this device made the old one" { keys::counts_now(db, 20).unwrap(); }
        match how {
            "the list names it" => says(db, "y 20", &mark(&new), 3),
            "the list names the old one" | "another list came" => says(db, "y 20", &mark(&old), 7),
            _ => {}
        }
        let has = |id: i64, r: &Ring| json!({ "n": 1, "has": 1, "by": "1", "giver": STANDARD.encode(&p.public.0), "box": STANDARD.encode(&p.wrap(&p.public, &format!("space {id} 1"), r.newest()).unwrap()) });
        let mut me = rune_json::parse_owned(&ana(SHARED)).unwrap();
        me.as_object_mut().unwrap().extend([("public".to_owned(), json!(STANDARD.encode(&p.public.0)))]);
        for s in me.get_mut("spaces").unwrap().as_array_mut().unwrap() {
            match wire::id(s, "id") {
                10 => drop(s.as_object_mut().unwrap().extend([("ring".to_owned(), has(10, &own))])),
                20 => drop(s.as_object_mut().unwrap().extend([("ring".to_owned(), has(20, &new))])),
                _ => {}
            }
        }
        let text = rune_json::to_string(&me).unwrap();
        let meets = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection| state.met(db, &mut wire::Me::read(&me), &text).unwrap();
        meets(&mut state, db);
        let now = ring(db, 20).unwrap().unwrap();
        let line = |db: &rusqlite::Connection| db.query_row("SELECT value, n FROM said WHERE space = 10 AND what = 'y 20'", [], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))).unwrap();
        if how == "the list names the old one" {
            assert!(now.newest() == old.newest(), "{how}: it isn\u{2019}t taken");
            assert_eq!(line(db), (mark(&old), 7), "{how}");
            continue;
        }
        assert!(now.newest() == new.newest(), "{how}: it is taken");
        assert_eq!(line(db).0, mark(&new), "{how}: and the list names it");
        if ours { continue }
        assert!(now.open("body 1", &old.newest().seal("body 1", b"x")).is_some(), "{how}: what was sealed with the old one still opens");
    }
}

/// Somebody was let in on an invitation, and in the same moment another person made a new key after removing somebody else. Their list says
/// nothing of the new one. The invitation is used up, so without this nobody would know them any more and somebody would have to be asked.
#[test]
fn who_was_let_in_stays_when_another_list_is_made_at_the_same_moment() {
    use rune_base64::STANDARD;
    use sandstone::{lock::{Key, Pair}, store::Store, sync::{keys::{self, Duty, ring}, wire}};
    let b64 = |b: &[u8]| STANDARD.encode(b);
    for (how, last, stays, sees) in [
        ("their list doesn\u{2019}t know", "", true, true),
        ("they were removed", "m 5\t\t1\t2\toff\n", false, false),
        ("one thing was taken from them", "l 5 20 77\t\t1\t2\toff\n", true, false),
        ("somebody else asked them", "", false, false),
    ] {
        let Alone { mut store, mut state, other, .. } = alone();
        let (db, _) = store.sync().unwrap();
        let (secret, ben, gus) = (Key::new(), Pair::of(&Key::new()), Pair::of(&Key::new()));
        keys::keep_secret(db, &secret).unwrap();
        let p = Pair::of(&secret);
        db.execute("INSERT INTO said (space, what, value, told) VALUES (10, 'o 0', '', 1)", []).unwrap();
        state.keep(db, &[other.folder(77, "Plans", (20, 0), (1, 0))]).unwrap();
        let all = state.merge(db, 100, &[]).unwrap();
        state.took(db, &all).unwrap();
        let (own, first, second) = (ring(db, 10).unwrap().unwrap(), ring(db, 20).unwrap().unwrap(), Key::new());
        let everybody = format!("m 1\t{}\t1\t1\nm 3\t{}\t1\t1\n", b64(&p.public.0), b64(&ben.public.0));
        let list = |k: &Key, more: &str| b64(&k.seal("item 20 roster", format!("{everybody}{more}").as_bytes()));
        let one = |id: i64, k: &Key| json!({ "n": 1, "has": 1, "by": "1", "giver": b64(&p.public.0), "box": b64(&p.wrap(&p.public, &format!("space {id} 1"), k).unwrap()) });
        // As the server says it: first with the key from before, and then with the next one, which Ben made.
        let me = |later: Option<&str>| {
            let r = match later {
                None => { let mut r = one(20, first.newest()); r.as_object_mut().unwrap().extend([("roster".to_owned(), json!(list(first.newest(), "")))]); r }
                Some(more) => json!({ "n": 2, "has": 2, "by": "3", "giver": b64(&ben.public.0), "box": b64(&ben.wrap(&p.public, "space 20 2", &second).unwrap()),
                    "before": [b64(&second.wrap("before 20 2", first.newest()))], "roster": list(&second, more) }),
            };
            let n = if later.is_some() { 2 } else { 1 };
            let people = json!([{ "id": "3", "email": "ben@example.com", "name": "Ben", "role": "member", "public": b64(&ben.public.0), "has": n },
                { "id": "5", "email": "gus@example.com", "name": "Gus", "role": "guest", "public": b64(&gus.public.0), "has": 0, "let": [{ "item": "77", "n": 1 }] }]);
            let mut me = rune_json::parse_owned(&ana(SHARED)).unwrap();
            me.as_object_mut().unwrap().extend([("public".to_owned(), json!(b64(&p.public.0)))]);
            for s in me.get_mut("spaces").unwrap().as_array_mut().unwrap() {
                match wire::id(s, "id") {
                    10 => drop(s.as_object_mut().unwrap().extend([("ring".to_owned(), one(10, own.newest()))])),
                    20 => drop(s.as_object_mut().unwrap().extend([("ring".to_owned(), r.clone()), ("people".to_owned(), people.clone())])),
                    _ => {}
                }
            }
            me
        };
        let meets = |state: &mut sandstone::sync::book::State, db: &mut rusqlite::Connection, me: &rune_json::Value| {
            let mut who = wire::Me::read(me);
            state.met(db, &mut who, &rune_json::to_string(me).unwrap()).unwrap();
            who
        };
        let has = |db: &rusqlite::Connection, what: &str| db.query_row("SELECT count(*) FROM said WHERE space = 20 AND what = ?1 AND NOT off", [what], |r| r.get::<_, i64>(0)).unwrap() == 1;
        meets(&mut state, db, &me(None));
        if how == "somebody else asked them" {
            db.execute("INSERT INTO said (space, what, value, told) VALUES (20, 'j gus@example.com 77', '', 1)", []).unwrap();
        } else {
            keys::invited(db, 20, "gus@example.com", 77, None).unwrap();
        }
        let who = meets(&mut state, db, &me(None));
        keys::duties(db, &who, true).unwrap();
        assert!(has(db, "g 5") && has(db, "l 5 20 77"), "{how}: they are let in");
        assert!(keys::strangers(db, &who).unwrap().is_empty(), "{how}: and nobody is asked");
        let who = meets(&mut state, db, &me(Some(last)));
        assert_eq!(ring(db, 20).unwrap().unwrap().n(), 2, "{how}: the next key is here");
        assert_eq!((has(db, "g 5"), has(db, "l 5 20 77")), (stays, sees), "{how}");
        assert_eq!(keys::strangers(db, &who).unwrap(), if stays { vec![] } else { vec![(20, 5)] }, "{how}");
        // And the others hear it.
        if stays && sees { assert!(keys::duties(db, &who, true).unwrap().contains(&Duty::Roster(20)), "{how}: the list goes out again") }
        // Taking something from somebody says so, also when it isn't on the list here that they had it.
        keys::removed(db, 20, 9, "eve@example.com", 77).unwrap();
        assert!(db.query_row("SELECT off FROM said WHERE space = 20 AND what = 'l 9 20 77'", [], |r| r.get::<_, bool>(0)).unwrap(), "{how}");
        // It isn't said again once somebody took it off here.
        if stays && sees {
            keys::removed(db, 20, 5, "gus@example.com", 0).unwrap();
            meets(&mut state, db, &me(Some(last)));
            assert!(!has(db, "g 5") && !has(db, "l 5 20 77"), "{how}: removed by now");
        }
    }
}
