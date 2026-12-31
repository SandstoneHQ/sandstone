//! Habits: what somebody wants to do every day, or a few times a week, with a press for each time. It has a page and a
//! block for notes, and wants nothing but to keep its own things.
//!
//! Each habit is kept under `habit/ID`, the habits done on one day under `day/2026-12-28`, and how often something was
//! done that wants more than one time under `count/2026-12-28`. So two devices only ever write over each other when both
//! press on the same day without a connection.

use std::collections::{BTreeMap, BTreeSet};

use sandstone::*;

#[derive(Clone, Hash, PartialEq)]
struct Habit {
    id: String,
    name: String,
    color: String,
    icon: String,
    /// Days in a week, where 7 is every day.
    week: i32,
    /// Times on a day until it is done.
    times: i32,
    place: i64,
}

pub struct Habits {
    all: Vec<Habit>,
    days: BTreeMap<Day, BTreeSet<String>>,
    counts: BTreeMap<Day, BTreeMap<String, i32>>,
    /// The field for a new one is open.
    adds: bool,
    /// The one that is being changed.
    open: Option<String>,
    /// How many days ago the page is about.
    ago: i32,
    /// The one the year is about, or all of them.
    year: Option<String>,
    /// The one that was just removed, so that it can come back.
    gone: Option<Habit>,
}

const COLORS: [&str; 8] = ["green", "blue", "orange", "violet", "pink", "aqua", "yellow", "red"];
const ICONS: [&str; 24] = [
    "check", "book", "running", "dumbbell", "droplet", "moon", "sun", "feather", "utensils", "coffee", "pill", "heart", "smile", "bed", "phone", "music", "leaf", "dog", "home", "coins", "graduation", "code", "bike", "sparkle",
];
/// Words that say which icon it is.
const MEANS: [(&str, &str); 38] = [
    ("read", "book"), ("book", "book"), ("run", "running"), ("walk", "running"), ("step", "running"), ("gym", "dumbbell"), ("train", "dumbbell"), ("workout", "dumbbell"), ("lift", "dumbbell"), ("push", "dumbbell"), ("water", "droplet"),
    ("drink", "droplet"), ("sleep", "moon"), ("bed", "bed"), ("wake", "sun"), ("write", "feather"), ("journal", "feather"), ("diary", "feather"), ("eat", "utensils"), ("cook", "utensils"), ("fruit", "utensils"), ("coffee", "coffee"), ("pill", "pill"),
    ("vitamin", "pill"), ("medit", "smile"), ("breath", "smile"), ("phone", "phone"), ("call", "phone"), ("screen", "phone"), ("guitar", "music"), ("piano", "music"), ("plant", "leaf"), ("dog", "dog"), ("clean", "home"), ("save", "coins"), ("learn", "graduation"), ("code", "code"), ("bike", "bike"),
];
/// To begin with: name, icon, colour, days in a week, times on a day.
const FIRST: [(&str, &str, &str, i32, i32); 6] =
    [("Drink water", "droplet", "blue", 7, 8), ("Read ten pages", "book", "green", 7, 1), ("Move", "dumbbell", "orange", 3, 1), ("Write three lines", "feather", "violet", 7, 1), ("No phone in bed", "moon", "pink", 7, 1), ("Go outside", "leaf", "aqua", 7, 1)];

fn means(name: &str) -> &'static str {
    let name = name.to_lowercase();
    MEANS.iter().find(|m| name.split(|c: char| !c.is_alphanumeric()).any(|w| w.starts_with(m.0))).map_or("check", |m| m.1)
}

fn many(n: i32, one: &str, more: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {more}") }
}

/// The colour of a habit, only a little of it.
fn pale(color: &str, k: u32) -> String {
    format!("{color} {k}%")
}

impl Habits {
    fn read(&mut self, app: &App) {
        self.all = app.keys("habit/").iter().map(|k| {
            let h = app.load(k);
            let name = h.get("name").str().to_owned();
            let (icon, week, times) = (h.get("icon").str(), h.get("week").num() as i32, h.get("times").num() as i32);
            Habit {
                id: k["habit/".len()..].into(),
                icon: if ICONS.contains(&icon) { icon } else { means(&name) }.into(),
                color: COLORS.iter().find(|c| **c == h.get("color").str()).unwrap_or(&"green").to_string(),
                week: if (1..=7).contains(&week) { week } else { 7 },
                times: times.clamp(1, 20),
                place: h.get("place").num() as i64,
                name,
            }
        }).collect();
        self.all.sort_by_key(|h| h.place);
        let of = |begins: &str| app.keys(begins).into_iter().filter_map(|k| Some((Day::parse(&k[begins.len()..])?, app.load(&k)))).collect::<Vec<_>>();
        self.days = of("day/").into_iter().map(|(d, l)| (d, l.list().iter().map(|h| h.str().to_owned()).collect())).collect();
        self.counts = of("count/").into_iter().map(|(d, l)| (d, l.fields().iter().map(|(id, n)| (id.clone(), n.num() as i32)).collect())).collect();
    }

