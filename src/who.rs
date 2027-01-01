//! People: florists, clients, the plumber, an aunt. A person is a note with a card on it that says how to reach them, so
//! folders, sharing, search, the Trash and older versions work for them as for any other note. `@` in a note links to one,
//! and their page collects where they come up and what is still to do.

use std::collections::HashSet;
use std::path::Path;
use std::rc::Rc;

use rune::{El, FileDialogOptions, InputMode, TextEdit, Tx, col, el, icon, row, text};

use crate::app::App;
use crate::apps::{Id, Page, tasks};
use crate::agents::ops::{self, Op, Rows, Step};
use crate::doc::{Data, Doc, Kind, Pos, new_id};
use crate::library::{Scope, Undo, title};
use crate::links::{self, Found};
use crate::menu::sheet;
use crate::over::{self, Over};
use crate::popup::{self, At, Menu, act};
use crate::store::{Head, Save};
use crate::theme::{self, Theme};
use crate::{icons, people, ui, when, words};

pub mod vcf;

/// How to reach somebody. Any of it may be empty.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Card {
    /// "Florist", or the name of their company.
    pub does: String,
    pub phone: String,
    pub mail: String,
}

impl Card {
    pub fn new(does: &str, phone: &str, mail: &str) -> Card {
        Card { does: Card::clean(does), phone: Card::clean(phone), mail: Card::clean(mail) }
    }

    /// One line, and not a whole book.
    pub fn clean(s: &str) -> String {
        s.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect()
    }

    pub fn read(s: &str) -> Card {
        let mut l = s.split('\n');
        let mut next = || Card::clean(l.next().unwrap_or_default());
        Card { does: next(), phone: next(), mail: next() }
    }

    pub fn write(&self) -> String {
        format!("{}\n{}\n{}", self.does, self.phone, self.mail)
    }

    fn is_empty(&self) -> bool {
        self.does.is_empty() && self.phone.is_empty() && self.mail.is_empty()
    }
}

/// A line that links to somebody.
#[derive(Clone, Debug, PartialEq)]
pub struct Named {
    pub note: u64,
    pub block: u64,
    pub text: String,
    /// It has a checkbox, and isn't ticked.
    pub open: bool,
}

#[derive(Default)]
pub struct Who {
    /// Where the person whose page is open comes up.
    pub named: Vec<Named>,
    /// Whose that is.
    of: Option<u64>,
    /// An `@` whose menu somebody closed.
    pub quiet: Option<Pos>,
}

/// What is typed into the card.
pub struct Fields {
    pub does: TextEdit,
    pub phone: TextEdit,
    pub mail: TextEdit,
}

impl App {
    /// The app People keeps those that aren't in a folder, so the Inbox doesn't have to.
    pub fn kept_by_people(&self, h: &Head) -> bool {
        h.card.is_some() && h.folder.is_none() && self.has_app(Id::People)
    }

    pub(crate) fn named_came(&mut self, id: u64, all: Vec<Named>) -> bool {
        self.open.as_ref().is_some_and(|h| h.id == id) && std::mem::replace(&mut self.who.named, all) != self.who.named
    }
}

/// Reads again where the open person comes up.
pub(crate) fn again(s: &mut App) {
    s.who.of = None;
}

pub fn poll(s: &mut App) {
    let now = s.open.as_ref().filter(|h| h.card.is_some()).map(|h| h.id);
    if s.who.of == now {
        return;
    }
    s.who.of = now;
    match now {
        Some(id) => {
            s.saver.named(id);
            s.ask_tasks();
        }
        None => s.who.named.clear(),
    }
}

/// Without waiting for the page to be read.
pub(crate) fn ask_for_picture(s: &mut App, id: u64) {
    s.who.of = Some(id);
    s.saver.named(id);
    s.ask_tasks();
}

/// Everything about them that can be searched, in one line.
fn all_of(h: &Head) -> String {
    let c = h.card.as_deref().cloned().unwrap_or_default();
    format!("{} {} {} {}", title(h), c.does, c.phone, c.mail)
}

/// A number is found with its spaces and without them, and with a 0 where it is written with the country.
fn dials(h: &Head, term: &str) -> bool {
    let want = term.trim_start_matches('0');
    want.len() > 2 && term.chars().all(|c| c.is_ascii_digit())
        && h.card.as_ref().is_some_and(|c| c.phone.chars().filter(char::is_ascii_digit).collect::<String>().contains(want))
}

