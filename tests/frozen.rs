//! What each version sealed opens with every later one. `data/sealed` has a folder for each of them with a copy of a server, of three
//! devices and of a recovery key. Nothing in there is ever changed: a version that can't open one of them doesn't go out.
//!
//! A new version makes its own with `MAKE=tests/data/sealed/VERSION cargo test --test frozen`.
mod common;
#[path = "common/server.rs"]
mod server;

use std::path::{Path, PathBuf};

use common::*;
use rune_json::json;
use sandstone::app::App;
use sandstone::apps::canvas::{Canvas, Thing};
use sandstone::doc::{Data, Kind, Pos, Sel};
use sandstone::sample;
use sandstone::store::{Sqlite, Write};
use server::*;

fn careful(mut d: Device) -> Device { d.kind = false; d }

fn click(d: &mut Device, line: usize) {
    d.p.wait(0.2);
    let (x, y) = d.p.point(line, 5);
    d.p.rt.pointer_down(x, y);
    d.p.rt.pointer_up(x, y);
    d.p.frames(2);
}

fn opens(d: &mut Device, title: &str) {
    let id = d.app().notes.iter().find(|h| h.title == title).unwrap_or_else(|| panic!("no {title}")).id;
    d.p.rt.update(move |s, _| s.open_note(id));
    until(&mut [d], "it is open", |d| d[0].app().open.as_ref().is_some_and(|h| h.id == id));
}

/// All that can be read, in words that don't depend on how the program has it.
fn read(d: &Device) -> Vec<String> {
    let s = d.app();
    let folder = |f: Option<u64>| f.and_then(|f| s.folder(f)).map_or("", |f| f.name.as_str());
    let space = |x: Option<u64>| x.and_then(|x| s.spaces.iter().find(|y| y.id == x)).map_or("", |x| x.name.as_str());
    let mut out: Vec<String> = s.notes.iter().map(|h| {
        let mut rows = s.saver.hand().load(h.id).unwrap();
        rows.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.id.cmp(&b.0.id)));
        let bold: usize = rows.iter().map(|r| r.0.marks.len()).sum();
        format!("note {} / {} / {} / {} / {bold} / {}", h.title, folder(h.folder), space(h.space), h.tags.join(" "), rows.iter().map(|r| r.0.text.as_str()).collect::<Vec<_>>().join(" / "))
    }).collect();
    out.extend(s.folders.iter().map(|f| format!("folder {} / {} / {}", f.name, folder(f.parent), space(f.space))));
    out.extend(s.apps.canvas.all.iter().map(|c| {
        let id = c.id;
        format!("canvas {} / {} / {}", c.name, space(c.space), s.saver.hand().with(move |x| x.things(id)).unwrap().iter().map(|t| t.write().to_string()).collect::<Vec<_>>().join(" "))
    }));
    out.extend(s.spaces.iter().map(|x| format!("space {}", x.name)));
    out.extend(s.sync.comments.iter().map(|c| format!("comment {}", rune_json::to_string(&json!(c.data.get("text").cloned().unwrap_or_default())).unwrap())));
    for h in &s.notes { if let Some(f) = h.picture { out.push(format!("picture {}", s.saver.hand().with(move |x| Ok(x.file(f).map_or(0, |b| b.len()))).unwrap())) } }
    out.sort();
    out
}

fn letters(d: &mut Device) -> String {
    until(&mut [d], "there is a recovery key", |d| d[0].app().sync.held.paper.is_some());
    d.app().sync.held.paper.clone().unwrap()
}

