//! What is where: folders, pins and the Trash, and moving things between them.
//!
//! Nothing here asks "are you sure". Whatever takes something away says so and offers to undo it.

use std::collections::{HashMap, HashSet};

use rune::Tx;

use crate::app::App;
use crate::apps::{Page, canvas, kanban};
use crate::doc::{Changes, Doc, new_id};
use crate::phone::Stop;
use crate::stage::{self, Column, Stage};
use crate::store::{Folder, Head, Save, Write};
use crate::sync::wire::Level;
use crate::when::Date;
use crate::spaces::{Place, Space, Within};
use crate::{editor, spaces, when, words};

/// What the list shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    Inbox,
    #[default]
    All,
    Trash,
    Folder(u64),
    Tag(&'static str),
}

/// A row of the list. Notes are given by their place in `App::notes`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Row {
    Head(&'static str),
    /// A folder in the one that is open, and how many notes and canvases are in it. They come after it.
    Folder(u64, usize),
    Note(usize),
    /// A canvas in it, before its notes.
    Canvas(u64),
}

/// A message at the bottom of the window, there for a few seconds.
pub struct Toast {
    pub words: String,
    pub undo: Option<Undo>,
    pub until: f64,
    /// What that changed, as it is now, when it can be undone later too.
    pub seen: Option<Vec<crate::back::Seen>>,
}

pub enum Undo {
    /// Notes as they were, the one to open again, and the pinned tags when those changed too.
    Notes { was: Vec<Head>, open: Option<u64>, pins: Option<Vec<String>> },
    /// Several that were done as one, the first one first.
    All(Vec<Undo>),
    /// The last change to the open note.
    Words,
    /// A dashboard that was closed before it was saved.
    Draft(Box<crate::dash::window::Win>),
    /// What an agent did, by its place in the list of that.
    Agent(u64),
    /// Nothing to undo: it opens the page about them.
    Agents,
    /// Nothing to undo either: it opens the window that sends a key to another device.
    SendKey,
    /// Nor here: it puts the new version in place.
    Restart,
    /// What an agent could do somewhere before, and one that was connected.
    Level { who: String, at: crate::agents::Spot, was: Option<crate::agents::Level> },
    Connected(String),
    /// A comment as it was before.
    Comment(crate::sync::book::Comment),
    /// Canvases that went somewhere else.
    Canvases(Vec<canvas::Was>),
    /// Folders that went, those that were in them and moved up, the notes as they were, what was shown and what was open.
    Folder { gone: Vec<Folder>, folders: Vec<Folder>, notes: Vec<Head>, canvases: Vec<canvas::Was>, scope: Scope, open: Option<u64> },
    /// Notes that are about to be deleted forever, and the one to open again.
    Going(Option<u64>),
    /// Folders as they were before one moved.
    Folders(Vec<Folder>),
    /// Folders before they got another name, colour or due date, or became a project.
    Look(Vec<Folder>),
    /// What a canvas or a space was called.
    CanvasName(u64, String),
    SpaceName(u64, String),
    /// A folder, project or section that was just made.
    NewFolder(u64),
    /// Tasks of one note before one of them was ticked.
    Ticks { note: u64, was: Vec<(u64, crate::doc::Kind)> },
    /// A task that was added to a note.
    Added { note: u64, block: u64, words: String },
    /// The keys as they were.
    Keys(crate::keys::Keys),
    /// An app, and whether it was there.
    App(crate::apps::Id, bool),
    /// A plugin that was removed, and its place.
    Plug(Box<(usize, crate::plug::Plug)>),
    /// What a plugin saved.
    Own(Vec<crate::sync::book::Own>),
    /// A calendar from elsewhere.
    Outside(crate::apps::calendar::outside::Kept),
    /// The columns of a folder, and the notes that were in the one that went.
    Board { folder: u64, columns: Option<Vec<Column>>, notes: Vec<Head> },
    /// Everything an import made, and what it took the place of.
    Brought { notes: Vec<u64>, folders: Vec<u64>, canvases: Vec<u64>, spaces: Vec<u64>, before: Box<crate::bring::again::Before> },
    /// A canvas and what was on it.
    Canvas(crate::apps::canvas::Canvas, Vec<crate::apps::canvas::Thing>),
    /// A space that went with everything in it.
    Wiped(Box<crate::unspace::Wiped>),
    /// Who a task was for, when and how often.
    Task { note: u64, block: u64, plan: crate::plan::Plan },
    /// A project that was made from an old one.
    Started(u64, Vec<u64>),
    /// A note that was saved as a template.
    Template(u64),
    /// People that came from a file.
    Met(Vec<u64>),
    /// A title over folders that was removed.
    Section(Folder),
    /// A space, its folders and those of Personal as they were, what was in it, and what was shown.
    Space { inner: crate::private::Inner, space: Space, folders: Vec<Folder>, notes: Vec<u64>, canvases: Vec<canvas::Was>, within: Within, scope: Scope },
}

impl Undo {
    pub fn notes(was: Vec<Head>) -> Undo {
        Undo::Notes { was, open: None, pins: None }
    }

    fn one(was: Head, open: bool) -> Undo {
        Undo::Notes { open: open.then_some(was.id), was: vec![was], pins: None }
    }
}

const TOAST_FOR: f64 = 5.0;

/// The colours a folder can have, chosen to read on every theme.
pub const COLORS: [(&str, &str); 8] = [("Red", "#d5483f"), ("Orange", "#c96a16"), ("Yellow", "#bd8a00"), ("Green", "#3f8f4f"),
    ("Teal", "#1f8a8f"), ("Blue", "#3b74d1"), ("Purple", "#7f5bd0"), ("Pink", "#c44a86")];

