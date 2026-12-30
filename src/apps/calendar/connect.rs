//! The windows and menus of calendars from elsewhere: adding one, what is on in it, and our own dates over there.

use rune::{El, TextEdit, Tx, col, el, icon, row, text};

use super::ics::Time;
use super::{ours, outside};
use crate::account;
use crate::app::App;
use crate::apps::dot;
use crate::menu::{line, sheet};
use crate::over::{self, Over};
use crate::popup::{self, At, Menu, Naming, act};
use crate::theme::{self, Theme};
use crate::{icons, ui, when};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// Theirs, here.
    Here,
    /// Ours, there.
    There,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum From {
    #[default]
    Google,
    Outlook,
    Apple,
}

pub struct Connect {
    pub side: Side,
    pub from: From,
    pub edit: TextEdit,
    pub busy: bool,
    pub wrong: Option<String>,
}

impl Connect {
    pub fn new(side: Side) -> Connect {
        Connect { side, from: From::Google, edit: if side == Side::Here { ui::typing("") } else { TextEdit::new("") }, busy: false, wrong: None }
    }
}

fn at(s: &mut App) -> Option<&mut Connect> {
    match &mut s.over {
        Some(Over::Calendars(c)) => Some(c),
        _ => None,
    }
}

pub fn open(s: &mut App, side: Side, tx: &mut Tx) {
    over::open(s, Over::Calendars(Box::new(Connect::new(side))), (side == Side::Here).then_some("calendar-link"), tx);
}

fn add(s: &mut App, tx: &mut Tx) {
    let have: Vec<String> = s.apps.outside.all.iter().map(|x| x.kept.url.clone()).collect();
    let Some(c) = at(s).filter(|c| !c.busy) else { return };
    // To put it right without reaching for the mouse.
    tx.focus_when_shown("calendar-link", false);
    match outside::link(&c.edit.text) {
        Ok(url) if have.contains(&url) => c.wrong = Some("That calendar is here already".into()),
        Ok(url) => {
            (c.busy, c.wrong) = (true, None);
            outside::try_one(s, url);
        }
        Err(e) => c.wrong = Some(e.into()),
    }
}

/// How adding one went: its name, or why not.
pub(super) fn tried(s: &mut App, r: Result<String, String>, tx: &mut Tx) {
    match (r, at(s).is_some()) {
        (Ok(name), here) => {
            if here { over::close(s, tx) }
            s.say(format!("{name} is in your calendar"), None, tx);
        }
        (Err(e), true) => if let Some(c) = at(s) { (c.busy, c.wrong) = (false, Some(e)) },
        // Somebody closed the window before that.
        (Err(e), false) => s.say(e, None, tx),
    }
}

/// How making a link went.
pub(super) fn made(s: &mut App, wrong: Option<String>) {
    if let Some(c) = at(s) {
        (c.busy, c.wrong) = (false, wrong);
    }
}

fn steps(t: Theme, all: &[&str]) -> El {
    col().w_full().gap(8.0).pt(12.0).children(all.iter().enumerate().map(|(i, words)| {
        row().w_full().gap(10.0).items_start()
            .child(el().size(20.0, 20.0).radius(10.0).center().fill(t.wash).child(text((i + 1).to_string()).font(theme::UI_SMALL).color(t.ink)))
            .child(text((*words).to_owned()).font(theme::UI).color(t.ink).grow(1.0).min_w(0.0).wrap())
    }))
}

fn from(t: Theme, now: From) -> El {
    fn to(s: &mut App, f: From) {
        if let Some(c) = at(s) { c.from = f }
    }
    ui::seg(t, "Which calendar", [("from-google", "Google", now == From::Google, |s, _| to(s, From::Google)), ("from-outlook", "Outlook", now == From::Outlook, |s, _| to(s, From::Outlook)),
        ("from-apple", "Apple", now == From::Apple, |s, _| to(s, From::Apple))])
}

fn wrong(t: Theme, c: &Connect) -> El {
    col().w_full().children(c.wrong.clone().map(|w| text(w).font(theme::UI_SMALL).color(t.red).w_full().wrap().pt(8.0).role("alert")))
}

