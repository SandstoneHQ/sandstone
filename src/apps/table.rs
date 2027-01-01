//! Notes as rows, in the order of any column. Table and plugins come through here. A plugin says which notes and by what they
//! are sorted, and never has them itself, so a table with thousands is as quick as any other page.

use std::collections::{HashMap, HashSet};

use rune::{Color, El, Tx, col, el, icon, row, text};

use super::{Id, On, lanes};
use crate::agents::Level;
use crate::app::App;
use crate::library::title;
use crate::pieces::draw::{self, Ears, LISTED};
use crate::pieces::{By, Is, Piece, Which};
use crate::plug::view::Ear;
use crate::plug::{self, At as Place};
use crate::popup::{self, At, Menu};
use crate::stage::{Stage, ring};
use crate::store::Head;
use crate::theme::{self, Theme};
use crate::{details, icons, ui, when, words};

/// The rows of one drawing in their order, worked out when something changes and not as they are drawn.
pub struct Sorted {
    which: Which,
    by: Option<By>,
    down: bool,
    tag: String,
    pub rows: Vec<u64>,
    /// One of them is somebody's, so there is a column for that.
    people: bool,
    version: u64,
}

pub const ROW: f32 = 37.0;

/// These notes in the order of a column.
fn order(s: &App, mut all: Vec<&Head>, by: By, down: bool) -> Vec<u64> {
    // What has nothing in the column is last, whichever way it goes.
    let turn = |o: std::cmp::Ordering| if down { o.reverse() } else { o };
    match by {
        By::Title => {
            let mut keyed: Vec<(String, &Head)> = all.into_iter().map(|h| (words::fold(title(h)), h)).collect();
            keyed.sort_by(|a, b| turn(a.0.cmp(&b.0)));
            all = keyed.into_iter().map(|x| x.1).collect();
        }
        By::Status => {
            let mut keyed: Vec<(Option<usize>, &Head)> = all.into_iter().map(|h| {
                (s.column(h).map(|c| c.stage as usize * 100 + s.columns(h.folder).iter().position(|x| x.id == c.id).unwrap_or(0)), h)
            }).collect();
            keyed.sort_by(|a, b| a.0.is_none().cmp(&b.0.is_none()).then(turn(a.0.cmp(&b.0))));
            all = keyed.into_iter().map(|x| x.1).collect();
        }
        By::Date => all.sort_by(|a, b| {
            let key = |h: &Head| h.date.map(|d| (d.day, d.minute));
            a.date.is_none().cmp(&b.date.is_none()).then(turn(key(a).cmp(&key(b))))
        }),
        // The newest first is what one looks for.
        By::Edited => all.sort_by(|a, b| turn(b.edited.cmp(&a.edited))),
    }
    all.into_iter().map(|h| h.id).collect()
}

/// The notes that a plugin says to show, as far as it may read them. An app of ours goes with the space that is open.
fn of(s: &App, id: &str, which: &Which, by: Option<By>, down: bool, tag: &str) -> Vec<u64> {
    let (who, own) = (plug::who(id), plug::app_of(id).is_some());
    let sees = |h: &Head| h.trashed.is_none() && (own || s.note_level(&who, h) >= Level::Read) && (tag.is_empty() || h.tags.iter().any(|t| t == tag));
    match which {
        Which::Folder(Some(f)) if s.folder(*f).is_none() => Vec::new(),
        Which::Folder(f) => {
            let inside = f.map(|f| s.inside(f));
            let all = s.notes.iter().filter(|h| match &inside { Some(all) => h.folder.is_some_and(|f| all.contains(&f)), None => !own || s.shown().has(h.space) } && sees(h)).collect();
            order(s, all, by.unwrap_or(By::Date), down)
        }
        Which::These(all) => {
            let there: HashSet<u64> = s.notes.iter().filter(|h| sees(h)).map(|h| h.id).collect();
            all.iter().copied().filter(|n| there.contains(n)).collect()
        }
    }
}

/// The tags of those notes with how many have each, the most used first.
pub fn tags(s: &App, id: &str, folder: Option<u64>) -> Vec<(String, usize)> {
    let mut n: HashMap<&str, usize> = HashMap::new();
    let rows: HashSet<u64> = of(s, id, &Which::Folder(folder), None, false, "").into_iter().collect();
    for t in s.notes.iter().filter(|h| rows.contains(&h.id)).flat_map(|h| &h.tags) { *n.entry(t).or_default() += 1 }
    let mut all: Vec<(String, usize)> = n.into_iter().map(|(t, n)| (t.to_owned(), n)).collect();
    all.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    all
}

