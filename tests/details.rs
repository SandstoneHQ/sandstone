//! Tags, dates and status: on a note, in the sidebar, in the window with all tags and in search.
mod common;

use common::*;
use rune::Key;
use sandstone::app::App;
use sandstone::library::Scope;
use sandstone::popup::Menu;
use sandstone::stage::{Column, Stage};
use sandstone::store::{Sqlite, Store};
use sandstone::tags::{self, fixed};
use sandstone::when::{self, Date};
use sandstone::sample;

fn sample_page() -> Page {
    let mut p = Page::new(sample::app());
    p.frames(3);
    p
}

fn settle(p: &mut Page) {
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
}

fn tags_of(p: &Page, id: u64) -> Vec<&str> {
    p.rt.state.note(id).unwrap().tags.iter().map(String::as_str).collect()
}

fn toast(p: &Page) -> &str {
    p.rt.state.toast.as_ref().map_or("", |t| &t.words)
}

#[test]
fn a_tag_is_written_one_way() {
    for (s, want) in [("#Brief", "brief"), ("  Site  Visit ", "site-visit"), ("##ČAŠA", "čaša"), ("#", ""), (" ", "")] {
        assert_eq!(tags::name(s), want);
    }
}

#[test]
fn a_tag_is_added_from_the_keyboard() {
    let mut p = page(vec![text("words")], 1);
    p.click("add-detail");
    p.typed("Site Visit");
    p.key(Key::Enter);
    p.frames(2);
    assert_eq!(tags_of(&p, 1), ["site-visit"]);
    assert!(p.rt.state.menu.is_none());
    p.typed("!");
    assert_eq!(p.body(), ["p|words!"], "the keyboard is back in the note");
    p.click("add-detail");
    p.typed("#site visit");
    p.key(Key::Enter);
    assert_eq!(tags_of(&p, 1), ["site-visit"], "not twice");
}

#[test]
fn tags_you_have_are_offered() {
    let mut p = sample_page();
    assert_eq!(p.rt.state.tag_hints(1, ""), ["planning", "talk", "reading", "trip"], "the last used first, without its own");
    assert_eq!(p.rt.state.tag_hints(1, "t"), ["talk", "trip"], "those that begin with it");
    p.click("add-detail");
    p.click("hint-trip");
    assert_eq!(tags_of(&p, 1), ["brief", "trip"]);
}

/// Without this somebody who writes without accents makes a second tag for the same thing.
#[test]
fn a_tag_is_found_without_its_accents() {
    let mut p = Page::new(sandstone::sample::app());
    p.frames(3);
    let all: Vec<u64> = p.rt.state.notes.iter().filter(|h| h.trashed.is_none()).map(|h| h.id).collect();
    for (id, tag) in all.iter().zip(["čekić", "zidar", "đak"]) { p.rt.state.add_tag(*id, tag) }
    let s = &p.rt.state;
    let found = |w: &str| s.find_tags(w).into_iter().map(|t| t.0).collect::<Vec<_>>();
    assert_eq!((found("cekic"), found("#ČEKIC"), found("čekić"), found("dak")), (vec!["čekić".into()], vec!["čekić".into()], vec!["čekić".into()], vec!["đak".to_owned()]));
    assert!(s.tag_hints(*all.last().unwrap(), "ceki").contains(&"čekić".into()));
    // And in order of the alphabet, not after Z.
    p.click("all-tags");
    p.click("tags-az");
    p.frames(2);
    let said: Vec<String> = p.rt.elements().into_iter().filter_map(|e| e.text.map(|t| t.to_string())).collect();
    let at = |t: &str| said.iter().rposition(|x| x.trim_start_matches('#') == t).unwrap_or_else(|| panic!("no {t} in {said:?}"));
    assert!(at("čekić") < at("đak") && at("đak") < at("zidar"), "{said:?}");
}

