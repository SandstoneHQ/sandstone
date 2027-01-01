//! Choosing how the app looks: the window with every theme, making one from three colours, and the small menu
//! behind Aa for the page of a note.

use rune::{Color, Drag, El, Key, Phase, Side, Span, TextEdit, Tx, col, el, icon, row, text};

use crate::app::App;
use crate::menu::sheet;
use crate::over::{self, Over};
use crate::popup;
use crate::prefs::Mode;
use crate::theme::{self, Face, Look, Theme, color};
use crate::themes::{self, Palette, Rgb, Seed, Set, contrast};
use crate::{icons, logos, ui, words};

/// One of the three colours of somebody's own theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    Paper,
    Ink,
    Cursor,
}

/// The colour being picked. The hue is kept apart, because black and grey have none to read back.
pub struct Pick {
    pub part: Part,
    pub hsv: [f32; 3],
    pub hex: TextEdit,
}

pub struct Looks {
    pub edit: TextEdit,
    /// `None` is all of them.
    pub dark: Option<bool>,
    /// The theme pointed at, shown but not chosen.
    pub peek: Option<String>,
    pub pick: Option<Pick>,
}

impl Looks {
    pub fn new() -> Looks {
        Looks { edit: ui::typing(""), dark: None, peek: None, pick: None }
    }
}

impl Default for Looks {
    fn default() -> Looks {
        Looks::new()
    }
}

pub fn open(s: &mut App, tx: &mut Tx) {
    over::open(s, Over::Themes(Box::new(Looks::new())), Some("find-theme"), tx);
    let now = s.palette().id;
    tx.scroll_into_view(format!("theme-{now}"));
}

fn state(s: &mut App) -> Option<&mut Looks> {
    match &mut s.over {
        Some(Over::Themes(w)) => Some(w),
        _ => None,
    }
}

/// The themes in the list, as narrowed by the words and the side.
fn listed(s: &App, w: &Looks) -> Vec<Palette> {
    let word = words::fold(w.edit.text.trim());
    let mut all = s.prefs.themes();
    all.retain(|p| w.dark.is_none_or(|d| p.dark == d) && words::fold(&p.name).contains(&word));
    all
}

fn shown(s: &App, w: &Looks) -> Palette {
    w.peek.as_ref().and_then(|id| s.prefs.palette(id)).unwrap_or_else(|| s.palette())
}

fn choose(s: &mut App, id: &str) {
    let id = id.to_owned();
    s.set_prefs(|p, system| p.choose(&id, system));
    if let Some(w) = state(s) {
        (w.peek, w.pick) = (None, None);
    }
}

pub fn view(s: &App, w: &Looks, t: Theme, win: (f32, f32)) -> El {
    if t.phone {
        let body = phone(s, w, t);
        let win_el = ui::window(t, win, (560.0, win.1), true, "Themes", body);
        return match &w.pick {
            Some(p) => win_el.child(crate::phone::sheet(s, t, "picker", col().w_full().items_center().pb(8.0).gap(12.0).role("dialog").label(format!("{} colour", named(p).1)).children(colours(p, t)), done)),
            None => win_el,
        };
    }
    let small = win.0 < 900.0;
    let list = side(s, w, t).w(if small { 236.0 } else { 288.0 }).h_full().border_sides([0.0, 1.0, 0.0, 0.0], t.hair).fill(t.bg.alpha(0.5));
    let body = row().child(list).child(right(s, w, t, small));
    let win_el = ui::window(t, win, (980.0, 664.0), false, "Themes", body);
    match &w.pick {
        Some(p) => win_el.child(picker(p, t, win)),
        None => win_el,
    }
}

/// On a phone the app behind it is the picture, so there is only the list.
fn phone(s: &App, w: &Looks, t: Theme) -> El {
    let (find, narrow, rows) = list(s, w, t);
    let (sides, own, said) = own(s, w, t, true);
    let page = col().w_full()
        .child(col().w_full().px(16.0).gap(12.0).child(sides).child(follow(s, t)).child(find).child(narrow))
        .child(rows)
        .child(ui::hair(t))
        .child(col().w_full().px(18.0).pt(14.0).pb(18.0).gap(12.0).child(own).child(said).child(ui::outline_with(t, "theme-file", &icons::UPLOAD, "Add from a file").w_full().on_press(from_file)));
    col().child(row().w_full().h(56.0).px(18.0).items_center().child(ui::title(t, "Themes"))).child(ui::scroll("theme-list", page))
}

