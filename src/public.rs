//! A note that anybody with the link can read.
//!
//! The server doesn't know how notes are put together, so it is sent what the page shows: the words, how they look, and which pictures are
//! in between. It is sent again a few seconds after the server has a change that was made on this device. What isn't
//! part of the note itself, such as a board with the names of other notes, is left out.

use std::collections::{BTreeMap, HashMap};

use rune::{El, Mark, Tx, col, el, icon, row, text};
use rune_json::{Value, json};

use crate::app::App;
use crate::code::{self, Part};
use crate::doc::{Data, HIGHLIGHT, Kind};
use crate::pictures::Width;
use crate::store::Write;
use crate::sync::http::Fail;
use crate::sync::wire::Page;
use crate::theme::{self, Theme};
use crate::{icons, links, ui};

/// The setting with the notes whose page is behind, for when the app closes before it was sent.
const LATE: &str = "pages";
/// So long after a change its page is made, so that somebody who is writing sends it now and then and not all the time.
const AFTER: f64 = 3.0;
/// So long after sending one, changes of others are sent too. Two people who write at once may otherwise both send
/// a page without what the other one just wrote.
const TOGETHER: f64 = 30.0;

#[derive(Default)]
pub struct Public {
    /// The one that is being made public or taken back.
    busy: Option<u64>,
    /// The pages that are behind, and when to send them.
    late: BTreeMap<u64, f64>,
    sent: HashMap<u64, f64>,
    sending: Option<u64>,
    /// The ones from last time were read.
    read: bool,
}

/// The page of a note, when it has one.
pub fn of(s: &App, id: u64) -> Option<&Page> {
    s.me()?.spaces.iter().find_map(|x| x.pages.iter().find(|p| p.item == id))
}

/// Whether somebody chose that on a device. Our server says which notes have a page, and that alone sends it nothing.
fn chosen(s: &App, id: u64) -> bool { s.sync.held.public.contains(&id) }

/// What the server is to have of this note, for every device of everybody in the space.
fn choose(s: &mut App, id: u64, yes: bool) {
    let Some(space) = s.note(id).map(|h| h.space).and_then(|x| s.shared(x)).map(|x| x.id) else { return };
    if yes { s.sync.held.public.insert(id); } else { s.sync.held.public.remove(&id); }
    s.with_keys(move |db, _| crate::sync::keys::publish(db, space, id as i64, yes));
}

/// It went where only some can see it, so nothing of it is on the web any more. Our server takes its page away with that. True when it had one.
pub(crate) fn hide(s: &mut App, id: u64) -> bool {
    let had = of(s, id).is_some();
    if had || chosen(s, id) { choose(s, id, false) }
    s.public.late.remove(&id);
    had
}

/// A guest can't see that somebody chose it, so what they write goes on the page from a device of somebody in the space.
fn with_guests(s: &App, id: u64) -> bool { s.note(id).and_then(|h| s.shared(h.space)).is_some_and(|x| x.people.iter().any(|p| p.role == crate::sync::wire::Role::Guest)) }

fn link(s: &App, p: &Page) -> String {
    format!("{}/p/{}", s.sync.place.as_deref().unwrap_or_default().trim_end_matches('/'), p.slug)
}

