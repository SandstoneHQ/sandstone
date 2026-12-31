//! Others who have the same note or canvas open: their faces in the bar, where they are writing, and what they have
//! selected. None of it is kept. A caret comes with a hash of the line it is in, because it can be here before the
//! words are: once the lines agree the place is exact, and until then it moves with the letters around it.

use std::ops::Range;

use rune::{Color, El, Live, TextHighlight, Tx, el, icon, row, text};
use rune_json::{Value, json};

use crate::app::App;
use crate::doc::{Pos, Sel, moved};
use crate::theme::{self, Theme};
use crate::{editor, icons, people};

/// How long the name stays over a caret that stopped moving.
const NAMED: f64 = 4.0;
/// Between two messages about where somebody is.
const EVERY: f64 = 0.05;

#[derive(Default)]
pub struct Beside {
    /// What the server knows is on this screen.
    item: Option<u64>,
    pub all: Vec<Other>,
    /// What was said last about this screen, and when.
    said: Option<Vec<u8>>,
    at: f64,
    /// Names over carets, in the window.
    flags: Vec<(i64, [f32; 4])>,
    /// The names have to be put in place again.
    stale: bool,
    /// Whose eyes this screen looks through.
    follow: Option<i64>,
    /// In a picture, where a plugin says only later what it shows.
    #[cfg(feature = "tooling")]
    pretends: bool,
    /// When the pointers were moved last.
    glided: f64,
}

/// Somebody on another device. That can be the same person as here.
pub struct Other {
    conn: i64,
    pub by: i64,
    /// What the device is called, when it belongs to this person.
    device: String,
    pub spot: Option<Spot>,
    /// What they have selected on a canvas.
    pub things: Vec<u64>,
    /// Their pointer on a canvas: where it is, and where it is drawn on the way there.
    pub point: Option<[f32; 2]>,
    now: [f32; 2],
    drawn: Live<[f32; 2]>,
    /// A line that they are drawing, and how long it stays after that. It comes by itself once it is done.
    line: Vec<[f32; 2]>,
    line_until: Option<f64>,
    /// What of a canvas they see.
    view: Option<[f32; 4]>,
    until: f64,
}

pub struct Spot {
    pub head: Pos,
    from: Pos,
    hash: String,
    exact: Pos,
    /// The line it is in, as it was when `head` was worked out.
    line: String,
}

/// The same on every device, which the hash of the standard library doesn't promise.
fn hash(s: &str) -> String {
    let h = s.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    format!("{h:x}")
}

impl Other {
    fn new(conn: i64, by: i64, device: String) -> Other {
        Other { conn, by, device, spot: None, things: Vec::new(), point: None, now: [0.0; 2], drawn: Live::new([0.0; 2]), line: Vec::new(), line_until: None, view: None, until: 0.0 }
    }

    /// What to call them. One's own devices go by their names.
    fn name(&self, s: &App) -> String {
        if !s.is_me(self.by) {
            return s.called(self.by);
        }
        if self.device.is_empty() { "Your other device".into() } else { self.device.clone() }
    }

    fn color(&self, s: &App) -> Color {
        if s.is_me(self.by) { s.color_of_next() } else { s.color_of(self.by) }
    }
}

fn key(conn: i64) -> String {
    format!("beside{conn}")
}

/// The note or the canvas that is on the screen.
fn here(s: &App) -> Option<u64> {
    if let Some(c) = s.canvas_here() {
        return Some(c.0);
    }
    s.open.as_ref().filter(|_| s.in_notes()).map(|h| h.id)
}

pub(crate) fn who(s: &mut App, conn: i64, by: i64, item: u64, here: bool, device: String) {
    if s.beside.item != Some(item) {
        return;
    }
    s.beside.all.retain(|o| here && o.conn == conn || o.conn != conn);
    if here && !s.beside.all.iter().any(|o| o.conn == conn) {
        s.beside.all.push(Other::new(conn, by, device));
        // Whoever comes is told where everybody is.
        s.beside.said = None;
    }
    if !here {
        s.beside.follow.take_if(|c| *c == conn);
        if let Some(g) = s.stage_mut() { g.no_afar(conn) }
    }
}

