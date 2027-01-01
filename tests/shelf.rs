//! Folders moved in the sidebar.

mod common;

use common::*;
use rune::{Key, Mods};
use sandstone::app::App;
use sandstone::library::Scope;
use sandstone::sample;
use sandstone::store::Sqlite;

const MOVE: Mods = Mods { alt: true, shift: true, ..Mods::NONE };

fn open() -> Page {
    let mut p = Page::new(sample::app());
    p.frames(3);
    p
}

/// The folders you see, two spaces for each level.
fn shown(p: &Page) -> Vec<String> {
    let s = &p.rt.state;
    s.tree(false).into_iter().map(|(id, d)| format!("{}{}", "  ".repeat(d), s.folder_name(Some(id)))).collect()
}

const START: [&str; 5] = ["Studio", "  Harbour Tower", "  Canal Houses", "Home", "Writing"];

fn id(p: &Page, name: &str) -> u64 {
    p.rt.state.folders.iter().find(|f| f.name == name).unwrap().id
}

fn at(p: &Page, name: &str) -> (f32, f32) {
    p.rt.find(&format!("folder{:x}", id(p, name))).unwrap()
}

/// Picks up `name` and holds it `dy` from the middle of `to`, `dx` to the right.
fn hold(p: &mut Page, name: &str, to: &str, dx: f32, dy: f32) -> (f32, f32) {
    let (a, b) = (at(p, name), at(p, to));
    let b = (a.0 + dx, b.1 + dy);
    p.rt.pointer_down(a.0, a.1);
    for i in 1..=8 {
        let k = i as f32 / 8.0;
        p.rt.pointer_move(a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k);
        p.frames(1);
    }
    p.frames(2);
    b
}

fn drag(p: &mut Page, name: &str, to: &str, dx: f32, dy: f32) {
    let b = hold(p, name, to, dx, dy);
    p.rt.pointer_up(b.0, b.1);
    p.frames(3);
}

fn focused(p: &Page) -> Option<String> {
    p.rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key)
}

fn toast(p: &Page) -> &str {
    p.rt.state.toast.as_ref().map_or("", |t| t.words.as_str())
}

#[test]
fn a_folder_goes_into_another() {
    let mut p = open();
    let to = hold(&mut p, "Writing", "Home", 0.0, 0.0);
    assert_eq!(p.rt.state.drop_on, Some(Scope::Folder(id(&p, "Home"))));
    p.rt.pointer_up(to.0, to.1);
    p.frames(3);
    assert_eq!(shown(&p), ["Studio", "  Harbour Tower", "  Canal Houses", "Home", "  Travel", "  Recipes", "  Writing"]);
    assert_eq!(toast(&p), "Writing moved into Home");
    assert_eq!(p.rt.state.scope, Scope::All, "dragging doesn't open it");
    p.click("undo");
    let home = id(&p, "Home");
    p.rt.state.fold(home);
    p.rt.invalidate();
    p.frames(2);
    assert_eq!(shown(&p), START);
}

#[test]
fn a_folder_goes_between_others() {
    let mut p = open();
    drag(&mut p, "Writing", "Studio", 0.0, -13.0);
    assert_eq!(shown(&p), ["Writing", "Studio", "  Harbour Tower", "  Canal Houses", "Home"]);
    assert_eq!(toast(&p), "", "the order alone needs no message");
    drag(&mut p, "Harbour Tower", "Canal Houses", 0.0, 14.0);
    assert_eq!(shown(&p), ["Writing", "Studio", "  Canal Houses", "  Harbour Tower", "Home"]);
    // Down to the end, past the last row.
    drag(&mut p, "Writing", "Home", 0.0, 24.0);
    assert_eq!(shown(&p), ["Studio", "  Canal Houses", "  Harbour Tower", "Home", "Writing"]);
}

#[test]
fn left_and_right_choose_the_level() {
    let mut p = open();
    // Between Canal Houses and Home: in Studio, or beside it.
    drag(&mut p, "Writing", "Canal Houses", 0.0, 14.0);
    assert_eq!(shown(&p), ["Studio", "  Harbour Tower", "  Canal Houses", "Writing", "Home"]);
    drag(&mut p, "Writing", "Canal Houses", 20.0, 14.0);
    assert_eq!(shown(&p), ["Studio", "  Harbour Tower", "  Canal Houses", "  Writing", "Home"]);
    // Out again without going up or down.
    drag(&mut p, "Writing", "Writing", -20.0, 12.0);
    assert_eq!(shown(&p), ["Studio", "  Harbour Tower", "  Canal Houses", "Writing", "Home"]);
    assert_eq!(toast(&p), "Writing moved out of Studio");
}

