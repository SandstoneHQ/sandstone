//! Every theme, worked out the way the approved design does it (`design/app/themes.js`).
//!
//! A theme is a page colour, a text colour, a cursor colour and five hues. The rest comes from those, and every
//! colour people have to read is moved towards black or white until it reads. `tests/themes.rs` compares all of
//! them with the design. The palettes under `POPULAR` are the ones BloodQL has, from the open projects they are
//! named after.

pub type Rgb = [u8; 3];

/// A theme before anything is worked out.
#[derive(Clone, Debug, PartialEq)]
pub struct Seed {
    pub name: String,
    pub paper: Rgb,
    pub ink: Rgb,
    pub accent: Rgb,
    /// Red, violet, green, yellow and blue.
    pub hues: Option<[Rgb; 5]>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Set {
    Yours,
    Sandstone,
    Popular,
}

/// Every colour of a theme.
#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub id: String,
    pub name: String,
    pub set: Set,
    pub dark: bool,
    pub bg: Rgb,
    pub paper: Rgb,
    pub lift: Rgb,
    pub ink: Rgb,
    pub soft: Rgb,
    pub accent: Rgb,
    pub on_accent: Rgb,
    /// With how much of it is seen, out of 255.
    pub mark: (Rgb, u8),
    pub over: Rgb,
    /// The pressed side of a segmented control.
    pub seg: Rgb,
    pub hues: [Rgb; 5],
}

const WHITE: Rgb = [255; 3];
const BLACK: Rgb = [0; 3];
const LIGHT_HUES: [Rgb; 5] = [[0xb3, 0x26, 0x1e], [0x7a, 0x3f, 0xb0], [0x2f, 0x6b, 0x4f], [0x8a, 0x5a, 0x00], [0x22, 0x64, 0xc8]];
const DARK_HUES: [Rgb; 5] = [[0xff, 0x7a, 0x6b], [0xc5, 0xa3, 0xff], [0x6f, 0xae, 0x8e], [0xe8, 0xc4, 0x8a], [0x74, 0xb0, 0xff]];

/// `#rrggbb`, with or without the `#`.
pub fn parse(s: &str) -> Option<Rgb> {
    let s = s.trim().trim_start_matches('#').trim_start_matches("0x");
    if s.len() != 6 || !s.is_ascii() {
        return None;
    }
    let at = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some([at(0)?, at(2)?, at(4)?])
}

pub fn write(c: Rgb) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

pub fn mix(a: Rgb, b: Rgb, k: f64) -> Rgb {
    std::array::from_fn(|i| {
        let (a, b) = (f64::from(a[i]), f64::from(b[i]));
        (a + (b - a) * k + 0.5).floor().clamp(0.0, 255.0) as u8
    })
}

