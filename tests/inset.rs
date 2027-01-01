//! Boards, months and drawings inside a note, with real presses, drags and keys.
mod common;

use common::*;
use common::drawn;
use rune::Key;
use sandstone::apps::inset::Inset;
use sandstone::apps::{Id, Page as At, kanban};
use sandstone::doc::{Data, Doc, Kind};
use sandstone::{sample, when};
use std::time::Duration;

const TOWER: u64 = 2;
const HOUSES: u64 = 3;

fn settle(p: &mut Page) {
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    p.frames(4);
}

fn on_screen(p: &Page, key: &str) -> bool {
    p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn rect(p: &Page, key: &str) -> [f32; 4] {
    p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting).unwrap_or_else(|| panic!("{key} is not on screen")).rect
}

fn toast(p: &Page) -> &str {
    p.rt.state.toast.as_ref().map_or("", |t| t.words.as_str())
}

fn id(p: &Page, title: &str) -> u64 {
    p.rt.state.notes.iter().find(|h| h.title == title).unwrap_or_else(|| panic!("no note {title}")).id
}

/// The key of a note where a block draws it.
fn card(p: &Page, block: u64, title: &str) -> String {
    format!("{block:x}-n{:x}", id(p, title))
}

/// A note in Harbour Tower with this block between two lines. Gives the block.
fn with(app: Id, of: u64) -> (Page, u64) {
    let mut p = Page::new(sample::work());
    p.calm = true;
    p.rt.set_viewport((1280.0, 1000.0), 1.0);
    p.rt.update(move |s, tx| {
        s.add_app(app);
        let tower = s.folder(TOWER).map(|f| (f.space, Some(f.id))).unwrap();
        s.note_at(tower, |_| {}, tx);
        let kind = Kind::Inset(Inset { app, of });
        s.doc = Doc::new(vec![Data::new(Kind::Title, "Plan"), text("Before"), Data::new(kind, ""), text("After")]);
        s.changed(tx);
    });
    p.frames(4);
    settle(&mut p);
    let block = p.rt.state.doc.blocks()[2].id;
    (p, block)
}

fn drag(p: &mut Page, from: &str, to: (f32, f32)) {
    let r = rect(p, from);
    let a = (r[0] + 30.0, r[1] + 12.0_f32.min(r[3] / 2.0));
    p.rt.pointer_move(a.0, a.1);
    p.rt.pointer_down(a.0, a.1);
    for i in 1..=10 {
        let k = i as f32 / 10.0;
        p.rt.pointer_move(a.0 + (to.0 - a.0) * k, a.1 + (to.1 - a.1) * k);
        p.frames(1);
    }
    p.rt.pointer_up(to.0, to.1);
    p.frames(3);
}

fn status(p: &Page, title: &str) -> Option<String> {
    p.rt.state.note(id(p, title)).unwrap().status.clone()
}

fn inset(p: &Page, i: usize) -> Inset {
    if let Kind::Inset(x) = p.rt.state.doc.blocks()[i].kind { x } else { panic!("block {i} is {:?}", p.rt.state.doc.blocks()[i].kind) }
}

fn pick(p: &mut Page, block: u64) {
    p.rt.update(move |s, tx| sandstone::pictures::pick(s, block, tx));
    p.frames(3);
}

#[test]
fn slash_puts_a_board_of_the_folder_in_the_note() {
    let mut p = Page::new(sample::work());
    p.calm = true;
    p.rt.update(|s, tx| {
        let tower = s.folder(TOWER).map(|f| (f.space, Some(f.id))).unwrap();
        s.note_at(tower, |_| {}, tx);
    });
    p.frames(3);
    p.typed("Plan").key(Key::Enter).typed("/board").key(Key::Enter);
    p.frames(3);
    assert_eq!(p.body()[..2], ["kanban|", "p|"]);
    assert_eq!(inset(&p, 1), Inset { app: Id::Kanban, of: TOWER });
    p.typed("goes on");
    assert_eq!(p.body()[..2], ["kanban|", "p|goes on"]);
    let block = p.rt.state.doc.blocks()[1].id;
    assert!(on_screen(&p, &card(&p, block, "Facade sample")));
    p.ctrl('z').ctrl('z');
    assert!(!p.body().iter().any(|b| b.starts_with("kanban")), "{:?}", p.body());
}

