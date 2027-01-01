//! Doing everything without a mouse.

mod common;

use common::*;
use rune::{Key, Mods};
use sandstone::app::App;
use sandstone::doc::{Data, Kind};
use sandstone::keys::Keys;
use sandstone::library::Scope;
use sandstone::sample;
use sandstone::store::{Sqlite, Store};

/// Notes called One to Five, the newest first and open, and nobody writing.
fn five() -> Page {
    let mut s = Sqlite::in_memory().unwrap();
    sample::fill(&mut s, ["Five", "Four", "Three", "Two", "One"].map(|t| vec![Data::new(Kind::Title, t), text("First line."), text("Second line.")]).into());
    let mut p = Page::new(App::new(Box::new(s) as Box<dyn Store>));
    settle(&mut p);
    p
}

fn settle(p: &mut Page) {
    p.frames(2);
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
}

fn titles(p: &Page) -> Vec<String> {
    p.rt.state.notes.iter().filter(|h| h.trashed.is_none()).map(|h| h.title.clone()).collect()
}

fn open(p: &Page) -> &str {
    &p.rt.state.open.as_ref().unwrap().title
}

/// The keys of what has the keyboard and of all it is in.
fn on(p: &Page) -> String {
    p.rt.elements().into_iter().find(|e| e.focused).map(|e| e.path).unwrap_or_default()
}

