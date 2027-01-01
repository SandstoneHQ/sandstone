//! Notes on this device.
//!
//! [`Store`] is all the app knows about where notes live, so that sync (Loro) can come in behind
//! it later. [`Sqlite`] is the only one today. [`Saver`] runs a store on its own thread, because a
//! write waits for the disk and typing must not.

use std::cell::RefCell;
use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rune::{Mark, MarkRange, Waker};
use rusqlite::{Connection, OptionalExtension, params};

use crate::plan::Plan;
use crate::apps::canvas::{Canvas, Thing};
use crate::apps::calendar::outside::Kept;
use crate::apps::tasks::Tick;
use crate::stage::{self, Column};
use crate::when::Date;
use crate::times::Times;
use crate::files::{Att, End};
use crate::project::{Attached, Health, Update};
use crate::who::{Card, Named};
use crate::mention::{self, Mention};
use crate::pictures::{Pic, Width};
use crate::tables::Cell;
use crate::sync::book::{self, Came};
use crate::{links, spaces, words};
use crate::private::Shown;
use crate::spaces::Space;
use crate::doc::{Changes, Data, HIGHLIGHT, Kind, highlight};

pub type Result<T> = std::result::Result<T, String>;

/// A note as the list shows it. Times are seconds since 1970, in UTC.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Head {
    pub id: u64,
    pub title: String,
    pub preview: String,
    pub created: i64,
    pub edited: i64,
    /// `None` is the Inbox.
    pub folder: Option<u64>,
    /// `None` is Personal. With a folder it is the space of the folder.
    pub space: spaces::Id,
    pub pinned: bool,
    /// When it was moved to the Trash. It keeps its folder, to go back to.
    pub trashed: Option<i64>,
    /// Without the `#`, as `tags::name` makes them.
    pub tags: Vec<String>,
    /// Those it is for.
    pub people: Vec<Given>,
    pub date: Option<Date>,
    /// How long it goes on from there, and how it comes back.
    pub times: Times,
    /// The id of a column of its folder's board.
    pub status: Option<String>,
    /// Its place in that column.
    pub place: f64,
    /// The file of its first picture.
    pub picture: Option<u64>,
    /// It is about somebody, and this is how to reach them.
    pub card: Option<Box<Card>>,
    /// It says how the project it is in goes.
    pub update: Option<Update>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub id: u64,
    pub name: String,
    /// `None` is Personal. The same as that of the folder around it.
    pub space: spaces::Id,
    pub parent: Option<u64>,
    /// Its place among the others.
    pub pos: f64,
    /// Like `#3b74d1`.
    pub color: Option<String>,
    /// The columns of its board. `None` has those of the folder around it, or the usual ones.
    pub columns: Option<Vec<Column>>,
    /// It is a title over the folders after it, see `sections`. Those are kept apart from folders everywhere else.
    pub section: bool,
    /// It has a page about how it goes, with the one word somebody said about that.
    pub project: Option<Health>,
    /// The day that project has to be finished, in days since 1970.
    pub due: Option<i32>,
    /// What is in it is there to start others from, see `templates`.
    pub templates: bool,
}

/// Anything the app keeps. Writes happen in the order they were made.
#[derive(Clone, Debug)]
pub enum Write {
    Note(Save),
    /// Many at once, all of them or none.
    Notes(Vec<Save>),
    Folder(Folder),
    /// Only the folder: the app has moved what was in it.
    DropFolder(u64),
    Space(Space),
    /// Only the space, as with a folder.
    DropSpace(u64),
    Setting(&'static str, String),
    /// Keeps the note as it is on the disk now as an older version.
    Keep(u64),
    /// A picture, which never changes once it is there.
    File(u64, Arc<[u8]>),
    /// A block at the end of a note, wherever that is.
    Append(Box<Head>, Data),
    Canvas(Canvas),
    /// And everything on it.
    DropCanvas(u64),
    /// What is new or changed on a canvas, and what went from it.
    Things { canvas: u64, put: Vec<Thing>, gone: Vec<u64> },
    /// Notes and folders that were brought in and are not wanted after all, gone in one go.
    Forget { notes: Vec<u64>, folders: Vec<u64> },
    /// What an agent did, new or changed since.
    Did(Box<Did>),
    Comment(book::Comment),
    DropComment(u64),
    /// Everything others did in these until then is seen.
    Seen(Vec<(u64, i64)>),
    /// A calendar from elsewhere, and what it says when that is new.
    Calendar(Kept, Option<Arc<[u8]>>),
    DropCalendar(u64),
    /// Something a plugin keeps.
    Own(book::Own),
    DropOwn(u64),
    /// A plugin: its id, what is allowed, and its file when that is new.
    Plugin(String, String, Option<Arc<[u8]>>),
    DropPlugin(String),
}

/// Somebody a note is for, who said so and when. They are the numbers of accounts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Given {
    pub who: i64,
    pub by: i64,
    pub at: i64,
}

/// What an agent did, as the list of it shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Did {
    pub id: u64,
    pub at: i64,
    pub who: String,
    /// The names of the actions, with spaces between them.
    pub acts: String,
    pub words: String,
    pub place: String,
    /// Why it was not allowed.
    pub no: Option<String>,
    /// How many notes it read, when that is all it did.
    pub read: usize,
    pub back: Back,
    /// What takes it back. Only written, and read when somebody asks for it.
    pub undo: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Back {
    /// Nothing changed.
    #[default]
    None,
    Can,
    Undone,
}

/// A note that was found, with the bytes that match in its title and in a line of its words.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    pub id: u64,
    pub title: String,
    pub title_marks: Vec<Range<usize>>,
    pub line: String,
    pub line_marks: Vec<Range<usize>>,
}

/// A canvas that was found by its name or by the words on it, and the thing that says most of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawn {
    pub id: u64,
    pub name: String,
    pub name_marks: Vec<Range<usize>>,
    pub thing: Option<u64>,
    pub line: String,
    pub line_marks: Vec<Range<usize>>,
}

/// What a search gives: the best notes, how many there are, how many in other spaces, and the same for canvases.
#[derive(Clone, Debug, Default)]
pub struct Found {
    pub hits: Vec<Hit>,
    pub total: usize,
    pub others: usize,
    pub drawn: Vec<Drawn>,
    pub drawn_total: usize,
    pub drawn_others: usize,
}

/// One write: the note's line in the list, and the blocks that changed.
#[derive(Clone, Debug)]
pub struct Save {
    pub head: Head,
    pub changes: Changes,
}

pub trait Store: Send {
    /// Every note, the last edited first.
    fn list(&mut self) -> Result<Vec<Head>>;
    fn load(&mut self, id: u64) -> Result<Vec<(Data, f64)>>;
    /// The notes with a link to this one.
    fn mentions(&mut self, id: u64) -> Result<Vec<u64>>;
    /// The lines that link to it, with what they say. For a cell of a table that is its row.
    fn named(&mut self, _id: u64) -> Result<Vec<Named>> {
        Ok(Vec::new())
    }
    fn save(&mut self, save: &Save) -> Result<()> {
        self.save_all(std::slice::from_ref(save))
    }
    /// All of it is kept, or none of it.
    fn save_all(&mut self, all: &[Save]) -> Result<()>;
    fn folders(&mut self) -> Result<Vec<Folder>>;
    fn put_folder(&mut self, f: &Folder) -> Result<()>;
    fn drop_folder(&mut self, id: u64) -> Result<()>;
    fn spaces(&mut self) -> Result<Vec<Space>>;
    fn put_space(&mut self, x: &Space) -> Result<()>;
    fn drop_space(&mut self, id: u64) -> Result<()>;
    fn setting(&mut self, key: &str) -> Result<Option<String>>;
    fn put_setting(&mut self, key: &str, value: &str) -> Result<()>;
    /// Notes outside the Trash with every word of `query` in them: the best `most` of those in `within`, how
    /// many there are in it, and how many in the other spaces.
    fn search(&mut self, query: &str, most: usize, within: &Shown) -> Result<(Vec<Hit>, usize, usize)>;
    /// The same for canvases, by their names and the words on them.
    fn search_drawn(&mut self, _query: &str, _most: usize, _within: &Shown) -> Result<(Vec<Drawn>, usize, usize)> {
        Ok((Vec::new(), 0, 0))
    }
    /// Makes notes that changed ready for searching. True when some were left for the next call.
    fn index(&mut self) -> Result<bool>;
    /// When each older version of a note was written, the oldest first.
    fn versions(&mut self, note: u64) -> Result<Vec<i64>>;
    /// One of them, its blocks in order.
    fn version(&mut self, note: u64, at: i64) -> Result<Vec<Data>>;
    /// Makes the note as it is a version.
    fn keep(&mut self, note: u64) -> Result<()>;
    /// Every checkbox outside the Trash, in the order it has in its note.
    fn ticks(&mut self) -> Result<Vec<Tick>>;
    /// Everybody with an account who is named in a line.
    fn named_people(&mut self) -> Result<Vec<Mention>>;
    /// Every file in a note that isn't in the Trash, those in the note that changed last first.
    fn attached(&mut self) -> Result<Vec<Attached>> {
        Ok(Vec::new())
    }
    fn append(&mut self, head: &Head, d: &Data) -> Result<()>;
    /// In the order they have, without what is on them.
    fn canvases(&mut self) -> Result<Vec<Canvas>>;
    fn put_canvas(&mut self, c: &Canvas) -> Result<()>;
    fn drop_canvas(&mut self, id: u64) -> Result<()>;
    /// What is on a canvas, the lowest first.
    fn things(&mut self, canvas: u64) -> Result<Vec<Thing>>;
    fn put_things(&mut self, canvas: u64, put: &[Thing], gone: &[u64]) -> Result<()>;
    /// What agents did since `since`, the newest first. Forgets what is older.
    fn dids(&mut self, _since: i64) -> Result<Vec<Did>> {
        Ok(Vec::new())
    }
    fn put_did(&mut self, _d: &Did) -> Result<()> {
        Ok(())
    }
    fn put_comment(&mut self, _c: &book::Comment) -> Result<()> {
        Ok(())
    }
    fn drop_comment(&mut self, _id: u64) -> Result<()> {
        Ok(())
    }
    fn put_seen(&mut self, _all: &[(u64, i64)]) -> Result<()> {
        Ok(())
    }
    /// Calendars from elsewhere, in the order they came.
    fn calendars(&mut self) -> Result<Vec<Kept>> {
        Ok(Vec::new())
    }
    /// What one of them said when it was last heard from.
    fn calendar(&mut self, _id: u64) -> Result<Option<Vec<u8>>> {
        Ok(None)
    }
    fn put_calendar(&mut self, _c: &Kept, _body: Option<&[u8]>) -> Result<()> {
        Ok(())
    }
    fn drop_calendar(&mut self, _id: u64) -> Result<()> {
        Ok(())
    }
    /// Everything that plugins keep.
    fn own(&mut self) -> Result<Vec<book::Own>> {
        Ok(Vec::new())
    }
    fn put_own(&mut self, _o: &book::Own) -> Result<()> {
        Ok(())
    }
    fn drop_own(&mut self, _id: u64) -> Result<()> {
        Ok(())
    }
    /// The plugins on this device: id, what is allowed, and the file.
    fn plugins(&mut self) -> Result<Vec<(String, String, Vec<u8>)>> {
        Ok(Vec::new())
    }
    fn put_plugin(&mut self, _id: &str, _state: &str, _file: Option<&[u8]>) -> Result<()> {
        Ok(())
    }
    fn drop_plugin(&mut self, _id: &str) -> Result<()> {
        Ok(())
    }
    /// What takes one of them back.
    fn did_undo(&mut self, _id: u64) -> Result<Option<String>> {
        Ok(None)
    }
    /// The file with the notes, and what is known of the server. `None` for a store that doesn't sync.
    fn sync(&mut self) -> Option<(&mut Connection, &mut book::State)> {
        None
    }
    fn delete(&mut self, id: u64) -> Result<()>;
    fn forget(&mut self, notes: &[u64], folders: &[u64]) -> Result<()>;
    fn put_file(&mut self, id: u64, bytes: &[u8]) -> Result<()>;
    fn file(&mut self, id: u64) -> Result<Vec<u8>>;
    /// Forgets files that no note shows any more. Only for the start of the app: until it closes, undo can
    /// bring a picture back.
    fn sweep(&mut self) -> Result<()>;
}

pub struct Sqlite {
    db: Connection,
    state: book::State,
    /// The words on each thing of every canvas, and how much had been written to the file by then.
    drawings: Option<(u64, Vec<Said>)>,
}

/// A canvas, and the things on it that say something.
type Said = (Canvas, Vec<(u64, String)>);

fn why(e: rusqlite::Error) -> String {
    e.to_string()
}

/// How long to wait for a slow disk before saying that it doesn't work.
pub const PATIENCE: Duration = Duration::from_secs(60);

