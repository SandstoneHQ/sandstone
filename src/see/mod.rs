//! Looking into a file without leaving the app. `read.rs` finds out what it is, and this shows it: pages, words, sheets,
//! code, pictures, sound and film, or what is in an archive. What can't be shown says so, and can still be opened elsewhere.

use std::cell::Cell;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use rune::{Drag, El, GrowthSpec, Key, KeyEvent, Link, Mark, MediaStream, Player, PlayerState, Span, Spring, SurfaceFit, Tx, col, el, icon, row, text};

use crate::app::App;
use crate::code::Part;
use crate::doc::{Data, Kind};
use crate::files::{self, Att};
use crate::over::{self, Over};
use crate::theme::{self, Theme};
use crate::{icons, list, pictures, ui};

mod office;
mod old;
pub mod pages;
pub mod read;
mod rtf;
mod xml;

use pages::Pages;
use read::{Not, Piece, Sheet, Shown};

pub struct See {
    name: String,
    att: Att,
    coming: Option<Receiver<Result<Shown, Why>>>,
    what: What,
    /// How much larger than it fits.
    zoom: f32,
    sheet: usize,
    /// Goes up when the rows of a list are others.
    version: Cell<u64>,
    opening: Opening,
}

/// How long a recording has been opening. The player of Linux can stand still for ever while it opens one, because two of
/// its threads wait for each other. It did so 28 times in 16,500 on a busy computer, and a new one opened every film.
#[derive(Default)]
struct Opening {
    from: Option<MediaStream>,
    since: Option<f64>,
    again: u8,
}

impl Opening {
    /// Whether to start another player. After the second one it is the file, and the player says so by itself.
    fn stuck(&mut self, opens: bool, clock: f64) -> bool {
        if !opens {
            self.since = None;
            return false;
        }
        let stuck = clock - *self.since.get_or_insert(clock) >= 5.0 && self.again < 2;
        if stuck { (self.since, self.again) = (Some(clock), self.again + 1) }
        stuck
    }
}

fn player(from: MediaStream, film: bool) -> Player {
    if !film { return Player::audio_stream(from) }
    let p = Player::stream(from);
    p.set_muted(false);
    p
}

enum What {
    Reading,
    Shown(Shown),
    Pages(Pages),
    /// Sound, or film when it is said so.
    Plays(Player, bool),
    Not(Why),
}

enum Why {
    Not(Not),
    /// It isn't on this device.
    Away,
    /// Whatever plays things here can't play this.
    Silent,
}

const HEAD: f32 = 56.0;
const ZOOMS: [f32; 8] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0];
const BODY: &str = "see-body";

pub fn open(s: &mut App, name: String, att: Att, tx: &mut Tx) {
    let (tell, coming) = channel();
    let (fetch, wake) = (s.saver.fetch(att.file), s.saver.waker());
    std::thread::spawn(move || {
        let end = att.end;
        let _ = tell.send(match fetch(usize::MAX) {
            Ok(bytes) => read::read(end.as_str(), bytes).map_err(Why::Not),
            Err(e) if e.0 == crate::store::MISSING => Err(Why::Away),
            Err(_) => Err(Why::Not(Not::Damaged)),
        });
        if let Some(w) = wake { w() }
    });
    over::open(s, Over::File(Box::new(See { name, att, coming: Some(coming), what: What::Reading, zoom: 1.0, sheet: 0, version: Cell::new(0), opening: Opening::default() })), None, tx);
    tx.focus_when_shown(BODY, false);
}

/// For pictures of the app: a file that is read at once.
pub fn show(s: &mut App, name: &str, bytes: Vec<u8>) {
    let (Kind::File(att), name) = (files::block(name, bytes.clone()).0.kind, name.rsplit_once('.').map_or(name, |n| n.0)) else { return };
    let (tell, coming) = channel();
    let _ = tell.send(read::read(att.end.as_str(), bytes.into()).map_err(Why::Not));
    s.over = Some(Over::File(Box::new(See { name: name.into(), att, coming: Some(coming), what: What::Reading, zoom: 1.0, sheet: 0, version: Cell::new(0), opening: Opening::default() })));
}

/// And for tests: pages that come from somewhere else than a file.
pub fn show_paper(s: &mut App, name: &str, paper: Box<dyn pages::Paper>) {
    show(s, name, Vec::new());
    let wake = s.saver.waker();
    if let Some(w) = of_mut(s) { (w.coming, w.what, w.att.size) = (None, What::Pages(Pages::new(paper, wake)), 2_430_000) }
}

fn of(s: &App) -> Option<&See> {
    if let Some(Over::File(w)) = &s.over { Some(w) } else { None }
}

fn of_mut(s: &mut App) -> Option<&mut See> {
    if let Some(Over::File(w)) = &mut s.over { Some(w) } else { None }
}

