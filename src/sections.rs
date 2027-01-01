//! Sections: titles in the sidebar, each with a line under it and folders under that.
//!
//! A section has a place among the folders that are in no other one, and everything after it up to the next section
//! is in it. So nothing about a folder changes when it goes to another section, only its place. What comes before the
//! first section is in none. In the store and between devices a section is a folder with a mark.

use rune::{El, Key, KeyEvent, Tx, col, el, icon, row, text};

use crate::app::App;
use crate::doc::new_id;
use crate::drag::{self, What};
use crate::library::Undo;
use crate::popup::{self, At, Menu, Naming, act};
use crate::shelf::Gap;
use crate::spaces::Id;
use crate::store::{Folder, Write};
use crate::theme::{self, Theme};
use crate::{icons, menu};
use crate::ui::SoftEdge;

/// How tall one is in the sidebar with the room around it, and the room above its name.
pub const TALL: f32 = 46.0;
pub const ABOVE: f32 = 14.0;
const PHONE: f32 = 62.0;
const NAME: f32 = 28.0;

/// A row of the sidebar under the name of a space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// With how many it is in.
    Folder(u64, usize),
    Section(u64),
}

impl App {
    pub fn section(&self, id: u64) -> Option<&Folder> {
        self.sections.iter().find(|f| f.id == id)
    }

    /// The sections of a space and its folders that are in no other one, in their order. The private ones are among them.
    pub(crate) fn tops(&self, space: Id) -> Vec<&Folder> {
        let mut all: Vec<&Folder> = self.folders.iter().filter(|f| f.parent.is_none()).chain(&self.sections).filter(|f| f.space == space || self.around(f.space) == space).collect();
        all.sort_by(|a, b| a.pos.total_cmp(&b.pos).then(a.id.cmp(&b.id)));
        all
    }

    /// What the sidebar has for a space, from top to bottom.
    pub fn lines(&self, space: Id) -> Vec<Line> {
        let mut out = Vec::new();
        let mut shown = true;
        let tree = self.tree_of(space, false);
        for top in self.tops(space) {
            if top.section {
                shown = !self.closed.contains(&top.id);
                out.push(Line::Section(top.id));
            } else if shown {
                let from = tree.iter().position(|x| x.0 == top.id).unwrap_or(tree.len());
                out.extend(tree[from..].iter().enumerate().take_while(|(i, x)| *i == 0 || x.1 > 0).map(|(_, x)| Line::Folder(x.0, x.1)));
            }
        }
        out
    }

    /// The section a folder is in, by the outermost folder around it.
    pub fn section_of(&self, folder: u64) -> Option<u64> {
        let top = *self.path(folder).first()?;
        let mut now = None;
        for x in self.tops(self.around(self.folder(top)?.space)) {
            if x.id == top {
                return now;
            }
            if x.section { now = Some(x.id) }
        }
        None
    }

    /// The outermost folders of a section, or of none.
    pub fn in_section(&self, space: Id, section: Option<u64>) -> Vec<u64> {
        let mut now = None;
        let mut out = Vec::new();
        for x in self.tops(space) {
            if x.section { now = Some(x.id) } else if now == section { out.push(x.id) }
        }
        out
    }

    /// What something goes after to be last in a section, or last before the first one. `None` is the very first place.
    pub(crate) fn end_of(&self, space: Id, section: Option<u64>, but: &[u64]) -> Option<u64> {
        self.in_section(space, section).into_iter().rfind(|id| !but.contains(id)).or(section)
    }

    /// A new one, after everything else in the space.
    pub fn add_section(&mut self, name: &str, space: Id) -> Option<u64> {
        if !self.may_add(space, None) {
            self.refuse();
            return None;
        }
        let pos = self.tops(space).last().map_or(1.0, |x| x.pos + 1.0);
        let x = Folder { id: new_id(), name: name.trim().into(), space, parent: None, pos, color: None, columns: None, section: true, project: None, due: None, templates: false };
        let id = x.id;
        self.saver.write(Write::Folder(x.clone()));
        self.sections.push(x);
        self.sort_folders();
        Some(id)
    }

    /// The title goes. Its folders are in the section above it then.
    pub fn remove_section(&mut self, id: u64, tx: &mut Tx) {
        let Some(x) = self.section(id).cloned() else { return };
        if !self.may_change_folder(&x) {
            return self.refuse();
        }
        let some = !self.in_section(x.space, Some(id)).is_empty();
        self.sections.retain(|f| f.id != id);
        self.saver.write(Write::DropFolder(id));
        self.relist();
        let words = if some { format!("{} removed. Its folders are still here", x.name) } else { format!("{} removed", x.name) };
        self.say(words, Some(Undo::Section(x)), tx);
    }

