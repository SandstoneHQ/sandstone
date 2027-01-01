//! A canvas in a folder: its row in the list, its menu, and going to another place.

use rune::{El, Tx, icon, row, text};

use super::{Canvas, Was, lost, touched};
use crate::app::App;
use crate::doc::new_id;
use crate::drag::{self, What};
use crate::icons;
use crate::library::Undo;
use crate::popup::{self, At, Menu, Naming};
use crate::{share, spaces};
use crate::store::Write;
use crate::theme::Theme;
use crate::ui;

/// How tall its row in the list is, with the room under it. There is more of that under the last one.
pub fn row_h(phone: bool, last: bool) -> f32 { row_tall(phone) + if last { 10.0 } else { 2.0 } }

fn row_tall(phone: bool) -> f32 { if phone { 48.0 } else { 34.0 } }

impl App {
    pub fn canvas(&self, id: u64) -> Option<&Canvas> {
        self.apps.canvas.all.iter().find(|c| c.id == id)
    }

    /// Those in this folder itself, in the order they were made.
    pub fn canvases_of(&self, folder: u64) -> impl Iterator<Item = &Canvas> {
        self.apps.canvas.all.iter().filter(move |c| c.folder == Some(folder))
    }

    /// It can go somewhere else, or be removed.
    pub fn may_take_canvas(&self, id: u64) -> bool {
        self.canvas(id).is_some_and(|c| self.may_draw(id) && self.may_add(c.space, c.folder))
    }

    /// The space and the folder of a note or a canvas.
    pub(crate) fn place_of(&self, id: u64) -> Option<(spaces::Id, Option<u64>)> {
        self.note(id).map(|h| (h.space, h.folder)).or_else(|| self.canvas(id).map(|c| (c.space, c.folder)))
    }

    /// An empty one, after all others. In a folder it is in the space of that.
    pub fn add_canvas(&mut self, name: &str, space: spaces::Id, folder: Option<u64>) -> Option<u64> {
        let space = folder.map_or(space, |f| self.folder(f).and_then(|f| f.space));
        if !self.may_add(space, folder) {
            self.refuse();
            return None;
        }
        let pos = self.apps.canvas.all.iter().map(|c| c.pos).fold(0.0, f64::max) + 1.0;
        let c = Canvas { id: new_id(), name: name.trim().into(), space, folder, pos };
        let id = c.id;
        self.saver.write(Write::Canvas(c.clone()));
        self.apps.canvas.all.push(c);
        touched(self);
        self.relist();
        Some(id)
    }

    /// To a folder, or out of every folder of `space`.
    pub fn move_canvas_to(&mut self, id: u64, space: spaces::Id, to: Option<u64>, tx: &mut Tx) {
        let space = if to.is_none() { self.around(space) } else { space };
        let Some(c) = self.canvas(id).cloned() else { return };
        if (c.space, c.folder) == (space, to) { return }
        if !self.may_take_canvas(id) || !self.may_add(space, to) { return self.refuse() }
        let was = self.canvases_were(&[id]);
        if let Some(c) = self.apps.canvas.all.iter_mut().find(|c| c.id == id) { (c.space, c.folder) = (space, to) }
        self.write_canvas(id);
        self.relist();
        let there = self.around(c.space) == self.around(space);
        let words = match to {
            Some(f) if there => format!("Moved to {}", self.folder_name(Some(f))),
            Some(f) => format!("Moved to {} in {}", self.folder_name(Some(f)), self.space_name(space)),
            None if there => "Moved out of the folder".to_owned(),
            None => format!("Moved to {}", self.space_name(space)),
        };
        let words = match self.seen_now(c.space, space) { Some(x) => format!("{words}. {x}"), None => words };
        self.say(words, Some(Undo::Canvases(was)), tx);
    }

    fn write_canvas(&mut self, id: u64) {
        if let Some(c) = self.canvas(id).cloned() { self.saver.write(Write::Canvas(c)) }
        touched(self);
    }

    /// Goes with everything on it. The message about it brings it back.
    fn remove_canvas(&mut self, id: u64, tx: &mut Tx) {
        if !self.may_take_canvas(id) { return self.refuse() }
        match self.saver.hand().things(id) {
            Ok(there) => self.take_canvas(id, there, tx),
            Err(_) => self.say("Nothing was removed, because the canvas could not be read", None, tx),
        }
    }

    /// Where these are now, to put them back there.
    pub(crate) fn canvases_were(&self, ids: &[u64]) -> Vec<Was> {
        self.apps.canvas.all.iter().filter(|c| ids.contains(&c.id)).map(|c| (c.id, c.space, c.folder)).collect()
    }

    /// Back to where they were. They may have new names since.
    pub(crate) fn canvases_back(&mut self, was: &[Was]) {
        for (id, space, folder) in was {
            if !self.has_space(*space) { continue }
            let folder = folder.filter(|f| self.folder(*f).is_some_and(|f| f.space == *space));
            let Some(c) = self.apps.canvas.all.iter_mut().find(|c| c.id == *id) else { continue };
            (c.space, c.folder) = (*space, folder);
            let c = c.clone();
            self.saver.write(Write::Canvas(c));
        }
        if !was.is_empty() { touched(self) }
    }