pub fn title(h: &Head) -> &str {
    let t = h.title.trim();
    if t.is_empty() { "Untitled" } else { t }
}

/// A note is in the space of its folder. When only one of the two was put back, the space counts.
fn one_space(h: &mut Head, folders: &[Folder]) {
    h.folder.take_if(|f| folders.iter().any(|x| x.id == *f && x.space != h.space));
}

impl App {
    // Reading.

    pub fn folder(&self, id: u64) -> Option<&Folder> {
        self.folders.iter().find(|f| f.id == id)
    }

    pub fn folder_name(&self, id: Option<u64>) -> &str {
        id.and_then(|id| self.folder(id)).map_or("Inbox", |f| f.name.as_str())
    }

    /// `id` and every folder it is in, the outermost first.
    pub fn path(&self, id: u64) -> Vec<u64> {
        let mut out = Vec::new();
        let mut at = Some(id);
        while let Some(f) = at.and_then(|i| self.folder(i)) {
            if out.contains(&f.id) {
                break;
            }
            out.push(f.id);
            at = f.parent;
        }
        out.reverse();
        out
    }

    pub fn has_children(&self, id: u64) -> bool {
        self.folders.iter().any(|f| f.parent == Some(id))
    }

    /// Folders as a tree reads from top to bottom, with their depth. Closed ones hide what is in them
    /// unless `all`.
    pub fn tree(&self, all: bool) -> Vec<(u64, usize)> {
        self.shown_spaces().into_iter().flat_map(|x| self.tree_in(x, all)).collect()
    }

    pub fn tree_in(&self, space: spaces::Id, all: bool) -> Vec<(u64, usize)> {
        let mut out = self.tree_of(space, all);
        if !all && self.sections.iter().any(|x| self.closed.contains(&x.id)) {
            // What is in a closed section can't be seen.
            let seen = self.lines(space);
            out.retain(|x| seen.contains(&crate::sections::Line::Folder(x.0, x.1)));
        }
        out
    }

    pub(crate) fn tree_of(&self, space: spaces::Id, all: bool) -> Vec<(u64, usize)> {
        fn walk(s: &App, space: spaces::Id, parent: Option<u64>, depth: usize, all: bool, out: &mut Vec<(u64, usize)>) {
            // Among the outermost are those that are private in this space. What is in one of them is in its own.
            for f in s.folders.iter().filter(|f| f.parent == parent && (f.space == space || parent.is_none() && s.around(f.space) == space)) {
                out.push((f.id, depth));
                if depth < 32 && (all || s.unfolded.contains(&f.id)) {
                    walk(s, f.space, Some(f.id), depth + 1, all, out);
                }
            }
        }
        let mut out = Vec::new();
        walk(self, space, None, 0, all, &mut out);
        out
    }

    /// `id` and all folders inside it.
    pub(crate) fn inside(&self, id: u64) -> HashSet<u64> {
        let mut out = HashSet::from([id]);
        loop {
            let more: Vec<u64> = self.folders.iter().filter(|f| !out.contains(&f.id) && f.parent.is_some_and(|p| out.contains(&p)))
                .map(|f| f.id).collect();
            if more.is_empty() {
                return out;
            }
            out.extend(more);
        }
    }

    /// The folders inside `id`, each before what is in it.
    fn below(&self, id: u64) -> Vec<u64> {
        let mut kids: HashMap<u64, Vec<u64>> = HashMap::new();
        for f in &self.folders { if let Some(p) = f.parent { kids.entry(p).or_default().push(f.id) } }
        let mut out = Vec::new();
        let mut next: Vec<u64> = kids.remove(&id).unwrap_or_default().into_iter().rev().collect();
        while let Some(f) = next.pop() {
            out.push(f);
            next.extend(kids.remove(&f).unwrap_or_default().into_iter().rev());
        }
        out
    }

    pub fn scope_name(&self) -> &str {
        match self.scope {
            Scope::Inbox => "Inbox",
            Scope::All => "All notes",
            Scope::Trash => "Trash",
            Scope::Folder(id) => self.folder_name(Some(id)),
            Scope::Tag(t) => t,
        }
    }

