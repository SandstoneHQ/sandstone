//! Reminders. Sandstone works out what comes next and hands that to the system, which says it at the right time, also
//! when Sandstone is closed and there is no connection. A Mac takes them as notifications for later. On Android a small
//! part of the app reads them from a file, see `android/kotlin`. Elsewhere they come while Sandstone is open.
//!
//! A task with an hour comes at that hour, and an event some minutes before it begins. What only has a day comes together in the morning.

use std::path::PathBuf;
use std::sync::Mutex;

use rune::{El, Tx, Waker, col, el, row, text};
use rune_notify::Permission;

use crate::app::App;
use crate::apps::tasks::{self, Tick};
use crate::apps::{Id, Page};
use crate::library::title;
use crate::plan::{self, MOST, Now, Plan};
use crate::store::Write;
use crate::theme::{self, Theme};
use crate::times::Remind as Bell;
use crate::{editor, ui, when};

/// A Mac and an iPhone keep 64 for each app.
const KEPT: usize = 60;
/// So far ahead they are worked out, in days, for a device that nobody opens Sandstone on.
const AHEAD: i32 = 30;
/// Of one that comes back.
const TIMES: usize = 14;
/// The hours to choose from for the morning.
const MORNINGS: [u16; 4] = [7 * 60, 8 * 60, 9 * 60, 10 * 60];

pub const DONE: &str = "done";
pub const HOUR: &str = "hour";

/// One that is to come. Its time is that on the wall, wherever the device is then.
#[derive(Clone, Debug, PartialEq)]
pub struct Due {
    pub day: i32,
    pub minute: u16,
    pub title: String,
    pub body: String,
    /// The task. None for those of a day together.
    pub task: Option<(u64, u64)>,
    /// The event or the card, and the day on which that time of it begins.
    pub note: Option<(u64, i32)>,
    /// The plugin that asked for it, and its own name for it.
    pub plug: String,
}

impl Due {
    /// The name the system knows it by. Whoever answers it gives this back.
    pub fn id(&self) -> String {
        match self.task {
            Some((note, block)) => format!("task.{note:x}.{block:x}.{}.{}", self.day, self.minute),
            None if let Some((note, start)) = self.note => format!("note.{note:x}.{start}.{}.{}", self.day, self.minute),
            None if !self.plug.is_empty() => format!("plug.{}.{}.{}", self.day, self.minute, self.plug),
            None => format!("day.{}", self.day),
        }
    }

    fn at(&self, now: Now) -> i64 {
        now.start(self.day) + i64::from(self.minute) * 60
    }

    fn line(&self) -> String {
        let flat = |s: &str| s.replace(['\t', '\n', '\r'], " ");
        format!("{}\t{}\t{}\t{}\t{}\n", self.day, self.minute, self.id(), flat(&self.title), flat(&self.body))
    }

    fn read(line: &str) -> Option<Due> {
        let p: Vec<&str> = line.split('\t').collect();
        let [day, minute, id, title, body] = p[..] else { return None };
        Some(Due { day: day.parse().ok()?, minute: minute.parse().ok()?, title: title.into(), body: body.into(), task: task_of(id).map(|t| (t.0, t.1)), note: note_of(id), plug: plug_of(id).unwrap_or_default().into() })
    }
}

/// The note, the task and the day that a name is about.
fn task_of(id: &str) -> Option<(u64, u64, i32)> {
    let mut p = id.strip_prefix("task.")?.split('.');
    Some((u64::from_str_radix(p.next()?, 16).ok()?, u64::from_str_radix(p.next()?, 16).ok()?, p.next()?.parse().ok()?))
}

/// The event that a name is about, and the day on which it begins.
fn note_of(id: &str) -> Option<(u64, i32)> {
    let mut p = id.strip_prefix("note.")?.split('.');
    Some((u64::from_str_radix(p.next()?, 16).ok()?, p.next()?.parse().ok()?))
}

