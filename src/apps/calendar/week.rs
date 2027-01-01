//! A week: seven days beside each other, with the hours under each other. What has an hour stands at it and is as tall as it goes on,
//! beside what is on at the same time, and what has none stands over the hours. It is dragged to another hour and pulled longer at
//! its lower edge, and an empty hour is pressed for something new. On a phone and in a narrow window the days are a list.

use rune::{Color, Cursor, Drag, El, Phase, Tx, col, el, icon, row, text};

use super::{Days, ENTRY, Item, On, Room, SIDE, Sheet, Space, bar, bar_name, bars, check, entry, event, marked, new_on, note_of, task, when_on, words_of};
use crate::app::App;
use crate::apps::{Drop, dot, tasks};
use crate::drag::{self, What};
use crate::library::title;
use crate::pieces::{Is, Piece};
use crate::plug;
use crate::plug::view::Ear;
use crate::popup::{self, At, Menu, Naming};
use crate::theme::{self, Theme};
use crate::when;
use crate::{icons, ui};

/// How tall an hour is, and what stands beside the days.
pub const HOUR: f32 = 48.0;
const HOURS: f32 = 56.0;
/// The names of the days.
const TOP: f32 = 44.0;
/// A day that is narrower than this can't be read, so then they are a list.
const NARROW: f32 = HOURS + 7.0 * 76.0;
/// So many minutes things go on that don't say how long, and that a task takes to draw.
const USUAL: i64 = 60;
const TASK: i64 = 30;
/// Things go to every quarter of an hour.
const STEP: f32 = 15.0;
const DAY: i64 = 1440;
/// The lines over the hours that are always there, and the most there are.
const LINES: (usize, usize) = (1, 5);
/// How far the pointer goes before it isn't a press any more.
const FAR: f32 = 5.0;
/// Without anything earlier a day begins here.
const MORNING: i64 = 8 * 60;

/// What somebody is doing with the hours.
#[derive(Default)]
pub struct Week {
    /// An empty part that is being drawn over: the day, where it began and where the pointer is, and the block it is in.
    mark: Option<(i64, u16, u16, Option<u64>)>,
    /// What is being pulled longer: which note, the day on which it begins, the day that is pulled, and to which minute.
    pull: Option<(u64, i64, i64, u16)>,
    /// A week was on the page the last time.
    there: bool,
    /// When the line for now moves on.
    next: f64,
}

/// It is drawn as a list.
pub fn listed(t: Theme, w: f32) -> bool { t.phone || w < NARROW }

/// From which minute of this day to which it goes on. What has no hour, and what goes on for a day and longer, stands over the hours.
fn hours(x: Item, day: i64) -> Option<(u16, u16)> {
    let (start, minute, long) = match x {
        Item::Note(h, start) => (start, h.date?.minute?, if h.times.long == 0 { USUAL } else { i64::from(h.times.long) }),
        Item::Task(d, _) => (d.day, d.minute?, TASK),
        Item::Event(_, t) => (t.start.day, t.start.minute?, if t.long() == 0 { TASK } else { i64::from(t.long()) }),
        Item::Own(..) => return None,
    };
    if long >= DAY { return None }
    let from = (start - day) * DAY + i64::from(minute);
    let (a, b) = (from.max(0), (from + long).min(DAY));
    (b > a).then_some((a as u16, b as u16))
}

/// Where something stands among what is on at the same time: in which of `of` places beside each other, and how many of them it takes.
#[derive(Clone, Copy)]
struct Placed<'a> {
    x: Item<'a>,
    from: u16,
    to: u16,
    place: usize,
    wide: usize,
    of: usize,
}

fn placed<'a>(some: &[Item<'a>], day: i64) -> Vec<Placed<'a>> {
    let mut all: Vec<Placed> = some.iter().filter_map(|x| hours(*x, day).map(|(from, to)| Placed { x: *x, from, to, place: 0, wide: 1, of: 1 })).collect();
    // The longest of those that begin together is first.
    all.sort_by_key(|p| (p.from, std::cmp::Reverse(p.to)));
    // Something short is drawn as if it took longer, so that it can be read.
    let end = |p: &Placed| i64::from(p.to).max(i64::from(p.from) + TASK);
    let mut at = 0;
    while at < all.len() {
        // Those that have to do with each other, one after the other.
        let (mut last, mut to) = (end(&all[at]), at + 1);
        while to < all.len() && i64::from(all[to].from) < last { last = last.max(end(&all[to])); to += 1 }
        let mut places: Vec<i64> = Vec::new();
        for p in &mut all[at..to] {
            let free = places.iter().position(|e| *e <= i64::from(p.from)).unwrap_or(places.len());
            if free == places.len() { places.push(0) }
            places[free] = end(p);
            p.place = free;
        }
        let group: Vec<Placed> = all[at..to].to_vec();
        for p in &mut all[at..to] {
            p.of = places.len();
            // It goes on to the right as far as nothing is there.
            let busy = |n: usize| group.iter().any(|o| o.place == n && i64::from(o.from) < end(p) && i64::from(p.from) < end(o));
            p.wide = 1 + (p.place + 1..p.of).take_while(|n| !busy(*n)).count();
        }
        at = to;
    }
    all
}

