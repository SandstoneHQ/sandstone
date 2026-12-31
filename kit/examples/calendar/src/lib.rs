//! Calendar, the app in Sandstone: every note and task that has a day, a month or a week at a time. There is one, with a colour for each
//! folder, because separate ones would hide that two things are on the same day. How a month looks, and dragging, ticking and
//! opening what is in it, comes from the kit. This says which month it is, what is on its days, and what is hidden.

use std::collections::BTreeSet;
use std::rc::Rc;

use sandstone::*;

#[derive(Default)]
pub struct Calendar {
    /// How many months it is from this one, or how many weeks.
    by: i32,
    /// The week with its hours, and not the month.
    week: bool,
    /// Notes and tasks of three of them, so that the next one is there at once, and what is on in other calendars.
    dated: Rc<Vec<Dated>>,
    events: Rc<Vec<Dated>>,
    /// The days that these are about.
    has: (Day, Day),
    /// The same from today on, as far as there has to be something to show.
    next: Rc<Vec<Dated>>,
    next_events: Rc<Vec<Dated>>,
    /// Which of `FAR` that was.
    far: usize,
    places: Rc<Vec<Place>>,
    /// Folders and Inboxes that aren't shown, and whether tasks aren't.
    hidden: BTreeSet<String>,
    no_tasks: bool,
    /// Another number each time that something of these is different.
    turn: u32,
    /// Why there is nothing.
    no: String,
    /// It has just begun, and has read them.
    fresh: bool,
}

/// How many days ahead it looks for what is coming up, and how many things are enough.
const FAR: [i32; 3] = [14, 90, 36_500];
const ENOUGH: usize = 20;
/// What other calendars have is only looked at so far ahead.
const SOON: i32 = 45;

/// The first day of the month that is so many after the one with `day` in it.
fn first(day: Day, by: i32) -> Day {
    let (y, m, _) = day.parts();
    let all = y * 12 + m as i32 - 1 + by;
    Day::new(all.div_euclid(12), all.rem_euclid(12) as u32 + 1, 1)
}

/// The days that are drawn for a month: some of the ones before and after it are there too.
fn drawn(first_day: Day) -> (Day, Day) {
    let from = first_day - first_day.weekday() as i32;
    (from, from + 41)
}

/// What is on the page: a month by its first day, or a week by its Monday.
fn shown(today: Day, by: i32, week: bool) -> Day {
    if week { today - today.weekday() as i32 + 7 * by } else { first(today, by) }
}

/// The days that are drawn for it.
fn days(on: Day, week: bool) -> (Day, Day) {
    if week { (on, on + 6) } else { drawn(on) }
}

/// Keeps the new list, and says whether it is another one.
fn put<T>(old: &mut Rc<T>, new: Rc<T>) -> bool {
    let same = Rc::ptr_eq(old, &new);
    *old = new;
    !same
}

impl Calendar {
    /// Whether a line of notes or tasks is shown. A page that is of one folder has all that is in it.
    fn shows(&self, d: &Dated, app: &App) -> bool {
        !(d.tasks && self.no_tasks) && (!app.folder().is_empty() || !self.hidden.contains(&d.place))
    }

    fn on(&self, by: i32, app: &App) -> (Day, Day) {
        days(shown(app.today(), by, self.week), self.week)
    }

    /// The month or the week on the page, and so many on both sides of it.
    fn read_days(&mut self, around: i32, app: &App) -> Answer<()> {
        let (from, to) = (self.on(self.by - around, app).0, self.on(self.by + around, app).1);
        let mut new = put(&mut self.dated, app.dated(from, to, app.folder())?);
        // A folder has only its own notes.
        let events = if app.folder().is_empty() { app.events_in(from, to).unwrap_or_default() } else { Rc::default() };
        new |= put(&mut self.events, events);
        self.has = (from, to);
        self.turn += u32::from(new);
        Ok(())
    }

    fn read_next(&mut self, app: &App) -> Answer<()> {
        let today = app.today();
        let events = if app.folder().is_empty() { app.events_in(today, today + SOON).unwrap_or_default() } else { Rc::default() };
        let mut new = put(&mut self.next_events, events);
        for far in self.far..FAR.len() {
            self.far = far;
            let to = today + FAR[far];
            new |= put(&mut self.next, app.dated(today, to, app.folder())?);
            let there = self.next.iter().filter(|d| self.shows(d, app)).chain(self.next_events.iter().filter(|e| e.day <= to));
            if there.flat_map(Dated::ids).filter(|id| !id.starts_with('a')).take(ENOUGH).count() == ENOUGH { break }
        }
        self.turn += u32::from(new);
        Ok(())
    }