pub fn poll(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    let wake = s.saver.waker();
    let Some(w) = of_mut(s) else { return false };
    let mut new = false;
    if let Some(r) = &w.coming {
        let got = match r.try_recv() {
            Ok(x) => x,
            Err(TryRecvError::Empty) => return false,
            // It stopped in the middle, so something in the file is not as it should be.
            Err(TryRecvError::Disconnected) => Err(Why::Not(Not::Damaged)),
        };
        (w.coming, new) = (None, true);
        let end = w.att.end.as_str().to_ascii_lowercase();
        let stream = |b| MediaStream::from_bytes(b, mime(&end), end.as_str());
        w.what = match got {
            Ok(Shown::Paper(p)) => What::Pages(Pages::new(p, wake)),
            Ok(x @ (Shown::Sound(_) | Shown::Film(_))) => {
                let film = matches!(x, Shown::Film(_));
                let (Shown::Sound(b) | Shown::Film(b)) = x else { return true };
                let from = stream(b);
                w.opening = Opening { from: Some(from.clone()), ..Opening::default() };
                What::Plays(player(from, film), film)
            }
            Ok(x) => What::Shown(x),
            Err(e) => What::Not(e),
        };
    }
    match &w.what {
        What::Pages(p) => new | p.poll(),
        What::Plays(p, film) => {
            // Sound opens when somebody plays it, a film at once.
            let (film, on) = (*film, p.is_playing());
            if w.opening.stuck(p.state() == PlayerState::Loading && (film || on), clock) && let Some(from) = w.opening.from.clone() {
                let p = player(from, film);
                if on { p.play() }
                w.what = What::Plays(p, film);
                tx.wake_at(clock + 0.1);
                return true;
            }
            match p.state() {
                PlayerState::Failed(_) => {
                    w.what = What::Not(Why::Silent);
                    return true;
                }
                PlayerState::Loading => tx.wake_at(clock + 0.1),
                PlayerState::Playing => tx.wake_at(clock + 0.2),
                _ => {}
            }
            true
        }
        _ => new,
    }
}

/// Nothing is still being read.
pub fn ready(s: &App) -> bool {
    of(s).is_none_or(|w| w.coming.is_none() && match &w.what {
        What::Pages(p) => p.ready(),
        What::Plays(p, _) => p.state() != PlayerState::Loading,
        _ => true,
    })
}

fn mime(end: &str) -> &'static str {
    match end {
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "wav" => "audio/wav",
        "aif" | "aiff" => "audio/aiff",
        "flac" => "audio/flac",
        "caf" => "audio/x-caf",
        _ => "audio/ogg",
    }
}

// What can be done.

fn zoom(s: &mut App, by: i32) {
    let Some(w) = of_mut(s).filter(|w| zooms(w)) else { return };
    let i = ZOOMS.iter().position(|z| *z >= w.zoom).unwrap_or(2) as i32;
    w.zoom = if by == 0 { 1.0 } else { ZOOMS[(i + by).clamp(0, ZOOMS.len() as i32 - 1) as usize] };
}

fn zooms(w: &See) -> bool {
    matches!(&w.what, What::Pages(_) | What::Shown(Shown::Picture(..) | Shown::First(..)))
}

fn play(s: &mut App) {
    let Some(What::Plays(p, _)) = of(s).map(|w| &w.what) else { return };
    if p.state() == PlayerState::Playing { p.pause() } else { p.play() }
}

fn skip(s: &mut App, by: f64) {
    let Some(What::Plays(p, _)) = of(s).map(|w| &w.what) else { return };
    p.seek((p.time() + by).clamp(0.0, p.duration().unwrap_or(0.0)));
}

fn turn_to(s: &mut App, i: usize, tx: &mut Tx) {
    let Some(w) = of_mut(s) else { return };
    (w.sheet, w.version) = (i, Cell::new(w.version.get() + 1));
    tx.scroll_to_instant(BODY, 0.0, 0.0);
}

fn elsewhere(s: &mut App, tx: &mut Tx) {
    if let Some((n, a)) = of(s).map(|w| (w.name.clone(), w.att)) { files::outside(s, n, a, tx) }
}

fn save(s: &mut App, tx: &mut Tx) {
    if let Some(w) = of(s) { files::save_as(w.name.clone(), w.att, tx) }
}

fn on_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let plays = matches!(of(s).map(|w| &w.what), Some(What::Plays(..)));
    match &ev.key {
        _ if ev.is_command('o') => elsewhere(s, tx),
        _ if ev.is_command('s') => save(s, tx),
        _ if ev.is_command('=') || ev.is_command('+') => zoom(s, 1),
        _ if ev.is_command('-') => zoom(s, -1),
        _ if ev.is_command('0') => zoom(s, 0),
        Key::Text(c) if plays && c == " " => play(s),
        Key::Left if plays => skip(s, -5.0),
        Key::Right if plays => skip(s, 5.0),
        _ => return false,
    }
    true
}

