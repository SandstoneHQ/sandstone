//! A folder that is a project has a page about how it goes: how long there is, what is late, what waits for a client,
//! what comes next, who is in it and its files. All of that is drawn from the notes in it, and what there is none of
//! isn't shown. One more page has all projects under each other.

use std::collections::{HashMap, HashSet};

use rune::{Color, El, Tx, col, el, icon, row, text};

use crate::app::App;
use crate::apps::{self, Id, Page, dot, tasks};
use crate::files::Att;
use crate::library::{Scope, title};
use crate::popup::At;
use crate::share::What;
use crate::store::{Folder, Head};
use crate::theme::{self, Theme};
use crate::{icons, list, people, popup, see, share, ui, when};

/// The one thing somebody says about it themselves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    /// Nothing yet.
    Unsaid,
    Fine,
    Careful,
    Stuck,
}

pub const HEALTH: [Health; 3] = [Health::Fine, Health::Careful, Health::Stuck];

impl Health {
    pub fn write(self) -> &'static str {
        match self { Health::Unsaid => "on", Health::Fine => "fine", Health::Careful => "careful", Health::Stuck => "stuck" }
    }

    /// A word from a newer version still makes it a project.
    pub fn read(s: &str) -> Health {
        HEALTH.into_iter().find(|h| h.write() == s).unwrap_or(Health::Unsaid)
    }

    pub fn name(self) -> &'static str {
        match self { Health::Unsaid => "", Health::Fine => "On track", Health::Careful => "At risk", Health::Stuck => "Blocked" }
    }

    pub(crate) fn color(self, t: Theme) -> Color {
        match self { Health::Unsaid => t.soft, Health::Fine => t.green, Health::Careful => t.yellow, Health::Stuck => t.red }
    }
}

/// What makes a note an update on its project: how it goes, who wrote that and when.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Update {
    pub health: Health,
    pub by: i64,
    pub at: i64,
}

impl Update {
    pub fn write(self) -> String {
        format!("{} {} {}", self.health.write(), self.by, self.at)
    }

    pub fn read(s: &str) -> Option<Update> {
        let mut p = s.split(' ');
        Some(Update { health: Health::read(p.next()?), by: p.next()?.parse().ok()?, at: p.next()?.parse().ok()? })
    }
}

/// A file in a note.
#[derive(Clone, Debug, PartialEq)]
pub struct Attached {
    pub note: u64,
    pub name: String,
    pub file: Att,
}

#[derive(Default)]
pub struct Projects {
    pub files: Vec<Attached>,
    /// Which reading of them is wanted.
    pub asked: u64,
    /// Another page was opened, so it begins at its top.
    top: bool,
    pub(crate) draft: crate::updates::Draft,
}

/// What comes next: a note with a date, or a task by its place in `Tasks::all`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Thing {
    Note(u64),
    Task(usize),
}

/// What there is to say about a project.
#[derive(Debug, Default)]
pub struct Facts {
    /// The day it has to be finished.
    pub due: Option<i32>,
    /// The last day there is anything on, for one without a due date.
    pub end: Option<i32>,
    /// How many of its tasks and cards are done, and how many it has.
    pub done: (usize, usize),
    pub open: usize,
    /// How many are late, with those that wait for somebody.
    pub late_all: usize,
    pub late: Vec<Thing>,
    /// What is for a guest, or for whoever looks when they are one.
    pub waits: Vec<(i64, Vec<usize>)>,
    pub next: Vec<(i32, Thing)>,
    /// Tasks that nobody gave a day.
    pub free: Vec<usize>,
}

impl apps::Apps {
    /// What somebody is writing about a project.
    pub fn projects_draft(&self) -> &str {
        &self.projects.draft.words.text
    }
}

impl App {
    pub fn is_project(&self, folder: u64) -> bool {
        self.folder(folder).is_some_and(|f| f.project.is_some()) && !self.is_template(Some(folder))
    }

    /// Those of the space that is open.
    pub fn projects(&self) -> impl Iterator<Item = &Folder> {
        self.folders.iter().filter(|f| f.project.is_some() && self.shown().has(f.space) && !self.is_template(Some(f.id)))
    }

    /// The list of notes is shown, beside a note or beside the page of a project.
    pub fn with_list(&self) -> bool {
        matches!(self.apps.page, Page::Notes | Page::Project(_))
    }

    /// Reads again what the pages about projects show.
    pub(crate) fn ask_projects(&mut self) {
        self.ask_tasks();
        self.apps.projects.asked += 1;
        self.saver.attached(self.apps.projects.asked);
    }

    pub(crate) fn attached_came(&mut self, n: u64, all: Vec<Attached>) -> bool {
        let p = &mut self.apps.projects;
        p.asked == n && std::mem::replace(&mut p.files, all) != p.files
    }
}