    fn read(&mut self, around: i32, app: &App) {
        let hidden = app.keys("hidden/").iter().filter_map(|k| k.strip_prefix("hidden/")).map(str::to_owned).collect();
        let no_tasks = matches!(app.load("tasks"), Json::Bool(false));
        if (&hidden, no_tasks) != (&self.hidden, self.no_tasks) {
            (self.hidden, self.no_tasks) = (hidden, no_tasks);
            self.turn += 1;
        }
        let all = self.read_days(around, app).and_then(|()| self.read_next(app)).and_then(|()| app.places());
        self.no = match all {
            Ok(p) => { self.places = p; String::new() }
            Err(why) => why,
        };
    }

    /// To another month or week. The next one is there already, one further away is read now, and those around it after that.
    fn go(&mut self, by: i32, app: &mut App) {
        self.by = by;
        let (from, to) = self.on(by, app);
        if from < self.has.0 || to > self.has.1 {
            if let Err(why) = self.read_days(0, app) { self.no = why }
        }
        app.again_in(0.2);
    }

    /// From this month to this week and back. From another month to its first week, and from another week to the month that most of it is in.
    fn turn(&mut self, week: bool, app: &mut App) {
        if week == self.week { return }
        let today = app.today();
        let on = shown(today, self.by, self.week);
        self.week = week;
        // What is of today stays of today: the week of 1 January can have most of its days in December.
        let by = if self.by == 0 { 0 } else if !week {
            let ((y, m, _), (ty, tm, _)) = ((on + 3).parts(), today.parts());
            (y - ty) * 12 + m as i32 - tm as i32
        } else { (on - on.weekday() as i32 - shown(today, 0, true)).div_euclid(7) };
        app.save(kept(app), week);
        self.go(by, app);
    }

    /// What is shown, a box for each folder.
    fn side(&self, app: &App) -> Vec<Piece> {
        let head = |words: &str| text(words).size(13.0).weight(550).color("soft").lines(1).pads(4.0, 0.0).above(14.0);
        let mut out = Vec::new();
        // In a week there is an hour to drag them to.
        if self.week && !self.no_tasks { out.push(undated().folder(app.folder())) }
        if app.folder().is_empty() {
            let mut last = None;
            let mut some = false;
            for p in self.places.iter().filter(|p| p.notes || p.tasks && !self.no_tasks) {
                if last != Some(&p.space) {
                    last = Some(&p.space);
                    out.push(head(if p.space.is_empty() { "Folders" } else { &p.space }));
                }
                let off = self.hidden.contains(&p.id);
                some |= off;
                out.push(pick("", !off).place(&p.id).on(format!("hide {}", p.id)));
            }
            if self.no_tasks || self.places.iter().any(|p| p.tasks) {
                out.push(head("Also show"));
                out.push(pick("Tasks", !self.no_tasks).on("tasks"));
            }
            if some { out.push(column([button("Show all").on("all")]).pads(8.0, 0.0)) }
            out.push(calendars());
        }
        // The next days are there already.
        if self.week { return out }
        out.push(coming().with(self.dates("soon", app, &self.next, app.today(), app.today() + 36_500)).with(self.dates("soon else", app, &self.next_events, app.today(), app.today() + SOON)));
        out
    }

    /// The lines of these days, which are only made again when something is different.
    fn dates(&self, key: &str, app: &App, all: &[Dated], from: Day, to: Day) -> Piece {
        keep(key, (self.turn, from, to, app.folder()), || dates(all.iter().filter(|d| from <= d.day && d.day <= to && self.shows(d, app)).map(|d| &d.line)))
    }

    fn bar(&self, app: &App) -> Piece {
        let away = self.by != 0;
        // A phone has room for it only when it leads somewhere.
        let (now, before, after) = if self.week { ("This week", "Previous week", "Next week") } else { ("This month", "Previous month", "Next month") };
        let today = (away || !app.phone()).then(|| button("Today").tip(now).height(30.0).faint(if away { 1.0 } else { 0.6 }).on("today"));
        let turn = |icon: &str, words: &str, on: &str| tool(icon, "").label(words).color("soft").key(on).on(on);
        bar((!tight(app)).then(|| row([self.views(app), space().width(6.0)])).into_iter().chain(today).chain([turn("back", before, "prev"), turn("chev", after, "next")])).align("end")
    }

