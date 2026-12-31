//! People: a note with a card on it, `@` that names them, and a page that collects where they come up.

mod common;

use common::*;
use rune::{Key, Mods};
use sandstone::app::App;
use sandstone::apps::{Id, Page as Shown};
use sandstone::doc::{Data, Kind};
use sandstone::library::Scope;
use sandstone::phone::Stop;
use sandstone::popup::Menu;
use sandstone::store::Sqlite;
use sandstone::who::{self, Card};
use sandstone::{links, sample};

struct Dir(std::path::PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("sandstone-who-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn settle(p: &mut Page) {
    p.wait(1.2);
    p.frames(3);
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
}

/// The field and the buttons of the page of everybody. The rows and what else is in them have keys of their own.
const FIND: &str = "plug-people.sandstone-page:field:find";
const NEW: &str = "plug-people.sandstone-page:new-person";
const BRING: &str = "plug-people.sandstone-page:bring-people";

/// Until People has drawn, which it does on a thread of its own.
fn drawn(p: &mut Page) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    for i in 0.. {
        p.rt.invalidate();
        p.frames(2);
        if i > 2 && !p.rt.state.plugs.busy() { break }
        assert!(std::time::Instant::now() < end, "People didn't answer");
        std::thread::sleep(std::time::Duration::from_millis(3));
    }
    p.frames(2);
}

