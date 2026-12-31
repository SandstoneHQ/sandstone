//! Sandstone without a window, for an agent that isn't on its person's computer: `sandstone serve`.
//!
//! It signs in with the agent's key, keeps a copy of what that may see, and takes calls as the app does. What can go
//! wrong with that, and what happens then, is in `AGENTS-ELSEWHERE.md` beside the server.

use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use rune::{Tx, Waker};

use super::ops::{Op, Plan};
use super::{Door, Level, acts, far, wire};
use crate::app::App;
use crate::apps::Place;
use crate::store::{Back, Did, Write};
use crate::sync::http::{self, Api};
use crate::sync::line::{Now, Reply};
use crate::sync::words::Why;
use crate::sync::{self, wire as told};
use crate::{spaces, store, when};

/// How long nobody has to call before it goes, when an agent started it.
const QUIET: Duration = Duration::from_secs(600);
/// A test doesn't wait for ten minutes.
fn quiet_for() -> Duration {
    let less = if cfg!(debug_assertions) { std::env::var("SANDSTONE_QUIET").ok().and_then(|q| q.parse().ok()) } else { None };
    less.map_or(QUIET, Duration::from_secs)
}
/// It stays for what wasn't sent yet, but not for ever.
const STUCK: Duration = Duration::from_secs(24 * 3600);
/// How long the first call waits for everything to arrive.
const ARRIVES: Duration = Duration::from_secs(45);
/// And a later one, when there is a copy that is only not up to date.
const BACK: Duration = Duration::from_secs(4);
/// How long "done" waits for the server.
const SENDS: Duration = Duration::from_secs(10);
/// So many calls in a minute, and so many of those that change something in an hour.
const CALLS: usize = 60;
const CHANGES: usize = 600;
/// What takes a change back has to fit in a line for the person.
const UNDO: usize = 240_000;

/// Why this copy will never work again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    /// The key was taken back.
    Out,
    /// The server doesn't talk with a Sandstone this old.
    Old,
}

impl Over {
    pub fn words(self) -> &'static str {
        match self {
            Over::Out => "The key for Sandstone doesn\u{2019}t work any more. The person can make a new one in Sandstone under Agents",
            Over::Old => "Sandstone on this machine is too old. Update it with: curl -fsSL https://usesandstone.com/install.sh | sh",
        }
    }
}

/// What the app knows more when it is one of these.
#[derive(Default)]
pub struct Client {
    pub over: Option<Over>,
    /// Why it isn't signed in yet.
    pub trouble: Option<String>,
    /// When it last had everything the server has.
    pub since: Option<i64>,
    /// What the server didn't take, by item, with its code.
    pub refused: HashMap<u64, Why>,
    calls: VecDeque<i64>,
    changes: VecDeque<i64>,
    last: Option<Instant>,
}

/// The key from the surroundings, for `serve`, `mcp` and `call`.
pub fn key() -> Option<String> {
    std::env::var("SANDSTONE_KEY").ok().map(|k| k.trim().to_owned()).filter(|k| !k.is_empty())
}

/// Where the copy for a key is. Each has its own.
pub fn place(key: &str) -> PathBuf {
    if let Some(p) = std::env::var_os("SANDSTONE_DB") {
        return p.into();
    }
    let mark = crate::sync::line::hash(format!("{} {key}", http::place().unwrap_or_default()).as_bytes());
    store::default_path().with_file_name("agents").join(&mark[..16]).join("notes.db")
}

fn dir(db: &Path) -> &Path {
    db.parent().unwrap_or(Path::new("."))
}

/// One for each copy. The lock goes with the program, however that ends.
fn lock(db: &Path) -> Result<Option<File>, String> {
    let dir = dir(db);
    let new = !dir.exists();
    std::fs::create_dir_all(dir).map_err(|e| format!("{} can\u{2019}t be made: {e}", dir.display()))?;
    #[cfg(unix)]
    if new {
        let _ = std::fs::set_permissions(dir, std::os::unix::fs::PermissionsExt::from_mode(0o700));
    }
    #[cfg(not(unix))]
    let _ = new;
    let mut f = File::options().create(true).truncate(false).write(true).open(db.with_extension("lock")).map_err(|e| e.to_string())?;
    match f.try_lock() {
        Ok(()) => {
            // For whoever wants to know which program it is, and to be the newest file here.
            let _ = f.set_len(0).and_then(|()| std::io::Write::write_all(&mut f, std::process::id().to_string().as_bytes()));
            Ok(Some(f))
        }
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(e)) => Err(e.to_string()),
    }
}

