//! Other people: what they are called, and the round mark that stands for each.

use rune::{Color, El, TextStyle, el, row, text};

use crate::app::App;
use crate::spaces;
use crate::sync::wire::{Me, Person, Role, Space};
use crate::theme::{self, Theme};

/// Dark enough for white letters, and told apart without reading them.
const COLORS: [[u8; 3]; 10] = [[0x2f, 0x6b, 0x4f], [0x2b, 0x5c, 0x9e], [0x8a, 0x5a, 0x12], [0x6b, 0x4a, 0x86], [0x9b, 0x3b, 0x5a], [0x1f, 0x6e, 0x78], [0x7a, 0x4b, 0x3a], [0x5a, 0x66, 0x1f], [0x4a, 0x55, 0x8f], [0x8c, 0x3d, 0x2a]];
const MINE: [u8; 3] = [0x4a, 0x4a, 0x4a];

impl App {
    pub fn me(&self) -> Option<&Me> {
        self.sync.me.as_ref()
    }

    /// Syncing exists, so there is something to say about it.
    pub fn can_sync(&self) -> bool {
        self.sync.place.is_some()
    }

    /// Everything from the other devices was never here yet, and it is being asked for.
    pub fn arriving(&self) -> bool {
        use crate::sync::line::Now;
        self.notes.is_empty() && self.me().is_some_and(|m| m.spaces.iter().any(|x| x.open)) && self.sync.now != Now::Here && !self.sync.away
    }

    /// What to say in the place of a picture or a file that isn't on this device.
    pub fn not_here(&self, picture: bool) -> &'static str {
        match (self.me(), self.sync.now, picture) {
            (None, _, true) => "This picture is not on this device",
            (None, _, false) => "This file is not on this device",
            (_, crate::sync::line::Now::Offline, true) => "This picture downloads when you are online",
            (_, crate::sync::line::Now::Offline, false) => "This file downloads when you are online",
            (_, _, true) => "This picture is downloading",
            (_, _, false) => "This file is downloading",
        }
    }

    /// The space as the server knows it. `None` is Personal.
    pub fn shared(&self, space: spaces::Id) -> Option<&Space> {
        let me = self.me()?;
        me.space(space.map_or_else(|| me.personal(), |x| Some(x as i64))?)
    }

    /// Everybody somebody shares something with.
    pub fn everybody(&self) -> impl Iterator<Item = &Person> {
        self.me().into_iter().flat_map(|m| &m.spaces).flat_map(|x| &x.people)
    }

    /// The agents that were let into the spaces somebody is in.
    pub fn helpers(&self) -> impl Iterator<Item = &Person> {
        self.me().into_iter().flat_map(|m| &m.spaces).flat_map(|x| &x.helpers)
    }

    pub fn person(&self, id: i64) -> Option<&Person> {
        self.everybody().chain(self.helpers()).find(|p| p.id == id)
    }

    pub fn is_me(&self, id: i64) -> bool {
        id == 0 || self.me().is_some_and(|m| m.id == id)
    }

    /// What to call somebody.
    pub fn called(&self, id: i64) -> String {
        if self.is_me(id) {
            return "You".into();
        }
        let agent = || self.me()?.agents.iter().find(|a| a.id == id).map(|a| a.name.clone());
        self.person(id).map(|p| p.name.clone()).or_else(agent).unwrap_or_else(|| "Somebody who left".into())
    }

    /// Everybody has a colour of their own until there are more people than colours.
    pub fn color_of(&self, id: i64) -> Color {
        if self.is_me(id) {
            return theme::color(MINE);
        }
        let mut before: Vec<i64> = self.everybody().map(|p| p.id).filter(|p| *p < id && !self.is_me(*p)).collect();
        before.sort_unstable();
        before.dedup();
        theme::color(COLORS[before.len() % COLORS.len()])
    }

    /// The colour that one more person would have. One's own is grey, and a caret on another device has to be seen.
    pub fn color_of_next(&self) -> Color {
        let mut all: Vec<i64> = self.everybody().map(|p| p.id).filter(|p| !self.is_me(*p)).collect();
        all.sort_unstable();
        all.dedup();
        theme::color(COLORS[all.len() % COLORS.len()])
    }

    /// Those in this space beside somebody.
    pub fn others_in(&self, space: spaces::Id) -> usize {
        self.shared(space).map_or(0, |x| x.people.iter().filter(|p| !self.is_me(p.id) && p.role != Role::Guest).count())
    }

    /// Everybody else who sees what is in a place: those in its space, and guests of the folder or of one around it.
    pub fn seen_by(&self, space: spaces::Id, folder: Option<u64>) -> std::collections::HashSet<i64> {
        let Some(x) = self.shared(space) else { return Default::default() };
        let guests = folder.into_iter().flat_map(|f| self.guests_of(f, space, Some(f))).map(|(p, _)| p.id);
        x.people.iter().filter(|p| p.role != Role::Guest && !self.is_me(p.id)).map(|p| p.id).chain(guests).collect()
    }

    /// Somebody else can see this, because of its space or because they were let in.
    pub fn is_shared(&self, item: u64, space: spaces::Id, folder: Option<u64>) -> bool {
        let Some(x) = self.shared(space) else { return false };
        x.role == Role::Guest || self.others_in(space) > 0 || self.guests_of(item, space, folder).next().is_some()
    }

    /// Guests who can open this, themselves let into it or into a folder around it, and which of the two.
    pub fn guests_of(&self, item: u64, space: spaces::Id, folder: Option<u64>) -> impl Iterator<Item = (&Person, crate::sync::wire::Let)> {
        let mut path = vec![item];
        path.extend(folder.map(|f| self.path(f)).unwrap_or_default());
        self.shared(space).into_iter().flat_map(|x| &x.people).filter(|p| p.role == Role::Guest)
            .filter_map(move |p| p.lets.iter().filter(|l| path.contains(&(l.item as u64))).max_by_key(|l| l.level).map(|l| (p, *l)))
    }
}