pub(crate) fn matches(h: &Head, terms: &[String]) -> bool {
    let all = all_of(h);
    terms.iter().all(|t| dials(h, t) || !words::find(&all, std::slice::from_ref(t)).is_empty())
}

// `@` in a note.

/// Rows in the menu.
const MOST: usize = 6;

/// "Rosa", "Rosa Bloom", but not "home" or "Friday at 10".
fn is_name(s: &str) -> bool {
    let all: Vec<&str> = s.split_whitespace().collect();
    (1..=4).contains(&all.len()) && all.iter().all(|w| w.starts_with(char::is_uppercase) && !w.contains(|c: char| c.is_ascii_digit()))
}

/// Who `@` and these letters can stand for: first those who can open the note, who are told, then those with a card, and somebody new last.
pub fn find(s: &App, typed: &str, task: bool) -> Found {
    let (terms, raw, typed) = (words::terms(typed), typed, typed.trim());
    let same = words::fold(typed);
    let open = s.open.as_ref();
    let mut team: Vec<i64> = Vec::new();
    let mut exact = false;
    if let Some(h) = open {
        let all = s.names(Some(h.id), h.space);
        exact = all.iter().any(|(id, name)| (task || !s.is_me(*id)) && words::fold(name) == same);
        if task {
            // "@me" is for whoever writes it, and is offered by their name.
            for (id, name) in all {
                let hit = terms.iter().all(|t| !words::find(&name, std::slice::from_ref(t)).is_empty());
                if hit && !team.contains(&id) { team.push(id) }
            }
        } else {
            // Nobody has to be told what they write themselves.
            team = crate::mention::hits(s, &all, raw);
        }
    }
    let space = open.and_then(|h| h.space);
    let mut hits: Vec<(bool, bool, u32, &Head)> = s.notes.iter().filter(|h| h.trashed.is_none() && h.card.is_some() && Some(h.id) != open.map(|o| o.id) && !h.title.trim().is_empty() && matches(h, &terms))
        .map(|h| (words::fold(h.title.trim()) == same, h.space == space, words::score(&h.title, &terms), h)).collect();
    hits.sort_by_key(|h| std::cmp::Reverse((h.0, h.1, h.2)));
    // The name is whole, and what stands beside the task says so.
    if task && exact && hits.is_empty() {
        return Found { at: true, task, ..Found::default() };
    }
    let new = (is_name(typed) && !exact && !hits.iter().any(|h| h.0)).then(|| typed.to_owned());
    team.truncate(MOST);
    let left = MOST - team.len();
    Found { notes: hits.into_iter().take(left).map(|h| h.3.id).collect(), new, team, at: true, task }
}

/// Where somebody new goes: into the space of the open note, and not into its folder, because a guest may see that.
fn place_for_new(s: &App) -> crate::apps::Place {
    let Some(h) = s.open.as_ref() else { return (s.home(), None) };
    if s.may_add(h.space, None) { (h.space, None) } else if s.may_add(h.space, h.folder) { (h.space, h.folder) } else { (None, None) }
}

/// Somebody with a name and nothing else, whose page isn't opened.
pub fn make(s: &mut App, name: &str) -> u64 {
    let place = place_for_new(s);
    let id = put(s, name, Card::default(), place);
    s.relist();
    id
}

fn put(s: &mut App, name: &str, card: Card, (space, folder): crate::apps::Place) -> u64 {
    begin(s);
    let now = when::now();
    let head = Head { id: new_id(), title: name.to_owned(), created: now, edited: now, folder, space, card: Some(Box::new(card)), ..Head::default() };
    let changes = Doc::new(vec![Data::new(Kind::Title, name), Data::new(Kind::Text, "")]).take_changes();
    s.saver.save(Save { head: head.clone(), changes });
    let id = head.id;
    s.notes.insert(0, head);
    id
}

/// With the first person comes the app that shows them. Somebody who removed it has others already, and it stays away.
pub(crate) fn begin(s: &mut App) {
    if !s.notes.iter().any(|h| h.card.is_some()) {
        s.add_app(Id::People);
    }
}

/// A new page, with the caret in the name. It is in the folder that People shows, when that is open.
pub fn add(s: &mut App, tx: &mut Tx) {
    let at = crate::apps::people::place(s, s.app_folder(Id::People).filter(|_| s.in_app(Id::People)));
    add_at(s, at, tx);
}

