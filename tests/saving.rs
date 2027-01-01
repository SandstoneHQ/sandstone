mod common;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use common::*;
use rune::{Key, Mark, MarkRange};
use sandstone::app::App;
use sandstone::apps::canvas::{Canvas, Thing};
use sandstone::doc::{Data, Kind};
use sandstone::sample;
use sandstone::private::Shown;
use sandstone::spaces::Space;
use sandstone::store::{Folder, Head, Hit, Result, Save, Sqlite, Store};

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("sandstone-test-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }

    fn db(&self) -> PathBuf {
        self.0.join("notes.db")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What is on the disk now, read by a connection of its own.
fn saved(db: &Path) -> Vec<(Kind, String, Vec<MarkRange>)> {
    let mut s = Sqlite::open(db).unwrap();
    let Some(first) = s.list().unwrap().first().map(|h| h.id) else { return Vec::new() };
    let mut rows = s.load(first).unwrap();
    rows.sort_by(|a, b| a.1.total_cmp(&b.1));
    rows.into_iter().map(|(d, _)| (d.kind, d.text, d.marks)).collect()
}

fn shown(p: &Page) -> Vec<(Kind, String, Vec<MarkRange>)> {
    p.rt.state.doc.data().into_iter().map(|d| (d.kind, d.text, d.marks)).collect()
}

fn settle(p: &Page) {
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
}

#[test]
fn everything_comes_back_as_it_was() {
    let dir = Dir::new("round");
    sample::fill(&mut Sqlite::open(&dir.db()).unwrap(), vec![sample::brief()]);
    let mut p = Page::new(App::at(&dir.db()));
    assert_eq!(p.rt.state.doc.data().len(), sample::brief().len());
    let id = p.rt.state.doc.blocks()[1].id;
    p.rt.state.doc.caret(id, 0);
    p.rt.invalidate();
    p.frames(2);
    p.typed("- \u{e9}\u{65e5} \n\n# New\n[] tick me");
    p.key(Key::Tab).press(Key::Home, SHIFT).ctrl('b');
    p.press(Key::End, CTRL).press(Key::Home, SHIFT).key(Key::Backspace).key(Key::Backspace);
    p.wait(1.5);
    settle(&p);
    assert!(!p.rt.state.doc.has_changes(), "saved without being asked");
    assert_eq!(saved(&dir.db()), shown(&p));
    let again = Page::new(App::at(&dir.db()));
    assert_eq!(shown(&again), shown(&p));
    assert!(!again.rt.state.doc.has_changes());
}

#[test]
fn undo_is_saved_too() {
    let dir = Dir::new("undo");
    sample::fill(&mut Sqlite::open(&dir.db()).unwrap(), vec![sample::brief()]);
    let mut p = Page::new(App::at(&dir.db()));
    let before = shown(&p);
    p.rt.state.doc.caret(p.rt.state.doc.blocks()[3].id, 0);
    p.rt.invalidate();
    p.frames(2);
    p.ctrl('a').key(Key::Backspace);
    p.wait(0.5);
    settle(&p);
    assert_eq!(saved(&dir.db()).len(), 1);
    p.ctrl('z');
    p.wait(0.5);
    settle(&p);
    assert_eq!(saved(&dir.db()), before);
}

#[test]
fn it_saves_while_typing_goes_on() {
    let dir = Dir::new("during");
    sample::fill(&mut Sqlite::open(&dir.db()).unwrap(), vec![vec![Data::new(Kind::Title, "")]]);
    let mut p = Page::new(App::at(&dir.db()));
    p.rt.state.doc.caret(p.rt.state.doc.blocks()[0].id, 0);
    p.rt.invalidate();
    p.frames(1);
    // Ten keys a second for three seconds: there is never a pause of 0.3 s.
    for i in 0..30 {
        p.typed(&(i % 10).to_string());
        p.wait(0.083);
    }
    settle(&p);
    let n = saved(&dir.db())[0].1.len();
    assert!(n >= 19, "only {n} of 30 keys were on the disk by then");
}

#[test]
fn only_what_changed_is_written() {
    let mut p = page((0..2000).map(|i| text(&format!("{i}"))).collect(), 5);
    p.typed("x\ny");
    let c = p.rt.state.doc.take_changes();
    let mut got: Vec<_> = c.written.iter().map(|(d, _)| d.text.as_str()).collect();
    got.sort_unstable();
    assert_eq!((got, c.removed.len()), (vec!["4x", "y"], 0));
    p.key(Key::Backspace).key(Key::Backspace);
    let c = p.rt.state.doc.take_changes();
    // The line it joined says what it said on the disk, so only the empty one goes.
    assert_eq!((c.written.len(), c.removed.len()), (0, 1));
}

#[test]
fn a_thousand_blocks_put_in_one_place_stay_in_order() {
    let mut p = page(vec![text("a"), text("z")], 1);
    let doc = &mut p.rt.state.doc;
    let first = doc.blocks()[1].id;
    for _ in 0..1000 {
        let len = doc.get(first).unwrap().edit.text.len();
        doc.caret(first, len);
        doc.enter(0.0);
    }
    assert!(doc.blocks().windows(2).all(|w| w[0].pos < w[1].pos));
}

#[test]
fn notes_open_from_the_list_and_keep_their_changes() {
    let mut store = Sqlite::in_memory().unwrap();
    let mut notes = vec![sample::brief()];
    notes.extend(sample::others());
    sample::fill(&mut store, notes);
    let mut p = Page::new(App::new(Box::new(store)));
    let id = p.rt.state.doc.blocks()[0].id;
    p.rt.state.doc.caret(id, 0);
    p.rt.invalidate();
    p.frames(1);
    p.typed("My ");
    let open = |p: &mut Page, title: &str| {
        let key = format!("n{:x}", p.rt.state.notes.iter().find(|h| h.title == title).unwrap().id);
        let (x, y) = p.rt.find(&key).unwrap();
        p.rt.pointer_down(x, y);
        p.rt.pointer_up(x, y);
        p.frames(1);
        settle(p);
        p.frames(2);
        assert_eq!(p.rt.state.doc.title(), title);
    };
    open(&mut p, "Library books");
    open(&mut p, "My Design brief");
    p.ctrl('n');
    p.frames(1);
    assert_eq!(p.rt.state.notes.len(), 7);
    p.typed("Fresh\nwords");
    assert_eq!(p.rt.state.notes[0].title, "Fresh");
    assert_eq!(p.rt.state.notes[0].preview, "words");
}

/// A disk that refuses writes for a while.
struct Full(Sqlite, std::sync::Arc<std::sync::atomic::AtomicBool>);

impl Store for Full {
    fn forget(&mut self, notes: &[u64], folders: &[u64]) -> Result<()> { self.0.forget(notes, folders) }
    fn list(&mut self) -> Result<Vec<Head>> { self.0.list() }
    fn load(&mut self, id: u64) -> Result<Vec<(Data, f64)>> { self.0.load(id) }
    fn put_file(&mut self, id: u64, bytes: &[u8]) -> Result<()> { self.0.put_file(id, bytes) }
    fn file(&mut self, id: u64) -> Result<Vec<u8>> { self.0.file(id) }
    fn sweep(&mut self) -> Result<()> { self.0.sweep() }
    fn versions(&mut self, note: u64) -> Result<Vec<i64>> { self.0.versions(note) }
    fn version(&mut self, note: u64, at: i64) -> Result<Vec<Data>> { self.0.version(note, at) }
    fn keep(&mut self, note: u64) -> Result<()> { self.0.keep(note) }
    fn mentions(&mut self, id: u64) -> Result<Vec<u64>> { self.0.mentions(id) }
    fn delete(&mut self, id: u64) -> Result<()> { self.0.delete(id) }
    fn named_people(&mut self) -> Result<Vec<sandstone::mention::Mention>> { self.0.named_people() }
    fn ticks(&mut self) -> Result<Vec<sandstone::apps::tasks::Tick>> { self.0.ticks() }
    fn canvases(&mut self) -> Result<Vec<Canvas>> { self.0.canvases() }
    fn put_canvas(&mut self, c: &Canvas) -> Result<()> { self.0.put_canvas(c) }
    fn drop_canvas(&mut self, id: u64) -> Result<()> { self.0.drop_canvas(id) }
    fn things(&mut self, canvas: u64) -> Result<Vec<Thing>> { self.0.things(canvas) }
    fn put_things(&mut self, canvas: u64, put: &[Thing], gone: &[u64]) -> Result<()> { self.0.put_things(canvas, put, gone) }
    fn append(&mut self, h: &Head, d: &Data) -> Result<()> {
        if self.1.load(std::sync::atomic::Ordering::SeqCst) { Err("disk full".into()) } else { self.0.append(h, d) }
    }
    fn folders(&mut self) -> Result<Vec<Folder>> { self.0.folders() }
    fn put_folder(&mut self, f: &Folder) -> Result<()> { self.0.put_folder(f) }
    fn drop_folder(&mut self, id: u64) -> Result<()> { self.0.drop_folder(id) }
    fn setting(&mut self, key: &str) -> Result<Option<String>> { self.0.setting(key) }
    fn put_setting(&mut self, key: &str, value: &str) -> Result<()> { self.0.put_setting(key, value) }
    fn spaces(&mut self) -> Result<Vec<Space>> { self.0.spaces() }
    fn put_space(&mut self, x: &Space) -> Result<()> { self.0.put_space(x) }
    fn drop_space(&mut self, id: u64) -> Result<()> { self.0.drop_space(id) }
    fn search(&mut self, query: &str, most: usize, within: &Shown) -> Result<(Vec<Hit>, usize, usize)> { self.0.search(query, most, within) }
    fn index(&mut self) -> Result<bool> { self.0.index() }
    fn save_all(&mut self, s: &[Save]) -> Result<()> {
        if self.1.load(std::sync::atomic::Ordering::SeqCst) { Err("disk full".into()) } else { self.0.save_all(s) }
    }
}

/// As when it starts again for an update, and the one before still writes its last words on a slow disk.
#[test]
fn it_waits_for_the_one_that_is_still_closing() {
    let dir = Dir::new("closing");
    sample::fill(&mut Sqlite::open(&dir.db()).unwrap(), vec![vec![Data::new(Kind::Title, "Still here")]]);
    let (path, (has, it_has)) = (dir.db(), std::sync::mpsc::channel());
    let before = std::thread::spawn(move || {
        let db = rusqlite::Connection::open(path).unwrap();
        db.execute_batch("PRAGMA locking_mode = EXCLUSIVE; BEGIN IMMEDIATE; UPDATE notes SET title = 'Last words'; COMMIT;").unwrap();
        has.send(()).unwrap();
        std::thread::sleep(Duration::from_secs(8));
    });
    it_has.recv().unwrap();
    let p = Page::new(App::at(&dir.db()));
    assert_eq!(p.rt.state.trouble, None);
    assert_eq!(p.rt.state.notes.iter().map(|h| h.title.as_str()).collect::<Vec<_>>(), ["Last words"]);
    before.join().unwrap();
}

#[test]
fn a_failed_write_is_said_and_tried_again() {
    let dir = Dir::new("full");
    let mut db = Sqlite::open(&dir.db()).unwrap();
    sample::fill(&mut db, vec![vec![Data::new(Kind::Title, "a")]]);
    let full = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let mut p = Page::new(App::new(Box::new(Full(db, full.clone()))));
    p.rt.state.doc.caret(p.rt.state.doc.blocks()[0].id, 1);
    p.rt.invalidate();
    p.frames(1);
    p.typed("b");
    p.wait(0.5);
    assert!(!p.rt.state.saver.settle(Duration::from_secs(60)));
    p.frames(2);
    assert!(p.rt.state.trouble.as_deref().is_some_and(|t| t.contains("disk full")));
    assert_eq!(saved(&dir.db())[0].1, "a");
    full.store(false, std::sync::atomic::Ordering::SeqCst);
    p.typed("c");
    p.wait(0.5);
    settle(&p);
    p.frames(2);
    assert_eq!(p.rt.state.trouble, None);
    assert_eq!(saved(&dir.db())[0].1, "abc");
}

#[test]
fn a_task_added_onto_a_full_disk_is_there_once_and_only_once() {
    use sandstone::apps::{Id, Page as At};
    let dir = Dir::new("task");
    let mut db = Sqlite::open(&dir.db()).unwrap();
    sample::fill(&mut db, vec![vec![Data::new(Kind::Title, "a")]]);
    let full = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let mut p = Page::new(App::new(Box::new(Full(db, full.clone()))));
    p.calm = true;
    p.rt.update(|s, tx| s.visit(At::One(Id::Tasks), tx));
    p.frames(3);
    p.click("plug-tasks.sandstone-page:field:new");
    p.typed("One\n");
    settle(&p);
    full.store(true, std::sync::atomic::Ordering::SeqCst);
    p.typed("Two\n");
    p.wait(0.5);
    assert!(!p.rt.state.saver.settle(Duration::from_secs(60)));
    p.frames(2);
    assert!(p.rt.state.trouble.is_some());
    full.store(false, std::sync::atomic::Ordering::SeqCst);
    p.typed("Three\n");
    p.wait(0.5);
    settle(&p);
    p.frames(3);
    let mut store = Sqlite::open(&dir.db()).unwrap();
    let words: Vec<String> = store.ticks().unwrap().into_iter().map(|t| t.data.text).collect();
    assert_eq!(words, ["One", "Two", "Three"]);
}

#[test]
fn marks_and_kinds_survive_the_database() {
    let mut s = Sqlite::in_memory().unwrap();
    let url = "https://example.com/a b?c=d#e".to_owned();
    let mut blocks = vec![Data::new(Kind::Title, "t")];
    let all = [Mark::Bold, Mark::Italic, Mark::Underline, Mark::Strike, Mark::Code, Mark::Link(url)];
    blocks.push(text("abcdef").marked(all.into_iter().enumerate().map(|(i, m)| MarkRange::new(i..i + 1, m)).collect()));
    for l in 0..=5 {
        blocks.extend([Kind::Bullet(l), Kind::Number(l), Kind::Todo { level: l, done: l % 2 == 0, plan: sandstone::plan::Plan::NONE }].map(|k| Data::new(k, "x")));
    }
    blocks.extend([Kind::Heading, Kind::Subheading, Kind::Quote, Kind::Code, Kind::Rule].map(|k| Data::new(k, "")));
    sample::fill(&mut s, vec![blocks.clone()]);
    let mut back = s.load(1).unwrap();
    back.sort_by(|a, b| a.1.total_cmp(&b.1));
    assert_eq!(back.into_iter().map(|r| r.0).collect::<Vec<_>>(), blocks);
}

/// The other half of the test below: types into a real database until it is killed.
#[test]
fn child_types_until_killed() {
    let Some(db) = std::env::var_os("SANDSTONE_KILL_DB") else { return };
    let mut p = Page::new(App::at(Path::new(&db)));
    p.rt.state.doc.caret(p.rt.state.doc.blocks()[1].id, 0);
    p.rt.invalidate();
    p.frames(1);
    let start = Instant::now();
    let mut n = 0;
    while start.elapsed() < Duration::from_secs(30) {
        // Real time and the app's clock go together here, at a fast typist's twenty keys a second.
        std::thread::sleep(Duration::from_millis(50));
        p.typed(if n % 20 == 19 { "\n" } else { "x" });
        n += 1;
        p.wait(0.034);
        std::fs::write(Path::new(&db).with_extension("typed"), n.to_string()).unwrap();
    }
}

#[test]
fn a_killed_app_loses_at_most_the_last_second() {
    let runs: Vec<_> = (0..4).map(|run| std::thread::spawn(move || {
        let dir = Dir::new(&format!("kill{run}"));
        sample::fill(&mut Sqlite::open(&dir.db()).unwrap(), vec![vec![Data::new(Kind::Title, "t"), text("")]]);
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["child_types_until_killed", "--exact"]).env("SANDSTONE_KILL_DB", dir.db())
            .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
        std::thread::sleep(Duration::from_millis(3100 + run * 370));
        child.kill().unwrap(); // SIGKILL: no chance to say goodbye.
        child.wait().unwrap();
        let typed: usize = std::fs::read_to_string(dir.db().with_extension("typed")).unwrap().parse().unwrap();
        let back = saved(&dir.db());
        // Every key is one character or one new block.
        let kept: usize = back.iter().skip(1).map(|b| b.1.len()).sum::<usize>() + back.len() - 2;
        (typed, kept)
    })).collect();
    for r in runs {
        let (typed, kept) = r.join().unwrap();
        eprintln!("killed after {typed} keys, {kept} came back");
        assert!(typed > 20, "the child typed only {typed} keys");
        assert!(kept <= typed + 1 && kept + 24 >= typed, "{kept} of {typed} keys came back");
    }
}

#[test]
fn notes_from_the_first_version_are_kept() {
    let dir = Dir::new("upgrade");
    let db = rusqlite::Connection::open(dir.db()).unwrap();
    // Exactly what version 1 wrote.
    db.execute_batch(
        "CREATE TABLE notes (
           id INTEGER PRIMARY KEY, title TEXT NOT NULL, preview TEXT NOT NULL,
           created INTEGER NOT NULL, edited INTEGER NOT NULL) STRICT;
         CREATE TABLE blocks (
           note INTEGER NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
           id INTEGER NOT NULL, pos REAL NOT NULL, kind TEXT NOT NULL,
           text TEXT NOT NULL, marks TEXT NOT NULL,
           PRIMARY KEY (note, id)) STRICT, WITHOUT ROWID;
         PRAGMA user_version = 1;
         INSERT INTO notes VALUES (7, 'Old note', 'Kept words', 100, 200), (-9, 'Another', '', 90, 150);
         INSERT INTO blocks VALUES (7, 1, 1.0, 'title', 'Old note', ''), (7, 2, 2.0, 'p', 'Kept words', ''), (-9, 3, 1.0, 'title', 'Another', '');",
    ).unwrap();
    drop(db);
    for _ in 0..2 {
        let mut s = Sqlite::open(&dir.db()).unwrap();
        let notes = s.list().unwrap();
        assert_eq!(notes.len(), 2);
        assert_eq!((notes[0].id, notes[0].title.as_str(), notes[0].edited), (7, "Old note", 200));
        assert_eq!((notes[0].folder, notes[0].pinned, notes[0].trashed), (None, false, None));
        assert_eq!(s.load(7).unwrap()[1].0.text, "Kept words");
        assert_eq!(s.search("kept", 9, &sandstone::private::Shown::all()).unwrap().0[0].id, 7, "old notes can be found");
        assert_eq!(s.search("another", 9, &sandstone::private::Shown::all()).unwrap().0[0].id, -9_i64 as u64);
    }
}

