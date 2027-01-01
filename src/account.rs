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

/// What it is for this many people on one bill.
pub fn price_for(n: i64) -> String { format!("${} a month + VAT", n * 5) }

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
    /// The address being typed is one more of theirs, and doesn't sign them in.
    pub more: bool,
    /// The address whose choices are shown.
    pub open: Option<String>,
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
        Account { step, edit: ui::typing(words), email: String::new(), busy: false, wrong: None, paying: false, more: false, open: None }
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

/// They are typing their name for the first time.
pub(crate) fn naming(s: &App) -> bool { matches!(&s.over, Some(Over::Account(a)) if a.step == Step::Name) }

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

/// Where the address, the code or the name is typed.
const FIELD: &str = "account-field";

fn fail(s: &mut App, f: &Fail, tx: &mut Tx) {
    match at(s) {
        Some(a) => {
            a.wrong = Some(f.words.clone());
            // The next digit begins a new code.
            if a.step == Step::Code {
                (a.edit.anchor, a.edit.focus) = (0, a.edit.text.len());
            }
            if matches!(a.step, Step::Email | Step::Code | Step::Name | Step::Delete) { over::again(FIELD, tx) }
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
                return over::again(FIELD, tx);
            }
            a.email = words;
            let more = a.more;
            if more && theirs(s) {
                if let Some(a) = at(s) { a.wrong = Some("That is one of yours already".into()) }
                return over::again(FIELD, tx);
            }
            send_code(s);
        }
        Step::Code => {
            let code: String = words.chars().filter(char::is_ascii_digit).collect();
            if code.len() != 6 {
                a.wrong = Some("The code has six digits".into());
                return over::again(FIELD, tx);
            }
            if a.more {
                let email = a.email.trim().to_lowercase();
                return ask(s, "POST", "/emails".into(), Some(json!({ "email": email.as_str(), "code": code })), move |s, _, tx| added(s, &email, tx));
            }
            let body = json!({ "email": a.email.as_str(), "code": code, "device": this_device() });
            ask(s, "POST", "/devices".into(), Some(body), |s, v, tx| entered(s, &v, tx));
        }
        Step::Name => {
            if words.is_empty() {
                a.wrong = Some("Type a name".into());
                return over::again(FIELD, tx);
            }
            ask(s, "PATCH", "/me".into(), Some(json!({ "name": words })), |s, _, _| home(s));
        }
        Step::Delete => {
            ask(s, "DELETE", "/me".into(), Some(json!({ "email": words })), |s, _, tx| {
                sync::sign_out(s, true);
                over::close(s, tx);
                s.say("Your account is deleted. Your notes are still on this device", None, tx);
            });
        }
        Step::Home => {}
    }
    let _ = tx;
}

/// What is typed is one of their addresses.
fn theirs(s: &App) -> bool {
    let Some(Over::Account(a)) = &s.over else { return false };
    s.me().is_some_and(|m| m.emails.iter().any(|e| e.eq_ignore_ascii_case(&a.email)))
}

/// Another address of theirs.
fn add(s: &mut App, tx: &mut Tx) {
    if let Some(a) = at(s) {
        *a = Account { more: true, ..Account::at(Step::Email, "") };
        tx.focus_when_shown("account-field", false);
    }
}

fn added(s: &mut App, email: &str, tx: &mut Tx) {
    if let Some(a) = at(s) { *a = Account::at(Step::Home, "") }
    if let Some(m) = &mut s.sync.me && !m.emails.iter().any(|e| e == email) { m.emails.push(email.to_owned()) }
    look(s);
    s.say(format!("{email} is added to your account"), None, tx);
}

fn drop_email(s: &mut App, email: String) {
    ask(s, "DELETE", "/emails".into(), Some(json!({ "email": email.as_str() })), move |s, _, tx| {
        if let Some(m) = &mut s.sync.me { m.emails.retain(|e| *e != email) }
        if let Some(a) = at(s) { a.open = None }
        s.say(format!("{email} is removed"), None, tx);
    });
}

