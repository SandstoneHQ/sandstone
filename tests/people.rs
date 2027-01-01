//! An account and sharing, done by pressing and typing, with the real server.
mod common;
#[path = "common/server.rs"]
mod server;

use common::*;
use rune::Key;
use sandstone::account::Step;
use sandstone::doc::{Data, Kind};
use sandstone::over::Over;
use sandstone::popup::Menu;
use sandstone::store::Sqlite;
use sandstone::sync::line::Now;
use sandstone::sync::wire::{Level, Role};
use sandstone::{app::App, sample};
use server::*;

fn with(titles: &[&str]) -> App {
    let notes = titles.iter().map(|t| vec![Data::new(Kind::Title, *t), text("words")]).collect();
    App::new(Box::new(filled(Sqlite::in_memory().unwrap(), notes)))
}

fn step(d: &Device) -> Option<Step> {
    if let Some(Over::Account(a)) = &d.app().over { Some(a.step) } else { None }
}

fn wrong(d: &Device) -> Option<String> {
    match (&d.app().over, &d.app().menu) {
        (Some(Over::Account(a)), _) => a.wrong.clone(),
        (Some(Over::People(x)), _) | (_, Some(Menu::Share { x, .. })) => x.wrong.clone(),
        _ => None,
    }
}

fn there(d: &Device, key: &str) -> bool {
    d.p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn click(d: &mut Device, key: &str) {
    until(&mut [d], key, |d| there(d[0], key));
    d.p.click(key);
}

fn id(d: &Device) -> i64 {
    d.app().me().unwrap().id
}

fn named(d: &Device, title: &str) -> u64 {
    d.app().notes.iter().find(|h| h.title == title).unwrap_or_else(|| panic!("no {title}")).id
}

/// Ana and Bo, who have Plus. Ana has a space called Studio with one note in it.
fn two(s: &Server) -> (Device, Device, u64) {
    let (ana, bo) = (s.pays("ana@example.com"), s.pays("bo@example.com"));
    let (mut a, mut b) = (Device::of(s, with(&["Ours", "Mine"])), Device::of(s, with(&["Own"])));
    a.sign_in(&ana);
    b.sign_in(&bo);
    let studio = a.p.rt.state.add_space("Studio");
    let ours = named(&a, "Ours");
    a.p.rt.update(move |s, tx| s.move_note_to(ours, Some(studio), None, tx));
    until(&mut [&mut a, &mut b], "both are done", |d| d.iter().all(|d| d.done()));
    (a, b, studio)
}

fn invites(d: &Device) -> usize {
    d.app().me().unwrap().invites.len()
}

#[test]
fn signing_in_by_typing_and_paying() {
    let Some(s) = Server::start("typing") else { return };
    let mut a = Device::of(&s, with(&["Waits"]));
    a.step();
    assert!(a.says("Saved") && !a.says("Synced"));
    a.p.click("sync-state");
    assert!(a.says("Saved on this device"));
    a.p.click("m-account");
    assert_eq!(step(&a), Some(Step::Email));
    assert!(a.says("The note on this device is added to your account"));
    a.p.wait(0.1);
    a.p.typed("ana.k@example\n");
    assert_eq!(wrong(&a).as_deref(), Some("Type your whole email address"));
    a.p.typed(".com\n");
    until(&mut [&mut a], "the code is asked for", |d| step(d[0]) == Some(Step::Code));
    assert!(a.says("ana.k@example.com"));
    let code = s.code("ana.k@example.com");
    let other = if code == "111111" { "222222" } else { "111111" };
    a.p.wait(0.1);
    // The sixth digit is enough, and one that is wrong can be typed over.
    a.p.typed(other);
    until(&mut [&mut a], "it says that it is wrong", |d| wrong(d[0]).is_some());
    a.p.typed(&code);
    until(&mut [&mut a], "the name is asked for", |d| step(d[0]) == Some(Step::Name));
    a.p.wait(0.1);
    if let Some(Over::Account(x)) = &a.app().over {
        assert_eq!(x.edit.text.to_string(), "Ana", "the start of the address is there to be typed over");
    }
    a.p.typed("Ana Kos\n");
    until(&mut [&mut a], "the account is shown", |d| step(d[0]) == Some(Step::Home) && d[0].says("Ana Kos") && d[0].says("This device"));
    assert!(a.says("Get Plus") && a.says("$5 a month + VAT") && a.says("Saved"));
    // Nobody has to pay to go on.
    a.p.click("account-free");
    assert!(a.app().over.is_none() && !a.app().me().unwrap().plus);
    a.p.rt.update(sandstone::account::open);
    until(&mut [&mut a], "the account is there again", |d| d[0].says("Get Plus"));
    // To Polar, back without paying, and then with.
    a.p.click("account-pay");
    until(&mut [&mut a], "it waits for the payment", |d| d[0].says("Finish in your browser"));
    a.p.click("account-check");
    until(&mut [&mut a], "nothing has arrived", |d| wrong(d[0]).is_some_and(|w| w.contains("Nothing has arrived yet")));
    s.buy();
    a.p.click("account-check");
    until(&mut [&mut a], "it has Plus, and the notes go", |d| d[0].says("You have Plus") && d[0].done());
    assert!(!a.says("Finish in your browser") && a.says("The next payment is") && wrong(&a).is_none());
    a.p.key(Key::Escape);
    assert!(a.app().over.is_none());
    until(&mut [&mut a], "the foot says so", |d| d[0].says("Synced"));
    // The payment also arrives when nobody presses anything.
    let mut b = Device::of(&s, with(&["Mine"]));
    b.sign_in(&s.enter("bo@example.com"));
    // The small window at the foot says that the notes are safe, and its button goes there at once.
    click(&mut b, "sync-state");
    assert!(b.says("Saved on this device") && b.says("Sandstone Plus") && b.says("$5 a month + VAT") && !b.says("Not syncing"));
    click(&mut b, "m-plus");
    until(&mut [&mut b], "it waits", |d| d[0].says("Finish in your browser"));
    b.p.wait(5.2);
    until(&mut [&mut b], "it has Plus by itself", |d| d[0].app().me().unwrap().plus);
    // Whoever had it and has it no more is told, because something stopped.
    b.p.rt.update(|s, _| {
        let kept = s.sync.me.clone();
        let me = s.sync.me.as_mut().unwrap();
        (me.plus, me.until) = (false, 1);
        me.spaces.iter_mut().for_each(|x| x.open = false);
        let st = sandstone::account::state(s);
        assert!(st.words == "Not syncing" && st.long.starts_with("Your Plus has ended") && !st.wrong);
        s.sync.me = kept;
    });
}

#[test]
fn devices_and_signing_out() {
    let Some(s) = Server::start("devices") else { return };
    let ana = s.pays("ana@example.com");
    let (mut a, mut b) = (Device::of(&s, with(&["Kept"])), Device::new(&s));
    a.sign_in(&ana);
    b.sign_in(&s.again("ana@example.com"));
    same(&mut [&mut a, &mut b]);
    a.p.rt.update(sandstone::account::open);
    let other = |a: &Device| a.app().sync.devices.iter().find(|d| !d.this).map(|d| d.id);
    until(&mut [&mut a], "both are listed", |d| other(d[0]).is_some());
    let key = format!("device{:x}", other(&a).unwrap());
    click(&mut a, &key);
    until(&mut [&mut a, &mut b], "the other one is out", |d| d[1].app().me().is_none());
    assert!(b.says("This device was signed out") && b.app().notes.len() == 1);
    until(&mut [&mut a], "it is out of the list", |d| other(d[0]).is_none());
    a.p.wait(0.1);
    assert!(a.says("is signed out. Notes already on it stay there, but no new ones arrive"));
    // A name can be changed, and then this one goes too.
    a.p.click("account-name");
    a.p.wait(0.1);
    a.p.typed("Ana\n");
    until(&mut [&mut a], "it is changed", |d| d[0].app().me().is_some_and(|m| m.name == "Ana") && step(d[0]) == Some(Step::Home));
    // Nobody has kept the recovery key, so it is shown first.
    a.p.click("account-out");
    until(&mut [&mut a], "it shows the key", |d| d[0].says("I saved it, sign out"));
    a.p.click("safe-without");
    assert!(a.app().over.is_none() && a.app().me().is_none());
    assert!(a.says("Signed out. Your notes are still on this device") && a.app().notes.len() == 1);
    a.p.wait(0.2);
    assert!(a.says("Saved"));
}

#[test]
fn deleting_the_account() {
    let Some(s) = Server::start("delete") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, with(&["Kept"]));
    a.sign_in(&ana);
    until(&mut [&mut a], "it is sent", |d| d[0].done());
    a.p.rt.update(sandstone::account::open);
    click(&mut a, "account-delete");
    a.p.wait(0.1);
    a.p.typed("bo@example.com\n");
    until(&mut [&mut a], "that is another address", |d| wrong(d[0]).is_some());
    assert!(a.app().me().is_some());
    a.p.click("account-back");
    assert_eq!(step(&a), Some(Step::Home));
    click(&mut a, "account-delete");
    a.p.wait(0.1);
    a.p.typed("ana@example.com\n");
    until(&mut [&mut a], "they would still be charged", |d| wrong(d[0]).is_some_and(|w| w.starts_with("End your subscription first")));
    s.sql("UPDATE users SET ends = plus_until");
    a.p.key(Key::Enter);
    until(&mut [&mut a], "it is gone", |d| d[0].app().me().is_none());
    assert!(a.says("Your account is deleted") && a.app().notes.len() == 1);
    let n = s.sql("SELECT (SELECT count(*) FROM users) + (SELECT count(*) FROM items)");
    assert_eq!(n, "0", "nothing of theirs is left there");
}

