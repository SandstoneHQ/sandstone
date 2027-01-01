//! What dashboards and plugins are drawn with: rows, boxes, words, lines, buttons, charts. Whoever makes these says
//! what a thing means, such as `accent` or `good`, and the theme says which colour that is. So all of them look like
//! the rest of Sandstone, on every screen and in every theme.

pub mod chart;
pub mod draw;
pub mod number;
pub mod read;
pub mod signs;

use rune::Color;

use crate::theme::Theme;
use chart::Chart;

/// No more than this in one drawing. A person can't look at more, and a mistake in a loop makes millions.
pub const MOST: usize = 6000;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tint {
    #[default]
    Ink,
    Soft,
    Line,
    Wash,
    Paper,
    Accent,
    /// Better than before, and worse. Always beside a sign or words that say so too.
    Good,
    Bad,
    Warn,
    /// One of eight that can be told apart, in the order they are given out.
    Series(u8),
    /// From hardly any to a lot, 0 to 1.
    Ramp(f32),
    Own([u8; 3]),
    /// One of `BASE`, and how much of it in a hundred, for what lies behind words.
    Pale(u8, u8),
    /// Nothing at all.
    None,
}

/// Those that can be pale.
const BASE: [Tint; 15] = [Tint::Ink, Tint::Soft, Tint::Line, Tint::Accent, Tint::Good, Tint::Bad, Tint::Warn, Tint::Series(0), Tint::Series(1), Tint::Series(2), Tint::Series(3), Tint::Series(4), Tint::Series(5), Tint::Series(6), Tint::Series(7)];

/// Eight colours that are told apart next to each other, also by people who don't see all colours. On light pages, and
/// on dark ones. The order is part of it.
const SERIES: [[[u8; 3]; 2]; 8] = [
    [[0x25, 0x7d, 0xe0], [0x33, 0x8c, 0xed]], [[0xf4, 0x72, 0x30], [0xe7, 0x66, 0x24]], [[0x00, 0xb8, 0x94], [0x00, 0xa8, 0x88]], [[0xf2, 0xa6, 0x00], [0xd2, 0x8e, 0x05]],
    [[0xee, 0x7f, 0xac], [0xe2, 0x4d, 0x8b]], [[0x00, 0x8a, 0x17], [0x0a, 0xac, 0x23]], [[0x6a, 0x4c, 0xe2], [0x98, 0x87, 0xef]], [[0xec, 0x46, 0x47], [0xeb, 0x62, 0x63]],
];

/// One colour from little to much. A dark page has them the other way around.
const RAMP: [[u8; 3]; 7] = [[0xcc, 0xe3, 0xfd], [0x9d, 0xc8, 0xf7], [0x6a, 0xab, 0xf1], [0x33, 0x8c, 0xed], [0x23, 0x70, 0xcd], [0x17, 0x57, 0xac], [0x0e, 0x3d, 0x7e]];

fn rgb(c: [u8; 3]) -> Color {
    Color::srgb_u8(c[0], c[1], c[2])
}

impl Tint {
    pub fn color(self, t: Theme) -> Color {
        match self {
            Tint::Ink => t.ink,
            Tint::Soft => t.soft,
            Tint::Line => t.line,
            Tint::Wash => t.wash,
            Tint::Paper => t.paper,
            Tint::Accent => t.accent,
            Tint::Good => t.green,
            Tint::Bad => t.red,
            Tint::Warn => t.yellow,
            Tint::Series(n) => rgb(SERIES[usize::from(n) % 8][usize::from(t.dark)]),
            Tint::Ramp(k) => rgb(Tint::step(k, t.dark)),
            Tint::Own(c) => rgb(c),
            // On a dark page a little more of it is needed to look the same.
            Tint::Pale(n, k) => BASE[usize::from(n) % BASE.len()].color(t).alpha((f32::from(k) / 100.0 * if t.dark { 1.35 } else { 1.0 }).min(1.0)),
            Tint::None => Color::TRANSPARENT,
        }
    }

    fn step(k: f32, dark: bool) -> [u8; 3] {
        let k = if k.is_finite() { k.clamp(0.0, 1.0) } else { 0.0 };
        let at = if dark { 1.0 - k } else { k } * (RAMP.len() - 1) as f32;
        let (a, b) = (RAMP[at as usize], RAMP[(at as usize + 1).min(RAMP.len() - 1)]);
        std::array::from_fn(|i| (f32::from(a[i]) + (f32::from(b[i]) - f32::from(a[i])) * at.fract()).round() as u8)
    }