/// Says whether something other than a pointer changed, which moves without drawing everything again.
pub(crate) fn live(s: &mut App, conn: i64, item: u64, body: &[u8], clock: f64) -> bool {
    if s.beside.item != Some(item) {
        return false;
    }
    let may = s.beside.all.iter().find(|o| o.conn == conn).is_none_or(|o| s.others_may_draw(o.by, item));
    let Some(v) = std::str::from_utf8(body).ok().and_then(|b| rune_json::parse_owned(b).ok()) else { return false };
    let Some(o) = s.beside.all.iter_mut().find(|o| o.conn == conn) else { return false };
    let id = |v: Option<&Value>| v.and_then(|v| v.as_str()).and_then(|v| u64::from_str_radix(v, 16).ok());
    let pos = |b: &str, a: &str| Some(Pos { id: id(v.get(b))?, at: usize::try_from(v.get(a)?.as_i64()?).ok()? });
    let all = |v: Option<&Value>| v.and_then(|v| v.as_array()).unwrap_or_default().iter().filter_map(Value::as_f64).map(|n| (n as f32).clamp(-2e6, 2e6)).filter(|n| !n.is_nan()).collect::<Vec<f32>>();
    let point = all(v.get("p")).first_chunk::<2>().copied();
    let new = point.is_some() != o.point.is_some();
    // One that wasn't there yet doesn't fly in from somewhere.
    if o.point.is_none() && let Some(p) = point { o.now = p; o.drawn.snap(p); }
    o.point = point;
    let view = all(v.get("v")).first_chunk::<4>().copied();
    let line: Vec<[f32; 2]> = all(v.get("l")).as_chunks::<2>().0.to_vec();
    // Whoever may only look can't make it seem that something is drawn or moves.
    let line = if may { line } else { Vec::new() };
    let lined = line != o.line && !(line.is_empty() && o.line_until.is_some());
    if !line.is_empty() { (o.line, o.line_until) = (line, None) } else if !o.line.is_empty() { o.line_until.get_or_insert(clock + 0.8); }
    let (by, size) = (all(v.get("m")).first_chunk::<2>().copied(), v.get("z").and_then(|z| Some((id(z.as_array()?.first())?, all(Some(z)).first_chunk::<2>()?.map(|n| n.clamp(20.0, 20_000.0))))));
    let had = std::mem::take(&mut o.things);
    o.things = v.get("on").and_then(|x| x.as_array()).map(|x| x.iter().filter_map(|x| id(Some(x))).collect()).unwrap_or_default();
    o.spot = pos("b", "a").map(|head| {
        let hash = v.get("h").and_then(|h| h.as_str()).unwrap_or_default().to_owned();
        Spot { head, from: pos("c", "d").unwrap_or(head), hash, exact: head, line: String::new() }
    });
    o.until = clock + NAMED;
    let chosen = o.things != had;
    let on = o.things.clone();
    o.view = view.or(o.view);
    let view = o.view;
    let spot = o.spot.is_some();
    follow(s);
    let followed = s.beside.follow == Some(conn);
    if let Some(g) = s.stage_mut() {
        if may { g.from_afar(conn, &on, by, size, clock) }
        if followed { g.follow(view) }
    }
    new || lined || chosen || spot
}

/// Moves the carets of others with the words, after they changed.
pub(crate) fn follow(s: &mut App) {
    s.beside.stale = true;
    let doc = &s.doc;
    for p in s.beside.all.iter_mut().filter_map(|o| o.spot.as_mut()) {
        let Some(b) = doc.get(p.head.id) else { continue };
        let now = &b.edit.text;
        if p.line == *now {
            continue;
        }
        let one = p.from.id == p.head.id;
        if hash(now) == p.hash {
            let by = p.exact.at as isize - p.head.at as isize;
            if one && !p.line.is_empty() {
                p.from.at = p.from.at.saturating_add_signed(by);
            }
            p.head.at = p.exact.at;
        } else if !p.line.is_empty() {
            p.head.at = moved(&p.line, now, p.head.at);
            if one {
                p.from.at = moved(&p.line, now, p.from.at);
            }
        }
        p.line.clone_from(now);
    }
}

