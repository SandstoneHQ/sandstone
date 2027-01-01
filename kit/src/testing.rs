//! Tries a plugin without Sandstone, in an ordinary test.
//!
//! ```
//! # use sandstone::*;
//! # struct Hello;
//! # impl Plugin for Hello {
//! #     fn start(_: &mut App) -> Hello { Hello }
//! #     fn draw(&self, app: &App) -> Piece { text(format!("Hello, it is {}", app.today().weekday_name())) }
//! #     fn event(&mut self, _: Event, _: &mut App) {}
//! # }
//! let mut t = testing::Test::<Hello>::new();
//! t.day(Day::new(2026, 12, 28));
//! assert!(t.says("it is Monday"));
//! ```

use std::cell::RefCell;
use std::collections::BTreeMap;

use crate::{Appointment, Board, Canvas, Contact, Day, Json, Note, Plugin, Task, Thing, Understood};

/// What stands in for Sandstone.
#[derive(Default)]
struct Pretend {
    kept: BTreeMap<String, Json>,
    notes: Vec<(Note, String)>,
    web: Vec<(String, Result<String, String>)>,
    canvases: Vec<(Canvas, Vec<Thing>)>,
    /// Each is of the folder that it was given for.
    boards: Vec<(String, Board)>,
    tasks: Vec<Task>,
    events: Vec<Appointment>,
    people: Vec<Contact>,
    understood: Vec<(String, Understood)>,
    folder: String,
    made: usize,
    fields: Json,
    text: String,
    did: Vec<Json>,
    no: Vec<String>,
}

thread_local! {
    static NOW: RefCell<Pretend> = RefCell::default();
}

fn ok(v: impl Into<Json>) -> Json {
    Json::map().with("ok", v)
}

fn no(why: &str) -> Json {
    Json::map().with("no", why)
}

/// What is on which day: what is coming up, or what else there is.
fn on_days(p: &Json, coming: bool, out: &mut Vec<(Day, String)>) {
    match p.get("is").str() {
        "coming" => if coming { return p.get("in").list().iter().for_each(|k| on_days(k, false, out)) } else { return },
        "dates" if !coming => for l in p.get("in").list() {
            match l {
                Json::Str(l) => {
                    let mut w = l.split(' ');
                    let Some(day) = w.next().and_then(|d| d.split(':').next()?.parse().ok()) else { continue };
                    out.extend(w.map(|x| (Day(day), x.to_owned())));
                }
                e => out.extend(Day::parse(e.get("day").str()).map(|d| (d, e.get("text").str().to_owned()))),
            }
        },
        _ => {}
    }
    p.get("in").list().iter().for_each(|k| on_days(k, coming, out));
}

/// The id of a [`Place`](crate::Place), where there is one workspace.
fn place(folder: &str) -> String {
    format!("-/{}", if folder.is_empty() { "-" } else { folder })
}

