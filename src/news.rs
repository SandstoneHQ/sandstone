//! What others did since somebody looked: comments, notes they were given, tasks they gave that are done, the ones that are for them now, and notes that say something else. A
//! dot in the list shows which, and in the note a line beside what is new. What was seen on one device isn't new on the
//! next one.

use std::collections::{HashMap, HashSet};

use rune::{El, Tx, col, el, row, text};

use crate::app::App;
use crate::apps::{Id, canvas};
use crate::list::{lit, tool};
use crate::library::title;
use crate::mention::Mention;
use crate::popup::{self, At, Menu};
use crate::store::{Head, Store, Write};
use crate::sync::book::{self, Fresh};
use crate::theme::{self, Theme};
use crate::{icons, menu, people, remarks, ui, when};
use crate::ui::SoftEdge;

/// So far back the list goes, in seconds.
const BACK: i64 = 30 * 86_400;
const MOST: usize = 50;

#[derive(Default)]
pub struct News {
    /// What changed and wasn't looked at.
    pub fresh: HashMap<u64, Fresh>,
    /// Everybody who is named in a line, the newest first.
    pub named: Vec<Mention>,
    /// How far each item was seen. The one with the number 0 is this list.
    seen: HashMap<u64, i64>,
    /// What was on the screen the last time.
    here: Option<u64>,
    /// The note where new lines are marked, who wrote there last, and the lines. None when all of it is new.
    marked: Option<(u64, i64, HashSet<u64>)>,
    /// A thread to go to once its note is on the screen.
    then: Option<(u64, u64)>,
    /// What the system was told already, or was there before. None until everything was read once.
    told: Option<HashSet<(u64, i64)>>,
    /// How many comments there were then.
    comments: usize,
    /// What the system would have said, for tests, where there is none.
    pub said: Vec<(String, String)>,
    /// Whether the system is told on this device.
    pub off: bool,
}

impl News {
    /// Who changed the open note since it was last looked at.
    pub fn by(&self, note: u64) -> Option<i64> {
        self.marked.as_ref().filter(|m| m.0 == note).map(|m| m.1)
    }

    fn until(&self) -> i64 {
        self.seen.get(&0).copied().unwrap_or(i64::MAX)
    }
}

pub fn read(store: &mut dyn Store) -> News {
    let (fresh, seen) = store.sync().and_then(|(db, _)| book::fresh(db).ok()).unwrap_or_default();
    let off = store.setting("news").ok().flatten().is_some_and(|x| x == "off");
    News { fresh, seen, off, ..News::default() }
}

/// Something arrived that somebody else did.
pub fn came(s: &mut App, f: &Fresh) {
    if s.news.seen.get(&f.item).is_some_and(|at| *at >= f.at) {
        return;
    }
    let mut f = f.clone();
    if let Some(had) = s.news.fresh.get(&f.item) {
        f.with(&had.lines);
    }
    s.news.fresh.insert(f.item, f);
}

/// Another device of this person, or the server, says how far things were seen.
pub fn told(s: &mut App, all: &[(u64, i64)], first: bool) {
    let new: Vec<(u64, i64)> = all.iter().copied().filter(|(i, at)| s.news.seen.get(i).is_none_or(|had| had < at)).collect();
    keep(s, new);
    if !first {
        return;
    }
    // On the first device ever, what was said before today isn't news.
    if !s.news.seen.contains_key(&0) {
        keep(s, vec![(0, when::now())]);
    }
    let theirs: HashMap<u64, i64> = all.iter().copied().collect();
    let old = when::now() - 80 * 86_400;
    if let Some(l) = &s.sync.line {
        for (i, at) in s.news.seen.iter().filter(|(i, at)| (**i == 0 || **at > old) && theirs.get(i).is_none_or(|x| x < at)) {
            l.seen(*i, *at);
        }
    }
}

