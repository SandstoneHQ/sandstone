//! Who a note is for. Their faces are on its card, and the board can show the cards of one person.

use rune::{Color, El, Tx, el, icon, row, text};

use crate::app::App;
use crate::library::Undo;
use crate::menu::line;
use crate::popup::{self, act, list};
use crate::store::{Given, Head};
use crate::sync::wire::Role;
use crate::theme::{self, Theme};
use crate::{icons, people, when};
use crate::ui::SoftEdge;

/// Those a note is for, oneself first. Without an account nobody is known, and who can't open it any more isn't told.
pub fn on(s: &App, h: &Head) -> Vec<i64> {
    if h.people.is_empty() {
        return Vec::new();
    }
    let Some(x) = s.shared(h.space) else { return Vec::new() };
    let can = |p: i64| s.is_me(p) || x.people.iter().any(|q| q.id == p && q.role != Role::Guest) || s.guests_of(h.id, h.space, h.folder).any(|g| g.0.id == p);
    let mut all: Vec<i64> = h.people.iter().map(|g| g.who).filter(|p| can(*p)).collect();
    all.sort_by_key(|p| (!s.is_me(*p), *p));
    all
}

/// Everybody who can open a note, with the number of their account. Oneself first, then by name.
pub fn could(s: &App, h: &Head) -> Vec<i64> {
    let Some(x) = s.shared(h.space) else { return Vec::new() };
    let mut all: Vec<i64> = x.people.iter().filter(|p| p.role != Role::Guest).map(|p| p.id).collect();
    all.extend(s.guests_of(h.id, h.space, h.folder).map(|g| g.0.id));
    // A guest isn't told who else is, and is one of them.
    all.extend(s.me().filter(|m| !m.is_agent()).map(|m| m.id));
    all.sort_by_cached_key(|p| (!s.is_me(*p), crate::words::fold(&s.called(*p)), *p));
    all.dedup();
    all
}

/// The same for something new in a space.
pub fn in_space(s: &App, space: crate::spaces::Id) -> Vec<i64> {
    let Some(x) = s.shared(space) else { return Vec::new() };
    let mut all: Vec<i64> = x.people.iter().filter(|p| p.role != Role::Guest).map(|p| p.id).collect();
    all.sort_by_cached_key(|p| (!s.is_me(*p), crate::words::fold(&s.called(*p)), *p));
    all
}

/// There is somebody to give it to, or somebody has it.
pub fn may(s: &App, h: &Head) -> bool {
    !on(s, h).is_empty() || could(s, h).len() > 1
}

/// Faces that lie a little over each other. `over` is the colour behind them.
pub fn faces(s: &App, t: Theme, over: Color, all: &[i64], size: f32, most: usize) -> El {
    let (step, more) = (size - 5.0, all.len().saturating_sub(most));
    let shown = &all[..all.len().min(most)];
    row().gap(5.0).items_center()
        .child(el().size(step * (shown.len() as f32 - 1.0) + size, size).children(shown.iter().enumerate().map(|(i, p)| {
            el().key(format!("f{p}")).absolute(step * i as f32 - 1.5, -1.5).size(size + 3.0, size + 3.0).radius(size / 2.0 + 1.5).center().fill(over).child(people::mark(s, *p, size))
        }).collect::<Vec<_>>()))
        .children((more > 0).then(|| text(format!("+{more}")).font(theme::UI_SMALL).color(t.soft)))
}

impl App {
    pub fn give(&mut self, id: u64, who: i64, on: bool) {
        let by = self.me().map_or(0, |m| m.id);
        let was = self.place(id, |h| {
            h.people.retain(|p| p.who != who);
            if on {
                h.people.push(Given { who, by, at: when::now() });
            }
        });
        let words = format!("{} {}", if on { "Assigned" } else { "Unassigned" }, self.called(who));
        crate::back::note(self, was, words);
    }
}

pub fn menu(s: &App, t: Theme, id: u64) -> Option<El> {
    let h = s.note(id)?;
    let some = !on(s, h).is_empty();
    let rows = could(s, h).into_iter().map(|p| {
        let has = h.people.iter().any(|g| g.who == p);
        row().key(format!("give{p}")).w_full().h(t.row(36.0)).px(9.0).gap(10.0).items_center().radius(8.0).hover_fill(t.chosen).role("menuitemcheckbox")
            .label(s.called(p)).checked(has).focusable(true).focus_ring(2.0, -2.0, t.ink)
            .on_press(move |s: &mut App| s.give(id, p, !has))
            .child(people::mark(s, p, 22.0))
            .child(text(s.called(p)).font(t.ui()).color(t.ink).grow(1.0).min_w(0.0).truncate())
            .children(has.then(|| icon(&icons::CHECK, 15.0).color(t.soft)))
    });
    Some(list(t, "People").min_w(230.0).max_w(t.most(300.0))
        .child(rune::col().key("give-all").w_full().max_h(t.most(330.0)).scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge().children(rows.collect::<Vec<_>>()))
        .children(some.then(|| line(t)))
        .children(some.then(|| act("give-none", &icons::X, "Unassign everybody", t, move |s: &mut App, tx: &mut Tx| {
            popup::close(s, tx);
            if let Some(was) = s.place(id, |h| h.people.clear()) {
                s.say("Nobody is assigned to this note now", Some(Undo::notes(vec![was])), tx);
            }
        }))))
}