/// Its page, beside the list of its notes.
pub(crate) fn show(s: &mut App, id: u64) {
    if s.apps.page == Page::Project(id) {
        return;
    }
    crate::way::leave(s, true, &mut Tx::default());
    s.save_now();
    crate::editor::let_go(s);
    crate::vim::left(s);
    (s.left, s.past, s.web, s.seek, s.link, s.picked, s.letters) = (true, None, None, None, None, None, 0);
    (s.apps.page, s.apps.projects.top) = (Page::Project(id), true);
    tasks::opened(s);
    s.look_again();
}

/// Not to the top: it is shown as it was.
pub(crate) fn stay(s: &mut App) {
    s.apps.projects.top = false;
}

pub fn poll(s: &mut App, tx: &mut Tx) {
    if std::mem::take(&mut s.apps.projects.top) { tx.scroll_to_instant(apps::SCROLL, 0.0, 0.0) }
}

/// The page can't be about a folder that went, or that is only notes again.
pub(crate) fn settle(s: &mut App) {
    if let Page::Project(id) = s.apps.page && !s.is_project(id) && !s.phone.get() {
        s.apps.page = Page::Notes;
    }
}

pub fn facts(s: &App, folder: u64) -> Facts {
    facts_of(s, folder, |_| true)
}

/// The same without the notes that somebody may not know of.
pub(crate) fn facts_of(s: &App, folder: u64, seen: impl Fn(&Head) -> bool) -> Facts {
    let mut out = Facts { due: s.folder(folder).and_then(|f| f.due), ..Facts::default() };
    let today = s.wall().day();
    let heads: HashMap<u64, &Head> = s.notes_in(Some(folder)).filter(|h| seen(h)).map(|h| (h.id, h)).collect();
    let guests: HashSet<i64> = s.folder(folder).into_iter().flat_map(|f| s.guests_of(folder, f.space, Some(folder))).map(|g| g.0.id).collect();
    let dates: Vec<(i32, u16, u64)> = heads.values().filter_map(|h| h.date.map(|d| {
        // What comes back is there with its next time, and what goes on for days until its last.
        let day = crate::times::first(h, i64::from(today), i64::MAX / 4).map_or(d.day, |x| x.0);
        (i32::try_from(day).unwrap_or(0), d.minute.unwrap_or(0), h.id)
    })).collect();
    let done = |id: &u64| heads.get(id).and_then(|h| s.column(h)).is_some_and(|c| c.stage == crate::stage::Stage::Done);
    let cards = heads.values().filter(|h| s.column(h).is_some());
    let (ticked, tasks) = tasks::done_in(s, |n| heads.contains_key(&n));
    out.done = cards.fold((ticked, tasks), |n, h| (n.0 + usize::from(done(&h.id)), n.1 + 1));
    let mut late: Vec<(i32, Thing)> = heads.values().filter(|h| crate::details::late(s, h)).filter_map(|h| Some((i32::try_from(h.date?.day).ok()?, Thing::Note(h.id)))).collect();
    out.late_all = late.len();
    let mut next: Vec<(i32, u16, Thing)> = dates.iter().filter(|d| d.0 >= today && !done(&d.2) && !late.iter().any(|l| l.1 == Thing::Note(d.2))).map(|d| (d.0, d.1, Thing::Note(d.2))).collect();
    let mut last = None;
    let mut waits: HashMap<i64, Vec<(i32, usize)>> = HashMap::new();
    for x in tasks::open_in(s, |n| heads.contains_key(&n)) {
        out.open += usize::from(!x.done);
        out.late_all += usize::from(x.late && !x.done);
        if !x.repeats { last = last.max(x.day) }
        let day = x.day.unwrap_or(i32::MAX);
        if let Some(who) = x.who.iter().find(|p| guests.contains(p)) {
            waits.entry(*who).or_default().push((day, x.at));
        } else if x.late {
            late.push((day, Thing::Task(x.at)));
        } else if let Some(d) = x.day {
            next.push((d, x.minute.unwrap_or(1440), Thing::Task(x.at)));
        } else {
            out.free.push(x.at);
        }
    }
    next.sort_by_key(|x| (x.0, x.1, match x.2 { Thing::Note(id) => (0, id), Thing::Task(i) => (1, i as u64) }));
    out.next = next.into_iter().map(|x| (x.0, x.2)).collect();
    let sorted = |mut v: Vec<(i32, usize)>| { v.sort_unstable(); v.into_iter().map(|x| x.1).collect::<Vec<_>>() };
    late.sort_by_key(|x| (x.0, match x.1 { Thing::Note(id) => (0, id), Thing::Task(i) => (1, i as u64) }));
    out.late = late.into_iter().map(|x| x.1).collect();
    out.waits = waits.into_iter().map(|(who, v)| (who, sorted(v))).collect();
    out.waits.sort_by_cached_key(|(who, _)| (!s.is_me(*who), crate::words::fold(&s.called(*who)), *who));
    // What is in the calendar says more about when it ends than a task does.
    let ahead = dates.iter().map(|d| d.0).filter(|d| *d >= today).max();
    out.end = ahead.or(last.filter(|d| *d >= today)).or(dates.iter().map(|d| d.0).max()).or(last);
    out
}