fn has(p: &Page, key: &str) -> bool {
    p.rt.elements().into_iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

/// The florist, 970, and the others of somebody who plans weddings.
fn weddings() -> Page {
    let mut p = Page::new(sample::app());
    p.rt = runtime(sample::work());
    p.rt.update(|s, _| sample::vendors(s));
    settle(&mut p);
    p
}

fn open(p: &mut Page, id: u64) {
    p.rt.update(|s, tx| s.read_note(id, tx));
    settle(p);
    assert_eq!(p.rt.state.open.as_ref().map(|h| h.id), Some(id));
}

/// The caret on a new empty line at the end.
fn line(p: &mut Page) {
    let b = p.rt.state.doc.blocks().last().unwrap();
    let (id, end) = (b.id, b.edit.text.len());
    p.rt.state.doc.caret(id, end);
    p.rt.invalidate();
    p.frames(2);
    p.key(Key::Enter);
}

fn offered(p: &Page) -> Vec<String> {
    let s = &p.rt.state;
    let Some(f) = s.slash.as_ref().and_then(|m| m.notes.as_ref()).filter(|f| f.at) else { return Vec::new() };
    let team = f.team.iter().map(|t| format!("@{}", s.called(*t)));
    team.chain(f.notes.iter().map(|id| s.note(*id).unwrap().title.clone())).chain(f.new.iter().map(|n| format!("+{n}"))).collect()
}

fn last(p: &Page) -> &sandstone::doc::Block {
    p.rt.state.doc.blocks().last().unwrap()
}

fn linked(p: &Page) -> Option<(String, u64)> {
    let b = last(p);
    b.edit.marks().iter().find_map(|m| Some((b.edit.text[m.start..m.end].to_owned(), links::note(m.mark.link_url()?)?)))
}

fn by_name(p: &Page, name: &str) -> u64 {
    p.rt.state.notes.iter().find(|h| h.title == name).unwrap_or_else(|| panic!("nobody called {name}")).id
}

#[test]
fn at_and_a_name_make_somebody() {
    let mut p = Page::new(sample::app());
    p.rt.update(|s, tx| s.drop_app(Id::People, tx));
    let had = p.rt.state.in_inbox;
    line(&mut p);
    p.typed("Ask @Rosa Bloom");
    assert_eq!(offered(&p), ["+Rosa Bloom"]);
    p.key(Key::Enter);
    p.typed(" on Monday");
    settle(&mut p);
    let id = by_name(&p, "Rosa Bloom");
    assert_eq!((linked(&p), last(&p).edit.text.as_str()), (Some(("Rosa Bloom".into(), id)), "Ask Rosa Bloom on Monday"));
    let s = &p.rt.state;
    let h = s.note(id).unwrap();
    // Not in the folder of the note, which others may see, and not in the way in the Inbox.
    assert_eq!((h.folder, h.card.as_deref(), s.in_inbox, s.has_app(Id::People)), (None, Some(&Card::default()), had, true));
    assert_eq!(s.open.as_ref().unwrap().id, 1, "the note stays open");
    // Next time she is found, by any part of her name.
    p.key(Key::Enter);
    p.typed("@blo");
    assert_eq!(offered(&p), ["Rosa Bloom"]);
    p.key(Key::Enter);
    assert_eq!(linked(&p).unwrap().1, id);
    // Without the app she is in the Inbox like any note without a folder.
    p.rt.update(|s, tx| s.drop_app(Id::People, tx));
    p.rt.state.relist();
    assert_eq!(p.rt.state.in_inbox, had + 1);
}

#[test]
fn what_is_no_name_is_left_alone() {
    let mut p = Page::new(sample::app());
    let n = p.rt.state.notes.len();
    line(&mut p);
    for words in ["@home", "mail rosa@bloom.rs", "3 @ 5", "@Rosa 7"] {
        p.typed(words);
        assert!(offered(&p).is_empty(), "{words}: {:?}", offered(&p));
        p.key(Key::Enter);
    }
    // Escape leaves a name as words, however much more is typed.
    p.typed("@Ro").key(Key::Escape);
    p.typed("sa");
    assert!(offered(&p).is_empty());
    p.key(Key::Enter);
    p.typed("@Ro");
    assert_eq!(offered(&p), ["+Ro"], "another one is offered again");
    assert_eq!(p.rt.state.notes.len(), n);
    // In code it is code.
    let mut p = page(vec![Data::new(Kind::Code, "")], 1);
    p.typed("@Override");
    assert!(p.rt.state.slash.is_none());
    // And from the menu on `/`.
    let mut p = Page::new(sample::app());
    line(&mut p);
    p.typed("/person").key(Key::Enter);
    p.typed("Emil");
    assert_eq!(offered(&p), ["+Emil"]);
}

#[test]
fn in_a_task_it_says_who_it_is_for() {
    let mut p = weddings();
    open(&mut p, 981);
    line(&mut p);
    assert!(matches!(last(&p).kind, Kind::Todo { .. }), "after a task comes a task");
    p.typed("Order the arch @Lu");
    assert_eq!(offered(&p), ["@Luka", "+Lu"]);
    p.key(Key::Enter);
    assert_eq!(last(&p).edit.text, "Order the arch @Luka ");
    p.typed("friday").key(Key::Enter);
    let at = p.rt.state.doc.blocks().len() - 2;
    let b = &p.rt.state.doc.blocks()[at];
    let plan = p.rt.state.doc.plan(b.id).unwrap();
    assert_eq!((b.edit.text.as_str(), plan.people().collect::<Vec<_>>(), plan.day.is_some()), ("Order the arch", vec![4], true));
    // A name that is whole needs no menu, so Enter keeps the task at once.
    p.typed("Fold napkins @Vesna");
    assert!(offered(&p).is_empty());
    p.key(Key::Enter);
    let b = &p.rt.state.doc.blocks()[p.rt.state.doc.blocks().len() - 2];
    assert_eq!((b.edit.text.as_str(), p.rt.state.doc.plan(b.id).unwrap().people().collect::<Vec<_>>()), ("Fold napkins", vec![2]));
    // Somebody with a card is linked, and the task isn't for them.
    p.typed("Thank @Tomas").key(Key::Enter);
    assert_eq!(linked(&p).unwrap().0, "Tomas Reid");
}

#[test]
fn their_page_collects_itself() {
    let mut p = weddings();
    open(&mut p, 970);
    let said: Vec<(u64, String)> = p.rt.state.who.named.iter().filter(|n| !n.open).map(|n| (n.note, n.text.clone())).collect();
    assert_eq!(said, [
        (980, "Rosa Bloom, Arch and twelve tables, \u{20ac}2,400".to_owned()),
        (981, "Rosa Bloom says ranunculus hold better in the heat, and the arch needs two people to carry.".to_owned()),
        (982, "Rosa Bloom, on time and calm".to_owned()),
    ], "a cell of a table brings its row");
    let block = |p: &Page, words: &str| p.rt.state.who.named.iter().find(|n| n.text.contains(words)).unwrap().block;
    // A task is there to be ticked, and isn't told twice.
    let t = block(&p, "barn door");
    assert!(has(&p, &format!("tick{t:x}")) && !has(&p, &format!("named{t:x}")));
    p.click(&format!("tick{t:x}"));
    settle(&mut p);
    assert!(p.rt.state.who.named.iter().any(|n| n.block == t && !n.open));
    // A line opens its note.
    let l = block(&p, "calm");
    p.click(&format!("named{l:x}"));
    settle(&mut p);
    assert_eq!(p.rt.state.open.as_ref().unwrap().id, 982);
    // A note in the Trash is no place where somebody comes up, and a new name is in every line.
    p.rt.update(|s, tx| s.trash(980, tx));
    open(&mut p, 970);
    let title = p.rt.state.doc.blocks()[0].id;
    p.rt.state.doc.caret(title, 10);
    p.rt.invalidate();
    p.frames(2);
    p.typed("berg");
    settle(&mut p);
    open(&mut p, 971);
    assert!(p.rt.state.who.named.is_empty() && !has(&p, "collected"));
    open(&mut p, 970);
    let all = &p.rt.state.who.named;
    assert!(all.iter().all(|n| n.note != 980 && n.text.contains("Rosa Bloomberg")), "{all:?}");
}

#[test]
fn a_card_says_how_to_reach_them() {
    let dir = Dir::new("card");
    let db = dir.0.join("notes.db");
    let mut p = Page::new(sample::app());
    let start = || runtime(App::new(Box::new(Sqlite::open(&db).unwrap())));
    p.rt = start();
    let clip = p.clip.clone();
    p.rt.use_clipboard(&clip);
    p.rt.update(|s, tx| { s.welcome = false; s.open_app(Id::People, tx) });
    drawn(&mut p);
    p.click(NEW);
    drawn(&mut p);
    p.typed("Emil");
    settle(&mut p);
    let id = by_name(&p, "Emil");
    p.click("card");
    p.frames(3);
    p.typed("Piano  tuner").key(Key::Tab);
    p.typed("+381 60 (12) 34").key(Key::Tab);
    p.typed("emil@tune.example");
    // It is on the card before the window closes.
    let want = Card::new("Piano tuner", "+381 60 (12) 34", "emil@tune.example");
    assert_eq!(p.rt.state.note(id).unwrap().card.as_deref(), Some(&want));
    p.key(Key::Enter);
    assert!(p.rt.state.menu.is_none());
    p.frames(3);
    p.click("card-call");
    p.frames(2);
    assert_eq!(p.clip.content().unwrap().text(), "+381 60 (12) 34", "a computer copies it");
    p.click("card-write");
    p.frames(2);
    assert_eq!(p.clip.content().unwrap().text(), "+381 60 (12) 34", "an email is written, not copied");
    settle(&mut p);
    p.rt = start();
    settle(&mut p);
    assert_eq!(p.rt.state.note(id).unwrap().card.as_deref(), Some(&want));
    // Only a note again, and back.
    p.rt.update(|s, tx| who::turn(s, id, false, tx));
    p.frames(3);
    assert!(p.rt.state.note(id).unwrap().card.is_none() && !has(&p, "card"));
    p.click("undo");
    assert_eq!(p.rt.state.note(id).unwrap().card.as_deref(), Some(&want));
}

#[test]
fn everybody_is_on_one_page() {
    let mut p = weddings();
    p.press(Key::Escape, Mods::NONE);
    p.rt.update(|s, tx| s.open_app(Id::People, tx));
    settle(&mut p);
    drawn(&mut p);
    let shown = |p: &Page| (970..977).filter(|id| has(p, &format!("person{id:x}"))).collect::<Vec<_>>();
    assert_eq!(shown(&p).len(), 7);
    // Those with an account are in the same list.
    assert!(has(&p, "mate1") && has(&p, "mate2") && has(&p, "mate4"));
    p.click(FIND);
    // By what they do, by a number without its spaces, and by a letter without its accent.
    for (typed, who) in [("florist", vec![970]), ("0601234567", vec![970]), ("601234567", vec![970]), ("ilic barn", vec![971]), ("nobody", vec![])] {
        p.ctrl('a');
        p.typed(typed);
        p.frames(2);
        assert_eq!(shown(&p), who, "{typed}");
    }
    p.ctrl('a');
    p.typed("photographer").key(Key::Enter);
    drawn(&mut p);
    settle(&mut p);
    assert_eq!(p.rt.state.open.as_ref().unwrap().id, 972);
    // One folder only has those that are in it.
    let f = p.rt.state.folders.iter().find(|f| f.name == "Mila and Jonas").unwrap().id;
    p.rt.state.place(972, |h| h.folder = Some(f));
    p.rt.update(|s, tx| sandstone::apps::show_in(s, Id::People, f, tx));
    drawn(&mut p);
    assert_eq!(shown(&p), [972]);
    // Somebody new is in that folder too.
    p.click(FIND);
    p.ctrl('a');
    p.key(Key::Backspace);
    drawn(&mut p);
    p.click(NEW);
    drawn(&mut p);
    p.typed("Emil");
    settle(&mut p);
    assert_eq!(p.rt.state.note(by_name(&p, "Emil")).unwrap().folder, Some(f));
}

/// What `drawn` waits for is only what the plugin says. The people are right before that.
#[test]
fn the_page_of_everybody_follows_what_happens() {
    let mut p = weddings();
    // Only those with a card, as for somebody without an account.
    p.rt.state.sync.me = None;
    p.rt.update(|s, tx| s.open_app(Id::People, tx));
    drawn(&mut p);
    let said = |p: &Page, w: &str| p.rt.elements().iter().any(|e| e.text.as_deref() == Some(w) && !e.exiting);
    let first = |p: &Page| { let at = |id: u64| p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&format!("person{id:x}"))).map(|e| e.rect[1]); (970..977).filter_map(|id| Some((at(id)?, id))).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1 };
    assert!(said(&p, "7 people") && has(&p, "call3ca") && has(&p, BRING));
    assert_eq!(first(&p), 971);
    // Another name, in the Trash and back, while the plugin does nothing.
    p.rt.state.plugs.holds = true;
    p.rt.update(|s, _| drop(s.place(972, |h| h.title = "Aaron Marsh".into())));
    p.frames(2);
    assert_eq!(first(&p), 972);
    p.rt.update(|s, tx| s.trash(970, tx));
    p.frames(2);
    assert!(said(&p, "6 people") && !has(&p, "person3ca"));
    p.click("undo");
    p.frames(2);
    assert!(said(&p, "7 people") && has(&p, "person3ca"));
    p.click(FIND);
    p.typed("florist");
    p.frames(2);
    assert!(said(&p, "1 of 7") && has(&p, "person3ca") && !has(&p, "person3cc"));
    p.typed("x");
    p.frames(2);
    assert!(said(&p, "Nobody matches \u{201c}floristx\u{201d}") && has(&p, FIND));
    p.rt.state.plugs.holds = false;
    // What is written there is still there after looking at somebody.
    p.key(Key::Backspace);
    drawn(&mut p);
    p.click("person3ca");
    settle(&mut p);
    p.rt.update(|s, tx| s.open_app(Id::People, tx));
    drawn(&mut p);
    assert!(said(&p, "1 of 7"));
    // Everybody is gone: it says how to begin, and undo brings them back.
    p.ctrl('a');
    p.rt.update(|s, tx| for id in 970..977 { s.trash(id, tx) });
    // A plugin hears of changes that follow each other once in 0.7 s.
    p.wait(0.8);
    drawn(&mut p);
    assert!(said(&p, "Nobody here yet") && has(&p, NEW) && has(&p, BRING) && !has(&p, FIND));
    p.click("undo");
    p.wait(0.8);
    drawn(&mut p);
    assert!(!said(&p, "Nobody here yet"));
    // Another workspace has its own.
    p.rt.update(|s, _| { let x = s.add_space("Boat"); s.enter(sandstone::spaces::Within::Only(Some(x))) });
    drawn(&mut p);
    assert!(said(&p, "Nobody here yet"));
}