    fn habit(&self, id: &str) -> Option<&Habit> {
        self.all.iter().find(|h| h.id == id)
    }

    fn done(&self, d: Day, id: &str) -> bool {
        self.days.get(&d).is_some_and(|all| all.contains(id))
    }

    fn count(&self, d: Day, h: &Habit) -> i32 {
        if self.done(d, &h.id) { h.times } else { self.counts.get(&d).and_then(|c| c.get(&h.id)).copied().unwrap_or(0).clamp(0, h.times - 1) }
    }

    /// Done on how many days of the week that `d` is in.
    fn in_week(&self, d: Day, id: &str) -> i32 {
        let monday = d - d.weekday() as i32;
        self.days.range(monday..=monday + 6).filter(|x| x.1.contains(id)).count() as i32
    }

    /// It has to be done on this day, or the week comes out too short.
    fn due(&self, d: Day, h: &Habit) -> bool {
        h.week == 7 || self.in_week(d, &h.id) - i32::from(self.done(d, &h.id)) + 7 - d.weekday() as i32 <= h.week
    }

    /// Those that count for a day: what is due, and what was done anyway.
    fn of_day(&self, d: Day) -> Vec<&Habit> {
        self.all.iter().filter(|h| self.done(d, &h.id) || self.due(d, h)).collect()
    }

    /// Days in a row until today, or weeks for one that isn't for every day. What isn't over yet still counts as going on.
    fn row(&self, today: Day, h: &Habit) -> i32 {
        if h.week == 7 {
            let last = if self.done(today, &h.id) { today } else { today - 1 };
            return (0..).take_while(|n| self.done(last - *n, &h.id)).count() as i32;
        }
        let full = |n: i32| self.in_week(today - 7 * n, &h.id) >= h.week;
        i32::from(full(0)) + (1..).take_while(|n| full(*n)).count() as i32
    }

    fn best(&self, today: Day, h: &Habit) -> i32 {
        let (mut best, mut now, mut last) = (0, 0, None);
        let mut one = |d: Day, step: i32| {
            now = if last == Some(d - step) { now + 1 } else if last == Some(d) { now } else { 1 };
            (best, last) = (best.max(now), Some(d));
        };
        for d in self.days.iter().filter(|d| d.1.contains(&h.id)).map(|d| *d.0) {
            if h.week == 7 { one(d, 1) } else if self.in_week(d, &h.id) >= h.week { one(d - d.weekday() as i32, 7) }
        }
        best.max(self.row(today, h))
    }

    fn how_long(&self, n: i32, h: &Habit) -> String {
        if h.week == 7 { many(n, "day", "days") } else { many(n, "week", "weeks") }
    }

    /// From 0 to 100. Each day that it is done brings it nearer to 100, and one that is missed takes only a little of it.
    fn strength(&self, today: Day, h: &Habit) -> i32 {
        let Some(first) = self.days.iter().find(|d| d.1.contains(&h.id)).map(|d| (*d.0).max(today - 365)) else { return 0 };
        let last = if self.done(today, &h.id) { today } else { today - 1 };
        let mut had = 0.0_f64;
        for d in first.0..=last.0 {
            let d = Day(d);
            let now = if h.week == 7 { f64::from(u8::from(self.done(d, &h.id))) } else { (self.days.range(d - 6..=d).filter(|x| x.1.contains(&h.id)).count() as f64 / f64::from(h.week)).min(1.0) };
            had += (now - had) * 0.052;
        }
        (had * 100.0).round() as i32
    }

    fn save_day(&self, d: Day, app: &mut App) {
        let done: Vec<String> = self.days.get(&d).into_iter().flatten().cloned().collect();
        app.save(&format!("day/{d}"), if done.is_empty() { Json::Null } else { done.into() });
        let some = self.counts.get(&d).filter(|c| !c.is_empty());
        app.save(&format!("count/{d}"), some.map_or(Json::Null, |c| c.iter().fold(Json::map(), |m, (id, n)| m.with(id, f64::from(*n)))));
    }

    /// One more time on that day. After the last one it begins again.
    fn press(&mut self, d: Day, id: &str, app: &mut App) {
        let Some(h) = self.habit(id).cloned() else { return };
        let n = self.count(d, &h) + 1;
        let (done, some) = (self.days.entry(d).or_default(), self.counts.entry(d).or_default());
        done.remove(id);
        some.remove(id);
        if n == h.times { done.insert(id.to_owned()); } else if n < h.times { some.insert(id.to_owned(), n); }
        if done.is_empty() { self.days.remove(&d); }
        self.save_day(d, app);
    }

    fn keep(&self, h: &Habit, app: &mut App) {
        app.save(&format!("habit/{}", h.id), Json::map().with("name", &h.name).with("color", &h.color).with("icon", &h.icon).with("week", f64::from(h.week)).with("times", f64::from(h.times)).with("place", h.place as f64));
    }

