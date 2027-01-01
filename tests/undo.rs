//! Undo with the key, outside of words, and after the message that offered it is gone.
mod common;

use common::*;
use sandstone::sample;

fn open() -> Page {
    let mut p = Page::new(sample::app());
    p.frames(3);
    p
}

fn toast(p: &Page) -> &str { p.rt.state.toast.as_ref().map_or("", |t| t.words.as_str()) }

/// Nobody is writing, and every message is gone.
fn later(p: &mut Page) {
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.wait(6.0);
    assert!(p.rt.state.toast.is_none());
}

fn trash(p: &mut Page, title: &str) -> u64 {
    let id = p.rt.state.notes.iter().find(|h| h.title == title).unwrap().id;
    p.rt.update(move |s, tx| s.trash(id, tx));
    p.frames(2);
    assert_eq!(toast(p), "Moved to Trash");
    id
}

fn gone(p: &Page, id: u64) -> bool { p.rt.state.note(id).unwrap().trashed.is_some() }

#[test]
fn the_key_undoes_after_the_message_is_gone() {
    let mut p = open();
    let a = trash(&mut p, "Design brief");
    later(&mut p);
    let b = trash(&mut p, "Weekly review");
    // The second message took the place of the first. Both can be undone.
    let c = trash(&mut p, "Talk at the school");
    later(&mut p);
    p.ctrl('z').frames(2);
    assert_eq!((gone(&p, a), gone(&p, b), gone(&p, c)), (true, true, false), "the newest first");
    assert_eq!(toast(&p), "Undone: Moved to Trash");
    // Pressed again at once, and not only after that message.
    p.ctrl('z').frames(2);
    p.ctrl('z').frames(2);
    assert_eq!((gone(&p, a), gone(&p, b)), (false, false));
    p.ctrl('z').frames(2);
    assert_eq!(toast(&p), "Nothing to undo");
}

#[test]
fn what_changed_since_is_left_alone() {
    let mut p = open();
    let a = trash(&mut p, "Design brief");
    let b = trash(&mut p, "Weekly review");
    later(&mut p);
    // It came back and got a tag, here or on another device. Undoing the old step would take that away.
    p.rt.state.place(b, |h| { h.trashed = None; h.tags = vec!["keep".into()] });
    p.frames(2);
    p.ctrl('z').frames(2);
    assert_eq!(p.rt.state.note(b).unwrap().tags, ["keep"]);
    assert!(!gone(&p, b) && !gone(&p, a), "the one before it is undone");
    // New words in a note are no reason to keep it in the Trash.
    let c = trash(&mut p, "Design brief");
    later(&mut p);
    for h in p.rt.state.notes.iter_mut().filter(|h| h.id == c) { (h.title, h.edited) = ("Brief".into(), h.edited + 5) }
    p.ctrl('z').frames(2);
    assert!(!gone(&p, c));
    assert_eq!(p.rt.state.note(c).unwrap().title, "Brief");
}

#[test]
fn words_and_steps_go_back_in_their_order() {
    let mut p = open();
    let a = trash(&mut p, "Talk at the school");
    later(&mut p);
    let was = p.body();
    let i = p.rt.state.doc.blocks().iter().position(|b| b.edit.text.len() > 20).unwrap();
    let (x, y) = p.point(i, 0);
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    p.frames(2);
    p.typed("New ");
    assert_ne!(p.body(), was);
    p.key(rune::Key::Escape).frames(2);
    later(&mut p);
    p.ctrl('z').frames(2);
    assert_eq!(p.body(), was, "what was written last");
    assert!(gone(&p, a));
    later(&mut p);
    p.key(rune::Key::Escape).frames(2);
    p.ctrl('z').frames(2);
    assert!(!gone(&p, a));
}

fn done(p: &Page, words: &str) -> bool {
    let t = p.rt.state.apps.tasks.all.iter().find(|t| t.data.text == words).unwrap();
    matches!(t.data.kind, sandstone::doc::Kind::Todo { done: true, .. })
}