#[test]
fn slash_finds_each_of_the_three_by_other_words() {
    for (word, app) in [("cards", Id::Kanban), ("month", Id::Calendar), ("diagram", Id::Canvas)] {
        let mut p = page(vec![text("")], 1);
        p.typed(&format!("/{word}")).key(Key::Enter);
        assert_eq!(inset(&p, 1).app, app, "{word}");
    }
}

#[test]
fn a_board_goes_under_a_line_that_has_words() {
    let mut p = page(vec![text("So far ")], 1);
    p.rt.update(|s, _| { let id = s.doc.blocks()[1].id; s.doc.caret(id, 7); });
    p.typed("/kanban").key(Key::Enter);
    assert_eq!(p.body(), ["p|So far ", "kanban|", "p|"]);
}

#[test]
fn a_block_is_there_after_the_note_was_closed() {
    let (mut p, _) = with(Id::Kanban, HOUSES);
    let note = p.rt.state.chosen().unwrap();
    p.rt.update(|s, tx| {
        s.changed(tx);
        s.save_now();
    });
    settle(&mut p);
    p.rt.update(|s, _| s.open_note(1));
    settle(&mut p);
    p.rt.update(move |s, _| s.open_note(note));
    settle(&mut p);
    let i = p.rt.state.doc.blocks().iter().position(|b| matches!(b.kind, Kind::Inset(_))).expect("the block");
    assert_eq!(inset(&p, i), Inset { app: Id::Kanban, of: HOUSES });
}

#[test]
fn a_board_has_the_columns_of_its_folder_and_opens_notes() {
    let (mut p, b) = with(Id::Kanban, HOUSES);
    let c = card(&p, b, "Attic at no. 9");
    assert!(on_screen(&p, &c));
    assert!(!on_screen(&p, &card(&p, b, "Facade sample")), "only what is in the folder");
    p.click(&c);
    p.frames(3);
    assert_eq!(p.rt.state.chosen(), Some(id(&p, "Attic at no. 9")));
}

#[test]
fn a_card_moves_to_another_column_inside_the_note() {
    let (mut p, b) = with(Id::Kanban, TOWER);
    assert_eq!(status(&p, "Stair handrail").as_deref(), Some("ideas"));
    let to = rect(&p, &format!("{b:x}-lane1"));
    let c = card(&p, b, "Stair handrail");
    drag(&mut p, &c, (to[0] + 40.0, to[1] + 60.0));
    assert_eq!(status(&p, "Stair handrail").as_deref(), Some("doing"));
    assert_eq!(toast(&p), "Moved to In progress");
    assert!(p.rt.state.hand.is_none() && p.rt.state.apps.over.is_none());
    assert_eq!(p.rt.state.doc.blocks().len(), 4, "the words are as they were");
    p.click("undo");
    assert_eq!(status(&p, "Stair handrail").as_deref(), Some("ideas"));
}

#[test]
fn a_note_from_the_list_goes_onto_the_board() {
    let (mut p, b) = with(Id::Kanban, TOWER);
    p.rt.update(|s, _| {
        let id = s.notes.iter().find(|h| h.title == "Lobby lighting").unwrap().id;
        s.place(id, |h| h.status = None);
        s.relist();
    });
    // Tall enough for its row in the list.
    p.rt.set_viewport((1280.0, 1200.0), 1.0);
    p.frames(3);
    let to = rect(&p, &format!("{b:x}-lane1"));
    let row = format!("n{:x}", id(&p, "Lobby lighting"));
    drag(&mut p, &row, (to[0] + 40.0, to[1] + 60.0));
    assert_eq!(status(&p, "Lobby lighting").as_deref(), Some("doing"));
}

