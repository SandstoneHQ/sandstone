//! Who can open something: the menu under Share for a note, a folder or a canvas, the window with the people of a
//! space, and invitations.

use rune::{El, TextEdit, Tx, col, el, icon, row, text};
use rune_json::{Value, json};

use crate::app::App;
use crate::over::{self, Over};
use crate::popup::{self, At, Menu};
use crate::spaces::{self, Within};
use crate::sync::http::Fail;
use crate::sync::wire::{self, Invite, Level, Person, Role};
use crate::theme::{self, Theme};
use crate::{account, icons, list, people, public, ui, words};

/// What is shared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Note(u64),
    Folder(u64),
    Canvas(u64),
    Space(u64),
}

pub struct Share {
    pub what: What,
    pub edit: TextEdit,
    pub level: Level,
    pub busy: bool,
    pub wrong: Option<String>,
    /// Invitations that nobody has answered.
    pub sent: Vec<Sent>,
    /// The person whose choices are shown.
    pub open: Option<i64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sent {
    pub id: i64,
    pub email: String,
    pub item: u64,
    pub level: Option<Level>,
}

/// Where it is and what it is called.
struct Thing {
    id: u64,
    space: spaces::Id,
    folder: Option<u64>,
    name: String,
    word: &'static str,
}

impl Share {
    pub fn of(what: What) -> Share {
        Share { what, edit: ui::typing(""), level: Level::Edit, busy: false, wrong: None, sent: Vec::new(), open: None }
    }
}

fn thing(s: &App, what: What) -> Option<Thing> {
    Some(match what {
        What::Note(id) => {
            let h = s.note(id)?;
            Thing { id, space: h.space, folder: h.folder, name: crate::library::title(h).to_owned(), word: "note" }
        }
        What::Folder(id) => {
            let f = s.folder(id)?;
            Thing { id, space: f.space, folder: Some(id), name: f.name.clone(), word: "folder" }
        }
        What::Canvas(id) => {
            let c = s.apps.canvas.all.iter().find(|c| c.id == id)?;
            Thing { id, space: c.space, folder: None, name: c.name.clone(), word: "canvas" }
        }
        What::Space(id) => Thing { id: 0, space: Some(id), folder: None, name: s.space_name(Some(id)).to_owned(), word: "space" },
    })
}

fn at(s: &mut App) -> Option<&mut Share> {
    if let Some(Over::People(x)) = &mut s.over {
        return Some(x);
    }
    match &mut s.menu { Some(Menu::Share { x, .. }) => Some(x), _ => None }
}

/// Shares what is shown: the open note, or the canvas.
pub fn open_here(s: &mut App, tx: &mut Tx) -> bool {
    if !s.can_sync() {
        return false;
    }
    let what = if let Some(c) = s.drawing() { Some(What::Canvas(c.0)) } else { s.open.as_ref().filter(|h| s.in_notes() && h.trashed.is_none()).map(|h| What::Note(h.id)) };
    let Some(what) = what else { return false };
    open(s, what, At::Key("share".into()), tx);
    true
}

pub fn open(s: &mut App, what: What, at: At, tx: &mut Tx) {
    s.save_now();
    popup::open(s, Menu::Share { x: Box::new(Share::of(what)), at }, tx);
    begin(s, tx);
}

pub fn open_people(s: &mut App, space: u64, tx: &mut Tx) {
    over::open(s, Over::People(Box::new(Share::of(What::Space(space)))), None, tx);
    begin(s, tx);
}

fn begin(s: &mut App, tx: &mut Tx) {
    if may_invite(s) {
        if !s.phone.get() {
            tx.focus_when_shown("share-who", false);
        }
        look(s);
    }
}

/// Everything that is needed to let somebody in is there.
fn may_invite(s: &mut App) -> bool {
    let Some(what) = at(s).map(|x| x.what) else { return false };
    s.me().is_some_and(|m| m.plus) && thing(s, what).and_then(|x| s.shared(x.space).map(|x| x.role != Role::Guest)).unwrap_or(false)
}

fn space_of(s: &App, what: What) -> Option<i64> {
    thing(s, what).and_then(|x| s.shared(x.space)).map(|x| x.id)
}

fn look(s: &mut App) {
    let Some(what) = at(s).map(|x| x.what) else { return };
    let Some(space) = space_of(s, what) else { return };
    s.call("GET", format!("/spaces/{space}/invites"), None, |s, r, _| if let (Some(x), Ok(v)) = (at(s), r) {
        x.sent = v.as_array().unwrap_or_default().iter().map(|i| Sent { id: wire::id(i, "id"), email: wire::text(i, "email"), item: wire::id(i, "item") as u64, level: Level::read(&wire::text(i, "level")) }).collect();
    });
}

fn ask(s: &mut App, method: &'static str, path: String, body: Option<Value>, then: impl FnOnce(&mut App, &mut Tx) + Send + 'static) {
    if let Some(x) = at(s) {
        (x.busy, x.wrong) = (true, None);
    }
    s.call(method, path, body, move |s, r, tx| {
        if let Some(x) = at(s) {
            x.busy = false;
        }
        match r {
            Ok(_) => then(s, tx),
            Err(f) => fail(s, f, tx),
        }
    });
}

fn fail(s: &mut App, f: Fail, tx: &mut Tx) {
    // It was made a moment ago and is still on its way.
    let words = if f.code == 404 && s.sync.left > 0 { "This isn\u{2019}t synced yet. Try again in a moment".into() } else { f.words };
    match at(s) {
        Some(x) => x.wrong = Some(words),
        None => s.say(words, None, tx),
    }
}

/// People from elsewhere whose name or address is being typed, and those of them who can open it already.
fn found<'a>(s: &'a App, x: &Share, of: &Thing) -> (Vec<&'a Person>, Option<&'a Person>) {
    let typed = words::fold(x.edit.text.trim());
    if typed.is_empty() {
        return (Vec::new(), None);
    }
    let mut all: Vec<&Person> = s.everybody().filter(|p| !s.is_me(p.id) && (words::fold(&p.name).contains(&typed) || words::fold(&p.email).contains(&typed))).collect();
    // The entry that says the address, which only those in a space with them see.
    all.sort_by_key(|p| (p.name.to_lowercase(), p.id, p.email.is_empty()));
    all.dedup_by_key(|p| p.id);
    let in_ = |p: &Person| s.shared(of.space).is_some_and(|x| x.people.iter().any(|q| q.id == p.id && q.role != Role::Guest)) || of.id != 0 && s.guests_of(of.id, of.space, of.folder).any(|g| g.0.id == p.id);
    let has = all.iter().copied().find(|p| in_(p));
    all.retain(|p| !in_(p) && !p.email.is_empty());
    all.truncate(4);
    (all, has)
}

