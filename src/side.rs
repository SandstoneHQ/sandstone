//! The sidebar: search, new note, the Inbox, all notes and the folders.

use rune::{Color, El, Icon, Tx, col, el, hex, icon, row, text};

use crate::app::App;
use crate::library::Scope;
use crate::popup::{self, At, Naming};
use crate::spaces::Within;
use crate::theme::{self, Theme};
use crate::drag::{self, What};
use crate::sections::{self, Line};
use crate::{account, apps, find, icons, looks, picks, share, shelf, spaces, tags};
use crate::list::tool;
use crate::ui::SoftEdge;

pub fn view(s: &App, t: Theme) -> El {
    let search = row().key("search").h(32.0).grow(1.0).min_w(0.0).px(9.0).gap(8.0).items_center().radius(8.0).fill(t.field)
        .border(1.0, t.line).hover_fill(t.field_hover).role("button").label("Search").focusable(true).focus_ring(2.0, 1.0, t.ink)
        .on_press(find::open)
        .child(icon(&icons::SEARCH, 16.0).color(t.soft))
        .child(text("Search").font(theme::UI).color(t.soft).grow(1.0))
        .child(text(s.keys.words("notes_search")).font(theme::UI_SMALL).color(t.soft));
    let top = col().w_full().px(10.0).pt(if s.lights.get() > 0.0 { crate::app::UNDER_LIGHTS } else { 10.0 }).pb(10.0).gap(8.0).child(spaces::switcher(s, t))
        .child(row().w_full().gap(6.0).child(search).child(new_button(s, t)));
    let rows = rows(s, t);
    let busy = crate::agents::view::busy(s, t).filter(|_| s.trouble.is_none());
    let foot = row().key("foot").w_full().h(44.0).pl(19.0).pr(10.0).gap(4.0).items_center()
        .child(match s.updates.as_ref().and_then(|u| u.ready.as_ref()).filter(|_| s.trouble.is_none()) {
            _ if busy.is_some() => busy.unwrap_or_else(el),
            Some(v) => row().grow(1.0).min_w(0.0).child(renew(t, v)),
            None => row().grow(1.0).min_w(0.0).child(account::foot(s, t)),
        })
        .children(crate::news::bell(s, t))
        .child(crate::agents::view::plug(s, t))
        .child(tool("themes", &icons::PALETTE, "Themes", t).help_keys(s.keys.caps("go_themes")).on_press(looks::open));
    col().key("side").instant_changes().w(s.shown_widths.get().side).h_full()
        .child(s.moves_window(top))
        .child(col().key("side-scroll").w_full().grow(1.0).min_h(0.0).scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge().scroll_drag_auto_scroll(rune::DragAutoScroll::default().on_pointer_drag(true)).child(rows))
        .children(picks::bar(s, t, false))
        .children(crate::bring::view::progress(s, t))
        .children(crate::safe::notice(s, t).or_else(|| crate::count::notice(s, t)))
        .children(crate::tell::line(s, t))
        .child(foot)
}

/// The way to a page that isn't a list of notes.
pub(crate) fn page(s: &App, t: Theme, key: &'static str, i: &'static rune::Icon, name: &'static str, to: apps::Page) -> El {
    let on = s.apps.page == to && !t.phone;
    let r = frame(t, key.into()).role("button").label(name).focusable(true).focus_ring(2.0, -2.0, t.ink)
        .on_press(move |s: &mut App, tx: &mut Tx| s.visit(to, tx))
        .child(icon(i, t.pic()).color(if on || t.phone { t.ink } else { t.soft })).child(text(name).font(if on { theme::UI_ON } else { t.ui() }).color(t.ink).grow(1.0));
    if on { r.fill(t.chosen) } else { r.hover_fill(t.wash) }
}

/// Everything between the search and the foot.
pub fn rows(s: &App, t: Theme) -> El {
    let count = |n: usize| if n == 0 { String::new() } else { thousands(n) };
    let asked = share::asked(s).next().is_some();
    col().w_full().px(if t.phone { 0.0 } else { 10.0 })
        .children(asked.then(|| el().w_full().pb(12.0).child(share::invites(s, t, true))))
        .child(crate::today::side(s, t))
        .child(place(s, t, "side-inbox", &icons::INBOX, "Inbox", &count(s.in_inbox), Scope::Inbox))
        .child(place(s, t, "side-all", &icons::NOTES, "All notes", "", Scope::All))
        .child(crate::project::side(s, t))
        .children(s.shown_spaces().into_iter().flat_map(|space| {
            std::iter::once(heading(s, t, space)).chain(s.lines(space).into_iter().map(|l| match l {
                Line::Folder(id, depth) => folder(s, t, id, depth),
                Line::Section(id) => sections::view(s, t, id),
            }))
        }))
        .children((s.shown_spaces().len() == 1 && s.lines(s.shown_spaces()[0]).is_empty()).then(|| {
            popup::quiet_row("first-folder", &icons::NEWF, "New folder", t)
                .on_press(|s: &mut App, tx: &mut Tx| popup::name_folder(s, None, None, At::Key("first-folder".into()), tx))
        }))
        .child(apps::side(s, t))
        .children((!s.tags.is_empty()).then(|| tag_list(s, t)))
        .children((s.in_trash > 0 || s.scope == Scope::Trash).then(|| {
            el().w_full().pt(16.0).child(place(s, t, "side-trash", &icons::TRASH, "Trash", "", Scope::Trash))
        }))
}

