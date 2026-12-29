//! Spaces: Personal, and others beside it with their own folders, tags and Inbox. Without any other there is
//! nothing to see of them.
//!
//! A note and a folder each say which space they are in. What is in a folder is always in the folder's space.

use rune::{Color, El, Tx, col, el, icon, row, text};

use crate::app::App;
use crate::doc::new_id;
use crate::library::{Row, Scope, Undo};
use crate::popup::{self, At, Menu, Naming};
use crate::store::{Folder, Head, Write};
use crate::theme::{self, Theme};
use crate::sync::wire::Role;
use crate::{badge, icons, menu, share, tags, unspace};

/// `id` of a space as notes and folders have it. `None` is Personal.
pub type Id = Option<u64>;

#[derive(Clone, Debug, PartialEq)]
pub struct Space {
    pub id: u64,
    pub name: String,
    /// Its place among the others.
    pub pos: f64,
    /// What is on its badge: a colour, a small picture, or nothing for the first letter of its name.
    pub look: String,
}

/// What the window is about: everything, or one space.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Within {
    #[default]
    All,
    Only(Id),
}

impl Within {
    pub fn has(self, space: Id) -> bool {
        self == Within::All || self == Within::Only(space)
    }

    pub fn read(s: &str) -> Within {
        match s {
            "personal" => Within::Only(None),
            s => u64::from_str_radix(s, 16).map_or(Within::All, |id| Within::Only(Some(id))),
        }
    }

    fn write(self) -> String {
        match self {
            Within::All => "all".into(),
            Within::Only(None) => "personal".into(),
            Within::Only(Some(id)) => format!("{id:x}"),
        }
    }
}

/// A place a note can go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub space: Id,
    /// `None` is the Inbox of the space.
    pub folder: Option<u64>,
    pub depth: usize,
}

impl App {
    /// All of them, Personal first.
    pub fn all_spaces(&self) -> impl Iterator<Item = Id> {
        std::iter::once(None).chain(self.spaces.iter().map(|x| Some(x.id)))
    }

    /// Those that the sidebar shows.
    pub fn shown_spaces(&self) -> Vec<Id> {
        self.all_spaces().filter(|x| self.within.has(*x)).collect()
    }

    pub fn space_name(&self, id: Id) -> &str {
        id.and_then(|id| self.spaces.iter().find(|x| x.id == id)).map_or("Personal", |x| x.name.as_str())
    }

    pub fn within_name(&self) -> &str {
        match self.within {
            Within::All => "Everything",
            Within::Only(id) => self.space_name(id),
        }
    }

    /// The same for the top of the sidebar, where somebody with one space is in Personal.
    pub fn shown_name(&self) -> &str {
        if self.spaces.is_empty() { "Personal" } else { self.within_name() }
    }

    /// Shows one space, or everything, as it was left. The open note stays if it can be seen there.
    pub fn enter(&mut self, to: Within) {
        if self.within == to {
            return;
        }
        self.change_within(to);
        self.scope = self.kept_scopes.get(&to).copied().unwrap_or_default();
        self.relist();
        let there = match self.scope {
            Scope::Folder(id) => self.folder(id).is_some_and(|f| to.has(f.space)),
            Scope::Tag(t) => self.tags.iter().any(|x| x.0 == t),
            _ => true,
        };
        if !there {
            self.scope = Scope::All;
            self.relist();
        }
        let trash = self.scope == Scope::Trash;
        let seen = self.chosen().and_then(|id| self.note(id)).is_some_and(|h| to.has(h.space) && (trash || h.trashed.is_none()));
        if !seen {
            let first = self.rows.iter().find_map(|r| if let Row::Note(i) = r { Some(self.notes[*i].id) } else { None });
            match first {
                Some(id) => self.show_note(id),
                None => self.close_note(),
            }
        }
    }

    pub(crate) fn change_within(&mut self, to: Within) {
        self.kept_scopes.insert(self.within, self.scope);
        self.within = to;
        self.saver.write(Write::Setting("space", to.write()));
    }

    /// Something in `space` is about to be shown, which another space would hide.
    pub(crate) fn reach(&mut self, space: Id) {
        if !self.within.has(space) {
            self.change_within(Within::Only(space));
            self.scope = Scope::All;
            self.relist();
        }
    }