    /// Works the list out again. Call when notes, folders or the scope changed.
    pub fn relist(&mut self) {
        let set = match self.scope {
            Scope::Folder(id) => self.inside(id),
            _ => HashSet::new(),
        };
        let within = self.shown();
        self.in_inbox = self.notes.iter().filter(|h| within.has(h.space) && h.trashed.is_none() && h.folder.is_none() && !self.kept_by_people(h)).count();
        self.in_trash = self.notes.iter().filter(|h| within.has(h.space) && h.trashed.is_some()).count();
        self.tags = spaces::count_tags(self);
        let trash = self.scope == Scope::Trash;
        // Those are in their folder, and would be beside the notes they were saved from.
        let aside = self.left_out(None);
        let mut here: Vec<usize> = (0..self.notes.len()).filter(|&i| {
            let h = &self.notes[i];
            within.has(h.space) && h.trashed.is_some() == trash && match self.scope {
                Scope::Inbox => h.folder.is_none() && !self.kept_by_people(h),
                Scope::All => !aside.has(h),
                Scope::Trash => true,
                Scope::Folder(_) => h.folder.is_some_and(|f| set.contains(&f)),
                Scope::Tag(t) => !aside.has(h) && h.tags.iter().any(|x| x == t),
            }
        }).collect();
        if trash {
            here.sort_by_key(|&i| std::cmp::Reverse(self.notes[i].trashed));
        }
        // What is in the folder itself comes first, and then each folder in it with its own, in the order they have in the sidebar.
        let mut below: HashMap<u64, Vec<usize>> = HashMap::new();
        if let Scope::Folder(open) = self.scope {
            here.retain(|&i| match self.notes[i].folder { Some(f) if f != open => { below.entry(f).or_default().push(i); false } _ => true });
        }
        self.listed = here.len();
        self.rows.clear();
        let now = when::now();
        let (pinned, rest): (Vec<usize>, Vec<usize>) = here.into_iter().partition(|&i| self.notes[i].pinned && !trash);
        if let Scope::Folder(open) = self.scope {
            let all: Vec<Row> = self.canvases_of(open).map(|c| Row::Canvas(c.id)).collect();
            if !all.is_empty() { self.rows.push(Row::Head("Canvases")) }
            self.listed += all.len();
            self.rows.extend(all);
        }
        if !pinned.is_empty() {
            self.rows.push(Row::Head("Pinned"));
            self.rows.extend(pinned.into_iter().map(Row::Note));
        }
        let mut last = "";
        for i in rest {
            let h = &self.notes[i];
            let group = when::group(h.trashed.unwrap_or(h.edited), now, self.offset);
            if group != last {
                self.rows.push(Row::Head(group));
                last = group;
            }
            self.rows.push(Row::Note(i));
        }
        if let Scope::Folder(open) = self.scope {
            for f in self.below(open) {
                let mut all = below.remove(&f).unwrap_or_default();
                let drawn: Vec<Row> = self.canvases_of(f).map(|c| Row::Canvas(c.id)).collect();
                if all.is_empty() && drawn.is_empty() { continue }
                all.sort_by_key(|&i| !self.notes[i].pinned);
                self.rows.push(Row::Folder(f, all.len() + drawn.len()));
                self.rows.extend(drawn);
                self.rows.extend(all.into_iter().map(Row::Note));
            }
        }
        self.rows_version += 1;
        self.look_again();
    }

    // Going places.

    pub fn go(&mut self, scope: Scope) {
        let project = matches!(scope, Scope::Folder(id) if self.is_project(id) && self.apps.page != crate::apps::Page::Project(id));
        if project || !self.notes_page() { crate::way::leave(self, true, &mut Tx::default()) }
        let show = |s: &mut App| {
            s.step(Stop::List(scope));
            s.look_in(scope);
            if let Scope::Folder(id) = scope && s.is_project(id) {
                if s.phone.get() { s.ask_projects() } else { crate::project::show(s, id) }
            }
            s.show_one_of_these();
        };
        if project { crate::way::as_one(self, show) } else { crate::way::to_list(self, show) }
    }

    /// Beside a list is a note that is in it: the one that is open, or else the first. With one from somewhere else there, somebody would write
    /// into that, and couldn't tell what is in the folder they chose.
    fn show_one_of_these(&mut self) {
        if self.phone.get() || !self.notes_page() { return }
        let open = self.chosen();
        if open.is_none() || !self.rows.iter().any(|r| matches!(r, Row::Note(i) if Some(self.notes[*i].id) == open)) { self.show_first() }
    }

    /// Shows it in the list, wherever that is.
    pub(crate) fn look_in(&mut self, scope: Scope) {
        self.drawer = false;
        self.peek = None;
        self.apps.page = Page::Notes;
        if let Scope::Folder(id) = scope
            && let Some(space) = self.folder(id).map(|f| f.space)
        {
            self.reach(space);
        }
        if self.scope == scope {
            return;
        }
        self.scope = scope;
        self.picks = Default::default();
        if let Scope::Folder(id) = scope {
            // It opens, and so does everything around it, so that it can be seen in the tree.
            let path = self.path(id);
            let had = self.unfolded.len();
            self.unfolded.extend(path);
            if self.unfolded.len() != had {
                self.keep_unfolded();
            }
            self.open_section_of(id);
        }
        self.relist();
    }

    pub fn fold(&mut self, id: u64) {
        if !self.unfolded.remove(&id) {
            self.unfolded.insert(id);
        }
        self.keep_unfolded();
    }

    pub(crate) fn unfold(&mut self, id: u64) {
        if self.unfolded.insert(id) {
            self.keep_unfolded();
        }
    }

    fn keep_unfolded(&self) {
        let ids: Vec<String> = self.unfolded.iter().map(|id| format!("{id:x}")).collect();
        self.saver.write(Write::Setting("unfolded", ids.join(" ")));
    }

    /// Hides the sidebar, then the list too, then shows both.
    pub fn next_panels(&mut self) {
        // Beside an app there is only the sidebar.
        self.hide = if self.with_list() { (self.hide + 1) % 3 } else { usize::from(self.hide == 0) as _ };
        self.saver.write(Write::Setting("hide", self.hide.to_string()));
    }

    // Messages.

    pub fn say(&mut self, words: impl Into<String>, undo: Option<Undo>, tx: &mut Tx) {
        self.say_for(words, undo, TOAST_FOR, tx);
    }

    pub(crate) fn say_for(&mut self, words: impl Into<String>, undo: Option<Undo>, seconds: f64, tx: &mut Tx) {
        let until = self.now(tx) + seconds;
        let (words, undo) = if std::mem::take(&mut self.refused) { (crate::locks::SAYS.into(), None) } else { (words.into(), undo) };
        crate::back::put_by(self);
        let seen = undo.as_ref().and_then(|u| crate::back::look(self, u));
        if undo.is_some() { self.back.wrote = false }
        self.toast = Some(Toast { words, undo, until, seen });
        tx.wake_at(until);
    }

