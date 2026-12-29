//! Tables in a note.
//!
//! Every cell is a block of its own, `Kind::Cell`, and they follow each other row by row. So words in a cell are
//! undone, saved, searched, linked and selected as words anywhere else. What is special is here: a table is always
//! whole, each row has as many cells as the first one, and the first cell of a heading row starts a table.
//!
//! The headings are the first row, or the first column when the table is a list of facts: `side`, in every cell of it.

use rune::{Cursor, El, Tx, el, icon, row};

use crate::app::App;
use crate::doc::{Block, Data, Doc, Kind, Sel};
use crate::library::Undo;
use crate::menu::line;
use crate::popup::{self, At, Menu, act, list};
use crate::theme::Theme;
use crate::{editor, icons, pictures};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Cell {
    /// Cells in a row.
    pub cols: u8,
    pub col: u8,
    /// In the first row.
    pub head: bool,
    /// The headings of this table are its first column.
    pub side: bool,
}

impl Cell {
    fn starts(self) -> bool {
        self.head && self.col == 0
    }

    /// Whether this one is a heading.
    pub fn names(self) -> bool {
        if self.side { self.col == 0 } else { self.head }
    }
}

pub const MOST_COLS: usize = 24;

fn cell(k: Kind) -> Option<Cell> {
    if let Kind::Cell(c) = k { Some(c) } else { None }
}

/// Where a table is among the blocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Table {
    pub at: usize,
    pub cols: usize,
    pub rows: usize,
    pub side: bool,
}

impl Table {
    pub fn end(self) -> usize {
        self.at + self.cols * self.rows
    }

    /// The row and column of block `i`.
    pub fn place(self, i: usize) -> (usize, usize) {
        ((i - self.at) / self.cols, (i - self.at) % self.cols)
    }
}

/// Blocks for rows of cells, short rows filled up.
fn lay(mut rows: Vec<Vec<Data>>, side: bool) -> Vec<Data> {
    let cols = rows.iter().map(Vec::len).max().unwrap_or(0).clamp(1, MOST_COLS);
    for r in &mut rows {
        // Nothing is thrown away: what has no column of its own goes into the last one.
        while r.len() > cols {
            let extra = r.pop().expect("more than one");
            let last = r.last_mut().expect("at least one");
            if !extra.text.is_empty() {
                last.text.push_str(" ");
                last.text.push_str(&extra.text);
            }
        }
        r.resize_with(cols, || Data::new(Kind::Text, ""));
    }
    rows.into_iter().enumerate().flat_map(|(n, r)| r.into_iter().enumerate().map(move |(c, d)| {
        d.with_kind(Kind::Cell(Cell { cols: cols as u8, col: c as u8, head: n == 0, side }))
    })).collect()
}

/// A table of plain words, the first row its headings.
pub fn table(rows: Vec<Vec<Data>>) -> Vec<Data> {
    lay(rows, false)
}

/// The same with the headings on the left: what something is, and then the fact.
pub fn facts(rows: Vec<Vec<Data>>) -> Vec<Data> {
    lay(rows, true)
}

/// The first lines in Markdown of a table with its headings on the left. There a table always has a heading row, so
/// this one is empty.
pub fn no_heads(cols: u8) -> String {
    let n = cols as usize;
    format!("|{}\n|{}\n", "  |".repeat(n), " --- |".repeat(n))
}

/// Runs of cells, some of them cut out of the middle of a table, as whole tables. One cell alone is only words.
pub fn whole(blocks: Vec<Data>) -> Vec<Data> {
    if !blocks.iter().any(|d| cell(d.kind).is_some()) {
        return blocks;
    }
    let mut out = Vec::with_capacity(blocks.len());
    let mut it = blocks.into_iter().peekable();
    while let Some(d) = it.next() {
        let Some(first) = cell(d.kind) else {
            out.push(d);
            continue;
        };
        let mut rows = vec![Vec::new()];
        rows[0].resize_with(first.col as usize, || Data::new(Kind::Text, ""));
        rows[0].push(d);
        while let Some(d) = it.next_if(|d| cell(d.kind).is_some_and(|c| !c.starts())) {
            if cell(d.kind).is_some_and(|c| c.col == 0) {
                rows.push(Vec::new());
            }
            rows.last_mut().expect("a row").push(d);
        }
        if rows.len() == 1 && rows[0].iter().filter(|d| cell(d.kind).is_some()).count() == 1 {
            out.extend(rows.remove(0).pop().map(|d| d.with_kind(Kind::Text)));
            continue;
        }
        out.extend(lay(rows, first.side));
    }
    out
}