    pub fn add_space(&mut self, name: &str) -> u64 {
        let pos = self.spaces.last().map_or(1.0, |x| x.pos + 1.0);
        let x = Space { id: new_id(), name: name.trim().into(), pos, look: String::new() };
        let id = x.id;
        self.saver.write(Write::Space(x.clone()));
        self.spaces.push(x);
        id
    }

    pub fn rename_space(&mut self, id: u64, name: &str) {
        if let Some(x) = self.spaces.iter_mut().find(|x| x.id == id) {
            x.name = name.trim().into();
            self.saver.write(Write::Space(x.clone()));
        }
    }

    /// The space goes. What was in it is in `to` then.
    pub fn remove_space(&mut self, id: u64, to: Id, tx: &mut Tx) {
        let Some(at) = self.spaces.iter().position(|x| x.id == id).filter(|_| to != Some(id)) else { return };
        let space = self.spaces.remove(at);
        // Those around others first, so that each finds the one it is in.
        let all: Vec<u64> = self.tree_of(Some(id), true).into_iter().map(|x| x.0).chain(self.sections.iter().filter(|x| x.space == Some(id)).map(|x| x.id)).collect();
        let empty = all.is_empty();
        let theirs = all.clone();
        let folders: Vec<Folder> = self.tops(to).into_iter().map(|f| f.id).chain(all).filter_map(|x| self.folder(x).or(self.section(x)).cloned()).collect();
        // First what is in no section, then the sections, each with ours before theirs.
        let split = |s: &App, space: Id| {
            let all: Vec<u64> = s.tops(space).into_iter().map(|f| f.id).collect();
            let i = all.iter().position(|x| s.section(*x).is_some()).unwrap_or(all.len());
            (all[..i].to_vec(), all[i..].to_vec())
        };
        let ((a, c), (b, d)) = (split(self, to), split(self, Some(id)));
        for f in &theirs {
            self.change_folder(*f, |f| f.space = to);
        }
        if !c.is_empty() || !d.is_empty() {
            let order = [a, b, c, d].concat().into_iter().filter_map(|x| self.folder(x).or(self.section(x)).cloned()).collect();
            self.number(order);
        }
        self.sort_folders();
        let notes: Vec<u64> = self.place_many(|h| h.space == Some(id), |h| h.space = to).iter().map(|h| h.id).collect();
        let canvases = self.move_canvases(|c| c.space == Some(id), to);
        self.saver.write(Write::DropSpace(id));
        let (within, scope) = (self.within, self.scope);
        self.step_out(id, to);
        self.relist();
        let home = self.space_name(to).to_owned();
        let words = match (empty, notes.is_empty()) {
            (true, true) if !canvases.is_empty() => format!("{} removed. Its canvases are in {home} now", space.name),
            (true, true) => format!("{} removed", space.name),
            (false, true) => format!("{} removed. Its folders are in {home} now", space.name),
            _ => format!("{} removed. Its notes are in {home} now", space.name),
        };
        self.say(words, Some(Undo::Space { space, folders, notes, canvases, within, scope }), tx);
    }

    /// What is shown when a space isn't there any more: where what was in it went.
    pub(crate) fn step_out(&mut self, id: u64, to: Id) {
        let own = Within::Only(Some(id));
        self.kept_scopes.remove(&own);
        if self.within == own || self.spaces.is_empty() {
            self.change_within(if to.is_some() { Within::Only(to) } else { Within::All });
            self.kept_scopes.remove(&own);
        }
    }

    /// Takes away one that nothing is in, without a word.
    pub(crate) fn drop_empty_space(&mut self, id: u64) {
        let x = Some(id);
        if self.notes.iter().any(|h| h.space == x) || self.folders.iter().chain(&self.sections).any(|f| f.space == x) || self.apps.canvas.all.iter().any(|c| c.space == x) {
            return;
        }
        self.spaces.retain(|s| s.id != id);
        self.saver.write(Write::DropSpace(id));
        if self.within == Within::Only(x) || self.spaces.is_empty() { self.change_within(Within::All) }
        self.kept_scopes.remove(&Within::Only(x));
    }

    pub(crate) fn restore_space(&mut self, space: Space, folders: &[Folder], notes: &[u64], within: Within, scope: Scope) {
        let id = Some(space.id);
        self.saver.write(Write::Space(space.clone()));
        // Somebody may have put something in it meanwhile, and then it is there already.
        self.spaces.retain(|x| x.id != space.id);
        self.spaces.push(space);
        self.spaces.sort_by(|a, b| a.pos.total_cmp(&b.pos).then(a.id.cmp(&b.id)));
        for f in folders {
            self.change_folder(f.id, |x| (x.space, x.pos) = (f.space, f.pos));
        }
        self.sort_folders();
        let notes: std::collections::HashSet<u64> = notes.iter().copied().collect();
        self.place_many(|h| notes.contains(&h.id), |h| h.space = id);
        if self.within != within {
            self.change_within(within);
        }
        self.scope = scope;
        self.relist();
    }

