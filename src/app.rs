//! The app's state: the list of notes, the open one, and saving it.

use std::path::Path;
use std::sync::mpsc::Receiver;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use rune::{AppSpec, ClipboardContent, CloseResponse, Color, Cx, El, TextEdit, Tx, Waker, col, el, row};

use crate::apps::{self, Apps, Page};
use crate::edges::{self, Widths};
use crate::doc::{Data, Doc, Kind, Pos, new_id};
use crate::find::Find;
use crate::library::{Row, Scope, Toast};
use crate::over::Over;
use crate::phone::Stop;
use crate::popup::Menu;
use crate::prefs::Prefs;
use crate::private::Shown;
use crate::spaces::{Space, Within};
use crate::store::{Answer, Folder, Head, Save, Saver, Sqlite, Store, Write};
use crate::format::Slash;
use crate::theme::{self, Theme};
use crate::themes::Palette;
use crate::{actions, agents, beside, bring, carry, drag, editor, export, files, find, format, list, over, past, pictures, popup, public, quick, remarks, seek, shelf, side, sync, trash, update, walk, web, when};

/// Written this long after the last keystroke, and at least this often while typing goes on.
pub const SAVE_AFTER: f64 = 0.3;
pub const SAVE_WITHIN: f64 = 1.0;
/// So many seconds without a letter or a click are a pause.
const PAUSE: f64 = 2.0;

/// The field for a link's address.
pub struct LinkBar {
    pub edit: TextEdit,
    /// Where it hangs from, in window points: the caret's left and bottom.
    pub at: [f32; 2],
    pub had_link: bool,
    /// The note it leads to. It is then opened or removed here, not written.
    pub note: Option<u64>,
    /// Or somebody with an account, by their number.
    pub mate: Option<i64>,
}

/// How far the page of a note has moved under the bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Under {
    #[default]
    Nothing,
    /// Some of the space at the top.
    Some,
    /// The title, which the bar shows then.
    Title,
}