#[test]
fn the_page_of_kanban_keeps_its_folder_when_a_card_moves_in_a_note() {
    let (mut p, b) = with(Id::Kanban, TOWER);
    p.rt.update(|s, _| s.show_folder(Id::Kanban, Some(HOUSES)));
    let c = id(&p, "Stair handrail");
    p.rt.update(move |s, tx| kanban::put_in(s, Some(b), c, 3, None, tx));
    assert_eq!(status(&p, "Stair handrail").as_deref(), Some("done"));
    assert_eq!(p.rt.state.app_folder(Id::Kanban), Some(HOUSES));
}

#[test]
fn new_on_the_board_makes_a_note_in_its_folder() {
    let (mut p, b) = with(Id::Kanban, HOUSES);
    p.click(&format!("{b:x}-new0"));
    p.frames(3);
    let h = p.rt.state.note(p.rt.state.chosen().unwrap()).unwrap();
    assert_eq!((h.folder, h.status.as_deref()), (Some(HOUSES), Some("c1")));
}

#[test]
fn the_name_chooses_another_folder_and_undo_brings_it_back() {
    let (mut p, b) = with(Id::Kanban, TOWER);
    p.click(&format!("inset-of{b:x}"));
    p.frames(2);
    p.click(&format!("wh{HOUSES:x}"));
    p.frames(3);
    assert_eq!(inset(&p, 2).of, HOUSES);
    assert!(on_screen(&p, &card(&p, b, "Attic at no. 9")));
    p.click(&format!("inset-of{b:x}"));
    p.frames(2);
    p.click("wh-all");
    p.frames(3);
    assert_eq!(inset(&p, 2).folder(), None);
    p.rt.update(|s, _| { s.doc.undo(); });
    assert_eq!(inset(&p, 2).of, HOUSES);
}

#[test]
fn open_goes_to_the_app_on_the_same_folder() {
    let (mut p, b) = with(Id::Kanban, HOUSES);
    p.click(&format!("inset-open{b:x}"));
    p.frames(3);
    assert_eq!(p.rt.state.apps.page, At::One(Id::Kanban));
    assert_eq!(p.rt.state.app_folder(Id::Kanban), Some(HOUSES));
}

#[test]
fn a_month_shows_its_folder_and_turns_by_itself() {
    let (mut p, b) = with(Id::Calendar, TOWER);
    let today = when::today(p.rt.state.offset);
    assert!(on_screen(&p, &format!("{b:x}-cell{today}")));
    assert!(!on_screen(&p, &card(&p, b, "Dinner with Noor")));
    p.click(&format!("inset-next{b:x}"));
    p.click(&format!("inset-next{b:x}"));
    p.frames(2);
    assert!(!on_screen(&p, &format!("{b:x}-cell{today}")));
    let (y, m, _) = when::date(today);
    assert_eq!(sandstone::apps::calendar::name_of(&p.rt.state), format!("{} {y}", when::month_name(m)), "the page of the calendar stays");
    p.click(&format!("inset-prev{b:x}"));
    p.click(&format!("inset-prev{b:x}"));
    p.frames(2);
    assert!(on_screen(&p, &format!("{b:x}-cell{today}")));
}

#[test]
fn a_dated_note_moves_to_another_day_inside_the_note() {
    let (mut p, b) = with(Id::Calendar, TOWER);
    let today = when::today(p.rt.state.offset);
    let n = id(&p, "Facade sample");
    p.rt.update(move |s, _| { s.place(n, |h| h.date = h.date.map(|d| when::Date { day: today, ..d })); });
    p.frames(2);
    // A day of the same month, whatever today is.
    let to = if when::date(today + 1).1 == when::date(today).1 { today + 1 } else { today - 1 };
    let r = rect(&p, &format!("{b:x}-cell{to}"));
    let c = card(&p, b, "Facade sample");
    drag(&mut p, &c, (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0));
    let d = p.rt.state.note(n).unwrap().date.unwrap();
    assert_eq!((d.day, d.minute), (to, Some(600)));
}

