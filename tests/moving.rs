//! Notes from other apps, and notes out again.

mod common;

use std::fs;
use std::path::{Path, PathBuf};

use common::{Page, text};
use rune::{Mark, MarkRange};
use sandstone::app::App;
use sandstone::doc::{Data, Kind, highlight};
use sandstone::library::Scope;
use sandstone::store::{Folder, Head, Sqlite, Store};
use sandstone::when::{self, Date};
use sandstone::{links, sample, tables};

struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Place {
        let p = std::env::temp_dir().join(format!("sandstone-moving-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        Place(p)
    }

    fn put(&self, name: &str, what: impl AsRef<[u8]>) -> PathBuf {
        let p = self.0.join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, what).unwrap();
        p
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn empty() -> Page {
    with(Sqlite::in_memory().unwrap())
}

fn with(store: Sqlite) -> Page {
    let mut app = App::new(Box::new(store));
    app.offset = 0;
    let mut p = Page::new(app);
    p.frames(2);
    p
}

const EVERNOTE: usize = 0;
const NOTION: usize = 1;
const OBSIDIAN: usize = 2;
/// Apple Notes is before it on a Mac.
const MARKDOWN: usize = if cfg!(target_os = "macos") { 4 } else { 3 };

/// Presses the row, answers the window that asks for files, and waits.
fn bring(p: &mut Page, row: usize, from: &[&Path]) {
    begin(p, row, from);
    finish(p);
}

/// Notes and folders in the file.
fn on_disk(p: &Page, db: &Path) -> (usize, usize) {
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    let mut s = Sqlite::open(db).unwrap();
    (s.list().unwrap().len(), s.folders().unwrap().len())
}

fn begin(p: &mut Page, row: usize, from: &[&Path]) {
    // Whoever runs this may have vaults of their own.
    p.rt.state.agents.home = None;
    if p.rt.find("first-bring").is_some() {
        p.click("first-bring");
    } else {
        ask(p, "Import notes");
    }
    p.frames(4);
    p.click(&format!("bring-{row}"));
    if row == EVERNOTE || row == NOTION {
        p.frames(3);
        p.click("bring-choose");
    }
    if row == OBSIDIAN {
        p.rt.resolve_file_dialog(Some(from[0].to_owned())).unwrap();
    } else {
        p.rt.resolve_file_dialog_files(Some(from.iter().map(|x| x.to_path_buf()).collect())).unwrap();
    }
}

/// Runs an action by its name, from the search.
fn ask(p: &mut Page, name: &str) {
    p.ctrl('k').typed(name);
    p.wait(0.4);
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
    let e = p.rt.elements().into_iter().rfind(|e| e.text.as_deref() == Some(name)).unwrap_or_else(|| panic!("no action called {name}"));
    let [x, y, w, h] = e.rect;
    p.rt.pointer_down(x + w / 2.0, y + h / 2.0);
    p.rt.pointer_up(x + w / 2.0, y + h / 2.0);
    p.frames(3);
}

fn finish(p: &mut Page) {
    // A disk that is busy with something else can take long.
    let end = std::time::Instant::now() + std::time::Duration::from_secs(90);
    while std::time::Instant::now() < end {
        p.frames(1);
        if p.rt.state.bringing.is_none() && p.rt.state.exporting.is_none() {
            p.frames(4);
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("it never ended");
}

fn head<'a>(p: &'a Page, title: &str) -> &'a Head {
    p.rt.state.notes.iter().find(|h| h.title == title).unwrap_or_else(|| panic!("no note called {title:?} in {:?}", p.rt.state.notes.iter().map(|h| &h.title).collect::<Vec<_>>()))
}

fn open(p: &mut Page, title: &str) {
    let id = head(p, title).id;
    p.rt.state.scope = Scope::All;
    p.rt.state.relist();
    p.rt.state.open_note(id);
    p.rt.invalidate();
    for _ in 0..200 {
        p.frames(1);
        if p.rt.state.doc.blocks()[0].edit.text == title { break }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    p.frames(2);
}

/// The names of the folders a note is in.
fn path(p: &Page, title: &str) -> String {
    let mut at = head(p, title).folder;
    let mut out = Vec::new();
    while let Some(f) = at.and_then(|id| p.rt.state.folders.iter().find(|f| f.id == id)) {
        out.push(f.name.clone());
        at = f.parent;
    }
    out.reverse();
    out.join("/")
}

/// The marks of block `i`, as "bold:words".
fn marks(p: &Page, i: usize) -> Vec<String> {
    let b = &p.rt.state.doc.blocks()[i];
    let d = b.data();
    let mut out: Vec<String> = d.marks.iter().map(|m| {
        let name = match &m.mark {
            Mark::Bold => "bold".to_owned(),
            Mark::Italic => "italic".into(),
            Mark::Underline => "underline".into(),
            Mark::Strike => "strike".into(),
            Mark::Code => "code".into(),
            Mark::Link(u) => u.clone(),
            _ => "highlight".into(),
        };
        format!("{name}:{}", &d.text[m.start..m.end])
    }).collect();
    out.sort();
    out
}

/// Every mark of every letter in block `i`. A mark on a space says nothing.
fn letters(p: &Page, i: usize) -> Vec<(usize, String)> {
    let d = p.rt.state.doc.blocks()[i].data();
    let mut out: Vec<_> = d.marks.iter().flat_map(|m| {
        let name = m.mark.link_url().map_or_else(|| format!("{:?}", m.mark), str::to_owned);
        d.text[m.start..m.end].char_indices().filter(|c| !c.1.is_whitespace()).map(move |c| (m.start + c.0, name.clone())).collect::<Vec<_>>()
    }).collect();
    out.sort();
    out.dedup();
    out
}

fn left(p: &Page) -> Vec<String> {
    p.rt.elements().into_iter().filter_map(|e| e.text).filter(|t| !t.is_empty()).collect()
}

fn png(n: u8) -> Vec<u8> {
    // Two pixels in one row, made by hand so that nothing else is needed.
    let crc = |b: &[u8]| !b.iter().fold(!0u32, |c, x| (0..8).fold(c ^ u32::from(*x), |c, _| if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 }));
    let part = |name: &[u8], data: &[u8]| {
        let body = [name, data].concat();
        [&(data.len() as u32).to_be_bytes()[..], &body, &crc(&body).to_be_bytes()].concat()
    };
    let raw = [0, n, 10, 20, 30, n, 40];
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), x| ((a + u32::from(*x)) % 65521, (b + a + u32::from(*x)) % 65521));
    let z = [&[0x78, 1, 1, 7, 0, 0xf8, 0xff][..], &raw, &(b << 16 | a).to_be_bytes()].concat();
    [b"\x89PNG\r\n\x1a\n".to_vec(), part(b"IHDR", &[0, 0, 0, 2, 0, 0, 0, 1, 8, 2, 0, 0, 0]), part(b"IDAT", &z), part(b"IEND", &[])].concat()
}

/// A zip with nothing pressed together.
fn zipped(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let crc = |b: &[u8]| !b.iter().fold(!0u32, |c, x| (0..8).fold(c ^ u32::from(*x), |c, _| if c & 1 == 1 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 }));
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let mut about = vec![20, 0, 0, 8, 0, 0, 0, 0x50, 0x99, 0x5b];
        about.extend(crc(data).to_le_bytes());
        about.extend((data.len() as u32).to_le_bytes());
        about.extend((data.len() as u32).to_le_bytes());
        about.extend((name.len() as u16).to_le_bytes());
        about.extend([0, 0]);
        list.extend([b"PK\x01\x02\x14\x00".to_vec(), about.clone(), vec![0; 10], (out.len() as u32).to_le_bytes().to_vec(), name.as_bytes().to_vec()].concat());
        out.extend([b"PK\x03\x04".to_vec(), about, name.as_bytes().to_vec(), data.clone()].concat());
    }
    let at = out.len() as u32;
    let n = (files.len() as u16).to_le_bytes();
    out.extend([list.clone(), b"PK\x05\x06\0\0\0\0".to_vec(), n.to_vec(), n.to_vec(), (list.len() as u32).to_le_bytes().to_vec(), at.to_le_bytes().to_vec(), vec![0, 0]].concat());
    out
}

fn b64(b: &[u8]) -> String {
    const A: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out: String = b.chunks(3).map(|c| {
        let n = u32::from(c[0]) << 16 | u32::from(*c.get(1).unwrap_or(&0)) << 8 | u32::from(*c.get(2).unwrap_or(&0));
        (0..4).map(|i| if i > c.len() { '=' } else { A[(n >> (18 - 6 * i) & 63) as usize] as char }).collect::<String>()
    }).collect();
    let mut i = 60;
    while i < out.len() { out.insert(i, '\n'); i += 61 }
    out
}

