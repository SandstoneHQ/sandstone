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
use crate::sync::words::{ItemKind, Seat};
use crate::theme::{self, Theme};
use crate::{account, icons, list, people, public, sync, ui, words};
use crate::ui::SoftEdge;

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
    /// How many were invited so far of several addresses that were typed together.
    pub went: usize,
    pub wrong: Option<String>,
    /// Invitations that nobody has answered.
    pub sent: Vec<Sent>,
    /// The person whose choices are shown.
    pub open: Option<i64>,
    /// They went to pay in the browser.
    pub paying: bool,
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
        Share { what, edit: ui::typing(""), level: Level::Edit, busy: false, went: 0, wrong: None, sent: Vec::new(), open: None, paying: false }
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
            Thing { id, space: c.space, folder: c.folder, name: c.name.clone(), word: "canvas" }
        }
        What::Space(id) => Thing { id: 0, space: Some(id), folder: None, name: s.called_space(id).to_owned(), word: "space" },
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
    let what = if let Some(c) = s.canvas_here() { Some(What::Canvas(c.0)) } else { s.open.as_ref().filter(|h| s.in_notes() && h.trashed.is_none()).map(|h| What::Note(h.id)) };
    let Some(what) = what else { return false };
    open(s, what, At::Key("share".into()), tx);
    true
}

pub fn open(s: &mut App, what: What, at: At, tx: &mut Tx) {
    // Who can open a private folder is who is in the space that it is.
    if let What::Folder(id) = what && let Some(x) = s.folder(id).filter(|f| s.is_private_folder(f)).and_then(|f| f.space) { return open_people(s, x, tx) }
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
    let plus = s.me().is_some_and(|m| m.plus);
    lets(s, what) && thing(s, what).and_then(|x| s.shared(x.space)).is_some_and(|x| plus || x.paid)
}

/// Who invites somebody into all of a space is whoever owns it. Members let guests into a folder or a note, when they can write there. What is
/// private is for people of the space, so there is nothing in it for a guest.
fn lets(s: &App, what: What) -> bool {
    let Some(of) = thing(s, what) else { return false };
    s.shared(of.space).is_some_and(|x| match what {
        What::Space(_) => x.role == Role::Owner,
        _ => (x.role == Role::Owner || x.role == Role::Member && x.level == Level::Edit) && !s.is_private(of.space),
    })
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
        Some(x) => {
            x.wrong = Some(words);
            crate::over::again("share-who", tx);
        }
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
    all.sort_by_cached_key(|p| (words::fold(&p.name), p.id, p.email.is_empty()));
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
    let all = emails(&typed);
    if all.len() > 1 {
        if let Some(x) = at(s) { x.went = 0 }
        return invite_next(s, all, tx);
    }
    let email = if typed.contains('@') { Some(all.into_iter().next().unwrap_or(typed.clone())) } else { found(s, x, &of).0.first().map(|p| p.email.clone()) };
    match email {
        Some(e) => invite(s, &e, tx),
        None => {
            if let Some(x) = at(s).filter(|_| !typed.is_empty()) { x.wrong = Some("Type their email address".into()) }
            crate::over::again("share-who", tx);
        }
    }
}

/// The addresses in this, as they come from an email or a list: with commas, in lines, or after a name.
fn emails(typed: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for w in typed.split(|c: char| c.is_whitespace() || ",;<>()\"".contains(c)) {
        let w = w.strip_prefix("mailto:").unwrap_or(w).trim_matches(['.', ':', '\'']).to_lowercase();
        let whole = w.split_once('@').is_some_and(|(a, b)| !a.is_empty() && !b.is_empty());
        if whole && !out.contains(&w) { out.push(w) }
    }
    out
}

/// Invites the first of them and then the others. Those still to go are in the field, so that what went wrong can be seen there.
fn invite_next(s: &mut App, all: Vec<String>, tx: &mut Tx) {
    let Some((what, level)) = at(s).map(|x| (x.what, x.level)) else { return };
    let Some((first, rest)) = all.split_first().map(|(f, r)| (f.clone(), r.to_vec())) else {
        let n = at(s).map_or(0, |x| x.went);
        tx.focus("share-who", false);
        s.say(format!("{n} people are invited"), None, tx);
        return look(s);
    };
    if let Some(x) = at(s) { (x.busy, x.wrong, x.edit) = (true, None, ui::typing(&all.join(", "))) }
    ask_in(s, what, level, &first.clone(), move |s, r, tx| {
        // The window was closed, or is about something else by now.
        let Some(x) = at(s).filter(|x| x.what == what) else {
            if r.is_err() || !rest.is_empty() {
                let left = if r.is_err() { all.join(", ") } else { rest.join(", ") };
                s.say(format!("Not invited yet: {left}"), None, tx);
            }
            return;
        };
        x.busy = false;
        if let Err(f) = r {
            let words = format!("{first}: {}", f.words);
            fail(s, f, tx);
            if let Some(x) = at(s).filter(|x| x.wrong.is_some()) { x.wrong = Some(words) }
            return look(s);
        }
        x.went += 1;
        x.edit = ui::typing(&rest.join(", "));
        invite_next(s, rest, tx);
    });
}

