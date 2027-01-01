//! The page: draws the open note and turns keys, the mouse and the clipboard into edits of
//! [`Doc`](crate::doc::Doc). Each block is a Rune text field in a virtual list, so only the blocks
//! near the window are laid out. What crosses from one field to the next is done here.

use rune::{
    CaretStyle, ClipboardContent, Color, Cursor, DragAutoScroll, El, GrowthSpec, Icon, InputCause, InputPress, Key, KeyEvent, Mark,
    PointerEvent, RichStyle, ScrollSpec, Span, Spring, TextEdit, TextHighlight, Tx, col, el, icon, row, text, text_input,
};

use crate::plan::Plan;
use crate::app::{App, LinkBar, Under};
use crate::apps::inset;
use crate::doc::{Block, Cause, Data, Kind, Pos, Sel, highlight};
use crate::spaces::Within;
use crate::theme::{self, BOX_W, Theme};
use crate::library::{Scope, title};
use crate::list::{lit, tool};
use crate::popup::{self, At, Menu};
use crate::code::Part;
use crate::sync::wire::Level;
use crate::{carry, drag, clip, code, details, files, format, icons, links, past, pictures, remarks, seek, share, tables, trash, vim, web, when, planned};

static TICK: Icon = Icon {
    name: "tick",
    view: 18.0,
    body: r#"<path d="M4.9 9.4 7.7 12.1 13.1 6.2" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

pub fn row_key(id: u64) -> String {
    format!("b{id:x}")
}

pub fn field_key(id: u64) -> String {
    format!("f{id:x}")
}

// Drawing.

/// The bar above the page: where the note is, and what can be done with it.
fn bar(s: &App, t: Theme, narrow: bool, dim: f32) -> El {
    let panel = tool("panel", &icons::PANEL, "Show or hide sidebars", t).help_keys(s.keys.caps("go_panels"))
        .on_press(move |s: &mut App| if narrow && s.hide < 2 { s.drawer = !s.drawer } else { s.next_panels() })
        .children(crate::news::hidden(s, t, narrow));
    let start = s.beside_lights(s.bar_first(), 10.0);
    let bar = row().key("note-bar").instant_changes().w_full().h(48.0).pl(start).pr(10.0).gap(4.0).items_center().child(panel.opacity(dim));
    let bar = s.moves_window(bar);
    let pane = if s.pane.get() > 0.0 { s.pane.get() } else { 900.0 };
    let bar = bar.children(crate::way::button(s, t, pane).map(|b| b.opacity(dim)));
    let Some(h) = &s.open else { return bar };
    let id = h.id;
    let mut path = h.folder.map(|f| s.path(f)).unwrap_or_default();
    // Long names give way before the buttons do, and with little room only the note's own folder shows.
    let little = pane < if crate::way::width(s, pane) > 0.0 { 520.0 } else { 400.0 };
    if little && path.len() > 1 {
        path.drain(..path.len() - 1);
    }
    // The space it is in comes first, unless it is Personal.
    let space = h.space.filter(|_| h.trashed.is_none() && !little);
    let parts = path.len().max(1) + usize::from(space.is_some());
    let chip = vim::chip(s, t);
    // What the right side takes: the buttons, who else is here, and what a guest may do.
    let may = s.allowed(id, h.space, h.folder);
    let taken = start - 10.0 + crate::way::width(s, pane) + if chip.is_some() { 340.0 } else { 190.0 } + crate::beside::faces_width(s, pane < 520.0) + remarks::width(s) + if may == Level::Edit { 0.0 } else if pane < 520.0 { 30.0 } else { 95.0 };
    let most = ((pane - taken) / parts as f32 - 24.0).clamp(34.0, 180.0);
    let mut left = row().shrink().min_w(0.0).gap(4.0).items_center().opacity(dim);
    let crumb = |key: String, name: &str| {
        el().key(key).h(26.0).min_w(0.0).shrink().px(6.0).radius(6.0).center().hover_fill(t.wash).role("button").label(name.to_owned())
            .focusable(true).focus_ring(2.0, 0.0, t.ink).child(text(name.to_owned()).font(theme::UI).color(t.soft).min_w(0.0).max_w(most).truncate())
    };
    if h.trashed.is_some() {
        left = left.child(text(trash::said(h)).font(theme::UI).color(t.soft).px(6.0).min_w(0.0).shrink().truncate())
            .child(el().key("put-back").h(28.0).shrink_by(0.0).px(10.0).radius(8.0).center().border(1.0, t.line).hover_fill(t.wash)
                .role("button").label("Put back").focusable(true).focus_ring(2.0, 0.0, t.ink)
                .on_press(move |s: &mut App, tx: &mut Tx| s.put_back(id, tx))
                .child(text("Put back").font(theme::UI_ON).color(t.ink)));
    } else {
        let last = path.len().saturating_sub(1);
        if let Some(x) = space {
            left = left.child(crumb("crumb-space".into(), s.space_name(space)).on_press(move |s: &mut App| {
                s.enter(Within::Only(Some(x)));
                s.go(Scope::All);
            })).child(text("/").font(theme::UI).color(t.soft));
        }
        // The folders around it can be opened. Its own opens the list of places to move it to.
        for f in &path[..last] {
            let f = *f;
            left = left.child(crumb(format!("crumb{f:x}"), s.folder_name(Some(f))).on_press(move |s: &mut App| s.go(Scope::Folder(f))))
                .child(text("/").font(theme::UI).color(t.soft));
        }
        left = left.child(crumb("crumb".into(), s.home_of(h)).help("Move to folder").help_keys(s.keys.caps("notes_move"))
            .on_press(move |s: &mut App, tx: &mut Tx| popup::move_note(s, id, At::Key("crumb".into()), tx)));
    }
    if s.under == Under::Title && pane >= if chip.is_some() { 640.0 } else { 480.0 } {
        left = left.child(text("/").font(theme::UI).color(t.soft)).child(el().key("bar-title").h(26.0).px(6.0).min_w(0.0).radius(6.0).center().hover_fill(t.wash)
            .role("button").label("Back to the top").help("Back to the top").focusable(true).focus_ring(2.0, 0.0, t.ink)
            .on_press(|_: &mut App, tx: &mut Tx| tx.scroll_to_y("page", 0.0))
            .child(text(title(h).to_owned()).font(theme::UI_ON).color(t.ink).max_w((pane - taken - parts as f32 * 90.0).clamp(80.0, 260.0)).truncate()));
    }
    // The mode is what you look for while writing, so it never fades.
    let left = row().grow(1.0).min_w(0.0).gap(4.0).items_center().children((chip.is_none() || pane >= 440.0).then_some(left)).children(chip);
    let bar = if s.under == Under::Nothing { bar } else { bar.border_sides([0.0, 0.0, 1.0, 0.0], t.hair.alpha(t.hair.a * dim)) };
    let aa = el().key("look").w(32.0).h(30.0).radius(8.0).center().hover_fill(t.wash).press_fill(t.chosen)
        .role("button").label("How the page looks").help("How the page looks").focusable(true).focus_ring(2.0, 0.0, t.ink)
        .on_press(|s: &mut App, tx: &mut Tx| popup::open(s, Menu::Look, tx))
        .child(text("Aa").font(theme::UI_STRONG).color(t.soft));
    let past = tool("past-open", &icons::CLOCK, "Older versions", t).help_keys(s.keys.caps("notes_versions")).preserve_focus_on_press(true).on_press(past::open);
    let more = tool("more", &icons::MORE, "More", t)
        .on_press(|s: &mut App, tx: &mut Tx| popup::open(s, Menu::More { at: At::Key("more".into()) }, tx));
    let share = share::button(s, t, pane < 520.0).filter(|_| h.trashed.is_none());
    let only = (may != Level::Edit).then(|| if pane < 520.0 {
        el().size(24.0, 30.0).center().role("img").label(share::can(may)).help(share::can(may)).child(icon(&icons::EYE, 17.0).color(t.soft))
    } else {
        el().child(text(share::can(may)).font(theme::UI_SMALL).color(t.soft).px(6.0))
    });
    bar.child(left).child(row().gap(4.0).items_center().opacity(dim).children(crate::beside::faces(s, t, pane < 520.0)).children(remarks::button(s, t)).children(only).children(share).child(lit(aa, matches!(s.menu, Some(Menu::Look)), t))
        .children(h.trashed.is_none().then(|| lit(past, s.past.is_some(), t))).child(lit(more, matches!(s.menu, Some(Menu::More { .. })), t)))
}

/// Whether there is no note in the spaces that show, and this person may write one.
pub fn begins(s: &App) -> bool {
    let spaces = s.shown_spaces();
    !s.notes.iter().any(|h| h.trashed.is_none() && spaces.contains(&h.space)) && s.may_add(s.new_space(), s.new_goes_to())
}

/// What a space with nothing in it can begin with.
pub fn begin(s: &App, t: Theme) -> El {
    let home = s.new_space();
    // Who is in a space is for whoever owns it. Your own has nobody else in it.
    let invite = home.filter(|id| s.can_sync() && s.owns(Some(*id)) && !s.is_private(Some(*id)));
    let first = |key, i, name, about| crate::ui::first(t, key, i, name, about);
    col().w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(row().w_full().justify_center().px(if t.phone { 8.0 } else { 24.0 }).pt(if t.phone { 28.0 } else { 72.0 }).pb(if t.phone { crate::phone::end(s) } else { 40.0 }).child(col().w_full().max_w(460.0).gap(2.0)
        .child(text("Nothing here yet").font(theme::UI_BIG).color(t.ink).role("heading").px(12.0))
        .child(text("Begin with one of these.").font(theme::UI_LINE).color(t.soft).px(12.0).pb(12.0))
        .child(first("begin-note", &icons::NOTES, "Write a note", "It is saved as you type.").on_press(|s: &mut App, tx: &mut Tx| s.new_note(tx)))
        .child(first("begin-project", &icons::FLAG, "Start a project", "Something to finish, with a due date, tasks and a page that shows what is late.")
            .on_press(move |s: &mut App, tx: &mut Tx| popup::name(s, popup::Naming::NewProject(home), At::Key("begin-project".into()), tx)))
        .child(first("begin-import", &icons::DOWNLOAD, "Import notes", "From Notion, Evernote, Obsidian and others.").on_press(|s: &mut App, tx: &mut Tx| crate::bring::open(s, tx)))
        .children(invite.map(|id| first("begin-people", &icons::INVITE, "Invite people", "Everybody you invite sees what is in this space.").on_press(move |s: &mut App, tx: &mut Tx| share::open_people(s, id, tx))))))
}

/// Where a note would be, before one is chosen. On a phone there is no list beside it with New note over it.
fn nothing(s: &App, t: Theme) -> El {
    let spaces = s.shown_spaces();
    let any = s.notes.iter().any(|h| h.trashed.is_none() && spaces.contains(&h.space));
    let here = s.may_add(s.new_space(), s.new_goes_to());
    let notes = s.rows.iter().any(|r| matches!(r, crate::library::Row::Note(_)));
    // On a phone, and where the list is empty, there is nothing to choose from.
    let words = match (any, !notes || t.phone, here) {
        (true, true, _) if !t.phone && s.rows.iter().any(|r| matches!(r, crate::library::Row::Folder(..))) => if here { "The notes are in the folders inside this one. Open one of them, or write a new note here." } else { "The notes are in the folders inside this one. Open one of them." },
        (true, false, true) => "Choose one from the list, or write a new one.",
        (true, false, false) => "Choose one from the list.",
        (true, true, true) => "Write a new one, or open one from another folder.",
        (true, true, false) => "Open one from another folder.",
        // Only somebody who can't write here sees this. The others get what to begin with.
        (false, ..) => "You can read here. Notes show up when somebody writes one.",
    };
    if begins(s) { return begin(s, t) }
    col().w_full().grow(1.0).center().px(24.0).pb(if t.phone { 60.0 } else { 90.0 }).child(col().w_full().max_w(340.0).items_center().gap(6.0)
        .child(icon(&icons::NOTES, 26.0).color(t.soft)).child(text(if any { "No note is open" } else { "No notes yet" }).font(theme::UI_PART).color(t.ink).pt(8.0))
        .child(text(words).font(theme::UI).color(t.soft).w_full().wrap().align(rune::Align::Center))
        .children((here && t.phone).then(|| el().pt(12.0).child(crate::ui::outline(t, "nothing-new", "New note").help_keys(s.keys.caps("new_note")).on_press(|s: &mut App, tx: &mut Tx| s.new_note(tx))))))
}

/// When it was edited, and how long it takes to read if that is more than a moment.
fn about(s: &App) -> String {
    let Some(h) = &s.open else { return String::new() };
    let day = when::short(h.edited, when::now(), s.offset);
    let day = if day == "Yesterday" { "yesterday".into() } else { day };
    let day = match s.news.by(h.id) { Some(by) => format!("{day} by {}", s.called(by)), None => day };
    // Counted by letters, six to a word, which is quick enough to do on every keystroke.
    let letters: usize = s.doc.blocks().iter().map(|b| b.edit.text.as_bytes().iter().filter(|b| (**b as i8) >= -0x40).count()).sum();
    let minutes = letters / (6 * 230);
    if minutes > 2 { format!("Edited {day}, {minutes} min read") } else { format!("Edited {day}") }
}

/// The note gives up the keyboard to something that opens over it, but keeps its caret.
pub fn let_go(s: &mut App) {
    s.slash = None;
    s.hang = None;
    s.letters = 0;
    if let Some(e) = s.doc.focus().and_then(|id| s.doc.edit_mut(id)) {
        e.focused = false;
    }
}

/// Done writing: keys do things now, and `actions::write` goes back to where the caret was.
pub fn leave(s: &mut App, tx: &mut Tx) {
    if s.peek.is_some() { return crate::peek::close(s, tx) }
    let_go(s);
    vim::left(s);
    s.left = true;
    tx.blur();
}

/// And gets it back, unless nobody was writing.
pub fn take_back(s: &mut App, tx: &mut Tx) {
    if s.left {
        return;
    }
    if let Some(sel) = s.doc.selection() {
        s.doc.select(sel, false);
        tx.focus(field_key(sel.head.id), false);
        format::place(s, tx);
    }
}

/// The same when what had the keyboard goes away, which would hand it to the nearest line of the note.
pub fn take_back_after(s: &mut App, tx: &mut Tx) {
    if s.left { tx.blur() } else { take_back(s, tx) }
}

pub fn view(s: &App, t: Theme, narrow: bool, dim: f32) -> El {
    let bar = if t.phone { crate::phone::note_bar(s, t) } else { bar(s, t, narrow, dim) };
    let page = paper(s, t);
    let page = if t.phone { crate::phone::page(page) } else { page };
    col().key("main").grow(1.0).min_w(0.0).h_full().child(bar).child(page).children(if t.phone { crate::phone::tools(s, t) } else { None }).children(seek::view(s, t))
}

/// The note itself, without what is over it.
pub fn paper(s: &App, t: Theme) -> El {
    // What was here goes at once. Fading out it would stand over the words of the next one.
    let paper = if s.open.is_some() { page(s, t) } else { nothing(s, t).key("no-note") };
    paper.transition_motion(rune::Anim::INSTANT, rune::Anim::INSTANT)
}

fn page(s: &App, t: Theme) -> El {
    // Blocks take their new places at once: easing them would trail behind the typing.
    let page = col().key("page").instant_changes().w_full().min_h(0.0).fill(t.paper);
    // Over an app it is as tall as what is in it.
    let page = match s.peek.is_some() && !t.phone { true => page.max_h(crate::peek::tall(s)), false => page.grow(1.0) };
    let page = page
        .scroll(ScrollSpec { stick_bottom: false })
        .on_scroll_offset_state(move |s: &mut App, at, tx| {
            let y = at.offset[1];
            s.page_y = y;
            let under = if y > 28.0 + t.words(Kind::Title).line_height { Under::Title } else if y > 2.0 { Under::Some } else { Under::Nothing };
            let same = std::mem::replace(&mut s.under, under) == under;
            // What is dragged stays at the pointer while the page moves below it.
            crate::beside::place(s, tx);
            remarks::place(s, tx);
            if s.carry.is_some() { drag::look(s, tx) } else if s.hang.is_some() { format::place(s, tx) } else if same { tx.live_only() }
        })
        .on_pointer_move_local(drag)
        .accepts_files(|_| true)
        .on_drop_move(|_: &mut App, ev, tx| {
            pictures::aim(ev.window_x, ev.window_y, tx);
            tx.live_only();
        })
        .on_drop_hover(|s: &mut App, over, _| if !over && let Some(d) = &mut s.dropping { d.1 = false })
        .on_drop_files(pictures::dropped)
        .scroll_drag_auto_scroll(DragAutoScroll::default().on_pointer_drag(true));
    let trouble = s.trouble.as_ref().map(|m| {
        row().w_full().px(18.0).py(10.0).fill(t.wash).child(text(m.as_str()).font(theme::UI).color(t.ink))
    });
    let Some(body) = body(s, t) else {
        return page.children(trouble);
    };
    let tail = el().key("tail").label("Write at the end").w_full().h(if t.phone { (s.window.get().1 * 0.5).max(200.0) } else if s.peek.is_some() { 96.0 } else { 320.0 }).cursor(Cursor::Text).on_press(|s: &mut App, tx: &mut Tx| {
        if s.reads() {
            return;
        }
        s.picked = None;
        if let Some(b) = s.doc.blocks().last() {
            if b.kind.fixed() {
                let id = b.id;
                s.doc.add_line_after(id, tx.clock());
                return after(s, None, tx);
            }
            let (id, at) = (b.id, b.edit.text.len());
            s.doc.caret(id, at);
            after(s, None, tx);
        }
    });
    page.children(trouble).children(crate::templates::bar(s, t)).child(col().w_full().items_center().pt(if t.phone || s.peek.is_some() { 8.0 } else { 28.0 }).child(body).children(crate::templates::offer(s, t)).children(links::mentioned(s, t)).child(tail))
}

/// The title and the words under it.
pub fn body(s: &App, t: Theme) -> Option<El> {
    let (n, shape, note) = (s.doc.len(), s.doc.shape(), s.open.as_ref()?.id);
    Some(col().key(format!("note{note:x}")).w_full().max_w(t.page_w()).px(t.pad())
        // A virtual list has to be one of Rune's growth stacks, which ease rows to a new height.
        .growth(GrowthSpec { spring: Spring::NONE, ..GrowthSpec::default() })
        .virtual_rows(n, 48.0, |s: &App, i| s.doc.blocks().get(i).map(|b| row_key(b.id)).unwrap_or_default().into(), move |s: &App, i| block(s, t, i))
        .virtual_rows_version(shape)
        .virtual_row_estimates(move |s: &App, i| height_guess(s, t, i))
        .virtual_row_estimates_version(shape))
}

/// A little under what a block will measure, for the scroll bar until it has been laid out.
pub(crate) fn height_guess(s: &App, t: Theme, i: usize) -> f32 {
    let Some(b) = s.doc.blocks().get(i) else { return 24.0 };
    if let Kind::Picture(p) = b.kind {
        return pictures::height(s, t, b, p) + if i == 0 { 0.0 } else { t.gap(s.doc.blocks()[i - 1].kind, b.kind) };
    }
    if let Kind::File(_) = b.kind {
        return files::height(s, t, b) + if i == 0 { 0.0 } else { t.gap(s.doc.blocks()[i - 1].kind, b.kind) };
    }
    if let Kind::Inset(x) = b.kind {
        return inset::height(s, t, x) + if i == 0 { 0.0 } else { t.gap(s.doc.blocks()[i - 1].kind, b.kind) };
    }
    if b.kind == Kind::Dash {
        return crate::dash::view::height(s, t, b) + if i == 0 { 0.0 } else { t.gap(s.doc.blocks()[i - 1].kind, b.kind) };
    }
    if b.kind == Kind::Plug {
        return crate::plug::view::height(s, t, b) + if i == 0 { 0.0 } else { t.gap(s.doc.blocks()[i - 1].kind, b.kind) };
    }
    if let Kind::Cell(c) = b.kind {
        let row = if c.col > 0 { 0.0 } else { t.words(b.kind).line_height + if c.side { 13.0 } else { 19.0 } };
        return row + if i == 0 { 0.0 } else { t.gap(s.doc.blocks()[i - 1].kind, b.kind) };
    }
    let st = t.words(b.kind);
    let per_line = (t.page_w() - 2.0 * t.pad()) / (st.size * 0.42);
    let lines = (b.edit.text.len() as f32 / per_line).floor().max(1.0);
    let above = if i == 0 { 0.0 } else { t.gap(s.doc.blocks()[i - 1].kind, b.kind) };
    (lines * st.line_height + above).max(8.0)
}

fn block(s: &App, t: Theme, i: usize) -> El {
    let e = shape(s, t, i);
    let (going, under) = carry::seen(s, i);
    let e = if going { e.opacity(0.35) } else { e };
    let e = e.children(crate::news::beside(s, t, i));
    if !under && (s.dropping.is_none() || s.dropping != s.doc.blocks().get(i).map(|b| (b.id, true))) {
        return e;
    }
    // Where what is being dragged would go.
    e.child(el().key("drop-line").w_full().h(0.0).child(el().absolute(0.0, 6.0).w_full().h(2.0).radius(1.0).fill(t.accent)))
}

fn shape(s: &App, t: Theme, i: usize) -> El {
    let Some(b) = s.doc.blocks().get(i) else { return el() };
    let above = i.checked_sub(1).map(|p| s.doc.blocks()[p].kind);
    let pad = above.map_or(0.0, |a| t.gap(a, b.kind));
    let outer = col().w_full().pt(pad).hover_group_pointer().children((!s.reads()).then(|| carry::handle(s, t, b, pad)).flatten());
    let line = t.body().line_height;
    let step = b.kind.level().unwrap_or(0) as f32 * t.indent();
    match b.kind {
        Kind::Title => {
            outer.child(field(s, t, i, b)).children(s.open.as_ref().filter(|_| s.web.is_none()).and_then(|h| crate::who::card(s, t, h))).children(if s.web.is_some() { web::by(s, t) } else { s.open.as_ref().map(|h| if s.peek.is_some() { details::rows(s, t, h) } else { details::view(s, t, h, about(s)) }) })
        }
        Kind::Quote => outer.child(col().w_full().pl(t.quote_pad()).child(field(s, t, i, b))),
        Kind::Code => outer.child(col().w_full().px(18.0).py(16.0).radius(8.0).fill(t.wash).child(field(s, t, i, b))),
        Kind::Rule => {
            let picked = s.doc.covered(i).is_some();
            let dot = || el().size(4.0, 4.0).radius(2.0).fill(if picked { t.accent } else { t.soft });
            outer.child(row().w_full().h(line).center().gap(12.0).role("separator").child(dot()).child(dot()).child(dot()))
        }
        Kind::Bullet(level) => {
            let dot = el().absolute(t.indent() - 15.0, line / 2.0 - 2.5).size(5.5, 5.5).radius(2.75);
            let dot = if level % 2 == 0 { dot.fill(t.soft) } else { dot.border(1.2, t.soft) };
            outer.child(row().w_full().pl(step).items_start()
                .child(handle(s, t, el().w(t.indent()).h(line).child(dot), b.id))
                .child(field(s, t, i, b)))
        }
        Kind::Number(_) => {
            let n = s.doc.number(i);
            // Longer numbers grow to the left, so the words stay in one line.
            let wide = (n.max(1).ilog10() as f32) * t.writing() * 0.6;
            outer.child(row().w_full().pl(step).items_start()
                .child(handle(s, t, row().w(t.indent() + wide).ml(-wide).h(line).justify_end().pr(t.writing() * 0.36)
                    .child(text(format!("{n}.")).font(t.body()).color(t.soft)), b.id))
                .child(field(s, t, i, b)))
        }
        Kind::Todo { .. } => {
            let id = b.id;
            let done = s.doc.ticked(i, s.wall());
            let mut tick = el().size(18.0, 18.0).radius(6.0).center();
            tick = if done { tick.fill(t.ink).child(icon(&TICK, 18.0).color(t.paper)) } else { tick.border(1.5, t.soft.alpha(0.75)) };
            // The whole width of the box column takes the click, not only the box.
            let hit = el().key(format!("t{id:x}")).w(BOX_W).h(line).pt(t.box_top())
                .role("checkbox").label(b.edit.text.clone()).checked(done).cursor(Cursor::Pointer).preserve_focus_on_press(true)
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    if s.reads() {
                        return if !s.aside() { s.refuse() };
                    }
                    s.doc.toggle_done(id, s.ticker(), tx.clock());
                    s.changed(tx);
                })
                .child(tick);
            let hit = handle(s, t, hit, id);
            outer.child(row().w_full().pl(step).items_start().child(hit).child(planned::put(t, field(s, t, i, b), planned::in_note(s, t, i, done), s.doc.plan(id).is_none_or(|p| planned::short(&p)))))
        }
        Kind::Cell(c) => outer.child(tables::view(s, t, i, c, |j, b| field(s, t, j, b))),
        Kind::Inset(x) => outer.child(inset::view(s, t, i, b, x)),
        Kind::Dash => outer.child(crate::dash::view::block(s, t, i, b)),
        Kind::Plug => outer.child(crate::plug::view::block(s, t, i, b)),
        Kind::File(a) => outer.child(files::view(s, t, i, b, a, field(s, t, i, b))),
        Kind::Picture(p) => outer.child(pictures::view(s, t, i, b, p, field(s, t, i, b))),
        // A phone has no margin for it, and an Insert under the page.
        Kind::Text if b.edit.text.is_empty() && s.doc.focus() == Some(b.id) && s.picked.is_none() && !s.reads() => {
            outer.child(el().w_full().child(field(s, t, i, b)).children((!t.phone).then(|| format::plus(b.id, t))))
        }
        Kind::Text | Kind::Heading | Kind::Subheading => outer.child(field(s, t, i, b)),
    }
}

