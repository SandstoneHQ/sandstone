//! Comments on words of a note, on all of it, or on something on a canvas. The first one of a thread knows the words it is about
//! and a few on each side of them, because the note goes on changing under it. The rest are answers to it.

use std::ops::Range;

use rune::{Align, Color, El, Side, Span, TextEdit, TextHighlight, Tx, col, el, icon, row, text, text_input};
use rune_json::Value;

use crate::app::App;
use crate::doc::Sel;
use crate::library::Undo;
use crate::store::Write;
use crate::sync::book::Comment;
use crate::sync::wire::Level;
use crate::theme::{self, Theme};
use crate::{editor, icons, list, menu, people, popup, ui, when};
use crate::ui::SoftEdge;

/// How many letters around the words are kept.
const AROUND: usize = 24;
const HERE: &str = "remark";
/// The thing on a canvas that the open thread is about.
pub(crate) const ON: &str = "remark-on";
/// How wide a thread is.
const W: f32 = 320.0;

#[derive(Default)]
pub struct Remarks {
    pub open: Option<Open>,
    /// Where the threads of the open note are: the first comment, the block, and the words in it.
    spots: Vec<(u64, u64, Range<usize>)>,
    /// The note and the line of it that a comment is wanted on, as soon as that note is on the screen.
    wants: Option<(u64, u64)>,
}

/// The thread on the screen.
pub struct Open {
    /// `None` until the first comment is sent.
    pub root: Option<u64>,
    /// What a new one is about, as it will be kept.
    about: Comment,
    pub edit: TextEdit,
    /// A comment of one's own that is written anew.
    changing: Option<u64>,
    spot: Option<(u64, Range<usize>)>,
    /// Which name is chosen after an `@`, and the `@` whose names were closed with Escape.
    pick: usize,
    quiet: Option<usize>,
    rect: Option<[f32; 4]>,
}

fn quoted(s: &str) -> String {
    rune_json::to_string(&Value::from(s)).unwrap_or_default()
}

impl Comment {
    fn said(&self, k: &str) -> String {
        self.data.get(k).and_then(|v| rune_json::parse_owned(v).ok()).and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default()
    }

    fn id_at(&self, k: &str) -> Option<u64> {
        u64::from_str_radix(&self.said(k), 16).ok()
    }

    pub fn text(&self) -> String {
        self.said("text")
    }

    /// Those it names, by the numbers of their accounts.
    pub fn names(&self) -> Vec<i64> {
        self.said("named").split(' ').filter_map(|x| x.parse().ok()).collect()
    }

    /// The words it is about.
    pub fn words(&self) -> String {
        self.said("words")
    }

    /// The first comment of the thread it is in, when it isn't that one itself.
    pub fn to(&self) -> Option<u64> {
        self.id_at("to")
    }

    /// What it is about on a canvas.
    pub fn thing(&self) -> Option<u64> {
        self.id_at("thing")
    }

    /// It is about all of the note.
    pub fn whole(&self) -> bool {
        self.thing().is_none() && self.words().is_empty()
    }

    pub fn done(&self) -> bool {
        self.data.get("done").is_some_and(|d| d == "true")
    }
}

/// The note or the canvas that is on the screen, and what this person may do there.
fn here(s: &App) -> Option<(u64, Level)> {
    if let Some((id, space)) = s.canvas_here() {
        return Some((id, s.allowed(id, space, None)));
    }
    let h = s.open.as_ref().filter(|h| s.in_notes() && h.trashed.is_none() && !s.aside())?;
    Some((h.id, s.allowed(h.id, h.space, h.folder)))
}

/// Somebody can say something about what is on the screen.
pub fn may(s: &App) -> bool {
    here(s).is_some_and(|x| x.1 >= Level::Comment)
}

/// The note of every comment that is still open, with the answers to it.
pub fn each(s: &App, mut f: impl FnMut(u64)) {
    let done: std::collections::HashSet<u64> = s.sync.comments.iter().filter(|c| c.to().is_none() && c.done()).map(|c| c.id).collect();
    for c in s.sync.comments.iter().filter(|c| !done.contains(&c.to().unwrap_or(c.id))) { f(c.note) }
}

/// The threads of a note, the oldest first.
pub fn threads(s: &App, note: u64) -> impl Iterator<Item = &Comment> {
    s.sync.comments.iter().filter(move |c| c.note == note && c.to().is_none())
}

fn answers(s: &App, root: u64) -> Vec<&Comment> {
    let mut all: Vec<&Comment> = s.sync.comments.iter().filter(|c| c.to() == Some(root)).collect();
    all.sort_by_key(|c| (c.at, c.id));
    all
}

