//! Every checkbox there is, how each stands, and how one is drawn and ticked away from its note. Ticking one there ticks it in
//! its note. The app Tasks is made with the kit, in `kit/examples/tasks`, and says which of them are where on its page.

use std::collections::{HashMap, HashSet};

use rune::{El, Tx, col, el, icon, row, text};

use crate::app::App;
use crate::doc::{Changes, Data, Kind, new_id};
use crate::library::title;
use crate::mention::Mention;
use crate::stage::Stage;
use crate::plan::{self, Now, Plan, Stands, Who};
use crate::popup::{self, At, Menu};
use crate::store::{Head, Save, Write};
use crate::theme::{self, Theme};
use crate::{back, icons, planned, plug, ui, when};

/// A checkbox: the note, the block, and its place in the note.
#[derive(Clone, Debug, PartialEq)]
pub struct Tick {
    pub note: u64,
    pub data: Data,
    pub pos: f64,
    /// What is between it and the checkbox before, as far as that says which is a part of which: a paragraph, or the
    /// list item that is furthest out.
    pub gap: Option<Kind>,
}

/// How a task stands now. Worked out for all of them at once, because a list that comes back says it for its parts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Seen {
    done: bool,
    who: Who,
    /// The task whose day it goes by: itself, or the one it is a part of.
    root: Option<usize>,
    level: u8,
}

/// Ticked here a moment ago.
struct Held {
    before: Kind,
    /// Those that were ticked by the same press.
    press: u64,
}

#[derive(Default)]
pub struct Tasks {
    /// In the order of the notes, and in each as they are in it.
    pub all: Vec<Tick>,
    seen: Vec<Seen>,
    /// The day and minute that `seen` is about.
    asof: (i32, u16),
    /// Where each is in `all`.
    at: HashMap<u64, usize>,
    /// They have been read since the app opened.
    pub read: bool,
    /// Which reading of them is wanted, and what `Saver::turn` was when it was asked for.
    pub asked: u64,
    turn: Option<u64>,
    asked_turn: u64,
    /// Which notes were templates when they were read.
    aside: u64,
    /// They stay where they are until the page is opened again, so that nothing jumps away under the pointer.
    held: HashMap<u64, Held>,
    /// The same for cards of a board: the column each was in, and its place there.
    cards: HashMap<u64, (Option<String>, f64)>,
    presses: u64,
    /// How many checkboxes with words each note has, and how many of them are ticked, as somebody counts them who reads it. One that comes
    /// back is never done, so it doesn't count.
    pub boxes: HashMap<u64, (usize, usize)>,
}

const NOTE: f32 = 32.0;
const ROW: f32 = 38.0;
/// The note that gets a task that isn't in one.
const MINE: &str = "My tasks";
/// And in a folder that the page is of.
const THERE: &str = "Tasks";

pub(crate) fn plan_in(k: Kind) -> Plan {
    if let Kind::Todo { plan, .. } = k { plan } else { Plan::NONE }
}

/// The kinds of the tasks of one note with what is between them, and where each task is in that.
/// A checkbox that nobody wrote anything beside, such as in a note that is made to be filled in. It is in its note and on no list.
fn blank(t: &Tick) -> bool {
    t.data.text.trim().is_empty() && !plan_in(t.data.kind).planned()
}

pub(crate) fn list(all: &[Tick]) -> (Vec<Kind>, Vec<usize>) {
    let (mut kinds, mut at) = (Vec::with_capacity(all.len()), Vec::with_capacity(all.len()));
    for t in all {
        kinds.extend(t.gap);
        at.push(kinds.len());
        kinds.push(t.data.kind);
    }
    (kinds, at)
}

/// The place in `all` of the tasks of the note that `i` is in.
pub(crate) fn note_of(all: &[Tick], i: usize) -> std::ops::Range<usize> {
    let note = all[i].note;
    let a = all[..i].iter().rposition(|t| t.note != note).map_or(0, |j| j + 1);
    let b = all[i..].iter().position(|t| t.note != note).map_or(all.len(), |j| i + j);
    a..b
}

/// Which of these are ticked now.
pub(crate) fn done(all: &[Tick], now: Now) -> Vec<bool> {
    let mut out = Vec::with_capacity(all.len());
    while out.len() < all.len() {
        let r = note_of(all, out.len());
        let (kinds, at) = list(&all[r]);
        out.extend(at.iter().map(|i| plan::ticked(&kinds, *i, now)));
    }
    out
}

impl Tasks {
    /// Where a task is in `all`.
    /// It doesn't wait for a second press any more.
    pub(crate) fn let_card_go(&mut self, id: u64) { self.cards.remove(&id); }

    pub fn place(&self, id: u64) -> Option<usize> {
        self.at.get(&id).copied().filter(|i| self.all.get(*i).is_some_and(|t| t.data.id == id))
    }

    /// What it was before it was ticked here, or what it is.
    fn kind(&self, i: usize) -> Kind {
        self.held.get(&self.all[i].data.id).map_or(self.all[i].data.kind, |h| h.before)
    }

