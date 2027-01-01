//! The window that lets in an agent that isn't on this computer: a key for one on a server, shown once, and the
//! address for one on the web.

use rune::{El, TextEdit, Tx, col, el, icon, row, text};
use rune_json::{Value, json};

use super::{KNOWN, Tab, far, known, view};
use crate::app::App;
use crate::over::{self, Over};
use crate::sync::http::Fail;
use crate::sync::wire;
use crate::theme::{self, Theme};
use crate::{account, icons, lock, logos, ui};

pub const INSTALL: &str = "curl -fsSL https://usesandstone.com/install.sh | sh";

#[derive(Debug, PartialEq)]
pub enum Step {
    /// It needs a name.
    Name,
    /// The key, which nobody can see again.
    Made { name: String, key: String },
    /// The address for claude.ai and ChatGPT.
    Web,
}

pub struct Key {
    pub step: Step,
    pub edit: TextEdit,
    pub wrong: Option<String>,
    pub busy: bool,
}

impl Key {
    pub fn at(step: Step) -> Key {
        let edit = if step == Step::Name { ui::typing("") } else { TextEdit::new("") };
        Key { step, edit, wrong: None, busy: false }
    }
}

fn at(s: &mut App) -> Option<&mut Key> {
    match &mut s.over {
        Some(Over::Key(k)) => Some(k),
        _ => None,
    }
}

pub fn open(s: &mut App, step: Step, tx: &mut Tx) {
    let field = (step == Step::Name && s.me().is_some_and(|m| m.covered())).then_some("key-name");
    over::open(s, Over::Key(Box::new(Key::at(step))), field, tx);
}

/// Everything a program needs to be this agent: the word it signs in with, and after a dot what the server never hears of. That is its
/// own secret, and the public key of its person, so that nobody else can tell it what to do or read what it says.
pub fn whole(word: &str, secret: &lock::Key, person: &lock::Public) -> String {
    let more: String = secret.bytes().iter().chain(&person.0).map(|b| format!("{b:02x}")).collect();
    format!("{word}.{more}")
}

/// The other way round.
pub fn parts(key: &str) -> (&str, Option<(lock::Key, lock::Public)>) {
    let Some((word, more)) = key.split_once('.') else { return (key, None) };
    let b: Option<Vec<u8>> = (0..more.len() / 2).map(|i| u8::from_str_radix(more.get(i * 2..i * 2 + 2)?, 16).ok()).collect();
    let both = b.filter(|b| b.len() == 64).and_then(|b| Some((lock::Key::from(&b[..32])?, lock::Public::from(&b[32..])?)));
    (word, both)
}

/// Makes an agent, or another key for the one with this number. Gives its number and its key.
pub fn hire(s: &mut App, name: &str, item: Option<i64>, then: impl FnOnce(&mut App, Result<(i64, String), Fail>, &mut Tx) + Send + 'static) {
    let own = lock::Key::new();
    let public = lock::Pair::of(&own).public;
    let shown = rune_base64::STANDARD.encode(&public.0);
    let (path, body) = match item {
        Some(id) => (format!("/agents/{id}/key"), json!({ "public": shown })),
        None => {
            // Its logo, when the name says whose it is.
            let kind = known(name).0;
            let kind = if KNOWN.iter().any(|x| x.0 == kind) { kind } else { "mcp".into() };
            ("/agents".into(), json!({ "name": name, "kind": kind.as_str(), "public": shown, "lets": Value::Array(Vec::new()) }))
        }
    };
    s.call("POST", path, Some(body), move |s, r, tx| {
        let r = r.and_then(|v| {
            let id = wire::id(&v, "id");
            s.with_keys(move |db, me| crate::sync::keys::hire(db, me, id, &public));
            let person = s.me().and_then(|m| m.public).filter(|_| !s.sync.held.dark).ok_or(Fail { code: 0, words: "This device has no key for your notes yet".into() })?;
            Ok((id, whole(&wire::text(&v, "key"), &own, &person)))
        });
        then(s, r, tx);
    });
}

fn done(s: &mut App, name: String, r: Result<(i64, String), Fail>, tx: &mut Tx) {
    let Some(k) = at(s) else { return };
    k.busy = false;
    match r {
        Ok((_, key)) => k.step = Step::Made { name, key },
        Err(e) => {
            k.wrong = Some(e.words);
            over::again("key-name", tx);
        }
    }
}