fn some_ones(s: &App, rows: &[u64]) -> bool {
    let given: HashSet<u64> = s.notes.iter().filter(|h| !crate::given::on(s, h).is_empty()).map(|h| h.id).collect();
    !given.is_empty() && rows.iter().any(|id| given.contains(id))
}

/// A plugin drew something here. When it is rows of other notes, or in another order, these are worked out.
pub fn drawn(s: &mut App, id: &str, at: Place) {
    let Some(p) = s.plugs.get(id) else { return };
    let Some(Is::Notes { which, by, down, tag }) = p.notes(at).map(|x| x.is.clone()) else {
        if let Some(p) = s.plugs.of(id) { p.rows.remove(&at); }
        return;
    };
    let was = p.rows.get(&at);
    if was.is_some_and(|r| (&r.which, r.by, r.down, &r.tag) == (&which, by, down, &tag)) { return }
    let version = was.map_or(0, |r| r.version + 1);
    let rows = of(s, id, &which, by, down, &tag);
    let people = some_ones(s, &rows);
    if let Some(p) = s.plugs.of(id) { p.rows.insert(at, Sorted { which, by, down, tag, rows, people, version }); }
}

/// Notes changed: every one is at its place again at once, before the plugin has heard of it.
pub fn again(s: &mut App) {
    let all: Vec<(String, Place)> = s.plugs.all.iter().flat_map(|p| p.rows.keys().map(|at| (p.about.id.clone(), *at))).collect();
    for (id, at) in all {
        let Some(r) = s.plugs.get(&id).and_then(|p| p.rows.get(&at)) else { continue };
        let rows = of(s, &id, &r.which, r.by, r.down, &r.tag);
        let people = some_ones(s, &rows);
        let Some(r) = s.plugs.of(&id).and_then(|p| p.rows.get_mut(&at)) else { continue };
        r.people = people;
        if r.rows != rows { (r.rows, r.version) = (rows, r.version + 1) }
    }
}

/// Somebody wants another order. One looks at what is first in it, so a page that is a table goes to its top.
fn sort(s: &mut App, ear: &Ear, what: &str, by: By, tx: &mut Tx) {
    if ear.at.is_none() && !ear.menu && s.plugs.get(&ear.id).is_some_and(|p| p.drawn(None).is_some_and(|d| matches!(d.piece.is, Is::Notes { .. }))) { tx.scroll_to_y(super::SCROLL, 0.0) }
    ear.pressed(s, &format!("{what} {}", by.id()), tx);
}

/// Sorts by the column that has the keyboard.
pub fn sort_here(s: &mut App, tx: &mut Tx) -> bool {
    let at = tx.focused_path().and_then(|p| p.rsplit('/').find_map(|p| match p.strip_prefix("by-") {
        Some(by) => By::read(by),
        None => {
            let (kind, id) = p.split_at_checked(2)?;
            u64::from_str_radix(id, 16).ok()?;
            match kind { "tt" => Some(By::Title), "ts" => Some(By::Status), "td" => Some(By::Date), _ => None }
        }
    }));
    let Some(p) = s.plug_page().and_then(|n| s.plugs.by(n)) else { return false };
    let (Some(at), Some(what)) = (at, p.notes(None).map(|x| x.press.clone()).filter(|w| !w.is_empty())) else { return false };
    let ear = Ear::new(p.about.id.clone(), None, false);
    sort(s, &ear, &what, at, tx);
    true
}

/// How wide the columns are: the note's name with its tags, status, whose it is, date, folder and when it was edited.
#[derive(Clone, Copy)]
struct Wide {
    name: f32,
    status: f32,
    people: f32,
    date: f32,
    folder: f32,
    edited: f32,
}

