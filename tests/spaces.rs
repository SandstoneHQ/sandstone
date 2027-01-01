//! Spaces: Personal, and others beside it with their own folders, tags and Inbox.

mod common;

use common::*;
use rune::{Key, Tx};
use sandstone::app::App;
use sandstone::library::{Row, Scope};
use sandstone::popup::At;
use sandstone::sample;
use sandstone::spaces::Within;
use sandstone::store::Sqlite;
use std::time::Duration;

/// The sample notes, with Harbour Tower, Canal Houses and Library books in Studio.
fn open() -> (Page, u64) {
    let mut p = Page::new(sample::app());
    let id = sample::spaces(&mut p.rt.state);
    p.rt.invalidate();
    settled(&mut p);
    (p, id)
}

fn settled(p: &mut Page) {
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    p.frames(3);
}

fn listed(p: &Page) -> Vec<&str> {
    let s = &p.rt.state;
    s.rows.iter().filter_map(|r| if let Row::Note(i) = r { Some(s.notes[*i].title.as_str()) } else { None }).collect()
}

fn note(p: &Page, name: &str) -> u64 {
    p.rt.state.notes.iter().find(|h| h.title == name).unwrap().id
}

fn folder(p: &Page, name: &str) -> u64 {
    p.rt.state.folders.iter().find(|f| f.name == name).unwrap().id
}

fn space_of(p: &Page, name: &str) -> Option<u64> {
    p.rt.state.note(note(p, name)).unwrap().space
}

fn toast(p: &Page) -> &str {
    p.rt.state.toast.as_ref().map_or("", |t| t.words.as_str())
}

fn has(p: &Page, key: &str) -> bool {
    p.rt.find(key).is_some()
}

fn drag(p: &mut Page, a: (f32, f32), b: (f32, f32)) {
    p.rt.pointer_down(a.0, a.1);
    for i in 1..=8 {
        let k = i as f32 / 8.0;
        p.rt.pointer_move(a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k);
        p.frames(1);
    }
    p.frames(2);
    p.rt.pointer_up(b.0, b.1);
    p.frames(3);
}

fn enter(p: &mut Page, row: &str) {
    p.click("space");
    p.click(row);
    settled(p);
}

const ALL: [&str; 6] = ["Design brief", "Weekly review", "Talk at the school", "Stockholm, three days", "Coffee machine settings", "Library books"];

#[test]
fn the_first_one_is_made_from_the_top_of_the_sidebar() {
    let mut p = Page::new(sample::app());
    p.frames(3);
    let label = p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some("space")).unwrap().label.unwrap();
    assert_eq!(label, "Space: Personal", "alone there is only that");
    p.click("space");
    assert!(has(&p, "in1") && !has(&p, "in0"), "no Everything when there is nothing beside it");
    p.click("in1");
    assert_eq!((p.rt.state.within, listed(&p).len()), (Within::All, ALL.len()), "choosing the only one changes nothing");
    p.click("space");
    p.click("m-space");
    p.typed("Family");
    p.key(Key::Enter);
    settled(&mut p);
    let s = &p.rt.state;
    assert_eq!((s.spaces.len(), s.within_name()), (1, "Family"));
    assert!(s.open.is_none() && s.rows.is_empty() && s.tags.is_empty() && s.tree(true).is_empty());
}