/// The first words of a note stood behind each other without anything between them until 1.1.19. They are made again once, and nothing goes to
/// the other devices for that.
#[test]
fn the_first_words_of_notes_from_before_are_made_again() {
    let dir = Dir::new("previews");
    let todo = |w: &str| Data::new(Kind::Todo { done: false, level: 0, plan: sandstone::plan::Plan::NONE }, w);
    sample::fill(&mut Sqlite::open(&dir.db()).unwrap(), vec![vec![Data::new(Kind::Title, "Lists"), todo("Charge the laser"), todo("Ask about the back door")], vec![Data::new(Kind::Title, "One"), text("One line")]]);
    let raw = || rusqlite::Connection::open(dir.db()).unwrap();
    let changed = || raw().query_row("SELECT count(*) FROM changed", [], |r| r.get::<_, i64>(0)).unwrap();
    let now = || { let mut x = Sqlite::open(&dir.db()).unwrap().list().unwrap(); x.sort_by_key(|h| h.id); x.into_iter().map(|h| (h.preview, h.edited)).collect::<Vec<_>>() };
    let (was, before) = (now(), changed());
    assert_eq!(was[0].0, "Charge the laser, Ask about the back door");
    raw().execute_batch("UPDATE notes SET preview = 'Charge the laser Ask about the back door' WHERE id = 1; DELETE FROM settings WHERE key = 'previews'").unwrap();
    assert_eq!(now(), was, "they are as if they had been written today, and were not edited");
    assert_eq!(changed(), before, "nothing of it is sent");
    // Only once.
    raw().execute_batch("UPDATE notes SET preview = 'x' WHERE id = 1").unwrap();
    assert_eq!(now()[0].0, "x");
}

