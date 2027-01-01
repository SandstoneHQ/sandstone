//! One page for today: what is late, what is on and when, what there is to do, what others wrote since the last look, and
//! what is on tomorrow. It has what is for whoever looks, and what is for nobody.

use std::collections::HashSet;

use rune::{El, Tx, col, el, row, text};

use crate::app::App;
use crate::apps::calendar::{self, Item, outside};
use crate::apps::{self, Id, Page, tasks};
use crate::library::title;
use crate::popup::{self, At};
use crate::project::{self, Thing};
use crate::theme::{self, Theme};
use crate::{icons, news, ui, when};

/// How many of a part are shown before it only says how many more there are.
const MOST: usize = 8;
/// How many of those that are new, and of tomorrow.
const FEW: usize = 4;
/// Where the names of events begin, after their hours.
const HOURS: f32 = 116.0;

/// What there is on the page.
#[derive(Default)]
struct Facts<'a> {
    late: Vec<Thing>,
    on: Vec<Item<'a>>,
    to_do: Vec<Thing>,
    next: Vec<Item<'a>>,
    next_to_do: Vec<Thing>,
    /// Tasks that nobody gave a day.
    free: usize,
}

/// The day, when this page is open. A task that is added here is for today.
pub fn here(s: &App) -> Option<i32> {
    (s.apps.page == Page::Today).then(|| s.wall().day())
}

/// In the sidebar.
pub fn side(s: &App, t: Theme) -> El {
    crate::side::page(s, t, "side-today", &icons::SUN, "Today", Page::Today)
}

fn facts(s: &App) -> Facts<'_> {
    let (now, me) = (s.wall(), s.me().map_or(0, |m| m.id));
    let today = now.day();
    let mut out = Facts::default();
    let heads: HashSet<u64> = s.notes_in(None).map(|h| h.id).collect();
    let mut late: Vec<(i32, u16, Thing)> = Vec::new();
    let (mut now_do, mut then_do): (Vec<(u16, Thing)>, Vec<(u16, Thing)>) = Default::default();
    // Cards first: a due date is something to do, and nothing that happens then.
    let mut cards: HashSet<u64> = HashSet::new();
    for h in s.notes_in(None).filter(|h| h.times.is_none() && crate::details::date_name(s, h) == "Due date") {
        let Some(d) = h.date else { continue };
        cards.insert(h.id);
        let ticked = tasks::ticked_card(s, h.id);
        if !ticked && s.column(h).is_some_and(|c| c.stage == crate::stage::Stage::Done) || !h.people.is_empty() && !h.people.iter().any(|p| p.who == me) { continue }
        let (Ok(day), minute) = (i32::try_from(d.day), d.minute.unwrap_or(1440)) else { continue };
        if day < today { late.push((day, minute, Thing::Note(h.id))) } else if day == today { now_do.push((minute, Thing::Note(h.id))) } else if day == today + 1 && !ticked { then_do.push((minute, Thing::Note(h.id))) }
    }
    for x in tasks::open_in(s, |n| heads.contains(&n)) {
        if x.who.iter().any(|w| *w != 0) && !x.who.contains(&me) { continue }
        let (minute, thing) = (x.minute.unwrap_or(1440), Thing::Task(x.at));
        match x.day {
            None => out.free += usize::from(!x.done),
            Some(d) if d < today => late.push((d, minute, thing)),
            Some(d) if d == today => now_do.push((minute, thing)),
            Some(d) if d == today + 1 => then_do.push((minute, thing)),
            Some(_) => {}
        }
    }
    let place = |x: &Thing| match x { Thing::Note(id) => (0, *id), Thing::Task(i) => (1, *i as u64) };
    late.sort_by_key(|x| (x.0, x.1, place(&x.2)));
    now_do.sort_by_key(|x| (x.0, place(&x.1)));
    then_do.sort_by_key(|x| (x.0, place(&x.1)));
    out.late = late.into_iter().map(|x| x.2).collect();
    (out.to_do, out.next_to_do) = (now_do.into_iter().map(|x| x.1).collect(), then_do.into_iter().map(|x| x.1).collect());
    // Folders and calendars that Calendar doesn't show aren't here either.
    let (off, _) = calendar::hidden(s);
    let day = i64::from(today);
    let mut all = calendar::dated(s, None, &off, &(day..=day + 1));
    for (d, x, t) in outside::on(s, day, day + 1) { all.entry(d).or_default().push(Item::Event(x, t)) }
    for (d, mut some) in all {
        some.retain(|x| !matches!(x, Item::Note(h, _) if cards.contains(&h.id)));
        some.sort_by(|a, b| calendar::in_order(a, b, d));
        // What goes on from today is only said once.
        if d == day { out.on = some } else { some.retain(|x| x.first(d) == d); out.next = some }
    }
    out
}

