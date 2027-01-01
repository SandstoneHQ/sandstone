//! Pieces on the screen.

use rune::{El, LineCap, StrokeStyle, TextStyle, Tx, col, el, icon, row, text};
use rune::Shape as Lines;

use super::{Align, Is, Len, Piece, Row, Tint, chart};
use crate::app::App;
use crate::theme::{self, Theme};
use crate::{icons, ui};

/// Who hears what is pressed, ticked and written in a drawing: the block or the page it is in.
pub trait Ears: Clone + 'static {
    fn pressed(&self, s: &mut App, what: &str, tx: &mut Tx);
    /// A field, made by its owner, who has the caret.
    fn field(&self, s: &App, t: Theme, p: &Piece) -> El;
    /// Something can be taken from here, or dropped here.
    fn drags(&self, _s: &App, _t: Theme, e: El, _p: &Piece) -> El {
        e
    }
    /// A page without edges, `w` wide. Only its owner knows where people moved things.
    fn stage(&self, _s: &App, _t: Theme, _p: &Piece, _w: f32) -> El {
        el()
    }
    /// Columns with cards, `w` wide, where they are not the whole page.
    fn board(&self, _s: &App, _t: Theme, _p: &Piece, _w: f32) -> El {
        el()
    }
    /// A note as a card, if whoever drew this may read it.
    fn card(&self, _s: &App, _t: Theme, _note: u64, _w: f32) -> El {
        el()
    }
    /// A task or the name of a note, if whoever drew this may read it.
    fn task(&self, _s: &App, _t: Theme, _p: &Piece) -> El {
        el()
    }
    /// A month, what is coming up, or the calendars that somebody connected, `w` wide.
    fn month(&self, _s: &App, _t: Theme, _p: &Piece, _w: f32) -> El {
        el()
    }
    /// Notes as rows, `w` wide.
    fn notes(&self, _s: &App, _t: Theme, _p: &Piece, _w: f32) -> El {
        el()
    }
    /// People by their names, `w` wide.
    fn people(&self, _s: &App, _t: Theme, _p: &Piece, _w: f32) -> El {
        el()
    }
    /// The colour and the name of a folder or an Inbox, if whoever drew this may know it.
    fn place(&self, _s: &App, _t: Theme, _place: (crate::spaces::Id, Option<u64>)) -> Option<(rune::Color, String)> {
        None
    }
    /// Things under each other, `w` wide.
    fn list(&self, _s: &App, _t: Theme, _p: &Piece, _w: f32) -> El {
        el()
    }
    /// After a button or a field in a menu there is nothing more to choose.
    fn chose(&self, _s: &mut App, _tx: &mut Tx) {}
    /// The first picture of a note, if whoever drew this may read it.
    fn cover(&self, _s: &App, _t: Theme, _note: &str, _w: f32, _h: f32) -> Option<El> {
        None
    }
    /// A picture on a canvas, if whoever drew this was given it.
    fn lying(&self, _s: &App, _t: Theme, _file: u64, _w: f32, _h: f32) -> Option<El> {
        None
    }
    /// The keys that do the same as this press.
    fn keys(&self, _s: &App, _what: &str) -> Vec<String> {
        Vec::new()
    }
    /// Opens the menu with this key, and whether it is open.
    fn opens(&self, _s: &mut App, _menu: &str, _tx: &mut Tx) {}
    fn is_open(&self, _s: &App, _menu: &str) -> bool {
        false
    }
    /// The key of an element, which has to be its own in the whole window.
    fn key(&self, key: &str) -> String;
}

/// Only to look at.
#[derive(Clone)]
pub struct Deaf(pub String);

impl Ears for Deaf {
    fn pressed(&self, s: &mut App, what: &str, tx: &mut Tx) {
        open(s, what, tx);
    }

    fn field(&self, _: &App, _: Theme, _: &Piece) -> El {
        el()
    }

    fn key(&self, key: &str) -> String {
        format!("{}-{key}", self.0)
    }
}

/// Opens an address, and nothing that isn't one.
pub fn open(s: &mut App, what: &str, tx: &mut Tx) {
    if what.starts_with("https://") && tx.open_url_redacted(what).is_err() {
        s.say("The browser could not be opened", None, tx);
    }
}

