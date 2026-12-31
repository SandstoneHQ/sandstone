//! Somebody with an account: how to reach them, what is late, what they have to do, their events and their projects.
//! It opens over the page, so whoever looks somebody up doesn't lose their place.

use std::collections::HashSet;

use rune::{El, Tx, col, row, text};

use crate::app::App;
use crate::apps::{self, tasks};
use crate::over::{self, Over};
use crate::project::{self, Thing};
use crate::stage::Stage;
use crate::store::Head;
use crate::sync::wire::{Person, Role};
use crate::theme::{self, Theme};
use crate::{given, people, times, ui, who};

/// So many of each before it only says how many more there are.
const MOST: usize = 6;

pub fn open(s: &mut App, who: i64, tx: &mut Tx) {
    s.keep_tasks();
    over::open(s, Over::Mate(who), None, tx);
}

/// What there is of somebody, of all that this person can open.
#[derive(Debug, Default)]
pub struct Facts {
    pub late: Vec<Thing>,
    /// With the day of each, when it has one.
    pub todo: Vec<(Option<i32>, Thing)>,
    pub events: Vec<(i32, Thing)>,
    pub projects: Vec<u64>,
}

pub fn facts(s: &App, who: i64) -> Facts {
    let today = s.wall().day();
    let aside = s.left_out(None);
    let mut in_folders: HashSet<u64> = HashSet::new();
    let (mut late, mut todo): (Vec<(i32, u16, Thing)>, Vec<(i32, u16, Thing)>) = Default::default();
    let mut events: Vec<(i32, u16, Thing)> = Vec::new();
    for x in tasks::open_in(s, |_| true).into_iter().filter(|x| !x.done && x.who.iter().any(|p| *p == who)) {
        in_folders.extend(s.apps.tasks.all.get(x.at).and_then(|k| s.note(k.note)?.folder));
        let one = (x.day.unwrap_or(i32::MAX), x.minute.unwrap_or(1440), Thing::Task(x.at));
        if x.late { late.push(one) } else { todo.push(one) }
    }
    let theirs = |h: &&Head| h.trashed.is_none() && !aside.has(h) && given::on(s, h).contains(&who);
    for h in s.notes.iter().filter(theirs) {
        let day = h.date.map(|d| times::first(h, i64::from(today), i64::MAX / 4).map_or(d.day, |x| x.0)).and_then(|d| i32::try_from(d).ok());
        let minute = h.date.and_then(|d| d.minute).unwrap_or(1440);
        let one = (day.unwrap_or(i32::MAX), minute, Thing::Note(h.id));
        match s.column(h) {
            Some(c) if c.stage == Stage::Done => continue,
            Some(_) if crate::details::late(s, h) => late.push(one),
            Some(_) => todo.push(one),
            // One that is over is nothing to be told about.
            None if day.is_some_and(|d| d >= today) => events.push(one),
            None => continue,
        }
        in_folders.extend(h.folder);
    }
    let sorted = |mut v: Vec<(i32, u16, Thing)>| { v.sort_by_key(|x| (x.0, x.1, match x.2 { Thing::Note(id) => (0, id), Thing::Task(i) => (1, i as u64) })); v };
    let mut projects: Vec<(String, u64)> = s.folders.iter().filter(|f| s.is_project(f.id)).filter(|f| { let inside = s.inside(f.id); in_folders.iter().any(|x| inside.contains(x)) })
        .map(|f| (f.name.to_lowercase(), f.id)).collect();
    projects.sort();
    Facts {
        late: sorted(late).into_iter().map(|x| x.2).collect(),
        todo: sorted(todo).into_iter().map(|x| ((x.0 != i32::MAX).then_some(x.0), x.2)).collect(),
        events: sorted(events).into_iter().map(|x| (x.0, x.2)).collect(),
        projects: projects.into_iter().map(|x| x.1).collect(),
    }
}

/// "Member of Studio, guest in Personal".
pub fn place(s: &App, who: i64) -> String {
    let all: Vec<String> = s.me().into_iter().flat_map(|m| &m.spaces).filter_map(|x| {
        let p = x.people.iter().find(|p| p.id == who)?;
        // Everybody owns their Personal.
        if x.personal && p.role == Role::Owner { return None }
        let name = s.called_space(x.id as u64);
        Some(match p.role { Role::Owner => format!("owner of {name}"), Role::Member => format!("member of {name}"), Role::Guest => format!("guest in {name}") })
    }).collect();
    let mut all = all.join(", ");
    if let Some(c) = all.get_mut(..1) { c.make_ascii_uppercase() }
    all
}

/// The page that somebody made about the same person, found by the email.
pub fn card_of<'a>(s: &'a App, p: &Person) -> Option<&'a Head> {
    let mail = p.email.trim().to_lowercase();
    if mail.is_empty() { return None }
    s.notes.iter().find(|h| h.trashed.is_none() && h.card.as_ref().is_some_and(|c| c.mail.trim().to_lowercase() == mail))
}