#[test]
fn what_the_foot_says() {
    let Some(mut s) = Server::start("foot") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, with(&["Here"]));
    a.sign_in(&ana);
    until(&mut [&mut a], "it is synced", |d| d[0].done() && d[0].says("Synced"));
    s.down();
    until(&mut [&mut a], "it noticed", |d| d[0].app().sync.now == Now::Offline);
    assert!(!a.says("Offline"), "a moment without a connection is nothing to tell");
    a.p.wait(3.2);
    assert!(a.says("Offline"));
    a.p.click("sync-state");
    assert!(a.says("You are offline") && a.says("Keep writing"));
    a.p.key(Key::Escape);
    s.back();
    until(&mut [&mut a], "it is back", |d| d[0].app().sync.now == Now::Here && d[0].says("Synced"));
}

#[test]
fn inviting_into_a_space_and_out_again() {
    let Some(s) = Server::start("invite") else { return };
    let (mut a, mut b, studio) = two(&s);
    a.p.rt.update(move |s, tx| sandstone::share::open_people(s, studio, tx));
    a.p.wait(0.1);
    a.p.typed("nobody\n");
    assert_eq!(wrong(&a).as_deref(), Some("Type their email address"));
    a.p.ctrl('a');
    a.p.typed("bo@example.com\n");
    until(&mut [&mut a, &mut b], "both know", |d| d[0].says("Invited") && invites(d[1]) == 1);
    assert!(a.says("bo@example.com is invited") && b.says("Invites you to Studio"));
    // It is taken back, and sent again.
    let sent = if let Some(Over::People(x)) = &a.app().over { x.sent[0].id } else { panic!() };
    click(&mut a, &format!("take-back{sent:x}"));
    until(&mut [&mut a, &mut b], "it is gone for both", |d| invites(d[1]) == 0 && !d[0].says("Invited"));
    a.p.rt.update(|_, tx| tx.focus("share-who", false));
    a.p.wait(0.1);
    a.p.typed("bo@example.com\n");
    until(&mut [&mut a, &mut b], "it is there again", |d| invites(d[1]) == 1);
    let i = b.app().me().unwrap().invites[0].id;
    click(&mut b, &format!("join{i:x}"));
    // Bo is shown the new space with what is in it.
    until(&mut [&mut a, &mut b], "Bo is in", |d| d[1].app().within == sandstone::spaces::Within::Only(Some(studio)) && d[1].says("Ours") && d[0].app().others_in(Some(studio)) == 1);
    assert!(b.says("You are in Studio"));
    // Ana makes Bo the owner, and Bo takes Ana out.
    let (ana, bo) = (id(&a), id(&b));
    click(&mut a, &format!("choices{bo:x}"));
    click(&mut a, "person-give");
    let role = |d: &Device| d.app().shared(Some(studio)).map(|x| x.role);
    until(&mut [&mut a, &mut b], "it is Bo\u{2019}s", |d| role(d[0]) == Some(Role::Member) && role(d[1]) == Some(Role::Owner) && d[0].says("Studio belongs to") && d[0].says("Leave Studio"));
    b.p.rt.update(move |s, tx| sandstone::share::open_people(s, studio, tx));
    click(&mut b, &format!("choices{ana:x}"));
    click(&mut b, "person-remove");
    until(&mut [&mut a, &mut b], "Ana is out", |d| d[0].app().spaces.is_empty() && d[1].app().others_in(Some(studio)) == 0);
    assert_eq!(a.app().notes.len(), 1);
    assert!(b.app().notes.iter().any(|h| h.title == "Ours"));
}

/// Everybody of a list at once. Two addresses in the field were one that doesn't exist.
#[test]
fn several_are_invited_at_once() {
    let Some(s) = Server::start("several") else { return };
    let (mut a, _b, studio) = two(&s);
    a.p.rt.update(move |s, tx| sandstone::share::open_people(s, studio as u64, tx));
    a.p.wait(0.2);
    a.p.rt.update(|_, tx| tx.focus("share-who", false));
    a.p.wait(0.1);
    a.p.paste("Bo <bo@example.com>,\ncy@example.com; DI@example.com\ncy@example.com");
    a.p.key(rune::Key::Enter);
    let sent = |d: &Device| if let Some(Over::People(x)) = &d.app().over { let mut all: Vec<String> = x.sent.iter().map(|i| i.email.clone()).collect(); all.sort(); all } else { panic!("the window is gone") };
    until(&mut [&mut a], "all three are invited", |d| sent(d[0]) == ["bo@example.com", "cy@example.com", "di@example.com"]);
    assert!(a.says("3 people are invited"));
    // One that can't be: it says which, and that one and those after it are still in the field.
    a.p.typed("eve@example.com ana@example.com fay@example.com\n");
    until(&mut [&mut a], "it says what is wrong", |d| wrong(d[0]).is_some());
    let Some(Over::People(x)) = &a.app().over else { panic!() };
    assert!(wrong(&a).unwrap().starts_with("ana@example.com: "), "{:?}", wrong(&a));
    assert_eq!(x.edit.text.as_str(), "ana@example.com, fay@example.com");
    until(&mut [&mut a], "the first of them is", |d| sent(d[0]).contains(&"eve@example.com".into()));
}

