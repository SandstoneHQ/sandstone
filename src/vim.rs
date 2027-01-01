//! Vim keys in the text of a note, for those who turn them on.
//!
//! While writing, everything works as it always does and only Escape is taken. Otherwise each key comes here first:
//! the keys typed so far are read again with every new one, until they make a command. All changes go through
//! [`Doc`](crate::doc::Doc), so undo, saving, tables and lists are the ones everybody has.

use std::collections::{HashMap, VecDeque};

use rune::{ClipboardContent, El, Key, KeyEvent, TextHighlight, Tx, el, row, text};

use crate::app::App;
use crate::doc::{Data, Kind, Pos, Sel};
use crate::motion::{self, Asked, Line, Move, Spot, To};
use crate::theme::{self, Theme};
use crate::{clip, editor, find, keys, links, pictures, ui};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Normal,
    Insert,
    /// Letters are selected.
    Visual,
    /// Whole lines are.
    Lines,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Normal => "Normal",
            Mode::Insert => "Insert",
            Mode::Visual => "Visual",
            Mode::Lines => "Visual line",
        }
    }

    fn selects(self) -> bool {
        matches!(self, Mode::Visual | Mode::Lines)
    }
}

/// A key: what commands call it, and the letter it types.
#[derive(Clone, Debug, PartialEq)]
struct K {
    name: String,
    letter: Option<char>,
}

/// What a recording is made of. Words come as they were left, not letter by letter.
#[derive(Clone, Debug)]
enum Tok {
    Key(K),
    Words(Vec<Data>),
}

#[derive(Clone, Debug, Default)]
struct Reg {
    blocks: Vec<Data>,
    lines: bool,
}

/// What became of the last copy.
#[derive(Default, PartialEq)]
enum Clip {
    #[default]
    Nothing,
    /// On its way, or refused, and then only we have it.
    Ours,
    /// The clipboard had these words. Others there now are newer.
    Given(String),
}

#[derive(Clone, Debug, PartialEq)]
enum What {
    Do(char),
    With(char, char),
    Go(Move),
    Lines,
    Part(bool, char),
    Selected { lines: bool },
    /// As much as was selected when it was done first: lines further, and letters in the last one.
    Same { lines: bool, down: usize, letters: usize },
}

#[derive(Clone, Debug, PartialEq)]
struct Cmd {
    reg: Option<char>,
    count: Option<usize>,
    op: Option<char>,
    what: What,
}

/// Writing that began with `i`, `c`, `o` and the like.
struct Ins {
    start: Pos,
    kind: Kind,
    /// Where the caret was after the last change.
    head: Pos,
    group: u64,
    times: usize,
}

#[derive(Default)]
pub struct Vim {
    mode: Mode,
    typed: Vec<K>,
    from: Option<Pos>,
    head: Option<Pos>,
    /// The selection that `from` and `head` made. Another one was made with the mouse.
    shown: Option<Sel>,
    /// The column for going up and down, in letters.
    col: Option<usize>,
    letter: Option<Move>,
    /// The words that were looked for, and whether upwards.
    seek: Option<(String, bool)>,
    regs: HashMap<char, Reg>,
    clip: Clip,
    marks: HashMap<char, Pos>,
    last: Option<(Cmd, Option<Vec<Data>>)>,
    ins: Option<Ins>,
    again: Option<(Mode, Pos, Pos)>,
    recording: Option<(char, Vec<Tok>)>,
    macros: HashMap<char, Vec<Tok>>,
    last_macro: Option<char>,
    queue: VecDeque<Tok>,
    /// Keys are kept while the clipboard or the layout is asked.
    busy: bool,
    playing: bool,
}

/// The block under the cursor, to find where it is.
const AT: &str = "vim-at";
/// Room kept above and below the cursor.
const EDGE: f32 = 60.0;
/// A macro that runs itself stops here.
const MOST_STEPS: usize = 20_000;

pub fn on(s: &App) -> bool {
    s.prefs.vim && !s.reads()
}

pub fn toggle(s: &mut App, tx: &mut Tx) {
    s.set_prefs(|p, _| p.vim = !p.vim);
    s.vim = Vim::default();
    s.say(if s.prefs.vim { "Vim keys are on in notes" } else { "Vim keys are off" }, None, tx);
}

/// Another note is open. Copies, the last change and recordings go along.
pub fn closed(s: &mut App) {
    let v = &mut s.vim;
    (v.mode, v.ins, v.busy, v.again, v.shown) = (Mode::Normal, None, false, None, None);
    v.typed.clear();
    v.marks.clear();
    v.queue.clear();
}

/// Letters go into the text.
pub fn writes(s: &App) -> bool {
    s.vim.mode == Mode::Insert
}

/// The text is written in at once, as in a new note.
pub fn write(s: &mut App) {
    if on(s) && let Some(head) = s.doc.selection().map(|x| x.head) {
        begin(s, head, s.doc.group(), 1);
    }
}

/// The keyboard left the text.
pub fn left(s: &mut App) {
    s.vim.mode = Mode::Normal;
    s.vim.ins = None;
    s.vim.typed.clear();
}

/// The note was edited while writing.
pub fn edited(s: &mut App) {
    let Some(head) = s.doc.selection().map(|x| x.head) else { return };
    let before = |a: Pos, b: Pos| s.doc.find(a.id).zip(s.doc.find(b.id)).is_none_or(|(x, y)| (x, a.at) <= (y, b.at));
    if let Some(i) = &mut s.vim.ins {
        i.head = head;
        if !before(i.start, head) {
            i.start = head;
        }
    }
}

// Where the cursor is.

fn spot(s: &App, p: Pos) -> Option<Spot> {
    let b = s.doc.find(p.id)?;
    Some((b, p.at.min(motion::text(&s.doc, b).len())))
}

fn pos(s: &App, at: Spot) -> Pos {
    Pos { id: s.doc.blocks()[at.0].id, at: at.1 }
}

fn letter(s: &App, at: Spot) -> Spot {
    (at.0, motion::on_letter(motion::text(&s.doc, at.0), at.1))
}

#[derive(Clone, Copy, Debug)]
struct Here {
    mode: Mode,
    from: Spot,
    head: Spot,
}

/// Worked out from the selection, because the mouse and the rest of the app move it too.
fn here(s: &App) -> Option<Here> {
    let v = &s.vim;
    let sel = s.doc.selection()?;
    let (a, b) = (spot(s, sel.anchor)?, spot(s, sel.head)?);
    if v.mode == Mode::Insert {
        return Some(Here { mode: v.mode, from: a, head: b });
    }
    if v.mode.selects() && v.shown == Some(sel)
        && let Some((from, head)) = v.from.and_then(|p| spot(s, p)).zip(v.head.and_then(|p| spot(s, p)))
    {
        return Some(Here { mode: v.mode, from, head });
    }
    if a == b {
        let head = letter(s, b);
        return Some(Here { mode: Mode::Normal, from: head, head });
    }
    let last = |at: Spot| (at.0, motion::before(motion::text(&s.doc, at.0), at.1));
    let (from, head) = if a < b { (a, last(b)) } else { (last(a), b) };
    Some(Here { mode: Mode::Visual, from, head })
}

/// Moves the cursor, and the selection with it.
fn put(s: &mut App, mode: Mode, from: Spot, head: Spot) {
    let (from, head) = (letter(s, from), letter(s, head));
    s.vim.mode = mode;
    let end = |at: Spot| {
        let t = motion::text(&s.doc, at.0);
        let l = motion::around(t, at.1);
        (at.0, if at.1 < l.end { motion::after(t, at.1) } else { at.1 })
    };
    let line = |at: Spot| motion::around(motion::text(&s.doc, at.0), at.1);
    let (a, b) = match mode {
        Mode::Visual if from <= head => (from, end(head)),
        Mode::Visual => (end(from), head),
        Mode::Lines if from <= head => ((from.0, line(from).start), (head.0, line(head).end)),
        Mode::Lines => ((from.0, line(from).end), (head.0, line(head).start)),
        _ => (head, head),
    };
    let sel = Sel { anchor: pos(s, a), head: pos(s, b) };
    s.doc.select(sel, false);
    s.doc.seal();
    if mode.selects() {
        let (f, h) = (pos(s, from), pos(s, head));
        (s.vim.from, s.vim.head, s.vim.shown) = (Some(f), Some(h), s.doc.selection());
        s.vim.again = Some((mode, f, h));
    }
}

/// What the keys do now, while the text has them.
pub fn mode(s: &App) -> Option<Mode> {
    let writes = s.doc.focus().and_then(|id| s.doc.get(id)).is_some_and(|b| b.edit.focused);
    if !on(s) || !writes || s.picked.is_some() { None } else { here(s).map(|h| h.mode) }
}

fn normal_at(s: &mut App, at: Spot) {
    put(s, Mode::Normal, at, at);
}

#[derive(Clone, Copy, PartialEq)]
enum View {
    /// Only as far as it takes to see the cursor.
    Near,
    Middle,
    Top,
    Bottom,
}

