//! What can go wrong when one person has several addresses, and when somebody else pays for a space: away while it changes, an address that
//! gets another owner, and things carried between what is synced and what isn't.
mod common;
#[path = "common/server.rs"]
mod server;
#[path = "common/thief.rs"]
mod thief;

use common::*;
use rune_json::json;
use sandstone::app::App;
use sandstone::doc::Kind;
use sandstone::share::{self, What};
use sandstone::store::Sqlite;
use sandstone::sync::wire::Level;
use server::*;
use thief::*;

fn has(d: &Device, title: &str) -> bool { d.app().notes.iter().any(|h| h.title == title) }

/// Everything that can go out is out. What is only on this device waits for ever, and that isn't counted.
fn out(d: &Device) -> bool { d.app().sync.now == sandstone::sync::line::Now::Here && d.app().saver.settle(std::time::Duration::from_secs(60)) }

fn pay(s: &Server, a: &Device, id: i64) {
    a.ask("POST", &format!("/spaces/{id}/pay"), Some(&json!({}))).unwrap();
    s.buy_teams();
    a.ask("POST", &format!("/spaces/{id}/pay/check"), None).unwrap();
}

fn over(s: &Server, d: &Device) {
    s.sql("UPDATE bills SET until = 1, ends = 0, subscription = ''");
    d.ask("PATCH", "/me", Some(&json!({ "name": "Ana" }))).unwrap();
}

/// Ana pays for a space with Mallory in it, who has no Plus and a note of their own.
fn company(name: &str) -> Option<(Server, Device, Device, i64)> {
    let s = Server::start(name)?;
    let (mut a, mut m) = (Device::of(&s, with(&["Private"])), Device::of(&s, with(&["Diary"])));
    a.sign_in(&s.pays("ana@example.com"));
    m.sign_in(&s.enter("mallory@example.com"));
    let id = a.p.rt.state.add_space("Studio") as i64;
    until(&mut [&mut a], "it is there", |d| d[0].done() && d[0].app().me().unwrap().space(id).is_some());
    a.invites(What::Space(id as u64), Level::Edit, "mallory@example.com");
    until(&mut [&mut m], "the invitation came", |d| !d[0].app().me().unwrap().invites.is_empty());
    let i = m.app().me().unwrap().invites[0].id;
    m.joins(i);
    pay(&s, &a, id);
    until(&mut [&mut a, &mut m], "it is paid for", |d| d.iter().all(|d| d.app().me().unwrap().space(id).is_some_and(|x| x.open && x.paid && x.people.len() == 2)));
    adds(&mut a, id, "Plan\nof the company");
    until(&mut [&mut a, &mut m], "they have it", |d| d[0].done() && has(d[1], "Plan"));
    Some((s, a, m, id))
}

fn theirs(s: &Server, email: &str) -> String {
    s.sql(&format!("SELECT count(*) FROM items i JOIN spaces s ON s.id = i.space_id JOIN users u ON u.id = s.owner_id WHERE s.personal AND u.email = '{email}'"))
}

/// They write on a train. The bill ends meanwhile. What they wrote waits, and goes out when it is paid again.
#[test]
fn it_ends_while_somebody_writes_without_a_connection() {
    let Some((s, mut a, mut m, id)) = company("train") else { return };
    // Through a door that can be shut.
    let way = Way::to(&s.url);
    let mut x = Device::at(&way.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    x.sign_in(&s.again("mallory@example.com"));
    until(&mut [&mut a, &mut m, &mut x], "the other one has it", |d| has(d[2], "Plan"));
    way.shut();
    writes(&mut x, "Plan", " okapi");
    adds(&mut x, id, "On the train\nzebra");
    over(&s, &a);
    until(&mut [&mut a, &mut m], "it is over", |d| !d[1].app().me().unwrap().space(id).unwrap().open);
    way.open();
    sandstone::sync::start(&mut x.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut x], "it is there again", |d| out(d[0]) && !d[0].app().me().unwrap().space(id).unwrap().open);
    go_on(&mut [&mut a, &mut m, &mut x], 1.0);
    assert!(!has(&a, "On the train") && has(&x, "On the train") && x.all().concat().contains("okapi") && !a.all().concat().contains("okapi"));
    // Ana goes on in the same note, and that comes to them.
    writes(&mut a, "Plan", " heron");
    until(&mut [&mut a, &mut m, &mut x], "what is new still comes", |d| d[2].all().concat().contains("heron"));
    pay(&s, &a, id);
    until(&mut [&mut a, &mut m, &mut x], "all of it is everywhere", |d| d[..2].iter().all(|d| has(d, "On the train") && d.all().concat().contains("okapi") && d.all().concat().contains("heron")));
    assert_eq!(theirs(&s, "mallory@example.com"), "0");
}

