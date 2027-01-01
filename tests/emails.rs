//! Several addresses in one app, and one bill for everybody in a space, done by pressing and typing, with the real server.
mod common;
#[path = "common/server.rs"]
mod server;

use common::*;
use rune::Key;
use sandstone::account::Step;
use sandstone::app::App;
use sandstone::doc::{Data, Kind};
use sandstone::over::Over;
use sandstone::share;
use sandstone::store::Sqlite;
use sandstone::sync::wire::{Role, Space};
use server::*;

fn with(titles: &[&str]) -> App {
    let notes = titles.iter().map(|t| vec![Data::new(Kind::Title, *t), text("words")]).collect();
    App::new(Box::new(filled(Sqlite::in_memory().unwrap(), notes)))
}

fn step(d: &Device) -> Option<Step> {
    if let Some(Over::Account(a)) = &d.app().over { Some(a.step) } else { None }
}

fn wrong(d: &Device) -> String {
    match &d.app().over { Some(Over::Account(a)) => a.wrong.clone(), Some(Over::People(x)) => x.wrong.clone(), _ => None }.unwrap_or_default()
}

fn there(d: &Device, key: &str) -> bool {
    d.p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn click(d: &mut Device, key: &str) {
    until(&mut [d], key, |d| there(d[0], key));
    d.p.click(key);
}

fn space<'a>(d: &'a Device, id: u64) -> Option<&'a Space> { d.app().me()?.space(id as i64) }

fn emails(d: &Device) -> Vec<String> { d.app().me().unwrap().emails.clone() }

/// Adds an address as a person does, and reads the code in its email.
fn adds(s: &Server, d: &mut Device, email: &str) {
    if step(d) != Some(Step::Home) { d.p.rt.update(sandstone::account::open) }
    click(d, "email-add");
    until(&mut [d], "an address can be typed", |d| step(d[0]) == Some(Step::Email));
    d.p.wait(0.1);
    d.p.typed(&format!("{email}\n"));
    until(&mut [d], "the code is asked for", |d| step(d[0]) == Some(Step::Code));
    d.p.wait(0.1);
    let code = s.code(email);
    d.p.typed(&code);
    until(&mut [d], "it is theirs", |d| step(d[0]) == Some(Step::Home) && emails(d[0]).iter().any(|e| e == email));
}

fn note(d: &mut Device, title: &str, space: Option<u64>) -> u64 {
    let id = d.app().notes.iter().find(|h| h.title == title).unwrap().id;
    if space.is_some() { d.p.rt.update(move |s, tx| s.move_note_to(id, space, None, tx)) }
    id
}

fn has(d: &Device, title: &str) -> bool { d.app().notes.iter().any(|h| h.title == title) }