fn reveal(s: &App, how: View, tx: &mut Tx) {
    let Some(row) = s.doc.focus().map(|id| editor::row_of(s, id)) else { return };
    tx.read_highlights_after_layout("page", [AT], move |_: &mut App, batch, tx| {
        let Some([.., high]) = batch.viewport_rect else { return };
        let Some(at) = batch.highlights.first().and_then(|h| h.as_ref()) else {
            return tx.scroll_center_highlight_in_instant("page", row, AT);
        };
        let [_, y, _, h] = at.viewport_rect;
        let edge = EDGE.min(high / 4.0);
        let by = match how {
            View::Near if y < edge => y - edge,
            View::Near => (y + h - (high - edge)).max(0.0),
            View::Middle => y + (h - high) / 2.0,
            View::Top => y - edge,
            View::Bottom => y + h - (high - edge),
        };
        let was = batch.scroll_offset[1];
        let to = (was + by).clamp(0.0, batch.scroll_max[1].max(0.0));
        if (to - was).abs() > 0.5 { tx.scroll_to_instant("page", 0.0, to) } else { tx.live_only() }
    });
}

// Drawing.

/// The block that is the cursor, in the field of block `id`.
pub fn cursor(s: &App, t: Theme, id: u64) -> Option<Vec<TextHighlight>> {
    if !on(s) || s.vim.mode == Mode::Insert {
        return None;
    }
    let h = here(s)?;
    let b = &s.doc.blocks()[h.head.0];
    if b.id != id {
        // The end of a selection that began here is drawn elsewhere.
        return Some(Vec::new());
    }
    if !b.edit.focused {
        return Some(Vec::new());
    }
    let words = &b.edit.text;
    let to = motion::after(words, h.head.1);
    // Where there is no letter it is as wide as one would be.
    Some(vec![if motion::around(words, h.head.1).is_empty() {
        TextHighlight::caret(h.head.1, t.accent).caret_width((t.words(b.kind).size * 0.5).round()).key(AT)
    } else {
        TextHighlight::new(h.head.1..to, t.accent).color(t.on_accent).pad(0.0).radius(2.0).key(AT)
    }])
}

/// The mode, in the bar over the page, while the keys are for Vim.
pub fn chip(s: &App, t: Theme) -> Option<El> {
    let mode = mode(s)?;
    let dot = match mode { Mode::Normal => t.blue, Mode::Insert => t.green, _ => t.violet };
    let typed: String = s.vim.typed.iter().map(|k| k.letter.map_or_else(|| k.name.clone(), String::from)).collect();
    // Of a long search, the end, where you are writing.
    let most = if s.pane.get() > 0.0 && s.pane.get() < 440.0 { 8 } else { 14 };
    let typed = match typed.chars().count() {
        n if n > most => format!("\u{2026}{}", typed.chars().skip(n - most + 1).collect::<String>()),
        _ => typed,
    };
    let more = match &s.vim.recording {
        _ if !typed.is_empty() => typed,
        Some((c, _)) => format!("Recording {c}"),
        None => String::new(),
    };
    Some(row().key("vim-mode").h(26.0).ml(6.0).px(10.0).gap(8.0).items_center().radius(8.0).border(1.0, t.line)
        .role("status").label(format!("Vim, {}", mode.name()))
        .child(el().size(7.0, 7.0).radius(3.5).fill(dot))
        .child(text(mode.name()).font(theme::UI_STRONG).color(t.ink))
        .children((!more.is_empty()).then(|| ui::caps(t, &[more]))))
}

// Keys.

fn token(ev: &KeyEvent, tx: &Tx) -> Option<K> {
    let m = ev.mods;
    let plain = !m.cmd && !m.alt && !m.logo && !(keys::MAC && m.ctrl);
    let named = |name: &str| Some(K { name: name.into(), letter: None });
    let (base, place) = (tx.key_base(), keys::place(tx.physical_key()));
    match &ev.key {
        Key::Text(t) => {
            let mut all = t.chars();
            let c = all.next().filter(|c| all.next().is_none() && !c.is_control())?;
            // On a Mac many signs are typed with Option.
            if plain || (keys::MAC && m.alt && !m.cmd && !m.ctrl && c.is_ascii_punctuation()) {
                // Letters of other alphabets do what the key does on a Latin keyboard.
                let latin = if c.is_ascii() { Some(c) } else { base.filter(char::is_ascii).or(place) };
                let name = latin.map(|l| if m.shift && l != c { l.to_ascii_uppercase() } else { l }).unwrap_or(c);
                return Some(K { name: name.into(), letter: Some(c) });
            }
        }
        Key::Escape if plain => return named("<esc>"),
        Key::Enter if plain => return named("<cr>"),
        Key::Backspace if plain => return named("<bs>"),
        Key::Delete if plain => return named("<del>"),
        Key::Left if plain && !m.shift => return named("<left>"),
        Key::Right if plain && !m.shift => return named("<right>"),
        Key::Up if plain && !m.shift => return named("<up>"),
        Key::Down if plain && !m.shift => return named("<down>"),
        Key::Home if plain && !m.shift => return named("<home>"),
        Key::End if plain && !m.shift => return named("<end>"),
        Key::PageUp if plain => return named("<c-b>"),
        Key::PageDown if plain => return named("<c-f>"),
        _ => {}
    }
    let pressed = keys::pressed(ev, base, place)?;
    // Undo as everybody has it, but without selecting what changed.
    match pressed.as_str() {
        "mod+z" => return named("<undo>"),
        "mod+shift+z" | "mod+y" => return named("<c-r>"),
        _ => {}
    }
    match pressed.strip_prefix(if keys::MAC { "ctrl+" } else { "mod+" })? {
        "d" => named("<c-d>"),
        "u" => named("<c-u>"),
        "r" => named("<c-r>"),
        "[" => named("<esc>"),
        _ => None,
    }
}

/// A key before the text gets it. True when it was for Vim.
pub fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let k = token(ev, tx);
    let esc = k.as_ref().is_some_and(|k| k.name == "<esc>");
    if s.vim.mode == Mode::Insert {
        let head = s.doc.selection().map(|x| x.head);
        if let Some(i) = &mut s.vim.ins
            && let Some(head) = head.filter(|h| *h != i.head)
        {
            // The caret was taken somewhere else, and what is written from here on is what `.` repeats.
            (i.start, i.head, i.times) = (head, head, 1);
            if let Some(b) = s.doc.get(head.id) { i.kind = b.kind }
        }
        if !esc || s.seek.is_some() {
            return false;
        }
        stop(s, tx);
        return true;
    }
    let Some(k) = k else { return false };
    if esc && s.seek.is_some() {
        return false;
    }
    // Holding Escape down stops at the first thing it does.
    if esc && tx.key_repeat() {
        return true;
    }
    take(s, Tok::Key(k), tx);
    true
}

/// Words that a dead key or an input method put into the text while the keys are commands.
pub fn typed_in(s: &mut App, words: &str, tx: &mut Tx) {
    for c in words.chars() {
        take(s, Tok::Key(K { name: c.into(), letter: Some(c) }), tx);
    }
}

/// These keys, one after the other, at the next poll.
pub fn play(s: &mut App, keys: &str) {
    s.vim.queue.extend(keys.chars().map(|c| Tok::Key(K { name: c.into(), letter: Some(c) })));
}

pub fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let any = !s.vim.queue.is_empty() && !s.vim.busy;
    if any {
        pump(s, tx);
    }
    any
}

fn take(s: &mut App, t: Tok, tx: &mut Tx) {
    s.vim.queue.push_back(t);
    pump(s, tx);
}

fn pump(s: &mut App, tx: &mut Tx) {
    let mut steps = 0;
    while !s.vim.busy && let Some(t) = s.vim.queue.pop_front() {
        steps += 1;
        if steps > MOST_STEPS {
            s.vim.queue.clear();
            break;
        }
        match t {
            Tok::Key(k) if s.vim.mode == Mode::Insert => write_key(s, &k, tx),
            Tok::Key(k) => command_key(s, k, tx),
            Tok::Words(w) if s.vim.mode == Mode::Insert => put_words(s, &w, tx),
            Tok::Words(_) => {}
        }
    }
    if s.vim.queue.is_empty() && !s.vim.busy {
        s.vim.playing = false;
    }
}

/// A key while writing that came from a recording, or before the text was ready for it.
fn write_key(s: &mut App, k: &K, tx: &mut Tx) {
    let now = tx.clock();
    match (k.name.as_str(), k.letter) {
        ("<esc>", _) => return stop(s, tx),
        ("<cr>", _) => s.doc.enter(now),
        ("<bs>", _) => {
            if !s.doc.backspace(now) && let Some(at) = here(s).map(|h| h.head) {
                let from = (at.0, motion::before(motion::text(&s.doc, at.0), at.1));
                cut(s, from, at, now);
            }
        }
        (_, Some(c)) => s.doc.type_text(c.encode_utf8(&mut [0; 4]), now),
        _ => return,
    }
    edited(s);
    done(s, true, View::Near, tx);
}

fn searching(typed: &[K]) -> Option<usize> {
    // Only where a move can be: `r/` and `f/` are something else.
    (0..typed.len()).find(|i| matches!(typed[*i].name.as_str(), "/" | "?") && matches!(read(&typed[..*i], false, false), Read::Wait))
        .filter(|i| *i == 0 || !matches!(typed[*i - 1].name.as_str(), "f" | "F" | "t" | "T" | "r" | "\"" | "m" | "'" | "`" | "q" | "@"))
}