pub struct App {
    /// Every note, the last edited first.
    pub notes: Vec<Head>,
    pub folders: Vec<Folder>,
    /// The spaces beside Personal.
    pub spaces: Vec<Space>,
    /// Private folders, each a space of its own in one of those.
    pub private: Vec<Space>,
    /// Those with nothing in them that this device asked our server to take away.
    pub(crate) tidied: HashSet<u64>,
    /// Private folders that this device saw something in, and since when there is nothing in them.
    pub(crate) filled: HashMap<u64, Option<f64>>,
    /// The one that is shown, or all of them.
    pub within: Within,
    /// What the list showed in each when it was left.
    pub kept_scopes: HashMap<Within, Scope>,
    pub scope: Scope,
    /// The list as shown, made by `relist`.
    pub rows: Vec<Row>,
    pub rows_version: u64,
    pub listed: usize,
    /// The open folder shows all the folders in it, also when they are many.
    pub all_inside: Option<u64>,
    pub in_inbox: usize,
    pub in_trash: usize,
    /// Every tag and how many notes have it, the last used first.
    pub tags: Vec<(String, usize)>,
    /// Tags that stay in the sidebar.
    pub pins: Vec<String>,
    /// Set on a copy that somebody installed and opened, never in tests and pictures.
    pub installed: bool,
    pub remind: crate::remind::Remind,
    pub sizes: crate::sizes::Sizes,
    /// Nothing was written here yet, so the window says hello.
    pub welcome: bool,
    pub archie: crate::archie::Archie,
    pub bringing: Option<bring::Bringing>,
    pub exporting: Option<export::Exporting>,
    pub updates: Option<update::Updates>,
    pub count: crate::count::Count,
    pub tell: crate::tell::Tell,
    pub safe: crate::safe::Doing,
    /// When the window goes, once somebody has closed it.
    closing: Option<f64>,
    /// Folders whose folders are shown.
    pub unfolded: HashSet<u64>,
    /// Titles over folders, and those whose folders are hidden.
    pub sections: Vec<crate::store::Folder>,
    pub closed: HashSet<u64>,
    /// Folders that are chosen together.
    pub picks: crate::picks::Picks,
    /// What imports from before brought.
    pub brought: bring::again::Brought,
    /// 1 hides the sidebar, 2 the list too.
    pub hide: u8,
    pub widths: Widths,
    /// As they were last drawn, when the window had no room for more.
    pub shown_widths: Cell<Widths>,
    /// The keys of everything the app can do.
    pub keys: crate::keys::Keys,
    /// Keys that wait for the next one, as G does.
    pub seq: Option<actions::Seq>,
    /// Letters on everything that can be pressed.
    pub letters_on: Option<crate::walk::Letters>,
    /// The button that gets Return as soon as it has the keyboard.
    pub press_next: Option<String>,
    /// Somebody left the text with Escape, so closing a menu doesn't put them back in it.
    pub left: bool,
    pub vim: crate::vim::Vim,
    /// The size of the window, and whether the sidebar is in it, as last drawn.
    pub window: Cell<(f32, f32)>,
    pub side_shown: Cell<bool>,
    /// Where the three buttons end that a Mac draws over the window. Nothing in full screen and on other systems.
    pub lights: Cell<f32>,
    /// The window is a phone, what that takes at its edges, and how somebody came to where they are.
    pub phone: Cell<bool>,
    pub room: Cell<crate::phone::Room>,
    pub trail: crate::phone::Trail,
    /// Where somebody was before, and where to again.
    pub way: crate::way::Way,
    /// How far a finger has pulled a sheet down.
    pub sheet: f32,
    /// Where the page of an app was, to come back to.
    pub app_at: [f32; 2],
    /// The edge being dragged, which is that of the list or of the sidebar, and how wide it was.
    pub pulling: Option<(bool, f32)>,
    /// The sidebar over the list, in a window too narrow for both.
    pub drawer: bool,
    /// Letters typed since the mouse moved. After a few of them everything but the page fades.
    pub letters: u32,
    pub menu: Option<Menu>,
    pub over: Option<Over>,
    /// What is beside the sidebar, and the apps somebody has.
    pub apps: Apps,
    pub agents: agents::Agents,
    /// Being signed in, and everything that comes from other devices and people.
    pub sync: sync::Sync,
    /// Whether the window has the keyboard, as last drawn.
    pub focused: Cell<bool>,
    pub toast: Option<Toast>,
    /// What can be undone after its message is gone.
    pub back: crate::back::Back,
    /// When it last looked, for `now`.
    pub(crate) looked: f64,
    /// Somebody tried to change what they may only read.
    pub(crate) refused: bool,
    pub find: Option<Find>,
    pub quick: quick::Quick,
    /// Searches made so far.
    pub finds: u64,
    /// Where a dragged note would go.
    pub drop_on: Option<Scope>,
    /// Or the space whose name it is over.
    pub drop_space: Option<crate::spaces::Id>,
    /// The day a task would go to, or none.
    pub drop_day: Option<Option<i32>>,
    /// Notes deleted forever, on the disk until `going_at`.
    pub going: Vec<Head>,
    pub going_at: f64,
    /// Where a dragged folder would go between the others.
    pub gap: Option<shelf::Gap>,
    /// A closed folder something is held over, and when it opens.
    pub lingers: Option<(u64, f64)>,
    pub open: Option<Head>,
    pub doc: Doc,
    /// Notes that link to the open one.
    pub mentioned: Vec<u64>,
    /// The mouse is over a link to a note in this block.
    pub on_link: Option<u64>,
    /// The picture that is picked, by its block. It has the keyboard then, and no words do.
    pub picked: Option<u64>,
    /// Reads and shrinks pictures. There from the moment there is a window.
    pub images: pictures::Kept,
    /// How wide the page is, as of the last picture of the window.
    pub pane: Cell<f32>,
    /// The block that files being dragged over the page would go below, and whether they still are: leaving is
    /// said before dropping.
    pub dropping: Option<(u64, bool)>,
    /// The words of the code blocks shown, and where their colours are.
    pub code: RefCell<HashMap<u64, (String, Vec<(std::ops::Range<usize>, crate::code::Part)>)>>,
    /// Older versions, while they are looked at.
    pub past: Option<past::Past>,
    /// The note, while a copy of it is read as a web page.
    pub web: Option<Doc>,
    /// How far the page has moved under its bar.
    pub under: Under,
    /// A note over the page of an app.
    pub peek: Option<crate::peek::Peek>,
    /// Of an event that comes back: the day on which the time begins that is looked at.
    pub time: Option<(u64, i64)>,
    /// The same in points, to come back to.
    pub page_y: f32,
    /// The list has moved under its heading.
    pub list_under: bool,
    /// Finding words in this note.
    pub seek: Option<seek::Seek>,
    /// Where files from notes go to be opened by other apps. Emptied when Sandstone starts.
    pub opened: std::path::PathBuf,
    /// What is being dragged inside the window.
    pub hand: Option<drag::Hand>,
    /// A part of the note being moved, and the edges of the blocks near the pointer.
    pub carry: Option<carry::Carry>,
    pub edges: Vec<(f32, usize)>,
    /// A file on its way to another app or folder.
    pub handing: Option<std::sync::mpsc::Receiver<files::Done>>,
    /// A picture on its way to the clipboard.
    pub copying: Option<Receiver<ClipboardContent>>,
    pub saver: Saver,
    pub offset: i64,
    pub seen: crate::clock::Seen,
    pub prefs: Prefs,
    /// As they were last written.
    kept_prefs: Prefs,
    /// The theme for light and the one for dark, worked out once.
    themes: [Theme; 2],
    /// Whether the computer is dark, as of the last picture.
    pub system_dark: Cell<bool>,
    pub trouble: Option<String>,
    pub link: Option<LinkBar>,
    pub slash: Option<Slash>,
    /// The task that is being typed, which may say who and when.
    pub hears: crate::planned::Hears,
    pub who: crate::who::Who,
    /// Where the format bar or the `/` menu hangs from, in window points.
    pub hang: Option<[f32; 4]>,
    /// That place has to be asked for in the next frame.
    pub hang_stale: bool,
    /// The notes that anybody with the link can read.
    pub public: public::Public,
    /// The comments on what is open, and the thread that is.
    /// What others did since somebody looked.
    pub news: crate::news::News,
    /// Dashboards in notes, and what they get their numbers from.
    pub dash: crate::dash::feed::Dash,
    pub plugs: crate::plug::Plugs,
    pub remarks: remarks::Remarks,
    /// Others who have the same open.
    pub beside: beside::Beside,
    /// Where the mouse went down in the text, while it is held.
    pub press: Option<Pos>,
    /// The column Up and Down keep to while they cross blocks.
    pub goal: Option<f32>,
    /// When the oldest unsaved change was made, and the newest.
    pub(crate) unsaved: Option<(f64, f64)>,
    /// When something was last written in a note.
    pub(crate) wrote: Option<std::time::Instant>,
    /// A note asked for but not read yet.
    pub(crate) loading: Option<u64>,
}

fn themes(p: &Prefs) -> [Theme; 2] {
    [false, true].map(|dark| Theme::new(&p.chosen(dark), p.look))
}

