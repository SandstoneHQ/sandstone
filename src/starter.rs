//! Starting a project from an old one. Any folder can be the beginning of the next: its notes, folders, board and lists
//! come along as they were before anybody worked on them. Days are counted back from the new last day. Who did what, who
//! it was shared with and what was said about it stay where they are.

use std::collections::HashMap;

use rune::{El, Mark, TextEdit, Tx, col, el, icon, row, text};

use crate::app::App;
use crate::apps::canvas::{Canvas, Thing, What};
use crate::apps::inset::Inset;
use crate::doc::{Changes, Data, Kind, new_id};
use crate::library::{Scope, Undo, title};
use crate::over::{self, Over};
use crate::plan::Plan;
use crate::project::Health;
use crate::store::{Folder, Head, Save, Write};
use crate::theme::{self, Theme};
use crate::{icons, links, ui, when};
use crate::ui::SoftEdge;

pub struct Starter {
    /// The old one, or what a ready-made template is as a folder.
    pub(crate) old: Folder,
    pub name: TextEdit,
    pub day: TextEdit,
    pub parts: Vec<Part>,
    /// The due date of the old one. Without one it is the last day in it, and what is on that.
    pub(crate) last: Option<(i32, Option<String>)>,
    pub(crate) trouble: Option<String>,
}

/// What becomes of the days in it.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Dates {
    /// There is no due date, so nothing has one.
    None,
    Until(i32),
    /// They stay, which is how a template knows how far each is from the end.
    Same,
}

/// Where the copy goes.
pub(crate) struct To {
    pub name: String,
    pub parent: Option<u64>,
    pub space: crate::spaces::Id,
    pub dates: Dates,
}

/// A folder in it, a note with what it says, or a canvas with what is on it.
pub struct Part {
    pub id: u64,
    pub name: String,
    /// How far in, and the folders around it, the outermost first.
    pub around: Vec<u64>,
    pub note: Option<(Head, Vec<(Data, f64)>)>,
    pub drawn: Option<(Canvas, Vec<Thing>)>,
    pub on: bool,
}

fn typed(s: &mut App) -> Option<&mut Starter> {
    match &mut s.over { Some(Over::Starter(w)) => Some(w), _ => None }
}

/// The days of a note that move with the project: its own, and those of tasks. One that repeats goes by its rule.
pub(crate) fn days(h: &Head, blocks: &[(Data, f64)]) -> Vec<(i32, String)> {
    let own = h.date.and_then(|d| Some((i32::try_from(d.day).ok()?, title(h).to_owned())));
    let tasks = blocks.iter().filter_map(|(d, _)| match d.kind {
        Kind::Todo { plan: Plan { day: Some(day), every: None, .. }, .. } => Some((day, d.text.trim().to_owned())),
        _ => None,
    });
    own.into_iter().chain(tasks).collect()
}

pub fn open(s: &mut App, folder: u64, tx: &mut Tx) {
    let Some(w) = read(s, folder) else { return };
    over::open(s, Over::Starter(Box::new(w)), Some("start-name"), tx);
}

