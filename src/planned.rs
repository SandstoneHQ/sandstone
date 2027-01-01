//! The plan of a task on the screen: what stands beside its words, what was understood while a line is typed, and the
//! window that changes it. What a plan means is in `plan.rs`.

use rune::{Align, El, Side, TextEdit, Tx, col, el, icon, row, text};

use crate::app::App;
use crate::apps::tasks;
use crate::details::{self, Dating};
use crate::doc::{Kind, Ticker};
use crate::library::Undo;
use crate::menu::{self, line, sheet};
use crate::plan::{self, Every, Now, Plan, Said, Stands};
use crate::popup::{self, At, Menu};
use crate::theme::{self, Theme};
use crate::{editor, given, icons, people, remarks, spaces, ui, when};

/// The line that is being typed, and whether it may still turn into a plan.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hears {
    block: Option<u64>,
    typed: bool,
    /// Somebody said that these are only words.
    plain: bool,
}

impl App {
    /// The time on the wall.
    pub fn wall(&self) -> Now {
        Now { at: when::now(), offset: self.offset }
    }

    pub fn ticker(&self) -> Ticker {
        Ticker { me: self.me().map_or(0, |m| m.id), now: self.wall() }
    }

    /// Everybody a task in this note can be for, with the names that can be typed.
    pub fn names(&self, note: Option<u64>, space: spaces::Id) -> Vec<(i64, String)> {
        let all = match note.and_then(|id| self.note(id)) {
            Some(h) => given::could(self, h),
            None => given::in_space(self, space),
        };
        // Alone there is nobody to give anything to.
        if all.len() < 2 {
            return Vec::new();
        }
        let mine = self.me().map(|m| [(m.id, m.name.clone()), (m.id, "me".to_owned())]).into_iter().flatten().filter(|m| all.contains(&m.0));
        mine.chain(all.iter().filter(|p| !self.is_me(**p)).map(|p| (*p, self.called(*p)))).collect()
    }

    /// What is given to somebody else says who gave it.
    fn signed(&self, was: Plan, p: Plan) -> Plan {
        p.signed(&was, self.me().map_or(0, |m| m.id), when::now())
    }

    /// Changes the plan of a task, in the note that is open or in another one.
    pub fn replan(&mut self, note: u64, block: u64, tx: &mut Tx, f: impl FnOnce(&mut Plan)) {
        if self.note(note).is_some_and(|h| !self.may_edit(h)) {
            return self.refuse();
        }
        let Some(was) = tasks::plan_of(self, note, block) else { return };
        let mut p = was;
        f(&mut p);
        let p = self.signed(was, p);
        let before = tasks::kind_of(self, note, block);
        tasks::put_plan(self, note, block, p, tx);
        // In a note that is open its words have an undo of their own, and this is one of them.
        if p != was && let Some(k) = before && !(self.in_notes() && self.open.as_ref().is_some_and(|h| h.id == note)) {
            crate::back::keep(self, "Changed who does a task or when", Undo::Ticks { note, was: vec![(block, k)] });
        }
        if p.day.is_some() && was.day.is_none() { crate::remind::wanted(self) }
    }
}

/// What the plan becomes when these words are added to it.
fn joined(was: Plan, new: Plan) -> Plan {
    let mut p = was;
    if new.day.is_some() {
        p.day = new.day;
        p.minute = new.minute.or(was.minute);
    }
    p.every = new.every.or(was.every);
    if new.people().next().is_some() {
        (p.who, p.given) = (new.who, new.given);
    }
    p
}

/// Call when the words or the caret changed.
pub fn follow(s: &mut App, typed: bool) {
    let block = s.doc.focus();
    if s.hears.block != block {
        s.hears = Hears { block, ..Hears::default() };
    }
    s.hears.typed |= typed;
}