fn invite(s: &mut App, email: &str, _: &mut Tx) {
    let Some((what, level)) = at(s).map(|x| (x.what, x.level)) else { return };
    if let Some(x) = at(s) { (x.busy, x.wrong) = (true, None) }
    let quiet = matches!(what, What::Space(x) if s.is_private(Some(x)));
    let to = s.everybody().find(|p| quiet && p.email == email).map_or(email, |p| p.name.as_str()).to_owned();
    ask_in(s, what, level, email, move |s, r, tx| {
        if let Some(x) = at(s) { x.busy = false }
        if let Err(f) = r { return fail(s, f, tx) }
        if let Some(x) = at(s) {
            x.edit = ui::typing("");
            if !quiet { tx.focus("share-who", false) }
        }
        s.say(if quiet { format!("{to} can open it now") } else { format!("{to} is invited") }, None, tx);
        look(s);
    });
}

/// Invites somebody to a space, or to one thing in it.
pub fn ask_in(s: &mut App, what: What, level: Level, email: &str, then: impl FnOnce(&mut App, Result<Value, Fail>, &mut Tx) + Send + 'static) {
    let (Some(of), Some(space)) = (thing(s, what), space_of(s, what)) else {
        // A space that was made a moment ago, or while there is no connection.
        return s.away(|| Err(Fail { code: 0, words: "This isn\u{2019}t on our server yet. Try again in a moment".into() }), then);
    };
    let (to, name) = (email.to_owned(), of.name.clone());
    let (api, hand, me) = (s.sync.api(), s.saver.hand(), s.me().cloned().unwrap_or_default());
    let work = move || {
        let api = api.ok_or(Fail { code: 0, words: crate::sync::http::NOBODY.into() })?;
        // Whoever has an account gets the key together with the invitation, and the others once they have one.
        let theirs = match api.ask("POST", "/keys/who", Some(&json!({ "email": to.as_str() }))) {
            Ok(v) => wire::public(&v, "public"),
            Err(f) if f.code == 0 || f.code == 429 => return Err(f),
            Err(_) => None,
        };
        let sealed = hand.with({ let to = to.clone(); move |x| {
            let (db, _) = x.sync().ok_or("these notes can\u{2019}t sync")?;
            sync::keys::invited(db, space, &to, of.id as i64, theirs.as_ref())?;
            sync::keys::invitation(db, &me, space, of.id as i64, &name, theirs.as_ref())
        } }).map_err(|words| Fail { code: 0, words })?;
        let mut body = vec![("email".to_owned(), Value::from(to)), ("level".to_owned(), Value::from(level.id()))];
        if of.id != 0 { body.push(("item".to_owned(), Value::from(of.id.to_string()))) }
        if let Value::Object(all) = &sealed { body.extend(all.iter().map(|(k, v)| (k.to_string(), v.clone()))) }
        api.ask("POST", &format!("/spaces/{space}/invites"), Some(&Value::Object(body.into_iter().collect())))
    };
    s.away(work, then);
}

fn take_back(s: &mut App, id: i64) {
    let gone = at(s).and_then(|x| Some((x.what, x.sent.iter().find(|i| i.id == id)?.clone())));
    if let Some((space, i)) = gone.and_then(|(what, i)| Some((space_of(s, what)?, i))) {
        // Their key may be on its way to them with the invitation.
        s.with_keys(move |db, _| { sync::keys::uninvited(db, space, &i.email, i.item as i64)?; sync::keys::turn(db, space) });
    }
    ask(s, "DELETE", format!("/invites/{id}"), None, |s, _| look(s));
}

fn let_in(s: &mut App, who: i64, level: Option<Level>) {
    let Some(what) = at(s).map(|x| x.what) else { return };
    let (Some(of), Some(space)) = (thing(s, what), space_of(s, what)) else { return };
    let name = s.called(who);
    let body = json!({ "item": of.id.to_string(), "level": level.map_or("none", Level::id) });
    let (item, email) = (of.id as i64, email_of(s, space, who));
    if level.is_some() { s.with_keys(move |db, _| sync::keys::may(db, space, who, item, true)) }
    ask(s, "PATCH", format!("/spaces/{space}/people/{who}"), Some(body), move |s, tx| if level.is_none() {
        s.with_keys(move |db, _| sync::keys::removed(db, space, who, &email, item));
        if let Some(x) = at(s) {
            x.open = None;
        }
        s.say(format!("{name} can\u{2019}t open this any more"), None, tx);
    });
}

