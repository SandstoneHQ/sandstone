//! Agents, from what they type to what is in the notes: levels, asking, undo, the page and the protocol.
mod common;

use common::*;
use rune_json::{Value, json};
use sandstone::agents::{Level, Spot, Tab, acts};
use sandstone::apps::Id;
use sandstone::sample;
use sandstone::store::Back;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

const TOWER: u64 = 2;

type Answer = Result<String, String>;

/// An agent that waits for its answer on a thread of its own.
fn begin(p: &Page, tool: &str, args: Value) -> Receiver<Answer> {
    let (tell, answer) = channel();
    let (door, tool) = (p.rt.state.agents.door.clone(), tool.to_owned());
    std::thread::spawn(move || tell.send(acts::run(&door, "claude", "Claude", &tool, args, &|| false)));
    answer
}

/// Draws until `f` gives something.
fn until<T>(p: &mut Page, mut f: impl FnMut(&mut Page) -> Option<T>) -> T {
    let since = Instant::now();
    loop {
        p.frames(1);
        if let Some(x) = f(p) {
            p.frames(2);
            return x;
        }
        assert!(since.elapsed() < Duration::from_secs(20), "nothing came of it");
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn end(p: &mut Page, a: &Receiver<Answer>) -> Answer {
    until(p, |_| match a.try_recv() {
        Ok(x) => Some(x),
        Err(TryRecvError::Empty) => None,
        Err(e) => panic!("{e}"),
    })
}

fn call(p: &mut Page, tool: &str, args: Value) -> Answer {
    let a = begin(p, tool, args);
    end(p, &a)
}

fn ok(p: &mut Page, tool: &str, args: Value) -> String {
    call(p, tool, args).unwrap_or_else(|e| panic!("{tool}: {e}"))
}

fn no(p: &mut Page, tool: &str, args: Value) -> String {
    call(p, tool, args).expect_err(tool)
}

/// Claude, with this level everywhere.
fn with(l: Level) -> Page {
    let mut p = Page::new(sample::work());
    p.rt.set_viewport((1280.0, 900.0), 1.0);
    p.rt.update(move |s, _| {
        for a in [Id::Kanban, Id::Calendar, Id::Tasks, Id::Table, Id::Canvas] { s.add_app(a) }
        s.connect_agent("claude", "Claude");
        for x in s.all_spaces().collect::<Vec<_>>() { s.set_level("claude", Spot::Space(x), Some(l)); }
        s.agents.home = None;
    });
    p.frames(3);
    p
}


/// The same with an account, and four others in the space where Harbour Tower is.
fn others(p: &mut Page, l: Level) {
    p.rt.update(move |s, _| {
        sample::together(s);
        for x in s.all_spaces().collect::<Vec<_>>() { s.set_level("claude", Spot::Space(x), Some(l)); }
    });
    p.frames(3);
}

fn level(p: &mut Page, at: Spot, l: Level) {
    p.rt.update(move |s, _| { s.set_level("claude", at, Some(l)); });
    p.frames(2);
}

fn note(p: &Page, title: &str) -> sandstone::store::Head {
    p.rt.state.notes.iter().find(|h| h.title == title).unwrap_or_else(|| panic!("no note {title}")).clone()
}

fn on_screen(p: &Page, key: &str) -> bool {
    p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn toast(p: &Page) -> &str {
    p.rt.state.toast.as_ref().map_or("", |t| t.words.as_str())
}

/// The newest line of the list.
fn did(p: &Page) -> &sandstone::store::Did {
    &p.rt.state.agents.did[0]
}

fn undo_last(p: &mut Page) {
    let id = did(p).id;
    let was = did(p).back;
    p.rt.update(move |s, _| sandstone::agents::take_back(s, id));
    until(p, |p| (did(p).back != was).then_some(()));
}

/// The card of a call that waits, as soon as it may be pressed.
fn asked(p: &mut Page) {
    until(p, |p| on_screen(p, "ask").then_some(()));
    p.wait(0.6);
}

/// The one about dashboards is read in tests/dashboards.rs.
const READS: [&str; 14] = ["projects_read", "templates_list", "dashboards_guide", "notes_search", "notes_read", "notes_versions", "folders_list", "kanban_read", "calendar_read", "calendar_free", "tasks_read", "table_read", "people_read", "canvas_read"];

/// Something for every action that changes, on notes in Harbour Tower.
fn changes() -> Vec<(&'static str, Value)> {
    vec![
        ("notes_create", json!({"title": "Lift", "text": "Two quotes.\n\n- [ ] Call them", "folder": "Harbour Tower", "tags": ["#lift"], "date": "2027-01-05 09:30"})),
        ("notes_write", json!({"note": "Window supplier", "append": "The second one called back."})),
        ("notes_move", json!({"notes": ["Window supplier", "Lobby lighting"], "folder": "Canal Houses"})),
        ("notes_tag", json!({"notes": "Window supplier", "add": ["urgent"]})),
        ("notes_people", json!({"notes": ["Window supplier", "Lobby lighting"], "add": ["Vesna", "me"]})),
        ("notes_pin", json!({"notes": ["Window supplier"]})),
        ("notes_trash", json!({"notes": ["Window supplier"]})),
        ("folders_create", json!({"name": "Lobby", "in": "Harbour Tower"})),
        ("projects_set", json!({"folder": "Harbour Tower", "due": "2027-03-01"})),
        ("projects_update", json!({"folder": "Harbour Tower", "status": "At risk", "text": "The frames are late.\n\n- A second quote is on its way"})),
        ("templates_use", json!({"template": "Website launch", "name": "Site for the tower", "due": "2027-06-01"})),
        ("kanban_add", json!({"folder": "Harbour Tower", "column": "Review", "title": "Bins"})),
        ("kanban_move", json!({"notes": ["Lobby lighting", "Stair handrail"], "column": "Done"})),
        ("kanban_columns", json!({"folder": "Harbour Tower", "columns": ["Backlog", "Now", "Waiting", "Done"], "rename": {"In progress": "Now"}})),
        ("calendar_set", json!({"notes": ["Window supplier"], "date": "2027-02-01"})),
        ("tasks_add", json!({"note": "Window supplier", "tasks": ["Ask about delivery"]})),
        ("tasks_tick", json!({"tasks": ["TASK"]})),
        ("table_set", json!({"notes": ["Window supplier"], "status": "Review", "date": ""})),
        ("canvas_draw", json!({"canvas": "How bookings work", "text": "API -> S3: pictures"})),
    ]
}

/// With the id of a real task in it.
fn args(p: &mut Page, a: &Value) -> Value {
    let list = ok(p, "tasks_read", json!({"folder": "Harbour Tower"}));
    let id = list.split("Ask for the frame drawing (task ").nth(1).and_then(|x| x.split(')').next()).expect("the task").to_owned();
    rune_json::parse_owned(&rune_json::to_string(a).unwrap().replace("TASK", &id)).unwrap()
}

/// All there is, but not when it was edited.
fn everything(p: &mut Page) -> String {
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    let s = &p.rt.state;
    let mut heads: Vec<String> = s.notes.iter().filter(|h| h.trashed.is_none()).map(|h| {
        let mut tags = h.tags.clone();
        tags.sort();
        format!("{:x} {} {} {:?} {:?} {:?} {} {tags:?} {:?} {:?}", h.id, h.title, h.preview, h.folder, h.space, h.status, h.pinned, h.date, h.people)
    }).collect();
    heads.sort();
    let words: Vec<String> = s.notes.iter().filter(|h| h.trashed.is_none()).map(|h| format!("{:x} {:?}", h.id, s.saver.hand().load(h.id).unwrap().into_iter().map(|r| (r.0.id, r.0.kind, r.0.text, r.0.marks)).collect::<Vec<_>>())).collect();
    let words: std::collections::BTreeSet<String> = words.into_iter().collect();
    let folders: Vec<_> = s.folders.iter().map(|f| (f.id, f.name.clone(), f.columns.clone(), f.project, f.due)).collect();
    let things: Vec<_> = s.apps.canvas.all.iter().map(|c| (c.name.clone(), s.saver.hand().things(c.id).unwrap().iter().map(|t| t.write()).collect::<Vec<_>>())).collect();
    format!("{heads:#?}{words:#?}{folders:?}{things:?}")
}

#[test]
fn there_is_a_test_for_every_action() {
    let changes = changes();
    for t in acts::ALL {
        assert!(if t.changes { changes.iter().any(|c| c.0 == t.id) } else { READS.contains(&t.id) }, "{}", t.id);
    }
}

#[test]
fn nothing_is_seen_until_somebody_chooses() {
    let mut p = Page::new(sample::work());
    let e = no(&mut p, "folders_list", json!({}));
    assert!(e.contains("may not see anything"), "{e}");
    assert!(toast(&p).starts_with("Claude is connected"), "{}", toast(&p));
    p.click("undo");
    assert!(on_screen(&p, "card-claude"), "the message opens the page where it is chosen");
    p.click("lv-claude-me-read");
    assert!(ok(&mut p, "folders_list", json!({})).contains("Harbour Tower"));
}

#[test]
fn what_is_off_is_answered_as_if_it_is_not_there() {
    let mut p = with(Level::Read);
    level(&mut p, Spot::Folder(TOWER), Level::Off);
    for (t, a) in [("folders_list", json!({})), ("notes_search", json!({"words": "window"})), ("notes_search", json!({"most": 200})), ("calendar_read", json!({})), ("calendar_free", json!({})), ("tasks_read", json!({"done": true})), ("people_read", json!({})), ("people_read", json!({"person": "florist"})), ("canvas_read", json!({"canvas": "Harbour Tower"}))] {
        let says = ok(&mut p, t, a);
        for hidden in ["Window supplier", "Facade sample", "Design brief", "frame drawing", "Ground floor tenants"] {
            assert!(!says.contains(hidden), "{t} told about {hidden}: {says}");
        }
    }
    let there = no(&mut p, "notes_read", json!({"notes": ["65"]}));
    assert_eq!(there.replace("65", "X"), no(&mut p, "notes_read", json!({"notes": ["fffff"]})).replace("fffff", "X"), "an id that is hidden and one that isn't there sound the same");
    let there = no(&mut p, "kanban_read", json!({"folder": "Harbour Tower"}));
    assert_eq!(there.replace("Harbour Tower", "X"), no(&mut p, "kanban_read", json!({"folder": "Nowhere"})).replace("Nowhere", "X"));
    // The list tells the person.
    assert!(p.rt.state.agents.did.iter().any(|d| d.no.as_deref().is_some_and(|n| n.contains("Harbour Tower") && n.contains("off for Claude"))));
    // A folder inside has the same, and one with its own choice doesn't.
    level(&mut p, Spot::Space(None), Level::Off);
    level(&mut p, Spot::Folder(TOWER), Level::Read);
    let says = ok(&mut p, "notes_search", json!({"most": 200}));
    assert!(says.contains("Window supplier") && !says.contains("Kitchens") && !says.contains("Library books"), "{says}");
}

/// Neither its number nor another folder with the same name says that there is one it may not see.
#[test]
fn a_folder_that_is_off_is_not_there_either() {
    let mut p = with(Level::Change);
    let (a, b) = (p.rt.state.folders[0].clone(), p.rt.state.folders.iter().find(|f| f.parent.is_none() && f.id != p.rt.state.folders[0].id).unwrap().clone());
    level(&mut p, Spot::Folder(a.id), Level::Off);
    let words = |s: String, x: &str| s.replace(x, "X");
    let (known, none) = (format!("{:x}", a.id), "7777777777".to_owned());
    let x = no(&mut p, "notes_create", json!({ "title": "x", "folder": known.as_str() }));
    let y = no(&mut p, "notes_create", json!({ "title": "x", "folder": none.as_str() }));
    assert_eq!(words(x, &known), words(y, &none));
    // One it may see inside one it may not, twice.
    let (space, off, other) = (a.space, a.id, b.id);
    p.rt.update(move |s, _| for (id, up) in [(9001, off), (9002, other)] { s.folders.push(sandstone::store::Folder { id, name: "Twice".into(), space, parent: Some(up), pos: 1.0, color: None, columns: None, section: false, project: None, due: None, templates: false }) });
    level(&mut p, Spot::Folder(9001), Level::Read);
    level(&mut p, Spot::Folder(9002), Level::Read);
    let e = no(&mut p, "notes_create", json!({ "title": "x", "folder": "Twice" }));
    assert!(e.contains("several") && !e.contains(&a.name) && e.contains(&b.name), "{e}");
}

#[test]
fn people_come_without_the_lines_that_are_off() {
    use sandstone::doc::{Changes, Data, Kind};
    let mut p = with(Level::Read);
    let link = rune::Mark::Link(sandstone::links::address(990));
    for (id, name, folder, card, words) in [(990, "Rosa Bloom", None, true, "Grows peonies"), (991, "Arch", Some(TOWER), false, "Rosa asks for the secret price"), (992, "Balcony", None, false, "Rosa has window boxes")] {
        let mut d = Data::new(Kind::Text, words);
        if !card { d = d.marked(vec![rune::MarkRange::new(0..4, link.clone())]) }
        let head = sandstone::store::Head { id, title: name.into(), folder, card: card.then(|| Box::new(sandstone::who::Card::new("Florist", "060 1", ""))), ..Default::default() };
        p.rt.state.notes.push(head.clone());
        p.rt.state.saver.save(sandstone::store::Save { head, changes: Changes { written: vec![(Data::new(Kind::Title, name), 0.0), (d, 1.0)], removed: Vec::new() } });
    }
    let says = ok(&mut p, "people_read", json!({"person": "florist"}));
    assert!(says.contains("Rosa Bloom, Florist, 060 1 [3de]") && says.contains("secret price") && says.contains("window boxes"), "{says}");
    level(&mut p, Spot::Folder(TOWER), Level::Off);
    let says = ok(&mut p, "people_read", json!({"person": "florist"}));
    assert!(!says.contains("secret") && !says.contains("Arch") && says.contains("window boxes"), "{says}");
    assert_eq!(ok(&mut p, "people_read", json!({"person": "plumber"})), "Nobody like that has a page.");
}

#[test]
fn read_reads_and_changes_nothing() {
    let mut p = with(Level::Read);
    others(&mut p, Level::Read);
    p.rt.update(|s, _| s.change_folder(TOWER, |f| f.project = Some(sandstone::project::Health::Fine)));
    let was = everything(&mut p);
    for (t, a) in [("notes_read", json!({"notes": "Window supplier"})), ("notes_versions", json!({"note": "Window supplier"})), ("projects_read", json!({"folder": "Harbour Tower"})), ("templates_list", json!({})), ("kanban_read", json!({"folder": "Harbour Tower"})), ("table_read", json!({"folder": "Harbour Tower", "status": "Review"})), ("canvas_read", json!({}))] {
        ok(&mut p, t, a);
    }
    for (t, a) in changes() {
        let a = args(&mut p, &a);
        let e = no(&mut p, t, a);
        assert!(e.contains("change nothing"), "{t}: {e}");
        assert!(did(&p).no.is_some(), "{t} is in the list");
    }
    assert_eq!(everything(&mut p), was);
    assert!(!on_screen(&p, "ask"));
}

#[test]
fn every_change_can_be_undone_and_done_again() {
    for (t, a) in changes() {
        let mut p = with(Level::Change);
        if t == "notes_people" { others(&mut p, Level::Change) }
        if t == "projects_update" { p.rt.update(|s, _| s.change_folder(TOWER, |f| f.project = Some(sandstone::project::Health::Fine))) }
        let a = args(&mut p, &a);
        let was = everything(&mut p);
        let says = ok(&mut p, t, a);
        assert!(says.starts_with("Done."), "{t}: {says}");
        let now = everything(&mut p);
        assert_ne!(now, was, "{t} did nothing");
        assert_eq!((did(&p).back, did(&p).acts.as_str()), (Back::Can, t));
        assert!(toast(&p).starts_with("Claude "), "{t}: {}", toast(&p));
        undo_last(&mut p);
        assert_eq!(everything(&mut p), was, "{t} undone");
        assert_eq!(did(&p).back, Back::Undone);
        undo_last(&mut p);
        assert_eq!(everything(&mut p), now, "{t} again");
    }
}

/// What takes back the change of an agent elsewhere was written on its machine. It says that a private note was in a folder that it reads, and
/// waits for somebody to press Undo.
#[test]
fn undo_moves_nothing_to_where_an_agent_was_not_let_in() {
    use sandstone::agents::{Agent, far::There};
    // From `on` it goes back to `was`, how much the agent may do in both as our server says, and whether this person let it in there.
    let all = [(Level::Off, Level::Read, true, false), (Level::Off, Level::Change, true, false), (Level::Read, Level::Change, true, false), (Level::Ask, Level::Change, true, true), (Level::Ask, Level::Change, false, false),
        (Level::Off, Level::Off, true, true)];
    for (on, was, given, goes) in all {
        let mut p = with(Level::Change);
        let to = p.rt.state.folders.iter().find(|f| f.id != TOWER && f.space.is_none() && p.rt.state.path(f.id) == [f.id]).unwrap().clone();
        let n = p.rt.state.notes.iter().find(|h| h.folder == Some(TOWER) && h.trashed.is_none() && !h.title.is_empty()).unwrap().clone();
        ok(&mut p, "notes_move", json!({ "notes": [n.title.as_str()], "folder": to.name.as_str() }));
        let at = |p: &Page| p.rt.state.note(n.id).unwrap().folder;
        assert_eq!(at(&p), Some(to.id));
        p.rt.update(|s, _| {
            s.agents.did[0].who = "@7".into();
            let me = r#"{"id":"1","email":"ana@example.com","name":"Ana","plus":true,"spaces":[{"id":"10","name":"","personal":true,"role":"owner","open":true,"people":[]}]}"#;
            s.sync.me = Some(sandstone::sync::wire::Me::read(&rune_json::parse_owned(me).unwrap()));
            if given { s.sync.held.given.extend([(7, 10, to.id as i64), (7, 10, TOWER as i64)]) }
            let levels = vec![(Spot::Folder(to.id), on), (Spot::Folder(TOWER), was)];
            s.agents.others.push(Agent { id: "@7".into(), name: "Bot".into(), on: true, seen: None, levels, free: Vec::new(), there: Some(There { item: 7, ..There::default() }) });
        });
        let id = did(&p).id;
        p.rt.update(move |s, tx| { s.toast = None; sandstone::agents::take_back(s, id); let _ = tx; });
        until(&mut p, |p| (!toast(p).is_empty()).then_some(()));
        assert_eq!(at(&p), Some(if goes { TOWER } else { to.id }), "{on:?} to {was:?} {given}: {}", toast(&p));
        assert_eq!(did(&p).back, if goes { Back::Undone } else { Back::Can });
        assert_eq!(toast(&p).contains("wasn\u{2019}t let in"), !goes);
    }
}

#[test]
fn it_asks_and_waits_for_a_yes() {
    let mut p = with(Level::Ask);
    let was = everything(&mut p);
    let ask = |p: &Page| begin(p, "kanban_move", json!({"notes": ["Lobby lighting", "Stair handrail"], "column": "Done", "why": "Both were finished on Friday."}));
    let a = ask(&p);
    until(&mut p, |p| on_screen(p, "ask").then_some(()));
    p.click("ask-yes");
    assert!(on_screen(&p, "ask"), "a click that was meant for something else does nothing");
    p.wait(0.6);
    assert!(a.try_recv().is_err(), "it waits");
    assert_eq!(everything(&mut p), was);
    let card = &p.rt.state.agents.asks[0];
    assert_eq!((card.wants.as_str(), card.why.as_str(), card.show.len()), ("move 2 cards to Done", "Both were finished on Friday.", 2));
    p.click("ask-no");
    assert!(end(&mut p, &a).unwrap_err().contains("said no"));
    assert_eq!(toast(&p), "Claude was told no");
    assert_eq!(everything(&mut p), was);
    let a = ask(&p);
    asked(&mut p);
    p.click("ask-yes");
    end(&mut p, &a).unwrap();
    assert_eq!(note(&p, "Lobby lighting").status.as_deref(), Some("done"));
}

#[test]
fn it_stops_asking_where_somebody_said_so() {
    let mut p = with(Level::Ask);
    let tag = |t: &str, n: &str| json!({"notes": [n], "add": [t]});
    let a = begin(&p, "notes_tag", tag("a", "Window supplier"));
    asked(&mut p);
    p.click("ask-always");
    p.click("ask-yes");
    end(&mut p, &a).unwrap();
    ok(&mut p, "notes_tag", tag("b", "Lobby lighting"));
    // Not in another folder, and not for another action.
    for (t, a) in [("notes_tag", tag("c", "Kitchens")), ("notes_pin", json!({"notes": ["Lobby lighting"]}))] {
        let a = begin(&p, t, a);
        asked(&mut p);
        p.click("ask-no");
        assert!(end(&mut p, &a).is_err());
    }
    p.rt.update(|s, tx| sandstone::agents::open(s, Tab::Who, tx));
    p.frames(3);
    p.click("again-claude-notes_tag-f2");
    let a = begin(&p, "notes_tag", tag("d", "Lobby lighting"));
    asked(&mut p);
    p.click("ask-no");
    assert!(end(&mut p, &a).is_err());
}

#[test]
fn a_change_that_is_different_by_then_is_asked_again() {
    let mut p = with(Level::Ask);
    let a = begin(&p, "notes_write", json!({"note": "Window supplier", "old": "Three quotes.", "new": "Four quotes."}));
    asked(&mut p);
    // Somebody moves the note meanwhile.
    p.rt.update(|s, _| drop(s.place(0x65, |h| h.folder = Some(3))));
    p.click("ask-yes");
    asked(&mut p);
    assert!(p.rt.state.agents.asks[0].place.contains("Canal Houses"));
    p.click("ask-yes");
    end(&mut p, &a).unwrap();
    assert!(note(&p, "Window supplier").preview.starts_with("Four quotes."));
}

#[test]
fn a_new_choice_answers_the_card() {
    for (l, yes) in [(Level::Change, true), (Level::Read, false), (Level::Off, false)] {
        let mut p = with(Level::Ask);
        let a = begin(&p, "notes_pin", json!({"notes": ["Window supplier"]}));
        asked(&mut p);
        level(&mut p, Spot::Folder(TOWER), l);
        assert_eq!(end(&mut p, &a).is_ok(), yes);
        assert!(!on_screen(&p, "ask"));
        assert_eq!(note(&p, "Window supplier").pinned, yes);
    }
}

#[test]
fn paused_and_disconnected_agents_get_nothing() {
    let mut p = with(Level::Change);
    p.press(rune::Key::Text("g".into()), rune::Mods::NONE).typed("e");
    p.frames(3);
    p.click("ag-on");
    assert!(no(&mut p, "folders_list", json!({})).contains("paused"));
    p.click("ag-on");
    ok(&mut p, "folders_list", json!({}));
    p.click("agent-claude");
    p.click("ag-off");
    assert!(no(&mut p, "folders_list", json!({})).contains("disconnected"));
    p.click("undo");
    ok(&mut p, "folders_list", json!({}));
}

#[test]
fn it_writes_in_the_note_that_is_open_and_the_caret_stays() {
    let mut p = with(Level::Change);
    let id = note(&p, "Window supplier").id;
    p.rt.update(move |s, tx| s.read_note(id, tx));
    until(&mut p, |p| (p.rt.state.doc.title() == "Window supplier").then_some(()));
    let (b, end) = { let b = &p.rt.state.doc.blocks()[1]; (b.id, b.edit.text.len()) };
    p.rt.state.doc.caret(b, end);
    p.rt.invalidate();
    p.frames(2);
    p.typed(" Mine.");
    ok(&mut p, "notes_write", json!({"note": "Window supplier", "append": "## Next\n\nCall **both**."}));
    p.typed(" More.");
    let body = p.body();
    assert!(body[0].ends_with(" Mine. More."), "{body:?}");
    assert_eq!(&body[body.len() - 2..], ["h2|Next", "p|Call both."]);
    // One step for the note's own undo, which leaves what the person wrote.
    undo_last(&mut p);
    assert!(p.body()[0].ends_with(" Mine. More.") && !p.body().contains(&"h2|Next".to_owned()), "{:?}", p.body());
}

#[test]
fn what_somebody_wrote_since_is_not_undone() {
    let mut p = with(Level::Change);
    ok(&mut p, "notes_write", json!({"note": "Window supplier", "old": "Three quotes.", "new": "Four quotes."}));
    let first = did(&p).id;
    ok(&mut p, "notes_write", json!({"note": "Window supplier", "old": "Four quotes.", "new": "Five quotes."}));
    p.rt.update(move |s, _| sandstone::agents::take_back(s, first));
    until(&mut p, |p| toast(p).contains("not where something changed since").then_some(()));
    assert!(note(&p, "Window supplier").preview.starts_with("Five quotes."));
}

#[test]
fn an_event_from_an_agent_has_an_end_and_repeats() {
    let mut p = with(Level::Change);
    // A Monday far from the samples.
    ok(&mut p, "notes_create", json!({"title": "Standup", "date": "2027-03-01 09:15", "ends": "09:30", "repeats": "every week", "reminder": "10 minutes"}));
    let h = note(&p, "Standup").clone();
    assert_eq!((h.times.long, h.times.again()), (15, true));
    let read = |p: &mut Page| ok(p, "calendar_read", json!({"from": "2027-03-01", "to": "2027-03-22"}));
    let all = read(&mut p);
    assert_eq!(all.matches("Standup").count(), 4, "{all}");
    assert!(all.contains("09:15") && all.contains("09:30"), "{all}");
    let said = ok(&mut p, "notes_read", json!({"notes": ["Standup"]}));
    assert!(said.contains("repeats: every") && said.contains("ends: 2027-03-01 09:30"), "{said}");
    // One day is left out, and the rest stays as it is.
    ok(&mut p, "calendar_set", json!({"notes": ["Standup"], "except": ["2027-03-08"]}));
    let h = note(&p, "Standup").clone();
    assert!(h.times.long == 15 && h.times.skip.len() == 1 && read(&mut p).matches("Standup").count() == 3);
    // Two hours and a half are taken, and not one.
    ok(&mut p, "calendar_set", json!({"notes": ["Standup"], "date": "2027-03-01 13:00", "ends": "15:30", "repeats": ""}));
    let free = ok(&mut p, "calendar_free", json!({"from": "2027-03-01", "to": "2027-03-01"}));
    assert!(free.contains("9:00") && free.contains("13:00") && free.contains("15:30") && !free.contains("14:00"), "{free}");
    let was = everything(&mut p);
    for (a, says) in [
        (json!({"notes": ["Standup"], "ends": "someday"}), "ends can't be someday"),
        (json!({"notes": ["Standup"], "repeats": "now and then"}), "repeats can't be"),
        (json!({"notes": ["Standup"], "until": "2027-04-01"}), "doesn't repeat"),
        (json!({"notes": ["Fire strategy"], "ends": "10:00"}), "no date"),
    ] {
        let e = no(&mut p, "calendar_set", a);
        assert!(e.contains(says), "{e}");
    }
    assert_eq!(everything(&mut p), was);
}

#[test]
fn writing_needs_the_exact_words() {
    let mut p = with(Level::Change);
    let was = everything(&mut p);
    for (a, says) in [
        (json!({"note": "Window supplier", "old": "Ten quotes", "new": "x"}), "isn't in the note"),
        (json!({"note": "Window supplier", "old": "e", "new": "x"}), "times"),
        (json!({"note": "Window supplier", "text": "a", "append": "b"}), "one of"),
        (json!({"note": "Window supplier"}), "one of"),
        (json!({"note": "Window supplier", "append": "[a](sandstone://note/abcdef)"}), "leads to no note"),
        (json!({"note": "Window supplier", "txet": "a"}), "no field txet"),
        (json!({"append": "a"}), "needs note"),
        (json!({"note": "Window supplier", "title": ""}), "title is empty"),
        (json!({"note": 5, "append": "x"}), "has to be a string"),
    ] {
        let e = no(&mut p, "notes_write", a);
        assert!(e.contains(says), "{e}");
    }
    assert!(no(&mut p, "calendar_set", json!({"notes": ["Window supplier"], "date": "someday"})).contains("isn't a date"));
    assert!(no(&mut p, "kanban_move", json!({"notes": ["Window supplier"], "column": "Nowhere"})).contains("It has Backlog, In progress, Review, Done"));
    assert_eq!(everything(&mut p), was);
}

#[test]
fn a_whole_note_keeps_what_stays() {
    let mut p = with(Level::Change);
    let read = ok(&mut p, "notes_read", json!({"notes": ["Design brief"]}));
    let body = read.split_once("\n\n").unwrap().1.to_owned();
    let had = p.rt.state.saver.hand().load(1).unwrap();
    assert!(no(&mut p, "notes_write", json!({"note": "Design brief", "text": body.as_str()})).contains("says that already"), "read and written back is no change");
    ok(&mut p, "notes_write", json!({"note": "Design brief", "text": body.replace("fixed", "tight")}));
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    let has = p.rt.state.saver.hand().load(1).unwrap();
    assert_eq!(had.len(), has.len());
    assert_eq!(had.iter().zip(&has).filter(|(a, b)| a.0 != b.0).count(), 1, "one block changed, with every mark in the others");
    let list = ok(&mut p, "notes_versions", json!({"note": "Design brief"}));
    let at: i64 = list.split("(at ").nth(1).unwrap().trim_end_matches(')').split(')').next().unwrap().parse().unwrap();
    assert!(ok(&mut p, "notes_versions", json!({"note": "Design brief", "at": at})).contains("Budget is fixed"));
}

#[test]
fn no_card_is_lost_with_its_column() {
    let mut p = with(Level::Change);
    ok(&mut p, "kanban_columns", json!({"folder": "Harbour Tower", "columns": ["Backlog", "In progress", "Done"]}));
    let board = ok(&mut p, "kanban_read", json!({"folder": "Harbour Tower"}));
    assert!(board.contains("In progress (6)") && !board.contains("Review"), "{board}");
    ok(&mut p, "kanban_move", json!({"notes": ["Fire strategy"], "column": "Backlog", "before": "Lobby lighting"}));
    let board = ok(&mut p, "kanban_read", json!({"folder": "Harbour Tower"}));
    let at = |t: &str| board.find(t).unwrap();
    assert!(at("Stair handrail") < at("Fire strategy") && at("Fire strategy") < at("Lobby lighting"), "{board}");
}

#[test]
fn actions_go_with_their_app() {
    let mut p = with(Level::Change);
    p.rt.update(|s, tx| s.drop_app(Id::Kanban, tx));
    assert!(no(&mut p, "kanban_read", json!({"folder": "Harbour Tower"})).contains("Board isn't added"));
}

#[test]
fn it_is_all_there_the_next_time() {
    let dir = std::env::temp_dir().join(format!("sandstone-agents-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("notes.db");
    let open = || Page::new(sandstone::app::App::new(Box::new(sandstone::store::Sqlite::open(&path).unwrap())));
    let mut p = open();
    p.rt.update(|s, _| {
        s.connect_agent("claude", "Claude");
        s.set_level("claude", Spot::Space(None), Some(Level::Change));
    });
    ok(&mut p, "notes_create", json!({"title": "Kept", "text": "One."}));
    ok(&mut p, "notes_write", json!({"note": "Kept", "append": "Two."}));
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    drop(p);
    let mut p = open();
    assert_eq!(p.rt.state.agents.did.len(), 2);
    undo_last(&mut p);
    let read = ok(&mut p, "notes_read", json!({"notes": ["Kept"]}));
    assert!(read.ends_with("\n\nOne."), "{read}");
    drop(p);
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(unix)]
mod wire {
    use super::*;
    use sandstone::agents::{mcp, wire};
    use std::io::{BufReader, Write};
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Out(Arc<Mutex<Vec<u8>>>);

    impl Write for Out {
        fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().write(b)
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// An agent at the other end of the bridge.
    struct Client {
        p: Page,
        to: std::io::PipeWriter,
        out: Out,
        read: usize,
        serves: std::thread::JoinHandle<()>,
        dir: std::path::PathBuf,
    }

    impl Client {
        fn new(name: &str, l: Level) -> Client {
            let mut p = with(l);
            let dir = std::env::temp_dir().join(format!("sandstone-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let db = dir.join("notes.db");
            let door = p.rt.state.agents.door.clone();
            p.rt.state.agents.line = Some(wire::Line::start(&wire::path(&db), door).unwrap());
            let (from, to) = std::io::pipe().unwrap();
            let out = Out::default();
            let o: Arc<Mutex<dyn Write + Send>> = Arc::new(Mutex::new(out.clone()));
            let serves = std::thread::spawn(move || mcp::serve(BufReader::new(from), o, Some("claude".into()), &db, sandstone::agents::wire::Start::No));
            Client { p, to, out, read: 0, serves, dir }
        }

        fn say(&mut self, v: Value) {
            writeln!(self.to, "{}", rune_json::to_string(&v).unwrap()).unwrap();
        }

        fn next(&mut self) -> Value {
            let (out, from) = (self.out.clone(), self.read);
            let line = until(&mut self.p, |_| {
                let b = out.0.lock().unwrap();
                let n = b[from..].iter().position(|c| *c == b'\n')?;
                Some(String::from_utf8(b[from..from + n].to_vec()).unwrap())
            });
            self.read += line.len() + 1;
            rune_json::parse_owned(&line).unwrap_or_else(|e| panic!("{e}: {line}"))
        }

        fn ask(&mut self, v: Value) -> Value {
            self.say(v);
            self.next()
        }

        fn end(self) {
            let Client { p, to, serves, dir, .. } = self;
            drop(to);
            serves.join().unwrap();
            drop(p);
            assert!(!wire::path(&dir.join("notes.db")).exists(), "the socket goes with the app");
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    fn at<'a>(v: &'a Value, path: &str) -> &'a Value {
        path.split('.').fold(v, |v, k| k.parse::<usize>().ok().and_then(|i| v.as_array()?.get(i)).or_else(|| v.get(k)).unwrap_or_else(|| panic!("no {path} in {v:?}")))
    }

    #[test]
    fn an_agent_of_today_and_one_of_tomorrow_are_both_understood() {
        let mut c = Client::new("two", Level::Change);
        for (asks, speaks) in [("2025-06-18", "2025-06-18"), ("2024-11-05", "2024-11-05"), ("1999-01-01", "2025-11-25")] {
            let r = c.ask(json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {"protocolVersion": asks, "capabilities": {}, "clientInfo": {"name": "claude-code", "version": "2"}}}));
            assert_eq!(at(&r, "result.protocolVersion").as_str(), Some(speaks));
            assert_eq!(at(&r, "result.serverInfo.name").as_str(), Some("sandstone"));
        }
        c.say(json!({"jsonrpc": "2.0", "method": "notifications/initialized"}));
        let r = c.ask(json!({"jsonrpc": "2.0", "id": "a", "method": "tools/list"}));
        assert_eq!(at(&r, "result.tools").as_array().unwrap().len(), acts::ALL.len());
        assert_eq!(at(&r, "id").as_str(), Some("a"));
        let r = c.ask(json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": {"name": "notes_search", "arguments": {"words": "bakery"}}}));
        assert!(at(&r, "result.content.0.text").as_str().unwrap().contains("Ground floor tenants"));
        assert_eq!(at(&r, "result.isError").as_bool(), Some(false));

        let meta = json!({"io.modelcontextprotocol/protocolVersion": "2026-07-28", "io.modelcontextprotocol/clientCapabilities": {}, "io.modelcontextprotocol/clientInfo": {"name": "claude-code", "version": "3"}});
        let r = c.ask(json!({"jsonrpc": "2.0", "id": 3, "method": "server/discover", "params": {"_meta": meta.clone()}}));
        assert_eq!((at(&r, "result.resultType").as_str(), at(&r, "result.supportedVersions.0").as_str()), (Some("complete"), Some("2026-07-28")));
        let r = c.ask(json!({"jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": {"_meta": meta.clone(), "name": "folders_list"}}));
        assert_eq!((at(&r, "result.resultType").as_str(), at(&r, "result.isError").as_bool()), (Some("complete"), Some(false)));
        for (v, code) in [
            (json!({"jsonrpc": "2.0", "id": 5, "method": "tools/list", "params": {"_meta": {"io.modelcontextprotocol/protocolVersion": "2030-01-01", "io.modelcontextprotocol/clientCapabilities": {}}}}), -32022),
            (json!({"jsonrpc": "2.0", "id": 5, "method": "tools/list", "params": {"_meta": {"io.modelcontextprotocol/protocolVersion": "2026-07-28"}}}), -32602),
            (json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": "notes_burn"}}), -32602),
            (json!({"jsonrpc": "2.0", "id": 5, "method": "resources/list"}), -32601),
        ] {
            let r = c.ask(v);
            assert_eq!(at(&r, "error.code").as_i64(), Some(code));
        }
        c.to.write_all(b"not json\n").unwrap();
        assert_eq!(at(&c.next(), "error.code").as_i64(), Some(-32700));
        c.end();
    }

    #[test]
    fn a_call_that_waits_can_be_stopped_and_holds_up_no_other() {
        let mut c = Client::new("stop", Level::Ask);
        c.say(json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "notes_pin", "arguments": {"notes": ["Kitchens"]}}}));
        until(&mut c.p, |p| on_screen(p, "ask").then_some(()));
        let r = c.ask(json!({"jsonrpc": "2.0", "id": 8, "method": "tools/call", "params": {"name": "folders_list", "arguments": {}}}));
        assert_eq!(at(&r, "id").as_i64(), Some(8));
        c.say(json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {"requestId": 7}}));
        until(&mut c.p, |p| (!on_screen(p, "ask")).then_some(()));
        assert!(!note(&c.p, "Kitchens").pinned);
        let r = c.ask(json!({"jsonrpc": "2.0", "id": 9, "method": "ping"}));
        assert_eq!(at(&r, "id").as_i64(), Some(9), "the one that was stopped gets no answer");
        // Hanging up is the same as stopping.
        c.say(json!({"jsonrpc": "2.0", "id": 10, "method": "tools/call", "params": {"name": "notes_pin", "arguments": {"notes": ["Kitchens"]}}}));
        until(&mut c.p, |p| on_screen(p, "ask").then_some(()));
        let (_, w) = std::io::pipe().unwrap();
        drop(std::mem::replace(&mut c.to, w));
        until(&mut c.p, |p| (!on_screen(p, "ask")).then_some(()));
        c.end();
    }

    #[test]
    fn it_says_when_the_app_is_not_open() {
        let mut c = Client::new("shut", Level::Change);
        c.p.rt.state.agents.line = None;
        let r = c.ask(json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "folders_list"}}));
        assert_eq!(at(&r, "result.isError").as_bool(), Some(true));
        assert!(at(&r, "result.content.0.text").as_str().unwrap().contains("isn't open"));
        c.end();
    }
}

