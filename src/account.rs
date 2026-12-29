//! The account: signing in, Plus, storage and devices. And the words at the foot of the sidebar that say whether
//! everything is on the server too.

use rune::{Color, El, Icon, Key, TextEdit, Tx, col, el, icon, row, text, text_input};
use rune_json::{Value, json};

use crate::app::App;
use crate::over::{self, Over};
use crate::popup::{self, At, Menu};
use crate::sync::http::Fail;
use crate::sync::line::{Now, Trouble};
use crate::sync::wire::{self, Me, Role};
use crate::theme::{self, Theme};
use crate::{icons, logos, people, sync, ui, when};

pub const PRICE: &str = "$5 a month + VAT";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    #[default]
    Email,
    Code,
    Name,
    Home,
    Delete,
}

pub struct Account {
    pub step: Step,
    /// The address, the code or the name, whichever is asked for.
    pub edit: TextEdit,
    pub email: String,
    /// Something was asked and isn't answered yet.
    pub busy: bool,
    pub wrong: Option<String>,
    /// They went to pay in the browser.
    pub paying: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Device {
    pub id: i64,
    pub name: String,
    pub seen: i64,
    pub this: bool,
}

impl Account {
    pub fn at(step: Step, words: &str) -> Account {
        Account { step, edit: ui::typing(words), email: String::new(), busy: false, wrong: None, paying: false }
    }
}

pub fn open(s: &mut App, tx: &mut Tx) {
    let field = if s.me().is_none() { Some("account-field") } else { None };
    over::open(s, Over::Account(Box::new(Account::at(if s.me().is_some() { Step::Home } else { Step::Email }, ""))), field, tx);
    if s.me().is_some() {
        look(s);
    }
}

fn at(s: &mut App) -> Option<&mut Account> {
    match &mut s.over { Some(Over::Account(a)) => Some(a), _ => None }
}

/// Asks the server, and shows what went wrong in the window if something did.
fn ask(s: &mut App, method: &'static str, path: String, body: Option<Value>, then: impl FnOnce(&mut App, Value, &mut Tx) + Send + 'static) {
    if let Some(a) = at(s) {
        (a.busy, a.wrong) = (true, None);
    }
    s.call(method, path, body, move |s, r, tx| {
        if let Some(a) = at(s) {
            a.busy = false;
        }
        match r {
            Ok(v) => then(s, v, tx),
            Err(f) => fail(s, &f, tx),
        }
    });
}

fn fail(s: &mut App, f: &Fail, tx: &mut Tx) {
    match at(s) {
        Some(a) => {
            a.wrong = Some(f.words.clone());
            // The next digit begins a new code.
            if a.step == Step::Code {
                (a.edit.anchor, a.edit.focus) = (0, a.edit.text.len());
            }
        }
        None => s.say(f.words.clone(), None, tx),
    }
}

/// The devices that are signed in.
fn look(s: &mut App) {
    if s.sync.devices.is_empty() {
        // So that the window doesn't grow under somebody's hand in a moment.
        s.sync.devices = vec![Device { name: this_device(), this: true, ..Device::default() }];
    }
    s.call("GET", "/devices".into(), None, |s, r, _| if let Ok(v) = r {
        s.sync.devices = v.as_array().unwrap_or_default().iter().map(|d| Device { id: wire::id(d, "id"), name: wire::text(d, "name"), seen: wire::num(d, "seen"), this: wire::yes(d, "this") }).collect();
    });
}

/// What this computer is called, for the list of devices.
pub(crate) fn this_device() -> String {
    static NAME: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    NAME.get_or_init(ask_name).clone()
}

fn ask_name() -> String {
    let own = if cfg!(target_os = "macos") {
        std::process::Command::new("scutil").args(["--get", "ComputerName"]).output().ok().and_then(|o| String::from_utf8(o.stdout).ok())
    } else if cfg!(windows) {
        std::env::var("COMPUTERNAME").ok()
    } else if cfg!(target_os = "android") {
        // "Pixel 10 Pro XL"
        std::process::Command::new("getprop").arg("ro.product.model").output().ok().and_then(|o| String::from_utf8(o.stdout).ok())
    } else {
        std::fs::read_to_string("/proc/sys/kernel/hostname").ok()
    };
    let own = own.map(|n| n.trim().to_owned()).filter(|n| !n.is_empty() && n != "localhost");
    own.unwrap_or_else(|| if cfg!(target_os = "macos") { "Mac" } else if cfg!(windows) { "Windows" } else if cfg!(target_os = "android") { "Android" } else { "Linux" }.into())
}

fn go(s: &mut App, tx: &mut Tx) {
    let Some(a) = at(s) else { return };
    if a.busy {
        return;
    }
    let words = a.edit.text.trim().to_owned();
    match a.step {
        Step::Email => {
            let whole = words.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !b.ends_with('.')) && !words.contains(char::is_whitespace);
            if !whole {
                a.wrong = Some("Type your whole email address".into());
                return;
            }
            a.email = words;
            send_code(s);
        }
        Step::Code => {
            let code: String = words.chars().filter(char::is_ascii_digit).collect();
            if code.len() != 6 {
                a.wrong = Some("The code has six digits".into());
                return;
            }
            let body = json!({ "email": a.email.as_str(), "code": code, "device": this_device() });
            ask(s, "POST", "/devices".into(), Some(body), |s, v, tx| entered(s, &v, tx));
        }
        Step::Name => {
            if words.is_empty() {
                a.wrong = Some("Type a name".into());
                return;
            }
            ask(s, "PATCH", "/me".into(), Some(json!({ "name": words })), |s, _, _| home(s));
        }
        Step::Delete => {
            ask(s, "DELETE", "/me".into(), Some(json!({ "email": words })), |s, _, tx| {
                sync::sign_out(s);
                over::close(s, tx);
                s.say("Your account is deleted. Your notes are still on this device", None, tx);
            });
        }
        Step::Home => {}
    }
    let _ = tx;
}

