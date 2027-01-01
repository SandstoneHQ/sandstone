//! The way back from a note to where it was opened, and on again.
mod common;

use common::*;
use rune::{Key, PointerButton};
use sandstone::apps::{Id, Page as At};
use sandstone::app::App;
use sandstone::doc::{Data, Kind};
use sandstone::library::{Scope, title};
use sandstone::phone::Stop;
use sandstone::sample;
use sandstone::spaces::Within;

const BUTTON: &str = "way-back";

fn settle(p: &mut Page) {
    p.frames(3);
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
}

fn start(app: App, size: (f32, f32)) -> Page {
    let mut p = Page::new(sample::app());
    p.rt = sized(app, size);
    p.calm = true;
    settle(&mut p);
    p
}

fn open() -> Page {
    start(sample::work(), (1120.0, 820.0))
}

fn has(p: &Page, key: &str) -> bool {
    p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn rect(p: &Page, key: &str) -> [f32; 4] {
    p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("{key} is not on screen")).rect
}

fn focused(p: &Page) -> String {
    p.rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key).unwrap_or_default()
}

/// What the button says, if there is one.
fn says(p: &Page) -> Option<String> {
    p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(BUTTON) && !e.exiting).and_then(|e| e.label).map(|l| l.to_string())
}

fn id(p: &Page, name: &str) -> u64 {
    p.rt.state.notes.iter().find(|h| h.title == name).unwrap_or_else(|| panic!("no note {name}")).id
}

fn folder(p: &Page, name: &str) -> u64 {
    p.rt.state.folders.iter().find(|f| f.name == name).unwrap().id
}

fn on(p: &Page) -> String {
    if p.rt.state.in_notes() { p.rt.state.open.as_ref().map(|h| title(h).to_owned()).unwrap_or_default() } else { format!("{:?}", p.rt.state.apps.page) }
}

fn go(p: &mut Page, app: Id) {
    p.rt.update(move |s, tx| { s.add_app(app); s.open_app(app, tx) });
    settle(p);
}

/// From the note over an app to the note itself.
fn whole(p: &mut Page) {
    p.click("peek-whole");
    settle(p);
}

/// Away from here with a press, and back with the button: the same page, scrolled as far, and the same thing has the keyboard.
fn there_and_back(p: &mut Page, press: &str, name: &str) {
    let (page, at, within, scope) = (p.rt.state.apps.page, p.rt.state.app_at, p.rt.state.within, p.rt.state.scope);
    let was = rect(p, press);
    p.click(press);
    settle(p);
    whole(p);
    assert!(p.rt.state.notes_page(), "{press} opens a note");
    assert_eq!(says(p).as_deref(), Some(format!("Back to {name}").as_str()));
    p.click(BUTTON);
    // At once, before its plugin has drawn it again.
    assert_eq!((p.rt.state.apps.page, p.rt.state.app_at), (page, at));
    assert_eq!(rect(p, press), was, "{press} didn't move");
    settle(p);
    p.wait(0.8);
    assert_eq!((p.rt.state.apps.page, p.rt.state.app_at, p.rt.state.within, p.rt.state.scope), (page, at, within, scope));
    assert_eq!((rect(p, press), focused(p)), (was, press.to_owned()));
}

const LEFT: (Key, rune::Mods) = (Key::Left, rune::Mods::ALT);
const RIGHT: (Key, rune::Mods) = (Key::Right, rune::Mods::ALT);

fn keys(p: &mut Page, k: (Key, rune::Mods)) {
    p.press(k.0, k.1);
    settle(p);
}