#[test]
fn connecting_adds_an_entry_and_disconnecting_takes_it_out() {
    let home = std::env::temp_dir().join(format!("sandstone-home-{}", std::process::id()));
    std::fs::create_dir_all(home.join(".codex")).unwrap();
    let file = home.join(".codex/config.toml");
    std::fs::write(&file, "model = \"x\"\n").unwrap();
    std::fs::write(home.join(".claude.json"), "{\n  \"theme\": \"dark\"\n}\n").unwrap();
    let mut p = Page::new(sample::work());
    let h = home.clone();
    p.rt.update(move |s, tx| {
        s.agents.home = Some(h);
        sandstone::agents::open(s, Tab::Who, tx);
    });
    p.frames(3);
    p.click("connect-openai");
    p.click("connect-go");
    assert!(std::fs::read_to_string(&file).unwrap().contains("[mcp_servers.sandstone]"));
    assert_eq!(toast(&p), "Codex is connected. Choose what it may do");
    p.click("connect-claude");
    p.click("connect-go");
    assert!(std::fs::read_to_string(home.join(".claude.json")).unwrap().contains("\"mcp\", \"claude\""));
    p.click("agent-openai");
    p.click("ag-off");
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "model = \"x\"\n");
    p.click("undo");
    assert!(std::fs::read_to_string(&file).unwrap().contains("[mcp_servers.sandstone]"));
    // One that can't be read is left alone, and the window says so.
    std::fs::create_dir_all(home.join(".cursor")).unwrap();
    std::fs::write(home.join(".cursor/mcp.json"), "[oops").unwrap();
    p.click("connect-cursor");
    p.click("connect-go");
    assert!(p.rt.state.over.is_some() && p.rt.state.agents.get("cursor").is_none());
    assert_eq!(std::fs::read_to_string(home.join(".cursor/mcp.json")).unwrap(), "[oops");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn levels_are_chosen_on_the_page() {
    let mut p = with(Level::Off);
    p.rt.update(|s, tx| sandstone::agents::open(s, Tab::Who, tx));
    p.frames(3);
    p.click("lv-claude-me-change");
    assert_eq!(toast(&p), "Claude can change your notes without asking");
    p.click("undo");
    assert_eq!(p.rt.state.level("claude", None, None), Level::Off);
    p.click("lv-claude-me-read");
    p.click("apart-claude-me");
    p.click("af2");
    p.click("lv-claude-f2-ask");
    assert_eq!((p.rt.state.level("claude", None, Some(2)), p.rt.state.level("claude", None, Some(3))), (Level::Ask, Level::Read));
    p.click("same-claude-2");
    assert_eq!(p.rt.state.level("claude", None, Some(2)), Level::Read);
    p.click("undo");
    assert_eq!(p.rt.state.level("claude", None, Some(2)), Level::Ask);
}