/// What a member may do in all of a space.
pub fn set_can(s: &mut App, space: u64, who: i64, level: Level) {
    ask(s, "PATCH", format!("/spaces/{space}/people/{who}"), Some(json!({ "level": level.id() })), |_, _| {});
}

fn email_of(s: &App, space: i64, who: i64) -> String { s.me().and_then(|m| m.space(space)?.people.iter().find(|p| p.id == who).map(|p| p.email.clone())).unwrap_or_default() }

pub fn remove(s: &mut App, space: u64, who: i64) {
    let name = s.called(who);
    let of = s.called_space(space).to_owned();
    // They are out of the private folders in it too, and those get other keys as well.
    let inside: Vec<i64> = s.private_in(space).filter(|x| s.shared(Some(x.id)).is_some_and(|x| x.people.iter().any(|p| p.id == who))).map(|x| x.id as i64).collect();
    let at_ = s.shared(Some(space)).map_or(space as i64, |x| x.id);
    let email = email_of(s, at_, who);
    ask(s, "DELETE", format!("/spaces/{space}/people/{who}"), None, move |s, tx| {
        s.with_keys(move |db, _| {
            sync::keys::removed(db, at_, who, &email, 0)?;
            for x in &inside { sync::keys::removed(db, *x, who, &email, 0)? }
            Ok(())
        });
        if let Some(x) = at(s) {
            x.open = None;
        }
        s.say(format!("{name} isn\u{2019}t in {of} any more"), None, tx);
    });
}

pub fn give(s: &mut App, space: u64, who: i64) {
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
    let of = s.called_space(space).to_owned();
    if matches!(s.menu, Some(Menu::Spaces { .. })) {
        popup::close(s, tx);
    }
    ask(s, "DELETE", format!("/spaces/{space}/people/{me}"), None, move |s, tx| {
        over::close(s, tx);
        s.say(format!("You left {of}"), None, tx);
    });
}

// Invitations to this person.

/// Those that this person has to answer.
pub fn asked(s: &App) -> impl Iterator<Item = &Invite> {
    s.me().into_iter().flat_map(|m| &m.invites).filter(|i| !s.sync.held.own.contains(&i.id) || s.sync.answered.get(&i.sealed) == Some(&false))
}

/// Whoever owns the space let this person into a private folder of it. It is there without a question.
pub(crate) fn let_in_by_owner(s: &mut App) {
    if s.sync.held.own.is_empty() || s.sync.now != sync::line::Now::Here { return }
    let Some(v) = s.me().and_then(|m| m.invites.iter().find(|i| s.sync.held.own.contains(&i.id) && !s.sync.answered.contains_key(&i.sealed))).cloned() else { return };
    s.sync.answered.insert(v.sealed.clone(), true);
    let yes = v.clone();
    s.with_keys(move |db, me| sync::keys::join(db, me, &yes));
    s.call("POST", format!("/invites/{}", v.id), None, move |s, r, tx| match r {
        Ok(_) => s.say(format!("{} added you to {}", v.by.split(',').next().unwrap_or_default(), v.space), None, tx),
        // Another device of theirs was faster, or it was taken back.
        Err(f) if f.code == 404 => {}
        // Once more after the next connection, and by hand when our server doesn't want it.
        Err(f) if f.code == 0 => { s.sync.answered.remove(&v.sealed); }
        Err(_) => { s.sync.answered.insert(v.sealed.clone(), false); }
    });
}

pub fn accept(s: &mut App, id: i64, tx: &mut Tx) {
    let Some(v) = s.me().and_then(|m| m.invites.iter().find(|i| i.id == id)).cloned() else { return };
    if s.sync.answering.replace(id).is_some() {
        return;
    }
    let _ = tx;
    let (on, yes) = (sync::Joined { old: s.spaces.iter().map(|x| x.id).collect(), at: sync::At::now(s) }, v.clone());
    // Keys from others count only for what this person said yes to, and their other devices hear that too.
    s.with_keys(move |db, me| sync::keys::join(db, me, &yes));
    s.call("POST", format!("/invites/{id}"), None, move |s, r, tx| {
        s.sync.answering = None;
        match r {
            Ok(_) => {
                s.sync.joined = Some(on);
                let needs = v.level == Seat::Member && v.whole() && !v.paid && s.me().is_some_and(|m| !m.plus);
                let words = if needs { format!("You are in {}. Get Plus to write in it", v.space) } else if v.whole() { format!("You are in {}", v.space) } else { format!("{} is shared with you now", name(&v)) };
                s.say(words, None, tx);
            }
            Err(f) => {
                if f.code != 0 { s.with_keys(move |db, me| sync::keys::unjoin(db, me, &v)) }
                s.say(f.words, None, tx);
            }
        }
    });
}