/// A new version is here. It also starts by itself the next time the app opens, so this can wait.
fn renew(t: Theme, version: &str) -> El {
    row().key("renew").h(28.0).px(8.0).gap(8.0).items_center().radius(8.0).hover_fill(t.wash).role("button").label("Restart to update")
        .help(format!("Sandstone {version} is ready")).focusable(true).focus_ring(2.0, -2.0, t.ink).on_press(crate::update::restart)
        .child(icon(&icons::RENEW, 14.0).color(t.soft)).child(text("Restart to update").font(theme::UI_SMALL).color(t.ink))
}

pub fn new_button(s: &App, t: Theme) -> El {
    el().key("new").size(32.0, 32.0).radius(8.0).center().fill(t.ink).hover_fill(t.ink.alpha(0.85))
        .role("button").label("New note").help("New note").help_keys(s.keys.caps("notes_create")).focusable(true).focus_ring(2.0, 1.0, t.ink)
        .on_press(|s: &mut App, tx: &mut Tx| s.new_note(tx))
        .child(icon(&icons::NEW, 17.0).color(t.paper))
}

pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A row of the sidebar, or of the library on a phone.
pub fn frame(t: Theme, key: String) -> El {
    let r = row().key(key).w_full().items_center();
    if t.phone { r.h(44.0).gap(12.0).radius(4.0).press_fill(t.wash) } else { r.h(30.0).mb(2.0).px(9.0).gap(9.0).radius(8.0) }
}

fn base(s: &App, t: Theme, key: String, i: &'static Icon, tint: Option<Color>, name: &str, depth: usize, scope: Scope) -> El {
    // A phone doesn't show the list beside this, so nothing here is the one that is open.
    let picked = matches!(scope, Scope::Folder(id) if s.picks.ids.contains(&id));
    let on = picked || (s.picks.list || !s.picks.any()) && s.scope == scope && s.with_list() && !t.phone;
    let to = s.drop_on == Some(scope);
    let r = frame(t, key);
    let mut r = if t.phone { r.pl(depth as f32 * 18.0) } else { r.pl(9.0 + depth as f32 * shelf::STEP) }
        .role("button").label(name.to_owned()).focusable(true).focus_ring(2.0, -2.0, t.ink)
        .on_press(move |s: &mut App, tx: &mut Tx| if let Scope::Folder(id) = scope { picks::press(s, id, tx) } else { picks::done(s); s.go(scope) })
        .child(icon(i, t.pic()).color(tint.unwrap_or(if on || t.phone { t.ink } else { t.soft })))
        .child(text(name.to_owned()).font(if on { theme::UI_ON } else { t.ui() }).color(t.ink).grow(1.0).min_w(0.0).truncate());
    r = if on || to { r.fill(t.chosen) } else { r.hover_fill(t.wash) };
    if to {
        r = r.border(1.5, t.ink);
    }
    r
}

fn place(s: &App, t: Theme, key: &str, i: &'static Icon, name: &str, count: &str, scope: Scope) -> El {
    let el = base(s, t, key.into(), i, None, name, 0, scope);
    if count.is_empty() { el } else { el.child(text(count.to_owned()).font(t.ui_small()).color(t.soft)) }
}

fn tag_list(s: &App, t: Theme) -> El {
    let some = s.side_tags();
    let shown = some.len();
    let tags = some.into_iter().map(|tag| {
        let to = Scope::Tag(tags::fixed(tag));
        let name = tag.to_owned();
        let on = s.scope == to && s.notes_page() && !t.phone;
        el().key(format!("side-tag-{tag}")).h(if t.phone { 40.0 } else { 26.0 }).px(if t.phone { 9.0 } else { 7.0 }).radius(6.0).center().max_w(200.0).role("button").label(format!("#{tag}"))
            .fill(if on { t.chosen } else { Color::TRANSPARENT }).hover_fill(if on { t.chosen } else { t.wash })
            .focusable(true).focus_ring(2.0, -2.0, t.ink).on_press(move |s: &mut App| s.go(to)).child(tags::hash(t, tag, on))
            .on_secondary_press(move |s: &mut App, p, tx| popup::open(s, popup::Menu::Tag { id: 0, tag: name.clone(), at: At::Point([p.x, p.y]) }, tx))
    });
    let n = s.tags.len();
    // Where every tag is already there, the window is for their names, and for what is pinned.
    let all = if n <= shown { "Edit tags".into() } else { format!("All {} tags", thousands(n)) };
    col().w_full().pt(16.0)
        .child(row().w_full().h(28.0).px(if t.phone { 0.0 } else { 9.0 }).items_center().child(text("Tags").font(theme::UI_LABEL).color(t.soft)))
        .child(row().w_full().px(if t.phone { 0.0 } else { 2.0 }).ml(if t.phone { -9.0 } else { 0.0 }).flex_wrap().gap(1.0).children(tags))
        .child(row().w_full().px(2.0).child(el().key("all-tags").h(t.tall(28.0)).px(if t.phone { 0.0 } else { 7.0 }).radius(6.0).center().hover_fill(t.wash).role("button").label(all.clone())
            .focusable(true).focus_ring(2.0, -2.0, t.ink).on_press(tags::open).child(text(all).font(t.ui()).color(t.ink))))
}