/// Only with `MAKE`.
#[test]
fn make() {
    let Some(to) = std::env::var_os("MAKE").map(|m| Path::new(env!("CARGO_MANIFEST_DIR")).join(m)) else { return };
    assert!(!to.exists(), "{} is there already. What a version that is out left behind stays as it is", to.display());
    std::fs::create_dir_all(&to).unwrap();
    let mut s = Server::start("make").unwrap();
    let (ana, bo) = (s.pays("ana@example.com"), s.pays("bo@example.com"));
    s.sql("UPDATE users SET plus_until = 7258118400");
    sample::fill(&mut Sqlite::open(&to.join("ana.notes")).unwrap(), vec![vec![Data::new(Kind::Title, "Plan"), text("Nobody but Ana reads this")], vec![Data::new(Kind::Title, "Ours"), text("Ana wrote this")], vec![Data::new(Kind::Title, "Shown"), text("Bo is a guest here")]]);
    let open = |n: &str| Device::of(&s, App::at(&to.join(n)));
    let (mut a, mut b, mut c) = (open("ana.notes"), open("bo.notes"), open("phone.notes"));
    a.sign_in(&ana);
    b.sign_in(&bo);
    until(&mut [&mut a, &mut b], "both are in", |d| d.iter().all(|d| d.done()));
    let key = letters(&mut a);
    let studio = a.p.rt.state.add_space("Studio");
    let id = |a: &Device, t: &str| a.app().notes.iter().find(|h| h.title == t).unwrap().id;
    let (plan, ours, shown) = (id(&a, "Plan"), id(&a, "Ours"), id(&a, "Shown"));
    a.p.rt.update(move |s, tx| {
        let f = s.add_folder_to("Ideas", None, None);
        let inner = s.add_folder_to("Later", Some(f), None);
        s.move_note_to(plan, None, Some(inner), tx);
        s.add_tag(plan, "green");
        s.move_note_to(ours, Some(studio), None, tx);
        let g = s.add_folder_to("For guests", None, None);
        s.move_note_to(shown, None, Some(g), tx);
    });
    opens(&mut a, "Plan");
    let px: Vec<u8> = (0..60 * 40 * 4).map(|i| (i * 7 % 251) as u8).collect();
    click(&mut a, 1);
    a.p.rt.paste_content(rune::ClipboardContent::new("").with_image(rune::ClipboardImage::from_rgba(60, 40, &px).unwrap()));
    a.p.wait(0.5);
    let map = Canvas { id: sandstone::doc::new_id(), name: "Map".into(), space: None, pos: 1.0, ..Default::default() };
    let card = Thing::read(sandstone::doc::new_id(), 1.0, r##"{"is":"card","x":1,"y":0,"w":160,"words":"A card","hue":"grey"}"##).unwrap();
    a.p.rt.state.saver.write(Write::Canvas(map.clone()));
    a.p.rt.state.apps.canvas.all.push(map.clone());
    a.p.rt.state.saver.write(Write::Things { canvas: map.id, put: vec![card], gone: vec![] });
    a.p.wait(0.2);
    let line = a.app().doc.blocks()[1].id;
    a.p.rt.state.doc.select(Sel { anchor: Pos { id: line, at: 0 }, head: Pos { id: line, at: 6 } }, false);
    a.p.rt.invalidate();
    a.p.frames(2);
    a.p.ctrl('b');
    a.p.rt.update(|s, tx| { sandstone::remarks::start(s, tx); });
    a.p.wait(0.2);
    a.p.typed("A remark").key(rune::Key::Enter);
    a.p.wait(0.2);
    until(&mut [&mut a, &mut b], "it is all there", |d| d.iter().all(|d| d.done()));
    let g = a.app().folders.iter().find(|f| f.name == "For guests").unwrap().id;
    a.invites(What::Space(studio), Level::Edit, "bo@example.com");
    a.invites(What::Folder(g), Level::Read, "bo@example.com");
    until(&mut [&mut a, &mut b], "he is asked twice", |d| d[1].app().me().unwrap().invites.len() == 2);
    for i in b.app().me().unwrap().invites.iter().map(|i| i.id).collect::<Vec<_>>() { b.joins(i) }
    until(&mut [&mut a, &mut b], "he has both", |d| d.iter().all(|d| d.done()) && d[1].app().notes.len() == 2);
    opens(&mut b, "Ours");
    click(&mut b, 1);
    b.p.key(rune::Key::End).typed(" and Bo went on");
    until(&mut [&mut a, &mut b], "she sees it", |d| d.iter().all(|d| d.done() && d.all().iter().any(|l| l.contains("Bo went on"))));
    // Cy was there and was removed, so there is more than one key.
    let mut y = Device::new(&s);
    y.sign_in(&s.enter("cy@example.com"));
    a.invites(What::Space(studio), Level::Edit, "cy@example.com");
    until(&mut [&mut a, &mut y], "they are asked", |d| d[1].app().me().is_some_and(|m| !m.invites.is_empty()));
    let i = y.app().me().unwrap().invites[0].id;
    y.joins(i);
    until(&mut [&mut a, &mut b, &mut y], "they are in", |d| d[2].app().notes.iter().any(|h| h.title == "Ours"));
    let p = y.app().me().unwrap().id;
    drop(y);
    a.p.rt.update(move |s, _| sandstone::share::remove(s, studio, p));
    until(&mut [&mut a, &mut b], "there is another key", |d| d.iter().all(|d| d.done()) && s.sql(&format!("SELECT max(n) FROM rings WHERE space_id = {studio}")) != "1");
    opens(&mut a, "Ours");
    click(&mut a, 1);
    a.p.key(rune::Key::End).typed(" with another key");
    c.sign_in(&s.again("ana@example.com"));
    same(&mut [&mut a, &mut c]);
    until(&mut [&mut a, &mut b, &mut c], "it is all there", |d| d.iter().all(|d| d.done()));
    a.p.wait(1.0);
    std::fs::write(to.join("server.sql"), s.dump()).unwrap();
    std::fs::write(to.join("recovery.txt"), sandstone::safe::page(&key, "ana@example.com")).unwrap();
    std::fs::write(to.join("ana.txt"), read(&a).join("\n")).unwrap();
    std::fs::write(to.join("bo.txt"), read(&b).join("\n")).unwrap();
    assert!(std::process::Command::new("cp").arg("-r").arg(s.dir.join("storage/app")).arg(to.join("files")).status().unwrap().success());
    // The phone is somewhere without a connection.
    s.down();
    opens(&mut c, "Ours");
    click(&mut c, 1);
    c.p.key(rune::Key::End).typed(" on the train");
    c.p.wait(1.0);
    drop((a, b, c));
    std::thread::sleep(std::time::Duration::from_millis(500));
}

fn versions() -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/sealed")).unwrap().map(|e| e.unwrap().path()).collect();
    all.sort();
    all
}