#[test]
fn only_chosen_contacts_come_from_a_file() {
    let mut p = weddings();
    let dir = Dir::new("contacts");
    let file = dir.0.join("all.vcf");
    let one = |n: &str, t: &str| format!("BEGIN:VCARD\nVERSION:3.0\nFN:{n}\nTEL:{t}\nEND:VCARD\n");
    std::fs::write(&file, [one("Zora", "1234"), one("Rosa Bloom", "060 123 4567"), one("Aleksa", "555 1")].concat()).unwrap();
    let n = p.rt.state.notes.len();
    p.rt.update(|s, tx| who::read(s, &file, tx));
    p.frames(3);
    // In order, nobody ticked, and the one that is here already can't be.
    assert!(has(&p, "contact0") && has(&p, "contact2"));
    p.click("contact1");
    p.click("take-contacts");
    assert_eq!(p.rt.state.notes.len(), n, "nobody was ticked");
    p.click("contact0");
    p.frames(2);
    p.click("take-contacts");
    settle(&mut p);
    let s = &p.rt.state;
    assert_eq!((s.notes.len(), s.apps.page), (n + 1, Shown::One(Id::People)));
    let id = by_name(&p, "Aleksa");
    assert_eq!(p.rt.state.note(id).unwrap().card.as_deref(), Some(&Card::new("", "555 1", "")));
    p.click("undo");
    p.frames(2);
    assert!(p.rt.state.note(id).unwrap().trashed.is_some());
    // Something else than contacts says so.
    std::fs::write(&file, "hello").unwrap();
    p.rt.update(|s, tx| who::read(s, &file, tx));
    assert!(p.rt.state.over.is_none());
}