pub fn window(s: &App, c: &Connect, t: Theme, win: (f32, f32)) -> El {
    let (title, body) = match c.side { Side::Here => ("Add a calendar", here(c, t)), Side::There => ("Your dates in another calendar", there(s, c, t)) };
    let page = col().w_full().px(26.0).pt(26.0).pb(24.0).child(text(title).font(theme::UI_PAGE).color(t.ink).w_full().wrap().pr(30.0).pb(6.0)).child(body);
    ui::window_around(t, win, 520.0, title, page)
}

fn said(t: Theme, words: &str) -> El {
    text(words.to_owned()).font(theme::UI).color(t.soft).w_full().wrap()
}

fn here(c: &Connect, t: Theme) -> El {
    let help: &[&str] = match c.from {
        From::Google => &["Open Google Calendar on a computer, then Settings", "On the left, choose your calendar under \u{201c}Settings for my calendars\u{201d}", "Under \u{201c}Integrate calendar\u{201d}, copy the \u{201c}Secret address in iCal format\u{201d}"],
        From::Outlook => &["Open Outlook on the web, then Settings and \u{201c}Shared calendars\u{201d}", "Under \u{201c}Publish a calendar\u{201d}, choose yours and how much it shows, then Publish", "Copy the ICS link"],
        From::Apple => &["Open icloud.com/calendar on a computer", "Point at your calendar on the left and press the button beside it", "Turn on \u{201c}Public Calendar\u{201d} and copy the link"],
    };
    col().w_full()
        .child(said(t, "See what is on in Google, Outlook or iCloud beside your notes. It is only read, and the link stays on this device."))
        .child(ui::label(t, "The link of the calendar").pt(18.0).pb(7.0))
        .child(row().w_full().h(t.tall(40.0)).px(12.0).items_center().radius(8.0).border(1.0, if c.wrong.is_some() { t.red } else if c.edit.focused { t.soft } else { t.line })
            .child(ui::input(&c.edit, "calendar-link", "https://", t).on_edit_opt(|s: &mut App| at(s).map(|c| &mut c.edit)).on_input_change(|s: &mut App, _| if let Some(c) = at(s) { c.wrong = None }).on_submit(add)))
        .child(wrong(t, c))
        .child(ui::label(t, "Where to find it").pt(20.0).pb(7.0)).child(from(t, c.from)).child(steps(t, help))
        .child(row().w_full().pt(22.0).justify_end().child(ui::primary(t, "calendar-add", if c.busy { "Looking\u{2026}" } else { "Add" }).h(36.0).opacity(if c.busy { 0.6 } else { 1.0 }).on_press(add)))
}

fn there(s: &App, c: &Connect, t: Theme) -> El {
    let what = "Your notes with a date, in Google, Outlook or on your phone. The link has their titles and days, and never what is in them.";
    let Some(me) = s.me().filter(|m| m.covered()) else {
        let (words, go) = if s.me().is_some() { (format!("{what} This is part of Plus, {}.", account::PRICE), "Get Plus") } else { (format!("{what} This is part of Plus, {}. Sign in first.", account::PRICE), "Sign in") };
        return col().w_full().child(said(t, &words)).child(row().w_full().pt(22.0).justify_end().child(ui::primary(t, "calendar-plus", go).h(36.0).on_press(|s: &mut App, tx: &mut Tx| account::open(s, tx))));
    };
    let links = ours::links(s);
    let line = |space: Option<i64>, name: String| {
        let link = links.iter().find(|l| l.space == space);
        let key = space.unwrap_or(0);
        let busy = c.busy;
        let end = match link {
            Some(l) => {
                let (url, id) = (l.url.clone(), l.id);
                row().gap(6.0).child(ui::plain(t, format!("cal-stop{key}"), "Stop").on_press(move |s: &mut App| ours::unmake(s, id)))
                    .child(ui::primary(t, format!("cal-copy{key}"), "Copy link").on_press(move |s: &mut App, tx: &mut Tx| {
                        tx.copy(url.clone());
                        s.say("Link copied. Whoever has it can see these dates", None, tx);
                    }))
            }
            None => ui::outline(t, format!("cal-make{key}"), "Make a link").opacity(if busy { 0.6 } else { 1.0 }).on_press(move |s: &mut App, _: &mut Tx| {
                if let Some(c) = at(s).filter(|c| !c.busy) {
                    (c.busy, c.wrong) = (true, None);
                    ours::make(s, space);
                }
            }),
        };
        row().w_full().min_h(52.0).py(8.0).gap(10.0).items_center().border_sides([0.0, 0.0, 1.0, 0.0], t.hair)
            .child(text(name).font(theme::UI_ON).color(t.ink).grow(1.0).min_w(0.0).truncate()).child(end)
    };
    let all = || me.spaces.iter().filter(|x| x.within == 0);
    let many = all().count() > 1;
    let mut rows = vec![line(None, if many { "Everything".into() } else { "All your dates".into() })];
    if many {
        rows.extend(all().map(|x| line(Some(x.id), if x.personal && x.role == crate::sync::wire::Role::Owner { "Personal".into() } else { x.name.clone() })));
    }
    let help: &[&str] = match c.from {
        From::Google => &["Open Google Calendar on a computer", "Beside \u{201c}Other calendars\u{201d}, press \u{201c}Add other calendars\u{201d}, then \u{201c}From URL\u{201d}", "Paste the link and press \u{201c}Add calendar\u{201d}. It is on your phone too then"],
        From::Outlook => &["Open the calendar in Outlook on the web", "Press \u{201c}Add calendar\u{201d}, then \u{201c}Subscribe from web\u{201d}", "Paste the link and press \u{201c}Import\u{201d}"],
        From::Apple => &["On a Mac, open Calendar, then File and \u{201c}New Calendar Subscription\u{201d}", "On an iPhone, open Calendar, then Calendars, \u{201c}Add Calendar\u{201d} and \u{201c}Add Subscription Calendar\u{201d}", "Paste the link and choose iCloud to have it on all your devices"],
    };
    col().w_full().child(said(t, what)).child(el().h(10.0)).children(rows).child(wrong(t, c))
        .child(ui::label(t, "How to add it").pt(20.0).pb(7.0)).child(from(t, c.from)).child(steps(t, help))
        .child(said(t, "They look for changes a few times a day, so a new date can take some hours to show up there.").pt(14.0))
}