    /// Puts canvases in a folder, or in none of the space they are in. They go to the space of the folder.
    pub(crate) fn put_canvas_at(&mut self, ids: &[u64], folder: Option<u64>) {
        let space = folder.map(|f| self.folder(f).and_then(|f| f.space));
        let all: Vec<Canvas> = self.apps.canvas.all.iter_mut().filter(|c| ids.contains(&c.id)).map(|c| {
            (c.folder, c.space) = (folder, space.unwrap_or(c.space));
            c.clone()
        }).collect();
        for c in all { self.saver.write(Write::Canvas(c)) }
        touched(self);
    }

    /// Those that a folder was made with go with it, when that is taken back.
    pub(crate) fn drop_canvases(&mut self, ids: &[u64]) {
        for id in ids {
            lost(self, *id);
            self.saver.write(Write::DropCanvas(*id));
        }
        if !ids.is_empty() { touched(self) }
    }
}

/// Asks for a name and opens the new one.
pub fn ask(s: &mut App, space: spaces::Id, folder: Option<u64>, at: At, tx: &mut Tx) {
    popup::name(s, Naming::NewCanvas { space, folder }, at, tx);
}

/// One of the list. A press opens it.
pub fn line(s: &App, t: Theme, id: u64, last: bool) -> El {
    let Some(c) = s.canvas(id) else { return row() };
    let (name, words) = (c.name.clone(), c.name.clone());
    let r = row().key(format!("drawn{id:x}")).w_full().h(row_tall(t.phone)).px(10.0).gap(10.0).items_center().radius(8.0)
        .role("button").label(format!("{name}, canvas")).focusable(true).focus_ring(2.0, -2.0, t.ink)
        .on_press(move |s: &mut App, tx: &mut Tx| super::go(s, id, None, tx))
        .on_secondary_press(move |s: &mut App, p, tx| popup::open(s, Menu::Canvas { id, at: At::Point([p.x, p.y]) }, tx))
        .child(icon(&icons::CANVAS, if t.phone { 20.0 } else { 16.0 }).color(t.soft))
        .child(text(name).font(t.ui_strong()).color(t.ink).grow(1.0).min_w(0.0).truncate());
    let r = drag::source(t, r, What::Canvas(id), move |_| words.clone());
    row().w_full().h(row_h(t.phone, last)).items_start().child(if t.phone { r.press_fill(t.wash) } else { r.hover_fill(t.wash) })
}

/// The same on the page of a project, beside each other.
pub fn chip(s: &App, t: Theme, id: u64) -> Option<El> {
    let name = s.canvas(id)?.name.clone();
    Some(row().key(format!("drawn{id:x}")).h(t.tall(32.0)).max_w(300.0).px(11.0).gap(8.0).items_center().radius(8.0).border(1.0, t.line).hover_fill(t.wash).cursor(rune::Cursor::Pointer)
        .role("button").label(format!("{name}, canvas")).focusable(true).focus_ring(2.0, 1.0, t.ink).on_press(move |s: &mut App, tx: &mut Tx| super::go(s, id, None, tx))
        .on_secondary_press(move |s: &mut App, p, tx| popup::open(s, Menu::Canvas { id, at: At::Point([p.x, p.y]) }, tx))
        .child(icon(&icons::CANVAS, 15.0).color(t.soft)).child(text(name).font(crate::theme::UI).color(t.ink).min_w(0.0).truncate()))
}

pub fn menu(s: &App, t: Theme, id: u64, at: &At) -> Option<El> {
    let c = s.canvas(id)?;
    let (a, b, d) = (at.clone(), at.clone(), at.clone());
    let sharing = s.can_sync().then(|| popup::act("m-share", &icons::SHARE, "Share", t, move |s, tx| share::open(s, share::What::Canvas(id), d.clone(), tx)));
    let (may, takes) = (s.may_draw(id), s.may_take_canvas(id));
    let out = c.folder.filter(|_| takes && s.may_add(s.around(c.space), None)).map(|_| {
        let space = c.space;
        popup::act("m-out", &icons::UP, "Move out of the folder", t, move |s, tx| s.move_canvas_to(id, space, None, tx))
    });
    Some(popup::list(t, &c.name)
        .child(popup::act("m-open", &icons::CANVAS, "Open", t, move |s, tx| super::go(s, id, None, tx)))
        .children(sharing)
        .children(may.then(|| popup::act("m-rename", &icons::PEN, "Rename", t, move |s, tx| popup::name(s, Naming::Canvas(id), a.clone(), tx))))
        .children(takes.then(|| popup::act("m-move", &icons::FOLDER, "Move to folder", t, move |s, tx| popup::move_note(s, id, b.clone(), tx))))
        .children(out)
        .children(takes.then(|| ui::hair(t)))
        .children(takes.then(|| popup::act("m-remove", &icons::TRASH, "Remove", t, move |s, tx| s.remove_canvas(id, tx)))))
}