fn command_key(s: &mut App, k: K, tx: &mut Tx) {
    if !s.vim.playing && let Some((_, r)) = &mut s.vim.recording {
        r.push(Tok::Key(k.clone()));
    }
    let mode = here(s).map_or(Mode::Normal, |h| h.mode);
    match k.name.as_str() {
        "<esc>" => {
            let Some(h) = here(s) else { return editor::leave(s, tx) };
            if !s.vim.typed.is_empty() {
                s.vim.typed.clear();
            } else if mode.selects() {
                normal_at(s, h.head);
                done(s, false, View::Near, tx);
            } else if !s.vim.playing {
                editor::leave(s, tx);
            }
            return;
        }
        "<bs>" if let Some(i) = searching(&s.vim.typed) => {
            s.vim.typed.pop();
            if s.vim.typed.len() <= i {
                s.vim.typed.clear();
            }
            return;
        }
        _ => {}
    }
    s.vim.typed.push(k);
    match read(&s.vim.typed, mode.selects(), s.vim.recording.is_some()) {
        Read::Wait => {}
        Read::No => {
            s.vim.typed.clear();
            s.vim.queue.clear();
        }
        Read::Cmd(c) => {
            s.vim.typed.clear();
            if !run(s, &c, tx) {
                // As in Vim, a recording stops at what can't be done.
                s.vim.queue.clear();
            }
        }
    }
}

enum Read {
    Wait,
    No,
    Cmd(Cmd),
}

/// Makes a command of the keys typed so far.
fn read(typed: &[K], selects: bool, records: bool) -> Read {
    let mut i = 0;
    let (mut reg, mut count) = (None, None::<usize>);
    let number = |i: &mut usize| {
        let mut n = None::<usize>;
        while let Some(d) = typed.get(*i).and_then(|k| k.name.parse::<usize>().ok()).filter(|d| *d < 10 && (*d > 0 || n.is_some())) {
            n = Some(n.unwrap_or(0).saturating_mul(10).saturating_add(d).min(9999));
            *i += 1;
        }
        n
    };
    loop {
        if typed.get(i).is_some_and(|k| k.name == "\"") {
            let Some(r) = typed.get(i + 1) else { return Read::Wait };
            let Some(c) = r.letter.filter(|c| c.is_ascii_alphanumeric() || "\"+*_".contains(*c)) else { return Read::No };
            reg = Some(c);
            i += 2;
        } else if let Some(n) = number(&mut i) {
            count = Some(n);
        } else {
            break;
        }
    }
    let Some(k) = typed.get(i) else { return Read::Wait };
    let next = typed.get(i + 1);
    let cmd = |op, what| Read::Cmd(Cmd { reg, count, op, what });
    let doing = |c| cmd(None, What::Do(c));
    match k.name.as_str() {
        "<undo>" => return doing('u'),
        "<c-r>" => return doing('R'),
        _ => {}
    }
    // `gu`, `gU` and `g~` change the case, and `~` alone does for what is selected.
    let (op, used) = match (k.name.as_str(), next.map(|k| k.name.as_str())) {
        ("d" | "c" | "y" | ">" | "<", _) => (k.name.chars().next(), 1),
        ("g", Some("u")) => (Some('u'), 2),
        ("g", Some("U")) => (Some('U'), 2),
        ("g", Some("~")) => (Some('~'), 2),
        ("~" | "u" | "U", _) if selects => (k.name.chars().next(), 1),
        _ => (None, 0),
    };
    if selects {
        let sel = |op, lines| cmd(Some(op), What::Selected { lines });
        if let Some(op) = op {
            return sel(op, matches!(op, '>' | '<'));
        }
        match k.name.as_str() {
            "x" | "<del>" => return sel('d', false),
            "X" | "D" => return sel('d', true),
            "s" => return sel('c', false),
            "C" | "S" | "R" => return sel('c', true),
            "Y" => return sel('y', true),
            "J" => return sel('J', true),
            "p" | "P" => return sel('p', false),
            "r" => return match next {
                None => Read::Wait,
                Some(n) => n.letter.map_or(Read::No, |c| cmd(Some('r'), What::With('r', c))),
            },
            "i" | "a" => return match next {
                None => Read::Wait,
                Some(n) => n.letter.map_or(Read::No, |c| cmd(None, What::Part(k.name == "a", c))),
            },
            "o" | "v" | "V" | ":" => return doing(k.name.chars().next().unwrap_or('v')),
            _ => {}
        }
    } else if let Some(op) = op {
        i += used;
        if let Some(n) = number(&mut i) {
            count = Some(count.unwrap_or(1).saturating_mul(n).min(9999));
        }
        let cmd = |what| Read::Cmd(Cmd { reg, count, op: Some(op), what });
        let Some(k) = typed.get(i) else { return Read::Wait };
        let next = typed.get(i + 1);
        if k.name.chars().eq([op]) || (used == 2 && k.name == "g" && next.is_some_and(|n| n.name.chars().eq([op]))) {
            return cmd(What::Lines);
        }
        if k.name == "g" && next.is_none() {
            return Read::Wait;
        }
        if matches!(k.name.as_str(), "i" | "a") {
            return match next {
                None => Read::Wait,
                Some(n) => n.letter.map_or(Read::No, |c| cmd(What::Part(k.name == "a", c))),
            };
        }
        return match go(&typed[i..]) {
            Ok(Some(m)) if !matches!(m.key.as_str(), "gj" | "gk") => cmd(What::Go(m)),
            Ok(None) => Read::Wait,
            _ => Read::No,
        };
    }
    match (k.name.as_str(), next) {
        ("x" | "X" | "s" | "S" | "D" | "C" | "Y" | "p" | "P" | "i" | "a" | "I" | "A" | "o" | "O" | "J" | "~" | "u" | "." | "&" | ":", _) => {
            return doing(k.name.chars().next().unwrap_or('x'));
        }
        ("v" | "V", _) => return doing(k.name.chars().next().unwrap_or('v')),
        ("<del>", _) => return doing('x'),
        ("<cr>", _) if count.is_none() => return doing('\n'),
        ("q", _) if records => return doing('q'),
        ("g", Some(n)) if matches!(n.name.as_str(), "d" | "x") => return doing('l'),
        ("g", Some(n)) if n.name == "v" => return doing('g'),
        ("g", Some(n)) if n.name == "i" => return doing('h'),
        ("z", Some(n)) => return match n.name.as_str() {
            "z" | "." => cmd(None, What::With('z', 'z')),
            "t" | "<cr>" => cmd(None, What::With('z', 't')),
            "b" | "-" => cmd(None, What::With('z', 'b')),
            _ => Read::No,
        },
        ("r" | "m" | "q" | "@", Some(n)) => {
            let c = if n.name == "<cr>" { Some('\n') } else { n.letter };
            return c.map_or(Read::No, |c| cmd(None, What::With(k.name.chars().next().unwrap_or('r'), c)));
        }
        ("r" | "m" | "q" | "@" | "z" | "g", None) => return Read::Wait,
        _ => {}
    }
    match go(&typed[i..]) {
        Ok(Some(m)) => cmd(None, What::Go(m)),
        Ok(None) => Read::Wait,
        Err(()) => Read::No,
    }
}

/// A move at the start of `typed`. `None` when more has to come.
fn go(typed: &[K]) -> Result<Option<Move>, ()> {
    let key = typed[0].name.as_str();
    let plain = |key: &str| Ok(Some(Move { key: key.into(), ..Move::default() }));
    match key {
        "h" | "j" | "k" | "l" | " " | "0" | "^" | "$" | "_" | "|" | "+" | "-" | "G" | "{" | "}" | "(" | ")" | "w" | "W" | "e" | "E" | "b" | "B" | "%"
        | ";" | "," | "n" | "N" | "*" | "#" | "<left>" | "<right>" | "<up>" | "<down>" | "<bs>" | "<cr>" | "<home>" | "<end>"
        | "<c-d>" | "<c-u>" | "<c-f>" | "<c-b>" => plain(key),
        "g" => match typed.get(1).map(|k| k.name.as_str()) {
            None => Ok(None),
            Some(k @ ("g" | "j" | "k" | "e" | "E" | "_")) => plain(&format!("g{k}")),
            Some("<up>") => plain("gk"),
            Some("<down>") => plain("gj"),
            _ => Err(()),
        },
        "f" | "F" | "t" | "T" | "'" | "`" => match typed.get(1) {
            None => Ok(None),
            Some(k) => k.letter.ok_or(()).map(|c| Some(Move { key: key.into(), letter: Some(c), ..Move::default() })),
        },
        "/" | "?" => {
            if typed.last().is_none_or(|k| k.name != "<cr>") {
                return Ok(None);
            }
            Ok(Some(Move { key: key.into(), words: typed[1..].iter().filter_map(|k| k.letter).collect(), ..Move::default() }))
        }
        _ => Err(()),
    }
}

// Commands.

/// After each command.
fn done(s: &mut App, changed: bool, how: View, tx: &mut Tx) {
    s.goal = None;
    s.slash = None;
    s.hang = None;
    if changed {
        s.changed(tx);
    }
    reveal(s, how, tx);
}

