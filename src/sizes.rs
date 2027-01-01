//! How large the words of notes are: everywhere, or in one space, folder or note. The nearest one counts. It is about
//! somebody's eyes and their screen, so it stays on this device and nobody else sees it.

use std::collections::HashMap;

use rune::{El, Tx, col, icon, row, text};

use crate::app::App;
use crate::store::Write;
use crate::theme::{self, Size, Theme};
use crate::{icons, ui};

/// What a size is for, the widest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum For {
    All,
    Space(u64),
    Folder(u64),
    Note(u64),
}

/// The sizes there are, in points.
const STEPS: [u8; 14] = [12, 13, 14, 15, 16, 17, 18, 19, 20, 22, 24, 26, 28, 32];

/// Those of spaces, folders and notes. The one for everywhere is with the rest of the look.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sizes(HashMap<For, u8>);

impl Sizes {
    /// `n1f 15`, a line for each.
    pub fn read(s: &str) -> Sizes {
        Sizes(s.lines().filter_map(|l| {
            let (of, size) = l.split_once(' ')?;
            let id = u64::from_str_radix(of.get(1..)?, 16).ok()?;
            let of = match of.get(..1)? { "s" => For::Space(id), "f" => For::Folder(id), "n" => For::Note(id), _ => return None };
            Some((of, size.parse().ok().filter(|n| STEPS.contains(n))?))
        }).collect())
    }

    fn write(&self) -> String {
        let mut all: Vec<String> = self.0.iter().filter_map(|(of, n)| Some(match of {
            For::All => return None,
            For::Space(id) => format!("s{id:x} {n}"),
            For::Folder(id) => format!("f{id:x} {n}"),
            For::Note(id) => format!("n{id:x} {n}"),
        })).collect();
        all.sort();
        all.join("\n")
    }
}

impl App {
    /// Everything the open note is in, from the note out.
    fn sized_by(&self) -> Vec<For> {
        let Some(h) = self.open.as_ref().filter(|_| self.in_notes() || self.web.is_some()) else { return vec![For::All] };
        let folders = h.folder.map(|f| self.path(f)).unwrap_or_default();
        std::iter::once(For::Note(h.id)).chain(folders.into_iter().map(For::Folder)).chain([For::Space(self.around(h.space).unwrap_or(0)), For::All]).collect()
    }

    /// The same for the page of an app.
    pub(crate) fn size_of_page(&self) -> (Size, For) {
        (self.sizes.0.get(&For::All).map_or(self.prefs.look.size, |n| Size(*n)), For::All)
    }

    /// How large the words of the open note are, and what says so.
    pub fn size_here(&self) -> (Size, For) {
        if !self.sizes.0.is_empty() {
            for of in self.sized_by() {
                if let Some(n) = self.sizes.0.get(&of) { return (Size(*n), of) }
            }
        }
        (self.prefs.look.size, For::All)
    }

    fn put_size(&mut self, of: For, n: u8) {
        if of == For::All { return self.set_prefs(|p, _| p.look.size = Size(n)) }
        self.sizes.0.insert(of, n);
        self.saver.write(Write::Setting("sizes", self.sizes.write()));
    }
}

/// One step larger or smaller, for whatever the size here is for.
pub fn step(s: &mut App, by: isize) -> bool {
    if s.aside() && s.web.is_none() { return false }
    let (now, of) = s.size_here();
    let now = now.points(s.phone.get());
    let at = STEPS.iter().position(|n| f32::from(*n) >= now).unwrap_or(STEPS.len() - 1);
    let Some(n) = at.checked_add_signed(by).and_then(|i| STEPS.get(i)) else { return true };
    s.put_size(of, *n);
    true
}

/// As it was at first.
pub fn usual(s: &mut App) -> bool {
    let of = s.size_here().1;
    if of == For::All { s.set_prefs(|p, _| p.look.size = Size::default()) } else {
        s.sizes.0.remove(&of);
        s.saver.write(Write::Setting("sizes", s.sizes.write()));
    }
    true
}

/// The size here is for this from now on. What was said for something nearer is forgotten.
fn belongs(s: &mut App, to: For) {
    let now = s.size_here().0.points(s.phone.get()) as u8;
    for of in s.sized_by().into_iter().take_while(|of| *of != to) { s.sizes.0.remove(&of); }
    s.saver.write(Write::Setting("sizes", s.sizes.write()));
    if to == For::All { return }
    s.put_size(to, now);
}

/// Less, how large it is, and more.
pub fn stepper(s: &App, t: Theme) -> El {
    let n = s.size_here().0.points(t.phone);
    let one = |key: &'static str, i, name: &'static str, by: isize, on: bool| {
        let b = el_button(t, key, name).child(icon(i, 16.0).color(if on { t.ink } else { t.soft.alpha(0.5) }));
        b.on_press(move |s: &mut App, _: &mut Tx| { step(s, by); })
    };
    row().w_full().h(if t.phone { 42.0 } else { 32.0 }).px(2.0).py(2.0).radius(8.0).fill(t.chosen).items_center().role("group").label("Size")
        .child(one("size-less", &icons::MINUS, "Smaller", -1, n > f32::from(STEPS[0])))
        .child(rune::el().grow(1.0).center().child(text(format!("{n:.0}")).key("size-now").font(theme::UI_ON).color(t.ink)))
        .child(one("size-more", &icons::PLUS, "Larger", 1, n < f32::from(STEPS[STEPS.len() - 1])))
}

fn el_button(t: Theme, key: &'static str, name: &'static str) -> El {
    rune::el().key(key).w(if t.phone { 44.0 } else { 34.0 }).h_full().radius(6.0).center().hover_fill(t.wash).press_fill(t.seg).role("button").label(name)
        .focusable(true).focus_ring(2.0, 0.0, t.ink).preserve_focus_on_press(true)
}

/// What the size is for. Nothing to choose while no note is open.
pub fn whose(s: &App, t: Theme) -> Option<El> {
    let h = s.open.as_ref().filter(|_| s.in_notes())?;
    let (_, now) = s.size_here();
    let mut all: Vec<(&'static str, &'static str, For)> = vec![("for-all", "All notes", For::All)];
    // With only one space that would be the same.
    if !s.spaces.is_empty() { all.push(("for-space", "Space", For::Space(s.around(h.space).unwrap_or(0)))) }
    // The folder that says it now, or the one the note is in.
    let folder = if let For::Folder(f) = now { Some(f) } else { h.folder };
    if let Some(f) = folder { all.push(("for-folder", "Folder", For::Folder(f))) }
    all.push(("for-note", "Note", For::Note(h.id)));
    let said = match now {
        For::All => "All notes on this device".to_owned(),
        For::Space(_) => format!("Every note in {}", s.space_name(h.space)),
        For::Folder(f) => format!("Every note in {}", s.folder_name(Some(f))),
        For::Note(_) => "Only this note".into(),
    };
    let choices = all.into_iter().map(|(key, name, of)| ui::side(t, key, name, of == now, move |s: &mut App, _: &mut Tx| belongs(s, of)));
    Some(col().w_full().gap(6.0).child(ui::label(t, "Use this size in")).child(ui::sides(t, "What the size is for").children(choices)).child(ui::small(t, said).w_full().truncate()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_kept_and_nonsense_is_left_out() {
        let all = Sizes([(For::Space(0), 15), (For::Folder(31), 14), (For::Note(u64::MAX), 22)].into_iter().collect());
        assert_eq!(Sizes::read(&all.write()), all);
        assert_eq!(Sizes::read("n1 400\nx1 15\nf 15\n\u{e9}1 15\nn1\nnzz 15"), Sizes::default());
    }
}
