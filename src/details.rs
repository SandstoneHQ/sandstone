//! The line under a note's title: when it was edited, its status, date and tags, and the small windows that
//! change them.

use rune::{El, Tx, col, el, icon, row, text};

use crate::app::App;
use crate::apps::{Id, kanban};
use crate::library::Scope;
use crate::menu::{line, sheet};
use crate::popup::{self, At, Menu, act, list};
use crate::stage::ring;
use crate::store::Head;
use crate::theme::{self, Theme};
use crate::when::{self, Date};
use crate::{icons, tags, ui};

/// What is typed into the date window.
pub struct Dating {
    pub day: rune::TextEdit,
    pub time: rune::TextEdit,
    /// The month shown, as months since year 0.
    pub month: i64,
}

fn month_of(day: i64) -> i64 {
    let (y, m, _) = when::date(day);
    y * 12 + m - 1
}

pub fn add(s: &mut App, id: u64, at: At, tx: &mut Tx) {
    popup::open(s, Menu::Add { id, at, edit: ui::typing("") }, tx);
}

pub fn date(s: &mut App, id: u64, at: At, tx: &mut Tx) {
    let d = dating(s, id);
    popup::open(s, Menu::Date { id, at, d }, tx);
}

pub fn dating(s: &App, id: u64) -> Dating {
    Dating::of(s.note(id).and_then(|h| h.date), when::today(s.offset))
}

impl Dating {
    pub fn of(have: Option<Date>, today: i64) -> Dating {
        Dating {
            day: ui::typing(&have.map(|d| when::day_words(d.day, today)).unwrap_or_default()),
            time: rune::TextEdit::new(have.and_then(|d| d.minute).map(when::clock).unwrap_or_default()),
            month: month_of(have.map_or(today, |d| d.day)),
        }
    }

    /// Another day, without taking the keyboard.
    pub fn show(&mut self, have: Option<Date>, today: i64) {
        let mut new = Dating::of(have, today);
        new.day.focused = false;
        *self = new;
    }
}

/// What is typed into the window that is open.
fn typed(s: &mut App) -> Option<&mut Dating> {
    match &mut s.menu {
        Some(Menu::Date { d, .. } | Menu::Plan { d, .. }) => Some(d),
        _ => None,
    }
}