fn make(s: &mut App, tx: &mut Tx) {
    let Some(k) = at(s).filter(|k| !k.busy) else { return };
    let name = k.edit.text.trim().to_owned();
    if name.is_empty() {
        k.wrong = Some("Give it a name first, such as Build machine".into());
        return over::again("key-name", tx);
    }
    if s.me().is_none_or(|m| m.public.is_none()) || s.sync.held.dark {
        if let Some(k) = at(s) { k.wrong = Some("This device has no key for your notes yet".into()) }
        return;
    }
    let Some(k) = at(s) else { return };
    (k.busy, k.wrong) = (true, None);
    hire(s, &name.clone(), None, move |s, r, tx| done(s, name, r, tx));
}

/// Another key for one that has one. What signs in with the old one is out at once.
pub fn renew(s: &mut App, who: &str, tx: &mut Tx) {
    let Some((name, item)) = s.agents.get(who).and_then(|a| Some((a.name.clone(), a.there.as_ref()?.item))) else { return };
    hire(s, "", Some(item), move |s, r, tx| match r {
        Ok(_) => {
            open(s, Step::Name, tx);
            done(s, name, r, tx);
        }
        Err(e) => s.say(format!("There is no new key. {}", e.words), None, tx),
    });
    let _ = tx;
}

pub fn disconnect(s: &mut App, who: &str, tx: &mut Tx) {
    let Some((name, item)) = s.agents.get(who).and_then(|a| Some((a.name.clone(), a.there.as_ref()?.item))) else { return };
    s.call("DELETE", format!("/agents/{item}"), None, move |s, r, tx| match r {
        Ok(_) => {
            // The server says so too, a moment later.
            s.agents.others.iter_mut().filter(|a| a.id == far::id(item)).for_each(|a| a.on = false);
            s.with_keys(move |db, me| crate::sync::keys::dismiss(db, me, item));
            s.say(format!("{name} is disconnected, and its copy of your notes is removed"), None, tx);
        }
        Err(e) => s.say_for(format!("{name} is still connected. {}", e.words), None, 12.0, tx),
    });
    let _ = tx;
}

/// Connects Claude Code on that machine.
fn command(key: &str) -> String {
    format!("claude mcp add sandstone --env SANDSTONE_KEY={key} -- sandstone mcp")
}

/// Something to copy, as one line of code that wraps, and as it is shown when that is shorter.
fn code(t: Theme, key: &'static str, copy: String, shown: Option<String>) -> El {
    let words = shown.unwrap_or_else(|| copy.clone());
    row().w_full().pl(14.0).pr(8.0).py(8.0).gap(10.0).items_center().radius(10.0).fill(t.wash).border(1.0, t.hair)
        .child(if t.phone { text(words).font(theme::UI_CODE).color(t.ink).grow(1.0).min_w(0.0).truncate() } else { text(words).font(theme::UI_CODE).color(t.ink).grow(1.0).min_w(0.0).wrap() })
        .child(ui::outline(t, key, "Copy").on_press(move |s: &mut App, tx: &mut Tx| {
            tx.copy(copy.clone());
            s.say("Copied", None, tx);
        }))
}

