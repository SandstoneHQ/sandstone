//! Apps: the page with all of them, Kanban, Calendar, Tasks and Table, with real presses, drags and keys.
mod common;

use common::*;
use rune::Key;
use sandstone::apps::{Id, Page as At, kanban};
use sandstone::doc::Kind;
use sandstone::library::Scope;
use sandstone::sample;
use sandstone::when::{self, Date};

fn open() -> Page {
    let mut p = Page::new(sample::work());
    p.calm = true;
    p.frames(3);
    p
}

/// A piece of Kanban.
fn kan(key: &str) -> String {
    format!("plug-kanban.sandstone-page:{key}")
}

/// A piece of Tasks.
fn tk(key: &str) -> String {
    format!("plug-tasks.sandstone-page:{key}")
}

fn settle(p: &mut Page) {
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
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

fn focused(p: &Page) -> String {
    p.rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key).unwrap_or_default()
}

fn id(p: &Page, title: &str) -> u64 {
    p.rt.state.notes.iter().find(|h| h.title == title).unwrap_or_else(|| panic!("no note {title}")).id
}

fn key(p: &Page, title: &str) -> String {
    format!("n{:x}", id(p, title))
}

/// A board: the names in each column.
fn lanes(p: &Page, folder: Option<u64>) -> Vec<Vec<String>> {
    kanban::board(&p.rt.state, folder).lanes.iter().map(|l| l.cards.iter().map(|c| c.title.clone()).collect()).collect()
}

/// Takes one thing to a point, slowly enough for everything on the way to see it.
fn drag(p: &mut Page, from: &str, to: (f32, f32)) {
    let r = rect(p, from);
    let a = (r[0] + 30.0, r[1] + 12.0_f32.min(r[3] / 2.0));
    p.rt.pointer_move(a.0, a.1);
    p.rt.pointer_down(a.0, a.1);
    for i in 1..=10 {
        let k = i as f32 / 10.0;
        p.rt.pointer_move(a.0 + (to.0 - a.0) * k, a.1 + (to.1 - a.1) * k);
        p.frames(2);
    }
    p.rt.pointer_up(to.0, to.1);
    p.frames(3);
}

fn shift(p: &mut Page, c: char) {
    p.press(Key::Text(c.to_ascii_uppercase().to_string().into()), SHIFT);
    p.frames(3);
}

fn board() -> Page {
    let mut p = open();
    p.click("side-kanban");
    p.click("app-folder");
    p.click("wh2");
    p.frames(3);
    p
}

fn alt(p: &mut Page, title: &str) {
    let k = key(p, title);
    p.rt.update(move |_, tx| tx.focus(k, true));
    p.frames(2);
}

#[test]
fn the_sidebar_opens_an_app_and_goes_back_to_notes() {
    let mut p = open();
    assert!(on_screen(&p, "side-kanban") && on_screen(&p, "side-calendar") && on_screen(&p, "side-tasks") && !on_screen(&p, "side-table"));
    p.click("side-kanban");
    assert!(p.rt.state.in_app(Id::Kanban) && on_screen(&p, "app") && !on_screen(&p, "list"));
    p.click("side-inbox");
    assert!(p.rt.state.in_notes() && on_screen(&p, "list") && p.rt.state.scope == Scope::Inbox);
    p.click("all-apps");
    assert!(p.rt.state.apps.page == At::Apps && on_screen(&p, "app-kanban") && on_screen(&p, "get-table"));
}

#[test]
fn going_to_the_folder_that_was_open_leaves_the_app() {
    let mut p = open();
    p.click("side-inbox");
    p.click("side-tasks");
    p.click("side-inbox");
    assert!(p.rt.state.in_notes());
}

#[test]
fn an_app_is_added_and_removed_and_both_can_be_undone() {
    let mut p = open();
    p.click("all-apps");
    p.rt.update(|_, tx| tx.scroll_into_view("get-table"));
    p.wait(1.0);
    p.click("get-table");
    assert!(on_screen(&p, "add-app") && !p.rt.state.has_app(Id::Table), "it says first what the app may do");
    p.click("not-now");
    p.wait(0.5);
    assert!(!on_screen(&p, "add-app") && !p.rt.state.has_app(Id::Table));
    p.click("get-table");
    p.key(Key::Enter);
    p.frames(3);
    assert!(p.rt.state.in_app(Id::Table) && toast(&p) == "Table added" && on_screen(&p, "side-table"));
    p.click("app-more");
    p.click("app-remove");
    assert!(p.rt.state.apps.page == At::Apps && toast(&p) == "Table removed. Your notes are unchanged." && !on_screen(&p, "side-table"));
    p.click("undo");
    assert!(p.rt.state.has_app(Id::Table));
}

