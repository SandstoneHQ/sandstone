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
use tokio_tungstenite::tungstenite::protocol::{WebSocketConfig, frame::coding::CloseCode};
use tokio_tungstenite::tungstenite::{self, Message};

use super::book::{self, Out, Send as Sent, Todo};
use super::http::{Api, Fail};
use super::keys::{self, Duty, Ring};
use super::wire::{self, Me, Say};
use super::words::{ItemKind, Why, Word};
use crate::lock::Key;
use crate::store::{Hand, Store, Write};

/// What the window is told.
#[derive(Clone, Debug)]
pub enum News {
    Now(Now),
    /// And how it is with the keys here.
    Me(Box<Me>, keys::Held),
    /// How many items the server doesn't have yet.
    Left(usize),
    /// How many pictures and files are still on their way there.
    Files(usize),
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
    Refused(u64, Why),
    /// Something is in another space than its folder, and nobody is putting that right. These may leave the folder for it.
    Astray(HashSet<u64>),
}

/// What an agent hears about something it asked its person.
#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    /// The card is on its way to them, and has this number.
    Asked(i64),
    Said(bool),
    No { code: Why, why: String },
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

/// Why the server let nobody in, or ended it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Shut {
    SignedOut,
    Old,
    /// Something about their spaces is different, and coming back is how this device hears all of it.
    Back,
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
    /// Something about keys was done, or not. The ring counts when it was.
    Done(Duty, Option<(i64, Ring)>, Result<(), Fail>),
    /// There are keys here that weren't a moment ago, or somebody said who somebody is.
    Keys,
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
        static LINES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let engine = Engine {
            line: LINES.fetch_add(1, Ordering::SeqCst), api: api.clone(), hand: hand.clone(), hear, tell: tell.clone(), news: news_.clone(), files: files.clone(), me, out: None, run: 0, coming: Arc::default(), waiting: HashSet::new(), dark: false, greeted: false, told: false,
            asked: HashMap::new(), small: HashMap::new(), cards: HashMap::new(), last: 0, chores: Chores::default(), behind: HashSet::new(), held: HashMap::new(), snapped: HashSet::new(), snaps: HashMap::new(), newer: HashSet::new(), next: Some(Instant::now()), tries: 0, open: None, live: None, left: usize::MAX, again: None, unsure: None, astray: Astray::default(), empty: None, unmerged: false, trouble: None,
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

    /// Looks once more at everything that is about keys.
    pub fn keys(&self) {
        let _ = self.tell.send(Event::Keys);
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

/// How long whoever let somebody in has to give them each new key, before the others do.
const HOST: Duration = Duration::from_secs(8);
/// So many messages may wait for an answer.
const AWAY: usize = 64;
/// So many bytes may wait to be put on the disk before the connection is read further.
const MOST: usize = 32 << 20;
const LARGEST: usize = 16 << 20;

struct Engine {
    /// A later one has a higher number.
    line: u64,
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
    /// It had no key for the notes when it last looked.
    dark: bool,
    /// The server said what this person has seen.
    told: bool,
    asked: HashMap<i64, Out>,
    /// What else waits for an answer.
    small: HashMap<i64, Small>,
    /// Cards that wait for the person of this agent.
    cards: HashMap<i64, Sender<Reply>>,
    last: i64,
    /// What there is to do about keys.
    chores: Chores,
    /// Spaces that this device made a first key for, and there was something new in them.
    behind: HashSet<i64>,
    /// Keys for somebody whom another person let in. That one gets a moment to do it. See [`keys::is_host`].
    held: HashMap<Duty, i64>,
    /// Notes from before there were keys that were sent again in a box.
    snapped: HashSet<i64>,
    /// The same, by the number of the message.
    snaps: HashMap<i64, i64>,
    /// Those that the server refused, because it has something newer in them than what this device is sure to have heard.
    newer: HashSet<i64>,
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
    /// What is in another space than its folder, whether that was changed here, and when to look again. A folder with a lot in it is on its
    /// way for a while, and this is only for what is left when that is over.
    astray: Astray,
    /// When to look once more at notes that are known and not here.
    empty: Option<Instant>,
    /// The first key of a space waits until what arrived is put together with what is here.
    unmerged: bool,
    trouble: Option<Trouble>,
}

enum Small {
    Ask(Sender<Reply>),
    Answer,
    /// A line about what an agent did, and which state of it.
    Did(i64, i64),
}

/// What the boxes are about that nothing keeps.
fn a_live(item: i64) -> String { format!("live {item}") }
const A_CARD: &str = "ask";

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
    /// The same for this line. Once another one has taken its place, it can't do anything here any more: what it still had on its way
    /// is told by the server to that one.
    fn on<R: std::marker::Send + 'static>(&self, f: impl FnOnce(&mut rusqlite::Connection, &mut book::State) -> Res<R> + std::marker::Send + 'static) -> Res<R> {
        let line = self.line;
        on(&self.hand, move |db, s| if s.is_line(line) { f(db, s) } else { Err("another line is there now".into()) })
    }

    fn run(mut self) {
        self.news.tell(News::Now(Now::Connecting));
        let line = self.line;
        let _ = on(&self.hand, move |_, s| { s.taken_over(line); Ok(()) });
        // This may be a later version than the last time, which opens what that one couldn't.
        let _ = self.on(|db, _| keys::try_again(db));
        self.pack();
        // What arrived the last time and isn't in the notes yet.
        if self.on(|db, s| s.has_news(db)).unwrap_or(false) {
            self.hand.arrived();
        }
        loop {
            let soon = [self.next, self.again, self.unsure, self.astray.next(), self.empty].into_iter().flatten().chain(self.chores.next()).min();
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
            if self.unsure.take_if(|t| *t <= now).is_some() { self.met_again() }
            if let Some(leave) = self.astray.due(now) { self.news.tell(News::Astray(leave.into_iter().collect())) }
            if self.empty.take_if(|t| *t <= now).is_some() && self.out.is_some() {
                match self.on(|db, s| Ok((s.hears_empty(db, crate::when::now())?, s.has_empty()))) {
                    Ok((true, _)) => { self.anew(); continue }
                    Ok((_, true)) => self.empty = Some(now + EMPTY),
                    _ => {}
                }
            }
            let mut look = self.chores.due(now);
            if pack {
                let _ = self.on(|_, s| { s.retry(); Ok(()) });
            }
            let mut said = Vec::new();
            for e in all {
                match e {
                    Event::Stop => return,
                    Event::Poke => {
                        pack = true;
                        look |= self.unmerged;
                    }
                    Event::Now => if self.out.is_none() {
                        (self.tries, self.next) = (0, Some(Instant::now()));
                    },
                    Event::Open(i) => {
                        self.open = i;
                        self.live = None;
                        self.look();
                    }
                    // Where somebody writes says something about what, so that is sealed too.
                    Event::Live(i, body) => if self.greeted && self.open == Some(i) && let Ok(Some(body)) = self.on(move |db, _| Ok(keys::to_write(db, i)?.map(|r| r.newest().seal(&a_live(i), &body)))) {
                        self.send(wire::ask(Word::Live, 0, i, &body));
                        self.live = Some((i, body));
                    },
                    Event::Hand(body) => if self.greeted {
                        self.send(wire::ask(Word::Hand, 0, 0, &body));
                    },
                    Event::Seen(item, until) => if self.told {
                        self.send(wire::seen(item, until));
                    },
                    Event::Ask(spots, card, tell) => if self.greeted && self.out.is_some() && let Some(card) = self.for_person(&card) {
                        self.last += 1;
                        self.small.insert(self.last, Small::Ask(tell));
                        self.send(wire::wants(self.last, &spots, &card));
                    } else {
                        let _ = tell.send(Reply::Cut);
                    },
                    Event::Unask(id) => if self.cards.remove(&id).is_some() {
                        self.send(wire::ask(Word::Unask, 0, id, &[]));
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
                        match self.on(|db, s| Ok((s.reached(db)?, book::last_did(db)?))) {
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
                        // The server is there, and many spaces can come and go in a moment. So this isn't waited for longer and longer.
                        if shut == Some(Shut::Back) { self.tries = self.tries.min(1) }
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
                            Some(Shut::Back) | None => {}
                        }
                    }
                    Event::Up(..) | Event::Down(..) => {}
                    Event::Done(d, ring, r) => {
                        self.held.remove(&d);
                        (pack, look) = (true, true);
                        match r {
                            Ok(()) => {
                                if let Some((space, r)) = ring { let _ = self.on(move |db, _| keys::made(db, space, &r)); }
                                self.chores.did(d);
                                // Names are sealed with a key that is here only now.
                                self.met_again();
                            }
                            Err(f) => {
                                self.chores.failed(d.clone(), f.code, Instant::now());
                                // The last thing that was heard counts only with the next one, and here that one may never come: it can be
                                // what this device just did itself. On a new connection the server says how far the space is.
                                if let (409, Duty::Turn(space, 1)) = (f.code, d) && !self.behind.insert(space) {
                                    self.behind.remove(&space);
                                    self.tries = 0;
                                    self.cut();
                                }
                            }
                        }
                    }
                    Event::Keys => {
                        (pack, look) = (true, true);
                        self.met_again();
                    }
                    Event::Space(o, r) => {
                        pack = true;
                        match r {
                            Ok(()) => {
                                let new = matches!(o.what, Sent::NewSpace { .. }) && self.me.space(o.item).is_none();
                                if let Sent::NewSpace { name, look, .. } | Sent::RenameSpace { name, look, .. } = &o.what
                                    && self.me.space(o.item).is_some_and(|x| x.name != *name || x.look.as_ref().is_some_and(|l| l != look)) {
                                    // Either the server says so in a moment, or somebody gave it another name after this one and
                                    // that was heard before the answer. Then nobody says it again.
                                    self.unsure = Some(Instant::now() + Duration::from_secs(1));
                                }
                                drop(self.on(move |db, s| s.sent(db, &o, 0, 0)));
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
                                let code = if matches!(f.code, 403 | 404 | 409) { Why::Access } else { Why::Again };
                                self.again.get_or_insert(Instant::now() + Duration::from_secs(20));
                                drop(self.on(move |db, s| s.refused(db, &o, &code, 0)));
                                // The space may be back.
                                self.hand.arrived();
                            }
                        }
                    }
                }
            }
            if !said.is_empty() {
                (pack, look) = (true, true);
                self.heard(said);
            }
            if pack {
                self.pack();
            }
            if look {
                self.duties();
            }
        }
    }

    /// What the server said last, read with the keys there are now.
    fn met_again(&mut self) {
        let met = self.on(|db, s| {
            let met = s.met_again(db)?;
            met.map(|(me, news)| Ok((keys::held(db, &me)?, me, news, s.went_back()))).transpose()
        });
        if let Ok(Some((held, me, news, back))) = met {
            let let_in = self.lit(&held);
            self.me = me.clone();
            self.news.tell(News::Me(Box::new(me), held));
            if news { self.hand.arrived() }
            // What it was told before that and couldn't read, it hears again.
            if (let_in || back) && self.greeted { self.anew() }
        }
    }

    /// Whether it has a key for the notes now, and had none before.
    fn lit(&mut self, held: &keys::Held) -> bool { std::mem::replace(&mut self.dark, held.dark) && !held.dark }

    /// Connects once more, right now.
    fn anew(&mut self) {
        self.tries = 0;
        self.cut();
        self.next = Some(Instant::now());
    }

    fn for_person(&self, card: &str) -> Option<Vec<u8>> {
        let (me, card) = (self.me.clone(), card.to_owned());
        self.on(move |db, _| keys::for_person(db, &me, A_CARD, card.as_bytes())).ok().flatten()
    }

    /// Makes and passes on keys, each in a request of its own.
    fn duties(&mut self) {
        if !self.greeted || self.out.is_none() { return }
        let (me, caught) = (self.me.clone(), self.waiting.is_empty());
        let not = self.chores.not_now();
        let held = self.held.clone();
        let all = self.on(move |db, _| {
            let (mut all, mut holds) = (Vec::new(), Vec::new());
            for d in keys::duties(db, &me, caught)?.into_iter().filter(|d| !not.contains(d)) {
                let Duty::Give { space, who } = &d else { all.push(d); continue };
                let n = keys::ring(db, *space)?.map_or(0, |r| r.n());
                if held.get(&d) == Some(&n) || keys::is_host(db, *space, *who)? { all.push(d) } else { holds.push((d, n)) }
            }
            all.truncate(8);
            Ok((all.into_iter().map(|d| Ok((keys::ask(db, &me, &d)?, d))).collect::<Res<Vec<_>>>()?, holds, !keys::quiet(db)?))
        });
        let (all, holds, unmerged) = all.unwrap_or_default();
        for (d, n) in holds {
            self.held.insert(d.clone(), n);
            self.chores.hold(d, Instant::now() + HOST);
        }
        self.unmerged = unmerged;
        for (ask, d) in all {
            let Some(a) = ask else { continue };
            self.chores.begin(d.clone());
            let (api, tell) = (self.api.clone(), self.tell.clone());
            std::thread::spawn(move || {
                let r = api.ask(a.method, &a.path, a.body.as_ref()).map(drop);
                let _ = tell.send(Event::Done(d, a.ring, r));
            });
        }
    }

    /// Words from before there were keys go once more, sealed.
    fn seal_old(&mut self) {
        let left: Vec<i64> = self.me.spaces.iter().flat_map(|s| &s.ring).flat_map(|r| &r.bare).filter(|i| !self.snapped.contains(i)).copied().collect();
        if left.is_empty() { return }
        for (id, through, b) in self.on(move |db, s| s.bare(db, &left)).unwrap_or_default() {
            self.snapped.insert(id);
            self.last += 1;
            self.snaps.insert(self.last, id);
            self.send(wire::snap(self.last, id, through, &b));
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
        self.snapped.clear();
        self.snaps.clear();
        self.chores.done.clear();
        self.held.clear();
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
        let _ = self.on(|_, s| { s.cut(); Ok(()) });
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
                self.send(wire::ask(Word::Open, 0, i, &[]));
                if let Some((_, b)) = self.live.clone().filter(|l| l.0 == i) {
                    self.send(wire::ask(Word::Live, 0, i, &b));
                }
            }
            None => self.send(wire::ask(Word::Shut, 0, 0, &[])),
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
            match s.t {
                Word::Item | Word::Up | Word::Left | Word::Away | Word::Here => {
                    if s.t == Word::Here {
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
            news |= self.on(|db, s| Ok(s.caught_up() && { s.settle(db)?; true })).unwrap_or(false);
        }
        if news {
            self.hand.arrived();
        }
    }

    fn keep(&mut self, all: Vec<(Say, String)>) -> bool {
        if all.is_empty() {
            return false;
        }
        let here = all.iter().any(|(s, _)| s.t == Word::Here) && self.waiting.is_empty();
        // Another device was faster to put them back.
        let there: Vec<i64> = all.iter().filter(|(s, _)| s.t == Word::Item && !s.gone).map(|(s, _)| s.item).collect();
        match self.on(move |db, s| s.keep(db, &all)) {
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
        match s.t {
            Word::Me => {
                let Some(mut me) = s.me else { return false };
                self.chores.told();
                for x in &me.spaces {
                    if !self.greeted || self.me.space(x.id).is_none() {
                        self.waiting.insert(x.id);
                    }
                }
                self.waiting.retain(|id| me.space(*id).is_some());
                let first = !self.greeted;
                // What failed because there was no connection doesn't wait any longer.
                if first { self.chores.later.clear() }
                self.greeted = true;
                self.unsure = None;
                if self.trouble.take().is_some() {
                    self.news.tell(News::Trouble(None));
                }
                let met = self.on(move |db, s| {
                    let news = s.met(db, &mut me, &text)?;
                    Ok((keys::held(db, &me)?, me, news, s.went_back()))
                });
                let (news, back) = match met {
                    Ok((held, me, news, back)) => {
                        let let_in = self.lit(&held);
                        self.me = me.clone();
                        self.news.tell(News::Me(Box::new(me), held));
                        // What it was told before that and couldn't read, it hears again.
                        (news, back || let_in)
                    }
                    Err(e) => {
                        // Going on would mean to compare with something this device never kept.
                        eprintln!("sandstone: what the server said could not be kept: {e}");
                        self.cut();
                        return false;
                    }
                };
                if back {
                    // It began to tell what is new since a time that never was, or to a device that had no keys. So once more.
                    self.anew();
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
            Word::Ok => {
                if self.snaps.remove(&s.n).is_some() { return false }
                let Some(o) = self.asked.remove(&s.n) else {
                    match self.small.remove(&s.n) {
                        Some(Small::Ask(tell)) => {
                            let _ = tell.send(Reply::Asked(s.item));
                            self.cards.insert(s.item, tell);
                        }
                        Some(Small::Did(id, n)) => drop(self.on(move |db, _| book::told(db, id, n))),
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
                let news = self.on(move |db, st| st.sent(db, &o, s.seq, s.moves));
                if let Err(e) = &news {
                    // The server has it and this device can't write that down. So it hears everything again.
                    eprintln!("sandstone: what the server took could not be kept: {e}");
                    let _ = self.on(|db, _| book::hear_all(db));
                    self.cut();
                }
                let news = news.unwrap_or(false);
                let _ = self.files.send(Do::Look);
                news
            }
            Word::No => {
                if let Some(id) = self.snaps.remove(&s.n) {
                    // What was heard last counts only with the next one, see `Event::Done`. Once for each is enough.
                    if self.newer.insert(id) { self.anew() }
                    return false;
                }
                let Some(o) = self.asked.remove(&s.n) else {
                    match self.small.remove(&s.n) {
                        Some(Small::Ask(tell)) => drop(tell.send(Reply::No { code: s.code, why: s.why })),
                        Some(Small::Answer) => self.news.tell(News::TooLate),
                        // It would be refused again each time.
                        Some(Small::Did(id, n)) if s.code != Why::Again => drop(self.on(move |db, _| book::told(db, id, n))),
                        _ => {}
                    }
                    return false;
                };
                self.news.tell(News::Refused(o.item as u64, s.code.clone()));
                match s.code {
                    Why::Full => self.trouble(Trouble::Full),
                    Why::Plus => self.trouble(Trouble::Plus),
                    Why::Again => self.again = Some(Instant::now() + Duration::from_secs(5)),
                    // Of two devices that gave it a key, the other one was first.
                    Why::Key => self.again = Some(Instant::now() + Duration::from_secs(1)),
                    // An agent that did too much. What is left waits.
                    Why::Slow => self.again = Some(Instant::now() + Duration::from_secs(60)),
                    // Where it goes isn't there. That sorts itself out when more arrives, and if nothing does, it is tried again.
                    Why::Gone => drop(self.again.get_or_insert(Instant::now() + Duration::from_secs(60))),
                    // On two devices, each of two folders went into the other. The window takes this one out again.
                    Why::Wrong if matches!(&o.what, Sent::Put { now, .. } if now.kind == ItemKind::Folder && now.parent != 0) => {}
                    Why::Wrong | Why::Large => self.trouble(Trouble::Other(s.why.clone())),
                    _ => {}
                }
                let (code, seq) = (s.code, s.seq);
                if self.on(move |db, st| st.refused(db, &o, &code, seq)) == Ok(true) {
                    // Everything of that space once more, to have it as the server does.
                    self.tries = 0;
                    self.cut();
                }
                true
            }
            Word::Who => {
                self.news.tell(News::Who { conn: s.conn, by: s.by, item: s.item as u64, here: !s.gone, device: s.device });
                false
            }
            Word::Live => {
                let item = s.item;
                if let Ok(Some(body)) = self.on(move |db, _| Ok(keys::ring(db, item)?.and_then(|r| r.open(&a_live(item), &s.body)))) {
                    self.news.tell(News::Live { conn: s.conn, by: s.by, item: item as u64, body });
                }
                false
            }
            Word::Hand => {
                self.news.tell(News::Hand(s.body));
                false
            }
            Word::Seen => {
                let first = !std::mem::replace(&mut self.told, true);
                self.news.tell(News::Seen { all: s.seen.into_iter().map(|(i, at)| (i as u64, at)).collect(), first });
                false
            }
            Word::Ask => {
                let me = self.me.clone();
                // What can't be read can't be agreed to either.
                if let Ok(Some(card)) = self.on(move |db, _| keys::from_agent(db, &me, s.by, A_CARD, &s.body)) {
                    self.news.tell(News::Ask { id: s.item, by: s.by, spots: s.spots, card });
                }
                false
            }
            Word::Unask => {
                self.news.tell(News::Unask(s.item));
                false
            }
            Word::Answer => {
                if let Some(tell) = self.cards.remove(&s.item) {
                    let _ = tell.send(Reply::Said(s.yes));
                }
                false
            }
            Word::Did => {
                let me = self.me.clone();
                if let Ok(Some(d)) = self.on(move |db, _| book::came_did(db, &me, &s)) {
                    self.news.tell(News::Did(Box::new(d)));
                }
                false
            }
            Word::File => {
                let _ = self.files.send(Do::Fetch);
                false
            }
            _ => false,
        }
    }

    /// The server has very many small updates of a note. One in their place is enough.
    fn shorten(&mut self, item: i64, through: i64) {
        if let Ok(Some(all)) = self.on(move |db, s| s.snapshot(db, item)) {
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
        let all = self.on(move |db, s| {
            let mut all = s.pack(db, &me, room, online, fresh)?;
            if s.stale() && all.len() < room { all.extend(s.pack(db, &me, room - all.len(), online, fresh)?) }
            let astray = if online && fresh { s.astray(db)? } else { None };
            let amiss = online && fresh && s.amiss(db, crate::when::now())?;
            Ok((all, s.left(db)?, s.lacks(), astray, amiss, s.retells(db)?, s.has_empty()))
        });
        let Ok((all, left, lacks, astray, amiss, retells, empty)) = all else { return };
        if amiss {
            // Nothing of what was just put together went out yet, so it is put together again.
            return self.anew();
        }
        if retells {
            self.tries = 0;
            return self.cut();
        }
        if empty && self.empty.is_none() { self.empty = Some(Instant::now() + EMPTY) }
        if let Some(all) = astray { self.astray.found(all, Instant::now()) }
        if lacks {
            self.hand.arrived();
        }
        if left != self.left {
            self.left = left;
            self.news.tell(News::Left(left));
        }
        let mut says = false;
        for o in all {
            let (api, tell) = (self.api.clone(), self.tell.clone());
            let id = o.item;
            // The last thing without an answer that this one needs: what it belongs to, or what that is in.
            let after = {
                let on = |i: i64| self.asked.iter().filter(|(_, a)| i != 0 && a.item == i && matches!(a.what, Sent::Put { .. })).map(|(n, _)| *n).max();
                match &o.what { Sent::Put { now, .. } => on(now.parent), Sent::Up { .. } => on(id), _ => None }
            };
            let mut ask = match &o.what {
                Sent::Put { head, .. } => Some(head.clone()),
                Sent::Gone { space, through } => Some(json!({ "t": Word::Put.as_str(), "item": id.to_string(), "space": space.to_string(), "gone": true, "through": through })),
                Sent::Up { body, first, .. } => {
                    self.last += 1;
                    let b = wire::up(self.last, id, after, *first, body);
                    if b.len() > LARGEST {
                        self.trouble(Trouble::Other("One note is too long to sync".into()));
                        drop(self.on(move |db, s| s.refused(db, &o, &Why::Large, 0)));
                        continue;
                    }
                    self.asked.insert(self.last, o);
                    self.send(b);
                    continue;
                }
                Sent::NewSpace { body, .. } | Sent::RenameSpace { body, .. } => {
                    let (new, body) = (matches!(o.what, Sent::NewSpace { .. }), body.clone());
                    says |= new;
                    std::thread::spawn(move || {
                        let r = if new { api.ask("POST", "/spaces", Some(&body)) } else { api.ask("PATCH", &format!("/spaces/{id}"), Some(&body)) };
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
                head.extend(after.map(|a| ("after".to_owned(), Value::from(a))));
                self.asked.insert(self.last, o);
                self.send(wire::pack(&rune_json::to_string(ask.as_ref().unwrap_or(&Value::Null)).unwrap_or_default(), &[]));
            }
        }
        // The list says with which key, see `keys::counts_now`.
        if says { self.duties() }
        if online {
            if fresh { self.seal_old() }
            self.tell_dids();
        }
    }

    /// Lines about what agents did go after the changes they are about.
    fn tell_dids(&mut self) {
        let away = self.small.values().filter(|x| matches!(x, Small::Did(..))).count();
        if away > 0 {
            return;
        }
        for (id, n, line) in self.on({ let me = self.me.clone(); move |db, _| book::untold(db, &me, LINES) }).unwrap_or_default() {
            self.last += 1;
            self.small.insert(self.last, Small::Did(id, n));
            self.send(wire::ask(Word::Did, self.last, id, &line));
        }
    }
}

/// How long the words of a note may take after everything else is here, before its space is heard once more.
const EMPTY: Duration = Duration::from_secs(10);

/// What is in another space than its folder, with whether it was changed here, and the times at which the window is told.
#[derive(Default)]
struct Astray { all: Vec<(u64, bool)>, times: Vec<Instant> }

impl Astray {
    fn next(&self) -> Option<Instant> { self.times.first().copied() }

    /// As long as something comes or goes, it all waits. One that the window was told of and that is still there, or is there again, begins
    /// anew: it can have been put right and be apart once more by now, and then the list is the same as before.
    fn found(&mut self, all: Vec<(u64, bool)>, now: Instant) {
        let told = self.times.is_empty() || self.times.len() == 1 && all.iter().any(|(_, own)| *own);
        if all != self.all || told {
            self.times = if all.is_empty() { Vec::new() } else { [3, 60].map(|s| now + Duration::from_secs(s)).to_vec() };
            self.all = all;
        }
    }

    /// What may be taken out of its folder now, or nothing when it is no time yet. What this device put there can be at once. What somebody
    /// else left there may still be going with its folder, from a device that has a bad connection.
    fn due(&mut self, now: Instant) -> Option<Vec<u64>> {
        self.next().filter(|t| *t <= now)?;
        self.times.remove(0);
        let last = self.times.is_empty();
        Some(self.all.iter().filter(|(_, own)| *own || last).map(|(id, _)| *id).collect())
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
                    Some(Ok(Message::Close(Some(c)))) if c.code == CloseCode::Restart => return Some(Shut::Back),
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
    // Those that the server doesn't take, which is said in another way.
    let mut refused: HashSet<(i64, i64)> = HashSet::new();
    let mut told_of = 0;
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
                Todo::Get { file, .. } => (*file, 0),
                Todo::Shows { item, .. } => (0, *item),
            };
            let now = Instant::now();
            later.retain(|k, _| all.iter().any(|t| key(t) == *k));
            refused.retain(|k| later.contains_key(k));
            let n = all.iter().filter(|t| matches!(t, Todo::Give { .. }) && !refused.contains(&key(t))).count();
            if n != told_of {
                told_of = n;
                news.tell(News::Files(n));
            }
            let Some(t) = all.into_iter().find(|t| later.get(&key(t)).is_none_or(|l| l.0 <= now)) else { break };
            let k = key(&t);
            match one_file(api, hand, &t) {
                Ok(()) => {
                    later.remove(&k);
                    if let Todo::Get { file, .. } = t {
                        news.tell(News::File(file as u64));
                    }
                }
                Err(f) => {
                    if f.code == 507 {
                        news.tell(News::Trouble(Some(Trouble::Full)));
                    }
                    let n = later.get(&k).map_or(0, |l| l.1);
                    let secs = wait(&t, f.code, n);
                    if secs == LONG { refused.insert(k); } else { refused.remove(&k); }
                    later.insert(k, (Instant::now() + Duration::from_secs(secs), n + 1));
                }
            }
        }
    }
}

/// What the server doesn't take is tried again after so many seconds.
const LONG: u64 = 600;

/// So many seconds until a file is tried again, after so many times before.
fn wait(t: &Todo, code: u16, n: u32) -> u64 {
    match (code, t) {
        // The note that shows it is on its way there itself, as after a backup was put back.
        (404, Todo::Give { .. } | Todo::Shows { .. }) => (2 << n.min(8)).min(300),
        // What isn't ours will not become so soon, and when it does the server says so.
        (402 | 403 | 404 | 409 | 413 | 507, _) => LONG,
        // What isn't there yet is on its way.
        _ => (2 << n.min(8)).min(300),
    }
}

fn one_file(api: &Api, hand: &Hand, t: &Todo) -> Result<(), Fail> {
    let gone = |words: String| Fail { code: 0, words };
    match t {
        Todo::Give { file, item } => {
            let (file, item) = (*file, *item);
            let words = hand.file(file as u64).map_err(gone)?;
            // Each file has a key of its own, and the note that shows it has that key in a box.
            let (k, sealed) = on(hand, move |db, _| {
                let k = match keys::file_key(db, file)? {
                    Some(k) => k,
                    None => { let k = Key::new(); keys::put_file_key(db, file, &k)?; k }
                };
                Ok((k.clone(), keys::file_box(db, file, item, &k)?.ok_or("there is no key for that note yet")?))
            }).map_err(gone)?;
            let bytes = k.seal_once(&keys::a_file(file), &words);
            let ask = json!({ "id": file.to_string(), "item": item.to_string(), "size": bytes.len() as i64, "hash": hash(&bytes), "box": sealed });
            let to = match api.ask("POST", "/files", Some(&ask)) {
                Err(f) if f.code == 409 => {
                    // Another device sent it first, under another key. That is the one that counts.
                    file_key(hand, file, &api.ask("GET", &format!("/files/{file}"), None)?).map_err(gone)?;
                    return Err(gone("The file has another key".into()));
                }
                r => r?,
            };
            deliver(api, &to, file, &bytes)?;
            on(hand, move |db, _| book::stored(db, item, Some(file), None)).map_err(gone)
        }
        Todo::Get { file, sealed } => {
            let at = api.ask("GET", &format!("/files/{file}"), None)?;
            let boxed = at.get("boxes").and_then(|b| b.as_array()).is_some_and(|b| !b.is_empty());
            if !boxed && *sealed { return Err(gone("The file wasn\u{2019}t encrypted, so it was not opened".into())) }
            let k = if boxed { Some(file_key(hand, *file, &at).map_err(gone)?) } else { None };
            let mut bytes = api.get(&wire::text(&at, "url"), wire::num(&at, "size").clamp(1, 101 << 20) as u64 + 1)?;
            if hash(&bytes) != wire::text(&at, "hash") {
                return Err(gone("The download was incomplete".into()));
            }
            if let Some(k) = k { bytes = k.open(&keys::a_file(*file), &bytes).ok_or_else(|| gone("The file can\u{2019}t be opened".into()))? }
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

/// Sends the bytes to where the server said, unless it has them.
fn deliver(api: &Api, to: &Value, file: i64, bytes: &[u8]) -> Result<(), Fail> {
    if wire::yes(to, "stored") { return Ok(()) }
    let headers: Vec<(String, String)> = match to.get("headers") {
        Some(Value::Object(h)) => h.iter().filter_map(|(k, v)| Some((k.to_string(), v.as_str()?.to_owned()))).collect(),
        _ => Vec::new(),
    };
    api.send(&wire::text(to, "method"), &wire::text(to, "url"), &headers, bytes)?;
    api.ask("POST", &format!("/files/{file}"), None).map(drop)
}

/// Asks for room for a file and sends it.
pub(crate) fn put_file(api: &Api, ask: Value, file: i64, bytes: &[u8]) -> Result<(), Fail> {
    let to = api.ask("POST", "/files", Some(&ask))?;
    deliver(api, &to, file, bytes)
}

/// The key of a file out of what the server has for it, which is kept.
fn file_key(hand: &Hand, file: i64, at: &Value) -> Res<Key> {
    let boxes = at.get("boxes").cloned().unwrap_or(Value::Null);
    on(hand, move |db, _| {
        let k = keys::find_file_key(db, file, &boxes)?.ok_or("there is no key for that file yet")?;
        keys::put_file_key(db, file, &k)?;
        Ok(k)
    })
}

/// What this device does about keys: what is on its way, what was done since the server last said how things are, and when to try
/// again what wasn't.
#[derive(Default)]
struct Chores {
    /// With how often the server had said how things are when it was sent.
    busy: HashMap<Duty, u64>,
    done: HashSet<Duty>,
    later: HashMap<Duty, Instant>,
    /// Those of `later` that the server didn't know or allow. What it says next can be the very thing that was missing.
    refused: HashSet<Duty>,
    said: u64,
}

impl Chores {
    fn begin(&mut self, d: Duty) { self.busy.insert(d, self.said); }

    fn did(&mut self, d: Duty) {
        let sent = self.busy.remove(&d);
        // Something was said while a key for somebody was on its way. If it still says that they have none, they get it again,
        // which changes nothing for who has it.
        if matches!(d, Duty::Give { .. } | Duty::Let { .. }) && sent.is_some_and(|n| n != self.said) { return }
        self.done.insert(d);
    }

    fn failed(&mut self, d: Duty, code: u16, now: Instant) {
        let sent = self.busy.remove(&d);
        let refused = matches!(code, 403 | 404);
        let secs = match code {
            // What was new there is on its way here.
            409 => 2,
            // The news was faster than the answer, and nobody says it a second time.
            _ if refused && sent.is_some_and(|n| n != self.said) => 1,
            _ => 20,
        };
        if refused { self.refused.insert(d.clone()); }
        self.later.insert(d, now + Duration::from_secs(secs));
    }

    /// Somebody else gets a moment to do it. News doesn't make that shorter.
    fn hold(&mut self, d: Duty, until: Instant) {
        self.refused.remove(&d);
        self.later.insert(d, until);
    }

    /// The server said how things are.
    fn told(&mut self) {
        self.said += 1;
        self.done.clear();
        for d in self.refused.drain() { self.later.remove(&d); }
    }

    /// Whether there is something to try again now.
    fn due(&mut self, now: Instant) -> bool {
        let had = self.later.len();
        self.later.retain(|_, t| *t > now);
        self.refused.retain(|d| self.later.contains_key(d));
        had != self.later.len()
    }

    fn next(&self) -> Option<Instant> { self.later.values().min().copied() }

    fn not_now(&self) -> HashSet<Duty> { self.busy.keys().chain(&self.done).chain(self.later.keys()).cloned().collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key that arrived before the server knew who may have it was tried again only after 20 seconds.
    #[test]
    fn what_was_refused_is_tried_again_with_the_next_news() {
        let (mut c, t) = (Chores::default(), Instant::now());
        let at = |s: u64| t + Duration::from_secs(s);
        let key = |who| Duty::Let { space: 1, item: 0, who };
        let waits = |c: &Chores, who| c.not_now().contains(&key(who));
        for who in 1..=5 { c.begin(key(who)) }
        c.failed(key(1), 404, t);
        c.failed(key(2), 429, t);
        c.failed(key(3), 409, t);
        c.did(key(4));
        assert!((1..=5).all(|w| waits(&c, w)) && c.next() == Some(at(2)));
        c.hold(key(6), at(8));
        c.told();
        // The first one goes at once. A server that is too busy isn't asked sooner, and who was left to somebody else still is.
        assert_eq!([1, 2, 3, 4, 5, 6].map(|w| waits(&c, w)), [false, true, true, false, true, true]);
        // The news came before the answer.
        c.failed(key(5), 404, t);
        assert!(!c.due(t) && waits(&c, 5));
        assert!(c.due(at(1)) && !waits(&c, 5));
        // The same with a key that arrived and was lost again meanwhile. What is for this device alone isn't said twice.
        for d in [key(7), Duty::Knock] { c.begin(d) }
        c.told();
        for d in [key(7), Duty::Knock] { c.did(d) }
        assert!(!waits(&c, 7) && c.not_now().contains(&Duty::Knock));
        // Nothing new since: not again and again.
        c.begin(key(5));
        c.failed(key(5), 404, at(1));
        assert!(c.due(at(9)) && waits(&c, 5) && !waits(&c, 6) && !waits(&c, 3));
        assert_eq!(c.next(), Some(at(20)));
        assert!(c.due(at(21)) && c.next().is_none() && c.refused.is_empty());
    }

    /// It waits as long as things come and go. What is apart again after it was brought together is told again, although the list is the same.
    #[test]
    fn what_is_apart_again_is_told_again() {
        let (mut a, t) = (Astray::default(), Instant::now());
        let at = |s: u64| t + Duration::from_secs(s);
        a.found(vec![(1, true), (2, false)], t);
        assert_eq!((a.next(), a.due(at(2))), (Some(at(3)), None));
        a.found(vec![(1, true), (2, false)], at(1));
        assert_eq!(a.next(), Some(at(3)), "a look in between puts off nothing");
        a.found(vec![(1, true)], at(2));
        assert_eq!(a.next(), Some(at(5)), "something still moves");
        assert_eq!((a.due(at(5)), a.next()), (Some(vec![1]), Some(at(62))));
        // It was put right, and by the next look it is apart again.
        a.found(vec![(1, true)], at(20));
        assert_eq!((a.next(), a.due(at(23))), (Some(at(23)), Some(vec![1])));
        // What this device didn’t put there: first only where nobody would see it who doesn’t now, and after a minute anyhow.
        a.found(vec![(2, false)], at(100));
        assert_eq!(a.due(at(103)), Some(vec![]));
        a.found(vec![(2, false)], at(110));
        assert_eq!((a.next(), a.due(at(160)), a.next()), (Some(at(160)), Some(vec![2]), None));
        a.found(vec![(2, false)], at(500));
        assert_eq!(a.next(), Some(at(503)));
        a.found(Vec::new(), at(501));
        assert_eq!((a.next(), a.due(at(700))), (None, None));
    }

    #[test]
    fn a_file_that_came_before_its_note_is_sent_again_soon() {
        let (give, get) = (Todo::Give { file: 1, item: 2 }, Todo::Get { file: 1, sealed: true });
        assert_eq!([0, 1, 2, 7, 8, 40].map(|n| wait(&give, 404, n)), [2, 4, 8, 256, 300, 300]);
        assert_eq!(wait(&Todo::Shows { item: 2, files: Vec::new() }, 404, 0), 2);
        // Nobody hammers the server for what they may not have, or for what has no room.
        assert_eq!([wait(&get, 404, 0), wait(&give, 403, 0), wait(&give, 507, 0)], [600; 3]);
        assert_eq!(wait(&get, 425, 0), 2);
    }
}