fn keep(s: &mut App, all: Vec<(u64, i64)>) {
    if all.is_empty() {
        return;
    }
    for (i, at) in &all {
        s.news.seen.insert(*i, *at);
        if s.news.fresh.get(i).is_some_and(|f| f.at <= *at) {
            s.news.fresh.remove(i);
        }
    }
    s.saver.write(Write::Seen(all));
}

fn see(s: &mut App, item: u64, at: i64) {
    if let Some(l) = &s.sync.line {
        l.seen(item, at);
    }
    keep(s, vec![(item, at)]);
}

/// What somebody is looking at now, if they are at their computer.
pub fn on_screen(s: &App) -> Option<u64> {
    // Without a window, as in tests, nobody can go elsewhere.
    if !s.focused.get() && s.installed || s.over.is_some() {
        return None;
    }
    if let Some(c) = s.canvas_here() {
        return Some(c.0);
    }
    s.open.as_ref().filter(|_| s.in_notes() && s.loading.is_none() && !s.aside()).map(|h| h.id)
}

/// How far back something can be and still be told by the system. After a night away there is the bell.
const JUST_NOW: i64 = 15 * 60;
/// So many are told one by one.
const ONE_BY_ONE: usize = 3;

/// Tells the system what is new while nobody looks at Sandstone. Called when the tasks were read again, which is after every change.
pub fn tell(s: &mut App) {
    if !s.installed && !s.remind.trying || s.me().is_none() || s.is_client() { return }
    let all = all(s);
    let here = all.iter().map(|o| (o.key(), o.at)).collect();
    s.news.comments = s.sync.comments.len();
    // What was there when Sandstone was opened isn't said again.
    let Some(had) = s.news.told.replace(here) else { return };
    let (until, now) = (s.news.until(), when::now());
    if s.news.off || s.focused.get() && s.installed { return }
    let new: Vec<&One> = all.iter().filter(|o| !had.contains(&(o.key(), o.at)) && o.at > until && o.at > now - JUST_NOW).collect();
    let one = |s: &App, o: &One| {
        let who = s.called(o.by);
        let (title, body, root) = match &o.what {
            What::Said { root, words, answer, me } => (format!("{who} {} {}", spoke(*answer, *me), o.name), words.clone(), Some(*root)),
            What::Named { block, words } => (format!("{who} mentioned you in {}", o.name), words.clone(), Some(*block)),
            What::Given => (format!("{who} assigned you to {}", o.name), String::new(), None),
            What::Update { words, .. } => (format!("{who} wrote an update on {}", o.name), words.clone(), None),
            What::Task { block, words } => (format!("{who} assigned you a task"), format!("{words}\nIn {}", o.name), Some(*block)),
            What::Done { block, words } => (format!("{who} completed {words}"), format!("In {}", o.name), Some(*block)),
        };
        let kind = match o.what { What::Said { .. } => "said", What::Given | What::Update { .. } => "note", What::Named { .. } | What::Task { .. } | What::Done { .. } => "task" };
        (format!("news.{kind}.{:x}.{:x}", o.item, root.unwrap_or(0)), title, body)
    };
    let say: Vec<(String, String, String)> = match new.len() {
        0 => return,
        1..=ONE_BY_ONE => new.iter().map(|o| one(s, o)).collect(),
        n => vec![("news.all.0.0".into(), format!("{n} new notifications"), format!("The last one: {}", one(s, new[0]).1))],
    };
    for (id, title, body) in say {
        if s.installed {
            rune_notify::post(&rune_notify::Notification::new(id, title).body(body).sound(true));
        } else {
            s.news.said.push((title, body));
        }
    }
}

/// Somebody pressed one of those.
pub fn answer(s: &mut App, id: &str, tx: &mut Tx) -> bool {
    let Some(p) = id.strip_prefix("news.") else { return false };
    let mut p = p.split('.');
    let kind = p.next().unwrap_or_default();
    let mut n = || p.next().and_then(|x| u64::from_str_radix(x, 16).ok()).unwrap_or(0);
    let (item, of) = (n(), n());
    match kind {
        "said" => go(s, item, Some(of), tx),
        "note" => go(s, item, None, tx),
        "task" if s.note(item).is_some() => crate::apps::tasks::go(s, item, of, tx),
        _ => {}
    }
    true
}