/// What everybody can read of a note. `to` says where a link to another note goes, and `kind` what a picture is.
pub fn page(blocks: &[Data], to: &dyn Fn(u64) -> Option<String>, kind: &dyn Fn(u64) -> Option<&'static str>) -> Value {
    let words = |d: &Data| Value::from(runs(d, to));
    let mut out: Vec<Value> = Vec::new();
    let mut title = "";
    let mut rows: Vec<Vec<Value>> = Vec::new();
    for (i, d) in blocks.iter().enumerate() {
        if let Kind::Cell(c) = d.kind {
            if c.side && c.head && c.col == 0 {
                // The first row is always the headings there.
                rows.push((0..c.cols).map(|_| Value::from(Vec::<Value>::new())).collect());
            }
            if c.col == 0 {
                rows.push(Vec::new());
            }
            if let Some(r) = rows.last_mut() {
                r.push(words(d));
            }
            // The last cell of this table.
            if c.col + 1 == c.cols && !matches!(blocks.get(i + 1).map(|d| d.kind), Some(Kind::Cell(n)) if !n.head) {
                let all: Vec<Value> = std::mem::take(&mut rows).into_iter().map(Value::from).collect();
                out.push(json!({ "kind": "table", "rows": Value::from(all) }));
            }
            continue;
        }
        out.push(match d.kind {
            Kind::Title => {
                title = d.text.trim();
                continue;
            }
            // The numbers of a dashboard are for those who are in the note.
            Kind::Inset(_) | Kind::Cell(_) | Kind::Dash | Kind::Plug => continue,
            Kind::Text if d.text.trim().is_empty() => continue,
            Kind::Text => json!({ "kind": "text", "words": words(d) }),
            Kind::Heading => json!({ "kind": "heading", "words": words(d) }),
            Kind::Subheading => json!({ "kind": "subheading", "words": words(d) }),
            Kind::Bullet(l) => json!({ "kind": "bullet", "level": i64::from(l), "words": words(d) }),
            Kind::Number(l) => json!({ "kind": "number", "level": i64::from(l), "words": words(d) }),
            // The day is a date and not "tomorrow", because the page is read later. Who it is for stays here.
            Kind::Todo { level, done, plan } => {
                let mut said = runs(d, to);
                if let Some(w) = plan.said(done) {
                    said.push(json!({ "t": format!(" ({w})") }));
                }
                json!({ "kind": "todo", "level": i64::from(level), "done": done, "words": Value::from(said) })
            }
            Kind::Quote => json!({ "kind": "quote", "words": words(d) }),
            Kind::Code => json!({ "kind": "code", "words": words(d) }),
            Kind::Rule => json!({ "kind": "rule" }),
            Kind::Picture(p) => {
                let width = match p.width { Width::Page => "", Width::Wide => "wide", Width::Full => "full" };
                json!({ "kind": "picture", "file": p.file.to_string(), "type": kind(p.file).unwrap_or_default(), "w": i64::from(p.w), "h": i64::from(p.h), "width": width, "words": words(d) })
            }
            Kind::File(a) => {
                let name = if a.end.as_str().is_empty() { d.text.clone() } else { format!("{}.{}", d.text, a.end.as_str()) };
                json!({ "kind": "file", "file": a.file.to_string(), "size": a.size as i64, "words": Value::from(vec![json!({ "t": name })]) })
            }
        });
    }
    json!({ "title": title, "blocks": Value::from(out) })
}

/// The words of a block, cut wherever they begin to look different.
fn runs(d: &Data, to: &dyn Fn(u64) -> Option<String>) -> Vec<Value> {
    let parts = if d.kind == Kind::Code { code::parts(&d.text) } else { Vec::new() };
    let bare = if d.kind == Kind::Code { Vec::new() } else { links::bare(&d.text, &d.marks) };
    let mut at: Vec<usize> = d.marks.iter().flat_map(|m| [m.start, m.end]).chain(parts.iter().flat_map(|p| [p.0.start, p.0.end])).chain(bare.iter().flat_map(|r| [r.start, r.end])).chain([0, d.text.len()]).filter(|i| *i <= d.text.len() && d.text.is_char_boundary(*i)).collect();
    at.sort_unstable();
    at.dedup();
    at.windows(2).map(|w| {
        let (a, b) = (w[0], w[1]);
        let mut run = vec![("t".to_owned(), Value::from(&d.text[a..b]))];
        for m in d.marks.iter().filter(|m| m.start <= a && m.end >= b) {
            let key = match &m.mark {
                Mark::Bold => "b",
                Mark::Italic => "i",
                Mark::Underline => "u",
                Mark::Strike => "s",
                Mark::Code => "c",
                Mark::Color(c) if c == HIGHLIGHT => "m",
                Mark::Link(url) if crate::mention::is(url) => continue,
                Mark::Link(url) => {
                    let url = match links::note(url) { Some(n) => to(n), None => Some(url.clone()) };
                    run.extend(url.map(|u| ("a".to_owned(), Value::from(u))));
                    continue;
                }
                _ => continue,
            };
            run.push((key.to_owned(), Value::from(true)));
        }
        if let Some(r) = bare.iter().find(|r| r.start <= a && r.end >= b) { run.push(("a".to_owned(), Value::from(&d.text[r.clone()]))) }
        if let Some((_, p)) = parts.iter().find(|(r, _)| r.start <= a && r.end >= b) {
            let name = match p { Part::Comment => "comment", Part::Text => "text", Part::Number => "number", Part::Word => "word", Part::Name => "name" };
            run.push(("p".to_owned(), Value::from(name)));
        }
        Value::from(run.into_iter().collect::<Vec<(String, Value)>>())
    }).collect()
}

