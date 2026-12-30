//! The page with every app, each at work on the person's own notes, and the window that offers one: how it looks on
//! one side, and what it may do on the other.

use rune::{El, Icon, Tx, col, el, icon, row, text};

use super::{Id, On, Info, Page, calendar, canvas, kanban, lanes, table, tasks};
use crate::app::App;
use crate::library::Undo;
use crate::list::{lit, tool};
use crate::logos;
use crate::over::{self, Over};
use crate::popup::{self, At, Menu};
use crate::menu::sheet;
use crate::theme::{self, Theme};
use crate::{icons, shortcuts, ui};

/// Those that are on their way.
static NEXT: [(&Icon, &str, &str); 3] = [
    (&logos::DAILY, "Daily notes", "A fresh page every morning."),
    (&logos::CLIPPER, "Web clipper", "Save a page from your browser."),
    (&logos::TEMPLATES, "Templates", "Start a note from one you made."),
];

pub fn offer(s: &mut App, id: Id, tx: &mut Tx) {
    s.look_again_at(id);
    over::open(s, Over::Offer(id), None, tx);
    tx.focus_when_shown("add-app", true);
}

fn add(s: &mut App, id: Id, tx: &mut Tx) {
    s.over = None;
    s.add_app(id);
    // Somebody who came from a block of a note stays in the note, which has it now.
    let from = s.in_notes() && s.doc.blocks().iter().any(|b| matches!(b.kind, crate::doc::Kind::Inset(x) if x.app == id));
    if !from {
        s.visit(Page::One(id), tx);
    }
    s.say(format!("{} added", id.info().name), Some(Undo::App(id, false)), tx);
}

/// A small picture of the app, drawn from the notes there are.
fn picture(s: &App, t: Theme, id: Id, (w, h): (f32, f32), at: [f32; 2], scale: f32) -> El {
    // A canvas is drawn as large as the picture. A list is as wide as it, so that its right side is there too.
    let (at, scale) = match id { Id::Tasks | Id::People => (at, scale * 1.19), Id::Canvas => ([0.0; 2], 1.0), _ => (at, scale) };
    let across = (w - 2.0 * at[0]) / scale;
    let page = match id {
        Id::Kanban => {
            // The folder with the most cards says the most.
            let b = kanban::board(s, s.app_folder(id));
            lanes::draw(s, t.wide(), &lanes::of_notes(&b), 232.0, On::STILL)
        }
        Id::Calendar => {
            let all = calendar::days(s, None, calendar::first_day(s, 0));
            col().child(text(calendar::month_name(s, 0, false)).font(theme::UI_TITLE).color(t.ink).h(36.0))
                .child(calendar::grid(s, t.wide(), &all, (861.0, 560.0), calendar::this_week(s), calendar::Sheet::after(s, 0, On::STILL)).border(1.0, t.hair).radius(8.0))
        }
        Id::Tasks => tasks::some(s, t.wide(), 12, across).unwrap_or_else(|| none(t)),
        Id::Table => table::some(s, t.wide(), 14),
        Id::People => super::people::some(s, t.wide(), 7, across),
        Id::Canvas => canvas::view::picture(s, t, [w, h]),
    };
    el().w(w).h(h).fill(t.bg).clip_rounded(0.0).inert().a11y_hidden()
        .child(el().absolute(at[0], at[1]).child(page.scale(scale).origin(0.0, 0.0)))
        .child(el().absolute(0.0, h - 44.0).w(w).h(44.0).gradient(t.bg.alpha(0.0), t.bg))
}

/// Where there is nothing to tick yet.
fn none(t: Theme) -> El {
    col().w(560.0).gap(0.0).children([320.0, 240.0, 380.0, 280.0, 350.0].map(|w| {
        row().w_full().h(38.0).gap(11.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.hair)
            .child(el().size(17.0, 17.0).radius(6.0).border(1.5, t.soft)).child(el().w(w).h(9.0).radius(4.5).fill(t.line))
    }))
}