/// "2 late, 3 events and 4 to do", or nothing.
fn summary(x: &Facts) -> String {
    let n = |n: usize, one: &str, many: &str| (n > 0).then(|| format!("{n} {}", if n == 1 { one } else { many }));
    let all: Vec<String> = [n(x.late.len(), "late", "late"), n(x.on.len(), "event", "events"), n(x.to_do.len(), "to do", "to do")].into_iter().flatten().collect();
    project::both(&all)
}

/// What the note of a day is called.
pub fn note_name(day: i64) -> String {
    let (y, m, d) = when::date(day);
    format!("{} {d} {} {y}", when::DAYS[when::weekday(day)], when::month_name(m))
}

/// The note about this day, if somebody began it.
fn note_of(s: &App, day: i64) -> Option<u64> {
    let name = note_name(day);
    s.notes_in(None).find(|h| title(h) == name && s.may_edit(h)).map(|h| h.id)
}

/// Opens the note about today, or begins it: where the last of them is, so that they stay together once somebody moved one.
fn write(s: &mut App, tx: &mut Tx) {
    let day = i64::from(s.wall().day());
    if let Some(id) = note_of(s, day) { return s.look_into(id, tx) }
    let place = (1..=60).find_map(|n| note_of(s, day - n)).and_then(|id| s.note(id)).map(|h| (h.space, h.folder)).filter(|p| s.may_add(p.0, p.1)).unwrap_or((s.home(), None));
    let blocks = vec![crate::doc::Data::new(crate::doc::Kind::Title, note_name(day)), crate::doc::Data::new(crate::doc::Kind::Text, "")];
    s.begin_note(place, blocks, |_| (), tx);
}

pub fn view(s: &App, t: Theme, room: (f32, f32)) -> El {
    let (x, now) = (facts(s), s.wall());
    let day = i64::from(now.day());
    let w = (room.0 - if t.phone { 40.0 } else { 56.0 }).min(720.0);
    let (_, m, d) = when::date(day);
    let mut head = col().w_full().pt(if t.phone { 8.0 } else { 20.0 }).pb(4.0).gap(6.0)
        .child(text(format!("{} {d} {}", when::DAYS[when::weekday(day)], when::month_name(m))).font(theme::UI_BIG).color(t.ink).w_full().wrap().role("heading"));
    let said = summary(&x);
    head = head.children((!said.is_empty()).then(|| text(said).font(theme::UI_LINE).color(t.soft)));
    let on = Some(now.day());
    head = head.child(row().w_full().pt(12.0).gap(8.0).flex_wrap()
        .children(s.has_app(Id::Tasks).then(|| ui::outline_with(t, "today-task", &icons::PLUS, "Task").label("New task for today").on_press(move |s: &mut App, tx: &mut Tx| popup::name(s, popup::Naming::Task(None, on), At::Key("today-task".into()), tx))))
        .children(s.has_app(Id::Calendar).then(|| ui::outline_with(t, "today-event", &icons::PLUS, "Event").label("New event today").on_press(|s: &mut App, tx: &mut Tx| calendar::ask(s, None, At::Key("today-event".into()), tx))))
        .child(ui::outline_with(t, "today-note", &icons::PEN, "Today\u{2019}s note").on_press(write)));
    let mut page = col().w(w).pb(if t.phone { crate::phone::end(s) } else { 48.0 }).child(head);
    if !x.late.is_empty() {
        page = page.child(part(t, "Late", true)).children(x.late.iter().take(MOST).map(|n| thing(s, t, *n))).children(more(s, t, x.late.len(), "more-late"));
    }
    if !x.on.is_empty() {
        page = page.child(part(t, "Events", false)).children(x.on.iter().map(|i| event(s, t, *i, day, now.minute())));
    }
    if !x.to_do.is_empty() {
        page = page.child(part(t, "To do", false)).children(x.to_do.iter().take(MOST).map(|n| thing(s, t, *n))).children(more(s, t, x.to_do.len(), "more-today"));
    }
    if s.apps.tasks.read && x.late.is_empty() && x.on.is_empty() && x.to_do.is_empty() {
        page = page.child(text("Nothing planned for today. Tasks, events and cards with today\u{2019}s date show up here.").font(theme::UI_LINE).color(t.soft).w_full().wrap().pt(22.0));
    }
    let (new, n) = news::fresh(s, t, FEW);
    if n > 0 {
        let all = (n > new.len()).then(|| ui::plain(t, "today-news", &format!("{} more in Notifications", n - new.len())).ml(-12.0).on_press(news::open));
        page = page.child(row().w_full().items_end().child(row().grow(1.0).min_w(0.0).child(part(t, "New for you", false))).child(ui::plain(t, "today-seen", "Mark all as read").h(t.tall(30.0)).mb(if t.phone { -6.0 } else { 0.0 }).mr(-12.0).on_press(news::read_all)))
            .child(col().w(w + 12.0).ml(-6.0).children(new)).children(all);
    }
    if !x.next.is_empty() || !x.next_to_do.is_empty() {
        let many = x.next.len() + x.next_to_do.len();
        page = page.child(part(t, "Tomorrow", false)).children(x.next.iter().take(FEW).map(|i| event(s, t, *i, day + 1, 0)))
            .children(x.next_to_do.iter().take(FEW).map(|n| thing(s, t, *n)))
            .children((x.next.len() > FEW || x.next_to_do.len() > FEW).then(|| ui::plain(t, "more-tomorrow", &format!("{} more in Calendar", many - x.next.len().min(FEW) - x.next_to_do.len().min(FEW))).ml(-12.0).on_press(|s: &mut App, tx: &mut Tx| s.open_app(Id::Calendar, tx))));
    }
    if x.free > 0 && s.has_app(Id::Tasks) {
        let words = if x.free == 1 { "1 task without a date".to_owned() } else { format!("{} tasks without a date", x.free) };
        page = page.child(row().pt(18.0).child(ui::plain(t, "today-free", &words).ml(-12.0).on_press(|s: &mut App, tx: &mut Tx| s.open_app(Id::Tasks, tx))));
    }
    apps::scroll(row().w_full().justify_center().child(page))
}