/// Everybody may read what is on a page, so its pictures are sent once more without a lock. Each copy has a number that every device
/// makes in the same way out of the key of the picture, and that says nothing about which one it is of.
fn copies(api: &crate::sync::http::Api, hand: &crate::store::Hand, note: u64, files: Vec<u64>) -> Result<HashMap<u64, u64>, Fail> {
    let wrong = |words: String| Fail { code: 0, words };
    let mut out = HashMap::new();
    for f in files {
        let k = hand.with(move |x| x.sync().map_or(Ok(None), |(db, _)| crate::sync::keys::file_key(db, f as i64))).map_err(wrong)?;
        // It isn't on the server yet, so the page has to wait for it.
        let Some(k) = k else { return Err(Fail { code: 503, words: "The pictures in this note are still syncing. Try again in a moment".into() }) };
        let n = k.of("a copy that everybody may read");
        let copy = u64::from_be_bytes(n.bytes()[..8].try_into().unwrap_or_default()) >> 1 | 1;
        let bytes = hand.file(f).map_err(wrong)?;
        crate::sync::line::put_file(api, json!({ "id": copy.to_string(), "item": note.to_string(), "size": bytes.len() as i64, "hash": crate::sync::line::hash(&bytes), "open": true }), copy as i64, &bytes)?;
        out.insert(f, copy);
    }
    Ok(out)
}

/// What a picture is, from how it begins.
fn kind_of(b: &[u8]) -> Option<&'static str> {
    match crate::export::kind_of(b) {
        k @ ("png" | "jpg" | "gif" | "webp" | "avif") => Some(k),
        _ => None,
    }
}

/// Sends what the page of a note says. `again` is for one that is public already.
fn send(s: &mut App, id: u64, again: bool, then: impl FnOnce(&mut App, Result<Value, Fail>, &mut Tx) + Send + 'static) {
    s.save_now();
    let known: HashMap<u64, String> = s.me().iter().flat_map(|m| &m.spaces).flat_map(|x| &x.pages).map(|p| (p.item, link(s, p))).collect();
    let (hand, now, api) = (s.saver.hand(), s.wall(), s.sync.api());
    s.away(move || {
        let api = api.ok_or(Fail { code: 0, words: crate::sync::http::NOBODY.into() })?;
        let blocks: Vec<Data> = hand.load(id).map_err(|words| Fail { code: 0, words })?.into_iter().map(|x| x.0).collect();
        let blocks = crate::plan::settled(&blocks, now);
        let kinds: HashMap<u64, &'static str> = blocks.iter().filter_map(|d| match d.kind { Kind::Picture(p) => Some((p.file, kind_of(&hand.file(p.file).ok()?)?)), _ => None }).collect();
        let mut data = page(&blocks, &|n| known.get(&n).cloned(), &|f| kinds.get(&f).copied());
        let files: Vec<u64> = blocks.iter().filter_map(|d| match d.kind { Kind::Picture(p) => Some(p.file), Kind::File(a) if a.size <= crate::store::MOST_SENT => Some(a.file), _ => None }).collect();
        if !files.is_empty() {
            let copies = copies(&api, &hand, id, files)?;
            if let Some(Value::Array(all)) = data.get_mut("blocks") {
                for b in all.iter_mut() {
                    let copy = b.get("file").and_then(|f| f.as_str()?.parse().ok()).and_then(|f: u64| copies.get(&f));
                    if let (Some(c), Some(f)) = (copy, b.get_mut("file")) { *f = Value::from(c.to_string()) }
                }
            }
        }
        api.ask("PUT", &format!("/pages/{id}"), Some(&json!({ "again": again, "data": data })))
    }, then);
}