#[doc(hidden)]
pub fn ask(m: Json) -> Json {
    NOW.with_borrow_mut(|p| {
        let (what, key) = (m.get("do").str().to_owned(), m.get("key").str().to_owned());
        if p.no.contains(&what) { return no("That is not allowed.") }
        let note = m.get("note").str().to_owned();
        match what.as_str() {
            "load" => return ok(p.kept.get(&key).cloned().unwrap_or_default()),
            "save" => {
                match m.get("value") { Json::Null => drop(p.kept.remove(&key)), v => drop(p.kept.insert(key, v.clone())) }
                return ok(true);
            }
            "keys" => return ok(p.kept.keys().filter(|k| k.starts_with(m.get("begins").str())).cloned().collect::<Vec<_>>()),
            "field" => p.fields.set(&key, m.get("text").clone()),
            "block" => p.text = m.get("text").str().into(),
            "notes" => {
                let (folder, tag, words) = (m.get("folder").str(), m.get("tag").str(), m.get("words").str().to_lowercase());
                return ok(Json::List(p.notes.iter().filter(|(n, text)| {
                    let all = format!("{} {text}", n.title).to_lowercase();
                    (folder.is_empty() || n.folder == folder) && (tag.is_empty() || n.tags.iter().any(|t| t == tag)) && words.split_whitespace().all(|w| all.contains(w))
                }).map(|(n, _)| Json::map().with("id", &n.id).with("title", &n.title).with("folder", &n.folder).with("folder_name", &n.folder_name).with("tags", n.tags.clone()).with("day", n.day)
                    .with("time", n.minute.map(|m| format!("{:02}:{:02}", m / 60, m % 60))).with("column", &n.column).with("column_name", &n.column_name).with("pinned", n.pinned)
                    .with("edited", n.edited).with("created", n.created).with("begins", &n.begins)).collect()));
            }
            "tags" => {
                let mut all: Vec<(String, usize)> = Vec::new();
                for t in p.notes.iter().filter(|n| m.get("folder").str().is_empty() || n.0.folder == m.get("folder").str()).flat_map(|n| &n.0.tags) {
                    match all.iter_mut().find(|x| x.0 == *t) { Some(x) => x.1 += 1, None => all.push((t.clone(), 1)) }
                }
                all.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
                return ok(Json::List(all.into_iter().map(|(t, n)| Json::map().with("tag", t).with("notes", n as f64)).collect()));
            }
            "read" => return p.notes.iter().find(|n| n.0.id == note).map_or_else(|| no("That note is gone."), |n| ok(&n.1)),
            "sign_groups" => return ok(Json::List(vec![Json::from("Systems"), Json::from("Logos")])),
            "signs" => return ok(Json::List(["database", "server", "redis"].iter().filter(|s| s.contains(m.get("words").str())).map(|s| Json::List(vec![Json::from(*s), Json::from(*s)])).collect())),
            "canvases" => return ok(Json::List(p.canvases.iter().map(|(c, _)| Json::map().with("id", &c.id).with("name", &c.name).with("space", &c.space).with("reads", c.reads)).collect())),
            "new_canvas" => {
                let id = format!("c{}", p.canvases.len() + 1);
                p.canvases.push((Canvas { id: id.clone(), name: m.get("name").str().into(), space: m.get("space").str().into(), ..Canvas::default() }, Vec::new()));
                p.did.push(m);
                return ok(id);
            }
            "rename_canvas" => if let Some(c) = p.canvases.iter_mut().find(|c| c.0.id == m.get("canvas").str()) { c.0.name = m.get("name").str().into() },
            "drop_canvas" => p.canvases.retain(|c| c.0.id != m.get("canvas").str()),
            "raise" => if let Some((_, all)) = p.canvases.iter_mut().find(|c| c.0.id == m.get("canvas").str()) {
                let of = super::ids(m.get("list"));
                let (mut up, rest): (Vec<Thing>, Vec<Thing>) = std::mem::take(all).into_iter().partition(|t| of.contains(&t.id));
                *all = if m.get("front").is() { let mut r = rest; r.append(&mut up); r } else { up.extend(rest); up };
            },
            "things" | "draw" | "draw_text" => {
                let Some((c, all)) = p.canvases.iter_mut().find(|c| c.0.id == m.get("canvas").str()) else { return no("There is no such canvas.") };
                if what == "things" { return ok(Json::List(all.iter().map(Thing::json).collect())) }
                if c.reads { return no("That canvas can only be looked at.") }
                let gone = super::ids(m.get("gone"));
                all.retain(|t| !gone.contains(&t.id) && !matches!(&t.is, crate::Kind::Arrow { from, to, .. } if gone.contains(from) || gone.contains(to)));
                let mut out = Vec::new();
                let off: Vec<String> = super::ids(m.get("known")).into_iter().filter(|k| !all.iter().any(|t| t.id == *k)).collect();
                for t in m.get("put").list() {
                    let mut t = Thing::read(t);
                    if off.contains(&t.id) || matches!(&t.is, crate::Kind::Arrow { from, to, .. } if off.contains(from) || off.contains(to)) { out.push(String::new()); continue }
                    if t.id.is_empty() { p.made += 1; t.id = format!("t{}", p.made) }
                    out.push(t.id.clone());
                    match all.iter_mut().find(|x| x.id == t.id) { Some(x) => *x = t, None => all.push(t) }
                }
                p.did.push(m);
                return ok(out);
            }
            "board" => {
                let Some((_, b)) = p.boards.iter().find(|b| b.0 == m.get("folder").str()) else { return no("There is no such folder.") };
                let card = |c: &crate::Card| if c.people.is_empty() { Json::from(&c.note) } else { Json::List(std::iter::once(&c.note).chain(&c.people).map(Json::from).collect()) };
                let tags = b.lanes.iter().flat_map(|l| &l.cards).filter(|c| !c.tags.is_empty()).fold(Json::map(), |all, c| all.with(&c.note, c.tags.clone()));
                let lanes = b.lanes.iter().map(|l| l.column.json().with("cards", Json::List(l.cards.iter().map(card).collect()))).collect();
                return ok(Json::map().with("folder", &b.folder).with("mixed", b.mixed).with("may", b.may_change).with("lanes", Json::List(lanes)).with("tags", tags).with("people", b.people.clone()).with("me", &b.me)
                    .with("boards", Json::List(b.boards.iter().map(|x| Json::from(vec![x.0.as_str(), x.1.as_str()])).collect())));
            }
            "put" => for (_, b) in &mut p.boards {
                let Some(card) = b.lanes.iter_mut().find_map(|l| l.cards.iter().position(|c| c.note == note).map(|i| l.cards.remove(i))) else { continue };
                if let Some(l) = b.lanes.iter_mut().find(|l| l.column.id == m.get("lane").str()) {
                    let at = l.cards.iter().position(|c| c.note == m.get("before").str()).unwrap_or(l.cards.len());
                    l.cards.insert(at, card);
                }
            },
            "columns" => {
                let mut out = Vec::new();
                for c in m.get("list").list() {
                    let mut c = crate::Column::read(c);
                    if c.id.is_empty() { p.made += 1; c.id = format!("c{}", p.made) }
                    out.push(c);
                }
                if let Some((_, b)) = p.boards.iter_mut().find(|b| b.1.folder == m.get("folder").str()) {
                    let was = std::mem::take(&mut b.lanes);
                    b.lanes = out.iter().map(|c| crate::Lane { column: c.clone(), cards: was.iter().find(|l| l.column.id == c.id).map(|l| l.cards.clone()).unwrap_or_default() }).collect();
                }
                p.did.push(m);
                return ok(out.into_iter().map(|c| c.id).collect::<Vec<_>>());
            }
            "show_folder" => p.folder = m.get("folder").str().into(),
            "folders" => return ok(Json::List(Vec::new())),
            "tasks" => {
                let (words, all) = (m.get("text").is(), m.get("text").is() || m.get("done").is());
                let open = |id: &str| p.tasks.iter().any(|t| t.id == id && !t.done);
                if m.get("cards").is() {
                    let or = |s: String| if s.is_empty() { "-".to_owned() } else { s };
                    return ok(Json::List(p.tasks.iter().filter(|t| all || !t.done || t.just_ticked || open(&t.part_of)).map(|t| {
                        let is: String = [('c', t.card), ('d', t.done), ('j', t.just_ticked), ('l', t.late), ('t', !t.mine), ('g', t.given)].iter().filter(|x| x.1).map(|x| x.0).collect();
                        Json::Str(format!("{} {} {} {} {} {} {} {} {}", t.id, t.note, t.level, or(is), or(t.day.map(|d| d.0.to_string()).unwrap_or_default()), or(t.minute.map(|m| m.to_string()).unwrap_or_default()), or(t.part_of.clone()), or(t.people.join(",")), or(t.place.clone())))
                    }).collect()));
                }
                return ok(Json::List(p.tasks.iter().filter(|t| all || !t.done || t.just_ticked || open(&t.part_of)).map(|t| {
                    let x = Json::map().with("id", &t.id).with("note", &t.note).with("done", t.done).with("day", t.day).with("time", t.minute.map(|m| format!("{:02}:{:02}", m / 60, m % 60))).with("level", t.level as f32)
                        .with("part_of", &t.part_of).with("theirs", !t.mine).with("given", t.given).with("late", t.late).with("ticked", t.just_ticked);
                    if words { x.with("text", &t.text).with("note_title", &t.note_title) } else { x }
                }).collect()));
            }
            "dated" => {
                let (folder, days) = (m.get("folder").str(), m.get("from").num() as i32..=m.get("to").num() as i32);
                let of = |note: &str| p.notes.iter().find(|n| n.0.id == note).map(|n| n.0.folder.as_str()).unwrap_or_default();
                let mut out: BTreeMap<(Day, &str, char), String> = BTreeMap::new();
                let notes = p.notes.iter().filter_map(|(n, _)| Some((n.day?, n.folder.as_str(), 'n', &n.id)));
                let tasks = p.tasks.iter().filter(|t| t.part_of.is_empty() && !t.done).filter_map(|t| Some((t.day?, of(&t.note), 't', &t.id)));
                for (day, f, kind, id) in notes.chain(tasks).filter(|x| days.contains(&x.0.0) && (folder.is_empty() || x.1 == folder)) { out.entry((day, f, kind)).or_default().push_str(&format!(" {kind}{id}")) }
                return ok(out.into_iter().map(|((d, f, kind), l)| format!("{}:{}:{kind}{l}", d.0, place(f))).collect::<Vec<_>>());
            }
            "places" => {
                let mut out: BTreeMap<&str, [bool; 2]> = BTreeMap::new();
                for (n, _) in &p.notes {
                    let tasks = p.tasks.iter().any(|t| t.note == n.id && t.day.is_some());
                    if n.day.is_some() || tasks { let x = out.entry(&n.folder).or_default(); *x = [x[0] || n.day.is_some(), x[1] || tasks] }
                }
                return ok(Json::List(out.into_iter().map(|(f, [notes, tasks])| Json::map().with("id", place(f)).with("notes", notes).with("tasks", tasks)).collect()));
            }
            "events" => {
                let days = m.get("from").num() as i32..=m.get("to").num() as i32;
                let here = p.events.iter().filter(|e| days.contains(&e.day.0));
                if m.get("text").is() { return ok(Json::List(here.map(|e| Json::map().with("event", &e.id).with("day", e.day).with("time", e.minute.map(|m| format!("{:02}:{:02}", m / 60, m % 60))).with("title", &e.title).with("at", &e.at).with("calendar", &e.calendar)).collect())) }
                let mut out: BTreeMap<Day, String> = BTreeMap::new();
                for e in here { out.entry(e.day).or_default().push_str(&format!(" {}", e.id)) }
                return ok(out.into_iter().map(|(d, l)| format!("{}::e{l}", d.0)).collect::<Vec<_>>());
            }
            "people" => {
                let (folder, words, most) = (m.get("folder").str(), m.get("words").str().to_lowercase(), m.get("most").num() as usize);
                let mut all: Vec<&Contact> = p.people.iter().filter(|c| {
                    let all = format!("{} {} {} {}", c.name, c.does, c.phone, c.mail).to_lowercase();
                    (folder.is_empty() || c.folder == folder) && words.split_whitespace().all(|w| all.contains(w))
                }).collect();
                all.sort_by_key(|c| c.name.to_lowercase());
                return ok(Json::List(all.into_iter().take(if most == 0 { usize::MAX } else { most }).map(Contact::json).collect()));
            }
            "add_person" => {
                let id = format!("p{}", p.people.len() + 1);
                p.people.push(Contact { id: id.clone(), ..Contact::read(&m) });
                p.did.push(m);
                return ok(id);
            }
            "change_person" => for c in p.people.iter_mut().filter(|c| c.id == m.get("person").str()) {
                (c.does, c.phone, c.mail) = (m.get("does").str().into(), m.get("phone").str().into(), m.get("mail").str().into());
            },
            "understood" => return ok(p.understood.iter().find(|u| m.get("text").str().contains(&u.0)).map_or(Json::Null, |(_, u)| Json::map().with("words", &u.words).with("repeats", u.repeats))),
            "tick" => for t in p.tasks.iter_mut().filter(|t| t.id == m.get("task").str()) { t.done = m.get("done").is() },
            "settle" => p.tasks.iter_mut().for_each(|t| t.just_ticked = false),
            "web" => {
                let url = m.get("url").str();
                return match p.web.iter().find(|w| url.starts_with(&w.0)) { Some((_, Ok(t))) => ok(t), Some((_, Err(e))) => no(e), None => no("Nothing answers there. Say what does with Test::web.") };
            }
            "new_note" => {
                let id = format!("n{}", p.notes.len() + 1);
                let n = Note { id: id.clone(), title: m.get("title").str().into(), folder: m.get("folder").str().into(), tags: super::ids(m.get("tags")), day: Day::parse(m.get("date").str()), ..Note::default() };
                p.notes.push((n, m.get("text").str().into()));
                p.did.push(m);
                return ok(id);
            }
            "append" => if let Some(n) = p.notes.iter_mut().find(|n| n.0.id == note) { n.1 = format!("{}\n\n{}", n.1, m.get("text").str()) },
            "replace" => if let Some(n) = p.notes.iter_mut().find(|n| n.0.id == note) { n.1 = n.1.replacen(m.get("old").str(), m.get("new").str(), 1) },
            _ => {}
        }
        p.did.push(m);
        ok(true)
    })
}