/// Starts writing at `at`.
fn begin(s: &mut App, at: Pos, group: u64, times: usize) {
    s.vim.mode = Mode::Insert;
    s.doc.caret(at.id, at.at);
    let kind = s.doc.get(at.id).map_or(Kind::Text, |b| b.kind);
    s.vim.ins = Some(Ins { start: at, kind, head: at, group, times });
}

/// Back from writing.
fn stop(s: &mut App, tx: &mut Tx) {
    let Some(head) = s.doc.selection().map(|x| x.head) else { return editor::leave(s, tx) };
    let ins = s.vim.ins.take();
    let mut words = Vec::new();
    if let Some(i) = &ins {
        if let (Some(a), Some(b)) = (spot(s, i.start), spot(s, head)) {
            words = s.doc.between(a, b);
        }
        if let Some(d) = words.first_mut().filter(|d| std::mem::discriminant(&d.kind) == std::mem::discriminant(&i.kind) && !d.kind.fixed()) {
            d.kind = Kind::Text;
        }
        for _ in 1..i.times {
            put_words(s, &words, tx);
        }
        s.doc.join_since(i.group);
        if let Some(l) = &mut s.vim.last {
            l.1 = Some(words.clone());
        }
    }
    if !s.vim.playing && let Some((_, r)) = &mut s.vim.recording {
        r.push(Tok::Words(words));
        r.push(Tok::Key(K { name: "<esc>".into(), letter: None }));
    }
    s.vim.mode = Mode::Normal;
    s.vim.col = None;
    if let Some(at) = s.doc.selection().and_then(|x| spot(s, x.head)) {
        let t = motion::text(&s.doc, at.0);
        let start = motion::around(t, at.1).start;
        let back = if at.1 > start { motion::before(t, at.1) } else { at.1 };
        s.vim.marks.insert('^', pos(s, at));
        normal_at(s, (at.0, back));
    }
    done(s, true, View::Near, tx);
}

/// Words that were written before, once more.
fn put_words(s: &mut App, words: &[Data], tx: &mut Tx) {
    if words.is_empty() {
        return;
    }
    let plain = s.doc.focus().and_then(|id| s.doc.get(id)).is_some_and(|b| !b.kind.takes_marks());
    match words {
        [d] if plain => s.doc.type_text(&d.text, tx.clock()),
        _ => s.doc.paste(words.to_vec(), tx.clock()),
    }
    edited(s);
}

/// Takes out from `a` up to `b`.
fn cut(s: &mut App, a: Spot, b: Spot, now: f64) {
    let sel = Sel { anchor: pos(s, a), head: pos(s, b) };
    s.doc.seal();
    s.doc.select(sel, false);
    s.doc.delete_selection(now);
}

/// Keeps `blocks` for putting them somewhere else, here and in other apps.
fn keep(s: &mut App, name: Option<char>, blocks: Vec<Data>, lines: bool, tx: &mut Tx) {
    match name {
        Some('_') => {}
        Some(c) if c.is_ascii_alphanumeric() => {
            let r = s.vim.regs.entry(c.to_ascii_lowercase()).or_default();
            if c.is_ascii_uppercase() && !r.blocks.is_empty() {
                match r.blocks.last_mut().filter(|_| !lines && !r.lines) {
                    Some(last) => {
                        let mut more = blocks.into_iter();
                        if let Some(first) = more.next() { last.push(&first) }
                        r.blocks.extend(more);
                    }
                    None => r.blocks.extend(blocks),
                }
                r.lines |= lines;
            } else {
                *r = Reg { blocks, lines };
            }
        }
        _ => {
            let c = clip::content(&blocks);
            let words = c.text().to_owned();
            s.vim.regs.insert('"', Reg { blocks, lines });
            s.vim.clip = Clip::Ours;
            tx.copy_rich_then(c, move |s: &mut App, r, tx| {
                if r.is_ok() { s.vim.clip = Clip::Given(words) }
                tx.live_only();
            });
        }
    }
}

/// What `m` means now: `n` is `/` with the words from before, `;` is `f` with its letter.
fn meant(s: &mut App, m: &Move, head: Spot) -> Option<Move> {
    let turned = |key: &str| match key { "f" => "F", "F" => "f", "t" => "T", "T" => "t", "/" => "?", _ => "/" }.to_owned();
    match m.key.as_str() {
        "f" | "F" | "t" | "T" => s.vim.letter = Some(m.clone()),
        ";" => return s.vim.letter.clone(),
        "," => return s.vim.letter.clone().map(|l| Move { key: turned(&l.key), ..l }),
        "/" | "?" => {
            let words = if m.words.is_empty() { s.vim.seek.clone()?.0 } else { m.words.clone() };
            s.vim.seek = Some((words.clone(), m.key == "?"));
            return Some(Move { words, ..m.clone() });
        }
        "n" | "N" => {
            let (words, up) = s.vim.seek.clone()?;
            return Some(Move { key: if up == (m.key == "n") { "?" } else { "/" }.into(), words, letter: None });
        }
        "*" | "#" => {
            let (a, b, _) = motion::part(&s.doc, false, 'w', head)?;
            let words = motion::text(&s.doc, a.0)[a.1..b.1].trim().to_owned();
            if words.is_empty() {
                return None;
            }
            s.vim.seek = Some((words.clone(), m.key == "#"));
            return Some(Move { key: if m.key == "#" { "?" } else { "/" }.into(), words, letter: None });
        }
        _ => {}
    }
    Some(m.clone())
}

/// Where a move goes from `head`.
fn target(s: &mut App, all: &[Line], m: &Move, n: usize, counted: bool, op: bool, head: Spot, tx: &mut Tx) -> Option<To> {
    let meant = meant(s, m, head)?;
    let col = s.vim.col.unwrap_or_else(|| motion::column(&s.doc, head));
    match meant.key.as_str() {
        "'" | "`" => {
            let c = meant.letter?;
            let p = *s.vim.marks.get(&if c == '`' { '\'' } else { c })?;
            let at = spot(s, p)?;
            let lines = meant.key == "'";
            let at = if lines { (at.0, motion::first_word(motion::text(&s.doc, at.0), motion::around(motion::text(&s.doc, at.0), at.1))) } else { at };
            return Some(To { at, with: false, lines });
        }
        "<c-d>" | "<c-u>" | "<c-f>" | "<c-b>" => {
            let whole = matches!(meant.key.as_str(), "<c-f>" | "<c-b>");
            let down = matches!(meant.key.as_str(), "<c-d>" | "<c-f>");
            let room = (s.window.get().1 - 48.0).max(100.0) * if whole { 0.9 } else { 0.5 };
            let i = motion::line_of(all, head);
            let mut left = room * n as f32;
            let t = s.theme();
            let mut lines = 0;
            let mut seen = None;
            let mut j = i;
            while left > 0.0 {
                let Some(next) = (if down { Some(j + 1).filter(|x| *x < all.len()) } else { j.checked_sub(1) }) else { break };
                if seen != Some(all[next].block) {
                    left -= editor::height_guess(s, t, all[next].block);
                    seen = Some(all[next].block);
                } else {
                    left -= t.words(Kind::Code).line_height;
                }
                j = next;
                lines += 1;
            }
            return (lines > 0).then(|| To { at: motion::at_column(&s.doc, all[j], col), with: false, lines: true });
        }
        _ => {}
    }
    let ask = |n| Asked { m: &meant, n, counted, op, col };
    let mut to = motion::go(&s.doc, all, head, &ask(n));
    // `;` after `t` would stay before the same letter for ever.
    if matches!(m.key.as_str(), ";" | ",") && matches!(meant.key.as_str(), "t" | "T") && to.is_some_and(|t| t.at == head) {
        to = motion::go(&s.doc, all, head, &ask(n + 1));
    }
    if to.is_none() && matches!(meant.key.as_str(), "/" | "?") {
        s.say(format!("\u{201c}{}\u{201d} isn\u{2019}t in this note", meant.words), None, tx);
    }
    to
}

/// What an operator takes when `to` is where the move went: from, up to, and whether as lines.
fn taken(s: &App, head: Spot, to: To) -> (Spot, Spot, bool) {
    let (a, mut b) = if head <= to.at { (head, to.at) } else { (to.at, head) };
    if to.lines {
        return (a, b, true);
    }
    if to.with {
        let t = motion::text(&s.doc, b.0);
        b.1 = motion::after(t, b.1).min(motion::around(t, b.1).end.max(b.1));
        return (a, b, false);
    }
    let (ta, tb) = (motion::text(&s.doc, a.0), motion::text(&s.doc, b.0));
    let first = motion::around(ta, a.1);
    if (a.0 != b.0 || b.1 > first.end) && motion::around(tb, b.1).start == b.1 {
        // Up to the start of a line is up to the end of the one before, and whole lines if it began at the start too.
        let all = motion::lines(&s.doc);
        let l = all[motion::line_of(&all, b).saturating_sub(1)];
        return (a, (l.block, l.to), a.1 <= motion::first_word(ta, first));
    }
    (a, b, false)
}