impl Doc {
    /// The table that block `i` is in.
    pub fn table(&self, i: usize) -> Option<Table> {
        let at = |i: usize| self.blocks().get(i).and_then(|b| cell(b.kind));
        let cols = at(i)?.cols.max(1) as usize;
        let mut from = i;
        while !at(from).is_some_and(Cell::starts) && from > 0 && at(from - 1).is_some() {
            from -= 1;
        }
        let mut end = i + 1;
        while at(end).is_some_and(|c| !c.starts()) {
            end += 1;
        }
        Some(Table { at: from, cols, rows: (end - from) / cols, side: at(from).is_some_and(|c| c.side) })
    }

    /// The table the caret is in, and the row and column it is at.
    pub fn table_here(&self) -> Option<(Table, usize, usize)> {
        let i = self.find(self.focus()?)?;
        let t = self.table(i)?;
        let (r, c) = t.place(i);
        Some((t, r, c))
    }

    fn rows(&self, t: Table) -> Vec<Vec<Data>> {
        self.blocks()[t.at..t.end()].chunks(t.cols).map(|r| r.iter().map(Block::data).collect()).collect()
    }

    fn set_rows(&mut self, t: Table, rows: Vec<Vec<Data>>, to: (usize, usize), now: f64) {
        let new = lay(rows, t.side);
        let cols = cell(new[0].kind).map_or(1, |c| c.cols as usize);
        let d = &new[(to.0 * cols + to.1).min(new.len() - 1)];
        let sel = Sel::caret(d.id, d.text.len());
        self.seal();
        self.step(t.at, t.end() - t.at, new, sel, now);
        self.seal();
    }

    /// Table `t` without rows `gone`, or nothing when that is all of them.
    pub(crate) fn without_rows(&self, t: Table, gone: std::ops::RangeInclusive<usize>) -> Vec<Data> {
        let rows: Vec<_> = self.rows(t).into_iter().enumerate().filter(|(n, _)| !gone.contains(n)).map(|(_, r)| r).collect();
        if rows.is_empty() { Vec::new() } else { lay(rows, t.side) }
    }

    /// Puts rows of cells into table `t` before its row `at`.
    pub(crate) fn insert_rows(&mut self, t: Table, at: usize, new: Vec<Data>, now: f64) {
        let wide = new.first().and_then(|d| cell(d.kind)).map_or(1, |c| c.cols.max(1) as usize);
        let mut rows = self.rows(t);
        for (n, r) in new.chunks(wide).enumerate() {
            rows.insert(at + n, r.to_vec());
        }
        self.set_rows(t, rows, (at, 0), now);
    }

    pub fn add_row(&mut self, below: bool, now: f64) {
        let Some((t, r, c)) = self.table_here() else { return };
        let mut rows = self.rows(t);
        let at = r + usize::from(below);
        rows.insert(at, (0..t.cols).map(|_| Data::new(Kind::Text, "")).collect());
        self.set_rows(t, rows, (at, c), now);
    }

    pub fn add_col(&mut self, after: bool, now: f64) {
        let Some((t, r, c)) = self.table_here() else { return };
        if t.cols >= MOST_COLS {
            return;
        }
        let mut rows = self.rows(t);
        let at = c + usize::from(after);
        rows.iter_mut().for_each(|r| r.insert(at, Data::new(Kind::Text, "")));
        self.set_rows(t, rows, (r, at), now);
    }

    pub fn remove_row(&mut self, now: f64) {
        let Some((t, r, c)) = self.table_here() else { return };
        if t.rows == 1 {
            return self.remove_table(now);
        }
        let mut rows = self.rows(t);
        rows.remove(r);
        let to = (r.min(rows.len() - 1), c);
        self.set_rows(t, rows, to, now);
    }