fn side(s: &App, w: &Looks, t: Theme) -> El {
    let (find, narrow, rows) = list(s, w, t);
    col()
        .child(ui::title(t, "Themes").px(20.0).pt(20.0).pb(14.0))
        .child(el().w_full().px(14.0).pb(10.0).child(find))
        .child(el().w_full().px(14.0).pb(10.0).child(narrow))
        .child(ui::hair(t))
        .child(ui::scroll("theme-list", rows))
}

/// What to look for, light or dark, and the themes.
fn list(s: &App, w: &Looks, t: Theme) -> (El, El, El) {
    let now = s.palette().id;
    let on = w.peek.clone().unwrap_or_else(|| now.clone());
    let list = listed(s, w);
    let field = ui::input(&w.edit, "find-theme", "Find a theme", t)
        .on_edit_opt(|s: &mut App| state(s).map(|w| &mut w.edit))
        .on_input_change(|s: &mut App, _| {
            // What Return would choose is what is shown.
            let Some(Over::Themes(w)) = &s.over else { return };
            let first = if w.edit.text.trim().is_empty() { None } else { listed(s, w).first().map(|p| p.id.clone()) };
            if let Some(w) = state(s) { w.peek = first }
        })
        .on_input_key(|s: &mut App, ev, tx| {
            let by = match ev.key { Key::Down => 1, Key::Up => -1, _ => return false };
            step(s, by, tx);
            true
        })
        .on_submit(|s: &mut App, _| {
            let Some(Over::Themes(w)) = &s.over else { return };
            let first = || listed(s, w).first().map(|p| p.id.clone());
            if let Some(id) = w.peek.clone().or_else(first) {
                choose(s, &id);
            }
        });
    let mut rows = col().w_full().px(8.0).pb(12.0).role("listbox").label("Themes");
    for (set, name) in [(Set::Yours, "Yours"), (Set::Sandstone, "Sandstone"), (Set::Popular, "Popular")] {
        let some: Vec<&Palette> = list.iter().filter(|p| p.set == set).collect();
        if some.is_empty() {
            continue;
        }
        rows = rows.child(row().w_full().px(10.0).pt(14.0).pb(6.0).child(ui::label(t, name).grow(1.0)).child(ui::small(t, some.len().to_string())));
        for p in some {
            let (id, point) = (p.id.clone(), p.id.clone());
            let used = if p.dark { s.prefs.chosen(true).id == p.id } else { s.prefs.chosen(false).id == p.id };
            let side = used.then(|| icon(if p.dark { &icons::MOON } else { &icons::SUN }, 16.0).color(t.soft));
            rows = rows.child(ui::choice(t, format!("theme-{id}"), on == p.id, t.row(40.0)).pl(6.0).label(p.name.clone())
                .on_hover_change(move |s: &mut App, over, tx: &mut Tx| match state(s) {
                    Some(w) if over && w.peek.as_ref() != Some(&point) => w.peek = Some(point.clone()),
                    _ => tx.live_only(),
                })
                .on_press(move |s: &mut App| choose(s, &id))
                .child(chip(p))
                .child(text(p.name.clone()).font(if now == p.id { theme::UI_ON } else { theme::UI }).color(t.ink).grow(1.0).min_w(0.0).truncate())
                .children(side));
        }
    }
    if list.is_empty() {
        let words = format!("No theme called \u{201c}{}\u{201d}. Add it from a file, or make your own from three colours.", w.edit.text.trim());
        rows = rows.child(text(words).font(theme::UI).color(t.soft).w_full().px(10.0).py(16.0));
    }
    let narrow = ui::seg(t, "Which themes", [
        ("themes-all", "All", w.dark.is_none(), |s, _| only(s, None)),
        ("themes-light", "Light", w.dark == Some(false), |s, _| only(s, Some(false))),
        ("themes-dark", "Dark", w.dark == Some(true), |s, _| only(s, Some(true))),
    ]);
    (ui::boxed(t, Some(&icons::SEARCH), w.edit.focused, field), narrow, rows)
}

