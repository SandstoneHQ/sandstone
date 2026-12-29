//! The same notes on every device, and with other people.
//!
//! [`shape`] says how two changes of one note become one. [`book`] compares this device with the server. [`line`]
//! talks to it. What is here is the window's side: it shows what arrived and says when that may be written, because
//! only it knows what somebody is doing at this moment.

pub mod book;
pub mod http;
pub mod line;
pub mod shape;
pub mod wire;

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};

use rune::{Tx, Waker};
use rune_json::Value;

use crate::app::App;
use crate::apps::canvas;
use crate::library::Scope;
use crate::spaces::Within;
use crate::store::Store;
use book::{Came, Comment};
use http::{Api, Fail};
use line::{Line, News, Now, Trouble};
use wire::{Me, Role};

/// Everything about being signed in.
pub struct Sync {
    /// Our server. `None` as long as there is none for everybody.
    pub place: Option<String>,
    pub me: Option<Me>,
    secret: String,
    /// The connection. `None` without an account, in pictures and in most tests.
    pub line: Option<Line>,
    pub now: Now,
    /// Items that the server doesn't have yet.
    pub left: usize,
    pub trouble: Option<Trouble>,
    pub comments: Vec<Comment>,
    /// The last numbers of dashboards, which are kept and sent like comments. See `dash/feed.rs`.
    pub numbers: Vec<Comment>,
    waker: Option<Waker>,
    /// What arrived is being put together with what is here.
    merging: bool,
    /// When to ask for that again, because somebody was in the middle of something.
    again: Option<f64>,
    /// Answers to what was asked with `App::call`, and what to do with them.
    answers: (Sender<Then>, Receiver<Then>),
    /// There has been no connection for a while, and something has waited for a while. A moment of either is nothing
    /// to tell somebody about.
    pub away: bool,
    pub late: bool,
    since: (Option<f64>, Option<f64>),
    /// When to look whether a payment has arrived.
    pub look_paid: Option<f64>,
    /// The invitation that is being answered, and the spaces from before it. The one that comes then is shown.
    pub answering: Option<i64>,
    pub joined: Option<HashSet<u64>>,
    /// The devices of this account, as they were last seen.
    pub devices: Vec<crate::account::Device>,
}

/// What to do with an answer. What it was for may be gone by then.
type Then = Box<dyn FnOnce(&mut App, &mut Tx) + Send>;

impl App {
    /// Asks the server for something without holding up the window.
    pub fn call(&mut self, method: &'static str, path: String, body: Option<Value>, then: impl FnOnce(&mut App, Result<Value, Fail>, &mut Tx) + Send + 'static) {
        self.call_with(method, path, move || body, then);
    }

    /// Something larger to send is put together out of the way too.
    pub fn call_with(&mut self, method: &'static str, path: String, body: impl FnOnce() -> Option<Value> + Send + 'static, then: impl FnOnce(&mut App, Result<Value, Fail>, &mut Tx) + Send + 'static) {
        let api = self.sync.place.clone().map(|p| Api::new(p, self.sync.secret.clone()));
        self.away(move || match api {
            Some(api) => api.ask(method, &path, body().as_ref()),
            None => Err(Fail { code: 0, words: http::NOBODY.into() }),
        }, then);
    }

    /// Something that takes a while, out of the way of the window, and what to do with what comes of it.
    pub(crate) fn away<R: Send + 'static>(&self, work: impl FnOnce() -> R + Send + 'static, then: impl FnOnce(&mut App, R, &mut Tx) + Send + 'static) {
        let (tell, wake) = (self.sync.answers.0.clone(), self.sync.waker.clone());
        drop(std::thread::Builder::new().name("ask".into()).spawn(move || {
            let r = work();
            let _ = tell.send(Box::new(move |s: &mut App, tx: &mut Tx| then(s, r, tx)) as Then);
            if let Some(w) = wake { w() }
        }));
    }
}

impl Sync {
    /// It is signed in with this one.
    pub fn is_key(&self, key: &str) -> bool {
        self.secret == key
    }

    /// What arrived is being put together with what is here.
    pub fn is_merging(&self) -> bool {
        self.merging || self.again.is_some()
    }