    pub fn undo_toast(&mut self, tx: &mut Tx) {
        match self.toast.take().and_then(|t| t.undo) {
            Some(Undo::Notes { was, open, pins }) => {
                // One that was ticked on the page of tasks isn't any more.
                for h in &was { self.apps.tasks.let_card_go(h.id); }
                let was: std::collections::HashMap<u64, Head> = was.into_iter().map(|mut h| {
                    self.still(&mut h.space, &mut h.folder);
                    (h.id, h)
                }).collect();
                self.place_many(|h| was.contains_key(&h.id), |h| {
                    // Everything but the words and when they were written.
                    let w = was[&h.id].clone();
                    *h = Head { title: std::mem::take(&mut h.title), preview: std::mem::take(&mut h.preview), edited: h.edited, ..w };
                });
                if let Some(p) = pins {
                    self.pins = p;
                    self.keep_pins();
                }
                self.relist();
                if let Some(id) = open {
                    self.show_note(id);
                }
            }
            Some(Undo::Folder { gone, folders, notes, canvases, scope, open }) => {
                // Those around others first, so that each finds the one it was in.
                let ids: HashSet<u64> = gone.iter().map(|f| f.id).collect();
                let mut left = gone;
                while !left.is_empty() {
                    let waits = |f: &Folder, left: &[Folder]| f.parent.is_some_and(|p| ids.contains(&p) && left.iter().any(|x| x.id == p));
                    let i = left.iter().position(|f| !waits(f, &left)).unwrap_or(0);
                    let mut folder = left.remove(i);
                    self.folders.retain(|f| f.id != folder.id);
                    self.still(&mut folder.space, &mut folder.parent);
                    self.folders.push(folder.clone());
                    self.saver.write(Write::Folder(folder));
                }
                self.sort_folders();
                for f in folders {
                    self.put_folder(f);
                }
                let was: std::collections::HashMap<u64, Head> = notes.into_iter().map(|mut h| {
                    self.still(&mut h.space, &mut h.folder);
                    (h.id, h)
                }).collect();
                self.place_many(|h| was.contains_key(&h.id), |h| {
                    let w = &was[&h.id];
                    if h.space == w.space { h.folder = w.folder }
                    h.trashed = w.trashed;
                });
                self.canvases_back(&canvases);
                self.scope = scope;
                self.relist();
                if let Some(id) = open {
                    self.show_note(id);
                }
            }
            Some(Undo::All(all)) => {
                for u in all.into_iter().rev() {
                    self.toast = Some(Toast { words: String::new(), undo: Some(u), until: 0.0, seen: None });
                    self.undo_toast(tx);
                }
            }
            Some(Undo::Going(open)) => {
                self.keep_going();
                if let Some(id) = open {
                    self.show_note(id);
                }
            }
            Some(Undo::Folders(was)) => {
                for f in was {
                    let went = self.folder(f.id).is_some_and(|x| x.space != f.space);
                    // Only its place: it may have a new name or colour since.
                    self.change_folder(f.id, |x| (x.space, x.parent, x.pos) = (f.space, f.parent, f.pos));
                    if went && self.folder(f.id).is_some_and(|x| x.space == f.space) {
                        self.put_in(f.id, f.space);
                    }
                }
                self.sort_folders();
                self.relist();
            }
            Some(Undo::Look(was)) => {
                for f in was { self.change_folder(f.id, |x| (x.name, x.color, x.project, x.due) = (f.name, f.color, f.project, f.due)) }
                self.sort_folders();
                self.look_again();
                self.relist();
            }
            Some(Undo::CanvasName(id, was)) => self.rename_canvas(id, &was),
            Some(Undo::SpaceName(id, was)) => self.rename_space(id, &was),
            Some(Undo::NewFolder(id)) => {
                if self.section(id).is_some() { self.remove_section(id, tx) } else { self.remove_folder(id, tx) }
                // Its own message offers to bring it back, which isn't what was asked for.
                self.toast = None;
            }
            Some(Undo::Added { note, block, words }) => crate::apps::tasks::take_out(self, note, block, &words, tx),
            Some(Undo::Ticks { note, was }) => crate::apps::tasks::ticks_back(self, note, &was, tx),
            Some(Undo::Canvases(was)) => {
                self.canvases_back(&was);
                self.relist();
            }
            Some(Undo::Space { inner, space, folders, notes, canvases, within, scope }) => {
                let id = Some(space.id);
                self.restore_space(space, inner, &folders, &notes, within, scope);
                self.canvases_back(&canvases.into_iter().map(|(c, _, f)| (c, id, f)).collect::<Vec<_>>());
            }
            Some(Undo::Wiped(w)) => self.unwipe(*w),
            Some(Undo::Task { note, block, plan }) => crate::apps::tasks::put_plan(self, note, block, plan, tx),
            Some(Undo::Started(id, drawn)) => {
                self.drop_canvases(&drawn);
                self.remove_folders(&[id], true, tx);
            }
            Some(Undo::Template(id)) => self.trash(id, tx),
            Some(Undo::Section(x)) => {
                self.restore_section(x);
                self.relist();
            }
            Some(Undo::Comment(c)) => crate::remarks::put(self, c),
            Some(Undo::Canvas(mut c, things)) => {
                self.still(&mut c.space, &mut c.folder);
                self.restore_canvas(c, things);
            }
            Some(Undo::App(id, was)) => {
                if was {
                    self.add_app(id);
                } else {
                    self.lose_app(id);
                    if self.in_app(id) {
                        self.visit(crate::apps::Page::Apps, tx);
                    }
                }
            }
            Some(u @ (Undo::Plug(_) | Undo::Own(_))) => crate::plug::view::undo(self, u),
            Some(Undo::Outside(c)) => crate::apps::calendar::outside::put_back(self, c),
            Some(Undo::Board { folder, columns, notes }) => {
                self.change_folder(folder, |f| f.columns = columns);
                let was: std::collections::HashMap<u64, Option<String>> = notes.into_iter().map(|h| (h.id, h.status)).collect();
                self.place_many(|h| was.contains_key(&h.id), |h| h.status = was[&h.id].clone());
                self.relist();
            }
            Some(Undo::Brought { notes, folders, canvases, spaces, before }) => crate::bring::view::take_back(self, &notes, &folders, &canvases, &spaces, *before, tx),
            Some(Undo::Keys(was)) => crate::shortcuts::put_back(self, was),
            Some(Undo::Agent(id)) => crate::agents::take_back(self, id),
            Some(Undo::Level { who, at, was }) => drop(self.set_level(&who, at, was)),
            Some(Undo::Connected(id)) => crate::agents::view::reconnect(self, &id, tx),
            Some(Undo::Met(ids)) => crate::who::unmeet(self, &ids, tx),
            Some(Undo::SendKey) => crate::dash::window::give(self, tx),
            Some(Undo::Restart) => crate::update::restart(self, tx),
            Some(Undo::Agents) => crate::agents::open(self, crate::agents::Tab::Who, tx),
            Some(Undo::Draft(w)) => crate::dash::window::back_again(self, w, tx),
            Some(Undo::Words) => {
                self.picked = None;
                self.doc.undo();
                editor::after(self, None, tx);
            }
            None => {}
        }
    }

