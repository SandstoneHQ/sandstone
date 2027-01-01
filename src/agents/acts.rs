//! What agents can do. It is the part of `actions::ALL` that is about notes, with a description that an agent can
//! work from. Sharing, inviting, publishing, paying and emptying the Trash are not here, so no level allows them.

use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use rune_json::Value;

use super::ops::{Fit, Line, Op, Plan, name, rows, shown, undo_of};
use super::{Door, Entry, Level, Spot, To, client, write};
use crate::app::App;
use crate::apps::{Id, Place, canvas, kanban};
use crate::doc::{Data, Kind, new_id};
use crate::library::title;
use crate::spaces;
use crate::stage::{Column, STAGES, Stage};
use crate::store::{Folder, Given, Head};
use crate::times::Times;
use crate::when::{self, Date};
use crate::{links, plan, planned, tags};
use crate::apps::tasks as page;

mod projects;

/// How much one answer says. Agents cut off what is much longer.
const LONG: usize = 60_000;
/// How long a card waits for somebody.
const WAITS: Duration = Duration::from_secs(600);
/// So many notes in one change.
const MOST: usize = 500;

pub struct Tool {
    pub id: &'static str,
    /// For the list of actions, with a line about it.
    pub name: &'static str,
    pub line: &'static str,
    /// It is there only while somebody has this app.
    pub app: Option<Id>,
    pub changes: bool,
    /// For the agent.
    pub tells: &'static str,
    /// The fields it takes, as JSON, and those it can't do without.
    pub takes: &'static str,
    pub needs: &'static [&'static str],
}

const NOTES: &str = r#""notes":{"type":"array","items":{"type":"string"},"description":"Ids of notes"}"#;

