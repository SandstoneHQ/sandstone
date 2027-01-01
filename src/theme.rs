//! The look, from the approved design: `design/app/style.css` and `DESIGN.md`. Colours come from `themes.rs`.
//! Lengths are CSS pixels there and points here, which are the same size.

use rune::{Color, Family, TextStyle};

use crate::doc::Kind;
use crate::themes::{Palette, Rgb, mix};

/// The typeface of the notes. The interface is always in Figtree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Face {
    #[default]
    Sans,
    Serif,
    Mono,
}

impl Face {
    pub fn id(self) -> &'static str {
        match self { Face::Sans => "sans", Face::Serif => "serif", Face::Mono => "mono" }
    }

    pub fn read(s: &str) -> Face {
        match s { "serif" => Face::Serif, "mono" => Face::Mono, _ => Face::Sans }
    }
}

/// How large the words of a note are, in points. 0 is what suits the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Size(pub u8);

impl Size {
    /// For a note read as a web page.
    pub const PAGE: Size = Size(18);

    pub fn id(self) -> String {
        if self.0 == 0 { "m".into() } else { self.0.to_string() }
    }

    /// There were three of them once.
    pub fn read(s: &str) -> Size {
        match s { "s" => Size(15), "l" => Size(19), n => Size(n.parse().ok().filter(|n| (12..=32).contains(n)).unwrap_or(0)) }
    }

    /// A phone is held closer and moves, so it has a little more.
    pub fn points(self, phone: bool) -> f32 {
        match self.0 { 0 if phone => 17.0, 0 => 16.0, n => f32::from(n) }
    }
}

/// How the page of a note looks.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    pub face: Face,
    pub size: Size,
    pub wide: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub dark: bool,
    pub bg: Color,
    pub paper: Color,
    pub lift: Color,
    pub ink: Color,
    pub soft: Color,
    /// Only for the caret, a text selection and today.
    pub accent: Color,
    pub on_accent: Color,
    pub line: Color,
    pub hair: Color,
    pub wash: Color,
    /// The chosen row in a list.
    pub chosen: Color,
    /// The pressed side of a segmented control.
    pub seg: Color,
    pub selection: Color,
    /// The search button in the sidebar.
    pub field: Color,
    pub field_hover: Color,
    /// Dark things that float: the format bar and messages.
    pub over: Color,
    pub on_over: Color,
    /// Behind highlighted words.
    pub mark: Color,
    pub red: Color,
    pub violet: Color,
    pub green: Color,
    pub yellow: Color,
    pub blue: Color,
    pub look: Look,
    /// On a phone: larger letters in lists and menus, and everything as tall as a finger needs.
    pub phone: bool,
    /// A Mac draws its three buttons over the window.
    pub lights: bool,
    /// What the phone keeps at each edge, for the time, the camera and its own bar.
    pub room: crate::phone::Room,
}

/// The highlight button's own colours, the same in every theme.
pub fn marker() -> (Color, Color) {
    (Color::srgb_u8(0xff, 0xe2, 0x7a), Color::srgb_u8(0x1c, 0x1c, 0x1c))
}

pub fn color(c: Rgb) -> Color {
    Color::srgb_u8(c[0], c[1], c[2])
}

impl Theme {
    pub fn new(p: &Palette, look: Look) -> Theme {
        let dark = p.dark;
        let ink = color(p.ink);
        let ink_at = |light: f32, dim: f32| ink.alpha(if dark { dim } else { light });
        let field = if dark { p.lift } else { p.paper };
        let accent = color(p.accent);
        let [red, violet, green, yellow, blue] = p.hues.map(color);
        Theme {
            dark, look, ink, accent, red, violet, green, yellow, blue,
            phone: false,
            lights: false,
            room: Default::default(),
            bg: color(p.bg),
            paper: color(p.paper),
            lift: color(p.lift),
            soft: color(p.soft),
            on_accent: color(p.on_accent),
            line: ink_at(0.13, 0.16),
            hair: ink_at(0.08, 0.10),
            wash: ink_at(0.045, 0.06),
            chosen: ink_at(0.085, 0.11),
            seg: color(p.seg),
            selection: accent.alpha(0.22),
            field: color(field),
            field_hover: color(mix(field, p.ink, if dark { 0.035 } else { 0.022 })),
            over: color(p.over),
            on_over: Color::WHITE,
            mark: color(p.mark.0).alpha(f32::from(p.mark.1) / 255.0),
        }
    }

    /// The size words are written in. Everything on the page is a multiple of it.
    pub fn writing(&self) -> f32 {
        let n = self.look.size.points(self.phone);
        // Its letters are wider and look larger.
        if self.look.face == Face::Mono { n * 0.88 } else { n }
    }

    /// The column, with its side padding: about 70 characters to a line, or wider when asked for.
    pub fn page_w(&self) -> f32 {
        if self.look.wide { 1000.0 } else { 736.0 }
    }

    /// For a picture of a page as it is in a window.
    pub fn wide(mut self) -> Theme {
        self.phone = false;
        self
    }