pub fn poll(s: &mut App, tx: &mut Tx) -> bool {
    if s.news.told.is_some() && s.news.comments != s.sync.comments.len() { tell(s) }
    let now = on_screen(s);
    let was = std::mem::replace(&mut s.news.here, now);
    let Some(id) = now else { return false };
    if let Some((note, root)) = s.news.then
        && note == id
    {
        s.news.then = None;
        remarks::go(s, root, tx);
    }
    let came = was != now;
    if came && s.news.marked.as_ref().is_some_and(|m| m.0 != id) {
        s.news.marked = None;
    }
    let Some(f) = s.news.fresh.remove(&id) else { return came };
    // While somebody watches it being written, nothing has to be marked.
    if came && s.in_notes() {
        let mut lines: HashSet<u64> = f.lines.into_iter().collect();
        if let Some((_, _, had)) = s.news.marked.take() {
            lines.extend(had);
        }
        s.news.marked = Some((id, f.by, lines));
    }
    see(s, id, f.at);
    true
}

/// A thin line beside what is new in the note.
pub fn beside(s: &App, t: Theme, i: usize) -> Option<El> {
    let (note, _, lines) = s.news.marked.as_ref()?;
    let b = s.doc.blocks().get(i)?;
    if !lines.contains(&b.id) || s.open.as_ref().is_none_or(|h| h.id != *note) || i == 0 {
        return None;
    }
    let above = t.gap(s.doc.blocks()[i - 1].kind, b.kind);
    Some(el().key("new").pin(Some(-16.0), Some(above + 3.0), None, Some(3.0)).w(3.0).radius(1.5).fill(t.accent).label("New"))
}

pub fn dot(t: Theme) -> El {
    el().size(8.0, 8.0).radius(4.0).fill(t.accent)
}

// The list.

#[derive(Clone)]
enum What {
    /// The first comment of the thread, what was said, and whether it is an answer.
    Said { root: u64, words: String, answer: bool, me: bool },
    /// A line that names this person.
    Named { block: u64, words: String },
    Given,
    /// A task somebody gave to this person.
    Task { block: u64, words: String },
    /// How a project goes: its folder, and what was written.
    Update { folder: u64, words: String },
    /// A task this person gave to somebody, and its words.
    Done { block: u64, words: String },
}

struct One {
    at: i64,
    by: i64,
    item: u64,
    name: String,
    what: What,
}

impl One {
    /// The comment, the task or the note it is about.
    fn key(&self) -> u64 {
        match &self.what { What::Said { root, .. } => *root, What::Given | What::Update { .. } => self.item, What::Named { block, .. } | What::Task { block, .. } | What::Done { block, .. } => *block }
    }
}

/// Something of others can arrive here at all.
fn any(s: &App) -> bool {
    s.me().is_some_and(|m| m.spaces.iter().any(|x| x.people.iter().any(|p| p.id != m.id) || !x.helpers.is_empty()))
}

fn given(s: &App) -> impl Iterator<Item = (&Head, i64, i64)> {
    let aside = s.left_out(None);
    s.notes.iter().filter(move |h| !h.people.is_empty() && h.trashed.is_none() && !aside.has(h)).filter_map(|h| {
        let g = h.people.iter().find(|g| g.who != 0 && s.is_me(g.who) && g.by != 0 && !s.is_me(g.by))?;
        Some((h, g.by, g.at))
    })
}