#[test]
fn a_card_leads_back_to_its_board() {
    let mut p = start(sample::work(), (1120.0, 460.0));
    go(&mut p, Id::Kanban);
    p.click("app-folder");
    p.click("wh2");
    settle(&mut p);
    let r = rect(&p, "app-scroll");
    p.rt.pointer_move(r[0] + 200.0, r[1] + 100.0);
    for _ in 0..3 { p.rt.wheel(r[0] + 200.0, r[1] + 100.0, -60.0); p.frames(4); }
    p.wait(1.0);
    assert!(p.rt.state.app_at[1] > 20.0, "it is scrolled");
    let k = p.rt.elements().into_iter().filter(|e| e.rect[1] > r[1] + 40.0 && e.rect[1] + e.rect[3] < r[1] + r[3] && !e.exiting).filter_map(|e| e.key).map(|k| k.to_string())
        .find(|k| k.strip_prefix('n').is_some_and(|x| u64::from_str_radix(x, 16).is_ok())).unwrap();
    there_and_back(&mut p, &k, "Board");
    assert_eq!(p.rt.state.app_folder(Id::Kanban), Some(2));
    // A new card too.
    p.rt.update(|s, tx| sandstone::apps::kanban::add(s, Some(2), 0, tx));
    settle(&mut p);
    whole(&mut p);
    assert!(p.rt.state.in_notes());
    assert_eq!(says(&p).as_deref(), Some("Back to Board"));
}

#[test]
fn every_app_is_as_it_was_left() {
    let mut p = open();
    // Another month, with a list of its tasks.
    go(&mut p, Id::Calendar);
    p.typed("]");
    settle(&mut p);
    p.typed("[");
    settle(&mut p);
    let month = |p: &Page| sandstone::apps::calendar::name_of(&p.rt.state);
    let was = month(&p);
    let k = p.rt.elements().into_iter().filter_map(|e| e.key).map(|k| k.to_string()).find(|k| k.strip_prefix('n').is_some_and(|x| u64::from_str_radix(x, 16).is_ok())).unwrap();
    there_and_back(&mut p, &k, "Calendar");
    assert_eq!(month(&p), was);
    // A table sorted by another column, turned round.
    go(&mut p, Id::Table);
    p.click("by-title");
    p.click("by-title");
    settle(&mut p);
    let rows = |p: &Page| p.rt.state.plugs.get("table.sandstone").unwrap().rows[&None].rows.clone();
    let all = rows(&p);
    there_and_back(&mut p, &format!("tt{:x}", all[2]), "Table");
    assert_eq!(rows(&p), all);
    // Tasks with the ones that are done.
    go(&mut p, Id::Tasks);
    p.click("plug-tasks.sandstone-page:done");
    settle(&mut p);
    let n = p.rt.elements().into_iter().filter_map(|e| e.key).map(|k| k.to_string()).find(|k| k.starts_with("from")).unwrap();
    there_and_back(&mut p, &n, "Tasks");
    // People, with something in the search.
    p.rt.update(|s, _| sample::vendors(s));
    go(&mut p, Id::People);
    p.click("plug-people.sandstone-page:field:find");
    p.typed("florist");
    settle(&mut p);
    there_and_back(&mut p, "person3ca", "People");
    assert!(!has(&p, "person3cc"), "still only the florist");
}

