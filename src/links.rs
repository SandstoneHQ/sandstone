//! Links from one note to another: finding the note while `[[` is being typed, opening it, and the
//! notes that link to the open one.
//!
//! A link holds the other note's number, so moving or renaming that note never breaks it. As long as
//! a link says exactly the title, it goes on saying it when the title changes. The store does that.

use rune::{El, Tx, col, el, icon, row, text};

use crate::app::App;
use crate::doc::{Data, Doc, Kind, new_id};
use crate::library::title;
use crate::store::{Head, Save};
use crate::theme::{self, Theme};
use crate::{icons, when, words};

const ADDRESS: &str = "sandstone://note/";
/// Rows in the menu.
const MOST: usize = 6;

pub fn address(note: u64) -> String {
    format!("{ADDRESS}{note:x}")
}

/// The note an address leads to, when it is one of ours.
pub fn note(address: &str) -> Option<u64> {
    u64::from_str_radix(address.strip_prefix(ADDRESS)?, 16).ok()
}

/// What `[[` can link to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub notes: Vec<u64>,
    /// The title of a note to make, when none is called that.
    pub new: Option<String>,
    /// After an `@`: these are people. Those with an account come first, by its number.
    pub team: Vec<i64>,
    pub at: bool,
    /// In a task, which is then for them.
    pub task: bool,
}

impl Found {
    pub fn len(&self) -> usize {
        self.team.len() + self.notes.len() + usize::from(self.new.is_some())
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Notes whose title has every word of `typed`, the best first. Without any, the last edited ones.
pub fn find(s: &App, typed: &str) -> Found {
    let open = s.open.as_ref().map(|h| h.id);
    let others = s.notes.iter().filter(|h| h.trashed.is_none() && Some(h.id) != open);
    let (terms, typed) = (words::terms(typed), typed.trim());
    if typed.is_empty() {
        return Found { notes: others.filter(|h| !h.title.trim().is_empty()).take(MOST).map(|h| h.id).collect(), ..Found::default() };
    }
    let same = words::fold(typed);
    let mut hits: Vec<(bool, u32, &Head)> = others.filter_map(|h| {
        let all = terms.iter().all(|t| !words::find(&h.title, std::slice::from_ref(t)).is_empty());
        all.then(|| (words::fold(h.title.trim()) == same, words::score(&h.title, &terms), h))
    }).collect();
    // Sorting keeps the last edited first among equals.
    hits.sort_by_key(|h| std::cmp::Reverse((h.0, h.1)));
    let new = (!hits.first().is_some_and(|h| h.0)).then(|| typed.to_owned());
    Found { notes: hits.into_iter().take(MOST).map(|h| h.2.id).collect(), new, ..Found::default() }
}

/// Makes a note that only has a title, beside the open one, and doesn't open it.
pub fn make(s: &mut App, title: &str) -> u64 {
    let now = when::now();
    let (space, folder) = s.open.as_ref().map(|h| (h.space, h.folder)).filter(|x| s.may_add(x.0, x.1)).unwrap_or_default();
    let head = Head { id: new_id(), title: title.to_owned(), created: now, edited: now, folder, space, ..Head::default() };
    let changes = Doc::new(vec![Data::new(Kind::Title, title), Data::new(Kind::Text, "")]).take_changes();
    s.saver.save(Save { head: head.clone(), changes });
    let id = head.id;
    s.notes.insert(0, head);
    s.relist();
    id
}

/// Over an app the next note comes in the place of this one.
fn go(s: &mut App, id: u64, tx: &mut Tx) {
    if s.peek.is_some() { return s.look_into(id, tx) }
    crate::way::to_note(s, id, false, tx);
    s.open_note(id);
}

/// Opens the note a link leads to.
pub fn follow(s: &mut App, id: u64, tx: &mut Tx) {
    if s.notes.iter().any(|h| h.id == id) { go(s, id, tx) } else { s.say("That note is gone", None, tx) }
}

/// The notes that link to the open one, under its words.
pub fn mentioned(s: &App, t: Theme) -> Option<El> {
    if s.open.as_ref().is_some_and(|h| h.card.is_some()) {
        return crate::who::collected(s, t);
    }
    let rows: Vec<El> = s.notes.iter().filter(|h| h.trashed.is_none() && s.mentioned.contains(&h.id)).map(|h| {
        let id = h.id;
        row().key(format!("from{id:x}")).h(32.0).px(9.0).gap(9.0).items_center().radius(8.0).max_w_full().hover_fill(t.wash).press_fill(t.chosen)
            .role("link").label(title(h).to_owned()).focusable(true).focus_ring(2.0, -2.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| go(s, id, tx))
            .child(icon(&icons::NOTES, 16.0).color(t.soft))
            .child(text(title(h).to_owned()).font(theme::UI_ON).color(t.ink).min_w(0.0).truncate())
    }).collect();
    (!rows.is_empty()).then(|| {
        col().key("mentioned").w_full().max_w(t.page_w()).px(t.pad()).pt(64.0).role("group").label("Mentioned in")
            .child(el().w_full().h(1.0).fill(t.hair))
            .child(text("Mentioned in").font(theme::UI_SMALL).color(t.soft).pt(18.0).pb(4.0))
            .child(col().w_full().ml(-9.0).items_start().children(rows))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_leads_back_to_its_note() {
        assert_eq!(note(&address(0x7fff_ffff_ffff_ffff)), Some(0x7fff_ffff_ffff_ffff));
        assert_eq!(note("https://example.com/1"), None);
        assert_eq!(note("sandstone://note/what"), None);
    }
}