/// On a phone there is no room for a handle beside a line, so the sign of an item is one: a finger rests on it and takes
/// the item.
fn handle(s: &App, t: Theme, sign: El, id: u64) -> El {
    if t.phone && !s.reads() { carry::source(t, sign.key(format!("t{id:x}")), id) } else { sign }
}

fn field(s: &App, t: Theme, i: usize, b: &Block) -> El {
    let id = b.id;
    let st = t.words(b.kind);
    let quiet = matches!(b.kind, Kind::Todo { done: true, .. }) && s.doc.ticked(i, s.wall()) || matches!(b.kind, Kind::Quote | Kind::Picture(_) | Kind::Cell(_)) && !matches!(b.kind, Kind::Cell(c) if !c.names());
    let across = s.doc.range();
    let block = vim::cursor(s, t, id);
    let none = Color::TRANSPARENT;
    let mut f = text_input(&b.edit, st)
        .read_only(s.reads())
        .key(field_key(id))
        .grow(1.0).min_w(0.0).w_full()
        .color(if quiet { t.soft } else { t.ink })
        .caret(if across.is_some() || s.web.is_some() || block.is_some() { none } else { t.accent }, if across.is_some() { none } else { t.selection })
        .caret_style(CaretStyle::new().width(2.0))
        .rich_style(RichStyle {
            code_fg: None,
            code_bg: t.wash,
            code_block_bg: none,
            link: if quiet { t.soft } else { t.ink },
            quote_bar: none,
            marker: Some(t.soft),
        })
        .label(name(b.kind))
        // A long address goes on in the next line, like any other words.
        .wrap_anywhere()
        .on_edit_opt(move |s: &mut App| s.doc.edit_mut(id))
        .on_input_key(move |s: &mut App, ev, tx| key(s, id, ev, tx))
        .on_input_press(move |s: &mut App, p, tx| press(s, id, p, tx))
        .on_input_change(move |s: &mut App, tx| {
            let cause = match tx.input_cause() {
                Some(InputCause::Typed | InputCause::ImeCommit) => Cause::Typed,
                Some(InputCause::Delete) => Cause::Deleted,
                _ => Cause::Other,
            };
            if cause == Cause::Typed && vim::on(s) && !vim::writes(s) {
                let words = s.doc.refuse(id);
                return vim::typed_in(s, &words, tx);
            }
            let was = s.doc.focus();
            s.doc.field_changed(id, cause, tx.clock());
            after(s, was, tx);
            if cause == Cause::Typed {
                s.letters += 1;
            }
            format::follow(s, cause == Cause::Typed, tx);
        })
        .on_input_selection(move |s: &mut App, tx| {
            s.doc.selection_moved(id);
            format::follow(s, false, tx);
            tx.request_poll();
        })
        .on_input_paste(move |s: &mut App, c, tx| {
            s.doc.focused_by_window(id);
            paste(s, c, false, tx);
            true
        })
        .on_submit(move |s: &mut App, tx| enter(s, tx))
        // When the button is let go where it went down, so that words of a link can still be selected.
        // A link to a note was already followed when it was pressed.
        .on_link(|s: &mut App, to, tx| if crate::links::note(to).is_none() && !crate::mention::is(to) && tx.open_url(to).is_err() { s.say("That link could not be opened", None, tx) })
        .on_hover_offset(move |s: &mut App, at, tx| {
            let over = at.and_then(|at| s.doc.link_at(id, at)).is_some().then_some(id);
            // Leaving one block is told after entering the next.
            if s.on_link == over || (over.is_none() && s.on_link != Some(id)) { tx.live_only() } else { s.on_link = over }
        });
    if s.on_link == Some(id) {
        f = f.cursor(Cursor::Pointer);
    }
    // Inline code is a little smaller than the words around it.
    let ink = if quiet { t.soft } else { t.ink };
    let spans: Vec<Span> = b.edit.marks().iter().filter_map(|m| match &m.mark {
        Mark::Code => Some(Span::new(m.start, m.end).size(st.size * 0.86)),
        Mark::Color(_) => Some(Span::new(m.start, m.end).color(ink).bg(t.mark, 1.0)),
        _ => None,
    }).collect();
    let mut spans = if b.kind == Kind::Code { code_spans(s, t, b) } else { spans };
    if b.kind != Kind::Code {
        for r in crate::links::bare(&b.edit.text, b.edit.marks()) {
            spans.push(Span::new(r.start, r.end).underline(ink.alpha(0.65)));
            f = f.link(rune::Link::new(r.clone(), b.edit.text[r].to_owned()));
        }
    }
    spans.extend(remarks::lines(s, t, id));
    if !spans.is_empty() {
        f = f.spans(spans);
    }
    let hint = match b.kind {
        Kind::Title if s.reads() => "Untitled",
        _ if s.reads() => "",
        Kind::Title => "Title",
        Kind::Text if i == 1 && s.doc.len() == 2 => "Write",
        Kind::Heading | Kind::Subheading => "Heading",
        Kind::Picture(_) => "Add a caption",
        Kind::File(_) => "Name",
        Kind::Cell(c) if c.names() && s.doc.table(i).is_some_and(|t| (t.at..t.end()).all(|j| s.doc.blocks()[j].edit.text.is_empty())) => "Heading",
        _ => "",
    };
    if matches!(b.kind, Kind::Picture(_)) && !b.edit.text.is_empty() {
        f = f.align(rune::Align::Center);
    }
    if !hint.is_empty() {
        f = f.placeholder(hint, t.soft.alpha(0.65));
    }
    if let Some(r) = format::anchor(s, id) {
        f = f.text_highlight(TextHighlight::new(r, none).pad(0.0).radius(0.0).key(format::ANCHOR));
    }
    if let Some(r) = s.doc.covered(i) {
        if !r.is_empty() {
            f = f.text_highlight(TextHighlight::new(r, t.selection).pad(0.0).radius(0.0));
        }
        if let Some(head) = across.map(|a| a.head).filter(|h| h.id == id && block.is_none()) {
            f = f.text_highlight(TextHighlight::caret(head.at, t.accent).key("head"));
        }
    }
    if let Some(r) = s.past.as_ref().and_then(|p| p.new.get(&id)).filter(|r| !r.is_empty()) {
        f = f.text_highlight(TextHighlight::new(r.clone(), t.green.alpha(0.18)).pad(2.0).radius(3.0));
    }
    f = f.text_highlights(remarks::marks(s, t, id));
    f = f.text_highlights(crate::beside::marks(s, t, i, id)).text_highlights(block.unwrap_or_default());
    seek::mark(s, t, b, f)
}