fn enex(notes: &[String]) -> String {
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE en-export SYSTEM \"http://xml.evernote.com/pub/evernote-export4.dtd\">\n<en-export export-date=\"20261220T100000Z\" application=\"Evernote\">\n{}\n</en-export>", notes.join("\n"))
}

fn ennote(title: &str, body: &str, rest: &str) -> String {
    format!("<note><title>{title}</title><created>20240302T081500Z</created><updated>20250607T101112Z</updated>{rest}<content><![CDATA[<?xml version=\"1.0\"?><!DOCTYPE en-note SYSTEM \"x\"><en-note>{body}</en-note>]]></content>")
}

/// Rune builds without the system's windows for files too, and then refuses each one only when it is asked for.
/// This line stops the build instead.
#[test]
fn the_windows_for_files_are_in_the_app() {
    let _: fn() -> rune::FileDialogs = rune::FileDialogs::native;
}

/// A Mac refuses without a word when the app doesn't say why it wants to read another one.
#[test]
fn a_mac_is_told_why_apple_notes_is_read() {
    let about = include_str!("../packaging/Info.plist");
    let why = about.split("<key>NSAppleEventsUsageDescription</key><string>").nth(1).and_then(|s| s.split('<').next());
    assert!(why.is_some_and(|w| w.contains("Apple Notes")), "{why:?}");
}

#[test]
fn an_evernote_notebook_comes_whole() {
    let at = Place::new("evernote");
    let pic = png(7);
    // The names of files are the MD5 of what is in them.
    let hash = {
        let p = at.put("pic.png", &pic);
        let out = std::process::Command::new("md5sum").arg(p).output().unwrap().stdout;
        // With a \ in front when there is one in the path, as on Windows.
        String::from_utf8(out.strip_prefix(b"\\").unwrap_or(&out)[..32].to_vec()).unwrap()
    };
    let one = ennote("Trip to Kotor &amp; back",
        &format!("<div>We leave <b>early</b>, see <a href=\"evernote:///view/1/s1/aa/aa/\">Packing list</a> and <a href=\"https://example.com/a?b=1&amp;c=2\">the map</a>.</div><div><br/></div>\
        <h1>To do</h1><div><en-todo checked=\"true\"/>Book the boat</div><div><en-todo/>Buy <i>sun cream</i></div>\
        <ul><li><div>First</div><ul><li><div>Inside</div></li></ul></li></ul><en-media type=\"image/png\" hash=\"{hash}\"/>\
        <table><tr><td>Day</td><td>Where</td></tr><tr><td>1</td><td>Kotor</td></tr></table>\
        <en-crypt cipher=\"AES\">abc</en-crypt>"),
        "<tag>Travel</tag><tag>Summer 2026</tag><note-attributes><source-url>https://example.com/kotor</source-url><reminder-time>20260703T090000Z</reminder-time></note-attributes>")
        + &format!("<resource><data encoding=\"base64\">\n{}\n</data><mime>image/png</mime><resource-attributes><file-name>pier.png</file-name></resource-attributes></resource>", b64(&pic))
        + &format!("<resource><data encoding=\"base64\">{}</data><mime>application/pdf</mime><resource-attributes><file-name>Ferry times.pdf</file-name></resource-attributes></resource></note>", b64(b"%PDF-1.4 ferry"));
    let two = ennote("Packing list", "<div>Towels</div>", "") + "</note>";
    let f = at.put("Holidays.enex", enex(&[one, two]));
    let g = at.put("Work.enex", enex(&[ennote("Standup", "<div>Nothing new</div>", "") + "</note>"]));
    let mut p = empty();
    bring(&mut p, EVERNOTE, &[&f, &g]);
    assert_eq!(p.rt.state.notes.len(), 3);
    assert_eq!(path(&p, "Trip to Kotor & back"), "From Evernote/Holidays");
    assert_eq!(path(&p, "Standup"), "From Evernote/Work");
    let h = head(&p, "Trip to Kotor & back").clone();
    assert_eq!(h.tags, ["travel", "summer-2026"]);
    assert_eq!(h.created, when::day(2024, 3, 2).unwrap() * 86400 + 8 * 3600 + 15 * 60);
    assert_eq!(h.edited, when::day(2025, 6, 7).unwrap() * 86400 + 10 * 3600 + 11 * 60 + 12);
    assert_eq!(h.date, Some(Date { day: when::day(2026, 7, 3).unwrap(), minute: Some(540) }));
    assert!(h.picture.is_some());
    assert!(left(&p).iter().any(|t| t.contains("Encrypted words in \u{201c}Trip to Kotor & back\u{201d}")), "{:?}", left(&p));
    p.click("bring-fine");
    open(&mut p, "Trip to Kotor & back");
    assert_eq!(p.body(), ["p|We leave early, see Packing list and the map.", "h2|To do", "done0|Book the boat", "todo0|Buy sun cream", "ul0|First", "ul1|Inside",
        "pic-page|", "th0/2|Day", "th1/2|Where", "td0/2|1", "td1/2|Kotor", "p|[Encrypted in Evernote]", "file|Ferry times", "p|Saved from https://example.com/kotor"]);
    let to = links::address(head(&p, "Packing list").id);
    assert_eq!(marks(&p, 1), ["bold:early".to_owned(), "https://example.com/a?b=1&c=2:the map".into(), format!("{to}:Packing list")]);
    assert_eq!(marks(&p, 4), ["italic:sun cream"]);
}

#[test]
fn evernote_tasks_and_code_and_a_file_cut_short() {
    let at = Place::new("tasks");
    let tasks = "<task><title>Second</title><taskStatus>open</taskStatus><taskGroupNoteLevelID>g-1</taskGroupNoteLevelID><sortWeight>C</sortWeight></task>\
        <task><title>First</title><taskStatus>completed</taskStatus><taskGroupNoteLevelID>g-1</taskGroupNoteLevelID><sortWeight>B</sortWeight></task>";
    let one = ennote("Tasks", "<div>Before</div><div style=\"--en-task-group:true; --en-id:g-1;\"><br/></div><div style=\"--en-codeblock:true\"><div>let a = 1;</div><div>let b = 2;</div></div><div>After</div>", "") + tasks + "</note>";
    let f = at.put("Cut.enex", enex(&[one]).replace("</en-export>", "<note><title>Half</title><content>abc"));
    let mut p = empty();
    bring(&mut p, EVERNOTE, &[&f]);
    assert_eq!(p.rt.state.notes.len(), 1);
    assert!(left(&p).iter().any(|t| t.contains("The end of Cut.enex")));
    p.click("bring-fine");
    open(&mut p, "Tasks");
    assert_eq!(p.body(), ["p|Before", "done0|First", "todo0|Second", "code|let a = 1;\nlet b = 2;", "p|After"]);
}

const N1: &str = "0123456789abcdef0123456789abcdef";
const N2: &str = "1123456789abcdef0123456789abcdef";
const N3: &str = "2123456789abcdef0123456789abcdef";
const N4: &str = "3123456789abcdef0123456789abcdef";
const N5: &str = "4123456789abcdef0123456789abcdef";