#[test]
fn leaving_a_space() {
    let Some(s) = Server::start("leave") else { return };
    let (mut a, mut b, studio) = two(&s);
    a.invites(server::What::Space(studio as u64), server::Level::Edit, "bo@example.com");
    until(&mut [&mut a, &mut b], "it is there", |d| invites(d[1]) == 1);
    let i = b.app().me().unwrap().invites[0].id;
    click(&mut b, &format!("join{i:x}"));
    until(&mut [&mut a, &mut b], "Bo is in, and the space is open", |d| d[1].app().spaces.first().is_some_and(|x| d[1].app().within == sandstone::spaces::Within::Only(Some(x.id))));
    b.p.wait(0.2);
    b.p.click("space");
    assert!(b.says("2 people") && !there(&b, "m-rename"), "only its owner names it");
    b.p.click("m-leave");
    until(&mut [&mut a, &mut b], "Bo left", |d| d[1].app().spaces.is_empty() && d[0].app().others_in(Some(studio)) == 0);
    assert!(b.says("You left Studio") && b.app().notes.len() == 1);
}

#[test]
fn sharing_one_note() {
    let Some(s) = Server::start("one") else { return };
    let (mut a, mut b, _) = two(&s);
    let mine = named(&a, "Mine");
    a.p.rt.state.open_note(mine);
    until(&mut [&mut a], "it is open", |d| d[0].app().open.as_ref().is_some_and(|h| h.id == mine));
    a.p.wait(0.1);
    a.p.click("share");
    assert!(a.says("Share this note") && a.says("Owner"));
    a.p.wait(0.1);
    a.p.click("share-read");
    a.p.rt.update(|_, tx| tx.focus("share-who", false));
    a.p.wait(0.1);
    a.p.typed("bo@example.com\n");
    until(&mut [&mut a, &mut b], "Bo knows", |d| invites(d[1]) == 1);
    assert!(b.says("Invites you to the note Mine, to read"));
    let i = b.app().me().unwrap().invites[0].id;
    click(&mut b, &format!("join{i:x}"));
    let level = |d: &Device| d.app().notes.iter().find(|h| h.id == mine).map(|h| d.app().allowed(h.id, h.space, h.folder));
    until(&mut [&mut a, &mut b], "Bo can read it", |d| level(d[1]) == Some(Level::Read) && d[0].app().is_shared(mine, None, None));
    assert!(b.says("Mine is shared with you now"));
    until(&mut [&mut a, &mut b], "it has a place of its own", |d| d[1].app().spaces.iter().any(|x| x.name == "From ana"));
    // Now Bo may write, and then not even read.
    let bo = id(&b);
    click(&mut a, &format!("choices{bo:x}"));
    click(&mut a, "person-edit");
    until(&mut [&mut a, &mut b], "Bo can write in it", |d| level(d[1]) == Some(Level::Edit));
    click(&mut a, "person-remove");
    until(&mut [&mut a, &mut b], "it is gone from Bo", |d| level(d[1]).is_none() && d[1].app().notes.len() == 1);
    assert!(a.says("can\u{2019}t open this any more"));
    // Who said no to an invitation isn't asked again.
    a.p.rt.update(|_, tx| tx.focus("share-who", false));
    a.p.wait(0.1);
    a.p.typed("bo@example.com\n");
    until(&mut [&mut a, &mut b], "Bo is asked again", |d| invites(d[1]) == 1);
    let i = b.app().me().unwrap().invites[0].id;
    click(&mut b, &format!("decline{i:x}"));
    assert_eq!(invites(&b), 0);
    until(&mut [&mut b], "the server knows", |d| d[0].ask("GET", "/me", None).unwrap().get("invites").and_then(|x| x.as_array()).is_none_or(|x| x.is_empty()));
}

#[test]
fn sharing_without_an_account_or_plus() {
    let Some(s) = Server::start("without") else { return };
    let mut a = Device::of(&s, with(&["Mine"]));
    a.p.rt.state.open_note(named(&a, "Mine"));
    until(&mut [&mut a], "it is open", |d| there(d[0], "share"));
    a.p.wait(0.1);
    a.p.click("share");
    assert!(a.says("Sign in to share this") && !there(&a, "share-who"));
    a.p.click("share-account");
    assert_eq!(step(&a), Some(Step::Email));
    a.p.key(Key::Escape);
    a.sign_in(&s.enter("ana@example.com"));
    a.p.wait(0.1);
    a.p.click("share");
    assert!(a.says("Sharing is part of Plus") && !there(&a, "share-who"));
    // And without a server there is nothing about any of this.
    let mut p = Page::new(sample::app());
    p.rt.state.sync.place = None;
    p.rt.invalidate();
    p.frames(2);
    assert!(p.rt.find("share").is_none());
    p.click("sync-state");
    assert!(p.rt.find("m-account").is_none() && p.rt.elements().iter().any(|e| e.text.as_deref() == Some("Saved on this device")));
}

type Try = fn(&mut App, u64, &mut rune::Tx);

/// Ana as a guest in the folder of Vesna's space where the note Design brief is.
fn guest(level: Level) -> Page {
    let mut app = sample::app();
    sample::guest(&mut app, level);
    let mut p = Page::new(app);
    p.frames(3);
    p
}

fn toast(p: &Page) -> String {
    p.rt.state.toast.as_ref().map(|t| t.words.clone()).unwrap_or_default()
}

#[test]
fn nothing_changes_for_who_may_only_read() {
    for level in [Level::Read, Level::Comment] {
        let mut p = guest(level);
        let s = &p.rt.state;
        let (id, folder) = (s.open.as_ref().unwrap().id, s.open.as_ref().unwrap().folder.unwrap());
        assert!(s.locked());
        let head = s.note(id).unwrap().clone();
        let words = p.body();
        assert!(p.rt.elements().iter().any(|e| e.text.as_deref() == Some(sandstone::share::can(level))), "the bar says what they may do");
        assert!(p.rt.find("add-detail").is_none());
        // Typing, pasting, ticking and everything with keys.
        let (x, y) = p.point(2, 3);
        p.rt.pointer_down(x, y);
        p.rt.pointer_up(x, y);
        p.frames(2);
        p.typed("no").key(Key::Backspace).key(Key::Enter);
        p.ctrl('b').ctrl('x').ctrl('v').ctrl('z');
        assert_eq!(p.body(), words);
        let tick = p.rt.state.doc.blocks().iter().find(|b| matches!(b.kind, Kind::Todo { .. })).map(|b| format!("t{:x}", b.id)).unwrap();
        p.click(&tick);
        assert_eq!((p.body(), toast(&p).as_str()), (words.clone(), "You can only read this"));
        // From the menus and from elsewhere.
        let all: [Try; 6] = [|s, id, tx| s.trash(id, tx), |s, id, _| s.pin(id), |s, id, tx| s.move_note(id, None, tx), |s, id, _| s.set_date(id, None), |s, id, _| { s.add_tag(id, "x"); }, |s, id, tx| s.set_status(id, Some("doing".into()), tx)];
        for f in all {
            p.rt.state.toast = None;
            p.rt.update(move |s, tx| f(s, id, tx));
            p.frames(2);
            assert_eq!((p.rt.state.note(id), toast(&p).as_str()), (Some(&head), "You can only read this"));
            assert_eq!(p.rt.state.open.as_ref().map(|h| h.id), Some(id));
        }
        let all: [Try; 3] = [|s, id, tx| s.remove_folder(id, tx), |s, id, _| s.change_folder(id, |f| f.name = "Mine".into()), |s, id, tx| s.carry_folder(id, None, tx)];
        for f in all {
            let was = p.rt.state.folders.clone();
            p.rt.state.toast = None;
            p.rt.update(move |s, tx| f(s, folder, tx));
            p.frames(2);
            assert_eq!((&p.rt.state.folders, toast(&p).as_str()), (&was, "You can only read this"));
        }
        // It can be copied and looked through, and the keys that go elsewhere work.
        p.ctrl('a').ctrl('c');
        p.key(Key::Escape).key(Key::Escape);
        p.typed("gi");
        assert_eq!(p.rt.state.scope, sandstone::library::Scope::Inbox);
        // A new note goes to their own.
        p.rt.state.go(sandstone::library::Scope::Folder(folder));
        p.rt.update(|s, tx| s.new_note(tx));
        p.frames(2);
        assert_eq!(p.rt.state.open.as_ref().map(|h| (h.space, h.folder)), Some((None, None)));
        assert!(!p.rt.state.locked());
        p.typed("Mine");
        assert_eq!(p.rt.state.doc.title(), "Mine");
    }
}