fn points(minute: f32) -> f32 { minute * HOUR / 60.0 }

/// The quarter of an hour that is next to this many points under midnight.
fn quarter(y: f32) -> i64 { (y * 60.0 / HOUR / STEP).round() as i64 * STEP as i64 }

/// "14:00 to 15:00".
fn span(from: i64, to: i64) -> String { format!("{} to {}", when::clock((from.clamp(0, DAY - 1)) as u16), when::clock((to.rem_euclid(DAY)) as u16)) }

/// The day of the week on the page, or in this block, when what is there is a week with hours.
fn monday(s: &App, block: Option<u64>) -> Option<i64> {
    let (p, _) = super::from(s, block)?;
    if let Is::Month { day, week: true, .. } = p.is { Some(super::monday(i64::from(day))) } else { None }
}

/// The hour or the day of a week under the pointer.
pub fn aim(s: &mut App, x: f32, y: f32, all: &[rune::ElementInfo]) -> bool {
    let block = s.apps.over;
    if monday(s, block).is_none() { return false }
    let inside = |r: [f32; 4], x: f32, y: f32| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3];
    let day = |e: &rune::ElementInfo, begins: &str| super::own_key(e.key.as_deref()?, block)?.strip_prefix(begins)?.parse::<i64>().ok();
    if let Some(d) = all.iter().find_map(|e| day(e, "cell").filter(|_| inside(e.visible, x, y))) {
        s.apps.drop = Some(if s.phone.get() { Drop::Day(d) } else { Drop::Hour(d, None) });
        return true;
    }
    let Some((d, r)) = all.iter().find_map(|e| day(e, "hours").filter(|_| inside(e.visible, x, y)).map(|d| (d, e.rect))) else { return false };
    let Some(h) = &mut s.hand else { return false };
    // It stays under the pointer as it was taken. What comes from a list is held at its name.
    let [fx, fy] = h.from;
    let (note, task) = (if let What::Note(n) = h.what { Some(format!("n{n:x}")) } else { None }, if let What::Task(n) = h.what { Some(format!("ct{n:x}")) } else { None });
    let its = |k: &str| [&note, &task].into_iter().flatten().any(|n| k == n || k.strip_prefix(n.as_str()).is_some_and(|k| k.starts_with('-')));
    let grab = *h.grab.get_or_insert_with(|| all.iter().filter(|e| e.key.as_deref().and_then(|k| super::own_key(k, block)).is_some_and(its) && inside(e.rect, fx, fy)).map(|e| fy - e.rect[1]).next().unwrap_or(11.0));
    s.apps.drop = Some(Drop::Hour(d, Some(quarter(y - grab - r[1]).clamp(0, DAY - STEP as i64) as u16)));
    true
}

/// Shows the hours that count when a week comes up, and moves the line for now.
pub fn poll(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    let Some(first) = monday(s, None) else { s.apps.week.there = false; return false };
    if !s.apps.week.there {
        // As soon as it is drawn: the first hours that count, or today in the list.
        let today = when::today(s.offset);
        tx.read_elements(move |s: &mut App, all, tx| {
            let at = |key: &str| all.iter().find(|e| !e.exiting && e.key.as_deref() == Some(key)).map(|e| e.rect[1]);
            if s.apps.week.there || monday(s, None) != Some(first) { return tx.live_only() }
            let y = if at(&format!("hours{first}")).is_some() { points((begins(s, first) - 20).max(0) as f32) } else {
                let (Some(top), Some(day)) = (at(crate::apps::SCROLL), at(&format!("cell{}", today.clamp(first, first + 6)))) else { return tx.live_only() };
                day - top
            };
            s.apps.week.there = true;
            tx.scroll_to_instant(crate::apps::SCROLL, 0.0, y);
        });
    }
    let moved = clock >= s.apps.week.next;
    if moved { s.apps.week.next = clock + 60.0 - s.wall().at.rem_euclid(60) as f64 }
    tx.wake_at(s.apps.week.next);
    moved
}

