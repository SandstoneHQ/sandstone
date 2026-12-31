//! What an agent can do with projects and templates.

use super::*;
use crate::project::{HEALTH, Health, Thing, Update};
use crate::starter::{self, Dates, To};
use crate::templates::{self, READY};
use crate::updates;

/// How many late and coming things of one project an agent hears of. The rest it can ask Tasks and Calendar for.
const MOST: usize = 20;

fn day(d: i32) -> String {
    day_words(i64::from(d))
}

fn read_due(said: &str, today: i64) -> Yes<Option<i32>> {
    if said.trim().is_empty() { return Ok(None) }
    when::read_day(said.trim(), today).and_then(|d| i32::try_from(d).ok()).map(Some).ok_or_else(|| format!("{said} isn't a day. Write it as 2026-12-30").into())
}

fn health(said: &str) -> Yes<Health> {
    let low = said.trim().to_lowercase();
    HEALTH.into_iter().find(|h| h.name().to_lowercase() == low).ok_or_else(|| format!("{said} isn't a status of a project. Use On track, At risk or Blocked").into())
}

/// A task with its day and its id.
fn task(s: &App, i: usize) -> Option<String> {
    let t = s.apps.tasks.all.get(i)?;
    let when = planned::words(s, &page::plan_in(t.data.kind));
    Some(format!("{}{} (task {:x})", t.data.text.replace('\n', " "), if when.is_empty() { String::new() } else { format!(" \u{b7} {when}") }, t.data.id))
}

/// The projects there are, or all about one. What is done in them needs every checkbox, which are read when something changed.
pub fn read(c: &Call) -> Yes<Read> {
    if let Some(turn) = c.app(|s, _, _| Ok(s.tasks_known()))? {
        let (all, named) = c.door.hand.with(|db| Ok((db.ticks()?, db.named_people()?)))?;
        c.app(move |s, _, _| { s.tasks_read(turn, all, named); Ok(()) })?;
    }
    c.app(|s, who, a| said(s, who, a))
}

fn said(s: &App, who: &str, a: &Args) -> Yes<Read> {
    let today = s.wall().day();
    let about = |f: &Folder| {
        let x = crate::project::facts_of(s, f.id, |h| !unseen(s, who, h));
        let mut out = match f.project { Some(h) if h != Health::Unsaid => h.name().to_owned(), _ => "No update yet".to_owned() };
        let _ = match f.due { Some(d) => write!(out, ", due {} ({})", day(d), x.left(today).to_lowercase()), None => write!(out, ", no due date") };
        let _ = write!(out, ", {} of {} tasks and cards done", x.done.0, x.done.1);
        if x.late_all > 0 { let _ = write!(out, ", {} late", x.late_all); }
        (out, x)
    };
    let Some(name) = a.str("folder") else {
        let aside = s.left_out(None);
        let all: Vec<&Folder> = s.folders.iter().filter(|f| f.project.is_some() && !hidden(s, who, f.space, Some(f.id)) && !aside.holds(f.id)).collect();
        let mut says = some(all.len(), "project");
        for f in all { let _ = write!(says, "\n- {} [{:x}]: {}", seen_path(s, who, (f.space, Some(f.id))), f.id, about(f).0); }
        return Ok(Read { says: cut(&says, 0), words: "Looked at the projects".into(), place: String::new(), notes: Vec::new() });
    };
    let id = find_folder(s, who, name)?;
    let f = s.folder(id).ok_or("That folder is gone")?;
    if f.project.is_none() { return Err(format!("{} is a folder without a project page. projects_set gives it one", f.name).into()) }
    let (line, x) = about(f);
    let mut says = format!("{} [{id:x}]\n{line}", f.name);
    let thing = |t: &Thing| match t {
        Thing::Note(n) => s.note(*n).map(|h| format!("{} [{n:x}]{}", title(h), h.date.map(|d| format!(", {}", date_words(d))).unwrap_or_default())),
        Thing::Task(i) => task(s, *i),
    };
    let mut part = |name: &str, all: Vec<String>, n: usize| {
        if n == 0 { return }
        let _ = write!(says, "\n\n{name} ({n})");
        for l in all { let _ = write!(says, "\n- {l}"); }
        if n > MOST { let _ = write!(says, "\n- and {} more", n - MOST); }
    };
    part("Late", x.late.iter().take(MOST).filter_map(thing).collect(), x.late.len());
    part("Coming up", x.next.iter().take(MOST).filter_map(|n| thing(&n.1)).collect(), x.next.len());
    part("Tasks without a date", x.free.iter().take(MOST).filter_map(|i| task(s, *i)).collect(), x.free.len());
    let news: Vec<(&Head, Update)> = updates::of(s, id).into_iter().filter(|(h, _)| !unseen(s, who, h)).collect();
    part("Updates, the latest first", news.iter().take(MOST).map(|(h, u)| format!("{}, {}{}: {} [{:x}]", stamp(u.at, s.offset), u.health.name(), if u.by == 0 { String::new() } else { format!(", {}", s.called(u.by)) }, h.preview, h.id)).collect(), news.len());
    Ok(Read { says: cut(&says, 0), words: format!("Looked at the project {}", f.name), place: place_path(s, (f.space, Some(id))), notes: Vec::new() })
}

