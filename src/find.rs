//! The search box: notes, folders and commands in one place.

use rune::{Color, El, Icon, Key, Span, TextEdit, Tx, col, el, icon, rich, row, text, text_input};

use crate::actions::{self, Action};
use crate::app::App;
use crate::apps::Id;
use crate::library::{Scope, title};
use crate::side::thousands;
use crate::spaces::Within;
use crate::store::{Drawn, Found, Hit};
use crate::theme::{self, Theme};
use crate::way::Sought;
use crate::{editor, icons, tags, ui, when, words};
use crate::ui::SoftEdge;

pub struct Find {
    pub edit: TextEdit,
    /// Counts what was typed; `answered` is the newest of those that came back.
    pub seq: u64,
    pub answered: u64,
    pub hits: Vec<Hit>,
    pub total: usize,
    /// Canvases with these words in their name or on them.
    pub drawn: Vec<Drawn>,
    pub drawn_total: usize,
    pub pick: usize,
    /// Enter was pressed before the answer was there.
    pub wait: bool,
    pub trouble: Option<String>,
    /// Looks in all spaces, not only the one that is shown.
    pub wide: bool,
    /// Notes with these words in the other spaces.
    pub others: usize,
    pub drawn_others: usize,
}

#[derive(Clone, Debug, PartialEq)]
enum Item {
    Head(&'static str),
    Hit(usize),
    Canvas(usize),
    Recent(u64),
    Folder(u64),
    Do(&'static Action),
    /// The page of a plugin, or one of its commands: its number, the command, and the words.
    Plug(u64, Option<String>, String),
    Theme(String),
    Tag(String, usize),
    Create(String),
    Space(Within),
    /// Looks in the other spaces too, which have this many more.
    Wide(usize, usize),
}


pub fn open(s: &mut App, tx: &mut Tx) {
    if s.find.is_some() {
        return;
    }
    // What was just written can be found too.
    s.save_now();
    editor::let_go(s);
    (s.menu, s.over) = (None, None);
    s.finds += 1;
    let mut edit = TextEdit::new("");
    edit.focused = true;
    s.find = Some(Find { edit, seq: s.finds, answered: s.finds, hits: Vec::new(), total: 0, drawn: Vec::new(), drawn_total: 0, pick: 0, wait: false, trouble: None, wide: false, others: 0, drawn_others: 0 });
    tx.focus_when_shown("find", false);
}

/// What it is about now, for the way back to it.
pub(crate) fn sought(f: &Find) -> Sought {
    Sought { words: f.edit.text.to_string(), pick: f.pick, wide: f.wide }
}

/// It is there again as somebody left it.
pub(crate) fn again(s: &mut App, x: Sought, tx: &mut Tx) {
    open(s, tx);
    let Some(f) = &mut s.find else { return };
    f.edit = TextEdit::new(&x.words);
    f.edit.focused = true;
    f.wide = x.wide;
    changed(s);
    if let Some(f) = &mut s.find { f.pick = x.pick }
    tx.scroll_into_view(format!("found{}", x.pick));
}

pub fn close(s: &mut App, tx: &mut Tx) {
    if s.find.take().is_some() {
        editor::take_back(s, tx);
    }
}

fn changed(s: &mut App) {
    let shown = s.shown();
    let Some(f) = &mut s.find else { return };
    s.finds += 1;
    (f.seq, f.pick, f.wait) = (s.finds, 0, false);
    if words::terms(&f.edit.text).is_empty() || f.edit.text.trim_start().starts_with('#') {
        f.answered = f.seq;
        take(f, Found::default());
    } else {
        s.saver.search(f.seq, &f.edit.text, if f.wide { crate::private::Shown::all() } else { shown });
    }
}

fn take(f: &mut Find, a: Found) {
    (f.hits, f.total, f.others, f.drawn, f.drawn_total, f.drawn_others) = (a.hits, a.total, a.others, a.drawn, a.drawn_total, a.drawn_others);
}

/// An answer from the notes on disk. True when it is for what is typed now.
pub fn found(s: &mut App, seq: u64, r: Result<Found, String>, tx: &mut Tx) -> bool {
    let draws = s.has_app(Id::Canvas);
    let Some(f) = s.find.as_mut().filter(|f| f.seq == seq) else { return false };
    f.answered = seq;
    match r {
        Ok(mut a) => {
            if !draws {
                (a.drawn, a.drawn_total, a.drawn_others) = (Vec::new(), 0, 0);
            }
            take(f, a);
            f.trouble = None;
        }
        Err(e) => {
            take(f, Found::default());
            f.trouble = Some(e);
        }
    }
    if std::mem::take(&mut f.wait) {
        let i = f.pick;
        choose(s, i, tx);
    }
    true
}

fn items(s: &App, f: &Find) -> Vec<Item> {
    let mut out = Vec::new();
    let terms = words::terms(&f.edit.text);
    if terms.is_empty() && !f.edit.text.trim_start().starts_with('#') {
        let recent: Vec<Item> = s.notes.iter().filter(|h| h.trashed.is_none() && s.shown().has(h.space)).take(5).map(|h| Item::Recent(h.id)).collect();
        if !recent.is_empty() {
            out.push(Item::Head("Recent"));
            out.extend(recent);
        }
        out.push(Item::Head("Commands"));
        out.extend(["notes_create", "task_create", "event_create", "card_create", "person_create", "projects_create", "folders_create", "spaces_create", "notes_quick"].into_iter()
            .filter_map(|id| actions::here(s).find(|a| a.id == id)).map(Item::Do));
        return out;
    }
    if f.edit.text.trim_start().starts_with('#') {
        let tags: Vec<Item> = s.find_tags(&f.edit.text).into_iter().take(12).map(|(t, n)| Item::Tag(t, n)).collect();
        if !tags.is_empty() {
            out.push(Item::Head("Tags"));
            out.extend(tags);
        }
        return out;
    }
    let all_in = |name: &str| terms.iter().all(|t| !words::find(name, std::slice::from_ref(t)).is_empty());
    let commands = actions::here(s).filter(|a| a.icon.is_some() && all_in(a.name) && (!s.phone.get() || crate::phone::has(a.id))).map(Item::Do);
    let switch = std::iter::once(Within::All).chain(s.all_spaces().map(Within::Only))
        .filter(|w| !s.spaces.is_empty() && *w != s.within && all_in(&switch_to(s, *w))).map(Item::Space);
    let plugs = s.plugs.added().flat_map(|p| {
        let (n, a) = (p.num(), &p.about);
        let page = a.page.then(|| Item::Plug(n, None, a.name.clone()));
        page.into_iter().chain(a.commands.iter().map(move |(id, name)| Item::Plug(n, Some(id.clone()), format!("{}: {name}", a.name))))
    }).filter(|i| matches!(i, Item::Plug(_, _, words) if all_in(words)));
    let commands: Vec<Item> = commands.chain(switch).chain(plugs).collect();
    let folders: Vec<Item> = s.folders.iter().filter(|f| s.shown().has(f.space) && all_in(&f.name)).take(6).map(|f| Item::Folder(f.id)).collect();
    // Not for one letter, which is in nearly every name.
    let themes: Vec<Item> = if terms.iter().all(|t| t.chars().count() < 2) { Vec::new() } else {
        s.prefs.themes().into_iter().filter(|p| all_in(&format!("Theme {}", p.name))).take(5).map(|p| Item::Theme(p.id)).collect()
    };
    let section = |name: &'static str, items: Vec<Item>, out: &mut Vec<Item>| if !items.is_empty() {
        out.push(Item::Head(name));
        out.extend(items);
    };
    let notes: Vec<Item> = (0..f.hits.len()).map(Item::Hit).collect();
    let mut canvases: Vec<Item> = (0..f.drawn.len()).map(Item::Canvas).collect();
    let named = f.drawn.first().is_some_and(|d| !d.name_marks.is_empty());
    // A note called that comes before a command, a note that only mentions it comes after.
    if f.hits.first().is_some_and(|h| !h.title_marks.is_empty()) {
        section("Notes", notes, &mut out);
        section("Canvases", std::mem::take(&mut canvases), &mut out);
        section("Folders", folders, &mut out);
        section("Commands", commands, &mut out);
        section("Themes", themes, &mut out);
    } else {
        section("Folders", folders, &mut out);
        if named {
            section("Canvases", std::mem::take(&mut canvases), &mut out);
        }
        section("Commands", commands, &mut out);
        section("Themes", themes, &mut out);
        section("Notes", notes, &mut out);
        section("Canvases", canvases, &mut out);
    }
    if f.others + f.drawn_others > 0 {
        out.push(Item::Wide(f.others, f.drawn_others));
    }
    out.push(Item::Create(f.edit.text.trim().to_owned()));
    out
}

fn switch_to(s: &App, w: Within) -> String {
    match w {
        Within::All => "Switch to Everything".into(),
        Within::Only(id) => format!("Switch to {}", s.space_name(id)),
    }
}

fn choose(s: &mut App, i: usize, tx: &mut Tx) {
    let Some(f) = &mut s.find else { return };
    if f.answered != f.seq {
        f.wait = true;
        return;
    }
    let Some(f) = &s.find else { return };
    let Some(item) = items(s, f).into_iter().filter(|i| !matches!(i, Item::Head(_))).nth(i) else { return };
    let note = match &item {
        Item::Hit(i) => f.hits.get(*i).map(|h| h.id),
        Item::Recent(id) => Some(*id),
        _ => None,
    };
    let canvas = if let Item::Canvas(i) = &item { f.drawn.get(*i).map(|d| (d.id, d.thing)) } else { None };
    if matches!(item, Item::Wide(..)) {
        if let Some(f) = &mut s.find {
            f.wide = true;
        }
        return changed(s);
    }
    // Only a note has its way back over it, and a command isn't somewhere.
    let from = s.find.as_ref().map(sought).filter(|_| !matches!(item, Item::Do(_) | Item::Plug(_, Some(_), _) | Item::Theme(_) | Item::Space(_)));
    close(s, tx);
    if let Some(from) = from {
        if let (Some(id), true) = (note, s.phone.get()) { s.trail.found(id, from.clone()) }
        crate::way::leave_from(s, Some(from), note.is_none(), tx);
        return crate::way::as_one(s, |s| to(s, item, note, canvas, tx));
    }
    to(s, item, note, canvas, tx);
}

fn to(s: &mut App, item: Item, note: Option<u64>, canvas: Option<(u64, Option<u64>)>, tx: &mut Tx) {
    if let Some(id) = note {
        // The list goes where the note can be seen in it.
        if let Some(space) = s.note(id).map(|h| h.space) {
            s.reach(space);
        }
        let shown = s.rows.iter().any(|r| matches!(r, crate::library::Row::Note(n) if s.notes[*n].id == id));
        if !shown {
            s.look_in(Scope::All);
        }
        s.open_note(id);
        tx.scroll_into_view(format!("n{id:x}"));
    }
    if let Some((id, thing)) = canvas {
        crate::apps::canvas::go(s, id, thing, tx);
    }
    match item {
        Item::Folder(id) => s.go(Scope::Folder(id)),
        Item::Do(a) => {
            (a.run)(s, tx);
        }
        Item::Plug(n, None, _) => crate::plug::open(s, n, tx),
        Item::Plug(n, Some(c), _) => crate::plug::command(s, n, &c, tx),
        Item::Tag(t, _) => s.go(Scope::Tag(tags::fixed(&t))),
        Item::Theme(id) => s.set_prefs(|p, system| p.choose(&id, system)),
        Item::Create(name) => s.create(&name, tx),
        Item::Space(w) => s.enter(w),
        _ => {}
    }
}

fn key(s: &mut App, k: Key, tx: &mut Tx) -> bool {
    let Some(f) = &s.find else { return false };
    let n = items(s, f).iter().filter(|i| !matches!(i, Item::Head(_))).count();
    let Some(f) = &mut s.find else { return false };
    match k {
        Key::Down if n > 0 => f.pick = (f.pick + 1) % n,
        Key::Up if n > 0 => f.pick = (f.pick + n - 1) % n,
        Key::Escape => {
            close(s, tx);
            return true;
        }
        _ => return false,
    }
    tx.scroll_into_view(format!("found{}", f.pick));
    true
}

pub fn view(s: &App, t: Theme, win: (f32, f32)) -> Option<El> {
    let f = s.find.as_ref()?;
    let hint = match s.within {
        Within::Only(_) if !f.wide && t.phone => format!("Search in {}", s.within_name()),
        Within::Only(_) if !f.wide => format!("Search in {} or type a command", s.within_name()),
        _ if t.phone => "Search notes".into(),
        _ => "Search notes or type a command".into(),
    };
    let field = text_input(&f.edit, theme::UI_FIND).key("find").grow(1.0).min_w(0.0).h_full().align_y(rune::Align::Center).color(t.ink).single_line().caret(t.accent, t.selection)
        .placeholder(hint.clone(), t.soft).label(hint)
        .on_edit_opt(|s: &mut App| s.find.as_mut().map(|f| &mut f.edit))
        .on_input_change(|s: &mut App, _| changed(s))
        .on_input_key(|s: &mut App, ev, tx| !ev.mods.cmd && !ev.mods.shift && key(s, ev.key.clone(), tx))
        .on_submit(|s: &mut App, tx| if let Some(i) = s.find.as_ref().map(|f| f.pick) { choose(s, i, tx) });
    let terms = words::terms(&f.edit.text);
    let mut n = 0;
    let all = items(s, f);
    let rows: Vec<El> = all.iter().map(|item| {
        if let Item::Head(name) = item {
            return row().w_full().h(30.0).px(9.0).items_center().child(text(*name).font(theme::UI_SMALL).color(t.soft));
        }
        let i = n;
        n += 1;
        line(s, t, f, item, &terms).key(format!("found{i}")).fill(if i == f.pick { t.chosen } else { Color::TRANSPARENT })
            .hover_fill(t.chosen).radius(8.0).role("option").a11y_selected(i == f.pick).preserve_focus_on_press(true)
            .on_press(move |s: &mut App, tx: &mut Tx| choose(s, i, tx))
    }).collect();
    let count = if let Some(e) = &f.trouble {
        format!("Searching didn\u{2019}t work: {e}")
    } else if f.edit.text.trim_start().starts_with('#') {
        if all.is_empty() { format!("No tag called \u{201c}{}\u{201d}", f.edit.text.trim()) } else { String::new() }
    } else if terms.is_empty() {
        String::new()
    } else if f.answered != f.seq && f.hits.is_empty() {
        "Searching".into()
    } else {
        let place = if s.within == Within::All || f.wide { String::new() } else { format!(" in {}", s.within_name()) };
        let canvases = many(f.drawn_total, "canvas", "canvases");
        match f.total {
            0 if f.drawn_total > 0 => format!("{canvases}{place}"),
            0 => format!("No notes found{place}"),
            n if f.drawn_total > 0 => format!("{} and {canvases}{place}", many(n, "note", "notes")),
            1 => format!("1 note{place}"),
            n if n > f.hits.len() => format!("{} notes{place}, the best {} shown", thousands(n), f.hits.len()),
            n => format!("{n} notes{place}"),
        }
    };
    let hint = |k: &'static str, what: &'static str| {
        row().gap(6.0).items_center()
            .child(el().px(5.0).h(20.0).min_w(20.0).radius(5.0).center().border(1.0, t.line).child(text(k).font(theme::UI_SMALL).color(t.ink)))
            .child(text(what).font(theme::UI_SMALL).color(t.soft))
    };
    let wide = 620.0_f32.min(win.0 - if t.phone { 24.0 } else { 32.0 });
    // Near the top, so that the keyboard doesn't cover what was found.
    let top = if t.phone { s.room.get().top + 8.0 } else { (win.1 * 0.11).floor() };
    let hair = || el().w_full().h(1.0).fill(t.hair);
    let shade = Color::BLACK.alpha(if t.dark { 0.58 } else { 0.18 });
    let sheet = col().key("find-box").instant_changes().w(wide).radius(16.0).fill(t.lift).border(1.0, if t.dark { t.line } else { t.hair })
        .shadow(14.0, 44.0, Color::BLACK.alpha(if t.dark { 0.6 } else { 0.18 })).role("dialog").label("Search")
        .modal_tx(true, close)
        .child(row().w_full().h(52.0).px(16.0).gap(12.0).items_center().child(icon(&icons::SEARCH, 18.0).color(t.soft)).child(field))
        .child(hair())
        .child(col().key("find-list").w_full().max_h(if t.phone { (win.1 - top - 106.0 - s.room.get().bottom).max(80.0) } else { (win.1 - top - 130.0).clamp(120.0, 432.0) }).scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge()
            .child(col().w_full().px(6.0).py(6.0).role("listbox").children(rows)))
        .child(hair())
        .child(row().w_full().h(38.0).px(16.0).gap(16.0).items_center()
            .child(text(count).font(theme::UI_SMALL).color(t.soft).grow(1.0).min_w(0.0).truncate())
            .children((!t.phone).then(|| row().gap(16.0).child(hint("\u{2191} \u{2193}", "Move")).child(hint("\u{21b5}", "Open")).child(hint("Esc", "Close"))))
            .children(t.phone.then(|| ui::plain(t, "find-close", "Close").h(38.0).mr(-14.0).on_press(close))));
    Some(el().key("find-shade").absolute(0.0, 0.0).w(win.0).h(win.1).fill(shade)
        .child(sheet.absolute(((win.0 - wide) / 2.0).floor(), top)))
}

fn many(n: usize, one: &str, more: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{} {more}", thousands(n)) }
}

fn marked(s: &str, at: &[std::ops::Range<usize>], t: Theme) -> El {
    rich(s.to_owned(), at.iter().map(|r| Span::new(r.start, r.end).bg(t.mark, 1.0)).collect())
}

/// On a phone a line has room for few words, so it begins shortly before the first one that was looked for.
fn near(s: &str, at: &[std::ops::Range<usize>]) -> (String, Vec<std::ops::Range<usize>>) {
    let first = at.first().map_or(0, |r| r.start);
    let Some(from) = s.get(..first).filter(|b| b.chars().count() > 20).and_then(|b| b.char_indices().rev().filter(|(i, c)| c.is_whitespace() && b[*i..].chars().count() > 8).map(|(i, c)| i + c.len_utf8()).next()) else { return (s.to_owned(), at.to_vec()) };
    let lead = "\u{2026} ";
    (format!("{lead}{}", &s[from..]), at.iter().map(|r| r.start - from + lead.len()..r.end - from + lead.len()).collect())
}

fn line(s: &App, t: Theme, f: &Find, item: &Item, terms: &[String]) -> El {
    let base = |i: &'static Icon, h: f32| row().w_full().h(h).px(9.0).gap(12.0).items_center().child(icon(i, 16.0).color(t.soft));
    let quiet = |s: String| text(s).font(theme::UI_SMALL).color(t.soft).max_w(150.0).truncate();
    let one = |i: &'static Icon, name: &str, end: String| {
        base(i, if t.phone { 48.0 } else { 36.0 }).label(name.to_owned())
            .child(marked(name, &words::find(name, terms), t).font(theme::UI).color(t.ink).grow(1.0).min_w(0.0).truncate()).child(quiet(end))
    };
    let folder = |id: u64| s.note(id).map(|h| if f.wide { s.space_name(h.space) } else { s.place_name(h) }.to_owned()).unwrap_or_default();
    match item {
        Item::Hit(i) => {
            let h = &f.hits[*i];
            let name = if h.title.trim().is_empty() { "Untitled" } else { h.title.as_str() };
            let marks = if h.title.trim().is_empty() { &[][..] } else { &h.title_marks };
            let (words, at) = if t.phone { near(&h.line, &h.line_marks) } else { (h.line.clone(), h.line_marks.clone()) };
            base(&icons::NOTES, if t.phone { 56.0 } else { 48.0 }).label(name.to_owned())
                .child(col().grow(1.0).min_w(0.0)
                    .child(marked(name, marks, t).font(theme::UI_ON).color(t.ink).w_full().truncate())
                    .children((!h.line.is_empty()).then(|| marked(&words, &at, t).font(theme::UI_SMALL).color(t.soft).w_full().truncate())))
                .child(quiet(folder(h.id)))
        }
        Item::Canvas(i) => {
            let d = &f.drawn[*i];
            // Its folder, as with a note, or its space when that isn't clear.
            let place = s.canvas(d.id).map(|c| match c.folder {
                Some(x) if !f.wide => s.folder_name(Some(x)).to_owned(),
                _ if (s.within == Within::All || f.wide) && !s.spaces.is_empty() => s.space_name(c.space).to_owned(),
                _ => String::new(),
            }).unwrap_or_default();
            base(&icons::CANVAS, match (d.line.is_empty(), t.phone) { (true, false) => 36.0, (true, true) => 48.0, (false, false) => 48.0, (false, true) => 56.0 }).label(d.name.clone())
                .child(col().grow(1.0).min_w(0.0)
                    .child(marked(&d.name, &d.name_marks, t).font(theme::UI_ON).color(t.ink).w_full().truncate())
                    .children((!d.line.is_empty()).then(|| marked(&d.line, &d.line_marks, t).font(theme::UI_SMALL).color(t.soft).w_full().truncate())))
                .child(quiet(place))
        }
        Item::Recent(id) => {
            let h = s.notes.iter().find(|h| h.id == *id);
            one(&icons::NOTES, h.map_or("", title), h.map(|h| when::short(h.edited, when::now(), s.offset)).unwrap_or_default())
        }
        Item::Folder(id) => one(s.folder_icon(*id), s.folder_name(Some(*id)), match s.folder(*id).and_then(|f| f.space) {
            Some(x) if s.within == Within::All => s.space_name(Some(x)).to_owned(),
            _ => String::new(),
        }),
        Item::Do(a) => match Id::of(a.part).filter(|id| !s.has_app(*id) && a.id == id.info().opens) {
            Some(id) => one(a.icon.unwrap_or(&icons::KEYS), &format!("Add {}", id.info().name), String::new()),
            None => one(a.icon.unwrap_or(&icons::KEYS), a.name, if t.phone { String::new() } else { s.keys.words(a.id) }),
        },
        Item::Plug(n, _, words) => one(s.plugs.by(*n).and_then(|p| crate::pieces::icon(&p.about.icon)).unwrap_or(&icons::PLUG), words, "Plugin".into()),
        Item::Tag(tag, n) => base(&icons::TAG, if t.phone { 48.0 } else { 36.0 }).label(format!("#{tag}"))
            .child(tags::hash(t, tag, true).grow(1.0)).child(quiet(tags::many(*n))),
        Item::Theme(id) => {
            let name = s.prefs.palette(id).map(|p| p.name).unwrap_or_default();
            one(&icons::PALETTE, &name, if s.palette().id == *id { "In use".into() } else { String::new() })
        }
        Item::Create(name) => {
            let words = format!("Create \u{201c}{name}\u{201d}");
            base(&icons::PLUS, if t.phone { 48.0 } else { 36.0 }).label(words.clone()).child(text(words).font(theme::UI).color(t.ink).grow(1.0).min_w(0.0).truncate())
        }
        Item::Space(w) => one(match w {
            Within::All => &icons::LAYERS,
            Within::Only(None) => &icons::USER,
            Within::Only(_) => &icons::PEOPLE,
        }, &switch_to(s, *w), String::new()),
        Item::Wide(n, c) => one(&icons::LAYERS, "Search all spaces", match (*n, *c) {
            (n, 0) => many(n, "more note", "more notes"),
            (0, c) => many(c, "more canvas", "more canvases"),
            (n, c) => format!("{} more", thousands(n + c)),
        }),
        Item::Head(_) => el(),
    }
}

#[cfg(test)]
mod tests {
    use super::near;

    #[test]
    fn a_line_begins_near_what_was_found() {
        let s = "Pavle is asking the traffic consultant for a number we can d\u{e9}fend, and the number is 40";
        for word in ["Pavle", "consultant", "d\u{e9}fend", "40"] {
            let i = s.find(word).unwrap();
            let (line, at) = near(s, &[i..i + word.len()]);
            assert_eq!(&line[at[0].clone()], word);
            assert!(line[..at[0].start].chars().count() <= 24, "{line}");
        }
        let long = "x".repeat(300);
        assert_eq!(near(&long, &[200..203]).1, [200..203]);
        assert_eq!(near("", &[]).0, "");
    }
}
