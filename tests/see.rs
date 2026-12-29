//! Looking into files of every kind.

mod common;

use std::time::Duration;

use common::*;
use rune::Key;
use sandstone::app::App;
use sandstone::sample;
use sandstone::doc::{Data, Doc, Kind};
use sandstone::files;
use sandstone::sample::Print;
use sandstone::see;
use sandstone::see::read::{Not, Piece, Shown, read};

fn file(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/data/files/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn shown(name: &str) -> Shown {
    match read(name.rsplit('.').next().unwrap(), file(name).into()) {
        Ok(x) => x,
        Err(e) => panic!("{name}: {e:?}"),
    }
}

/// One line for each block: a letter for what it is, and its words.
fn words(x: &Shown) -> Vec<String> {
    let Shown::Words(all, pics) = x else { panic!("not words") };
    all.iter().map(|p| match p {
        Piece::Row(r, head) => format!("{}|{}", if *head { "th" } else { "tr" }, r.iter().map(|d| d.text.as_str()).collect::<Vec<_>>().join("|")),
        Piece::Block(d, n) => {
            let k = match d.kind {
                Kind::Heading => "h".into(),
                Kind::Subheading => "s".into(),
                Kind::Bullet(l) => format!("b{l}"),
                Kind::Number(l) => format!("n{l}.{n}"),
                Kind::Picture(p) => format!("i{}x{}{}", p.w, p.h, if pics.contains_key(&p.file) { "" } else { "?" }),
                Kind::Rule => "-".into(),
                _ => "p".into(),
            };
            let marks: String = d.marks.iter().map(|m| format!("<{}:{:?}>", &d.text[m.start..m.end], m.mark)).collect();
            format!("{k}|{}{marks}", d.text)
        }
    }).collect()
}

const LEASE: [&str; 13] = [
    "h|Lease, Harbour Tower",
    "p|The rent is \u{20ac}1,850 a month, and it is not to be paid in cash. See the house rules.",
    "s|What is included", "b0|Water", "b0|Heating", "b1|until April", "n0.1|Sign", "n0.2|Send back",
    "th|Room|Size|Note", "tr|Kitchen|12 m\u{b2}|", "tr|\u{10c}ardak|9 m\u{b2}|North", "p|Signed in \u{201c}Novi Sad\u{201d} \u{1f600}.", "i160x100|",
];
const MARKS: &str = "<1,850:Bold><not:Italic><the house rules:Link(\"https://example.com/rules\")>";

#[test]
fn a_document_of_word_and_of_libreoffice() {
    for f in ["lease.docx", "lease.odt"] {
        let mut want = LEASE.map(str::to_owned);
        want[1] += MARKS;
        assert_eq!(words(&shown(f)), want, "{f}");
    }
}

#[test]
fn a_document_of_old_word() {
    assert_eq!(words(&shown("lease.doc")), LEASE[..12]);
}

#[test]
fn rich_text() {
    let mut want = LEASE[..12].iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
    want[0] = "p|Lease, Harbour Tower<Lease, Harbour Tower:Bold>".into();
    want[1] += "<1,850:Bold><not:Italic><the house rules:Underline>";
    want[2] = "p|What is included<What is included:Bold>".into();
    assert_eq!(words(&shown("lease.rtf"))[..8], want[..8]);
}

#[test]
fn slides_and_books() {
    for f in ["deck.pptx", "deck.odp"] {
        assert_eq!(words(&shown(f)), ["h|Slide 1", "p|Harbour Tower", "p|Three floors of flats", "p|One caf\u{e9} & a shop", "-|", "h|Slide 2", "p|Nothing has a title here"], "{f}");
    }
    assert_eq!(words(&shown("book.epub")), ["h|First", "p|Words of one.", "h|Second", "p|Words of two."], "in the order of the book, not of the archive");
}

#[test]
fn sheets_new_and_old() {
    for f in ["sizes.xlsx", "sizes.xls", "sizes.ods"] {
        let Shown::Sheets(all) = shown(f) else { panic!("{f}") };
        assert_eq!((all.len(), all[0].name.as_str(), all[0].more), (1, "sizes", false));
        let want: [&[&str]; 5] = [&["Flat", "Size", "Rent", "From", "Share"], &["A1", "54.5", "1234567.5", "2026-12-26", "25%"], &["B, 2", "61", "900", "2027-01-15", "10%"], &[], &["Last", "1", "2"]];
        assert_eq!(all[0].rows, want, "{f}");
    }
}

#[test]
fn archives_and_files_of_the_mac() {
    let Shown::Packed(all) = shown("papers.zip") else { panic!() };
    assert_eq!(all, [("Permit/scan.txt".to_owned(), 5), ("read me.txt".to_owned(), 3000)]);
    let Shown::First(_, _, size) = shown("plan.pages") else { panic!() };
    assert_eq!(size, [160.0, 100.0]);
}

#[test]
fn what_it_is_goes_by_what_is_in_it() {
    let is = |end: &str, b: &[u8]| match read(end, b.to_vec().into()) {
        Ok(Shown::Words(..)) => "words",
        Ok(Shown::Sheets(_)) => "sheets",
        Ok(Shown::Lines(l)) => if l.numbers.is_some() { "code" } else { "lines" },
        Ok(Shown::Picture(..)) => "picture",
        Ok(Shown::Paper(_)) => "pages",
        Ok(Shown::Sound(_)) => "sound",
        Ok(Shown::Film(_)) => "film",
        Ok(_) => "else",
        Err(Not::Kind) => "not",
        Err(Not::Runs) => "runs",
        Err(Not::Damaged) => "damaged",
        Err(Not::Locked) => "locked",
        Err(_) => "no",
    };
    assert_eq!([is("md", b"# Hi"), is("HTML", b"<p>Hi"), is("csv", b"a,b"), is("txt", b"hi"), is("", b"hi"), is("go", b"package x")], ["words", "words", "sheets", "lines", "lines", "code"]);
    assert_eq!([is("txt", b"\xff\xfeh\0i\0"), is("jpg", b"\0\x01\x02"), is("exe", b"MZ\0"), is("sh", b"echo hi")], ["lines", "not", "runs", "code"]);
    let photo = sandstone::sample::photo("coffee");
    assert_eq!([is("jpg", &photo), is("dat", &photo)], ["picture", "picture"], "also under another name");
    assert_eq!(is("svg", b"<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'><rect width='5' height='5'/></svg>"), "pages");
    assert_eq!([is("m4a", b"x"), is("MP4", b"x"), is("docx", b"PK\x03\x04 cut"), is("svg", b"no")], ["sound", "film", "damaged", "damaged"]);
}

#[test]
fn a_pdf_is_drawn_where_the_computer_can() {
    match read("pdf", file("lease.pdf").into()) {
        Ok(Shown::Paper(p)) => {
            let (w, h, b) = p.draw(0, 1000).expect("the first page");
            assert_eq!((p.count(), h, b.len()), (1, 1000, (w * h * 4) as usize));
            let dark = b.chunks_exact(4).filter(|p| p[0] < 100).count();
            assert!(dark > 500, "there are words on it: {dark}");
        }
        Err(e) => panic!("{e:?}"),
        Ok(_) => panic!("not pages"),
    }
    assert_eq!(read("pdf", file("locked.pdf").into()).err(), Some(Not::Locked));
    let whole = file("lease.pdf");
    assert_eq!(read("pdf", b"%PDF-1.7 and nothing else".to_vec().into()).err(), Some(Not::Damaged));
    // Cut short or with a piece missing it may still open, and must never stop the app.
    for cut in (0..whole.len()).step_by(whole.len() / 24) {
        let mut hole = whole.clone();
        hole.drain(cut..(cut + 900).min(whole.len()));
        for bytes in [whole[..cut].to_vec(), hole] {
            if let Ok(Shown::Paper(p)) = read("pdf", bytes.into()) { p.draw(0, 200); }
        }
    }
}

// In the window.

fn at(scene: &str) -> App {
    let mut a = sample::app();
    sample::SCENES.iter().find(|s| s.0 == scene).expect("a scene").1(&mut a);
    a
}

fn window() -> Page {
    Page::new(at("light-file"))
}

fn show(p: &mut Page, name: &str, bytes: &[u8]) {
    let d = files::keep(&p.rt.state, name, bytes.to_vec());
    let id = d.id;
    p.rt.state.doc = Doc::new(vec![Data::new(Kind::Title, "Files"), d]);
    p.rt.state.picked = None;
    p.rt.invalidate();
    p.frames(2);
    p.click(&format!("pic{id:x}"));
    p.click("file-open");
    settle(p);
}

fn settle(p: &mut Page) {
    p.rt.invalidate();
    for _ in 0..500 {
        p.frames(2);
        if see::ready(&p.rt.state) {
            return p.frames(2);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("it was never read");
}

fn open(p: &Page) -> bool {
    p.rt.find("window").is_some()
}

fn on_screen(p: &Page, words: &str) -> bool {
    p.rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains(words)))
}

#[test]
fn it_opens_over_the_note_and_goes_again() {
    let mut p = window();
    show(&mut p, "Lease.docx", &file("lease.docx"));
    assert!(on_screen(&p, "What is included") && on_screen(&p, "DOCX, 8 KB"));
    p.key(Key::Escape).frames(3);
    assert!(!open(&p));
    show(&mut p, "Lease.docx", &file("lease.docx"));
    p.click("window-close");
    assert!(!open(&p));
}

#[test]
fn a_long_file_is_drawn_a_screen_at_a_time() {
    let mut p = window();
    let all: String = (1..=200_000).map(|i| format!("line {i} of many\n")).collect();
    show(&mut p, "Long.log", all.as_bytes());
    assert!(on_screen(&p, "line 1 of many") && !on_screen(&p, "line 900 of many"));
    assert!(p.rt.elements().len() < 1500, "{}", p.rt.elements().len());
    p.key(Key::PageDown).frames(30);
    assert!(!on_screen(&p, "line 1 of many"), "the keyboard scrolls it at once");
    p.key(Key::End).frames(60);
    assert!(on_screen(&p, "line 200000 of many"));
}

#[test]
fn sheets_in_one_file_have_tabs() {
    let mut p = window();
    let xml = |s: &str| format!("<worksheet><sheetData><row r=\"3\"><c r=\"B3\" t=\"inlineStr\"><is><t>{s}</t></is></c></row></sheetData></worksheet>");
    let z = zip(&[
        ("xl/workbook.xml", "<workbook><sheets><sheet name=\"Costs\" r:id=\"a\"/><sheet name=\"Secret\" state=\"hidden\" r:id=\"c\"/><sheet name=\"Income\" r:id=\"b\"/></sheets></workbook>".into()),
        ("xl/_rels/workbook.xml.rels", "<Relationships><Relationship Id=\"a\" Target=\"worksheets/one.xml\"/><Relationship Id=\"b\" Target=\"/xl/worksheets/two.xml\"/></Relationships>".into()),
        ("xl/worksheets/one.xml", xml("Cement")), ("xl/worksheets/two.xml", xml("Rent")),
    ]);
    show(&mut p, "Money.xlsx", &z);
    assert!(on_screen(&p, "Cement") && !on_screen(&p, "Secret"));
    p.click("see-sheet1");
    assert!(on_screen(&p, "Rent") && !on_screen(&p, "Cement"));
}

/// An archive that packs nothing, which is all that a test needs.
fn zip(all: &[(&str, String)]) -> Vec<u8> {
    let (mut out, mut dir) = (Vec::new(), Vec::new());
    for (name, body) in all {
        let (at, n) = (out.len() as u32, body.len() as u32);
        let mut head = vec![20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        head.extend([n.to_le_bytes(), n.to_le_bytes()].concat());
        head.extend((name.len() as u16).to_le_bytes());
        head.extend([0, 0]);
        out.extend([b"PK\x03\x04".as_slice(), &head, name.as_bytes(), body.as_bytes()].concat());
        dir.extend([b"PK\x01\x02\x14\0".as_slice(), &head, &[0; 10], &at.to_le_bytes(), name.as_bytes()].concat());
    }
    let (at, n, count) = (out.len() as u32, dir.len() as u32, all.len() as u16);
    out.extend(dir);
    out.extend([b"PK\x05\x06\0\0\0\0".as_slice(), &count.to_le_bytes(), &count.to_le_bytes(), &n.to_le_bytes(), &at.to_le_bytes(), &[0, 0]].concat());
    out
}

#[test]
fn pages_come_as_they_are_needed_and_grow() {
    let mut p = window();
    see::show_paper(&mut p.rt.state, "Permit.pdf", Box::new(Print(300)));
    settle(&mut p);
    let page = |p: &Page| p.rt.elements().into_iter().find(|e| e.label.as_deref() == Some("Page 1")).map(|e| e.rect);
    let small = page(&p).expect("the first page");
    assert!(on_screen(&p, "300 pages") && on_screen(&p, "100%"));
    assert!((small[3] / small[2] - 1.41).abs() < 0.02, "{small:?}");
    p.click("see-more");
    settle(&mut p);
    assert!((page(&p).unwrap()[2] / small[2] - 1.25).abs() < 0.01 && on_screen(&p, "125%"));
    p.ctrl('0').frames(2);
    assert_eq!(page(&p).unwrap()[2], small[2]);
    p.key(Key::End).frames(30);
    settle(&mut p);
    assert!(p.rt.elements().iter().any(|e| e.label.as_deref() == Some("Page 300")));
}

#[test]
fn a_recording_plays_and_stops() {
    // A Mac only plays from a program's first thread, and tests are on others.
    if cfg!(target_os = "macos") { return }
    let mut p = window();
    show(&mut p, "Call.m4a", &file("call.m4a"));
    p.wait(0.5);
    assert!(on_screen(&p, "0:02"));
    let name = |p: &Page| p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some("see-play")).and_then(|e| e.label);
    assert_eq!(name(&p).as_deref(), Some("Play"));
    p.typed(" ").wait(0.3);
    assert_eq!(name(&p).as_deref(), Some("Pause"));
    p.click("see-play");
    assert_eq!(name(&p).as_deref(), Some("Play"));
}

#[test]
fn a_file_that_is_not_here_says_so() {
    let mut p = window();
    let id = p.rt.state.doc.blocks()[2].id;
    p.click(&format!("pic{id:x}"));
    p.click("file-open");
    settle(&mut p);
    assert!(on_screen(&p, "is not on this device"), "{:?}", p.rt.elements().iter().filter_map(|e| e.text.clone()).collect::<Vec<_>>());
    assert!(p.rt.find("see-open").is_none());
}

#[test]
fn it_takes_the_whole_screen_of_a_phone() {
    let mut p = window();
    p.rt = sized(at("light-see-words"), (390.0, 844.0));
    settle(&mut p);
    let w = p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some("window")).unwrap().rect;
    assert_eq!(w, [0.0, 0.0, 390.0, 844.0]);
    assert!(sandstone::phone::gesture(&mut p.rt.state, rune::BackGestureEvent::Committed, &mut rune::Tx::default()), "the way back closes it");
    p.rt.invalidate();
    p.frames(3);
    assert!(!open(&p));
}
