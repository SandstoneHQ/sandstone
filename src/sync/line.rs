//! The open line to the server, on threads of its own: one holds the connection, one decides what goes over it, and
//! one sends and fetches files. The window only hears what it has to show.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use rune::Waker;
use rune_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{self, Message};

use super::book::{self, Out, Send as Sent, Todo};
use super::http::{Api, Fail};
use super::wire::{self, Me, Say};
use crate::store::{Hand, Store, Write};

/// What the window is told.
#[derive(Clone, Debug)]
pub enum News {
    Now(Now),
    Me(Box<Me>),
    /// How many items the server doesn't have yet.
    Left(usize),
    /// The server doesn't take something, and why.
    Trouble(Option<Trouble>),
    /// Somebody opened this note elsewhere, or closed it.
    Who { conn: i64, by: i64, item: u64, here: bool, device: String },
    Live { conn: i64, by: i64, item: u64, body: Vec<u8> },
    /// From another device of the same person.
    Hand(Vec<u8>),
    /// A picture or file is here now.
    File(u64),
    /// The server has new words of this note.
    Sent(u64),
    /// How far somebody has seen what others did, by item: all the server knows, or what another device of theirs said.
    Seen { all: Vec<(u64, i64)>, first: bool },
    /// This device was signed out from another one.
    Out,
    /// An agent elsewhere wants to change something, or doesn't any more.
    Ask { id: i64, by: i64, spots: Vec<(i64, i64)>, card: Vec<u8> },
    Unask(i64),
    /// Nobody waits any more for the yes or no that was given.
    TooLate,
    /// What an agent elsewhere did, or what became of it.
    Did(Box<crate::store::Did>),
    /// The server did not take a change of this item, and why.
    Refused(u64, String),
}

/// What an agent hears about something it asked its person.
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    /// The card is on its way to them, and has this number.
    Asked(i64),
    Said(bool),
    No { code: String, why: String },
    /// The connection went, and the card with it.
    Cut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Now {
    Connecting,
    /// Connected, and still hearing what it missed.
    Catching,
    Here,
    Offline,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    Full,
    Plus,
    /// The server is newer than this app, and doesn't talk with it any more.
    Old,
    Other(String),
}

/// Why the server let nobody in.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shut {
    SignedOut,
    Old,
}

enum Event {
    /// Something was written or came in. Look what there is to send.
    Poke,
    /// Try to connect now.
    Now,
    Open(Option<i64>),
    Live(i64, Vec<u8>),
    /// Locked, for the other devices of the same person.
    Hand(Vec<u8>),
    Seen(i64, i64),
    Ask(Vec<(i64, i64)>, String, Sender<Reply>),
    Unask(i64),
    Answer(i64, bool),
    // From the connection with this number.
    Up(u64, UnboundedSender<Vec<u8>>),
    Msg(u64, Box<(Say, String)>, usize),
    Down(u64, Option<Shut>),
    /// A space was made, renamed or removed, or not.
    Space(Box<Out>, Result<(), Fail>),
    Stop,
}

/// As long as this is there, the device is connected or trying to be.
pub struct Line {
    tell: Sender<Event>,
    pub news: Receiver<News>,
    pub api: Api,
    files: Sender<Do>,
}

impl Line {
    pub fn start(api: Api, me: Me, hand: Hand, wake: Waker) -> Line {
        let (tell, hear) = channel();
        let (say, news) = channel();
        let (files, todo) = channel();
        let news_ = Teller { say, wake };
        let engine = Engine {
            api: api.clone(), hand: hand.clone(), hear, tell: tell.clone(), news: news_.clone(), files: files.clone(), me, out: None, run: 0, coming: Arc::default(), waiting: HashSet::new(), greeted: false, told: false,
            asked: HashMap::new(), small: HashMap::new(), cards: HashMap::new(), last: 0, next: Some(Instant::now()), tries: 0, open: None, live: None, left: usize::MAX, again: None, unsure: None, trouble: None,
        };
        std::thread::Builder::new().name("sync".into()).spawn(move || engine.run()).expect("a thread for syncing");
        let of = api.clone();
        std::thread::Builder::new().name("files".into()).spawn(move || carry(&of, &hand, &todo, &news_)).expect("a thread for files");
        Line { tell, news, api, files }
    }

    /// For the store to call after each write.
    pub fn poke(&self) -> Waker {
        let (tell, files) = (std::sync::Mutex::new(self.tell.clone()), std::sync::Mutex::new(self.files.clone()));
        Arc::new(move || {
            let _ = tell.lock().unwrap().send(Event::Poke);
            let _ = files.lock().unwrap().send(Do::Look);
        })
    }