    /// Words over this colour: white or nearly black, whichever is easier to read.
    pub fn over(self, t: Theme) -> Color {
        let c = match self { Tint::Series(n) => SERIES[usize::from(n) % 8][usize::from(t.dark)], Tint::Ramp(k) => Tint::step(k, t.dark), Tint::Own(c) => c, Tint::Accent => return t.on_accent, _ => return t.ink };
        let l = |v: u8| { let v = f32::from(v) / 255.0; if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } };
        let light = 0.2126 * l(c[0]) + 0.7152 * l(c[1]) + 0.0722 * l(c[2]);
        if light > 0.179 { Color::srgb_u8(0x16, 0x16, 0x16) } else { Color::WHITE }
    }

    /// The names they have in dashboards and plugins.
    pub fn named(s: &str) -> Option<Tint> {
        Some(match s {
            "ink" => Tint::Ink,
            "soft" | "dim" => Tint::Soft,
            "line" => Tint::Line,
            "wash" => Tint::Wash,
            "paper" => Tint::Paper,
            "accent" => Tint::Accent,
            "good" => Tint::Good,
            "bad" => Tint::Bad,
            "warn" => Tint::Warn,
            "none" => Tint::None,
            "blue" => Tint::Series(0),
            "orange" => Tint::Series(1),
            "aqua" => Tint::Series(2),
            "yellow" => Tint::Series(3),
            "pink" => Tint::Series(4),
            "green" => Tint::Series(5),
            "violet" => Tint::Series(6),
            "red" => Tint::Series(7),
            _ => {
                if let Some(n) = s.strip_prefix("series ") { return n.parse::<u8>().ok().map(|n| Tint::Series(n % 8)) }
                if let Some((name, k)) = s.strip_suffix('%').and_then(|s| s.rsplit_once(' ')) {
                    let (base, k) = (Tint::named(name)?, k.parse::<u8>().ok().filter(|k| *k <= 100)?);
                    return Some(Tint::Pale(BASE.iter().position(|b| *b == base)? as u8, k));
                }
                if let Some(k) = s.strip_prefix("ramp ") { return k.parse::<f32>().ok().map(Tint::Ramp) }
                let h = s.strip_prefix('#').filter(|h| h.is_ascii() && matches!(h.len(), 3 | 6))?;
                let one = |i: usize| if h.len() == 3 { u8::from_str_radix(&h[i..=i], 16).map(|n| n * 17) } else { u8::from_str_radix(&h[i * 2..i * 2 + 2], 16) };
                Tint::Own([one(0).ok()?, one(1).ok()?, one(2).ok()?])
            }
        })
    }

    pub const NAMES: [&'static str; 18] = ["ink", "soft", "dim", "line", "wash", "paper", "accent", "good", "bad", "warn", "none", "blue", "orange", "aqua", "yellow", "pink", "green", "violet"];
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
    /// As far apart as they can be.
    Between,
    Stretch,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Len {
    #[default]
    Auto,
    Points(f32),
    /// Of the room there is, 0 to 1.
    Part(f32),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum Is {
    #[default]
    Row,
    Column,
    /// Things at places of their own, on a sheet of this size that grows or shrinks to the room there is.
    Layer([f32; 2]),
    /// A page without edges, where things are moved by hand and joined by arrows. With `joins`, people can join them.
    Stage { joins: bool, pen: bool, pictures: bool, chosen: Vec<String>, canvas: String, link: String },
    /// Columns with cards. What else is in it lies above them. Cards of notes in another folder than this one say where they are.
    Board { folder: Option<u64> },
    /// One column. Its key is what the plugin hears when a card is dropped on it, and a press on New is its press.
    Lane { name: String, stage: Option<crate::stage::Stage>, cards: Vec<Slot> },
    /// A note as a card.
    Card(u64),
    /// A checkbox of a note, `level` steps in. `from` says which note it is of.
    Task { id: u64, level: u8, from: bool },
    /// A card of a board in a line, among tasks. `from` says which folder it is of.
    Todo { note: u64, from: bool },
    /// The name of a note over its tasks, with its folder.
    Name(u64),
    /// The name of a folder with its colour, over what is in it.
    Place(crate::spaces::Id, Option<u64>),
    /// Things under each other of which only those are made that can be seen. The plugin's own are in there too, and not among `kids`.
    List(std::sync::Arc<Rows>),
    /// The face of somebody a space is shared with.
    Person(i64),
    /// An arrow on a stage, from one thing to another by their keys.
    Wire { from: String, to: String, words: String, dash: bool, both: bool },
    /// Lies over a stage and stays where it is.
    Float(Edge),
    /// What stands in the bar over the page, beside the name.
    Bar,
    /// A small button with a sign, for a bar or a menu.
    Tool { icon: String, words: String },
    /// A name that opens what is in it as a menu.
    Menu { icon: String, words: String },
    Text(String),
    Icon(String),
    /// The first picture of a note, by the id of the note.
    Cover(String),
    /// A picture on a canvas, by the id of its file.
    Picture(u64),
    /// The logo or the sign of something, as Canvas has them.
    Sign(String),
    Line { points: Vec<[f32; 2]>, thick: f32, dash: bool },
    Shape(Vec<[f32; 2]>),
    /// Of a circle, in turns from the top.
    Arc { from: f32, to: f32, r: f32, thick: f32 },
    Dot(f32),
    Chart(Box<Chart>),
    Table(Box<chart::Table>),
    /// A line across.
    Rule,
    Button { strong: bool },
    /// Where somebody writes. What is in it is kept by whoever shows it.
    Field { value: String, hint: String, icon: String },
    Check(bool),
    /// The month that this day is in, or its week. In it are the `Dates` and what stands beside it. Notes made on its days go in this folder.
    Month { day: i32, folder: Option<u64>, week: bool },
    /// What is on which day. The plugin's own are among `kids`.
    Dates(std::sync::Arc<Vec<(i32, Mark)>>),
    /// Something of the plugin's own on a day.
    Entry { day: i32, words: String },
    /// The next things, of the month it is in or of the dates in it.
    Coming,
    /// Tasks without a date, of this folder or of all.
    Undated(Option<u64>),
    /// The calendars somebody connected, and how to have more.
    Calendars,
    /// A box to show or hide something: a folder or an Inbox, or what the words say.
    Pick { words: String, on: bool, place: Option<(crate::spaces::Id, Option<u64>)> },
    /// Notes as rows with a column for each thing they have. A press on the head of a column is the press of this piece.
    /// Only those with this tag, unless it is empty.
    Notes { which: Which, by: Option<By>, down: bool, tag: String },
    /// People by their names, with how to reach them. What is written in the field with the key `find` finds some of them, and what is in
    /// it stands beside how many there are.
    People { which: Which, find: String },
}

/// The notes in some rows, or the people.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Which {
    /// All in a folder and in those below it, or all there are, which Sandstone puts in order.
    Folder(Option<u64>),
    /// These, as the plugin wrote them.
    These(std::sync::Arc<Vec<u64>>),
}

/// The columns of rows of notes that they can be in the order of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum By {
    Title,
    Status,
    Date,
    Edited,
}

