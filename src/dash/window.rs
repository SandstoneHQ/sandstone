//! Where a dashboard is made and changed: choosing one to start from, asking a service for its data, and writing the
//! lines with the dashboard beside them. And the keys and sign-ins of this device.

use rune::{Cursor, El, Key, SecretInput, Span, TextEdit, Tx, col, el, icon, row, secret_input, text, text_input};

use super::board::{self, How, Of};
use super::feed::{self, DRAFT};
use super::gallery::{self, STARTS};
use super::mcp::Tool;
use super::web::Stop;
use super::{hand, keys, view as note_view};
use crate::app::App;
use crate::code::{self, Part};
use crate::doc::Pos;
use crate::list::tool;
use crate::over::{self, Over};
use crate::theme::{self, Theme};
use crate::{editor, icons, ui};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Web,
    Mcp,
}

#[derive(Debug)]
enum Step {
    /// What to start from.
    Pick,
    /// The address of a service, and the tools it has.
    Service { kind: Kind, wants_key: bool, tools: Option<Vec<Tool>>, busy: bool, wrong: Option<String>, signs: bool },
    Write,
    /// The list of keys.
    Keys(Option<Vec<String>>),
}

struct Secret {
    host: String,
    account: String,
    /// How a plugin said that it is sent, which is kept with it.
    way: String,
    edit: SecretInput,
    busy: bool,
    wrong: Option<String>,
    /// The window was only opened for this.
    alone: bool,
}

/// A key goes from one device to another.
enum Way {
    /// It comes here. The code is shown.
    Get,
    /// It goes there. The code is typed.
    Give { edit: TextEdit, busy: bool, wrong: Option<String> },
}

pub struct Win {
    /// On top of everything else in it.
    way: Option<Way>,
    step: Step,
    /// The one that is changed, or where a new one goes.
    block: Option<u64>,
    at: Option<(Pos, usize)>,
    code: TextEdit,
    address: TextEdit,
    /// On a narrow screen, the lines or the look of it.
    look: bool,
    secret: Option<Secret>,
    /// A place whose first data makes the first tiles: its title, its lines and its name.
    first: Option<(String, String, String)>,
    /// What it was when the window opened.
    was: String,
    spans: std::cell::RefCell<(String, Vec<(std::ops::Range<usize>, Part)>)>,
}

impl Win {
    fn new(step: Step) -> Win {
        Win { way: None, step, block: None, at: None, code: TextEdit::new(""), address: ui::typing(""), look: false, secret: None, first: None, was: String::new(), spans: Default::default() }
    }

    pub fn fresh() -> Win {
        Win::new(Step::Pick)
    }

    /// For the pictures.
    pub fn asking(kind: Kind, address: &str, tools: Option<Vec<Tool>>, wrong: Option<&str>) -> Win {
        Win { address: ui::typing(address), ..Win::new(Step::Service { kind, wants_key: false, tools, busy: false, wrong: wrong.map(Into::into), signs: false }) }
    }

    pub fn signs(mut self) -> Win {
        if let Step::Service { signs, .. } = &mut self.step { *signs = true }
        self
    }

    pub fn key(mut self, host: &str, account: &str, wrong: Option<&str>) -> Win {
        self.secret = Some(Secret { host: host.into(), account: account.into(), way: String::new(), edit: SecretInput::empty().single_line(), busy: false, wrong: wrong.map(Into::into), alone: true });
        self
    }

    pub fn keys(all: &[&str]) -> Win {
        Win::new(Step::Keys(Some(all.iter().map(|s| (*s).to_owned()).collect())))
    }

    /// For the pictures and the tests.
    pub fn writing(source: &str) -> Win {
        Win { code: TextEdit::new(source), was: source.into(), ..Win::new(Step::Write) }
    }

    /// For the pictures.
    pub fn gets(mut self) -> Win {
        self.way = Some(Way::Get);
        self
    }

    pub fn gives(mut self, typed: &str, wrong: Option<&str>) -> Win {
        self.way = Some(Way::Give { edit: ui::typing(typed), busy: false, wrong: wrong.map(Into::into) });
        self
    }

    pub fn show_look(mut self) -> Win {
        self.look = true;
        self
    }

    pub fn unsaved(&self) -> bool {
        matches!(self.step, Step::Write) && !self.code.text.trim().is_empty() && self.code.text.trim_end() != self.was.trim_end()
    }

    pub fn source(&self) -> &str {
        &self.code.text
    }
}

fn at(s: &mut App) -> Option<&mut Win> {
    match &mut s.over { Some(Over::Dash(w)) => Some(w), _ => None }
}

fn seen(s: &App) -> Option<&Win> {
    match &s.over { Some(Over::Dash(w)) => Some(w), _ => None }
}

/// The lines in the window, while somebody writes them.
pub fn draft(s: &App) -> Option<&str> {
    seen(s).filter(|w| matches!(w.step, Step::Write)).map(|w| w.code.text.as_str())
}

/// The block it is in, or where it will go.
pub fn place(s: &App) -> Option<u64> {
    let w = seen(s)?;
    w.block.or(w.at.map(|a| a.0.id))
}

// Opening it.

pub fn new(s: &mut App, at: Pos, len: usize, tx: &mut Tx) {
    if s.reads() { return s.refuse() }
    let w = Win { at: Some((at, len)), ..Win::new(Step::Pick) };
    over::open(s, Over::Dash(Box::new(w)), None, tx);
}

/// From somewhere that isn't a line: at the end of the open note.
pub fn new_below(s: &mut App, tx: &mut Tx) {
    let Some(b) = s.doc.blocks().last() else { return };
    let at = Pos { id: b.id, at: b.edit.text.len() };
    new(s, at, 0, tx);
}

pub fn edit(s: &mut App, block: u64, tx: &mut Tx) {
    if s.reads() { return s.refuse() }
    let Some(text) = feed::source(s, block) else { return };
    let w = Win { block: Some(block), ..Win::writing(&text) };
    over::open(s, Over::Dash(Box::new(w)), None, tx);
    if !s.phone.get() { tx.focus_when_shown("dash-code", false) }
    feed::lend(s, block);
}