/// Tasks that somebody else gave to this person: the block, who gave it and when.
fn mine(s: &App) -> impl Iterator<Item = (&crate::apps::tasks::Tick, i64, i64)> {
    let me = s.me().map_or(0, |m| m.id);
    s.apps.tasks.all.iter().filter_map(move |t| {
        let p = crate::apps::tasks::plan_in(t.data.kind);
        let at = p.got(me).filter(|_| p.by != 0 && p.by != me)?;
        s.note(t.note).filter(|h| h.trashed.is_none())?;
        Some((t, p.by, at))
    })
}

/// Tasks this person gave to others and that somebody else has done: the note, the block, who did it and when.
fn done(s: &App) -> impl Iterator<Item = (&crate::apps::tasks::Tick, i64, i64)> {
    s.apps.tasks.all.iter().filter_map(|t| {
        let p = crate::apps::tasks::plan_in(t.data.kind);
        let (at, by) = p.done.filter(|d| p.by != 0 && s.is_me(p.by) && d.1 != 0 && !s.is_me(d.1))?;
        s.note(t.note).filter(|h| h.trashed.is_none())?;
        Some((t, by, at))
    })
}

/// What others wrote about how a project goes: the note, its folder, who and when.
fn updates(s: &App) -> impl Iterator<Item = (&Head, u64, crate::project::Update)> {
    s.notes.iter().filter(|h| h.trashed.is_none()).filter_map(|h| {
        let u = h.update.filter(|u| u.by != 0 && !s.is_me(u.by))?;
        Some((h, h.folder.filter(|f| s.is_project(*f))?, u))
    })
}

/// Lines in which somebody else named this person.
fn named(s: &App) -> impl Iterator<Item = &Mention> {
    let aside = s.left_out(None);
    s.news.named.iter().filter(move |m| s.is_me(m.to.who) && m.to.by != 0 && !s.is_me(m.to.by) && s.note(m.note).is_some_and(|h| h.trashed.is_none() && !aside.has(h)))
}

fn spoke(answer: bool, me: bool) -> &'static str {
    match (me, answer) { (true, _) => "mentioned you in a comment on", (_, true) => "replied in", _ => "commented on" }
}

fn others(s: &App) -> impl Iterator<Item = &book::Comment> {
    s.sync.comments.iter().filter(|c| c.by != 0 && !s.is_me(c.by))
}

/// The name of a note or a canvas that is still there.
fn name(s: &App, item: u64) -> Option<String> {
    let note = s.note(item).filter(|h| h.trashed.is_none()).map(|h| title(h).to_owned());
    note.or_else(|| s.apps.canvas.all.iter().find(|c| c.id == item).map(|c| c.name.clone()))
}

fn all(s: &App) -> Vec<One> {
    let after = when::now() - BACK;
    let said = others(s).filter(|c| c.at > after).filter_map(|c| {
        let root = c.to().unwrap_or(c.id);
        Some(One { at: c.at, by: c.by, item: c.note, name: name(s, c.note)?, what: What::Said { root, words: c.text(), answer: c.to().is_some(), me: c.names().iter().any(|p| s.is_me(*p)) } })
    });
    let given = given(s).filter(|g| g.2 > after).map(|(h, by, at)| One { at, by, item: h.id, name: title(h).to_owned(), what: What::Given });
    let done = done(s).filter(|d| d.2 > after).filter_map(|(t, by, at)| Some(One { at, by, item: t.note, name: name(s, t.note)?, what: What::Done { block: t.data.id, words: t.data.text.trim().to_owned() } }));
    let mine = mine(s).filter(|d| d.2 > after).filter_map(|(t, by, at)| Some(One { at, by, item: t.note, name: name(s, t.note)?, what: What::Task { block: t.data.id, words: t.data.text.trim().to_owned() } }));
    let updates = updates(s).filter(|u| u.2.at > after).map(|(h, f, u)| One { at: u.at, by: u.by, item: h.id, name: s.folder_name(Some(f)).to_owned(), what: What::Update { folder: f, words: format!("{}. {}", u.health.name(), h.preview) } });
    let named = named(s).filter(|m| m.to.at > after).filter_map(|m| Some(One { at: m.to.at, by: m.to.by, item: m.note, name: name(s, m.note)?, what: What::Named { block: m.block, words: m.words.clone() } }));
    let mut all: Vec<One> = said.chain(named).chain(given).chain(done).chain(mine).chain(updates).collect();
    all.sort_by_key(|o| std::cmp::Reverse(o.at));
    all.truncate(MOST);
    all
}

