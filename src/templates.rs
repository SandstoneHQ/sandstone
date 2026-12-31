//! Notes and projects to start from. Some are ready-made, as Markdown in `assets/templates`. Others somebody saved: they
//! are notes and folders in a folder that is marked for it, one in each space, so everybody who can open that space can
//! use them. A note in it is a template for notes, a folder in it one for projects. Nobody has to do what is written in a
//! template, so it isn't in Tasks, in Calendar, on boards or in Notifications.

use std::collections::HashSet;
use std::sync::LazyLock;

use rune::{El, TextEdit, Tx, col, el, icon, row, text};

use crate::app::App;
use crate::doc::{Changes, Data, Doc, Kind, Pos, Sel, new_id};
use crate::library::{Scope, Undo, title};
use crate::list::tool;
use crate::over::{self, Over};
use crate::plan::Plan;
use crate::project::Health;
use crate::see::read::Shown;
use crate::spaces::Id;
use crate::starter::{self, Dates, Part, Starter, To};
use crate::store::{Folder, Head, Save, Write};
use crate::theme::{self, Theme};
use crate::{agents, apps, editor, icons, ui, when};

/// What the folder is called until somebody renames it.
pub const FOLDER: &str = "Templates";

static FILES: [(&str, &str); 16] = [
    ("meeting", include_str!("../assets/templates/meeting.md")),
    ("week", include_str!("../assets/templates/week.md")),
    ("decision", include_str!("../assets/templates/decision.md")),
    ("brief", include_str!("../assets/templates/brief.md")),
    ("one-to-one", include_str!("../assets/templates/one-to-one.md")),
    ("interview", include_str!("../assets/templates/interview.md")),
    ("bug", include_str!("../assets/templates/bug.md")),
    ("trip", include_str!("../assets/templates/trip.md")),
    ("recipe", include_str!("../assets/templates/recipe.md")),
    ("reading", include_str!("../assets/templates/reading.md")),
    ("website", include_str!("../assets/templates/website.md")),
    ("event", include_str!("../assets/templates/event.md")),
    ("client", include_str!("../assets/templates/client.md")),
    ("release", include_str!("../assets/templates/release.md")),
    ("hiring", include_str!("../assets/templates/hiring.md")),
    ("move", include_str!("../assets/templates/move.md")),
];

/// One that is ready-made.
pub struct Ready {
    pub key: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    icon: &'static str,
    /// How many days a project takes. None for a note.
    pub days: Option<i32>,
    body: &'static str,
}

pub static READY: LazyLock<Vec<Ready>> = LazyLock::new(|| FILES.iter().filter_map(|(key, all)| {
    let (head, body) = all.split_once("\n---\n")?;
    let mut l = head.lines();
    let (name, about, kind, icon) = (l.next()?, l.next()?, l.next()?, l.next()?);
    Some(Ready { key, name, about, icon, days: kind.strip_prefix("project ").and_then(|d| d.parse().ok()), body })
}).collect());

/// `Click every link | 4` is that, four days before the end.
fn before(line: &str) -> (&str, Option<i32>) {
    match line.rsplit_once(" | ") {
        Some((words, n)) if n.trim().parse::<i32>().is_ok() => (words.trim_end(), n.trim().parse().ok()),
        _ => (line, None),
    }
}

impl Ready {
    /// The words of a note, with its title.
    pub fn note(&self) -> Vec<Data> {
        let mut all = vec![Data::new(Kind::Title, self.name)];
        all.extend(agents::write::blocks(self.body, &[]));
        all
    }