    fn add(&mut self, name: &str, icon: &str, color: Option<&str>, week: i32, times: i32, app: &mut App) {
        let name = name.trim().to_owned();
        if name.is_empty() { return }
        let n = self.all.len();
        // A colour that no other one has yet.
        let color = color.or_else(|| COLORS.iter().copied().find(|c| self.all.iter().all(|h| h.color != *c))).unwrap_or(COLORS[n % COLORS.len()]);
        let h = Habit { id: format!("{:x}{n}", app.seconds()), name, color: color.into(), icon: icon.into(), week, times, place: self.all.last().map_or(0, |h| h.place) + 1 };
        self.keep(&h, app);
        self.all.push(h);
    }

    // What the page is made of.

    /// A round sign with the icon, and a ring that fills up when it takes a few times.
    fn mark(&self, h: &Habit, n: i32, size: f32) -> Piece {
        let done = n >= h.times;
        let inner = if h.times > 1 { size - 10.0 } else { size };
        let at = (size - inner) / 2.0;
        let sign = row([icon(&h.icon).size(inner * 0.5).color(if done { "paper" } else { &h.color })]).align("center").width(inner).height(inner).radius(inner / 2.0).fill(&if done { h.color.clone() } else { pale(&h.color, 16) }).at(at, at);
        if h.times == 1 { return sign }
        layer(size, size, [ring(0.0, 1.0, size / 2.0, 3.0).at(0.0, 0.0).color(&pale(&h.color, 22)), ring(0.0, (n as f32 / h.times as f32).min(1.0), size / 2.0, 3.0).at(0.0, 0.0).color(&h.color), sign]).width(size)
    }

    /// What there is to say under its name.
    fn under(&self, h: &Habit, d: Day) -> (bool, String) {
        let (n, row) = (self.count(d, h), self.row(d, h));
        let going = (row > 1).then(|| format!("{} in a row", self.how_long(row, h)));
        if h.times > 1 && n < h.times { return (false, format!("{n} of {}", h.times)) }
        if h.week < 7 && row < 2 { return (false, format!("{} of {} this week", self.in_week(d, &h.id), h.week)) }
        match going { Some(g) => (true, g), None if row == 1 => (false, "1 day".into()), None => (false, "Not yet".into()) }
    }

    fn tile(&self, h: &Habit, d: Day, least: f32, reads: bool) -> Piece {
        let (n, open) = (self.count(d, h), self.open.as_deref() == Some(&h.id));
        let done = n >= h.times;
        let (going, words) = self.under(h, d);
        let words = row([icon("flame").size(14.0).color(&h.color), small(words)].into_iter().skip(usize::from(!going))).gap(4.0);
        let says = format!("{}, {}", h.name, if done { "done".to_owned() } else if h.times > 1 { format!("{n} of {}", h.times) } else { "not done".into() });
        let main = row([self.mark(h, n, 46.0), column([text(&h.name).size(15.0).weight(600).lines(1), words]).gap(1.0).grow(1.0)]).gap(13.0).grow(1.0).set("pad", vec![13.0, 0.0, 13.0, 14.0]).radius(16.0).key(format!("t-{}-{d}", h.id)).label(says)
            .when(!reads, |p| p.fill("none").on(format!("tick {d} {}", h.id)));
        let more = row([icon("more").size(17.0).color(if open { "ink" } else { "soft" })]).align("center").width(44.0).height(44.0).radius(12.0).key(format!("h-{}", h.id)).label(format!("Change {}", h.name)).on(format!("open {}", h.id));
        row([main].into_iter().chain((!reads).then_some(more))).set("pad", vec![0.0, 6.0, 0.0, 0.0]).radius(16.0).fill(&if done { pale(&h.color, 17) } else { "wash".into() }).width(least).grow(1.0)
    }

    /// A ring with a piece for each habit, in its own colour as far as it is done.
    fn parts(&self, d: Day, of: &[&Habit], size: f32, thick: f32, gap: f32) -> Vec<Piece> {
        if of.is_empty() { return vec![ring(0.0, 1.0, size / 2.0, thick).at(0.0, 0.0).color("wash")] }
        let all = of.len() as f32;
        of.iter().enumerate().flat_map(|(i, h)| {
            let (a, w) = (i as f32 / all + gap / 2.0, 1.0 / all - gap);
            let part = (self.count(d, h) as f32 / h.times as f32).min(1.0);
            // What is left of it, and not under it, or its edges would shine through.
            [(part < 1.0).then(|| ring(a + w * part, a + w, size / 2.0, thick).at(0.0, 0.0).color("line")), (part > 0.0).then(|| ring(a, a + w * part, size / 2.0, thick).at(0.0, 0.0).color(&h.color))].into_iter().flatten()
        }).collect()
    }

