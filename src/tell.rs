//! Telling us what is broken, or what somebody wishes for. It opens only when somebody asks for it.
//!
//! What was typed stays until it is sent, also when the window closes. What can't be sent right now waits on this
//! device and goes out later. Nobody has to be signed in, and nothing goes with it that the window doesn't show.

use std::path::Path;
use std::sync::Arc;

use rune::{El, FileDialogOptions, ImageLimits, Key, SurfaceFit, TextEdit, Tx, col, el, icon, row, text, text_input};
use rune_json::{Value, json};

use crate::app::App;
use crate::count::{SYSTEM, alone};
use crate::doc::new_id;
use crate::over::{self, Over};
use crate::store::{Hand, Store};
use crate::sync::http::{Api, Fail};
use crate::theme::{self, Theme};
use crate::{icons, pictures, ui};

/// What waits to be sent, as the server gets it.
const KEPT: &str = "feedback";
/// The server takes no more than that.
const LONGEST: usize = 5_000;
const LARGEST: usize = 3 << 20;
/// The longer side of a picture, tried one after another until it is small enough.
const SIDES: [u32; 4] = [1_800, 1_400, 1_000, 700];
/// Of a file that is read at all.
const FILE: u64 = 100 << 20;
/// So many can wait.
const MANY: usize = 10;
/// Seconds after the start, and between two tries. Each one that fails doubles that.
const CALM: f64 = 5.0;
const AGAIN: f64 = 30.0;
const SELDOM: f64 = 300.0;

#[derive(Clone)]
pub struct Picture {
    /// Tells it from the one before.
    key: u64,
    pub png: Arc<[u8]>,
}

#[derive(Default)]
pub struct Tell {
    pub wish: bool,
    pub words: TextEdit,
    pub email: TextEdit,
    pub picture: Option<Picture>,
    /// It was open before, so the address is as somebody left it.
    opened: bool,
    /// A picture is being made smaller.
    reading: bool,
    /// The number of the one that was just sent from the window.
    going: Option<String>,
    pub wrong: Option<String>,
    pub waiting: Vec<Value>,
    flying: bool,
    next: Option<f64>,
    pause: f64,
}

fn number(v: &Value) -> &str {
    v.get("id").and_then(Value::as_str).unwrap_or_default()
}

fn list(s: Option<String>) -> Vec<Value> {
    s.and_then(|s| rune_json::parse_owned(&s).ok()).and_then(|v| v.as_array().map(<[Value]>::to_vec)).unwrap_or_default()
}

pub fn read(kept: Option<String>) -> Tell {
    Tell { waiting: list(kept), ..Tell::default() }
}

/// Another window may keep some too, so this changes only the one it is about.
fn keep(hand: &Hand, id: String, new: Option<Value>) {
    let _ = hand.with(move |x| alone(x, |x: &mut dyn Store| {
        let mut all = list(x.setting(KEPT)?);
        all.retain(|v| number(v) != id);
        all.extend(new);
        x.put_setting(KEPT, &if all.is_empty() { String::new() } else { rune_json::to_string(&Value::Array(all)).unwrap_or_default() })
    }));
}

/// A copy that knows no server has nobody to tell.
pub fn can(s: &App) -> bool {
    s.can_sync()
}

pub fn open(s: &mut App, tx: &mut Tx) {
    if !can(s) { return }
    if !std::mem::replace(&mut s.tell.opened, true) && let Some(m) = s.me() {
        let e = TextEdit::new(m.email.clone());
        s.tell.email = e;
    }
    s.drawer = false;
    over::open(s, Over::Tell, Some("tell-words"), tx);
}

/// All that is sent, and the window says so.
fn letter(s: &App) -> Value {
    let t = &s.tell;
    json!({
        "id": (new_id() >> 1).max(1).to_string(), "kind": if t.wish { "wish" } else { "bug" }, "words": t.words.text.trim(), "email": t.email.text.trim(),
        "version": crate::update::VERSION, "system": SYSTEM, "picture": t.picture.as_ref().map_or(String::new(), |p| rune_base64::STANDARD.encode(&p.png)),
    })
}

fn looks_like_an_address(e: &str) -> bool {
    e.split_once('@').is_some_and(|(a, b)| !a.is_empty() && !b.is_empty()) && e.len() <= 254 && !e.contains(|c: char| c.is_whitespace() || c.is_control() || "<>,;\"".contains(c))
}

