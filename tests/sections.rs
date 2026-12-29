//! Sections: titles in the sidebar with folders under them.

mod common;

use common::*;
use rune::{Key, Mods, Tx};
use sandstone::app::App;
use sandstone::library::Scope;
use sandstone::sample;
use sandstone::sections::Line;
use sandstone::spaces::Within;
use sandstone::store::Sqlite;

const MOVE: Mods = Mods { alt: true, shift: true, ..Mods::NONE };

/// Studio with two folders in it, Home and Writing, as they are without sections.
fn open() -> Page {
    let mut p = Page::new(sample::app());
    p.frames(3);
    p
}

/// The same, with Writing under Private and Home under House, and Empty with nothing.
fn three() -> Page {
    let mut p = open();
    let [private, house, _] = ["Private", "House", "Empty"].map(|n| p.rt.state.add_section(n, None).unwrap());
    let (home, writing) = (id(&p, "Home"), id(&p, "Writing"));
    p.rt.update(|s, tx| s.put_in_section(&[writing], Some(private), tx));
    p.rt.update(|s, tx| s.put_in_section(&[home], Some(house), tx));
    p.rt.state.toast = None;
    p.rt.invalidate();
    p.frames(3);
    assert_eq!(shown(&p), THREE);
    p
}

const THREE: [&str; 8] = ["Studio", "  Harbour Tower", "  Canal Houses", "= Private", "Writing", "= House", "Home", "= Empty"];

/// What the sidebar has, two spaces for each level, and = before a section.
fn shown(p: &Page) -> Vec<String> {
    let s = &p.rt.state;
    s.shown_spaces().into_iter().flat_map(|x| s.lines(x)).map(|l| match l {
        Line::Folder(id, d) => format!("{}{}", "  ".repeat(d), s.folder_name(Some(id))),
        Line::Section(id) => format!("= {}", s.section(id).unwrap().name),
    }).collect()
}

fn id(p: &Page, name: &str) -> u64 {
    let s = &p.rt.state;
    s.folders.iter().chain(&s.sections).find(|f| f.name == name).unwrap().id
}

fn key(p: &Page, name: &str) -> String {
    let id = id(p, name);
    if p.rt.state.section(id).is_some() { format!("section{id:x}") } else { format!("folder{id:x}") }
}

fn at(p: &Page, name: &str) -> (f32, f32) {
    p.rt.find(&key(p, name)).unwrap()
}

fn drag(p: &mut Page, name: &str, to: &str, dy: f32) {
    let (a, b) = (at(p, name), at(p, to));
    let b = (a.0, b.1 + dy);
    p.rt.pointer_down(a.0, a.1);
    for i in 1..=8 {
        let k = i as f32 / 8.0;
        p.rt.pointer_move(a.0, a.1 + (b.1 - a.1) * k);
        p.frames(1);
    }
    p.frames(2);
    p.rt.pointer_up(b.0, b.1);
    p.frames(3);
}

fn secondary(p: &mut Page, name: &str) {
    let (x, y) = at(p, name);
    p.rt.secondary_down(x, y);
    p.rt.secondary_up(x, y);
    p.frames(3);
}

fn toast(p: &Page) -> &str {
    p.rt.state.toast.as_ref().map_or("", |t| t.words.as_str())
}

fn focus(p: &mut Page, name: &str) {
    let key = key(p, name);
    p.rt.update(|_, tx| tx.focus(key.clone(), true));
    p.frames(2);
    assert!(p.rt.elements().into_iter().any(|e| e.focused && e.key.as_deref() == Some(key.as_str())), "{name} has the keyboard");
}