pub(crate) fn add_at(s: &mut App, at: crate::apps::Place, tx: &mut Tx) {
    begin(s);
    s.note_at(at, |h| h.card = Some(Box::default()), tx);
    if at.1.is_none() && s.notes_page() {
        // The Inbox doesn't show it.
        s.look_in(Scope::All);
    }
}

/// A note becomes the page of a person, or only a note again.
pub fn turn(s: &mut App, id: u64, on: bool, tx: &mut Tx) {
    if on { begin(s) }
    let was = s.place(id, |h| h.card = on.then(Box::default));
    let Some(was) = was else { return };
    let words = if on { format!("{} is in People", title(&was)) } else { format!("{} is only a note now", title(&was)) };
    s.say(words, Some(Undo::notes(vec![was])), tx);
}

// The card, under the name.

fn typed(s: &mut App) -> Option<&mut Fields> {
    match &mut s.menu { Some(Menu::Card { f, .. }) => Some(f), _ => None }
}

pub fn edit(s: &mut App, id: u64, at: At, tx: &mut Tx) {
    let Some(c) = s.note(id).and_then(|h| h.card.as_deref()).cloned() else { return };
    let end = |w: &str| TextEdit::new(w);
    let f = Fields { does: ui::typing(&c.does), phone: end(&c.phone), mail: end(&c.mail) };
    popup::open(s, Menu::Card { id, at, f }, tx);
}

/// What is typed is on the card right away.
fn kept(s: &mut App, _: &mut Tx) {
    let Some(Menu::Card { id, f, .. }) = &s.menu else { return };
    let (id, c) = (*id, Card::new(&f.does.text, &f.phone.text, &f.mail.text));
    if s.note(id).is_some_and(|h| h.card.as_deref() != Some(&c)) {
        s.place(id, |h| h.card = Some(Box::new(c)));
    }
}

pub fn card_menu(t: Theme, f: &Fields) -> El {
    let name = |w: &'static str| text(w).font(theme::UI_SMALL).color(t.soft).pt(4.0);
    let field = |e: &TextEdit, key: &'static str, hint: &str, mode: InputMode, of: fn(&mut Fields) -> &mut TextEdit| {
        let on = e.focused;
        ui::boxed(t, None, on, ui::input(e, key, hint, t).input_mode(mode).on_edit_opt(move |s: &mut App| typed(s).map(of)).on_input_change(kept).on_submit(popup::close))
    };
    sheet(t).w(308.0).px(14.0).pt(10.0).pb(14.0).gap(4.0).role("dialog").label("How to reach them")
        .child(name("What they do")).child(field(&f.does, "card-does", "Florist", InputMode::Text, |f| &mut f.does))
        .child(name("Phone")).child(field(&f.phone, "card-phone", "+381 60 123 4567", InputMode::Tel, |f| &mut f.phone))
        .child(name("Email")).child(field(&f.mail, "card-mail", "rosa@example.com", InputMode::Email, |f| &mut f.mail))
}

/// What can be dialled: digits, and a plus before them.
pub fn dialled(phone: &str) -> Option<String> {
    let mut out = String::new();
    for c in phone.chars() {
        match c {
            '+' if out.is_empty() => out.push(c),
            '*' | '#' | '0'..='9' => out.push(c),
            // "+381 (0)60" and "060 123 ext. 4": what comes after a word isn't part of it.
            c if c.is_alphabetic() => break,
            _ => {}
        }
    }
    (out.chars().filter(char::is_ascii_digit).count() >= 3).then_some(out)
}

/// On a phone its own dialler opens with the number in it, and somebody presses the green button themselves.
fn call(s: &mut App, phone: &str, tx: &mut Tx) {
    let Some(n) = dialled(phone) else { return copied(s, phone, "Number", tx) };
    if cfg!(target_os = "android") && s.remind.hand("call", &n) {
        return;
    }
    copied(s, phone, "Number", tx);
}

fn copied(s: &mut App, words: &str, what: &str, tx: &mut Tx) {
    tx.copy(words.to_owned());
    s.say(format!("{what} copied"), None, tx);
}

fn write_to(s: &mut App, mail: &str, tx: &mut Tx) {
    if !mail.contains('@') || mail.contains(|c: char| c.is_whitespace() || matches!(c, '?' | '&' | ':')) || tx.open_url(&format!("mailto:{mail}")).is_err() {
        copied(s, mail, "Email", tx);
    }
}

