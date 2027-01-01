//! The window that offers a plugin and says what it may do. The same one opens later, to change that.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rune::{Cursor, El, FileDialogOptions, Icon, Tx, col, el, icon, row, text};

use super::about::{About, Want};
use super::{From, add, change, forget, list, look, num, ours, remove, view};
use crate::agents::Spot;
use crate::app::App;
use crate::apps::Page;
use crate::over::{self, Over};
use crate::pieces::draw;
use crate::theme::{self, Theme};
use crate::{icons, ui};
use crate::ui::SoftEdge;

pub struct Win {
    pub about: About,
    /// None for one that is here already.
    file: Option<Arc<[u8]>>,
    from: From,
    makes: Option<PathBuf>,
    may: Vec<(Want, String, bool)>,
    spots: Vec<Spot>,
    /// The one that it takes the place of had this number.
    had: Option<String>,
    wrong: Option<String>,
}

impl Win {
    pub fn fresh(s: &App, about: About, file: Arc<[u8]>, from: From, makes: Option<PathBuf>) -> Win {
        let was = s.plugs.get(&about.id);
        // One that nobody checked can do nothing until somebody turns it on. What was allowed before stays.
        let may = about.wants.iter().map(|(w, why)| (w.clone(), why.clone(), was.map_or(from != From::Nobody, |p| p.may(w)))).collect();
        let (spots, had) = was.map_or((Vec::new(), None), |p| (p.spots.clone(), Some(p.about.number())));
        Win { about, file: Some(file), from, makes, may, spots, had, wrong: None }
    }

    /// What is on, in the order it is shown.
    pub fn on(&self) -> Vec<bool> {
        self.may.iter().map(|m| m.2).collect()
    }

    /// Of one that is here.
    pub fn of(s: &App, id: &str) -> Option<Win> {
        let p = s.plugs.get(id)?;
        Some(Win { about: p.about.clone(), file: None, from: p.from, makes: None, may: p.about.wants.iter().map(|(w, why)| (w.clone(), why.clone(), p.may(w))).collect(), spots: p.spots.clone(), had: None, wrong: None })
    }
}

fn at(s: &mut App) -> Option<&mut Win> {
    match &mut s.over { Some(Over::Plug(w)) => Some(w), _ => None }
}

/// "{name} may not ...".
pub fn does(w: &Want) -> String {
    match w {
        Want::Notes { change: false } => "read notes".into(),
        Want::Notes { change: true } => "read and change notes".into(),
        Want::Every => "read every note".into(),
        Want::People { change: false } => "see your people".into(),
        Want::People { change: true } => "see and change your people".into(),
        Want::Canvases { change: false } => "see canvases".into(),
        Want::Canvases { change: true } => "see and change canvases".into(),
        Want::Calendars => "see your calendars".into(),
        Want::Reminders => "remind you".into(),
        Want::Web(h) => format!("connect to {h}"),
    }
}

fn says(w: &Want) -> (&'static Icon, String, String) {
    match w {
        Want::Notes { change: false } => (&icons::NOTES, "Read notes".into(), "In the folders you choose. It can\u{2019}t change them.".into()),
        Want::Notes { change: true } => (&icons::NOTES, "Read and change notes".into(), "In the folders you choose. You can undo what it does.".into()),
        Want::Canvases { change: false } => (&icons::CANVAS, "See canvases".into(), "In the spaces you choose. It can\u{2019}t change them.".into()),
        Want::Canvases { change: true } => (&icons::CANVAS, "See and change canvases".into(), "In the spaces you choose. You can undo what it does.".into()),
        Want::People { change: false } => (&icons::PEOPLE, "See your people".into(), "Names, phones, emails and what they do, in the spaces you choose. It can\u{2019}t change them.".into()),
        Want::People { change: true } => (&icons::PEOPLE, "See and change your people".into(), "Names, phones, emails and what they do, in the spaces you choose. You can undo what it does.".into()),
        Want::Every => (&icons::EYE, "Read every note".into(), "Everything you wrote, in every space.".into()),
        Want::Calendars => (&icons::CALENDAR, "See your calendars".into(), "What is on in the calendars you connected. It can\u{2019}t change them, and doesn\u{2019}t get their links.".into()),
        Want::Reminders => (&icons::BELL, "Remind you".into(), "It can show you a reminder at a time.".into()),
        Want::Web(h) => (&icons::GLOBE, format!("Connect to {h}"), format!("It can send {h} anything it knows, and get things from there.")),
    }
}

