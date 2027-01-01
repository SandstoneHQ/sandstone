mod common;

use common::*;
use rune::{Key, Mods};
use sandstone::app::App;
use sandstone::doc::{Data, Kind};
use sandstone::library::{Row, Scope};
use sandstone::store::Sqlite;
use sandstone::sample;

/// The sample notes: Studio (Harbour Tower, Canal Houses), Home (Travel, Recipes) and Writing.
fn open() -> Page {
    let mut p = Page::new(sample::app());
    p.frames(3);
    p
}

/// Waits for the thread that has the notes.
fn settle(p: &mut Page) {
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
}

fn listed(p: &Page) -> Vec<String> {
    let s = &p.rt.state;
    s.rows.iter().map(|r| match r {
        Row::Head(h) => format!("[{h}]"),
        Row::Folder(f, n) => format!("{{{} {n}}}", s.folder_name(Some(*f))),
        Row::More(_, n) => format!("{{{n} more}}"),
        Row::Canvas(c) => s.canvas(*c).map_or_else(String::new, |c| format!("canvas {}", c.name)),
        Row::Note(i) => s.notes[*i].title.clone(),
    }).collect()
}

fn on_screen(p: &Page, key: &str) -> bool {
    p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn toast(p: &Page) -> &str {
    p.rt.state.toast.as_ref().map_or("", |t| t.words.as_str())
}

#[test]
fn a_folder_shows_only_what_is_in_it() {
    let mut p = open();
    assert_eq!(listed(&p), ["[Pinned]", "Design brief", "[Today]", "Weekly review", "[Yesterday]", "Talk at the school",
        "[This week]", "Stockholm, three days", "[This month]", "Coffee machine settings", "[Earlier]", "Library books"]);
    p.click("folder1");
    assert_eq!(listed(&p), ["{Harbour Tower 2}", "{Canal Houses 0}"], "what is in the folder inside it isn't there");
    assert!(!on_screen(&p, "folder5"));
    p.click("fold4");
    assert!(on_screen(&p, "folder5") && p.rt.state.scope == Scope::Folder(1), "the arrow only opens it");
    p.click("folder6");
    assert!(listed(&p).is_empty() && on_screen(&p, "empty-new"));
    p.click("side-inbox");
    assert_eq!(listed(&p), ["[This month]", "Coffee machine settings", "[Earlier]", "Library books"]);
}

/// Beside the list of a folder is a note of that folder, and never one from somewhere else that somebody would write into by mistake.
#[test]
fn a_folder_shows_a_note_that_is_in_it() {
    let mut p = open();
    let on_page = |p: &Page| p.rt.state.open.as_ref().map(|h| h.title.clone());
    let press = |p: &mut Page, key: &str| { p.click(key); settle(p) };
    press(&mut p, "folder2");
    assert_eq!(on_page(&p).as_deref(), Some("Design brief"), "it is in there, so it stays");
    press(&mut p, "folder1");
    assert_eq!(on_page(&p), None, "it is only in a folder inside this one");
    assert!(p.rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|w| w.starts_with("The notes are in the folders inside this one"))));
    press(&mut p, "side-inbox");
    assert_eq!(on_page(&p).as_deref(), Some("Coffee machine settings"));
    press(&mut p, "fold4");
    assert_eq!(on_page(&p).as_deref(), Some("Coffee machine settings"), "the arrow only opens the folder");
    press(&mut p, "folder6");
    assert_eq!(on_page(&p), None);
    assert!(p.rt.elements().iter().any(|e| e.text.as_deref() == Some("No note is open")));
    // Nothing that is typed goes anywhere.
    let words = |p: &Page| p.rt.state.notes.iter().map(|h| format!("{} {}", h.title, h.preview)).collect::<Vec<_>>();
    let was = words(&p);
    p.typed("lost");
    settle(&mut p);
    assert_eq!(words(&p), was);
    p.click("empty-new");
    settle(&mut p);
    assert_eq!(p.rt.state.open.as_ref().unwrap().folder, Some(6), "a new one is in that folder");
    // Everything, where the open one is too.
    press(&mut p, "side-all");
    assert_eq!(p.rt.state.open.as_ref().unwrap().folder, Some(6));
}

