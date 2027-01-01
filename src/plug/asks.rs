//! What a plugin can ask for, and whether it gets it. Everything it does outside its box goes through `answer`. It is
//! on the plugin's own thread, so waiting for a service or for the app holds up nobody else.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use rune::TextEdit;
use rune_json::{Value, json};

use super::about::Want;
use super::{date, things};
use super::{At, News, REMINDERS, REMINDS, ROOM, SharedKept, THINGS};
use crate::agents::ops::{Fit, Op};
use crate::agents::{Door, Level, acts, write};
use crate::apps::canvas::{Canvas, Thing};
use crate::apps::kanban;
use crate::app::App;
use crate::dash::board::{self, How};
use crate::dash::web::{self, Call, Stop};
use crate::dash::{keys, window};
use crate::doc::{Data, Kind, new_id};
use crate::library::title;
use crate::spaces;
use crate::stage::{Column, Stage};
use crate::store::Head;
use crate::sync::book::Own;
use crate::who::Card;
use crate::{apps, when};

/// What is kept under one key, and how long a key is.
const LARGEST: usize = 60 << 10;
const KEY: usize = 100;
/// All it writes while one thing happens, also when it is the same thing over and over.
const AT_ONCE: usize = 16 << 20;
/// Fields it can write in before they are drawn.
const SETS: usize = 200;
/// Notes in one answer.
const MOST: usize = 5000;
/// Days of one answer, and those of a task that comes back.
const DAYS: i64 = 40_000;
const AGAIN: i64 = 400;
/// Tasks are short.
const TASKS: usize = 30_000;

pub struct Asks {
    id: String,
    run: u64,
    allowed: Vec<Want>,
    door: Door,
    kept: SharedKept,
    pressed: Arc<AtomicU64>,
    near: bool,
    news: Box<dyn Fn(News) + Send>,
    /// It is being drawn, and does nothing else meanwhile.
    pub draws: Arc<AtomicBool>,
    /// How much it saved since the last thing that happened.
    pub spent: Arc<AtomicUsize>,
    /// When it last said something, so that it can't go on talking.
    said: i64,
    lists: Lists,
}

type Yes = Result<Value, String>;

/// The last lists a plugin got, so that the next time it only gets what is different. What it may read is looked at
/// anew each time, and only what is in that answer counts as the same.
#[derive(Default)]
pub struct Lists {
    all: Vec<(String, u64, Vec<Value>)>,
    n: u64,
}

impl Lists {
    /// The answer for a list. In place of things that didn't change it has `[from, how many]` of the last one.
    pub fn answer(&mut self, m: &Value, list: Value) -> Value {
        let (Some(after), Value::Array(new)) = (m.get("after").and_then(Value::as_f64), &list) else { return json!({ "ok": list }) };
        let name = ["do", "folder", "tag", "words", "canvas"].map(|k| str(m, k)).join("\n") + &format!("\n{} {:?} {:?}", m.get("most").and_then(Value::as_f64).unwrap_or(0.0), m.get("text"), m.get("done"));
        let old = self.all.iter().position(|l| l.0 == name).map(|i| self.all.remove(i)).filter(|l| l.1 as f64 == after).map(|l| l.2).unwrap_or_default();
        // What there can be thousands of is only a few letters, with its id first.
        fn id(x: &Value) -> &str { match x { Value::String(s) => s.split(' ').next().unwrap_or_default(), x => str(x, "id") } }
        let at: HashMap<&str, usize> = old.iter().enumerate().map(|(i, x)| (id(x), i)).collect();
        let mut out: Vec<Value> = Vec::new();
        let mut run: Option<(usize, usize)> = None;
        let end = |run: &mut Option<(usize, usize)>, out: &mut Vec<Value>| if let Some((from, n)) = run.take() { out.push(Value::from(vec![Value::from(from as f64), Value::from(n as f64)])) };
        for x in new {
            match at.get(id(x)).copied().filter(|i| old[*i] == *x) {
                Some(i) => match &mut run {
                    Some((from, n)) if *from + *n == i => *n += 1,
                    _ => { end(&mut run, &mut out); run = Some((i, 1)); }
                },
                None => { end(&mut run, &mut out); out.push(x.clone()); }
            }
        }
        end(&mut run, &mut out);
        self.n += 1;
        if self.all.len() >= 8 { self.all.remove(0); }
        let new = new.clone();
        self.all.push((name, self.n, new));
        json!({ "ok": Value::from(out), "n": self.n as f64 })
    }
}

fn str<'a>(m: &'a Value, k: &str) -> &'a str {
    m.get(k).and_then(|x| x.as_str()).unwrap_or_default()
}

fn hex(s: &str) -> Option<u64> {
    u64::from_str_radix(s, 16).ok()
}

fn ymd(s: &str) -> Option<i64> {
    let mut p = s.split('-').map(|n| n.parse::<i64>().ok());
    when::day(p.next()??, p.next()??, p.next()??)
}

/// The first and the last day that something is asked for.
fn span(m: &Value) -> Result<(i64, i64), String> {
    let day = |k: &str| m.get(k).and_then(Value::as_f64).filter(|n| n.abs() < 4e6).map(|n| n as i64).ok_or("From which day to which?");
    let (from, to) = (day("from")?, day("to")?);
    Ok((from, to.min(from + DAYS)))
}

fn clock(minute: u16) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

fn words(all: impl IntoIterator<Item = String>) -> Value {
    Value::from(all.into_iter().map(Value::from).collect::<Vec<_>>())
}

/// Where somebody new goes: into this folder, or where people are at home, or else the first space where it may add them.
fn people_go(s: &App, id: &str, folder: &str) -> Result<apps::Place, String> {
    let f = hex(folder);
    if !folder.is_empty() && f.is_none_or(|f| s.folder(f).is_none()) { return Err("There is no such folder.".into()) }
    let may = |a: &apps::Place| s.plug_people(id, a.0) >= Level::Change && s.may_add(a.0, a.1);
    let at = Some(apps::people::place(s, f)).filter(may);
    at.or_else(|| if f.is_some() { None } else { s.all_spaces().map(|x| (x, None)).find(may) }).ok_or_else(|| "People can\u{2019}t be added there.".into())
}

impl Asks {
    #[allow(clippy::too_many_arguments)]
    pub fn new(id: String, run: u64, allowed: Vec<Want>, door: Door, kept: SharedKept, pressed: Arc<AtomicU64>, near: bool, news: Box<dyn Fn(News) + Send>) -> Asks {
        Asks { id, run, allowed, door, kept, pressed, near, news, draws: Arc::default(), spent: Arc::default(), said: 0, lists: Lists::default() }
    }

    pub fn answer(&mut self, m: &Value) -> Value {
        match self.does(m) {
            Ok(v) if matches!(str(m, "do"), "notes" | "tasks" | "folders" | "canvases" | "things" | "dated" | "places" | "events" | "people") => self.lists.answer(m, v),
            Ok(v) => json!({ "ok": v }),
            Err(why) => json!({ "no": why }),
        }
    }