/// The colours of a code block. They are found again only when its words change.
fn code_spans(s: &App, t: Theme, b: &Block) -> Vec<Span> {
    let mut have = s.code.borrow_mut();
    let e = have.entry(b.id).or_default();
    if e.0 != b.edit.text {
        *e = (b.edit.text.clone(), code::parts(&b.edit.text));
    }
    e.1.iter().map(|(r, p)| Span::new(r.start, r.end).color(match p {
        Part::Comment => t.soft,
        Part::Text => t.green,
        Part::Number => t.yellow,
        Part::Word => t.violet,
        Part::Name => t.blue,
    })).collect()
}

/// What a screen reader calls a block.
fn name(k: Kind) -> &'static str {
    match k {
        Kind::Title => "Title",
        Kind::Heading => "Heading",
        Kind::Subheading => "Small heading",
        Kind::Bullet(_) | Kind::Number(_) => "List item",
        Kind::Todo { .. } => "Checklist item",
        Kind::Quote => "Quote",
        Kind::Code => "Code",
        Kind::Picture(_) => "Caption",
        Kind::File(_) => "Name of the file",
        Kind::Cell(c) => if c.names() && c.side { "Row heading" } else if c.names() { "Column heading" } else { "Cell" },
        Kind::Dash => "Dashboard",
        Kind::Plug => "Plugin",
        Kind::Text | Kind::Rule | Kind::Inset(_) => "Paragraph",
    }
}

