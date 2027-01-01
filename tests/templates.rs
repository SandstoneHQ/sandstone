//! Starting notes and projects from templates, and saving templates.

mod common;

use common::*;
use sandstone::apps::Page as Shown;
use sandstone::doc::{Data, Kind};
use sandstone::library::Scope;
use sandstone::over::Over;
use sandstone::plan::Plan;
use sandstone::project::Health;
use sandstone::templates::{self, Pick, READY};
use sandstone::{apps, sample, when};

fn work() -> Page {
    let mut p = Page::new(sample::work());
    settle(&mut p);
    p
}

fn settle(p: &mut Page) {
    p.frames(3);
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
}

fn blocks(p: &Page, id: u64) -> Vec<Data> {
    p.rt.state.saver.hand().load(id).unwrap().into_iter().map(|x| x.0).collect()
}

fn plan(d: &Data) -> Option<Plan> {
    match d.kind { Kind::Todo { plan, .. } => Some(plan), _ => None }
}

fn note(p: &Page, title: &str) -> u64 {
    p.rt.state.notes.iter().find(|h| h.title == title && h.trashed.is_none() && !p.rt.state.is_template(h.folder)).unwrap_or_else(|| panic!("no note {title}")).id
}

fn has(p: &Page, key: &str) -> bool {
    p.rt.find(key).is_some()
}

/// A folder with a brief, a card, an event and an update, due in 40 days.
fn project(p: &mut Page) -> u64 {
    p.rt.update(|s, _| {
        let t = s.wall().day();
        let id = s.add_folder("Spring fair", None);
        s.change_folder(id, |f| (f.project, f.due) = (Some(Health::Careful), Some(t + 40)));
        for (name, day, card, said) in [("Spring fair plan", None, false, false), ("Rent tents", Some(t + 10), true, false), ("Opening", Some(t + 40), false, false), ("It goes well", None, false, true)] {
            let written = sandstone::doc::Doc::new(vec![Data::new(Kind::Title, name), Data::new(Kind::Todo { level: 0, done: name.contains("plan"), plan: Plan { day: Some(t + 20), ..Plan::NONE } }, "Ask the city")]).take_changes();
            let head = sandstone::store::Head { id: sandstone::doc::new_id(), title: name.into(), created: when::now(), edited: when::now(), folder: Some(id), date: day.map(|d| when::Date { day: i64::from(d), minute: None }),
                status: card.then(|| s.columns(Some(id))[1].id.clone()), update: said.then(|| sandstone::project::Update { health: Health::Careful, by: 0, at: when::now() }), ..Default::default() };
            s.notes.push(head.clone());
            s.saver.save(sandstone::store::Save { head, changes: written });
        }
        s.relist();
    });
    settle(p);
    p.rt.state.folders.iter().find(|f| f.name == "Spring fair").unwrap().id
}

#[test]
fn every_ready_made_one_can_be_read() {
    assert_eq!(READY.len(), 16);
    assert_eq!(READY.iter().filter(|r| r.days.is_some()).count(), 6);
    for r in READY.iter() {
        assert!(!r.name.is_empty() && r.about.len() < 70, "{}: {}", r.key, r.about);
        assert!(r.about.is_ascii() || !r.about.contains(['\u{2014}', '\u{2013}']), "{}", r.about);
        assert!(READY.iter().filter(|x| x.name == r.name).count() == 1);
        if r.days.is_none() {
            let all = r.note();
            assert!(all[0].kind == Kind::Title && all[0].text == r.name && all.len() > 5, "{}", r.key);
            assert!(all.iter().all(|d| !d.text.contains(" | ") && !d.text.contains("**")), "{}", r.key);
            continue;
        }
        let x = r.project(20_000);
        let (first, last) = (20_000, 20_000 + r.days.unwrap());
        let mut days = 0;
        for (h, b) in x.parts.iter().filter_map(|p| p.note.as_ref()) {
            assert!(!h.title.contains(['|', ':']), "{}: {}", r.key, h.title);
            for (d, _) in b { assert!(!d.text.contains(" | "), "{}: {}", r.key, d.text) }
            for d in b.iter().filter_map(|(d, _)| plan(d)?.day).chain(h.date.map(|d| d.day as i32)) {
                assert!((first..=last).contains(&d), "{}: {} is not in the time it takes", r.key, h.title);
                days += 1;
            }
        }
        assert!(days > 5 && x.parts.len() > 3, "{}", r.key);
    }
}