#[test]
fn a_notion_export_keeps_its_pages_and_boards() {
    let at = Place::new("notion");
    let files = [
        (format!("Home {N1}.md"), format!("# Home\n\nWelcome. See [Roadmap](Home/Roadmap%20{N2}.md) and [our site](https://www.notion.so/Roadmap-{N2}).\n\n<aside>\n💡 Read this first\n\n</aside>\n\n![pier.png](Home/pier.png)\n").into_bytes()),
        (format!("Home/Roadmap {N2}.md"), b"# Roadmap\n\n- One\n    - Two\n        - [x]  Three\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n".to_vec()),
        ("Home/pier.png".into(), png(3)),
        (format!("Home/Tasks {N3}.csv"), "\u{feff}Name,Status,Tags,Due,Owner\nShip it,In progress,\"app, launch\",\"March 3, 2026\",Mila\nPaint,Done,,,\n".into()),
        (format!("Home/Tasks {N3}_all.csv"), "\u{feff}Name,Status,Tags,Due,Owner\nShip it,In progress,\"app, launch\",\"March 3, 2026\",Mila\nPaint,Done,,,\n".into()),
        (format!("Home/Tasks/Ship it {N4}.md"), b"# Ship it\n\nStatus: In progress\nTags: app, launch\nDue: March 3, 2026\nOwner: Mila\n\nThe words of it.\n".to_vec()),
        (format!("Home/Tasks/Paint {N5}.md"), b"# Paint\n\nStatus: Done\n\n".to_vec()),
        (format!("Prices {N3}.csv"), b"Thing,Price\nBoat,40\n\"Sun, cream\",9\n".to_vec()),
    ];
    let inner: Vec<(&str, Vec<u8>)> = files.iter().map(|(n, d)| (n.as_str(), d.clone())).collect();
    // Notion puts zips in its zip.
    let f = at.put("Export.zip", zipped(&[("Export-Part-1.zip", zipped(&inner))]));
    let mut p = empty();
    bring(&mut p, NOTION, &[&f]);
    assert_eq!(p.rt.state.notes.len(), 5, "{:?}", p.rt.state.notes.iter().map(|h| &h.title).collect::<Vec<_>>());
    assert_eq!(path(&p, "Home"), "From Notion/Home");
    assert_eq!(path(&p, "Roadmap"), "From Notion/Home");
    assert_eq!(path(&p, "Ship it"), "From Notion/Home/Tasks");
    let h = head(&p, "Ship it").clone();
    assert_eq!(h.tags, ["app", "launch"]);
    assert_eq!(h.date, Some(Date { day: when::day(2026, 3, 3).unwrap(), minute: None }));
    let board = p.rt.state.folders.iter().find(|f| f.name == "Tasks").unwrap().columns.clone().unwrap();
    assert_eq!(board.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["In progress", "Done"]);
    assert_eq!(h.status, Some(board[0].id.clone()));
    open(&mut p, "Ship it");
    assert_eq!(p.body(), ["th0/2|Owner", "td1/2|Mila", "p|The words of it."]);
    open(&mut p, "Home");
    assert_eq!(p.body(), ["p|Welcome. See Roadmap and our site.", "quote|💡 Read this first", "pic-page|", "p|"]);
    let to = links::address(head(&p, "Roadmap").id);
    assert_eq!(marks(&p, 1), [format!("{to}:Roadmap"), format!("{to}:our site")]);
    open(&mut p, "Roadmap");
    assert_eq!(p.body(), ["ul0|One", "ul1|Two", "done2|Three", "th0/2|A", "th1/2|B", "td0/2|1", "td1/2|2", "p|"]);
    open(&mut p, "Prices");
    assert_eq!(p.body(), ["th0/2|Thing", "th1/2|Price", "td0/2|Boat", "td1/2|40", "td0/2|Sun, cream", "td1/2|9", "p|"]);
}

/// The whole of a workspace: a folder for each teamspace, and one for what is only one's own.
#[test]
fn teamspaces_of_notion_become_spaces() {
    let at = Place::new("teams");
    let stages = ["Backlog", "Emailed", "Replied", "Paying", "Not reaching out"];
    let csv = format!("Name,Stage,Next step date\n{}Harbour,Replied,\"March 3, 2026\"\n", stages.iter().map(|s| format!(",{s},\n")).collect::<String>());
    let files = |word: &str| -> PathBuf {
        let files = [
            (format!("Export-9/Bakery/Playbook {N1}.md"), format!("# Playbook\n\n{word}\n").into_bytes()),
            (format!("Export-9/Bakery/Playbook/Leads {N2}.csv"), csv.clone().into_bytes()),
            (format!("Export-9/Bakery/Playbook/Leads/Harbour {N3}.md"), format!("# Harbour\n\nStage: Replied\nNext step date: March 3, 2026\n\nSee [the playbook](../../Playbook%20{N1}.md)\n").into_bytes()),
            (format!("Export-9/Studio/Ideas {N4}.md"), b"# Ideas\n\nA boat.\n".to_vec()),
            (format!("Export-9/Private & Shared/Diary {N5}.md"), b"# Diary\n\nMine.\n".to_vec()),
        ];
        let all: Vec<(&str, Vec<u8>)> = files.iter().map(|(n, d)| (n.as_str(), d.clone())).collect();
        at.put("Export.zip", zipped(&all))
    };
    let mut p = empty();
    let studio = p.rt.state.add_space("studio");
    bring(&mut p, NOTION, &[&files("Bread.")]);
    let names = |p: &Page| p.rt.state.spaces.iter().map(|x| x.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&p), ["studio", "Bakery"]);
    let space = |p: &Page, t: &str| p.rt.state.space_name(head(p, t).space).to_owned();
    assert_eq!((space(&p, "Playbook"), path(&p, "Playbook")), ("Bakery".into(), "Playbook".into()));
    assert_eq!((space(&p, "Harbour"), path(&p, "Harbour")), ("Bakery".into(), "Playbook/Leads".into()));
    assert_eq!((head(&p, "Ideas").space, head(&p, "Ideas").folder), (Some(studio), None), "one with the same name is not made twice");
    assert_eq!((space(&p, "Diary"), path(&p, "Diary")), ("Personal".into(), "From Notion/Private & Shared".into()));
    let bakery = p.rt.state.spaces[1].id;
    assert_eq!(p.rt.state.within, sandstone::spaces::Within::Only(Some(bakery)), "the first of them is shown");
    let board = p.rt.state.folders.iter().find(|f| f.name == "Leads").unwrap().columns.clone().unwrap();
    assert_eq!(board.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), stages);
    assert_eq!(head(&p, "Harbour").status, Some(board[2].id.clone()));
    assert_eq!(head(&p, "Harbour").date.map(|d| d.day), when::day(2026, 3, 3));
    p.click("bring-fine");

    // Again: what was there makes room, and nothing is there twice.
    bring(&mut p, NOTION, &[&files("Bread and cake.")]);
    assert_eq!(names(&p), ["studio", "Bakery"]);
    let live = |p: &Page| p.rt.state.notes.iter().filter(|h| h.trashed.is_none()).count();
    assert_eq!(live(&p), 4);
    let count = |p: &Page| p.rt.state.folders.iter().map(|f| f.name.clone()).collect::<Vec<_>>();
    let mut now = count(&p);
    now.sort();
    assert_eq!(now, ["From Notion", "Leads", "Playbook", "Private & Shared"]);
    p.click("bring-fine");
    p.click("undo");
    assert_eq!((names(&p), live(&p)), (vec!["studio".to_owned(), "Bakery".to_owned()], 4), "the first import is there again");
}

/// Nothing is left of the spaces an import made, and a workspace with teamspaces only leaves no empty folder.
#[test]
fn spaces_an_import_made_go_with_undo() {
    let at = Place::new("teams-undo");
    let db = at.0.join("notes.db");
    let mut p = with(Sqlite::open(&db).unwrap());
    let f = at.put("Export.zip", zipped(&[(&format!("Bakery/Playbook {N1}.md"), b"# Playbook\n\nBread.\n".to_vec()), (&format!("Studio/Ideas/Boat {N2}.md"), b"# Boat\n\nA boat.\n".to_vec()), (&format!("Studio/Ideas {N3}.md"), b"# Ideas\n\nMany.\n".to_vec())]));
    bring(&mut p, NOTION, &[&f]);
    assert_eq!(p.rt.state.spaces.len(), 2);
    assert_eq!(p.rt.state.folders.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["Ideas"]);
    assert_eq!(on_disk(&p, &db), (3, 1));
    p.click("bring-fine");
    p.click("undo");
    assert_eq!((p.rt.state.spaces.len(), p.rt.state.notes.len(), p.rt.state.folders.len()), (0, 0, 0));
    assert_eq!(on_disk(&p, &db), (0, 0));
    assert!(Sqlite::open(&db).unwrap().spaces().unwrap().is_empty());
}