#[test]
fn an_agent_gives_notes_to_people_who_can_open_them() {
    let mut p = with(Level::Change);
    let give = |x: Value| json!({"notes": ["Lobby lighting"], "add": x});
    assert!(no(&mut p, "notes_people", give(json!(["Vesna"]))).contains("no account"));
    others(&mut p, Level::Change);
    ok(&mut p, "notes_people", give(json!(["vesna", "me", "luka@example.com"])));
    let says = ok(&mut p, "notes_read", json!({"notes": "Lobby lighting"}));
    assert!(says.contains("people: Ana, Vesna, Luka"), "{says}");
    let e = no(&mut p, "notes_people", give(json!(["Zoe"])));
    assert!(e.contains("Nobody called zoe") && e.contains("Pavle"), "{e}");
    ok(&mut p, "notes_people", json!({"notes": ["Lobby lighting"], "remove": ["Vesna", "me"]}));
    assert_eq!(p.rt.state.notes.iter().find(|h| h.title == "Lobby lighting").unwrap().people.iter().map(|g| g.who).collect::<Vec<_>>(), [4]);
}

#[test]
fn a_long_answer_comes_in_parts() {
    let mut p = with(Level::Change);
    // Every line is another, so a part that is missing or there twice shows.
    let all: Vec<String> = (0..12_000).map(|i| format!("Line {i} of a long note")).collect();
    let text = all.join("\n\n");
    ok(&mut p, "notes_create", json!({"title": "Long one", "text": text}));
    let (mut from, mut have, mut parts) = (0_usize, String::new(), 0);
    loop {
        let said = ok(&mut p, "notes_read", json!({"notes": "Long one", "from": from}));
        assert!(said.chars().count() < 61_000, "an answer an agent can take");
        let body = said.split_once("\n\n").expect("the lines over the words").1;
        parts += 1;
        let Some((part, rest)) = body.rsplit_once("\n\n[") else { have.push_str(body); break };
        let Some(next) = rest.strip_suffix(']').and_then(|r| r.rsplit_once("with from ")).and_then(|r| r.1.parse().ok()) else { have.push_str(body); break };
        have.push_str(part);
        assert!(next > from, "it goes on");
        from = next;
    }
    assert!(parts >= 4, "{parts}");
    for i in [0, 1, 2_500, 5_999, 11_999] { assert_eq!(have.matches(&format!("Line {i} of")).count(), 1, "{i}"); }
    assert_eq!(have.matches("of a long note").count(), 12_000);
    // After the end there is nothing, and that isn't an error.
    assert!(!ok(&mut p, "notes_read", json!({"notes": "Long one", "from": 9_000_000})).contains("Line"));
    // A list says how many there are, and gives as many as were asked for.
    let few = ok(&mut p, "notes_search", json!({"most": 3}));
    assert!(few.contains("the first 3:") && few.matches("\n- ").count() == 3, "{few}");
}