/// One for somebody who has no account, from the number of their page.
pub fn color_for(id: u64) -> Color {
    theme::color(COLORS[(id.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 32) as usize % COLORS.len()])
}

pub fn initial(name: &str) -> String {
    name.trim().chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default()
}

/// The first letter of somebody's name in their colour.
pub fn mark(s: &App, id: i64, size: f32) -> El {
    // An agent has the logo it has everywhere.
    if let Some(a) = s.agents.get(&crate::agents::far::id(id)).and_then(|a| a.there.as_ref()) {
        return el().size(size, size).min_w(size).radius(size / 2.0).center().fill(Color::WHITE).border(1.0, Color::BLACK.alpha(0.14)).child(crate::agents::view::plain_glyph(&a.kind, (size * 0.6).round()));
    }
    let name = if s.is_me(id) { s.me().map_or("You", |m| m.name.as_str()).to_owned() } else { s.called(id) };
    round(&initial(&name), s.color_of(id), size)
}

pub fn round(letter: &str, color: Color, size: f32) -> El {
    let st: TextStyle = if size < 30.0 { theme::UI_LETTER } else { theme::UI_STRONG };
    el().size(size, size).min_w(size).radius(size / 2.0).center().fill(color).child(text(letter.to_owned()).font(st).color(Color::WHITE))
}

/// A person in a list, with room for more at the right.
pub fn line(t: Theme, face: El, name: &str, more: &str) -> El {
    let who = text(name.to_owned()).font(theme::UI).color(t.ink).min_w(0.0).truncate();
    // What is beside it gives way first. A name is whole unless it is a long one.
    let who = if more.is_empty() { who.shrink() } else { who.shrink_by(1.0).max_w(if t.phone { 112.0 } else { 200.0 }) };
    // A few letters of it say nothing: "5 people" stays whole, and of what is longer there is enough to know it by.
    let least = if more.chars().count() <= 10 { None } else { Some(64.0) };
    row().w_full().min_h(34.0).gap(10.0).items_center().child(face)
        .child(row().grow(1.0).min_w(0.0).gap(7.0).items_center()
            .child(who)
            .children((!more.is_empty()).then(|| {
                let e = text(more.to_owned()).font(theme::UI_SMALL).color(t.soft);
                match least { None => e.shrink_by(0.0), Some(w) => e.min_w(w).shrink_by(4000.0).truncate() }
            })))
}