/// Reaching somebody. `key` is for the row it is in.
pub(crate) fn phone_button(t: Theme, key: String, phone: &str, words: bool) -> El {
    let (n, name) = (phone.to_owned(), if cfg!(target_os = "android") { "Call" } else { "Copy the number" });
    reach(t, key, &icons::PHONE, phone, words).label(format!("{name}, {phone}")).help(name).on_press(move |s: &mut App, tx: &mut Tx| call(s, &n, tx))
}

pub(crate) fn mail_button(t: Theme, key: String, mail: &str, words: bool) -> El {
    let to = mail.to_owned();
    reach(t, key, &icons::MAIL, mail, words).label(format!("Write to {mail}")).help("Write an email").on_press(move |s: &mut App, tx: &mut Tx| write_to(s, &to, tx))
}

fn reach(t: Theme, key: String, i: &'static rune::Icon, said: &str, words: bool) -> El {
    let r = row().key(key).h(t.tall(30.0)).items_center().hover_fill(t.wash).press_fill(t.chosen).cursor(rune::Cursor::Pointer).role("button").focusable(true).focus_ring(2.0, 1.0, t.ink);
    if words {
        r.max_w(300.0).px(if t.phone { 14.0 } else { 11.0 }).gap(8.0).radius(8.0).border(1.0, t.line).child(icon(i, 15.0).color(t.soft)).child(text(said.to_owned()).font(theme::UI).color(t.ink).min_w(0.0).truncate())
    } else {
        r.w(t.tall(30.0)).justify_center().radius(t.tall(30.0) / 2.0).child(icon(i, t.pic()).color(if t.phone { t.ink } else { t.soft }))
    }
}

/// The line under the name.
pub fn card(s: &App, t: Theme, h: &Head) -> Option<El> {
    let (id, c) = (h.id, h.card.as_deref()?);
    let may = s.may_edit(h) && h.trashed.is_none() && s.past.is_none();
    if c.is_empty() && !may {
        return None;
    }
    let on = matches!(&s.menu, Some(Menu::Card { .. }));
    let press = move |s: &mut App, tx: &mut Tx| edit(s, id, At::Key("card".into()), tx);
    let change = may.then(|| if c.is_empty() {
        ui::outline_with(t, "card", &icons::USER, "Add what they do, a phone or an email").h(t.tall(30.0)).on_press(press)
    } else {
        crate::list::lit(crate::list::tool("card", &icons::PEN, "Change what they do, phone or email", t), on, t).on_press(press)
    });
    Some(row().key("card-line").w_full().mt(if t.phone { 10.0 } else { 14.0 }).gap(8.0).items_center().flex_wrap()
        .children((!c.does.is_empty()).then(|| text(c.does.clone()).font(theme::UI_LINE).color(t.ink).max_w(360.0).truncate().pr(4.0)))
        .children((!c.phone.is_empty()).then(|| phone_button(t, "card-call".into(), &c.phone, true)))
        .children((!c.mail.is_empty()).then(|| mail_button(t, "card-write".into(), &c.mail, true)))
        .children(change))
}

/// What their page collects by itself, under what somebody wrote on it.
pub fn collected(s: &App, t: Theme) -> Option<El> {
    let id = s.open.as_ref().filter(|h| h.card.is_some())?.id;
    let to = links::address(id);
    let todo: Vec<usize> = tasks::open_in(s, |_| true).into_iter().filter(|x| s.apps.tasks.all[x.at].data.marks.iter().any(|m| m.mark.link_url() == Some(to.as_str()))).map(|x| x.at).collect();
    let shown: HashSet<u64> = todo.iter().map(|i| s.apps.tasks.all[*i].data.id).collect();
    let mut rest: Vec<(&Head, &Named)> = s.who.named.iter().filter(|n| !shown.contains(&n.block)).filter_map(|n| Some((s.note(n.note).filter(|h| h.trashed.is_none())?, n))).collect();
    rest.sort_by_key(|(h, _)| std::cmp::Reverse(h.edited));
    if todo.is_empty() && rest.is_empty() {
        return None;
    }
    let part = |name: &'static str| el().w_full().pt(22.0).pb(4.0).child(text(name).font(theme::UI_PART).color(t.ink).role("heading"));
    let mut out = col().key("collected").w_full().max_w(t.page_w()).px(t.pad()).pt(48.0).child(ui::hair(t));
    if !todo.is_empty() {
        out = out.child(part("To do")).children(todo.iter().map(|i| tasks::line(s, t, *i)));
    }
    if !rest.is_empty() {
        let mut last = None;
        let rows = rest.iter().map(|(h, n)| {
            // Several lines of one note stand under its name once.
            let first = last.replace(h.id) != Some(h.id);
            line(s, t, h, n, first)
        }).collect::<Vec<_>>();
        out = out.child(part("Notes that mention them")).child(col().w_full().children(rows));
    }
    Some(out)
}