#[test]
fn an_empty_note_becomes_one_from_a_template() {
    let mut p = work();
    p.rt.update(|s, tx| { s.go(Scope::Inbox); s.new_note(tx) });
    p.frames(3);
    let (id, n) = (p.rt.state.open.as_ref().unwrap().id, p.rt.state.notes.len());
    p.click("note-template");
    p.frames(3);
    p.click("template-decision");
    p.frames(2);
    p.click("template-go");
    p.frames(3);
    let s = &p.rt.state;
    assert!(s.over.is_none() && s.open.as_ref().unwrap().id == id && s.notes.len() == n, "it is the same note");
    assert_eq!(s.doc.blocks()[0].edit.text, "Decision");
    assert!(s.doc.blocks().iter().any(|b| b.kind == Kind::Heading && b.edit.text == "Why"));
    assert!(!has(&p, "note-template"), "it isn't offered any more");
    // The name is ready to be typed over.
    p.typed("Paper or cloth");
    settle(&mut p);
    assert_eq!(p.rt.state.open.as_ref().unwrap().title, "Paper or cloth");
    p.ctrl('z');
    p.ctrl('z');
    p.frames(2);
    assert!(p.rt.state.doc.is_empty(), "undo empties it again: {:?}", p.rt.state.doc.blocks().iter().map(|b| b.edit.text.clone()).collect::<Vec<_>>());
}

#[test]
fn a_slash_puts_a_template_into_what_is_written() {
    let mut p = work();
    p.rt.update(|s, tx| { s.go(Scope::Inbox); s.new_note(tx) });
    p.frames(2);
    p.typed("Tuesday");
    p.key(rune::Key::Enter);
    p.typed("Before");
    p.key(rune::Key::Enter);
    p.typed("/templ");
    p.frames(2);
    p.key(rune::Key::Enter);
    p.frames(3);
    assert!(matches!(p.rt.state.over, Some(Over::Templates(_))));
    p.click("template-meeting");
    p.click("template-go");
    p.frames(3);
    let all: Vec<String> = p.rt.state.doc.blocks().iter().map(|b| b.edit.text.clone()).collect();
    assert_eq!((all[0].as_str(), all[1].as_str()), ("Tuesday", "Before"));
    assert!(all.iter().any(|x| x == "Decided") && all.iter().all(|x| !x.contains("/templ") && x != "Meeting notes"), "{all:?}");
}

#[test]
fn a_ready_made_project_gets_its_days_from_the_due_date() {
    let mut p = work();
    let t = p.rt.state.wall().day();
    p.rt.update(|s, tx| { s.visit(Shown::Projects, tx) });
    p.frames(3);
    p.click("project-template");
    p.frames(3);
    p.click("template-website");
    p.click("template-name");
    p.typed("Bakery site");
    p.rt.update(|s, _| if let Some(Over::Templates(w)) = &mut s.over { w.starter.as_mut().unwrap().day = sandstone::ui::typing("in 100 days") });
    p.frames(2);
    p.click("template-go");
    settle(&mut p);
    let s = &p.rt.state;
    let f = s.folders.iter().find(|f| f.name == "Bakery site").expect("the project");
    assert!(s.is_project(f.id) && !f.templates);
    assert_eq!(f.due, Some(t + 100));
    let of = |n: &str| s.notes.iter().find(|h| h.folder == Some(f.id) && h.title == n).unwrap_or_else(|| panic!("no {n}"));
    assert_eq!(of("The site goes live").date.unwrap().day, i64::from(t + 100));
    let card = of("Build the pages");
    assert_eq!((card.date.unwrap().day, card.status.clone()), (i64::from(t + 86), Some(s.columns(Some(f.id))[0].id.clone())));
    let plans: Vec<i32> = blocks(&p, of("Plan").id).iter().filter_map(|d| plan(d)?.day).collect();
    assert_eq!(plans, [t + 58, t + 60, t + 62]);
    // Undo takes all of it back.
    let id = f.id;
    p.click("undo");
    p.frames(3);
    assert!(p.rt.state.folder(id).is_none());
}