fn send(s: &mut App, tx: &mut Tx) {
    let Some(Share { what, .. }) = at(s) else { return };
    let what = *what;
    let Some(of) = thing(s, what) else { return };
    let x = match (&s.over, &s.menu) { (Some(Over::People(x)), _) | (_, Some(Menu::Share { x, .. })) => x, _ => return };
    if x.busy {
        return;
    }
    let typed = x.edit.text.trim().to_owned();
    let email = if typed.contains('@') { Some(typed.clone()) } else { found(s, x, &of).0.first().map(|p| p.email.clone()) };
    match email {
        Some(e) => invite(s, &e, tx),
        None => if let Some(x) = at(s).filter(|_| !typed.is_empty()) {
            x.wrong = Some("Type their email address".into());
        }
    }
}

fn invite(s: &mut App, email: &str, _: &mut Tx) {
    let Some((what, level)) = at(s).map(|x| (x.what, x.level)) else { return };
    let (Some(of), Some(space)) = (thing(s, what), space_of(s, what)) else { return };
    let body = if of.id == 0 { json!({ "email": email }) } else { json!({ "email": email, "item": of.id.to_string(), "level": level.id(), "name": of.name.as_str() }) };
    let email = email.to_owned();
    ask(s, "POST", format!("/spaces/{space}/invites"), Some(body), move |s, tx| {
        if let Some(x) = at(s) {
            x.edit = ui::typing("");
            tx.focus("share-who", false);
        }
        s.say(format!("{email} is invited"), None, tx);
        look(s);
    });
}

fn take_back(s: &mut App, id: i64) {
    ask(s, "DELETE", format!("/invites/{id}"), None, |s, _| look(s));
}