pub fn link_bar(s: &App, bar: &LinkBar, t: Theme) -> El {
    let sheet = || row().key("link-bar")
        // Under the words, above them where there is no room, and never past an edge.
        .anchored_rect([bar.at[0], bar.at[1] - 34.0, 1.0, 26.0], rune::Side::Bottom, rune::Align::Start, 8.0).h(44.0).px(14.0).gap(10.0).items_center()
        .fill(t.lift).radius(10.0).border(1.0, t.line).shadow(8.0, 28.0, Color::BLACK.alpha(if t.dark { 0.45 } else { 0.14 }));
    let button = |key: &'static str, name: &'static str| el().key(key).px(8.0).h(t.tap(28.0)).radius(6.0).center().hover_fill(t.wash).press_fill(t.chosen)
        .role("button").label(name).focusable(true).focus_ring(2.0, 0.0, t.ink).child(text(name).font(theme::UI_ON).color(t.ink));
    let remove = || button("unlink", "Remove link").on_press(|s: &mut App, tx: &mut Tx| {
        s.doc.set_link(None, tx.clock());
        close_link(s, tx);
        s.changed(tx);
    });
    if let Some(id) = bar.note {
        let name = s.notes.iter().find(|h| h.id == id).map_or("A note that is gone", title);
        return sheet().child(icon(&icons::NOTES, 16.0).color(t.soft))
            .child(text(name.to_owned()).font(theme::UI).color(t.ink).max_w((s.window.get().0 - 240.0).clamp(60.0, 240.0)).truncate())
            .child(row().gap(2.0).mr(-6.0).child(button("open-link", "Open").on_press(move |s: &mut App, tx: &mut Tx| {
                close_link(s, tx);
                links::follow(s, id, tx);
            })).child(remove()))
            .modal_tx(true, close_link);
    }
    if let Some(who) = bar.mate {
        return sheet().child(crate::people::mark(s, who, 20.0)).child(text(s.called(who)).font(theme::UI).color(t.ink).max_w((s.window.get().0 - 240.0).clamp(60.0, 240.0)).truncate())
            .child(row().gap(2.0).mr(-6.0).child(button("open-link", "Open").on_press(move |s: &mut App, tx: &mut Tx| {
                close_link(s, tx);
                crate::mate::open(s, who, tx);
            })).child(remove()))
            .modal_tx(true, close_link);
    }
    let field = text_input(&bar.edit, theme::UI).key("link").grow(1.0).min_w(0.0).h_full().align_y(rune::Align::Center).color(t.ink)
        .single_line()
        .caret(t.accent, t.selection)
        .placeholder("Paste or type a link", t.soft.alpha(0.65))
        .label("Link address")
        .on_edit_opt(|s: &mut App| s.link.as_mut().map(|l| &mut l.edit))
        .on_input_key(|s: &mut App, ev, tx| {
            if ev.key == Key::Escape {
                close_link(s, tx);
                return true;
            }
            false
        })
        .on_submit(|s: &mut App, tx| {
            let url = s.link.as_ref().and_then(|l| address(&l.edit.text));
            let empty = s.link.as_ref().is_some_and(|l| l.edit.text.trim().is_empty());
            if url.is_some() || empty {
                s.doc.set_link(url.as_deref(), tx.clock());
                close_link(s, tx);
                s.changed(tx);
            }
        });
    let mut bar_el = sheet().w(340.0f32.min(s.window.get().0 - 20.0)).child(field);
    if bar.had_link {
        bar_el = bar_el.child(remove().mr(-6.0));
    }
    bar_el
}