// Showing.

pub fn view(s: &App, w: &See, t: Theme, win: (f32, f32)) -> El {
    let most = match &w.what {
        What::Shown(Shown::Sheets(_)) => 1400.0,
        What::Shown(Shown::Picture(..)) | What::Plays(_, true) => 1240.0,
        _ => 980.0,
    };
    ui::whole(s, t, win, most, &w.name, |(iw, ih)| {
        let size = (iw, ih - HEAD);
        let page = match &w.what {
            // It is nearly always there before anybody could read this.
            What::Reading => col().center().child(text("Opening\u{2026}").font(theme::UI).color(t.soft)),
            What::Pages(p) => papers(t, w, p, size),
            What::Plays(p, film) => plays(t, w, p, *film, size),
            What::Not(why) => not(s, t, w, why),
            What::Shown(x) => match x {
                Shown::Words(all, _) => words(s, t, all.len(), size),
                Shown::Sheets(all) => sheets(t, w, all, size),
                Shown::Lines(l) => lines(t, l, size),
                Shown::Picture(id, b, own) => picture(s, t, w, (*id, b, *own), size, None),
                Shown::First(id, b, own) => picture(s, t, w, (*id, b, *own), size, Some("This is the first page. Open it in another app for all of it")),
                Shown::Packed(all) => packed(t, all),
                Shown::Paper(_) | Shown::Sound(_) | Shown::Film(_) => el(),
            },
        };
        let page = page.key(BODY).w_full().h(size.1).focusable(true);
        col().on_key(on_key).child(head(t, w)).child(page).children(zooms(w).then(|| zoomer(t, w, (iw, ih))))
    })
}

fn head(t: Theme, w: &See) -> El {
    let end = w.att.end.as_str();
    let kind = if end.is_empty() { "File".into() } else { end.to_uppercase() };
    let more = match &w.what {
        What::Pages(p) if p.count > 1 => format!(", {} pages", p.count),
        What::Shown(Shown::Packed(all)) => format!(", {} file{}", all.len(), if all.len() == 1 { "" } else { "s" }),
        _ => String::new(),
    };
    let close = list::tool("window-close", &icons::X, "Close", t).on_press(over::close);
    let name = col().grow(1.0).min_w(0.0).gap(1.0).child(text(w.name.clone()).font(theme::UI_STRONG).color(t.ink).w_full().truncate())
        .child(text(format!("{kind}, {}{more}", files::size(w.att.size))).font(theme::UI_SMALL).color(t.soft).w_full().truncate());
    row().w_full().h(HEAD).pl(if t.phone { 18.0 } else { 20.0 }).pr(if t.phone { 6.0 } else { 14.0 }).gap(if t.phone { 0.0 } else { 4.0 }).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.hair).child(name)
        .child(list::tool("see-save", &icons::DOWNLOAD, "Save a copy", t).on_press(save))
        .children((!files::runs(w.att)).then(|| list::tool("see-elsewhere", &icons::OUTSIDE, "Open in another app", t).on_press(elsewhere)))
        .child(close)
}

fn not(s: &App, t: Theme, w: &See, why: &Why) -> El {
    let says = match why {
        Why::Not(n) => n.says(),
        Why::Away if w.att.stays() => "Files over 100 MB stay on the device where they were added",
        Why::Away => s.not_here(false),
        Why::Silent => "This recording can\u{2019}t be played here",
    };
    let away = matches!(why, Why::Away);
    let can = !files::runs(w.att) && !away;
    col().center().gap(18.0).px(28.0).child(icon(&icons::FILE, 34.0).color(t.soft))
        .child(text(says).font(theme::UI_LEAD).color(t.ink).max_w(420.0).wrap().align(rune::Align::Center))
        .children((!away).then(|| row().gap(8.0).children(can.then(|| ui::primary(t, "see-open", "Open in another app").on_press(elsewhere)))
            .child(ui::outline(t, "see-copy", "Save a copy").on_press(save))))
}

fn scroll(body: El) -> El {
    col().scroll(rune::ScrollSpec { stick_bottom: false }).child(body)
}

/// Rows that are only made when they are on screen.
fn rows(n: usize, h: f32, version: u64, row: impl Fn(&App, usize) -> El + 'static) -> El {
    col().growth(GrowthSpec { spring: Spring::NONE, ..GrowthSpec::default() })
        .virtual_rows(n, h, |_: &App, i| format!("see{i}").into(), move |s: &App, i| row(s, i)).virtual_rows_version(version)
}

