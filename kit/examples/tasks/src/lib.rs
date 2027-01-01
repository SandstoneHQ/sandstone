//! Tasks, the app in Sandstone: every checkbox there is, and the cards of boards that somebody has or that have a due date. By day, the late
//! ones on top, or by folder. What each looks like and how it is ticked comes from the kit. This says which are where.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use sandstone::*;

#[derive(Default)]
pub struct Tasks {
    all: Rc<Vec<Task>>,
    /// Why there are none.
    no: String,
    /// There is nothing at all, done or not.
    none: bool,
    show_done: bool,
    /// Under their folders, and not under their days.
    by_folder: bool,
    /// Only what is for this person.
    only: String,
    /// What the words in the field say about who and when.
    heard: Option<Understood>,
    /// It has just begun, and has read them.
    fresh: bool,
}

/// What is under each other on the page.
#[derive(Hash)]
enum Line<'a> {
    Head(&'static str, usize),
    Place(&'a str, usize),
    Note(&'a str),
    /// How far in it is, and whether it says which note it is from.
    Task(&'a str, u32, bool),
    /// Whether it says which folder it is from.
    Card(&'a str, bool),
}

/// Something that stands for itself, and the parts of it.
struct Whole<'a> {
    day: Option<Day>,
    minute: u32,
    all: Vec<&'a Task>,
}

const PARTS: [&str; 5] = ["Late", "Today", "Next 7 days", "Later", "Done before today"];
/// Where it is kept how the list is ordered.
const BY: &str = "by folder";

fn line<'a>(t: &'a Task, level: u32, from: bool) -> Line<'a> {
    if t.card { Line::Card(&t.id, from) } else { Line::Task(&t.id, level, from) }
}

impl Tasks {
    fn read(&mut self, app: &App) {
        match app.work_in(app.folder(), self.show_done) {
            Ok(all) => (self.all, self.no) = (all, String::new()),
            Err(why) => (self.all, self.no) = (Rc::default(), why),
        }
        // Somebody who has done everything isn't new here.
        self.none = self.all.is_empty() && app.work_in(app.folder(), true).is_ok_and(|all| all.is_empty());
    }

    /// Those that somebody has, with oneself first if that is known, and who that is.
    fn people(&self) -> (Vec<&str>, Option<&str>) {
        let me = self.all.iter().find(|t| t.given && t.mine).and_then(|t| t.people.first()).map(String::as_str);
        let mut all: Vec<&str> = self.all.iter().flat_map(|t| &t.people).map(String::as_str).collect::<HashSet<_>>().into_iter().collect();
        all.sort_by_key(|p| (Some(*p) != me, p.len(), *p));
        (all, me)
    }

    /// The person whose work is shown, as long as there is any.
    fn only(&self) -> Option<&str> {
        Some(self.only.as_str()).filter(|w| !w.is_empty() && self.all.iter().any(|t| t.people.iter().any(|p| p == w)))
    }

    fn seen(&self) -> impl Iterator<Item = &Task> {
        let only = self.only();
        self.all.iter().filter(move |t| only.is_none_or(|w| t.people.iter().any(|p| p == w)))
    }

    /// Each with its parts. Without a day the parts stand for themselves too, as they are in their note.
    fn wholes(&self) -> Vec<Whole<'_>> {
        let mut out: Vec<Whole> = Vec::new();
        let mut place: HashMap<&str, usize> = HashMap::new();
        for t in self.seen() {
            match place.get(t.part_of.as_str()) {
                Some(p) if !t.part_of.is_empty() => out[*p].all.push(t),
                // What it is a part of may be for somebody else. Then it stands for itself.
                _ => {
                    if t.part_of.is_empty() { place.insert(&t.id, out.len()); }
                    out.push(Whole { day: t.day, minute: t.minute.unwrap_or(1440), all: vec![t] });
                }
            }
        }
        out
    }

    fn lines(&self, today: Day) -> Vec<Line<'_>> {
        if self.by_folder { self.under_folders() } else { self.under_days(today) }
    }

    fn under_days(&self, today: Day) -> Vec<Line<'_>> {
        let (mut dated, rest): (Vec<Whole>, Vec<Whole>) = self.wholes().into_iter().partition(|w| w.day.is_some());
        dated.sort_by_key(|d| (d.day, d.minute));
        // What is done isn't late any more.
        let part = |d: &Whole| match d.day.map_or(0, |x| x.0 - today.0) { ..0 if d.all[0].done => 4, ..0 => 0, 0 => 1, 1..=7 => 2, _ => 3 };
        let mut out = Vec::new();
        for (n, name) in PARTS.iter().enumerate() {
            let here: Vec<&Whole> = dated.iter().filter(|d| part(d) == n).collect();
            if here.is_empty() { continue }
            out.push(Line::Head(name, here.len()));
            here.into_iter().for_each(|d| whole(d, true, &mut out));
        }
        if !out.is_empty() && !rest.is_empty() { out.push(Line::Head("No date", rest.len())) }
        // Cards first, and then tasks note by note.
        let rest: Vec<&Task> = rest.iter().flat_map(|w| w.all.iter().copied()).collect();
        out.extend(rest.iter().filter(|t| t.card).map(|t| Line::Card(&t.id, true)));
        let mut last = "";
        for t in rest.into_iter().filter(|t| !t.card) {
            if t.note != last { last = &t.note; out.push(Line::Note(last)) }
            out.push(Line::Task(&t.id, t.level, false));
        }
        out
    }

    /// They come folder by folder. In each those with a day are first.
    fn under_folders(&self) -> Vec<Line<'_>> {
        let mut out = Vec::new();
        let mut all = self.wholes();
        let mut order: HashMap<&str, usize> = HashMap::new();
        for w in &all { let n = order.len(); order.entry(&w.all[0].place).or_insert(n); }
        all.sort_by_key(|w| (order[w.all[0].place.as_str()], w.day.is_none(), w.day, w.minute));
        for some in all.chunk_by(|a, b| a.all[0].place == b.all[0].place) {
            out.push(Line::Place(&some[0].all[0].place, some.len()));
            some.iter().for_each(|w| whole(w, true, &mut out));
        }
        // The folder is over them.
        for l in &mut out { if let Line::Card(_, from) = l { *from = false } }
        out
    }

    /// How the list is ordered, how much there is, and whose of it is shown.
    fn top(&self, app: &App) -> Piece {
        let phone = app.phone();
        let open = self.seen().filter(|t| !t.done).count();
        // As many as there are under Late. One whose hour has passed is still something for today, and stands there in red.
        let today = app.today();
        let late = self.wholes().iter().filter(|w| !w.all[0].done && w.day.is_some_and(|d| d.0 < today.0)).count();
        let by = |words: &str, on: bool, what: &str| row([text(words).size(14.0).weight(if on { 600 } else { 400 }).color(if on { "ink" } else { "soft" })]).pads(4.0, 11.0).radius(6.0).when(on, |r| r.fill("paper").lifted()).picked(on).label(words).key(what).on(what);
        let by = row([by("By day", !self.by_folder, "by day"), by("By folder", self.by_folder, BY)]).gap(2.0).pad(3.0).radius(8.0).fill("wash");
        let says = if open == 0 { "Nothing left to do".to_owned() } else { format!("{open} open") };
        let says = row([text(says).size(14.0).color("soft").lines(1)].into_iter().chain((late > 0).then(|| text(format!("{late} late")).size(14.0).color("bad")))).gap(10.0).grow(1.0);
        let (people, me) = self.people();
        let faces = people.iter().take(if phone { 6 } else { 12 }).map(|p| {
            let on = self.only() == Some(p);
            person(p).key(format!("only {p}")).picked(on).label("Only {}").on(format!("only {p}")).tip(if on { "Show everything" } else if Some(*p) == me { "Only what is assigned to you" } else { "Only what is assigned to {}" }).when(self.only().is_some() && !on, |f| f.faint(0.45))
        }).collect::<Vec<_>>();
        let faces = (!people.is_empty()).then(|| row(faces).gap(0.0));
        let done = button(if self.show_done { "Hide done" } else { "Show done" }).plain().on("done");
        if phone {
            return column([row([by, space(), done]), row([says].into_iter().chain(faces)).least(30.0)]).gap(8.0);
        }
        row([by, says].into_iter().chain(faces).chain([done])).gap(14.0)
    }

    fn new(&self, app: &App) -> Piece {
        let hint = if app.phone() { "Water the plants every Friday" } else { "Add a task, such as Water the plants every Friday" };
        let field = row([field("new", hint).live().clears().on("add").grow(1.0), button("Add").on("add")]).gap(8.0);
        let heard = self.heard.as_ref().map(|h| row([icon(if h.repeats { "renew" } else { "calendar" }).size(14.0).color("soft"), small(&h.words)]).gap(7.0).pads(2.0, 12.0).key("heard"));
        column([field].into_iter().chain(heard)).gap(4.0)
    }

    fn does(&mut self, what: &str, app: &mut App) -> Answer<()> {
        match what {
            "add" => {
                let words = app.field("new").trim().to_owned();
                self.heard = None;
                if words.is_empty() { return Ok(()) }
                // Nothing that somebody wrote is lost.
                app.add_task(&words).inspect_err(|_| app.set_field("new", &words))
            }
            "done" => {
                self.show_done = !self.show_done;
                app.settle_ticks()
            }
            "by day" | BY => {
                self.by_folder = what == BY;
                app.save(BY, self.by_folder);
                Ok(())
            }
            _ => {
                if let Some(who) = what.strip_prefix("only ") { self.only = if self.only == who { String::new() } else { who.into() } }
                Ok(())
            }
        }
    }
}