    /// The month or the week, whichever it is.
    /// Month or Week. In the bar, or over the days where the bar has no room.
    fn views(&self, app: &App) -> Piece {
        let tall = if app.phone() { 9.0 } else { 3.0 };
        let by = |words: &str, on: bool, what: &str, tip: &str| row([text(words).size(14.0).weight(if on { 600 } else { 400 }).color(if on { "ink" } else { "soft" })]).align("center").pads(tall, if app.phone() { 18.0 } else { 9.0 }).radius(6.0).when(on, |r| r.fill("paper").lifted()).picked(on).label(words).tip(tip).key(what).on(what);
        row([by("Month", !self.week, "month", "Show a month"), by("Week", self.week, "week", "Show a week with its hours")]).gap(2.0).pad(2.0).radius(8.0).fill("wash")
    }

    /// Shows something that was hidden, or hides it.
    fn turn_place(&mut self, id: &str, app: &mut App) {
        let was = self.hidden.remove(id);
        if !was { self.hidden.insert(id.to_owned()); }
        // Each by itself, so that two devices don't write over each other.
        app.save(&format!("hidden/{id}"), if was { Json::Null } else { Json::Bool(true) });
    }

    fn does(&mut self, what: &str, app: &mut App) {
        match what {
            "today" => self.go(0, app),
            "prev" => self.go(self.by - 1, app),
            "next" => self.go(self.by + 1, app),
            "month" | "week" => self.turn(what == "week", app),
            "tasks" => {
                self.no_tasks = !self.no_tasks;
                app.save("tasks", if self.no_tasks { Json::Bool(false) } else { Json::Null });
            }
            "all" => for id in std::mem::take(&mut self.hidden) { app.save(&format!("hidden/{id}"), Json::Null); },
            _ => match what.strip_prefix("hide ") { Some(id) => self.turn_place(id, app), None => return },
        }
        if matches!(what, "today" | "prev" | "next" | "month" | "week") { return }
        self.turn += 1;
        // With less that is shown it may have to look further ahead, and with more not as far.
        self.far = 0;
        if let Err(why) = self.read_next(app) { self.no = why }
    }
}

/// Whether the bar has no room for more than the name, the arrows and a button. That of a folder has its other pages too.
fn tight(app: &App) -> bool {
    app.phone() || app.width() < if !app.folder().is_empty() { 930.0 } else { 700.0 }
}

/// Where it is kept that somebody looks at weeks. A phone and a computer each have their own.
fn kept(app: &App) -> &'static str {
    if app.phone() { "week on a phone" } else { "week" }
}

impl Plugin for Calendar {
    fn start(app: &mut App) -> Calendar {
        let mut c = Calendar { week: app.load(kept(app)).is(), ..Calendar::default() };
        // Only what shows, so that it is there sooner.
        c.read(0, app);
        c.fresh = true;
        c
    }

    fn draw(&self, app: &App) -> Piece {
        if !self.no.is_empty() { return small(&self.no).wrap() }
        let on = shown(app.today(), self.by, self.week);
        let (from, to) = days(on, self.week);
        let days = [self.dates("days", app, &self.dated, from, to), self.dates("days else", app, &self.events, from, to)];
        let over = tight(app).then(|| float("top", [self.views(app)]));
        let all = days.into_iter().chain([self.bar(app)]).chain(over).chain(self.side(app));
        if self.week { week(on, all) } else { month(on, all) }.folder(app.folder())
    }

    fn event(&mut self, e: Event, app: &mut App) {
        if std::mem::take(&mut self.fresh) && matches!(e, Event::Open) { return app.again_in(0.2) }
        match e {
            Event::Press(what) | Event::Command(what) => self.does(what, app),
            Event::Open | Event::Changed | Event::Time => self.read(1, app),
            _ => {}
        }
    }
}

sandstone::plugin!(Calendar, "../plugin.json");

#[cfg(test)]
mod tests {
    use super::*;
    use sandstone::testing::Test;

    const TODAY: Day = Day(20_815);

    fn note(id: &str, folder: &str, day: Day) -> Note {
        Note { id: id.into(), title: format!("Note {id}"), folder: folder.into(), day: Some(day), ..Note::default() }
    }

    fn open(notes: &[(&str, &str, i32)]) -> Test<Calendar> {
        let mut t = Test::new();
        for (id, folder, by) in notes { t.note(note(id, folder, TODAY + *by), "") }
        t
    }

    fn shown(t: &mut Test<Calendar>) -> String {
        t.draw().get("month").str().to_owned()
    }

