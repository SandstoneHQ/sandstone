//! What others did since somebody looked, on all of their devices, with the real server.
mod common;
#[path = "common/server.rs"]
mod server;

use std::time::Duration;

use common::*;
use rune::Key;
use sandstone::app::App;
use sandstone::doc::{Data, Kind};
use sandstone::store::Sqlite;
use sandstone::{news, remarks, sync};
use server::*;

fn with(titles: &[&str]) -> App {
    let notes = titles.iter().map(|t| vec![Data::new(Kind::Title, *t), text("one"), text("two"), text("three")]).collect();
    App::new(Box::new(filled(Sqlite::in_memory().unwrap(), notes)))
}

fn there(d: &Device, key: &str) -> bool {
    d.p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn named(d: &Device, title: &str) -> u64 {
    d.app().notes.iter().find(|h| h.title == title).unwrap_or_else(|| panic!("no {title}")).id
}

fn is_new(d: &Device, note: u64) -> bool {
    d.app().news.fresh.contains_key(&note)
}

/// The lines with a mark beside them.
fn marked(d: &Device) -> Vec<String> {
    let s = d.app();
    (0..s.doc.len()).filter(|i| news::beside(s, s.theme(), *i).is_some()).map(|i| s.doc.blocks()[i].edit.text.clone()).collect()
}

fn write(d: &mut Device, note: u64, line: usize, words: &str) {
    d.p.rt.state.open_note(note);
    until(&mut [d], "it is open", |d| d[0].app().open.as_ref().is_some_and(|h| h.id == note) && d[0].app().doc.len() > line);
    let (x, y) = d.p.point(line, 1);
    d.p.rt.pointer_down(x, y);
    d.p.rt.pointer_up(x, y);
    d.p.frames(2);
    d.p.key(Key::End).typed(words);
    let other = d.app().notes.iter().find(|h| h.id != note).unwrap().id;
    d.p.rt.state.open_note(other);
    // Times are in seconds, so what comes next is later.
    std::thread::sleep(Duration::from_millis(1100));
}

/// Opens a note and waits until it is there. It is read beside everything else, so on a busy computer that takes a while.
fn look(d: &mut Device, note: u64) {
    d.p.rt.state.open_note(note);
    until(&mut [&mut *d], "it is on the screen", |d| news::on_screen(d[0].app()) == Some(note));
    d.p.wait(0.3);
}

/// Ana, and Bo on two devices. Studio has Ours and Plan in it. Everybody has something else open.
fn three(s: &Server) -> (Device, Device, Device) {
    let (ana, bo) = (s.pays("ana@example.com"), s.pays("bo@example.com"));
    let (mut a, mut b) = (Device::of(s, with(&["Mine", "Ours", "Plan"])), Device::of(s, with(&["Own"])));
    a.sign_in(&ana);
    b.sign_in(&bo);
    let studio = a.p.rt.state.add_space("Studio");
    for n in [named(&a, "Ours"), named(&a, "Plan")] {
        a.p.rt.update(move |s, tx| s.move_note_to(n, Some(studio), None, tx));
    }
    until(&mut [&mut a, &mut b], "both are done", |d| d.iter().all(|d| d.done()));
    a.invites(server::What::Space(studio as u64), server::Level::Edit, "bo@example.com");
    until(&mut [&mut a, &mut b], "Bo is asked", |d| d[1].app().me().unwrap().invites.len() == 1);
    let i = b.app().me().unwrap().invites[0].id;
    b.joins(i);
    until(&mut [&mut a, &mut b], "Bo has the notes", |d| d[1].app().notes.len() == 3 && d.iter().all(|d| d.done()));
    let mut c = Device::of(s, App::new(Box::new(Sqlite::in_memory().unwrap())));
    c.sign_in(&s.again("bo@example.com"));
    until(&mut [&mut b, &mut c], "the other one has them too", |d| d[1].app().notes.len() == 3 && d[1].done());
    for d in [&mut a, &mut b, &mut c] {
        let own = d.app().notes.iter().find(|h| h.space.is_none()).unwrap().id;
        look(d, own);
    }
    (a, b, c)
}

#[test]
fn what_somebody_wrote_is_marked_until_it_is_seen_on_one_device() {
    let Some(s) = Server::start("news") else { return };
    let (mut a, mut b, mut c) = three(&s);
    let (ours, plan) = (named(&a, "Ours"), named(&a, "Plan"));
    // Nothing that was there when they came is news.
    assert!(b.app().news.fresh.is_empty() && c.app().news.fresh.is_empty());
    std::thread::sleep(Duration::from_millis(1100));
    write(&mut a, ours, 2, " more");
    until(&mut [&mut a, &mut b, &mut c], "Bo sees it on both", |d| is_new(d[1], ours) && is_new(d[2], ours));
    assert!(there(&b, "new") && !is_new(&b, plan));
    assert!(a.app().news.fresh.is_empty(), "nobody is told of what they did themselves");
    // It is written down too.
    let kept = b.app().saver.hand().with(|x| sync::book::fresh(x.sync().unwrap().0)).unwrap().0;
    assert_eq!(kept[&ours].lines.len(), 1);
    write(&mut a, ours, 3, " again");
    until(&mut [&mut a, &mut b], "both lines", |d| d[1].app().news.fresh[&ours].lines.len() == 2);
    b.p.rt.state.open_note(ours);
    until(&mut [&mut a, &mut b, &mut c], "seen here and there", |d| !is_new(d[1], ours) && !is_new(d[2], ours));
    assert_eq!(marked(&b), ["two more", "three again"]);
    assert!(b.says("by ana"));
    // Somebody who is looking sees it being written, so nothing gets a mark.
    write(&mut a, ours, 1, " then");
    until(&mut [&mut a, &mut b, &mut c], "it is there", |d| d[1].app().doc.blocks()[1].edit.text == "one then" && d.iter().all(|d| d.done()));
    until(&mut [&mut b, &mut c], "that is seen as well", |d| d.iter().all(|d| !is_new(d, ours)));
    assert_eq!(marked(&b), ["two more", "three again"]);
    // At another program, it isn't seen before somebody comes back.
    b.p.rt.state.installed = true;
    b.step();
    std::thread::sleep(Duration::from_millis(1100));
    write(&mut a, ours, 1, " later");
    until(&mut [&mut a, &mut b, &mut c], "it waits", |d| is_new(d[1], ours) && is_new(d[2], ours));
    b.p.rt.state.installed = false;
    until(&mut [&mut b, &mut c], "back again", |d| d.iter().all(|d| !is_new(d, ours)));
    assert_eq!(marked(&b), ["one then later", "two more", "three again"]);
    let own = named(&b, "Own");
    look(&mut b, own);
    look(&mut b, ours);
    assert!(marked(&b).is_empty(), "it is only new once");
}

#[test]
fn seen_without_a_connection_is_told_later() {
    let Some(mut s) = Server::start("news-away") else { return };
    let (mut a, mut b, mut c) = three(&s);
    let ours = named(&a, "Ours");
    std::thread::sleep(Duration::from_millis(1100));
    write(&mut a, ours, 1, "!");
    until(&mut [&mut a, &mut b, &mut c], "it is new", |d| is_new(d[1], ours) && is_new(d[2], ours));
    s.down();
    until(&mut [&mut b, &mut c], "offline", |d| d.iter().all(|d| d.app().sync.now != sync::line::Now::Here));
    b.p.rt.state.open_note(ours);
    until(&mut [&mut b], "seen", |d| !is_new(d[0], ours));
    assert!(is_new(&c, ours));
    s.back();
    until(&mut [&mut b, &mut c], "the other one heard", |d| !is_new(d[1], ours));
}

#[test]
fn the_list_of_news() {
    let Some(s) = Server::start("news-list") else { return };
    let (mut a, mut b, mut c) = three(&s);
    let (ours, bo) = (named(&a, "Ours"), b.app().me().unwrap().id);
    assert!(there(&b, "news") && !news::unread(b.app()));
    b.p.click("news");
    b.p.wait(0.3);
    assert!(b.says("Nothing new"));
    b.p.key(Key::Escape);
    std::thread::sleep(Duration::from_millis(1100));
    // A comment, and a note for Bo.
    a.p.rt.state.open_note(ours);
    until(&mut [&mut a], "it is open", |d| d[0].app().doc.len() == 4 && d[0].app().open.as_ref().unwrap().id == ours);
    a.p.rt.update(move |s, tx| {
        use sandstone::doc::{Pos, Sel};
        let id = s.doc.blocks()[2].id;
        s.doc.select(Sel { anchor: Pos { id, at: 0 }, head: Pos { id, at: 3 } }, false);
        remarks::start(s, tx);
    });
    a.p.wait(0.3);
    a.p.typed("Is it two?").key(Key::Enter);
    a.p.rt.state.give(ours, bo, true);
    until(&mut [&mut a, &mut b, &mut c], "Bo hears of both", |d| d[1..].iter().all(|d| news::unread(d.app()) && d.app().sync.comments.len() == 1 && !d.app().note(ours).unwrap().people.is_empty()));
    assert!(!news::unread(a.app()));
    b.p.click("news");
    b.p.wait(0.3);
    assert!(b.says("assigned you") && b.says("Is it two?") && b.says("Notes that changed since your last visit"));
    until(&mut [&mut b, &mut c], "read on both", |d| d.iter().all(|d| !news::unread(d.app())));
    // To the thread it is about.
    let at = if b.p.rt.elements().iter().any(|e| e.key.as_deref() == Some("news0") && e.label.as_deref().is_some_and(|l| l.contains("gave"))) { "news1" } else { "news0" };
    b.p.click(at);
    until(&mut [&mut b], "the thread is open", |d| d[0].app().open.as_ref().is_some_and(|h| h.id == ours) && d[0].app().remarks.open.is_some());
    until(&mut [&mut b], "it shows, and the note isn\u{2019}t new any more", |d| d[0].says("Is it two?") && !is_new(d[0], ours));
    // The other notes are marked as seen without opening them.
    let plan = named(&a, "Plan");
    write(&mut a, plan, 1, "?");
    until(&mut [&mut a, &mut b, &mut c], "Plan is new", |d| is_new(d[1], plan) && is_new(d[2], plan));
    b.p.key(Key::Escape);
    b.p.click("news");
    b.p.wait(0.3);
    b.p.click("all-seen");
    until(&mut [&mut b, &mut c], "nothing is new", |d| d.iter().all(|d| d.app().news.fresh.is_empty()));
}

#[test]
fn a_task_that_is_done_is_told_to_who_gave_it() {
    use sandstone::apps::tasks;
    use sandstone::plan::Plan;
    let Some(s) = Server::start("news-done") else { return };
    let (mut a, mut b, mut c) = three(&s);
    // As in the app, which reads the tasks again when something came.
    for d in [&mut a, &mut b, &mut c] { d.p.rt.state.remind.trying = true }
    let (ours, ana, bo) = (named(&a, "Ours"), a.app().me().unwrap().id, b.app().me().unwrap().id);
    std::thread::sleep(Duration::from_millis(1100));
    a.p.rt.state.open_note(ours);
    until(&mut [&mut a], "it is open", |d| d[0].app().doc.len() == 4 && d[0].app().open.as_ref().unwrap().id == ours);
    a.p.rt.update(move |s, tx| {
        let all: Vec<(u64, Kind)> = s.doc.blocks()[1..3].iter().map(|b| b.id).zip([bo, 0]).map(|(id, who)| {
            (id, Kind::Todo { level: 0, done: false, plan: Plan { who: [who, 0, 0, 0], by: if who == 0 { 0 } else { ana }, ..Plan::NONE } })
        }).collect();
        s.doc.set_kinds(&all, tx.clock());
        s.changed(tx);
        s.save_now();
    });
    until(&mut [&mut a, &mut b, &mut c], "Bo has the task", |d| d[1].app().apps.tasks.all.iter().filter(|t| t.note == ours).count() == 2);
    assert!(!news::unread(a.app()));
    let all: Vec<u64> = b.app().apps.tasks.all.iter().filter(|t| t.note == ours).map(|t| t.data.id).collect();
    // The one nobody gave is nobody's news.
    b.p.rt.update(move |s, tx| tasks::tick(s, all[1], tx));
    until(&mut [&mut a, &mut b], "ticked there too", |d| matches!(d[0].app().doc.blocks()[2].kind, Kind::Todo { done: true, .. }));
    assert!(!news::unread(a.app()));
    let all: Vec<u64> = b.app().apps.tasks.all.iter().filter(|t| t.note == ours).map(|t| t.data.id).collect();
    b.p.rt.update(move |s, tx| tasks::tick(s, all[0], tx));
    until(&mut [&mut a, &mut b, &mut c], "Ana hears of it", |d| news::unread(d[0].app()));
    assert!(!news::unread(b.app()) && !news::unread(c.app()), "who did it knows");
    let own = named(&a, "Mine");
    look(&mut a, own);
    a.p.click("news");
    a.p.wait(0.3);
    let row = a.p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some("news0")).unwrap().label.unwrap();
    assert_eq!(row, "New. bo completed one");
    assert!(a.says("In Ours") && !news::unread(a.app()));
    a.p.click("news0");
    until(&mut [&mut a], "at the task", |d| d[0].app().open.as_ref().is_some_and(|h| h.id == ours) && d[0].app().doc.focus() == Some(d[0].app().doc.blocks()[1].id));
}