#[test]
fn a_section_is_made_and_filled() {
    let mut p = open();
    p.click("add-folder");
    p.typed("Cli");
    p.click("section-instead");
    p.typed("ents").key(Key::Enter);
    p.frames(3);
    assert_eq!(shown(&p).last().unwrap(), "= Clients", "the name typed so far is kept");
    // A folder made with its plus is in it, and one made at the top is not.
    let s = id(&p, "Clients");
    p.click(&format!("add-to{s:x}"));
    p.typed("Nora").key(Key::Enter);
    p.frames(3);
    p.click("add-folder");
    p.typed("Loose").key(Key::Enter);
    p.frames(3);
    assert_eq!(shown(&p)[3..], ["Home", "Writing", "Loose", "= Clients", "Nora"]);
    // From the keyboard too, by its name.
    p.ctrl('k').typed("new section").key(Key::Enter);
    p.frames(3);
    p.typed("Second").key(Key::Enter);
    p.frames(3);
    assert_eq!(shown(&p).last().unwrap(), "= Second");
}

#[test]
fn a_folder_goes_to_a_section_from_its_menu() {
    let mut p = open();
    secondary(&mut p, "Home");
    p.click("m-section");
    p.click("m-new-section");
    p.frames(3);
    p.typed("House").key(Key::Enter);
    p.frames(3);
    assert_eq!(shown(&p)[3..], ["Writing", "= House", "Home"]);
    secondary(&mut p, "Harbour Tower");
    p.click("m-section");
    p.click("sec1");
    assert_eq!(shown(&p), ["Studio", "  Canal Houses", "Writing", "= House", "Home", "Harbour Tower"], "out of the folder it was in");
    p.click("undo");
    p.frames(2);
    assert_eq!(shown(&p), ["Studio", "  Harbour Tower", "  Canal Houses", "Writing", "= House", "Home"]);
    secondary(&mut p, "Home");
    p.click("m-section");
    p.click("sec0");
    assert_eq!(toast(&p), "Home is in no section now");
    assert_eq!(shown(&p)[3..], ["Writing", "Home", "= House"]);
}

#[test]
fn several_folders_go_to_a_section_together() {
    let mut p = three();
    for name in ["Studio", "Writing"] {
        let (x, y) = at(&p, name);
        p.rt.physical_input(rune::PhysicalInput::Modifiers(Mods { cmd: true, ..Mods::NONE }));
        p.rt.pointer_down(x, y);
        p.rt.pointer_up(x, y);
        p.rt.physical_input(rune::PhysicalInput::Modifiers(Mods::NONE));
        p.frames(2);
    }
    secondary(&mut p, "Writing");
    p.click("m-section");
    p.click("sec3");
    assert_eq!(shown(&p), ["= Private", "= House", "Home", "= Empty", "Studio", "  Harbour Tower", "  Canal Houses", "Writing"]);
    assert_eq!(toast(&p), "2 folders moved to Empty");
    p.click("undo");
    p.frames(2);
    assert_eq!(shown(&p), THREE);
}

#[test]
fn folders_are_dragged_between_sections() {
    let mut p = three();
    // Onto the title: first in it. It works for one with nothing in it.
    drag(&mut p, "Writing", "Empty", 4.0);
    assert_eq!(shown(&p)[3..], ["= Private", "= House", "Home", "= Empty", "Writing"]);
    assert_eq!(toast(&p), "Writing moved to Empty");
    p.click("undo");
    p.frames(2);
    assert_eq!(shown(&p), THREE);
    // Between two of another section, and out of all of them, above the first title.
    drag(&mut p, "Home", "Writing", 13.0);
    assert_eq!(shown(&p)[3..], ["= Private", "Writing", "Home", "= House", "= Empty"]);
    drag(&mut p, "Home", "Studio", -13.0);
    assert_eq!(shown(&p)[..2], ["Home", "Studio"]);
    // Into a folder of another section.
    drag(&mut p, "Home", "Writing", 0.0);
    assert_eq!(p.rt.state.folder(id(&p, "Home")).unwrap().parent, Some(id(&p, "Writing")));
}