#[test]
fn what_every_version_sealed_still_opens() {
    if std::env::var_os("MAKE").is_some() { return }
    let all = versions();
    assert!(!all.is_empty());
    for old in all {
        let version = old.file_name().unwrap().to_str().unwrap().to_owned();
        let Some(s) = Server::with("frozen", Some(&old)) else { return };
        let says = |name: &str| std::fs::read_to_string(old.join(name)).unwrap();
        let open = |name: &str| {
            let to = s.dir.join(name);
            std::fs::copy(old.join(name), &to).unwrap();
            let mut d = careful(Device::of(&s, App::at(&to)));
            d.secret = d.app().saver.hand().with(|x| Ok(x.sync().unwrap().0.query_row("SELECT secret FROM sync", [], |r| r.get::<_, String>(0)).unwrap())).unwrap();
            d
        };
        let sealed = s.sql("SELECT count(*), coalesce(sum(length(data)), 0) FROM updates");
        // The devices as they were.
        let (mut a, mut b) = (open("ana.notes"), open("bo.notes"));
        until(&mut [&mut a, &mut b], &format!("the devices of {version} go on"), |d| d.iter().all(|d| d.done()));
        assert_eq!(read(&a).join("\n"), says("ana.txt"), "{version}");
        assert_eq!(read(&b).join("\n"), says("bo.txt"), "{version}");
        // Everything was lost but the recovery key: all of it comes from our server, and nothing had to be sealed again.
        let mut n = careful(Device::new(&s));
        n.sign_in(&s.again("ana@example.com"));
        until(&mut [&mut n], "it asks", |d| d[0].app().sync.held.letters.is_some());
        if !n.p.rt.elements().iter().any(|e| e.key.as_deref() == Some("safe-type")) { n.p.rt.update(|s, tx| sandstone::safe::open(s, sandstone::safe::Step::Door, tx)); }
        until(&mut [&mut n], "there is a way in", |d| d[0].p.rt.elements().iter().any(|e| e.key.as_deref() == Some("safe-type")));
        n.p.wait(0.3);
        n.p.click("safe-type");
        n.p.wait(0.3);
        n.p.click("safe-file");
        n.p.rt.resolve_file_dialog_files(Some(vec![old.join("recovery.txt")])).unwrap();
        until(&mut [&mut a, &mut b, &mut n], &format!("the recovery key of {version} opens everything"), |d| d.iter().all(|d| d.done()) && read(d[2]) == read(d[0]));
        assert_eq!(read(&n).join("\n"), says("ana.txt"), "{version}");
        assert_eq!(s.sql("SELECT count(*), coalesce(sum(length(data)), 0) FROM updates"), sealed, "{version}: something was sealed again");
        // What was written without a connection comes along, and all of them go on together.
        let mut c = open("phone.notes");
        until(&mut [&mut a, &mut b, &mut n, &mut c], "the words of the phone are everywhere", |d| d.iter().all(|d| d.done() && read(d).iter().any(|l| l.contains("with another key") && l.contains("on the train"))));
        opens(&mut b, "Ours");
        click(&mut b, 1);
        b.p.key(rune::Key::End).typed(" and today");
        until(&mut [&mut a, &mut b, &mut n, &mut c], "all go on", |d| d.iter().all(|d| d.done() && read(d).iter().any(|l| l.contains("and today"))));
        assert_eq!((read(&a), read(&a)), (read(&n), read(&c)));
    }
}