/// A plugin that is being tried. It begins with nothing kept and no notes.
pub struct Test<P> {
    it: Option<P>,
    day: Day,
    minute: u32,
    width: f32,
    block: Option<String>,
}

impl<P: Plugin> Default for Test<P> {
    fn default() -> Self {
        Test::new()
    }
}

impl<P: Plugin> Test<P> {
    pub fn new() -> Test<P> {
        NOW.set(Pretend { fields: Json::map(), ..Pretend::default() });
        Test { it: None, day: Day::new(2026, 12, 28), minute: 9 * 60, width: 640.0, block: None }
    }

    /// Sandstone was closed and opened again. What it keeps is there, and everything else begins anew.
    pub fn again(&mut self) {
        self.it = None;
    }

    /// The time it is, in minutes after midnight.
    pub fn minute(&mut self, m: u32) {
        self.minute = m;
    }

    /// The day it is.
    pub fn day(&mut self, d: Day) {
        self.day = d;
    }

    /// A phone has about 350.
    pub fn width(&mut self, w: f32) {
        self.width = w;
    }

    /// From here on it is a block in a note, which keeps these words.
    pub fn block(&mut self, text: &str) {
        self.block = Some("b1".into());
        NOW.with_borrow_mut(|p| p.text = text.into());
    }

