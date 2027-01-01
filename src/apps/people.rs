//! People in the order of their names, with how to reach them. People and plugins come through here. A plugin says whose folder
//! and which field finds them, and never has them itself, so a thousand are as quick as ten.

use std::collections::HashSet;

use rune::{El, Tx, col, el, row, text};

use super::{Id, On, Place};
use crate::agents::Level;
use crate::app::App;
use crate::library::title;
use crate::pieces::draw::LISTED;
use crate::pieces::{Is, Piece, Which};
use crate::plug::view::Ear;
use crate::plug::{self, At as Where};
use crate::popup::{self, At, Menu};
use crate::store::Head;
use crate::sync::wire::Person;
use crate::theme::{self, Theme};
use crate::who::{self, face};
use crate::{ui, words};

/// Somebody in the list: a page with a card, or an account in a space that is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum One {
    Card(u64),
    Mate(i64),
}

/// Those of one drawing in their order, worked out when something changes and not as they are drawn.
pub struct Found {
    which: Which,
    /// The field that finds them, and what is written in it.
    field: String,
    written: String,
    /// Everybody, with or without that.
    all: Vec<One>,
    pub rows: Vec<One>,
    version: u64,
}

pub fn tall(t: Theme) -> f32 {
    if t.phone { 64.0 } else { 56.0 }
}

fn sort(all: &mut [&Head]) {
    all.sort_by_cached_key(|h| (h.title.trim().is_empty(), words::fold(title(h)), h.id));
}

/// Pages and accounts in one list by name.
fn both(s: &App, cards: Vec<&Head>, mates: Vec<&Person>) -> Vec<One> {
    let mut all: Vec<(bool, String, u64, One)> = cards.into_iter().map(|h| (h.title.trim().is_empty(), words::fold(title(h)), h.id, One::Card(h.id))).collect();
    all.extend(mates.into_iter().map(|p| (false, words::fold(&mate_name(s, p)), 0, One::Mate(p.id))));
    all.sort();
    all.into_iter().map(|x| x.3).collect()
}

fn mate_name(s: &App, p: &Person) -> String {
    if s.is_me(p.id) { s.me().map_or(p.name.clone(), |m| m.name.clone()) } else { p.name.clone() }
}

/// Everybody with an account in the spaces that are shown. Nobody for whoever is alone there.
pub fn mates(s: &App) -> Vec<&Person> {
    let mut seen = HashSet::new();
    let personal = s.me().and_then(|m| m.personal());
    let all: Vec<&Person> = s.me().into_iter().flat_map(|m| &m.spaces).filter(|x| s.shown().has(if Some(x.id) == personal { None } else { Some(x.id as u64) }))
        .flat_map(|x| &x.people).filter(|p| seen.insert(p.id)).collect();
    if all.len() < 2 { Vec::new() } else { all }
}

/// Everybody that a plugin may see, by name. An app of ours goes with the space that is open, and has those with an account too.
fn of(s: &App, id: &str, which: &Which) -> Vec<One> {
    let own = plug::app_of(id).is_some();
    let sees = |h: &&Head| h.card.is_some() && h.trashed.is_none() && s.plug_people(id, h.space) >= Level::Read && (!own || s.shown().has(h.space));
    let mut all: Vec<&Head> = match which {
        Which::Folder(Some(f)) if s.folder(*f).is_none() => Vec::new(),
        Which::Folder(f) => { let inside = f.map(|f| s.inside(f)); s.notes.iter().filter(|h| inside.as_ref().is_none_or(|x| h.folder.is_some_and(|f| x.contains(&f)))).filter(sees).collect() }
        Which::These(these) => { let these: HashSet<u64> = these.iter().copied().collect(); s.notes.iter().filter(|h| these.contains(&h.id)).filter(sees).collect() }
    };
    let mates = if own && matches!(which, Which::Folder(None)) { mates(s) } else { Vec::new() };
    // Somebody with an account and a page is there once.
    let twice: HashSet<u64> = mates.iter().filter_map(|p| crate::mate::card_of(s, p)).map(|h| h.id).collect();
    all.retain(|h| !twice.contains(&h.id));
    both(s, all, mates)
}