    pub(crate) fn restore_section(&mut self, mut x: Folder) {
        if !self.has_space(x.space) { x.space = None }
        self.sections.retain(|f| f.id != x.id);
        self.saver.write(Write::Folder(x.clone()));
        self.sections.push(x);
        self.sort_folders();
    }

    pub fn close_section(&mut self, id: u64) {
        if !self.closed.remove(&id) {
            self.closed.insert(id);
        }
        self.keep_closed();
    }

    /// So that a folder in it can be seen.
    pub(crate) fn open_section_of(&mut self, folder: u64) {
        if self.section_of(folder).is_some_and(|x| self.closed.remove(&x)) {
            self.keep_closed();
        }
    }

    fn keep_closed(&self) {
        let ids: Vec<String> = self.closed.iter().filter(|id| self.section(**id).is_some()).map(|id| format!("{id:x}")).collect();
        self.saver.write(Write::Setting("closed", ids.join(" ")));
    }

    /// Puts folders last in a section of their space, or in none.
    pub fn put_in_section(&mut self, ids: &[u64], section: Option<u64>, tx: &mut Tx) {
        let ids = self.outermost(ids);
        let Some(space) = ids.first().and_then(|id| self.folder(*id)).map(|f| self.around(f.space)) else { return };
        let after = self.end_of(space, section, &ids);
        self.move_folders(&ids, space, None, after, tx);
    }

    /// Makes a section for them and asks for its name.
    fn gather_in_section(&mut self, ids: &[u64], tx: &mut Tx) {
        let Some(space) = ids.first().and_then(|id| self.folder(*id)).map(|f| self.around(f.space)) else { return };
        let Some(to) = self.add_section("New section", space) else { return };
        self.put_in_section(ids, Some(to), tx);
        self.toast = None;
        popup::name(self, Naming::Section(to), At::Key(key(to)), tx);
        tx.scroll_into_view(key(to));
    }

    /// Puts a section with its folders after `after`, which isn't one of them, or first.
    pub fn move_section(&mut self, id: u64, after: Option<u64>) {
        let Some(x) = self.section(id).cloned() else { return };
        if !self.may_change_folder(&x) {
            return self.refuse();
        }
        let own: Vec<u64> = std::iter::once(id).chain(self.in_section(x.space, Some(id))).collect();
        let was: Vec<Folder> = self.tops(x.space).into_iter().cloned().collect();
        let (own, mut all): (Vec<Folder>, Vec<Folder>) = was.into_iter().partition(|f| own.contains(&f.id));
        let i = after.and_then(|a| all.iter().position(|f| f.id == a)).map_or(0, |i| i + 1);
        let n = own.len();
        let (lo, hi) = (i.checked_sub(1).map(|j| all[j].pos), all.get(i).map(|f| f.pos));
        let (from, step) = match (lo, hi) {
            (Some(a), Some(b)) => (a, (b - a) / (n + 1) as f64),
            (Some(a), None) => (a, 1.0),
            (None, Some(b)) => (b - (n + 1) as f64, 1.0),
            (None, None) => (0.0, 1.0),
        };
        if step > 1e-6 {
            for (k, f) in own.into_iter().enumerate() {
                self.put_folder(Folder { pos: from + step * (k + 1) as f64, ..f });
            }
        } else {
            all.splice(i..i, own);
            self.number(all);
        }
        self.sort_folders();
        self.relist();
    }

    /// Gives them whole numbers for their places, in this order.
    pub(crate) fn number(&mut self, all: Vec<Folder>) {
        for (i, f) in all.into_iter().enumerate() {
            let pos = i as f64 + 1.0;
            // Somebody can only read one of them, and that one stays where it is.
            if f.pos != pos && self.may_change_folder(&f) { self.put_folder(Folder { pos, ..f }) }
        }
    }

    /// One place up or down among the sections of its space.
    pub fn shift_section(&mut self, id: u64, down: bool) -> bool {
        let Some(space) = self.section(id).map(|x| x.space) else { return false };
        let all: Vec<u64> = self.sections.iter().filter(|x| x.space == space).map(|x| x.id).collect();
        let Some(i) = all.iter().position(|x| *x == id) else { return false };
        let after = if down {
            let Some(next) = all.get(i + 1) else { return false };
            self.end_of(space, Some(*next), &[])
        } else {
            if i == 0 { return false }
            // Under what comes before the one above.
            self.end_of(space, i.checked_sub(2).map(|j| all[j]), &[])
        };
        self.move_section(id, after);
        true
    }
}