impl Facts {
    /// Its due date has passed and there is something left to do.
    pub fn is_late(&self, today: i32) -> bool {
        self.due.is_some_and(|d| d < today) && self.done.0 < self.done.1
    }

    /// How long there is until its due date, or how late it is.
    pub fn left(&self, today: i32) -> String {
        match self.due {
            Some(d) if self.is_late(today) => if today - d == 1 { "1 day late".into() } else { format!("{} days late", today - d) },
            Some(d) => left(d, today),
            None => "No due date".into(),
        }
    }

    /// The same where nothing beside it says that it is due: "Due 3 days ago", and not only "3 days ago".
    pub fn alone(&self, today: i32) -> String {
        let said = self.left(today);
        match self.due {
            Some(d) if d - today < 2 && !self.is_late(today) => format!("Due {}", said.to_lowercase()),
            _ => said,
        }
    }
}

/// "159 days to go".
pub fn left(day: i32, today: i32) -> String {
    match day - today {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        -1 => "Yesterday".into(),
        n if n > 0 => format!("{n} days to go"),
        n => format!("{} days ago", -n),
    }
}

fn words(day: i32, s: &App) -> String {
    when::day_words(i64::from(day), i64::from(s.wall().day()))
}

/// How many of a list are shown before it only says how many more there are.
const MOST: usize = 7;