impl App {
    pub fn new(store: Box<dyn Store>) -> App {
        App::begin(store, false)
    }

    fn begin(mut store: Box<dyn Store>, client: bool) -> App {
        let (mut notes, trouble) = match store.list() {
            Ok(n) => (n, None),
            Err(e) => (Vec::new(), Some(format!("Your notes could not be read: {e}"))),
        };
        let now = when::now();
        // Only its person removes something for good, on a device of theirs.
        if !client {
            notes.retain(|h| !trash::old(h, now) || store.delete(h.id).is_err());
        }
        let (sections, folders): (Vec<_>, Vec<_>) = store.folders().unwrap_or_default().into_iter().partition(|f| f.section);
        let (private, spaces): (Vec<Space>, Vec<Space>) = store.spaces().unwrap_or_default().into_iter().partition(|x| x.within.is_some());
        let within = Within::read(&store.setting("space").ok().flatten().unwrap_or_default());
        let within = if spaces.is_empty() || matches!(within, Within::Only(Some(id)) if spaces.iter().all(|x| x.id != id)) { Within::All } else { within };
        let hide = store.setting("hide").ok().flatten().and_then(|h| h.parse().ok()).unwrap_or(0).min(2);
        let widths = Widths::read(&store.setting("widths").ok().flatten().unwrap_or_default());
        let keys = crate::keys::Keys::read(&store.setting("keys").ok().flatten().unwrap_or_default());
        let brought = bring::again::Brought::read(&store.setting("brought").ok().flatten().unwrap_or_default());
        let mut ids = |key: &str| -> HashSet<u64> {
            store.setting(key).ok().flatten().unwrap_or_default().split(' ').filter_map(|id| u64::from_str_radix(id, 16).ok()).collect()
        };
        let (unfolded, closed) = (ids("unfolded"), ids("closed"));
        let pins = store.setting("pinned-tags").ok().flatten().unwrap_or_default().split_whitespace().map(str::to_owned).collect();
        let sizes = crate::sizes::Sizes::read(&store.setting("sizes").ok().flatten().unwrap_or_default());
        let remind = crate::remind::Remind::read(store.setting("remind").ok().flatten().as_deref());
        let prefs = store.setting("prefs").ok().flatten().map(|p| Prefs::read(&p)).unwrap_or_default();
        // The first note is read here, before there is a window to hold up.
        let shown = Shown::of(within, &private);
        let first = notes.iter().find(|h| h.trashed.is_none() && shown.has(h.space)).cloned().and_then(|h| store.load(h.id).ok().map(|rows| (h, Doc::load(rows))));
        let mentioned = first.as_ref().and_then(|f| store.mentions(f.0.id).ok()).unwrap_or_default();
        let kept = |k: &str, store: &mut Box<dyn Store>| store.setting(k).ok().flatten();
        let mut apps = Apps::read(kept("apps", &mut store), &kept("app-folders", &mut store).unwrap_or_default());
        apps.canvas.all = store.canvases().unwrap_or_default();
        let agents = kept("agents", &mut store);
        let since = kept("since", &mut store).and_then(|s| s.parse().ok());
        let did = store.dids(now - agents::KEPT).unwrap_or_default();
        let sync = sync::Sync::read(&mut *store);
        let news = crate::news::read(&mut *store);
        if let Some(off) = kept("calendar-off", &mut store).filter(|x| !x.is_empty()) {
            // Before Calendar was made with the kit, what it hides was a setting.
            let there: HashSet<String> = store.own().unwrap_or_default().into_iter().filter(|o| o.plugin == crate::apps::calendar::APP).map(|o| o.key).collect();
            let new = crate::apps::calendar::hidden_before(&off, now * 1000).into_iter().filter(|o| !there.contains(&o.key));
            if new.map(|o| store.put_own(&o)).collect::<Result<Vec<_>, _>>().is_ok() { let _ = store.put_setting("calendar-off", ""); }
        }
        let plugs = crate::plug::Plugs::new(store.plugins().unwrap_or_default(), store.own().unwrap_or_default(), kept("plugins-list", &mut store));
        let count = crate::count::read(kept("count", &mut store), kept("counted", &mut store), kept("used", &mut store));
        let tell = crate::tell::read(kept("feedback", &mut store));
        let saver = Saver::new(store);
        let mut app = App {
            notes,
            folders,
            spaces,
            private,
            tidied: HashSet::new(),
            filled: HashMap::new(),
            within,
            kept_scopes: HashMap::new(),
            scope: Scope::All,
            rows: Vec::new(),
            rows_version: 0,
            listed: 0,
            all_inside: None,
            in_inbox: 0,
            in_trash: 0,
            tags: Vec::new(),
            pins,
            installed: false,
            remind,
            sizes,
            welcome: true,
            archie: Default::default(),
            bringing: None,
            exporting: None,
            updates: None,
            count,
            tell,
            safe: crate::safe::Doing::default(),
            closing: None,
            unfolded,
            sections,
            closed,
            picks: crate::picks::Picks::default(),
            brought,
            hide,
            widths,
            shown_widths: Cell::new(widths),
            pulling: None,
            keys,
            seq: None,
            letters_on: None,
            press_next: None,
            left: false,
            vim: Default::default(),
            window: Cell::new((1120.0, 820.0)),
            side_shown: Cell::new(true),
            lights: Cell::new(0.0),
            phone: Cell::new(false),
            room: Cell::default(),
            trail: Default::default(),
            way: Default::default(),
            sheet: 0.0,
            app_at: [0.0; 2],
            drawer: false,
            letters: 0,
            menu: None,
            over: None,
            apps,
            agents: agents::Agents::new(agents, did, saver.hand()),
            sync,
            focused: Cell::new(true),
            toast: None,
            back: Default::default(),
            looked: 0.0,
            refused: false,
            find: None,
            quick: quick::Quick::default(),
            finds: 0,
            drop_on: None,
            drop_space: None,
            drop_day: None,
            going: Vec::new(),
            going_at: 0.0,
            gap: None,
            lingers: None,
            open: None,
            doc: Doc::empty(),
            mentioned,
            who: Default::default(),
            on_link: None,
            picked: None,
            images: pictures::Kept::default(),
            pane: Cell::new(736.0),
            dropping: None,
            code: RefCell::default(),
            under: Under::default(),
            peek: None,
            time: None,
            page_y: 0.0,
            list_under: false,
            past: None,
            web: None,
            seek: None,
            opened: std::env::temp_dir().join(format!("sandstone-opened-{}", std::process::id())),
            hand: None,
            carry: None,
            edges: Vec::new(),
            handing: None,
            copying: None,
            saver,
            offset: crate::store::local_offset(),
            seen: crate::clock::Seen::now(),
            themes: themes(&prefs),
            kept_prefs: prefs.clone(),
            prefs,
            system_dark: Cell::new(false),
            trouble,
            link: None,
            slash: None,
            hears: Default::default(),
            hang: None,
            news,
            hang_stale: false,
            beside: Default::default(),
            remarks: Default::default(),
            dash: Default::default(),
            plugs,
            public: Default::default(),
            press: None,
            goal: None,
            unsaved: None,
            wrote: None,
            loading: None,
        };
        if let Some((h, doc)) = first {
            app.open = Some(h);
            app.doc = doc;
        }
        if client {
            // Nobody looks at it, and an open note would be told to others.
            (app.open, app.doc) = (None, Doc::empty());
            app.agents.client = Some(agents::client::Client::new(since));
        }
        if !client { app.join_folders(|_| false) }
        app.relist();
        remarks::again(&mut app);
        app.saver.index();
        app.saver.sweep();
        app
    }

