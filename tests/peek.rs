//! A note over the page of an app: opened, read, written in and closed there, with the page behind it as it was.
mod common;

use common::*;
use rune::Key;
use sandstone::app::App;
use sandstone::apps::{Id, Page as At, kanban};
use sandstone::library::title;
use sandstone::sample;
use sandstone::when;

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

fn open(app: Id) -> Page {
    let mut p = start(sample::work(), (1120.0, 820.0));
    go(&mut p, app);
    p
}

fn go(p: &mut Page, app: Id) {
    p.rt.update(move |s, tx| { s.add_app(app); s.open_app(app, tx) });
    settle(p);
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

fn id(p: &Page, name: &str) -> u64 {
    p.rt.state.notes.iter().find(|h| h.title == name).unwrap_or_else(|| panic!("no note {name}")).id
}

fn card(p: &Page, name: &str) -> String {
    format!("n{:x}", id(p, name))
}

fn name(p: &Page) -> String {
    p.rt.state.open.as_ref().map(|h| title(h).to_owned()).unwrap_or_default()
}

/// It is over the page and not instead of it.
fn over(p: &Page, app: Id, note: &str) {
    assert!(p.rt.state.peek.is_some() && has(p, "peek"), "{note} is over the page");
    assert_eq!((p.rt.state.apps.page, name(p).as_str()), (At::One(app), note));
}

fn shut(p: &Page, app: Id) {
    assert!(p.rt.state.peek.is_none() && !has(p, "peek"), "it is closed");
    assert_eq!(p.rt.state.apps.page, At::One(app));
}

fn press_words(p: &mut Page, words: &str) {
    let e = p.rt.elements().into_iter().filter(|e| !e.exiting).find(|e| e.label.as_deref().is_some_and(|l| l.contains(words)) && e.key.is_some()).unwrap_or_else(|| panic!("{words} is not on screen"));
    p.click(&e.key.unwrap());
    settle(p);
}

fn press(p: &mut Page, x: f32, y: f32) {
    p.rt.pointer_move(x, y);
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    p.frames(2);
}

#[test]
fn a_card_opens_over_its_board_and_the_board_stays_as_it_is() {
    let mut p = open(Id::Kanban);
    let k = card(&p, "Fire strategy");
    let (was, at) = (rect(&p, &k), p.rt.state.app_at);
    p.click(&k);
    settle(&mut p);
    over(&p, Id::Kanban, "Fire strategy");
    assert_eq!(rect(&p, &k), was, "the board didn't move");
    // It is as tall as what is in it, and in the window.
    let r = rect(&p, "peek");
    assert!(r[0] > 0.0 && r[1] > 0.0 && r[0] + r[2] < 1120.0 && r[1] + r[3] < 820.0 && r[3] < 600.0, "{r:?}");
    p.key(Key::Escape);
    settle(&mut p);
    shut(&p, Id::Kanban);
    assert_eq!((rect(&p, &k), p.rt.state.app_at, focused(&p)), (was, at, k));
}

#[test]
fn a_press_beside_it_closes_it_and_one_on_it_does_not() {
    let mut p = open(Id::Kanban);
    let k = card(&p, "Fire strategy");
    p.click(&k);
    settle(&mut p);
    let r = rect(&p, "peek");
    press(&mut p, r[0] + r[2] / 2.0, r[1] + r[3] - 12.0);
    settle(&mut p);
    over(&p, Id::Kanban, "Fire strategy");
    // What is under the shade isn't pressed.
    let other = rect(&p, "side-calendar");
    press(&mut p, other[0] + 10.0, other[1] + 10.0);
    settle(&mut p);
    shut(&p, Id::Kanban);
    p.click(&k);
    settle(&mut p);
    p.click("peek-close");
    settle(&mut p);
    shut(&p, Id::Kanban);
}

#[test]
fn what_is_written_there_is_in_the_note_and_on_the_card() {
    let mut p = open(Id::Kanban);
    let note = id(&p, "Fire strategy");
    p.click(&card(&p, "Fire strategy"));
    settle(&mut p);
    let at = p.point(0, 13);
    press(&mut p, at.0, at.1);
    p.frames(2);
    p.key(Key::End);
    p.typed(" for the lobby\nAsk the engineer. ");
    p.key(Key::Escape);
    settle(&mut p);
    shut(&p, Id::Kanban);
    assert_eq!(p.rt.state.note(note).unwrap().title, "Fire strategy for the lobby");
    assert!(p.rt.elements().iter().any(|e| e.key.as_deref() == Some(&format!("n{note:x}")) && e.label.as_deref().is_some_and(|l| l.contains("for the lobby"))));
    p.click(&format!("n{note:x}"));
    settle(&mut p);
    assert!(p.body().iter().any(|l| l.contains("Ask the engineer.")), "{:?}", p.body());
}

#[test]
fn a_day_a_task_and_a_row_open_the_same_way() {
    let mut p = open(Id::Calendar);
    // It was nine days ago, which can be in the month before.
    if !p.rt.elements().iter().any(|e| e.key.is_some() && e.label.as_deref().is_some_and(|l| l.contains("Structural survey"))) {
        p.typed("[");
        settle(&mut p);
    }
    press_words(&mut p, "Structural survey");
    over(&p, Id::Calendar, "Structural survey");
    p.key(Key::Escape);
    settle(&mut p);
    shut(&p, Id::Calendar);
    go(&mut p, Id::Table);
    let row = format!("tt{:x}", id(&p, "Fire strategy"));
    let k = p.rt.elements().into_iter().filter_map(|e| e.key).find(|k| k.ends_with(&row)).unwrap();
    p.click(&k);
    settle(&mut p);
    over(&p, Id::Table, "Fire strategy");
    p.key(Key::Escape);
    settle(&mut p);
    shut(&p, Id::Table);
}

#[test]
fn open_note_goes_to_the_whole_note_and_back_leads_to_the_board() {
    let mut p = open(Id::Kanban);
    p.click(&card(&p, "Fire strategy"));
    settle(&mut p);
    p.click("peek-whole");
    settle(&mut p);
    assert!(p.rt.state.peek.is_none() && p.rt.state.apps.page == At::Notes && name(&p) == "Fire strategy");
    p.click("way-back");
    settle(&mut p);
    shut(&p, Id::Kanban);
}

#[test]
fn the_menu_over_it_closes_first_and_the_trash_closes_both() {
    let mut p = open(Id::Kanban);
    let note = id(&p, "Fire strategy");
    p.click(&card(&p, "Fire strategy"));
    settle(&mut p);
    p.click("more");
    p.frames(3);
    assert!(p.rt.state.menu.is_some());
    p.key(Key::Escape);
    settle(&mut p);
    assert!(p.rt.state.menu.is_none());
    over(&p, Id::Kanban, "Fire strategy");
    p.click("more");
    p.frames(3);
    p.click("m-trash");
    settle(&mut p);
    shut(&p, Id::Kanban);
    assert!(p.rt.state.note(note).unwrap().trashed.is_some());
    p.click("undo");
    settle(&mut p);
    assert!(p.rt.state.note(note).unwrap().trashed.is_none() && p.rt.state.apps.page == At::One(Id::Kanban));
}

#[test]
fn a_link_in_it_opens_in_the_same_place() {
    let mut p = open(Id::Kanban);
    let brief = id(&p, "Design brief");
    p.click(&card(&p, "Fire strategy"));
    settle(&mut p);
    p.rt.update(move |s, tx| sandstone::links::follow(s, brief, tx));
    settle(&mut p);
    over(&p, Id::Kanban, "Design brief");
    // The way back is to the first note, and then to the board.
    assert!(p.rt.elements().iter().any(|e| e.key.as_deref() == Some("peek-back") && e.label.as_deref() == Some("Back to Fire strategy")));
    p.click("peek-back");
    settle(&mut p);
    over(&p, Id::Kanban, "Fire strategy");
    assert!(!has(&p, "peek-back"));
    p.press(Key::Left, rune::Mods::ALT);
    settle(&mut p);
    shut(&p, Id::Kanban);
}

/// Every new card used to open a window of its own, so five of them were ten presses.
#[test]
fn new_cards_are_written_one_after_another() {
    let mut p = open(Id::Kanban);
    p.click("app-folder");
    p.click("wh2");
    settle(&mut p);
    let last = |p: &Page, n: usize| { let b = kanban::board(&p.rt.state, Some(2)); let c = &b.lanes[2].cards; c[c.len() - n..].iter().map(|h| h.title.clone()).collect::<Vec<_>>() };
    let n = p.rt.state.notes.len();
    // Nothing written, nothing made.
    for key in [Key::Escape, Key::Enter] {
        p.click("new2");
        settle(&mut p);
        assert!(has(&p, "card-name") && !has(&p, "new2") && p.rt.state.peek.is_none());
        p.key(key);
        settle(&mut p);
        assert!(!has(&p, "card-name") && has(&p, "new2"));
        assert_eq!(p.rt.state.notes.len(), n);
    }
    p.click("new2");
    settle(&mut p);
    for name in ["Lift  shaft", "Stairs", "Roof"] {
        p.typed(name);
        p.key(Key::Enter);
        p.frames(3);
    }
    settle(&mut p);
    assert_eq!(last(&p, 3), ["Lift shaft", "Stairs", "Roof"]);
    assert!(has(&p, &card(&p, "Roof")) && focused(&p) == "card-name", "and it goes on, {} {}", has(&p, &card(&p, "Roof")), focused(&p));
    // A list is a card for each line, and the first goes on with what was typed.
    p.typed("Ask");
    p.rt.paste("- the baker\n- the owner\n");
    settle(&mut p);
    assert_eq!(last(&p, 2), ["Ask the baker", "the owner"]);
    assert_eq!(p.rt.state.toast.as_ref().unwrap().words, "2 cards added");
    // Escape keeps what was written, and so does a press elsewhere.
    p.typed("Cellar");
    p.key(Key::Escape);
    settle(&mut p);
    shut(&p, Id::Kanban);
    assert!(!has(&p, "card-name"));
    p.click("new2");
    settle(&mut p);
    p.typed("Garden");
    p.click("new0");
    settle(&mut p);
    assert_eq!(last(&p, 2), ["Cellar", "Garden"]);
    assert!(has(&p, "card-name") && has(&p, "new2"), "the next ones go to the first column");
    assert_eq!(p.rt.state.notes.len(), n + 7);
    // Each is a note like any other, also on the disk.
    let id = p.rt.state.notes.iter().find(|h| h.title == "Stairs").unwrap().id;
    assert_eq!(p.rt.state.saver.hand().load(id).unwrap()[0].0.text, "Stairs");
    // One press opens it.
    p.key(Key::Escape);
    settle(&mut p);
    p.click(&format!("n{id:x}"));
    settle(&mut p);
    assert!(p.rt.state.peek.is_some());
}

#[test]
fn the_note_that_was_open_is_there_again_in_the_notes() {
    let mut p = start(sample::work(), (1120.0, 820.0));
    let brief = id(&p, "Design brief");
    p.rt.update(move |s, tx| s.read_note(brief, tx));
    settle(&mut p);
    go(&mut p, Id::Kanban);
    p.click(&card(&p, "Fire strategy"));
    settle(&mut p);
    p.key(Key::Escape);
    settle(&mut p);
    assert_eq!(name(&p), "Design brief");
}

#[test]
fn its_status_date_and_tags_are_changed_there() {
    let mut p = open(Id::Kanban);
    let note = id(&p, "Fire strategy");
    p.click(&card(&p, "Fire strategy"));
    settle(&mut p);
    assert!(p.rt.elements().iter().any(|e| e.key.as_deref() == Some("date") && e.label.as_deref() == Some("Due date, none")));
    p.click("status");
    p.frames(3);
    p.click("st1");
    settle(&mut p);
    assert_eq!(p.rt.state.note(note).unwrap().status.as_deref(), Some("doing"));
    p.click("date");
    p.frames(3);
    p.typed("yesterday");
    p.key(Key::Enter);
    settle(&mut p);
    let today = when::today(p.rt.state.offset);
    assert_eq!(p.rt.state.note(note).unwrap().date.map(|d| d.day), Some(today - 1));
    assert!(sandstone::details::late(&p.rt.state, p.rt.state.note(note).unwrap()), "a card that isn't done is late");
    p.click("add-detail");
    p.frames(3);
    p.typed("safety\n");
    settle(&mut p);
    assert_eq!(p.rt.state.note(note).unwrap().tags, ["safety"]);
    over(&p, Id::Kanban, "Fire strategy");
}

#[test]
fn letters_go_to_the_note_and_not_to_the_board_behind_it() {
    let mut p = open(Id::Kanban);
    p.click(&card(&p, "Fire strategy"));
    settle(&mut p);
    let was = kanban::board(&p.rt.state, None).lanes.iter().map(|l| l.cards.iter().map(|c| c.id).collect::<Vec<_>>()).collect::<Vec<_>>();
    for k in ["n", "j", "l", "h", "L", "H", "]"] { p.typed(k); p.frames(2); }
    settle(&mut p);
    let now = kanban::board(&p.rt.state, None).lanes.iter().map(|l| l.cards.iter().map(|c| c.id).collect::<Vec<_>>()).collect::<Vec<_>>();
    assert_eq!(was, now);
    // The keyboard stays in it.
    let r = rect(&p, "peek");
    for _ in 0..30 {
        p.key(Key::Tab);
        p.frames(1);
        if let Some(e) = p.rt.elements().into_iter().find(|e| e.focused) {
            assert!(e.rect[0] >= r[0] - 1.0 && e.rect[0] + e.rect[2] <= r[0] + r[2] + 1.0, "{:?} is behind it", e.key);
        }
    }
    over(&p, Id::Kanban, "Fire strategy");
}

#[test]
fn a_small_window_holds_all_of_it() {
    let mut p = start(sample::work(), (760.0, 480.0));
    go(&mut p, Id::Kanban);
    let brief = id(&p, "Design brief");
    p.rt.update(move |s, tx| s.look_into(brief, tx));
    settle(&mut p);
    let r = rect(&p, "peek");
    assert!(r[0] >= 16.0 && r[1] >= 16.0 && r[0] + r[2] <= 744.0 && r[1] + r[3] <= 464.0, "{r:?}");
}

/// A card shows what is in its note, and only what there is. Ticking a task in the pop-up is on the card behind it.
#[test]
fn a_card_says_what_is_in_its_note() {
    use sandstone::doc::{Data, Doc, Kind};
    use sandstone::plan::Plan;
    let mut p = open(Id::Kanban);
    let n = id(&p, "Fire strategy");
    let card = card(&p, "Fire strategy");
    let says = |p: &Page| -> Vec<String> { p.rt.elements().iter().filter(|e| !e.exiting && e.path.contains(&format!("/{card}/"))).filter_map(|e| e.text.clone()).collect() };
    let plain = says(&p);
    assert!(plain.iter().all(|w| !w.contains('/')) && !has(&p, &format!("cover{n:x}")), "{plain:?}");
    p.click(&card);
    settle(&mut p);
    let todo = |done: bool, level: u8, words: &str| Data::new(Kind::Todo { level, done, plan: Plan::NONE }, words);
    p.rt.update(move |s, tx| {
        s.doc = Doc::new(vec![Data::new(Kind::Title, "Fire strategy"), todo(true, 0, "Ask the engineer"), todo(false, 0, "Price the doors"), todo(false, 1, "The heavy ones too"), todo(false, 0, "Send it in"), todo(false, 0, "")]);
        s.changed(tx);
        s.save_now();
    });
    settle(&mut p);
    p.wait(1.0);
    settle(&mut p);
    assert!(says(&p).contains(&"1/4".to_owned()), "every checkbox with words counts, an empty one doesn't: {:?}", says(&p));
    let line = p.rt.state.doc.blocks()[2].id;
    p.click(&format!("t{line:x}"));
    assert!(matches!(p.rt.state.doc.blocks()[2].kind, Kind::Todo { done: true, .. }), "it is ticked");
    p.wait(1.0);
    settle(&mut p);
    assert!(says(&p).contains(&"2/4".to_owned()), "{:?}", says(&p));
    p.key(Key::Escape);
    settle(&mut p);
    let said = |id: u64, to: Option<u64>, done: bool| {
        let mut data: sandstone::sync::wire::Data = [("text".to_owned(), "\"Both?\"".to_owned())].into();
        if let Some(t) = to { data.insert("to".into(), format!("\"{t:x}\"")); }
        if done { data.insert("done".into(), "true".into()); }
        sandstone::sync::book::Comment { id, note: n, by: 2, at: 1, data }
    };
    p.rt.update(move |s, _| {
        s.sync.comments = vec![said(1, None, false), said(2, Some(1), false), said(3, None, true), said(4, Some(3), false)];
        s.place(n, |h| { h.tags = vec!["doors".into(), "a-very-long-tag-for-a-small-card".into(), "city".into()]; h.picture = Some(77); });
    });
    p.wait(1.0);
    settle(&mut p);
    let now = says(&p);
    assert!(now.contains(&"2".to_owned()), "one thread with its answer, and not the one that is closed: {now:?}");
    assert!(now.contains(&"doors".to_owned()) && now.contains(&"+2".to_owned()) && has(&p, &format!("cover{n:x}")), "{now:?}");
}

/// On a phone the faces stand under the name of the page, all of them, and the name of the folder is whole.
#[test]
fn a_board_on_a_phone_has_room_for_its_name() {
    let mut p = Page::new(sample::app());
    let mut app = sample::app();
    sample::SCENES.iter().find(|x| x.0 == "light-board-cards").unwrap().1(&mut app);
    p.rt = sized(app, (390.0, 844.0));
    p.rt.state.phone.set(true);
    p.calm = true;
    settle(&mut p);
    let faces: Vec<[f32; 4]> = p.rt.elements().into_iter().filter(|e| !e.exiting && e.label.as_deref().is_some_and(|l| l.starts_with("Only ")) && e.key.is_some()).map(|e| e.rect).collect();
    assert!(faces.len() >= 5 && faces.iter().all(|r| r[0] >= 0.0 && r[0] + r[2] <= 390.0), "{faces:?}");
    let name = rect(&p, "app-folder");
    assert!(faces.iter().all(|r| r[1] > name[1] + name[3] - 1.0) && name[2] > 90.0, "{name:?} {faces:?}");
}

/// The tags over a board: what they say, what is left, and that a new card isn't hidden by them.
#[test]
fn a_tag_shows_only_its_cards() {
    let mut p = Page::new(sample::app());
    let mut app = sample::app();
    sample::SCENES.iter().find(|x| x.0 == "light-board-cards").unwrap().1(&mut app);
    p.rt = sized(app, (1240.0, 820.0));
    p.calm = true;
    settle(&mut p);
    let menu = "plug-kanban.sandstone-page:tags";
    let cards = |p: &Page| p.rt.elements().iter().filter(|e| !e.exiting && e.role == "button" && e.key.as_deref().and_then(|k| k.strip_prefix('n')).is_some_and(|k| u64::from_str_radix(k, 16).is_ok())).count();
    let all = cards(&p);
    assert!(all > 5 && rect(&p, menu)[2] < 130.0, "as wide as its name: {:?}", rect(&p, menu));
    p.click(menu);
    settle(&mut p);
    p.click("plug-kanban.sandstone-page:tag lease");
    p.wait(1.0);
    settle(&mut p);
    assert_eq!(cards(&p), 1);
    assert!(p.rt.state.menu.is_none(), "the choice closes the menu");
    assert!(has(&p, &card(&p, "Ground floor tenants")));
    let e = p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(menu)).unwrap();
    assert_eq!(e.label.as_deref(), Some("Only notes with #lease"));
    p.click("new0");
    settle(&mut p);
    p.typed("Ask the baker");
    p.key(Key::Escape);
    p.wait(1.0);
    settle(&mut p);
    let new = p.rt.state.notes.iter().find(|h| h.title == "Ask the baker").cloned();
    assert_eq!(cards(&p), all + 1, "{new:?} {:?} {:?}", p.rt.state.peek.is_some(), rect(&p, menu));
    assert!(has(&p, &card(&p, "Ask the baker")));
}