pub fn ask_key(s: &mut App, host: &str, account: &str, tx: &mut Tx) {
    ask_key_as(s, host, account, "", tx);
}

/// A key that is only ever sent in one way.
pub fn ask_key_as(s: &mut App, host: &str, account: &str, way: &str, tx: &mut Tx) {
    let x = Secret { host: host.into(), account: account.into(), way: way.into(), edit: SecretInput::empty().single_line(), busy: false, wrong: None, alone: seen(s).is_none() };
    if let Some(w) = at(s) {
        w.secret = Some(x);
    } else {
        over::open(s, Over::Dash(Box::new(Win { secret: Some(x), ..Win::new(Step::Pick) })), None, tx);
    }
    tx.focus_when_shown("dash-secret", false);
}

pub fn all_keys(s: &mut App, tx: &mut Tx) {
    over::open(s, Over::Dash(Box::new(Win::new(Step::Keys(None)))), None, tx);
    feed::ask_names(s);
}

/// The code is on the screen.
pub fn waits(o: &Option<Over>) -> bool {
    matches!(o, Some(Over::Dash(w)) if matches!(w.way, Some(Way::Get)))
}

/// Somebody can type the code.
pub fn gives(o: &Option<Over>) -> bool {
    matches!(o, Some(Over::Dash(w)) if matches!(w.way, Some(Way::Give { .. })))
}

/// Shows a code to get keys from another device.
fn get(s: &mut App, names: Vec<String>) {
    let Some(w) = at(s) else { return };
    w.way = Some(Way::Get);
    hand::begin(s, names);
}

/// Asks for the code of the other device.
pub fn give(s: &mut App, tx: &mut Tx) {
    s.dash.hand.answered();
    let way = Some(Way::Give { edit: ui::typing(""), busy: false, wrong: None });
    if let Some(w) = at(s) {
        w.way = way;
    } else {
        over::open(s, Over::Dash(Box::new(Win { way, ..Win::new(Step::Keys(None)) })), None, tx);
        feed::ask_names(s);
    }
    tx.focus_when_shown("hand-code", false);
}

fn give_now(s: &mut App, _: &mut Tx) {
    let Some(Way::Give { edit, busy: false, .. }) = at(s).and_then(|w| w.way.as_ref()) else { return };
    let code = edit.text.to_string();
    let how = hand::give(s, &code);
    if let Some(Way::Give { busy, wrong, .. }) = at(s).and_then(|w| w.way.as_mut()) { (*busy, *wrong) = (how.is_ok(), how.err()) }
}

pub fn not_given(s: &mut App, e: String) {
    if let Some(Way::Give { busy, wrong, .. }) = at(s).and_then(|w| w.way.as_mut()) { (*busy, *wrong) = (false, Some(e)) }
}

/// The other device has it.
pub fn given(s: &mut App, tx: &mut Tx) {
    if gives(&s.over) { over::close(s, tx) }
}

/// Keys came from another device: the one that was asked for, or all.
pub fn came(s: &mut App, one: bool, names: &[String], tx: &mut Tx) {
    if let Some(w) = at(s) { w.way = None }
    if one && let Some(n) = names.first() { return kept(s, n, tx) }
    feed::ask_names(s);
    let words = match names.len() { 0 => "Every key was here already".into(), 1 => "One key is here now".into(), n => format!("{n} keys are here now") };
    s.say(words, None, tx);
}

/// After it was closed too early.
pub fn back_again(s: &mut App, w: Box<Win>, tx: &mut Tx) {
    over::open(s, Over::Dash(w), None, tx);
    tx.focus_when_shown("dash-code", false);
}

// What happens in it.

fn begin(s: &mut App, source: &str) {
    if let Some(w) = at(s) {
        w.code = TextEdit::new(source);
        w.was = source.into();
        (w.step, w.look, w.first) = (Step::Write, true, None);
    }
}

/// The real place instead of the made-up numbers.
fn use_real(s: &mut App, tx: &mut Tx) {
    let Some(w) = at(s) else { return };
    let mut now = w.code.text.clone();
    let Ok(p) = board::plan(&now) else { return };
    let Some((who, put)) = gallery::real(&p) else { return };
    let mut asks: Vec<_> = p.asks.iter().collect();
    asks.sort_by_key(|a| std::cmp::Reverse(a.at));
    for a in asks { if let Some(x) = put.iter().find(|x| x.0 == a.name) { now.replace_range(a.at..a.to, x.1) } }
    let now: String = now.split_inclusive('\n').filter(|l| !l.trim_start().starts_with(gallery::MADE_UP)).collect();
    w.code = TextEdit::new(&now);
    // Somebody has to say which one of theirs it is.
    if let Some(i) = now.find("example.com") {
        w.look = false;
        w.code.set_selection(i, i + "example.com".len());
        tx.focus_when_shown("dash-code", false);
        return s.say("Put your own address where it says example.com", None, tx);
    }
    let _ = who;
    put.iter().for_each(|x| feed::allow(s, DRAFT, x.0, false));
}

/// The guide with these lines in it, for whichever AI somebody uses.
fn for_ai(s: &mut App, tx: &mut Tx) {
    let Some(w) = seen(s) else { return };
    let source = w.code.text.clone();
    let plan = feed::plan_of(s, DRAFT, &source);
    let answers = plan.as_ref().as_ref().map(|p| p.asks.iter().map(|a| a.name.clone()).zip(feed::data(s, DRAFT, DRAFT, p)).collect::<Vec<_>>()).unwrap_or_default();
    tx.copy(gallery::brief(&source, &answers));
    s.say("Copied. Paste it to your AI and say what you want to see", None, tx);
}