    /// The project as if somebody had finished it `days` from `today`.
    pub fn project(&self, today: i32) -> Starter {
        let last = today + self.days.unwrap_or(0);
        let old = Folder { id: new_id(), name: self.name.into(), space: None, parent: None, pos: 0.0, color: None, columns: None, section: false, project: Some(Health::Unsaid), due: Some(last), templates: false };
        let mut parts: Vec<Part> = Vec::new();
        let mut words: Vec<String> = Vec::new();
        for l in self.body.lines() {
            if l.starts_with("# ") || words.is_empty() { words.push(String::new()) }
            if let Some(w) = words.last_mut() { w.push_str(l); w.push('\n') }
        }
        for w in words.iter().filter(|w| w.starts_with("# ")) {
            let (first, rest) = w[2..].split_once('\n').unwrap_or((&w[2..], ""));
            let (first, n) = before(first);
            let (name, card, event) = match (first.strip_prefix("Card: "), first.strip_prefix("Event: ")) {
                (Some(x), _) => (x, true, false),
                (_, Some(x)) => (x, false, true),
                _ => (first, false, false),
            };
            let mut due = Vec::new();
            let text: String = rest.lines().map(|l| {
                let (l, n) = if l.trim_start().starts_with("- [ ]") { before(l) } else { (l, None) };
                if l.trim_start().starts_with("- [ ]") { due.push(n) }
                format!("{l}\n")
            }).collect();
            let mut all = vec![Data::new(Kind::Title, name)];
            all.extend(agents::write::blocks(&text, &[]));
            if all.len() == 1 { all.push(Data::new(Kind::Text, "")) }
            let mut due = due.into_iter();
            for d in &mut all {
                if let Kind::Todo { plan, .. } = &mut d.kind && let Some(Some(n)) = due.next() { plan.day = Some(last - n) }
            }
            let mut doc = Doc::new(all);
            let head = Head {
                id: new_id(), title: name.into(), preview: doc.preview(), folder: Some(old.id), status: card.then(|| "todo".to_owned()), place: parts.len() as f64,
                date: n.filter(|_| card || event).map(|n| when::Date { day: i64::from(last - n), minute: None }), ..Head::default()
            };
            parts.push(Part { id: head.id, name: name.into(), around: Vec::new(), note: Some((head, doc.take_changes().written)), drawn: None, on: true });
        }
        Starter { old, name: TextEdit::new(""), day: TextEdit::new(""), parts, last: Some((last, None)), trouble: None }
    }
}

// What is kept out of everything else.

/// The folders that templates are in, those of projects too.
#[derive(Default)]
pub struct Aside(HashSet<u64>);

impl Aside {
    pub fn has(&self, h: &Head) -> bool {
        !self.0.is_empty() && h.folder.is_some_and(|f| self.0.contains(&f))
    }

    pub(crate) fn holds(&self, folder: u64) -> bool {
        self.0.contains(&folder)
    }

    pub(crate) fn notes(&self, all: &[Head]) -> HashSet<u64> {
        if self.0.is_empty() { HashSet::new() } else { all.iter().filter(|h| self.has(h)).map(|h| h.id).collect() }
    }

    /// Another number when other notes are templates.
    pub(crate) fn sum(&self, all: &[Head]) -> u64 {
        if self.0.is_empty() { 0 } else { all.iter().filter(|h| self.has(h)).fold(1, |n: u64, h| n.wrapping_add(h.id | 1)) }
    }
}

impl App {
    /// It is a template, holds some, or is in one.
    pub fn is_template(&self, folder: Option<u64>) -> bool {
        self.folders.iter().any(|f| f.templates) && folder.is_some_and(|f| self.path(f).into_iter().any(|x| self.folder(x).is_some_and(|f| f.templates)))
    }

    /// What has to stay out of a page that shows `folder`, or everything. On a page of a template nothing does.
    pub fn left_out(&self, folder: Option<u64>) -> Aside {
        if self.is_template(folder) { return Aside::default() }
        Aside(self.folders.iter().filter(|f| f.templates).flat_map(|f| self.inside(f.id)).collect())
    }

    /// Whether a note can be started from this one.
    pub fn is_note_template(&self, h: &Head) -> bool {
        h.trashed.is_none() && h.folder.and_then(|f| self.folder(f)).is_some_and(|f| f.templates)
    }
}

/// Those that somebody saved, of every space that is shown, by name.
fn own(s: &App, projects: bool) -> Vec<(u64, String, Id)> {
    let holds = |f: Option<u64>| f.and_then(|f| s.folder(f)).is_some_and(|f| f.templates && s.shown().has(f.space));
    let mut all: Vec<(u64, String, Id)> = if projects {
        s.folders.iter().filter(|f| holds(f.parent)).map(|f| (f.id, f.name.clone(), f.space)).collect()
    } else {
        s.notes.iter().filter(|h| h.trashed.is_none() && holds(h.folder)).map(|h| (h.id, title(h).to_owned(), h.space)).collect()
    };
    all.sort_by_cached_key(|x| (crate::words::fold(&x.1), x.0));
    all
}

// Saving one.