/// There is something in the list that wasn't there the last time it was open.
pub fn unread(s: &App) -> bool {
    let until = s.news.until();
    others(s).any(|c| c.at > until && name(s, c.note).is_some()) || named(s).any(|m| m.to.at > until) || given(s).any(|g| g.2 > until) || done(s).any(|d| d.2 > until) || mine(s).any(|d| d.2 > until) || updates(s).any(|u| u.2.at > until)
}

pub fn bell(s: &App, t: Theme) -> Option<El> {
    if !any(s) {
        return None;
    }
    let (on, new) = (matches!(s.menu, Some(Menu::News { .. })), unread(s));
    let b = lit(tool("news", &icons::BELL, "Notifications", t), on, t).on_press(open);
    Some(if new { b.label("Notifications, something is new").child(el().absolute(if t.phone { 23.0 } else { 18.0 }, if t.phone { 10.0 } else { 4.0 }).size(9.0, 9.0).radius(4.5).fill(t.accent).border(1.5, if t.phone { t.paper } else { t.bg })) } else { b })
}

/// The dot of the bell, on the button that brings the sidebar back.
pub fn hidden(s: &App, t: Theme, narrow: bool) -> Option<El> {
    ((narrow && !s.drawer || s.hide > 0) && any(s) && unread(s)).then(|| el().absolute(20.0, 3.0).size(9.0, 9.0).radius(4.5).fill(t.accent).border(1.5, t.paper).label("Something is new"))
}

pub fn open(s: &mut App, tx: &mut Tx) {
    let was = s.news.until();
    if !s.news.off { crate::remind::allow(s) }
    popup::open(s, Menu::News { at: At::Key("news".into()), was }, tx);
    read_all(s);
}

/// Everything there is now was seen.
pub(crate) fn read_all(s: &mut App) {
    if unread(s) {
        // The clock of whoever gave a note can be ahead of this one.
        let last = given(s).map(|g| g.2).chain(done(s).map(|d| d.2)).chain(mine(s).map(|d| d.2)).chain(named(s).map(|m| m.to.at)).max().unwrap_or(0).max(when::now());
        see(s, 0, last);
    }
}

fn go(s: &mut App, item: u64, root: Option<u64>, tx: &mut Tx) {
    popup::close(s, tx);
    s.news.then = root.map(|r| (item, r));
    if s.note(item).is_some() {
        s.read_note(item, tx);
    } else if s.apps.canvas.all.iter().any(|c| c.id == item) {
        s.add_app(Id::Canvas);
        canvas::go(s, item, None, tx);
    }
    tx.request_poll();
}