#[test]
fn never_into_itself() {
    let mut p = open();
    for (to, dy) in [("Harbour Tower", 0.0), ("Harbour Tower", 13.0), ("Studio", 0.0), ("Studio", 13.0), ("Canal Houses", 13.0)] {
        let b = hold(&mut p, "Studio", to, 0.0, dy);
        assert!(p.rt.state.drop_on.is_none() && p.rt.state.gap.is_none(), "{to} {dy}");
        p.rt.pointer_up(b.0, b.1);
        p.frames(3);
        assert_eq!(shown(&p), START);
    }
}

#[test]
fn a_closed_folder_opens_when_held_over() {
    let mut p = open();
    let to = hold(&mut p, "Writing", "Home", 0.0, 0.0);
    assert_eq!(shown(&p).len(), 5);
    p.wait(0.9);
    assert_eq!(shown(&p).len(), 7, "Travel and Recipes show");
    p.key(Key::Escape).frames(2);
    assert!(p.rt.state.hand.is_none() && p.rt.state.gap.is_none());
    p.rt.pointer_up(to.0, to.1);
    p.frames(2);
    assert_eq!(p.rt.state.folder(id(&p, "Writing")).unwrap().parent, None, "Esc puts it back");
}

#[test]
fn the_keyboard_moves_them_too() {
    let mut p = open();
    let key = format!("folder{:x}", id(&p, "Writing"));
    p.click(&key);
    for _ in 0..80 {
        if focused(&p).as_deref() == Some(key.as_str()) { break }
        p.key(Key::Tab);
    }
    assert_eq!(focused(&p).as_deref(), Some(key.as_str()));
    p.press(Key::Up, MOVE).frames(2);
    assert_eq!(shown(&p), ["Studio", "  Harbour Tower", "  Canal Houses", "Writing", "Home"]);
    p.press(Key::Right, MOVE).frames(2);
    assert_eq!(shown(&p), ["Studio", "  Harbour Tower", "  Canal Houses", "  Writing", "Home"]);
    p.press(Key::Up, MOVE).press(Key::Up, MOVE).press(Key::Up, MOVE).frames(2);
    assert_eq!(shown(&p), ["Studio", "  Writing", "  Harbour Tower", "  Canal Houses", "Home"]);
    p.press(Key::Left, MOVE).press(Key::Down, MOVE).press(Key::Down, MOVE).frames(2);
    assert_eq!(shown(&p), START);
}

#[test]
fn places_are_kept() {
    let dir = std::env::temp_dir().join(format!("sandstone-shelf-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let db = dir.join("notes.db");
    drop(Sqlite::open(&db).unwrap());
    let mut p = Page::new(App::at(&db));
    let ids: Vec<u64> = ["A", "B", "C", "D"].iter().map(|n| p.rt.state.add_folder(n, None)).collect();
    // Many moves to the same place use up the room between two numbers.
    let mut tx = rune::Tx::default();
    for i in 0..200 {
        p.rt.state.move_folder(ids[2 + i % 2], None, Some(ids[0]), &mut tx);
    }
    p.rt.state.move_folder(ids[1], Some(ids[0]), None, &mut tx);
    p.rt.invalidate();
    p.frames(2);
    let was = shown(&p);
    assert_eq!(was, ["A", "  B", "D", "C"]);
    // Each of them is on the disk on its own, which takes long on a busy one.
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(120)));
    p.rt.state.close();
    drop(p);
    let mut p = Page::new(App::at(&db));
    p.frames(3);
    assert_eq!(shown(&p), was);
    drop(p);
    let _ = std::fs::remove_dir_all(&dir);
}

const CMD: Mods = Mods { cmd: true, ..Mods::NONE };
const SHIFT: Mods = Mods { shift: true, ..Mods::NONE };

fn press(p: &mut Page, name: &str, mods: Mods) {
    let (x, y) = at(p, name);
    p.rt.physical_input(rune::PhysicalInput::Modifiers(mods));
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    p.rt.physical_input(rune::PhysicalInput::Modifiers(Mods::NONE));
    p.frames(2);
}

fn picked(p: &Page) -> Vec<String> {
    p.rt.state.picks.ids.iter().map(|id| p.rt.state.folder_name(Some(*id)).to_owned()).collect()
}

/// It was just chosen and its first note is still being read when it goes, as on a slow disk.
#[test]
fn a_folder_goes_while_its_note_is_on_the_way() {
    let mut p = open();
    let studio = id(&p, "Studio");
    let first = p.rt.state.notes.iter().find(|h| h.trashed.is_none() && h.folder.is_some_and(|f| p.rt.state.path(f).contains(&studio)) && p.rt.state.open.as_ref().is_none_or(|o| o.id != h.id)).unwrap().id;
    p.rt.update(|s, tx| {
        s.open_note(first);
        s.remove_folders(&[studio], true, tx);
    });
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
    assert!(p.rt.state.open.as_ref().is_none_or(|h| h.trashed.is_none()), "what is in the Trash is not on the page");
}