/// The account knows about it before the server tells it.
fn put(s: &mut App, id: u64, page: Option<Page>) {
    let Some(space) = s.note(id).map(|h| h.space) else { return };
    let Some(at) = s.shared(space).map(|x| x.id) else { return };
    if let Some(x) = s.sync.me.as_mut().and_then(|m| m.spaces.iter_mut().find(|x| x.id == at)) {
        x.pages.retain(|p| p.item != id);
        x.pages.extend(page);
    }
}

fn turn(s: &mut App, id: u64, tx: &mut Tx) {
    if s.public.busy.is_some() {
        return;
    }
    s.public.busy = Some(id);
    if of(s, id).is_some() {
        s.public.late.remove(&id);
        s.call("DELETE", format!("/pages/{id}"), None, move |s, r, tx| {
            s.public.busy = None;
            match r {
                Ok(_) => {
                    choose(s, id, false);
                    put(s, id, None);
                    s.say("Nobody can open the link any more", None, tx);
                }
                Err(f) => s.say(f.words, None, tx),
            }
        });
        return;
    }
    let _ = tx;
    send(s, id, false, move |s, r, tx| {
        s.public.busy = None;
        match r {
            Ok(v) => {
                let url = crate::sync::wire::text(&v, "url");
                if let Some(slug) = url.rsplit('/').next().filter(|x| !x.is_empty()) {
                    put(s, id, Some(Page { item: id, slug: slug.to_owned(), found: false }));
                    choose(s, id, true);
                }
                s.public.sent.insert(id, tx.clock());
                tx.focus_when_shown("page-copy", false);
            }
            Err(f) if f.code == 404 => s.say("This note isn\u{2019}t synced yet. Try again in a moment", None, tx),
            Err(f) => s.say(f.words, None, tx),
        }
    });
}

fn turn_found(s: &mut App, id: u64) {
    let Some(p) = of(s, id).cloned() else { return };
    let found = !p.found;
    put(s, id, Some(Page { found, ..p.clone() }));
    s.call("PUT", format!("/pages/{id}"), Some(json!({ "found": found, "again": true })), move |s, r, tx| if let Err(f) = r {
        put(s, id, Some(p));
        s.say(f.words, None, tx);
    });
}

// Keeping up.

fn behind(s: &mut App, id: u64, at: f64, tx: &mut Tx) {
    if s.public.late.contains_key(&id) {
        return;
    }
    s.public.late.insert(id, at);
    keep(s);
    tx.wake_at(at);
}

fn keep(s: &App) {
    let all: Vec<String> = s.public.late.keys().map(|id| format!("{id:x}")).collect();
    s.saver.write(Write::Setting(LATE, all.join(" ")));
}

/// The server has something new of a note that was written here.
pub(crate) fn sent(s: &mut App, id: u64, clock: f64, tx: &mut Tx) {
    if of(s, id).is_some() && chosen(s, id) {
        behind(s, id, clock + AFTER, tx);
    }
}

/// Something new came from somebody else.
pub(crate) fn came(s: &mut App, id: u64, clock: f64, tx: &mut Tx) {
    if chosen(s, id) && of(s, id).is_some() && (s.public.sent.get(&id).is_some_and(|at| clock - at < TOGETHER) || with_guests(s, id)) {
        behind(s, id, clock + AFTER, tx);
    }
}

