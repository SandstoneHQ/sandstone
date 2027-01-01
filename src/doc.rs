//! The note as a list of blocks, and every edit that can be made to it.
//!
//! A block is a paragraph, a heading, one list item, a quote, a stretch of code or a rule. The
//! words inside a block live in a Rune [`TextEdit`], which owns the caret, the marks and the input
//! method. Everything that involves more than one block is here: splitting, joining, selecting
//! across blocks, undo, and telling the store what changed. Nothing here draws or touches a file,
//! so all of it can be tested without a window. See docs/editor.md for why it is split this way.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::ops::Range;

use crate::apps::inset::Inset;
use crate::files::Att;
use crate::pictures::Pic;
use crate::plan::{self, Plan};
use crate::tables::{self, Cell};
use rune::{Block as Line, Mark, MarkRange, TextEdit};

pub const MAX_LEVEL: u8 = 5;
/// Undo steps kept for one note.
const UNDO_STEPS: usize = 1000;
/// Typing with a pause longer than this starts a new undo step.
const TYPING_PAUSE: f64 = 1.0;
/// A run of typing is cut into undo steps at a word once it has lasted this long.
const TYPING_RUN: f64 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Always the first block, and only the first block.
    Title,
    Text,
    Heading,
    Subheading,
    Bullet(u8),
    Number(u8),
    /// A checkbox. `plan` is who it is for, when, and how it comes back.
    Todo { level: u8, done: bool, plan: Plan },
    Quote,
    Code,
    Rule,
    /// Its words are the caption.
    Picture(Pic),
    /// A file. The words are its name.
    File(Att),
    /// A board, a month or a drawing. See `apps/inset.rs`.
    Inset(Inset),
    /// A dashboard. Its words are the lines it is made of. See `dash/`.
    Dash,
    /// A block of a plugin. The first line is the id of that, and the rest is what it wrote. See `plug/`.
    Plug,
    /// One cell of a table. See `tables.rs`.
    Cell(Cell),
}

/// The first words under the title of a note, of all its lines. A list of facts says little in a line, so what is written under it comes
/// first, and without any the facts themselves, not what they are called.
pub fn preview<'a>(all: impl Iterator<Item = (Kind, &'a str)>) -> String {
    let all: Vec<_> = all.skip(1).collect();
    let fact = |k: Kind| matches!(k, Kind::Cell(c) if c.side);
    if !all.iter().any(|x| fact(x.0)) { return first_words(all.iter()) }
    let out = first_words(all.iter().filter(|x| !fact(x.0) && !matches!(x.0, Kind::Heading | Kind::Subheading | Kind::File(_))));
    if !out.is_empty() { return out }
    first_words(all.iter().filter(|x| !matches!(x.0, Kind::Cell(c) if c.names())))
}

fn first_words<'a>(all: impl Iterator<Item = &'a (Kind, &'a str)>) -> String {
    let (mut out, mut last) = (String::new(), None);
    for &(kind, text) in all.filter(|x| !matches!(x.0, Kind::Dash | Kind::Plug) && !x.1.trim().is_empty()) {
        // Lines under each other are one line here. Whatever ended with the line gets a comma in a list and else a full stop.
        if let Some(before) = last.replace(kind) && before != Kind::Code && !out.ends_with(['.', ',', ':', ';', '!', '?', '\u{2026}']) {
            out.push(if before.is_item() && kind.is_item() { ',' } else { '.' });
        }
        for w in text.split_whitespace() {
            if out.len() + w.len() > 160 { return out }
            if !out.is_empty() { out.push(' ') }
            out.push_str(w);
        }
    }
    out
}

impl Kind {
    /// One of several short things under each other.
    fn is_item(self) -> bool { matches!(self, Kind::Bullet(_) | Kind::Number(_) | Kind::Todo { .. } | Kind::Cell(_) | Kind::File(_)) }

    pub fn level(self) -> Option<u8> {
        match self {
            Kind::Bullet(l) | Kind::Number(l) | Kind::Todo { level: l, .. } => Some(l),
            _ => None,
        }
    }

    pub fn with_level(self, l: u8) -> Kind {
        match self {
            Kind::Bullet(_) => Kind::Bullet(l),
            Kind::Number(_) => Kind::Number(l),
            Kind::Todo { done, plan, .. } => Kind::Todo { level: l, done, plan },
            other => other,
        }
    }

    /// What Return makes after a block of this kind.
    pub(crate) fn next(self) -> Kind {
        match self {
            Kind::Bullet(_) | Kind::Number(_) | Kind::Quote | Kind::Code => self,
            Kind::Todo { level, .. } => Kind::Todo { level, done: false, plan: Plan::NONE },
            _ => Kind::Text,
        }
    }

    /// Titles and code are plain; everything else takes bold, links and so on.
    pub fn takes_marks(self) -> bool {
        !matches!(self, Kind::Title | Kind::Code | Kind::Rule | Kind::Picture(_) | Kind::File(_) | Kind::Inset(_) | Kind::Dash | Kind::Plug)
    }

    /// Not a line of words: nothing joins it, and it doesn't become another kind.
    pub fn solid(self) -> bool {
        matches!(self, Kind::Rule | Kind::Picture(_) | Kind::File(_) | Kind::Inset(_) | Kind::Dash | Kind::Plug)
    }

    /// Something kept with the note, whose words are only its caption or name.
    pub fn held(self) -> bool {
        matches!(self, Kind::Picture(_) | Kind::File(_) | Kind::Inset(_) | Kind::Dash | Kind::Plug)
    }

    /// Stays what it is, whatever is done to the lines around it.
    pub fn fixed(self) -> bool {
        self.solid() || matches!(self, Kind::Cell(_))
    }
}

/// Who ticks something, and the time on the wall.
#[derive(Clone, Copy, Debug)]
pub struct Ticker {
    pub me: i64,
    pub now: plan::Now,
}

/// How highlighted words are kept: as a colour, the one inline mark Rune has to spare.
pub const HIGHLIGHT: &str = "#ffe99a";

/// Words between two signs, as Markdown has them.
pub struct Signed {
    from: usize,
    /// How long the sign before them is.
    open: usize,
    end: usize,
    /// Where the sign after them ends.
    at: usize,
    mark: Mark,
}

/// `**bold**`, `*italic*`, `_italic_`, `~~crossed out~~`, `==marked==`, code between two backticks and `[words](address)`, when they
/// end at `at`. What is only a star or a line between words, a name like `one_two_` or a part of a web address stays as it is.
pub fn signed(words: &str, marks: &[MarkRange], at: usize) -> Option<Signed> {
    let own = |s: &Signed| {
        let sign = |r: &Range<usize>| r.start < s.from + s.open && r.end > s.from || r.start < s.at && r.end > s.end;
        let web = || if matches!(s.mark, Mark::Link(_)) { Vec::new() } else { crate::links::bare(words, marks) };
        !marks.iter().any(|m| matches!(m.mark, Mark::Link(_) | Mark::Code) && sign(&m.range())) && !web().iter().any(sign)
    };
    let inner_is = |s: &str| !s.is_empty() && !s.starts_with(char::is_whitespace) && !s.ends_with(char::is_whitespace) && !s.contains('\n');
    if words[..at].ends_with(')') {
        let end = words[..at].rfind("](")?;
        let from = words[..end].rfind('[')?;
        let (inner, to) = (&words[from + 1..end], &words[end + 2..at - 1]);
        let whole = ["https://", "http://", "mailto:"].iter().any(|p| to.starts_with(p));
        // An address can have brackets of its own, and then this one isn't the last.
        let open = to.matches('(').count() != to.matches(')').count();
        if !inner_is(inner) || inner.contains(']') || words[..from].ends_with(['!', '[']) || !whole || open { return None }
        return Some(Signed { from, open: 1, end, at, mark: Mark::Link(crate::editor::address(to)?) }).filter(own);
    }
    let (sign, mark) = [("**", Mark::Bold), ("~~", Mark::Strike), ("==", highlight()), ("`", Mark::Code), ("*", Mark::Italic), ("_", Mark::Italic)]
        .into_iter().find(|(s, _)| words[..at].ends_with(s))?;
    let (open, end) = (sign.len(), at - sign.len());
    let from = words[..end].rfind(sign)?;
    let inner = &words[from + open..end];
    let c = sign.chars().next()?;
    let beside = |x: Option<char>| x.is_some_and(|x| x.is_alphanumeric() || x == c);
    if !inner_is(inner) || inner.starts_with(c) || inner.ends_with(c) || beside(words[..from].chars().next_back()) || beside(words[at..].chars().next()) { return None }
    Some(Signed { from, open, end, at, mark }).filter(own)
}

pub fn highlight() -> Mark {
    Mark::Color(HIGHLIGHT.into())
}

/// A place in the note: a block, and a byte in its text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pos {
    pub id: u64,
    pub at: usize,
}

/// A selection from `anchor`, where it began, to `head`, where the caret is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sel {
    pub anchor: Pos,
    pub head: Pos,
}

impl Sel {
    pub fn caret(id: u64, at: usize) -> Sel {
        Sel { anchor: Pos { id, at }, head: Pos { id, at } }
    }
}

/// What a block holds, without the caret: what undo, copy and the store work with.
#[derive(Clone, Debug, PartialEq)]
pub struct Data {
    pub id: u64,
    pub kind: Kind,
    pub text: String,
    pub marks: Vec<MarkRange>,
}

impl Data {
    pub fn new(kind: Kind, text: impl Into<String>) -> Data {
        Data { id: new_id(), kind, text: text.into(), marks: Vec::new() }
    }

    pub fn marked(mut self, marks: Vec<MarkRange>) -> Data {
        self.marks = marks;
        self
    }

    /// Takes a part out of the words. What is marked stays marked.
    pub fn remove(&mut self, r: Range<usize>) {
        let to = |x: usize| if x <= r.start { x } else { x.max(r.end) - r.len() };
        self.marks.retain_mut(|m| {
            (m.start, m.end) = (to(m.start), to(m.end));
            m.start < m.end
        });
        self.text.replace_range(r.clone(), "");
    }