/// A tick by mistake. Before, the key undid what was done before it, and the tick stayed.
#[test]
fn a_tick_is_undone_before_what_was_done_earlier() {
    use sandstone::apps::{Id, Page as At, tasks};
    let mut p = open();
    p.calm = true;
    let a = trash(&mut p, "Talk at the school");
    later(&mut p);
    p.rt.update(|s, tx| { s.add_app(Id::Tasks); s.visit(At::One(Id::Tasks), tx) });
    p.wait(1.0);
    later(&mut p);
    let (id, words) = p.rt.state.apps.tasks.all.iter().find(|t| matches!(t.data.kind, sandstone::doc::Kind::Todo { done: false, plan, .. } if plan.every.is_none()) && p.rt.state.note(t.note).is_some_and(|h| h.trashed.is_none()))
        .map(|t| (t.data.id, t.data.text.clone())).unwrap();
    p.rt.update(move |s, tx| tasks::tick(s, id, tx));
    p.wait(1.0);
    assert!(done(&p, &words));
    p.ctrl('z').frames(2);
    assert!(!done(&p, &words) && gone(&p, a), "{}", toast(&p));
    assert!(toast(&p).starts_with("Undone: Ticked \u{201c}"), "{}", toast(&p));
    p.ctrl('z').frames(2);
    assert!(!gone(&p, a));
    // A press ticks it again, and isn't taken for the second one of before.
    p.rt.update(move |s, tx| tasks::tick(s, id, tx));
    p.frames(2);
    assert!(done(&p, &words));
}

#[test]
fn what_is_changed_while_a_message_is_there_goes_back_first() {
    let mut p = open();
    let b = p.rt.state.notes.iter().find(|h| h.title == "Design brief").unwrap().id;
    let a = trash(&mut p, "Weekly review");
    p.rt.update(move |s, _| s.pin(b));
    p.frames(2);
    assert_eq!(toast(&p), "Moved to Trash", "its Undo is still there to be pressed");
    let pinned = |p: &Page| p.rt.state.note(b).unwrap().pinned;
    let was = pinned(&p);
    p.ctrl('z').frames(2);
    assert!(pinned(&p) != was && gone(&p, a), "{}", toast(&p));
    p.ctrl('z').frames(2);
    assert!(!gone(&p, a));
}

#[test]
fn names_dates_tags_and_colours_go_back() {
    use sandstone::popup::{At, Menu, Naming};
    let mut p = open();
    let (f, name) = p.rt.state.folders.iter().find(|f| f.project.is_none()).map(|f| (f.id, f.name.clone())).unwrap();
    let id = p.rt.state.notes.iter().find(|h| h.title == "Design brief").unwrap().id;
    let was = p.rt.state.note(id).unwrap().clone();
    p.rt.update(move |s, tx| sandstone::popup::name(s, Naming::Folder(f), At::Key("search".into()), tx));
    p.frames(3);
    p.ctrl('a');
    p.typed("Another").key(rune::Key::Enter).frames(3);
    p.rt.update(move |s, _| s.add_tag(id, "loud"));
    // A date that is typed is one step, however many letters it has.
    p.rt.update(move |s, tx| sandstone::details::date(s, id, At::Key("more".into()), tx));
    p.frames(3);
    assert!(matches!(p.rt.state.menu, Some(Menu::Date { .. })));
    p.ctrl('a');
    p.typed("in 12 days").key(rune::Key::Enter).frames(3);
    p.key(rune::Key::Escape).frames(3);
    let now = |p: &Page| { let h = p.rt.state.note(id).unwrap(); (h.date != was.date, h.tags != was.tags, p.rt.state.folder(f).unwrap().name != name) };
    assert_eq!(now(&p), (true, true, true));
    later(&mut p);
    p.ctrl('z').frames(2);
    assert_eq!(now(&p), (false, true, true), "{}", toast(&p));
    p.ctrl('z').frames(2);
    assert_eq!(now(&p), (false, false, true), "{}", toast(&p));
    p.ctrl('z').frames(2);
    assert_eq!(now(&p), (false, false, false), "{}", toast(&p));
}