/// The words of an empty folder are gone when a note opens, and a note is gone when an empty folder is chosen. Neither stands over the other.
#[test]
fn nothing_of_the_page_before_stands_over_the_next() {
    let mut p = open();
    p.click("fold4");
    let leaving = |p: &Page| p.rt.elements().into_iter().filter(|e| e.exiting && e.rect[0] > 500.0).filter_map(|e| e.text).collect::<Vec<_>>();
    for (key, open) in [("folder6", false), ("side-inbox", true), ("folder6", false), ("side-all", true)] {
        p.click(key);
        assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
        for _ in 0..12 {
            p.frames(1);
            assert_eq!(leaving(&p), [] as [String; 0], "{key}");
        }
        assert_eq!(p.rt.state.open.is_some(), open);
        assert_eq!(on_screen(&p, "no-note"), !open);
    }
}

/// Going back leads to the note that was open before the folder was chosen.
#[test]
fn back_from_a_folder_leads_to_the_note_from_before() {
    let mut p = open();
    p.click("side-inbox");
    settle(&mut p);
    assert_eq!(p.rt.state.open.as_ref().unwrap().title, "Coffee machine settings");
    assert!(p.rt.update(|s, tx| { sandstone::way::back(s, tx); }) == ());
    settle(&mut p);
    assert_eq!((p.rt.state.open.as_ref().unwrap().title.as_str(), p.rt.state.scope), ("Design brief", Scope::All));
}

#[test]
fn a_note_opens_at_its_top_wherever_the_last_one_was() {
    let mut store = Sqlite::in_memory().unwrap();
    sample::fill(&mut store, vec![sample::long(6000), sample::long(5000)]);
    let mut p = Page::new(App::new(Box::new(store) as Box<dyn sandstone::store::Store>));
    p.frames(3);
    let ids: Vec<u64> = p.rt.state.notes.iter().map(|h| h.id).collect();
    for id in [ids[1], ids[0], ids[1]] {
        p.rt.update(|_, tx| tx.scroll_to_instant("page", 0.0, 9000.0));
        p.frames(4);
        assert!(p.rt.state.page_y > 8000.0, "far down first");
        p.rt.update(move |s, _| s.open_note(id));
        p.rt.state.saver.settle(std::time::Duration::from_secs(60));
        p.rt.invalidate();
        p.frames(4);
        assert_eq!((p.rt.state.open.as_ref().unwrap().id, p.rt.state.page_y), (id, 0.0));
        let title = sandstone::editor::row_key(p.rt.state.doc.blocks()[0].id);
        assert!(on_screen(&p, &title), "its title shows");
    }
}

#[test]
fn a_new_note_goes_to_the_open_folder() {
    let mut p = open();
    p.click("folder7");
    p.click("new");
    p.typed("Mine");
    assert_eq!(listed(&p)[..2], ["Mine", "Talk at the school"]);
    assert_eq!(p.rt.state.open.as_ref().unwrap().folder, Some(7));
    p.click("side-all");
    p.ctrl('n');
    assert_eq!(p.rt.state.open.as_ref().unwrap().folder, None, "from all notes, to the Inbox");
}

#[test]
fn editing_a_note_brings_it_to_today() {
    let mut p = open();
    p.click("n6");
    settle(&mut p);
    let id = p.rt.state.doc.blocks()[0].id;
    p.rt.state.doc.caret(id, 0);
    p.rt.invalidate();
    p.frames(2);
    p.typed("X");
    assert_eq!(listed(&p)[2..4], ["[Today]", "XLibrary books"]);
    assert!(!listed(&p).contains(&"[Earlier]".into()));
}