    pub fn remove_col(&mut self, now: f64) {
        let Some((t, r, c)) = self.table_here() else { return };
        if t.cols == 1 {
            return self.remove_table(now);
        }
        let mut rows = self.rows(t);
        rows.iter_mut().for_each(|r| { r.remove(c); });
        self.set_rows(t, rows, (r, c.min(t.cols - 2)), now);
    }

    /// The headings go from the first row to the first column, or back.
    pub fn turn_heads(&mut self, now: f64) {
        let Some((t, r, c)) = self.table_here() else { return };
        self.set_rows(Table { side: !t.side, ..t }, self.rows(t), (r, c), now);
    }

    /// Leaves an empty line where the table was.
    pub fn remove_table(&mut self, now: f64) {
        let Some((t, ..)) = self.table_here() else { return };
        let line = Data::new(Kind::Text, "");
        let sel = Sel::caret(line.id, 0);
        self.seal();
        self.step(t.at, t.end() - t.at, vec![line], sel, now);
        self.seal();
    }

    /// Tab and Shift Tab. False outside a table. Tab in the last cell makes a new row.
    pub fn next_cell(&mut self, back: bool, now: f64) -> bool {
        let Some(i) = self.focus().and_then(|id| self.find(id)) else { return false };
        let Some(t) = self.table(i) else { return false };
        if !back && i + 1 == t.end() {
            let mut rows = self.rows(t);
            rows.push((0..t.cols).map(|_| Data::new(Kind::Text, "")).collect());
            self.set_rows(t, rows, (t.rows, 0), now);
        } else if !back || i > t.at {
            self.end_of(if back { i - 1 } else { i + 1 });
        }
        true
    }

    fn end_of(&mut self, i: usize) {
        let b = &self.blocks()[i];
        let sel = Sel::caret(b.id, b.edit.text.len());
        self.seal();
        self.clear_range();
        self.select(sel, false);
    }

    /// Return in a cell goes to the one below, and from the last row to the line under the table.
    pub(crate) fn enter_cell(&mut self, i: usize, t: Table, now: f64) {
        if i + t.cols < t.end() {
            return self.end_of(i + t.cols);
        }
        match self.blocks().get(t.end()).filter(|b| !b.kind.fixed()).map(|b| b.id) {
            Some(id) => {
                self.seal();
                self.select(Sel::caret(id, 0), false);
            }
            None => self.add_line_after(self.blocks()[i].id, now),
        }
    }

    /// Backspace at the start of cell `i`: an empty table goes, an empty row goes, and nothing else does.
    pub(crate) fn backspace_cell(&mut self, i: usize, t: Table, now: f64) {
        let empty = |b: &[Block]| b.iter().all(|b| b.edit.text.is_empty());
        let (r, c) = t.place(i);
        let first = t.at + r * t.cols;
        if empty(&self.blocks()[t.at..t.end()]) {
            self.remove_table(now);
        } else if c == 0 && r > 0 && empty(&self.blocks()[first..first + t.cols]) {
            let mut rows = self.rows(t);
            rows.remove(r);
            self.set_rows(t, rows, (r - 1, t.cols - 1), now);
        }
    }

    /// Takes away a selection that touches a table: words go, cells stay, and a table that is wholly inside a longer
    /// selection goes too.
    pub(crate) fn delete_across(&mut self, a: (usize, usize), b: (usize, usize), now: f64) {
        let (mut ta, mut tb) = (self.table(a.0), self.table(b.0));
        if ta != tb {
            ta = ta.filter(|t| a != (t.at, 0));
            tb = tb.filter(|t| b != (t.end() - 1, self.blocks()[b.0].edit.text.len()));
        }
        let kept = |i: usize| [ta, tb].into_iter().flatten().any(|t| (t.at..t.end()).contains(&i));
        let mut after = Vec::new();
        let mut caret = None;
        for i in a.0..=b.0 {
            let d = self.blocks()[i].data();
            let len = d.text.len();
            let left = if i == a.0 { d.slice(0..a.1) } else { d.slice(0..0) };
            let right = if i == b.0 { d.slice(b.1..len) } else { d.slice(len..len) };
            let was_cell = cell(d.kind).is_some();
            // Lines at the ends stay while something of them does. The first is where the caret goes.
            let line = !was_cell && ((i == a.0 && (a.1 > 0 || !d.kind.solid())) || (i == b.0 && b.1 < len));
            if i > 0 && !kept(i) && !line {
                continue;
            }
            let mut new = left;
            new.id = d.id;
            if caret.is_none() {
                caret = Some(Sel::caret(d.id, new.text.len()));
            }
            new.push(&right);
            after.push(new);
        }
        let sel = caret.unwrap_or_else(|| {
            let line = Data::new(Kind::Text, "");
            let sel = Sel::caret(line.id, 0);
            after.push(line);
            sel
        });
        self.step(a.0, b.0 - a.0 + 1, after, sel, now);
    }