    /// The day the page is about: how much of it is done, and the week around it.
    fn head(&self, d: Day, app: &App) -> Piece {
        let (today, wide) = (app.today(), app.width() >= 600.0);
        let of = self.of_day(d);
        let (all, done) = (of.len(), of.iter().filter(|h| self.done(d, &h.id)).count());
        // Each habit is a piece of the ring in its own colour.
        let size = if wide { 132.0 } else { 104.0 };
        let gap = if all > 1 { 0.012 } else { 0.0 };
        let parts = self.parts(d, &of, size, 13.0, gap);
        let full = all > 0 && done == all;
        let middle = column([
            if full { row([icon("check").size(size * 0.3).color("ink")]).align("center") } else { text(done.to_string()).size(size * 0.27).weight(700).align("center") },
        ].into_iter().chain((!full).then(|| small(format!("of {all}")).align("center")))).align("center").width(size).height(size).at(0.0, 0.0);
        let round = layer(size, size, parts.into_iter().chain([middle])).width(size).label(format!("{done} of {all} done"));
        let left = all - done;
        let words = match (left, all) { (_, 0) => "Nothing has to be done".to_owned(), (0, _) => if d == today { "All done for today".into() } else { "All done".into() }, (n, _) if d == today => format!("{n} left today"), (n, _) => format!("{n} not done") };
        let name = if d == today { "Today".to_owned() } else if d == today - 1 { "Yesterday".into() } else { d.weekday_name().to_owned() };
        let turn = |sign: &str, says: &str, on: &str, may: bool| row([icon(sign).size(18.0).color(if may { "ink" } else { "line" })]).align("center").width(36.0).height(36.0).radius(9.0).label(says).key(on).when(may, |p| p.on(on));
        let title = row([
            column([text(name).size(if wide { 28.0 } else { 24.0 }).weight(700), small(format!("{}, {words}", d.short())).wrap()]).gap(2.0).grow(1.0),
            row([turn("back", "The day before", "ago 1", true), turn("chev", "The day after", "ago -1", self.ago > 0)]).gap(2.0),
        ]).gap(8.0);
        // The week that ends with today, or the one around the day.
        let end = today - self.ago / 7 * 7;
        let week = row((0..7).rev().map(|i| {
            let x = end - i;
            let of = self.of_day(x);
            let part = of.iter().filter(|h| self.done(x, &h.id)).count() as f32 / of.len().max(1) as f32;
            let sign = (part >= 1.0).then(|| row([icon("check").size(14.0).color("ink")]).align("center").width(32.0).height(32.0).at(0.0, 0.0));
            let round = layer(32.0, 32.0, self.parts(x, &of, 32.0, 4.5, 0.0).into_iter().chain(sign)).width(32.0);
            column([small(&x.weekday_name()[..1]).align("center").when(x == d, |p| p.color("ink").bold()), round]).across("center").gap(6.0).pads(7.0, 4.0).radius(12.0).grow(1.0)
                .when(x == d, |p| p.fill("wash")).key(format!("w-{x}")).label(format!("{} {}, {} percent done", x.weekday_name(), x.short(), (part * 100.0).round())).on(format!("day {x}"))
        })).gap(2.0);
        if wide { row([round, column([title, week]).gap(12.0).grow(1.0)]).gap(32.0) } else { column([row([round, column([title]).grow(1.0)]).gap(18.0), week]).gap(16.0) }
    }

    fn change(&self, h: &Habit, today: Day, w: f32) -> Piece {
        let line = |name: &str, p: Piece| column([small(name), p]).gap(7.0);
        let step = |sign: &str, says: &str, on: String, may: bool| row([icon(sign).size(16.0).color(if may { "ink" } else { "line" })]).align("center").width(36.0).height(36.0).radius(9.0).border("line").label(says).key(on.clone()).when(may, |p| p.on(on));
        column([
            row([field("name", "Name").on(format!("save {}", h.id)).grow(1.0), button("Save").strong().on(format!("save {}", h.id))]).gap(8.0),
            // Under each other on a phone, so that the days go on in the next line and not past the edge.
            (|kids: [Piece; 2]| if w < 600.0 { column(kids).gap(18.0) } else { row(kids).gap(28.0).across("start") })([
                line("How many days a week", row((1..=7).map(|n| {
                    let on = n == h.week;
                    row([text(if n == 7 { "Every day".to_owned() } else { n.to_string() }).size(14.0).weight(if on { 650 } else { 500 }).color(if on { "paper" } else { "ink" }).align("center")]).align("center").least(36.0).pads(0.0, if n == 7 { 13.0 } else { 14.0 }).radius(9.0).fill(if on { "ink" } else { "paper" })
                        .label(format!("{}{}", if n == 7 { "Every day".into() } else { many(n, "day a week", "days a week") }, if on { ", chosen" } else { "" })).key(format!("wk{n}")).on(format!("week {n} {}", h.id))
                })).gap(4.0).wrap()),
                line("How many times a day", row([
                    step("minus", "Once less", format!("times {} {}", h.times - 1, h.id), h.times > 1), text(h.times.to_string()).size(16.0).weight(650).align("center").width(34.0), step("plus", "Once more", format!("times {} {}", h.times + 1, h.id), h.times < 20),
                ]).gap(4.0)),
            ]),
            line("Colour", row(COLORS.iter().map(|c| row(if *c == h.color { vec![icon("check").size(14.0).color("paper")] } else { Vec::new() }).align("center").width(36.0).height(36.0).radius(18.0).fill(c).label(*c).key(format!("c-{c}")).on(format!("color {c} {}", h.id)))).gap(8.0).wrap()),
            line("Icon", row(ICONS.iter().map(|i| {
                let on = *i == h.icon;
                row([icon(i).size(18.0).color(if on { "paper" } else { "ink" })]).align("center").width(36.0).height(36.0).radius(10.0).fill(if on { h.color.as_str() } else { "paper" }).label(format!("{i}{}", if on { ", chosen" } else { "" })).key(format!("i-{i}")).on(format!("icon {i} {}", h.id))
            })).gap(6.0).wrap()),
            row([small(format!("The most in a row was {}.", self.how_long(self.best(today, h), h))).wrap().grow(1.0), button("Remove").on(format!("remove {}", h.id)), button("Close").on("close")]).gap(8.0).wrap(),
        ]).gap(18.0).pad(18.0).radius(16.0).fill("wash").key(format!("e-{}", h.id))
    }