fn light(c: Rgb) -> f64 {
    let [r, g, b] = c.map(|v| {
        let v = f64::from(v) / 255.0;
        if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// From 1, the same colour, to 21, black on white.
pub fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (x, y) = (light(a), light(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The nearest colour to `c` that reaches `need` on every ground it is used on, going towards `far`.
fn reads(c: Rgb, grounds: &[Rgb], need: f64, far: Rgb) -> Rgb {
    let mut k = 0.0;
    while k <= 1.0 {
        let x = mix(c, far, k);
        if grounds.iter().all(|g| contrast(x, *g) >= need) {
            return x;
        }
        k += 0.04;
    }
    far
}

struct Given {
    bg: Option<Rgb>,
    lift: Option<Rgb>,
    soft: Option<Rgb>,
}

fn make(id: &str, seed: &Seed, set: Set, given: Given) -> Palette {
    let Seed { name, paper, mut ink, mut accent, hues } = seed.clone();
    let dark = light(paper) < light(ink);
    let far = if dark { WHITE } else { BLACK };
    let h = hues.unwrap_or(if dark { DARK_HUES } else { LIGHT_HUES });
    // Somebody's own colours are left as they are, and the window says when they are hard to read.
    let ours = set != Set::Yours;
    let bg = given.bg.unwrap_or_else(|| if dark { mix(paper, BLACK, 0.24) } else { mix(paper, ink, 0.055) });
    let lift = given.lift.unwrap_or_else(|| if dark { mix(paper, ink, 0.075) } else { mix(paper, WHITE, 0.6) });
    let chosen = if dark { 0.11 } else { 0.085 };
    if ours {
        ink = reads(ink, &[bg, lift, mix(paper, ink, chosen)], 5.6, far);
    }
    let on = [bg, paper, lift].map(|g| mix(g, ink, chosen));
    let soft = match given.soft {
        Some(s) => reads(s, &on, 4.55, ink),
        None => {
            let mut k = 0.5_f64;
            while k > 0.0 && [bg, lift].iter().chain(&on).any(|g| contrast(mix(ink, paper, k), *g) < 4.55) {
                k -= 0.02;
            }
            mix(ink, paper, k.max(0.0))
        }
    };
    if ours {
        accent = reads(accent, &[paper, lift], 3.1, far);
    }
    let wash = mix(paper, ink, 0.06);
    let on_accent = [WHITE, [0x19, 0x19, 0x1a], BLACK].into_iter().find(|c| contrast(*c, accent) >= 4.5)
        .unwrap_or(if light(accent) > 0.18 { BLACK } else { WHITE });
    let marker = hues.map_or(if dark { [0xff, 0xd7, 0x66] } else { [0xff, 0xd8, 0x4d] }, |_| h[3]);
    let mut seen: f64 = if dark { 0.3 } else if hues.is_some() { 0.34 } else { 0.55 };
    while seen > 0.06 && contrast(ink, mix(paper, marker, seen)).min(contrast(ink, mix(on[2], marker, seen))) < 4.6 {
        seen -= 0.02;
    }
    let over = if dark { mix(paper, ink, 0.2) } else if hues.is_some() { mix(ink, BLACK, 0.35) } else { [0x1c; 3] };
    let mut c = 0.24_f64;
    while dark && c > 0.1 && contrast(ink, mix(paper, ink, c)) < 4.8 {
        c -= 0.02;
    }
    Palette {
        id: id.into(), name, set, dark, bg, paper, lift, ink, soft, accent, on_accent, over,
        mark: (marker, (seen * 255.0 + 0.5).floor() as u8),
        seg: if dark { mix(paper, ink, c) } else { lift },
        hues: h.map(|c| reads(c, &[paper, lift, wash], 4.6, far)),
    }
}

/// id, name, ground, page, floating things, text, quiet text, cursor.
const OURS: [[&str; 8]; 7] = [
    ["white", "White", "#f4f4f4", "#ffffff", "#ffffff", "#1a1a1a", "#666666", "#d63a1a"],
    ["newsprint", "Newsprint", "#e6e3db", "#f4f2ec", "#fbfaf6", "#24221e", "#605c52", "#a3241b"],
    ["fog", "Fog", "#dfe4e7", "#f1f4f5", "#ffffff", "#182026", "#52606a", "#0a5fa3"],
    ["graphite", "Graphite", "#121212", "#1a1a1a", "#262626", "#ebebeb", "#a1a1a1", "#ff6b47"],
    ["black", "Black", "#000000", "#000000", "#1b1b1b", "#e4e4e4", "#999999", "#ff6b47"],
    ["harbour", "Harbour", "#0d1319", "#141c24", "#202b36", "#e1e7ed", "#94a3b1", "#f0b429"],
    ["contrast", "High contrast", "#000000", "#000000", "#161616", "#ffffff", "#d6d6d6", "#ffd400"],
];

/// id, name, page, text, cursor.
const MORE: [[&str; 5]; 4] = [
    ["moss", "Moss", "#111814", "#e6efe9", "#7fbf8e"],
    ["midnight", "Midnight", "#111624", "#e8ecf6", "#8fb0ff"],
    ["darkred", "Dark red", "#1b0d0f", "#fbeeee", "#ff7a85"],
    ["sky", "Sky", "#f6f9fd", "#13202f", "#1f6fd6"],
];

/// id, name, page, text, which hue is the cursor, and red, violet, green, yellow, blue.
const POPULAR: [(&str, &str, &str, &str, usize, &str); 32] = [
    ("catppuccin-mocha", "Catppuccin Mocha", "#1e1e2e", "#cdd6f4", 1, "#f38ba8 #f5c2e7 #a6e3a1 #f9e2af #89b4fa"),
    ("catppuccin-macchiato", "Catppuccin Macchiato", "#24273a", "#cad3f5", 1, "#ed8796 #f5bde6 #a6da95 #eed49f #8aadf4"),
    ("catppuccin-frappe", "Catppuccin Frappé", "#303446", "#c6d0f5", 1, "#e78284 #f4b8e4 #a6d189 #e5c890 #8caaee"),
    ("catppuccin-latte", "Catppuccin Latte", "#eff1f5", "#4c4f69", 1, "#d20f39 #ea76cb #40a02b #df8e1d #1e66f5"),
    ("tokyo-night", "Tokyo Night", "#1a1b26", "#c0caf5", 4, "#f7768e #bb9af7 #9ece6a #e0af68 #7aa2f7"),
    ("tokyo-storm", "Tokyo Storm", "#24283b", "#c0caf5", 4, "#f7768e #bb9af7 #9ece6a #e0af68 #7aa2f7"),
    ("tokyo-day", "Tokyo Day", "#e1e2e7", "#3760bf", 1, "#f52a65 #9854f1 #587539 #8c6c3e #2e7de9"),
    ("gruvbox-dark", "Gruvbox Dark", "#282828", "#ebdbb2", 3, "#cc241d #b16286 #98971a #d79921 #458588"),
    ("gruvbox-light", "Gruvbox Light", "#fbf1c7", "#3c3836", 0, "#cc241d #b16286 #98971a #d79921 #458588"),
    ("rose-pine", "Rosé Pine", "#191724", "#e0def4", 0, "#eb6f92 #c4a7e7 #31748f #f6c177 #9ccfd8"),
    ("rose-pine-moon", "Rosé Pine Moon", "#232136", "#e0def4", 0, "#eb6f92 #c4a7e7 #3e8fb0 #f6c177 #9ccfd8"),
    ("rose-pine-dawn", "Rosé Pine Dawn", "#faf4ed", "#575279", 0, "#b4637a #907aa9 #286983 #ea9d34 #56949f"),
    ("kanagawa", "Kanagawa", "#1f1f28", "#dcd7ba", 3, "#c34043 #957fb8 #76946a #c0a36e #7e9cd8"),
    ("kanagawa-dragon", "Kanagawa Dragon", "#181616", "#c5c9c5", 0, "#c4746e #a292a3 #8a9a7b #c4b28a #8ba4b0"),
    ("kanagawa-lotus", "Kanagawa Lotus", "#f2ecbc", "#545464", 0, "#c84053 #b35b79 #6f894e #77713f #4d699b"),
    ("nord", "Nord", "#2e3440", "#d8dee9", 4, "#bf616a #b48ead #a3be8c #ebcb8b #81a1c1"),
    ("dracula", "Dracula", "#282a36", "#f8f8f2", 1, "#ff5555 #ff79c6 #50fa7b #f1fa8c #bd93f9"),
    ("one-dark", "One Dark", "#21252b", "#abb2bf", 4, "#e06c75 #c678dd #98c379 #e5c07b #61afef"),
    ("one-light", "One Light", "#f9f9f9", "#2a2c33", 4, "#de3e35 #950095 #3f953a #d2b67c #2f5af3"),
    ("everforest", "Everforest", "#1e2326", "#d3c6aa", 2, "#e67e80 #d699b6 #a7c080 #dbbc7f #7fbbb3"),
    ("everforest-light", "Everforest Light", "#efebd4", "#5c6a72", 0, "#e67e80 #d699b6 #9ab373 #c1a266 #7fbbb3"),
    ("github-dark", "GitHub Dark", "#0d1117", "#e6edf3", 4, "#ff7b72 #bc8cff #3fb950 #d29922 #58a6ff"),
    ("github-light", "GitHub Light", "#ffffff", "#1f2328", 4, "#cf222e #8250df #116329 #4d2d00 #0969da"),
    ("ayu", "Ayu", "#0b0e14", "#bfbdb6", 3, "#ea6c73 #cda1fa #7fd962 #f9af4f #53bdfa"),
    ("ayu-mirage", "Ayu Mirage", "#1f2430", "#cccac2", 3, "#ed8274 #dabafa #87d96c #facc6e #6dcbfa"),
    ("ayu-light", "Ayu Light", "#f8f9fa", "#5c6166", 3, "#ea6c6d #9e75c7 #6cbf43 #eca944 #3199e1"),
    ("night-owl", "Night Owl", "#011627", "#d6deeb", 1, "#ef5350 #c792ea #22da6e #addb67 #82aaff"),
    ("solarized-dark", "Solarized Dark", "#002b36", "#839496", 3, "#dc322f #d33682 #859900 #b58900 #268bd2"),
    ("solarized-light", "Solarized Light", "#fdf6e3", "#657b83", 4, "#dc322f #d33682 #859900 #b58900 #268bd2"),
    ("flexoki-dark", "Flexoki Dark", "#100f0f", "#cecdc3", 0, "#d14d41 #ce5d97 #879a39 #d0a215 #4385be"),
    ("flexoki-light", "Flexoki Light", "#fffcf0", "#100f0f", 0, "#af3029 #a02f6f #66800b #ad8301 #205ea6"),
    ("vesper", "Vesper", "#101010", "#ffffff", 3, "#f5a191 #e29eca #90b99f #e6b99d #aca1cf"),
];

/// The themes that come with the app, ours first.
pub fn all() -> &'static [Palette] {
    static ALL: std::sync::OnceLock<Vec<Palette>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let c = |s: &str| parse(s).expect("a colour written in this file");
        let mut out: Vec<Palette> = OURS.iter().map(|[id, name, bg, paper, lift, ink, soft, accent]| {
            let seed = Seed { name: (*name).into(), paper: c(paper), ink: c(ink), accent: c(accent), hues: None };
            make(id, &seed, Set::Sandstone, Given { bg: Some(c(bg)), lift: Some(c(lift)), soft: Some(c(soft)) })
        }).collect();
        let none = || Given { bg: None, lift: None, soft: None };
        out.extend(MORE.iter().map(|[id, name, paper, ink, accent]| {
            make(id, &Seed { name: (*name).into(), paper: c(paper), ink: c(ink), accent: c(accent), hues: None }, Set::Sandstone, none())
        }));
        out.extend(POPULAR.iter().map(|(id, name, paper, ink, i, hues)| {
            let h: Vec<Rgb> = hues.split(' ').map(c).collect();
            let h = [h[0], h[1], h[2], h[3], h[4]];
            make(id, &Seed { name: (*name).into(), paper: c(paper), ink: c(ink), accent: h[*i], hues: Some(h) }, Set::Popular, none())
        }));
        out
    })
}

pub fn find(id: &str) -> Option<&'static Palette> {
    all().iter().find(|p| p.id == id)
}

/// A theme somebody made.
pub fn own(seed: &Seed) -> Palette {
    make("own", seed, Set::Yours, Given { bg: None, lift: None, soft: None })
}

/// Colours out of a file made for Ghostty, kitty, Alacritty, iTerm2, Vim or base16.
pub fn from_file(name: &str, x: &str) -> Option<Seed> {
    if x.contains("<plist") {
        return from_iterm(name, x);
    }
    let vim = x.lines().find(|l| {
        let mut w = l.split_whitespace();
        w.next().is_some_and(|w| w.trim_end_matches('!').starts_with("hi")) && w.next() == Some("Normal")
    });
    let gui = |k: &str| vim.and_then(|l| l.split_whitespace().find_map(|w| w.strip_prefix(k))).and_then(parse);
    let pick = |keys: &[&str]| keys.iter().find_map(|k| x.lines().find_map(|l| after(l, k)));
    let paper = pick(&["background", "base00"]).or_else(|| gui("guibg="))?;
    let ink = pick(&["foreground", "text", "base05"]).or_else(|| gui("guifg="))?;
    // Red, violet, green, yellow and blue, by their number in a terminal, their name, and in base16.
    let hue = |i: usize, name: &str, base: &str| {
        x.lines().find_map(|l| {
            let (n, c) = after_key(l, "palette")?.split_once('=')?;
            (n.trim().parse() == Ok(i)).then(|| parse_start(c)).flatten()
        }).or_else(|| pick(&[&format!("color{i}"), name, base]))
    };
    let h = [hue(1, "red", "base08"), hue(5, "magenta", "base0E"), hue(2, "green", "base0B"), hue(3, "yellow", "base0A"), hue(4, "blue", "base0D")];
    let accent = pick(&["cursor-color", "cursor", "accent"]).or(h[4]).unwrap_or(ink);
    let hues = h.iter().all(Option::is_some).then(|| h.map(|c| c.expect("just checked")));
    Some(Seed { name: name.into(), paper, ink, accent, hues })
}

/// What follows `key` and `:`, `=` or a space at the start of a line.
fn after_key<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let l = line.trim_start().trim_start_matches('"');
    let head = l.get(..key.len()).filter(|h| h.eq_ignore_ascii_case(key))?;
    let rest = l[head.len()..].trim_start_matches('"');
    let value = rest.trim_start_matches([':', '=', ' ', '\t']);
    (value.len() < rest.len()).then_some(value)
}

