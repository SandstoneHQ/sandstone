//! Boards on the screen: columns beside each other with cards that are dragged. Kanban, plugins, a board in a note and
//! the picture of one all come through here. A plugin only says what is in which column, so a board with hundreds of
//! cards is as quick as any other page.

use std::collections::HashMap;

use rune::{Color, El, Tx, col, el, icon, row, text};

use super::kanban::{self, Board};
use super::{Drop, On, dot, own_key};
use crate::app::App;
use crate::drag::{self, What};
use crate::library::title;
use crate::pieces::draw::{self, Ears};
use crate::pieces::{Is, Piece, Slot};
use crate::plug;
use crate::plug::view::Ear;
use crate::popup::{self, At, Menu};
use crate::stage::{Column, Stage, ring};
use crate::store::Head;
use crate::theme::{self, Theme};
use crate::{icons, pictures, ui, when};

/// So many cards of a column are drawn before somebody asks for all.
const MOST: usize = 60;
/// So many in a note, where there are words under the board.
const FEW: usize = 6;
const GAP: f32 = 10.0;
const PAD: f32 = 12.0;

#[derive(Clone, Copy)]
enum Card<'a> {
    Note(&'a Head),
    /// One that a plugin drew, by its number.
    Own(u64, &'a Piece),
}

impl Card<'_> {
    fn num(&self) -> u64 {
        match self { Card::Note(h) => h.id, Card::Own(n, _) => *n }
    }
}

struct Lane<'a> {
    id: &'a str,
    name: &'a str,
    stage: Option<Stage>,
    cards: Vec<Card<'a>>,
    /// What a plugin said about it.
    piece: Option<&'a Piece>,
}

pub struct Lanes<'a> {
    folder: Option<u64>,
    all: Vec<Lane<'a>>,
    ear: Option<&'a Ear>,
    marks: HashMap<u64, Marks>,
}

/// What a note says of itself on its card, beside its day and its people.
#[derive(Clone, Copy, Default)]
pub struct Marks {
    /// Its checkboxes that are done, and all of them.
    pub done: usize,
    pub tasks: usize,
    /// Comments that nobody has closed, with their answers.
    pub said: usize,
}

/// Worked out once for a board, not again for each card.
fn marks(s: &App, all: &[Lane]) -> HashMap<u64, Marks> {
    let mut out: HashMap<u64, Marks> = all.iter().flat_map(|l| &l.cards).filter_map(|c| if let Card::Note(h) = c { Some((h.id, Marks::default())) } else { None }).collect();
    if out.is_empty() { return out }
    for (note, m) in &mut out { if let Some(n) = s.apps.tasks.boxes.get(note) { (m.done, m.tasks) = *n } }
    crate::remarks::each(s, |note| if let Some(m) = out.get_mut(&note) { m.said += 1 });
    out
}

/// The board of a folder.
pub fn of_notes<'a>(s: &App, b: &'a Board) -> Lanes<'a> {
    let all: Vec<Lane> = b.lanes.iter().map(|l| Lane { id: &l.column.id, name: &l.column.name, stage: Some(l.column.stage), cards: l.cards.iter().map(|h| Card::Note(h)).collect(), piece: None }).collect();
    Lanes { folder: b.folder, marks: marks(s, &all), all, ear: None }
}

/// The one that a plugin drew. Notes that it may not read, or that are gone, are left out.
pub fn of_piece<'a>(s: &'a App, p: &'a Piece, ear: &'a Ear) -> Lanes<'a> {
    let folder = if let Is::Board { folder } = &p.is { *folder } else { None };
    let kinds = || p.kids.iter().filter_map(|k| if let Is::Lane { name, stage, cards } = &k.is { Some((k, name, *stage, cards)) } else { None });
    // Looked up one by one, a long board would go through all notes for each card.
    let all: HashMap<u64, &Head> = if kinds().any(|k| k.3.iter().any(|c| matches!(c, Slot::Note(_)))) { s.notes.iter().filter(|h| h.trashed.is_none()).map(|h| (h.id, h)).collect() } else { HashMap::new() };
    let (who, own) = (plug::who(&ear.id), plug::app_of(&ear.id).is_some());
    let sees = |h: &&Head| own || s.note_level(&who, h) >= crate::agents::Level::Read;
    let all = kinds().map(|(k, name, stage, cards)| Lane { id: &k.key, name, stage, piece: Some(k), cards: cards.iter().filter_map(|c| match c {
        Slot::Note(n) => all.get(n).copied().filter(sees).map(Card::Note),
        Slot::Own(i) => k.kids.get(*i).map(|p| Card::Own(ear.num(&p.drag), p)),
    }).collect() }).collect();
    Lanes { folder, marks: HashMap::new(), all, ear: Some(ear) }
}