    // Notes.

    /// Changes where a note is, not when it was edited.
    pub fn place(&mut self, id: u64, f: impl FnOnce(&mut Head)) -> Option<Head> {
        let was = self.place_quietly(id, f);
        self.relist();
        was
    }

    fn place_quietly(&mut self, id: u64, f: impl FnOnce(&mut Head)) -> Option<Head> {
        let open = self.open.as_ref().is_some_and(|h| h.id == id);
        if open {
            self.save_now();
        }
        let was = self.note(id)?.clone();
        let mut head = was.clone();
        f(&mut head);
        if head.times == was.times { head.times = was.times.after(was.date, head.date) }
        one_space(&mut head, &self.folders);
        if head.space != was.space && !self.has_space(head.space) { return None }
        if !self.may_edit(&was) || !self.may_edit(&head) || (was.space, was.folder) != (head.space, head.folder) && !self.may_take(&was) {
            self.refuse();
            return None;
        }
        *self.notes.iter_mut().find(|h| h.id == id)? = head.clone();
        self.redated(&was, &head);
        if open {
            self.open = Some(head.clone());
        }
        self.saver.save(Save { head, changes: Changes::default() });
        Some(was)
    }

    /// A note with another day lies there at once, wherever a month shows it.
    fn redated(&mut self, was: &Head, now: &Head) {
        let day = |h: &Head| h.date.and_then(|d| i32::try_from(d.day).ok());
        self.plugs.redated(crate::pieces::Mark::Note(now.id), day(was), day(now));
    }

    /// Changes many notes in one write, and gives them as they were. `relist` is left to the caller.
    pub(crate) fn place_many(&mut self, which: impl Fn(&Head) -> bool, f: impl Fn(&mut Head)) -> Vec<Head> {
        self.save_now();
        let (mut was, mut now) = (Vec::new(), Vec::new());
        for i in 0..self.notes.len() {
            let h = &self.notes[i];
            if !which(h) {
                continue;
            }
            let mut head = h.clone();
            f(&mut head);
            if head.times == h.times { head.times = h.times.after(h.date, head.date) }
            one_space(&mut head, &self.folders);
            if head.space != h.space && !self.has_space(head.space) { continue }
            if !self.may_edit(h) || !self.may_edit(&head) || (h.space, h.folder) != (head.space, head.folder) && !self.may_take(h) {
                self.refused = true;
                continue;
            }
            let old = std::mem::replace(&mut self.notes[i], head.clone());
            self.redated(&old, &head);
            was.push(old);
            now.push(Save { head, changes: Changes::default() });
        }
        if let Some(open) = &mut self.open
            && let Some(s) = now.iter().find(|s| s.head.id == open.id)
        {
            *open = s.head.clone();
        }
        if !now.is_empty() {
            self.saver.write(Write::Notes(now));
        }
        was
    }

    pub fn note(&self, id: u64) -> Option<&Head> {
        self.notes.iter().find(|h| h.id == id)
    }

    pub fn set_date(&mut self, id: u64, date: Option<Date>) {
        let was = self.place(id, |h| h.date = date);
        crate::back::note(self, was, "Changed a date");
    }

    /// The columns of a folder's board: its own, or those of the folder around it.
    pub fn columns(&self, folder: Option<u64>) -> &[Column] {
        let path = folder.map(|f| self.path(f)).unwrap_or_default();
        path.iter().rev().find_map(|f| self.folder(*f)?.columns.as_deref()).unwrap_or(stage::usual())
    }

    /// The column a note is in. A status from another board stands for the column at the same stage in this one.
    pub fn column(&self, h: &Head) -> Option<&Column> {
        let id = h.status.as_deref()?;
        let all = self.columns(h.folder);
        all.iter().find(|c| c.id == id).or_else(|| {
            let stage = self.folders.iter().filter_map(|f| f.columns.as_deref()).chain([stage::usual()]).flatten()
                .find(|c| c.id == id).map_or(Stage::Backlog, |c| c.stage);
            all.iter().find(|c| c.stage == stage)
        }).or(all.first())
    }

    #[doc(hidden)]
    pub fn place_for_test(&mut self, id: u64, status: &str) {
        self.place(id, |h| h.status = Some(status.into()));
    }

    pub fn set_status(&mut self, id: u64, status: Option<String>, tx: &mut Tx) {
        let place = status.as_ref().map(|c| kanban::last_place(self, self.note(id).and_then(|h| h.folder), c));
        let was = self.place(id, |h| (h.status, h.place) = (status, place.unwrap_or(h.place)));
        let words = match self.note(id).and_then(|h| self.column(h)) {
            Some(c) => format!("Moved to {}", c.name),
            None => "Removed from the board".into(),
        };
        self.say(words, was.map(|w| Undo::notes(vec![w])), tx);
    }

