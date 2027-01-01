//! A dashboard in a note: a quiet line with its name and how old its numbers are, what somebody has to do before there
//! are any, and the tiles.

use rune::{Align as Side, Cursor, El, Key, KeyEvent, Tx, col, el, icon, row, text};

use super::board::{self, Ask, Of};
use super::feed::{self, Seen, Stand};
use super::web::Stop;
use super::window;
use crate::app::App;
use crate::doc::Block;
use crate::library::Undo;
use crate::list::tool;
use crate::menu::line;
use crate::pieces::draw::{self, Ears};
use crate::popup::{self, At, Menu, act};
use crate::theme::{self, Theme};
use crate::{carry, clip, editor, icons, pictures, ui, when};

const HEAD: f32 = 42.0;

/// A little under what it will measure, before it was drawn.
pub fn height(s: &App, t: Theme, b: &Block) -> f32 {
    match feed::plan_of(s, b.id, &b.edit.text).as_ref() {
        Ok(p) => {
            let w = pictures::column(s, t) - 26.0;
            let d = p.draw(w, &feed::data(s, s.open.as_ref().map_or(0, |h| h.id), b.id, p), s.dash.plain.contains(&b.id), when::today(s.offset));
            HEAD + 14.0 + d.body.iter().map(|r| draw::tall(r, w) + 10.0).sum::<f32>()
        }
        Err(_) => HEAD + 60.0,
    }
}

pub fn block(s: &App, t: Theme, i: usize, b: &Block) -> El {
    let (id, w) = (b.id, pictures::column(s, t) - 2.0);
    let (on, writes) = (s.picked == Some(id), !s.reads());
    let covered = s.doc.covered(i).is_some();
    let plan = feed::plan_of(s, id, &b.edit.text);
    let title = plan.as_ref().as_ref().map_or_else(|_| board::title(&b.edit.text), |p| if p.title.is_empty() { "Dashboard".into() } else { p.title.clone() });
    let note = s.open.as_ref().map_or(0, |h| h.id);
    let hold = col().key(pictures::key(id)).w_full().radius(12.0).clip_corners([12.0; 4]).fill(if covered { t.selection } else { t.paper }).border(if on { 2.0 } else { 1.0 }, if on { t.ink } else { t.line })
        .focusable(true).role("group").label(format!("Dashboard, {title}")).on_key(move |s: &mut App, ev, tx| on_key(s, id, ev, tx));
    let seen: Vec<Seen> = plan.as_ref().as_ref().map(|p| p.asks.iter().map(|a| feed::seen(s, note, id, a)).collect()).unwrap_or_default();
    let k = format!("dash-menu{id:x}");
    let open = matches!(&s.menu, Some(Menu::Dash { block, .. }) if *block == id);
    let head = row().key("dash-head").w_full().h(HEAD).pl(14.0).pr(6.0).gap(8.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.hair).cursor(Cursor::Pointer)
        .on_press(move |s: &mut App, tx: &mut Tx| pictures::pick(s, id, tx)).on_double_press(move |s: &mut App, tx: &mut Tx| if !s.reads() { window::edit(s, id, tx) })
        .on_secondary_press(move |s: &mut App, p, tx| if !s.aside() { popup::open(s, Menu::Dash { block: id, at: At::Point([p.x, p.y]) }, tx) })
        .child(icon(&icons::CHART, 16.0).color(t.soft))
        .child(text(title).font(theme::UI_STRONG).color(t.ink).grow(1.0).min_w(0.0).truncate())
        .children(if b.edit.text.contains(super::gallery::MADE_UP) { Some(text("Example numbers").font(theme::UI_SMALL).color(t.soft).shrink_by(0.0)) } else { age(s, t, &seen) })
        .children((!s.aside() && seen.iter().any(|x| x.stand != Stand::Allow) && plan.as_ref().as_ref().is_ok_and(|p| p.asks.iter().any(|a| a.of.url().is_some())))
            .then(|| tool(format!("dash-renew{id:x}"), &icons::RENEW, "Get new numbers", t).preserve_focus_on_press(true).opacity(if seen.iter().any(|x| x.busy) { 0.45 } else { 1.0 }).on_press(move |s: &mut App| feed::renew(s, id))))
        .children((!s.aside()).then(|| crate::list::lit(tool(k.clone(), &icons::MORE, "More for this dashboard", t).preserve_focus_on_press(true), open, t).on_press(move |s: &mut App, tx: &mut Tx| popup::open(s, Menu::Dash { block: id, at: At::Key(k.clone()) }, tx))));
    let body = col().w_full().px(12.0).py(12.0).gap(10.0).children(inside(s, t, note, id, &b.edit.text, w - 24.0, writes || !s.aside()));
    hold.child(if writes { carry::source(t, head, id) } else { head }).child(body)
}