    pub fn now(&self) {
        let _ = self.tell.send(Event::Now);
    }

    /// Which note is on the screen, so that others who have it open see that.
    pub fn open(&self, item: Option<u64>) {
        let _ = self.tell.send(Event::Open(item.map(|i| i as i64)));
    }

    /// Asks the person of this agent. Without a connection the answer is [`Reply::Cut`].
    pub fn ask(&self, spots: Vec<(i64, i64)>, card: String) -> Receiver<Reply> {
        let (tell, hear) = channel();
        let _ = self.tell.send(Event::Ask(spots, card, tell));
        hear
    }

    pub fn unask(&self, id: i64) {
        let _ = self.tell.send(Event::Unask(id));
    }

    /// A person says yes or no to an agent.
    pub fn answer(&self, id: i64, yes: bool) {
        let _ = self.tell.send(Event::Answer(id, yes));
    }

    pub fn live(&self, item: u64, body: Vec<u8>) {
        let _ = self.tell.send(Event::Live(item as i64, body));
    }

    /// To the other devices of this person that are connected now. Nothing keeps it.
    pub fn hand(&self, body: Vec<u8>) {
        let _ = self.tell.send(Event::Hand(body));
    }

    /// Everything others did in it until then was seen. When there is no connection, it is told after the next hello.
    pub fn seen(&self, item: u64, until: i64) {
        let _ = self.tell.send(Event::Seen(item as i64, until));
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        let _ = self.tell.send(Event::Stop);
        let _ = self.files.send(Do::Stop);
    }
}

#[derive(Clone)]
struct Teller {
    say: Sender<News>,
    wake: Waker,
}

impl Teller {
    fn tell(&self, n: News) {
        let _ = self.say.send(n);
        (self.wake)();
    }
}

/// So many messages may wait for an answer.
const AWAY: usize = 64;
/// So many bytes may wait to be put on the disk before the connection is read further.
const MOST: usize = 32 << 20;
const LARGEST: usize = 16 << 20;

struct Engine {
    api: Api,
    hand: Hand,
    hear: Receiver<Event>,
    tell: Sender<Event>,
    news: Teller,
    files: Sender<Do>,
    me: Me,
    out: Option<UnboundedSender<Vec<u8>>>,
    /// Which connection this is. What an older one still says doesn't count.
    run: u64,
    coming: Arc<AtomicUsize>,
    /// Spaces that this device is still hearing what it missed of.
    waiting: HashSet<i64>,
    greeted: bool,
    /// The server said what this person has seen.
    told: bool,
    asked: HashMap<i64, Out>,
    /// What else waits for an answer.
    small: HashMap<i64, Small>,
    /// Cards that wait for the person of this agent.
    cards: HashMap<i64, Sender<Reply>>,
    last: i64,
    /// When to connect, while there is no connection.
    next: Option<Instant>,
    tries: u32,
    open: Option<i64>,
    live: Option<(i64, Vec<u8>)>,
    left: usize,
    /// When to send again what the server was too busy for.
    again: Option<Instant>,
    /// When to look once more at what the server said about spaces.
    unsure: Option<Instant>,
    trouble: Option<Trouble>,
}

enum Small {
    Ask(Sender<Reply>),
    Answer,
    /// A line about what an agent did, and which state of it.
    Did(i64, i64),
}

/// So many of those lines at once.
const LINES: usize = 20;

/// A trouble on the way to the store: there is none that syncs, or the disk is full.
type Res<T> = Result<T, String>;

fn on<R: std::marker::Send + 'static>(hand: &Hand, f: impl FnOnce(&mut rusqlite::Connection, &mut book::State) -> Res<R> + std::marker::Send + 'static) -> Res<R> {
    hand.with(move |s: &mut dyn Store| {
        let (db, state) = s.sync().ok_or("this store doesn't sync")?;
        f(db, state)
    })
}