fn only(s: &mut App, dark: Option<bool>) {
    if let Some(w) = state(s) {
        (w.dark, w.peek) = (dark, None);
    }
}

fn step(s: &mut App, by: isize, tx: &mut Tx) {
    let Some(Over::Themes(w)) = &s.over else { return };
    let list = listed(s, w);
    if list.is_empty() {
        return;
    }
    let now = shown(s, w).id;
    let i = match list.iter().position(|p| p.id == now) {
        Some(i) => (i as isize + by).rem_euclid(list.len() as isize) as usize,
        None => 0,
    };
    let id = list[i].id.clone();
    tx.scroll_into_view(format!("theme-{id}"));
    if let Some(w) = state(s) {
        w.peek = Some(id);
    }
}

fn chip(p: &Palette) -> El {
    row().w(42.0).h(28.0).radius(6.0).center().gap(1.5).fill(color(p.paper)).border(1.0, color(p.ink).alpha(0.16))
        .child(text("Aa").font(theme::UI_STRONG).color(color(p.ink)))
        .child(el().w(2.0).h(13.0).fill(color(p.accent)))
}

/// A small page in a theme, whichever one the app is in.
fn swatch(p: &Palette, small: bool) -> El {
    let t = Theme::new(p, Look::default());
    let words = |s: &'static str| text(s).font(theme::UI).color(t.ink).truncate();
    let place = |i: &'static rune::Icon, s: &'static str, on: bool| {
        row().w_full().h(30.0).px(9.0).gap(9.0).items_center().radius(8.0).fill(if on { t.chosen } else { Color::TRANSPARENT })
            .child(icon(i, 16.0).color(t.soft)).child(words(s))
    };
    let app = |i: &'static rune::Icon, s: &'static str| row().w_full().h(30.0).px(9.0).gap(9.0).items_center().child(icon(i, 18.0)).child(words(s));
    let side = col().w(166.0).h_full().px(10.0).py(14.0)
        .child(place(&icons::NOTES, "Notes", true)).child(place(&icons::FOLDER, "Harbour Tower", false)).child(place(&icons::FOLDER, "Travel", false))
        .child(ui::label(t, "Apps").px(9.0).pt(12.0).pb(4.0))
        .child(app(&logos::KANBAN, "Board")).child(app(&logos::CALENDAR, "Calendar")).child(app(&logos::TASKS, "Tasks"));
    let line = "Planning will only accept it if the bronze screen stays.";
    let at = line.find("bronze screen").expect("the words to mark");
    let tick = |done: bool, s: &'static str| {
        let mut b = el().size(16.0, 16.0).radius(4.0).center();
        b = if done { b.fill(t.ink).child(icon(&icons::CHECK, 12.0).color(t.paper)) } else { b.border(1.5, t.soft) };
        row().h(26.0).gap(10.0).items_center().child(b).child(text(s).font(theme::UI).color(if done { t.soft } else { t.ink }))
    };
    let code = "const flats = 64 // at most\nreturn 'bronze'";
    let span = |a: &str, c: Color| { let i = code.find(a).expect("a word of the code"); Span::new(i, i + a.len()).color(c) };
    let code = rune::rich(code, vec![span("const", t.violet), span("64", t.yellow), span("// at most", t.soft), span("return", t.violet), span("'bronze'", t.green)])
        .font(theme::UI_CODE).color(t.ink);
    let day = |n: &'static str, now: bool| {
        el().size(26.0, 26.0).radius(13.0).center().fill(if now { t.accent } else { Color::TRANSPARENT })
            .child(text(n).font(if now { theme::UI_STRONG } else { theme::UI }).color(if now { t.on_accent } else { t.soft }))
    };
    let half = el().size(14.0, 14.0).radius(7.0).border(1.5, t.ink).child(el().absolute(7.0, 1.5).w(5.5).h(11.0).corners([0.0, 5.5, 5.5, 0.0]).fill(t.ink));
    let card = col().grow(1.0).flex_basis(0.0).px(13.0).py(11.0).gap(4.0).radius(8.0).fill(t.lift).border(1.0, t.line)
        .child(text("Facade sample").font(theme::UI_STRONG).color(t.ink))
        .child(row().gap(7.0).items_center().child(half).child(ui::small(t, "In progress")));
    let days = col().grow(1.0).flex_basis(0.0).gap(6.0)
        .child(row().gap(10.0).child(day("11", false)).child(day("12", true)).child(day("13", false)))
        .child(row().gap(9.0).items_center().child(el().w(3.0).h(20.0).fill(t.blue)).child(text("Site visit").font(theme::UI_SMALL).color(t.ink)));
    let page = col().grow(1.0).min_w(0.0).h_full().px(26.0).py(22.0).radius(10.0).fill(t.paper).border(1.0, t.hair).clip_rounded(10.0)
        .child(text("Design brief").font(theme::UI_PAGE).color(t.ink))
        .child(ui::small(t, "Edited 9:55  #brief").pt(5.0).pb(12.0))
        .child(rune::rich(line, vec![Span::new(at, at + "bronze screen".len()).bg(t.mark, 1.0)]).font(theme::UI_LINE).color(t.ink).w_full())
        .child(col().py(8.0).child(tick(true, "Keep the original stair")).child(tick(false, "Confirm the window supplier")))
        .child(col().w_full().px(14.0).py(11.0).mt(2.0).radius(8.0).fill(t.wash).child(code))
        .child(row().w_full().pt(14.0).gap(12.0).items_center().child(card).child(days));
    row().w_full().grow(1.0).min_h(0.0).radius(12.0).clip_corners([12.0; 4]).fill(t.bg).border(1.0, t.line).a11y_hidden()
        .children((!small).then_some(side))
        .child(col().grow(1.0).min_w(0.0).h_full().px(8.0).py(8.0).pl(if small { 8.0 } else { 0.0 }).child(page))
}