    pub fn at(path: &Path) -> App {
        App::open(path, false)
    }

    /// `client` is for an agent, without a window: nothing is thrown away there, and nothing updates itself.
    pub fn open(path: &Path, client: bool) -> App {
        match Sqlite::open(path) {
            Ok(s) => {
                let opened = path.with_file_name("opened");
                // Copies from the last time. The files themselves are in the notes.
                let _ = std::fs::remove_dir_all(&opened);
                let mut app = App { installed: !client, opened, ..App::begin(Box::new(s), client) };
                match agents::wire::Line::start(&agents::wire::path(path), app.agents.door.clone()) {
                    Ok(l) => app.agents.line = Some(l),
                    Err(e) => app.agents.trouble = Some(e),
                }
                app
            }
            Err(e) => {
                // Never pretend to save: the message stays up for as long as the app is open.
                let mut app = App::new(Box::new(Sqlite::in_memory().expect("SQLite in memory")));
                app.trouble = Some(format!("Notes can\u{2019}t be saved, {} would not open: {e}", path.display()));
                app
            }
        }
    }

    pub fn theme(&self) -> Theme {
        let mut t = self.themes[usize::from(self.prefs.is_dark(self.system_dark.get()))];
        t.phone = self.phone.get();
        t.lights = self.lights.get() > 0.0;
        t.room = self.room.get();
        (t.look.size, _) = if self.peek.is_some() { self.size_of_page() } else { self.size_here() };
        if self.web.is_some() {
            (t.look.size, t.look.wide) = (theme::Size::PAGE, false);
        }
        t
    }

    /// The same for a note over the page of an app, which can have another size.
    pub fn note_theme(&self) -> Theme {
        let mut t = self.theme();
        (t.look.size, _) = self.size_here();
        t
    }

    /// The page is only to read: an older version, the note as a web page, or the note of somebody else.
    pub fn reads(&self) -> bool {
        self.aside() || self.locked()
    }

    /// There is an older version on the page, or the note as a web page.
    pub fn aside(&self) -> bool {
        self.past.is_some() || self.web.is_some()
    }

    pub fn palette(&self) -> Palette {
        self.prefs.chosen(self.prefs.is_dark(self.system_dark.get()))
    }

    /// Changes what this person chose, and shows it.
    pub fn show_prefs(&mut self, f: impl FnOnce(&mut Prefs, bool)) {
        f(&mut self.prefs, self.system_dark.get());
        self.themes = themes(&self.prefs);
    }

    pub fn keep_prefs(&mut self) {
        if self.prefs != self.kept_prefs {
            self.kept_prefs = self.prefs.clone();
            self.saver.write(Write::Setting("prefs", self.prefs.write()));
        }
    }

    pub fn set_prefs(&mut self, f: impl FnOnce(&mut Prefs, bool)) {
        self.show_prefs(f);
        self.keep_prefs();
    }

    // Notes.

    /// Shows `doc` as a note of its own, saved from now on.
    pub fn add(&mut self, blocks: Vec<Data>, tx: &mut Tx) {
        self.apps.page = Page::Notes;
        self.save_now();
        let now = when::now();
        let head = Head { id: new_id(), title: String::new(), preview: String::new(), created: now, edited: now, folder: self.new_goes_to(), space: self.new_space(), tags: self.new_has_tags(), ..Head::default() };
        self.doc = Doc::new(blocks);
        self.step(Stop::Note(head.id));
        let (space, folder) = (head.space, head.folder);
        self.put_new(head);
        if self.scope == Scope::Trash || matches!(self.scope, Scope::Folder(f) if folder != Some(f)) {
            self.scope = Scope::Inbox;
        }
        self.reach(space);
        self.relist();
        self.closed_note();
        self.changed(tx);
    }