fn line(s: &App, t: Theme, h: &Head, n: &Named, first: bool) -> El {
    let id = h.id;
    let place = s.place_name(h).to_owned();
    let day = h.date.map(|d| when::day_words(d.day, when::today(s.offset)));
    let about = [Some(place), day].into_iter().flatten().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(", ");
    let head = first.then(|| row().w_full().gap(9.0).items_center()
        .child(text(title(h).to_owned()).font(theme::UI_ON).color(t.ink).min_w(0.0).shrink().truncate())
        .child(text(about).font(theme::UI_SMALL).color(t.soft).min_w(0.0).truncate()));
    let r = col().key(format!("named{:x}", n.block)).w_full().py(if t.phone { 11.0 } else { 9.0 }).px(9.0).ml(-9.0).gap(3.0).radius(8.0).hover_fill(t.wash).press_fill(t.chosen).cursor(rune::Cursor::Pointer)
        .role("link").label(format!("{}: {}", title(h), n.text)).focusable(true).focus_ring(2.0, -2.0, t.ink)
        .on_press(move |s: &mut App, tx: &mut Tx| s.read_note(id, tx))
        .children(head).child(text(n.text.clone()).font(theme::UI).color(t.soft).w_full().max_lines(2));
    r
}

/// A face for somebody without an account, always in the same colour.
pub(crate) fn face(h: &Head, size: f32) -> El {
    people::round(&people::initial(title(h)), people::color_for(h.id), size)
}

// For the menu of a note.

pub fn rows(s: &App, t: Theme, h: &Head, at: &At) -> Vec<El> {
    let (id, at) = (h.id, at.clone());
    if h.card.is_none() {
        return vec![act("m-person", &icons::USER, "Turn into a person", t, move |s, tx| turn(s, id, true, tx))];
    }
    let edit_at = at.clone();
    let mut out = vec![
        act("m-card", &icons::USER, "Phone, email and what they do", t, move |s, tx| edit(s, id, edit_at.clone(), tx)),
        act("m-no-person", &icons::NOTES, "Turn into a plain note", t, move |s, tx| turn(s, id, false, tx)),
    ];
    if s.may_edit(h) {
        out.push(act("m-forget-them", &icons::X, "Delete them everywhere", t, move |s, tx| ask_forget(s, id, at.clone(), tx)));
    }
    out
}

// Forgetting somebody.

/// The notes that name them, and which of those can't be changed by whoever asks.
#[derive(Clone, Debug, Default)]
pub struct Going {
    rows: Rows,
    locked: usize,
}

pub(crate) fn ask_forget(s: &mut App, id: u64, at: At, tx: &mut Tx) {
    s.save_now();
    let hand = s.saver.hand();
    let Ok(ids) = hand.with(move |s| s.mentions(id)) else { return s.say("The notes that mention them could not be read", None, tx) };
    let mut g = Going::default();
    for n in ids {
        let Some(h) = s.note(n) else { continue };
        if !s.may_edit(h) {
            g.locked += 1;
        } else if let Ok(blocks) = hand.load(n) {
            g.rows.insert(n, (h.edited, blocks));
        } else {
            g.locked += 1;
        }
    }
    popup::open(s, Menu::Forget { id, at, going: Box::new(g) }, tx);
}

/// A line that says "somebody" where it linked to them.
fn without(d: &Data, to: &str) -> Option<Data> {
    let mut at: Vec<(usize, usize)> = d.marks.iter().filter(|m| m.mark.link_url() == Some(to)).map(|m| (m.start, m.end)).collect();
    if at.is_empty() { return None }
    at.sort_unstable();
    let (mut new, mut from) = (d.slice(0..0), 0);
    new.id = d.id;
    for (a, b) in at {
        // Two styles in one name are two links beside each other.
        if a > from || from == 0 {
            new.push(&d.slice(from..a.max(from)));
            new.push(&Data::new(d.kind, "somebody"));
        }
        from = b.max(from);
    }
    new.push(&d.slice(from..d.text.len()));
    Some(new)
}