/// What the line with the caret says about who and when. Only at its end, and only while it is being typed: a line
/// from last week that says "tomorrow" is left alone.
pub fn heard(s: &App) -> Option<(u64, Said)> {
    let id = s.hears.block.filter(|_| s.hears.typed && !s.hears.plain && !s.reads() && s.slash.is_none())?;
    let b = s.doc.get(id).filter(|b| matches!(b.kind, Kind::Todo { done: false, .. }))?;
    let sel = s.doc.selection().filter(|x| x.anchor == x.head && x.head.id == id && x.head.at == b.edit.text.len())?;
    let h = s.open.as_ref()?;
    let said = plan::read(&b.edit.text[..sel.head.at], s.wall(), &s.names(Some(h.id), h.space))?;
    Some((id, said))
}

/// Takes what was understood out of the words and into the plan. True when there was something.
pub fn keep(s: &mut App, tx: &mut Tx) -> bool {
    let Some((id, said)) = heard(s) else { return false };
    let was = s.doc.plan(id).unwrap_or_default();
    let p = s.signed(was, joined(was, said.plan));
    s.doc.plan_line(id, said.at, p, tx.clock());
    s.hears.typed = false;
    if p.day.is_some() { crate::remind::wanted(s) }
    true
}

/// Leaves the words as they are. True when there was something to leave.
pub fn plain(s: &mut App) -> bool {
    let some = heard(s).is_some();
    s.hears.plain |= some;
    some
}

/// "Teo, every Friday, first on Fri 1 Jan".
pub fn words(s: &App, p: &Plan) -> String {
    let mut out: Vec<String> = p.people().map(|x| s.called(x)).collect();
    let day = p.day_words(s.wall());
    match p.every {
        Some(e) => {
            out.push(e.words());
            out.extend(day.map(|d| if e.after() { format!("now {d}") } else { format!("first {d}") }.replace("Today", "today").replace("Tomorrow", "tomorrow")));
        }
        None => out.extend(day),
    }
    out.join(" \u{b7} ")
}

/// What was understood, under the line that is typed.
pub fn view(s: &App, t: Theme) -> Option<El> {
    let (id, said) = heard(s)?;
    let p = joined(s.doc.plan(id).unwrap_or_default(), said.plan);
    let key = |k: &'static str| el().h(20.0).px(6.0).radius(5.0).center().border(1.0, t.line).child(text(k).font(theme::UI_SMALL).color(t.soft));
    let all = p.people().collect::<Vec<_>>();
    let room = (s.paper_w() - 40.0).max(200.0);
    let body = row().key("heard").h(t.tall(38.0)).pl(11.0).pr(9.0).gap(9.0).items_center().hover_fill(t.wash).radius(8.0).role("button").label(format!("Keep it: {}", words(s, &p))).preserve_focus_on_press(true)
        .on_press(|s: &mut App, tx: &mut Tx| if keep(s, tx) { editor::after(s, None, tx) })
        .child(if all.is_empty() { icon(if p.every.is_some() { &icons::RENEW } else { &icons::CALENDAR }, 16.0).color(t.soft) } else { given::faces(s, t, t.lift, &all, 20.0, 3) })
        .child(text(words(s, &p)).font(theme::UI_ON).color(t.ink).min_w(0.0).shrink().truncate())
        // What it understood matters more than which keys there are.
        .children((!t.phone && room > 460.0).then(|| row().gap(6.0).pl(6.0).items_center().child(key("Enter")).child(ui::small(t, "keep")).child(key("Esc")).child(ui::small(t, "only words"))));
    Some(menu::float(t).key("heard-box").py(0.0).px(0.0).max_w(room.min(620.0)).role("status").anchored_fit(editor::field_key(id), Side::Bottom, Align::Start, 6.0).child(body))
}

fn color(t: Theme, st: Stands) -> rune::Color {
    match st {
        Stands::Late(_) => t.red,
        Stands::Today => t.ink,
        _ => t.soft,
    }
}