/// The folder for those of `space`, and whether it was made just now. What is private, or in a space where this person
/// can't add a folder, is saved among their own notes.
fn place(s: &mut App, space: Id) -> (u64, bool) {
    let private = space.is_some_and(|x| s.private.iter().any(|p| p.id == x));
    let space = space.filter(|_| !private && s.may_add(space, None));
    let mut have: Vec<&Folder> = s.folders.iter().filter(|f| f.space == space && f.templates && s.may_add(space, Some(f.id))).collect();
    have.sort_by(|a, b| a.pos.total_cmp(&b.pos).then(a.id.cmp(&b.id)));
    if let Some(f) = have.first() { return (f.id, false) }
    // Somebody who came with a folder of templates goes on with it.
    let named = s.folders.iter().find(|f| f.space == space && f.parent.is_none() && f.project.is_none() && crate::words::fold(&f.name) == crate::words::fold(FOLDER)).map(|f| f.id);
    let id = named.unwrap_or_else(|| s.add_folder_to(FOLDER, None, space));
    s.change_folder(id, |f| f.templates = true);
    (id, named.is_none())
}

/// The words of a note before anybody filled in who does what and when.
pub(crate) fn clean(all: Vec<(Data, f64)>, today: i32) -> Vec<(Data, f64)> {
    all.into_iter().map(|(d, pos)| {
        let mut d = Data { id: new_id(), ..d };
        if let Kind::Todo { done, plan, .. } = &mut d.kind { (*done, *plan) = (false, starter::fresh(*plan, None, 0, today)) }
        (d, pos)
    }).collect()
}

pub fn save_note(s: &mut App, id: u64, tx: &mut Tx) {
    s.save_now();
    let Some(h) = s.note(id).cloned() else { return };
    let written = match s.saver.hand().load(id) {
        Ok(all) => clean(all, s.wall().day()),
        Err(e) => return s.say(format!("{} could not be read: {e}", title(&h)), None, tx),
    };
    let (folder, new) = place(s, h.space);
    let now = when::now();
    let space = s.folder(folder).and_then(|f| f.space);
    let head = Head { id: new_id(), title: h.title.clone(), preview: h.preview.clone(), created: now, edited: now, folder: Some(folder), space, tags: h.tags.clone(), picture: h.picture, ..Head::default() };
    let made = head.id;
    s.notes.insert(0, head.clone());
    s.saver.write(Write::Notes(vec![Save { head, changes: Changes { written, removed: Vec::new() } }]));
    s.saver.index();
    s.relist();
    s.say(format!("{} is saved as a template", title(&h)), Some(if new { Undo::Started(folder, Vec::new()) } else { Undo::Template(made) }), tx);
}

pub fn save_folder(s: &mut App, id: u64, tx: &mut Tx) {
    let Some(w) = starter::read(s, id) else { return };
    let (folder, new) = place(s, w.old.space);
    let beside: HashSet<String> = s.folders.iter().filter(|f| f.parent == Some(folder)).map(|f| f.name.clone()).collect();
    let name = if beside.contains(&w.old.name) { starter::again(s, &w.old.name) } else { w.old.name.clone() };
    let space = s.folder(folder).and_then(|f| f.space);
    let (made, _, drawn) = starter::copy(s, &w, To { name: name.clone(), parent: Some(folder), space, dates: Dates::Same });
    s.say(format!("{name} is saved as a template"), Some(Undo::Started(if new { folder } else { made }, drawn)), tx);
}

// The window.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    Ready(&'static str),
    Note(u64),
    Folder(u64),
}

/// Where the words of a template for notes go.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Into {
    New,
    /// The note that is open has nothing in it yet.
    Open(u64),
    /// Where the caret is in it.
    Here(u64),
}

pub struct Win {
    pub projects: bool,
    into: Into,
    pub pick: Pick,
    /// On a phone: what is picked fills the screen.
    pub page: bool,
    tags: Vec<String>,
    words: Vec<Data>,
    shown: Shown,
    pub starter: Option<Starter>,
    trouble: Option<String>,
}

fn state(s: &mut App) -> Option<&mut Win> {
    match &mut s.over { Some(Over::Templates(w)) => Some(w), _ => None }
}

/// The note that is open is new and has no words.
fn untouched(s: &App) -> Option<u64> {
    s.open.as_ref().filter(|h| s.in_notes() && !s.reads() && h.trashed.is_none() && s.doc.is_empty()).map(|h| h.id)
}

pub fn open(s: &mut App, projects: bool, tx: &mut Tx) {
    let into = untouched(s).map_or(Into::New, Into::Open);
    open_for(s, projects, into, tx);
}

/// From the menu of `/`, whose words are gone by now.
pub fn open_here(s: &mut App, tx: &mut Tx) {
    let into = match (untouched(s), s.open.as_ref()) { (Some(id), _) => Into::Open(id), (_, Some(h)) => Into::Here(h.id), _ => Into::New };
    open_for(s, false, into, tx);
}