#[test]
fn a_guest_who_may_edit_does() {
    let mut p = guest(Level::Edit);
    let (id, folder) = p.rt.state.open.as_ref().map(|h| (h.id, h.folder)).unwrap();
    assert!(!p.rt.state.locked() && p.rt.find("add-detail").is_some());
    p.rt.state.pin(id);
    // Also a new note in that folder, but the folder itself stays where its owner has it.
    p.rt.state.go(sandstone::library::Scope::Folder(folder.unwrap()));
    p.rt.update(|s, tx| s.new_note(tx));
    p.frames(2);
    assert_eq!(p.rt.state.open.as_ref().unwrap().folder, folder);
    p.rt.update(move |s, tx| s.remove_folder(folder.unwrap(), tx));
    p.frames(2);
    assert!(p.rt.state.folder(folder.unwrap()).is_some() && toast(&p) == "You can only read this");
    // And nothing goes beside it.
    let space = p.rt.state.note(id).unwrap().space;
    p.rt.update(move |s, tx| s.move_note_to(id, space, None, tx));
    assert_eq!(p.rt.state.note(id).unwrap().folder, folder);
}

/// What somebody was let into stays where its owner has it. The server keeps to that, so the app doesn't act as if it went.
#[test]
fn what_was_shared_stays_where_it_is() {
    let mut p = guest(Level::Edit);
    let (id, folder) = p.rt.state.open.as_ref().map(|h| (h.id, h.folder.unwrap())).unwrap();
    let inner = p.rt.state.add_folder("Inside", Some(folder));
    p.frames(2);
    let was = (p.rt.state.folders.clone(), p.rt.state.notes.clone());
    // The folder goes neither to their own notes nor into another folder.
    let mine = p.rt.state.add_folder_to("Mine", None, None);
    let all: [fn(&mut App, u64, u64, &mut rune::Tx); 3] = [|s, f, _, tx| s.carry_folder(f, None, tx), |s, f, mine, tx| s.move_folder_to(f, None, Some(mine), None, tx), |s, f, mine, tx| s.move_folders(&[f], None, Some(mine), None, tx)];
    for f in all {
        p.rt.state.toast = None;
        p.rt.update(move |s, tx| f(s, folder, mine, tx));
        p.frames(2);
        let now: Vec<_> = p.rt.state.folders.iter().filter(|f| f.id != mine).cloned().collect();
        assert_eq!((now, p.rt.state.notes.clone(), toast(&p).as_str()), (was.0.clone(), was.1.clone(), "You can only read this"));
    }
    // What is in it goes where they want it.
    p.rt.update(move |s, tx| s.move_folder_to(inner, None, Some(mine), None, tx));
    p.frames(2);
    assert_eq!(p.rt.state.folder(inner).map(|f| (f.space, f.parent)), Some((None, Some(mine))));
    // And back with Undo.
    p.rt.update(|s, tx| s.undo_toast(tx));
    p.frames(2);
    assert_eq!(p.rt.state.folder(inner).map(|f| f.parent), Some(Some(folder)));
    assert!(p.rt.state.folder(inner).unwrap().space.is_some());
    // Now only the note was shown to them. It can be written in, and it stays too.
    let x = p.rt.state.sync.me.as_mut().unwrap().spaces.iter_mut().find(|x| x.role == sandstone::sync::wire::Role::Guest).unwrap();
    x.lets = vec![sandstone::sync::wire::Let { item: id as i64, level: Level::Edit }];
    p.rt.state.notes.iter_mut().find(|h| h.id == id).unwrap().folder = None;
    p.rt.state.open.as_mut().unwrap().folder = None;
    assert!(!p.rt.state.locked());
    p.rt.state.toast = None;
    p.rt.update(move |s, tx| s.move_note_to(id, None, None, tx));
    p.frames(2);
    assert!(p.rt.state.note(id).unwrap().space.is_some() && toast(&p) == "You can only read this");
    // It can go to the Trash, which everybody sees, but not away for good.
    p.rt.update(move |s, tx| s.trash(id, tx));
    p.rt.update(move |s, tx| s.delete_for_good(Some(id), tx));
    p.frames(2);
    assert!(p.rt.state.note(id).is_some_and(|h| h.trashed.is_some()) && toast(&p) == "You can only read this");
}

/// Bo joins Ana's Studio.
fn join(a: &mut Device, b: &mut Device, studio: u64) {
    a.invites(server::What::Space(studio as u64), server::Level::Edit, "bo@example.com");
    until(&mut [&mut *a, &mut *b], "Bo is asked", |d| invites(d[1]) == 1);
    let i = b.app().me().unwrap().invites[0].id;
    b.joins(i);
    until(&mut [a, b], "Bo has the note", |d| d[1].app().notes.iter().any(|h| h.title == "Ours") && d.iter().all(|d| d.done()));
}

fn open(d: &mut Device, note: u64) {
    d.p.rt.state.open_note(note);
    until(&mut [d], "it is open", |d| d[0].app().open.as_ref().is_some_and(|h| h.id == note) && d[0].app().doc.len() > 1);
}

fn put(d: &mut Device, line: usize, from: usize, at: usize) {
    use sandstone::doc::{Pos, Sel};
    let id = d.app().doc.blocks()[line].id;
    d.p.rt.state.doc.select(Sel { anchor: Pos { id, at: from }, head: Pos { id, at } }, false);
    d.step();
}

/// Where the first other person is: the line and the letter.
fn caret(d: &Device) -> Option<(usize, usize)> {
    let p = d.app().beside.all.first()?.spot.as_ref()?;
    Some((d.app().doc.find(p.head.id)?, p.head.at))
}