fn let_in(s: &mut App, who: i64, level: Option<Level>) {
    let Some(what) = at(s).map(|x| x.what) else { return };
    let (Some(of), Some(space)) = (thing(s, what), space_of(s, what)) else { return };
    let name = s.called(who);
    let body = json!({ "item": of.id.to_string(), "level": level.map_or("none", Level::id) });
    ask(s, "PATCH", format!("/spaces/{space}/people/{who}"), Some(body), move |s, tx| if level.is_none() {
        if let Some(x) = at(s) {
            x.open = None;
        }
        s.say(format!("{name} can\u{2019}t open this any more"), None, tx);
    });
}

fn remove(s: &mut App, space: u64, who: i64) {
    let name = s.called(who);
    let of = s.space_name(Some(space)).to_owned();
    ask(s, "DELETE", format!("/spaces/{space}/people/{who}"), None, move |s, tx| {
        if let Some(x) = at(s) {
            x.open = None;
        }
        s.say(format!("{name} isn\u{2019}t in {of} any more"), None, tx);
    });
}

fn give(s: &mut App, space: u64, who: i64) {
    let name = s.called(who);
    let of = s.space_name(Some(space)).to_owned();
    ask(s, "POST", format!("/spaces/{space}/owner"), Some(json!({ "user": who.to_string() })), move |s, tx| {
        if let Some(x) = at(s) {
            x.open = None;
        }
        s.say(format!("{of} belongs to {name} now"), None, tx);
    });
}

/// Out of a space of somebody else. What is in it goes from this device.
pub fn leave(s: &mut App, space: u64, tx: &mut Tx) {
    let Some(me) = s.me().map(|m| m.id) else { return };
    s.save_now();
    let of = s.space_name(Some(space)).to_owned();
    if matches!(s.menu, Some(Menu::Spaces { .. })) {
        popup::close(s, tx);
    }
    ask(s, "DELETE", format!("/spaces/{space}/people/{me}"), None, move |s, tx| {
        over::close(s, tx);
        s.say(format!("You left {of}"), None, tx);
    });
}

// Invitations to this person.

pub fn accept(s: &mut App, id: i64, tx: &mut Tx) {
    let Some(v) = s.me().and_then(|m| m.invites.iter().find(|i| i.id == id)).cloned() else { return };
    if s.sync.answering.replace(id).is_some() {
        return;
    }
    let _ = tx;
    let old = s.spaces.iter().map(|x| x.id).collect();
    s.call("POST", format!("/invites/{id}"), None, move |s, r, tx| {
        s.sync.answering = None;
        match r {
            Ok(_) => {
                s.sync.joined = Some(old);
                let needs = v.level == "member" && s.me().is_some_and(|m| !m.plus);
                let words = if needs { format!("You are in {}. Get Plus to write in it", v.space) } else if v.level == "member" { format!("You are in {}", v.space) } else { format!("{} is shared with you now", name(&v)) };
                s.say(words, None, tx);
            }
            Err(f) => s.say(f.words, None, tx),
        }
    });
}

fn name(v: &Invite) -> &str {
    if v.level == "member" || v.name.is_empty() { &v.space } else { &v.name }
}

pub fn decline(s: &mut App, id: i64) {
    if let Some(m) = &mut s.sync.me {
        m.invites.retain(|i| i.id != id);
    }
    s.call("DELETE", format!("/invites/{id}"), None, |s, r, tx| if let Err(f) = r { s.say(f.words, None, tx) });
}