fn run(s: &mut App, c: &Cmd, tx: &mut Tx) -> bool {
    let Some(h) = here(s) else { return false };
    let was = s.vim.mode;
    s.vim.mode = h.mode;
    let all = motion::lines(&s.doc);
    let n = c.count.unwrap_or(1);
    let group = s.doc.group();
    let now = tx.clock();
    if !matches!(&c.what, What::Go(_)) {
        s.vim.col = None;
    }
    let area = match &c.what {
        What::Go(m) => {
            if matches!(m.key.as_str(), "gj" | "gk") {
                return on_screen(s, m.key == "gj", n, tx);
            }
            let keeps = matches!(m.key.as_str(), "j" | "k" | "<up>" | "<down>" | "<c-d>" | "<c-u>" | "<c-f>" | "<c-b>");
            let col = s.vim.col.unwrap_or_else(|| motion::column(&s.doc, h.head));
            let to = match (c.op, m.key.as_str()) {
                (Some('c'), "w" | "W") if let Some(to) = to_word_end(s, &all, m, n, h.head) => Some(to),
                _ => target(s, &all, m, n, c.count.is_some(), c.op.is_some(), h.head, tx),
            };
            let Some(to) = to else { return false };
            if c.op.is_none() {
                if matches!(m.key.as_str(), "G" | "gg" | "/" | "?" | "n" | "N" | "*" | "#" | "'" | "`" | "%" | "(" | ")" | "{" | "}") {
                    let p = pos(s, h.head);
                    s.vim.marks.insert('\'', p);
                }
                s.vim.col = if keeps { Some(col) } else if matches!(m.key.as_str(), "$" | "<end>") { Some(usize::MAX) } else { None };
                put(s, h.mode, h.from, to.at);
                let how = if m.key.starts_with("<c-") { View::Middle } else { View::Near };
                done(s, false, how, tx);
                return true;
            }
            s.vim.col = None;
            taken(s, h.head, to)
        }
        What::Part(whole, what) => {
            let Some((a, b, lines)) = motion::part(&s.doc, *whole, *what, h.head) else { return false };
            if c.op.is_none() {
                let last = (b.0, motion::before(motion::text(&s.doc, b.0), b.1).max(a.1));
                put(s, if lines { Mode::Lines } else { h.mode }, a, last);
                done(s, false, View::Near, tx);
                return true;
            }
            (a, b, lines)
        }
        What::Lines => {
            let i = motion::line_of(&all, h.head);
            let j = (i + n - 1).min(all.len() - 1);
            (h.head, (all[j].block, all[j].to), true)
        }
        What::Selected { .. } | What::With('r', _) if h.mode.selects() => {
            let (a, last) = if h.from <= h.head { (h.from, h.head) } else { (h.head, h.from) };
            let t = motion::text(&s.doc, last.0);
            let b = (last.0, if last.1 < motion::around(t, last.1).end { motion::after(t, last.1) } else { last.1 });
            (a, b, h.mode == Mode::Lines || matches!(c.what, What::Selected { lines: true }))
        }
        What::Selected { .. } => return false,
        What::Same { lines, down, letters } => {
            let i = motion::line_of(&all, h.head);
            let l = all[(i + down).min(all.len() - 1)];
            let t = motion::text(&s.doc, l.block);
            let mut to = if *down == 0 { h.head.1 } else { l.from };
            for _ in 0..*letters {
                to = if to < l.to { motion::after(t, to) } else { to };
            }
            (h.head, (l.block, if *lines { l.to } else { to }), *lines)
        }
        What::Do(d) => return simple(s, c, *d, h, &all, group, was, tx),
        What::With(d, x) => return with(s, c, *d, *x, h, group, tx),
    };
    let (a, b, lines) = area;
    let op = c.op.unwrap_or('d');
    let count = if matches!(c.what, What::Selected { .. }) { n } else { 1 };
    // Done again without a selection, it takes as much as this time.
    let mut again = c.clone();
    if matches!(c.what, What::Selected { .. }) {
        let (i, j) = (motion::line_of(&all, a), motion::line_of(&all, b));
        let from = if i == j { a.1 } else { all[j].from };
        let letters = motion::column(&s.doc, b) - motion::column(&s.doc, (b.0, from));
        again.what = What::Same { lines, down: j - i, letters };
    }
    if op == 'p' {
        return paste(s, c, true, tx);
    }
    if op == 'y' {
        let blocks = if lines { lines_of(s, &all, a, b) } else { s.doc.between(a, b) };
        if blocks.is_empty() && !lines {
            normal_at(s, h.head);
            return false;
        }
        keep(s, c.reg, blocks, lines, tx);
        // Lines stay where the cursor is, unless they began above it.
        let first = motion::line_of(&all, a);
        let to = if !lines { a } else if motion::line_of(&all, h.head) == first && !h.mode.selects() { h.head } else { motion::at_column(&s.doc, all[first], motion::column(&s.doc, h.head)) };
        normal_at(s, to);
        done(s, false, View::Near, tx);
        return true;
    }
    s.vim.last = Some((again, None));
    match op {
        'd' | 'c' => {
            if a == b && !lines && op == 'd' {
                return false;
            }
            let blocks = if lines { lines_of(s, &all, a, b) } else { s.doc.between(a, b) };
            if !blocks.is_empty() {
                keep(s, c.reg, blocks, lines, tx);
            }
            let to = match (lines, op) {
                (true, 'd') => cut_lines(s, &all, a, b, now),
                (true, _) => clear_lines(s, &all, a, b, now),
                _ => {
                    if a != b {
                        cut(s, a, b, now);
                    }
                    s.doc.selection().and_then(|x| spot(s, x.head)).unwrap_or(a)
                }
            };
            if op == 'c' {
                let to = pos(s, to);
                s.doc.caret_after(to.id, to.at);
                begin(s, to, group, 1);
            } else {
                landed(s, to, group);
            }
        }
        '>' | '<' => {
            for _ in 0..count {
                shift(s, &all, a, b, op == '>', now);
            }
            let l = all[motion::line_of(&all, a)];
            let to = motion::first_word(motion::text(&s.doc, a.0), motion::around(motion::text(&s.doc, a.0), l.from));
            landed(s, (a.0, to), group);
        }
        'u' | 'U' | '~' => {
            let (a2, b2) = if lines { edges(&all, a, b) } else { (a, b) };
            recase(s, a2, b2, |c| match op {
                'u' => c.to_lowercase().collect(),
                'U' => c.to_uppercase().collect(),
                _ => turned(c),
            }, now);
            landed(s, if lines && !h.mode.selects() { h.head } else { a }, group);
        }
        'J' => {
            let (i, j) = (motion::line_of(&all, a), motion::line_of(&all, b));
            let to = join(s, i, (j - i).max(1), now);
            landed(s, to.unwrap_or(a), group);
        }
        'r' => {
            let What::With(_, x) = c.what else { return false };
            let (a2, b2) = if lines { edges(&all, a, b) } else { (a, b) };
            recase(s, a2, b2, |_| x.into(), now);
            landed(s, a, group);
        }
        _ => return false,
    }
    done(s, true, View::Near, tx);
    true
}

fn edges(all: &[Line], a: Spot, b: Spot) -> (Spot, Spot) {
    let (x, y) = (all[motion::line_of(all, a)], all[motion::line_of(all, b)]);
    ((x.block, x.from), (y.block, y.to))
}

fn turned(c: char) -> String {
    if c.is_lowercase() { c.to_uppercase().collect() } else { c.to_lowercase().collect() }
}

/// The cursor after a change. All of the change is one step back.
fn landed(s: &mut App, at: Spot, group: u64) {
    let at = (at.0.min(s.doc.len() - 1), at.1);
    let at = letter(s, (at.0, at.1.min(motion::text(&s.doc, at.0).len())));
    let p = pos(s, at);
    if s.doc.group() > group {
        s.doc.caret_after(p.id, p.at);
        s.doc.join_since(group);
    }
    normal_at(s, at);
}

/// `cw` leaves the space after the word, and on the last letter of one it stays in it.
fn to_word_end(s: &App, all: &[Line], m: &Move, n: usize, head: Spot) -> Option<To> {
    let t = motion::text(&s.doc, head.0);
    t[head.1..].chars().next().filter(|c| !c.is_whitespace())?;
    let (_, b, _) = motion::part(&s.doc, false, if m.key == "W" { 'W' } else { 'w' }, head)?;
    let last = (b.0, motion::before(t, b.1));
    if n == 1 {
        return Some(To { at: last, with: true, lines: false });
    }
    let e = Move { key: if m.key == "W" { "E" } else { "e" }.into(), ..Move::default() };
    motion::go(&s.doc, all, last, &Asked { m: &e, n: n - 1, counted: true, op: true, col: 0 })
}