fn send_code(s: &mut App) {
    let Some(a) = at(s) else { return };
    let body = json!({ "email": a.email.as_str() });
    ask(s, "POST", "/codes".into(), Some(body), |s, _, tx| {
        if let Some(a) = at(s) {
            (a.step, a.edit) = (Step::Code, ui::typing(""));
            tx.focus_when_shown("account-field", false);
        }
    });
}

fn entered(s: &mut App, v: &Value, tx: &mut Tx) {
    let me = v.get("me").and_then(|m| rune_json::to_string(m).ok()).unwrap_or_default();
    sync::sign_in(s, &me, &wire::text(v, "token"));
    let named = s.me().is_some_and(|m| m.email.split('@').next() != Some(m.name.as_str()));
    if named || at(s).is_none() {
        return home(s);
    }
    let name = s.me().map(|m| m.name.clone()).unwrap_or_default();
    if let Some(a) = at(s) {
        // The first time. Others see something better than the start of an address then.
        let mut start = name.split(['.', '_', '-', '+']).next().unwrap_or_default().to_owned();
        if let Some(c) = start.get_mut(..1) {
            c.make_ascii_uppercase();
        }
        (a.step, a.edit) = (Step::Name, ui::typing(&start));
        tx.focus_when_shown("account-field", false);
    }
}

fn home(s: &mut App) {
    // On a new device there is nothing to set, only notes to wait for.
    if s.first() && s.me().is_some_and(|m| m.plus) {
        s.over = None;
        return;
    }
    if let Some(a) = at(s) {
        a.step = Step::Home;
    }
    look(s);
}

/// To the page where they pay, or change how. It is opened in the browser, where Polar takes the card.
pub fn pay(s: &mut App, _: &mut Tx) {
    ask(s, "POST", "/pay".into(), Some(json!({})), |s, v, tx| {
        let url = wire::text(&v, "url");
        if !url.starts_with("https://") && !url.starts_with("http://127.0.0.1:") {
            return fail(s, &Fail { code: 0, words: "The page to pay on couldn\u{2019}t be opened. Try again".into() }, tx);
        }
        let new = s.me().is_some_and(|m| !m.plus);
        if let Some(a) = at(s) {
            a.paying = new;
        }
        s.sync.look_paid = new.then(|| tx.clock() + 5.0);
        if tx.open_url_redacted(&url).is_err() {
            fail(s, &Fail { code: 0, words: "Your browser couldn\u{2019}t be opened".into() }, tx);
        }
    });
}