    pub fn pin(&mut self, id: u64) {
        let was = self.place(id, |h| h.pinned = !h.pinned);
        let words = if was.as_ref().is_some_and(|w| w.pinned) { "Unpinned" } else { "Pinned to the top" };
        crate::back::note(self, was, words);
    }

    /// To a folder, or to the Inbox of the space it is in.
    pub fn move_note(&mut self, id: u64, to: Option<u64>, tx: &mut Tx) {
        let space = to.and_then(|f| self.folder(f)).map_or_else(|| self.around(self.note(id).and_then(|h| h.space)), |f| f.space);
        self.move_note_to(id, space, to, tx);
    }

    /// To a folder of `space`, or to its Inbox.
    pub fn move_note_to(&mut self, id: u64, space: spaces::Id, to: Option<u64>, tx: &mut Tx) {
        if self.lost_space(space, tx) { return }
        // The Inbox is that of the space around a private folder.
        let space = if to.is_none() { self.around(space) } else { space };
        let open = self.chosen() == Some(id);
        let Some(h) = self.notes.iter().find(|h| h.id == id) else { return };
        if h.folder == to && h.space == space && h.trashed.is_none() {
            return;
        }
        let from = h.space;
        let words = match self.around(from) == self.around(space) {
            true => format!("Moved to {}", self.folder_name(to)),
            false => format!("Moved to {} in {}", self.folder_name(to), self.space_name(space)),
        };
        let words = match self.seen_now(from, space) { Some(x) => format!("{words}. {x}"), None => words };
        let was = self.place(id, |h| (h.folder, h.space, h.trashed) = (to, space, None));
        self.say(words, was.map(|w| Undo::one(w, open)), tx);
    }

    pub fn trash(&mut self, id: u64, tx: &mut Tx) {
        let open = self.chosen() == Some(id);
        let notes: Vec<u64> = self.rows.iter().filter_map(|r| match r {
            Row::Note(i) => Some(self.notes[*i].id),
            Row::Head(_) | Row::Folder(..) | Row::Canvas(_) => None,
        }).collect();
        let at = notes.iter().position(|n| *n == id);
        let next = at.and_then(|i| notes.get(i + 1).or_else(|| i.checked_sub(1).and_then(|b| notes.get(b)))).copied();
        let was = self.trash_now(id);
        if open && was.is_some() {
            match next {
                Some(n) => self.show_note(n),
                None => self.close_note(),
            }
        }
        self.say("Moved to Trash", was.map(|w| Undo::one(w, open)), tx);
    }

    /// The same for many, with nothing said. Gives them as they were, and the one that was open.
    pub(crate) fn trash_many(&mut self, ids: &[u64]) -> (Vec<Head>, Option<u64>) {
        let open = self.chosen();
        let was = self.place_many(|h| ids.contains(&h.id) && h.trashed.is_none(), |h| h.trashed = Some(when::now()));
        self.relist();
        let open = open.filter(|id| was.iter().any(|h| h.id == *id));
        if open.is_some() { self.show_first() }
        (was, open)
    }

    /// The first note of the list, when the one that was open is gone.
    pub(crate) fn show_first(&mut self) {
        match self.rows.iter().find_map(|r| if let Row::Note(i) = r { Some(self.notes[*i].id) } else { None }) {
            Some(n) => self.show_note(n),
            None => self.close_note(),
        }
    }

    /// Only the move, with nothing said and nothing else opened.
    pub fn trash_now(&mut self, id: u64) -> Option<Head> {
        self.place(id, |h| h.trashed = Some(when::now()))
    }

    /// Out of the Trash, to the folder it was in, or the Inbox when that is gone.
    pub fn put_back(&mut self, id: u64, tx: &mut Tx) {
        let Some((folder, space)) = self.notes.iter().find(|h| h.id == id).map(|h| (h.folder.filter(|f| self.folder(*f).is_some()), h.space)) else { return };
        let folder = folder.or_else(|| self.home_in(space));
        let was = self.place(id, |h| (h.trashed, h.folder) = (None, folder));
        self.say(format!("Put back in {}", self.folder_name(folder)), was.map(|w| Undo::one(w, false)), tx);
    }

    pub(crate) fn close_note(&mut self) {
        self.save_now();
        self.lose_note();
    }

    /// Closes the note without writing it, because it isn't there any more.
    pub(crate) fn lose_note(&mut self) {
        self.peek = None;
        self.unsaved = None;
        self.step_off(None);
        self.open = None;
        self.doc = Doc::empty();
        self.closed_note();
    }

    // Folders.

    /// One that nothing is in.
    pub(crate) fn drop_empty_folder(&mut self, id: u64) {
        self.folders.retain(|f| f.id != id);
        self.saver.write(Write::DropFolder(id));
        if self.scope == Scope::Folder(id) {
            self.scope = Scope::All;
        }
    }

    pub fn put_folder(&mut self, mut f: Folder) {
        self.still(&mut f.space, &mut f.parent);
        if self.folder(f.id).or(self.section(f.id)).is_some_and(|old| !self.may_change_folder(old) || self.allowed(f.id, f.space, f.parent) != Level::Edit || (old.space, old.parent) != (f.space, f.parent) && !self.may_take_folder(old)) {
            return self.refuse();
        }
        let all = if f.section { &mut self.sections } else { &mut self.folders };
        if let Some(old) = all.iter_mut().find(|x| x.id == f.id) {
            *old = f.clone();
            self.saver.write(Write::Folder(f));
        }
    }