fn full_table(scene: &str, size: (f32, f32), phone: bool) -> Page {
    let mut app = sample::app();
    sample::SCENES.iter().find(|x| x.0 == scene).unwrap().1(&mut app);
    app.phone.set(phone);
    let mut p = Page::new(sample::app());
    p.rt = sized(app, size);
    p.calm = true;
    settle(&mut p);
    p.wait(1.0);
    settle(&mut p);
    p
}

/// What stands in the row of this note, from left to right.
fn row_of(p: &Page, title: &str) -> Vec<String> {
    let r = rect(p, &format!("tt{:x}", id(p, title)));
    let (page, y) = (rect(p, "app"), r[1] + r[3] / 2.0);
    let mut on: Vec<(f32, String)> = p.rt.elements().iter().filter(|e| !e.exiting && e.rect[0] >= page[0] && e.rect[1] < y && e.rect[1] + e.rect[3] > y).filter_map(|e| Some((e.rect[0], e.text.clone()?))).collect();
    on.sort_by(|a, b| a.0.total_cmp(&b.0));
    on.into_iter().map(|x| x.1).collect()
}

/// A row shows what is in its note, and only what there is, and the columns give way where there is no room.
#[test]
fn a_row_says_what_is_in_its_note() {
    let p = full_table("light-rows-all", (1240.0, 820.0), false);
    let has = |title: &str, words: &[&str]| { let on = row_of(&p, title); for w in words { assert!(on.iter().any(|x| x == w), "{title} doesn't say {w}: {on:?}") } };
    has("Kitchens", &["drawings", "3/14", "1", "With client", "P", "4 days late", "Canal Houses"]);
    has("Facade sample", &["bronze", "3/7", "2", "V", "P"]);
    has("Ground floor tenants", &["1/3", "5", "+2"]);
    assert_eq!(row_of(&p, "Glass quote").len(), 4, "its name, its day, its folder, and what is offered to whoever points at it: {:?}", row_of(&p, "Glass quote"));
    let p = full_table("light-rows-all", (412.0, 892.0), true);
    let on = row_of(&p, "Kitchens");
    assert!(on.contains(&"3/14".to_owned()) && on.contains(&"4 days late".to_owned()) && !on.contains(&"Canal Houses".to_owned()), "{on:?}");
}