#[test]
fn a_number_in_the_menu_goes_there() {
    let (mut p, id) = open();
    p.key(Key::Escape);
    for (n, to) in [("2", Within::Only(Some(id))), ("1", Within::Only(None)), ("0", Within::All)] {
        p.key(Key::Text("g".into())).key(Key::Text("s".into()));
        p.frames(2);
        p.key(Key::Text(n.into()));
        p.frames(2);
        assert_eq!(p.rt.state.within, to);
        assert!(p.rt.state.menu.is_none());
    }
    // With the mouse nobody needs the numbers, and they look like counts.
    let numbers = |p: &Page| p.rt.elements().iter().any(|e| e.text.as_deref() == Some("0") && e.visible[2] > 0.0);
    p.click("space");
    p.frames(2);
    assert!(p.rt.state.menu.is_some());
    assert!(!numbers(&p));
    p.key(Key::Escape);
    p.frames(2);
    // One that isn't there does nothing.
    p.key(Key::Text("g".into())).key(Key::Text("s".into()));
    p.frames(2);
    assert!(numbers(&p));
    p.key(Key::Text("7".into()));
    p.frames(2);
    assert!(p.rt.state.menu.is_some() && p.rt.state.within == Within::All);
}

#[test]
fn one_space_shows_only_its_own() {
    let (mut p, id) = open();
    assert_eq!(listed(&p), ALL);
    enter(&mut p, "in2");
    assert_eq!(p.rt.state.within, Within::Only(Some(id)));
    assert_eq!(listed(&p), ["Design brief", "Weekly review", "Library books"]);
    let s = &p.rt.state;
    assert_eq!(s.tags.iter().map(|t| t.0.as_str()).collect::<Vec<_>>(), ["brief", "planning"]);
    assert_eq!(s.tree(true).iter().map(|f| s.folder_name(Some(f.0))).collect::<Vec<_>>(), ["Harbour Tower", "Canal Houses"]);
    assert_eq!(s.in_inbox, 1);
    enter(&mut p, "in1");
    assert_eq!(listed(&p), ["Talk at the school", "Stockholm, three days", "Coffee machine settings"]);
    assert_eq!(p.rt.state.open.as_ref().unwrap().title, "Talk at the school", "the open one was in the other");
    enter(&mut p, "in0");
    assert_eq!(listed(&p), ALL);
    assert_eq!(p.rt.state.open.as_ref().unwrap().title, "Talk at the school");
}

#[test]
fn each_is_as_you_left_it() {
    let (mut p, _) = open();
    enter(&mut p, "in2");
    let f = folder(&p, "Harbour Tower");
    p.click(&format!("folder{f:x}"));
    enter(&mut p, "in1");
    assert_eq!(p.rt.state.scope, Scope::All);
    enter(&mut p, "in2");
    assert_eq!(p.rt.state.scope, Scope::Folder(f));
}

#[test]
fn new_things_go_where_you_are() {
    let (mut p, id) = open();
    p.ctrl('n').typed("At home");
    assert_eq!(space_of(&p, "At home"), None, "Everything makes them in Personal");
    enter(&mut p, "in2");
    p.ctrl('n').typed("At work");
    assert_eq!(space_of(&p, "At work"), Some(id));
    let f = p.rt.state.add_folder("Plans", None);
    assert_eq!(p.rt.state.folder(f).unwrap().space, Some(id));
    // From Everything into a folder of Studio.
    enter(&mut p, "in0");
    p.click(&format!("folder{:x}", folder(&p, "Canal Houses")));
    p.ctrl('n').typed("Kitchens");
    assert_eq!(space_of(&p, "Kitchens"), Some(id));
}

#[test]
fn a_note_moves_to_another_space_and_back() {
    let (mut p, id) = open();
    p.click(&format!("n{:x}", note(&p, "Talk at the school")));
    settled(&mut p);
    p.click("crumb");
    p.typed("canal");
    p.key(Key::Enter);
    settled(&mut p);
    assert_eq!(toast(&p), "Moved to Canal Houses in Studio");
    assert_eq!(space_of(&p, "Talk at the school"), Some(id));
    assert!(has(&p, "crumb-space"));
    p.click("undo");
    assert_eq!(space_of(&p, "Talk at the school"), None);
    assert_eq!(p.rt.state.note(note(&p, "Talk at the school")).unwrap().folder, Some(folder(&p, "Writing")));
    // The name of a space finds its Inbox and folders.
    p.click("crumb");
    p.typed("studio inbox");
    p.key(Key::Enter);
    assert_eq!(toast(&p), "Moved to Inbox in Studio");
}