    /// What the block keeps now.
    pub fn block_text(&self) -> String {
        NOW.with_borrow(|p| p.text.clone())
    }

    /// Something that was kept before.
    pub fn kept(&mut self, key: &str, v: impl Into<Json>) {
        NOW.with_borrow_mut(|p| p.kept.insert(key.into(), v.into()));
    }

    pub fn load(&self, key: &str) -> Json {
        NOW.with_borrow(|p| p.kept.get(key).cloned().unwrap_or_default())
    }

    pub fn note(&mut self, n: Note, text: &str) {
        NOW.with_borrow_mut(|p| p.notes.push((n, text.into())));
    }

    /// Somebody in People.
    pub fn person(&mut self, c: Contact) {
        NOW.with_borrow_mut(|p| p.people.push(c));
    }

    /// Somebody else takes this off a canvas, with the arrows to it. Your plugin hears of it with the next [`Test::changed`].
    pub fn takes_off(&mut self, canvas: &str, id: &str) {
        NOW.with_borrow_mut(|p| for c in p.canvases.iter_mut().filter(|c| c.0.id == canvas) {
            c.1.retain(|t| t.id != id && !matches!(&t.is, crate::Kind::Arrow { from, to, .. } if from == id || to == id));
        });
    }

    /// A canvas with these on it.
    pub fn canvas(&mut self, c: Canvas, on: Vec<Thing>) {
        NOW.with_borrow_mut(|p| p.canvases.push((c, on)));
    }