/// `many` when they are of more than one folder, `people` when some are for somebody.
fn wide(many: bool, people: bool, w: f32) -> Wide {
    let some = |yes: bool, w: f32| if yes { w } else { 0.0 };
    let c = match w {
        // The ring alone says enough here.
        ..520.0 => Wide { name: 0.0, status: 44.0, people: 0.0, date: 112.0, folder: 0.0, edited: 0.0 },
        ..620.0 => Wide { name: 0.0, status: 130.0, people: 0.0, date: 160.0, folder: 0.0, edited: 0.0 },
        ..780.0 => Wide { name: 0.0, status: 130.0, people: 0.0, date: 160.0, folder: some(many, 130.0), edited: 0.0 },
        ..980.0 => Wide { name: 0.0, status: 140.0, people: some(people, 110.0), date: 160.0, folder: some(many, 140.0), edited: some(!(many && people), 100.0) },
        _ => Wide { name: 0.0, status: 150.0, people: some(people, 120.0), date: 170.0, folder: some(many, 150.0), edited: 110.0 },
    };
    Wide { name: w - c.status - c.people - c.date - c.folder - c.edited, ..c }
}

/// One table on the screen: how it is sorted, and who hears a press on the head of a column.
#[derive(Clone)]
struct Sheet<'a> {
    by: Option<By>,
    down: bool,
    on: On,
    ear: Option<(&'a Ear, &'a str)>,
}

/// The rows of this drawing, and what is around them. Only the first of a drawing has any.
fn sheet<'a>(s: &'a App, p: &'a Piece, ear: &'a Ear) -> Option<(&'a Sorted, Sheet<'a>, bool)> {
    let x = s.plugs.get(&ear.id)?;
    let r = x.rows.get(&ear.at).filter(|_| x.notes(ear.at).is_some_and(|n| std::ptr::eq(n, p)))?;
    let many = if let Which::Folder(Some(f)) = r.which { s.has_children(f) } else { true };
    let on = On { block: ear.at, live: !ear.deaf };
    Some((r, Sheet { by: r.by, down: r.down, on, ear: Some((ear, p.press.as_str())).filter(|x| !ear.deaf && !x.1.is_empty()) }, many))
}

/// Where a new note goes, if somebody can add one here. Whoever only reads, or a plugin that does, can't.
fn place(s: &App, r: &Sorted, on: On, ear: &Ear) -> Option<super::Place> {
    let who = plug::who(&ear.id);
    let at = match r.which { Which::Folder(Some(f)) => s.folder(f).map(|f| (f.space, Some(f.id))), Which::Folder(None) => Some((s.home(), None)), Which::These(_) => None };
    at.filter(|x| on.live && s.may_add(x.0, x.1) && s.level(&who, x.0, x.1) >= Level::Change)
}

/// A new note there, with the tag that the rows are chosen by, or it would not be among them.
fn add(s: &mut App, at: super::Place, tag: &str, tx: &mut Tx) {
    let tag = tag.to_owned();
    s.note_at(at, move |h| if !tag.is_empty() { h.tags = vec![tag] }, tx);
}

/// What stands there when there is no note, with a way to have one.
fn none(s: &App, t: Theme, r: &Sorted, on: On, ear: &Ear) -> El {
    let tag = r.tag.clone();
    let words = if !tag.is_empty() { format!("No notes with #{tag}") } else if matches!(r.which, Which::Folder(Some(_))) { "No notes in this folder".into() } else { "No notes".into() };
    let place = place(s, r, on, ear);
    // Without a button there is nothing to do about it here.
    let more = place.is_some().then(|| text("Every note gets a row with its tags, status and date.").font(theme::UI).color(t.soft).w_full().wrap().align(rune::Align::Center));
    let words = col().w_full().px(16.0).gap(4.0).items_center().child(text(words).font(theme::UI_ON).color(t.ink)).children(more);
    col().w_full().items_center().gap(14.0).child(words)
        .children(place.map(|at| ui::outline(t, on.key("table-new"), "New note").on_press(move |s: &mut App, tx: &mut Tx| add(s, at, &tag, tx))))
}

/// Under the last row: a line that makes another note, and how many there are.
fn foot(s: &App, t: Theme, r: &Sorted, on: On, ear: &Ear) -> El {
    let n = r.rows.len();
    let tag = r.tag.clone();
    let new = place(s, r, on, ear).map(|at| row().key(on.key("table-add")).h(t.tall(30.0)).px(if t.phone { 11.0 } else { 7.0 }).gap(8.0).items_center().radius(6.0).hover_fill(t.wash)
        .role("button").label("New note").focusable(true).focus_ring(2.0, 0.0, t.ink).child(icon(&icons::PLUS, 16.0).color(t.soft)).child(text("New note").font(theme::UI).color(t.soft))
        .on_press(move |s: &mut App, tx: &mut Tx| add(s, at, &tag, tx)));
    row().w_full().h(t.tall(ROW) + 4.0).px(4.0).items_center().children(new).child(el().grow(1.0)).child(ui::small(t, if n == 1 { "1 note".to_owned() } else { format!("{n} notes") }).pr(if t.phone { 11.0 } else { 7.0 }))
}