fn send(s: &mut App, tx: &mut Tx) {
    if s.tell.going.is_some() || s.tell.reading { return }
    let (words, email) = (s.tell.words.text.trim().chars().count(), s.tell.email.text.trim().to_owned());
    let (wrong, field) = if words == 0 {
        ("Write a few words first".to_owned(), "tell-words")
    } else if words > LONGEST {
        (format!("This is too long. The limit is {} characters", crate::side::thousands(LONGEST)), "tell-words")
    } else if !email.is_empty() && !looks_like_an_address(&email) {
        ("This isn\u{2019}t an email address".into(), "tell-email")
    } else if s.tell.waiting.len() >= MANY {
        ("Too many are waiting to be sent already. Go online first".into(), "tell-words")
    } else {
        let v = letter(s);
        s.tell.wrong = None;
        s.tell.going = Some(number(&v).to_owned());
        s.tell.waiting.push(v.clone());
        return go(s, v, true);
    };
    s.tell.wrong = Some(wrong);
    tx.focus(field, false);
}

/// It is on the disk before anybody is asked, so it isn't lost when the app closes meanwhile.
fn go(s: &mut App, v: Value, new: bool) {
    let Some(place) = s.sync.place.clone() else { return };
    s.tell.flying = true;
    let (hand, id) = (s.saver.hand(), number(&v).to_owned());
    // No word about who is signed in.
    s.away(move || {
        if new { keep(&hand, number(&v).to_owned(), Some(v.clone())) }
        let r = Api::new(place, String::new()).ask("POST", "/feedback", Some(&v));
        // What the server never takes doesn't wait for another try.
        if r.is_ok() || r.as_ref().is_err_and(refused) { keep(&hand, number(&v).to_owned(), None) }
        r
    }, move |s, r, tx| arrived(s, &id, r, tx));
}

fn refused(f: &Fail) -> bool {
    (400..500).contains(&f.code) && !matches!(f.code, 408 | 429)
}

fn arrived(s: &mut App, id: &str, r: Result<Value, Fail>, tx: &mut Tx) {
    s.tell.flying = false;
    // Somebody waits for this one.
    let mine = s.tell.going.as_deref() == Some(id);
    if mine { s.tell.going = None }
    if r.is_ok() || r.as_ref().is_err_and(refused) { s.tell.waiting.retain(|v| number(v) != id) }
    match r {
        Ok(_) => {
            (s.tell.next, s.tell.pause) = (Some(tx.clock()), 0.0);
            if mine { done(s, "Sent. Thank you!", tx) }
        }
        Err(f) if refused(&f) => {
            (s.tell.next, s.tell.pause) = (Some(tx.clock()), 0.0);
            if mine { s.tell.wrong = Some(f.words) }
        }
        Err(f) => {
            s.tell.pause = (s.tell.pause * 2.0).clamp(AGAIN, SELDOM);
            s.tell.next = Some(tx.clock() + s.tell.pause);
            if mine { done(s, if f.code == 0 { "You\u{2019}re offline. It\u{2019}s sent once you\u{2019}re back" } else { "It couldn\u{2019}t be sent yet. Sandstone keeps trying" }, tx) }
        }
    }
}

/// It is out of somebody's hands, so the window is empty for the next one.
fn done(s: &mut App, says: &str, tx: &mut Tx) {
    (s.tell.words, s.tell.picture, s.tell.wrong) = (TextEdit::default(), None, None);
    if matches!(s.over, Some(Over::Tell)) { over::close(s, tx) }
    s.say(says, None, tx);
}

/// What waits goes out, one after another. Without anything waiting this wakes nobody.
pub fn poll(s: &mut App, clock: f64, tx: &mut Tx) {
    if s.tell.flying || s.tell.waiting.is_empty() || !can(s) { return }
    let at = *s.tell.next.get_or_insert(clock + CALM);
    if clock + 1e-4 < at { return tx.wake_at(at) }
    let v = s.tell.waiting[0].clone();
    // The next one is first when this one can't go.
    s.tell.waiting.rotate_left(1);
    go(s, v, false);
}