fn check(s: &mut App, _: &mut Tx) {
    ask(s, "POST", "/pay/check".into(), None, |s, _, _| {
        if let Some(a) = at(s).filter(|a| a.paying) {
            a.wrong = Some("Nothing has arrived yet. It can take a minute".into());
        }
    });
}

/// Plus arrived, or ended.
pub(crate) fn changed(s: &mut App, was: Option<&Me>, tx: &mut Tx) {
    let Some(now) = s.me().map(|m| m.plus) else { return };
    let before = was.is_none_or(|m| m.plus);
    if now && !before {
        s.sync.look_paid = None;
        if let Some(a) = at(s) {
            (a.paying, a.wrong) = (false, None);
        }
        s.say("You have Plus. Your notes are syncing", None, tx);
    }
}

pub(crate) fn poll(s: &mut App, clock: f64, tx: &mut Tx) {
    // The news of a payment comes by itself. This is for when it got lost on the way.
    if let Some(when) = s.sync.look_paid {
        let shown = at(s).is_some_and(|a| a.paying);
        if !shown {
            s.sync.look_paid = None;
        } else if clock + 1e-4 >= when {
            s.sync.look_paid = Some(clock + 8.0);
            tx.wake_at(clock + 8.0);
            s.call("POST", "/pay/check".into(), None, |_, _, _| {});
        } else {
            tx.wake_at(when);
        }
    }
}

fn leave(s: &mut App, tx: &mut Tx) {
    // The server hears it when it can. This device forgets the secret either way.
    s.call("DELETE", "/devices/this".into(), None, |_, _, _| {});
    let left = s.sync.left;
    sync::sign_out(s);
    over::close(s, tx);
    let words = match left {
        0 => "Signed out. Your notes are still on this device".to_owned(),
        1 => "Signed out. One change was not synced yet and is only on this device".into(),
        n => format!("Signed out. {n} changes were not synced yet and are only on this device"),
    };
    s.say(words, None, tx);
}

fn leave_other(s: &mut App, id: i64) {
    ask(s, "DELETE", format!("/devices/{id}"), None, move |s, _, _| s.sync.devices.retain(|d| d.id != id));
}

fn rename(s: &mut App, tx: &mut Tx) {
    let name = s.me().map(|m| m.name.clone()).unwrap_or_default();
    if let Some(a) = at(s) {
        (a.step, a.edit, a.wrong) = (Step::Name, ui::typing(&name), None);
        tx.focus_when_shown("account-field", false);
    }
}

// What the foot of the sidebar says.

/// How it is with syncing, in a word or two and in a sentence.
pub struct State {
    pub icon: Option<&'static Icon>,
    pub words: &'static str,
    pub long: String,
    pub wrong: bool,
}

pub fn state(s: &App) -> State {
    let say = |icon: Option<&'static Icon>, words, long: &str, wrong| State { icon, words, long: long.into(), wrong };
    if s.trouble.is_some() {
        return say(Some(&icons::STOP), "Not saved yet", "Sandstone keeps trying by itself.", true);
    }
    let Some(me) = s.me() else {
        let long = if s.can_sync() { "Sign in to have your notes on every device, and to share them." } else { "Every note is on this device, and nowhere else." };
        return say(Some(&icons::CHECK), "Saved", long, false);
    };
    match &s.sync.trouble {
        Some(Trouble::Full) => return say(Some(&icons::STOP), "Storage is full", "New pictures and notes stay on this device until there is room. Nothing is lost. Remove large files to make some.", true),
        Some(Trouble::Old) => return say(Some(&icons::RENEW), "Update to sync", "This Sandstone is too old to sync. Everything you write stays on this device, and syncs once it is updated.", true),
        Some(Trouble::Other(why)) if s.sync.now == Now::Here => return say(Some(&icons::STOP), "Not all synced", &format!("{why}. It stays on this device."), true),
        _ => {}
    }
    if !me.plus && me.spaces.iter().all(|x| !x.open || x.personal && x.role == Role::Owner) {
        // Nothing is wrong with notes that stay on one device. Only who had Plus has to hear that something stopped.
        return if me.until > 0 { say(Some(&icons::DASH), "Not syncing", "Your Plus has ended. Your notes are still here, and what you change stays on this device.", false) }
            else { say(Some(&icons::CHECK), "Saved", "Your notes are safe here, and you can use every app for free.", false) };
    }
    match s.sync.now {
        Now::Offline | Now::Connecting if s.sync.away => say(Some(&icons::NET), "Offline", "Keep writing. Everything is on this device and will sync when you are back.", false),
        Now::Catching if s.notes.len() < 5 => say(Some(&icons::RENEW), "Getting your notes", "They come in one after another. You can read and write meanwhile.", false),
        Now::Catching | Now::Connecting | Now::Offline => say(Some(&icons::RENEW), "Syncing", "Hearing what changed on your other devices.", false),
        Now::Here if s.sync.late => say(Some(&icons::RENEW), "Syncing", "Sending what you wrote.", false),
        Now::Here => say(Some(&icons::CHECK), "Synced", "Every note is on this device, with a copy in sync.", false),
    }
}