/// Somebody without Plus carries a note of their own into the space, and one of the space out of it.
#[test]
fn carried_between_what_is_paid_for_and_what_is_not() {
    let Some((s, mut a, mut m, id)) = company("carried") else { return };
    let (diary, plan) = (id_of(&m, "Diary"), id_of(&m, "Plan"));
    m.p.rt.update(move |s, tx| s.move_note_to(diary, Some(id as u64), None, tx));
    until(&mut [&mut a, &mut m], "Ana has it", |d| has(d[0], "Diary") && d[0].all().concat().contains("words of Diary"));
    assert_eq!(theirs(&s, "mallory@example.com"), "0");
    // Now one of the company goes into their own notes, as with somebody who has Plus: it is gone there, and theirs here.
    m.p.rt.update(move |s, tx| s.move_note_to(plan, None, None, tx));
    until(&mut [&mut a, &mut m], "it left the company", |d| !has(d[0], "Plan"));
    go_on(&mut [&mut a, &mut m], 1.0);
    let of = |d: &Device| d.app().notes.iter().find(|h| h.title == "Plan").map(|h| h.space);
    assert_eq!(of(&m), Some(None), "it is in their own notes");
    assert!(m.all().concat().contains("of the company"));
    assert_eq!(theirs(&s, "mallory@example.com"), "0");
    // They get Plus, and then all of theirs is synced.
    s.plus("mallory@example.com", true);
    poke(&mut m);
    until(&mut [&mut m], "theirs is there too", |d| d[0].done());
    let mut n = Device::new(&s);
    n.sign_in(&s.again("mallory@example.com"));
    until(&mut [&mut a, &mut m, &mut n], "the new one has it", |d| has(d[2], "Plan") && has(d[2], "Diary") && d[2].done());
    same(&mut [&mut m, &mut n]);
    assert!(!has(&a, "Plan"));
}

/// A whole folder with notes goes the same way.
#[test]
fn a_folder_is_carried_out_of_what_is_paid_for() {
    let Some((s, mut a, mut m, id)) = company("carriedfolder") else { return };
    let (one, two) = (m.p.rt.state.add_folder_to("Bids", None, Some(id as u64)), id_of(&m, "Plan"));
    m.p.rt.update(move |s, tx| s.move_note_to(two, Some(id as u64), Some(one), tx));
    until(&mut [&mut a, &mut m], "Ana has the folder", |d| d[0].app().folders.iter().any(|f| f.name == "Bids") && d[0].app().notes.iter().any(|h| h.title == "Plan" && h.folder.is_some()));
    m.p.rt.update(move |s, tx| s.move_folder_to(one, None, None, None, tx));
    until(&mut [&mut a, &mut m], "it left the company", |d| !has(d[0], "Plan") && !d[0].app().folders.iter().any(|f| f.name == "Bids"));
    go_on(&mut [&mut a, &mut m], 1.0);
    let f = m.app().folders.iter().find(|f| f.name == "Bids").expect("they have the folder").clone();
    assert!(f.space.is_none() && m.app().notes.iter().any(|h| h.title == "Plan" && h.folder == Some(f.id)));
    assert_eq!(theirs(&s, "mallory@example.com"), "0");
}

/// Pictures count for whoever pays, so somebody without Plus can add one.
#[test]
fn a_picture_from_somebody_who_does_not_pay() {
    let Some((_s, mut a, mut m, _)) = company("theirpicture") else { return };
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/pictures");
    let png = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()).find(|f| f.extension().is_some_and(|e| e == "jpg")).unwrap();
    let png = std::fs::read(png).unwrap();
    writes(&mut m, "Plan", " with a picture");
    m.p.rt.update({ let png = png.clone(); move |s, tx| sandstone::pictures::add_png(s, &png, tx) });
    let plan = id_of(&a, "Plan");
    a.p.rt.state.open_note(plan);
    let file = |d: &Device| d.app().doc.blocks().iter().find_map(|b| if let Kind::Picture(p) = b.kind { Some(p.file) } else { None });
    until(&mut [&mut a, &mut m], "the picture is there", |d| file(d[0]).is_some_and(|f| d[0].app().saver.hand().file(f).is_ok_and(|x| x[..] == png[..])));
}