fn on_screen(p: &Page, key: &str) -> bool {
    p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn said(p: &Page) -> &str {
    p.rt.state.toast.as_ref().map_or("", |t| &t.words)
}

fn press(p: &mut Page, keys: &str) {
    for k in keys.split(' ') {
        let (shift, k) = k.strip_prefix("shift+").map_or((false, k), |k| (true, k));
        let key = match k {
            "esc" => Key::Escape,
            "enter" => Key::Enter,
            "tab" => Key::Tab,
            "delete" => if cfg!(target_os = "macos") { Key::Backspace } else { Key::Delete },
            "backspace" => Key::Backspace,
            "down" => Key::Down,
            "up" => Key::Up,
            k => Key::Text(if shift { k.to_uppercase() } else { k.into() }),
        };
        p.press(key, if shift { SHIFT } else { Mods::NONE });
        p.frames(2);
    }
    settle(p);
}

#[test]
fn one_letter_does_one_thing() {
    let mut p = five();
    let first = open(&p).to_owned();
    press(&mut p, "p");
    assert!(p.rt.state.open.as_ref().unwrap().pinned && said(&p) == "Pinned to the top");
    press(&mut p, "p t");
    assert!(on_screen(&p, "new-tag"), "a tag or a date");
    // The window takes the letters now.
    press(&mut p, "p l a n enter");
    assert_eq!(p.rt.state.open.as_ref().unwrap().tags, ["plan"]);
    press(&mut p, "m");
    assert!(on_screen(&p, "move-to"));
    press(&mut p, "esc v");
    assert!(said(&p).starts_with("No older versions yet"), "{}", said(&p));
    press(&mut p, "r");
    assert!(p.rt.state.web.is_some(), "as a web page");
    press(&mut p, "p r x");
    assert!(p.rt.state.web.is_none() && !p.body().join(" ").contains('x') && !p.rt.state.open.as_ref().unwrap().pinned, "a page is only read");
    press(&mut p, "delete");
    assert!(!titles(&p).contains(&first));
    press(&mut p, "u");
    assert!(titles(&p).contains(&first), "{}", said(&p));
    press(&mut p, "n");
    assert_eq!(titles(&p).len(), 6);
    press(&mut p, "p n");
    assert_eq!(open(&p), "pn", "and in a new note they are letters");
}

#[test]
fn escape_stops_writing_and_i_goes_on() {
    let mut p = page(vec![text("Some words"), text("More")], 1);
    press(&mut p, "x esc");
    assert_eq!(on(&p), "", "nothing has the keyboard");
    press(&mut p, "p");
    assert!(p.rt.state.open.as_ref().unwrap().pinned);
    // A menu that closes doesn't start it again.
    press(&mut p, "m esc p");
    assert!(!p.rt.state.open.as_ref().unwrap().pinned);
    press(&mut p, "i y");
    assert_eq!(p.body()[0], "p|Some wordsxy", "where the caret was");
    press(&mut p, "esc u");
    assert_ne!(p.body()[0], "p|Some wordsxy", "Undo without writing");
    assert_eq!(on(&p), "");
    press(&mut p, "enter z");
    assert!(p.body().join(" ").contains('z'), "Return writes too");
}

#[test]
fn up_and_down_open_notes() {
    let mut p = five();
    let all = titles(&p);
    assert_eq!(open(&p), all[0]);
    press(&mut p, "j j k");
    assert_eq!(open(&p), all[1]);
    press(&mut p, "shift+g");
    assert_eq!(open(&p), all[4]);
    press(&mut p, "j g g");
    assert_eq!(open(&p), all[0], "it stops at the end, and g g is the top");
    press(&mut p, "down");
    assert_eq!(open(&p), all[1], "arrows too");
}

#[test]
fn left_and_right_go_to_the_list_and_the_sidebar() {
    let mut p = five();
    press(&mut p, "h");
    let id = p.rt.state.chosen().unwrap();
    assert!(on(&p).contains(&format!("/n{id:x}")), "{}", on(&p));
    press(&mut p, "j");
    let id = p.rt.state.chosen().unwrap();
    assert!(on(&p).contains(&format!("/n{id:x}")), "it goes along: {}", on(&p));
    press(&mut p, "h");
    assert!(on(&p).ends_with("side-all"), "{}", on(&p));
    press(&mut p, "k enter");
    assert_eq!(p.rt.state.scope, Scope::Inbox, "{}", on(&p));
    press(&mut p, "l");
    assert!(on(&p).contains("/list/"), "{}", on(&p));
    press(&mut p, "enter 1");
    assert!(p.body().join(" ").contains('1') || open(&p).contains('1'), "Return on the open note writes in it: {}", on(&p));
}

#[test]
fn g_goes_somewhere() {
    let mut p = five();
    press(&mut p, "g i");
    assert_eq!(p.rt.state.scope, Scope::Inbox);
    p.typed("g");
    p.wait(0.2);
    assert!(!on_screen(&p, "next"), "not for whoever knows");
    p.wait(0.3);
    assert!(on_screen(&p, "next"));
    press(&mut p, "a");
    assert!(p.rt.state.scope == Scope::All && !on_screen(&p, "next"));
    p.typed("g");
    p.wait(0.5);
    p.click("next-go_trash");
    assert_eq!(p.rt.state.scope, Scope::Trash);
    p.typed("g");
    p.wait(0.5);
    press(&mut p, "esc i");
    assert_eq!(p.rt.state.scope, Scope::Trash, "Escape forgets the g");
    p.typed("g");
    p.wait(7.0);
    assert!(!on_screen(&p, "next") && p.rt.state.seq.is_none(), "it goes by itself");
}

#[test]
fn letters_press_anything() {
    let mut p = five();
    press(&mut p, "f");
    let all = p.rt.state.letters_on.as_ref().unwrap().named();
    let of = |k: &str| all.iter().find(|x| x.1 == k).unwrap_or_else(|| panic!("no letters on {k}: {all:?}")).0.clone();
    for k in ["search", "new", "side-inbox", "themes", "look", "more", "add-detail", "title", "text"] {
        of(k);
    }
    assert!(all.iter().all(|x| x.0.len() == all[0].0.len()), "as long as each other");
    let keys = of("more");
    press(&mut p, &keys.chars().map(String::from).collect::<Vec<_>>().join(" "));
    assert!(on_screen(&p, "menu"), "{}", on(&p));
    // In a menu they are only on the menu.
    press(&mut p, "f");
    let all = p.rt.state.letters_on.as_ref().unwrap().named();
    assert!(all.iter().any(|x| x.1 == "m-trash") && !all.iter().any(|x| x.1 == "search"), "{all:?}");
    let keys = all.iter().find(|x| x.1 == "m-pin").unwrap().0.clone();
    press(&mut p, &keys);
    assert!(p.rt.state.open.as_ref().unwrap().pinned && !on_screen(&p, "menu"));
    press(&mut p, "f esc p");
    assert!(p.rt.state.letters_on.is_none() && !p.rt.state.open.as_ref().unwrap().pinned);
    press(&mut p, "f");
    let keys = p.rt.state.letters_on.as_ref().unwrap().named().into_iter().find(|x| x.1 == "title").unwrap().0;
    press(&mut p, &keys.chars().map(String::from).collect::<Vec<_>>().join(" "));
    press(&mut p, "7");
    assert!(open(&p).ends_with('7'), "on the title they write: {} {}", open(&p), on(&p));
}

#[test]
fn menus_and_pages_too() {
    let mut p = five();
    p.click("more");
    p.wait(0.3);
    press(&mut p, "j");
    let first = on(&p);
    press(&mut p, "j j k");
    assert!(first.contains("/menu/m-") && on(&p).contains("/menu/m-") && on(&p) != first, "{first} {}", on(&p));
    press(&mut p, "n");
    assert_eq!(titles(&p).len(), 5, "other letters do nothing there");
    press(&mut p, "esc r");
    let web = |p: &Page| p.rt.scroll_offset_f64("web-page").unwrap().1;
    p.rt.set_viewport((1120.0, 300.0), 1.0);
    p.wait(0.3);
    press(&mut p, "j");
    p.wait(0.5);
    assert!(web(&p) > 0.0);
    press(&mut p, "g g");
    p.wait(1.0);
    assert_eq!(web(&p), 0.0);
}

#[test]
fn a_changed_key_is_shown_where_it_is_used() {
    let mut p = five();
    p.rt.state.keys.give("notes_search", "mod+j");
    p.rt.state.keys.give("notes_pin", "z");
    p.rt.invalidate();
    p.frames(2);
    let shown = |p: &Page, s: &str| p.rt.elements().iter().any(|e| e.text.as_deref() == Some(s));
    assert!(shown(&p, &sandstone::keys::words("mod+j")));
    p.click("more");
    p.wait(0.3);
    assert!(shown(&p, "Z") && shown(&p, "M"));
    press(&mut p, "esc");
    p.ctrl('j');
    p.wait(0.3);
    assert!(on_screen(&p, "find"));
    p.typed("pin");
    p.wait(0.3);
    assert!(shown(&p, "Z"), "in the search box");
    p.key(Key::Escape);
    p.ctrl('k');
    p.wait(0.3);
    assert!(!on_screen(&p, "find"), "the old keys do nothing");
}

#[test]
fn all_shortcuts_in_a_window() {
    let mut p = five();
    press(&mut p, "?");
    assert!(on_screen(&p, "key-go_down") && !on_screen(&p, "key-notes_pin"));
    p.click("keys-Notes");
    assert!(on_screen(&p, "key-notes_pin") && on_screen(&p, "key-folders_create"));
    p.click("find-key");
    press(&mut p, "t r a s h");
    for k in ["key-notes_trash", "key-go_trash"] {
        assert!(on_screen(&p, k), "{k}");
    }
    assert!(!on_screen(&p, "key-go_down"));
    p.ctrl('/');
    p.wait(0.3);
    assert!(p.rt.state.over.is_none(), "the same keys close it");
}

#[test]
fn a_window_has_a_button_to_close_it() {
    for scene in ["light-keys", "light-keys-find", "light-themes", "light-tags", "light-templates", "light-contacts"] {
        let mut app = sample::app();
        sample::SCENES.iter().find(|x| x.0 == scene).unwrap_or_else(|| panic!("{scene}")).1(&mut app);
        let mut p = Page::new(app);
        settle(&mut p);
        assert!(p.rt.state.over.is_some(), "{scene} is open");
        p.click("window-close");
        p.wait(0.3);
        assert!(p.rt.state.over.is_none(), "{scene} is closed by its button");
    }
}

/// The button took the keyboard, so what somebody typed after “Give it a name first” went nowhere.
#[test]
fn what_is_missing_can_be_typed_at_once() {
    for (scene, button, field) in [
        ("light-key", "key-make", "key-name"), ("light-sign-in", "account-go", "account-field"), ("light-share", "share-go", "share-who"),
        ("light-recovery-type", "safe-go", "safe-field"), ("light-dash-key", "dash-key-save", "dash-secret"), ("light-calendar-add", "calendar-add", "calendar-link"),
    ] {
        let mut app = sample::app();
        sample::SCENES.iter().find(|x| x.0 == scene).unwrap_or_else(|| panic!("{scene}")).1(&mut app);
        let mut p = Page::new(app);
        settle(&mut p);
        p.click(button);
        p.wait(0.3);
        let on: Vec<String> = p.rt.elements().iter().filter(|e| e.focused).filter_map(|e| e.key.clone()).collect();
        assert_eq!(on, [field], "{scene}: the keyboard is in the field after the button said what is missing");
    }
}

#[test]
fn a_key_can_be_changed() {
    let mut p = five();
    p.ctrl('/');
    settle(&mut p);
    p.click("keys-Notes");
    p.click("key-notes_pin");
    press(&mut p, "m");
    assert_eq!([p.rt.state.keys.of("notes_pin"), p.rt.state.keys.of("notes_move")], ["m", ""]);
    assert_eq!(said(&p), "Move to a folder had these keys and has none now");
    p.click("undo");
    assert!(!p.rt.state.keys.any());
    p.click("key-notes_pin");
    press(&mut p, "esc");
    assert!(p.rt.state.over.is_some() && !p.rt.state.keys.any(), "Escape keeps the old one, and the window");
    p.click("key-notes_pin");
    p.ctrl('b');
    assert_eq!((said(&p), p.rt.state.keys.any()), (if cfg!(target_os = "macos") { "⌘B is for Bold while you write" } else { "Ctrl B is for Bold while you write" }, false));
    // G alone would hide what comes after it.
    p.click("key-notes_pin");
    press(&mut p, "g p");
    assert_eq!(p.rt.state.keys.of("notes_pin"), "g p");
    p.click("key-notes_move");
    press(&mut p, "backspace");
    if !cfg!(target_os = "macos") {
        assert_eq!(p.rt.state.keys.of("notes_move"), "", "Backspace takes it away");
    }
    press(&mut p, "esc g p");
    assert!(p.rt.state.over.is_none() && p.rt.state.open.as_ref().unwrap().pinned, "and it works");
    p.ctrl('/');
    settle(&mut p);
    p.rt.wheel(700.0, 400.0, -2000.0);
    p.wait(1.0);
    p.click("keys-back");
    assert_eq!(p.rt.state.keys, Keys::default());
    p.click("undo");
    assert_eq!(p.rt.state.keys.of("notes_pin"), "g p");
}

#[test]
fn held_down_it_does_it_once() {
    let mut p = five();
    let n = titles(&p).len();
    let key = if cfg!(target_os = "macos") { Key::Backspace } else { Key::Delete };
    p.press(key.clone(), Mods::NONE);
    settle(&mut p);
    for _ in 0..3 {
        p.rt.repeat_key(rune::KeyEvent { key: key.clone(), mods: Mods::NONE });
        settle(&mut p);
    }
    assert_eq!(titles(&p).len(), n - 1);
}

#[test]
fn f2_renames_what_is_looked_at() {
    use sandstone::{apps::Id, library::Scope, popup::{Menu, Naming}};
    let asks = |p: &Page| match &p.rt.state.menu { Some(Menu::Name { what: Naming::Folder(id), .. }) => Some(*id), _ => None };
    let mut p = Page::new(sample::app());
    p.calm = true;
    settle(&mut p);
    // A note: all of its name is chosen, so that the first letter takes its place.
    p.key(Key::Function(2));
    settle(&mut p);
    p.typed("Another name");
    settle(&mut p);
    assert_eq!(open(&p), "Another name");
    // A folder in the sidebar that has the keyboard, and not the one that is open.
    let (a, b) = (p.rt.state.folders[0].id, p.rt.state.folders[1].id);
    p.rt.update(move |s, tx| { s.go(Scope::Folder(a)); tx.focus(format!("folder{b:x}"), true) });
    settle(&mut p);
    p.key(Key::Function(2));
    settle(&mut p);
    assert_eq!(asks(&p), Some(b));
    p.key(Key::Escape);
    settle(&mut p);
    // The board of a folder.
    p.rt.update(move |s, tx| { s.add_app(Id::Kanban); sandstone::apps::show_in(s, Id::Kanban, a, tx); tx.blur() });
    settle(&mut p);
    p.key(Key::Function(2));
    settle(&mut p);
    assert_eq!(asks(&p), Some(a));
    p.typed("Studio work").key(Key::Enter);
    settle(&mut p);
    assert_eq!(p.rt.state.folder(a).unwrap().name, "Studio work");
}

#[test]
fn a_folder_becomes_a_project_from_the_search() {
    use sandstone::library::Scope;
    let mut p = Page::new(sample::app());
    settle(&mut p);
    let id = p.rt.state.folders.iter().find(|f| f.project.is_none() && !f.templates).unwrap().id;
    let offers = |p: &mut Page| {
        p.ctrl('k');
        settle(p);
        p.typed("into a project");
        settle(p);
        p.rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some("Turn this folder into a project"))
    };
    // Where there is no folder it isn't offered.
    p.rt.update(|s, _| s.go(Scope::All));
    settle(&mut p);
    assert!(!offers(&mut p));
    p.key(Key::Escape);
    p.key(Key::Escape);
    p.rt.update(move |s, _| s.go(Scope::Folder(id)));
    settle(&mut p);
    assert!(offers(&mut p));
    p.key(Key::Enter);
    settle(&mut p);
    assert!(p.rt.state.is_project(id));
}