/// The same, to be drawn.
fn with_marks<'a>(s: &App, b: Lanes<'a>) -> Lanes<'a> {
    Lanes { marks: marks(s, &b.all), ..b }
}

/// The plugin that drew the board on this page or in this block of the open note.
fn from(s: &App, block: Option<u64>) -> Option<Ear> {
    let id = match block {
        None => s.plugs.by(s.plug_page()?)?.about.id.clone(),
        Some(b) => plug::split(&s.doc.get(b).filter(|b| b.kind == crate::doc::Kind::Plug)?.edit.text).0.to_owned(),
    };
    s.plugs.get(&id)?.board(block)?;
    Some(Ear::new(id, block, false))
}

/// The page that is open is a board.
pub fn on_page(s: &App) -> bool {
    !s.in_notes() && from(s, None).is_some()
}

/// Cards and projects say how many of their tasks are done, so a tick in a note over the page, or on another device, is read at once.
pub fn poll(s: &mut App) {
    let rows = || s.plug_page().and_then(|n| s.plugs.by(n)).is_some_and(|p| p.notes(None).is_some());
    if !s.notes_page() && (from(s, None).is_some() || rows()) || matches!(s.apps.page, super::Page::Project(_)) { s.keep_tasks() }
}

/// This card is on the board that a plugin drew in this block.
pub fn has(s: &App, block: u64, card: u64) -> bool {
    from(s, Some(block)).and_then(|e| Some(of_piece(s, s.plugs.get(&e.id)?.board(Some(block))?, &e).all.iter().any(|l| l.cards.iter().any(|c| c.num() == card)))).unwrap_or(false)
}

/// Puts a card in a column, above another one or last.
pub fn put(s: &mut App, block: Option<u64>, card: u64, lane: usize, before: Option<u64>, tx: &mut Tx) {
    let Some(ear) = from(s, block) else { return kanban::put_in(s, block, card, lane, before, tx) };
    let Some(p) = s.plugs.get(&ear.id).and_then(|p| p.board(block)) else { return };
    let b = of_piece(s, p, &ear);
    let name = |c: &Card| match c { Card::Note(h) => format!("{:x}", h.id), Card::Own(_, p) => p.drag.clone() };
    let Some(l) = b.all.get(lane) else { return };
    let Some((was, c)) = b.all.iter().enumerate().find_map(|(i, l)| Some((i, l.cards.iter().find(|c| c.num() == card)?))) else { return };
    let rest: Vec<&Card> = l.cards.iter().filter(|c| c.num() != card).collect();
    let at = before.and_then(|b| rest.iter().position(|c| c.num() == b)).unwrap_or(rest.len());
    if was == lane && l.cards.iter().position(|c| c.num() == card) == Some(at) { return }
    let (what, on, before) = (name(c), l.id.to_owned(), rest.get(at).map(|c| name(c)));
    // It lies there at once, and the plugin says where it stays.
    s.plugs.moved(&ear.id, block, &what, lane, before.as_deref());
    let mut more = vec![("what", what.as_str()), ("on", on.as_str())];
    if let Some(b) = &before { more.push(("before", b)) }
    plug::tell(s, &ear.id, block, "drop", &more, tx.clock());
}

// What the keys do.

/// The column of the card with the keyboard, its place there, and the cards of each column.
fn here(s: &App, card: u64) -> Option<(usize, usize, Vec<Vec<u64>>)> {
    let ear = from(s, None)?;
    let b = of_piece(s, s.plugs.get(&ear.id)?.board(None)?, &ear);
    let all: Vec<Vec<u64>> = b.all.iter().map(|l| l.cards.iter().map(Card::num).collect()).collect();
    let (i, at) = all.iter().enumerate().find_map(|(i, l)| Some((i, l.iter().position(|c| *c == card)?)))?;
    Some((i, at, all))
}

/// To the column `by` further on, where it goes last.
pub fn shift(s: &mut App, card: u64, by: isize, tx: &mut Tx) -> bool {
    let Some((lane, _, all)) = here(s, card) else { return false };
    if let Some(to) = lane.checked_add_signed(by).filter(|to| *to < all.len()) { put(s, None, card, to, None, tx) }
    follow(card, tx);
    true
}