/// The page of an app, with what it shows on the screen.
fn on(p: &mut Page, id: sandstone::apps::Id) {
    p.calm = true;
    p.rt.update(move |s, tx| { s.add_app(id); s.visit(sandstone::apps::Page::One(id), tx) });
    p.wait(1.0);
    later(p);
}

#[test]
fn a_task_that_was_added_goes_again() {
    use sandstone::{apps::{Id, tasks}, popup::{At, Naming}};
    let mut p = open();
    let a = trash(&mut p, "Talk at the school");
    later(&mut p);
    on(&mut p, Id::Tasks);
    let all = |p: &Page| { let mut x: Vec<String> = p.rt.state.apps.tasks.all.iter().map(|t| t.data.text.clone()).collect(); x.sort(); x };
    let was = all(&p);
    // From the field of the page, which says nothing, then from New task, whose message has Undo.
    p.rt.update(|s, tx| tasks::add(s, "Buy paint", tx));
    p.wait(1.0);
    p.rt.update(|s, tx| sandstone::popup::name(s, Naming::Task(None, None), At::Key("search".into()), tx));
    p.frames(3);
    p.typed("Call the roofer").key(rune::Key::Enter);
    p.wait(1.0);
    assert_eq!(all(&p).len(), was.len() + 2);
    assert!(toast(&p).starts_with("Added to"), "{}", toast(&p));
    p.click("undo");
    p.wait(1.0);
    assert_eq!(all(&p).len(), was.len() + 1);
    later(&mut p);
    p.ctrl('z');
    p.wait(1.0);
    assert_eq!((all(&p), gone(&p, a)), (was.clone(), true), "{}", toast(&p));
    later(&mut p);
    p.ctrl('z').frames(2);
    assert!(!gone(&p, a));
    // It is out of the note on the disk too.
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    let note = p.rt.state.notes.iter().find(|h| h.title == "Tasks").map(|h| h.id);
    if let Some(n) = note { assert!(p.rt.state.saver.hand().load(n).iter().flatten().all(|b| b.0.text != "Buy paint" && b.0.text != "Call the roofer")) }
}

#[test]
fn a_task_that_got_other_words_since_stays() {
    use sandstone::apps::{Id, tasks};
    let mut p = open();
    on(&mut p, Id::Tasks);
    p.rt.update(|s, tx| tasks::add(s, "Buy paint", tx));
    p.wait(1.0);
    for t in p.rt.state.apps.tasks.all.iter_mut().filter(|t| t.data.text == "Buy paint") { t.data.text = "Buy white paint".into() }
    p.ctrl('z').frames(2);
    assert_eq!(toast(&p), "Nothing to undo");
}

#[test]
fn cards_and_events_that_were_added_go_again() {
    use sandstone::apps::{Id, calendar::{self, Whose}};
    let mut p = open();
    on(&mut p, Id::Kanban);
    let named = |p: &Page, n: &str| p.rt.state.notes.iter().filter(|h| h.title == n && h.trashed.is_none()).count();
    p.click("new0");
    p.wait(0.5);
    p.paste("Paint the hall\nOrder the lamps");
    p.wait(1.0);
    p.key(rune::Key::Escape);
    p.wait(1.0);
    assert_eq!((named(&p, "Paint the hall"), named(&p, "Order the lamps")), (1, 1));
    p.ctrl('z').frames(2);
    assert_eq!((named(&p, "Paint the hall"), named(&p, "Order the lamps")), (0, 0), "{}", toast(&p));
    let today = sandstone::when::today(p.rt.state.offset);
    p.rt.update(move |s, tx| calendar::add(s, "Dentist", today, None, Whose::Folder(None), tx));
    p.frames(2);
    assert_eq!(named(&p, "Dentist"), 1);
    p.ctrl('z').frames(2);
    assert_eq!((named(&p, "Dentist"), toast(&p)), (0, "Undone: Added \u{201c}Dentist\u{201d}"));
}