/// The minute at which the first thing of the week begins, or the morning. What goes on from the evening before doesn't count.
fn begins(s: &App, first: i64) -> i64 {
    let Some((p, ear)) = super::from(s, None) else { return MORNING };
    let all = marked(s, p, &ear, &(first..=first + 6));
    all.iter().flat_map(|(d, some)| some.iter().filter_map(|x| hours(*x, *d))).map(|h| i64::from(h.0)).filter(|m| *m > 0).chain([MORNING]).min().unwrap_or(MORNING)
}

/// A week that is all of a page, `w` wide.
pub fn page(s: &App, t: Theme, p: &Piece, w: f32, ear: &Ear, sheet: Sheet) -> El {
    let (first, all) = (*sheet.days().start(), marked(s, p, ear, &sheet.days()));
    let (top, hours) = parts(s, t, &all, first, w, sheet);
    col().w_full().grow(1.0).min_h(0.0).child(top).child(crate::apps::scroll(hours))
}

/// Among other things, `h` tall at the most.
pub fn inside(s: &App, t: Theme, p: &Piece, (w, h): (f32, f32), ear: &Ear, sheet: Sheet) -> El {
    let (first, all) = (*sheet.days().start(), marked(s, p, ear, &sheet.days()));
    if listed(t, w) { return list(s, t, &all, first, sheet) }
    let (top, hours) = parts(s, t, &all, first, w, sheet);
    col().w_full().h(h).child(top).child(col().key(sheet.on.key("week")).w_full().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(hours))
}

/// What stays at the top, and the hours.
fn parts(s: &App, t: Theme, all: &Days, first: i64, w: f32, sheet: Sheet) -> (El, El) {
    let on = sheet.on;
    let now = s.wall();
    let today = when::today(s.offset);
    // Whole points, with what is left over in the last column.
    let one = ((w - HOURS) / 7.0).floor();
    let wide = |i: i64| if i == 6 { w - HOURS - 6.0 * one } else { one };
    let names = row().w_full().h(TOP).child(el().w(HOURS).h_full()).children((0..7).map(|i| name(t, first + i, today, wide(i), sheet)));
    // Over the hours: what goes on for days as bars, and then what has no hour.
    let over: Days = all.iter().map(|(d, some)| (*d, some.iter().copied().filter(|x| hours(*x, *d).is_none()).collect())).collect();
    let bars = bars(&over, first);
    let there = |i: i64| {
        let long = (0..bars.len()).rev().find(|n| bars[*n][i as usize].is_some()).map_or(0, |n| n + 1);
        long + over.get(&(first + i)).map_or(0, |x| x.iter().filter(|x| x.span().is_none()).count())
    };
    let lines = (0..7).map(there).max().unwrap_or(0).clamp(LINES.0, LINES.1);
    let tall = lines as f32 * ENTRY + 12.0;
    let cells = (0..7).map(|i| over_day(s, t, &over, first + i, (wide(i), tall, lines), i, &bars, sheet));
    let shown = |i: usize| Room::of(&over, first + i as i64, i as i64, 36.0 + lines as f32 * ENTRY, &bars).lines;
    let long = bars.iter().enumerate().flat_map(|(n, line)| {
        let there = |i: usize| line[i].filter(|_| n < shown(i));
        let same = |i: usize| i > 0 && matches!((there(i - 1), there(i)), (Some(a), Some(b)) if a.is(b));
        (0..7).filter(|i| there(*i).is_some() && !same(*i)).map(|i| {
            let end = (i + 1..7).take_while(|k| same(*k)).last().unwrap_or(i);
            let left = HOURS + (0..i as i64).map(wide).sum::<f32>();
            (n, i, left, (i as i64..=end as i64).map(wide).sum::<f32>())
        }).collect::<Vec<_>>()
    }).filter_map(|(n, i, left, wide)| Some(bar_name(s, t, bars[n][i]?, first + i as i64, (left + 5.0, 6.0 + n as f32 * ENTRY, wide - 11.0), false))).collect::<Vec<_>>();
    let all_day = el().w(HOURS).h_full().pt(9.0).pr(8.0).child(row().w_full().justify_end().child(ui::small(t, "All day")));
    let strip = row().w_full().h(tall).border_sides([0.0, 0.0, 1.0, 0.0], t.line).child(all_day).children(cells).children(long);
    // Under the days, so that nothing of it is in the way.
    let rules = (1..24).map(|h| el().absolute(HOURS - 6.0, h as f32 * HOUR).w(w - HOURS + 6.0).h(1.0).fill(t.hair).inert());
    let clocks = (1..24).map(|h| {
        // The hour that is next to the line for now would be under what that says.
        row().absolute(0.0, h as f32 * HOUR - 9.0).w(HOURS - 12.0).h(18.0).items_center().justify_end().inert().child(ui::small(t, when::clock(h * 60)))
    });
    let days = row().absolute(HOURS, 0.0).children((0..7).map(|i| day(s, t, all, first + i, wide(i), (today, now.minute()), sheet)));
    let hours = el().key(on.key("hours")).w_full().h(24.0 * HOUR).children(rules).children(clocks).child(days);
    (col().w_full().child(names).child(strip), hours)
}