fn name(v: &Invite) -> &str {
    if v.whole() || v.name.is_empty() { &v.space } else { &v.name }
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
    let rows = asked(s).take(most).map(|v| {
        let (id, busy) = (v.id, s.sync.answering == Some(v.id));
        let may = match v.level { Seat::Read => ", to read", Seat::Comment => ", to comment", _ => "" };
        let (what, kind) = if v.whole() { (v.space.clone(), "") } else { (name(v).to_owned(), match v.kind { ItemKind::Folder => "the folder ", ItemKind::Canvas => "the canvas ", _ => "the note " }) };
        col().key(format!("invite{id:x}")).w_full().px(12.0).py(11.0).gap(9.0).radius(10.0).fill(t.field).border(1.0, t.line).role("group").label("Invitation")
            .child(col().w_full()
                .child(text(v.by.clone()).font(theme::UI_SMALL).color(t.soft).w_full().truncate().help(v.by.clone()))
                .child(text(format!("Invites you to {kind}{what}{may}")).font(theme::UI_ON).color(t.ink).w_full().wrap().max_lines(3))
                .children((me.emails.len() > 1 && !v.to.is_empty()).then(|| text(format!("Sent to {}", v.to)).font(theme::UI_SMALL).color(t.soft).w_full().truncate().help(v.to.clone())))
                .children((v.paid && v.whole()).then(|| text("Paid for, so it costs you nothing").font(theme::UI_SMALL).color(t.soft).w_full().wrap())))
            .child(row().gap(6.0)
                .child(ui::primary(t, format!("join{id:x}"), if busy { "One moment" } else { "Join" }).h(t.tall(30.0)).on_press(move |s: &mut App, tx: &mut Tx| accept(s, id, tx)))
                .child(ui::plain(t, format!("decline{id:x}"), "No thanks").h(t.tall(30.0)).on_press(move |s: &mut App, _: &mut Tx| decline(s, id))))
    });
    let more = asked(s).count().saturating_sub(most);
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
        let b = el().key(format!("{key}{}", l.id())).grow(1.0).px(4.0).h_full().radius(6.0).center().role("radio").label(can(l)).checked(on)
            .focusable(true).focus_ring(2.0, 0.0, t.ink).preserve_focus_on_press(true).on_press(move |s: &mut App| pick(s, l))
            .child(text(can(l)).font(if on { theme::UI_LABEL } else { theme::UI_SMALL }).color(if on { t.ink } else { t.soft }));
        r = r.child(if on { b.fill(t.seg).border(1.0, t.hair).shadow(1.0, 2.0, rune::Color::BLACK.alpha(0.08)) } else { b.hover_fill(t.wash) });
    }
    r
}

fn field(s: &App, x: &Share, of: &Thing, t: Theme) -> El {
    let hint = if of.id == 0 { "Email address" } else { "Name or email address" };
    let input = ui::input(&x.edit, "share-who", hint, t).on_edit_opt(|s: &mut App| at(s).map(|x| &mut x.edit))
        .on_input_change(|s: &mut App, _| if let Some(x) = at(s) { x.wrong = None }).on_submit(send)
        // In one line the last address of a line and the first of the next would be one word.
        .on_input_paste(|s: &mut App, c: &rune::ClipboardContent, _| {
            let new = emails(c.text());
            let Some(x) = at(s).filter(|_| new.len() > 1) else { return false };
            let all = emails(&format!("{} {}", x.edit.text.as_str(), new.join(" ")));
            (x.edit, x.wrong) = (ui::typing(&all.join(", ")), None);
            true
        });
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
        .child(levels(t, "share-", x.level, |s, l| if let Some(x) = at(s) { x.level = l }))
}