/// Copies of keys that nobody used for a month.
fn sweep(db: &Path) {
    if std::env::var_os("SANDSTONE_DB").is_some() {
        return;
    }
    let Some(all) = dir(db).parent().and_then(|p| std::fs::read_dir(p).ok()) else { return };
    for d in all.flatten() {
        let old = std::fs::metadata(d.path().join("notes.lock")).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e > Duration::from_secs(30 * 86400)));
        if old && d.path() != dir(db) && lock(&d.path().join("notes.db")).is_ok_and(|l| l.is_some()) {
            let _ = std::fs::remove_dir_all(d.path());
        }
    }
}

static AT: OnceLock<PathBuf> = OnceLock::new();

/// Where this one has its copy.
pub(crate) fn own() -> Option<PathBuf> {
    AT.get().cloned()
}

fn nothing(_: &App, _: &mut rune::Cx<App>) -> rune::El {
    rune::el()
}

/// The program. Gives what to end with. With `clean` it leaves no copy behind when everything is sent, as on our own server.
pub fn main(idle: bool, clean: bool) -> i32 {
    let Some(key) = key() else {
        eprintln!("sandstone: SANDSTONE_KEY is not set. The person makes a key in Sandstone, under Agents");
        return 2;
    };
    if http::place().is_none() {
        eprintln!("sandstone: this copy was built without a server to talk to. Set SANDSTONE_SERVER");
        return 2;
    }
    let db = place(&key);
    let held = match lock(&db) {
        Ok(Some(f)) => f,
        // Another one is there already, and that is all somebody who starts it wants.
        Ok(None) => return 0,
        Err(e) => {
            eprintln!("sandstone: {e}");
            return 1;
        }
    };
    sweep(&db);
    let _ = AT.set(db.clone());
    let (over, all) = run(&key, idle);
    if clean && over.is_none() && all {
        // The notes first, so that one that is stopped in the middle of this leaves nothing that could be opened.
        let _ = std::fs::remove_file(&db);
        let _ = std::fs::remove_dir_all(dir(&db));
    }
    if over == Some(Over::Out) && std::env::var_os("SANDSTONE_DB").is_none() {
        // The notes don't stay on a machine that may not see them any more.
        let _ = std::fs::remove_dir_all(dir(&db));
    }
    drop(held);
    match over {
        Some(o) => {
            eprintln!("sandstone: {}", o.words());
            1
        }
        None => 0,
    }
}

/// Until it is over, with why, and whether everything was sent by then.
fn run(key: &str, idle: bool) -> (Option<Over>, bool) {
    let init = || App::open(AT.get().expect("where the copy is"), true);
    let spec = rune::AppSpec { poll: Some(|s: &mut App, clock, tx: &mut Tx| s.poll(clock, tx)), ..rune::AppSpec::new("Sandstone", (320.0, 240.0), init, nothing) };
    let mut rt = rune::App::new(spec).headless_runtime((320.0, 240.0), rune::Env::default());
    let (ring, bell) = sync_channel(1);
    let wake: Waker = Arc::new(move || { let _ = ring.try_send(()); });
    let (word, more) = super::key::parts(key);
    let (own, w) = (word.to_owned(), wake.clone());
    rt.update(move |s, _| {
        s.agents.wake(w.clone());
        s.saver.set_waker(w.clone());
        if s.sync.me.is_some() && s.sync.is_key(&own) { sync::start(s, w) } else { join(s, own, more, w) }
    });
    let mut at = Instant::now();
    let start = at;
    let mut lively = at;
    let mut ended: Option<Instant> = None;
    let most = quiet_for();
    loop {
        // Things that wait for a moment ask to be looked at again. While nothing goes on, once a second is enough.
        let nap = if lively.elapsed() < Duration::from_secs(3) { 20 } else { 1000 };
        match bell.recv_timeout(Duration::from_millis(nap)) {
            Ok(()) => lively = Instant::now(),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return (None, false),
        }
        let dt = at.elapsed().as_secs_f64();
        at = Instant::now();
        rt.frame(dt);
        let s = &rt.state;
        let Some(c) = &s.agents.client else { return (None, false) };
        if let Some(o) = c.over {
            // Whoever is calling right now still hears why.
            if ended.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(if idle { 20 } else { 1 }) {
                rt.state.close();
                return (Some(o), false);
            }
            continue;
        }
        let quiet = c.last.map_or(start.elapsed(), |t| t.elapsed());
        if idle && quiet > most && (s.sync.left == 0 || quiet > STUCK) {
            // Nobody finds it from here on. Whoever did a moment ago is answered first.
            rt.state.agents.line = None;
            for _ in 0..10 {
                std::thread::sleep(Duration::from_millis(20));
                rt.frame(0.02);
            }
            let all = rt.state.sync.left == 0;
            rt.state.close();
            return (None, all);
        }
    }
}