    pub fn read(store: &mut dyn Store) -> Sync {
        let (who, comments) = match store.sync() {
            Some((db, _)) => (book::signed_in(db).ok().flatten(), book::comments(db).unwrap_or_default()),
            None => (None, Vec::new()),
        };
        let (numbers, comments) = comments.into_iter().partition(crate::dash::feed::is_numbers);
        let (me, secret) = who.map_or((None, String::new()), |(m, s)| (Some(m), s));
        Sync { place: http::place(), me, secret, line: None, now: Now::Offline, left: 0, trouble: None, comments, numbers, waker: None, merging: false, again: None, answers: channel(), away: false, late: false, since: (None, None),
            look_paid: None, answering: None, joined: None, devices: Vec::new() }
    }
}

/// Connects, when somebody is signed in.
pub fn start(s: &mut App, w: Waker) {
    s.sync.waker = Some(w.clone());
    crate::agents::far::met(s, None);
    // In pictures somebody is signed in without a secret.
    let (Some(me), Some(base), false) = (s.sync.me.clone(), s.sync.place.clone(), s.sync.secret.is_empty()) else { return };
    let line = Line::start(Api::new(base, s.sync.secret.clone()), me, s.saver.hand(), w);
    s.saver.after_writes(Some(line.poke()));
    s.sync.line = Some(line);
    // What the last one had against it, this one finds out for itself.
    s.sync.trouble = None;
    // What is open is told anew.
    s.beside = Default::default();
}

/// Everything that is here belongs to this account from now on. `me` is what the server said about it.
pub fn sign_in(s: &mut App, me: &str, secret: &str) {
    s.save_now();
    let (text, own) = (me.to_owned(), secret.to_owned());
    if let Err(e) = s.saver.hand().with(move |x| x.sync().map_or(Err("these notes can't sync".into()), |(db, state)| state.sign_in(db, &text, &own))) {
        s.trouble = Some(format!("Signing in could not be saved: {e}"));
        return;
    }
    s.sync.me = rune_json::parse_owned(me).ok().map(|v| Me::read(&v));
    (s.sync.secret, s.sync.trouble, s.sync.now) = (secret.to_owned(), None, Now::Connecting);
    if let Some(w) = s.sync.waker.clone() {
        start(s, w);
    }
}

/// Lets go of the account. The notes in Personal and in own spaces stay on this device.
pub fn sign_out(s: &mut App) {
    s.save_now();
    s.sync.line = None;
    s.beside = Default::default();
    s.saver.after_writes(None);
    let theirs: Vec<i64> = s.sync.me.iter().flat_map(|m| &m.spaces).filter(|x| x.role != Role::Owner).map(|x| x.id).collect();
    let gone = theirs.clone();
    let kept = match s.saver.hand().with(move |x| x.sync().map_or(Ok(Vec::new()), |(db, state)| state.sign_out(db, &gone))) {
        Ok(k) => k,
        Err(e) => {
            s.trouble = Some(format!("Signing out could not be saved: {e}"));
            return;
        }
    };
    (s.sync.me, s.sync.trouble, s.sync.left, s.sync.merging, s.sync.again) = (None, None, 0, false, None);
    s.sync.secret.clear();
    s.agents.others.clear();
    s.agents.did.retain(|d| !crate::agents::far::is(&d.who));
    crate::agents::far::cut(s);
    s.sync.devices.clear();
    s.news = Default::default();
    // What is in the spaces of others goes from this device, but for what they don't have yet.
    let theirs: HashSet<u64> = theirs.into_iter().map(|x| x as u64).collect();
    let of = |space: Option<u64>| space.is_some_and(|x| theirs.contains(&x));
    if theirs.is_empty() {
        return;
    }
    let mut lost: HashSet<u64> = HashSet::new();
    s.notes.retain_mut(|h| {
        if !of(h.space) {
            return true;
        }
        (h.space, h.folder) = (None, None);
        if !kept.contains(&h.id) {
            lost.insert(h.id);
        }
        kept.contains(&h.id)
    });
    if let Some(h) = s.open.as_mut().filter(|h| of(h.space)) {
        (h.space, h.folder) = (None, None);
        if lost.contains(&h.id) {
            s.lose_note();
        }
    }
    let canvases: Vec<u64> = s.apps.canvas.all.iter().filter(|c| of(c.space)).map(|c| c.id).collect();
    for id in canvases {
        if kept.contains(&id) {
            s.apps.canvas.all.iter_mut().filter(|c| c.id == id).for_each(|c| c.space = None);
        } else {
            canvas::lost(s, id);
        }
    }
    let known: HashSet<u64> = s.notes.iter().map(|h| h.id).chain(s.apps.canvas.all.iter().map(|c| c.id)).collect();
    s.sync.comments.retain(|c| known.contains(&c.note));
    s.sync.numbers.retain(|c| known.contains(&c.note));
    s.folders.retain(|f| !of(f.space));
    s.sections.retain(|f| !of(f.space));
    s.spaces.retain(|x| !theirs.contains(&x.id));
    s.kept_scopes.clear();
    (s.within, s.scope) = (Within::All, Scope::All);
    s.relist();
}

