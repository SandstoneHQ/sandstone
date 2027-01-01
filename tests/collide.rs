//! Two people do something to the same things at the same moment. Everything one can do against everything the other can do, with and
//! without a connection. Afterwards all devices have the same, nothing waits, everything is in one place, and no words are gone.
//!
//! `CASE=writes/deletes/bo-away` plays the cases with these words in their name, and `CASES=person`, `private`, `guest` or
//! `device` those of a member of the space, of one who was let into the folder when it was private, of somebody who was let into the folder
//! only, or of a second device. `CASES=all` is all of them, and
//! without it a second device is left out, because the random runs in syncing.rs play that.
mod common;
#[path = "common/server.rs"]
mod server;

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::*;
use sandstone::app::App;
use sandstone::doc::{Data, Kind, Pos, Sel};
use sandstone::store::{Head, Sqlite};
use sandstone::sync;
use sandstone::sync::line::Now;
use server::*;

/// What somebody does. All of it is about the note Draft, the folder Plans it is in, and the space Studio they are in.
const DOES: [&str; 28] = ["slides", "writes", "titles", "comments", "tags", "trashes", "deletes", "undoes", "files", "carries", "takes", "adds", "nests", "renames", "sinks", "sends", "claims", "unfolds", "clears", "calls", "leaves", "disbands", "wipes", "draws", "hides", "shows", "bars", "lowers"];
const WHEN: [&str; 5] = ["at-once", "ana-away", "bo-away", "both-away", "bo-killed"];

/// The things of one case, by number.
#[derive(Clone, Copy)]
struct Ids { note: u64, plans: u64, inner: u64, other: u64, studio: u64, works: u64 }

fn note(title: &str, lines: &[&str]) -> Vec<Data> {
    std::iter::once(Data::new(Kind::Title, title)).chain(lines.iter().map(|l| text(l))).collect()
}

/// False when the other one took it away just then. One that is there has to open.
fn opens(d: &mut Device, id: u64) -> bool {
    d.p.rt.update(move |s, _| s.open_note(id));
    d.p.frames(1);
    if std::env::var("CASE").is_ok() { let s = d.app(); eprintln!("OPENS {id}: there {} open {:?} lines {} trouble {:?} scope {:?}", s.note(id).is_some(), s.open.as_ref().map(|h| h.id), s.doc.len(), s.trouble, s.scope); }
    let open = |d: &Device| d.app().open.as_ref().is_some_and(|h| h.id == id) && d.app().doc.len() > 1;
    until(&mut [&mut *d], "the note is open", |d| open(d[0]) || d[0].app().note(id).is_none_or(|h| h.trashed.is_some()));
    if !open(d) { eprintln!("the note {id} went before it was open") }
    open(d)
}