/// Those of them that these words find.
fn hits(s: &App, all: &[One], written: &str) -> Vec<One> {
    let terms = words::terms(written);
    if terms.is_empty() { return all.to_vec() }
    let all: HashSet<One> = all.iter().copied().collect();
    let some = s.notes.iter().filter(|h| all.contains(&One::Card(h.id)) && who::matches(h, &terms)).collect();
    let mates = mates(s).into_iter().filter(|p| all.contains(&One::Mate(p.id))).filter(|p| {
        let said = format!("{} {}", mate_name(s, p), p.email);
        terms.iter().all(|t| !words::find(&said, std::slice::from_ref(t)).is_empty()) || crate::mate::card_of(s, p).is_some_and(|h| who::matches(h, &terms))
    }).collect();
    both(s, some, mates)
}

/// The people that a plugin asks for by itself: of a folder and what is in it, that these words find.
pub fn ask(s: &App, id: &str, folder: Option<u64>, written: &str) -> Vec<One> {
    hits(s, &of(s, id, &Which::Folder(folder)), written)
}

fn written(s: &App, id: &str, at: Where, field: &str) -> String {
    s.plugs.get(id).and_then(|p| p.fields.get(&(at, field.to_owned()))).map(|e| e.text.to_string()).unwrap_or_default()
}

/// A plugin drew something here. When it is other people, they are worked out.
pub fn drawn(s: &mut App, id: &str, at: Where) {
    let Some(p) = s.plugs.get(id) else { return };
    let Some(Is::People { which, find }) = p.people(at).map(|x| x.is.clone()) else {
        if let Some(p) = s.plugs.of(id) { p.met.remove(&at); }
        return;
    };
    let was = p.met.get(&at);
    if was.is_some_and(|r| (&r.which, &r.field) == (&which, &find)) { return }
    let version = was.map_or(0, |r| r.version + 1);
    let written = written(s, id, at, &find);
    let all = of(s, id, &which);
    let rows = hits(s, &all, &written);
    if let Some(p) = s.plugs.of(id) { p.met.insert(at, Found { which, field: find, written, all, rows, version }); }
}

fn everywhere(s: &App) -> Vec<(String, Where)> {
    s.plugs.all.iter().flat_map(|p| p.met.keys().map(|at| (p.about.id.clone(), *at))).collect()
}

fn put(s: &mut App, id: &str, at: Where, written: String, all: Vec<One>, rows: Vec<One>) {
    let Some(r) = s.plugs.of(id).and_then(|p| p.met.get_mut(&at)) else { return };
    if r.rows != rows { (r.rows, r.version) = (rows, r.version + 1) }
    (r.written, r.all) = (written, all);
}

/// Somebody has another name or phone, came or went. Everybody is right at once, before the plugin has heard of it.
pub fn again(s: &mut App) {
    for (id, at) in everywhere(s) {
        let Some(r) = s.plugs.get(&id).and_then(|p| p.met.get(&at)) else { continue };
        let (all, words) = (of(s, &id, &r.which), r.written.clone());
        let rows = hits(s, &all, &words);
        put(s, &id, at, words, all, rows);
    }
}

/// Each letter in the field finds them, without the plugin.
pub fn poll(s: &mut App) {
    for (id, at) in everywhere(s) {
        let Some(r) = s.plugs.get(&id).and_then(|p| p.met.get(&at)) else { continue };
        let now = written(s, &id, at, &r.field);
        if now == r.written { continue }
        let (all, rows) = (r.all.clone(), hits(s, &r.all, &now));
        put(s, &id, at, now, all, rows);
    }
}

/// Where somebody new goes from an app or a plugin: into the folder it shows, or where people are at home.
pub fn place(s: &App, folder: Option<u64>) -> Place {
    folder.and_then(|f| s.folder(f)).map_or((s.home(), None), |f| (f.space, Some(f.id)))
}