fn is_mine(s: &App, c: &Comment) -> bool {
    c.by == 0 || s.is_me(c.by)
}

/// Where the words are now. The letters that were around them tell which of the same words they are, and where they
/// are when they changed themselves. The line may have been split or joined since, or be in another place.
fn find(s: &App, c: &Comment) -> Option<(u64, Range<usize>)> {
    let (block, words) = (c.id_at("block")?, c.words());
    let at: usize = c.data.get("at").and_then(|a| a.parse().ok()).unwrap_or(0);
    let (before, after) = (c.said("before"), c.said("after"));
    if words.is_empty() {
        return None;
    }
    let own = s.doc.get(block).and_then(|b| near(&b.edit.text, &words, at, &before, &after));
    if let Some((true, r)) = own {
        return Some((block, r));
    }
    let mut others = s.doc.blocks().iter().filter(|b| b.id != block);
    // A few letters on both sides are enough to be sure.
    if before.len() + after.len() >= 8
        && let Some(x) = others.clone().find_map(|b| near(&b.edit.text, &words, at, &before, &after).filter(|x| x.0).map(|x| (b.id, x.1)))
    {
        return Some(x);
    }
    let long = words.chars().count() > 5;
    own.map(|x| (block, x.1)).or_else(|| others.find_map(|b| b.edit.text.find(&words).filter(|_| long).map(|i| (b.id, i..i + words.len()))))
}

/// The best place in one line, and whether the letters around it are the same.
fn near(t: &str, words: &str, at: usize, before: &str, after: &str) -> Option<(bool, Range<usize>)> {
    // Of the same words more than once, those with the same letters around them, then the nearest.
    let fits = |i: usize| t[..i].bytes().rev().zip(before.bytes().rev()).take_while(|(a, b)| a == b).count()
        + t[i + words.len()..].bytes().zip(after.bytes()).take_while(|(a, b)| a == b).count();
    let same = t.match_indices(words).map(|(i, _)| (fits(i), std::cmp::Reverse(i.abs_diff(at)), i)).max();
    let same = same.map(|(n, _, i)| (n * 2 >= before.len() + after.len(), i..i + words.len()));
    if same.as_ref().is_some_and(|x| x.0) {
        return same;
    }
    // The words themselves changed, and perhaps the same ones are somewhere else in the line.
    let between = || {
        let from = if before.is_empty() { 0 } else { t.find(before)? + before.len() };
        let to = if after.is_empty() { t.len() } else { from + t[from..].find(after)? };
        (from < to && to - from < words.len() * 3 + 60).then_some((!before.is_empty() || !after.is_empty(), from..to))
    };
    between().or(same)
}

/// The note or a comment changed.
pub(crate) fn again(s: &mut App) {
    if s.sync.comments.is_empty() && s.remarks.open.is_none() {
        return s.remarks.spots.clear();
    }
    let note = s.open.as_ref().map(|h| h.id);
    s.remarks.spots = threads(s, note.unwrap_or(0)).filter(|c| !c.done() && c.thing().is_none()).filter_map(|c| find(s, c).map(|(b, r)| (c.id, b, r))).collect();
    if let Some(mut o) = s.remarks.open.take() {
        if o.about.note != note.unwrap_or(0) && s.canvas_here().is_none_or(|c| c.0 != o.about.note) || o.root.is_some_and(|r| s.sync.comments.iter().all(|c| c.id != r)) {
            return;
        }
        o.spot = find(s, &o.about);
        s.remarks.open = Some(o);
        s.hang_stale = true;
    }
}

/// What is drawn over the words of a block: a line under those with a comment, and more for the open one.
pub fn lines(s: &App, t: Theme, id: u64) -> Vec<Span> {
    if s.aside() {
        return Vec::new();
    }
    s.remarks.spots.iter().filter(|x| x.1 == id).map(|(_, _, r)| Span::new(r.start, r.end).underline(t.green)).collect()
}

pub fn marks(s: &App, t: Theme, id: u64) -> Option<TextHighlight> {
    let (b, r) = s.remarks.open.as_ref()?.spot.as_ref()?;
    (*b == id && !s.aside()).then(|| TextHighlight::new(r.clone(), t.green.alpha(0.16)).pad(1.0).radius(3.0).key(HERE))
}