/// What is in a dashboard can only be looked at, except for links.
#[derive(Clone)]
struct Leads {
    block: u64,
    name: String,
    /// Services it asks anyway, which learn nothing new from a link to them.
    from: Vec<String>,
}

fn known(p: &board::Shared) -> Vec<String> {
    let Ok(p) = p.as_ref() else { return Vec::new() };
    // With something of the notes in it, every link could carry that away.
    if p.asks.iter().any(|a| matches!(a.of, Of::Notes(_) | Of::Tasks(_) | Of::Table)) { return Vec::new() }
    p.asks.iter().filter_map(|a| a.of.url()).map(|u| board::host(u).to_owned()).collect()
}

impl Ears for Leads {
    fn pressed(&self, s: &mut App, what: &str, tx: &mut Tx) {
        if let Some(n) = what.strip_prefix("sandstone://note/").and_then(|n| u64::from_str_radix(n, 16).ok()) {
            return if s.note(n).is_some() { s.look_into(n, tx) } else { s.say("That note isn\u{2019}t here any more", None, tx) };
        }
        let known = self.from.iter().any(|h| crate::leave::belongs(board::host(what), h));
        crate::leave::go(s, &format!("dash {:x}", self.block), &self.name, what, known, tx);
    }

    fn field(&self, _: &App, _: Theme, _: &crate::pieces::Piece) -> El {
        el()
    }

    fn key(&self, key: &str) -> String {
        format!("d{:x}-{key}", self.block)
    }
}

/// Everything under the line at the top: also the look at it in the window where it is written.
pub fn inside(s: &App, t: Theme, note: u64, block: u64, source: &str, w: f32, acts: bool) -> Vec<El> {
    let plan = feed::plan_of(s, block, source);
    let ears = Leads { block, name: plan.as_ref().as_ref().map_or(String::new(), |p| if p.title.is_empty() { "a dashboard".into() } else { format!("the dashboard \u{201c}{}\u{201d}", p.title) }), from: known(&plan) };
    let p = match plan.as_ref() {
        Ok(p) => p,
        Err(e) => return vec![draw::view(s, t, &board::trouble(source, e), w, &ears)],
    };
    let seen: Vec<Seen> = p.asks.iter().map(|a| feed::seen(s, note, block, a)).collect();
    let mut out: Vec<El> = Vec::new();
    if acts {
        let all: Vec<(&Ask, &Seen)> = p.asks.iter().zip(&seen).collect();
        // One service is spoken of once, also when it is asked several things.
        out.extend(all.iter().enumerate().filter(|(i, x)| !all[..*i].iter().any(|y| alike(x, y))).filter_map(|(i, x)| {
            let with: Vec<&Ask> = all[i..].iter().filter(|y| alike(x, y)).map(|y| y.0).collect();
            strip(s, t, block, &with, x.1, w)
        }));
    }
    let outside = p.asks.iter().filter(|a| a.of.url().is_some()).count();
    let without = seen.iter().zip(&p.asks).filter(|(x, a)| a.of.url().is_some() && x.at.is_none()).count();
    // Nothing came yet, and there is nothing else to show: only what to do is on the page then.
    if outside > 0 && without == p.asks.len() && !seen.iter().any(|x| x.stand == Stand::Waits) {
        if out.is_empty() { out.push(text("There are no numbers yet.").font(theme::UI).color(t.soft)) }
        return out;
    }
    let d = p.draw(w, &feed::data(s, note, block, p), s.dash.plain.contains(&block), when::today(s.offset));
    let faint = without > 0 && seen.iter().any(|x| x.stand == Stand::Waits && x.at.is_none());
    if d.body.is_empty() && d.wrong.is_empty() { out.push(text("Nothing is drawn yet. Add a tile, such as number \"Sent\" { show sent }").font(theme::UI).color(t.soft).w_full().wrap()) }
    out.extend(d.body.iter().map(|x| { let e = draw::view(s, t, x, w, &ears).w_full(); if faint { e.opacity(0.5) } else { e } }));
    // A tile says itself what is wrong with it. What is around the tiles is said here.
    if let Some(e) = d.wrong.iter().find(|e| p.outer(e.at)) { out.push(draw::view(s, t, &board::trouble(source, e), w, &ears)) }
    out
}