/// Those of the space who can't open this private folder, for its owner to let in.
fn others(s: &App, x: &Share, id: u64, t: Theme) -> Option<El> {
    let around = s.shared(s.around(Some(id)))?;
    let inside = s.shared(Some(id))?;
    let mut all: Vec<&Person> = around.people.iter().filter(|p| p.role != Role::Guest && !inside.people.iter().any(|q| q.id == p.id) && !x.sent.iter().any(|i| i.email == p.email)).collect();
    all.sort_by_cached_key(|p| words::fold(&p.name));
    let head = |w: String| el().w_full().pt(18.0).pb(4.0).child(text(w).font(theme::UI_LABEL).color(t.soft).w_full().truncate());
    if all.is_empty() {
        let alone = around.people.iter().filter(|p| p.role != Role::Guest).count() < 2;
        return alone.then(|| text(format!("Nobody else is in {} yet. Invite them there first.", around.name)).font(theme::UI).color(t.soft).w_full().wrap().pt(12.0));
    }
    let rows = all.into_iter().map(|p| {
        let email = p.email.clone();
        people::line(t, people::mark(s, p.id, 24.0), &p.name, &p.email).key(format!("other{:x}", p.id))
            .child(ui::outline(t, "let-in", "Add").key(format!("let-in{:x}", p.id)).h(t.tall(30.0)).label(format!("Add {}", p.name)).opacity(if x.busy { 0.6 } else { 1.0 }).on_press(move |s: &mut App, tx: &mut Tx| if !at(s).is_some_and(|x| x.busy) { invite(s, &email, tx) }))
    }).collect::<Vec<_>>();
    Some(col().w_full().child(head(format!("Also in {}", around.name))).child(levels(t, "share-", x.level, |s, l| if let Some(x) = at(s) { x.level = l }))
        .children(x.wrong.clone().map(|w| text(w).font(theme::UI_SMALL).color(t.red).w_full().wrap().pt(8.0).role("alert"))).child(col().w_full().pt(6.0).gap(if t.phone { 6.0 } else { 0.0 }).children(rows)))
}

/// What is missing before anything can be shared, with the button that gets it.
fn before(s: &App, x: &Share, t: Theme) -> Option<El> {
    let page = |words: String, button: &'static str| col().w_full().gap(12.0)
        .child(text(words).font(theme::UI).color(t.soft).w_full().wrap())
        .child(ui::primary(t, "share-account", button).w_full().h(t.tall(38.0)).on_press(|s: &mut App, tx: &mut Tx| account::open(s, tx)));
    match s.me() {
        None => Some(page("Sign in to share this. The people you invite see it in Sandstone and can write in it at the same time as you.".into(), "Sign in")),
        Some(m) if !m.plus && s.shared(thing(s, x.what)?.space).is_none_or(|x| x.role != Role::Guest && !x.paid) => Some(page(format!("Sharing is part of Plus, {}. Guests pay nothing.", account::PRICE), "Get Plus")),
        _ => None,
    }
}

/// How many people its owner pays for: the members, and themselves only while they don't pay on their own.
fn heads(s: &App, x: &wire::Space) -> i64 {
    let own = s.me().is_some_and(|m| m.plus);
    x.people.iter().filter(|p| p.role == Role::Member || p.role == Role::Owner && !own).count() as i64
}

fn many(n: i64) -> String { if n == 1 { "1 person".into() } else { format!("{n} people") } }

/// What the owner pays for a space, and until when.
pub fn bill_words(s: &App, x: &wire::Space) -> String {
    let Some(b) = x.bill else { return String::new() };
    let day = |at: i64| crate::when::day_words((at + s.offset).div_euclid(86_400), crate::when::today(s.offset));
    if b.due { return "Your card was refused. Change it, so that everybody can go on writing.".into() }
    if b.ends > 0 { return format!("Paid until {}. After that each person pays for themselves.", day(b.ends)) }
    // The bill follows who is there within a minute.
    let n = heads(s, x).max(1);
    format!("You pay for {}, {}. The next payment is {}.", many(n), account::price_for(n), day(b.until))
}

/// The space that they went to pay for in the browser.
pub(crate) fn paying(s: &mut App) -> Option<i64> {
    let what = at(s).filter(|x| x.paying)?.what;
    space_of(s, what)
}

/// To the page where one person pays for everybody in a space, or changes how.
pub fn pay(s: &mut App, space: u64, _: &mut Tx) {
    if let Some(x) = at(s) { (x.busy, x.wrong) = (true, None) }
    s.call("POST", format!("/spaces/{space}/pay"), Some(json!({})), move |s, r, tx| {
        if let Some(x) = at(s) { x.busy = false }
        if let Err(f) = r.and_then(|v| account::to_page(&v, tx)) { return fail(s, f, tx) }
        let new = s.shared(Some(space)).is_some_and(|x| !x.paid || x.bill.is_some_and(|b| b.other));
        if let Some(x) = at(s) {
            x.paying = new;
            s.sync.look_paid = new.then(|| tx.clock() + 5.0);
        }
    });
}