/// The name of a day over it. A press on it adds something for the whole day.
fn name(t: Theme, d: i64, today: i64, w: f32, sheet: Sheet) -> El {
    let (on, now) = (sheet.on, d == today);
    let (_, _, n) = when::date(d);
    let number = el().min_w(26.0).h(26.0).px(5.0).radius(13.0).center().fill(if now { t.accent } else { Color::TRANSPARENT })
        .child(text(n.to_string()).font(theme::UI_STRONG).color(if now { t.on_accent } else { t.ink }));
    let e = row().key(on.key(format_args!("day{d}"))).w(w).h(TOP).px(10.0).gap(4.0).items_center()
        .child(text(&when::DAYS[when::weekday(d)][..3]).font(theme::UI).color(if now { t.ink } else { t.soft })).child(number);
    if !on.live { return e }
    let words = when::day_words(d, today);
    let key = on.key(format_args!("day{d}"));
    e.hover_fill(t.wash).role("button").label(format!("New event on {words}")).help(format!("New event on {words}")).focusable(true).focus_ring(2.0, -2.0, t.ink)
        .on_press(move |s: &mut App, tx: &mut Tx| new_on(s, d, None, sheet.whose, At::Key(key.clone()), tx))
}

/// What a day has over its hours.
#[allow(clippy::too_many_arguments)]
fn over_day(s: &App, t: Theme, over: &Days, d: i64, (w, h, lines): (f32, f32, usize), i: i64, bars: &[[Option<Item>; 7]], sheet: Sheet) -> El {
    let on = sheet.on;
    let r = Room::of(over, d, i, 36.0 + lines as f32 * ENTRY, bars);
    let to = on.drop(s) == Some(&Drop::Hour(d, None));
    let mut c = col().key(on.key(format_args!("cell{d}"))).w(w).h(h).px(5.0).pt(4.0).border_sides([0.0, 0.0, 0.0, 1.0], t.hair).fill(if to { t.chosen } else { Color::TRANSPARENT })
        .children((0..r.lines).map(|n| bars[n][i as usize].map_or_else(|| el().h(22.0).mt(2.0), |x| bar(s, t, x, d, i, false, on))))
        .children(r.some[..r.shown].iter().map(|x| match *x {
            Item::Note(h, start) => entry(s, t, h, start, (w, Space::One), false, on),
            Item::Task(x, h) => task(s, t, x, h, (w, Space::One), false, on),
            Item::Event(..) | Item::Own(..) => event(s, t, *x, d, (w, Space::One), false, on),
        })).children((r.left > 0).then(|| super::more_on(s, t, d, r.left, sheet)));
    if on.live {
        let words = format!("New event on {}", when::day_words(d, when::today(s.offset)));
        let key = on.key(format_args!("cell{d}"));
        c = c.cursor(Cursor::Pointer).help(words).on_press(move |s: &mut App, tx: &mut Tx| new_on(s, d, None, sheet.whose, At::Key(key.clone()), tx));
        if !to { c = c.hover_fill(t.ink.alpha(0.035)) }
    }
    if to { c = c.child(el().key("drop").absolute(0.0, 0.0).w(w - 1.0).h(h - 1.0).border(2.0, t.ink)) }
    c
}

/// How long it goes on what somebody holds.
fn held(s: &App) -> i64 {
    match s.hand.as_ref().map(|h| h.what) {
        Some(What::Note(n)) => s.note(n).filter(|h| h.date.is_some_and(|d| d.minute.is_some()) && h.times.long > 0).map_or(USUAL, |h| i64::from(h.times.long)),
        _ => TASK,
    }
}