    fn look(&mut self, now: Now) {
        self.asof = (now.day(), now.minute());
        self.seen = vec![Seen::default(); self.all.len()];
        let mut a = 0;
        while a < self.all.len() {
            let r = note_of(&self.all, a);
            let (mut kinds, at) = list(&self.all[r.clone()]);
            for (i, at) in r.clone().zip(&at) {
                kinds[*at] = self.kind(i);
            }
            // The nearest tasks further out, for each.
            let mut over: Vec<(u8, usize)> = Vec::new();
            for (i, at) in r.clone().zip(&at) {
                match self.all[i].gap.map(|g| g.level()) {
                    Some(None) => over.clear(),
                    Some(Some(l)) => over.retain(|o| o.0 < l),
                    None => {}
                }
                let level = kinds[*at].level().unwrap_or(0);
                over.retain(|o| o.0 < level);
                let own = plan_in(kinds[*at]).day.is_some();
                let root = if own { Some(i) } else { over.last().and_then(|o| self.seen[o.1].root) };
                let was = plan::ticked(&kinds, *at, now);
                self.seen[i] = Seen { done: was != self.held.contains_key(&self.all[i].data.id), who: plan::people(&kinds, *at), root, level };
                over.push((level, i));
            }
            a = r.end;
        }
        self.boxes.clear();
        for (i, x) in self.seen.iter().enumerate() {
            let t = &self.all[i];
            if blank(t) || plan_in(self.held.get(&t.data.id).map_or(t.data.kind, |h| h.before)).every.is_some() { continue }
            let n = self.boxes.entry(t.note).or_default();
            *n = (n.0 + usize::from(x.done), n.1 + 1);
        }
    }
}

impl App {
    /// Reads them again. The page stays as it is until they come.
    pub fn ask_tasks(&mut self) {
        self.save_now();
        self.apps.tasks.asked += 1;
        self.apps.tasks.asked_turn = self.saver.turn();
        self.saver.ticks(self.apps.tasks.asked);
    }

    /// Reads them again once something was written since they were last asked for.
    pub(crate) fn keep_tasks(&mut self) {
        if self.apps.tasks.asked_turn != self.saver.turn() { self.ask_tasks() }
    }

    /// Whether nothing changed since they were read. If something did, this gives the turn to read them for.
    pub(crate) fn tasks_known(&mut self) -> Option<u64> {
        self.save_now();
        let turn = self.saver.turn();
        (!self.apps.tasks.read || self.apps.tasks.turn != Some(turn) || self.apps.tasks.aside != self.left_out(None).sum(&self.notes)).then_some(turn)
    }

    /// They were read for a plugin. What was asked for before is older than this.
    pub(crate) fn tasks_read(&mut self, turn: u64, all: Vec<Tick>, named: Vec<Mention>) {
        self.apps.tasks.asked += 1;
        self.apps.tasks.asked_turn = turn;
        self.tasks_came(self.apps.tasks.asked, all, named);
    }

    pub fn tasks_came(&mut self, n: u64, all: Vec<Tick>, named: Vec<Mention>) -> bool {
        let now = self.wall();
        if self.apps.tasks.asked != n {
            return false;
        }
        self.saver.known(all.iter().map(|t| t.data.id).chain(named.iter().map(|m| m.block)), all.iter().map(|t| t.note));
        self.news.named = named;
        // Nobody has to do what is written in a template.
        let aside = self.left_out(None);
        let out = aside.notes(&self.notes);
        let all: Vec<Tick> = if out.is_empty() { all } else { all.into_iter().filter(|t| !out.contains(&t.note)).collect() };
        let sum = aside.sum(&self.notes);
        let t = &mut self.apps.tasks;
        t.aside = sum;
        t.at = all.iter().enumerate().map(|(i, x)| (x.data.id, i)).collect();
        (t.all, t.read, t.turn) = (all, true, Some(t.asked_turn));
        t.look(now);
        crate::remind::look(self);
        crate::news::tell(self);
        true
    }
}

/// Pages say how late things are, so they look again when a minute has passed.
pub fn poll(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    if !(plug::shows_tasks(s) || matches!(s.apps.page, super::Page::Project(_) | super::Page::Projects | super::Page::Today) || s.open.as_ref().is_some_and(|h| h.card.is_some())) || s.apps.tasks.all.is_empty() && s.apps.page != super::Page::Today {
        return false;
    }
    let now = s.wall();
    tx.wake_at(clock + 60.0 - (now.at + now.offset).rem_euclid(60) as f64 + 0.2);
    if s.apps.tasks.asof == (now.day(), now.minute()) {
        return false;
    }
    s.apps.tasks.look(now);
    plug::tasks_changed(s);
    true
}

/// The plan of a task, in the note that is open or on the page.
pub fn plan_of(s: &App, note: u64, block: u64) -> Option<Plan> {
    if s.open.as_ref().is_some_and(|h| h.id == note) && s.doc.get(block).is_some() {
        return s.doc.plan(block);
    }
    s.apps.tasks.place(block).map(|i| plan_in(s.apps.tasks.all[i].data.kind))
}

pub fn put_plan(s: &mut App, note: u64, block: u64, p: Plan, tx: &mut Tx) {
    let Some(Kind::Todo { level, done, plan: was }) = kind_of(s, note, block) else { return };
    // One that comes back is never done for good.
    let done = done && p.every.is_none();
    let today = s.wall().day();
    s.plugs.redated(crate::pieces::Mark::Task(block), was.due(today), p.due(today));
    put_kinds(s, note, &[(block, Kind::Todo { level, done, plan: p })], tx);
}

pub(crate) fn kind_of(s: &App, note: u64, block: u64) -> Option<Kind> {
    let open = s.open.as_ref().filter(|h| h.id == note).and_then(|_| s.doc.get(block)).map(|b| b.kind);
    open.or_else(|| s.apps.tasks.place(block).map(|i| s.apps.tasks.all[i].data.kind))
}

/// What a task says, as far as it is known here.
pub(crate) fn words_of(s: &App, note: u64, block: u64) -> Option<String> {
    let open = s.open.as_ref().filter(|h| h.id == note).and_then(|_| s.doc.get(block)).map(|b| b.edit.text.clone());
    open.or_else(|| s.apps.tasks.place(block).map(|i| s.apps.tasks.all[i].data.text.clone()))
}