/// Pages of a database that name pages of another one.
#[test]
fn relations_of_notion_are_links() {
    let at = Place::new("relations");
    let head = "Name,Project,Owner,Total\n";
    let row = format!("Paint,\"Harbour (old) (Projects/Harbour%20(old)%20{N1}.md), Pier (Projects/Pier%20{N2}.md), Far (https://www.notion.so/Far-{N5}?pvs=21)\",Mila (she),40\n");
    let files = [
        (format!("Tasks {N3}.csv"), format!("{head}{row}").into_bytes()),
        (format!("Tasks/Paint {N4}.md"), format!("# Paint\n\nProject: Harbour (old) (../Projects/Harbour%20(old)%20{N1}.md), Pier (../Projects/Pier%20{N2}.md), Far (https://www.notion.so/Far-{N5}?pvs=21)\nOwner: Mila (she)\nTotal: 40\n").into_bytes()),
        (format!("Projects/Harbour (old) {N1}.md"), b"# Harbour (old)\n\nBoats.\n".to_vec()),
        (format!("Projects/Pier {N2}.md"), b"# Pier\n\nWood.\n".to_vec()),
    ];
    let all: Vec<(&str, Vec<u8>)> = files.iter().map(|(n, d)| (n.as_str(), d.clone())).collect();
    let mut p = empty();
    bring(&mut p, NOTION, &[&at.put("Export.zip", zipped(&all))]);
    open(&mut p, "Paint");
    assert_eq!(p.body(), ["th0/2|Project", "td1/2|Harbour (old), Pier, Far", "th0/2|Owner", "td1/2|Mila (she)", "th0/2|Total", "td1/2|40", "p|"]);
    let to = |t: &str| links::address(p.rt.state.notes.iter().find(|h| h.title == t).unwrap().id);
    let has = marks(&p, 2);
    for want in [format!("{}:Harbour (old)", to("Harbour (old)")), format!("{}:Pier", to("Pier"))] {
        assert!(has.contains(&want), "{want} in {has:?}");
    }
    assert!(has.iter().any(|m| m.starts_with("https://www.notion.so/Far-") && m.ends_with(":Far")), "{has:?}");
}

/// A film that is too large for the server is kept, and one that is too large for a note is named.
#[test]
fn large_files_come_too() {
    let at = Place::new("large");
    let v = at.0.join("vault");
    std::fs::create_dir_all(&v).unwrap();
    std::fs::write(v.join("Trip.md"), "![[film.mov]]\n\n![[whole.mov]]\n").unwrap();
    // Only their length is on the disk.
    for (name, size) in [("film.mov", 105 << 20), ("whole.mov", 901_000_000)] {
        std::fs::File::create(v.join(name)).unwrap().set_len(size).unwrap();
    }
    let mut p = empty();
    bring(&mut p, OBSIDIAN, &[&v]);
    assert!(left(&p).iter().any(|t| t == "whole.mov, a file over 900 MB"), "{:?}", left(&p));
    open(&mut p, "Trip");
    let film = p.rt.state.doc.blocks().iter().find_map(|b| if let sandstone::doc::Kind::File(a) = b.kind { Some(a) } else { None }).unwrap();
    assert_eq!((film.size, film.stays()), (105 << 20, true));
    assert_eq!(p.rt.state.saver.hand().file(film.file).unwrap().len(), 105 << 20);
}

#[test]
fn an_obsidian_vault_keeps_links_tags_and_pictures() {
    let at = Place::new("obsidian");
    at.put("Vault/.obsidian/app.json", "{}");
    at.put("Vault/Garden.md", "---\ntags: [plants, \"spring\"]\ncreated: 2024-03-02\naliases:\n  - Yard\nmood: calm\n---\nPlant #garden/roses near [[Shed|the shed]], see [[Shed#Tools]] and [[Nowhere]].\n\n![[rose.png|300]]\n\n> [!tip] Water\n> Every day\n> and at night\n\n%% hidden %%\nCode `#not-a-tag` and #42.\n\n![[plan.pdf]]\n");
    at.put("Vault/Places/Shed.md", "# Shed\n\n## Tools\n\n1. Rake\n2. Spade\n   with a long handle\n\nBack to [[Garden]].\n");
    at.put("Vault/Attachments/rose.png", png(1));
    at.put("Vault/Attachments/plan.pdf", b"%PDF-1.4");
    at.put("Vault/Attachments/unused.pdf", b"%PDF-1.4 x");
    let vault = at.0.join("Vault");
    let mut p = empty();
    at.put("Vault/Invoices/2025/March 1.pdf", b"%PDF-1.4 m");
    at.put("Vault/Invoices/2025/March 2.pdf", b"%PDF-1.4 mm");
    at.put("Vault/Invoices/2026/.DS_Store", b"x");
    bring(&mut p, OBSIDIAN, &[&vault]);
    assert_eq!(p.rt.state.notes.len(), 5);
    let h = head(&p, "Garden").clone();
    assert_eq!(h.tags, ["plants", "spring", "garden/roses"]);
    assert_eq!(h.created, when::day(2024, 3, 2).unwrap() * 86400);
    assert_eq!(path(&p, "Shed"), "From Obsidian/Places");
    open(&mut p, "Garden");
    let body = p.body();
    assert_eq!(body[..3], ["th0/2|Mood", "td1/2|calm", "p|Plant #garden/roses near the shed, see Shed, Tools and Nowhere."]);
    assert_eq!(body[3..], ["pic-page|", "quote|Water", "quote|Every day\nand at night", "p|Code #not-a-tag and #42.", "file|plan", "p|"]);
    let to = links::address(head(&p, "Shed").id);
    assert_eq!(marks(&p, 3), [format!("{to}:Shed, Tools"), format!("{to}:the shed")]);
    open(&mut p, "Shed");
    assert_eq!(p.body(), ["h2|Tools", "ol0|Rake", "ol0|Spade\nwith a long handle", "p|Back to Garden."]);
    // What no note shows is where it was, as a note with the file in it.
    open(&mut p, "unused");
    assert_eq!(p.body(), ["file|unused", "p|"]);
    assert_eq!(path(&p, "unused"), "From Obsidian/Attachments");
    for name in ["March 1", "March 2"] { assert_eq!(path(&p, name), "From Obsidian/Invoices/2025"); }
    let empty = p.rt.state.folders.iter().find(|f| f.name == "2026").expect("a folder with nothing in it comes too");
    assert_eq!(p.rt.state.path(empty.id).len(), 3);
    // Nothing in the vault is touched.
    assert_eq!(fs::read(vault.join("Invoices/2025/March 1.pdf")).unwrap(), b"%PDF-1.4 m");
}

#[test]
fn markdown_files_are_read_as_people_write_them() {
    let at = Place::new("markdown");
    at.put("pics/a.png", png(1));
    let f = at.put("Notes.md", "Some title\n==========\n\nA line that was broken by hand at a width of about seventy letters,\nand goes on here, with **bold**, _italic_, ***both***, ~~gone~~ and ==marked==.\n\n\
        * one\n* two\n\n  more of two\n    * inside\n- [ ] open\n- [X] shut\n\n```rust\nfn a() {}\n\n# not a heading\n```\n\n\
        <table><tr><th>H</th><th>I</th></tr><tr><td>1</td><td>2</td></tr></table>\n\n\
        ![A pier](pics/a.png)\n\nsnake_case_word and 2 * 3 * 4 and <notatag> & \\*stars\\* https://example.com/x_y_z.\n\n---\n\n[bad](javascript:alert(1)) [file](file:///etc/passwd) [mail](mailto:a@b.c)\n\n1) first\n2) second\n");
    let mut p = empty();
    bring(&mut p, MARKDOWN, &[&f]);
    assert_eq!(p.rt.state.notes.len(), 1);
    open(&mut p, "Notes");
    assert_eq!(p.body(), ["h2|Some title", "p|A line that was broken by hand at a width of about seventy letters, and goes on here, with bold, italic, both, gone and marked.",
        "ul0|one", "ul0|two\nmore of two", "ul1|inside", "todo0|open", "done0|shut", "code|fn a() {}\n\n# not a heading", "th0/2|H", "th1/2|I", "td0/2|1", "td1/2|2",
        "pic-page|A pier", "p|snake_case_word and 2 * 3 * 4 and <notatag> & *stars* https://example.com/x_y_z.", "rule|", "p|bad file mail", "ol0|first", "ol0|second"]);
    assert_eq!(marks(&p, 2), ["bold:bold", "bold:both", "highlight:marked", "italic:both", "italic:italic", "strike:gone"]);
    assert_eq!(marks(&p, 14), ["https://example.com/x_y_z:https://example.com/x_y_z"]);
    // Nothing that could run, or show what is on this computer.
    assert_eq!(marks(&p, 16), ["mailto:a@b.c:mail"]);
}