/// Does one thing, as the button for it does. Gives the words that must not be lost.
fn act(d: &mut Device, what: &str, i: Ids, who: &str) -> Option<String> {
    let mine = format!("{who}wrote");
    match what {
        "writes" | "titles" => {
            if !opens(d, i.note) { return None }
            let b = &d.p.rt.state.doc.blocks()[if what == "writes" { 1 } else { 0 }];
            let (id, end) = (b.id, b.edit.text.len());
            d.p.rt.state.doc.caret(id, end);
            d.step();
            d.p.typed(&format!(" {mine}"));
            // The other one took the note away while it was opened here, so there was nothing to write in.
            let landed = d.app().doc.blocks().iter().any(|b| b.edit.text.contains(&mine));
            d.p.wait(0.6);
            if !landed { eprintln!("{what}: the note went before the first letter") }
            return landed.then_some(mine);
        }
        "comments" => {
            if !opens(d, i.note) { return None }
            let line = d.app().doc.blocks()[2].id;
            d.p.rt.state.doc.select(Sel { anchor: Pos { id: line, at: 0 }, head: Pos { id: line, at: 3 } }, false);
            d.p.rt.invalidate();
            d.p.frames(2);
            d.p.rt.update(|s, tx| { sandstone::remarks::start(s, tx); });
            d.p.wait(0.2);
            d.p.typed("What about this").key(rune::Key::Enter);
        }
        "tags" => d.p.rt.state.add_tag(i.note, who),
        "trashes" => d.p.rt.update(move |s, tx| s.trash(i.note, tx)),
        "deletes" => d.p.rt.update(move |s, tx| { s.trash(i.note, tx); s.delete_for_good(Some(i.note), tx); s.forget_going() }),
        "undoes" => { d.p.rt.update(move |s, tx| s.trash(i.note, tx)); d.p.wait(0.3); d.p.rt.update(|s, tx| s.undo_toast(tx)) }
        "files" => d.p.rt.update(move |s, tx| s.move_note(i.note, Some(i.inner), tx)),
        "carries" => d.p.rt.update(move |s, tx| s.move_note_to(i.note, Some(i.works), None, tx)),
        "takes" => d.p.rt.update(move |s, tx| s.move_note_to(i.note, None, None, tx)),
        "adds" => {
            d.p.rt.update(move |s, tx| { s.scope = sandstone::library::Scope::Folder(i.plans); s.new_note(tx) });
            d.p.wait(0.2);
            d.p.typed(&mine);
            // They may only read there from the middle of the word on. What was typed until then is theirs and has to be somewhere.
            if d.app().me().is_some_and(|m| m.spaces.iter().any(|x| x.level == Level::Read)) && let Some(b) = d.app().doc.blocks().iter().find(|b| {
                // All of its letters, in that order: one of them can fall into the moment in which the note becomes theirs.
                let (t, mut all) = (b.edit.text.to_string(), mine.chars());
                !t.is_empty() && t.len() < mine.len() && t.chars().all(|c| all.any(|x| x == c))
            }) {
                let part = b.edit.text.to_string();
                d.p.wait(0.6);
                return Some(part);
            }
            if !d.app().doc.blocks().iter().any(|b| b.edit.text.contains(&mine)) { let s = d.app(); panic!("the letters went nowhere: open {:?} focus {:?} over {} menu {} toast {:?} lines {:?}", s.open.as_ref().map(|h| h.id), d.p.rt.elements().iter().filter(|e| e.focused).map(|e| e.key.clone()).collect::<Vec<_>>(), s.over.is_some(), s.menu.is_some(), s.toast.as_ref().map(|t| &t.words), s.doc.blocks().iter().map(|b| b.edit.text.to_string()).collect::<Vec<_>>()) }
            d.p.wait(0.6);
            return Some(mine);
        }
        "nests" => drop(d.p.rt.state.add_folder(&mine, Some(i.plans))),
        "renames" => { d.p.rt.state.change_folder(i.plans, |f| f.name = mine.clone()); d.p.rt.state.rename_space(i.studio, &format!("Studio {who}")) }
        // Plans goes into Other here and Other into Plans there, so that each would be inside of the other one.
        "sinks" => { let (f, to) = if who == "ana" { (i.plans, i.other) } else { (i.other, i.plans) }; d.p.rt.update(move |s, tx| s.move_folder(f, Some(to), None, tx)) }
        "sends" => d.p.rt.update(move |s, tx| s.move_folder_to(i.plans, Some(i.works), None, None, tx)),
        "claims" => d.p.rt.update(move |s, tx| s.move_folder_to(i.plans, None, None, None, tx)),
        "unfolds" => d.p.rt.update(move |s, tx| s.remove_folder(i.plans, tx)),
        "clears" => d.p.rt.update(move |s, tx| s.remove_folders(&[i.plans], true, tx)),
        // Only with a connection, and only its owner: somebody is taken out.
        "calls" => if let Some(id) = d.app().me().and_then(|m| m.spaces.iter().find(|x| x.id == i.studio as i64)).and_then(|x| x.people.iter().find(|p| !d.app().is_me(p.id))).map(|p| p.id) {
            d.p.rt.update(move |s, _| sandstone::share::remove(s, i.studio, id));
        },
        // The folder is for some of them only, or for all of them again. Only its owner decides that, and also who is in it and what they may do.
        "hides" => d.p.rt.update(move |s, tx| { s.make_private(i.plans, tx); }),
        "shows" => d.p.rt.update(move |s, tx| s.open_private(i.plans, tx)),
        "bars" | "lowers" => {
            let private = d.app().folder(i.plans).and_then(|f| f.space).filter(|x| d.app().is_private(Some(*x)));
            let space = private.unwrap_or(i.studio);
            if let Some(id) = d.app().shared(Some(space)).and_then(|x| x.people.iter().find(|p| !d.app().is_me(p.id))).map(|p| p.id) {
                let lowers = what == "lowers";
                d.p.rt.update(move |s, _| if lowers { sandstone::share::set_can(s, space, id, Level::Read) } else if private.is_some() { sandstone::share::remove(s, space, id) });
            }
        }
        "leaves" => d.p.rt.update(move |s, tx| sandstone::share::leave(s, i.studio, tx)),
        "disbands" => d.p.rt.update(move |s, tx| s.remove_space(i.studio, None, tx)),
        "wipes" => d.p.rt.update(move |s, tx| s.wipe_space(i.studio, tx)),
        // The canvas goes to the folder inside, or out of all of them.
        "slides" => if let Some(c) = d.app().apps.canvas.all.iter().find(|c| c.name == "Map").map(|c| c.id) {
            let to = if who == "ana" { Some(i.inner) } else if d.app().folder(i.other).is_some() { Some(i.other) } else { Some(i.inner) };
            d.p.rt.update(move |s, tx| { let space = to.and_then(|f| s.folder(f)).and_then(|f| f.space); s.move_canvas_to(c, space, to, tx) });
        },
        "draws" => {
            let c = d.app().apps.canvas.all.iter().find(|c| c.name == "Map").map(|c| c.id);
            if let Some(c) = c {
                let t = sandstone::apps::canvas::Thing::read(sandstone::doc::new_id(), 2.0, &format!(r##"{{"is":"card","x":1,"y":0,"w":160,"words":"{mine}","hue":"grey"}}"##)).unwrap();
                d.p.rt.state.saver.write(sandstone::store::Write::Things { canvas: c, put: vec![t], gone: vec![] });
            }
        }
        x => panic!("nobody can {x}"),
    }
    d.p.wait(0.3);
    None
}

/// What a guest does with what is in the folder they were let into. The rest isn't there for them.
const GUEST_DOES: [&str; 12] = ["slides", "draws", "writes", "titles", "comments", "tags", "trashes", "undoes", "files", "adds", "nests", "leaves"];

/// Whether this can be done by them at all. Only the owner of a space removes it or somebody in it, and only somebody else leaves.
fn can(what: &str, who: &str, own: bool, guest: bool, private: bool) -> bool {
    match what {
        "shows" | "bars" => private && who == "ana",
        "hides" => !private && (who == "ana" || own),
        "lowers" => !guest && !own && who == "ana",
        _ if guest && who == "bo" => GUEST_DOES.contains(&what),
        "calls" | "disbands" | "wipes" => who == "ana" || own,
        "leaves" => who == "bo" && !own,
        _ => true,
    }
}

/// These ask the server and don't go without it.
fn asks(what: &str) -> bool { matches!(what, "calls" | "leaves" | "bars" | "lowers") }

/// Whether everything is in the space of its folder.
fn whole(d: &Device) -> bool {
    let s = d.app();
    let fits = |up: Option<u64>, space| up.is_none_or(|p| s.folder(p).is_some_and(|f| f.space == space));
    s.notes.iter().all(|h| fits(h.folder, h.space)) && s.apps.canvas.all.iter().all(|c| fits(c.folder, c.space)) && s.folders.iter().all(|f| fits(f.parent, f.space) && s.path(f.id)[0] != f.id || f.parent.is_none())
}

fn rows(d: &Device, h: &Head) -> Vec<String> {
    let mut all = d.app().saver.hand().load(h.id).unwrap();
    all.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.id.cmp(&b.0.id)));
    all.into_iter().map(|r| r.0.text.to_string()).collect()
}