#[test]
fn a_note_leads_back_to_the_one_before() {
    let mut p = open();
    let b = id(&p, "Attic at no. 9");
    let mut all = vec![Data::new(Kind::Title, "Long one")];
    all.extend((0..60).map(|i| Data::new(Kind::Text, format!("Line {i}"))));
    all.push(Data::new(Kind::Text, "See Attic at no. 9").marked(vec![rune::MarkRange::new(4..18, rune::Mark::Link(sandstone::links::address(b)))]));
    all.extend((0..30).map(|i| Data::new(Kind::Text, format!("More {i}"))));
    p.rt.update(move |s, tx| { s.note_with((None, None), all, |_| {}, tx); });
    settle(&mut p);
    let a = id(&p, "Long one");
    let line = p.rt.state.doc.blocks()[61].id;
    p.rt.update(move |_, tx| tx.scroll_key_to(format!("b{line:x}"), 200.0));
    p.frames(4);
    let at = p.rt.state.page_y;
    assert!(at > 300.0);
    p.rt.update(move |s, tx| sandstone::links::follow(s, b, tx));
    settle(&mut p);
    assert_eq!((on(&p).as_str(), says(&p).as_deref()), ("Attic at no. 9", Some("Back to Long one")));
    p.click(BUTTON);
    settle(&mut p);
    assert_eq!(on(&p), "Long one");
    assert!((p.rt.state.page_y - at).abs() < 2.0, "{} and {at}", p.rt.state.page_y);
    assert_eq!(says(&p), None);
    // On again, and what links to it leads back as well.
    keys(&mut p, RIGHT);
    assert_eq!((on(&p).as_str(), says(&p).as_deref()), ("Attic at no. 9", Some("Back to Long one")));
    let from = format!("from{a:x}");
    p.rt.update({ let from = from.clone(); move |_, tx| tx.scroll_into_view(from) });
    p.wait(0.5);
    p.click(&from);
    settle(&mut p);
    assert_eq!((on(&p).as_str(), says(&p).as_deref()), ("Long one", Some("Back to Attic at no. 9")));
}

#[test]
fn a_search_is_there_again_with_its_words() {
    let mut p = open();
    p.ctrl('k');
    p.typed("the");
    settle(&mut p);
    p.key(Key::Down);
    p.key(Key::Down);
    settle(&mut p);
    let f = p.rt.state.find.as_ref().unwrap();
    let (words, pick) = (f.edit.text.to_string(), f.pick);
    assert!(words == "the" && pick == 2 && f.hits.len() > 2);
    p.key(Key::Enter);
    settle(&mut p);
    assert!(p.rt.state.find.is_none());
    assert_eq!(says(&p).as_deref(), Some("Back to Search"));
    p.click(BUTTON);
    settle(&mut p);
    let f = p.rt.state.find.as_ref().expect("the search is open again");
    assert_eq!((f.edit.text.to_string(), f.pick, f.edit.focused), (words, pick, true));
    // And on to the same note.
    keys(&mut p, RIGHT);
    assert!(p.rt.state.find.is_none() && says(&p).as_deref() == Some("Back to Search"));
}

#[test]
fn a_project_has_one_way_back() {
    let mut p = open();
    p.rt.update(|s, _| sample::project(s));
    settle(&mut p);
    let f = folder(&p, "Mila and Jonas");
    p.click(&format!("folder{f:x}"));
    settle(&mut p);
    assert_eq!(p.rt.state.apps.page, At::Project(f));
    p.click("event3b6");
    settle(&mut p);
    whole(&mut p);
    assert!(says(&p).as_deref() == Some("Back to Mila and Jonas") && !has(&p, "project-page"));
    p.click(BUTTON);
    settle(&mut p);
    assert_eq!((p.rt.state.apps.page, p.rt.state.scope), (At::Project(f), Scope::Folder(f)));
    // From the list it is the flag again, and nothing over the note.
    p.click("n3b8");
    settle(&mut p);
    assert!(says(&p).is_none() && has(&p, "project-page"));
}