/// Offers one that somebody chose. Nothing of it has run yet.
pub fn offer(s: &mut App, about: About, file: Arc<[u8]>, from: From, makes: Option<PathBuf>, tx: &mut Tx) {
    let w = Win::fresh(s, about, file, from, makes);
    over::open(s, Over::Plug(Box::new(w)), None, tx);
    tx.focus_when_shown("plug-add", true);
}

pub fn settings(s: &mut App, id: &str, tx: &mut Tx) {
    let Some(w) = Win::of(s, id) else { return };
    over::open(s, Over::Plug(Box::new(w)), None, tx);
}

/// One of ours, or one from the list, by its id.
pub fn get(s: &mut App, id: &str, tx: &mut Tx) {
    if s.over.is_some() { over::close(s, tx) }
    match ours(id) {
        Some((f, a)) => offer(s, a, f.into(), From::Us, None, tx),
        None => list::fetch(s, id, tx),
    }
}

pub fn choose(_: &mut App, tx: &mut Tx) {
    let o = FileDialogOptions { title: "Choose a plugin".into(), filters: vec![("Plugins".into(), vec!["wasm".into()])], ..FileDialogOptions::default() };
    tx.open_files(o, |s: &mut App, answer, tx| match answer {
        Ok(Some(p)) if !p.is_empty() => from_file(s, &p[0], false, tx),
        Ok(_) => {}
        Err(_) => s.say("The window for choosing files did not open", None, tx),
    });
}

/// `makes` keeps an eye on the file, for whoever is making it.
pub fn from_file(s: &mut App, file: &Path, makes: bool, tx: &mut Tx) {
    let small = std::fs::metadata(file).is_ok_and(|m| m.is_file() && m.len() <= super::cell::LARGEST as u64);
    let Some(body) = small.then(|| std::fs::read(file).ok()).flatten() else { return s.say("That file can\u{2019}t be read, or it is too large for a plugin", None, tx) };
    match look(s, &body) {
        Ok(a) => {
            let bad = s.plugs.list.why_bad(&a);
            if let Some(why) = bad { return s.say_for(format!("We took {} off the list. {why}", a.name), None, 12.0, tx) }
            // The file on the list, only brought here by hand, is as good as the one we would get.
            let from = if ours(&a.id).is_some() { From::Us } else if s.plugs.list.is_file(&a.id, &body) { From::Checked } else { From::Nobody };
            offer(s, a, body.into(), from, makes.then(|| file.to_owned()), tx)
        }
        Err(why) => s.say_for(why, None, 10.0, tx),
    }
}

fn toggle(s: &mut App, i: usize) {
    let Some(w) = at(s) else { return };
    let Some(m) = w.may.get_mut(i) else { return };
    m.2 = !m.2;
    w.wrong = None;
    keep(s);
}

fn spot(s: &mut App, x: Spot) {
    let Some(w) = at(s) else { return };
    match w.spots.iter().position(|y| *y == x) { Some(i) => drop(w.spots.remove(i)), None => w.spots.push(x) }
    w.wrong = None;
    keep(s);
}

/// For one that is here already, what somebody chooses counts at once.
fn keep(s: &mut App) {
    let Some(w) = at(s).filter(|w| w.file.is_none()) else { return };
    let (id, may, spots) = (w.about.id.clone(), allowed(w), w.spots.clone());
    change(s, &id, |p| (p.allowed, p.spots) = (may, spots));
}

fn allowed(w: &Win) -> Vec<Want> {
    w.may.iter().filter(|m| m.2).map(|m| m.0.clone()).collect()
}

fn done(s: &mut App, tx: &mut Tx) {
    let Some(w) = at(s) else { return };
    let needs = w.may.iter().any(|m| m.2 && matches!(m.0, Want::Notes { .. })) && w.spots.is_empty();
    if needs { w.wrong = Some("Choose the folders it may use, or turn that off".into()); return tx.scroll_into_view("plug-spots") }
    // A canvas isn't in a folder, and most people aren't either.
    let whole = w.may.iter().find_map(|m| match m.0 { Want::Canvases { .. } if m.2 => Some("canvases"), Want::People { .. } if m.2 => Some("people"), _ => None }).filter(|_| !w.spots.iter().any(|x| matches!(x, Spot::Space(_))));
    if let Some(of) = whole { w.wrong = Some(format!("Choose a whole space for its {of}, or turn that off")); return tx.scroll_into_view("plug-spots") }
    let Some(file) = w.file.take() else { return over::close(s, tx) };
    let (about, from, may, spots, makes, new) = (w.about.clone(), w.from, allowed(w), w.spots.clone(), w.makes.take(), w.had.is_none());
    let (n, page, name, block) = (num(&about.id), about.page, about.name.clone(), about.block.clone());
    over::close(s, tx);
    let open = s.apps.page == Page::Apps;
    add(s, about, file, from, may, spots, makes);
    if !new { return s.say(format!("{name} is up to date"), None, tx) }
    // Somebody who came from a note stays in it.
    if page && open { super::open(s, n, tx) }
    s.say(if page { format!("{name} added") } else if block.is_empty() { format!("{name} added. Find what it does with the search") } else { format!("{name} added. Type / in a note to use it") }, None, tx);
}