    /// Its words are on the page already.
    pub(crate) fn put_new(&mut self, head: Head) {
        self.mentioned.clear();
        self.open = Some(head.clone());
        self.notes.insert(0, head);
    }

    /// There is nothing to show yet.
    pub fn first(&self) -> bool {
        self.welcome && self.notes.is_empty() && self.folders.is_empty() && self.sections.is_empty() && self.spaces.is_empty() && self.open.is_none()
    }

    pub fn new_note(&mut self, tx: &mut Tx) {
        self.welcome = false;
        // From the page of an app there is no list beside it that shows where that was.
        let app = !self.notes_page();
        if app { crate::way::leave(self, false, tx) }
        self.peek = None;
        self.apps.page = Page::Notes;
        (self.find, self.menu, self.over, self.drawer) = (None, None, None, false);
        self.keep_prefs();
        // An untouched new note is new enough, if it is in the right place.
        let to = self.new_goes_to();
        let have = self.open.as_ref().is_some_and(|h| h.folder == to && h.space == self.new_space() && h.trashed.is_none() && h.tags == self.new_has_tags()) && self.doc.is_empty();
        if !have {
            if !app { crate::way::leave(self, true, tx) }
            self.add(vec![Data::new(Kind::Title, ""), Data::new(Kind::Text, "")], tx);
        }
        if let Some(id) = self.open.as_ref().map(|h| h.id) {
            self.step(Stop::Note(id));
        }
        self.left = false;
        let id = self.doc.blocks()[0].id;
        self.doc.caret(id, 0);
        crate::vim::write(self);
    }

    /// A new note goes to the open folder, or to the Inbox.
    pub fn new_goes_to(&self) -> Option<u64> {
        match self.scope {
            Scope::Folder(id) => Some(id).filter(|_| self.folder(id).is_none_or(|f| self.may_add(f.space, Some(id)))),
            _ => None,
        }
    }

    pub fn new_space(&self) -> crate::spaces::Id {
        self.new_goes_to().and_then(|f| self.folder(f)).map_or(self.home(), |f| f.space)
    }

    /// And has the tag that is open.
    fn new_has_tags(&self) -> Vec<String> {
        match self.scope {
            Scope::Tag(t) => vec![t.into()],
            _ => Vec::new(),
        }
    }

    /// A new note called `title`, ready for its first words.
    pub fn create(&mut self, title: &str, tx: &mut Tx) {
        self.add(vec![Data::new(Kind::Title, title), Data::new(Kind::Text, "")], tx);
        self.left = false;
        let id = self.doc.blocks()[1].id;
        self.doc.caret(id, 0);
    }

    /// Opens a note, wherever one is.
    pub fn open_note(&mut self, id: u64) {
        self.peek = None;
        self.apps.page = Page::Notes;
        self.step(Stop::Note(id));
        self.show_note(id);
    }

    /// The same for one that comes in place of another, which may be behind the page of an app.
    pub(crate) fn show_note(&mut self, id: u64) {
        self.time = None;
        self.peek = None;
        if let Some(space) = self.note(id).map(|h| h.space) {
            self.reach(space);
        }
        self.step_off(Some(id));
        // On a phone somebody opens the next one themselves.
        if self.phone.get() && self.trail.here() != Stop::Note(id) {
            return self.close_note();
        }
        if self.open.as_ref().is_some_and(|h| h.id == id) {
            self.loading = None;
            return;
        }
        // Saved first, on the same thread, so coming straight back reads what was just written.
        self.save_now();
        self.loading = Some(id);
        self.saver.load(id);
    }

    pub(crate) fn closed_note(&mut self) {
        crate::vim::closed(self);
        self.link = None;
        self.slash = None;
        self.on_link = None;
        self.seek = None;
        self.past = None;
        self.web = None;
        self.carry = None;
        self.code.borrow_mut().clear();
        self.picked = None;
        self.toast.take_if(|t| matches!(t.undo, Some(crate::library::Undo::Words)));
        self.hang = None;
        self.remarks.open = None;
        self.press = None;
        self.goal = None;
        self.loading = None;
    }

    /// It is on its way to the page.
    pub(crate) fn is_loading(&self, id: u64) -> bool {
        self.loading == Some(id)
    }

    /// The note that is chosen in the list, which may still be on its way.
    pub fn chosen(&self) -> Option<u64> {
        self.loading.or(self.open.as_ref().map(|h| h.id))
    }

    // Saving.

    /// Call after anything that may have changed the note.
    pub fn changed(&mut self, tx: &mut Tx) {
        // A line that was made and undone before it was saved leaves nothing to write, but the list has shown it.
        if !self.doc.has_changes() && self.unsaved.is_none() {
            return;
        }
        // The Undo in a message is for the change it tells of, not for one made since.
        self.toast.take_if(|t| matches!(t.undo, Some(crate::library::Undo::Words)));
        self.back.wrote = true;
        seek::again(self);
        let now = tx.clock();
        let first = self.unsaved.map_or(now, |u| u.0);
        self.unsaved = Some((first, now));
        self.wrote = Some(std::time::Instant::now());
        let (after, within) = self.save_after();
        tx.wake_at((now + after).min(first + within));
        beside::follow(self);
        remarks::again(self);
        let Some(open) = &mut self.open else { return };
        open.title = self.doc.title().to_owned();
        open.preview = self.doc.preview();
        open.picture = self.doc.picture();
        let before = open.edited;
        open.edited = when::now();
        let open = open.clone();
        let stays = when::group(before, open.edited, self.offset) == "Today";
        match self.notes.iter().position(|h| h.id == open.id) {
            // The list only has to be made again when a note changes places in it.
            Some(0) if stays => self.notes[0] = open,
            at => {
                if let Some(i) = at {
                    self.notes.remove(i);
                }
                self.notes.insert(0, open);
                self.relist();
            }
        }
    }