/// Finds out where the thread goes, once the words have their places.
pub(crate) fn place(s: &mut App, tx: &mut Tx) {
    if s.remarks.open.as_ref().is_none_or(|o| o.spot.is_none()) {
        return;
    }
    tx.read_highlights_after_layout("page", [HERE], |s: &mut App, batch, tx| {
        let rect = batch.highlights.first().and_then(|h| h.as_ref()).map(|h| h.window_rect);
        let view = batch.viewport_rect.unwrap_or_default();
        let rect = rect.filter(|r| r[1] + r[3] > view[1] && r[1] < view[1] + view[3]);
        match &mut s.remarks.open {
            Some(o) if o.rect != rect => o.rect = rect,
            _ => tx.live_only(),
        }
    });
}

/// A press on letter `at` of a block. The caret goes there anyway.
pub(crate) fn pressed(s: &mut App, block: u64, at: Option<usize>, tx: &mut Tx) {
    let hit = at.and_then(|at| s.remarks.spots.iter().filter(|x| x.1 == block && x.2.contains(&at)).min_by_key(|x| x.2.len()).map(|x| x.0));
    match hit {
        Some(root) if s.remarks.open.as_ref().is_none_or(|o| o.root != Some(root)) => show(s, root, tx),
        Some(_) => {}
        None => shut(s),
    }
}

/// Closes the thread, unless there are words in it that weren't sent.
fn shut(s: &mut App) {
    s.remarks.open.take_if(|o| o.edit.text.trim().is_empty());
}

pub fn close(s: &mut App, tx: &mut Tx) {
    if s.remarks.open.take().is_some() && s.in_notes() {
        editor::take_back(s, tx);
    }
}

pub(crate) fn show(s: &mut App, root: u64, tx: &mut Tx) {
    let Some(about) = s.sync.comments.iter().find(|c| c.id == root).cloned() else { return };
    let spot = find(s, &about);
    s.remarks.open = Some(Open { root: Some(root), about, edit: TextEdit::new(""), changing: None, spot, pick: 0, quiet: None, rect: None });
    place(s, tx);
}

/// From the list: to the words, wherever in the note they are.
pub fn go(s: &mut App, root: u64, tx: &mut Tx) {
    popup::close(s, tx);
    if s.stage().is_some() {
        if let Some(thing) = s.sync.comments.iter().find(|c| c.id == root).and_then(Comment::thing) && let Some(g) = s.stage_mut() { g.show(thing) }
        return show(s, root, tx);
    }
    show(s, root, tx);
    if let Some((b, _)) = s.remarks.open.as_ref().and_then(|o| o.spot.clone()) {
        tx.scroll_center_highlight_unless_visible_in("page", editor::row_of(s, b), HERE);
    }
    s.hang_stale = true;
}

/// A comment on what is selected, and without words that are, on all of the note.
pub fn start(s: &mut App, tx: &mut Tx) -> bool {
    let Some((note, level)) = here(s) else { return false };
    if level < Level::Comment {
        s.refuse();
        return true;
    }
    let mut about = Comment { note, ..Comment::default() };
    if s.canvas_here().is_some() {
        let thing = s.stage().and_then(|x| x.2.chosen_thing());
        let Some((thing, called)) = thing else {
            s.say("Select something on the canvas first", None, tx);
            return true;
        };
        about.data.insert("thing".into(), quoted(&format!("{thing:x}")));
        about.data.insert("words".into(), quoted(&called));
    } else if let Some(data) = selected(s) {
        about.data = data;
    }
    begin(s, about, tx);
    true
}

/// A comment on all of the note.
fn on_all(s: &mut App, tx: &mut Tx) {
    popup::close(s, tx);
    if let Some((note, _)) = here(s).filter(|x| x.1 >= Level::Comment) { begin(s, Comment { note, ..Comment::default() }, tx) }
}

/// Whether there is a thread on this line of a note, which doesn't have to be open.
pub fn on_block(s: &App, note: u64, block: u64) -> bool {
    threads(s, note).any(|c| !c.done() && c.id_at("block") == Some(block))
}

/// A comment on one line, as on a task. Its note opens over the page when it isn't on the screen.
pub fn on_line(s: &mut App, note: u64, block: u64, tx: &mut Tx) {
    popup::close(s, tx);
    s.remarks.wants = Some((note, block));
    if s.open.as_ref().is_none_or(|h| h.id != note) || !s.in_notes() { s.look_into(note, tx) }
    wanted(s, tx);
}