/// The setting that says how the first words of the notes were made. Another way of making them gets the next number.
const PREVIEWS: &str = "previews";
const PREVIEWS_NOW: &str = "2";

impl Sqlite {
    pub fn open(path: &Path) -> Result<Sqlite> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let db = Connection::open(path).map_err(why)?;
        // Notes are nobody else's business, also on a computer with more people on it. The files SQLite puts beside it
        // get the same rights.
        #[cfg(unix)]
        let _ = std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o600));
        Sqlite::with(db)
    }

    pub fn in_memory() -> Result<Sqlite> {
        Sqlite::with(Connection::open_in_memory().map_err(why)?)
    }

    fn with(db: Connection) -> Result<Sqlite> {
        // The app that just closed may still be writing its last words, as when it starts again for an update. A disk that is
        // nearly full takes ten seconds and more for one of those, and giving up here means a window without any notes.
        db.busy_timeout(PATIENCE).map_err(why)?;
        // The tables of a new file are made in more than twenty steps, and a busy disk can take seconds for so many writes while no
        // window shows. With NORMAL no step waits for it. When the power goes, the file is whole and the last steps are made again.
        db.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA secure_delete = FAST;
             PRAGMA foreign_keys = ON;",
        ).map_err(why)?;
        let version: i64 = db.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(why)?;
        if version == 0 {
            db.execute_batch(
                "BEGIN;
                 CREATE TABLE notes (
                   id INTEGER PRIMARY KEY, title TEXT NOT NULL, preview TEXT NOT NULL,
                   created INTEGER NOT NULL, edited INTEGER NOT NULL) STRICT;
                 CREATE TABLE blocks (
                   note INTEGER NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
                   id INTEGER NOT NULL, pos REAL NOT NULL, kind TEXT NOT NULL,
                   text TEXT NOT NULL, marks TEXT NOT NULL,
                   PRIMARY KEY (note, id)) STRICT, WITHOUT ROWID;
                 PRAGMA user_version = 1;
                 COMMIT;",
            ).map_err(why)?;
        }
        if version < 2 {
            // Folders, the Trash, pins and searching. `words` holds no copy of the notes, only where
            // each word is, and is made from them whenever `indexed` says it is behind.
            db.execute_batch(
                "BEGIN;
                 CREATE TABLE folders (
                   id INTEGER PRIMARY KEY, name TEXT NOT NULL, parent INTEGER, pos REAL NOT NULL, color TEXT) STRICT;
                 CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
                 ALTER TABLE notes ADD COLUMN folder INTEGER;
                 ALTER TABLE notes ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0;
                 ALTER TABLE notes ADD COLUMN trashed INTEGER;
                 ALTER TABLE notes ADD COLUMN indexed INTEGER NOT NULL DEFAULT 0;
                 CREATE INDEX to_index ON notes(id) WHERE indexed = 0;
                 CREATE VIRTUAL TABLE words USING fts5(title, body, content = '', contentless_delete = 1,
                   detail = none, prefix = '1 2 3', tokenize = \"unicode61 remove_diacritics 0\");
                 PRAGMA user_version = 2;
                 COMMIT;",
            ).map_err(why)?;
        }
        if version < 3 {
            db.execute_batch(
                "BEGIN;
                 ALTER TABLE notes ADD COLUMN tags TEXT NOT NULL DEFAULT '';
                 ALTER TABLE notes ADD COLUMN day INTEGER;
                 ALTER TABLE notes ADD COLUMN minute INTEGER;
                 ALTER TABLE notes ADD COLUMN status TEXT;
                 ALTER TABLE notes ADD COLUMN place REAL NOT NULL DEFAULT 0;
                 ALTER TABLE folders ADD COLUMN columns TEXT;
                 PRAGMA user_version = 3;
                 COMMIT;",
            ).map_err(why)?;
        }
        if version < 4 {
            db.execute_batch(
                "BEGIN;
                 CREATE TABLE links (
                   note INTEGER NOT NULL, block INTEGER NOT NULL, target INTEGER NOT NULL,
                   PRIMARY KEY (note, block, target),
                   FOREIGN KEY (note, block) REFERENCES blocks(note, id) ON DELETE CASCADE) STRICT, WITHOUT ROWID;
                 CREATE INDEX links_to ON links(target);
                 PRAGMA user_version = 4;
                 COMMIT;",
            ).map_err(why)?;
        }
        if version < 5 {
            db.execute_batch(
                "BEGIN;
                 CREATE TABLE files (id INTEGER PRIMARY KEY, size INTEGER NOT NULL, data BLOB NOT NULL) STRICT;
                 CREATE INDEX pictures ON blocks(kind) WHERE kind >= 'picture ' AND kind < 'picture!';
                 ALTER TABLE notes ADD COLUMN picture INTEGER;
                 PRAGMA user_version = 5;
                 COMMIT;",
            ).map_err(why)?;
        }
        if version < 6 {
            // Older versions. A block that is the same in many of them is there once: `body` has the ids of its
            // blocks in `old_blocks`, eight bytes each, in order.
            db.execute_batch(
                "BEGIN;
                 DROP INDEX pictures;
                 CREATE INDEX held ON blocks(kind) WHERE (kind >= 'picture ' AND kind < 'picture!') OR (kind >= 'file ' AND kind < 'file!');
                 CREATE TABLE versions (
                   note INTEGER NOT NULL REFERENCES notes(id) ON DELETE CASCADE, at INTEGER NOT NULL, body BLOB NOT NULL,
                   PRIMARY KEY (note, at)) STRICT, WITHOUT ROWID;
                 CREATE TABLE old_blocks (
                   id INTEGER PRIMARY KEY, note INTEGER NOT NULL REFERENCES notes(id) ON DELETE CASCADE, hash INTEGER NOT NULL,
                   block INTEGER NOT NULL, kind TEXT NOT NULL, text TEXT NOT NULL, marks TEXT NOT NULL) STRICT;
                 CREATE INDEX same ON old_blocks(note, hash);
                 PRAGMA user_version = 6;
                 COMMIT;",
            ).map_err(why)?;
        }
        if version < 7 {
            // Spaces. Everything there was is in Personal.
            db.execute_batch(
                "BEGIN;
                 CREATE TABLE spaces (id INTEGER PRIMARY KEY, name TEXT NOT NULL, pos REAL NOT NULL) STRICT;
                 ALTER TABLE notes ADD COLUMN space INTEGER;
                 ALTER TABLE folders ADD COLUMN space INTEGER;
                 PRAGMA user_version = 7;
                 COMMIT;",
            ).map_err(why)?;
        }
        if version < 8 {
            // Checkboxes, found without reading every note.
            db.execute_batch(
                "BEGIN;
                 CREATE INDEX ticks ON blocks(kind) WHERE (kind >= 'todo ' AND kind < 'todo!') OR (kind >= 'done ' AND kind < 'done!');
                 PRAGMA user_version = 8;
                 COMMIT;",
            ).map_err(why)?;
        }
        if version < 9 {
            // Canvases. What a thing on one is, is written as JSON, so that a new kind needs no new format.
            db.execute_batch(
                "BEGIN;
                 CREATE TABLE canvases (id INTEGER PRIMARY KEY, name TEXT NOT NULL, space INTEGER, pos REAL NOT NULL) STRICT;
                 CREATE TABLE things (
                   canvas INTEGER NOT NULL REFERENCES canvases(id) ON DELETE CASCADE, id INTEGER NOT NULL, pos REAL NOT NULL, data TEXT NOT NULL,
                   PRIMARY KEY (canvas, id)) STRICT, WITHOUT ROWID;
                 PRAGMA user_version = 9;
                 COMMIT;",
            ).map_err(why)?;
        }
        if version < 10 {
            // What agents did.
            db.execute_batch(
                "BEGIN;
                 CREATE TABLE dids (
                   id INTEGER PRIMARY KEY, at INTEGER NOT NULL, who TEXT NOT NULL, acts TEXT NOT NULL, words TEXT NOT NULL, place TEXT NOT NULL,
                   no TEXT, read INTEGER NOT NULL, back INTEGER NOT NULL, undo TEXT) STRICT;
                 CREATE INDEX dids_at ON dids(at);
                 PRAGMA user_version = 10;
                 COMMIT;",
            ).map_err(why)?;
        }
        if version < 11 {
            // Syncing. See `sync/book.rs`.
            db.execute_batch(&format!("BEGIN; {} PRAGMA user_version = 11; COMMIT;", book::TABLES)).map_err(why)?;
        }
        if version < 12 {
            // Who a note is for. What tells syncing about changes has to know of it too.
            db.execute_batch(&format!("BEGIN; ALTER TABLE notes ADD COLUMN people TEXT NOT NULL DEFAULT ''; {} PRAGMA user_version = 12; COMMIT;", book::triggers(false))).map_err(why)?;
        }
        if version < 13 {
            // What others did since somebody last looked. What came before this device had heard of all of a space is
            // not new, only new here.
            db.execute_batch("BEGIN;
                 ALTER TABLE came ADD COLUMN old INTEGER NOT NULL DEFAULT 0;
                 CREATE TABLE fresh (item INTEGER PRIMARY KEY, by_id INTEGER NOT NULL, at INTEGER NOT NULL, lines TEXT NOT NULL) STRICT;
                 CREATE TABLE seen (item INTEGER PRIMARY KEY, at INTEGER NOT NULL) STRICT;
                 PRAGMA user_version = 13;
                 COMMIT;").map_err(why)?;
        }
        if version < 14 {
            // How often an item went to another space, which says what is later when two spaces speak of it.
            db.execute_batch("BEGIN; ALTER TABLE known ADD COLUMN moves INTEGER NOT NULL DEFAULT 0; PRAGMA user_version = 14; COMMIT;").map_err(why)?;
        }
        if version < 15 {
            // What agents elsewhere did. The server has the lines too, and `untold` are those it doesn't have as they are here.
            db.execute_batch("BEGIN;
                 ALTER TABLE sync ADD COLUMN did INTEGER NOT NULL DEFAULT 0;
                 CREATE TABLE untold (id INTEGER PRIMARY KEY, n INTEGER NOT NULL) STRICT;
                 PRAGMA user_version = 15;
                 COMMIT;").map_err(why)?;
        }
        if version < 16 {
            // Calendars from elsewhere. They aren't synced, because the link to one is a secret.
            db.execute_batch("BEGIN;
                 CREATE TABLE calendars (
                   n INTEGER PRIMARY KEY, id INTEGER NOT NULL UNIQUE, name TEXT NOT NULL, url TEXT NOT NULL, color TEXT NOT NULL, off INTEGER NOT NULL,
                   tag TEXT NOT NULL, at INTEGER NOT NULL, body BLOB) STRICT;
                 PRAGMA user_version = 16;
                 COMMIT;").map_err(why)?;
        }
        if version < 17 {
            // Titles over folders in the sidebar.
            db.execute_batch("BEGIN; ALTER TABLE folders ADD COLUMN section INTEGER NOT NULL DEFAULT 0; PRAGMA user_version = 17; COMMIT;").map_err(why)?;
        }
        if version < 18 {
            // Folders that are projects.
            db.execute_batch("BEGIN; ALTER TABLE folders ADD COLUMN project TEXT; PRAGMA user_version = 18; COMMIT;").map_err(why)?;
        }
        if version < 19 {
            // People. A change to a card has to be synced too.
            db.execute_batch(&format!("BEGIN; ALTER TABLE notes ADD COLUMN card TEXT; {} PRAGMA user_version = 19; COMMIT;", book::triggers(false))).map_err(why)?;
        }
        if version < 20 {
            // Icons of spaces.
            db.execute_batch("BEGIN; ALTER TABLE spaces ADD COLUMN look TEXT NOT NULL DEFAULT ''; PRAGMA user_version = 20; COMMIT;").map_err(why)?;
        }
        if version < 21 {
            // Plugins, which are on this device only, and what they keep, which is synced.
            db.execute_batch(&format!("BEGIN;
                 CREATE TABLE plugins (n INTEGER PRIMARY KEY, id TEXT NOT NULL UNIQUE, state TEXT NOT NULL, data BLOB NOT NULL) STRICT;
                 CREATE TABLE kept (id INTEGER PRIMARY KEY, plugin TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL, at INTEGER NOT NULL) STRICT;
                 {} PRAGMA user_version = 21; COMMIT;", book::triggers(true))).map_err(why)?;
        }
        if version < 22 {
            // Everything that leaves this device is sealed from here on.
            db.execute_batch(&format!("BEGIN; {}", crate::sync::keys::TABLES)).map_err(why)?;
            crate::sync::keys::from_before(&db)?;
            db.execute_batch("PRAGMA user_version = 22; COMMIT;").map_err(why)?;
        }
        if version < 23 {
            // Private folders: a space can be in another one.
            db.execute_batch("BEGIN; ALTER TABLE spaces ADD COLUMN within INTEGER;
                 ALTER TABLE came ADD COLUMN bare INTEGER NOT NULL DEFAULT 0; UPDATE came SET bare = 1; PRAGMA user_version = 23; COMMIT;").map_err(why)?;
        }
        if version < 24 {
            // The due date of a project, and notes that say how it goes. Another device that was updated earlier may have written some
            // already, and this one kept them without knowing what they are.
            db.execute_batch(&format!("BEGIN; ALTER TABLE folders ADD COLUMN due INTEGER; ALTER TABLE notes ADD COLUMN said TEXT; {}
                 UPDATE folders SET due = (SELECT json_extract(k.data, '$.due') FROM known k WHERE k.item = folders.id) WHERE id IN (SELECT item FROM known WHERE json_extract(data, '$.due') IS NOT NULL);
                 {} PRAGMA user_version = 24; COMMIT;", book::triggers(true), book::UNREAD)).map_err(why)?;
        }
        if version < 25 {
            db.execute_batch("BEGIN; ALTER TABLE folders ADD COLUMN templates INTEGER NOT NULL DEFAULT 0;
                 UPDATE folders SET templates = 1 WHERE id IN (SELECT item FROM known WHERE json_extract(data, '$.templates'));
                 CREATE TABLE IF NOT EXISTS unread (item INTEGER PRIMARY KEY) STRICT; PRAGMA user_version = 25; COMMIT;").map_err(why)?;
        }
        if version < 26 {
            // How long an event goes on, how it comes back and when it reminds.
            db.execute_batch(&format!("BEGIN; ALTER TABLE notes ADD COLUMN times TEXT; {}
                 INSERT OR IGNORE INTO unread SELECT d.item FROM docs d JOIN notes n ON n.id = d.item WHERE n.day IS NOT NULL; PRAGMA user_version = 26; COMMIT;", book::triggers(true))).map_err(why)?;
        }
        if version < 27 {
            // Who is named in which line. An older version may have let such lines in without knowing what they are.
            let t = db.unchecked_transaction().map_err(why)?;
            t.execute_batch("CREATE TABLE IF NOT EXISTS mentions (
                   note INTEGER NOT NULL, block INTEGER NOT NULL, who INTEGER NOT NULL, said_by INTEGER NOT NULL, at INTEGER NOT NULL,
                   PRIMARY KEY (note, block, who, at),
                   FOREIGN KEY (note, block) REFERENCES blocks(note, id) ON DELETE CASCADE) STRICT, WITHOUT ROWID;").map_err(why)?;
            let some = t.prepare("SELECT note, id, text, marks FROM blocks WHERE instr(marks, 'sandstone://person/') > 0")
                .and_then(|mut q| q.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?))).and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>)).map_err(why)?;
            for (note, block, text, marks) in some {
                put_links(&t, note, block, &read_marks(&marks, &text)).map_err(why)?;
            }
            t.execute_batch("PRAGMA user_version = 27").map_err(why)?;
            t.commit().map_err(why)?;
        }
        if version < 28 {
            // Canvases in folders. Another device that was updated earlier may have put some there already. When somebody drew on one here
            // since, this device believes that it is in none, and only the detail that it doesn't know still says so. That is told once more.
            db.execute_batch("BEGIN; ALTER TABLE canvases ADD COLUMN folder INTEGER;
                 UPDATE canvases SET folder = (SELECT k.parent FROM known k WHERE k.item = canvases.id)
                   WHERE id IN (SELECT k.item FROM known k JOIN folders f ON f.id = k.parent JOIN canvases c ON c.id = k.item WHERE f.space IS c.space);
                 INSERT INTO changed (item, kind, n) SELECT c.id, 'canvas', (SELECT turn FROM sync) FROM canvases c JOIN known k ON k.item = c.id
                     JOIN folders f ON f.id = CAST(json_extract(k.data, '$.in') AS INTEGER) WHERE k.parent = 0 AND f.space IS c.space
                   ON CONFLICT (item) DO NOTHING;
                 UPDATE canvases SET folder = (SELECT CAST(json_extract(k.data, '$.in') AS INTEGER) FROM known k WHERE k.item = canvases.id)
                   WHERE folder IS NULL AND id IN (SELECT k.item FROM known k JOIN folders f ON f.id = CAST(json_extract(k.data, '$.in') AS INTEGER)
                     JOIN canvases c ON c.id = k.item WHERE k.parent = 0 AND f.space IS c.space);
                 PRAGMA user_version = 28; COMMIT;").map_err(why)?;
        }
        if version > 28 {
            return Err(format!("these notes were saved by a newer Sandstone (format {version})"));
        }
        // From here on a write is on the disk when it returns, and a killed app leaves a whole database behind.
        db.execute_batch("PRAGMA synchronous = FULL").map_err(why)?;
        let mut s = Sqlite { db, state: book::State::default(), drawings: None };
        s.first_words()?;
        Ok(s)
    }

    /// The first words of every note are written again, once, when this version makes them in another way than the one before.
    fn first_words(&mut self) -> Result<()> {
        if self.setting(PREVIEWS)?.is_some_and(|v| v == PREVIEWS_NOW) { return Ok(()) }
        let all: Vec<(i64, String)> = self.db.prepare("SELECT id, preview FROM notes").and_then(|mut q| q.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).and_then(Iterator::collect)).map_err(why)?;
        let mut new = Vec::new();
        for (id, was) in all {
            let mut lines = self.load(id as u64)?;
            lines.sort_by(|a, b| a.1.total_cmp(&b.1));
            let now = crate::doc::preview(lines.iter().map(|l| (l.0.kind, l.0.text.as_str())));
            if !lines.is_empty() && now != was { new.push((id, now)) }
        }
        let t = self.db.unchecked_transaction().map_err(why)?;
        for (id, now) in new { t.prepare_cached("UPDATE notes SET preview = ?2 WHERE id = ?1").and_then(|mut q| q.execute(params![id, now])).map_err(why)?; }
        t.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2", [PREVIEWS, PREVIEWS_NOW]).map_err(why)?;
        t.commit().map_err(why)
    }
}

impl Store for Sqlite {
    fn calendars(&mut self) -> Result<Vec<Kept>> {
        let mut q = self.db.prepare("SELECT id, name, url, color, off, tag, at FROM calendars ORDER BY n").map_err(why)?;
        let all = q.query_map([], |r| Ok(Kept { id: r.get::<_, i64>(0)? as u64, name: r.get(1)?, url: r.get(2)?, color: r.get(3)?, off: r.get(4)?, tag: r.get(5)?, at: r.get(6)? })).map_err(why)?;
        all.collect::<std::result::Result<_, _>>().map_err(why)
    }

    fn calendar(&mut self, id: u64) -> Result<Option<Vec<u8>>> {
        Ok(self.db.query_row("SELECT body FROM calendars WHERE id = ?1", [id as i64], |r| r.get(0)).optional().map_err(why)?.flatten())
    }

    fn put_calendar(&mut self, c: &Kept, body: Option<&[u8]>) -> Result<()> {
        self.db.execute("INSERT INTO calendars (id, name, url, color, off, tag, at, body) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
            ON CONFLICT (id) DO UPDATE SET name = ?2, url = ?3, color = ?4, off = ?5, tag = ?6, at = ?7, body = coalesce(?8, body)",
            params![c.id as i64, c.name, c.url, c.color, c.off, c.tag, c.at, body]).map_err(why)?;
        Ok(())
    }

    fn drop_calendar(&mut self, id: u64) -> Result<()> {
        self.db.execute("DELETE FROM calendars WHERE id = ?1", [id as i64]).map_err(why)?;
        Ok(())
    }

    fn own(&mut self) -> Result<Vec<book::Own>> {
        let mut q = self.db.prepare("SELECT id, plugin, key, value, at FROM kept ORDER BY plugin, key").map_err(why)?;
        q.query_map([], |r| Ok(book::Own { id: r.get::<_, i64>(0)? as u64, plugin: r.get(1)?, key: r.get(2)?, value: r.get(3)?, at: r.get(4)? })).and_then(Iterator::collect).map_err(why)
    }

    fn put_own(&mut self, o: &book::Own) -> Result<()> {
        self.db.execute(book::PUT_OWN, params![o.id as i64, o.plugin, o.key, o.value, o.at]).map(|_| ()).map_err(why)
    }

    fn drop_own(&mut self, id: u64) -> Result<()> {
        self.db.execute("DELETE FROM kept WHERE id = ?1", [id as i64]).map(|_| ()).map_err(why)
    }

    fn plugins(&mut self) -> Result<Vec<(String, String, Vec<u8>)>> {
        let mut q = self.db.prepare("SELECT id, state, data FROM plugins ORDER BY n").map_err(why)?;
        q.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).and_then(Iterator::collect).map_err(why)
    }

    fn put_plugin(&mut self, id: &str, state: &str, file: Option<&[u8]>) -> Result<()> {
        match file {
            Some(f) => self.db.execute("INSERT INTO plugins (id, state, data) VALUES (?1, ?2, ?3) ON CONFLICT (id) DO UPDATE SET state = ?2, data = ?3", params![id, state, f]),
            None => self.db.execute("UPDATE plugins SET state = ?2 WHERE id = ?1", [id, state]),
        }.map(|_| ()).map_err(why)
    }

    fn drop_plugin(&mut self, id: &str) -> Result<()> {
        self.db.execute("DELETE FROM plugins WHERE id = ?1", [id]).map(|_| ()).map_err(why)
    }

    fn sync(&mut self) -> Option<(&mut Connection, &mut book::State)> {
        Some((&mut self.db, &mut self.state))
    }

    fn list(&mut self) -> Result<Vec<Head>> {
        let mut q = self.db.prepare_cached("SELECT id, title, preview, created, edited, folder, pinned, trashed,
            tags, day, minute, status, place, picture, space, people, card, said, times FROM notes ORDER BY edited DESC, id").map_err(why)?;
        let rows = q.query_map([], |r| Ok(Head {
            id: r.get::<_, i64>(0)? as u64, title: r.get(1)?, preview: r.get(2)?, created: r.get(3)?, edited: r.get(4)?,
            folder: r.get::<_, Option<i64>>(5)?.map(|f| f as u64), pinned: r.get(6)?, trashed: r.get(7)?,
            tags: r.get_ref(8)?.as_str()?.split(' ').filter(|t| !t.is_empty()).map(str::to_owned).collect(),
            date: r.get::<_, Option<i64>>(9)?.map(|day| Ok::<_, rusqlite::Error>(Date { day, minute: r.get(10)? })).transpose()?,
            status: r.get(11)?, place: r.get(12)?, picture: r.get::<_, Option<i64>>(13)?.map(|p| p as u64),
            space: r.get::<_, Option<i64>>(14)?.map(|x| x as u64),
            people: given(r.get_ref(15)?.as_str()?), card: r.get_ref(16)?.as_str_or_null()?.map(|c| Box::new(Card::read(c))),
            update: r.get_ref(17)?.as_str_or_null()?.and_then(Update::read), times: r.get_ref(18)?.as_str_or_null()?.map(Times::read).unwrap_or_default(),
        })).map_err(why)?;
        rows.collect::<std::result::Result<_, _>>().map_err(why)
    }

    fn load(&mut self, id: u64) -> Result<Vec<(Data, f64)>> {
        let found = self.db.query_row("SELECT 1 FROM notes WHERE id = ?1", [id as i64], |_| Ok(())).optional().map_err(why)?;
        if found.is_none() {
            return Err("this note is gone".into());
        }
        let mut q = self.db.prepare_cached("SELECT id, pos, kind, text, marks FROM blocks WHERE note = ?1").map_err(why)?;
        let rows = q.query_map([id as i64], |r| {
            let (kind, text, marks): (String, String, String) = (r.get(2)?, r.get(3)?, r.get(4)?);
            let (text, marks) = read_words(&self.db, text, &marks)?;
            Ok((Data { id: r.get::<_, i64>(0)? as u64, kind: read_kind(&kind), text, marks }, r.get(1)?))
        }).map_err(why)?;
        rows.collect::<std::result::Result<_, _>>().map_err(why)
    }

    fn mentions(&mut self, id: u64) -> Result<Vec<u64>> {
        let mut q = self.db.prepare_cached("SELECT DISTINCT note FROM links WHERE target = ?1 AND note <> ?1").map_err(why)?;
        q.query_map([id as i64], |r| r.get::<_, i64>(0).map(|n| n as u64)).and_then(Iterator::collect).map_err(why)
    }

    fn named(&mut self, id: u64) -> Result<Vec<Named>> {
        let mut q = self.db.prepare_cached("SELECT b.note, b.id, b.kind, b.text, b.marks, b.pos FROM links l JOIN blocks b ON b.note = l.note AND b.id = l.block
            JOIN notes n ON n.id = b.note WHERE l.target = ?1 AND l.note <> ?1 AND n.trashed IS NULL ORDER BY n.edited DESC, b.note, b.pos").map_err(why)?;
        let mut around = self.db.prepare_cached("SELECT text, marks, kind FROM blocks WHERE note = ?1 AND pos >= ?2 ORDER BY pos LIMIT ?3").map_err(why)?;
        let mut before = self.db.prepare_cached("SELECT pos FROM blocks WHERE note = ?1 AND pos <= ?2 ORDER BY pos DESC LIMIT 1 OFFSET ?3").map_err(why)?;
        let rows = q.query_map([id as i64], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, r.get::<_, f64>(5)?))).map_err(why)?;
        let mut out: Vec<Named> = Vec::new();
        let mut row_of: Option<(i64, f64)> = None;
        for x in rows {
            let (note, block, kind, text, marks, pos) = x.map_err(why)?;
            let kind = read_kind(&kind);
            let mut said = read_words(&self.db, text, &marks).map_err(why)?.0;
            if let Kind::Cell(c) = kind {
                let start: f64 = before.query_row(params![note, pos, i64::from(c.col)], |r| r.get(0)).optional().map_err(why)?.unwrap_or(pos);
                if row_of.replace((note, start)) == Some((note, start)) { continue }
                let cells = around.query_map(params![note, start, i64::from(c.cols)], |r| read_words(&self.db, r.get(0)?, r.get_ref(1)?.as_str()?).map(|w| w.0)).and_then(Iterator::collect::<rusqlite::Result<Vec<String>>>).map_err(why)?;
                said = cells.iter().map(|c| c.trim()).filter(|c| !c.is_empty()).collect::<Vec<_>>().join(", ");
            }
            out.push(Named { note: note as u64, block: block as u64, text: said.trim().to_owned(), open: matches!(kind, Kind::Todo { done: false, .. }) });
        }
        Ok(out)
    }

    fn save_all(&mut self, all: &[Save]) -> Result<()> {
        let t = self.db.transaction().map_err(why)?;
        for save in all {
            let h = &save.head;
            let note = h.id as i64;
            if !save.changes.is_empty() {
                // Before what is there is written over.
                keep_if_due(&t, note, h.edited, save.changes.removed.len()).map_err(why)?;
            }
            // Notes that link here say the new title from now on, so searching has to read them again.
            if title_of(&t, note).map_err(why)?.is_some_and(|was| was != h.title) {
                t.prepare_cached("UPDATE notes SET indexed = 0 WHERE indexed = 1 AND id IN (SELECT note FROM links WHERE target = ?1)")
                    .and_then(|mut q| q.execute([note])).map_err(why)?;
            }
            put_head(&t, h).map_err(why)?;
            if !save.changes.is_empty() {
                t.prepare_cached("UPDATE notes SET indexed = 0 WHERE id = ?1 AND indexed = 1").and_then(|mut q| q.execute([note])).map_err(why)?;
            }
            let mut gone = t.prepare_cached("DELETE FROM blocks WHERE note = ?1 AND id = ?2").map_err(why)?;
            for id in &save.changes.removed {
                gone.execute(params![note, *id as i64]).map_err(why)?;
            }
            let mut put = t.prepare_cached(
                "INSERT INTO blocks (note, id, pos, kind, text, marks) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                 ON CONFLICT (note, id) DO UPDATE SET pos = ?3, kind = ?4, text = ?5, marks = ?6",
            ).map_err(why)?;
            for (d, pos) in &save.changes.written {
                let marks = write_marks(&t, d).map_err(why)?;
                put.execute(params![note, d.id as i64, pos, write_kind(d.kind), d.text, marks]).map_err(why)?;
                put_links(&t, note, d.id as i64, &d.marks).map_err(why)?;
            }
        }
        t.commit().map_err(why)
    }

    fn versions(&mut self, note: u64) -> Result<Vec<i64>> {
        let mut q = self.db.prepare_cached("SELECT at FROM versions WHERE note = ?1 ORDER BY at").map_err(why)?;
        q.query_map([note as i64], |r| r.get(0)).and_then(Iterator::collect).map_err(why)
    }

    fn version(&mut self, note: u64, at: i64) -> Result<Vec<Data>> {
        let body: Vec<u8> = self.db.query_row("SELECT body FROM versions WHERE note = ?1 AND at = ?2", params![note as i64, at], |r| r.get(0)).map_err(why)?;
        let mut q = self.db.prepare_cached("SELECT block, kind, text, marks FROM old_blocks WHERE id = ?1").map_err(why)?;
        parts(&body).map(|id| q.query_row([id], |r| {
            let (kind, text, marks): (String, String, String) = (r.get(1)?, r.get(2)?, r.get(3)?);
            let (text, marks) = read_words(&self.db, text, &marks)?;
            Ok(Data { id: r.get::<_, i64>(0)? as u64, kind: read_kind(&kind), text, marks })
        }).map_err(why)).collect()
    }

    fn keep(&mut self, note: u64) -> Result<()> {
        let t = self.db.transaction().map_err(why)?;
        keep_as_was(&t, note as i64).map_err(why)?;
        t.commit().map_err(why)
    }

    fn attached(&mut self) -> Result<Vec<Attached>> {
        let mut q = self.db.prepare_cached("SELECT b.note, b.kind, b.text, b.marks FROM blocks b JOIN notes n ON n.id = b.note
            WHERE b.kind >= 'file ' AND b.kind < 'file!' AND n.trashed IS NULL ORDER BY n.edited DESC, b.note, b.pos").map_err(why)?;
        let rows = q.query_map([], |r| {
            let (kind, text, marks): (String, String, String) = (r.get(1)?, r.get(2)?, r.get(3)?);
            Ok((r.get::<_, i64>(0)? as u64, read_kind(&kind), read_words(&self.db, text, &marks)?.0))
        }).map_err(why)?;
        let mut out = Vec::new();
        for x in rows {
            if let (note, Kind::File(file), name) = x.map_err(why)? { out.push(Attached { note, name, file }) }
        }
        Ok(out)
    }

    fn named_people(&mut self) -> Result<Vec<Mention>> {
        let mut q = self.db.prepare_cached("SELECT m.note, m.block, m.who, m.said_by, m.at, b.text, b.marks FROM mentions m JOIN blocks b ON b.note = m.note AND b.id = m.block
            JOIN notes n ON n.id = m.note WHERE n.trashed IS NULL ORDER BY m.at DESC").map_err(why)?;
        q.query_map([], |r| {
            let words = read_words(&self.db, r.get(5)?, r.get_ref(6)?.as_str()?)?.0;
            Ok(Mention { note: r.get::<_, i64>(0)? as u64, block: r.get::<_, i64>(1)? as u64, to: mention::To { who: r.get(2)?, by: r.get(3)?, at: r.get(4)? }, words: words.trim().to_owned() })
        }).and_then(Iterator::collect).map_err(why)
    }

    fn ticks(&mut self) -> Result<Vec<Tick>> {
        // Every line of the notes that have one, because what is between them says which are parts of others.
        let is = "((b.kind >= 'todo ' AND b.kind < 'todo!') OR (b.kind >= 'done ' AND b.kind < 'done!'))";
        let mut q = self.db.prepare_cached(&format!("SELECT b.note, b.id, b.pos, b.kind, iif({is}, b.text, ''), iif({is}, b.marks, '') FROM blocks b
            WHERE b.note IN (SELECT b.note FROM blocks b JOIN notes n ON n.id = b.note WHERE {is} AND n.trashed IS NULL) ORDER BY b.note, b.pos")).map_err(why)?;
        let rows = q.query_map([], |r| {
            let (kind, text, marks): (String, String, String) = (r.get(3)?, r.get(4)?, r.get(5)?);
            let (text, marks) = read_words(&self.db, text, &marks)?;
            Ok(Tick { note: r.get::<_, i64>(0)? as u64, data: Data { id: r.get::<_, i64>(1)? as u64, kind: read_kind(&kind), text, marks }, pos: r.get(2)?, gap: None })
        }).map_err(why)?;
        let (mut out, mut gap, mut last): (Vec<Tick>, Option<Kind>, u64) = (Vec::new(), None, 0);
        for x in rows {
            let mut x = x.map_err(why)?;
            if x.note != last {
                (gap, last) = (None, x.note);
            }
            if matches!(x.data.kind, Kind::Todo { .. }) {
                x.gap = gap.take();
                out.push(x);
                continue;
            }
            gap = match (gap, x.data.kind.level()) {
                (Some(g), Some(l)) if g.level().is_none_or(|m| m <= l) => Some(g),
                (_, Some(_)) => Some(x.data.kind),
                (_, None) => Some(Kind::Text),
            };
        }
        Ok(out)
    }

    fn append(&mut self, head: &Head, d: &Data) -> Result<()> {
        let last: Option<f64> = self.db.query_row("SELECT max(pos) FROM blocks WHERE note = ?1", [head.id as i64], |r| r.get(0)).map_err(why)?;
        self.save_all(&[Save { head: head.clone(), changes: Changes { written: vec![(d.clone(), last.unwrap_or(0.0) + 1.0)], removed: Vec::new() } }])
    }

    fn canvases(&mut self) -> Result<Vec<Canvas>> {
        let mut q = self.db.prepare("SELECT id, name, space, pos, folder FROM canvases ORDER BY pos, id").map_err(why)?;
        q.query_map([], |r| Ok(Canvas { id: r.get::<_, i64>(0)? as u64, name: r.get(1)?, space: r.get::<_, Option<i64>>(2)?.map(|x| x as u64), pos: r.get(3)?, folder: r.get::<_, Option<i64>>(4)?.map(|x| x as u64) }))
            .and_then(Iterator::collect).map_err(why)
    }

    fn put_canvas(&mut self, c: &Canvas) -> Result<()> {
        put_canvas_in(&self.db, c).map_err(why)
    }

    fn put_comment(&mut self, c: &book::Comment) -> Result<()> {
        self.db.execute("INSERT INTO comments (id, note, by_id, at, data) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT (id) DO UPDATE SET data = ?5",
            params![c.id as i64, c.note as i64, c.by, c.at, crate::sync::shape::joined(&c.data)]).map(|_| ()).map_err(why)
    }

    fn put_seen(&mut self, all: &[(u64, i64)]) -> Result<()> {
        book::put_seen(&self.db, all)
    }

    fn drop_comment(&mut self, id: u64) -> Result<()> {
        self.db.execute("DELETE FROM comments WHERE id = ?1", [id as i64]).map(|_| ()).map_err(why)
    }

    fn drop_canvas(&mut self, id: u64) -> Result<()> {
        self.db.execute("DELETE FROM comments WHERE note = ?1", [id as i64]).map_err(why)?;
        self.db.execute("DELETE FROM canvases WHERE id = ?1", [id as i64]).map(|_| ()).map_err(why)
    }

    fn things(&mut self, canvas: u64) -> Result<Vec<Thing>> {
        let mut q = self.db.prepare_cached("SELECT id, pos, data FROM things WHERE canvas = ?1 ORDER BY pos, id").map_err(why)?;
        let rows = q.query_map([canvas as i64], |r| Ok(Thing::read(r.get::<_, i64>(0)? as u64, r.get(1)?, r.get_ref(2)?.as_str()?))).map_err(why)?;
        rows.filter_map(rusqlite::Result::transpose).collect::<std::result::Result<_, _>>().map_err(why)
    }

    fn put_things(&mut self, canvas: u64, put: &[Thing], gone: &[u64]) -> Result<()> {
        let t = self.db.transaction().map_err(why)?;
        for id in gone {
            t.prepare_cached("DELETE FROM things WHERE canvas = ?1 AND id = ?2").and_then(|mut q| q.execute(params![canvas as i64, *id as i64])).map_err(why)?;
        }
        for x in put {
            // The canvas may have been removed since.
            t.prepare_cached("INSERT INTO things (canvas, id, pos, data) SELECT ?1, ?2, ?3, ?4 WHERE EXISTS (SELECT 1 FROM canvases WHERE id = ?1)
                ON CONFLICT (canvas, id) DO UPDATE SET pos = ?3, data = ?4").and_then(|mut q| q.execute(params![canvas as i64, x.id as i64, x.pos, x.write()])).map_err(why)?;
        }
        t.commit().map_err(why)
    }

    fn dids(&mut self, since: i64) -> Result<Vec<Did>> {
        self.db.execute("DELETE FROM dids WHERE at < ?1", [since]).map_err(why)?;
        let mut q = self.db.prepare_cached("SELECT id, at, who, acts, words, place, no, read, back FROM dids ORDER BY at DESC, id DESC LIMIT 1000").map_err(why)?;
        let rows = q.query_map([], |r| Ok(Did {
            id: r.get::<_, i64>(0)? as u64, at: r.get(1)?, who: r.get(2)?, acts: r.get(3)?, words: r.get(4)?, place: r.get(5)?, no: r.get(6)?,
            read: r.get::<_, i64>(7)? as usize, back: match r.get::<_, i64>(8)? { 1 => Back::Can, 2 => Back::Undone, _ => Back::None }, undo: None,
        })).map_err(why)?;
        rows.collect::<std::result::Result<_, _>>().map_err(why)
    }

    fn put_did(&mut self, d: &Did) -> Result<()> {
        self.db.prepare_cached("INSERT INTO dids (id, at, who, acts, words, place, no, read, back, undo) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
            ON CONFLICT (id) DO UPDATE SET at = ?2, acts = ?4, words = ?5, place = ?6, no = ?7, read = ?8, back = ?9, undo = coalesce(?10, undo)")
            .and_then(|mut q| q.execute(params![d.id as i64, d.at, d.who, d.acts, d.words, d.place, d.no, d.read as i64, d.back as i64, d.undo])).map_err(why)?;
        if d.who.starts_with('@') {
            self.db.prepare_cached("INSERT INTO untold (id, n) VALUES (?1, 1) ON CONFLICT (id) DO UPDATE SET n = n + 1").and_then(|mut q| q.execute([d.id as i64])).map_err(why)?;
        }
        Ok(())
    }

    fn did_undo(&mut self, id: u64) -> Result<Option<String>> {
        self.db.query_row("SELECT undo FROM dids WHERE id = ?1", [id as i64], |r| r.get(0)).optional().map(Option::flatten).map_err(why)
    }

    fn delete(&mut self, id: u64) -> Result<()> {
        let t = self.db.transaction().map_err(why)?;
        t.execute("DELETE FROM words WHERE rowid = ?1", [id as i64]).map_err(why)?;
        t.execute("DELETE FROM comments WHERE note = ?1", [id as i64]).map_err(why)?;
        t.execute("DELETE FROM notes WHERE id = ?1", [id as i64]).map_err(why)?;
        t.commit().map_err(why)
    }

    fn forget(&mut self, notes: &[u64], folders: &[u64]) -> Result<()> {
        let t = self.db.transaction().map_err(why)?;
        for (sql, ids) in [("DELETE FROM words WHERE rowid = ?1", notes), ("DELETE FROM comments WHERE note = ?1", notes), ("DELETE FROM notes WHERE id = ?1", notes), ("DELETE FROM folders WHERE id = ?1", folders)] {
            let mut q = t.prepare(sql).map_err(why)?;
            for id in ids {
                q.execute([*id as i64]).map_err(why)?;
            }
        }
        t.commit().map_err(why)
    }

    fn put_file(&mut self, id: u64, bytes: &[u8]) -> Result<()> {
        self.db.execute("INSERT OR IGNORE INTO files (id, size, data) VALUES (?1, ?2, ?3)", params![id as i64, bytes.len() as i64, bytes])
            .map(|_| ()).map_err(why)
    }

    fn file(&mut self, id: u64) -> Result<Vec<u8>> {
        use rusqlite::OptionalExtension;
        self.db.query_row("SELECT data FROM files WHERE id = ?1", [id as i64], |r| r.get(0)).optional().map_err(why)?.ok_or_else(|| MISSING.into())
    }

    fn sweep(&mut self) -> Result<()> {
        let have: Vec<i64> = {
            let mut q = self.db.prepare("SELECT id FROM files").map_err(why)?;
            q.query_map([], |r| r.get(0)).and_then(Iterator::collect).map_err(why)?
        };
        if have.is_empty() {
            return Ok(());
        }
        let shown: std::collections::HashSet<i64> = {
            let mut q = self.db.prepare("SELECT kind FROM blocks WHERE (kind >= 'picture ' AND kind < 'picture!') OR (kind >= 'file ' AND kind < 'file!')
                UNION SELECT kind FROM old_blocks WHERE (kind >= 'picture ' AND kind < 'picture!') OR (kind >= 'file ' AND kind < 'file!')").map_err(why)?;
            let kinds = q.query_map([], |r| r.get::<_, String>(0)).and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>).map_err(why)?;
            // One that can't be read is a reason to keep everything, not to throw something away.
            let files = kinds.iter().map(|k| match read_kind(k) {
                Kind::Picture(p) => Some(p.file as i64),
                Kind::File(a) => Some(a.file as i64),
                _ => None,
            }).collect::<Option<_>>();
            let Some(mut files) = files else { return Ok(()) };
            let files: &mut std::collections::HashSet<i64> = &mut files;
            let mut q = self.db.prepare("SELECT data FROM things WHERE data LIKE '%\"file\"%'").map_err(why)?;
            let drawn = q.query_map([], |r| r.get::<_, String>(0)).and_then(Iterator::collect::<rusqlite::Result<Vec<_>>>).map_err(why)?;
            files.extend(drawn.iter().filter_map(|d| crate::apps::canvas::file_of(d)).map(|f| f as i64));
            std::mem::take(files)
        };
        for id in have.iter().filter(|id| !shown.contains(id)) {
            self.db.execute("DELETE FROM files WHERE id = ?1", [id]).map_err(why)?;
        }
        Ok(())
    }

    fn folders(&mut self) -> Result<Vec<Folder>> {
        let mut q = self.db.prepare("SELECT id, name, parent, pos, color, columns, space, section, project, due, templates FROM folders ORDER BY pos, id").map_err(why)?;
        let rows = q.query_map([], |r| Ok(Folder {
            id: r.get::<_, i64>(0)? as u64, name: r.get(1)?, parent: r.get::<_, Option<i64>>(2)?.map(|p| p as u64), pos: r.get(3)?, color: r.get(4)?,
            columns: r.get::<_, Option<String>>(5)?.map(|c| stage::read(&c)).filter(|c| !c.is_empty()),
            space: r.get::<_, Option<i64>>(6)?.map(|x| x as u64), section: r.get(7)?, project: r.get::<_, Option<String>>(8)?.map(|x| Health::read(&x)), due: r.get(9)?, templates: r.get(10)?,
        })).map_err(why)?;
        rows.collect::<std::result::Result<_, _>>().map_err(why)
    }

    fn put_folder(&mut self, f: &Folder) -> Result<()> {
        put_folder_in(&self.db, f).map_err(why)
    }

    fn drop_folder(&mut self, id: u64) -> Result<()> {
        self.db.execute("DELETE FROM folders WHERE id = ?1", [id as i64]).map(|_| ()).map_err(why)
    }

    fn spaces(&mut self) -> Result<Vec<Space>> {
        let mut q = self.db.prepare("SELECT id, name, pos, look, within FROM spaces ORDER BY pos, id").map_err(why)?;
        q.query_map([], |r| Ok(Space { id: r.get::<_, i64>(0)? as u64, name: r.get(1)?, pos: r.get(2)?, look: r.get(3)?, within: r.get::<_, Option<i64>>(4)?.map(|x| x as u64) })).and_then(Iterator::collect).map_err(why)
    }

    fn put_space(&mut self, x: &Space) -> Result<()> {
        self.db.execute(crate::sync::book::PUT_SPACE,
            params![x.id as i64, x.name, x.pos, x.look, x.within.map(|w| w as i64)]).map(|_| ()).map_err(why)
    }

    fn drop_space(&mut self, id: u64) -> Result<()> {
        self.db.execute("DELETE FROM spaces WHERE id = ?1", [id as i64]).map(|_| ()).map_err(why)
    }

    fn setting(&mut self, key: &str) -> Result<Option<String>> {
        self.db.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional().map_err(why)
    }

    fn put_setting(&mut self, key: &str, value: &str) -> Result<()> {
        self.db.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = ?2", [key, value])
            .map(|_| ()).map_err(why)
    }

    fn index(&mut self) -> Result<bool> {
        let t = self.db.transaction().map_err(why)?;
        let ids: Vec<i64> = {
            let mut q = t.prepare_cached("SELECT id FROM notes WHERE indexed = 0 LIMIT 200").map_err(why)?;
            q.query_map([], |r| r.get(0)).and_then(Iterator::collect).map_err(why)?
        };
        for id in &ids {
            let (title, tags): (String, String) = t.query_row("SELECT title, tags FROM notes WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(why)?;
            // A tag finds its notes too.
            let body = words::fold(&format!("{} {tags}", body(&t, *id)?));
            t.prepare_cached("DELETE FROM words WHERE rowid = ?1").and_then(|mut q| q.execute([id])).map_err(why)?;
            t.prepare_cached("INSERT INTO words (rowid, title, body) VALUES (?1, ?2, ?3)")
                .and_then(|mut q| q.execute(params![id, words::fold(&title), body])).map_err(why)?;
            t.prepare_cached("UPDATE notes SET indexed = 1 WHERE id = ?1").and_then(|mut q| q.execute([id])).map_err(why)?;
        }
        t.commit().map_err(why)?;
        Ok(ids.len() == 200)
    }

    fn search(&mut self, query: &str, most: usize, within: &Shown) -> Result<(Vec<Hit>, usize, usize)> {
        let terms = words::terms(query);
        if terms.is_empty() {
            return Ok((Vec::new(), 0, 0));
        }
        while self.index()? {}
        let ask: Vec<String> = terms.iter().map(|t| format!("\"{t}\"*")).collect();
        // Djordje is Đorđe too. What is left of a short one is the beginning of many words, so that counts only in a title, where it can be looked at.
        let more: Vec<Vec<String>> = terms.iter().map(|t| words::others(t)).collect();
        let short = more.iter().flatten().any(|m| m.chars().count() < 4);
        let wide = more.iter().any(|m| !m.is_empty()).then(|| ask.iter().zip(&more).map(|(a, m)| format!("({})", std::iter::once(a.clone()).chain(m.iter().map(|m| format!("\"{m}\"*"))).collect::<Vec<_>>().join(" OR "))).collect::<Vec<_>>().join(" AND "));
        let mut q = self.db.prepare_cached(
            "SELECT n.id, n.title, n.edited, n.space FROM words JOIN notes n ON n.id = words.rowid WHERE words MATCH ?1 AND n.trashed IS NULL",
        ).map_err(why)?;
        let mut others = 0;
        let mut all: Vec<(u32, i64, i64, String)> = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (ask, again) in std::iter::once((ask.join(" "), false)).chain(wide.map(|w| (w, true))) {
            let mut found = q.query([ask]).map_err(why)?;
            while let Some(r) = found.next().map_err(why)? {
                let id: i64 = r.get(0).map_err(why)?;
                if !seen.insert(id) { continue }
                let title: String = r.get(1).map_err(why)?;
                if again && short && terms.iter().any(|t| words::find(&title, std::slice::from_ref(t)).is_empty()) { continue }
                if !within.has(r.get::<_, Option<i64>>(3).map_err(why)?.map(|x| x as u64)) {
                    others += 1;
                    continue;
                }
                all.push((words::score(&title, &terms), r.get(2).map_err(why)?, id, title));
            }
        }
        let total = all.len();
        all.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)));
        all.truncate(most);
        let hits = all.into_iter().map(|(_, _, id, title)| {
            let (line, line_marks) = words::line_around(&body(&self.db, id)?, &terms, 110);
            Ok(Hit { id: id as u64, title_marks: words::find(&title, &terms), title, line, line_marks })
        });
        Ok((hits.collect::<Result<_>>()?, total, others))
    }

    fn search_drawn(&mut self, query: &str, most: usize, within: &Shown) -> Result<(Vec<Drawn>, usize, usize)> {
        let terms = words::terms(query);
        if terms.is_empty() {
            return Ok((Vec::new(), 0, 0));
        }
        // Read once, and again when anything was written since.
        let now = self.db.total_changes();
        if self.drawings.as_ref().is_none_or(|d| d.0 != now) {
            let mut all = Vec::new();
            for c in self.canvases()? {
                let said = self.things(c.id)?.iter().map(|t| (t.id, t.said())).filter(|t| !t.1.is_empty()).collect();
                all.push((c, said));
            }
            self.drawings = Some((now, all));
        }
        let (mut out, mut others) = (Vec::new(), 0);
        for (c, said) in self.drawings.iter().flat_map(|d| &d.1) {
            let has = |s: &str| terms.iter().map(|t| !words::find(s, std::slice::from_ref(t)).is_empty()).collect::<Vec<_>>();
            let mut there = has(&c.name);
            let mut best: Option<(usize, &(u64, String))> = None;
            for t in said {
                let h = has(&t.1);
                let n = h.iter().filter(|x| **x).count();
                there.iter_mut().zip(h).for_each(|(a, b)| *a |= b);
                if n > best.map_or(0, |b| b.0) {
                    best = Some((n, t));
                }
            }
            if !there.iter().all(|x| *x) {
                continue;
            }
            if !within.has(c.space) {
                others += 1;
                continue;
            }
            let (line, line_marks) = best.map(|b| words::line_around(&b.1.1, &terms, 110)).unwrap_or_default();
            out.push((words::score(&c.name, &terms), Drawn { id: c.id, name_marks: words::find(&c.name, &terms), name: c.name.clone(), thing: best.map(|b| b.1.0), line, line_marks }));
        }
        out.sort_by_key(|x| std::cmp::Reverse(x.0));
        let total = out.len();
        out.truncate(most);
        Ok((out.into_iter().map(|x| x.1).collect(), total, others))
    }
}

/// Those a note is for, as they are kept: 12:7:1798268759, with a space between them.
pub(crate) fn given(s: &str) -> Vec<Given> {
    s.split(' ').filter_map(|g| {
        let mut n = g.split(':').map(|n| n.parse().unwrap_or(0));
        Some(Given { who: n.next().filter(|w| *w != 0)?, by: n.next().unwrap_or(0), at: n.next().unwrap_or(0) })
    }).collect()
}

pub(crate) fn together(all: &[Given]) -> String {
    all.iter().map(|g| format!("{}:{}:{}", g.who, g.by, g.at)).collect::<Vec<_>>().join(" ")
}

/// Writes the line of a note in the list.
pub(crate) fn put_head(db: &Connection, h: &Head) -> rusqlite::Result<()> {
    db.prepare_cached(
        "INSERT INTO notes (id, title, preview, created, edited, folder, pinned, trashed, tags, day, minute, status, place, picture, space, people, card, said, times)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)
         ON CONFLICT (id) DO UPDATE SET title = ?2, preview = ?3, edited = ?5, folder = ?6, pinned = ?7, trashed = ?8,
           indexed = CASE WHEN tags = ?9 THEN indexed ELSE 0 END, tags = ?9, day = ?10, minute = ?11, status = ?12, place = ?13, picture = ?14, space = ?15, people = ?16, card = ?17, said = ?18, times = ?19",
    ).and_then(|mut q| q.execute(params![h.id as i64, h.title, h.preview, h.created, h.edited, h.folder.map(|f| f as i64), h.pinned, h.trashed,
        h.tags.join(" "), h.date.map(|d| d.day), h.date.and_then(|d| d.minute), h.status, h.place, h.picture.map(|p| p as i64), h.space.map(|x| x as i64), together(&h.people), h.card.as_ref().map(|c| c.write()), h.update.map(Update::write), h.times.write()])).map(|_| ())
}

pub(crate) fn put_folder_in(db: &Connection, f: &Folder) -> rusqlite::Result<()> {
    db.prepare_cached(
        "INSERT INTO folders (id, name, parent, pos, color, columns, space, section, project, due, templates) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
         ON CONFLICT (id) DO UPDATE SET name = ?2, parent = ?3, pos = ?4, color = ?5, columns = ?6, space = ?7, section = ?8, project = ?9, due = ?10, templates = ?11",
    ).and_then(|mut q| q.execute(params![f.id as i64, f.name, f.parent.map(|p| p as i64), f.pos, f.color, f.columns.as_deref().map(stage::write), f.space.map(|x| x as i64), f.section, f.project.map(Health::write), f.due, f.templates])).map(|_| ())
}

pub(crate) fn put_canvas_in(db: &Connection, c: &Canvas) -> rusqlite::Result<()> {
    db.prepare_cached("INSERT INTO canvases (id, name, space, pos, folder) VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT (id) DO UPDATE SET name = ?2, space = ?3, pos = ?4, folder = ?5")
        .and_then(|mut q| q.execute(params![c.id as i64, c.name, c.space.map(|x| x as i64), c.pos, c.folder.map(|f| f as i64)])).map(|_| ())
}

/// How long somebody writes before what was there is kept, in seconds.
const EVERY: i64 = 600;

/// Makes the note as it is on the disk a version.
pub(crate) fn keep_as_was(db: &Connection, note: i64) -> rusqlite::Result<()> {
    let edited: Option<i64> = db.query_row("SELECT edited FROM notes WHERE id = ?1", [note], |r| r.get(0)).optional()?;
    edited.map_or(Ok(()), |at| keep(db, note, at))
}

/// Keeps a note as it was before a write at `now`, when enough time has passed or much of it is about to go.
pub(crate) fn keep_if_due(db: &Connection, note: i64, now: i64, removed: usize) -> rusqlite::Result<()> {
    let was: Option<(i64, i64)> = db.prepare_cached("SELECT created, edited FROM notes WHERE id = ?1")?.query_row([note], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    let Some((created, edited)) = was else { return Ok(()) };
    let last: Option<i64> = db.prepare_cached("SELECT max(at) FROM versions WHERE note = ?1")?.query_row([note], |r| r.get(0))?;
    if last.is_some_and(|l| l >= edited) || (now - last.unwrap_or(created) < EVERY && removed < 3) {
        return Ok(());
    }
    keep(db, note, edited)
}

fn keep(db: &Connection, note: i64, at: i64) -> rusqlite::Result<()> {
    use std::hash::{Hash, Hasher};
    let mut q = db.prepare_cached("SELECT id, kind, text, marks FROM blocks WHERE note = ?1 ORDER BY pos")?;
    let blocks: Vec<(i64, String, String, String)> = q.query_map([note], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?.collect::<rusqlite::Result<_>>()?;
    if blocks.iter().all(|b| b.2.is_empty() && !read_kind(&b.1).solid()) {
        return Ok(());
    }
    let mut same = db.prepare_cached("SELECT id FROM old_blocks WHERE note = ?1 AND hash = ?2 AND block = ?3 AND kind = ?4 AND text = ?5 AND marks = ?6")?;
    let mut put = db.prepare_cached("INSERT INTO old_blocks (note, hash, block, kind, text, marks) VALUES (?1, ?2, ?3, ?4, ?5, ?6)")?;
    let mut body = Vec::with_capacity(blocks.len() * 8);
    for (block, kind, text, marks) in &blocks {
        let mut h = std::hash::DefaultHasher::new();
        (block, kind, text, marks).hash(&mut h);
        let all = params![note, h.finish() as i64, block, kind, text, marks];
        let id = match same.query_row(all, |r| r.get::<_, i64>(0)).optional()? {
            Some(id) => id,
            None => put.insert(all)?,
        };
        body.extend_from_slice(&id.to_le_bytes());
    }
    db.prepare_cached("INSERT OR REPLACE INTO versions (note, at, body) VALUES (?1, ?2, ?3)")?.execute(params![note, at, body])?;
    // The last day keeps all of them, the month before it one an hour, and what is older one a day.
    let gone = db.prepare_cached(
        "DELETE FROM versions WHERE note = ?1 AND at < ?2 - 86400 AND at NOT IN (
           SELECT max(at) FROM versions WHERE note = ?1 GROUP BY CASE WHEN at < ?2 - 2592000 THEN at / 86400 ELSE 1000000000 + at / 3600 END)",
    )?.execute(params![note, at])?;
    if gone > 0 {
        let mut q = db.prepare_cached("SELECT body FROM versions WHERE note = ?1")?;
        let mut used = std::collections::HashSet::new();
        for body in q.query_map([note], |r| r.get::<_, Vec<u8>>(0))? {
            used.extend(parts(&body?));
        }
        let have: Vec<i64> = db.prepare_cached("SELECT id FROM old_blocks WHERE note = ?1")?.query_map([note], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
        let mut drop = db.prepare_cached("DELETE FROM old_blocks WHERE id = ?1")?;
        for id in have.iter().filter(|id| !used.contains(id)) {
            drop.execute([id])?;
        }
    }
    Ok(())
}

/// The ids in the body of a version.
fn parts(body: &[u8]) -> impl Iterator<Item = i64> + '_ {
    body.chunks_exact(8).map(|c| i64::from_le_bytes(c.try_into().expect("eight bytes")))
}

/// The words under a note's title, in one line.
fn body(db: &Connection, note: i64) -> Result<String> {
    let mut q = db.prepare_cached("SELECT text, marks FROM blocks WHERE note = ?1 AND kind <> 'title' AND kind <> 'dash' AND text <> '' ORDER BY pos").map_err(why)?;
    let mut rows = q.query([note]).map_err(why)?;
    let mut out = String::new();
    while let Some(r) = rows.next().map_err(why)? {
        // Lines that don't end a sentence themselves read better with a full stop between them.
        match out.trim_end().chars().next_back() {
            None => {}
            Some(c) if c.is_alphanumeric() => out.push_str(". "),
            Some(_) => out.push(' '),
        }
        let marks = r.get_ref(1).and_then(|v| Ok(v.as_str()?)).map_err(why)?;
        if marks.lines().any(|m| m.starts_with("n ")) {
            out.push_str(&read_words(db, r.get(0).map_err(why)?, marks).map_err(why)?.0);
        } else {
            out.push_str(r.get_ref(0).and_then(|v| Ok(v.as_str()?)).map_err(why)?);
        }
    }
    Ok(out.replace(['\n', '\t'], " "))
}

pub(crate) fn write_kind(k: Kind) -> String {
    match k {
        Kind::Title => "title".into(),
        Kind::Text => "text".into(),
        Kind::Heading => "h2".into(),
        Kind::Subheading => "h3".into(),
        Kind::Bullet(l) => format!("bullet {l}"),
        Kind::Number(l) => format!("number {l}"),
        Kind::Todo { level, done, plan } => format!("{} {level}{}", if done { "done" } else { "todo" }, plan.write()),
        Kind::Quote => "quote".into(),
        Kind::Code => "code".into(),
        Kind::Rule => "rule".into(),
        Kind::Dash => "dash".into(),
        Kind::Plug => "plug".into(),
        Kind::Cell(c) => format!("cell {} {}{}{}", c.cols, c.col, if c.head { " head" } else { "" }, if c.side { " side" } else { "" }),
        Kind::Inset(x) => x.write(),
        Kind::File(a) => format!("file {:x} {} {}", a.file, a.size, a.end.as_str()),
        Kind::Picture(p) => {
            let width = match p.width { Width::Page => "page", Width::Wide => "wide", Width::Full => "full" };
            format!("picture {:x} {} {} {width}", p.file, p.w, p.h)
        }
    }
}

/// A kind this version doesn't know shows as a paragraph, so its words are never lost.
pub(crate) fn read_kind(s: &str) -> Kind {
    if let Some(c) = s.strip_prefix("cell ") {
        return read_cell(c).map_or(Kind::Text, Kind::Cell);
    }
    if let Some(f) = s.strip_prefix("file ") {
        return read_file(f).map_or(Kind::Text, Kind::File);
    }
    if let Some(x) = s.strip_prefix("app ") {
        return crate::apps::inset::Inset::read(x).map_or(Kind::Text, Kind::Inset);
    }
    if let Some(p) = s.strip_prefix("picture ") {
        return read_picture(p).map_or(Kind::Text, Kind::Picture);
    }
    let (name, rest) = s.split_once(' ').unwrap_or((s, "0"));
    let (level, plan) = rest.split_once(' ').unwrap_or((rest, ""));
    let level = level.parse().unwrap_or(0).min(crate::doc::MAX_LEVEL);
    match name {
        "title" => Kind::Title,
        "h2" => Kind::Heading,
        "h3" => Kind::Subheading,
        "bullet" => Kind::Bullet(level),
        "number" => Kind::Number(level),
        "todo" => Kind::Todo { level, done: false, plan: Plan::read(plan) },
        "done" => Kind::Todo { level, done: true, plan: Plan::read(plan) },
        "quote" => Kind::Quote,
        "code" => Kind::Code,
        "rule" => Kind::Rule,
        "dash" => Kind::Dash,
        "plug" => Kind::Plug,
        _ => Kind::Text,
    }
}

fn read_cell(s: &str) -> Option<Cell> {
    let mut p = s.split(' ');
    let (cols, col) = (p.next()?.parse().ok()?, p.next()?.parse().ok()?);
    let rest: Vec<&str> = p.collect();
    (col < cols).then_some(Cell { cols, col, head: rest.contains(&"head"), side: rest.contains(&"side") })
}

fn read_file(s: &str) -> Option<Att> {
    let mut p = s.split(' ');
    let (file, size) = (u64::from_str_radix(p.next()?, 16).ok()?, p.next()?.parse().ok()?);
    Some(Att { file, size, end: End::new(p.next().unwrap_or_default())? })
}

fn read_picture(s: &str) -> Option<Pic> {
    let mut p = s.split(' ');
    let file = u64::from_str_radix(p.next()?, 16).ok()?;
    let (w, h) = (p.next()?.parse().ok()?, p.next()?.parse().ok()?);
    let width = match p.next() { Some("wide") => Width::Wide, Some("full") => Width::Full, _ => Width::Page };
    (w > 0 && h > 0).then_some(Pic { file, w, h, width })
}

fn title_of(db: &Connection, note: i64) -> rusqlite::Result<Option<String>> {
    db.prepare_cached("SELECT title FROM notes WHERE id = ?1")?.query_row([note], |r| r.get(0)).optional()
}

/// One mark a line: what it is, its first and last byte, and a link's address. A link to a note that says
/// that note's title is an `n` and not an `a`, and says the new title once it changes.
fn write_marks(db: &Connection, d: &Data) -> rusqlite::Result<String> {
    write_marks_with(d, |n| title_of(db, n as i64))
}

/// The same, asking `title` for the titles of notes.
pub(crate) fn write_marks_with<E>(d: &Data, title: impl Fn(u64) -> std::result::Result<Option<String>, E>) -> std::result::Result<String, E> {
    let mut out = String::new();
    for m in &d.marks {
        if let Mark::Link(url) = &m.mark
            && let Some(n) = links::note(url)
        {
            let same = title(n)?.is_some_and(|t| !t.trim().is_empty() && d.text.get(m.start..m.end) == Some(t.trim()));
            if !out.is_empty() {
                out.push('\n');
            }
            out.push_str(&format!("{} {} {} {url}", if same { "n" } else { "a" }, m.start, m.end));
            continue;
        }
        let (name, url) = match &m.mark {
            Mark::Bold => ("b", ""),
            Mark::Italic => ("i", ""),
            Mark::Underline => ("u", ""),
            Mark::Strike => ("s", ""),
            Mark::Code => ("c", ""),
            Mark::Link(url) => ("a", url.as_str()),
            Mark::Color(c) if c == HIGHLIGHT => ("m", ""),
            _ => continue,
        };
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&format!("{name} {} {} {}", m.start, m.end, url.replace(['\n', '\r'], "")));
    }
    Ok(out)
}

/// The notes and the people that a block names, kept apart so that they are found without reading every block.
pub(crate) fn put_links(db: &Connection, note: i64, block: i64, marks: &[MarkRange]) -> rusqlite::Result<()> {
    db.prepare_cached("DELETE FROM links WHERE note = ?1 AND block = ?2")?.execute([note, block])?;
    db.prepare_cached("DELETE FROM mentions WHERE note = ?1 AND block = ?2")?.execute([note, block])?;
    for url in marks.iter().filter_map(|m| m.mark.link_url()) {
        if let Some(to) = links::note(url) {
            db.prepare_cached("INSERT OR IGNORE INTO links (note, block, target) VALUES (?1, ?2, ?3)")?.execute([note, block, to as i64])?;
        } else if let Some(to) = mention::read(url) {
            db.prepare_cached("INSERT OR IGNORE INTO mentions (note, block, who, said_by, at) VALUES (?1, ?2, ?3, ?4, ?5)")?.execute([note, block, to.who, to.by, to.at])?;
        }
    }
    Ok(())
}

/// The words of a block and their marks, with today's titles in the links that say one.
pub(crate) fn read_words(db: &Connection, mut text: String, saved: &str) -> rusqlite::Result<(String, Vec<MarkRange>)> {
    let mut marks = read_marks(saved, &text);
    if !saved.lines().any(|m| m.starts_with("n ")) {
        return Ok((text, marks));
    }
    let mut says: Vec<(usize, usize, String)> = Vec::new();
    for m in read_marks(&saved.lines().filter(|m| m.starts_with("n ")).collect::<Vec<_>>().join("\n"), &text) {
        let Some(n) = m.mark.link_url().and_then(links::note) else { continue };
        if let Some(t) = title_of(db, n as i64)?.filter(|t| !t.trim().is_empty() && t.trim() != &text[m.start..m.end]) {
            says.push((m.start, m.end, t.trim().to_owned()));
        }
    }
    // From the back, so that the places before stay right.
    says.sort_by_key(|x| std::cmp::Reverse(x.0));
    for (a, b, t) in says {
        text.replace_range(a..b, &t);
        let end = a + t.len();
        let moved = |at: usize| if at >= b { at - b + end } else { at.min(end) };
        for m in &mut marks {
            // What only touched part of the old words can't be placed in the new ones, and is dropped below.
            (m.start, m.end) = (moved(m.start), moved(m.end));
        }
        marks.retain(|m| m.start < m.end && text.is_char_boundary(m.start) && text.is_char_boundary(m.end));
    }
    Ok((text, marks))
}

pub(crate) fn read_marks(s: &str, text: &str) -> Vec<MarkRange> {
    s.lines().filter_map(|line| {
        let mut p = line.splitn(4, ' ');
        let name = p.next()?;
        let (a, b): (usize, usize) = (p.next()?.parse().ok()?, p.next()?.parse().ok()?);
        let mark = match name {
            "b" => Mark::Bold,
            "i" => Mark::Italic,
            "u" => Mark::Underline,
            "s" => Mark::Strike,
            "c" => Mark::Code,
            "m" => highlight(),
            "a" | "n" => Mark::Link(p.next()?.to_owned()),
            _ => return None,
        };
        (a < b && text.is_char_boundary(a) && text.is_char_boundary(b)).then(|| MarkRange::new(a..b, mark))
    }).collect()
}

/// How many items that arrived are put into the notes in one go.
const TOGETHER: usize = 60;

enum Ask {
    Write(Box<Write>),
    Load(u64),
    /// The same, for a thread that waits for it.
    Read(u64, Sender<Result<Vec<(Data, f64)>>>),
    /// Every checkbox, and which question this is.
    Ticks(u64),
    Attached(u64),
    Named(u64),
    /// What is on a canvas.
    Things(u64),
    Versions(u64),
    Version(u64, i64),
    /// Which search this is, and what to look for.
    Search(u64, String, Shown),
    Index,
    Delete(u64),
    File(u64, Sender<Result<Vec<u8>>>),
    /// A canvas for the export.
    Drawn(u64, Sender<Result<Vec<Thing>>>),
    Sweep,
    /// A question of its own, for a thread that waits for the answer.
    With(Box<dyn FnOnce(&mut dyn Store) + Send>),
    /// Something came from another device and is kept, but not in the notes yet.
    Arrived,
    /// Puts it together with what is here. These notes and canvases are wanted whole.
    Merge(Vec<u64>),
    /// It is in the window now, and can be written.
    Took(Vec<Came>),
    /// Answers once everything asked before it is done.
    Settle(Sender<bool>),
}

pub enum Answer {
    Saved,
    /// A note, and the notes that link to it.
    /// Made ready on that thread too, so the window never waits for a long one.
    Loaded(u64, Box<crate::doc::Doc>, Vec<u64>),
    /// Every checkbox, and everybody who is named in a line.
    Ticks(u64, Vec<Tick>, Vec<Mention>),
    Attached(u64, Vec<Attached>),
    Named(u64, Vec<Named>),
    Things(u64, Vec<Thing>),
    Versions(u64, Vec<i64>),
    /// A note, when, its blocks then, and those of the version before.
    Version(u64, i64, Vec<Data>, Option<Vec<Data>>),
    /// Older versions could not be read.
    PastFailed(String),
    /// Which search this is, and what was found.
    Found(u64, Found),
    SearchFailed(String),
    /// The write failed. It is kept, and tried again with the next one.
    SaveFailed(String),
    LoadFailed(String),
    DeleteFailed(String),
    Arrived,
    /// What arrived, and how many writes were done by then.
    Merged(u64, Vec<Came>),
    MergeFailed(String),
}

/// A way to the store from another thread.
#[derive(Clone)]
pub struct Hand {
    ask: Sender<Ask>,
    asked: Arc<AtomicU64>,
    touched: Arc<AtomicBool>,
    turn: Arc<AtomicU64>,
}

impl Hand {
    pub fn write(&self, w: Write) {
        self.touched.store(true, Ordering::Relaxed);
        self.turn.fetch_add(1, Ordering::SeqCst);
        self.asked.fetch_add(1, Ordering::SeqCst);
        let _ = self.ask.send(Ask::Write(Box::new(w)));
    }

    /// Waits until everything so far is on the disk.
    pub fn settle(&self) -> Result<()> {
        let (done, is_done) = channel();
        let _ = self.ask.send(Ask::Settle(done));
        match is_done.recv() {
            Ok(true) => Ok(()),
            Ok(false) => Err("The notes could not be written. Is the disk full?".into()),
            Err(_) => Err("Sandstone is closing".into()),
        }
    }

    /// Tells the window that something from another device waits for it.
    pub fn arrived(&self) {
        let _ = self.ask.send(Ask::Arrived);
    }

    pub fn load(&self, id: u64) -> Result<Vec<(Data, f64)>> {
        let (tell, answer) = channel();
        let _ = self.ask.send(Ask::Read(id, tell));
        let mut rows = answer.recv().map_err(|e| e.to_string())??;
        rows.sort_by(|a, b| a.1.total_cmp(&b.1));
        Ok(rows)
    }

    /// Asks the store something, after everything that was written before.
    pub fn with<R: Send + 'static>(&self, f: impl FnOnce(&mut dyn Store) -> Result<R> + Send + 'static) -> Result<R> {
        let (tell, answer) = channel();
        let _ = self.ask.send(Ask::With(Box::new(move |s| drop(tell.send(f(s))))));
        answer.recv().map_err(|_| "Sandstone is closing".to_owned())?
    }

    /// What is on a canvas.
    pub fn things(&self, canvas: u64) -> Result<Vec<Thing>> {
        let (tell, answer) = channel();
        let _ = self.ask.send(Ask::Drawn(canvas, tell));
        answer.recv().map_err(|e| e.to_string())?
    }

    pub fn file(&self, id: u64) -> Result<Vec<u8>> {
        let (tell, answer) = channel();
        let _ = self.ask.send(Ask::File(id, tell));
        answer.recv().map_err(|e| e.to_string())?
    }
}

/// The server takes files up to this. Larger ones stay on the device where they were added.
pub const MOST_SENT: u64 = 100 << 20;
/// As large as a file in a note can be. SQLite keeps no more than a billion bytes in one place, and a phone has little memory.
pub const MOST_KEPT: u64 = if crate::agents::key::POCKET { MOST_SENT } else { 900_000_000 };
pub const MOST_WORDS: &str = if crate::agents::key::POCKET { "100 MB" } else { "900 MB" };

/// A file that a note shows isn't on this device.
pub const MISSING: &str = "not here";

/// A store on its own thread.
pub struct Saver {
    ask: Sender<Ask>,
    pub answers: Receiver<Answer>,
    /// Checkboxes may be others now than when they were read.
    touched: Arc<AtomicBool>,
    known: RefCell<HashSet<u64>>,
    /// The notes with checkboxes in them.
    ticked: RefCell<HashSet<u64>>,
    /// Goes up with everything that may change what is said about a checkbox.
    turn: Arc<AtomicU64>,
    waker: Arc<Mutex<Option<Waker>>>,
    /// The newest search. Older ones still waiting are skipped.
    newest: Arc<AtomicU64>,
    /// How many writes were asked for.
    asked: Arc<AtomicU64>,
    /// Called after a write, for whoever sends it on.
    after: Arc<Mutex<Option<Waker>>>,
}

impl Saver {
    pub fn new(mut store: Box<dyn Store>) -> Saver {
        let (ask, asks) = channel::<Ask>();
        let (tell, answers) = channel();
        let waker = Arc::new(Mutex::new(None::<Waker>));
        let wake = waker.clone();
        let newest = Arc::new(AtomicU64::new(0));
        let wanted = newest.clone();
        let after = Arc::new(Mutex::new(None::<Waker>));
        let tell_on = after.clone();
        std::thread::Builder::new().name("notes".into()).spawn(move || {
            // Writes that failed, oldest first. A later write must not overtake them.
            let mut late: Vec<Write> = Vec::new();
            let mut done = 0u64;
            loop {
                let ask = if late.is_empty() {
                    asks.recv().ok()
                } else {
                    match asks.recv_timeout(Duration::from_secs(2)) {
                        Ok(a) => Some(a),
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                            if write(&mut *store, &mut late).is_ok() {
                                let _ = tell.send(Answer::Saved);
                                wake_up(&wake);
                            }
                            continue;
                        }
                        Err(_) => None,
                    }
                };
                let Some(ask) = ask else {
                    let _ = write(&mut *store, &mut late);
                    return;
                };
                let answer = match ask {
                    Ask::Write(w) => {
                        done += 1;
                        late.push(*w);
                        match write(&mut *store, &mut late) {
                            Ok(()) => {
                                wake_up(&tell_on);
                                Answer::Saved
                            }
                            Err(e) => Answer::SaveFailed(e),
                        }
                    }
                    Ask::Load(id) => match store.load(id) {
                        Ok(rows) => Answer::Loaded(id, Box::new(crate::doc::Doc::load(rows)), store.mentions(id).unwrap_or_default()),
                        Err(e) => Answer::LoadFailed(e),
                    },
                    Ask::Ticks(n) => match store.ticks().and_then(|all| Ok((all, store.named_people()?))) {
                        Ok((all, named)) => Answer::Ticks(n, all, named),
                        Err(e) => Answer::LoadFailed(e),
                    },
                    Ask::Named(id) => match store.named(id) {
                        Ok(all) => Answer::Named(id, all),
                        Err(e) => Answer::LoadFailed(e),
                    },
                    Ask::Attached(n) => match store.attached() {
                        Ok(all) => Answer::Attached(n, all),
                        Err(e) => Answer::LoadFailed(e),
                    },
                    Ask::Things(id) => match store.things(id) {
                        Ok(all) => Answer::Things(id, all),
                        Err(e) => Answer::LoadFailed(e),
                    },
                    Ask::Versions(id) => match store.versions(id) {
                        Ok(all) => Answer::Versions(id, all),
                        Err(e) => Answer::PastFailed(e),
                    },
                    Ask::Version(id, at) => match store.version(id, at) {
                        Ok(now) => {
                            let before = store.versions(id).ok().and_then(|all| all.into_iter().rfind(|t| *t < at)).and_then(|t| store.version(id, t).ok());
                            Answer::Version(id, at, now, before)
                        }
                        Err(e) => Answer::PastFailed(e),
                    },
                    Ask::Arrived => Answer::Arrived,
                    // What isn't on the disk yet can't be compared with anything.
                    Ask::Merge(_) if !late.is_empty() => Answer::Merged(u64::MAX, Vec::new()),
                    Ask::Merge(shown) => {
                        let Some((db, state)) = store.sync() else { continue };
                        match state.merge(db, TOGETHER, &shown) {
                            Ok(all) => Answer::Merged(done, all),
                            Err(e) => Answer::MergeFailed(e),
                        }
                    }
                    Ask::Took(all) => {
                        let Some((db, state)) = store.sync() else { continue };
                        let more = state.took(db, &all);
                        wake_up(&tell_on);
                        match more {
                            Ok(true) => Answer::Arrived,
                            Ok(false) => continue,
                            Err(e) => Answer::MergeFailed(e),
                        }
                    }
                    Ask::Delete(id) => {
                        done += 1;
                        late.retain(|w| !matches!(w, Write::Note(s) if s.head.id == id));
                        for w in &mut late {
                            if let Write::Notes(all) = w { all.retain(|s| s.head.id != id) }
                        }
                        match store.delete(id) {
                            Ok(()) => {
                                wake_up(&tell_on);
                                continue;
                            }
                            Err(e) => Answer::DeleteFailed(e),
                        }
                    }
                    Ask::Search(n, ..) if n < wanted.load(Ordering::Relaxed) => continue,
                    Ask::Search(n, query, within) => match store.search(&query, 30, &within).and_then(|a| Ok((a, store.search_drawn(&query, 6, &within)?))) {
                        Ok(((hits, total, others), (drawn, drawn_total, drawn_others))) => Answer::Found(n, Found { hits, total, others, drawn, drawn_total, drawn_others }),
                        Err(e) => Answer::SearchFailed(e),
                    },
                    Ask::Index => {
                        // A failure shows when somebody searches.
                        while store.index().unwrap_or(false) {}
                        continue;
                    }
                    Ask::Read(id, to) => {
                        let _ = to.send(store.load(id));
                        continue;
                    }
                    Ask::File(id, to) => {
                        let _ = to.send(store.file(id));
                        continue;
                    }
                    Ask::Drawn(id, to) => {
                        let _ = to.send(store.things(id));
                        continue;
                    }
                    Ask::Sweep => {
                        let _ = store.sweep();
                        continue;
                    }
                    Ask::With(f) => {
                        f(&mut *store);
                        continue;
                    }
                    Ask::Settle(done) => {
                        let _ = done.send(write(&mut *store, &mut late).is_ok());
                        continue;
                    }
                };
                let _ = tell.send(answer);
                wake_up(&wake);
            }
        }).expect("a thread for saving notes");
        Saver { ask, answers, waker, newest, asked: Arc::default(), after, touched: Arc::new(AtomicBool::new(true)), known: RefCell::default(), ticked: RefCell::default(), turn: Arc::default() }
    }

    pub fn set_waker(&self, w: Waker) {
        *self.waker.lock().unwrap() = Some(w);
    }

    pub fn write(&self, w: Write) {
        if self.touches(&w) {
            self.touched.store(true, Ordering::Relaxed);
            self.turn.fetch_add(1, Ordering::SeqCst);
        } else {
            // What is between two of them says which is a part of which, and a note can come back from the Trash with some.
            let near = self.ticked.borrow();
            let one = |s: &Save| near.contains(&s.head.id) || s.changes.written.is_empty() && s.changes.removed.is_empty();
            if match &w { Write::Note(s) => one(s), Write::Notes(all) => all.iter().any(one), _ => false } { self.turn.fetch_add(1, Ordering::SeqCst); }
        }
        self.asked.fetch_add(1, Ordering::SeqCst);
        let _ = self.ask.send(Ask::Write(Box::new(w)));
    }

    /// Typing in a paragraph that names nobody doesn't.
    fn touches(&self, w: &Write) -> bool {
        let known = self.known.borrow();
        let one = |c: &Changes| c.written.is_empty() && c.removed.is_empty() || c.removed.iter().any(|id| known.contains(id))
            || c.written.iter().any(|(d, _)| matches!(d.kind, Kind::Todo { .. }) || known.contains(&d.id) || d.marks.iter().any(|m| m.mark.link_url().is_some_and(mention::is)));
        match w {
            Write::Note(s) => one(&s.changes),
            Write::Notes(all) => all.iter().any(|s| one(&s.changes)),
            Write::Append(..) | Write::Forget { .. } => true,
            _ => false,
        }
    }

    /// True once after they changed.
    pub fn touched(&self) -> bool {
        self.touched.swap(false, Ordering::Relaxed)
    }

    /// The blocks that are checkboxes or name somebody, and the notes with checkboxes.
    pub fn known(&self, all: impl Iterator<Item = u64>, notes: impl Iterator<Item = u64>) {
        *self.known.borrow_mut() = all.collect();
        *self.ticked.borrow_mut() = notes.collect();
    }

    /// As long as this stays the same, so do the checkboxes.
    pub fn turn(&self) -> u64 {
        self.turn.load(Ordering::SeqCst)
    }

    /// Every write that was asked for so far.
    pub fn asked(&self) -> u64 {
        self.asked.load(Ordering::SeqCst)
    }

    /// Calls `f` after each write from now on.
    pub fn after_writes(&self, f: Option<Waker>) {
        *self.after.lock().unwrap() = f;
    }

    pub fn merge(&self, shown: Vec<u64>) {
        let _ = self.ask.send(Ask::Merge(shown));
    }

    pub fn took(&self, all: Vec<Came>) {
        self.touched.store(true, Ordering::Relaxed);
        self.turn.fetch_add(1, Ordering::SeqCst);
        let _ = self.ask.send(Ask::Took(all));
    }

    /// For a thread that writes much, and has to wait for it.
    pub fn hand(&self) -> Hand {
        Hand { ask: self.ask.clone(), asked: self.asked.clone(), touched: self.touched.clone(), turn: self.turn.clone() }
    }

    pub fn save(&self, s: Save) {
        self.write(Write::Note(s));
    }

    pub fn search(&self, n: u64, query: &str, within: Shown) {
        self.newest.store(n, Ordering::Relaxed);
        let _ = self.ask.send(Ask::Search(n, query.to_owned(), within));
    }

    pub fn index(&self) {
        let _ = self.ask.send(Ask::Index);
    }

    pub fn load(&self, id: u64) {
        let _ = self.ask.send(Ask::Load(id));
    }

    pub fn ticks(&self, n: u64) {
        let _ = self.ask.send(Ask::Ticks(n));
    }

    pub fn named(&self, id: u64) {
        let _ = self.ask.send(Ask::Named(id));
    }

    pub fn attached(&self, n: u64) {
        let _ = self.ask.send(Ask::Attached(n));
    }

    pub fn things(&self, canvas: u64) {
        let _ = self.ask.send(Ask::Things(canvas));
    }

    pub fn versions(&self, id: u64) {
        let _ = self.ask.send(Ask::Versions(id));
    }

    pub fn version(&self, id: u64, at: i64) {
        let _ = self.ask.send(Ask::Version(id, at));
    }

    pub fn sweep(&self) {
        let _ = self.ask.send(Ask::Sweep);
    }

    pub fn waker(&self) -> Option<Waker> {
        self.waker.lock().unwrap().clone()
    }

    /// Reads a file, for a thread that can wait for it.
    pub fn fetch(&self, id: u64) -> impl FnOnce(usize) -> std::result::Result<Arc<[u8]>, rune::ImageError> + Send + 'static {
        let ask = self.ask.clone();
        move |most| {
            let (tell, answer) = channel();
            let _ = ask.send(Ask::File(id, tell));
            match answer.recv_timeout(Duration::from_secs(30)) {
                Ok(Ok(bytes)) if bytes.len() <= most => Ok(bytes.into()),
                Ok(Ok(_)) => Err(rune::ImageError("too large".into())),
                Ok(Err(e)) => Err(rune::ImageError(e)),
                Err(e) => Err(rune::ImageError(e.to_string())),
            }
        }
    }

    pub fn delete(&self, id: u64) {
        self.touched.store(true, Ordering::Relaxed);
        self.asked.fetch_add(1, Ordering::SeqCst);
        let _ = self.ask.send(Ask::Delete(id));
    }

    /// Waits until everything asked so far is on the disk. False if it isn't after `wait`.
    pub fn settle(&self, wait: Duration) -> bool {
        let (done, is_done) = channel();
        self.ask.send(Ask::Settle(done)).is_ok() && is_done.recv_timeout(wait).unwrap_or(false)
    }
}

fn write(store: &mut dyn Store, late: &mut Vec<Write>) -> Result<()> {
    while let Some(first) = late.first() {
        match first {
            Write::Note(s) => store.save(s)?,
            Write::Notes(all) => store.save_all(all)?,
            Write::Folder(f) => store.put_folder(f)?,
            Write::DropFolder(id) => store.drop_folder(*id)?,
            Write::Space(x) => store.put_space(x)?,
            Write::DropSpace(id) => store.drop_space(*id)?,
            Write::Setting(k, v) => store.put_setting(k, v)?,
            Write::Keep(id) => store.keep(*id)?,
            Write::File(id, bytes) => store.put_file(*id, bytes)?,
            Write::Append(head, d) => store.append(head, d)?,
            Write::Canvas(c) => store.put_canvas(c)?,
            Write::DropCanvas(id) => store.drop_canvas(*id)?,
            Write::Things { canvas, put, gone } => store.put_things(*canvas, put, gone)?,
            Write::Forget { notes, folders } => store.forget(notes, folders)?,
            Write::Did(d) => store.put_did(d)?,
            Write::Comment(c) => store.put_comment(c)?,
            Write::DropComment(id) => store.drop_comment(*id)?,
            Write::Seen(all) => store.put_seen(all)?,
            Write::Calendar(c, body) => store.put_calendar(c, body.as_deref())?,
            Write::DropCalendar(id) => store.drop_calendar(*id)?,
            Write::Own(o) => store.put_own(o)?,
            Write::DropOwn(id) => store.drop_own(*id)?,
            Write::Plugin(id, state, file) => store.put_plugin(id, state, file.as_deref())?,
            Write::DropPlugin(id) => store.drop_plugin(id)?,
        }
        late.remove(0);
    }
    Ok(())
}

fn wake_up(w: &Mutex<Option<Waker>>) {
    if let Some(w) = &*w.lock().unwrap() {
        w();
    }
}

/// One setting of notes that another program may have open.
pub fn peek(db: &Path, key: &str) -> Option<String> {
    let db = Connection::open_with_flags(db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).ok()?;
    db.busy_timeout(Duration::from_secs(2)).ok()?;
    db.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).optional().ok()?
}

/// Names the running app, so that there is one for each file of notes.
pub fn instance(id: &str) -> String {
    use std::hash::{Hash, Hasher};
    match std::env::var_os("SANDSTONE_DB") {
        Some(p) => {
            let mut h = std::hash::DefaultHasher::new();
            p.hash(&mut h);
            format!("{id}.n{:x}", h.finish())
        }
        None => id.to_owned(),
    }
}

/// The folder of this person.
pub fn home() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).unwrap_or_default()
}

/// Where apps on Windows keep what stays on this computer. Not the folder that some companies copy from one computer to
/// the next as people sign in: a database that is open there breaks.
pub(crate) fn local() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join("AppData").join("Local"))
}

/// Where notes are kept: `$SANDSTONE_DB`, or the usual place for an app's data.
pub fn default_path() -> PathBuf {
    if let Some(p) = std::env::var_os("SANDSTONE_DB") {
        return p.into();
    }
    // Android gives each app a folder that no other app can look into.
    if let Some(p) = rune::dirs::android_files_dir() {
        return p.join("notes.db");
    }
    let home = home();
    if cfg!(target_os = "macos") {
        return home.join("Library/Application Support/Sandstone/notes.db");
    }
    if cfg!(windows) { return local().join("Sandstone").join("notes.db") }
    std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".local/share")).join("sandstone/notes.db")
}

/// Seconds the clock on the wall is ahead of UTC now.
pub fn local_offset() -> i64 {
    crate::apps::calendar::outside::here(crate::when::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_file_is_made_quickly_and_then_waits_for_the_disk() {
        let s = Sqlite::in_memory().unwrap();
        let full: i64 = s.db.query_row("PRAGMA synchronous", [], |r| r.get(0)).unwrap();
        assert_eq!(full, 2, "what somebody writes is on the disk when it says so");
    }
}