#[test]
fn what_is_beside_the_note_has_no_button() {
    let mut p = open();
    let all: Vec<u64> = p.rt.state.rows.iter().filter_map(|r| if let sandstone::library::Row::Note(n) = r { Some(p.rt.state.notes[*n].id) } else { None }).collect();
    p.click(&format!("n{:x}", all[2]));
    settle(&mut p);
    assert_eq!(says(&p), None);
    let first = on(&p);
    p.click("side-all");
    settle(&mut p);
    assert_eq!(says(&p), None);
    // Down and down again with the keys is one step, and the keys lead back all the same.
    p.key(Key::Escape);
    let n = p.rt.state.way.steps().0;
    p.typed("jjj");
    settle(&mut p);
    assert_eq!((p.rt.state.way.steps().0, says(&p)), (n + 1, None));
    keys(&mut p, LEFT);
    assert_eq!(on(&p), first);
    // From Kanban to a note, and to another one from the list: that one is beside it.
    go(&mut p, Id::Kanban);
    let k = format!("n{:x}", id(&p, "Fire strategy"));
    p.click(&k);
    settle(&mut p);
    whole(&mut p);
    assert!(says(&p).is_some());
    let other = p.rt.elements().into_iter().filter(|e| e.rect[1] > 80.0 && e.rect[1] < 600.0 && !e.exiting).filter_map(|e| e.key).map(|x| x.to_string()).find(|x| *x != k && x.strip_prefix('n').is_some_and(|x| u64::from_str_radix(x, 16).is_ok())).unwrap();
    p.click(&other);
    settle(&mut p);
    assert_eq!(other, format!("n{:x}", p.rt.state.open.as_ref().unwrap().id));
    assert_eq!(says(&p), None);
}

#[test]
fn several_steps_go_back_and_on() {
    let mut p = open();
    p.key(Key::Escape);
    let begin = on(&p);
    go(&mut p, Id::Kanban);
    let k = format!("n{:x}", id(&p, "Fire strategy"));
    p.click(&k);
    settle(&mut p);
    whole(&mut p);
    let b = id(&p, "Attic at no. 9");
    p.rt.update(move |s, tx| sandstone::links::follow(s, b, tx));
    settle(&mut p);
    go(&mut p, Id::Tasks);
    let way = [begin.clone(), "One(Kanban)".into(), "Fire strategy".into(), "Attic at no. 9".into(), "One(Tasks)".into()];
    assert_eq!(on(&p), way[4]);
    for w in way[..4].iter().rev() {
        keys(&mut p, LEFT);
        assert_eq!(on(&p), *w);
    }
    keys(&mut p, LEFT);
    assert_eq!(on(&p), way[0], "there is nothing before the first");
    for w in &way[1..3] {
        keys(&mut p, RIGHT);
        assert_eq!(on(&p), *w);
    }
    // The buttons at the side of a mouse do the same.
    let (x, y) = (700.0, 500.0);
    for (b, w) in [(PointerButton::Back, &way[1]), (PointerButton::Forward, &way[2])] {
        p.rt.button_down(x, y, b);
        p.rt.button_up(x, y, b);
        settle(&mut p);
        assert_eq!(on(&p), *w);
    }
    // Somewhere else from here, and what was ahead is gone.
    go(&mut p, Id::Calendar);
    assert_eq!(p.rt.state.way.steps().1, 0);
    keys(&mut p, RIGHT);
    assert_eq!(on(&p), "One(Calendar)");
}

#[test]
fn what_is_gone_is_passed_over() {
    let mut p = open();
    p.key(Key::Escape);
    let begin = on(&p);
    // From a folder on the board that is deleted.
    p.click("side-kanban");
    p.click("app-folder");
    p.click("wh2");
    settle(&mut p);
    let k = format!("n{:x}", id(&p, "Fire strategy"));
    p.click(&k);
    settle(&mut p);
    whole(&mut p);
    p.rt.update(|s, tx| s.remove_folder(2, tx));
    settle(&mut p);
    keys(&mut p, LEFT);
    assert_eq!((p.rt.state.apps.page, p.rt.state.app_folder(Id::Kanban)), (At::One(Id::Kanban), None));
    keys(&mut p, RIGHT);
    // The app goes: before it was a note.
    p.rt.update(|s, tx| s.drop_app(Id::Kanban, tx));
    settle(&mut p);
    assert_eq!(says(&p), Some(format!("Back to {begin}")));
    keys(&mut p, LEFT);
    assert_eq!(on(&p), begin);
    // A note in the Trash isn't somewhere to go.
    let n = id(&p, "Attic at no. 9");
    p.rt.update(move |s, tx| sandstone::links::follow(s, n, tx));
    settle(&mut p);
    let b = id(&p, &begin);
    p.rt.update(move |s, tx| s.trash(b, tx));
    settle(&mut p);
    assert_eq!(says(&p), None);
    keys(&mut p, LEFT);
    assert_eq!(on(&p), "Attic at no. 9");
}

