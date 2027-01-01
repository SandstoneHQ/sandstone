//! Folders moved by hand or by keyboard: into another folder, out of one, or to another place in the list.

use rune::{Key, KeyEvent, Tx};

use crate::app::App;
use crate::{drag, spaces};
use crate::library::{Scope, Undo};
use crate::sections::{self, Line};
use crate::store::Folder;

/// One row of the sidebar with the space under it.
pub const ROW: f32 = 32.0;
/// How much further each level starts.
pub const STEP: f32 = 16.0;
/// How long something is held over a closed folder before it opens.
const OPENS: f64 = 0.7;
/// The name over the folders of a space, and the room above it.
pub const NAME: f32 = 28.0;
pub const ABOVE: f32 = 16.0;

/// The same where a finger has to find them.
pub fn row_h(phone: bool) -> f32 {
    if phone { 44.0 } else { ROW }
}

pub fn above(phone: bool) -> f32 {
    if phone { 14.0 } else { ABOVE }
}

/// How far the line that shows a place is from the left.
pub fn from(phone: bool, depth: usize) -> f32 {
    if phone { depth as f32 * 18.0 } else { 9.0 + depth as f32 * STEP }
}

/// Where a dragged folder would go: in `parent`, after its folder `after`, or first. Outside every folder `after` can be
/// a section too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gap {
    pub space: spaces::Id,
    pub parent: Option<u64>,
    pub after: Option<u64>,
    /// The row the line is drawn under, or above the first of the space.
    pub under: Option<u64>,
    pub depth: usize,
}

/// The key of the name over the folders of a space.
pub fn name_key(space: spaces::Id) -> String {
    space.map_or_else(|| "shelf".into(), |id| format!("shelf{id:x}"))
}

/// How tall the name over the folders of a space is. With nothing under it but sections there is none.
pub fn name_height(s: &App, space: spaces::Id) -> f32 {
    let bare = s.shown_spaces().len() == 1 && s.sections.iter().any(|x| x.space == space) && s.in_section(space, None).is_empty();
    if bare { 0.0 } else if s.phone.get() { 44.0 } else { NAME }
}

/// The pointer is at `x`, `y` with folder `id`, `dx` to the right of where it was picked up.
pub fn over(s: &mut App, id: u64, x: f32, y: f32, dx: f32, tx: &mut Tx) {
    let Some(first) = s.shown_spaces().first().copied() else { return };
    tx.read_layout(name_key(first), move |s: &mut App, r, tx| {
        (s.drop_on, s.drop_space, s.gap) = (None, None, None);
        if let Some([left, top, w, _]) = r && x < left + w + 40.0 {
            aim(s, id, y - top, dx);
        }
        linger(s, tx);
        drag::landed(s, [x, y], tx);
    });
}

/// Finds the space that `y` is in, counted from the top of the first name, and then the place in it.
fn aim(s: &mut App, id: u64, y: f32, dx: f32) {
    let all = s.shown_spaces();
    let (phone, own_row) = (s.phone.get(), row_h(s.phone.get()));
    let own = s.section(id).map(|x| x.space);
    let mut top = 0.0;
    for (i, space) in all.iter().enumerate() {
        let rows = s.lines(*space);
        let from = top + name_height(s, *space);
        let to = from + rows.iter().map(|l| sections::tall(l, phone)).sum::<f32>();
        if let Some(own) = own {
            // A section stays in its space.
            if own == *space && (top - own_row..=to + own_row).contains(&y) { return sections::aim(s, id, y - from) }
            top = to + above(phone);
            continue;
        }
        // The name stands for the space, when there is more than one to choose from.
        if all.len() > 1 && (top - 4.0..from - if rows.is_empty() { 0.0 } else { 6.0 }).contains(&y) {
            if s.folder(id).is_some_and(|f| f.space != *space || f.parent.is_some()) {
                s.drop_space = Some(*space);
            }
            return;
        }
        let room = if i + 1 == all.len() { own_row * 0.8 } else { above(phone) - 4.0 };
        if !rows.is_empty() && (from - own_row * 0.6..=to + room).contains(&y) {
            return aim_in(s, id, *space, rows, y - from, dx);
        }
        top = to + above(phone);
    }
}