impl By {
    pub const ALL: [(By, &'static str, &'static str); 4] = [(By::Title, "title", "Note"), (By::Status, "status", "Status"), (By::Date, "date", "Date"), (By::Edited, "edited", "Edited")];

    pub fn read(s: &str) -> Option<By> {
        By::ALL.iter().find(|x| x.1 == s).map(|x| x.0)
    }

    pub fn id(self) -> &'static str {
        By::ALL[self as usize].1
    }
}

/// Something on a day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Note(u64),
    Task(u64),
    /// A later time of a task that comes back.
    Again(u64),
    /// Of which calendar, which one of its events, and the day it begins.
    Event { of: u64, event: usize, start: i32 },
    /// One of the plugin's own: which of the things in there it is.
    Own(usize),
}

impl Mark {
    /// As plugins write it: a letter and an id.
    pub fn read(s: &str) -> Option<Mark> {
        let hex = |s: &str| u64::from_str_radix(s, 16).ok();
        let (kind, id) = s.split_at_checked(1)?;
        Some(match kind {
            "n" => Mark::Note(hex(id)?),
            "t" => Mark::Task(hex(id)?),
            "a" => Mark::Again(hex(id)?),
            "e" => {
                let mut p = id.split('.');
                Mark::Event { of: hex(p.next()?)?, event: p.next()?.parse().ok()?, start: p.next()?.parse().ok()? }
            }
            _ => return None,
        })
    }
}

/// What is in a list, from the top.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rows {
    pub all: Vec<Row>,
    pub own: Vec<Piece>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Row {
    Task { id: u64, level: u8, from: bool },
    Todo { note: u64, from: bool },
    /// The name of a note, with so much room above it.
    Name(u64, f32),
    /// Which of the plugin's own it is.
    Own(usize),
}

/// A card in a column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// That of a note, which Sandstone draws.
    Note(u64),
    /// One of the plugin's own: which of the things in the column it is.
    Own(usize),
}

/// Where on a stage something floats.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Top,
    Bottom,
    /// As high as the page, and on a phone at the bottom.
    Right,
    /// In the middle, without a sheet of its own.
    Middle,
    /// Over what is chosen, or under it.
    Chosen,
}

