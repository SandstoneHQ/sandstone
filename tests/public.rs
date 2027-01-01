//! Notes that anybody with the link can read, with the real server.
mod common;
#[path = "common/server.rs"]
mod server;

use std::io::{Read, Write};

use common::*;
use rune::{Key, Mark, MarkRange};
use sandstone::app::App;
use sandstone::doc::{Data, HIGHLIGHT, Kind};
use sandstone::store::Sqlite;
use sandstone::{public, share, tables};
use server::*;

/// Somebody with only a browser. The number, the head and the page.
fn get(url: &str) -> (u16, String, String) {
    let rest = url.strip_prefix("http://").unwrap();
    let (host, path) = rest.split_at(rest.find('/').unwrap());
    let mut c = std::net::TcpStream::connect(host).unwrap();
    write!(c, "GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").unwrap();
    let mut all = Vec::new();
    c.read_to_end(&mut all).unwrap();
    let all = String::from_utf8_lossy(&all).into_owned();
    let (head, page) = all.split_once("\r\n\r\n").unwrap();
    (head.split(' ').nth(1).unwrap().parse().unwrap(), head.to_owned(), page.to_owned())
}

fn there(d: &Device, key: &str) -> bool {
    d.p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

fn url(s: &Server, d: &Device, id: u64) -> Option<String> {
    public::of(d.app(), id).map(|p| format!("{}/p/{}", s.url, p.slug))
}

fn note(blocks: Vec<Data>) -> App {
    let mut all = vec![Data::new(Kind::Title, "Bread")];
    all.extend(blocks);
    App::new(Box::new(filled(Sqlite::in_memory().unwrap(), vec![all])))
}

fn open_share(d: &mut Device) {
    d.p.rt.update(|s, tx| { share::open_here(s, tx); });
    d.p.wait(0.2);
}

/// Puts the caret after the first line.
fn write_on(d: &mut Device) {
    let (x, y) = d.p.point(1, 2);
    d.p.rt.pointer_down(x, y);
    d.p.rt.pointer_up(x, y);
    d.p.frames(2);
    d.p.key(Key::End);
}

#[test]
fn from_a_note_to_a_page_and_back() {
    let Some(s) = Server::start("public") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, note(vec![text("Flour and  water")]));
    a.sign_in(&ana);
    until(&mut [&mut a], "it is synced", |d| d[0].done());
    let id = a.app().open.as_ref().unwrap().id;
    open_share(&mut a);
    assert!(there(&a, "page-on") && !there(&a, "page-copy") && !there(&a, "page-found"));
    a.p.click("page-on");
    until(&mut [&mut a], "it has a page", |d| url(&s, d[0], id).is_some() && there(d[0], "page-copy"));
    let at = url(&s, &a, id).unwrap();
    let (n, head, page) = get(&at);
    assert!(n == 200 && page.contains("<h1>Bread</h1>") && page.contains("Flour and  water") && page.contains("noindex") && !head.to_lowercase().contains("set-cookie"), "{head}\n{page}");
    a.p.click("page-found");
    until(&mut [&mut a], "it may be found", |_| !get(&at).2.contains("noindex"));
    // What is written gets there by itself.
    a.p.key(Key::Escape);
    a.p.wait(0.3);
    write_on(&mut a);
    a.p.typed(", and salt");
    let begin = std::time::Instant::now();
    until(&mut [&mut a], "the page says it too", |d| { d.len() == 1 && get(&at).2.contains("and salt") });
    assert!(begin.elapsed().as_secs() < 15);
    // Another device knows that it is public, and takes it back.
    let mut b = Device::new(&s);
    b.sign_in(&s.again("ana@example.com"));
    until(&mut [&mut a, &mut b], "it is there too", |d| url(&s, d[1], id).as_deref() == Some(&*at) && d[1].app().notes.iter().any(|h| h.id == id));
    b.p.rt.state.open_note(id);
    until(&mut [&mut b], "it is open", |d| d[0].app().open.as_ref().is_some_and(|h| h.id == id));
    open_share(&mut b);
    b.p.click("page-on");
    until(&mut [&mut a, &mut b], "nobody can read it", |d| d.iter().all(|d| url(&s, d, id).is_none()) && get(&at).0 == 404);
    // Writing on doesn't bring it back.
    a.p.typed(" and time");
    until(&mut [&mut a, &mut b], "it is synced again", |d| d[0].done());
    a.p.wait(5.0);
    assert_eq!(get(&at).0, 404);
}