#[test]
fn a_newer_format_is_left_alone() {
    let dir = Dir::new("newer");
    drop(Sqlite::open(&dir.db()).unwrap());
    rusqlite::Connection::open(dir.db()).unwrap().execute_batch("PRAGMA user_version = 99").unwrap();
    assert!(Sqlite::open(&dir.db()).is_err_and(|e| e.contains("newer")));
}

#[test]
fn search_finds_words_from_their_start_and_keeps_up() {
    let mut s = Sqlite::in_memory().unwrap();
    sample::fill(&mut s, vec![
        vec![Data::new(Kind::Title, "Windows"), text("Three quotes."), text("Then the Fa\u{e7}ade.")],
        vec![Data::new(Kind::Title, "Facade sample"), text("\u{160}etnja do \u{110}or\u{111}a")],
        vec![Data::new(Kind::Title, "The facade again"), text("nothing")],
    ]);
    let ids = |s: &mut Sqlite, q: &str| s.search(q, 30, &sandstone::private::Shown::all()).unwrap().0.iter().map(|h| h.id).collect::<Vec<_>>();
    assert_eq!(ids(&mut s, "facade"), [2, 3, 1], "a title that begins with it, then one that has it, then the words");
    assert_eq!(ids(&mut s, "FACA thr"), [1], "every word has to be there");
    assert_eq!(ids(&mut s, "setnja djordja"), [2], "written with two letters by somebody who has no \u{111}");
    assert_eq!(ids(&mut s, "setnja dorda"), [2]);
    assert_eq!(ids(&mut s, "cade"), [] as [u64; 0]);
    assert_eq!(ids(&mut s, "\"*' OR ("), [] as [u64; 0], "nothing typed is a command to the database");
    assert_eq!(ids(&mut s, "  -- "), [] as [u64; 0]);
    let (hits, total, _) = s.search("facade", 1, &sandstone::private::Shown::all()).unwrap();
    assert_eq!((hits.len(), total), (1, 3));
    let h = &s.search("facade three", 9, &sandstone::private::Shown::all()).unwrap().0[0];
    assert_eq!(h.line, "Three quotes. Then the Fa\u{e7}ade.");
    assert_eq!(h.line_marks.iter().map(|r| &h.line[r.clone()]).collect::<Vec<_>>(), ["Three", "Fa\u{e7}ade"]);
    // Changed, put in the Trash, deleted.
    let mut head = s.list().unwrap().into_iter().find(|h| h.id == 3).unwrap();
    head.trashed = Some(5);
    s.save(&Save { head, changes: Default::default() }).unwrap();
    assert_eq!(ids(&mut s, "facade"), [2, 1]);
    s.delete(2).unwrap();
    assert_eq!(ids(&mut s, "facade"), [1]);
}