#[test]
fn a_tag_shows_its_notes_and_a_new_note_gets_it() {
    let mut p = sample_page();
    p.click("side-tag-planning");
    assert_eq!((p.rt.state.scope, p.rt.state.listed), (Scope::Tag(fixed("planning")), 1));
    p.click("new");
    assert_eq!(p.rt.state.open.as_ref().unwrap().tags, ["planning"]);
    assert_eq!(p.rt.state.listed, 2);
}

#[test]
fn a_tag_comes_off_and_undo_puts_it_back() {
    let mut p = sample_page();
    p.click("tag:brief");
    p.click("t-drop");
    assert!(tags_of(&p, 1).is_empty());
    assert_eq!(toast(&p), "#brief removed from this note");
    p.click("undo");
    assert_eq!(tags_of(&p, 1), ["brief"]);
}

#[test]
fn renaming_a_tag_changes_every_note_and_joins_two() {
    let mut p = sample_page();
    p.click("side-tag-talk");
    p.click("tag-menu");
    p.click("tag-ren");
    p.typed("Lecture");
    p.key(Key::Enter);
    p.frames(2);
    assert_eq!(tags_of(&p, 3), ["lecture", "reading"]);
    assert_eq!((toast(&p), p.rt.state.scope), ("#talk is now #lecture, 1 note", Scope::Tag(fixed("lecture"))));
    p.click("more-lecture");
    p.click("tag-ren");
    p.typed("reading");
    p.key(Key::Enter);
    p.frames(2);
    assert_eq!(tags_of(&p, 3), ["reading"]);
    assert_eq!(toast(&p), "#lecture is now part of #reading, 1 note");
    p.click("undo");
    assert_eq!(tags_of(&p, 3), ["lecture", "reading"]);
}

#[test]
fn removing_a_tag_everywhere_can_be_undone() {
    let mut p = sample_page();
    p.rt.state.add_tag(2, "brief");
    p.rt.state.pin_tag("brief");
    p.frames(2);
    p.click("all-tags");
    p.click("more-brief");
    p.click("tag-del");
    assert!(tags_of(&p, 1).is_empty() && tags_of(&p, 2) == ["planning"] && p.rt.state.pins.is_empty());
    assert_eq!(toast(&p), "#brief removed from 2 notes");
    p.click("undo");
    assert_eq!((tags_of(&p, 1), tags_of(&p, 2)), (vec!["brief"], vec!["planning", "brief"]));
    assert_eq!(p.rt.state.pins, ["brief"]);
}

#[test]
fn the_sidebar_keeps_a_few_tags_and_the_pinned_ones() {
    let mut p = sample_page();
    let says = |p: &Page| p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some("all-tags")).and_then(|e| e.accessible_name).unwrap_or_default();
    assert_eq!(says(&p), "Edit tags", "all of them are there already");
    for i in 0..100 {
        p.rt.state.add_tag(5, &format!("t{i}"));
    }
    p.rt.state.pin_tag("t77");
    let side = p.rt.state.side_tags();
    assert_eq!((side.len(), side[0]), (6, "t77"));
    p.rt.state.go(Scope::Tag(fixed("t99")));
    assert!(p.rt.state.side_tags().contains(&"t99"), "the open one is always there");
    p.rt.invalidate();
    p.frames(3);
    assert!(says(&p).starts_with("All 10"), "{}", says(&p));
    p.click("all-tags");
    p.typed("t9");
    p.key(Key::Down);
    p.key(Key::Enter);
    p.frames(2);
    assert_eq!(p.rt.state.scope, Scope::Tag(fixed("t90")), "the second of t9, t90, t91");
}