#[test]
fn somebody_can_be_forgotten_everywhere() {
    let mut p = weddings();
    open(&mut p, 970);
    p.click("more");
    p.frames(3);
    p.click("m-forget-them");
    p.frames(3);
    assert!(matches!(p.rt.state.menu, Some(Menu::Forget { .. })));
    p.click("forget-no");
    p.frames(3);
    assert!(p.rt.state.note(970).is_some() && p.rt.state.menu.is_none());
    // One of the notes that name her is open.
    open(&mut p, 981);
    p.rt.update(|s, tx| sandstone::popup::open(s, Menu::Note { id: 970, at: sandstone::popup::At::Point([400.0, 300.0]) }, tx));
    p.frames(3);
    p.click("m-forget-them");
    p.frames(3);
    p.click("forget-yes");
    settle(&mut p);
    let words = |p: &Page, id: u64| p.rt.state.saver.hand().load(id).unwrap().into_iter().map(|b| b.0.text).collect::<Vec<_>>().join("\n");
    assert!(p.rt.state.notes.iter().all(|h| h.id != 970));
    assert!(p.rt.state.saver.hand().load(970).is_err(), "gone from the disk");
    for id in [980, 981, 982] {
        let w = words(&p, id);
        assert!(!w.contains("Rosa") && w.contains("somebody"), "{w}");
    }
    assert!(words(&p, 981).contains("Send somebody the size of the barn door"));
    assert!(p.rt.state.doc.blocks()[1].edit.text.starts_with("somebody says ranunculus"), "also in the open one");
    assert!(words(&p, 982).contains("The Harbour Quartet"), "others stay");
}