/// All of the rows, of which only those are made that show.
fn body(s: &App, t: Theme, r: &Sorted, c: Wide, ear: &Ear) -> El {
    let said = said(s);
    let (a, b) = (ear.id.clone(), ear.id.clone());
    let at = |s: &App, id: &str, i: usize| s.plugs.get(id).and_then(|p| p.rows.get(&None)).and_then(|r| r.rows.get(i).copied());
    let who = plug::who(&ear.id);
    let own = plug::app_of(&ear.id).is_some();
    // It is drawn again as the columns change.
    let rows = col().key("table-rows").w_full().scroll_anchor_off_top().growth(rune::GrowthSpec { spring: rune::Spring::NONE, ..rune::GrowthSpec::default() })
        .virtual_rows(r.rows.len(), t.tall(ROW), move |s: &App, i| at(s, &a, i).map(|id| format!("n{id:x}")).unwrap_or_default().into(), move |s: &App, i| {
            let h = at(s, &b, i).and_then(|id| s.note(id)).filter(|h| own || s.note_level(&who, h) >= Level::Read);
            h.map_or_else(el, |h| line(s, t, h, &c, On::PAGE, said.get(&h.id).copied().unwrap_or(0)))
        })
        .virtual_rows_version(r.version);
    col().w_full().child(rows).child(foot(s, t, r, On::PAGE, ear))
}

/// How many comments each note has that nobody has closed.
fn said(s: &App) -> HashMap<u64, usize> {
    let mut out = HashMap::new();
    crate::remarks::each(s, |note| *out.entry(note).or_default() += 1);
    out
}

/// A page that is a table. The names of the columns stay at its top.
pub fn page(s: &App, t: Theme, p: &Piece, room: (f32, f32), ear: &Ear) -> El {
    let Some((r, x, many)) = sheet(s, p, ear) else { return el() };
    // A phone has no room for it beside the name of the page.
    let bar: Vec<El> = p.kids.iter().filter(|k| t.phone && k.is == Is::Bar).flat_map(|k| &k.kids).map(|k| draw::view(s, t, k, 260.0, ear)).collect();
    let bar = (!bar.is_empty()).then(|| row().w_full().h(44.0).px(20.0).items_center().children(bar));
    let whole = || col().w_full().grow(1.0).min_h(0.0);
    if r.rows.is_empty() { return whole().children(bar).child(super::scroll(none(s, t, r, x.on, ear).pt(120.0))) }
    let c = wide(many, r.people, room.0 - 24.0);
    let rows = body(s, t, r, c, ear).px(12.0).pb(if t.phone { crate::phone::end(s) } else { 28.0 });
    whole().children(bar).child(head(t, &c, &x).px(12.0)).child(super::scroll(rows))
}

/// One among other things on a page, or in a note, `w` wide.
pub fn inside(s: &App, t: Theme, p: &Piece, w: f32, ear: &Ear) -> El {
    let Some((r, x, many)) = sheet(s, p, ear) else { return el() };
    if r.rows.is_empty() { return none(s, t, r, x.on, ear).py(24.0) }
    let c = wide(many, r.people, w);
    let top = head(t, &c, &x);
    if ear.at.is_none() && !ear.menu { return col().w_full().child(top).child(body(s, t, r, c, ear)) }
    let said = said(s);
    // A note is as tall as what is in it, so there it is only the first of them.
    let who = plug::who(&ear.id);
    let own = plug::app_of(&ear.id).is_some();
    let more = r.rows.len().saturating_sub(LISTED);
    col().w_full().child(top).children(r.rows.iter().take(LISTED).filter_map(|n| s.note(*n)).filter(|h| own || s.note_level(&who, h) >= Level::Read).map(|h| line(s, t, h, &c, x.on, said.get(&h.id).copied().unwrap_or(0))))
        .children((more > 0).then(|| ui::small(t, format!("And {more} more")).pt(8.0)))
}