/// Over the folders of a space: its name when there are others beside it.
fn heading(s: &App, t: Theme, space: spaces::Id) -> El {
    if shelf::name_height(s, space) == 0.0 {
        return el().key(shelf::name_key(space)).w_full();
    }
    let name = if s.within == Within::All && !s.spaces.is_empty() { s.space_name(space) } else { "Folders" };
    let add = space.map_or_else(|| "add-folder".to_owned(), |id| format!("add-folder{id:x}"));
    let at = add.clone();
    let r = row().key(shelf::name_key(space)).w_full().items_center().radius(8.0).hover_group();
    let mut r = if t.phone { r.h(44.0).mt(shelf::above(true)) } else { r.h(shelf::NAME).mt(shelf::ABOVE).pl(9.0).pr(4.0) };
    // Beside a space of several, who they are.
    let people = space.filter(|_| t.phone && s.others_in(space) > 0 && s.within == Within::All)
        .map(|id| tool(format!("people{id:x}"), &icons::PEOPLE, "People", t).on_press(move |s: &mut App, tx: &mut Tx| share::open_people(s, id, tx)));
    if s.drop_space == Some(space) {
        r = r.fill(t.chosen).border(1.5, t.ink);
    }
    r.child(text(name.to_owned()).font(theme::UI_LABEL).color(t.soft).grow(1.0).min_w(0.0).truncate())
        .children(people)
        .child(el().key(add).size(t.tall(24.0), t.tall(24.0)).mr(if t.phone { -12.0 } else { 0.0 }).radius(6.0).center().hover_fill(t.chosen).group_opacity(if t.phone { 1.0 } else { 0.0 }, 1.0)
            .role("button").label("New folder").help("New folder").focusable(true).focus_ring(2.0, 0.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| popup::name(s, Naming::New { parent: None, space, section: None }, At::Key(at.clone()), tx))
            .child(icon(&icons::PLUS, t.pic()).color(t.soft)))
}

fn folder(s: &App, t: Theme, id: u64, depth: usize) -> El {
    let Some(f) = s.folder(id) else { return el() };
    let tint = f.color.as_deref().and_then(hex);
    let mut r = base(s, t, format!("folder{id:x}"), s.folder_icon(id), tint, &f.name, depth, Scope::Folder(id))
        .on_secondary_press(move |s: &mut App, p, tx| picks::menu(s, id, At::Point([p.x, p.y]), tx))
        .on_key(move |s: &mut App, ev, tx| shelf::on_key(s, id, ev, tx));
    r = drag::source(t, r, What::Folder(id), move |s| if s.picks.has_folder(id) { s.picks.words() } else { s.folder_name(Some(id)).to_owned() });
    if s.gap.is_none_or(|g| g.under != Some(id)) && s.hand.as_ref().is_some_and(|h| matches!(h.what, What::Folder(f) if s.path(id).contains(&f))) {
        r = r.opacity(0.4);
    }
    if let Some(g) = s.gap.filter(|g| g.under == Some(id) || (g.under.is_none() && g.space == s.around(f.space) && s.lines(g.space).first() == Some(&Line::Folder(id, depth)))) {
        let y = if g.under.is_some() { shelf::row_h(t.phone) - if t.phone { 1.0 } else { 2.0 } } else { -2.0 };
        let from = shelf::from(t.phone, g.depth);
        r = r.child(el().key("gap").absolute(from, y).w(s.shown_widths.get().side - if t.phone { 40.0 } else { 20.0 } - from).h(2.0).radius(1.0).fill(t.accent));
    }
    if s.has_children(id) {
        let open = s.unfolded.contains(&id);
        r = r.pr(if t.phone { 0.0 } else { 5.0 }).expanded(open).child(
            el().key(format!("fold{id:x}")).size(t.tall(20.0), t.tall(20.0)).mr(if t.phone { -14.0 } else { 0.0 }).radius(5.0).center().hover_fill(t.chosen)
                .role("button").label(if open { "Close folder" } else { "Open folder" })
                .on_press(move |s: &mut App| s.fold(id))
                .child(icon(&icons::CHEV, if t.phone { 18.0 } else { 14.0 }).color(t.soft).rotate(if open { std::f32::consts::FRAC_PI_2 } else { 0.0 })));
    }
    r
}