/// Somebody left a company, and the next person there gets the same address. Each has only what is theirs.
#[test]
fn the_next_person_with_an_address() {
    let Some((s, mut a, mut m)) = two("nextperson", &["Private"]) else { return };
    // Mallory adds the address of the company. The code is typed here without the window.
    m.ask("POST", "/codes", Some(&json!({ "email": "desk@studio.example" }))).unwrap();
    let code = s.code("desk@studio.example");
    m.ask("POST", "/emails", Some(&json!({ "email": "desk@studio.example", "code": code }))).unwrap();
    let id = a.p.rt.state.add_space("Studio") as i64;
    until(&mut [&mut a], "it is there", |d| d[0].done() && d[0].app().me().unwrap().space(id).is_some());
    a.invites(What::Space(id as u64), Level::Edit, "desk@studio.example");
    until(&mut [&mut m], "the invitation came", |d| !d[0].app().me().unwrap().invites.is_empty());
    let i = m.app().me().unwrap().invites[0].id;
    m.joins(i);
    adds(&mut a, id, "Plan\nof the company");
    until(&mut [&mut a, &mut m], "they have it", |d| d.iter().all(|d| d.done()) && has(d[1], "Plan"));
    let mut t = Thief::with(&m);
    let them: i64 = who(&s, "mallory@example.com").parse().unwrap();
    a.p.rt.update(move |s, _| share::remove(s, id as u64, them));
    until(&mut [&mut a, &mut m], "they are out", |d| !has(d[1], "Plan") && d[0].done());

    // The next one begins with that address, on a new computer.
    let mut n = Device::new(&s);
    n.sign_in(&s.pays("desk@studio.example"));
    a.invites(What::Space(id as u64), Level::Edit, "desk@studio.example");
    until(&mut [&mut a, &mut n], "the invitation came", |d| !d[1].app().me().unwrap().invites.is_empty());
    assert!(m.app().me().unwrap().invites.is_empty(), "it isn’t for the one before");
    let i = n.app().me().unwrap().invites[0].id;
    n.joins(i);
    writes(&mut a, "Plan", " zebra");
    until(&mut [&mut a, &mut n], "the next one has all of it", |d| has(d[1], "Plan") && d[1].all().concat().contains("zebra") && d.iter().all(|d| d.done()));
    adds(&mut n, id, "From the next\nokapi");
    until(&mut [&mut a, &mut n], "Ana has theirs", |d| has(d[0], "From the next"));
    poke(&mut m);
    go_on(&mut [&mut a, &mut m, &mut n], 1.0);
    safe(&mut t, &s, Some(&m), &["zebra", "okapi"]);
}

/// Removed with one address and let in again with another, while one of their computers was off all the time.
#[test]
fn back_with_another_address() {
    let Some((s, mut a, mut m)) = two("anotheraddress", &["Private"]) else { return };
    let id = shared(&mut a, &mut m);
    adds(&mut a, id, "Plan\nof the company");
    let way = Way::to(&s.url);
    let mut x = Device::at(&way.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    x.sign_in(&s.again("mallory@example.com"));
    until(&mut [&mut a, &mut m, &mut x], "all have it", |d| d.iter().all(|d| d.done() && has(d, "Plan")));
    way.shut();
    writes(&mut x, "Plan", " okapi");
    m.ask("POST", "/codes", Some(&json!({ "email": "new@studio.example" }))).unwrap();
    let code = s.code("new@studio.example");
    m.ask("POST", "/emails", Some(&json!({ "email": "new@studio.example", "code": code }))).unwrap();
    let them: i64 = who(&s, "mallory@example.com").parse().unwrap();
    a.p.rt.update(move |s, _| share::remove(s, id as u64, them));
    until(&mut [&mut a, &mut m], "they are out", |d| !has(d[1], "Plan") && d[0].done());
    writes(&mut a, "Plan", " zebra");
    a.invites(What::Space(id as u64), Level::Edit, "new@studio.example");
    until(&mut [&mut a, &mut m], "the invitation came", |d| !d[1].app().me().unwrap().invites.is_empty());
    let i = m.app().me().unwrap().invites[0].id;
    m.joins(i);
    until(&mut [&mut a, &mut m], "they are back", |d| has(d[1], "Plan") && d[1].all().concat().contains("zebra"));
    way.open();
    sandstone::sync::start(&mut x.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut a, &mut m, &mut x], "the one that was off has all of it", |d| d.iter().all(|d| d.done() && has(d, "Plan") && d.all().concat().contains("zebra")));
    same(&mut [&mut m, &mut x]);
    // What was written on it without a connection is somewhere they can see it.
    until(&mut [&mut a, &mut m, &mut x], "nothing is lost", |d| d[1].all().concat().contains("okapi") && d[2].all().concat().contains("okapi"));
    assert_eq!(a.app().me().unwrap().space(id).unwrap().people.iter().find(|p| p.id == them).unwrap().email, "new@studio.example");
}