#[test]
fn two_see_each_other_in_a_note() {
    let Some(s) = Server::start("beside") else { return };
    let (mut a, mut b, studio) = two(&s);
    join(&mut a, &mut b, studio);
    let ours = named(&a, "Ours");
    open(&mut a, ours);
    put(&mut a, 1, 5, 5);
    assert!(!there(&a, "beside"));
    open(&mut b, ours);
    let (ana, bo) = (id(&a), id(&b));
    // Who comes later sees at once who is here already, and where.
    until(&mut [&mut a, &mut b], "they see each other", |d| there(d[0], &format!("with{bo}")) && there(d[1], &format!("with{ana}")) && caret(d[1]) == Some((1, 5)));
    until(&mut [&mut a, &mut b], "the name is over the caret", |d| d[1].says("ana"));
    // The caret goes with what is typed, here and there.
    a.p.typed(" and more");
    until(&mut [&mut a, &mut b], "it moved with the words", |d| d[1].app().doc.blocks()[1].edit.text == "words and more" && caret(d[1]) == Some((1, 14)));
    put(&mut b, 1, 0, 0);
    b.p.typed("Some ");
    until(&mut [&mut a, &mut b], "both carets are right on both", |d| {
        d[0].app().doc.blocks()[1].edit.text == "Some words and more" && caret(d[0]) == Some((1, 5)) && caret(d[1]) == Some((1, 19))
    });
    // Words that somebody has selected.
    put(&mut a, 1, 5, 10);
    until(&mut [&mut a, &mut b], "the selection is there", |d| caret(d[1]) == Some((1, 10)));
    let marks = |d: &Device| { let s = d.app(); sandstone::beside::marks(s, s.theme(), 1, s.doc.blocks()[1].id).iter().map(|h| (h.start, h.end)).collect::<Vec<_>>() };
    assert_eq!(marks(&b), [(5, 10), (10, 10)]);
    // The name goes after a while, the caret stays.
    b.p.wait(6.0);
    assert!(!there(&b, "flag") && !b.p.rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("flag"))) && caret(&b).is_some());
    // Going to another note, and losing the connection.
    let mine = named(&a, "Mine");
    open(&mut a, mine);
    until(&mut [&mut a, &mut b], "Ana left", |d| !there(d[1], "beside") && d[0].app().beside.all.is_empty());
    open(&mut a, ours);
    until(&mut [&mut a, &mut b], "Ana is back", |d| there(d[1], "beside"));
    b.p.rt.update(|s, tx| s.new_note(tx));
    until(&mut [&mut a, &mut b], "Bo is somewhere else", |d| !there(d[0], "beside"));
}

#[test]
fn ones_own_other_device_is_there_too() {
    let Some(s) = Server::start("own") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, with(&["Ours"]));
    a.sign_in(&ana);
    until(&mut [&mut a], "it is on the server", |d| d[0].done());
    let mut b = Device::new(&s);
    let again = s.again("ana@example.com");
    s.sql("UPDATE devices SET name = 'Pixel 10' WHERE id = (SELECT max(id) FROM devices)");
    b.sign_in(&again);
    until(&mut [&mut a, &mut b], "it came", |d| d[1].app().notes.len() == 1);
    let ours = named(&a, "Ours");
    open(&mut a, ours);
    put(&mut a, 1, 5, 5);
    open(&mut b, ours);
    put(&mut b, 1, 0, 0);
    until(&mut [&mut a, &mut b], "each sees the other", |d| there(d[0], "beside") && caret(d[0]) == Some((1, 0)) && caret(d[1]) == Some((1, 5)));
    until(&mut [&mut a, &mut b], "with the name of the device", |d| d[0].says("Pixel 10"));
    assert!(!a.says("You"), "a device has a name of its own");
    b.p.typed("Some ");
    until(&mut [&mut a, &mut b], "the caret goes with the words", |d| d[0].app().doc.blocks()[1].edit.text == "Some words" && caret(d[0]) == Some((1, 5)) && caret(d[1]) == Some((1, 10)));
    // A line that was cut and is made again doesn't leave this device beside itself.
    b.p.rt.update(|s, tx| s.new_note(tx));
    until(&mut [&mut a, &mut b], "it went", |d| !there(d[0], "beside") && d[0].app().beside.all.is_empty());
}

#[test]
fn the_six_boxes_of_the_code() {
    let mut p = Page::new(with(&["Waits"]));
    let start = |p: &mut Page| {
        p.rt.update(|s, tx| {
            s.over = Some(Over::Account(Box::new(sandstone::account::Account::at(Step::Code, ""))));
            tx.focus_when_shown("account-field", false);
        });
        p.wait(0.2);
    };
    let code = |p: &Page| match &p.rt.state.over { Some(Over::Account(a)) => a.edit.text.to_string(), _ => String::new() };
    start(&mut p);
    // Only digits go in.
    p.typed("4a 8-2");
    assert_eq!(code(&p), "482");
    // In the middle, a digit takes the place of the one behind it once all are full.
    p.key(rune::Key::Backspace);
    p.typed("113");
    assert_eq!(code(&p), "48113");
    // Pasted the way an email has it.
    start(&mut p);
    p.paste("Your code is 482 113");
    assert_eq!(code(&p), "482113");
    // Pasted behind something that was typed before.
    start(&mut p);
    p.typed("12");
    p.paste("482113");
    assert_eq!(code(&p), "482113");
}

#[test]
fn who_only_reads_has_a_face_and_no_caret() {
    let Some(s) = Server::start("reader") else { return };
    let (mut a, mut b, _) = two(&s);
    let mine = named(&a, "Mine");
    a.invites(server::What::Note(mine), server::Level::Read, "bo@example.com");
    until(&mut [&mut a, &mut b], "Bo is asked", |d| invites(d[1]) == 1);
    let i = b.app().me().unwrap().invites[0].id;
    b.joins(i);
    until(&mut [&mut a, &mut b], "Bo has it", |d| d[1].app().notes.iter().any(|h| h.id == mine));
    open(&mut a, mine);
    open(&mut b, mine);
    put(&mut a, 1, 2, 2);
    until(&mut [&mut a, &mut b], "Bo sees where Ana is", |d| caret(d[1]) == Some((1, 2)) && there(d[0], "beside"));
    put(&mut b, 1, 3, 3);
    b.p.wait(0.3);
    assert_eq!(caret(&a), None);
    let bo = id(&b);
    a.p.click(&format!("with{bo}"));
    assert!(a.says("bo is reading"));
    // Nothing that is typed goes anywhere.
    b.p.typed("no");
    until(&mut [&mut a, &mut b], "all is quiet", |d| d.iter().all(|d| d.done()));
    assert!(a.app().doc.blocks()[1].edit.text == "words" && b.app().doc.blocks()[1].edit.text == "words");
}

#[test]
fn two_see_each_other_on_a_canvas() {
    use common::drawn;
    let Some(s) = Server::start("both-canvas") else { return };
    let (mut a, mut b, studio) = two(&s);
    join(&mut a, &mut b, studio);
    a.p.rt.state.enter(sandstone::spaces::Within::Only(Some(studio)));
    let page = sandstone::apps::Page::One(sandstone::apps::Id::Canvas);
    a.p.rt.update(move |s, tx| s.visit(page, tx));
    drawn::rest(&mut a.p);
    // The first card makes the first canvas of the space.
    a.p.typed("c");
    drawn::rest(&mut a.p);
    a.p.typed("Plan");
    let c = drawn::now(&a.p);
    until(&mut [&mut a, &mut b], "Bo has the canvas", |d| d[1].app().apps.canvas.all.iter().any(|x| x.id == c) && d[1].all().concat().contains("Plan"));
    b.p.rt.update(move |s, tx| s.visit(page, tx));
    b.p.rt.state.show_canvas(c);
    until(&mut [&mut a, &mut b], "Bo sees what Ana holds", |d| begins(d[1], "held") && there(d[0], "beside"));
    a.p.key(Key::Escape);
    drawn::rest(&mut a.p);
    a.p.key(Key::Escape);
    until(&mut [&mut a, &mut b], "and that it was let go", |d| !begins(d[1], "held"));
}

const PAGE: &str = "plug-canvas.sandstone-page:stage page";