#[test]
fn a_task_given_to_somebody_is_told_to_them() {
    use sandstone::doc::Data;
    let Some(s) = Server::start("news-task") else { return };
    let (mut a, mut b, mut c) = three(&s);
    for d in [&mut a, &mut b, &mut c] { d.p.rt.state.remind.trying = true }
    let (ours, bo) = (named(&a, "Ours"), b.app().me().unwrap().id);
    std::thread::sleep(Duration::from_millis(1100));
    a.p.rt.state.open_note(ours);
    until(&mut [&mut a], "it is open", |d| d[0].app().doc.len() == 4 && d[0].app().open.as_ref().unwrap().id == ours);
    a.p.rt.update(move |s, tx| {
        let id = s.doc.blocks()[1].id;
        s.doc.set_kinds(&[(id, Data::new(Kind::Todo { level: 0, done: false, plan: sandstone::plan::Plan::NONE }, "").kind)], tx.clock());
        s.changed(tx);
        s.save_now();
    });
    let has = |d: &Device| d.app().apps.tasks.all.iter().any(|t| t.note == ours);
    until(&mut [&mut a, &mut b, &mut c], "all have the task", |d| d.iter().all(|d| has(d)));
    let block = a.app().apps.tasks.all.iter().find(|t| t.note == ours).unwrap().data.id;
    // Nobody looks at Sandstone on Bo's two computers.
    a.p.rt.update(move |s, tx| s.replan(ours, block, tx, |p| { p.give(bo, true); }));
    until(&mut [&mut a, &mut b, &mut c], "Bo hears of it on both", |d| d[1..].iter().all(|d| !d.app().news.said.is_empty()));
    assert_eq!(b.app().news.said, [("ana assigned you a task".to_owned(), "one\nIn Ours".to_owned())]);
    assert_eq!([&a, &b, &c].map(|d| (news::unread(d.app()), d.app().news.said.len())), [(false, 0), (true, 1), (true, 1)]);
    // One more person gets it, which isn't new for Bo.
    let at = |d: &Device, who: i64| match d.app().apps.tasks.all.iter().find(|t| t.data.id == block).unwrap().data.kind { Kind::Todo { plan, .. } => plan, _ => panic!("a task") }.got(who);
    let first = at(&b, bo).expect("the time is kept");
    std::thread::sleep(Duration::from_millis(1100));
    a.p.rt.update(move |s, tx| s.replan(ours, block, tx, |p| { p.give(999, true); }));
    until(&mut [&mut a, &mut b, &mut c], "somebody else has it too", |d| d.iter().all(|d| at(d, 999).is_some_and(|x| x > first)));
    assert_eq!((at(&b, bo), b.app().news.said.len()), (Some(first), 1));
    // In the list, which counts for both computers, and from there to the task.
    b.p.click("news");
    b.p.wait(0.3);
    let row = b.p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some("news0")).unwrap().label.unwrap();
    assert_eq!(row, "New. ana assigned you the task one");
    b.p.click("news0");
    until(&mut [&mut b, &mut c], "at the task", |d| !news::unread(d[1].app()) && d[0].app().open.as_ref().is_some_and(|h| h.id == ours) && d[0].app().doc.focus() == Some(block));
    // Pop-ups are turned off on one of them, where the bell still has it.
    c.p.click("news");
    c.p.wait(0.3);
    c.p.click("news-system");
    c.p.key(Key::Escape);
    a.p.rt.update(move |s, tx| s.replan(ours, block, tx, |p| { p.give(bo, false); }));
    until(&mut [&mut a, &mut b, &mut c], "it is taken back", |d| d.iter().all(|d| at(d, bo).is_none()));
    std::thread::sleep(Duration::from_millis(1100));
    a.p.rt.update(move |s, tx| s.replan(ours, block, tx, |p| { p.give(bo, true); }));
    until(&mut [&mut a, &mut b, &mut c], "given again", |d| d[1].app().news.said.len() == 2 && news::unread(d[2].app()));
    assert_eq!(c.app().news.said.len(), 1);
    // A pop-up leads to the task as well.
    c.p.rt.update(move |s, tx| { news::answer(s, &format!("news.task.{ours:x}.{block:x}"), tx); });
    until(&mut [&mut c], "at the task too", |d| d[0].app().open.as_ref().is_some_and(|h| h.id == ours) && d[0].app().doc.focus() == Some(block));
}