    /// A square for every day of the last year, as far as there is room, and the numbers beside it.
    fn a_year(&self, app: &App) -> Piece {
        let (today, w) = (app.today(), app.width());
        let one = self.year.as_deref().and_then(|id| self.habit(id));
        let weeks = (((w - 4.0) / 15.0) as i32).clamp(12, 53);
        let begin = today - today.weekday() as i32 - 7 * (weeks - 1);
        let side = ((w - 3.0 * (weeks - 1) as f32) / weeks as f32).min(16.0);
        let step = side + 3.0;
        let mut on = Vec::new();
        for i in 0..=today - begin {
            let d = begin + i;
            let (fill, says) = match one {
                Some(h) => { let n = self.count(d, h); (if n >= h.times { h.color.clone() } else if n > 0 { pale(&h.color, 40) } else { "wash".into() }, if n >= h.times { "done" } else { "not done" }.to_owned()) }
                None => {
                    let n = self.all.iter().filter(|h| self.done(d, &h.id)).count();
                    (if n == 0 { "wash".to_owned() } else { pale("green", 22 + (78 * n / self.all.len().max(1)) as u32) }, format!("{n} done"))
                }
            };
            on.push(column([]).width(side).height(side).radius(3.5).fill(&fill).at((i / 7) as f32 * step, 20.0 + (i % 7) as f32 * step).tip(format!("{} {}, {says}", d.weekday_name(), d.short())));
        }
        // The name of a month stands over its first whole week.
        for i in 0..weeks - 2 {
            let (a, b) = (begin + 7 * i, begin + 7 * (i - 1));
            let room = i > 0 || (begin + 14).parts().1 == a.parts().1;
            if room && (i == 0 || a.parts().1 != b.parts().1) { on.push(small(&a.month_name()[..3]).at(i as f32 * step, 0.0)) }
        }
        let map = layer(step * weeks as f32 - 3.0, 20.0 + step * 7.0 - 3.0, on).width(step * weeks as f32 - 3.0).label("Every day of the last months");
        let chip = |words: &str, on: bool, what: String, color: &str| row([dot(4.0).color(color), text(words).size(13.0).weight(if on { 650 } else { 500 }).lines(1)]).gap(7.0).least(32.0).pads(0.0, 11.0).radius(16.0).fill(if on { "line" } else { "wash" }).label(format!("{words}{}", if on { ", chosen" } else { "" })).key(what.clone()).on(what);
        let chips = row([chip("All", one.is_none(), "year".into(), "green")].into_iter().chain(self.all.iter().map(|h| chip(&h.name, one == Some(h), format!("year {}", h.id), &h.color)))).gap(6.0).wrap();
        let number = |n: String, words: &str, tip: &str| column([text(n).size(24.0).weight(700), small(words).wrap()]).gap(1.0).pads(14.0, 16.0).radius(14.0).fill("wash").width(if w < 600.0 { 130.0 } else { 150.0 }).grow(1.0).when(!tip.is_empty(), |p| p.tip(tip));
        let month = |h: &Habit| self.days.range(today - 29..=today).filter(|d| d.1.contains(&h.id)).count() as i32;
        let numbers = match one {
            Some(h) => [
                number(format!("{}%", self.strength(today, h)), "done lately", "The last weeks count the most, so one missed day takes only a little"),
                number(self.how_long(self.row(today, h), h), "in a row now", ""), number(self.how_long(self.best(today, h), h), "most in a row", ""), number(many(month(h), "time", "times"), "in 30 days", ""),
            ],
            None => {
                let strong = if self.all.is_empty() { 0 } else { self.all.iter().map(|h| self.strength(today, h)).sum::<i32>() / self.all.len() as i32 };
                let whole = |d: Day| { let of = self.of_day(d); !of.is_empty() && of.iter().all(|h| self.done(d, &h.id)) };
                let best = self.all.iter().map(|h| (self.row(today, h), h)).filter(|x| x.1.week == 7).max_by_key(|x| x.0);
                [
                    number(format!("{strong}%"), "done lately", "The last weeks count the most, so one missed day takes only a little"), number(many((0..30).filter(|i| whole(today - *i)).count() as i32, "day", "days"), "everything done, in 30 days", ""),
                    number(many(best.map_or(0, |b| b.0), "day", "days"), "in a row now", ""), number(self.all.iter().map(month).sum::<i32>().to_string(), "times in 30 days", ""),
                ]
            }
        };
        column([title("Your year"), chips, map, row(numbers).gap(10.0).across("stretch").wrap()]).gap(16.0)
    }