pub fn window(s: &App, k: &Key, t: Theme, win: (f32, f32)) -> El {
    let said = |words: &str| text(words.to_owned()).font(theme::UI).color(t.soft).w_full().wrap();
    let part = |words: &str| ui::label(t, words.to_owned()).pt(18.0).pb(7.0);
    let end = |b: El| row().w_full().px(26.0).pt(14.0).pb(24.0).justify_end().child(b.h(36.0));
    let web = k.step == Step::Web;
    let kind = match &k.step { Step::Made { name, .. } => known(name).0, _ => "mcp".into() };
    let title = match &k.step {
        Step::Name => "An agent on a server".to_owned(),
        Step::Made { name, .. } => format!("The key for {name}"),
        Step::Web => "Claude and ChatGPT on the web".into(),
    };
    let top = row().gap(12.0).items_center().pb(18.0).child(view::badge(&kind, true, t)).child(row().gap(5.0).children((0..5).map(|_| crate::apps::dot(t.line, 4.0)))).child(icon(&logos::SANDSTONE, 44.0));
    let page = col().w_full().px(26.0).pt(26.0).pb(8.0).child(top).child(text(title.clone()).font(theme::UI_PAGE).color(t.ink).w_full().wrap().pb(6.0));
    let plus = s.me().is_some_and(|m| m.covered());
    let (page, go) = match &k.step {
        // It goes through the server, so it is part of what pays for that.
        Step::Name | Step::Web if !plus => {
            let words = if web { "They can read and change what you choose, also when your computer is off. " } else { "It can read and change what you choose, from any machine, also when your computer is off. " };
            let (words, go) = if s.me().is_some() { (format!("{words}This is part of Plus, {}.", account::PRICE), "Get Plus") } else { (format!("{words}This is part of Plus, {}. Sign in first.", account::PRICE), "Sign in") };
            (page.child(said(&words)), end(ui::primary(t, "key-plus", go).on_press(|s: &mut App, tx: &mut Tx| account::open(s, tx))))
        }
        Step::Name => (page.child(said("One that works on a server, a build machine or another computer. It gets a key, and sees nothing until you choose a space."))
            .child(part("What is it called?"))
            .child(row().w_full().h(t.tall(40.0)).px(12.0).items_center().radius(8.0).border(1.0, if k.wrong.is_some() { t.red } else if k.edit.focused { t.soft } else { t.line })
                .child(ui::input(&k.edit, "key-name", "Build machine", t).on_edit_opt(|s: &mut App| at(s).map(|k| &mut k.edit)).on_input_change(|s: &mut App, _| if let Some(k) = at(s) { k.wrong = None }).on_submit(make)))
            .children(k.wrong.clone().map(|w| text(w).font(theme::UI_SMALL).color(t.red).w_full().wrap().pt(8.0).role("alert"))),
            end(ui::primary(t, "key-make", "Make a key").opacity(if k.busy { 0.6 } else { 1.0 }).on_press(make))),
        Step::Made { key, .. } => (page.child(said("Copy it now, it isn\u{2019}t shown again. Whoever has it can do what you let this agent do, so keep it like a password."))
            .child(el().h(14.0)).child(code(t, "key-copy", key.clone(), None))
            .child(part("Put Sandstone on that machine")).child(code(t, "key-install", INSTALL.into(), None))
            .child(part("For Claude Code there")).child(code(t, "key-claude", command(key), Some(command(&format!("{}\u{2026}", key.chars().take(9).collect::<String>())))))
            .child(said("Any other agent starts \u{201c}sandstone mcp\u{201d} with SANDSTONE_KEY set. A script can use \u{201c}sandstone call\u{201d}.").pt(12.0)),
            end(ui::primary(t, "key-done", "Choose what it may do").on_press(|s: &mut App, tx: &mut Tx| {
                over::close(s, tx);
                super::open(s, Tab::Who, tx);
            }))),
        Step::Web => (page.child(said("Give them this address, and they ask you to sign in to Sandstone. They show up here, and see nothing until you choose a space."))
            .child(el().h(14.0)).child(code(t, "key-web", format!("{}/mcp", s.sync.place.clone().unwrap_or_default()), None))
            .child(part("In Claude")).child(said("Settings, Connectors, Add custom connector"))
            .child(part("In ChatGPT")).child(said("Settings, Apps, Create, with developer mode on")),
            end(ui::primary(t, "key-done", "Done").on_press(over::close))),
    };
    ui::window_with(t, win, 540.0, &title, page, Some(go))
}

/// A phone or a tablet, where no other program could use Sandstone.
pub const POCKET: bool = cfg!(any(target_os = "ios", target_os = "android"));

/// The two ways to let in one that is elsewhere, below those on this computer.
pub fn tiles(s: &App, t: Theme, w: f32) -> Option<El> {
    if !s.can_sync() {
        return None;
    }
    let small = w < 520.0;
    let one = |key: &'static str, i: &'static rune::Icon, name: &'static str, words: &'static str, step: fn() -> Step| {
        let r = row().key(key).min_h(68.0).px(14.0).py(12.0).gap(13.0).items_center().radius(10.0).border(1.0, t.line).hover_fill(t.wash)
            .role("button").label(name).focusable(true).focus_ring(2.0, 1.0, t.ink).on_press(move |s: &mut App, tx: &mut Tx| open(s, step(), tx))
            .child(el().w(24.0).center().child(icon(i, 20.0).color(t.ink)))
            .child(col().grow(1.0).min_w(0.0).child(text(name).font(theme::UI_ON).color(t.ink)).child(text(words).font(theme::UI_SMALL).color(t.soft).w_full().wrap()))
            .child(icon(&icons::CHEV, 16.0).color(t.soft));
        if small { r.w_full() } else { r.grow(1.0).flex_basis(0.0).min_w(0.0) }
    };
    let both = [
        one("far-server", &icons::SERVER, "On a server", "Another machine, a build or a script", || Step::Name),
        one("far-web", &icons::GLOBE, "On the web", "claude.ai and ChatGPT, also on your phone", || Step::Web),
    ];
    // Not every server lets them in.
    let both = both.into_iter().take(if s.me().is_none_or(|m| m.on_web) { 2 } else { 1 });
    let list = if small { col().w_full().gap(10.0).children(both) } else { row().w_full().gap(10.0).children(both) };
    Some(col().w_full().child(text(if POCKET { "Connect an agent" } else { "Not on this computer" }).font(theme::UI_PART).color(t.ink).pt(32.0).pb(12.0)).child(list))
}