#[test]
fn search_finds_tags() {
    let mut p = sample_page();
    p.ctrl('k');
    p.typed("#pla");
    p.frames(2);
    p.key(Key::Enter);
    p.frames(2);
    assert_eq!(p.rt.state.scope, Scope::Tag(fixed("planning")));
    p.ctrl('k');
    p.typed("planning");
    settle(&mut p);
    assert!(p.rt.state.find.as_ref().unwrap().hits.iter().any(|h| h.id == 2), "a word finds notes by their tag too");
    // A tag nobody has offers nothing to press.
    p.key(Key::Escape);
    p.ctrl('k');
    p.typed("#zzz");
    p.key(Key::Down);
    p.key(Key::Enter);
    p.frames(2);
    assert!(p.rt.state.find.is_some());
}

#[test]
fn a_date_is_typed_picked_and_removed() {
    let mut p = page(vec![text("words")], 1);
    let today = when::today(p.rt.state.offset);
    p.click("add-detail");
    p.click("add-date");
    p.typed("tomorrow");
    p.frames(2);
    let date = |p: &Page| p.rt.state.note(1).unwrap().date;
    assert_eq!(date(&p), Some(Date { day: today + 1, minute: None }));
    p.key(Key::Tab);
    p.typed("9:30");
    p.frames(2);
    assert_eq!(date(&p), Some(Date { day: today + 1, minute: Some(570) }));
    p.key(Key::Enter);
    p.frames(2);
    assert!(p.rt.state.menu.is_none());
    p.click("date");
    // It shows the month of tomorrow, which on the last day of a month is the next one.
    if when::date(today).1 != when::date(today + 1).1 { p.click("month-back") }
    p.click(&format!("day{today}"));
    assert_eq!(date(&p), Some(Date { day: today, minute: Some(570) }), "another day keeps the time");
    p.click("month-on");
    let Some(Menu::Date { d, .. }) = &p.rt.state.menu else { panic!("the window closed") };
    let (y, m, _) = when::date(today);
    assert_eq!(d.month, y * 12 + m, "the next month");
    p.click("no-date");
    assert_eq!(date(&p), None);
}

#[test]
fn a_status_moves_and_comes_off_the_board() {
    let mut p = sample_page();
    p.rt.state.open_note(2);
    settle(&mut p);
    p.click("status");
    p.click("st3");
    assert_eq!((p.rt.state.note(2).unwrap().status.as_deref(), toast(&p)), (Some("done"), "Moved to Done"));
    p.click("undo");
    assert_eq!(p.rt.state.note(2).unwrap().status.as_deref(), Some("doing"));
    p.click("status");
    p.click("st-none");
    assert_eq!((p.rt.state.note(2).unwrap().status.as_deref(), toast(&p)), (None, "Removed from the board"));
}

#[test]
fn a_status_means_the_same_in_another_folder() {
    let mut p = sample_page();
    let col = |id: &str, name: &str, stage| Column { id: id.into(), name: name.into(), stage };
    let s = &mut p.rt.state;
    s.change_folder(1, |f| f.columns = Some(vec![col("c1", "To measure", Stage::Backlog), col("c2", "Drawing", Stage::Doing)]));
    let now = |s: &App| s.column(s.note(2).unwrap()).map(|c| c.name.clone());
    assert_eq!(now(s).as_deref(), Some("Drawing"), "a folder has the columns of the one around it");
    s.change_folder(1, |f| f.columns = Some(vec![col("c1", "To measure", Stage::Backlog)]));
    assert_eq!(now(s).as_deref(), Some("To measure"), "a column that is gone gives way to the first");
}