    /// In a note there is less room, so each habit is a line with the last days.
    fn line(&self, h: &Habit, today: Day, n: i32, reads: bool) -> Piece {
        let days = (0..n).rev().map(|i| {
            let d = today - i;
            let (had, on) = (self.count(d, h), self.done(d, &h.id));
            row(if on { vec![icon("check").size(14.0).color("paper")] } else if had > 0 { vec![text(had.to_string()).size(13.0).weight(650)] } else { Vec::new() }).align("center").width(32.0).height(32.0).radius(9.0)
                .fill(&if on { h.color.clone() } else if had > 0 { pale(&h.color, 25) } else { "wash".into() }).when(i == 0 && !on, |p| p.border("soft"))
                .label(format!("{}, {}, {}", h.name, if i == 0 { "today".into() } else { d.short() }, if on { "done".into() } else if had > 0 { format!("{had} of {}", h.times) } else { "not done".to_owned() }))
                .tip(format!("{} {}", d.weekday_name(), d.short())).key(format!("t-{}-{d}", h.id)).when(!reads, |p| p.on(format!("tick {d} {}", h.id)))
        });
        let name = row([row([icon(&h.icon).size(16.0).color(&h.color)]).align("center").width(32.0).height(32.0).radius(16.0).fill(&pale(&h.color, 16)), column([text(&h.name).weight(550).lines(1), small(self.under(h, today).1).lines(1)]).grow(1.0)]).gap(10.0).grow(1.0);
        row([name].into_iter().chain(days)).gap(4.0).pads(6.0, 0.0)
    }

    fn block(&self, app: &App) -> Piece {
        let (today, reads) = (app.today(), app.block_reads_only());
        let n = (((app.width() - 210.0) / 36.0) as i32).clamp(3, 14);
        let names = row([text("").grow(1.0)].into_iter().chain((0..n).rev().map(|i| column([small(&(today - i).weekday_name()[..1]).align("center").when(i == 0, |p| p.color("ink").bold())]).width(32.0)))).gap(4.0);
        column([names].into_iter().chain(self.all.iter().map(|h| self.line(h, today, n, reads)))).pads(8.0, 14.0)
    }

    fn begin(&self, app: &App) -> Piece {
        let (block, reads) = (app.block().is_some(), app.block_reads_only());
        let words = column([text("What do you want to do every day?").size(if block { 16.0 } else { 26.0 }).weight(700).wrap(), small("Pick one or two to begin with.").wrap()]).gap(4.0);
        if reads { return words.pad(14.0) }
        let some = row(FIRST.iter().enumerate().map(|(i, f)| {
            let often = if f.4 > 1 { format!("{} times a day", f.4) } else if f.3 < 7 { format!("{} times a week", f.3) } else { "Every day".into() };
            row([row([icon(f.1).size(22.0).color(f.2)]).align("center").width(46.0).height(46.0).radius(23.0).fill(&pale(f.2, 16)), column([text(f.0).size(15.0).weight(600).lines(1), small(often)]).gap(1.0).grow(1.0), icon("plus").size(17.0)])
                .gap(13.0).pads(13.0, 14.0).radius(16.0).fill("wash").width(232.0).grow(1.0).key(format!("first{i}")).label(format!("Add {}", f.0)).on(format!("first {i}"))
        })).gap(10.0).wrap();
        column([words, some, row([button("Something else").on("new")])]).gap(20.0).pad(if block { 14.0 } else { 4.0 })
    }
}

impl Plugin for Habits {
    fn start(app: &mut App) -> Habits {
        let mut h = Habits { all: Vec::new(), days: BTreeMap::new(), counts: BTreeMap::new(), adds: false, open: None, ago: 0, year: None, gone: None };
        h.read(app);
        h
    }