fn open_for(s: &mut App, projects: bool, into: Into, tx: &mut Tx) {
    s.save_now();
    let w = Win { projects, into, pick: Pick::Ready("meeting"), page: false, tags: Vec::new(), words: Vec::new(), shown: Shown::words(Vec::new(), Default::default()), starter: None, trouble: None };
    over::open(s, Over::Templates(Box::new(w)), None, tx);
    turn(s, projects, tx);
}

/// To the notes or to the projects, with the first one picked.
fn turn(s: &mut App, projects: bool, tx: &mut Tx) {
    let first = own(s, projects).first().map(|x| if projects { Pick::Folder(x.0) } else { Pick::Note(x.0) })
        .or_else(|| READY.iter().find(|r| r.days.is_some() == projects).map(|r| Pick::Ready(r.key)));
    if let Some(w) = state(s) { w.projects = projects }
    if let Some(p) = first { pick(s, p, tx) }
    if let Some(w) = state(s) { w.page = false }
}

/// `in 6 weeks`, or in days when that is no number of weeks.
fn in_words(days: i32) -> String {
    match days {
        ..=0 => String::new(),
        7 => "in 1 week".into(),
        n if n % 7 == 0 => format!("in {} weeks", n / 7),
        1 => "tomorrow".into(),
        n => format!("in {n} days"),
    }
}

pub fn pick(s: &mut App, p: Pick, tx: &mut Tx) {
    let today = s.wall().day();
    let (mut words, mut tags, mut made, mut trouble) = (Vec::new(), Vec::new(), None, None);
    match p {
        Pick::Ready(key) => {
            let Some(r) = READY.iter().find(|r| r.key == key) else { return };
            match r.days { Some(_) => made = Some(r.project(today)), None => words = r.note() }
        }
        Pick::Note(id) => match s.saver.hand().load(id) {
            Ok(all) => {
                words = clean(all, today).into_iter().map(|x| x.0).collect();
                tags = s.note(id).map(|h| h.tags.clone()).unwrap_or_default();
            }
            Err(e) => trouble = Some(format!("This template could not be read: {e}")),
        },
        Pick::Folder(id) => made = starter::read(s, id),
    }
    if let Some(w) = &mut made {
        let first = w.parts.iter().filter_map(|p| p.note.as_ref()).flat_map(|(h, b)| starter::days(h, b)).map(|d| d.0).min();
        w.name = TextEdit::new("");
        if let (Some((last, _)), Some(first)) = (&w.last, first) { w.day = TextEdit::new(in_words(last - first)) }
    }
    let Some(w) = state(s) else { return };
    // What was typed stays for the next one that is looked at.
    if let (Some(old), Some(new)) = (&w.starter, &mut made) && !old.name.text.trim().is_empty() { new.name = TextEdit::new(old.name.text.clone()) }
    w.shown = Shown::words(words.iter().skip(1).cloned().collect(), Default::default());
    (w.pick, w.words, w.tags, w.starter, w.trouble, w.page) = (p, words, tags, made, trouble, true);
    tx.scroll_to("template-page", 0.0, 0.0);
}

/// Begins what is picked.
pub fn go(s: &mut App, tx: &mut Tx) {
    let Some(Over::Templates(w)) = &s.over else { return };
    if w.trouble.is_some() { return }
    if w.starter.is_some() { go_project(s, tx) } else { go_note(s, tx) }
}

fn go_project(s: &mut App, tx: &mut Tx) {
    let Some(Over::Templates(w)) = &s.over else { return };
    let Some(x) = &w.starter else { return };
    let Ok(due) = starter::day(s, x) else { return };
    let Some(Over::Templates(w)) = s.over.take() else { return };
    let Some(x) = &w.starter else { return };
    let space = s.home();
    let name = match x.name.text.trim() {
        "" if s.folders.iter().any(|f| f.space == space && f.name == x.old.name && !s.is_template(Some(f.id))) => starter::again(s, &x.old.name),
        "" => x.old.name.clone(),
        n => n.to_owned(),
    };
    let (id, count, drawn) = starter::copy(s, x, To { name: name.clone(), parent: None, space, dates: due.map_or(Dates::None, Dates::Until) });
    s.change_folder(id, |f| (f.project, f.due) = (Some(Health::Unsaid), due));
    if s.phone.get() { s.look_in(Scope::Folder(id)); s.visit(apps::Page::Project(id), tx) } else { s.go(Scope::Folder(id)) }
    s.say(format!("{name} is ready, with {}", crate::tags::many(count)), Some(Undo::Started(id, drawn)), tx);
}