    /// What is put back may have been in a place that somebody else removed since.
    fn still(&self, space: &mut spaces::Id, folder: &mut Option<u64>) {
        if !self.has_space(*space) { *space = None }
        folder.take_if(|x| self.folder(*x).is_none_or(|f| f.space != *space));
    }

    pub(crate) fn sort_folders(&mut self) {
        for all in [&mut self.folders, &mut self.sections] {
            all.sort_by(|a, b| a.pos.total_cmp(&b.pos).then(a.id.cmp(&b.id)));
        }
    }

    #[doc(hidden)]
    pub fn sort_for_test(&mut self) {
        self.sort_folders();
    }

    /// In `parent`, or in the space that is shown.
    pub fn add_folder(&mut self, name: &str, parent: Option<u64>) -> u64 {
        self.add_folder_to(name, parent, self.home())
    }

    /// `space` is for a folder that is not in another one.
    pub fn add_folder_to(&mut self, name: &str, parent: Option<u64>, space: spaces::Id) -> u64 {
        self.add_folder_as(new_id(), name, parent, space)
    }

    pub(crate) fn add_folder_as(&mut self, id: u64, name: &str, parent: Option<u64>, space: spaces::Id) -> u64 {
        let space = parent.and_then(|p| self.folder(p)).map_or(space, |p| p.space);
        let (parent, space) = if self.may_add(space, parent) { (parent, space) } else { (None, None) };
        let pos = self.folders.last().map_or(1.0, |f| f.pos + 1.0);
        let f = Folder { id, name: name.trim().into(), space, parent, pos, color: None, columns: None, section: false, project: None, due: None, templates: false };
        self.saver.write(Write::Folder(f.clone()));
        self.folders.push(f);
        if parent.is_none() && self.sections.iter().any(|x| x.space == space) {
            // In no section, and not in the last one because it is new.
            let after = self.end_of(space, None, &[id]);
            self.settle(id, space, None, after);
            self.sort_folders();
        }
        if let Some(p) = parent {
            self.unfold(p);
        }
        id
    }

    pub fn change_folder(&mut self, id: u64, f: impl FnOnce(&mut Folder)) {
        if let Some(mut x) = self.folder(id).or(self.section(id)).cloned() {
            f(&mut x);
            self.put_folder(x);
        }
    }

    /// Two folders can each go into the other one on two devices. What the server says about `came` stays, and the other one is taken out,
    /// or nobody would find either of them.
    pub(crate) fn open_loops(&mut self, came: &HashSet<u64>) {
        loop {
            let up: std::collections::HashMap<u64, u64> = self.folders.iter().filter_map(|f| Some((f.id, f.parent?))).collect();
            let around = |id: u64| std::iter::successors(up.get(&id).copied(), |p| up.get(p).copied()).take(up.len()).any(|p| p == id);
            let all: Vec<u64> = up.keys().copied().filter(|id| around(*id)).collect();
            let Some(id) = all.iter().filter(|id| !came.contains(id)).min().or(all.iter().min()).copied() else { return };
            self.change_folder(id, |f| f.parent = None);
            if self.folder(id).is_some_and(|f| f.parent.is_some()) { return }
        }
    }

    /// The folder goes. What was in it moves up to the folder around it, or to the Inbox.
    pub fn remove_folder(&mut self, id: u64, tx: &mut Tx) {
        self.remove_folders(&[id], false, tx);
    }

    /// Nothing is in it: no note, also none in the Trash, no folder and no canvas.
    pub fn is_empty_folder(&self, f: &Folder) -> bool {
        if f.section { return self.in_section(f.space, Some(f.id)).is_empty() }
        self.notes.iter().all(|h| h.folder != Some(f.id)) && self.folders.iter().all(|x| x.parent != Some(f.id)) && self.apps.canvas.all.iter().all(|c| c.folder != Some(f.id))
    }

    /// Those of `ids` that are not inside another of them, as the sidebar shows them.
    pub(crate) fn outermost(&self, ids: &[u64]) -> Vec<u64> {
        self.folders_in_order().into_iter().filter(|id| ids.contains(id) && !self.path(*id).iter().any(|p| p != id && ids.contains(p))).collect()
    }

    fn folders_in_order(&self) -> Vec<u64> {
        self.all_spaces().collect::<Vec<_>>().into_iter().flat_map(|x| self.tree_in(x, true)).map(|x| x.0).collect()
    }