/// What is in the spaces that both have, as either of them has it.
fn shared(d: &Device, spaces: &BTreeSet<u64>) -> Vec<String> {
    let s = d.app();
    let there = |x: Option<u64>| x.is_some_and(|x| spaces.contains(&x));
    let mut out: Vec<String> = s.notes.iter().filter(|h| there(h.space)).map(|h| format!("note {} {:?} in {:?} {:?} {:?} {} {:?}", h.id, h.title, h.space, h.folder, h.tags, h.trashed.is_some(), rows(d, h))).collect();
    out.extend(s.folders.iter().filter(|f| there(f.space)).map(|f| format!("folder {} {} in {:?} {:?}", f.id, f.name, f.space, f.parent)));
    out.extend(s.apps.canvas.all.iter().filter(|c| there(c.space)).map(|c| { let id = c.id; format!("canvas {} {:?} {:?} {:?}", c.name, c.space, c.folder, s.saver.hand().with(move |x| x.things(id)).unwrap().iter().map(|t| t.write().to_string()).collect::<BTreeSet<_>>()) }));
    out.extend(s.spaces.iter().filter(|x| spaces.contains(&x.id)).map(|x| format!("space {} {}", x.id, x.name)));
    out.extend(s.sync.comments.iter().filter(|c| s.notes.iter().any(|h| h.id == c.note && there(h.space))).map(|c| format!("comment {} {:?}", c.note, c.data)));
    out.sort();
    out
}

/// `but` is a comment of somebody who may only read by now. It stays with them.
fn alike(a: &Device, b: &Device, but: &str) -> bool {
    let of = |d: &Device| d.app().spaces.iter().chain(&d.app().private).map(|x| x.id).collect::<BTreeSet<_>>();
    let both: BTreeSet<u64> = of(a).intersection(&of(b)).copied().collect();
    let of = |d: &Device| { let mut all = shared(d, &both); all.retain(|l| but.is_empty() || !(l.starts_with("comment ") && l.contains(but))); all };
    of(a) == of(b)
}