#[test]
fn an_import_can_be_undone_and_done_twice() {
    let at = Place::new("undo");
    at.put("a/One.md", "first");
    at.put("b/Two.md", "second");
    let disk = Place::new("undo-db");
    let db = disk.0.join("notes.db");
    let mut store = Sqlite::open(&db).unwrap();
    sample::fill(&mut store, vec![vec![Data::new(Kind::Title, "Title"), text("mine")]]);
    let mut p = with(store);
    bring(&mut p, MARKDOWN, &[&at.0]);
    assert_eq!(p.rt.state.notes.len(), 3);
    // They waited for it, so they see what came: the folder of the import, with the folders in it. Their own note isn't beside that.
    let open = |p: &mut Page| { assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60))); p.frames(3); p.rt.state.open.as_ref().map(|h| h.title.clone()) };
    assert_ne!(open(&mut p).as_deref(), Some("Title"));
    assert!(p.rt.state.rows.iter().any(|r| matches!(r, sandstone::library::Row::Folder(_, n) if *n > 0)), "{:?}", p.rt.state.rows);
    let (first, tree) = (live(&p), places(&p));
    bring(&mut p, MARKDOWN, &[&at.0]);
    assert!(left(&p).iter().any(|t| t == "The 2 notes from last time are in Trash"), "{:?}", left(&p));
    p.click("bring-fine");
    // The same tree, with new notes in it, and nothing twice.
    assert_eq!(places(&p), tree);
    assert_ne!(live(&p), first);
    assert_eq!(p.rt.state.folders.len(), 3);
    p.click("undo");
    p.frames(3);
    assert_eq!((live(&p), places(&p)), (first, tree));
    assert_eq!(on_disk(&p, &db), (3, 3));
    let shown = open(&mut p);
    assert!(p.rt.state.notes.iter().any(|h| h.trashed.is_none() && shown.as_ref().is_none_or(|t| h.title == *t)), "a note that is there is on the page, and not {shown:?}");
    p.click("search");
}

/// The notes outside the Trash.
fn live(p: &Page) -> Vec<u64> {
    let mut all: Vec<u64> = p.rt.state.notes.iter().filter(|h| h.trashed.is_none()).map(|h| h.id).collect();
    all.sort_unstable();
    all
}

/// Each of them with its folders before it, and each folder.
fn places(p: &Page) -> Vec<String> {
    let s = &p.rt.state;
    let names = |f: u64| s.path(f).into_iter().map(|f| s.folder_name(Some(f)).to_owned()).collect::<Vec<_>>().join("/");
    let mut all: Vec<String> = s.notes.iter().filter(|h| h.trashed.is_none()).map(|h| format!("{}/{}", h.folder.map(names).unwrap_or_default(), h.title))
        .chain(s.folders.iter().map(|f| names(f.id) + "/")).collect();
    all.sort_unstable();
    all
}

/// A vault with folders in folders, some with only files in them.
fn office(name: &str) -> Place {
    let at = Place::new(name);
    at.put("Vault/.obsidian/app.json", "{}");
    for f in ["Hello.md", "Quarry/Bank.md", "Quarry/tax/Return.md", "Home/Plants.md", "Home/Garden/Roses.md"] { at.put(&format!("Vault/{f}"), format!("Words of {f}")); }
    at.put("Vault/Quarry/invoices/March.pdf", b"%PDF-1.4 m");
    at
}

const OFFICE: [&str; 12] = ["From Obsidian/", "From Obsidian/Hello", "From Obsidian/Home/", "From Obsidian/Home/Garden/", "From Obsidian/Home/Garden/Roses", "From Obsidian/Home/Plants",
    "From Obsidian/Quarry/", "From Obsidian/Quarry/Bank", "From Obsidian/Quarry/invoices/", "From Obsidian/Quarry/invoices/March", "From Obsidian/Quarry/tax/", "From Obsidian/Quarry/tax/Return"];

fn folder(p: &Page, name: &str) -> u64 {
    p.rt.state.folders.iter().find(|f| f.name == name).unwrap_or_else(|| panic!("no folder {name}")).id
}

#[test]
fn an_import_again_cleans_up_folders_that_were_scattered() {
    for remembers in [true, false] {
        let at = office(if remembers { "scattered" } else { "scattered-old" });
        let mut p = empty();
        bring(&mut p, OBSIDIAN, &[&at.0.join("Vault")]);
        assert_eq!(places(&p), OFFICE);
        p.click("bring-fine");
        // An import from before this was written down.
        if !remembers { p.rt.state.brought = Default::default() }
        // The folder of the import is removed without what is in it, and then another.
        for name in ["From Obsidian", "Quarry"] {
            let id = folder(&p, name);
            p.rt.update(move |s, tx| s.remove_folder(id, tx));
        }
        assert_eq!(p.rt.state.folders.iter().filter(|f| f.parent.is_none()).count(), 3);
        // A folder of their own that has nothing to do with it.
        p.rt.update(|s, _| { s.add_folder("Mine", None); });
        let scattered = places(&p);
        p.frames(2);
        bring(&mut p, OBSIDIAN, &[&at.0.join("Vault")]);
        let mut want: Vec<String> = OFFICE.iter().map(|x| x.to_string()).collect();
        want.push("Mine/".into());
        assert_eq!(places(&p), want, "remembers {remembers}");
        p.click("bring-fine");
        p.click("undo");
        assert_eq!(places(&p), scattered, "remembers {remembers}");
    }
}

#[test]
fn an_import_again_keeps_what_was_changed_here() {
    let at = office("changed");
    let vault = at.0.join("Vault");
    let mut p = empty();
    bring(&mut p, OBSIDIAN, &[&vault]);
    p.click("bring-fine");
    // Words are written in one, one is pinned, one is put in a folder of their own, and a folder gets a colour.
    open(&mut p, "Bank");
    let b = p.rt.state.doc.blocks()[1].id;
    p.rt.state.doc.caret(b, 0);
    p.rt.invalidate();
    p.frames(2);
    p.typed("Mine now. ");
    p.wait(1.5);
    let (plants, roses, garden) = (head(&p, "Plants").id, head(&p, "Roses").id, folder(&p, "Garden"));
    p.rt.update(move |s, tx| {
        // The words were written a second later, also when this computer is very fast.
        s.notes.iter_mut().find(|h| h.title == "Bank").unwrap().edited += 5;
        s.pin(plants);
        let work = s.add_folder("Work", None);
        s.move_note(roses, Some(work), tx);
        s.change_folder(garden, |f| f.color = Some("#3f8f4f".into()));
    });
    // One changed in the other app, and one is new there.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    at.put("Vault/Hello.md", "Other words");
    at.put("Vault/Home/Later.md", "New");
    bring(&mut p, OBSIDIAN, &[&vault]);
    assert!(left(&p).iter().any(|t| t == "1 note you changed here was kept too"), "{:?}", left(&p));
    assert!(left(&p).iter().any(|t| t == "The 5 notes from last time are in Trash"), "{:?}", left(&p));
    p.click("bring-fine");
    let all = places(&p);
    assert_eq!(all.iter().filter(|x| *x == "From Obsidian/Quarry/Bank").count(), 2, "{all:?}");
    assert_eq!(all.iter().filter(|x| x.ends_with("/Hello")).count(), 1, "{all:?}");
    assert!(all.contains(&"From Obsidian/Home/Later".into()) && all.contains(&"Work/Roses".into()), "{all:?}");
    assert!(!all.iter().any(|x| x.starts_with("From Obsidian 2")), "{all:?}");
    assert!(p.rt.state.notes.iter().any(|h| h.title == "Plants" && h.trashed.is_none() && h.pinned));
    assert_eq!(p.rt.state.folder(folder(&p, "Garden")).unwrap().color.as_deref(), Some("#3f8f4f"));
}

#[test]
fn another_vault_leaves_the_first_alone() {
    let one = office("one-vault");
    let two = Place::new("two-vault");
    two.put("Vault/.obsidian/app.json", "{}");
    for i in 0..5 { two.put(&format!("Vault/Club/{i}.md"), format!("{i}")); }
    std::thread::sleep(std::time::Duration::from_millis(1100));
    // Every vault begins with one called the same.
    two.put("Vault/Hello.md", "Another hello");
    let mut p = empty();
    bring(&mut p, OBSIDIAN, &[&one.0.join("Vault")]);
    p.click("bring-fine");
    bring(&mut p, OBSIDIAN, &[&two.0.join("Vault")]);
    let all = places(&p);
    for x in OFFICE { assert!(all.contains(&x.to_owned()), "{x} is gone: {all:?}"); }
    assert!(all.contains(&"From Obsidian 2/Hello".into()) && all.contains(&"From Obsidian 2/Club/3".into()), "{all:?}");
    assert!(p.rt.state.notes.iter().all(|h| h.trashed.is_none()));
}