    fn app<T: Send + 'static>(&self, f: impl FnOnce(&mut App, &str, &mut rune::Tx) -> T + Send + 'static) -> Result<T, String> {
        let who = super::who(&self.id);
        let id = self.id.clone();
        self.door.app(move |s, tx| { s.plugs.reads(&id); f(s, &who, tx) })
    }

    fn needs(&self, w: &Want, what: &str) -> Result<(), String> {
        if self.allowed.iter().any(|a| w.within(a)) { Ok(()) } else { Err(format!("Not allowed: {what}. It has to be in wants, and the person has to allow it.")) }
    }

    fn reads(&self) -> Result<(), String> {
        if self.allowed.contains(&Want::Every) { Ok(()) } else { self.needs(&Want::Notes { change: false }, "reading notes") }
    }

    fn was_pressed(&self) -> Result<(), String> {
        if self.pressed.load(Ordering::Relaxed) >= when::now() as u64 { Ok(()) } else { Err("Only right after somebody pressed something.".into()) }
    }

    /// A canvas it may see.
    fn canvas(&self, m: &Value, least: Level) -> Result<(u64, crate::spaces::Id), String> {
        self.needs(&Want::Canvases { change: least > Level::Read }, if least > Level::Read { "changing canvases" } else { "seeing canvases" })?;
        let (id, n) = (self.id.clone(), hex(str(m, "canvas")).ok_or("There is no such canvas.")?);
        self.app(move |s, _, _| {
            let c = s.apps.canvas.all.iter().find(|c| c.id == n).filter(|c| s.plug_canvas(&id, c) >= Level::Read).ok_or("There is no such canvas.")?;
            if s.plug_canvas(&id, c) < least { return Err("That canvas can only be looked at.".to_owned()) }
            Ok((c.id, c.space))
        })?
    }

    /// What somebody did by hand a moment ago is no news to them.
    fn draws_on(&self, act: &'static str, plan: impl Fn(&mut App) -> Result<(crate::spaces::Id, String, Vec<Op>), String> + Send + 'static) -> Yes {
        acts::on_canvas(&self.door, &self.id, act, self.was_pressed().is_ok(), plan).map(|()| Value::Null)
    }

    /// What it writes in a note goes the way of what an agent does: looked at, kept, and there to be undone.
    fn act(&self, tool: &str, args: Value) -> Yes {
        self.needs(&Want::Notes { change: true }, "changing notes")?;
        acts::run(&self.door, &super::who(&self.id), &self.id, tool, args, &|| false).map(Value::from)
    }

    fn does(&mut self, m: &Value) -> Yes {
        let what = str(m, "do");
        if self.draws.load(Ordering::Relaxed) && !matches!(what, "load" | "keys") { return Err(format!("Not while it is drawn: {what}. Do it in start or in event, and keep what it gives.")) }
        let note = || str(m, "note").to_owned();
        match what {
            "load" => {
                let k = self.kept.lock().unwrap();
                Ok(k.all.get(str(m, "key")).filter(|o| !o.key.starts_with(REMINDS)).and_then(|o| rune_json::parse_owned(&o.value).ok()).unwrap_or(Value::Null))
            }
            "keys" => {
                let from = str(m, "begins").to_owned();
                let k = self.kept.lock().unwrap();
                Ok(words(k.all.range(from.clone()..).take_while(|x| x.0.starts_with(&from)).map(|x| x.0.clone()).filter(|k| !k.starts_with(REMINDS))))
            }
            "save" => {
                let key = str(m, "key");
                if key.starts_with(REMINDS) { return Err("That key is for reminders. Choose another one.".into()) }
                self.keep(key, m.get("value").unwrap_or(&Value::Null))
            }
            "remind" => {
                self.needs(&Want::Reminders, "reminders")?;
                let (day, time) = str(m, "at").split_once(' ').ok_or("When is written as 2026-12-28 09:00.")?;
                let day = ymd(day).ok_or("When is written as 2026-12-28 09:00.")?;
                let minute = time.split_once(':').and_then(|(h, m)| Some(h.parse::<i64>().ok()? * 60 + m.parse::<i64>().ok()?)).filter(|m| (0..1440).contains(m)).ok_or("When is written as 2026-12-28 09:00.")?;
                let text: String = str(m, "text").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(200).collect();
                if text.is_empty() { return Err("A reminder needs some words.".into()) }
                let key = format!("{REMINDS}{}", str(m, "id"));
                let many = { let k = self.kept.lock().unwrap(); !k.all.contains_key(&key) && k.all.range(REMINDS.to_owned()..).take_while(|x| x.0.starts_with(REMINDS)).count() >= REMINDERS };
                if many { return Err(format!("There can be {REMINDERS} reminders.")) }
                self.keep(&key, &json!({ "day": day, "minute": minute, "text": text }))
            }
            "forget" => self.keep(&format!("{REMINDS}{}", str(m, "id")), &Value::Null),
            "again" => {
                let seconds = m.get("seconds").and_then(Value::as_f64).unwrap_or(60.0);
                (self.news)(News::Again { id: self.id.clone(), run: self.run, seconds });
                Ok(Value::Null)
            }
            "field" => {
                let (id, key, text) = (self.id.clone(), str(m, "key").chars().take(KEY).collect::<String>(), str(m, "text").chars().take(5000).collect::<String>());
                self.app(move |s, _, _| if let Some(p) = s.plugs.of(&id) {
                    let all: Vec<(At, String)> = p.fields.keys().filter(|f| f.1 == key).cloned().collect();
                    // One that isn't drawn yet has it once it is.
                    if all.is_empty() { if p.sets.len() < SETS || p.sets.contains_key(&key) { p.sets.insert(key, text); } } else {
                        for f in all {
                            let e = p.fields.entry(f).or_default();
                            let on = e.focused;
                            *e = TextEdit::new(&text);
                            (e.anchor, e.focus, e.focused) = (e.text.len(), e.text.len(), on);
                        }
                    }
                })?;
                Ok(Value::Null)
            }
            "block" => {
                self.was_pressed()?;
                let text: String = str(m, "text").to_owned();
                if text.len() > LARGEST { return Err("A block keeps up to 60 KB.".into()) }
                let id = self.id.clone();
                let block = str(m, "block").to_owned();
                self.app(move |s, _, tx| {
                    if s.reads() { return Err("This note can only be read.".to_owned()) }
                    let mine = |b: &crate::doc::Block| b.kind == Kind::Plug && super::split(&b.edit.text).0 == id;
                    let b = hex(&block).and_then(|b| s.doc.get(b)).filter(|b| mine(b)).map(|b| b.id).ok_or("Only in a block.")?;
                    s.doc.set_source(b, &if text.is_empty() { id.clone() } else { format!("{id}\n{text}") }, tx.clock());
                    crate::editor::after(s, None, tx);
                    Ok(Value::Null)
                })?
            }
            "say" => {
                let now = when::now();
                if now - self.said < 2 { return Ok(Value::Null) }
                self.said = now;
                let text: String = str(m, "text").split_whitespace().collect::<Vec<_>>().join(" ").chars().take(140).collect();
                let id = self.id.clone();
                self.app(move |s, _, tx| if !text.is_empty() && s.toast.as_ref().is_none_or(|t| t.undo.is_none()) {
                    let name = s.plugs.get(&id).map(|p| p.about.name.clone()).unwrap_or_default();
                    s.say(if super::app_of(&id).is_some() { text } else { format!("{name}: {text}") }, None, tx);
                })?;
                Ok(Value::Null)
            }
            "copy" => {
                self.was_pressed()?;
                let text = str(m, "text").to_owned();
                self.app(move |_, _, tx| tx.copy(text))?;
                Ok(Value::Null)
            }
            "open" => {
                self.was_pressed()?;
                // The page of somebody it may see opens too, and it still can't read what is in it.
                if self.needs(&Want::People { change: false }, "").is_err() { self.reads()? }
                if super::app_of(&self.id) == Some(apps::Id::People) && let Some(who) = note().strip_prefix('@').and_then(|x| x.parse().ok()) {
                    return self.app(move |s, _, tx| { crate::mate::open(s, who, tx); Ok(Value::Null) })?;
                }
                let (n, id) = (hex(&note()).ok_or("There is no such note.")?, self.id.clone());
                self.app(move |s, who, tx| match s.note(n).filter(|h| s.note_level(who, h) >= Level::Read || h.card.is_some() && s.plug_people(&id, h.space) >= Level::Read) {
                    Some(_) => { s.look_into(n, tx); Ok(Value::Null) }
                    None => Err("There is no such note.".to_owned()),
                })?
            }
            "web" => self.web(m),
            "notes" => self.notes(m),
            "read" => {
                self.reads()?;
                let id = hex(&note()).ok_or("There is no such note.")?;
                let open = self.app(move |s, who, _| {
                    s.save_now();
                    let h = s.note(id).filter(|h| h.trashed.is_none() && s.note_level(who, h) >= Level::Read)?;
                    Some((s.open.as_ref().is_some_and(|o| o.id == h.id) && !s.reads()).then(|| s.doc.data()))
                })?.ok_or("There is no such note.")?;
                let blocks = match open { Some(b) => b, None => self.door.hand.load(id)?.into_iter().map(|r| r.0).collect() };
                let wall = self.app(|s, _, _| s.wall())?;
                Ok(Value::from(write::out(&blocks, wall)))
            }
            "folders" => {
                self.reads()?;
                self.app(|s, who, _| Value::from(s.folders.iter().filter(|f| s.level(who, f.space, Some(f.id)) >= Level::Read).map(|f| {
                    let up = f.parent.filter(|p| s.level(who, f.space, Some(*p)) >= Level::Read);
                    json!({ "id": format!("{:x}", f.id), "name": f.name.as_str(), "in": up.map(|p| format!("{p:x}")).unwrap_or_default(), "space": s.space_name(f.space),
                        "columns": columns(s.columns(Some(f.id))) })
                }).collect::<Vec<_>>()))
            }
            "tags" => {
                self.reads()?;
                let (id, folder) = (self.id.clone(), str(m, "folder").to_owned());
                let of = if folder.is_empty() { None } else { Some(hex(&folder).ok_or("There is no such folder.")?) };
                self.app(move |s, _, _| Value::from(apps::table::tags(s, &id, of).into_iter().map(|(tag, n)| json!({ "tag": tag, "notes": n })).collect::<Vec<_>>()))
            }
            "tasks" => self.tasks(m),
            "dated" => self.dated(m),
            "places" => {
                self.reads()?;
                self.with_tasks(|s, who| {
                    let own = super::app_of(who.strip_prefix(super::WHO).unwrap_or_default()).is_some();
                    let all = apps::calendar::places(s, |p| own || s.level(who, p.0, p.1) >= Level::Read);
                    Value::from(all.into_iter().map(|(p, notes, tasks)| json!({ "id": apps::calendar::place_id(p), "space": if s.spaces.is_empty() { "" } else { s.space_name(p.0) }, "notes": notes, "tasks": tasks })).collect::<Vec<_>>())
                })
            }
            "events" => {
                self.needs(&Want::Calendars, "seeing calendars")?;
                let (from, to) = span(m)?;
                let to = to.min(from + AGAIN);
                let (words, id) = (m.get("text").and_then(|t| t.as_bool()).unwrap_or(false), self.id.clone());
                self.app(move |s, _, _| {
                    if let Some(p) = s.plugs.of(&id) { p.events = true }
                    apps::calendar::outside::reach(s, from, to);
                    let name = |x: &apps::calendar::outside::One, t: &apps::calendar::ics::Time| format!("e{:x}.{}.{}", x.kept.id, t.event, t.start.day);
                    let all = apps::calendar::outside::on(s, from, to);
                    if words {
                        return Value::from(all.into_iter().map(|(d, x, t)| {
                            let (e, name) = (x.event(t), name(x, t));
                            json!({ "id": format!("{name} {d}"), "event": name, "day": date(d), "time": t.start.minute.filter(|_| t.start.day == d).map_or(Value::Null, |m| Value::from(clock(m))),
                                "title": e.map(|e| e.title.as_str()).filter(|t| !t.is_empty()).unwrap_or("Busy"), "at": e.map_or("", |e| e.place.as_str()), "calendar": x.kept.name.as_str() })
                        }).collect::<Vec<_>>());
                    }
                    let mut by: BTreeMap<i64, String> = BTreeMap::new();
                    for (d, x, t) in all { let l = by.entry(d).or_insert_with(|| format!("{d}::e")); l.push(' '); l.push_str(&name(x, t)) }
                    self::words(by.into_values())
                })
            }
            "people" => {
                self.needs(&Want::People { change: false }, "seeing people")?;
                let (id, folder, words) = (self.id.clone(), str(m, "folder").to_owned(), str(m, "words").to_owned());
                let most = m.get("most").and_then(Value::as_f64).filter(|n| *n >= 1.0).map_or(MOST, |n| (n as usize).min(MOST));
                self.app(move |s, who, _| {
                    let f = hex(&folder);
                    if !folder.is_empty() && f.is_none_or(|f| s.folder(f).is_none()) { return Err("There is no such folder.".to_owned()) }
                    let own = super::app_of(&id).is_some();
                    let all = apps::people::ask(s, &id, f, &words);
                    Ok(Value::from(all.into_iter().take(most).filter_map(|n| {
                        let n = match n {
                            apps::people::One::Card(n) => n,
                            // Only our own app is told of these, and opens them by this.
                            apps::people::One::Mate(p) => return Some(json!({ "id": format!("@{p}"), "name": s.called(p), "does": "", "phone": "", "mail": "", "folder": "", "folder_name": "" })),
                        };
                        let h = s.note(n)?;
                        let c = h.card.as_deref()?;
                        // Which folder somebody is in is known to those that may see the folder.
                        let at = h.folder.filter(|f| own || s.level(who, h.space, Some(*f)) >= Level::Read);
                        Some(json!({ "id": format!("{n:x}"), "name": title(h), "does": c.does.as_str(), "phone": c.phone.as_str(), "mail": c.mail.as_str(),
                            "folder": at.map(|f| format!("{f:x}")).unwrap_or_default(), "folder_name": if at.is_some() { s.folder_name(at) } else { "" } }))
                    }).collect::<Vec<_>>()))
                })?
            }
            "new_person" => {
                self.needs(&Want::People { change: true }, "changing people")?;
                self.was_pressed()?;
                let (id, folder) = (self.id.clone(), str(m, "folder").to_owned());
                self.app(move |s, _, tx| {
                    let at = people_go(s, &id, &folder)?;
                    crate::who::add_at(s, at, tx);
                    Ok(Value::Null)
                })?
            }
            "bring_people" => {
                self.needs(&Want::People { change: true }, "changing people")?;
                self.was_pressed()?;
                // Who is in the file is only known to Sandstone, which asks whom to take.
                self.app(|s, _, tx| crate::who::choose(s, tx))?;
                Ok(Value::Null)
            }
            "add_person" => {
                self.needs(&Want::People { change: true }, "changing people")?;
                let name = write::line(str(m, "name"));
                if name.is_empty() { return Err("A person needs a name.".into()) }
                let (id, folder, card, n) = (self.id.clone(), str(m, "folder").to_owned(), Card::new(str(m, "does"), str(m, "phone"), str(m, "mail")), new_id());
                acts::on_people(&self.door, &self.id, "notes_create", self.was_pressed().is_ok(), move |s| {
                    let (space, folder) = people_go(s, &id, &folder)?;
                    crate::who::begin(s);
                    let now = when::now();
                    let head = Head { id: n, title: name.clone(), created: now, edited: now, folder, space, card: Some(Box::new(card.clone())), ..Head::default() };
                    Ok((space, format!("Added {name} to People"), vec![Op::New { head: Box::new(head), blocks: vec![Data::new(Kind::Title, name.clone()), Data::new(Kind::Text, "")] }]))
                })?;
                Ok(Value::from(format!("{n:x}")))
            }
            "change_person" => {
                self.needs(&Want::People { change: true }, "changing people")?;
                let (id, n) = (self.id.clone(), hex(str(m, "person")).ok_or("There is no such person.")?);
                let [does, phone, mail] = ["does", "phone", "mail"].map(|k| m.get(k).and_then(|v| v.as_str()).map(Card::clean));
                acts::on_people(&self.door, &self.id, "notes_write", self.was_pressed().is_ok(), move |s| {
                    let h = s.note(n).filter(|h| h.trashed.is_none() && s.plug_people(&id, h.space) >= Level::Read).ok_or("There is no such person.")?;
                    let c = h.card.as_deref().ok_or("There is no such person.")?;
                    if !s.may_edit(h) { return Err("That person can only be looked at.".into()) }
                    let new = Card { does: does.clone().unwrap_or_else(|| c.does.clone()), phone: phone.clone().unwrap_or_else(|| c.phone.clone()), mail: mail.clone().unwrap_or_else(|| c.mail.clone()) };
                    let was = Fit::of(h);
                    let ops = if new == *c { Vec::new() } else { vec![Op::Head { id: n, now: Fit { card: Some(new), ..was.clone() }, was }] };
                    Ok((h.space, format!("Changed how to reach {}", title(h)), ops))
                })?;
                Ok(Value::Null)
            }
            "understood" => {
                self.reads()?;
                let words = str(m, "text").to_owned();
                self.app(move |s, _, _| apps::tasks::understood(s, &words).map_or(Value::Null, |x| json!({ "words": crate::planned::words(s, &x.plan), "repeats": x.plan.every.is_some() })))
            }
            "add_task" => {
                self.needs(&Want::Notes { change: true }, "changing notes")?;
                self.was_pressed()?;
                let words = str(m, "text").to_owned();
                self.app(move |s, who, tx| {
                    let (space, folder) = apps::tasks::mine(s).map_or(apps::tasks::place(s).0, |h| (h.space, h.folder));
                    if s.level(who, space, folder) < Level::Change { return Err("Tasks can\u{2019}t be added here.".to_owned()) }
                    if !apps::tasks::mine(s).map_or_else(|| s.may_add(space, folder), |h| s.may_edit(h)) { return Err(crate::locks::SAYS.to_owned()) }
                    apps::tasks::add(s, &words, tx);
                    Ok(Value::Null)
                })?
            }
            "settle" => {
                self.was_pressed()?;
                let id = self.id.clone();
                self.app(move |s, _, _| if s.plug_page() == Some(super::num(&id)) { apps::tasks::opened(s) })?;
                Ok(Value::Null)
            }
            "canvases" => {
                self.needs(&Want::Canvases { change: false }, "seeing canvases")?;
                let (id, own) = (self.id.clone(), super::app_of(&self.id).is_some());
                self.app(move |s, _, _| Value::from(s.apps.canvas.all.iter().filter_map(|c| {
                    let l = s.plug_canvas(&id, c);
                    // An app of ours goes with the space that is open.
                    (l >= Level::Read && (!own || s.shown().has(c.space))).then(|| json!({ "id": format!("{:x}", c.id), "name": c.name.as_str(), "space": s.space_name(s.around(c.space)), "folder": c.folder.map_or("", |f| s.folder_name(Some(f))), "reads": l == Level::Read }))
                }).collect::<Vec<_>>()))
            }
            // Nothing of anybody's is in there.
            "signs" => Ok(Value::from(apps::canvas::find_shapes(str(m, "words"), str(m, "group")).into_iter().take(240).map(|s| Value::from(vec![Value::from(s.key), Value::from(s.name)])).collect::<Vec<_>>())),
            "sign_groups" => Ok(Value::from(apps::canvas::groups().into_iter().map(Value::from).collect::<Vec<_>>())),
            "things" => {
                let (n, _) = self.canvas(m, Level::Read)?;
                let all = self.door.hand.things(n)?;
                let id = self.id.clone();
                self.app(move |s, who, _| {
                    if let Some(p) = s.plugs.of(&id) { p.given.extend(things::files(&all)) }
                    things::out(s, who, &all)
                })
            }
            "draw" => {
                let (n, space) = self.canvas(m, Level::Change)?;
                let there = self.door.hand.things(n)?;
                let all = m.get("put").and_then(|p| p.as_array()).unwrap_or_default();
                // What somebody else took off while it was moved here stays off.
                let off = things::off(all, m.get("known").and_then(|k| k.as_array()).unwrap_or_default(), &there);
                let left: Vec<Value> = all.iter().zip(&off).filter(|x| !x.1).map(|x| x.0.clone()).collect();
                let put = things::read(&left, &there)?;
                let (id, new) = (self.id.clone(), things::files(&put).filter(|f| !things::files(&there).any(|x| x == *f)).collect::<Vec<_>>());
                if !new.is_empty() && !self.app(move |s, _, _| s.plugs.get(&id).is_some_and(|p| new.iter().all(|f| p.given.contains(f))))? { return Err("Only a picture that somebody put there can be on a canvas.".into()) }
                let mut gone: HashSet<u64> = m.get("gone").and_then(|p| p.as_array()).unwrap_or_default().iter().filter_map(|g| hex(g.as_str()?)).collect();
                if !things::joined(&put, &there, &gone) { return Err("An arrow goes from one thing that is there to another.".into()) }
                // Arrows go with what they join.
                gone.extend(there.iter().filter(|t| gone.iter().any(|g| t.joins(*g))).map(|t| t.id).collect::<Vec<_>>());
                let was: Vec<Thing> = there.iter().filter(|t| gone.contains(&t.id) || put.iter().any(|p| p.id == t.id)).cloned().collect();
                let mut named = put.iter().map(|t| format!("{:x}", t.id));
                let ids: Vec<String> = off.iter().map(|off| if *off { String::new() } else { named.next().unwrap_or_default() }).collect();
                let what = match (put.len(), gone.len()) { (0, 1) => "Removed a thing from".to_owned(), (0, g) => format!("Removed {g} things from"), (1, _) => "Changed a thing on".into(), (p, _) => format!("Changed {p} things on") };
                self.draws_on("canvas_draw", move |s| {
                    let name = s.apps.canvas.all.iter().find(|c| c.id == n).map(|c| c.name.clone()).ok_or("There is no such canvas.")?;
                    let ops = if was == put { Vec::new() } else { vec![Op::Things { canvas: n, was: was.clone(), now: put.clone() }] };
                    Ok((space, format!("{what} {name}"), ops))
                })?;
                Ok(words(ids))
            }
            "draw_text" => {
                let (n, space) = self.canvas(m, Level::Change)?;
                let there = self.door.hand.things(n)?;
                let text = str(m, "text").to_owned();
                self.draws_on("canvas_draw", move |s| {
                    let name = s.apps.canvas.all.iter().find(|c| c.id == n).map(|c| c.name.clone()).ok_or("There is no such canvas.")?;
                    let put = apps::canvas::below(s, &there, apps::canvas::words::read(&text));
                    if put.is_empty() { return Err("That draws nothing. Write lines such as API -> Database: saves".into()) }
                    Ok((space, format!("Drew on {name}"), vec![Op::Things { canvas: n, was: Vec::new(), now: put }]))
                })
            }
            "rename_canvas" => {
                let (n, _) = self.canvas(m, Level::Change)?;
                let name = write::line(str(m, "name"));
                if name.is_empty() { return Err("A canvas needs a name.".into()) }
                self.was_pressed()?;
                self.app(move |s, _, _| { if !s.may_draw(n) { return Err("That canvas can only be looked at.".to_owned()) } s.rename_canvas(n, &name); Ok(Value::Null) })?
            }
            "move_canvas" => {
                self.was_pressed()?;
                let (n, _) = self.canvas(m, Level::Change)?;
                let at = crate::popup::At::Key(format!("plug-{}-page:canvases", self.id));
                self.app(move |s, _, tx| {
                    if !s.may_take_canvas(n) { return Err("Only somebody who may add to this place can do that.".to_owned()) }
                    crate::popup::move_note(s, n, at.clone(), tx);
                    Ok(Value::Null)
                })?
            }
            "choose_pictures" => {
                self.was_pressed()?;
                let id = self.id.clone();
                self.app(move |s, _, tx| { super::stage::choose(s, &id, tx); Ok(Value::Null) })?
            }
            "drop_canvas" => {
                // The person sees that it is gone, with a way to have it back.
                self.was_pressed()?;
                let (n, _) = self.canvas(m, Level::Change)?;
                let there = self.door.hand.things(n)?;
                self.app(move |s, _, tx| { if !s.may_take_canvas(n) { return Err("Only somebody who may add to this place can do that.".to_owned()) } s.take_canvas(n, there, tx); Ok(Value::Null) })?
            }
            "raise" => {
                let (n, space) = self.canvas(m, Level::Change)?;
                let there = self.door.hand.things(n)?;
                let ids: HashSet<u64> = m.get("list").and_then(|p| p.as_array()).unwrap_or_default().iter().filter_map(|g| hex(g.as_str()?)).collect();
                let front = m.get("front").and_then(|f| f.as_bool()).unwrap_or(true);
                let was: Vec<Thing> = there.iter().filter(|t| ids.contains(&t.id)).cloned().collect();
                let end = there.iter().map(|t| t.pos).fold(0.0, if front { f64::max } else { f64::min });
                let mut now = was.clone();
                now.sort_by(|a, b| a.pos.total_cmp(&b.pos));
                let many = now.len() as f64;
                for (i, t) in now.iter_mut().enumerate() { t.pos = if front { end + 1.0 + i as f64 } else { end - many + i as f64 } }
                self.draws_on("canvas_draw", move |s| {
                    let name = s.apps.canvas.all.iter().find(|c| c.id == n).map(|c| c.name.clone()).ok_or("There is no such canvas.")?;
                    Ok((space, format!("Changed the order on {name}"), if was.is_empty() { Vec::new() } else { vec![Op::Things { canvas: n, was: was.clone(), now: now.clone() }] }))
                })
            }
            "new_canvas" => {
                self.needs(&Want::Canvases { change: true }, "changing canvases")?;
                let (id, n, name) = (self.id.clone(), new_id(), write::line(str(m, "name")));
                if name.is_empty() { return Err("A canvas needs a name.".into()) }
                let to = str(m, "space").to_owned();
                let own = super::app_of(&self.id).is_some();
                self.draws_on("canvas_draw", move |s| {
                    let pos = s.apps.canvas.all.iter().map(|c| c.pos).fold(0.0, f64::max) + 1.0;
                    // Beside the one that is on the page of Canvas, also in a folder.
                    let beside = s.drawing().filter(|_| own).and_then(|d| s.canvas(d.0)).and_then(|c| Some((c.space, c.folder?)))
                        .filter(|(x, f)| (to.is_empty() || s.space_name(s.around(*x)) == to) && s.may_add(*x, Some(*f)));
                    if let Some((space, f)) = beside {
                        return Ok((space, format!("Made the canvas {name}"), vec![Op::Canvas { canvas: Canvas { id: n, name: name.clone(), space, folder: Some(f), pos }, on: true }]));
                    }
                    let may = |x: &spaces::Id| s.plug_canvases(&id, *x) >= Level::Change && (!own || s.shown().has(*x)) && (to.is_empty() || s.space_name(*x) == to);
                    // Two spaces can have the same name. Then it is the one of the canvas that is on the screen.
                    let space = s.drawing().map(|d| d.1).filter(|x| !to.is_empty() && may(x)).or_else(|| s.all_spaces().find(may)).ok_or("There is no space where it may make a canvas.")?;
                    Ok((space, format!("Made the canvas {name}"), vec![Op::Canvas { canvas: Canvas { id: n, name: name.clone(), space, pos, ..Default::default() }, on: true }]))
                })?;
                Ok(Value::from(format!("{n:x}")))
            }
            "new_note" => {
                let (folder, column) = (str(m, "folder"), str(m, "column"));
                let tags = m.get("tags").cloned().unwrap_or_else(|| Value::Array(Vec::new()));
                let more = tags.as_array().is_some_and(|t| !t.is_empty());
                let mut a = vec![("title".to_owned(), Value::from(str(m, "title"))), ("text".into(), Value::from(str(m, "text")))];
                if !folder.is_empty() { a.push(("folder".into(), Value::from(folder))) }
                let says = if column.is_empty() {
                    a.push(("tags".into(), tags.clone()));
                    if !str(m, "date").is_empty() { a.push(("date".into(), Value::from(str(m, "date")))) }
                    self.act("notes_create", Value::Object(a))?
                } else {
                    a.push(("column".into(), Value::from(column)));
                    self.act("kanban_add", Value::Object(a))?
                };
                // "Done. The note is 1f, sandstone://note/1f"
                let id = says.as_str().and_then(|s| s.rsplit_once("note/")).map(|x| x.1.to_owned()).unwrap_or_default();
                if !column.is_empty() {
                    if more { self.act("notes_tag", json!({ "notes": id.as_str(), "add": tags }))?; }
                    if !str(m, "date").is_empty() { self.act("calendar_set", json!({ "notes": id.as_str(), "date": str(m, "date") }))?; }
                }
                Ok(Value::from(id))
            }
            "append" => self.act("notes_write", json!({ "note": note(), "append": str(m, "text") })),
            "replace" => self.act("notes_write", json!({ "note": note(), "old": str(m, "old"), "new": str(m, "new") })),
            "rename" => self.act("notes_write", json!({ "note": note(), "title": str(m, "title") })),
            "tag" => self.act("notes_tag", json!({ "notes": note(), "add": m.get("add").cloned().unwrap_or(Value::Null), "remove": m.get("remove").cloned().unwrap_or(Value::Null) })),
            "move" => self.act("notes_move", json!({ "notes": note(), "folder": str(m, "folder") })),
            "day" => self.act("calendar_set", json!({ "notes": note(), "date": str(m, "date") })),
            "board" => {
                self.reads()?;
                let (id, name) = (self.id.clone(), str(m, "folder").to_owned());
                let own = super::app_of(&id).is_some();
                self.app(move |s, who, _| {
                    let f = board_of(s, who, &name)?;
                    let sees = |h: &Head| own || s.note_level(who, h) >= Level::Read;
                    let b = kanban::board_of(s, f, &sees);
                    let mut people: Vec<i64> = b.lanes.iter().flat_map(|l| &l.cards).flat_map(|h| crate::given::on(s, h)).collect();
                    people.sort_by_key(|p| (!s.is_me(*p), *p));
                    people.dedup();
                    // Each with columns of its own, so here they are on the usual ones.
                    let boards = if b.mixed { kanban::boards(s, b.folder).0 } else { Vec::new() };
                    let boards: Vec<Value> = boards.into_iter().filter(|f| own || s.folder(*f).is_some_and(|x| s.level(who, x.space, Some(*f)) >= Level::Read)).map(|f| Value::from(vec![Value::from(format!("{f:x}")), Value::from(s.folder_name(Some(f)))])).collect();
                    let may = !b.mixed && b.folder.and_then(|f| s.folder(f)).is_some_and(|f| s.may_change_folder(f) && s.level(who, f.space, Some(f.id)) >= Level::Change);
                    let lanes: Vec<Value> = b.lanes.iter().map(|l| json!({ "id": l.column.id.as_str(), "name": l.column.name.as_str(), "stage": l.column.stage.id(), "cards": Value::from(l.cards.iter().map(|h| {
                        let on = crate::given::on(s, h);
                        let id = Value::from(format!("{:x}", h.id));
                        if on.is_empty() { id } else { Value::from(std::iter::once(id).chain(on.into_iter().map(|p| Value::from(p.to_string()))).collect::<Vec<_>>()) }
                    }).collect::<Vec<_>>()) })).collect();
                    let me = people.first().filter(|p| s.is_me(**p)).map(i64::to_string).unwrap_or_default();
                    let mut tags = json!({});
                    for h in b.lanes.iter().flat_map(|l| &l.cards).filter(|h| !h.tags.is_empty()) { tags[format!("{:x}", h.id).as_str()] = words(h.tags.iter().cloned()) }
                    Ok(json!({ "folder": b.folder.map(|f| format!("{f:x}")).unwrap_or_default(), "tags": tags, "mixed": b.mixed, "may": may, "lanes": Value::from(lanes), "boards": Value::from(boards), "people": words(people.iter().map(i64::to_string)), "me": me }))
                })?
            }
            "put" => {
                self.needs(&Want::Notes { change: true }, "changing notes")?;
                let (n, lane, folder) = (hex(&note()).ok_or("There is no such note.")?, str(m, "lane").to_owned(), str(m, "folder").to_owned());
                let (before, own, by_hand) = (hex(str(m, "before")), super::app_of(&self.id).is_some(), self.was_pressed().is_ok());
                // By hand on our own board it goes the way of everything that somebody does by hand. The others say what they did.
                let to = self.app(move |s, who, tx| {
                    let f = board_of(s, who, &folder)?;
                    let h = s.note(n).filter(|h| h.trashed.is_none() && s.note_level(who, h) >= Level::Read).ok_or("There is no such note.")?;
                    let b = kanban::board(s, f);
                    let i = b.lanes.iter().position(|l| l.column.id == lane).ok_or("There is no such column.")?;
                    let to = kanban::stands_for(s, h, &b.lanes[i].column).map(|c| c.id).unwrap_or_default();
                    if own && by_hand { kanban::put(s, f, n, i, before, tx); return Ok::<_, String>(None) }
                    Ok(Some(to))
                })??;
                let Some(to) = to else { return Ok(Value::Null) };
                if to.is_empty() { return Err("The folder of that note has no such column.".into()) }
                let mut a = vec![("notes".to_owned(), Value::from(note())), ("column".into(), Value::from(to))];
                if let Some(b) = before { a.push(("before".into(), Value::from(format!("{b:x}")))) }
                self.act("kanban_move", Value::Object(a))
            }
            "new_card" => {
                self.needs(&Want::Notes { change: true }, "changing notes")?;
                self.was_pressed()?;
                let (id, lane, folder) = (self.id.clone(), str(m, "lane").to_owned(), str(m, "folder").to_owned());
                self.app(move |s, who, tx| {
                    let f = board_of(s, who, &folder)?;
                    let b = kanban::board(s, f);
                    let l = b.lanes.iter().find(|l| l.column.id == lane).ok_or("There is no such column.")?;
                    let may = |space, folder| s.level(who, space, folder) >= Level::Change;
                    // Those that may only be in some folders put it in the first of them.
                    let at = match b.folder.and_then(|f| s.folder(f)) {
                        Some(f) => Some((f.space, Some(f.id))),
                        None => Some((s.home(), None)).filter(|a| may(a.0, None)).or_else(|| s.folders.iter().find(|f| may(f.space, Some(f.id))).map(|f| (f.space, Some(f.id)))),
                    }.filter(|a| may(a.0, a.1)).ok_or("Notes can\u{2019}t be added there.")?;
                    let (column, place) = (l.column.clone(), kanban::under(l));
                    if !crate::apps::lanes::begin(s, &id, f, &column, at, tx) { kanban::add_to(s, &column, place, at, tx) }
                    Ok(Value::Null)
                })?
            }
            "columns" => {
                self.needs(&Want::Notes { change: true }, "changing notes")?;
                self.was_pressed()?;
                let folder = str(m, "folder").to_owned();
                let mut seen = HashSet::new();
                let new: Vec<Column> = m.get("list").and_then(|l| l.as_array()).unwrap_or_default().iter().take(40).map(|c| {
                    // Its id stands in every note that is in it, and begins a line where columns are kept.
                    let id = str(c, "id");
                    let id = if id.is_empty() || id.len() > 40 || id.contains(char::is_whitespace) || !seen.insert(id.to_owned()) { format!("c{:x}", new_id()) } else { id.to_owned() };
                    let name: String = write::line(str(c, "name")).chars().take(120).collect();
                    Column { id, name: if name.is_empty() { "New status".into() } else { name }, stage: Stage::read(str(c, "stage")).unwrap_or_default() }
                }).collect();
                if new.is_empty() { return Err("A board needs a column.".into()) }
                self.app(move |s, who, tx| {
                    let f = hex(&folder).and_then(|f| s.folder(f)).filter(|f| s.level(who, f.space, Some(f.id)) >= Level::Read).ok_or("There is no such folder.")?;
                    if !s.may_change_folder(f) || s.level(who, f.space, Some(f.id)) < Level::Change { return Err("The columns of that folder can only be looked at.".to_owned()) }
                    let ids = words(new.iter().map(|c| c.id.clone()));
                    kanban::set_columns(s, f.id, new, tx);
                    Ok(ids)
                })?
            }
            "show_folder" => {
                self.was_pressed()?;
                let (id, folder) = (self.id.clone(), str(m, "folder").to_owned());
                self.app(move |s, who, tx| { let f = board_of(s, who, &folder)?; s.show_plug_folder(&id, f, tx); Ok(Value::Null) })?
            }
            "focus" => {
                self.was_pressed()?;
                let (id, key) = (self.id.clone(), str(m, "key").to_owned());
                self.app(move |s, _, tx| if s.plug_page() == Some(super::num(&id)) { tx.focus_when_shown(super::view::Ear::new(id, None, false).field_key(&key), false) })?;
                Ok(Value::Null)
            }
            "menu" => {
                self.was_pressed()?;
                let (id, key) = (self.id.clone(), str(m, "key").to_owned());
                self.app(move |s, _, _| if let Some(p) = s.plugs.of(&id) { p.opens = Some(key) })?;
                Ok(Value::Null)
            }
            "column" => {
                let mut a = vec![("notes".to_owned(), Value::from(note())), ("column".into(), Value::from(str(m, "column")))];
                if !str(m, "before").is_empty() { a.push(("before".into(), Value::from(str(m, "before")))) }
                self.act("kanban_move", Value::Object(a))
            }
            "trash" => self.act("notes_trash", json!({ "notes": note() })),
            "tick" => self.act("tasks_tick", json!({ "tasks": str(m, "task"), "done": m.get("done").and_then(|d| d.as_bool()).unwrap_or(true) })),
            _ => Err(format!("There is no \u{201c}{what}\u{201d}.")),
        }
    }

    fn keep(&self, key: &str, v: &Value) -> Yes {
        if key.is_empty() || key.chars().count() > KEY || key.chars().any(char::is_control) { return Err(format!("A key has 1 to {KEY} letters.")) }
        let mut k = self.kept.lock().unwrap();
        if matches!(v, Value::Null) {
            if let Some(o) = k.lose(key) { (self.news)(News::Unkeep(o.id)) }
            return Ok(Value::Null);
        }
        let value = rune_json::to_string(v).map_err(|e| e.to_string())?;
        let old = k.all.get(key);
        if old.is_some_and(|o| o.value == value) { return Ok(Value::Null) }
        if self.spent.fetch_add(value.len() + key.len() + 200, Ordering::Relaxed) > AT_ONCE { return Err("That is too much to save at once.".into()) }
        if value.len() > LARGEST { return Err("One thing it keeps is 60 KB at most.".into()) }
        if old.is_none() && k.all.len() >= THINGS || k.size - old.map_or(0, |o| o.value.len()) + key.len() + value.len() > ROOM { return Err("It keeps 2 MB at most.".into()) }
        let at = std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_millis() as i64);
        let o = Own { id: old.map_or_else(new_id, |o| o.id), plugin: self.id.clone(), key: key.into(), value, at: at.max(old.map_or(0, |o| o.at + 1)) };
        k.put(o.clone());
        (self.news)(News::Keep(o));
        Ok(Value::Null)
    }

    /// With every checkbox read, which they only have to be when something changed. Each time that the app is asked is a frame.
    fn with_tasks<T: Send + 'static>(&self, f: impl FnOnce(&mut App, &str) -> T + Send + 'static) -> Result<T, String> {
        let (turn, f) = match self.app(move |s, who, _| match s.tasks_known() { None => Ok(f(s, who)), Some(turn) => Err((turn, f)) })? {
            Ok(x) => return Ok(x),
            Err(x) => x,
        };
        let (new, named) = self.door.hand.with(|db| Ok((db.ticks()?, db.named_people()?)))?;
        self.app(move |s, who, _| { s.tasks_read(turn, new, named); f(s, who) })
    }

    /// What has a day in the notes it may read: a line for each day and folder, notes and tasks apart. There can be thousands.
    fn dated(&self, m: &Value) -> Yes {
        self.reads()?;
        let ((from, to), folder, id) = (span(m)?, str(m, "folder").to_owned(), self.id.clone());
        self.with_tasks(move |s, who| {
            if let Some(p) = s.plugs.of(&id) { p.tasks = true }
            let own = super::app_of(&id).is_some();
            let f = board_of(s, who, &folder)?;
            let inside = f.map(|f| s.inside(f));
            // An app of ours goes with the space that is open.
            let aside = s.left_out(f);
            let has = |h: &&Head| h.trashed.is_none() && !aside.has(h) && match &inside { Some(all) => h.folder.is_some_and(|f| all.contains(&f)), None => !own || s.shown().has(h.space) } && (own || s.note_level(who, h) >= Level::Read);
            let notes: HashMap<u64, &Head> = s.notes.iter().filter(has).map(|h| (h.id, h)).collect();
            let mut by: BTreeMap<(i64, apps::Place, bool), Vec<(bool, u64)>> = BTreeMap::new();
            for h in notes.values() {
                // The first of its days here, and the others: of the same time, or of the next ones.
                let all = if to - from > AGAIN { crate::times::first(h, from, to).into_iter().collect() } else { crate::times::days(h, from, to) };
                for (i, (day, _)) in all.into_iter().enumerate() { by.entry((day, (h.space, h.folder), false)).or_default().push((i > 0, h.id)) }
            }
            // The same for tasks: over a long time the same one again and again says nothing.
            let again = if to - from > AGAIN { from } else { to };
            for d in apps::tasks::dated(s, |n| notes.contains_key(&n), again).into_iter().filter(|d| (from..=to).contains(&d.day)) {
                let h = notes[&d.tick.note];
                by.entry((d.day, (h.space, h.folder), true)).or_default().push((d.again, d.tick.data.id));
            }
            Ok(words(by.into_iter().map(|((day, p, tasks), mut all)| {
                // A line stays as it is when a note was only edited.
                all.sort_unstable();
                let mut l = format!("{day}:{}:{}", apps::calendar::place_id(p), if tasks { 't' } else { 'n' });
                for (again, id) in all { let _ = write!(l, " {}{id:x}", if again { 'a' } else if tasks { 't' } else { 'n' }); }
                l
            })))
        })?
    }

    /// Checkboxes of the notes it may read, by the names of the notes. What is as it mostly is isn't said.
    fn tasks(&self, m: &Value) -> Yes {
        self.reads()?;
        let (folder, flag) = (str(m, "folder").to_owned(), |k: &str| m.get(k).and_then(|x| x.as_bool()).unwrap_or(false));
        let (words, all) = (flag("text"), flag("text") || flag("done"));
        if flag("cards") { return self.work(folder, all) }
        let id = self.id.clone();
        let (told, notes) = self.with_tasks(move |s, who| {
            if let Some(p) = s.plugs.of(&id) { p.tasks = true }
            let own = super::app_of(&id).is_some();
            let f = board_of(s, who, &folder)?;
            // An app of ours goes with the space that is open.
            let notes: HashMap<u64, String> = if own { s.notes_in(f).map(|h| (h.id, title(h).to_owned())).collect() } else {
                let inside = f.map(|f| s.inside(f));
                s.notes.iter().filter(|h| h.trashed.is_none() && inside.as_ref().is_none_or(|x| h.folder.is_some_and(|f| x.contains(&f))) && s.note_level(who, h) >= Level::Read).map(|h| (h.id, title(h).to_owned())).collect()
            };
            let here = s.plug_page() == Some(super::num(&id));
            Ok::<_, String>((apps::tasks::told(s, |n| notes.contains_key(&n), all, words, here), notes))
        })??;
        // By name, and in each note as they are there.
        let mut by: Vec<(String, u64, Vec<apps::tasks::Told>)> = Vec::new();
        for t in told {
            if by.last().is_none_or(|b| b.1 != t.note) { by.push((crate::words::fold(&notes[&t.note]), t.note, Vec::new())) }
            if let Some(b) = by.last_mut() { b.2.push(t) }
        }
        by.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
        Ok(Value::from(by.into_iter().flat_map(|b| b.2).take(TASKS).map(|t| {
            if !words {
                let is: String = [('d', t.done), ('j', t.held), ('l', t.late), ('t', t.theirs), ('g', t.given)].iter().filter(|x| x.1).map(|x| x.0).collect();
                let part = |n: Option<String>| n.unwrap_or_else(|| "-".into());
                let mut s = format!("{:x} {:x} {} {}", t.id, t.note, t.level, if is.is_empty() { "-" } else { &is });
                if t.day.is_some() { s.push_str(&format!(" {} {}", part(t.day.map(|d| d.to_string())), part(t.minute.map(|m| m.to_string())))) }
                if let Some(of) = t.of { s.push_str(&format!(" {of:x}")) }
                return Value::from(s);
            }
            let mut o = vec![("id".to_owned(), Value::from(format!("{:x}", t.id))), ("note".into(), Value::from(format!("{:x}", t.note)))];
            let mut put = |k: &str, v: Value| o.push((k.to_owned(), v));
            if words { put("note_title", Value::from(notes[&t.note].as_str())); put("text", Value::from(t.text.as_str())) }
            if let Some(d) = t.day { put("day", Value::from(date(i64::from(d)))); }
            if let Some(m) = t.minute { put("time", Value::from(clock(m))) }
            if let Some(of) = t.of { put("part_of", Value::from(format!("{of:x}"))) }
            if t.level > 0 { put("level", Value::from(f64::from(t.level))) }
            for (k, on) in [("done", t.done), ("ticked", t.held), ("late", t.late), ("theirs", t.theirs), ("given", t.given)] { if on { put(k, Value::from(true)) } }
            Value::Object(o)
        }).collect::<Vec<_>>()))
    }

    /// Tasks and those cards of boards that are something to do, folder by folder as in the sidebar. A line has the id, the note, how far in it
    /// is, what is so, the day, the minute, what it is a part of, whom it is for with oneself first, and its folder.
    fn work(&self, folder: String, all: bool) -> Yes {
        let id = self.id.clone();
        self.with_tasks(move |s, who| {
            if let Some(p) = s.plugs.of(&id) { p.tasks = true }
            let own = super::app_of(&id).is_some();
            let f = board_of(s, who, &folder)?;
            let inside = f.map(|f| s.inside(f));
            let aside = s.left_out(f);
            let has = |h: &&Head| h.trashed.is_none() && !aside.has(h) && match &inside { Some(all) => h.folder.is_some_and(|f| all.contains(&f)), None => !own || s.shown().has(h.space) } && (own || s.note_level(who, h) >= Level::Read);
            let notes: HashMap<u64, &Head> = s.notes.iter().filter(has).map(|h| (h.id, h)).collect();
            let here = s.plug_page() == Some(super::num(&id));
            let me = s.me().map_or(0, |m| m.id);
            let people = |mut p: Vec<i64>| { p.sort_by_key(|x| (*x != me, *x)); if p.is_empty() { "-".to_owned() } else { p.iter().map(i64::to_string).collect::<Vec<_>>().join(",") } };
            let say = |n: Option<String>| n.unwrap_or_else(|| "-".into());
            let line = |id: u64, note: u64, level: u8, is: String, day: Option<i32>, minute: Option<u16>, of: Option<u64>, who: Vec<i64>| {
                let h = notes[&note];
                format!("{id:x} {note:x} {level} {} {} {} {} {} {}", if is.is_empty() { "-" } else { &is }, say(day.map(|d| d.to_string())), say(minute.map(|m| m.to_string())), say(of.map(|o| format!("{o:x}"))), people(who), apps::calendar::place_id((h.space, h.folder)))
            };
            let signs = |x: [(char, bool); 6]| x.into_iter().filter(|x| x.1).map(|x| x.0).collect::<String>();
            let mut by: HashMap<u64, Vec<String>> = HashMap::new();
            // The card is before what is in it.
            for c in apps::tasks::cards(s, |n| notes.contains_key(&n), all, here) {
                let is = signs([('c', true), ('d', c.done), ('j', c.held), ('l', c.late), ('t', !c.who.is_empty() && !c.who.contains(&me)), ('g', !c.who.is_empty())]);
                by.entry(c.id).or_default().push(line(c.id, c.id, 0, is, c.day, c.minute, None, c.who));
            }
            for t in apps::tasks::told(s, |n| notes.contains_key(&n), all, false, here) {
                let is = signs([('c', false), ('d', t.done), ('j', t.held), ('l', t.late), ('t', t.theirs), ('g', t.given)]);
                by.entry(t.note).or_default().push(line(t.id, t.note, t.level, is, t.day, t.minute, t.of, t.who));
            }
            let order: HashMap<apps::Place, usize> = apps::calendar::order(s).into_iter().enumerate().map(|(i, p)| (p, i)).collect();
            let mut by: Vec<((usize, String, u64), Vec<String>)> = by.into_iter().map(|(n, l)| { let h = notes[&n]; ((order.get(&(h.space, h.folder)).copied().unwrap_or(usize::MAX), crate::words::fold(title(h)), n), l) }).collect();
            by.sort();
            Ok(Value::from(by.into_iter().flat_map(|b| b.1).take(TASKS).map(Value::from).collect::<Vec<_>>()))
        })?
    }

    fn notes(&self, m: &Value) -> Yes {
        self.reads()?;
        let (words, tag, folder) = (str(m, "words").trim().to_owned(), crate::tags::name(str(m, "tag")), str(m, "folder").to_owned());
        let most = m.get("most").and_then(Value::as_f64).filter(|n| *n >= 1.0).map_or(MOST, |n| (n as usize).min(MOST));
        let found: Option<HashMap<u64, usize>> = if words.is_empty() { None } else {
            self.app(|s, _, _| { s.save_now(); s.saver.index() })?;
            let hits = self.door.hand.with(move |db| { while db.index()? {} db.search(&words, 5000, &crate::private::Shown::all()) })?.0;
            Some(hits.into_iter().enumerate().map(|(i, h)| (h.id, i)).collect())
        };
        // An app of ours goes with the space that is open.
        let own = super::app_of(&self.id).is_some();
        self.app(move |s, who, _| {
            let inside = hex(&folder);
            if !folder.is_empty() && inside.is_none_or(|f| s.folder(f).is_none()) { return Err("There is no such folder.".to_owned()) }
            let mut all: Vec<&Head> = s.notes.iter().filter(|h| h.trashed.is_none() && (tag.is_empty() || h.tags.contains(&tag)) && found.as_ref().is_none_or(|f| f.contains_key(&h.id))
                && inside.is_none_or(|f| h.folder.is_some_and(|at| s.path(at).contains(&f))) && s.note_level(who, h) >= Level::Read && (!own || s.shown().has(h.space))).collect();
            if let Some(f) = &found { all.sort_by_key(|h| f[&h.id]) }
            Ok(Value::from(all.into_iter().take(most).map(|h| one(s, h)).collect::<Vec<_>>()))
        })?
    }

    fn web(&self, m: &Value) -> Yes {
        let url = str(m, "url").to_owned();
        let host = board::host(&url).to_owned();
        let safe = url.starts_with("https://") || self.near && url.starts_with("http://127.0.0.1:");
        if !safe { return Err("Addresses begin with https://.".into()) }
        if !(self.near && host.starts_with("127.0.0.1")) { self.needs(&Want::Web(host.to_ascii_lowercase()), &format!("asking {host}"))? }
        let headers = m.get("headers").and_then(|h| h.as_array()).unwrap_or_default().iter().filter_map(|h| { let h = h.as_array()?; Some((h.first()?.as_str()?.to_owned(), h.get(1)?.as_str()?.to_owned())) })
            .filter(|(k, v)| !matches!(k.to_ascii_lowercase().as_str(), "host" | "cookie" | "content-length" | "transfer-encoding" | "connection") && !k.contains(['\r', '\n']) && !v.contains(['\r', '\n'])).take(20).collect();
        let body = m.get("body").and_then(|b| b.as_str());
        let c = Call { url, post: body.is_some(), headers, body: body.unwrap_or_default().as_bytes().to_vec() };
        let how = match str(m, "key").split_once(' ') {
            Some(("header", h)) => Some(How::Header(h.trim().into())),
            Some(("query", q)) => Some(How::Query(q.trim().into())),
            _ => match str(m, "key") { "bearer" => Some(How::Bearer), "basic" => Some(How::Basic), "" => None, k => return Err(format!("A key goes in as bearer, basic, header NAME or query NAME, and not as {k}.")) },
        };
        // A key of a dashboard isn't one of a plugin. Somebody gives each its own.
        let account = format!("plugin {}", self.id);
        // What is kept is how it is sent, and the key. A plugin that later wants it sent as something that the service
        // shows to everybody doesn't get it.
        let way = str(m, "key").split_whitespace().collect::<Vec<_>>().join(" ");
        let key = match &how {
            Some(_) => match keys::read(&keys::name(&host, &account))?.as_deref().and_then(|k| k.split_once('\n')) {
                Some((w, _)) if w != way => return Err(format!("Your key for {host} is only sent as {w}, and now the plugin wants it sent as {way}. If that is right, remove the key under Keys and sign-ins and give it again.")),
                k => k.map(|k| k.1.to_owned()),
            },
            None => None,
        };
        let clean = |s: String| match &key { Some(k) => web::without(s, k), None => s };
        let wants_key = how.is_some() && key.is_none();
        let got = if wants_key { Err(Stop::Key { had: false }) } else { web::get_within(c, how.as_ref().unwrap_or(&How::Bearer), key.as_deref(), self.near, 0) };
        match got {
            Ok(v) => rune_json::to_string(&v).map(|s| Value::from(clean(s))).map_err(|e| e.to_string()),
            Err(Stop::Key { had }) => {
                if how.is_some() && self.was_pressed().is_ok() {
                    let h = host.clone();
                    self.app(move |s, _, tx| window::ask_key_as(s, &h, &account, &way, tx))?;
                }
                Err(if how.is_none() { format!("{host} wants a key, and the plugin doesn\u{2019}t say how to give it one.") } else if had { format!("{host} didn\u{2019}t take the key.") } else { format!("{host} needs your key.") })
            }
            Err(Stop::Wrong(w)) => Err(clean(w)),
            Err(Stop::Busy(_)) => Err(format!("{host} is busy. Try again in a moment.")),
            Err(Stop::SignIn | Stop::Changes(_)) => Err("That can\u{2019}t be asked from here.".into()),
        }
    }
}