#[test]
fn the_menu_has_this_space_first() {
    let (p, id) = open();
    let s = &p.rt.state;
    let names = |first| s.places("", first).iter().map(|x| format!("{} {}", s.space_name(x.space), s.folder_name(x.folder))).collect::<Vec<_>>();
    assert_eq!(names(Some(id))[..4], ["Studio Inbox", "Studio Harbour Tower", "Studio Canal Houses", "Personal Inbox"]);
    assert_eq!(names(None)[..2], ["Personal Inbox", "Personal Home"]);
}

#[test]
fn a_folder_takes_everything_in_it() {
    let (mut p, id) = open();
    let home = folder(&p, "Home");
    let mut tx = Tx::default();
    p.rt.state.carry_folder(home, Some(id), &mut tx);
    p.rt.invalidate();
    settled(&mut p);
    assert_eq!(toast(&p), "Home moved to Studio");
    assert_eq!(p.rt.state.folder(folder(&p, "Travel")).unwrap().space, Some(id));
    assert_eq!(p.rt.state.folder(folder(&p, "Travel")).unwrap().parent, Some(home));
    assert_eq!(space_of(&p, "Stockholm, three days"), Some(id));
    p.click("undo");
    assert_eq!(p.rt.state.folder(folder(&p, "Travel")).unwrap().space, None);
    assert_eq!(p.rt.state.folder(folder(&p, "Travel")).unwrap().parent, Some(home));
    assert_eq!(space_of(&p, "Stockholm, three days"), None);
    // From its menu, with only one other space to go to.
    let [x, y] = p.rt.find(&format!("folder{home:x}")).map(|p| [p.0, p.1]).unwrap();
    p.rt.state.menu = Some(sandstone::popup::Menu::Folder { id: home, at: At::Point([x, y]) });
    p.rt.invalidate();
    p.frames(2);
    p.click("m-space");
    assert_eq!(toast(&p), "Home moved to Studio");
}

#[test]
fn things_are_dragged_between_spaces() {
    let (mut p, id) = open();
    let at = |p: &Page, k: &str| p.rt.find(k).unwrap();
    // Writing below Harbour Tower.
    let writing = format!("folder{:x}", folder(&p, "Writing"));
    let (a, b) = (at(&p, &writing), at(&p, &format!("folder{:x}", folder(&p, "Harbour Tower"))));
    drag(&mut p, a, (a.0, b.1 + 14.0));
    let s = &p.rt.state;
    assert_eq!(s.tree_in(Some(id), false).iter().map(|f| s.folder_name(Some(f.0))).collect::<Vec<_>>(), ["Harbour Tower", "Writing", "Canal Houses"]);
    assert_eq!(space_of(&p, "Talk at the school"), Some(id));
    // And onto the name of the other.
    let (a, b) = (at(&p, &writing), at(&p, "shelf"));
    drag(&mut p, a, b);
    assert_eq!(toast(&p), "Writing moved to Personal");
    assert_eq!(space_of(&p, "Talk at the school"), None);
    // A note on the name goes to the Inbox there.
    let (a, b) = (at(&p, &format!("n{:x}", note(&p, "Coffee machine settings"))), at(&p, &format!("shelf{id:x}")));
    drag(&mut p, a, b);
    assert_eq!(toast(&p), "Moved to Inbox in Studio");
    assert_eq!(space_of(&p, "Coffee machine settings"), Some(id));
    assert!(p.rt.state.drop_space.is_none() && p.rt.state.gap.is_none());
}