    /// A checkbox in some note.
    pub fn task(&mut self, t: Task) {
        NOW.with_borrow_mut(|p| p.tasks.push(t));
    }

    /// Something in a calendar that was connected. Its id begins with `e`.
    pub fn event(&mut self, e: Appointment) {
        NOW.with_borrow_mut(|p| p.events.push(e));
    }

    /// What a [`month`](crate::month) has on this day: the ids with a letter before each, and the words of your own entries.
    pub fn on_day(&mut self, day: Day) -> Vec<String> {
        let mut out = Vec::new();
        on_days(&self.draw(), false, &mut out);
        out.into_iter().filter(|x| x.0 == day).map(|x| x.1).collect()
    }

    /// What [`coming`](crate::coming) has in it, with the days, in no order.
    pub fn coming(&mut self) -> Vec<(Day, String)> {
        let mut out = Vec::new();
        on_days(&self.draw(), true, &mut out);
        out
    }

    /// What Sandstone reads in words that have these in them.
    pub fn understands(&mut self, words: &str, u: Understood) {
        NOW.with_borrow_mut(|p| p.understood.push((words.into(), u)));
    }

    /// What is in a list on the screen, from the top. A task has `task`, `level` and `from`, and the name of a note has `note`.
    pub fn listed(&mut self, key: &str) -> Vec<Json> {
        let d = self.draw();
        let l = all(&d).into_iter().find(|p| p.get("is").str() == "list" && p.get("key").str() == key).unwrap_or_else(|| panic!("there is no list {key:?}"));
        l.get("in").list().iter().map(|x| crate::piece::whole(x.clone())).collect()
    }