    /// The part of this block in `r`, as a new block of the same kind.
    pub(crate) fn slice(&self, r: Range<usize>) -> Data {
        let marks = self.marks.iter().filter_map(|m| {
            let (a, b) = (m.start.max(r.start), m.end.min(r.end));
            (a < b).then(|| MarkRange::new(a - r.start..b - r.start, m.mark.clone()))
        });
        Data { id: new_id(), kind: self.kind, marks: marks.collect(), text: self.text[r].to_owned() }
    }

    pub(crate) fn push(&mut self, other: &Data) {
        let by = self.text.len();
        self.text.push_str(&other.text);
        if self.kind.takes_marks() && other.kind.takes_marks() {
            self.marks.extend(other.marks.iter().map(|m| MarkRange::new(m.start + by..m.end + by, m.mark.clone())));
            self.join_marks();
        }
    }

    /// Two runs of the same mark that now touch are one run.
    fn join_marks(&mut self) {
        let mut out: Vec<MarkRange> = Vec::with_capacity(self.marks.len());
        self.marks.sort_by_key(|m| m.start);
        for m in self.marks.drain(..) {
            match out.iter_mut().rev().find(|o| o.mark == m.mark && o.end >= m.start) {
                Some(o) => o.end = o.end.max(m.end),
                None => out.push(m),
            }
        }
        self.marks = out;
    }

    pub(crate) fn with_kind(mut self, kind: Kind) -> Data {
        self.kind = kind;
        if !kind.takes_marks() {
            self.marks.clear();
        }
        self
    }

    fn with_kind_kept(self) -> Data {
        let kind = self.kind;
        self.with_kind(kind)
    }

    fn covered(&self, r: &Range<usize>, mark: &Mark) -> bool {
        let mut at = r.start;
        let mut runs: Vec<_> = self.marks.iter().filter(|m| m.mark == *mark).collect();
        runs.sort_by_key(|m| m.start);
        for m in runs {
            if m.start <= at && m.end > at {
                at = m.end;
            }
        }
        at >= r.end
    }

    fn without(&self, s: &Signed) -> Data {
        let mut new = Data { id: self.id, ..self.slice(0..s.from) };
        new.push(&self.slice(s.from + s.open..s.end));
        new.push(&self.slice(s.at..self.text.len()));
        new.set_mark(&(s.from..s.end - s.open), &s.mark, true);
        new
    }

    /// The same with every sign in it read, for words that come from elsewhere.
    pub fn read_signs(mut self) -> Data {
        // A line this long is data, and nobody put stars around its words.
        if !self.kind.takes_marks() || self.text.len() > 20_000 { return self }
        let mut at = 0;
        while let Some(i) = self.text[at..].find(['*', '_', '~', '=', '`', ')']) {
            at += i + 1;
            if let Some(s) = signed(&self.text, &self.marks, at) {
                self = self.without(&s);
                at = s.end - s.open;
            }
        }
        self
    }

    fn set_mark(&mut self, r: &Range<usize>, mark: &Mark, on: bool) {
        if r.is_empty() || !self.kind.takes_marks() {
            return;
        }
        let mut out = Vec::with_capacity(self.marks.len() + 2);
        for m in self.marks.drain(..) {
            if !m.mark.same_kind(mark) {
                out.push(m);
                continue;
            }
            if m.start < r.start {
                out.push(MarkRange::new(m.start..m.end.min(r.start), m.mark.clone()));
            }
            if m.end > r.end {
                out.push(MarkRange::new(m.start.max(r.end)..m.end, m.mark));
            }
        }
        if on {
            out.push(MarkRange::new(r.clone(), mark.clone()));
        }
        self.marks = out;
        self.join_marks();
    }
}

/// A block as the note holds it.
pub struct Block {
    pub id: u64,
    pub kind: Kind,
    pub edit: TextEdit,
    /// Its place among the others when saved: a number between its neighbours', so moving or
    /// adding a block writes one row and not the whole note.
    pub pos: f64,
}

impl Block {
    fn new(d: &Data, pos: f64) -> Block {
        let mut edit = TextEdit::new("").rich().allow_blocks([Line::Paragraph]).allow_color(true);
        fill(&mut edit, d);
        Block { id: d.id, kind: d.kind, edit, pos }
    }

    pub fn data(&self) -> Data {
        Data { id: self.id, kind: self.kind, text: self.edit.text.clone(), marks: self.edit.marks().to_vec() }
    }
}

fn fill(edit: &mut TextEdit, d: &Data) {
    edit.replace_text(d.text.clone());
    let marks = if d.kind.takes_marks() { d.marks.clone() } else { Vec::new() };
    edit.set_marks(marks);
    edit.clear_history();
}

/// Why a field's text changed, as far as undo cares.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    Typed,
    Deleted,
    Other,
}

/// One change: the blocks from `at` that were `before` became `after`.
struct Step {
    at: usize,
    before: Vec<Data>,
    after: Vec<Data>,
    sel_before: Sel,
    sel_after: Sel,
    cause: Cause,
    /// When this step's typing began, and when it last went on.
    began: f64,
    last: f64,
    /// Steps with the same number are undone together.
    group: u64,
    /// The note was changed by somebody else since, so it has to look where its blocks are now.
    loose: bool,
}

/// What the store has to write to catch up.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Changes {
    pub written: Vec<(Data, f64)>,
    pub removed: Vec<u64>,
}

impl Changes {
    pub fn is_empty(&self) -> bool {
        self.written.is_empty() && self.removed.is_empty()
    }
}

pub struct Doc {
    /// Only to look at: an older version.
    frozen: bool,
    blocks: Vec<Block>,
    index: HashMap<u64, usize>,
    /// The block whose field has the keyboard.
    focus: Option<u64>,
    /// A selection over more than one block. Inside one block the field keeps it.
    range: Option<Sel>,
    /// The focused block and its selection as of the last change we know about, to work out what
    /// a field did when it changes its own text.
    shadow: Option<(Data, Sel)>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    group: u64,
    grouping: bool,
    sealed: bool,
    /// Blocks made since the note was opened.
    mine: HashSet<u64>,
    dirty: HashSet<u64>,
    /// The line to click on under a title that has nothing else. It is saved with the first real change.
    extra: Option<u64>,
    removed: HashSet<u64>,
    /// Goes up when blocks are added, removed, or change kind.
    shape: u64,
}

pub fn new_id() -> u64 {
    // Each `RandomState` is keyed afresh, and the counter in it never repeats within a run. The
    // top bit is dropped so the number fits SQLite's signed integers.
    let mut h = RandomState::new().build_hasher();
    h.write_u128(std::time::UNIX_EPOCH.elapsed().map_or(0, |d| d.as_nanos()));
    (h.finish() >> 1).max(1)
}

impl Doc {
    pub fn empty() -> Doc {
        Doc::new(vec![Data::new(Kind::Title, "")])
    }

    /// A copy to look at. Nothing changes it, and nothing of it is saved.
    pub fn frozen(blocks: Vec<Data>) -> Doc {
        let mut doc = Doc::new(blocks);
        doc.frozen = true;
        doc
    }

    pub fn is_frozen(&self) -> bool {
        self.frozen
    }

    /// Puts other blocks in the place of all of these, as one step of undo.
    pub fn become_like(&mut self, blocks: Vec<Data>, now: f64) {
        let Some(first) = blocks.first().map(|d| (d.id, d.text.len())) else { return };
        self.seal();
        self.step(0, self.blocks.len(), blocks, Sel::caret(first.0, first.1), now);
        self.seal();
    }

    pub fn new(blocks: Vec<Data>) -> Doc {
        let mut doc = Doc::load(blocks.into_iter().enumerate().map(|(i, d)| (d, i as f64 + 1.0)).collect());
        doc.dirty = doc.blocks.iter().map(|b| b.id).collect();
        doc
    }

    /// The note as it was saved, with nothing left to write.
    pub fn load(mut rows: Vec<(Data, f64)>) -> Doc {
        rows.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut fixed = Vec::new();
        if rows.first().is_none_or(|r| r.0.kind != Kind::Title) {
            let d = Data::new(Kind::Title, "");
            fixed.push(d.id);
            let pos = rows.first().map_or(1.0, |r| r.1 - 1.0);
            rows.insert(0, (d, pos));
        }
        for r in rows.iter_mut().skip(1).filter(|r| r.0.kind == Kind::Title) {
            r.0.kind = Kind::Heading;
            fixed.push(r.0.id);
        }
        // Something to click on under the title.
        let mut extra = None;
        if rows.len() == 1 {
            let d = Data::new(Kind::Text, "");
            extra = Some(d.id);
            let pos = rows[0].1 + 1.0;
            rows.push((d, pos));
        }
        let blocks: Vec<Block> = rows.iter().map(|(d, pos)| Block::new(d, *pos)).collect();
        let mut doc = Doc {
            frozen: false,
            index: HashMap::with_capacity(blocks.len()),
            blocks,
            focus: None,
            range: None,
            shadow: None,
            undo: Vec::new(),
            redo: Vec::new(),
            group: 0,
            grouping: false,
            sealed: true,
            mine: HashSet::new(),
            dirty: fixed.into_iter().collect(),
            extra,
            removed: HashSet::new(),
            shape: new_id(),
        };
        doc.reindex(0);
        doc
    }