/// Begins the comment that somebody asked for, once its note is there. Whether anything changed.
pub(crate) fn wanted(s: &mut App, tx: &mut Tx) -> bool {
    let Some((note, block)) = s.remarks.wants.filter(|_| s.loading.is_none()) else { return false };
    s.remarks.wants = None;
    // Another one was opened meanwhile.
    if here(s).is_none_or(|(id, may)| id != note || may < Level::Comment) { return false }
    if let Some(root) = s.remarks.spots.iter().find(|x| x.1 == block).map(|x| x.0) {
        go(s, root, tx);
        return true;
    }
    let Some(b) = s.doc.blocks().iter().find(|b| b.id == block) else { return false };
    let Some(data) = words_of(b.id, &b.edit.text, 0, b.edit.text.len()) else { return false };
    begin(s, Comment { note, data, ..Comment::default() }, tx);
    tx.scroll_center_highlight_unless_visible_in("page", editor::row_of(s, block), HERE);
    s.hang_stale = true;
    true
}

fn begin(s: &mut App, about: Comment, tx: &mut Tx) {
    let spot = find(s, &about);
    editor::let_go(s);
    s.remarks.open = Some(Open { root: None, about, edit: ui::typing(""), changing: None, spot, pick: 0, quiet: None, rect: None });
    place(s, tx);
    tx.focus_when_shown("say", false);
}

/// The selected words, and what is needed to find them again. Of more than one line, those of the first.
fn selected(s: &App) -> Option<std::collections::BTreeMap<String, String>> {
    let ((i, from), (j, to)) = s.doc.ordered(s.doc.selection()?)?;
    let b = &s.doc.blocks()[i];
    let t = &b.edit.text;
    words_of(b.id, t, from, if i == j { to } else { t.len() })
}

/// What a comment keeps of the letters `from` to `to` of a line.
fn words_of(block: u64, t: &str, from: usize, to: usize) -> Option<std::collections::BTreeMap<String, String>> {
    let words = t.get(from..to)?;
    let (from, words) = (from + words.len() - words.trim_start().len(), words.trim());
    if words.is_empty() {
        return None;
    }
    let to = from + words.len();
    let before = &t[t.ceil_char_boundary(from.saturating_sub(AROUND))..from];
    let after = &t[to..t.floor_char_boundary((to + AROUND).min(t.len()))];
    Some([("words", quoted(words)), ("before", quoted(before)), ("after", quoted(after)), ("block", quoted(&format!("{block:x}"))), ("at", from.to_string())]
        .into_iter().map(|(k, v)| (k.to_owned(), v)).collect())
}

pub(crate) fn put(s: &mut App, c: Comment) {
    s.saver.write(Write::Comment(c.clone()));
    match s.sync.comments.iter_mut().find(|x| x.id == c.id) {
        Some(x) => *x = c,
        None => s.sync.comments.push(c),
    }
    again(s);
}

/// Those a comment here can name.
fn folk(s: &App) -> Vec<(i64, String)> {
    match s.canvas_here() {
        Some((_, space)) => s.names(None, space),
        None => s.open.as_ref().map(|h| s.names(Some(h.id), h.space)).unwrap_or_default(),
    }
}

/// So many names are offered at once.
const NAMES: usize = 5;

/// Where the `@` is that is being typed, and who it can stand for.
fn offered(s: &App) -> Option<(usize, Vec<i64>)> {
    let o = s.remarks.open.as_ref()?;
    if o.edit.anchor != o.edit.focus { return None }
    let (at, word) = crate::mention::typing(&o.edit.text, o.edit.focus)?;
    if o.quiet == Some(at) { return None }
    let all = folk(s);
    let mut hits = crate::mention::hits(s, &all, word);
    hits.truncate(NAMES);
    // The name is whole already.
    let whole = hits.len() == 1 && all.iter().any(|(id, name)| *id == hits[0] && crate::words::fold(name) == crate::words::fold(word));
    (!hits.is_empty() && !whole).then_some((at, hits))
}

/// Writes the name of one of them where the `@` is.
fn name_them(s: &mut App, i: usize, tx: &mut Tx) {
    let Some((at, who)) = offered(s).and_then(|(at, all)| Some((at, *all.get(i)?))) else { return };
    let name = format!("@{} ", s.called(who));
    let Some(o) = &mut s.remarks.open else { return };
    let mut words = o.edit.text.to_string();
    words.replace_range(at..o.edit.focus, &name);
    let end = at + name.len();
    o.edit = ui::typing(&words);
    (o.edit.anchor, o.edit.focus, o.pick) = (end, end, 0);
    tx.focus("say", false);
}

fn key(s: &mut App, k: &rune::Key, tx: &mut Tx) -> bool {
    let Some((at, all)) = offered(s) else {
        if *k == rune::Key::Escape { close(s, tx) }
        return *k == rune::Key::Escape;
    };
    let Some(o) = &mut s.remarks.open else { return false };
    let pick = o.pick.min(all.len() - 1);
    match k {
        rune::Key::Down => o.pick = (pick + 1) % all.len(),
        rune::Key::Up => o.pick = (pick + all.len() - 1) % all.len(),
        rune::Key::Enter | rune::Key::Tab => name_them(s, pick, tx),
        rune::Key::Escape => o.quiet = Some(at),
        _ => return false,
    }
    true
}