    /// Whether somebody is writing in a note right now.
    pub fn is_writing(&self) -> bool { self.wrote.is_some_and(|t| t.elapsed().as_secs_f64() < PAUSE) }

    /// The same, or clicking, so that nothing opens under their hands by itself.
    pub fn is_busy(&self) -> bool { self.is_writing() || rune::last_input().is_some_and(|t| t.elapsed().as_secs_f64() < PAUSE) }

    pub fn save_now(&mut self) {
        let waits = self.unsaved.take().is_some();
        let Some(open) = &self.open else { return };
        if (waits || self.doc.has_changes()) && self.may_edit(open) {
            self.saver.save(Save { head: open.clone(), changes: self.doc.take_changes() });
        }
    }

    /// The time that everything waits by. A finger that lets go says 0, and what begins then would be over at once.
    pub fn now(&self, tx: &Tx) -> f64 {
        tx.clock().max(self.looked)
    }

    pub fn poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        self.looked = clock;
        let mut shown = false;
        if let Some(at) = self.closing {
            if clock + 1e-4 >= at { tx.close_window() } else { tx.wake_at(at) }
        }
        if std::mem::take(&mut self.hang_stale) {
            format::place(self, tx);
            remarks::place(self, tx);
        }
        if let Some((first, last)) = self.unsaved {
            let (after, within) = self.save_after();
            let due = (last + after).min(first + within);
            if clock + 1e-4 >= due { self.save_now() } else { tx.wake_at(due) }
        }
        shown |= self.say_refused(tx);
        shown |= crate::clock::poll(self, clock, tx);
        shown |= crate::archie::poll(self, clock, tx);
        crate::project::poll(self, tx);
        crate::who::poll(self);
        apps::canvas::ask(self);
        shown |= agents::poll(self, clock, tx);
        shown |= sync::poll(self, clock, tx);
        shown |= beside::poll(self, clock, tx);
        apps::lanes::poll(self);
        shown |= apps::tasks::poll(self, clock, tx);
        shown |= apps::calendar::outside::poll(self, clock, tx);
        apps::calendar::ours::poll(self, clock, tx);
        shown |= apps::calendar::week::poll(self, clock, tx);
        shown |= crate::dash::feed::poll(self, clock, tx);
        shown |= crate::plug::poll(self, clock, tx);
        shown |= crate::news::poll(self, tx) | remarks::wanted(self, tx);
        shown |= crate::remind::poll(self, clock, tx);
        shown |= crate::count::poll(self, clock, tx) | crate::sample::alone(self);
        crate::tell::poll(self, clock, tx);
        shown |= shelf::waited(self, clock, tx);
        drag::poll(self, clock, tx);
        shown |= actions::waited(self, clock, tx);
        shown |= crate::vim::poll(self, tx);
        walk::pressed(self, tx);
        if !self.going.is_empty() {
            if clock + 1e-4 >= self.going_at { self.forget_going() } else { tx.wake_at(self.going_at) }
        }
        if let Some(t) = &self.toast {
            if clock + 1e-4 >= t.until {
                crate::back::put_by(self);
                shown = true;
            } else {
                tx.wake_at(t.until);
            }
        }
        while let Ok(a) = self.saver.answers.try_recv() {
            match a {
                Answer::Saved => shown |= self.trouble.take().is_some(),
                Answer::Loaded(id, doc, mentioned) => {
                    if self.loading == Some(id) {
                        // The one before it was on the page until now, and somebody may have written in it meanwhile.
                        self.save_now();
                        self.doc = *doc;
                        // A link in it may say a new title since its line in the list was written.
                        if let Some(h) = self.notes.iter_mut().find(|h| h.id == id) {
                            h.preview = self.doc.preview();
                            self.open = Some(h.clone());
                        }
                        self.mentioned = mentioned;
                        remarks::again(self);
                        // Its first line far below the top, which stops at the top. Asked for by a distance, Rune would first add up
                        // the heights of all lines of the note.
                        if !crate::way::came(self, id, tx) { tx.scroll_key_to(crate::editor::row_key(self.doc.blocks()[0].id), 9e4) }
                        self.closed_note();
                        shown = true;
                    }
                }
                Answer::SaveFailed(e) => {
                    self.trouble = Some(format!("Not saved yet, trying again: {e}"));
                    shown = true;
                }
                Answer::LoadFailed(e) => {
                    self.loading = None;
                    self.trouble = Some(format!("That note could not be opened: {e}"));
                    shown = true;
                }
                Answer::Ticks(n, all, named) => shown |= self.tasks_came(n, all, named),
                Answer::Named(id, all) => shown |= self.named_came(id, all),
                Answer::Attached(n, all) => shown |= self.attached_came(n, all),
                Answer::Things(id, all) => shown |= apps::canvas::came(self, id, all),
                Answer::Versions(id, times) => shown |= past::came(self, id, times, tx),
                Answer::Version(id, at, now, before) => shown |= past::read(self, id, at, now, before),
                Answer::PastFailed(e) => {
                    self.say(format!("Older versions could not be read: {e}"), None, tx);
                    shown = true;
                }
                Answer::Found(seq, all) => shown |= find::found(self, seq, Ok(all), tx),
                Answer::SearchFailed(e) => {
                    let seq = self.finds;
                    shown |= find::found(self, seq, Err(e), tx);
                }
                Answer::Arrived => sync::arrived(self, clock, tx),
                Answer::Merged(done, all) => shown |= sync::merged(self, done, all, clock, tx),
                Answer::MergeFailed(e) => {
                    self.trouble = Some(format!("What came from your other devices could not be saved, trying again: {e}"));
                    sync::wait(self, clock + 2.0, tx);
                    shown = true;
                }
                Answer::DeleteFailed(e) => {
                    self.trouble = Some(format!("That note could not be deleted: {e}"));
                    shown = true;
                }
            }
        }
        shown | pictures::copied(self, tx) | files::handed(self, tx) | crate::see::poll(self, clock, tx) | update::poll(self, tx) | bring::poll(self, tx) | export::poll(self, tx)
    }

    /// Somebody closed the window. Letters typed in the same instant are still on their way here, so it goes a moment later.
    pub fn close_soon(&mut self, tx: &mut Tx) -> CloseResponse {
        if self.closing.is_none() { crate::plug::closes(self, tx.clock()) }
        let at = *self.closing.get_or_insert(tx.clock().max(self.looked) + 0.06);
        tx.wake_at(at);
        CloseResponse::Defer
    }

    /// The window is closing. Waits for the disk, but not for ever. That is a moment, and much longer when it is a slow one with a lot to write.
    pub fn close(&mut self) {
        crate::plug::finish(self);
        self.save_now();
        self.keep_quick();
        self.forget_going();
        self.keep_prefs();
        if !self.saver.settle(crate::store::PATIENCE) {
            eprintln!("sandstone: the last change may not have been saved");
        }
    }
}

