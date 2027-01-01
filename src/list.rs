//! The list of notes in the open folder.

use rune::{El, GrowthSpec, ScrollSpec, Spring, Tx, col, el, icon, row, text};

use crate::app::App;
use crate::apps::canvas::place;
use crate::library::{Row, Scope, title};
use crate::popup::{self, At, Menu};
use crate::theme::{self, Theme};
use crate::drag::{self, What};
use crate::{actions, icons, picks, pictures, side, tags, trash, when};

const HEAD_H: f32 = 32.0;
/// A folder in the open one, over its notes. And on a phone.
const FOLDER_H: f32 = 34.0;
const PHONE_FOLDER_H: f32 = 48.0;
const NOTE_H: f32 = 80.0;
/// And on a phone.
const PHONE_H: f32 = 92.0;

fn height(s: &App, i: usize) -> f32 {
    match s.rows.get(i) {
        Some(Row::Head(_)) => HEAD_H,
        Some(Row::Folder(..) | Row::More(..)) => if s.phone.get() { PHONE_FOLDER_H } else { FOLDER_H },
        Some(Row::Canvas(_)) => place::row_h(s.phone.get(), is_last(s, i)),
        _ => (if s.phone.get() { PHONE_H } else { NOTE_H }) + 2.0,
    }
}

/// The last canvas before something else, which gets more room under it.
fn is_last(s: &App, i: usize) -> bool { !matches!(s.rows.get(i + 1), Some(Row::Canvas(_))) }

/// A square button with an icon.
pub fn tool(key: impl Into<String>, i: &'static rune::Icon, name: impl Into<String>, t: Theme) -> El {
    let name: String = name.into();
    let (w, h) = if t.phone { (42.0, 44.0) } else { (32.0, 30.0) };
    el().key(key.into()).w(w).h(h).radius(8.0).center().hover_fill(t.wash).press_fill(t.chosen)
        .role("button").label(name.clone()).help(name).focusable(true).focus_ring(2.0, 0.0, t.ink)
        .child(icon(i, if t.phone { 20.0 } else { 17.0 }).color(t.soft))
}

/// Keeps a button lit while its menu is open.
pub fn lit(b: El, on: bool, t: Theme) -> El {
    if on { b.fill(t.wash).expanded(true) } else { b }
}