#[test]
fn one_app_for_a_private_address_and_one_of_a_company() {
    let Some(s) = Server::start("two-emails") else { return };
    let (ana, bo) = (s.pays("ana@studio.example"), s.pays("private@example.com"));
    let (mut a, mut b) = (Device::of(&s, with(&["Ours", "Hers"])), Device::of(&s, with(&["Diary"])));
    a.sign_in(&ana);
    b.sign_in(&bo);
    let studio = a.p.rt.state.add_space("Studio");
    note(&mut a, "Ours", Some(studio));
    until(&mut [&mut a, &mut b], "both are done", |d| d.iter().all(|d| d.done()));

    // One of theirs already, one that isn't an address, and then the one of the company.
    b.p.rt.update(sandstone::account::open);
    click(&mut b, "email-add");
    b.p.wait(0.1);
    b.p.typed("Private@example.com\n");
    assert_eq!(wrong(&b), "That is one of yours already");
    b.p.click("account-back");
    assert_eq!(step(&b), Some(Step::Home));
    adds(&s, &mut b, "bo@studio.example");
    assert_eq!(emails(&b), ["private@example.com", "bo@studio.example"]);
    assert!(b.says("In no space yet") && b.says("Signs you in"));

    // The invitation goes to that one, and is in the same app at once.
    a.invites(What::Space(studio), Level::Edit, "bo@studio.example");
    until(&mut [&mut a, &mut b], "it is there", |d| d[1].app().me().unwrap().invites.len() == 1);
    b.p.frames(3);
    assert!(b.says("Sent to bo@studio.example"));
    let id = b.app().me().unwrap().invites[0].id;
    b.joins(id);
    until(&mut [&mut a, &mut b], "Bo has the note", |d| has(d[1], "Ours") && d.iter().all(|d| d.done()));
    assert_eq!(space(&b, studio).unwrap().seen_as, "bo@studio.example");
    b.p.frames(3);
    assert!(b.says("Studio") && !b.says("In no space yet"));

    // Ana sees only that one, whatever she looks at.
    let me = format!("{:?}", a.app().me().unwrap());
    assert!(me.contains("bo@studio.example") && !me.contains("private@"), "{me}");
    assert!(!has(&a, "Diary"));
    a.p.rt.update(move |s, tx| share::open_people(s, studio, tx));
    until(&mut [&mut a], "the window is there", |d| d[0].says("bo@studio.example"));
    // Nor when she asks for the other one: that is an invitation like any other.
    a.p.rt.update(move |s, tx| share::open_people(s, studio, tx));
    a.invites(What::Space(studio), Level::Edit, "private@example.com");
    until(&mut [&mut a, &mut b], "it is there", |d| d[1].app().me().unwrap().invites.len() == 1);
    let id = b.app().me().unwrap().invites[0].id;
    b.joins(id);
    b.p.frames(3);
    assert!(b.says("You are in this space already, with bo@studio.example"), "{:?}", b.app().toast.as_ref().map(|t| &t.words));
    assert_eq!(space(&b, studio).unwrap().seen_as, "bo@studio.example");

    // A new computer: the private address, and both are there.
    let mut c = Device::new(&s);
    c.sign_in(&s.again("private@example.com"));
    until(&mut [&mut a, &mut b, &mut c], "all of it is on the new one", |d| has(d[2], "Ours") && has(d[2], "Diary") && d.iter().all(|d| d.done()));

    // Bo leaves the company. Its notes and its address go, and the diary stays.
    let bos = b.app().me().unwrap().id;
    a.p.rt.update(move |s, _| share::remove(s, studio, bos));
    until(&mut [&mut a, &mut b, &mut c], "Bo is out", |d| d[1..].iter().all(|d| !has(d, "Ours") && has(d, "Diary") && emails(d) == ["private@example.com"]));
    assert!(b.app().spaces.is_empty() && c.app().spaces.is_empty());
}

#[test]
fn another_address_signs_in() {
    let Some(s) = Server::start("opens") else { return };
    // Bo began with the address of the company.
    let bo = s.pays("bo@studio.example");
    let mut b = Device::of(&s, with(&["Diary"]));
    b.sign_in(&bo);
    until(&mut [&mut b], "it is there", |d| d[0].done());
    adds(&s, &mut b, "private@example.com");
    click(&mut b, "email-more1");
    click(&mut b, "email-opens");
    until(&mut [&mut b], "it does now", |d| d[0].app().me().unwrap().email == "private@example.com");
    // The news of it can be here before the answer to the button is.
    until(&mut [&mut b], "it says so", |d| d[0].says("You sign in with private@example.com now"));
    assert_eq!(emails(&b), ["private@example.com", "bo@studio.example"]);
    assert_eq!(s.sql("SELECT email FROM users"), "private@example.com");
    // The other one can go now, because Bo is nowhere with it.
    click(&mut b, "email-more1");
    click(&mut b, "email-drop");
    until(&mut [&mut b], "it is gone", |d| emails(d[0]) == ["private@example.com"]);
    // Nothing about the notes changed.
    let mut c = Device::new(&s);
    c.sign_in(&s.again("private@example.com"));
    until(&mut [&mut b, &mut c], "the diary is on the new one", |d| has(d[1], "Diary") && d.iter().all(|d| d.done()));
}

#[test]
fn an_address_with_an_account_of_its_own() {
    let Some(s) = Server::start("taken-email") else { return };
    let (ana, _) = (s.pays("ana@example.com"), s.pays("ana@studio.example"));
    let mut a = Device::of(&s, with(&["Diary"]));
    a.sign_in(&ana);
    a.p.rt.update(sandstone::account::open);
    click(&mut a, "email-add");
    a.p.wait(0.1);
    a.p.typed("ana@studio.example\n");
    until(&mut [&mut a], "the code is asked for", |d| step(d[0]) == Some(Step::Code));
    a.p.wait(0.1);
    let code = s.code("ana@studio.example");
    a.p.typed(&code);
    until(&mut [&mut a], "it says what to do", |d| wrong(d[0]).contains("has its own Sandstone account"));
    assert_eq!(emails(&a), ["ana@example.com"]);
    // The window says all of it, also on a small phone.
    a.p.key(Key::Escape);
    assert!(a.app().over.is_none());
}