fn follow(s: &App, t: Theme) -> El {
    ui::switch(t, "follow", if t.phone { "Same as the phone" } else { "Same as this computer" }, s.prefs.mode == Mode::Auto, |s, _| {
        s.set_prefs(|p, system| p.mode = match (p.mode, system) {
            (Mode::Auto, true) => Mode::Dark,
            (Mode::Auto, false) => Mode::Light,
            _ => Mode::Auto,
        });
    })
}

fn right(s: &App, w: &Looks, t: Theme, small: bool) -> El {
    let (sides, own, said) = own(s, w, t, small);
    // Which one the picture shows, beside the button that closes the window.
    let head = row().w_full().h(58.0).pl(20.0).pr(56.0).items_center().child(ui::title(t, shown(s, w).name.clone()).truncate());
    if small || s.window.get().1 < 660.0 {
        // All of it is there, and scrolls.
        let page = col().w_full().px(20.0).pb(20.0).gap(16.0).child(el().w_full().h(300.0).child(swatch(&shown(s, w), true)))
            .child(sides).child(follow(s, t)).child(ui::hair(t)).child(own).child(said.mt(-8.0))
            .children(small.then(|| row().child(ui::outline_with(t, "theme-file", &icons::UPLOAD, "Add from a file").on_press(from_file))));
        return col().grow(1.0).min_w(0.0).h_full().child(head).child(ui::scroll("theme-right", page));
    }
    let rest = col().w_full().grow(1.0).min_h(0.0).px(20.0).pb(20.0).gap(16.0)
        .child(swatch(&shown(s, w), small))
        .child(sides.child(el().pl(8.0).child(follow(s, t))))
        .child(ui::hair(t))
        .child(own)
        .child(said.mt(-8.0));
    col().grow(1.0).min_w(0.0).h_full().child(head).child(rest)
}