/// Somebody pays for a space now, or not any more.
pub(crate) fn changed(s: &mut App, was: Option<&wire::Me>, tx: &mut Tx) {
    let (Some(was), Some(me)) = (was, s.me()) else { return };
    let new = me.spaces.iter().find(|x| x.role != Role::Guest && x.within == 0 && x.paid && was.space(x.id).is_some_and(|y| !y.paid));
    let Some((name, own)) = new.map(|x| (x.name.clone(), x.role == Role::Owner)) else { return };
    if let Some(x) = at(s) { x.paying = false }
    s.say(if own { format!("{name} is paid for. Everybody in it can write now") } else { format!("{name} is paid for. You can write in it") }, None, tx);
}

/// Who pays for a space, and for its owner the way to do that for everybody.
fn who_pays(s: &App, x: &Share, id: u64, t: Theme) -> Option<El> {
    let space = s.shared(Some(id)).filter(|x| x.role != Role::Guest)?;
    let note = |w: String| text(w).font(theme::UI).color(t.soft).w_full().wrap();
    let head = |w: &str| text(w.to_owned()).font(theme::UI_LABEL).color(t.soft).pt(18.0).pb(6.0);
    let go = move |name: &str| ui::outline(t, "space-pay", if x.busy { "One moment" } else { name }).h(t.tall(34.0)).on_press(move |s: &mut App, tx: &mut Tx| pay(s, id, tx));
    let line = |w: String, b: Option<El>| col().w_full().child(head("Who pays")).child(if t.phone { col().w_full().gap(12.0).items_start().child(note(w)).children(b) }
        else { row().w_full().gap(14.0).items_center().child(col().grow(1.0).min_w(0.0).child(note(w))).children(b) });
    if space.role != Role::Owner {
        let owner = space.people.iter().find(|p| p.role == Role::Owner).map_or("The owner", |p| p.name.as_str());
        let own = s.me().is_some_and(|m| m.plus);
        return Some(line(if !space.paid { format!("Each person has Plus of their own, {}.", account::PRICE) } else if own { format!("{owner} pays for everybody in this space.") }
            else { format!("{owner} pays for everybody in this space. Your own notes sync for {}.", account::PRICE) }, None));
    }
    let n = heads(s, space);
    Some(match space.bill {
        _ if x.paying => line("Finish in your browser. It shows here as soon as the payment has arrived.".into(), Some(go("Open it again"))),
        Some(b) if b.due && !b.other => line(bill_words(s, space), Some(go("Change card"))),
        Some(b) if space.paid && !b.other => line(bill_words(s, space), Some(go("Manage"))),
        Some(b) if space.paid => line(format!("The owner before you paid until {}. To go on after that, pay for {} on one bill, {}.", crate::when::day_words((b.until + s.offset).div_euclid(86_400), crate::when::today(s.offset)), many(n.max(1)), account::price_for(n.max(1))), Some(go("Pay for everybody"))),
        // Whoever owns it pays for themselves already, and nobody else is there.
        _ if n == 0 => line("Each person has Plus of their own. Or you pay for everybody on one bill, once somebody is here. Guests are free.".into(), None),
        _ => line(format!("Each person has Plus of their own. Or you pay for {} on one bill, {}. Guests are free.", many(n), account::price_for(n)), Some(go("Pay for everybody"))),
    })
}

/// Which of their addresses others see in a space. Whoever owns it chooses, and everybody else is there with the one they were invited by.
fn seen_as(s: &App, id: u64, t: Theme) -> Option<El> {
    let (me, space) = (s.me()?, s.shared(Some(id)).filter(|x| x.role != Role::Guest && !x.seen_as.is_empty())?);
    // Also when the only one left isn't the one they are there with: a company took that back.
    if me.emails.len() < 2 && me.emails.contains(&space.seen_as) { return None }
    let head = text("Others see you as").font(theme::UI_LABEL).color(t.soft).pt(18.0).pb(4.0);
    if space.role != Role::Owner {
        return Some(col().w_full().child(head).child(text(space.seen_as.clone()).font(theme::UI).color(t.ink).w_full().truncate()));
    }
    let rows = me.emails.iter().enumerate().map(|(i, e)| {
        let (on, to) = (*e == space.seen_as, e.clone());
        row().key(format!("seen-as{i}")).w_full().h(t.row(34.0)).px(8.0).mx(-8.0).gap(10.0).items_center().radius(8.0).hover_fill(t.wash).role("radio").checked(on).label(e.clone()).focusable(true).focus_ring(2.0, -2.0, t.ink)
            .on_press(move |s: &mut App, _: &mut Tx| if !on {
                let to = to.clone();
                ask(s, "PUT", format!("/spaces/{id}/as"), Some(json!({ "email": to.as_str() })), move |s, tx| s.say(format!("Others there see {to} now"), None, tx));
            })
            .child(text(e.clone()).font(if on { theme::UI_ON } else { theme::UI }).color(t.ink).grow(1.0).min_w(0.0).truncate())
            .children(on.then(|| icon(&icons::CHECK, 15.0).color(t.soft)))
    });
    Some(col().w_full().child(head).child(col().w_full().role("radiogroup").label("Others see you as").children(rows)))
}