#[test]
fn whoever_owns_a_space_pays_for_everybody() {
    let Some(s) = Server::start("one-bill") else { return };
    let (ana, bo) = (s.pays("ana@example.com"), s.enter("bo@example.com"));
    let (mut a, mut b) = (Device::of(&s, with(&["Ours", "Hers"])), Device::of(&s, with(&["Diary"])));
    a.sign_in(&ana);
    b.sign_in(&bo);
    let studio = a.p.rt.state.add_space("Studio");
    note(&mut a, "Ours", Some(studio));
    until(&mut [&mut a], "it is there", |d| d[0].done() && space(d[0], studio).is_some());
    a.p.rt.update(move |s, tx| share::open_people(s, studio, tx));
    a.p.frames(3);
    // She pays for herself already, so there is nobody to pay for.
    assert!(a.says("once somebody is here") && !there(&a, "space-pay"));
    a.invites(What::Space(studio), Level::Edit, "bo@example.com");
    until(&mut [&mut a, &mut b], "the invitation is there", |d| d[1].app().me().unwrap().invites.len() == 1);
    let id = b.app().me().unwrap().invites[0].id;
    b.joins(id);
    until(&mut [&mut a, &mut b], "Bo is in", |d| space(d[1], studio).is_some() && has(d[1], "Ours"));
    assert!(!space(&b, studio).unwrap().open);
    let ours = note(&mut b, "Ours", None);
    b.p.rt.update(move |s, _| s.open_note(ours));

    a.p.frames(3);
    assert!(a.says("Or you pay for 1 person on one bill, $5 a month + VAT"));
    click(&mut a, "space-pay");
    until(&mut [&mut a], "it waits for the payment", |d| d[0].says("Finish in your browser"));
    s.buy_teams();
    // It looks by itself, and nobody presses anything.
    until(&mut [&mut a, &mut b], "both hear of it", |d| d.iter().all(|d| space(d, studio).is_some_and(|x| x.paid && x.open)));
    a.p.frames(3);
    b.p.frames(3);
    assert!(a.says("You pay for 1 person, $5 a month + VAT") && a.says("Studio is paid for. Everybody in it can write now"));
    assert!(space(&b, studio).unwrap().bill.is_none() && !b.app().me().unwrap().plus && b.app().me().unwrap().covered());

    // Bo writes in the company, and nothing of Bo's own goes anywhere.
    b.p.rt.update(move |s, tx| {
        s.enter(sandstone::spaces::Within::Only(Some(studio)));
        s.new_note(tx);
    });
    b.p.wait(0.2);
    b.p.typed("From Bo\n");
    until(&mut [&mut a, &mut b], "Ana has it", |d| has(d[0], "From Bo"));
    assert!(!has(&a, "Diary"));
    assert_eq!(s.sql("SELECT count(*) FROM items i JOIN spaces s ON s.id = i.space_id JOIN users u ON u.id = s.owner_id WHERE s.personal AND u.email = 'bo@example.com'"), "0");
    b.p.rt.update(sandstone::account::open);
    b.p.frames(3);
    assert!(b.says("ana pays for Studio") && b.says("Your own notes are only on this device"));
    b.p.key(Key::Escape);
    b.p.rt.update(move |s, tx| share::open_people(s, studio, tx));
    b.p.frames(3);
    assert!(b.says("ana pays for everybody in this space") && !there(&b, "space-pay") && !there(&b, "share-who"));
    assert_eq!(space(&b, studio).unwrap().role, Role::Member);

    // It is in her account too. Then it ends.
    a.p.rt.update(sandstone::account::open);
    a.p.frames(3);
    assert!(there(&a, &format!("bill{studio:x}")));
    s.sql("UPDATE bills SET until = 1, ends = 0, subscription = ''");
    a.ask("PATCH", "/me", Some(&rune_json::json!({ "name": "Ana" }))).unwrap();
    until(&mut [&mut a, &mut b], "it is over for Bo", |d| space(d[1], studio).is_some_and(|x| !x.open && !x.paid) && space(d[0], studio).unwrap().open);
    // Bo still has everything that was there.
    assert!(has(&b, "Ours") && has(&b, "From Bo") && has(&b, "Diary"));
}