fn zoomer(t: Theme, w: &See, size: (f32, f32)) -> El {
    let (h, b) = if t.phone { (46.0, 44.0) } else { (36.0, 32.0) };
    let wide = b * 2.0 + 62.0;
    let one = |key: &'static str, i: &'static rune::Icon, name: &'static str, by: i32, can: bool| el().key(key).size(b, h - 6.0).radius(h / 2.0).center().hover_fill(t.wash).press_fill(t.chosen)
        .role("button").label(name).help(name).focusable(true).focus_ring(2.0, 0.0, t.ink).disabled(!can).on_press(move |s: &mut App| zoom(s, by))
        .child(icon(i, 17.0).color(if can { t.ink } else { t.soft.alpha(0.5) }));
    row().key("see-zoom").absolute(((size.0 - wide) / 2.0).floor(), size.1 - h - 16.0).w(wide).h(h).px(3.0).radius(h / 2.0).items_center().fill(t.lift).border(1.0, t.line)
        .shadow(3.0, 10.0, rune::Color::BLACK.alpha(if t.dark { 0.4 } else { 0.1 })).role("toolbar").label("Size")
        .child(one("see-less", &icons::LESS, "Smaller", -1, w.zoom > ZOOMS[0]))
        .child(row().key("see-fit").grow(1.0).h_full().center().role("button").label("Fit").help("Fit").on_press(|s: &mut App| zoom(s, 0)).child(text(format!("{:.0}%", w.zoom * 100.0)).font(theme::UI_SMALL).color(t.ink)))
        .child(one("see-more", &icons::PLUS, "Larger", 1, w.zoom < ZOOMS[7]))
}

fn papers(t: Theme, w: &See, p: &Pages, size: (f32, f32)) -> El {
    p.turn();
    let pad = if t.phone { 10.0 } else { 28.0 };
    let one = (size.0 - 2.0 * pad).min(860.0) * w.zoom;
    let wide = (one + 2.0 * pad).max(size.0);
    let version = p.version.get() ^ (u64::from(w.zoom.to_bits()) << 24) ^ (size.0.to_bits() as u64);
    let body = rows(p.count, one * p.shape(0) + 14.0, version, move |s, i| {
        let Some(What::Pages(p)) = of(s).map(|w| &w.what) else { return el() };
        let h = (one * p.shape(i)).max(1.0);
        let page = el().w(one).h(h).fill(rune::Color::WHITE).border(1.0, t.hair).role("img").label(format!("Page {}", i + 1));
        let page = match p.get(i, one.max(h)) {
            Ok(Some(x)) => pictures::dim(page.pixels_fit(&x, SurfaceFit::Fill), t, one, h, 0.0),
            Ok(None) => page,
            Err(()) => page.center().child(text("This page can\u{2019}t be shown").font(theme::UI).color(rune::Color::BLACK.alpha(0.6))),
        };
        row().w(wide).h(h + 14.0).justify_center().child(page)
    });
    scroll(body.w(wide).pt(if t.phone { 10.0 } else { 20.0 }).pb(56.0)).scroll_xy().fill(t.bg)
}

fn picture(s: &App, t: Theme, w: &See, (id, bytes, own): (u64, &Arc<[u8]>, [f32; 2]), size: (f32, f32), says: Option<&'static str>) -> El {
    let pad = if t.phone { 0.0 } else { 24.0 };
    let low = if says.is_some() { 40.0 } else { 0.0 };
    let k = ((size.0 - 2.0 * pad) / own[0].max(1.0)).min((size.1 - 2.0 * pad - low) / own[1].max(1.0)).min(1.0) * w.zoom;
    let (pw, ph) = ((own[0] * k).max(1.0), (own[1] * k).max(1.0));
    let bytes = bytes.clone();
    let shown = pictures::image_by(s, id, pw.max(ph), move || move |_| Ok(bytes));
    let pic = el().w(pw).h(ph).role("img").label(w.name.clone());
    let pic = match shown {
        Some(i) if i.error().is_some() => pic.center().child(text("This picture can\u{2019}t be shown").font(theme::UI).color(t.soft)),
        Some(i) => pic.pixels_fit(i.pixels(), SurfaceFit::Fill),
        None => pic,
    };
    scroll(col().w((pw + 2.0 * pad).max(size.0)).h((ph + 2.0 * pad + low).max(size.1)).center().gap(14.0).children(says.map(|x| text(x).font(theme::UI).color(t.soft).max_w(size.0 - 40.0).align(rune::Align::Center).wrap())).child(pic)).scroll_xy().fill(t.bg)
}