fn part(t: Theme, name: &'static str, red: bool) -> El {
    el().w_full().pt(26.0).pb(4.0).child(text(name).font(theme::UI_PART).color(if red { t.red } else { t.ink }).role("heading"))
}

fn more(s: &App, t: Theme, n: usize, key: &'static str) -> Option<El> {
    (n > MOST && s.has_app(Id::Tasks)).then(|| ui::plain(t, key, &format!("{} more in Tasks", n - MOST)).ml(-12.0).on_press(|s: &mut App, tx: &mut Tx| s.open_app(Id::Tasks, tx)))
}

/// Something to do, with a box to tick.
fn thing(s: &App, t: Theme, x: Thing) -> El {
    match x {
        Thing::Task(i) => tasks::line(s, t, i),
        Thing::Note(id) => s.note(id).map_or_else(el, |h| tasks::card(s, t, h, true, true)),
    }
}

/// Something that happens on `day`, after its hours. What is over by `now` is paler.
fn event(s: &App, t: Theme, x: Item, day: i64, now: u16) -> El {
    let (name, key) = (x.name(), format!("today-{}", x.key(day)));
    let (hours, over) = x.hours(day);
    let place = match x { Item::Note(h, _) => s.folder_name(h.folder).to_owned(), Item::Event(o, _) => o.kept.name.clone(), _ => String::new() };
    let gone = over.is_some_and(|m| m <= now);
    let when = text(hours.clone()).font(theme::UI_SMALL).color(t.soft).shrink_by(0.0);
    let words = text(name.clone()).font(theme::UI_LINE).color(if gone { t.soft } else { t.ink }).min_w(0.0);
    let dot = el().size(9.0, 9.0).radius(4.5).shrink_by(0.0).fill(x.color(s, t)).opacity(if gone { 0.45 } else { 1.0 });
    let r = row().key(key.clone()).w_full().min_h(t.tall(38.0)).items_center().radius(4.0).hover_fill(t.wash).cursor(rune::Cursor::Pointer)
        .role("button").label(format!("{name}, {hours}")).focusable(true).focus_ring(2.0, -1.0, t.ink).on_press(x.open(At::Key(key)));
    // What is from another calendar says all it has with a press.
    let r = if let Item::Note(h, start) = x {
        let id = h.id;
        r.on_secondary_press(move |s: &mut App, p, tx| {
            s.time = Some((id, start));
            popup::open(s, popup::Menu::Note { id, at: At::Point([p.x, p.y]) }, tx);
        })
    } else { r };
    let r = if t.phone {
        r.py(8.0).gap(11.0).child(el().w(17.0).center().child(dot)).child(col().grow(1.0).min_w(0.0).gap(1.0).child(words.w_full().wrap_anywhere()).child(row().w_full().gap(8.0).child(when).children((!place.is_empty()).then(|| text(place).font(theme::UI_SMALL).color(t.soft).min_w(0.0).shrink().truncate()))))
    } else {
        r.gap(11.0).child(el().w(17.0).center().child(dot)).child(el().w(HOURS).shrink_by(0.0).child(when)).child(words.grow(1.0).truncate())
            .children((!place.is_empty()).then(|| text(place).font(theme::UI_SMALL).color(t.soft).max_w(180.0).truncate().pr(6.0)))
    };
    col().w_full().child(r).child(ui::hair(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_of_a_day_has_its_whole_name() {
        assert_eq!(note_name(when::day(2026, 12, 31).unwrap()), "Thursday 31 December 2026");
        assert_eq!(note_name(when::day(2027, 1, 1).unwrap()), "Friday 1 January 2027");
    }
}