/// Takes a task that was just added out of its note again.
pub(crate) fn take_out(s: &mut App, note: u64, block: u64, words: &str, tx: &mut Tx) {
    if s.note(note).is_none_or(|h| !s.may_edit(h)) { return s.refuse() }
    if s.open.as_ref().is_some_and(|h| h.id == note) && s.doc.get(block).is_some() {
        let left = s.doc.data().into_iter().filter(|d| d.id != block).collect();
        if s.doc.merge(left, tx.clock()) {
            crate::editor::after(s, s.doc.focus(), tx);
            s.changed(tx);
            s.save_now();
        }
    } else if let Some(h) = s.notes.iter_mut().find(|h| h.id == note) {
        h.edited = when::now();
        if h.preview == words { h.preview.clear() }
        let head = h.clone();
        s.saver.save(Save { head, changes: Changes { written: Vec::new(), removed: vec![block] } });
        s.saver.index();
        s.relist();
    }
    s.ask_tasks();
    plug::tasks_changed(s);
}

/// Writes what tasks of one note are now, there and on the page.
fn put_kinds(s: &mut App, note: u64, new: &[(u64, Kind)], tx: &mut Tx) {
    let known = s.apps.tasks.turn == Some(s.saver.turn());
    let mut out = Vec::new();
    for t in s.apps.tasks.all.iter_mut().filter(|t| t.note == note) {
        if let Some((_, k)) = new.iter().find(|x| x.0 == t.data.id) {
            t.data.kind = *k;
            out.push((t.data.clone(), t.pos));
        }
    }
    // The note that is open has it too, with changes that may not be saved yet.
    if s.open.as_ref().is_some_and(|h| h.id == note) && new.iter().any(|x| s.doc.get(x.0).is_some()) {
        s.doc.set_kinds(new, tx.clock());
        s.changed(tx);
        s.save_now();
    } else if !out.is_empty() {
        written(s, note, out);
    }
    // Here they are already as they were just written.
    if known { s.apps.tasks.turn = Some(s.saver.turn()) }
    let now = s.wall();
    s.apps.tasks.look(now);
    plug::tasks_changed(s);
}

/// A task on one of its days, for the calendar.
#[derive(Clone, Copy)]
pub struct Dated<'a> {
    pub tick: &'a Tick,
    pub day: i64,
    pub minute: Option<u16>,
    pub done: bool,
    pub late: bool,
    /// A later time of one that comes back. It can't be ticked or moved yet.
    pub again: bool,
}

/// Tasks with a day of their own, in these notes and until `to`. What is done is gone, except what was ticked just now.
pub fn dated(s: &App, has: impl Fn(u64) -> bool, to: i64) -> Vec<Dated<'_>> {
    let k = &s.apps.tasks;
    let now = s.wall();
    let mut out = Vec::new();
    for (i, (t, x)) in k.all.iter().zip(&k.seen).enumerate() {
        if x.root != Some(i) || x.done && !k.held.contains_key(&t.data.id) || !has(t.note) {
            continue;
        }
        let p = plan_in(k.kind(i));
        let Some(mut d) = p.due(now.day()) else { continue };
        let one = Dated { tick: t, day: i64::from(d), minute: p.minute, done: x.done, late: !x.done && matches!(p.stands(now), Stands::Late(_)), again: false };
        out.push(one);
        // One that waits until it is done has no other days yet.
        let Some(e) = p.every.filter(|e| !e.after()) else { continue };
        for _ in 0..400 {
            let next = e.next(d);
            if next <= d || i64::from(next) > to { break }
            d = next;
            if d > now.day() { out.push(Dated { day: i64::from(d), done: false, late: false, again: true, ..one }) }
        }
    }
    out
}

/// Open tasks in these notes that have no day, neither their own nor that of the one they are a part of. What is for somebody else isn't
/// among them.
pub fn undated(s: &App, has: impl Fn(u64) -> bool) -> Vec<Dated<'_>> {
    let k = &s.apps.tasks;
    let me = s.me().map_or(0, |m| m.id);
    k.all.iter().zip(&k.seen).enumerate().filter(|(i, (t, x))| x.root.is_none_or(|r| r == *i) && (!x.done || k.held.contains_key(&t.data.id)) && has(t.note) && !t.data.text.trim().is_empty()).filter_map(|(i, (t, x))| {
        let p = plan_in(k.kind(i));
        let mine = p.who.iter().all(|w| *w == 0) || p.who.contains(&me);
        (p.day.is_none() && mine).then_some(Dated { tick: t, day: 0, minute: None, done: x.done, late: false, again: false })
    }).collect()
}

/// One of them on a day that a plugin has it on.
pub fn on_day(s: &App, id: u64, day: i64, again: bool, now: Now) -> Option<Dated<'_>> {
    let k = &s.apps.tasks;
    let i = k.place(id)?;
    let p = plan_in(k.kind(i));
    let done = !again && k.seen.get(i)?.done;
    Some(Dated { tick: &k.all[i], day, minute: p.minute, done, late: !again && !done && matches!(p.stands(now), Stands::Late(_)), again })
}

/// Opens the note of a task, with the caret in it.
pub fn go(s: &mut App, note: u64, block: u64, tx: &mut Tx) {
    s.look_into(note, tx);
    s.remind.then = Some((note, block));
}