// Input.

/// After an edit: save it, and bring the caret's block into view if the caret changed blocks.
pub fn after(s: &mut App, was: Option<u64>, tx: &mut Tx) {
    s.goal = None;
    if s.doc.focus() != was
        && let Some(id) = s.doc.focus()
    {
        tx.scroll_into_view(row_of(s, id));
    }
    s.changed(tx);
    vim::edited(s);
    format::place(s, tx);
}

fn enter(s: &mut App, tx: &mut Tx) {
    let was = s.doc.focus();
    planned::keep(s, tx);
    s.doc.enter(tx.clock());
    after(s, was, tx);
}

fn close_link(s: &mut App, tx: &mut Tx) {
    s.link = None;
    if let Some(sel) = s.doc.selection() {
        s.doc.select(sel, false);
        tx.focus(field_key(sel.head.id), false);
    }
}

/// A web or mail address as typed, with `https://` put in front when it was left out.
pub fn address(s: &str) -> Option<String> {
    let s = s.trim();
    if s.is_empty() || s.contains(char::is_whitespace) {
        return None;
    }
    let low = s.to_ascii_lowercase();
    if ["https://", "http://", "mailto:"].iter().any(|p| low.starts_with(p) && s.len() > p.len()) {
        return Some(s.to_owned());
    }
    // Anything else with a scheme (javascript:, file:) is not a link a note should open.
    let host = s.split(['/', '?', '#']).next().unwrap_or(s);
    (host.contains('.') && !host.contains(':') && !host.starts_with('.') && !host.ends_with('.')).then(|| format!("https://{s}"))
}