/// The folder a guest was let into and all that is in it.
fn inside(d: &Device, plans: u64) -> (BTreeSet<u64>, Vec<String>) {
    let s = d.app();
    let folders: BTreeSet<u64> = s.folders.iter().filter(|f| s.path(f.id).contains(&plans)).map(|f| f.id).collect();
    let mut out: Vec<String> = s.notes.iter().filter(|h| h.folder.is_some_and(|f| folders.contains(&f))).map(|h| format!("note {} {:?} in {:?} {:?} {} {:?}", h.id, h.title, h.folder, h.tags, h.trashed.is_some(), rows(d, h))).collect();
    out.extend(s.folders.iter().filter(|f| folders.contains(&f.id)).map(|f| format!("folder {} {} in {:?}", f.id, f.name, f.parent.filter(|_| f.id != plans))));
    out.extend(s.apps.canvas.all.iter().filter(|c| c.folder.is_some_and(|f| folders.contains(&f))).map(|c| { let id = c.id; format!("canvas {} in {:?} {:?}", c.name, c.folder, s.saver.hand().with(move |x| x.things(id)).unwrap().iter().map(|t| t.write().to_string()).collect::<Vec<_>>()) }));
    out.extend(s.sync.comments.iter().filter(|c| s.notes.iter().any(|h| h.id == c.note && h.folder.is_some_and(|f| folders.contains(&f)))).map(|c| format!("comment {} {:?}", c.note, c.data)));
    out.sort();
    (folders, out)
}

/// The guest has what is in there, and nothing else of anybody.
fn as_let_in(a: &Device, b: &Device, plans: u64) -> bool {
    let s = b.app();
    let is_in = s.folder(plans).is_some_and(|f| f.space.is_some());
    let ((folders, has), theirs) = (inside(b, plans), inside(a, plans).1);
    let none_else = s.notes.iter().filter(|h| h.space.is_some()).all(|h| is_in && h.folder.is_some_and(|f| folders.contains(&f)))
        && s.apps.canvas.all.iter().filter(|c| c.space.is_some()).all(|c| is_in && c.folder.is_some_and(|f| folders.contains(&f)))
        && s.folders.iter().filter(|f| f.space.is_some()).all(|f| is_in && folders.contains(&f.id));
    let let_in = b.app().me().is_some_and(|m| m.spaces.iter().any(|x| !x.personal));
    none_else && is_in == (let_in && !theirs.is_empty()) && (!is_in || has == theirs)
}

