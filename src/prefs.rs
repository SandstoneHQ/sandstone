//! What each person chose for themselves: themes, the look of the page, keys. Kept with the notes on this device.

use crate::theme::Look;
use crate::themes::{self, Palette, Seed};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Light or dark, as the computer is.
    #[default]
    Auto,
    Light,
    Dark,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    pub mode: Mode,
    /// The themes for light and dark, by id.
    pub light: String,
    pub dark: String,
    pub own: Option<Seed>,
    pub look: Look,
    pub vim: bool,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs { mode: Mode::Auto, light: "white".into(), dark: "graphite".into(), own: None, look: Look::default(), vim: false }
    }
}

impl Prefs {
    /// A line for each setting. One that isn't known, or makes no sense, is left as it was at first.
    pub fn read(s: &str) -> Prefs {
        let mut p = Prefs::default();
        for line in s.lines() {
            let Some((k, v)) = line.split_once(' ') else { continue };
            match (k, v) {
                ("mode", "light") => p.mode = Mode::Light,
                ("mode", "dark") => p.mode = Mode::Dark,
                ("light", id) => p.light = id.into(),
                ("dark", id) => p.dark = id.into(),
                ("own", seed) => p.own = Seed::read(seed),
                ("face", f) => p.look.face = crate::theme::Face::read(f),
                ("size", n) => p.look.size = crate::theme::Size::read(n),
                ("wide", b) => p.look.wide = b == "yes",
                ("vim", b) => p.vim = b == "yes",
                _ => {}
            }
        }
        p
    }

    pub fn write(&self) -> String {
        let yes = |b| if b { "yes" } else { "no" };
        let mode = match self.mode { Mode::Auto => "auto", Mode::Light => "light", Mode::Dark => "dark" };
        let mut out = format!("mode {mode}\nlight {}\ndark {}\nface {}\nsize {}\nwide {}\nvim {}\n",
            self.light, self.dark, self.look.face.id(), self.look.size.id(), yes(self.look.wide), yes(self.vim));
        if let Some(o) = &self.own {
            out.push_str(&format!("own {}\n", o.line()));
        }
        out
    }

    pub fn is_dark(&self, system: bool) -> bool {
        match self.mode { Mode::Auto => system, Mode::Light => false, Mode::Dark => true }
    }

    pub fn palette(&self, id: &str) -> Option<Palette> {
        if id == "own" { self.own.as_ref().map(themes::own) } else { themes::find(id).cloned() }
    }

    /// The theme for light or for dark. One that is gone, or is the wrong side now, gives way to the first of ours.
    pub fn chosen(&self, dark: bool) -> Palette {
        let id = if dark { &self.dark } else { &self.light };
        self.palette(id).filter(|p| p.dark == dark)
            .unwrap_or_else(|| themes::find(if dark { "graphite" } else { "white" }).expect("a theme of ours").clone())
    }

    /// Every theme there is, somebody's own first.
    pub fn themes(&self) -> Vec<Palette> {
        self.own.iter().map(themes::own).chain(themes::all().iter().cloned()).collect()
    }

    /// Takes theme `id` for its side, and shows that side.
    pub fn choose(&mut self, id: &str, system: bool) {
        let Some(p) = self.palette(id) else { return };
        *(if p.dark { &mut self.dark } else { &mut self.light }) = id.into();
        if self.is_dark(system) != p.dark {
            self.mode = if p.dark { Mode::Dark } else { Mode::Light };
        }
    }

    pub fn make_own(&mut self, seed: Seed, system: bool) {
        self.own = Some(seed);
        for (side, first) in [(&mut self.light, "white"), (&mut self.dark, "graphite")] {
            if side == "own" {
                *side = first.into();
            }
        }
        self.choose("own", system);
    }
}