/// Signs in, and tries again as long as nobody answers.
fn join(s: &mut App, key: String, more: Option<(crate::lock::Key, crate::lock::Public)>, wake: Waker) {
    let Some(base) = s.sync.place.clone() else { return };
    let door = s.agents.door.clone();
    let run = move || {
        let mut wait = 1;
        loop {
            let r = Api::new(base.clone(), key.clone()).ask("GET", "/me", None);
            let (own, more, w) = (key.clone(), more.clone(), wake.clone());
            let done = door.app(move |s, _| {
                let c = s.agents.client.as_mut()?;
                c.trouble = None;
                match r {
                    Ok(me) if told::Me::read(&me).is_agent() => {
                        let Some((secret, person)) = more else {
                            // From before the notes were encrypted.
                            c.trouble = Some("This key is an old one and can\u{2019}t open the notes. The person makes a new one in Sandstone, under Agents".into());
                            return Some(());
                        };
                        sync::sign_in(s, &rune_json::to_string(&me).unwrap_or_default(), &own);
                        if let Err(e) = s.saver.hand().with(move |x| { let Some((db, state)) = x.sync() else { return Ok(()) }; sync::keys::hired(db, &secret, &person)?; state.met_again(db).map(drop) }) { eprintln!("sandstone: {e}") }
                        if let Some(l) = &s.sync.line { l.keys() }
                        // One that was here before under another key begins anew.
                        if s.sync.line.is_none() { sync::start(s, w) }
                    }
                    Ok(_) => c.trouble = Some("SANDSTONE_KEY is not the key of an agent".into()),
                    Err(f) if f.code == 401 => c.over = Some(Over::Out),
                    Err(f) if f.code == 426 => c.over = Some(Over::Old),
                    Err(f) => {
                        c.trouble = Some(format!("Sandstone can\u{2019}t be reached from this machine. {}", if f.code == 0 { "Is it online?" } else { &f.words }));
                        return None;
                    }
                }
                Some(())
            });
            if !matches!(done, Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_secs(wait));
            wait = (wait * 2).min(30);
        }
    };
    let _ = std::thread::Builder::new().name("join".into()).spawn(run);
}

impl Client {
    pub fn new(since: Option<i64>) -> Client {
        Client { since, ..Client::default() }
    }
}

impl App {
    /// This is a copy without a window, for an agent.
    pub fn is_client(&self) -> bool {
        self.agents.client.is_some()
    }
}

/// What an agent may do in a place, by what the server says: the nearest choice around it, and never more than its
/// person may do there.
pub(crate) fn level(s: &App, space: spaces::Id, folder: Option<u64>) -> Level {
    let Some(x) = space.and_then(|id| s.sync.me.as_ref()?.space(id as i64)) else { return Level::Off };
    let path = folder.map(|f| s.path(f)).unwrap_or_default();
    let of = |item: u64| x.rules.iter().find(|r| r.item as u64 == item).map(|r| r.level);
    let own = path.iter().rev().find_map(|f| of(*f)).or_else(|| of(0)).unwrap_or_default();
    if x.most.is_empty() {
        return own;
    }
    match x.most.iter().filter(|l| path.contains(&(l.item as u64))).map(|l| l.level).max() {
        None => Level::Off,
        Some(told::Level::Edit) => own,
        Some(_) => own.min(Level::Read),
    }
}