fn shows(d: &mut Device, canvas: u64) {
    d.p.rt.update(move |s, tx| { s.visit(sandstone::apps::Page::One(sandstone::apps::Id::Canvas), tx); s.show_canvas(canvas) });
}

fn place(d: &Device, key: &str) -> Option<[f32; 4]> {
    d.p.rt.elements().iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).map(|e| e.rect)
}

fn begins(d: &Device, key: &str) -> bool {
    d.p.rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with(key)) && !e.exiting)
}

#[test]
fn two_work_together_on_a_canvas() {
    use sandstone::apps::canvas::{Hue, Thing, What};
    let Some(s) = Server::start("kit-canvas") else { return };
    let (mut a, mut b, studio) = two(&s);
    join(&mut a, &mut b, studio);
    a.p.rt.state.enter(sandstone::spaces::Within::Only(Some(studio)));
    let c = 4_000_001;
    let new = sandstone::apps::canvas::Canvas { id: c, name: "Plan".into(), space: Some(studio), pos: 1.0, ..Default::default() };
    a.p.rt.update(move |s, _| { s.saver.write(sandstone::store::Write::Canvas(new.clone())); s.apps.canvas.all.push(new) });
    let card = |id: u64, x: f32| Thing { id, pos: id as f64, what: What::Card { at: [x, 0.0], wide: 220.0, tall: None, words: format!("Card {id}"), hue: Hue::Yellow } };
    let all = vec![card(1, 0.0), card(2, 400.0), Thing { id: 3, pos: 3.0, what: What::Arrow { from: 1, to: 2, words: String::new(), dash: false, both: false } }];
    a.p.rt.update(move |s, tx| { sandstone::agents::ops::apply(s, &[sandstone::agents::ops::Op::Things { canvas: c, was: vec![], now: all }], Default::default(), true, tx).ok().unwrap(); });
    until(&mut [&mut a, &mut b], "Bo has the canvas", |d| d[1].app().apps.canvas.all.iter().any(|x| x.id == c) && d.iter().all(|d| d.done()));
    let there_at = |d: &Device, id: u64| match &d.p.rt.state.saver.hand().things(c).unwrap().iter().find(|t| t.id == id)?.what { What::Card { at, .. } => Some(*at), _ => None };
    until(&mut [&mut b], "with what is on it", |d| there_at(d[0], 2).is_some());
    shows(&mut a, c);
    shows(&mut b, c);
    let key = |id: u64| format!("{PAGE} {:x}", sandstone::plug::num(&format!("{id:x}")));
    let (one, two) = (key(1), key(2));
    until(&mut [&mut a, &mut b], "both have it open and see each other", |d| d.iter().all(|d| place(d, &one).is_some() && there(d, "beside")));
    let (ana, bo) = (id(&a), id(&b));

    // The pointer of one is on the page of the other, at the same place of the canvas.
    let r = place(&a, &two).unwrap();
    a.p.rt.pointer_move(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
    until(&mut [&mut a, &mut b], "Bo sees where Ana points", |d| begins(d[1], "pointer") && d[1].app().beside.all[0].point.is_some_and(|p| (p[0] - 510.0).abs() < 2.0));
    assert!(!begins(&a, "pointer"), "nobody sees their own");

    // What one moves, the other sees while it is moved, and it stays there when it is let go.
    let (from, had) = (place(&a, &one).unwrap(), place(&b, &one).unwrap());
    let (x, y) = (from[0] + 20.0, from[1] + 20.0);
    a.p.rt.pointer_move(x, y);
    a.p.rt.pointer_down(x, y);
    for i in 1..=10 { a.p.rt.pointer_move(x + 3.0 * i as f32, y + 12.0 * i as f32); a.step(); b.step(); }
    // How far it is on a screen, as points of the canvas.
    let far = |d: &Device, from: [f32; 4]| place(d, &one).map(|r| [(r[0] - from[0]) * 220.0 / r[2], (r[1] - from[1]) * 220.0 / r[2]]).unwrap();
    let same = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 2.0 && (a[1] - b[1]).abs() < 2.0;
    until(&mut [&mut a, &mut b], "it moves with Ana\u{2019}s hand", |d| far(d[0], from)[1] > 50.0 && same(far(d[0], from), far(d[1], had)));
    assert_eq!(there_at(&b, 1), Some([0.0, 0.0]), "though nothing is written yet");
    assert!(begins(&b, "held1"), "with her name on it");
    let held = place(&b, &one).unwrap();
    a.p.rt.pointer_up(x + 30.0, y + 120.0);
    let jump = std::cell::Cell::new(0.0_f32);
    until(&mut [&mut a, &mut b], "it is written on both", |d| {
        let r = place(d[1], &one).unwrap();
        jump.set(jump.get().max((r[1] - held[1]).abs()).max((r[0] - held[0]).abs()));
        there_at(d[1], 1).is_some_and(|p| p[1] > 60.0) && d[1].app().stage_of_test().is_none_or(|l| l.afar == 0)
    });
    assert!(jump.get() < 3.0, "it jumped by {}", jump.get());
    // And once more at once, before the first is there.
    let before = place(&b, &one).unwrap();
    for i in 1..=2 {
        let r = place(&a, &one).unwrap();
        let (x, y) = (r[0] + 20.0, r[1] + 20.0);
        a.p.rt.pointer_move(x, y);
        a.p.rt.pointer_down(x, y);
        for k in 1..=4 { a.p.rt.pointer_move(x, y - 10.0 * k as f32); a.step(); b.step(); }
        a.p.rt.pointer_up(x, y - 40.0);
        assert!(i > 0);
    }
    let scale = had[2] / from[2];
    let least = std::cell::Cell::new(f32::MAX);
    until(&mut [&mut a, &mut b], "both moves are there", |d| {
        least.set(least.get().min(place(d[1], &one).unwrap()[1]));
        (place(d[1], &one).unwrap()[1] - before[1] + 80.0 * scale).abs() < 9.0 && d.iter().all(|d| d.done()) && d[1].app().stage_of_test().is_none_or(|l| l.afar == 0)
    });
    assert!(before[1] - 80.0 * scale - least.get() < 9.0, "it went too far on the way");

    // Bo goes to where Ana is, and stays with her.
    b.p.click(&format!("with{ana}"));
    until(&mut [&mut a, &mut b], "Bo follows Ana", |d| there(d[1], "follow-stop") && d[1].says("Following ana"));
    let page = place(&a, &format!("{PAGE} page")).unwrap();
    for _ in 0..12 { a.p.rt.wheel_event(rune::WheelEvent::new(-6.0, -30.0).precise(true).at(page[0] + 300.0, page[1] + 200.0)); a.step(); }
    let look = |d: &Device| { let (r, p) = (place(d, &two), place(d, &format!("{PAGE} page")).unwrap()); r.map(|r| (r[0] - p[0], r[1] - p[1])) };
    until(&mut [&mut a, &mut b], "and sees what she sees", |d| match (look(d[0]), look(d[1])) { (Some(a), Some(b)) => (a.0 - b.0).abs() < 3.0 && (a.1 - b.1).abs() < 3.0, (None, None) => true, _ => false });
    // Two who follow each other stay where they are.
    a.p.click(&format!("with{bo}"));
    for _ in 0..40 { a.step(); b.step(); }
    let was = look(&b);
    for _ in 0..90 { a.step(); b.step(); }
    let (now, was) = (look(&b).expect("still there"), was.expect("there before"));
    assert!((now.0 - was.0).abs() < 1.0 && (now.1 - was.1).abs() < 1.0, "{was:?} to {now:?}");
    b.p.click("follow-stop");
    a.p.click("follow-stop");
    until(&mut [&mut a, &mut b], "nobody follows anybody", |d| d.iter().all(|d| !there(d, "follow-stop")));

    // A comment on a card, which the other can open and answer.
    b.p.click(&format!("{PAGE} fit"));
    b.p.wait(0.3);
    b.p.click(&two);
    click(&mut b, "cv-comment");
    until(&mut [&mut b], "it can be written", |d| there(d[0], "say"));
    b.p.wait(0.3);
    b.p.typed("Is this right?");
    b.p.click("say-send");
    a.p.click(&format!("{PAGE} fit"));
    until(&mut [&mut a, &mut b], "Ana sees that there is one", |d| begins(d[0], "remark") && there(d[0], "remarks-open"));
    let mark = a.p.rt.elements().iter().filter_map(|e| e.key.clone()).find(|k| k.starts_with("remark") && k != "remarks-open").unwrap();
    a.p.click(&mark);
    until(&mut [&mut a, &mut b], "and what it says", |d| d[0].says("Is this right?"));

    // Whoever goes takes their pointer and everything with them.
    a.p.rt.update(|s, tx| s.visit(sandstone::apps::Page::Apps, tx));
    until(&mut [&mut a, &mut b], "Ana left", |d| !there(d[1], "beside") && !begins(d[1], "pointer") && !begins(d[1], "held"));
}

/// Three at once, and what Cy does takes a third of a second to the server and as long back, as on a bad phone line.
#[test]
fn three_on_one_canvas_with_one_far_away() {
    use sandstone::apps::canvas::{Canvas, Hue, Thing, What};
    use std::time::{Duration, Instant};
    let Some(s) = Server::start("three-canvas") else { return };
    let (mut a, mut b, studio) = two(&s);
    join(&mut a, &mut b, studio);
    let cy = s.pays("cy@example.com");
    let mut c = Device::at(&server::slow(&s.url, Duration::from_millis(300)), with(&["Away"]));
    c.sign_in(&cy);
    a.invites(server::What::Space(studio as u64), server::Level::Edit, "cy@example.com");
    until(&mut [&mut a, &mut c], "Cy is asked", |d| invites(d[1]) == 1);
    let i = c.app().me().unwrap().invites[0].id;
    c.joins(i);
    let plan = 4_000_002;
    let new = Canvas { id: plan, name: "Plan".into(), space: Some(studio), pos: 1.0, ..Default::default() };
    a.p.rt.state.enter(sandstone::spaces::Within::Only(Some(studio)));
    a.p.rt.update(move |s, _| { s.saver.write(sandstone::store::Write::Canvas(new.clone())); s.apps.canvas.all.push(new) });
    let card = |id: u64, y: f32| Thing { id, pos: id as f64, what: What::Card { at: [0.0, y], wide: 220.0, tall: None, words: format!("Card {id}"), hue: Hue::Yellow } };
    let all = vec![card(1, 0.0), card(2, 200.0), card(3, 400.0), card(4, 600.0), Thing { id: 9, pos: 9.0, what: What::Arrow { from: 3, to: 4, words: String::new(), dash: false, both: false } }];
    a.p.rt.update(move |s, tx| { sandstone::agents::ops::apply(s, &[sandstone::agents::ops::Op::Things { canvas: plan, was: vec![], now: all }], Default::default(), true, tx).ok().unwrap(); });
    let of = |d: &Device, id: u64| d.p.rt.state.saver.hand().things(plan).unwrap().iter().find(|t| t.id == id).and_then(Thing::at);
    until(&mut [&mut a, &mut b, &mut c], "all have the canvas", |d| d.iter().all(|d| of(d, 4).is_some()));
    for d in [&mut a, &mut b, &mut c] { shows(d, plan) }
    let key = |id: u64| format!("{PAGE} {:x}", sandstone::plug::num(&format!("{id:x}")));

    // From here on a second is a second.
    let go = |d: &mut [&mut Device], what: &str, f: &dyn Fn(&[&mut Device]) -> bool| {
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            let t = Instant::now();
            d.iter_mut().for_each(|d| d.step());
            if f(d) { return }
            assert!(Instant::now() < end, "waited too long until {what}: {:#?}", d.iter().map(|d| {
                let (l, t) = (d.app().stage_of_test(), d.p.rt.state.saver.hand().things(plan).unwrap());
                (t.iter().map(|t| (t.id, t.at())).collect::<Vec<_>>(), d.done(), l.map(|l| (l.afar, l.rects.clone())))
            }).collect::<Vec<_>>());
            std::thread::sleep(Duration::from_millis(16).saturating_sub(t.elapsed()));
        }
    };
    let alike = |d: &[&mut Device]| d.iter().all(|x| x.done() && x.app().stage_of_test().is_some_and(|l| l.afar == 0)) && d.windows(2).all(|w| w[0].all().iter().filter(|x| x.starts_with("canvas")).eq(w[1].all().iter().filter(|x| x.starts_with("canvas"))))
        // What is on the screen is what is on the canvas.
        && d.iter().all(|x| { let l = x.app().stage_of_test().unwrap(); (1..=4).all(|i| of(x, i).is_none_or(|p| l.rects.get(&i).is_some_and(|r| (r[0] - p[0]).abs() < 0.6 && (r[1] - p[1]).abs() < 0.6))) });
    go(&mut [&mut a, &mut b, &mut c], "each sees the two others", &|d| d.iter().all(|d| place(d, &key(1)).is_some() && d.app().beside.all.len() == 2));

    // Each moves a card of their own, all at once. Nobody sees any of them go back.
    let mid = |d: &Device, id: u64| { let r = place(d, &key(id)).unwrap(); (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0) };
    let seen = |d: &Device, id: u64| d.app().stage_of_test().unwrap().rects[&id][0];
    let mut far = vec![[0.0_f32; 4]; 3];
    let mut back = 0.0_f32;
    let mut look = |d: &[&mut Device]| for (n, d) in d.iter().enumerate() { for id in 1..=3 { let x = seen(d, id); back = back.max(far[n][id as usize] - x); far[n][id as usize] = far[n][id as usize].max(x); } };
    let from: Vec<_> = [(&a, 1), (&b, 2), (&c, 3)].map(|(d, id)| mid(d, id)).to_vec();
    let mut all = [&mut a, &mut b, &mut c];
    for (d, q) in all.iter_mut().zip(&from) { d.p.rt.pointer_move(q.0, q.1); d.p.rt.pointer_down(q.0, q.1) }
    for i in 1..=60 {
        for (d, q) in all.iter_mut().zip(&from) { d.p.rt.pointer_move(q.0 + i as f32 * 2.0, q.1); d.step() }
        std::thread::sleep(Duration::from_millis(14));
        look(&all);
    }
    for (d, q) in all.iter_mut().zip(&from) { d.p.rt.pointer_up(q.0 + 120.0, q.1) }
    let looks = std::cell::RefCell::new(look);
    go(&mut all, "all three moves are there for all three", &|d| { looks.borrow_mut()(d); alike(d) && (1..=3).all(|i| of(d[0], i).unwrap()[0] > 80.0) });
    drop(looks);
    assert!(back < 3.0, "one went back by {back}");

    // All three move the same card, each to another place. It ends in one place, the same for all.
    let from: Vec<_> = all.iter().map(|d| mid(d, 4)).collect();
    for (d, q) in all.iter_mut().zip(&from) { d.p.rt.pointer_move(q.0, q.1); d.p.rt.pointer_down(q.0, q.1) }
    for i in 1..=30 {
        for (n, (d, q)) in all.iter_mut().zip(&from).enumerate() { d.p.rt.pointer_move(q.0 + i as f32 * (n as f32 + 1.0), q.1 + i as f32 * 2.0); d.step() }
        std::thread::sleep(Duration::from_millis(14));
    }
    for (n, (d, q)) in all.iter_mut().zip(&from).enumerate() { d.p.rt.pointer_up(q.0 + 30.0 * (n as f32 + 1.0), q.1 + 60.0); d.step() }
    go(&mut all, "it is in one place for all", &|d| alike(d) && of(d[0], 4).unwrap()[1] > 610.0);

    // Ana removes what Cy is moving. It is gone for all, with its arrow.
    let q = mid(all[2], 4);
    all[2].p.rt.pointer_move(q.0, q.1);
    all[2].p.rt.pointer_down(q.0, q.1);
    for i in 1..=10 { all[2].p.rt.pointer_move(q.0 - i as f32 * 3.0, q.1); all.iter_mut().for_each(|d| d.step()); std::thread::sleep(Duration::from_millis(14)) }
    let k = mid(all[0], 4);
    all[0].p.rt.pointer_move(k.0, k.1);
    all[0].p.rt.pointer_down(k.0, k.1);
    all[0].p.rt.pointer_up(k.0, k.1);
    all[0].step();
    all[0].p.key(Key::Delete);
    let more = std::env::var("MORE").ok().and_then(|n| n.parse().ok()).unwrap_or(10);
    for i in 1..=more { all[2].p.rt.pointer_move(q.0 - 30.0 - i as f32 * 3.0, q.1); all.iter_mut().for_each(|d| d.step()); std::thread::sleep(Duration::from_millis(14)) }
    all[2].p.rt.pointer_up(q.0 - 60.0, q.1);
    go(&mut all, "all have the same, and no arrow without its end", &|d| alike(d) && d.iter().all(|d| { let t = d.p.rt.state.saver.hand().things(plan).unwrap(); t.iter().any(|t| t.id == 4) == t.iter().any(|t| t.id == 9) }));
}