fn go_note(s: &mut App, tx: &mut Tx) {
    let Some(Over::Templates(w)) = s.over.take() else { return };
    let Win { into, words, tags, .. } = *w;
    // Another device may have written in it, or taken it away.
    let into = match into {
        Into::Open(id) if untouched(s) == Some(id) => into,
        Into::Here(id) if s.open.as_ref().is_some_and(|h| h.id == id) && !s.reads() => into,
        _ => Into::New,
    };
    match into {
        Into::Here(_) => {
            s.doc.paste(words.into_iter().skip(1).collect(), tx.clock());
            editor::take_back(s, tx);
            return editor::after(s, None, tx);
        }
        Into::New => s.new_note(tx),
        Into::Open(_) => {}
    }
    s.doc.become_like(words, tx.clock());
    if let Some(b) = s.doc.blocks().first().map(|b| (b.id, b.edit.text.len())) {
        // The first thing to write is what it is about.
        s.doc.select(Sel { anchor: Pos { id: b.0, at: 0 }, head: Pos { id: b.0, at: b.1 } }, false);
    }
    crate::vim::write(s);
    // Before the tags, which are saved at once with the title it has by then.
    editor::after(s, None, tx);
    if !tags.is_empty() && let Some(id) = s.open.as_ref().map(|h| h.id) {
        s.place(id, |h| for t in &tags { if !h.tags.contains(t) { h.tags.push(t.clone()) } });
    }
}

fn edit(s: &mut App, tx: &mut Tx) {
    let Some(Over::Templates(w)) = &s.over else { return };
    let p = w.pick;
    s.over = None;
    match p {
        Pick::Ready(_) => {}
        Pick::Note(id) => { if let Some(f) = s.note(id).and_then(|h| h.folder) { s.look_in(Scope::Folder(f)) } s.read_note(id, tx) }
        Pick::Folder(id) => s.go(Scope::Folder(id)),
    }
}

// What it looks like.

/// Its symbol, its name, and what it is for.
fn about(s: &App, p: Pick) -> (&'static rune::Icon, String, String) {
    let many = s.shown_spaces().len() > 1;
    let from = |space: Id| if many { format!("Saved in {}", s.space_name(space)) } else { "Saved by you".to_owned() };
    let from = |space: Id| if !many && space.is_some() { format!("Saved in {}", s.space_name(space)) } else { from(space) };
    match p {
        Pick::Ready(key) => READY.iter().find(|r| r.key == key).map_or((&icons::TEMPLATE, String::new(), String::new()), |r| (&apps::canvas::shape(r.icon).icon, r.name.into(), r.about.into())),
        Pick::Note(id) => s.note(id).map_or((&icons::NOTES, String::new(), String::new()), |h| (&icons::NOTES, title(h).to_owned(), from(h.space))),
        Pick::Folder(id) => s.folder(id).map_or((&icons::FOLDER, String::new(), String::new()), |f| (&icons::FOLDER, f.name.clone(), from(f.space))),
    }
}

fn key_of(p: Pick) -> String {
    match p { Pick::Ready(k) => format!("template-{k}"), Pick::Note(id) | Pick::Folder(id) => format!("template-{id:x}") }
}

fn list(s: &App, w: &Win, t: Theme) -> El {
    let one = |p: Pick| {
        let (i, name, about) = about(s, p);
        let on = !t.phone && w.pick == p;
        let r = if t.phone { row().key(key_of(p)).w_full().min_h(60.0).px(10.0).py(9.0).gap(12.0).items_center().radius(10.0).press_fill(t.wash).role("option").a11y_selected(false) } else { ui::choice(t, key_of(p), on, 36.0) };
        let r = r.label(name.clone()).focusable(true).focus_ring(2.0, -2.0, t.ink).cursor(rune::Cursor::Pointer)
            .on_press(move |s: &mut App, tx: &mut Tx| pick(s, p, tx)).child(icon(i, if t.phone { 20.0 } else { 17.0 }).color(if on { t.ink } else { t.soft }));
        if t.phone {
            r.child(col().grow(1.0).min_w(0.0).gap(1.0).child(text(name).font(theme::UI_ON).color(t.ink).w_full().truncate()).child(text(about).font(theme::UI_SMALL).color(t.soft).w_full().wrap()))
                .child(icon(&icons::CHEV, 16.0).color(t.soft))
        } else {
            r.child(text(name).font(if on { theme::UI_ON } else { theme::UI }).color(t.ink).grow(1.0).min_w(0.0).truncate())
        }
    };
    let own = own(s, w.projects);
    let head = |x: &'static str| ui::label(t, x).px(10.0).pt(14.0).pb(6.0);
    let how = if w.projects { "Open the menu of a project or folder and press Save as template. It shows up here." } else { "Open the menu of a note and press Save as template. It shows up here." };
    let none = own.is_empty();
    let mine: Vec<El> = own.into_iter().map(|x| one(if w.projects { Pick::Folder(x.0) } else { Pick::Note(x.0) })).collect();
    let made: Vec<El> = READY.iter().filter(|r| r.days.is_some() == w.projects).map(|r| one(Pick::Ready(r.key))).collect();
    // Until there are some, what is ready-made is what somebody came for.
    let yours = col().w_full().child(head("Yours")).children(mine).children(none.then(|| ui::small(t, how).px(10.0).w_full().wrap()));
    let ready = col().w_full().child(head("Ready-made")).children(made);
    let all = if none { [ready, yours] } else { [yours, ready] };
    ui::scroll("template-list", col().w_full().px(8.0).pb(18.0).focus_group().children(all))
}