#[test]
fn the_trash_takes_a_note_and_undo_brings_it_back() {
    let mut p = open();
    p.click("more");
    assert!(on_screen(&p, "menu"));
    p.click("m-trash");
    settle(&mut p);
    assert!(!on_screen(&p, "menu"));
    assert_eq!(toast(&p), "Moved to Trash");
    assert_eq!(p.rt.state.open.as_ref().unwrap().title, "Weekly review", "the next one opens");
    assert_eq!(listed(&p)[..2], ["[Today]", "Weekly review"]);
    p.click("undo");
    settle(&mut p);
    assert_eq!(listed(&p)[..2], ["[Pinned]", "Design brief"]);
    assert_eq!(p.rt.state.open.as_ref().unwrap().title, "Design brief");
    assert!(p.rt.state.toast.is_none());
}

#[test]
fn a_note_goes_back_to_its_folder_from_the_trash() {
    let mut p = open();
    p.rt.state.trash_now(4);
    p.rt.invalidate();
    p.frames(2);
    p.click("side-trash");
    assert_eq!(listed(&p), ["[Today]", "Stockholm, three days"]);
    p.click("n4");
    settle(&mut p);
    p.click("put-back");
    assert_eq!(toast(&p), "Put back in Travel");
    assert!(listed(&p).is_empty());
    let h = p.rt.state.notes.iter().find(|h| h.id == 4).unwrap();
    assert_eq!((h.folder, h.trashed), (Some(5), None));
}

#[test]
fn messages_go_away_by_themselves() {
    let mut p = open();
    p.click("more");
    p.click("m-copy");
    assert_eq!(toast(&p), "Copied");
    assert!(p.clip.text().is_some_and(|t| t.starts_with("Design brief\n")));
    p.wait(5.2);
    assert!(p.rt.state.toast.is_none());
}

#[test]
fn pinning_and_moving_do_not_count_as_editing() {
    let mut p = open();
    let edited = p.rt.state.open.as_ref().unwrap().edited;
    p.click("more");
    p.click("m-pin");
    assert_eq!(listed(&p)[0], "[Today]");
    p.click("crumb");
    p.typed("trav").key(Key::Enter);
    p.frames(2);
    assert_eq!(toast(&p), "Moved to Travel");
    let h = p.rt.state.open.clone().unwrap();
    assert_eq!((h.folder, h.pinned, h.edited), (Some(5), false, edited));
    p.click("undo");
    assert_eq!(p.rt.state.open.as_ref().unwrap().folder, Some(2));
}

#[test]
fn a_folder_can_be_made_while_moving() {
    let mut p = open();
    p.click("crumb");
    p.key(Key::Down).key(Key::Up);
    p.typed("Plans 2027").key(Key::Enter);
    p.frames(2);
    assert_eq!(toast(&p), "Moved to Plans 2027");
    let f = p.rt.state.folders.iter().find(|f| f.name == "Plans 2027").unwrap();
    assert_eq!((p.rt.state.open.as_ref().unwrap().folder, f.parent), (Some(f.id), None));
}

#[test]
fn folders_are_made_renamed_and_coloured() {
    let mut p = open();
    p.click("add-folder");
    p.key(Key::Enter);
    assert!(on_screen(&p, "menu"), "a folder needs a name");
    p.typed("Garden").key(Key::Enter);
    p.frames(3);
    let id = p.rt.state.folders.last().unwrap().id;
    assert_eq!(p.rt.state.scope, Scope::Folder(id));
    p.click("folder-menu");
    p.click("m-rename");
    // The old name is selected, so typing replaces it.
    p.typed("Yard");
    p.click("make");
    p.click("folder-menu");
    p.click("dot4");
    let f = p.rt.state.folder(id).unwrap();
    assert_eq!((f.name.as_str(), f.color.as_deref()), ("Yard", Some("#3f8f4f")));
    p.click("folder-menu");
    p.click("m-inside");
    p.typed("Seeds").key(Key::Enter);
    assert_eq!(p.rt.state.folders.last().unwrap().parent, Some(id));
}