pub fn view(s: &App, t: Theme, h: &Head, about: String) -> El {
    let id = h.id;
    let open = |on: bool, e: El| if on { e.fill(t.wash).expanded(true) } else { e };
    let button = |key: String, label: String| {
        row().key(key).h(if t.phone { 34.0 } else { 28.0 }).px(7.0).gap(6.0).items_center().radius(6.0).hover_fill(t.wash).role("button").label(label)
            .focusable(true).focus_ring(2.0, 0.0, t.ink)
    };
    let status = s.column(h).filter(|_| s.has_app(Id::Kanban)).map(|c| {
        open(matches!(s.menu, Some(Menu::Status { .. })), button("status".into(), format!("Status, {}", c.name)))
            .on_press(move |s: &mut App, tx: &mut Tx| popup::open(s, Menu::Status { id, at: At::Key("status".into()) }, tx))
            .max_w(260.0).child(ring(c.stage, 14.0, t)).child(text(c.name.clone()).font(theme::UI).color(t.soft).min_w(0.0).shrink().truncate())
    });
    let date = h.date.map(|d| {
        let words = when::date_words(d, when::today(s.offset));
        open(matches!(&s.menu, Some(Menu::Date { at: At::Key(k), .. }) if k == "date"), button("date".into(), format!("Date, {words}")))
            .on_press(move |s: &mut App, tx: &mut Tx| date(s, id, At::Key("date".into()), tx))
            .child(text(words).font(theme::UI).color(t.soft))
    });
    let tags = h.tags.iter().map(|tag| {
        let (key, name) = (format!("tag:{tag}"), tag.clone());
        open(matches!(&s.menu, Some(Menu::Tag { tag: x, .. }) if x == tag), button(key.clone(), format!("#{tag}"))).max_w(240.0)
            .on_press(move |s: &mut App, tx: &mut Tx| popup::open(s, Menu::Tag { id, tag: name.clone(), at: At::Key(key.clone()) }, tx))
            .child(tags::hash(t, tag, false))
    });
    let given = crate::given::on(s, h);
    let people = (!given.is_empty()).then(|| {
        let names = given.iter().map(|p| s.called(*p)).collect::<Vec<_>>().join(", ");
        open(matches!(s.menu, Some(Menu::People { .. })), button("people".into(), format!("People, {names}"))).help(names.clone())
            .on_press(move |s: &mut App, tx: &mut Tx| popup::open(s, Menu::People { id, at: At::Key("people".into()) }, tx))
            .child(crate::given::faces(s, t, t.paper, &given, 22.0, 6))
            .children(if let [one] = given[..] { Some(text(s.called(one)).font(theme::UI).color(t.soft).max_w(180.0).truncate()) } else { None })
    });
    let adding = matches!(&s.menu, Some(Menu::Add { at: At::Key(k), .. } | Menu::Date { at: At::Key(k), .. } | Menu::People { at: At::Key(k), .. }) if k == "add-detail");
    let plus = open(adding, el().key("add-detail").size(if t.phone { 40.0 } else { 28.0 }, if t.phone { 34.0 } else { 28.0 }).radius(6.0).center().hover_fill(t.wash).role("button").label("Add a tag or date")
        .help("Add a tag or date").help_keys(s.keys.caps("notes_tag")).focusable(true).focus_ring(2.0, 0.0, t.ink)
        .on_press(move |s: &mut App, tx: &mut Tx| add(s, id, At::Key("add-detail".into()), tx))
        .child(icon(&icons::PLUS, 16.0).color(t.soft)));
    // On a phone the bar has no room for the folder.
    let place = (t.phone && h.trashed.is_none()).then(|| {
        let name = s.place_name(h).to_owned();
        let b = button("crumb".into(), format!("Folder, {name}")).max_w(200.0).child(text(name).font(theme::UI).color(t.soft).truncate());
        if s.may_take(h) { b.on_press(move |s: &mut App, tx: &mut Tx| popup::move_note(s, id, At::Key("crumb".into()), tx)) } else { b }
    });
    let about = if t.phone { crate::when::short(h.edited, when::now(), s.offset) } else { about };
    row().w_full().flex_wrap().gap(2.0).ml(-7.0).mt(if t.phone { 8.0 } else { 12.0 }).mb(if t.phone { 18.0 } else { 28.0 })
        .children(place)
        .child(row().h(if t.phone { 34.0 } else { 28.0 }).px(7.0).items_center().min_w(0.0).shrink().child(text(about).font(theme::UI).color(t.soft).min_w(0.0).shrink().truncate()))
        .children(status).children(people).children(date).children(tags).children((h.trashed.is_none() && s.may_edit(h)).then_some(plus))
}

// The windows.

fn small(t: Theme, w: f32, label: &str) -> El {
    sheet(t).w(w).px(14.0).py(14.0).gap(10.0).role("dialog").label(label.to_owned())
}

fn added(s: &mut App, tx: &mut Tx) {
    let Some(Menu::Add { id, edit, .. }) = &s.menu else { return };
    let (id, tag) = (*id, edit.text.clone());
    if tags::name(&tag).is_empty() {
        return;
    }
    popup::close(s, tx);
    s.add_tag(id, &tag);
}