/// One of them: who, what and on what, when, and a few words of it.
fn line(s: &App, t: Theme, key: String, by: i64, top: [(String, bool); 3], at_time: i64, new: bool, words: Option<String>) -> El {
    // Just after midnight an hour says more than "Yesterday".
    let day = |at: i64| if when::now() - at < 12 * 3600 { when::clock(((at + s.offset).rem_euclid(86_400) / 60) as u16) } else { when::short(at, when::now(), s.offset) };
    let all = top.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join(" ");
    let mut at = 0;
    let parts: Vec<_> = top.iter().map(|(w, strong)| {
        let r = at..at + w.len();
        at = r.end + 1;
        if *strong { rune::Span::new(r.start, r.end).weight(600.0) } else { rune::Span::new(r.start, r.end).color(t.soft) }
    }).collect();
    // The dot, the face, the words and the time each have a place of their own, so that they stand under each other.
    let r = row().key(key).w_full().pl(6.0).pr(12.0).py(9.0);
    if words.is_some() || t.phone { r.items_start() } else { r.items_center() }.radius(10.0).hover_fill(t.wash).role("button").label(if new { format!("New. {all}") } else { all.clone() })
        .focusable(true).focus_ring(2.0, -2.0, t.ink)
        .child(el().w(14.0).h(30.0).shrink_by(0.0).center().children(new.then(|| dot(t))))
        .child(people::mark(s, by, 30.0))
        .child(col().grow(1.0).min_w(0.0).pl(11.0).gap(1.0).min_h(30.0).justify_center()
            .child(rune::rich(all, parts).font(theme::UI).color(t.ink).w_full().wrap().max_lines(2))
            .children(words.map(|w| text(w).font(theme::UI_SMALL).color(t.soft).w_full().truncate())))
        .child(row().h(20.0).pl(12.0).shrink_by(0.0).items_center().mt(if t.phone { 0.0 } else { 0.5 }).child(text(day(at_time)).font(theme::UI_SMALL).color(t.soft)))
}

/// Rows for these. `was` is until when they were seen, and `pre` begins the key of each.
fn rows(s: &App, t: Theme, all: Vec<One>, was: i64, pre: &'static str) -> Vec<El> {
    all.into_iter().enumerate().map(|(i, o)| {
        if let What::Done { block, words } | What::Task { block, words } = o.what.clone() {
            let what = if matches!(o.what, What::Done { .. }) { "completed" } else { "assigned you the task" };
            let top = [(s.called(o.by), true), (what.to_owned(), false), (words, true)];
            return line(s, t, format!("{pre}{i}"), o.by, top, o.at, o.at > was, Some(format!("In {}", o.name))).on_press(move |s: &mut App, tx: &mut Tx| {
                popup::close(s, tx);
                crate::apps::tasks::go(s, o.item, block, tx);
            });
        }
        if let What::Named { block, words } = o.what {
            let top = [(s.called(o.by), true), ("mentioned you in".to_owned(), false), (o.name, true)];
            return line(s, t, format!("{pre}{i}"), o.by, top, o.at, o.at > was, Some(words)).on_press(move |s: &mut App, tx: &mut Tx| {
                popup::close(s, tx);
                crate::apps::tasks::go(s, o.item, block, tx);
            });
        }
        if let What::Update { folder, words } = o.what {
            let top = [(s.called(o.by), true), ("wrote an update on".to_owned(), false), (o.name, true)];
            return line(s, t, format!("{pre}{i}"), o.by, top, o.at, o.at > was, Some(words)).on_press(move |s: &mut App, tx: &mut Tx| {
                popup::close(s, tx);
                s.look_in(crate::library::Scope::Folder(folder));
                s.visit(crate::apps::Page::Project(folder), tx);
            });
        }
        let (what, words, root) = match o.what {
            What::Said { root, words, answer, me } => (spoke(answer, me), Some(words), Some(root)),
            What::Given | What::Named { .. } | What::Done { .. } | What::Task { .. } | What::Update { .. } => ("assigned you to", None, None),
        };
        let top = [(s.called(o.by), true), (what.to_owned(), false), (o.name, true)];
        line(s, t, format!("{pre}{i}"), o.by, top, o.at, o.at > was, words).on_press(move |s: &mut App, tx: &mut Tx| go(s, o.item, root, tx))
    }).collect()
}

/// What this person hasn't seen yet, the first `most` of it, and how many there are.
pub(crate) fn fresh(s: &App, t: Theme, most: usize) -> (Vec<El>, usize) {
    let until = s.news.until();
    let mut new = all(s);
    new.retain(|o| o.at > until);
    let n = new.len();
    new.truncate(most);
    (rows(s, t, new, until, "new"), n)
}