#[test]
fn removing_a_folder_keeps_what_was_in_it() {
    let mut p = open();
    p.click("folder2");
    p.click("folder-menu");
    p.click("m-remove");
    assert_eq!(toast(&p), "Harbour Tower removed. 2 notes moved to Studio");
    assert_eq!(p.rt.state.scope, Scope::Folder(1));
    assert_eq!(p.rt.state.open.as_ref().unwrap().folder, Some(1));
    p.click("undo");
    assert_eq!(p.rt.state.scope, Scope::Folder(2));
    assert_eq!(listed(&p).len(), 4);
    let names: Vec<&str> = p.rt.state.folders.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names[..3], ["Studio", "Harbour Tower", "Canal Houses"], "in its old place");
    // One with folders inside it.
    p.click("folder1");
    p.click("folder-menu");
    p.click("m-remove");
    assert!(p.rt.state.folders.iter().find(|f| f.id == 2).unwrap().parent.is_none());
}

#[test]
fn a_note_is_dragged_to_a_folder() {
    let mut p = open();
    let (a, b) = (p.rt.find("n2").unwrap(), p.rt.find("folder7").unwrap());
    p.rt.pointer_down(a.0, a.1);
    for i in 1..=10 {
        let k = i as f32 / 10.0;
        p.rt.pointer_move(a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k);
        p.frames(1);
    }
    assert_eq!(p.rt.state.drop_on, Some(Scope::Folder(7)));
    p.rt.pointer_up(b.0, b.1);
    p.frames(3);
    assert_eq!(toast(&p), "Moved to Writing");
    assert_eq!(p.rt.state.drop_on, None);
    assert_eq!(p.rt.state.open.as_ref().unwrap().id, 1, "dragging doesn't open it");
}

#[test]
fn menus_take_the_keyboard_and_give_it_back() {
    let mut p = open();
    let id = p.rt.state.doc.blocks()[1].id;
    p.rt.state.doc.caret(id, 3);
    p.rt.invalidate();
    p.frames(2);
    p.click("crumb");
    p.typed("zz");
    assert!(p.rt.state.doc.blocks()[1].edit.text.starts_with("64 flats"));
    p.key(Key::Escape);
    p.frames(3);
    assert!(!on_screen(&p, "menu") && p.focus_agrees());
    p.typed("!");
    assert!(p.rt.state.doc.blocks()[1].edit.text.starts_with("64 !flats"));
}

#[test]
fn search_finds_opens_and_creates() {
    let mut p = open();
    p.ctrl('k');
    p.frames(2);
    assert!(on_screen(&p, "find-box"));
    p.typed("school");
    settle(&mut p);
    let f = p.rt.state.find.as_ref().unwrap();
    assert_eq!((f.total, f.hits[0].title.as_str()), (1, "Talk at the school"));
    p.key(Key::Enter);
    settle(&mut p);
    assert!(p.rt.state.find.is_none());
    assert_eq!(p.rt.state.open.as_ref().unwrap().title, "Talk at the school");
    p.ctrl('k');
    p.typed("A thought");
    settle(&mut p);
    p.key(Key::Up);
    p.key(Key::Enter);
    p.frames(3);
    assert_eq!(p.rt.state.doc.title(), "A thought");
    p.typed("in words");
    assert_eq!(p.body(), ["p|in words"]);
}

#[test]
fn enter_waits_for_the_answer() {
    let mut p = open();
    p.ctrl('k');
    // Quicker than any answer: whatever is there when Enter is pressed, the right note opens.
    p.typed("coffee").key(Key::Enter);
    settle(&mut p);
    settle(&mut p);
    assert_eq!(p.rt.state.open.as_ref().unwrap().title, "Coffee machine settings");
}

#[test]
fn search_finds_words_typed_a_moment_ago() {
    let mut p = open();
    p.ctrl('n');
    p.typed("Zucchini");
    p.ctrl('k');
    p.typed("zucc");
    settle(&mut p);
    assert_eq!(p.rt.state.find.as_ref().unwrap().total, 1);
}