/// Smaller, and drawn anew, so that nothing of the file goes along that can't be seen, like where a photo was taken.
fn small(bytes: &[u8]) -> Option<Vec<u8>> {
    SIDES.iter().find_map(|&side| {
        let (w, h, px) = rune::raster_rgba_contain(bytes, side, side, ImageLimits::new()).ok()?;
        if w == 0 || h == 0 { return None }
        rune::encode_png_rgba8(w, h, &px).ok().filter(|p| p.len() <= LARGEST)
    })
}

fn add(s: &mut App, bytes: impl FnOnce() -> Option<Vec<u8>> + Send + 'static) {
    (s.tell.reading, s.tell.wrong) = (true, None);
    s.away(move || bytes().and_then(|b| small(&b)), |s, made, _| {
        s.tell.reading = false;
        match made {
            Some(png) => s.tell.picture = Some(Picture { key: new_id(), png: png.into() }),
            None => s.tell.wrong = Some("That picture could not be read".into()),
        }
    });
}

pub fn add_file(s: &mut App, path: &Path) {
    let path = path.to_owned();
    add(s, move || std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= FILE).then(|| std::fs::read(&path).ok()).flatten());
}

fn choose(_: &mut App, tx: &mut Tx) {
    let options = FileDialogOptions { title: "Add a picture".into(), filters: vec![("Pictures".into(), pictures::ENDS.iter().map(|e| (*e).to_owned()).collect())], ..FileDialogOptions::default() };
    tx.open_files(options, |s: &mut App, answer, tx| match answer {
        Ok(Some(paths)) => if let Some(p) = paths.first() { add_file(s, p) },
        Ok(None) => {}
        Err(_) => s.say("The window for choosing files did not open", None, tx),
    });
}

// What people see.

/// One quiet line of the sidebar, over its foot. On a phone it is the last one of the library.
pub fn line(s: &App, t: Theme) -> Option<El> {
    if !can(s) { return None }
    let on = matches!(s.over, Some(Over::Tell));
    let r = row().key("tell").w_full().items_center().role("button").label("Feedback").focusable(true).focus_ring(2.0, -2.0, t.ink).on_press(open);
    Some(if t.phone {
        r.h(44.0).gap(12.0).radius(4.0).press_fill(t.wash).child(icon(&icons::COMMENT, 20.0).color(t.ink)).child(text("Feedback").font(t.ui()).color(t.ink))
    } else {
        let r = r.h(30.0).px(9.0).gap(9.0).radius(8.0).hover_fill(t.wash).child(icon(&icons::COMMENT, t.pic()).color(t.soft)).child(text("Feedback").font(theme::UI).color(t.soft));
        el().w_full().px(10.0).pt(4.0).child(if on { r.fill(t.wash) } else { r })
    })
}

