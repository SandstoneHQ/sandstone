//! Focus: a timer for one thing, with a break after it, and where the time went. It says when the time is over with a
//! reminder, also when Sandstone is closed.
//!
//! The one that is running is kept under `now`, the minutes of a day under `day/2026-12-28`, and what they went to under
//! `log/2026-12-28`.

use std::collections::BTreeMap;

use sandstone::*;

const LENGTHS: [i64; 4] = [15, 25, 45, 60];
/// So many rounds, and then a long break.
const ROUNDS: usize = 4;
/// What somebody works on gets one of these, in the order it came. The rest share one.
const COLORS: [&str; 7] = ["orange", "blue", "aqua", "yellow", "pink", "green", "violet"];
const REST: &str = "soft 45%";

#[derive(Clone, Debug, PartialEq)]
struct Now {
    from: i64,
    minutes: i64,
    /// What somebody works on.
    on: String,
    /// It is a break.
    rest: bool,
    /// It stands still, with so many seconds left.
    held: Option<i64>,
}

impl Now {
    fn ends(&self) -> i64 {
        self.from + self.minutes * 60
    }

    fn left(&self, at: i64) -> i64 {
        self.held.unwrap_or(self.ends() - at).clamp(0, self.minutes * 60)
    }
}

/// One that is done: what it went to, the minute of the day it began, and how long it was.
#[derive(Clone, Debug, Hash, PartialEq)]
struct Did {
    on: String,
    at: i64,
    long: i64,
    whole: bool,
}

pub struct Focus {
    length: i64,
    now: Option<Now>,
    days: BTreeMap<Day, i64>,
    log: BTreeMap<Day, Vec<Did>>,
    /// Minutes on a day that somebody wants to reach.
    goal: i64,
    /// Without them, a round ends and nothing begins by itself.
    breaks: bool,
    /// What is over, and nobody has seen yet.
    over: Option<Now>,
    /// The one that was just taken out, so that it can come back.
    gone: Option<(Day, Did)>,
}

fn long(minutes: i64) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

fn clock(minute: i64) -> String {
    format!("{:02}:{:02}", minute / 60 % 24, minute % 60)
}

impl Focus {
    fn read(&mut self, app: &App) {
        let l = app.load("length").num() as i64;
        self.length = if LENGTHS.contains(&l) { l } else { 25 };
        let g = app.load("goal").num() as i64;
        self.goal = if (30..=720).contains(&g) { g } else { 120 };
        self.breaks = app.load("breaks") != Json::Bool(false);
        let n = app.load("now");
        self.now = n.there().then(|| Now { from: n.get("from").num() as i64, minutes: n.get("minutes").num() as i64, on: n.get("on").str().into(), rest: n.get("rest").is(), held: n.get("held").there().then(|| n.get("held").num() as i64) });
        self.days = app.keys("day/").iter().filter_map(|k| Some((Day::parse(&k["day/".len()..])?, app.load(k).num() as i64))).collect();
        self.log = app.keys("log/").iter().filter_map(|k| Some((Day::parse(&k["log/".len()..])?, app.load(k).list().iter().map(|d| Did { on: d.get("on").str().into(), at: d.get("at").num() as i64, long: d.get("long").num() as i64, whole: d.get("whole").is() }).collect()))).collect();
    }

    fn on(&self, d: Day) -> i64 {
        self.days.get(&d).copied().unwrap_or(0)
    }

    fn rounds(&self, d: Day) -> usize {
        self.log.get(&d).map_or(0, |l| l.iter().filter(|x| x.whole).count())
    }

    /// How long the break after so many rounds is.
    fn rest(length: i64, rounds: usize) -> i64 {
        match (rounds > 0 && rounds.is_multiple_of(ROUNDS), length > 30) { (false, false) => 5, (false, true) => 10, (true, false) => 15, (true, true) => 25 }
    }