    // Reading.

    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }

    pub fn len(&self) -> usize {
        self.blocks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.blocks.iter().all(|b| b.edit.text.is_empty() && !b.kind.solid())
    }

    pub fn shape(&self) -> u64 {
        self.shape
    }

    pub fn find(&self, id: u64) -> Option<usize> {
        self.index.get(&id).copied()
    }

    pub fn get(&self, id: u64) -> Option<&Block> {
        self.find(id).map(|i| &self.blocks[i])
    }

    pub fn edit_mut(&mut self, id: u64) -> Option<&mut TextEdit> {
        self.find(id).map(|i| &mut self.blocks[i].edit)
    }

    pub fn focus(&self) -> Option<u64> {
        self.focus
    }

    pub fn range(&self) -> Option<Sel> {
        self.range
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn title(&self) -> &str {
        &self.blocks[0].edit.text
    }

    /// The first words under the title, for the list and for cards.
    pub fn preview(&self) -> String { preview(self.blocks.iter().map(|b| (b.kind, b.edit.text.as_str()))) }

    pub fn words(&self) -> usize {
        self.blocks.iter().filter(|b| !matches!(b.kind, Kind::Dash | Kind::Plug)).map(|b| b.edit.text.split_whitespace().count()).sum()
    }

    pub fn data(&self) -> Vec<Data> {
        self.blocks.iter().map(Block::data).collect()
    }

    /// Which number item `i` of a numbered list shows.
    pub fn number(&self, i: usize) -> usize {
        let Kind::Number(level) = self.blocks[i].kind else { return 0 };
        let mut n = 1;
        for b in self.blocks[..i].iter().rev() {
            match b.kind {
                Kind::Number(l) if l == level => n += 1,
                k if k.level().is_some_and(|l| l > level) => {}
                _ => break,
            }
        }
        n
    }

    pub fn selection(&self) -> Option<Sel> {
        if self.range.is_some() {
            return self.range;
        }
        let b = self.get(self.focus?)?;
        let (id, e) = (b.id, &b.edit);
        Some(Sel { anchor: Pos { id, at: e.anchor.min(e.text.len()) }, head: Pos { id, at: e.focus.min(e.text.len()) } })
    }

    /// The selection as block index and byte, first to last.
    pub fn ordered(&self, sel: Sel) -> Option<((usize, usize), (usize, usize))> {
        let place = |p: Pos| Some((self.find(p.id)?, p.at));
        let (a, b) = (place(sel.anchor)?, place(sel.head)?);
        Some(if a <= b { (a, b) } else { (b, a) })
    }

    /// The bytes of block `i` that a selection over several blocks covers.
    pub fn covered(&self, i: usize) -> Option<Range<usize>> {
        let (a, b) = self.ordered(self.range?)?;
        if i < a.0 || i > b.0 {
            return None;
        }
        let from = if i == a.0 { a.1 } else { 0 };
        let to = if i == b.0 { b.1 } else { self.blocks[i].edit.text.len() };
        Some(from..to.max(from))
    }

    // The caret.

    /// Gives the keyboard to the block at `sel`'s head, or, for a selection over several blocks,
    /// leaves it where it is when `keep_focus`.
    pub fn select(&mut self, mut sel: Sel, keep_focus: bool) {
        for p in [&mut sel.anchor, &mut sel.head] {
            if let Some(b) = self.get(p.id) { p.at = floor(&b.edit.text, p.at) }
        }
        let across = sel.anchor.id != sel.head.id;
        if across {
            self.range = Some(sel);
        } else {
            self.range = None;
        }
        if !(across && keep_focus) {
            self.give_focus(sel.head.id);
        }
        if let Some(e) = self.edit_mut(sel.head.id) {
            let at = floor(&e.text, sel.head.at);
            e.focus = at;
            e.anchor = if across { at } else { floor(&e.text, sel.anchor.at) };
        }
        self.note_shadow();
    }

    pub fn caret(&mut self, id: u64, at: usize) {
        self.select(Sel::caret(id, at), false);
    }

    fn give_focus(&mut self, id: u64) {
        if let Some(old) = self.focus.filter(|o| *o != id)
            && let Some(e) = self.edit_mut(old)
        {
            e.focused = false;
            e.anchor = e.focus;
        }
        self.focus = Some(id);
        if let Some(e) = self.edit_mut(id) {
            e.focused = true;
        }
    }

    /// The window gives the keyboard to `id`'s field itself: a click, or Tab.
    pub fn focused_by_window(&mut self, id: u64) {
        if self.focus != Some(id) {
            self.seal();
            // Only one block shows a selection.
            if let Some(e) = self.focus.and_then(|old| self.edit_mut(old)) {
                e.anchor = e.focus;
            }
            self.focus = Some(id);
        }
        self.note_shadow();
    }

    /// The field's own selection moved, by an arrow key or a click.
    pub fn selection_moved(&mut self, id: u64) {
        // A field also reports its caret after an edit that has just moved the keyboard elsewhere.
        if !self.get(id).is_some_and(|b| b.edit.focused) {
            return;
        }
        if self.range.is_none() {
            self.focus = Some(id);
        }
        if let (Some(now), Some((_, was))) = (self.selection(), &self.shadow)
            && now != *was
        {
            self.seal();
        }
        self.note_shadow();
    }

    /// The next change starts a new undo step.
    pub fn seal(&mut self) {
        self.sealed = true;
    }

    pub fn clear_range(&mut self) {
        self.range = None;
    }

    pub fn select_all(&mut self) {
        let last = &self.blocks[self.blocks.len() - 1];
        let sel = Sel {
            anchor: Pos { id: self.blocks[0].id, at: 0 },
            head: Pos { id: last.id, at: last.edit.text.len() },
        };
        self.select(sel, true);
    }

    fn note_shadow(&mut self) {
        self.shadow = match (self.focus.and_then(|id| self.get(id)), self.selection()) {
            (Some(b), Some(sel)) => Some((b.data(), sel)),
            _ => None,
        };
    }

    // Changing.

    fn reindex(&mut self, from: usize) {
        for (i, b) in self.blocks.iter().enumerate().skip(from) {
            self.index.insert(b.id, i);
        }
    }

    /// Puts `new` where `gone` blocks were, reusing the fields of blocks that stay.
    fn put(&mut self, at: usize, gone: usize, new: &[Data]) {
        if gone == 1 && new.len() == 1 && self.blocks[at].id == new[0].id {
            let b = &mut self.blocks[at];
            if b.kind != new[0].kind {
                b.kind = new[0].kind;
                self.shape += 1;
            }
            fill(&mut b.edit, &new[0]);
            self.dirty.insert(new[0].id);
            return;
        }
        let mut old: HashMap<u64, Block> = self.blocks.drain(at..at + gone).map(|b| (b.id, b)).collect();
        let lo = at.checked_sub(1).map(|i| self.blocks[i].pos);
        let hi = self.blocks.get(at).map(|b| b.pos);
        let mine = |id: &u64| self.mine.contains(id);
        // What stays keeps its place, and what is new goes in between.
        let mut last = lo.unwrap_or(f64::NEG_INFINITY);
        let stays: Vec<Option<f64>> = new.iter().map(|d| {
            let pos = old.get(&d.id)?.pos;
            let fits = pos > last && hi.is_none_or(|h| pos < h);
            fits.then(|| { last = pos; pos })
        }).collect();
        let mut least = f64::INFINITY;
        let mut places: Vec<f64> = Vec::with_capacity(new.len());
        while places.len() < new.len() {
            let i = places.len();
            if let Some(p) = stays[i] {
                places.push(p);
                continue;
            }
            let n = stays[i..].iter().take_while(|p| p.is_none()).count();
            let before = match i.checked_sub(1) {
                Some(b) => Some((places[b], mine(&new[b].id))),
                None => lo.map(|p| (p, mine(&self.blocks[at - 1].id))),
            };
            let after = match stays.get(i + n) {
                Some(p) => p.map(|p| (p, mine(&new[i + n].id))),
                None => hi.map(|p| (p, mine(&self.blocks[at].id))),
            };
            let (start, step) = room(before, after, n);
            least = least.min(step);
            places.extend((0..n).map(|k| start + step * k as f64));
        }
        let made: Vec<Block> = new.iter().zip(places).map(|(d, pos)| {
            self.removed.remove(&d.id);
            let Some(mut b) = old.remove(&d.id) else {
                self.dirty.insert(d.id);
                self.mine.insert(d.id);
                return Block::new(d, pos);
            };
            let words = b.edit.text != d.text || b.edit.marks() != d.marks;
            if words || b.kind != d.kind || b.pos != pos {
                self.dirty.insert(d.id);
            }
            (b.kind, b.pos) = (d.kind, pos);
            if words {
                fill(&mut b.edit, d);
            }
            b
        }).collect();
        for id in old.keys() {
            self.index.remove(id);
            self.dirty.remove(id);
            self.removed.insert(*id);
        }
        self.blocks.splice(at..at, made);
        self.reindex(at);
        self.shape += 1;
        // Between two blocks there is room for only so many numbers.
        if least < 1e-10 {
            for (i, b) in self.blocks.iter_mut().enumerate() {
                b.pos = i as f64 + 1.0;
                self.dirty.insert(b.id);
            }
        }
    }

    pub(crate) fn step(&mut self, at: usize, gone: usize, after: Vec<Data>, sel_after: Sel, now: f64) {
        if self.frozen {
            return;
        }
        let before: Vec<Data> = self.blocks[at..at + gone].iter().map(Block::data).collect();
        let sel_before = self.selection().unwrap_or(sel_after);
        self.put(at, gone, &after);
        self.record(Step { at, before, after, sel_before, sel_after, cause: Cause::Other, began: now, last: now, group: 0, loose: false });
        self.range = None;
        self.select(sel_after, false);
    }

    /// Makes the note like `new`, as one step of undo. What is the same is left alone, and the caret stays where
    /// somebody has it. True when something changed.
    pub fn merge(&mut self, new: Vec<Data>, now: f64) -> bool {
        if self.frozen || new.is_empty() {
            return false;
        }
        let old = self.data();
        let a = old.iter().zip(&new).take_while(|(x, y)| x == y).count();
        if a == old.len() && a == new.len() {
            return false;
        }
        let b = old[a..].iter().rev().zip(new[a..].iter().rev()).take_while(|(x, y)| x == y).count();
        let (before, after) = (old[a..old.len() - b].to_vec(), new[a..new.len() - b].to_vec());
        let sel = self.selection();
        self.seal();
        self.put(a, before.len(), &after);
        let near = self.blocks[a.min(self.blocks.len() - 1)].id;
        let still = |p: Pos| self.get(p.id).map(|b| Pos { id: p.id, at: floor(&b.edit.text, p.at) });
        let sel_after = sel.and_then(|s| Some(Sel { anchor: still(s.anchor)?, head: still(s.head)? })).unwrap_or(Sel::caret(near, 0));
        let sel_before = sel.unwrap_or(sel_after);
        self.record(Step { at: a, before, after, sel_before, sel_after, cause: Cause::Other, began: now, last: now, group: 0, loose: false });
        match sel {
            Some(_) => self.select(sel_after, false),
            None => (self.focus, self.range, self.shadow) = (None, None, None),
        }
        self.seal();
        true
    }

    /// Makes the note what it is after somebody else's changes, with what was written here already in it. The caret
    /// stays between the same letters, nothing has to be saved, and undo still takes back only what was done here.
    /// True when something changed.
    pub fn take_in(&mut self, mut rows: Vec<(Data, f64)>) -> bool {
        // The line to click on under a title is only on the screen, so it stays the one it was.
        let mut extra = None;
        if let ([title], [_, line]) = (&rows[..], &self.blocks[..])
            && line.kind == Kind::Text
            && line.edit.text.is_empty()
        {
            let pos = title.1 + 1.0;
            rows.push((line.data(), pos));
            extra = Some(line.id);
        }
        let new = Doc::load(rows);
        self.extra = extra.or(new.extra);
        let new = new.blocks;
        let same = self.blocks.len() == new.len()
            && self.blocks.iter().zip(&new).all(|(a, b)| a.id == b.id && a.kind == b.kind && a.edit.text == b.edit.text && a.edit.marks() == b.edit.marks());
        if same {
            for (a, b) in self.blocks.iter_mut().zip(new) {
                a.pos = b.pos;
            }
            return false;
        }
        let sel = self.selection();
        let had: Vec<u64> = self.blocks.iter().map(|b| b.id).collect();
        let mut old: HashMap<u64, Block> = self.blocks.drain(..).map(|b| (b.id, b)).collect();
        let mut shift: HashMap<u64, (String, String)> = HashMap::new();
        self.blocks = new.into_iter().map(|n| {
            let Some(mut b) = old.remove(&n.id) else { return n };
            (b.kind, b.pos) = (n.kind, n.pos);
            if b.edit.text != n.edit.text || b.edit.marks() != n.edit.marks() {
                let was = b.edit.text.clone();
                fill(&mut b.edit, &n.data());
                shift.insert(b.id, (was, b.edit.text.clone()));
            }
            b
        }).collect();
        self.index.clear();
        self.reindex(0);
        self.shape += 1;
        self.dirty.clear();
        self.removed.clear();
        for s in self.undo.iter_mut().chain(&mut self.redo) {
            s.loose = true;
        }
        self.sealed = true;
        let still = |p: Pos| {
            if self.find(p.id).is_some() {
                return Some(Pos { id: p.id, at: shift.get(&p.id).map_or(p.at, |(was, now)| moved(was, now, p.at)) });
            }
            // Its line is gone, so the end of the one that was before it.
            let i = had.iter().position(|id| *id == p.id)?;
            had[..i].iter().rev().find_map(|id| self.get(*id)).map(|b| Pos { id: b.id, at: b.edit.text.len() })
        };
        let range = self.range.is_some();
        match sel.and_then(|s| Some(Sel { anchor: still(s.anchor)?, head: still(s.head)? })) {
            Some(s) if range || self.focus.is_some() => self.select(s, false),
            _ => (self.focus, self.range, self.shadow) = (None, None, None),
        }
        true
    }

    /// Something that an input method is still putting together is in this note.
    pub fn is_composing(&self) -> bool {
        self.focus.and_then(|id| self.get(id)).is_some_and(|b| b.edit.is_composing())
    }

    fn record(&mut self, mut step: Step) {
        if !self.grouping {
            self.group += 1;
        }
        step.group = self.group;
        self.redo.clear();
        self.undo.push(step);
        if self.undo.len() > UNDO_STEPS {
            self.undo.drain(..UNDO_STEPS / 10);
        }
        self.sealed = false;
    }

    /// Steps made from now on have a higher number than this.
    pub(crate) fn group(&self) -> u64 {
        self.group
    }

    /// What was done since [`Doc::group`] gave `n` is one step back.
    pub(crate) fn join_since(&mut self, n: u64) {
        self.undo.iter_mut().rev().take_while(|s| s.group > n).for_each(|s| s.group = n + 1);
        self.seal();
    }

    /// The caret goes here after the last change, and also when that is done again.
    pub(crate) fn caret_after(&mut self, id: u64, at: usize) {
        self.range = None;
        self.caret(id, at);
        let sel = self.selection();
        if let (Some(s), Some(sel)) = (self.undo.last_mut(), sel) {
            s.sel_after = sel;
        }
    }

    /// Takes back what a field has just put into itself, and gives those words.
    pub(crate) fn refuse(&mut self, id: u64) -> String {
        let Some(at) = self.find(id) else { return String::new() };
        let Some((was, sel)) = self.shadow.clone().filter(|(d, _)| d.id == id) else { return String::new() };
        let typed = inserted(&was.text, &self.blocks[at].edit.text);
        fill(&mut self.blocks[at].edit, &was);
        self.select(sel, false);
        typed
    }

    /// Everything `f` does is one step back.
    pub(crate) fn together<R>(&mut self, f: impl FnOnce(&mut Doc) -> R) -> R {
        if self.grouping {
            return f(self);
        }
        self.group += 1;
        self.grouping = true;
        let r = f(self);
        self.grouping = false;
        self.seal();
        r
    }

    /// The focused field changed its own text (typing, deleting, dictation, the input method).
    /// Records it for undo and turns `# `, `- ` and the like into the block they stand for.
    pub fn field_changed(&mut self, id: u64, cause: Cause, now: f64) {
        let Some(at) = self.find(id) else { return };
        // A field also reports a change that this file made while handling its key or paste, by when
        // the keyboard may be in another block.
        if !self.blocks[at].edit.focused {
            return;
        }
        self.end_links(at);
        let now_data = self.blocks[at].data();
        let before = match self.shadow.take() {
            Some((d, sel)) if d.id == id => Some((d, sel)),
            _ => None,
        };
        // A selection over several blocks was active, and the input method put text in the field
        // without asking: take it back out, delete the selection, and put the text there.
        if let (Some(range), Some((was, _))) = (self.range, &before) {
            let typed = inserted(&was.text, &now_data.text);
            let was = was.clone();
            fill(&mut self.blocks[at].edit, &was);
            self.range = Some(range);
            self.type_text(&typed, now);
            return;
        }
        self.focus = Some(id);
        self.dirty.insert(id);
        self.blocks[at].edit.clear_history();
        let e = &self.blocks[at].edit;
        let sel_after = Sel { anchor: Pos { id, at: e.anchor }, head: Pos { id, at: e.focus } };
        let Some((was, sel_before)) = before else {
            self.note_shadow();
            return;
        };
        if was == now_data {
            self.note_shadow();
            return;
        }
        let sealed = std::mem::replace(&mut self.sealed, false);
        let new_word = cause == Cause::Typed && new_word(&now_data.text, sel_after.head.at);
        match self.undo.last_mut() {
            Some(s)
                if !sealed && cause != Cause::Other && s.cause == cause && s.after.len() == 1
                    && s.after[0].id == id && s.sel_after == sel_before
                    && now - s.last < TYPING_PAUSE && !(new_word && now - s.began > TYPING_RUN) =>
            {
                s.after[0] = now_data;
                s.sel_after = sel_after;
                s.last = now;
                self.redo.clear();
            }
            _ => self.record(Step {
                at, before: vec![was], after: vec![now_data], sel_before, sel_after, cause, began: now, last: now, group: 0, loose: false,
            }),
        }
        self.note_shadow();
        if cause == Cause::Typed {
            self.shorthand(id, now);
            self.signs(id, now);
        }
    }

    /// A field puts what is typed right after a link into the link. It goes behind it instead.
    fn end_links(&mut self, at: usize) {
        let Some((was, sel)) = self.shadow.as_ref().filter(|(d, sel)| d.id == self.blocks[at].id && sel.anchor == sel.head) else { return };
        let end = sel.head.at;
        let e = &mut self.blocks[at].edit;
        let ended = |m: &MarkRange| was.marks.iter().any(|w| w.end == end && w.start == m.start && w.mark == m.mark);
        let mut marks = e.marks().to_vec();
        let mut grew = false;
        for m in marks.iter_mut().filter(|m| matches!(m.mark, Mark::Link(_)) && m.end > end && ended(m)) {
            m.end = end;
            grew = true;
        }
        if grew {
            e.set_marks(marks);
        }
    }

    /// `# `, `- `, `1. `, `[] `, `> ` and three backticks at the start of a paragraph.
    fn shorthand(&mut self, id: u64, now: f64) {
        let Some(i) = self.find(id) else { return };
        let b = &self.blocks[i];
        let at = b.edit.focus;
        if at == 0 || at > 6 || b.edit.anchor != at || matches!(b.kind, Kind::Title | Kind::Code) || b.kind.solid() {
            return;
        }
        let level = b.kind.level().unwrap_or(0);
        let kind = match (&b.edit.text[..at], b.kind) {
            ("# " | "## ", Kind::Text) => Kind::Heading,
            ("### ", Kind::Text) => Kind::Subheading,
            ("- " | "* ", Kind::Text) => Kind::Bullet(0),
            ("> ", Kind::Text) => Kind::Quote,
            ("```", Kind::Text) => Kind::Code,
            ("---", Kind::Text) if b.edit.text.len() == 3 => Kind::Rule,
            ("[] " | "[ ] ", Kind::Text | Kind::Bullet(_)) => Kind::Todo { level, done: false, plan: Plan::NONE },
            ("[x] " | "[X] ", Kind::Text | Kind::Bullet(_)) => Kind::Todo { level, done: true, plan: Plan::NONE },
            (s, Kind::Text) if s.ends_with(". ") && s[..s.len() - 2].bytes().all(|c| c.is_ascii_digit()) && s.len() > 2 => Kind::Number(0),
            _ => return,
        };
        let d = b.data();
        let mut rest = d.slice(at..d.text.len()).with_kind(kind);
        rest.id = id;
        self.seal();
        if kind == Kind::Rule {
            let next = Data::new(Kind::Text, "");
            let sel = Sel::caret(next.id, 0);
            self.step(i, 1, vec![rest, next], sel, now);
        } else {
            self.step(i, 1, vec![rest], Sel::caret(id, 0), now);
        }
        self.seal();
    }

    /// Makes what `signed` found of it, once the last sign is typed.
    fn signs(&mut self, id: u64, now: f64) {
        let Some(i) = self.find(id) else { return };
        let b = &self.blocks[i];
        let at = b.edit.focus;
        if b.edit.anchor != at || !b.kind.takes_marks() { return }
        let Some(s) = signed(&b.edit.text, b.edit.marks(), at) else { return };
        let (new, mark) = (b.data().without(&s), s.mark);
        self.seal();
        self.step(i, 1, vec![new], Sel::caret(id, s.end - s.open), now);
        self.seal();
        // What comes after it is as it was before.
        let e = &mut self.blocks[i].edit;
        if e.active_marks().contains(&mark) { e.toggle_mark(mark) }
    }

    /// Removes what is selected. False when nothing is.
    pub fn delete_selection(&mut self, now: f64) -> bool {
        let Some(sel) = self.selection() else { return false };
        let Some((a, b)) = self.ordered(sel) else { return false };
        if a == b {
            return false;
        }
        if a.0 != b.0 && self.blocks[a.0..=b.0].iter().any(|b| matches!(b.kind, Kind::Cell(_))) {
            self.delete_across(a, b, now);
            return true;
        }
        let (first, last) = (self.blocks[a.0].data(), self.blocks[b.0].data());
        let mut d = first.slice(0..a.1.min(first.text.len()));
        d.id = first.id;
        if d.kind.held() && (a.0 == b.0 || a.1 > 0) {
            // Only words of the caption go, and what is left of another block stays a block.
            let mut after = vec![d];
            if a.0 == b.0 {
                after[0].text.push_str(&first.text[b.1..]);
            } else if b.1 < last.text.len() {
                after.push(Data { id: last.id, ..last.slice(b.1..last.text.len()) });
            }
            let sel = Sel::caret(first.id, a.1);
            self.step(a.0, b.0 - a.0 + 1, after, sel, now);
            return true;
        }
        if d.kind.solid() {
            d.kind = if last.kind.solid() { Kind::Text } else { last.kind };
        }
        d.push(&last.slice(b.1.min(last.text.len())..last.text.len()));
        let sel = Sel::caret(d.id, a.1);
        self.step(a.0, b.0 - a.0 + 1, vec![d], sel, now);
        true
    }

    /// Types `s` over the selection.
    pub fn type_text(&mut self, s: &str, now: f64) {
        self.together(|doc| {
            doc.delete_selection(now);
            let Some(Sel { head, .. }) = doc.selection() else { return };
            let Some(i) = doc.find(head.id) else { return };
            let d = doc.blocks[i].data();
            let mut new = d.slice(0..head.at);
            new.id = d.id;
            let mut mid = Data::new(d.kind, s);
            // New words are bold inside bold, but don't grow a link they follow.
            mid.marks = d.marks.iter()
                .filter(|m| m.start < head.at && (m.end > head.at || (m.end == head.at && !matches!(m.mark, Mark::Link(_) | Mark::Code))))
                .map(|m| MarkRange::new(0..s.len(), m.mark.clone())).collect();
            new.push(&mid);
            new.push(&d.slice(head.at..d.text.len()));
            doc.step(i, 1, vec![new], Sel::caret(d.id, head.at + s.len()), now);
        });
    }

    /// Return.
    pub fn enter(&mut self, now: f64) {
        self.together(|doc| {
            doc.delete_selection(now);
            let Some(Sel { head, .. }) = doc.selection() else { return };
            let Some(i) = doc.find(head.id) else { return };
            if let Some(t) = doc.table(i) {
                return doc.enter_cell(i, t, now);
            }
            let d = doc.blocks[i].data();
            let same = |kind| Data { kind, ..d.clone() };
            if d.kind.held() {
                // What follows the caret in a caption becomes the line below the picture.
                let mut first = d.slice(0..head.at);
                first.id = d.id;
                let next = Data { kind: Kind::Text, ..d.slice(head.at..d.text.len()) };
                let sel = Sel::caret(next.id, 0);
                return doc.step(i, 1, vec![first, next], sel, now);
            }
            if d.kind == Kind::Code {
                // A second empty line at the end leaves the code.
                if head.at == d.text.len() && (d.text.ends_with('\n') || d.text.is_empty()) {
                    let mut code = d.clone();
                    code.text.pop();
                    let next = Data::new(Kind::Text, "");
                    let sel = Sel::caret(next.id, 0);
                    let after = if d.text.is_empty() { vec![same(Kind::Text)] } else { vec![code, next] };
                    let sel = if after.len() == 1 { Sel::caret(d.id, 0) } else { sel };
                    return doc.step(i, 1, after, sel, now);
                }
                let line = d.text[..head.at].rfind('\n').map_or(0, |n| n + 1);
                let indent: String = d.text[line..head.at].chars().take_while(|c| *c == ' ' || *c == '\t').collect();
                return doc.type_text(&format!("\n{indent}"), now);
            }
            let open = matches!(d.kind, Kind::Todo { done: false, .. });
            if d.text.is_empty() && (open || d.kind.next() == d.kind) && d.kind != Kind::Text {
                // Return on an empty item steps out of the list, one level at a time.
                let kind = match d.kind.level() {
                    Some(l) if l > 0 => d.kind.with_level(l - 1),
                    _ => Kind::Text,
                };
                return doc.step(i, 1, vec![same(kind)], Sel::caret(d.id, 0), now);
            }
            if matches!(d.kind, Kind::Todo { done: true, .. }) && d.text.is_empty() {
                return doc.step(i, 1, vec![same(Kind::Text)], Sel::caret(d.id, 0), now);
            }
            if head.at == 0 && !d.text.is_empty() && d.kind != Kind::Title {
                // At the start: a new empty line above, and this block stays itself.
                let above = Data::new(d.kind.next(), "");
                return doc.step(i, 1, vec![above, d.clone()], Sel::caret(d.id, 0), now);
            }
            let mut first = d.slice(0..head.at);
            first.id = d.id;
            let rest = d.slice(head.at..d.text.len());
            let next = Data { kind: d.kind.next(), ..rest };
            let sel = Sel::caret(next.id, 0);
            doc.step(i, 1, vec![first, next], sel, now);
        });
    }

    /// Backspace. False when the field should do it.
    pub fn backspace(&mut self, now: f64) -> bool {
        if self.range.is_some() {
            return self.delete_selection(now);
        }
        let Some(sel) = self.selection() else { return false };
        if sel.anchor != sel.head || sel.head.at != 0 {
            return false;
        }
        let Some(i) = self.find(sel.head.id) else { return false };
        if let Some(t) = self.table(i) {
            self.backspace_cell(i, t, now);
            return true;
        }
        let d = self.blocks[i].data();
        if i == 0 || d.kind.held() {
            return true;
        }
        if d.kind != Kind::Text {
            let kind = match d.kind.level() {
                Some(l) if l > 0 => d.kind.with_level(l - 1),
                _ => Kind::Text,
            };
            self.step(i, 1, vec![d.clone().with_kind(kind)], Sel::caret(d.id, 0), now);
            self.seal();
            return true;
        }
        let above = self.blocks[i - 1].data();
        if above.kind.held() {
            return true;
        }
        if matches!(above.kind, Kind::Cell(_)) {
            // Into the last cell. The line goes too when there is nothing in it.
            let sel = Sel::caret(above.id, above.text.len());
            self.seal();
            if d.text.is_empty() {
                self.step(i, 1, Vec::new(), sel, now);
            } else {
                self.select(sel, false);
            }
            return true;
        }
        if above.kind == Kind::Rule {
            self.step(i - 1, 2, vec![d.clone()], Sel::caret(d.id, 0), now);
        } else {
            let at = above.text.len();
            let mut joined = above;
            joined.push(&d);
            let sel = Sel::caret(joined.id, at);
            self.step(i - 1, 2, vec![joined], sel, now);
        }
        self.seal();
        true
    }

    /// Delete. False when the field should do it.
    pub fn delete(&mut self, now: f64) -> bool {
        if self.range.is_some() {
            return self.delete_selection(now);
        }
        let Some(sel) = self.selection() else { return false };
        let Some(i) = self.find(sel.head.id) else { return false };
        let len = self.blocks[i].edit.text.len();
        if sel.anchor != sel.head || sel.head.at != len {
            return false;
        }
        let Some(below) = self.blocks.get(i + 1).map(Block::data) else { return true };
        let mut d = self.blocks[i].data();
        if d.kind.held() || below.kind.held() {
            return true;
        }
        if matches!(d.kind, Kind::Cell(_)) {
            return true;
        }
        if matches!(below.kind, Kind::Cell(_)) {
            if d.text.is_empty() && i > 0 {
                self.step(i, 1, Vec::new(), Sel::caret(below.id, 0), now);
                self.seal();
            }
            return true;
        }
        if below.kind != Kind::Rule {
            d.push(&below);
        }
        self.step(i, 2, vec![d], sel, now);
        self.seal();
        true
    }

    /// The blocks a command on whole blocks applies to: never the title.
    fn touched(&self) -> Option<(Range<usize>, Sel)> {
        let sel = self.selection()?;
        let (a, b) = self.ordered(sel)?;
        let r = a.0.max(1)..b.0 + 1;
        (!r.is_empty()).then_some((r, sel))
    }

    fn change_kinds(&mut self, now: f64, f: impl Fn(Kind) -> Kind) {
        let Some((r, sel)) = self.touched() else { return };
        let after: Vec<Data> = self.blocks[r.clone()].iter().map(|b| {
            let kind = f(b.kind);
            b.data().with_kind(kind)
        }).collect();
        if after.iter().zip(&self.blocks[r.clone()]).all(|(d, b)| d.kind == b.kind) {
            return;
        }
        self.seal();
        self.step(r.start, r.len(), after, sel, now);
        self.seal();
    }

    /// Makes the selected blocks `kind`, or plain paragraphs if they all are already.
    pub fn set_kind(&mut self, kind: Kind, now: f64) {
        let same = |k: Kind| std::mem::discriminant(&k) == std::mem::discriminant(&kind);
        let Some((r, _)) = self.touched() else { return };
        let off = self.blocks[r].iter().filter(|b| !b.kind.fixed()).all(|b| same(b.kind));
        self.change_kinds(now, |k| match k {
            k if k.fixed() => k,
            _ if off => Kind::Text,
            // It keeps its day and who it is for.
            Kind::Todo { .. } if same(k) => k,
            _ => kind.with_level(k.level().unwrap_or(0)),
        });
    }

    /// Takes `len` typed bytes at `at` away again and makes their block `kind`. Unlike [`Doc::set_kind`]
    /// it never turns a heading back into a paragraph. A rule goes below a block that has words.
    pub fn insert_kind(&mut self, at: Pos, len: usize, kind: Kind, now: f64) {
        let Some(i) = self.find(at.id).filter(|i| *i > 0) else { return };
        let d = self.blocks[i].data();
        if d.text.get(at.at..at.at + len).is_none() {
            return;
        }
        let mut left = d.slice(0..at.at);
        left.id = d.id;
        left.push(&d.slice(at.at + len..d.text.len()));
        self.seal();
        if matches!(kind, Kind::Cell(_)) {
            self.insert_table(i, left, now);
        } else if matches!(kind, Kind::Rule | Kind::Inset(_)) {
            let (rule, next) = (Data::new(kind, ""), Data::new(Kind::Text, ""));
            let sel = Sel::caret(next.id, 0);
            let after = if left.text.trim().is_empty() { vec![rule, next] } else { vec![left, rule, next] };
            self.step(i, 1, after, sel, now);
        } else {
            let level = d.kind.level().unwrap_or(0);
            self.step(i, 1, vec![left.with_kind(kind.with_level(level))], Sel::caret(d.id, at.at), now);
        }
        self.seal();
    }

    /// Puts `words`, linked to `url`, in place of `len` typed bytes at `at`.
    pub fn insert_link(&mut self, at: Pos, len: usize, words: &str, url: String, now: f64) {
        let Some(i) = self.find(at.id) else { return };
        let d = self.blocks[i].data();
        if d.text.get(at.at..at.at + len).is_none() || !d.kind.takes_marks() {
            return;
        }
        let mut new = d.slice(0..at.at);
        new.id = d.id;
        new.push(&Data::new(d.kind, words).marked(vec![MarkRange::new(0..words.len(), Mark::Link(url))]));
        new.push(&d.slice(at.at + len..d.text.len()));
        self.seal();
        self.step(i, 1, vec![new], Sel::caret(d.id, at.at + words.len()), now);
        self.seal();
    }

    /// The same picture, shown another way.
    pub fn set_picture(&mut self, id: u64, p: Pic, now: f64) {
        self.set_held(id, Kind::Picture(p), now);
    }

    /// Something else in the same place, with the same words.
    pub fn set_held(&mut self, id: u64, kind: Kind, now: f64) {
        let Some(i) = self.find(id) else { return };
        let before = self.blocks[i].data();
        if before.kind == kind || self.frozen {
            return;
        }
        self.blocks[i].kind = kind;
        self.dirty.insert(id);
        self.shape += 1;
        let sel = self.selection().unwrap_or(Sel::caret(id, 0));
        let after = Data { kind, ..before.clone() };
        self.record(Step { at: i, before: vec![before], after: vec![after], sel_before: sel, sel_after: sel, cause: Cause::Other, began: now, last: now, group: 0, loose: false });
        self.seal();
    }

    /// Gives a dashboard or a plugin other words, which can be undone in one step.
    pub fn set_source(&mut self, id: u64, text: &str, now: f64) {
        let Some(i) = self.find(id).filter(|i| matches!(self.blocks[*i].kind, Kind::Dash | Kind::Plug) && !self.frozen) else { return };
        let before = self.blocks[i].data();
        if before.text == text { return }
        let sel = self.selection().unwrap_or(Sel::caret(id, 0));
        self.seal();
        self.step(i, 1, vec![Data { text: text.to_owned(), ..before }], sel, now);
        self.seal();
    }

    /// Puts a dashboard in place of `len` bytes at `at`, below the words that are left, and says which block it is.
    pub fn insert_source(&mut self, at: Pos, len: usize, new: Data, now: f64) -> Option<u64> {
        let i = self.find(at.id)?;
        let d = self.blocks[i].data();
        d.text.get(at.at..at.at + len)?;
        let (id, next) = (new.id, Data::new(Kind::Text, ""));
        let sel = Sel::caret(next.id, 0);
        self.seal();
        if i == 0 || d.kind.fixed() {
            // Below it, whatever it is.
            let to = if i == 0 { 1 } else { self.moving(i).end };
            self.step(to, 0, vec![new, next], sel, now);
        } else {
            let mut left = d.slice(0..at.at);
            left.id = d.id;
            left.push(&d.slice(at.at + len..d.text.len()));
            let after = if left.text.trim().is_empty() { vec![new, next] } else { vec![left, new, next] };
            self.step(i, 1, after, sel, now);
        }
        self.seal();
        Some(id)
    }

    /// Takes a whole block out. The caret goes to the start of what comes up in its place.
    pub fn remove(&mut self, id: u64, now: f64) {
        let Some(i) = self.find(id).filter(|i| *i > 0) else { return };
        self.seal();
        let words = |b: Option<&Block>| b.filter(|b| !b.kind.solid()).map(|b| b.id);
        match words(self.blocks.get(i + 1)) {
            Some(next) => self.step(i, 1, Vec::new(), Sel::caret(next, 0), now),
            None => {
                let line = Data::new(Kind::Text, "");
                let sel = Sel::caret(line.id, 0);
                self.step(i, 1, vec![line], sel, now);
            }
        }
        self.seal();
    }

    /// A new empty line under block `id`, with the caret.
    pub fn add_line_after(&mut self, id: u64, now: f64) {
        if let Some(i) = self.find(id).map(|i| self.table(i).map_or(i, |t| t.end() - 1)) {
            self.seal();
            self.insert_after(i, Data::new(Kind::Text, ""), now);
            self.seal();
        }
    }

    /// The file of the first picture.
    pub fn picture(&self) -> Option<u64> {
        self.blocks.iter().find_map(|b| if let Kind::Picture(p) = b.kind { Some(p.file) } else { None })
    }

    pub fn insert_after(&mut self, i: usize, d: Data, now: f64) {
        let Some(b) = self.blocks.get(i) else { return };
        let (old, sel) = (b.data(), Sel::caret(d.id, 0));
        self.step(i, 1, vec![old, d], sel, now);
    }

    /// Tab and Shift+Tab in a list. False when no selected block is a list item.
    pub fn indent(&mut self, deeper: bool, now: f64) -> bool {
        let Some((r, _)) = self.touched() else { return false };
        if !self.blocks[r.clone()].iter().any(|b| b.kind.level().is_some()) {
            return false;
        }
        // An item can only be one step deeper than the item above it.
        let most = self.blocks[r.start - 1].kind.level().map_or(0, |l| l + 1).min(MAX_LEVEL);
        let first = self.blocks[r.start].kind.level();
        if deeper && first.is_some_and(|l| l >= most) {
            return true;
        }
        self.change_kinds(now, |k| match k.level() {
            Some(l) if deeper => k.with_level((l + 1).min(MAX_LEVEL)),
            Some(l) => k.with_level(l.saturating_sub(1)),
            None => k,
        });
        true
    }

    /// Ticks a checklist item, or unticks it, without moving the caret.
    pub fn toggle_done(&mut self, id: u64, by: Ticker, now: f64) {
        let Some(i) = self.find(id) else { return };
        // Its list, and nothing before or after that.
        let (a, b) = self.list_around(i);
        let kinds = self.kinds(a..b);
        let new = plan::tick(&kinds, i - a, by.now, by.me);
        self.put_kinds(&new.into_iter().map(|(j, k)| (a + j, k)).collect::<Vec<_>>(), now);
    }

    fn list_around(&self, i: usize) -> (usize, usize) {
        let a = (0..i).rev().find(|j| self.blocks[*j].kind.level().is_none()).map_or(0, |j| j + 1);
        let b = (i..self.blocks.len()).find(|j| self.blocks[*j].kind.level().is_none()).unwrap_or(self.blocks.len());
        (a, b)
    }

    fn kinds(&self, r: Range<usize>) -> Vec<Kind> {
        self.blocks[r].iter().map(|b| b.kind).collect()
    }

    /// Whether a checkbox is ticked now. In a list that comes back it is empty again each time.
    pub fn ticked(&self, i: usize, now: plan::Now) -> bool {
        match self.blocks[i].kind {
            Kind::Todo { done: false, .. } => false,
            Kind::Todo { level: 0, done: true, .. } => true,
            _ => {
                let a = self.list_around(i).0;
                plan::ticked(&self.kinds(a..i + 1), i - a, now)
            }
        }
    }

    /// The plan of a checkbox.
    pub fn plan(&self, id: u64) -> Option<Plan> {
        self.get(id).and_then(|b| if let Kind::Todo { plan, .. } = b.kind { Some(plan) } else { None })
    }

    pub fn set_plan(&mut self, id: u64, plan: Plan, now: f64) {
        let Some(i) = self.find(id) else { return };
        if let Kind::Todo { level, done, plan: was } = self.blocks[i].kind
            && was != plan
        {
            self.put_kinds(&[(i, Kind::Todo { level, done, plan })], now);
        }
    }

    /// Gives several blocks another kind at once.
    pub fn set_kinds(&mut self, all: &[(u64, Kind)], now: f64) {
        let all: Vec<(usize, Kind)> = all.iter().filter_map(|(id, k)| Some((self.find(*id)?, *k))).filter(|(i, k)| self.blocks[*i].kind != *k).collect();
        self.put_kinds(&all, now);
    }

    /// Takes the words from byte `at` on out of a checkbox, which its plan says now.
    pub fn plan_line(&mut self, id: u64, at: usize, plan: Plan, now: f64) {
        let Some(i) = self.find(id).filter(|_| !self.frozen) else { return };
        let Kind::Todo { level, done, .. } = self.blocks[i].kind else { return };
        let d = self.blocks[i].data();
        let mut new = d.slice(0..at).with_kind(Kind::Todo { level, done, plan });
        new.id = id;
        self.seal();
        self.step(i, 1, vec![new], Sel::caret(id, at), now);
        self.seal();
    }

    /// Changes what blocks are, without moving the caret.
    fn put_kinds(&mut self, all: &[(usize, Kind)], now: f64) {
        let (Some(a), Some(b)) = (all.iter().map(|x| x.0).min(), all.iter().map(|x| x.0).max()) else { return };
        if self.frozen {
            return;
        }
        let before: Vec<Data> = self.blocks[a..=b].iter().map(Block::data).collect();
        for (i, k) in all {
            self.blocks[*i].kind = *k;
            self.dirty.insert(self.blocks[*i].id);
        }
        let after: Vec<Data> = self.blocks[a..=b].iter().map(Block::data).collect();
        self.shape += 1;
        let sel = self.selection().unwrap_or(Sel::caret(before[0].id, before[0].text.len()));
        self.record(Step {
            at: a, before, after, sel_before: sel, sel_after: sel,
            cause: Cause::Other, began: now, last: now, group: 0, loose: false,
        });
        self.seal();
        self.note_shadow();
    }

    pub fn toggle_done_here(&mut self, by: Ticker, now: f64) {
        if let Some(id) = self.focus {
            self.toggle_done(id, by, now);
        }
    }

    /// The selected bytes of each selected block that can hold marks.
    fn spans(&self) -> Vec<(usize, Range<usize>)> {
        let Some(((ai, aat), (bi, bat))) = self.selection().and_then(|s| self.ordered(s)) else { return Vec::new() };
        (ai..=bi).filter(|i| self.blocks[*i].kind.takes_marks()).filter_map(|i| {
            let from = if i == ai { aat } else { 0 };
            let to = if i == bi { bat } else { self.blocks[i].edit.text.len() };
            (from < to).then_some((i, from..to))
        }).collect()
    }

    /// Bold, italic and the rest over the selection; with nothing selected, for the next words.
    pub fn toggle_mark(&mut self, mark: Mark, now: f64) {
        let spans = self.spans();
        if spans.is_empty() {
            if let Some(b) = self.focus.and_then(|id| self.find(id)).map(|i| &mut self.blocks[i])
                && b.kind.takes_marks()
                && self.range.is_none()
            {
                b.edit.toggle_mark(mark);
            }
            return;
        }
        let on = !spans.iter().all(|(i, r)| self.blocks[*i].data().covered(r, &mark));
        self.mark(spans, &mark, on, now);
    }

    fn mark(&mut self, spans: Vec<(usize, Range<usize>)>, mark: &Mark, on: bool, now: f64) {
        let (Some(first), Some(last), Some(sel)) = (spans.first(), spans.last(), self.selection()) else { return };
        let at = first.0;
        let mut after: Vec<Data> = self.blocks[at..=last.0].iter().map(Block::data).collect();
        for (i, r) in &spans {
            after[i - at].set_mark(r, mark, on);
        }
        self.seal();
        let n = after.len();
        self.step(at, n, after, sel, now);
        self.seal();
    }

    /// The link under the caret or the selection.
    pub fn link(&self) -> Option<String> {
        let sel = self.selection()?;
        let ((i, from), _) = self.ordered(sel)?;
        self.made_link(self.blocks[i].id, from)
    }

    /// Where the words at this place lead: the link that was made there, or the web address that they are.
    pub fn link_at(&self, id: u64, at: usize) -> Option<String> {
        self.made_link(id, at).or_else(|| {
            let b = self.get(id).filter(|b| b.kind != Kind::Code)?;
            crate::links::bare(&b.edit.text, b.edit.marks()).into_iter().find(|r| r.contains(&at)).map(|r| b.edit.text[r].to_owned())
        })
    }

    fn made_link(&self, id: u64, at: usize) -> Option<String> {
        self.get(id)?.edit.marks().iter()
            .find(|m| m.start <= at && at < m.end.max(m.start + 1) && matches!(m.mark, Mark::Link(_)))
            .and_then(|m| m.mark.link_url().map(str::to_owned))
    }

    /// Links the selection to `url`, or the whole link the caret is in. `None` takes a link off.
    pub fn set_link(&mut self, url: Option<&str>, now: f64) {
        let mut spans = self.spans();
        if spans.is_empty() {
            let Some(sel) = self.selection() else { return };
            let Some(i) = self.find(sel.head.id) else { return };
            let Some(m) = self.blocks[i].edit.marks().iter()
                .find(|m| matches!(m.mark, Mark::Link(_)) && m.start <= sel.head.at && sel.head.at <= m.end)
            else {
                // Nothing to link: write the address itself.
                if let Some(url) = url {
                    let (from, len) = (sel.head.at, url.len());
                    self.together(|doc| {
                        doc.type_text(url, now);
                        doc.mark(vec![(i, from..from + len)], &Mark::Link(url.to_owned()), true, now);
                    });
                }
                return;
            };
            spans = vec![(i, m.range())];
        }
        self.mark(spans, &Mark::Link(url.unwrap_or_default().to_owned()), url.is_some(), now);
    }

    /// The selected part of the note.
    pub fn selected(&self) -> Vec<Data> {
        self.selection().and_then(|s| self.ordered(s)).map_or_else(Vec::new, |(a, b)| self.between(a, b))
    }

    /// The same, with every checkbox as it is seen now.
    pub fn copied(&self, now: plan::Now) -> Vec<Data> {
        let mut out = self.selected();
        // Tables come whole, and then the places are others. They have no checkboxes beside them.
        if let Some((a, b)) = self.selection().and_then(|s| self.ordered(s)).filter(|(a, b)| b.0 + 1 - a.0 == out.len()) {
            for (d, i) in out.iter_mut().zip(a.0..=b.0) {
                if let Kind::Todo { done, .. } = &mut d.kind { *done = self.ticked(i, now) }
            }
        }
        out
    }

    pub(crate) fn between(&self, a: (usize, usize), b: (usize, usize)) -> Vec<Data> {
        if a >= b {
            return Vec::new();
        }
        tables::whole((a.0..=b.0).map(|i| {
            let d = self.blocks[i].data();
            let from = if i == a.0 { a.1 } else { 0 };
            let to = if i == b.0 { b.1 } else { d.text.len() };
            d.slice(from..to)
        }).collect())
    }

    /// Puts blocks from the clipboard at the caret, over whatever is selected.
    pub fn paste(&mut self, mut new: Vec<Data>, now: f64) {
        if new.is_empty() {
            return;
        }
        self.seal();
        self.together(|doc| {
            doc.delete_selection(now);
            let Some(Sel { head, .. }) = doc.selection() else { return };
            let Some(i) = doc.find(head.id) else { return };
            let d = doc.blocks[i].data();
            if d.kind == Kind::Code {
                let text = new.iter().map(|n| n.text.as_str()).collect::<Vec<_>>().join("\n");
                return doc.type_text(&text, now);
            }
            new = tables::whole(new);
            for n in &mut new {
                n.id = new_id();
                if n.kind == Kind::Title {
                    n.kind = Kind::Heading;
                }
            }
            if matches!(d.kind, Kind::Cell(_)) {
                return doc.paste_in_cell(i, head.at, new, now);
            }
            let mut left = d.slice(0..head.at);
            left.id = d.id;
            let right = d.slice(head.at..d.text.len());
            let inline = matches!(new[0].kind, Kind::Text) || (new.len() == 1 && !left.text.is_empty() && !new[0].kind.fixed());
            let mut after = Vec::with_capacity(new.len() + 2);
            let mut rest = new.into_iter();
            if d.kind == Kind::Title || inline {
                let first = rest.next().expect("not empty");
                if first.kind.fixed() {
                    after.push(left);
                    after.push(first);
                } else {
                    let first = first.with_kind(if left.kind.takes_marks() { left.kind } else { Kind::Title });
                    left.push(&first);
                    after.push(left);
                }
            } else if left.text.is_empty() && !left.kind.solid() {
                let mut first = rest.next().expect("not empty");
                first.id = d.id;
                after.push(first);
            } else {
                after.push(left);
            }
            after.extend(rest);
            // The caret goes after the last pasted word; what followed it comes after that.
            let last = after.last_mut().expect("not empty");
            if last.kind.fixed() {
                // Below a picture there is often a line already.
                let below = doc.blocks.get(i + 1).filter(|b| !b.kind.solid()).map(|b| b.id);
                if let Some(next) = below.filter(|_| right.text.is_empty() && last.kind != Kind::Rule) {
                    return doc.step(i, 1, after, Sel::caret(next, 0), now);
                }
                let mut tail = right;
                tail.kind = Kind::Text;
                after.push(tail);
                let sel = Sel::caret(after[after.len() - 1].id, 0);
                return doc.step(i, 1, after, sel, now);
            }
            let sel = Sel::caret(last.id, last.text.len());
            last.push(&right);
            doc.step(i, 1, after, sel, now);
        });
    }

    pub fn undo(&mut self) -> bool {
        self.replay(true)
    }

    pub fn redo(&mut self) -> bool {
        self.replay(false)
    }

    fn replay(&mut self, back: bool) -> bool {
        let Some(group) = (if back { &self.undo } else { &self.redo }).last().map(|s| s.group) else { return false };
        let mut did = false;
        while let Some(mut s) = (if back { &mut self.undo } else { &mut self.redo }).pop_if(|s| s.group == group) {
            if s.loose && !self.tighten(&mut s, back) {
                continue;
            }
            did = true;
            let (gone, new, sel) = if back { (&s.after, &s.before, s.sel_before) } else { (&s.before, &s.after, s.sel_after) };
            self.put(s.at, gone.len(), new);
            // A step made without a caret has none to go back to.
            let there = self.find(sel.anchor.id).is_some() && self.find(sel.head.id).is_some();
            let near = &self.blocks[s.at.min(self.blocks.len() - 1)];
            let sel = if there { sel } else { Sel::caret(near.id, near.edit.text.len()) };
            self.select(sel, false);
            if back { &mut self.redo } else { &mut self.undo }.push(s);
        }
        self.seal();
        // All of that was undone by what somebody else did, so it is the step before that one.
        did || self.replay(back)
    }

    /// Finds out what a step means in the note as it is now, after somebody else changed it. False when there is
    /// nothing left of it to do.
    fn tighten(&self, s: &mut Step, back: bool) -> bool {
        let (from, to) = if back { (&s.after, &s.before) } else { (&s.before, &s.after) };
        let was: HashMap<u64, &Data> = from.iter().map(|d| (d.id, d)).collect();
        let goes: HashMap<u64, &Data> = to.iter().map(|d| (d.id, d)).collect();
        let now = self.data();
        let mut new: Vec<Data> = Vec::with_capacity(now.len() + to.len());
        for d in &now {
            match (was.get(&d.id), goes.get(&d.id)) {
                (Some(a), Some(b)) => new.push(if a == b { d.clone() } else { redone(a, b, d) }),
                // One that this step made goes, unless somebody else wrote in it.
                (Some(a), None) if a.text == d.text => {}
                _ => new.push(d.clone()),
            }
        }
        for (i, d) in to.iter().enumerate().filter(|(_, d)| !was.contains_key(&d.id)) {
            if new.iter().any(|x| x.id == d.id) {
                continue;
            }
            let before = to[..i].iter().rev().find_map(|b| new.iter().position(|x| x.id == b.id));
            let after = to[i + 1..].iter().find_map(|b| new.iter().position(|x| x.id == b.id));
            let at = before.map(|b| b + 1).or(after).unwrap_or(s.at.min(new.len()));
            new.insert(at, d.clone());
        }
        if new.is_empty() || new.iter().skip(1).any(|d| d.kind == Kind::Title) || new[0].kind != Kind::Title {
            return false;
        }
        let a = now.iter().zip(&new).take_while(|(x, y)| x == y).count();
        if a == now.len() && a == new.len() {
            return false;
        }
        let b = now[a..].iter().rev().zip(new[a..].iter().rev()).take_while(|(x, y)| x == y).count();
        let (was, new) = (now[a..now.len() - b].to_vec(), new[a..new.len() - b].to_vec());
        s.at = a;
        (s.before, s.after) = if back { (new, was) } else { (was, new) };
        s.loose = false;
        true
    }

    /// The note with every step taken back, worked out without touching it; or the first step that
    /// doesn't find the blocks it left.
    #[doc(hidden)]
    pub fn before_all(&self) -> Result<Vec<Data>, String> {
        let mut now = self.data();
        for (n, s) in self.undo.iter().enumerate().rev() {
            let r = s.at..s.at + s.after.len();
            let same = |a: &Data, b: &Data| a.id == b.id && a.kind == b.kind && a.text == b.text;
            if !now.get(r.clone()).is_some_and(|b| b.iter().zip(&s.after).all(|(a, b)| same(a, b))) {
                return Err(format!("step {n} of {}: at {}, {:?} to {:?}", self.undo.len(), s.at, s.before, s.after));
            }
            now.splice(r, s.before.iter().cloned());
        }
        Ok(now)
    }

    // Saving.

    pub fn has_changes(&self) -> bool {
        !self.frozen && (!self.dirty.is_empty() || !self.removed.is_empty())
    }

    /// What changed since this was last asked.
    pub fn take_changes(&mut self) -> Changes {
        if self.frozen {
            return Changes::default();
        }
        if self.has_changes() {
            self.dirty.extend(self.extra.take());
        }
        let dirty = std::mem::take(&mut self.dirty);
        let mut at: Vec<usize> = dirty.iter().filter_map(|id| self.find(*id)).collect();
        at.sort_unstable();
        Changes {
            written: at.into_iter().map(|i| (self.blocks[i].data(), self.blocks[i].pos)).collect(),
            removed: std::mem::take(&mut self.removed).into_iter().collect(),
        }
    }
}

