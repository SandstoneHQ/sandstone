//! Tasks, the app in Sandstone: every checkbox there is. Those with a day come first, the late ones on top, and the rest is under
//! the note it is in. What a task looks like and how it is ticked comes from the kit. This says which are where.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use sandstone::*;

#[derive(Default)]
pub struct Tasks {
    all: Rc<Vec<Task>>,
    /// Why there are none.
    no: String,
    show_done: bool,
    /// Only what is for the person themselves, or for nobody.
    mine: bool,
    /// What the words in the field say about who and when.
    heard: Option<Understood>,
    /// It has just begun, and has read them.
    fresh: bool,
}

/// What is under each other on the page.
#[derive(Hash)]
enum Line<'a> {
    Head(&'static str, usize),
    Note(&'a str),
    /// How far in it is, and whether it says which note it is from.
    Task(&'a str, u32, bool),
}

/// Something with a day, and the parts of it.
struct Dated<'a> {
    day: Day,
    minute: u32,
    all: Vec<&'a Task>,
}

const PARTS: [&str; 5] = ["Late", "Today", "Next 7 days", "Later", "Done before today"];

impl Tasks {
    fn read(&mut self, app: &App) {
        match app.tasks_in(app.folder(), self.show_done) {
            Ok(all) => (self.all, self.no) = (all, String::new()),
            Err(why) => (self.all, self.no) = (Rc::default(), why),
        }
    }

    fn seen(&self) -> impl Iterator<Item = &Task> {
        self.all.iter().filter(|t| !self.mine || t.mine)
    }

    fn lines(&self, today: Day) -> Vec<Line<'_>> {
        let mut dated: Vec<Dated> = Vec::new();
        let mut place: HashMap<&str, usize> = HashMap::new();
        let mut rest: Vec<&Task> = Vec::new();
        for t in self.seen() {
            let Some(day) = t.day else { rest.push(t); continue };
            match place.get(t.part_of.as_str()) {
                Some(p) if !t.part_of.is_empty() => dated[*p].all.push(t),
                // What it is a part of may be for somebody else. Then it stands for itself.
                _ => {
                    if t.part_of.is_empty() { place.insert(&t.id, dated.len()); }
                    dated.push(Dated { day, minute: t.minute.unwrap_or(1440), all: vec![t] });
                }
            }
        }
        dated.sort_by_key(|d| (d.day, d.minute));
        // What is done isn't late any more.
        let part = |d: &Dated| match d.day.0 - today.0 { ..0 if d.all[0].done => 4, ..0 => 0, 0 => 1, 1..=7 => 2, _ => 3 };
        let mut out = Vec::new();
        for (n, name) in PARTS.iter().enumerate() {
            let here: Vec<&Dated> = dated.iter().filter(|d| part(d) == n).collect();
            if here.is_empty() { continue }
            out.push(Line::Head(name, here.len()));
            for d in here {
                let base = d.all[0].level;
                out.extend(d.all.iter().enumerate().map(|(i, t)| Line::Task(&t.id, t.level.saturating_sub(base), i == 0)));
            }
        }
        if !out.is_empty() && !rest.is_empty() { out.push(Line::Head("No day", rest.len())) }
        // They come note by note.
        let mut last = "";
        for t in rest {
            if t.note != last { last = &t.note; out.push(Line::Note(last)) }
            out.push(Line::Task(&t.id, t.level, false));
        }
        out
    }

    fn top(&self, app: &App) -> Piece {
        let phone = app.phone();
        let (mut open, mut late, mut notes) = (0, 0, HashSet::new());
        for t in self.seen().filter(|t| !t.done) {
            open += 1;
            late += usize::from(t.late);
            notes.insert(t.note.as_str());
        }
        let says = match (open, notes.len()) {
            (0, _) => "Nothing left to do".to_owned(),
            _ if phone => format!("{open} open"),
            (_, 1) => format!("{open} open in 1 note"),
            (_, n) => format!("{open} open in {n} notes"),
        };
        let says = row([text(says).size(15.0).color("soft").lines(1)].into_iter().chain((late > 0).then(|| text(format!("{late} late")).size(15.0).color("bad")))).gap(8.0).grow(1.0);
        let whose = if self.mine { ["Everybody\u{2019}s", "All"] } else { ["Only mine", "Mine"] };
        let mine = (self.mine || self.all.iter().any(|t| t.given)).then(|| button(whose[usize::from(phone)]).plain().label(whose[0]).on("mine"));
        let done = button(if self.show_done { "Hide done" } else { "Show done" }).plain().on("done");
        row([says].into_iter().chain(mine).chain([done]))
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
            "mine" => {
                self.mine = !self.mine;
                Ok(())
            }
            _ => Ok(()),
        }
    }
}

