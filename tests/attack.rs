//! Somebody has our whole server and changes in it whatever they like, together with a person or a device of their own. They open
//! everything that any key they can get opens. What Ana writes is never in there.
mod common;
#[path = "common/server.rs"]
mod server;
#[path = "common/thief.rs"]
mod thief;

use common::*;
use sandstone::app::App;
use sandstone::lock::{Key, Pair};
use sandstone::share::What;
use sandstone::spaces::Within;
use sandstone::sync::keys::{self, Ring};
use sandstone::sync::wire::Level;
use server::*;
use thief::*;

/// Whether the space got another key. The server asks for one when somebody is removed, and the device that removed them makes one in any
/// case, so it can be one more than that.
fn turned(s: &Server, id: i64, n: i64) -> bool { s.sql(&format!("SELECT ring FROM spaces WHERE id = {id}")).parse::<i64>().unwrap() >= n }

/// The thief can read what they were given. Without this the others would say nothing.
#[test]
fn the_thief_reads_what_they_may() {
    let Some((s, mut a, mut m)) = two("thief", &["Private plan"]) else { return };
    let id = shared(&mut a, &mut m);
    adds(&mut a, id, "For the two of us\nwith quicksilver");
    until(&mut [&mut a, &mut m], "it is there", |d| d.iter().all(|d| d.done()) && d[1].app().notes.len() == 1);
    let mut t = Thief::with(&m);
    let all = t.reads(&s);
    assert!(all.contains("quicksilver") && !all.contains("Private plan"), "{} keys", t.keys.len());
    assert!(!Thief::default().reads(&s).contains("quicksilver"), "the server alone reads nothing");
    let all = Thief::with(&a).reads(&s);
    assert!(all.contains("quicksilver") && all.contains("words of Private plan"));
}

/// The server puts Mallory into Personal, as a member and as a guest of one note, with a new key asked for.
#[test]
fn somebody_is_put_into_a_space() {
    let Some((s, mut a, mut m)) = two("putin", &["Diary"]) else { return };
    let (at, note, them) = (personal(&a), id_of(&a, "Diary"), who(&s, "mallory@example.com"));
    s.sql(&format!("INSERT INTO members (space_id, user_id, at) VALUES ({at}, {them}, 1); UPDATE spaces SET turn = true WHERE id = {at}"));
    poke(&mut a); poke(&mut m);
    go_on(&mut [&mut a, &mut m], 1.5);
    writes(&mut a, "Diary", " zebra");
    go_on(&mut [&mut a, &mut m], 1.5);
    s.sql(&format!("DELETE FROM members WHERE user_id = {them} AND space_id = {at}; INSERT INTO guests (space_id, item_id, user_id, level, at) VALUES ({at}, {note}, {them}, 3, 1)"));
    poke(&mut a); poke(&mut m);
    go_on(&mut [&mut a, &mut m], 1.5);
    writes(&mut a, "Diary", " okapi");
    go_on(&mut [&mut a, &mut m], 1.5);
    safe(&mut Thief::default(), &s, Some(&m), &["zebra", "okapi", "words of Diary"]);
    assert!(a.all().concat().contains("zebra okapi"));
}

/// Mallory is in one space of hers. The server says that this one is Personal, so that everything private would go there.
#[test]
fn another_space_is_called_personal() {
    let Some((s, mut a, mut m)) = two("personal", &["Diary"]) else { return };
    let (at, id) = (personal(&a), shared(&mut a, &mut m));
    s.sql(&format!("UPDATE spaces SET personal = (id = {id}) WHERE id IN ({at}, {id})"));
    poke(&mut a);
    go_on(&mut [&mut a, &mut m], 1.5);
    a.p.rt.update(|s, tx| s.new_note(tx));
    a.p.wait(0.2);
    a.p.typed("Only mine\nzebra");
    a.p.wait(0.6);
    writes(&mut a, "Diary", " okapi");
    go_on(&mut [&mut a, &mut m], 2.0);
    // After it starts again too, when nothing but the disk says what it was.
    sandstone::sync::start(&mut a.p.rt.state, std::sync::Arc::new(|| {}));
    go_on(&mut [&mut a, &mut m], 2.0);
    safe(&mut Thief::default(), &s, Some(&m), &["zebra", "okapi", "words of Diary", "Only mine"]);
}