pub fn add_menu(s: &App, t: Theme, id: u64, at: &At, edit: &rune::TextEdit) -> El {
    let field = ui::input(edit, "new-tag", "Add a tag", t)
        .on_edit_opt(|s: &mut App| match &mut s.menu { Some(Menu::Add { edit, .. }) => Some(edit), _ => None })
        .on_submit(added);
    let hints: Vec<El> = s.tag_hints(id, &edit.text).into_iter().map(|tag| {
        el().key(format!("hint-{tag}")).h(if t.phone { 40.0 } else { 28.0 }).px(7.0).radius(6.0).center().hover_fill(t.wash).role("button").label(format!("#{tag}")).max_w(220.0)
            .focusable(true).focus_ring(2.0, -1.0, t.ink).child(tags::hash(t, &tag, false))
            .on_press(move |s: &mut App, tx: &mut Tx| {
                popup::close(s, tx);
                s.add_tag(id, &tag);
            })
    }).collect();
    // How a note gets on a board without being there first.
    let start = kanban::first_column(s, s.note(id).and_then(|h| h.folder)).filter(|_| s.has_app(Id::Kanban) && s.note(id).is_some_and(|h| h.status.is_none()));
    let board = start.map(|c| ui::outline_with(t, "add-status", &icons::KANBAN, "Add to the board").w_full().h(t.tall(34.0)).on_press(move |s: &mut App, tx: &mut Tx| {
        popup::close(s, tx);
        s.set_status(id, Some(c.id.clone()), tx);
    }));
    let here = at.clone();
    let people = s.note(id).is_some_and(|h| crate::given::may(s, h)).then(|| ui::outline_with(t, "add-people", &icons::PEOPLE, "Assign it to somebody").w_full().h(t.tall(34.0))
        .on_press(move |s: &mut App, tx: &mut Tx| popup::open(s, Menu::People { id, at: here.clone() }, tx)));
    let at = at.clone();
    let have = s.note(id).and_then(|h| h.date);
    let words = have.map_or("Add a date".into(), |d| when::date_words(d, when::today(s.offset)));
    small(t, 308.0, "Add a tag or date")
        .child(row().w_full().gap(8.0).items_center().child(ui::boxed(t, None, edit.focused, field).grow(1.0).min_w(0.0))
            .child(ui::primary(t, "add-tag", "Add").h(t.tall(36.0)).on_press(added)))
        .children((!hints.is_empty()).then(|| row().w_full().flex_wrap().gap(1.0).ml(-3.0).children(hints)))
        .child(ui::outline_with(t, "add-date", &icons::CALENDAR, &words).w_full().h(t.tall(34.0))
            .on_press(move |s: &mut App, tx: &mut Tx| date(s, id, at.clone(), tx)))
        .children(people)
        .children(board)
}

/// Takes what is typed, when it says a day. A time alone is for today.
fn dated(s: &mut App, tx: &mut Tx) {
    let today = when::today(s.offset);
    let had = match &s.menu {
        Some(Menu::Date { id, .. }) => s.note(*id).and_then(|h| h.date).and_then(|d| d.minute),
        Some(Menu::Plan { note, block, .. }) => crate::apps::tasks::plan_of(s, *note, *block).and_then(|p| p.minute),
        _ => return,
    };
    let Some(d) = typed(s) else { return };
    let time = d.time.text.trim().to_owned();
    let minute = when::read_time(&time);
    let day = if d.day.text.trim().is_empty() { minute.map(|_| today) } else { when::read_day(&d.day.text, today) };
    let Some(day) = day else { return };
    d.month = month_of(day);
    // A time half typed changes nothing yet.
    let date = Some(Date { day, minute: if time.is_empty() { None } else { minute.or(had) } });
    match s.menu {
        Some(Menu::Date { id, .. }) => s.set_date(id, date),
        Some(Menu::Plan { note, block, .. }) => crate::planned::set_day(s, note, block, date, tx),
        _ => {}
    }
}

pub fn date_menu(s: &App, t: Theme, id: u64, d: &Dating) -> El {
    let now = s.note(id).and_then(|h| h.date);
    small(t, 289.0, "Date").child(calendar(s, t, d, now.map(|d| d.day)))
        .children(now.is_some().then(|| ui::plain(t, "no-date", "Remove date").w_full().on_press(move |s: &mut App, tx: &mut Tx| {
            popup::close(s, tx);
            s.set_date(id, None);
        })))
}