pub fn forget(s: &mut App, tx: &mut Tx) {
    let Some(Menu::Forget { id, going, .. }) = &s.menu else { return };
    let (id, g, to) = (*id, (**going).clone(), links::address(*id));
    let name = s.note(id).map_or_else(String::new, |h| title(h).to_owned());
    popup::close(s, tx);
    let steps: Vec<Op> = g.rows.iter().map(|(n, (_, blocks))| Op::Text {
        id: *n,
        steps: blocks.iter().filter_map(|(d, _)| Some(Step { after: None, was: Some(d.clone()), now: Some(without(d, &to)?) })).collect(),
    }).collect();
    if ops::apply(s, &steps, g.rows, true, tx).is_err() {
        return s.say("A note changed in the meantime, so nothing was removed. Try again.", None, tx);
    }
    s.place(id, |h| h.trashed = Some(when::now()));
    s.delete_for_good(Some(id), tx);
    // It was asked for by name, so there is no way back that keeps them a little longer.
    s.forget_going();
    s.say(format!("{name} is deleted"), None, tx);
}

pub fn forget_menu(s: &App, t: Theme, id: u64, g: &Going) -> Option<El> {
    let name = title(s.note(id)?).to_owned();
    let n = g.rows.len();
    let first = match n {
        0 => "Their page is deleted forever. No other note links to them.".to_owned(),
        1 => "Their page is deleted forever, and the one note that links to them says \u{201c}somebody\u{201d} instead.".to_owned(),
        n => format!("Their page is deleted forever, and the {n} notes that link to them say \u{201c}somebody\u{201d} instead."),
    };
    let rest = if n > 0 { "This can\u{2019}t be undone. A name that was only typed stays, and older versions of those notes still have it." } else { "This can\u{2019}t be undone. A name that was only typed stays." };
    let locked = (g.locked > 0).then(|| format!("{} can\u{2019}t be changed by you and will still name them.", if g.locked == 1 { "One more note".to_owned() } else { format!("{} more notes", g.locked) }));
    let say = |w: String| text(w).font(theme::UI).color(t.soft).w_full().wrap();
    Some(sheet(t).w(320.0).px(16.0).py(16.0).gap(8.0).role("dialog").label(format!("Delete {name} everywhere"))
        .child(text(format!("Delete {name} everywhere?")).font(theme::UI_PART_SMALL).color(t.ink).w_full().wrap())
        .child(say(first)).children(locked.map(say)).child(say(rest.to_owned()))
        .child(row().w_full().pt(8.0).gap(8.0).justify_end().child(ui::plain(t, "forget-no", "Cancel").on_press(popup::close))
            .child(ui::primary(t, "forget-yes", "Delete").fill(t.red).hover_fill(t.red.alpha(0.88)).label(format!("Delete {name} everywhere")).on_press(forget))))
}

// Contacts from a file.

pub struct Contacts {
    pub find: TextEdit,
    all: Vec<Contact>,
}

struct Contact {
    name: String,
    card: Card,
    /// Somebody like that is there already.
    here: bool,
    on: bool,
}

fn window(s: &mut App) -> Option<&mut Contacts> {
    match &mut s.over { Some(Over::Contacts(w)) => Some(w), _ => None }
}

pub fn choose(_: &mut App, tx: &mut Tx) {
    let o = FileDialogOptions { title: "Choose a contacts file".into(), filters: vec![("Contacts".into(), vec!["vcf".into(), "vcard".into()])], ..FileDialogOptions::default() };
    tx.open_files(o, |s: &mut App, answer, tx| match answer {
        Ok(Some(p)) if !p.is_empty() => read(s, &p[0], tx),
        Ok(_) => {}
        Err(_) => s.say("The window for choosing files did not open", None, tx),
    });
}