#[test]
fn an_import_shows_how_far_it_is() {
    let at = Place::new("far");
    for i in 0..2500 { at.put(&format!("n/{i}.md"), format!("# Note {i}\n\nWords of {i}\n")); }
    let disk = Place::new("far-db");
    let mut store = Sqlite::open(&disk.0.join("notes.db")).unwrap();
    sample::fill(&mut store, vec![vec![Data::new(Kind::Title, "Title"), text("mine")]]);
    let mut p = with(store);
    begin(&mut p, MARKDOWN, &[&at.0]);
    p.frames(2);
    assert!(p.rt.find("bar").is_some());
    assert!(p.rt.find("bringing").is_none(), "one is enough");
    // Closed, it goes on in the sidebar, and a press opens it again.
    p.click("bring-hide");
    p.frames(3);
    assert!(p.rt.find("bringing").is_some());
    let mut seen = Vec::new();
    while p.rt.state.bringing.is_some() {
        p.frames(1);
        if let Some(e) = p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some("bringing")).and_then(|e| e.label) { if seen.last() != Some(&e) { seen.push(e) } }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    // How often it is seen is up to how busy the computer is. It has to go on, and never back.
    let far: Vec<u32> = seen.iter().filter_map(|x| x.split_once(" of 2,500 notes")?.0.rsplit(' ').next()?.replace(',', "").parse().ok()).collect();
    assert!(far.len() > 1 && far.is_sorted(), "{seen:?}");
    p.frames(3);
    assert!(p.rt.find("bringing").is_none());
    assert!(p.rt.state.toast.as_ref().unwrap().words.starts_with("2,500 notes are in"));
    // They went on with something else meanwhile, and stay there.
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
    assert_eq!((p.rt.state.open.as_ref().unwrap().title.as_str(), p.rt.state.scope), ("Title", sandstone::library::Scope::All));
}

#[test]
fn stopping_an_import_leaves_nothing() {
    let at = Place::new("stop");
    for i in 0..3000 { at.put(&format!("n/{i}.md"), format!("# Note {i}\n\nWords of {i}\n")); }
    let disk = Place::new("stop-db");
    let db = disk.0.join("notes.db");
    let mut p = with(Sqlite::open(&db).unwrap());
    begin(&mut p, MARKDOWN, &[&at.0]);
    p.frames(3);
    assert!(p.rt.find("bring-stop").is_some());
    p.click("bring-stop");
    finish(&mut p);
    assert!(p.rt.state.notes.is_empty());
    assert!(p.rt.state.folders.is_empty());
    assert!(p.rt.find("first-new").is_some(), "the first page is back");
    assert_eq!(on_disk(&p, &db), (0, 0));
}

#[test]
fn a_wrong_file_says_what_to_do() {
    let at = Place::new("wrong");
    let f = at.put("x.enex", "nothing here");
    let mut p = empty();
    bring(&mut p, EVERNOTE, &[&f]);
    assert!(left(&p).iter().any(|t| t.contains("There are no notes in that file")));
    assert!(p.rt.state.folders.is_empty());
    p.click("bring-back");
    let z = at.put("broken.zip", b"PK\x03\x04 and then nothing");
    p.frames(3);
    p.click("bring-1");
    p.frames(3);
    p.click("bring-choose");
    p.rt.resolve_file_dialog_files(Some(vec![z])).unwrap();
    finish(&mut p);
    assert!(left(&p).iter().any(|t| t.contains("broken.zip could not be read")), "{:?}", left(&p));
}

#[test]
fn the_steps_in_the_other_app_come_first() {
    let mut p = empty();
    p.click("first-bring");
    p.frames(3);
    for (row, want) in [("bring-1", "Include private pages"), ("bring-0", "Export Notebook")] {
        p.click(row);
        p.frames(3);
        assert!(left(&p).iter().any(|t| t.contains(want)), "{:?}", left(&p));
        p.click("bring-back");
        p.frames(3);
    }
    // With the keys: the button is where Enter goes, and Cancel in the window for files leaves the steps there.
    p.key(rune::Key::Tab);
    p.key(rune::Key::Enter);
    p.frames(3);
    p.key(rune::Key::Enter);
    p.rt.resolve_file_dialog_files(None).unwrap();
    p.frames(3);
    assert!(p.rt.find("bring-choose").is_some());
}

#[test]
fn an_empty_app_says_hello() {
    let mut p = empty();
    assert!(left(&p).iter().any(|t| t == "Welcome to Sandstone"));
    p.click("first-new");
    assert!(p.rt.find("first-new").is_none());
    p.typed("My first note");
    p.wait(0.5);
    assert_eq!(p.rt.state.notes[0].title, "My first note");
    // The keys work there too.
    let mut p = empty();
    p.ctrl('n');
    assert!(p.rt.find("first-new").is_none());
}

/// Notes, their folders and spaces with everything a note can hold.
fn full() -> (Page, Vec<Data>) {
    let mark = |t: &str, m: Vec<(&str, Mark)>| {
        let marks = m.into_iter().map(|(w, k)| { let i = t.find(w).unwrap(); MarkRange::new(i..i + w.len(), k) }).collect();
        text(t).marked(marks)
    };
    let facts = tables::facts(vec![vec![text("Owner"), text("Mila")], vec![text("Total"), text("40")]]);
    let table = tables::table(vec![vec![text("A | B"), text("C")], vec![text("one\ntwo"), mark("bold", vec![("bold", Mark::Bold)])]]);
    let todo = |t: &str, p: &str| Data::new(Kind::Todo { level: 0, done: false, plan: sandstone::plan::Plan::read(p) }, t);
    let mut blocks = vec![
        Data::new(Kind::Title, "All / of: it?"),
        mark("Bold, italic, both, struck, code, high and under", vec![("Bold", Mark::Bold), ("italic", Mark::Italic), ("both", Mark::Bold), ("both", Mark::Italic), ("struck", Mark::Strike),
            ("code", Mark::Code), ("high", highlight()), ("under", Mark::Underline)]),
        mark("inside words: unbelievable", vec![("believ", Mark::Bold), ("liev", Mark::Italic)]),
        mark("crossing marks here", vec![("crossing marks", Mark::Bold), ("marks here", Mark::Italic)]),
        text("Signs * _ ` [x] # <b> & &amp; ~~ == \\ $$ 5 * 4 snake_case"),
        text("# not a heading"), text("1. not a list"), text("- nor this"), text("> or this"), text("---"),
        text("two\nlines"),
        text("a gap\n\nin it"),
        Data::new(Kind::Heading, "Heading"), Data::new(Kind::Subheading, "Under it"),
        Data::new(Kind::Bullet(0), "one"), Data::new(Kind::Bullet(1), "two\nmore"), Data::new(Kind::Bullet(2), "three"), Data::new(Kind::Bullet(0), "four"),
        text("between"),
        Data::new(Kind::Number(0), "one"), Data::new(Kind::Number(1), "in"), Data::new(Kind::Number(0), "two"),
        Data::new(Kind::Todo { level: 0, done: false, plan: sandstone::plan::Plan::NONE }, "open"), Data::new(Kind::Todo { level: 1, done: true, plan: sandstone::plan::Plan::NONE }, "shut"),
        todo("weekly", "d=20819 t=600 r=w1.16"), todo("once", "d=20819"), todo("after", "d=20819 r=a6.m"), todo("last day", "d=20849 r=m1.31"),
        Data::new(Kind::Quote, "said"), Data::new(Kind::Quote, "and said\nagain"),
        Data::new(Kind::Code, "a ``` b\n\n  c"), Data::new(Kind::Rule, ""),
        mark("see the other note and a site", vec![("the other note", Mark::Link(links::address(2))), ("site", Mark::Link("https://example.com/a_(b)?c=d e".into()))]),
    ];
    blocks.extend(table);
    blocks.push(text("between"));
    blocks.extend(facts);
    blocks.push(text("the end"));
    let mut store = Sqlite::in_memory().unwrap();
    sample::fill(&mut store, vec![blocks.clone(), vec![Data::new(Kind::Title, "Other"), text("words")]]);
    let mut p = Page::new(App::new(Box::new(store)));
    p.rt.state.offset = 0;
    p.frames(2);
    (p, blocks)
}

fn export(p: &mut Page, to: &Path) -> PathBuf {
    ask(p, "Export all notes");
    p.frames(3);
    p.rt.resolve_file_dialog(Some(to.to_owned())).unwrap();
    finish(p);
    let mut all: Vec<PathBuf> = fs::read_dir(to).unwrap().map(|e| e.unwrap().path()).collect();
    all.sort_by_key(|p| (p.as_os_str().len(), p.clone()));
    all.pop().expect("a folder with the notes")
}