/// What somebody is invited to, and by whom, with a yes and a no.
pub fn invites(s: &App, t: Theme, side: bool) -> El {
    let Some(me) = s.me() else { return el() };
    let most = if side { 2 } else { 50 };
    let rows = me.invites.iter().take(most).map(|v| {
        let (id, busy) = (v.id, s.sync.answering == Some(v.id));
        let may = match v.level.as_str() { "read" => ", to read", "comment" => ", to comment", _ => "" };
        let (what, kind) = if v.level == "member" { (v.space.clone(), "") } else { (name(v).to_owned(), match v.kind.as_str() { "folder" => "the folder ", "canvas" => "the canvas ", _ => "the note " }) };
        col().key(format!("invite{id:x}")).w_full().px(12.0).py(11.0).gap(9.0).radius(10.0).fill(t.field).border(1.0, t.line).role("group").label("Invitation")
            .child(col().w_full()
                .child(text(v.by.clone()).font(theme::UI_SMALL).color(t.soft).w_full().truncate().help(v.by.clone()))
                .child(text(format!("Invites you to {kind}{what}{may}")).font(theme::UI_ON).color(t.ink).w_full().wrap().max_lines(3)))
            .child(row().gap(6.0)
                .child(ui::primary(t, format!("join{id:x}"), if busy { "One moment" } else { "Join" }).h(t.tall(30.0)).on_press(move |s: &mut App, tx: &mut Tx| accept(s, id, tx)))
                .child(ui::plain(t, format!("decline{id:x}"), "No thanks").h(t.tall(30.0)).on_press(move |s: &mut App, _: &mut Tx| decline(s, id))))
    });
    let more = me.invites.len().saturating_sub(most);
    col().w_full().gap(8.0).children(rows).children((more > 0).then(|| {
        ui::plain(t, "invites-more", &format!("{more} more")).on_press(account::open)
    }))
}

// Drawing.

/// Beside somebody's name, and it opens the choices for them.
fn choices(t: Theme, key: String, words: &str, on: bool, who: i64) -> El {
    row().key(key).h(if t.phone { 40.0 } else { 28.0 }).pl(9.0).pr(6.0).gap(4.0).items_center().radius(7.0).fill(if on { t.chosen } else { t.lift }).hover_fill(t.wash).role("button").label(words.to_owned()).expanded(on)
        .focusable(true).focus_ring(2.0, -2.0, t.ink)
        .on_press(move |s: &mut App| if let Some(x) = at(s) { x.open = if x.open == Some(who) { None } else { Some(who) } })
        .child(text(words.to_owned()).font(theme::UI_SMALL).color(t.soft))
        .child(icon(&icons::CHEV, 13.0).color(t.soft).rotate(if on { -std::f32::consts::FRAC_PI_2 } else { std::f32::consts::FRAC_PI_2 }))
}

pub fn can(l: Level) -> &'static str {
    match l { Level::Read => "Can read", Level::Comment => "Can comment", Level::Edit => "Can edit" }
}

fn levels(t: Theme, key: &str, now: Level, pick: impl Fn(&mut App, Level) + Clone + 'static) -> El {
    let mut r = row().w_full().h(if t.phone { 42.0 } else { 32.0 }).px(2.0).py(2.0).radius(8.0).fill(t.chosen).role("radiogroup").label("What they can do");
    for l in Level::ALL {
        let (on, pick) = (l == now, pick.clone());
        let b = el().key(format!("{key}{}", l.id())).grow(1.0).flex_basis(0.0).min_w(0.0).h_full().radius(6.0).center().role("radio").label(can(l)).checked(on)
            .focusable(true).focus_ring(2.0, 0.0, t.ink).preserve_focus_on_press(true).on_press(move |s: &mut App| pick(s, l))
            .child(text(can(l)).font(if on { theme::UI_LABEL } else { theme::UI_SMALL }).color(if on { t.ink } else { t.soft }));
        r = r.child(if on { b.fill(t.seg).border(1.0, t.hair).shadow(1.0, 2.0, rune::Color::BLACK.alpha(0.08)) } else { b.hover_fill(t.wash) });
    }
    r
}