/// The themes for day and for night, the three colours of an own one, and whether it can be read.
fn own(s: &App, w: &Looks, t: Theme, small: bool) -> (El, El, El) {
    let p = shown(s, w);
    let dark = s.prefs.is_dark(s.system_dark.get());
    let of = |key: &'static str, d: bool, name: &'static str| {
        let chosen = s.prefs.chosen(d);
        let on = dark == d;
        row().key(key).grow(1.0).flex_basis(0.0).min_w(0.0).h(56.0).px(12.0).gap(12.0).items_center().radius(10.0)
            .border(if on { 2.0 } else { 1.0 }, if on { t.ink } else { t.line }).hover_fill(t.wash)
            .role("radio").label(format!("{name}, {}", chosen.name)).checked(on).focusable(true).focus_ring(2.0, 2.0, t.ink)
            .on_press(move |s: &mut App| {
                s.set_prefs(|p, _| p.mode = if d { Mode::Dark } else { Mode::Light });
                if let Some(w) = state(s) { w.peek = None }
            })
            .children((!small || t.phone).then(|| chip(&chosen)))
            .child(col().grow(1.0).min_w(0.0)
                .child(row().gap(5.0).items_center().child(icon(if d { &icons::MOON } else { &icons::SUN }, 14.0).color(t.soft)).child(ui::small(t, name)))
                .child(text(chosen.name.clone()).font(theme::UI_ON).color(t.ink).truncate()))
    };
    let dot = |key: &'static str, part: Part, name: &'static str, c: Rgb| {
        row().key(key).h(t.tap(26.0)).gap(8.0).items_center().radius(8.0).role("button").label(format!("{name} colour")).focusable(true).focus_ring(2.0, 3.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| start(s, part, tx))
            .child(el().key(format!("{key}-dot")).size(26.0, 26.0).radius(13.0).fill(color(c)).border(1.0, t.line))
            .child(text(name).font(theme::UI).color(t.ink))
    };
    let name = text("Make your own").font(theme::UI_STRONG).color(t.ink);
    let own = row().w_full().gap(if t.phone { 18.0 } else { 14.0 }).items_center();
    let own = if small { own.flex_wrap() } else { own }.children((!t.phone).then(|| name.clone()))
        .child(dot("own-paper", Part::Paper, "Page", p.paper)).child(dot("own-ink", Part::Ink, "Text", p.ink))
        .child(dot("own-cursor", Part::Cursor, "Cursor", p.accent)).children((!small).then(|| el().grow(1.0)))
        .children((!small).then(|| ui::outline_with(t, "theme-file", &icons::UPLOAD, "Add from a file").on_press(from_file)));
    let c = contrast(p.paper, p.ink);
    let (words, tint) = if c < 4.5 { ("Text is hard to read on this page".into(), t.red) } else { (format!("Contrast {c:.1} to 1"), t.soft) };
    let sides = row().w_full().gap(10.0).items_center().child(of("use-light", false, "Light")).child(of("use-dark", true, "Dark"));
    let own = if t.phone { col().w_full().gap(12.0).child(name).child(own) } else { own };
    (sides, own, text(words).font(theme::UI_SMALL).color(tint))
}

fn from_file(_: &mut App, tx: &mut Tx) {
    let options = rune::FileDialogOptions { title: "Add a theme".into(), ..Default::default() };
    tx.open_file(options, |s: &mut App, r, tx| if let Ok(Some(path)) = r {
        let words = add_file(s, &path);
        s.say(&words, None, tx);
    });
}

/// Reads a theme out of a file from another program and takes it. Gives what to say about it.
pub fn add_file(s: &mut App, path: &std::path::Path) -> String {
    // Such a file is a few kilobytes. Anything larger isn't one.
    let small = std::fs::metadata(path).is_ok_and(|m| m.len() < 1_000_000);
    let words = small.then(|| std::fs::read(path).ok()).flatten().map(|b| String::from_utf8_lossy(&b).into_owned());
    let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match words.and_then(|w| themes::from_file(&name, &w)) {
        Some(seed) => {
            s.set_prefs(|p, system| p.make_own(seed, system));
            if let Some(w) = state(s) {
                (w.peek, w.pick) = (None, None);
            }
            format!("{name} added")
        }
        None => "No theme found in that file".into(),
    }
}

// Picking a colour.