#[test]
fn a_day_makes_a_note_in_the_folder_of_the_month() {
    let (mut p, b) = with(Id::Calendar, HOUSES);
    let today = when::today(p.rt.state.offset);
    let here = p.rt.state.chosen();
    p.click(&format!("{b:x}-day{today}"));
    p.typed("Paint the shed\n");
    p.frames(3);
    assert_eq!(p.rt.state.chosen(), here, "the note with the month stays open");
    let h = p.rt.state.notes.iter().find(|h| h.title == "Paint the shed").expect("it is made");
    assert_eq!((h.folder, h.date.map(|d| d.day)), (Some(HOUSES), Some(today)));
}

#[test]
fn a_canvas_is_read_and_shown_and_opens() {
    let (mut p, b) = with(Id::Canvas, 900);
    assert!(p.rt.state.apps.canvas.seen(900).is_some_and(|c| !c.things.is_empty()));
    assert!(rect(&p, &format!("inset-body{b:x}"))[3] > 140.0);
    p.click(&format!("inset-open{b:x}"));
    drawn::rest(&mut p);
    assert!(p.rt.state.in_app(Id::Canvas));
    assert_eq!(drawn::now(&p), 900);
}

#[test]
fn a_new_drawing_is_made_when_somebody_draws() {
    let (mut p, b) = with(Id::Canvas, 77_777);
    let had = p.rt.state.apps.canvas.all.len();
    p.click(&format!("inset-draw{b:x}"));
    drawn::rest(&mut p);
    assert_eq!(p.rt.state.apps.canvas.all.len(), had + 1);
    assert_eq!((drawn::now(&p), drawn::name(&p)), (77_777, "Plan"));
    // It is in the folder of its note, so whoever sees one sees the other.
    let of = p.rt.state.note(id(&p, "Plan")).map(|h| (h.space, h.folder));
    assert!(of.is_some_and(|x| x.1.is_some()) && p.rt.state.canvas(77_777).map(|c| (c.space, c.folder)) == of, "{of:?}");
    // Something is drawn, and the note has it.
    p.rt.paste("Phone -> API");
    drawn::rest(&mut p);
    let note = id(&p, "Plan");
    p.rt.update(move |s, tx| s.read_note(note, tx));
    settle(&mut p);
    settle(&mut p);
    assert!(p.rt.state.apps.canvas.seen(77_777).is_some_and(|c| c.things.len() == 3), "two things and an arrow");
    assert!(!on_screen(&p, &format!("inset-draw{b:x}")));
}

#[test]
fn the_menu_of_a_drawing_has_every_canvas_and_a_new_one() {
    let (mut p, b) = with(Id::Canvas, 900);
    p.click(&format!("inset-of{b:x}"));
    p.frames(2);
    p.click(&format!("in{:x}", 901));
    settle(&mut p);
    assert_eq!(inset(&p, 2).of, 901);
    assert!(p.rt.state.apps.canvas.seen(901).is_some());
    p.click(&format!("inset-of{b:x}"));
    p.frames(2);
    p.click("in-new");
    drawn::rest(&mut p);
    assert!(p.rt.state.in_app(Id::Canvas));
    assert!(![900, 901].contains(&drawn::now(&p)));
}

#[test]
fn a_block_is_picked_removed_and_brought_back_with_the_keys() {
    let (mut p, b) = with(Id::Kanban, TOWER);
    p.rt.update(|s, _| { let id = s.doc.blocks()[1].id; s.doc.caret(id, 6); });
    p.rt.update(|s, tx| tx.focus(sandstone::editor::field_key(s.doc.blocks()[1].id), false));
    p.frames(2);
    p.key(Key::Right);
    p.frames(2);
    assert_eq!(p.rt.state.picked, Some(b));
    p.key(Key::Backspace);
    p.frames(2);
    assert_eq!(p.body(), ["p|Before", "p|After"]);
    assert_eq!(toast(&p), "Block removed");
    p.click("undo");
    p.frames(2);
    assert_eq!(p.body(), ["p|Before", "kanban|", "p|After"]);
}