impl Engine {
    fn run(mut self) {
        self.news.tell(News::Now(Now::Connecting));
        self.pack();
        // What arrived the last time and isn't in the notes yet.
        if on(&self.hand, |db, s| s.has_news(db)).unwrap_or(false) {
            self.hand.arrived();
        }
        loop {
            let soon = [self.next, self.again, self.unsure].into_iter().flatten().min();
            let first = match soon {
                Some(at) => match self.hear.recv_timeout(at.saturating_duration_since(Instant::now())) {
                    Ok(e) => Some(e),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                },
                None => match self.hear.recv() {
                    Ok(e) => Some(e),
                    Err(_) => return,
                },
            };
            let mut all: Vec<Event> = first.into_iter().collect();
            // Everything that is there already, so that a hundred small changes are one write.
            while all.len() < 500 {
                match self.hear.try_recv() {
                    Ok(e) => all.push(e),
                    Err(_) => break,
                }
            }
            let now = Instant::now();
            if self.next.is_some_and(|t| t <= now) {
                self.connect();
            }
            let mut pack = self.again.take_if(|t| *t <= now).is_some();
            if self.unsure.take_if(|t| *t <= now).is_some() && on(&self.hand, |db, s| s.met_again(db)).unwrap_or(false) {
                self.hand.arrived();
            }
            if pack {
                let _ = on(&self.hand, |_, s| { s.retry(); Ok(()) });
            }
            let mut said = Vec::new();
            for e in all {
                match e {
                    Event::Stop => return,
                    Event::Poke => pack = true,
                    Event::Now => if self.out.is_none() {
                        (self.tries, self.next) = (0, Some(Instant::now()));
                    },
                    Event::Open(i) => {
                        self.open = i;
                        self.live = None;
                        self.look();
                    }
                    Event::Live(i, body) => if self.greeted && self.open == Some(i) {
                        self.send(wire::ask("live", 0, i, &body));
                        self.live = Some((i, body));
                    },
                    Event::Hand(body) => if self.greeted {
                        self.send(wire::ask("hand", 0, 0, &body));
                    },
                    Event::Seen(item, until) => if self.told {
                        self.send(wire::seen(item, until));
                    },
                    Event::Ask(spots, card, tell) => if self.greeted && self.out.is_some() {
                        self.last += 1;
                        self.small.insert(self.last, Small::Ask(tell));
                        self.send(wire::wants(self.last, &spots, &card));
                    } else {
                        let _ = tell.send(Reply::Cut);
                    },
                    Event::Unask(id) => if self.cards.remove(&id).is_some() {
                        self.send(wire::ask("unask", 0, id, &[]));
                    },
                    Event::Answer(id, yes) => if self.greeted && self.out.is_some() {
                        self.last += 1;
                        self.small.insert(self.last, Small::Answer);
                        self.send(wire::answer(self.last, id, yes));
                    } else {
                        self.news.tell(News::TooLate);
                    },
                    Event::Up(run, out) if run == self.run => {
                        self.out = Some(out);
                        self.news.tell(News::Now(Now::Catching));
                        match on(&self.hand, |db, s| Ok((s.reached(db)?, book::last_did(db)?))) {
                            Ok((at, did)) => self.send(wire::hello(&at, did)),
                            Err(_) => self.cut(),
                        }
                    }
                    Event::Msg(run, m, size) => {
                        self.coming.fetch_sub(size, Ordering::SeqCst);
                        if run == self.run {
                            said.push(*m);
                        }
                    }
                    Event::Down(run, shut) if run == self.run => {
                        // What came before it counts.
                        self.heard(std::mem::take(&mut said));
                        self.cut();
                        match shut {
                            Some(Shut::SignedOut) => {
                                self.news.tell(News::Out);
                                return;
                            }
                            Some(Shut::Old) => {
                                // Updating starts the app anew. Until then there is no use in asking often.
                                self.trouble(Trouble::Old);
                                self.next = Some(Instant::now() + Duration::from_secs(3600));
                            }
                            None => {}
                        }
                    }
                    Event::Up(..) | Event::Down(..) => {}
                    Event::Space(o, r) => {
                        pack = true;
                        match r {
                            Ok(()) => {
                                let new = matches!(o.what, Sent::NewSpace { .. }) && self.me.space(o.item).is_none();
                                if let Sent::NewSpace { name, look } | Sent::RenameSpace { name, look } = &o.what
                                    && self.me.space(o.item).is_some_and(|x| x.name != *name || x.look.as_ref().is_some_and(|l| l != look)) {
                                    // Either the server says so in a moment, or somebody gave it another name after this one and
                                    // that was heard before the answer. Then nobody says it again.
                                    self.unsure = Some(Instant::now() + Duration::from_secs(1));
                                }
                                drop(on(&self.hand, move |db, s| s.sent(db, &o, 0, 0)));
                                if new {
                                    // Nothing says whether it is still there. Asking again does.
                                    self.tries = 0;
                                    self.cut();
                                }
                            }
                            Err(f) => {
                                if f.code != 0 && f.code != 402 {
                                    self.trouble(Trouble::Other(f.words));
                                }
                                let code = if matches!(f.code, 403 | 404 | 409) { "access" } else { "later" };
                                self.again.get_or_insert(Instant::now() + Duration::from_secs(20));
                                drop(on(&self.hand, move |db, s| s.refused(db, &o, code)));
                                // The space may be back.
                                self.hand.arrived();
                            }
                        }
                    }
                }
            }
            if !said.is_empty() {
                pack = true;
                self.heard(said);
            }
            if pack {
                self.pack();
            }
        }
    }