/// The plugin that a name is about, and what that calls it.
fn plug_of(id: &str) -> Option<&str> {
    id.strip_prefix("plug.")?.splitn(3, '.').nth(2)
}

enum News {
    /// Somebody pressed one, or a button on it: its name, the button, and when.
    Answer(String, Option<String>, i64),
    Allowed(Permission),
}

/// What the system tells on a thread of its own.
static NEWS: Mutex<Vec<News>> = Mutex::new(Vec::new());
static WAKE: Mutex<Option<Waker>> = Mutex::new(None);

fn tell(n: News) {
    NEWS.lock().unwrap_or_else(|e| e.into_inner()).push(n);
    if let Some(w) = &*WAKE.lock().unwrap_or_else(|e| e.into_inner()) {
        w();
    }
}

/// Before the window opens, so that the press that started Sandstone isn't lost.
pub fn listen() {
    rune_notify::prepare();
    rune_notify::on_click(|c| tell(News::Answer(c.id.clone(), c.action().map(str::to_owned), when::now())));
}

pub struct Remind {
    pub on: bool,
    /// When those come that only have a day.
    pub morning: u16,
    /// What the system says about it. None until it was asked.
    pub allowed: Option<Permission>,
    /// In tests they are worked out as well, and nothing leaves the app.
    pub trying: bool,
    pub next: Vec<Due>,
    /// Said by now, and not done.
    pub said: Vec<Due>,
    /// To be said once more: the task, and when.
    again: Vec<(u64, i64)>,
    look_at: Option<f64>,
    day: i32,
    written: String,
    file: Option<PathBuf>,
    asked: bool,
    /// Look whether something was ticked on a notification while Sandstone was away.
    back: bool,
    /// Where to go once the note is open.
    pub(crate) then: Option<(u64, u64)>,
}

impl Remind {
    /// `on 540 1f:1799400000`, as it is kept on this device: whether, when in the morning, and those to be said again.
    pub fn read(kept: Option<&str>) -> Remind {
        let mut p = kept.unwrap_or_default().split(' ');
        let (on, morning) = (p.next() != Some("off"), p.next().and_then(|m| m.parse().ok()));
        let again = p.filter_map(|x| x.split_once(':')).filter_map(|(b, at)| Some((u64::from_str_radix(b, 16).ok()?, at.parse().ok()?))).collect();
        Remind {
            on, morning: morning.filter(|m| *m < 1440).unwrap_or(MORNINGS[2]), allowed: None, trying: false, next: Vec::new(), said: Vec::new(), again,
            look_at: None, day: 0, written: String::new(), file: None, asked: false, back: true, then: None,
        }
    }
}

/// An event or a card that somebody is reminded of.
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub note: u64,
    pub title: String,
    /// The day on which it begins.
    pub start: i32,
    /// When it is said. Without a minute it comes with the others of that morning.
    pub day: i32,
    pub minute: Option<u16>,
    pub body: String,
    /// It has to be done by then, and doesn't happen then.
    pub card: bool,
}