    fn draw(&self, app: &App) -> Piece {
        let (today, block) = (app.today(), app.block().is_some());
        let back = self.gone.as_ref().filter(|_| !block).map(|h| row([text(format!("{} is removed", h.name)).lines(1).grow(1.0), button("Undo").on("back")]).gap(10.0).pads(8.0, 14.0).radius(12.0).fill("wash").key("gone"));
        let new = || row([field("new", "Read for ten minutes").on("add").focus().grow(1.0), button("Add").strong().on("add"), button("Done").on("close")]).gap(8.0);
        if self.all.is_empty() && !(self.adds && !block) { return column(back.into_iter().chain([self.begin(app)])).gap(16.0) }
        if block { return self.block(app) }
        let d = today - self.ago;
        let mut all = vec![];
        if !self.all.is_empty() { all.push(self.head(d, app)) }
        // Two or three beside each other, and what is changed right under its own.
        let (w, gap) = (app.width(), 10.0);
        let across = ((w + gap) / (250.0 + gap)).floor().max(1.0) as usize;
        let least = (w - gap * (across - 1) as f32) / across as f32 - 0.5;
        let mut tiles = Vec::new();
        for some in self.all.chunks(across) {
            let empty = across - some.len();
            tiles.push(row(some.iter().map(|h| self.tile(h, d, least, false)).chain((0..empty).map(|_| column([]).width(least).grow(1.0)))).gap(gap));
            if let Some(h) = some.iter().find(|h| self.open.as_deref() == Some(&h.id)) { tiles.push(self.change(h, today, w)) }
        }
        tiles.extend(back);
        tiles.push(if self.adds { new() } else { row([button("New habit").on("new")]) });
        all.push(column(tiles).gap(gap));
        if !self.all.is_empty() {
            let days = self.days.iter().map(|(d, all)| (d.0, all)).collect::<Vec<_>>();
            all.push(keep("year", (&self.all, days, self.counts.iter().map(|c| (c.0.0, c.1)).collect::<Vec<_>>(), &self.year), || self.a_year(app)));
        }
        column(all).gap(if w < 600.0 { 28.0 } else { 36.0 })
    }

    fn event(&mut self, e: Event, app: &mut App) {
        match e {
            Event::Press(p) => {
                let (what, of) = p.split_once(' ').unwrap_or((p, ""));
                if !matches!(what, "tick" | "day" | "ago" | "year" | "back") { self.gone = None }
                match what {
                    "new" => (self.adds, self.open) = (true, None),
                    "add" => {
                        let name = app.field("new").to_owned();
                        self.add(&name, means(&name), None, 7, 1, app);
                        app.set_field("new", "");
                    }
                    "first" => if let Some(f) = of.parse::<usize>().ok().and_then(|i| FIRST.get(i)) { self.add(f.0, f.1, Some(f.2), f.3, f.4, app) },
                    "close" => (self.adds, self.open) = (false, None),
                    "tick" => if let Some((d, id)) = of.split_once(' ') && let Some(d) = Day::parse(d) { self.press(d, id, app) },
                    "day" => if let Some(d) = Day::parse(of) { self.ago = (app.today() - d).max(0) },
                    "ago" => self.ago = (self.ago + of.parse::<i32>().unwrap_or(0)).clamp(0, 3650),
                    "year" => self.year = Some(of.to_owned()).filter(|o| !o.is_empty()),
                    "open" => {
                        (self.adds, self.open) = (false, Some(of.to_owned()).filter(|_| self.open.as_deref() != Some(of)));
                        if let Some(h) = self.habit(of) { let name = h.name.clone(); app.set_field("name", &name) }
                    }
                    "save" | "color" | "icon" | "week" | "times" => {
                        let (v, id) = if what == "save" { ("", of) } else { of.split_once(' ').unwrap_or_default() };
                        let name = app.field("name").trim().to_owned();
                        if let Some(h) = self.all.iter_mut().find(|h| h.id == id) {
                            if !name.is_empty() { h.name = name }
                            match what {
                                "color" => h.color = v.into(),
                                "icon" => h.icon = v.into(),
                                "week" => h.week = v.parse().unwrap_or(7).clamp(1, 7),
                                "times" => h.times = v.parse().unwrap_or(1).clamp(1, 20),
                                _ => {}
                            }
                            let h = h.clone();
                            self.keep(&h, app);
                        }
                        if what == "save" { self.open = None }
                    }
                    "remove" => {
                        app.save(&format!("habit/{of}"), Json::Null);
                        self.gone = self.habit(of).cloned();
                        self.all.retain(|h| h.id != of);
                        self.open = None;
                        if self.year.as_deref() == Some(of) { self.year = None }
                    }
                    "back" => if let Some(h) = self.gone.take() {
                        self.keep(&h, app);
                        self.all.push(h);
                        self.all.sort_by_key(|h| h.place);
                    },
                    _ => {}
                }
            }
            Event::Command(_) => (self.adds, self.open) = (true, None),
            Event::Changed => self.read(app),
            _ => {}
        }
    }
}

sandstone::plugin!(Habits, "../plugin.json");