/// Of a folder: a line under the last row makes another note there, and says how many there are. One tag can be chosen, and a new note
/// has it then.
#[test]
fn a_tag_shows_only_its_rows() {
    for phone in [false, true] {
        let mut p = full_table("dark-rows-all", if phone { (412.0, 892.0) } else { (1240.0, 820.0) }, phone);
        let menu = "plug-table.sandstone-page:tags";
        let rows = |p: &Page| p.rt.elements().iter().filter(|e| !e.exiting && e.key.as_deref().and_then(|k| k.strip_prefix("tt")).is_some_and(|k| u64::from_str_radix(k, 16).is_ok())).count();
        let says = |p: &Page, w: &str| p.rt.elements().iter().any(|e| !e.exiting && e.text.as_deref() == Some(w));
        assert_eq!(rows(&p), 11);
        assert!(says(&p, "11 notes"));
        p.click(menu);
        settle(&mut p);
        p.click("plug-table.sandstone-page:tag lease");
        p.wait(1.0);
        settle(&mut p);
        assert!(p.rt.state.menu.is_none(), "the choice closes the menu");
        assert!(rows(&p) == 1 && says(&p, "1 note") && has(&p, &format!("tt{:x}", id(&p, "Ground floor tenants"))));
        p.click("table-add");
        settle(&mut p);
        p.typed("Ask the baker");
        p.rt.update(|s, tx| { s.changed(tx); s.save_now(); });
        settle(&mut p);
        let new = p.rt.state.note(id(&p, "Ask the baker")).unwrap().clone();
        assert!(new.folder == Some(2) && new.tags == ["lease"], "{new:?}");
        if phone { continue }
        p.key(Key::Escape);
        p.wait(1.0);
        settle(&mut p);
        assert!(rows(&p) == 2 && says(&p, "2 notes"));
        p.click(menu);
        settle(&mut p);
        p.click("plug-table.sandstone-page:tag ");
        p.wait(1.0);
        settle(&mut p);
        assert!(rows(&p) == 12 && says(&p, "12 notes"));
    }
}