/// The answer to that never arrives, because the connection breaks just then. The other computer hears that it is gone, and theirs stays.
#[test]
fn carried_out_and_the_answer_is_lost() {
    let Some((s, mut a, mut m, id)) = company("lostanswer") else { return };
    let way = Way::to(&s.url);
    let mut x = Device::at(&way.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    x.sign_in(&s.again("mallory@example.com"));
    until(&mut [&mut a, &mut m, &mut x], "the other one has it", |d| has(d[2], "Plan") && out(d[2]));
    let plan = id_of(&x, "Plan");
    // On the way out nothing comes back: for this device it is as if it never sent it. Ana removes it for good meanwhile.
    way.shut();
    x.p.rt.update(move |s, tx| s.move_note_to(plan, None, None, tx));
    x.p.wait(0.5);
    a.p.rt.update(move |s, tx| s.trash(plan, tx));
    a.p.rt.update(move |s, tx| s.delete_for_good(Some(plan), tx));
    a.p.wait(12.0);
    until(&mut [&mut a, &mut m], "it is gone for the others", |d| !has(d[0], "Plan") && !has(d[1], "Plan"));
    way.open();
    sandstone::sync::start(&mut x.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut x], "it is there again", |d| out(d[0]));
    go_on(&mut [&mut a, &mut m, &mut x], 1.5);
    assert!(x.app().notes.iter().any(|h| h.title == "Plan" && h.space.is_none() && h.id != plan) && x.all().concat().contains("of the company"), "{:?}", x.all());
    assert!(!has(&a, "Plan") && !has(&m, "Plan") && a.app().me().unwrap().space(id).is_some());
}

/// They carry a note out and take that back at once, and once more after the server heard of it.
#[test]
fn carried_out_and_taken_back() {
    let Some((_s, mut a, mut m, id)) = company("takenback") else { return };
    let plan = id_of(&m, "Plan");
    m.p.rt.update(move |s, tx| s.move_note_to(plan, None, None, tx));
    m.p.rt.update(|s, tx| s.undo_toast(tx));
    go_on(&mut [&mut a, &mut m], 1.0);
    assert!(has(&a, "Plan") && m.app().notes.iter().any(|h| h.title == "Plan" && h.space == Some(id as u64)));
    m.p.rt.update(move |s, tx| s.move_note_to(plan, None, None, tx));
    until(&mut [&mut a, &mut m], "it left", |d| !has(d[0], "Plan"));
    go_on(&mut [&mut a, &mut m], 0.5);
    let now = id_of(&m, "Plan");
    writes(&mut m, "Plan", " okapi");
    m.p.rt.update(move |s, tx| s.move_note_to(now, Some(id as u64), None, tx));
    until(&mut [&mut a, &mut m], "it is back with what they wrote", |d| has(d[0], "Plan") && d[0].all().concat().contains("okapi"));
    assert_eq!(a.app().notes.iter().filter(|h| h.title == "Plan").count(), 1);
}

/// Somebody who only ever is a guest, and pays nothing, has it on their second computer too.
#[test]
fn a_guest_with_two_computers() {
    let Some(s) = Server::start("guesttwo") else { return };
    let (mut a, mut m) = (Device::of(&s, with(&["Private", "For you"])), Device::of(&s, with(&["Diary"])));
    a.sign_in(&s.pays("ana@example.com"));
    m.sign_in(&s.enter("mallory@example.com"));
    until(&mut [&mut a], "it is there", |d| d[0].done());
    let it = id_of(&a, "For you");
    a.invites(What::Note(it), Level::Edit, "mallory@example.com");
    until(&mut [&mut m], "the invitation came", |d| !d[0].app().me().unwrap().invites.is_empty());
    let i = m.app().me().unwrap().invites[0].id;
    m.joins(i);
    until(&mut [&mut a, &mut m], "they have it", |d| has(d[1], "For you"));
    let mut x = Device::new(&s);
    x.sign_in(&s.again("mallory@example.com"));
    until(&mut [&mut a, &mut m, &mut x], "the second one has it", |d| has(d[2], "For you"));
    writes(&mut x, "For you", " okapi");
    until(&mut [&mut a, &mut m, &mut x], "and can write in it", |d| d.iter().all(|d| d.all().concat().contains("okapi")));
    assert!(!has(&x, "Diary") && !has(&x, "Private") && !x.says("Save your recovery key"));
    assert_eq!(theirs(&s, "mallory@example.com"), "0");
}

