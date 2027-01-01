//! Folders that are projects: the page about each, and the one with all of them.

mod common;

use common::*;
use rune::Key;
use sandstone::app::App;
use sandstone::apps::Page as Shown;
use sandstone::library::Scope;
use sandstone::phone::{self, Stop};
use sandstone::project::{self, Health, Thing};
use sandstone::store::Sqlite;
use sandstone::{sample, starter};

struct Dir(std::path::PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("sandstone-projects-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        Dir(d)
    }

    fn db(&self) -> std::path::PathBuf {
        self.0.join("notes.db")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn rect(p: &Page, key: &str) -> [f32; 4] {
    p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("{key} is not on screen")).rect
}

/// Four projects of somebody who plans weddings. Mila is a guest in the first.
fn weddings() -> Page {
    let mut p = Page::new(sample::app());
    p.rt = runtime(sample::work());
    p.rt.update(|s, _| sample::project(s));
    settle(&mut p);
    p
}

fn settle(p: &mut Page) {
    p.frames(3);
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
}

fn folder(p: &Page, name: &str) -> u64 {
    p.rt.state.folders.iter().find(|f| f.name == name).unwrap_or_else(|| panic!("no folder {name}")).id
}

fn open(p: &mut Page, name: &str) -> u64 {
    let id = folder(p, name);
    p.click(&format!("folder{id:x}"));
    settle(p);
    id
}

fn has(p: &Page, key: &str) -> bool {
    p.rt.elements().into_iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn task(p: &Page, words: &str) -> String {
    let t = p.rt.state.apps.tasks.all.iter().find(|t| t.data.text == words).unwrap_or_else(|| panic!("no task {words}"));
    format!("tick{:x}", t.data.id)
}

fn words(p: &Page, i: usize) -> &str {
    &p.rt.state.apps.tasks.all[i].data.text
}

#[test]
fn a_project_says_how_it_goes() {
    let mut p = weddings();
    let id = open(&mut p, "Mila and Jonas");
    assert_eq!(p.rt.state.apps.page, Shown::Project(id));
    assert!(has(&p, "list") && has(&p, "event3b6") && has(&p, "project-board") && has(&p, "file2"), "beside the list of its notes");
    let x = project::facts(&p.rt.state, id);
    let today = p.rt.state.wall().day();
    assert_eq!((x.due, x.end, x.open, x.late_all), (Some(today + 159), Some(today + 159), 5, 2));
    assert_eq!((x.done, x.left(today)), ((1, 9), "159 days to go".into()), "four cards but the day, and five tasks");
    assert_eq!(x.late.iter().map(|n| match n { Thing::Task(i) => words(&p, *i), Thing::Note(id) => p.rt.state.note(*id).unwrap().title.as_str() }).collect::<Vec<_>>(), ["Pay the florist\u{2019}s deposit"]);
    // What waits for the guest is there once, the late one on top.
    let [(7, waits)] = &x.waits[..] else { panic!("{:?}", x.waits) };
    assert_eq!(waits.iter().map(|i| words(&p, *i)).collect::<Vec<_>>(), ["Send the final guest list", "Choose peonies or ranunculus", "Who sits next to Aunt Vera?"]);
    let next: Vec<(i32, &str)> = x.next.iter().map(|(d, n)| (d - today, match n { Thing::Task(i) => words(&p, *i), Thing::Note(id) => p.rt.state.note(*id).unwrap().title.as_str() })).collect();
    assert_eq!(next, [(6, "Tasting with the caterer"), (12, "Book the minibus from the station"), (159, "The day")]);
    assert_eq!([0, 1, -1, 5, -3].map(|d| project::left(today + d, today)), ["Today", "Tomorrow", "Yesterday", "5 days to go", "3 days ago"]);
}

#[test]
fn what_is_done_there_is_done_in_the_notes() {
    let mut p = weddings();
    let id = open(&mut p, "Mila and Jonas");
    let k = task(&p, "Pay the florist\u{2019}s deposit");
    p.click(&k);
    settle(&mut p);
    assert_eq!(project::facts(&p.rt.state, id).late_all, 1);
    assert!(has(&p, &k), "it stays until the page is opened again");
    // A note opens from it, and one button leads back: the one over the note.
    p.click("event3b6");
    settle(&mut p);
    p.click("peek-whole");
    settle(&mut p);
    assert!(p.rt.state.notes_page() && p.rt.state.open.as_ref().is_some_and(|h| h.title == "The day"));
    assert!(!has(&p, "project-page"));
    p.click("way-back");
    settle(&mut p);
    assert_eq!(p.rt.state.apps.page, Shown::Project(id));
    assert!(!has(&p, &k));
    // One from the list too.
    p.click("n3b8");
    settle(&mut p);
    assert!(p.rt.state.in_notes() && p.rt.state.open.as_ref().is_some_and(|h| h.title == "Flowers"));
    // Then it is the flag over the list.
    assert!(!has(&p, "way-back"));
    p.click("project-page");
    settle(&mut p);
    assert_eq!(p.rt.state.apps.page, Shown::Project(id));
}

#[test]
fn an_empty_folder_becomes_a_project_with_one_press() {
    let mut p = Page::new(sample::app());
    p.rt.update(|s, _| { let id = s.add_folder("New website", None); s.go(Scope::Folder(id)); });
    p.frames(3);
    let id = folder(&p, "New website");
    assert!(has(&p, "empty-new") && has(&p, "empty-project"));
    p.click("empty-project");
    settle(&mut p);
    assert_eq!(p.rt.state.apps.page, Shown::Project(id), "its page opens");
    // It says what to begin with. The rest comes with the first thing in it.
    for k in ["project-due", "project-task", "project-card", "project-event", "project-note"] { assert!(has(&p, k), "{k}") }
    for k in ["careful", "stuck", "project-update"] { assert!(!has(&p, k), "{k}") }
    p.click("project-task");
    p.frames(3);
    p.typed("Choose a name").key(Key::Enter);
    settle(&mut p);
    assert_eq!(p.rt.state.apps.page, Shown::Project(id));
    for k in ["project-due", "project-task", "careful", "stuck", "project-update"] { assert!(has(&p, k), "{k}") }
    // It is one already, and the button is gone. A folder with a note in it has none either.
    assert!(!has(&p, "empty-project"));
    p.rt.update(|s, tx| { let id = s.add_folder("Recipes", None); s.go(Scope::Folder(id)); s.new_note(tx); });
    settle(&mut p);
    p.typed("Bread");
    settle(&mut p);
    assert!(!has(&p, "empty-project"));
}

#[test]
fn on_a_phone_a_new_project_opens_on_its_page() {
    let mut p = Page::new(sample::app());
    let mut rt = sized(sample::work(), (390.0, 844.0));
    rt.update(|s, _| { phone::begin(s); let id = s.add_folder("New website", None); s.go(Scope::Folder(id)); });
    p.rt = rt;
    p.wait(0.8);
    let id = folder(&p, "New website");
    p.click("empty-project");
    p.wait(0.8);
    settle(&mut p);
    assert_eq!(p.rt.state.trail.here(), Stop::App(Shown::Project(id)));
    assert!(has(&p, "project-due") && has(&p, "project-note"));
    p.rt.update(|s, tx| { phone::back(s, tx); });
    p.wait(0.8);
    assert_eq!(p.rt.state.trail.here(), Stop::List(Scope::Folder(id)), "its notes are one step back");
}

#[test]
fn one_word_about_it_is_kept() {
    let dir = Dir::new("project");
    let mut p = Page::new(sample::app());
    p.rt = runtime(App::new(Box::new(Sqlite::open(&dir.db()).unwrap())));
    p.rt.update(|s, _| { s.welcome = false; let id = s.add_folder("Boat", None); s.go(Scope::Folder(id)); });
    p.frames(3);
    let id = folder(&p, "Boat");
    // From its menu, and it is shown at once.
    p.click("folder-menu");
    p.frames(3);
    p.click("m-project");
    settle(&mut p);
    assert_eq!(p.rt.state.apps.page, Shown::Project(id));
    let said = |p: &Page| p.rt.state.folder(id).unwrap().project;
    assert_eq!(said(&p), Some(Health::Unsaid));
    p.click("project-task");
    p.frames(3);
    p.typed("Paint it").key(Key::Enter);
    settle(&mut p);
    p.click("careful");
    assert_eq!(said(&p), Some(Health::Careful));
    p.click("careful");
    assert_eq!(said(&p), Some(Health::Unsaid), "pressed again it says nothing");
    p.click("stuck");
    settle(&mut p);
    p.rt = runtime(App::new(Box::new(Sqlite::open(&dir.db()).unwrap())));
    p.frames(3);
    assert_eq!(said(&p), Some(Health::Stuck));
    // Only notes again, and the page goes with it.
    p.rt.update(move |s, _| s.go(Scope::Folder(id)));
    p.frames(3);
    p.click("folder-menu");
    p.frames(3);
    p.click("m-project");
    settle(&mut p);
    assert_eq!((said(&p), p.rt.state.apps.page), (None, Shown::Notes));
    assert!(has(&p, "side-projects"), "the way to begin one stays");
}

#[test]
fn all_of_them_the_next_to_end_on_top() {
    let mut p = weddings();
    p.click("side-projects");
    settle(&mut p);
    assert_eq!(p.rt.state.apps.page, Shown::Projects);
    let names = ["Oak Hill summer party", "Mila and Jonas", "Eva and Luka", "Sara and Tom"];
    let y: Vec<f32> = names.iter().map(|n| rect(&p, &format!("project{:x}", folder(&p, n)))[1]).collect();
    assert!(y.windows(2).all(|w| w[0] < w[1]), "what is over comes last: {y:?}");
    let id = folder(&p, "Eva and Luka");
    p.click(&format!("project{id:x}"));
    settle(&mut p);
    assert_eq!((p.rt.state.apps.page, p.rt.state.scope), (Shown::Project(id), Scope::Folder(id)));
    p.key(Key::Escape);
    p.typed("gj");
    settle(&mut p);
    assert_eq!(p.rt.state.apps.page, Shown::Projects, "G J from anywhere");
    // One that is deleted isn't there any more, and its page isn't either.
    p.rt.update(move |s, tx| { s.go(Scope::Folder(id)); s.remove_folders(&[id], true, tx); });
    settle(&mut p);
    assert!(p.rt.state.in_notes());
}

#[test]
fn on_a_phone_it_is_above_the_notes() {
    let mut p = weddings();
    let mut rt = sized(sample::work(), (390.0, 844.0));
    rt.update(|s, _| { sample::project(s); phone::begin(s); });
    p.rt = rt;
    p.wait(0.8);
    let id = folder(&p, "Mila and Jonas");
    p.rt.update(move |s, _| s.go(Scope::Folder(id)));
    p.wait(0.8);
    settle(&mut p);
    assert_eq!(p.rt.state.trail.here(), Stop::List(Scope::Folder(id)), "its notes, as with any folder");
    p.click("project-open");
    p.wait(0.8);
    settle(&mut p);
    assert_eq!(p.rt.state.trail.here(), Stop::App(Shown::Project(id)));
    let r = rect(&p, "event3b7");
    assert!(r[0] >= 0.0 && r[0] + r[2] <= 390.0, "{r:?}");
    p.click("event3b7");
    p.wait(0.8);
    settle(&mut p);
    // It slides up over the project, and the way back closes it first.
    assert!(p.rt.state.chosen() == Some(0x3b7) && p.rt.state.peek.is_some());
    p.rt.update(|s, tx| { phone::back(s, tx); });
    p.wait(0.8);
    assert!(p.rt.state.peek.is_none());
    assert_eq!(p.rt.state.trail.here(), Stop::App(Shown::Project(id)));
    for to in [Stop::List(Scope::Folder(id)), Stop::Home] {
        p.rt.update(|s, tx| { phone::back(s, tx); });
        p.wait(0.8);
        assert_eq!(p.rt.state.trail.here(), to);
    }
}

#[test]
fn the_next_one_is_a_project_too() {
    let mut p = weddings();
    let id = open(&mut p, "Mila and Jonas");
    p.rt.update(move |s, tx| starter::open(s, id, tx));
    p.frames(3);
    p.typed("Iva and Petar");
    p.key(Key::Enter);
    settle(&mut p);
    let new = folder(&p, "Iva and Petar");
    assert_eq!(p.rt.state.apps.page, Shown::Project(new));
    assert_eq!(p.rt.state.folder(new).unwrap().project, Some(Health::Unsaid), "how the old one goes says nothing about it");
}

#[test]
fn a_project_is_worked_on_from_its_page() {
    let mut p = weddings();
    let id = open(&mut p, "Eva and Luka");
    let (space, count) = (p.rt.state.folder(id).unwrap().space, p.rt.state.notes_in(Some(id)).count());
    // A task goes among those of the project, and the page has it at once.
    p.click("project-task");
    p.frames(3);
    p.typed("Taste the cake");
    p.click("make");
    settle(&mut p);
    settle(&mut p);
    let k = p.rt.state.apps.tasks.all.iter().find(|t| t.data.text == "Taste the cake").expect("the task").note;
    assert_eq!(p.rt.state.note(k).map(|h| (h.folder, h.space)), Some((Some(id), space)));
    assert!(has(&p, &task(&p, "Taste the cake")), "without a day it is on the page too");
    assert_eq!((p.rt.state.apps.page, project::facts(&p.rt.state, id).free.len()), (Shown::Project(id), 1));
    // An event.
    p.click("project-event");
    p.frames(3);
    p.typed("Rehearsal tomorrow at 18:00");
    p.click("make");
    settle(&mut p);
    let e = p.rt.state.notes.iter().find(|h| h.title == "Rehearsal").expect("the event").clone();
    assert_eq!((e.folder, e.date.map(|d| (d.day, d.minute))), (Some(id), Some((i64::from(p.rt.state.wall().day()) + 1, Some(1080)))));
    assert!(has(&p, &format!("event{:x}", e.id)));
    // A card, which is written over the page.
    p.click("project-card");
    settle(&mut p);
    p.typed("Invitations");
    p.click("peek-close");
    settle(&mut p);
    let c = p.rt.state.notes.iter().find(|h| h.title == "Invitations").expect("the card").clone();
    assert_eq!((c.folder, p.rt.state.column(&c).map(|c| c.id.clone())), (Some(id), Some(p.rt.state.columns(Some(id))[0].id.clone())));
    assert_eq!((p.rt.state.apps.page, p.rt.state.notes_in(Some(id)).count()), (Shown::Project(id), count + 3));
}

#[test]
fn a_card_past_its_due_date_is_late_in_its_project() {
    let mut p = weddings();
    let id = open(&mut p, "Eva and Luka");
    let today = i64::from(p.rt.state.wall().day());
    let first = p.rt.state.columns(Some(id))[0].id.clone();
    let done = p.rt.state.columns(Some(id)).iter().find(|c| c.stage == sandstone::stage::Stage::Done).unwrap().id.clone();
    assert_eq!(project::facts(&p.rt.state, id).late_all, 0);
    let space = p.rt.state.folder(id).unwrap().space;
    p.rt.update(move |s, tx| { s.note_at((space, Some(id)), |h| (h.status, h.date) = (Some(first), Some(sandstone::when::Date { day: today - 2, minute: None })), tx); });
    settle(&mut p);
    p.typed("Send the menu");
    p.click("peek-close");
    settle(&mut p);
    let n = p.rt.state.notes.iter().find(|h| h.title == "Send the menu").unwrap().id;
    let x = project::facts(&p.rt.state, id);
    assert_eq!((x.late_all, x.late), (1, vec![Thing::Note(n)]));
    let says = |p: &Page, w: &str| p.rt.elements().iter().any(|e| e.text.as_deref() == Some(w) && !e.exiting);
    assert!(says(&p, "2 days late"));
    // Done, it isn't late any more, and it isn't what comes next either.
    p.rt.update(move |s, _| { s.place(n, |h| h.status = Some(done)); });
    settle(&mut p);
    let x = project::facts(&p.rt.state, id);
    assert!(x.late_all == 0 && x.next.iter().all(|t| t.1 != Thing::Note(n)) && !says(&p, "2 days late"));
}

#[test]
fn a_new_project_from_the_page_and_from_the_search() {
    let mut p = Page::new(sample::app());
    p.frames(3);
    // The page is there before there is any, and says what one is.
    p.click("side-projects");
    settle(&mut p);
    assert_eq!(p.rt.state.projects().count(), 0);
    let says = |p: &Page, w: &str| p.rt.elements().iter().any(|e| e.text.as_deref() == Some(w));
    assert!(says(&p, "No projects yet") && has(&p, "project-template"));
    p.click("new-project");
    p.frames(3);
    p.typed("Kitchen");
    p.click("make");
    settle(&mut p);
    let id = folder(&p, "Kitchen");
    assert!(p.rt.state.is_project(id) && p.rt.state.apps.page == Shown::Project(id));
    assert!(sandstone::actions::get("projects_create").is_some_and(|a| sandstone::actions::here(&p.rt.state).any(|b| *a == *b)));
    for (key, what) in [("task_create", "New task"), ("event_create", "New event"), ("projects_create", "New project")] {
        p.rt.update(move |s, tx| { (sandstone::actions::get(key).unwrap().run)(s, tx); });
        p.frames(3);
        assert!(p.rt.elements().iter().any(|e| e.label.as_deref() == Some(what) && !e.exiting), "{what}");
        p.key(Key::Escape);
        p.frames(3);
    }
}

fn says(p: &Page, w: &str) -> bool {
    p.rt.elements().iter().any(|e| e.text.as_deref() == Some(w) && !e.exiting)
}

#[test]
fn a_project_has_a_due_date() {
    let dir = Dir::new("due");
    let mut p = Page::new(sample::app());
    p.rt = runtime(App::new(Box::new(Sqlite::open(&dir.0.join("notes.db")).unwrap())));
    settle(&mut p);
    let id = p.rt.state.add_folder_to("New website", None, None);
    p.rt.update(move |s, _| { s.change_folder(id, |f| f.project = Some(Health::Unsaid)); s.go(Scope::Folder(id)) });
    settle(&mut p);
    let today = p.rt.state.wall().day();
    assert!(says(&p, "Set a due date"));
    p.click("project-due");
    p.frames(3);
    p.typed("in 5 days");
    settle(&mut p);
    assert_eq!(p.rt.state.folder(id).unwrap().due, Some(today + 5));
    assert!(says(&p, "5 days to go"));
    p.key(Key::Escape);
    settle(&mut p);
    // Another day is pressed in the same window.
    p.click("project-due");
    p.frames(3);
    p.click(&format!("day{}", today + 1));
    settle(&mut p);
    p.key(Key::Escape);
    assert_eq!(p.rt.state.folder(id).unwrap().due, Some(today + 1));
    assert!(says(&p, "Tomorrow"));
    // It is there after a restart, also in the list of all.
    drop(p);
    let mut p = Page::new(sample::app());
    p.rt = runtime(App::new(Box::new(Sqlite::open(&dir.0.join("notes.db")).unwrap())));
    settle(&mut p);
    assert_eq!(p.rt.state.folder(id).unwrap().due, Some(today + 1));
    p.click("side-projects");
    settle(&mut p);
    assert!(says(&p, "Due tomorrow"));
    // It is late only while there is something to do.
    p.rt.update(move |s, _| { s.change_folder(id, |f| f.due = Some(today - 2)) });
    settle(&mut p);
    assert!(says(&p, "Due 2 days ago"));
    p.rt.update(move |s, tx| sandstone::apps::tasks::add_from(s, "Buy the domain", Some(id), None, tx));
    settle(&mut p);
    settle(&mut p);
    let x = project::facts(&p.rt.state, id);
    assert_eq!((x.done, x.is_late(today), x.left(today)), ((0, 1), true, "2 days late".into()));
    // And gone when somebody takes it away.
    p.rt.update(move |s, _| s.go(Scope::Folder(id)));
    settle(&mut p);
    assert!(says(&p, "0 of 1 done"));
    p.click("project-due");
    p.frames(3);
    p.click("no-date");
    settle(&mut p);
    assert!(p.rt.state.folder(id).unwrap().due.is_none() && says(&p, "Set a due date"));
}

#[test]
fn somebody_writes_how_it_goes() {
    let mut p = weddings();
    let id = open(&mut p, "Eva and Luka");
    let count = p.rt.state.notes_in(Some(id)).count();
    assert!(!says(&p, "Latest update"));
    p.click("project-update");
    p.frames(3);
    p.typed("The vineyard is free that weekend");
    // Closed by mistake, the words are still there.
    p.key(Key::Escape);
    settle(&mut p);
    p.click("project-update");
    p.frames(3);
    // Choosing how it goes leaves the cursor in the words, at their end.
    p.click("say-careful");
    p.typed(".");
    p.click("update-go");
    settle(&mut p);
    assert!(p.rt.state.over.is_none());
    let f = p.rt.state.folder(id).unwrap();
    assert_eq!(f.project, Some(Health::Careful), "the project says the same");
    let all = sandstone::updates::of(&p.rt.state, id);
    assert_eq!((all.len(), all[0].0.preview.as_str(), all[0].1.health, all[0].1.by), (1, "The vineyard is free that weekend.", Health::Careful, 1));
    assert_eq!(p.rt.state.notes_in(Some(id)).count(), count + 1);
    assert!(says(&p, "Latest update") && says(&p, "The vineyard is free that weekend."));
    let note = all[0].0.id;
    // It opens over the page, where it can be commented on.
    p.click(&format!("update{note:x}"));
    settle(&mut p);
    assert!(p.rt.state.peek.is_some() && p.rt.state.apps.page == Shown::Project(id));
    p.click("peek-close");
    settle(&mut p);
    // A second one is the latest, and the first one is a press away. Their times are in seconds.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    p.click("project-update");
    p.frames(3);
    assert_eq!(p.rt.state.apps.projects_draft(), "", "the next one begins empty");
    p.typed("Booked");
    p.press(Key::Enter, rune::Mods { cmd: true, ..rune::Mods::NONE });
    settle(&mut p);
    // The list of notes has both, the page only the last.
    assert!(says(&p, "Booked"), "Cmd and Enter posts it");
    assert!(!has(&p, &format!("update{note:x}")));
    p.click("all-updates");
    settle(&mut p);
    assert!(says(&p, "Booked") && has(&p, &format!("update{note:x}")));
}

/// A project looked like any other folder.
#[test]
fn a_project_is_told_from_a_folder() {
    let p = weddings();
    let s = &p.rt.state;
    let icon = |x: &sandstone::store::Folder| s.folder_icon(x.id).name;
    assert!(s.folders.iter().any(|f| f.project.is_some()) && s.folders.iter().any(|f| f.project.is_none() && !f.templates));
    for f in s.folders.iter().filter(|f| !f.templates && !s.is_private_folder(f)) { assert_eq!(icon(f), if f.project.is_some() { "flag" } else { "folder" }, "{}", f.name) }
}