pub fn view(s: &App, t: Theme, id: u64, room: (f32, f32)) -> El {
    let Some(f) = s.folder(id) else {
        return apps::scroll(col().w_full().items_center().pt(120.0).child(text("This folder isn\u{2019}t here any more").font(theme::UI).color(t.soft)));
    };
    let x = facts(s, id);
    let w = (room.0 - if t.phone { 40.0 } else { 56.0 }).min(720.0);
    let mut head = col().w_full().pt(if t.phone { 8.0 } else { 20.0 }).pb(4.0).gap(6.0)
        .child(text(f.name.clone()).font(theme::UI_BIG).color(t.ink).w_full().wrap_anywhere().role("heading"));
    let may = s.may_change_folder(f);
    let now = f.project.unwrap_or(Health::Unsaid);
    let columns = board(s, t, id);
    let some = columns.is_some();
    let drawn: Vec<u64> = s.inside(id).into_iter().flat_map(|f| s.canvases_of(f)).map(|c| c.id).collect();
    let inside: HashSet<u64> = s.notes_in(Some(id)).map(|h| h.id).collect();
    let files: Vec<&Attached> = s.apps.projects.files.iter().filter(|a| inside.contains(&a.note)).collect();
    let said = crate::updates::part(s, t, id);
    let nothing = x.next.is_empty() && x.late.is_empty() && x.waits.is_empty() && x.free.is_empty() && !some && files.is_empty() && drawn.is_empty() && s.apps.tasks.read;
    // A new one says what to begin with. How it goes, and everything else, comes with the first thing in it.
    if nothing && inside.is_empty() && now == Health::Unsaid && said.is_none() && s.may_add(f.space, Some(id)) {
        let due = if x.due.is_some() { due_line(s, t, id, &x, may) } else { None };
        let page = col().w(w).pb(if t.phone { crate::phone::end(s) } else { 48.0 }).child(head.children(due)).child(begin(s, t, id, f.space, may && x.due.is_none()));
        return apps::scroll(row().w_full().justify_center().child(page));
    }
    head = head.children(due_line(s, t, id, &x, may)).children(bar(t, x.done, w));
    let health = row().pt(8.0).gap(6.0).items_center().flex_wrap().children(HEALTH.into_iter().filter(|h| may || *h == now).map(|h| chip(t, id, h, h == now, may)));
    head = head.children((may || now != Health::Unsaid).then_some(health));
    if s.may_add(f.space, Some(id)) {
        head = head.child(row().w_full().pt(12.0).gap(8.0).flex_wrap()
            .children(s.has_app(Id::Tasks).then(|| ui::outline_with(t, "project-task", &icons::PLUS, "Task").label("New task").on_press(move |s: &mut App, tx: &mut Tx| popup::name(s, popup::Naming::Task(Some(id), None), At::Key("project-task".into()), tx))))
            .children(s.has_app(Id::Calendar).then(|| ui::outline_with(t, "project-event", &icons::PLUS, "Event").label("New event").on_press(move |s: &mut App, tx: &mut Tx| apps::calendar::ask(s, Some(id), At::Key("project-event".into()), tx))))
            .children(s.has_app(Id::Kanban).then(|| ui::outline_with(t, "project-card", &icons::PLUS, "Card").label("New card").on_press(move |s: &mut App, tx: &mut Tx| apps::lanes::add_from(s, Some(id), tx))))
            // A phone has a button for that at the bottom.
            .children((!t.phone).then(|| ui::outline_with(t, "project-note", &icons::PLUS, "Note").label("New note").on_press(move |s: &mut App, tx: &mut Tx| if let Some(at) = s.folder(id).map(|f| (f.space, Some(id))) { s.note_at(at, |_| (), tx) })))
            .children(s.has_app(Id::Canvas).then(|| ui::outline_with(t, "project-canvas", &icons::PLUS, "Canvas").label("New canvas").on_press(move |s: &mut App, tx: &mut Tx| if let Some(space) = s.folder(id).map(|f| f.space) { apps::canvas::place::ask(s, space, Some(id), At::Key("project-canvas".into()), tx) })))
            .child(ui::outline_with(t, "project-update", &icons::PEN, "Write an update").on_press(move |s: &mut App, tx: &mut Tx| crate::updates::open(s, id, tx))));
    }
    let mut page = col().w(w).pb(if t.phone { crate::phone::end(s) } else { 48.0 }).child(head).children(said);
    let part = |name: String, red: bool| el().w_full().pt(26.0).pb(4.0).child(text(name.clone()).font(theme::UI_PART).color(if red { t.red } else { t.ink }).role("heading"));
    let more = |n: usize, key: &'static str| (n > MOST).then(|| ui::plain(t, key, &format!("{} more", n - MOST)).ml(-12.0)
        .on_press(move |s: &mut App, tx: &mut Tx| if s.has_app(Id::Tasks) { apps::show_in(s, Id::Tasks, id, tx) } else { s.open_app(Id::Tasks, tx) }));
    if !x.late.is_empty() {
        page = page.child(part("Late".into(), true)).children(x.late.iter().take(MOST).map(|n| match n {
            Thing::Task(i) => tasks::line(s, t, *i),
            Thing::Note(id) => event(s, t, *id, None, None),
        })).children(more(x.late.len(), "more-late"));
    }
    for (who, all) in &x.waits {
        let name = if s.is_me(*who) { "For you".into() } else { format!("Waiting for {}", s.called(*who)) };
        page = page.child(part(name, false)).children(all.iter().take(MOST).map(|i| tasks::line(s, t, *i))).children((all.len() > MOST).then(|| ui::small(t, format!("And {} more", all.len() - MOST)).pt(8.0)));
    }
    if !x.next.is_empty() {
        page = page.child(part("Next".into(), false)).children(x.next.iter().take(MOST).map(|(d, n)| match n {
            Thing::Task(i) => tasks::line(s, t, *i),
            Thing::Note(id) => event(s, t, *id, Some(*d), None),
        })).children(more(x.next.len(), "more-next"));
    }
    if !x.free.is_empty() {
        page = page.child(part(if x.next.is_empty() && x.late.is_empty() && x.waits.is_empty() { "Tasks" } else { "Without a day" }.into(), false)).children(x.free.iter().take(MOST).map(|i| tasks::line(s, t, *i))).children(more(x.free.len(), "more-free"));
    }
    page = page.children(columns.map(|b| col().w_full().child(part("On the board".into(), false)).child(b)));
    if !drawn.is_empty() {
        page = page.child(part("Canvases".into(), false)).child(row().w_full().pt(4.0).gap(8.0).flex_wrap().children(drawn.iter().filter_map(|c| apps::canvas::place::chip(s, t, *c))));
    }
    if !files.is_empty() {
        page = page.child(part("Files".into(), false)).child(row().w_full().pt(4.0).gap(8.0).flex_wrap().children(files.iter().enumerate().map(|(i, a)| file(t, i, a))));
    }
    let who = company(s, f);
    if !who.is_empty() {
        page = page.child(part("People".into(), false)).child(row().w_full().pt(4.0).gap(if t.phone { 14.0 } else { 18.0 }).flex_wrap().children(who.iter().map(|(p, guest)| {
            row().h(30.0).max_w(260.0).gap(8.0).items_center().child(people::mark(s, *p, 24.0)).child(text(s.called(*p)).font(theme::UI).color(t.ink).min_w(0.0).shrink().truncate()).children(guest.then(|| ui::small(t, "guest")))
        })));
        let names: Vec<String> = who.iter().filter(|x| x.1 && !s.is_me(x.0)).map(|x| s.called(x.0)).collect();
        if may && !names.is_empty() {
            page = page.child(text(format!("{} {} this page too.", both(&names), if names.len() == 1 { "sees" } else { "see" })).font(theme::UI_SMALL).color(t.soft).w_full().wrap().pt(8.0));
        }
    }
    if nothing {
        page = page.child(text("Nothing here yet. Add a task, an event or a card, and it shows up on this page.").font(theme::UI_LINE).color(t.soft).w_full().wrap().pt(22.0));
    }
    apps::scroll(row().w_full().justify_center().child(page))
}

