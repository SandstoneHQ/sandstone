//! A new device, before everything has come, with the real server.
mod common;
#[path = "common/server.rs"]
mod server;

use std::time::Duration;

use common::*;
use sandstone::app::App;
use sandstone::doc::{Data, Kind};
use sandstone::pictures::{Pic, Width};
use sandstone::sample;
use sandstone::store::{Sqlite, Write};
use server::*;

fn there(d: &Device, key: &str) -> bool {
    d.p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

#[test]
fn signing_in_on_a_new_device() {
    let Some(mut s) = Server::start("arriving") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::new(&s);
    a.step();
    // Nothing is known here, so the first page offers to sign in.
    assert!(a.says("Welcome to Sandstone") && there(&a, "first-sign-in"));
    a.p.click("first-sign-in");
    a.p.wait(0.3);
    assert!(there(&a, "account-field"));
    a.p.key(rune::Key::Escape);
    a.p.wait(0.3);
    // Signed in, with no notes anywhere.
    a.sign_in(&ana);
    until(&mut [&mut a], "it is connected", |d| d[0].done());
    assert!(a.says("You are signed in") && a.says("syncs to your other devices") && !there(&a, "first-sign-in"));
    a.p.click("first-new");
    a.p.typed("Harbour");
    until(&mut [&mut a], "it is there", |d| d[0].done());
    // Signed in before, and without a connection.
    let who = s.again("ana@example.com");
    s.down();
    let mut b = Device::new(&s);
    b.sign_in(&who);
    b.step();
    assert!(b.says("Getting your notes"), "it was only just asked");
    until(&mut [&mut b], "it says so", |d| d[0].says("You are offline"));
    s.back();
    until(&mut [&mut a, &mut b], "the note came", |d| d[1].says("Harbour") && d[1].app().notes.len() == 1);
    assert!(!b.says("Getting your notes"));
}

#[test]
fn a_picture_that_has_not_come() {
    let Some(s) = Server::start("arriving-pictures") else { return };
    let ana = s.pays("ana@example.com");
    let shown = Data::new(Kind::Picture(Pic { file: 5, w: 1400, h: 738, width: Width::Page }), "");
    let app = App::new(Box::new(filled(Sqlite::in_memory().unwrap(), vec![vec![Data::new(Kind::Title, "Plan"), text("one"), shown]])));
    let mut a = Device::of(&s, app);
    a.step();
    // The note came without its picture.
    let id = a.app().notes[0].id;
    a.p.rt.state.open_note(id);
    until(&mut [&mut a], "it is said", |d| d[0].says("This picture is not on this device"));
    a.sign_in(&ana);
    until(&mut [&mut a], "it is said too", |d| d[0].says("This picture is downloading"));
    // It is there later.
    a.app().saver.write(Write::File(5, sample::photo("coffee").into()));
    a.app().saver.settle(Duration::from_secs(60));
    a.p.rt.state.images.came(5);
    until(&mut [&mut a], "it is shown", |d| !d[0].says("This picture"));
}