    fn connect(&mut self) {
        self.next = None;
        self.run += 1;
        self.news.tell(News::Now(Now::Connecting));
        let (api, tell, run, coming) = (self.api.clone(), self.tell.clone(), self.run, self.coming.clone());
        let made = std::thread::Builder::new().name("socket".into()).spawn(move || {
            let shut = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(rt) => rt.block_on(hold(&api, &tell, run, &coming)),
                Err(_) => None,
            };
            let _ = tell.send(Event::Down(run, shut));
        });
        if made.is_err() {
            self.cut();
        }
    }

    /// There is no connection, or not any more.
    fn cut(&mut self) {
        self.out = None;
        self.run += 1;
        (self.greeted, self.told) = (false, false);
        self.waiting.clear();
        self.asked.clear();
        for (_, x) in self.small.drain() {
            match x {
                Small::Ask(tell) => drop(tell.send(Reply::Cut)),
                Small::Answer => self.news.tell(News::TooLate),
                Small::Did(..) => {}
            }
        }
        for (_, tell) in self.cards.drain() {
            let _ = tell.send(Reply::Cut);
        }
        let _ = on(&self.hand, |_, s| { s.cut(); Ok(()) });
        // One second, then two, four, up to a minute, and never all devices in the same instant.
        let wait = (1u64 << self.tries.min(6)).min(60) * 1000;
        let some = crate::doc::new_id() % (wait / 2 + 1);
        self.next = Some(Instant::now() + Duration::from_millis(wait / 2 + some));
        self.tries += 1;
        self.news.tell(News::Now(Now::Offline));
    }

    fn send(&mut self, b: Vec<u8>) {
        if let Some(out) = &self.out {
            // When it is gone, `Down` is on its way.
            let _ = out.send(b);
        }
    }

    fn look(&mut self) {
        if !self.greeted {
            return;
        }
        match self.open {
            Some(i) => {
                self.send(wire::ask("open", 0, i, &[]));
                if let Some((_, b)) = self.live.clone().filter(|l| l.0 == i) {
                    self.send(wire::ask("live", 0, i, &b));
                }
            }
            None => self.send(wire::ask("shut", 0, 0, &[])),
        }
    }

    fn trouble(&mut self, t: Trouble) {
        if self.trouble.as_ref() != Some(&t) {
            self.trouble = Some(t.clone());
            self.news.tell(News::Trouble(Some(t)));
        }
    }

    fn heard(&mut self, all: Vec<(Say, String)>) {
        let mut keep: Vec<(Say, String)> = Vec::new();
        let mut news = false;
        for (s, text) in all {
            match s.t.as_str() {
                "item" | "up" | "left" | "here" => {
                    if s.t == "here" {
                        self.waiting.remove(&s.space);
                    }
                    keep.push((s, text));
                }
                _ => {
                    // In the order they came: an answer can be about something that was just kept.
                    news |= self.keep(std::mem::take(&mut keep));
                    news |= self.one(s, text);
                    if self.out.is_none() {
                        // What follows is from a connection that is over.
                        break;
                    }
                }
            }
        }
        news |= self.keep(keep);
        if self.greeted && self.waiting.is_empty() {
            self.tries = 0;
            news |= on(&self.hand, |_, s| Ok(s.caught_up())).unwrap_or(false);
        }
        if news {
            self.hand.arrived();
        }
    }

    fn keep(&mut self, all: Vec<(Say, String)>) -> bool {
        if all.is_empty() {
            return false;
        }
        let here = all.iter().any(|(s, _)| s.t == "here") && self.waiting.is_empty();
        // Another device was faster to put them back.
        let there: Vec<i64> = all.iter().filter(|(s, _)| s.t == "item" && !s.gone).map(|(s, _)| s.item).collect();
        match on(&self.hand, move |db, s| s.keep(db, &all)) {
            Ok(news) => {
                for item in there {
                    let _ = self.files.send(Do::There(item));
                }
                if here {
                    self.news.tell(News::Now(Now::Here));
                }
                news
            }
            Err(_) => {
                // The disk is full, say. Nothing was kept, so all of it comes again.
                self.cut();
                false
            }
        }
    }

    fn one(&mut self, s: Say, text: String) -> bool {
        match s.t.as_str() {
            "me" => {
                let Some(me) = s.me else { return false };
                for x in &me.spaces {
                    if !self.greeted || self.me.space(x.id).is_none() {
                        self.waiting.insert(x.id);
                    }
                }
                self.waiting.retain(|id| me.space(*id).is_some());
                let first = !self.greeted;
                self.greeted = true;
                self.unsure = None;
                self.me = me.clone();
                if self.trouble.take().is_some() {
                    self.news.tell(News::Trouble(None));
                }
                self.news.tell(News::Me(Box::new(me.clone())));
                let (news, back) = match on(&self.hand, move |db, s| Ok((s.met(db, &me, &text)?, s.went_back()))) {
                    Ok(x) => x,
                    Err(e) => {
                        // Going on would mean to compare with something this device never kept.
                        eprintln!("sandstone: what the server said could not be kept: {e}");
                        self.cut();
                        return false;
                    }
                };
                if back {
                    // It began to tell what is new since a time that never was. So once more, from the start.
                    self.tries = 0;
                    self.cut();
                    self.next = Some(Instant::now());
                    return news;
                }
                if first {
                    self.look();
                    if self.waiting.is_empty() {
                        // An agent that wasn't let in anywhere has nothing to wait for.
                        self.news.tell(News::Now(Now::Here));
                    }
                }
                let _ = self.files.send(Do::Look);
                news
            }
            "ok" => {
                let Some(o) = self.asked.remove(&s.n) else {
                    match self.small.remove(&s.n) {
                        Some(Small::Ask(tell)) => {
                            let _ = tell.send(Reply::Asked(s.item));
                            self.cards.insert(s.item, tell);
                        }
                        Some(Small::Did(id, n)) => drop(on(&self.hand, move |db, _| book::told(db, id, n))),
                        _ => {}
                    }
                    return false;
                };
                if s.long {
                    self.shorten(o.item, s.seq);
                }
                if self.open == Some(o.item) && matches!(o.what, Sent::Put { .. }) {
                    // The server didn't know the note yet when it was opened.
                    self.look();
                }
                if matches!(o.what, Sent::Put { .. }) {
                    let _ = self.files.send(Do::There(o.item));
                } else {
                    self.news.tell(News::Sent(o.item as u64));
                }
                let news = on(&self.hand, move |db, st| st.sent(db, &o, s.seq, s.moves)).unwrap_or(false);
                let _ = self.files.send(Do::Look);
                news
            }
            "no" => {
                let Some(o) = self.asked.remove(&s.n) else {
                    match self.small.remove(&s.n) {
                        Some(Small::Ask(tell)) => drop(tell.send(Reply::No { code: s.code, why: s.why })),
                        Some(Small::Answer) => self.news.tell(News::TooLate),
                        // It would be refused again each time.
                        Some(Small::Did(id, n)) if s.code != "later" => drop(on(&self.hand, move |db, _| book::told(db, id, n))),
                        _ => {}
                    }
                    return false;
                };
                self.news.tell(News::Refused(o.item as u64, s.code.clone()));
                match s.code.as_str() {
                    "full" => self.trouble(Trouble::Full),
                    "plus" => self.trouble(Trouble::Plus),
                    "later" => self.again = Some(Instant::now() + Duration::from_secs(5)),
                    // An agent that did too much. What is left waits.
                    "slow" => self.again = Some(Instant::now() + Duration::from_secs(60)),
                    "wrong" | "large" => self.trouble(Trouble::Other(s.why.clone())),
                    _ => {}
                }
                let code = s.code;
                if on(&self.hand, move |db, st| st.refused(db, &o, &code)) == Ok(true) {
                    // Everything of that space once more, to have it as the server does.
                    self.tries = 0;
                    self.cut();
                }
                true
            }
            "who" => {
                self.news.tell(News::Who { conn: s.conn, by: s.by, item: s.item as u64, here: !s.gone, device: s.device });
                false
            }
            "live" => {
                self.news.tell(News::Live { conn: s.conn, by: s.by, item: s.item as u64, body: s.body });
                false
            }
            "hand" => {
                self.news.tell(News::Hand(s.body));
                false
            }
            "seen" => {
                let first = !std::mem::replace(&mut self.told, true);
                self.news.tell(News::Seen { all: s.seen.into_iter().map(|(i, at)| (i as u64, at)).collect(), first });
                false
            }
            "ask" => {
                self.news.tell(News::Ask { id: s.item, by: s.by, spots: s.spots, card: s.body });
                false
            }
            "unask" => {
                self.news.tell(News::Unask(s.item));
                false
            }
            "answer" => {
                if let Some(tell) = self.cards.remove(&s.item) {
                    let _ = tell.send(Reply::Said(s.yes));
                }
                false
            }
            "did" => {
                if let Ok(Some(d)) = on(&self.hand, move |db, _| book::came_did(db, &s)) {
                    self.news.tell(News::Did(Box::new(d)));
                }
                false
            }
            "file" => {
                let _ = self.files.send(Do::Fetch);
                false
            }
            _ => false,
        }
    }

    /// The server has very many small updates of a note. One in their place is enough.
    fn shorten(&mut self, item: i64, through: i64) {
        if let Ok(Some(all)) = on(&self.hand, move |db, s| s.snapshot(db, item)) {
            self.last += 1;
            self.send(wire::snap(self.last, item, through, &all));
        }
    }

    fn pack(&mut self) {
        let online = self.greeted && self.out.is_some();
        let room = AWAY.saturating_sub(self.asked.len());
        if online && room == 0 {
            return;
        }
        // A space that this device is still hearing about waits: what is there may be newer than what is here.
        let (mut me, fresh) = (self.me.clone(), self.waiting.is_empty());
        if online {
            me.spaces.retain(|s| !self.waiting.contains(&s.id));
        }
        let all = on(&self.hand, move |db, s| Ok((s.pack(db, &me, room, online, fresh)?, s.left(db)?, s.lacks())));
        let Ok((all, left, lacks)) = all else { return };
        if lacks {
            self.hand.arrived();
        }
        if left != self.left {
            self.left = left;
            self.news.tell(News::Left(left));
        }
        for o in all {
            let (api, tell) = (self.api.clone(), self.tell.clone());
            let id = o.item;
            let mut ask = match &o.what {
                Sent::Put { head, .. } => Some(head.clone()),
                Sent::Gone { space } => Some(json!({ "t": "put", "item": id.to_string(), "space": space.to_string(), "gone": true })),
                Sent::Up { body, .. } => {
                    self.last += 1;
                    let b = wire::ask("up", self.last, id, body);
                    if b.len() > LARGEST {
                        self.trouble(Trouble::Other("One note is too long to sync".into()));
                        drop(on(&self.hand, move |db, s| s.refused(db, &o, "large")));
                        continue;
                    }
                    self.asked.insert(self.last, o);
                    self.send(b);
                    continue;
                }
                Sent::NewSpace { name, look } | Sent::RenameSpace { name, look } => {
                    let new = matches!(o.what, Sent::NewSpace { .. });
                    // The server takes no words as nothing said.
                    let (name, look) = (name.clone(), if look.is_empty() { "letter".to_owned() } else { look.clone() });
                    std::thread::spawn(move || {
                        let r = if new { api.ask("POST", "/spaces", Some(&json!({ "id": id.to_string(), "name": name, "look": look }))) } else { api.ask("PATCH", &format!("/spaces/{id}"), Some(&json!({ "name": name, "look": look }))) };
                        let _ = tell.send(Event::Space(Box::new(o), r.map(drop)));
                    });
                    continue;
                }
                Sent::DropSpace => {
                    std::thread::spawn(move || {
                        let r = match api.ask("DELETE", &format!("/spaces/{id}"), Some(&json!({ "empty": true }))) {
                            Err(f) if f.code == 404 => Ok(()),
                            r => r.map(drop),
                        };
                        let _ = tell.send(Event::Space(Box::new(o), r));
                    });
                    continue;
                }
            };
            if let Some(Value::Object(head)) = &mut ask {
                self.last += 1;
                head.extend([("n".to_owned(), Value::from(self.last))]);
                self.asked.insert(self.last, o);
                self.send(wire::pack(&rune_json::to_string(ask.as_ref().unwrap_or(&Value::Null)).unwrap_or_default(), &[]));
            }
        }
        if online {
            self.tell_dids();
        }
    }

    /// Lines about what agents did go after the changes they are about.
    fn tell_dids(&mut self) {
        let away = self.small.values().filter(|x| matches!(x, Small::Did(..))).count();
        if away > 0 {
            return;
        }
        for (id, n, line) in on(&self.hand, |db, _| book::untold(db, LINES)).unwrap_or_default() {
            self.last += 1;
            self.small.insert(self.last, Small::Did(id, n));
            self.send(wire::ask("did", self.last, id, line.as_bytes()));
        }
    }
}