/// Said over numbers that aren't real, with the way to real ones.
fn made_up(t: Theme, source: &str, w: f32) -> Option<El> {
    if !source.contains(gallery::MADE_UP) { return None }
    let who = board::plan(source).ok().and_then(|p| gallery::real(&p)).map(|r| r.0);
    let words = col().min_w(0.0).gap(2.0).child(text("These are example numbers").font(theme::UI_ON).color(t.ink))
        .child(text(match who { Some(w) => format!("Put yours in with a key from {w}."), None => "Connect the tool you use, and a first dashboard is made from what it sends.".into() }).font(theme::UI_SMALL).color(t.soft).w_full().wrap());
    let buttons = match who {
        Some(w) => row().child(ui::primary(t, "dash-real", &format!("Use my {w}")).on_press(use_real)),
        None => row().flex_wrap().gap(8.0).child(ui::outline(t, "dash-real-web", "Web address").on_press(|s: &mut App, tx: &mut Tx| service(s, Kind::Web, tx))).child(ui::outline(t, "dash-real-mcp", "MCP service").on_press(|s: &mut App, tx: &mut Tx| service(s, Kind::Mcp, tx))),
    };
    Some(if w < 520.0 { col().w_full().gap(10.0).child(words.w_full()).child(buttons) } else { row().w_full().gap(14.0).items_center().child(words.grow(1.0)).child(buttons.shrink_by(0.0)) }.px(14.0).py(11.0).radius(10.0).fill(t.wash))
}

fn service(s: &mut App, kind: Kind, tx: &mut Tx) {
    if let Some(w) = at(s) {
        w.step = Step::Service { kind, wants_key: false, tools: None, busy: false, wrong: None, signs: false };
        w.address = ui::typing("");
        tx.focus_when_shown("dash-address", false);
    }
}

fn clean(a: &str) -> Result<String, &'static str> {
    let a = a.trim();
    let a = if a.contains("://") { a.to_owned() } else { format!("https://{a}") };
    if (a.starts_with("https://") || a.starts_with("http://127.0.0.1:")) && board::host(&a).contains('.') && !a.contains(char::is_whitespace) { Ok(a) } else { Err("Type an address that begins with https://") }
}

fn ask(s: &mut App, tx: &mut Tx) {
    let Some(w) = at(s) else { return };
    let url = clean(&w.address.text);
    let Step::Service { kind, wants_key, busy, wrong, tools, signs } = &mut w.step else { return };
    if *busy { return }
    let url = match url { Ok(u) => u, Err(e) => { *wrong = Some(e.into()); tx.focus_when_shown("dash-address", false); return } };
    (*wrong, *signs) = (None, false);
    match kind {
        Kind::Mcp => {
            (*busy, *tools) = (true, None);
            let how = wants_key.then_some(How::Bearer);
            feed::ask_tools(s, url, how, String::new());
        }
        Kind::Web => {
            let name = gallery::name_of(&url);
            let from = format!("  from {name} {{\n    get {url}\n  }}\n");
            let source = gallery::empty(&super::run::human(&name), &from);
            if let Err(e) = board::plan(&source) { *wrong = Some(e.why); return }
            first(s, super::run::human(&name), from, name, &source);
        }
    }
}

/// Shows the lines of a place, asks it, and makes tiles of what comes.
fn first(s: &mut App, title: String, from: String, name: String, source: &str) {
    begin(s, source);
    if let Some(w) = at(s) { w.first = Some((title, from, name.clone())) }
    // Somebody just wrote this address and pressed the button for it.
    feed::allow(s, DRAFT, &name, false);
}

fn take(s: &mut App, i: usize) {
    let Some(w) = at(s) else { return };
    let url = clean(&w.address.text).unwrap_or_default();
    let Step::Service { tools: Some(all), wants_key, .. } = &w.step else { return };
    let Some(t) = all.get(i).cloned() else { return };
    let name = gallery::name_of(&url);
    let word = |k: &str| k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    let says = |n: &str| if word(n) { n.to_owned() } else { format!("\"{n}\"") };
    let must: Vec<&(String, String, String, bool)> = t.takes.iter().filter(|x| x.3).collect();
    let args = if must.is_empty() { String::new() } else if must.iter().all(|x| word(&x.0)) {
        // Somebody fills these in. What each is for stands beside it.
        let lines: Vec<String> = must.iter().map(|(k, about, kind, _)| {
            let about: String = about.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(90).collect();
            format!("      {k} {}{}\n", if matches!(kind.as_str(), "number" | "integer") { "1" } else if kind == "boolean" { "yes" } else { "\"\"" }, if about.is_empty() { String::new() } else { format!("  // {about}") })
        }).collect();
        format!(" {{\n{}    }}", lines.concat())
    } else { " { json {} }".into() };
    let from = format!("  from {name} {{\n    mcp {url}\n{}    tool {}{args}\n  }}\n", if *wants_key { "    key bearer\n" } else { "" }, says(&t.name));
    let source = gallery::empty(&t.title, &from);
    if must.is_empty() { first(s, t.title.clone(), from, name, &source) } else {
        begin(s, &source);
        if let Some(w) = at(s) { (w.look, w.first) = (false, Some((t.title.clone(), from, name))) }
    }
}

pub fn tools(s: &mut App, url: &str, how: Result<Vec<Tool>, Stop>) {
    let Some(w) = at(s) else { return };
    if clean(&w.address.text).as_deref() != Ok(url) { return }
    let host = board::host(url).to_owned();
    let Step::Service { tools, busy, wrong, signs, .. } = &mut w.step else { return };
    *busy = false;
    match how {
        // Those that only read come first.
        Ok(mut all) => { all.sort_by_key(|t| !t.reads); if all.is_empty() { *wrong = Some(format!("{host} has no tools.")) } *tools = Some(all) }
        Err(Stop::SignIn) => *signs = true,
        Err(e @ Stop::Key { .. }) => { *wrong = Some(feed::words(&e, &host)); *signs = false }
        Err(e) => *wrong = Some(feed::words(&e, &host)),
    }
}

pub fn signed(s: &mut App, url: &str) {
    let again = seen(s).is_some_and(|w| matches!(w.step, Step::Service { kind: Kind::Mcp, .. }) && clean(&w.address.text).as_deref() == Ok(url));
    if again {
        if let Some(Win { step: Step::Service { busy, signs, .. }, .. }) = at(s) { (*busy, *signs) = (true, false) }
        feed::ask_tools(s, url.to_owned(), None, String::new());
    }
    if let Some(Win { step: Step::Keys(_), .. }) = seen(s) { feed::ask_names(s) }
}