    /// A folder and all that is in it go to another space.
    pub(crate) fn put_in(&mut self, id: u64, space: Id) {
        let all = self.inside(id);
        // A folder can only be in one of its own space, so those around it go first.
        let mut order: Vec<(usize, u64)> = all.iter().map(|f| (self.path(*f).len(), *f)).collect();
        order.sort_unstable();
        for (_, f) in order {
            self.change_folder(f, |f| f.space = space);
        }
        self.place_many(|h| h.space != space && h.folder.is_some_and(|f| all.contains(&f)), |h| h.space = space);
    }

    /// A note is in the space of its folder. One that was left behind when its folder went to another space goes there
    /// too, but not where others would see it.
    pub(crate) fn join_folders(&mut self) {
        let to: std::collections::HashMap<u64, Id> = self.folders.iter().filter(|f| self.others_in(f.space) == 0).map(|f| (f.id, f.space)).collect();
        let left = |h: &Head| h.folder.and_then(|f| to.get(&f)).is_some_and(|space| *space != h.space);
        if self.notes.iter().any(left) {
            self.place_many(left, |h| h.space = to[&h.folder.expect("it is in one")]);
        }
    }

    /// Where a note is, in words, for a list that shows notes of more than one space.
    pub fn place_name(&self, h: &Head) -> &str {
        match h.folder {
            None if h.space.is_some() && self.within == Within::All => self.space_name(h.space),
            _ => self.home_of(h),
        }
    }

    /// Its folder, or what keeps it when it is in none.
    pub fn home_of(&self, h: &Head) -> &str {
        if self.kept_by_people(h) { "People" } else { self.folder_name(h.folder) }
    }
}

// Drawing.

/// What stands for a space or for everything, 20 points wide.
pub fn mark(s: &App, t: Theme, w: Within) -> El {
    match w {
        Within::Only(Some(id)) => badge::view(s, t, id, 20.0),
        w => el().size(20.0, 20.0).center()
            .child(icon(if w == Within::All { &icons::LAYERS } else { &icons::USER }, 16.0).color(t.soft)),
    }
}

/// At the top of the sidebar.
pub fn switcher(s: &App, t: Theme) -> El {
    let name = s.shown_name().to_owned();
    let now = if s.spaces.is_empty() { Within::Only(None) } else { s.within };
    let open = matches!(s.menu, Some(Menu::Spaces { .. }));
    row().key("space").w_full().h(34.0).pl(7.0).pr(9.0).gap(8.0).items_center().radius(8.0)
        .fill(if open { t.chosen } else { Color::TRANSPARENT }).hover_fill(if open { t.chosen } else { t.wash })
        .role("button").label(format!("Space: {name}")).expanded(open).focusable(true).focus_ring(2.0, -2.0, t.ink)
        .on_press(|s: &mut App, tx: &mut Tx| popup::open(s, Menu::Spaces { at: At::Key("space".into()) }, tx))
        .child(mark(s, t, now))
        .child(text(name).font(theme::UI_STRONG).color(t.ink).grow(1.0).min_w(0.0).truncate())
        .child(icon(&icons::UPDOWN, 14.0).color(t.soft))
}

fn line(s: &App, t: Theme, i: usize, w: Within, name: &str) -> El {
    let on = s.within == w || s.spaces.is_empty();
    // On a phone there are no keys, and there are only ten.
    let key = (!t.phone && i < 10 && !s.spaces.is_empty()).then(|| text(i.to_string()).font(theme::UI_SMALL).color(t.soft));
    let n = if let Within::Only(Some(id)) = w { s.others_in(Some(id)) } else { 0 };
    let many = (n > 0).then(|| text(format!("{} people", n + 1)).font(theme::UI_SMALL).color(t.soft));
    row().key(format!("in{i}")).w_full().h(t.row(32.0)).pl(7.0).pr(9.0).gap(8.0).items_center().radius(8.0).hover_fill(t.chosen).press_fill(t.line)
        .role("menuitemradio").checked(on).label(name.to_owned()).focusable(true).focus_ring(2.0, -2.0, t.ink)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            popup::close(s, tx);
            if !s.spaces.is_empty() { s.enter(w) }
        })
        .child(mark(s, t, w))
        .child(text(name.to_owned()).font(if on { t.ui_on() } else { t.ui() }).color(t.ink).grow(1.0).min_w(0.0).truncate())
        .children(many)
        .children(key)
        .children(on.then(|| icon(&icons::CHECK, 15.0).color(t.soft)))
}