fn opens(s: &mut App, email: String) {
    ask(s, "PATCH", "/me".into(), Some(json!({ "opens": email.as_str() })), move |s, _, tx| {
        if let Some(m) = &mut s.sync.me {
            m.emails.retain(|e| *e != email);
            m.emails.insert(0, email.clone());
            m.email.clone_from(&email);
        }
        if let Some(a) = at(s) { a.open = None }
        s.say(format!("You sign in with {email} now"), None, tx);
    });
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
        if let Err(f) = to_page(&v, tx) { return fail(s, &f, tx) }
        let new = s.me().is_some_and(|m| !m.plus);
        if let Some(a) = at(s) {
            a.paying = new;
        }
        s.sync.look_paid = new.then(|| tx.clock() + 5.0);
    });
}

/// Opens the page of Polar that the server gave, in the browser.
pub(crate) fn to_page(v: &Value, tx: &mut Tx) -> Result<(), Fail> {
    let url = wire::text(v, "url");
    let no = |words: &str| Fail { code: 0, words: words.into() };
    if !url.starts_with("https://") && !url.starts_with("http://127.0.0.1:") {
        return Err(no("The page to pay on couldn\u{2019}t be opened. Try again"));
    }
    tx.open_url_redacted(&url).map_err(|_| no("Your browser couldn\u{2019}t be opened"))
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
        let path = if at(s).is_some_and(|a| a.paying) { Some("/pay/check".to_owned()) } else { crate::share::paying(s).map(|x| format!("/spaces/{x}/pay/check")) };
        let Some(path) = path else {
            s.sync.look_paid = None;
            return;
        };
        if clock + 1e-4 >= when {
            s.sync.look_paid = Some(clock + 8.0);
            tx.wake_at(clock + 8.0);
            s.call("POST", path, None, |_, _, _| {});
        } else {
            tx.wake_at(when);
        }
    }
}

/// Somebody who signs out of the only device that opens their notes needs the recovery key to come back, so they see it first.
fn before_leaving(s: &mut App, tx: &mut Tx) {
    if crate::safe::unkept(s) { return crate::safe::before_leaving(s, tx) }
    leave(s, tx);
}

pub(crate) fn leave(s: &mut App, tx: &mut Tx) {
    // The server hears it when it can. This device forgets the secret either way.
    s.call("DELETE", "/devices/this".into(), None, |_, _, _| {});
    let left = s.sync.left + s.sync.files;
    sync::sign_out(s, true);
    over::close(s, tx);
    let words = match left {
        0 => "Signed out. Your notes are still on this device".to_owned(),
        1 => "Signed out. One change was not synced yet and is only on this device".into(),
        n => format!("Signed out. {n} changes were not synced yet and are only on this device"),
    };
    s.say(words, None, tx);
}