    fn save_day(&mut self, d: Day, more: i64, app: &mut App) {
        let all = (self.on(d) + more).max(0);
        if all == 0 { self.days.remove(&d); } else { self.days.insert(d, all); }
        app.save(&format!("day/{d}"), if all == 0 { Json::Null } else { (all as f64).into() });
        let l = self.log.get(&d).filter(|l| !l.is_empty());
        app.save(&format!("log/{d}"), l.map_or(Json::Null, |l| Json::List(l.iter().map(|x| Json::map().with("on", &x.on).with("at", x.at as f64).with("long", x.long as f64).with("whole", x.whole)).collect())));
    }

    fn save_now(&self, app: &mut App) {
        app.save("now", self.now.as_ref().map_or(Json::Null, |n| {
            let m = Json::map().with("from", n.from as f64).with("minutes", n.minutes as f64).with("on", &n.on).with("rest", n.rest);
            if let Some(h) = n.held { m.with("held", h as f64) } else { m }
        }));
    }

    /// Says it when the time is over, and when the break after it is.
    fn remind(&self, app: &mut App) {
        let Some(n) = self.now.as_ref().filter(|n| n.held.is_none()) else {
            for id in ["over", "back"] { let _ = app.forget(id); }
            return;
        };
        // A reminder is on a whole minute, so it comes a little late and never early.
        let at = |ends: i64| { let m = i64::from(app.minute()) + (ends - app.seconds() + 59) / 60 + 1; (app.today() + (m / 1440) as i32, (m % 1440) as u32) };
        let back = if n.on.is_empty() { "The break is over".to_owned() } else { format!("The break is over. Back to {}", n.on) };
        let (over, then) = (at(n.ends()), at(n.ends() + Self::rest(n.minutes, self.rounds(app.today()) + 1) * 60));
        if n.rest {
            let _ = app.remind("back", over.0, over.1, &back);
            let _ = app.forget("over");
            return;
        }
        let _ = app.remind("over", over.0, over.1, &if n.on.is_empty() { "Time for a break".to_owned() } else { format!("Time for a break from {}", n.on) });
        if self.breaks { let _ = app.remind("back", then.0, then.1, &back); } else { let _ = app.forget("back"); }
    }

    fn begin(&mut self, app: &mut App) {
        if self.now.is_some() { return }
        self.now = Some(Now { from: app.seconds(), minutes: self.length, on: app.field("on").trim().to_owned(), rest: false, held: None });
        (self.over, self.gone) = (None, None);
        self.save_now(app);
        self.remind(app);
        app.again_in(1);
    }

    /// Counts what was done, up to what was planned.
    fn end(&mut self, app: &mut App, over: bool) {
        let Some(n) = self.now.take() else { return };
        self.gone = None;
        if !n.rest {
            let done = (n.minutes * 60 - n.left(app.seconds())) / 60;
            // What was over last night belongs to that day.
            let ends = if over { n.ends() } else { app.seconds() };
            let ago = (app.seconds() - ends) / 60 - i64::from(app.minute());
            let day = app.today() - if ago > 0 { ((ago + 1439) / 1440) as i32 } else { 0 };
            let at = (i64::from(app.minute()) - (app.seconds() - ends) / 60 - done).rem_euclid(1440);
            if done > 0 {
                self.log.entry(day).or_default().push(Did { on: n.on.clone(), at, long: done, whole: over });
                self.save_day(day, done, app);
            }
            // The break has begun when the time was over, also when nobody was here.
            if over && self.breaks { self.now = Some(Now { from: n.ends(), minutes: Self::rest(n.minutes, self.rounds(day)), on: n.on.clone(), rest: true, held: None }) }
        }
        self.over = over.then_some(n);
        self.save_now(app);
        if self.now.is_none() && !over { self.remind(app) }
    }

    fn look(&mut self, app: &mut App) {
        // After a round there can be a break that is over as well.
        for _ in 0..2 { if self.now.as_ref().is_some_and(|n| n.held.is_none() && app.seconds() >= n.ends()) { self.end(app, true) } }
        if self.now.as_ref().is_some_and(|n| n.held.is_none()) { app.again_in(1) }
    }