#[test]
fn a_folder_is_deleted_with_what_is_in_it() {
    let mut p = open();
    let studio = id(&p, "Studio");
    let within = p.rt.state.notes.iter().filter(|h| h.trashed.is_none() && h.folder.is_some_and(|f| p.rt.state.path(f).contains(&studio))).count();
    let before: Vec<_> = p.rt.state.notes.clone();
    press(&mut p, "Studio", Mods::NONE);
    p.click("folder-menu");
    p.click("m-delete");
    assert_eq!(shown(&p), ["Home", "Writing"]);
    assert_eq!(toast(&p), format!("Studio deleted. {within} notes are in Trash"));
    // The next note comes as soon as it is read.
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
    assert!(p.rt.state.open.as_ref().is_none_or(|h| h.trashed.is_none()), "what is in the Trash is not on the page");
    p.click("undo");
    p.frames(2);
    assert_eq!(shown(&p), START);
    let mut now = p.rt.state.notes.clone();
    now.sort_by_key(|h| h.id);
    let mut before = before;
    before.sort_by_key(|h| h.id);
    assert_eq!(now, before);
}

#[test]
fn several_folders_are_chosen_and_deleted_together() {
    let mut p = open();
    press(&mut p, "Harbour Tower", Mods::NONE);
    press(&mut p, "Home", CMD);
    assert_eq!(picked(&p), ["Harbour Tower", "Home"], "the open one is chosen already");
    press(&mut p, "Home", CMD);
    assert_eq!(picked(&p), ["Harbour Tower"]);
    // Shift takes everything between.
    press(&mut p, "Studio", Mods::NONE);
    press(&mut p, "Home", SHIFT);
    assert_eq!(picked(&p), ["Studio", "Harbour Tower", "Canal Houses", "Home"]);
    // Esc lets go of them, and nothing else happens.
    p.key(Key::Escape);
    p.frames(2);
    assert_eq!(picked(&p), [""; 0]);
    press(&mut p, "Home", SHIFT);
    p.click("picks-delete");
    assert_eq!(shown(&p), ["Writing"]);
    assert!(toast(&p).starts_with("2 folders deleted."), "{}", toast(&p));
    p.click("undo");
    p.frames(2);
    assert_eq!(shown(&p), START);
    // Without what is in them.
    press(&mut p, "Studio", Mods::NONE);
    press(&mut p, "Writing", CMD);
    let n = p.rt.state.notes.iter().filter(|h| h.trashed.is_none()).count();
    p.click("picks-keep");
    assert_eq!(shown(&p), ["Harbour Tower", "Canal Houses", "Home"]);
    assert_eq!(p.rt.state.notes.iter().filter(|h| h.trashed.is_none()).count(), n);
    p.click("undo");
    p.frames(2);
    assert_eq!(shown(&p), START);
}

#[test]
fn several_folders_are_moved_together() {
    let mut p = open();
    press(&mut p, "Harbour Tower", Mods::NONE);
    press(&mut p, "Home", CMD);
    drag(&mut p, "Home", "Writing", 0.0, 0.0);
    assert_eq!(shown(&p), ["Studio", "  Canal Houses", "Writing", "  Harbour Tower", "  Home"]);
    p.click("undo");
    p.frames(2);
    assert_eq!(shown(&p), START);
    // Into a folder that is made for them.
    p.key(Key::Escape);
    press(&mut p, "Home", Mods::NONE);
    press(&mut p, "Writing", CMD);
    p.click("picks-new");
    p.frames(3);
    p.typed("Private").key(Key::Enter);
    p.frames(3);
    assert_eq!(shown(&p), ["Studio", "  Harbour Tower", "  Canal Houses", "Private", "  Home", "    Travel", "    Recipes", "  Writing"]);
}

#[test]
fn folders_are_chosen_one_by_one_from_the_menu() {
    let mut p = open();
    press(&mut p, "Home", Mods::NONE);
    p.click("folder-menu");
    p.click("m-several");
    p.frames(2);
    press(&mut p, "Writing", Mods::NONE);
    assert_eq!(picked(&p), ["Home", "Writing"]);
    p.click("picks-done");
    p.frames(2);
    assert_eq!(picked(&p), [""; 0]);
    press(&mut p, "Writing", Mods::NONE);
    assert_eq!(p.rt.state.scope, Scope::Folder(id(&p, "Writing")));
}