/// What is said, with the names in it stronger, and web addresses that open.
fn told(s: &App, t: Theme, c: &Comment) -> El {
    let words = c.text();
    let who = c.names();
    let all: Vec<(i64, String)> = who.iter().map(|p| (*p, if s.is_me(*p) { s.me().map_or(String::new(), |m| m.name.clone()) } else { s.called(*p) })).collect();
    let mut spans: Vec<Span> = crate::mention::places(&all, &words).into_iter().map(|(r, _)| Span::new(r.start, r.end).weight(600.0)).collect();
    let web = crate::links::bare(&words, &[]);
    spans.extend(web.iter().map(|r| Span::new(r.start, r.end).underline(t.ink.alpha(0.65))));
    let links: Vec<rune::Link> = web.into_iter().map(|r| rune::Link::new(r.clone(), words[r].to_owned())).collect();
    let mut e = if spans.is_empty() { text(words) } else { rune::rich(words, spans) }.font(theme::UI).color(t.ink).w_full().wrap_anywhere().selectable(true);
    for l in links { e = e.link(l) }
    e.on_link(|s: &mut App, to, tx| if tx.open_url(to).is_err() { s.say("That link could not be opened", None, tx) })
}

fn send(s: &mut App, tx: &mut Tx) {
    let folk = folk(s);
    let (at, by) = (when::now(), s.me().map_or(0, |m| m.id));
    let Some(o) = &mut s.remarks.open else { return };
    let words = o.edit.text.trim().to_owned();
    if words.is_empty() {
        return;
    }
    o.edit = ui::typing("");
    let text = quoted(&words);
    let mut named: Vec<String> = crate::mention::places(&folk, &words).into_iter().map(|x| x.1.to_string()).collect();
    named.sort();
    named.dedup();
    (o.pick, o.quiet) = (0, None);
    let mut c = match (o.changing.take(), o.root) {
        (Some(id), _) => {
            let Some(mut c) = s.sync.comments.iter().find(|c| c.id == id).cloned() else { return };
            c.data.insert("text".into(), text);
            c
        }
        (None, None) => {
            (o.about.id, o.about.by, o.about.at) = (crate::doc::new_id(), by, at);
            o.about.data.insert("text".into(), text);
            o.root = Some(o.about.id);
            o.about.clone()
        }
        (None, Some(root)) => {
            let data = [("to".to_owned(), quoted(&format!("{root:x}"))), ("text".to_owned(), text)].into_iter().collect();
            Comment { id: crate::doc::new_id(), note: o.about.note, by, at, data }
        }
    };
    if named.is_empty() { c.data.remove("named"); } else { c.data.insert("named".into(), quoted(&named.join(" "))); }
    put(s, c);
    tx.focus("say", false);
}

/// A thread with a name being written, for pictures.
pub fn names_for_picture(s: &mut App, words: &str) {
    go(s, 70, &mut Tx::default());
    if let Some(o) = &mut s.remarks.open {
        o.edit = ui::typing(words);
        (o.edit.anchor, o.edit.focus, o.edit.focused) = (words.len(), words.len(), true);
    }
}

/// Everything in it is settled, or it isn't after all.
fn settle(s: &mut App, root: u64, done: bool, tx: &mut Tx) {
    let Some(mut c) = s.sync.comments.iter().find(|c| c.id == root).cloned() else { return };
    let was = c.clone();
    c.data.insert("done".into(), done.to_string());
    put(s, c);
    close(s, tx);
    s.say(if done { "Comment resolved" } else { "Comment open again" }, Some(Undo::Comment(was)), tx);
}

fn remove(s: &mut App, id: u64, tx: &mut Tx) {
    let Some(i) = s.sync.comments.iter().position(|c| c.id == id) else { return };
    let was = s.sync.comments.remove(i);
    s.saver.write(Write::DropComment(id));
    if was.to().is_none() {
        close(s, tx);
    }
    again(s);
    s.say("Comment deleted", Some(Undo::Comment(was)), tx);
}

// Drawing.

