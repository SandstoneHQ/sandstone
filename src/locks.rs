//! What somebody may change. Everything of their own, and what others let them. The server refuses the rest anyway,
//! so this is what keeps a page from pretending otherwise.

use rune::Tx;

use crate::app::App;
use crate::spaces::{self, Id};
use crate::store::{Folder, Head};
use crate::sync::wire::{Level, Role};

pub const SAYS: &str = "You can only read this";

impl App {
    /// What somebody may do with what is in this space, in this folder. Everything, where it is their own.
    pub fn allowed(&self, item: u64, space: Id, folder: Option<u64>) -> Level {
        if self.is_client() {
            return if crate::agents::client::level(self, space, folder) >= crate::agents::Level::Ask { Level::Edit } else { Level::Read };
        }
        let Some(x) = space.and_then(|id| self.sync.me.as_ref()?.space(id as i64)) else { return Level::Edit };
        match x.role {
            Role::Owner => return Level::Edit,
            Role::Member => return x.level,
            Role::Guest => {}
        }
        // What was said about a folder goes for all that is in it, and the most of it counts.
        let mut path = vec![item];
        path.extend(folder.map(|f| self.path(f)).unwrap_or_default());
        x.lets.iter().filter(|l| path.contains(&(l.item as u64))).map(|l| l.level).max().unwrap_or(Level::Read)
    }

    pub fn may_edit(&self, h: &Head) -> bool {
        self.allowed(h.id, h.space, h.folder) == Level::Edit
    }

    /// Something new can go there.
    pub fn may_add(&self, space: Id, folder: Option<u64>) -> bool {
        self.allowed(0, space, folder) == Level::Edit
    }

    /// It can leave the place where it is, or be gone for good. What somebody was let into, a folder or one note, stays where its owner has it.
    /// Only what is in that folder is theirs to take.
    pub fn may_take(&self, h: &Head) -> bool {
        self.may_edit(h) && self.may_add(h.space, h.folder)
    }

    pub fn may_take_folder(&self, f: &Folder) -> bool {
        self.may_change_folder(f) && self.may_add(f.space, f.parent) && (!self.is_private_folder(f) || self.may_unhide(f))
    }

    pub fn may_change_folder(&self, f: &Folder) -> bool {
        self.allowed(f.id, f.space, Some(f.id)) == Level::Edit
    }

    pub fn may_draw(&self, canvas: u64) -> bool {
        self.apps.canvas.all.iter().find(|c| c.id == canvas).is_none_or(|c| self.allowed(c.id, c.space, c.folder) == Level::Edit)
    }

    /// Whether somebody else may draw on it, as far as it is known here.
    pub(crate) fn others_may_draw(&self, who: i64, canvas: u64) -> bool {
        let Some(c) = self.apps.canvas.all.iter().find(|c| c.id == canvas) else { return true };
        let around = c.folder.map(|f| self.path(f)).unwrap_or_default();
        let Some(p) = c.space.and_then(|x| self.sync.me.as_ref()?.space(x as i64)?.people.iter().find(|p| p.id == who)) else { return true };
        if p.role != Role::Guest { return p.role == Role::Owner || p.level == Level::Edit }
        p.lets.is_empty() || p.lets.iter().any(|l| (l.item as u64 == canvas || around.contains(&(l.item as u64))) && l.level == Level::Edit)
    }

    /// The open note belongs to somebody who lets others only read it, or comment on it.
    pub fn locked(&self) -> bool {
        self.open.as_ref().is_some_and(|h| !self.may_edit(h))
    }

    /// The space for something new. As a guest somebody has only some of a space, so it goes to their own.
    pub fn home(&self) -> Id {
        let spaces::Within::Only(id) = self.within else { return None };
        id.filter(|_| self.may_add(id, None))
    }

    /// Something wasn't done, because it isn't theirs to change. It is said in place of what would have been said.
    pub fn refuse(&mut self) {
        self.refused = true;
    }

    /// True when it was said just now.
    pub(crate) fn say_refused(&mut self, tx: &mut Tx) -> bool {
        let new = self.refused;
        if new {
            self.say(SAYS, None, tx);
        }
        new
    }
}