#[cfg(test)]
mod tests {
    use super::*;
    use sandstone::testing::Test;

    fn with(names: &[&str]) -> Test<Habits> {
        let mut t = Test::<Habits>::new();
        t.press("new");
        for n in names {
            t.write("new", n);
            t.press("add");
        }
        t.press("close");
        t
    }

    fn id(t: &mut Test<Habits>, name: &str) -> String {
        t.draw();
        (0..9).flat_map(|n| [format!("{:x}{n}", 20_815 * 86_400 + 9 * 3600)]).find(|k| t.load(&format!("habit/{k}")).get("name").str() == name).unwrap()
    }

    #[test]
    fn habits_are_added_and_ticked() {
        let mut t = with(&["Read", "Walk", " "]);
        assert!(t.says("Read") && t.says("2 left today"));
        let read = id(&mut t, "Read");
        assert_eq!(t.load(&format!("habit/{read}")).get("icon").str(), "book", "the icon comes from the name");
        t.press(&format!("tick 2026-12-28 {read}"));
        assert!(t.says("1 left today") && t.says("1 day"));
        t.press("ago 1");
        assert!(t.says("Yesterday"));
        t.press(&format!("tick 2026-12-27 {read}"));
        t.press("day 2026-12-28");
        assert!(t.says("2 days in a row"));
        t.press(&format!("tick 2026-12-28 {read}"));
        assert!(t.says("1 day"), "yesterday still counts until today is over");
        t.press("ago 1");
        t.press(&format!("tick 2026-12-27 {read}"));
        assert_eq!(t.load("day/2026-12-27"), Json::Null, "a day without any isn't kept");
    }

    #[test]
    fn one_is_changed_removed_and_brought_back() {
        let mut t = with(&["Read"]);
        let read = id(&mut t, "Read");
        t.press(&format!("open {read}"));
        t.write("name", "Read a book");
        t.press(&format!("color pink {read}"));
        t.press(&format!("icon moon {read}"));
        t.press(&format!("save {read}"));
        let h = t.load(&format!("habit/{read}"));
        assert!(t.says("Read a book") && h.get("color").str() == "pink" && h.get("icon").str() == "moon");
        t.press(&format!("open {read}"));
        t.press(&format!("remove {read}"));
        assert!(t.says("What do you want to do every day?") && t.says("Read a book is removed"));
        t.press("back");
        assert!(t.says("1 left today") && !t.says("is removed"));
    }

    #[test]
    fn some_take_a_few_times_a_day() {
        let mut t = Test::<Habits>::new();
        t.press("first 0");
        let water = id(&mut t, "Drink water");
        let one = format!("tick 2026-12-28 {water}");
        for _ in 0..3 { t.press(&one) }
        assert!(t.says("3 of 8") && t.says("1 left today"));
        assert_eq!(t.load("count/2026-12-28").get(&water).num(), 3.0);
        for _ in 0..5 { t.press(&one) }
        assert!(t.says("All done for today"));
        assert_eq!((t.load("count/2026-12-28"), t.load("day/2026-12-28").list().len()), (Json::Null, 1));
        t.press(&one);
        assert!(t.says("0 of 8"), "one more begins again");
    }

    #[test]
    fn some_are_for_a_few_days_a_week() {
        let mut t = Test::<Habits>::new();
        t.press("first 2");
        let gym = id(&mut t, "Move");
        // It is Monday, and there are six more days for three times.
        assert!(t.says("0 of 3 this week") && t.says("Nothing has to be done"), "{}", t.words());
        for d in ["2026-12-21", "2026-12-23", "2026-12-27", "2026-12-14", "2026-12-16", "2026-12-18"] { t.kept(&format!("day/{d}"), vec![gym.clone()]) }
        t.changed();
        assert!(t.says("2 weeks in a row"), "this week isn't over yet: {}", t.words());
        // On Saturday there are two days left for three times.
        t.day(Day::new(2027, 1, 2));
        assert!(t.says("1 left today"));
    }

    #[test]
    fn a_missed_day_doesnt_take_it_all() {
        let mut t = with(&["Read"]);
        let read = id(&mut t, "Read");
        let today = Day::new(2026, 12, 28);
        for i in 1..60 { if i != 5 { t.kept(&format!("day/{}", today - i), vec![read.clone()]) } }
        t.changed();
        t.press(&format!("year {read}"));
        assert!(t.says("4 days") && t.says("54 days") && t.says("28 times"), "{}", t.words());
        let n: i32 = t.words().lines().find_map(|l| l.strip_suffix('%').and_then(|n| n.parse().ok())).unwrap();
        assert!((85..100).contains(&n), "{n}");
    }

    #[test]
    fn it_fits_a_phone_and_a_note() {
        let mut t = with(&["Read"]);
        t.width(330.0);
        assert!(t.says("Read") && t.says("Your year"));
        t.block("");
        assert!(t.says("Read") && !t.says("New habit"));
    }
}