impl Plugin for Tasks {
    fn start(app: &mut App) -> Tasks {
        let mut t = Tasks::default();
        t.read(app);
        t.fresh = true;
        t
    }

    fn draw(&self, app: &App) -> Piece {
        if !self.no.is_empty() { return small(&self.no).wrap() }
        let lines = self.lines(app.today());
        let tall = if app.phone() { 40.0 } else { 32.0 };
        let list = keep("list", (&lines, tall as u32), || list("list", lines.iter().enumerate().map(|(i, l)| {
            let above = if i == 0 { 8.0 } else { 22.0 };
            match l {
                Line::Head(name, n) => row([text(*name).size(14.0).weight(600).when(*name == "Late", |t| t.color("bad")), small(n.to_string())]).gap(8.0).height(tall + above + if i == 0 { 0.0 } else { 8.0 }).above(if i == 0 { 8.0 } else { 30.0 }).heading().key(*name),
                Line::Note(n) => name(n).above(above),
                Line::Task(id, level, from) => task(id, *level as u8).when(*from, Piece::from),
            }
        })));
        let page = column([self.top(app), self.new(app).pads(10.0, 0.0), list]).width(app.width().min(720.0));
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
        t.listed("list").into_iter().map(|x| x.get("task").str().to_owned() + if x.get("level").num() > 0.0 { "-" } else { "" } + x.get("note").str() + x.get("key").str()).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn those_with_a_day_come_first() {
        let part = Task { level: 1, part_of: "c".into(), ..on("d", "n1", Some(0)) };
        let mut t = open(vec![on("a", "n1", None), on("b", "n1", Some(-2)), on("c", "n1", Some(0)), part, on("e", "n2", Some(3)), on("f", "n2", Some(40)), on("g", "n2", None)]);
        assert_eq!(drawn(&mut t), "Late b Today c d- Next 7 days e Later f No day n1 a n2 g");
        assert!(t.says("7 open in 2 notes") && t.says("1 late"));
    }

    #[test]
    fn without_a_day_they_are_only_under_their_notes() {
        assert_eq!(drawn(&mut open(vec![on("a", "n1", None), on("b", "n2", None)])), "n1 a n2 b");
        assert!(open(Vec::new()).says("Nothing left to do"));
    }

    #[test]
    fn done_is_shown_when_asked() {
        let mut t = open(vec![on("a", "n1", None), Task { done: true, ..on("b", "n1", None) }, Task { done: true, late: false, ..on("c", "n1", Some(-1)) }]);
        assert_eq!(drawn(&mut t), "n1 a");
        t.press("done");
        assert_eq!(drawn(&mut t), "Done before today c No day n1 a b");
        t.press("done");
        assert_eq!(drawn(&mut t), "n1 a");
    }

    #[test]
    fn only_mine_is_what_is_not_for_somebody_else() {
        let mut t = open(vec![on("a", "n1", None), Task { mine: false, given: true, ..on("b", "n1", Some(0)) }, Task { given: true, level: 1, part_of: "b".into(), ..on("c", "n1", Some(0)) }]);
        assert_eq!(drawn(&mut t), "Today b c- No day n1 a");
        t.press("mine");
        assert_eq!(drawn(&mut t), "Today c No day n1 a", "a part of what is for somebody else stands for itself");
        assert!(!open(vec![on("a", "n1", None)]).says("Only mine"), "as long as nothing is for anybody");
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