/// Every place there is, to choose where it may be.
fn places(s: &App, t: Theme, w: &Win) -> El {
    let one = |x: Spot, name: String, depth: usize, over: bool, i: Option<&'static Icon>| {
        let on = over || w.spots.contains(&x);
        row().key(format!("plug-at-{}", x.write())).w_full().min_h(t.tall(32.0)).pl(8.0 + depth as f32 * 18.0).pr(8.0).gap(9.0).items_center().radius(7.0).role("checkbox").checked(on).label(name.clone())
            .child(el().size(17.0, 17.0).radius(5.0).center().fill(if on { t.ink } else { rune::Color::TRANSPARENT }).border(1.5, if on { t.ink } else { t.soft }).children(on.then(|| icon(&icons::CHECK, 12.0).color(t.paper))))
            .children(i.map(|i| icon(i, 15.0).color(t.soft)))
            .child(text(name).font(theme::UI).color(t.ink).min_w(0.0).truncate())
            .opacity(if over { 0.5 } else { 1.0 }).disabled(over).cursor(Cursor::Pointer).hover_fill(t.wash).focusable(!over).focus_ring(2.0, -2.0, t.ink)
            .on_press(move |s: &mut App| if !over { spot(s, x) })
    };
    let rows = s.all_spaces().collect::<Vec<_>>().into_iter().flat_map(|space| {
        let whole = Spot::Space(space);
        let all = w.spots.contains(&whole);
        let mut covered: Vec<u64> = Vec::new();
        let folders: Vec<El> = s.tree_in(space, true).into_iter().filter_map(|(id, depth)| {
            let f = s.folder(id)?;
            // What is private is only for a plugin that was let into it by name.
            let over = all && !s.is_private(f.space) || s.path(id).iter().any(|up| *up != id && w.spots.contains(&Spot::Folder(*up)));
            if over { covered.push(id) }
            Some(one(Spot::Folder(id), f.name.clone(), depth + 1, over, Some(s.folder_icon(id))))
        }).collect();
        std::iter::once(one(whole, format!("Everything in {}", s.space_name(space)), 0, false, None)).chain(folders)
    }).collect::<Vec<_>>();
    col().key("plug-spots").w_full().max_h(210.0).mt(8.0).px(4.0).py(4.0).radius(10.0).border(1.0, if w.wrong.is_some() { t.red } else { t.line }).scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge()
        .role("group").label("Folders it may use").child(col().w_full().children(rows))
}