/// Where this person is, for the others.
fn mine(s: &App) -> Value {
    if let Some((_, _, g)) = s.stage() {
        let m = g.mine();
        let n = |x: f32| Value::from((f64::from(x) * 10.0).round() / 10.0);
        let all = |x: &[f32]| Value::from(x.iter().map(|x| n(*x)).collect::<Vec<_>>());
        let mut v = vec![("on".to_owned(), Value::Array(m.on.iter().take(200).map(|id| Value::from(format!("{id:x}"))).collect()))];
        if let Some(p) = m.point { v.push(("p".into(), all(&p))) }
        if let Some(by) = m.by { v.push(("m".into(), all(&by))) }
        if let Some((id, to)) = m.size { v.push(("z".into(), Value::from(vec![Value::from(format!("{id:x}")), n(to[0]), n(to[1])]))) }
        // The server takes 8 KB at once, and a long line is still the same with fewer points.
        if m.line.len() > 1 {
            let every = m.line.len().div_ceil(250);
            v.push(("l".into(), all(&m.line.iter().enumerate().filter(|(i, _)| i % every == 0 || i + 1 == m.line.len()).flat_map(|(_, p)| *p).collect::<Vec<_>>())));
        }
        // Who follows somebody shows others the same, so two who follow each other don't drift away.
        let view = s.beside.follow.and_then(|c| s.beside.all.iter().find(|o| o.conn == c)?.view).unwrap_or(m.view);
        v.push(("v".into(), all(&view)));
        return Value::Object(v);
    }
    // Who only reads has no caret, just a face in the bar.
    let place = s.doc.selection().filter(|_| !s.reads()).and_then(|x| Some((x, s.doc.get(x.head.id)?)));
    place.map_or(json!({}), |(x, b)| json!({
        "b": format!("{:x}", x.head.id), "a": x.head.at as i64, "c": format!("{:x}", x.anchor.id), "d": x.anchor.at as i64, "h": hash(&b.edit.text),
    }))
}

pub(crate) fn poll(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    let item = here(s);
    #[cfg(feature = "tooling")]
    if s.beside.pretends && item.is_none() { return false }
    if s.beside.item != item {
        s.beside = Beside { item, ..Beside::default() };
        if let Some(l) = &s.sync.line {
            l.open(item);
        }
    }
    let Some(item) = item.filter(|_| !s.beside.all.is_empty()) else { return false };
    // The words go first, so that a caret never stands where there is nothing yet.
    if s.unsaved.is_none() {
        let now = rune_json::to_string(&mine(s)).unwrap_or_default().into_bytes();
        if s.beside.said.as_ref() != Some(&now) {
            if clock + 1e-4 >= s.beside.at + EVERY {
                if let Some(l) = &s.sync.line {
                    l.live(item, now.clone());
                }
                (s.beside.said, s.beside.at) = (Some(now), clock);
            } else {
                tx.wake_at(s.beside.at + EVERY);
            }
        }
    }
    let glided = glide(s, clock, tx);
    if let Some(t) = s.beside.all.iter().map(|o| o.until).filter(|t| *t > clock).reduce(f64::min) {
        tx.wake_at(t);
    }
    let n = s.beside.flags.len();
    let all = &s.beside.all;
    s.beside.flags.retain(|f| all.iter().any(|o| o.conn == f.0 && o.until > clock));
    if std::mem::take(&mut s.beside.stale) {
        place(s, tx);
    }
    s.beside.flags.len() != n || glided
}

/// Pointers, and what others move, glide from one message to the next. Says whether more than a pointer was moved.
fn glide(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    let after = (clock - std::mem::replace(&mut s.beside.glided, clock)).clamp(0.0, 0.1) as f32;
    let k = 1.0 - (-after / 0.055).exp();
    let (mut more, mut moved) = (false, false);
    for o in &mut s.beside.all {
        if let Some(to) = o.point.filter(|p| *p != o.now) {
            o.now = if (to[0] - o.now[0]).hypot(to[1] - o.now[1]) < 0.3 { to } else { [o.now[0] + (to[0] - o.now[0]) * k, o.now[1] + (to[1] - o.now[1]) * k] };
            o.drawn.snap(o.now);
            more |= o.now != to;
        }
        if let Some(t) = o.line_until {
            if clock >= t { (o.line, o.line_until) = (Vec::new(), None); moved = true } else { tx.wake_at(t) }
        }
    }
    if let Some(g) = s.stage_mut() {
        let (m, still) = g.glide(k, clock);
        (moved, more) = (moved || m, more || still);
    }
    if more { tx.wake_at(clock + 1.0 / 120.0) }
    moved
}