/// A folder with everything that can be copied from it.
pub(crate) fn read(s: &mut App, folder: u64) -> Option<Starter> {
    let old = s.folder(folder)?.clone();
    s.save_now();
    let hand = s.saver.hand();
    let mut parts = Vec::new();
    let mut trouble = None;
    // The notes of a folder come before the folders in it.
    let mut todo = vec![(folder, Vec::new())];
    while let Some((id, around)) = todo.pop() {
        if id != folder {
            parts.push(Part { id, name: s.folder_name(Some(id)).to_owned(), around: around.clone(), note: None, drawn: None, on: true });
        }
        let inside: Vec<u64> = around.iter().copied().chain((id != folder).then_some(id)).collect();
        let mut notes: Vec<&Head> = s.notes.iter().filter(|h| h.folder == Some(id) && h.trashed.is_none() && h.card.is_none() && h.update.is_none()).collect();
        notes.sort_by_cached_key(|h| (h.date.map_or(i64::MAX, |d| d.day), crate::words::fold(title(h)), h.id));
        for h in notes {
            match hand.load(h.id) {
                Ok(blocks) => parts.push(Part { id: h.id, name: title(h).to_owned(), around: inside.clone(), note: Some((h.clone(), blocks)), drawn: None, on: true }),
                Err(e) => trouble = Some(format!("{} could not be read: {e}", title(h))),
            }
        }
        for c in s.canvases_of(id) {
            match hand.things(c.id) {
                Ok(on) => parts.push(Part { id: c.id, name: c.name.clone(), around: inside.clone(), note: None, drawn: Some((c.clone(), on)), on: true }),
                Err(e) => trouble = Some(format!("{} could not be read: {e}", c.name)),
            }
        }
        let mut more: Vec<&Folder> = s.folders.iter().filter(|f| f.parent == Some(id)).collect();
        more.sort_by(|a, b| b.pos.total_cmp(&a.pos));
        todo.extend(more.into_iter().map(|f| (f.id, inside.clone())));
    }
    // What is in the calendar says more about when a project ends than a task does.
    let all = |own: bool| parts.iter().filter_map(|p| p.note.as_ref()).flat_map(|(h, b)| days(h, if own { &[] } else { b })).max_by_key(|d| d.0);
    let last = all(true).into_iter().chain(all(false)).max_by_key(|d| d.0).map(|(d, what)| (d, Some(what)));
    let last = old.due.map(|d| (d, None)).or(last);
    Some(Starter { old, name: ui::typing(""), day: TextEdit::new(""), parts, last, trouble })
}

/// Where each day of the old project goes when its last one becomes `to`. What would be over by now is spread, in the
/// order it had, over the days until the first that is on time.
pub fn moved(old: &[i32], last: i32, to: i32, today: i32) -> HashMap<i32, i32> {
    let mut all = old.to_vec();
    all.sort_unstable();
    all.dedup();
    let by = to - last;
    let late = all.iter().take_while(|d| **d + by < today).count();
    let end = all.get(late).map_or(today, |d| d + by).max(today);
    all.iter().enumerate().map(|(i, d)| (*d, if i < late { today + (end - today) * i as i32 / late as i32 } else { d + by })).collect()
}

/// A task as it was before anybody did it.
pub(crate) fn fresh(p: Plan, to: Option<&HashMap<i32, i32>>, by: i32, today: i32) -> Plan {
    let mut n = Plan { every: p.every, ..Plan::NONE };
    let Some(day) = p.day else { return n };
    match (p.every, to) {
        (Some(e), _) => {
            let from = if to.is_some() { (day + by).max(today) } else { today };
            n.day = Some(if e.after() { from } else { e.first(from) });
        }
        (None, Some(to)) => n.day = to.get(&day).copied(),
        (None, None) => {}
    }
    if n.day.is_some() { n.minute = p.minute }
    n
}

/// The day that is typed: none, one that can't be read, or that one.
pub(crate) fn day(s: &App, w: &Starter) -> Result<Option<i32>, ()> {
    let said = w.day.text.trim();
    if said.is_empty() { return Ok(None) }
    when::read_day(said, when::today(s.offset)).and_then(|d| i32::try_from(d).ok()).map(Some).ok_or(())
}

fn is_on(w: &Starter, p: &Part) -> bool {
    p.on && p.around.iter().all(|a| w.parts.iter().find(|x| x.id == *a).is_none_or(|x| x.on))
}

pub fn start(s: &mut App, tx: &mut Tx) {
    let Some(Over::Starter(w)) = &s.over else { return };
    let Ok(to) = day(s, w) else { return };
    let Some(old) = s.folder(w.old.id).cloned() else { return over::close(s, tx) };
    let Some(Over::Starter(w)) = s.over.take() else { return };
    let name = match w.name.text.trim() { "" => again(s, &old.name), n => n.to_owned() };
    // Beside the old one, where they may.
    // One like a private folder is as private, and for nobody else yet.
    let space = if s.may_unhide(&old) { s.around(old.space).map(|x| s.add_hidden(&name, x)) } else { old.space };
    let (made, count, drawn) = copy(s, &w, To { name: name.clone(), parent: old.parent, space, dates: to.map_or(Dates::None, Dates::Until) });
    s.go(Scope::Folder(made));
    s.say(format!("{name} is ready, with {}", crate::tags::many(count)), Some(Undo::Started(made, drawn)), tx);
}

