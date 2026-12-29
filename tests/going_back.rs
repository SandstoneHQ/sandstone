//! The server's database is lost, and a backup from before takes its place.
mod common;
#[path = "common/server.rs"]
mod server;

use common::*;
use rune_json::json;
use sandstone::doc::{Data, Kind};
use sandstone::store::Sqlite;
use sandstone::sync;
use server::*;

fn with(store: Vec<Vec<Data>>) -> sandstone::app::App {
    sandstone::app::App::new(Box::new(filled(Sqlite::in_memory().unwrap(), store)))
}

fn note(title: &str, lines: &[&str]) -> Vec<Data> {
    std::iter::once(Data::new(Kind::Title, title)).chain(lines.iter().map(|l| text(l))).collect()
}

fn named(d: &Device, title: &str) -> u64 {
    d.app().notes.iter().find(|h| h.title == title).unwrap_or_else(|| panic!("no {title}: {:#?}", d.all())).id
}

/// Writes at the end of a line of a note.
fn write(d: &mut Device, id: u64, line: usize, words: &str) {
    d.p.rt.state.open_note(id);
    until(&mut [d], "it is open", |d| d[0].app().open.as_ref().is_some_and(|h| h.id == id));
    let b = &d.p.rt.state.doc.blocks()[line];
    let (at, end) = (b.id, b.edit.text.len());
    d.p.rt.state.doc.caret(at, end);
    d.step();
    d.p.typed(words);
}

#[test]
fn what_was_done_since_the_backup_comes_back() {
    let Some(mut s) = Server::start("back") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, with(vec![note("One", &["1"]), note("Two", &["2"]), note("Three", &["3"])]));
    let (mut b, mut c) = (Device::new(&s), Device::new(&s));
    let plans = a.p.rt.state.add_folder("Plans", None);
    a.sign_in(&ana);
    b.sign_in(&s.again("ana@example.com"));
    c.sign_in(&s.again("ana@example.com"));
    same(&mut [&mut a, &mut b, &mut c]);
    s.backup();

    // From here on the backup knows nothing.
    let (one, two, three) = (named(&a, "One"), named(&a, "Two"), named(&a, "Three"));
    write(&mut a, one, 1, " written after");
    a.p.rt.update(|s, tx| s.move_note(two, Some(plans), tx));
    let inner = b.p.rt.state.add_folder("Inner", None);
    b.p.rt.update(|s, tx| s.move_note(three, Some(inner), tx));
    let studio = b.p.rt.state.add_space("Studio");
    same(&mut [&mut a, &mut b, &mut c]);
    a.p.rt.update(|s, tx| s.move_note_to(one, Some(studio), None, tx));
    a.p.rt.update(|s, tx| s.new_note(tx));
    a.p.typed("Brand new");
    let png = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/pictures/coffee.jpg")).unwrap();
    a.p.rt.update({ let png = png.clone(); move |s, tx| sandstone::pictures::add_png(s, &png, tx) });
    same(&mut [&mut a, &mut b, &mut c]);
    let before = a.all();
    assert!(before.concat().contains("written after") && before.concat().contains("Brand new"), "{before:#?}");

    s.restore();
    same(&mut [&mut a, &mut b, &mut c]);
    assert_eq!(a.all(), before);
    // The server has all of it again, and so has somebody who never saw any of it.
    let mut d = Device::new(&s);
    d.sign_in(&s.again("ana@example.com"));
    same(&mut [&mut a, &mut b, &mut c, &mut d]);
    assert_eq!(d.all(), before);
    let file = a.app().doc.blocks().iter().find_map(|b| if let Kind::Picture(p) = b.kind { Some(p.file) } else { None }).unwrap();
    until(&mut [&mut a, &mut b, &mut c, &mut d], "the picture is there", |d| d[3].app().saver.hand().file(file).is_ok_and(|x| !x.is_empty()));

    // And it goes on as if nothing had happened.
    write(&mut d, one, 1, " and later");
    same(&mut [&mut a, &mut b, &mut c, &mut d]);
    assert!(b.all().concat().contains("written after and later"));
}