fn leave_other(s: &mut App, id: i64) {
    ask(s, "DELETE", format!("/devices/{id}"), None, move |s, _, tx| {
        let name = s.sync.devices.iter().find(|d| d.id == id).map(|d| d.name.clone()).unwrap_or_default();
        s.sync.devices.retain(|d| d.id != id);
        s.say(format!("{name} is signed out. Notes already on it stay there, but no new ones arrive"), None, tx);
    });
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
    if s.sync.held.dark {
        return say(Some(&icons::KEY), "Locked", "Your notes are encrypted, and this device can\u{2019}t open them yet. What you write here is safe, and syncs once you approve this device.", false);
    }
    match s.sync.now {
        Now::Offline | Now::Connecting if s.sync.away => say(Some(&icons::NET), "Offline", "Keep writing. Everything is on this device and will sync when you are back.", false),
        Now::Catching if s.notes.len() < 5 => say(Some(&icons::RENEW), "Getting your notes", "They show up here as they download. You can keep writing.", false),
        Now::Catching | Now::Connecting | Now::Offline => say(Some(&icons::RENEW), "Syncing", "Checking your other devices for changes.", false),
        Now::Here if s.sync.late && s.sync.left == 0 => say(Some(&icons::RENEW), "Syncing", if s.sync.files == 1 { "Sending a picture or file. It is safe on this device." } else { "Sending pictures and files. They are safe on this device." }, false),
        Now::Here if s.sync.late => say(Some(&icons::RENEW), "Syncing", "Sending what you wrote.", false),
        Now::Here if !me.plus => say(Some(&icons::CHECK), "Synced", "What you share is in sync. Your own notes are only on this device.", false),
        Now::Here => say(Some(&icons::CHECK), "Synced", "Every note is on this device and synced.", false),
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
    row().key("sync-state").h(30.0).ml(-8.0).px(8.0).gap(6.0).min_w(0.0).shrink().items_center().radius(8.0).fill(if on { t.chosen } else { Color::TRANSPARENT }).hover_fill(if on { t.chosen } else { t.wash })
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
        return body.child(ui::primary(t, "m-update", "Check for updates").w_full().on_press(|s: &mut App, tx: &mut Tx| {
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
    let input = |look| text_input(&a.edit, look).key(FIELD).color(t.ink).single_line().label(hint.to_owned())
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
    let home = |key: &'static str| quiet(key, "Back").on_press(|s: &mut App, _: &mut Tx| if let Some(a) = at(s) { *a = Account::at(Step::Home, "") });
    let (wide, name, body) = match a.step {
        Step::Email if a.more => (WIDE, "Add an email", step(s, a, t, "Add an email", "We send a code to it. After that you also get the invitations sent to it. Nobody sees your other addresses.".into(), "you@company.com", "Continue", Some(home("account-back")))),
        Step::Email => {
            let here = s.notes.iter().filter(|h| h.trashed.is_none()).count();
            let words = match here {
                0 => "We send a code to your address. There is no password. New here? This makes your account.".to_owned(),
                1 => "We send a code to your address. There is no password. The note on this device is added to your account.".into(),
                n => format!("We send a code to your address. There is no password. The {} notes on this device are added to your account.", crate::side::thousands(n)),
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
            (WIDE, "Type the code", step(s, a, t, "Check your email", words, "Six digits", if a.more { "Add" } else { "Sign in" }, Some(col().w_full().child(again).child(other))))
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
            .child(if t.phone {
                col().grow(1.0).min_w(0.0).py(6.0).child(text(d.name.clone()).font(theme::UI).color(t.ink).w_full().truncate()).child(ui::small(t, seen).w_full().truncate())
            } else {
                row().grow(1.0).min_w(0.0).gap(10.0).items_center().child(text(d.name.clone()).font(theme::UI).color(t.ink).shrink().min_w(0.0).truncate())
                    .child(text(seen).font(theme::UI_SMALL).color(t.soft).grow(1.0).min_w(0.0).truncate())
            })
            .children((!d.this).then(|| ui::plain(t, format!("device{id:x}"), "Sign out").on_press(move |s: &mut App, _: &mut Tx| leave_other(s, id))))
    });
    col().w_full().px(30.0).pt(30.0).pb(28.0)
        .child(who).children(t.phone.then(|| row().pt(12.0).pl(58.0).child(rename()))).children(wrong(a, t))
        .children((!me.invites.is_empty()).then(|| col().w_full().child(part(t, "Invitations")).child(crate::share::invites(s, t, false))))
        .child(part(t, "Emails")).child(emails(a, me, t))
        .child(part(t, "Plus")).child(plus(s, a, me, t)).children(bills(s, me, t))
        .children(me.plus.then(|| col().w_full().child(part(t, "Storage")).child(storage(t, me, if t.phone { s.window.get().0 - 24.0 - 60.0 } else { 500.0 }))))
        .child(part(t, "Encryption")).child(crate::safe::part(s, t))
        .children((!s.sync.devices.is_empty()).then(|| col().w_full().child(part(t, "Devices")).children(devices)))
        .child(row().w_full().pt(28.0).gap(8.0)
            .child(ui::outline(t, "account-out", "Sign out").on_press(before_leaving))
            .child(el().grow(1.0))
            .child(ui::plain(t, "account-delete", "Delete account").on_press(|s: &mut App, tx: &mut Tx| if let Some(a) = at(s) {
                (a.step, a.edit, a.wrong) = (Step::Delete, ui::typing(""), None);
                tx.focus_when_shown("account-field", false);
            })))
}

/// Every address of theirs, what each is for, and one more.
fn emails(a: &Account, me: &Me, t: Theme) -> El {
    let all = if me.emails.is_empty() { std::slice::from_ref(&me.email) } else { &me.emails[..] };
    let rows = all.iter().enumerate().map(|(i, e)| {
        let main = *e == me.email;
        let at_: Vec<&str> = me.spaces.iter().filter(|x| !x.personal && x.within == 0 && x.seen_as == *e).map(|x| x.name.as_str()).collect();
        let on = a.open.as_ref() == Some(e);
        let about = match (main, at_.is_empty()) { (true, true) => "Signs you in".to_owned(), (true, false) => format!("Signs you in. {}", at_.join(", ")), (false, false) => at_.join(", "), _ => "In no space yet".into() };
        let line = row().key(format!("email{i}")).w_full().min_h(t.row(44.0)).py(6.0).gap(10.0).items_center()
            .child(col().grow(1.0).min_w(0.0).child(text(e.clone()).font(theme::UI).color(t.ink).truncate().help(e.clone())).child(text(about).font(theme::UI_SMALL).color(t.soft).w_full().wrap()));
        let (one, two, three) = (e.clone(), e.clone(), e.clone());
        let line = line.children((!main).then(|| ui::plain(t, format!("email-more{i}"), "Change").expanded(on).on_press(move |s: &mut App, _: &mut Tx| if let Some(a) = at(s) {
            a.open = if a.open.as_ref() == Some(&one) { None } else { Some(one.clone()) };
        })));
        let more = (on && !main).then(|| row().w_full().flex_wrap().pb(10.0).gap(6.0)
            .child(ui::outline(t, "email-opens", "Sign in with this one").on_press(move |s: &mut App, _: &mut Tx| opens(s, two.clone())))
            // Whoever is in a space with it leaves that first.
            .children(at_.is_empty().then(|| ui::outline(t, "email-drop", "Remove").on_press(move |s: &mut App, _: &mut Tx| drop_email(s, three.clone())))));
        col().w_full().border_sides([0.0, 0.0, 1.0, 0.0], t.hair).child(line).children(more)
    });
    // A company reads what is sent to its addresses, also after somebody left.
    let alone = all.len() == 1 && me.spaces.iter().any(|x| x.role == Role::Member && x.paid && x.seen_as == me.email);
    let words = if alone { "Is this address from your company? Add your own and sign in with that, so your notes stay yours if you ever leave." }
        else if all.len() > 1 { "People in a space see only the address you use there. Sign in with an address that you keep when you change jobs." }
        else { "Do you have another address for work or a client? Add it, and the spaces shared with it are here too." };
    col().w_full().children(rows.collect::<Vec<_>>())
        .child(if t.phone { col().w_full().pt(12.0).gap(12.0).items_start() } else { row().w_full().pt(12.0).gap(14.0).items_center() }
            .child({
                let words = text(words).font(theme::UI_SMALL).color(t.soft).wrap();
                if t.phone { words.w_full() } else { words.grow(1.0).min_w(0.0) }
            })
            .child(ui::outline(t, "email-add", "Add an email").on_press(add)))
}

/// The spaces that they pay for.
fn bills(s: &App, me: &Me, t: Theme) -> Option<El> {
    let rows: Vec<El> = me.spaces.iter().filter(|x| x.bill.is_some_and(|b| !b.other && (x.paid || b.due))).map(|x| {
        let id = x.id as u64;
        row().w_full().gap(14.0).items_center()
            .child(col().grow(1.0).min_w(0.0).child(text(x.name.clone()).font(theme::UI_STRONG).color(t.ink).w_full().truncate()).child(text(crate::share::bill_words(s, x)).font(theme::UI).color(t.soft).w_full().wrap()))
            .child(ui::outline(t, format!("bill{id:x}"), if x.bill.is_some_and(|b| b.due) { "Change card" } else { "Manage" }).on_press(move |s: &mut App, tx: &mut Tx| crate::share::pay(s, id, tx)))
    }).collect();
    (!rows.is_empty()).then(|| col().w_full().pt(16.0).gap(14.0).children(rows))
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
    if let Some(x) = me.spaces.iter().find(|x| x.paid && x.within == 0 && x.role != Role::Guest) {
        // They have what others pay for, and only their own notes are missing.
        let who = if x.role == Role::Owner { "You pay".to_owned() } else { format!("{} pays", x.people.iter().find(|p| p.role == Role::Owner).map_or("The owner", |p| p.name.as_str())) };
        return row().w_full().gap(14.0).items_center()
            .child(col().grow(1.0).min_w(0.0).child(text(format!("{who} for {}", x.name)).font(theme::UI_STRONG).color(t.ink).w_full().wrap())
                .child(text(format!("Your own notes are only on this device. They sync for {PRICE}.")).font(theme::UI).color(t.soft).w_full().wrap()))
            .child(ui::outline(t, "account-pay", if a.busy { "One moment" } else { "Get Plus" }).on_press(pay));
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