/// Narrower than this, the sidebar only shows when asked for, over the list.
const NARROW: f32 = 900.0;

/// Where a Mac draws the first of its three buttons: in the middle of the bars at the top, which are 48 high and 8 from
/// the edge. Beside them is nothing of ours, see [`App::beside_lights`].
pub const LIGHTS: (f32, f32) = (20.0, 25.0);
/// What the sidebar leaves free at the top for them.
pub const UNDER_LIGHTS: f32 = 50.0;

impl App {
    /// What a bar at the left edge of the window leaves free at its start: `usual`, or enough for the buttons of a Mac.
    pub fn beside_lights(&self, first: bool, usual: f32) -> f32 {
        // The bar begins 8 from the edge.
        if first && self.lights.get() > 0.0 { self.lights.get() + 12.0 - 8.0 } else { usual }
    }

    /// The bar above a note or an app is the first thing at the left.
    pub fn bar_first(&self) -> bool {
        !self.side_shown.get() && !(self.hide < 2 && self.with_list())
    }

    /// How wide the page is in a window this wide.
    fn pane_in(&self, win: f32) -> f32 {
        let side = win >= NARROW && self.hide == 0;
        let (wide, room) = (self.widths.fit(win, side), self.room.get());
        let list = if self.hide < 2 && self.with_list() { wide.list } else { 0.0 };
        (win - if side { wide.side } else { 8.0 } - list - 10.0 - room.left - room.right).max(200.0)
    }

    /// Another page can be wider than the last one. Whoever works something out for it before it is drawn needs to know.
    pub(crate) fn measure(&self) {
        let win = self.window.get().0;
        if win > 0.0 && !self.phone.get() && self.web.is_none() { self.pane.set(self.pane_in(win)) }
    }

    /// A Mac's window is moved by what is at the top of it. Elsewhere the desktop has a bar for that.
    pub fn moves_window(&self, e: El) -> El {
        if self.lights.get() > 0.0 { e.window_drag() } else { e }
    }

    /// The same for a page without a bar.
    pub fn top_band(&self) -> Option<El> {
        (self.lights.get() > 0.0).then(|| el().key("top-band").absolute(0.0, 0.0).w(self.window.get().0).h(UNDER_LIGHTS).window_drag())
    }
}