/// Others have the same open.
pub fn anybody(s: &App) -> bool {
    !s.beside.all.is_empty()
}

/// Whoever is followed, and their colour.
pub(crate) fn watched(s: &App) -> Option<(String, Color)> {
    let c = s.beside.follow?;
    s.beside.all.iter().find(|o| o.conn == c).map(|o| (o.name(s), o.color(s)))
}

/// Looks for oneself again. Says whether somebody was followed.
pub(crate) fn let_go(s: &mut App) -> bool {
    if s.beside.follow.take().is_none() { return false }
    if let Some(g) = s.stage_mut() { g.follow(None) }
    true
}

/// Says who is followed, and how to stop.
pub(crate) fn chip(t: Theme, name: &str, c: Color) -> El {
    row().key("follow-stop").h(t.tall(30.0)).pl(12.0).pr(8.0).gap(7.0).items_center().radius(15.0).fill(c).shadow(3.0, 10.0, Color::BLACK.alpha(0.16)).role("button").label(format!("Stop following {name}")).help("Stop following")
        .focusable(true).focus_ring(2.0, 2.0, t.ink).on_press(|s: &mut App| { let_go(s); })
        .child(text(format!("Following {name}")).font(theme::UI_SMALL).color(Color::WHITE)).child(icon(&icons::X, 14.0).color(Color::WHITE))
}

/// The lines that others are drawing.
pub(crate) fn drawing(s: &App) -> impl Iterator<Item = (&Vec<[f32; 2]>, Color)> {
    s.beside.all.iter().filter(|o| o.line.len() > 1).map(|o| (&o.line, o.color(s)))
}

/// The pointers of others. `back` undoes the scale of the page.
pub(crate) fn pointers(s: &App, back: f32) -> Vec<El> {
    s.beside.all.iter().filter(|o| o.point.is_some()).map(|o| {
        let c = o.color(s);
        el().key(format!("pointer{}", o.conn)).absolute(0.0, 0.0).size(1.0, 1.0).inert().live_offset(&o.drawn)
            .child(el().absolute(0.0, 0.0).size(1.0, 1.0).scale(back).origin(0.0, 0.0)
                .child(icon(&icons::POINTER, 24.0).color(Color::WHITE).absolute(-5.0, -5.0)).child(icon(&icons::POINTER, 20.0).color(c).absolute(-3.0, -3.0))
                .child(el().absolute(13.0, 15.0).child(tag(o.name(s), c))))
    }).collect()
}

/// Finds out where the names go, once the words have their places.
pub(crate) fn place(s: &mut App, tx: &mut Tx) {
    let clock = tx.clock();
    let conns: Vec<i64> = s.beside.all.iter().filter(|o| o.spot.is_some() && o.until > clock).map(|o| o.conn).collect();
    if conns.is_empty() || s.aside() {
        s.beside.flags.clear();
        return;
    }
    tx.read_highlights_after_layout("page", conns.iter().map(|c| key(*c)).collect::<Vec<_>>(), move |s: &mut App, batch, tx| {
        let view = batch.viewport_rect.unwrap_or_default();
        let flags: Vec<(i64, [f32; 4])> = conns.iter().zip(&batch.highlights).filter_map(|(c, h)| Some((*c, h.as_ref()?.window_rect)))
            .filter(|(_, r)| r[1] > view[1] && r[1] + r[3] < view[1] + view[3]).collect();
        if s.beside.flags == flags { tx.live_only() } else { s.beside.flags = flags }
    });
}

/// The carets and selections of others in block `i`.
pub fn marks(s: &App, t: Theme, i: usize, id: u64) -> Vec<TextHighlight> {
    if s.beside.all.is_empty() || s.aside() {
        return Vec::new();
    }
    let len = s.doc.blocks()[i].edit.text.len();
    let mut out = Vec::new();
    for o in &s.beside.all {
        let Some(p) = &o.spot else { continue };
        // The colours of people are made for white letters on them, so on a dark page a thin line needs more light.
        let c = o.color(s);
        let c = if t.dark { c.mix(Color::WHITE, 0.35) } else { c };
        if let Some(r) = within(s, p, i, len).filter(|r| !r.is_empty()) {
            out.push(TextHighlight::new(r, c.alpha(if t.dark { 0.28 } else { 0.18 })).pad(0.0).radius(0.0));
        }
        if p.head.id == id {
            out.push(TextHighlight::caret(near(s, i, p.head.at), c).key(key(o.conn)));
        }
    }
    out
}