/// A day with its hours.
fn day(s: &App, t: Theme, all: &Days, d: i64, w: f32, (today, now): (i64, u16), sheet: Sheet) -> El {
    let on = sheet.on;
    let some = placed(all.get(&d).map_or(&[], Vec::as_slice), d);
    let mut c = el().key(on.key(format_args!("hours{d}"))).w(w).h(24.0 * HOUR).border_sides([0.0, 0.0, 0.0, 1.0], t.hair)
        .fill(if d == today { t.accent.alpha(if t.dark { 0.06 } else { 0.035 }) } else { Color::TRANSPARENT });
    if on.live {
        c = c.touch_drag_axis(true).on_drag(move |s: &mut App, g: &mut Drag, tx: &mut Tx| drawn(s, g, d, sheet, tx));
    }
    let c = c.children(some.iter().map(|p| block(s, t, p, d, w, sheet)));
    // Where something new goes, while it gets its name, and where what is held would go.
    let new = s.apps.week.mark.filter(|m| on.live && m.0 == d && m.3 == on.block).map(|(_, a, b, _)| (i64::from(a.min(b)), i64::from(a.max(b))))
        .or_else(|| match &s.menu { Some(Menu::Name { what: Naming::Event { day, whose, hour: Some((m, long)) }, .. }) if on.live && *day == d && *whose == sheet.whose => Some((i64::from(*m), i64::from(*m) + i64::from(*long))), _ => None });
    let to = match on.drop(s) { Some(Drop::Hour(x, Some(m))) if *x == d => Some((i64::from(*m), i64::from(*m) + held(s))), _ => None };
    let line = (d == today).then(|| {
        let y = points(f32::from(now));
        el().key("now").absolute(-1.0, y - 4.0).w(w).h(9.0).inert().child(el().absolute(0.0, 3.5).w(w).h(2.0).fill(t.red)).child(el().absolute(-3.0, 0.0).size(9.0, 9.0).radius(4.5).fill(t.red))
    });
    c.children(line).children(new.map(|x| place(t, on.key("new-hours"), x, w, &typed(s)))).children(to.map(|x| place(t, on.key("to-hours"), x, w, s.hand.as_ref().map_or("", |h| h.words.as_str()))))
}

/// What it is called so far.
fn typed(s: &App) -> String {
    match &s.menu { Some(Menu::Name { edit, .. }) if !edit.text.trim().is_empty() => edit.text.trim().to_owned(), _ => "New event".into() }
}

/// A place at these minutes for something that isn't there yet.
fn place(t: Theme, key: String, (from, to): (i64, i64), w: f32, name: &str) -> El {
    let h = points((to.min(DAY) - from) as f32).max(24.0) - 2.0;
    let e = if h >= 38.0 { col().pt(4.0) } else { row().gap(6.0).items_center() };
    e.key(key).absolute(2.0, points(from as f32) + 1.0).w(w - 6.0).h(h).px(8.0).radius(6.0).fill(t.lift).border(2.0, t.ink).shadow(2.0, 10.0, Color::BLACK.alpha(if t.dark { 0.4 } else { 0.12 })).inert()
        .child(text(name.to_owned()).font(theme::UI_LABEL).color(t.ink).min_w(0.0).truncate()).child(text(span(from, to)).font(theme::UI_SMALL).color(t.ink).opacity(0.75).min_w(0.0).truncate())
}

/// Somebody presses an empty hour, or draws over some of them.
fn drawn(s: &mut App, g: &mut Drag, d: i64, sheet: Sheet, tx: &mut Tx) {
    let block = sheet.on.block;
    match g.phase {
        Phase::Down => {
            g.data = g.y;
            tx.live_only();
        }
        Phase::Move => {
            if s.apps.week.mark.is_none() && g.dx.hypot(g.dy) < FAR { return tx.live_only() }
            let from = (g.data * 60.0 / HOUR / STEP).floor() as i64 * STEP as i64;
            let to = quarter(g.data + g.dy).clamp(0, DAY);
            // At least a quarter of an hour, in the direction somebody goes.
            let to = if to == from { from + STEP as i64 } else { to };
            s.apps.week.mark = Some((d, from.clamp(0, DAY) as u16, to.clamp(0, DAY) as u16, block));
        }
        Phase::Up => {
            let mark = s.apps.week.mark.take();
            if g.cancelled() { return }
            let hour = match mark {
                Some((_, a, b, _)) => (a.min(b), u32::from(a.abs_diff(b)).max(STEP as u32)),
                // A press is for an hour, from the half hour it is in.
                None => (((g.data * 60.0 / HOUR / 30.0).floor() as i64 * 30).clamp(0, DAY - 30) as u16, USUAL as u32),
            };
            new_on(s, d, Some(hour), sheet.whose, At::Key(sheet.on.key("new-hours")), tx);
        }
    }
}