/// Where something goes that an agent named no place for: Personal, or the only space it sees.
pub(crate) fn home(s: &App) -> Option<Place> {
    let me = s.sync.me.as_ref()?;
    let seen = |id: i64| level(s, Some(id as u64), None) != Level::Off;
    let own = me.spaces.iter().find(|x| x.personal && x.name == "Personal" && seen(x.id));
    let mut all = me.spaces.iter().filter(|x| seen(x.id));
    let one = all.next().filter(|_| all.next().is_none());
    own.or(one).map(|x| (Some(x.id as u64), None))
}

/// The other half of [`super::meet`]: who calls is known, but it may be too much.
pub(crate) fn meet(s: &mut App, changes: bool) -> Result<(), String> {
    let now = when::now();
    let blind = s.sync.me.as_ref().is_none_or(|m| m.spaces.iter().all(|x| x.rules.iter().all(|r| r.level == Level::Off)));
    let paused = s.sync.me.as_ref().is_some_and(|m| m.paused);
    let count = |all: &mut VecDeque<i64>, most: usize, within: i64| {
        while all.front().is_some_and(|t| now - t >= within) { all.pop_front(); }
        let room = all.len() < most;
        if room { all.push_back(now) }
        room
    };
    let waits = s.sync.me.clone().is_some_and(|me| s.saver.hand().with(move |x| x.sync().map_or(Ok(false), |(db, _)| sync::keys::waiting(db, &me))).unwrap_or(false));
    let Some(c) = &mut s.agents.client else { return Ok(()) };
    if waits && !paused {
        return Err("The notes are encrypted, and you have no key for them yet. The person opens Sandstone on one of their devices and approves you there. Try again after that".into());
    }
    if paused {
        return Err("The person has paused all agents in Sandstone. They can turn this back on under Agents".into());
    }
    if !count(&mut c.calls, CALLS, 60) {
        return Err(format!("That is more than {CALLS} calls in a minute. Wait a little, and do more with each call"));
    }
    if changes && !count(&mut c.changes, CHANGES, 3600) {
        return Err(format!("That is more than {CHANGES} changes in an hour. Go on later"));
    }
    if blind {
        return Err("You may not see anything in Sandstone yet. The person chooses what you may read and change under Agents, for each space or folder".into());
    }
    Ok(())
}

/// Notes what the server says, for the calls that wait on it.
pub(crate) fn news(s: &mut App, now: Now) {
    let was = s.sync.now;
    if was == now || !(was == Now::Here || now == Now::Here) {
        return;
    }
    let at = when::now();
    if let Some(c) = &mut s.agents.client {
        c.since = Some(at);
        s.saver.write(Write::Setting("since", at.to_string()));
    }
}

fn clock(at: i64) -> String {
    let (y, m, d) = when::date(at.div_euclid(86400));
    format!("{y:04}-{m:02}-{d:02} {} UTC", when::clock((at.rem_euclid(86400) / 60) as u16))
}