/// A place in the words of block `i` that is never inside a letter.
fn near(s: &App, i: usize, at: usize) -> usize {
    let words = &s.doc.blocks()[i].edit.text;
    words.floor_char_boundary(at.min(words.len()))
}

fn within(s: &App, p: &Spot, i: usize, len: usize) -> Option<Range<usize>> {
    let ((a, from), (b, to)) = s.doc.ordered(Sel { anchor: p.from, head: p.head })?;
    (a..=b).contains(&i).then(|| if i == a { near(s, i, from) } else { 0 }..if i == b { near(s, i, to) } else { len })
}

/// Names over the carets that just moved.
pub fn view(s: &App) -> Vec<El> {
    if !s.in_notes() || s.over.is_some() {
        return Vec::new();
    }
    s.beside.flags.iter().filter_map(|(conn, r)| {
        let o = s.beside.all.iter().find(|o| o.conn == *conn)?;
        Some(el().key(format!("flag{conn}")).absolute(r[0], r[1] - 19.0).inert().child(tag(o.name(s), o.color(s))))
    }).collect()
}

pub(crate) fn tag(name: String, c: Color) -> El {
    row().h(20.0).px(6.0).items_center().radius(4.0).fill(c).child(text(name).font(theme::UI_LABEL).color(Color::WHITE))
}

/// Somebody who has selected this on the canvas.
pub fn on_thing(s: &App, id: u64) -> Option<(Color, String)> {
    s.beside.all.iter().find(|o| o.things.contains(&id)).map(|o| (o.color(s), o.name(s)))
}

fn everybody(s: &App) -> Vec<&Other> {
    let mut all: Vec<&Other> = Vec::new();
    for o in &s.beside.all {
        // Somebody else is one face, however many devices they have. Of one's own, each is told apart.
        if s.is_me(o.by) || !all.iter().any(|x| x.by == o.by) {
            all.push(o);
        }
    }
    all
}

/// How much of the bar `faces` takes.
pub fn faces_width(s: &App, small: bool) -> f32 {
    let (n, most) = (everybody(s).len(), if small { 1 } else { 4 });
    if n == 0 { 0.0 } else { 12.0 + n.min(most) as f32 * 30.0 + if n > most { 20.0 } else { 0.0 } }
}

/// Everybody else who is here, for the bar. A press goes to where they are.
pub fn faces(s: &App, t: Theme, small: bool) -> Option<El> {
    let all = everybody(s);
    if all.is_empty() {
        return None;
    }
    let most = if small { 1 } else { 4 };
    let more = all.len().saturating_sub(most);
    Some(row().key("beside").gap(2.0).px(4.0).items_center().role("group").label("Also here")
        .children(all.iter().take(most).map(|o| {
            let (by, conn, name) = (o.by, o.conn, o.name(s));
            el().key(if s.is_me(by) { format!("own{conn}") } else { format!("with{by}") }).size(t.tap(28.0), t.tap(28.0)).radius(17.0).center().hover_fill(t.wash).role("button").label(format!("{name} is here")).help(name)
                .focusable(true).focus_ring(2.0, 0.0, t.ink).preserve_focus_on_press(true)
                .on_press(move |s: &mut App, tx: &mut Tx| go(s, by, conn, tx))
                .child(people::mark(s, by, 24.0))
        }).collect::<Vec<_>>())
        .children((more > 0).then(|| text(format!("+{more}")).font(theme::UI_SMALL).color(t.soft))))
}