/// `y` is counted from the top of the first row of the space.
fn aim_in(s: &mut App, id: u64, space: spaces::Id, rows: Vec<Line>, y: f32, dx: f32) {
    let own = s.inside(id);
    let (mut row, mut top) = (0, 0.0);
    while row + 1 < rows.len() && y >= top + sections::tall(&rows[row], s.phone.get()) {
        top += sections::tall(&rows[row], s.phone.get());
        row += 1;
    }
    let part = (y - top).max(0.0) / sections::tall(&rows[row], s.phone.get());
    let gap = match rows[row] {
        Line::Folder(to, _) if (0.25..0.7).contains(&part) => {
            if !own.contains(&to) && s.folder(id).is_some_and(|f| f.parent != Some(to)) {
                s.drop_on = Some(Scope::Folder(to));
            }
            return;
        }
        // The title itself is where the section begins, and the room above it is still the one before.
        Line::Section(_) if part < 0.36 => row,
        Line::Folder(..) if part < 0.25 => row,
        _ => row + 1,
    };
    let was = s.path(id).len().saturating_sub(1);
    let above = gap.checked_sub(1).map(|i| rows[i]);
    let least = match rows.get(gap) { Some(Line::Folder(_, d)) => *d, _ => 0 };
    // Under an open folder there is only one place: in it, first.
    let most = match above { Some(Line::Folder(_, d)) => d, _ => 0 }.max(least);
    let depth = (was as f32 + (dx / STEP).round()).clamp(least as f32, most as f32) as usize;
    let (path, under) = match above {
        Some(Line::Folder(f, _)) => (s.path(f), Some(f)),
        // Of a closed one the folders can't be seen, and it goes after them.
        Some(Line::Section(x)) if s.closed.contains(&x) => (s.end_of(space, Some(x), &[]).into_iter().collect(), Some(x)),
        Some(Line::Section(x)) => (vec![x], Some(x)),
        None => (Vec::new(), None),
    };
    let parent = depth.checked_sub(1).and_then(|d| path.get(d).copied());
    let after = path.get(depth).copied();
    if parent.is_some_and(|p| own.contains(&p)) || after == Some(id) {
        return;
    }
    // Where it is already.
    if s.folder(id).is_some_and(|f| f.parent == parent && f.space == space) && s.before(id) == after {
        return;
    }
    s.gap = Some(Gap { space, parent, after, under, depth });
}

/// Starts to wait over a closed folder.
pub fn linger(s: &mut App, tx: &mut Tx) {
    let to = match s.drop_on {
        Some(Scope::Folder(f)) if s.has_children(f) && !s.unfolded.contains(&f) => f,
        _ => return s.lingers = None,
    };
    if s.lingers.is_none_or(|l| l.0 != to) {
        let at = s.now(tx) + OPENS;
        s.lingers = Some((to, at));
        tx.wake_at(at);
    }
}

/// Opens it when that was long enough.
pub fn waited(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    let Some((id, until)) = s.lingers else { return false };
    if s.hand.is_none() {
        s.lingers = None;
        return false;
    }
    if clock + 1e-4 < until {
        tx.wake_at(until);
        return false;
    }
    s.lingers = None;
    s.fold(id);
    drag::look(s, tx);
    true
}

/// Lets go of it. The others that are chosen come along.
pub fn dropped(s: &mut App, id: u64, tx: &mut Tx) {
    // Notes come along into a folder.
    if s.picks.has_folder(id) && !s.picks.notes.is_empty() {
        let to = s.gap.take().map_or(if let Some(Scope::Folder(f)) = s.drop_on { Some(f) } else { None }, |g| g.parent);
        if let Some(f) = to {
            let space = s.folder(f).and_then(|f| f.space);
            crate::picks::move_to(s, space, Some(f), tx);
        }
        return;
    }
    let ids = if s.picks.ids.contains(&id) { s.outermost(&s.picks.ids) } else { vec![id] };
    if let Some(g) = s.gap.take() {
        s.move_folders(&ids, g.space, g.parent, g.after, tx);
    } else if let Some(Scope::Folder(to)) = s.drop_on {
        let last = s.folders.iter().rev().find(|f| f.parent == Some(to) && !ids.contains(&f.id)).map(|f| f.id);
        let space = s.folder(to).and_then(|f| f.space);
        s.move_folders(&ids, space, Some(to), last, tx);
    } else if let Some(space) = s.drop_space {
        let last = s.end_of(space, None, &ids);
        s.move_folders(&ids, space, None, last, tx);
    }
}