/// Holds one connection until it ends. True when the server doesn't know this device.
async fn hold(api: &Api, tell: &Sender<Event>, run: u64, coming: &AtomicUsize) -> Option<Shut> {
    let url = match api.base.strip_prefix("https://") {
        Some(rest) => format!("wss://{rest}/sync"),
        None => format!("ws://{}/sync", api.base.trim_start_matches("http://")),
    };
    let Ok(mut req) = url.into_client_request() else { return None };
    let Ok(bearer) = format!("Bearer {}", api.secret).parse() else { return None };
    req.headers_mut().insert("Authorization", bearer);
    req.headers_mut().insert("Sandstone-Speaks", tungstenite::http::HeaderValue::from_static(wire::SPEAKS));
    let config = WebSocketConfig::default().max_message_size(Some(LARGEST + (1 << 20))).max_frame_size(Some(LARGEST + (1 << 20)));
    let made = tokio::time::timeout(Duration::from_secs(20), tokio_tungstenite::connect_async_with_config(req, Some(config), true)).await;
    let ws = match made {
        Ok(Ok((ws, _))) => ws,
        Ok(Err(tungstenite::Error::Http(r))) => return match r.status().as_u16() {
            401 => Some(Shut::SignedOut),
            426 => Some(Shut::Old),
            _ => None,
        },
        _ => return None,
    };
    let (mut sink, mut stream) = ws.split();
    let (out, mut send): (_, UnboundedReceiver<Vec<u8>>) = unbounded_channel();
    if tell.send(Event::Up(run, out)).is_err() {
        return None;
    }
    let mut beat = tokio::time::interval(Duration::from_secs(20));
    let mut quiet = Instant::now();
    loop {
        let room = coming.load(Ordering::SeqCst) < MOST;
        tokio::select! {
            b = send.recv() => {
                let Some(b) = b else { return None };
                match tokio::time::timeout(Duration::from_secs(60), sink.send(Message::Binary(b.into()))).await {
                    Ok(Ok(())) => {}
                    _ => return None,
                }
            }
            m = stream.next(), if room => {
                quiet = Instant::now();
                match m {
                    Some(Ok(Message::Binary(b))) => {
                        let Some(m) = wire::unpack(&b) else { continue };
                        coming.fetch_add(b.len(), Ordering::SeqCst);
                        if tell.send(Event::Msg(run, Box::new(m), b.len())).is_err() {
                            return None;
                        }
                    }
                    Some(Ok(Message::Close(_)) | Err(_)) | None => return None,
                    Some(Ok(_)) => {}
                }
            }
            () = tokio::time::sleep(Duration::from_millis(5)), if !room => {}
            _ = beat.tick() => {
                // A computer that slept finds out here that the other end is long gone.
                if quiet.elapsed() > Duration::from_secs(45) && room {
                    return None;
                }
                if sink.send(Message::Ping(Vec::new().into())).await.is_err() {
                    return None;
                }
            }
        }
    }
}