fn age(s: &App, t: Theme, seen: &[Seen]) -> Option<El> {
    if seen.iter().any(|x| x.busy) && seen.iter().all(|x| x.at.is_none() || x.busy) { return Some(text("Getting numbers\u{2026}").font(theme::UI_SMALL).color(t.soft).shrink_by(0.0)) }
    let at = seen.iter().filter_map(|x| x.at).min()?;
    let now = when::now();
    let words = if now - at < 90 { "Just now".to_owned() } else if now - at < 3600 { format!("{} min ago", (now - at) / 60) } else { when::short(at, now, s.offset) };
    let bad = seen.iter().any(|x| matches!(x.stand, Stand::Stop(_)));
    let more = if seen.iter().any(|x| x.theirs) { "These numbers came from another device" } else { "When these numbers are from" };
    Some(row().gap(5.0).items_center().shrink_by(0.0).help(more).children(bad.then(|| el().size(7.0, 7.0).radius(3.5).fill(t.yellow).label("Not up to date"))).child(text(words).font(theme::UI_SMALL).color(t.soft)))
}

/// Two questions to one service that wait for the same thing, so that somebody answers once for both. What is sent somewhere, and
/// each tool, is still asked about by itself.
fn alike((a, x): &(&Ask, &Seen), (b, y): &(&Ask, &Seen)) -> bool {
    let (Some(one), Some(two)) = (a.of.url(), b.of.url()) else { return false };
    let reads = |a: &Ask| matches!(&a.of, Of::Web(w) if !w.post);
    board::host(one) == board::host(two) && one.starts_with("https:") == two.starts_with("https:") && a.account == b.account && x.stand == y.stand && x.at.is_some() == y.at.is_some() && (a.name == b.name || reads(a) && reads(b))
}

/// What somebody has to do, or has to know, before a place gives its numbers. `all` are the questions to it, one or more.
fn strip(s: &App, t: Theme, block: u64, all: &[&Ask], x: &Seen, w: f32) -> Option<El> {
    let a = *all.first()?;
    let names: Vec<String> = all.iter().map(|a| a.name.clone()).collect();
    let url = a.of.url()?;
    let host = board::host(url).to_owned();
    let name = a.name.clone();
    let key = |k: &str| format!("dash-{k}{block:x}-{name}");
    let signing = s.dash.signing.as_ref().is_some_and(|g| g.0 == url);
    let far = s.dash.far.as_ref().filter(|_| signing);
    let shared = block != feed::DRAFT && s.open.as_ref().is_some_and(|h| s.is_shared(h.id, h.space, h.folder));
    let (words, more, button): (String, String, Option<El>) = match &x.stand {
        Stand::Fine | Stand::Waits => return None,
        Stand::Allow => {
            let what = match &a.of {
                Of::Web(w) if w.post => format!("It sends something to {host} to get them, which may change something there."),
                Of::Mcp(m) => format!("It asks {host} with the tool {}.", m.name),
                Of::Web(_) if all.len() > 1 => {
                    let to = |a: &&Ask| a.of.url().and_then(|u| u.split_once("://")).map(|u| u.1.trim_start_matches(host.as_str()).chars().take(400).collect::<String>()).unwrap_or_default();
                    format!("It asks these addresses there, and nobody else.\n{}\n", all.iter().map(to).collect::<Vec<_>>().join("\n"))
                }
                Of::Web(w) => format!("It asks {}, and nobody else.", w.url.chars().take(400).collect::<String>()),
                _ => String::new(),
            };
            let n = names;
            let what = if let Some(w) = what.strip_suffix('\n') { format!("{w}\n") } else { format!("{what} ") };
            (if x.at.is_some() { format!("{} isn\u{2019}t connected on this device", a.label) } else { format!("Get {} from {host}?", if all.len() > 1 { "numbers".into() } else if a.label == super::run::human(&a.name) { "numbers".into() } else { format!("\u{201c}{}\u{201d}", a.label) }) },
                format!("{what}Your keys stay on this device.{}", if a.of.url().is_some() && shared { " Everybody in this shared note sees the numbers." } else { "" }), Some(ui::primary(t, key("allow"), if x.at.is_some() { "Connect" } else { "Allow" }).on_press(move |s: &mut App| n.iter().for_each(|n| feed::allow(s, block, n, false)))))
        }
        Stand::Stop(e) => {
            let n = a.name.clone();
            let b = match e {
                Stop::Key { had } => { let (h, acc) = (host.clone(), a.account.clone()); Some(ui::primary(t, key("key"), if *had { "Change key" } else { "Add key" }).on_press(move |s: &mut App, tx: &mut Tx| window::ask_key(s, &h, &acc, tx))) }
                Stop::SignIn => { let u = url.to_owned(); Some(if far.is_some() { ui::primary(t, key("sign"), "Go there") } else if signing { ui::outline(t, key("sign"), "Open again") } else { ui::primary(t, key("sign"), "Connect") }.on_press(move |s: &mut App, tx: &mut Tx| feed::connect(s, &u, tx))) }
                Stop::Changes(_) => Some(ui::outline(t, key("changes"), "Allow it").on_press(move |s: &mut App| feed::allow(s, block, &n, true))),
                Stop::Wrong(_) => Some(ui::outline(t, key("again"), "Try again").on_press(move |s: &mut App| names.iter().for_each(|n| feed::again(s, block, n)))),
                Stop::Busy(_) => None,
            };
            match far {
                Some(f) => (format!("{host} sends you to {f}"), format!("Only sign in there if you know that the two belong together. What you allow there goes to {host}."), b),
                None => (if signing { "Sign in with your browser, then come back".into() } else { a.label.clone() }, feed::words(e, &host), b),
            }
        }
    };
    let narrow = w < 420.0;
    let words = col().gap(2.0).min_w(0.0).child(text(words).font(theme::UI_ON).color(t.ink).w_full().wrap()).child(text(more).font(theme::UI_SMALL).color(t.soft).w_full().wrap());
    Some(if narrow {
        col().key(key("strip")).w_full().px(14.0).py(12.0).gap(10.0).radius(10.0).fill(t.wash).child(words.w_full()).children(button.map(|b| row().child(b)))
    } else {
        row().key(key("strip")).w_full().px(14.0).py(11.0).gap(14.0).items_center().radius(10.0).fill(t.wash).child(words.grow(1.0)).children(button.map(|b| el().shrink_by(0.0).child(b)))
    }.role("status"))
}