/// `w` is the room there is, as well as it can be known before it is laid out.
pub fn view(s: &App, t: Theme, p: &Piece, w: f32, ears: &impl Ears) -> El {
    piece(s, t, p, w, 1.0, false, ears)
}

/// How many are beside each other in a row that wraps, where each grows from a width of its own.
fn across(p: &Piece, inner: f32) -> Option<usize> {
    if !p.wrap || p.kids.is_empty() { return None }
    let least = p.kids.iter().map(|x| match x.w { Len::Points(n) if x.grow > 0.0 => Some(n), _ => None }).collect::<Option<Vec<_>>>()?.into_iter().fold(1.0, f32::max);
    Some((((inner + p.gap) / (least + p.gap)) as usize).clamp(1, p.kids.len()))
}

/// `sheet` says that it is on one, where things have a place of their own.
fn piece(s: &App, t: Theme, p: &Piece, room: f32, k: f32, sheet: bool, ears: &impl Ears) -> El {
    let w = match p.w { Len::Auto => room, Len::Points(n) => n * k, Len::Part(n) => room * n };
    let inner = (w - (p.pad[1] + p.pad[3]) * k).max(1.0);
    let ink = |or: Tint| p.color.unwrap_or(or).color(t);
    let mut e = match &p.is {
        Is::Row | Is::Column => {
            let down = p.is == Is::Column;
            // What is left for those that grow, after those that have a width.
            let set = |x: &Piece| match x.w { Len::Points(n) => n, Len::Part(n) => inner * n, Len::Auto if x.grow == 0.0 => wide(x).min(inner), _ => 0.0 };
            let gaps = p.gap * p.kids.len().saturating_sub(1) as f32;
            let (left, grows) = (inner - gaps - p.kids.iter().map(set).sum::<f32>(), p.kids.iter().map(|x| x.grow).sum::<f32>());
            let some = across(p, inner);
            let mut e = if down { col() } else { row() }.gap(p.gap * k);
            e = match p.align { Align::Start | Align::Stretch => e, Align::Center => e.justify_center(), Align::End => e.justify_end(), Align::Between => e.justify_between() };
            e = match p.across.unwrap_or(if down { Align::Stretch } else { Align::Center }) { Align::Start => e.items_start(), Align::Center | Align::Between => e.items_center(), Align::End => e.items_end(), Align::Stretch => e.items_stretch() };
            if p.wrap && !down { e = e.flex_wrap() }
            // One without a line around it ends where the row does by its words.
            let last = if down { None } else { p.kids.last().filter(|x| x.plain && matches!(x.is, Is::Button { .. })).map(|_| p.kids.len() - 1) };
            e.children(p.kids.iter().enumerate().map(|(i, x)| {
                let room = if down { inner } else if let Some(n) = some { (inner - p.gap * (n - 1) as f32) / n as f32 } else if x.grow > 0.0 { (left * x.grow / grows).max(20.0) } else { set(x).max(1.0) };
                let e = piece(s, t, x, room, k, false, ears);
                if last == Some(i) { e.mr(-12.0) } else { e }
            }))
        }
        Is::Layer([lw, lh]) => {
            let z = inner / lw.max(1.0);
            el().w(inner).h(lh * z).children(p.kids.iter().map(|x| piece(s, t, x, (lw - x.at.map_or(0.0, |a| a[0])).max(1.0) * z, z, true, ears)))
        }
        Is::Stage { .. } => ears.stage(s, t, p, inner),
        Is::Board { .. } => ears.board(s, t, p, inner),
        Is::Card(n) => ears.card(s, t, *n, inner),
        Is::Task { .. } | Is::Todo { .. } | Is::Name(_) => ears.task(s, t, p),
        Is::Place(space, folder) => match ears.place(s, t, (*space, *folder)) {
            Some((c, name)) => row().min_w(0.0).shrink().gap(8.0).items_center().child(crate::apps::dot(c, 8.0)).child(text(name).font(crate::theme::UI_STRONG).color(t.ink).min_w(0.0).truncate()),
            None => el(),
        },
        Is::List(_) => ears.list(s, t, p, inner),
        Is::Person(who) => {
            let size = if p.size > 0.0 { p.size } else { 22.0 };
            let face = crate::people::mark(s, *who, size);
            // A press needs room around it, and a line when it is the one that was chosen.
            if p.press.is_empty() { face } else { el().size(t.tap(size + 8.0), t.tap(size + 8.0)).shrink_by(0.0).radius(size).center().border(2.0, if p.picked { t.ink } else { rune::Color::TRANSPARENT }).checked(p.picked).child(face) }
        }
        // The page puts these where they belong.
        Is::Wire { .. } | Is::Float(_) | Is::Bar | Is::Lane { .. } | Is::Dates(_) | Is::Entry { .. } => return el(),
        Is::Month { .. } | Is::Coming | Is::Undated(_) | Is::Calendars => ears.month(s, t, p, inner),
        Is::Notes { .. } => ears.notes(s, t, p, inner),
        Is::People { .. } => ears.people(s, t, p, inner),
        Is::Pick { words, on, place } => {
            let of = place.map(|x| ears.place(s, t, x));
            // A folder that it may not know, or that is gone.
            if let Some(None) = of { return el() }
            let (c, name) = of.flatten().unwrap_or((ink(Tint::Ink), words.clone()));
            let (to, ears2) = (p.press.clone(), ears.clone());
            let e = row().key(ears.key(if p.key.is_empty() { &p.press } else { &p.key })).w_full().h(t.tall(30.0)).gap(10.0).items_center().radius(6.0)
                .role("checkbox").label(name.clone()).checked(*on).focusable(true).focus_ring(2.0, 2.0, t.ink).preserve_focus_on_press(true)
                .child(crate::apps::calendar::tick(c, *on)).child(text(name).font(t.ui()).color(t.ink).grow(1.0).min_w(0.0).truncate());
            return if to.is_empty() { e } else { e.on_press(move |s: &mut App, tx: &mut Tx| ears2.pressed(s, &to, tx)) };
        }
        Is::Tool { icon: i, words } => {
            if let Some(stage) = stage(i) {
                // How far something is, to choose from.
                return named(s, p, ears, el().size(t.tap(32.0), t.tap(28.0)).radius(7.0).center().fill(if p.picked { t.chosen } else { rune::Color::TRANSPARENT }).hover_fill(t.chosen).role("radio").checked(p.picked).help(words.clone()).label(words.clone())
                    .focusable(true).focus_ring(2.0, -1.0, t.ink).preserve_focus_on_press(true).child(crate::stage::ring(stage, 14.0, t)));
            }
            let on = if p.picked { t.paper } else { p.color.map_or(t.ink, |c| c.color(t)) };
            if i == "dot" {
                // A colour to choose.
                let at = if t.phone { 10.0 } else { 3.0 };
                el().size(t.tall(30.0), t.tall(30.0)).center().child(el().size(16.0, 16.0).radius(8.0).fill(ink(Tint::Accent))).children(p.picked.then(|| el().absolute(at, at).size(24.0, 24.0).radius(12.0).border(2.0, t.ink)))
            } else {
                let e = row().h(t.tall(32.0)).min_w(if let Len::Points(n) = p.w { n } else { t.tall(32.0) }).px(if words.is_empty() { 5.0 } else { 10.0 }).gap(7.0).justify_center().items_center().shrink_by(0.0);
                let e = if p.picked { e.fill(t.ink) } else { e };
                e.children(super::icon(i).map(|i| icon(i, 17.0).color(on))).children((!words.is_empty()).then(|| text(words.clone()).font(crate::theme::UI).color(on)))
            }
        }
        Is::Menu { icon: i, words } => {
            let e = row().h(t.tap(28.0)).pl(7.0).pr(5.0).gap(3.0).items_center().min_w(0.0).shrink().radius(6.0);
            // Something other than the usual was chosen in it.
            let e = if p.picked { e.fill(t.wash).border(1.0, t.line) } else { e };
            e.children(super::icon(i).map(|i| icon(i, 16.0).color(t.soft))).child(text(words.clone()).font(crate::theme::UI).color(if p.picked { t.ink } else { t.soft }).max_w(260.0).min_w(0.0).truncate()).child(icon(&icons::DOWN, 14.0).color(t.soft))
        }
        Is::Text(words) => {
            // Words and lines keep their size when a sheet grows, or a wide one would shout.
            let size = if p.size > 0.0 { p.size } else { 14.0 };
            let mut st = TextStyle::new(size, if p.weight > 0.0 { p.weight } else { 450.0 }).lh(size * if size > 22.0 { 1.15 } else { 1.42 }).tracking(if size > 22.0 { -0.02 * size } else { 0.0 });
            if p.mono { st = st.mono() }
            let words = text(words.clone()).font(st).color(ink(Tint::Ink));
            let words = match (p.wrap, p.lines) { (_, n) if n > 1 => words.wrap().max_lines(n), (true, _) => words.wrap(), _ => words.truncate() };
            // Every line of it, and not only the piece.
            let words = match p.align { Align::Center if p.wrap || p.lines > 1 => words.align(rune::Align::Center), Align::End if p.wrap || p.lines > 1 => words.align(rune::Align::End), _ => words };
            match p.align { Align::Center => row().justify_center().child(words.shrink()), Align::End => row().justify_end().child(words.shrink()), _ => words }
        }
        Is::Cover(note) => {
            let h = if let Len::Points(h) = p.h { h * k } else { inner * 0.5 };
            ears.cover(s, t, note, inner, h).unwrap_or_else(|| el().w(inner).h(h).fill(t.wash))
        }
        Is::Picture(file) => {
            let h = if let Len::Points(h) = p.h { h * k } else { inner * 0.66 };
            ears.lying(s, t, *file, inner, h).unwrap_or_else(|| el().w(inner).h(h).radius(8.0).fill(t.wash))
        }
        Is::Sign(name) => crate::apps::canvas::view::glyph(crate::apps::canvas::shape(name), if p.size > 0.0 { p.size } else { 28.0 } * k, t),
        Is::Icon(name) if stage(name).is_some() => crate::stage::ring(stage(name).unwrap_or_default(), if p.size > 0.0 { p.size } else { 14.0 }, t),
        Is::Icon(name) => icon(super::icon(name).unwrap_or(&icons::SHAPES), if p.size > 0.0 { p.size } else { 16.0 } * k).color(ink(Tint::Soft)),
        Is::Rule => el().w_full().h(1.0).fill(ink(Tint::Line)),
        Is::Line { points, thick, dash } => {
            let pts: Vec<[f32; 2]> = points.iter().map(|p| [p[0] * k, p[1] * k]).collect();
            let shape = if pts.len() < 2 { Lines::new() } else if *dash { Lines::new().stroke_styled(pts, false, *thick, StrokeStyle::new().with_cap(LineCap::Butt).with_dash_array([6.0, 4.0]), ink(Tint::Accent)) } else { Lines::new().stroke(pts, *thick, ink(Tint::Accent)) };
            el().w_full().h_full().inert().shape(shape)
        }
        Is::Shape(points) => {
            let pts: Vec<[f32; 2]> = points.iter().map(|p| [p[0] * k, p[1] * k]).collect();
            el().w_full().h_full().inert().shape(if pts.len() > 2 { Lines::new().fill(pts, p.fill.unwrap_or(Tint::Accent).color(t)) } else { Lines::new() })
        }
        Is::Arc { from, to, r, thick } => {
            let (turn, r, thick) = (std::f32::consts::TAU, r * k, thick * k);
            // All the way around it has no ends, and a shape that meets itself would be filled.
            if to - from >= 0.9999 { el().size(r * 2.0, r * 2.0).radius(r).border(thick, ink(Tint::Accent)) } else {
                let pts = chart::ring(r, r, (r - thick).max(0.5), from * turn - turn / 4.0, to * turn - turn / 4.0);
                el().size(r * 2.0, r * 2.0).shape(Lines::new().fill(pts, ink(Tint::Accent)))
            }
        }
        Is::Dot(r) => el().size(r * 2.0 * k, r * 2.0 * k).radius(r * k).fill(ink(Tint::Accent)),
        Is::Chart(c) => c.view(t, inner),
        Is::Table(x) => x.view(t, inner),
        Is::Button { strong } => {
            let name = p.kids.first().map_or("", |x| if let Is::Text(s) = &x.is { s } else { "" });
            // Two buttons without a name are told apart by what they do.
            let key = ears.key(if p.key.is_empty() { &p.press } else { &p.key });
            if *strong { ui::primary(t, key, name) } else if p.plain { ui::plain(t, key, name) } else { ui::outline(t, key, name) }
        }
        Is::Field { .. } => ears.field(s, t, p),
        Is::Check(on) => el().size(18.0, 18.0).radius(6.0).center().role("checkbox").checked(*on)
            .fill(if *on { t.ink } else { rune::Color::TRANSPARENT }).border(1.5, if *on { t.ink } else { t.soft.alpha(0.75) })
            .children(on.then(|| icon(&icons::CHECK, 13.0).color(t.paper))),
    };
    // Anywhere else it could be put over what Sandstone itself says about it.
    if let Some([x, y]) = p.at.filter(|_| sheet) { e = e.absolute(x * k, y * k) }
    // Lines and shapes cover the sheet they are on.
    let covers = matches!(p.is, Is::Line { .. } | Is::Shape(_));
    // How wide a menu says it is, is for what opens and not for its name.
    match p.w { _ if matches!(p.is, Is::Menu { .. }) => {} Len::Points(n) if !covers => e = e.w(n * k), Len::Part(n) if !covers => e = e.w_frac(n), _ => {} }
    match p.h { Len::Points(n) if !covers => e = e.h(if matches!(p.is, Is::Button { .. }) { t.tap(n * k) } else { n * k }), Len::Part(n) if !covers => e = e.h_frac(n), _ => {} }
    if p.least > 0.0 { e = e.min_h(p.least * k) }
    // With a width as well, that is the least before it goes to the next line.
    if p.grow > 0.0 { e = e.grow(p.grow).min_w(0.0); if let Len::Points(n) = p.w { e = e.flex_basis(n * k) } }
    if p.pad != [0.0; 4] { e = e.pt(p.pad[0] * k).pr(p.pad[1] * k).pb(p.pad[2] * k).pl(p.pad[3] * k) }
    if let Some(c) = p.fill.filter(|_| !matches!(p.is, Is::Shape(_))) {
        let c = c.color(t);
        // What lies over a page hides what is under it, so the dots of a canvas don't run through the words.
        e = e.fill(if p.lifted && c.a < 1.0 { theme::solid(c, t.paper) } else { c });
    }
    if let Some(c) = p.border { e = e.border(1.0, c.color(t)) }
    if p.radius > 0.0 { e = e.radius(p.radius * k) }
    if p.lifted { e = e.shadow(1.0, 3.0, rune::Color::BLACK.alpha(if t.dark { 0.2 } else { 0.06 })) }
    if let Is::Menu { .. } = p.is {
        let (key, ears2) = (p.key.clone(), ears.clone());
        e = e.radius(6.0).focusable(true).focus_ring(2.0, 0.0, t.ink).role("button").cursor(rune::Cursor::Pointer).hover_fill(t.wash).on_press(move |s: &mut App, tx: &mut Tx| ears2.opens(s, &key, tx));
        if p.label.is_empty() { let mut w = Vec::new(); p.words(&mut w); e = e.label(w.join(" ")) }
        if ears.is_open(s, &p.key) { e = e.fill(t.chosen) }
    }
    if let Is::Button { .. } = p.is { e = e.help_keys(ears.keys(s, &p.press)) }
    if p.head { let mut w = Vec::new(); p.words(&mut w); e = e.role("heading").label(w.first().map_or(String::new(), |w| (*w).to_string())) }
    if p.faint < 1.0 { e = e.opacity(p.faint) }
    // A plugin doesn't know what people are called, so it leaves room for that.
    let says = |words: &str| if let Is::Person(who) = p.is { words.replace("{}", &s.called(who)) } else { words.to_owned() };
    if !p.tip.is_empty() { e = e.help(says(&p.tip)) } else if let Is::Tool { .. } = p.is { e = e.help(p.label.clone()) }
    if let Is::Tool { .. } = p.is { e = e.radius(8.0).help_keys(ears.keys(s, &p.press)).preserve_focus_on_press(true).a11y_selected(p.picked) }
    if !p.label.is_empty() { e = e.label(says(&p.label)) }
    if p.scroll { e = if p.is == Is::Row { e.scroll_x() } else { e.min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }) } }
    if !p.press.is_empty() && !matches!(p.is, Is::Field { .. }) {
        let (to, ears2, ends) = (p.press.clone(), ears.clone(), p.closes || matches!(p.is, Is::Button { .. }));
        e = e.focusable(true).focus_ring(2.0, 1.0, t.ink).on_press(move |s: &mut App, tx: &mut Tx| { if ends { ears2.chose(s, tx) } ears2.pressed(s, &to, tx) });
        if !matches!(p.is, Is::Button { .. }) {
            e = e.role(if matches!(p.is, Is::Check(_)) { "checkbox" } else if p.press.starts_with("https://") { "link" } else { "button" }).cursor(rune::Cursor::Pointer);
            // Enough for a finger, whatever is in it.
            if t.phone && matches!(p.is, Is::Row | Is::Column) { e = e.min_h(t.tall(p.least * k)) }
            if p.fill.is_none() && !matches!(p.is, Is::Check(_)) && !(p.picked && !matches!(&p.is, Is::Tool { icon, .. } if icon == "dot")) { e = e.hover_fill(t.wash) }
        }
    }
    if !p.key.is_empty() && !matches!(p.is, Is::Button { .. } | Is::Field { .. } | Is::Stage { .. }) { e = e.key(ears.key(&p.key)) }
    ears.drags(s, t, e, p)
}

