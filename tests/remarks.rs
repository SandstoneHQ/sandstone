//! Comments: on words that go on changing, on a canvas, and between people.
mod common;
#[path = "common/server.rs"]
mod server;

use common::*;
use rune::Key;
use sandstone::doc::{Data, Kind, Pos, Sel};
use sandstone::remarks;
use sandstone::store::Sqlite;
use sandstone::{app::App, sample};
use server::*;

fn note(lines: &[&str]) -> App {
    let rows = std::iter::once(Data::new(Kind::Title, "Plan")).chain(lines.iter().map(|l| text(l))).collect();
    App::new(Box::new(filled(Sqlite::in_memory().unwrap(), vec![rows])))
}

fn select(p: &mut Page, line: usize, words: &str) {
    let b = &p.rt.state.doc.blocks()[line];
    let (id, at) = (b.id, b.edit.text.find(words).unwrap());
    p.rt.state.doc.select(Sel { anchor: Pos { id, at }, head: Pos { id, at: at + words.len() } }, false);
    p.rt.state.hang_stale = true;
    p.rt.invalidate();
    p.frames(2);
}

fn say(p: &mut Page, line: usize, about: &str, words: &str) {
    select(p, line, about);
    p.rt.update(|s, tx| { remarks::start(s, tx); });
    p.wait(0.1);
    p.typed(words).key(Key::Enter);
    p.wait(0.1);
}

/// The words with a line under them, block by block.
fn under(p: &Page) -> Vec<String> {
    let s = &p.rt.state;
    s.doc.blocks().iter().flat_map(|b| remarks::lines(s, s.theme(), b.id).into_iter().map(|x| b.edit.text[x.start as usize..x.end as usize].to_owned()).collect::<Vec<_>>()).collect()
}

fn there(p: &Page, key: &str) -> bool {
    p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn says(p: &Page, words: &str) -> bool {
    p.rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains(words)))
}

#[test]
fn a_thread_from_first_to_last() {
    let mut p = Page::new(note(&["The budget is fixed for now", "Second"]));
    p.frames(2);
    assert!(!there(&p, "remarks-open"));
    // From the bar over the words.
    select(&mut p, 1, "budget");
    p.wait(0.2);
    p.click("bar-comment");
    p.wait(0.2);
    assert!(there(&p, "say") && !there(&p, "bar-comment") && !there(&p, "say-done"));
    // Nothing is sent when nothing is written.
    p.key(Key::Enter);
    assert!(p.rt.state.sync.comments.is_empty());
    p.typed("Is it?").key(Key::Enter);
    p.wait(0.1);
    assert_eq!(under(&p), ["budget"]);
    p.typed("I asked. It is.");
    p.click("say-send");
    p.wait(0.1);
    assert!(says(&p, "Is it?") && says(&p, "I asked. It is.") && there(&p, "say-done"));
    let (first, answer) = (p.rt.state.sync.comments[0].id, p.rt.state.sync.comments[1].id);
    // Change one, delete it and take that back. The first one can't go while it has an answer.
    assert!(!there(&p, &format!("say-drop{first:x}")));
    p.click(&format!("say-edit{answer:x}"));
    p.wait(0.1);
    p.typed("Yes").key(Key::Enter);
    p.wait(0.1);
    assert_eq!(p.rt.state.sync.comments[1].text(), "Yes");
    p.click(&format!("say-drop{answer:x}"));
    p.frames(2);
    assert_eq!(p.rt.state.sync.comments.len(), 1);
    p.click("undo");
    assert_eq!(p.rt.state.sync.comments.len(), 2);
    // Settled, taken back, and settled again.
    p.click("say-done");
    p.frames(2);
    assert!(under(&p).is_empty() && !there(&p, "say"));
    p.click("undo");
    p.frames(2);
    assert_eq!(under(&p), ["budget"]);
    // Back to writing with Escape, and to the thread with a press on the words.
    let (x, y) = p.point(1, 6);
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    p.wait(0.1);
    assert!(there(&p, "say"));
    p.key(Key::Escape);
    p.frames(2);
    assert!(!there(&p, "say"));
    p.typed("X");
    assert!(p.rt.state.doc.blocks()[1].edit.text.contains('X'), "the caret is where it was pressed");
    // From the list, where settled ones stay.
    p.rt.state.menu = None;
    p.click("remarks-open");
    p.frames(2);
    p.click(&format!("thread{first:x}"));
    p.wait(0.2);
    p.click("say-done");
    p.frames(2);
    p.click("remarks-open");
    p.frames(2);
    assert!(says(&p, "Resolved"));
    p.click(&format!("thread{first:x}"));
    p.wait(0.2);
    assert!(!there(&p, "say") && says(&p, "Open again"));
}