pub fn view(s: &App, t: Theme, room: (f32, f32)) -> El {
    let w = (room.0 - if t.phone { 40.0 } else { 64.0 }).min(1000.0);
    let n = ((w + 18.0) / 308.0).floor().max(1.0);
    let wide = ((w - (n - 1.0) * 18.0) / n).floor();
    let (on, off): (Vec<&'static Info>, Vec<&'static Info>) = super::ALL.iter().partition(|a| s.has_app(a.id));
    let title = |words: &str| text(words.to_owned()).font(theme::UI_PART).color(t.ink).pt(26.0).pb(12.0);
    let cards = |some: &[&'static Info]| row().w_full().flex_wrap().gap(18.0).children(some.iter().map(|a| card(s, t, a, wide)));
    let page = col().w(w).pb(if t.phone { crate::phone::end(s) } else { 40.0 })
        .child(text("An app is another way to look at your notes. Remove one and the notes stay as they are.").font(theme::UI_LINE).color(t.soft).w_full().wrap().pt(20.0))
        .children((!on.is_empty()).then(|| title("Added"))).children((!on.is_empty()).then(|| cards(&on)))
        .children((!off.is_empty()).then(|| title("More apps"))).children((!off.is_empty()).then(|| cards(&off)))
        .child(crate::plug::view::shelf(s, t, w))
        .child(title("Being made"))
        .child(row().w_full().flex_wrap().gap(18.0).children(NEXT.iter().map(|(i, name, about)| {
            row().w(wide).h(60.0).gap(13.0).items_center().child(icon(i, 36.0).opacity(0.75))
                .child(col().grow(1.0).min_w(0.0).child(text(*name).font(theme::UI_STRONG).color(t.ink)).child(ui::small(t, *about).w_full().wrap()))
        })));
    super::scroll(row().w_full().justify_center().child(page))
}

fn card(s: &App, t: Theme, a: &'static Info, w: f32) -> El {
    let (id, has) = (a.id, s.has_app(a.id));
    let key = format!("about-{}", a.key);
    let end = if has {
        let at = key.clone();
        lit(tool("more", &icons::MORE, "About this app", t).key(key), matches!(&s.menu, Some(Menu::About { app, .. }) if *app == id), t)
            .on_press(move |s: &mut App, tx: &mut Tx| popup::open(s, Menu::About { app: id, at: At::Key(at.clone()) }, tx))
    } else {
        ui::primary(t, format!("get-{}", a.key), "Add").label(format!("Add {}", a.name)).on_press(move |s: &mut App, tx: &mut Tx| offer(s, id, tx))
    };
    // All of it opens the app, and only what is at its end does something else.
    col().key(format!("app-{}", a.key)).w(w).role("button").label(format!("{} {}", if has { "Open" } else { "About" }, a.name))
        .focusable(true).focus_ring(2.0, 0.0, t.ink).cursor(rune::Cursor::Pointer).on_press(move |s: &mut App, tx: &mut Tx| s.open_app(id, tx))
        .radius(12.0).clip_corners([12.0; 4]).fill(t.lift).border(1.0, t.hair).hover_border(t.line)
        .shadow(1.0, 3.0, rune::Color::BLACK.alpha(if t.dark { 0.0 } else { 0.04 }))
        .child(picture(s, t, id, (w, 172.0), [20.0, 18.0], 0.52)).child(ui::hair(t))
        .child(row().w_full().pl(14.0).pr(12.0).py(14.0).gap(13.0).items_center().child(icon(a.logo, 40.0))
            .child(col().grow(1.0).min_w(0.0).child(text(a.name).font(theme::UI_PART_SMALL).color(t.ink)).child(ui::small(t, a.about).w_full().wrap())).child(end))
}

/// What an app may do. It is the same list before somebody adds it and after.
fn may(t: Theme, a: &'static Info, pad: f32) -> El {
    let n = crate::agents::acts::ALL.iter().filter(|x| x.app == Some(a.id)).count();
    let one = |i: &'static Icon, name: &'static str, words: &str, on: bool, last: bool| {
        row().w_full().py(pad).gap(13.0).items_start().border_sides([0.0, 0.0, if last { 0.0 } else { 1.0 }, 0.0], t.hair)
            .child(el().pt(2.0).child(icon(i, 18.0).color(if on { t.ink } else { t.soft })))
            .child(col().grow(1.0).min_w(0.0).child(text(name).font(theme::UI_ON).color(t.ink)).child(text(words.to_owned()).font(theme::UI).color(t.soft).w_full().wrap()))
    };
    col().w_full()
        .child(one(&icons::NOTES, "Notes", a.notes, true, false))
        .child(match a.net { Some(w) => one(&icons::GLOBE, "Internet", w, true, false), None => one(&icons::NET, "Internet", "Never connects", false, false) })
        .child(one(&icons::FILES, "Files", a.files, false, false))
        .child(one(&icons::PLUG, "Agents", &format!("{n} actions, if you let one use them"), true, true))
}

/// The window that offers an app.
pub fn view_offer(s: &App, t: Theme, id: Id, win: (f32, f32)) -> El {
    let a = id.info();
    let small = win.0 < 760.0;
    let left = (!small).then(|| el().w(408.0).h_full().border_sides([0.0, 1.0, 0.0, 0.0], t.hair).child(picture(s, t, id, (408.0, 484.0), [28.0, 32.0], 0.72)));
    let right = col().grow(1.0).min_w(0.0).h_full().px(26.0).py(26.0)
        .child(row().w_full().gap(15.0).items_center().mb(22.0).child(icon(a.logo, 56.0))
            .child(col().grow(1.0).min_w(0.0).gap(3.0).child(text(a.name).font(theme::UI_PAGE).color(t.ink)).child(text(a.about).font(theme::UI).color(t.soft).w_full().wrap())))
        .child(ui::label(t, "What it may do")).child(ui::scroll("offer-may", may(t, a, 10.0)))
        .child(row().w_full().pt(16.0).gap(6.0).items_center().child(el().grow(1.0).min_w(0.0).children((win.0 >= 440.0).then(|| text("Remove it any time.").font(theme::UI_SMALL).color(t.soft).w_full().wrap())))
            .child(ui::plain(t, "not-now", "Not now").h(36.0).on_press(super::close_offer))
            .child(ui::primary(t, "add-app", &format!("Add {}", a.name)).h(36.0).on_press(move |s: &mut App, tx: &mut Tx| add(s, id, tx))));
    ui::window(t, win, (if small { 400.0 } else { 800.0 }, 484.0), true, &format!("Add {}", a.name), row().children(left).child(right))
}

/// The three dots of an app.
/// On the page of a folder: the same in a note, with words around it.
fn in_note(s: &App, t: Theme, id: Id) -> Option<El> {
    let name = match id { Id::Kanban => "Put this board in a new note", Id::Calendar => "Put this calendar in a new note", Id::Table => "Put this table in a new note", _ => return None };
    let f = s.folder(s.page_folder().filter(|_| s.in_app(id))?).filter(|f| s.may_add(f.space, Some(f.id)))?;
    let (place, folder, title) = ((f.space, Some(f.id)), f.id, f.name.clone());
    Some(ui::outline_with(t, "app-in-note", &icons::PLUS, name).w_full().mt(8.0).on_press(move |s: &mut App, tx: &mut Tx| {
        use crate::doc::{Data, Kind};
        popup::close(s, tx);
        let blocks = vec![Data::new(Kind::Title, &title), Data::new(Kind::Inset(super::inset::Inset { app: id, of: folder }), ""), Data::new(Kind::Text, "")];
        s.note_with(place, blocks, |_| {}, tx);
    }))
}

pub fn about_menu(s: &App, t: Theme, id: Id) -> El {
    let a = id.info();
    sheet(t).w(320.0).px(16.0).py(16.0).role("dialog").label(format!("About {}", a.name))
        .child(row().w_full().gap(12.0).pb(6.0).items_center().child(icon(a.logo, 36.0))
            .child(col().child(text(a.name).font(theme::UI_PART_SMALL).color(t.ink)).child(ui::small(t, "Made by Sandstone"))))
        .children((id == Id::Tasks).then(|| col().w_full().pt(6.0).pb(10.0).child(crate::remind::settings(s, t))))
        .child(may(t, a, 8.0))
        .children(in_note(s, t, id))
        .child(row().w_full().mt(8.0).gap(8.0).child(ui::outline(t, "app-keys", "Shortcuts").grow(1.0).on_press(move |s: &mut App, tx: &mut Tx| {
            popup::close(s, tx);
            shortcuts::open_at(s, shortcuts::Tab::App(id), tx);
        })).child(ui::outline(t, "app-remove", "Remove").grow(1.0).on_press(move |s: &mut App, tx: &mut Tx| {
            popup::close(s, tx);
            s.drop_app(id, tx);
        })))
}