/// The days of what is chosen, and where each goes when the due date is `to`.
pub(crate) fn new_days(s: &App, w: &Starter, to: i32) -> HashMap<i32, i32> {
    let all: Vec<i32> = w.parts.iter().filter(|p| is_on(w, p)).filter_map(|p| p.note.as_ref()).flat_map(|(h, b)| days(h, b)).map(|d| d.0).collect();
    let today = s.wall().day();
    moved(&all, w.last.as_ref().map_or(today, |l| l.0), to, today)
}

/// A new project that isn't anywhere yet.
pub(crate) struct Made {
    pub folder: Folder,
    /// Those in it, each after the one it is in.
    pub folders: Vec<Folder>,
    pub notes: Vec<Save>,
    pub canvases: Vec<(Canvas, Vec<Thing>)>,
}

pub(crate) fn make(s: &App, w: &Starter, to: &To) -> Made {
    let (old, name) = (&w.old, &to.name);
    let today = s.wall().day();
    let parts: Vec<&Part> = w.parts.iter().filter(|p| is_on(w, p)).collect();
    let last = w.last.as_ref().map_or(today, |l| l.0);
    let map = match to.dates {
        Dates::None => None,
        Dates::Until(to) => Some(new_days(s, w, to)),
        Dates::Same => Some(parts.iter().filter_map(|p| p.note.as_ref()).flat_map(|(h, b)| days(h, b)).map(|d| (d.0, d.0)).collect()),
    };
    let by = if let Dates::Until(to) = to.dates { to - last } else { 0 };
    // Everything in it gets a name of its own first, so that what points at something in it points at the copy.
    let mut ids: HashMap<u64, u64> = parts.iter().map(|p| (p.id, new_id())).collect();
    let root = new_id();
    ids.insert(old.id, root);
    let column = old.columns.as_ref().and_then(|c| c.first().cloned()).or_else(|| s.columns(Some(old.id)).first().cloned()).map(|c| c.id);
    let now = when::now();
    let called = |t: &str| t.replace(&old.name, name);
    let mut folders: Vec<Folder> = Vec::new();
    let mut notes: Vec<Save> = Vec::new();
    let mut canvases = Vec::new();
    for p in &parts {
        if let Some((c, on)) = &p.drawn {
            // The notes on it are the new ones too.
            let on = on.iter().cloned().map(|mut t| {
                if let What::Note { note, .. } = &mut t.what && let Some(new) = ids.get(note) { *note = *new }
                t
            }).collect();
            let pos = s.apps.canvas.all.last().map_or(0.0, |c| c.pos) + 1.0 + canvases.len() as f64;
            canvases.push((Canvas { id: ids[&c.id], name: called(&c.name), folder: c.folder.map(|f| ids[&f]), space: None, pos }, on));
            continue;
        }
        let Some((h, blocks)) = &p.note else {
            if let Some(f) = s.folder(p.id) {
                folders.push(Folder { id: ids[&p.id], parent: f.parent.map(|x| ids[&x]), name: called(&f.name), project: f.project.map(|_| Health::Unsaid), due: f.due.and_then(|d| map.as_ref().map(|_| d + by)), templates: false, ..f.clone() });
            }
            continue;
        };
        let mut head = Head {
            id: ids[&h.id], title: called(&h.title), preview: h.preview.clone(), created: now, edited: now, folder: h.folder.map(|f| ids[&f]), tags: h.tags.clone(),
            status: h.status.as_ref().and(column.clone()), place: h.place, picture: h.picture, ..Head::default()
        };
        head.date = h.date.and_then(|d| Some(when::Date { day: i64::from(*map.as_ref()?.get(&i32::try_from(d.day).ok()?)?), ..d }));
        if let (Some(was), Some(now)) = (h.date, head.date) { head.times = h.times.moved((now.day - was.day) as i32, now.day) }
        let written = blocks.iter().map(|(d, pos)| {
            let mut d = Data { id: new_id(), ..d.clone() };
            match &mut d.kind {
                Kind::Title => d.text = called(&d.text),
                Kind::Todo { done, plan, .. } => (*done, *plan) = (false, fresh(*plan, map.as_ref(), by, today)),
                Kind::Inset(i) => *i = Inset { of: ids.get(&i.of).copied().unwrap_or(i.of), ..*i },
                _ => {}
            }
            for m in &mut d.marks {
                if let Mark::Link(to) = &mut m.mark && let Some(new) = links::note(to).and_then(|n| ids.get(&n)) {
                    *to = links::address(*new);
                }
            }
            if matches!(d.kind, Kind::Title) && d.text.len() != head.title.len() { d.marks.clear() }
            (d, *pos)
        }).collect();
        notes.push(Save { head, changes: Changes { written, removed: Vec::new() } });
    }
    let due = match to.dates { Dates::None => None, Dates::Until(to) => old.due.and(Some(to)), Dates::Same => Some(last).filter(|_| w.last.is_some()) };
    let folder = Folder {
        id: root, name: name.trim().into(), space: to.space, parent: to.parent, pos: s.folders.last().map_or(1.0, |f| f.pos + 1.0), color: old.color.clone(), columns: old.columns.clone(),
        section: false, project: old.project.map(|_| Health::Unsaid), due, templates: false,
    };
    let mut made = Made { folder, folders, notes, canvases };
    made.at(to.space);
    made
}