// What can be done with one.

fn on_key(s: &mut App, id: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.picked != Some(id) { return false }
    match (ev.edit_command(), &ev.key) {
        (Some('x'), _) | (None, Key::Backspace | Key::Delete) if s.reads() => {}
        (Some(c @ ('c' | 'x')), _) => {
            copy(s, id, tx);
            if c == 'x' { remove(s, id, tx) }
        }
        (None, Key::Backspace | Key::Delete) => remove(s, id, tx),
        _ if ev.is_command('o') && !s.reads() => window::edit(s, id, tx),
        (None, Key::Text(k)) if matches!(k.as_str(), "i" | "a" | "e") => if !s.reads() { window::edit(s, id, tx) },
        (None, Key::Text(k)) if matches!(k.as_str(), "x" | "d") && crate::vim::on(s) && !s.reads() => remove(s, id, tx),
        (None, Key::Text(k)) if k == "r" => feed::renew(s, id),
        _ => return pictures::on_key(s, id, ev, tx),
    }
    true
}

fn copy(s: &mut App, id: u64, tx: &mut Tx) {
    let Some(d) = s.doc.get(id).map(Block::data) else { return };
    tx.copy_rich(clip::content(&[d]));
    s.say("Dashboard copied. Paste it in any note", None, tx);
}

pub fn remove(s: &mut App, id: u64, tx: &mut Tx) {
    s.picked = None;
    s.doc.remove(id, tx.clock());
    editor::after(s, None, tx);
    s.say("Dashboard removed", Some(Undo::Words), tx);
}

pub fn menu(s: &App, t: Theme, id: u64) -> Option<(Side, El)> {
    s.doc.get(id)?;
    let writes = !s.reads();
    let plain = s.dash.plain.contains(&id);
    Some((Side::End, popup::list(t, "Dashboard").w(230.0)
        .children(writes.then(|| act("dash-edit", &icons::PEN, "Edit", t, move |s, tx| window::edit(s, id, tx))))
        .child(act("dash-plain", if plain { &icons::CHART } else { &icons::TABLE }, if plain { "Show charts" } else { "Show as numbers" }, t, move |s, _| if !s.dash.plain.remove(&id) { s.dash.plain.insert(id); }))
        .child(act("dash-copy", &icons::COPY, "Copy", t, move |s, tx| copy(s, id, tx)))
        .child(line(t))
        .child(act("dash-keys", &icons::KEY, "Keys and sign-ins", t, |s, tx| window::all_keys(s, tx)))
        .children(writes.then(|| line(t)))
        .children(writes.then(|| act("dash-remove", &icons::TRASH, "Remove", t, move |s, tx| remove(s, id, tx))))))
}