pub fn menu(s: &App, t: Theme, at: &At) -> El {
    let (a, b, c, d) = (at.clone(), at.clone(), at.clone(), at.clone());
    let rows = s.all_spaces().enumerate().map(|(i, id)| line(s, t, i + 1, Within::Only(id), s.space_name(id)));
    let own = if let Within::Only(Some(id)) = s.within { Some(id) } else { None };
    let ours = own.is_none_or(|id| s.shared(Some(id)).is_none_or(|x| x.role == Role::Owner));
    let alone = s.spaces.is_empty();
    let hint = alone.then(|| text("Keep work, a company or a family apart. Each space has its own folders, tags and people.").font(t.ui_small()).color(t.soft)
        .w_full().wrap().px(9.0).pt(2.0).pb(8.0));
    popup::list(t, "Spaces").w(264.0)
        .children((!alone).then(|| line(s, t, 0, Within::All, "Everything")))
        .children((!alone).then(|| menu::line(t)))
        .child(col().key("spaces").w_full().max_h(t.most(288.0)).scroll(rune::ScrollSpec { stick_bottom: false }).child(col().w_full().children(rows)))
        .child(menu::line(t))
        .children(own.map(|id| share::space_rows(s, t, id)).unwrap_or_default())
        .children(own.filter(|_| ours).map(|id| popup::act("m-rename", &icons::PEN, "Rename", t, move |s, tx| popup::name(s, Naming::Space(id), a.clone(), tx))))
        .children(own.filter(|_| ours).map(|id| badge::act(t, id, c.clone())))
        .child(popup::act("m-space", &icons::PLUS, "New space", t, move |s, tx| popup::name(s, Naming::NewSpace, b.clone(), tx)))
        .children(hint)
        .child(menu::line(t))
        .child(popup::act("m-import", &icons::DOWN, "Import notes", t, |s, tx| crate::bring::open(s, tx)))
        .children(own.map(|id| col().w_full().child(menu::line(t)).child(if ours {
            popup::act("m-remove", &icons::TRASH, "Remove space", t, move |s, tx| unspace::ask(s, id, d.clone(), tx))
        } else {
            popup::act("m-leave", &icons::LEFT, "Leave space", t, move |s, tx| share::leave(s, id, tx))
        })))
}

/// The number beside a space in the menu goes there.
pub(crate) fn number(s: &mut App, n: usize, tx: &mut Tx) -> bool {
    let to = match n {
        0 => Some(Within::All),
        n => s.all_spaces().nth(n - 1).map(Within::Only),
    };
    let Some(to) = to.filter(|_| !s.spaces.is_empty()) else { return false };
    popup::close(s, tx);
    s.enter(to);
    true
}

/// The other spaces, for a folder to go to.
pub fn carry_menu(s: &App, t: Theme, folder: u64) -> El {
    let from = s.folder(folder).and_then(|f| f.space);
    let rows = s.all_spaces().filter(|id| *id != from).enumerate().map(|(i, id)| {
        row().key(format!("in{i}")).w_full().h(t.row(32.0)).pl(7.0).pr(9.0).gap(8.0).items_center().radius(8.0).hover_fill(t.chosen).press_fill(t.line)
            .role("menuitem").label(s.space_name(id).to_owned()).focusable(true).focus_ring(2.0, -2.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                popup::close(s, tx);
                s.carry_folder(folder, id, tx);
            })
            .child(mark(s, t, Within::Only(id)))
            .child(text(s.space_name(id).to_owned()).font(theme::UI).color(t.ink).grow(1.0).min_w(0.0).truncate())
    });
    popup::list(t, "Move to a space")
        .child(col().key("spaces").w_full().max_h(t.most(288.0)).scroll(rune::ScrollSpec { stick_bottom: false }).child(col().w_full().children(rows)))
}

/// Tags of what is shown.
pub(crate) fn count_tags(s: &App) -> Vec<(String, usize)> {
    tags::count(s.notes.iter().filter(|h| s.within.has(h.space)))
}