/// What a project with nothing in it can begin with. All of a line takes the press.
fn begin(s: &App, t: Theme, id: u64, space: crate::spaces::Id, due: bool) -> El {
    let line = |key, i, name, about| ui::first(t, key, i, name, about);
    col().w_full().pt(22.0).gap(2.0)
        .child(text("Nothing is in this project yet. Begin with one of these.").font(theme::UI_LINE).color(t.soft).w_full().wrap().pb(8.0))
        .child(col().ml(-12.0).mr(-12.0).gap(2.0)
            .children(due.then(|| line("project-due", &icons::TIME, "Set a due date", "The page counts the days until then.")
                .on_press(move |s: &mut App, tx: &mut Tx| crate::details::due(s, id, At::Key("project-due".into()), tx))))
            .children(s.has_app(Id::Tasks).then(|| line("project-task", &icons::TASKS, "Add a task", "Something to do. It can have a day and a person who does it.")
                .on_press(move |s: &mut App, tx: &mut Tx| popup::name(s, popup::Naming::Task(Some(id), None), At::Key("project-task".into()), tx))))
            .children(s.has_app(Id::Kanban).then(|| line("project-card", &icons::KANBAN, "Add a card", "For work that goes through steps. Cards are on the board of this project.")
                .on_press(move |s: &mut App, tx: &mut Tx| apps::lanes::add_from(s, Some(id), tx))))
            .children(s.has_app(Id::Calendar).then(|| line("project-event", &icons::CALENDAR, "Add an event", "A meeting, a trip or anything else that happens on a day.")
                .on_press(move |s: &mut App, tx: &mut Tx| apps::calendar::ask(s, Some(id), At::Key("project-event".into()), tx))))
            .child(line("project-note", &icons::NOTES, "Write a note", "Plans, ideas and lists. It is saved in the folder of this project.")
                .on_press(move |s: &mut App, tx: &mut Tx| s.note_at((space, Some(id)), |_| (), tx))))
}

/// When it has to be finished and how long there is until then. Pressing it changes the day.
fn due_line(s: &App, t: Theme, id: u64, x: &Facts, may: bool) -> Option<El> {
    let Some(d) = x.due else {
        return may.then(|| row().pt(2.0).child(ui::outline_with(t, "project-due", &icons::CALENDAR, "Set a due date")
            .on_press(move |s: &mut App, tx: &mut Tx| crate::details::due(s, id, At::Key("project-due".into()), tx))));
    };
    let today = s.wall().day();
    let late = x.is_late(today);
    let r = row().key("project-due").h(t.tall(32.0)).ml(-8.0).px(8.0).gap(10.0).items_center().radius(8.0)
        .child(icon(&icons::CALENDAR, 16.0).color(if late { t.red } else { t.soft }))
        .child(text(format!("Due {}", words(d, s))).font(theme::UI_PART).color(t.ink)).child(text(x.left(today)).font(theme::UI_LINE).color(if late { t.red } else { t.soft }));
    Some(row().child(if may {
        r.hover_fill(t.wash).cursor(rune::Cursor::Pointer).role("button").label(format!("Due date, {}", words(d, s))).focusable(true).focus_ring(2.0, 0.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| crate::details::due(s, id, At::Key("project-due".into()), tx))
    } else { r }))
}

/// How far it is. Nothing without a task or a card.
fn bar(t: Theme, done: (usize, usize), w: f32) -> Option<El> {
    if done.1 == 0 { return None }
    Some(row().h(24.0).gap(12.0).items_center().child(line(t, done, (w - 110.0).clamp(80.0, 320.0)))
        .child(text(format!("{} of {} done", done.0, done.1)).font(theme::UI).color(t.soft)))
}

/// The line of it, as long as `wide`.
fn line(t: Theme, (done, all): (usize, usize), wide: f32) -> El {
    let full = if done == 0 { 0.0 } else { (wide * done as f32 / all as f32).max(6.0) };
    el().w(wide).h(6.0).shrink_by(0.0).radius(3.0).fill(t.chosen).clip_x().role("progressbar").label(format!("{done} of {all} done")).child(el().h(6.0).w(full).radius(3.0).fill(t.green))
}

fn chip(t: Theme, id: u64, h: Health, on: bool, may: bool) -> El {
    let b = crate::updates::chip(t, "", h, on);
    if !may { return b }
    b.hover_fill(t.wash).cursor(rune::Cursor::Pointer).role("radio").label(h.name()).checked(on).focusable(true).focus_ring(2.0, 1.0, t.ink)
        .on_press(move |s: &mut App| crate::back::folder(s, id, "Changed the status of a project", |f| f.project = Some(if f.project == Some(h) { Health::Unsaid } else { h })))
}

