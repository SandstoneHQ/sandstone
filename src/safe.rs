//! The windows about the keys of somebody: letting a new device in, the recovery key, the person they trust, and people whose key is
//! another one than before. What is sealed with what is in [`crate::lock`], and who has which key in [`crate::sync::keys`].

use rune::{Align, El, FileDialogOptions, Icon, Side, TextEdit, Tx, col, el, icon, row, text, text_input};
use rune_json::{Value, json};

use crate::app::App;
use crate::lock::{Public, Recovery, Typo};
use crate::over::{self, Over};
use crate::sync::http::Fail;
use crate::sync::{self, keys, wire};
use crate::theme::{self, Theme};
use crate::{icons, people, ui};

impl App {
    /// Reads or writes something about keys on the disk. When it went wrong they hear it, like everything that can't be saved.
    pub(crate) fn keys<R: Send + 'static>(&mut self, f: impl FnOnce(&rusqlite::Connection, &wire::Me) -> Result<R, String> + Send + 'static) -> Option<R> {
        let me = self.me().cloned()?;
        let r = self.saver.hand().with(move |x| f(x.sync().ok_or("these notes can\u{2019}t sync")?.0, &me));
        r.map_err(|e| self.trouble = Some(e)).ok()
    }

    /// The same, and then the connection looks whether there is something to do for others now.
    pub(crate) fn with_keys(&mut self, f: impl FnOnce(&rusqlite::Connection, &wire::Me) -> Result<(), String> + Send + 'static) {
        self.keys(f);
        if let Some(l) = &self.sync.line { l.keys() }
    }
}

/// Somebody is who they say, with the key and as what they were shown here. What the server says about them by now doesn't count.
pub fn trust(s: &mut App, space: i64, x: &wire::Person) {
    let (Some(p), who, guest) = (x.public, x.id, x.role == wire::Role::Guest) else { return };
    let lets: Vec<i64> = x.lets.iter().filter(|_| guest).map(|l| l.item).collect();
    s.with_keys(move |db, _| {
        keys::trust(db, space, who, &p, guest)?;
        lets.iter().try_for_each(|l| keys::may(db, space, who, *l, true))
    });
}

/// An agent is the one they mean, and gets the keys of everything that they saw it asks for.
pub fn trust_agent(s: &mut App, a: &wire::Far) {
    let (Some(p), who) = (a.public, a.id) else { return };
    let may: Vec<(i64, i64)> = a.rules.iter().filter(|r| r.level > crate::agents::Level::Off).map(|r| (r.space, r.item)).collect();
    s.with_keys(move |db, me| {
        keys::hire(db, me, who, &p)?;
        may.iter().try_for_each(|(space, item)| keys::agent_may(db, me, who, *space, *item, true))
    });
}