/// What stands beside the words of a task: who, when, and that it comes back. `who` is everybody it is for, also when
/// only the task above it says so, `on` that it is ticked. None when there is nothing to say.
pub fn beside(s: &App, t: Theme, block: u64, p: &Plan, on: bool, long: bool) -> Option<El> {
    let now = s.wall();
    // Who ticked it and when, as far as that was written.
    if let Some((at, who)) = p.done.filter(|_| on && p.every.is_none()) {
        let when = when::short(at, now.at, now.offset);
        let said = if who == 0 || s.is_me(who) { when.clone() } else { format!("{}, {when}", s.called(who)) };
        // A long name leaves the room to the task.
        let name = (who != 0 && !s.is_me(who)).then(|| ui::small(t, s.called(who)).truncate().shrink_by(0.0).max_w(if t.phone { 90.0 } else { 130.0 }));
        return Some(row().key(format!("did{block:x}")).h(t.tall(26.0)).px(6.0).items_center().shrink_by(0.0).label(said).gap(5.0).children(name).child(ui::small(t, when)));
    }
    if !p.planned() {
        return None;
    }
    let all: Vec<i64> = p.people().collect();
    let day = p.day_words(now);
    let every = p.every.map(Every::words);
    let st = if on { Stands::Free } else { p.stands(now) };
    let label = [all.iter().map(|x| s.called(*x)).collect::<Vec<_>>().join(", "), day.clone().unwrap_or_default(), every.clone().unwrap_or_default()]
        .into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
    Some(row().key(format!("plan{block:x}")).min_w(if t.phone { 34.0 } else { 0.0 }).shrink().h(t.tall(26.0)).px(6.0).gap(7.0).items_center().radius(6.0).hover_fill(t.wash).cursor(rune::Cursor::Pointer)
        .role("button").label(label.clone()).help(label).focusable(true).focus_ring(2.0, 0.0, t.ink)
        .children((!all.is_empty()).then(|| given::faces(s, t, t.paper, &all, 18.0, 3)))
        .children(day.map(|d| text(d).font(theme::UI_SMALL).color(color(t, st))))
        .children(every.map(|e| if long { row().min_w(0.0).shrink().gap(5.0).items_center().child(icon(&icons::RENEW, 13.0).color(t.soft)).child(ui::small(t, e).min_w(0.0).shrink().truncate()) } else { row().child(icon(&icons::RENEW, 13.0).color(t.soft)) })))
}

/// Opens the window for a task.
pub fn open(s: &mut App, note: u64, block: u64, at: At, tx: &mut Tx) {
    let Some(p) = tasks::plan_of(s, note, block) else { return };
    let today = s.wall().day();
    let d = Dating::of(p.due(today).map(|d| when::Date { day: i64::from(d), minute: p.minute }), i64::from(today));
    let mut every = ui::typing(&p.every.map(Every::words).unwrap_or_default());
    every.focused = false;
    popup::open(s, Menu::Plan { note, block, at, d, every }, tx);
}

/// The window for the line that has the caret. False when that isn't a task.
pub fn open_here(s: &mut App, tx: &mut Tx) -> bool {
    let (Some(note), Some(id)) = (s.open.as_ref().map(|h| h.id), s.doc.focus()) else { return false };
    if s.doc.plan(id).is_none() || s.reads() {
        return false;
    }
    if keep(s, tx) {
        s.changed(tx);
    }
    let at = if s.doc.plan(id).is_some_and(|p| p.planned()) { format!("plan{id:x}") } else { format!("t{id:x}") };
    open(s, note, id, At::Key(at), tx);
    true
}

/// A day from the window. The next time counts from it.
pub fn set_day(s: &mut App, note: u64, block: u64, date: Option<when::Date>, tx: &mut Tx) {
    s.replan(note, block, tx, |p| {
        p.day = date.map(|d| d.day.clamp(0, 2_932_896) as i32);
        p.minute = date.and_then(|d| d.minute);
        // Without a day it can't come back. On another day only this time is: how it comes back stays.
        if p.day.is_none() { p.every = None }
    });
    if let Some(p) = tasks::plan_of(s, note, block)
        && let Some(Menu::Plan { every, .. }) = &mut s.menu
    {
        *every = TextEdit::new(p.every.map(Every::words).unwrap_or_default());
    }
}

fn set_every(s: &mut App, note: u64, block: u64, e: Option<Every>, tx: &mut Tx) {
    let today = s.wall().day();
    s.replan(note, block, tx, |p| {
        p.every = e;
        if let Some(e) = e {
            p.day = Some(e.first(p.due(today).unwrap_or(today)));
        }
    });
    let day = tasks::plan_of(s, note, block).and_then(|p| Some(when::Date { day: i64::from(p.day?), minute: p.minute }));
    if let Some(Menu::Plan { d, .. }) = &mut s.menu {
        d.show(day, i64::from(today));
    }
}