#[test]
fn on_a_phone_they_are_as_near() {
    let mut p = Page::new(sample::app());
    p.rt = sized(sample::work(), (390.0, 844.0));
    p.rt.update(|s, _| { sample::vendors(s); s.step(Stop::Home) });
    settle(&mut p);
    p.rt.update(|s, tx| s.open_app(Id::People, tx));
    settle(&mut p);
    drawn(&mut p);
    assert!(has(&p, "call3ca") && has(&p, "write3ca") && !has(&p, "call3cc"));
    p.click("person3ca");
    settle(&mut p);
    assert_eq!(p.rt.state.open.as_ref().unwrap().id, 970);
    assert!(has(&p, "card-call") && has(&p, "collected"));
    p.click("card");
    p.frames(20);
    assert!(has(&p, "card-phone"));
    p.rt.update(|s, tx| sandstone::popup::close(s, tx));
    p.frames(20);
    p.rt.update(|s, tx| { sandstone::phone::back(s, tx); });
    p.frames(20);
    assert_eq!(p.rt.state.apps.page, Shown::One(Id::People));
}

#[test]
fn the_next_project_names_the_same_people() {
    let mut p = weddings();
    let f = p.rt.state.folders.iter().find(|f| f.name == "Mila and Jonas").unwrap().id;
    // A page of a person in a project is about them, and isn't copied with it.
    p.rt.state.place(971, |h| h.folder = Some(f));
    let n = p.rt.state.notes.iter().filter(|h| h.card.is_some()).count();
    p.rt.update(|s, tx| { sandstone::starter::open(s, f, tx); sandstone::starter::start(s, tx) });
    settle(&mut p);
    assert_eq!(p.rt.state.notes.iter().filter(|h| h.card.is_some()).count(), n);
    p.rt.state.go(Scope::All);
    open(&mut p, 970);
    let budgets = p.rt.state.who.named.iter().filter(|n| n.text.contains("Arch and twelve")).count();
    assert_eq!(budgets, 2, "the copy links to her too");
}