// What arrives.

/// Asks for it again a little later.
pub(crate) fn wait(s: &mut App, until: f64, tx: &mut Tx) {
    s.sync.merging = false;
    s.sync.again = Some(until);
    tx.wake_at(until);
}

pub(crate) fn arrived(s: &mut App, clock: f64, tx: &mut Tx) {
    if s.sync.merging {
        return;
    }
    let open = s.open.as_ref().map(|h| h.id);
    // Letters that an input method is still putting together come first.
    if s.doc.is_composing() {
        return wait(s, clock + 0.1, tx);
    }
    s.save_now();
    (s.sync.merging, s.sync.again) = (true, None);
    let shown: Vec<u64> = open.into_iter().chain(s.loading).collect();
    s.saver.merge(shown);
}

/// Shows what arrived, unless something was written since it was put together.
pub(crate) fn merged(s: &mut App, done: u64, all: Vec<Came>, clock: f64, tx: &mut Tx) -> bool {
    if !std::mem::take(&mut s.sync.merging) {
        return false;
    }
    let busy = |id: u64| s.loading == Some(id);
    let late = s.saver.asked() != done || s.open.is_some() && s.doc.has_changes() || s.doc.is_composing()
        || all.iter().any(|c| match c {
            // One that was opened since came without its words.
            Came::Note(h, rows) => busy(h.id) || rows.is_none() && s.open.as_ref().is_some_and(|o| o.id == h.id),
            Came::NoNote(id) => busy(*id),
            _ => false,
        });
    if late {
        if done == u64::MAX {
            // The disk is full. There is nothing to put it together with before that is over.
            wait(s, clock + 2.0, tx);
        } else {
            arrived(s, clock, tx);
        }
        return false;
    }
    if all.is_empty() {
        s.saver.took(all);
        return false;
    }
    let open = s.open.as_ref().map(|h| h.id);
    // Where each note is in the list. It is only made longer until the end.
    let mut at: HashMap<u64, usize> = s.notes.iter().enumerate().map(|(i, h)| (h.id, i)).collect();
    let mut listed = false;
    let mut gone: HashSet<u64> = HashSet::new();
    for c in &all {
        match c {
            Came::Note(h, rows) => {
                listed = true;
                crate::public::came(s, h.id, clock, tx);
                // One that is deleted for good in a moment stays out of the list, and has this when it is kept after all.
                if let Some(x) = s.going.iter_mut().find(|x| x.id == h.id) {
                    *x = (**h).clone();
                    continue;
                }
                match at.get(&h.id) {
                    Some(i) => s.notes[*i] = (**h).clone(),
                    None => {
                        at.insert(h.id, s.notes.len());
                        s.notes.push((**h).clone());
                    }
                }
                if open == Some(h.id) {
                    if let Some(rows) = rows
                        && s.doc.take_in(rows.clone())
                    {
                        crate::seek::again(s);
                        crate::beside::follow(s);
                        s.hang_stale = s.hang.is_some();
                    }
                    s.open = Some((**h).clone());
                }
            }
            Came::NoNote(id) => drop(gone.insert(*id)),
            Came::Folder(f, folders, inside) => {
                let all = if f.section { &mut s.sections } else { &mut s.folders };
                match all.iter_mut().find(|x| x.id == f.id) {
                    Some(x) => *x = f.clone(),
                    None => all.push(f.clone()),
                }
                for x in s.folders.iter_mut().filter(|x| folders.contains(&x.id)) {
                    x.parent = Some(f.id);
                }
                for h in s.notes.iter_mut().chain(&mut s.open).chain(&mut s.going).filter(|h| inside.contains(&h.id)) {
                    h.folder = Some(f.id);
                }
            }
            Came::NoFolder(id) => {
                s.folders.retain(|f| f.id != *id);
                s.sections.retain(|f| f.id != *id);
                for f in s.folders.iter_mut().filter(|f| f.parent == Some(*id)) {
                    f.parent = None;
                }
                for h in s.notes.iter_mut().chain(&mut s.open).chain(&mut s.going).filter(|h| h.folder == Some(*id)) {
                    h.folder = None;
                }
                if s.scope == Scope::Folder(*id) {
                    s.scope = Scope::All;
                }
            }
            Came::Canvas(c, _) => {
                let all = &mut s.apps.canvas.all;
                match all.iter_mut().find(|x| x.id == c.id) {
                    Some(x) => *x = c.clone(),
                    None => all.push(c.clone()),
                }
                all.sort_by(|a, b| a.pos.total_cmp(&b.pos).then(a.id.cmp(&b.id)));
                s.apps.canvas.shown.remove(&c.id);
                canvas::touched(s);
            }
            Came::NoCanvas(id) => { canvas::lost(s, *id); canvas::touched(s) }
            Came::Space(x) => {
                match s.spaces.iter_mut().find(|y| y.id == x.id) {
                    Some(y) => *y = x.clone(),
                    None => s.spaces.push(x.clone()),
                }
                s.spaces.sort_by(|a, b| a.pos.total_cmp(&b.pos).then(a.id.cmp(&b.id)));
            }
            Came::NoSpace(id) => {
                s.spaces.retain(|x| x.id != *id);
                s.kept_scopes.remove(&Within::Only(Some(*id)));
                if s.within == Within::Only(Some(*id)) || s.spaces.is_empty() && s.within != Within::All {
                    (s.within, s.scope) = (Within::All, Scope::All);
                }
            }
            Came::Comment(c) if crate::dash::feed::is_numbers(c) => crate::dash::feed::came(s, c),
            Came::Comment(c) => match s.sync.comments.iter_mut().find(|x| x.id == c.id) {
                Some(x) => x.data = c.data.clone(),
                None => s.sync.comments.push(c.clone()),
            },
            Came::Own(o) => crate::plug::came(s, o),
            Came::NoOwn(id) => crate::plug::lost(s, *id),
            Came::Fresh(f) => crate::news::came(s, f),
            Came::NoComment(id) => {
                s.sync.comments.retain(|x| x.id != *id);
                s.sync.numbers.retain(|x| x.id != *id);
            }
            Came::Home(h) => {
                for f in s.folders.iter_mut().chain(&mut s.sections).filter(|f| h.folders.contains(&f.id)) {
                    f.space = None;
                }
                for c in s.apps.canvas.all.iter_mut().filter(|c| h.canvases.contains(&c.id)) {
                    c.space = None;
                }
                for n in s.notes.iter_mut().chain(&mut s.open).chain(&mut s.going).filter(|n| h.notes.contains(&n.id)) {
                    n.space = None;
                }
                for (was, now) in &h.again {
                    for n in s.notes.iter_mut().chain(&mut s.open).chain(&mut s.going).filter(|n| n.id == *was) {
                        (n.id, n.space, n.folder) = (*now, None, None);
                    }
                    if let Some(c) = s.apps.canvas.all.iter().find(|c| c.id == *was).cloned() {
                        canvas::lost(s, *was);
                        s.apps.canvas.all.push(canvas::Canvas { id: *now, space: None, ..c });
                    }
                    s.sync.comments.retain(|c| c.note != *was);
                    s.sync.numbers.retain(|c| c.note != *was);
                }
                let own: HashSet<u64> = s.folders.iter().filter(|f| f.space.is_none()).map(|f| f.id).collect();
                for f in s.folders.iter_mut().filter(|f| f.space.is_none()) {
                    f.parent.take_if(|p| !own.contains(p));
                }
                for n in s.notes.iter_mut().chain(&mut s.open).chain(&mut s.going).filter(|n| n.space.is_none()) {
                    n.folder.take_if(|p| !own.contains(p));
                }
            }
        }
    }
    crate::remarks::again(s);
    s.sort_folders();
    if !gone.is_empty() {
        s.notes.retain(|h| !gone.contains(&h.id));
        s.going.retain(|h| !gone.contains(&h.id));
        s.sync.comments.retain(|c| !gone.contains(&c.note));
        s.sync.numbers.retain(|c| !gone.contains(&c.note));
        if open.is_some_and(|id| gone.contains(&id)) {
            s.lose_note();
            s.say("This note isn\u{2019}t there any more. It was removed, or isn\u{2019}t shared with you now", None, tx);
        }
    }
    if listed {
        s.notes.sort_by(|a, b| b.edited.cmp(&a.edited).then(a.id.cmp(&b.id)));
        s.welcome = false;
        if s.scope != Scope::Trash && s.open.as_ref().is_some_and(|h| h.trashed.is_some()) {
            s.lose_note();
            s.say("This note was moved to Trash", None, tx);
        }
    }
    s.saver.took(all);
    s.saver.index();
    s.relist();
    true
}