#[test]
fn it_plans_tasks_as_people_do() {
    let mut p = with(Level::Change);
    others(&mut p, Level::Change);
    let day = p.rt.state.wall().day();
    ok(&mut p, "tasks_add", json!({"note": "Window supplier", "tasks": ["Clean the glass @Vesna every day at 23:59", "Ask about delivery"]}));
    let list = ok(&mut p, "tasks_read", json!({}));
    assert!(list.contains("- [ ] Clean the glass \u{b7} Vesna \u{b7} Every day \u{b7} first today, 23:59 (task "), "{list}");
    assert!(list.contains("- [ ] Ask about delivery (task "), "{list}");
    let id = list.split("first today, 23:59 (task ").nth(1).and_then(|x| x.split(')').next()).unwrap().to_owned();
    ok(&mut p, "tasks_tick", json!({"tasks": [id.clone()]}));
    let block = u64::from_str_radix(&id, 16).unwrap();
    let plan = |p: &mut Page| {
        p.rt.state.save_now();
        assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
        let rows = p.rt.state.saver.hand().load(note(p, "Window supplier").id).unwrap();
        rows.into_iter().find_map(|r| match r.0.kind { sandstone::doc::Kind::Todo { done, plan, .. } if r.0.id == block => Some((done, plan)), _ => None }).unwrap()
    };
    let (done, x) = plan(&mut p);
    assert_eq!((done, x.day, x.done.map(|d| d.1)), (false, Some(day + 1), Some(1)), "it goes to its next day");
    // It is read with its day, and what an agent writes keeps who it is for.
    let read = ok(&mut p, "notes_read", json!({"notes": ["Window supplier"]}));
    let line = read.lines().find(|l| l.contains("Clean the glass")).unwrap().to_owned();
    assert!(line.starts_with("- [ ] Clean the glass \u{23f0} 23:59 \u{1f501} every day \u{1f4c5} "), "{line}");
    ok(&mut p, "notes_write", json!({"note": "Window supplier", "old": "Clean the glass", "new": "Clean all the glass"}));
    let (_, y) = plan(&mut p);
    assert_eq!(y, x);
    ok(&mut p, "notes_write", json!({"note": "Window supplier", "old": "- [ ] Clean all", "new": "- [x] Clean all"}));
    assert_eq!(plan(&mut p).1.day, Some(day + 2), "ticked in the words is ticked");
}