/// Commands of one key.
#[allow(clippy::too_many_arguments)]
fn simple(s: &mut App, c: &Cmd, d: char, h: Here, all: &[Line], group: u64, was: Mode, tx: &mut Tx) -> bool {
    let n = c.count.unwrap_or(1);
    let now = tx.clock();
    let (b, at) = h.head;
    let i = motion::line_of(all, h.head);
    let l = all[i];
    // Short for an operator and a move.
    let same = |op: char, key: &str| Cmd { op: Some(op), what: What::Go(Move { key: key.into(), ..Move::default() }), ..c.clone() };
    let short = match d {
        'x' => Some(same('d', "l")),
        'X' => Some(same('d', "h")),
        's' => Some(same('c', "l")),
        'D' => Some(same('d', "$")),
        'C' => Some(same('c', "$")),
        'S' => Some(Cmd { op: Some('c'), what: What::Lines, ..c.clone() }),
        'Y' => Some(Cmd { op: Some('y'), what: What::Lines, ..c.clone() }),
        _ => None,
    };
    if let Some(c) = short {
        // Nothing to take, and still something to write.
        if l.is_empty() && matches!(d, 's' | 'C') {
            s.vim.last = Some((c, None));
            let p = pos(s, h.head);
            begin(s, p, group, 1);
            done(s, false, View::Near, tx);
            return true;
        }
        return run(s, &c, tx);
    }
    match d {
        'i' | 'a' | 'I' | 'A' | 'h' => {
            let t = motion::text(&s.doc, b);
            let mut to = (b, match d {
                'a' if at < l.to => motion::after(t, at),
                'I' => motion::first_word(t, l.from..l.to),
                'A' => l.to,
                _ => at,
            });
            if d == 'h' && let Some(p) = s.vim.marks.get(&'^').and_then(|p| spot(s, *p)) {
                to = p;
            }
            s.vim.last = Some((c.clone(), None));
            let p = pos(s, to);
            s.doc.seal();
            begin(s, p, group, n);
            done(s, false, View::Near, tx);
        }
        'o' if h.mode.selects() => {
            put(s, h.mode, h.head, h.from);
            done(s, false, View::Near, tx);
        }
        'v' | 'V' => {
            let mode = if d == 'v' { Mode::Visual } else { Mode::Lines };
            if h.mode == mode { normal_at(s, h.head) } else { put(s, mode, if h.mode.selects() { h.from } else { h.head }, h.head) }
            done(s, false, View::Near, tx);
        }
        'g' => {
            let Some((mode, a, b)) = s.vim.again else { return false };
            let Some((a, b)) = spot(s, a).zip(spot(s, b)) else { return false };
            put(s, mode, a, b);
            done(s, false, View::Near, tx);
        }
        'o' | 'O' => {
            s.vim.last = Some((c.clone(), None));
            let p = open_line(s, l, d == 'o', now);
            s.doc.caret_after(p.id, p.at);
            begin(s, p, group, n);
            done(s, true, View::Near, tx);
        }
        'J' => {
            let Some(to) = join(s, i, n.max(2) - 1, now) else { return false };
            s.vim.last = Some((c.clone(), None));
            landed(s, to, group);
            done(s, true, View::Near, tx);
        }
        '~' => {
            if l.is_empty() {
                return false;
            }
            let t = motion::text(&s.doc, b);
            let to = (0..n).fold(at, |x, _| if x < l.to { motion::after(t, x) } else { x });
            recase(s, h.head, (b, to), turned, now);
            s.vim.last = Some((c.clone(), None));
            landed(s, (b, to), group);
            done(s, true, View::Near, tx);
        }
        'p' | 'P' => return paste(s, c, d == 'p', tx),
        'u' | 'R' => {
            for i in 0..n {
                if !(if d == 'u' { s.doc.undo() } else { s.doc.redo() }) {
                    if i == 0 {
                        s.say(if d == 'u' { "Nothing to undo" } else { "Nothing to redo" }, None, tx);
                        return false;
                    }
                    break;
                }
            }
            let at = s.doc.selection().and_then(|x| s.doc.ordered(x)).map_or(h.head, |o| o.0);
            normal_at(s, at);
            done(s, true, View::Near, tx);
        }
        '.' => {
            let Some((mut cmd, words)) = s.vim.last.clone() else { return false };
            if c.count.is_some() {
                cmd.count = c.count;
            }
            if !run(s, &cmd, tx) {
                return false;
            }
            if s.vim.mode == Mode::Insert {
                // A recording has this key, and doesn't need what it writes too.
                let playing = std::mem::replace(&mut s.vim.playing, true);
                put_words(s, &words.unwrap_or_default(), tx);
                stop(s, tx);
                s.vim.playing = playing;
            }
        }
        '\n' => {
            let block = &s.doc.blocks()[b];
            let id = block.id;
            match block.kind {
                Kind::Todo { .. } => {
                    s.doc.toggle_done(id, s.ticker(), now);
                    done(s, true, View::Near, tx);
                }
                k if k.held() => pictures::pick(s, id, tx),
                _ if s.doc.link_at(id, at).is_some() => return open_link(s, h.head, tx),
                _ => return run(s, &Cmd { what: What::Go(Move { key: "+".into(), ..Move::default() }), ..c.clone() }, tx),
            }
        }
        'l' => return open_link(s, h.head, tx),
        ':' => {
            s.vim.mode = was;
            find::open(s, tx);
        }
        'q' => {
            let Some((name, mut toks)) = s.vim.recording.take() else { return false };
            // Without the `q` that ended it.
            toks.pop();
            s.vim.macros.insert(name, toks);
        }
        _ => return false,
    }
    true
}

/// Commands of a key and a letter.
fn with(s: &mut App, c: &Cmd, d: char, x: char, h: Here, group: u64, tx: &mut Tx) -> bool {
    let n = c.count.unwrap_or(1);
    let now = tx.clock();
    let (b, at) = h.head;
    match d {
        'r' => {
            let t = motion::text(&s.doc, b);
            let end = motion::around(t, at).end;
            let mut to = at;
            for _ in 0..n {
                if to >= end {
                    return false;
                }
                to = motion::after(t, to);
            }
            if x == '\n' {
                cut(s, h.head, (b, to), now);
                s.doc.enter(now);
                let to = s.doc.selection().and_then(|x| spot(s, x.head)).unwrap_or(h.head);
                landed(s, to, group);
            } else {
                recase(s, h.head, (b, to), |_| x.into(), now);
                landed(s, (b, at + (n - 1) * x.len_utf8()), group);
            }
            s.vim.last = Some((c.clone(), None));
            done(s, true, View::Near, tx);
        }
        'm' if x.is_ascii_alphabetic() => {
            let p = pos(s, h.head);
            s.vim.marks.insert(x, p);
        }
        'z' => done(s, false, match x { 't' => View::Top, 'b' => View::Bottom, _ => View::Middle }, tx),
        'q' if x.is_ascii_alphanumeric() => s.vim.recording = Some((x, Vec::new())),
        '@' => {
            let Some(name) = (if x == '@' { s.vim.last_macro } else { Some(x) }) else { return false };
            let Some(m) = s.vim.macros.get(&name).cloned() else { return false };
            s.vim.last_macro = Some(name);
            s.vim.playing = true;
            for t in (0..n.min(1000)).flat_map(|_| m.iter().rev()) {
                s.vim.queue.push_front(t.clone());
                if s.vim.queue.len() > MOST_STEPS {
                    break;
                }
            }
        }
        _ => return false,
    }
    true
}

fn open_link(s: &mut App, at: Spot, tx: &mut Tx) -> bool {
    let id = s.doc.blocks()[at.0].id;
    let Some(url) = s.doc.link_at(id, at.1) else { return false };
    if let Some(note) = links::note(&url) {
        links::follow(s, note, tx);
    } else if crate::mention::follow(s, &url, tx) {
    } else if let Err(e) = tx.open_url(&url) {
        s.say(format!("That link could not be opened: {e:?}"), None, tx);
    }
    true
}

/// Up and down as it looks, inside of a long line too.
fn on_screen(s: &mut App, down: bool, n: usize, tx: &mut Tx) -> bool {
    s.vim.busy = true;
    if let Some(x) = s.goal {
        return on_screen_from(s, down, n, x, tx);
    }
    tx.read_highlights_after_layout("page", [AT], move |s: &mut App, batch, tx| {
        s.vim.busy = false;
        if let Some(at) = batch.highlights.first().and_then(|h| h.as_ref()) {
            on_screen_from(s, down, n, at.window_rect[0], tx);
        }
        pump(s, tx);
    });
    true
}

fn on_screen_from(s: &mut App, down: bool, n: usize, x: f32, tx: &mut Tx) -> bool {
    let Some(h) = here(s) else { return false };
    let p = pos(s, h.head);
    s.vim.busy = true;
    tx.text_line(editor::field_key(p.id), p.at, move |s: &mut App, line, tx| {
        let field = editor::field_key(p.id);
        let more = line.is_some_and(|l| if down { l.next.is_some() } else { l.prev.is_some() });
        let Some(l) = line else {
            s.vim.busy = false;
            return;
        };
        let land = move |s: &mut App, to: Option<Pos>, tx: &mut Tx| {
            s.vim.busy = false;
            if let (Some(h), Some(to)) = (here(s), to.and_then(|to| spot(s, to))) {
                put(s, h.mode, h.from, to);
                s.vim.col = None;
                done(s, false, View::Near, tx);
                s.goal = Some(x);
                if n > 1 {
                    on_screen(s, down, n - 1, tx);
                }
            }
            pump(s, tx);
        };
        if more {
            let y = l.rect[1] + l.rect[3] * if down { 1.5 } else { -0.5 };
            tx.text_offset_at(field, x + 1.0, y, move |s: &mut App, at, tx| land(s, at.map(|at| Pos { id: p.id, at }), tx));
            return;
        }
        // Into the next one, under the same place.
        let all = motion::lines(&s.doc);
        let m = Move { key: if down { "j" } else { "k" }.into(), ..Move::default() };
        let to = here(s).and_then(|h| motion::go(&s.doc, &all, h.head, &Asked { m: &m, n: 1, counted: false, op: false, col: 0 })).map(|t| pos(s, t.at));
        let Some(to) = to else { return land(s, None, tx) };
        tx.text_offset_on_edge_line(editor::field_key(to.id), down, x, move |s: &mut App, at, tx| {
            land(s, Some(Pos { id: to.id, at: at.unwrap_or(to.at) }), tx);
        });
    });
    true
}