/// Shows who is in a file. Nobody is taken from it yet.
pub fn read(s: &mut App, file: &Path, tx: &mut Tx) {
    const LARGE: u64 = 64 << 20;
    let body = std::fs::metadata(file).ok().filter(|m| m.len() <= LARGE).and_then(|_| std::fs::read(file).ok());
    let Some(body) = body else { return s.say("That file could not be read", None, tx) };
    let key = |c: &Card| dialled(&c.phone).map(|p| { let d: String = p.chars().filter(char::is_ascii_digit).collect(); d[d.len().saturating_sub(8)..].to_owned() });
    let have: Vec<(String, Option<String>, String)> = s.notes_in(None).filter(|h| h.card.is_some()).map(|h| {
        let c = h.card.as_deref().cloned().unwrap_or_default();
        (words::fold(title(h)), key(&c), c.mail.to_lowercase())
    }).collect();
    let mut all: Vec<Contact> = vcf::read(&String::from_utf8_lossy(&body)).into_iter().map(|(name, card)| {
        let (n, p, m) = (words::fold(&name), key(&card), card.mail.to_lowercase());
        let here = have.iter().any(|h| h.0 == n && (p.is_none() || h.1.is_none() || h.1 == p) || !m.is_empty() && h.2 == m);
        Contact { name, card, here, on: false }
    }).collect();
    if all.is_empty() {
        return s.say("There are no contacts in that file", None, tx);
    }
    all.sort_by_cached_key(|c| words::fold(&c.name));
    over::open(s, Over::Contacts(Box::new(Contacts { find: TextEdit::new(""), all })), Some("find-contact"), tx);
}

fn take(s: &mut App, tx: &mut Tx) {
    let Some(w) = window(s) else { return };
    let some: Vec<(String, Card)> = w.all.iter().filter(|c| c.on).map(|c| (c.name.clone(), c.card.clone())).collect();
    if some.is_empty() {
        return;
    }
    over::close(s, tx);
    let at = Some(crate::apps::people::place(s, s.app_folder(Id::People).filter(|_| s.in_app(Id::People)))).filter(|a| s.may_add(a.0, a.1)).unwrap_or((s.home(), None));
    let mut ids = Vec::new();
    for (name, card) in some {
        ids.push(put(s, &name, card, at));
    }
    s.saver.index();
    s.relist();
    let words = if ids.len() == 1 { "1 person added".into() } else { format!("{} people added", ids.len()) };
    s.visit(Page::One(Id::People), tx);
    s.say(words, Some(Undo::Met(ids)), tx);
}

/// The Undo of that.
pub(crate) fn unmeet(s: &mut App, ids: &[u64], tx: &mut Tx) {
    let now = when::now();
    for id in ids {
        s.place(*id, |h| h.trashed = Some(now));
    }
    s.say("In the Trash", None, tx);
}

pub(crate) fn tick_for_picture(s: &mut App, all: &[usize]) {
    if let Some(w) = window(s) { all.iter().for_each(|i| w.all[*i].on = true) }
}

pub fn contacts(s: &App, w: &Contacts, t: Theme, win: (f32, f32)) -> El {
    let _ = s;
    let terms = words::terms(&w.find.text);
    let hit = |c: &Contact| terms.iter().all(|x| !words::find(&format!("{} {} {}", c.name, c.card.does, c.card.mail), std::slice::from_ref(x)).is_empty());
    let shown: Vec<usize> = w.all.iter().enumerate().filter(|(_, c)| hit(c)).map(|(i, _)| i).collect();
    let n = w.all.iter().filter(|c| c.on).count();
    let field = ui::input(&w.find, "find-contact", "Find somebody", t).on_edit_opt(|s: &mut App| window(s).map(|w| &mut w.find));
    let tall = if t.phone { 56.0 } else { 46.0 };
    let shown = Rc::new(shown);
    let (a, b, len) = (shown.clone(), shown.clone(), shown.len());
    let list = col().key("contacts").w_full().growth(rune::GrowthSpec { spring: rune::Spring::NONE, ..rune::GrowthSpec::default() })
        .virtual_rows(len, tall, move |_: &App, i| a.get(i).map(|i| format!("contact{i}")).unwrap_or_default().into(), move |s: &App, i| match (&s.over, b.get(i)) {
            (Some(Over::Contacts(w)), Some(i)) => w.all.get(*i).map_or_else(el, |c| contact(t, *i, c, tall)),
            _ => el(),
        });
    let go = ui::primary(t, "take-contacts", &match n { 0 => "Add".to_owned(), 1 => "Add 1 person".to_owned(), n => format!("Add {n} people") }).h(t.tall(36.0));
    let page = col().w_full().h_full().px(if t.phone { 20.0 } else { 26.0 }).pt(24.0).pb(20.0).gap(8.0)
        .child(text("Who do you want to add?").font(theme::UI_PAGE).color(t.ink).w_full().pr(40.0).wrap())
        .child(text("Only those you tick are added. The rest of the file isn\u{2019}t kept.").font(theme::UI).color(t.soft).w_full().wrap())
        .child(el().w_full().pt(8.0).child(ui::boxed(t, Some(&icons::SEARCH), w.find.focused, field)))
        .child(if len == 0 { col().w_full().grow(1.0).pt(20.0).child(ui::small(t, format!("Nobody in the file matches \u{201c}{}\u{201d}", w.find.text.trim())).truncate()) } else { ui::scroll("contacts-scroll", list) })
        .child(row().w_full().pt(8.0).items_center().child(ui::small(t, format!("{} in the file", w.all.len())).grow(1.0)).child(if n > 0 { go.on_press(take) } else { go.opacity(0.5) }));
    ui::window(t, win, (480.0, 620.0), true, "Add people from a file", page)
}