    /// Pastes `new` with the caret in cell `i`: a table fills the cells from there on, words go into the cell, and
    /// anything a cell can't hold goes below the table.
    pub(crate) fn paste_in_cell(&mut self, i: usize, at: usize, new: Vec<Data>, now: f64) {
        let Some(t) = self.table(i) else { return };
        if new.iter().any(|d| d.kind.solid()) || new.iter().any(|d| cell(d.kind).is_some()) && new.iter().any(|d| cell(d.kind).is_none()) {
            let mut new = new;
            let below = self.blocks().get(t.end()).filter(|b| !b.kind.fixed()).map(|b| b.id);
            let sel = below.map(|id| Sel::caret(id, 0)).unwrap_or_else(|| {
                let line = Data::new(Kind::Text, "");
                let sel = Sel::caret(line.id, 0);
                new.push(line);
                sel
            });
            return self.step(t.end(), 0, new, sel, now);
        }
        if let Some(c) = cell(new[0].kind) {
            let (r0, c0) = t.place(i);
            let mut rows = self.rows(t);
            let wide = (c0 + c.cols as usize).min(MOST_COLS).max(t.cols);
            rows.iter_mut().for_each(|r| r.resize_with(wide, || Data::new(Kind::Text, "")));
            let mut last = (r0, c0);
            for (n, r) in new.chunks(c.cols.max(1) as usize).enumerate() {
                if r0 + n == rows.len() {
                    rows.push((0..wide).map(|_| Data::new(Kind::Text, "")).collect());
                }
                for (m, d) in r.iter().enumerate().take(wide - c0) {
                    let to = &mut rows[r0 + n][c0 + m];
                    (to.text, to.marks) = (d.text.clone(), d.marks.clone());
                    last = (r0 + n, c0 + m);
                }
            }
            return self.set_rows(t, rows, last, now);
        }
        let d = self.blocks()[i].data();
        let mut into = d.slice(0..at);
        into.id = d.id;
        for (n, x) in new.iter().enumerate() {
            if n > 0 {
                into.push(&Data::new(Kind::Text, "\n"));
            }
            into.push(x);
        }
        let sel = Sel::caret(d.id, into.text.len());
        into.push(&d.slice(at..d.text.len()));
        self.step(i, 1, vec![into], sel, now);
    }

    /// Puts an empty table in place of `d`, whose words `left` stay above it. The caret goes to its first cell.
    pub(crate) fn insert_table(&mut self, i: usize, left: Data, now: f64) {
        let empty = || Data::new(Kind::Text, "");
        let cells = lay((0..3).map(|_| vec![empty(), empty()]).collect(), false);
        let sel = Sel::caret(cells[0].id, 0);
        let mut after = if left.text.trim().is_empty() { Vec::new() } else { vec![left] };
        after.extend(cells);
        // There is always a line to go on with.
        if self.blocks().get(i + 1).is_none_or(|b| b.kind.fixed()) {
            after.push(empty());
        }
        self.step(i, 1, after, sel, now);
    }
}

// Showing.