    /// The board of this folder, or of all of them when it is empty.
    pub fn board(&mut self, folder: &str, b: Board) {
        NOW.with_borrow_mut(|p| p.boards.push((folder.into(), b)));
    }

    /// The board of this folder as it is now.
    pub fn on_board(&self, folder: &str) -> Board {
        NOW.with_borrow(|p| p.boards.iter().find(|b| b.0 == folder).map(|b| b.1.clone()).unwrap_or_default())
    }

    /// Somebody chose this folder for the page.
    pub fn folder(&mut self, id: &str) {
        NOW.with_borrow_mut(|p| p.folder = id.into());
        self.changed();
    }

    /// Drops a card on a lane, above another one or last.
    pub fn drops(&mut self, what: &str, lane: &str, before: Option<&str>) {
        let d = self.draw();
        assert!(all(&d).iter().any(|p| p.get("is").str() == "lane" && p.get("key").str() == lane), "there is no lane {lane:?}");
        self.tell(Json::map().with("is", "drop").with("what", what).with("on", lane).with("before", before));
    }

    /// What is on a canvas now.
    pub fn on_canvas(&self, id: &str) -> Vec<Thing> {
        NOW.with_borrow(|p| p.canvases.iter().find(|c| c.0.id == id).map(|c| c.1.clone()).unwrap_or_default())
    }

    /// Addresses that begin with this give that answer.
    pub fn web(&mut self, url: &str, answer: Result<&str, &str>) {
        NOW.with_borrow_mut(|p| p.web.push((url.into(), answer.map(str::to_owned).map_err(str::to_owned))));
    }

    /// The person doesn't allow this, by its name in the guide, such as `notes` or `web`.
    pub fn not_allowed(&mut self, what: &str) {
        NOW.with_borrow_mut(|p| p.no.push(what.into()));
    }

    fn tell(&mut self, m: Json) -> Json {
        let fields = NOW.with_borrow(|p| p.fields.clone());
        self.tell_with(m, fields)
    }

    fn tell_with(&mut self, m: Json, fields: Json) -> Json {
        let time = format!("{:02}:{:02}", self.minute / 60, self.minute % 60);
        let now = Json::map().with("day", self.day).with("time", time).with("seconds", f64::from(self.day.0) * 86_400.0 + f64::from(self.minute) * 60.0);
        let (text, folder) = NOW.with_borrow(|p| (p.text.clone(), p.folder.clone()));
        let place = Json::map().with("block", self.block.clone()).with("width", self.width).with("height", if self.block.is_some() { 0.0 } else { 700.0 }).with("phone", self.width < 500.0).with("text", text).with("folder", folder);
        super::heard(&mut self.it, &m.with("now", now).with("place", place).with("fields", fields))
    }