/// Up or down in its column.
pub fn order(s: &mut App, card: u64, by: isize, tx: &mut Tx) -> bool {
    let Some((lane, at, all)) = here(s, card) else { return false };
    let ids = &all[lane];
    if let Some(to) = at.checked_add_signed(by).filter(|to| *to < ids.len()) {
        // Down is above the card after the next.
        let before = if by < 0 { Some(ids[to]) } else { ids.get(to + 1).copied() };
        put(s, None, card, lane, before, tx);
    }
    follow(card, tx);
    true
}

fn follow(card: u64, tx: &mut Tx) {
    let key = format!("n{card:x}");
    tx.scroll_into_view(key.clone());
    tx.focus_when_shown(key, true);
}

/// A new card in the column where the keyboard is, or in the first.
pub fn add_here(s: &mut App, tx: &mut Tx) -> bool {
    let at = tx.focused_path().and_then(|p| p.split('/').find_map(|p| p.strip_prefix("lane")?.parse().ok())).unwrap_or(0);
    let Some(ear) = from(s, None) else { return false };
    let what = s.plugs.get(&ear.id).and_then(|p| Some(p.board(None)?.kids.iter().filter(|k| matches!(k.is, Is::Lane { .. })).nth(at)?.press.clone())).unwrap_or_default();
    if !what.is_empty() { ear.pressed(s, &what, tx) }
    true
}

/// A new card from anywhere: a note in the first column of this folder.
pub fn add_from(s: &mut App, of: Option<u64>, tx: &mut Tx) {
    let place = of.and_then(|f| s.folder(f)).map_or((s.home(), None), |f| (f.space, Some(f.id)));
    if !s.may_add(place.0, place.1) { return s.refuse() }
    let Some(first) = s.columns(of).first().map(|c| c.id.clone()) else { return };
    s.note_at(place, |h| h.status = Some(first), tx);
}

// New cards, one after another.

/// The field at the end of a column, on the page of a board.
pub struct Adds {
    /// The plugin whose page that is.
    id: String,
    column: Column,
    at: super::Place,
    folder: Option<u64>,
    name: rune::TextEdit,
}

const NAME: &str = "card-name";

/// Puts a field for the name of a new card in this column, when this plugin's page is a board that shows it. A phone has no
/// room for both that and the keys, so there a card opens as before.
pub(crate) fn begin(s: &mut App, id: &str, folder: Option<u64>, column: &Column, at: super::Place, tx: &mut Tx) -> bool {
    let shown = |p: &plug::Plug| p.board(None).is_some_and(|b| b.kids.iter().any(|k| matches!(k.is, Is::Lane { .. }) && k.key == column.id));
    if s.phone.get() || from(s, None).is_none_or(|e| e.id != id) || !s.plugs.get(id).is_some_and(shown) { return false }
    // The new ones are at the end, so all of them have to be there.
    s.apps.long.insert(column.id.clone());
    s.apps.adds = Some(Box::new(Adds { id: id.to_owned(), column: column.clone(), at, folder, name: ui::typing("") }));
    tx.focus_when_shown(NAME, false);
    tx.scroll_into_view(NAME);
    true
}

/// As if somebody was writing in this column. Only for the scenes.
pub(crate) fn pretend(s: &mut App, folder: Option<u64>, lane: usize, words: &str) {
    let Some(column) = kanban::board(s, folder).lanes.get(lane).map(|l| l.column.clone()) else { return };
    let id = plug::of_app(super::Id::Kanban).unwrap_or_default().to_owned();
    let mut name = ui::typing(words);
    name.anchor = name.focus;
    s.apps.adds = Some(Box::new(Adds { id, column, at: (None, folder), folder, name }));
}

/// Makes a card of each of these names.
fn make(s: &mut App, names: &[String]) {
    let Some((id, column, at, folder)) = s.apps.adds.as_ref().map(|a| (a.id.clone(), a.column.clone(), a.at, a.folder)) else { return };
    let mut made = Vec::new();
    for name in names {
        let Some(l) = kanban::board(s, folder).lanes.into_iter().find(|l| l.column.id == column.id) else { return };
        let place = kanban::under(&l);
        made.extend(kanban::named(s, name, &column, place, at));
    }
    if !made.is_empty() {
        let (words, undo) = (if let [one] = names { format!("Added {}", crate::back::named(one)) } else { format!("Added {} cards", made.len()) }, crate::back::made(s, &made));
        crate::back::keep(s, words, undo);
    }
    s.relist();
    plug::changed(s, &id);
}