#[test]
fn everything_a_note_can_hold() {
    let link = |t: &str, u: &str| Data::new(Kind::Text, t).marked(vec![MarkRange::new(0..t.len(), Mark::Link(u.into()))]);
    let mut blocks = vec![
        Data::new(Kind::Text, "żółty bold and marked").marked(vec![MarkRange::new(0.."żółty bold".len(), Mark::Bold), MarkRange::new("żółty ".len().."żółty bold and".len(), Mark::Italic), MarkRange::new("żółty bold and ".len().."żółty bold and marked".len(), Mark::Color(HIGHLIGHT.into()))]),
        link("away", "https://example.com/"), link("another note", "sandstone://note/ff"), text("See https://example.com/b."),
        Data::new(Kind::Bullet(0), "one"), Data::new(Kind::Bullet(1), "two"), Data::new(Kind::Number(0), "first"), Data::new(Kind::Todo { level: 0, done: true, plan: sandstone::plan::Plan::NONE }, "bought"),
        Data::new(Kind::Todo { level: 0, done: false, plan: sandstone::plan::Plan::read("d=20819 t=600 w=4 r=w1.16") }, "oven"),
        Data::new(Kind::Quote, "Said"), Data::new(Kind::Code, "let x = 1; // so"), Data::new(Kind::Rule, ""),
    ];
    blocks.extend(tables::table(vec![vec![text("Name"), text("Grams")], vec![text("Flour"), text("500")]]));
    let v = rune_json::to_string(&public::page(&blocks, &|_| None, &|_| None)).unwrap();
    for want in [
        r#"{"t":"żółty ","b":true},{"t":"bold","b":true,"i":true},{"t":" and","i":true},{"t":" "},{"t":"marked","m":true}"#,
        r#"[{"t":"See "},{"t":"https://example.com/b","a":"https://example.com/b"},{"t":"."}]"#,
        r#"[{"t":"away","a":"https://example.com/"}]"#, r#"[{"t":"another note"}]"#, r#"{"kind":"bullet","level":1,"words":[{"t":"two"}]}"#,
        r#""done":true"#, r#"{"t":"oven"},{"t":" (Every Friday, 10:00)"}"#, r#"{"t":"let","p":"word"},{"t":" x = "},{"t":"1","p":"number"}"#, r#"{"kind":"rule"}"#,
        r#"{"kind":"table","rows":[[[{"t":"Name"}],[{"t":"Grams"}]],[[{"t":"Flour"}],[{"t":"500"}]]]}"#,
    ] {
        assert!(v.contains(want), "{want} isn't in\n{v}");
    }
}

#[test]
fn a_page_with_a_picture() {
    let Some(s) = Server::start("public-picture") else { return };
    let ana = s.pays("ana@example.com");
    let mut a = Device::of(&s, note(vec![text("Look")]));
    a.sign_in(&ana);
    let png = std::fs::read(std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/pictures")).unwrap().map(|e| e.unwrap().path()).find(|p| p.extension().is_some_and(|e| e == "jpg")).unwrap()).unwrap();
    a.p.rt.update({ let png = png.clone(); move |s, tx| sandstone::pictures::add_png(s, &png, tx) });
    until(&mut [&mut a], "the picture is in the note and synced", |d| d[0].app().doc.blocks().iter().any(|b| matches!(b.kind, Kind::Picture(_))) && d[0].done());
    let id = a.app().open.as_ref().unwrap().id;
    let file = a.app().doc.blocks().iter().find_map(|b| match b.kind { Kind::Picture(p) => Some(p.file), _ => None }).unwrap();
    open_share(&mut a);
    a.p.click("page-on");
    until(&mut [&mut a], "it has a page", |d| url(&s, d[0], id).is_some());
    let at = url(&s, &a, id).unwrap();
    let (_, head, page) = get(&at);
    // Everybody may see it, so there is a copy without a lock. Its number says nothing about the one in the note.
    assert!(!page.contains(&file.to_string()));
    let file = page.split(&format!("{at}/")).nth(1).unwrap().split(|c: char| !c.is_ascii_digit()).next().unwrap();
    assert!(page.contains(&format!("{at}/{file}")) && page.contains("og:image") && head.contains("img-src 'self' http://127.0.0.1"), "{head}\n{page}");
    until(&mut [&mut a], "the picture can be seen", |_| get(&format!("{at}/{file}")).0 == 302);
    let (_, head, _) = get(&format!("{at}/{file}"));
    let to = head.lines().find_map(|l| l.strip_prefix("Location: ")).unwrap().trim();
    let (n, head, _) = get(to);
    assert!(n == 200 && head.contains("Content-Type: image/jpeg") && head.contains(&format!("Content-Length: {}", png.len())), "{head}");
}

#[test]
fn a_page_that_was_behind_when_the_app_closed() {
    let Some(mut s) = Server::start("public-late") else { return };
    let ana = s.pays("ana@example.com");
    let file = s.dir.join("a.sqlite");
    let mut a = Device::of(&s, App::new(Box::new(filled(Sqlite::open(&file).unwrap(), vec![vec![Data::new(Kind::Title, "Bread"), text("Flour")]]))));
    a.sign_in(&ana);
    until(&mut [&mut a], "it is synced", |d| d[0].done());
    let id = a.app().open.as_ref().unwrap().id;
    open_share(&mut a);
    a.p.click("page-on");
    until(&mut [&mut a], "it has a page", |d| url(&s, d[0], id).is_some());
    let at = url(&s, &a, id).unwrap();
    a.p.key(Key::Escape);
    a.p.wait(0.3);
    write_on(&mut a);
    a.p.typed(" and eggs");
    until(&mut [&mut a], "the server has the words", |d| d[0].done() && d[0].app().saver.hand().with(|x| x.setting("pages")).unwrap().is_some_and(|x| !x.is_empty()));
    let sent = get(&at).2.contains("eggs");
    drop(a);
    assert!(!sent, "it was sent before the app closed, so this shows nothing");
    // The server is gone for a moment too.
    s.down();
    s.back();
    let mut a = Device::of(&s, App::new(Box::new(Sqlite::open(&file).unwrap())));
    until(&mut [&mut a], "the page is made up to date", |_| get(&at).2.contains("eggs"));
    until(&mut [&mut a], "nothing is behind", |d| d[0].app().saver.hand().with(|x| x.setting("pages")).unwrap().is_none_or(|x| x.is_empty()));
}