/// The sign for how far something is, by its name.
fn stage(icon: &str) -> Option<crate::stage::Stage> {
    crate::stage::Stage::read(icon.strip_prefix("stage-")?)
}

/// What is pressed and what it is called, for a piece that is drawn in its own way.
fn named(_: &App, p: &Piece, ears: &impl Ears, e: El) -> El {
    let (to, ears2) = (p.press.clone(), ears.clone());
    e.key(ears.key(if p.key.is_empty() { &p.press } else { &p.key })).on_press(move |s: &mut App, tx: &mut Tx| ears2.pressed(s, &to, tx))
}

/// So many of a list are in a block of a note.
pub const LISTED: usize = 200;

/// How tall a stage is that doesn't say.
pub const STAGE: f32 = 420.0;

/// About how tall something is, `w` wide, until it has been laid out.
pub fn tall(p: &Piece, w: f32) -> f32 {
    let w = (match p.w { Len::Auto => w, Len::Points(n) => n, Len::Part(n) => w * n } - p.pad[1] - p.pad[3]).max(1.0);
    let gaps = p.gap * p.kids.len().saturating_sub(1) as f32;
    let inside = match &p.is {
        Is::Column => p.kids.iter().map(|k| tall(k, w)).sum::<f32>() + gaps,
        Is::Row if across(p, w).is_some() => {
            let n = across(p, w).unwrap_or(1);
            let each = (w - p.gap * (n - 1) as f32) / n as f32;
            p.kids.chunks(n).map(|line| line.iter().map(|k| tall(&Piece { w: Len::Auto, ..k.clone() }, each)).fold(0.0, f32::max) + p.gap).sum::<f32>() - p.gap
        }
        Is::Row => {
            let grows: f32 = p.kids.iter().map(|k| k.grow).sum();
            p.kids.iter().map(|k| tall(k, if k.grow > 0.0 { (w - gaps) * k.grow / grows } else { wide(k).min(w) })).fold(0.0, f32::max)
        }
        Is::Layer([lw, lh]) => lh * w / lw.max(1.0),
        Is::Stage { .. } => STAGE,
        Is::Board { .. } => 340.0,
        Is::Card(_) => 84.0,
        Is::Task { .. } | Is::Todo { .. } => 38.0,
        Is::Name(_) | Is::Place(..) => 32.0,
        Is::List(r) => r.all.iter().take(LISTED).map(|x| match x { Row::Task { .. } | Row::Todo { .. } => 38.0, Row::Name(_, above) => 32.0 + above, Row::Own(i) => tall(&r.own[*i], w) }).sum::<f32>(),
        Is::Person(_) => 30.0,
        Is::Wire { .. } | Is::Float(_) | Is::Bar | Is::Lane { .. } | Is::Dates(_) | Is::Entry { .. } => 0.0,
        Is::Month { .. } => crate::apps::calendar::TALL,
        Is::Undated(_) => 280.0,
        Is::Notes { which, .. } => crate::apps::table::ROW * (1 + if let crate::pieces::Which::These(all) = which { all.len().min(LISTED) } else { 10 }) as f32,
        Is::People { which, .. } => 40.0 + 56.0 * if let crate::pieces::Which::These(all) = which { all.len().min(LISTED) } else { 8 } as f32,
        Is::Coming => 280.0,
        Is::Calendars => 120.0,
        Is::Pick { .. } => 30.0,
        Is::Tool { .. } | Is::Menu { .. } => 32.0,
        Is::Cover(_) => w * 0.5,
        Is::Picture(_) => w * 0.66,
        Is::Text(s) => {
            let size = if p.size > 0.0 { p.size } else { 14.0 };
            let line = size * if size > 22.0 { 1.15 } else { 1.42 };
            if p.wrap || p.lines > 1 { line * s.lines().map(|l| (l.chars().count() as f32 * size * 0.5 / w).ceil().max(1.0)).sum::<f32>().min(if p.lines > 1 { p.lines as f32 } else { 99.0 }) } else { line }
        }
        Is::Icon(_) => if p.size > 0.0 { p.size } else { 16.0 },
        Is::Sign(_) => if p.size > 0.0 { p.size } else { 28.0 },
        Is::Chart(c) => c.tall(w),
        Is::Table(t) => t.tall(),
        Is::Arc { r, .. } | Is::Dot(r) => r * 2.0,
        Is::Rule => 1.0,
        Is::Button { .. } => 32.0,
        Is::Field { .. } => 38.0,
        Is::Check(_) => 18.0,
        Is::Line { .. } | Is::Shape(_) => 0.0,
    };
    match p.h { Len::Points(n) => n, _ => (inside + p.pad[0] + p.pad[2]).max(p.least) }
}