/// A task as a plugin is told about it.
pub(crate) struct Told {
    pub id: u64,
    pub note: u64,
    /// The one with a day that it is a part of.
    pub of: Option<u64>,
    /// Of its own, or of the one it is a part of.
    pub day: Option<i32>,
    pub minute: Option<u16>,
    pub level: u8,
    pub done: bool,
    /// Ticked a moment ago on the page that is open.
    pub held: bool,
    pub late: bool,
    pub theirs: bool,
    pub given: bool,
    /// Whom it is for.
    pub who: Vec<i64>,
    pub text: String,
}

/// Those of some notes, as they are in them. Without what is ticked already, unless `all` is wanted: then only the parts of something
/// that is still open are ticked, and what was ticked a moment ago. `here` says that it is for the page that is open.
pub(crate) fn told(s: &App, has: impl Fn(u64) -> bool, all: bool, words: bool, here: bool) -> Vec<Told> {
    let (k, now) = (&s.apps.tasks, s.wall());
    let me = s.me().map_or(0, |m| m.id);
    let mut last = (0, false);
    // Elsewhere a tick is a tick at once.
    let real = if here || k.held.is_empty() { Vec::new() } else { done(&k.all, now) };
    let is_done = |i: usize| real.get(i).copied().unwrap_or(k.seen[i].done);
    k.all.iter().zip(&k.seen).enumerate().filter_map(|(i, (t, x))| {
        if last.0 != t.note { last = (t.note, has(t.note)) }
        if !last.1 || blank(t) { return None }
        let (held, done) = (here && k.held.contains_key(&t.data.id), is_done(i));
        // The parts of something open are shown with it, ticked or not.
        if done && !all && !held && x.root.is_none_or(|r| r == i || is_done(r)) { return None }
        let kind = |i: usize| if here { k.kind(i) } else { k.all[i].data.kind };
        let p = plan_in(kind(x.root.unwrap_or(i)));
        let own = x.root == Some(i);
        Some(Told {
            id: t.data.id, note: t.note, of: x.root.filter(|r| *r != i).map(|r| k.all[r].data.id), day: p.due(now.day()), minute: p.minute.filter(|_| own), level: x.level,
            done, held, late: own && !done && matches!(p.stands(now), Stands::Late(_)), theirs: x.who != Who::default() && !x.who.contains(&me), given: x.who != Who::default(),
            who: x.who.iter().copied().filter(|p| *p != 0).collect(),
            text: if words { t.data.text.clone() } else { String::new() },
        })
    }).collect()
}

// What it does.

pub fn tick(s: &mut App, block: u64, tx: &mut Tx) {
    let Some(i) = s.apps.tasks.place(block) else { return };
    let note = s.apps.tasks.all[i].note;
    if s.note(note).is_some_and(|h| !s.may_edit(h)) {
        return s.refuse();
    }
    // A second press takes back all that the first one did.
    if let Some(press) = s.apps.tasks.held.get(&block).map(|h| h.press) {
        let back: Vec<(u64, Kind)> = s.apps.tasks.held.iter().filter(|x| x.1.press == press).map(|(id, h)| (*id, h.before)).collect();
        s.apps.tasks.held.retain(|_, h| h.press != press);
        return ticked(s, note, block, &back, tx);
    }
    let by = s.ticker();
    let k = &mut s.apps.tasks;
    let r = note_of(&k.all, i);
    let (kinds, at) = list(&k.all[r.clone()]);
    let new: Vec<(u64, Kind)> = plan::tick(&kinds, at[i - r.start], by.now, by.me).into_iter()
        .filter_map(|(j, kind)| Some((k.all[r.start + at.iter().position(|x| *x == j)?].data.id, kind))).collect();
    k.presses += 1;
    for (id, _) in &new {
        let Some(t) = k.all[r.clone()].iter().find(|t| t.data.id == *id) else { continue };
        k.held.insert(*id, Held { before: t.data.kind, press: k.presses });
    }
    ticked(s, note, block, &new, tx);
}

/// Writes them, and remembers how they were.
fn ticked(s: &mut App, note: u64, block: u64, new: &[(u64, Kind)], tx: &mut Tx) {
    let was: Vec<(u64, Kind)> = new.iter().filter_map(|(id, _)| Some((*id, kind_of(s, note, *id)?))).collect();
    let words = s.apps.tasks.place(block).map(|i| s.apps.tasks.all[i].data.text.clone()).unwrap_or_default();
    let on = was.iter().zip(new).any(|(a, b)| a.0 == block && matches!((a.1, b.1), (Kind::Todo { done: true, .. }, Kind::Todo { done: false, .. })));
    put_kinds(s, note, new, tx);
    back::keep(s, format!("{} {}", if on { "Unticked" } else { "Ticked" }, back::named(&words)), crate::library::Undo::Ticks { note, was });
}

pub fn ticks_back(s: &mut App, note: u64, was: &[(u64, Kind)], tx: &mut Tx) {
    for (id, _) in was { s.apps.tasks.held.remove(id); }
    put_kinds(s, note, was, tx);
}

/// Ticks one that somebody was reminded of, as it was then. One that is done stays done.
pub fn tick_at(s: &mut App, block: u64, now: Now, tx: &mut Tx) {
    let all = &s.apps.tasks.all;
    let Some(i) = all.iter().position(|t| t.data.id == block) else { return };
    let (note, r) = (all[i].note, note_of(all, i));
    if s.note(note).is_none_or(|h| !s.may_edit(h)) {
        return;
    }
    let (kinds, at) = list(&all[r.clone()]);
    if plan::ticked(&kinds, at[i - r.start], now) {
        return;
    }
    let me = s.ticker().me;
    let new: Vec<(u64, Kind)> = plan::tick(&kinds, at[i - r.start], now, me).into_iter()
        .filter_map(|(j, kind)| Some((all[r.start + at.iter().position(|x| *x == j)?].data.id, kind))).collect();
    put_kinds(s, note, &new, tx);
}