#[test]
fn another_space_comes_back_with_it() {
    let mut p = open();
    p.rt.update(|s, _| sample::vendors(s));
    settle(&mut p);
    let space = p.rt.state.note(970).unwrap().space;
    let other = p.rt.state.notes.iter().find(|h| h.space != space && h.trashed.is_none()).unwrap().id;
    p.rt.update(move |s, _| s.enter(Within::Only(space)));
    go(&mut p, Id::People);
    p.rt.update(move |s, tx| s.read_note(other, tx));
    settle(&mut p);
    assert_ne!(p.rt.state.within, Within::Only(space));
    p.click(BUTTON);
    settle(&mut p);
    assert!(p.rt.state.within == Within::Only(space) && has(&p, "person3ca"));
}

#[test]
fn the_keys_collide_with_nothing() {
    let mut p = open();
    go(&mut p, Id::Calendar);
    let month = |p: &Page| sandstone::apps::calendar::name_of(&p.rt.state);
    let was = month(&p);
    p.typed("]");
    settle(&mut p);
    assert_ne!(month(&p), was, "the brackets are still its months");
    let k = p.rt.elements().into_iter().filter_map(|e| e.key).map(|k| k.to_string()).find(|k| k.strip_prefix('n').is_some_and(|x| u64::from_str_radix(x, 16).is_ok()));
    if k.is_none() { p.typed("["); settle(&mut p) }
    let k = p.rt.elements().into_iter().filter_map(|e| e.key).map(|k| k.to_string()).find(|k| k.strip_prefix('n').is_some_and(|x| u64::from_str_radix(x, 16).is_ok())).unwrap();
    // While somebody writes, with and without Vim, in every mode of it.
    for vim in [false, true] {
        if vim { p.rt.update(|s, tx| sandstone::vim::toggle(s, tx)); }
        for keys_first in ["", "i", "v"] {
            p.click(&k);
            settle(&mut p);
            let b = p.rt.state.doc.blocks()[0].id;
            p.rt.update(move |s, tx| { s.left = false; s.doc.caret(b, 0); tx.focus(format!("f{b:x}"), false) });
            p.frames(2);
            if vim { p.typed(keys_first); }
            let words = p.rt.state.doc.blocks()[0].edit.text.to_string();
            let note = p.rt.state.chosen().unwrap();
            keys(&mut p, LEFT);
            assert_eq!(on(&p), "One(Calendar)", "vim {vim}, {keys_first}");
            assert_eq!(p.rt.state.note(note).unwrap().title, words);
        }
    }
    // In a field of the search too, where the way back is what was there before it.
    p.click(&k);
    settle(&mut p);
    p.ctrl('k');
    p.typed("attic");
    settle(&mut p);
    keys(&mut p, LEFT);
    assert!(p.rt.state.find.is_none() && p.rt.state.peek.is_some(), "first the search, then the note over the page");
    keys(&mut p, LEFT);
    assert_eq!(on(&p), "One(Calendar)");
    // Not under a window that lies over it.
    p.rt.update(|s, tx| { sandstone::shortcuts::toggle(s, tx); });
    settle(&mut p);
    keys(&mut p, LEFT);
    assert_eq!(on(&p), "One(Calendar)");
}

fn pocket() -> Page {
    let mut p = start(sample::work(), (390.0, 844.0));
    p.rt.update(|s, _| { sample::vendors(s); s.step(Stop::Home) });
    settle(&mut p);
    p
}