pub fn menu(s: &App, t: Theme, was: i64) -> El {
    let all = all(s);
    let none = all.is_empty();
    let new = all.iter().filter(|o| o.at > was).count();
    let mut news = rows(s, t, all, was, "news");
    let mut fresh: Vec<(&Fresh, String)> = s.news.fresh.values().filter_map(|f| Some((f, name(s, f.item)?))).collect();
    fresh.sort_by_key(|f| (std::cmp::Reverse(f.0.at), f.0.item));
    let more = fresh.len().saturating_sub(8);
    let some = !fresh.is_empty();
    let changed: Vec<El> = fresh.into_iter().take(8).map(|(f, name)| {
        let id = f.item;
        line(s, t, format!("changed{id:x}"), f.by, [(s.called(f.by), true), ("changed".into(), false), (name, true)], f.at, false, None)
            .on_press(move |s: &mut App, tx: &mut Tx| go(s, id, None, tx))
    }).collect();
    let head = |w: &'static str| row().w_full().h(34.0).pt(8.0).px(20.0).items_center().child(text(w).font(theme::UI_LABEL).color(t.soft));
    let earlier = news.split_off(new);
    let empty = (none && !some).then(|| {
        col().w_full().px(18.0).py(22.0).gap(4.0).items_center()
            .child(text("Nothing new").font(theme::UI_STRONG).color(t.ink))
            .child(text("Comments, lines that mention you, updates on projects, notes and tasks assigned to you, and tasks others completed for you").font(theme::UI).color(t.soft).w_full().wrap().align(rune::Align::Center))
    });
    let seen = (some || new > 0).then(|| ui::plain(t, "all-seen", "Mark all as read").h(t.tall(30.0)).px(8.0).on_press(|s: &mut App, tx: &mut Tx| {
        let all: Vec<(u64, i64)> = s.news.fresh.values().map(|f| (f.item, f.at)).collect();
        if let Some(l) = &s.sync.line {
            all.iter().for_each(|(i, at)| l.seen(*i, *at));
        }
        keep(s, all);
        if let Some(Menu::News { was, .. }) = &mut s.menu { *was = when::now() }
        tx.request_poll();
    }));
    let top = row().w_full().h(44.0).pl(20.0).pr(4.0).items_center().child(text("Notifications").font(theme::UI_PART_SMALL).color(t.ink).grow(1.0)).children(seen);
    let on = !s.news.off;
    // A phone stops an app that nobody uses, so there it is only promised for as long as that runs.
    let says = if t.phone { "Show pop-ups while Sandstone is open" } else { "Show pop-ups while I use other apps" };
    let system = row().key("news-system").w_full().h(t.tall(44.0)).pl(20.0).pr(16.0).gap(12.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], t.hair).cursor(rune::Cursor::Pointer)
        .role("switch").label(says).checked(on).focusable(true).focus_ring(2.0, -2.0, t.ink)
        .on_press(|s: &mut App| {
            s.news.off = !s.news.off;
            s.saver.write(Write::Setting("news", if s.news.off { "off" } else { "on" }.into()));
            if !s.news.off { crate::remind::allow(s) }
        })
        .child(text(says).font(theme::UI).color(t.ink).grow(1.0).min_w(0.0).truncate()).child(ui::knob(t, on));
    menu::sheet(t).w(430.0).role("dialog").label("Notifications").child(top)
        .children(empty)
        .child(col().key("news-all").w_full().max_h(480.0).scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge().child(col().w_full()
            .children((!news.is_empty()).then(|| head("New"))).children(news)
            .children((!earlier.is_empty()).then(|| head("Earlier"))).children(earlier)
            .children(some.then(|| head("Notes that changed since your last visit")))
            .children(changed)
            .children((more > 0).then(|| row().w_full().h(30.0).px(20.0).items_center().child(text(format!("{more} more changed. They have a dot in the list of notes")).font(theme::UI_SMALL).color(t.soft))))))
        .child(system)
}