fn field(s: &App, x: &Share, of: &Thing, t: Theme) -> El {
    let hint = if of.id == 0 { "Email address" } else { "Name or email address" };
    let input = ui::input(&x.edit, "share-who", hint, t).on_edit_opt(|s: &mut App| at(s).map(|x| &mut x.edit))
        .on_input_change(|s: &mut App, _| if let Some(x) = at(s) { x.wrong = None }).on_submit(send);
    let (some, has) = found(s, x, of);
    let rows = some.into_iter().map(|p| {
        let email = p.email.clone();
        row().key(format!("invite-{:x}", p.id)).w_full().h(t.row(38.0)).px(8.0).gap(10.0).items_center().radius(8.0).hover_fill(t.wash).role("button").label(format!("Invite {}", p.name)).focusable(true).focus_ring(2.0, -2.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| invite(s, &email, tx))
            .child(people::mark(s, p.id, 24.0)).child(text(p.name.clone()).font(theme::UI).color(t.ink)).child(text(p.email.clone()).font(theme::UI_SMALL).color(t.soft).min_w(0.0).shrink().truncate())
    }).collect::<Vec<_>>();
    let none = rows.is_empty();
    col().w_full().gap(8.0)
        .child(row().w_full().gap(8.0)
            .child(row().grow(1.0).min_w(0.0).h(t.tall(38.0)).px(12.0).items_center().radius(8.0).border(1.0, if x.wrong.is_some() { t.red } else if x.edit.focused { t.soft } else { t.line }).child(input))
            .child(ui::primary(t, "share-go", "Invite").h(t.tall(38.0)).opacity(if x.busy { 0.6 } else { 1.0 }).on_press(send)))
        .children(x.wrong.clone().map(|w| text(w).font(theme::UI_SMALL).color(t.red).w_full().wrap().role("alert")))
        .children((!none).then(|| col().w(if of.id == 0 { 436.0 } else { 336.0 }).mx(-4.0).children(rows)))
        .children(has.filter(|_| none).map(|p| text(format!("{} can already open this", p.name)).font(theme::UI_SMALL).color(t.soft).px(4.0).w_full().wrap_anywhere()))
        .children((of.id != 0).then(|| levels(t, "share-", x.level, |s, l| if let Some(x) = at(s) { x.level = l })))
}

/// What is missing before anything can be shared, with the button that gets it.
fn before(s: &App, x: &Share, t: Theme) -> Option<El> {
    let page = |words: String, button: &'static str| col().w_full().gap(12.0)
        .child(text(words).font(theme::UI).color(t.soft).w_full().wrap())
        .child(ui::primary(t, "share-account", button).w_full().h(t.tall(38.0)).on_press(|s: &mut App, tx: &mut Tx| account::open(s, tx)));
    match s.me() {
        None => Some(page("Sign in to share this. The people you invite see it in Sandstone and can write in it at the same time as you.".into(), "Sign in")),
        Some(m) if !m.plus && s.shared(thing(s, x.what)?.space).is_none_or(|x| x.role != Role::Guest) => Some(page(format!("Sharing is part of Plus, {}. Guests pay nothing.", account::PRICE), "Get Plus")),
        _ => None,
    }
}