#[test]
fn search_goes_to_folders_and_runs_commands() {
    let mut p = open();
    p.ctrl('k');
    p.typed("recip");
    settle(&mut p);
    p.key(Key::Enter);
    p.frames(3);
    assert_eq!(p.rt.state.scope, Scope::Folder(6));
    p.ctrl('k');
    p.typed("hide");
    settle(&mut p);
    p.key(Key::Enter);
    p.frames(30);
    assert!(!on_screen(&p, "side") && on_screen(&p, "list"));
    p.ctrl('\\');
    p.frames(30);
    assert!(!on_screen(&p, "list"));
    p.ctrl('\\');
    p.frames(30);
    assert!(on_screen(&p, "side") && on_screen(&p, "list"));
}

#[test]
fn everything_else_fades_while_writing() {
    let mut p = open();
    let id = p.rt.state.doc.blocks()[1].id;
    p.rt.state.doc.caret(id, 0);
    p.rt.invalidate();
    p.frames(2);
    p.typed("abcde");
    assert_eq!(p.rt.state.letters, 5);
    p.rt.pointer_move(600.0, 500.0);
    p.frames(1);
    p.rt.pointer_move(640.0, 540.0);
    p.frames(2);
    assert_eq!(p.rt.state.letters, 0);
}

#[test]
fn right_click_opens_the_menu_of_that_note() {
    let mut p = open();
    let (x, y) = p.rt.find("n3").unwrap();
    p.rt.secondary_down(x, y);
    p.rt.secondary_up(x, y);
    p.frames(2);
    p.click("m-pin");
    assert_eq!(listed(&p)[..3], ["[Pinned]", "Design brief", "Talk at the school"]);
    assert_eq!(p.rt.state.open.as_ref().unwrap().id, 1);
}

#[test]
fn a_menu_works_from_the_keyboard() {
    let mut p = open();
    p.click("more");
    p.press(Key::Tab, Mods::NONE).key(Key::Enter);
    p.frames(3);
    assert_eq!(listed(&p)[0], "[Today]", "the first row, Unpin");
}

#[test]
fn folders_and_places_are_there_after_a_restart() {
    let path = std::env::temp_dir().join(format!("sandstone-library-{}.db", std::process::id()));
    {
        let mut db = sandstone::store::Sqlite::open(&path).unwrap();
        sample::fill(&mut db, vec![sample::brief(), sample::others().remove(0)]);
    }
    let mut p = Page::new(sandstone::app::App::at(&path));
    p.frames(3);
    p.click("first-folder");
    p.typed("Studio").key(Key::Enter);
    p.frames(3);
    p.click("folder-menu");
    p.click("m-inside");
    p.typed("Tower").key(Key::Enter);
    p.frames(3);
    p.click("side-all");
    settle(&mut p);
    p.click("crumb");
    p.typed("tower").key(Key::Enter);
    p.frames(3);
    p.rt.state.trash_now(2);
    p.ctrl('\\');
    p.rt.state.close();
    drop(p);

    let p = Page::new(sandstone::app::App::at(&path));
    let s = &p.rt.state;
    let tower = s.folders.iter().find(|f| f.name == "Tower").unwrap();
    assert_eq!(s.folder_name(tower.parent), "Studio");
    assert!(s.unfolded.contains(&tower.parent.unwrap()));
    assert_eq!(s.notes.iter().find(|h| h.id == 1).unwrap().folder, Some(tower.id));
    assert_eq!((s.in_trash, s.listed, s.hide), (1, 1, 1));
    drop(p);
    for end in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{end}", path.display()));
    }
}

#[test]
fn a_new_note_closes_what_is_open() {
    let mut p = open();
    p.ctrl('k');
    p.frames(2);
    p.ctrl('n');
    p.frames(3);
    p.typed("Straight in");
    assert!(p.rt.state.find.is_none() && p.focus_agrees());
    assert_eq!(p.rt.state.doc.title(), "Straight in");
}