/// The Plus of whoever owns the space ends, and the bill for everybody goes on. Then only her own notes stop.
#[test]
fn the_owner_stops_paying_for_herself() {
    let Some((s, mut a, mut m, id)) = company("ownerstops") else { return };
    s.plus("ana@example.com", false);
    a.ask("PATCH", "/me", Some(&json!({ "name": "Ana" }))).unwrap();
    until(&mut [&mut a], "it is over", |d| !d[0].app().me().unwrap().plus);
    assert!(a.app().me().unwrap().space(id).unwrap().open);
    a.p.rt.update(move |s, _| s.rename_space(id as u64, "Atelier"));
    writes(&mut a, "Plan", " okapi");
    until(&mut [&mut a, &mut m], "the name and the words are there", |d| d[1].app().spaces.iter().any(|x| x.name == "Atelier") && d[1].all().concat().contains("okapi"));
    writes(&mut a, "Private", " heron");
    let private = s.sql("SELECT count(*) FROM updates u JOIN spaces s ON s.id = u.space_id WHERE s.personal");
    go_on(&mut [&mut a, &mut m], 1.0);
    assert_eq!(private, s.sql("SELECT count(*) FROM updates u JOIN spaces s ON s.id = u.space_id WHERE s.personal"));
    // It is remembered for when she pays again, and nothing says that it is on its way.
    assert_eq!(a.app().saver.hand().with(|x| Ok(x.sync().unwrap().0.query_row("SELECT count(*) FROM changed", [], |r| r.get::<_, i64>(0)).unwrap())).unwrap(), 1);
    assert_eq!(a.app().sync.left, 0);
    s.plus("ana@example.com", true);
    a.ask("PATCH", "/me", Some(&json!({ "name": "Ana" }))).unwrap();
    until(&mut [&mut a], "hers goes on", |d| d[0].app().me().unwrap().plus && d[0].done());
    assert_ne!(private, s.sql("SELECT count(*) FROM updates u JOIN spaces s ON s.id = u.space_id WHERE s.personal"));
}

/// The card of whoever pays is refused. She is told what to do, and nobody loses anything meanwhile.
#[test]
fn the_card_is_refused() {
    let Some((s, mut a, mut m, id)) = company("refused") else { return };
    let tell = |a: &Device, name: &str| a.ask("PATCH", "/me", Some(&json!({ "name": name }))).unwrap();
    let words = "Your card was refused. Change it, so that everybody can go on writing.";
    s.sql("UPDATE bills SET due = true");
    tell(&a, "Ana");
    until(&mut [&mut a, &mut m], "she hears of it, and everybody writes for a while", |d| d[0].app().me().unwrap().space(id).unwrap().bill.unwrap().due && d[1].app().me().unwrap().space(id).unwrap().open);
    s.sql("UPDATE bills SET until = 1");
    tell(&a, "Ana K");
    until(&mut [&mut a, &mut m], "it is over", |d| !d[1].app().me().unwrap().space(id).unwrap().open);
    a.p.rt.update(move |s, tx| share::open_people(s, id as u64, tx));
    a.p.frames(3);
    assert!(a.says(words) && a.says("Change card") && !a.says("Pay for everybody"));
    a.p.rt.update(sandstone::account::open);
    a.p.frames(3);
    assert!(a.says(words) && a.says("Change card"));
    m.p.rt.update(move |s, tx| share::open_people(s, id as u64, tx));
    m.p.frames(3);
    assert!(!m.says("card"));
    m.p.key(rune::Key::Escape);
    s.sql("UPDATE bills SET until = 7000000000, due = false");
    tell(&a, "Ana");
    until(&mut [&mut a, &mut m], "it is paid", |d| !d[0].says(words) && d[1].app().me().unwrap().space(id).unwrap().open);
    writes(&mut m, "Plan", " okapi");
    until(&mut [&mut a, &mut m], "it goes on where it was", |d| d[0].all().concat().contains("okapi"));
}