fn hsv(c: Rgb) -> [f32; 3] {
    let [r, g, b] = c.map(|v| f32::from(v) / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let d = max - min;
    let h = if d == 0.0 { 0.0 } else if max == r { ((g - b) / d).rem_euclid(6.0) } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    [h * 60.0, if max == 0.0 { 0.0 } else { d / max }, max]
}

fn rgb([h, s, v]: [f32; 3]) -> Rgb {
    let f = |n: f32| {
        let k = (n + h / 60.0).rem_euclid(6.0);
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    [f(5.0), f(3.0), f(1.0)].map(|x| (x * 255.0).round() as u8)
}

fn start(s: &mut App, part: Part, tx: &mut Tx) {
    let Some(Over::Themes(w)) = &s.over else { return };
    let p = shown(s, w);
    let c = match part { Part::Paper => p.paper, Part::Ink => p.ink, Part::Cursor => p.accent };
    if let Some(w) = state(s) {
        w.pick = Some(Pick { part, hsv: hsv(c), hex: ui::typing(&themes::write(c)) });
        tx.focus_when_shown("hex", false);
    }
}

/// Gives the part being picked colour `c`. The rest starts as the theme that was shown.
fn paint(s: &mut App, c: Rgb) {
    let Some(Over::Themes(w)) = &s.over else { return };
    let Some(part) = w.pick.as_ref().map(|p| p.part) else { return };
    let p = shown(s, w);
    let mut seed = match (&s.prefs.own, p.id == "own") {
        (Some(own), true) => own.clone(),
        _ => Seed { name: "Yours".into(), paper: p.paper, ink: p.ink, accent: p.accent, hues: None },
    };
    *(match part { Part::Paper => &mut seed.paper, Part::Ink => &mut seed.ink, Part::Cursor => &mut seed.accent }) = c;
    // Kept when the mouse is let go or the window closes, not for each step of a drag.
    s.show_prefs(|p, system| p.make_own(seed, system));
    if let Some(w) = state(s) {
        w.peek = None;
    }
}

fn dragged(s: &mut App, d: &Drag, hue: bool) {
    let Some(p) = state(s).and_then(|w| w.pick.as_mut()) else { return };
    let (x, y) = ((d.x / d.w).clamp(0.0, 1.0), (d.y / d.h).clamp(0.0, 1.0));
    if hue { p.hsv[0] = x * 359.9 } else { (p.hsv[1], p.hsv[2]) = (x, 1.0 - y) }
    let c = rgb(p.hsv);
    p.hex = ui::typing(&themes::write(c));
    paint(s, c);
    if d.phase == Phase::Up {
        s.keep_prefs();
    }
}

fn named(p: &Pick) -> (&'static str, &'static str) {
    match p.part { Part::Paper => ("own-paper-dot", "Page"), Part::Ink => ("own-ink-dot", "Text"), Part::Cursor => ("own-cursor-dot", "Cursor") }
}

fn picker(p: &Pick, t: Theme, win: (f32, f32)) -> El {
    let (key, name) = named(p);
    let e = crate::menu::float(t).key("picker");
    // In a low window there is no room over what was pressed.
    let e = if win.1 < 620.0 { e.absolute(((win.0 - 262.0) / 2.0).floor(), ((win.1 - 262.0) / 2.0).floor()) } else { e.anchored_fit(key, Side::Top, rune::Align::Center, 10.0) };
    e.px(12.0).py(12.0).gap(12.0).role("dialog").label(format!("{name} colour"))
        .modal_tx(true, done).children(colours(p, t))
}

fn colours(p: &Pick, t: Theme) -> [El; 3] {
    let full = color(rgb([p.hsv[0], 1.0, 1.0]));
    let ring = |c: Color| el().size(16.0, 16.0).radius(8.0).fill(c).border(2.0, Color::WHITE).shadow(1.0, 3.0, Color::BLACK.alpha(0.5));
    let (w, h) = (236.0, 150.0);
    let plane = el().key("plane").w(w).h(h).radius(8.0).fill(full).role("slider").label("Colour")
        .on_drag(|s: &mut App, d: &mut Drag, _| dragged(s, d, false))
        .child(el().absolute(0.0, 0.0).w(w).h(h).radius(8.0).linear_gradient(std::f32::consts::FRAC_PI_2, [(0.0, Color::WHITE), (1.0, Color::WHITE.alpha(0.0))]))
        .child(el().absolute(0.0, 0.0).w(w).h(h).radius(8.0).gradient(Color::BLACK.alpha(0.0), Color::BLACK))
        .child(ring(color(rgb(p.hsv))).absolute(p.hsv[1] * w - 8.0, (1.0 - p.hsv[2]) * h - 8.0));
    let stops: Vec<(f32, Color)> = (0..=6).map(|i| (i as f32 / 6.0, color(rgb([i as f32 * 60.0 % 360.0, 1.0, 1.0])))).collect();
    // The band is thin, and what takes the finger is not.
    let hue = el().key("hue").w(w).h(t.tap(14.0)).my(if t.phone { -10.0 } else { 0.0 }).role("slider").label("Hue")
        .on_drag(|s: &mut App, d: &mut Drag, _| dragged(s, d, true))
        .child(el().absolute(0.0, (t.tap(14.0) - 14.0) / 2.0).w(w).h(14.0).radius(7.0).linear_gradient(std::f32::consts::FRAC_PI_2, stops).child(ring(full).absolute(p.hsv[0] / 360.0 * w - 8.0, -1.0)));
    let field = ui::input(&p.hex, "hex", "#rrggbb", t)
        .on_edit_opt(|s: &mut App| state(s).and_then(|w| w.pick.as_mut()).map(|p| &mut p.hex))
        .on_input_change(|s: &mut App, _| {
            let Some(p) = state(s).and_then(|w| w.pick.as_mut()) else { return };
            if let Some(c) = themes::parse(&p.hex.text) {
                p.hsv = hsv(c);
                paint(s, c);
            }
        })
        .on_submit(|s: &mut App, tx| done(s, tx));
    [plane, hue, el().w(w).child(ui::boxed(t, None, p.hex.focused, field))]
}

fn done(s: &mut App, tx: &mut Tx) {
    let phone = s.phone.get();
    if let Some(w) = state(s) {
        w.pick = None;
        if !phone {
            tx.focus("find-theme", false);
        }
    }
    s.keep_prefs();
}

// The page of a note.

/// The menu behind Aa.
pub fn page_menu(s: &App, t: Theme) -> El {
    let (l, m) = (s.prefs.look, s.prefs.mode);
    fn face(s: &mut App, f: Face) { s.set_prefs(|p, _| p.look.face = f) }
    fn wide(s: &mut App, w: bool) { s.set_prefs(|p, _| p.look.wide = w) }
    fn mode(s: &mut App, m: Mode) { s.set_prefs(|p, _| p.mode = m) }
    let head = |s: &'static str| ui::label(t, s).pb(6.0);
    sheet(t).w(308.0).px(14.0).py(14.0).role("dialog").label("How the page looks")
        .child(head("Typeface"))
        .child(ui::seg(t, "Typeface", [
            ("face-sans", "Sans", l.face == Face::Sans, |s, _| face(s, Face::Sans)),
            ("face-serif", "Serif", l.face == Face::Serif, |s, _| face(s, Face::Serif)),
            ("face-mono", "Mono", l.face == Face::Mono, |s, _| face(s, Face::Mono)),
        ]))
        .child(row().w_full().pt(14.0).pb(14.0).gap(12.0)
            .child(col().grow(1.0).flex_basis(0.0).child(head("Width")).child(ui::seg(t, "Width", [
                ("width-page", "Page", !l.wide, |s, _| wide(s, false)),
                ("width-wide", "Wide", l.wide, |s, _| wide(s, true)),
            ])))
            .child(col().grow(1.0).flex_basis(0.0).child(head("Size")).child(crate::sizes::stepper(s, t))))
        .children(crate::sizes::whose(s, t).map(|e| e.pb(14.0)))
        .child(head("Theme"))
        .child(ui::seg(t, "Theme", [
            ("mode-auto", "Auto", m == Mode::Auto, |s, _| mode(s, Mode::Auto)),
            ("mode-light", "Light", m == Mode::Light, |s, _| mode(s, Mode::Light)),
            ("mode-dark", "Dark", m == Mode::Dark, |s, _| mode(s, Mode::Dark)),
        ]))
        .child(el().w_full().pt(14.0).child(ui::outline(t, "all-themes", "All themes").w_full().on_press(|s: &mut App, tx: &mut Tx| {
            popup::close(s, tx);
            open(s, tx);
        })))
}