#[test]
fn details_are_there_after_a_restart_and_in_old_files() {
    let path = std::env::temp_dir().join(format!("sandstone-details-{}.db", std::process::id()));
    // A file as the version before this one left it.
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(
        "CREATE TABLE notes (id INTEGER PRIMARY KEY, title TEXT NOT NULL, preview TEXT NOT NULL, created INTEGER NOT NULL, edited INTEGER NOT NULL) STRICT;
         CREATE TABLE blocks (note INTEGER NOT NULL REFERENCES notes(id) ON DELETE CASCADE, id INTEGER NOT NULL, pos REAL NOT NULL, kind TEXT NOT NULL,
           text TEXT NOT NULL, marks TEXT NOT NULL, PRIMARY KEY (note, id)) STRICT, WITHOUT ROWID;
         INSERT INTO notes VALUES (1, 'Old', 'words', 1, 2);
         INSERT INTO blocks VALUES (1, 1, 1.0, 'title', 'Old', ''), (1, 2, 2.0, 'text', 'words', '');
         PRAGMA user_version = 1;").unwrap();
    drop(db);
    let mut p = Page::new(App::new(Box::new(Sqlite::open(&path).unwrap())));
    let date = Some(Date { day: 20_000, minute: Some(15) });
    p.rt.state.add_tag(1, "Čaša");
    p.rt.state.set_date(1, date);
    p.rt.state.place_for_test(1, "review");
    p.rt.state.pin_tag("čaša");
    p.rt.state.give(1, 12, true);
    p.rt.state.give(1, 7, true);
    p.rt.state.close();
    drop(p);
    let p = Page::new(App::new(Box::new(Sqlite::open(&path).unwrap()) as Box<dyn Store>));
    let h = p.rt.state.note(1).unwrap();
    assert_eq!((h.title.as_str(), h.tags.join(" ").as_str(), h.date, h.status.as_deref()), ("Old", "čaša", date, Some("review")));
    assert_eq!(p.rt.state.pins, ["čaša"]);
    assert_eq!(h.people.iter().map(|g| (g.who, g.at > 0)).collect::<Vec<_>>(), [(12, true), (7, true)]);
    assert_eq!(p.body(), ["p|words"]);
    drop(p);
    for end in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{end}", path.display()));
    }
}

#[test]
fn it_says_what_it_can_do_without_a_screen() {
    for ask in ["--help", "-h", "help"] {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_sandstone")).arg(ask).env_clear().output().unwrap();
        let words = String::from_utf8(out.stdout).unwrap();
        assert!(out.status.success() && ["--quick", "serve", "SANDSTONE_KEY"].iter().all(|x| words.contains(x)), "{words}");
    }
}

/// For the pictures of what is free, `SANDSTONE_ALONE=1`: people see there what they get without the plan.
#[test]
fn pictures_without_a_server_show_nobody_else() {
    for (name, scene) in sandstone::sample::SCENES.iter().filter(|x| x.0.starts_with("show-")) {
        for phone in [false, true] {
            let mut app = sandstone::sample::app();
            scene(&mut app);
            sandstone::sample::leave_all(&mut app);
            let mut rt = sized(app, if phone { (390.0, 844.0) } else { (1440.0, 900.0) });
            for _ in 0..30 { rt.invalidate(); rt.frame(0.05); std::thread::sleep(std::time::Duration::from_millis(2)); }
            for e in rt.elements() {
                let said = [e.text.as_deref(), e.label.as_deref()];
                assert!(!said.into_iter().flatten().any(|w| ["Share", "Synced", "Notifications", "Vesna", "Pavle,", "Luka", "Noor", "Somebody who left"].iter().any(|x| w.starts_with(x))), "{name} {:?} {:?}", e.key, said);
            }
        }
    }
}

/// The logo is the arch in three layers. There was a whole one before, and it must not be anywhere.
#[test]
fn the_logo_is_the_same_everywhere() {
    fn look(at: &std::path::Path, layers: &mut usize) {
        if at.is_dir() {
            for e in std::fs::read_dir(at).unwrap() { look(&e.unwrap().path(), layers) }
        } else if let Ok(t) = std::fs::read_to_string(at) {
            assert!(!t.contains("M20 212V96"), "the old logo is in {}", at.display());
            *layers += usize::from(t.contains("M11 28.5h8.5V33H11z"));
        }
    }
    let (root, mut layers) = (std::path::Path::new(env!("CARGO_MANIFEST_DIR")), 0);
    for f in ["src", "packaging", "android/res"] { look(&root.join(f), &mut layers) }
    assert!(layers >= 2, "the app and its icon have the layers");
}