pub fn open_link(s: &mut App, tx: &mut Tx) {
    if s.doc.selection().is_none() {
        return;
    }
    let hang = s.hang.map(|r| [r[0], r[1] + r[3] + 8.0]);
    let at = hang.or_else(|| s.doc.focus().and_then(|id| tx.input_caret(&field_key(id))).map(|r| [r[0], r[1] + r[3] + 8.0])).unwrap_or([400.0, 200.0]);
    let link = s.doc.link();
    let mut edit = TextEdit::new(link.clone().unwrap_or_default());
    edit.anchor = 0;
    edit.focus = edit.text.len();
    let note = link.as_deref().and_then(links::note);
    let mate = link.as_deref().filter(|l| crate::mention::is(l)).map(|l| crate::mention::read(l).map_or(0, |to| to.who));
    edit.focused = note.is_none() && mate.is_none();
    // The selection stays, it is what the link is for.
    let_go(s);
    s.link = Some(LinkBar { edit, at, had_link: link.is_some(), note, mate });
    if note.is_some() || mate.is_some() {
        tx.focus_when_shown("open-link", false);
    }
}

pub fn paste(s: &mut App, c: &ClipboardContent, plain: bool, tx: &mut Tx) {
    if s.reads() {
        return;
    }
    let was = s.doc.focus();
    let now = tx.clock();
    let words = c.text();
    let selected = s.doc.selection().is_some_and(|x| x.anchor != x.head);
    if selected && !plain
        && let Some(url) = address(words).filter(|u| words.trim() == u)
    {
        // An address pasted over words links them.
        s.doc.set_link(Some(&url), now);
        return after(s, was, tx);
    }
    let in_code = s.doc.focus().and_then(|id| s.doc.get(id)).is_some_and(|b| b.kind == Kind::Code);
    let mut new = if plain || in_code { Vec::new() } else { clip::ours(c) };
    if !plain && !in_code && new.is_empty() {
        if !c.files().is_empty() {
            return pictures::add_files(s, c.files(), tx);
        }
        // A picture copied in a browser comes with a little HTML. Words copied in an office app come with a picture of them.
        if let Some(i) = c.image().filter(|_| words.trim().is_empty()) {
            return pictures::add_png(s, i.png(), tx);
        }
    }
    if s.picked.is_some() && let Some(i) = s.picked.take().and_then(|id| s.doc.get(id)).map(|b| b.id) {
        s.doc.add_line_after(i, now);
    }
    if !plain && !in_code && new.is_empty() && let Some(html) = c.html() {
        new = clip::from_html(html);
    }
    if new.is_empty() {
        new = if in_code { vec![Data::new(Kind::Code, words.replace("\r\n", "\n"))] } else if plain { clip::from_plain(words) } else { clip::from_text(words) };
    }
    s.doc.paste(new, now);
    after(s, was, tx);
}

fn press(s: &mut App, id: u64, p: &InputPress, tx: &mut Tx) -> bool {
    s.picked = None;
    s.goal = None;
    s.link = None;
    s.slash = None;
    let Some(at) = p.offset() else { return false };
    let url = p.glyph_offset().and_then(|g| s.doc.link_at(id, g));
    // A link to a note opens with a plain click. Shift still selects through it.
    if let Some(to) = url.as_deref().and_then(links::note).filter(|_| !p.mods().shift) {
        links::follow(s, to, tx);
        return true;
    }
    if !p.mods().shift && url.as_deref().is_some_and(|u| crate::mention::follow(s, u, tx)) {
        return true;
    }
    if (p.mods().cmd || s.web.is_some() && !p.mods().shift)
        && let Some(url) = url
    {
        if let Err(e) = tx.open_url(&url) {
            s.say(format!("That link could not be opened: {e:?}"), None, tx);
        }
        return true;
    }
    if p.mods().shift
        && let Some(sel) = s.doc.selection().filter(|x| x.anchor.id != id)
    {
        s.doc.select(Sel { anchor: sel.anchor, head: Pos { id, at } }, true);
        s.press = Some(sel.anchor);
        return true;
    }
    remarks::pressed(s, id, p.glyph_offset(), tx);
    s.doc.seal();
    s.doc.clear_range();
    s.doc.focused_by_window(id);
    s.left = false;
    s.press = Some(Pos { id, at });
    false
}

/// The mouse moves with the button down: a selection that leaves its block goes on in the next.
pub fn drag(s: &mut App, ev: PointerEvent, tx: &mut Tx) {
    if !ev.pressing || ev.touch() {
        return;
    }
    let Some(anchor) = s.press else { return };
    tx.text_at_in(if s.web.is_some() { web::PAGE } else { "page" }, ev.window_x, ev.window_y, true, move |s: &mut App, hit, tx| {
        let Some(hit) = hit else { return };
        let Some(id) = hit.key().and_then(|k| u64::from_str_radix(k.strip_prefix('f')?, 16).ok()) else { return };
        if id == anchor.id {
            // Back where it began: the field's own selection takes over again.
            s.doc.clear_range();
        } else if s.doc.get(id).is_some() {
            s.doc.select(Sel { anchor, head: Pos { id, at: hit.offset() } }, true);
        }
        format::follow(s, false, tx);
    });
}