/// What somebody writes about a project is told to everybody in it, and its due date is the same for all.
#[test]
fn an_update_on_a_project_is_told_to_everybody_in_it() {
    use sandstone::project::Health;
    let Some(s) = Server::start("news-update") else { return };
    let (mut a, mut b, mut c) = three(&s);
    for d in [&mut a, &mut b, &mut c] { d.p.rt.state.remind.trying = true }
    std::thread::sleep(Duration::from_millis(1100));
    let ours = named(&a, "Ours");
    let space = a.app().note(ours).unwrap().space;
    // What was there before isn't said, so all of them have looked once.
    a.p.rt.state.open_note(ours);
    until(&mut [&mut a], "it is open", |d| d[0].app().doc.len() == 4 && d[0].app().open.as_ref().unwrap().id == ours);
    a.p.rt.update(|s, tx| {
        let id = s.doc.blocks()[1].id;
        s.doc.set_kinds(&[(id, sandstone::doc::Data::new(Kind::Todo { level: 0, done: false, plan: sandstone::plan::Plan::NONE }, "").kind)], tx.clock());
        s.changed(tx);
        s.save_now();
    });
    until(&mut [&mut a, &mut b, &mut c], "all have the task", |d| d.iter().all(|d| d.app().apps.tasks.all.iter().any(|t| t.note == ours)));
    let folder = a.p.rt.state.add_folder_to("Website", None, space);
    a.p.rt.update(move |s, _| s.change_folder(folder, |f| (f.project, f.due) = (Some(Health::Unsaid), Some(30_000))));
    until(&mut [&mut a, &mut b, &mut c], "all have the project", |d| d.iter().all(|d| d.app().folder(folder).is_some_and(|f| f.project == Some(Health::Unsaid) && f.due == Some(30_000))));
    a.p.rt.update(move |s, tx| sandstone::updates::open(s, folder, tx));
    a.p.frames(3);
    a.p.click("say-stuck");
    a.p.click("update-words");
    a.p.typed("The texts are missing");
    a.p.click("update-go");
    until(&mut [&mut a, &mut b, &mut c], "Bo hears of it on both", |d| d[1..].iter().all(|d| !d.app().news.said.is_empty()));
    assert_eq!(b.app().news.said, [("ana wrote an update on Website".to_owned(), "Blocked. The texts are missing".to_owned())]);
    assert_eq!([&a, &b, &c].map(|d| (news::unread(d.app()), d.app().news.said.len())), [(false, 0), (true, 1), (true, 1)]);
    let ana = a.app().me().unwrap().id;
    until(&mut [&mut a, &mut b, &mut c], "the project says so too", |d| d.iter().all(|d| {
        let all = sandstone::updates::of(d.app(), folder);
        d.app().folder(folder).unwrap().project == Some(Health::Stuck) && all.len() == 1 && (all[0].1.by, all[0].1.health) == (ana, Health::Stuck)
    }));
    // From the list to the page of the project, which has it on top.
    b.p.click("news");
    b.p.wait(0.3);
    let row = b.p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some("news0")).unwrap().label.unwrap();
    assert_eq!(row, "New. ana wrote an update on Website");
    b.p.click("news0");
    until(&mut [&mut b, &mut c], "at the project", |d| d[0].app().apps.page == sandstone::apps::Page::Project(folder) && !news::unread(d[1].app()));
    b.p.wait(0.4);
    assert!(b.says("Latest update") && b.says("The texts are missing"));
    // The due date is taken away by the other one.
    b.p.rt.update(move |s, _| s.change_folder(folder, |f| f.due = None));
    until(&mut [&mut a, &mut b, &mut c], "gone for all", |d| d.iter().all(|d| d.app().folder(folder).unwrap().due.is_none()));
}