#[test]
fn on_a_phone_the_arrow_and_the_gesture_do_the_same() {
    let mut p = pocket();
    let back = |p: &mut Page, by_hand: bool| {
        if by_hand { let k = if p.rt.state.peek.is_some() { "peek-close" } else { "back" }; p.click(k) } else {
            use rune::BackGestureEvent as E;
            for e in [E::Started { touch_y: 300.0, edge: rune::BackSwipeEdge::Left }, E::Progressed { progress: 0.6, touch_y: 300.0, edge: rune::BackSwipeEdge::Left }] { p.rt.back_gesture(e); p.frames(2); }
            p.rt.back_gesture(E::Committed);
        }
        settle(p);
        p.wait(0.8);
        settle(p);
    };
    for hand in [true, false] {
        for (app, press) in [(Id::Kanban, "n"), (Id::Table, "tt"), (Id::Tasks, "of"), (Id::People, "person")] {
            go(&mut p, app);
            p.wait(0.8);
            let k = p.rt.elements().into_iter().filter(|e| !e.exiting && e.rect[1] > 60.0 && e.rect[1] + e.rect[3] < 740.0 && e.rect[0] >= 0.0 && e.rect[0] < 300.0).filter_map(|e| e.key).map(|k| k.to_string())
                .find(|k| k.strip_prefix(press).is_some_and(|x| u64::from_str_radix(x, 16).is_ok())).unwrap_or_else(|| panic!("nothing to press in {app:?}"));
            p.click(&k);
            settle(&mut p);
            p.wait(0.8);
            assert!(p.rt.state.in_notes(), "{app:?}");
            // What an app shows slides up over it. A screen of its own says where its arrow leads.
            if p.rt.state.peek.is_none() { assert_eq!(p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some("back")).unwrap().label.as_deref(), Some(format!("Back to {}", app.info().name).as_str())); }
            back(&mut p, hand);
            assert_eq!(p.rt.state.apps.page, At::One(app));
            assert!(has(&p, &k) && !has(&p, BUTTON));
        }
        // The search with its words.
        p.rt.update(|s, tx| sandstone::find::open(s, tx));
        settle(&mut p);
        p.typed("attic");
        settle(&mut p);
        p.key(Key::Enter);
        settle(&mut p);
        p.wait(0.8);
        assert_eq!(on(&p), "Attic at no. 9");
        back(&mut p, hand);
        assert_eq!(p.rt.state.find.as_ref().unwrap().edit.text.to_string(), "attic");
        // It covers the arrow, so only the gesture leads out of it.
        back(&mut p, false);
        assert!(p.rt.state.find.is_none());
    }
    // From a day of the calendar, and from a canvas, whose own card or list is over them.
    let b = id(&p, "Fire strategy");
    for app in [Id::Calendar, Id::Canvas] {
        go(&mut p, app);
        p.rt.update(move |s, tx| s.read_note(b, tx));
        settle(&mut p);
        p.wait(0.8);
        back(&mut p, false);
        assert_eq!(p.rt.state.apps.page, At::One(app));
    }
    // A note from a note, and a project.
    p.rt.update(move |s, tx| s.read_note(b, tx));
    settle(&mut p);
    let n = id(&p, "Attic at no. 9");
    p.rt.update(move |s, tx| sandstone::links::follow(s, n, tx));
    settle(&mut p);
    p.wait(0.8);
    back(&mut p, true);
    assert_eq!(on(&p), "Fire strategy");
    let f = folder(&p, "Mila and Jonas");
    p.rt.update(move |s, tx| s.visit(At::Project(f), tx));
    settle(&mut p);
    let x = p.rt.state.notes.iter().find(|h| h.folder == Some(f) && h.trashed.is_none()).unwrap().id;
    p.rt.update(move |s, tx| s.read_note(x, tx));
    settle(&mut p);
    p.wait(0.8);
    back(&mut p, true);
    assert_eq!(p.rt.state.apps.page, At::Project(f));
}