/// Something at its hour.
fn block(s: &App, t: Theme, p: &Placed, d: i64, w: f32, sheet: Sheet) -> El {
    let (on, x, c) = (sheet.on, p.x, p.x.color(s, t));
    let pulled = if let Item::Note(h, start) = x { s.apps.week.pull.filter(|a| on.live && (a.0, a.1, a.2) == (h.id, start, d)).map(|a| a.3) } else { None };
    let to = pulled.unwrap_or(p.to);
    let one = (w - 5.0) / p.of as f32;
    let (left, wide) = (2.0 + one * p.place as f32, one * p.wide as f32 - 2.0);
    let (top, tall) = (points(f32::from(p.from)) + 1.0, points(f32::from(to - p.from.min(to))).max(24.0) - 2.0);
    let name = x.name();
    let hour = match x {
        _ if pulled.is_some() => Some(span(p.from.into(), to.into())),
        // Two of them don't fit beside each other.
        _ if wide < 102.0 => x.minute(d).map(when::clock),
        Item::Note(h, start) if start == d => h.date.and_then(|d| h.times.hours(d)),
        Item::Event(_, e) if e.start.day == d && e.long() > 0 => Some(span(p.from.into(), p.to.into())),
        _ => x.minute(d).map(when::clock),
    };
    let label = hour.as_ref().map_or(name.clone(), |h| format!("{name}, {h}"));
    let held = match (&s.hand, x) { (Some(h), Item::Note(n, _)) => h.what == What::Note(n.id), (Some(h), Item::Task(k, _)) => h.what == What::Task(k.tick.data.id) && !k.again, _ => false };
    let words = match x { Item::Task(k, _) => words_of(t, k, &name, theme::UI), _ => text(name.clone()).font(if note_of(x) { theme::UI_LABEL } else { theme::UI }).color(t.ink) };
    // Three beside each other have no room for an hour, and no word is broken in its middle. All of it is in the hint.
    let narrow = wide < 46.0;
    let small = hour.filter(|_| !narrow).map(|h| text(h).font(theme::UI_SMALL).color(t.ink).opacity(0.75).min_w(0.0));
    // The name goes on for as many lines as there are, and leaves one for the hours.
    let body = if tall >= 38.0 {
        let lines = if narrow { 1 } else { ((tall - 7.0 - 17.0) / 18.0).floor().max(1.0) as usize };
        col().grow(1.0).min_w(0.0).child(if lines == 1 { words.w_full().truncate() } else { words.w_full().wrap().max_lines(lines) }).children(small.map(|e| e.w_full().truncate()))
    } else {
        row().grow(1.0).min_w(0.0).gap(6.0).items_center().child(words.min_w(0.0).shrink().truncate()).children(small.filter(|_| wide >= 150.0).map(|e| e.shrink_by(0.0)))
    };
    let lead = match x {
        Item::Task(k, h) => Some(el().mt(if tall >= 38.0 { 3.0 } else { 0.0 }).child(check(s, t, k, h, format!("{}-box", on.key(x.key(d))), 13.0, on.live))),
        _ => None,
    };
    let key = on.key(x.key(d));
    let e = row().key(key.clone()).w_full().h_full().px(if narrow { 5.0 } else { 7.0 }).gap(7.0).radius(6.0).opacity(if held { 0.4 } else { 1.0 }).children(lead).child(body);
    let e = if tall >= 38.0 { e.pt(4.0).items_start() } else { e.items_center() };
    let dark = |a: f32, b: f32| if t.dark { a } else { b };
    let e = match x {
        Item::Note(..) => e.fill(c.alpha(dark(0.28, 0.15))).hover_fill(c.alpha(dark(0.58, 0.26))),
        Item::Task(..) => e.border(1.0, t.line).hover_fill(t.wash),
        Item::Event(..) | Item::Own(..) => e.border(1.0, c.alpha(dark(0.55, 0.4))).hover_fill(c.alpha(dark(0.3, 0.12))),
    };
    // The lines of the hours don't show through.
    let under = el().absolute(left, top).w(wide).h(tall).radius(6.0).fill(t.paper);
    if !on.live { return under.child(e) }
    let e = e.role("button").label(label.clone()).help(label).focusable(true).focus_ring(2.0, 0.0, t.ink).on_press(x.open(At::Key(key)));
    let e = match x {
        Item::Note(h, start) => {
            let id = h.id;
            let e = e.on_secondary_press(move |s: &mut App, p, tx| {
                s.time = Some((id, start));
                popup::open(s, Menu::Note { id, at: At::Point([p.x, p.y]) }, tx);
            });
            crate::event::source(t, e, id, start, d, name)
        }
        Item::Task(k, h) if !k.again && s.may_edit(h) => {
            let (note, id) = (k.tick.note, k.tick.data.id);
            let e = e.on_secondary_press(move |s: &mut App, p, tx| crate::planned::open(s, note, id, At::Point([p.x, p.y]), tx));
            if on.block.is_some() { e } else { drag::source(t, e, What::Task(id), move |_| name.clone()) }
        }
        _ => e,
    };
    let edge = match x { Item::Note(h, start) if s.may_edit(h) && h.date.is_some_and(|f| start + h.times.over(f) == d) => Some(pull(t, h.id, start, d, p, (wide, tall), h.date.and_then(|d| d.minute).unwrap_or(0), on)), _ => None };
    under.child(e).children(edge)
}