/// Alt Shift and an arrow move a folder that has the keyboard. Left and Right alone close and open it.
pub fn on_key(s: &mut App, id: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.key == Key::Escape && crate::picks::done(s) {
        return true;
    }
    if ev.key == Key::Delete || ev.key == Key::Backspace && ev.mods.cmd {
        if s.picks.has_folder(id) { crate::picks::delete(s, tx) } else { s.remove_folders(&[id], true, tx) }
        return true;
    }
    if ev.mods.cmd {
        return false;
    }
    if !ev.mods.alt && !ev.mods.shift {
        let open = s.unfolded.contains(&id);
        if s.has_children(id) && (ev.key == Key::Right && !open || ev.key == Key::Left && open) {
            s.fold(id);
            return true;
        }
        return false;
    }
    if !(ev.mods.alt && ev.mods.shift) {
        return false;
    }
    let Some((parent, space)) = s.folder(id).map(|f| (f.parent, f.space)) else { return false };
    let all = s.beside(parent, space);
    let Some(i) = all.iter().position(|f| *f == id) else { return false };
    match ev.key {
        Key::Up if i > 0 => s.move_folder(id, parent, i.checked_sub(2).map(|j| all[j]), tx),
        Key::Down if i + 1 < all.len() => s.move_folder(id, parent, Some(all[i + 1]), tx),
        Key::Right if i > 0 && s.folder(all[i - 1]).is_some() => {
            let to = all[i - 1];
            let last = s.folders.iter().rev().find(|f| f.parent == Some(to)).map(|f| f.id);
            s.move_folder(id, Some(to), last, tx);
        }
        Key::Left => match parent {
            Some(p) => {
                let around = s.folder(p).and_then(|f| f.parent);
                s.move_folder(id, around, Some(p), tx);
            }
            None => return true,
        },
        Key::Up | Key::Down | Key::Right => return true,
        _ => return false,
    }
    true
}

impl App {
    /// The folders in `parent`, or those in no folder and the sections between them.
    fn beside(&self, parent: Option<u64>, space: spaces::Id) -> Vec<u64> {
        match parent {
            None => self.tops(self.around(space)).into_iter().map(|f| f.id).collect(),
            some => self.folders.iter().filter(|f| f.parent == some && f.space == space).map(|f| f.id).collect(),
        }
    }

    /// What is before `id` among those beside it.
    pub(crate) fn before(&self, id: u64) -> Option<u64> {
        let (parent, space) = self.folder(id).map(|f| (f.parent, f.space))?;
        let all = self.beside(parent, space);
        all.iter().position(|x| *x == id).and_then(|i| i.checked_sub(1)).map(|i| all[i])
    }

    /// Puts a folder in `parent`, after its folder `after`, or first. Never into itself.
    pub fn move_folder(&mut self, id: u64, parent: Option<u64>, after: Option<u64>, tx: &mut Tx) {
        let Some(space) = self.folder(id).map(|f| f.space) else { return };
        self.move_folder_to(id, space, parent, after, tx);
    }

    /// Puts it in another space, with all that is in it, last of those in no section.
    pub fn carry_folder(&mut self, id: u64, space: spaces::Id, tx: &mut Tx) {
        let last = self.end_of(space, None, &[id]);
        self.move_folder_to(id, space, None, last, tx);
    }

    /// Puts them one after another, and gives one message for all.
    pub fn move_folders(&mut self, ids: &[u64], space: spaces::Id, parent: Option<u64>, after: Option<u64>, tx: &mut Tx) {
        if let [one] = ids {
            return self.move_folder_to(*one, space, parent, after, tx);
        }
        // Not into one of themselves.
        if parent.is_some_and(|p| self.path(p).iter().any(|x| ids.contains(x))) {
            return;
        }
        let before = self.folders.clone();
        let mut last = after.filter(|a| !ids.contains(a));
        for id in ids {
            self.move_folder_to(*id, space, parent, last, tx);
            last = Some(*id);
        }
        let was: Vec<Folder> = before.into_iter().filter(|f| self.folder(f.id).is_some_and(|x| (x.parent, x.space, x.pos) != (f.parent, f.space, f.pos))).collect();
        if was.is_empty() { return }
        let section = self.section_of(ids[0]).and_then(|x| self.section(x)).map(|x| x.name.clone());
        let to = parent.map_or_else(|| if let Some(x) = section { x } else if self.spaces.is_empty() { "the top".into() } else { self.space_name(space).to_owned() }, |p| self.folder_name(Some(p)).to_owned());
        self.say(format!("{} folders moved to {to}", ids.len()), Some(Undo::Folders(was)), tx);
    }