#[test]
fn a_section_moves_with_its_folders() {
    let mut p = three();
    drag(&mut p, "House", "Private", -10.0);
    let moved = ["Studio", "  Harbour Tower", "  Canal Houses", "= House", "Home", "= Private", "Writing", "= Empty"];
    assert_eq!(shown(&p), moved);
    // To the very top, over what was in none: that is under it then.
    focus(&mut p, "House");
    p.press(Key::Down, MOVE).frames(2);
    assert_eq!(shown(&p), THREE);
    p.press(Key::Down, MOVE).press(Key::Down, MOVE).frames(2);
    assert_eq!(shown(&p)[3..], ["= Private", "Writing", "= Empty", "= House", "Home"]);
    secondary(&mut p, "House");
    p.click("m-up");
    assert_eq!(shown(&p), THREE);
    // Many times to the same place, until there is no room between two numbers.
    let (a, b) = (id(&p, "House"), id(&p, "Empty"));
    for _ in 0..60 {
        p.rt.state.shift_section(a, true);
        p.rt.state.shift_section(b, true);
    }
    assert_eq!(shown(&p), THREE);
}

#[test]
fn a_folder_goes_up_and_down_through_sections() {
    let mut p = three();
    focus(&mut p, "Writing");
    p.press(Key::Up, MOVE).frames(2);
    assert_eq!(shown(&p)[2..5], ["  Canal Houses", "Writing", "= Private"]);
    p.press(Key::Down, MOVE).press(Key::Down, MOVE).frames(2);
    assert_eq!(shown(&p)[3..7], ["= Private", "= House", "Writing", "Home"]);
    // There is no folder over it to go into.
    p.press(Key::Right, MOVE).frames(2);
    assert_eq!(p.rt.state.folder(id(&p, "Writing")).unwrap().parent, None);
}

#[test]
fn a_section_closes_and_opens() {
    let mut p = three();
    p.click(&key(&p, "Private"));
    assert_eq!(shown(&p)[3..], ["= Private", "= House", "Home", "= Empty"]);
    // Something dropped on a closed one goes in, last.
    drag(&mut p, "Home", "Private", 4.0);
    assert_eq!(shown(&p)[3..], ["= Private", "= House", "= Empty"]);
    let (writing, private) = (id(&p, "Writing"), id(&p, "Private"));
    assert_eq!(p.rt.state.in_section(None, Some(private)), [writing, id(&p, "Home")]);
    // Going to a folder in it opens it.
    p.rt.update(|s, _| s.go(Scope::Folder(writing)));
    p.frames(2);
    assert_eq!(shown(&p)[3..6], ["= Private", "Writing", "Home"]);
    focus(&mut p, "Private");
    p.key(Key::Left).frames(2);
    assert!(!shown(&p).contains(&"Writing".to_owned()));
    p.key(Key::Right).frames(2);
    assert!(shown(&p).contains(&"Writing".to_owned()));
}

#[test]
fn removing_a_section_keeps_its_folders() {
    let mut p = three();
    secondary(&mut p, "House");
    p.click("m-remove");
    assert_eq!(toast(&p), "House removed. Its folders are still here");
    assert_eq!(shown(&p)[3..], ["= Private", "Writing", "Home", "= Empty"]);
    p.click("undo");
    p.frames(2);
    assert_eq!(shown(&p), THREE);
    secondary(&mut p, "House");
    p.click("m-rename");
    p.ctrl('a').typed("Our house").key(Key::Enter);
    p.frames(2);
    assert_eq!(shown(&p)[5], "= Our house");
    // A folder that goes leaves what was in it in the same section.
    let (home, travel) = (id(&p, "Home"), id(&p, "Travel"));
    p.rt.update(|s, tx| s.remove_folder(home, tx));
    p.frames(2);
    assert_eq!(shown(&p)[5..], ["= Our house", "Travel", "Recipes", "= Empty"]);
    assert_eq!(p.rt.state.section_of(travel), Some(id(&p, "Our house")));
}