pub fn key(id: u64) -> String {
    format!("section{id:x}")
}

/// A section is held at `y`, counted from the top of the first row of its space.
pub(crate) fn aim(s: &mut App, id: u64, y: f32) {
    let Some(space) = s.section(id).map(|x| x.space) else { return };
    let lines = s.lines(space);
    // Between two sections, and after the last.
    let mut places: Vec<(f32, usize)> = Vec::new();
    let mut top = 0.0;
    for (i, l) in lines.iter().enumerate() {
        if matches!(l, Line::Section(_)) { places.push((top, i)) }
        top += tall(l, s.phone.get());
    }
    places.push((top, lines.len()));
    let Some((_, i)) = places.into_iter().min_by(|a, b| (a.0 - y).abs().total_cmp(&(b.0 - y).abs())) else { return };
    // Before itself, or right after its own folders.
    let own = lines.iter().position(|l| *l == Line::Section(id)).unwrap_or(0);
    let next = lines.iter().skip(own + 1).position(|l| matches!(l, Line::Section(_))).map_or(lines.len(), |n| own + 1 + n);
    if i == own || i == next { return }
    let above = lines[..i].iter().rfind(|l| matches!(l, Line::Section(_))).map(|l| if let Line::Section(x) = l { *x } else { 0 });
    let under = i.checked_sub(1).map(|j| match lines[j] { Line::Folder(f, _) => f, Line::Section(x) => x });
    s.gap = Some(Gap { space, parent: None, after: s.end_of(space, above, &[]), under, depth: 0 });
}

pub(crate) fn tall(l: &Line, phone: bool) -> f32 {
    if matches!(l, Line::Section(_)) { if phone { PHONE } else { TALL } } else { crate::shelf::row_h(phone) }
}

fn on_key(s: &mut App, id: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let open = !s.closed.contains(&id);
    match ev.key {
        Key::Up | Key::Down if ev.mods.alt && ev.mods.shift => drop(s.shift_section(id, ev.key == Key::Down)),
        Key::Delete => s.remove_section(id, tx),
        Key::Backspace if ev.mods.cmd => s.remove_section(id, tx),
        Key::Left | Key::Right if ev.mods == rune::Mods::NONE && open == (ev.key == Key::Left) => s.close_section(id),
        _ => return false,
    }
    true
}

pub fn view(s: &App, t: Theme, id: u64) -> El {
    let Some(x) = s.section(id) else { return el() };
    let (space, open, empty) = (x.space, !s.closed.contains(&id), s.in_section(x.space, Some(id)).is_empty());
    let may = s.may_add(space, None);
    let held = s.hand.as_ref().is_some_and(|h| h.what == What::Section(id));
    let quiet = |on: bool| if t.phone || on { 1.0 } else { 0.0 };
    let add = format!("add-to{id:x}");
    let at = add.clone();
    let side = if t.phone { 24.0 } else { 22.0 };
    let mut r = row().key(key(id)).w_full().h(if t.phone { 44.0 } else { NAME }).items_center().gap(2.0).hover_group()
        .role("button").label(x.name.clone()).expanded(open).focusable(true).focus_ring(2.0, -2.0, t.ink).radius(6.0)
        .on_press(move |s: &mut App| s.close_section(id))
        .on_secondary_press(move |s: &mut App, p, tx| popup::open(s, Menu::Section { id, at: At::Point([p.x, p.y]) }, tx))
        .on_key(move |s: &mut App, ev, tx| on_key(s, id, ev, tx));
    if !t.phone { r = r.pl(9.0).pr(4.0) }
    r = r.child(text(x.name.clone()).font(theme::UI_LABEL).color(t.ink).min_w(0.0).shrink().truncate())
        .child(el().size(side, side).center().group_opacity(quiet(!open), 1.0)
            .child(icon(&icons::CHEV, if t.phone { 16.0 } else { 13.0 }).color(t.soft).rotate(if open { std::f32::consts::FRAC_PI_2 } else { 0.0 })))
        .child(el().grow(1.0))
        .children(may.then(|| el().key(add).size(t.tall(24.0), t.tall(24.0)).mr(if t.phone { -12.0 } else { 0.0 }).radius(6.0).center().hover_fill(t.chosen).group_opacity(quiet(empty), 1.0)
            .role("button").label(format!("New folder in {}", x.name)).help("New folder").focusable(true).focus_ring(2.0, 0.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| popup::name(s, Naming::New { parent: None, space, section: Some(id) }, At::Key(at.clone()), tx))
            .child(icon(&icons::PLUS, t.pic()).color(t.soft))));
    let r = drag::source(t, r, What::Section(id), move |s| s.section(id).map(|x| x.name.clone()).unwrap_or_default());
    let edge = if t.phone { 0.0 } else { 9.0 };
    let gap = s.gap.filter(|g| g.under == Some(id) || g.under.is_none() && s.lines(space).first() == Some(&Line::Section(id)) && g.space == space);
    let line = gap.map(|g| el().key("gap").absolute(edge, if g.under.is_some() { tall(&Line::Section(id), t.phone) - 2.0 } else { 4.0 }).w(s.shown_widths.get().side - if t.phone { 40.0 } else { 38.0 }).h(2.0).radius(1.0).fill(t.accent));
    // With a key, so that the keyboard stays on it when it moves.
    col().key(format!("part{id:x}")).w_full().h(tall(&Line::Section(id), t.phone)).pt(ABOVE).opacity(if held { 0.4 } else { 1.0 })
        .child(r).child(el().w_full().px(edge).child(el().w_full().h(1.0).fill(t.line))).children(line)
}