pub fn view(s: &App, t: Theme, who: i64, win: (f32, f32)) -> El {
    let pad = if t.phone { 20.0 } else { 26.0 };
    let me = s.is_me(who);
    let name = if me { s.me().map_or("You".into(), |m| m.name.clone()) } else { s.called(who) };
    let p = s.person(who);
    let card = p.and_then(|p| card_of(s, p));
    let what = card.and_then(|h| h.card.as_ref()).filter(|c| !c.does.is_empty()).map(|c| c.does.clone());
    let place = if p.is_some() || me { place(s, who) } else { "Not in any of your spaces any more".into() };
    let head = row().w_full().gap(16.0).items_center().pr(34.0).child(people::mark(s, who, 48.0))
        .child(col().grow(1.0).min_w(0.0).gap(2.0).child(text(name.clone()).font(theme::UI_PAGE).color(t.ink).w_full().wrap_anywhere().role("heading"))
            .children(what.map(|w| text(w).font(theme::UI_LINE).color(t.ink).w_full().truncate()))
            .child(text(place).font(theme::UI).color(t.soft).w_full().wrap_anywhere()));
    let mail = p.map(|p| p.email.clone()).filter(|m| !m.is_empty() && !me);
    let phone = card.and_then(|h| h.card.as_ref()).map(|c| c.phone.clone()).filter(|x| !x.is_empty() && !me);
    // A long address ends inside of the window.
    let most = (win.0 - 24.0 - 2.0 * pad).clamp(120.0, 300.0);
    let reach = (mail.is_some() || phone.is_some()).then(|| row().w_full().pt(16.0).gap(8.0).flex_wrap()
        .children(phone.map(|n| who::phone_button(t, "mate-call".into(), &n, true).max_w(most))).children(mail.map(|m| who::mail_button(t, "mate-write".into(), &m, true).max_w(most))));
    let x = facts(s, who);
    let part = |name: &str, red: bool| row().w_full().pt(18.0).pb(2.0).child(text(name.to_owned()).font(theme::UI_PART).color(if red { t.red } else { t.ink }).role("heading"));
    let more = |n: usize| (n > MOST).then(|| ui::small(t, format!("And {} more", n - MOST)).pt(8.0));
    let one = |n: Thing, day: Option<i32>| match n { Thing::Task(i) => tasks::line(s, t, i), Thing::Note(id) => project::event(s, t, id, day, Some(who)) };
    let mut page = col().w_full().px(pad).pt(if t.phone { 20.0 } else { 26.0 }).pb(pad).child(head).children(reach);
    if !x.late.is_empty() {
        page = page.child(part("Late", true)).children(x.late.iter().take(MOST).map(|n| one(*n, None))).children(more(x.late.len()));
    }
    if !x.todo.is_empty() {
        page = page.child(part("To do", false)).children(x.todo.iter().take(MOST).map(|(d, n)| one(*n, *d))).children(more(x.todo.len()));
    }
    if !x.events.is_empty() {
        page = page.child(part("Events", false)).children(x.events.iter().take(MOST).map(|(d, n)| one(*n, Some(*d)))).children(more(x.events.len()));
    }
    if !x.projects.is_empty() {
        page = page.child(part("Projects", false)).children(x.projects.iter().take(MOST).map(|id| project_row(s, t, *id))).children(more(x.projects.len()));
    }
    if x.late.is_empty() && x.todo.is_empty() && x.events.is_empty() && s.apps.tasks.read && (p.is_some() || me) {
        let says = if me { "Nothing is assigned to you.".to_owned() } else { format!("Nothing is assigned to {name}. Type @{name} in a task to give it to them.") };
        page = page.child(text(says).font(theme::UI_LINE).color(t.soft).w_full().wrap_anywhere().pt(20.0));
    }
    ui::window_around(t, win, 540.0, &name, page)
}

fn project_row(s: &App, t: Theme, id: u64) -> El {
    let name = s.folder_name(Some(id)).to_owned();
    row().key(format!("mate-project{id:x}")).w_full().min_h(t.tall(38.0)).gap(11.0).items_center().radius(4.0).hover_fill(t.wash).cursor(rune::Cursor::Pointer)
        .role("button").label(name.clone()).focusable(true).focus_ring(2.0, -1.0, t.ink)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            over::close(s, tx);
            s.look_in(crate::library::Scope::Folder(id));
            s.visit(apps::Page::Project(id), tx);
        })
        .child(rune::icon(&crate::icons::FLAG, 16.0).color(t.soft)).child(text(name).font(theme::UI_LINE).color(t.ink).min_w(0.0).truncate())
}