#[test]
fn searching_starts_in_the_space() {
    let (mut p, id) = open();
    enter(&mut p, "in2");
    p.ctrl('k').typed("the");
    settled(&mut p);
    let f = p.rt.state.find.as_ref().unwrap();
    let (near, others) = (f.total, f.others);
    assert!(near > 0 && others > 0, "{near} {others}");
    assert!(f.hits.iter().all(|h| p.rt.state.note(h.id).unwrap().space == Some(id)));
    // "Search all spaces" is the last but one.
    p.key(Key::Up).key(Key::Up).key(Key::Enter);
    settled(&mut p);
    let f = p.rt.state.find.as_ref().expect("it stays open");
    assert_eq!((f.total, f.others), (near + others, 0));
    // Opening one from the other space goes there.
    let i = f.hits.iter().position(|h| p.rt.state.note(h.id).unwrap().space.is_none()).unwrap();
    let title = f.hits[i].title.clone();
    let row = p.rt.elements().into_iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("found")))
        .find(|e| e.label.as_deref() == Some(title.as_str())).unwrap().key.unwrap();
    p.rt.state.find.as_mut().unwrap().pick = row[5..].parse().unwrap();
    p.key(Key::Enter);
    settled(&mut p);
    assert_eq!(p.rt.state.within, Within::Only(None));
    assert_eq!(p.rt.state.open.as_ref().unwrap().title, title);
}

#[test]
fn switched_from_the_keyboard() {
    let (mut p, id) = open();
    p.ctrl('k').typed("switch studio");
    settled(&mut p);
    p.key(Key::Enter);
    assert_eq!(p.rt.state.within, Within::Only(Some(id)));
    p.ctrl('k').typed("switch every");
    settled(&mut p);
    p.key(Key::Enter);
    assert_eq!(p.rt.state.within, Within::All);
}

#[test]
fn renamed_and_removed() {
    let (mut p, id) = open();
    enter(&mut p, "in2");
    p.click("space");
    p.click("m-rename");
    p.ctrl('a').typed("Office").key(Key::Enter);
    p.frames(2);
    assert_eq!(p.rt.state.within_name(), "Office");
    p.click("space");
    p.click("m-remove");
    p.click("move0");
    assert_eq!(toast(&p), "Office removed. Its notes are in Personal now");
    assert_eq!((p.rt.state.within, p.rt.state.spaces.len()), (Within::All, 0));
    assert!(p.rt.state.notes.iter().all(|h| h.space.is_none()) && p.rt.state.folders.iter().all(|f| f.space.is_none()));
    p.click("undo");
    settled(&mut p);
    assert_eq!(p.rt.state.within, Within::Only(Some(id)));
    assert_eq!(listed(&p), ["Design brief", "Weekly review", "Library books"]);
}

/// The same, to compare it with later.
fn names(p: &Page) -> Vec<String> {
    listed(p).iter().map(|n| (*n).to_owned()).collect()
}

#[test]
fn removed_with_everything_in_it() {
    let (mut p, id) = open();
    enter(&mut p, "in2");
    let inside = names(&p);
    let state = |p: &Page| {
        let s = &p.rt.state;
        let mut all: Vec<_> = s.notes.iter().map(|h| (h.id, h.space, h.folder, h.trashed.is_some())).collect();
        all.sort_unstable();
        (all, s.folders.clone(), s.within, s.scope)
    };
    let before = state(&p);
    // Nothing goes before it was said what happens to the notes.
    p.click("space");
    p.click("m-remove");
    assert_eq!(state(&p), before);
    p.click("m-wipe");
    settled(&mut p);
    assert_eq!(toast(&p), "Studio deleted. 3 notes are in Trash");
    let s = &p.rt.state;
    assert!(s.spaces.is_empty() && s.folders.iter().all(|f| f.space.is_none()) && s.folders.len() < before.1.len());
    assert!(!names(&p).iter().any(|n| inside.contains(n)), "not one of them is among the others");
    p.rt.state.go(Scope::Trash);
    assert_eq!(names(&p).len(), inside.len());
    // Undo brings all of it back, also on the disk.
    p.click("undo");
    settled(&mut p);
    assert_eq!(state(&p), before);
    assert_eq!((p.rt.state.within, names(&p)), (Within::Only(Some(id)), inside));
}