#[test]
fn a_day_that_cant_be_read_starts_nothing_and_none_gives_none() {
    let mut p = work();
    p.rt.update(|s, tx| { templates::open(s, true, tx); templates::pick(s, Pick::Ready("move"), tx) });
    let day = |p: &mut Page, x: &str| { let x = x.to_owned(); p.rt.update(move |s, _| if let Some(Over::Templates(w)) = &mut s.over { w.starter.as_mut().unwrap().day = rune::TextEdit::new(&x) }); p.frames(2) };
    let n = p.rt.state.folders.len();
    day(&mut p, "whenever");
    p.click("template-go");
    p.frames(2);
    assert!(p.rt.state.over.is_some() && p.rt.state.folders.len() == n);
    day(&mut p, "");
    p.click("template-go");
    settle(&mut p);
    let s = &p.rt.state;
    let f = s.folders.iter().find(|f| f.name == "Moving house").unwrap();
    assert_eq!((f.due, s.notes.iter().filter(|h| h.folder == Some(f.id)).filter_map(|h| h.date).count()), (None, 0));
    let id = s.notes.iter().find(|h| h.folder == Some(f.id) && h.title == "Before the move").unwrap().id;
    assert!(blocks(&p, id).iter().filter_map(plan).all(|p| p.day.is_none()));
}

#[test]
fn a_saved_project_stays_out_of_tasks_calendar_boards_and_all_notes() {
    let mut p = work();
    let id = project(&mut p);
    let t = p.rt.state.wall().day();
    let count = |p: &mut Page| {
        p.rt.update(|s, _| { s.go(Scope::All); s.ask_tasks() });
        settle(p);
        let s = &p.rt.state;
        let on = apps::calendar::dated(s, None, &Default::default(), &(i64::from(t) - 400..=i64::from(t) + 400)).values().map(Vec::len).sum::<usize>();
        (s.apps.tasks.all.len(), on, apps::kanban::board(s, None).lanes.iter().map(|l| l.cards.len()).sum::<usize>(), s.projects().count(), s.listed, s.notes_in(None).count())
    };
    let was = count(&mut p);
    let n = p.rt.state.notes.len();
    p.rt.update(move |s, tx| templates::save_folder(s, id, tx));
    assert_eq!(count(&mut p), was);
    let s = &p.rt.state;
    assert_eq!(s.notes.len(), n + 3, "all but the update");
    let of = s.folders.iter().find(|f| f.templates).expect("the folder for them");
    assert_eq!((of.name.as_str(), of.parent), ("Templates", None));
    let made = s.folders.iter().find(|f| f.parent == Some(of.id)).unwrap();
    assert_eq!((made.name.as_str(), made.due, s.is_project(made.id)), ("Spring fair", Some(t + 40), false));
    let brief = s.notes.iter().find(|h| h.folder == Some(made.id) && h.title == "Spring fair plan").unwrap().id;
    let Kind::Todo { done, .. } = blocks(&p, brief)[1].kind else { panic!() };
    assert!(!done, "nobody has done it");
    // Its own page has them, and the search finds them.
    let (made, of) = (made.id, of.id);
    assert_eq!(p.rt.state.notes_in(Some(made)).count(), 3);
    // Moved out of there it is like any other.
    p.rt.update(move |s, _| { s.change_folder(made, |f| f.parent = None); s.relist() });
    let now = count(&mut p);
    assert_eq!((now.0, now.3, now.4), (was.0 + 3, was.3 + 1, was.4 + 3));
    assert!(p.rt.state.folder(of).is_some());
    // And used, it begins again at the days of the new one.
    p.rt.update(move |s, tx| { s.change_folder(made, |f| f.parent = Some(of)); templates::from_folder(s, made, tx) });
    p.frames(3);
    p.click("template-name");
    p.typed("Autumn fair");
    p.rt.update(|s, _| if let Some(Over::Templates(w)) = &mut s.over { w.starter.as_mut().unwrap().day = sandstone::ui::typing("in 200 days") });
    p.frames(2);
    p.click("template-go");
    settle(&mut p);
    let s = &p.rt.state;
    let f = s.folders.iter().find(|f| f.name == "Autumn fair").unwrap();
    assert!(s.is_project(f.id) && f.due == Some(t + 200) && f.parent.is_none());
    let day = |n: &str| s.notes.iter().find(|h| h.folder == Some(f.id) && h.title == n).unwrap().date.unwrap().day;
    assert_eq!((day("Rent tents"), day("Opening")), (i64::from(t + 170), i64::from(t + 200)));
    assert!(s.notes.iter().any(|h| h.folder == Some(f.id) && h.title == "Autumn fair plan"), "it has the new name where the old one was");
}