pub fn view(s: &App, t: Theme, side_hidden: bool) -> El {
    let menu = match s.scope {
        Scope::Folder(id) => Some(tool("folder-menu", &icons::MORE, "Folder", t)
            .on_press(move |s: &mut App, tx: &mut Tx| popup::open(s, Menu::Folder { id, at: At::Key("folder-menu".into()) }, tx))),
        Scope::Tag(tag) => Some(tool("tag-menu", &icons::MORE, "Change this tag", t).on_press(move |s: &mut App, tx: &mut Tx| tags::open_at(s, tag, tx))),
        _ => None,
    };
    let pad = if menu.is_some() || side_hidden { 10.0 } else { 18.0 };
    let head = row().key("list-head").w_full().items_center();
    let head = if t.phone { head.h(52.0).pl(6.0).pr(if menu.is_some() { 6.0 } else { 20.0 }).child(crate::phone::back_button(s, t)) } else { s.moves_window(head.h(48.0).pl(s.beside_lights(side_hidden, 18.0)).pr(pad).gap(8.0)) };
    let head = head.child(text(if let Scope::Tag(tag) = s.scope { format!("#{tag}") } else { s.scope_name().to_owned() }).font(if t.phone { theme::UI_WIDE } else { theme::UI_HEAD }).color(t.ink).grow(1.0).min_w(0.0).truncate())
        // Everything is in the folders inside it, which say how much is in them.
        .children((s.listed > 0 || s.rows.is_empty()).then(|| text(side::thousands(s.listed)).font(t.ui_small()).color(t.soft)))
        .children(trash::button(s, t))
        .children(crate::project::back(s, t))
        .children(menu)
        .children((side_hidden && !t.phone).then(|| side::new_button(s, t)));
    let note_h = if t.phone { PHONE_H } else { NOTE_H };
    let rows = col().key("rows").w_full().px(if t.phone { 10.0 } else { 8.0 }).pb(if t.phone { crate::phone::end(s) } else { 0.0 })
        .growth(GrowthSpec { spring: Spring::NONE, ..GrowthSpec::default() })
        .scroll_anchor_off_top().virtual_rows(s.rows.len(), note_h, |s: &App, i| match s.rows.get(i) {
            Some(Row::Note(n)) => format!("n{:x}", s.notes[*n].id).into(),
            Some(Row::Head(h)) => format!("g{h}").into(),
            Some(Row::Folder(f, _)) => format!("in{f:x}").into(),
            Some(Row::More(..)) => "gmore".into(),
            Some(Row::Canvas(c)) => format!("c{c:x}").into(),
            None => String::new().into(),
        }, move |s: &App, i| match s.rows.get(i) {
            Some(Row::Note(n)) => note(s, t, i, *n),
            Some(Row::Head(h)) => row().w_full().h(HEAD_H).px(10.0).items_center().child(text(*h).font(theme::UI_SMALL).color(t.soft)),
            // The list gives its own name to what is outermost in a row.
            Some(Row::Folder(f, n)) => col().w_full().child(folder(s, t, *f, *n)),
            Some(Row::More(f, n)) => col().w_full().child(more(t, *f, *n)),
            Some(Row::Canvas(c)) => place::line(s, t, *c, is_last(s, i)),
            None => el(),
        })
        .virtual_rows_version(s.rows_version)
        .virtual_row_estimates(height)
        .virtual_row_estimates_version(s.rows_version);
    let views = if let Scope::Folder(id) = s.scope { if s.is_template(Some(id)) { crate::templates::list_button(s, t, id) } else { crate::apps::views(s, t, id, false) } } else { None }.map(|v| el().w_full().px(if t.phone { 20.0 } else { 18.0 }).pb(if t.phone { 12.0 } else { 10.0 }).child(v));
    // Everything over the notes stays, so the line that shows that they go on under it is below all of it.
    let line = if s.list_under && !s.rows.is_empty() { t.hair } else { rune::Color::TRANSPARENT };
    let top = col().key("list-top").w_full().child(head).children(views).children(crate::project::strip(s, t)).children(trash::note(s, t)).children(t.phone.then(|| picks::bar(s, t, true)).flatten())
        .child(el().key("list-line").w_full().h(1.0).fill(line));
    let list = col().key("list").instant_changes().w(s.shown_widths.get().list).h_full().border_sides([0.0, if t.phone { 0.0 } else { 1.0 }, 0.0, 0.0], t.hair).child(top);
    if s.rows.is_empty() {
        return list.child(empty(s, t));
    }
    list.child(col().key("list-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false })
        .on_scroll_offset_state(|s: &mut App, at, tx| {
            let under = at.offset[1] > 2.0;
            if std::mem::replace(&mut s.list_under, under) == under { tx.live_only() }
        }).always_bounce_y(t.phone).child(rows)).children((!t.phone).then(|| picks::bar(s, t, true)).flatten().map(|b| b.border_sides([1.0, 0.0, 0.0, 0.0], t.hair)))
        // The sidebar has it when there is one.
        .children((side_hidden && !t.phone && !s.drawer).then(|| crate::safe::notice(s, t).or_else(|| crate::count::notice(s, t))).flatten().map(|b| b.pb(10.0)))
}

fn empty(s: &App, t: Theme) -> El {
    if s.notes.is_empty() && s.sync.held.dark && s.scope != Scope::Trash {
        return col().w_full().grow(1.0).items_center().pt(120.0).px(24.0).gap(4.0)
            .child(text("Your notes are locked").font(theme::UI_ON).color(t.ink))
            .child(text("Approve this device to see them.").font(theme::UI).color(t.soft).w_full().wrap().align(rune::Align::Center))
            .child(crate::ui::outline(t, "empty-let-in", "Approve").mt(12.0).on_press(|s: &mut App, tx: &mut Tx| crate::safe::open(s, crate::safe::Step::Door, tx)));
    }
    let never = s.notes.is_empty() && s.sync.away && s.me().is_some();
    if (s.arriving() || never) && s.scope != Scope::Trash {
        let (words, more) = if never { ("You are offline", "Your notes download when you are online again.") } else { ("Getting your notes", "You can keep writing.") };
        return col().w_full().grow(1.0).items_center().pt(120.0).px(24.0).gap(4.0)
            .child(text(words).font(theme::UI_ON).color(t.ink))
            .child(text(more).font(theme::UI).color(t.soft));
    }
    // Beside the list on a computer, and instead of it on a phone.
    if t.phone && s.scope == Scope::All && crate::editor::begins(s) { return crate::editor::begin(s, t) }
    let (words, new) = match s.scope {
        Scope::Trash => ("Trash is empty", false),
        Scope::All => ("No notes here yet", true),
        Scope::Inbox => ("Inbox is empty", true),
        Scope::Folder(_) => ("No notes in this folder", true),
        Scope::Tag(_) => ("No notes with this tag", true),
    };
    let make = new.then(|| {
        el().key("empty-new").h(t.tall(34.0)).px(if t.phone { 18.0 } else { 14.0 }).radius(8.0).center().border(1.0, t.line).hover_fill(t.wash)
            .role("button").label("New note").focusable(true).focus_ring(2.0, 1.0, t.ink)
            .on_press(|s: &mut App, tx: &mut Tx| s.new_note(tx))
            .child(text("New note").font(theme::UI_ON).color(t.ink))
    });
    // The menu of a folder has it too, but nobody looks for it there.
    let project = match s.scope {
        Scope::Folder(id) => s.folder(id).filter(|f| f.project.is_none() && !f.templates && s.may_change_folder(f)).map(|_| {
            col().w_full().max_w(300.0).pt(26.0).px(20.0).gap(12.0).items_center()
                .child(text("A project has a due date, and a page with its tasks and what is late.").font(theme::UI).color(t.soft).w_full().wrap().align(rune::Align::Center))
                .child(crate::ui::outline_with(t, "empty-project", &crate::icons::FLAG, "Turn into a project").on_press(move |s: &mut App, tx: &mut Tx| crate::project::turn(s, id, tx)))
        }),
        _ => None,
    };
    // It scrolls where there is no room for all of it, as on a phone that is held sideways.
    let all = col().w_full().items_center().pt(if s.window.get().1 < 480.0 { 20.0 } else if t.phone { 84.0 } else { 120.0 }).pb(if t.phone { crate::phone::end(s) } else { 24.0 }).gap(14.0)
        .child(text(words).font(theme::UI_ON).color(t.ink)).children(make).children(project);
    col().key("list-empty").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(all)
}

/// A folder in the one that is open. A press goes there, and a note can be dropped on it.
fn folder(s: &App, t: Theme, id: u64, n: usize) -> El {
    let name = s.folder_name(Some(id)).to_owned();
    let color = s.folder(id).and_then(|f| f.color.as_deref()).and_then(rune::hex).unwrap_or(t.soft);
    let onto = s.drop_on == Some(Scope::Folder(id));
    let r = line(t, format!("into{id:x}")).label(match n { 0 => name.clone(), 1 => format!("{name}, 1 note"), n => format!("{name}, {} notes", side::thousands(n)) }).help("Open this folder")
        .on_press(move |s: &mut App| s.go(Scope::Folder(id)))
        .on_secondary_press(move |s: &mut App, p, tx| popup::open(s, Menu::Folder { id, at: At::Point([p.x, p.y]) }, tx))
        .child(icon(s.folder_icon(id), 16.0).color(color))
        .child(text(name).font(t.ui()).color(t.ink).grow(1.0).min_w(0.0).truncate())
        .children((n > 0).then(|| text(side::thousands(n)).font(theme::UI_SMALL).color(t.soft)))
        .child(icon(&icons::CHEV, 14.0).color(t.soft));
    if onto { r.fill(t.chosen) } else { r }
}

/// The folders that don't stand there, because they are many.
fn more(t: Theme, id: u64, n: usize) -> El {
    line(t, "into-more".into()).label(format!("Show {n} more folders"))
        .on_press(move |s: &mut App| { s.all_inside = Some(id); s.relist() })
        .child(icon(&icons::MORE, 16.0).color(t.soft)).child(text(format!("Show {n} more folders")).font(t.ui()).color(t.soft))
}

fn line(t: Theme, key: String) -> El {
    row().key(key).w_full().h(if t.phone { PHONE_FOLDER_H } else { FOLDER_H }).px(10.0).gap(10.0).items_center().radius(8.0).hover_fill(t.wash).press_fill(t.chosen)
        .role("button").focusable(true).focus_ring(2.0, -2.0, t.ink)
}

fn note(s: &App, t: Theme, i: usize, n: usize) -> El {
    let Some(h) = s.notes.get(n) else { return el() };
    let id = h.id;
    // On a phone the open one is on another screen. While some are chosen only those look like it.
    let lit = |id: u64| if s.picks.list && s.picks.any() { s.picks.notes.contains(&id) } else { s.chosen() == Some(id) && !t.phone && s.notes_page() };
    let chosen = |r: Option<&Row>| matches!(r, Some(Row::Note(n)) if s.notes.get(*n).is_some_and(|h| lit(h.id)));
    let on = lit(id);
    let name = title(h);
    let new = s.news.fresh.get(&id).filter(|_| h.trashed.is_none());
    let top = row().w_full().h(if t.phone { 22.0 } else { 20.0 }).gap(12.0).items_center()
        .children(new.map(|_| el().key("new").w(8.0).ml(-1.0).mr(-5.0).child(crate::news::dot(t))))
        .child(text(name.to_owned()).font(t.ui_strong()).color(t.ink).grow(1.0).min_w(0.0).truncate())
        .child(text(when::short(h.trashed.unwrap_or(h.edited), when::now(), s.offset)).font(theme::UI_SMALL).color(t.soft));
    let does = h.card.as_ref().map_or("", |c| c.does.as_str());
    let words = text(match (h.preview.as_str(), does) { ("", "") => "No words yet", ("", does) => does, (words, _) => words })
        .font(t.ui_small()).color(t.soft).w_full().max_lines(2);
    let words = match h.picture {
        Some(f) => row().w_full().gap(12.0).items_start().child(el().grow(1.0).min_w(0.0).child(words)).child(pictures::small(s, t, f)),
        None => words,
    };
    let tall = if t.phone { PHONE_H } else { NOTE_H };
    let mut el = col().w_full().h(tall).px(10.0).py(if t.phone { 13.0 } else { 10.0 }).gap(2.0).radius(8.0)
        .role("button").label(if let Some(f) = new { format!("{name}, changed by {}", s.called(f.by)) } else { name.to_owned() }).focusable(true).focus_ring(2.0, -2.0, t.ink)
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if picks::press_note(s, id, tx) { return }
            // Return on the note that is open already goes on to its words.
            if tx.by_keys() && s.open.as_ref().is_some_and(|h| h.id == id) && s.press_next.is_none() {
                actions::write(s, tx);
            } else {
                crate::way::to_note(s, id, true, tx);
                s.open_note(id);
            }
        })
        .on_secondary_press(move |s: &mut App, p, tx| picks::note_menu(s, id, At::Point([p.x, p.y]), tx))
        .child(top).child(words);
    let words = name.to_owned();
    el = drag::source(t, el, What::Note(id), move |s| if s.picks.has_note(id) { s.picks.words() } else { words.clone() });
    if on {
        el = el.fill(t.chosen);
    } else {
        el = if t.phone { el.press_fill(t.wash) } else { el.hover_fill(t.wash) };
        if matches!(s.rows.get(i + 1), Some(Row::Note(_))) && !chosen(s.rows.get(i + 1)) {
            el = el.child(rune::el().absolute(10.0, tall).w(s.shown_widths.get().list - if t.phone { 40.0 } else { 37.0 }).h(1.0).fill(t.hair));
        }
    }
    col().w_full().h(tall + 2.0).child(el)
}