/// What is in the field becomes a card, and the field is empty again. It says whether there was anything.
fn next(s: &mut App) -> bool {
    let Some(a) = &mut s.apps.adds else { return false };
    let name = a.name.text.split_whitespace().collect::<Vec<_>>().join(" ");
    a.name = ui::typing("");
    if !name.is_empty() { make(s, std::slice::from_ref(&name)) }
    !name.is_empty()
}

/// Nobody loses a name that was written: it becomes a card as well.
fn end(s: &mut App) {
    next(s);
    s.apps.adds = None;
}

fn writes(s: &App, t: Theme, l: &Lane, ear: Option<&Ear>, on: On) -> Option<El> {
    let a = s.apps.adds.as_ref().filter(|a| !t.phone && on.block.is_none() && a.column.id == l.id && ear.is_some_and(|e| e.id == a.id))?;
    let field = rune::text_input(&a.name, theme::UI_STRONG).key(NAME).single_line().w_full().min_w(0.0).color(t.ink).caret(t.accent, t.selection)
        .placeholder("Card name", t.soft).label(format!("Name of the new card in {}", l.name))
        .on_edit_opt(|s: &mut App| s.apps.adds.as_mut().map(|a| &mut a.name))
        .on_submit(|s: &mut App, tx: &mut Tx| if next(s) { tx.focus_when_shown(NAME, false); tx.scroll_into_view(NAME) } else { end(s); tx.blur() })
        .on_input_key(|s: &mut App, ev: &rune::KeyEvent, tx: &mut Tx| {
            if ev.key != rune::Key::Escape { return false }
            end(s);
            tx.blur();
            true
        })
        .on_input_paste(|s: &mut App, c: &rune::ClipboardContent, tx: &mut Tx| {
            let mut all = plug::view::lines_of(c.text());
            let Some(a) = s.apps.adds.as_mut().filter(|_| all.len() > 1) else { return false };
            // What was typed already is the beginning of the first.
            let had = a.name.text.trim().to_owned();
            a.name = ui::typing("");
            if !had.is_empty() { all[0] = format!("{had} {}", all[0]) }
            make(s, &all);
            s.say(format!("{} cards added", all.len()), None, tx);
            tx.scroll_into_view(NAME);
            true
        })
        .on_focus_change(|s: &mut App, has, _: &mut Tx| if !has { end(s) });
    Some(col().key("card-new").w_full().px(12.0).pt(10.0).pb(10.0).gap(4.0).radius(10.0).fill(t.lift).border(1.0, t.line)
        .child(field).child(text("Return adds it and starts the next").font(theme::UI_SMALL).color(t.soft).w_full().max_lines(2)))
}

// Dragging.

/// The place under the pointer, from the cards on the screen.
pub fn aim(s: &mut App, card: u64, x: f32, y: f32, all: &[rune::ElementInfo]) -> bool {
    let inside = |r: [f32; 4], x: f32, y: f32| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3];
    let block = s.apps.over;
    let of = block.map(pictures::key);
    let Some(page) = all.iter().find(|e| !e.exiting && e.key.as_deref() == Some(of.as_deref().unwrap_or(super::SCROLL))) else { return false };
    if !inside(page.rect, x, y) {
        return false;
    }
    // A column goes on to the bottom of the page.
    let lane = all.iter().filter_map(|e| Some((e, own_key(e.key.as_deref()?, block)?.strip_prefix("lane")?.parse::<usize>().ok()?)))
        .find(|(e, _)| x >= e.rect[0] - GAP / 2.0 && x < e.rect[0] + e.rect[2] + GAP / 2.0);
    let Some((l, i)) = lane else { return false };
    let mut cards: Vec<(f32, u64)> = all.iter().filter(|e| !e.exiting && e.path.starts_with(&l.path) && e.path.len() > l.path.len()).filter_map(|e| {
        let n = u64::from_str_radix(own_key(e.key.as_deref()?, block)?.strip_prefix('n')?, 16).ok()?;
        (n != card).then_some((e.rect[1] + e.rect[3] / 2.0, n))
    }).collect();
    cards.sort_by(|a, b| a.0.total_cmp(&b.0));
    s.apps.drop = Some(Drop::Lane(i, cards.into_iter().find(|c| y < c.0).map(|c| c.1)));
    true
}

/// How far one column is from the next where `w` is as wide as the page.
pub fn step(s: &App, w: f32) -> f32 {
    GAP + if s.phone.get() { (w * 0.78).round().min(340.0) } else { 230.0 }
}