pub fn view(s: &App, w: &Win, t: Theme, win: (f32, f32)) -> El {
    let a = &w.about;
    let live = w.file.is_none();
    let head = row().w_full().gap(15.0).items_center().pr(30.0).child(view::tile(a, 52.0))
        .child(col().grow(1.0).min_w(0.0).gap(1.0).child(text(a.name.clone()).font(theme::UI_PAGE).color(t.ink).w_full().wrap()).children((!a.about.is_empty()).then(|| text(a.about.clone()).font(theme::UI).color(t.soft).w_full().wrap())).child(view::label(t, w.from, &a.by)));
    let warn = (w.from == From::Nobody).then(|| {
        row().w_full().mt(18.0).px(14.0).py(12.0).gap(11.0).items_start().radius(10.0).border(1.0, t.yellow).role("note")
            .child(icon(&icons::NOTICE, 18.0).color(t.yellow).mt(1.0))
            .child(col().grow(1.0).min_w(0.0).gap(2.0).child(text("We haven\u{2019}t looked at this one").font(theme::UI_ON).color(t.ink))
                .child(text("Only add it if you made it, or trust whoever gave it to you. It can only do what you turn on here.").font(theme::UI_SMALL).color(t.soft).w_full().wrap()))
    });
    let checked = (w.from == From::Checked).then(|| ui::small(t, "Somebody else made this, not us. We looked at it and found nothing bad in it, which is no guarantee.").w_full().wrap().pt(14.0));
    // One list of places, under the first that needs it.
    let placed = w.may.iter().position(|m| m.2 && matches!(m.0, Want::Notes { .. } | Want::People { .. } | Want::Canvases { .. }));
    let one = |i: usize, (want, why, on): &(Want, String, bool)| {
        let (pic, name, more) = says(want);
        let label = name.clone();
        col().w_full().py(12.0).border_sides([0.0, 0.0, 1.0, 0.0], t.hair)
            .child(row().key(format!("plug-want{i}")).w_full().gap(13.0).items_center().role("switch").label(label).checked(*on).cursor(Cursor::Pointer).focusable(true).focus_ring(2.0, 4.0, t.ink).radius(6.0)
                .on_press(move |s: &mut App| toggle(s, i))
                .child(icon(pic, 18.0).color(if *on { t.ink } else { t.soft }))
                .child(col().grow(1.0).min_w(0.0).child(text(name).font(theme::UI_ON).color(t.ink).w_full().wrap()).child(text(more).font(theme::UI_SMALL).color(t.soft).w_full().wrap())
                    .children((!why.is_empty()).then(|| text(if w.from == From::Us { why.clone() } else { format!("{} says: {why}", if a.by.is_empty() { "Its maker" } else { &a.by }) }).font(theme::UI_SMALL).color(t.soft).w_full().wrap())))
                .child(ui::knob(t, *on)))
            .children((placed == Some(i)).then(|| places(s, t, w)))
    };
    let nothing = a.wants.is_empty();
    let list = col().w_full().child(ui::label(t, "What it may do").pt(20.0).pb(2.0))
        .children(nothing.then(|| text("Only keep its own things. It can\u{2019}t see your notes and never connects to anything.").font(theme::UI).color(t.ink).w_full().wrap().py(8.0)))
        .children(w.may.iter().enumerate().map(|(i, m)| one(i, m)))
        .children((!nothing).then(|| ui::small(t, "And keep its own things. It can\u{2019}t do anything else, or open any file.").w_full().wrap().pt(10.0)));
    let site = (!a.site.is_empty()).then(|| {
        let to = a.site.clone();
        row().key("plug-site").gap(6.0).items_center().radius(6.0).role("link").label("Its page on the web").cursor(Cursor::Pointer).focusable(true).focus_ring(2.0, 2.0, t.ink).on_press(move |s: &mut App, tx: &mut Tx| draw::open(s, &to, tx))
            .child(text(crate::dash::board::host(&a.site).to_owned()).font(theme::UI_SMALL).color(t.accent))
    });
    let number = ui::small(t, match &w.had { Some(h) if *h != a.number() => format!("Version {}, after {h}", a.number()), _ => format!("Version {}", a.number()) });
    let facts = row().w_full().pt(14.0).gap(14.0).items_center().flex_wrap().child(number).children(site);
    let id = a.id.clone();
    let id2 = a.id.clone();
    let keeps = s.plugs.kept.get(&a.id).is_some_and(|k| !k.lock().unwrap().all.is_empty());
    let end = if live {
        row().w_full().gap(8.0).flex_wrap()
            .child(ui::outline(t, "plug-remove", "Remove").on_press(move |s: &mut App, tx: &mut Tx| { over::close(s, tx); remove(s, &id, tx) }))
            .children(keeps.then(|| ui::outline(t, "plug-forget", "Delete what it saved").on_press(move |s: &mut App, tx: &mut Tx| { over::close(s, tx); forget(s, &id2, tx) })))
            .child(el().grow(1.0)).child(ui::primary(t, "plug-done", "Done").on_press(done))
    } else {
        let name = if w.had.is_some() { "Update".to_owned() } else if w.from == From::Nobody { "Add anyway".into() } else { format!("Add {}", a.name) };
        row().w_full().gap(6.0).justify_end().child(ui::plain(t, "not-now", "Not now").h(36.0).on_press(over::close)).child(ui::primary(t, "plug-add", &name).h(36.0).on_press(done))
    };
    let page = col().w_full().px(26.0).pt(26.0).pb(8.0).child(head).children(warn).children(checked).child(list).child(facts);
    let end = col().w_full().px(26.0).pt(12.0).pb(24.0).gap(12.0)
        .children(w.wrong.clone().map(|e| text(e).key("plug-wrong").font(theme::UI_SMALL).color(t.red).w_full().wrap().role("alert"))).child(end);
    ui::window_with(t, win, 500.0, &format!("{} {}", if live { "About" } else { "Add" }, a.name), page, Some(end))
}