/// Says so once something has gone on for `most` seconds. True when `told` changed.
fn lasts(since: &mut Option<f64>, told: &mut bool, on: bool, most: f64, clock: f64, tx: &mut Tx) -> bool {
    let now = if on {
        let at = *since.get_or_insert(if *told { clock - most } else { clock }) + most;
        if clock + 1e-4 < at {
            tx.wake_at(at);
        }
        clock + 1e-4 >= at
    } else {
        *since = None;
        false
    };
    std::mem::replace(told, now) != now
}

pub(crate) fn poll(s: &mut App, clock: f64, tx: &mut Tx) -> bool {
    if let Some(at) = s.sync.again {
        if clock + 1e-4 >= at { arrived(s, clock, tx) } else { tx.wake_at(at) }
    }
    let mut shown = false;
    while let Ok(then) = s.sync.answers.1.try_recv() {
        then(s, tx);
        shown = true;
    }
    while let Some(n) = s.sync.line.as_ref().and_then(|l| l.news.try_recv().ok()) {
        shown |= !matches!(n, News::Live { .. });
        match n {
            News::Now(n) => {
                // Who is here is told again after connecting.
                if n != Now::Here {
                    s.beside.all.clear();
                    crate::agents::far::cut(s);
                }
                crate::agents::client::news(s, n);
                s.sync.now = n;
            }
            News::Me(m) => {
                let was = s.sync.me.replace(*m);
                crate::account::changed(s, was.as_ref(), tx);
                crate::agents::far::met(s, was.as_ref());
            }
            News::Left(n) => s.sync.left = n,
            News::Trouble(t) => {
                if matches!(t, Some(line::Trouble::Full)) && !matches!(s.sync.trouble, Some(line::Trouble::Full)) {
                    s.say("Your storage is full. What is new stays on this device until there is room", None, tx);
                }
                if let (Some(line::Trouble::Old), Some(c)) = (&t, &mut s.agents.client) {
                    c.over = Some(crate::agents::client::Over::Old);
                }
                s.sync.trouble = t;
            }
            News::Out if s.is_client() => {
                s.sync.line = None;
                s.agents.client.iter_mut().for_each(|c| c.over = Some(crate::agents::client::Over::Out));
            }
            News::Refused(item, code) => s.agents.client.iter_mut().for_each(|c| drop(c.refused.insert(item, code.clone()))),
            n @ (News::Ask { .. } | News::Unask(_) | News::TooLate | News::Did(_)) => crate::agents::far::heard(s, n, tx),
            News::Out => {
                sign_out(s);
                s.say("This device was signed out. Your notes are still here", None, tx);
            }
            News::Who { conn, by, item, here, device } => crate::beside::who(s, conn, by, item, here, device),
            News::Live { conn, item, body, .. } => shown |= crate::beside::live(s, conn, item, &body, clock),
            News::Hand(body) => crate::dash::hand::heard(s, &body, clock, tx),
            News::File(id) => s.images.came(id),
            News::Seen { all, first } => crate::news::told(s, &all, first),
            News::Sent(id) => crate::public::sent(s, id, clock, tx),
        }
    }
    if s.sync.me.is_some() {
        let off = matches!(s.sync.now, Now::Offline | Now::Connecting);
        let (mut away, mut late) = s.sync.since;
        shown |= lasts(&mut away, &mut s.sync.away, off, 3.0, clock, tx) | lasts(&mut late, &mut s.sync.late, s.sync.left > 0, 1.5, clock, tx);
        s.sync.since = (away, late);
    }
    crate::account::poll(s, clock, tx);
    crate::public::poll(s, clock, tx);
    // The space somebody just joined is shown as soon as it is here.
    if let Some(id) = s.sync.joined.as_ref().and_then(|old| s.spaces.iter().find(|x| !old.contains(&x.id) && s.shared(Some(x.id)).is_some_and(|x| x.role != Role::Owner))).map(|x| x.id) {
        s.sync.joined = None;
        s.enter(Within::Only(Some(id)));
        shown = true;
    }
    shown
}