#[test]
fn everything_goes_out_and_comes_back_the_same() {
    let at = Place::new("round");
    let (mut p, blocks) = full();
    let ids: Vec<u64> = p.rt.state.notes.iter().map(|h| h.id).collect();
    let (one, other) = (head(&p, "All / of: it?").id, head(&p, "Other").id);
    assert_eq!(ids.len(), 2);
    let (f, g) = (Folder { id: 71, name: "Trips: 2026".into(), space: None, parent: None, pos: 1.0, color: None, columns: None, section: false, project: None, due: None, templates: false },
        Folder { id: 72, name: "Deep".into(), space: None, parent: Some(71), pos: 1.0, color: None, columns: None, section: false, project: None, due: None, templates: false });
    p.rt.state.folders.extend([f, g]);
    p.rt.state.place(one, |h| {
        h.folder = Some(72);
        h.tags = vec!["travel".into(), "true".into()];
        h.date = Some(Date { day: 20_000, minute: Some(605) });
        h.status = Some("review".into());
        h.pinned = true;
        (h.created, h.edited) = (1_700_000_000, 1_700_000_123);
    });
    let card = Some(Box::new(sandstone::who::Card::new("Florist, mornings", "+381 60 1", "rosa@bloom.example")));
    p.rt.state.place(other, |h| h.card = card.clone());
    open(&mut p, "All / of: it?");
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    let to = export(&mut p, &at.0);
    assert!(to.file_name().unwrap().to_string_lossy().starts_with("Sandstone export 20"));
    let file = to.join("Trips 2026/Deep/All of it.md");
    let words = fs::read_to_string(&file).unwrap();
    assert!(words.starts_with("---\ncreated: 2023-11-14T22:13:20Z\nedited: 2023-11-14T22:15:23Z\ntags:\n  - travel\n  - \"true\"\ndate: 2024-10-04 10:05\nstatus: Review\npinned: true\n---\n\n# All / of: it?\n"), "{words}");
    assert!(words.contains("(../../Other.md)"), "{words}");
    assert!(words.contains("- [ ] weekly \u{23f0} 10:00 \u{1f501} every Friday \u{1f4c5} 2027-01-01\n"), "as Obsidian reads it: {words}");
    let words_of = fs::read_to_string(to.join("Other.md")).unwrap();
    assert!(words_of.contains("person: true\ndoes: \"Florist, mornings\"\nphone: \"+381 60 1\"\nemail: \"rosa@bloom.example\"\n"), "{words_of}");
    let mut q = empty();
    bring(&mut q, MARKDOWN, &[&to]);
    assert_eq!(path(&q, "All / of: it?"), "Imported notes/Trips 2026/Deep");
    let (was, is) = (p.rt.state.note(one).unwrap().clone(), head(&q, "All / of: it?").clone());
    assert_eq!((&is.tags, is.date, &is.status, is.pinned, is.created, is.edited), (&was.tags, was.date, &was.status, true, was.created, was.edited));
    assert_eq!((head(&q, "Other").card.clone(), is.card), (card, None), "a person stays one");
    open(&mut q, "All / of: it?");
    let body = q.body();
    let first: Vec<String> = p.body();
    assert_eq!(body, first, "\n{words}");
    let there = [(links::address(other), links::address(head(&q, "Other").id)), ("a_(b)?c=d e".into(), "a_%28b%29?c=d%20e".into())];
    for i in 1..blocks.len() {
        let was: Vec<_> = letters(&p, i).into_iter().map(|(n, m)| (n, there.iter().fold(m, |m, (a, b)| m.replace(a, b)))).collect();
        assert_eq!(letters(&q, i), was, "block {i} {:?}\n{words}", blocks[i].text);
    }
    // A second export doesn't touch the first.
    let again = export(&mut p, &at.0);
    assert_ne!(again, to);
}

/// How an event ends, repeats and reminds is written so that somebody can read it, and is the same once it is brought in again.
#[test]
fn events_go_out_and_come_back_the_same() {
    use sandstone::plan::Every;
    use sandstone::times::{Remind, Times};
    let at = Place::new("events");
    let mut p = empty();
    let day = 20_815;
    let all: Vec<(&str, Date, Times)> = vec![
        ("Team meeting", Date { day, minute: Some(600) }, Times { long: 90, every: Every::read("w2.17"), until: Some(20_900), skip: vec![20_829, 20_833], remind: Remind::Before(30) }),
        ("Lisbon", Date { day, minute: None }, Times { long: 3 * 1440, remind: Remind::Before(1440), ..Default::default() }),
        ("Over midnight", Date { day, minute: Some(1380) }, Times { long: 180, remind: Remind::Never, ..Default::default() }),
        ("Rent", Date { day: 20_849, minute: None }, Times { every: Every::read("m1.31"), ..Default::default() }),
        ("Birthday", Date { day, minute: None }, Times { every: Every::read("y1"), ..Default::default() }),
        ("Lunch", Date { day, minute: Some(780) }, Times::default()),
    ];
    for (title, date, times) in &all {
        let (title, date, times) = ((*title).to_owned(), *date, times.clone());
        p.rt.update(move |s, tx| {
            s.note_at((None, None), |_| {}, tx);
            let id = s.open.as_ref().unwrap().id;
            s.doc = sandstone::doc::Doc::new(vec![Data::new(Kind::Title, title), text("Bring the plans")]);
            s.changed(tx);
            s.save_now();
            s.place(id, move |h| h.date = Some(date));
            s.place(id, move |h| h.times = times);
        });
        p.frames(2);
    }
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    let to = export(&mut p, &at.0);
    let mut q = empty();
    bring(&mut q, MARKDOWN, &[&to]);
    for (title, date, times) in &all {
        let words = fs::read_to_string(to.join(format!("{title}.md"))).unwrap();
        let h = head(&q, title);
        assert_eq!((h.date, &h.times), (Some(*date), times), "{title}\n{words}");
    }
    let words = fs::read_to_string(to.join("Team meeting.md")).unwrap();
    assert!(words.contains("ends: ") && words.contains("repeats: every 2 weeks") && words.contains("until: ") && words.contains("except:") && words.contains("reminder: "), "{words}");
    println!("{words}");
}

#[test]
fn pictures_and_files_go_out_and_come_back() {
    let at = Place::new("files");
    at.put("in/Pier.md", "![At the pier](pier.png)\n\n[plan](Plan%20one.pdf)\n");
    at.put("in/pier.png", png(9));
    at.put("in/Plan one.pdf", b"%PDF-1.4 plan");
    let mut p = empty();
    bring(&mut p, MARKDOWN, &[&at.0.join("in")]);
    fs::create_dir_all(at.0.join("out")).unwrap();
    let to = export(&mut p, &at.0.join("out"));
    let words = fs::read_to_string(to.join("Imported notes/Pier.md")).unwrap();
    assert!(words.contains("![At the pier](../Files/Pier.png)") && words.contains("[Plan one.pdf](../Files/Plan%20one.pdf)"), "{words}");
    assert_eq!(fs::read(to.join("Files/Pier.png")).unwrap(), png(9));
    assert_eq!(fs::read(to.join("Files/Plan one.pdf")).unwrap(), b"%PDF-1.4 plan");
    let mut q = empty();
    bring(&mut q, MARKDOWN, &[&to]);
    open(&mut q, "Pier");
    assert_eq!(q.body(), ["pic-page|At the pier", "file|Plan one", "p|"]);
}

#[test]
fn boards_months_and_drawings_go_out_as_words() {
    use sandstone::apps::Id;
    use sandstone::apps::inset::Inset;
    let at = Place::new("insets");
    let mut p = Page::new(sandstone::sample::work());
    p.rt.update(|s, tx| {
        s.note_at((None, None), |_| {}, tx);
        let of = |app, of| Data::new(Kind::Inset(Inset { app, of }), "");
        s.doc = sandstone::doc::Doc::new(vec![Data::new(Kind::Title, "Plan"), of(Id::Kanban, 3), of(Id::Calendar, 2), of(Id::Canvas, 901)]);
        s.changed(tx);
        s.save_now();
    });
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    let to = export(&mut p, &at.0);
    let words = fs::read_to_string(to.join("Plan.md")).unwrap();
    assert!(words.contains("**Board, Canal Houses**\n\n- To measure\n    - [Measure no. 14]("), "{words}");
    assert!(words.contains("**Calendar, Harbour Tower**\n\n- "), "{words}");
    assert!(words.contains("**Canvas, How bookings work**\n\n```canvas\n"), "{words}");
    assert!(words.contains("API -> PostgreSQL: saves"), "{words}");
    // Every canvas is a file that other apps open, with the notes on it where they are.
    let drawn = fs::read_to_string(to.join("Canvases/Harbour Tower.canvas")).unwrap();
    assert!(drawn.contains("\"Ground floor\"") && drawn.contains("Studio/Harbour Tower/Facade sample.md"), "{drawn}");
}