    /// As `move_folder`. `space` is where it goes when that is not into another folder.
    pub fn move_folder_to(&mut self, id: u64, space: spaces::Id, parent: Option<u64>, after: Option<u64>, tx: &mut Tx) {
        let Some(f) = self.folder(id).cloned() else { return };
        let space = parent.and_then(|p| self.folder(p)).map_or(space, |p| p.space);
        // A private one keeps its own space wherever it stands among the others. One from inside it that comes out doesn't.
        let space = match self.is_private_folder(&f) {
            true if parent.is_some() && !parent.is_some_and(|p| self.inside(id).contains(&p)) => return self.say(crate::private::STAYS, None, tx),
            true if self.around(f.space) == self.around(space) => f.space,
            _ if parent.is_none() => self.around(space),
            _ => space,
        };
        if self.lost_space(space, tx) { return }
        if after == Some(id) || parent.is_some_and(|p| self.inside(id).contains(&p) || self.folder(p).is_none()) {
            return;
        }
        if (f.space, f.parent) != (space, parent) && !self.may_take_folder(&f) {
            self.refuse();
            self.say_refused(tx);
            return;
        }
        let from = if f.parent.is_none() { self.section_of(id) } else { None };
        let was = self.settle(id, space, parent, after);
        // What is in it follows, once it is there itself.
        if f.space != space && self.folder(id).is_some_and(|x| x.space == space) {
            self.put_in(id, space);
        }
        self.sort_folders();
        if let Some(p) = parent {
            self.unfold(p);
        }
        if self.scope == Scope::Folder(id) && !self.shown().has(space) {
            self.scope = Scope::All;
        }
        self.relist();
        let to = if parent.is_none() { self.section_of(id) } else { None };
        if parent != f.parent || space != f.space || to != from {
            let words = match parent {
                None if self.around(space) != self.around(f.space) => format!("{} moved to {}", f.name, self.space_name(space)),
                None if to != from => match to.and_then(|x| self.section(x)) {
                    Some(x) => format!("{} moved to {}", f.name, x.name),
                    None => format!("{} is in no section now", f.name),
                },
                Some(p) => format!("{} moved into {}", f.name, self.folder_name(Some(p))),
                None => format!("{} moved out of {}", f.name, self.folder_name(f.parent)),
            };
            let words = match self.seen_now(f.space, space) { Some(x) => format!("{words}. {x}"), None => words };
            self.say(words, Some(Undo::Folders(was)), tx);
        }
    }

    /// Gives a folder its place, and what was changed for that as it was. The caller sorts.
    pub(crate) fn settle(&mut self, id: u64, space: spaces::Id, parent: Option<u64>, after: Option<u64>) -> Vec<Folder> {
        let Some(f) = self.folder(id).cloned() else { return Vec::new() };
        let beside: Vec<Folder> = self.beside(parent, space).into_iter().filter(|x| *x != id).filter_map(|x| self.folder(x).or(self.section(x)).cloned()).collect();
        let i = after.and_then(|a| beside.iter().position(|x| x.id == a)).map_or(0, |i| i + 1);
        let (lo, hi) = (i.checked_sub(1).map(|j| beside[j].pos), beside.get(i).map(|x| x.pos));
        let mut was = vec![f.clone()];
        let pos = match (lo, hi) {
            (Some(a), Some(b)) if b - a > 1e-6 => (a + b) / 2.0,
            (Some(_), Some(_)) => {
                // No room is left between them.
                for (j, x) in beside.iter().enumerate() {
                    was.push(x.clone());
                    let pos = if j < i { j } else { j + 1 } as f64 + 1.0;
                    if self.may_change_folder(x) { self.put_folder(Folder { pos, ..x.clone() }) }
                }
                i as f64 + 1.0
            }
            (Some(a), None) => a + 1.0,
            (None, Some(b)) => b - 1.0,
            (None, None) => 1.0,
        };
        self.put_folder(Folder { space, parent, pos, ..f });
        was
    }
}