#[test]
fn a_device_that_comes_late_changes_nothing_back() {
    let Some(mut s) = Server::start("late") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, with(vec![note("One", &["1"]), note("Two", &["2"]), note("Old", &["o"])]));
    let mut b = Device::new(&s);
    a.sign_in(&ana);
    b.sign_in(&s.again("ana@example.com"));
    let (x, y) = (a.p.rt.state.add_folder("X", None), a.p.rt.state.add_folder("Y", None));
    same(&mut [&mut a, &mut b]);
    let (one, two, old) = (named(&a, "One"), named(&a, "Two"), named(&a, "Old"));
    // Removed for good before the backup.
    a.p.rt.update(|s, tx| s.trash(old, tx));
    a.p.rt.update(|s, tx| s.delete_for_good(Some(old), tx));
    a.p.wait(12.0);
    same(&mut [&mut a, &mut b]);
    s.backup();
    a.p.rt.update(|s, tx| s.move_note(one, Some(x), tx));
    let folder = a.app().folders.iter().find(|f| f.id == y).unwrap().clone();
    a.p.rt.state.put_folder(sandstone::store::Folder { name: "Y after".into(), ..folder });
    same(&mut [&mut a, &mut b]);
    // B is away while the server goes back, and A goes on.
    b.p.rt.state.sync.line = None;
    s.restore();
    same(&mut [&mut a]);
    a.p.rt.update(|s, tx| s.move_note(one, Some(y), tx));
    write(&mut a, two, 1, " more");
    same(&mut [&mut a]);
    // B wrote something meanwhile, and that counts.
    b.p.rt.update(|s, tx| s.move_note(two, Some(x), tx));
    b.p.wait(2.0);
    sync::start(&mut b.p.rt.state, std::sync::Arc::new(|| {}));
    same(&mut [&mut a, &mut b]);
    let all = a.all().concat();
    assert!(all.contains("One in -/Y after") && all.contains("Two in -/X") && all.contains("2 more") && !all.contains("Old in"), "{all}");
}

#[test]
fn spaces_of_others_after_going_back() {
    let Some(mut s) = Server::start("others") else { return };
    let (ana, bo) = (s.pays("ana@example.com"), s.pays("bo@example.com"));
    let mut a = Device::of(&s, with(vec![note("Ours", &["hello"]), note("Later", &["l"])]));
    let mut b = Device::of(&s, with(vec![note("Bo\u{2019}s own", &["private"])]));
    a.sign_in(&ana);
    b.sign_in(&bo);
    let studio = a.p.rt.state.add_space("Studio");
    let (ours, later) = (named(&a, "Ours"), named(&a, "Later"));
    a.p.rt.update(|s, tx| s.move_note_to(ours, Some(studio), None, tx));
    until(&mut [&mut a, &mut b], "both are done", |d| d.iter().all(|d| d.done()));
    let join = |a: &mut Device, b: &mut Device, space: u64| {
        a.ask("POST", &format!("/spaces/{space}/invites"), Some(&json!({ "email": "bo@example.com" }))).unwrap();
        until(&mut [a, b], "the invitation is there", |d| !d[1].app().sync.me.as_ref().unwrap().invites.is_empty());
        let i = b.app().sync.me.as_ref().unwrap().invites[0].id;
        b.ask("POST", &format!("/invites/{i}"), None).unwrap();
    };
    join(&mut a, &mut b, studio);
    until(&mut [&mut a, &mut b], "the note is there", |d| d[1].app().notes.len() == 2 && d[1].done());
    s.backup();
    // Both write, and Bo is let into one more space that the backup doesn't have.
    write(&mut b, ours, 1, " from Bo");
    let new = a.p.rt.state.add_space("New");
    a.p.rt.update(|s, tx| s.move_note_to(later, Some(new), None, tx));
    until(&mut [&mut a, &mut b], "both are done", |d| d.iter().all(|d| d.done()) && d[0].all().concat().contains("hello from Bo"));
    join(&mut a, &mut b, new);
    until(&mut [&mut a, &mut b], "that note is there too", |d| d[1].app().notes.len() == 3 && d[1].done());

    s.restore();
    until(&mut [&mut a, &mut b], "all is well", |d| d.iter().all(|d| d.done()) && d[1].app().spaces.len() == 1);
    let (x, y) = (a.all().concat(), b.all().concat());
    assert!(x.contains("Ours in Studio/-") && x.contains("hello from Bo") && x.contains("Later in New/-") && !x.contains("private"), "{x}");
    // Bo has to be let in there again, and has no copies of what is Ana's.
    assert!(y.contains("hello from Bo") && !y.contains("Later") && b.app().notes.len() == 2, "{y}");
    join(&mut a, &mut b, new);
    until(&mut [&mut a, &mut b], "Bo has it again", |d| d[1].all().concat().contains("Later in New/-") && d[1].done());
}