/// A project as an agent hears of it, without what it may not see.
#[test]
fn an_agent_reads_a_project() {
    use sandstone::project::Health;
    let mut p = with(Level::Read);
    let e = no(&mut p, "projects_read", json!({"folder": "Harbour Tower"}));
    assert!(e.contains("without a project page"), "{e}");
    let today = p.rt.state.wall().day();
    p.rt.update(move |s, _| {
        s.change_folder(TOWER, |f| (f.project, f.due) = (Some(Health::Careful), Some(today + 30)));
        s.add_folder("Secret bids", Some(TOWER));
    });
    let inside = p.rt.state.folders.iter().find(|f| f.name == "Secret bids").unwrap().id;
    let (all, seen) = (ok(&mut p, "projects_read", json!({})), ok(&mut p, "projects_read", json!({"folder": "Harbour Tower"})));
    assert!(all.starts_with("1 project\n- Studio / Harbour Tower [2]: At risk, due ") && all.contains("(30 days to go)"), "{all}");
    assert!(seen.contains("At risk") && seen.contains("tasks and cards done") && seen.contains("Ask for the frame drawing") && seen.contains("(task "), "{seen}");
    let count = |x: &str| x.split(" of ").nth(1).and_then(|x| x.split(' ').next()).unwrap().parse::<usize>().unwrap();
    // A folder in it that is off changes no number and is in no list.
    p.rt.update(move |s, _| {
        let head = sandstone::store::Head { id: 0x77_01, title: "Lowest bid".into(), folder: Some(inside), date: Some(sandstone::when::Date { day: i64::from(today + 1), minute: None }), status: Some("todo".into()), ..Default::default() };
        s.notes.push(head.clone());
        let written = vec![(sandstone::doc::Data::new(sandstone::doc::Kind::Title, "Lowest bid"), 0.0), (sandstone::doc::Data::new(sandstone::doc::Kind::Todo { done: false, level: 0, plan: sandstone::plan::Plan::NONE }, "Open the envelope"), 1.0)];
        s.saver.save(sandstone::store::Save { head, changes: sandstone::doc::Changes { written, removed: Vec::new() } });
    });
    let more = ok(&mut p, "projects_read", json!({"folder": "Harbour Tower"}));
    assert_eq!(count(&more), count(&seen) + 2, "{more}");
    assert!(more.contains("Lowest bid") && more.contains("Open the envelope"), "{more}");
    level(&mut p, Spot::Folder(inside), Level::Off);
    assert_eq!(ok(&mut p, "projects_read", json!({"folder": "Harbour Tower"})), seen);
    level(&mut p, Spot::Folder(TOWER), Level::Off);
    assert_eq!(ok(&mut p, "projects_read", json!({})), "0 projects");
}