fn play(s: &Server, n: usize, [one, two, when, who]: [&str; 4]) {
    let (own, guest, private) = (who == "device", who == "guest", who == "private");
    let (ana, bo) = (format!("ana{n}@example.com"), format!("bo{n}@example.com"));
    let ways = [Way::to(&s.url), Way::to(&s.url), Way::to(&s.url)];
    let file = s.dir.join(format!("bo{n}.notes"));
    let mut a = Device::at(&ways[0].url, App::new(Box::new(filled(Sqlite::in_memory().unwrap(), vec![note("Draft", &["first", "second", "third"]), note("Beside", &["quiet"])]))));
    let mut b = Device::at(&ways[1].url, App::at(&file));
    let mut c = Device::at(&ways[2].url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    a.sign_in(&s.meets(&ana));
    b.sign_in(&if own { s.again(&ana) } else { s.meets(&bo) });
    let (studio, works) = (a.p.rt.state.add_space("Studio"), a.p.rt.state.add_space("Works"));
    let st = &mut a.p.rt.state;
    let (plans, other) = (st.add_folder_to("Plans", None, Some(studio)), st.add_folder_to("Other", None, Some(studio)));
    let inner = st.add_folder_to("Inner", Some(plans), None);
    let find = |a: &Device, t: &str| a.app().notes.iter().find(|h| h.title == t).unwrap().id;
    let i = Ids { note: find(&a, "Draft"), plans, inner, other, studio, works };
    let beside = find(&a, "Beside");
    a.p.rt.update(move |s, tx| { s.move_note_to(i.note, Some(studio), Some(plans), tx); s.move_note_to(beside, Some(studio), Some(plans), tx) });
    let map = sandstone::apps::canvas::Canvas { id: sandstone::doc::new_id(), name: "Map".into(), space: Some(studio), folder: Some(plans), pos: 1.0 };
    a.p.rt.state.saver.write(sandstone::store::Write::Canvas(map.clone()));
    a.p.rt.state.apps.canvas.all.push(map);
    until(&mut [&mut a, &mut b], "both are ready", |d| d.iter().all(|d| d.done()));
    if !own {
        let to = if guest { vec![What::Folder(plans)] } else { vec![What::Space(studio), What::Space(works)] };
        let many = to.len();
        for x in to { a.invites(x, Level::Edit, &bo) }
        until(&mut [&mut a, &mut b], "they are asked", |d| d[1].app().me().unwrap().invites.len() == many);
        for x in b.app().me().unwrap().invites.iter().map(|i| i.id).collect::<Vec<_>>() { b.joins(x) }
    }
    c.sign_in(&s.again(&ana));
    until(&mut [&mut a, &mut b, &mut c], "all have it", |d| d.iter().all(|d| d.done() && d.app().notes.len() == 2 && (d.app().apps.canvas.all.len() == 1 && guest && d.app().folders.len() == 2 || d.app().folders.len() == 3 && d.app().apps.canvas.all.len() == 1)));
    if private {
        a.p.rt.update(move |s, tx| { s.make_private(plans, tx); });
        let x = a.app().folder(plans).unwrap().space.unwrap();
        until(&mut [&mut a, &mut b, &mut c], "it is private", |d| d.iter().all(|d| d.done()) && d[1].app().folder(plans).is_none());
        a.invites(What::Space(x), Level::Edit, &bo);
        until(&mut [&mut a, &mut b, &mut c], "they are let in", |d| d.iter().all(|d| d.done() && d.app().folder(plans).is_some_and(|f| f.space == Some(x)) && d.app().notes.len() == 2));
    }

    let away = |d: &mut Device, w: &Way| { w.shut(); until(&mut [d], "they are away", |d| d[0].app().sync.now == Now::Offline) };
    let back = |d: &mut Device, w: &Way| { w.open(); sync::start(&mut d.p.rt.state, std::sync::Arc::new(|| {})) };
    let rest = |d: &mut [&mut Device]| until(d, "whoever is there is done", |d| d.iter().all(|d| d.done()));
    let mut kept = Vec::new();
    match when {
        "at-once" => { kept.push(act(&mut a, one, i, "ana")); kept.push(act(&mut b, two, i, "bo")) }
        "ana-away" => {
            away(&mut a, &ways[0]);
            kept.push(act(&mut a, one, i, "ana"));
            kept.push(act(&mut b, two, i, "bo"));
            rest(&mut [&mut b, &mut c]);
            back(&mut a, &ways[0]);
        }
        "bo-away" | "bo-killed" => {
            away(&mut b, &ways[1]);
            kept.push(act(&mut b, two, i, "bo"));
            kept.push(act(&mut a, one, i, "ana"));
            rest(&mut [&mut a, &mut c]);
            if when == "bo-killed" {
                let (url, secret) = (b.url.clone(), b.secret.clone());
                until(&mut [&mut b], "it is on the disk", |d| d[0].app().saver.settle(std::time::Duration::from_secs(60)));
                drop(b);
                b = Device::at(&url, App::at(&file));
                b.secret = secret;
            }
            back(&mut b, &ways[1]);
        }
        _ => {
            away(&mut a, &ways[0]);
            away(&mut b, &ways[1]);
            kept.push(act(&mut a, one, i, "ana"));
            kept.push(act(&mut b, two, i, "bo"));
            back(&mut a, &ways[0]);
            rest(&mut [&mut a, &mut c]);
            back(&mut b, &ways[1]);
        }
    }
    let but = if (one, two) == ("lowers", "comments") { "What about this" } else { "" };
    until(&mut [&mut a, &mut b, &mut c], "all have the same, each thing in one place", |d| d.iter().all(|d| d.done() && whole(d)) && d[0].all() == d[2].all() && if own { d[0].all() == d[1].all() } else if guest { as_let_in(d[0], d[1], plans) } else { alike(d[0], d[1], but) });
    // Nobody has anything of a space that they aren't in. The list of spaces can be there a moment before what was in it is gone.
    let theirs = |b: &Device| -> Vec<Option<u64>> {
        let m = b.app().me().unwrap();
        b.app().notes.iter().map(|h| h.space).chain(b.app().folders.iter().map(|f| f.space)).chain(b.app().apps.canvas.all.iter().map(|c| c.space)).filter(|x| x.is_some_and(|x| m.space(x as i64).is_none())).collect()
    };
    until(&mut [&mut a, &mut b, &mut c], "Bo has nothing of where they aren't", |d| theirs(d[1]).is_empty());
    // Words that somebody wrote are somewhere: with them, or where the other one took the note.
    for words in kept.into_iter().flatten() {
        assert!([&a, &b].iter().any(|d| d.all().concat().contains(&words)), "the words {words} are gone:\n{:#?}\n{:#?}", a.all(), b.all());
    }
    // A device that comes now gets the same.
    let mut z = Device::at(&s.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    z.sign_in(&s.again(&ana));
    until(&mut [&mut a, &mut b, &mut c, &mut z], "a new device has the same", |d| d.iter().all(|d| d.done()) && d[0].all() == d[3].all());
    assert!(!matches!(a.app().sync.trouble, Some(sync::line::Trouble::Full | sync::line::Trouble::Plus | sync::line::Trouble::Old)));
}

#[test]
fn whatever_two_do_at_the_same_time() {
    let only = std::env::var("CASE").unwrap_or_default();
    let which = std::env::var("CASES").unwrap_or_default();
    let mut cases = Vec::new();
    for who in ["person", "device", "guest", "private"] {
        for one in DOES {
            for two in DOES {
                for when in WHEN {
                    let (own, guest, private) = (who == "device", who == "guest", who == "private");
                    if !can(one, "ana", own, guest, private) || !can(two, "bo", own, guest, private) || own && (asks(one) || asks(two)) { continue }
                    if asks(one) && matches!(when, "ana-away" | "both-away") || asks(two) && when != "at-once" && when != "ana-away" { continue }
                    let name = format!("{one}/{two}/{when}/{who}");
                    if only.is_empty() && !match which.as_str() { "" => who != "device", "all" => true, x => who == x } || !only.split('/').all(|w| name.split('/').any(|x| x == w || w.is_empty())) { continue }
                    cases.push((name, [one, two, when, who]));
                }
            }
        }
    }
    let part = |name: &str| std::env::var(name).ok().and_then(|x| x.parse::<usize>().ok());
    // All of them take a quarter of an hour, so `cargo test` alone plays a few.
    let (k, of) = if only.is_empty() { (part("PART").unwrap_or(0), part("PARTS").unwrap_or(24)) } else { (0, 1) };
    let mut cases: Vec<_> = cases.into_iter().enumerate().filter(|(i, _)| i % of == k % of).map(|x| x.1).collect();
    cases.sort_by_key(|c| c.1[3] == "device");
    let next = AtomicUsize::new(0);
    let failed = std::sync::Mutex::new(Vec::new());
    let servers: Vec<Server> = (0..4).map_while(|i| Server::start(&format!("collide{i}"))).collect();
    if servers.is_empty() { return }
    std::thread::scope(|t| for k in 0..part("SIDE").unwrap_or(16).min(cases.len()) {
        let (next, failed, cases, s) = (&next, &failed, &cases, &servers[k % servers.len()]);
        t.spawn(move || loop {
            let n = next.fetch_add(1, Ordering::SeqCst);
            let Some((name, case)) = cases.get(n) else { return };
            if let Err(e) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| play(s, n, *case))) {
                let why = e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|x| x.to_string())).unwrap_or_default();
                failed.lock().unwrap().push(format!("{name}: {}", why.lines().next().unwrap_or_default()));
            }
        });
    });
    let mut failed = failed.into_inner().unwrap();
    failed.sort();
    assert!(failed.is_empty(), "{} of {} went wrong\n{}", failed.len(), cases.len(), failed.join("\n"));
    println!("{} cases", cases.len());
}

