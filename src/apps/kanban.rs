//! Boards: the notes of a folder that have a status, in the columns of that folder. A card is a note, so there is
//! nothing here to keep but the columns. The app Kanban is made with the kit, in `kit/examples/kanban`, and `lanes.rs`
//! draws every board there is.

use std::collections::{HashMap, HashSet};

use rune::Tx;

use super::inset::folder_of;
use super::Id;
use crate::app::App;
use crate::doc::{Data, Doc, Kind, new_id};
use crate::library::Undo;
use crate::stage::{self, Column, Stage};
use crate::store::{Head, Save};
use crate::when;

pub struct Lane<'a> {
    pub column: Column,
    pub cards: Vec<&'a Head>,
}

pub struct Board<'a> {
    pub folder: Option<u64>,
    pub lanes: Vec<Lane<'a>>,
    /// Folders whose columns differ are on it, so its own are the four stages.
    pub mixed: bool,
    /// Cards say which folder they are from.
    pub many: bool,
}

pub fn board(s: &App, folder: Option<u64>) -> Board<'_> {
    board_of(s, folder, &|_| true)
}

/// The same with only those notes that `sees` lets through.
pub fn board_of<'a>(s: &'a App, folder: Option<u64>, sees: &dyn Fn(&Head) -> bool) -> Board<'a> {
    let own = s.columns(folder);
    let mut of: HashMap<Option<u64>, &[Column]> = HashMap::new();
    let mut cards: Vec<&Head> = s.notes_in(folder).filter(|h| h.status.is_some() && sees(h)).collect();
    for h in &cards {
        of.entry(h.folder).or_insert_with(|| s.columns(h.folder));
    }
    let below: HashSet<u64> = if cards.is_empty() { folder.map(|f| s.inside(f)).unwrap_or_default() } else { HashSet::new() };
    let mixed = of.values().any(|c| *c != own) || below.iter().any(|f| s.columns(Some(*f)) != own);
    if mixed {
        let (all, usual) = boards(s, folder);
        if let [one] = all[..] && !usual && Some(one) != folder {
            // There is only one board in here, so it is that one, with the columns it has.
            return board_of(s, Some(one), sees);
        }
    }
    let columns: Vec<Column> = if mixed { stage::usual().to_vec() } else { own.to_vec() };
    cards.sort_by(|a, b| a.place.total_cmp(&b.place).then(a.created.cmp(&b.created)).then(a.id.cmp(&b.id)));
    let mut lanes: Vec<Lane> = columns.into_iter().map(|column| Lane { column, cards: Vec::new() }).collect();
    let many = cards.iter().any(|h| h.folder != folder);
    for h in cards {
        let Some(c) = s.column(h) else { continue };
        if let Some(l) = lanes.iter_mut().find(|l| if mixed { l.column.stage == c.stage } else { l.column.id == c.id }) {
            l.cards.push(h);
        }
    }
    Board { folder, lanes, mixed, many }
}

/// The folders whose columns the cards in here are in, as in the sidebar, and whether some are in the usual ones.
pub fn boards(s: &App, folder: Option<u64>) -> (Vec<u64>, bool) {
    let own = |f: Option<u64>| f.and_then(|f| s.path(f).into_iter().rev().find(|f| s.folder(*f).is_some_and(|f| f.columns.is_some())));
    let mut of: HashSet<Option<u64>> = s.notes_in(folder).filter(|h| h.status.is_some()).map(|h| own(h.folder)).collect();
    if of.is_empty() {
        of = folder.map(|f| s.inside(f)).unwrap_or_default().into_iter().filter(|f| s.folder(*f).is_some_and(|f| f.columns.is_some())).map(Some).collect();
    }
    (s.folders.iter().map(|f| f.id).filter(|f| of.contains(&Some(*f))).collect(), of.contains(&None))
}

/// The column of the folder a card is in that a column of the board stands for.
pub fn stands_for(s: &App, h: &Head, c: &Column) -> Option<Column> {
    let all = s.columns(h.folder);
    all.iter().find(|x| x.id == c.id).or_else(|| all.iter().find(|x| x.stage == c.stage)).cloned()
}

/// The same as [`put`] on the board of the app, or on the one in this block of the open note.
pub fn put_in(s: &mut App, block: Option<u64>, id: u64, lane: usize, before: Option<u64>, tx: &mut Tx) {
    put(s, folder_of(s, block, Id::Kanban), id, lane, before, tx);
}