/// As in a note, an address in a comment is a link without anybody making one.
#[test]
fn an_address_in_a_comment_opens() {
    let mut p = Page::new(note(&["The budget is fixed for now"]));
    p.frames(2);
    say(&mut p, 1, "budget", "https://example.com/budget");
    p.wait(0.3);
    let r = p.rt.elements().iter().find(|e| e.text.as_deref() == Some("https://example.com/budget")).expect("the comment is there").rect;
    let (x, y) = (r[0] + 30.0, r[1] + 9.0);
    p.rt.pointer_move(x, y);
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    p.frames(2);
    assert_eq!(p.rt.take_url_requests(), ["https://example.com/budget"]);
}

#[test]
fn comments_are_there_after_closing() {
    let file = std::env::temp_dir().join(format!("sandstone-remarks-{}.sqlite", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let mut p = Page::new(App::new(Box::new(filled(Sqlite::open(&file).unwrap(), vec![vec![Data::new(Kind::Title, "Plan"), text("The budget is fixed")]]))));
    p.frames(2);
    say(&mut p, 1, "budget", "Is it?");
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    drop(p);
    let mut p = Page::new(App::new(Box::new(Sqlite::open(&file).unwrap())));
    p.frames(2);
    assert_eq!(under(&p), ["budget"]);
    // And they go with the note.
    let id = p.rt.state.open.as_ref().unwrap().id;
    p.rt.state.saver.delete(id);
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    drop(p);
    assert!(App::new(Box::new(Sqlite::open(&file).unwrap())).sync.comments.is_empty());
    for x in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{x}", file.display()));
    }
}

#[test]
fn a_comment_follows_its_words() {
    let mut p = Page::new(note(&["One budget is fixed and one budget is not", "Second"]));
    p.frames(2);
    say(&mut p, 1, "budget is not", "Which?");
    let id = p.rt.state.doc.blocks()[1].id;
    let at = |p: &mut Page, i: usize| { p.rt.state.doc.caret(id, i); p.rt.state.remarks.open = None; p.rt.invalidate(); p.frames(2); };
    // Words before them, in them, and the same words once more.
    at(&mut p, 0);
    p.typed("A budget is not a plan. ");
    assert_eq!(under(&p), ["budget is not"]);
    assert!(remarks::lines(&p.rt.state, p.rt.state.theme(), id)[0].start > 30, "the right one of two");
    let i = p.rt.state.doc.blocks()[1].edit.text.rfind(" is not").unwrap();
    at(&mut p, i);
    p.typed("s");
    assert_eq!(under(&p), ["budgets is not"]);
    // The line in two, and together again.
    let i = p.rt.state.doc.blocks()[1].edit.text.find("One").unwrap();
    p.rt.state.doc.caret(id, i + 4);
    p.key(Key::Backspace);
    p.key(Key::Enter);
    p.frames(2);
    assert_eq!(under(&p), ["budgets is not"]);
    // Gone, and still readable from the list.
    p.ctrl('a');
    p.ctrl('a');
    p.key(Key::Backspace);
    p.frames(2);
    assert!(under(&p).is_empty());
    let root = p.rt.state.sync.comments[0].id;
    p.click("remarks-open");
    p.frames(2);
    p.click(&format!("thread{root:x}"));
    p.wait(0.2);
    assert!(says(&p, "The words it was about are gone") && says(&p, "Which?"));
    // Undo brings the words back, and the comment is on them.
    p.key(Key::Escape);
    p.ctrl('z');
    p.frames(2);
    assert_eq!(under(&p).len(), 1);
}

#[test]
fn what_is_written_is_not_lost_by_a_press_beside_it() {
    let mut p = Page::new(note(&["The budget is fixed for now", "Second"]));
    p.frames(2);
    say(&mut p, 1, "budget", "Is it?");
    p.typed("half of an ans");
    let (x, y) = p.point(2, 2);
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    p.wait(0.1);
    assert!(there(&p, "say") && p.rt.state.remarks.open.as_ref().unwrap().edit.text == "half of an ans");
    p.click("say");
    p.ctrl('a').key(Key::Backspace);
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    p.wait(0.1);
    assert!(!there(&p, "say"));
}

#[test]
fn a_comment_on_all_of_a_note() {
    let mut p = Page::new(note(&["The budget is fixed for now", "Second"]));
    p.frames(2);
    assert!(!there(&p, "remarks-open"), "nobody else reads it");
    p.rt.update(|s, tx| { remarks::start(s, tx); });
    p.wait(0.2);
    p.typed("Ready to send?").key(Key::Enter);
    p.wait(0.2);
    p.typed("Tomorrow").key(Key::Enter);
    p.wait(0.2);
    assert!(says(&p, "Ready to send?") && says(&p, "Tomorrow") && !says(&p, "are gone") && under(&p).is_empty());
    p.key(Key::Escape);
    p.wait(0.2);
    // The words change as they like, and it is still about the note.
    p.rt.update(|s, tx| { let id = s.doc.blocks()[1].id; s.doc.caret(id, 0); s.doc.type_text("So ", tx.clock()); s.changed(tx) });
    p.click("remarks-open");
    p.wait(0.2);
    assert!(says(&p, "Ready to send?") && says(&p, "1 answer"));
    p.click("remark-all");
    p.wait(0.2);
    p.typed("Another one").key(Key::Enter);
    p.wait(0.2);
    let n = p.rt.state.open.as_ref().unwrap().id;
    assert!(remarks::threads(&p.rt.state, n).count() == 2 && remarks::threads(&p.rt.state, n).all(|c| c.whole()));
}

/// On a card that others read the button is there from the beginning, and one press begins to write.
#[test]
fn the_button_is_there_where_others_read_it() {
    for phone in [false, true] {
        let mut app = sample::app();
        sample::SCENES.iter().find(|x| x.0 == "dark-peek-board").unwrap().1(&mut app);
        app.sync.comments.clear();
        app.phone.set(phone);
        let mut p = Page::new(sample::app());
        p.rt = sized(app, if phone { (390.0, 844.0) } else { (1240.0, 820.0) });
        p.calm = true;
        p.wait(0.8);
        assert!(p.rt.state.peek.is_some());
        p.click("remarks-open");
        p.wait(0.4);
        assert!(there(&p, "say") && !there(&p, "threads"), "phone {phone}");
        p.typed("Is this the last one?").key(Key::Enter);
        p.wait(0.4);
        assert!(says(&p, "Is this the last one?") && p.rt.state.peek.is_some());
    }
}

#[test]
fn on_something_on_a_canvas() {
    use common::drawn;
    let mut p = Page::new(sample::work());
    p.rt.state.saver.set_waker(std::sync::Arc::new(|| {}));
    drawn::shows(&mut p, 900);
    drawn::select(&mut p, &[5]);
    p.click("cv-comment");
    p.wait(0.1);
    p.typed("In the rain?").key(Key::Enter);
    p.wait(0.1);
    let root = p.rt.state.sync.comments[0].id;
    assert!(p.rt.state.sync.comments[0].words().contains("darker bronze"));
    p.key(Key::Escape);
    p.wait(0.1);
    assert!(!there(&p, "say") && there(&p, "remarks-open"));
    p.click(&format!("remark{root:x}"));
    p.wait(0.1);
    p.click("say-done");
    p.wait(0.1);
    assert!(!there(&p, &format!("remark{root:x}")));
    // On another canvas it isn't.
    drawn::shows(&mut p, 901);
    assert!(!there(&p, "remarks-open"));
}

#[test]
fn between_people() {
    use sandstone::sync::wire::Level;
    let Some(s) = Server::start("remarks") else { return };
    let (ana, bo) = (s.pays("ana@example.com"), s.pays("bo@example.com"));
    let mut a = Device::of(&s, note(&["The budget is fixed"]));
    // Said before there was an account.
    a.p.frames(2);
    say(&mut a.p, 1, "fixed", "By whom?");
    let mut b = Device::of(&s, App::new(Box::new(Sqlite::in_memory().unwrap())));
    a.sign_in(&ana);
    b.sign_in(&bo);
    until(&mut [&mut a], "it is all there", |d| d[0].done());
    let id = a.app().open.as_ref().unwrap().id;
    a.invites(server::What::Note(id), server::Level::Comment, "bo@example.com");
    until(&mut [&mut a, &mut b], "Bo is asked", |d| d[1].app().me().unwrap().invites.len() == 1);
    let i = b.app().me().unwrap().invites[0].id;
    b.joins(i);
    until(&mut [&mut a, &mut b], "Bo has it", |d| d[1].app().notes.iter().any(|h| h.id == id) && d[1].app().sync.comments.len() == 1);
    b.p.rt.state.open_note(id);
    until(&mut [&mut b], "it is open", |d| d[0].app().open.as_ref().is_some_and(|h| h.id == id));
    b.p.wait(0.2);
    assert_eq!(under(&b.p), ["fixed"]);
    assert_eq!(b.app().allowed(id, b.app().open.as_ref().unwrap().space, None), Level::Comment);
    // Bo answers, says something of his own, and settles the first one.
    let first = b.app().sync.comments[0].id;
    b.p.rt.update(move |s, tx| remarks::go(s, first, tx));
    b.p.wait(0.2);
    assert!(says(&b.p, "ana") && !there(&b.p, &format!("say-edit{first:x}")) && !there(&b.p, &format!("say-drop{first:x}")));
    b.p.click("say");
    b.p.typed("By the client").key(Key::Enter);
    b.p.key(Key::Escape);
    say(&mut b.p, 1, "budget", "Which one?");
    b.p.key(Key::Escape);
    until(&mut [&mut a, &mut b], "Ana has both", |d| d[0].app().sync.comments.len() == 3);
    assert_eq!(under(&a.p), ["fixed", "budget"]);
    b.p.rt.update(move |s, tx| remarks::go(s, first, tx));
    b.p.wait(0.2);
    b.p.click("say-done");
    until(&mut [&mut a, &mut b], "it is settled for Ana", |d| under(&d[0].p) == ["budget"]);
    // Ana, whose note it is, deletes what Bo said.
    let second = a.app().sync.comments.iter().find(|c| c.text() == "Which one?").unwrap().id;
    a.p.rt.update(move |s, tx| remarks::go(s, second, tx));
    a.p.wait(0.2);
    a.p.click(&format!("say-drop{second:x}"));
    until(&mut [&mut a, &mut b], "it is gone for Bo", |d| d[1].app().sync.comments.len() == 2 && d.iter().all(|d| d.done()));
}

#[test]
fn the_way_to_a_comment_comes_once_and_stays_where_it_is() {
    use common::drawn;
    let mut p = Page::new(sample::work());
    p.rt.state.saver.set_waker(std::sync::Arc::new(|| {}));
    drawn::shows(&mut p, 900);
    p.click(&drawn::key(5));
    // The tools of the canvas come a moment later, and nothing stands in for them until then.
    let mut came = false;
    for _ in 0..240 {
        let (button, tools) = (there(&p, "cv-comment"), there(&p, "plug-over"));
        assert!(!button || tools, "a button that is gone in a moment");
        came |= button;
        if came { break }
        p.wait(0.02);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(came);
    p.click("cv-comment");
    p.wait(0.1);
    assert!(there(&p, "say"));
}

/// On a phone the window lies over the words, so it has to say which they are.
#[test]
fn a_phone_says_what_the_comment_is_about() {
    for phone in [false, true] {
        let mut app = sample::app();
        sample::SCENES.iter().find(|x| x.0 == "light-plan-remark").unwrap().1(&mut app);
        app.phone.set(phone);
        let mut p = Page::new(sample::app());
        p.rt = sized(app, if phone { (390.0, 844.0) } else { (1240.0, 820.0) });
        p.calm = true;
        p.wait(1.5);
        assert!(there(&p, "say"), "phone {phone}");
        let about = p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some("remark-about"));
        assert_eq!(about.and_then(|e| e.text), phone.then(|| "Clean the oven".to_owned()));
        p.typed("With the new cleaner?").key(Key::Enter);
        p.wait(0.4);
        assert!(says(&p, "With the new cleaner?") && there(&p, "remark-about") == phone);
    }
}