/// The data of a place in the draft came.
pub fn got(s: &mut App, name: &str, _tx: &mut Tx) {
    let Some(w) = seen(s) else { return };
    let Some((title, from, n)) = w.first.clone().filter(|f| f.2 == name) else { return };
    // Somebody may have written tiles since.
    let p = feed::plan_of(s, DRAFT, &w.code.text);
    let Ok(p) = p.as_ref() else { return };
    let Some(i) = p.asks.iter().position(|a| a.name == n) else { return };
    let data = feed::data(s, DRAFT, DRAFT, p);
    let bare = p.draw(600.0, &data, false, 0).body.is_empty();
    // What the place says now, which somebody may have filled in.
    let from = w.code.text.find("  from ").and_then(|a| Some(w.code.text[a..w.code.text.rfind('}')?].trim_end().to_owned() + "\n")).unwrap_or(from);
    let source = gallery::draft(&title, &from, &n, &data[i]);
    if let Some(w) = at(s) {
        w.first = None;
        if bare && board::plan(&source).is_ok() { w.code = TextEdit::new(source); w.look = true }
    }
}

pub fn kept(s: &mut App, name: &str, tx: &mut Tx) {
    let alone = seen(s).and_then(|w| w.secret.as_ref()).is_some_and(|x| x.alone && keys::name(&x.host, &x.account) == name);
    if let Some(w) = at(s) { w.secret = None }
    if alone { over::close(s, tx) }
    s.say("Key kept on this device", None, tx);
    let again = seen(s).is_some_and(|w| matches!(w.step, Step::Service { kind: Kind::Mcp, .. }));
    if again { ask(s, tx) }
}

pub fn not_kept(s: &mut App, e: String) {
    if let Some(x) = at(s).and_then(|w| w.secret.as_mut()) { (x.busy, x.wrong) = (false, Some(e)) }
}

pub fn names(s: &mut App, all: Result<Vec<String>, String>) {
    match all {
        Ok(all) => if let Some(Win { step: Step::Keys(k), .. }) = at(s) { *k = Some(all) },
        Err(e) => s.trouble = Some(e),
    }
}

fn save_key(s: &mut App, tx: &mut Tx) {
    let Some(x) = at(s).and_then(|w| w.secret.as_mut()).filter(|x| !x.busy) else { return };
    let words = x.edit.expose_secret(|k| k.trim().to_owned());
    if words.is_empty() { x.wrong = Some("Paste the key first".into()); return over::again("dash-secret", tx) }
    if words.contains(['\n', '\r']) || !words.is_ascii() { x.wrong = Some("That isn\u{2019}t a key. It is one word without spaces".into()); return over::again("dash-secret", tx) }
    // People copy the word in front of it too.
    let words = words.strip_prefix("Bearer ").unwrap_or(&words).to_owned();
    (x.busy, x.wrong) = (true, None);
    let name = keys::name(&x.host, &x.account);
    let words = if x.way.is_empty() { words } else { format!("{}\n{words}", x.way) };
    feed::put_key(s, name, words);
}

fn done(s: &mut App, tx: &mut Tx) {
    let Some(w) = seen(s) else { return };
    let (source, block, at) = (w.code.text.trim_end().to_owned(), w.block, w.at);
    if source.trim().is_empty() { return }
    let now = tx.clock();
    let id = match (block, at) {
        (Some(b), _) => { s.doc.set_source(b, &source, now); Some(b) }
        (None, Some((at, len))) => s.doc.insert_source(at, len, crate::doc::Data::new(crate::doc::Kind::Dash, &source), now),
        _ => None,
    };
    let Some(id) = id else { return over::close(s, tx) };
    feed::move_draft(s, id, &source);
    if let Some(w) = self::at(s) { w.was = source }
    over::close(s, tx);
    editor::after(s, None, tx);
    s.save_now();
    if block.is_none() { tx.scroll_into_view(editor::row_key(id)) }
}

fn back(s: &mut App, _: &mut Tx) {
    if let Some(w) = at(s) { (w.step, w.first) = (Step::Pick, None) }
}

// What it looks like.

pub fn view(s: &App, w: &Win, t: Theme, win: (f32, f32)) -> El {
    match &w.way {
        Some(Way::Get) => return get_view(s, t, win),
        Some(Way::Give { edit, busy, wrong }) => return give_view(s, t, edit, *busy, wrong.as_deref(), win),
        None => {}
    }
    if let Some(x) = &w.secret { return secret(s, t, x, win) }
    match &w.step {
        Step::Pick => pick(s, t, win),
        Step::Service { .. } => ask_view(s, w, t, win),
        Step::Write => write(s, w, t, win),
        Step::Keys(all) => list(s, t, all.as_deref(), win),
    }
}

fn soft(t: Theme, s: impl Into<String>) -> El {
    text(s.into()).font(theme::UI).color(t.soft).w_full().wrap()
}

fn way(t: Theme, key: &'static str, i: &'static rune::Icon, name: &str, about: &str, w: f32) -> El {
    row().key(key).w(w).px(14.0).py(13.0).gap(12.0).items_start().radius(12.0).border(1.0, t.line).hover_fill(t.wash).press_fill(t.chosen).cursor(Cursor::Pointer).role("button").label(name.to_owned()).focusable(true).focus_ring(2.0, 1.0, t.ink)
        .child(icon(i, 18.0).color(t.accent).mt(1.0))
        .child(col().grow(1.0).min_w(0.0).gap(2.0).child(text(name.to_owned()).font(theme::UI_ON).color(t.ink)).child(text(about.to_owned()).font(theme::UI_SMALL).color(t.soft).w_full().wrap()))
}

