//! What a later version of Sandstone adds, beside this one. Somebody has a new phone and an old laptop: whatever the phone wrote that
//! this version doesn't know has to be there still when the laptop was at work, and nothing has to be sealed again for it.
mod common;
#[path = "common/server.rs"]
mod server;
#[path = "common/thief.rs"]
mod thief;

use common::*;
use rusqlite::params;
use sandstone::app::App;
use sandstone::sync::book;
use sandstone::sync::keys::{self, Ring};
use server::*;
use thief::*;

/// What a device has written down about something.
fn asks<T: Send + 'static>(d: &Device, f: impl FnOnce(&rusqlite::Connection) -> T + Send + 'static) -> T { d.app().saver.hand().with(move |x| Ok(f(x.sync().unwrap().0))).unwrap() }
fn ring(d: &Device, id: i64) -> Ring { asks(d, move |db| keys::ring(db, id)).unwrap().unwrap() }
fn seal(r: &Ring, about: &str, words: &[u8]) -> String { format!("~{}", rune_base64::STANDARD.encode(&r.newest().seal(about, words))) }

/// The devices hear what the database says now.
fn hear(all: &mut [&mut Device]) {
    for d in all.iter_mut() { sandstone::sync::start(&mut d.p.rt.state, std::sync::Arc::new(|| {})) }
    go_on(all, 1.0);
    until(all, "all is there", |d| d.iter().all(|d| d.done()));
}

/// A detail of something as whoever may read it does.
fn detail(s: &Server, d: &Device, id: i64, name: &str) -> Option<String> {
    let all = s.sql(&format!("SELECT data::json->>'{name}' FROM items WHERE id = {id} AND NOT gone"));
    ring(d, id).open(&format!("item {id} {name}"), &unbox(&all)?).map(|b| String::from_utf8(b).unwrap())
}

fn called(s: &mut sandstone::app::App, id: u64, name: &str) {
    let f = s.folders.iter_mut().find(|f| f.id == id).unwrap();
    f.name = name.into();
    let f = f.clone();
    s.saver.write(sandstone::store::Write::Folder(f));
}

fn canvas_to(s: &mut sandstone::app::App, id: u64, space: u64) {
    let c = s.apps.canvas.all.iter_mut().find(|c| c.id == id).unwrap();
    c.space = Some(space);
    let c = c.clone();
    s.saver.write(sandstone::store::Write::Canvas(c));
}

/// A folder with a note, a canvas, and another device of hers.
fn hers(name: &str) -> Option<(Server, Device, Device, [i64; 3])> {
    let s = Server::start(name)?;
    let mut a = Device::of(&s, with(&["Diary"]));
    a.sign_in(&s.pays("ana@example.com"));
    let mut b = Device::of(&s, App::at(&s.dir.join("b.notes")));
    b.sign_in(&s.again("ana@example.com"));
    let diary = id_of(&a, "Diary");
    let folder = std::rc::Rc::new(std::cell::Cell::new(0));
    let f = folder.clone();
    a.p.rt.update(move |s, tx| {
        f.set(s.add_folder_to("Ideas", None, None));
        s.move_note_to(diary, None, Some(f.get()), tx);
    });
    let c = sandstone::apps::canvas::Canvas { id: sandstone::doc::new_id(), name: "Map".into(), space: None, pos: 1.0, ..Default::default() };
    a.p.rt.state.saver.write(sandstone::store::Write::Canvas(c.clone()));
    a.p.rt.state.apps.canvas.all.push(c.clone());
    a.p.wait(0.2);
    same(&mut [&mut a, &mut b]);
    Some((s, a, b, [folder.get() as i64, diary as i64, c.id as i64]))
}