/// Blocks as they look in a note, but nobody can write in them.
fn words(s: &App, t: Theme, n: usize, size: (f32, f32)) -> El {
    if n == 0 {
        return empty(t);
    }
    let pad = if t.phone { 20.0 } else { 36.0 };
    let wide = (size.0 - 2.0 * pad).min(t.page_w());
    let _ = s;
    let body = rows(n, 60.0, u64::from(size.0.to_bits()), move |s, i| {
        let Some(What::Shown(Shown::Words(all, pics))) = of(s).map(|w| &w.what) else { return el() };
        let Some(p) = all.get(i) else { return el() };
        let above = i.checked_sub(1).map_or(0.0, |a| t.gap(all[a].kind(), p.kind()));
        row().w_full().pt(above).justify_center().child(piece(s, t, p, wide, pics))
    });
    scroll(body.w_full().selection_group(true).pt(if t.phone { 20.0 } else { 36.0 }).pb(80.0))
}

/// A few of them at once, as part of something else.
pub fn still(s: &App, t: Theme, shown: &Shown, wide: f32) -> El {
    let Shown::Words(all, pics) = shown else { return el() };
    let wide = wide.min(t.page_w());
    col().w_full().children(all.iter().take(400).enumerate().map(|(i, p)| {
        let above = i.checked_sub(1).map_or(0.0, |a| t.gap(all[a].kind(), p.kind()));
        el().w_full().pt(above).child(piece(s, t, p, wide, pics))
    }).collect::<Vec<_>>())
}

fn piece(s: &App, t: Theme, p: &Piece, wide: f32, pics: &office::Pics) -> El {
    match p {
        Piece::Block(d, n) => block(s, t, d, *n, wide, pics),
        Piece::Row(cells, head) => cells.iter().fold(row().w(wide).items_stretch().border_sides([if *head { 1.0 } else { 0.0 }, 0.0, 1.0, 0.0], t.hair), |r, d| {
            r.child(el().grow(1.0).flex_basis(0.0).min_w(0.0).py(9.0).pr(12.0).child(said(t, d, *head)))
        }),
    }
}

fn block(s: &App, t: Theme, d: &Data, n: usize, wide: f32, pics: &office::Pics) -> El {
    let st = t.words(d.kind);
    let line = t.body().line_height;
    let step = d.kind.level().unwrap_or(0) as f32 * t.indent();
    let before = |e: El| row().w(wide).pl(step).items_start().child(el().w(t.indent()).h(line).child(e)).child(said(t, d, false).grow(1.0).min_w(0.0));
    match d.kind {
        Kind::Bullet(_) => before(el().absolute(t.indent() - 15.0, line / 2.0 - 2.5).size(5.5, 5.5).radius(2.75).fill(t.soft)),
        Kind::Number(_) => {
            let more = n.max(1).ilog10() as f32 * t.writing() * 0.6;
            before(row().w(t.indent() + more).ml(-more).h(line).justify_end().pr(t.writing() * 0.36).child(text(format!("{n}.")).font(t.body()).color(t.soft)))
        }
        Kind::Todo { done, .. } => before(el().absolute(0.0, t.box_top()).size(16.0, 16.0).radius(5.0).border(1.5, t.soft.alpha(0.75)).fill(if done { t.soft } else { rune::Color::TRANSPARENT })),
        Kind::Quote => col().w(wide).pl(t.quote_pad()).child(said(t, d, true)),
        Kind::Code => col().w(wide).px(18.0).py(16.0).radius(8.0).fill(t.wash).child(said(t, d, false)),
        Kind::Rule => row().w(wide).h(line).center().gap(12.0).children((0..3).map(|_| el().size(4.0, 4.0).radius(2.0).fill(t.soft))),
        Kind::Picture(p) => {
            let w = wide.min(p.w as f32);
            let h = (w * p.h as f32 / p.w.max(1) as f32).max(1.0);
            let pic = el().w(w).h(h).radius(6.0).fill(t.wash).role("img").label("Picture");
            let bytes = pics.get(&p.file).cloned();
            let shown = bytes.and_then(|b| pictures::image_by(s, p.file, w.max(h), move || move |_| Ok(b)));
            row().w(wide).justify_center().child(match shown {
                Some(i) if i.error().is_none() => pictures::dim(pic.pixels(i.pixels()), t, w, h, 6.0),
                _ => pic,
            })
        }
        _ => el().w(wide).child(text_of(t, d, st, t.ink)),
    }
}

fn said(t: Theme, d: &Data, quiet: bool) -> El {
    text_of(t, d, t.words(d.kind), if quiet { t.soft } else { t.ink })
}