    /// As it is drawn now.
    pub fn draw(&mut self) -> Json {
        self.tell(Json::map().with("is", "draw").with("again", true))
    }

    /// Presses what is called this. It has to be on the screen.
    pub fn press(&mut self, what: &str) {
        let d = self.draw();
        // The name of a column over notes as rows.
        let head = |p: &Json| p.get("is").str() == "notes" && ["title", "status", "date", "edited"].iter().any(|c| what.strip_suffix(c).and_then(|w| w.strip_suffix(' ')).is_some_and(|w| w == p.get("on").str() && !w.is_empty()));
        assert!(all(&d).iter().any(|p| p.get("on").str() == what || head(p)), "nothing on the screen has .on({what:?}). There is {:?}", all(&d).iter().map(|p| p.get("on").str()).filter(|o| !o.is_empty()).collect::<Vec<_>>());
        // A field that clears is empty by the time the plugin hears what was in it.
        let fields = NOW.with_borrow_mut(|p| {
            let had = p.fields.clone();
            for f in all(&d).iter().filter(|x| x.get("clears").is() && x.get("on").str() == what) { p.fields.set(f.get("key").str(), "") }
            had
        });
        self.tell_with(Json::map().with("is", "press").with("what", what), fields);
    }

    pub fn write(&mut self, field: &str, words: &str) {
        let d = self.draw();
        assert!(all(&d).iter().any(|p| p.get("is").str() == "field" && p.get("key").str() == field), "there is no field {field:?} on the screen");
        NOW.with_borrow_mut(|p| p.fields.set(field, words));
        if all(&d).iter().any(|p| p.get("key").str() == field && p.get("live").is()) { self.tell(Json::map().with("is", "write").with("what", field)); }
    }

    pub fn command(&mut self, id: &str) {
        self.tell(Json::map().with("is", "command").with("what", id));
    }

    pub fn drop(&mut self, what: &str, on: &str) {
        self.tell(Json::map().with("is", "drop").with("what", what).with("on", on));
    }

    /// Moves something on a stage. It has to be there, with `.moves()`.
    pub fn moves(&mut self, key: &str, x: f32, y: f32) {
        let d = self.draw();
        assert!(all(&d).iter().any(|p| p.get("key").str() == key && p.get("moves").is()), "nothing called {key:?} can be moved");
        self.tell(Json::map().with("is", "moved").with("list", Json::List(vec![Json::map().with("key", key).with("x", x).with("y", y)])));
    }

    /// Pulls an arrow on a stage.
    pub fn joins(&mut self, from: &str, to: &str) {
        self.tell(Json::map().with("is", "joined").with("from", from).with("to", to));
    }

    /// Pulls an arrow on a stage from one thing to an empty place.
    pub fn pulls(&mut self, from: &str, x: f32, y: f32) {
        self.tell(Json::map().with("is", "pulled").with("from", from).with("x", x).with("y", y));
    }

    /// Presses on a thing that was chosen already, this far from its corner.
    pub fn again_on(&mut self, key: &str, x: f32, y: f32) {
        self.tell(Json::map().with("is", "again").with("what", key).with("x", x).with("y", y));
    }

    /// Presses Tab in a field, which needs `.tabs()`.
    pub fn next(&mut self, field: &str) {
        self.tell(Json::map().with("is", "next").with("what", field));
    }

    /// Presses Escape in a field, which needs `.plain()`.
    pub fn done(&mut self, field: &str) {
        self.tell(Json::map().with("is", "done").with("what", field));
    }

    /// Somebody wants to see this canvas.
    pub fn shows(&mut self, canvas: &str) {
        self.tell(Json::map().with("is", "show").with("what", canvas));
    }

    /// Presses twice on an empty place of a stage.
    pub fn place(&mut self, x: f32, y: f32) {
        self.tell(Json::map().with("is", "place").with("x", x).with("y", y));
    }