pub(crate) fn poll(s: &mut App, clock: f64, tx: &mut Tx) {
    if s.sync.now != crate::sync::line::Now::Here {
        return;
    }
    if !std::mem::replace(&mut s.public.read, true) {
        let old = s.saver.hand().with(|x| x.setting(LATE)).ok().flatten().unwrap_or_default();
        s.public.late.extend(old.split(' ').filter_map(|x| u64::from_str_radix(x, 16).ok()).map(|id| (id, clock)));
    }
    if s.public.sending.is_some() {
        return;
    }
    let Some((&id, &at)) = s.public.late.iter().min_by(|a, b| a.1.total_cmp(b.1)) else { return };
    if clock + 1e-4 < at {
        tx.wake_at(at);
        return;
    }
    s.public.late.remove(&id);
    if of(s, id).is_none() || !chosen(s, id) {
        return keep(s);
    }
    s.public.sending = Some(id);
    send(s, id, true, move |s, r, tx| {
        s.public.sending = None;
        let clock = tx.clock();
        match r {
            // Nobody answers, or something is wrong there. It is tried again.
            Err(f) if f.code == 0 || f.code >= 500 || f.code == 429 => {
                s.public.late.entry(id).or_insert(clock + 30.0);
                tx.wake_at(clock + 30.0);
            }
            Err(_) => {}
            Ok(_) => drop(s.public.sent.insert(id, clock)),
        }
        keep(s);
    });
}

// Drawing.

fn line(t: Theme, key: &'static str, name: &'static str, on: bool, quiet: bool, f: impl Fn(&mut App, &mut Tx) + 'static) -> El {
    row().key(key).w_full().h(t.tall(30.0)).gap(10.0).items_center().role("switch").label(name).checked(on).disabled(quiet)
        .focusable(true).focus_ring(2.0, 3.0, t.ink).radius(8.0).on_press(move |s: &mut App, tx: &mut Tx| f(s, tx))
        .child(text(name).font(theme::UI).color(t.ink).grow(1.0).min_w(0.0).truncate())
        .child(ui::knob(t, on))
}

/// Under Share: whether anybody can read it, and the link.
pub fn part(s: &App, t: Theme, id: u64) -> Option<El> {
    let p = of(s, id);
    let busy = s.public.busy == Some(id);
    let on = p.is_some() != busy;
    let mut out = col().key("page-part").w_full().gap(8.0)
        .child(el().w_full().h(1.0).fill(t.hair).mt(2.0).mb(2.0))
        .child(line(t, "page-on", "Anyone with the link can read", on, busy, move |s, tx| turn(s, id, tx)));
    let Some(p) = p.filter(|_| on) else { return Some(out) };
    let (url, found) = (link(s, p), p.found);
    let (copy, open) = (url.clone(), url.clone());
    let says = url.split_once("://").map_or(url.as_str(), |x| x.1).to_owned();
    out = out.child(row().w_full().gap(8.0).items_center()
        .child(row().key("page-link").grow(1.0).min_w(0.0).h(34.0).px(11.0).items_center().radius(8.0).border(1.0, t.line).role("link").label("Open the page").help("Open the page").focusable(true).focus_ring(2.0, 1.0, t.ink).hover_fill(t.wash)
            .on_press(move |s: &mut App, tx: &mut Tx| if tx.open_url_redacted(&open).is_err() { s.say("The browser didn\u{2019}t open", None, tx) })
            .gap(8.0).child(icon(&icons::GLOBE, 14.0).color(t.soft))
            .child(text(says).font(theme::UI_SMALL).color(t.ink).grow(1.0).min_w(0.0).truncate()))
        .child(ui::primary(t, "page-copy", "Copy link").h(34.0).on_press(move |s: &mut App, tx: &mut Tx| {
            tx.copy(copy.clone());
            s.say("Link copied", None, tx);
        })));
    out = out.child(line(t, "page-found", "Search engines may show it", found, false, move |s, _| turn_found(s, id)));
    // The one that is open says whether there is something on it that the page doesn't show.
    let left = s.open.as_ref().is_some_and(|h| h.id == id) && s.doc.blocks().iter().any(|b| matches!(b.kind, Kind::Inset(_)));
    Some(out.children(left.then(|| text("Boards, months and drawings in this note stay private.").font(theme::UI_SMALL).color(t.soft).w_full().wrap())))
}