/// A note with a date, as wide as a task. Without a day it is a card that is late. On the page of somebody their own face says nothing.
pub(crate) fn event(s: &App, t: Theme, id: u64, day: Option<i32>, of: Option<i64>) -> El {
    let Some(h) = s.note(id) else { return el() };
    let name = title(h).to_owned();
    let start = h.date.and_then(|d| h.times.on(d, i64::from(day?))).filter(|_| !h.times.is_none());
    let at = h.date.filter(|_| start.is_none_or(|x| Some(x) == day.map(i64::from))).and_then(|d| h.times.hours(d)).map(|x| format!(", {x}")).unwrap_or_default();
    let card = s.column(h).is_some() && s.has_app(Id::Kanban);
    let when = match (day, h.date) { (Some(d), _) => format!("{}{at}", words(d, s)), (None, Some(d)) => crate::details::late_words(s, d), _ => String::new() };
    let given: Vec<i64> = crate::given::on(s, h).into_iter().filter(|p| Some(*p) != of).collect();
    let r = row().key(format!("event{id:x}")).w_full().min_h(t.tall(38.0)).gap(11.0).items_center().radius(4.0).hover_fill(t.wash).cursor(rune::Cursor::Pointer)
        .role("button").label(name.clone()).focusable(true).focus_ring(2.0, -1.0, t.ink).on_press(move |s: &mut App, tx: &mut Tx| crate::event::look(s, id, start, tx))
        .on_secondary_press(move |s: &mut App, p, tx| popup::open(s, popup::Menu::Note { id, at: At::Point([p.x, p.y]) }, tx))
        .child(el().size(17.0, 17.0).center().child(icon(if card { &icons::KANBAN } else { &icons::CALENDAR }, 16.0).color(t.soft)))
        .child(text(name).font(theme::UI_LINE).color(t.ink).grow(1.0).min_w(0.0).truncate())
        .children((!given.is_empty()).then(|| crate::given::faces(s, t, t.paper, &given, 20.0, 3).shrink_by(0.0)))
        .child(text(when).font(theme::UI_SMALL).color(if day.is_none() { t.red } else { t.soft }).pr(6.0));
    col().w_full().child(r).child(ui::hair(t))
}

/// How many notes are in each column.
fn board(s: &App, t: Theme, id: u64) -> Option<El> {
    let mut n: HashMap<&str, usize> = HashMap::new();
    for c in s.notes_in(Some(id)).filter_map(|h| s.column(h)) {
        *n.entry(c.name.as_str()).or_default() += 1;
    }
    if n.is_empty() || !s.has_app(Id::Kanban) { return None }
    let all = s.columns(Some(id)).iter().filter_map(|c| n.get(c.name.as_str()).map(|n| (c.name.clone(), *n)));
    Some(row().key("project-board").w_full().mt(4.0).ml(-10.0).px(10.0).py(6.0).gap(if t.phone { 18.0 } else { 26.0 }).flex_wrap().items_center().radius(8.0).hover_fill(t.wash).cursor(rune::Cursor::Pointer)
        .role("button").label("Open the board").focusable(true).focus_ring(2.0, 0.0, t.ink).on_press(move |s: &mut App, tx: &mut Tx| apps::show_in(s, Id::Kanban, id, tx))
        .children(all.map(|(name, n)| row().gap(7.0).items_center().child(text(n.to_string()).font(theme::UI_PART).color(t.ink)).child(text(name).font(theme::UI).color(t.soft)))))
}

fn file(t: Theme, i: usize, a: &Attached) -> El {
    let end = a.file.end.as_str();
    let name = if end.is_empty() { a.name.clone() } else { format!("{}.{end}", a.name) };
    let (stem, file) = (a.name.clone(), a.file);
    row().key(format!("file{i}")).h(t.tall(32.0)).max_w(300.0).px(11.0).gap(8.0).items_center().radius(8.0).border(1.0, t.line).hover_fill(t.wash).cursor(rune::Cursor::Pointer)
        .role("button").label(name.clone()).focusable(true).focus_ring(2.0, 1.0, t.ink).on_press(move |s: &mut App, tx: &mut Tx| see::open(s, stem.clone(), file, tx))
        .child(icon(&icons::FILE, 15.0).color(t.soft)).child(text(name).font(theme::UI).color(t.ink).min_w(0.0).truncate())
}

/// "Ines, Marko and Ana".
pub(crate) fn both(names: &[String]) -> String {
    match names {
        [all @ .., last] if !all.is_empty() => format!("{} and {last}", all.join(", ")),
        _ => names.concat(),
    }
}

/// Everybody who can open it, and whether they are a guest. Nobody when that is only one.
pub(crate) fn company(s: &App, f: &Folder) -> Vec<(i64, bool)> {
    let mut all: Vec<(i64, bool)> = crate::given::in_space(s, f.space).into_iter().map(|p| (p, false)).collect();
    all.extend(s.guests_of(f.id, f.space, Some(f.id)).map(|g| (g.0.id, true)));
    if all.len() < 2 { Vec::new() } else { all }
}

/// What the bar over the page has at its end.
pub fn tools(s: &App, t: Theme, id: u64) -> Option<El> {
    s.can_sync().then(|| ui::outline(t, "project-share", "Share").h(t.tap(30.0)).on_press(move |s: &mut App, tx: &mut Tx| share::open(s, What::Folder(id), At::Key("project-share".into()), tx)))
}