#[test]
fn a_note_is_dragged_out_of_the_trash() {
    let mut p = open();
    p.rt.state.trash_now(4);
    p.rt.invalidate();
    p.frames(2);
    p.click("side-trash");
    let (a, b) = (p.rt.find("n4").unwrap(), p.rt.find("folder7").unwrap());
    p.rt.pointer_down(a.0, a.1);
    for i in 1..=10 {
        let k = i as f32 / 10.0;
        p.rt.pointer_move(a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k);
        p.frames(1);
    }
    p.rt.pointer_up(b.0, b.1);
    p.frames(3);
    let h = p.rt.state.notes.iter().find(|h| h.id == 4).unwrap();
    assert_eq!((h.folder, h.trashed), (Some(7), None));
}

#[test]
fn a_narrow_window_shows_the_sidebar_when_asked() {
    let mut rt = rune::App::new(sandstone::app::spec(sample::app)).headless_runtime((700.0, 600.0), rune::Env { system_dark: false, scale: 1.0 });
    rt.frame(0.0);
    let mut p = Page { rt, clip: rune::clipboard::memory(), seen: Vec::new(), in_step: false, calm: false };
    p.frames(3);
    assert!(!on_screen(&p, "side") && on_screen(&p, "list") && on_screen(&p, "new"));
    p.click("panel");
    p.frames(20);
    assert!(on_screen(&p, "side"));
    p.click("folder7");
    p.frames(30);
    assert!(!on_screen(&p, "side") && p.rt.state.scope == Scope::Folder(7));
}

fn press_note(p: &mut Page, id: u64, mods: rune::Mods) {
    let (x, y) = p.rt.find(&format!("n{id:x}")).unwrap_or_else(|| panic!("note {id} is not in the list"));
    p.rt.physical_input(rune::PhysicalInput::Modifiers(mods));
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    p.rt.physical_input(rune::PhysicalInput::Modifiers(rune::Mods::NONE));
    p.frames(2);
}

const CMD: rune::Mods = rune::Mods { cmd: true, ..rune::Mods::NONE };
const SHIFT: rune::Mods = rune::Mods { shift: true, ..rune::Mods::NONE };

fn in_list(p: &Page) -> Vec<u64> {
    p.rt.state.rows.iter().filter_map(|r| if let sandstone::library::Row::Note(i) = r { Some(p.rt.state.notes[*i].id) } else { None }).collect()
}

fn whole(p: &Page) -> (Vec<sandstone::store::Head>, Vec<sandstone::store::Folder>) {
    let (mut a, mut b) = (p.rt.state.notes.clone(), p.rt.state.folders.clone());
    a.sort_by_key(|h| h.id);
    b.sort_by_key(|f| f.id);
    (a, b)
}

#[test]
fn several_notes_are_chosen_moved_and_deleted() {
    let mut p = open();
    let all = in_list(&p);
    let was = whole(&p);
    assert_eq!(p.rt.state.open.as_ref().unwrap().id, all[0]);
    press_note(&mut p, all[2], CMD);
    assert_eq!(p.rt.state.picks.notes, [all[0], all[2]], "the open one is chosen already");
    assert_eq!(p.rt.state.open.as_ref().unwrap().id, all[0], "nothing else is opened");
    press_note(&mut p, all[3], SHIFT);
    assert_eq!(p.rt.state.picks.notes, all[2..4]);
    press_note(&mut p, all[0], SHIFT);
    assert_eq!(p.rt.state.picks.notes, all[..3], "from the same one, the other way");
    // To a folder that is typed.
    p.click("picks-move");
    p.typed("Writing").key(Key::Enter);
    p.frames(2);
    assert_eq!(toast(&p), "3 notes moved to Writing");
    assert!(all[..3].iter().all(|id| p.rt.state.note(*id).unwrap().folder == Some(7)));
    assert!(!p.rt.state.picks.any());
    p.click("undo");
    p.frames(2);
    assert_eq!(whole(&p), was);
    // With the keyboard to the Trash.
    press_note(&mut p, all[1], Mods::NONE);
    press_note(&mut p, all[2], CMD);
    p.click("picks-delete");
    assert_eq!(toast(&p), "2 notes moved to Trash");
    assert!(p.rt.state.open.as_ref().unwrap().trashed.is_none());
    // Out of there again, all at once.
    p.click("side-trash");
    let id = in_list(&p)[0];
    press_note(&mut p, id, CMD);
    p.click("picks-every");
    p.click("picks-back");
    assert!(in_list(&p).is_empty());
    assert!(all.iter().all(|id| p.rt.state.note(*id).unwrap().trashed.is_none()));
    // Esc lets go, and a press opens one as before.
    p.click("side-all");
    press_note(&mut p, all[1], CMD);
    p.key(Key::Escape);
    p.frames(2);
    assert!(!p.rt.state.picks.any());
    press_note(&mut p, all[2], Mods::NONE);
    assert_eq!(p.rt.state.open.as_ref().unwrap().id, all[2]);
}