#[test]
fn the_apps_and_their_folders_are_kept() {
    let dir = std::env::temp_dir().join(format!("sandstone-apps-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("notes.db");
    let mut p = Page::new(sandstone::app::App::at(&path));
    p.frames(3);
    p.rt.state.add_folder_to("Work", None, None);
    let f = p.rt.state.folders[0].id;
    p.rt.update(|s, tx| s.drop_app(Id::Tasks, tx));
    p.rt.state.add_app(Id::Table);
    p.rt.state.show_folder(Id::Table, Some(f));
    settle(&mut p);
    drop(p);
    let p = Page::new(sandstone::app::App::at(&path));
    let s = &p.rt.state;
    assert!(s.has_app(Id::Table) && !s.has_app(Id::Tasks) && s.has_app(Id::Kanban));
    assert_eq!(s.app_folder(Id::Table), Some(f));
    drop(p);
    // The notes are closed beside the window, and Windows removes no file that is still open.
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn keys_open_apps_and_offer_the_ones_that_are_not_there() {
    let mut p = open();
    p.click("side-all");
    p.typed("gk");
    assert!(p.rt.state.in_app(Id::Kanban));
    p.typed("gc");
    assert!(p.rt.state.in_app(Id::Calendar));
    p.typed("gt");
    assert!(p.rt.state.in_app(Id::Tasks));
    p.typed("gp");
    assert!(p.rt.state.apps.page == At::Apps);
    p.typed("gb");
    p.frames(2);
    assert!(on_screen(&p, "add-app"), "Table isn't added");
}

#[test]
fn the_same_key_does_what_the_open_app_says() {
    let mut p = open();
    let n = p.rt.state.notes.len();
    p.click("side-tasks");
    settle(&mut p);
    p.typed("n");
    p.frames(2);
    assert_eq!(focused(&p), tk("field:new"));
    assert_eq!(p.rt.state.notes.len(), n);
    p.key(Key::Escape);
    p.click("side-all");
    p.typed("n");
    assert_eq!(p.rt.state.notes.len(), n + 1, "in the notes it is a new note");
}

#[test]
fn keys_of_an_app_do_not_reach_the_note_behind_it() {
    let mut p = open();
    let was = p.body();
    let first = p.rt.state.chosen();
    p.click("side-calendar");
    p.typed("idd").key(Key::Backspace).typed("u");
    p.frames(3);
    assert_eq!(p.body(), was);
    assert!(p.rt.state.in_app(Id::Calendar) && p.rt.state.chosen() == first);
}

#[test]
fn two_apps_can_have_the_same_key_and_an_app_and_the_notes_too() {
    let mut p = open();
    assert!(p.rt.state.keys.give("kanban_add", "x").is_none(), "that is Tick in Tasks");
    assert!(p.rt.state.keys.give("kanban_add", "m").is_none(), "that is Move in the notes");
    let lost = p.rt.state.keys.give("kanban_up", "shift+l").expect("both are in Kanban");
    assert_eq!(lost.name, "Move card to the next status");
    let lost = p.rt.state.keys.give("kanban_read", "g i").expect("both work everywhere");
    assert_eq!(lost.name, "Go to Inbox");
}

#[test]
fn a_board_has_the_notes_of_a_folder_with_a_status() {
    let p = board();
    assert_eq!(lanes(&p, Some(2)), [vec!["Stair handrail", "Lobby lighting"], vec!["Facade sample", "Weekly review", "Window supplier", "Planning drawings"],
        vec!["Ground floor tenants", "Fire strategy"], vec!["Roof plant room", "Structural survey"]]);
    let b = kanban::board(&p.rt.state, None);
    assert!(b.mixed && b.lanes.iter().map(|l| l.column.name.as_str()).eq(["Backlog", "In progress", "Review", "Done"]), "folders with other columns are on the same stages");
    assert_eq!(b.lanes[0].cards.len(), 4);
    let b = kanban::board(&p.rt.state, Some(3));
    assert!(!b.mixed && b.lanes[1].column.name == "Drawing");
}

#[test]
fn a_board_inside_what_is_shown_keeps_its_columns() {
    let mut p = board();
    // Only the cards of the folder with its own columns are left.
    let own = p.rt.state.folder(3).unwrap().columns.clone().unwrap();
    let others: Vec<u64> = p.rt.state.notes.iter().filter(|h| h.status.is_some() && !h.folder.is_some_and(|f| f == 3 || p.rt.state.folder(f).unwrap().parent == Some(3))).map(|h| h.id).collect();
    assert!(!others.is_empty());
    p.rt.state.show_folder(Id::Kanban, None);
    p.rt.invalidate();
    p.frames(3);
    assert!(p.rt.elements().iter().any(|e| e.key.as_deref() == Some(kan("board 3").as_str())), "with more than one, each is a click away");
    p.click(&kan("board 3"));
    assert_eq!(p.rt.state.app_folder(Id::Kanban), Some(3));
    p.rt.state.notes.retain(|h| !others.contains(&h.id));
    let b = kanban::board(&p.rt.state, None);
    assert!(!b.mixed && b.folder == Some(3), "it is that board, so a new card goes there");
    assert!(b.lanes.iter().map(|l| &l.column.name).eq(own.iter().map(|c| &c.name)));
}

#[test]
fn a_card_is_dragged_to_a_place_in_another_column() {
    let mut p = board();
    let (a, b) = (key(&p, "Stair handrail"), key(&p, "Fire strategy"));
    let to = rect(&p, &b);
    drag(&mut p, &a, (to[0] + 60.0, to[1] + 6.0));
    assert_eq!(lanes(&p, Some(2))[2], ["Ground floor tenants", "Stair handrail", "Fire strategy"]);
    assert_eq!(lanes(&p, Some(2))[0], ["Lobby lighting"]);
    assert_eq!(toast(&p), "Moved to Review");
    assert!(p.rt.state.in_app(Id::Kanban), "a drag doesn't open the card");
    p.click("undo");
    assert_eq!(lanes(&p, Some(2))[0], ["Stair handrail", "Lobby lighting"]);
}

#[test]
fn a_card_is_dragged_under_the_last_one_and_within_its_column() {
    let mut p = board();
    let r = rect(&p, "lane3");
    let a = key(&p, "Lobby lighting");
    drag(&mut p, &a, (r[0] + 60.0, r[1] + r[3] + 80.0));
    assert_eq!(lanes(&p, Some(2))[3], ["Roof plant room", "Structural survey", "Lobby lighting"], "the column goes on under its last card");
    let a = key(&p, "Facade sample");
    let to = rect(&p, &key(&p, "Planning drawings"));
    drag(&mut p, &a, (to[0] + 60.0, to[1] + 6.0));
    assert_eq!(lanes(&p, Some(2))[1], ["Weekly review", "Window supplier", "Facade sample", "Planning drawings"]);
}

#[test]
fn a_card_can_still_be_dragged_to_a_folder() {
    let mut p = board();
    let r = rect(&p, "folder7");
    let a = key(&p, "Stair handrail");
    drag(&mut p, &a, (r[0] + 60.0, r[1] + 14.0));
    assert_eq!(p.rt.state.note(id(&p, "Stair handrail")).unwrap().folder, Some(7));
}

#[test]
fn many_moves_between_the_same_two_cards_keep_the_order() {
    let mut p = board();
    for i in 0..120 {
        let who = if i % 2 == 0 { "Lobby lighting" } else { "Stair handrail" };
        let (a, b) = (id(&p, who), id(&p, "Fire strategy"));
        p.rt.update(move |s, tx| kanban::put(s, Some(2), a, 2, Some(b), tx));
        let l = &lanes(&p, Some(2))[2];
        assert_eq!(l[l.len() - 2..], [who, "Fire strategy"], "move {i}");
    }
}

#[test]
fn keys_move_the_card_and_the_keyboard_goes_with_it() {
    let mut p = board();
    alt(&mut p, "Stair handrail");
    shift(&mut p, 'l');
    assert_eq!(lanes(&p, Some(2))[1].last().unwrap(), "Stair handrail");
    assert_eq!(focused(&p), key(&p, "Stair handrail"));
    shift(&mut p, 'k');
    assert_eq!(lanes(&p, Some(2))[1], ["Facade sample", "Weekly review", "Window supplier", "Stair handrail", "Planning drawings"]);
    shift(&mut p, 'j');
    shift(&mut p, 'j');
    assert_eq!(lanes(&p, Some(2))[1].last().unwrap(), "Stair handrail");
    shift(&mut p, 'h');
    shift(&mut p, 'h');
    assert_eq!(lanes(&p, Some(2))[0], ["Lobby lighting", "Stair handrail"]);
}

#[test]
fn h_j_k_l_go_from_card_to_card_and_on_to_the_sidebar() {
    let mut p = board();
    p.key(Key::Escape);
    p.typed("j");
    let first = focused(&p);
    assert!(first.starts_with('n') || first.starts_with("lane") || first.starts_with(&kan("column")), "{first}");
    alt(&mut p, "Stair handrail");
    p.typed("j");
    assert_eq!(focused(&p), key(&p, "Lobby lighting"));
    p.typed("l");
    let to = focused(&p);
    assert!(rect(&p, &to)[0] > rect(&p, "lane1")[0], "{to}");
    alt(&mut p, "Lobby lighting");
    p.typed("h");
    p.frames(2);
    assert_eq!(focused(&p), "side-kanban");
    p.typed("l");
    p.frames(2);
    assert!(rect(&p, &focused(&p))[0] >= rect(&p, "app")[0]);
}

#[test]
fn a_new_card_starts_in_its_column_and_folder() {
    let mut p = board();
    p.click("new2");
    p.wait(1.0);
    p.typed("Lift shaft");
    p.key(Key::Enter);
    p.wait(1.0);
    let h = p.rt.state.note(id(&p, "Lift shaft")).unwrap().clone();
    assert!(!p.rt.state.in_notes() && h.folder == Some(2) && h.status.as_deref() == Some("review"));
    assert_eq!(lanes(&p, Some(2))[2].last().unwrap(), "Lift shaft");
}

#[test]
fn a_card_opens_its_note_in_a_list_that_has_it() {
    let mut p = board();
    p.click(&key(&p, "Fire strategy"));
    settle(&mut p);
    assert!(p.rt.state.in_notes() && p.rt.state.open.as_ref().unwrap().title == "Fire strategy");
    let k = key(&p, "Fire strategy");
    assert!(on_screen(&p, &k));
}

/// Presses something in the menu of a column that is open.
fn does(p: &mut Page, what: &str) {
    let k = p.rt.elements().into_iter().filter_map(|e| e.key).find(|k| k.starts_with(&kan("column ")) && k.ends_with(&format!(" {what}"))).unwrap_or_else(|| panic!("no {what} in the menu"));
    p.click(&k);
}

fn column(p: &mut Page, i: usize) {
    // Its button shows when the pointer is over the column.
    let r = rect(p, &format!("lane{i}"));
    p.rt.pointer_move(r[0] + 40.0, r[1] + 20.0);
    p.wait(0.3);
    let id = kanban::board(&p.rt.state, p.rt.state.app_folder(Id::Kanban)).lanes[i].column.id.clone();
    p.click(&kan(&format!("column {id}")));
}

#[test]
fn columns_get_a_name_a_stage_a_place_and_company() {
    let mut p = board();
    column(&mut p, 1);
    p.ctrl('a');
    p.typed("Drawing\n");
    p.frames(3);
    let names = |p: &Page| p.rt.state.columns(Some(2)).iter().map(|c| c.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&p), ["Backlog", "Drawing", "Review", "Done"]);
    assert_eq!(p.rt.state.columns(Some(3))[1].name, "Drawing");
    column(&mut p, 1);
    does(&mut p, "right");
    assert_eq!(names(&p), ["Backlog", "Review", "Drawing", "Done"]);
    p.wait(0.3);
    column(&mut p, 0);
    does(&mut p, "after");
    p.frames(3);
    assert!(focused(&p).starts_with(&kan("field:name")), "it waits for its name, {}", focused(&p));
    p.typed("Next\n");
    assert_eq!(names(&p), ["Backlog", "Next", "Review", "Drawing", "Done"]);
    p.wait(0.3);
    column(&mut p, 1);
    p.click(&kan("stage-review"));
    assert_eq!(p.rt.state.columns(Some(2))[1].stage, sandstone::stage::Stage::Review);
}

#[test]
fn a_column_that_goes_leaves_its_cards_beside_it() {
    let mut p = board();
    column(&mut p, 2);
    does(&mut p, "remove");
    p.frames(3);
    assert_eq!(toast(&p), "Review removed. Its cards are in In progress");
    assert_eq!(lanes(&p, Some(2)).len(), 3);
    assert_eq!(lanes(&p, Some(2))[1].len(), 6);
    p.click("undo");
    assert_eq!(lanes(&p, Some(2))[2], ["Ground floor tenants", "Fire strategy"]);
}

#[test]
fn the_last_column_stays() {
    let mut p = board();
    for _ in 0..3 {
        column(&mut p, 0);
        does(&mut p, "remove");
        p.wait(0.4);
    }
    column(&mut p, 0);
    assert!(!p.rt.elements().iter().any(|e| e.key.as_ref().is_some_and(|k| k.starts_with(&kan("column ")) && k.ends_with(" remove"))) && lanes(&p, Some(2))[0].len() == 10);
}

#[test]
fn a_note_is_put_on_the_board_from_its_own_page() {
    let mut p = open();
    assert_eq!(p.rt.state.open.as_ref().unwrap().title, "Design brief");
    p.click("add-detail");
    p.click("add-status");
    assert_eq!(p.rt.state.open.as_ref().unwrap().status.as_deref(), Some("ideas"));
    assert_eq!(lanes(&p, Some(2))[0].last().unwrap(), "Design brief", "after those that were there");
}

/// What Calendar drew, by what a press on it says.
fn cal(k: &str) -> String {
    format!("plug-calendar.sandstone-page:{k}")
}

/// Calendar, with what is in it.
fn calendar() -> Page {
    let mut p = open();
    p.calm = true;
    p.click("side-calendar");
    settle(&mut p);
    p
}

#[test]
fn the_calendar_moves_by_months_with_buttons_and_keys() {
    let mut p = calendar();
    let (y, m, _) = when::date(when::today(p.rt.state.offset));
    let name = |y: i64, m: i64| format!("{} {}", when::month_name((m - 1).rem_euclid(12) + 1), y + (m - 1).div_euclid(12));
    let shown = |p: &Page| sandstone::apps::calendar::name_of(&p.rt.state);
    assert_eq!(shown(&p), name(y, m));
    p.click(&cal("next"));
    p.typed("]");
    settle(&mut p);
    assert_eq!(shown(&p), name(y, m + 2));
    p.typed("[[[");
    settle(&mut p);
    assert_eq!(shown(&p), name(y, m - 1));
    // It is where it was left.
    p.click("side-all");
    p.click("side-calendar");
    settle(&mut p);
    assert_eq!(shown(&p), name(y, m - 1));
    p.click(&cal("today"));
    settle(&mut p);
    assert_eq!(shown(&p), name(y, m));
    p.typed("]t");
    settle(&mut p);
    assert_eq!(shown(&p), name(y, m));
}

/// The calendar with Weekly review alone on its day. On some days of the week so many of the samples fall on it that it
/// is behind "3 more".
fn calendar_with_room() -> Page {
    let mut p = calendar();
    let mine = id(&p, "Weekly review");
    let day = p.rt.state.note(mine).unwrap().date.unwrap().day;
    let others: Vec<u64> = p.rt.state.notes.iter().filter(|h| h.id != mine && h.date.is_some_and(|d| d.day == day)).map(|h| h.id).collect();
    p.rt.update(move |s, _| for id in others { s.set_date(id, None) });
    settle(&mut p);
    // It hears of changes at most every 0.7 seconds.
    p.wait(1.0);
    p
}

#[test]
fn an_entry_is_dragged_to_another_day_and_keeps_its_hour() {
    let mut p = calendar_with_room();
    let today = when::today(p.rt.state.offset);
    let was = p.rt.state.note(id(&p, "Weekly review")).unwrap().date.unwrap();
    // At the end of a month it is in the next one.
    let a = key(&p, "Weekly review");
    if !on_screen(&p, &a) { p.typed("]"); settle(&mut p); }
    // A day on the page that has nothing yet.
    let to = (today - 25..today + 45).find(|d| on_screen(&p, &format!("cell{d}")) && p.rt.state.notes.iter().all(|h| h.date.is_none_or(|x| x.day != *d))).unwrap();
    let r = rect(&p, &format!("cell{to}"));
    drag(&mut p, &a, (r[0] + 30.0, r[1] + 50.0));
    let now = p.rt.state.note(id(&p, "Weekly review")).unwrap().date.unwrap();
    assert_eq!((now.day, now.minute), (to, was.minute));
    assert!(toast(&p).starts_with("Moved to "));
    p.click("undo");
    assert_eq!(p.rt.state.note(id(&p, "Weekly review")).unwrap().date.unwrap(), was);
}

#[test]
fn a_day_starts_a_note_with_that_date() {
    let mut p = calendar();
    let day = when::today(p.rt.state.offset);
    p.click(&format!("day{day}"));
    p.typed("Boiler\n");
    p.frames(3);
    let h = p.rt.state.note(id(&p, "Boiler")).unwrap();
    assert!(h.date.unwrap() == Date { day, minute: None } && h.folder.is_none() && !p.rt.state.in_notes(), "the calendar stays");
    // Beside the number too, and with an hour.
    let beside = if on_screen(&p, &format!("cell{}", day - 1)) { day - 1 } else { day + 1 };
    let r = rect(&p, &format!("cell{beside}"));
    let (x, y) = (r[0] + r[2] - 8.0, r[1] + r[3] - 8.0);
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    p.frames(3);
    p.typed("Lunch with Ana at 13:00\n");
    p.frames(3);
    let lunch = id(&p, "Lunch with Ana");
    assert_eq!(p.rt.state.note(lunch).unwrap().date.unwrap(), Date { day: beside, minute: Some(780) });
    p.wait(0.5);
    settle(&mut p);
    assert!(on_screen(&p, &format!("n{lunch:x}")), "it is there at once");
    // The button over the page, for who doesn't know that a day can be pressed.
    p.click("new-event");
    p.typed("Bank\n");
    p.frames(3);
    assert_eq!(p.rt.state.note(id(&p, "Bank")).unwrap().date.unwrap().day, day);
    p.click("new-event");
    p.key(Key::Escape);
    assert!(p.rt.state.menu.is_none());
}

#[test]
fn a_day_in_the_calendar_of_a_folder_puts_it_in_that_folder() {
    let mut p = calendar();
    p.rt.update(|s, _| s.show_folder(Id::Calendar, Some(3)));
    settle(&mut p);
    p.click("new-event");
    p.typed("Paint the shed\n");
    settle(&mut p);
    let h = p.rt.state.note(id(&p, "Paint the shed")).unwrap();
    assert_eq!(h.folder, Some(3));
}

#[test]
fn a_task_written_in_a_folder_is_in_that_folder() {
    let mut p = tasks();
    p.click("app-folder");
    p.click("wh3");
    p.frames(3);
    p.click(&tk("field:new"));
    p.typed("Oil the hinges\nBuy screws\n");
    settle(&mut p);
    for words in ["Oil the hinges", "Buy screws"] { assert!(on_screen(&p, &format!("tick{:x}", block(&p, words))), "{words} is on the page it was written on"); }
    let note = p.rt.state.apps.tasks.all.iter().find(|t| t.data.text == "Oil the hinges").unwrap().note;
    let h = p.rt.state.note(note).unwrap();
    assert_eq!((h.title.as_str(), h.folder), ("Tasks", Some(3)));
    assert_eq!(p.rt.state.notes.iter().filter(|h| h.title == "Tasks").count(), 1);
    // Without a folder they go where they always went.
    p.click("app-folder");
    let top = p.rt.find(&tk("field:new"));
    p.click("wh-all");
    p.wait(0.5);
    assert_eq!(p.rt.find(&tk("field:new")), top, "the page stays at its top when more comes in above what was there");
    p.click(&tk("field:new"));
    p.typed("Call Ana\n");
    settle(&mut p);
    assert_eq!(p.rt.state.note(id(&p, "My tasks")).unwrap().folder, None);
}

#[test]
fn folders_are_hidden_in_the_calendar_and_shown_again() {
    let mut p = calendar();
    assert!(on_screen(&p, "soon64") && !on_screen(&p, &cal("all")));
    p.click(&cal("hide -/2"));
    settle(&mut p);
    assert!(!on_screen(&p, "soon64"));
    p.click(&cal("all"));
    settle(&mut p);
    assert!(on_screen(&p, "soon64"));
    // From the menu of a folder there is only that one.
    let r = rect(&p, "folder7");
    p.rt.secondary_down(r[0] + 40.0, r[1] + 10.0);
    p.rt.secondary_up(r[0] + 40.0, r[1] + 10.0);
    p.frames(3);
    p.click("m-cal");
    p.frames(3);
    let today = when::today(p.rt.state.offset);
    let all: Vec<_> = sandstone::apps::calendar::dated(&p.rt.state, p.rt.state.page_folder(), &Default::default(), &(today - 400..=today + 400)).into_values().flatten().map(|x| match x { sandstone::apps::calendar::Item::Note(h, _) => h.title.clone(), _ => "not a note".into() }).collect();
    assert_eq!(all, ["Talk at the school"]);
}

#[test]
fn a_full_day_lists_the_rest() {
    let mut p = calendar();
    let day = when::today(p.rt.state.offset) + 3;
    if !on_screen(&p, &format!("cell{day}")) { p.typed("]"); settle(&mut p); }
    p.click(&format!("more{day}"));
    let glass = id(&p, "Dinner with Noor");
    p.click(&format!("on{glass:x}"));
    settle(&mut p);
    assert_eq!(p.rt.state.open.as_ref().unwrap().title, "Dinner with Noor");
}

#[test]
fn d_sets_the_date_of_the_card_or_the_note() {
    let mut p = board();
    alt(&mut p, "Fire strategy");
    p.typed("d");
    p.frames(2);
    p.typed("tomorrow\n");
    p.frames(3);
    let day = when::today(p.rt.state.offset) + 1;
    assert_eq!(p.rt.state.note(id(&p, "Fire strategy")).unwrap().date.unwrap().day, day);
}

fn tasks() -> Page {
    let mut p = open();
    p.click("side-tasks");
    settle(&mut p);
    p
}

fn block(p: &Page, words: &str) -> u64 {
    p.rt.state.apps.tasks.all.iter().find(|t| t.data.text == words).unwrap_or_else(|| panic!("no task {words}")).data.id
}

#[test]
fn a_task_is_ticked_in_its_note() {
    let mut p = tasks();
    let (a, b) = (block(&p, "Charge the laser"), block(&p, "Confirm the window supplier"));
    assert!(!p.rt.state.apps.tasks.all.iter().any(|t| t.note == 99));
    p.click(&format!("tick{a:x}"));
    p.click(&format!("tick{b:x}"));
    assert!(on_screen(&p, &format!("tick{a:x}")), "it stays where it was");
    settle(&mut p);
    p.rt.state.open_note(109);
    settle(&mut p);
    assert_eq!(p.body()[1], "done0|Charge the laser");
    p.rt.state.open_note(1);
    settle(&mut p);
    assert!(p.body().contains(&"done0|Confirm the window supplier".to_owned()), "the open note too");
    p.click("side-tasks");
    settle(&mut p);
    assert!(!on_screen(&p, &format!("tick{a:x}")), "gone the next time");
    p.click(&tk("done"));
    p.frames(3);
    let r = p.rt.state.apps.tasks.all.iter().find(|t| t.data.id == a).unwrap();
    assert!(matches!(r.data.kind, Kind::Todo { done: true, .. }));
}

#[test]
fn a_task_without_a_note_goes_to_one_of_its_own() {
    let mut p = tasks();
    p.click(&tk("field:new"));
    p.typed("Buy screws\nCall Ana\n");
    settle(&mut p);
    let note = id(&p, "My tasks");
    assert_eq!(p.rt.state.notes.iter().filter(|h| h.title == "My tasks").count(), 1);
    assert!(on_screen(&p, &format!("tick{:x}", block(&p, "Call Ana"))));
    p.rt.state.open_note(note);
    settle(&mut p);
    assert_eq!(p.body(), ["todo0|Buy screws", "todo0|Call Ana"]);
    p.click("side-tasks");
    settle(&mut p);
    p.click(&tk("field:new"));
    p.typed("Third\n");
    settle(&mut p);
    assert_eq!(p.body().last().unwrap(), "todo0|Third", "the note that is open has it at once");
}

#[test]
fn tasks_are_those_of_the_chosen_folder_and_never_from_the_trash() {
    let mut p = tasks();
    p.click("app-folder");
    p.click("wh3");
    p.frames(3);
    assert!(on_screen(&p, &format!("tick{:x}", block(&p, "Charge the laser"))) && !on_screen(&p, "n1"));
    p.rt.update(|s, tx| s.trash(109, tx));
    p.wait(0.8);
    settle(&mut p);
    assert!(p.rt.state.apps.tasks.all.iter().all(|t| t.note != 109));
}

#[test]
fn tasks_come_back_with_their_note() {
    let mut p = tasks();
    let a = block(&p, "Charge the laser");
    let key = format!("tick{a:x}");
    p.rt.update(|s, tx| s.trash(109, tx));
    p.wait(0.8);
    assert!(!on_screen(&p, &key));
    p.click("undo");
    p.wait(0.8);
    assert!(on_screen(&p, &key), "the note is back, and so is this");
    // What is written in the note meanwhile is here too.
    p.rt.state.open_note(109);
    settle(&mut p);
    p.rt.update(|s, tx| { let b = s.doc.blocks()[2].id; s.doc.caret(b, 0); tx.focus(sandstone::editor::field_key(b), false) });
    p.typed("Now ");
    p.click("side-tasks");
    settle(&mut p);
    block(&p, "Now Charge the laser");
    assert!(on_screen(&p, &key));
}

#[test]
fn what_was_just_ticked_goes_when_something_else_is_shown() {
    let mut p = tasks();
    let a = block(&p, "Charge the laser");
    let key = format!("tick{a:x}");
    let open = |p: &Page| p.rt.elements().iter().filter_map(|e| e.text.as_deref()).find(|t| t.ends_with(" open")).unwrap().split(' ').next().unwrap().parse::<usize>().unwrap();
    let n = open(&p);
    p.click(&key);
    assert!(on_screen(&p, &key) && open(&p) == n - 1, "it says so at once");
    p.press(Key::Text("d".into()), rune::Mods { shift: true, ..rune::Mods::NONE });
    assert!(on_screen(&p, &key), "with what is done");
    // The button is above what is in sight now.
    p.press(Key::Text("d".into()), rune::Mods { shift: true, ..rune::Mods::NONE });
    settle(&mut p);
    assert!(!on_screen(&p, &key), "and not without");
}

#[test]
fn x_ticks_the_task_with_the_keyboard() {
    let mut p = tasks();
    let a = block(&p, "Charge the laser");
    p.rt.update(move |_, tx| tx.focus(format!("tick{a:x}"), true));
    p.frames(2);
    p.typed("x");
    p.frames(3);
    let done = |p: &Page| matches!(p.rt.state.apps.tasks.all.iter().find(|t| t.data.id == a).unwrap().data.kind, Kind::Todo { done: true, .. });
    assert!(done(&p) && focused(&p) == format!("tick{a:x}"));
    p.typed("x");
    assert!(!done(&p));
}

#[test]
fn only_the_box_ticks_a_task_and_its_words_open_it() {
    let mut p = tasks();
    let a = block(&p, "Charge the laser");
    let done = |p: &Page| matches!(p.rt.state.apps.tasks.all.iter().find(|t| t.data.id == a).unwrap().data.kind, Kind::Todo { done: true, .. });
    p.click(&format!("task{a:x}"));
    settle(&mut p);
    settle(&mut p);
    assert!(!done(&p) && p.rt.state.peek.is_some() && on_screen(&p, "peek-close"), "its note is over the page");
    assert_eq!(p.rt.state.open.as_ref().map(|h| h.id), Some(109));
    assert!(p.rt.state.doc.blocks().iter().any(|b| b.id == a));
    p.click("peek-close");
    settle(&mut p);
    assert!(p.rt.state.peek.is_none() && !done(&p) && on_screen(&p, &format!("task{a:x}")));
    p.click(&format!("tick{a:x}"));
    assert!(done(&p) && p.rt.state.peek.is_none());
}

/// A card with a due date is something to do, so it is among the tasks, and its box is the Done column of its board.
#[test]
fn a_card_that_is_to_do_is_among_the_tasks() {
    let mut p = open();
    let (n, today) = (id(&p, "Kitchens"), when::today(p.rt.state.offset));
    p.rt.update(move |s, _| { s.place(n, |h| h.date = None); });
    p.click("side-tasks");
    settle(&mut p);
    let (card, done) = (format!("card{n:x}"), format!("done{n:x}"));
    assert!(!on_screen(&p, &card), "without a day and without anybody it is only on its board");
    p.rt.update(move |s, _| { s.place(n, |h| h.date = Some(when::Date { day: today - 2, minute: None })); });
    // Pages hear of changes made elsewhere within a second.
    p.frames(2);
    p.wait(0.8);
    settle(&mut p);
    let says = |p: &Page, w: &str| p.rt.elements().iter().any(|e| e.text.as_deref() == Some(w) && !e.exiting);
    let column = p.rt.state.column(p.rt.state.note(n).unwrap()).unwrap().name.clone();
    assert!(on_screen(&p, &card) && says(&p, "Late") && says(&p, "2 days late") && says(&p, &column) && says(&p, "Canal Houses"));
    // Its words open it over the page.
    p.click(&card);
    settle(&mut p);
    settle(&mut p);
    assert!(p.rt.state.peek.is_some() && p.rt.state.open.as_ref().is_some_and(|h| h.id == n));
    p.click("peek-close");
    settle(&mut p);
    // Its box puts it in Done, where it was a moment ago it stays until the page is opened again, and a second press takes that back.
    let place = |p: &Page| { let h = p.rt.state.note(n).unwrap(); (p.rt.state.column(h).unwrap().stage, h.status.clone(), h.place) };
    let was = place(&p);
    p.click(&done);
    settle(&mut p);
    assert_eq!(place(&p).0, sandstone::stage::Stage::Done);
    assert!(on_screen(&p, &card));
    p.click(&done);
    settle(&mut p);
    assert_eq!(place(&p), was);
    p.click(&done);
    settle(&mut p);
    p.click("side-kanban");
    settle(&mut p);
    p.click("side-tasks");
    settle(&mut p);
    assert!(!on_screen(&p, &card), "it is done");
    p.click(&tk("done"));
    settle(&mut p);
    assert!(on_screen(&p, &card));
}

#[test]
fn work_is_by_day_or_by_folder() {
    let mut p = open();
    let (n, today) = (id(&p, "Kitchens"), when::today(p.rt.state.offset));
    p.rt.update(move |s, _| { s.place(n, |h| h.date = Some(when::Date { day: today + 1, minute: None })); });
    p.click("side-tasks");
    settle(&mut p);
    let a = block(&p, "Charge the laser");
    let y = |p: &Page, w: &str| p.rt.elements().iter().filter(|e| e.text.as_deref() == Some(w) && !e.exiting && e.path.contains("list")).map(|e| e.rect[1]).fold(f32::MAX, f32::min);
    assert!(y(&p, "Next 7 days") < rect(&p, &format!("card{n:x}"))[1]);
    p.click(&tk("by folder"));
    settle(&mut p);
    // Both are in Canal Houses, the card first because it has a day.
    let (head, card, task) = (y(&p, "Canal Houses"), rect(&p, &format!("card{n:x}"))[1], rect(&p, &format!("task{a:x}"))[1]);
    assert!(head < card && card < task && y(&p, "Next 7 days") == f32::MAX, "{head} {card} {task}");
}

/// A press on the picture, on the name or beside it opens an app, and the three dots at its end only their menu.
#[test]
fn all_of_an_apps_box_opens_it() {
    for (across, down) in [(0.5, 0.3), (0.3, 0.85), (0.12, 0.85), (0.7, 0.95)] {
        let mut p = open();
        p.rt.state.apps.page = At::Apps;
        p.frames(3);
        let r = rect(&p, "app-tasks");
        assert!(r[3] > 230.0, "the box is the picture and what is under it: {r:?}");
        let (x, y) = (r[0] + r[2] * across, r[1] + r[3] * down);
        p.rt.pointer_move(x, y);
        p.rt.pointer_down(x, y);
        p.rt.pointer_up(x, y);
        p.frames(3);
        assert!(p.rt.state.apps.page == At::One(Id::Tasks), "at {across} {down}");
    }
    let mut p = open();
    p.rt.state.apps.page = At::Apps;
    p.frames(3);
    p.click("about-tasks");
    p.frames(3);
    assert!(p.rt.state.apps.page == At::Apps && p.rt.state.menu.is_some());
}

#[test]
fn all_of_a_row_in_the_table_opens_its_note() {
    let mut p = table();
    let n = id(&p, "Kitchens");
    let (row, name) = (rect(&p, &format!("n{n:x}")), rect(&p, &format!("tt{n:x}")));
    // At its right end, where it says when the note was edited.
    let (x, y) = (row[0] + row[2] - 30.0, row[1] + row[3] / 2.0);
    assert!(x > name[0] + name[2] + 100.0);
    p.rt.pointer_move(x, y);
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    settle(&mut p);
    assert!(p.rt.state.peek.is_some() && p.rt.state.open.as_ref().is_some_and(|h| h.id == n));
    p.click("peek-close");
    settle(&mut p);
    p.click(&format!("ts{n:x}"));
    p.frames(2);
    assert!(p.rt.state.peek.is_none() && p.rt.state.menu.is_some(), "its status is changed right there");
}

/// A note made to be filled in has checkboxes without words, which are nothing to do yet.
#[test]
fn an_empty_checkbox_is_not_in_tasks() {
    let mut p = open();
    let n = id(&p, "Kitchens");
    p.rt.state.open_note(n);
    settle(&mut p);
    let last = p.rt.state.doc.blocks().last().unwrap();
    let (last, end) = (last.id, last.edit.text.len());
    p.rt.update(move |s, tx| {
        s.doc.caret(last, end);
        tx.focus(sandstone::editor::field_key(last), false);
    });
    p.frames(2);
    p.key(Key::Enter);
    p.frames(2);
    // Its last line is a checkbox, so the next one is too.
    assert!(matches!(p.rt.state.doc.blocks().last().unwrap().kind, Kind::Todo { .. }));
    let empty = p.rt.state.doc.focus().unwrap();
    p.rt.update(|s, tx| s.open_app(Id::Tasks, tx));
    settle(&mut p);
    assert!(p.rt.state.apps.tasks.all.iter().any(|t| t.data.id == empty), "it is in its note");
    assert!(!on_screen(&p, &format!("tick{empty:x}")) && on_screen(&p, &format!("tick{:x}", block(&p, "Charge the laser"))));
}

#[test]
fn the_calendar_says_when_and_which_month() {
    let mut p = open();
    p.click("side-calendar");
    settle(&mut p);
    let today = when::today(p.rt.state.offset);
    let (y, m, _) = when::date(today);
    let day = when::day(y, m, 10).unwrap();
    p.rt.update(move |s, tx| s.note_at((None, None), |h| (h.title, h.date) = ("Lunch with the whole team".into(), Some(when::Date { day, minute: Some(750) })), tx));
    settle(&mut p);
    p.typed("Lunch with the whole team");
    p.click("peek-close");
    settle(&mut p);
    let n = id(&p, "Lunch with the whole team");
    let all = p.rt.elements();
    let e = all.iter().find(|e| e.key.as_deref() == Some(&format!("n{n:x}"))).unwrap();
    assert!(e.rect[2] < 172.0, "the columns are narrow here: {:?}", e.rect);
    assert!(e.rect[3] > 38.0, "a long name goes on in the next line: {:?}", e.rect);
    let time = all.iter().find(|x| x.text.as_deref() == Some("12:30") && x.path.contains(&format!("n{n:x}"))).expect("its time is under its name");
    assert!(time.rect[1] >= e.rect[1] && time.rect[1] + time.rect[3] <= e.rect[1] + e.rect[3] + 0.5);
    // The days around the month say which month they are of.
    let first = when::day(y, m, 1).unwrap();
    let start = first - when::weekday(first) as i64;
    let next = if m == 12 { when::day(y + 1, 1, 1) } else { when::day(y, m + 1, 1) }.unwrap();
    let says = |d: i64| { let (_, m, n) = when::date(d); format!("{n} {}", &when::month_name(m)[..3]) };
    for d in [start, next].into_iter().filter(|d| *d != first) {
        if on_screen(&p, &format!("cell{d}")) { assert!(all.iter().any(|x| x.text.as_deref() == Some(says(d).as_str()) && x.path.contains(&format!("cell{d}"))), "{}", says(d)); }
    }
}

#[test]
fn a_card_past_its_due_date_says_so() {
    let mut p = open();
    p.click("side-kanban");
    settle(&mut p);
    let n = id(&p, "Kitchens");
    let (today, now) = (when::today(p.rt.state.offset), p.rt.state.column(p.rt.state.note(n).unwrap()).unwrap().stage);
    assert_ne!(now, sandstone::stage::Stage::Done);
    let says = |p: &Page, w: &str| p.rt.elements().iter().any(|e| e.text.as_deref() == Some(w) && e.path.contains(&format!("n{n:x}")) && !e.exiting);
    p.rt.update(move |s, _| { s.place(n, |h| h.date = Some(when::Date { day: today - 6, minute: None })); });
    settle(&mut p);
    assert!(says(&p, "6 days late"));
    p.rt.update(move |s, _| { s.place(n, |h| h.date = Some(when::Date { day: today + 6, minute: None })); });
    settle(&mut p);
    assert!(says(&p, &when::day_words(today + 6, today)));
}

fn table() -> Page {
    let mut p = open();
    p.rt.update(|s, _| s.add_app(Id::Table));
    p.frames(2);
    p.click("side-table");
    p.frames(3);
    p
}

fn rows(p: &Page) -> Vec<String> {
    p.rt.state.plugs.get("table.sandstone").unwrap().rows[&None].rows.iter().map(|id| p.rt.state.note(*id).unwrap().title.clone()).collect()
}

#[test]
fn a_table_is_sorted_by_any_column_and_back() {
    let mut p = table();
    p.click("by-title");
    let a = rows(&p);
    assert_eq!(a[..3], ["Attic at no. 9", "Brick cleaning test", "Call with the city planner"]);
    p.click("by-title");
    assert!(rows(&p).iter().eq(a.iter().rev()));
    p.click("by-date");
    let up = rows(&p);
    assert_eq!(up[0], "Brick cleaning test");
    p.click("by-date");
    let down = rows(&p);
    let none = |all: &[String]| all.iter().position(|t| p.rt.state.notes.iter().find(|h| h.title == *t).unwrap().date.is_none()).unwrap();
    assert_eq!(none(&up), none(&down), "notes without a date are last both ways");
    p.click("by-status");
    assert_eq!(p.rt.state.note(id(&p, &rows(&p)[0])).unwrap().status.as_deref(), Some("ideas"));
    p.click("by-edited");
    assert_eq!(rows(&p)[0], "Design brief");
    // With the key, by the column that has the keyboard.
    let k = format!("td{:x}", id(&p, "Design brief"));
    p.rt.update(move |_, tx| tx.focus(k, true));
    p.frames(2);
    p.typed("o");
    p.frames(2);
    assert_eq!(rows(&p), up);
    p.typed("o");
    p.frames(2);
    assert_eq!(rows(&p), down);
    p.click("side-all");
    p.click("side-table");
    p.frames(2);
    assert_eq!(rows(&p), down, "it is sorted as it was left");
    // Further down, what one looks at stays where it is when others change, and another order begins at its top.
    p.rt.set_viewport((1100.0, 420.0), 1.0);
    p.frames(2);
    let all: Vec<u64> = rows(&p).iter().map(|n| id(&p, n)).collect();
    for _ in 0..3 { p.rt.wheel(700.0, 300.0, -100.0); p.wait(0.5); }
    let seen = format!("td{:x}", all[12]);
    let at = rect(&p, &seen)[1];
    let last = all[all.len() - 1];
    p.rt.update(move |s, _| s.set_date(last, Some(when::Date { day: 90_000, minute: None })));
    p.frames(3);
    assert_eq!((rows(&p)[0].clone(), rect(&p, &seen)[1]), (p.rt.state.note(last).unwrap().title.clone(), at));
    p.click("by-title");
    p.frames(3);
    let first = format!("tt{:x}", id(&p, &rows(&p)[0]));
    assert!(p.rt.state.app_at[1] == 0.0 && rect(&p, &first)[1] > rect(&p, "by-title")[1]);
}

#[test]
fn a_table_has_the_notes_of_what_is_open_and_follows_them() {
    let mut p = table();
    p.click("by-title");
    let all = rows(&p).len();
    assert_eq!(all, p.rt.state.notes.iter().filter(|h| h.trashed.is_none()).count());
    // Studio has two folders in it.
    let studio = p.rt.state.folders.iter().find(|f| f.name == "Studio").unwrap().id;
    p.click("app-folder");
    p.click(&format!("wh{studio:x}"));
    p.frames(3);
    let of = |p: &Page| { let s = &p.rt.state; let mut n: Vec<String> = s.notes_in(Some(studio)).map(|h| h.title.clone()).collect(); n.sort(); n };
    let mut shown = rows(&p);
    shown.sort();
    assert_eq!(shown, of(&p));
    assert!(shown.len() < all && shown.contains(&"Kitchens".to_owned()));
    // Another name, from anywhere.
    let n = id(&p, "Kitchens");
    p.click(&format!("tt{n:x}"));
    settle(&mut p);
    p.rt.update(|s, tx| { let b = s.doc.blocks()[0].id; s.doc.caret(b, 0); tx.focus(sandstone::editor::field_key(b), false) });
    p.frames(2);
    p.typed("Aa ");
    settle(&mut p);
    p.rt.update(|s, tx| s.visit(At::One(Id::Table), tx));
    p.frames(3);
    assert_eq!(rows(&p)[0], "Aa Kitchens");
    p.rt.update(move |s, tx| s.trash(n, tx));
    p.frames(2);
    assert!(!rows(&p).contains(&"Aa Kitchens".to_owned()));
    p.click("undo");
    p.frames(2);
    assert_eq!(rows(&p)[0], "Aa Kitchens");
    // Another workspace has its own.
    p.click("app-folder");
    p.click("wh-all");
    p.rt.update(|s, tx| { let x = s.add_space("Boat"); let n = s.notes[0].id; s.move_note_to(n, Some(x), None, tx); s.enter(sandstone::spaces::Within::Only(Some(x))) });
    p.frames(3);
    assert_eq!(rows(&p).len(), 1);
}

#[test]
fn a_table_changes_the_status_and_the_date_of_a_note() {
    let mut p = table();
    p.click("by-title");
    let a = id(&p, "Attic at no. 9");
    p.click(&format!("ts{a:x}"));
    p.click("st2");
    p.frames(3);
    assert_eq!(p.rt.state.note(a).unwrap().status.as_deref(), Some("c3"));
    p.click(&format!("td{a:x}"));
    p.typed("tomorrow\n");
    p.frames(3);
    assert!(p.rt.state.note(a).unwrap().date.is_some());
    p.click(&format!("tt{a:x}"));
    settle(&mut p);
    assert_eq!(p.rt.state.open.as_ref().unwrap().id, a);
}

#[test]
fn an_empty_folder_in_the_table_offers_a_note() {
    let mut p = table();
    p.click("app-folder");
    p.click("wh6");
    p.frames(3);
    p.click("table-new");
    p.typed("Bread");
    p.frames(2);
    assert_eq!(p.rt.state.note(id(&p, "Bread")).unwrap().folder, Some(6));
}

#[test]
fn every_page_fits_in_a_narrow_window() {
    let mut p = table();
    for w in [420.0, 700.0, 1920.0] {
        p.rt.set_viewport((w, 700.0), 1.0);
        for k in [Id::Kanban, Id::Calendar, Id::Tasks, Id::Table] {
            p.rt.update(move |s, tx| s.visit(At::One(k), tx));
            p.frames(4);
            let r = rect(&p, "app-more");
            assert!(r[0] + r[2] <= w, "{k:?} at {w}");
            let r = rect(&p, "app");
            assert!(r[0] >= 0.0 && r[0] + r[2] <= w + 1.0, "{k:?} at {w}");
        }
    }
}

#[test]
fn ten_thousand_notes_draw_as_fast() {
    use sandstone::doc::{Data, Doc};
    use sandstone::store::{Head, Save, Sqlite, Store};
    let mut store = Sqlite::in_memory().unwrap();
    let all: Vec<Save> = (0..10_000_u64).map(|i| {
        let mut d = Doc::new(vec![Data::new(Kind::Title, format!("Note {i}")), Data::new(Kind::Todo { level: 0, done: i % 3 == 0, plan: sandstone::plan::Plan::NONE }, format!("Do {i}"))]);
        let head = Head { id: i + 1, title: format!("Note {i}"), created: i as i64, edited: i as i64, status: Some("ideas".into()), place: i as f64,
            date: Some(when::Date { day: when::today(sandstone::store::local_offset()) + i as i64 % 60, minute: None }), ..Head::default() };
        Save { head, changes: d.take_changes() }
    }).collect();
    store.save_all(&all).unwrap();
    let mut p = Page::new(sandstone::app::App::new(Box::new(store)));
    p.rt.state.add_app(Id::Table);
    for k in [Id::Kanban, Id::Calendar, Id::Tasks, Id::Table] {
        p.rt.update(move |s, tx| s.visit(At::One(k), tx));
        settle(&mut p);
        let t = common::worked();
        for _ in 0..20 {
            p.rt.invalidate();
            p.frames(1);
        }
        let each = (common::worked() - t).as_secs_f64() * 1000.0 / 20.0;
        eprintln!("{k:?} {each:.1} ms");
        assert!(each < 40.0, "{k:?} takes {each:.1} ms a frame");
    }
}

/// So many notes, `cards` of them on the board of one folder. How long until its cards are there, a frame while one is dragged,
/// and until it is in its new column.
fn board_speed(notes: u64, cards: u64) -> [std::time::Duration; 4] {
    use sandstone::doc::{Data, Doc};
    use sandstone::store::{Head, Save, Sqlite, Store};
    use std::time::Instant;
    let mut store = Sqlite::in_memory().unwrap();
    let all: Vec<Save> = (0..notes).map(|i| {
        let mut d = Doc::new(vec![Data::new(Kind::Title, format!("Card {i} with a few words"))]);
        let on = i < cards;
        let head = Head { id: i + 1, title: format!("Card {i} with a few words"), preview: "How it goes on after that, with some more words for a second line".into(), created: i as i64, edited: i as i64,
            status: on.then(|| ["ideas", "doing", "review", "done"][i as usize % 4].into()), place: i as f64, ..Head::default() };
        Save { head, changes: d.take_changes() }
    }).collect();
    store.save_all(&all).unwrap();
    let mut p = Page::new(sandstone::app::App::new(Box::new(store)));
    settle(&mut p);
    let there = |p: &mut Page, key: &str| {
        let t = Instant::now();
        while !on_screen(p, key) { assert!(t.elapsed().as_secs() < 10); p.rt.invalidate(); p.rt.frame(1.0 / 60.0); std::thread::sleep(std::time::Duration::from_micros(200)); }
        t.elapsed()
    };
    let t = Instant::now();
    p.rt.update(|s, tx| s.visit(At::One(Id::Kanban), tx));
    there(&mut p, "n1");
    let open = t.elapsed();
    p.wait(0.6);
    let (r, to) = (rect(&p, "n1"), rect(&p, "lane2"));
    let (a, b) = ((r[0] + 40.0, r[1] + 14.0), (to[0] + 60.0, to[1] + 260.0));
    let mut all = Vec::new();
    p.rt.pointer_move(a.0, a.1);
    p.rt.pointer_down(a.0, a.1);
    for i in 1..=60 {
        let k = i as f32 / 60.0;
        p.rt.pointer_move(a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k);
        let t = common::worked();
        p.frames(1);
        all.push(common::worked() - t);
    }
    all.sort();
    let t = Instant::now();
    p.rt.pointer_up(b.0, b.1);
    p.rt.frame(1.0 / 60.0);
    while rect(&p, "n1")[0] < to[0] { p.rt.frame(1.0 / 60.0); assert!(t.elapsed().as_secs() < 5) }
    let lies = t.elapsed();
    while p.rt.state.note(1).unwrap().status.as_deref() != Some("review") { p.rt.invalidate(); p.rt.frame(1.0 / 60.0); assert!(t.elapsed().as_secs() < 5) }
    println!("{notes} notes, {cards} cards: open {open:?}, a frame {:?}, nine of ten {:?}, worst {:?}, lies there {lies:?}, kept {:?}", all[30], all[54], all[59], t.elapsed());
    [open, all[30], lies, t.elapsed()]
}

#[test]
fn five_hundred_cards_move_as_fast() {
    let most = if cfg!(debug_assertions) { 3 } else { 1 };
    for (notes, cards) in [(500, 500), (10_000, 500)] {
        let [open, frame, lies, _] = board_speed(notes, cards);
        let ms = |n: u64| std::time::Duration::from_millis(n * most);
        assert!(open < ms(300) && frame < ms(16) && lies < ms(60), "{open:?} {frame:?} {lies:?}");
    }
}

/// So many tasks in `notes` notes. How long until the page has them, a frame while they go by, until one is ticked, and until the
/// page says so.
fn task_speed(notes: u64, each: u64) -> [std::time::Duration; 4] {
    use sandstone::doc::{Data, Doc};
    use sandstone::plan::Plan;
    use sandstone::store::{Head, Save, Sqlite, Store};
    use std::time::Instant;
    let mut store = Sqlite::in_memory().unwrap();
    let day = when::today(sandstone::store::local_offset()) as i32;
    let all: Vec<Save> = (0..notes).map(|i| {
        let mut d = vec![Data::new(Kind::Title, format!("Note {i} about something"))];
        d.extend((0..each).map(|j| Data::new(Kind::Todo { level: 0, done: j % 5 == 4, plan: Plan { day: (j % 3 == 0).then_some(day + (i % 40) as i32 - 3), ..Plan::NONE } }, format!("Do {j} of these for number {i}"))));
        let mut d = Doc::new(d);
        Save { head: Head { id: i + 1, title: format!("Note {i} about something"), created: i as i64, edited: i as i64, ..Head::default() }, changes: d.take_changes() }
    }).collect();
    store.save_all(&all).unwrap();
    let mut p = Page::new(sandstone::app::App::new(Box::new(store)));
    settle(&mut p);
    let first = |p: &Page| p.rt.elements().iter().filter_map(|e| e.key.as_deref()).find(|k| k.starts_with("tick")).map(str::to_owned);
    let said = |p: &Page| p.rt.elements().iter().filter_map(|e| e.text.as_deref()).find(|t| t.ends_with(" open")).map(str::to_owned);
    let t = Instant::now();
    p.rt.update(|s, tx| s.visit(At::One(Id::Tasks), tx));
    while first(&p).is_none() { assert!(t.elapsed().as_secs() < 20); p.rt.invalidate(); p.rt.frame(1.0 / 60.0); std::thread::sleep(std::time::Duration::from_micros(200)); }
    let open = t.elapsed();
    p.wait(0.6);
    let (key, was) = (first(&p).unwrap(), said(&p).unwrap());
    let (x, y) = p.rt.find(&key).unwrap();
    let id = u64::from_str_radix(&key[4..], 16).unwrap();
    let on = |p: &Page| p.rt.state.apps.tasks.all.iter().any(|t| t.data.id == id && matches!(t.data.kind, Kind::Todo { done: true, .. }));
    let t = Instant::now();
    p.rt.pointer_move(x, y);
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    p.rt.frame(1.0 / 60.0);
    while !on(&p) { assert!(t.elapsed().as_secs() < 5); p.rt.frame(1.0 / 60.0); }
    let ticked = t.elapsed();
    while said(&p).unwrap() == was { assert!(t.elapsed().as_secs() < 20); p.rt.invalidate(); p.rt.frame(1.0 / 60.0); }
    let says = t.elapsed();
    let mut all = Vec::new();
    for _ in 0..60 {
        p.rt.wheel(x, 400.0, -90.0);
        let t = common::worked();
        p.frames(1);
        all.push(common::worked() - t);
    }
    all.sort();
    println!("{notes} notes, {} tasks: open {open:?}, a frame {:?}, nine of ten {:?}, worst {:?}, ticked {ticked:?}, says so {says:?}", notes * each, all[30], all[54], all[59]);
    [open, all[30], ticked, says]
}

#[test]
fn thousands_of_tasks_are_as_fast() {
    let most = if cfg!(debug_assertions) { 6 } else { 1 };
    for (notes, each) in [(40, 5), (2000, 5), (10_000, 1)] {
        let [open, frame, ticked, says] = task_speed(notes, each);
        let ms = |n: u64| std::time::Duration::from_millis(n * most);
        assert!(open < ms(900) && frame < ms(16) && ticked < ms(60) && says < ms(500), "{open:?} {frame:?} {ticked:?} {says:?}");
    }
}

#[test]
fn a_card_dropped_quickly_is_where_it_was_let_go() {
    let mut p = calendar_with_room();
    let today = when::today(p.rt.state.offset);
    let a = key(&p, "Weekly review");
    if !on_screen(&p, &a) { p.typed("]"); settle(&mut p); }
    let free: Vec<i64> = (today - 25..today + 45).filter(|d| on_screen(&p, &format!("cell{d}")) && p.rt.state.notes.iter().all(|h| h.date.is_none_or(|x| x.day != *d))).collect();
    let (wrong, right) = (free[0], *free.last().unwrap());
    let r = rect(&p, &a);
    let mid = |p: &Page, d: i64| { let r = rect(p, &format!("cell{d}")); (r[0] + 30.0, r[1] + 50.0) };
    let (w, to) = (mid(&p, wrong), mid(&p, right));
    p.rt.pointer_down(r[0] + 30.0, r[1] + 10.0);
    p.rt.pointer_move(w.0, w.1 - 4.0);
    p.frames(3);
    p.rt.pointer_move(w.0, w.1);
    p.rt.pointer_move(to.0, to.1);
    p.rt.pointer_up(to.0, to.1);
    p.frames(6);
    assert_eq!(p.rt.state.note(id(&p, "Weekly review")).unwrap().date.unwrap().day, right);
}

#[test]
fn a_folder_shows_its_board_and_the_way_back() {
    let mut p = open();
    p.click("folder7");
    settle(&mut p);
    let s = &p.rt.state;
    let (scope, notes) = (s.scope, s.rows.len());
    assert!(matches!(scope, Scope::Folder(_)) && notes > 0);
    let Scope::Folder(f) = scope else { return };
    // The board of this folder, and Notes leads back.
    p.click("as-board");
    settle(&mut p);
    assert_eq!((p.rt.state.apps.page, p.rt.state.page_folder()), (At::One(Id::Kanban), Some(f)));
    // From one to the next. The calendar has only this folder until it is opened at the side.
    p.click("as-month");
    settle(&mut p);
    assert_eq!((p.rt.state.apps.page, p.rt.state.page_folder()), (At::One(Id::Calendar), Some(f)));
    assert!(on_screen(&p, "all-folders") && sandstone::apps::calendar::hidden(&p.rt.state).0.is_empty(), "what was hidden before isn\u{2019}t touched");
    p.click("as-tasks");
    settle(&mut p);
    assert_eq!((p.rt.state.apps.page, p.rt.state.page_folder()), (At::One(Id::Tasks), Some(f)));
    p.click("as-notes");
    settle(&mut p);
    assert!(p.rt.state.in_notes() && p.rt.state.scope == scope && p.rt.state.rows.len() == notes);
    p.click("side-calendar");
    settle(&mut p);
    assert!(p.rt.state.page_folder().is_none() && !on_screen(&p, "as-notes"));
    // All notes have no board of their own, and an app that isn't there isn't offered.
    p.click("side-all");
    assert!(!on_screen(&p, "as-board"));
    p.rt.update(|s, tx| s.drop_app(Id::Kanban, tx));
    p.click("folder7");
    p.frames(3);
    assert!(!on_screen(&p, "as-board") && on_screen(&p, "as-month"));
}

#[test]
fn the_line_over_a_scrolled_list_is_under_the_buttons() {
    let mut p = open();
    p.click("folder7");
    p.rt.update(|s, _| for i in 0..12 { let id = s.notes[i].id; s.place(id, |h| h.folder = Some(7)); });
    settle(&mut p);
    let at = |p: &Page, k: &str| p.rt.elements().iter().find(|e| e.key.as_deref() == Some(k) && !e.exiting).unwrap().rect;
    let [x, y, w, h] = at(&p, "list-scroll");
    p.rt.wheel(x + w / 2.0, y + h / 2.0, -200.0);
    p.frames(6);
    assert!(p.rt.state.list_under, "the notes go on under the top");
    let ([_, b, _, bh], [_, line, _, _], [_, list, _, _]) = (at(&p, "as-board"), at(&p, "list-line"), at(&p, "list-scroll"));
    assert!(line >= b + bh + 8.0 && (list - line - 1.0).abs() < 0.6, "buttons to {}, the line at {line}, the notes from {list}", b + bh);
}

#[test]
fn an_empty_folder_starts_with_its_board() {
    let mut p = open();
    p.rt.update(|s, _| { let id = s.add_folder("Boat", None); s.go(Scope::Folder(id)); });
    p.frames(3);
    let Scope::Folder(f) = p.rt.state.scope else { panic!() };
    p.click("as-board");
    settle(&mut p);
    p.typed("n");
    p.frames(3);
    p.typed("Sand the hull");
    p.key(Key::Enter);
    settle(&mut p);
    let h = p.rt.state.notes.iter().find(|h| h.title == "Sand the hull").unwrap();
    assert!(h.folder == Some(f) && h.status.is_some(), "a card is a note in the folder");
}

#[test]
fn a_board_goes_into_a_note() {
    let mut p = board();
    let f = p.rt.state.page_folder().unwrap();
    p.click("app-more");
    p.click("app-in-note");
    settle(&mut p);
    let s = &p.rt.state;
    assert!(s.in_notes() && s.open.as_ref().unwrap().folder == Some(f));
    assert!(matches!(s.doc.blocks()[1].kind, Kind::Inset(x) if x.app == Id::Kanban && x.of == f), "{:?}", s.doc.blocks()[1].kind);
    assert_eq!(s.doc.focus(), Some(s.doc.blocks()[2].id), "and words go under it");
    // The board of all folders has no note it would belong to.
    p.click("side-kanban");
    p.click("app-folder");
    p.click("wh-all");
    p.click("app-more");
    assert!(!on_screen(&p, "app-in-note"));
}

/// So many notes over a year, each with a day and a task with another day. How long until this month is there, a frame, until the next
/// month is there, a frame of a drag, until the note has its new day, and until it lies there.
fn month_speed(notes: u64) -> [std::time::Duration; 6] {
    use sandstone::doc::{Data, Doc};
    use sandstone::plan::Plan;
    use sandstone::store::{Folder, Head, Save, Sqlite, Store};
    use std::time::Instant;
    let mut store = Sqlite::in_memory().unwrap();
    let today = when::today(sandstone::store::local_offset());
    for f in 0..8 { store.put_folder(&Folder { id: f + 1, name: format!("Folder {f}"), space: None, parent: None, pos: f as f64, color: None, columns: None, section: false, project: None, due: None, templates: false }).unwrap() }
    let all: Vec<Save> = (0..notes).map(|i| {
        let (a, b) = (today + (i * 7 % 361) as i64 - 180, today + (i * 11 % 361) as i64 - 180);
        let mut d = Doc::new(vec![Data::new(Kind::Title, format!("Meeting {i} about something")), Data::new(Kind::Todo { level: 0, done: false, plan: Plan { day: Some(b as i32), ..Plan::NONE } }, format!("Prepare number {i}"))]);
        let head = Head { id: i + 1, title: format!("Meeting {i} about something"), created: i as i64, edited: i as i64, folder: (i % 9 > 0).then_some(i % 9),
            date: Some(when::Date { day: a, minute: (i % 3 > 0).then_some((i % 20 * 30 + 480) as u16) }), ..Head::default() };
        Save { head, changes: d.take_changes() }
    }).collect();
    store.save_all(&all).unwrap();
    let mut p = Page::new(sandstone::app::App::new(Box::new(store)));
    p.rt.set_viewport((1400.0, 900.0), 1.0);
    settle(&mut p);
    let (y, m, _) = when::date(today);
    let first = |m: i64| when::day(y + (m - 1).div_euclid(12), (m - 1).rem_euclid(12) + 1, 1).unwrap();
    // Something is on this day.
    let full = |p: &Page, d: i64| {
        let all = p.rt.elements();
        let Some(c) = all.iter().find(|e| e.key.as_deref() == Some(&format!("cell{d}")) && !e.exiting) else { return false };
        all.iter().any(|e| !e.exiting && e.path.starts_with(&c.path) && e.key.as_deref().is_some_and(|k| k.starts_with("ct") || k.starts_with('n') && u64::from_str_radix(&k[1..], 16).is_ok()))
    };
    let until = |p: &mut Page, t: Instant, d: i64| { while !full(p, d) { assert!(t.elapsed().as_secs() < 20); p.rt.invalidate(); p.rt.frame(1.0 / 60.0); std::thread::sleep(std::time::Duration::from_micros(200)); } t.elapsed() };
    let t = Instant::now();
    p.rt.update(|s, tx| s.visit(At::One(Id::Calendar), tx));
    let begun = until(&mut p, t, first(m) + 14);
    // All that is on that day, since tasks can come after the notes.
    let words = |p: &Page| { let all = p.rt.elements(); let c = all.iter().find(|e| e.key.as_deref() == Some(&format!("cell{}", first(m) + 14))).unwrap(); all.iter().filter(|e| e.path.starts_with(&c.path)).filter_map(|e| e.text.clone().map(|t| t.to_string())).collect::<Vec<String>>() };
    let (mut is, mut open) = (words(&p), begun);
    while t.elapsed().as_millis() < 1000 { p.rt.invalidate(); p.rt.frame(1.0 / 60.0); let now = words(&p); if now != is { (is, open) = (now, t.elapsed()) } std::thread::sleep(std::time::Duration::from_micros(200)); }
    p.wait(1.0);
    std::thread::sleep(std::time::Duration::from_millis(300));
    p.wait(1.0);
    let mut still = Vec::new();
    for _ in 0..40 { p.rt.invalidate(); let t = common::worked(); p.frames(1); still.push(common::worked() - t); }
    still.sort();
    let mut turns = Vec::new();
    for i in 1..=4 {
        let t = Instant::now();
        p.press(Key::Text("]".into()), rune::Mods::NONE);
        turns.push(until(&mut p, t, first(m + i) + 14));
        for _ in 0..12 { std::thread::sleep(std::time::Duration::from_millis(30)); p.frames(2); }
    }
    turns.sort();
    // Back again, one right after the other.
    let mut fast = Vec::new();
    for i in (0..4).rev() {
        let t = Instant::now();
        p.press(Key::Text("[".into()), rune::Mods::NONE);
        fast.push(until(&mut p, t, first(m + i) + 14));
    }
    fast.sort();
    for _ in 0..12 { std::thread::sleep(std::time::Duration::from_millis(30)); p.frames(2); }
    p.wait(1.0);
    // The first note from the 9th on, to the week of the 22nd. Some days have tasks only.
    let to = first(m) + 20;
    let all = p.rt.elements();
    let (from, k) = (first(m) + 8..first(m) + 14).find_map(|d| {
        let c = rect(&p, &format!("cell{d}"));
        all.iter().filter(|e| e.rect[0] >= c[0] && e.rect[0] < c[0] + c[2] && e.rect[1] >= c[1] && e.rect[1] < c[1] + c[3]).find_map(|e| e.key.as_ref().map(|k| k.to_string()).filter(|k| k.starts_with('n') && u64::from_str_radix(&k[1..], 16).is_ok())).map(|k| (d, k))
    }).unwrap();
    let id = u64::from_str_radix(&k[1..], 16).unwrap();
    let (r, b) = (rect(&p, &k), rect(&p, &format!("cell{to}")));
    let (a, b) = ((r[0] + 40.0, r[1] + 11.0), (b[0] + 60.0, b[1] + 60.0));
    let mut all = Vec::new();
    p.rt.pointer_move(a.0, a.1);
    p.rt.pointer_down(a.0, a.1);
    for i in 1..=60 {
        let k = i as f32 / 60.0;
        p.rt.pointer_move(a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k);
        let t = common::worked();
        p.frames(1);
        all.push(common::worked() - t);
    }
    all.sort();
    let t = Instant::now();
    p.rt.pointer_up(b.0, b.1);
    p.rt.frame(1.0 / 60.0);
    while p.rt.state.note(id).unwrap().date.unwrap().day != to { p.rt.invalidate(); p.rt.frame(1.0 / 60.0); assert!(t.elapsed().as_secs() < 5) }
    let kept = t.elapsed();
    let gone = |p: &Page| { let c = rect(p, &format!("cell{from}")); !p.rt.elements().iter().any(|e| e.key.as_deref() == Some(&k) && !e.exiting && e.rect[0] < c[0] + c[2] && e.rect[1] < c[1] + c[3] && e.rect[0] >= c[0] && e.rect[1] >= c[1]) };
    while !gone(&p) { p.rt.invalidate(); p.rt.frame(1.0 / 60.0); assert!(t.elapsed().as_secs() < 5) }
    let lies = t.elapsed();
    println!("{notes} notes and tasks: begun {begun:?}, open {open:?}, a frame {:?}, next month {:?}, right after another {:?}, a frame of a drag {:?}, nine of ten {:?}, worst {:?}, kept {kept:?}, lies there {lies:?}", still[20], turns[2], fast[2], all[30], all[54], all[59]);
    [open, still[20], turns[2], all[30], kept, lies]
}

#[test]
fn a_year_full_of_days_is_as_fast() {
    let most = if cfg!(debug_assertions) { 6 } else { 1 };
    // Fewer than 361 would leave some days empty.
    for notes in [400, 5000, 20_000] {
        let [open, still, turn, drag, kept, lies] = month_speed(notes);
        let ms = |n: u64| std::time::Duration::from_millis(n * most);
        assert!(open < ms(900) && still < ms(16) && turn < ms(200) && drag < ms(16) && kept < ms(300) && lies < ms(400), "{open:?} {still:?} {turn:?} {drag:?} {kept:?} {lies:?}");
    }
}

/// How long Table takes with so many notes: until it is there, a frame, a frame while scrolling, until it is sorted, and until a
/// note with another day is at its new place.
fn table_speed(notes: u64) -> [std::time::Duration; 5] {
    use sandstone::doc::{Data, Doc};
    use sandstone::store::{Folder, Head, Save, Sqlite, Store};
    use std::time::{Duration, Instant};
    let mut store = Sqlite::in_memory().unwrap();
    let today = when::today(sandstone::store::local_offset());
    for f in 0..8 { store.put_folder(&Folder { id: f + 1, name: format!("Folder {f}"), space: None, parent: None, pos: f as f64, color: None, columns: None, section: false, project: None, due: None, templates: false }).unwrap() }
    let all: Vec<Save> = (0..notes).map(|i| {
        let title = format!("{} {i} about something", ["Meeting", "Quote", "Letter", "Budget", "Visit"][i as usize % 5]);
        let mut d = Doc::new(vec![Data::new(Kind::Title, title.clone()), Data::new(Kind::Text, format!("Words of number {i}"))]);
        let head = Head { id: i + 1, title, created: i as i64, edited: i as i64, folder: (i % 9 > 0).then_some(i % 9), status: (i % 4 > 0).then(|| ["ideas", "doing", "done"][i as usize % 3].to_owned()),
            date: (i % 5 > 0).then_some(when::Date { day: today + (i * 7919 % 5000) as i64, minute: None }), ..Head::default() };
        Save { head, changes: d.take_changes() }
    }).collect();
    store.save_all(&all).unwrap();
    let mut p = Page::new(sandstone::app::App::new(Box::new(store)));
    p.rt.set_viewport((1400.0, 900.0), 1.0);
    p.rt.state.add_app(Id::Table);
    settle(&mut p);
    // The first note under the names of the columns.
    let top = |p: &Page| {
        let all = p.rt.elements();
        let head = all.iter().find(|e| e.key.as_deref() == Some("by-title") && !e.exiting)?.rect;
        all.iter().filter(|e| !e.exiting && e.rect[1] >= head[1] + head[3]).filter_map(|e| Some((e.rect[1], u64::from_str_radix(e.key.as_deref()?.strip_prefix("tt")?, 16).ok()?))).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
    };
    let until = |p: &mut Page, t: Instant, f: &dyn Fn(Option<u64>) -> bool| { while !f(top(p)) { assert!(t.elapsed().as_secs() < 20); p.rt.invalidate(); p.rt.frame(1.0 / 60.0); std::thread::sleep(Duration::from_micros(200)); } t.elapsed() };
    let t = Instant::now();
    p.rt.update(|s, tx| s.visit(At::One(Id::Table), tx));
    let open = until(&mut p, t, &|x| x.is_some());
    let rest = |p: &mut Page| for _ in 0..12 { std::thread::sleep(Duration::from_millis(30)); p.frames(2); };
    rest(&mut p);
    p.wait(1.0);
    let mut still = Vec::new();
    for _ in 0..40 { p.rt.invalidate(); let t = common::worked(); p.frames(1); still.push(common::worked() - t); }
    still.sort();
    // Each column, from the top, and then the other way round.
    let mut sorts = Vec::new();
    for (key, down) in [("by-title", false), ("by-title", true), ("by-status", false), ("by-edited", false), ("by-edited", true), ("by-date", false), ("by-date", true)] {
        let was = top(&p);
        let (x, y) = p.rt.find(key).unwrap();
        let t = Instant::now();
        p.rt.pointer_down(x, y);
        p.rt.pointer_up(x, y);
        p.rt.frame(1.0 / 60.0);
        sorts.push(until(&mut p, t, &|x| x != was));
        let first = p.rt.state.note(top(&p).unwrap()).unwrap().clone();
        match (key, down) { ("by-title", false) => assert!(first.title.starts_with("Budget")), ("by-title", true) => assert!(first.title.starts_with("Visit")), ("by-edited", _) => assert_eq!(first.id, if down { 1 } else { notes }), _ => {} }
        rest(&mut p);
    }
    sorts.sort();
    // The first one gets a day before all others, or after them.
    let id = p.rt.state.notes.iter().rev().map(|h| h.id).find(|n| Some(*n) != top(&p)).unwrap();
    let t = Instant::now();
    p.rt.update(move |s, _| s.set_date(id, Some(when::Date { day: today + 9000, minute: None })));
    let moved = until(&mut p, t, &|x| x == Some(id));
    rest(&mut p);
    p.rt.pointer_move(900.0, 500.0);
    let mut roll = Vec::new();
    for _ in 0..90 { p.rt.wheel(900.0, 500.0, -240.0); let t = common::worked(); p.frames(1); roll.push(common::worked() - t); }
    assert_ne!(top(&p), Some(id));
    roll.sort();
    println!("{notes} notes in a table: open {open:?}, a frame {:?}, a frame of scrolling {:?}, nine of ten {:?}, worst {:?}, sorted {:?}, worst sort {:?}, moved {moved:?}", still[20], roll[45], roll[81], roll[89], sorts[3], sorts[6]);
    [open, still[20], roll[45], sorts[3], moved]
}

#[test]
fn a_table_of_thousands_is_as_fast() {
    let most = if cfg!(debug_assertions) { 6 } else { 1 };
    for notes in [300, 5000, 20_000] {
        let [open, still, roll, sorted, moved] = table_speed(notes);
        let ms = |n: u64| std::time::Duration::from_millis(n * most);
        assert!(open < ms(300) && still < ms(16) && roll < ms(16) && sorted < ms(200) && moved < ms(200), "{open:?} {still:?} {roll:?} {sorted:?} {moved:?}");
    }
}

/// How long People takes with so many of them among so many notes: until it is there, a frame, a frame while scrolling, until a
/// letter in the search has found them, and until somebody with another name is at their new place.
fn people_speed(notes: u64, people: u64) -> [std::time::Duration; 5] {
    use sandstone::doc::{Data, Doc};
    use sandstone::store::{Folder, Head, Save, Sqlite, Store};
    use sandstone::who::Card;
    use std::time::{Duration, Instant};
    let mut store = Sqlite::in_memory().unwrap();
    for f in 0..8 { store.put_folder(&Folder { id: f + 1, name: format!("Folder {f}"), space: None, parent: None, pos: f as f64, color: None, columns: None, section: false, project: None, due: None, templates: false }).unwrap() }
    let all: Vec<Save> = (0..notes).map(|i| {
        let who = i < people;
        let title = if who { format!("{} {} {i}", ["Rosa", "Bojan", "Lena", "Vera", "Tomas"][i as usize % 5], ["Bloom", "Marsh", "Novak"][i as usize % 3]) } else { format!("Note {i}") };
        let mut d = Doc::new(vec![Data::new(Kind::Title, title.clone()), Data::new(Kind::Text, format!("Words of number {i}"))]);
        let card = who.then(|| Box::new(Card::new(["Florist", "Plumber", "Photographer"][i as usize % 3], &format!("+381 60 {:07}", i * 7919 % 9_999_999), &format!("p{i}@mail.example"))));
        Save { head: Head { id: i + 1, title, created: i as i64, edited: i as i64, folder: (i % 9 > 0).then_some(i % 9), card, ..Head::default() }, changes: d.take_changes() }
    }).collect();
    store.save_all(&all).unwrap();
    let mut p = Page::new(sandstone::app::App::new(Box::new(store)));
    p.rt.set_viewport((1400.0, 900.0), 1.0);
    p.rt.state.add_app(Id::People);
    settle(&mut p);
    // The first of them on the screen, and how many are drawn.
    let rows = |p: &Page| {
        let mut all: Vec<(f32, u64)> = p.rt.elements().iter().filter(|e| !e.exiting && e.rect[1] > 60.0).filter_map(|e| Some((e.rect[1], u64::from_str_radix(e.key.as_deref()?.strip_prefix("person")?, 16).ok()?))).collect();
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        all.into_iter().map(|x| x.1).collect::<Vec<_>>()
    };
    let until = |p: &mut Page, t: Instant, f: &dyn Fn(&[u64]) -> bool| { while !f(&rows(p)) { assert!(t.elapsed().as_secs() < 20); p.rt.invalidate(); p.rt.frame(1.0 / 60.0); std::thread::sleep(Duration::from_micros(200)); } t.elapsed() };
    let rest = |p: &mut Page| for _ in 0..12 { std::thread::sleep(Duration::from_millis(30)); p.frames(2); };
    let t = Instant::now();
    p.rt.update(|s, tx| s.visit(At::One(Id::People), tx));
    let open = until(&mut p, t, &|x| !x.is_empty());
    rest(&mut p);
    p.wait(1.0);
    let mut still = Vec::new();
    for _ in 0..40 { p.rt.invalidate(); let t = common::worked(); p.frames(1); still.push(common::worked() - t); }
    still.sort();
    let mut roll = Vec::new();
    p.rt.pointer_move(700.0, 500.0);
    for _ in 0..90 { p.rt.wheel(700.0, 500.0, -240.0); let t = common::worked(); p.frames(1); roll.push(common::worked() - t); }
    roll.sort();
    for _ in 0..400 { p.rt.wheel(700.0, 500.0, 2400.0); p.frames(1); }
    p.wait(1.0);
    let first = rows(&p)[0];
    assert!(p.rt.state.note(first).unwrap().title.starts_with("Bojan"));
    // Letter by letter, so that each finds others.
    let field = p.rt.elements().iter().filter_map(|e| e.key.clone()).find(|k| k.to_string() == "find-person" || k.ends_with(":field:find")).unwrap().to_string();
    p.click(&field);
    let mut found = Vec::new();
    for (typed, name) in [("v", "Vera"), ("ve", "Vera"), ("ver", "Vera")] {
        p.ctrl('a');
        p.key(Key::Backspace);
        rest(&mut p);
        let t = Instant::now();
        p.typed(typed);
        let s = until(&mut p, t, &|x| x.first().is_some_and(|x| *x != first));
        found.push(s);
        let now = rows(&p)[0];
        assert!(typed.len() < 3 || p.rt.state.note(now).unwrap().title.starts_with(name));
    }
    found.sort();
    p.ctrl('a');
    p.key(Key::Backspace);
    rest(&mut p);
    // The last one comes first.
    let last = p.rt.state.notes.iter().filter(|h| h.card.is_some()).max_by_key(|h| h.title.clone()).unwrap().id;
    let t = Instant::now();
    p.rt.update(move |s, _| drop(s.place(last, |h| h.title = "Aaron".into())));
    let moved = until(&mut p, t, &|x| x.first() == Some(&last));
    println!("{people} people in {notes} notes: open {open:?}, a frame {:?}, a frame of scrolling {:?}, worst {:?}, found {:?}, moved {moved:?}", still[20], roll[45], roll[89], found[1]);
    [open, still[20], roll[45], found[1], moved]
}

#[test]
fn a_thousand_people_are_as_fast() {
    let most = if cfg!(debug_assertions) { 6 } else { 1 };
    for (notes, people) in [(300, 50), (5000, 50), (20_000, 50), (5000, 1000), (20_000, 1000)] {
        let [open, still, roll, found, moved] = people_speed(notes, people);
        let ms = |n: u64| std::time::Duration::from_millis(n * most);
        assert!(open < ms(300) && still < ms(16) && roll < ms(16) && found < ms(100) && moved < ms(200), "{open:?} {still:?} {roll:?} {found:?} {moved:?}");
    }
}

/// Its row was cut in half over Feedback, or not there at all, in a window that isn't high.
#[test]
fn the_open_app_is_in_sight_in_the_sidebar() {
    let mut p = open();
    p.rt = sized({ let mut s = sample::work(); for id in [Id::People, Id::Kanban, Id::Table] { s.add_app(id) } s }, (1180.0, 440.0));
    p.frames(4);
    let whole = |p: &Page, key: &str| {
        let (side, r) = (rect(p, "side-scroll"), p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(key) && !e.exiting)?);
        (r.rect[1] >= side[1] && r.rect[1] + r.rect[3] <= side[1] + side[3]).then_some(())
    };
    assert!(whole(&p, "side-people").is_none(), "there is more than fits");
    for (id, key) in [(Id::People, "side-people"), (Id::Kanban, "side-kanban"), (Id::Table, "side-table")] {
        p.rt.update(move |s, tx| s.open_app(id, tx));
        p.wait(0.8);
        assert!(whole(&p, key).is_some(), "{key} is whole after it was opened: {:?} in {:?}", rect(&p, key), rect(&p, "side-scroll"));
    }
    p.rt.update(|s, tx| s.visit(At::Today, tx));
    p.wait(0.8);
    assert!(whole(&p, "side-today").is_some(), "and back at the top");
}