fn head(t: Theme, c: &Wide, x: &Sheet) -> El {
    let live = x.ear.is_some();
    let one = |is: By| {
        let (_, id, name) = By::ALL[is as usize];
        let on = x.by == Some(is);
        let up = x.down;
        let r = row().key(x.on.key(format_args!("by-{id}"))).h(if t.phone && live { 36.0 } else { 28.0 }).px(if t.phone { 11.0 } else { 7.0 }).gap(5.0).items_center().radius(6.0)
            .child(text(name).font(if on { theme::UI_LABEL } else { theme::UI_SMALL }).color(if on { t.ink } else { t.soft }))
            .children(on.then(|| icon(&icons::DOWN, 14.0).color(t.soft).rotate(if up { std::f32::consts::PI } else { 0.0 })));
        let Some((ear, what)) = x.ear else { return r };
        let (ear, what) = (ear.clone(), what.to_owned());
        let said = if !on { "" } else if up { ", descending" } else { ", ascending" };
        r.hover_fill(t.wash).role("button").label(format!("Sort by {name}{said}")).focusable(true).focus_ring(2.0, 0.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| sort(s, &ear, &what, is, tx))
    };
    let folder = (c.folder > 0.0).then(|| row().w(c.folder).px(11.0).child(ui::small(t, "Folder")));
    row().w_full().h(ROW).child(row().w_full().h_full().items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.hair)
        .child(row().grow(1.0).min_w(0.0).px(4.0).child(one(By::Title)))
        .child(row().w(c.status).px(4.0).children((c.status > 50.0).then(|| one(By::Status))))
        .children((c.people > 0.0).then(|| row().w(c.people).px(11.0).child(ui::small(t, "Assigned to"))))
        .child(row().w(c.date).px(4.0).child(one(By::Date)))
        .children(folder)
        .children((c.edited > 0.0).then(|| row().w(c.edited).px(4.0).child(one(By::Edited)))))
}