/// Where `n` new blocks go between two places: the first, and the step to the next. Each neighbour says whether it
/// was made just now by the same person.
///
/// What somebody writes in one go is close together, at a place of its own between the blocks that were there. When
/// two people write at the same place without hearing of each other, their lines come one after the other and not
/// mixed, but for a few times in a thousand.
fn room(lo: Option<(f64, bool)>, hi: Option<(f64, bool)>, n: usize) -> (f64, f64) {
    let (a, b) = match (lo, hi) {
        (Some(a), Some(b)) => (a.0, b.0),
        (Some(a), None) => (a.0, a.0 + 1.0),
        (None, Some(b)) => (b.0 - 1.0, b.0),
        (None, None) => return (1.0, 1.0),
    };
    let (wide, many) = (b - a, n as f64 + 1.0);
    let step = (wide / 4096.0).min(wide / (4.0 * many));
    match (lo, hi) {
        (Some((_, true)), _) => (a + step, step),
        (_, Some((_, true))) => (b - step * n as f64, step),
        _ => {
            let some = RandomState::new().hash_one(n) as f64 / u64::MAX as f64;
            (a + wide * (0.05 + 0.65 * some), step)
        }
    }
}

/// Where a place in `was` is in `now`, when words around it changed.
pub(crate) fn moved(was: &str, now: &str, at: usize) -> usize {
    let (head, tail) = around(was, now);
    let at = floor(was, at);
    if at <= head {
        return at;
    }
    if at >= was.len() - tail {
        return at + now.len() - was.len();
    }
    // Between two changes: the longest words that are still there tell on which side of them it is.
    let (a, b) = (&was[head..was.len() - tail], &now[head..now.len() - tail]);
    match longest(a, b) {
        Some((x, y, _)) if at - head <= x => head + moved(&a[..x], &b[..y], at - head),
        Some((x, y, n)) if at - head >= x + n => head + y + n + moved(&a[x + n..], &b[y + n..], at - head - x - n),
        Some((x, y, _)) => at - x + y,
        None => floor(now, at.min(now.len() - tail)),
    }
}