/// How often, as it is typed. Half a sentence changes nothing yet.
fn typed_every(s: &mut App, tx: &mut Tx) {
    let today = s.wall().day();
    let Some(Menu::Plan { note, block, every, .. }) = &s.menu else { return };
    let (note, block, said) = (*note, *block, every.text.trim().to_owned());
    let Some(p) = tasks::plan_of(s, note, block) else { return };
    if said.is_empty() {
        if p.every.is_some() { set_every(s, note, block, None, tx) }
    } else if let Some(e) = plan::read_every(&said, p.due(today).unwrap_or(today)) {
        set_every(s, note, block, Some(e), tx);
    }
}

const W: f32 = 312.0;

pub fn menu(s: &App, t: Theme, note: u64, block: u64, d: &Dating, every: &TextEdit) -> Option<El> {
    let p = tasks::plan_of(s, note, block)?;
    let today = s.wall().day();
    let from = p.due(today).unwrap_or(today);
    let chip = |key: String, words: String, on: bool| {
        let b = el().key(key).h(t.tall(28.0)).px(10.0).radius(7.0).center().role("button").label(words.clone()).focusable(true).focus_ring(2.0, 0.0, t.ink).preserve_focus_on_press(true)
            .child(text(words).font(theme::UI_SMALL).color(t.ink));
        if on { b.fill(t.chosen) } else { b.border(1.0, t.line).hover_fill(t.wash) }
    };
    let (_, m, day) = when::date(i64::from(from));
    // Rows that wrap need to know their width, or the window is measured as if they didn't.
    let wide = |r: El| if t.phone { r.w_full() } else { r.w(W - 28.0) };
    let often = [Every::Days(1), Every::Weeks(1, 0b001_1111), Every::Weeks(1, 1 << when::weekday(i64::from(from))), Every::Months(1, day as u8), Every::Years(1, m as u8, day as u8), Every::After(1, plan::Unit::Week)];
    // One that was typed isn't among them, and stands in the field.
    let chips = often.into_iter().enumerate().map(|(i, e)| {
        let on = p.every == Some(e);
        chip(format!("every{i}"), e.words(), on).on_press(move |s: &mut App, tx: &mut Tx| {
            set_every(s, note, block, (!on).then_some(e), tx);
            if let Some(Menu::Plan { every, .. }) = &mut s.menu {
                *every = TextEdit::new(if on { String::new() } else { e.words() });
            }
        })
    });
    let field = ui::input(every, "every", "Repeat, such as 2 weeks", t)
        .on_edit_opt(|s: &mut App| match &mut s.menu { Some(Menu::Plan { every, .. }) => Some(every), _ => None })
        .on_input_change(typed_every).on_submit(popup::close);
    let unclear = !every.text.trim().is_empty() && plan::read_every(&every.text, from).is_none();
    let could = s.note(note).map(|h| given::could(s, h)).filter(|a| a.len() > 1).unwrap_or_default();
    let alone = could.is_empty();
    let who = (!alone).then(|| wide(row()).flex_wrap().gap(6.0).role("group").label("Who it is for").children(could.into_iter().map(|x| {
        let on = p.people().any(|q| q == x);
        let b = row().key(format!("for{x}")).h(t.tall(30.0)).pl(5.0).pr(10.0).gap(7.0).items_center().radius(15.0).role("checkbox").label(s.called(x)).checked(on).focusable(true).focus_ring(2.0, 0.0, t.ink)
            .preserve_focus_on_press(true).max_w(200.0)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                let mut full = false;
                s.replan(note, block, tx, |p| full = !p.give(x, !on));
                if full {
                    s.say(format!("A task can be for {} people. For more, give each a line under it", plan::MOST), None, tx);
                }
            })
            .child(people::mark(s, x, 20.0)).child(text(s.called(x)).font(theme::UI_SMALL).color(t.ink).min_w(0.0).truncate());
        if on { b.fill(t.chosen) } else { b.border(1.0, t.line).hover_fill(t.wash) }
    })));
    // Where nobody else reads the note there is nobody to say it to.
    let said = remarks::on_block(s, note, block);
    let talk = said || !alone;
    let last = p.done.map(|(at, who)| {
        let when = when::short(at, when::now(), s.offset);
        ui::small(t, if who == 0 || s.is_me(who) { format!("Last done {when}") } else { format!("Last done by {}, {when}", s.called(who)) }).pl(8.0)
    });
    Some(sheet(t).w(W).px(14.0).py(14.0).gap(12.0).role("dialog").label("When, how often and who")
        .children(who)
        .child(details::calendar(s, t, d, p.due(today).map(|d| (i64::from(d), i64::from(d))), true, None))
        .child(line(t))
        .child(ui::boxed(t, Some(&icons::RENEW), every.focused, field))
        .children(unclear.then(|| ui::small(t, "Try every friday, 2 weeks, or 6 months after done")))
        .child(wide(row()).flex_wrap().gap(6.0).children(chips))
        .children(last)
        .children((talk || p.planned()).then(|| wide(row()).gap(8.0)
            .children(talk.then(|| {
                let words = if said { "Show comments" } else { "Comment" };
                ui::outline_with(t, "task-remark", &icons::COMMENT, words).grow(1.0).on_press(move |s: &mut App, tx: &mut Tx| remarks::on_line(s, note, block, tx))
            }))
            .children(p.planned().then(|| ui::plain(t, "no-plan", "Remove all of this").grow(1.0).on_press(move |s: &mut App, tx: &mut Tx| {
                popup::close(s, tx);
                s.replan(note, block, tx, |p| *p = Plan::NONE);
            }))))))
}

