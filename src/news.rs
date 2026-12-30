//! What others did since somebody looked: comments, notes they were given, tasks they gave that are done, and notes that say something else now. A
//! dot in the list shows which, and in the note a line beside what is new. What was seen on one device isn't new on the
//! next one.

use std::collections::{HashMap, HashSet};

use rune::{El, Tx, col, el, row, text};

use crate::app::App;
use crate::apps::{Id, canvas};
use crate::list::{lit, tool};
use crate::library::title;
use crate::popup::{self, At, Menu};
use crate::store::{Head, Store, Write};
use crate::sync::book::{self, Fresh};
use crate::theme::{self, Theme};
use crate::{icons, menu, people, remarks, ui, when};

/// So far back the list goes, in seconds.
const BACK: i64 = 30 * 86_400;
const MOST: usize = 50;

#[derive(Default)]
pub struct News {
    /// What changed and wasn't looked at.
    pub fresh: HashMap<u64, Fresh>,
    /// How far each item was seen. The one with the number 0 is this list.
    seen: HashMap<u64, i64>,
    /// What was on the screen the last time.
    here: Option<u64>,
    /// The note where new lines are marked, who wrote there last, and the lines. None when all of it is new.
    marked: Option<(u64, i64, HashSet<u64>)>,
    /// A thread to go to once its note is on the screen.
    then: Option<(u64, u64)>,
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
    News { fresh, seen, ..News::default() }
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
    if let Some(c) = s.drawing() {
        return Some(c.0);
    }
    s.open.as_ref().filter(|_| s.in_notes() && s.loading.is_none() && !s.aside()).map(|h| h.id)
}