/// The events and cards of the next days that are for `me`, or for nobody.
fn things(s: &App, me: i64, now: Now) -> Vec<Thing> {
    let aside = s.left_out(None);
    let today = i64::from(now.day());
    let mut out = Vec::new();
    for h in s.notes.iter().filter(|h| h.trashed.is_none() && h.times.remind != Bell::Never && !aside.has(h)) {
        let Some(d) = h.date else { continue };
        // One that is far away or long over is most of them.
        if d.day > today + i64::from(AHEAD) + 30 || d.day < today && !h.times.again() || !h.people.is_empty() && !h.people.iter().any(|p| p.who == me) { continue }
        let card = crate::details::date_name(s, h) == "Due date" && h.times.is_none();
        if card && s.column(h).is_some_and(|c| c.stage == crate::stage::Stage::Done) { continue }
        for start in h.times.starts(d, today, today + i64::from(AHEAD) + 30).into_iter().filter(|x| *x >= today).take(TIMES) {
            let before = match h.times.remind { Bell::Before(n) => n, _ if d.minute.is_some() && !card => crate::times::USUAL, _ => 0 };
            // Without an hour it counts from the morning, so only whole days are taken off.
            let (day, minute) = match d.minute {
                Some(m) => { let at = start * 1440 + i64::from(m) - i64::from(before); (at.div_euclid(1440), Some(at.rem_euclid(1440) as u16)) }
                None => (start - i64::from(before / 1440), None),
            };
            let when = match start - day { 0 => "Today".to_owned(), 1 => "Tomorrow".to_owned(), _ => when::day_words(start, day) };
            let body = h.times.hours(d).map_or(when.clone(), |x| if card { format!("Due {} {x}", when.to_lowercase()) } else if day == start { x } else { format!("{when}, {x}") });
            if let (Ok(start), Ok(day)) = (i32::try_from(start), i32::try_from(day)) { out.push(Thing { note: h.id, title: title(h).to_owned(), start, day, minute, body, card }) }
        }
    }
    out
}

/// What there is on a morning.
enum Early { Task(u64, u64), Note(Thing) }

/// "2 tasks, 1 event and 1 card today".
fn early_title(all: &[(String, Early)]) -> String {
    let n = |f: fn(&Early) -> bool, one: &str| { let n = all.iter().filter(|x| f(&x.1)).count(); (n > 0).then(|| format!("{n} {one}{}", if n == 1 { "" } else { "s" })) };
    // What is said a day or more before isn't today.
    let parts: Vec<String> = [n(|x| matches!(x, Early::Task(..)), "task"), n(|x| matches!(x, Early::Note(t) if !t.card && t.start == t.day), "event"), n(|x| matches!(x, Early::Note(t) if t.card && t.start == t.day), "card")].into_iter().flatten().collect();
    let ahead = n(|x| matches!(x, Early::Note(t) if t.start != t.day), "event");
    let today = match &parts[..] { [] => None, [a] => Some(a.clone()), [a, b] => Some(format!("{a} and {b}")), [a, b @ .., c] => Some(format!("{a}, {} and {c}", b.join(", "))) }.map(|x| x + " today");
    match (today, ahead) { (Some(t), Some(a)) => format!("{t}, {a} soon"), (Some(t), None) => t, (None, Some(a)) => format!("{a} soon"), (None, None) => String::new() }
}