#[test]
fn notes_and_folders_move_together() {
    let mut p = open();
    let all = in_list(&p);
    let was = whole(&p);
    let out: Vec<u64> = all.iter().copied().filter(|id| p.rt.state.note(*id).unwrap().folder.is_none_or(|f| !p.rt.state.path(f).contains(&4) && f != 7)).take(2).collect();
    press_note(&mut p, out[0], Mods::NONE);
    press_note(&mut p, out[1], CMD);
    let (x, y) = p.rt.find("folder4").unwrap();
    p.rt.physical_input(rune::PhysicalInput::Modifiers(CMD));
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    p.rt.physical_input(rune::PhysicalInput::Modifiers(rune::Mods::NONE));
    p.frames(2);
    assert_eq!(p.rt.state.picks.words(), "1 folder, 2 notes");
    // One of them is dragged, and all come along.
    let (a, b) = (p.rt.find(&format!("n{:x}", out[1])).unwrap(), p.rt.find("folder7").unwrap());
    p.rt.pointer_down(a.0, a.1);
    for i in 1..=10 {
        let k = i as f32 / 10.0;
        p.rt.pointer_move(a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k);
        p.frames(1);
    }
    p.rt.pointer_up(b.0, b.1);
    p.frames(3);
    assert_eq!(toast(&p), "1 folder, 2 notes moved to Writing");
    assert!(out.iter().all(|id| p.rt.state.note(*id).unwrap().folder == Some(7)));
    assert_eq!(p.rt.state.folder(4).unwrap().parent, Some(7));
    p.click("undo");
    p.frames(2);
    assert_eq!(whole(&p), was, "one Undo for all of it");
}

#[test]
fn notes_are_chosen_one_by_one_from_the_menu() {
    let mut p = open();
    let all = in_list(&p);
    let (x, y) = p.rt.find(&format!("n{:x}", all[1])).unwrap();
    p.rt.secondary_down(x, y);
    p.rt.secondary_up(x, y);
    p.frames(3);
    p.click("m-several");
    press_note(&mut p, all[2], Mods::NONE);
    assert_eq!(p.rt.state.picks.notes, all[1..3]);
    press_note(&mut p, all[1], Mods::NONE);
    assert_eq!(p.rt.state.picks.notes, [all[2]]);
    p.click("picks-done");
    assert!(!p.rt.state.picks.any());
}

#[test]
fn every_note_of_the_list_is_chosen_with_the_keyboard() {
    let mut p = open();
    let (all, was) = (in_list(&p), whole(&p));
    // A press on a note opens it, and the keyboard is still at the list.
    press_note(&mut p, all[2], Mods::NONE);
    settle(&mut p);
    p.press(Key::Text("a".into()), CMD);
    p.frames(2);
    assert_eq!(p.rt.state.picks.notes, all);
    p.press(Key::Text("a".into()), CMD);
    p.frames(2);
    assert_eq!(p.rt.state.picks.notes, all, "twice is the same");
    // A press on one lets go of the rest.
    press_note(&mut p, all[1], Mods::NONE);
    assert!(!p.rt.state.picks.any());
    p.press(Key::Text("a".into()), CMD);
    p.key(if cfg!(target_os = "macos") { Key::Backspace } else { Key::Delete });
    p.frames(3);
    assert!(in_list(&p).is_empty());
    assert_eq!(toast(&p), format!("{} notes moved to Trash", all.len()));
    p.click("undo");
    p.frames(3);
    assert_eq!(whole(&p), was);
    // In the words of a note it is for the words.
    p.click("side-all");
    press_note(&mut p, all[0], Mods::NONE);
    settle(&mut p);
    p.key(Key::Enter);
    p.frames(3);
    p.press(Key::Text("a".into()), CMD);
    p.frames(2);
    assert!(!p.rt.state.picks.any() && p.rt.state.doc.selection().is_some());
}