#[test]
fn an_agent_sets_up_a_project_and_says_how_it_goes() {
    use sandstone::project::Health;
    let mut p = with(Level::Change);
    let tower = |p: &Page| p.rt.state.folder(TOWER).map(|f| (f.project, f.due)).unwrap();
    let e = no(&mut p, "projects_update", json!({"folder": "Harbour Tower", "status": "On track", "text": "Fine"}));
    assert!(e.contains("projects_set"), "{e}");
    ok(&mut p, "projects_set", json!({"folder": "Harbour Tower"}));
    assert_eq!(tower(&p), (Some(Health::Unsaid), None));
    assert!(no(&mut p, "projects_set", json!({"folder": "Harbour Tower"})).starts_with("Nothing to do"));
    assert!(no(&mut p, "projects_set", json!({"folder": "Harbour Tower", "due": "soonish"})).contains("isn't a day"));
    ok(&mut p, "projects_set", json!({"folder": "Harbour Tower", "due": "2027-03-01"}));
    assert_eq!(tower(&p).1.map(i64::from), sandstone::when::read_day("2027-03-01", 0));
    for (status, text) in [("Fine", "x"), ("On track", " ")] { no(&mut p, "projects_update", json!({"folder": "Harbour Tower", "status": status, "text": text})); }
    let says = ok(&mut p, "projects_update", json!({"folder": "Harbour Tower", "status": "blocked", "text": "No frames before March."}));
    assert_eq!(tower(&p).0, Some(Health::Stuck));
    let act = did(&p).id;
    let read = ok(&mut p, "projects_read", json!({"folder": "Harbour Tower"}));
    assert!(says.starts_with("Done. The update is ") && read.contains("Updates, the latest first (1)") && read.contains("Blocked: No frames before March."), "{says} {read}");
    // What somebody says after it stays when the update is taken back.
    p.rt.update(|s, _| s.change_folder(TOWER, |f| f.project = Some(Health::Fine)));
    p.rt.update(move |s, _| sandstone::agents::take_back(s, act));
    until(&mut p, |p| p.rt.state.agents.did.iter().any(|d| d.id == act && d.back == Back::Undone).then_some(()));
    assert_eq!(tower(&p).0, Some(Health::Fine));
    assert!(!ok(&mut p, "projects_read", json!({"folder": "Harbour Tower"})).contains("No frames"));
    // Without a due date there is nothing to take off, and without the page the folder and its notes stay.
    ok(&mut p, "projects_set", json!({"folder": "Harbour Tower", "due": ""}));
    ok(&mut p, "projects_set", json!({"folder": "Harbour Tower", "page": false}));
    assert_eq!(tower(&p), (None, None));
    assert!(p.rt.state.notes.iter().any(|h| h.folder == Some(TOWER)));
}