/// A key, before the field sees it. True when it was for the note and not for the field.
fn key(s: &mut App, id: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if s.reads() {
        // Only to read and copy from.
        if s.web.is_some() && ev.edit_command().is_none() {
            return web::on_key(s, ev, tx);
        }
        let moves = matches!(ev.key, Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End) && !(ev.mods.alt && ev.mods.shift);
        match ev.edit_command() {
            Some('a' | 'c') => {}
            None if moves => {}
            None if ev.key == Key::Escape && s.remarks.open.is_some() => {
                remarks::close(s, tx);
                return true;
            }
            None if ev.key == Key::Escape && s.seek.is_none() && s.aside() => {
                past::close(s, tx);
                return true;
            }
            None if ev.key == Key::Escape && s.doc.range().is_none() => {}
            _ => return false,
        }
    }
    s.picked = None;
    s.doc.focused_by_window(id);
    if format::key(s, ev, tx) {
        return true;
    }
    if vim::on(s) && vim::key(s, ev, tx) {
        return true;
    }
    let was = s.doc.focus();
    let now = tx.clock();
    let m = ev.mods;
    if let Some(c) = ev.edit_command() {
        match c {
            'z' if m.shift => { s.doc.redo(); }
            'z' => { s.doc.undo(); }
            'y' => { s.doc.redo(); }
            // While a file gets its name, only the name.
            'a' if on(s, id, |k| matches!(k, Kind::File(_))) => files::select_name(s, id),
            'a' => s.doc.select_all(),
            'b' => s.doc.toggle_mark(Mark::Bold, now),
            'i' => s.doc.toggle_mark(Mark::Italic, now),
            'u' => s.doc.toggle_mark(Mark::Underline, now),
            'e' => s.doc.toggle_mark(Mark::Code, now),
            // Without words to link, it is the search box.
            'k' if s.doc.selection().is_some_and(|x| x.anchor != x.head) || s.doc.link().is_some() => { open_link(s, tx); return true; }
            'c' | 'x' if s.doc.range().is_some() => {
                let blocks = s.doc.copied(s.wall());
                tx.copy_rich(clip::content(&blocks));
                if c == 'x' {
                    s.doc.delete_selection(now);
                }
            }
            _ => return false,
        }
        if c == 'a' { s.goal = None; format::follow(s, false, tx) } else { after(s, was, tx) }
        return true;
    }
    if ev.is_command('v') && m.shift {
        tx.read_clipboard(|s: &mut App, c, tx| paste(s, c, true, tx));
        return true;
    }
    if ev.is_command('h') && m.shift {
        s.doc.toggle_mark(highlight(), now);
        after(s, was, tx);
        return true;
    }
    if ev.is_command('x') && m.shift {
        s.doc.toggle_mark(Mark::Strike, now);
        after(s, was, tx);
        return true;
    }
    if m.cmd && m.alt
        && let Some(kind) = kind_key(ev)
    {
        s.doc.set_kind(kind, now);
        after(s, was, tx);
        return true;
    }
    if m.alt && m.shift && !m.cmd && matches!(ev.key, Key::Up | Key::Down) {
        carry::nudge(s, id, ev.key == Key::Down, tx);
        return true;
    }
    match &ev.key {
        Key::Enter if m.cmd => s.doc.toggle_done_here(s.ticker(), now),
        Key::Enter if m.shift && s.doc.range().is_none() && !on(s, id, |k| matches!(k, Kind::Title | Kind::Code)) => return false,
        // The name of a file is one line, and Return is done with it.
        Key::Enter | Key::Escape if on(s, id, |k| matches!(k, Kind::File(_))) => {
            pictures::pick(s, id, tx);
            return true;
        }
        Key::Escape if planned::plain(s) => return true,
        Key::Enter => {
            planned::keep(s, tx);
            s.doc.enter(now);
        }
        // Beside a picture they pick it, and only the next press takes it out.
        Key::Backspace | Key::Delete if picture_beside(s, &ev.key).is_some() => {
            let Some(id) = picture_beside(s, &ev.key) else { return false };
            pictures::pick(s, id, tx);
            return true;
        }
        Key::Backspace => {
            if !s.doc.backspace(now) {
                return false;
            }
        }
        Key::Delete => {
            if !s.doc.delete(now) {
                return false;
            }
        }
        Key::Tab if !m.cmd && !m.alt => {
            if s.doc.next_cell(m.shift, now) {
            } else if on(s, id, |k| k == Kind::Code) && !m.shift {
                s.doc.type_text("    ", now);
            } else if !s.doc.indent(!m.shift, now) {
                return false;
            }
        }
        Key::Escape => {
            if s.remarks.open.is_some() {
                remarks::close(s, tx);
                return true;
            }
            if s.seek.is_some() {
                seek::close(s, tx);
                return true;
            }
            let Some(r) = s.doc.range() else {
                leave(s, tx);
                return true;
            };
            s.doc.caret(r.head.id, r.head.at);
        }
        Key::Left | Key::Right | Key::Up | Key::Down | Key::Home | Key::End => return arrow(s, id, ev, tx),
        // Typing over a selection that crosses blocks.
        Key::Text(t) if s.doc.range().is_some() && !m.cmd && !m.logo => s.doc.type_text(t, now),
        _ => return false,
    }
    after(s, was, tx);
    true
}

/// The picture that Backspace or Delete would run into: before or after the caret's block, or the one whose
/// caption the caret begins.
fn picture_beside(s: &App, key: &Key) -> Option<u64> {
    let sel = s.doc.selection().filter(|x| x.anchor == x.head)?;
    let i = s.doc.find(sel.head.id)?;
    let b = &s.doc.blocks()[i];
    let is = |b: &Block| b.kind.held();
    if *key == Key::Delete {
        return (sel.head.at == b.edit.text.len()).then(|| s.doc.blocks().get(i + 1)).flatten().filter(|b| is(b)).map(|b| b.id);
    }
    if sel.head.at != 0 {
        return None;
    }
    if is(b) {
        return Some(b.id);
    }
    // A heading or a list item becomes a plain line first.
    (b.kind == Kind::Text).then(|| s.doc.blocks().get(i.checked_sub(1)?)).flatten().filter(|b| is(b)).map(|b| b.id)
}

fn on(s: &App, id: u64, f: impl Fn(Kind) -> bool) -> bool {
    s.doc.get(id).is_some_and(|b| f(b.kind))
}

/// Ctrl+Alt and a digit.
fn kind_key(ev: &KeyEvent) -> Option<Kind> {
    let c = match &ev.key {
        Key::Text(t) => t.chars().next()?,
        Key::Command(c) => *c,
        _ => return None,
    };
    Some(match c {
        '0' => Kind::Text,
        '1' | '2' => Kind::Heading,
        '3' => Kind::Subheading,
        '4' => Kind::Todo { level: 0, done: false, plan: Plan::NONE },
        '5' => Kind::Bullet(0),
        '6' => Kind::Number(0),
        '7' => Kind::Quote,
        '8' => Kind::Code,
        _ => return None,
    })
}

/// The row on the page that shows block `id`: a table's cells are all in the row of the first one.
pub fn row_of(s: &App, id: u64) -> String {
    let first = s.doc.find(id).map(|i| if let Kind::Cell(c) = s.doc.blocks()[i].kind { i.saturating_sub(c.col as usize) } else { i });
    row_key(first.map_or(id, |i| s.doc.blocks()[i].id))
}

/// Where Up and Down go from block `i`: in a table to the same column.
fn beside(s: &App, i: usize, down: bool, vertical: bool) -> Option<usize> {
    let Some(t) = s.doc.table(i).filter(|_| vertical) else { return neighbour(s, i, down) };
    if down {
        if i + t.cols < t.end() { Some(i + t.cols) } else { neighbour(s, t.end() - 1, true) }
    } else if i >= t.at + t.cols {
        Some(i - t.cols)
    } else {
        neighbour(s, t.at, false)
    }
}