/// The button is in the bar where others read the note too, and wherever there is a comment.
fn shown(s: &App) -> bool {
    let Some((note, may)) = here(s) else { return false };
    let ours = s.canvas_here().is_none() && may >= Level::Comment && s.can_sync() && s.open.as_ref().is_some_and(|h| h.space.is_some());
    // In the smallest window it waits until there is something to read.
    let room = s.phone.get() || s.peek.is_some() || s.pane.get() == 0.0 || s.pane.get() >= 360.0;
    ours && room || s.remarks.open.as_ref().is_some_and(|o| o.about.whole()) || threads(s, note).next().is_some()
}

/// The button in the bar.
pub fn button(s: &App, t: Theme) -> Option<El> {
    let (note, _) = here(s).filter(|_| shown(s))?;
    let n = threads(s, note).filter(|c| !c.done()).count();
    let none = threads(s, note).next().is_none();
    let b = row().key("remarks-open").h(t.tall(30.0)).min_w(t.tall(30.0)).justify_center().px(7.0).gap(5.0).radius(8.0).items_center().hover_fill(t.wash).press_fill(t.chosen).role("button").label("Comments").help("Comments")
        .focusable(true).focus_ring(2.0, 0.0, t.ink).preserve_focus_on_press(true)
        .child(icon(&icons::COMMENT, 17.0).color(t.soft)).children((n > 0).then(|| text(n.to_string()).font(theme::UI_SMALL).color(t.soft)));
    Some(list::lit(b, matches!(s.menu, Some(popup::Menu::Remarks { .. })), t).on_press(move |s: &mut App, tx: &mut Tx| {
        if none { return on_all(s, tx) }
        shut(s);
        popup::open(s, popup::Menu::Remarks { at: popup::At::Key("remarks-open".into()) }, tx);
    }))
}

/// How much of the bar that takes.
pub fn width(s: &App) -> f32 {
    if shown(s) { 46.0 } else { 0.0 }
}

/// Every thread, the open ones first.
pub fn menu(s: &App, t: Theme) -> El {
    let (note, may) = here(s).unwrap_or((0, Level::Read));
    let more = may >= Level::Comment && s.canvas_here().is_none();
    let (done, new): (Vec<&Comment>, Vec<&Comment>) = threads(s, note).partition(|c| c.done());
    let one = |c: &&Comment| {
        let id = c.id;
        let n = answers(s, id).len();
        let more = match n { 0 => String::new(), 1 => "1 answer".into(), n => format!("{n} answers") };
        row().key(format!("thread{id:x}")).w_full().px(9.0).py(8.0).gap(10.0).items_start().radius(8.0).hover_fill(t.wash).role("button").label(format!("{}: {}", name(s, c), c.text()))
            .focusable(true).focus_ring(2.0, -2.0, t.ink).on_press(move |s: &mut App, tx: &mut Tx| go(s, id, tx))
            .child(face(s, c))
            .child(col().grow(1.0).min_w(0.0).gap(1.0)
                .child(row().w_full().gap(7.0).items_center().child(text(name(s, c)).font(theme::UI_STRONG).color(t.ink).min_w(0.0).shrink().truncate())
                    .child(text(day(s, c)).font(theme::UI_SMALL).color(t.soft)).child(el().grow(1.0)).children((n > 0).then(|| text(more).font(theme::UI_SMALL).color(t.soft))))
                .child(text(c.text()).font(theme::UI).color(t.ink).w_full().wrap().max_lines(2))
                .children((!c.words().is_empty()).then(|| text(format!("\u{201c}{}\u{201d}", c.words())).font(theme::UI_SMALL).color(t.soft).w_full().truncate())))
    };
    let both = !done.is_empty() && !new.is_empty();
    let head = |w: &'static str| row().w_full().h(30.0).px(9.0).items_center().child(text(w).font(theme::UI_LABEL).color(t.soft));
    menu::sheet(t).w(320.0).role("dialog").label("Comments")
        .child(col().key("threads").w_full().max_h(420.0).scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge().child(col().w_full().children(new.iter().map(one).collect::<Vec<_>>())
            .children(both.then(|| menu::line(t)))
            .children((!done.is_empty()).then(|| head("Resolved"))).children(done.iter().map(one).collect::<Vec<_>>())))
        .children(more.then(|| el().w_full().px(9.0).pt(8.0).pb(9.0).child(ui::outline(t, "remark-all", "Comment on this note").w_full().h(t.tall(34.0)).on_press(on_all))))
}

fn name(s: &App, c: &Comment) -> String {
    if is_mine(s, c) { "You".into() } else { s.called(c.by) }
}

fn day(s: &App, c: &Comment) -> String {
    when::short(c.at, when::now(), s.offset)
}

fn face(s: &App, c: &Comment) -> El {
    people::mark(s, if is_mine(s, c) { s.me().map_or(0, |m| m.id) } else { c.by }, 24.0)
}