fn who(h: &sandstone::store::Head) -> Vec<i64> {
    h.people.iter().map(|g| g.who).collect()
}

fn board(d: &mut Device) {
    use sandstone::apps::{Id, Page as At};
    d.p.calm = true;
    d.p.rt.update(|s, tx| {
        s.add_app(Id::Kanban);
        s.visit(At::One(Id::Kanban), tx);
    });
    d.p.wait(0.3);
}

#[test]
fn a_card_is_given_to_people_and_the_board_shows_one_of_them() {
    let Some(s) = Server::start("given") else { return };
    let (mut a, mut b, studio) = two(&s);
    // Alone there is nobody to give it to.
    let ours = named(&a, "Ours");
    open(&mut a, ours);
    a.p.click("add-detail");
    assert!(!there(&a, "add-people"));
    a.p.key(Key::Escape);
    join(&mut a, &mut b, studio);
    let (ana, bo) = (id(&a), id(&b));
    a.p.click("add-detail");
    click(&mut a, "add-people");
    click(&mut a, &format!("give{bo}"));
    // The menu stays open for another one.
    click(&mut a, &format!("give{ana}"));
    a.p.key(Key::Escape);
    a.p.rt.update(move |s, tx| s.set_status(ours, Some("doing".into()), tx));
    until(&mut [&mut a, &mut b], "Bo has it", |d| d[1].app().note(ours).is_some_and(|h| h.people.len() == 2 && h.status.is_some()));
    // Both change it at once, and both changes stay.
    b.p.rt.state.give(ours, bo, false);
    a.p.rt.state.give(ours, ana, false);
    until(&mut [&mut a, &mut b], "nobody has it", |d| d.iter().all(|d| d.app().note(ours).unwrap().people.is_empty() && d.done()));
    a.p.rt.state.give(ours, bo, true);
    // Another card, for Ana.
    let mine = named(&a, "Mine");
    a.p.rt.update(move |s, tx| {
        s.move_note_to(mine, Some(studio), None, tx);
        s.set_status(mine, Some("doing".into()), tx);
        s.give(mine, ana, true);
    });
    until(&mut [&mut a, &mut b], "Bo has both", |d| d[1].app().note(mine).is_some_and(|h| who(h) == [ana]) && who(d[1].app().note(ours).unwrap()) == [bo]);
    board(&mut b);
    let (one, two) = (format!("n{ours:x}"), format!("n{mine:x}"));
    assert!(there(&b, &one) && there(&b, &two));
    b.p.click(&format!("plug-kanban.sandstone-page:only {bo}"));
    b.p.wait(0.4);
    assert!(there(&b, &one) && !there(&b, &two), "only Bo's");
    b.p.click(&format!("plug-kanban.sandstone-page:only {bo}"));
    b.p.wait(0.4);
    assert!(there(&b, &two), "everything again");
    // Who left isn't on it any more.
    b.ask("DELETE", &format!("/spaces/{studio}/people/{bo}"), None).unwrap();
    until(&mut [&mut a, &mut b], "Bo is gone", |d| d[0].app().shared(Some(studio)).unwrap().people.len() == 1);
    assert_eq!(sandstone::given::on(a.app(), a.app().note(ours).unwrap()), Vec::<i64>::new());
}