/// One thing, and what is in it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Piece {
    pub is: Is,
    pub key: String,
    /// Its place on a layer.
    pub at: Option<[f32; 2]>,
    pub w: Len,
    pub h: Len,
    pub least: f32,
    pub grow: f32,
    pub gap: f32,
    /// Above, right, below, left.
    pub pad: [f32; 4],
    pub fill: Option<Tint>,
    pub border: Option<Tint>,
    pub radius: f32,
    pub color: Option<Tint>,
    pub size: f32,
    pub weight: f32,
    pub mono: bool,
    pub align: Align,
    pub across: Option<Align>,
    /// Things go on in the next line, and so do words.
    pub wrap: bool,
    /// Words stop after so many lines.
    pub lines: usize,
    pub faint: f32,
    /// Shown when somebody points at it.
    pub tip: String,
    /// For whoever can't see it.
    pub label: String,
    /// What happens on a press: words for the plugin, or an address that begins with https://.
    pub press: String,
    pub drag: String,
    pub drop: String,
    /// A field that has the caret as soon as it is there.
    pub focus: bool,
    /// The plugin hears of every letter in this field.
    pub live: bool,
    pub scroll: bool,
    /// Of a tool: it is on, or the one that was chosen.
    pub picked: bool,
    /// A press on it closes the menu it is in.
    pub closes: bool,
    /// Said aloud as the name of a part of the page.
    pub head: bool,
    /// A field that is empty again as soon as somebody pressed Return.
    pub clears: bool,
    /// A field that looks like the words that were there.
    pub plain: bool,
    /// Tab in this field is for the plugin.
    pub tabs: bool,
    /// A soft shadow under it, as under something that lies on a page.
    pub lifted: bool,
    /// On a stage: it can be moved by hand.
    pub moves: bool,
    /// On a stage: it can be made larger and smaller at its corner.
    /// It can be made larger and smaller, and this is the least.
    pub sizes: Option<[f32; 2]>,
    /// It is always as wide for its height as it was.
    pub keeps: bool,
    /// On a stage: it lies under everything, arrows don't go around it, and what is in it moves with it.
    pub behind: bool,
    pub kids: Vec<Piece>,
}

impl Piece {
    pub fn new(is: Is) -> Piece {
        Piece { is, faint: 1.0, ..Piece::default() }
    }

    pub fn row() -> Piece {
        Piece::new(Is::Row)
    }

    pub fn column() -> Piece {
        Piece::new(Is::Column)
    }

    pub fn text(s: impl Into<String>, size: f32, color: Tint) -> Piece {
        Piece { size, color: Some(color), ..Piece::new(Is::Text(s.into())) }
    }

    pub fn with(mut self, kid: Piece) -> Piece {
        self.kids.push(kid);
        self
    }

    pub fn count(&self) -> usize {
        1 + self.kids.iter().map(Piece::count).sum::<usize>()
    }

    /// Everything it says, for search, for agents and where nothing can be drawn.
    pub fn words(&self, out: &mut Vec<String>) {
        match &self.is {
            Is::Text(s) | Is::Tool { words: s, .. } | Is::Entry { words: s, .. } | Is::Pick { words: s, .. } if !s.is_empty() => out.push(s.clone()),
            // What is in it is only there once it is open.
            Is::Menu { words, .. } => return out.push(words.clone()),
            Is::Chart(c) => out.push(c.words()),
            Is::Table(t) => out.push(t.words()),
            _ => {}
        }
        self.kids.iter().for_each(|k| k.words(out));
    }
}

/// The icons that a drawing can name.
static ICONS: [&rune::Icon; 102] = {
    use crate::icons::*;
    [&PIC, &H2, &H3, &TASKS, &LIST, &OLIST, &QUOTE, &CODE, &HR, &LINK, &HEAD, &PLUS, &MINUS, &SEARCH, &NEW, &INBOX, &NOTES, &FOLDER, &NEWF, &PEN, &TRASH, &BACK, &PIN, &UNPIN, &COPY, &MORE, &PANEL, &CHEV, &CHECK, &UNDO, &TAG, &CLOCK, &PLUG, &SHAPES, &AREA, &ARROWTO, &SUN, &MOON, &UPLOAD, &STOP, &SHIELD, &EYE, &SWAP, &DASH, &NET, &FILES, &LAYERS, &PHONE, &MAIL, &USER, &PEOPLE, &INVITE, &LEFT, &FILTER, &PALETTE, &KANBAN, &CALENDAR, &TABLE, &CANVAS, &APPS, &SHARE, &X, &PIC, &GLOBE, &UPDOWN, &DOWN, &RIGHT, &HAND, &STICKY, &QUICK, &COMMENT, &MENU, &FIT, &KEYS, &RENEW, &ROW_ABOVE, &ROW_BELOW, &COL_BEFORE, &COL_AFTER, &UP, &FILE, &GRIP, &BELL, &REDO, &DEEPER, &SHALLOWER, &RAISE, &LOWER, &KEY, &SERVER, &TIME, &PLACE, &DOWNLOAD, &OUTSIDE, &LESS, &SOUND, &PLAY, &PAUSE, &SECTION, &FLAG, &CHART, &NOTICE]
};

pub fn icon(name: &str) -> Option<&'static rune::Icon> {
    ICONS.iter().copied().chain(&signs::SIGNS).find(|i| i.name == name)
}