fn things(p: &Page, name: &str) -> Vec<sandstone::apps::canvas::Thing> {
    let c = p.rt.state.apps.canvas.all.iter().find(|c| c.name == name).unwrap_or_else(|| panic!("no canvas {name}"));
    p.rt.state.saver.hand().things(c.id).unwrap()
}

#[test]
fn canvases_go_out_and_come_back_the_same() {
    use sandstone::apps::canvas::What;
    let at = Place::new("canvases-back");
    let mut p = Page::new(sandstone::sample::work());
    let names = ["Harbour Tower", "How bookings work"];
    let was: Vec<_> = names.iter().map(|n| things(&p, n)).collect();
    let titles = |p: &Page, all: &[sandstone::apps::canvas::Thing]| all.iter().filter_map(|t| if let What::Note { note, .. } = t.what { p.rt.state.note(note).map(|h| h.title.clone()) } else { None }).collect::<Vec<_>>();
    let on = titles(&p, &was[0]);
    assert_eq!(on.len(), 3);
    let to = export(&mut p, &at.0);
    let mut p = empty();
    bring(&mut p, MARKDOWN, &[&to]);
    assert!(!left(&p).iter().any(|l| l == "These could not be imported"), "{:?}", left(&p));
    for (n, was) in names.iter().zip(&was) {
        let now = things(&p, n);
        assert_eq!(now.len(), was.len(), "{n}");
        // The numbers are new and notes are others, everything else is as it was.
        let bare = |all: &[sandstone::apps::canvas::Thing]| {
            let of = |id: u64| all.iter().position(|t| t.id == id);
            let mut out: Vec<String> = all.iter().map(|t| match &t.what {
                What::Note { at, .. } => format!("note {at:?}"),
                What::Arrow { from, to, words, dash, both } => format!("arrow {:?} {:?} {words} {dash} {both}", all[of(*from).unwrap()].at(), all[of(*to).unwrap()].at()),
                w => format!("{w:?}"),
            }).collect();
            out.sort();
            out
        };
        assert_eq!(bare(&now), bare(was), "{n}");
    }
    let now = things(&p, "Harbour Tower");
    assert_eq!(titles(&p, &now), on);
}

#[test]
fn canvases_of_a_vault_come_too() {
    use sandstone::apps::canvas::What;
    let at = Place::new("vault-canvas");
    at.put("Vault/Shed.md", "Tools");
    at.put("Vault/Plans/rose.png", png(1));
    at.put("Vault/Plans/Garden.canvas", r##"{"nodes":[
        {"id":"g","type":"group","x":-40,"y":-60,"width":900,"height":500,"label":"Spring"},
        {"id":"a","type":"text","text":"# Buy\n- **seeds**\n- [soil](https://example.com/soil)\n\nsee [[Shed]]","x":0,"y":0,"width":250,"height":60,"color":"4"},
        {"id":"b","type":"file","file":"Shed.md","x":400,"y":0,"width":400,"height":400},
        {"id":"c","type":"file","file":"Plans/rose.png","x":0,"y":300,"width":200,"height":200}],
        "edges":[{"id":"1","fromNode":"a","toNode":"b","label":"in"},{"id":"2","fromNode":"a","toNode":"g"}]}"##);
    at.put("Vault/Broken.canvas", "{");
    let mut p = empty();
    bring(&mut p, OBSIDIAN, &[&at.0.join("Vault")]);
    for l in ["Broken.canvas, which isn\u{2019}t a canvas", "An arrow on the canvas Garden, because it leads to a whole group", "1 note is in \u{201c}From Obsidian\u{201d}, and 1 canvas in Canvas"] {
        assert!(left(&p).iter().any(|x| x == l), "{l}");
    }
    let all = things(&p, "Garden");
    let shed = head(&p, "Shed").id;
    assert!(all.iter().any(|t| matches!(t.what, What::Note { note, .. } if note == shed)));
    let cards: Vec<&str> = all.iter().filter_map(|t| if let What::Card { words, .. } = &t.what { Some(words.as_str()) } else { None }).collect();
    assert_eq!(cards, ["Buy\n- seeds\n- soil (https://example.com/soil)\nsee Shed"]);
    // A picture is one here too, as large as it was there.
    let pictured = |p: &Page| things(p, "Garden").iter().filter_map(|t| if let What::Picture { at, size, file, name } = &t.what { Some((*at, *size, name.clone(), p.rt.state.saver.hand().file(*file).unwrap())) } else { None }).collect::<Vec<_>>();
    assert_eq!(pictured(&p), [([0.0, 300.0], [200.0, 200.0], "rose.png".to_owned(), png(1).to_vec())]);
    assert!(p.rt.state.has_app(sandstone::apps::Id::Canvas), "there is somewhere to see it");
    // It is in the folder that its file was in, and written into the same one again.
    let c = p.rt.state.apps.canvas.all[0].clone();
    assert_eq!(p.rt.state.folder_name(c.folder), "Plans");
    // It goes away with the rest.
    p.key(rune::Key::Escape);
    p.frames(3);
    p.click("undo");
    p.frames(3);
    assert!(p.rt.state.apps.canvas.all.is_empty() && p.rt.state.notes.is_empty());
    let mut p = empty();
    bring(&mut p, OBSIDIAN, &[&at.0.join("Vault")]);
    p.key(rune::Key::Escape);
    p.frames(3);
    let out = Place::new("vault-canvas-out");
    std::fs::create_dir_all(&out.0).unwrap();
    let to = export(&mut p, &out.0);
    assert!(to.join("From Obsidian/Plans/Garden.canvas").exists(), "{to:?}");
    // With the picture, and it all comes back.
    assert!(to.join("Files/rose.png").exists());
    let mut p = empty();
    bring(&mut p, MARKDOWN, &[&to]);
    assert_eq!(pictured(&p), [([0.0, 300.0], [200.0, 200.0], "rose.png".to_owned(), png(1).to_vec())]);
}

/// Obsidian's own list of vaults is read, and the one that is open is the first.
#[test]
fn a_vault_is_chosen_by_its_name() {
    let at = Place::new("vaults");
    at.put("Documents/Studio/.obsidian/app.json", "{}");
    at.put("Documents/Studio/Lift.md", "Two quotes.");
    at.put("Notes/Diary/Monday.md", "Rain.");
    let list = if cfg!(target_os = "macos") { "Library/Application Support/obsidian/obsidian.json" } else if cfg!(windows) { "AppData/Roaming/obsidian/obsidian.json" } else { ".config/obsidian/obsidian.json" };
    let home = at.0.clone();
    let path = |p: &str| home.join(p).display().to_string().replace('\\', "/");
    let words = format!(r#"{{"vaults":{{"a":{{"path":"{}","ts":30}},"b":{{"path":"{}","ts":10,"open":true}},"c":{{"path":"{}","ts":50}}}},"frame":"hidden"}}"#, path("Notes/Diary"), path("Documents/Studio"), path("Gone"));
    at.put(list, &words);
    let mut p = Page::new(App::new(Box::new(Sqlite::in_memory().unwrap()) as Box<dyn Store>));
    p.rt.state.agents.home = Some(home.clone());
    p.frames(3);
    p.click("first-bring");
    p.frames(4);
    p.click(&format!("bring-{OBSIDIAN}"));
    p.frames(4);
    let says: Vec<String> = p.rt.elements().iter().filter_map(|e| e.text.clone()).collect();
    let at_of = |w: &str| says.iter().position(|x| x == w);
    assert!(at_of("Studio").unwrap() < at_of("Diary").unwrap() && at_of("Gone").is_none(), "{says:?}");
    p.click("vault-0");
    finish(&mut p);
    assert!(p.rt.state.notes.iter().any(|h| h.title == "Lift") && !p.rt.state.notes.iter().any(|h| h.title == "Monday"));
    assert_eq!(std::fs::read_to_string(home.join(list)).unwrap(), words, "the list is only read");
    // One that isn't in the list is chosen as before.
    p.click("bring-fine");
    ask(&mut p, "Import notes");
    p.frames(4);
    p.click(&format!("bring-{OBSIDIAN}"));
    p.frames(4);
    p.click("bring-choose");
    p.rt.resolve_file_dialog(Some(home.join("Notes/Diary"))).unwrap();
    finish(&mut p);
    assert!(p.rt.state.notes.iter().any(|h| h.title == "Monday"));
}