impl Made {
    /// Everything in it is in one space.
    fn at(&mut self, space: crate::spaces::Id) {
        self.folder.space = space;
        for f in &mut self.folders { f.space = space }
        for n in &mut self.notes { n.head.space = space }
        for c in &mut self.canvases { c.0.space = space }
    }
}

/// Makes the new one, and gives its folder, how many notes are in it and its canvases.
pub(crate) fn copy(s: &mut App, w: &Starter, to: To) -> (u64, usize, Vec<u64>) {
    let mut new = make(s, w, &to);
    let made = s.add_folder_as(new.folder.id, &to.name, to.parent, to.space);
    new.at(s.folder(made).and_then(|f| f.space));
    let Made { folder, folders, notes, canvases } = new;
    s.change_folder(made, |f| (f.color, f.columns, f.project, f.due) = (folder.color, folder.columns, folder.project, folder.due));
    for f in &folders { s.saver.write(Write::Folder(f.clone())) }
    s.folders.extend(folders);
    let count = notes.len();
    s.notes.splice(0..0, notes.iter().map(|n| n.head.clone()));
    s.saver.write(Write::Notes(notes));
    let drawn = canvases.iter().map(|c| c.0.id).collect();
    for (c, on) in canvases { s.put_canvas(c, on) }
    s.saver.index();
    s.relist();
    (made, count, drawn)
}

/// "Spring wedding 2", and 3 when that is there.
pub(crate) fn again(s: &App, name: &str) -> String {
    let base = name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end();
    let base = if base.is_empty() { name } else { base };
    (2..).map(|n| format!("{base} {n}")).find(|n| s.folders.iter().all(|f| f.name != *n)).unwrap_or_default()
}