/// The longest run of letters that both have: where it begins in each, and how many bytes it has.
fn longest(a: &str, b: &str) -> Option<(usize, usize, usize)> {
    // Enough for a paragraph that two people write in. More isn't worth the wait.
    if a.len() * b.len() > 1_000_000 {
        return None;
    }
    let (x, y): (Vec<(usize, char)>, Vec<(usize, char)>) = (a.char_indices().collect(), b.char_indices().collect());
    let mut best = (0, 0, 0);
    let mut row = vec![0usize; y.len() + 1];
    for (i, c) in &x {
        let mut left = 0;
        for (k, (j, d)) in y.iter().enumerate() {
            let up = row[k + 1];
            row[k + 1] = if c == d { left + c.len_utf8() } else { 0 };
            left = up;
            if row[k + 1] > best.2 {
                best = (i + c.len_utf8() - row[k + 1], j + d.len_utf8() - row[k + 1], row[k + 1]);
            }
        }
    }
    (best.2 > 0).then_some(best)
}

/// How many bytes at the start and at the end of both are the same.
fn around(was: &str, now: &str) -> (usize, usize) {
    let head = was.char_indices().zip(now.chars()).take_while(|((_, a), b)| a == b).map(|((i, a), _)| i + a.len_utf8()).last().unwrap_or(0);
    let tail = was[head..].chars().rev().zip(now[head..].chars().rev()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum();
    (head, tail)
}

/// `here` with the step from `from` to `to` made in it, where somebody else changed it since it was `from`.
fn redone(from: &Data, to: &Data, here: &Data) -> Data {
    let mut out = here.clone();
    if here.kind == from.kind {
        out.kind = to.kind;
    }
    if here.text == from.text {
        (out.text, out.marks) = (to.text.clone(), if here.marks == from.marks { to.marks.clone() } else { here.marks.clone() });
    } else if from.text != to.text {
        let (head, tail) = around(&from.text, &to.text);
        let (a, b) = (moved(&from.text, &here.text, head), moved(&from.text, &here.text, from.text.len() - tail));
        let (a, b) = (a.min(b), a.max(b));
        let new = &to.text[head..to.text.len() - tail];
        out.text.replace_range(a..b, new);
        let by = |at: usize| if at <= a { at } else if at >= b { at - b + a + new.len() } else { a };
        out.marks = here.marks.iter().map(|m| MarkRange::new(by(m.start)..by(m.end), m.mark.clone())).collect();
    }
    let len = out.text.len();
    let text = std::mem::take(&mut out.text);
    out.marks.retain_mut(|m| {
        (m.start, m.end) = (floor(&text, m.start), floor(&text, m.end.min(len)));
        m.start < m.end
    });
    out.text = text;
    out.with_kind_kept()
}

/// `at`, moved back to the start of the character it is in.
fn floor(s: &str, at: usize) -> usize {
    let mut at = at.min(s.len());
    while !s.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// The caret has just typed the first letter of a word.
fn new_word(s: &str, at: usize) -> bool {
    let mut back = s[..at.min(s.len())].chars().rev();
    back.next().is_some_and(|c| !c.is_whitespace()) && back.next().is_some_and(char::is_whitespace)
}

/// What was put into `was` to make `now`.
fn inserted(was: &str, now: &str) -> String {
    let head = was.char_indices().zip(now.chars()).take_while(|((_, a), b)| a == b).map(|((i, a), _)| i + a.len_utf8()).last().unwrap_or(0);
    let tail = was[head..].chars().rev().zip(now[head..].chars().rev()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum::<usize>();
    now[head..now.len() - tail].to_owned()
}