/// Everybody who can open it.
fn who(s: &App, x: &Share, of: &Thing, t: Theme) -> El {
    let mut all = col().w_full();
    let Some(space) = s.shared(of.space) else {
        return all.child(text("This is still syncing. The people in it show up here in a moment.").font(theme::UI).color(t.soft).w_full().wrap());
    };
    let (mine, owner) = (space.role != Role::Guest, space.role == Role::Owner);
    let small = |w: &str| text(w.to_owned()).font(theme::UI_SMALL).color(t.soft).pr(6.0);
    if let What::Space(id) = x.what {
        let mut members: Vec<&Person> = space.people.iter().filter(|p| p.role != Role::Guest).collect();
        members.sort_by_cached_key(|p| (!s.is_me(p.id), p.role != Role::Owner, words::fold(&p.name)));
        for p in members {
            let (who, on) = (p.id, x.open == Some(p.id));
            let name = if s.is_me(p.id) { format!("{} (you)", p.name) } else { p.name.clone() };
            let role = if p.role == Role::Owner { "Owner" } else { can(p.level) };
            let r = people::line(t, people::mark(s, p.id, 24.0), &name, &p.email);
            // Whoever wants to be sure that nobody is in between compares it with them.
            let code = p.public.filter(|_| !s.is_me(p.id)).map(|public| {
                let of = Some((p.name.clone(), id));
                ui::outline(t, "person-code", "Security code").h(t.tall(30.0)).on_press(move |s: &mut App, tx: &mut Tx| crate::safe::open(s, crate::safe::Step::Code { public, of: of.clone() }, tx))
            });
            let acts = owner && !s.is_me(p.id);
            all = all.child(r.key(format!("person{who:x}")).child(if acts || code.is_some() { choices(t, format!("choices{who:x}"), role, on, who) } else { small(role) }));
            if acts && on {
                let gives = !s.is_private(Some(id));
                all = all.child(col().w_full().pb(8.0).gap(6.0)
                    .child(levels(t, "person-", p.level, move |s, to| set_can(s, id, who, to)))
                    .child(row().w_full().gap(6.0).flex_wrap().child(ui::outline(t, "person-remove", "Remove").h(t.tall(30.0)).on_press(move |s: &mut App| remove(s, id, who)))
                        .children(gives.then(|| ui::outline(t, "person-give", "Make owner").h(t.tall(30.0)).on_press(move |s: &mut App| give(s, id, who)))).children(code)));
            } else if on {
                all = all.child(row().w_full().pb(8.0).children(code));
            }
        }
        let guests: Vec<&Person> = space.people.iter().filter(|p| p.role == Role::Guest).collect();
        if !guests.is_empty() {
            all = all.child(text("Guests").font(theme::UI_LABEL).color(t.soft).pt(14.0).pb(4.0));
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
            let name = of.space.map_or("", |x| s.called_space(x)).to_owned();
            let same = space.people.iter().filter(|p| p.role == Role::Member).all(|p| p.level == Level::Edit);
            let r = people::line(t, spaces::mark(s, t, Within::Only(of.space)), &name, &if n == 1 { "Only you".into() } else { format!("{n} people") });
            all = all.child(r.key("share-space").w_full().radius(8.0).hover_fill(t.wash).role("button").label(format!("People in {name}")).focusable(true).focus_ring(2.0, -2.0, t.ink)
                .on_press(move |s: &mut App, tx: &mut Tx| if let Some(id) = to { open_people(s, id, tx) }).children(same.then(|| small("Can edit"))));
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
    let takes = |i: &Sent| owner || i.item != 0;
    let sent = x.sent.iter().filter(|i| i.item == of.id).map(|i| {
        let id = i.id;
        let face = el().size(24.0, 24.0).min_w(24.0).radius(12.0).center().border(1.0, t.line).child(icon(&icons::INVITE, 13.0).color(t.soft));
        people::line(t, face, &i.email, "").child(small(&i.level.map_or("Invited".to_owned(), |l| match l { Level::Edit => "Invited".into(), l => format!("Invited, {}", can(l).to_lowercase()) }))).children(takes(i).then(|| list::tool("", &icons::X, "Cancel the invitation", t).key(format!("take-back{id:x}")).on_press(move |s: &mut App| take_back(s, id))))
    });
    all.children(sent.collect::<Vec<_>>())
}

/// What a guest was let into is called, when it can be seen here.
pub fn name_of(s: &App, id: u64) -> Option<String> {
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
    let mine = lets(s, x.what);
    // Why nobody else can be let in from here.
    let why = s.shared(of.space).filter(|x| !mine && x.role != Role::Guest).map(|x| {
        let words = if !s.is_private(of.space) { format!("You {} here, so you can\u{2019}t share it.", can(x.level).to_lowercase()) }
            else if s.owns(of.space) { "This is in a private folder. Invite people to that folder, and they see everything in it.".into() }
            else { format!("This is in a private folder. {} chooses who can open it.", x.people.iter().find(|p| p.role == Role::Owner).map_or("Its owner", |p| p.name.as_str())) };
        text(words).font(theme::UI_SMALL).color(t.soft).w_full().wrap()
    });
    let note = (mine && matches!(x.what, What::Folder(_))).then(|| text("People here can open every note in this folder and in the folders inside it.").font(theme::UI_SMALL).color(t.soft).w_full().wrap());
    let page = if let (What::Note(id), true) = (x.what, mine) { public::part(s, t, id) } else { None };
    Some(body.children(mine.then(|| field(s, x, &of, t)))
        .child(col().key("share-people").w_full().max_h(300.0).scroll(rune::ScrollSpec { stick_bottom: false }).soft_edge().child(who(s, x, &of, t)))
        .children(note).children(why).children(page))
}

pub fn window(s: &App, x: &Share, t: Theme, win: (f32, f32)) -> El {
    let Some(of) = thing(s, x.what) else { return el() };
    let What::Space(id) = x.what else { return el() };
    let n = s.others_in(Some(id)) + 1;
    let role = s.shared(Some(id)).map(|x| x.role);
    let private = s.is_private(Some(id));
    // Only its owner knows whether there is something that others don't see.
    let but = if s.private_in(id).next().is_some() && role == Some(Role::Owner) { ", except your private folders" } else { "" };
    let about = match n {
        _ if private => format!("Only the people on this list can open it. The others in {} can\u{2019}t see it.", s.space_name(Some(id))),
        1 => "Just you so far. Everyone you add can open everything in it.".to_owned(),
        n if role == Some(Role::Owner) => format!("{n} people. Everyone here can open everything in it{but}."),
        _ if role == Some(Role::Guest) => "You can open what was shared with you.".to_owned(),
        _ => String::new(),
    };
    let owner = s.shared(Some(id)).and_then(|x| x.people.iter().find(|p| p.role == Role::Owner)).map(|p| p.name.clone());
    let says = (role == Some(Role::Member)).then(|| {
        let owner = owner.unwrap_or_else(|| "The owner".into());
        let edits = s.shared(Some(id)).is_some_and(|x| x.level == Level::Edit);
        text(match (private, edits) { (true, _) => format!("{owner} chooses who can open it."), (_, true) => format!("{owner} invites people here. You can share a folder or a note with a guest."), _ => format!("{owner} invites people here, and chooses what each of them can do.") })
            .font(theme::UI).color(t.soft).w_full().wrap()
    });
    let page = col().w_full().px(26.0).pt(26.0).pb(20.0).gap(6.0)
        .child(row().w_full().gap(12.0).items_center().pr(30.0).child(spaces::mark(s, t, Within::Only(Some(id)))).child(text(of.name.clone()).font(theme::UI_PAGE).color(t.ink).min_w(0.0).truncate()))
        .children((!about.is_empty()).then(|| text(about).font(theme::UI).color(t.soft).w_full().wrap()));
    let page = match before(s, x, t) {
        Some(b) => page.child(el().w_full().pt(12.0).child(b)),
        None => page.children(says).children((role == Some(Role::Owner) && !private).then(|| el().w_full().pt(12.0).child(field(s, x, &of, t))))
            .child(el().w_full().pt(8.0).child(who(s, x, &of, t)))
            .children((private && role == Some(Role::Owner)).then(|| others(s, x, id, t)).flatten())
            .children((!private).then(|| seen_as(s, id, t)).flatten()).children((!private).then(|| who_pays(s, x, id, t)).flatten())
            .children((role == Some(Role::Member) || role == Some(Role::Guest)).then(|| {
                let leaves = format!("Leave {}", of.name);
                row().w_full().pt(16.0).child(ui::button(t, "space-leave", &leaves).border(1.0, t.line).hover_fill(t.wash).min_w(0.0).shrink()
                    .child(text(leaves).font(theme::UI_ON).color(t.ink).min_w(0.0).shrink().truncate()).on_press(move |s: &mut App, tx: &mut Tx| leave(s, id, tx)))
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