fn text_of(t: Theme, d: &Data, st: rune::TextStyle, ink: rune::Color) -> El {
    let mut e = text(d.text.clone()).font(st).color(ink).w_full().wrap().selectable(true).selection_color(t.selection);
    // Marks lie over each other, and spans may not.
    let mut cuts: Vec<usize> = d.marks.iter().flat_map(|m| [m.start, m.end]).collect();
    cuts.sort_unstable();
    cuts.dedup();
    let mut spans = Vec::new();
    for c in cuts.windows(2) {
        let on = || d.marks.iter().filter(|m| m.start <= c[0] && m.end >= c[1]).map(|m| &m.mark);
        let mut sp = Span::new(c[0], c[1]);
        for m in on() {
            match m {
                Mark::Bold => sp = sp.bold(),
                Mark::Italic => sp = sp.italic(),
                Mark::Underline | Mark::Link(_) => sp.underline = Some(ink.alpha(0.5)),
                Mark::Code => sp = sp.mono().size(st.size * 0.86).bg(t.wash, 2.0),
                Mark::Color(_) => sp = sp.bg(t.mark, 1.0),
                _ => {}
            }
        }
        spans.push(sp);
    }
    for m in &d.marks {
        match &m.mark {
            Mark::Strike => e = e.strike(m.start, m.end, None),
            Mark::Link(to) => e = e.link(Link::new(m.start..m.end, to.to_string()).help(to.to_string())),
            _ => {}
        }
    }
    e.spans(spans).on_link(|s: &mut App, to, tx| {
        if tx.open_url(to).is_err() { s.say("That link could not be opened", None, tx) }
    })
}

fn empty(t: Theme) -> El {
    col().center().child(text("There is nothing in this file").font(theme::UI).color(t.soft))
}

fn lines(t: Theme, l: &read::Lines, size: (f32, f32)) -> El {
    if l.text.trim().is_empty() {
        return empty(t);
    }
    let st = if l.numbers.is_some() { theme::UI_CODE } else { t.body() };
    let last = l.numbers.as_ref().map(|n| n.iter().max().copied().unwrap_or(1));
    let side = last.map_or(0.0, |n| (n.max(10).ilog10() + 1) as f32 * 8.2 + 18.0);
    let pad = if t.phone { 14.0 } else if last.is_some() { 20.0 } else { 36.0 };
    let wide = if last.is_some() { size.0 - 2.0 * pad } else { (size.0 - 2.0 * pad).min(t.page_w()) };
    let h = st.line_height;
    let body = rows(l.at.len(), h, u64::from(size.0.to_bits()), move |s, i| {
        let Some(What::Shown(Shown::Lines(l))) = of(s).map(|w| &w.what) else { return el() };
        let Some(r) = l.at.get(i).cloned() else { return el() };
        let from = l.parts.partition_point(|p| p.0.end <= r.start);
        let spans: Vec<Span> = l.parts[from..].iter().take_while(|p| p.0.start < r.end)
            .map(|(p, k)| Span::new(p.start.max(r.start) - r.start, p.end.min(r.end) - r.start).color(paint(t, *k))).collect();
        let words = text(l.text[r].to_owned()).font(st).color(t.ink).spans(spans).selectable(true).selection_color(t.selection).grow(1.0).min_w(0.0);
        let words = if l.numbers.is_some() { words.wrap_anywhere() } else { words.wrap() };
        let n = l.numbers.as_ref().map(|n| row().w(side).h(h).pr(18.0).justify_end().children((n[i] > 0).then(|| text(n[i].to_string()).font(st).color(t.soft))));
        row().w_full().min_h(h).justify_center().child(row().w(wide).items_start().children(n).child(words))
    });
    scroll(body.w_full().selection_group(true).pt(if last.is_some() { 14.0 } else { 32.0 }).pb(60.0))
}

fn paint(t: Theme, p: Part) -> rune::Color {
    match p {
        Part::Comment => t.soft,
        Part::Text => t.green,
        Part::Number => t.yellow,
        Part::Word => t.violet,
        Part::Name => t.blue,
    }
}

/// What the columns are called: A to Z, AA, AB and so on.
fn letters(mut i: usize) -> String {
    let mut out = String::new();
    loop {
        out.insert(0, (b'A' + (i % 26) as u8) as char);
        if i < 26 {
            return out;
        }
        i = i / 26 - 1;
    }
}

/// How wide each column has to be for what is in its first rows.
fn widths(sh: &Sheet) -> Vec<f32> {
    let n = sh.rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = vec![64.0_f32; n];
    for r in sh.rows.iter().take(300) {
        for (w, c) in out.iter_mut().zip(r) {
            *w = w.max(c.lines().map(|l| l.chars().count()).max().unwrap_or(0) as f32 * 7.4 + 24.0).min(320.0);
        }
    }
    out
}