#[test]
fn a_thousand_notes_go_to_the_trash_at_once() {
    let mut store = Sqlite::in_memory().unwrap();
    sample::fill(&mut store, (0..1300).map(|i| vec![Data::new(Kind::Title, format!("Note {i}").as_str()), Data::new(Kind::Text, "Words")]).collect());
    let mut p = Page::new(App::new(Box::new(store)));
    p.frames(3);
    let at = std::time::Instant::now();
    p.press(Key::Text("a".into()), CMD);
    p.key(if cfg!(target_os = "macos") { Key::Backspace } else { Key::Delete });
    p.frames(2);
    let took = at.elapsed();
    assert!(in_list(&p).is_empty());
    settle(&mut p);
    assert_eq!(p.rt.state.notes.iter().filter(|h| h.trashed.is_some()).count(), 1300);
    assert!(took.as_millis() < 1500, "it took {took:?}");
}

/// What is in the folders inside it was in one list with its own notes, and nobody could tell which was where.
#[test]
fn the_folders_in_a_folder_are_lines_over_its_notes() {
    let mut p = open();
    let (folder, note) = (4, |p: &Page, t: &str| p.rt.state.notes.iter().find(|h| h.title == t).unwrap().id);
    let (a, b) = (note(&p, "Library books"), note(&p, "Coffee machine settings"));
    for id in [a, b] { p.rt.state.place(id, |h| h.folder = Some(folder)); }
    p.rt.state.relist();
    p.click("folder4");
    settle(&mut p);
    let head = ["{Travel 1}", "{Recipes 0}", "[Notes]", "Coffee machine settings", "Library books"];
    assert_eq!(listed(&p), head);
    // The number over the list is for its own notes, and each line says what it has when it is open.
    assert_eq!(p.rt.state.listed, 2);
    p.click("into5");
    settle(&mut p);
    assert_eq!((p.rt.state.scope, listed(&p).len()), (Scope::Folder(5), 1));
    // A note is dropped on the line of a folder.
    p.click("folder4");
    settle(&mut p);
    let at = |p: &Page, key: &str| { let (x, y) = p.rt.find(key).unwrap(); (x, y) };
    let ((x, y), (tx, ty)) = (at(&p, &format!("n{a:x}")), at(&p, "into6"));
    p.rt.pointer_move(x, y);
    p.rt.pointer_down(x, y);
    for (x, y) in [(x, y - 12.0), (tx, ty + 6.0), (tx, ty)] { p.rt.pointer_move(x, y); p.frames(3); }
    p.rt.pointer_up(tx, ty);
    settle(&mut p);
    assert_eq!(p.rt.state.note(a).unwrap().folder, Some(6));
    assert_eq!(listed(&p), ["{Travel 1}", "{Recipes 1}", "[Notes]", "Coffee machine settings"]);
    // Many of them leave room for the notes.
    p.rt.update(move |s, _| { for i in 0..12 { s.add_folder(&format!("F{i}"), Some(folder)); } s.relist() });
    p.frames(3);
    assert_eq!((listed(&p).len(), listed(&p)[10].as_str(), listed(&p)[12].as_str()), (13, "{4 more}", "Coffee machine settings"));
    p.click("into-more");
    p.frames(3);
    assert_eq!((listed(&p).len(), listed(&p)[13].as_str()), (16, "{F11 0}"));
    // In another folder, and back, they are few again or all. Either way the notes are there.
    p.click("side-all");
    settle(&mut p);
    assert!(listed(&p).iter().any(|x| x == "[Earlier]") && !listed(&p).iter().any(|x| x.starts_with('{')), "all notes are still by day");
}