// Drawing.

/// A page that is a board. What isn't a column is in a line above them.
pub fn page(s: &App, t: Theme, p: &Piece, room: (f32, f32), ear: &Ear) -> El {
    let b = with_marks(s, of_piece(s, p, ear));
    // A phone has no room for faces beside the name of the page, so they come first here.
    let faces = p.kids.iter().filter(|k| t.phone && k.is == Is::Bar).flat_map(|k| &k.kids).map(|k| draw::view(s, t, k, 260.0, ear));
    let above: Vec<El> = faces.chain(p.kids.iter().filter(|k| !matches!(k.is, Is::Lane { .. } | Is::Bar)).map(|k| draw::view(s, t, k, 260.0, ear).max_w(260.0))).collect();
    let top = if above.is_empty() { 0.0 } else { 44.0 };
    let above = (top > 0.0).then(|| row().key("boards").w_full().h(top).px(PAD).scroll_x().gap(6.0).items_center().children(above));
    let room = (room.0, room.1 - top);
    let whole = |all: El| match above { Some(p) => col().w_full().grow(1.0).min_h(0.0).child(p).child(all), None => all };
    if t.phone {
        // One column, and enough of the next to see that there is one.
        let lanes = draw(s, t, &b, (room.0 * 0.78).round().min(340.0), On::PAGE).min_h(room.1 - 1.0).px(PAD).pt(4.0).pb(crate::phone::end(s));
        return whole(super::scroll(lanes).scroll_xy().scroll_snap_type(rune::ScrollSnapType::Mandatory(rune::ScrollSnapAxis::X)).scroll_padding_sides([0.0, PAD, 0.0, PAD]));
    }
    let n = b.all.len().max(1) as f32;
    let w = ((room.0 - 2.0 * PAD - (n - 1.0) * GAP) / n).floor().clamp(230.0, 340.0);
    let lanes = draw(s, t, &b, w, On::PAGE).min_h(room.1).px(PAD).pt(4.0).pb(28.0);
    whole(super::scroll(lanes).scroll_xy())
}

/// One among other things on a page, or in a note, `w` wide.
pub fn inside(s: &App, t: Theme, p: &Piece, w: f32, ear: &Ear) -> El {
    let b = with_marks(s, of_piece(s, p, ear));
    let n = b.all.len().max(1) as f32;
    let each = ((w - (n - 1.0) * 6.0) / n).floor().clamp(158.0, 340.0);
    el().w_full().scroll_x().child(draw(s, t, &b, each, On { block: ear.at, live: !ear.deaf }))
}

/// The columns beside each other.
pub fn draw(s: &App, t: Theme, b: &Lanes, w: f32, on: On) -> El {
    row().gap(if on.block.is_some() { 6.0 } else { GAP }).items_start().children(b.all.iter().enumerate().map(|(i, l)| lane(s, t, b, i, l, w, on)))
}