/// The small calendar beside a task without a plan. It shows for the line with the caret, or under the mouse.
pub fn start(t: Theme, note: u64, block: u64, seen: bool) -> El {
    let b = el().key(format!("when{block:x}")).size(t.tall(26.0), t.tall(26.0)).radius(6.0).center().hover_fill(t.wash).cursor(rune::Cursor::Pointer).role("button").label("When, how often and who").help("When, how often and who")
        .preserve_focus_on_press(true)
        .on_press(move |s: &mut App, tx: &mut Tx| open(s, note, block, At::Key(format!("when{block:x}")), tx))
        .child(icon(&icons::CALENDAR, 15.0).color(t.soft));
    if seen { b } else { b.group_opacity(0.004, 1.0) }
}

/// What a task in the note has at its right, or under it on a phone.
pub fn in_note(s: &App, t: Theme, i: usize, on: bool) -> Option<El> {
    let b = s.doc.blocks().get(i)?;
    let Kind::Todo { plan: p, .. } = b.kind else { return None };
    let (id, note) = (b.id, s.open.as_ref()?.id);
    if let Some(e) = beside(s, t, id, &p, on, t.phone) {
        let e = if p.planned() && !s.reads() {
            e.preserve_focus_on_press(true).on_press(move |s: &mut App, tx: &mut Tx| open(s, note, id, At::Key(format!("plan{id:x}")), tx))
        } else { e };
        return Some(e);
    }
    let focus = s.doc.focus() == Some(id) && s.doc.range().is_none();
    (!s.reads() && s.web.is_none() && (focus || !t.phone)).then(|| start(t, note, id, focus))
}

/// Whether what stands beside a task is so little that it fits there on a phone too: a face, or who ticked it.
pub fn short(p: &Plan) -> bool {
    p.day.is_none() && p.every.is_none() || p.done.is_some() && p.every.is_none()
}

/// The row of a task in a note: its words and what stands beside them.
pub fn put(t: Theme, words: El, beside: Option<El>, short: bool) -> El {
    match beside {
        None => words,
        Some(b) if t.phone && !short => col().grow(1.0).min_w(0.0).child(words).child(row().w_full().ml(-6.0).child(b)),
        Some(b) => row().grow(1.0).min_w(0.0).gap(8.0).items_start().child(words).child(row().h(t.body().line_height).items_center().child(b)),
    }
}