/// Naming somebody with an `@` tells them, in a line as in a comment, and leads them there.
#[test]
fn a_name_in_a_line_and_in_a_comment_is_told_to_them() {
    use sandstone::doc::{Pos, Sel};
    let Some(s) = Server::start("news-named") else { return };
    let (mut a, mut b, mut c) = three(&s);
    for d in [&mut a, &mut b, &mut c] { d.p.rt.state.remind.trying = true }
    let (ours, bo) = (named(&a, "Ours"), b.app().me().unwrap().id);
    // What was there when Sandstone was opened isn't told, so everything has to be read once before.
    for d in [&mut a, &mut b, &mut c] { d.p.rt.state.ask_tasks() }
    until(&mut [&mut a, &mut b, &mut c], "read once", |d| d.iter().all(|d| d.app().apps.tasks.read));
    std::thread::sleep(Duration::from_millis(1100));
    look(&mut a, ours);
    let (x, y) = a.p.point(1, 1);
    a.p.rt.pointer_down(x, y);
    a.p.rt.pointer_up(x, y);
    a.p.frames(2);
    a.p.key(Key::End).typed(" @b");
    let f = a.app().slash.as_ref().and_then(|m| m.notes.clone()).expect("a menu");
    assert_eq!((f.team, f.task), (vec![bo], false), "Bo is found first");
    a.p.key(Key::Enter);
    a.p.typed(" please look");
    let block = a.app().doc.blocks()[1].id;
    assert_eq!(a.app().doc.blocks()[1].edit.text, "one @bo please look");
    until(&mut [&mut a, &mut b, &mut c], "Bo hears of it on both", |d| d[1..].iter().all(|d| !d.app().news.said.is_empty()));
    assert!(b.app().news.said[0].0 == "ana mentioned you in Ours" && b.app().news.said[0].1.starts_with("one @bo"), "{:?}", b.app().news.said);
    assert_eq!([&a, &b, &c].map(|d| news::unread(d.app())), [false, true, true]);
    // The rest of the line goes on being written, and that is told once.
    until(&mut [&mut a, &mut b, &mut c], "all of it is there", |d| d[1..].iter().all(|d| d.app().news.named.iter().any(|m| m.words == "one @bo please look")));
    assert_eq!((b.app().news.said.len(), c.app().news.said.len()), (1, 1));
    b.p.click("news");
    b.p.wait(0.3);
    let row = b.p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some("news0")).unwrap().label.unwrap();
    assert_eq!(row, "New. ana mentioned you in Ours");
    b.p.click("news0");
    until(&mut [&mut b, &mut c], "at the line", |d| !news::unread(d[1].app()) && d[0].app().open.as_ref().is_some_and(|h| h.id == ours) && d[0].app().doc.focus() == Some(block));
    let own = named(&b, "Own");
    look(&mut b, own);
    std::thread::sleep(Duration::from_millis(1100));
    // A comment.
    a.p.rt.update(move |s, tx| {
        let id = s.doc.blocks()[2].id;
        s.doc.select(Sel { anchor: Pos { id, at: 0 }, head: Pos { id, at: 3 } }, false);
        remarks::start(s, tx);
    });
    a.p.wait(0.3);
    a.p.typed("Is it two, @");
    a.p.frames(2);
    assert!(there(&a, "say-name0") && !there(&a, "say-name1"), "only Bo is there to be named");
    a.p.key(Key::Enter);
    a.p.typed("?");
    assert_eq!(a.app().remarks.open.as_ref().unwrap().edit.text, "Is it two, @bo ?");
    a.p.key(Key::Enter);
    until(&mut [&mut a, &mut b, &mut c], "and of that", |d| d[1..].iter().all(|d| d.app().news.said.len() == 2));
    assert_eq!(b.app().news.said[1], ("ana mentioned you in a comment on Ours".to_owned(), "Is it two, @bo ?".to_owned()));
    // One that names nobody only says that there is one.
    std::thread::sleep(Duration::from_millis(1100));
    a.p.typed("Or three").key(Key::Enter);
    until(&mut [&mut a, &mut b, &mut c], "the next one", |d| d[1..].iter().all(|d| d.app().news.said.len() == 3));
    assert_eq!(b.app().news.said[2].0, "ana replied in Ours");
    // Taken out of the line, it is no news any more.
    a.p.rt.update(move |s, tx| {
        s.doc.select(Sel { anchor: Pos { id: block, at: 3 }, head: Pos { id: block, at: 19 } }, false);
        s.doc.type_text(".", tx.clock());
        s.changed(tx);
        s.save_now();
    });
    until(&mut [&mut a, &mut b, &mut c], "nobody is named there", |d| d.iter().all(|d| d.app().news.named.is_empty()));
}