/// Everybody that a piece has, `w` wide: how many there are, with what the plugin put beside that, and a row for each.
pub fn inside(s: &App, t: Theme, p: &Piece, w: f32, ear: &Ear, kid: impl Fn(&Piece) -> El) -> El {
    let Some(x) = s.plugs.get(&ear.id) else { return el() };
    let Some(r) = x.met.get(&ear.at).filter(|_| x.people(ear.at).is_some_and(|n| std::ptr::eq(n, p))) else { return el() };
    let said = match (words::terms(&r.written).is_empty(), r.rows.len()) {
        (true, 1) => "1 person".to_owned(),
        (true, n) => format!("{n} people"),
        (false, 0) => format!("Nobody matches \u{201c}{}\u{201d}", r.written.trim()),
        (false, n) => format!("{n} of {}", r.all.len()),
    };
    let last = p.kids.len().saturating_sub(1);
    // One without a line around it ends where the row does by its words.
    let kids = p.kids.iter().enumerate().map(|(i, k)| { let e = kid(k); if i == last && k.plain && matches!(k.is, Is::Button { .. }) { e.mr(-12.0) } else { e } });
    let under = row().w_full().h(40.0).gap(8.0).items_center().child(text(said).font(theme::UI).color(t.soft).grow(1.0).min_w(0.0).truncate()).children(kids);
    let (h, on) = (tall(t), On { block: ear.at, live: !ear.deaf });
    let id = ear.id.clone();
    let one = move |s: &App, n: One| match n {
        One::Card(n) => s.note(n).filter(|h| h.trashed.is_none() && s.plug_people(&id, h.space) >= Level::Read).and_then(|p| Some(person(s, t, p, p.card.as_deref()?, (h, w), on))),
        One::Mate(n) => s.person(n).map(|p| mate(s, t, p, (h, w), on)),
    };
    let out = col().w_full().child(under);
    if ear.at.is_some() || ear.menu {
        // A note is as tall as what is in it, so there it is only the first of them.
        let more = r.rows.len().saturating_sub(LISTED);
        return out.children(r.rows.iter().take(LISTED).filter_map(|n| one(s, *n))).children((more > 0).then(|| ui::small(t, format!("And {more} more")).pt(8.0)));
    }
    let (a, b) = (ear.id.clone(), ear.id.clone());
    let at = |s: &App, id: &str, i: usize| s.plugs.get(id).and_then(|p| p.met.get(&None)).and_then(|r| r.rows.get(i).copied());
    out.child(col().key("everybody").w_full().growth(rune::GrowthSpec { spring: rune::Spring::NONE, ..rune::GrowthSpec::default() })
        .scroll_anchor_off_top().virtual_rows(r.rows.len(), h, move |s: &App, i| at(s, &a, i).map(|x| match x { One::Card(id) => format!("who{id:x}"), One::Mate(id) => format!("whom{id}") }).unwrap_or_default().into(), move |s: &App, i| at(s, &b, i).and_then(|n| one(s, n)).unwrap_or_else(el))
        .virtual_rows_version(r.version))
}

fn person(s: &App, t: Theme, h: &Head, c: &who::Card, (tall, w): (f32, f32), on: On) -> El {
    let id = h.id;
    let name = title(h).to_owned();
    // In a folder it is there for a reason, such as a guest who may see it.
    let place = if h.folder.is_some() { s.folder_name(h.folder).to_owned() } else { String::new() };
    let under = [c.does.clone(), place].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
    let r = body(t, on.key(format_args!("person{id:x}")), face(h, 34.0), &name, under);
    let r = if on.live {
        r.cursor(rune::Cursor::Pointer).role("button").label(name).focusable(true).focus_ring(2.0, -2.0, t.ink).on_press(move |s: &mut App, tx: &mut Tx| s.look_into(id, tx))
            .on_secondary_press(move |s: &mut App, p, tx| popup::open(s, Menu::Note { id, at: At::Point([p.x, p.y]) }, tx))
    } else { r };
    whole(t, r, &format!("{id:x}"), (&c.phone, &c.mail), (tall, w), on, move |s, tx| s.look_into(id, tx))
}

