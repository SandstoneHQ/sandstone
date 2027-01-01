//! Formatting without a toolbar: the dark bar over a selection, the menu that opens on `/`, and the
//! plus beside an empty line.

use rune::{Align, El, Icon, Key, KeyEvent, Mark, Side, Transition, Tx, col, el, icon, row, text};

use crate::plan::Plan;
use crate::app::App;
use crate::apps::{Id, inset};
use crate::doc::{Data, HIGHLIGHT, Kind, Pos, Sel, highlight};
use crate::library::title;
use crate::tables::Cell;
use crate::theme::{self, Theme};
use crate::links::{self, Found};
use crate::{editor, icons, logos, menu, remarks, who};
use crate::ui::SoftEdge;

/// The highlight that marks where the bar or the menu hangs from. It paints nothing.
pub const ANCHOR: &str = "hang";

/// What `/` can insert: its name, other words that find it, its picture, and the block.
struct Item(&'static str, &'static [&'static str], &'static Icon, Puts);

#[derive(Clone, Copy)]
enum Puts {
    Block(Kind),
    /// Asks for a file.
    Picture,
    File,
    /// A board, a month or a drawing.
    Inset(Id),
    /// Types this instead, which opens a menu of its own.
    Words(&'static str),
    /// Opens the window where one is made.
    Dash,
    /// Opens the window with templates.
    Template,
    /// The block of a plugin, by its number.
    Plug(u64),
}

static ITEMS: [Item; 18] = [
    Item("Heading", &["h1", "h2", "title"], &icons::H2, Puts::Block(Kind::Heading)),
    Item("Small heading", &["h3", "subheading"], &icons::H3, Puts::Block(Kind::Subheading)),
    Item("Checklist", &["todo", "tasks", "checkbox"], &icons::TASKS, Puts::Block(Kind::Todo { level: 0, done: false, plan: Plan::NONE })),
    Item("List", &["bullet", "ul"], &icons::LIST, Puts::Block(Kind::Bullet(0))),
    Item("Numbered list", &["ol", "1"], &icons::OLIST, Puts::Block(Kind::Number(0))),
    Item("Quote", &[], &icons::QUOTE, Puts::Block(Kind::Quote)),
    Item("Code", &["pre"], &icons::CODE, Puts::Block(Kind::Code)),
    Item("Picture", &["image", "photo"], &icons::PIC, Puts::Picture),
    Item("File", &["attachment", "pdf", "document", "sound", "video"], &icons::FILE, Puts::File),
    Item("Table", &["grid", "rows", "columns"], &icons::TABLE, Puts::Block(Kind::Cell(Cell { cols: 2, col: 0, head: true, side: false }))),
    Item("Line", &["divider", "rule", "hr"], &icons::HR, Puts::Block(Kind::Rule)),
    Item("Board", &["kanban", "cards", "status"], &logos::KANBAN, Puts::Inset(Id::Kanban)),
    Item("Calendar", &["month", "dates"], &logos::CALENDAR, Puts::Inset(Id::Calendar)),
    Item("Canvas", &["drawing", "diagram", "sketch", "whiteboard"], &logos::CANVAS, Puts::Inset(Id::Canvas)),
    Item("Dashboard", &["chart", "graph", "numbers", "api", "mcp", "statistics", "data"], &icons::CHART, Puts::Dash),
    Item("Template", &["start", "ready-made", "example"], &icons::TEMPLATE, Puts::Template),
    Item("Link to a note", &["[["], &icons::LINK, Puts::Words("[[")),
    Item("Person", &["@", "people", "contact", "client", "name"], &icons::USER, Puts::Words("@")),
];

/// The open menu: `/` with what can be inserted, `[[` with notes, or `@` with people.
#[derive(Clone, Debug, PartialEq)]
pub struct Slash {
    /// Where the `/`, the `[[` or the `@` is.
    pub at: Pos,
    /// What was typed after it.
    pub word: String,
    pub pick: usize,
    /// The notes after `[[`, or the people after `@`.
    pub notes: Option<Found>,
}

impl Slash {
    fn rows(&self, s: &App) -> usize {
        self.notes.as_ref().map_or_else(|| found(s, &self.word).len(), Found::len)
    }

    /// The bytes typed so far.
    fn len(&self) -> usize {
        self.word.len() + if self.notes.as_ref().is_some_and(|f| !f.at) { 2 } else { 1 }
    }
}

/// What the word finds: its name, its picture, and what it does.
fn found(s: &App, word: &str) -> Vec<(String, &'static Icon, Puts)> {
    let w = word.to_lowercase();
    let starts = |s: &str| s.to_lowercase().split(' ').any(|p| p.starts_with(&w)) || s.to_lowercase().starts_with(&w);
    let ours = ITEMS.iter().filter(|i| starts(i.0) || i.1.iter().any(|a| a.starts_with(&w))).map(|i| (i.0.to_owned(), i.2, i.3));
    let plugs = s.plugs.all.iter().filter(|p| !p.about.block.is_empty() && (starts(&p.about.block) || starts(&p.about.name) || "plugin".starts_with(&w)))
        .map(|p| (p.about.block.clone(), crate::pieces::icon(&p.about.icon).unwrap_or(&icons::PLUG), Puts::Plug(p.num())));
    ours.chain(plugs).collect()
}

/// The `/` before the caret, if it begins a word, and what follows it up to the caret.
fn before_caret(s: &App) -> Option<(Pos, String)> {
    let sel = s.doc.selection().filter(|x| x.anchor == x.head)?;
    let b = s.doc.get(sel.head.id).filter(|b| b.kind.takes_marks() && !b.kind.fixed())?;
    let line = b.edit.text.get(..sel.head.at)?;
    let at = line.rfind('/')?;
    let word = &line[at + 1..];
    let begins = line[..at].chars().next_back().is_none_or(char::is_whitespace);
    (begins && word.len() <= 24 && !word.contains('\n') && !word.starts_with(' '))
        .then(|| (Pos { id: sel.head.id, at }, word.to_owned()))
}

/// The `[[` before the caret, and what follows it.
fn link_before_caret(s: &App) -> Option<(Pos, String)> {
    let sel = s.doc.selection().filter(|x| x.anchor == x.head)?;
    let b = s.doc.get(sel.head.id).filter(|b| b.kind.takes_marks())?;
    let line = b.edit.text.get(..sel.head.at)?;
    let at = line.rfind("[[")?;
    let word = &line[at + 2..];
    (word.len() <= 80 && !word.contains(['\n', ']']) && !word.starts_with(' ')).then(|| (Pos { id: sel.head.id, at }, word.to_owned()))
}

/// The `@` before the caret, if it begins a word, what follows it, and whether that is in a task.
fn person_before_caret(s: &App) -> Option<(Pos, String, bool)> {
    let sel = s.doc.selection().filter(|x| x.anchor == x.head)?;
    let b = s.doc.get(sel.head.id).filter(|b| b.kind.takes_marks() && !b.kind.fixed())?;
    let (at, word) = crate::mention::typing(&b.edit.text, sel.head.at)?;
    Some((Pos { id: sel.head.id, at }, word.to_owned(), matches!(b.kind, Kind::Todo { done: false, .. })))
}

/// `[[`, the exact title of a note and `]]`, typed by hands that know the way.
fn closed_link(s: &mut App, tx: &mut Tx) -> bool {
    let Some(head) = s.doc.selection().filter(|x| x.anchor == x.head).map(|x| x.head) else { return false };
    let Some(b) = s.doc.get(head.id).filter(|b| b.kind.takes_marks()) else { return false };
    let Some(line) = b.edit.text.get(..head.at).and_then(|l| l.strip_suffix("]]")) else { return false };
    let Some(at) = line.rfind("[[") else { return false };
    let f = links::find(s, &line[at + 2..]);
    // With no such note the words stay as they are: they may be code.
    if f.new.is_some() || line[at + 2..].trim().is_empty() {
        return false;
    }
    let m = Slash { at: Pos { id: head.id, at }, word: String::new(), pick: 0, notes: Some(f) };
    link(s, &m, 0, head.at - at, tx);
    true
}

/// Call when the caret or the words changed. A menu opens only by typing a `/`, never by walking past one.
pub fn follow(s: &mut App, typed: bool, tx: &mut Tx) {
    crate::planned::follow(s, typed);
    if typed && closed_link(s, tx) {
        return;
    }
    let was = s.slash.take();
    // 0 for what can be inserted, 1 for notes, 2 for people.
    let kind = |m: &Slash| m.notes.as_ref().map_or(0, |f| 1 + u8::from(f.at));
    let open = |at: Pos, word: String, which: u8| match &was {
        Some(m) if m.at == at && kind(m) == which => Some((if m.word == word { m.pick } else { 0 }, word)),
        // A name goes on after a menu that had nobody, unless somebody closed it.
        _ if typed && (word.is_empty() || which == 2) => Some((0, word)),
        _ => None,
    };
    let link = link_before_caret(s).and_then(|(at, word)| open(at, word, 1).map(|(pick, word)| {
        let notes = Some(links::find(s, &word));
        Slash { at, word, pick, notes }
    }));
    let person = person_before_caret(s);
    s.who.quiet.take_if(|q| person.as_ref().is_none_or(|p| p.0 != *q || p.1.is_empty()));
    let person = person.filter(|p| s.who.quiet != Some(p.0)).and_then(|(at, word, task)| open(at, word, 2).map(|(pick, word)| {
        let notes = Some(who::find(s, &word, task));
        Slash { at, word, pick, notes }
    }));
    let menu = link.or(person).or_else(|| before_caret(s).and_then(|(at, word)| open(at, word, 0).map(|(pick, word)| Slash { at, word, pick, notes: None })));
    s.slash = menu.filter(|m| m.rows(s) > 0);
    place(s, tx);
}

/// Finds out where the bar or the menu goes, once the words have their new places.
pub fn place(s: &mut App, tx: &mut Tx) {
    if s.slash.is_none() && !selected(s) {
        s.hang = None;
        return;
    }
    tx.read_highlights_after_layout("page", [ANCHOR], |s: &mut App, batch, tx| {
        let rect = batch.highlights.first().and_then(|h| h.as_ref()).map(|h| h.window_rect);
        let view = batch.viewport_rect.unwrap_or_default();
        // Words scrolled out of the page take the bar with them.
        let rect = rect.filter(|r| r[1] + r[3] > view[1] && r[1] < view[1] + view[3]);
        if s.hang == rect { tx.live_only() } else { s.hang = rect }
    });
}

/// Words are selected that could be formatted.
fn selected(s: &App) -> bool {
    !crate::vim::on(s) && s.link.is_none() && s.doc.selection().is_some_and(|x| x.anchor != x.head)
        && s.doc.selected().iter().any(|d| d.kind.takes_marks() && !d.text.trim().is_empty())
}

/// The bytes of block `id` that the bar or the menu hangs from.
pub fn anchor(s: &App, id: u64) -> Option<std::ops::Range<usize>> {
    if let Some(m) = &s.slash {
        return (m.at.id == id).then(|| m.at.at..m.at.at + 1);
    }
    let ((i, from), (j, to)) = s.doc.ordered(s.doc.selection()?)?;
    let b = s.doc.blocks().get(i).filter(|b| b.id == id)?;
    let to = if i == j { to } else { b.edit.text.len() };
    (from < to).then_some(from..to)
}

pub fn view(s: &App, t: Theme) -> Option<El> {
    let rect = s.hang?;
    match &s.slash {
        Some(m) => Some(m.notes.as_ref().map_or_else(|| slash_menu(s, m, rect, t), |f| notes_menu(s, m, f, rect, t))),
        None if selected(s) && s.remarks.open.is_none() && !s.aside() && (!s.locked() || remarks::may(s)) => Some(bar(s, rect, t)),
        None => None,
    }
}

// The bar.

fn bar(s: &App, at: [f32; 4], t: Theme) -> El {
    let button = |key: &'static str, name: &'static str, keys: &'static str, face: El, f: fn(&mut App, &mut Tx)| {
        el().key(key).w(if t.phone { ((s.window.get().0 - 32.0) / 7.0).min(44.0) } else { 34.0 }).h(t.tall(32.0)).radius(6.0).center().hover_fill(rune::Color::WHITE.alpha(0.14))
            .role("button").label(name).help(name).help_keys(crate::keys::caps(keys)).preserve_focus_on_press(true)
            .on_press(move |s: &mut App, tx: &mut Tx| f(s, tx)).child(face)
    };
    let word = |s: &'static str, st| text(s).font(st).color(t.on_over);
    let pic = |i: &'static Icon| icon(i, 18.0).color(t.on_over);
    let (yellow, black) = theme::marker();
    let letter = el().px(4.0).h(20.0).radius(3.0).center().fill(yellow)
        .child(text("A").font(theme::UI_SMALL).color(black));
    // Above the words, or below them near the top of the window.
    let side = if at[1] < 104.0 { Side::Bottom } else { Side::Top };
    let say = remarks::may(s).then(|| button("bar-comment", "Comment", "mod+alt+m", pic(&icons::COMMENT), |s, tx| { remarks::start(s, tx); }));
    let bar = row().key("bar").anchored_rect(at, side, Align::Center, 10.0).px(4.0).py(4.0).gap(1.0).radius(8.0).fill(t.over)
        .shadow(6.0, 24.0, rune::Color::BLACK.alpha(0.27)).role("toolbar").label("Format")
        .transition(Transition::none());
    // All that somebody who can't write here can do.
    if s.locked() {
        return bar.child(row().key("bar-comment").h(t.tall(32.0)).px(10.0).gap(8.0).items_center().radius(6.0).hover_fill(rune::Color::WHITE.alpha(0.14)).role("button").label("Comment")
            .help_keys(crate::keys::caps("mod+alt+m")).preserve_focus_on_press(true).on_press(|s: &mut App, tx: &mut Tx| { remarks::start(s, tx); })
            .child(pic(&icons::COMMENT)).child(text("Comment").font(theme::UI_ON).color(t.on_over)));
    }
    bar.child(button("bar-bold", "Bold", "mod+b", word("B", theme::BAR_BOLD), |s, tx| mark(s, Mark::Bold, tx)))
        .child(button("bar-italic", "Italic", "mod+i", word("i", theme::BAR_ITALIC), |s, tx| mark(s, Mark::Italic, tx)))
        .child(button("bar-mark", "Highlight", "mod+shift+h", letter, |s, tx| mark(s, highlight(), tx)))
        .child(button("bar-link", "Link", "mod+k", pic(&icons::LINK), editor::open_link))
        .child(button("bar-heading", "Heading", "mod+alt+1", pic(&icons::HEAD), |s, tx| kind(s, Kind::Heading, tx)))
        .child(button("bar-quote", "Quote", "mod+alt+7", pic(&icons::QUOTE), |s, tx| kind(s, Kind::Quote, tx)))
        .children(say)
}

fn mark(s: &mut App, m: Mark, tx: &mut Tx) {
    s.doc.toggle_mark(m, tx.clock());
    done(s, tx);
}

fn kind(s: &mut App, k: Kind, tx: &mut Tx) {
    s.doc.set_kind(k, tx.clock());
    done(s, tx);
}

fn done(s: &mut App, tx: &mut Tx) {
    s.changed(tx);
    place(s, tx);
}

// The menu.

fn slash_menu(s: &App, m: &Slash, at: [f32; 4], t: Theme) -> El {
    let rows = found(s, &m.word).into_iter().enumerate().map(|(i, item)| {
        menu::item(format!("slash{i}"), item.1, item.0, t).chosen(i == m.pick)
            .el().preserve_focus_on_press(true).on_press(move |s: &mut App, tx: &mut Tx| choose(s, i, tx))
    });
    float(t).anchored_rect(at, Side::Bottom, Align::Start, 6.0).w(236.0).role("listbox").label("Insert")
        .child(short(s, at, t, col().w_full().children(rows)))
}

fn float(t: Theme) -> El {
    menu::float(t).key("slash")
}

/// Between the line and the keyboard of a phone there is room for a few, and in a low window for what fits above or below.
fn short(s: &App, at: [f32; 4], t: Theme, rows: El) -> El {
    // Above, the buttons of a Mac have to stay free.
    let room = (s.window.get().1 - at[1] - at[3] - 30.0).max(at[1] - 76.0);
    let most = if t.phone { 232.0 } else { room.max(120.0) };
    col().key("slash-rows").w_full().max_h(most).scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge().child(rows)
}

/// As wide as it should be, or as the screen lets it.
fn wide(s: &App, w: f32) -> f32 {
    w.min(s.window.get().0 - 20.0)
}

/// Everybody that `@` can stand for.
fn people_menu(s: &App, m: &Slash, f: &Found, at: [f32; 4], t: Theme) -> El {
    let press = |i: usize, r: menu::Row| r.chosen(i == m.pick).el().preserve_focus_on_press(true).on_press(move |s: &mut App, tx: &mut Tx| choose(s, i, tx));
    let space = s.open.as_ref().and_then(|h| s.shared(h.space));
    let guest = |p: i64| space.is_some_and(|x| x.people.iter().any(|q| q.id == p && q.role == crate::sync::wire::Role::Guest));
    let team = f.team.iter().map(|p| {
        let name = if s.is_me(*p) { s.me().map_or("You".into(), |m| m.name.clone()) } else { s.called(*p) };
        menu::item("", &icons::USER, name, t).face(crate::people::mark(s, *p, 22.0)).end(if s.is_me(*p) { "You" } else if guest(*p) { "Guest" } else { "In this space" })
    });
    let cards = f.notes.iter().filter_map(|id| s.note(*id)).map(|h| {
        menu::item("", &icons::USER, title(h), t).face(who::face(h, 22.0)).end(h.card.as_ref().map_or("", |c| c.does.as_str()))
    });
    let new = f.new.as_ref().map(|w| menu::item("", &icons::NEW, format!("Add \u{201c}{w}\u{201d} to People"), t));
    let rows = team.chain(cards).chain(new).enumerate().map(|(i, r)| press(i, r).key(format!("slash{i}"))).collect::<Vec<_>>();
    float(t).anchored_rect(at, Side::Bottom, Align::Start, 6.0).w(wide(s, 300.0)).role("listbox").label("Name somebody").child(short(s, at, t, col().w_full().children(rows)))
}

fn notes_menu(s: &App, m: &Slash, f: &Found, at: [f32; 4], t: Theme) -> El {
    if f.at {
        return people_menu(s, m, f, at, t);
    }
    let press = |i: usize, r: menu::Row| r.chosen(i == m.pick).el().preserve_focus_on_press(true)
        .on_press(move |s: &mut App, tx: &mut Tx| choose(s, i, tx));
    let heads = f.notes.iter().filter_map(|id| s.notes.iter().find(|h| h.id == *id));
    let rows = heads.enumerate().map(|(i, h)| press(i, menu::item(format!("slash{i}"), &icons::NOTES, title(h), t).end(s.place_name(h))));
    let n = f.notes.len();
    let new = f.new.as_ref().map(|w| press(n, menu::item(format!("slash{n}"), &icons::NEW, format!("New note \u{201c}{w}\u{201d}"), t)));
    float(t).anchored_rect(at, Side::Bottom, Align::Start, 6.0).w(wide(s, 320.0)).role("listbox").label("Link to a note")
        .child(short(s, at, t, col().w_full().children(rows).children(new)))
}

/// Links to row `i` of the menu, in place of `len` typed bytes.
fn link(s: &mut App, m: &Slash, i: usize, len: usize, tx: &mut Tx) {
    let Some(f) = &m.notes else { return };
    if let Some(p) = f.team.get(i) {
        return if f.task { give(s, m.at, len, *p, tx) } else { name(s, m.at, len, *p, tx) };
    }
    let i = i - f.team.len();
    let to = match (f.notes.get(i), &f.new) {
        (Some(id), _) => *id,
        (None, Some(name)) => {
            let name = name.clone();
            if f.at { who::make(s, &name) } else { links::make(s, &name) }
        }
        _ => return,
    };
    let Some(words) = s.notes.iter().find(|h| h.id == to).map(|h| title(h).to_owned()) else { return };
    (s.slash, s.hang) = (None, None);
    s.doc.insert_link(m.at, len, &words, links::address(to), tx.clock());
    editor::after(s, None, tx);
}

/// `@Teo` in any other line, which tells them about it.
fn name(s: &mut App, at: Pos, len: usize, who: i64, tx: &mut Tx) {
    let to = crate::mention::To { who, by: s.me().map_or(0, |m| m.id), at: crate::when::now() };
    let words = format!("@{}", s.called(who));
    (s.slash, s.hang) = (None, None);
    s.doc.insert_link(at, len, &words, to.address(), tx.clock());
    s.who.quiet = Some(at);
    editor::after(s, None, tx);
}

/// `@Teo ` in a task, which says who it is for. The line goes on, with a day or without.
fn give(s: &mut App, at: Pos, len: usize, who: i64, tx: &mut Tx) {
    let name = if s.is_me(who) { s.me().map_or("me".into(), |m| m.name.clone()) } else { s.called(who) };
    (s.slash, s.hang) = (None, None);
    s.doc.select(Sel { anchor: at, head: Pos { id: at.id, at: at.at + len } }, false);
    s.doc.type_text(&format!("@{name} "), tx.clock());
    s.who.quiet = Some(at);
    editor::after(s, None, tx);
    crate::planned::follow(s, true);
}

fn choose(s: &mut App, i: usize, tx: &mut Tx) {
    let Some(m) = s.slash.take() else { return };
    if m.notes.is_some() {
        return link(s, &m, i, m.len(), tx);
    }
    let Some(puts) = found(s, &m.word).get(i).map(|x| x.2) else { return };
    match puts {
        Puts::Block(kind) => s.doc.insert_kind(m.at, m.len(), kind, tx.clock()),
        Puts::Inset(app) => {
            let kind = inset::new(s, app);
            s.doc.insert_kind(m.at, m.len(), kind, tx.clock());
        }
        Puts::Dash => {
            s.hang = None;
            return crate::dash::window::new(s, m.at, m.len(), tx);
        }
        Puts::Plug(n) => {
            s.hang = None;
            return crate::plug::view::insert(s, m.at, m.len(), n, tx);
        }
        Puts::Picture | Puts::File | Puts::Template | Puts::Words(_) => {
            let (id, at) = (m.at.id, m.at.at);
            s.doc.select(Sel { anchor: m.at, head: Pos { id, at: at + m.len() } }, false);
            let Puts::Words(w) = puts else {
                s.doc.delete_selection(tx.clock());
                s.hang = None;
                editor::after(s, None, tx);
                if matches!(puts, Puts::Template) { return crate::templates::open_here(s, tx) }
                return crate::pictures::choose(matches!(puts, Puts::Picture), tx);
            };
            s.doc.type_text(w, tx.clock());
            editor::after(s, None, tx);
            return follow(s, true, tx);
        }
    }
    s.hang = None;
    editor::after(s, None, tx);
}

/// A key while the menu is open. True when it was for the menu.
pub fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(n) = s.slash.as_ref().map(|m| m.rows(s)) else { return false };
    let Some(m) = &mut s.slash else { return false };
    if n == 0 || ev.mods.cmd || ev.mods.alt {
        return false;
    }
    match ev.key {
        Key::Down => m.pick = (m.pick + 1) % n,
        Key::Up => m.pick = (m.pick + n - 1) % n,
        Key::Enter | Key::Tab => {
            let i = m.pick;
            choose(s, i, tx);
        }
        Key::Escape => {
            s.who.quiet = m.notes.as_ref().is_some_and(|f| f.at).then_some(m.at);
            s.slash = None;
            place(s, tx);
        }
        _ => return false,
    }
    if let Some(m) = &s.slash {
        tx.scroll_into_view(format!("slash{}", m.pick));
    }
    true
}