fn lane(s: &App, t: Theme, b: &Lanes, i: usize, l: &Lane, w: f32, on: On) -> El {
    let to = on.drop(s);
    let here = matches!(to, Some(Drop::Lane(at, _)) if *at == i);
    let menu = b.ear.filter(|e| !e.deaf).and_then(|e| Some((e, l.piece?.kids.iter().find(|k| matches!(k.is, Is::Menu { .. }))?))).map(|(ear, m)| {
        let (open, ear, key) = (ear.is_open(s, &m.key), ear.clone(), m.key.clone());
        el().key(Ears::key(&ear, &key)).size(if t.phone { 42.0 } else { 26.0 }, if t.phone { 40.0 } else { 26.0 }).radius(6.0).center().hover_fill(t.chosen).group_opacity(if open || t.phone { 1.0 } else { 0.0 }, 1.0)
            .role("button").label(if m.label.is_empty() { format!("Change {}", l.name) } else { m.label.clone() }).focusable(true).focus_ring(2.0, 0.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| ear.opens(s, &key, tx))
            .child(icon(&icons::MORE, 16.0).color(t.soft))
    });
    let head = row().w_full().h(if t.phone { 38.0 } else { 32.0 }).pl(5.0).pr(1.0).gap(8.0).items_center().children(l.stage.map(|x| ring(x, 14.0, t)))
        .child(text(l.name.to_owned()).font(theme::UI_STRONG).color(t.ink).shrink().min_w(0.0).truncate())
        .child(text(l.cards.len().to_string()).font(theme::UI).color(t.soft).grow(1.0)).children(menu);
    let all = s.apps.long.contains(l.id);
    let shown = if all { l.cards.len() } else { if on.block.is_some() { FEW } else { MOST }.min(l.cards.len()) };
    let rest = l.cards.len() - shown;
    // The line shows where a card would go.
    let mark = || el().key("drop").absolute(0.0, -5.0).w(w - 16.0).h(2.0).radius(1.0).fill(t.ink);
    let cards = l.cards[..shown].iter().map(|c| {
        let e = card(s, t, b, c, i, w, on);
        if matches!(to, Some(Drop::Lane(at, Some(before))) if *at == i && *before == c.num()) { e.child(mark()) } else { e }
    });
    let id = l.id.to_owned();
    let more = (rest > 0).then(|| ui::plain(t, on.key(format_args!("rest{i}")), &format!("Show {rest} more")).w_full()
        .on_press(move |s: &mut App| {
            s.apps.long.insert(id.clone());
        }));
    let last = matches!(to, Some(Drop::Lane(at, None)) if *at == i);
    let new = || row().key(on.key(format_args!("new{i}"))).w_full().h(if on.block.is_some() { 32.0 } else { t.tall(32.0) }).px(7.0).gap(8.0).items_center().radius(8.0).hover_fill(t.chosen)
        .role("button").label(format!("New card in {}", l.name)).focusable(true).focus_ring(2.0, 0.0, t.ink)
        .child(icon(&icons::PLUS, 16.0).color(t.soft)).child(text("New").font(theme::UI).color(t.soft));
    let new = match (b.ear, l.piece) {
        (Some(ear), Some(p)) => (!p.press.is_empty() && !ear.deaf).then(|| { let (ear, what) = (ear.clone(), p.press.clone()); new().on_press(move |s: &mut App, tx: &mut Tx| ear.pressed(s, &what, tx)) }),
        // Somebody who only reads can't add one.
        _ => (on.live || on.block.is_none()).then(|| new().on_press(move |s: &mut App, tx: &mut Tx| { let f = super::inset::folder_of(s, on.block, super::Id::Kanban); kanban::add(s, f, i, tx) })),
    };
    let writes = writes(s, t, l, b.ear, on);
    let new = new.filter(|_| writes.is_none());
    let new = match new { Some(e) => Some(e.children(last.then(mark))), None => last.then(|| el().w_full().h(2.0).child(mark())) };
    // Nothing moves when it goes, because it is under New. A board that only shows the cards of somebody isn't empty.
    let hint = (i == 0 && on.block.is_none() && new.is_some() && b.all.iter().all(|l| l.cards.is_empty()) && b.ear.is_some_and(|e| plug::app_of(&e.id).is_some())
        && kanban::board(s, b.folder).lanes.iter().all(|l| l.cards.is_empty()))
        .then(|| text("Press New and type a name. Drag the card to the next status when the work moves on.").font(theme::UI).color(t.soft).w_full().wrap().px(7.0).pb(6.0));
    let fill = if here { t.chosen } else if t.dark { t.bg } else { t.wash };
    col().key(on.key(format_args!("lane{i}"))).w(w).min_w(w).pt(6.0).px(8.0).pb(8.0).gap(8.0).radius(12.0).fill(fill).hover_group_pointer().scroll_snap_align_xy(rune::ScrollSnapAlign::Start, rune::ScrollSnapAlign::None).scroll_snap_stop(rune::ScrollSnapStop::Always)
        .role("group").label(format!("{}, {}", l.name, l.cards.len()))
        .child(head).children(cards).children(more).children(writes).children(new).children(hint)
}

/// A card by itself, among other things that a plugin drew.
pub fn alone(s: &App, t: Theme, h: &Head, w: f32, ear: &Ear) -> El {
    let all = [Lane { id: "", name: "", stage: None, cards: vec![Card::Note(h)], piece: None }];
    let b = Lanes { folder: None, marks: marks(s, &all), all: Vec::new(), ear: Some(ear) };
    card(s, t, &b, &Card::Note(h), 0, w, On { block: ear.at, live: !ear.deaf })
}