/// The nearest block above or below that can hold the caret, or be picked.
pub fn neighbour(s: &App, i: usize, down: bool) -> Option<usize> {
    let can = |j: &usize| s.doc.blocks()[*j].kind != Kind::Rule;
    if down { (i + 1..s.doc.len()).find(can) } else { (0..i).rev().find(can) }
}

/// Moves the caret, or the end of the selection `from` when it is given, to `to`.
fn go(s: &mut App, from: Option<Sel>, to: Pos, tx: &mut Tx) {
    // The window answers a frame later. By then an undo may have taken the block away, or something was typed over
    // the selection, and selecting again would let the next letter take words that nobody selected.
    if s.doc.get(to.id).is_none() || from.is_some_and(|f| s.doc.selection() != Some(f)) {
        return;
    }
    let was = s.doc.focus();
    match from {
        Some(f) => s.doc.select(Sel { anchor: f.anchor, head: to }, true),
        None => s.doc.caret(to.id, to.at),
    }
    s.doc.seal();
    if s.doc.focus() != was || from.is_some() {
        tx.scroll_into_view(row_of(s, to.id));
    }
    format::follow(s, false, tx);
}

fn arrow(s: &mut App, id: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let (shift, whole) = (ev.mods.shift, ev.mods.cmd);
    let Some(sel) = s.doc.selection() else { return false };
    let vertical = matches!(ev.key, Key::Up | Key::Down);
    if !vertical {
        s.goal = None;
    }
    if whole && matches!(ev.key, Key::Home | Key::End) {
        let blocks = s.doc.blocks();
        let b = if ev.key == Key::Home { blocks.first() } else { blocks.last() };
        let Some(to) = b.map(|b| Pos { id: b.id, at: if ev.key == Key::Home { 0 } else { b.edit.text.len() } }) else { return false };
        go(s, shift.then_some(sel), to, tx);
        return true;
    }
    if s.doc.range().is_some() {
        if !shift {
            // An arrow without Shift lets go of the selection at the end it points to.
            let Some((a, b)) = s.doc.ordered(sel) else { return false };
            let (i, at) = if matches!(ev.key, Key::Left | Key::Up | Key::Home) { a } else { b };
            let to = Pos { id: s.doc.blocks()[i].id, at };
            go(s, None, to, tx);
            return true;
        }
        extend(s, sel, ev, tx);
        return true;
    }
    let field = field_key(id);
    if vertical && s.goal.is_none() {
        s.goal = tx.input_caret(&field).map(|r| r[0]);
    }
    let Some(i) = s.doc.find(id) else { return false };
    let len = s.doc.blocks()[i].edit.text.len();
    let still = shift || sel.anchor == sel.head;
    let down = matches!(ev.key, Key::Right | Key::Down);
    let leaves = match ev.key {
        Key::Left => still && sel.head.at == 0,
        Key::Right => still && sel.head.at == len,
        Key::Up | Key::Down => !whole && tx.input_at_visual_edge(&field, !down) == Some(true),
        _ => false,
    };
    if !leaves {
        return false;
    }
    // From a caption up, the picture is next.
    if !shift && !down && s.doc.blocks()[i].kind.held() {
        pictures::pick(s, id, tx);
        return true;
    }
    let Some(j) = beside(s, i, down, vertical) else {
        // Under a table that ends the note there has to be a line to go on with.
        if down && !shift && matches!(s.doc.blocks()[i].kind, Kind::Cell(_)) {
            s.doc.add_line_after(id, tx.clock());
            after(s, Some(id), tx);
            return true;
        }
        return false;
    };
    let b = &s.doc.blocks()[j];
    if !shift && b.kind.held() && (down || b.edit.text.is_empty() || matches!(b.kind, Kind::File(_) | Kind::Dash | Kind::Plug)) {
        let id = b.id;
        pictures::pick(s, id, tx);
        return true;
    }
    cross(s, shift.then_some(sel), j, down, vertical, tx);
    true
}

/// Into block `j`: at its near end, or for Up and Down under the column the caret came from.
fn cross(s: &mut App, from: Option<Sel>, j: usize, down: bool, vertical: bool, tx: &mut Tx) {
    let b = &s.doc.blocks()[j];
    let table = s.doc.focus().and_then(|id| s.doc.find(id)).and_then(|i| s.doc.table(i));
    if vertical && let Kind::Cell(c) = b.kind && s.doc.table(j) != table {
        // Into a table from above or below: to the column under the caret.
        let first = j - (c.col as usize).min(j);
        return tx.read_layout(format!("cell{:x}", s.doc.blocks()[first].id), move |s: &mut App, rect, tx| {
            let col = s.goal.zip(rect).map_or(0, |(x, r)| ((x - r[0]) / r[2].max(1.0)).max(0.0) as usize).min(c.cols as usize - 1);
            if first + col < s.doc.len() {
                land(s, from, first + col, down, vertical, tx);
            }
        });
    }
    land(s, from, j, down, vertical, tx);
}

fn land(s: &mut App, from: Option<Sel>, j: usize, down: bool, vertical: bool, tx: &mut Tx) {
    let b = &s.doc.blocks()[j];
    let (id, near) = (b.id, if down { 0 } else { b.edit.text.len() });
    match s.goal.filter(|_| vertical) {
        Some(x) => tx.text_offset_on_edge_line(field_key(id), down, x, move |s: &mut App, at, tx| {
            go(s, from, Pos { id, at: at.unwrap_or(near) }, tx);
        }),
        None => go(s, from, Pos { id, at: near }, tx),
    }
}

/// Shift and an arrow while the selection covers several blocks: its far end moves.
fn extend(s: &mut App, sel: Sel, ev: &KeyEvent, tx: &mut Tx) {
    let head = sel.head;
    let Some(i) = s.doc.find(head.id) else { return };
    let down = matches!(ev.key, Key::Right | Key::Down | Key::End);
    if !matches!(ev.key, Key::Up | Key::Down) {
        let mut e = TextEdit::new(s.doc.blocks()[i].edit.text.clone());
        e.anchor = head.at;
        e.focus = head.at;
        let mut plain = ev.clone();
        plain.mods.shift = false;
        e.key(&plain, None);
        if e.focus != head.at {
            go(s, Some(sel), Pos { id: head.id, at: e.focus }, tx);
        } else if matches!(ev.key, Key::Left | Key::Right)
            && let Some(j) = neighbour(s, i, down)
        {
            cross(s, Some(sel), j, down, false, tx);
        }
        return;
    }
    // The far end is drawn as a caret with a key, so its place can be asked for.
    tx.read_layout("head", move |s: &mut App, rect, tx| {
        let Some([x, y, _, h]) = rect else { return };
        let x = *s.goal.get_or_insert(x);
        tx.text_line(field_key(head.id), head.at, move |s: &mut App, line, tx| {
            let more = line.is_some_and(|l| if down { l.next.is_some() } else { l.prev.is_some() });
            if more {
                let step = line.map_or(h, |l| l.rect[3]);
                let y = y + h / 2.0 + if down { step } else { -step };
                tx.text_offset_at(field_key(head.id), x, y, move |s: &mut App, at, tx| {
                    if let Some(at) = at {
                        go(s, Some(sel), Pos { id: head.id, at }, tx);
                    }
                });
            } else if let Some(j) = s.doc.find(head.id).and_then(|i| beside(s, i, down, true)) {
                cross(s, Some(sel), j, down, true, tx);
            }
        });
    });
}