/// Everybody who can open it.
fn who(s: &App, x: &Share, of: &Thing, t: Theme) -> El {
    let mut all = col().w_full();
    let Some(space) = s.shared(of.space) else {
        return all.child(text("It is on its way to the server. Everybody in it shows up here in a moment.").font(theme::UI).color(t.soft).w_full().wrap());
    };
    let (mine, owner) = (space.role != Role::Guest, space.role == Role::Owner);
    let small = |w: &str| text(w.to_owned()).font(theme::UI_SMALL).color(t.soft).pr(6.0);
    if let What::Space(id) = x.what {
        let mut members: Vec<&Person> = space.people.iter().filter(|p| p.role != Role::Guest).collect();
        members.sort_by_key(|p| (!s.is_me(p.id), p.role != Role::Owner, p.name.to_lowercase()));
        for p in members {
            let (who, on) = (p.id, x.open == Some(p.id));
            let name = if s.is_me(p.id) { format!("{} (you)", p.name) } else { p.name.clone() };
            let role = if p.role == Role::Owner { "Owner" } else { "Can edit" };
            let r = people::line(t, people::mark(s, p.id, 24.0), &name, &p.email);
            let acts = owner && !s.is_me(p.id);
            all = all.child(r.key(format!("person{who:x}")).child(if acts { choices(t, format!("choices{who:x}"), role, on, who) } else { small(role) }));
            if acts && on {
                all = all.child(row().w_full().pl(34.0).pb(8.0).gap(6.0)
                    .child(ui::outline(t, "person-remove", "Remove").h(t.tall(30.0)).on_press(move |s: &mut App| remove(s, id, who)))
                    .child(ui::outline(t, "person-give", "Make owner").h(t.tall(30.0)).on_press(move |s: &mut App| give(s, id, who))));
            }
        }
        let guests: Vec<&Person> = space.people.iter().filter(|p| p.role == Role::Guest).collect();
        if !guests.is_empty() {
            all = all.child(text("Only some of it").font(theme::UI_LABEL).color(t.soft).pt(14.0).pb(4.0));
            for p in guests {
                let (who, on) = (p.id, x.open == Some(p.id));
                let what: Vec<String> = p.lets.iter().filter_map(|l| name_of(s, l.item as u64)).collect();
                all = all.child(people::line(t, people::mark(s, p.id, 24.0), &p.name, &what.join(", ")).child(if mine { choices(t, format!("choices{who:x}"), "Guest", on, who) } else { small("Guest") }));
                if mine && on {
                    all = all.child(row().w_full().pl(34.0).pb(8.0).child(ui::outline(t, "person-remove", "Remove").h(t.tall(30.0)).on_press(move |s: &mut App| remove(s, id, who))));
                }
            }
        }
    } else {
        if of.space.is_some() && space.role != Role::Guest {
            let n = s.others_in(of.space) + 1;
            let to = of.space;
            let r = people::line(t, spaces::mark(s, t, Within::Only(of.space)), &space.name, &if n == 1 { "Only you".into() } else { format!("{n} people") });
            all = all.child(r.key("share-space").w_full().radius(8.0).hover_fill(t.wash).role("button").label(format!("People in {}", space.name)).focusable(true).focus_ring(2.0, -2.0, t.ink)
                .on_press(move |s: &mut App, tx: &mut Tx| if let Some(id) = to { open_people(s, id, tx) }).child(small("Can edit")));
        } else if space.role == Role::Guest {
            all = all.child(people::line(t, people::mark(s, 0, 24.0), "You", "").child(small(can(s.allowed(of.id, of.space, of.folder)))));
        } else {
            all = all.child(people::line(t, people::mark(s, 0, 24.0), "You", "").child(small("Owner")));
        }
        for (p, l) in s.guests_of(of.id, of.space, of.folder) {
            let (who, on, own) = (p.id, x.open == Some(p.id), l.item as u64 == of.id);
            let through = if own { String::new() } else { name_of(s, l.item as u64).map(|n| format!("through {n}")).unwrap_or_default() };
            all = all.child(people::line(t, people::mark(s, p.id, 24.0), &p.name, &through).child(if own && mine { choices(t, format!("choices{who:x}"), can(l.level), on, who) } else { small(can(l.level)) }));
            if own && mine && on {
                all = all.child(col().w_full().pb(8.0).gap(6.0)
                    .child(levels(t, "person-", l.level, move |s, to| let_in(s, who, Some(to))))
                    .child(ui::outline(t, "person-remove", "Remove").h(t.tall(30.0)).on_press(move |s: &mut App| let_in(s, who, None))));
            }
        }
    }
    let sent = x.sent.iter().filter(|i| i.item == of.id).map(|i| {
        let id = i.id;
        let face = el().size(24.0, 24.0).min_w(24.0).radius(12.0).center().border(1.0, t.line).child(icon(&icons::INVITE, 13.0).color(t.soft));
        people::line(t, face, &i.email, "").child(small("Invited")).child(list::tool("", &icons::X, "Take the invitation back", t).key(format!("take-back{id:x}")).on_press(move |s: &mut App| take_back(s, id)))
    });
    all.children(sent.collect::<Vec<_>>())
}

/// What a guest was let into is called, when it can be seen here.
fn name_of(s: &App, id: u64) -> Option<String> {
    s.folder(id).map(|f| f.name.clone()).or_else(|| s.note(id).map(|h| crate::library::title(h).to_owned())).or_else(|| s.apps.canvas.all.iter().find(|c| c.id == id).map(|c| c.name.clone()))
}

pub fn menu(s: &App, t: Theme, x: &Share) -> Option<El> {
    let of = thing(s, x.what)?;
    let owner = s.shared(of.space).filter(|x| x.role == Role::Guest).and_then(|x| x.people.iter().find(|p| p.role == Role::Owner));
    let title = if let Some(p) = owner { format!("Shared by {}", p.name) } else if of.word == "note" { "Share this note".to_owned() } else { format!("Share {}", of.name) };
    let body = crate::menu::sheet(t).w(360.0).px(16.0).pt(14.0).pb(14.0).gap(10.0).role("dialog").label(title.clone())
        .child(text(title).font(theme::UI_PART_SMALL).color(t.ink).w_full().truncate());
    if let Some(b) = before(s, x, t) {
        return Some(body.child(b));
    }
    let mine = s.shared(of.space).is_some_and(|x| x.role != Role::Guest);
    let note = matches!(x.what, What::Folder(_)).then(|| text("They see every note in this folder and in the folders inside it.").font(theme::UI_SMALL).color(t.soft).w_full().wrap());
    let page = if let (What::Note(id), true) = (x.what, mine) { public::part(s, t, id) } else { None };
    Some(body.children(mine.then(|| field(s, x, &of, t)))
        .child(col().key("share-people").w_full().max_h(300.0).scroll(rune::ScrollSpec { stick_bottom: false }).child(who(s, x, &of, t)))
        .children(note).children(page))
}