#[test]
fn letters_written_as_two_are_found() {
    let mut s = Sqlite::in_memory().unwrap();
    sample::fill(&mut s, vec![
        vec![Data::new(Kind::Title, "\u{110}or\u{111}e Petrovi\u{107}"), text("Plumber")],
        vec![Data::new(Kind::Title, "Breakfast"), text("Doru\u{10d}ak do devet, adjust the clock")],
        vec![Data::new(Kind::Title, "Address"), text("Lange Stra\u{df}e 4, and ask for \u{110}or\u{111}e")],
        vec![Data::new(Kind::Title, "Djordje from work"), text("")],
    ]);
    let ids = |s: &mut Sqlite, q: &str| { let mut x = s.search(q, 30, &sandstone::private::Shown::all()).unwrap().0.iter().map(|h| h.id).collect::<Vec<_>>(); x.sort(); x };
    // While it is typed only names of notes count, because few letters say little.
    assert_eq!(ids(&mut s, "djo"), [1, 4]);
    assert_eq!(ids(&mut s, "djordje"), [1, 3, 4]);
    assert_eq!(ids(&mut s, "Djordje Petrovic"), [1]);
    assert_eq!((ids(&mut s, "strasse"), ids(&mut s, "adjust")), (vec![3], vec![2]));
    let h = &s.search("djordje", 9, &sandstone::private::Shown::all()).unwrap().0.into_iter().find(|h| h.id == 1).unwrap();
    assert_eq!(&h.title[h.title_marks[0].clone()], "\u{110}or\u{111}e");
}