    /// What was worked on, the newest first, and the colour each has.
    fn topics(&self) -> Vec<(String, &'static str)> {
        let mut all: Vec<(String, &'static str)> = Vec::new();
        for d in self.log.values().flatten().filter(|d| !d.on.is_empty()) {
            if !all.iter().any(|a| a.0 == d.on) { all.push((d.on.clone(), COLORS.get(all.len()).copied().unwrap_or(REST))) }
        }
        all
    }

    fn color(&self, all: &[(String, &'static str)], on: &str) -> &'static str {
        all.iter().find(|a| a.0 == on).map_or(REST, |a| a.1)
    }

    // What the page is made of.

    /// A dial like the one of a kitchen clock: sixty marks, and those that are left are lit.
    fn dial(&self, app: &App, size: f32) -> Piece {
        let (left, part) = match &self.now {
            Some(n) => { let left = n.left(app.seconds()); (left, left as f32 / (n.minutes * 60).max(1) as f32) }
            None => (self.length * 60, 1.0),
        };
        let words = format!("{}:{:02}", left / 60, left % 60);
        let color = match &self.now { Some(n) if n.rest => "green", _ => "orange" };
        let (lit, c) = ((part * 60.0).ceil() as usize, size / 2.0);
        // They go out one by one, the way the hand goes.
        let marks = keep(&format!("marks{size}"), (lit, color), || layer(size, size, (0..60).map(|i| {
            let a = i as f32 * std::f32::consts::TAU / 60.0;
            let (x, y) = (a.sin(), -a.cos());
            let (out, inner) = (c - 3.0, c - if i % 5 == 0 { size * 0.095 } else { size * 0.07 });
            line([(c + x * inner, c + y * inner), (c + x * out, c + y * out)]).set("thick", if i % 5 == 0 { 4.5 } else { 3.0 }).color(if i >= 60 - lit { color } else { "line" }).at(0.0, 0.0)
        })).width(size).at(0.0, 0.0));
        let under = match &self.now {
            Some(n) if n.held.is_some() => "paused".to_owned(),
            Some(n) if n.rest => if n.minutes > 10 { "a long break".into() } else { "a break".into() },
            Some(n) if !n.on.is_empty() => n.on.clone(),
            Some(_) => "left".into(),
            None => match &self.over { Some(o) if o.rest => "the break is over", Some(_) => "Well done", None => "ready" }.into(),
        };
        // The rounds until a long break.
        let round = self.rounds(app.today());
        let full = if round > 0 && round.is_multiple_of(ROUNDS) && self.now.as_ref().is_some_and(|n| n.rest) { ROUNDS } else { round % ROUNDS };
        let dots = row((0..ROUNDS).map(|i| dot(4.0).color(if i < full { "orange" } else if i == full && self.now.as_ref().is_some_and(|n| !n.rest) { "orange 45%" } else { "line" }))).gap(6.0).align("center").label(format!("{full} of {ROUNDS} rounds until a long break"));
        layer(size, size, [
            marks,
            column([text(words.clone()).size(size * 0.225).weight(700).label(format!("{words} left")), small(under).lines(1), dots.pads(size * 0.035, 0.0)]).across("center").align("center").gap(1.0).width(size * 0.7).height(size).at(size * 0.15, size * 0.02),
        ]).width(size).key("clock")
    }

    fn buttons(&self) -> Piece {
        let all = match &self.now {
            Some(n) => vec![
                if n.held.is_some() { button("Go on").strong().on("hold") } else { button("Pause").on("hold") },
                button("5 more minutes").on("more"),
                button(if n.rest { "Skip" } else { "Stop" }).on("stop"),
            ],
            None => vec![button(if self.over.as_ref().is_some_and(|o| o.rest) { "Next round" } else { "Start" }).strong().on("start")],
        };
        row(all).gap(8.0).wrap().align("center")
    }

    fn lengths(&self) -> Piece {
        row(LENGTHS.iter().map(|l| {
            let on = *l == self.length;
            row([text(format!("{l} min")).size(13.0).weight(if on { 650 } else { 500 }).color(if on { "paper" } else { "ink" })]).least(34.0).pads(0.0, 11.0).radius(17.0).fill(if on { "ink" } else { "wash" }).label(format!("{l} minutes{}", if on { ", chosen" } else { "" })).key(format!("l{l}")).on(format!("length {l}"))
        })).gap(4.0).wrap().align("center")
    }

    /// How far today is, with what somebody wants to reach.
    fn today(&self, today: Day) -> Piece {
        let (had, w) = (self.on(today), self.on(today) as f32 / self.goal as f32);
        let there = had >= self.goal;
        let step = |sign: &str, says: &str, on: &str, may: bool| row([icon(sign).size(15.0).color(if may { "ink" } else { "line" })]).align("center").width(34.0).height(34.0).radius(9.0).label(says).key(on).when(may, |p| p.on(on));
        column([
            row([
                column([text(long(had)).size(28.0).weight(700), small(if there { format!("You reached your {} today", long(self.goal)) } else { format!("today, of {}", long(self.goal)) })]).gap(1.0).grow(1.0),
                step("minus", "A lower goal", "goal -30", self.goal > 30), step("plus", "A higher goal", "goal 30", self.goal < 720),
            ]).gap(2.0),
            row([row([]).height(10.0).radius(5.0).fill(if there { "green" } else { "orange" }).set("w", format!("{}%", (w.clamp(0.0, 1.0) * 100.0).round()))]).height(10.0).radius(5.0).fill("line").label(format!("{} percent of the goal", (w * 100.0).round())),
        ]).gap(14.0).pad(18.0).radius(16.0).fill("wash")
    }

    /// Two weeks, where each day is as high as it was long, in the colours of what it went to.
    fn weeks(&self, today: Day, all: &[(String, &'static str)]) -> Piece {
        let high = 132.0;
        let most = (0..14).map(|i| self.on(today - i)).max().unwrap_or(0).max(self.goal).max(1) as f32;
        let days = (0..14).rev().map(|i| {
            let d = today - i;
            let had = self.on(d);
            let mut of: BTreeMap<&str, i64> = BTreeMap::new();
            for x in self.log.get(&d).into_iter().flatten() { *of.entry(self.color(all, &x.on)).or_default() += x.long }
            let known: i64 = of.values().sum();
            if had > known { *of.entry(REST).or_default() += had - known }
            // In the same order every day.
            let parts = COLORS.iter().rev().chain([&REST]).filter_map(|c| of.get(c).map(|n| (*c, *n))).collect::<Vec<_>>();
            let parts = parts.into_iter().map(|(c, n)| row([]).height((n as f32 / most * high).max(3.0)).radius(4.0).fill(c));
            column([
                column(parts).gap(2.0).align("end").height(high + 12.0).tip(format!("{} {}, {}", d.weekday_name(), d.short(), long(had))).label(format!("{} {}, {}", d.weekday_name(), d.short(), long(had))),
                small(&d.weekday_name()[..1]).align("center").when(i == 0, |p| p.color("ink").bold()),
            ]).gap(6.0).grow(1.0).width(10.0)
        });
        let week: i64 = (0..7).map(|i| self.on(today - i)).sum();
        let before: i64 = (7..14).map(|i| self.on(today - i)).sum();
        let than = match week - before { _ if before == 0 => String::new(), 0 => ", the same as the week before".into(), n if n > 0 => format!(", {} more than the week before", long(n)), n => format!(", {} less than the week before", long(-n)) };
        column([title("Last 14 days"), small(format!("{} in the last seven days{than}", long(week))).wrap(), row(days).gap(6.0)]).gap(4.0)
    }

    /// Where the time of seven days went.
    fn went(&self, today: Day, all: &[(String, &'static str)]) -> Option<Piece> {
        let mut of: BTreeMap<&str, i64> = BTreeMap::new();
        for x in self.log.range(today - 6..=today).flat_map(|d| d.1) { *of.entry(&x.on).or_default() += x.long }
        let mut of: Vec<(&str, i64)> = of.into_iter().collect();
        of.sort_by_key(|x| -x.1);
        let most = of.first()?.1 as f32;
        Some(column([title("Time for each, last 7 days")].into_iter().chain(of.iter().take(6).map(|(on, n)| {
            let part = (*n as f32 / most * 100.0).round();
            column([
                row([text(if on.is_empty() { "Without a name" } else { on }).weight(550).lines(1).grow(1.0), small(long(*n))]).gap(10.0),
                row([row([]).height(8.0).radius(4.0).fill(self.color(all, on)).set("w", format!("{part}%"))]).height(8.0),
            ]).gap(5.0)
        }))).gap(13.0))
    }

    fn list(&self, today: Day, all: &[(String, &'static str)]) -> Option<Piece> {
        let l = self.log.get(&today).filter(|l| !l.is_empty());
        let back = self.gone.as_ref().map(|_| row([text("Removed").grow(1.0), button("Undo").on("back")]).gap(10.0).pads(6.0, 0.0).key("gone"));
        if l.is_none() && back.is_none() { return None }
        let lines = l.into_iter().flat_map(|l| l.iter().enumerate().rev()).map(|(i, x)| {
            let name = if x.on.is_empty() { "Without a name" } else { &x.on };
            row([
                row([]).width(5.0).height(34.0).radius(2.5).fill(self.color(all, &x.on)),
                column([text(name).weight(550).lines(1), small(format!("{} to {}", clock(x.at), clock(x.at + x.long)))]).grow(1.0), text(long(x.long)).size(14.0).weight(600),
                row([icon("x").size(15.0)]).align("center").width(34.0).height(34.0).radius(9.0).label(format!("Remove {name}, {}", clock(x.at))).key(format!("out{i}")).on(format!("out {i}")),
            ]).gap(12.0).pads(5.0, 0.0)
        });
        Some(column([title("Today")].into_iter().chain(back).chain(lines)).gap(5.0))
    }
}

impl Plugin for Focus {
    fn start(app: &mut App) -> Focus {
        let mut f = Focus { length: 25, now: None, days: BTreeMap::new(), log: BTreeMap::new(), goal: 120, breaks: true, over: None, gone: None };
        f.read(app);
        f.look(app);
        f
    }

    fn draw(&self, app: &App) -> Piece {
        let (today, block, w) = (app.today(), app.block().is_some(), app.width());
        let wide = w >= 660.0 && !block;
        let topics = self.topics();
        let mut mine = vec![self.dial(app, if block { 196.0 } else if wide { 300.0 } else { w.min(270.0) })];
        if self.now.is_none() {
            mine.push(self.lengths());
            if !block {
                mine.push(field("on", "What are you working on?").on("start").width(w.min(300.0)));
                // What it was the last times is a press away.
                let mut last: Vec<&str> = Vec::new();
                for x in self.log.values().rev().flat_map(|l| l.iter().rev()) { if !x.on.is_empty() && !last.contains(&x.on.as_str()) { last.push(&x.on) } }
                if !last.is_empty() {
                    mine.push(row(last.iter().take(4).map(|on| row([dot(4.0).color(self.color(&topics, on)), text(*on).size(13.0).weight(500).lines(1)]).gap(7.0).least(32.0).pads(0.0, 11.0).radius(16.0).fill("wash").key(format!("on {on}")).label(format!("Work on {on}")).on(format!("on {on}")))).gap(6.0).wrap().align("center").width(w.min(320.0)));
                }
            }
        }
        mine.push(self.buttons());
        if let Some(n) = self.now.as_ref().filter(|n| n.held.is_none() && !block) {
            let ends = i64::from(app.minute()) + (n.ends() - app.seconds() + 59) / 60;
            mine.push(small(format!("Until {}{}", clock(ends), if n.rest { "" } else if self.breaks { ", then a break" } else { "" })).align("center"));
        }
        if !block && self.now.is_none() { mine.push(column([pick("A break after each round", self.breaks).on("breaks")]).width(212.0)) }
        let mine = column(mine).across("center").gap(18.0);
        if block { return column([mine, small(format!("{} today, of {}", long(self.on(today)), long(self.goal)))]).across("center").gap(14.0).pads(18.0, 14.0) }
        let past = keep("past", (self.days.iter().map(|d| (d.0.0, d.1)).collect::<Vec<_>>(), self.log.iter().map(|d| (d.0.0, d.1)).collect::<Vec<_>>(), self.goal, &self.gone.as_ref().map(|g| &g.1)), || {
            column([Some(self.today(today)), Some(self.weeks(today, &topics)), self.list(today, &topics), self.went(today, &topics)].into_iter().flatten()).gap(32.0).grow(if wide { 1.0 } else { 0.0 })
        });
        if wide { row([column([mine]).width(320.0), column([past]).grow(1.0)]).gap(48.0).across("start") } else { column([mine, past]).gap(36.0) }
    }

    fn event(&mut self, e: Event, app: &mut App) {
        match e {
            Event::Press("start") | Event::Command(_) => {
                if self.now.as_ref().is_some_and(|n| n.rest) { self.end(app, false) }
                self.begin(app);
            }
            Event::Press("stop") => self.end(app, false),
            Event::Press("hold") => {
                let at = app.seconds();
                let Some(n) = &mut self.now else { return };
                match n.held.take() { Some(left) => n.from = at - (n.minutes * 60 - left), None => n.held = Some(n.left(at)) }
                self.save_now(app);
                self.remind(app);
                self.look(app);
            }
            Event::Press("more") => {
                let Some(n) = &mut self.now else { return };
                n.minutes += 5;
                if let Some(h) = &mut n.held { *h += 300 }
                self.save_now(app);
                self.remind(app);
            }
            Event::Press("breaks") => {
                self.breaks = !self.breaks;
                app.save("breaks", self.breaks);
            }
            Event::Press("back") => if let Some((d, x)) = self.gone.take() {
                let more = x.long;
                let l = self.log.entry(d).or_default();
                l.push(x);
                l.sort_by_key(|x| x.at);
                self.save_day(d, more, app);
            },
            Event::Press(p) => {
                let (what, of) = p.split_once(' ').unwrap_or((p, ""));
                match what {
                    "length" => if let Ok(l) = of.parse() {
                        (self.length, self.over) = (l, None);
                        app.save("length", l as f64);
                    },
                    "goal" => {
                        self.goal = (self.goal + of.parse::<i64>().unwrap_or(0)).clamp(30, 720);
                        app.save("goal", self.goal as f64);
                    }
                    "on" => app.set_field("on", of),
                    "out" => {
                        let d = app.today();
                        let Some(l) = self.log.get_mut(&d) else { return };
                        let Some(i) = of.parse::<usize>().ok().filter(|i| *i < l.len()) else { return };
                        let x = l.remove(i);
                        self.save_day(d, -x.long, app);
                        self.gone = Some((d, x));
                    }
                    _ => {}
                }
            }
            Event::Changed | Event::Open => {
                self.read(app);
                self.look(app);
            }
            Event::Time => self.look(app),
            _ => {}
        }
    }
}

sandstone::plugin!(Focus, "../plugin.json");

#[cfg(test)]
mod tests {
    use super::*;
    use sandstone::testing::Test;

    #[test]
    fn a_time_runs_and_is_counted() {
        let mut t = Test::<Focus>::new();
        assert!(t.says("25:00"));
        t.press("length 45");
        t.write("on", "Chapter two");
        t.press("start");
        assert!(t.says("45:00") && t.says("Chapter two") && t.says("Until 09:45, then a break"), "{}", t.words());
        let r = t.did("remind");
        assert_eq!((r[0].get("at").str(), r[0].get("text").str()), ("2026-12-28 09:46", "Time for a break from Chapter two"));
        assert_eq!((r[1].get("at").str(), r[1].get("text").str()), ("2026-12-28 09:56", "The break is over. Back to Chapter two"));
        t.minute(9 * 60 + 20);
        t.time();
        assert!(t.says("25:00"));
        t.minute(9 * 60 + 50);
        t.time();
        assert!(t.says("a break") && t.says("5:00") && t.says("45 min") && t.says("09:00 to 09:45"), "the break began when the time was over: {}", t.words());
        t.minute(9 * 60 + 56);
        t.time();
        assert!(t.says("Next round") && t.says("the break is over") && t.load("now") == Json::Null, "{}", t.words());
    }

    #[test]
    fn after_four_rounds_the_break_is_long() {
        let mut t = Test::<Focus>::new();
        for i in 0..4 {
            t.minute(9 * 60 + i * 40);
            t.time();
            t.press("start");
            t.minute(9 * 60 + i * 40 + 25);
            t.time();
            assert_eq!(t.says("a long break"), i == 3, "{}", t.words());
        }
        assert!(t.says("15:00") && t.says("1 h 40 min"));
        t.press("stop");
        assert!(t.says("25:00") && t.says("1 h 40 min"), "a break isn't work");
    }

    #[test]
    fn a_pause_takes_no_time_and_more_can_be_had() {
        let mut t = Test::<Focus>::new();
        t.press("start");
        t.minute(9 * 60 + 10);
        t.press("hold");
        assert!(t.says("paused") && t.says("15:00"));
        assert_eq!(t.did("forget").len(), 2, "nobody is told while it stands still");
        t.minute(10 * 60);
        t.again();
        assert!(t.says("15:00"));
        t.press("more");
        assert!(t.says("20:00"));
        t.press("hold");
        t.minute(10 * 60 + 5);
        t.press("stop");
        assert!(t.says("15 min"), "{}", t.words());
    }

    #[test]
    fn without_breaks_it_waits() {
        let mut t = Test::<Focus>::new();
        t.press("breaks");
        t.press("start");
        t.minute(9 * 60 + 30);
        t.time();
        assert!(t.says("Well done") && t.says("Start") && t.load("now") == Json::Null);
        assert_eq!(t.did("remind").len(), 1);
    }

    #[test]
    fn one_is_taken_out_and_brought_back() {
        let mut t = Test::<Focus>::new();
        t.write("on", "Emails");
        t.press("start");
        t.minute(9 * 60 + 10);
        t.press("stop");
        assert!(t.says("09:00 to 09:10") && t.says("Time for each, last 7 days"));
        t.press("on Emails");
        t.press("out 0");
        assert!(t.says("Removed") && !t.says("09:00 to 09:10") && t.load("day/2026-12-28") == Json::Null);
        t.press("back");
        assert!(t.says("09:00 to 09:10") && t.load("day/2026-12-28").num() == 10.0);
    }

    #[test]
    fn it_goes_on_while_sandstone_is_closed() {
        let mut t = Test::<Focus>::new();
        t.minute(23 * 60 + 30);
        t.press("start");
        t.day(Day::new(2026, 12, 29));
        t.minute(8 * 60);
        t.again();
        assert!(t.says("Next round") && t.says("0 min") && t.says("25 min in the last seven days"), "{}", t.words());
        assert_eq!(t.load("day/2026-12-28").num(), 25.0);
        assert_eq!(t.load("log/2026-12-28").at(0).get("at").num(), 23.0 * 60.0 + 30.0);
    }

    #[test]
    fn it_works_without_reminders() {
        let mut t = Test::<Focus>::new();
        t.not_allowed("remind");
        t.press("start");
        assert!(t.says("left"));
    }
}