fn kinds(t: Theme, projects: bool) -> El {
    ui::seg(t, "Templates for", [("templates-notes", "Notes", !projects, |s: &mut App, tx: &mut Tx| turn(s, false, tx)), ("templates-projects", "Projects", projects, |s: &mut App, tx: &mut Tx| turn(s, true, tx))])
}

pub fn view(s: &App, w: &Win, t: Theme, win: (f32, f32)) -> El {
    let close = || tool("window-close", &icons::X, "Close", t).on_press(over::close);
    if t.phone {
        return ui::whole(s, t, win, 980.0, FOLDER, |(wide, _)| if w.page {
            let back = tool("templates-back", &icons::LEFT, "All templates", t).on_press(|s: &mut App| if let Some(w) = state(s) { w.page = false });
            let (_, name, _) = about(s, w.pick);
            col().child(row().w_full().h(56.0).px(8.0).gap(4.0).items_center().child(back).child(text(name).font(theme::UI_HEAD).color(t.ink).grow(1.0).min_w(0.0).truncate()).child(close()))
                .child(ui::hair(t)).child(page(s, w, t, wide))
        } else {
            col().child(row().w_full().h(56.0).pl(18.0).pr(8.0).items_center().child(ui::title(t, FOLDER).grow(1.0)).child(close()))
                .child(el().w_full().px(16.0).pb(6.0).child(kinds(t, w.projects))).child(list(s, w, t))
        });
    }
    let side = if win.0 < 900.0 { 236.0 } else { 272.0 };
    let wide = 940.0f32.min(t.room.free(win).1.0 - 40.0);
    let left = col().w(side).h_full().border_sides([0.0, 1.0, 0.0, 0.0], t.hair).fill(t.bg.alpha(0.5))
        .child(ui::title(t, FOLDER).px(20.0).pt(20.0).pb(14.0)).child(el().w_full().px(14.0).pb(10.0).child(kinds(t, w.projects))).child(ui::hair(t)).child(list(s, w, t));
    let right = col().grow(1.0).min_w(0.0).h_full().child(page(s, w, t, wide - side)).child(el().absolute(wide - side - 46.0, 14.0).child(close()));
    ui::window(t, win, (940.0, 660.0), true, FOLDER, row().child(left).child(right))
}

/// What is picked: what it is, what is in it, and the button that begins it.
fn page(s: &App, w: &Win, t: Theme, wide: f32) -> El {
    let pad = if t.phone { 20.0 } else { 30.0 };
    let (i, name, about) = about(s, w.pick);
    let head = if t.phone { text(about).font(theme::UI).color(t.soft).w_full().wrap().px(pad).pt(14.0) } else {
        row().w_full().px(pad).pt(24.0).pr(60.0).gap(14.0).items_start().child(el().size(42.0, 42.0).radius(11.0).fill(t.wash).center().child(icon(i, 22.0).color(t.ink)))
            .child(col().grow(1.0).min_w(0.0).gap(2.0).child(text(name).font(theme::UI_TITLE).color(t.ink).w_full().wrap().max_lines(2)).child(text(about).font(theme::UI).color(t.soft).w_full().wrap()))
    };
    let fields = w.starter.as_ref().map(|x| fields(s, x, t, wide - 2.0 * pad).px(pad).pt(18.0));
    let ready = w.trouble.is_none() && w.starter.as_ref().is_none_or(|x| starter::day(s, x).is_ok());
    let body = match (&w.starter, &w.trouble) {
        (_, Some(e)) => text(e.clone()).font(theme::UI).color(t.red).w_full().wrap(),
        (Some(x), _) => contents(s, x, t),
        _ => crate::see::still(s, t, &w.shown, wide - 2.0 * pad),
    };
    let go = ui::primary(t, "template-go", if w.starter.is_some() { "Create project" } else { "Use this template" });
    let go = if ready { go.on_press(go_now) } else { go.disabled(true).opacity(0.5) };
    let change = (!matches!(w.pick, Pick::Ready(_))).then(|| ui::plain(t, "template-edit", "Edit template").on_press(edit));
    let foot = row().w_full().px(pad).py(14.0).gap(12.0).items_center().justify_end().children(change).child(if t.phone { go.grow(1.0) } else { go });
    col().w_full().grow(1.0).min_h(0.0).child(head).children(fields)
        .child(el().w_full().pt(18.0).child(ui::hair(t)))
        .child(ui::scroll("template-page", el().w_full().px(pad).pt(20.0).pb(30.0).child(body)))
        .child(ui::hair(t)).child(foot)
}