fn said(s: &App, t: Theme, c: &Comment, alone: bool, may: Level) -> El {
    let (id, mine) = (c.id, is_mine(s, c));
    let small = |key: String, i: &'static rune::Icon, name: &'static str| el().key(key).size(t.tap(24.0), t.tap(22.0)).my(if t.phone { -6.0 } else { 0.0 }).radius(6.0).center().hover_fill(t.wash).role("button").label(name).help(name)
        .focusable(true).focus_ring(2.0, 0.0, t.ink).child(icon(i, 15.0).color(t.soft));
    // The first one stays while others have answered it.
    let goes = alone && (mine && may >= Level::Comment || may == Level::Edit);
    row().w_full().gap(10.0).items_start().child(face(s, c))
        .child(col().grow(1.0).min_w(0.0).gap(1.0)
            .child(row().w_full().h(22.0).gap(7.0).items_center().child(text(name(s, c)).font(theme::UI_STRONG).color(t.ink).min_w(0.0).shrink().truncate())
                .child(text(day(s, c)).font(theme::UI_SMALL).color(t.soft)).child(el().grow(1.0))
                .children((mine && may >= Level::Comment).then(|| small(format!("say-edit{id:x}"), &icons::PEN, "Change").on_press(move |s: &mut App, tx: &mut Tx| {
                    let words = s.sync.comments.iter().find(|c| c.id == id).map(Comment::text).unwrap_or_default();
                    if let Some(o) = &mut s.remarks.open {
                        (o.edit, o.changing) = (ui::typing(&words), Some(id));
                    }
                    tx.focus("say", false);
                })))
                .children(goes.then(|| small(format!("say-drop{id:x}"), &icons::TRASH, "Delete").on_press(move |s: &mut App, tx: &mut Tx| remove(s, id, tx)))))
            .child(told(s, t, c)))
}

pub fn view(s: &App, t: Theme, win: (f32, f32)) -> Option<El> {
    let o = s.remarks.open.as_ref().filter(|_| s.over.is_none() && !s.aside())?;
    let (_, may) = here(s)?;
    let root = o.root.and_then(|r| s.sync.comments.iter().find(|c| c.id == r));
    let rest = root.map(|r| answers(s, r.id)).unwrap_or_default();
    let asks = match root { Some(_) => "Reply", None if o.about.whole() => "Comment on this note", None => "Add a comment" };
    let field = text_input(&o.edit, theme::UI).key("say").grow(1.0).min_w(0.0).max_h(160.0).py(if t.phone { 11.0 } else { 7.0 }).color(t.ink).caret(t.accent, t.selection)
        .placeholder(asks, t.soft).label(asks)
        .on_edit_opt(|s: &mut App| s.remarks.open.as_mut().map(|o| &mut o.edit))
        .on_input_key(|s: &mut App, ev, tx| key(s, &ev.key, tx))
        .on_submit(send);
    let write = row().w_full().gap(7.0).items_end()
        .child(row().grow(1.0).min_w(0.0).min_h(t.tall(36.0)).px(11.0).items_center().radius(8.0).border(1.0, if o.edit.focused { t.soft } else { t.line }).child(field))
        .child(ui::primary(t, "say-send", if o.changing.is_some() { "Save" } else { "Send" }).h(t.tall(36.0)).preserve_focus_on_press(true).on_press(send));
    // Everybody who can read it can be told about it.
    let names = offered(s).filter(|_| o.edit.focused || s.phone.get()).map(|(_, all)| {
        let pick = o.pick.min(all.len() - 1);
        col().key("say-names").w_full().role("listbox").label("Name somebody").children(all.into_iter().enumerate().map(|(i, p)| {
            crate::menu::item(format!("say-name{i}"), &icons::USER, s.called(p), t).face(people::mark(s, p, 22.0)).chosen(i == pick).el()
                .preserve_focus_on_press(true).on_press(move |s: &mut App, tx: &mut Tx| name_them(s, i, tx))
        }))
    });
    let naming = names.is_some();
    let done = root.is_some_and(Comment::done);
    // It goes to the side of the words with more room.
    let room = o.rect.filter(|_| o.about.thing().is_none()).map_or(win.1 - 100.0, |r| r[1].max(win.1 - r[1] - r[3]));
    let all = root.map(|r| col().key("say-all").w_full().max_h(t.most((room - 160.0).clamp(60.0, 340.0))).scroll(rune::ScrollSpec { stick_bottom: true }).soft_edge()
        .child(col().w_full().gap(12.0).child(said(s, t, r, rest.is_empty(), may)).children(rest.iter().map(|c| said(s, t, c, true, may)).collect::<Vec<_>>())));
    let lost = root.is_some_and(|r| r.thing().is_none() && o.spot.is_none() && !r.whole() || r.thing().is_some_and(|x| s.stage().is_none_or(|(_, _, g)| g.place(x).is_none())));
    let body = menu::sheet(t).key("remark").w(W).px(14.0).py(14.0).gap(12.0).role("dialog").label("Comment")
        // On a phone the window lies over the words, so it says which they are.
        .children((t.phone && !lost && !o.about.whole()).then(|| text(o.about.words()).key("remark-about").font(theme::UI_ON).color(t.ink).w_full().min_w(0.0).truncate()))
        .children(lost.then(|| text(format!("The words it was about are gone: \u{201c}{}\u{201d}", o.about.words())).font(theme::UI_SMALL).color(t.soft).w_full().wrap()))
        .children(all)
        .children((may >= Level::Comment && !done).then_some(write))
        .children(names)
        .children(root.filter(|_| may >= Level::Comment && !naming).map(|r| {
            let id = r.id;
            ui::outline(t, "say-done", if done { "Open again" } else { "Resolve" }).w_full().h(t.tall(34.0)).on_press(move |s: &mut App, tx: &mut Tx| settle(s, id, !done, tx))
        }));
    if t.phone {
        return Some(crate::phone::sheet(s, t, "remark", body.key("remark-body"), close));
    }
    let body = match (o.about.thing().filter(|_| !lost), o.rect) {
        // On a canvas it goes beside the thing, wherever that is in the window.
        (Some(_), _) => body.anchored_fit(ON, Side::Right, Align::Start, 12.0),
        (None, Some(r)) => body.anchored_rect_fit(r, Side::Bottom, Align::Start, 8.0),
        // Its words went out of the window with the page.
        (None, None) if o.spot.is_some() => return None,
        _ => body.anchored_fit("remarks-open", Side::Bottom, Align::End, 6.0),
    };
    Some(body)
}