#[test]
fn an_owner_chooses_the_address_for_a_space() {
    let Some(s) = Server::start("seen-as") else { return };
    let (ana, bo) = (s.pays("ana@example.com"), s.pays("bo@example.com"));
    let (mut a, mut b) = (Device::new(&s), Device::new(&s));
    a.sign_in(&ana);
    b.sign_in(&bo);
    let studio = a.p.rt.state.add_space("Studio");
    until(&mut [&mut a], "it is there", |d| space(d[0], studio).is_some());
    adds(&s, &mut a, "ana@studio.example");
    a.p.rt.update(move |s, tx| share::open_people(s, studio, tx));
    a.p.frames(3);
    assert!(a.says("Others see you as"));
    click(&mut a, "seen-as1");
    until(&mut [&mut a], "it is chosen", |d| space(d[0], studio).unwrap().seen_as == "ana@studio.example");
    a.invites(What::Space(studio), Level::Edit, "bo@example.com");
    until(&mut [&mut a, &mut b], "the invitation is there", |d| d[1].app().me().unwrap().invites.len() == 1);
    assert_eq!(b.app().me().unwrap().invites[0].by, "ana@studio.example");
    let id = b.app().me().unwrap().invites[0].id;
    b.joins(id);
    until(&mut [&mut a, &mut b], "Bo is in", |d| space(d[1], studio).is_some());
    assert!(!format!("{:?}", b.app().me().unwrap()).contains("ana@example.com"));
}

/// The company took her out and its address with her, and she has a space of her own with it.
#[test]
fn a_space_with_an_address_that_went_back() {
    let Some(s) = Server::start("wentback") else { return };
    let (mut a, mut b) = (Device::new(&s), Device::new(&s));
    a.sign_in(&s.pays("ana@example.com"));
    b.sign_in(&s.pays("bo@studio.example"));
    let (mine, studio) = (a.p.rt.state.add_space("Mine"), b.p.rt.state.add_space("Studio"));
    until(&mut [&mut a, &mut b], "they are there", |d| space(d[0], mine).is_some() && space(d[1], studio).is_some());
    adds(&s, &mut a, "ana@studio.example");
    a.p.rt.update(move |s, tx| share::open_people(s, mine, tx));
    click(&mut a, "seen-as1");
    until(&mut [&mut a], "it is chosen", |d| space(d[0], mine).unwrap().seen_as == "ana@studio.example");
    b.invites(What::Space(studio), Level::Edit, "ana@studio.example");
    until(&mut [&mut a, &mut b], "the invitation is there", |d| d[0].app().me().unwrap().invites.len() == 1);
    let id = a.app().me().unwrap().invites[0].id;
    a.joins(id);
    until(&mut [&mut a, &mut b], "she is in", |d| space(d[0], studio).is_some());
    let ana = a.app().me().unwrap().id;
    b.ask("DELETE", &format!("/spaces/{studio}/people/{ana}"), None).unwrap();
    until(&mut [&mut a, &mut b], "she is out, and the address with her", |d| space(d[0], studio).is_none() && emails(d[0]).len() == 1);
    // She can't write to others in its name, and is told what to do, where she can do it.
    a.p.rt.update(move |s, tx| share::open_people(s, mine, tx));
    a.p.frames(3);
    a.p.click("share-who");
    a.p.typed("eve@example.com\n");
    until(&mut [&mut a], "it says why not", |d| wrong(d[0]).contains("Choose another address for this space first"));
    click(&mut a, "seen-as0");
    until(&mut [&mut a], "her own", |d| space(d[0], mine).unwrap().seen_as == "ana@example.com");
    a.invites(What::Space(mine), Level::Edit, "eve@example.com");
    until(&mut [&mut a], "it is sent", |_| s.sql("SELECT count(*) FROM invites WHERE email = 'eve@example.com'") == "1");
}