// Changes to lines.

/// The blocks from `a` to `b`, all rows of a table that are touched included, and whether each end is cut.
fn reach(s: &App, all: &[Line], a: Spot, b: Spot) -> (usize, usize) {
    let (x, y) = (all[motion::line_of(all, a)].block, all[motion::line_of(all, b)].block);
    let from = s.doc.table(x).map_or(x, |t| x - t.place(x).1);
    let to = s.doc.table(y).map_or(y, |t| y - t.place(y).1 + t.cols - 1);
    (from, to)
}

/// The bytes of block `i` that lines from `a` to `b` cover.
fn part_of(s: &App, all: &[Line], a: Spot, b: Spot, i: usize) -> (usize, usize) {
    let (x, y) = (all[motion::line_of(all, a)], all[motion::line_of(all, b)]);
    let cell = matches!(s.doc.blocks()[i].kind, Kind::Cell(_));
    let from = if i == x.block && !cell { x.from } else { 0 };
    let to = if i == y.block && !cell { y.to } else { motion::text(&s.doc, i).len() };
    (from, to)
}

fn lines_of(s: &App, all: &[Line], a: Spot, b: Spot) -> Vec<Data> {
    let (from, to) = reach(s, all, a, b);
    crate::tables::whole((from..=to).map(|i| {
        let d = s.doc.blocks()[i].data();
        let (x, y) = part_of(s, all, a, b, i);
        d.slice(x..y)
    }).collect())
}

/// Takes the lines from `a` to `b` out. Gives where the cursor goes: the line that comes up.
fn cut_lines(s: &mut App, all: &[Line], a: Spot, b: Spot, now: f64) -> Spot {
    let (from, to) = reach(s, all, a, b);
    let line = motion::line_of(all, a);
    let col = s.doc.table(a.0).map(|t| t.place(a.0).1);
    // A table changes as a whole, because its first row is special.
    let start = s.doc.table(from).map_or(from, |t| t.at);
    let end = s.doc.table(to).map_or(to + 1, |t| t.end());
    let mut left = Vec::new();
    let mut i = start;
    while i < end {
        if let Some(t) = s.doc.table(i) {
            let first = t.place(from.max(t.at)).0;
            let last = t.place(to.min(t.end() - 1)).0;
            left.extend(s.doc.without_rows(t, first..=last));
            i = t.end();
            continue;
        }
        let d = s.doc.blocks()[i].data();
        let (x, y) = part_of(s, all, a, b, i);
        if i == 0 || x > 0 || y < d.text.len() {
            // With the Return before them, or after if they come first.
            let mut new = d.slice(0..if y < d.text.len() || x == 0 { x } else { x - 1 });
            new.id = d.id;
            if y < d.text.len() {
                new.push(&d.slice(y + 1..d.text.len()));
            }
            left.push(new);
        }
        i += 1;
    }
    let rest = s.doc.len() - (end - start) + left.len();
    if rest < 2 {
        left.push(Data::new(Kind::Text, ""));
    }
    let id = left.first().map_or_else(|| s.doc.blocks()[if start > 0 { start - 1 } else { end }].id, |d| d.id);
    s.doc.seal();
    s.doc.step(start, end - start, left, Sel::caret(id, 0), now);
    let now = motion::lines(&s.doc);
    // The title is only emptied, and the cursor stays on it.
    let l = now[line.min(now.len() - 1)];
    let l = match (col, s.doc.table(l.block)) {
        (Some(c), Some(t)) => {
            let r = t.place(l.block).0;
            now.iter().find(|x| x.block == t.at + r * t.cols + c.min(t.cols - 1)).copied().unwrap_or(l)
        }
        _ => l,
    };
    (l.block, motion::first_word(motion::text(&s.doc, l.block), l.from..l.to))
}

/// Empties the first line and takes the others out. In a table only the cell.
fn clear_lines(s: &mut App, all: &[Line], a: Spot, b: Spot, now: f64) -> Spot {
    let (i, j) = (motion::line_of(all, a), motion::line_of(all, b));
    let l = all[i];
    if j > i && s.doc.table(l.block).is_none() {
        let next = all[i + 1];
        cut_lines(s, all, (next.block, next.from), b, now);
    }
    if !l.is_empty() {
        cut(s, (l.block, l.from), (l.block, l.to), now);
    }
    (l.block, l.from)
}

/// `>` makes a line an item and an item a deeper one. `<` goes back.
fn shift(s: &mut App, all: &[Line], a: Spot, b: Spot, deeper: bool, now: f64) {
    let (x, y) = (all[motion::line_of(all, a)], all[motion::line_of(all, b)]);
    let blocks = s.doc.blocks();
    let mut above = x.block.checked_sub(1).and_then(|i| blocks[i].kind.level());
    let mut new = Vec::new();
    for i in x.block..=y.block {
        let mut d = blocks[i].data();
        d.kind = match d.kind {
            Kind::Text if deeper => Kind::Bullet(0),
            // One step deeper than the item above at most.
            k if deeper => k.level().map_or(k, |l| k.with_level((l + 1).min(above.map_or(0, |a| a + 1)).min(crate::doc::MAX_LEVEL))),
            k => match k.level() {
                Some(0) => Kind::Text,
                Some(l) => k.with_level(l - 1),
                None => k,
            },
        };
        above = d.kind.level();
        if d.kind == Kind::Code {
            let mut lines: Vec<String> = Vec::new();
            let mut at = 0;
            for l in d.text.split('\n') {
                let inside = (i > x.block || at >= x.from) && (i < y.block || at <= y.from);
                at += l.len() + 1;
                lines.push(match (inside, deeper) {
                    (true, true) if !l.is_empty() => format!("    {l}"),
                    (true, false) => l[l.bytes().take(4).take_while(|c| *c == b' ').count()..].to_owned(),
                    _ => l.to_owned(),
                });
            }
            d.text = lines.join("\n");
        }
        new.push(d);
    }
    if new.iter().zip(&blocks[x.block..]).all(|(d, b)| d.kind == b.kind && d.text == b.edit.text) {
        return;
    }
    let sel = Sel::caret(new[0].id, 0);
    s.doc.seal();
    s.doc.step(x.block, y.block - x.block + 1, new, sel, now);
}

/// Puts `f` of every letter from `a` to `b` in its place, as bold as it was.
fn recase(s: &mut App, a: Spot, b: Spot, f: impl Fn(char) -> String, now: f64) {
    let mut new = Vec::new();
    for i in a.0..=b.0 {
        let d = s.doc.blocks()[i].data();
        let from = if i == a.0 { a.1 } else { 0 };
        let to = if i == b.0 { b.1 } else { d.text.len() };
        let mut out = d.slice(0..from);
        out.id = d.id;
        for (at, c) in d.text[from..to].char_indices() {
            let r = from + at..from + at + c.len_utf8();
            let mut one = d.slice(r);
            if c != '\n' {
                one.text = f(c);
                let len = one.text.len();
                one.marks.iter_mut().for_each(|m| m.end = len);
            }
            out.push(&one);
        }
        out.push(&d.slice(to..d.text.len()));
        new.push(out);
    }
    if new.iter().zip(&s.doc.blocks()[a.0..]).all(|(d, b)| d.text == b.edit.text) {
        return;
    }
    let sel = Sel::caret(new[0].id, a.1);
    s.doc.seal();
    s.doc.step(a.0, b.0 - a.0 + 1, new, sel, now);
}

/// Joins `n` lines to line `i`, with a space between. Gives the place of the last space.
fn join(s: &mut App, i: usize, n: usize, now: f64) -> Option<Spot> {
    let mut to = None;
    for _ in 0..n {
        let all = motion::lines(&s.doc);
        let (l, m) = (all[i], *all.get(i + 1)?);
        let (d, e) = (s.doc.blocks()[l.block].data(), s.doc.blocks()[m.block].data());
        let inside = l.block == m.block;
        if !inside && (m.block != l.block + 1 || d.kind.fixed() || e.kind.fixed()) {
            break;
        }
        let from = motion::first_word(&e.text, m.from..m.to);
        let from = if e.text[m.from..m.to].trim().is_empty() { m.to } else { from };
        let mut new = d.slice(0..l.to);
        new.id = d.id;
        let gap = !l.is_empty() && from < m.to && !new.text.ends_with(char::is_whitespace) && !e.text[from..].starts_with(')');
        if gap {
            new.push(&Data::new(d.kind, " "));
        }
        let at = if gap { l.to } else { l.to.min(new.text.len()) };
        new.push(&e.slice(from..e.text.len()));
        let sel = Sel::caret(d.id, at);
        s.doc.seal();
        s.doc.step(l.block, if inside { 1 } else { 2 }, vec![new], sel, now);
        to = Some((l.block, at));
    }
    to
}