#[test]
fn arrows_step_over_a_block_and_return_writes_under_it() {
    let (mut p, b) = with(Id::Kanban, TOWER);
    pick(&mut p, b);
    p.key(Key::Down);
    p.frames(2);
    assert_eq!((p.rt.state.picked, p.caret()), (None, (3, 0)));
    pick(&mut p, b);
    p.key(Key::Enter);
    p.typed("under");
    assert_eq!(p.body(), ["p|Before", "kanban|", "p|under", "p|After"]);
}

#[test]
fn a_block_is_copied_and_pasted() {
    let (mut p, b) = with(Id::Calendar, HOUSES);
    pick(&mut p, b);
    p.ctrl('c');
    p.frames(2);
    assert_eq!(toast(&p), "Block copied");
    assert_eq!(p.clip.content().unwrap().text(), "Calendar");
    p.rt.update(|s, tx| {
        let id = s.doc.blocks()[3].id;
        (s.picked, _) = (None, s.doc.caret(id, 5));
        tx.focus(sandstone::editor::field_key(id), false);
    });
    p.frames(2);
    p.ctrl('v').frames(2);
    assert_eq!(p.body(), ["p|Before", "calendar|", "p|After", "calendar|", "p|"]);
    assert_eq!(inset(&p, 4), Inset { app: Id::Calendar, of: HOUSES });
}

#[test]
fn a_block_whose_app_is_gone_offers_it() {
    let (mut p, b) = with(Id::Kanban, TOWER);
    p.rt.update(|s, tx| s.drop_app(Id::Kanban, tx));
    p.frames(3);
    assert!(!on_screen(&p, &card(&p, b, "Facade sample")));
    p.click(&format!("inset-get{b:x}"));
    p.frames(3);
    p.click("add-app");
    p.frames(3);
    assert!(p.rt.state.has_app(Id::Kanban));
    assert!(p.rt.state.in_notes(), "the note stays open");
    assert!(on_screen(&p, &card(&p, b, "Facade sample")));
}

#[test]
fn a_block_whose_folder_is_gone_says_so() {
    let (mut p, b) = with(Id::Kanban, 999_999);
    let words: Vec<String> = p.rt.elements().into_iter().filter_map(|e| e.label).collect();
    assert!(words.iter().any(|w| w == "Folder, A folder that is gone"), "{words:?}");
    assert!(!on_screen(&p, &format!("{b:x}-lane0")));
    p.click(&format!("inset-of{b:x}"));
    p.frames(2);
    p.click(&format!("wh{TOWER:x}"));
    p.frames(3);
    assert!(on_screen(&p, &format!("{b:x}-lane0")));
}

#[test]
fn a_reader_sees_a_board_without_what_changes_it() {
    let (mut p, b) = with(Id::Kanban, TOWER);
    let there = |p: &Page, k: &str| p.rt.elements().iter().any(|e| e.key.as_deref() == Some(&format!("{k}{b:x}")));
    assert!(there(&p, "inset-of") && there(&p, "inset-open"));
    p.rt.update(sandstone::web::open);
    p.frames(3);
    assert!(on_screen(&p, &format!("{b:x}-lane0")));
    assert!(!there(&p, "inset-of") && !there(&p, "inset-open"));
    assert!(!on_screen(&p, &format!("{b:x}-new0")));
}

#[test]
fn a_block_moves_like_any_other() {
    let (mut p, b) = with(Id::Calendar, TOWER);
    pick(&mut p, b);
    p.press(Key::Up, rune::Mods { alt: true, shift: true, ..Default::default() });
    p.frames(2);
    assert_eq!(p.body(), ["calendar|", "p|Before", "p|After"]);
}