/// A guest who may write in a folder, and pays nothing, takes a note out of it and puts one of their own into it.
#[test]
fn a_free_guest_takes_something_out() {
    let Some(s) = Server::start("guestout") else { return };
    let (mut a, mut m) = (Device::of(&s, with(&["Private", "Plan"])), Device::of(&s, with(&["Diary"])));
    a.sign_in(&s.pays("ana@example.com"));
    m.sign_in(&s.enter("mallory@example.com"));
    let plan = id_of(&a, "Plan");
    a.p.rt.update(move |s, tx| { let f = s.add_folder_to("Shared", None, None); s.move_note_to(plan, None, Some(f), tx); });
    until(&mut [&mut a], "it is there", |d| d[0].done());
    let f = a.app().folders.iter().find(|f| f.name == "Shared").unwrap().id;
    a.invites(What::Folder(f), Level::Edit, "mallory@example.com");
    until(&mut [&mut m], "the invitation came", |d| !d[0].app().me().unwrap().invites.is_empty());
    let i = m.app().me().unwrap().invites[0].id;
    m.joins(i);
    until(&mut [&mut a, &mut m], "they have it", |d| has(d[1], "Plan"));
    let (diary, plan) = (id_of(&m, "Diary"), id_of(&m, "Plan"));
    let space = m.app().notes.iter().find(|h| h.id == plan).unwrap().space;
    m.p.rt.update(move |s, tx| s.move_note_to(diary, space, Some(f), tx));
    until(&mut [&mut a, &mut m], "Ana has the diary", |d| d[0].all().concat().contains("words of Diary"));
    m.p.rt.update(move |s, tx| s.move_note_to(plan, None, None, tx));
    until(&mut [&mut a, &mut m], "it is out of the folder", |d| !has(d[0], "Plan"));
    go_on(&mut [&mut a, &mut m], 1.0);
    let of = |d: &Device, t: &str| d.app().notes.iter().find(|h| h.title == t).map(|h| h.space);
    assert_eq!(of(&m, "Plan"), Some(None), "it is in their own notes");
    assert!(has(&a, "Private") && !has(&m, "Private") && m.all().concat().contains("words of Plan"));
    assert_eq!(theirs(&s, "mallory@example.com"), "0");
    // One note that was shown to them alone isn't theirs to take away.
    let private = id_of(&a, "Private");
    a.invites(What::Note(private), Level::Edit, "mallory@example.com");
    until(&mut [&mut a, &mut m], "they are asked again", |d| !d[1].app().me().unwrap().invites.is_empty());
    let i = m.app().me().unwrap().invites[0].id;
    m.joins(i);
    until(&mut [&mut a, &mut m], "they have that too", |d| has(d[1], "Private"));
    let private = id_of(&m, "Private");
    m.p.rt.update(move |s, tx| s.move_note_to(private, None, None, tx));
    go_on(&mut [&mut a, &mut m], 2.0);
    assert!(has(&a, "Private") && of(&m, "Private").is_some_and(|x| x.is_some()));
    // Their own notes stay on this device, so nothing waits. What they write in one doesn't either, and nothing says that it is still syncing.
    until(&mut [&mut a, &mut m], "nothing waits", |d| d.iter().all(|d| d.done()));
    writes(&mut m, "Plan", " for myself");
    go_on(&mut [&mut a, &mut m], 3.0);
    assert_eq!((m.app().sync.left, m.app().sync.late, sandstone::account::state(m.app()).words), (0, false, "Synced"));
    assert!(m.all().concat().contains("for myself") && theirs(&s, "mallory@example.com") == "0");
    // What they write in the folder still goes out.
    writes(&mut m, "Diary", " for Ana");
    until(&mut [&mut a, &mut m], "Ana reads it", |d| d[0].all().concat().contains("for Ana") && d.iter().all(|d| d.done()));
}

/// What changes before their device hears that the server took it.
#[derive(Clone, Copy, PartialEq)]
enum Then { Nothing, TheyPay, NobodyPays }

/// Somebody without $5 of their own takes a note out of the company, and the connection breaks before the answer.
fn answer_lost(then: Then) {
    let Some((s, mut a, mut m, _id)) = company(["lost", "lostplus", "lostbill"][then as usize]) else { return };
    let way = Way::to(&slow(&s.url, std::time::Duration::from_millis(400)));
    let mut x = Device::at(&way.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    x.sign_in(&s.again("mallory@example.com"));
    until(&mut [&mut a, &mut m, &mut x], "the other one has it", |d| has(d[2], "Plan") && out(d[2]));
    go_on(&mut [&mut a, &mut m, &mut x], 2.0);
    let plan = id_of(&x, "Plan");
    x.p.rt.update(move |s, tx| s.move_note_to(plan, None, None, tx));
    until(&mut [&mut x], "the server took it", |_| s.sql(&format!("SELECT gone FROM items WHERE id = {plan}")) == "t");
    way.shut();
    go_on(&mut [&mut x], 1.0);
    assert!(x.app().notes.iter().any(|h| h.id == plan && h.space.is_none()), "the answer was there already");
    match then {
        Then::Nothing => {}
        Then::TheyPay => s.plus("mallory@example.com", true),
        Then::NobodyPays => drop(s.sql("UPDATE bills SET until = 1")),
    }
    way.open();
    sandstone::sync::start(&mut x.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut x], "it is there again", |d| out(d[0]));
    go_on(&mut [&mut a, &mut m, &mut x], 4.0);
    assert!(has(&x, "Plan"), "the note is nowhere any more");
}
#[test]
fn the_answer_is_lost() { answer_lost(Then::Nothing) }
#[test]
fn the_answer_is_lost_and_then_they_pay() { answer_lost(Then::TheyPay) }
#[test]
fn the_answer_is_lost_and_then_nobody_pays() { answer_lost(Then::NobodyPays) }