pub fn poll(s: &mut App, tx: &mut Tx) -> bool {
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
    Said { root: u64, words: String, answer: bool },
    Given,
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

/// Something of others can arrive here at all.
fn any(s: &App) -> bool {
    s.me().is_some_and(|m| m.spaces.iter().any(|x| x.people.iter().any(|p| p.id != m.id) || !x.helpers.is_empty()))
}

fn given(s: &App) -> impl Iterator<Item = (&Head, i64, i64)> {
    s.notes.iter().filter(|h| !h.people.is_empty() && h.trashed.is_none()).filter_map(|h| {
        let g = h.people.iter().find(|g| g.who != 0 && s.is_me(g.who) && g.by != 0 && !s.is_me(g.by))?;
        Some((h, g.by, g.at))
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
        Some(One { at: c.at, by: c.by, item: c.note, name: name(s, c.note)?, what: What::Said { root, words: c.text(), answer: c.to().is_some() } })
    });
    let given = given(s).filter(|g| g.2 > after).map(|(h, by, at)| One { at, by, item: h.id, name: title(h).to_owned(), what: What::Given });
    let done = done(s).filter(|d| d.2 > after).filter_map(|(t, by, at)| Some(One { at, by, item: t.note, name: name(s, t.note)?, what: What::Done { block: t.data.id, words: t.data.text.trim().to_owned() } }));
    let mut all: Vec<One> = said.chain(given).chain(done).collect();
    all.sort_by_key(|o| std::cmp::Reverse(o.at));
    all.truncate(MOST);
    all
}

/// There is something in the list that wasn't there the last time it was open.
pub fn unread(s: &App) -> bool {
    let until = s.news.until();
    others(s).any(|c| c.at > until && name(s, c.note).is_some()) || given(s).any(|g| g.2 > until) || done(s).any(|d| d.2 > until)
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
    popup::open(s, Menu::News { at: At::Key("news".into()), was }, tx);
    if unread(s) {
        // The clock of whoever gave a note can be ahead of this one.
        let last = given(s).map(|g| g.2).chain(done(s).map(|d| d.2)).max().unwrap_or(0).max(when::now());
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

pub fn menu(s: &App, t: Theme, was: i64) -> El {
    let day = |at: i64| when::short(at, when::now(), s.offset);
    let line = |key: String, by: i64, top: Vec<(String, bool)>, at_time: i64, new: bool, words: Option<String>| {
        let label = top.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join(" ");
        row().key(key).w_full().px(9.0).py(8.0).gap(10.0).items_start().radius(8.0).hover_fill(t.wash).role("button").label(if new { format!("New. {label}") } else { label })
            .focusable(true).focus_ring(2.0, -2.0, t.ink)
            .child(people::mark(s, by, 24.0))
            .child(col().grow(1.0).min_w(0.0).gap(2.0)
                .child(if t.phone {
                    // There is no room for all of it in one line.
                    let all = top.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join(" ");
                    let mut at = 0;
                    let quiet: Vec<_> = top.iter().filter_map(|(w, strong)| { let r = at..at + w.len(); at = r.end + 1; (!strong).then(|| rune::Span::new(r.start, r.end).color(t.soft)) }).collect();
                    row().w_full().gap(8.0).items_start().child(rune::rich(all, quiet).font(theme::UI_ON).color(t.ink).grow(1.0).min_w(0.0).wrap().max_lines(3))
                        .child(row().h(20.0).gap(5.0).items_center().shrink_by(0.0).child(text(day(at_time)).font(theme::UI_SMALL).color(t.soft)).children(new.then(|| dot(t))))
                } else { row().w_full().h(22.0).gap(5.0).items_center()
                    .children(top.into_iter().enumerate().map(|(i, (w, strong))| {
                        let e = text(w).font(if strong { theme::UI_STRONG } else { theme::UI }).color(if strong { t.ink } else { t.soft });
                        if i == 2 { e.min_w(0.0).shrink().truncate() } else { e.max_w(130.0).truncate() }
                    }).collect::<Vec<_>>())
                    .child(el().grow(1.0))
                    .child(text(day(at_time)).font(theme::UI_SMALL).color(t.soft).ml(4.0))
                    .children(new.then(|| dot(t).ml(3.0))) })
                .children(words.map(|w| text(w).font(theme::UI).color(t.ink).w_full().max_lines(2))))
    };
    let all = all(s);
    let none = all.is_empty();
    let news: Vec<El> = all.into_iter().enumerate().map(|(i, o)| {
        if let What::Done { block, words } = o.what {
            let top = vec![(s.called(o.by), true), ("did".to_owned(), false), (words, true)];
            return line(format!("news{i}"), o.by, top, o.at, o.at > was, Some(format!("In {}", o.name))).on_press(move |s: &mut App, tx: &mut Tx| {
                popup::close(s, tx);
                crate::apps::tasks::go(s, o.item, block, tx);
            });
        }
        let (what, words, root) = match o.what {
            What::Said { root, words, answer } => (if answer { "replied in" } else { "commented on" }, Some(words), Some(root)),
            What::Given | What::Done { .. } => ("assigned you", None, None),
        };
        let top = vec![(s.called(o.by), true), (what.to_owned(), false), (o.name, true)];
        line(format!("news{i}"), o.by, top, o.at, o.at > was, words).on_press(move |s: &mut App, tx: &mut Tx| go(s, o.item, root, tx))
    }).collect();
    let mut fresh: Vec<(&Fresh, String)> = s.news.fresh.values().filter_map(|f| Some((f, name(s, f.item)?))).collect();
    fresh.sort_by_key(|f| (std::cmp::Reverse(f.0.at), f.0.item));
    let more = fresh.len().saturating_sub(8);
    let some = !fresh.is_empty();
    let changed: Vec<El> = fresh.into_iter().take(8).map(|(f, name)| {
        let id = f.item;
        line(format!("changed{id:x}"), f.by, vec![(s.called(f.by), true), ("changed".into(), false), (name, true)], f.at, false, None)
            .on_press(move |s: &mut App, tx: &mut Tx| go(s, id, None, tx))
    }).collect();
    let head = |w: &'static str| row().w_full().h(30.0).px(9.0).items_center().child(text(w).font(theme::UI_LABEL).color(t.soft));
    let empty = (none && !some).then(|| {
        col().w_full().px(18.0).py(22.0).gap(4.0).items_center()
            .child(text("Nothing new").font(theme::UI_STRONG).color(t.ink))
            .child(text("Comments, shared notes and tasks that are done").font(theme::UI).color(t.soft).w_full().wrap().align(rune::Align::Center))
    });
    menu::sheet(t).w(380.0).role("dialog").label("Notifications")
        .children(empty)
        .child(col().key("news-all").w_full().max_h(460.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(col().w_full()
            .children(news)
            .children((some && !none).then(|| menu::line(t)))
            .children(some.then(|| head("Changed since your last visit")))
            .children(changed)
            .children((more > 0).then(|| row().w_full().h(30.0).px(9.0).items_center().child(text(format!("and {more} more, with a dot in the list")).font(theme::UI_SMALL).color(t.soft))))))
        .children(some.then(|| menu::line(t)))
        .children(some.then(|| ui::plain(t, "all-seen", "Mark all as seen").w_full().on_press(|s: &mut App| {
            let all: Vec<(u64, i64)> = s.news.fresh.values().map(|f| (f.item, f.at)).collect();
            if let Some(l) = &s.sync.line {
                all.iter().for_each(|(i, at)| l.seen(*i, *at));
            }
            keep(s, all);
        })))
}