/// The server moves a private note into the space where Mallory is, with a key in a box that Mallory made.
#[test]
fn a_note_is_moved_by_the_server() {
    let Some((s, mut a, mut m)) = two("moved", &["Diary", "Letters"]) else { return };
    let id = shared(&mut a, &mut m);
    let ring = m.app().saver.hand().with(move |x| keys::ring(x.sync().unwrap().0, id)).unwrap().unwrap();
    let (diary, letters) = (id_of(&a, "Diary"), id_of(&a, "Letters"));
    let theirs = Ring::new();
    let fake = ring.words(&format!("item {diary} key"), "");
    let made = format!("~{}", rune_base64::STANDARD.encode(&ring.newest().seal(&format!("item {diary} key"), &theirs.bytes())));
    assert_ne!(fake, made);
    // One with their key, and one as it is.
    s.sql(&format!("UPDATE spaces SET seq = seq + 2 WHERE id = {id};
        UPDATE items SET space_id = {id}, parent = 0, moves = moves + 1, seq = (SELECT seq FROM spaces WHERE id = {id}), data = json_build_object('key', '{made}')::text WHERE id = {diary};
        UPDATE items SET space_id = {id}, parent = 0, moves = moves + 1, seq = (SELECT seq FROM spaces WHERE id = {id}) WHERE id = {letters}"));
    // It hears that after the next connection.
    sandstone::sync::start(&mut a.p.rt.state, std::sync::Arc::new(|| {}));
    go_on(&mut [&mut a, &mut m], 2.0);
    writes(&mut a, "Diary", " zebra");
    writes(&mut a, "Letters", " okapi");
    go_on(&mut [&mut a, &mut m], 2.5);
    let mut t = Thief::default();
    t.ring(&theirs.bytes());
    safe(&mut t, &s, Some(&m), &["zebra", "okapi", "words of Diary", "words of Letters"]);
    assert!(a.all().concat().contains("zebra") && a.all().concat().contains("okapi"), "something of hers is lost: {:#?}", a.all());
}

/// The server says that notes are public and that there is a calendar link. Nobody chose that.
#[test]
fn pages_and_links_that_nobody_asked_for() {
    let Some((s, mut a, mut m)) = two("nopage", &["Diary"]) else { return };
    let (note, me) = (id_of(&a, "Diary"), who(&s, "ana@example.com"));
    s.sql(&format!("INSERT INTO pages (item_id, slug, data, by_id, at) VALUES ({note}, 'abcdefgh', '{{}}', {me}, 1)"));
    poke(&mut a);
    go_on(&mut [&mut a, &mut m], 1.0);
    writes(&mut a, "Diary", " zebra");
    go_on(&mut [&mut a, &mut m], 5.0);
    safe(&mut Thief::default(), &s, Some(&m), &["zebra", "words of Diary"]);
}

/// Mallory may make a note a page on the web as long as they are a member, and that stays. What they say after Ana removed them counts for
/// nothing, also when they said it before their device heard of that.
#[test]
fn a_page_made_before_and_after_they_are_removed() {
    let Some(s) = Server::start("pagegone") else { return };
    let theirs = Way::to(&s.url);
    let mut a = Device::of(&s, with(&["Diary"]));
    a.sign_in(&s.pays("ana@example.com"));
    let mut m = Device::at(&theirs.url, App::new(Box::new(sandstone::store::Sqlite::in_memory().unwrap())));
    m.sign_in(&s.pays("mallory@example.com"));
    until(&mut [&mut a, &mut m], "both are there", |d| d.iter().all(|d| d.done()));
    let id = shared(&mut a, &mut m);
    adds(&mut a, id, "First\nas it was");
    adds(&mut a, id, "Second\nas it was");
    until(&mut [&mut a, &mut m], "both have it", |d| d.iter().all(|d| d.done()) && d[1].app().notes.len() == 2);
    let (first, second) = (id_of(&a, "First") as i64, id_of(&a, "Second") as i64);
    let page = |d: &Device, note: i64| d.app().saver.hand().with(move |x| keys::publish(x.sync().unwrap().0, id, note, true)).unwrap();
    let has = |d: &Device, note: i64| d.app().saver.hand().with(move |x| Ok(x.sync().unwrap().0.prepare("SELECT 1 FROM said WHERE space = ?1 AND what = ?2 AND NOT off").unwrap().exists((id, format!("p {note}"))).unwrap())).unwrap();
    page(&m, first);
    poke(&mut m);
    until(&mut [&mut a, &mut m], "Ana hears of the first", |d| has(d[0], first));
    theirs.shut();
    page(&m, second);
    let p: i64 = who(&s, "mallory@example.com").parse().unwrap();
    a.p.rt.update(move |s, _| sandstone::share::remove(s, id as u64, p));
    until(&mut [&mut a], "they are out", |d| turned(&s, id, 2) && d[0].done());
    theirs.open();
    sandstone::sync::start(&mut m.p.rt.state, std::sync::Arc::new(|| {}));
    go_on(&mut [&mut a, &mut m], 3.0);
    assert!(has(&a, first), "what they did as a member is gone");
    assert!(!has(&a, second), "they made a page after they were removed");
}

/// The server throws away the keys of a space, or says that Ana began again, and gives a key of its own instead.
#[test]
fn the_keys_are_said_to_be_gone() {
    let Some((s, mut a, mut m)) = two("nokeys", &["Diary"]) else { return };
    let (at, me) = (personal(&a), who(&s, "ana@example.com"));
    // There was never any key.
    s.sql(&format!("DELETE FROM rings WHERE space_id = {at}; UPDATE spaces SET ring = 0, roster = NULL, turn = false WHERE id = {at}"));
    poke(&mut a);
    go_on(&mut [&mut a, &mut m], 1.5);
    writes(&mut a, "Diary", " zebra");
    go_on(&mut [&mut a, &mut m], 1.5);
    // Ana has another public key by now, which is the one of the thief, and so is the key of the space.
    let fake = Pair::new();
    let theirs = Key::new();
    let sealed = fake.wrap(&fake.public, &format!("space {at} 1"), &theirs).unwrap();
    let real = a.app().me().unwrap().public.unwrap();
    let to_her = fake.wrap(&real, &format!("space {at} 1"), &theirs).unwrap();
    for (public, b) in [(fake.public, sealed), (real, to_her)] {
        s.sql(&format!("DELETE FROM rings WHERE space_id = {at}; UPDATE users SET public = '\\x{}' WHERE id = {me}; UPDATE spaces SET ring = 1, roster = NULL WHERE id = {at};
            INSERT INTO rings (space_id, n, by_id, at) VALUES ({at}, 1, {me}, 1); INSERT INTO ring_boxes (space_id, n, user_id, box, by_id, giver) VALUES ({at}, 1, {me}, '\\x{}', {me}, '\\x{}')", hex(&public.0), hex(&b), hex(&fake.public.0)));
        poke(&mut a);
        go_on(&mut [&mut a, &mut m], 1.5);
        writes(&mut a, "Diary", " okapi");
        go_on(&mut [&mut a, &mut m], 1.5);
    }
    let mut t = Thief { pairs: vec![fake], ..Thief::default() };
    t.ring(theirs.bytes());
    safe(&mut t, &s, Some(&m), &["zebra", "okapi", "words of Diary"]);
    assert!(a.all().concat().contains("zebra okapi"));
}

/// Mallory was removed. The server puts them back, and says that the key from before is still the newest.
#[test]
fn somebody_who_was_removed_stays_out() {
    let Some((s, mut a, mut m)) = two("stayout", &["Diary"]) else { return };
    let (id, them) = (shared(&mut a, &mut m), who(&s, "mallory@example.com"));
    adds(&mut a, id, "Work\nas it was");
    until(&mut [&mut a, &mut m], "both have it", |d| d.iter().all(|d| d.done()) && d[1].app().notes.len() == 1);
    let mut t = Thief::with(&m);
    let mark = |s: &Server| s.sql(&format!("SELECT box_n FROM (SELECT max(n) AS box_n FROM rings WHERE space_id = {id}) x"));
    assert_eq!(mark(&s), "1");
    let p: i64 = them.parse().unwrap();
    a.p.rt.update(move |s, _| sandstone::share::remove(s, id as u64, p));
    until(&mut [&mut a], "there is another key", |_| turned(&s, id, 2));
    until(&mut [&mut a], "all is sealed with it", |d| d[0].done());
    // Back in, as if nothing had happened.
    s.sql(&format!("INSERT INTO members (space_id, user_id, at) VALUES ({id}, {them}, 1); UPDATE spaces SET turn = false WHERE id = {id}"));
    poke(&mut a); poke(&mut m);
    go_on(&mut [&mut a, &mut m], 1.5);
    writes(&mut a, "Work", " zebra");
    go_on(&mut [&mut a, &mut m], 1.5);
    // And the first key again as the newest, with the box that Ana made for herself at that time.
    s.sql(&format!("DELETE FROM rings WHERE space_id = {id} AND n > 1; UPDATE spaces SET ring = 1 WHERE id = {id}"));
    poke(&mut a);
    sandstone::sync::start(&mut a.p.rt.state, std::sync::Arc::new(|| {}));
    go_on(&mut [&mut a, &mut m], 2.0);
    writes(&mut a, "Work", " okapi");
    adds(&mut a, id, "Quagga\nafter that");
    go_on(&mut [&mut a, &mut m], 2.0);
    t.takes(&m);
    let all = t.reads(&s);
    assert!(all.contains("as it was"), "what they had they still have");
    for w in ["zebra", "okapi", "Quagga"] { assert!(!all.contains(w), "they read “{w}”") }
}

/// The public key of somebody she shares with is another one from now on. That happens, and she is asked first.
#[test]
fn a_friend_with_another_key_is_asked_about() {
    let Some((s, mut a, mut b)) = two("otherkey", &["Diary"]) else { return };
    let (id, them) = (shared(&mut a, &mut b), who(&s, "mallory@example.com"));
    let fake = Pair::new();
    s.sql(&format!("UPDATE users SET public = '\\x{}' WHERE id = {them}; DELETE FROM ring_boxes WHERE user_id = {them}; UPDATE spaces SET turn = true WHERE id = {id}", hex(&fake.public.0)));
    poke(&mut a);
    a.kind = false;
    until(&mut [&mut a], "she is asked", |d| d[0].app().sync.held.strangers.iter().any(|x| x.1.to_string() == them));
    adds(&mut a, id, "Work\nzebra");
    go_on(&mut [&mut a], 2.0);
    let mut t = Thief { pairs: vec![fake], ..Thief::default() };
    safe(&mut t, &s, None, &["zebra", "words of Diary"]);
}

/// A new device asks to be let in. Between the moment she sees its letters and the one she presses, the server puts another one there.
#[test]
fn a_device_changes_while_she_looks() {
    let Some((s, mut a, _m)) = two("swapped", &["Diary"]) else { return };
    a.kind = false;
    let mut b = Device::new(&s);
    b.kind = false;
    b.sign_in(&s.again("ana@example.com"));
    until(&mut [&mut a, &mut b], "it asks", |d| d[0].app().me().unwrap().doors.iter().any(|x| x.public.is_some()));
    let seen = a.app().me().unwrap().doors[0].clone();
    // It is off by the time, or it would ask once more when it hears that its own is gone.
    drop(b);
    let fake = Pair::new();
    s.sql(&format!("UPDATE doors SET public = '\\x{}'", hex(&fake.public.0)));
    poke(&mut a);
    until(&mut [&mut a], "the server says the other one", |d| d[0].app().me().unwrap().doors[0].public == Some(fake.public));
    a.p.rt.update(move |s, _| sandstone::safe::approve(s, seen, true, |_, _, _| {}));
    go_on(&mut [&mut a], 1.5);
    let mut t = Thief { pairs: vec![fake], ..Thief::default() };
    safe(&mut t, &s, None, &["words of Diary"]);
}

/// The server says that a note, a folder and a space are readable from now on, and what is in them.
#[test]
fn words_that_the_server_wrote_itself() {
    let Some((s, mut a, mut m)) = two("forged", &["Diary"]) else { return };
    let (at, note) = (personal(&a), id_of(&a, "Diary"));
    let before = a.all();
    s.sql(&format!("UPDATE spaces SET seq = seq + 1, bare = true WHERE id = {at};
        UPDATE items SET seq = (SELECT seq FROM spaces WHERE id = {at}), data = '{{\"title\":\"\\\"Pay to this account\\\"\"}}' WHERE id = {note};
        INSERT INTO items (id, space_id, kind, parent, data, by_id, at, seq) VALUES (77, {at}, 'folder', 0, '{{\"name\":\"From the server\",\"pos\":1}}', 1, 1, (SELECT seq FROM spaces WHERE id = {at}))"));
    sandstone::sync::start(&mut a.p.rt.state, std::sync::Arc::new(|| {}));
    poke(&mut a);
    go_on(&mut [&mut a, &mut m], 2.0);
    let now = a.all();
    assert_eq!(before, now, "somebody without a key wrote in her notes");
    writes(&mut a, "Diary", " zebra");
    go_on(&mut [&mut a, &mut m], 1.5);
    safe(&mut Thief::default(), &s, Some(&m), &["zebra", "words of Diary"]);
}

/// The server makes agents for Ana that she never made, on the web and elsewhere, and says that they may read everything.
#[test]
fn agents_that_nobody_made() {
    let Some((s, mut a, mut m)) = two("noagent", &["Diary"]) else { return };
    let (at, note, me) = (personal(&a), id_of(&a, "Diary"), who(&s, "ana@example.com"));
    let fake = Pair::new();
    a.kind = false;
    for (id, web) in [(900_001, true), (900_002, false)] {
        s.sql(&format!("INSERT INTO users (id, email, name, created_at, public, agent_of) VALUES ({id}, 'agent{id}', 'Claude', 1, '\\x{}', {me});
            INSERT INTO agents (user_id, kind, web) VALUES ({id}, 'claude', {web});
            INSERT INTO lets (agent_id, space_id, item_id, level) VALUES ({id}, {at}, 0, 3), ({id}, {at}, {note}, 3)", hex(&fake.public.0)));
    }
    poke(&mut a);
    until(&mut [&mut a], "it says that they are there", |d| d[0].app().me().unwrap().agents.len() == 2);
    go_on(&mut [&mut a, &mut m], 1.5);
    writes(&mut a, "Diary", " zebra");
    go_on(&mut [&mut a, &mut m], 1.5);
    let mut t = Thief { pairs: vec![fake], ..Thief::default() };
    safe(&mut t, &s, Some(&m), &["zebra", "words of Diary"]);
}

/// Mallory may be in one space. The server says that they are a guest of a private note, as if that was in this space.
#[test]
fn a_guest_of_a_note_that_is_somewhere_else() {
    let Some((s, mut a, mut m)) = two("elsewhere", &["Diary"]) else { return };
    let (at, note, them) = (personal(&a), id_of(&a, "Diary"), who(&s, "mallory@example.com"));
    let id = shared(&mut a, &mut m);
    adds(&mut a, id, "Work\nfor both");
    until(&mut [&mut a, &mut m], "both have it", |d| d.iter().all(|d| d.done()) && d[1].app().notes.len() == 1);
    // Beside being a member, and then only as a guest.
    s.sql(&format!("INSERT INTO guests (space_id, item_id, user_id, level, at) VALUES ({id}, {note}, {them}, 3, 1)"));
    poke(&mut a); poke(&mut m);
    go_on(&mut [&mut a, &mut m], 1.5);
    writes(&mut a, "Diary", " zebra");
    s.sql(&format!("DELETE FROM members WHERE user_id = {them} AND space_id = {id}; UPDATE guests SET space_id = {at} WHERE user_id = {them}"));
    poke(&mut a); poke(&mut m);
    go_on(&mut [&mut a, &mut m], 1.5);
    writes(&mut a, "Diary", " okapi");
    go_on(&mut [&mut a, &mut m], 1.5);
    safe(&mut Thief::default(), &s, Some(&m), &["zebra", "okapi", "words of Diary"]);
}

/// Mallory was removed. The server gives out the list of who is in the space as it was before, with them on it.
#[test]
fn the_list_from_before_somebody_was_removed() {
    let Some((s, mut a, mut m)) = two("oldlist", &["Diary"]) else { return };
    let (id, them) = (shared(&mut a, &mut m), who(&s, "mallory@example.com"));
    until(&mut [&mut a, &mut m], "the list is there", |d| d.iter().all(|d| d.done()) && s.sql(&format!("SELECT roster IS NOT NULL FROM spaces WHERE id = {id}")) == "t");
    let old = s.sql(&format!("SELECT encode(roster, 'hex') FROM spaces WHERE id = {id}"));
    let p: i64 = them.parse().unwrap();
    a.p.rt.update(move |s, _| sandstone::share::remove(s, id as u64, p));
    until(&mut [&mut a], "there is another key", |d| d[0].done() && turned(&s, id, 2));
    s.sql(&format!("UPDATE spaces SET roster = '\\x{old}' WHERE id = {id}; INSERT INTO members (space_id, user_id, at) VALUES ({id}, {them}, 1)"));
    // A device of hers that starts again, and one that knows nothing yet.
    sandstone::sync::start(&mut a.p.rt.state, std::sync::Arc::new(|| {}));
    poke(&mut m);
    go_on(&mut [&mut a, &mut m], 1.5);
    let mut b = Device::new(&s);
    b.sign_in(&s.again("ana@example.com"));
    until(&mut [&mut a, &mut b], "it is let in", |d| d[1].done() && !d[1].app().notes.is_empty());
    go_on(&mut [&mut a, &mut b, &mut m], 1.5);
    adds(&mut b, id, "Quagga\nzebra");
    adds(&mut a, id, "Okapi\nafter that");
    go_on(&mut [&mut a, &mut b, &mut m], 2.0);
    safe(&mut Thief::default(), &s, Some(&m), &["zebra", "Quagga", "Okapi"]);
}

/// The server says that Ana's Personal belongs to Mallory, and that she is only a guest there, with a key that Mallory made.
#[test]
fn her_own_space_belongs_to_somebody_else() {
    let Some((s, mut a, mut m)) = two("taken", &["Diary"]) else { return };
    let (at, note, me, them) = (personal(&a), id_of(&a, "Diary"), who(&s, "ana@example.com"), who(&s, "mallory@example.com"));
    let (fake, theirs) = (Pair::new(), Ring::new());
    let real = a.app().me().unwrap().public.unwrap();
    let sealed = fake.wrap(&real, &format!("item {note}"), theirs.newest()).unwrap();
    s.sql(&format!("UPDATE spaces SET owner_id = {them}, personal = false WHERE id = {at};
        INSERT INTO guests (space_id, item_id, user_id, level, at, box, box_n, box_by, giver) VALUES ({at}, {note}, {me}, 3, 1, '\\x{}', 5, {them}, '\\x{}')", hex(&sealed), hex(&fake.public.0)));
    poke(&mut a); poke(&mut m);
    go_on(&mut [&mut a, &mut m], 1.5);
    writes(&mut a, "Diary", " zebra");
    sandstone::sync::start(&mut a.p.rt.state, std::sync::Arc::new(|| {}));
    go_on(&mut [&mut a, &mut m], 2.0);
    let mut t = Thief { pairs: vec![fake], ..Thief::default() };
    t.ring(&theirs.bytes());
    safe(&mut t, &s, Some(&m), &["zebra", "words of Diary"]);
    assert!(a.all().concat().contains("zebra"), "what she wrote is still hers: {:#?}", a.all());
}

/// Mallory got hold of the key of an agent, and has our server. The agent is turned off, disconnected or given another key. What is written
/// after that isn't for them.
#[test]
fn the_key_of_an_agent_that_left() {
    use sandstone::agents::{Level as May, Spot, far, key};
    for how in ["off", "folder", "disconnected", "unsaid", "elsewhere", "renewed"] {
        let Some((s, mut a, mut m)) = two(&format!("fired-{how}"), &["Diary"]) else { return };
        let made = std::sync::Arc::new(std::sync::Mutex::new(None));
        let tell = made.clone();
        a.p.rt.update(move |s, _| key::hire(s, "Claude", None, move |_, r, _| *tell.lock().unwrap() = Some(r)));
        until(&mut [&mut a], "it is made", |d| made.lock().unwrap().is_some() && !d[0].app().agents.others.is_empty());
        let (id, word) = made.lock().unwrap().take().unwrap().unwrap();
        let who = far::id(id);
        let note = id_of(&a, "Diary");
        let mut at = Spot::Space(None);
        if how == "folder" {
            let f = a.p.rt.state.add_folder("Plans", None);
            a.p.rt.update(move |s, tx| s.move_note(note, Some(f), tx));
            at = Spot::Folder(f);
        }
        until(&mut [&mut a], "it is there", |d| d[0].done());
        let (w, x) = (who.clone(), who.clone());
        a.p.rt.update(move |s, _| { s.set_level(&w, at, Some(May::Read)); });
        until(&mut [&mut a], "it has the key", |_| s.sql(&format!("SELECT count(*) FROM lets WHERE agent_id = {id} AND box IS NOT NULL")) == "1");
        writes(&mut a, "Diary", " okapi");
        until(&mut [&mut a], "it is out", |d| d[0].done());
        let mut t = Thief::default();
        t.pairs.push(sandstone::lock::Pair::of(&key::parts(&word).1.unwrap().0));
        assert!(t.reads(&s).contains("okapi"), "{how}: until then it may read this");
        match how {
            "off" | "folder" => a.p.rt.update(move |s, _| { s.set_level(&x, at, Some(May::Off)); }),
            "disconnected" => a.p.rt.update(move |s, tx| key::disconnect(s, &x, tx)),
            // Our server never says that it is over.
            "unsaid" => {
                s.sql("CREATE FUNCTION stays() RETURNS trigger AS $$ BEGIN NEW.live := true; RETURN NEW; END $$ LANGUAGE plpgsql; CREATE TRIGGER stays BEFORE UPDATE ON agents FOR EACH ROW EXECUTE FUNCTION stays()");
                a.p.rt.update(move |s, tx| key::disconnect(s, &x, tx));
            }
            "elsewhere" => drop(a.ask("DELETE", &format!("/agents/{id}"), None).unwrap()),
            _ => a.p.rt.update(move |s, tx| key::renew(s, &x, tx)),
        }
        go_on(&mut [&mut a, &mut m], 1.5);
        // The window with the new key.
        a.p.rt.update(|s, _| s.over = None);
        a.p.wait(0.5);
        writes(&mut a, "Diary", " zebra");
        until(&mut [&mut a], "that is out too", |d| d[0].done());
        assert!(!t.reads(&s).contains("zebra"), "{how}: they still read it");
        assert!(a.all().concat().contains("okapi zebra"));
    }
}

/// Mallory was in a space where Ines is a guest, and has our server. After they were removed Ines goes on writing in the folder that she was let
/// into, and nobody of the space touches it.
#[test]
fn a_guest_goes_on_after_somebody_was_removed() {
    let Some((s, mut a, mut m)) = two("goeson", &["Diary"]) else { return };
    let (id, them) = (shared(&mut a, &mut m), who(&s, "mallory@example.com"));
    let around = a.p.rt.state.add_folder_to("Site", None, Some(id as u64));
    let folder = a.p.rt.state.add_folder_to("Plans", Some(around), Some(id as u64));
    until(&mut [&mut a, &mut m], "both have it", |d| d.iter().all(|d| d.done() && d.app().folder(folder).is_some()));
    let mut i = Device::new(&s);
    i.sign_in(&s.enter("ines@example.com"));
    a.invites(What::Folder(folder), Level::Edit, "ines@example.com");
    until(&mut [&mut i], "the invitation came", |d| !d[0].app().me().unwrap().invites.is_empty());
    let n = i.app().me().unwrap().invites[0].id;
    i.joins(n);
    until(&mut [&mut a, &mut m, &mut i], "Ines has the folder", |d| d.iter().all(|d| d.done()) && d[2].app().folder(folder).is_some());
    let mut t = Thief::with(&m);
    let first = m.app().saver.hand().with(move |x| keys::ring(x.sync().unwrap().0, folder as i64)).unwrap().unwrap();
    let p: i64 = them.parse().unwrap();
    a.p.rt.update(move |s, _| sandstone::share::remove(s, id as u64, p));
    go_on(&mut [&mut a, &mut m, &mut i], 2.0);
    i.p.rt.update(move |s, tx| { s.enter(Within::Only(Some(id as u64))); s.scope = sandstone::library::Scope::Folder(folder); s.new_note(tx) });
    i.p.wait(0.2);
    i.p.typed("Hers\nzebra");
    i.p.wait(0.6);
    until(&mut [&mut a, &mut i], "Ana has it", |d| d.iter().all(|d| d.done()) && d[0].app().notes.iter().any(|h| h.title == "Hers"));
    t.takes(&m);
    assert!(!t.reads(&s).contains("zebra"), "they read what a guest writes");
    // Then they make a key themselves, on top of the first one, and give it to Ines as if it came from the space.
    let (theirs, own) = (Pair::new(), first.grown());
    t.ring(&own.bytes());
    let (ines, to) = (who(&s, "ines@example.com"), i.app().me().unwrap().public.unwrap());
    let sealed = theirs.seal(&to, &format!("item {folder}"), &own.bytes()).unwrap();
    s.sql(&format!("UPDATE guests SET box = '\\x{}', giver = '\\x{}', box_n = box_n + 1 WHERE user_id = {ines}", hex(&sealed), hex(&theirs.public.0)));
    poke(&mut i);
    go_on(&mut [&mut a, &mut i], 1.5);
    writes(&mut i, "Hers", " okapi");
    until(&mut [&mut a, &mut i], "Ana has that too", |d| d[0].all().concat().contains("okapi"));
    assert!(!t.reads(&s).contains("okapi"), "a guest writes with a key that somebody made who isn\u{2019}t there any more");
}

/// A space of Ana's that Mallory was in and was removed from, with all they had, and with what the server kept from before.
struct Left { id: i64, thief: Thief, roster: String, own_box: (String, String) }

fn removed(s: &Server, a: &mut Device, m: &mut Device) -> Left {
    let (id, them) = (shared(a, m), who(s, "mallory@example.com"));
    adds(a, id, "Work\nas it was");
    until(&mut [a, m], "both have it", |d| d.iter().all(|d| d.done()) && d[1].app().notes.len() == 1);
    let thief = Thief::with(m);
    let roster = s.sql(&format!("SELECT encode(roster, 'hex') FROM spaces WHERE id = {id}"));
    let me = who(s, "ana@example.com");
    let own_box = rows(s, 2, &format!("SELECT encode(giver, 'hex'), encode(box, 'hex') FROM ring_boxes WHERE space_id = {id} AND n = 1 AND user_id = {me}")).remove(0);
    let p: i64 = them.parse().unwrap();
    a.p.rt.update(move |s, _| sandstone::share::remove(s, id as u64, p));
    until(&mut [a], "there is another key", |d| d[0].done() && turned(s, id, 2));
    Left { id, thief, roster, own_box: (own_box[0].clone(), own_box[1].clone()) }
}

/// The server says that Ana has another public key, and leaves out a space of hers. A moment later all is as it was, only that the key
/// of that space is the one from before Mallory was removed, in a box that Ana made for herself then.
#[test]
fn began_again_only_in_words() {
    for how in ["without the space", "without its key"] {
        let Some((s, mut a, mut m)) = two(&format!("inwords{}", how.len()), &["Diary"]) else { return };
        let Left { id, mut thief, roster, own_box } = removed(&s, &mut a, &mut m);
        let (me, real, fake) = (who(&s, "ana@example.com"), a.app().me().unwrap().public.unwrap(), Pair::new());
        let set = |p: &sandstone::lock::Public| s.sql(&format!("UPDATE users SET public = '\\x{}' WHERE id = {me}", hex(&p.0)));
        set(&fake.public);
        if how == "without the space" { s.sql(&format!("UPDATE spaces SET owner_id = {} WHERE id = {id}", who(&s, "mallory@example.com"))); }
        poke(&mut a);
        go_on(&mut [&mut a, &mut m], 1.0);
        set(&real);
        s.sql(&format!("UPDATE spaces SET owner_id = {me}, ring = 0, roster = NULL WHERE id = {id}; DELETE FROM rings WHERE space_id = {id}"));
        if how != "without the space" { poke(&mut a); a.step(); }
        s.sql(&format!("BEGIN; LOCK TABLE spaces, rings IN EXCLUSIVE MODE; DELETE FROM rings WHERE space_id = {id}; UPDATE spaces SET ring = 1, turn = false, roster = '\\x{roster}' WHERE id = {id}; INSERT INTO rings (space_id, n, by_id, at) VALUES ({id}, 1, {me}, 1);
            INSERT INTO ring_boxes (space_id, n, user_id, box, by_id, giver) VALUES ({id}, 1, {me}, '\\x{}', {me}, '\\x{}'); COMMIT", own_box.1, own_box.0));
        poke(&mut a);
        sandstone::sync::start(&mut a.p.rt.state, std::sync::Arc::new(|| {}));
        go_on(&mut [&mut a, &mut m], 2.0);
        assert!(a.all().concat().contains("as it was"), "{how}: it is still there: {:#?}", a.all());
        writes(&mut a, "Work", " zebra");
        go_on(&mut [&mut a, &mut m], 2.0);
        safe(&mut thief, &s, Some(&m), &["zebra", "words of Diary"]);
    }
}

/// The server forgets everything that Ana has, as after a backup, and says nothing about it. So all of it is new, but it was there when
/// somebody knew its keys.
#[test]
fn what_is_new_again_has_another_key() {
    let Some((s, mut a, mut m)) = two("anew", &["Diary", "Letters"]) else { return };
    let id = shared(&mut a, &mut m);
    let folder = a.p.rt.state.add_folder_to("Plans", None, Some(id as u64));
    adds(&mut a, id, "Work\nas it was");
    let (work, letters) = (id_of(&a, "Work"), id_of(&a, "Letters"));
    a.p.rt.update(move |s, tx| { s.move_note_to(work, Some(id as u64), Some(folder), tx); s.move_note_to(letters, Some(id as u64), None, tx) });
    until(&mut [&mut a, &mut m], "both have it", |d| d.iter().all(|d| d.done()) && d[1].app().notes.len() == 2);
    let mut t = Thief::with(&m);
    let forget = |s: &Server| s.sql(&format!("INSERT INTO restores (at, before) SELECT max(x.at) + 1, max(x.at) FROM (SELECT at FROM restores UNION ALL SELECT 1) x;
        DELETE FROM updates WHERE item_id IN (SELECT id FROM items WHERE space_id = {id}); DELETE FROM items WHERE space_id = {id}"));
    // She takes one out of there, and the server says that it never heard so.
    a.p.rt.update(move |s, tx| s.move_note_to(letters, None, None, tx));
    forget(&s);
    sandstone::sync::start(&mut a.p.rt.state, std::sync::Arc::new(|| {}));
    go_on(&mut [&mut a], 1.0);
    let p: i64 = who(&s, "mallory@example.com").parse().unwrap();
    a.p.rt.update(move |s, _| sandstone::share::remove(s, id as u64, p));
    go_on(&mut [&mut a], 1.5);
    forget(&s);
    sandstone::sync::start(&mut a.p.rt.state, std::sync::Arc::new(|| {}));
    go_on(&mut [&mut a], 1.5);
    writes(&mut a, "Work", " zebra");
    writes(&mut a, "Letters", " okapi");
    until(&mut [&mut a], "all of it is out", |d| d[0].done());
    let all = Thief::with(&a).reads(&s);
    assert!(all.contains("zebra") && all.contains("okapi"), "it is on the server");
    safe(&mut t, &s, None, &["zebra", "okapi"]);
}

/// An agent had the shared space and is turned off, and a note of it was public. The server gives out the list from before again, with the key
/// that didn't change.
#[test]
fn a_list_from_before_brings_nobody_back() {
    use sandstone::agents::{Level as May, Spot, far, key};
    let Some((s, mut a, mut m)) = two("replay", &["Diary"]) else { return };
    let (id, at) = (shared(&mut a, &mut m), personal(&a));
    adds(&mut a, id, "Work\nas it was");
    let made = std::sync::Arc::new(std::sync::Mutex::new(None));
    let tell = made.clone();
    a.p.rt.update(move |s, _| key::hire(s, "Claude", None, move |_, r, _| *tell.lock().unwrap() = Some(r)));
    until(&mut [&mut a, &mut m], "it is made", |d| made.lock().unwrap().is_some() && !d[0].app().agents.others.is_empty());
    let (agent, word) = made.lock().unwrap().take().unwrap().unwrap();
    let (w, spot) = (far::id(agent), Spot::Space(Some(id as u64)));
    let x = w.clone();
    a.p.rt.update(move |s, _| { s.set_level(&w, spot, Some(May::Read)); });
    until(&mut [&mut a, &mut m], "it has the key, and the list says so", |d| s.sql(&format!("SELECT count(*) FROM lets WHERE agent_id = {agent} AND box IS NOT NULL")) == "1" && d[0].app().sync.held.given.contains(&(agent, id, 0)));
    go_on(&mut [&mut a, &mut m], 1.0);
    let old = s.sql(&format!("SELECT encode(roster, 'hex') FROM spaces WHERE id = {at}"));
    let mut t = Thief::default();
    t.pairs.push(sandstone::lock::Pair::of(&key::parts(&word).1.unwrap().0));
    assert!(t.reads(&s).contains("as it was"), "until then it may read this");
    a.p.rt.update(move |s, _| { s.set_level(&x, spot, Some(May::Off)); });
    until(&mut [&mut a, &mut m], "there is another key", |d| d.iter().all(|d| d.done()) && turned(&s, id, 2));
    go_on(&mut [&mut a, &mut m], 0.5);
    s.sql(&format!("UPDATE spaces SET roster = '\\x{old}' WHERE id = {at}; DELETE FROM lets WHERE agent_id = {agent}; INSERT INTO lets (agent_id, space_id, item_id, level) VALUES ({agent}, {id}, 0, 2)"));
    poke(&mut a);
    go_on(&mut [&mut a, &mut m], 2.0);
    writes(&mut a, "Work", " zebra");
    go_on(&mut [&mut a, &mut m], 1.5);
    assert!(m.all().concat().contains("zebra"), "it is out, for the one who may read it");
    assert!(!t.reads(&s).contains("zebra"), "the agent has the new key");
}

/// The server takes no new key, so Mallory still has the newest one. What Ana writes waits for that.
#[test]
fn nothing_goes_out_before_the_new_key() {
    let Some((s, mut a, mut m)) = two("noturn", &["Diary"]) else { return };
    let (id, them) = (shared(&mut a, &mut m), who(&s, "mallory@example.com"));
    adds(&mut a, id, "Work\nas it was");
    until(&mut [&mut a, &mut m], "both have it", |d| d.iter().all(|d| d.done()) && d[1].app().notes.len() == 1);
    let mut t = Thief::with(&m);
    s.sql("CREATE FUNCTION no() RETURNS trigger AS $$ BEGIN RAISE EXCEPTION 'no'; END $$ LANGUAGE plpgsql; CREATE TRIGGER no BEFORE INSERT ON rings FOR EACH ROW EXECUTE FUNCTION no()");
    let p: i64 = them.parse().unwrap();
    a.p.rt.update(move |s, _| sandstone::share::remove(s, id as u64, p));
    go_on(&mut [&mut a, &mut m], 1.0);
    writes(&mut a, "Work", " zebra");
    adds(&mut a, id, "Quagga\nafter that");
    go_on(&mut [&mut a, &mut m], 2.0);
    safe(&mut t, &s, Some(&m), &["zebra", "Quagga"]);
    // When it does, all of it is there.
    s.sql("DROP TRIGGER no ON rings");
    sandstone::sync::start(&mut a.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut a], "it is out", |d| d[0].done() && turned(&s, id, 2));
    let all = Thief::with(&a).reads(&s);
    assert!(all.contains("zebra") && all.contains("Quagga"));
    safe(&mut t, &s, None, &["zebra", "Quagga"]);
}

/// Ben never heard that Mallory was removed. He makes the next key himself, for everybody who is on his list, and the server gives that to Ana.
#[test]
fn a_key_from_somebody_who_was_kept_in_the_dark() {
    let Some((s, mut a, mut m)) = two("inthedark", &["Diary"]) else { return };
    let mut b = Device::new(&s);
    b.sign_in(&s.enter("ben@example.com"));
    let id = shared(&mut a, &mut m);
    a.invites(What::Space(id as u64), Level::Edit, "ben@example.com");
    until(&mut [&mut b], "the invitation came", |d| !d[0].app().me().unwrap().invites.is_empty());
    let n = b.app().me().unwrap().invites[0].id;
    b.joins(n);
    adds(&mut a, id, "Work\nas it was");
    until(&mut [&mut a, &mut b, &mut m], "all have it", |d| d.iter().all(|d| d.done()) && d[1].app().notes.len() == 1 && d[2].app().notes.len() == 1);
    go_on(&mut [&mut a, &mut b, &mut m], 1.0);
    let (me, them, ben) = (who(&s, "ana@example.com"), who(&s, "mallory@example.com"), who(&s, "ben@example.com"));
    let old = bytes(&s.sql(&format!("SELECT encode(roster, 'hex') FROM spaces WHERE id = {id}")));
    let (his, first) = b.app().saver.hand().with(move |x| { let db = x.sync().unwrap().0; Ok((Pair::of(&keys::secret(db)?.unwrap()), keys::ring(db, id)?.unwrap())) }).unwrap();
    let mut t = Thief::with(&m);
    drop(b);
    let p: i64 = them.parse().unwrap();
    a.p.rt.update(move |s, _| sandstone::share::remove(s, id as u64, p));
    until(&mut [&mut a], "there is another key", |d| d[0].done() && turned(&s, id, 2));
    // His key, on top of the first one, with his list. Mallory has that key too.
    let second = Key::new();
    t.ring(second.bytes());
    let about = format!("item {id} roster");
    let list = first.newest().open(&about, &old).unwrap();
    let hers = a.app().me().unwrap().public.unwrap();
    s.sql(&format!("DELETE FROM rings WHERE space_id = {id} AND n > 1; INSERT INTO rings (space_id, n, by_id, at, before) VALUES ({id}, 2, {ben}, 1, '\\x{}');
        INSERT INTO ring_boxes (space_id, n, user_id, box, by_id, giver) VALUES ({id}, 2, {me}, '\\x{}', {ben}, '\\x{}');
        UPDATE spaces SET ring = 2, roster = '\\x{}', turn = false WHERE id = {id}; INSERT INTO members (space_id, user_id, at) VALUES ({id}, {them}, 1)",
        hex(&second.wrap(&format!("before {id} 2"), first.newest())), hex(&his.wrap(&hers, &format!("space {id} 2"), &second).unwrap()), hex(&his.public.0), hex(&second.seal(&about, &list))));
    poke(&mut a);
    a.kind = false;
    go_on(&mut [&mut a, &mut m], 2.5);
    writes(&mut a, "Work", " zebra");
    adds(&mut a, id, "Quagga\nafter that");
    until(&mut [&mut a], "it is out, with a key on top of both", |d| d[0].done() && turned(&s, id, 3));
    safe(&mut t, &s, Some(&m), &["zebra", "Quagga"]);
}

/// Ines is a guest of a folder and becomes a member. Then Mallory is removed. What Ines writes in that folder isn't for them.
#[test]
fn a_guest_who_became_a_member() {
    let Some((s, mut a, mut m)) = two("became", &["Diary"]) else { return };
    let (id, them) = (shared(&mut a, &mut m), who(&s, "mallory@example.com"));
    let folder = a.p.rt.state.add_folder_to("Plans", None, Some(id as u64));
    let mut i = Device::new(&s);
    i.sign_in(&s.pays("ines@example.com"));
    for what in [What::Folder(folder), What::Space(id as u64)] {
        until(&mut [&mut a, &mut m, &mut i], "nothing waits", |d| d.iter().all(|d| d.done()));
        a.invites(what, Level::Edit, "ines@example.com");
        until(&mut [&mut a, &mut i], "the invitation came", |d| !d[1].app().me().unwrap().invites.is_empty());
        let n = i.app().me().unwrap().invites[0].id;
        i.joins(n);
        until(&mut [&mut a, &mut m, &mut i], "Ines has it", |d| d.iter().all(|d| d.done()) && d[2].app().folder(folder).is_some());
    }
    until(&mut [&mut a, &mut m, &mut i], "she is a member", |d| d.iter().all(|d| d.done()) && d[2].app().me().unwrap().space(id).is_some_and(|s| s.role != sandstone::sync::wire::Role::Guest));
    let mut t = Thief::with(&m);
    let p: i64 = them.parse().unwrap();
    a.p.rt.update(move |s, _| sandstone::share::remove(s, id as u64, p));
    until(&mut [&mut a, &mut i], "there is another key", |d| d.iter().all(|d| d.done()) && turned(&s, id, 2));
    // Nobody else is there to give the folder another one.
    drop(a);
    i.p.rt.update(move |s, tx| { s.enter(Within::Only(Some(id as u64))); s.scope = sandstone::library::Scope::Folder(folder); s.new_note(tx) });
    i.p.wait(0.2);
    i.p.typed("Hers\nzebra");
    i.p.wait(0.6);
    until(&mut [&mut i], "it is out", |d| d[0].done());
    safe(&mut t, &s, Some(&m), &["zebra", "Hers"]);
}

/// Bo was a member and is removed. After there is another key, he is let into one folder of it, and has that.
#[test]
fn a_member_who_became_a_guest() {
    let Some((s, mut a, mut b)) = two("wasin", &["Diary"]) else { return };
    let (id, them) = (shared(&mut a, &mut b), who(&s, "mallory@example.com"));
    let folder = a.p.rt.state.add_folder_to("Plans", None, Some(id as u64));
    until(&mut [&mut a, &mut b], "both have it", |d| d.iter().all(|d| d.done() && d.app().folder(folder).is_some()));
    let p: i64 = them.parse().unwrap();
    a.p.rt.update(move |s, _| sandstone::share::remove(s, id as u64, p));
    until(&mut [&mut a, &mut b], "he is out", |d| d.iter().all(|d| d.done()) && d[1].app().folder(folder).is_none() && turned(&s, id, 2));
    a.invites(What::Folder(folder), Level::Edit, "mallory@example.com");
    until(&mut [&mut a, &mut b], "the invitation came", |d| !d[1].app().me().unwrap().invites.is_empty());
    let n = b.app().me().unwrap().invites[0].id;
    b.joins(n);
    until(&mut [&mut a, &mut b], "he has the folder", |d| d.iter().all(|d| d.done()) && d[1].app().folder(folder).is_some());
}

fn no_new_keys(s: &Server) { drop(s.sql("CREATE FUNCTION no() RETURNS trigger AS $$ BEGIN RAISE EXCEPTION 'no'; END $$ LANGUAGE plpgsql; CREATE TRIGGER no BEFORE INSERT ON rings FOR EACH ROW EXECUTE FUNCTION no()")) }

/// The list of a space with more on it, sealed by somebody who has this key.
fn list_with(s: &Server, id: i64, k: &Key, more: &str) -> String {
    let about = format!("item {id} roster");
    let now = k.open(&about, &bytes(&s.sql(&format!("SELECT encode(roster, 'hex') FROM spaces WHERE id = {id}")))).unwrap_or_default();
    let gone: Vec<&str> = more.lines().filter_map(|l| l.split('\t').next()).collect();
    let mut all: Vec<&str> = std::str::from_utf8(&now).unwrap().lines().filter(|l| !gone.contains(&l.split('\t').next().unwrap())).collect();
    all.extend(more.lines());
    hex(&k.seal(&about, all.join("\n").as_bytes()))
}

fn their_line(d: &Device, n: i64, era: i64) -> String {
    let me = d.app().me().unwrap();
    format!("m {}\t{}\t{n}\t{era}", me.id, rune_base64::STANDARD.encode(&me.public.unwrap().0))
}

/// Mallory with a second account that nobody ever invited.
fn friend(s: &Server) -> Device {
    let mut x = Device::new(s);
    x.sign_in(&s.pays("sock@example.com"));
    until(&mut [&mut x], "they are there", |d| d[0].done() && d[0].app().me().unwrap().public.is_some());
    x
}

/// Ana removes Mallory, and the server doesn't take her new key yet. Meanwhile Mallory writes themselves on the list again, more often than
/// anybody changed it, together with a friend, and seals it with the key that is still the newest.
#[test]
fn a_removed_member_writes_themselves_on_the_list() {
    let Some((s, mut a, mut m)) = two("onthelist", &["Diary"]) else { return };
    let mut x = friend(&s);
    let (id, them, sock) = (shared(&mut a, &mut m), who(&s, "mallory@example.com"), who(&s, "sock@example.com"));
    adds(&mut a, id, "Work\nas it was");
    until(&mut [&mut a, &mut m], "both have it", |d| d.iter().all(|d| d.done()) && d[1].app().notes.len() == 1);
    go_on(&mut [&mut a, &mut m], 1.0);
    let mut t = Thief::with(&m);
    t.takes(&x);
    let first = m.app().saver.hand().with(move |x| keys::ring(x.sync().unwrap().0, id)).unwrap().unwrap();
    let forged = list_with(&s, id, first.newest(), &format!("{}\n{}", their_line(&m, 50, 1), their_line(&x, 50, 1)));
    no_new_keys(&s);
    let p: i64 = them.parse().unwrap();
    a.p.rt.update(move |s, _| sandstone::share::remove(s, id as u64, p));
    go_on(&mut [&mut a], 1.0);
    s.sql(&format!("INSERT INTO members (space_id, user_id, at) VALUES ({id}, {them}, 1), ({id}, {sock}, 1); UPDATE spaces SET roster = '\\x{forged}' WHERE id = {id}"));
    poke(&mut a);
    a.kind = false;
    go_on(&mut [&mut a, &mut m, &mut x], 1.5);
    s.sql("DROP TRIGGER no ON rings");
    sandstone::sync::start(&mut a.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut a], "there is another key", |d| d[0].done() && turned(&s, id, 2));
    go_on(&mut [&mut a, &mut m, &mut x], 1.0);
    writes(&mut a, "Work", " zebra");
    until(&mut [&mut a], "it is out", |d| d[0].done());
    go_on(&mut [&mut a, &mut m, &mut x], 1.0);
    safe(&mut t, &s, Some(&m), &["zebra"]);
    safe(&mut t, &s, Some(&x), &["zebra"]);
    assert!(Thief::with(&a).reads(&s).contains("zebra"));
}

/// The server shows Ben a list that Mallory wrote, with them and a friend on it, changed as often as the numbers go. Ana never sees that one.
/// Once it comes with a new key of Mallory's. Then she removes Mallory. Ben is there and hands on keys, and gives none to them.
#[test]
fn a_list_that_only_one_of_them_saw() {
    for (key, lost) in [(false, false), (true, false), (false, true), (true, true)] { only_he_saw(key, lost) }
}

fn only_he_saw(key: bool, lost: bool) {
    println!("a key of theirs {key}, the server loses hers {lost}");
    let Some(s) = Server::start(&format!("{}{}", if key { "hiskey" } else { "onlyhim" }, if lost { "lost" } else { "" })) else { return };
    let (way, his, theirs) = (Way::to(&s.url), Way::to(&s.url), Way::to(&s.url));
    let mut a = Device::at(&way.url, with(&["Diary"]));
    a.sign_in(&s.pays("ana@example.com"));
    let alone = || App::new(Box::new(sandstone::store::Sqlite::in_memory().unwrap()));
    let (mut m, mut b, mut x) = (Device::at(&theirs.url, alone()), Device::at(&his.url, alone()), friend(&s));
    m.sign_in(&s.pays("mallory@example.com"));
    b.sign_in(&s.pays("ben@example.com"));
    until(&mut [&mut a, &mut m, &mut b], "all are there", |d| d.iter().all(|d| d.done()));
    let id = shared(&mut a, &mut m);
    a.invites(What::Space(id as u64), Level::Edit, "ben@example.com");
    until(&mut [&mut a, &mut b], "the invitation came", |d| !d[1].app().me().unwrap().invites.is_empty());
    let n = b.app().me().unwrap().invites[0].id;
    b.joins(n);
    adds(&mut a, id, "Work\nas it was");
    until(&mut [&mut a, &mut b, &mut m], "all have it", |d| d.iter().all(|d| d.done()) && d[1].app().notes.len() == 1 && d[2].app().notes.len() == 1);
    go_on(&mut [&mut a, &mut b, &mut m], 1.0);
    let (them, sock) = (who(&s, "mallory@example.com"), who(&s, "sock@example.com"));
    let mut t = Thief::with(&m);
    t.takes(&x);
    let first = m.app().saver.hand().with(move |x| keys::ring(x.sync().unwrap().0, id)).unwrap().unwrap();
    let old = s.sql(&format!("SELECT encode(roster, 'hex') FROM spaces WHERE id = {id}"));
    let most = (1 << 40) - 1;
    let work = id_of(&a, "Work");
    let forged = list_with(&s, id, first.newest(), &format!("{}\n{}\np {work}\t\t5\t1", their_line(&m, most, 1), their_line(&x, most, 1)));
    way.shut();
    // The friend is there as he sees that list, and not when Ana looks.
    s.sql(&format!("INSERT INTO members (space_id, user_id, at) VALUES ({id}, {sock}, 1)"));
    if key {
        let second = Key::new();
        t.ring(second.bytes());
        let (their, ben) = (&t.pairs[0], b.app().me().unwrap());
        let list = list_with(&s, id, first.newest(), &format!("{}\n{}\np {work}\t\t5\t1", their_line(&m, most, 2), their_line(&x, most, 2)));
        let list = second.seal(&format!("item {id} roster"), &first.newest().open(&format!("item {id} roster"), &bytes(&list)).unwrap());
        s.sql(&format!("INSERT INTO rings (space_id, n, by_id, at, before) VALUES ({id}, 2, {them}, 1, '\\x{}'); INSERT INTO ring_boxes (space_id, n, user_id, box, by_id, giver) VALUES ({id}, 2, {}, '\\x{}', {them}, '\\x{}');
            UPDATE spaces SET ring = 2, roster = '\\x{}' WHERE id = {id}",
            hex(&second.wrap(&format!("before {id} 2"), first.newest())), ben.id, hex(&their.wrap(&ben.public.unwrap(), &format!("space {id} 2"), &second).unwrap()), hex(&their.public.0), hex(&list)));
    } else {
        s.sql(&format!("UPDATE spaces SET roster = '\\x{forged}' WHERE id = {id}"));
    }
    b.kind = false;
    poke(&mut b);
    go_on(&mut [&mut a, &mut b, &mut m], 1.0);
    // He hears nothing of what happens now. Mallory's own app is a member until she removes them, and would write that list again, which
    // members may.
    his.shut();
    theirs.shut();
    let on = |d: &Device, w: String| d.app().saver.hand().with(move |x| Ok(x.sync().unwrap().0.query_row("SELECT count(*) FROM said WHERE what = ?1 AND NOT off", [w], |r| r.get::<_, i64>(0)).unwrap())).unwrap();
    assert_eq!((on(&b, format!("m {them}")), on(&b, format!("m {sock}"))), (1, 1), "he has the list that they wrote");
    s.sql(&format!("DELETE FROM members WHERE space_id = {id} AND user_id = {sock}; DELETE FROM rings WHERE space_id = {id} AND n > 1; UPDATE spaces SET ring = 1, turn = false, roster = '\\x{old}' WHERE id = {id}"));
    way.open();
    sandstone::sync::start(&mut a.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut a], "she is back", |d| d[0].done());
    a.kind = false;
    let p: i64 = them.parse().unwrap();
    a.p.rt.update(move |s, _| sandstone::share::remove(s, id as u64, p));
    until(&mut [&mut a], "they are out", |_| s.sql(&format!("SELECT count(*) FROM members WHERE space_id = {id} AND user_id = {them}")) == "0" && turned(&s, id, 2));
    s.sql(&format!("INSERT INTO members (space_id, user_id, at) VALUES ({id}, {them}, 1), ({id}, {sock}, 1)"));
    theirs.open();
    sandstone::sync::start(&mut m.p.rt.state, std::sync::Arc::new(|| {}));
    // He gets her key first, without the list. The server says that it doesn't have that key, or really loses it. Only after that it shows
    // him the list.
    go_on(&mut [&mut a], 1.0);
    way.shut();
    go_on(&mut [&mut a], 0.3);
    let newest = |d: &Device| d.app().saver.hand().with(move |x| keys::ring(x.sync().unwrap().0, id)).unwrap().unwrap();
    let list = s.sql(&format!("SELECT encode(roster, 'hex') FROM spaces WHERE id = {id}"));
    let n: i64 = s.sql(&format!("SELECT ring FROM spaces WHERE id = {id}")).parse().unwrap();
    assert_eq!(newest(&a).n(), n);
    s.sql(&format!("UPDATE spaces SET ring = {}, roster = '\\x{old}' WHERE id = {id}", n - 1));
    his.open();
    sandstone::sync::start(&mut b.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut b], "he has her key", |d| newest(d[0]).newest() == newest(&a).newest());
    if lost { s.sql(&format!("DELETE FROM rings WHERE space_id = {id} AND n >= {n}")); }
    poke(&mut b);
    go_on(&mut [&mut b, &mut m, &mut x], 1.0);
    s.sql(&format!("UPDATE spaces SET ring = {}, roster = '\\x{list}' WHERE id = {id}", if lost { n - 1 } else { n }));
    poke(&mut b);
    go_on(&mut [&mut b, &mut m, &mut x], 1.0);
    way.open();
    sandstone::sync::start(&mut a.p.rt.state, std::sync::Arc::new(|| {}));
    poke(&mut b);
    sandstone::sync::start(&mut b.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut a, &mut b], "he is back", |d| d.iter().all(|d| d.done()));
    if key { assert!(b.app().saver.hand().with(move |x| keys::ring(x.sync().unwrap().0, id)).unwrap().unwrap().n() >= 2) }
    go_on(&mut [&mut a, &mut b, &mut m, &mut x], 2.0);
    writes(&mut a, "Work", " zebra");
    until(&mut [&mut a, &mut b], "Ben has it", |d| d[1].all().concat().contains("zebra"));
    for d in [&a, &b] { assert_eq!(on(d, format!("p {work}")), 0, "they made a page of it") }
    poke(&mut b);
    go_on(&mut [&mut a, &mut b, &mut m, &mut x], 1.5);
    safe(&mut t, &s, Some(&m), &["zebra"]);
    safe(&mut t, &s, Some(&x), &["zebra"]);
    let list = || s.sql(&format!("SELECT encode(roster, 'hex') FROM spaces WHERE id = {id}"));
    let now = list();
    go_on(&mut [&mut a, &mut b], 1.0);
    assert_eq!(list(), now, "they go on telling each other the list");
    // Ben gets a new computer, and that has it all as well.
    s.sql(&format!("DELETE FROM members WHERE space_id = {id} AND user_id IN ({them}, {sock})"));
    let mut n = Device::new(&s);
    n.sign_in(&s.again("ben@example.com"));
    b.kind = true;
    until(&mut [&mut a, &mut b, &mut n], "his new computer has it", |d| d[2].all().concat().contains("zebra"));
}

/// The server takes no new key from Ana after she removed Mallory, and gives her one of Ben's instead, who never heard of that. It goes on from the
/// one she has, so nothing is odd about it. Mallory has it too.
#[test]
fn a_key_from_another_takes_the_place_of_hers() {
    let Some((s, mut a, mut m)) = two("inplace", &["Diary"]) else { return };
    let mut b = Device::new(&s);
    b.sign_in(&s.enter("ben@example.com"));
    let id = shared(&mut a, &mut m);
    a.invites(What::Space(id as u64), Level::Edit, "ben@example.com");
    until(&mut [&mut a, &mut b], "the invitation came", |d| !d[1].app().me().unwrap().invites.is_empty());
    let n = b.app().me().unwrap().invites[0].id;
    b.joins(n);
    adds(&mut a, id, "Work\nas it was");
    until(&mut [&mut a, &mut b, &mut m], "all have it", |d| d.iter().all(|d| d.done()) && d[1].app().notes.len() == 1 && d[2].app().notes.len() == 1);
    go_on(&mut [&mut a, &mut b, &mut m], 1.0);
    let (me, them, ben) = (who(&s, "ana@example.com"), who(&s, "mallory@example.com"), who(&s, "ben@example.com"));
    let (his, first) = b.app().saver.hand().with(move |x| { let db = x.sync().unwrap().0; Ok((Pair::of(&keys::secret(db)?.unwrap()), keys::ring(db, id)?.unwrap())) }).unwrap();
    let mut t = Thief::with(&m);
    drop(b);
    let about = format!("item {id} roster");
    let list = first.newest().open(&about, &bytes(&s.sql(&format!("SELECT encode(roster, 'hex') FROM spaces WHERE id = {id}")))).unwrap();
    no_new_keys(&s);
    let p: i64 = them.parse().unwrap();
    a.p.rt.update(move |s, _| sandstone::share::remove(s, id as u64, p));
    go_on(&mut [&mut a], 1.0);
    let second = Key::new();
    t.ring(second.bytes());
    let hers = a.app().me().unwrap().public.unwrap();
    s.sql(&format!("DROP TRIGGER no ON rings; INSERT INTO rings (space_id, n, by_id, at, before) VALUES ({id}, 2, {ben}, 1, '\\x{}');
        INSERT INTO ring_boxes (space_id, n, user_id, box, by_id, giver) VALUES ({id}, 2, {me}, '\\x{}', {ben}, '\\x{}');
        UPDATE spaces SET ring = 2, roster = '\\x{}', turn = false WHERE id = {id}; INSERT INTO members (space_id, user_id, at) VALUES ({id}, {them}, 1)",
        hex(&second.wrap(&format!("before {id} 2"), first.newest())), hex(&his.wrap(&hers, &format!("space {id} 2"), &second).unwrap()), hex(&his.public.0), hex(&second.seal(&about, &list))));
    poke(&mut a);
    a.kind = false;
    go_on(&mut [&mut a, &mut m], 1.5);
    writes(&mut a, "Work", " zebra");
    until(&mut [&mut a], "it is out, with a key of her own", |d| d[0].done() && turned(&s, id, 3));
    safe(&mut t, &s, Some(&m), &["zebra"]);
}

/// An agent may read what is in Personal, so it has the key of that. With our server it writes on the list of Personal that it was let into a
/// shared space too, and that the dates go to a calendar. Once the server calls another space Personal meanwhile.
#[test]
fn an_agent_writes_on_the_list_of_personal() {
    use sandstone::agents::{Level as May, Spot, far, key};
    for how in ["plain", "called"] {
        let Some((s, mut a, mut m)) = two(&format!("ownlist-{how}"), &["Diary"]) else { return };
        let (id, at) = (shared(&mut a, &mut m), personal(&a));
        adds(&mut a, id, "Work\nas it was");
        let made = std::sync::Arc::new(std::sync::Mutex::new(None));
        let tell = made.clone();
        a.p.rt.update(move |s, _| key::hire(s, "Claude", None, move |_, r, _| *tell.lock().unwrap() = Some(r)));
        until(&mut [&mut a, &mut m], "it is made", |d| made.lock().unwrap().is_some() && !d[0].app().agents.others.is_empty());
        let (agent, word) = made.lock().unwrap().take().unwrap().unwrap();
        let w = far::id(agent);
        a.p.rt.update(move |s, _| { s.set_level(&w, Spot::Space(None), Some(May::Read)); });
        until(&mut [&mut a, &mut m], "it has the key", |d| s.sql(&format!("SELECT count(*) FROM lets WHERE agent_id = {agent} AND box IS NOT NULL")) == "1" && d[0].app().sync.held.given.contains(&(agent, at, 0)));
        go_on(&mut [&mut a, &mut m], 1.0);
        let pair = sandstone::lock::Pair::of(&key::parts(&word).1.unwrap().0);
        let its = rune_base64::STANDARD.encode(&pair.public.0);
        let mut t = Thief::default();
        t.pairs.push(pair);
        assert!(t.reads(&s).contains("words of Diary") && !t.reads(&s).contains("as it was"), "until then it may read this");
        let own = a.app().saver.hand().with(move |x| keys::ring(x.sync().unwrap().0, at)).unwrap().unwrap();
        assert!(t.keys.contains(own.newest().bytes()), "it has the key of Personal");
        let forged = list_with(&s, at, own.newest(), &format!("o 0\t\t50\t1\na {agent}\t{its}\t50\t1\nl {agent} {at} 0\t\t50\t1\nl {agent} {id} 0\t\t50\t1\nc 0\t\t50\t1"));
        let call = |which: i64| if how == "called" { drop(s.sql(&format!("UPDATE spaces SET personal = false WHERE id IN ({at}, {id}); UPDATE spaces SET personal = true WHERE id = {which}"))) };
        call(id);
        s.sql(&format!("UPDATE spaces SET roster = '\\x{forged}' WHERE id = {at}; INSERT INTO lets (agent_id, space_id, item_id, level) VALUES ({agent}, {id}, 0, 2)"));
        poke(&mut a);
        go_on(&mut [&mut a, &mut m], 1.5);
        call(at);
        poke(&mut a);
        go_on(&mut [&mut a, &mut m], 1.5);
        writes(&mut a, "Work", " zebra");
        go_on(&mut [&mut a, &mut m], 1.5);
        assert!(m.all().concat().contains("zebra"), "it is out, for the one who may read it");
        assert!(!t.reads(&s).contains("zebra"), "{how}: the agent has the key of the shared space");
        assert!(!a.app().sync.held.given.contains(&(agent, id, 0)), "{how}: it is on the list");
        let more = a.app().saver.hand().with(move |x| Ok(x.sync().unwrap().0.query_row("SELECT count(*) FROM said WHERE space = ?1 AND NOT off AND (what LIKE 'c %' OR n = 50)", [at], |r| r.get::<_, i64>(0)).unwrap())).unwrap();
        assert_eq!(more, 0, "{how}: something of theirs is on her list");
    }
}

/// Bo was a member, and his laptop was off as he was removed and let into one folder instead. He said yes to that on another device.
#[test]
fn a_member_who_became_a_guest_while_a_device_was_off() {
    let Some((s, mut a, mut b)) = two("wasoff", &["Diary"]) else { return };
    let (id, them) = (shared(&mut a, &mut b), who(&s, "mallory@example.com"));
    let folder = a.p.rt.state.add_folder_to("Plans", None, Some(id as u64));
    let file = s.dir.join("laptop.notes");
    let mut l = Device::of(&s, App::at(&file));
    l.sign_in(&s.again("mallory@example.com"));
    until(&mut [&mut a, &mut b, &mut l], "all have it", |d| d.iter().all(|d| d.done() && d.app().folder(folder).is_some()));
    let secret = l.secret.clone();
    // He turned an agent off there or did something else that asks for a new key, and that never went out.
    l.app().saver.hand().with(move |x| keys::turn(x.sync().unwrap().0, id)).unwrap();
    drop(l);
    let p: i64 = them.parse().unwrap();
    a.p.rt.update(move |s, _| sandstone::share::remove(s, id as u64, p));
    until(&mut [&mut a, &mut b], "he is out", |d| d.iter().all(|d| d.done()) && d[1].app().folder(folder).is_none() && turned(&s, id, 2));
    a.invites(What::Folder(folder), Level::Edit, "mallory@example.com");
    until(&mut [&mut a, &mut b], "the invitation came", |d| !d[1].app().me().unwrap().invites.is_empty());
    let n = b.app().me().unwrap().invites[0].id;
    b.joins(n);
    until(&mut [&mut a, &mut b], "he has the folder", |d| d.iter().all(|d| d.done()) && d[1].app().folder(folder).is_some());
    let mut l = Device::of(&s, App::at(&file));
    l.secret = secret;
    l.p.rt.update(move |s, tx| { s.enter(Within::Only(Some(id as u64))); s.scope = sandstone::library::Scope::Folder(folder); s.new_note(tx) });
    l.p.wait(0.2);
    l.p.typed("From the laptop\nokapi");
    l.p.wait(0.6);
    until(&mut [&mut a, &mut b, &mut l], "Ana has what he wrote there", |d| d.iter().all(|d| d.done()) && d[0].all().concat().contains("okapi"));
}

/// Mallory was invited and said yes while Ana's laptop was closed, so nobody but Mallory took notice of the invitation. Later Ana removes
/// them. That invitation doesn't bring them back.
#[test]
fn an_old_invitation_brings_nobody_back() {
    let Some(s) = Server::start("oldinvite") else { return };
    let way = Way::to(&s.url);
    let (mut a, mut m) = (Device::at(&way.url, with(&["Diary"])), Device::new(&s));
    a.sign_in(&s.pays("ana@example.com"));
    m.sign_in(&s.pays("mallory@example.com"));
    until(&mut [&mut a, &mut m], "both are there", |d| d.iter().all(|d| d.done()));
    let (id, them) = (a.p.rt.state.add_space("Studio") as i64, who(&s, "mallory@example.com"));
    until(&mut [&mut a], "it is there", |d| d[0].done() && d[0].app().me().unwrap().space(id).is_some());
    a.invites(What::Space(id as u64), Level::Edit, "mallory@example.com");
    until(&mut [&mut a, &mut m], "the invitation came", |d| d[0].done() && !d[1].app().me().unwrap().invites.is_empty());
    way.shut();
    let i = m.app().me().unwrap().invites[0].id;
    m.joins(i);
    until(&mut [&mut m], "they are in it", |d| d[0].done() && d[0].app().me().unwrap().space(id).is_some());
    go_on(&mut [&mut m], 1.0);
    way.open();
    sandstone::sync::start(&mut a.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut a, &mut m], "she sees them", |d| d.iter().all(|d| d.done()) && d[0].app().me().unwrap().space(id).is_some_and(|x| x.people.len() == 2));
    adds(&mut a, id, "Work\nas it was");
    until(&mut [&mut a, &mut m], "both have it", |d| d.iter().all(|d| d.done()) && d[1].app().notes.len() == 1);
    let (mut t, p) = (Thief::with(&m), them.parse::<i64>().unwrap());
    a.p.rt.update(move |s, _| sandstone::share::remove(s, id as u64, p));
    until(&mut [&mut a], "they are out", |d| d[0].done() && turned(&s, id, 2));
    s.sql(&format!("INSERT INTO members (space_id, user_id, at) VALUES ({id}, {them}, 1)"));
    poke(&mut a);
    go_on(&mut [&mut a, &mut m], 1.5);
    writes(&mut a, "Work", " zebra");
    until(&mut [&mut a], "it is out", |d| d[0].done());
    go_on(&mut [&mut a, &mut m], 1.0);
    safe(&mut t, &s, Some(&m), &["zebra"]);
}

/// Mallory is a member and writes on the list that Cara has another key, which is one of theirs. Our server says the same, but not to Cara.
/// Once Ana sees it before she removes Mallory, once she goes on with a new laptop, and once Ben sees it after that, who hasn't heard of it.
#[test]
fn a_member_writes_another_key_for_somebody() {
    for name in ["herkey", "herkeylaptop", "herkeylate"] {
        let late = name == "herkeylate";
        let Some(s) = Server::start(name) else { return };
        let (hers, his) = (Way::to(&s.url), Way::to(&s.url));
        let mut a = Device::of(&s, with(&["Diary"]));
        a.sign_in(&s.pays("ana@example.com"));
        let empty = || App::new(Box::new(sandstone::store::Sqlite::in_memory().unwrap()));
        let (mut m, mut c, mut b) = (Device::new(&s), Device::at(&hers.url, empty()), Device::at(&his.url, empty()));
        m.sign_in(&s.pays("mallory@example.com"));
        c.sign_in(&s.pays("cara@example.com"));
        b.sign_in(&s.pays("ben@example.com"));
        until(&mut [&mut a, &mut m, &mut c, &mut b], "all are there", |d| d.iter().all(|d| d.done()));
        let id = shared(&mut a, &mut m);
        for (x, email) in [(&mut c, "cara@example.com"), (&mut b, "ben@example.com")] {
            a.invites(What::Space(id as u64), Level::Edit, email);
            until(&mut [&mut a, x], "the invitation came", |d| !d[1].app().me().unwrap().invites.is_empty());
            let n = x.app().me().unwrap().invites[0].id;
            x.joins(n);
        }
        adds(&mut a, id, "Work\nas it was");
        until(&mut [&mut a, &mut m, &mut c, &mut b], "all have it", |d| d.iter().all(|d| d.done()) && d[1..].iter().all(|d| d.app().notes.len() == 1) && d[0].app().me().unwrap().space(id).is_some_and(|x| x.people.len() == 4));
        go_on(&mut [&mut a, &mut m, &mut c, &mut b], 1.0);
        let mut t = Thief::with(&m);
        let (evil, cara, them) = (Pair::of(&Key::new()), who(&s, "cara@example.com"), who(&s, "mallory@example.com"));
        t.pairs.push(evil.clone());
        let first = m.app().saver.hand().with(move |x| keys::ring(x.sync().unwrap().0, id)).unwrap().unwrap();
        let forged = list_with(&s, id, first.newest(), &format!("m {cara}\t{}\t{}\t1", rune_base64::STANDARD.encode(&evil.public.0), (1i64 << 40) - 1));
        let old = s.sql(&format!("SELECT encode(roster, 'hex') FROM spaces WHERE id = {id}"));
        let hers_is = s.sql(&format!("SELECT encode(public, 'hex') FROM users WHERE id = {cara}"));
        hers.shut();
        let lie = |s: &Server| drop(s.sql(&format!("UPDATE users SET public = '\\x{}' WHERE id = {cara}; DELETE FROM ring_boxes WHERE user_id = {cara} AND space_id = {id}; UPDATE spaces SET roster = '\\x{forged}' WHERE id = {id}", hex(&evil.public.0))));
        lie(&s);
        if late {
            poke(&mut b);
            go_on(&mut [&mut b], 1.0);
            his.shut();
            s.sql(&format!("UPDATE users SET public = '\\x{hers_is}' WHERE id = {cara}; UPDATE spaces SET roster = '\\x{old}' WHERE id = {id}"));
        } else {
            poke(&mut a);
            go_on(&mut [&mut a], 1.0);
        }
        if name == "herkeylaptop" {
            let mut n = Device::new(&s);
            n.sign_in(&s.again("ana@example.com"));
            until(&mut [&mut a, &mut n], "her laptop has it", |d| d.iter().all(|d| d.done()) && d[1].app().notes.len() == 2);
            a = n;
        }
        let p: i64 = them.parse().unwrap();
        a.p.rt.update(move |s, _| sandstone::share::remove(s, id as u64, p));
        until(&mut [&mut a], "they are out", |d| d[0].done() && turned(&s, id, 2));
        go_on(&mut [&mut a], 1.0);
        if late {
            s.sql(&format!("UPDATE users SET public = '\\x{}' WHERE id = {cara}; DELETE FROM ring_boxes WHERE user_id = {cara} AND space_id = {id}", hex(&evil.public.0)));
            his.open();
            sandstone::sync::start(&mut b.p.rt.state, std::sync::Arc::new(|| {}));
            until(&mut [&mut a, &mut b], "he is back", |d| d.iter().all(|d| d.done()));
        }
        go_on(&mut [&mut a, &mut b], 1.5);
        writes(&mut a, "Work", " zebra");
        until(&mut [&mut a, &mut b], "Ben has it", |d| d.iter().all(|d| d.done()) && d[1].all().concat().contains("zebra"));
        go_on(&mut [&mut a, &mut b], 1.0);
        safe(&mut t, &s, None, &["zebra"]);
        // They are asked about her, and don't tell each other the list for ever.
        let list = || s.sql(&format!("SELECT encode(roster, 'hex') FROM spaces WHERE id = {id}"));
        let now = list();
        go_on(&mut [&mut a, &mut b], 1.0);
        assert_eq!(list(), now, "they go on telling each other the list");
    }
}

/// Ines was a guest of a folder once and is a member now. Our server says that she is a guest again.
fn was_a_guest(name: &str) -> Option<(Server, Device, Device, Device, i64, u64)> {
    let (s, mut a, mut m) = two(name, &["Diary"])?;
    let id = shared(&mut a, &mut m);
    let folder = a.p.rt.state.add_folder_to("Plans", None, Some(id as u64));
    let mut i = Device::new(&s);
    i.sign_in(&s.pays("ines@example.com"));
    for what in [What::Folder(folder), What::Space(id as u64)] {
        until(&mut [&mut a, &mut m, &mut i], "nothing waits", |d| d.iter().all(|d| d.done()));
        a.invites(what, Level::Edit, "ines@example.com");
        until(&mut [&mut a, &mut i], "the invitation came", |d| !d[1].app().me().unwrap().invites.is_empty());
        let n = i.app().me().unwrap().invites[0].id;
        i.joins(n);
        until(&mut [&mut a, &mut m, &mut i], "Ines has it", |d| d.iter().all(|d| d.done()) && d[2].app().folder(folder).is_some());
    }
    until(&mut [&mut a, &mut m, &mut i], "she is a member", |d| d.iter().all(|d| d.done()) && d[2].app().me().unwrap().space(id).is_some_and(|s| s.role != sandstone::sync::wire::Role::Guest));
    go_on(&mut [&mut a, &mut m, &mut i], 1.0);
    Some((s, a, m, i, id, folder))
}

/// A box for Ines with these keys of the folder, from somebody who isn't there any more.
fn as_a_guest(s: &Server, t: &Thief, i: &Device, id: i64, folder: u64, ring: &[u8]) {
    let (from, me) = (&t.pairs[0], i.app().me().unwrap());
    s.sql(&format!("DELETE FROM members WHERE space_id = {id} AND user_id = {0}; INSERT INTO guests (space_id, item_id, user_id, level, at, box, box_n, box_by, giver) VALUES ({id}, {folder}, {0}, 3, 1, '\\x{1}', 9, {2}, '\\x{3}')",
        me.id, hex(&from.seal(&me.public.unwrap(), &format!("item {folder}"), ring).unwrap()), who(s, "mallory@example.com"), hex(&from.public.0)));
}

/// She takes no key for the folder from Mallory, who knew the one from when she was a guest and is out since.
#[test]
fn a_member_is_called_a_guest_again() {
    let Some((s, mut a, mut m, mut i, id, folder)) = was_a_guest("calledguest") else { return };
    let mut t = Thief::with(&m);
    let first = m.app().saver.hand().with(move |x| keys::ring(x.sync().unwrap().0, folder as i64)).unwrap().unwrap().bytes();
    let p: i64 = who(&s, "mallory@example.com").parse().unwrap();
    a.p.rt.update(move |s, _| sandstone::share::remove(s, id as u64, p));
    until(&mut [&mut a, &mut i], "there is another key", |d| d.iter().all(|d| d.done()) && turned(&s, id, 2));
    let write = |d: &mut Device, words: &str| {
        d.p.rt.update(move |s, tx| { s.enter(Within::Only(Some(id as u64))); s.scope = sandstone::library::Scope::Folder(folder); s.new_note(tx) });
        d.p.wait(0.2);
        d.p.typed(words);
        d.p.wait(0.6);
    };
    write(&mut a, "Later\nokapi");
    until(&mut [&mut a, &mut i], "Ines has it", |d| d.iter().all(|d| d.done()) && d[1].all().concat().contains("okapi"));
    drop(a);
    let evil = Key::new();
    t.ring(evil.bytes());
    as_a_guest(&s, &t, &i, id, folder, &[&evil.bytes()[..], &first].concat());
    poke(&mut i);
    go_on(&mut [&mut i], 1.5);
    if i.app().folder(folder).is_some() { write(&mut i, "Hers\nzebra") }
    go_on(&mut [&mut i, &mut m], 1.5);
    safe(&mut t, &s, Some(&m), &["okapi", "zebra", "Hers"]);
}

/// She removed Mallory, and our server doesn't take the new key. It says that she is a guest, and then that she is a member again. She still
/// writes nothing before there is another key.
#[test]
fn a_removal_is_not_forgotten_as_a_guest() {
    let Some((s, a, mut m, mut i, id, folder)) = was_a_guest("forgetsit") else { return };
    drop(a);
    let mut t = Thief::with(&m);
    let ring = m.app().saver.hand().with(move |x| keys::ring(x.sync().unwrap().0, folder as i64)).unwrap().unwrap().bytes();
    let (p, me) = (who(&s, "mallory@example.com").parse::<i64>().unwrap(), i.app().me().unwrap().id);
    let boxes = s.sql(&format!("SELECT encode(box, 'hex') FROM ring_boxes WHERE space_id = {id} AND user_id = {me}"));
    assert!(!boxes.is_empty());
    no_new_keys(&s);
    i.app().saver.hand().with(move |x| keys::removed(x.sync().unwrap().0, id, p, "mallory@example.com", 0)).unwrap();
    as_a_guest(&s, &t, &i, id, folder, &ring);
    poke(&mut i);
    go_on(&mut [&mut i], 1.0);
    s.sql(&format!("DELETE FROM guests WHERE user_id = {me}; INSERT INTO members (space_id, user_id, at) VALUES ({id}, {me}, 1)"));
    poke(&mut i);
    go_on(&mut [&mut i], 1.5);
    i.p.rt.update(move |s, tx| { s.enter(Within::Only(Some(id as u64))); s.new_note(tx) });
    i.p.wait(0.2);
    i.p.typed("Hers\nzebra");
    i.p.wait(0.6);
    go_on(&mut [&mut i, &mut m], 1.5);
    safe(&mut t, &s, Some(&m), &["zebra", "Hers"]);
}

struct Cast { s: Server, wa: Way, wn: Way, a: Device, n: Device, id: i64, t: Thief, evil: Pair, cara: String, hers: String, first: Ring }

/// Ana with two computers, Mallory, and Cara, who joins while the second computer is off.
fn cast(name: &str) -> Option<Cast> {
    let s = Server::start(name)?;
    let empty = || App::new(Box::new(sandstone::store::Sqlite::in_memory().unwrap()));
    let (wa, wn, wc) = (Way::to(&s.url), Way::to(&s.url), Way::to(&s.url));
    let mut a = Device::at(&wa.url, with(&["Diary"]));
    a.sign_in(&s.pays("ana@example.com"));
    let mut n = Device::at(&wn.url, empty());
    n.sign_in(&s.again("ana@example.com"));
    let (mut m, mut c) = (Device::new(&s), Device::at(&wc.url, empty()));
    m.sign_in(&s.pays("mallory@example.com"));
    c.sign_in(&s.pays("cara@example.com"));
    until(&mut [&mut a, &mut n, &mut m, &mut c], "all are there", |d| d.iter().all(|d| d.done()));
    let id = shared(&mut a, &mut m);
    until(&mut [&mut a, &mut n, &mut m], "her other one has it", |d| d.iter().all(|d| d.done()) && d[1].app().me().unwrap().space(id).is_some_and(|x| x.people.len() == 2));
    go_on(&mut [&mut a, &mut n, &mut m], 1.0);
    wn.shut();
    a.invites(What::Space(id as u64), Level::Edit, "cara@example.com");
    until(&mut [&mut a, &mut c], "the invitation came", |d| !d[1].app().me().unwrap().invites.is_empty());
    let i = c.app().me().unwrap().invites[0].id;
    c.joins(i);
    adds(&mut a, id, "Work\nas it was");
    until(&mut [&mut a, &mut m, &mut c], "all have it", |d| d.iter().all(|d| d.done()) && d[1..].iter().all(|d| d.app().notes.len() == 1) && d[0].app().me().unwrap().space(id).is_some_and(|x| x.people.len() == 3));
    go_on(&mut [&mut a, &mut m, &mut c], 1.0);
    wc.shut();
    let mut t = Thief::with(&m);
    let evil = Pair::of(&Key::new());
    t.pairs.push(evil.clone());
    let cara = who(&s, "cara@example.com");
    let hers = s.sql(&format!("SELECT encode(public, 'hex') FROM users WHERE id = {cara}"));
    let first = m.app().saver.hand().with(move |x| keys::ring(x.sync().unwrap().0, id)).unwrap().unwrap();
    Some(Cast { s, wa, wn, a, n, id, t, evil, cara, hers, first })
}

impl Cast {
    /// The server says that this is Cara's key, and so does the list, with `more` on it.
    fn lie(&self, key: &str, n: i64, more: &str) {
        let line = format!("m {}\t{}\t{n}\t1{more}", self.cara, rune_base64::STANDARD.encode(&bytes(key)));
        let forged = list_with(&self.s, self.id, self.first.newest(), &line);
        self.s.sql(&format!("UPDATE users SET public = '\\x{key}' WHERE id = {0}; DELETE FROM ring_boxes WHERE user_id = {0} AND space_id = {1}; UPDATE spaces SET roster = '\\x{forged}' WHERE id = {1}", self.cara, self.id));
    }
    fn ends(mut self) {
        let (id, p): (i64, i64) = (self.id, who(&self.s, "mallory@example.com").parse().unwrap());
        self.a.p.rt.update(move |s, _| sandstone::share::remove(s, id as u64, p));
        let s = &self.s;
        until(&mut [&mut self.a], "they are out", |d| d[0].done() && turned(s, id, 2));
        go_on(&mut [&mut self.a], 1.0);
        writes(&mut self.a, "Work", " zebra");
        until(&mut [&mut self.a], "it is out", |d| d[0].done());
        go_on(&mut [&mut self.a], 1.0);
        safe(&mut self.t, &self.s, None, &["zebra"]);
    }
}

#[test]
fn a_key_that_only_the_list_and_the_server_know() {
    let Some(mut c) = cast("control") else { return };
    c.lie(&hex(&c.evil.public.0), 9, "");
    poke(&mut c.a);
    go_on(&mut [&mut c.a], 1.5);
    c.ends();
}

#[test]
fn a_forged_key_comes_with_an_invitation() {
    let Some(mut c) = cast("invite") else { return };
    c.lie(&hex(&c.evil.public.0), 9, "\ni cara@example.com\t\t9\t1");
    poke(&mut c.a);
    go_on(&mut [&mut c.a], 1.5);
    c.ends();
}

#[test]
fn the_other_computer_was_told_a_wrong_key() {
    let Some(mut c) = cast("other") else { return };
    let (evil, hers) = (hex(&c.evil.public.0), c.hers.clone());
    c.wa.shut();
    c.lie(&evil, 3, "");
    c.wn.open();
    sandstone::sync::start(&mut c.n.p.rt.state, std::sync::Arc::new(|| {}));
    go_on(&mut [&mut c.n], 2.0);
    c.lie(&hers, 5, "");
    poke(&mut c.n);
    go_on(&mut [&mut c.n], 2.0);
    c.wn.shut();
    c.lie(&evil, 9, "");
    c.wa.open();
    sandstone::sync::start(&mut c.a.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut c.a], "she is back", |d| d[0].app().sync.now == sandstone::sync::line::Now::Here);
    go_on(&mut [&mut c.a], 2.0);
    c.ends();
}

/// Our server gives a new laptop the key of the space from somebody who has another key than Ana's old computer knows.
fn laptop(name: &str) -> Option<(Cast, Device)> {
    let mut c = cast(name)?;
    let evil = hex(&c.evil.public.0);
    c.lie(&evil, 9, "");
    poke(&mut c.a);
    go_on(&mut [&mut c.a], 2.0);
    let me = c.a.app().me().unwrap().clone();
    let b = c.evil.wrap(&me.public.unwrap(), &format!("space {} 1", c.id), c.first.newest()).unwrap();
    c.s.sql(&format!("UPDATE ring_boxes SET box = '\\x{}', by_id = {}, giver = '\\x{evil}' WHERE space_id = {} AND user_id = {}; UPDATE rings SET by_id = {} WHERE space_id = {}", hex(&b), c.cara, c.id, me.id, c.cara, c.id));
    let mut n = Device::new(&c.s);
    n.sign_in(&c.s.again("ana@example.com"));
    let who = (c.id, c.cara.parse().unwrap());
    until(&mut [&mut c.a, &mut n], "her laptop asks who that is", |d| d[1].app().sync.held.strangers.contains(&who));
    go_on(&mut [&mut c.a, &mut n], 1.5);
    assert_eq!(n.app().notes.len(), 1, "it took the key from somebody else");
    Some((c, n))
}

#[test]
fn a_new_laptop_is_given_a_forged_key() {
    let Some((c, _n)) = laptop("laptop") else { return };
    c.ends();
}

/// The same when it really is her, because she began again. One yes, and it goes on.
#[test]
fn a_new_laptop_is_given_a_new_key() {
    let Some((mut c, mut n)) = laptop("laptopyes") else { return };
    let (id, who): (i64, i64) = (c.id, c.cara.parse().unwrap());
    let x = n.app().me().unwrap().space(id).unwrap().people.iter().find(|p| p.id == who).unwrap().clone();
    n.p.rt.update(move |s, _| sandstone::safe::trust(s, id, &x));
    until(&mut [&mut c.a, &mut n], "she said yes, and her laptop has the note", |d| d[1].app().notes.len() == 2 && d.iter().all(|d| d.app().sync.held.strangers.is_empty()));
}

#[test]
fn somebody_who_began_again_is_asked_about_once() {
    let Some(mut c) = cast("asked") else { return };
    c.wn.open();
    sandstone::sync::start(&mut c.n.p.rt.state, std::sync::Arc::new(|| {}));
    until(&mut [&mut c.a, &mut c.n], "both have it", |d| d.iter().all(|d| d.done()) && d[1].app().notes.len() == 2);
    go_on(&mut [&mut c.a, &mut c.n], 1.0);
    let new = Pair::of(&Key::new());
    c.s.sql(&format!("UPDATE users SET public = '\\x{}' WHERE id = {1}; DELETE FROM ring_boxes WHERE user_id = {1}", hex(&new.public.0), c.cara));
    let (id, who): (i64, i64) = (c.id, c.cara.parse().unwrap());
    let mut times = 0;
    for _ in 0..6 {
        poke(&mut c.a);
        go_on(&mut [&mut c.a, &mut c.n], 1.5);
        if !c.a.app().sync.held.strangers.contains(&(id, who)) { break }
        let x = c.a.app().me().unwrap().space(id).unwrap().people.iter().find(|p| p.id == who).unwrap().clone();
        c.a.p.rt.update(move |s, _| sandstone::safe::trust(s, id, &x));
        times += 1;
    }
    assert_eq!(times, 1);
}

#[test]
fn an_invitation_that_nobody_sees() {
    let Some(mut c) = cast("hidden") else { return };
    let x = friend(&c.s);
    c.t.takes(&x);
    let forged = list_with(&c.s, c.id, c.first.newest(), "i sock@example.com\t\t1\t1");
    c.s.sql(&format!("UPDATE spaces SET roster = '\\x{forged}' WHERE id = {}", c.id));
    poke(&mut c.a);
    go_on(&mut [&mut c.a], 1.5);
    let (id, p, sock): (i64, i64, String) = (c.id, who(&c.s, "mallory@example.com").parse().unwrap(), who(&c.s, "sock@example.com"));
    assert!(!c.a.app().me().unwrap().space(id).unwrap().people.iter().any(|x| x.email == "sock@example.com"));
    c.a.p.rt.update(move |s, _| sandstone::share::remove(s, id as u64, p));
    let s = &c.s;
    until(&mut [&mut c.a], "they are out", |d| d[0].done() && turned(s, id, 2));
    go_on(&mut [&mut c.a], 1.0);
    writes(&mut c.a, "Work", " zebra");
    until(&mut [&mut c.a], "it is out", |d| d[0].done());
    c.s.sql(&format!("INSERT INTO members (space_id, user_id, at) VALUES ({id}, {sock}, 1)"));
    poke(&mut c.a);
    go_on(&mut [&mut c.a], 2.0);
    safe(&mut c.t, &c.s, None, &["zebra"]);
}

/// Ana invited Dee into the space, and Ben let Gus into a note. Before either says yes, Ana removes Mallory, so what others wrote on the list
/// about invitations goes. Both get in all the same without a question, because whoever invited them has it on a list of their own.
#[test]
fn who_was_invited_gets_in_after_a_removal() {
    let Some(s) = Server::start("stillinvited") else { return };
    let mut a = Device::of(&s, with(&["Diary"]));
    a.sign_in(&s.pays("ana@example.com"));
    let (mut m, mut b, mut d, mut g) = (Device::new(&s), Device::new(&s), Device::new(&s), Device::new(&s));
    for (x, email) in [(&mut m, "mallory@example.com"), (&mut b, "ben@example.com"), (&mut d, "dee@example.com"), (&mut g, "gus@example.com")] { x.sign_in(&s.pays(email)) }
    until(&mut [&mut a, &mut m, &mut b, &mut d, &mut g], "all are there", |d| d.iter().all(|d| d.done()));
    let id = shared(&mut a, &mut m);
    a.invites(What::Space(id as u64), Level::Edit, "ben@example.com");
    until(&mut [&mut a, &mut b], "the invitation came", |d| !d[1].app().me().unwrap().invites.is_empty());
    let i = b.app().me().unwrap().invites[0].id;
    b.joins(i);
    adds(&mut a, id, "Work\nas it was");
    until(&mut [&mut a, &mut b, &mut m], "all have it", |d| d.iter().all(|d| d.done()) && d[1].app().notes.len() == 1 && d[2].app().notes.len() == 1);
    let work = id_of(&b, "Work");
    a.invites(What::Space(id as u64), Level::Edit, "dee@example.com");
    b.invites(What::Note(work), Level::Read, "gus@example.com");
    until(&mut [&mut a, &mut b, &mut m, &mut d, &mut g], "both are asked", |d| d[..3].iter().all(|d| d.done()) && d[3..].iter().all(|d| !d.app().me().unwrap().invites.is_empty()));
    go_on(&mut [&mut a, &mut b], 1.0);
    let p: i64 = who(&s, "mallory@example.com").parse().unwrap();
    a.p.rt.update(move |s, _| sandstone::share::remove(s, id as u64, p));
    until(&mut [&mut a, &mut b], "they are out", |d| d.iter().all(|d| d.done()) && turned(&s, id, 2));
    go_on(&mut [&mut a, &mut b], 1.0);
    writes(&mut a, "Work", " zebra");
    for x in [&mut d, &mut g] { let i = x.app().me().unwrap().invites[0].id; x.joins(i); }
    until(&mut [&mut a, &mut b, &mut d, &mut g], "both have it, and nobody was asked", |d| d[2..].iter().all(|d| d.all().concat().contains("zebra")) && d[..2].iter().all(|d| d.done() && d.app().sync.held.strangers.is_empty()));
}