fn sheets(t: Theme, w: &See, all: &[Sheet], size: (f32, f32)) -> El {
    let at = w.sheet.min(all.len().saturating_sub(1));
    let Some(sh) = all.get(at) else { return empty(t) };
    let tabs = (all.len() > 1).then(|| {
        row().key("see-tabs").w_full().h(t.tall(40.0)).border_sides([0.0, 0.0, 1.0, 0.0], t.hair).scroll_x().child(row().h_full().px(12.0).gap(2.0).items_center().role("tablist")
            .children(all.iter().enumerate().map(|(i, x)| {
                row().key(format!("see-sheet{i}")).h(t.tall(28.0)).px(11.0).radius(7.0).center().fill(if i == at { t.chosen } else { rune::Color::TRANSPARENT }).hover_fill(if i == at { t.chosen } else { t.wash })
                    .role("tab").a11y_selected(i == at).label(x.name.clone()).focusable(true).focus_ring(2.0, 0.0, t.ink)
                    .on_press(move |s: &mut App, tx: &mut Tx| turn_to(s, i, tx))
                    .child(text(x.name.clone()).font(if i == at { theme::UI_ON } else { theme::UI }).color(if i == at { t.ink } else { t.soft }))
            })))
    });
    let h = size.1 - if tabs.is_some() { t.tall(40.0) } else { 0.0 } - if sh.more { 34.0 } else { 0.0 };
    let more = sh.more.then(|| row().w_full().h(34.0).px(20.0).items_center().border_sides([1.0, 0.0, 0.0, 0.0], t.hair)
        .child(text("Only the first 100,000 rows and 200 columns are shown").font(theme::UI_SMALL).color(t.soft)));
    let grid = if sh.rows.is_empty() { empty(t).w_full().h(h) } else { grid(t, w, at, sh, size.0).h(h) };
    col().children(tabs).child(grid).children(more)
}

fn grid(t: Theme, w: &See, at: usize, sh: &Sheet, wide: f32) -> El {
    const ROW: f32 = 30.0;
    let all: std::rc::Rc<[f32]> = widths(sh).into();
    let side = (sh.rows.len().max(10).ilog10() + 1) as f32 * 8.0 + 22.0;
    let full = (side + all.iter().sum::<f32>()).max(wide);
    let corner = move |e: El| e.h_full().border_sides([0.0, 1.0, 0.0, 0.0], t.hair).center();
    let head = all.iter().enumerate().fold(row().w(full).h(26.0).sticky_top(0.0).fill(t.lift).border_sides([0.0, 0.0, 1.0, 0.0], t.line).child(corner(row().w(side))), |r, (i, w)| {
        r.child(corner(row().w(*w)).child(text(letters(i)).font(theme::UI_SMALL).color(t.soft)))
    });
    let body = rows(sh.rows.len(), ROW, w.version.get(), move |s, i| {
        let Some(What::Shown(Shown::Sheets(sheets))) = of(s).map(|w| &w.what) else { return el() };
        let Some(cells) = sheets.get(at).and_then(|x| x.rows.get(i)) else { return el() };
        let first = corner(row().w(side)).child(text((i + 1).to_string()).font(theme::UI_SMALL).color(t.soft));
        let mut r = row().w(full).h(ROW).border_sides([0.0, 0.0, 1.0, 0.0], t.hair).child(first);
        for (k, w) in all.iter().enumerate() {
            let c = cells.get(k).map_or("", String::as_str);
            let mut cell = row().w(*w).h_full().px(9.0).items_center().border_sides([0.0, 1.0, 0.0, 0.0], t.hair);
            if !c.is_empty() {
                let numeric = c.strip_prefix('-').unwrap_or(c).bytes().all(|b| b.is_ascii_digit() || b" .,+%".contains(&b));
                let one = c.lines().next().unwrap_or_default();
                if numeric { cell = cell.justify_end() }
                // What doesn't fit is said when somebody points at it.
                if one.len() < c.len() || one.chars().count() as f32 * 7.4 + 24.0 > *w { cell = cell.help(c.chars().take(600).collect::<String>()) }
                cell = cell.child(text(one.to_owned()).font(theme::UI).color(t.ink).min_w(0.0).truncate().selectable(true).selection_color(t.selection));
            }
            r = r.child(cell);
        }
        r
    });
    scroll(col().w(full).selection_group(true).child(head).child(body.w(full)).pb(24.0)).scroll_xy().w_full()
}

fn packed(t: Theme, all: &[(String, u64)]) -> El {
    if all.is_empty() {
        return empty(t);
    }
    let body = rows(all.len(), t.tall(38.0), 0, move |s, i| {
        let Some(What::Shown(Shown::Packed(all))) = of(s).map(|w| &w.what) else { return el() };
        let Some((name, size)) = all.get(i) else { return el() };
        let (dir, last) = name.rsplit_once('/').map_or(("", name.as_str()), |(d, l)| (d, l));
        row().w_full().h(t.tall(38.0)).px(20.0).gap(12.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.hair)
            .child(icon(&icons::FILE, 16.0).color(t.soft))
            .child(row().grow(1.0).min_w(0.0).gap(10.0).child(text(last.to_owned()).font(theme::UI).color(t.ink).min_w(0.0).truncate().selectable(true).selection_color(t.selection))
                .children((!dir.is_empty()).then(|| text(dir.to_owned()).font(theme::UI_SMALL).color(t.soft).min_w(0.0).truncate())))
            .child(text(files::size(*size)).font(theme::UI_SMALL).color(t.soft))
    });
    scroll(body.w_full().pb(30.0))
}