pub fn menu(s: &App, t: Theme, id: u64, at: &At) -> Option<El> {
    let x = s.section(id)?;
    let space = x.space;
    let (a, b) = (at.clone(), at.clone());
    let all: Vec<u64> = s.sections.iter().filter(|y| y.space == space).map(|y| y.id).collect();
    let (first, last) = (all.first() == Some(&id), all.last() == Some(&id));
    let open = !s.closed.contains(&id);
    let m = popup::list(t, &x.name).child(act("m-fold", if open { &icons::UP } else { &icons::DOWN }, if open { "Hide its folders" } else { "Show its folders" }, t, move |s, _| s.close_section(id)));
    if !s.may_change_folder(x) { return Some(m) }
    Some(m.child(act("m-inside", &icons::NEWF, "New folder here", t, move |s, tx| popup::name(s, Naming::New { parent: None, space, section: Some(id) }, a.clone(), tx)))
        .child(act("m-rename", &icons::PEN, "Rename", t, move |s, tx| popup::name(s, Naming::Section(id), b.clone(), tx)))
        .children((!first).then(|| act("m-up", &icons::RAISE, "Move up", t, move |s, _| { s.shift_section(id, false); })))
        .children((!last).then(|| act("m-down", &icons::LOWER, "Move down", t, move |s, _| { s.shift_section(id, true); })))
        .child(menu::line(t))
        .child(act("m-remove", &icons::MINUS, "Remove, keep folders", t, move |s, tx| s.remove_section(id, tx))))
}

/// The sections a folder can go to, or all that are chosen.
pub fn choose(s: &App, t: Theme, ids: &[u64]) -> Option<El> {
    let space = s.around(s.folder(*ids.first()?)?.space);
    // One inside another folder is in none until it is taken out.
    let now = |to: Option<u64>| ids.iter().all(|id| s.folder(*id).is_some_and(|f| f.parent.is_none()) && s.section_of(*id) == to);
    let some = s.sections.iter().any(|x| x.space == space);
    let own = |ids: &[u64]| ids.to_vec();
    let pick = |i: usize, name: &str, to: Option<u64>| {
        let ids = own(ids);
        let r = menu::item(format!("sec{i}"), if to.is_some() { &icons::SECTION } else { &icons::X }, name.to_owned(), t).el().focusable(true)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                popup::close(s, tx);
                s.picks = Default::default();
                s.put_in_section(&ids, to, tx);
            });
        if now(to) { r.child(icon(&icons::CHECK, 15.0).color(t.soft)) } else { r }
    };
    let rows: Vec<El> = s.sections.iter().filter(|x| x.space == space).enumerate().map(|(i, x)| pick(i + 1, &x.name, Some(x.id))).collect();
    let ids2 = own(ids);
    Some(popup::list(t, "Move to a section")
        .child(col().key("sections").w_full().max_h(t.most(288.0)).scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge().child(col().w_full().children(rows)))
        .children(some.then(|| pick(0, "No section", None)))
        .children(some.then(|| menu::line(t)))
        .child(act("m-new-section", &icons::PLUS, "New section", t, move |s, tx| {
            s.picks = Default::default();
            s.gather_in_section(&ids2, tx);
        })))
}