/// Somebody signs in and changes things at once, while the first ones are still on their way to the server. In all but every eighth
/// case the line breaks there too, so that the server has them and this device never hears that it does. Nothing goes back to
/// how it was sent.
#[test]
fn changed_right_after_signing_in() {
    let Some(s) = Server::start("changed-at-once") else { return };
    let times = std::env::var("TIMES").ok().and_then(|x| x.parse().ok()).unwrap_or(48);
    let (next, wrong, hits) = (AtomicUsize::new(0), std::sync::Mutex::new(Vec::new()), AtomicUsize::new(0));
    std::thread::scope(|t| for _ in 0..12 {
        t.spawn(|| loop {
            let n = next.fetch_add(1, Ordering::SeqCst);
            if n >= times { return }
            let (way, cut) = (Way::to(&s.url), n % 8 != 0);
            let mut a = Device::at(&way.url, App::new(Box::new(filled(Sqlite::in_memory().unwrap(), vec![note("Draft", &["first"]), note("Beside", &["quiet"])]))));
            let old = a.p.rt.state.add_folder_to("Old", None, None);
            let who = s.meets(&who_is(n));
            a.sign_in(&who);
            // At another moment each time.
            for _ in 0..n % 24 { std::thread::sleep(Duration::from_millis(1)); a.step() }
            if cut {
                way.shut();
                let there: usize = s.sql(&format!("SELECT count(*) FROM items i JOIN spaces x ON x.id = i.space_id JOIN users u ON u.id = x.owner_id WHERE u.email = 'ana{n}@example.com'")).trim().parse().unwrap_or(0);
                if there > 0 && !a.done() { hits.fetch_add(1, Ordering::SeqCst); }
            }
            let studio = a.p.rt.state.add_space("Studio");
            let plans = a.p.rt.state.add_folder_to("Plans", None, Some(studio));
            let id = a.app().notes.iter().find(|h| h.title == "Draft").unwrap().id;
            a.p.rt.update(move |s, tx| { s.add_tag(id, "later"); s.move_note_to(id, Some(studio), Some(plans), tx); s.change_folder(old, |f| f.name = "New".into()) });
            if cut {
                until(&mut [&mut a], "they are away", |d| d[0].app().sync.now == Now::Offline);
                way.open();
                sync::start(&mut a.p.rt.state, std::sync::Arc::new(|| {}));
            }
            until(&mut [&mut a], "it is sent", |d| d[0].done());
            let mut c = Device::at(&s.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
            c.sign_in(&s.again(&who_is(n)));
            until(&mut [&mut a, &mut c], "both have the same", |d| d.iter().all(|d| d.done()) && d[0].all() == d[1].all());
            let h = c.app().notes.iter().find(|h| h.id == id);
            let good = h.is_some_and(|h| (h.space, h.folder) == (Some(studio), Some(plans)) && h.tags == ["later"]) && c.app().notes.len() == 2
                && c.app().folders.iter().any(|f| f.id == old && f.name == "New") && c.all().concat().matches("Text first").count() == 1;
            if !good { wrong.lock().unwrap().push(format!("{n} folder {old}: {:#?}", c.all())) }
        });
    });
    let wrong = wrong.into_inner().unwrap();
    println!("{} of {times} broke off at the right moment", hits.load(Ordering::SeqCst));
    assert!(wrong.is_empty(), "{} of {times} went back\n{}", wrong.len(), wrong.join("\n"));
}

/// A connection can be half there: the line stays open, and every other request is lost. The keys of a new account are made with
/// such a request, and nothing is sent without them. Once requests get through, all of it goes out by itself.
#[test]
fn only_the_line_gets_through() {
    let Some(s) = Server::start("only-the-line") else { return };
    let way = Way::to(&s.url);
    way.only_line();
    let mut a = Device::at(&way.url, App::new(Box::new(filled(Sqlite::in_memory().unwrap(), vec![note("Draft", &["first"]), note("Beside", &["quiet"])]))));
    a.sign_in(&s.meets("ana"));
    until(&mut [&mut a], "the line is there", |d| d[0].app().sync.now == Now::Here);
    for _ in 0..40 { std::thread::sleep(Duration::from_millis(50)); a.step() }
    assert!(!a.done() && a.app().sync.left == 2, "{} left, and nothing says that all is synced", a.app().sync.left);
    way.open();
    // It tries again every 20 seconds.
    let end = std::time::Instant::now() + Duration::from_secs(45);
    while !a.done() && std::time::Instant::now() < end { std::thread::sleep(Duration::from_millis(20)); a.step() }
    assert!(a.done(), "{} left after requests got through again", a.app().sync.left);
    let mut c = Device::at(&s.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
    c.sign_in(&s.again("ana"));
    until(&mut [&mut a, &mut c], "both have the same", |d| d.iter().all(|d| d.done()) && d[0].all() == d[1].all());
}

fn who_is(n: usize) -> String { format!("ana{n}@example.com") }

/// Bo deletes a note for good that Ana is writing in. What she wrote isn't lost: the note is in the Trash for both, with what was said
/// about it. When nobody wrote in it, it is gone.
#[test]
fn deleted_while_somebody_writes() {
    let Some(s) = Server::start("deleted-while") else { return };
    std::thread::scope(|t| for (n, (writes, bo_first, early)) in [(true, false, false), (true, true, false), (false, false, false), (true, false, true), (true, true, true)].into_iter().enumerate() {
        let s = &s;
        t.spawn(move || {
            let (ana, bo) = (format!("ana{n}@example.com"), format!("bo{n}@example.com"));
            let ways = [Way::to(&s.url), Way::to(&s.url)];
            let mut a = Device::at(&ways[0].url, App::new(Box::new(filled(Sqlite::in_memory().unwrap(), vec![note("Draft", &["first", "second"]), note("Beside", &["quiet"])]))));
            let mut b = Device::at(&ways[1].url, App::new(Box::new(Sqlite::in_memory().unwrap())));
            a.sign_in(&s.meets(&ana));
            b.sign_in(&s.meets(&bo));
            let studio = a.p.rt.state.add_space("Studio");
            let id = a.app().notes.iter().find(|h| h.title == "Draft").unwrap().id;
            a.p.rt.update(move |s, tx| s.move_note_to(id, Some(studio), None, tx));
            until(&mut [&mut a, &mut b], "both are ready", |d| d.iter().all(|d| d.done()));
            a.invites(What::Space(studio), Level::Edit, &bo);
            until(&mut [&mut a, &mut b], "he is asked", |d| d[1].app().me().unwrap().invites.len() == 1);
            b.joins(b.app().me().unwrap().invites[0].id);
            let i = Ids { note: id, plans: 0, inner: 0, other: 0, studio, works: 0 };
            act(&mut a, "comments", i, "ana");
            until(&mut [&mut a, &mut b], "both have it", |d| d.iter().all(|d| d.done() && d.app().note(id).is_some() && d.app().sync.comments.len() == 1));
            for d in [&mut a, &mut b] { assert!(opens(d, id)) }
            let away = |d: &mut Device, w: &Way| { w.shut(); until(&mut [d], "they are away", |d| d[0].app().sync.now == Now::Offline) };
            let back = |d: &mut Device, w: &Way| { w.open(); sync::start(&mut d.p.rt.state, std::sync::Arc::new(|| {})) };
            // Early is when the removal is on its way before the words have come to him. He is there all the time, and it takes a moment.
            if !early { away(&mut b, &ways[1]) }
            if bo_first && !early { away(&mut a, &ways[0]) }
            if writes { act(&mut a, "writes", i, "ana"); }
            if early {
                for _ in 0..if bo_first { 200 } else { 0 } { if s.sql(&format!("SELECT count(*) FROM updates WHERE item_id = {id}")).trim() != "2" { a.step(); std::thread::sleep(Duration::from_millis(5)) } }
            } else if !bo_first { until(&mut [&mut a], "it is there", |d| d[0].done()) }
            act(&mut b, "deletes", i, "bo");
            if !early {
                back(&mut b, &ways[1]);
                until(&mut [&mut b], "he is done", |d| d[0].done());
                if bo_first { back(&mut a, &ways[0]) }
            }
            until(&mut [&mut a, &mut b], "both have the same", |d| d.iter().all(|d| d.done()) && alike(d[0], d[1], ""));
            let words = |d: &Device| d.all().concat().matches("Text first anawrote").count();
            if !writes {
                assert!([&a, &b].iter().all(|d| d.app().note(id).is_none()), "{n}: it is still there");
                return;
            }
            assert_eq!(words(&a), 1, "{n}: {:#?}\n{:#?}", a.all(), b.all());
            if bo_first && !early {
                // It was gone before she was back, so what she wrote is hers.
                assert!(a.app().note(id).is_none() && b.app().note(id).is_none());
            } else if let Some(h) = b.app().note(id) {
                assert!(h.trashed.is_some() && words(&b) == 1, "{n}: {h:?}");
                assert!(b.app().sync.comments.len() == 1 && a.app().sync.comments.len() == 1, "{n}: what was said is gone");
                assert!(b.app().toast.as_ref().is_some_and(|t| t.words.contains("so it’s in the Trash")), "{n}: he isn’t told");
            } else { assert!(early, "{n}: it is gone") }
        });
    });
}

/// Bo makes a folder with a note in it, or takes one along, and is removed from the space while his line is broken, so that he never
/// hears whether the server took it. It is his then, and nothing of it waits forever.
#[test]
fn removed_while_something_was_on_its_way() {
    let Some(s) = Server::start("removed-while") else { return };
    let times = std::env::var("TIMES").ok().and_then(|x| x.parse().ok()).unwrap_or(24);
    let (next, wrong) = (AtomicUsize::new(0), std::sync::Mutex::new(Vec::new()));
    std::thread::scope(|t| for _ in 0..12 {
        t.spawn(|| loop {
            let n = next.fetch_add(1, Ordering::SeqCst);
            if n >= times { return }
            let e = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let (ana, bo) = (format!("ana{n}@example.com"), format!("bo{n}@example.com"));
                let way = Way::to(&s.url);
                let mut a = Device::at(&s.url, App::new(Box::new(filled(Sqlite::in_memory().unwrap(), vec![note("Draft", &["first"])]))));
                let mut b = Device::at(&way.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
                a.sign_in(&s.meets(&ana));
                b.sign_in(&s.meets(&bo));
                let studio = a.p.rt.state.add_space("Studio");
                let plans = a.p.rt.state.add_folder_to("Plans", None, Some(studio));
                until(&mut [&mut a, &mut b], "both are ready", |d| d.iter().all(|d| d.done()));
                a.invites(What::Space(studio), Level::Edit, &bo);
                until(&mut [&mut a, &mut b], "he is asked", |d| d[1].app().me().unwrap().invites.len() == 1);
                b.joins(b.app().me().unwrap().invites[0].id);
                until(&mut [&mut a, &mut b], "both have it", |d| d.iter().all(|d| d.done() && d.app().folders.len() == 1));
                let person = b.app().me().unwrap().id;
                let mine = b.p.rt.state.add_folder_to("Mine", Some(plans), Some(studio));
                b.p.rt.update(move |s, tx| { s.scope = sandstone::library::Scope::Folder(mine); s.new_note(tx) });
                b.p.typed("bowrote");
                b.p.wait(0.6);
                for _ in 0..n % 24 { std::thread::sleep(Duration::from_millis(1)); b.step() }
                way.shut();
                a.p.rt.update(move |s, _| sandstone::share::remove(s, studio, person));
                until(&mut [&mut a], "he is out", |d| d[0].done() && s.sql(&format!("SELECT count(*) FROM members WHERE space_id = {studio} AND user_id = {person}")).trim() == "0");
                until(&mut [&mut b], "he is away", |d| d[0].app().sync.now == Now::Offline);
                way.open();
                sync::start(&mut b.p.rt.state, std::sync::Arc::new(|| {}));
                until(&mut [&mut a, &mut b], "nothing waits", |d| d.iter().all(|d| d.done() && whole(d)) && d[1].app().spaces.is_empty());
                let mut c = Device::at(&s.url, App::new(Box::new(Sqlite::in_memory().unwrap())));
                c.sign_in(&s.again(&bo));
                until(&mut [&mut b, &mut c], "his other device has the same", |d| d.iter().all(|d| d.done()) && d[0].all() == d[1].all());
                assert!([&a, &b].iter().any(|d| d.all().concat().contains("bowrote")), "the words are gone");
            }));
            if let Err(e) = e { wrong.lock().unwrap().push(format!("{n}: {}", e.downcast_ref::<String>().cloned().unwrap_or_default().lines().next().unwrap_or_default())) }
        });
    });
    let wrong = wrong.into_inner().unwrap();
    assert!(wrong.is_empty(), "{} of {times} went wrong\n{}", wrong.len(), wrong.join("\n"));
}