fn minutes(x: f64) -> String {
    let n = x.max(0.0) as u64;
    if n >= 3600 { format!("{}:{:02}:{:02}", n / 3600, n / 60 % 60, n % 60) } else { format!("{}:{:02}", n / 60, n % 60) }
}

fn plays(t: Theme, w: &See, p: &Player, film: bool, size: (f32, f32)) -> El {
    let (now, all) = (p.time(), p.duration().unwrap_or(0.0));
    let on = p.state() == PlayerState::Playing;
    let wide = (size.0 - 40.0).min(if film { 1000.0 } else { 560.0 });
    let line = (wide - 44.0 - 2.0 * 54.0 - 3.0 * 10.0).max(40.0);
    let part = if all > 0.0 { (now / all).clamp(0.0, 1.0) as f32 } else { 0.0 };
    let button = el().key("see-play").size(44.0, 44.0).radius(22.0).center().fill(t.ink).hover_fill(t.ink.alpha(0.85)).role("button").label(if on { "Pause" } else { "Play" })
        .focusable(true).focus_ring(2.0, 2.0, t.ink).on_press(play).child(icon(if on { &icons::PAUSE } else { &icons::PLAY }, 19.0).color(t.paper));
    let knob = 14.0;
    let slider = el().key("see-time").w(line).h(44.0).cursor(rune::Cursor::Pointer).role("slider").label("Time").a11y_value(minutes(now))
        .on_drag(move |s: &mut App, d: &mut Drag, _: &mut Tx| {
            let part = f64::from(((d.x - knob / 2.0) / (d.w - knob)).clamp(0.0, 1.0));
            if let Some(What::Plays(p, _)) = of(s).map(|w| &w.what) { p.seek(part * p.duration().unwrap_or(0.0)) }
        })
        .child(el().absolute(0.0, 20.5).w(line).h(3.0).radius(1.5).fill(t.line))
        .child(el().absolute(0.0, 20.5).w((line - knob) * part + knob / 2.0).h(3.0).radius(1.5).fill(t.ink))
        .child(el().absolute((line - knob) * part, 15.0).size(knob, knob).radius(knob / 2.0).fill(t.ink));
    let clock = |x: f64| row().w(54.0).justify_center().child(text(minutes(x)).font(theme::UI_SMALL).color(t.soft));
    let bar = row().w(wide).h(56.0).gap(10.0).items_center().child(button).child(clock(now)).child(slider).child(clock(all.round()));
    if !film {
        return col().center().gap(26.0).child(el().size(116.0, 116.0).radius(26.0).fill(t.wash).center().child(icon(&icons::SOUND, 46.0).color(t.soft)))
            .child(text(w.name.clone()).font(theme::UI_PART).color(t.ink).max_w(wide).truncate()).child(bar);
    }
    let (vw, vh) = p.natural_size().map_or((16.0, 9.0), |(w, h)| (w.max(1) as f32, h.max(1) as f32));
    let k = ((size.0 - if t.phone { 0.0 } else { 40.0 }) / vw).min((size.1 - 96.0) / vh);
    col().center().gap(12.0).child(el().key("see-film").label("Play or pause").w(vw * k).h(vh * k).radius(if t.phone { 0.0 } else { 8.0 }).fill(rune::Color::BLACK).video(p, SurfaceFit::Fit).on_press(play)).child(bar)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_are_called_as_in_a_sheet() {
        assert_eq!([0, 25, 26, 51, 701, 702].map(letters), ["A", "Z", "AA", "AZ", "ZZ", "AAA"]);
    }

    /// The player of Linux stood still while it opened a film, and we said that the film can't be played.
    #[test]
    fn a_player_that_stands_still_is_started_again() {
        let mut o = Opening::default();
        let at: Vec<i32> = (0..400).filter(|i| o.stuck(true, f64::from(*i) / 10.0)).collect();
        assert_eq!(at, [50, 100], "twice, five seconds apart");
        let mut o = Opening::default();
        assert!(!o.stuck(true, 0.0) && !o.stuck(false, 4.0) && !o.stuck(true, 6.0), "it opened, and what opens later has its own time");
    }

    #[test]
    fn time_is_short() {
        assert_eq!([minutes(0.4), minutes(65.0), minutes(3725.0)], ["0:00", "1:05", "1:02:05"]);
    }
}