/// Fields for a day and a time, and a month to pick from. `now` is the day it has.
pub fn calendar(s: &App, t: Theme, d: &Dating, now: Option<i64>) -> El {
    let today = when::today(s.offset);
    let day = ui::input(&d.day, "day", "14 Nov, tomorrow", t)
        .on_edit_opt(|s: &mut App| typed(s).map(|d| &mut d.day))
        .on_input_change(dated).on_submit(popup::close);
    let time = ui::input(&d.time, "time", "Time", t)
        .on_edit_opt(|s: &mut App| typed(s).map(|d| &mut d.time))
        .on_input_change(dated).on_submit(popup::close);
    let unclear = !d.day.text.trim().is_empty() && when::read_day(&d.day.text, today).is_none();
    let step = |key: &'static str, by: i64, name: &'static str| {
        el().key(key).size(t.tap(28.0), t.tap(28.0)).radius(7.0).center().hover_fill(t.wash).role("button").label(name).focusable(true).focus_ring(2.0, -1.0, t.ink)
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut App| if let Some(d) = typed(s) { d.month += by })
            .child(icon(if by < 0 { &icons::LEFT } else { &icons::RIGHT }, 16.0).color(t.soft))
    };
    let (y, m) = (d.month.div_euclid(12), d.month.rem_euclid(12) + 1);
    let first = when::day(y, m, 1).unwrap_or(today);
    let start = first - when::weekday(first) as i64;
    let cell = || if t.phone { el().grow(1.0).min_w(0.0).h(44.0).center() } else { el().w(37.0).h(32.0).center() };
    let mut grid = col().w_full().child(row().w_full().children(when::DAYS.iter().map(|n| cell().h(24.0).child(ui::small(t, &n[..2])))));
    for week in 0..6 {
        let days = (0..7).map(|i| start + week * 7 + i);
        if week > 0 && when::date(start + week * 7).1 != m {
            break;
        }
        grid = grid.child(row().w_full().children(days.map(|x| {
            let on = now == Some(x);
            let (_, mm, n) = when::date(x);
            let c = if on { t.paper } else if x == today { t.accent } else if mm == m { t.ink } else { t.soft };
            let mut b = el().size(if t.phone { 38.0 } else { 30.0 }, if t.phone { 38.0 } else { 30.0 }).radius(19.0).center().child(text(n.to_string()).font(if on || x == today { theme::UI_STRONG } else { theme::UI }).color(c));
            b = if on { b.fill(t.ink) } else { b.hover_fill(t.wash) };
            cell().key(format!("day{x}")).role("button").label(when::day_words(x, today)).preserve_focus_on_press(true)
                .on_press(move |s: &mut App, tx: &mut Tx| {
                    if let Some(d) = typed(s) {
                        d.day = ui::typing(&when::day_words(x, today));
                    }
                    dated(s, tx);
                })
                .child(b)
        })));
    }
    col().w_full().gap(10.0)
        .child(row().w_full().gap(8.0)
            .child(ui::boxed(t, None, d.day.focused, day).grow(1.0).min_w(0.0))
            .child(ui::boxed(t, None, d.time.focused, time).w(76.0)))
        .children(unclear.then(|| ui::small(t, "Try 14 Nov, tomorrow or fri")))
        .child(row().w_full().items_center().pl(8.0)
            .child(text(format!("{} {y}", when::month_name(m))).font(theme::UI_STRONG).color(t.ink).grow(1.0))
            .child(step("month-back", -1, "Previous month")).child(step("month-on", 1, "Next month")))
        .child(grid)
}

pub fn tag_menu(t: Theme, id: u64, tag: &str) -> El {
    let (a, b, c) = (tag.to_owned(), tag.to_owned(), tag.to_owned());
    list(t, &format!("#{tag}")).min_w(250.0)
        .child(act("t-all", &icons::TAG, format!("See all #{tag}"), t, move |s, _| s.go(Scope::Tag(tags::fixed(&a)))))
        .child(act("t-drop", &icons::X, "Remove from this note", t, move |s, tx| s.drop_tag(id, &b, tx)))
        .child(act("t-every", &icons::PEN, "Rename or remove everywhere", t, move |s, tx| tags::open_at(s, &c, tx)))
}

pub fn status_menu(s: &App, t: Theme, id: u64) -> El {
    let Some(h) = s.note(id) else { return sheet(t) };
    let now = s.column(h).map(|c| c.id.clone());
    let rows = s.columns(h.folder).iter().enumerate().map(|(i, c)| {
        let (key, on) = (c.id.clone(), now.as_ref() == Some(&c.id));
        row().key(format!("st{i}")).w_full().h(t.row(32.0)).px(10.0).gap(11.0).items_center().radius(8.0).hover_fill(t.chosen).role("menuitemradio")
            .label(c.name.clone()).checked(on).focusable(true).focus_ring(2.0, -2.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                popup::close(s, tx);
                if !on {
                    s.set_status(id, Some(key.clone()), tx);
                }
            })
            .child(ring(c.stage, 14.0, t))
            .child(text(c.name.clone()).font(t.ui()).color(t.ink).grow(1.0).min_w(0.0).truncate())
            .children(on.then(|| icon(&icons::CHECK, 15.0).color(t.soft)))
    });
    list(t, "Status").children(rows)
        .children(now.is_some().then(|| line(t)))
        .children(now.is_some().then(|| act("st-none", &icons::X, "Remove from the board", t, move |s, tx| s.set_status(id, None, tx))))
}