#[test]
fn everybody_comes_off_and_undo_puts_them_back() {
    let mut app = sample::app();
    sample::together(&mut app);
    let mut p = Page::new(app);
    p.frames(3);
    let id = p.rt.state.notes.iter().find(|h| h.space.is_some() && h.trashed.is_none()).unwrap().id;
    p.rt.update(move |s, _| {
        s.open_note(id);
        s.give(id, 2, true);
        s.give(id, 3, true);
    });
    p.frames(3);
    p.click("people");
    p.wait(0.3);
    p.click("give-none");
    assert!(p.rt.state.note(id).unwrap().people.is_empty());
    p.click("undo");
    assert_eq!(who(p.rt.state.note(id).unwrap()), [2, 3]);
    // In another space those who aren't there don't show, and they are back when it is.
    p.rt.update(move |s, tx| s.move_note_to(id, None, None, tx));
    p.wait(0.3);
    assert!(p.rt.find("people").is_none());
}

/// A space is made while there is no connection, and somebody is invited right away. The answer comes, and once the space is there it works.
#[test]
fn invite_into_a_space_that_was_just_made() {
    let Some(s) = Server::start("tooearly") else { return };
    let way = Way::to(&s.url);
    let mut a = Device::at(&way.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    a.sign_in(&s.pays("ana@example.com"));
    until(&mut [&mut a], "she is in", |d| d[0].done());
    way.shut();
    let id = a.p.rt.state.add_space("Studio");
    let said = std::sync::Arc::new(std::sync::Mutex::new(None));
    let tell = said.clone();
    a.p.rt.update(move |s, _| sandstone::share::ask_in(s, What::Space(id), Level::Edit, "bo@example.com", move |_, r, _| *tell.lock().unwrap() = Some(r)));
    until(&mut [&mut a], "it says why not", |_| said.lock().unwrap().is_some());
    assert!(said.lock().unwrap().take().unwrap().unwrap_err().words.contains("Try again in a moment"));
    way.open();
    a.invites(What::Space(id), Level::Edit, "bo@example.com");
    assert_eq!(s.sql("SELECT count(*) FROM invites"), "1");
}