/// "Mon 28 Dec, 10:00 to 11:00".
fn when_words(s: &App, x: Time) -> String {
    let today = when::today(s.offset);
    let from = when::date_words(x.start, today);
    if x.end == x.start {
        return from;
    }
    let to = match x.end.minute { Some(m) if x.end.day == x.start.day => when::clock(m), _ => when::date_words(x.end, today) };
    format!("{from} to {to}")
}

/// An event, and a note for it.
pub fn event_menu(s: &App, t: Theme, id: u64, time: Time) -> Option<El> {
    let x = s.apps.outside.all.iter().find(|x| x.kept.id == id)?;
    let e = x.event(&time)?;
    let name = if e.title.is_empty() { "Busy".to_owned() } else { e.title.clone() };
    let more = |i: &'static rune::Icon, words: String| row().w_full().gap(10.0).items_start().child(el().pt(1.0).child(icon(i, 15.0).color(t.soft))).child(text(words).font(theme::UI).color(t.ink).grow(1.0).min_w(0.0).wrap().max_lines(4));
    let who = (!e.who.is_empty()).then(|| {
        let some = e.who.iter().take(6).cloned().collect::<Vec<_>>().join(", ");
        more(&icons::PEOPLE, if e.who.len() > 6 { format!("{some} and {} more", e.who.len() - 6) } else { some })
    });
    let has = s.note_of(x, &time).is_some();
    let join = e.join.clone().map(|url| ui::outline(t, "event-join", "Join").grow(1.0).on_press(move |s: &mut App, tx: &mut Tx| {
        popup::close(s, tx);
        if tx.open_url_redacted(&url).is_err() { s.say("The browser didn\u{2019}t open", None, tx) }
    }));
    Some(sheet(t).w(320.0).role("dialog").label(name.clone()).child(col().w_full().px(12.0).pt(10.0).pb(12.0).gap(9.0)
        .child(row().w_full().gap(10.0).items_start().child(el().w(15.0).pt(6.0).child(dot(x.color(t), 9.0))).child(text(name).font(theme::UI_PART_SMALL).color(t.ink).grow(1.0).min_w(0.0).wrap().max_lines(3)))
        .child(more(&icons::TIME, when_words(s, time)))
        .children((!e.place.is_empty()).then(|| more(&icons::PLACE, e.place.clone())))
        .children(who)
        .child(more(&icons::CALENDAR, x.kept.name.clone()))
        .child(row().w_full().pt(6.0).gap(8.0).children(join).child(ui::primary(t, "event-note", if has { "Open the note" } else { "Make a note" }).grow(1.0).on_press(move |s: &mut App, tx: &mut Tx| {
            popup::close(s, tx);
            outside::write(s, id, time, tx);
        })))))
}