/// Puts a card in a column of the board of this folder, above another one or last.
pub fn put(s: &mut App, folder: Option<u64>, id: u64, lane: usize, before: Option<u64>, tx: &mut Tx) {
    let b = board(s, folder);
    let (Some(h), Some(l)) = (s.note(id), b.lanes.get(lane)) else { return };
    let Some(to) = stands_for(s, h, &l.column) else {
        let words = format!("{} has no status for {}", s.folder_name(h.folder), l.column.name);
        return s.say(words, None, tx);
    };
    let was = b.lanes.iter().position(|l| l.cards.iter().any(|c| c.id == id));
    let ids: Vec<(u64, f64)> = l.cards.iter().map(|c| (c.id, c.place)).collect();
    let now = ids.iter().position(|x| x.0 == id);
    let rest: Vec<(u64, f64)> = ids.into_iter().filter(|x| x.0 != id).collect();
    let at = before.and_then(|b| rest.iter().position(|x| x.0 == b)).unwrap_or(rest.len());
    if was == Some(lane) && now == Some(at) {
        return;
    }
    let (above, below) = (at.checked_sub(1).map(|i| rest[i].1), rest.get(at).map(|x| x.1));
    let place = match (above, below) {
        (None, None) => 1.0,
        (Some(a), None) => a + 1.0,
        (None, Some(b)) => b - 1.0,
        (Some(a), Some(b)) => a.midpoint(b),
    };
    let mut places = HashMap::from([(id, place)]);
    if above.is_some_and(|a| a >= place) || below.is_some_and(|b| b <= place) {
        // There is no room between them, so they are all counted again.
        let mut order: Vec<u64> = rest.iter().map(|x| x.0).collect();
        order.insert(at, id);
        places = order.into_iter().zip(1..).map(|(id, n)| (id, f64::from(n))).collect();
    }
    let status = to.id.clone();
    let before = s.place_many(|h| places.contains_key(&h.id), |h| {
        h.place = places[&h.id];
        if h.id == id {
            h.status = Some(status.clone());
        }
    });
    s.relist();
    if was != Some(lane) {
        s.say(format!("Moved to {}", to.name), Some(Undo::notes(before)), tx);
    }
}

/// A new note in a column of the board of this folder, open for its title.
pub fn add(s: &mut App, folder: Option<u64>, lane: usize, tx: &mut Tx) {
    let b = board(s, folder);
    let Some(l) = b.lanes.get(lane) else { return };
    let at = b.folder.and_then(|f| s.folder(f)).map_or((s.home(), None), |f| (f.space, Some(f.id)));
    let (column, place) = (l.column.clone(), under(l));
    add_to(s, &column, place, at, tx);
}

/// The place under the last card.
pub fn under(l: &Lane) -> f64 {
    l.cards.last().map_or(1.0, |c| c.place + 1.0)
}

/// The same with its note in this space and folder.
pub fn add_to(s: &mut App, column: &Column, place: f64, at: (crate::spaces::Id, Option<u64>), tx: &mut Tx) {
    let blank = Head { folder: at.1, ..Head::default() };
    let Some(status) = stands_for(s, &blank, column).map(|c| c.id) else { return };
    s.note_at(at, |h| (h.status, h.place) = (Some(status), place), tx);
}

/// A card with this name, which isn't opened.
pub(crate) fn named(s: &mut App, name: &str, column: &Column, place: f64, at: super::Place) -> Option<u64> {
    let blank = Head { folder: at.1, ..Head::default() };
    let status = stands_for(s, &blank, column).map(|c| c.id)?;
    let now = when::now();
    let head = Head { id: new_id(), title: name.to_owned(), created: now, edited: now, folder: at.1, space: at.0, status: Some(status), place, ..Head::default() };
    let changes = Doc::new(vec![Data::new(Kind::Title, name), Data::new(Kind::Text, "")]).take_changes();
    let id = head.id;
    s.saver.save(Save { head: head.clone(), changes });
    s.notes.insert(0, head);
    Some(id)
}

// Changing the columns.

/// The columns that a folder has from now on. The cards of one that isn't there any more are in the one beside it.
pub fn set_columns(s: &mut App, folder: u64, now: Vec<Column>, tx: &mut Tx) {
    let old = s.columns(Some(folder)).to_vec();
    if now.is_empty() || now == old { return }
    let was = s.folder(folder).and_then(|f| f.columns.clone());
    // Where the cards of each that goes are then: before it, or after it when it was the first.
    let stays = |c: &&Column| now.iter().any(|n| n.id == c.id);
    let gone: HashMap<String, Column> = old.iter().enumerate().filter(|(_, c)| !stays(c)).filter_map(|(i, c)| {
        let to = old[..i].iter().rev().find(stays).or_else(|| old[i..].iter().find(stays)).unwrap_or(&now[0]);
        Some((c.id.clone(), now.iter().find(|n| n.id == to.id)?.clone()))
    }).collect();
    let cards: HashMap<u64, String> = board(s, Some(folder)).lanes.iter().filter_map(|l| Some((l, gone.get(&l.column.id)?))).flat_map(|(l, to)| l.cards.iter().map(|c| (c.id, to.id.clone()))).collect();
    s.change_folder(folder, |f| f.columns = Some(now));
    let Some(first) = old.iter().find(|c| gone.contains_key(&c.id)) else { return };
    let notes = s.place_many(|h| cards.contains_key(&h.id), |h| h.status = cards.get(&h.id).cloned());
    s.relist();
    let (name, to) = (if gone.len() == 1 { first.name.clone() } else { format!("{} statuses", gone.len()) }, &gone[&first.id].name);
    let words = match notes.len() {
        0 => format!("{name} removed"),
        1 => format!("{name} removed. Its card is in {to}"),
        _ => format!("{name} removed. Its cards are in {to}"),
    };
    s.say(words, Some(Undo::Board { folder, columns: was, notes }), tx);
}

/// The last place in the column with this status, for a card that gets it from elsewhere.
pub fn last_place(s: &App, folder: Option<u64>, status: &str) -> f64 {
    s.notes.iter().filter(|h| h.trashed.is_none() && h.folder == folder && h.status.as_deref() == Some(status)).map(|h| h.place).fold(0.0, f64::max) + 1.0
}

/// The first column of a folder's board, where a note starts.
pub fn first_column(s: &App, folder: Option<u64>) -> Option<Column> {
    let all = s.columns(folder);
    all.iter().find(|c| c.stage == Stage::Backlog).or(all.first()).cloned()
}
