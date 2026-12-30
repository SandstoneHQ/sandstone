//! Telling us something from inside the app, against a stand-in that writes down what it gets, and against the real server.

mod common;
#[path = "common/server.rs"]
mod server;

use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::{drawn, *};
use rune::{ClipboardContent, ClipboardImage, Key};
use rune_json::Value;
use sandstone::app::App;
use sandstone::over::Over;
use sandstone::store::{Sqlite, Store};
use server::{Device, Server, until};

struct Site {
    port: u16,
    got: Arc<Mutex<Vec<(Vec<String>, Value)>>>,
    says: Arc<Mutex<String>>,
}

impl Site {
    fn new() -> Site {
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let site = Site { port: door.local_addr().unwrap().port(), got: Arc::default(), says: Arc::new(Mutex::new("204 No Content".into())) };
        let (got, says) = (site.got.clone(), site.says.clone());
        std::thread::spawn(move || for c in door.incoming() {
            let Ok(mut c) = c else { return };
            let mut r = BufReader::new(c.try_clone().unwrap());
            let (mut heads, mut line) = (Vec::new(), String::new());
            while r.read_line({ line.clear(); &mut line }).is_ok_and(|n| n > 2) { heads.push(line.trim_end().to_owned()) }
            let long = heads.iter().find_map(|h| h.to_lowercase().strip_prefix("content-length: ").and_then(|n| n.parse().ok())).unwrap_or(0);
            let mut body = vec![0; long];
            let _ = r.read_exact(&mut body);
            got.lock().unwrap().push((heads, rune_json::parse_owned(&String::from_utf8(body).unwrap()).unwrap()));
            let says = says.lock().unwrap().clone();
            let words = if says.starts_with('4') { r#"{"message":"Not like this"}"# } else { "" };
            let _ = write!(c, "HTTP/1.1 {says}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{words}", words.len());
        });
        site
    }

    fn url(&self) -> String { format!("http://127.0.0.1:{}", self.port) }
    fn says(&self, x: &str) { *self.says.lock().unwrap() = x.into() }
    fn many(&self) -> usize { self.got.lock().unwrap().len() }
    fn last(&self, k: &str) -> String { self.got.lock().unwrap().last().unwrap().1.get(k).unwrap().as_str().unwrap().to_owned() }
}

/// A place on the disk, for what has to be there after a start.
struct Home(PathBuf);

impl Home {
    fn new(name: &str) -> Home {
        let at = std::env::temp_dir().join(format!("sandstone-tell-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&at);
        std::fs::create_dir_all(&at).unwrap();
        Home(at)
    }
    fn app(&self) -> App { App::new(Box::new(Sqlite::open(&self.0.join("notes.db")).unwrap())) }
    fn kept(&self) -> String { Sqlite::open(&self.0.join("notes.db")).unwrap().setting("feedback").unwrap().unwrap_or_default() }
}

impl Drop for Home {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn device(url: &str) -> Device { with_note(Device::at(url, App::new(Box::new(Sqlite::in_memory().unwrap())))) }

/// Past the very first screen.
fn with_note(mut d: Device) -> Device {
    d.p.rt.update(|s, tx| s.new_note(tx));
    d.p.frames(3);
    d.p.typed("A note");
    d
}

fn open(d: &mut Device) {
    d.p.click("tell");
    d.p.frames(3);
    assert!(matches!(d.app().over, Some(Over::Tell)));
}

fn wait(d: &mut Device, what: &str, f: impl Fn(&Device) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f(d) {
        assert!(Instant::now() < end, "waited too long until {what}");
        d.step();
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn nobody() -> String {
    // A door that was open once and is closed now.
    let p = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    format!("http://127.0.0.1:{p}")
}

fn px(w: u32, h: u32) -> Vec<u8> { (0..w * h).flat_map(|i| [(i % 251) as u8, (i / w % 251) as u8, 90, 255]).collect() }
fn png(w: u32, h: u32) -> Vec<u8> { rune::encode_png_rgba8(w, h, &px(w, h)).unwrap() }
/// A part of a PNG that no picture shows.
fn chunk(kind_and_words: &[u8]) -> Vec<u8> {
    let sum = !kind_and_words.iter().fold(!0u32, |c, &b| (0..8).fold(c ^ u32::from(b), |c, _| if c & 1 == 1 { c >> 1 ^ 0xedb8_8320 } else { c >> 1 }));
    [&(kind_and_words.len() as u32 - 4).to_be_bytes()[..], kind_and_words, &sum.to_be_bytes()].concat()
}
fn shot(w: u32, h: u32) -> ClipboardImage { ClipboardImage::from_rgba(w, h, &px(w, h)).unwrap() }

#[test]
fn a_bug_goes_out_without_an_account() {
    let site = Site::new();
    let mut d = device(&site.url());
    open(&mut d);
    d.p.typed("The board jumps\nwhen I drag");
    d.p.click("tell-go");
    wait(&mut d, "it is sent", |d| d.says("Sent. Thank you!"));
    assert!(d.app().over.is_none() && d.app().tell.waiting.is_empty() && d.app().tell.words.text.is_empty());
    let (heads, v) = site.got.lock().unwrap()[0].clone();
    assert!(heads[0].starts_with("POST /api/feedback "), "{heads:?}");
    assert!(!heads.iter().any(|h| h.to_lowercase().starts_with("authorization") || h.to_lowercase().starts_with("cookie")), "{heads:?}");
    // Every word that goes out.
    let mut keys: Vec<String> = v.as_object().unwrap().iter().map(|(k, _)| k.to_string()).collect();
    keys.sort();
    assert_eq!(keys, ["email", "id", "kind", "picture", "system", "version", "words"]);
    assert_eq!((site.last("kind"), site.last("words"), site.last("email"), site.last("picture")), ("bug".into(), "The board jumps\nwhen I drag".into(), String::new(), String::new()));
    assert_eq!((site.last("version").as_str(), site.last("system").as_str()), (env!("CARGO_PKG_VERSION"), std::env::consts::OS));
    // Only once, however long it stays open.
    d.p.wait(20.0);
    assert_eq!(site.many(), 1);
}

#[test]
fn what_was_typed_stays_when_the_window_closes() {
    let mut d = device(&nobody());
    open(&mut d);
    d.p.typed("Half a thou");
    d.p.click("tell-wish");
    d.p.key(Key::Escape);
    d.p.frames(3);
    assert!(d.app().over.is_none());
    open(&mut d);
    assert!(d.app().tell.wish && d.app().tell.words.text == "Half a thou");
    // And the note under it has nothing of that.
    assert!(!d.p.body().iter().any(|l| l.contains("Half")));
}

#[test]
fn it_says_what_is_missing() {
    let site = Site::new();
    let mut d = device(&site.url());
    open(&mut d);
    d.p.click("tell-go");
    assert!(d.says("Write a few words first"));
    d.p.click("tell-words");
    d.p.typed("x");
    assert!(!d.says("Write a few words first"));
    for wrong in ["nobody", "a@", "a b@c.de"] {
        d.p.click("tell-email");
        d.p.ctrl('a').typed(wrong);
        d.p.click("tell-go");
        assert!(d.says("This isn\u{2019}t an email address"), "{wrong}");
    }
    d.p.click("tell-words");
    d.p.paste(&"a".repeat(5_001));
    d.p.click("tell-go");
    assert!(d.says("The limit is 5,000 characters"));
    assert_eq!(site.many(), 0);
}

#[test]
fn offline_it_waits_also_for_the_next_start() {
    let home = Home::new("offline");
    let mut d = with_note(Device::at(&nobody(), home.app()));
    open(&mut d);
    d.p.click("tell-wish");
    d.p.click("tell-words");
    d.p.typed("Colours on a board");
    d.p.click("tell-go");
    wait(&mut d, "it says so", |d| d.says("You\u{2019}re offline. It\u{2019}s sent once you\u{2019}re back"));
    assert!(d.app().over.is_none() && d.app().tell.waiting.len() == 1);
    assert!(home.kept().contains("Colours on a board"));
    // Nobody hears of the tries after that.
    d.p.wait(8.0);
    d.p.wait(31.0);
    assert!(!d.says("offline"));
    drop(d);

    let site = Site::new();
    let mut d = Device::at(&site.url(), home.app());
    assert_eq!(d.app().tell.waiting.len(), 1);
    d.p.wait(6.0);
    wait(&mut d, "it went out", |d| d.app().tell.waiting.is_empty());
    assert_eq!((site.many(), site.last("words"), site.last("kind")), (1, "Colours on a board".into(), "wish".into()));
    assert_eq!(home.kept(), "");
}

#[test]
fn a_server_in_trouble_gets_it_later_and_one_that_refuses_says_why() {
    let site = Site::new();
    site.says("503 Service Unavailable");
    let mut d = device(&site.url());
    open(&mut d);
    d.p.typed("First");
    d.p.click("tell-go");
    wait(&mut d, "it says so", |d| d.says("Sandstone keeps trying"));
    let id = site.last("id");
    site.says("204 No Content");
    d.p.wait(31.0);
    wait(&mut d, "it went out", |d| d.app().tell.waiting.is_empty());
    // The same one, so the server can tell that it knows it.
    assert_eq!((site.many(), site.last("id")), (2, id));

    site.says("422 Unprocessable Entity");
    open(&mut d);
    d.p.typed("Second");
    d.p.click("tell-go");
    wait(&mut d, "it says why", |d| d.says("Not like this"));
    assert!(matches!(d.app().over, Some(Over::Tell)) && d.app().tell.words.text == "Second" && d.app().tell.waiting.is_empty());
    d.p.wait(40.0);
    assert_eq!(site.many(), 3);
}

#[test]
fn a_picture_goes_along_small_and_without_what_nobody_sees() {
    let site = Site::new();
    let home = Home::new("picture");
    let mut d = device(&site.url());
    open(&mut d);
    // Where the photo was taken is in the file, behind the picture.
    let mut big = png(2600, 900);
    let end = big.len() - 12;
    big.splice(end..end, chunk(b"tEXtPlace\0GPS 52.3676 4.9041"));
    let file = home.0.join("photo.png");
    std::fs::write(&file, big).unwrap();
    d.p.rt.update(|s, _| sandstone::tell::add_file(s, &file));
    wait(&mut d, "it is there", |d| { if let Some(w) = &d.app().tell.wrong { panic!("{w}") } d.app().tell.picture.is_some() });
    d.p.frames(3);
    assert!(d.says("This picture is sent too"));
    d.p.click("tell-off");
    assert!(d.app().tell.picture.is_none());

    // From the clipboard, with the words that are there already.
    d.p.click("tell-words");
    d.p.typed("See here ");
    d.p.rt.paste_content(ClipboardContent::new("").with_image(shot(2600, 900)));
    wait(&mut d, "the pasted one is there", |d| d.app().tell.picture.is_some());
    d.p.paste("and pasted words");
    assert_eq!(d.app().tell.words.text, "See here and pasted words");
    std::fs::write(&file, "no picture").unwrap();
    d.p.rt.update(|s, _| sandstone::tell::add_file(s, &file));
    wait(&mut d, "it says so", |d| d.says("That picture could not be read"));
    d.p.click("tell-go");
    wait(&mut d, "it is sent", |d| d.says("Sent. Thank you!"));
    let sent = rune_base64::STANDARD.decode(site.last("picture").as_bytes()).unwrap();
    assert!(!sent.windows(3).any(|w| w == b"GPS"));
    let (w, h, _) = rune::raster_rgba_contain(&sent, 4000, 4000, rune::ImageLimits::new()).unwrap();
    assert!(w <= 1800 && h <= 1800 && w > 2 * h, "{w} {h}");
    assert!(d.app().tell.picture.is_none());
}

#[test]
fn it_is_in_the_sidebar_in_the_search_and_never_in_the_way() {
    let mut d = device(&nobody());
    // A line of the sidebar, over its foot, and nothing of it on the page.
    let (line, foot, side) = (drawn::rect(&d.p, "tell"), drawn::rect(&d.p, "foot"), drawn::rect(&d.p, "side"));
    assert!(line[1] + line[3] <= foot[1] + 0.5 && line[0] >= side[0] && line[0] + line[2] <= side[0] + side[2], "{line:?} {foot:?} {side:?}");
    // It never opens by itself.
    d.p.wait(90.0);
    assert!(d.app().over.is_none());
    // From the search, and everything with keys.
    d.p.ctrl('k').typed("feedback");
    d.p.frames(3);
    d.p.key(Key::Enter);
    d.p.frames(3);
    assert!(matches!(d.app().over, Some(Over::Tell)));
    d.p.typed("By keys");
    d.p.press(Key::Enter, CTRL);
    wait(&mut d, "it was tried", |d| d.says("You\u{2019}re offline"));
    assert_eq!(d.app().tell.waiting.len(), 1);
}

#[test]
fn a_copy_without_a_server_has_nobody_to_tell() {
    let mut d = device(&nobody());
    d.p.rt.state.sync.place = None;
    d.step();
    assert!(d.p.rt.find("tell").is_none());
    d.p.rt.update(sandstone::tell::open);
    assert!(d.app().over.is_none());
}

#[test]
fn the_real_server_takes_it_from_somebody_signed_in() {
    let Some(server) = Server::start("tell") else { return };
    let mut d = Device::new(&server);
    let who = server.enter("ana@example.com");
    d.sign_in(&who);
    until(&mut [&mut d], "she is in", |d| d[0].app().me().is_some());
    let mut d = with_note(d);
    open(&mut d);
    assert_eq!(d.app().tell.email.text, "ana@example.com");
    d.p.typed("Works here \u{1f44b}");
    d.p.rt.paste_content(ClipboardContent::new("").with_image(shot(300, 200)));
    wait(&mut d, "the picture is there", |d| d.app().tell.picture.is_some());
    d.p.click("tell-go");
    wait(&mut d, "it is sent", |d| d.says("Sent. Thank you!"));
    assert_eq!(server.sql("select kind || ' ' || words || ' ' || email || ' ' || picture from feedback").trim(), "bug Works here \u{1f44b} ana@example.com true");
}