/// Writes blocks of a note that isn't open, which was edited by that.
fn written(s: &mut App, note: u64, all: Vec<(Data, f64)>) {
    let Some(i) = s.notes.iter().position(|h| h.id == note) else { return };
    let mut head = s.notes.remove(i);
    head.edited = when::now();
    s.notes.insert(0, head.clone());
    s.saver.save(Save { head, changes: Changes { written: all, removed: Vec::new() } });
    s.saver.index();
    s.relist();
}

/// What the words of a new task say about who and when.
pub(crate) fn understood(s: &App, words: &str) -> Option<plan::Said> {
    plan::read(words.trim(), s.wall(), &s.names(None, s.home()))
}

/// The note that gets a task that isn't in one, if it is there.
pub(crate) fn mine(s: &App) -> Option<&Head> {
    mine_in(s, shown_folder(s))
}

fn mine_in(s: &App, of: Option<u64>) -> Option<&Head> {
    let ((home, folder), name) = place_in(s, of);
    s.notes.iter().filter(|h| h.space == home && h.trashed.is_none() && h.card.is_none() && title(h) == name && (folder.is_none() || h.folder == folder)).min_by_key(|h| h.created)
}

/// Where a new task goes, and the name of the note there: into the folder that Tasks shows, or it would not be on the page it was written on.
pub(crate) fn place(s: &App) -> (super::Place, &'static str) {
    place_in(s, shown_folder(s))
}

/// The one folder that Tasks shows, when it is open.
fn shown_folder(s: &App) -> Option<u64> {
    (s.apps.page == super::Page::One(super::Id::Tasks)).then(|| s.page_folder()).flatten()
}

fn place_in(s: &App, of: Option<u64>) -> (super::Place, &'static str) {
    of.and_then(|f| s.folder(f)).map_or(((s.home(), None), MINE), |f| ((f.space, Some(f.id)), THERE))
}

/// Adds a task that isn't in a note.
pub fn add(s: &mut App, words: &str, tx: &mut Tx) {
    let of = shown_folder(s);
    if let Some(undo) = add_in(s, words, of, None, tx) { back::keep(s, format!("Added {}", back::named(words)), undo) }
}

/// The same from anywhere, into this folder, and it says where that is.
/// Without a day of its own it is for `on`.
pub fn add_from(s: &mut App, words: &str, of: Option<u64>, on: Option<i32>, tx: &mut Tx) {
    let ((space, folder), name) = place_in(s, of);
    if !mine_in(s, of).map_or_else(|| s.may_add(space, folder), |h| s.may_edit(h)) { return s.refuse() }
    let undo = add_in(s, words, of, on, tx);
    s.ask_tasks();
    s.say(folder.map_or_else(|| format!("Added to the note {name}"), |f| format!("Added to {}", s.folder_name(Some(f)))), undo, tx);
}

/// A plan that says no day is for this one.
pub(crate) fn on(p: Plan, day: Option<i32>) -> Plan {
    if p.day.is_none() && p.every.is_none() { Plan { day, ..p } } else { p }
}

fn add_in(s: &mut App, words: &str, of: Option<u64>, day: Option<i32>, tx: &mut Tx) -> Option<crate::library::Undo> {
    let mut words = words.trim().to_owned();
    if words.is_empty() {
        return None;
    }
    let mut plan = Plan::NONE;
    if let Some(said) = understood(s, &words) {
        words.truncate(said.at);
        plan = said.plan;
    }
    plan = on(plan, day);
    if plan != Plan::NONE {
        plan = plan.signed(&Plan::NONE, s.ticker().me, when::now());
        if plan.day.is_some() { crate::remind::wanted(s) }
    }
    let data = Data::new(Kind::Todo { level: 0, done: false, plan }, words.clone());
    let (block, said) = (data.id, words.clone());
    // One note has them all, in each space. It is found by its name, so it can be moved to any folder.
    let ((space, folder), name) = place_in(s, of);
    let note = if let Some(note) = mine_in(s, of).map(|h| h.id) {
        if s.open.as_ref().is_some_and(|h| h.id == note) {
            let last = s.doc.len() - 1;
            s.doc.insert_after(last, data, tx.clock());
            s.changed(tx);
            s.save_now();
        } else if let Some(i) = s.notes.iter().position(|h| h.id == note) {
            let mut head = s.notes.remove(i);
            head.edited = when::now();
            if head.preview.is_empty() {
                head.preview = words;
            }
            s.notes.insert(0, head.clone());
            s.saver.write(Write::Append(Box::new(head), data));
            s.saver.index();
            s.relist();
        }
        note
    } else {
        let now = when::now();
        let head = Head { id: new_id(), title: name.into(), preview: words, created: now, edited: now, space, folder, ..Head::default() };
        let note = head.id;
        s.notes.insert(0, head.clone());
        s.saver.save(Save { head, changes: Changes { written: vec![(Data::new(Kind::Title, name), 0.0), (data, 1.0)], removed: Vec::new() } });
        s.saver.index();
        s.relist();
        note
    };
    plug::tasks_changed(s);
    Some(crate::library::Undo::Added { note, block, words: said })
}

/// The one that has the keyboard, or the first.
fn here(s: &App, tx: &Tx) -> Option<u64> {
    let at = tx.focused_path().and_then(|p| p.split('/').rev().find_map(|p| u64::from_str_radix(p.strip_prefix("tick").or_else(|| p.strip_prefix("task"))?, 16).ok()));
    at.or_else(|| plug::first_task(s))
}