/// Waits until this copy has what the server has. Without a connection it gives since when that isn't so.
pub(crate) fn ready(door: &Door, gone: &dyn Fn() -> bool) -> Result<Option<i64>, String> {
    let from = Instant::now();
    loop {
        type Seen = (Option<Over>, Option<String>, Now, bool, Option<i64>);
        let (over, trouble, now, busy, since): Seen = door.app(|s, _| {
            let c = s.agents.client.as_mut().map(|c| {
                c.last = Some(Instant::now());
                (c.over, c.trouble.clone(), c.since)
            }).unwrap_or_default();
            (c.0, c.1, s.sync.now, s.sync.is_merging(), c.2)
        })?;
        if let Some(o) = over {
            return Err(o.words().into());
        }
        if now == Now::Here && !busy && !waits(door)? {
            return Ok(None);
        }
        let went = from.elapsed();
        match (since, now) {
            // It is up to date but for something that is just coming in, and more always is.
            (_, Now::Here) if went > Duration::from_secs(5) && since.is_some() => return Ok(None),
            (Some(at), Now::Offline | Now::Connecting) if went > BACK => return Ok(Some(at)),
            _ if went > ARRIVES || trouble.is_some() && went > BACK => {
                return Err(trouble.unwrap_or_else(|| "This machine is still downloading the notes. Try again in a minute".into()));
            }
            _ => {}
        }
        if gone() {
            return Err("Stopped".into());
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

/// Something has arrived that isn't in the notes yet.
fn waits(door: &Door) -> Result<bool, String> {
    door.hand.with(|s| match s.sync() {
        Some((db, state)) => state.has_news(db),
        None => Ok(false),
    })
}

/// What a reader has to know about what it was given.
pub(crate) fn late(since: Option<i64>) -> String {
    since.map(|at| format!("\n\n[This machine has no connection to Sandstone. This is how it was at {}, and may have changed since]", clock(at))).unwrap_or_default()
}

/// Shows a change to the person, on whichever device they are.
pub(crate) fn asked(door: &Door, tool: &'static str, p: &Plan, most: Duration, gone: &dyn Fn() -> bool) -> Result<bool, String> {
    let from = Instant::now();
    let card = far::write_card(tool, p);
    let spots: Vec<(i64, i64)> = p.spots.iter().filter_map(|(space, folder)| Some(((*space)? as i64, folder.unwrap_or(0) as i64))).collect();
    let mut shown = false;
    while from.elapsed() < most {
        let (all, words) = (spots.clone(), card.clone());
        let hear = door.app(move |s, _| s.sync.line.as_ref().filter(|_| s.sync.now == Now::Here).map(|l| l.ask(all, words)))?;
        let mut card = None;
        while let Some(hear) = &hear {
            match hear.recv_timeout(Duration::from_millis(120)) {
                Ok(Reply::Asked(id)) => (card, shown) = (Some(id), true),
                Ok(Reply::Said(yes)) => return Ok(yes),
                Ok(Reply::No { why, .. }) => return Err(format!("{why}. Nothing was changed")),
                // The connection went. The card is shown again when there is one.
                Ok(Reply::Cut) | Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    if from.elapsed() < most && !gone() {
                        continue;
                    }
                    if let Some(id) = card {
                        door.app(move |s, _| if let Some(l) = &s.sync.line { l.unask(id) })?;
                    }
                    break;
                }
            }
        }
        if gone() {
            return Err("Stopped. Nothing was changed".into());
        }
        std::thread::sleep(Duration::from_millis(200));
        if !shown && from.elapsed() > ARRIVES {
            return Err("This has to be asked, and this machine has no connection to Sandstone. Nothing was changed. Try again later".into());
        }
    }
    Err("The person hasn't answered. Nothing was changed. Try again when they are back".into())
}

fn items(ops: &[Op]) -> HashSet<u64> {
    ops.iter().map(|o| match o {
        Op::Head { id, .. } | Op::Text { id, .. } => *id,
        Op::New { head, .. } => head.id,
        Op::Folder { folder, .. } => folder.id,
        Op::Columns { folder, .. } | Op::Project { folder, .. } => *folder,
        Op::Canvas { canvas, .. } => canvas.id,
        Op::Things { canvas, .. } => *canvas,
    }).collect()
}

/// Too much to take back in one press is too much for one change.
pub(crate) fn fits(undo: &str) -> Result<(), String> {
    if undo.len() <= UNDO { Ok(()) } else { Err("That is too much for one change, so nothing was changed. Do it in smaller parts".into()) }
}

/// Before a change: what was refused earlier says nothing about this one.
pub(crate) fn begin(s: &mut App, ops: &[Op]) {
    let ids = items(ops);
    if let Some(c) = &mut s.agents.client {
        c.refused.retain(|id, _| !ids.contains(id));
    }
}

/// Waits until the server has a change. "Done" means that it is safe, also when this machine is thrown away now.
/// Gives what to add to the answer.
pub(crate) fn arrived(door: &Door, ops: &[Op], line: u64) -> Result<String, String> {
    let (from, ids) = (Instant::now(), items(ops));
    loop {
        // Counted in the order of writing, so what was just changed is in it.
        let left = door.hand.with(|s| s.sync().map_or(Ok(0), |(db, state)| state.left(db)))?;
        let mine = ids.clone();
        let (now, no) = door.app(move |s, _| (s.sync.now, s.agents.client.as_ref().and_then(|c| c.refused.iter().find(|(id, _)| mine.contains(id)).map(|x| x.1.clone()))))?;
        let kept = |why: &str| Ok(format!("\n\n{why} It is kept on this machine and sent as soon as that is possible, so don't do it again."));
        match no {
            Some(Why::Access | Why::Gone) => {
                door.app(move |s, _| {
                    let Some(d) = s.agents.did.iter_mut().find(|d| d.id == line) else { return };
                    (d.no, d.back) = (Some("Not allowed. The server did not take it".into()), Back::None);
                    let d = d.clone();
                    s.saver.write(Write::Did(Box::new(d)));
                })?;
                return Err("Sandstone did not take this change, because you may not change that any more, or it is gone. Look again at what you can see with folders_list".into());
            }
            Some(Why::Full) => return kept("The person's storage in Sandstone is full, so this isn't on their devices yet."),
            Some(Why::Plus) => return kept("Sandstone Plus has ended for this space, so this isn't on the person's devices yet."),
            Some(Why::Slow) => return kept("You have changed more than an agent can in an hour, so this isn't on the person's devices yet. Slow down."),
            Some(Why::Paused) => return kept("The person has just paused all agents, so this isn't on their devices yet."),
            Some(_) => return kept("Sandstone did not take this yet."),
            None if left == 0 => return Ok(String::new()),
            None => {}
        }
        let off = matches!(now, Now::Offline | Now::Connecting);
        if from.elapsed() > if off { BACK } else { SENDS } {
            return kept(if off { "This machine has no connection to Sandstone, so this isn't on the person's devices yet." } else { "This is still being sent to the person's devices." });
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// `sandstone call TOOL JSON`, for a script or a build. The answer is printed, and it ends with 1 when it is a no.
pub fn call(tool: Option<String>, args: Option<String>) -> i32 {
    let list = || acts::ALL.iter().map(|t| format!("  {:<16} {}", t.id, t.line)).collect::<Vec<_>>().join("\n");
    let Some(tool) = tool else {
        eprintln!("sandstone call ACTION [JSON]\n\n{}", list());
        return 2;
    };
    let args = match args.as_deref().map(rune_json::parse_owned) {
        None => rune_json::json!({}),
        Some(Ok(v)) => v,
        Some(Err(e)) => {
            eprintln!("sandstone: the second part has to be JSON: {e}");
            return 2;
        }
    };
    #[cfg(unix)]
    {
        let (db, start) = at();
        let done = wire::reach(&db, start).and_then(|c| {
            wire::send(&c, None, "Command line", &tool, &args)?;
            wire::wait(&c, Duration::from_secs(60), || {})
        });
        match done {
            Ok(x) => {
                println!("{x}");
                0
            }
            Err(e) => {
                eprintln!("{e}");
                1
            }
        }
    }
    #[cfg(not(unix))]
    {
        let _ = args;
        eprintln!("Agents can't connect on Windows yet");
        1
    }
}

/// Which notes an agent on this machine means, and what to start when nobody is there.
pub fn at() -> (PathBuf, wire::Start) {
    let start = std::env::var_os("SANDSTONE_NO_START").is_none();
    match key() {
        Some(k) => (place(&k), if start { wire::Start::Client } else { wire::Start::No }),
        None => (store::default_path(), if start { wire::Start::App } else { wire::Start::No }),
    }
}

/// A line of what it did has a number that no other machine gives.
pub(crate) fn new_line(d: &mut Did, me: i64) {
    (d.id, d.who) = (crate::doc::new_id(), far::id(me));
}