/// What comes next, the first first. `name` gives the title of a note that somebody can write in.
pub fn coming(all: &[Tick], things: Vec<Thing>, name: impl Fn(u64) -> Option<String>, me: i64, now: Now, morning: u16) -> Vec<Due> {
    let today = now.day();
    let mut out: Vec<Due> = Vec::new();
    // Those of a day that have no hour.
    let mut days: std::collections::BTreeMap<i32, Vec<(String, Early)>> = std::collections::BTreeMap::new();
    for x in things {
        match x.minute {
            Some(minute) => out.push(Due { day: x.day, minute, title: x.title, body: x.body, task: None, note: Some((x.note, x.start)), plug: String::new() }),
            None => days.entry(x.day).or_default().push((x.title.clone(), Early::Note(x))),
        }
    }
    let mut late = 0;
    let mut a = 0;
    while a < all.len() {
        let r = tasks::note_of(all, a);
        a = r.end;
        let Some(note) = name(all[r.start].note) else { continue };
        let (kinds, at) = tasks::list(&all[r.clone()]);
        for (t, i) in all[r].iter().zip(at) {
            let p: Plan = tasks::plan_in(kinds[i]);
            let Some(first) = p.due(today) else { continue };
            let who = plan::people(&kinds, i);
            // What is for nobody is for everybody.
            if who != [0; MOST] && !who.contains(&me) || t.data.text.trim().is_empty() || plan::ticked(&kinds, i, now) {
                continue;
            }
            if first < today {
                late += 1;
            }
            let mut d = first;
            for _ in 0..TIMES {
                if d > today + AHEAD {
                    break;
                }
                let words = t.data.text.trim();
                match p.minute {
                    Some(minute) => out.push(Due { day: d, minute, title: words.into(), body: note.clone(), task: Some((t.note, t.data.id)), note: None, plug: String::new() }),
                    None => days.entry(d).or_default().push((words.into(), Early::Task(t.note, t.data.id))),
                }
                match p.every.filter(|e| !e.after()).map(|e| e.next(d)).filter(|n| *n > d) {
                    Some(n) => d = n,
                    None => break,
                }
            }
        }
    }
    days.retain(|d, _| now.start(*d) + i64::from(morning) * 60 > now.at);
    for (n, (day, all)) in days.into_iter().enumerate() {
        let more = if n == 0 && late > 0 { format!(". {late} late") } else { String::new() };
        out.push(match &all[..] {
            [(one, Early::Task(note, block))] => Due { day, minute: morning, title: one.clone(), body: format!("Today{more}"), task: Some((*note, *block)), note: None, plug: String::new() },
            [(one, Early::Note(x))] => Due { day, minute: morning, title: one.clone(), body: format!("{}{}{more}", if x.card { "Due " } else { "" }, if x.card { x.body.to_lowercase() } else { x.body.clone() }), task: None, note: Some((x.note, x.start)), plug: String::new() },
            _ => Due { day, minute: morning, title: early_title(&all), body: in_words(&all.iter().map(|x| x.0.as_str()).collect::<Vec<_>>()) + &more, task: None, note: None, plug: String::new() },
        });
    }
    out.retain(|x| x.at(now) > now.at);
    out.sort_by(|a, b| (a.day, a.minute, &a.title).cmp(&(b.day, b.minute, &b.title)));
    out.truncate(KEPT);
    out
}

/// The name of something in the middle of a sentence.
pub fn brief(s: &str) -> String {
    if s.chars().count() > 40 { s.chars().take(39).collect::<String>().trim_end().to_owned() + "\u{2026}" } else { s.to_owned() }
}

/// "Bins, Oven and 3 more".
fn in_words(all: &[&str]) -> String {
    match all {
        [] => String::new(),
        [a] => brief(a),
        [a, b] => format!("{} and {}", brief(a), brief(b)),
        [a, b, c] => format!("{}, {} and {}", brief(a), brief(b), brief(c)),
        [a, b, rest @ ..] => format!("{}, {} and {} more", brief(a), brief(b), rest.len()),
    }
}

/// When Sandstone opens.
pub fn start(s: &mut App, w: Waker) {
    *WAKE.lock().unwrap_or_else(|e| e.into_inner()) = Some(w);
    if !s.installed {
        return;
    }
    let file = s.opened.with_file_name("reminders");
    // What it said while Sandstone was closed goes away once that is done.
    let had = std::fs::read_to_string(&file).unwrap_or_default();
    let now = s.wall();
    s.remind.said = had.lines().filter_map(Due::read).filter(|x| x.at(now) <= now.at).collect();
    (s.remind.file, s.remind.written) = (Some(file), had);
    s.remind.look_at = Some(0.0);
    rune_notify::permission(|p| tell(News::Allowed(p)));
}

/// Somebody looks at Sandstone again.
pub fn back(s: &mut App) {
    s.remind.back = true;
    s.remind.look_at.get_or_insert(0.0);
    if s.installed {
        rune_notify::permission(|p| tell(News::Allowed(p)));
    }
}

/// The clock on the wall is another one, so each has another moment.
pub fn again(s: &mut App, clock: f64) {
    s.remind.look_at = Some(clock);
}

/// Asks the system whether it may show something, once.
pub fn allow(s: &mut App) {
    if s.installed && !std::mem::replace(&mut s.remind.asked, true) {
        rune_notify::request_permission(|p| tell(News::Allowed(p)));
    }
}