/// The row that begins with block `i`. The other cells of the row draw nothing themselves.
pub fn view(s: &App, t: Theme, i: usize, c: Cell, field: impl Fn(usize, &Block) -> El) -> El {
    if c.col > 0 {
        return el();
    }
    let blocks = s.doc.blocks();
    let cells: Vec<(usize, &Block)> = (i..i + c.cols as usize).filter_map(|j| Some((j, blocks.get(j)?))).collect();
    let mut r = row().w_full().items_stretch().border_sides([if c.head && !c.side { 1.0 } else { 0.0 }, 0.0, 1.0, 0.0], t.hair);
    // What a fact is about needs only as much room as its longest name, so that the fact is close to it.
    let names = c.side.then(|| s.doc.table(i)).flatten().filter(|t| t.cols > 1).map(|n| {
        let most = (n.at..n.end()).step_by(n.cols).map(|j| blocks[j].edit.text.lines().map(|l| l.chars().count()).max().unwrap_or(0)).max().unwrap_or(0);
        (most as f32 * t.words(Kind::Cell(c)).size * 0.56 + 20.0).round().clamp(72.0, if t.phone { 118.0 } else { 200.0 })
    });
    let here = s.picked.is_none() && cells.iter().any(|(_, b)| s.doc.focus() == Some(b.id));
    for (j, b) in cells {
        let id = b.id;
        let place = el().key(format!("cell{id:x}")).min_w(0.0);
        let place = match names { Some(w) if j == i => place.w(w).min_w(w), _ => place.grow(1.0).flex_basis(0.0) };
        r = r.child(place.py(if c.side { 6.0 } else { 9.0 }).pr(12.0).cursor(Cursor::Text)
            // Beside the words, or under them in a row that is taller.
            .on_press(move |s: &mut App, tx: &mut Tx| {
                let Some(end) = s.doc.get(id).map(|b| b.edit.text.len()) else { return };
                s.picked = None;
                s.doc.caret(id, end);
                editor::after(s, None, tx);
            })
            .child(field(j, b)));
    }
    let open = matches!(s.menu, Some(Menu::Table { .. }));
    let more = (here && !s.reads()).then(|| {
        let b = el().key("table-menu").absolute(pictures::column(s, t) + if t.phone { -36.0 } else { 1.0 }, if t.phone { 1.0 } else { 7.0 }).size(if t.phone { 38.0 } else { 26.0 }, if t.phone { 38.0 } else { 26.0 }).radius(6.0).center().hover_fill(t.wash)
            .role("button").label("Rows and columns").help("Rows and columns").focusable(true).focus_ring(2.0, 0.0, t.ink)
            .on_press(|s: &mut App, tx: &mut Tx| popup::open(s, Menu::Table { at: At::Key("table-menu".into()) }, tx))
            .child(icon(&icons::MORE, 16.0).color(t.soft));
        if open { b.fill(t.wash).expanded(true) } else { b }
    });
    el().w_full().child(r).children(more)
}

pub fn menu(s: &App, t: Theme) -> Option<El> {
    let (at, r, _) = s.doc.table_here()?;
    let add = |key, i, name, f: fn(&mut Doc, f64)| act(key, i, name, t, move |s: &mut App, tx: &mut Tx| {
        f(&mut s.doc, tx.clock());
        editor::after(s, None, tx);
    });
    let gone = |key, name, said: &'static str, f: fn(&mut Doc, f64)| act(key, &icons::TRASH, name, t, move |s: &mut App, tx: &mut Tx| {
        f(&mut s.doc, tx.clock());
        editor::after(s, None, tx);
        s.say(said, Some(Undo::Words), tx);
    });
    Some(list(t, "Rows and columns")
        // Above the headings there is no place for a row.
        .children((r > 0 || at.side).then(|| add("t-above", &icons::ROW_ABOVE, "Add row above", |d, now| d.add_row(false, now))))
        .child(add("t-below", &icons::ROW_BELOW, "Add row below", |d, now| d.add_row(true, now)))
        .child(add("t-before", &icons::COL_BEFORE, "Add column before", |d, now| d.add_col(false, now)))
        .child(add("t-after", &icons::COL_AFTER, "Add column after", |d, now| d.add_col(true, now)))
        .child(line(t))
        .child(add("t-heads", if at.side { &icons::ROW_ABOVE } else { &icons::COL_BEFORE }, if at.side { "Headings on top" } else { "Headings on the left" }, |d, now| d.turn_heads(now)))
        .child(line(t))
        .child(gone("t-row", "Remove row", "Row removed", |d, now| d.remove_row(now)))
        .child(gone("t-col", "Remove column", "Column removed", |d, now| d.remove_col(now)))
        .child(gone("t-table", "Remove table", "Table removed", |d, now| d.remove_table(now))))
}
