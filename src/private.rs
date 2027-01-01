//! Private folders. Only some of those who are in a space know that there is one, and what is in it. Each is a small space of its own in
//! the space around it, with its own key and its own people, and holds one folder with everything in it. So nothing about who can read
//! something hangs on where it is drawn: here a private folder is a folder among the others, with a lock.

use rune::{El, Tx, text};

use crate::app::App;
use crate::theme::{self, Theme};
use crate::{icons, popup};
use crate::doc::new_id;
use crate::library::Undo;
use crate::spaces::{Id, Space, Within};
use crate::store::{Folder, Write};
use crate::sync::wire::Role;

/// Which spaces are shown, with the private folders in them.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown(Within, Vec<u64>);

impl Shown {
    pub fn all() -> Shown { Shown(Within::All, Vec::new()) }

    pub fn of(w: Within, private: &[Space]) -> Shown {
        let Within::Only(Some(id)) = w else { return Shown(w, Vec::new()) };
        Shown(w, private.iter().filter(|x| x.within == Some(id)).map(|x| x.id).collect())
    }

    pub fn has(&self, space: Id) -> bool {
        self.0 == Within::All || self.0 == Within::Only(space) || space.is_some_and(|x| self.1.contains(&x))
    }
}

/// The private folders of a space that was removed, and what was in them.
#[derive(Clone, Debug, Default)]
pub struct Inner {
    pub spaces: Vec<Space>,
    folders: Vec<Folder>,
    notes: Vec<(u64, u64)>,
    canvases: Vec<crate::apps::canvas::Was>,
}

pub const STAYS: &str = "A private folder can\u{2019}t go into another one";

/// How many seconds a private folder is empty before it goes. Nobody can undo what emptied it any more then.
const EMPTY: f64 = 60.0;

impl App {
    /// What the window is about.
    pub fn shown(&self) -> Shown { self.seen_in(self.within) }

    pub fn seen_in(&self, w: Within) -> Shown { Shown::of(w, &self.private) }

    pub fn private_in(&self, space: u64) -> impl Iterator<Item = &Space> { self.private.iter().filter(move |x| x.within == Some(space)) }

    pub fn is_private(&self, space: Id) -> bool { space.is_some_and(|x| self.private.iter().any(|p| p.id == x)) }

    /// The space that somebody sees something in: for what is in a private folder, the one around that. An agent can be let into the folder
    /// alone, and then it stands by itself.
    pub fn around(&self, space: Id) -> Id {
        space.and_then(|x| self.private.iter().find(|p| p.id == x)).and_then(|p| p.within).filter(|w| self.spaces.iter().any(|x| x.id == *w)).or(space)
    }

    /// Those that stand by themselves.
    pub(crate) fn alone(&self) -> impl Iterator<Item = &Space> { self.private.iter().filter(|p| self.around(Some(p.id)) == Some(p.id)) }

    /// The space that a folder is kept in, which for a private one is its own.
    pub fn kept_in(&self, folder: Option<u64>, space: Id) -> Id { folder.and_then(|f| self.folder(f)).map_or(space, |f| f.space) }

    /// The folder itself, and not one inside it.
    pub fn is_private_folder(&self, f: &Folder) -> bool { f.parent.is_none() && self.is_private(f.space) }

    /// The folder that a private one is seen as.
    pub fn private_folder(&self, space: u64) -> Option<&Folder> { self.folders.iter().find(|f| f.space == Some(space) && f.parent.is_none()) }