fn go(s: &mut App, by: i64, conn: i64, tx: &mut Tx) {
    let clock = tx.clock();
    let mine = s.is_me(by);
    let Some(i) = (0..s.beside.all.len()).filter(|i| if mine { s.beside.all[*i].conn == conn } else { s.beside.all[*i].by == by }).max_by_key(|i| s.beside.all[*i].spot.is_some()) else { return };
    // On a canvas it goes where they are, and stays with them until somebody looks elsewhere. A second press stops it too.
    if s.stage().is_some() && let Some(v) = s.beside.all.iter().filter(|o| if mine { o.conn == conn } else { o.by == by }).find_map(|o| o.view.map(|v| (o.conn, v))) {
        if s.beside.follow == Some(v.0) { let_go(s); return }
        s.beside.follow = Some(v.0);
        if let Some(g) = s.stage_mut() { g.follow(Some(v.1)) }
        return tx.request_poll();
    }
    let o = &mut s.beside.all[i];
    if let Some(id) = o.things.first().copied() {
        if let Some(g) = s.stage_mut() { g.show(id) }
        return;
    }
    let Some(p) = &o.spot else {
        let o = &s.beside.all[i];
        let words = if mine { format!("This is open on {} too", if o.device.is_empty() { "your other device" } else { &o.device }) } else { format!("{} is reading", s.called(by)) };
        return s.say(&words, None, tx);
    };
    o.until = clock + NAMED;
    s.beside.stale = true;
    let (id, conn) = (p.head.id, o.conn);
    tx.scroll_center_highlight_unless_visible_in("page", editor::row_of(s, id), key(conn));
    tx.request_poll();
}

/// For pictures: somebody who is here too, in block `i` or with a thing on a canvas.
pub(crate) fn pretend(s: &mut App, by: i64, spot: Option<(usize, usize, usize)>, things: Vec<u64>) {
    s.beside.item = here(s);
    let spot = spot.map(|(i, from, at)| {
        let b = &s.doc.blocks()[i];
        let head = Pos { id: b.id, at };
        Spot { head, from: Pos { id: b.id, at: from }, hash: String::new(), exact: head, line: b.edit.text.clone() }
    });
    s.beside.all.push(Other { spot, things, until: if spot_moves(by) { 1e9 } else { 0.0 }, ..Other::new(by, by, if s.is_me(by) { "Pixel 10".into() } else { String::new() }) });
    s.beside.stale = true;
}

/// For pictures: where the pointer of somebody is on canvas `item`, and the line they are drawing.
#[cfg(feature = "tooling")]
pub(crate) fn pretend_at(s: &mut App, item: u64, by: i64, at: [f32; 2], line: Vec<[f32; 2]>, follow: bool) {
    (s.beside.item, s.beside.pretends) = (Some(item), true);
    if follow { s.beside.follow = Some(by) }
    if let Some(o) = s.beside.all.iter_mut().find(|o| o.by == by) {
        (o.point, o.now, o.line) = (Some(at), at, line);
        o.drawn.snap(at);
    }
}

/// In a picture everybody but Noor has just moved.
fn spot_moves(by: i64) -> bool {
    by != 5
}

impl App {
    /// How long words wait before they are written down: less while somebody else is watching them come.
    pub(crate) fn save_after(&self) -> (f64, f64) {
        if self.beside.all.is_empty() { (crate::app::SAVE_AFTER, crate::app::SAVE_WITHIN) } else { (0.1, 0.25) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::canvas::Canvas;
    use crate::sync::wire::{Let, Level};

    #[test]
    fn who_only_looks_at_a_canvas_moves_nothing_on_it() {
        let mut s = crate::sample::app();
        let space = crate::sample::together(&mut s);
        s.apps.canvas.all.push(Canvas { id: 4242, name: "Ours".into(), space: Some(space), pos: 1.0, ..Default::default() });
        let lets = |s: &mut App, item: i64, level: Level| {
            let me = s.sync.me.as_mut().unwrap();
            me.spaces.iter_mut().find(|x| x.id == space as i64).unwrap().people.iter_mut().find(|p| p.id == 6).unwrap().lets = vec![Let { item, level }];
        };
        let says = br#"{"p":[1,2],"l":[0,0,9,9],"m":[50,0],"z":["5",-900000000,0]}"#;
        let drawn = |s: &mut App, by: i64| {
            s.beside = Beside { item: Some(4242), all: vec![Other::new(7, by, String::new())], ..Beside::default() };
            live(s, 7, 4242, says, 0.0);
            // Where they point is seen either way.
            assert_eq!(s.beside.all[0].point, Some([1.0, 2.0]));
            !s.beside.all[0].line.is_empty()
        };
        assert!(drawn(&mut s, 2), "a member");
        for (item, level, may) in [(4242, Level::Read, false), (4242, Level::Comment, false), (3, Level::Edit, false), (4242, Level::Edit, true)] {
            lets(&mut s, item, level);
            assert_eq!(drawn(&mut s, 6), may, "{item} {level:?}");
        }
    }
}