fn columns(all: &[Column]) -> Value {
    Value::from(all.iter().map(|c| json!({ "id": c.id.as_str(), "name": c.name.as_str(), "stage": c.stage.id() })).collect::<Vec<_>>())
}

/// The folder with this id, or all of them when there is none.
fn board_of(s: &App, who: &str, folder: &str) -> Result<Option<u64>, String> {
    if folder.is_empty() { return Ok(None) }
    hex(folder).and_then(|f| s.folder(f)).filter(|f| s.level(who, f.space, Some(f.id)) >= Level::Read).map(|f| Some(f.id)).ok_or_else(|| "There is no such folder.".into())
}

/// A note as a plugin gets it in a list.
fn one(s: &App, h: &Head) -> Value {
    let c = s.column(h);
    json!({
        "id": format!("{:x}", h.id), "title": title(h), "folder": h.folder.map(|f| format!("{f:x}")).unwrap_or_default(), "folder_name": if h.folder.is_some() { s.folder_name(h.folder) } else { "Inbox" },
        "tags": words(h.tags.iter().cloned()), "day": crate::event::next(s, h).map_or(Value::Null, |d| Value::from(date(d.day))), "time": h.date.and_then(|d| d.minute).map_or(Value::Null, |m| Value::from(clock(m))),
        "column": c.map(|c| c.id.clone()).unwrap_or_default(), "column_name": c.map(|c| c.name.clone()).unwrap_or_default(), "pinned": h.pinned, "edited": h.edited, "created": h.created, "begins": h.preview.as_str()
    })
}