pub fn view(s: &App, t: Theme, win: (f32, f32)) -> El {
    let me = &s.tell;
    let (busy, bad) = (me.going.is_some(), me.wrong.is_some());
    let pad = if t.phone { 20.0 } else { 26.0 };
    let hint = if me.wish { "What would you like to do with Sandstone?" } else { "What did you do, and what happened then?" };
    let kind = ui::sides(t, "What is it about?")
        .child(ui::side(t, "tell-bug", "Something\u{2019}s broken", !me.wish, |s, _| s.tell.wish = false))
        .child(ui::side(t, "tell-wish", "I wish it had\u{2026}", me.wish, |s, _| s.tell.wish = true));
    let words = text_input(&me.words, theme::UI_LINE).key("tell-words").w_full().min_h(112.0).color(t.ink).caret(t.accent, t.selection).placeholder(hint, t.soft).label(hint)
        .return_inserts_newline(true).on_edit(|s: &mut App| &mut s.tell.words)
        .on_input_change(|s: &mut App, _| s.tell.wrong = None)
        .on_input_key(|s: &mut App, ev, tx| { let go = ev.key == Key::Enter && ev.mods.cmd; if go { send(s, tx) } go })
        .on_input_paste(|s: &mut App, c, _| {
            // A picture copied in a browser comes with a little HTML, and one from the files with its place.
            match (c.text().trim().is_empty(), c.files().first(), c.image()) {
                (_, Some(p), _) => { add_file(s, p); true }
                (true, _, Some(i)) => { let b = i.png().to_vec(); add(s, move || Some(b)); true }
                _ => false,
            }
        });
    let words = el().w_full().radius(10.0).border(1.0, if me.words.focused { t.soft } else { t.line })
        .child(col().key("tell-scroll").w_full().max_h(220.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(el().w_full().px(13.0).py(11.0).child(words)));
    let picture = match &me.picture {
        Some(p) => {
            let png = p.png.clone();
            let shown = pictures::image_by(s, p.key, 64.0, || move |_| Ok(png)).filter(|i| i.error().is_none());
            let thumb = el().size(64.0, 48.0).radius(7.0).clip_corners([7.0; 4]).fill(t.wash);
            let thumb = match shown { Some(i) => thumb.pixels_fit(i.pixels(), SurfaceFit::Fill), None => thumb };
            row().w_full().gap(12.0).items_center().child(thumb.child(el().absolute(0.0, 0.0).size(64.0, 48.0).radius(7.0).border(1.0, t.ink.alpha(0.14))).role("img").label("The picture you are sending"))
                .child(text("This picture is sent too").font(theme::UI).color(t.ink).grow(1.0).min_w(0.0).wrap())
                .child(crate::list::tool("tell-off", &icons::X, "Remove the picture", t).on_press(|s: &mut App, _: &mut Tx| s.tell.picture = None))
        }
        None => row().w_full().gap(12.0).items_center().child(ui::outline_with(t, "tell-picture", &icons::PIC, if me.reading { "One moment" } else { "Add a picture" }).opacity(if me.reading { 0.6 } else { 1.0 }).on_press(choose))
            .children((!t.phone).then(|| ui::small(t, "or paste one above").min_w(0.0).truncate())),
    };
    let email = text_input(&me.email, theme::UI).key("tell-email").grow(1.0).min_w(0.0).h_full().align_y(rune::Align::Center).color(t.ink).single_line().caret(t.accent, t.selection)
        .placeholder("Your email, if you want an answer", t.soft).label("Your email, if you want an answer").input_mode(rune::InputMode::Email)
        .on_edit(|s: &mut App| &mut s.tell.email).on_input_change(|s: &mut App, _| s.tell.wrong = None).on_submit(send);
    let here = match SYSTEM { "macos" => "macOS", "android" => "Android", _ => "Linux" };
    let empty = me.words.text.trim().is_empty();
    let go = ui::primary(t, "tell-go", if busy { "Sending" } else { "Send" }).w_full().h(t.tall(40.0)).opacity(if busy || empty || me.reading { 0.5 } else { 1.0 }).on_press(send);
    let go = if t.phone { go } else { go.help("Send").help_keys(crate::keys::caps("mod+enter")) };
    let page = col().w_full().px(pad).pt(if t.phone { 20.0 } else { 26.0 }).pb(pad).gap(14.0)
        .child(col().w_full().gap(4.0).child(text("Feedback").font(theme::UI_PAGE).color(t.ink).pr(30.0))
            .child(text("It goes straight to the people who make Sandstone.").font(theme::UI).color(t.soft).w_full().wrap()))
        .child(kind).child(words).child(picture).child(ui::boxed(t, None, me.email.focused, email))
        .children(bad.then(|| row().w_full().gap(8.0).items_center().role("alert").child(icon(&icons::STOP, 15.0).color(t.red)).child(text(me.wrong.clone().unwrap_or_default()).font(theme::UI).color(t.ink).grow(1.0).min_w(0.0).wrap())))
        .child(go)
        .child(ui::small(t, format!("We also get your app version ({}) and system ({here}). Your notes are never sent.", crate::update::VERSION)).w_full().wrap());
    ui::window_around(t, win, 460.0, "Feedback", page)
}

/// For pictures.
pub(crate) fn sample(s: &mut App, wish: bool, words: &str, email: &str, png: Option<Vec<u8>>) {
    s.sync.place = Some("http://127.0.0.1:9".into());
    s.tell = Tell { wish, words: TextEdit::new(words), email: TextEdit::new(email), opened: true, picture: png.map(|p| Picture { key: 77, png: p.into() }), ..Tell::default() };
    s.over = Some(Over::Tell);
}

/// A picture, for pictures.
pub(crate) fn pretend() -> Option<Vec<u8>> {
    let px: Vec<u8> = (0..96 * 128_u32).flat_map(|i| { let (x, y) = (i % 128, i / 96); if x < 32 { [226, 222, 214, 255] } else if (x / 24 + y / 20) % 2 == 0 { [250, 249, 246, 255] } else { [201, 106, 22, 255] } }).collect();
    rune::encode_png_rgba8(128, 96, &px).ok()
}