fn pick(s: &App, t: Theme, win: (f32, f32)) -> El {
    ui::whole(s, t, win, 980.0, "New dashboard", |(w, _)| {
        let pad = if t.phone { 16.0 } else { 28.0 };
        let room = w - 2.0 * pad;
        let n = if room > 820.0 { 3.0 } else if room > 520.0 { 2.0 } else { 1.0 };
        let one = ((room - (n - 1.0) * 12.0) / n).floor();
        let ways = row().w_full().flex_wrap().gap(12.0)
            .child(way(t, "dash-web", &icons::GLOBE, "From a web address", "Any API that answers with JSON, or a sheet as CSV", one).on_press(|s: &mut App, tx: &mut Tx| service(s, Kind::Web, tx)))
            .child(way(t, "dash-mcp", &icons::PLUG, "From an MCP service", "Sign in and choose the data to show", one).on_press(|s: &mut App, tx: &mut Tx| service(s, Kind::Mcp, tx)))
            .child(way(t, "dash-ai", &icons::QUICK, "Let an AI write it", "Copy the guide, give it to your AI, and paste what you get", one).on_press(|s: &mut App, tx: &mut Tx| {
                tx.copy(gallery::brief("", &[]));
                begin(s, "");
                if let Some(w) = at(s) { w.look = false }
                s.say("The guide is copied. Paste it to your AI and say what you want to see", None, tx);
                tx.focus_when_shown("dash-code", false);
            }));
        let card = |i: usize| {
            let x = &STARTS[i];
            let look = el().w_full().h(168.0).clip_corners([12.0, 12.0, 0.0, 0.0]).inert().fill(t.bg).child(preview(s, t, i, one - 2.0));
            col().key(format!("dash-start-{}", x.key)).w(one).radius(12.0).clip_corners([12.0; 4]).border(1.0, t.line).hover_fill(t.wash).press_fill(t.chosen).cursor(Cursor::Pointer).role("button").label(format!("{}, {}", x.name, x.about)).focusable(true).focus_ring(2.0, 1.0, t.ink)
                .on_press(move |s: &mut App| begin(s, STARTS[i].source))
                .child(look).child(ui::hair(t))
                .child(col().w_full().px(14.0).py(11.0).gap(2.0).child(text(x.name).font(theme::UI_ON).color(t.ink)).child(text(x.about).font(theme::UI_SMALL).color(t.soft).w_full().wrap()))
        };
        let head = row().w_full().h(if t.phone { 56.0 } else { 64.0 }).px(pad).items_center().child(text("New dashboard").font(theme::UI_PAGE).color(t.ink).grow(1.0)).child(tool("window-close", &icons::X, "Close", t).on_press(over::close));
        col().w_full().h_full().child(head).child(ui::scroll("dash-pick", col().w_full().px(pad).pb(28.0)
            .child(ways)
            .child(text("Or start with one of these").font(theme::UI_PART).color(t.ink).pt(26.0).pb(12.0))
            .child(row().w_full().flex_wrap().items_stretch().gap(12.0).children((0..STARTS.len()).map(card)))))
    })
}

/// A small look at one that is ready, with the numbers it comes with or made-up ones.
fn preview(s: &App, t: Theme, i: usize, w: f32) -> El {
    // As it is on a page, made smaller.
    let full = 640.0f32.max(w);
    let k = w / full;
    let source = STARTS[i].source;
    let plan = feed::plan_of(s, u64::MAX - i as u64, source);
    let Ok(p) = plan.as_ref() else { return el() };
    let data: Vec<super::run::V> = p.asks.iter().map(|a| match &a.of { Of::Is(v) => v.clone(), _ => gallery::made_up(STARTS[i].key, &a.name) }).collect();
    let d = p.draw(full - 32.0, &data, false, crate::when::today(s.offset));
    let ears = crate::pieces::draw::Deaf(format!("pre{i}"));
    el().absolute(0.0, 0.0).w(full).origin(0.0, 0.0).scale(k).child(col().w(full).px(16.0).py(16.0).gap(10.0).children(d.body.iter().map(|x| crate::pieces::draw::view(s, t, x, full - 32.0, &ears).w_full())))
}

fn ask_view(s: &App, w: &Win, t: Theme, win: (f32, f32)) -> El {
    let Step::Service { kind, wants_key, tools, busy, wrong, signs } = &w.step else { return el() };
    let (title, about, hint) = match kind {
        Kind::Web => ("From a web address", "The address of an API that answers with JSON, or of a sheet as CSV. It is asked from this device and from nowhere else.", "https://api.example.com/stats"),
        Kind::Mcp => ("From an MCP service", "Many tools have an MCP server that gives AI apps their data. A dashboard can read from it too, and needs no AI.", "https://mcp.example.com/mcp"),
    };
    let field = row().w_full().h(t.tall(40.0)).px(12.0).items_center().radius(8.0).border(1.0, if wrong.is_some() { t.red } else if w.address.focused { t.soft } else { t.line })
        .child(ui::input(&w.address, "dash-address", hint, t).on_edit_opt(|s: &mut App| at(s).map(|w| &mut w.address)).on_input_change(|s: &mut App, _| if let Some(Win { step: Step::Service { wrong, tools, .. }, .. }) = at(s) { (*wrong, *tools) = (None, None) }).on_submit(ask));
    let mut page = col().w_full().px(26.0).pt(22.0).pb(24.0)
        .child(row().w_full().gap(6.0).items_center().pb(6.0).pr(34.0).child(tool("dash-back", &icons::BACK, "Back", t).ml(-8.0).on_press(back)).child(text(title).font(theme::UI_PAGE).color(t.ink).grow(1.0).min_w(0.0).wrap()))
        .child(soft(t, about)).child(ui::label(t, "Address").pt(18.0).pb(7.0)).child(field)
        .children(wrong.clone().map(|e| text(e).key("dash-wrong-address").font(theme::UI_SMALL).color(t.red).w_full().wrap().pt(8.0).role("alert")));
    if *kind == Kind::Mcp && tools.is_none() && !signs {
        page = page.child(el().pt(14.0).child(ui::switch(t, "dash-wants-key", "It gave me a key instead of a sign-in", *wants_key, |s, _| if let Some(Win { step: Step::Service { wants_key, .. }, .. }) = at(s) { *wants_key = !*wants_key })));
    }
    if *signs && let Ok(url) = clean(&w.address.text) {
        let waits = s.dash.signing.as_ref().is_some_and(|x| x.0 == url);
        let host = board::host(&url).to_owned();
        let far = s.dash.far.clone().filter(|_| waits);
        page = page.child(col().w_full().mt(18.0).px(16.0).py(14.0).gap(12.0).radius(10.0).fill(t.wash)
            .child(text(if let Some(f) = &far { format!("{host} sends you to {f}. Only sign in there if you know that the two belong together. What you allow there goes to {host}.") } else if waits { "Sign in with your browser, then come back here.".to_owned() } else { format!("{host} wants you to sign in. That happens in your browser, and what it gives Sandstone stays on this device.") }).font(theme::UI).color(t.ink).w_full().wrap())
            .child(row().child(if far.is_some() { ui::primary(t, "dash-sign", "Go there") } else if waits { ui::outline(t, "dash-sign", "Open it again") } else { ui::primary(t, "dash-sign", "Sign in") }.on_press(move |s: &mut App, tx: &mut Tx| feed::connect(s, &url, tx)))));
    }
    if let Some(all) = tools.as_ref().filter(|a| !a.is_empty()) {
        page = page.child(ui::label(t, "What should it ask for?").pt(20.0).pb(7.0)).child(col().w_full().gap(2.0).children(all.iter().enumerate().map(|(i, x)| {
            col().key(format!("dash-tool{i}")).w_full().px(10.0).py(9.0).gap(2.0).radius(8.0).hover_fill(t.wash).press_fill(t.chosen).cursor(Cursor::Pointer).role("button").label(x.title.clone()).focusable(true).focus_ring(2.0, 0.0, t.ink)
                .on_press(move |s: &mut App| take(s, i))
                .child(row().w_full().gap(8.0).items_center().child(text(x.title.clone()).font(theme::UI_ON).color(t.ink).min_w(0.0).truncate())
                    .children((!x.reads).then(|| el().h(20.0).px(7.0).center().radius(10.0).border(1.0, t.line).shrink_by(0.0).child(text("May change things").font(theme::UI_LABEL).color(t.soft)))))
                .children((!x.about.is_empty()).then(|| text(x.about.split_whitespace().collect::<Vec<_>>().join(" ")).font(theme::UI_SMALL).color(t.soft).w_full().wrap().max_lines(2)))
        })));
    } else if !signs {
        page = page.child(row().w_full().pt(22.0).justify_end().child(ui::primary(t, "dash-ask", if *busy { "Asking\u{2026}" } else if *kind == Kind::Web { "Get the data" } else { "Look" }).h(36.0).opacity(if *busy { 0.6 } else { 1.0 }).on_press(ask)));
    }
    ui::window_around(t, win, 560.0, title, page)
}