#[test]
fn a_note_is_saved_as_a_template_and_used() {
    let mut p = work();
    let id = note(&p, "Design brief");
    p.rt.update(move |s, tx| { s.read_note(id, tx); templates::save_note(s, id, tx) });
    settle(&mut p);
    let s = &p.rt.state;
    let made = s.notes.iter().find(|h| s.is_note_template(h)).unwrap().clone();
    assert_eq!((made.title.as_str(), made.space, s.open.as_ref().unwrap().id), ("Design brief", s.note(id).unwrap().space, id));
    assert!(blocks(&p, made.id).iter().all(|d| !matches!(d.kind, Kind::Todo { done: true, .. }) && plan(d).is_none_or(|p| p.day.is_none())));
    // The template says that it is one, and a new note comes from it.
    let t = made.id;
    p.rt.update(move |s, tx| { s.go(Scope::Folder(made.folder.unwrap())); s.read_note(t, tx) });
    settle(&mut p);
    p.click("template-use");
    settle(&mut p);
    let s = &p.rt.state;
    let new = s.open.as_ref().unwrap();
    assert!(new.id != t && new.id != id && new.title == "Design brief" && !s.is_template(new.folder));
    assert!(new.tags.iter().all(|x| made.tags.contains(x)) && new.tags.len() == made.tags.len());
    assert!(!has(&p, "template-use"));
    assert_eq!(blocks(&p, new.id).len(), blocks(&p, t).len());
    // It is in the window under Yours.
    p.rt.update(|s, tx| templates::open(s, false, tx));
    p.frames(2);
    assert!(has(&p, &format!("template-{t:x}")));
    assert!(matches!(&p.rt.state.over, Some(Over::Templates(w)) if w.pick == Pick::Note(t)));
}

#[test]
fn saving_the_first_one_can_be_undone_and_a_folder_of_templates_is_kept() {
    let mut p = work();
    let id = note(&p, "Design brief");
    p.rt.update(move |s, tx| templates::save_note(s, id, tx));
    settle(&mut p);
    p.click("undo");
    p.frames(3);
    assert!(p.rt.state.folders.iter().all(|f| !f.templates), "the folder made for it goes too");
    // From another app somebody came with a folder of that name.
    let space = p.rt.state.note(id).unwrap().space;
    p.rt.update(move |s, tx| {
        s.add_folder_to("templates", None, space);
        templates::save_note(s, id, tx);
    });
    settle(&mut p);
    let of: Vec<_> = p.rt.state.folders.iter().filter(|f| f.templates).map(|f| f.name.clone()).collect();
    assert_eq!(of, ["templates"]);
    p.click("undo");
    p.frames(3);
    assert_eq!(p.rt.state.folders.iter().filter(|f| f.templates).count(), 1, "that one stays");
    assert!(p.rt.state.notes.iter().all(|h| !p.rt.state.is_note_template(h)));
}

#[test]
fn on_a_phone_the_list_leads_to_one_and_back() {
    let mut p = work();
    p.rt = sized(sample::work(), (390.0, 844.0));
    p.rt.state.phone.set(true);
    p.frames(3);
    p.rt.update(|s, tx| templates::open(s, false, tx));
    p.frames(3);
    assert!(has(&p, "template-list") && !has(&p, "template-go"));
    p.click("template-trip");
    p.frames(3);
    assert!(has(&p, "template-go") && !has(&p, "template-list"));
    p.click("templates-back");
    p.frames(3);
    p.click("templates-projects");
    p.frames(3);
    p.click("template-event");
    p.frames(3);
    p.click("template-go");
    settle(&mut p);
    assert!(matches!(p.rt.state.apps.page, Shown::Project(_)));
    assert!(p.rt.state.folders.iter().any(|f| f.name == "Event"));
}