/// Something with its parts, each as far in as it is there.
fn whole<'a>(w: &Whole<'a>, from: bool, out: &mut Vec<Line<'a>>) {
    // Without a day it is as far in as in its note, and only the outermost say which that is.
    let base = if w.day.is_some() { w.all[0].level } else { 0 };
    out.extend(w.all.iter().enumerate().map(|(i, t)| line(t, t.level.saturating_sub(base), from && i == 0 && t.level == base)));
}

impl Plugin for Tasks {
    fn start(app: &mut App) -> Tasks {
        let mut t = Tasks::default();
        t.by_folder = app.load(BY).is();
        t.read(app);
        t.fresh = true;
        t
    }

    fn draw(&self, app: &App) -> Piece {
        if !self.no.is_empty() { return small(&self.no).wrap() }
        let lines = self.lines(app.today());
        let tall = if app.phone() { 40.0 } else { 32.0 };
        let list = keep("list", (&lines, tall as u32), || list("list", lines.iter().enumerate().map(|(i, l)| {
            // The first note comes right under what is said over all of them.
            let above = if i == 0 || matches!(lines[i - 1], Line::Head(..)) { 8.0 } else { 22.0 };
            let head = |r: Piece, n: usize| row([r, small(n.to_string())]).gap(8.0).height(tall + if i == 0 { 8.0 } else { 30.0 }).above(if i == 0 { 8.0 } else { 30.0 });
            match l {
                Line::Head(name, n) => head(text(*name).size(14.0).weight(600).when(*name == "Late", |t| t.color("bad")), *n).heading().key(*name),
                Line::Place(id, n) => head(place(id), *n).key(*id),
                Line::Card(id, from) => todo(id).when(*from, Piece::from),
                Line::Note(n) => name(n).above(above),
                Line::Task(id, level, from) => task(id, *level as u8).when(*from, Piece::from),
            }
        })));
        let wide = app.width().min(720.0);
        if self.none {
            let says = "Type one above and press Add. A checkbox in a note is a task too, so it shows up here.";
            let empty = column([text("No tasks yet").size(17.0).weight(700).align("center").heading(), text(says).size(15.0).color("soft").wrap().align("center")]).gap(8.0).width(wide.min(400.0)).above(56.0);
            return column([self.new(app).width(wide), empty]).across("center");
        }
        let page = column([self.new(app), self.top(app).pads(12.0, 0.0), list]).width(wide);
        column([page]).across("center")
    }