fn card(s: &App, t: Theme, b: &Lanes, c: &Card, lane: usize, w: f32, at: On) -> El {
    let (live, n) = (at.live, c.num());
    let wide = t.phone && live && at.block.is_none();
    let (name, what) = match c { Card::Note(h) => (title(h).to_owned(), What::Note(n)), Card::Own(_, p) => (p.label.clone(), What::Plug(n)) };
    let moves = match c { Card::Note(_) => true, Card::Own(_, p) => !p.drag.is_empty() };
    let on = (live && moves && lane + 1 < b.all.len() && !(t.phone && at.block.is_some())).then(|| {
        // A finger can't point at a card to see it.
        let (x, y, size, seen) = if wide { (w - 60.0, 2.0, 42.0, 1.0) } else { (w - 47.0, 7.0, 24.0, 0.0) };
        // Over a picture it needs a ground of its own.
        let over = at.block.is_none() && matches!(c, Card::Note(h) if h.picture.is_some());
        el().absolute(x, y).size(size, size).radius(6.0).center().fill(if seen > 0.0 && !over { Color::TRANSPARENT } else { t.lift }).hover_fill(t.chosen).group_opacity(seen, 1.0)
            .key(at.key(format_args!("mv{n:x}"))).role("button").label(format!("Move {name} to the next status")).help("Move to the next status")
            .on_press(move |s: &mut App, tx: &mut Tx| put(s, at.block, n, lane + 1, None, tx))
            .child(icon(&icons::RIGHT, if size > 40.0 { 18.0 } else { 15.0 }).color(t.soft))
    });
    let held = matches!(&s.hand, Some(h) if h.what == what);
    // What is done is quieter than what is left to do.
    let done = b.all.get(lane).is_some_and(|l| l.stage == Some(Stage::Done));
    let near = if t.dark { 0.0 } else { 0.05 };
    let e = col().key(at.key(format_args!("n{n:x}"))).w_full().px(12.0).pt(10.0).pb(11.0).radius(10.0).fill(t.lift).border(1.0, t.hair)
        .shadow(1.0, 2.0, Color::BLACK.alpha(near)).hover_border(if t.dark { t.line } else { t.soft.alpha(0.45) })
        .hover_group_pointer().opacity(if held && live { 0.4 } else { 1.0 });
    let e = match c {
        Card::Note(h) => e.children(cover(s, t, h, w, at)).children(from_folder(s, t, b, h)).child(text(name.clone()).font(theme::UI_STRONG).color(if done { t.soft } else { t.ink }).w_full().max_lines(3).pr(if wide { 28.0 } else { 0.0 }))
            .children((!h.preview.is_empty()).then(|| text(h.preview.clone()).font(theme::UI_SMALL).color(t.soft).w_full().max_lines(2).mt(3.0)))
            .children(labels(t, h, w)).children(foot(s, t, h, b.marks.get(&h.id).copied().unwrap_or_default(), w)),
        Card::Own(_, p) => {
            let Some(ear) = b.ear else { return e };
            // The way to the next status lies over its corner.
            e.child(col().w_full().gap(p.gap).pr(if wide { 28.0 } else { 0.0 }).children(p.kids.iter().map(|k| draw::view(s, t, k, w - 42.0, ear))))
        }
    };
    if !live {
        return e;
    }
    let e = match c {
        Card::Note(_) => e.role("button").label(name.clone()).focusable(true).focus_ring(2.0, 0.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| s.look_into(n, tx))
            .on_secondary_press(move |s: &mut App, p, tx| popup::open(s, Menu::Note { id: n, at: At::Point([p.x, p.y]) }, tx)),
        Card::Own(_, p) => {
            let e = e.label(name.clone()).focusable(true).focus_ring(2.0, 0.0, t.ink);
            match (b.ear, p.press.is_empty()) {
                (Some(ear), false) => { let (ear, what) = (ear.clone(), p.press.clone()); e.role("button").on_press(move |s: &mut App, tx: &mut Tx| ear.pressed(s, &what, tx)) }
                _ => e.role("group"),
            }
        }
    }.children(on);
    if moves { drag::source(t, e, what, move |_| name.clone()) } else { e }
}

/// The folder of a note, over its name, on a board that has more than one.
fn from_folder(s: &App, t: Theme, b: &Lanes, h: &Head) -> Option<El> {
    (h.folder != b.folder || h.folder.is_none()).then(|| row().w_full().gap(6.0).items_center().mb(3.0).child(dot(s.tint(h.folder, t), 7.0))
        .child(text(s.folder_name(h.folder).to_owned()).font(theme::UI_SMALL).color(t.soft).min_w(0.0).truncate()))
}