/// Opens the window that asks for a name, writes this and presses Return.
fn call(p: &mut Page, what: sandstone::popup::Naming, name: &str) {
    p.rt.update(move |s, tx| sandstone::popup::name(s, what, sandstone::popup::At::Key("search".into()), tx));
    p.frames(3);
    p.ctrl('a').typed(name).key(rune::Key::Enter);
    p.wait(0.5);
}

#[test]
fn names_of_canvases_and_spaces_go_back() {
    use sandstone::popup::Naming;
    let mut p = open();
    let a = trash(&mut p, "Talk at the school");
    later(&mut p);
    let was = "Ground floor".to_owned();
    let canvas = p.rt.state.add_canvas(&was, None, None).unwrap();
    let old = "Studio two".to_owned();
    let space = p.rt.state.add_space(&old);
    let names = |p: &Page| (p.rt.state.canvas(canvas).unwrap().name.clone(), p.rt.state.space_name(Some(space)).to_owned());
    call(&mut p, Naming::Canvas(canvas), "Streets");
    call(&mut p, Naming::Space(space), "Office");
    assert_eq!(names(&p), ("Streets".to_owned(), "Office".to_owned()));
    p.ctrl('z').frames(2);
    assert_eq!((names(&p), toast(&p)), (("Streets".to_owned(), old.clone()), "Undone: Renamed a space"));
    p.ctrl('z').frames(2);
    assert_eq!((names(&p), toast(&p)), ((was.clone(), old.clone()), "Undone: Renamed a canvas"));
    assert!(gone(&p, a));
    // The same name again is no step, and a name that somebody else gave it since stays.
    call(&mut p, Naming::Canvas(canvas), &was);
    call(&mut p, Naming::Space(space), "Office");
    p.rt.state.rename_space(space, "Atelier");
    p.ctrl('z').frames(2);
    assert_eq!((names(&p), gone(&p, a)), ((was, "Atelier".to_owned()), false));
}

#[test]
fn folders_projects_and_sections_that_were_added_go_again() {
    use sandstone::popup::Naming;
    let mut p = open();
    let space = p.rt.state.home();
    let count = |p: &Page| (p.rt.state.folders.len(), p.rt.state.sections.len());
    let was = count(&p);
    for (what, name, words) in [
        (Naming::New { parent: None, space, section: None }, "Garden", "the folder"),
        (Naming::NewProject(space), "New kitchen", "the project"),
        (Naming::NewSection(space), "Clients", "the section"),
    ] {
        call(&mut p, what, name);
        assert_ne!(count(&p), was, "{name}");
        p.ctrl('z').frames(3);
        assert_eq!((count(&p), toast(&p)), (was, format!("Undone: Added {words} \u{201c}{name}\u{201d}").as_str()));
        // It isn't brought back by pressing again.
        p.ctrl('z').frames(2);
        assert_eq!((count(&p), toast(&p)), (was, "Nothing to undo"), "{name}");
    }
}

#[test]
fn a_new_folder_with_something_in_it_stays() {
    use sandstone::popup::Naming;
    let mut p = open();
    let space = p.rt.state.home();
    call(&mut p, Naming::New { parent: None, space, section: None }, "Garden");
    let garden = p.rt.state.folders.iter().find(|f| f.name == "Garden").unwrap().id;
    let note = p.rt.state.notes.iter().find(|h| h.title == "Design brief").unwrap().id;
    p.rt.state.place(note, |h| h.folder = Some(garden));
    p.ctrl('z').frames(2);
    assert!(p.rt.state.folder(garden).is_some());
    assert_eq!((p.rt.state.note(note).unwrap().folder, toast(&p)), (Some(garden), "Nothing to undo"));
}