/// Gives a folder a project page, and a due date.
pub fn set(s: &mut App, who: &str, a: &Args) -> Yes<Plan> {
    let id = find_folder(s, who, a.str("folder").unwrap_or_default())?;
    let f = s.folder(id).ok_or("That folder is gone")?;
    if !s.may_change_folder(f) { return Err(format!("{} belongs to somebody who lets this person only read it", f.name).into()) }
    let was = (f.project, f.due);
    let due = match a.str("due") { Some(d) => read_due(d, when::today(s.offset))?, None => f.due };
    let now = if a.flag("page", true) { (f.project.or(Some(Health::Unsaid)), due) } else { (None, f.due) };
    if was == now { return Err(nothing(&format!("{} is like that already", f.name))) }
    let mut show = Vec::new();
    if was.0.is_some() != now.0.is_some() { show.push(Line::Row("Project page".into(), if now.0.is_some() { "On" } else { "Off" }.into())) }
    if was.1 != now.1 { show.push(Line::Row("Due date".into(), now.1.map_or("None".into(), day))) }
    let (wants, did) = match (was.0.is_some(), now.0.is_some(), was.1 != now.1, now.1) {
        (true, false, ..) => (format!("take the project page off {}", f.name), format!("Took the project page off {}", f.name)),
        (.., true, Some(d)) => (format!("set the due date of {}", f.name), format!("{} is due {}", f.name, day(d))),
        (.., true, None) => (format!("take the due date off {}", f.name), format!("Took the due date off {}", f.name)),
        _ => (format!("give {} a project page", f.name), format!("Gave {} a project page", f.name)),
    };
    Ok(Plan { wants, says: format!("Done. {did}"), did, spots: vec![(f.space, Some(id))], show, ops: vec![Op::Project { folder: id, was, now }], ..Plan::default() })
}

/// Writes how a project goes, for everybody in it.
pub fn update(s: &mut App, who: &str, a: &Args) -> Yes<Plan> {
    let id = find_folder(s, who, a.str("folder").unwrap_or_default())?;
    let h = health(a.str("status").unwrap_or_default())?;
    let f = s.folder(id).ok_or("That folder is gone")?;
    if f.project.is_none() { return Err(format!("{} is a folder without a project page. projects_set gives it one", f.name).into()) }
    let mut blocks = write::blocks(a.str("text").unwrap_or_default(), &[]);
    if blocks.iter().all(|d| shown(d).trim().is_empty()) { return Err("text is empty".into()) }
    let head = updates::head(s, f.space, id, h);
    blocks.insert(0, Data::new(Kind::Title, head.title.clone()));
    links_there(s, &blocks)?;
    dashboards_right(&[], &blocks)?;
    let mut show = vec![Line::Row(f.name.clone(), h.name().into())];
    show.extend(blocks.iter().skip(1).filter(|d| !shown(d).trim().is_empty()).map(|d| Line::Added(shown(d))));
    let says = format!("Done. The update is {:x}", head.id);
    let mut ops = vec![Op::New { head: Box::new(head), blocks }];
    if f.project != Some(h) && s.may_change_folder(f) { ops.push(Op::Project { folder: id, was: (f.project, f.due), now: (Some(h), f.due) }) }
    Ok(Plan { wants: format!("post an update on {}", f.name), did: format!("Posted an update on {}", f.name), says, spots: vec![(f.space, Some(id))], show: few(show), ops, ..Plan::default() })
}

/// Templates somebody saved, where the agent may look: whether it is for a project, its id and its name.
fn own(s: &App, who: &str) -> Vec<(bool, u64, String)> {
    let mut all: Vec<(bool, u64, String)> = s.notes.iter().filter(|h| s.is_note_template(h) && !unseen(s, who, h)).map(|h| (false, h.id, title(h).to_owned())).collect();
    all.extend(s.folders.iter().filter(|f| f.parent.and_then(|p| s.folder(p)).is_some_and(|p| p.templates) && !hidden(s, who, f.space, Some(f.id))).map(|f| (true, f.id, f.name.clone())));
    all.sort_by_cached_key(|x| (x.0, crate::words::fold(&x.2), x.1));
    all
}

pub fn list(s: &App, who: &str) -> Yes<Read> {
    let own = own(s, who);
    let mut says = String::new();
    for (project, name) in [(false, "For notes"), (true, "For projects")] {
        let _ = write!(says, "{}{name}", if project { "\n\n" } else { "" });
        for (_, id, n) in own.iter().filter(|x| x.0 == project) { let _ = write!(says, "\n- {n} [{id:x}], saved by the people here"); }
        for r in READY.iter().filter(|r| r.days.is_some() == project) { let _ = write!(says, "\n- {}: {}", r.name, r.about); }
    }
    Ok(Read { says: cut(&says, 0), words: "Looked at the templates".into(), place: String::new(), notes: Vec::new() })
}