/// The fields of an event that `read_times` understands.
macro_rules! times { () => { r#""ends":{"type":"string","description":"14:30, 90 minutes, or a last day such as 2027-01-03"},"repeats":{"type":"string","description":"every day, every monday, every 2 weeks, every month"},"until":{"type":"string","description":"The last day it can repeat on"},"except":{"type":"array","items":{"type":"string"},"description":"Days on which it doesn't happen"},"reminder":{"type":"string","description":"How long before, such as 10 minutes or 1 day, or none"}"# } }

/// `$notes` in the fields stands for [`NOTES`].
pub static ALL: &[Tool] = &[
    Tool { id: "notes_search", name: "Search", line: "Find notes by their words, folder, tag or date", app: None, changes: false,
        tells: "Find notes. Give words to look for, a folder, a tag, or nothing to get the notes that were edited last. Answers with titles and ids; use notes_read for what they say.",
        takes: r#""words":{"type":"string","description":"Every one of these words is in the note"},"folder":{"type":"string","description":"Only in this folder and the folders inside it: its name, path or id"},"tag":{"type":"string"},"most":{"type":"integer","description":"How many at most, 30 if you leave it out"}"#, needs: &[] },
    Tool { id: "notes_read", name: "Read a note", line: "Its words, tags, date and folder", app: None, changes: false,
        tells: "Read one or more notes as Markdown, with their folder, tags, date and column. Links to sandstone://block/... stand for pictures, files, boards and drawings in the note.",
        takes: r#"$notes,"from":{"type":"integer","description":"For a very long note: the letter to go on from"}"#, needs: &["notes"] },
    Tool { id: "notes_create", name: "New note", line: "Make a note in a folder you may change", app: None, changes: true,
        tells: "Make a note. The title is not part of the text.",
        takes: concat!(r#""title":{"type":"string"},"text":{"type":"string","description":"Markdown"},"folder":{"type":"string","description":"Name, path or id. The Inbox of Personal if you leave it out"},"tags":{"type":"array","items":{"type":"string"}},"date":{"type":"string","description":"2026-12-30 or 2026-12-30 14:00"},"#, times!()), needs: &["title"] },
    Tool { id: "notes_write", name: "Write in a note", line: "Add to a note, or change its words. The old ones stay as a version", app: None, changes: true,
        tells: "Change what a note says. Do one of these: `append` adds Markdown at the end; `old` and `new` replace a piece of the text exactly as notes_read shows it, which has to be there once; `text` replaces all of it, so read the note first and keep what should stay, also the sandstone://block/ links. `title` changes the title and can go with any of them.",
        takes: r#""note":{"type":"string"},"append":{"type":"string"},"old":{"type":"string"},"new":{"type":"string"},"text":{"type":"string"},"title":{"type":"string"}"#, needs: &["note"] },
    Tool { id: "notes_move", name: "Move to a folder", line: "Put notes in another folder", app: None, changes: true,
        tells: "Move notes to another folder, or to an Inbox.", takes: r#"$notes,"folder":{"type":"string","description":"Name, path or id, or Inbox"}"#, needs: &["notes", "folder"] },
    Tool { id: "notes_tag", name: "Add or remove tags", line: "On one note or many", app: None, changes: true,
        tells: "Add tags to notes, or take them off.", takes: r#"$notes,"add":{"type":"array","items":{"type":"string"}},"remove":{"type":"array","items":{"type":"string"}}"#, needs: &["notes"] },
    Tool { id: "notes_people", name: "Give notes to people", line: "Say who a note or a card is for", app: None, changes: true,
        tells: "Say who notes are for, or take people off. Their faces are on the cards of the board. Only people who can open the notes. Give names or email addresses, or `me` for the person whose notes these are.", takes: r#"$notes,"add":{"type":"array","items":{"type":"string"}},"remove":{"type":"array","items":{"type":"string"}}"#, needs: &["notes"] },
    Tool { id: "notes_pin", name: "Pin or unpin", line: "Keep a note at the top of its folder", app: None, changes: true,
        tells: "Pin notes to the top of the list, or unpin them with `on` false.", takes: r#"$notes,"on":{"type":"boolean"}"#, needs: &["notes"] },
    Tool { id: "notes_trash", name: "Move to Trash", line: "It can be put back. Agents can\u{2019}t empty the Trash", app: None, changes: true,
        tells: "Move notes to the Trash. The person can put them back. You can't delete anything permanently.", takes: "$notes", needs: &["notes"] },
    Tool { id: "notes_versions", name: "Older versions", line: "What a note said before", app: None, changes: false,
        tells: "The older versions of a note: a list of when they were written, or with `at` from that list, what the note said then.",
        takes: r#""note":{"type":"string"},"at":{"type":"integer"}"#, needs: &["note"] },
    Tool { id: "dashboards_guide", name: "Dashboard guide", line: "How dashboards are written, for an agent that makes one", app: None, changes: false,
        tells: "How to write a dashboard: live numbers and charts in a note, from a web API, an MCP server, or the person's own notes, tasks and tables. Read it before you write or change a code block that starts with ```dashboard. Never put a key in one; Sandstone asks the person for it.", takes: "", needs: &[] },
    Tool { id: "folders_list", name: "List folders", line: "Folders, spaces, and how many notes are in them", app: None, changes: false,
        tells: "Every space and folder you may see, how many notes are in each, and what you may do there. A good first call.", takes: "", needs: &[] },
    Tool { id: "folders_create", name: "New folder", line: "Make a folder inside another", app: None, changes: true,
        tells: "Make a folder, in another folder or at the top of a space.", takes: r#""name":{"type":"string"},"in":{"type":"string","description":"The folder or space it goes in. Personal if you leave it out"}"#, needs: &["name"] },
    Tool { id: "projects_read", name: "Look at projects", line: "Status, due date, what is late, and updates", app: None, changes: false,
        tells: "The projects there are, with their status, due date and how much is done. With `folder`, one of them: what is late, what comes next, and the updates people wrote.",
        takes: r#""folder":{"type":"string","description":"The folder of a project: its name, path or id"}"#, needs: &[] },
    Tool { id: "projects_set", name: "Set up a project", line: "Give a folder a project page and a due date", app: None, changes: true,
        tells: "Give a folder a project page, and set the day it is due. An empty `due` takes the day off. `page` false takes the project page off again; everything in the folder stays.",
        takes: r#""folder":{"type":"string"},"due":{"type":"string","description":"2026-12-30"},"page":{"type":"boolean"}"#, needs: &["folder"] },
    Tool { id: "projects_update", name: "Post an update", line: "Say how a project goes. Everybody in it is told", app: None, changes: true,
        tells: "Post an update on a project: its status and a few sentences. Everybody in the project is told, so read the project first and write only what is true.",
        takes: r#""folder":{"type":"string"},"status":{"type":"string","enum":["On track","At risk","Blocked"]},"text":{"type":"string","description":"Markdown, a few sentences"}"#, needs: &["folder", "status", "text"] },
    Tool { id: "templates_list", name: "List templates", line: "Notes and projects to start from", app: None, changes: false,
        tells: "Templates for notes and for whole projects: those that people saved, and ready-made ones.", takes: "", needs: &[] },
    Tool { id: "templates_use", name: "Start from a template", line: "Make a note or a project from one", app: None, changes: true,
        tells: "Start a note or a project from a template. A project gets its folder, notes, cards and tasks, with their days counted back from `due`. Without `due` they have no days.",
        takes: r#""template":{"type":"string","description":"Its name, or its id from templates_list"},"name":{"type":"string","description":"What the new note or project is called"},"in":{"type":"string","description":"The folder or space it goes in. Personal if you leave it out"},"due":{"type":"string","description":"For a project: 2026-12-30"}"#, needs: &["template"] },
    Tool { id: "kanban_read", name: "Look at Board", line: "The statuses of a folder and the cards in them", app: Some(Id::Kanban), changes: false,
        tells: "The board of a folder: its columns in order, and the notes that are cards in them.", takes: r#""folder":{"type":"string"}"#, needs: &["folder"] },
    Tool { id: "kanban_add", name: "New card", line: "Make a card with a status", app: Some(Id::Kanban), changes: true,
        tells: "Make a note that is a card on the board of a folder. It goes last in its column.",
        takes: r#""folder":{"type":"string"},"column":{"type":"string","description":"The first one if you leave it out"},"title":{"type":"string"},"text":{"type":"string","description":"Markdown"}"#, needs: &["folder", "title"] },
    Tool { id: "kanban_move", name: "Move a card", line: "Give cards another status, or another place under it", app: Some(Id::Kanban), changes: true,
        tells: "Put notes in a column of the board of the folder they are in. They go last there, or above the card `before`.",
        takes: r#"$notes,"column":{"type":"string"},"before":{"type":"string","description":"The id of a card in that column"}"#, needs: &["notes", "column"] },
    Tool { id: "kanban_columns", name: "Change statuses", line: "Add, rename, reorder or remove a status. No card is lost", app: Some(Id::Kanban), changes: true,
        tells: "Set the columns of a folder's board: all their names, in order. A name that is missing removes that column, and its cards go to the one beside it. Give new names of columns that stay in `rename`, as old name to new name.",
        takes: r#""folder":{"type":"string"},"columns":{"type":"array","items":{"type":"string"}},"rename":{"type":"object","additionalProperties":{"type":"string"}}"#, needs: &["folder", "columns"] },
    Tool { id: "calendar_read", name: "Look at Calendar", line: "Notes with a date, between two days", app: Some(Id::Calendar), changes: false,
        tells: "Notes with a date between two days, both included. From today for 30 days if you leave them out.",
        takes: r#""from":{"type":"string","description":"2026-12-01"},"to":{"type":"string"},"folder":{"type":"string"}"#, needs: &[] },
    Tool { id: "calendar_set", name: "Set the date", line: "Give notes a day and a time, or take them off", app: Some(Id::Calendar), changes: true,
        tells: "Give notes a date, such as 2026-12-30 or 2026-12-30 14:00. An empty date takes it off. An event can also have an end, repeat, and remind. What you leave out stays, and an empty value takes it off. To take out single days of one that repeats, give them in `except`.", takes: concat!(r#"$notes,"date":{"type":"string"},"#, times!()), needs: &["notes"] },
    Tool { id: "calendar_free", name: "Find free time", line: "Gaps between dated notes", app: Some(Id::Calendar), changes: false,
        tells: "Free time between two days: the gaps between dated notes from 9:00 to 18:00. A note without an end counts as an hour.",
        takes: r#""from":{"type":"string"},"to":{"type":"string"}"#, needs: &[] },
    Tool { id: "tasks_read", name: "Look at Tasks", line: "Every checkbox, with the note it is in", app: Some(Id::Tasks), changes: false,
        tells: "Checkboxes in all notes that are still open, with who each is for, its day, how it comes back, the note it is in and its id. `done` true gives the ticked ones too.",
        takes: r#""folder":{"type":"string"},"done":{"type":"boolean"}"#, needs: &[] },
    Tool { id: "tasks_add", name: "Add a task", line: "Add a checkbox to a note", app: Some(Id::Tasks), changes: true,
        tells: "Add checkboxes to a note, after the last one in it, or at its end. At the end of its words a task can say who it is for and when, such as `Clean the oven @Teo every friday at 10` or `Send the price on 14 May`.", takes: r#""note":{"type":"string"},"tasks":{"type":"array","items":{"type":"string"}}"#, needs: &["note", "tasks"] },
    Tool { id: "tasks_tick", name: "Tick or untick", line: "Tick a checkbox in the note it is in", app: Some(Id::Tasks), changes: true,
        tells: "Tick checkboxes, or untick them with `done` false. One that comes back goes to its next day. The ids come from tasks_read.", takes: r#""tasks":{"type":"array","items":{"type":"string"}},"done":{"type":"boolean"}"#, needs: &["tasks"] },
    Tool { id: "table_read", name: "Look at Table", line: "A folder as rows, sorted or filtered", app: Some(Id::Table), changes: false,
        tells: "The notes of a folder as a table, with status, date, tags and when they were edited.",
        takes: r#""folder":{"type":"string"},"sort":{"type":"string","enum":["title","status","date","edited","created"]},"status":{"type":"string"},"tag":{"type":"string"}"#, needs: &["folder"] },
    Tool { id: "table_set", name: "Change a value", line: "Set the status or date of one or more rows", app: Some(Id::Table), changes: true,
        tells: "Set the status, the date, or both, of one or more notes. An empty value takes it off.", takes: r#"$notes,"status":{"type":"string"},"date":{"type":"string"}"#, needs: &["notes"] },
    Tool { id: "people_read", name: "Look at People", line: "Names, phones, emails and what they do", app: Some(Id::People), changes: false,
        tells: "People with a page of their own: what they do, phone, email, and the id of their page, which notes_read reads. With `person`, also every line in other notes that names them.",
        takes: r#""person":{"type":"string","description":"Part of a name, or what they do"},"folder":{"type":"string"}"#, needs: &[] },
    Tool { id: "canvas_read", name: "Look at Canvas", line: "What is on a canvas and how it is connected", app: Some(Id::Canvas), changes: false,
        tells: "What is on a canvas, as lines of text: `API -> Worker: saves` is an arrow, and `[Our servers]` begins an area. Without `canvas` it lists the canvases there are.",
        takes: r#""canvas":{"type":"string","description":"Name or id"}"#, needs: &[] },
    Tool { id: "canvas_draw", name: "Add from text", line: "Place shapes and arrows from a few lines of text", app: Some(Id::Canvas), changes: true,
        tells: "Draw on a canvas from lines of text, below what is there. One line for each connection: `Phone app -> API -> PostgreSQL: saves`. `-->` is dashed and `<->` points both ways. `Name (details)` adds a smaller line. `[Our servers]` on a line of its own begins an area, and a blank line ends it. Known names such as PostgreSQL, Redis, S3 or Stripe get their logo. A canvas that isn't there is made.",
        takes: r#""canvas":{"type":"string","description":"Name or id"},"text":{"type":"string"},"folder":{"type":"string","description":"For a new canvas: the folder it goes in"},"space":{"type":"string","description":"For a new canvas in no folder: the space it goes in, Personal if you leave it out"}"#, needs: &["canvas", "text"] },
];

pub fn get(id: &str) -> Option<&'static Tool> {
    ALL.iter().find(|t| t.id == id)
}

/// Those there are with these apps.
pub fn with(has: impl Fn(Id) -> bool) -> impl Iterator<Item = &'static Tool> {
    ALL.iter().filter(move |t| t.app.is_none_or(&has))
}

impl Tool {
    pub(crate) fn of_projects(&self) -> bool {
        matches!(self.id.split_once('_'), Some(("projects" | "templates", _)))
    }

    /// What its fields are, as JSON Schema.
    pub fn schema(&self) -> String {
        let takes = self.takes.replace("$notes", NOTES);
        let why = if !self.changes { "" } else { r#""why":{"type":"string","description":"One short sentence for the person, who may be asked: why you want this change"}"# };
        let both = [takes.as_str(), why].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(",");
        let needs = self.needs.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(",");
        format!(r#"{{"type":"object","properties":{{{both}}},"required":[{needs}],"additionalProperties":false}}"#)
    }
}

/// Why something can't be done, for the agent. `off` is for the list too: somebody has not allowed it.
#[derive(Debug, Default)]
pub struct No {
    pub says: String,
    pub off: Option<String>,
}

impl<T: Into<String>> From<T> for No {
    fn from(says: T) -> No {
        No { says: says.into(), off: None }
    }
}

type Yes<T> = Result<T, No>;

/// What was read, and what the list says about it.
struct Read {
    says: String,
    words: String,
    place: String,
    notes: Vec<u64>,
}

/// The fields an agent gave.
#[derive(Clone)]
struct Args(Arc<Value>);

impl Args {
    fn str(&self, k: &str) -> Option<&str> {
        self.0.get(k)?.as_str()
    }

    fn list(&self, k: &str) -> Vec<String> {
        match self.0.get(k) {
            Some(Value::Array(all)) => all.iter().filter_map(|v| v.as_str()).map(str::to_owned).collect(),
            Some(Value::String(one)) => vec![one.clone()],
            _ => Vec::new(),
        }
    }

    fn flag(&self, k: &str, or: bool) -> bool {
        self.0.get(k).and_then(|v| v.as_bool()).unwrap_or(or)
    }

    fn number(&self, k: &str) -> Option<i64> {
        self.0.get(k)?.as_i64()
    }

    /// Fields it doesn't have, and those that are missing.
    fn check(&self, t: &Tool) -> Yes<()> {
        let schema = rune_json::parse_owned(&t.schema()).map_err(|e| e.to_string())?;
        let has = schema.get("properties").and_then(|p| p.as_object()).unwrap_or_default();
        let names = || has.iter().map(|p| p.0.as_str()).collect::<Vec<_>>().join(", ");
        for (k, v) in self.0.as_object().unwrap_or_default() {
            let Some(p) = has.iter().find(|p| p.0 == *k) else { return Err(format!("{} has no field {k}. It has {}", t.id, names()).into()) };
            let fits = match p.1.get("type").and_then(|x| x.as_str()).unwrap_or_default() {
                "string" => v.as_str().is_some(),
                "array" => v.as_str().is_some() || v.as_array().is_some_and(|a| a.iter().all(|x| x.as_str().is_some())),
                "boolean" => v.as_bool().is_some(),
                "integer" => v.as_i64().is_some(),
                _ => v.as_object().is_some(),
            };
            if !fits && !matches!(v, Value::Null) {
                return Err(format!("{k} has to be {}", match p.1.get("type").and_then(|x| x.as_str()).unwrap_or_default() { "array" => "a list of strings", "string" => "a string", "boolean" => "true or false", "integer" => "a whole number", _ => "an object" }).into());
            }
        }
        match t.needs.iter().find(|n| matches!(self.0.get(n), None | Some(Value::Null))) {
            Some(n) => Err(format!("{} needs {n}", t.id).into()),
            None => Ok(()),
        }
    }
}

/// A call from an agent, on a thread of its own.
struct Call<'a> {
    door: &'a Door,
    who: String,
    args: Args,
}

impl Call<'_> {
    /// Runs `f` in the app, with who calls and what they gave.
    fn app<T: Send + 'static>(&self, f: impl FnOnce(&mut App, &str, &Args) -> Yes<T> + Send + 'static) -> Yes<T> {
        let (who, args) = (self.who.clone(), self.args.clone());
        self.door.app(move |s, _| f(s, &who, &args))?
    }

    /// The note and all of its blocks, as they are now.
    fn note(&self, id: u64) -> Yes<(Head, Vec<Data>)> {
        let (head, open) = self.app(move |s, _, _| {
            s.save_now();
            let h = s.note(id).cloned().ok_or("That note is gone")?;
            let open = s.open.as_ref().is_some_and(|o| o.id == id) && !s.reads();
            Ok((h, open.then(|| s.doc.data())))
        })?;
        let blocks = match open {
            Some(b) => b,
            None => self.door.hand.load(id)?.into_iter().map(|r| r.0).collect(),
        };
        Ok((head, blocks))
    }
}

/// Does what an agent asks, and gives what to tell it. `gone` says whether it still waits for that.
pub fn run(door: &Door, who: &str, called: &str, tool: &str, args: Value, gone: &dyn Fn() -> bool) -> Result<String, String> {
    let Some(t) = get(tool) else { return Err(format!("There is no action called {tool}")) };
    let c = Call { door, who: who.into(), args: Args(Arc::new(args)) };
    let (id, called, app) = (c.who.clone(), called.to_owned(), t.app);
    // An agent on another machine reads a copy, which has to be there first.
    let since = if door.app(|s, _| s.is_client())? { client::ready(door, gone)? } else { None };
    door.app(move |s, tx| {
        // A plugin was let in by its own window, and what it may do is looked at with every action.
        if crate::plug::is(&id) { return Ok(()) }
        super::meet(s, &id, &called, t.changes, tx)?;
        match app.filter(|a| !s.has_app(*a)) {
            Some(a) => Err(format!("{} isn't added in Sandstone. The person can add it under Apps", a.info().name)),
            None => Ok(()),
        }
    })??;
    let done = c.args.check(t).and_then(|()| if t.changes { change(&c, t, gone) } else { read(&c, t).map(|r| r + &client::late(since)) });
    done.map_err(|no| {
        if let Some(off) = no.off {
            let e = Entry { who: c.who.clone(), act: t.id, words: t.name.into(), place: String::new(), no: Some(off), read: Vec::new(), undo: None };
            let _ = door.app(move |s, _| super::log(s, e));
        }
        no.says
    })
}

fn change(c: &Call, t: &'static Tool, gone: &dyn Fn() -> bool) -> Yes<String> {
    let mut allowed = None;
    for turn in 0..12 {
        let mut p = plan(c, t)?;
        p.why = c.args.str("why").unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(280).collect();
        let (who, spots) = (c.who.clone(), p.spots.clone());
        let (level, off) = door_level(c, t, who, spots)?;
        match level {
            Level::Off | Level::Read => return Err(off),
            Level::Ask if allowed.as_ref() != Some(&p.looks()) => {
                if !asked(c, t, &p, gone)? {
                    return Err("The person said no to this change. Nothing was changed. Ask them what they want instead".into());
                }
                allowed = Some(p.looks());
                // It may have taken a while, so it is worked out again before anything happens.
                continue;
            }
            _ => {}
        }
        if gone() {
            return Err("Stopped. Nothing was changed".into());
        }
        let texts = p.ops.iter().filter_map(|o| if let Op::Text { id, .. } = o { Some(*id) } else { None }).collect();
        let rows = rows(c.door, texts)?;
        let (who, says, ops) = (c.who.clone(), p.says.clone(), p.ops.clone());
        let undo = undo_of(&p.ops);
        let far = c.door.app(|s, _| s.is_client())?;
        if far {
            client::fits(&undo)?;
        }
        let done = c.door.app(move |s, tx| {
            // Somebody may have changed their mind since the line above.
            let level = s.may(&who, t.id, &p.spots);
            if level < Level::Ask {
                return None;
            }
            client::begin(s, &p.ops);
            if super::ops::apply(s, &p.ops, rows, true, tx).is_err() {
                return None;
            }
            let place = s.place_words(&p.spots);
            let id = super::log(s, Entry { who: who.clone(), act: t.id, words: p.did.clone(), place, no: None, read: Vec::new(), undo: Some(undo) });
            super::tell(s, &who, &p.did, id, tx);
            Some(id)
        })?;
        if let Some(line) = done {
            return Ok(if far { says + &client::arrived(c.door, &ops, line)? } else { says });
        }
        std::thread::sleep(Duration::from_millis(20 * (turn + 1)));
    }
    Err("The notes are changing too quickly to do this now. Nothing was changed. Try again in a moment".into())
}

/// A change that a plugin makes on a canvas. It goes the way of every other: all of it or nothing, kept in the list on
/// the page Agents, and undone from there. What it may do is looked at in the moment it happens.
pub fn on_canvas(door: &Door, id: &str, act: &'static str, quiet: bool, plan: impl Fn(&mut App) -> Result<(spaces::Id, String, Vec<Op>), String> + Send + 'static) -> Result<(), String> {
    by_plugin(door, id, act, quiet, |s, id, space| if s.plug_canvases(id, space) < Level::Change { Err("That canvas can only be looked at.") } else { Ok(()) }, plan)
}

/// The same for the people of a space.
pub fn on_people(door: &Door, id: &str, act: &'static str, quiet: bool, plan: impl Fn(&mut App) -> Result<(spaces::Id, String, Vec<Op>), String> + Send + 'static) -> Result<(), String> {
    by_plugin(door, id, act, quiet, |s, id, space| if s.plug_people(id, space) < Level::Change { Err("The people there can only be looked at.") } else { Ok(()) }, plan)
}

fn by_plugin(door: &Door, id: &str, act: &'static str, quiet: bool, may: fn(&App, &str, spaces::Id) -> Result<(), &'static str>, plan: impl Fn(&mut App) -> Result<(spaces::Id, String, Vec<Op>), String> + Send + 'static) -> Result<(), String> {
    let id = id.to_owned();
    door.app(move |s, tx| {
        let (space, did, ops) = plan(s)?;
        may(s, &id, space)?;
        if ops.is_empty() { return Ok(()) }
        let undo = undo_of(&ops);
        if super::ops::apply(s, &ops, HashMap::new(), true, tx).is_err() { return Err("That is changing too quickly. Nothing was changed.".to_owned()) }
        // What somebody does in an app of ours isn't what a program did.
        if crate::plug::app_of(&id).is_some() { return Ok(()) }
        let place = s.place_words(&[(space, None)]);
        let who = crate::plug::who(&id);
        let mine = if let [Op::Things { canvas, was, now }] = &ops[..] { Some((*canvas, was, now)) } else { None };
        // A hundred cards moved by hand are one line in the list and not a hundred.
        if let (true, Some((canvas, was, now)), Some((line, w, c, at, was0, now0))) = (quiet, mine, s.plugs.line.take())
            && w == who && c == canvas && when::now() - at < 600
            && s.agents.did.first().is_some_and(|d| d.id == line && d.back == super::Back::Can)
            && let Some((was, now)) = super::ops::together((was0, now0), (was, now))
        {
            let mut ids: Vec<u64> = was.iter().chain(&now).map(|t| t.id).collect();
            ids.sort_unstable();
            ids.dedup();
            let name = s.apps.canvas.all.iter().find(|c| c.id == canvas).map_or("", |c| &c.name);
            let words = if ids.len() == 1 { format!("Changed a thing on {name}") } else { format!("Changed {} things on {name}", ids.len()) };
            let undo = undo_of(&[Op::Things { canvas, was: was.clone(), now: now.clone() }]);
            let d = &mut s.agents.did[0];
            (d.at, d.words) = (when::now(), words);
            let d = super::Did { undo: Some(undo), ..d.clone() };
            s.saver.write(crate::store::Write::Did(Box::new(d)));
            s.plugs.line = Some((line, who, canvas, at, was, now));
            return Ok(());
        }
        let line = super::log(s, Entry { who: who.clone(), act, words: did.clone(), place, no: None, read: Vec::new(), undo: Some(undo) });
        s.plugs.line = mine.map(|(canvas, was, now)| (line, who.clone(), canvas, when::now(), was.clone(), now.clone()));
        // What somebody just did by hand needs no word about it.
        if !quiet { super::tell(s, &who, &did, line, tx) }
        Ok(())
    })?
}

/// What it may do in all of these places, and what to say when that is not enough.
fn door_level(c: &Call, t: &'static Tool, who: String, spots: Vec<Place>) -> Yes<(Level, No)> {
    c.app(move |s, _, _| {
        let level = s.may(&who, t.id, &spots);
        let name = s.agents.name(&who).to_owned();
        let place = spots.iter().find(|p| s.level(&who, p.0, p.1) < Level::Ask).map(|p| s.place_words(&[*p])).unwrap_or_default();
        let theirs = spots.iter().any(|p| !s.may_add(p.0, p.1));
        let why = if s.is_client() {
            let ended = spots.iter().any(|p| p.0.and_then(|x| s.me()?.space(x as i64)).is_some_and(|x| !x.open));
            if ended { "Sandstone Plus has ended for that space" } else { "The person chooses that in Sandstone, under Agents" }
        } else if theirs { "It belongs to somebody who lets this person only read it" } else { "The person can change that in Sandstone, under Agents" };
        Ok((level, No { says: format!("You can read {place}, and change nothing there. {why}"), off: Some(format!("Not allowed. {name} can only read {place}")) }))
    })
}

/// Shows the change to somebody, and waits for a yes or a no.
fn asked(c: &Call, t: &'static Tool, p: &Plan, gone: &dyn Fn() -> bool) -> Yes<bool> {
    if c.door.app(|s, _| s.is_client())? {
        return Ok(client::asked(c.door, t.id, p, WAITS, gone)?);
    }
    let (tell, answer) = channel();
    let (id, who, p) = (new_id(), c.who.clone(), p.clone());
    c.door.app(move |s, tx| {
        let place = s.place_words(&p.spots);
        super::ask(s, super::new_ask(id, &who, t, &p, place, To::Here(tell)), tx);
    })?;
    let since = Instant::now();
    loop {
        match answer.recv_timeout(Duration::from_millis(120)) {
            Ok(yes) => return Ok(yes),
            Err(RecvTimeoutError::Disconnected) => return Err(super::CLOSING.into()),
            Err(RecvTimeoutError::Timeout) => {
                let late = since.elapsed() > WAITS;
                if late || gone() {
                    c.door.app(move |s, tx| super::withdraw(s, id, tx))?;
                    return Err(if late { "The person hasn't answered. Nothing was changed. Try again when they are back" } else { "Stopped. Nothing was changed" }.into());
                }
            }
        }
    }
}

// Finding what an agent means.

fn hidden(s: &App, who: &str, space: spaces::Id, folder: Option<u64>) -> bool {
    s.level(who, space, folder) == Level::Off
}

fn unseen(s: &App, who: &str, h: &Head) -> bool {
    s.note_level(who, h) == Level::Off
}

fn stamp(t: i64, offset: i64) -> String {
    let t = t + offset;
    format!("{} {}", day_words(t.div_euclid(86400)), when::clock((t.rem_euclid(86400) / 60) as u16))
}

fn day_words(d: i64) -> String {
    let (y, m, day) = when::date(d);
    format!("{y:04}-{m:02}-{day:02}")
}

fn date_words(d: Date) -> String {
    d.minute.map_or(day_words(d.day), |m| format!("{} {}", day_words(d.day), when::clock(m)))
}

/// Its end and how it comes back, after a date in a line.
fn more_words(s: &App, h: &Head, by: &str) -> String {
    let end = crate::event::next(s, h).and_then(|d| h.times.end(d)).map(|e| format!(" to {}", date_words(e)));
    let every = h.times.every_words(when::today(s.offset)).map(|e| format!("{by}{}", crate::times::small(&e)));
    end.into_iter().chain(every).collect()
}

/// What an agent says about the end and the repeating of an event, put on what it is.
fn read_times(a: &Args, d: Date, was: &Times, today: i64) -> Yes<Times> {
    let mut t = was.clone();
    for (key, how) in TIMES {
        let value = match a.0.get(key) {
            Some(Value::Array(_)) => a.list(key).join(", "),
            _ => match a.str(key) { Some(v) => v.trim().to_owned(), None => continue },
        };
        if value.is_empty() {
            match key { "ends" => t.long = 0, "repeats" => (t.every, t.until, t.skip) = (None, None, Vec::new()), "until" => t.until = None, "except" => t.skip.clear(), _ => t.remind = crate::times::Remind::Usual }
        } else if !t.read_line(key, &value, d, today) {
            return Err(format!("{key} can't be {value}. {how}").into());
        }
    }
    if t.every.is_none() && (t.until.is_some() || !t.skip.is_empty()) { return Err("It doesn't repeat, so `until` and `except` say nothing".into()) }
    Ok(t)
}

/// What can be said about them, and how.
const TIMES: [(&str, &str); 5] = [("ends", "Write 14:30, 90 minutes or 2027-01-03, after the start"), ("repeats", "Write every day, every monday, every 2 weeks, every month or every year"), ("until", "Write a day, such as 2027-06-30"), ("except", "Write days, such as 2027-01-14"), ("reminder", "Write 10 minutes, 1 day or none")];

fn set_dates(s: &mut App, who: &str, a: &Args) -> Yes<Plan> {
    if a.str("date").is_some_and(|d| d.trim().is_empty()) || !TIMES.iter().any(|t| a.0.get(t.0).is_some()) { return set_values(s, who, a, "calendar") }
    let ids = find_notes(s, who, a)?;
    let today = when::today(s.offset);
    let date = a.str("date").map(|d| read_date(d, today)).transpose()?.flatten();
    let mut new: HashMap<u64, (Date, Times)> = HashMap::new();
    for id in &ids {
        let Some(h) = s.note(*id) else { continue };
        let Some(d) = date.or(h.date) else { return Err(format!("{} has no date yet. Give a `date` too", title(h)).into()) };
        let by = h.date.map_or(0, |was| d.day - was.day);
        let mut t = read_times(a, d, &if by == 0 { h.times.clone() } else { h.times.moved(by as i32, d.day) }, today)?;
        // The first is on a day that fits.
        let day = t.every.and_then(|e| Some(i64::from(e.first(i32::try_from(d.day).ok()?)))).unwrap_or(d.day);
        t.skip.sort_unstable();
        new.insert(*id, (Date { day, ..d }, t));
    }
    let all = heads(s, &ids, |h, f| if let Some((d, t)) = new.get(&h.id) { (f.date, f.times) = (Some(*d), t.clone()) });
    if all.is_empty() { return Err(nothing("They are like that already")) }
    let n = called(s, &all.iter().map(|x| x.0).collect::<Vec<_>>(), "note");
    let says = |d: Date, t: &Times| { let w = t.words(d, today); t.every_words(today).map_or(w.clone(), |e| format!("{w}, {}", crate::times::small(&e))) };
    let end = new.get(&all[0].0).map(|(d, t)| says(*d, t)).unwrap_or_default();
    let say = (format!("set when {n} is"), format!("Set {n} to {end}"));
    Ok(of_heads(s, all, Vec::new(), say, move |h| Line::Row(title(h).to_owned(), new.get(&h.id).map(|(d, t)| says(*d, t)).unwrap_or_default())))
}

fn read_date(s: &str, today: i64) -> Yes<Option<Date>> {
    let s = s.trim().replace('T', " ");
    if s.is_empty() {
        return Ok(None);
    }
    if let Some(day) = when::read_day(&s, today) {
        return Ok(Some(Date { day, minute: None }));
    }
    let both = s.rsplit_once(' ').and_then(|(d, t)| Some(Date { day: when::read_day(d, today)?, minute: Some(when::read_time(t.get(..5).filter(|_| t.len() == 8).unwrap_or(t))?) }));
    both.map(Some).ok_or_else(|| format!("{s} isn't a date. Write it as 2026-12-30 or 2026-12-30 14:00").into())
}

/// The note somebody means by its id, its link or its title.
fn find_note(s: &App, who: &str, said: &str) -> Yes<u64> {
    let said = said.trim();
    let id = links::note(said).or_else(|| u64::from_str_radix(said, 16).ok());
    if let Some(h) = id.and_then(|id| s.note(id)).filter(|h| h.trashed.is_none()) {
        if !unseen(s, who, h) {
            return Ok(h.id);
        }
        let place = s.place_words(&[(h.space, h.folder)]);
        return Err(No { says: format!("There is no note {said}"), off: Some(format!("Not allowed. {place} is off for {}", s.agents.name(who))) });
    }
    let low = said.to_lowercase();
    let mut all = s.notes.iter().filter(|h| h.trashed.is_none() && !unseen(s, who, h) && title(h).to_lowercase() == low);
    match (all.next(), all.next()) {
        (Some(h), None) => Ok(h.id),
        (Some(a), Some(b)) => Err(format!("Several notes are called {said}: {:x}, {:x}. Use an id", a.id, b.id).into()),
        _ => Err(format!("There is no note {said}").into()),
    }
}

fn find_notes(s: &App, who: &str, a: &Args) -> Yes<Vec<u64>> {
    let said = a.list("notes");
    if said.is_empty() {
        return Err("notes is empty".into());
    }
    if said.len() > MOST {
        return Err(format!("At most {MOST} notes at a time").into());
    }
    let mut seen = HashSet::new();
    let all: Yes<Vec<u64>> = said.iter().map(|n| find_note(s, who, n)).collect();
    Ok(all?.into_iter().filter(|n| seen.insert(*n)).collect())
}

/// A place by its name, its path or its id. `whole` also takes the name of a space, for all of it.
#[derive(Clone, Copy, PartialEq)]
enum Where {
    Space(spaces::Id),
    At(Place),
}

fn place_path(s: &App, (space, folder): Place) -> String {
    let path = folder.map(|f| s.path(f).iter().map(|f| s.folder_name(Some(*f)).to_owned()).collect::<Vec<_>>().join(" / ")).unwrap_or_else(|| "Inbox".into());
    if s.spaces.is_empty() { path } else { format!("{} / {path}", s.space_name(space)) }
}

fn canvas_path(s: &App, c: &canvas::Canvas) -> String {
    if c.folder.is_none() { s.space_name(c.space).to_owned() } else { place_path(s, (c.space, c.folder)) }
}

/// The same with only the folders around it that somebody may know of.
fn seen_path(s: &App, who: &str, (space, folder): Place) -> String {
    let Some(f) = folder else { return place_path(s, (space, folder)) };
    let path = s.path(f).iter().filter(|x| !hidden(s, who, space, Some(**x))).map(|x| s.folder_name(Some(*x)).to_owned()).collect::<Vec<_>>().join(" / ");
    if s.spaces.is_empty() { path } else { format!("{} / {path}", s.space_name(space)) }
}

fn find_place(s: &App, who: &str, said: &str, whole: bool) -> Yes<Where> {
    let flat = |x: &str| x.split('/').map(|p| p.trim().to_lowercase()).filter(|p| !p.is_empty()).collect::<Vec<_>>().join("/");
    let want = flat(said);
    if let Some(f) = u64::from_str_radix(said.trim(), 16).ok().and_then(|id| s.folder(id)) {
        if !hidden(s, who, f.space, Some(f.id)) {
            return Ok(Where::At((f.space, Some(f.id))));
        }
        return Err(off_place(s, who, said, (f.space, Some(f.id))));
    }
    let all: Vec<Place> = s.all_spaces().flat_map(|x| std::iter::once((x, None)).chain(s.folders.iter().filter(move |f| s.around(f.space) == x).map(move |f| (f.space, Some(f.id))))).collect();
    let paths: Vec<(Place, String)> = all.into_iter().map(|p| {
        let path = p.1.map(|f| s.path(f).iter().map(|f| s.folder_name(Some(*f)).to_owned()).collect::<Vec<_>>().join("/")).unwrap_or_else(|| "Inbox".into());
        (p, format!("{}/{path}", s.space_name(p.0)))
    }).collect();
    let seen = |p: &Place| !hidden(s, who, p.0, p.1);
    let space = s.all_spaces().find(|x| flat(s.space_name(*x)) == want);
    let tails: [&dyn Fn(&str) -> bool; 3] = [&|p| flat(p) == want, &|p| flat(p.split_once('/').map_or(p, |x| x.1)) == want, &|p| flat(p.rsplit('/').next().unwrap_or(p)) == want];
    for (i, fits) in tails.iter().enumerate() {
        let hit: Vec<&Place> = paths.iter().filter(|(p, path)| seen(p) && fits(path)).map(|x| &x.0).collect();
        match hit[..] {
            [one] => return Ok(Where::At(*one)),
            // An Inbox without a space is that of Personal.
            [first, ..] if want == "inbox" => return Ok(Where::At(*first)),
            [_, _, ..] => {
                let names = hit.iter().map(|p| seen_path(s, who, **p)).collect::<Vec<_>>().join(", ");
                return Err(format!("There are several folders called {said}: {names}. Write the whole path").into());
            }
            _ if i == 0 && space.is_some() => {
                let x = space.expect("there is one");
                return if whole { Ok(Where::Space(x)) } else if seen(&(x, None)) { Ok(Where::At((x, None))) } else { Err(off_place(s, who, said, (x, None))) };
            }
            _ => {}
        }
    }
    match paths.iter().find(|(p, path)| !seen(p) && tails.iter().any(|f| f(path))) {
        Some((p, _)) => Err(off_place(s, who, said, *p)),
        None => Err(format!("There is no folder {said}. folders_list has those you can see").into()),
    }
}

fn off_place(s: &App, who: &str, said: &str, p: Place) -> No {
    No { says: format!("There is no folder {said}. folders_list has those you can see"), off: Some(format!("Not allowed. {} is off for {}", s.place_words(&[p]), s.agents.name(who))) }
}

fn find_folder(s: &App, who: &str, said: &str) -> Yes<u64> {
    match find_place(s, who, said, false)? {
        Where::At((_, Some(f))) => Ok(f),
        _ => Err(format!("{said} is an Inbox, which has no board. Give a folder").into()),
    }
}

/// Whether a note is in it and may be seen.
fn within(s: &App, who: &str, h: &Head, at: Option<(Where, &HashSet<u64>)>) -> bool {
    h.trashed.is_none() && !unseen(s, who, h) && match at {
        None => true,
        Some((Where::Space(x), _)) => h.space == x,
        Some((Where::At((x, None)), _)) => h.space == x && h.folder.is_none(),
        Some((Where::At((_, Some(_))), all)) => h.folder.is_some_and(|f| all.contains(&f)),
    }
}

/// Templates are nobody's work, unless an agent asks for the folder they are in.
fn aside(s: &App, folder: Option<&str>) -> crate::templates::Aside {
    if folder.is_some() { crate::templates::Aside::default() } else { s.left_out(None) }
}

/// Every note in the folder an agent named, or everywhere it can see.
fn notes_in<'a>(s: &'a App, who: &str, folder: Option<&str>) -> Yes<Vec<&'a Head>> {
    let at = folder.map(|f| find_place(s, who, f, true)).transpose()?;
    let all = match at { Some(Where::At((_, Some(f)))) => s.inside(f), _ => HashSet::new() };
    Ok(s.notes.iter().filter(|h| within(s, who, h, at.map(|a| (a, &all)))).collect())
}

fn find_canvas(s: &App, who: &str, said: &str) -> Yes<Option<canvas::Canvas>> {
    let seen = |c: &&canvas::Canvas| !hidden(s, who, c.space, c.folder);
    let low = said.trim().to_lowercase();
    let id = u64::from_str_radix(said.trim(), 16).ok();
    let all: Vec<&canvas::Canvas> = s.apps.canvas.all.iter().filter(|c| Some(c.id) == id || c.name.to_lowercase() == low).collect();
    match all.iter().copied().filter(seen).collect::<Vec<_>>()[..] {
        [c] => Ok(Some(c.clone())),
        [a, b, ..] => Err(format!("Several canvases are called {said}: {:x}, {:x}. Use an id", a.id, b.id).into()),
        [] => match all.first() {
            Some(c) => Err(No { says: format!("There is no canvas {said}"), off: Some(format!("Not allowed. {} is off for {}", s.space_name(c.space), s.agents.name(who))) }),
            None => Ok(None),
        },
    }
}

fn one_line(s: &App, h: &Head) -> String {
    let mut out = format!("{} [{:x}] in {}", title(h), h.id, place_path(s, (h.space, h.folder)));
    if let Some(d) = crate::event::next(s, h) { let _ = write!(out, ", date {}{}", date_words(d), more_words(s, h, ", ")); }
    if let Some(c) = s.column(h) { let _ = write!(out, ", {}", c.name); }
    for t in &h.tags { let _ = write!(out, " #{t}"); }
    if !crate::given::on(s, h).is_empty() { let _ = write!(out, ", for {}", names(s, h)); }
    let _ = write!(out, ", edited {}", stamp(h.edited, s.offset));
    out
}

fn some(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {one}s") }
}

/// The start of it, and where to go on.
fn cut(text: &str, from: usize) -> String {
    let all = text.chars().count();
    let part: String = text.chars().skip(from).take(LONG).collect();
    let end = from + part.chars().count();
    if end < all { format!("{part}\n\n[{} more letters. Read it again with from {end}]", all - end) } else { part }
}

// Reading.

fn read(c: &Call, t: &'static Tool) -> Yes<String> {
    let r = match t.id {
        "notes_search" => search(c)?,
        "notes_read" => read_notes(c)?,
        "notes_versions" => versions(c)?,
        "dashboards_guide" => Read { says: crate::dash::gallery::GUIDE.into(), words: "Read how dashboards are written".into(), place: String::new(), notes: Vec::new() },
        "folders_list" => c.app(|s, who, _| Ok(Read { says: folders(s, who), words: "Looked at the folders".into(), place: String::new(), notes: Vec::new() }))?,
        "projects_read" => projects::read(c)?,
        "templates_list" => c.app(|s, who, _| projects::list(s, who))?,
        "kanban_read" => c.app(|s, who, a| board(s, who, a))?,
        "calendar_read" => c.app(|s, who, a| dates(s, who, a))?,
        "calendar_free" => c.app(|s, who, a| free(s, who, a))?,
        "tasks_read" => tasks(c)?,
        "table_read" => c.app(|s, who, a| table(s, who, a))?,
        "people_read" => everybody(c)?,
        "canvas_read" => drawing(c)?,
        _ => return Err("There is no such action".into()),
    };
    let e = Entry { who: c.who.clone(), act: t.id, words: r.words, place: r.place, no: None, read: r.notes, undo: None };
    c.door.app(move |s, _| super::log(s, e))?;
    Ok(r.says)
}

fn search(c: &Call) -> Yes<Read> {
    let words = c.args.str("words").unwrap_or_default().trim().to_owned();
    let found: Option<HashMap<u64, (usize, String)>> = if words.is_empty() { None } else {
        let w = words.clone();
        c.app(|s, _, _| { s.save_now(); s.saver.index(); Ok(()) })?;
        let hits = c.door.hand.with(move |db| {
            while db.index()? {}
            db.search(&w, 5000, &crate::private::Shown::all())
        })?.0;
        Some(hits.into_iter().enumerate().map(|(i, h)| (h.id, (i, h.line))).collect())
    };
    c.app(move |s, who, a| {
        let most = a.number("most").unwrap_or(30).clamp(1, 200) as usize;
        let tag = a.str("tag").map(tags::name);
        let mut all = notes_in(s, who, a.str("folder"))?;
        all.retain(|h| tag.as_ref().is_none_or(|t| h.tags.contains(t)) && found.as_ref().is_none_or(|f| f.contains_key(&h.id)));
        if let Some(f) = &found { all.sort_by_key(|h| f[&h.id].0) }
        let mut says = match all.len() { 0 => "Nothing found.".to_owned(), n if n > most => format!("{n} notes, the first {most}:"), n => format!("{}:", some(n, "note")) };
        for h in all.iter().take(most) {
            let _ = write!(says, "\n- {}", one_line(s, h));
            let line = found.as_ref().map_or(h.preview.as_str(), |f| f[&h.id].1.as_str());
            if !line.is_empty() { let _ = write!(says, "\n  {}", line.chars().take(200).collect::<String>()); }
        }
        let place = a.str("folder").unwrap_or_default().to_owned();
        let said = if words.is_empty() { "Looked through the notes".into() } else { format!("Searched for \u{201c}{}\u{201d}", words.chars().take(60).collect::<String>()) };
        Ok(Read { says, words: said, place, notes: Vec::new() })
    })
}

fn read_notes(c: &Call) -> Yes<Read> {
    let ids = c.app(find_notes_too)?;
    if ids.len() > 40 {
        return Err("At most 40 notes at a time".into());
    }
    let from = c.args.number("from").unwrap_or(0).max(0) as usize;
    let mut says = String::new();
    let mut place = String::new();
    let mut name1 = String::new();
    for (i, id) in ids.iter().enumerate() {
        let (h, blocks) = c.note(*id)?;
        let text = write::out(&blocks, c.app(|s, _, _| Ok(s.wall()))?);
        let one = c.app(move |s, _, _| Ok((about(s, &h), place_path(s, (h.space, h.folder)), title(&h).to_owned())))?;
        if i > 0 { says.push_str("\n\n---\n\n") }
        if i == 0 { (place, name1) = (one.1, one.2) } else if place != one.1 { place = "several places".into() }
        let room = if ids.len() == 1 { cut(&text, from) } else { cut(&text, 0) };
        let _ = write!(says, "{}\n\n{room}", one.0);
        if says.len() > LONG * 2 {
            let left = ids.len() - i - 1;
            if left > 0 { let _ = write!(says, "\n\n[{} left out, this answer is long enough]", some(left, "note")); }
            break;
        }
    }
    let words = if ids.len() == 1 { format!("Read {name1}") } else { format!("Read {} notes", ids.len()) };
    Ok(Read { says, words, place, notes: ids })
}

fn find_notes_too(s: &mut App, who: &str, a: &Args) -> Yes<Vec<u64>> {
    find_notes(s, who, a)
}

/// Those a note is for. The person who asks through an agent is said with their name too.
fn names(s: &App, h: &Head) -> String {
    crate::given::on(s, h).into_iter().map(|p| full(s, p)).collect::<Vec<_>>().join(", ")
}

fn full(s: &App, p: i64) -> String {
    s.me().filter(|m| m.id == p).map_or_else(|| s.called(p), |m| m.name.clone())
}

/// The lines over a note's words.
fn about(s: &App, h: &Head) -> String {
    let mut out = format!("title: {}\nid: {:x}\nfolder: {}\nlink: {}", title(h), h.id, place_path(s, (h.space, h.folder)), links::address(h.id));
    if !h.tags.is_empty() { let _ = write!(out, "\ntags: {}", h.tags.iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(" ")); }
    if let Some(d) = h.date {
        let _ = write!(out, "\ndate: {}\n{}", date_words(d), h.times.lines(d));
        out.truncate(out.trim_end().len());
        if let Some(next) = crate::event::next(s, h).filter(|n| *n != d) { let _ = write!(out, "\nnext: {}", date_words(next)); }
    }
    if let Some(c) = s.column(h) { let _ = write!(out, "\ncolumn: {}", c.name); }
    if !crate::given::on(s, h).is_empty() { let _ = write!(out, "\npeople: {}", names(s, h)); }
    if h.pinned { out.push_str("\npinned: yes") }
    let _ = write!(out, "\ncreated: {}\nedited: {}", stamp(h.created, s.offset), stamp(h.edited, s.offset));
    out
}

fn versions(c: &Call) -> Yes<Read> {
    let (id, name, place, now) = c.app(|s, who, a| {
        let id = find_note(s, who, a.str("note").unwrap_or_default())?;
        s.save_now();
        let h = s.note(id).ok_or("That note is gone")?;
        Ok((id, title(h).to_owned(), place_path(s, (h.space, h.folder)), s.wall()))
    })?;
    let offset = now.offset;
    let says = match c.args.number("at") {
        Some(at) => write::out(&c.door.hand.with(move |db| db.version(id, at)).map_err(|_| "There is no version from then. Leave `at` out for the list")?, now),
        None => {
            let all = c.door.hand.with(move |db| db.versions(id))?;
            if all.is_empty() { "It has no older versions yet.".into() } else {
                all.iter().rev().map(|t| format!("- {} (at {t})", stamp(*t, offset))).collect::<Vec<_>>().join("\n")
            }
        }
    };
    Ok(Read { says: cut(&says, 0), words: format!("Looked at older versions of {name}"), place, notes: Vec::new() })
}

fn folders(s: &App, who: &str) -> String {
    let mut out = String::new();
    let mut count: HashMap<Place, usize> = HashMap::new();
    for h in s.notes.iter().filter(|h| h.trashed.is_none()) {
        *count.entry((h.space, h.folder)).or_default() += 1;
    }
    for space in s.all_spaces() {
        let top = s.level(who, space, None);
        let tree: Vec<(u64, usize)> = s.tree_in(space, true).into_iter().filter(|(f, _)| !hidden(s, who, s.kept_in(Some(*f), space), Some(*f))).collect();
        if top == Level::Off && tree.is_empty() { continue }
        if !out.is_empty() { out.push('\n') }
        let _ = writeln!(out, "{}{}", s.space_name(space), if top == Level::Off { String::new() } else { format!(" ({})", top.tells()) });
        if top != Level::Off { let _ = writeln!(out, "- Inbox, {}", some(count.get(&(space, None)).copied().unwrap_or(0), "note")); }
        for (f, depth) in tree {
            let own = s.kept_in(Some(f), space);
            let l = s.level(who, own, Some(f));
            let n = some(count.get(&(own, Some(f))).copied().unwrap_or(0), "note");
            let _ = writeln!(out, "{}- {} [{f:x}], {n}{}", "  ".repeat(depth), s.folder_name(Some(f)), if l == top { String::new() } else { format!(" ({})", l.tells()) });
        }
    }
    out.trim_end().to_owned()
}

fn board(s: &App, who: &str, a: &Args) -> Yes<Read> {
    let f = find_folder(s, who, a.str("folder").unwrap_or_default())?;
    let b = kanban::board(s, Some(f));
    let mut says = format!("The board of {}", s.folder_name(Some(f)));
    for l in &b.lanes {
        let cards: Vec<&&Head> = l.cards.iter().filter(|h| !unseen(s, who, h)).collect();
        let _ = write!(says, "\n\n{} ({})", l.column.name, cards.len());
        for h in cards.iter().take(200) {
            let _ = write!(says, "\n- {} [{:x}]", title(h), h.id);
            if h.folder != Some(f) { let _ = write!(says, " in {}", s.folder_name(h.folder)); }
            if let Some(d) = crate::event::next(s, h) { let _ = write!(says, ", {}", date_words(d)); }
        }
        if cards.len() > 200 { let _ = write!(says, "\n- and {} more", cards.len() - 200); }
    }
    let place = place_path(s, (s.folder(f).and_then(|x| x.space), Some(f)));
    Ok(Read { says: cut(&says, 0), words: format!("Looked at the board of {}", s.folder_name(Some(f))), place, notes: Vec::new() })
}

fn span(s: &App, a: &Args, days: i64) -> Yes<(i64, i64)> {
    let today = when::today(s.offset);
    let day = |k: &str| a.str(k).filter(|x| !x.trim().is_empty()).map(|x| when::read_day(x, today).ok_or_else(|| No::from(format!("{x} isn't a day. Write it as 2026-12-30")))).transpose();
    let from = day("from")?.unwrap_or(today);
    let to = day("to")?.unwrap_or(from + days - 1);
    if to < from { return Err("`to` is before `from`".into()) }
    if to - from > 3700 { return Err("That is more than ten years".into()) }
    Ok((from, to))
}

fn dates(s: &App, who: &str, a: &Args) -> Yes<Read> {
    let aside = aside(s, a.str("folder"));
    let (from, to) = span(s, a, 30)?;
    let mut all: Vec<(&Head, Date)> = notes_in(s, who, a.str("folder"))?.into_iter().filter(|h| !aside.has(h)).flat_map(|h| {
        let starts = h.date.map(|d| (d, h.times.starts(d, from, to)));
        starts.into_iter().flat_map(move |(d, all)| all.into_iter().map(move |day| (h, Date { day, ..d })))
    }).collect();
    all.sort_by_key(|x| (x.1.day, x.1.minute));
    let mut says = format!("{} from {} to {}", some(all.len(), "note"), day_words(from), day_words(to));
    let mut last = None;
    for (h, d) in all {
        if last != Some(d.day) { let _ = write!(says, "\n\n{} {}", crate::when::day_words(d.day, d.day).split(' ').next().unwrap_or_default(), day_words(d.day)); }
        last = Some(d.day);
        let _ = write!(says, "\n- {}{} [{:x}] in {}", h.times.hours(d).map(|x| x + " ").unwrap_or_default(), title(h), h.id, place_path(s, (h.space, h.folder)));
        if h.times.over(d) > 0 && let Some(e) = h.times.end(d) { let _ = write!(says, ", until {}", date_words(e)); }
        if let Some(e) = h.times.every_words(when::today(s.offset)) { let _ = write!(says, ", {}", crate::times::small(&e)); }
    }
    Ok(Read { says: cut(&says, 0), words: "Looked at the calendar".into(), place: a.str("folder").unwrap_or_default().into(), notes: Vec::new() })
}

fn free(s: &App, who: &str, a: &Args) -> Yes<Read> {
    let (from, to) = span(s, a, 7)?;
    if to - from > 92 { return Err("At most three months at a time".into()) }
    let aside = aside(s, None);
    let mut says = String::from("From 9:00 to 18:00, with an hour for each note that has a time and no end.");
    for day in from..=to {
        let here: Vec<(&Head, i64)> = s.notes.iter().filter(|h| !aside.has(h) && within(s, who, h, None)).flat_map(|h| crate::times::days(h, day, day).into_iter().map(move |x| (h, x.1))).collect();
        // From when to when, on this day.
        let mut taken: Vec<(u16, u16)> = here.iter().filter_map(|(h, start)| {
            let m = i64::from(h.date?.minute?) + (start - day) * 1440;
            let to = m + if h.times.long > 0 { i64::from(h.times.long) } else { 60 };
            Some((m.clamp(0, 1440) as u16, to.clamp(0, 1440) as u16))
        }).collect();
        taken.sort_unstable();
        let (mut at, mut gaps) = (9 * 60, Vec::new());
        for (m, to) in taken {
            if m > at && at < 18 * 60 { gaps.push((at, m.min(18 * 60))) }
            at = at.max(to);
        }
        if at < 18 * 60 { gaps.push((at, 18 * 60)) }
        let gaps = gaps.iter().map(|(a, b)| format!("{} to {}", when::clock(*a), when::clock(*b))).collect::<Vec<_>>().join(", ");
        let _ = write!(says, "\n- {} {}: {}", when::day_words(day, day).split(' ').next().unwrap_or_default(), day_words(day), if gaps.is_empty() { "nothing free".into() } else { gaps });
        let whole: Vec<&str> = here.iter().filter(|h| h.0.date.is_some_and(|d| d.minute.is_none())).map(|h| title(h.0)).collect();
        if !whole.is_empty() { let _ = write!(says, ". Without a time: {}", whole.join(", ")); }
    }
    Ok(Read { says, words: "Looked for free time".into(), place: String::new(), notes: Vec::new() })
}

fn tasks(c: &Call) -> Yes<Read> {
    c.app(|s, _, _| { s.save_now(); Ok(()) })?;
    let ticks = c.door.hand.with(|db| db.ticks())?;
    c.app(move |s, who, a| {
        let aside = aside(s, a.str("folder"));
        let here: HashMap<u64, &Head> = notes_in(s, who, a.str("folder"))?.into_iter().filter(|h| !aside.has(h)).map(|h| (h.id, h)).collect();
        let all = a.flag("done", false);
        let (mut says, mut last, mut n) = (String::new(), None, 0);
        let now = s.wall();
        for (t, done) in ticks.iter().zip(page::done(&ticks, now)) {
            let Some(h) = here.get(&t.note).filter(|_| all || !done) else { continue };
            if last != Some(t.note) { let _ = write!(says, "\n\n{} [{:x}] in {}", title(h), h.id, place_path(s, (h.space, h.folder))); }
            (last, n) = (Some(t.note), n + 1);
            let p = page::plan_in(t.data.kind);
            let mut when = planned::words(s, &p);
            if done { if let Some((at, by)) = p.done { when = format!("done {}{}", stamp(at, s.offset), if by == 0 { String::new() } else { format!(" by {}", s.called(by)) }) } }
            if !when.is_empty() { when.insert_str(0, " \u{b7} ") }
            let _ = write!(says, "\n- [{}] {}{when} (task {:x})", if done { "x" } else { " " }, t.data.text.replace('\n', " "), t.data.id);
        }
        Ok(Read { says: cut(&format!("{}{says}", some(n, if all { "task" } else { "open task" })), 0), words: "Looked at the tasks".into(), place: a.str("folder").unwrap_or_default().into(), notes: Vec::new() })
    })
}

fn table(s: &App, who: &str, a: &Args) -> Yes<Read> {
    let folder = a.str("folder").unwrap_or_default();
    let mut all = notes_in(s, who, Some(folder))?;
    let tag = a.str("tag").map(tags::name);
    let status = a.str("status").map(str::to_lowercase);
    all.retain(|h| tag.as_ref().is_none_or(|t| h.tags.contains(t)) && status.as_ref().is_none_or(|x| s.column(h).is_some_and(|c| c.name.to_lowercase() == *x)));
    match a.str("sort").unwrap_or("edited") {
        "title" => all.sort_by_key(|h| title(h).to_lowercase()),
        "date" => all.sort_by_key(|h| h.date.map_or((i64::MAX, None), |d| (d.day, d.minute))),
        "status" => all.sort_by_key(|h| s.column(h).map_or((9, String::new()), |c| (c.stage as u8, c.name.clone()))),
        "created" => all.sort_by_key(|h| std::cmp::Reverse(h.created)),
        "edited" => all.sort_by_key(|h| std::cmp::Reverse(h.edited)),
        x => return Err(format!("It can't be sorted by {x}. Use title, status, date, edited or created").into()),
    }
    let mut says = format!("{}\n\n| Title | Status | Date | Tags | Folder | Edited | Id |\n| --- | --- | --- | --- | --- | --- | --- |", some(all.len(), "note"));
    for h in all.iter().take(500) {
        let _ = write!(says, "\n| {} | {} | {} | {} | {} | {} | {:x} |", title(h).replace('|', "\\|"), s.column(h).map_or("", |c| c.name.as_str()), h.date.map(date_words).unwrap_or_default(),
            h.tags.join(" "), place_path(s, (h.space, h.folder)), stamp(h.edited, s.offset), h.id);
    }
    if all.len() > 500 { let _ = write!(says, "\n\nand {} more", all.len() - 500); }
    Ok(Read { says: cut(&says, 0), words: format!("Looked at {folder} as a table"), place: String::new(), notes: Vec::new() })
}

fn everybody(c: &Call) -> Yes<Read> {
    let want = c.args.str("person").map(str::to_owned).filter(|w| !w.trim().is_empty());
    let terms = crate::words::terms(want.as_deref().unwrap_or_default());
    let all = c.app(move |s, who, a| {
        let mut all: Vec<(u64, String)> = notes_in(s, who, a.str("folder"))?.into_iter().filter_map(|h| {
            let k = h.card.as_deref()?;
            let line = [Some(title(h)), Some(k.does.as_str()), Some(k.phone.as_str()), Some(k.mail.as_str())].into_iter().flatten().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ");
            terms.iter().all(|t| !crate::words::find(&line, std::slice::from_ref(t)).is_empty()).then(|| (h.id, format!("{line} [{:x}] in {}", h.id, place_path(s, (h.space, h.folder)))))
        }).collect();
        all.sort_by_cached_key(|x| crate::words::fold(&x.1));
        Ok(all)
    })?;
    let mut says = match all.len() { 0 => "Nobody like that has a page.".to_owned(), 1 => "1 person".to_owned(), n => format!("{n} people") };
    for (id, line) in all.iter().take(500) {
        let _ = write!(says, "\n- {line}");
        if want.is_none() || all.len() > 10 { continue }
        let id = *id;
        let named = c.door.hand.with(move |s| s.named(id))?;
        // Only lines of notes this one may read.
        let lines = c.app(move |s, who, _| Ok(named.into_iter().filter_map(|n| {
            let h = s.note(n.note).filter(|h| within(s, who, h, None))?;
            Some(format!("\n  - {} [{:x}]: {}", title(h), h.id, n.text))
        }).collect::<String>()))?;
        says.push_str(&lines);
    }
    if all.len() > 500 { let _ = write!(says, "\n\nand {} more", all.len() - 500); }
    Ok(Read { says: cut(&says, 0), words: "Looked at People".into(), place: c.args.str("folder").unwrap_or_default().into(), notes: Vec::new() })
}

fn drawing(c: &Call) -> Yes<Read> {
    let Some(said) = c.args.str("canvas").map(str::to_owned) else {
        return c.app(|s, who, _| {
            let all: Vec<String> = s.apps.canvas.all.iter().filter(|c| !hidden(s, who, c.space, c.folder)).map(|c| format!("- {} [{:x}] in {}", c.name, c.id, canvas_path(s, c))).collect();
            Ok(Read { says: if all.is_empty() { "There are no canvases.".into() } else { all.join("\n") }, words: "Looked at the list of canvases".into(), place: String::new(), notes: Vec::new() })
        });
    };
    let k = c.app(move |s, who, _| { find_canvas(s, who, &said)?.ok_or_else(|| format!("There is no canvas {said}").into()) })?;
    let things = c.door.hand.things(k.id)?;
    c.app(move |s, who, _| {
        // The title of a note it may not see is not on it either.
        let says = canvas::words::write(&things, |n| s.note(n).filter(|h| !unseen(s, who, h)).map(|h| title(h).to_owned()));
        Ok(Read { says: if says.is_empty() { "It is empty.".into() } else { cut(&says, 0) }, words: format!("Looked at the canvas {}", k.name), place: canvas_path(s, &k), notes: Vec::new() })
    })
}

// Changing.

fn plan(c: &Call, t: &'static Tool) -> Yes<Plan> {
    match t.id {
        "notes_create" => c.app(|s, who, a| new_note(s, who, a, None)),
        "notes_write" => write_note(c),
        "notes_move" => c.app(move_notes),
        "notes_tag" => c.app(tag_notes),
        "notes_people" => c.app(give_notes),
        "notes_pin" => c.app(pin_notes),
        "notes_trash" => c.app(trash_notes),
        "folders_create" => c.app(new_folder),
        "projects_set" => c.app(projects::set),
        "projects_update" => c.app(projects::update),
        "templates_use" => c.app(projects::begin),
        "kanban_add" => c.app(|s, who, a| {
            let f = find_folder(s, who, a.str("folder").unwrap_or_default())?;
            let col = match a.str("column") { Some(n) => find_column(s, Some(f), n)?, None => kanban::first_column(s, Some(f)).ok_or("That board has no columns")? };
            new_note(s, who, a, Some(col))
        }),
        "kanban_move" => c.app(move_cards),
        "kanban_columns" => c.app(set_columns),
        "calendar_set" => c.app(set_dates),
        "table_set" => c.app(|s, who, a| set_values(s, who, a, "table")),
        "tasks_add" => add_tasks(c),
        "tasks_tick" => tick_tasks(c),
        "canvas_draw" => draw(c),
        _ => Err("There is no such action".into()),
    }
}

fn places(s: &App, ids: &[u64]) -> Vec<Place> {
    let mut out: Vec<Place> = Vec::new();
    for p in ids.iter().filter_map(|id| s.note(*id)).map(|h| (h.space, h.folder)) {
        if !out.contains(&p) { out.push(p) }
    }
    out
}

/// The same change to many notes. Those it changes nothing about are left out.
fn heads(s: &App, ids: &[u64], f: impl Fn(&Head, &mut Fit)) -> Vec<(u64, Fit, Fit)> {
    ids.iter().filter_map(|id| {
        let h = s.note(*id)?;
        let was = Fit::of(h);
        let mut now = was.clone();
        f(h, &mut now);
        (was != now).then_some((*id, was, now))
    }).collect()
}

fn of_heads(s: &App, all: Vec<(u64, Fit, Fit)>, mut spots: Vec<Place>, say: (String, String), line: impl Fn(&Head) -> Line) -> Plan {
    for (id, was, now) in &all {
        for p in [was.at, now.at] {
            if s.note(*id).is_some() && !spots.contains(&p) { spots.push(p) }
        }
    }
    let show = few(all.iter().filter_map(|x| s.note(x.0)).map(line).collect());
    Plan { says: format!("Done. {}", say.1), wants: say.0, did: say.1, show, spots, ops: all.into_iter().map(|(id, was, now)| Op::Head { id, was, now }).collect(), ..Plan::default() }
}

/// As many lines as a card has room for.
fn few(mut all: Vec<Line>) -> Vec<Line> {
    const FEW: usize = 40;
    if all.len() > FEW {
        let more = all.len() - FEW + 1;
        all.truncate(FEW - 1);
        all.push(Line::More(more));
    }
    all
}

fn nothing(what: &str) -> No {
    format!("Nothing to do. {what}").into()
}

/// "Window supplier" or "3 notes".
fn called(s: &App, ids: &[u64], one: &str) -> String {
    match ids {
        [id] => s.note(*id).map(name).unwrap_or_default(),
        _ => some(ids.len(), one),
    }
}

/// Where something new goes when no place was named: the Inbox of Personal.
fn home(s: &App, who: &str) -> Yes<Place> {
    let at = if s.is_client() { client::home(s) } else { Some((None, None)).filter(|_| !hidden(s, who, None, None)) };
    at.ok_or_else(|| "Say which folder it goes in. folders_list has those you can see".into())
}

fn new_note(s: &mut App, who: &str, a: &Args, column: Option<Column>) -> Yes<Plan> {
    let at = match a.str("folder") {
        Some(f) => match find_place(s, who, f, false)? { Where::At(p) => p, Where::Space(x) => (x, None) },
        None => home(s, who)?,
    };
    let title = write::line(a.str("title").unwrap_or_default());
    if title.is_empty() { return Err("title is empty".into()) }
    let mut blocks = vec![Data::new(Kind::Title, title.clone())];
    blocks.extend(write::blocks(a.str("text").unwrap_or_default(), &[]));
    if blocks.len() == 1 { blocks.push(Data::new(Kind::Text, "")) }
    links_there(s, &blocks)?;
    dashboards_right(&[], &blocks)?;
    let date = a.str("date").map(|d| read_date(d, when::today(s.offset))).transpose()?.flatten();
    let times = match date { Some(d) => read_times(a, d, &Times::default(), when::today(s.offset))?, None if TIMES.iter().any(|t| a.0.get(t.0).is_some()) => return Err("Give a `date` too".into()), None => Times::default() };
    let date = date.map(|d| Date { day: times.every.and_then(|e| Some(i64::from(e.first(i32::try_from(d.day).ok()?)))).unwrap_or(d.day), ..d });
    let mut tags: Vec<String> = a.list("tags").iter().map(|t| tags::name(t)).filter(|t| !t.is_empty()).collect();
    tags.dedup();
    let now = when::now();
    let place = column.as_ref().map_or(0.0, |c| kanban::last_place(s, at.1, &c.id));
    let head = Head { id: new_id(), title: title.clone(), created: now, edited: now, folder: at.1, space: at.0, tags: tags.clone(), date, times: times.clone(), status: column.as_ref().map(|c| c.id.clone()), place, ..Head::default() };
    let mut show: Vec<Line> = Vec::new();
    if let Some(c) = &column { show.push(Line::Card(title.clone(), None, c.stage, c.name.clone())) }
    show.extend(blocks.iter().skip(usize::from(column.is_some())).filter(|d| !shown(d).trim().is_empty()).map(|d| Line::Added(shown(d))));
    if !tags.is_empty() { show.push(Line::Added(tags.iter().map(|t| format!("#{t}")).collect::<Vec<_>>().join(" "))) }
    if let Some(d) = date { show.push(Line::Added(times.words(d, when::today(s.offset)))) }
    if let Some(e) = times.every_words(when::today(s.offset)) { show.push(Line::Added(e)) }
    let (wants, did) = match &column {
        Some(c) => (format!("add a card to {}", c.name), format!("Added {title} to {}", c.name)),
        None => ("add a note".to_owned(), format!("Added {title}")),
    };
    let says = format!("Done. The note is {:x}, {}", head.id, links::address(head.id));
    Ok(Plan { wants, did, spots: vec![at], show: few(show), ops: vec![Op::New { head: Box::new(head), blocks }], says, ..Plan::default() })
}

/// A dashboard that can't be read is said to whoever wrote it, who can still put it right.
fn dashboards_right(old: &[Data], new: &[Data]) -> Yes<()> {
    for d in new.iter().filter(|d| d.kind == Kind::Dash && !old.iter().any(|o| o.id == d.id && o.text == d.text)) {
        // Without numbers yet, but a word that isn't in the language is wrong whatever comes.
        let e = match crate::dash::board::plan(&d.text) { Err(e) => Some(e), Ok(p) => p.wrong() };
        if let Some(e) = e {
            return Err(format!("Line {} of the dashboard can't be read: {} dashboards_guide says how they are written", e.line(&d.text), e.why).into());
        }
    }
    Ok(())
}

fn links_there(s: &App, blocks: &[Data]) -> Yes<()> {
    match write::lost(blocks, &s.notes.iter().map(|h| h.id).collect()) {
        Some(l) => Err(format!("{l} leads to no note. Use the links that notes_search and notes_read give").into()),
        None => Ok(()),
    }
}

fn write_note(c: &Call) -> Yes<Plan> {
    let id = c.app(|s, who, a| find_note(s, who, a.str("note").unwrap_or_default()))?;
    let (h, old) = c.note(id)?;
    let a = &c.args;
    let given = [a.str("append").is_some(), a.str("old").is_some() || a.str("new").is_some(), a.str("text").is_some()].into_iter().filter(|x| *x).count();
    if given > 1 || (given == 0 && a.str("title").is_none()) {
        return Err("Give one of `append`, `old` with `new`, or `text`, or a `title`".into());
    }
    let body = &old[1..];
    let by = c.app(|s, _, _| Ok(s.ticker()))?;
    let mut new = vec![old[0].clone()];
    if let Some(t) = a.str("title") {
        let t = write::line(t);
        if t.is_empty() { return Err("title is empty".into()) }
        if t != new[0].text { (new[0].text, new[0].marks) = (t, Vec::new()) }
    }
    if let Some(more) = a.str("append") {
        new.extend(body.iter().cloned());
        // Not after the empty line at the end, where somebody would go on writing.
        while new.len() > 1 && new.last().is_some_and(|d| d.kind == Kind::Text && d.text.trim().is_empty()) { new.pop(); }
        new.extend(write::blocks(more, body).into_iter().map(|d| Data { id: if old.iter().any(|x| x.id == d.id) { new_id() } else { d.id }, ..d }));
    } else if a.str("old").is_some() || a.str("new").is_some() {
        let (find, put) = (a.str("old").unwrap_or_default().trim_matches('\n'), a.str("new").ok_or("`old` needs `new`, which may be empty")?);
        if find.is_empty() { return Err("`old` is empty".into()) }
        let text = write::out(&old, by.now);
        match text.matches(find).count() {
            1 => new.extend(write::become_text(body, &text.replacen(find, put.trim_matches('\n'), 1), by.now, by.me)),
            0 => return Err("`old` isn't in the note. Read it again and copy the piece exactly".into()),
            n => return Err(format!("`old` is in the note {n} times. Give more of the text around it").into()),
        }
    } else if let Some(text) = a.str("text") {
        new.extend(write::become_text(body, text, by.now, by.me));
    } else {
        new.extend(body.iter().cloned());
    }
    dashboards_right(&old, &new)?;
    let steps = write::steps(&old, &new);
    if steps.is_empty() { return Err(nothing("The note says that already")) }
    // In the order of the note, with what goes before what comes.
    let mut show = Vec::new();
    let mut put = |d: Option<&Data>, f: fn(String) -> Line| if let Some(d) = d.filter(|d| !shown(d).trim().is_empty()) { show.push(f(shown(d))) };
    let went: HashMap<u64, &Data> = steps.iter().filter(|s| s.now.is_none()).filter_map(|s| s.was.as_ref()).map(|d| (d.id, d)).collect();
    let came: HashMap<u64, &super::ops::Step> = steps.iter().filter_map(|s| Some((s.now.as_ref()?.id, s))).collect();
    let mut rest = old.iter().peekable();
    for d in &new {
        // Up to where this one was, and what went from there on.
        if old.iter().any(|o| o.id == d.id) {
            while let Some(o) = rest.next_if(|o| o.id != d.id) { put(went.get(&o.id).copied(), Line::Gone) }
            rest.next();
        }
        while let Some(o) = rest.next_if(|o| went.contains_key(&o.id)) { put(Some(o), Line::Gone) }
        if let Some(s) = came.get(&d.id) {
            put(s.was.as_ref(), Line::Gone);
            put(s.now.as_ref(), Line::Added);
        }
    }
    rest.for_each(|o| put(went.get(&o.id).copied(), Line::Gone));
    let called = title(&h).to_owned();
    let says = format!("Done. {called} is changed.");
    c.app(move |s, _, _| links_there(s, &new))?;
    Ok(Plan { wants: format!("change {called}"), did: format!("Changed {called}"), spots: vec![(h.space, h.folder)], show: few(show), ops: vec![Op::Text { id, steps }], says, ..Plan::default() })
}

fn move_notes(s: &mut App, who: &str, a: &Args) -> Yes<Plan> {
    let ids = find_notes(s, who, a)?;
    let to = match find_place(s, who, a.str("folder").unwrap_or_default(), false)? { Where::At(p) => p, Where::Space(x) => (x, None) };
    let all = heads(s, &ids, |_, f| f.at = to);
    if all.is_empty() { return Err(nothing("They are there already")) }
    let (n, place) = (called(s, &all.iter().map(|x| x.0).collect::<Vec<_>>(), "note"), s.place_words(&[to]));
    Ok(of_heads(s, all, Vec::new(), (format!("move {n} to {place}"), format!("Moved {n} to {place}")), |h| Line::Row(name(h), place.clone())))
}

fn tag_notes(s: &mut App, who: &str, a: &Args) -> Yes<Plan> {
    let ids = find_notes(s, who, a)?;
    let list = |k: &str| a.list(k).iter().map(|t| tags::name(t)).filter(|t| !t.is_empty()).collect::<Vec<_>>();
    let (add, drop) = (list("add"), list("remove"));
    if add.is_empty() && drop.is_empty() { return Err("Give tags to `add` or to `remove`".into()) }
    let all = heads(s, &ids, |_, f| {
        f.tags.retain(|t| !drop.contains(t));
        for t in &add { if !f.tags.contains(t) { f.tags.push(t.clone()) } }
    });
    if all.is_empty() { return Err(nothing("They have these tags already")) }
    let n = called(s, &all.iter().map(|x| x.0).collect::<Vec<_>>(), "note");
    let words = add.iter().map(|t| format!("#{t}")).chain(drop.iter().map(|t| format!("no #{t}"))).collect::<Vec<_>>().join(" ");
    Ok(of_heads(s, all, Vec::new(), (format!("tag {n}"), format!("Tagged {n}")), |h| Line::Row(name(h), words.clone())))
}

fn give_notes(s: &mut App, who: &str, a: &Args) -> Yes<Plan> {
    if s.me().is_none() { return Err("There is no account in this Sandstone, so there are no other people".into()) }
    let ids = find_notes(s, who, a)?;
    let mut could: Vec<i64> = ids.iter().filter_map(|id| s.note(*id)).flat_map(|h| crate::given::could(s, h).into_iter().chain(h.people.iter().map(|g| g.who))).collect();
    could.sort_unstable();
    could.dedup();
    let find = |k: &str| a.list(k).iter().map(|x| {
        let x = x.trim().to_lowercase();
        let is = |p: &&i64| if x == "me" { s.me().is_some_and(|m| m.person() == **p) } else { full(s, **p).to_lowercase() == x || s.person(**p).is_some_and(|q| q.email.to_lowercase() == x) };
        let part = |p: &&i64| full(s, **p).to_lowercase().split(' ').any(|w| w == x);
        let whole: Vec<i64> = could.iter().filter(is).copied().collect();
        let all = if whole.is_empty() { could.iter().filter(part).copied().collect() } else { whole };
        match all[..] {
            [one] => Ok(one),
            [] => Err(format!("Nobody called {x} can open these notes. There is {}", could.iter().map(|p| full(s, *p)).collect::<Vec<_>>().join(", "))),
            _ => Err(format!("More than one person is called {x}. Give their email address")),
        }
    }).collect::<Result<Vec<i64>, String>>();
    let (add, drop) = (find("add")?, find("remove")?);
    if add.is_empty() && drop.is_empty() { return Err("Give names to `add` or to `remove`".into()) }
    for id in &ids {
        if let Some(h) = s.note(*id)
            && let Some(p) = add.iter().find(|p| !crate::given::could(s, h).contains(p))
        {
            return Err(format!("{} can't open {}", full(s, *p), title(h)).into());
        }
    }
    let (by, at) = (s.me().map_or(0, |m| m.id), when::now());
    let all = heads(s, &ids, |_, f| {
        f.people.retain(|p| !drop.contains(&p.who));
        for p in &add { if !f.people.iter().any(|g| g.who == *p) { f.people.push(Given { who: *p, by, at }) } }
    });
    if all.is_empty() { return Err(nothing("They have these people already")) }
    let n = called(s, &all.iter().map(|x| x.0).collect::<Vec<_>>(), "note");
    let words = add.iter().map(|p| full(s, *p)).chain(drop.iter().map(|p| format!("not {}", full(s, *p)))).collect::<Vec<_>>().join(", ");
    Ok(of_heads(s, all, Vec::new(), (format!("say who {n} is for"), format!("Said who {n} is for")), |h| Line::Row(name(h), words.clone())))
}

fn pin_notes(s: &mut App, who: &str, a: &Args) -> Yes<Plan> {
    let (ids, on) = (find_notes(s, who, a)?, a.flag("on", true));
    let all = heads(s, &ids, |_, f| f.pinned = on);
    if all.is_empty() { return Err(nothing(if on { "They are pinned already" } else { "They are not pinned" })) }
    let n = called(s, &all.iter().map(|x| x.0).collect::<Vec<_>>(), "note");
    let say = if on { (format!("pin {n}"), format!("Pinned {n}")) } else { (format!("unpin {n}"), format!("Unpinned {n}")) };
    Ok(of_heads(s, all, Vec::new(), say, |h| Line::Row(name(h), if on { "Pinned" } else { "Not pinned" }.into())))
}

fn trash_notes(s: &mut App, who: &str, a: &Args) -> Yes<Plan> {
    let ids = find_notes(s, who, a)?;
    // The same second for all of them, and not a part of what is compared.
    let now = when::now();
    let all = heads(s, &ids, |_, f| f.trashed = Some(now));
    let n = called(s, &ids, "note");
    Ok(of_heads(s, all, Vec::new(), (format!("move {n} to the Trash"), format!("Moved {n} to the Trash")), |h| Line::Gone(name(h))))
}

fn new_folder(s: &mut App, who: &str, a: &Args) -> Yes<Plan> {
    let name = write::line(a.str("name").unwrap_or_default());
    if name.is_empty() { return Err("name is empty".into()) }
    let (space, parent) = match a.str("in") {
        Some(p) => match find_place(s, who, p, true)? { Where::Space(x) => (x, None), Where::At(p) => p },
        None => home(s, who)?,
    };
    if let Some(f) = s.folders.iter().find(|f| f.space == space && f.parent == parent && f.name.to_lowercase() == name.to_lowercase()) {
        return Err(format!("There is a folder {name} already, {:x}", f.id).into());
    }
    let folder = Folder { id: new_id(), name: name.clone(), space, parent, pos: s.folders.last().map_or(1.0, |f| f.pos + 1.0), color: None, columns: None, section: false, project: None, due: None, templates: false };
    let inside = parent.map_or_else(|| s.space_name(space).to_owned(), |p| s.folder_name(Some(p)).to_owned());
    Ok(Plan { wants: format!("make a folder in {inside}"), did: format!("Made the folder {name}"), spots: vec![(space, parent)], show: vec![Line::Added(name)],
        says: format!("Done. The folder is {:x}", folder.id), ops: vec![Op::Folder { folder, on: true }], ..Plan::default() })
}

fn find_column(s: &App, folder: Option<u64>, said: &str) -> Yes<Column> {
    let (all, low) = (s.columns(folder), said.trim().to_lowercase());
    all.iter().find(|c| c.name.to_lowercase() == low || c.id == said).cloned()
        .ok_or_else(|| format!("{} has no column {said}. It has {}", s.folder_name(folder), all.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")).into())
}

fn move_cards(s: &mut App, who: &str, a: &Args) -> Yes<Plan> {
    let ids = find_notes(s, who, a)?;
    let said = a.str("column").unwrap_or_default();
    let before = a.str("before").filter(|b| !b.trim().is_empty()).map(|b| find_note(s, who, b)).transpose()?;
    // Each note goes to the column of that name on the board of its own folder.
    let mut to: HashMap<u64, (Column, f64)> = HashMap::new();
    let mut by: HashMap<Option<u64>, Vec<u64>> = HashMap::new();
    for id in &ids { by.entry(s.note(*id).and_then(|h| h.folder)).or_default().push(*id) }
    for (folder, mine) in by {
        let col = find_column(s, folder, said)?;
        let mut rest: Vec<(u64, f64)> = s.notes.iter().filter(|h| h.trashed.is_none() && h.folder == folder && !mine.contains(&h.id) && s.column(h).is_some_and(|c| c.id == col.id)).map(|h| (h.id, h.place)).collect();
        rest.sort_by(|a, b| a.1.total_cmp(&b.1));
        let at = before.and_then(|b| rest.iter().position(|x| x.0 == b)).unwrap_or(rest.len());
        let (above, below) = (at.checked_sub(1).map(|i| rest[i].1), rest.get(at).map(|x| x.1));
        let n = mine.len() as f64;
        for (i, id) in mine.iter().enumerate() {
            let i = i as f64;
            let place = match (above, below) {
                (None, None) => i + 1.0,
                (Some(a), None) => a + 1.0 + i,
                (None, Some(b)) => b - n + i,
                (Some(a), Some(b)) => a + (b - a) * (i + 1.0) / (n + 1.0),
            };
            to.insert(*id, (col.clone(), place));
        }
    }
    let all = heads(s, &ids, |h, f| {
        let (c, p) = &to[&h.id];
        // One that is in the column already stays, unless it was given a place.
        if before.is_some() || h.status.as_ref() != Some(&c.id) { (f.status, f.place) = (Some(c.id.clone()), *p) }
    });
    if all.is_empty() { return Err(nothing("They are in that column already")) }
    let n = called(s, &all.iter().map(|x| x.0).collect::<Vec<_>>(), "card");
    let col = to.values().next().map(|c| c.0.name.clone()).unwrap_or_default();
    Ok(of_heads(s, all, Vec::new(), (format!("move {n} to {col}"), format!("Moved {n} to {col}")), |h| {
        let c = &to[&h.id].0;
        Line::Card(name(h), s.column(h).map(|c| c.stage), c.stage, c.name.clone())
    }))
}

fn set_columns(s: &mut App, who: &str, a: &Args) -> Yes<Plan> {
    let f = find_folder(s, who, a.str("folder").unwrap_or_default())?;
    let old = s.columns(Some(f)).to_vec();
    let mut left = old.clone();
    for (from, to) in a.0.get("rename").and_then(|r| r.as_object()).unwrap_or_default() {
        let c = left.iter_mut().find(|c| c.name.to_lowercase() == from.trim().to_lowercase()).ok_or_else(|| format!("There is no column {from}"))?;
        c.name = write::line(to.as_str().unwrap_or_default());
    }
    let mut new: Vec<Column> = Vec::new();
    for n in a.list("columns").iter().map(|n| write::line(n)).filter(|n| !n.is_empty()) {
        if new.iter().any(|c| c.name.to_lowercase() == n.to_lowercase()) { return Err(format!("{n} is there twice").into()) }
        let c = match left.iter().position(|c| c.name.to_lowercase() == n.to_lowercase()) {
            Some(i) => left.remove(i),
            None => {
                let low = n.to_lowercase();
                let stage = STAGES.into_iter().find(|x| x.name().to_lowercase() == low).or_else(|| match low.as_str() {
                    "doing" | "started" | "now" => Some(Stage::Doing), "ready" | "testing" => Some(Stage::Review), "finished" | "shipped" => Some(Stage::Done), _ => None,
                }).unwrap_or(new.last().map_or(Stage::Backlog, |c| c.stage));
                Column { id: format!("c{:x}", new_id()), name: n, stage }
            }
        };
        new.push(c);
    }
    if new.is_empty() { return Err("A board has at least one column".into()) }
    if new == old { return Err(nothing("The columns are like that already")) }
    // Cards of a column that goes are in the one beside it.
    let beside = |gone: &Column| {
        let i = old.iter().position(|c| c.id == gone.id).unwrap_or(0);
        old[..i].iter().rev().chain(&old[i..]).find(|c| new.iter().any(|n| n.id == c.id)).and_then(|c| new.iter().find(|n| n.id == c.id)).unwrap_or(&new[0]).clone()
    };
    let to: HashMap<String, Column> = left.iter().map(|c| (c.id.clone(), beside(c))).collect();
    let inside = s.inside(f);
    let ids: Vec<u64> = s.notes.iter().filter(|h| h.folder.is_some_and(|x| inside.contains(&x)) && h.status.as_ref().is_some_and(|c| to.contains_key(c)) && s.columns(h.folder) == old).map(|h| h.id).collect();
    let cards = heads(s, &ids, |h, x| if let Some(c) = h.status.as_ref().and_then(|c| to.get(c)) { x.status = Some(c.id.clone()) });
    let folder = s.folder(f).cloned().ok_or("That folder is gone")?;
    let mut show: Vec<Line> = Vec::new();
    for c in &left {
        let n = ids.iter().filter(|i| s.note(**i).and_then(|h| h.status.as_ref()) == Some(&c.id)).count();
        show.push(Line::Gone(c.name.clone()));
        if n > 0 { show.push(Line::Row(some(n, "card"), to[&c.id].name.clone())) }
    }
    for c in &new {
        match old.iter().find(|o| o.id == c.id) {
            None => show.push(Line::Added(c.name.clone())),
            Some(o) if o.name != c.name => show.extend([Line::Gone(o.name.clone()), Line::Added(c.name.clone())]),
            _ => {}
        }
    }
    if show.is_empty() { show = new.iter().map(|c| Line::Row(c.name.clone(), String::new())).collect() }
    let mut spots = vec![(folder.space, Some(f))];
    for p in places(s, &ids) { if !spots.contains(&p) { spots.push(p) } }
    let mut ops = vec![Op::Columns { folder: f, was: folder.columns.clone(), now: Some(new) }];
    ops.extend(cards.into_iter().map(|(id, was, now)| Op::Head { id, was, now }));
    let did = format!("Changed the statuses of {}", folder.name);
    Ok(Plan { wants: format!("change the statuses of {}", folder.name), says: format!("Done. {did}"), did, spots, show: few(show), ops, ..Plan::default() })
}

fn set_values(s: &mut App, who: &str, a: &Args, _from: &str) -> Yes<Plan> {
    let ids = find_notes(s, who, a)?;
    let today = when::today(s.offset);
    let date = a.str("date").map(|d| read_date(d, today)).transpose()?;
    if date.is_none() && a.str("status").is_none() { return Err("Give a `status` or a `date`".into()) }
    let mut status: HashMap<u64, Option<Column>> = HashMap::new();
    if let Some(n) = a.str("status") {
        for id in &ids {
            let folder = s.note(*id).and_then(|h| h.folder);
            status.insert(*id, if n.trim().is_empty() { None } else { Some(find_column(s, folder, n)?) });
        }
    }
    let all = heads(s, &ids, |h, f| {
        if let Some(d) = date { f.times = f.times.after(f.date, d); f.date = d }
        if let Some(c) = status.get(&h.id) && c.as_ref().map(|c| &c.id) != f.status.as_ref() {
            f.status = c.as_ref().map(|c| c.id.clone());
            if let Some(c) = c { f.place = kanban::last_place(s, h.folder, &c.id) }
        }
    });
    if all.is_empty() { return Err(nothing("They are like that already")) }
    let n = called(s, &all.iter().map(|x| x.0).collect::<Vec<_>>(), "note");
    let day = match date { Some(Some(d)) => Some(when::date_words(d, today)), Some(None) => Some("No date".into()), None => None };
    let col = a.str("status").map(|c| if c.trim().is_empty() { "No status".to_owned() } else { status.values().flatten().next().map(|c| c.name.clone()).unwrap_or_default() });
    let end = [col, day].into_iter().flatten().collect::<Vec<_>>().join(", ");
    let say = match (a.str("status").is_some(), date) {
        (false, Some(None)) => (format!("take the date off {n}"), format!("Took the date off {n}")),
        (false, _) => (format!("set the date of {n}"), format!("Set the date of {n} to {end}")),
        _ => (format!("change {n}"), format!("Set {n} to {end}")),
    };
    Ok(of_heads(s, all, Vec::new(), say, |h| Line::Row(name(h), end.clone())))
}

fn add_tasks(c: &Call) -> Yes<Plan> {
    let id = c.app(|s, who, a| find_note(s, who, a.str("note").unwrap_or_default()))?;
    let (h, old) = c.note(id)?;
    let (note, space) = (h.id, h.space);
    let (now, me, names) = c.app(move |s, _, _| Ok((s.wall(), s.ticker().me, s.names(Some(note), space))))?;
    let new: Vec<Data> = c.args.list("tasks").iter().map(|t| write::line(t)).filter(|t| !t.is_empty()).map(|t| {
        let mut d = write::blocks(&t, &[]).into_iter().next().unwrap_or_else(|| Data::new(Kind::Text, t.clone()));
        let mut p = match d.kind { Kind::Todo { plan, .. } => plan, _ => plan::Plan::NONE };
        if let Some(said) = plan::read(&d.text, now, &names).filter(|_| p.is_none()) {
            d.remove(said.at..d.text.len());
            p = said.plan;
            p = p.signed(&plan::Plan::NONE, me, now.at);
        }
        d.kind = Kind::Todo { level: 0, done: false, plan: p };
        d
    }).collect();
    if new.is_empty() { return Err("tasks is empty".into()) }
    let last = old.iter().rposition(|d| matches!(d.kind, Kind::Todo { .. }))
        .or_else(|| old.iter().rposition(|d| d.kind != Kind::Text || !d.text.trim().is_empty())).unwrap_or(0);
    let mut after = Some(old[last].id);
    let steps = new.iter().map(|d| super::ops::Step { after: after.replace(d.id), was: None, now: Some(d.clone()) }).collect();
    let (n, called) = (some(new.len(), "task"), title(&h).to_owned());
    let ids = new.iter().map(|d| format!("{:x}", d.id)).collect::<Vec<_>>().join(", ");
    Ok(Plan { wants: format!("add {n} to {called}"), did: format!("Added {n} to {called}"), spots: vec![(h.space, h.folder)], show: few(new.iter().map(|d| Line::Added(shown(d))).collect()),
        ops: vec![Op::Text { id, steps }], says: format!("Done. Added as {ids}"), ..Plan::default() })
}

fn tick_tasks(c: &Call) -> Yes<Plan> {
    c.app(|s, _, _| { s.save_now(); Ok(()) })?;
    let was = c.door.hand.with(|db| db.ticks())?;
    let on = c.args.flag("done", true);
    c.app(move |s, who, a| {
        let said = a.list("tasks");
        if said.is_empty() { return Err("tasks is empty".into()) }
        let by = s.ticker();
        let mut ticks = was.clone();
        let mut show = Vec::new();
        for t in &said {
            let id = u64::from_str_radix(t.trim(), 16).ok();
            let gone = || No::from(format!("There is no task {t}. tasks_read has their ids"));
            let i = ticks.iter().position(|x| Some(x.data.id) == id).ok_or_else(gone)?;
            let h = s.note(ticks[i].note).ok_or_else(gone)?;
            if unseen(s, who, h) {
                return Err(No { off: Some(format!("Not allowed. {} is off for {}", s.place_words(&[(h.space, h.folder)]), s.agents.name(who))), ..gone() });
            }
            let r = page::note_of(&ticks, i);
            let (kinds, at) = page::list(&ticks[r.clone()]);
            if plan::ticked(&kinds, at[i - r.start], by.now) == on { continue }
            for (j, k) in plan::tick(&kinds, at[i - r.start], by.now, by.me) {
                if let Some(n) = at.iter().position(|x| *x == j) { ticks[r.start + n].data.kind = k }
            }
            let next = page::plan_in(ticks[i].data.kind).day_words(by.now).filter(|_| on && page::plan_in(ticks[i].data.kind).every.is_some());
            show.push(Line::Row(ticks[i].data.text.replace('\n', " "), match next { Some(d) => format!("Done, next {d}"), None => if on { "Done" } else { "Not done" }.into() }));
        }
        let mut steps: Vec<(u64, Vec<super::ops::Step>)> = Vec::new();
        for (a, b) in was.iter().zip(&ticks).filter(|(a, b)| a.data != b.data) {
            let step = super::ops::Step { after: None, was: Some(a.data.clone()), now: Some(b.data.clone()) };
            match steps.iter_mut().find(|x| x.0 == a.note) { Some(x) => x.1.push(step), None => steps.push((a.note, vec![step])) }
        }
        if steps.is_empty() { return Err(nothing(if on { "They are ticked already" } else { "They are not ticked" })) }
        let n = some(show.len(), "task");
        let one = if show.len() == 1 && let Line::Row(t, _) = &show[0] { t.chars().take(60).collect() } else { n };
        let notes: Vec<u64> = steps.iter().map(|x| x.0).collect();
        let say = if on { (format!("tick {one}"), format!("Ticked {one}")) } else { (format!("untick {one}"), format!("Unticked {one}")) };
        Ok(Plan { says: format!("Done. {}", say.1), wants: say.0, did: say.1, spots: places(s, &notes), show: few(show), ops: steps.into_iter().map(|(id, steps)| Op::Text { id, steps }).collect(), ..Plan::default() })
    })
}

fn draw(c: &Call) -> Yes<Plan> {
    let (canvas, new) = c.app(|s, who, a| {
        let said = a.str("canvas").unwrap_or_default().trim().to_owned();
        if said.is_empty() { return Err("canvas is empty".into()) }
        if let Some(c) = find_canvas(s, who, &said)? { return Ok((c, false)) }
        let space = match a.str("space") {
            Some(x) => s.all_spaces().find(|id| s.space_name(*id).to_lowercase() == x.trim().to_lowercase()).ok_or_else(|| format!("There is no space {x}"))?,
            None => None,
        };
        let (space, folder) = match a.str("folder").filter(|f| !f.trim().is_empty()) {
            Some(f) => find_place(s, who, f, false).map(|w| if let Where::At(p) = w { p } else { (space, None) })?,
            None => (space, None),
        };
        if hidden(s, who, space, folder) { return Err(off_place(s, who, s.space_name(space), (space, folder))) }
        let pos = s.apps.canvas.all.iter().map(|c| c.pos).fold(0.0, f64::max) + 1.0;
        Ok((canvas::Canvas { id: new_id(), name: write::line(&said), space, folder, pos }, true))
    })?;
    let there = if new { Vec::new() } else { c.door.hand.things(canvas.id)? };
    c.app(move |s, _, a| {
        let text = a.str("text").unwrap_or_default();
        let put = canvas::below(s, &there, canvas::words::read(text));
        if put.is_empty() { return Err("The text draws nothing. Write lines such as `API -> Database: saves`".into()) }
        let show = text.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| Line::Added(l.into())).collect();
        let name = canvas.name.clone();
        let says = format!("Done. The canvas is {:x}", canvas.id);
        let (id, spots) = (canvas.id, vec![(canvas.space, canvas.folder)]);
        let mut ops = Vec::new();
        if new { ops.push(Op::Canvas { canvas, on: true }) }
        ops.push(Op::Things { canvas: id, was: Vec::new(), now: put });
        Ok(Plan { wants: format!("draw on {name}"), did: format!("Drew on {name}"), spots, show: few(show), ops, says, ..Plan::default() })
    })
}

/// A folder's own level, or the space's when it has none, for the page.
pub fn spot_of(p: Place) -> Spot {
    p.1.map_or(Spot::Space(p.0), Spot::Folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_action_says_what_it_takes() {
        for t in ALL {
            let v = rune_json::parse_owned(&t.schema()).unwrap_or_else(|e| panic!("{}: {e}", t.id));
            let has = v.get("properties").unwrap().as_object().unwrap();
            assert!(t.needs.iter().all(|n| has.iter().any(|h| h.0 == *n)), "{} needs a field it has not", t.id);
            assert_eq!(t.changes, has.iter().any(|h| h.0 == "why"), "{}", t.id);
            assert!(t.id.len() < 64 && t.id.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
        }
        let never = ["share", "invite", "publish", "pay", "empty", "delete", "export", "import"];
        assert!(ALL.iter().all(|t| never.iter().all(|n| !t.id.contains(n))));
    }

    #[test]
    fn a_date_is_read_in_the_ways_agents_write_it() {
        let d = |s: &str| read_date(s, 20_000).ok().flatten();
        assert_eq!(d("2026-12-30").map(|d| d.minute), Some(None));
        assert_eq!(d("2026-12-30 14:00").and_then(|d| d.minute), Some(840));
        assert_eq!(d("2026-12-30T14:05:00").and_then(|d| d.minute), Some(845));
        assert_eq!(d(""), None);
        assert!(read_date("soon enough", 20_000).is_err());
    }
}