/// In any line `@` finds those who can open the note first, and says who they are when it is pressed.
#[test]
fn at_finds_somebody_with_an_account_first() {
    let mut p = weddings();
    open(&mut p, 981);
    line(&mut p);
    p.key(Key::Enter);
    assert!(matches!(last(&p).kind, Kind::Text), "an empty task becomes text");
    p.typed("@L");
    assert_eq!(offered(&p), ["@Luka", "Lena Marsh", "+L"], "with an account, with a card, and somebody new last");
    let new = p.rt.elements().into_iter().filter_map(|e| e.text).find(|t| t.starts_with("Add "));
    assert_eq!(new.as_deref(), Some("Add \u{201c}L\u{201d} to People"));
    p.key(Key::Enter);
    p.typed(" knows");
    let b = last(&p);
    let (id, to) = (b.id, b.edit.marks()[0].mark.link_url().and_then(sandstone::mention::read).unwrap());
    assert_eq!((b.edit.text.as_str(), to.who, to.by), ("@Luka knows", 4, 1));
    // A whole name still has to be chosen, because nothing else says that it is meant.
    p.key(Key::Enter);
    p.typed("@Vesna");
    assert_eq!(offered(&p)[0], "@Vesna");
    p.key(Key::Escape);
    // A press says who that is.
    let i = p.rt.state.doc.find(id).unwrap();
    let (x, y) = p.point(i, 2);
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    p.frames(3);
    assert!(matches!(p.rt.state.over, Some(sandstone::over::Over::Mate(4))));
    assert!(has(&p, "mate-write"));
    p.key(Key::Escape);
    p.frames(2);
    assert!(p.rt.state.over.is_none() && p.rt.state.open.as_ref().unwrap().id == 981);
    // Outside of Sandstone it is only the words.
    let d = p.rt.state.doc.get(id).unwrap().data();
    assert_eq!(sandstone::export::markdown(std::slice::from_ref(&d), 0, &|_| None).trim(), "@Luka knows");
    // An agent is told who is meant, so that a line it writes back still names them.
    assert!(sandstone::export::markdown(&[d], 0, &|a| matches!(a, sandstone::export::Away::Person).then(String::new)).contains("(sandstone://person/4/1/"));
}