/// Somebody gave a task a day, so now it is clear what the system's question is about.
pub fn wanted(s: &mut App) {
    if s.remind.on { allow(s) }
}

fn keep(s: &mut App) {
    let k = &mut s.remind;
    k.look_at = Some(0.0);
    let again: String = k.again.iter().map(|(b, at)| format!(" {b:x}:{at}")).collect();
    s.saver.write(Write::Setting("remind", format!("{} {}{again}", if k.on { "on" } else { "off" }, k.morning)));
}

pub fn poll(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    if !s.installed && !s.remind.trying {
        return false;
    }
    let mut shown = false;
    let now = s.wall();
    if s.saver.touched() || s.remind.day != now.day() {
        // Not after every letter.
        s.remind.look_at = Some(clock + 1.5);
        s.remind.day = now.day();
    }
    if std::mem::take(&mut s.remind.back) {
        took(s);
    }
    // They wait for the tasks, which are read when Sandstone opens.
    if s.apps.tasks.read {
        for n in std::mem::take(&mut *NEWS.lock().unwrap_or_else(|e| e.into_inner())) {
            match n {
                News::Answer(id, what, at) => answer(s, &id, what.as_deref(), at, tx),
                News::Allowed(p) => s.remind.allowed = Some(p),
            }
            shown = true;
        }
    }
    if let Some((note, block)) = s.remind.then
        && s.loading.is_none()
    {
        s.remind.then = None;
        if s.open.as_ref().is_some_and(|h| h.id == note) && let Some(end) = s.doc.get(block).map(|b| b.edit.text.len()) {
            s.doc.caret(block, end);
            tx.scroll_into_view(editor::field_key(block));
            shown = true;
        }
    }
    if let Some(at) = s.remind.look_at {
        if clock + 1e-4 < at {
            tx.wake_at(at);
        } else {
            s.remind.look_at = None;
            s.ask_tasks();
        }
    }
    // Those whose time has come.
    while let Some(x) = s.remind.next.first() && x.at(now) <= now.at {
        let x = s.remind.next.remove(0);
        #[cfg(not(any(target_os = "macos", target_os = "android")))]
        if s.installed {
            say(&x);
        }
        s.remind.said.push(x);
    }
    if let Some(x) = s.remind.next.first() {
        // Again after an hour, because the computer may have slept and its clock may have been set.
        tx.wake_at(clock + ((x.at(now) - now.at) as f64).clamp(0.2, 3600.0));
    }
    shown
}

/// The tasks were read again.
pub fn look(s: &mut App) {
    if !s.installed && !s.remind.trying || s.is_client() {
        return;
    }
    let now = s.wall();
    let me = s.me().map_or(0, |m| m.id);
    let mut next = if s.remind.on {
        coming(&s.apps.tasks.all, things(s, me, now), |id| s.note(id).filter(|h| s.may_edit(h)).map(|h| title(h).to_owned()), me, now, s.remind.morning)
    } else {
        Vec::new()
    };
    let all = &s.apps.tasks.all;
    let done = tasks::done(all, now);
    let open = |block: u64| all.iter().zip(&done).find(|(t, done)| t.data.id == block && !**done).map(|x| x.0);
    s.remind.again.retain(|(block, at)| *at > now.at && open(*block).is_some());
    for (block, at) in &s.remind.again {
        let (Some(t), wall) = (open(*block), Now { at: *at, ..now }) else { continue };
        if s.remind.on {
            next.push(Due { day: wall.day(), minute: wall.minute(), title: t.data.text.trim().into(), body: s.note(t.note).map_or("", title).into(), task: Some((t.note, *block)), note: None, plug: String::new() });
        }
    }
    if s.remind.on {
        next.extend(s.plugs.reminders.iter().filter(|r| r.1.day <= now.day() + AHEAD).filter_map(|(id, r)| {
            let name = s.plugs.get(id.split(' ').next()?)?.about.name.clone();
            let x = Due { day: r.day, minute: r.minute, title: r.words.clone(), body: name, task: None, note: None, plug: id.clone() };
            (x.at(now) > now.at).then_some(x)
        }));
    }
    next.sort_by_key(|x| (x.day, x.minute));
    next.truncate(KEPT);
    // What was said and is done by now, here or on another device, doesn't have to be read any more.
    let over = |x: &Due| match x.task {
        Some((_, block)) => open(block).is_none_or(|t| tasks::plan_in(t.data.kind).due(now.day()).is_none_or(|d| d > now.day())),
        None => x.day < now.day(),
    };
    let (gone, said) = std::mem::take(&mut s.remind.said).into_iter().partition(over);
    s.remind.said = said;
    let gone: Vec<Due> = gone;
    if s.installed && !gone.is_empty() {
        let ids: Vec<String> = gone.iter().map(Due::id).collect();
        rune_notify::remove(&ids.iter().map(String::as_str).collect::<Vec<_>>());
    }
    s.remind.next = next;
    hand_over(s);
}