/// Lets a device of theirs in, or helps somebody who trusts them, once the letters were compared. `door` is the one whose letters they
/// saw, and `own` whether they were told that it is theirs.
pub fn approve(s: &mut App, door: wire::Door, own: bool, then: impl FnOnce(&mut App, Result<Value, Fail>, &mut Tx) + Send + 'static) {
    let id = door.id;
    if let Some(Some(body)) = s.keys(move |db, me| keys::approve(db, me, &door, own)) { s.call("POST", format!("/doors/{id}"), Some(body), then) }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Step {
    /// This device asks to be let in.
    #[default]
    Door,
    /// The letters from the paper.
    Typed,
    /// Nothing is left, so new keys.
    Again,
    /// The recovery key, to keep it.
    Paper,
    /// Somebody who can help one day.
    Who,
    /// Whether they are who they say, with their key.
    Same { email: String, public: Public },
    /// A security code to compare: of somebody in a space, or their own.
    Code { public: Public, of: Option<(String, u64)> },
}

#[derive(Default)]
pub struct Safe {
    pub step: Step,
    pub edit: TextEdit,
    pub busy: bool,
    pub wrong: Option<String>,
    /// The letters open what the server has, so they can be written down.
    pub sure: bool,
    /// They are signing out, and this is what they need to come back.
    pub leaving: bool,
}

/// What somebody did about these windows since the app started.
#[derive(Default)]
pub struct Doing {
    /// They just signed in here, so the window about letters opens by itself.
    pub entering: bool,
    /// They will keep the recovery key later.
    pub later: bool,
    /// Devices, people and agents that they have answered.
    pub said: Vec<(i64, i64)>,
    /// People that nobody has let in for some seconds. Before that a device of theirs may be about to do it.
    pub odd: bool,
    pub odd_since: Option<f64>,
}

fn at(s: &mut App) -> Option<&mut Safe> { match &mut s.over { Some(Over::Safe(w)) => Some(w), _ => None } }

pub fn open(s: &mut App, step: Step, tx: &mut Tx) {
    s.drawer = false;
    let field = matches!(step, Step::Typed | Step::Again | Step::Who).then_some("safe-field");
    over::open(s, Over::Safe(Box::new(Safe { step, edit: ui::typing(""), ..Safe::default() })), field, tx);
}

fn ask(s: &mut App, method: &'static str, path: &str, body: Option<Value>, then: impl FnOnce(&mut App, Value, &mut Tx) + Send + 'static) {
    if let Some(w) = at(s) { (w.busy, w.wrong) = (true, None) }
    s.call(method, path.to_owned(), body, move |s, r, tx| {
        if let Some(w) = at(s) { w.busy = false }
        match r {
            Ok(v) => then(s, v, tx),
            Err(f) => no(s, f.words, tx),
        }
    });
}

fn no(s: &mut App, words: impl Into<String>, tx: &mut Tx) {
    match at(s) {
        Some(w) => {
            w.wrong = Some(words.into());
            // Not every step has a field. Without one the keyboard stays where it is.
            over::again("safe-field", tx);
        }
        None => s.say(words, None, tx),
    }
}

/// Looks at what the server said last. True when something else is on the screen now.
pub fn poll(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    if s.me().is_none() || s.is_client() { return false }
    let odd = s.sync.held.strangers.iter().any(|x| !s.safe.said.contains(x));
    let (mut since, mut now) = (s.safe.odd_since, s.safe.odd);
    let new = sync::lasts(&mut since, &mut now, odd, 5.0, clock, tx);
    (s.safe.odd_since, s.safe.odd) = (since, now);
    if s.safe.entering && s.sync.held.letters.is_some() && matches!(&s.over, None | Some(Over::Account(_))) && !crate::account::naming(s) {
        // A window that opens under somebody's hands takes the next letters. So it waits for them to pause, unless they are at it already.
        let busy = s.over.is_none() && s.is_busy();
        if busy { tx.wake_at(clock + 0.5) } else {
            s.safe.entering = false;
            open(s, Step::Door, tx);
            return true;
        }
    }
    new
}

/// The server said something about this person.
pub fn met(s: &mut App, was: &keys::Held, tx: &mut Tx) {
    if s.sync.held.dark || !was.dark { return }
    s.safe.entering = false;
    if at(s).is_some_and(|w| matches!(w.step, Step::Door | Step::Typed)) { over::close(s, tx) }
    s.say("This device is approved. Your notes are downloading", None, tx);
}

// A new device.

/// They saw the same letters on both.
pub fn same(s: &mut App, tx: &mut Tx) {
    s.with_keys(|db, me| keys::enter(db, me).map(drop));
    let _ = tx;
}

fn not_same(s: &mut App, _: &mut Tx) {
    let Some(id) = own_door(s).map(|d| d.id) else { return };
    s.keys(|db, _| keys::no_door(db));
    ask(s, "DELETE", &format!("/doors/{id}"), None, |s, _, tx| s.say_for("This device was not approved. If the codes are different again, write to hello@usesandstone.com", None, 12.0, tx));
}

/// The one that this device asked with, as the server has it.
fn own_door(s: &App) -> Option<&wire::Door> {
    let l = s.sync.held.letters.as_ref()?;
    let me = s.me()?;
    me.doors.iter().find(|d| d.public.zip(me.public).is_some_and(|(d, p)| d.letters(&p) == *l))
}

fn ask_helper(s: &mut App, _: &mut Tx) {
    let Some(public) = own_door(s).and_then(|d| d.public) else { return };
    ask(s, "POST", "/doors", Some(json!({ "public": rune_base64::STANDARD.encode(&public.0), "help": true })), |_, _, _| {});
}

fn typed(s: &mut App, tx: &mut Tx) {
    let Some(w) = at(s).filter(|w| !w.busy) else { return };
    let empty = w.edit.text.trim().is_empty();
    match Recovery::read(&w.edit.text) {
        Ok(r) => recover(s, r),
        Err(e) => no(s, match e {
            _ if empty => "Type the recovery key first, or choose the file".into(),
            Typo::Missing(1) => "One character is missing".into(),
            Typo::Missing(n) if n > 0 => format!("{n} characters are missing"),
            Typo::Missing(-1) => "There is one character too many".into(),
            Typo::Missing(n) => format!("There are {} characters too many", -n),
            Typo::Wrong => "One of the characters is wrong. Check them again".into(),
        }, tx),
    }
}

pub fn recover(s: &mut App, r: Recovery) {
    ask(s, "GET", "/keys/recovery", None, move |s, v, tx| {
        let sealed = wire::bytes(&v, "recovery");
        match s.keys(move |db, me| keys::recover(db, me, &r, &sealed)) {
            Some(true) => if let Some(l) = &s.sync.line { l.keys() },
            Some(false) => no(s, "This isn\u{2019}t the newest recovery key of this account", tx),
            None => {}
        }
    });
}

fn from_file(_: &mut App, tx: &mut Tx) {
    let options = FileDialogOptions { title: "Choose the recovery key".into(), add_to_recent: false, filters: vec![("Text".into(), vec!["txt".into()])], ..FileDialogOptions::default() };
    tx.pick_file(options, |s: &mut App, answer, tx| {
        let Ok(Some(f)) = answer else { return };
        // Ours is a few lines long, and nothing larger is read.
        let r = f.read_bytes().ok().filter(|b| b.len() < 100_000).and_then(|b| Recovery::read(&String::from_utf8_lossy(&b)).ok());
        match r {
            Some(r) => recover(s, r),
            None => no(s, "There is no recovery key in this file", tx),
        }
    });
}

fn again(s: &mut App, tx: &mut Tx) {
    let Some(w) = at(s).filter(|w| !w.busy) else { return };
    let email = w.edit.text.trim().to_owned();
    if s.me().is_none_or(|m| !m.email.eq_ignore_ascii_case(&email)) { return no(s, "That isn\u{2019}t the address of this account", tx) }
    let Some(body) = s.keys(move |db, me| { keys::rejoin(db, me)?; keys::again(db, &email) }) else { return };
    ask(s, "PUT", "/keys", Some(body), |s, _, tx| {
        s.safe.later = false;
        show(s, tx);
    });
}

// The recovery key.

/// What is in the file. The key is on a line of its own, so that it can be read from it again.
pub fn page(key: &str, email: &str) -> String {
    format!("Sandstone recovery key\n\n{key}\n\nIt opens the notes of {email} if you lose all your devices.\nSign in to Sandstone on a new device, choose \u{201c}Use the recovery key\u{201d}, and type the key or choose this file.\n\nKeep it where you keep your passwords, and give it to nobody. We don\u{2019}t have a copy.\n")
}

fn save(s: &mut App, tx: &mut Tx) {
    let (Some(key), Some(email)) = (s.sync.held.paper.clone().filter(|_| at(s).is_some_and(|w| w.sure)), s.me().map(|m| m.email.clone())) else { return };
    let options = FileDialogOptions { title: "Save the recovery key".into(), add_to_recent: false, file_name: Some("Sandstone recovery key.txt".into()), ..FileDialogOptions::default() };
    tx.pick_save_file(options, move |s: &mut App, answer, tx| match answer {
        Ok(Some(f)) => match f.write_bytes(page(&key, &email).as_bytes()) {
            Ok(()) => s.say("The recovery key is saved", None, tx),
            Err(_) => no(s, "The file could not be saved", tx),
        },
        Ok(None) => {}
        Err(_) => no(s, "The window for saving files did not open. Copy the key instead", tx),
    });
}

fn copy(s: &mut App, tx: &mut Tx) {
    let Some(key) = s.sync.held.paper.clone().filter(|_| at(s).is_some_and(|w| w.sure)) else { return };
    tx.copy(key);
    s.say("Copied. Put it where you keep your passwords", None, tx);
}

/// Nobody ever said that they have kept the recovery key. The device that made it may be gone, so every other one asks too.
pub fn unkept(s: &App) -> bool { !s.sync.held.dark && s.me().is_some_and(|m| m.public.is_some() && !m.saved) }

/// Shows the letters once they are sure to open what the server has. Where there are none, or another device has made others that
/// nobody has kept, there are new ones.
pub fn show(s: &mut App, tx: &mut Tx) {
    if s.sync.held.paper.is_none() { return renew(s, tx) }
    open(s, Step::Paper, tx);
    check(s, |s, ok, tx| if ok {
        if let Some(w) = at(s) { w.sure = true }
    } else if unkept(s) {
        let leaving = at(s).is_some_and(|w| w.leaving);
        renew(s, tx);
        if let Some(w) = at(s) { w.leaving = leaving }
    } else {
        newer(s, tx);
    });
}

fn newer(s: &mut App, tx: &mut Tx) { no(s, "There is a newer recovery key, made on another device. If you don\u{2019}t have that one, make a new one under Account", tx) }

fn check(s: &mut App, then: impl FnOnce(&mut App, bool, &mut Tx) + Send + 'static) {
    ask(s, "GET", "/keys/recovery", None, |s, v, tx| {
        let sealed = wire::bytes(&v, "recovery");
        let Some(ok) = s.keys(move |db, _| keys::check_paper(db, &sealed)) else { return };
        if !ok { s.sync.held.paper = None }
        then(s, ok, tx);
    });
}

/// They want to sign out and never said that they have kept the recovery key.
pub fn before_leaving(s: &mut App, tx: &mut Tx) {
    show(s, tx);
    if let Some(w) = at(s) { w.leaving = true }
}

pub fn kept(s: &mut App, _: &mut Tx) {
    check(s, |s, ok, tx| if !ok { newer(s, tx) } else { ask(s, "PUT", "/keys/recovery", Some(json!({ "saved": true })), |s, _, tx| {
        s.with_keys(|db, _| keys::put_paper(db, None));
        s.sync.held.paper = None;
        match at(s).map(|w| w.leaving) {
            Some(true) => crate::account::leave(s, tx),
            Some(false) => over::close(s, tx),
            None => {}
        }
    }) });
}

/// Other letters, for somebody who lost the paper or showed it to somebody.
pub fn renew(s: &mut App, tx: &mut Tx) {
    let Some(Some(sealed)) = s.keys(|db, _| keys::new_paper(db)) else { return };
    s.sync.held.paper = None;
    open(s, Step::Paper, tx);
    ask(s, "PUT", "/keys/recovery", Some(json!({ "recovery": rune_base64::STANDARD.encode(&sealed), "saved": false })), |s, _, _| {
        s.sync.held.paper = s.keys(|db, _| Ok(keys::paper(db)?.map(|r| r.shown()))).flatten();
        if let Some(w) = at(s) { w.sure = true }
    });
}

// Somebody they trust.

fn look_up(s: &mut App, tx: &mut Tx) {
    let Some(w) = at(s).filter(|w| !w.busy) else { return };
    let email = w.edit.text.trim().to_lowercase();
    if !email.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.')) { return no(s, "Type their whole email address", tx) }
    if s.me().is_some_and(|m| m.email.eq_ignore_ascii_case(&email) || m.emails.iter().any(|e| e.eq_ignore_ascii_case(&email))) { return no(s, "That is your own address", tx) }
    if let Some(w) = at(s) { (w.busy, w.wrong) = (true, None) }
    s.call("POST", "/keys/who".into(), Some(json!({ "email": email.as_str() })), move |s, r, tx| {
        if let Some(w) = at(s) { w.busy = false }
        match r.map(|v| wire::public(&v, "public")) {
            // Half of everything goes to them, so they are always asked, also when a space of both has a key for them already.
            Ok(Some(public)) => if let Some(w) = at(s) { w.step = Step::Same { email, public } },
            Ok(None) => no(s, "They have to open Sandstone once before that", tx),
            Err(f) if f.code == 404 => no(s, "Nobody uses Sandstone with this address yet", tx),
            Err(f) => no(s, f.words, tx),
        }
    });
}

fn choose(s: &mut App, email: &str, public: Public) {
    let to = email.to_owned();
    let Some(Some(body)) = s.keys(move |db, me| keys::helper(db, me, &to, &public)) else { return };
    let to = email.to_owned();
    ask(s, "PUT", "/keys/helper", Some(body), move |s, _, tx| {
        crate::account::open(s, tx);
        s.say(format!("{to} can help you now"), None, tx);
    });
}

pub fn no_helper(s: &mut App, _: &mut Tx) { ask(s, "PUT", "/keys/helper", Some(json!({ "email": "" })), |_, _, _| {}) }

// What is seen.

fn said(t: Theme, words: impl Into<String>) -> El { text(words.into()).font(theme::UI_LINE).color(t.soft).w_full().wrap() }

fn center(words: &str, t: Theme) -> El { text(words.to_owned()).font(theme::UI_PAGE).color(t.ink).w_full().wrap().align(Align::Center) }

/// Letters to compare, on two lines so that they fit and nobody loses their place.
pub fn halves(l: String) -> Vec<String> {
    match l.match_indices('-').nth(2) { Some((i, _)) => vec![l[..i].to_owned(), l[i + 1..].to_owned()], None => vec![l] }
}

/// Letters that two people compare, or that somebody writes down.
fn letters(t: Theme, key: &'static str, lines: Vec<String>) -> El {
    col().key(key).w_full().py(18.0).px(10.0).gap(4.0).items_center().radius(12.0).fill(t.wash).border(1.0, t.hair).role("group").label(lines.join("-"))
        // Four at a time, far enough apart to be read out one after the other.
        .children(lines.into_iter().map(|l| row().gap(if t.phone { 18.0 } else { 22.0 }).children(l.split('-').map(|x| text(x.to_owned()).font(if t.phone { theme::UI_ALOUD_SMALL } else { theme::UI_ALOUD }).color(t.ink).selectable(true)).collect::<Vec<_>>())))
}

pub fn view(s: &App, w: &Safe, t: Theme, win: (f32, f32)) -> El {
    let small = |key: &'static str, name: &str| ui::plain(t, key, name).w_full().mt(2.0);
    let main = |key: &'static str, name: &str| ui::primary(t, key, if w.busy { "One moment" } else { name }).w_full().h(42.0).mt(16.0).opacity(if w.busy { 0.6 } else { 1.0 });
    let wrong = || w.wrong.clone().map(|w| text(w).font(theme::UI).color(t.red).w_full().wrap().align(Align::Center).pt(10.0).role("alert"));
    let field = |hint: &'static str, go: fn(&mut App, &mut Tx)| row().w_full().h(46.0).mt(20.0).px(14.0).items_center().radius(10.0).border(1.5, if w.wrong.is_some() { t.red } else { t.soft })
        .child(ui::input(&w.edit, "safe-field", hint, t).on_edit_opt(|s: &mut App| at(s).map(|w| &mut w.edit)).on_input_change(|s: &mut App, _| if let Some(w) = at(s) { w.wrong = None }).on_submit(go));
    // Two lines from the beginning, so that all of the key can be compared with the paper, on a phone too.
    let paper = || el().w_full().min_h(70.0).mt(20.0).px(14.0).py(11.0).radius(10.0).border(1.5, if w.wrong.is_some() { t.red } else { t.soft })
        .child(text_input(&w.edit, theme::UI_CODE).key("safe-field").w_full().min_h(44.0).color(t.ink).caret(t.accent, t.selection).wrap_anywhere()
            .placeholder("8T30-WJA7-ABYE", t.soft).label("Recovery key")
            .on_edit_opt(|s: &mut App| at(s).map(|w| &mut w.edit)).on_input_change(|s: &mut App, _| if let Some(w) = at(s) { w.wrong = None }).on_submit(typed));
    let top = |i: &'static Icon, title: &str, words: String| col().w_full().items_center()
        .child(el().size(48.0, 48.0).radius(14.0).center().fill(t.wash).child(icon(i, 24.0).color(t.ink)))
        .child(center(title, t).pt(18.0)).child(said(t, words).align(Align::Center).pt(8.0));
    let held = &s.sync.held;
    let (name, page) = match &w.step {
        Step::Door if held.handed => ("Compare the codes", top(&icons::SHIELD, "Are the codes the same?", "Somebody approved this device. Compare the code on that screen with this one, and continue only if they match.".into())
            .child(el().w_full().pt(20.0).child(letters(t, "safe-letters", halves(held.letters.clone().unwrap_or_default())))).children(wrong())
            .child(main("safe-same", "They match").on_press(same)).child(small("safe-not", "They don\u{2019}t match").mt(8.0).on_press(not_same))),
        Step::Door => {
            let helper = s.me().and_then(|m| m.helper.as_ref()).map(|h| h.name.clone());
            let asked = own_door(s).is_some_and(|d| d.help);
            let words = match &helper {
                Some(h) if asked => format!("{h} was asked too. Call them, and read this code to each other before they help you."),
                _ => "Your notes are encrypted, and only your devices can open them. Open Sandstone on another one. It shows this code and asks whether this device is yours.".into(),
            };
            let shown = held.letters.clone().unwrap_or_else(|| "\u{2026}".into());
            let wait = row().w_full().pt(14.0).gap(8.0).justify_center().items_center().role("status").child(icon(&icons::RENEW, 14.0).color(t.soft)).child(text("Waiting for your other device").font(theme::UI).color(t.soft));
            ("Approve this device", top(&icons::KEY, "Approve this device", words).child(el().w_full().pt(20.0).child(letters(t, "safe-letters", halves(shown)))).child(wait).children(wrong())
                .child(text("No other device?").font(theme::UI_LABEL).color(t.soft).w_full().align(Align::Center).pt(22.0).pb(8.0))
                .child(ui::outline(t, "safe-type", "Use the recovery key").w_full().h(40.0).on_press(|s: &mut App, tx: &mut Tx| open(s, Step::Typed, tx)))
                .children(helper.filter(|_| !asked).map(|h| ui::outline(t, "safe-help", &format!("Ask {h}")).w_full().h(40.0).mt(8.0).on_press(ask_helper)))
                .child(small("safe-again", "I have none of these").mt(8.0).on_press(|s: &mut App, tx: &mut Tx| open(s, Step::Again, tx))))
        }
        Step::Typed => ("Recovery key", top(&icons::KEY, "Type the recovery key", "You saved it when you began to sync. It has 32 letters and numbers.".into())
            .child(paper()).children(wrong()).child(main("safe-go", "Open my notes").on_press(typed))
            .child(small("safe-file", "Choose the file").mt(8.0).on_press(from_file)).child(small("safe-back", "Back").on_press(|s: &mut App, tx: &mut Tx| open(s, Step::Door, tx)))),
        Step::Again => {
            let words = "First look for an old computer or phone with Sandstone on it. It can approve this device, and then nothing is lost.\n\nWithout one, this makes new keys. The notes on this device stay and sync again. Notes that are not on this device are removed, because nobody can open them, and neither can we. Shared spaces come back when somebody in them approves you. Agents have to be connected again.";
            ("Start again", col().w_full().items_center().child(center("Start with new keys?", t)).child(said(t, words).pt(10.0)).child(said(t, "Type your address to go on.").pt(12.0))
                .child(field("you@example.com", again).mt(12.0)).children(wrong()).child(main("safe-go", "Start again").on_press(again))
                .child(small("safe-back", "Back").mt(8.0).on_press(|s: &mut App, tx: &mut Tx| open(s, Step::Door, tx))))
        }
        Step::Paper => {
            let key = held.paper.clone().filter(|_| w.sure);
            let lines = key.as_ref().map_or_else(|| vec!["\u{2026}".to_owned()], |k| k.split('-').collect::<Vec<_>>().chunks(if t.phone { 2 } else { 4 }).map(|c| c.join("-")).collect());
            let words = if w.leaving { "Without this key or another device that is signed in, nobody can open what you have synced, and neither can we. Keep it where you keep your passwords." } else { "If you ever lose all your devices, this opens your notes on a new one. Keep it where you keep your passwords. We don\u{2019}t have it, so we can\u{2019}t send it to you." };
            let two = row().w_full().pt(14.0).gap(8.0)
                .child(ui::outline(t, "safe-save", "Save as a file").h(40.0).grow(1.0).flex_basis(0.0).on_press(save)).child(ui::outline(t, "safe-copy", "Copy").h(40.0).grow(1.0).flex_basis(0.0).on_press(copy));
            let can = key.is_some() && !w.busy;
            let done = main("safe-kept", if w.leaving { "I saved it, sign out" } else { "I saved it" }).opacity(if can { 1.0 } else { 0.6 }).on_press(move |s: &mut App, tx: &mut Tx| if can { kept(s, tx) });
            let without = w.leaving.then(|| small("safe-without", "Sign out without it").mt(8.0).on_press(crate::account::leave));
            ("Recovery key", top(&icons::KEY, "Your recovery key", words.into()).child(el().w_full().pt(20.0).child(letters(t, "safe-paper", lines))).child(two).children(wrong()).child(done).children(without))
        }
        Step::Who => ("A person you trust", top(&icons::PEOPLE, "Who can help you?", "If you lose your devices and the recovery key, this person can help you open your notes again. They get half of a key, and we keep the other half. One half opens nothing, and they never see your notes.".into())
            .child(field("Their email address", look_up)).children(wrong()).child(main("safe-go", "Continue").on_press(look_up))
            .child(small("safe-back", "Back").mt(8.0).on_press(crate::account::open))),
        Step::Same { email, public } => {
            let (to, p) = (email.clone(), *public);
            ("Compare the codes", top(&icons::SHIELD, "Is it really them?", format!("Call {email}. In Sandstone they open Account and press Show next to Your security code. Continue only if it matches this one."))
                .child(el().w_full().pt(20.0).child(letters(t, "safe-letters", halves(public.letters(public))))).children(wrong())
                .child(main("safe-same", "They match").on_press(move |s: &mut App, _: &mut Tx| choose(s, &to, p)))
                .child(small("safe-back", "Back").mt(8.0).on_press(|s: &mut App, tx: &mut Tx| open(s, Step::Who, tx))))
        }
        Step::Code { public, of } => {
            let (title, words) = match of {
                Some((name, _)) => (format!("{name}\u{2019}s security code"), format!("Call {name}. They open Account and press Show next to Your security code. If they read out the same code, it\u{2019}s really {name}.")),
                None => ("Your security code".to_owned(), "Read it to somebody who wants to check that they are really sharing notes with you. They see the same one.".to_owned()),
            };
            let space = of.as_ref().map(|x| x.1);
            ("Security code", top(&icons::SHIELD, &title, words).child(el().w_full().pt(20.0).child(letters(t, "safe-letters", halves(public.letters(public)))))
                .child(main("safe-done", "Done").on_press(move |s: &mut App, tx: &mut Tx| match space { Some(id) => crate::share::open_people(s, id, tx), None => crate::account::open(s, tx) })))
        }
    };
    ui::window_around(t, win, 440.0, name, page.px(32.0).pt(34.0).pb(24.0))
}

/// What is said at the foot of the sidebar, and on a phone in the library. One thing at a time.
pub fn notice(s: &App, t: Theme) -> Option<El> {
    let me = s.me()?;
    let held = &s.sync.held;
    let (title, words, go, step) = if held.dark {
        ("Approve this device", "Your notes are encrypted, and this device can\u{2019}t open them yet. What you write here syncs after that.", "Approve", Step::Door)
    } else if unkept(s) && !s.safe.later && (me.plus || me.spaces.iter().any(|x| !x.personal && x.ring.is_some())) {
        ("Save your recovery key", "It opens your notes if you ever lose all your devices.", "Show it", Step::Paper)
    } else {
        return None;
    };
    let later = step == Step::Paper;
    let fit = |e: El| if t.phone { e } else { e.h(28.0).px(10.0) };
    let b = col().key("safe").w_full().px(if t.phone { 16.0 } else { 12.0 }).pt(12.0).pb(10.0).gap(4.0).radius(12.0).fill(t.lift).border(1.0, t.line).role("group").label(title)
        .child(text(title).font(theme::UI_ON).color(t.ink)).child(ui::small(t, words).w_full().wrap())
        .child(row().w_full().pt(6.0).gap(6.0)
            .child(fit(ui::primary(t, "safe-open", go)).grow(1.0).on_press(move |s: &mut App, tx: &mut Tx| if later { show(s, tx) } else { open(s, step.clone(), tx) }))
            .children(later.then(|| fit(ui::outline(t, "safe-later", "Later")).grow(1.0).on_press(|s: &mut App| s.safe.later = true))));
    Some(el().w_full().px(if t.phone { 0.0 } else { 10.0 }).pt(if t.phone { 16.0 } else { 6.0 }).pb(if t.phone { 0.0 } else { 2.0 }).child(b))
}

/// Somebody or something that waits for a yes.
enum Waits<'a> {
    Device(&'a wire::Door),
    Friend(&'a wire::Door),
    Person(i64, &'a wire::Person),
    Agent(&'a wire::Far),
}

fn waits(s: &App) -> Option<Waits<'_>> {
    let me = s.me().filter(|_| !s.sync.held.dark)?;
    let new = |d: &&wire::Door| !s.safe.said.contains(&(-1, d.id)) && d.public.is_some();
    if let Some(d) = me.doors.iter().filter(new).find(|d| d.sealed.is_empty() && d.helped.is_empty()) { return Some(Waits::Device(d)) }
    if let Some(d) = me.asked.iter().find(new) { return Some(Waits::Friend(d)) }
    if !s.safe.odd { return None }
    s.sync.held.strangers.iter().filter(|x| !s.safe.said.contains(x)).find_map(|(space, who)| if *space == 0 {
        me.agents.iter().find(|a| a.id == *who).map(Waits::Agent)
    } else {
        me.space(*space)?.people.iter().find(|p| p.id == *who).map(|p| Waits::Person(*space, p))
    })
}

/// "Studio", "Studio and Recipes" or "Studio and 2 more", for a question that has to fit.
fn some(all: Vec<String>) -> String {
    match &all[..] {
        [] => "your notes".into(),
        [one] => one.clone(),
        [one, two] => format!("{one} and {two}"),
        [one, rest @ ..] => format!("{one} and {} more", rest.len()),
    }
}

/// All of them, when the title of a card says only how many more there are.
fn all_of(all: &[String]) -> String {
    match all { [first @ .., last] if first.len() > 1 => format!(" That is {} and {last}.", first.join(", ")), _ => String::new() }
}

/// So many fit on a card. What is more is asked on the next one.
const SHOWN: usize = 12;

/// The card in the corner, after those of agents.
pub fn card(s: &App, t: Theme, win: (f32, f32)) -> Option<El> {
    if !s.agents.asks.is_empty() || s.is_client() { return None }
    let w = if t.phone { win.0 - 16.0 - t.room.left - t.room.right } else { 400.0_f32.min(win.0 - 28.0) };
    let me = s.me()?;
    let tile = |i: &'static Icon| el().size(36.0, 36.0).min_w(36.0).radius(10.0).center().fill(t.wash).child(icon(i, 18.0).color(t.ink));
    let mine = me.public?;
    type Do = Box<dyn Fn(&mut App, &mut Tx)>;
    let (mark, title, words, shown, yes, not, on_yes, on_no): (El, String, String, Option<String>, &str, &str, Do, Do) = match waits(s)? {
        Waits::Device(d) => {
            let (id, device, door) = (d.id, d.device, d.clone());
            (tile(&icons::KEY), "Is this your new device?".into(), format!("{} is signed in with your address and wants to open your notes. Approve it only if it shows this code.", d.name), d.public.map(|p| p.letters(&mine)), "Approve", "Not mine",
                Box::new(move |s, _| {
                    s.safe.said.push((-1, id));
                    approve(s, door.clone(), true, |s, r, tx| match r { Ok(_) => s.say("Now go on there", None, tx), Err(f) => s.say_for(f.words, None, 12.0, tx) });
                }),
                Box::new(move |s, _| {
                    s.safe.said.push((-1, id));
                    s.call("DELETE", format!("/devices/{device}"), None, |s, r, tx| s.say_for(match r { Ok(_) => "That device is signed out and saw nothing. Somebody may have access to your email, so change its password".to_owned(), Err(f) => f.words }, None, 14.0, tx));
                }))
        }
        Waits::Friend(d) => {
            let (id, name, door) = (d.id, d.name.clone(), d.clone());
            (tile(&icons::PEOPLE), format!("{} asks for your help", d.name), "They can\u{2019}t open their notes and chose you for this. Call them, and help only if they read this code to you. You won\u{2019}t see their notes.".into(), d.public.zip(d.person).map(|(d, p)| d.letters(&p)), "Help", "Not now",
                Box::new(move |s, _| {
                    s.safe.said.push((-1, id));
                    let name = name.clone();
                    approve(s, door.clone(), false, move |s, r, tx| match r { Ok(_) => s.say(format!("{name} can open their notes now"), None, tx), Err(f) => s.say_for(f.words, None, 12.0, tx) });
                }),
                Box::new(move |s, _| {
                    s.safe.said.push((-1, id));
                    s.call("DELETE", format!("/doors/{id}"), None, |_, _, _| {});
                }))
        }
        Waits::Person(space, p) => {
            let (who, x, own) = (p.id, p.clone(), s.me()?.personal() == Some(space));
            let what: Vec<String> = if p.role == wire::Role::Guest { p.lets.iter().filter_map(|l| crate::share::name_of(s, l.item as u64)).collect() } else { vec![if own { s.space_name(None) } else { s.called_space(space as u64) }.to_owned()] };
            let every = all_of(&what);
            (people::mark(s, who, 36.0), format!("Approve {} for {}?", p.name, some(what)), format!("{} has a key that you haven\u{2019}t seen before. That happens when somebody loses all their devices. Ask them. Their security code, under Account, has to match this one.{every}", p.name), p.public.map(|p| p.letters(&p)), "Approve", "Not now",
                Box::new(move |s, _| trust(s, space, &x)), Box::new(move |s, _| s.safe.said.push((space, who))))
        }
        Waits::Agent(a) if a.web => {
            let (who, name, mut x) = (a.id, a.name.clone(), a.clone());
            // Only what stands on the card is given to it. The rest comes on the next one.
            let new = |r: &wire::Rule| r.level > crate::agents::Level::Off && !s.sync.held.given.contains(&(who, r.space, r.item));
            // With another key than before, everything is asked again.
            if x.rules.iter().any(new) { x.rules.retain(new) }
            x.rules.truncate(SHOWN);
            let own = s.me().and_then(|m| m.personal());
            let every: Vec<String> = x.rules.iter().map(|r| if r.item == 0 { if own == Some(r.space) { s.space_name(None) } else { s.called_space(r.space as u64) }.to_owned() } else {
                crate::share::name_of(s, r.item as u64).unwrap_or_else(|| "something that isn\u{2019}t on this device".into())
            }).collect();
            let (more, what) = (all_of(&every), some(every));
            (tile(&icons::PLUG), format!("Let {name} read {what}?"), format!("You connected {name} on the web. It works through our server, which opens what you let it read while it is at work. It can\u{2019}t read anything else.{more}"), None, "Approve", "Disconnect",
                Box::new(move |s, _| trust_agent(s, &x)), Box::new(move |s, tx| { s.safe.said.push((0, who)); crate::agents::key::disconnect(s, &crate::agents::far::id(who), tx) }))
        }
        Waits::Agent(a) => {
            let (who, x) = (a.id, a.clone());
            (tile(&icons::PLUG), format!("{} has a new key", a.name), "It isn\u{2019}t the one you gave it. Approve it only if you did this yourself, on another device.".into(), None, "Approve", "Disconnect",
                Box::new(move |s, _| trust_agent(s, &x)), Box::new(move |s, tx| { s.safe.said.push((0, who)); crate::agents::key::disconnect(s, &crate::agents::far::id(who), tx) }))
        }
    };
    let wide = |e: El| if t.phone { e.grow(1.0).flex_basis(0.0) } else { e };
    let edge = if t.phone { 8.0 } else { 22.0 };
    let body = col().key("safe-card").instant_changes().w(w).px(16.0).py(16.0).radius(16.0).fill(t.lift).border(1.0, if t.dark { t.line } else { t.hair })
        .shadow(3.0, 10.0, rune::Color::BLACK.alpha(if t.dark { 0.4 } else { 0.08 })).shadow(18.0, 48.0, rune::Color::BLACK.alpha(if t.dark { 0.6 } else { 0.2 }))
        .role("dialog").label(title.clone())
        .child(row().w_full().gap(12.0).items_center().child(mark).child(text(title).font(theme::UI_PART_SMALL).color(t.ink).grow(1.0).min_w(0.0).wrap()))
        .child(text(words).font(theme::UI).color(t.soft).w_full().wrap().pt(12.0))
        .children(shown.map(|l| el().w_full().pt(12.0).child(letters(t, "card-letters", halves(l)).py(12.0))))
        .child(row().w_full().pt(14.0).gap(6.0).justify_end()
            .child(wide(if t.phone { ui::outline(t, "card-no", not) } else { ui::plain(t, "card-no", not) }).preserve_focus_on_press(true).on_press(on_no))
            .child(wide(ui::primary(t, "card-yes", yes)).preserve_focus_on_press(true).on_press(on_yes)))
        .anchored_rect([win.0 - edge - t.room.right, win.1 - edge - t.room.bottom, 0.0, 0.0], Side::Top, Align::End, 0.0);
    Some(if s.over.is_some() { body.anchored_scope("window") } else if s.menu.is_some() { body.anchored_scope("menu") } else { body })
}

/// The part of the account about all this.
pub fn part(s: &App, t: Theme) -> El {
    let Some(me) = s.me() else { return el() };
    let held = &s.sync.held;
    let line = |name: &str, words: String, b: Option<El>| row().w_full().min_h(52.0).py(8.0).gap(12.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.hair)
        .child(col().grow(1.0).min_w(0.0).child(text(name.to_owned()).font(theme::UI).color(t.ink)).child(text(words).font(theme::UI_SMALL).color(t.soft).w_full().wrap())).children(b);
    if held.dark { return line("Your notes are encrypted", "This device can\u{2019}t open them yet".into(), Some(ui::outline(t, "safe-door", "Approve").on_press(|s: &mut App, tx: &mut Tx| open(s, Step::Door, tx)))) }
    let Some(own) = me.public else { return line("Your notes are encrypted", "Your keys are made as soon as you are online".into(), None) };
    let paper = if unkept(s) {
        line("Recovery key", "You haven\u{2019}t saved it yet".into(), Some(ui::outline(t, "safe-show", "Show it").on_press(show)))
    } else {
        line("Recovery key", "Saved. If you make a new one, the old one stops working".into(), Some(ui::outline(t, "safe-new", "Make a new one").on_press(renew)))
    };
    let who = match &me.helper {
        Some(h) => line("A person you trust", if h.name == h.email { h.email.clone() } else { format!("{}, {}", h.name, h.email) }, Some(ui::plain(t, "safe-nobody", "Remove").on_press(no_helper))),
        None => line("A person you trust", "They can help you open your notes if you lose all your devices".into(), Some(ui::outline(t, "safe-who", "Choose").on_press(|s: &mut App, tx: &mut Tx| open(s, Step::Who, tx)))),
    };
    col().key("safe-part").w_full()
        .child(row().w_full().gap(10.0).pb(6.0).child(icon(&icons::SHIELD, 16.0).color(t.soft)).child(text("Your notes are encrypted on your devices before they sync. Nobody else can read them, and neither can we.").font(theme::UI).color(t.soft).grow(1.0).min_w(0.0).wrap()))
        .child(paper).child(who)
        .child(line("Your security code", "People you share with can check that it\u{2019}s really you".into(), Some(ui::outline(t, "safe-code", "Show").on_press(move |s: &mut App, tx: &mut Tx| open(s, Step::Code { public: own, of: None }, tx)))))
}