#[test]
fn only_sections_need_no_other_title() {
    let mut p = three();
    let (studio, private) = (id(&p, "Studio"), id(&p, "Private"));
    p.rt.update(|s, tx| s.put_in_section(&[studio], Some(private), tx));
    p.frames(3);
    assert!(p.rt.find("add-folder").is_none(), "nothing is over them");
    // Dragging counts from the right place, also without that title.
    drag(&mut p, "Home", "Writing", -13.0);
    assert_eq!(shown(&p)[..3], ["= Private", "Home", "Writing"]);
    drag(&mut p, "Home", "Private", -14.0);
    assert_eq!(shown(&p)[..2], ["Home", "= Private"]);
    assert!(p.rt.find("add-folder").is_some());
}

#[test]
fn each_space_has_its_own() {
    let mut p = three();
    let x = p.rt.state.add_space("Company");
    let money = p.rt.state.add_section("Money", Some(x)).unwrap();
    let [loose, tax, deep] = ["Loose", "Tax", "Deep"].map(|n| p.rt.state.add_folder_to(n, None, Some(x)));
    p.rt.update(|s, tx| s.put_in_section(&[tax], Some(money), tx));
    p.rt.update(|s, tx| s.move_folder(deep, Some(tax), None, tx));
    // One inside another, with a place that sorts before it.
    p.rt.state.change_folder(deep, |f| f.pos = -5.0);
    p.rt.state.sort_for_test();
    p.rt.state.enter(Within::Only(Some(x)));
    p.frames(3);
    let own = ["Loose", "= Money", "Tax", "  Deep"];
    assert_eq!(shown(&p), own);
    p.rt.state.enter(Within::Only(None));
    p.frames(3);
    assert_eq!(shown(&p), THREE);
    // A folder that is taken there is in no section.
    let writing = id(&p, "Writing");
    p.rt.update(|s, tx| s.carry_folder(writing, Some(x), tx));
    assert_eq!(p.rt.state.lines(Some(x))[..2], [Line::Folder(loose, 0), Line::Folder(writing, 0)]);
    p.click("undo");
    p.frames(2);
    assert_eq!(shown(&p), THREE);
    // Without the space all of it is in Personal, each folder in the section it was in.
    p.rt.update(|s, tx| s.remove_space(x, None, tx));
    p.frames(3);
    assert_eq!(shown(&p), ["Studio", "  Harbour Tower", "  Canal Houses", "Loose", "= Private", "Writing", "= House", "Home", "= Empty", "= Money", "Tax", "  Deep"]);
    p.click("undo");
    p.frames(3);
    p.rt.state.enter(Within::Only(None));
    assert_eq!(shown(&p), THREE);
    p.rt.state.enter(Within::Only(Some(x)));
    assert_eq!(shown(&p), own);
}

#[test]
fn they_are_there_the_next_time() {
    let dir = std::env::temp_dir().join(format!("sandstone-sections-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let db = dir.join("notes.db");
    drop(Sqlite::open(&db).unwrap());
    let mut p = Page::new(App::at(&db));
    let mut tx = Tx::default();
    let (a, b) = (p.rt.state.add_folder("A", None), p.rt.state.add_folder("B", None));
    let [work, home] = ["Work", "Home"].map(|n| p.rt.state.add_section(n, None).unwrap());
    p.rt.state.put_in_section(&[a], Some(home), &mut tx);
    p.rt.state.put_in_section(&[b], Some(work), &mut tx);
    p.rt.state.close_section(home);
    let was = shown(&p);
    assert_eq!(was, ["= Work", "B", "= Home"]);
    p.rt.state.close();
    drop(p);
    let mut p = Page::new(App::at(&db));
    p.frames(3);
    assert_eq!(shown(&p), was);
    drop(p);
    let _ = std::fs::remove_dir_all(&dir);
}