/// Above the notes of a project on a phone, where the page isn't beside them.
pub fn strip(s: &App, t: Theme) -> Option<El> {
    let Scope::Folder(id) = s.scope else { return None };
    let f = s.folder(id).filter(|f| t.phone && f.project.is_some())?;
    let x = facts(s, id);
    let h = f.project.unwrap_or(Health::Unsaid);
    let said = if x.due.is_some() { x.alone(s.wall().day()) } else { "Project page".to_owned() };
    Some(el().w_full().px(20.0).pb(8.0).child(row().key("project-open").w_full().h(48.0).px(14.0).gap(9.0).items_center().radius(12.0).fill(t.wash).press_fill(t.chosen)
        .role("button").label(format!("About {}", f.name)).focusable(true).focus_ring(2.0, 0.0, t.ink).on_press(move |s: &mut App, tx: &mut Tx| s.visit(Page::Project(id), tx))
        .children((h != Health::Unsaid).then(|| dot(h.color(t), 9.0)))
        .child(text(said).font(theme::UI_ON).color(t.ink).min_w(0.0).truncate())
        .children((x.late_all > 0).then(|| text(format!("{} late", x.late_all)).font(theme::UI).color(t.red)))
        .child(el().grow(1.0)).child(icon(&icons::RIGHT, 17.0).color(t.soft))))
}

/// Over the list of its notes: from one of them back to the page.
pub fn back(s: &App, t: Theme) -> Option<El> {
    let Scope::Folder(id) = s.scope else { return None };
    // Over the note there is one already when it was opened from there.
    (!t.phone && s.is_project(id) && !crate::way::leads_to_project(s, id)).then(|| list::lit(list::tool("project-page", &icons::FLAG, "Project page", t), s.apps.page == Page::Project(id), t).mr(-6.0)
        .on_press(move |s: &mut App| show(s, id)))
}

/// The project whose page is on the screen.
pub fn on(s: &App) -> Option<u64> {
    if let Page::Project(id) = s.apps.page { Some(id) } else { None }
}

/// The button over all of them.
pub fn new_button(s: &App, t: Theme) -> El {
    let space = s.home();
    let from = |s: &mut App, tx: &mut Tx| crate::templates::open(s, true, tx);
    let from = if t.phone { crate::list::tool("project-template", &icons::TEMPLATE, "From a template", t).on_press(from) } else { ui::outline_with(t, "project-template", &icons::TEMPLATE, "From a template").h(t.tap(30.0)).on_press(from) };
    row().gap(8.0).items_center().child(from).child(ui::outline(t, "new-project", "New project").h(t.tap(30.0)).on_press(move |s: &mut App, tx: &mut Tx| popup::name(s, popup::Naming::NewProject(space), At::Key("new-project".into()), tx)))
}

/// In the sidebar.
pub fn side(s: &App, t: Theme) -> El {
    crate::side::page(s, t, "side-projects", &icons::FLAG, "Projects", Page::Projects)
}

/// How wide the columns of the overview are: how much is done, how long there is, and how it goes.
const HOW_FAR: f32 = 124.0;
const UNTIL: f32 = 118.0;
const GOES: f32 = 84.0;

/// Before there is one.
fn nobody(s: &App, t: Theme) -> El {
    let space = s.home();
    apps::scroll(col().w_full().items_center().px(20.0).pt(if t.phone { 58.0 } else { 84.0 }).pb(if t.phone { crate::phone::end(s) } else { 40.0 }).child(col().w_full().max_w(440.0).items_center().gap(8.0)
        .child(text("No projects yet").font(theme::UI_PART).color(t.ink).role("heading"))
        .child(text("A project is something you want to finish: a website, a wedding, a house. Its page shows the due date, the tasks and what is late.").font(theme::UI_LINE).color(t.soft).w_full().wrap().align(rune::Align::Center))
        .child(row().pt(14.0).gap(8.0).flex_wrap().justify_center()
            .child(ui::primary(t, "new-project", "New project").on_press(move |s: &mut App, tx: &mut Tx| popup::name(s, popup::Naming::NewProject(space), At::Key("new-project".into()), tx)))
            .child(ui::outline_with(t, "project-template", &icons::TEMPLATE, "From a template").on_press(|s: &mut App, tx: &mut Tx| crate::templates::open(s, true, tx))))))
}