#[test]
fn removed_into_another_space() {
    let (mut p, id) = open();
    let other = p.rt.state.add_space("Family");
    enter(&mut p, "in2");
    let inside = names(&p);
    p.click("space");
    p.click("m-remove");
    // Personal is first, then the others, and never the one that goes.
    assert!(p.rt.elements().iter().all(|e| e.key.as_deref() != Some("move2")));
    p.click("move1");
    settled(&mut p);
    assert_eq!(toast(&p), "Studio removed. Its notes are in Family now");
    assert_eq!((p.rt.state.within, names(&p)), (Within::Only(Some(other)), inside.clone()));
    p.click("undo");
    settled(&mut p);
    assert_eq!((p.rt.state.within, names(&p)), (Within::Only(Some(id)), inside));
    // One that nothing is in goes without a question.
    p.rt.state.enter(Within::Only(Some(other)));
    p.frames(2);
    p.click("space");
    p.click("m-remove");
    assert_eq!((toast(&p), p.rt.state.spaces.len()), ("Family removed", 1));
}

#[test]
fn a_space_gets_an_icon() {
    let dir = std::env::temp_dir().join(format!("sandstone-badge-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (mut p, id) = open();
    enter(&mut p, "in2");
    p.click("space");
    p.click("m-badge");
    p.click("dot3");
    let look = |p: &Page| p.rt.state.spaces.iter().find(|x| x.id == id).unwrap().look.clone();
    assert_eq!(look(&p), sandstone::library::COLORS[2].1);
    // A picture. One that can't be read changes nothing.
    let (good, bad) = (dir.join("logo.svg"), dir.join("bad.png"));
    std::fs::write(&good, r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 8 8"><circle cx="4" cy="4" r="4" fill="#c2410c"/></svg>"##).unwrap();
    std::fs::write(&bad, "no picture").unwrap();
    p.rt.update(|s, tx| s.badge_of(id, &good, tx));
    let pictured = look(&p);
    assert!(pictured.starts_with("png:"));
    p.rt.update(|s, tx| s.badge_of(id, &bad, tx));
    assert_eq!((toast(&p), look(&p)), ("That picture could not be read", pictured.clone()));
    // It is on the disk, and a new name leaves it.
    p.rt.state.rename_space(id, "Office");
    settled(&mut p);
    let kept = p.rt.state.saver.hand().with(|db| db.spaces()).unwrap();
    assert_eq!((kept[0].name.as_str(), &kept[0].look), ("Office", &pictured));
    // The letter again.
    p.click("space");
    p.click("m-badge");
    p.click("dot0");
    assert_eq!(look(&p), "");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A folder with one in it goes into a folder of another space, and not beside it. Undo puts all of it back.
#[test]
fn a_folder_goes_into_one_of_another_space() {
    let (mut p, id) = open();
    let s = &mut p.rt.state;
    let outer = s.add_folder_to("Outer", None, None);
    let inner = s.add_folder_to("Inner", Some(outer), None);
    let there = s.add_folder_to("There", None, Some(id));
    let n = s.notes.iter().find(|h| h.space.is_none() && h.trashed.is_none()).unwrap().id;
    let mut tx = Tx::default();
    s.move_note_to(n, None, Some(inner), &mut tx);
    let at = |p: &Page| [outer, inner].map(|f| p.rt.state.folder(f).map(|f| (f.space, f.parent)).unwrap());
    let was = at(&p);
    p.rt.update(move |s, tx| s.move_folder_to(outer, Some(id), Some(there), None, tx));
    assert_eq!(at(&p), [(Some(id), Some(there)), (Some(id), Some(outer))]);
    assert_eq!(p.rt.state.note(n).map(|h| (h.space, h.folder)), Some((Some(id), Some(inner))));
    p.rt.update(|s, tx| s.undo_toast(tx));
    assert_eq!(at(&p), was);
    assert_eq!(p.rt.state.note(n).map(|h| (h.space, h.folder)), Some((None, Some(inner))));
}

#[test]
fn trash_and_tags_stay_in_their_space() {
    let (mut p, _) = open();
    let mut tx = Tx::default();
    let (a, b) = (note(&p, "Design brief"), note(&p, "Coffee machine settings"));
    p.rt.state.trash(a, &mut tx);
    p.rt.state.trash(b, &mut tx);
    p.rt.state.add_tag(note(&p, "Library books"), "trip");
    enter(&mut p, "in2");
    p.rt.state.go(Scope::Trash);
    p.rt.state.delete_for_good(None, &mut tx);
    p.rt.state.forget_going();
    assert!(p.rt.state.note(a).is_none() && p.rt.state.note(b).is_some(), "only the Trash that is shown");
    p.rt.state.retag("trip", Some("books"), &mut tx);
    let tags = |n: &str| p.rt.state.note(note(&p, n)).unwrap().tags.clone();
    assert_eq!((tags("Library books"), tags("Stockholm, three days")), (vec!["books".into()], vec!["trip".into()]));
}

#[test]
fn they_are_there_the_next_time() {
    let dir = std::env::temp_dir().join(format!("sandstone-spaces-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let at = dir.join("notes.db");
    let mut p = Page::new(App::new(Box::new(Sqlite::open(&at).unwrap())));
    let id = p.rt.state.add_space("Studio");
    p.rt.state.enter(Within::Only(Some(id)));
    p.rt.state.add_folder("Plans", None);
    p.ctrl('n').typed("Kitchens");
    p.rt.state.save_now();
    settled(&mut p);
    drop(p);
    let s = App::new(Box::new(Sqlite::open(&at).unwrap()));
    assert_eq!((s.within, s.within_name()), (Within::Only(Some(id)), "Studio"));
    assert_eq!((s.folders[0].space, s.notes[0].space, s.open.as_ref().unwrap().title.as_str()), (Some(id), Some(id), "Kitchens"));
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_note_left_behind_joins_its_folder_the_next_time() {
    let dir = std::env::temp_dir().join(format!("sandstone-behind-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let at = dir.join("notes.db");
    let open = || App::new(Box::new(Sqlite::open(&at).unwrap()));
    let mut p = Page::new(open());
    let space = p.rt.state.add_space("Work");
    let folder = p.rt.state.add_folder_to("Board", None, Some(space));
    settled(&mut p);
    drop(p);
    let db = rusqlite::Connection::open(&at).unwrap();
    db.execute("INSERT INTO notes (id, title, preview, created, edited, folder) VALUES (55, 'Card', '', 1, 1, ?1)", [folder as i64]).unwrap();
    drop(db);
    let s = open();
    let h = s.note(55).unwrap();
    assert_eq!((h.space, h.folder), (Some(space), Some(folder)));
    drop(s);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn importing_is_in_the_menu_at_the_top() {
    let mut p = Page::new(sandstone::sample::app());
    p.frames(3);
    p.click("space");
    p.click("m-import");
    p.frames(2);
    assert!(p.rt.state.menu.is_none() && matches!(p.rt.state.over, Some(sandstone::over::Over::Bring(_))));
}

fn scene(name: &str) -> Page {
    let mut p = Page::new(sample::app());
    let f = sample::SCENES.iter().find(|x| x.0 == name).unwrap().1;
    p.rt.update(move |s, _| f(s));
    p.frames(5);
    p
}

#[test]
fn a_security_code_has_a_window_of_its_own() {
    let mut p = scene("light-space-letters");
    let there = |p: &Page, key: &str| p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting);
    assert!(!there(&p, "safe-letters"), "it isn't between the names");
    p.click("person-code");
    p.frames(5);
    let code = p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some("safe-letters")).and_then(|e| e.label).unwrap();
    // Each four stand on their own, in the order of the code.
    let parts: Vec<String> = code.split('-').map(str::to_owned).collect();
    assert!(parts.len() == 6 && parts.iter().all(|x| x.len() == 4), "{code}");
    for x in &parts { assert!(p.rt.elements().iter().any(|e| e.text.as_deref() == Some(x.as_str())), "{x}") }
    p.click("safe-done");
    p.frames(5);
    assert!(there(&p, "person-code") || p.rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("person"))), "back at the people");
}

#[test]
fn notifications_stand_under_each_other() {
    let mut p = scene("light-news");
    p.wait(0.5);
    let all = p.rt.elements();
    let rows: Vec<_> = all.iter().filter(|e| e.key.as_deref().is_some_and(|k| k.starts_with("news") && k[4..].parse::<usize>().is_ok() || k.starts_with("changed"))).collect();
    assert!(rows.len() >= 6);
    for w in rows.windows(2) { assert!(w[1].rect[1] >= w[0].rect[1] + w[0].rect[3] - 0.5 && w[0].rect[0] == w[1].rect[0], "one under the other") }
    // The times end at the same place.
    let time = |r: &[f32; 4]| all.iter().filter(|e| e.text.is_some() && e.rect[1] >= r[1] && e.rect[1] + e.rect[3] <= r[1] + r[3] + 0.5 && e.rect[0] > r[0] + r[2] * 0.7 && e.rect[0] + e.rect[2] <= r[0] + r[2] && e.path.contains("news-all")).map(|e| e.rect[0] + e.rect[2]).fold(0.0, f32::max);
    let ends: Vec<f32> = rows.iter().map(|r| time(&r.rect)).collect();
    assert!(ends.iter().all(|x| (x - ends[0]).abs() < 1.5), "{ends:?}");
    let says = |w: &str| all.iter().any(|e| e.text.as_deref() == Some(w));
    assert!(says("New") && says("Earlier") && says("Notifications"));
}

#[test]
fn a_new_space_says_what_to_begin_with() {
    let (mut p, _) = open();
    // The board is drawn beside the window, in time that isn't played here.
    p.calm = true;
    p.rt.update(|s, _| { let id = s.add_space("Family"); s.enter(Within::Only(Some(id))); });
    settled(&mut p);
    let there = |p: &Page, k: &str| p.rt.elements().iter().any(|e| e.key.as_deref() == Some(k) && !e.exiting);
    let says = |p: &Page, w: &str| p.rt.elements().iter().any(|e| !e.exiting && e.text.as_deref().is_some_and(|t| t.starts_with(w)));
    for k in ["begin-note", "begin-project", "begin-import"] { assert!(there(&p, k), "{k}") }
    // Its board says how a card is made, and nothing moves when the first one is.
    p.click("side-kanban");
    p.wait(1.2);
    assert!(says(&p, "Press New and type a name."));
    p.click("new0");
    p.wait(0.5);
    p.typed("Buy paint").key(Key::Enter).key(Key::Escape);
    p.wait(1.2);
    assert!(!says(&p, "Press New and type a name."));
    // With a note in it there is one to choose, and no list of beginnings.
    p.click("side-all");
    settled(&mut p);
    assert!(!there(&p, "begin-note"));
    // A project from there is in that space.
    p.rt.update(|s, _| { let id = s.add_space("Club"); s.enter(Within::Only(Some(id))); });
    settled(&mut p);
    p.click("begin-project");
    p.frames(3);
    p.typed("Summer party");
    p.click("make");
    settled(&mut p);
    let s = &p.rt.state;
    let f = s.folders.iter().find(|f| f.name == "Summer party").unwrap();
    assert!(s.is_project(f.id) && s.within == Within::Only(f.space));
}