#[test]
fn an_import_onto_a_full_disk_says_so_and_leaves_nothing() {
    let dir = Dir::new("full-import");
    let from = dir.db().with_file_name("One.md");
    std::fs::write(&from, "words").unwrap();
    let full = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let mut p = Page::new(App::new(Box::new(Full(Sqlite::open(&dir.db()).unwrap(), full.clone()))));
    p.frames(2);
    p.click("first-bring");
    p.frames(3);
    p.click(if cfg!(target_os = "macos") { "bring-4" } else { "bring-3" });
    p.rt.resolve_file_dialog_files(Some(vec![from])).unwrap();
    for _ in 0..1000 {
        p.frames(1);
        if p.rt.state.bringing.is_none() { break }
        std::thread::sleep(Duration::from_millis(5));
    }
    p.frames(3);
    assert!(p.rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("could not be written"))));
    assert!(p.rt.state.notes.is_empty() && p.rt.state.folders.is_empty());
    full.store(false, std::sync::atomic::Ordering::SeqCst);
    p.wait(0.5);
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    assert_eq!(saved(&dir.db()), [], "nothing is written once there is room again");
}

#[cfg(unix)]
#[test]
fn only_its_owner_can_read_the_file() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Dir::new("rights");
    std::fs::write(dir.db(), "").unwrap();
    std::fs::set_permissions(dir.db(), std::fs::Permissions::from_mode(0o644)).unwrap();
    let _s = Sqlite::open(&dir.db()).unwrap();
    let all: Vec<_> = std::fs::read_dir(&dir.0).unwrap().map(|f| f.unwrap()).collect();
    assert!(!all.is_empty());
    for f in all {
        assert_eq!(f.metadata().unwrap().permissions().mode() & 0o777, 0o600, "{:?}", f.file_name());
    }
}