    /// A lock where only some of those in the space can open it, and a flag for a project.
    pub fn folder_icon(&self, id: u64) -> &'static rune::Icon {
        match self.folder(id) {
            Some(f) if f.templates => &icons::TEMPLATE,
            Some(f) if self.is_private_folder(f) => &icons::FOLDER_LOCK,
            Some(f) if f.project.is_some() => &icons::FLAG,
            _ => &icons::FOLDER,
        }
    }

    /// What a space or a private folder is called.
    pub fn called_space(&self, id: u64) -> &str {
        match self.private.iter().find(|p| p.id == id) {
            Some(p) => self.private_folder(id).map_or(&p.name, |f| &f.name),
            None => self.space_name(Some(id)),
        }
    }

    /// This person decides who is in a space: it is theirs, and others can be in it.
    pub fn owns(&self, space: Id) -> bool {
        space.is_some() && self.shared(space).is_none_or(|x| x.role == Role::Owner && !x.personal)
    }

    /// Whether a private folder can be in this one. One that isn't among the spaces can be a private folder itself, which was removed here a
    /// moment ago and comes back because somebody put something into it.
    fn holds_private(&self, space: Id) -> bool { self.owns(space) && self.spaces.iter().any(|x| Some(x.id) == space) }

    /// Whether this one can be made private. Inside of a private folder everything is already.
    pub fn may_hide(&self, f: &Folder) -> bool { !f.section && self.me().is_some() && self.holds_private(f.space) }

    pub fn may_unhide(&self, f: &Folder) -> bool { self.is_private_folder(f) && self.owns(self.around(f.space)) }

    pub(crate) fn add_hidden(&mut self, name: &str, around: u64) -> u64 {
        let pos = self.private.last().map_or(1.0, |x| x.pos + 1.0);
        let x = Space { id: new_id(), name: name.trim().into(), pos, look: String::new(), within: Some(around) };
        let id = x.id;
        self.saver.write(Write::Space(x.clone()));
        self.private.push(x);
        id
    }

    /// A new one with nothing in it, last of those in no section.
    pub fn add_private(&mut self, name: &str, space: Id) -> Option<u64> {
        let Some(around) = space.filter(|_| self.holds_private(space)) else {
            self.refuse();
            return None;
        };
        let at = self.add_hidden(name, around);
        Some(self.add_folder_as(new_id(), name, None, Some(at)))
    }

    /// Everybody but the owner loses the folder and all that is in it, until they are let in.
    pub fn make_private(&mut self, id: u64, tx: &mut Tx) -> bool {
        let Some(f) = self.folder(id).cloned() else { return false };
        let Some(around) = f.space.filter(|_| self.may_hide(&f)) else {
            self.refuse();
            self.say_refused(tx);
            return false;
        };
        let inside: Vec<u64> = self.notes.iter().filter(|h| h.folder.is_some_and(|x| self.path(x).contains(&id))).map(|h| h.id).collect();
        let shown = inside.into_iter().filter(|x| crate::public::hide(self, *x)).count();
        let at = self.add_hidden(&f.name, around);
        // It is among the outermost then. From inside another folder it goes after that.
        let after = if f.parent.is_none() { self.before(id) } else { self.path(id).first().copied() };
        let was = self.settle(id, Some(at), None, after);
        self.put_in(id, Some(at));
        self.filled.insert(at, None);
        self.sort_folders();
        self.relist();
        let web = match shown { 0 => "", 1 => ". The public link in it is off", _ => ". The public links in it are off" };
        self.say(format!("Only you can open {} now{web}", f.name), Some(Undo::Folders(was)), tx);
        true
    }

    /// The other way round: it is a folder like the others.
    pub fn open_private(&mut self, id: u64, tx: &mut Tx) {
        let Some(f) = self.folder(id).cloned() else { return };
        if !self.may_unhide(&f) {
            self.refuse();
            self.say_refused(tx);
            return;
        }
        let to = self.around(f.space);
        self.change_folder(id, |x| x.space = to);
        self.put_in(id, to);
        self.relist();
        self.say(format!("Everybody in {} can open {} now", self.space_name(to), f.name), Some(Undo::Folders(vec![f])), tx);
    }

    /// Said when something comes out of a private folder, because others see it from then on.
    pub(crate) fn seen_now(&self, from: Id, to: Id) -> Option<String> {
        (self.is_private(from) && !self.is_private(to) && self.around(from) == to && self.others_in(to) > 0).then(|| format!("Everybody in {} can see it now", self.space_name(to)))
    }

    /// The folder for something that was in a private one, when its own is gone. Without one nobody would find it.
    pub(crate) fn home_in(&mut self, space: Id) -> Option<u64> {
        let id = space.filter(|_| self.is_private(space))?;
        if let Some(f) = self.private_folder(id) { return Some(f.id) }
        if !self.may_add(space, None) { return None }
        let name = self.private.iter().find(|p| p.id == id)?.name.clone();
        Some(self.add_folder_as(new_id(), &name, None, space))
    }

    /// Takes away those that nothing is in any more, not even in the Trash. Only once nobody can undo what emptied them, here or on another
    /// device, and once this device has heard everything: our server says no as long as there is something. One that this device never saw
    /// anything in may be one that another device makes just now, and what goes in there is still on its way.
    pub(crate) fn drop_empty_private(&mut self, clock: f64, tx: &mut Tx) {
        self.bring_home();
        if self.private.is_empty() { return }
        let empty = |id: u64| {
            let x = Some(id);
            !self.notes.iter().any(|h| h.space == x) && !self.folders.iter().any(|f| f.space == x) && !self.apps.canvas.all.iter().any(|c| c.space == x)
        };
        let all: Vec<u64> = self.private.iter().filter(|p| self.owns(Some(p.id)) && empty(p.id)).map(|p| p.id).collect();
        self.tidied.retain(|x| all.contains(x));
        // Also while something else keeps it from going, or it would never be known that there was something in it.
        for p in &self.private { if !all.contains(&p.id) && !empty(p.id) { self.filled.insert(p.id, None); } }
        if self.toast.is_some() || !self.going.is_empty() || !crate::sync::is_quiet(self) { return }
        for id in all {
            let Some(since) = self.filled.get_mut(&id) else { continue };
            let at = *since.get_or_insert(clock) + EMPTY;
            if clock + 1e-4 < at { tx.wake_at(at); continue }
            // Once is enough. When it is back, there is something in it that this device can't see.
            if !self.tidied.insert(id) { continue }
            self.private.retain(|p| p.id != id);
            self.saver.write(Write::DropSpace(id));
        }
    }

    /// It was made in a space that somebody removed at the same moment, on another device. Nobody else knew of it, so all of it is their own.
    fn bring_home(&mut self) {
        let Some(me) = self.me().filter(|m| self.sync.now == crate::sync::line::Now::Here && !m.is_agent()) else { return };
        let lost = |p: &&Space| p.within.is_some_and(|w| !self.spaces.iter().any(|x| x.id == w) && me.space(w as i64).is_none()) && me.space(p.id as i64).is_none();
        let Some(around) = self.private.iter().find(lost).and_then(|p| p.within) else { return };
        self.empty_private(around);
        self.drop_private(around);
        self.relist();
    }

    /// Before the space goes that they are in: what is in its private folders goes to Personal. Gives how it was.
    pub(crate) fn empty_private(&mut self, around: u64) -> Inner {
        let spaces: Vec<Space> = self.private_in(around).cloned().collect();
        let theirs = |x: Id| x.is_some_and(|x| spaces.iter().any(|p| p.id == x));
        // The outer ones first, so that each finds the one it is in when it comes back.
        let mut folders: Vec<Folder> = self.folders.iter().filter(|f| theirs(f.space)).cloned().collect();
        folders.sort_by_key(|f| self.path(f.id).len());
        let notes: Vec<(u64, u64)> = self.notes.iter().filter(|h| theirs(h.space)).filter_map(|h| Some((h.id, h.space?))).collect();
        let drawn: Vec<u64> = self.apps.canvas.all.iter().filter(|c| theirs(c.space)).map(|c| c.id).collect();
        let canvases = self.canvases_were(&drawn);
        for f in folders.iter().filter(|f| f.parent.is_none()) {
            self.change_folder(f.id, |f| f.space = None);
            self.put_in(f.id, None);
        }
        self.place_many(|h| theirs(h.space), |h| h.space = None);
        self.move_canvases(|c| theirs(c.space), None);
        Inner { spaces, folders, notes, canvases }
    }

    pub(crate) fn drop_private(&mut self, around: u64) {
        let ids: Vec<u64> = self.private_in(around).map(|x| x.id).collect();
        self.private.retain(|x| x.within != Some(around));
        for id in ids { self.saver.write(Write::DropSpace(id)) }
    }

    pub(crate) fn keep_private(&mut self, spaces: Vec<Space>) {
        for x in spaces {
            self.private.retain(|y| y.id != x.id);
            self.saver.write(Write::Space(x.clone()));
            self.private.push(x);
        }
    }

    pub(crate) fn fill_private(&mut self, inner: Inner) {
        self.keep_private(inner.spaces);
        for f in inner.folders { self.change_folder(f.id, |x| (x.space, x.pos) = (f.space, f.pos)) }
        let to: std::collections::HashMap<u64, u64> = inner.notes.into_iter().collect();
        self.place_many(|h| to.contains_key(&h.id), |h| h.space = to.get(&h.id).copied());
        self.canvases_back(&inner.canvases);
        self.sort_folders();
    }

}

/// Everybody sees it from then on, and what they have read can't be taken back. So this is the one thing about folders that is asked first.
pub fn ask(s: &App, t: Theme, id: u64) -> Option<El> {
    let f = s.folder(id).filter(|f| s.may_unhide(f))?;
    let to = s.around(f.space);
    let n = s.others_in(to);
    let who = if n == 1 { "1 other person".to_owned() } else { format!("{n} other people") };
    Some(popup::list(t, "Open to everybody").w(300.0)
        .child(text(format!("Open {} to everybody?", f.name)).font(theme::UI_STRONG).color(t.ink).w_full().wrap().px(9.0).pt(8.0).pb(3.0))
        .child(text(format!("The {who} in {} can read all that is in it then.", s.space_name(to))).font(t.ui_small()).color(t.soft).w_full().wrap().px(9.0).pb(6.0))
        .child(popup::act("m-unhide-yes", &icons::FOLDER, "Open to everybody", t, move |s, tx| s.open_private(id, tx))))
}