    /// Chooses these on a stage.
    pub fn chooses(&mut self, keys: &[&str]) {
        self.tell(Json::map().with("is", "chosen").with("list", keys.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>()));
    }

    /// Pulls something on a stage at its right lower corner until it is this large.
    pub fn sizes(&mut self, key: &str, w: f32, h: f32) {
        let d = self.draw();
        assert!(all(&d).iter().any(|p| p.get("key").str() == key && (p.get("sizes").is() || p.get("sizes").list().len() == 2)), "nothing called {key:?} can get another size");
        let at = all(&d).iter().find(|p| p.get("key").str() == key).map(|p| p.get("at").clone()).unwrap_or(Json::Null);
        self.tell(Json::map().with("is", "sized").with("list", Json::List(vec![Json::map().with("key", key).with("x", at.at(0).num()).with("y", at.at(1).num()).with("w", w).with("h", h)])));
    }

    /// Presses twice on a side of these, for their usual size.
    pub fn usual(&mut self, keys: &[&str]) {
        self.tell(Json::map().with("is", "usual").with("list", keys.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>()));
    }

    /// Draws a line by hand on a stage with `.pen()`.
    pub fn draws(&mut self, points: &[(f32, f32)]) {
        let d = self.draw();
        assert!(all(&d).iter().any(|p| p.get("pen").is()), "no stage has .pen()");
        self.tell(Json::map().with("is", "drawn").with("list", Json::List(points.iter().map(|p| Json::from(vec![p.0, p.1])).collect())));
    }

    /// Presses twice on something on a stage.
    pub fn enters(&mut self, key: &str) {
        self.tell(Json::map().with("is", "enter").with("what", key));
    }

    /// One of the shortcuts on a stage: `copy cut double undo redo`, with these chosen.
    pub fn does(&mut self, what: &str, keys: &[&str]) {
        self.tell(Json::map().with("is", what).with("list", keys.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>()));
    }

    pub fn pastes(&mut self, words: &str) {
        self.tell(Json::map().with("is", "paste").with("text", words));
    }

    /// Puts these pictures on a stage, with their middle here.
    pub fn pictures(&mut self, all: &[crate::Photo], x: f32, y: f32) {
        let d = self.draw();
        assert!(super::testing::all(&d).iter().any(|p| p.get("pictures").is()), "no stage has .pictures()");
        let list = all.iter().map(|p| Json::map().with("file", &p.file).with("name", &p.name).with("w", f64::from(p.w)).with("h", f64::from(p.h))).collect();
        self.tell(Json::map().with("is", "pictures").with("list", Json::List(list)).with("x", x).with("y", y));
    }

    /// Presses Delete with these chosen.
    pub fn removes(&mut self, keys: &[&str]) {
        self.tell(Json::map().with("is", "remove").with("list", keys.iter().map(|k| (*k).to_owned()).collect::<Vec<_>>()));
    }

    /// Notes, or what it keeps, changed elsewhere.
    pub fn changed(&mut self) {
        self.tell(Json::map().with("is", "changed"));
    }

    /// Somebody looks at something else, or closes Sandstone.
    pub fn closes(&mut self) {
        self.tell(Json::map().with("is", "closed"));
    }

    /// Time passed.
    pub fn time(&mut self) {
        self.tell(Json::map().with("is", "time"));
    }

    /// Whether these words are on the screen.
    pub fn says(&mut self, words: &str) -> bool {
        self.words().contains(words)
    }

    /// All words on the screen, one line for each piece.
    pub fn words(&mut self) -> String {
        let d = self.draw();
        all(&d).iter().map(|p| p.get("text").str()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n")
    }

    /// What it did, by its name in the guide: `say`, `append`, `remind`.
    pub fn did(&self, what: &str) -> Vec<Json> {
        NOW.with_borrow(|p| p.did.iter().filter(|d| d.get("do").str() == what).cloned().collect())
    }
}

/// Every piece of a drawing.
fn all(p: &Json) -> Vec<&Json> {
    let mut out = vec![p];
    out.extend(p.get("in").list().iter().flat_map(all));
    out
}