fn go_now(s: &mut App, tx: &mut Tx) {
    go(s, tx);
}

fn typed(s: &mut App) -> Option<&mut Starter> {
    state(s)?.starter.as_mut()
}

fn fields(s: &App, x: &Starter, t: Theme, wide: f32) -> El {
    let today = i64::from(s.wall().day());
    let narrow = wide < 420.0;
    let one = |words: &'static str, b: El| if narrow { col().w_full() } else { col().flex_basis(0.0).grow(1.0).min_w(0.0) }.gap(6.0).child(ui::label(t, words)).child(b);
    let name = ui::input(&x.name, "template-name", &x.old.name, t).on_edit_opt(|s: &mut App| typed(s).map(|x| &mut x.name)).on_submit(go_now);
    let day = ui::input(&x.day, "template-day", "14 Nov, in 3 months", t).on_edit_opt(|s: &mut App| typed(s).map(|x| &mut x.day)).on_submit(go_now);
    let (name, day) = (one("Project name", ui::boxed(t, None, x.name.focused, name)), one("Due date", ui::boxed(t, Some(&icons::CALENDAR), x.day.focused, day)));
    let due = starter::day(s, x);
    let said = match due {
        Err(()) => "Try 14 Nov, 14.11.2026 or in 3 months".to_owned(),
        Ok(None) => "Without a due date, nothing in it gets a date.".to_owned(),
        Ok(Some(d)) => {
            let first = starter::new_days(s, x, d).values().min().map(|f| if i64::from(*f) == today { " The first task is due today.".to_owned() } else { format!(" The first task is due {}.", when::day_words(i64::from(*f), today)) });
            format!("Due {}.{}", when::day_words(i64::from(d), today), first.unwrap_or_default())
        }
    };
    let both = if narrow { col().w_full().gap(12.0).child(name).child(day) } else { row().w_full().gap(14.0).items_start().child(name).child(day) };
    col().w_full().gap(9.0).child(both).child(text(said).font(theme::UI_SMALL).color(if due.is_err() { t.red } else { t.soft }).w_full().wrap().role("status"))
}