    /// The space beside the words of a note.
    pub fn pad(&self) -> f32 {
        if self.phone { 20.0 } else { 28.0 }
    }

    /// How tall something is that can be pressed: `h`, or enough for a finger.
    pub fn tall(&self, h: f32) -> f32 {
        if self.phone { h.max(44.0) } else { h }
    }

    /// The same for what sits in a line with other things, where there is no room for more.
    pub fn tap(&self, h: f32) -> f32 {
        if self.phone { h.max(34.0) } else { h }
    }

    /// A row of a menu.
    pub fn row(&self, h: f32) -> f32 {
        if self.phone { h.max(48.0) } else { h }
    }

    /// The names of things in lists and menus.
    pub fn ui(&self) -> TextStyle {
        if self.phone { UI_FIND } else { UI }
    }

    /// The same, chosen.
    pub fn ui_on(&self) -> TextStyle {
        if self.phone { style(16.0, 550.0, 1.4, 0.0) } else { UI_ON }
    }

    pub fn ui_strong(&self) -> TextStyle {
        if self.phone { style(16.0, 600.0, 22.0 / 16.0, -0.012) } else { UI_STRONG }
    }

    pub fn ui_small(&self) -> TextStyle {
        if self.phone { style(14.0, 450.0, 20.0 / 14.0, 0.0) } else { UI_SMALL }
    }

    /// An icon before a name in a list or a menu.
    pub fn pic(&self) -> f32 {
        if self.phone { 20.0 } else { 16.0 }
    }

    /// How far a list in a menu goes before it scrolls. On a phone the whole menu does.
    pub fn most(&self, h: f32) -> f32 {
        if self.phone { 100_000.0 } else { h }
    }

    /// One level of a list.
    pub fn indent(&self) -> f32 {
        // Two letters of Mono are wider than a number and its dot in the other two.
        if self.look.face == Face::Mono { 1.75 * self.writing() } else { 1.35 * self.writing() }
    }

    /// How far down a box of 16 points stands beside the first line of its words.
    pub fn box_top(&self) -> f32 {
        (0.8 * self.writing() - 7.7).max(0.0)
    }

    pub fn quote_pad(&self) -> f32 {
        1.1 * 1.1 * self.writing()
    }

    pub fn body(&self) -> TextStyle {
        self.words(Kind::Text)
    }

    pub fn words(&self, kind: Kind) -> TextStyle {
        let (n, base) = (self.writing(), self.look.size.points(self.phone));
        let (family, plain, strong, tight) = match self.look.face {
            Face::Sans => (Family::Sans, 420.0, 700.0, 0.0),
            Face::Serif => (Family::Named(SERIF), 400.0, 600.0, 0.0),
            Face::Mono => (Family::Mono, 400.0, 700.0, -0.022),
        };
        let mono = self.look.face == Face::Mono;
        let st = match kind {
            Kind::Title => style(base * if mono { 1.6 } else if self.phone { 1.8 } else { 2.0 }, strong, 1.15, -0.026 + tight),
            Kind::Heading => style(1.3 * n, strong, 1.3, -0.018 + tight),
            Kind::Subheading => style(1.12 * n, strong, 1.35, -0.008 + tight),
            Kind::Quote => style(1.1 * n, plain, 1.5, 0.0).italic(),
            // Smaller than the words around it, in the letters of the app: a table is read across.
            Kind::Cell(c) => {
                let n = base * if c.names() && !c.side { 0.82 } else { 0.92 };
                return style(n.max(13.0), if c.names() && !c.side { 550.0 } else { 450.0 }, 1.5, 0.0);
            }
            Kind::File(_) | Kind::Inset(_) | Kind::Dash | Kind::Plug => return style(14.0, 550.0, 1.4, 0.0),
            Kind::Picture(_) => return style(13.0, 450.0, 1.5, 0.0),
            Kind::Code => return style(0.84 * base, 400.0, 1.65, 0.0).mono(),
            _ => style(n, plain, 1.6, 0.0),
        };
        st.family(family)
    }

    /// Space above and below a block, before neighbours share it.
    fn margins(&self, kind: Kind) -> (f32, f32) {
        let (em, n) = (self.words(kind).size, self.writing());
        match kind {
            Kind::Title => (0.0, 0.0),
            Kind::Text => (0.0, 1.15 * em),
            Kind::Heading => (1.7 * em, 0.45 * em),
            Kind::Subheading => (1.6 * em, 0.35 * em),
            Kind::Bullet(_) | Kind::Number(_) | Kind::Todo { .. } => (0.35 * em, 0.35 * em),
            Kind::Quote => (1.5 * n, 1.5 * n),
            Kind::Code => (1.15 * n, 1.15 * n),
            Kind::Rule => (1.6 * n, 1.6 * n),
            Kind::Cell(_) => (1.5 * n, 1.5 * n),
            Kind::File(_) => (0.8 * n, 0.8 * n),
            Kind::Inset(_) | Kind::Dash | Kind::Plug => (1.6 * n, 1.6 * n),
            Kind::Picture(_) => (1.9 * n, 1.9 * n),
        }
    }