/// A mark on something of a canvas with an open thread.
pub fn on_thing(s: &App, t: Theme, thing: u64) -> Option<El> {
    let c = s.sync.comments.iter().find(|c| c.thing() == Some(thing) && c.to().is_none() && !c.done())?;
    let (root, n) = (c.id, 1 + answers(s, c.id).len());
    Some(row().key(format!("remark{root:x}")).h(24.0).min_w(24.0).px(6.0).gap(4.0).center().radius(8.0).fill(t.lift).border(1.0, t.line).shadow(2.0, 6.0, Color::BLACK.alpha(0.12))
        .role("button").label("Comments").help("Comments").focusable(true).focus_ring(2.0, 0.0, t.ink)
        .on_press(move |s: &mut App, tx: &mut Tx| show(s, root, tx))
        .child(icon(&icons::COMMENT, 14.0).color(t.green)).child(text(n.to_string()).font(theme::UI_LABEL).color(t.ink)))
}

/// The way to a first comment on the one thing that is selected.
pub(crate) fn first(t: Theme) -> El {
    row().key("cv-comment").h(26.0).w(26.0).center().radius(8.0).fill(t.lift).border(1.0, t.line).shadow(2.0, 6.0, Color::BLACK.alpha(0.12)).hover_fill(t.wash)
        .role("button").label("Comment").help("Comment").focusable(true).focus_ring(2.0, 0.0, t.ink).preserve_focus_on_press(true)
        .on_press(|s: &mut App, tx: &mut Tx| { start(s, tx); }).child(icon(&icons::COMMENT, 15.0).color(t.soft))
}

/// The same in a bar with other tools.
pub(crate) fn tool(s: &App, t: Theme) -> El {
    row().key("cv-comment").h(t.tall(32.0)).min_w(t.tall(32.0)).px(7.0).center().radius(8.0).hover_fill(t.wash).role("button").label("Comment").help("Comment").help_keys(s.keys.caps("notes_comment")).focusable(true)
        .focus_ring(2.0, 0.0, t.ink).preserve_focus_on_press(true).on_press(|s: &mut App, tx: &mut Tx| { start(s, tx); }).child(icon(&icons::COMMENT, 17.0).color(t.ink))
}

/// What the open thread is about on a canvas, for the place it goes beside.
pub(crate) fn about(s: &App) -> Option<u64> {
    s.remarks.open.as_ref()?.about.thing()
}

/// Whether there is a selection that a comment can be about, for the bar over it.
pub fn is_on(s: &App, sel: Sel) -> bool {
    s.doc.ordered(sel).is_some_and(|(a, b)| a != b) && may(s)
}