/// The note that was open stays on the page until the next one has been read. Words written in it meanwhile were lost once.
#[test]
fn what_is_written_while_another_note_comes_is_kept() {
    let mut p = Page::new(sample::app());
    let open = |p: &mut Page, id: u64| {
        let end = Instant::now() + Duration::from_secs(10);
        while p.rt.state.open.as_ref().is_none_or(|h| h.id != id) {
            assert!(Instant::now() < end, "note {id} never came");
            p.rt.invalidate();
            p.frames(1);
        }
    };
    p.rt.state.open_note(1);
    open(&mut p, 1);
    p.rt.update(|s, tx| {
        s.open_note(2);
        assert_eq!(s.open.as_ref().unwrap().id, 1, "the first one is still on the page");
        let (id, at) = { let b = &s.doc.blocks()[1]; (b.id, b.edit.text.len()) };
        s.doc.caret(id, at);
        s.doc.type_text(" Late words.", tx.clock());
        s.changed(tx);
    });
    open(&mut p, 2);
    settle(&p);
    let has = |p: &Page| p.rt.state.doc.blocks().iter().any(|b| b.edit.text.contains("Late words."));
    assert!(!has(&p));
    p.rt.state.open_note(1);
    open(&mut p, 1);
    assert!(has(&p), "what was written is gone");
}