/// There is little room beside the bell.
fn short(words: &'static str) -> &'static str {
    match words {
        "Getting your notes" => "Syncing",
        "Storage is full" => "Full",
        "Update to sync" => "Update",
        "Not saved yet" => "Not saved",
        "Not all synced" => "Not synced",
        "Not syncing" => "Sync is off",
        w => w,
    }
}

/// At the bottom of the sidebar.
pub fn foot(s: &App, t: Theme) -> El {
    let st = state(s);
    let on = matches!(s.menu, Some(Menu::Sync { .. }));
    row().key("sync-state").h(30.0).ml(-8.0).px(8.0).gap(8.0).min_w(0.0).shrink().items_center().radius(8.0).fill(if on { t.chosen } else { Color::TRANSPARENT }).hover_fill(if on { t.chosen } else { t.wash })
        .role("button").label(st.words).expanded(on).focusable(true).focus_ring(2.0, -2.0, t.ink)
        .on_press(|s: &mut App, tx: &mut Tx| popup::open(s, Menu::Sync { at: At::Key("sync-state".into()) }, tx))
        .children(st.icon.map(|i| icon(i, 14.0).color(if st.wrong { t.red } else { t.soft })))
        .child(text(short(st.words)).font(theme::UI_SMALL).color(if st.wrong { t.ink } else { t.soft }).min_w(0.0).truncate())
}

pub fn size(n: i64) -> String {
    let n = n.max(0) as f64;
    match n {
        n if n < 1e6 => "0 GB".into(),
        n if n < 1e8 => format!("{:.0} MB", n / 1e6),
        n if n < 9.95e9 => format!("{:.1} GB", n / 1e9),
        n => format!("{:.0} GB", n / 1e9),
    }
}

/// How much of the storage is used, as a bar.
fn storage(t: Theme, me: &Me, w: f32) -> El {
    let part = if me.quota > 0 { (me.bytes as f32 / me.quota as f32).clamp(0.0, 1.0) } else { 0.0 };
    let color = if part > 0.9 { t.red } else { t.ink };
    let words = format!("{} of {}", size(me.bytes), size(me.quota));
    col().w_full().gap(7.0)
        .child(el().w(w).h(6.0).radius(3.0).fill(t.line).role("progressbar").label(format!("Storage, {words}"))
            .child(el().h(6.0).radius(3.0).w(if me.bytes > 0 { (w * part).max(6.0) } else { 0.0 }).fill(color)))
        .child(text(if part > 0.9 && w > 300.0 { format!("{words}. Remove large files to make room") } else { words }).font(theme::UI_SMALL).color(t.soft).w_full().wrap())
}

pub fn menu(s: &App, t: Theme) -> El {
    let way = s.me().filter(|m| !m.plus && s.sync.trouble != Some(Trouble::Old)).map(|_| {
        el().key("m-account").h(if t.phone { 44.0 } else { 28.0 }).px(8.0).mr(-8.0).radius(7.0).center().hover_fill(t.wash).press_fill(t.chosen).role("button").label("Account").focusable(true).focus_ring(2.0, 0.0, t.ink)
            .on_press(|s: &mut App, tx: &mut Tx| { popup::close(s, tx); open(s, tx) }).child(text("Account").font(theme::UI_SMALL).color(t.ink))
    });
    // Whoever reports a bug says which version it is.
    kept(s, t).child(row().w_full().min_h(28.0).items_center()
        .child(text(format!("Sandstone {}", crate::update::VERSION)).key("m-version").font(theme::UI_SMALL).color(t.soft).grow(1.0).min_w(0.0)).children(way))
}

/// What the plan is good for, for somebody who has an account and no plan.
fn offer(t: Theme) -> El {
    let gets: [(&'static Icon, &str); 3] = [(&icons::RENEW, "The same notes on all your devices"), (&icons::PEOPLE, "Share, and write together"), (&icons::PIC, "10 GB for pictures and files")];
    col().w_full().px(14.0).pt(14.0).pb(14.0).radius(12.0).fill(t.wash)
        .child(row().w_full().gap(11.0).items_center()
            .child(el().size(36.0, 36.0).radius(9.0).center().fill(Color::srgb(0xF7561A)).child(icon(&icons::ARCH, 19.0).color(Color::WHITE)))
            .child(col().grow(1.0).min_w(0.0).child(text("Sandstone Plus").font(theme::UI_PART_SMALL).color(t.ink)).child(text(PRICE).font(theme::UI_SMALL).color(t.soft))))
        .child(col().w_full().pt(13.0).gap(8.0).children(gets.map(|(i, g)| row().w_full().gap(10.0).items_center().child(icon(i, 15.0).color(t.soft)).child(text(g).font(theme::UI).color(t.ink).grow(1.0).min_w(0.0).wrap()))))
        .child(ui::primary(t, "m-plus", "Get Plus").w_full().h(38.0).mt(15.0).on_press(|s: &mut App, tx: &mut Tx| {
            // The window says how it goes on while they pay in the browser.
            popup::close(s, tx);
            open(s, tx);
            pay(s, tx);
        }))
}

fn kept(s: &App, t: Theme) -> El {
    let st = state(s);
    let title = match st.words {
        "Saved" => "Saved on this device",
        "Synced" => "All saved",
        "Offline" => "You are offline",
        w => w,
    };
    let me = s.me();
    let tile = st.icon.map(|i| el().size(34.0, 34.0).radius(10.0).center().fill(if st.wrong { t.red.alpha(0.14) } else { t.wash }).child(icon(i, 17.0).color(if st.wrong { t.red } else { t.ink })));
    let body = popup::list(t, title).w(320.0).px(16.0).pt(16.0).pb(10.0).gap(12.0)
        .child(row().w_full().gap(12.0).items_start().children(tile).child(col().grow(1.0).min_w(0.0).gap(2.0)
            .child(text(title).font(theme::UI_PART_SMALL).color(t.ink).w_full().wrap())
            .child(text(s.trouble.clone().unwrap_or(st.long)).font(theme::UI).color(t.soft).w_full().wrap())));
    if !s.can_sync() {
        return body.child(crate::count::way(t));
    }
    let to = |key: &'static str, name: &str, main: bool| {
        let b = if main { ui::primary(t, key, name) } else { ui::outline(t, key, name) };
        b.w_full().on_press(|s: &mut App, tx: &mut Tx| {
            popup::close(s, tx);
            open(s, tx);
        })
    };
    if s.sync.trouble == Some(Trouble::Old) {
        return body.child(ui::primary(t, "m-update", "Look for the new version").w_full().on_press(|s: &mut App, tx: &mut Tx| {
            popup::close(s, tx);
            crate::update::look(s, tx);
        }));
    }
    match me {
        None => body.child(to("m-account", "Sign in", true)),
        Some(me) => {
            if !me.plus {
                return body.child(offer(t));
            }
            body.child(storage(t, me, if t.phone { s.window.get().0 - 44.0 } else { 286.0 })).child(to("m-account", "Account", false))
        }
    }
}

// The window.

/// The window of a step, and how far its page is from the edges.
const WIDE: f32 = 440.0;
const SIDE: f32 = 32.0;
/// Between two boxes of the code.
const GAP: f32 = 8.0;

fn field(s: &App, a: &Account, t: Theme, hint: &str) -> El {
    let code = a.step == Step::Code;
    let look = if code { theme::CODE_BIG } else { theme::UI_FIND };
    let input = |look| text_input(&a.edit, look).key("account-field").color(t.ink).single_line().label(hint.to_owned())
        .on_edit_opt(|s: &mut App| at(s).map(|a| &mut a.edit))
        .on_input_change(|s: &mut App, tx| {
            let Some(a) = at(s) else { return };
            a.wrong = None;
            if a.step == Step::Code {
                only_digits(&mut a.edit);
                // All six are there, by hand or pasted, so nobody has to press anything.
                if a.edit.text.len() == 6 {
                    go(s, tx);
                }
            }
        })
        .on_submit(go);
    if !code {
        let f = input(look).grow(1.0).min_w(0.0).h_full().align_y(rune::Align::Center).caret(t.accent, t.selection).placeholder(hint.to_owned(), t.soft);
        return row().w_full().h(46.0).px(14.0).items_center().radius(10.0).border(1.5, if a.wrong.is_some() { t.red } else { t.soft }).child(f);
    }
    // One field over six boxes, with its letters so far apart that each stands in the middle of a box. So pasting,
    // selecting and reading aloud work as in any other field.
    let page = WIDE.min(s.window.get().0 - if t.phone { 24.0 } else { 40.0 }) - 2.0 * SIDE;
    let (wide, high) = (((page - 5.0 * GAP) / 6.0).floor(), 58.0);
    let letter = look.size * 0.6;
    let (from, to) = (a.edit.anchor.min(a.edit.focus), a.edit.anchor.max(a.edit.focus));
    let boxes = (0..6).map(|i| {
        let here = if from == to { i == to.min(5) } else { (from..to).contains(&i) };
        let edge = if a.wrong.is_some() { t.red } else if here && !a.busy { t.ink } else { t.line.mix(t.soft, 0.5) };
        el().w(wide).h(high).radius(10.0).border(if here { 2.0 } else { 1.5 }, edge).fill(if from != to && here { t.selection } else { Color::TRANSPARENT })
    });
    // Behind the last digit there is no box to write in.
    let caret = if from == to && to < 6 { t.accent } else { Color::TRANSPARENT };
    let f = input(look.tracking(wide + GAP - letter)).max_len(40).caret(caret, Color::TRANSPARENT).w(6.0 * (wide + GAP) + 24.0);
    let all = 6.0 * wide + 5.0 * GAP;
    row().w_full().justify_center().child(el().w(all).h(high)
        .child(row().w(all).gap(GAP).children(boxes.collect::<Vec<_>>()))
        .child(row().absolute((wide - letter) / 2.0, 0.0).h(high).items_center().child(f)))
}

/// Leaves six digits of what was typed or pasted. Typing in the middle writes over what is there.
fn only_digits(e: &mut TextEdit) {
    let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
    let (mut before, mut after) = (digits(&e.text[..e.focus]), digits(&e.text[e.focus..]));
    // Of what was put behind other digits, the end is what they meant.
    before.drain(..before.len().saturating_sub(6));
    let over = (before.len() + after.len()).saturating_sub(6);
    after.drain(..over);
    let at = before.len();
    let now = before + &after;
    if now != e.text.as_str() {
        *e = TextEdit::new(now);
        (e.anchor, e.focus, e.focused) = (at, at, true);
    }
}

fn wrong(a: &Account, t: Theme) -> Option<El> {
    a.wrong.clone().map(|w| text(w).font(theme::UI).color(t.red).w_full().wrap().align(rune::Align::Center).pt(10.0).role("alert"))
}

fn said(t: Theme, words: impl Into<String>) -> El {
    text(words.into()).font(theme::UI_LINE).color(t.soft).w_full().wrap().pt(8.0)
}

/// A step with one thing to type: its title, what it is for, the field and the button.
fn step(s: &App, a: &Account, t: Theme, title: &str, words: String, hint: &str, button: &str, more: Option<El>) -> El {
    col().w_full().px(SIDE).pt(34.0).pb(28.0).items_center()
        .child(icon(&logos::SANDSTONE, 44.0))
        .child(text(title.to_owned()).font(theme::UI_PAGE).color(t.ink).pt(18.0).w_full().wrap().align(rune::Align::Center))
        .child(said(t, words).align(rune::Align::Center))
        .child(el().w_full().pt(20.0).child(field(s, a, t, hint)))
        .children(wrong(a, t))
        .child(ui::primary(t, "account-go", if a.busy { "One moment" } else { button }).w_full().h(42.0).mt(14.0).opacity(if a.busy { 0.6 } else { 1.0 }).on_press(go))
        .children(more)
}

pub fn view(s: &App, a: &Account, t: Theme, win: (f32, f32)) -> El {
    let quiet = |key: &'static str, name: &'static str| ui::plain(t, key, name).mt(8.0).w_full();
    let (wide, name, body) = match a.step {
        Step::Email => {
            let here = s.notes.iter().filter(|h| h.trashed.is_none()).count();
            let words = match here {
                0 => "We send a code to your address. There is no password. New here? This makes your account.".to_owned(),
                1 => "We send a code to your address. There is no password. The note on this device comes with you.".into(),
                n => format!("We send a code to your address. There is no password. The {} notes on this device come with you.", crate::side::thousands(n)),
            };
            (WIDE, "Sign in", step(s, a, t, "Sign in to Sandstone", words, "you@example.com", "Continue", None))
        }
        Step::Code => {
            let again = quiet("account-again", "Send a new code").on_press(|s: &mut App, _: &mut Tx| send_code(s));
            let other = quiet("account-other", "Use another address").mt(0.0).on_press(|s: &mut App, tx: &mut Tx| if let Some(a) = at(s) {
                (a.step, a.wrong, a.edit) = (Step::Email, None, ui::typing(&a.email.clone()));
                tx.focus_when_shown("account-field", false);
            });
            let words = format!("We sent six digits to {}.\nThey work for 15 minutes.", a.email);
            (WIDE, "Type the code", step(s, a, t, "Look in your email", words, "Six digits", "Sign in", Some(col().w_full().child(again).child(other))))
        }
        Step::Name => (WIDE, "Your name", step(s, a, t, "What is your name?", "Others see it when you share something with them, and beside your comments.".into(), "Name", "Save", None)),
        Step::Delete => {
            let back = quiet("account-back", "Keep my account").on_press(|s: &mut App, _: &mut Tx| if let Some(a) = at(s) { (a.step, a.wrong) = (Step::Home, None) });
            let words = "Your notes are removed from our server and from your other devices. They stay on this device. This can\u{2019}t be undone, so type your address first.";
            (WIDE, "Delete account", step(s, a, t, "Delete your account?", words.into(), "you@example.com", "Delete account", Some(back)))
        }
        Step::Home => (560.0, "Account", settings(s, a, t)),
    };
    ui::window_around(t, win, wide, name, body)
        .on_key(|s: &mut App, ev, tx| {
            if ev.key == Key::Enter && at(s).is_some_and(|a| a.step != Step::Home) && !tx.text_focused() {
                go(s, tx);
                return true;
            }
            false
        })
}

fn part(t: Theme, name: &str) -> El {
    text(name.to_owned()).font(theme::UI_LABEL).color(t.soft).pt(26.0).pb(8.0)
}

fn settings(s: &App, a: &Account, t: Theme) -> El {
    let Some(me) = s.me() else { return el() };
    let rename = || ui::outline(t, "account-name", "Change name").on_press(rename);
    let who = row().w_full().gap(14.0).items_center().pr(36.0)
        .child(people::mark(s, me.id, 44.0))
        .child(col().grow(1.0).min_w(0.0)
            .child(text(me.name.clone()).font(theme::UI_TITLE).color(t.ink).truncate())
            .child(text(me.email.clone()).font(theme::UI).color(t.soft).truncate()))
        .children((!t.phone).then(rename));
    let devices = s.sync.devices.iter().map(|d| {
        let (id, now) = (d.id, when::now());
        let seen = if d.this { "This device".to_owned() } else { match when::group(d.seen, now, s.offset) { "Today" => "Used today".into(), "Yesterday" => "Used yesterday".into(), _ => format!("Last used {}", when::short(d.seen, now, s.offset)) } };
        row().w_full().min_h(40.0).gap(10.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.hair)
            .child(text(d.name.clone()).font(theme::UI).color(t.ink).shrink().min_w(0.0).truncate())
            .child(text(seen).font(theme::UI_SMALL).color(t.soft).grow(1.0).min_w(0.0).truncate())
            .children((!d.this).then(|| ui::plain(t, format!("device{id:x}"), "Sign out").on_press(move |s: &mut App, _: &mut Tx| leave_other(s, id))))
    });
    col().w_full().px(30.0).pt(30.0).pb(28.0)
        .child(who).children(t.phone.then(|| row().pt(12.0).pl(58.0).child(rename()))).children(wrong(a, t))
        .children((!me.invites.is_empty()).then(|| col().w_full().child(part(t, "Invitations")).child(crate::share::invites(s, t, false))))
        .child(part(t, "Plus")).child(plus(s, a, me, t))
        .children(me.plus.then(|| col().w_full().child(part(t, "Storage")).child(storage(t, me, if t.phone { s.window.get().0 - 24.0 - 56.0 } else { 500.0 }))))
        .children((!s.sync.devices.is_empty()).then(|| col().w_full().child(part(t, "Devices")).children(devices)))
        .child(row().w_full().pt(28.0).gap(8.0)
            .child(ui::outline(t, "account-out", "Sign out").on_press(leave))
            .child(el().grow(1.0))
            .child(ui::plain(t, "account-delete", "Delete account").on_press(|s: &mut App, tx: &mut Tx| if let Some(a) = at(s) {
                (a.step, a.edit, a.wrong) = (Step::Delete, ui::typing(""), None);
                tx.focus_when_shown("account-field", false);
            })))
}

fn plus(s: &App, a: &Account, me: &Me, t: Theme) -> El {
    let today = when::today(s.offset);
    let day = |at: i64| when::day_words((at + s.offset).div_euclid(86_400), today);
    if me.plus {
        let words = if me.ends > 0 { format!("Ends {}. Your notes stay on your devices.", day(me.ends)) } else { format!("{PRICE}. The next payment is {}.", day(me.until)) };
        return row().w_full().gap(14.0).items_center()
            .child(col().grow(1.0).min_w(0.0).child(text("You have Plus").font(theme::UI_STRONG).color(t.ink)).child(text(words).font(theme::UI).color(t.soft).w_full().wrap()))
            .child(ui::outline(t, "account-manage", if me.ends > 0 { "Keep Plus" } else { "Manage" }).on_press(pay));
    }
    if a.paying {
        return col().w_full().px(18.0).py(16.0).radius(12.0).fill(t.wash)
            .child(text("Finish in your browser").font(theme::UI_PART_SMALL).color(t.ink))
            .child(text("Syncing starts by itself as soon as the payment has arrived.").font(theme::UI).color(t.soft).w_full().wrap().pt(4.0))
            .child(row().w_full().flex_wrap().pt(12.0).gap(6.0).child(ui::outline(t, "account-check", "Check again").on_press(check)).child(ui::plain(t, "account-repay", "Open the page again").on_press(pay)));
    }
    let gets = ["Your notes on all your devices, always the same", "Share notes, folders and whole spaces", "Write in the same note at the same time", "10 GB for pictures and files"];
    col().w_full().px(18.0).py(18.0).radius(12.0).border(1.0, t.line)
        .child(row().w_full().items_center().child(text("Plus").font(theme::UI_PART).color(t.ink).grow(1.0)).child(text(PRICE).font(theme::UI_ON).color(t.ink)))
        .child(col().w_full().pt(12.0).gap(7.0).children(gets.map(|g| row().w_full().gap(10.0).items_center().child(icon(&icons::CHECK, 15.0).color(t.soft)).child(text(g).font(theme::UI).color(t.ink).grow(1.0).min_w(0.0).wrap()))))
        .child(ui::primary(t, "account-pay", if a.busy { "One moment" } else { "Get Plus" }).w_full().h(40.0).mt(16.0).on_press(pay))
        // Right after signing in this is all somebody sees, and it must not look as if they had to pay.
        .child(ui::plain(t, "account-free", "Continue for free").w_full().h(40.0).mt(6.0).on_press(over::close))
        .child(text("You pay on the web, and stop whenever you like. Without Plus everything keeps working on this device.").font(theme::UI_SMALL).color(t.soft).w_full().wrap().pt(10.0))
}