pub fn tick_here(s: &mut App, tx: &mut Tx) -> bool {
    let Some(id) = here(s, tx) else { return false };
    tick(s, id, tx);
    tx.focus_when_shown(format!("tick{id:x}"), true);
    true
}

/// The window with the day and the people of the one that has the keyboard.
pub fn plan_here(s: &mut App, tx: &mut Tx) -> bool {
    let Some(id) = here(s, tx) else { return false };
    let Some(note) = s.apps.tasks.place(id).map(|i| s.apps.tasks.all[i].note) else { return false };
    planned::open(s, note, id, At::Key(format!("tick{id:x}")), tx);
    true
}

/// Forgets what was ticked a moment ago.
pub fn opened(s: &mut App) {
    s.apps.tasks.cards.clear();
    if s.apps.tasks.held.is_empty() { return }
    s.apps.tasks.held.clear();
    let now = s.wall();
    s.apps.tasks.look(now);
}

// Drawing.

/// A card of a board that is something to do: somebody has it, or it has a due date. The rest of a board is only on it.
pub(crate) struct Card {
    pub id: u64,
    pub day: Option<i32>,
    pub minute: Option<u16>,
    pub done: bool,
    pub held: bool,
    pub late: bool,
    pub who: Vec<i64>,
}

pub(crate) fn cards(s: &App, has: impl Fn(u64) -> bool, all: bool, here: bool) -> Vec<Card> {
    let aside = s.left_out(None);
    s.notes.iter().filter(move |h| h.trashed.is_none() && h.status.is_some() && !aside.has(h) && has(h.id)).filter_map(|h| {
        let who = crate::given::on(s, h);
        if who.is_empty() && h.date.is_none() { return None }
        let done = s.column(h)?.stage == Stage::Done;
        let held = here && s.apps.tasks.cards.contains_key(&h.id);
        if done && !all && !held { return None }
        Some(Card { id: h.id, day: h.date.and_then(|d| i32::try_from(d.day).ok()), minute: h.date.and_then(|d| d.minute), done, held, late: crate::details::late(s, h), who })
    }).collect()
}

/// Puts a card in the Done column of its board. A second press puts it back where it was.
pub fn tick_card(s: &mut App, id: u64, tx: &mut Tx) {
    if s.note(id).is_some_and(|h| !s.may_edit(h)) { return s.refuse() }
    if let Some((status, place)) = s.apps.tasks.cards.remove(&id) {
        let was = s.place(id, |h| (h.status, h.place) = (status.clone(), place));
        let words = s.note(id).map_or("", title).to_owned();
        back::note(s, was, format!("Unticked {}", back::named(&words)));
        return s.relist();
    }
    let Some(h) = s.note(id) else { return };
    let all = s.columns(h.folder);
    let done = s.column(h).is_some_and(|c| c.stage == Stage::Done);
    // One that is done already goes back to the start.
    let to = if done { all.iter().find(|c| c.stage != Stage::Done) } else { all.iter().rfind(|c| c.stage == Stage::Done) };
    let Some(to) = to.map(|c| c.id.clone()) else {
        let words = format!("The board of {} has no status that counts as done", s.folder_name(h.folder));
        return s.say(words, None, tx);
    };
    let (was, place) = ((h.status.clone(), h.place), super::kanban::last_place(s, h.folder, &to));
    let words = format!("{} {}", if done { "Unticked" } else { "Ticked" }, back::named(title(h)));
    let before = s.place(id, |h| (h.status, h.place) = (Some(to.clone()), place));
    s.apps.tasks.cards.insert(id, was);
    back::note(s, before, words);
    s.relist();
}

/// Whether a card was ticked here a moment ago. It stays on the page until that is left.
pub(crate) fn ticked_card(s: &App, id: u64) -> bool { s.apps.tasks.cards.contains_key(&id) }

/// The name of the note over what is in it.
pub(crate) fn head_h(t: Theme) -> f32 {
    if t.phone { 40.0 } else { NOTE }
}

/// The name of a note, which opens it.
fn from(s: &App, t: Theme, key: String, id: u64, small: bool, live: bool) -> El {
    let words = s.note(id).map_or("", title).to_owned();
    let b = row().key(key).h(if small { t.tall(26.0) } else { head_h(t) - 4.0 }).px(if small { 6.0 } else { 7.0 }).gap(8.0).items_center().radius(6.0).min_w(0.0).shrink()
        .child(text(words.clone()).font(if small { theme::UI_SMALL } else { theme::UI_STRONG }).color(if small { t.soft } else { t.ink }).min_w(0.0).shrink().truncate());
    if !live { return b }
    b.hover_fill(t.wash).cursor(rune::Cursor::Pointer).role("button").label(words).focusable(true).focus_ring(2.0, 0.0, t.ink)
        .on_press(move |s: &mut App, tx: &mut Tx| s.look_into(id, tx))
}

/// The name of a note with its folder, for over its tasks.
pub(crate) fn name(s: &App, t: Theme, id: u64, live: bool) -> El {
    let Some(h) = s.note(id) else { return el() };
    let b = from(s, t, format!("from{id:x}"), id, false, live).ml(-7.0)
        .child(text(s.folder_name(h.folder).to_owned()).font(theme::UI_SMALL).color(t.soft).max_w(200.0).truncate());
    row().w_full().h(head_h(t)).child(b)
}

/// How tall one is about.
pub(crate) fn tall(t: Theme) -> f32 {
    t.tall(ROW)
}