/// The plus in the margin of an empty line opens the same menu.
pub fn plus(id: u64, t: Theme) -> El {
    // All of it fits in the margin of the narrowest page.
    el().key("plus").absolute(-27.0, 2.0).size(26.0, 26.0).radius(6.0).center().hover_fill(t.wash)
        .role("button").label("Insert").help("Insert").help_keys(["/"]).preserve_focus_on_press(true)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            s.doc.caret(id, 0);
            s.doc.type_text("/", tx.clock());
            s.changed(tx);
            follow(s, true, tx);
        })
        .child(icon(&icons::PLUS, 18.0).color(t.soft))
}

/// Whether a block is highlighted all over, for tests and pictures.
pub fn is_highlight(m: &Mark) -> bool {
    m.color_hex() == Some(HIGHLIGHT)
}

/// Keeps `Sel` and `Data` in one place for scenes that open these.
pub fn open_for_picture(s: &mut App, block: usize) {
    let line = Data::new(Kind::Text, "");
    s.doc.insert_after(block, line.clone(), 0.0);
    s.doc.select(Sel::caret(line.id, 0), false);
    s.doc.type_text("/", 0.0);
    s.slash = Some(Slash { at: Pos { id: line.id, at: 0 }, word: String::new(), pick: 0, notes: None });
    s.hang_stale = true;
}

/// The same for `@` and a few letters.
pub fn people_for_picture(s: &mut App, word: &str) {
    let line = Data::new(Kind::Text, "");
    s.doc.insert_after(1, line.clone(), 0.0);
    s.doc.select(Sel::caret(line.id, 0), false);
    s.doc.type_text(&format!("Ask @{word}"), 0.0);
    s.slash = Some(Slash { at: Pos { id: line.id, at: 4 }, word: word.into(), pick: 0, notes: Some(who::find(s, word, false)) });
    s.hang_stale = true;
}

/// The same for `[[` and a few letters.
pub fn notes_for_picture(s: &mut App, word: &str) {
    let line = Data::new(Kind::Text, "");
    s.doc.insert_after(1, line.clone(), 0.0);
    s.doc.select(Sel::caret(line.id, 0), false);
    s.doc.type_text(&format!("[[{word}"), 0.0);
    s.slash = Some(Slash { at: Pos { id: line.id, at: 0 }, word: word.into(), pick: 0, notes: Some(links::find(s, word)) });
    s.hang_stale = true;
}