pub fn window(s: &App, x: &Share, t: Theme, win: (f32, f32)) -> El {
    let Some(of) = thing(s, x.what) else { return el() };
    let What::Space(id) = x.what else { return el() };
    let n = s.others_in(Some(id)) + 1;
    let about = if n == 1 { "Just you so far. Everyone you add can open everything in it.".to_owned() } else { format!("{n} people. Everyone here can open everything in it.") };
    let role = s.shared(Some(id)).map(|x| x.role);
    let page = col().w_full().px(26.0).pt(26.0).pb(20.0).gap(6.0)
        .child(row().w_full().gap(12.0).items_center().pr(30.0).child(spaces::mark(s, t, Within::Only(Some(id)))).child(text(of.name.clone()).font(theme::UI_PAGE).color(t.ink).min_w(0.0).truncate()))
        .child(text(about).font(theme::UI).color(t.soft).w_full().wrap());
    let page = match before(s, x, t) {
        Some(b) => page.child(el().w_full().pt(12.0).child(b)),
        None => page.children((role.is_some_and(|r| r != Role::Guest)).then(|| el().w_full().pt(12.0).child(field(s, x, &of, t))))
            .children((role == Some(Role::Owner) || role == Some(Role::Member)).then(|| text(format!("Each person in a space has Plus of their own, {}.", account::PRICE)).font(theme::UI_SMALL).color(t.soft).w_full().wrap()))
            .child(el().w_full().pt(8.0).child(who(s, x, &of, t)))
            .children((role == Some(Role::Member) || role == Some(Role::Guest)).then(|| {
                row().w_full().pt(16.0).child(ui::outline(t, "space-leave", &format!("Leave {}", of.name)).on_press(move |s: &mut App, tx: &mut Tx| leave(s, id, tx)))
            })),
    };
    ui::window_around(t, win, 480.0, &format!("People in {}", of.name), page)
}

/// The button above a note or a canvas, with those who are in it now before it.
pub fn button(s: &App, t: Theme, small: bool) -> Option<El> {
    if !s.can_sync() {
        return None;
    }
    // A note that everybody can read says so where it is changed.
    let open = s.open.as_ref().is_some_and(|h| s.in_notes() && public::of(s, h.id).is_some());
    let b = if small { list::tool("share", if open { &icons::GLOBE } else { &icons::SHARE }, if open { "Share. Anyone with the link can read this" } else { "Share" }, t).help_keys(s.keys.caps("notes_share")) } else {
        let b = ui::outline(t, "share", "Share").h(30.0).ml(2.0).mr(2.0).help_keys(s.keys.caps("notes_share"));
        if open { b.gap(6.0).child(icon(&icons::GLOBE, 14.0).color(t.soft)).help("Anyone with the link can read this") } else { b }
    };
    Some(list::lit(b, matches!(s.menu, Some(Menu::Share { .. })), t).on_press(|s: &mut App, tx: &mut Tx| { open_here(s, tx); }))
}

/// For the menu of a folder.
pub fn folder_row(s: &App, t: Theme, id: u64, at: &At) -> Option<El> {
    let at = at.clone();
    s.can_sync().then(|| popup::act("m-share", &icons::SHARE, "Share", t, move |s, tx| open(s, What::Folder(id), at.clone(), tx)))
}

/// And for the menu of the spaces.
pub fn space_rows(s: &App, t: Theme, id: u64) -> Vec<El> {
    if !s.can_sync() {
        return Vec::new();
    }
    vec![popup::act("m-people", &icons::PEOPLE, "People", t, move |s, tx| open_people(s, id, tx))]
}