/// The lower edge, which is pulled to make it longer or shorter.
#[allow(clippy::too_many_arguments)]
fn pull(t: Theme, id: u64, start: i64, d: i64, p: &Placed, (w, h): (f32, f32), minute: u16, on: On) -> El {
    let (from, to) = (i64::from(p.from), i64::from(p.to));
    let key = on.key(format_args!("pull{id:x}-{d}"));
    let at = key.clone();
    el().key(key).absolute(0.0, h - 6.0).w(w).h(8.0).cursor(Cursor::ResizeNs).hover_group().center().child(el().w(20.0).h(3.0).radius(1.5).group_fill(t.ink.alpha(0.45)))
        .on_drag(move |s: &mut App, g: &mut Drag, tx: &mut Tx| {
            let end = || (quarter(points(to as f32) + g.dy)).clamp(from + STEP as i64, DAY);
            match g.phase {
                Phase::Down => tx.live_only(),
                Phase::Move => if s.apps.week.pull.is_some() || g.dy.abs() >= FAR { s.apps.week.pull = Some((id, start, d, end() as u16)) } else { tx.live_only() },
                Phase::Up => {
                    let was = s.apps.week.pull.take();
                    if g.cancelled() || was.is_none() { return }
                    let long = (d - start) * DAY + end() - i64::from(minute);
                    crate::event::stretched(s, id, start, long as u32, At::Key(at.clone()), tx);
                }
            }
        })
}

/// The days under each other, each with what is on it.
pub fn list(s: &App, t: Theme, all: &Days, first: i64, sheet: Sheet) -> El {
    let on = sheet.on;
    let today = when::today(s.offset);
    col().w_full().children((first..first + 7).map(|d| {
        let words = if d == today { format!("Today, {}", when::day_words(d, today)) } else { when::day_words(d, today) };
        let key = on.key(format_args!("cell{d}"));
        let to = on.live && s.apps.drop == Some(Drop::Day(d)) && s.apps.over == on.block;
        let name = text(words.clone()).font(theme::UI_STRONG).color(t.ink);
        let head = row().w_full().h(t.tall(34.0)).px(12.0).gap(8.0).items_center().child(name.grow(1.0).min_w(0.0).truncate());
        let at = on.key(format_args!("day{d}"));
        let head = if on.live {
            let size = t.tall(28.0);
            head.pr(4.0).child(el().key(at.clone()).size(size, size).center().radius(8.0).hover_fill(t.wash).press_fill(t.wash).role("button").label(format!("New event on {words}")).help(format!("New event on {words}"))
                .focusable(true).focus_ring(2.0, -2.0, t.ink).child(icon(&icons::PLUS, if t.phone { 20.0 } else { 16.0 }).color(t.soft))
                .on_press(move |s: &mut App, tx: &mut Tx| new_on(s, d, None, sheet.whose, At::Key(at.clone()), tx)))
        } else { head };
        col().key(key).w_full().py(4.0).border_sides([0.0, 0.0, 1.0, 0.0], t.hair).fill(if to { t.chosen } else { Color::TRANSPARENT }).child(head)
            .children(all.get(&d).into_iter().flatten().map(|x| line(s, t, *x, d, today, on)))
    }))
}