    fn event(&mut self, e: Event, app: &mut App) {
        if std::mem::take(&mut self.fresh) && matches!(e, Event::Open) { return }
        let done = match e {
            Event::Press(what) | Event::Command(what) => self.does(what, app),
            Event::Write(_) => {
                self.heard = app.understood(app.field("new")).unwrap_or_default();
                return;
            }
            Event::Open | Event::Changed => Ok(()),
            _ => return,
        };
        if let Err(why) = done { app.say(&why) }
        self.read(app);
    }
}

sandstone::plugin!(Tasks, "../plugin.json");

#[cfg(test)]
mod tests {
    use super::*;
    use sandstone::testing::Test;

    fn on(id: &str, note: &str, day: Option<i32>) -> Task {
        Task { id: id.into(), note: note.into(), text: format!("Do {id}"), day: day.map(|d| Day::new(2026, 12, 28) + d), mine: true, late: day.is_some_and(|d| d < 0), ..Task::default() }
    }

    fn open(all: Vec<Task>) -> Test<Tasks> {
        let mut t = Test::new();
        all.into_iter().for_each(|x| t.task(x));
        t
    }

    /// The headings by their names, notes as `n`, and tasks by their ids, further in with a dash.
    fn drawn(t: &mut Test<Tasks>) -> String {
        t.listed("list").into_iter().map(|x| x.get("task").str().to_owned() + if x.get("level").num() > 0.0 { "-" } else { "" } + x.get("note").str() + if x.get("is").str() == "todo" { "*" } else { "" } + if x.get("from").is() { "'" } else { "" } + x.get("key").str()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn those_with_a_day_come_first() {
        let part = Task { level: 1, part_of: "c".into(), ..on("d", "n1", Some(0)) };
        let mut t = open(vec![on("a", "n1", None), on("b", "n1", Some(-2)), on("c", "n1", Some(0)), part, on("e", "n2", Some(3)), on("f", "n2", Some(40)), on("g", "n2", None)]);
        assert_eq!(drawn(&mut t), "Late b' Today c' d- Next 7 days e' Later f' No date n1 a n2 g");
        assert!(t.says("7 open") && t.says("1 late"));
        // The hour of one for today has passed.
        let gone = Task { late: true, minute: Some(60), ..on("c", "n1", Some(0)) };
        let mut t = open(vec![on("b", "n1", Some(-2)), gone]);
        assert_eq!(drawn(&mut t), "Late b' Today c'");
        assert!(t.says("2 open") && t.says("1 late"));
    }

    #[test]
    fn without_a_day_they_are_only_under_their_notes() {
        assert_eq!(drawn(&mut open(vec![on("a", "n1", None), on("b", "n2", None)])), "n1 a n2 b");
        let mut none = open(Vec::new());
        assert!(none.says("No tasks yet") && !none.says("By folder"));
        assert!(open(vec![Task { done: true, ..on("a", "n1", None) }]).says("Nothing left to do"));
    }

    #[test]
    fn done_is_shown_when_asked() {
        let mut t = open(vec![on("a", "n1", None), Task { done: true, ..on("b", "n1", None) }, Task { done: true, late: false, ..on("c", "n1", Some(-1)) }]);
        assert_eq!(drawn(&mut t), "n1 a");
        t.press("done");
        assert_eq!(drawn(&mut t), "Done before today c' No date n1 a b");
        t.press("done");
        assert_eq!(drawn(&mut t), "n1 a");
    }

    fn of(t: Task, who: &[&str], place: &str) -> Task {
        Task { given: !who.is_empty(), mine: who.is_empty() || who[0] == "1", people: who.iter().map(|w| (*w).to_owned()).collect(), place: place.into(), ..t }
    }

    #[test]
    fn the_work_of_one_person() {
        let mut t = open(vec![on("a", "n1", None), of(on("b", "n1", Some(0)), &["2"], ""), of(Task { level: 1, part_of: "b".into(), ..on("c", "n1", Some(0)) }, &["1", "2"], "")]);
        assert_eq!(drawn(&mut t), "Today b' c- No date n1 a");
        assert!(t.draw().to_string().contains("Only what is assigned to you"));
        t.press("only 1");
        assert_eq!(drawn(&mut t), "Today c'", "a part of what is for somebody else stands for itself");
        t.press("only 2");
        assert_eq!(drawn(&mut t), "Today b' c-");
        t.press("only 2");
        assert_eq!(drawn(&mut t), "Today b' c- No date n1 a");
        assert!(!open(vec![on("a", "n1", None)]).draw().to_string().contains("only "), "as long as nothing is for anybody");
    }

    #[test]
    fn cards_are_among_them() {
        let card = |id: &str, day, place: &str| of(Task { card: true, ..on(id, id, day) }, &["1"], place);
        let all = vec![of(on("a", "n1", None), &[], "-/1"), of(Task { level: 1, ..on("b", "n1", None) }, &[], "-/1"), card("k", Some(-1), "-/1"), card("m", None, "-/2"), of(on("c", "n2", Some(2)), &[], "-/2")];
        let mut t = open(all.clone());
        assert_eq!(drawn(&mut t), "Late k*' Next 7 days c' No date m*' n1 a b-");
        t.press("by folder");
        assert_eq!(drawn(&mut t), "-/1 k* a' b- -/2 c' m*", "a folder says what is in it, and only tasks say more");
        t.press("by day");
        assert_eq!(drawn(&mut t), "Late k*' Next 7 days c' No date m*' n1 a b-");
        t.press("by folder");
        assert!(t.load("by folder").is(), "it is so again the next time");
    }

    #[test]
    fn a_task_is_added() {
        let mut t = open(Vec::new());
        t.write("new", "Water the plants ");
        t.press("add");
        assert_eq!(t.did("add_task")[0].get("text").str(), "Water the plants");
        t.write("new", "  ");
        t.press("add");
        assert_eq!(t.did("add_task").len(), 1);
        t.understands("every Friday", Understood { words: "Every Friday".into(), repeats: true });
        t.write("new", "Water them every Friday");
        assert!(t.says("Every Friday"));
        t.press("add");
        assert!(!t.says("Every Friday"));
    }
}