fn spans(w: &Win, t: Theme) -> Vec<Span> {
    let mut have = w.spans.borrow_mut();
    if have.0 != w.code.text { *have = (w.code.text.clone(), code::dash(&w.code.text)) }
    have.1.iter().map(|(r, p)| Span::new(r.start, r.end).color(match p { Part::Comment => t.soft, Part::Text => t.green, Part::Number => t.yellow, Part::Word => t.violet, Part::Name => t.blue })).collect()
}

fn write(s: &App, w: &Win, t: Theme, win: (f32, f32)) -> El {
    ui::whole(s, t, win, 1240.0, "Dashboard", |(room, high)| {
        let small = room < 820.0;
        let pad = if t.phone { 14.0 } else { 20.0 };
        let plan = feed::plan_of(s, DRAFT, &w.code.text);
        let wrong = plan.as_ref().as_ref().err().map(|e| (e.line(&w.code.text), e.why.clone(), e.at)).or_else(|| {
            let p = plan.as_ref().as_ref().ok()?;
            let d = p.draw(600.0, &feed::data(s, DRAFT, DRAFT, p), false, crate::when::today(s.offset));
            d.wrong.first().map(|e| (e.line(&w.code.text), e.why.clone(), e.at))
        }).filter(|_| !w.code.text.trim().is_empty());
        let sides = small.then(|| ui::sides(t, "Lines or look").w((room - 206.0).clamp(104.0, 176.0)).child(ui::side(t, "dash-code-side", "Lines", !w.look, |s, _| if let Some(w) = at(s) { w.look = false })).child(ui::side(t, "dash-look-side", "Look", w.look, |s, _| if let Some(w) = at(s) { w.look = true })));
        let name = if w.block.is_some() { "Save" } else { "Add to the note" };
        let empty = w.code.text.trim().is_empty();
        let head = row().w_full().h(if t.phone { 56.0 } else { 60.0 }).pl(pad).pr(if t.phone { 6.0 } else { pad }).gap(if room < 360.0 { 6.0 } else { 10.0 }).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.hair)
            .children(w.block.is_none().then(|| tool("dash-back", &icons::BACK, "Back", t).ml(-6.0).on_press(back)))
            .children((!small).then(|| text(board::title(&w.code.text)).font(theme::UI_STRONG).color(t.ink).min_w(0.0).truncate()))
            .children(sides).child(el().grow(1.0).min_w(0.0))
            .children((!small).then(|| ui::plain(t, "dash-guide", "Copy for AI").on_press(for_ai)))
            .children((!t.phone).then(|| ui::plain(t, "dash-close", "Cancel").on_press(over::close)))
            .child(ui::primary(t, "dash-done", if small && w.block.is_none() { "Add" } else { name }).opacity(if empty { 0.5 } else { 1.0 }).on_press(done))
            .children(t.phone.then(|| tool("window-close", &icons::X, "Close", t).on_press(over::close)));
        let field = text_input(&w.code, theme::UI_CODE).key("dash-code").w_full().min_h(200.0).color(t.ink).caret(t.accent, t.selection).label("The lines of the dashboard").placeholder("dashboard \"Title\" {\n  \u{2026}\n}", t.soft).spans(spans(w, t)).return_inserts_newline(true)
            .on_edit_opt(|s: &mut App| at(s).map(|w| &mut w.code))
            .on_input_key(|s: &mut App, ev, tx| match ev.key {
                Key::Enter if ev.mods.cmd => { done(s, tx); true }
                Key::Enter if !ev.mods.shift => { indent(s); true }
                Key::Tab => { if let Some(w) = at(s) { w.code.insert(if ev.mods.shift { "" } else { "  " }) } true }
                _ => false,
            });
        let bad = wrong.map(|(n, why, at_)| row().key("dash-wrong").w_full().px(pad).py(10.0).gap(8.0).items_start().border_sides([1.0, 0.0, 0.0, 0.0], t.hair).cursor(Cursor::Pointer).role("alert").hover_fill(t.wash).on_press(move |s: &mut App, tx: &mut Tx| {
                if let Some(w) = at(s) { w.look = false; let n = at_.min(w.code.text.len()); w.code.set_caret(n) }
                tx.focus_when_shown("dash-code", false);
            }).child(text(format!("Line {n}")).font(theme::UI_SMALL).color(t.red).shrink_by(0.0)).child(text(why).font(theme::UI_SMALL).color(t.ink).grow(1.0).min_w(0.0).wrap()));
        let left_w = if small { room } else { (room * 0.42).clamp(340.0, 480.0) };
        let left = col().w(left_w).h_full().fill(t.bg).child(ui::scroll("dash-lines", el().w_full().px(pad).py(14.0).child(field))).children(bad);
        let look_w = if small { room } else { room - left_w };
        let inner = look_w - 2.0 * pad;
        let look = if empty { vec![soft(t, "Write or paste the lines on the left. The dashboard shows here as you go.")] } else { note_view::inside(s, t, DRAFT, DRAFT, &w.code.text, inner, true) };
        let right = col().w(look_w).h_full().fill(t.paper).border_sides([0.0, 0.0, 0.0, if small { 0.0 } else { 1.0 }], t.hair).child(ui::scroll("dash-look", col().w_full().px(pad).py(16.0).gap(10.0).children(made_up(t, &w.code.text, inner)).children(look)));
        let _ = high;
        let body = row().w_full().grow(1.0).min_h(0.0).items_stretch();
        col().w_full().h_full().child(head).child(if small { body.child(if w.look { right } else { left }) } else { body.child(left).child(right) })
    })
}