/// A folder, a note and a canvas have a detail that this version doesn't know. She changes all three, moves them to a shared space where
/// they get other keys, and does it from two devices.
#[test]
fn details_that_a_later_version_adds_stay() {
    let Some((s, mut a, mut b, all)) = hers("details") else { return };
    let at = personal(&a);
    for id in all {
        let mood = seal(&ring(&a, id), &format!("item {id} mood"), br#""calm""#);
        s.sql(&format!("UPDATE spaces SET seq = seq + 1 WHERE id = {at};
            UPDATE items SET seq = (SELECT seq FROM spaces WHERE id = {at}), data = (data::jsonb || '{{\"mood\":\"{mood}\",\"open\":7}}')::text WHERE id = {id}"));
    }
    hear(&mut [&mut a, &mut b]);
    let calm = |s: &Server, d: &Device, when: &str| for id in all {
        assert_eq!(detail(s, d, id, "mood").as_deref(), Some("\"calm\""), "the detail of {id} is lost {when}");
        let open = s.sql(&format!("SELECT data::json->>'open' FROM items WHERE id = {id}"));
        assert!(open == "7" || when == "after a move", "what our server may read is lost {when}");
    };
    calm(&s, &a, "at once");
    let [folder, note, map] = all.map(|x| x as u64);
    a.p.rt.update(move |s, _| { called(s, folder, "Better ideas"); s.add_tag(note, "new"); });
    writes(&mut a, "Diary", " and more");
    same(&mut [&mut a, &mut b]);
    b.p.rt.update(move |s, _| { called(s, folder, "The best ideas"); s.rename_canvas(map, "Chart") });
    same(&mut [&mut a, &mut b]);
    calm(&s, &b, "after changes");
    // Our server takes only what it knows as readable, and it is never older than the newest app. This one doesn't know that detail.
    s.sql("UPDATE items SET data = (data::jsonb - 'open')::text");
    let studio = a.p.rt.state.add_space("Studio");
    until(&mut [&mut a, &mut b], "it is there", |d| d.iter().all(|d| d.done() && d.app().me().unwrap().space(studio as i64).is_some()));
    a.p.rt.update(move |s, tx| { s.move_folder_to(folder, Some(studio), None, None, tx); canvas_to(s, map, studio) });
    same(&mut [&mut a, &mut b]);
    assert_eq!(s.sql(&format!("SELECT count(*) FROM items WHERE space_id = {studio} AND NOT gone")), "3");
    calm(&s, &b, "after a move");
}

/// Versions before canvases were in folders say that one is in none whenever somebody draws on it there. The others know better, and put it
/// back. One that is taken out by somebody stays out.
#[test]
fn an_older_version_takes_no_canvas_out_of_its_folder() {
    let Some((s, mut a, mut b, [folder, _, map])) = hers("older-canvas") else { return };
    let (f, c) = (folder as u64, map as u64);
    a.p.rt.update(move |s, tx| s.move_canvas_to(c, None, Some(f), tx));
    same(&mut [&mut a, &mut b]);
    let parent = |s: &Server| s.sql(&format!("SELECT parent FROM items WHERE id = {map}"));
    let at = |d: &Device| d.app().canvas(c).and_then(|c| c.folder);
    assert_eq!((parent(&s), at(&b)), (folder.to_string(), Some(f)));
    let own = personal(&a);
    let key = seal(&ring(&a, own), &format!("item {map} key"), &ring(&a, map).bytes());
    s.sql(&format!("UPDATE spaces SET seq = seq + 1 WHERE id = {own}; UPDATE items SET data = (data::jsonb || '{{\"key\":\"{key}\"}}')::text, parent = 0, moves = moves + 1, seq = (SELECT seq FROM spaces WHERE id = {own}) WHERE id = {map}"));
    hear(&mut [&mut a, &mut b]);
    until(&mut [&mut a, &mut b], "it is in its folder again", |d| d.iter().all(|d| d.done() && at(d) == Some(f)) && parent(&s) == folder.to_string());
    same(&mut [&mut a, &mut b]);
    a.p.rt.update(move |s, tx| s.move_canvas_to(c, None, None, tx));
    same(&mut [&mut a, &mut b]);
    go_on(&mut [&mut a, &mut b], 1.0);
    assert_eq!((at(&a), at(&b), parent(&s)), (None, None, "0".to_owned()));
    assert_eq!(detail(&s, &a, map, "in"), None);
}

/// There is something that isn't a note, a folder or a canvas. This version can't show it. It stays where it is while the folder around it
/// is renamed, goes to another space, gets another key because somebody was removed, and is emptied.
#[test]
fn things_of_a_kind_that_isnt_known_stay() {
    let Some((s, mut a, mut b, [folder, note, _])) = hers("things") else { return };
    let (at, me) = (personal(&a), who(&s, "ana@example.com"));
    let own = Ring::new();
    let put = |s: &Server, a: &Device, id: i64, parent: i64, space: i64| {
        let (key, name) = (seal(&ring(a, if parent != 0 { parent } else { space }), &format!("item {id} key"), &own.bytes()), seal(&own, &format!("item {id} name"), br#""Budget""#));
        s.sql(&format!("UPDATE spaces SET seq = seq + 2 WHERE id = {space};
            INSERT INTO items (id, space_id, kind, parent, data, by_id, at, seq) VALUES ({id}, {space}, 'sheet', {parent}, '{{\"key\":\"{key}\",\"name\":\"{name}\"}}', {me}, 1, (SELECT seq - 1 FROM spaces WHERE id = {space}));
            INSERT INTO updates (item_id, space_id, seq, data, by_id, payer, at) VALUES ({id}, {space}, (SELECT seq FROM spaces WHERE id = {space}), '\\x{}', {me}, {me}, 1)", hex(&own.newest().seal(&format!("body {id}"), b"cells"))));
    };
    put(&s, &a, 8801, folder, at);
    put(&s, &a, 8802, 0, at);
    hear(&mut [&mut a, &mut b]);
    // Whoever can open what is around it finds its key, its name and what is in it.
    let there = |s: &Server, d: &Device, id: i64, when: &str| {
        let r = rows(s, 4, &format!("SELECT kind, parent, space_id, data::json->>'key' FROM items WHERE id = {id} AND NOT gone"));
        assert!(!r.is_empty(), "{id} is gone {when}");
        let around: i64 = if r[0][1] != "0" { r[0][1].parse().unwrap() } else { r[0][2].parse().unwrap() };
        let k = Ring::read(&ring(d, around).open(&format!("item {id} key"), &unbox(&r[0][3]).unwrap()).unwrap_or_else(|| panic!("the key of {id} doesn't open {when}"))).unwrap();
        let name = unbox(&s.sql(&format!("SELECT data::json->>'name' FROM items WHERE id = {id}"))).unwrap();
        assert_eq!(k.open(&format!("item {id} name"), &name).unwrap(), br#""Budget""#, "{when}");
        for r in rows(s, 1, &format!("SELECT encode(data, 'hex') FROM updates WHERE item_id = {id}")) { assert_eq!(k.open(&format!("body {id}"), &bytes(&r[0])).unwrap(), b"cells", "{when}") }
        assert_eq!(s.sql(&format!("SELECT count(*) FROM updates WHERE item_id = {id}")), "1");
        r[0][2].parse::<i64>().unwrap()
    };
    for id in [8801, 8802] { there(&s, &a, id, "at once"); }
    let f = folder as u64;
    a.p.rt.update(move |s, _| called(s, f, "Better ideas"));
    writes(&mut b, "Diary", " and more");
    same(&mut [&mut a, &mut b]);
    // To a shared space, and then somebody is removed there.
    let mut m = Device::new(&s);
    m.sign_in(&s.pays("mallory@example.com"));
    until(&mut [&mut m], "they are there", |d| d[0].done());
    let studio = shared(&mut a, &mut m);
    until(&mut [&mut a, &mut b], "it is there", |d| d.iter().all(|d| d.done() && d.app().me().unwrap().space(studio).is_some()));
    a.p.rt.update(move |s, tx| s.move_folder_to(f, Some(studio as u64), None, None, tx));
    same(&mut [&mut a, &mut b]);
    assert_eq!(there(&s, &a, 8801, "after a move"), studio);
    put(&s, &a, 8803, 0, studio);
    hear(&mut [&mut a, &mut b, &mut m]);
    let p = who(&s, "mallory@example.com").parse().unwrap();
    a.p.rt.update(move |s, _| sandstone::share::remove(s, studio as u64, p));
    until(&mut [&mut a, &mut b], "there is another key", |d| d.iter().all(|d| d.done()) && s.sql(&format!("SELECT max(n) FROM rings WHERE space_id = {studio}")) != "1");
    writes(&mut a, "Diary", " and again");
    same(&mut [&mut a, &mut b]);
    for id in [8801, 8802, 8803] { there(&s, &b, id, "after somebody was removed"); }
    // Everything this version knows is taken out of the folder, and the folder is thrown away.
    let n = note as u64;
    a.p.rt.update(move |s, tx| { s.move_note_to(n, None, None, tx); s.remove_folder(f, tx) });
    same(&mut [&mut a, &mut b]);
    go_on(&mut [&mut a, &mut b], 1.0);
    for id in [8801, 8802, 8803] { there(&s, &b, id, "after its folder was removed"); }
    // The laptop starts anew and hears all of it once more.
    asks(&a, |db| book::hear_all(db).unwrap());
    hear(&mut [&mut a, &mut b]);
    for id in [8801, 8802, 8803] { there(&s, &a, id, "after hearing it again"); }
}

/// A later version writes on the list of who is trusted what this one doesn't know. It is there still when this one wrote on it.
#[test]
fn lines_that_arent_known_stay_on_the_list() {
    let Some((s, mut a, mut b, _)) = hers("lines") else { return };
    let studio = a.p.rt.state.add_space("Studio") as i64;
    until(&mut [&mut a, &mut b], "it is there", |d| d.iter().all(|d| d.done() && d.app().me().unwrap().space(studio).is_some()));
    let at = personal(&a);
    asks(&a, move |db| for space in [at, studio] { for w in ["q 5", "seal 7 8", "alone"] { db.execute("INSERT INTO said (space, what, value, told) VALUES (?1, ?2, 'later', 0)", params![space, w]).unwrap(); } });
    let on = |d: &Device| asks(d, |db| db.query_row("SELECT count(*) FROM said WHERE value = 'later' AND told = 1", [], |r| r.get::<_, i64>(0)).unwrap());
    poke(&mut a);
    until(&mut [&mut a, &mut b], "both have them", |d| d.iter().all(|d| on(d) == 6));
    // The other device writes on both: somebody comes in, and is removed again.
    let mut m = Device::new(&s);
    m.sign_in(&s.pays("mallory@example.com"));
    until(&mut [&mut m], "they are there", |d| d[0].done());
    b.invites(What::Space(studio as u64), Level::Edit, "mallory@example.com");
    until(&mut [&mut a, &mut b, &mut m], "the invitation came", |d| !d[2].app().me().unwrap().invites.is_empty());
    let i = m.app().me().unwrap().invites[0].id;
    m.joins(i);
    until(&mut [&mut a, &mut b, &mut m], "all are in it", |d| d.iter().all(|d| d.done()) && d[1].app().me().unwrap().space(studio).unwrap().people.len() == 2);
    let p = who(&s, "mallory@example.com").parse().unwrap();
    b.p.rt.update(move |s, _| sandstone::share::remove(s, studio as u64, p));
    until(&mut [&mut a, &mut b], "there is another key", |d| d.iter().all(|d| d.done()) && s.sql(&format!("SELECT max(n) FROM rings WHERE space_id = {studio}")) != "1");
    go_on(&mut [&mut a, &mut b], 1.0);
    // Whoever removed somebody makes a key of their own, also when another device was faster. Then it is over.
    assert!(["2", "3"].contains(&s.sql(&format!("SELECT max(n) FROM rings WHERE space_id = {studio}")).as_str()));
    assert_eq!((on(&a), on(&b)), (6, 6));
    // A new device reads the list from our server alone.
    let mut c = Device::new(&s);
    c.sign_in(&s.again("ana@example.com"));
    until(&mut [&mut a, &mut b, &mut c], "they are on it", |d| on(d[2]) == 6);
}

/// The phone seals in another way that this version can't open. The laptop keeps that aside and writes nothing over it, everything else goes
/// on, and once it can open them all of it is there without anybody sending or sealing anything again.
#[test]
fn boxes_of_a_later_kind_wait() {
    let Some((mut s, mut a, b, [folder, note, _])) = hers("boxes") else { return };
    let f = folder as u64;
    // The words and a name go out as they are, and on the way they turn into boxes of kind 2.
    s.down();
    writes(&mut a, "Diary", " from the phone");
    a.p.rt.update(move |s, _| called(s, f, "Phone ideas"));
    s.back();
    let had: i64 = s.sql(&format!("SELECT coalesce(max(seq), 0) FROM updates WHERE item_id = {note}")).parse().unwrap();
    let was = b.all();
    let secret = b.secret.clone();
    drop(b);
    until(&mut [&mut a], "it is out", |d| d[0].done());
    let kind = |s: &Server, from: u8, to: u8| s.sql(&format!("UPDATE updates SET data = set_byte(data, 0, {to}) WHERE item_id = {note} AND seq > {had} AND get_byte(data, 0) = {from}"));
    kind(&s, 1, 2);
    let name = s.sql(&format!("SELECT data::json->>'name' FROM items WHERE id = {folder}"));
    let mut later = unbox(&name).unwrap();
    later[0] = 2;
    s.sql(&format!("UPDATE items SET data = replace(data, '{name}', '~{}') WHERE id = {folder}", rune_base64::STANDARD.encode(&later)));
    let mut b = Device::of(&s, App::at(&s.dir.join("b.notes")));
    b.secret = secret;
    go_on(&mut [&mut a, &mut b], 2.0);
    assert_eq!(b.all(), was, "nothing that can't be opened is shown");
    // Another note goes on as ever, and what is written in this one meanwhile is kept here.
    adds(&mut b, personal(&a), "Other\nas ever");
    writes(&mut b, "Diary", " from the laptop");
    until(&mut [&mut a, &mut b], "the other one is there", |d| d[0].all().concat().contains("as ever"));
    go_on(&mut [&mut a, &mut b], 1.0);
    assert_eq!(s.sql(&format!("SELECT count(*) FROM updates WHERE item_id = {note} AND seq > {had} AND get_byte(data, 0) = 1")), "0", "it wrote over what it can't read");
    // Now it is a version that knows them.
    asks(&b, |db| {
        let all: Vec<(i64, String, Vec<u8>)> = db.prepare("SELECT n, head, data FROM shut").unwrap().query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap().map(Result::unwrap).collect();
        assert!(all.len() >= 2, "both were kept");
        for (n, head, mut data) in all {
            if data.first() == Some(&2) { data[0] = 1 }
            db.execute("UPDATE shut SET data = ?2, head = ?3 WHERE n = ?1", params![n, data, head]).unwrap();
        }
    });
    kind(&s, 2, 1);
    s.sql(&format!("UPDATE items SET data = replace(data, '~{}', '{name}') WHERE id = {folder}", rune_base64::STANDARD.encode(&later)));
    asks(&b, |db| { keys::try_again(db).unwrap(); book::hear_all(db).unwrap() });
    hear(&mut [&mut a, &mut b]);
    same(&mut [&mut a, &mut b]);
    let all = b.all().concat();
    for w in ["from the phone", "from the laptop", "as ever"] { assert!(all.contains(w), "“{w}” is lost: {all}") }
    assert_eq!(b.app().folder(f).unwrap().name, "Phone ideas");
}

/// Writes something into the document of a note or a canvas as a later version does, and sends it.
fn as_later(d: &mut Device, item: i64, f: impl FnOnce(&loro::LoroDoc) + Send + 'static) {
    asks(d, move |db| {
        let data: Vec<u8> = db.query_row("SELECT data FROM docs WHERE item = ?1", [item], |r| r.get(0)).unwrap();
        let doc = sandstone::sync::shape::doc(Some(&data), sandstone::doc::new_id()).unwrap();
        f(&doc);
        doc.commit();
        db.execute("UPDATE docs SET v = v + 1, data = ?2 WHERE item = ?1", params![item, doc.export(loro::ExportMode::snapshot()).unwrap()]).unwrap();
        db.execute("UPDATE sync SET turn = turn + 1", []).unwrap();
        db.execute("INSERT OR REPLACE INTO changed (item, kind, n) SELECT item, kind, (SELECT turn FROM sync) FROM known WHERE item = ?1", [item]).unwrap();
    });
    poke(d);
}

/// What the document of something says on this device.
fn says(d: &Device, item: i64) -> String {
    asks(d, move |db| {
        let data: Vec<u8> = db.query_row("SELECT data FROM docs WHERE item = ?1", [item], |r| r.get(0)).unwrap();
        format!("{:?}", sandstone::sync::shape::doc(Some(&data), 1).unwrap().get_deep_value())
    })
}

/// A later version writes how long an event takes into its note, and how far a card on a canvas is turned. This version knows neither. It
/// writes in the note, pins it and moves the card, and both are still there.
#[test]
fn what_a_later_version_says_about_a_note_stays() {
    use sandstone::apps::canvas::{Thing, What};
    let Some((_s, mut a, mut b, [_, note, map])) = hers("facts") else { return };
    let one = sandstone::doc::new_id();
    let card = move |x: f32| Thing { id: one, pos: 1.0, what: What::Card { at: [x, 0.0], wide: 200.0, tall: Some(90.0), words: "Lisbon".into(), hue: sandstone::apps::canvas::Hue::Yellow } };
    a.p.rt.state.saver.write(sandstone::store::Write::Things { canvas: map as u64, put: vec![card(0.0)], gone: vec![] });
    poke(&mut a);
    same(&mut [&mut a, &mut b]);
    until(&mut [&mut a, &mut b], "the card is there", |d| d.iter().all(|d| says(d, map).contains("Lisbon")));
    as_later(&mut a, note, |doc| doc.get_map("facts").insert("later", "l=60").unwrap());
    as_later(&mut a, map, move |doc| doc.get_map("things").ensure_mergeable_map(&format!("{one:x}")).unwrap().insert(".turned", "30").unwrap());
    until(&mut [&mut a, &mut b], "both came", |d| d.iter().all(|d| d.done()) && says(d[1], note).contains("l=60") && says(d[1], map).contains(".turned"));
    // The older one is at work, also after it was closed and has nothing in its hand any more.
    asks(&b, |_| ());
    writes(&mut b, "Diary", " and more");
    let n = note as u64;
    b.p.rt.state.pin(n);
    // Without a height, which it does know, so that this goes.
    b.p.rt.state.saver.write(sandstone::store::Write::Things { canvas: map as u64, put: vec![Thing { what: What::Card { at: [40.0, 0.0], wide: 200.0, tall: None, words: "Lisbon".into(), hue: sandstone::apps::canvas::Hue::Yellow }, ..card(40.0) }], gone: vec![] });
    poke(&mut b);
    same(&mut [&mut a, &mut b]);
    until(&mut [&mut a, &mut b], "the card moved", |d| d.iter().all(|d| d.done() && says(d, map).contains("40")));
    for d in [&a, &b] {
        assert!(says(d, note).contains("l=60"), "what a later version said about the note is lost");
        assert!(says(d, map).contains(".turned") && !says(d, map).contains("\".h\""), "{}", says(d, map));
        assert!(d.app().note(n).unwrap().pinned && d.all().concat().contains("and more"));
    }
}

/// The same with a canvas that was put in a folder on the device that was updated first.
#[test]
fn a_canvas_is_in_its_folder_after_the_update() {
    // The second time somebody drew on it there before the update, so that device believes that it is in no folder.
    for (name, drew) in [("canvas-learned", false), ("canvas-drawn", true)] { learns_of_a_canvas(name, drew) }
}

fn learns_of_a_canvas(name: &str, drew: bool) {
    let Some((s, mut a, mut b, [folder, _, map])) = hers(name) else { return };
    let (f, c) = (folder as u64, map as u64);
    a.p.rt.update(move |s, tx| s.move_canvas_to(c, None, Some(f), tx));
    same(&mut [&mut a, &mut b]);
    let file = s.dir.join("b.notes");
    let was = Device::of(&s, App::new(Box::new(sandstone::store::Sqlite::in_memory().unwrap())));
    let secret = std::mem::replace(&mut b, was).secret;
    let db = rusqlite::Connection::open(&file).unwrap();
    if drew { assert_eq!(db.execute("UPDATE known SET parent = 0, lock = 'another' WHERE item = ?1", [map]).unwrap(), 1) }
    db.execute_batch("ALTER TABLE canvases DROP COLUMN folder; PRAGMA user_version = 27").unwrap();
    drop(db);
    b = Device::of(&s, App::at(&file));
    b.secret = secret;
    let at = |d: &Device| d.app().canvas(c).and_then(|c| c.folder);
    assert_eq!(at(&b), Some(f), "at once");
    until(&mut [&mut a, &mut b], "it says so too", |d| d.iter().all(|d| d.done()) && asks(d[1], move |db| db.query_row("SELECT parent FROM known WHERE item = ?1", [map], |r| r.get::<_, i64>(0))).unwrap() == folder);
    b.p.rt.update(move |s, _| s.rename_canvas(c, "Chart"));
    same(&mut [&mut a, &mut b]);
    go_on(&mut [&mut a, &mut b], 1.0);
    assert!([&a, &b].iter().all(|d| at(d) == Some(f) && d.app().canvas(c).unwrap().name == "Chart"));
}

/// One device was updated first, and gave a project a due date, an update and a template. The other one heard all of that while it didn't know
/// what it is. Updated, it shows it, and nothing of it goes when it changes something.
#[test]
fn what_came_before_the_update_is_there_after_it() {
    let Some((s, mut a, mut b, [folder, note, _])) = hers("learned") else { return };
    let (f, n) = (folder as u64, note as u64);
    let kept = a.p.rt.state.add_folder("Templates", None);
    a.p.rt.update(move |s, _| {
        s.change_folder(f, |x| (x.project, x.due) = (Some(sandstone::project::Health::Unsaid), Some(30_000)));
        s.change_folder(kept, |x| x.templates = true);
    });
    a.p.rt.update(move |s, tx| sandstone::updates::open(s, f, tx));
    a.p.frames(3);
    a.p.click("say-stuck");
    a.p.click("update-words");
    a.p.typed("The texts are missing");
    a.p.click("update-go");
    let there = |d: &Device| d.app().folder(f).is_some_and(|x| x.due == Some(30_000)) && d.app().folder(kept).is_some_and(|x| x.templates) && sandstone::updates::of(d.app(), f).len() == 1;
    until(&mut [&mut a, &mut b], "both have it", |d| d.iter().all(|d| d.done() && there(d)));
    let said = sandstone::updates::of(a.app(), f)[0].0.id;
    // The file of the other one as 1.1.3 left it.
    let file = s.dir.join("b.notes");
    let was = Device::of(&s, App::new(Box::new(sandstone::store::Sqlite::in_memory().unwrap())));
    let secret = std::mem::replace(&mut b, was).secret;
    let db = rusqlite::Connection::open(&file).unwrap();
    let all: Vec<String> = db.prepare("SELECT name FROM sqlite_master WHERE type = 'trigger' AND tbl_name IN ('notes', 'folders', 'canvases')").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    for t in all { db.execute_batch(&format!("DROP TRIGGER {t}")).unwrap() }
    db.execute_batch("ALTER TABLE folders DROP COLUMN due; ALTER TABLE folders DROP COLUMN templates; ALTER TABLE notes DROP COLUMN said; ALTER TABLE notes DROP COLUMN times; ALTER TABLE canvases DROP COLUMN folder; DROP TABLE unread; PRAGMA user_version = 23").unwrap();
    drop(db);
    // It is updated, and somebody renames the project and writes in the update right away.
    b = Device::of(&s, App::at(&file));
    b.secret = secret;
    assert!(there_folders(&b, f, kept), "the due date and the template are there at once");
    b.p.rt.update(move |s, _| s.change_folder(f, |x| x.name = "Better ideas".into()));
    b.p.rt.state.pin(said);
    writes(&mut b, "Diary", " and more");
    until(&mut [&mut a, &mut b], "it is all there", |d| d.iter().all(|d| d.done() && there(d) && d.app().folder(f).unwrap().name == "Better ideas"));
    same(&mut [&mut a, &mut b]);
    go_on(&mut [&mut a, &mut b], 1.0);
    for d in [&a, &b] {
        assert!(there(d));
        assert_eq!(sandstone::updates::of(d.app(), f)[0].1.health, sandstone::project::Health::Stuck);
        assert!(d.app().note(said).unwrap().pinned && d.app().note(n).is_some());
    }
    assert_eq!(asks(&b, |db| db.query_row("SELECT count(*) FROM unread", [], |r| r.get::<_, i64>(0)).unwrap()), 0);
}

fn there_folders(d: &Device, f: u64, kept: u64) -> bool { d.app().folder(f).is_some_and(|x| x.due == Some(30_000)) && d.app().folder(kept).is_some_and(|x| x.templates) }

/// How long an event goes on, how it repeats and when it reminds come to the other device, and also to one that heard of it before its update.
#[test]
fn an_event_is_the_same_on_every_device_and_after_an_update() {
    use sandstone::times::{Remind, Times};
    let Some((s, mut a, mut b, [_, note, _])) = hers("events") else { return };
    let n = note as u64;
    let want = Times { long: 90, every: sandstone::plan::Every::read("w1.1"), until: Some(21_000), skip: vec![20_822], remind: Remind::Before(30) };
    let t = want.clone();
    a.p.rt.state.place(n, |h| h.date = Some(sandstone::when::Date { day: 20_815, minute: Some(600) }));
    a.p.rt.state.place(n, move |h| h.times = t);
    poke(&mut a);
    let has = |d: &Device, t: &Times| d.app().note(n).is_some_and(|h| h.times == *t && h.date.is_some());
    until(&mut [&mut a, &mut b], "both have it", |d| d.iter().all(|d| d.done() && has(d, &want)));
    // One changes the end and the other the reminder, at the same moment.
    a.p.rt.state.place(n, |h| h.times.long = 60);
    b.p.rt.state.place(n, |h| h.times.remind = Remind::Never);
    poke(&mut a);
    poke(&mut b);
    let want = Times { long: 60, remind: Remind::Never, ..want };
    until(&mut [&mut a, &mut b], "both changes stay", |d| d.iter().all(|d| d.done() && has(d, &want)));
    // The file of the other one as 1.1.5 left it.
    let file = s.dir.join("b.notes");
    let was = Device::of(&s, App::new(Box::new(sandstone::store::Sqlite::in_memory().unwrap())));
    let secret = std::mem::replace(&mut b, was).secret;
    let db = rusqlite::Connection::open(&file).unwrap();
    let all: Vec<String> = db.prepare("SELECT name FROM sqlite_master WHERE type = 'trigger' AND tbl_name IN ('notes', 'canvases')").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    for t in all { db.execute_batch(&format!("DROP TRIGGER {t}")).unwrap() }
    db.execute_batch("ALTER TABLE notes DROP COLUMN times; ALTER TABLE canvases DROP COLUMN folder; PRAGMA user_version = 25").unwrap();
    drop(db);
    b = Device::of(&s, App::at(&file));
    b.secret = secret;
    b.p.rt.state.pin(n);
    writes(&mut b, "Diary", " and more");
    until(&mut [&mut a, &mut b], "it is all there", |d| d.iter().all(|d| d.done() && has(d, &want) && d.app().note(n).unwrap().pinned));
    go_on(&mut [&mut a, &mut b], 1.0);
    same(&mut [&mut a, &mut b]);
    for d in [&a, &b] { assert!(has(d, &want)) }
}