/// People has those with an account and those with a card, each once, and shows what somebody has to do.
#[test]
fn somebody_with_an_account_has_a_window() {
    let mut p = weddings();
    open(&mut p, 981);
    line(&mut p);
    p.typed("Fold napkins @Luka").key(Key::Enter);
    settle(&mut p);
    p.press(Key::Escape, Mods::NONE);
    p.rt.update(|s, tx| s.open_app(Id::People, tx));
    settle(&mut p);
    drawn(&mut p);
    let mail = p.rt.state.person(4).unwrap().email.clone();
    p.click(FIND);
    p.typed("luka");
    p.frames(2);
    assert!(has(&p, "mate4") && !has(&p, "mate2") && !has(&p, "person3ca"));
    p.key(Key::Enter);
    drawn(&mut p);
    settle(&mut p);
    let says = |p: &Page, w: &str| p.rt.elements().iter().any(|e| e.text.as_deref() == Some(w) && !e.exiting);
    assert!(matches!(p.rt.state.over, Some(sandstone::over::Over::Mate(4))) && says(&p, "To do") && says(&p, &mail), "Return opens the first one");
    let x = sandstone::mate::facts(&p.rt.state, 4);
    assert!(x.todo.iter().any(|n| matches!(n.1, sandstone::project::Thing::Task(i) if p.rt.state.apps.tasks.all[i].data.text.contains("napkins"))));
    // A task leads to its note, and the window doesn't stay in front of it.
    p.rt.update(|s, tx| s.look_into(981, tx));
    p.frames(2);
    assert!(p.rt.state.over.is_none() && p.rt.state.open.as_ref().unwrap().id == 981);
    p.key(Key::Escape);
    // A page about the same person, with the same email, isn't a second one.
    p.rt.state.place(970, |h| h.card = Some(Box::new(Card::new("Drives the van", "+381 60 1", &mail))));
    p.rt.update(|s, tx| s.open_app(Id::People, tx));
    drawn(&mut p);
    p.click(FIND);
    p.ctrl('a');
    p.typed("van");
    p.frames(2);
    assert!(has(&p, "mate4") && !has(&p, "person3ca") && has(&p, "call-4"));
}

/// A line that named somebody came while this device had an older version. Updated, it knows who is meant.
#[test]
fn a_name_from_before_the_update_is_found() {
    use sandstone::{mention::To, store::{Save, Store}};
    let dir = Dir::new("older");
    let file = dir.0.join("notes.db");
    let to = To { who: 4, by: 1, at: 1_798_700_000 };
    let blocks = vec![Data::new(Kind::Title, "Plan"), Data::new(Kind::Text, "Ask @Luka").marked(vec![rune::MarkRange::new(4..9, rune::Mark::Link(to.address()))])];
    let head = sandstone::store::Head { id: 5, title: "Plan".into(), created: 1, edited: 1, ..Default::default() };
    let mut db = Sqlite::open(&file).unwrap();
    db.save(&Save { head, changes: sandstone::doc::Doc::new(blocks).take_changes() }).unwrap();
    let was = db.named_people().unwrap();
    assert_eq!((was.len(), was[0].to, was[0].words.as_str()), (1, to, "Ask @Luka"));
    drop(db);
    rusqlite::Connection::open(&file).unwrap().execute_batch("DROP TABLE mentions; ALTER TABLE canvases DROP COLUMN folder; PRAGMA user_version = 26").unwrap();
    let mut db = Sqlite::open(&file).unwrap();
    assert_eq!(db.named_people().unwrap(), was);
    // Gone with its note.
    db.delete(5).unwrap();
    assert!(db.named_people().unwrap().is_empty());
}

/// All of a row lights up under the mouse, so all of it opens somebody. Only the two buttons do what they say.
#[test]
fn every_place_of_a_row_opens_somebody() {
    let mut p = weddings();
    p.rt.state.sync.me = None;
    p.rt.update(|s, tx| s.open_app(Id::People, tx));
    drawn(&mut p);
    let rect = |p: &Page, k: &str| p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k)).unwrap().rect;
    let (call, mail) = (rect(&p, "call3ca"), rect(&p, "write3ca"));
    assert!(mail[0] > call[0] + call[2], "there is something between them: {call:?} {mail:?}");
    for at in [(f32::midpoint(call[0] + call[2], mail[0]), call[1] + call[3] / 2.0), (call[0] + call[2] / 2.0, call[1] - 5.0)] {
        p.rt.pointer_move(at.0, at.1);
        p.frames(2);
        p.rt.pointer_down(at.0, at.1);
        p.rt.pointer_up(at.0, at.1);
        settle(&mut p);
        p.wait(0.3);
        assert_eq!(p.rt.state.open.as_ref().map(|h| h.id), Some(0x3ca), "at {at:?}");
        p.click("peek-close");
        p.wait(0.3);
        assert!(p.rt.state.peek.is_none());
    }
}