pub fn view(s: &App, cx: &mut Cx<App>) -> El {
    s.system_dark.set(cx.system_dark());
    s.focused.set(cx.window_focused());
    s.archie.still.set(cx.system_reduced_motion());
    // Return presses the button that has the keyboard, as Space does.
    cx.press_on_return();
    // A hand over everything that can be pressed.
    cx.press_cursor(rune::Cursor::Pointer);
    let win = cx.window_size();
    s.lights.set(cx.chrome_insets().leading);
    s.phone.set(crate::phone::is(win));
    let room = crate::phone::Room::of(cx);
    s.room.set(room);
    if s.phone.get() {
        return crate::phone::view(s, cx);
    }
    let t = s.theme();
    let narrow = win.0 < NARROW;
    let quiet = s.letters > 3 && s.menu.is_none() && s.find.is_none() && s.over.is_none();
    let dim = if quiet { 0.14 } else { 1.0 };
    let side = !narrow && s.hide == 0;
    let list = s.hide < 2 && s.with_list();
    s.images.turn();
    s.window.set(win);
    s.side_shown.set(side && s.web.is_none());
    let wide = s.widths.fit(win.0, side);
    s.shown_widths.set(wide);
    s.pane.set(s.pane_in(win.0));
    if s.web.is_some() {
        s.pane.set(win.0);
        return row().key("root").w_full().h_full().fill(t.paper).child(web::view(s, t, win))
            .children(over::view(s, t, win)).children(find::view(s, t, win)).children(quick::view(s, t, win)).children(agents::view::card(s, t, win)).children(crate::safe::card(s, t, win)).children(popup::toast(s, t, win))
            .children(walk::next_view(s, t, win)).children(walk::letters_view(s, win));
    }
    if s.first() {
        return bring::view::welcome(s, t, win).children(over::view(s, t, win)).children(find::view(s, t, win)).children(quick::view(s, t, win)).children(agents::view::card(s, t, win)).children(crate::safe::card(s, t, win)).children(popup::toast(s, t, win))
            .children(walk::next_view(s, t, win)).children(walk::letters_view(s, win));
    }
    let sheet = row().key("sheet").grow(1.0).min_w(0.0).h_full().radius(12.0).clip_corners([12.0; 4]).fill(t.paper).border(1.0, t.hair)
        .children(list.then(|| list::view(s, t, !side).opacity(dim)))
        .child(if s.notes_page() { editor::view(s, t, narrow, dim) } else { apps::view(s, t, s.apps.page, narrow, win) });
    let peeks = s.peek.is_some();
    let mut root = row().key("root").w_full().h_full().pt(room.top).pr(room.right).pb(room.bottom).pl(room.left).fill(t.bg)
        .children(side.then(|| still(side::view(s, t).opacity(dim), peeks)))
        .child(row().grow(1.0).min_w(0.0).h_full().pt(8.0).pr(8.0).pb(8.0).pl(if side { 0.0 } else { 8.0 }).child(still(sheet, peeks)));
    root = root.on_button(crate::way::mouse);
    if s.letters > 0 {
        root = root.on_pointer_move(|s: &mut App, _| s.letters = 0);
    }
    if crate::plug::stage::is_page(s) {
        root = root.on_paste_content(|s: &mut App, c: &rune::ClipboardContent, tx: &mut Tx| crate::plug::stage::paste(s, c, tx));
    }
    if side {
        root = root.child(edges::edge(s, t, false, room.left + wide.side, win.1));
    }
    if list {
        root = root.child(edges::edge(s, t, true, room.left + if side { wide.side } else { 8.0 } + wide.list, win.1));
    }
    if narrow && s.drawer {
        root = root.child(el().key("drawer").absolute(0.0, 0.0).h(win.1).pt(room.top).pb(room.bottom).pl(room.left).fill(t.bg).border_sides([0.0, 1.0, 0.0, 0.0], t.line)
            .shadow(0.0, 36.0, Color::BLACK.alpha(0.18)).modal(true, |s: &mut App| s.drawer = false)
            .child(col().h_full().child(side::view(s, t))));
    }
    root = root.children(crate::peek::view(s, win));
    if let Some(bar) = &s.link {
        root = root.child(editor::link_bar(s, bar, t));
    }
    root.children(past::view(s, t, win)).children(beside::view(s)).children(format::view(s, t)).children(crate::planned::view(s, t)).children(remarks::view(s, t, win)).children(popup::view(s, t)).children(over::view(s, t, win)).children(find::view(s, t, win)).children(quick::view(s, t, win)).children(agents::view::card(s, t, win)).children(crate::safe::card(s, t, win)).children(popup::toast(s, t, win)).children(crate::tray::view(s, t, win)).children(drag::view(s, t, win))
        .children(walk::next_view(s, t, win)).children(walk::letters_view(s, win))
}

/// What is behind a note stays as it is, and nothing in it can be pressed.
fn still(e: El, on: bool) -> El {
    if on { e.inert() } else { e }
}

/// The window's settings, with the state filled in by `init`.
pub fn spec(init: fn() -> App) -> AppSpec<App> {
    AppSpec {
        min_size: Some((640.0, 420.0)),
        fonts: crate::FONTS,
        // The files in assets/fonts carry the name of their lightest weight, and hold every weight.
        families: ("Figtree Light, Figtree, Onest, Inter, sans-serif", "IBM Plex Mono, ui-monospace, monospace"),
        setup: Some(|s: &mut App, w: Waker| {
            // On a phone new versions come from its store.
            if s.installed && !agents::key::POCKET && !update::OWN {
                s.updates = Some(update::Updates::start(w.clone()));
            }
            s.images.start(w.clone());
            s.agents.wake(w.clone());
            sync::start(s, w.clone());
            crate::plug::start(s);
            crate::remind::start(s, w.clone());
            crate::count::start(s, w.clone());
            s.saver.set_waker(w);
        }),
        poll: Some(|s: &mut App, clock, tx| s.poll(clock, tx)),
        on_key: Some(actions::on_key),
        scenes: crate::sample::SCENES,
        ..AppSpec::new("Sandstone", (1120.0, 820.0), init, view)
    }
}

/// The app as every system starts it: a window on a computer, the whole screen of a phone.
pub fn whole(init: fn() -> App) -> rune::App<App> {
    crate::dash::keys::on_this_device();
    let app = rune::App::new(spec(init));
    app.on_close_request(|s, tx| s.close_soon(tx)).on_close(|s, _| s.close()).on_quit(|s, _| {
        s.close();
        if let Some(u) = &mut s.updates {
            u.quitting();
        }
    }).on_visibility(|s, shown, tx| if shown {
        crate::remind::back(s);
    } else if s.phone.get() {
        // A phone stops an app that nobody looks at whenever it wants to, and doesn't say so.
        s.save_now();
        crate::plug::closes(s, tx.clock());
    }).prewarm_effects(true).on_back_gesture(crate::phone::gesture).on_key_capture(crate::way::on_key).settle_ready(std::time::Duration::from_secs(10), |s| s.images.ready() && crate::see::ready(s) && !s.plugs.busy())
}