    #[test]
    fn it_goes_from_month_to_month() {
        let mut t = open(&[("a", "", 0), ("b", "", 40)]);
        assert_eq!(TODAY, Day::new(2026, 12, 28));
        assert_eq!((shown(&mut t).as_str(), t.on_day(TODAY)), ("2026-12-01", vec!["na".to_owned()]));
        t.press("next");
        t.command("next");
        assert_eq!((shown(&mut t).as_str(), t.on_day(TODAY + 40)), ("2027-02-01", vec!["nb".to_owned()]));
        t.press("prev");
        assert_eq!(shown(&mut t), "2027-01-01");
        t.press("today");
        t.press("prev");
        assert_eq!(shown(&mut t), "2026-11-01");
        // Far from here it has to read first.
        for _ in 0..12 { t.command("next") }
        assert_eq!(shown(&mut t), "2027-11-01");
    }

    #[test]
    fn a_week_is_one_of_the_month_it_was_in() {
        let mut t = open(&[("a", "", 1), ("b", "", 40)]);
        t.press("week");
        // 28 December is a Monday.
        assert_eq!((shown(&mut t).as_str(), t.draw().get("week").is(), t.on_day(TODAY + 1)), ("2026-12-28", true, vec!["na".to_owned()]));
        t.press("next");
        assert_eq!(shown(&mut t), "2027-01-04");
        t.press("month");
        assert_eq!((shown(&mut t).as_str(), t.draw().get("week").is()), ("2027-01-01", false));
        // A month that isn't this one begins with its first week.
        t.press("next");
        t.press("week");
        assert_eq!((shown(&mut t).as_str(), t.on_day(TODAY + 40)), ("2027-02-01", vec!["nb".to_owned()]));
        t.press("today");
        assert_eq!(shown(&mut t), "2026-12-28");
        // It is a week the next time as well, and only on this kind of device.
        assert!(t.load("week").is() && t.load("week on a phone") == Json::Null);
        // The week from 28 December belongs to the month that most of it is in, which is that of its Thursday.
        t.press("month");
        assert_eq!(shown(&mut t), "2026-12-01");
    }

    #[test]
    fn the_week_of_new_year_and_its_month_are_those_of_today() {
        let mut t = open(&[]);
        // A Friday, with most of its week in December.
        t.day(Day::new(2027, 1, 1));
        t.press("week");
        assert_eq!(shown(&mut t), "2026-12-28");
        t.press("month");
        assert_eq!(shown(&mut t), "2027-01-01");
        t.press("week");
        assert_eq!(shown(&mut t), "2026-12-28");
        // A Sunday that begins its month.
        t.day(Day::new(2027, 8, 1));
        t.press("month");
        assert_eq!(shown(&mut t), "2027-08-01");
        t.press("week");
        assert_eq!(shown(&mut t), "2027-07-26");
    }

    #[test]
    fn what_is_hidden_stays_hidden() {
        let mut t = open(&[("a", "", 1), ("b", "f", 1)]);
        t.task(Task { id: "c".into(), note: "b".into(), day: Some(TODAY + 1), ..Task::default() });
        // In the month and in what is coming up.
        let on = |t: &mut Test<Calendar>| { let mut all = t.on_day(TODAY + 1); all.sort(); all.dedup(); all.join(" ") };
        assert_eq!(on(&mut t), "na nb tc");
        t.press("hide -/f");
        assert_eq!(on(&mut t), "na");
        assert!(t.load("hidden/-/f") == Json::Bool(true));
        t.press("all");
        t.press("tasks");
        assert_eq!(on(&mut t), "na nb");
        assert!(t.load("hidden/-/f") == Json::Null && t.load("tasks") == Json::Bool(false));
        t.press("tasks");
        t.press("hide -/-");
        assert_eq!(on(&mut t), "nb tc");
        // A folder has all that is in it, whatever is hidden.
        t.folder("f");
        assert_eq!(on(&mut t), "nb tc");
    }

    #[test]
    fn other_calendars_are_beside_the_notes() {
        let mut t = open(&[("a", "", 2)]);
        t.event(Appointment { id: "e1.0.20817".into(), day: TODAY + 2, title: "Dentist".into(), ..Appointment::default() });
        t.changed();
        assert!(t.on_day(TODAY + 2).contains(&"e1.0.20817".to_owned()));
        // Without them the rest is there.
        let mut t = open(&[("a", "", 2)]);
        t.not_allowed("calendars");
        t.changed();
        assert!(t.on_day(TODAY + 2).contains(&"na".to_owned()));
    }

    #[test]
    fn what_is_coming_up_may_be_far_away() {
        let mut t = open(&[("a", "", 400), ("b", "", -3)]);
        assert_eq!(t.coming(), [(TODAY + 400, "na".to_owned())]);
        // With enough soon, it doesn't look that far.
        for i in 0..20 { t.note(note(&format!("c{i}"), "", TODAY + 5), "") }
        t.again();
        assert_eq!(t.coming().len(), 20);
    }
}