/// The notes, cards and events of a project, with the days they get.
fn contents(s: &App, x: &Starter, t: Theme) -> El {
    let today = i64::from(s.wall().day());
    let map = starter::day(s, x).ok().flatten().map(|d| starter::new_days(s, x, d)).unwrap_or_default();
    let day = |d: Option<i32>| d.and_then(|d| map.get(&d)).map(|d| text(when::day_words(i64::from(*d), today)).font(theme::UI_SMALL).color(t.soft).shrink_by(0.0));
    let line = |lead: El, words: String, d: Option<i32>| row().w_full().min_h(30.0).py(4.0).gap(10.0).items_start().child(lead).child(text(words).font(theme::UI).color(t.ink).grow(1.0).min_w(0.0).wrap()).children(day(d));
    let head = |w: &str| text(w.to_owned()).font(theme::UI_PART_SMALL).color(t.ink).w_full().wrap().pb(4.0);
    let (mut out, mut cards, mut events, mut canvases) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for p in &x.parts {
        if p.drawn.is_some() { canvases.push(line(el().h(20.0).center().child(icon(&icons::CANVAS, 15.0).color(t.soft)), p.name.clone(), None)) }
        let Some((h, blocks)) = &p.note else { continue };
        let own = h.date.and_then(|d| i32::try_from(d.day).ok());
        let mark = |i| el().h(20.0).center().child(icon(i, 15.0).color(t.soft));
        if h.status.is_some() { cards.push(line(mark(&icons::KANBAN), p.name.clone(), own)) } else if own.is_some() { events.push(line(mark(&icons::CALENDAR), p.name.clone(), own)) }
        let tasks: Vec<El> = blocks.iter().filter_map(|(d, _)| {
            let Kind::Todo { plan: Plan { day, .. }, level, .. } = d.kind else { return None };
            if d.text.trim().is_empty() { return None }
            let b = el().h(20.0).center().ml(18.0 * f32::from(level)).child(el().size(15.0, 15.0).radius(5.0).border(1.5, t.soft.alpha(0.75)));
            Some(line(b, d.text.trim().to_owned(), day))
        }).collect();
        if (h.status.is_some() || own.is_some()) && tasks.is_empty() { continue }
        // The first thing it says, when there is nothing to do in it.
        let words = blocks.iter().skip(1).map(|(d, _)| d.text.trim()).find(|w| !w.is_empty()).filter(|_| tasks.is_empty()).map(|w| ui::small(t, w.to_owned()).w_full().wrap().max_lines(2));
        out.push(col().w_full().child(head(&p.name)).children(tasks).children(words));
    }
    let part = |name: &str, all: Vec<El>| (!all.is_empty()).then(|| col().w_full().child(head(name)).children(all));
    let (a, b, c) = (part("Cards on its board", cards), part("In the calendar", events), part("Canvases", canvases));
    let none = out.is_empty() && a.is_none() && b.is_none() && c.is_none();
    col().w_full().gap(20.0).children(out).children(a).children(b).children(c).children(none.then(|| ui::small(t, "There is nothing in this template yet.")))
}

/// Over a new note, until something is written in it.
pub fn offer(s: &App, t: Theme) -> Option<El> {
    untouched(s).filter(|_| s.peek.is_none() && !s.open.as_ref().is_some_and(|h| s.is_template(h.folder)))?;
    Some(row().w_full().max_w(t.page_w()).px(t.pad()).pt(18.0).child(ui::outline_with(t, "note-template", &icons::TEMPLATE, "Start from a template").h(t.tap(32.0)).on_press(|s: &mut App, tx: &mut Tx| open(s, false, tx))))
}

/// Over the notes of a template for projects.
pub fn list_button(s: &App, t: Theme, id: u64) -> Option<El> {
    s.folder(id).filter(|f| f.parent.and_then(|p| s.folder(p)).is_some_and(|p| p.templates))?;
    Some(ui::outline_with(t, "template-use", &icons::TEMPLATE, "New project from this").h(t.tap(30.0)).on_press(move |s: &mut App, tx: &mut Tx| from_folder(s, id, tx)))
}

/// Over a note that is a template, so that nobody fills in the template by mistake.
pub fn bar(s: &App, t: Theme) -> Option<El> {
    let h = s.open.as_ref().filter(|h| h.trashed.is_none() && s.is_template(h.folder))?;
    let (id, whole) = (h.id, s.is_note_template(h));
    let says = if whole { if t.phone { "This is a template." } else { "This is a template. Change it here, or start a note from it." }.to_owned() } else {
        let name = h.folder.and_then(|f| s.path(f).into_iter().skip_while(|x| s.folder(*x).is_none_or(|f| !f.templates)).nth(1)).map(|f| s.folder_name(Some(f)).to_owned());
        name.map_or_else(|| "This is part of a template.".to_owned(), |n| format!("This is part of the template {n}."))
    };
    let go = whole.then(|| ui::outline(t, "template-use", "New note from this").h(t.tap(30.0)).on_press(move |s: &mut App, tx: &mut Tx| from_note(s, id, tx)));
    let words = text(says).font(theme::UI).color(t.ink).grow(1.0).min_w(0.0).wrap();
    let r = row().w_full().px(if t.phone { 16.0 } else { 18.0 }).py(9.0).gap(12.0).items_center().fill(t.wash);
    Some(r.child(icon(&icons::TEMPLATE, 17.0).color(t.soft)).child(words).children(go))
}

/// A new note from a template, without the window.
pub fn from_note(s: &mut App, id: u64, tx: &mut Tx) {
    s.save_now();
    // It goes where new notes go, and not among the templates.
    if s.is_template(s.new_goes_to()) { s.go(Scope::Inbox) }
    open_for(s, false, Into::New, tx);
    pick(s, Pick::Note(id), tx);
    go(s, tx);
}

/// The window with one project picked.
pub fn from_folder(s: &mut App, id: u64, tx: &mut Tx) {
    open_for(s, true, Into::New, tx);
    pick(s, Pick::Folder(id), tx);
}