fn after(line: &str, key: &str) -> Option<Rgb> {
    parse_start(after_key(line, key)?)
}

/// A colour at the start of `s`, in quotes or not.
fn parse_start(s: &str) -> Option<Rgb> {
    let s = s.trim_start().trim_start_matches(['"', '\'']);
    let s = s.strip_prefix('#').or_else(|| s.strip_prefix("0x")).unwrap_or(s);
    let n = s.bytes().take_while(u8::is_ascii_hexdigit).count();
    if n == 6 { parse(&s[..6]) } else { None }
}

fn from_iterm(name: &str, x: &str) -> Option<Seed> {
    let at = |key: &str| {
        let d = x.split_once(&format!("<key>{key}</key>"))?.1.split_once("</dict>")?.0;
        let part = |c: &str| {
            let v = d.split_once(&format!("{c} Component</key>"))?.1.split_once("<real>")?.1.split_once("</real>")?.0;
            Some((v.trim().parse::<f64>().ok()?.clamp(0.0, 1.0) * 255.0 + 0.5) as u8)
        };
        Some([part("Red")?, part("Green")?, part("Blue")?])
    };
    let (paper, ink) = (at("Background Color")?, at("Foreground Color")?);
    Some(Seed { name: name.into(), paper, ink, accent: at("Cursor Color").unwrap_or(ink), hues: None })
}

impl Seed {
    /// One line for the settings: colours first, because a name can hold anything.
    pub fn line(&self) -> String {
        let hues = self.hues.map_or("-".into(), |h| h.map(write).join(","));
        format!("{} {} {} {hues} {}", write(self.paper), write(self.ink), write(self.accent), self.name.replace(['\n', '\r'], " "))
    }

    pub fn read(s: &str) -> Option<Seed> {
        let mut p = s.splitn(5, ' ');
        let (paper, ink, accent) = (parse(p.next()?)?, parse(p.next()?)?, parse(p.next()?)?);
        let h: Vec<Rgb> = p.next()?.split(',').filter_map(parse).collect();
        Some(Seed { paper, ink, accent, hues: h.try_into().ok(), name: p.next().unwrap_or("Yours").to_owned() })
    }
}