/// Somebody with an account. A press shows who they are and what they have to do.
fn mate(s: &App, t: Theme, p: &Person, size: (f32, f32), on: On) -> El {
    let id = p.id;
    let me = s.is_me(id);
    let name = mate_name(s, p);
    let card = crate::mate::card_of(s, p).and_then(|h| h.card.as_deref());
    let place = crate::mate::place(s, id);
    let under = card.map(|c| c.does.clone()).filter(|d| !d.is_empty()).map_or(place.clone(), |d| format!("{d}, {}", place.to_lowercase()));
    let r = body(t, on.key(format_args!("mate{id}")), crate::people::mark(s, id, 34.0), &if me { format!("{name} (you)") } else { name.clone() }, under);
    let r = if on.live {
        r.cursor(rune::Cursor::Pointer).role("button").label(name).focusable(true).focus_ring(2.0, -2.0, t.ink).on_press(move |s: &mut App, tx: &mut Tx| crate::mate::open(s, id, tx))
    } else { r };
    // Nobody writes to themselves.
    let (phone, mail) = if me { ("", "") } else { (card.map_or("", |c| c.phone.as_str()), p.email.as_str()) };
    whole(t, r, &format!("-{id}"), (phone, mail), size, on, move |s, tx| crate::mate::open(s, id, tx))
}

/// The face, the name and what is under it.
fn body(t: Theme, key: String, face: El, name: &str, under: String) -> El {
    let words = col().grow(1.0).min_w(0.0).gap(1.0).child(text(name.to_owned()).font(if t.phone { t.ui_strong() } else { theme::UI_ON }).color(t.ink).min_w(0.0).truncate())
        .children((!under.is_empty()).then(|| text(under).font(theme::UI_SMALL).color(t.soft).min_w(0.0).truncate()));
    row().key(key).grow(1.0).min_w(0.0).h_full().gap(13.0).items_center().radius(8.0).child(face).child(words)
}

/// With how to reach them at the end of the row. All of the row lights up, so between those buttons it opens them as well.
fn whole(t: Theme, r: El, key: &str, (phone, mail): (&str, &str), (tall, w): (f32, f32), on: On, open: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    let full = w > 600.0;
    let phone = (!phone.is_empty()).then(|| if on.live { who::phone_button(t, on.key(format_args!("call{key}")), phone, full) } else { ui::small(t, phone.to_owned()) });
    let mail = (!mail.is_empty()).then(|| if on.live { who::mail_button(t, on.key(format_args!("write{key}")), mail, false) } else { el() });
    let ends = row().gap(4.0).items_center().children(phone.map(|e| if full { e.fill(t.paper) } else { e })).children(mail);
    let line = row().w_full().h(tall).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.hair).child(r).child(ends);
    let line = if on.live { line.cursor(rune::Cursor::Pointer).on_press(open) } else { line };
    if on.live && !t.phone { line.hover_fill(t.wash).radius(4.0) } else { line }
}

/// The first of them, for a picture of the page.
pub fn some(s: &App, t: Theme, n: usize, w: f32) -> El {
    let mut all: Vec<&Head> = s.notes_in(s.app_folder(Id::People)).filter(|h| h.card.is_some()).collect();
    if all.is_empty() {
        // Nobody yet: what a page of them looks like.
        return col().w(w).children([210.0, 160.0, 240.0, 180.0, 200.0].map(|w| {
            row().w_full().h(56.0).gap(13.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.hair).child(el().size(34.0, 34.0).radius(17.0).fill(t.line))
                .child(col().gap(8.0).child(el().w(w).h(9.0).radius(4.5).fill(t.line)).child(el().w(w * 0.6).h(7.0).radius(3.5).fill(t.hair)))
        }));
    }
    sort(&mut all);
    col().w(w).children(all.into_iter().take(n).filter_map(|h| Some(person(s, t, h, h.card.as_deref()?, (56.0, w), On::STILL))))
}