/// One of them, by its place in `Tasks::all`, `level` steps in. `named` says which note it is from.
pub(crate) fn one(s: &App, t: Theme, i: usize, level: u8, named: bool, live: bool) -> El {
    let (Some(k), Some(seen)) = (s.apps.tasks.all.get(i), s.apps.tasks.seen.get(i)) else { return el() };
    let (id, note, on, p) = (k.data.id, k.note, seen.done, plan_in(k.data.kind));
    let b = el().size(17.0, 17.0).radius(6.0).center();
    let b = if on { b.fill(t.ink).child(icon(&icons::CHECK, 12.0).color(t.paper)) } else { b.border(1.5, t.soft) };
    let held = s.apps.tasks.held.contains_key(&id);
    let end = if held && on && p.every.is_some() {
        // It is done, and this says when it is back.
        p.day_words(s.wall()).map(|d| el().h(t.tall(26.0)).px(6.0).center().child(ui::small(t, format!("Done. Next: {d}"))))
    } else {
        // On a phone the name of its note is in the same line. Then the sign says enough that it comes back.
        planned::beside(s, t, id, &p, on, !(t.phone && named)).map(|e| if live && p.planned() {
            e.on_press(move |s: &mut App, tx: &mut Tx| planned::open(s, note, id, At::Key(format!("plan{id:x}")), tx))
        } else { e })
    };
    let end = end.or_else(|| (live && s.note(note).is_some_and(|h| s.may_edit(h))).then(|| planned::start(t, note, id, t.phone)));
    let place = named.then(|| from(s, t, format!("of{id:x}"), note, true, live).max_w(200.0));
    // Only the box ticks. As large as the finger or the pointer needs, around a small box.
    let b = if live {
        let reach = if t.phone { 14.0 } else { 6.0 };
        el().size(17.0, 17.0).child(b).child(el().key(format!("tick{id:x}")).absolute(-reach, -reach).size(17.0 + 2.0 * reach, 17.0 + 2.0 * reach).radius(8.0).hover_fill(t.ink.alpha(0.05))
            .cursor(rune::Cursor::Pointer).role("checkbox").label(k.data.text.clone()).checked(on).focusable(true).focus_ring(2.0, -2.0, t.ink).preserve_focus_on_press(true)
            .on_press(move |s: &mut App, tx: &mut Tx| tick(s, id, tx)))
    } else { b };
    let words = text(k.data.text.clone()).font(theme::UI_LINE).color(if on { t.soft } else { t.ink }).min_w(0.0).wrap_anywhere();
    let r = row().key(format!("task{id:x}")).grow(1.0).min_w(0.0).min_h(t.tall(ROW)).py(if t.phone { 11.0 } else { 8.0 }).gap(11.0).items_start()
        .child(el().pt(3.0).child(b)).child(words.grow(1.0));
    let r = if live {
        r.radius(4.0).cursor(rune::Cursor::Pointer).hover_fill(t.wash).role("button").label(format!("Open {}", k.data.text)).focusable(true).focus_ring(2.0, -1.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| go(s, note, id, tx))
    } else { r };
    let r = if live && s.note(note).is_some_and(|h| s.may_edit(h)) {
        let words = k.data.text.clone();
        let r = r.on_secondary_press(move |s: &mut App, p, tx| planned::open(s, note, id, At::Point([p.x, p.y]), tx));
        crate::drag::source(t, r, crate::drag::What::Task(id), move |_| words.clone())
    } else { r };
    let pad = f32::from(level) * 24.0;
    // On a phone the words need the whole width.
    let under = t.phone && (place.is_some() || !planned::short(&p));
    let beside = row().gap(2.0).items_center().min_w(0.0);
    let whole = if under {
        col().w_full().pl(pad).child(r.w_full().pb(0.0).min_h(0.0)).child(beside.pl(22.0).pb(6.0).children(end).children(place))
    } else {
        row().w_full().pl(pad).gap(8.0).items_start().child(r).child(if p.planned() { beside.h(t.tall(ROW)).children(place).children(end) } else { beside.h(t.tall(ROW)).children(end).children(place) })
    };
    col().w_full().hover_group_pointer().opacity(if crate::tray::holds(s, id) { 0.4 } else { 1.0 }).child(whole).child(ui::hair(t))
}