/// A new line that begins where the one before did, and further in after a bracket.
fn indent(s: &mut App) {
    let Some(w) = at(s) else { return };
    let (text, head) = (&w.code.text, w.code.focus.min(w.code.text.len()));
    let line = text[..head].rsplit('\n').next().unwrap_or("");
    let mut lead: String = line.chars().take_while(|c| *c == ' ').collect();
    let opened = line.trim_end().ends_with(['{', '[']);
    let closes = text[head..].starts_with(['}', ']']);
    if opened { lead += "  " }
    let words = if opened && closes { format!("\n{lead}\n{}", &lead[2..]) } else { format!("\n{lead}") };
    let to = head + 1 + lead.len();
    w.code.insert(&words);
    if opened && closes { w.code.set_caret(to) }
}

fn back_out(s: &mut App) {
    if let Some(w) = at(s) { w.way = None }
}

/// The key is locked, in a line with a shield.
fn locked(t: Theme, words: &str) -> El {
    row().w_full().pt(18.0).gap(9.0).items_start().child(icon(&icons::SHIELD, 16.0).color(t.green).mt(1.0)).child(text(words.to_owned()).font(theme::UI_SMALL).color(t.soft).grow(1.0).min_w(0.0).wrap())
}

fn get_view(s: &App, t: Theme, win: (f32, f32)) -> El {
    let Some(x) = &s.dash.hand.wait else { return el() };
    let away = s.sync.now != crate::sync::line::Now::Here && s.sync.away;
    let what = if x.names.is_empty() { "your keys".to_owned() } else { hand::what(&x.names) };
    let parts = x.code.as_bytes().chunks(4).map(|c| text(String::from_utf8_lossy(c).into_owned()).font(theme::UI_ALOUD).color(t.ink)).collect::<Vec<_>>();
    let step = |n: &str, words: &str| row().w_full().gap(11.0).items_start().child(el().size(22.0, 22.0).shrink_by(0.0).center().radius(11.0).fill(t.wash).child(text(n.to_owned()).font(theme::UI_LABEL).color(t.ink))).child(text(words.to_owned()).font(theme::UI).color(t.ink).pt(1.0).grow(1.0).min_w(0.0).wrap());
    let page = col().w_full().px(26.0).pt(26.0).pb(24.0)
        .child(text("Get the key from another device").font(theme::UI_PAGE).color(t.ink).w_full().wrap().pr(30.0).pb(6.0))
        .child(soft(t, format!("You don\u{2019}t have to type {what} again when one of your devices has it.")))
        .child(row().key("hand-shows").w_full().mt(18.0).py(18.0).gap(if t.phone { 14.0 } else { 18.0 }).justify_center().radius(10.0).fill(t.wash).role("group").label(format!("Code {}", x.code.chars().map(String::from).collect::<Vec<_>>().join(" "))).children(parts))
        .child(col().w_full().pt(18.0).gap(10.0)
            .child(step("1", "Open Sandstone on the device that has the key."))
            .child(step("2", "It says that this device asks for it. Press Send it."))
            .child(step("3", "Type the code there.")))
        .children(away.then(|| text("You are offline. Both devices need a connection for this.").font(theme::UI_SMALL).color(t.red).w_full().wrap().pt(14.0).role("alert")))
        .child(locked(t, "The other device encrypts the key with this code before it is sent. We can\u{2019}t read it, and we keep no copy."))
        .child(row().w_full().pt(18.0).justify_end().child(ui::plain(t, "hand-back", "Back").on_press(back_out)));
    ui::window_around(t, win, 460.0, "Get the key from another device", page)
}