fn line(s: &App, t: Theme, h: &Head, c: &Wide, on: On, said: usize) -> El {
    let (id, live) = (h.id, on.live);
    let name = title(h).to_owned();
    let cell = |key: String, label: String| {
        let r = row().key(key).h(t.tall(28.0)).px(if t.phone { 11.0 } else { 7.0 }).gap(8.0).items_center().radius(6.0).min_w(0.0).shrink();
        if live { r.hover_fill(t.chosen).role("button").label(label).focusable(true).focus_ring(2.0, 0.0, t.ink) } else { r }
    };
    // What isn't there yet is offered when somebody points at the row.
    let offer = |words: &'static str| text(words).font(theme::UI).color(t.soft).group_opacity(0.0, 1.0);
    let (status, full) = (s.column(h), c.status > 50.0);
    let (ks, kd) = (on.key(format_args!("ts{id:x}")), on.key(format_args!("td{id:x}")));
    let (at, at2) = (ks.clone(), kd.clone());
    let stat = cell(ks, format!("Status of {name}, {}", status.map_or("none", |c| c.name.as_str())));
    let stat = match status {
        Some(c) => stat.child(ring(c.stage, 14.0, t)).children(full.then(|| text(c.name.clone()).font(theme::UI).color(t.ink).min_w(0.0).truncate())),
        None => stat.child(if full { offer("Set status") } else { icon(&icons::PLUS, 14.0).color(t.soft).group_opacity(0.0, 1.0) }),
    }.on_press(move |s: &mut App, tx: &mut Tx| popup::open(s, Menu::Status { id, at: At::Key(at.clone()) }, tx));
    let late = details::late(s, h);
    let day = h.date.map(|d| if late { details::late_words(s, d) } else { when::date_words(if full { d } else { when::Date { minute: None, ..d } }, when::today(s.offset)) });
    // With a year there is no room for the day of the week on a phone.
    let year = |d: &str| d.rsplit(' ').next().is_some_and(|y| y.len() == 4 && y.bytes().all(|b| b.is_ascii_digit()));
    let day = day.map(|d| if t.phone && !late && year(&d) { d.split_once(' ').map_or(d.clone(), |x| x.1.to_owned()) } else { d });
    let date = cell(kd, format!("Date of {name}, {}", day.as_deref().unwrap_or("none")));
    let date = match day {
        Some(d) if late => date.children(full.then(|| icon(&icons::TIME, 13.0).color(t.red))).child(text(d).font(theme::UI_LABEL).color(t.red).min_w(0.0).truncate()),
        Some(d) => date.child(text(d).font(theme::UI).color(t.ink).min_w(0.0).truncate()),
        None => date.child(offer("Set date")),
    }.on_press(move |s: &mut App, tx: &mut Tx| details::date(s, id, At::Key(at2.clone()), tx));
    let folder = (c.folder > 0.0).then(|| row().w(c.folder).px(11.0).child(text(s.folder_name(h.folder).to_owned()).font(theme::UI).color(t.soft).min_w(0.0).truncate()));
    let given = if c.people > 0.0 { crate::given::on(s, h) } else { Vec::new() };
    let people = (c.people > 0.0).then(|| row().w(c.people).px(11.0).items_center().children((!given.is_empty()).then(|| {
        crate::given::faces(s, t, t.paper, &given, 20.0, 3).help(given.iter().map(|p| s.called(*p)).collect::<Vec<_>>().join(", "))
    })));
    // After the name: what is left to do in it, for which a long name gives way where the column is wide, and then its tags if there is room.
    let (done, tasks) = s.apps.tasks.boxes.get(&id).copied().unwrap_or_default();
    let mut room = c.name - 30.0 - name.chars().count() as f32 * 7.6;
    let marks: Vec<El> = lanes::counts(t, lanes::Marks { done, tasks, said }).into_iter().flatten().filter(|_| { room -= 48.0; room > 0.0 || c.name > 300.0 }).collect();
    let tags = (room > 70.0).then(|| lanes::tags(t, h, room)).flatten();
    let menu = matches!(&s.menu, Some(Menu::Status { id: x, .. } | Menu::Date { id: x, .. }) if *x == id);
    let r = row().w_full().h(t.tall(ROW)).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.hair).fill(if menu { t.wash } else { Color::TRANSPARENT })
        .child(row().grow(1.0).min_w(0.0).px(4.0).gap(6.0).items_center().child(cell(on.key(format_args!("tt{id:x}")), name.clone()).on_press(move |s: &mut App, tx: &mut Tx| s.look_into(id, tx))
            .child(text(name).font(theme::UI_ON).color(if status.is_some_and(|c| c.stage == Stage::Done) { t.soft } else { t.ink }).min_w(0.0).truncate()))
            .children(tags).child(el().grow(1.0)).children((!marks.is_empty()).then(|| row().gap(10.0).items_center().shrink_by(0.0).pr(8.0).children(marks))))
        .child(row().w(c.status).px(4.0).child(stat)).children(people).child(row().w(c.date).px(4.0).child(date)).children(folder)
        .children((c.edited > 0.0).then(|| row().w(c.edited).px(11.0).child(text(when::short(h.edited, when::now(), s.offset)).font(theme::UI).color(t.soft))));
    if live {
        // All of the row lights up, so all of it opens the note, but for its status and its date.
        r.role("presentation").cursor(rune::Cursor::Pointer).on_press(move |s: &mut App, tx: &mut Tx| s.look_into(id, tx)).hover_group().hover_fill(t.wash).on_secondary_press(move |s: &mut App, p, tx| popup::open(s, Menu::Note { id, at: At::Point([p.x, p.y]) }, tx))
    } else { r }
}

/// The first `n` by date, found without putting all of them in order: the page of apps asks for them as it is drawn.
fn first(s: &App, n: usize) -> Vec<&Head> {
    let mut all: Vec<(bool, Option<(i64, Option<u16>)>, usize, &Head)> = s.notes_in(s.app_folder(Id::Table)).enumerate().map(|(i, h)| (h.date.is_none(), h.date.map(|d| (d.day, d.minute)), i, h)).collect();
    let key = |x: &(bool, Option<(i64, Option<u16>)>, usize, &Head)| (x.0, x.1, x.2);
    if all.len() > n && n > 0 {
        all.select_nth_unstable_by_key(n - 1, key);
        all.truncate(n);
    }
    all.sort_by_key(key);
    all.into_iter().take(n).map(|x| x.3).collect()
}

/// The first rows, for a picture of the page.
pub fn some(s: &App, t: Theme, n: usize) -> El {
    let c = Wide { name: 340.0, people: 0.0, status: 150.0, date: 170.0, folder: 0.0, edited: 100.0 };
    let x = Sheet { by: Some(By::Date), down: false, on: On::STILL, ear: None };
    col().w(760.0).child(head(t, &c, &x)).children(first(s, n).into_iter().map(|h| line(s, t, h, &c, On::STILL, 0)))
}