/// Starts a note or a project from a template.
pub fn begin(s: &mut App, who: &str, a: &Args) -> Yes<Plan> {
    let said = a.str("template").unwrap_or_default().trim();
    let own = own(s, who);
    let id = u64::from_str_radix(said, 16).ok();
    let fold = crate::words::fold(said);
    let hit: Vec<&(bool, u64, String)> = own.iter().filter(|x| Some(x.1) == id || crate::words::fold(&x.2) == fold).collect();
    if hit.len() > 1 { return Err(format!("There are several templates called {said}. Use an id from templates_list").into()) }
    let ready = READY.iter().find(|r| crate::words::fold(r.name) == fold).filter(|_| hit.is_empty());
    let (project, called) = match (hit.first(), ready) {
        (Some(x), _) => (x.0, x.2.clone()),
        (None, Some(r)) => (r.days.is_some(), r.name.to_owned()),
        (None, None) => return Err(format!("There is no template {said}. templates_list has those there are").into()),
    };
    let (space, folder) = match a.str("in") {
        Some(p) => match find_place(s, who, p, true)? { Where::Space(x) => (x, None), Where::At(p) => p },
        None => home(s, who)?,
    };
    let today = s.wall().day();
    let name = write::line(a.str("name").unwrap_or_default());
    let inside = folder.map_or_else(|| s.space_name(space).to_owned(), |p| s.folder_name(Some(p)).to_owned());
    if !project {
        if a.str("due").is_some() { return Err(format!("{called} is a template for a note, which has no due date").into()) }
        let (mut blocks, tags) = match hit.first() {
            Some(x) => (templates::clean(s.saver.hand().load(x.1)?, today).into_iter().map(|x| x.0).collect(), s.note(x.1).map(|h| h.tags.clone()).unwrap_or_default()),
            None => (ready.map(|r| r.note()).unwrap_or_default(), Vec::new()),
        };
        if let (false, Some(t)) = (name.is_empty(), blocks.first_mut()) { (t.text, t.marks) = (name.clone(), Vec::new()) }
        let title = blocks.first().map(|t| t.text.clone()).unwrap_or_default();
        let now = when::now();
        let head = Head { id: new_id(), title: title.clone(), created: now, edited: now, folder, space, tags, ..Head::default() };
        let mut show = vec![Line::Row(called.clone(), title.clone())];
        show.extend(blocks.iter().skip(1).filter(|d| !shown(d).trim().is_empty()).map(|d| Line::Added(shown(d))));
        let says = format!("Done. The note is {:x}, {}", head.id, links::address(head.id));
        return Ok(Plan { wants: format!("start a note from {called}"), did: format!("Added {title} from the template {called}"), says, spots: vec![(space, folder)], show: few(show), ops: vec![Op::New { head: Box::new(head), blocks }], ..Plan::default() });
    }
    let due = a.str("due").map(|d| read_due(d, when::today(s.offset))).transpose()?.flatten();
    if due.is_some_and(|d| d < today) { return Err("due is in the past".into()) }
    let from = match hit.first() { Some(x) => starter::read(s, x.1).ok_or("That template is gone")?, None => ready.map(|r| r.project(today)).ok_or("That template is gone")? };
    let name = match name.is_empty() {
        false => name,
        true if s.folders.iter().any(|f| f.space == space && f.name == from.old.name && !s.is_template(Some(f.id))) => starter::again(s, &from.old.name),
        true => from.old.name.clone(),
    };
    let mut made = starter::make(s, &from, &To { name: name.clone(), parent: folder, space, dates: due.map_or(Dates::None, Dates::Until) });
    (made.folder.project, made.folder.due) = (Some(Health::Unsaid), due);
    let mut show = vec![Line::Added(name.clone())];
    if let Some(d) = due { show.push(Line::Row("Due date".into(), day(d))) }
    show.extend(made.folders.iter().map(|f| Line::Added(f.name.clone())));
    show.extend(made.notes.iter().map(|n| Line::Added(match n.head.date { Some(d) => format!("{}, {}", n.head.title, date_words(d)), None => n.head.title.clone() })));
    show.extend(made.canvases.iter().map(|c| Line::Added(c.0.name.clone())));
    let says = format!("Done. {name} is {:x}, with {}", made.folder.id, some(made.notes.len(), "note"));
    let ops = std::iter::once(made.folder).chain(made.folders).map(|folder| Op::Folder { folder, on: true })
        .chain(made.canvases.into_iter().flat_map(|(canvas, now)| { let id = canvas.id; [Op::Canvas { canvas, on: true }, Op::Things { canvas: id, was: Vec::new(), now }] }))
        .chain(made.notes.into_iter().map(|n| Op::New { head: Box::new(n.head), blocks: n.changes.written.into_iter().map(|x| x.0).collect() })).collect();
    Ok(Plan { wants: format!("start a project in {inside} from {called}"), did: format!("Started the project {name} from {called}"), says, spots: vec![(space, folder)], show: few(show), ops, ..Plan::default() })
}