// Files.

pub fn hash(b: &[u8]) -> String {
    rune_sha::Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

/// What the thread for files is told.
#[derive(Clone, Copy, PartialEq)]
enum Do {
    Look,
    /// One has arrived on the server, so those that weren't there are asked for again.
    Fetch,
    /// The server has this item now, from here or from another device. After a backup it may have refused the files of one that it didn't have yet.
    There(i64),
    Stop,
}

/// Sends the files that notes show, and fetches those that aren't here, one after the other.
fn carry(api: &Api, hand: &Hand, todo: &Receiver<Do>, news: &Teller) {
    // When to try something again that didn't work, and how often it didn't.
    let mut later: HashMap<(i64, i64), (Instant, u32)> = HashMap::new();
    loop {
        let soon = later.values().map(|l| l.0).min();
        let first = match soon {
            Some(at) => match todo.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(m) => m,
                Err(RecvTimeoutError::Timeout) => Do::Look,
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match todo.recv() {
                Ok(m) => m,
                Err(_) => return,
            },
        };
        let mut told = Some(first);
        loop {
            // Whatever was asked meanwhile is in the next look.
            while let Some(d) = told.take().or_else(|| todo.try_recv().ok()) {
                match d {
                    Do::Stop => return,
                    Do::Fetch => later.retain(|k, _| k.1 != 0),
                    Do::There(item) => later.retain(|k, _| k.1 != item),
                    Do::Look => {}
                }
            }
            let all = on(hand, |db, _| match book::signed_in(db)? {
                Some((me, _)) => book::files(db, &me),
                None => Ok(Vec::new()),
            }).unwrap_or_default();
            let key = |t: &Todo| match t {
                Todo::Give { file, item } => (*file, *item),
                Todo::Get { file } => (*file, 0),
                Todo::Shows { item, .. } => (0, *item),
            };
            let now = Instant::now();
            later.retain(|k, _| all.iter().any(|t| key(t) == *k));
            let Some(t) = all.into_iter().find(|t| later.get(&key(t)).is_none_or(|l| l.0 <= now)) else { break };
            let k = key(&t);
            match one_file(api, hand, &t) {
                Ok(()) => {
                    later.remove(&k);
                    if let Todo::Get { file } = t {
                        news.tell(News::File(file as u64));
                    }
                }
                Err(f) => {
                    if f.code == 507 {
                        news.tell(News::Trouble(Some(Trouble::Full)));
                    }
                    let n = later.get(&k).map_or(0, |l| l.1);
                    later.insert(k, (Instant::now() + Duration::from_secs(wait(&t, f.code, n)), n + 1));
                }
            }
        }
    }
}

/// So many seconds until a file is tried again, after so many times before.
fn wait(t: &Todo, code: u16, n: u32) -> u64 {
    match (code, t) {
        // The note that shows it is on its way there itself, as after a backup was put back.
        (404, Todo::Give { .. } | Todo::Shows { .. }) => (2 << n.min(8)).min(300),
        // What isn't ours will not become so soon, and when it does the server says so.
        (402 | 403 | 404 | 409 | 413 | 507, _) => 600,
        // What isn't there yet is on its way.
        _ => (2 << n.min(8)).min(300),
    }
}

fn one_file(api: &Api, hand: &Hand, t: &Todo) -> Result<(), Fail> {
    let gone = |words: String| Fail { code: 0, words };
    match t {
        Todo::Give { file, item } => {
            let bytes = hand.file(*file as u64).map_err(gone)?;
            let ask = json!({ "id": file.to_string(), "item": item.to_string(), "size": bytes.len() as i64, "hash": hash(&bytes) });
            let to = api.ask("POST", "/files", Some(&ask))?;
            if !wire::yes(&to, "stored") {
                let headers: Vec<(String, String)> = match to.get("headers") {
                    Some(Value::Object(h)) => h.iter().filter_map(|(k, v)| Some((k.to_string(), v.as_str()?.to_owned()))).collect(),
                    _ => Vec::new(),
                };
                api.send(&wire::text(&to, "method"), &wire::text(&to, "url"), &headers, &bytes)?;
                api.ask("POST", &format!("/files/{file}"), None)?;
            }
            let (file, item) = (*file, *item);
            on(hand, move |db, _| book::stored(db, item, Some(file), None)).map_err(gone)
        }
        Todo::Get { file } => {
            let at = api.ask("GET", &format!("/files/{file}"), None)?;
            let bytes = api.get(&wire::text(&at, "url"), wire::num(&at, "size").clamp(1, 101 << 20) as u64 + 1)?;
            if hash(&bytes) != wire::text(&at, "hash") {
                return Err(gone("The file didn\u{2019}t arrive whole".into()));
            }
            hand.write(Write::File(*file as u64, bytes.into()));
            hand.settle().map_err(gone)
        }
        Todo::Shows { item, files } => {
            let all = files.iter().map(|f| Value::from(f.to_string())).collect();
            api.ask("PUT", "/files", Some(&json!({ "item": item.to_string(), "files": Value::Array(all) })))?;
            let (item, files) = (*item, files.clone());
            on(hand, move |db, _| book::stored(db, item, None, Some(&files))).map_err(gone)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_came_before_its_note_is_sent_again_soon() {
        let (give, get) = (Todo::Give { file: 1, item: 2 }, Todo::Get { file: 1 });
        assert_eq!([0, 1, 2, 7, 8, 40].map(|n| wait(&give, 404, n)), [2, 4, 8, 256, 300, 300]);
        assert_eq!(wait(&Todo::Shows { item: 2, files: Vec::new() }, 404, 0), 2);
        // Nobody hammers the server for what they may not have, or for what has no room.
        assert_eq!([wait(&get, 404, 0), wait(&give, 403, 0), wait(&give, 507, 0)], [600; 3]);
        assert_eq!(wait(&get, 425, 0), 2);
    }
}