fn said(d: &Device) -> Vec<(i64, String, bool)> {
    let mut all: Vec<_> = d.app().sync.comments.iter().map(|c| (c.by, c.text(), c.to().is_some_and(|t| d.app().sync.comments.iter().any(|x| x.id == t)))).collect();
    all.sort();
    all
}

/// Ana said something about a note, and somebody without $5 answered. They take the note with them, and their other device gets all of it
/// once they pay. It still says who said what.
#[test]
fn remarks_go_along_with_a_note() {
    let Some((s, mut a, mut m, _id)) = company("remarks") else { return };
    until(&mut [&mut a, &mut m], "both done", |d| d.iter().all(|d| out(d)));
    let (ana, mal) = (a.app().me().unwrap().id, m.app().me().unwrap().id);
    let (first, plan) = (sandstone::doc::new_id(), id_of(&m, "Plan"));
    let says = |d: &mut Device, id: u64, data: String| {
        let by = d.app().me().unwrap().id;
        d.app().saver.hand().with(move |x| { x.sync().unwrap().0.execute("INSERT INTO comments (id, note, by_id, at, data) VALUES (?1, ?2, ?3, 5, ?4)", (id as i64, plan as i64, by, data)).unwrap(); Ok(()) }).unwrap();
        poke(d);
    };
    says(&mut a, first, r#"{"text":"giraffe"}"#.into());
    until(&mut [&mut a, &mut m], "they have the remark", |d| said(d[1]).len() == 1);
    says(&mut m, sandstone::doc::new_id(), format!(r#"{{"text":"zebra","to":"{first:x}"}}"#));
    until(&mut [&mut a, &mut m], "Ana has the answer", |d| d[0].app().saver.hand().with(|x| Ok(x.sync().unwrap().0.query_row("SELECT count(*) FROM comments", [], |r| r.get::<_, i64>(0)).unwrap())).unwrap() == 2 && d.iter().all(|d| out(d)));
    // As the app has it that shows them.
    m.p.rt.state.sync.comments = m.app().saver.hand().with(|x| sandstone::sync::book::comments(x.sync().unwrap().0)).unwrap();
    m.p.rt.update(move |s, tx| s.move_note_to(plan, None, None, tx));
    until(&mut [&mut a, &mut m], "it left the company", |d| !has(d[0], "Plan"));
    go_on(&mut [&mut a, &mut m], 1.5);
    let mut all = vec![(ana, "giraffe".to_owned(), false), (mal, "zebra".to_owned(), true)];
    all.sort();
    assert_eq!(said(&m), all);
    let kept = m.app().saver.hand().with(|x| sandstone::sync::book::comments(x.sync().unwrap().0)).unwrap();
    assert!(kept.len() == 2 && kept.iter().all(|c| c.note == id_of(&m, "Plan")), "{kept:?}");
    s.plus("mallory@example.com", true);
    let mut n = Device::new(&s);
    n.sign_in(&s.again("mallory@example.com"));
    until(&mut [&mut a, &mut m, &mut n], "their other device has it all", |d| has(d[2], "Plan") && said(d[2]).len() == 2);
    assert_eq!(said(&n), all, "it says who said what");
}

/// Their own $5 ended. A private note goes into the space that the company pays for all the same.
#[test]
fn from_notes_that_nobody_pays_for_into_the_company() {
    let Some((s, mut a, mut m, id)) = company("ended") else { return };
    s.plus("mallory@example.com", true);
    poke(&mut m);
    until(&mut [&mut a, &mut m], "the diary is on the server", |d| d[1].app().me().unwrap().plus && d[1].done() && theirs(&s, "mallory@example.com") == "1");
    s.plus("mallory@example.com", false);
    poke(&mut m);
    until(&mut [&mut a, &mut m], "it ended", |d| !d[1].app().me().unwrap().plus && out(d[1]));
    let diary = id_of(&m, "Diary");
    m.p.rt.update(move |s, tx| s.move_note_to(diary, Some(id as u64), None, tx));
    until(&mut [&mut a, &mut m], "Ana has it", |d| has(d[0], "Diary") && d.iter().all(|d| d.done()));
    writes(&mut m, "Diary", " zebra");
    until(&mut [&mut a, &mut m], "and what they write in it", |d| d[0].all().concat().contains("zebra"));
    assert!(m.app().notes.iter().any(|h| h.id == id_of(&m, "Diary") && h.space == Some(id as u64)));
}


/// Ana writes in a private folder on her laptop, signed out, and shares that folder from her phone. Then the laptop signs in. Which of it comes
/// first is different each time.
#[test]
fn a_folder_is_shared_while_the_laptop_is_signed_out() {
    let Some(s) = Server::start("folder") else { return };
    let many: Vec<String> = (0..300).map(|i| format!("Other {i}")).collect();
    let mut titles = vec!["Trip 0", "Trip 1", "Trip 2"];
    titles.extend(many.iter().map(String::as_str));
    let (mut a, mut b, mut m) = (Device::of(&s, with(&titles)), Device::new(&s), Device::new(&s));
    a.sign_in(&s.pays("ana@example.com"));
    b.sign_in(&s.again("ana@example.com"));
    m.sign_in(&s.pays("mallory@example.com"));
    same(&mut [&mut a, &mut b]);
    let id = shared(&mut b, &mut m);
    let f = b.p.rt.state.add_folder_to("Trips", None, None);
    for i in 0..3 { let n = id_of(&b, &format!("Trip {i}")); b.p.rt.update(move |s, tx| s.move_note(n, Some(f), tx)); }
    same(&mut [&mut a, &mut b]);
    sandstone::sync::sign_out(&mut a.p.rt.state, true);
    a.step();
    a.p.rt.update(move |s, tx| { s.scope = sandstone::library::Scope::Folder(f); s.new_note(tx) });
    a.p.wait(0.2);
    a.p.typed("Mine alone\nzebra");
    a.p.wait(0.6);
    b.p.rt.update(move |s, tx| s.move_folder_to(f, Some(id as u64), None, None, tx));
    until(&mut [&mut b, &mut m], "Mallory has the folder", |d| d.iter().all(|d| d.done()) && d[1].app().notes.iter().filter(|h| h.folder == Some(f)).count() == 3);
    a.sign_in(&s.again("ana@example.com"));
    until(&mut [&mut a, &mut b, &mut m], "all are done", |d| d.iter().all(|d| d.done()));
    go_on(&mut [&mut a, &mut b, &mut m], 6.0);
    assert!(!m.all().concat().contains("zebra"), "Mallory has what was private");
    for d in [&a, &b, &m] { assert_eq!(d.app().notes.iter().filter(|h| h.folder == Some(f) && h.space == Some(id as u64)).count(), 3, "they were taken out of the space") }
}

/// Somebody without Plus takes a note of the company with them on a train. By then they may only read there, so it goes back and nothing waits.
#[test]
fn they_take_a_note_along_and_may_only_read() {
    let Some((s, mut a, mut m, id)) = company("onlyreads") else { return };
    let way = Way::to(&s.url);
    let mut x = Device::at(&way.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    x.sign_in(&s.again("mallory@example.com"));
    until(&mut [&mut a, &mut m, &mut x], "the other one has it", |d| has(d[2], "Plan"));
    way.shut();
    let (plan, who) = (id_of(&x, "Plan"), m.app().me().unwrap().id);
    writes(&mut x, "Plan", " okapi");
    x.p.rt.update(move |s, tx| s.move_note_to(plan, None, None, tx));
    a.p.rt.update(move |s, _| sandstone::share::set_can(s, id as u64, who, Level::Read));
    until(&mut [&mut a, &mut m], "they may only read", |d| d[1].app().me().unwrap().space(id).unwrap().level == Level::Read);
    way.open();
    sandstone::sync::start(&mut x.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut a, &mut m, &mut x], "it is back there, and theirs has what they wrote", |d| d[2].done() && d.iter().all(|d| d.app().notes.iter().any(|h| h.id == plan && h.space == Some(id as u64))) && d[2].app().notes.iter().any(|h| h.title == "Plan" && h.space.is_none()));
    assert!(x.all().concat().contains("okapi") && !a.all().concat().contains("okapi") && !m.all().concat().contains("okapi"));
}