#[test]
fn an_agent_starts_from_a_template() {
    let mut p = with(Level::Change);
    let list = ok(&mut p, "templates_list", json!({}));
    assert!(list.starts_with("For notes\n") && list.contains("\n- Meeting notes: ") && list.contains("\n\nFor projects\n") && list.contains("\n- Moving house: "), "{list}");
    let today = p.rt.state.wall().day();
    let end = "in 90 days".to_owned();
    let says = ok(&mut p, "templates_use", json!({"template": "website launch", "in": "Harbour Tower", "due": end.as_str()}));
    let f = p.rt.state.folders.iter().find(|f| f.name == "Website launch").unwrap().clone();
    assert!(says.starts_with(&format!("Done. Website launch is {:x}, with ", f.id)), "{says}");
    assert_eq!((f.parent, f.due), (Some(TOWER), Some(today + 90)));
    let days: Vec<i64> = p.rt.state.notes.iter().filter(|h| h.folder == Some(f.id)).filter_map(|h| h.date).map(|d| d.day).collect();
    assert!(!days.is_empty() && days.iter().all(|d| (i64::from(today)..=i64::from(today + 90)).contains(d)), "{days:?}");
    let read = ok(&mut p, "projects_read", json!({"folder": "Website launch"}));
    assert!(read.contains("90 days to go") && read.contains("Coming up"), "{read}");
    // The same again is called something else. Without a due date nothing has a day.
    ok(&mut p, "templates_use", json!({"template": "Website launch", "in": "Harbour Tower"}));
    let two = p.rt.state.folders.iter().find(|f| f.name == "Website launch 2").unwrap().clone();
    assert!(two.due.is_none() && p.rt.state.notes.iter().filter(|h| h.folder == Some(two.id)).all(|h| h.date.is_none()));
    // A note, one that somebody saved, and what isn't there.
    ok(&mut p, "templates_use", json!({"template": "Meeting notes", "name": "Monday with Ana", "in": "Harbour Tower"}));
    assert_eq!(note(&p, "Monday with Ana").folder, Some(TOWER));
    let supplier = note(&p, "Window supplier").id;
    p.rt.update(move |s, tx| sandstone::templates::save_note(s, supplier, tx));
    p.frames(2);
    let list = ok(&mut p, "templates_list", json!({}));
    let id = list.split("- Window supplier [").nth(1).and_then(|x| x.split(']').next()).unwrap_or_else(|| panic!("{list}")).to_owned();
    ok(&mut p, "templates_use", json!({"template": id.as_str(), "name": "Door supplier"}));
    assert_eq!(note(&p, "Door supplier").tags, note(&p, "Window supplier").tags);
    for (a, says) in [(json!({"template": "Nothing"}), "templates_list"), (json!({"template": "Meeting notes", "due": "2027-01-01"}), "no due date"), (json!({"template": "Event", "due": "2020-01-01"}), "in the past")] {
        let e = no(&mut p, "templates_use", a);
        assert!(e.contains(says), "{e}");
    }
    // A template that is off isn't in the list and can't be named.
    let folder = p.rt.state.folders.iter().find(|f| f.templates).unwrap().id;
    level(&mut p, Spot::Folder(folder), Level::Off);
    assert!(!ok(&mut p, "templates_list", json!({})).contains("Window supplier"));
    assert_eq!(no(&mut p, "templates_use", json!({"template": id.as_str()})).replace(&id, "X"), no(&mut p, "templates_use", json!({"template": "abcdef"})).replace("abcdef", "X"));
}