/// All of them: the one that ends first on top.
pub fn overview(s: &App, t: Theme, room: (f32, f32)) -> El {
    let today = s.wall().day();
    let mut all: Vec<(&Folder, Facts)> = s.projects().map(|f| (f, facts(s, f.id))).collect();
    all.sort_by_cached_key(|(f, x)| (x.done.0 == x.done.1 && x.due.is_some_and(|d| d < today), x.due.unwrap_or(i32::MAX), x.end.filter(|d| *d >= today).unwrap_or(i32::MAX), crate::words::fold(&f.name), f.id));
    let w = (room.0 - if t.phone { 40.0 } else { 56.0 }).min(860.0);
    let many = s.shown_spaces().len() > 1;
    let wide = w >= 620.0;
    let top = (!t.phone && !all.is_empty()).then(|| {
        let name = |w: &'static str| text(w).font(theme::UI_SMALL).color(t.soft);
        col().w_full().child(row().w_full().h(34.0).px(12.0).gap(20.0).items_center().child(name("Project").grow(1.0).min_w(0.0))
            .children(wide.then(|| name("Done").w(HOW_FAR))).child(name("Due date").w(UNTIL)).child(name("Status").w(GOES))).child(ui::hair(t))
    });
    let rows = all.iter().map(|(f, x)| {
        let id = f.id;
        let h = f.project.unwrap_or(Health::Unsaid);
        let around = if let Some(p) = f.parent { Some(s.folder_name(Some(p)).to_owned()) } else { many.then(|| s.space_name(f.space).to_owned()) };
        let next = x.next.first().map(|(d, n)| (*d, match n { Thing::Note(id) => s.note(*id).map_or("", title).to_owned(), Thing::Task(i) => tasks::words(s, *i) }));
        let name = row().gap(9.0).items_center().min_w(0.0).child(icon(s.folder_icon(id), 17.0).color(s.tint(Some(id), t))).child(text(f.name.clone()).font(theme::UI_PART_SMALL).color(t.ink).truncate().shrink_by(0.0).max_w(if t.phone { 170.0 } else { 420.0f32.min(w - 440.0).max(120.0) }))
            .children(around.map(|a| text(a).font(theme::UI_SMALL).color(t.soft).min_w(0.0).shrink().truncate()));
        let color = if x.is_late(today) { t.red } else if x.due.is_none_or(|d| d < today) { t.soft } else { t.ink };
        let end = text(x.alone(today)).font(if x.due.is_some() { theme::UI } else { theme::UI_SMALL }).color(color);
        let first = text(next.map_or("Nothing planned".into(), |(d, w)| if w.is_empty() { words(d, s) } else { format!("Next: {w}, {}", words(d, s)) })).font(theme::UI_SMALL).color(t.soft).min_w(0.0).shrink().truncate();
        let late = (x.late_all > 0).then(|| text(format!("{} late", x.late_all)).font(if t.phone { theme::UI } else { theme::UI_SMALL }).color(t.red).shrink_by(0.0));
        let said = (h != Health::Unsaid).then(|| row().gap(7.0).items_center().child(dot(h.color(t), 8.0)).child(text(h.name()).font(theme::UI).color(t.ink)));
        let some = x.done.1 > 0;
        let count = move || text(format!("{} of {}", x.done.0, x.done.1)).font(theme::UI_SMALL).color(t.soft).shrink_by(0.0);
        let r = if t.phone {
            col().py(13.0).gap(4.0).child(row().w_full().gap(10.0).items_center().child(name.grow(1.0)).children(said))
                .child(row().w_full().gap(10.0).items_center().child(end).children(late).child(el().grow(1.0)).children(some.then(|| line(t, x.done, 56.0))).children(some.then(count))).child(first.w_full())
        } else {
            // The day itself under how long there is.
            let day = x.due.filter(|_| x.left(today) != "Today").map(|d| text(words(d, s)).font(theme::UI_SMALL).color(t.soft));
            row().h(66.0).px(12.0).gap(20.0).items_center().child(col().grow(1.0).min_w(0.0).gap(2.0).child(name).child(row().w_full().min_w(0.0).pl(26.0).gap(10.0).children(late).child(first)))
                .children(wide.then(|| row().w(HOW_FAR).gap(9.0).items_center().children(some.then(|| line(t, x.done, 64.0))).children(some.then(count))))
                .child(col().w(UNTIL).gap(2.0).child(end).children(day)).child(row().w(GOES).children(said))
        };
        let r = r.key(format!("project{id:x}")).w_full().radius(8.0).cursor(rune::Cursor::Pointer).role("button").label(f.name.clone()).focusable(true).focus_ring(2.0, -2.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| if s.phone.get() { s.look_in(Scope::Folder(id)); s.visit(Page::Project(id), tx) } else { s.go(Scope::Folder(id)) })
            .on_secondary_press(move |s: &mut App, p, tx| popup::open(s, popup::Menu::Folder { id, at: At::Point([p.x, p.y]) }, tx));
        col().w_full().child(if t.phone { r.press_fill(t.wash) } else { r.hover_fill(t.wash) }).child(ui::hair(t))
    }).collect::<Vec<_>>();
    if all.is_empty() { return nobody(s, t) }
    apps::scroll(row().w_full().justify_center().child(col().w(w).pt(if t.phone { 0.0 } else { 14.0 }).pb(if t.phone { crate::phone::end(s) } else { 40.0 }).children(top).children(rows)))
}

/// For the menu of a folder.
pub fn folder_row(s: &App, t: Theme, id: u64) -> El {
    let on = s.is_project(id);
    popup::act("m-project", &icons::FLAG, if on { "Turn back into a folder" } else { "Turn into a project" }, t, move |s, tx| turn(s, id, tx))
}

/// A folder becomes a project, and its page opens. A project becomes a folder again.
pub fn turn(s: &mut App, id: u64, tx: &mut Tx) {
    let on = s.is_project(id);
    crate::back::folder(s, id, if on { "Turned a project into a folder" } else { "Turned a folder into a project" }, |f| f.project = (!on).then_some(Health::Unsaid));
    if on { s.look_again() } else { to(s, id, tx) }
}

/// To its page. On a phone its notes are one step back.
pub fn to(s: &mut App, id: u64, tx: &mut Tx) {
    if s.phone.get() { s.look_in(Scope::Folder(id)); s.visit(Page::Project(id), tx) } else { s.go(Scope::Folder(id)) }
}