/// A card among the tasks: a box, its title, its column, its day and its people. `named` says which folder it is of.
pub(crate) fn card(s: &App, t: Theme, h: &Head, named: bool, live: bool) -> El {
    let (id, Some(c)) = (h.id, s.column(h)) else { return el() };
    let (on, late, words) = (c.stage == Stage::Done, crate::details::late(s, h), title(h).to_owned());
    let b = el().size(17.0, 17.0).radius(6.0).center();
    let b = if on { b.fill(t.ink).child(icon(&icons::CHECK, 12.0).color(t.paper)) } else { b.border(1.5, t.soft) };
    let b = if live {
        let reach = if t.phone { 14.0 } else { 6.0 };
        el().size(17.0, 17.0).child(b).child(el().key(format!("done{id:x}")).absolute(-reach, -reach).size(17.0 + 2.0 * reach, 17.0 + 2.0 * reach).radius(8.0).hover_fill(t.ink.alpha(0.05))
            .cursor(rune::Cursor::Pointer).role("checkbox").label(words.clone()).checked(on).focusable(true).focus_ring(2.0, -2.0, t.ink).preserve_focus_on_press(true)
            .on_press(move |s: &mut App, tx: &mut Tx| tick_card(s, id, tx)))
    } else { b };
    let r = row().key(format!("card{id:x}")).grow(1.0).min_w(0.0).min_h(t.tall(ROW)).py(if t.phone { 11.0 } else { 8.0 }).gap(11.0).items_start()
        .child(el().pt(3.0).child(b)).child(text(words.clone()).font(theme::UI_LINE).color(if on { t.soft } else { t.ink }).min_w(0.0).wrap_anywhere().grow(1.0));
    let r = if live {
        r.radius(4.0).cursor(rune::Cursor::Pointer).hover_fill(t.wash).role("button").label(format!("Open {words}")).focusable(true).focus_ring(2.0, -1.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| s.look_into(id, tx))
            .on_secondary_press(move |s: &mut App, p, tx| popup::open(s, Menu::Note { id, at: At::Point([p.x, p.y]) }, tx))
    } else { r };
    let r = if live && s.may_edit(h) { crate::drag::source(t, r, crate::drag::What::Note(id), move |_| words.clone()) } else { r };
    let place = named.then(|| text(s.folder_name(h.folder).to_owned()).font(theme::UI_SMALL).color(t.soft).max_w(160.0).truncate());
    let column = row().h(24.0).shrink_by(0.0).px(8.0).gap(6.0).items_center().radius(6.0).fill(t.wash).child(crate::stage::ring(c.stage, 12.0, t))
        .child(text(c.name.clone()).font(theme::UI_SMALL).color(t.ink).max_w(120.0).truncate()).help(format!("Status {}", c.name));
    let date = h.date.map(|d| if late { text(crate::details::late_words(s, d)).font(theme::UI_SMALL).color(t.red) }
        else { text(crate::when::date_words(d, crate::when::today(s.offset))).font(theme::UI_SMALL).color(t.soft) }.shrink_by(0.0).help("Due date"));
    let who = crate::given::on(s, h);
    let faces = (!who.is_empty()).then(|| crate::given::faces(s, t, t.paper, &who, 20.0, 3).shrink_by(0.0).help(who.iter().map(|p| s.called(*p)).collect::<Vec<_>>().join(", ")));
    let beside = row().gap(10.0).items_center().min_w(0.0);
    let whole = if t.phone {
        col().w_full().child(r.w_full().pb(0.0).min_h(0.0)).child(beside.w_full().flex_wrap().pl(28.0).pt(5.0).pb(11.0).child(column).children(date).children(place).children(faces))
    } else {
        row().w_full().gap(10.0).items_start().child(r).child(beside.h(t.tall(ROW)).pr(6.0).children(place).child(column).children(date).children(faces))
    };
    col().w_full().opacity(if s.hand.as_ref().is_some_and(|h| !h.still && h.what == crate::drag::What::Note(id)) { 0.4 } else { 1.0 }).child(whole).child(ui::hair(t))
}

/// A task that is still to do, or that was ticked here a moment ago.
pub(crate) struct Open {
    /// Its place in `Tasks::all`.
    pub at: usize,
    pub day: Option<i32>,
    pub minute: Option<u16>,
    pub who: Who,
    pub late: bool,
    pub done: bool,
    pub repeats: bool,
}

/// Those of some notes. The parts of one with a day go by that, unless they are for somebody.
pub(crate) fn open_in(s: &App, has: impl Fn(u64) -> bool) -> Vec<Open> {
    let (k, now) = (&s.apps.tasks, s.wall());
    k.all.iter().zip(&k.seen).enumerate().filter(|(i, (t, x))| has(t.note) && !blank(t) && (!x.done || k.held.contains_key(&t.data.id))
        && (x.root.is_none_or(|r| r == *i) || plan_in(k.kind(*i)).people().next().is_some())).map(|(i, (_, x))| {
        let p = plan_in(k.kind(i));
        Open { at: i, day: p.due(now.day()), minute: p.minute, who: x.who, late: matches!(p.stands(now), Stands::Late(_)), done: x.done, repeats: p.every.is_some() }
    }).collect()
}

/// Every task that counts, with its note and whether it is done: not a part of another one that is nobody's. One that comes back is never
/// done, so it doesn't count.
fn each(s: &App, mut f: impl FnMut(u64, bool)) {
    let k = &s.apps.tasks;
    for (i, (t, x)) in k.all.iter().zip(&k.seen).enumerate() {
        if !blank(t) && (x.root.is_none_or(|r| r == i) || plan_in(k.kind(i)).people().next().is_some()) && plan_in(k.kind(i)).every.is_none() { f(t.note, x.done) }
    }
}

/// How many of them are done, and how many there are.
pub(crate) fn done_in(s: &App, has: impl Fn(u64) -> bool) -> (usize, usize) {
    let mut n = (0, 0);
    each(s, |note, done| if has(note) { n = (n.0 + usize::from(done), n.1 + 1) });
    n
}

/// One on another page.
pub(crate) fn line(s: &App, t: Theme, i: usize) -> El {
    one(s, t, i, 0, true, true)
}

pub(crate) fn words(s: &App, i: usize) -> String {
    s.apps.tasks.all.get(i).map(|k| k.data.text.clone()).unwrap_or_default()
}

/// The first of them, for a picture of the page.
pub fn some(s: &App, t: Theme, n: usize, w: f32) -> Option<El> {
    let has: HashSet<u64> = s.notes_in(None).map(|h| h.id).collect();
    let mut all = open_in(s, |n| has.contains(&n));
    all.sort_by_key(|x| (x.day.unwrap_or(i32::MAX), x.minute.unwrap_or(1440), x.at));
    (!all.is_empty()).then(|| col().w(w).children(all.iter().take(n).map(|x| one(s, t, x.at, 0, true, false))))
}