/// A new line under or over line `l`, and where to write in it.
fn open_line(s: &mut App, l: Line, below: bool, now: f64) -> Pos {
    let d = s.doc.blocks()[l.block].data();
    s.doc.seal();
    if matches!(d.kind, Kind::Cell(_)) {
        s.doc.add_row(below, now);
        return s.doc.selection().map_or(Pos { id: d.id, at: 0 }, |x| x.head);
    }
    // Inside of a block with several lines it is one more of them.
    let inside = if below { l.to < d.text.len() } else { l.from > 0 };
    if inside || d.kind == Kind::Code {
        let indent: String = d.text[l.from..l.to].chars().take_while(|c| matches!(c, ' ' | '\t')).collect();
        let at = if below { l.to } else { l.from };
        s.doc.caret(d.id, at);
        s.doc.type_text(&if below { format!("\n{indent}") } else { format!("{indent}\n") }, now);
        return Pos { id: d.id, at: at + indent.len() + usize::from(below) };
    }
    let new = Data::new(if d.kind == Kind::Title { Kind::Text } else { d.kind.next() }, "");
    let p = Pos { id: new.id, at: 0 };
    // Nothing goes over the title.
    let at = l.block + usize::from(below || l.block == 0);
    s.doc.step(at, 0, vec![new], Sel::caret(p.id, 0), now);
    p
}

// Putting things back.

/// `p`: what was taken last, here or in another app.
fn paste(s: &mut App, c: &Cmd, after: bool, tx: &mut Tx) -> bool {
    if let Some(name) = c.reg.filter(char::is_ascii_alphanumeric) {
        let Some(r) = s.vim.regs.get(&name.to_ascii_lowercase()).cloned() else { return false };
        return put_reg(s, c, r, after, tx);
    }
    if s.vim.clip == Clip::Ours {
        let Some(r) = s.vim.regs.get(&'"').cloned() else { return false };
        return put_reg(s, c, r, after, tx);
    }
    s.vim.busy = true;
    let (note, c) = (s.open.as_ref().map(|h| h.id), c.clone());
    tx.read_clipboard(move |s: &mut App, have, tx| {
        s.vim.busy = false;
        if s.open.as_ref().map(|h| h.id) != note || !on(s) || s.vim.mode == Mode::Insert {
            return;
        }
        let none = have.text().is_empty() && have.files().is_empty() && have.image().is_none();
        let ours = none || matches!(&s.vim.clip, Clip::Given(w) if same_words(w, have.text()));
        if ours {
            if let Some(r) = s.vim.regs.get(&'"').cloned() {
                put_reg(s, &c, r, after, tx);
            }
        } else if have.text().trim().is_empty() {
            // Files and pictures.
            if let Some(h) = here(s) {
                let at = pos(s, h.head);
                s.doc.caret(at.id, at.at);
                editor::paste(s, have, false, tx);
            }
        } else {
            put_reg(s, &c, foreign(s, have), after, tx);
        }
        pump(s, tx);
    });
    true
}

fn same_words(a: &str, b: &str) -> bool {
    a.lines().eq(b.lines())
}

/// Something another app copied. Whole lines end with a Return.
fn foreign(s: &App, c: &ClipboardContent) -> Reg {
    let words = c.text().replace("\r\n", "\n");
    let lines = words.ends_with('\n');
    let in_code = s.doc.focus().and_then(|id| s.doc.get(id)).is_some_and(|b| b.kind == Kind::Code);
    if in_code {
        return Reg { blocks: vec![Data::new(Kind::Code, words.trim_end_matches('\n'))], lines };
    }
    let mut blocks = clip::ours(c);
    if blocks.is_empty() && let Some(h) = c.html() {
        blocks = clip::from_html(h);
    }
    if blocks.is_empty() {
        blocks = clip::from_text(&words);
    }
    Reg { blocks, lines }
}

fn put_reg(s: &mut App, c: &Cmd, r: Reg, after: bool, tx: &mut Tx) -> bool {
    let Some(h) = here(s) else { return false };
    if r.blocks.is_empty() {
        return false;
    }
    let group = s.doc.group();
    let now = tx.clock();
    let n = c.count.unwrap_or(1).min(1000);
    let all = motion::lines(&s.doc);
    let mut after = after;
    let mut head = h.head;
    if h.mode.selects() {
        // In place of what is selected, which can be put somewhere else then.
        let (a, last) = if h.from <= h.head { (h.from, h.head) } else { (h.head, h.from) };
        let t = motion::text(&s.doc, last.0);
        let b = (last.0, motion::after(t, last.1).min(motion::around(t, last.1).end));
        if h.mode == Mode::Lines {
            let gone = lines_of(s, &all, a, b);
            let at_end = motion::line_of(&all, b) + 1 == all.len();
            head = if r.lines { cut_lines(s, &all, a, b, now) } else { clear_lines(s, &all, a, b, now) };
            after = r.lines && at_end && head.0 > 0;
            keep(s, None, gone, true, tx);
        } else {
            let gone = s.doc.between(a, b);
            cut(s, a, b, now);
            head = s.doc.selection().and_then(|x| spot(s, x.head)).unwrap_or(a);
            after = false;
            if r.lines {
                // Lines between two halves of one.
                s.doc.enter(now);
                head = s.doc.selection().and_then(|x| spot(s, x.head)).unwrap_or(head);
            }
            keep(s, None, gone, false, tx);
        }
    }
    let to = if r.lines { put_lines(s, head, &r.blocks, after, n, now) } else { put_letters(s, head, r.blocks, after, n, now) };
    s.vim.last = Some((Cmd { op: None, what: What::Do(if after { 'p' } else { 'P' }), ..c.clone() }, None));
    landed(s, to, group);
    done(s, true, View::Near, tx);
    true
}

fn put_letters(s: &mut App, head: Spot, mut blocks: Vec<Data>, after: bool, n: usize, now: f64) -> Spot {
    let t = motion::text(&s.doc, head.0);
    let l = motion::around(t, head.1);
    let at = (head.0, if after && head.1 < l.end { motion::after(t, head.1) } else { head.1 });
    let p = pos(s, at);
    s.doc.seal();
    s.doc.caret(p.id, p.at);
    let one = blocks.len() == 1;
    if one && !blocks[0].kind.fixed() {
        blocks[0].kind = Kind::Text;
    }
    let plain = !s.doc.blocks()[at.0].kind.takes_marks();
    for _ in 0..n {
        if one && plain {
            s.doc.type_text(&blocks[0].text, now);
        } else {
            s.doc.paste(blocks.clone(), now);
        }
    }
    if !one {
        return at;
    }
    let to = s.doc.selection().and_then(|x| spot(s, x.head)).unwrap_or(at);
    (to.0, motion::before(motion::text(&s.doc, to.0), to.1))
}

fn put_lines(s: &mut App, head: Spot, blocks: &[Data], after: bool, n: usize, now: f64) -> Spot {
    let here = &s.doc.blocks()[head.0];
    let (id, kind) = (here.id, here.kind);
    let l = motion::around(&here.edit.text, head.1);
    if kind == Kind::Code {
        let one = blocks.iter().map(|d| d.text.as_str()).collect::<Vec<_>>().join("\n");
        let words = vec![one; n].join("\n");
        let at = if after { l.end } else { l.start };
        s.doc.seal();
        s.doc.caret(id, at);
        s.doc.type_text(&if after { format!("\n{words}") } else { format!("{words}\n") }, now);
        let first = at + usize::from(after);
        let t = motion::text(&s.doc, head.0);
        return (head.0, motion::first_word(t, motion::around(t, first)));
    }
    let cells = blocks.iter().all(|d| matches!(d.kind, Kind::Cell(_)));
    if let Some(t) = s.doc.table(head.0).filter(|_| cells) {
        let r = t.place(head.0).0 + usize::from(after);
        for _ in 0..n {
            s.doc.insert_rows(t, r, blocks.to_vec(), now);
        }
        return s.doc.find(id).and_then(|i| s.doc.table(i)).map_or(head, |t| (t.at + r * t.cols, 0));
    }
    let at = match s.doc.table(head.0) {
        Some(t) => if after { t.end() } else { t.at },
        None => head.0 + usize::from(after),
    }.max(1);
    let new: Vec<Data> = (0..n).flat_map(|_| blocks).map(|d| {
        let kind = if d.kind == Kind::Title { Kind::Heading } else { d.kind };
        Data { id: crate::doc::new_id(), ..d.clone().with_kind(kind) }
    }).collect();
    let sel = Sel::caret(new[0].id, 0);
    s.doc.seal();
    s.doc.step(at, 0, new, sel, now);
    let at = (at..s.doc.len()).find(|i| s.doc.blocks()[*i].kind != Kind::Rule).unwrap_or(0);
    (at, motion::first_word(motion::text(&s.doc, at), motion::around(motion::text(&s.doc, at), 0)))
}
