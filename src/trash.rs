//! Deleting for good. Nothing asks first: the notes go from the list at once, and from the disk only when the
//! message with Undo has gone. An app that stops in between still has them in the Trash.

use rune::{El, Tx, row, text};

use crate::app::App;
use crate::library::{Row, Scope, Undo};
use crate::store::Head;
use crate::theme::{self, Theme};
use crate::{ui, when};

/// Days a note stays in the Trash.
pub const DAYS: i64 = 30;
/// Longer than other messages, because after this one there is no way back.
const UNDO_FOR: f64 = 10.0;

/// Whole days left for a note moved to the Trash at `t`.
pub fn left(t: i64, now: i64) -> i64 {
    (t + DAYS * 86_400 - now + 86_399).div_euclid(86_400).clamp(0, DAYS)
}

pub fn old(h: &Head, now: i64) -> bool {
    h.trashed.is_some_and(|t| t + DAYS * 86_400 <= now)
}

impl App {
    /// One note, or with `None` all of the Trash that is shown.
    pub fn delete_for_good(&mut self, id: Option<u64>, tx: &mut Tx) {
        // What was deleted before this has no Undo any more.
        self.forget_going();
        let within = self.shown();
        let asked = |h: &Head| h.trashed.is_some() && id.map_or(within.has(h.space), |id| h.id == id);
        // Our server keeps what isn't theirs to take away, so that stays here too.
        let going: std::collections::HashSet<u64> = self.notes.iter().filter(|h| asked(h) && self.may_take(h)).map(|h| h.id).collect();
        if going.is_empty() {
            if self.notes.iter().any(asked) {
                self.refuse();
                self.say_refused(tx);
            }
            return;
        }
        let goes = |h: &Head| going.contains(&h.id);
        let open = self.chosen().filter(|id| self.notes.iter().any(|h| h.id == *id && goes(h)));
        let next = id.and_then(|id| {
            let all: Vec<u64> = self.rows.iter().filter_map(|r| if let Row::Note(i) = r { Some(self.notes[*i].id) } else { None }).collect();
            let at = all.iter().position(|n| *n == id)?;
            all.get(at + 1).or_else(|| all.get(at.checked_sub(1)?)).copied()
        });
        // Saves what was typed while the note is still among the others.
        if open.is_some() {
            self.close_note();
        }
        let (going, stay): (Vec<Head>, Vec<Head>) = std::mem::take(&mut self.notes).into_iter().partition(goes);
        self.notes = stay;
        let words = match &going[..] {
            [h] => format!("{} deleted for good", crate::library::title(h)),
            all => format!("{} notes deleted for good", crate::side::thousands(all.len())),
        };
        self.going = going;
        self.relist();
        if let Some(n) = next.filter(|_| open.is_some()) {
            self.show_note(n);
        }
        self.say_for(words, Some(Undo::Going(open)), UNDO_FOR, tx);
        self.going_at = tx.clock() + UNDO_FOR;
        tx.wake_at(self.going_at);
    }

    /// Takes them off the disk.
    pub fn forget_going(&mut self) {
        for h in std::mem::take(&mut self.going) {
            self.saver.delete(h.id);
        }
        self.toast.take_if(|t| matches!(t.undo, Some(Undo::Going(_))));
    }

    /// A note that nothing was ever written in.
    pub(crate) fn drop_note(&mut self, id: u64) {
        self.notes.retain(|h| h.id != id);
        self.saver.delete(id);
        self.relist();
    }

    pub(crate) fn keep_going(&mut self) {
        let back = std::mem::take(&mut self.going);
        self.notes.extend(back);
        self.notes.sort_by(|a, b| b.edited.cmp(&a.edited).then(a.id.cmp(&b.id)));
        self.relist();
    }
}

/// Over the list of the Trash.
pub fn note(s: &App, t: Theme) -> Option<El> {
    (s.scope == Scope::Trash && !s.rows.is_empty()).then(|| {
        row().w_full().h(28.0).px(18.0).items_center()
            .child(text(format!("Notes here are deleted after {DAYS} days")).font(theme::UI_SMALL).color(t.soft))
    })
}

pub fn button(s: &App, t: Theme) -> Option<El> {
    (s.scope == Scope::Trash && !s.rows.is_empty())
        .then(|| ui::plain(t, "delete-all", "Delete all").h(28.0).px(8.0).on_press(|s: &mut App, tx: &mut Tx| s.delete_for_good(None, tx)))
}

/// In the bar over an open one.
pub fn said(h: &Head) -> String {
    match left(h.trashed.unwrap_or_default(), when::now()) {
        0 => "In the Trash, last day".into(),
        1 => "In the Trash, 1 day left".into(),
        n => format!("In the Trash, {n} days left"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_counted_down() {
        let now = 100 * 86_400;
        assert_eq!([left(now, now), left(now - 1, now), left(now - 86_400, now), left(now - 29 * 86_400 - 5, now), left(now - 30 * 86_400, now)], [30, 30, 29, 1, 0]);
        let h = |t| Head { trashed: Some(t), ..Head::default() };
        assert!(old(&h(now - 30 * 86_400), now) && !old(&h(now - 30 * 86_400 + 1), now) && !old(&Head::default(), now));
    }
}