/// One of the things of a day in the list.
fn line(s: &App, t: Theme, x: Item, d: i64, today: i64, on: On) -> El {
    let (name, key) = (x.name(), on.key(x.key(d)));
    let when = when_on(x, d, today);
    let label = when.as_ref().map_or(name.clone(), |w| format!("{name}, {w}"));
    let first = if let Item::Task(k, h) = x { check(s, t, k, h, format!("{key}-box"), 15.0, on.live) } else { dot(x.color(s, t), 8.0) };
    let words = if let Item::Task(k, _) = x { words_of(t, k, &name, t.ui()) } else { text(name.clone()).font(t.ui()).color(t.ink) };
    // A long name has the line for itself, with the hours under it.
    let e = row().key(key.clone()).w_full().min_h(t.row(34.0)).px(12.0).py(5.0).gap(12.0).items_center()
        .child(el().w(16.0).center().shrink_by(0.0).child(first))
        .child(col().grow(1.0).min_w(0.0).child(words.w_full().wrap_anywhere().max_lines(2)).children(when.map(|w| ui::small(t, w).w_full().truncate())));
    if !on.live { return e }
    let e = e.hover_fill(t.wash).press_fill(t.wash).role("button").label(label).focusable(true).focus_ring(2.0, -2.0, t.ink).on_press(x.open(At::Key(key)));
    match x {
        Item::Note(h, start) => crate::event::source(t, e, h.id, start, d, name),
        Item::Task(k, h) if !k.again && s.may_edit(h) && on.block.is_none() => drag::source(t, e, What::Task(k.tick.data.id), move |_| name.clone()),
        _ => e,
    }
}

/// How many tasks without a date there are at first.
const MOST: usize = 8;

/// Tasks without a date, to be dragged to a day or an hour.
pub fn undated(s: &App, t: Theme, of: Option<u64>, ear: &Ear) -> El {
    let own = plug::app_of(&ear.id).is_some();
    let who = plug::who(&ear.id);
    let off = if own && of.is_none() { super::hidden(s).0 } else { Default::default() };
    let notes: std::collections::HashMap<u64, _> = s.notes_in(of).filter(|h| !off.contains(&(h.space, h.folder)) && (own || s.note_level(&who, h) >= crate::agents::Level::Read)).map(|h| (h.id, h)).collect();
    let all = tasks::undated(s, |n| notes.contains_key(&n));
    let on = On { block: ear.at, live: !ear.deaf };
    let head = ui::label(t, "Tasks without a date").pt(14.0).pb(4.0);
    if all.is_empty() { return col().w_full().child(head).child(text("Every task has one").font(theme::UI).color(t.soft).pt(4.0)) }
    let more = all.len().saturating_sub(MOST);
    col().w_full().child(head).children(all.into_iter().take(MOST).filter_map(|d| {
        let h = *notes.get(&d.tick.note)?;
        let (id, note, name) = (d.tick.data.id, d.tick.note, d.tick.data.text.trim().to_owned());
        let key = on.key(format_args!("un{id:x}"));
        let r = row().key(key.clone());
        let r = if t.phone || on.block.is_some() { r.w_full().mr(-9.0) } else { r.w(SIDE - 20.0) };
        let r = r.ml(-9.0).px(9.0).py(6.0).gap(9.0).items_start().radius(8.0).hover_fill(t.wash)
            .child(el().pt(3.0).child(check(s, t, d, h, format!("{key}-box"), 14.0, on.live)))
            .child(col().grow(1.0).min_w(0.0).child(words_of(t, d, &name, theme::UI).w_full().wrap_anywhere().max_lines(2)).child(ui::small(t, title(h).to_owned()).w_full().truncate()));
        if !on.live { return Some(r) }
        let r = r.role("button").label(name.clone()).focusable(true).focus_ring(2.0, -1.0, t.ink).on_press(move |s: &mut App, tx: &mut Tx| tasks::go(s, note, id, tx))
            .opacity(if s.hand.as_ref().is_some_and(|x| x.what == What::Task(id)) { 0.4 } else { 1.0 });
        Some(if on.block.is_none() && s.may_edit(h) { drag::source(t, r, What::Task(id), move |_| name.clone()) } else { r })
    })).children((more > 0).then(|| {
        row().key(on.key("un-more")).ml(-9.0).px(9.0).h(t.tall(28.0)).items_center().radius(8.0).hover_fill(t.wash).role("button").label(format!("{more} more, in Tasks")).focusable(on.live).focus_ring(2.0, -1.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| s.visit(crate::apps::Page::One(crate::apps::Id::Tasks), tx)).child(text(format!("{more} more in Tasks")).font(theme::UI).color(t.soft))
    }))
}

/// What a page is called that is this week: "28 Dec to 3 Jan 2027", without the year where there is little room, and only with its first
/// day on the smallest phones, where the days are under it.
pub fn name_of(first: i64, w: f32) -> String {
    let ((_, m, a), (y, n, b)) = (when::date(first), when::date(first + 6));
    let month = |m: i64| &when::month_name(m)[..3];
    if w < 360.0 { return format!("{a} {}", month(m)) }
    let days = if m == n { format!("{a} to {b} {}", month(n)) } else { format!("{a} {} to {b} {}", month(m), month(n)) };
    if w < 480.0 { days } else { format!("{days} {y}") }
}