pub fn view(s: &App, w: &Starter, t: Theme, win: (f32, f32)) -> El {
    let old = w.old.name.clone();
    let today = s.wall().day();
    let to = day(s, w);
    let on: Vec<bool> = w.parts.iter().map(|p| is_on(w, p)).collect();
    let label = |words: &str| text(words.to_owned()).font(theme::UI_ON).color(t.ink);
    let name = ui::input(&w.name, "start-name", &again(s, &old), t).on_edit_opt(|s: &mut App| typed(s).map(|w| &mut w.name)).on_submit(start);
    let mut page = col().w_full().px(26.0).pt(26.0).pb(8.0).gap(8.0)
        .child(text(format!("New from {old}")).font(theme::UI_PAGE).color(t.ink).w_full().pr(34.0).wrap().max_lines(3))
        .child(text("Makes a copy with every box unticked and every card on the first status. People, sharing and comments are not copied.").font(theme::UI).color(t.soft).w_full().wrap())
        .child(label("Name").pt(10.0)).child(ui::boxed(t, None, w.name.focused, name));
    if let Some((last, what)) = &w.last {
        let field = ui::input(&w.day, "start-day", "14 Nov, in 3 months", t).on_edit_opt(|s: &mut App| typed(s).map(|w| &mut w.day)).on_submit(start);
        let was = when::day_words(i64::from(*last), i64::from(today));
        let said = match to {
            Err(()) => "Try 14 Nov, 14.11.2026 or in 3 months".to_owned(),
            Ok(None) => match what {
                Some(what) => format!("The last day of {old} was {was}, {what}. Without a last day, the copy has no dates."),
                None => format!("The due date of {old} was {was}. Without a due date, the copy has no dates."),
            },
            Ok(Some(to)) => {
                let by = to - last;
                let map = new_days(s, w, to);
                let first = map.values().min().map(|d| when::day_words(i64::from(*d), i64::from(today)));
                let late = map.iter().filter(|(a, b)| **a + by != **b).count();
                let end = format!("{}. ", when::day_words(i64::from(to), i64::from(today)));
                let begins = first.map(|f| format!("The first date is {f}. ")).unwrap_or_default();
                let less = if late > 0 { "There is less time than before, so the first dates are closer together." } else { "" };
                format!("{end}{begins}{less}").trim_end().to_owned()
            }
        };
        page = page.child(label(if what.is_some() { "Last day" } else { "Due date" }).pt(8.0)).child(ui::boxed(t, Some(&icons::CALENDAR), w.day.focused, field))
            .child(text(said).font(theme::UI_SMALL).color(if to.is_err() { t.red } else { t.soft }).w_full().wrap().role("status"));
    }
    let n = w.parts.iter().zip(&on).filter(|x| *x.1 && x.0.note.is_some()).count();
    if !w.parts.is_empty() {
        let lines = w.parts.iter().zip(&on).enumerate().map(|(i, (p, on))| {
            let on = *on;
            let b = el().size(17.0, 17.0).radius(6.0).center();
            let b = if on { b.fill(t.ink).child(icon(&icons::CHECK, 12.0).color(t.paper)) } else { b.border(1.5, t.soft) };
            row().key(format!("part{i}")).w_full().h(t.tall(32.0)).pl(8.0 + 18.0 * p.around.len() as f32).pr(8.0).gap(9.0).items_center().radius(7.0).hover_fill(t.wash)
                .role("checkbox").label(p.name.clone()).checked(on).cursor(rune::Cursor::Pointer).focusable(true).focus_ring(2.0, -2.0, t.ink)
                .on_press(move |s: &mut App| toggle(s, i))
                .child(b).child(icon(if p.note.is_some() { &icons::NOTES } else if p.drawn.is_some() { &icons::CANVAS } else { &icons::FOLDER }, 15.0).color(t.soft))
                .child(text(p.name.clone()).font(theme::UI).color(if on { t.ink } else { t.soft }).min_w(0.0).truncate())
        }).collect::<Vec<_>>();
        page = page.child(label("What to copy").pt(8.0))
            .child(col().key("start-parts").w_full().max_h(if t.phone { 100_000.0 } else { 236.0 }).scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge().ml(-8.0).children(lines));
    }
    let ready = to.is_ok();
    let go = ui::primary(t, "start-go", &if n == 0 { "Start".to_owned() } else { format!("Start with {}", crate::tags::many(n)) });
    let end = col().w_full().px(26.0).pt(10.0).pb(22.0).gap(10.0).children(w.trouble.clone().map(|e| text(e).font(theme::UI_SMALL).color(t.red).w_full().wrap()))
        .child(row().w_full().justify_end().child(if ready { go.on_press(start) } else { go.disabled(true).opacity(0.5) }));
    ui::window_with(t, win, 480.0, &format!("New from {old}"), page, Some(end))
}

fn toggle(s: &mut App, i: usize) {
    let Some(w) = typed(s) else { return };
    let on = !is_on(w, &w.parts[i]);
    // What it is in comes along with it.
    let around = w.parts[i].around.clone();
    for p in &mut w.parts {
        if on && around.contains(&p.id) { p.on = true }
    }
    w.parts[i].on = on;
}