/// About how wide something is that says nothing about it.
pub fn wide(p: &Piece) -> f32 {
    let pad = p.pad[1] + p.pad[3];
    pad + match &p.is {
        Is::Text(s) => s.lines().map(|l| l.chars().count()).max().unwrap_or(0) as f32 * if p.size > 0.0 { p.size } else { 14.0 } * 0.54,
        Is::Icon(_) => if p.size > 0.0 { p.size } else { 16.0 },
        Is::Sign(_) => if p.size > 0.0 { p.size } else { 28.0 },
        Is::Person(_) => if p.press.is_empty() { 22.0 } else { 30.0 },
        Is::Dot(r) => r * 2.0,
        Is::Arc { r, .. } => r * 2.0,
        Is::Check(_) => 18.0,
        Is::Button { .. } => 28.0 + p.kids.iter().map(wide).sum::<f32>(),
        Is::Row => p.kids.iter().map(wide).sum::<f32>() + p.gap * p.kids.len().saturating_sub(1) as f32,
        Is::Column => p.kids.iter().map(wide).fold(0.0, f32::max),
        Is::Tool { icon, words } => match (icon.as_str(), words.as_str()) { ("dot", _) => 30.0, (_, "") => 32.0, (i, w) => crate::apps::canvas::wide(w) * 14.0 + if i.is_empty() { 22.0 } else { 46.0 } },
        Is::Menu { words, icon } => crate::apps::canvas::wide(words) * 14.0 + if icon.is_empty() { 30.0 } else { 49.0 },
        _ => match p.w { Len::Points(n) => n, _ => 0.0 },
    }
}