/// The first picture of a note over its name. In a note a board has no room for it.
fn cover(s: &App, t: Theme, h: &Head, w: f32, at: On) -> Option<El> {
    if at.block.is_some() { return None }
    // As wide as the card: the column has 8 on each side.
    let (w, tall) = (w - 16.0, ((w - 16.0) * 0.46).round());
    Some(pictures::cover(s, t, h.picture?, w, tall, 10.0).key(format!("cover{:x}", h.id)).mt(-10.0).ml(-12.0).mr(-12.0).mb(10.0).shrink_by(0.0))
}

/// Its tags, as many as go in one line, and how many more there are.
fn labels(t: Theme, h: &Head, w: f32) -> Option<El> {
    tags(t, h, w - 42.0).map(|e| e.w_full().mt(8.0))
}

/// The tags of a note in a line of this length, the first of them always.
pub fn tags(t: Theme, h: &Head, room: f32) -> Option<El> {
    let wide = |x: &str| 14.0 + x.chars().count() as f32 * 6.7;
    let (mut used, mut n) = (0.0, 0);
    for x in &h.tags {
        let more = if n + 1 < h.tags.len() { 24.0 } else { 0.0 };
        if n > 0 && used + wide(x) + more > room { break }
        used += wide(x) + 4.0;
        n += 1;
    }
    let rest = h.tags.len() - n;
    (n > 0).then(|| row().gap(4.0).items_center().help(h.tags.iter().map(|x| format!("#{x}")).collect::<Vec<_>>().join(" "))
        .children(h.tags[..n].iter().map(|x| row().min_w(0.0).shrink().h(22.0).px(7.0).radius(6.0).items_center().fill(t.wash).child(text(x.clone()).font(theme::UI_SMALL).color(t.soft).min_w(0.0).truncate())))
        .children((rest > 0).then(|| text(format!("+{rest}")).font(theme::UI_SMALL).color(t.soft))))
}

/// How many of the tasks in a note are done, and how many comments it has, of those that it has.
pub fn counts(t: Theme, m: Marks) -> [Option<El>; 2] {
    let mark = |i, words: String, help: String, ink| row().gap(4.0).items_center().shrink_by(0.0).help(help).child(icon(i, 13.0).color(ink)).child(text(words).font(theme::UI_SMALL).color(ink));
    let all = m.tasks > 0 && m.done == m.tasks;
    [
        (m.tasks > 0).then(|| mark(&icons::CHECK, format!("{}/{}", m.done, m.tasks), if all { "All tasks in this note are done".into() } else { format!("{} of {} tasks in this note are done", m.done, m.tasks) }, if all { t.green } else { t.soft })),
        (m.said > 0).then(|| mark(&icons::COMMENT, m.said.to_string(), format!("{} comment{}", m.said, if m.said == 1 { "" } else { "s" }), t.soft)),
    ]
}

/// The day of a note, how many of its tasks are done, its comments and its people.
fn foot(s: &App, t: Theme, h: &Head, m: Marks, w: f32) -> Option<El> {
    let late = crate::details::late(s, h);
    let date = h.date.map(|d| if late { row().gap(5.0).items_center().min_w(0.0).child(icon(&icons::TIME, 13.0).color(t.red)).child(text(crate::details::late_words(s, d)).font(theme::UI_LABEL).color(t.red).min_w(0.0).truncate()).help(format!("Due date {}", when::date_words(d, when::today(s.offset)))) }
        else { text(when::date_words(d, when::today(s.offset))).font(theme::UI_SMALL).color(t.soft).min_w(0.0).truncate().help("Due date") });
    let given = crate::given::on(s, h);
    let [tasks, said] = counts(t, m);
    let marks = tasks.is_some() || said.is_some();
    // In a narrow column the day has a line of its own, or neither of them could be read.
    let apart = w < 300.0 && date.is_some() && marks;
    let beside = date.is_some() && !apart || marks;
    let most = match (beside, given.len()) { (false, _) => 3, (true, 3..) if w < 300.0 => 1, (true, _) => if w < 300.0 { 2 } else { 3 } };
    let faces = (!given.is_empty()).then(|| crate::given::faces(s, t, t.lift, &given, 20.0, most).help(given.iter().map(|p| s.called(*p)).collect::<Vec<_>>().join(", ")).shrink_by(0.0));
    if date.is_none() && !marks && faces.is_none() { return None }
    let line = || row().w_full().h(20.0).gap(10.0).items_center();
    let (above, date) = if apart { (date.map(|d| line().child(d)), None) } else { (None, date) };
    Some(col().w_full().mt(8.0).gap(4.0).children(above).child(line().children(date).children(tasks).children(said).child(el().grow(1.0)).children(faces)))
}