fn give_view(s: &App, t: Theme, edit: &TextEdit, busy: bool, wrong: Option<&str>, win: (f32, f32)) -> El {
    let page = col().w_full().px(26.0).pt(26.0).pb(24.0).child(text("Send the key to another device").font(theme::UI_PAGE).color(t.ink).w_full().wrap().pr(30.0).pb(6.0));
    let page = match &s.dash.hand.asked {
        None => page.child(soft(t, "None of your devices asks for a key now. Open the dashboard on the other device, press Add key, and then Get the key from another device."))
            .children(wrong.map(|e| text(e.to_owned()).font(theme::UI_SMALL).color(t.red).w_full().wrap().pt(8.0).role("alert"))),
        Some(a) => page.child(soft(t, format!("{} asks for {}. Only send it if that is you. Type the code that is on its screen.", a.device, hand::what(&a.names))))
            .child(row().w_full().h(t.tall(44.0)).mt(16.0).px(12.0).items_center().radius(8.0).border(1.0, if wrong.is_some() { t.red } else if edit.focused { t.soft } else { t.line })
                .child(ui::input(edit, "hand-code", "Twelve letters and numbers", t).on_edit_opt(|s: &mut App| match at(s).and_then(|w| w.way.as_mut()) { Some(Way::Give { edit, .. }) => Some(edit), _ => None })
                    .on_input_change(|s: &mut App, _| if let Some(Way::Give { wrong, .. }) = at(s).and_then(|w| w.way.as_mut()) { *wrong = None }).on_submit(give_now)))
            .children(wrong.map(|e| text(e.to_owned()).key("hand-wrong").font(theme::UI_SMALL).color(t.red).w_full().wrap().pt(8.0).role("alert")))
            .child(locked(t, "The key is encrypted with that code before it is sent. We can\u{2019}t read it, and we keep no copy.")),
    };
    let page = page.child(row().w_full().pt(20.0).gap(6.0).justify_end().child(ui::plain(t, "hand-back", "Back").on_press(back_out))
        .children(s.dash.hand.asked.is_some().then(|| ui::primary(t, "hand-go", if busy { "Sending\u{2026}" } else { "Send" }).h(36.0).opacity(if busy { 0.6 } else { 1.0 }).on_press(give_now))));
    ui::window_around(t, win, 460.0, "Send the key to another device", page)
}

fn secret(s: &App, t: Theme, x: &Secret, win: (f32, f32)) -> El {
    let who = if x.account.is_empty() { x.host.clone() } else { format!("{} at {}", x.account, x.host) };
    let field = row().w_full().h(t.tall(40.0)).px(12.0).items_center().radius(8.0).border(1.0, if x.wrong.is_some() { t.red } else if x.edit.is_focused() { t.soft } else { t.line })
        .child(secret_input(&x.edit, theme::UI).key("dash-secret").w_full().h_full().align_y(rune::Align::Center).color(t.ink).caret(t.accent, t.selection).label("Key").placeholder("Paste the key here", t.soft).on_secret_edit_opt(|s: &mut App| at(s).and_then(|w| w.secret.as_mut()).map(|x| &mut x.edit)).on_submit(save_key));
    let page = col().w_full().px(26.0).pt(26.0).pb(24.0)
        .child(text(format!("Key for {who}")).font(theme::UI_PAGE).color(t.ink).w_full().wrap().pr(30.0).pb(6.0))
        .child(soft(t, "You find it in the settings of the service, often under API or Developers. If it asks what the key may do, reading is enough."))
        .child(el().h(16.0)).child(field)
        .children(x.wrong.clone().map(|e| text(e).key("dash-key-wrong").font(theme::UI_SMALL).color(t.red).w_full().wrap().pt(8.0).role("alert")))
        .child(row().w_full().pt(16.0).gap(9.0).items_start().child(icon(&icons::SHIELD, 16.0).color(t.green).mt(1.0)).child(text("It stays in the secure storage of this device. It isn\u{2019}t in your note, and we keep no copy.").font(theme::UI_SMALL).color(t.soft).grow(1.0).min_w(0.0).wrap()))
        .children(hand::can(s).then(|| { let n = keys::name(&x.host, &x.account); row().w_full().pt(14.0).child(ui::outline(t, "hand-get", "Get the key from another device").on_press(move |s: &mut App| get(s, vec![n.clone()]))) }))
        .child(row().w_full().pt(20.0).gap(6.0).justify_end()
            .child(ui::plain(t, "dash-key-no", "Not now").on_press(|s: &mut App, tx: &mut Tx| { let alone = seen(s).and_then(|w| w.secret.as_ref()).is_none_or(|x| x.alone); if alone { over::close(s, tx) } else if let Some(w) = at(s) { w.secret = None } }))
            .child(ui::primary(t, "dash-key-save", if x.busy { "Saving\u{2026}" } else { "Save key" }).h(36.0).opacity(if x.busy { 0.6 } else { 1.0 }).on_press(save_key)));
    ui::window_around(t, win, 460.0, "Key", page)
}

fn list(s: &App, t: Theme, all: Option<&[String]>, win: (f32, f32)) -> El {
    let one = |n: &String| {
        let (name, how) = match n.strip_prefix("mcp ") { Some(u) => (board::host(u).to_owned(), "Signed in"), None => match n.split_once('/') { Some((h, a)) => (format!("{h}, {a}"), "Key"), None => (n.clone(), "Key") } };
        let id = n.clone();
        row().w_full().min_h(52.0).py(8.0).gap(12.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.hair)
            .child(icon(if how == "Key" { &icons::KEY } else { &icons::PLUG }, 17.0).color(t.soft))
            .child(col().grow(1.0).min_w(0.0).child(text(name).font(theme::UI_ON).color(t.ink).truncate()).child(text(how).font(theme::UI_SMALL).color(t.soft)))
            .child(ui::plain(t, format!("dash-forget-{n}"), "Remove").on_press(move |s: &mut App, tx: &mut Tx| { feed::drop_key(s, id.clone()); s.say("Removed from this device. The service may still list it", None, tx) }))
    };
    let body = match all {
        None => col().w_full().h(80.0),
        Some([]) => col().w_full().py(18.0).child(soft(t, "There are none yet. When a dashboard needs one, it asks for it.")),
        Some(all) => col().w_full().pt(8.0).children(all.iter().map(one)),
    };
    let page = col().w_full().px(26.0).pt(26.0).pb(24.0).child(text("Keys and sign-ins").font(theme::UI_PAGE).color(t.ink).w_full().wrap().pr(30.0).pb(6.0))
        .child(soft(t, "What your dashboards use on this device. They are in its secure storage, in no note, and we never get them.")).child(body)
        .children(hand::can(s).then(|| row().w_full().flex_wrap().pt(18.0).gap(8.0)
            .children(all.is_some_and(|a| a.iter().any(|n| !n.starts_with("mcp "))).then(|| ui::outline(t, "hand-give", "Send keys to another device").on_press(give)))
            .child(ui::outline(t, "hand-get", "Get keys from another device").on_press(|s: &mut App| get(s, Vec::new())))));
    ui::window_around(t, win, 480.0, "Keys and sign-ins", page)
}