fn contact(t: Theme, i: usize, c: &Contact, tall: f32) -> El {
    let b = el().size(17.0, 17.0).radius(6.0).center();
    let b = if c.on { b.fill(t.ink).child(icon(&icons::CHECK, 12.0).color(t.paper)) } else { b.border(1.5, if c.here { t.line } else { t.soft }) };
    let how = [&c.card.does, &c.card.phone, &c.card.mail].into_iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join(", ");
    // The list gives each row its key.
    let r = row().w_full().h(tall).px(8.0).gap(12.0).items_center().radius(8.0).role("checkbox").label(c.name.clone()).checked(c.on)
        .child(b).child(col().grow(1.0).min_w(0.0).child(text(c.name.clone()).font(theme::UI_ON).color(if c.here { t.soft } else { t.ink }).min_w(0.0).truncate())
            .children((!how.is_empty()).then(|| text(how).font(theme::UI_SMALL).color(t.soft).min_w(0.0).truncate())));
    if c.here {
        return r.child(ui::small(t, "Here already"));
    }
    r.hover_fill(t.wash).cursor(rune::Cursor::Pointer).focusable(true).focus_ring(2.0, -2.0, t.ink)
        .on_press(move |s: &mut App| if let Some(c) = window(s).and_then(|w| w.all.get_mut(i)) { c.on = !c.on })
}

#[cfg(test)]
mod tests {
    use rune::{Mark, MarkRange};

    use super::*;

    #[test]
    fn a_card_is_written_and_read() {
        let c = Card::new("  Florist \n in town", "+381 60 1", "rosa@bloom.rs");
        assert_eq!((c.does.as_str(), Card::read(&c.write())), ("Florist in town", c.clone()));
        assert_eq!(Card::read(""), Card::default());
        assert_eq!(Card::clean(&"x".repeat(900)).len(), 200);
    }

    #[test]
    fn a_number_is_dialled_without_what_is_around_it() {
        for (said, n) in [("+381 60 123-4567", Some("+381601234567")), ("(060) 12 34 ext. 5", Some("0601234")), ("*123#", Some("*123#")), ("ask Ana", None), ("", None), ("12", None)] {
            assert_eq!(dialled(said).as_deref(), n, "{said}");
        }
    }

    #[test]
    fn only_names_become_people() {
        for (said, yes) in [("Rosa", true), ("Rosa Bloom", true), ("home", false), ("Teo every friday", false), ("Friday 10", false), ("", false), ("A B C D E", false)] {
            assert_eq!(is_name(said), yes, "{said}");
        }
    }

    #[test]
    fn somebody_who_is_forgotten_is_only_somebody() {
        let to = links::address(7);
        let mark = |a, b| MarkRange::new(a..b, Mark::Link(to.clone()));
        let d = Data::new(Kind::Text, "Rosa and Rosa bring lilies").marked(vec![mark(0, 4), mark(9, 13)]);
        let n = without(&d, &to).unwrap();
        assert_eq!((n.id, n.text.as_str(), n.marks.len()), (d.id, "somebody and somebody bring lilies", 0));
        assert_eq!(without(&Data::new(Kind::Text, "Rosa"), &to), None);
    }
}