/// What can be done with a calendar from elsewhere.
pub fn calendar_menu(s: &App, t: Theme, id: u64, at: &At) -> Option<El> {
    let x = s.apps.outside.all.iter().find(|x| x.kept.id == id)?;
    let at = at.clone();
    let heard = if x.kept.at == 0 { "Not here yet".to_owned() } else {
        let w = when::short(x.kept.at, when::now(), s.offset);
        if w.contains(':') { format!("As of {w}") } else { format!("As of {}", if w == "Yesterday" { "yesterday" } else { &w }) }
    };
    let words = match &x.trouble { Some(w) => format!("{w}. {heard}."), None => format!("{heard}.") };
    Some(popup::list(t, &x.kept.name).w(264.0)
        .child(text(words).font(theme::UI_SMALL).color(if x.trouble.is_some() { t.red } else { t.soft }).w_full().wrap().px(9.0).py(6.0)).child(line(t))
        .child(act("m-renew", &icons::RENEW, "Update now", t, move |s, _| outside::renew(s, id)))
        .child(act("m-rename", &icons::PEN, "Rename", t, move |s, tx| popup::name(s, Naming::Outside(id), at.clone(), tx)))
        .child(line(t)).child(popup::dots(t, Some(&x.kept.color), false, move |s, c| outside::change(s, id, |k| k.color = c.unwrap_or_default().to_owned())))
        .child(line(t)).child(act("m-remove", &icons::TRASH, "Remove calendar", t, move |s, tx| outside::remove(s, id, tx))))
}

/// The calendars from elsewhere, below the folders, and how to have more.
pub fn list(s: &App, t: Theme) -> Vec<El> {
    if s.is_client() {
        return Vec::new();
    }
    let all = &s.apps.outside.all;
    let mut out = vec![ui::label(t, "Other calendars").pt(18.0).pb(4.0)];
    out.extend(all.iter().map(|x| {
        let (id, on, name) = (x.kept.id, !x.kept.off, x.kept.name.clone());
        let key = format!("co{id:x}");
        let more = key.clone() + "-more";
        let open = matches!(&s.menu, Some(Menu::Outside { id: i, .. }) if *i == id);
        let b = super::tick(x.color(t), on);
        let says = if x.trouble.is_some() { format!("{name} isn\u{2019}t up to date") } else { format!("More for {name}") };
        row().w_full().h(t.tall(30.0)).gap(4.0).items_center()
            .child(row().key(key).grow(1.0).min_w(0.0).h_full().gap(10.0).items_center().radius(6.0)
                .role("checkbox").label(name.clone()).checked(on).focusable(true).focus_ring(2.0, 2.0, t.ink).preserve_focus_on_press(true)
                .on_press(move |s: &mut App| outside::change(s, id, |k| k.off = !k.off))
                .child(b).child(text(name.clone()).font(t.ui()).color(t.ink).grow(1.0).min_w(0.0).truncate()))
            .child(crate::list::lit(crate::list::tool("cal-more", if x.trouble.is_some() { &icons::RENEW } else { &icons::MORE }, if x.trouble.is_some() { "Not up to date" } else { "More" }, t).label(says).key(more.clone()), open, t)
                .on_press(move |s: &mut App, tx: &mut Tx| popup::open(s, Menu::Outside { id, at: At::Key(more.clone()) }, tx)))
    }));
    let link = |key: &'static str, i: &'static rune::Icon, name: &'static str, side: Side| {
        row().key(key).w_full().h(t.tall(30.0)).gap(10.0).items_center().radius(6.0).hover_fill(t.wash).role("button").label(name).focusable(true).focus_ring(2.0, 2.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| open(s, side, tx))
            .child(el().w(16.0).center().child(icon(i, 15.0).color(t.soft))).child(text(name).font(t.ui()).color(t.soft).grow(1.0).min_w(0.0).truncate())
    };
    out.push(link("cal-add", &icons::PLUS, "Add a calendar", Side::Here));
    out.extend(s.can_sync().then(|| link("cal-ours", &icons::SHARE, "Show your dates in another calendar", Side::There)));
    out
}