    /// The folders go. With `whole` everything inside them goes too, and the notes are in the Trash. Without it that
    /// moves up to the folder around them, or to the Inbox.
    pub fn remove_folders(&mut self, ids: &[u64], whole: bool, tx: &mut Tx) {
        let ids: Vec<u64> = if whole { self.outermost(ids) } else { ids.iter().copied().filter(|id| self.folder(*id).is_some()).collect() };
        // Without its folder, what is in a private one would lie around where somebody could take it for what everybody sees.
        if !whole && ids.iter().any(|id| self.folder(*id).is_some_and(|f| self.is_private_folder(f))) {
            return self.say("This folder is private. Open it to everybody first, then remove it", None, tx);
        }
        let going: HashSet<u64> = if whole { ids.iter().flat_map(|id| self.inside(*id)).collect() } else { ids.iter().copied().collect() };
        let gone: Vec<Folder> = self.folders.iter().filter(|f| going.contains(&f.id)).cloned().collect();
        if gone.is_empty() { return }
        // The nearest folder around each that stays.
        let up: std::collections::HashMap<u64, Option<u64>> = gone.iter().map(|f| (f.id, self.path(f.id).into_iter().rev().find(|p| !going.contains(p)))).collect();
        let drawn: Vec<u64> = self.apps.canvas.all.iter().filter(|c| c.folder.is_some_and(|f| going.contains(&f))).map(|c| c.id).collect();
        // There is no Trash for canvases, so they stay. Out of a private folder everybody would see them.
        if whole && gone.iter().any(|f| self.is_private_folder(f)) && !drawn.is_empty() {
            return self.say(if drawn.len() == 1 { "There is a canvas in this folder. Move it out or delete it first" } else { "There are canvases in this folder. Move them out or delete them first" }, None, tx);
        }
        let may = drawn.iter().all(|c| self.may_draw(*c)) && gone.iter().all(|f| self.may_take_folder(f) && self.may_add(f.space, up[&f.id]))
            && self.notes.iter().filter(|h| h.folder.is_some_and(|f| going.contains(&f))).all(|h| self.may_edit(h));
        if !may {
            return self.refuse();
        }
        let folders: Vec<Folder> = self.folders.iter().filter(|f| !going.contains(&f.id) && f.parent.is_some_and(|p| going.contains(&p))).cloned().collect();
        for f in &folders {
            let parent = f.parent.and_then(|p| up[&p]);
            // Out of every folder it takes the place of the one it was in, so that it stays in the same section.
            let pos = if parent.is_none() { self.room_of(f, &folders) } else { f.pos };
            self.put_folder(Folder { parent, pos, ..f.clone() });
        }
        let (now, scope) = (when::now(), self.scope);
        let notes = self.place_many(|h| h.folder.is_some_and(|f| going.contains(&f)), |h| {
            h.folder = h.folder.and_then(|f| up[&f]);
            if whole && h.trashed.is_none() { h.trashed = Some(now) }
        });
        let canvases = self.canvases_were(&drawn);
        for (c, _, f) in &canvases { self.put_canvas_at(&[*c], f.and_then(|f| up[&f])) }
        self.folders.retain(|f| !going.contains(&f.id));
        for f in &gone {
            self.saver.write(Write::DropFolder(f.id));
        }
        self.picks.ids.retain(|id| !going.contains(id));
        if let Scope::Folder(f) = scope && let Some(to) = up.get(&f) {
            self.scope = to.map_or(Scope::All, Scope::Folder);
        }
        self.relist();
        // The one on the page, or the one that is about to be there.
        let open = self.chosen().filter(|id| whole && notes.iter().any(|h| h.id == *id && h.trashed.is_none()));
        if open.is_some() { self.show_first() }
        let n = notes.iter().filter(|h| h.trashed.is_none()).count();
        let what = if let [one] = ids[..] { gone.iter().find(|f| f.id == one).map(|f| f.name.clone()).unwrap_or_default() } else { format!("{} folders", ids.len()) };
        let to: HashSet<Option<u64>> = notes.iter().map(|h| h.folder.and_then(|f| up[&f])).collect();
        let to = if to.len() == 1 { format!("to {}", self.folder_name(to.into_iter().next().flatten())) } else { "one level up".into() };
        let words = match (n, whole) {
            (0, true) => format!("{what} deleted"),
            (0, false) => format!("{what} removed"),
            (n, true) => format!("{what} deleted. {} {} in Trash", crate::tags::many(n), if n == 1 { "is" } else { "are" }),
            (n, false) => format!("{what} removed. {} moved {to}", crate::tags::many(n)),
        };
        let words = match canvases.len() {
            0 => words,
            1 => format!("{words}. Its canvas is still in Canvas"),
            _ => format!("{words}. Its canvases are still in Canvas"),
        };
        self.say(words, Some(Undo::Folder { gone, folders, notes, canvases, scope, open }), tx);
    }

    /// A place for `f`, one of `all` that come out of a folder that goes, between that and what is after it.
    fn room_of(&self, f: &Folder, all: &[Folder]) -> f64 {
        let top = |f: &Folder| self.path(f.id).first().copied();
        let from = top(f);
        let tops = self.tops(self.around(f.space));
        let Some(i) = tops.iter().position(|x| Some(x.id) == from) else { return f.pos };
        let (lo, hi) = (tops[i].pos, tops.get(i + 1).map_or(tops[i].pos + 1.0, |x| x.pos));
        // As they were from top to bottom.
        let order = self.tree_of(self.around(f.space), true);
        let at = |f: &Folder| order.iter().position(|x| x.0 == f.id);
        let (n, before) = all.iter().filter(|x| top(x) == from).fold((0, 0), |(n, b), x| (n + 1, b + usize::from(at(x) < at(f))));
        lo + (hi - lo) * before as f64 / n as f64
    }

    /// Places a note can go that answer `word`, best first. Without a word they are in order, `first` before the
    /// other spaces.
    pub fn places(&self, word: &str, first: spaces::Id) -> Vec<Place> {
        let first = self.around(first);
        let spaces = std::iter::once(first).chain(self.all_spaces().filter(|x| *x != first));
        let all = spaces.flat_map(|space| std::iter::once(Place { space, folder: None, depth: 0 })
            .chain(self.tree_in(space, true).into_iter().map(move |(id, depth)| Place { space: self.folder(id).map_or(space, |f| f.space), folder: Some(id), depth }))).filter(|p| self.may_add(p.space, p.folder));
        let terms = words::terms(word);
        if terms.is_empty() {
            return all.collect();
        }
        let mut out: Vec<(u32, Place)> = all.filter_map(|p| {
            let name = self.folder_name(p.folder);
            // The name of the space finds what is in it too.
            let space = if self.spaces.is_empty() { "" } else { self.space_name(p.space) };
            let has = |s: &str, t: &String| !words::find(s, std::slice::from_ref(t)).is_empty();
            terms.iter().all(|t| has(name, t) || has(space, t)).then(|| (words::score(name, &terms), Place { depth: 0, ..p }))
        }).collect();
        out.sort_by_key(|x| std::cmp::Reverse(x.0));
        out.into_iter().map(|x| x.1).collect()
    }
}