    /// The gap between two blocks: the larger of what they ask for, as margins on a page collapse.
    pub fn gap(&self, above: Kind, below: Kind) -> f32 {
        let list = |k: Kind| k.level().is_some();
        let after = match above {
            // The line with the date under the title brings its own space.
            Kind::Title => return 0.0,
            // In one table.
            Kind::Cell(_) if matches!(below, Kind::Cell(c) if !(c.head && c.col == 0)) => return 0.0,
            k if list(k) && !list(below) => 1.15 * self.writing(),
            k => self.margins(k).1,
        };
        after.max(self.margins(below).0)
    }
}

/// Literata, by the name its files carry.
pub const SERIF: &str = "Literata, Figtree Light, serif";

pub const SIDE_W: f32 = 228.0;
pub const LIST_W: f32 = 304.0;
/// Room for a checklist's box.
pub const BOX_W: f32 = 30.0;

/// Sizes in the design are in em; letter spacing here is in points.
const fn style(size: f32, weight: f32, line: f32, tracking: f32) -> TextStyle {
    TextStyle::new(size, weight).lh(size * line).tracking(size * tracking)
}

pub const UI: TextStyle = style(14.0, 450.0, 1.4, 0.0);
pub const UI_SMALL: TextStyle = style(13.0, 450.0, 19.0 / 13.0, 0.0);
pub const UI_STRONG: TextStyle = style(14.0, 600.0, 20.0 / 14.0, -0.012);
/// A chosen row, and headings of the sidebar.
pub const UI_ON: TextStyle = style(14.0, 550.0, 1.4, 0.0);
pub const UI_LABEL: TextStyle = style(13.0, 550.0, 19.0 / 13.0, 0.0);
/// The letters on everything.
pub const UI_LETTER: TextStyle = style(13.0, 700.0, 1.0, 0.02);
pub const UI_FIND: TextStyle = style(16.0, 450.0, 1.4, 0.0);
pub const UI_HEAD: TextStyle = style(16.0, 700.0, 1.4, -0.012);
pub const BAR_BOLD: TextStyle = style(15.0, 700.0, 1.3, 0.0);
pub const BAR_ITALIC: TextStyle = style(15.0, 550.0, 1.3, 0.0).italic();
/// Over a list that takes the whole screen.
pub const UI_WIDE: TextStyle = style(22.0, 700.0, 1.2, -0.02);
/// The name of a window.
pub const UI_TITLE: TextStyle = style(20.0, 700.0, 1.2, -0.018);
/// The code from the email.
pub const CODE_BIG: TextStyle = style(26.0, 500.0, 1.3, 0.0).mono();
/// A code that somebody reads from one screen and types on another.
pub const UI_ALOUD: TextStyle = style(26.0, 600.0, 1.3, 0.04).mono();
/// The same on a phone, where twelve letters have to fit on the narrowest one.
pub const UI_ALOUD_SMALL: TextStyle = style(22.0, 600.0, 1.3, 0.04).mono();
pub const UI_CODE: TextStyle = style(13.0, 400.0, 1.6, 0.0).mono();
/// The first words of an empty app.
pub const UI_BIG: TextStyle = style(34.0, 700.0, 1.12, -0.025);
pub const UI_LEAD: TextStyle = style(16.0, 450.0, 1.55, 0.0);
/// The small page in the themes window.
/// Over a part of a page, and the name of an app in it.
pub const UI_PART: TextStyle = style(17.0, 700.0, 1.3, -0.012);
pub const UI_PART_SMALL: TextStyle = style(15.0, 600.0, 20.0 / 15.0, -0.01);
pub const UI_PAGE: TextStyle = style(23.0, 700.0, 1.2, -0.02);
pub const UI_LINE: TextStyle = style(15.0, 420.0, 1.55, 0.0);

/// A small sign on this colour. White, as on every colour of a folder, unless the colour is so light that nobody would see it.
pub fn over(c: Color) -> Color {
    let light = 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    if 1.05 / (light + 0.05) >= 3.0 { Color::WHITE } else { Color::srgb_u8(0x16, 0x16, 0x16) }
}

/// A colour that lets some of what is under it through, as it looks over this one. The screen mixes the two the same way.
pub fn solid(c: Color, under: Color) -> Color {
    let out = |v: f32| if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    let back = |v: f32| if v <= 0.040_45 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
    let m = |c_: f32, u: f32| back(out(u) + (out(c_) - out(u)) * c.a);
    Color { r: m(c.r, under.r), g: m(c.g, under.g), b: m(c.b, under.b), a: 1.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tick beside Tasks in the calendar was white on nearly white in dark.
    #[test]
    fn a_tick_is_seen_on_every_colour() {
        let light = |c: Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
        let apart = |a: f32, b: f32| (a.max(b) + 0.05) / (a.min(b) + 0.05);
        for n in 0..4096_u32 {
            let of = |i: u32| ((n >> (4 * i) & 15) * 17) as u8;
            let c = Color::srgb_u8(of(2), of(1), of(0));
            assert!(apart(light(c), light(over(c))) >= 3.0, "{n:03x}");
        }
    }
}