impl Remind {
    /// Hands a word to the part of the app that the system runs, which hears of a new file beside this one.
    pub(crate) fn hand(&self, name: &str, words: &str) -> bool {
        let Some(file) = self.file.as_ref().map(|f| f.with_file_name(name)) else { return false };
        let beside = file.with_extension("new");
        std::fs::write(&beside, words).and_then(|()| std::fs::rename(&beside, &file)).is_ok()
    }
}

/// Gives them to the system, when something changed.
fn hand_over(s: &mut App) {
    let k = &mut s.remind;
    let Some(file) = &k.file else { return };
    // What was said stays in it, so that the next start knows.
    let new: String = k.said.iter().rev().take(40).rev().chain(&k.next).map(Due::line).collect();
    if new == k.written {
        return;
    }
    let beside = file.with_extension("new");
    if std::fs::write(&beside, &new).and_then(|()| std::fs::rename(&beside, file)).is_ok() {
        k.written = new;
    }
    #[cfg(target_os = "macos")]
    later::set(&k.next.iter().map(|x| {
        let (y, m, d) = when::date(i64::from(x.day));
        later::Later { id: x.id(), title: x.title.clone(), body: x.body.clone(), when: [y, m, d, i64::from(x.minute / 60), i64::from(x.minute % 60)], buttons: x.task.is_some() }
    }).collect::<Vec<_>>());
}

#[cfg(not(any(target_os = "macos", target_os = "android")))]
fn say(x: &Due) {
    let n = rune_notify::Notification::new(x.id(), x.title.clone()).body(x.body.clone()).sound(true);
    rune_notify::post(&if x.task.is_some() { n.action(DONE, "Done").action(HOUR, "In an hour") } else { n });
}

/// What was ticked on a notification while Sandstone wasn't there to hear it: a name and a time in each line.
fn took(s: &mut App) {
    let Some(file) = s.remind.file.as_ref().map(|f| f.with_file_name("ticked")) else { return };
    let mine = file.with_extension("read");
    if std::fs::rename(&file, &mine).is_err() {
        return;
    }
    let all = std::fs::read_to_string(&mine).unwrap_or_default();
    let _ = std::fs::remove_file(&mine);
    for (id, at) in all.lines().filter_map(|l| l.split_once('\t')) {
        if let Ok(at) = at.parse() {
            tell(News::Answer(id.into(), Some(DONE.into()), at));
        }
    }
}

/// Somebody pressed one, or a button on it, at `at`.
pub fn answer(s: &mut App, id: &str, what: Option<&str>, at: i64, tx: &mut Tx) {
    if id.starts_with("news.") {
        tx.focus_window("main");
        crate::news::answer(s, id, tx);
        return;
    }
    let task = task_of(id);
    match (what, task) {
        (Some(DONE), Some((_, block, day))) => {
            // It may be done by now, or be about another day.
            let now = Now { at, ..s.wall() };
            let stands = s.apps.tasks.all.iter().find(|t| t.data.id == block).and_then(|t| tasks::plan_in(t.data.kind).due(now.day()));
            if stands.is_some_and(|d| d <= day.max(now.day())) {
                tasks::tick_at(s, block, now, tx);
            }
            s.remind.look_at = Some(0.0);
        }
        (Some(HOUR), Some((_, block, _))) => {
            s.remind.again.retain(|x| x.0 != block);
            s.remind.again.push((block, at + 3600));
            keep(s);
        }
        (None, Some((note, block, _))) => {
            tx.focus_window("main");
            if s.note(note).is_none_or(|h| h.trashed.is_some()) {
                return s.say("That note isn\u{2019}t there any more", None, tx);
            }
            s.read_note(note, tx);
            s.remind.then = Some((note, block));
        }
        (None, None) if let Some((note, start)) = note_of(id) => {
            tx.focus_window("main");
            if s.note(note).is_none_or(|h| h.trashed.is_some()) {
                return s.say("That note isn\u{2019}t there any more", None, tx);
            }
            s.read_note(note, tx);
            s.time = Some((note, i64::from(start)));
        }
        (None, None) if let Some(p) = plug_of(id) => {
            tx.focus_window("main");
            if let Some(n) = p.split(' ').next().and_then(|p| s.plugs.get(p)).filter(|p| p.about.page).map(|p| p.num()) { crate::plug::open(s, n, tx) }
        }
        (None, None) if id.starts_with("day.") => {
            tx.focus_window("main");
            if s.has_app(Id::Tasks) {
                s.visit(Page::One(Id::Tasks), tx);
            }
        }
        _ => {}
    }
}

/// The part of the menu of Tasks that is about them.
pub fn settings(s: &App, t: Theme) -> El {
    let k = &s.remind;
    let here = if t.phone { "phone" } else { "computer" };
    let head = row().key("remind").w_full().h(t.tall(32.0)).items_center().role("switch").label("Remind me").checked(k.on).cursor(rune::Cursor::Pointer)
        .focusable(true).focus_ring(2.0, 3.0, t.ink).radius(8.0)
        .on_press(|s: &mut App| {
            s.remind.on = !s.remind.on;
            keep(s);
            wanted(s);
        })
        .child(text(format!("Remind me on this {here}")).font(theme::UI_ON).color(t.ink).grow(1.0)).child(ui::knob(t, k.on));
    let times = row().w_full().gap(6.0).role("group").label("When in the morning").children(MORNINGS.map(|m| {
        let on = k.morning == m;
        let b = el().key(format!("morning{}", m / 60)).h(t.tall(28.0)).grow(1.0).radius(7.0).center().role("radio").label(when::clock(m)).checked(on).focusable(true).focus_ring(2.0, 0.0, t.ink)
            .on_press(move |s: &mut App| {
                s.remind.morning = m;
                keep(s);
            })
            .child(text(when::clock(m)).font(theme::UI_SMALL).color(t.ink));
        if on { b.fill(t.chosen) } else { b.border(1.0, t.line).hover_fill(t.wash) }
    }));
    let off = k.on && k.allowed == Some(Permission::Denied);
    let open = if cfg!(any(target_os = "macos", target_os = "android")) { "" } else { "Only while Sandstone is open. " };
    col().w_full().gap(8.0).child(head)
        .children(off.then(|| col().w_full().gap(8.0)
            .child(text(format!("This {here} doesn\u{2019}t let Sandstone show notifications.")).font(theme::UI_SMALL).color(t.red).w_full().wrap())
            .child(ui::outline(t, "remind-allow", "Open its settings").w_full().on_press(|_: &mut App| drop(rune_notify::open_settings())))))
        .children((k.on && !off).then(|| text(format!("{open}A task with a time reminds you at that time, an event 10 minutes before. Everything without a time reminds you together in the morning, at:")).font(theme::UI_SMALL).color(t.soft).w_full().wrap()))
        .children((k.on && !off).then_some(times))
}
