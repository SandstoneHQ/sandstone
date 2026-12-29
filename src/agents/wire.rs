//! How a call gets from `sandstone mcp` to the app that is open: a socket beside the notes that only this person's
//! programs can reach. One line goes in, one line comes back, and hanging up before that means never mind.
//!
//! There is none on Windows yet.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use rune_json::{Value, json};

use super::{Door, KNOWN, acts, known};
use crate::apps::{self, Id};

#[cfg(unix)]
pub use std::os::unix::net::UnixStream as Stream;
#[cfg(unix)]
use std::os::unix::net::UnixListener;

/// So long a line is somebody's mistake.
const LONGEST: u64 = 16 << 20;
/// So many calls at once. One from the web takes two, because it goes in by the same door.
const MANY: usize = 64;

/// The socket of the notes at `db`.
pub fn path(db: &Path) -> PathBuf {
    db.with_extension("sock")
}

/// Takes calls until it is dropped.
pub struct Line {
    path: PathBuf,
    stop: Arc<AtomicBool>,
    /// Which file it made. One that a newer copy put in its place stays.
    file: Option<u64>,
}

impl Drop for Line {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if self.file.is_some() && file(&self.path) == self.file {
            #[cfg(unix)]
            let _ = Stream::connect(&self.path);
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

#[cfg(unix)]
fn file(path: &Path) -> Option<u64> {
    std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(path).ok()?).into()
}

#[cfg(not(unix))]
fn file(_: &Path) -> Option<u64> {
    None
}

#[cfg(not(unix))]
impl Line {
    pub fn start(_: &Path, _: Door) -> Result<Line, String> {
        Err("Agents can't connect on Windows yet".into())
    }
}

#[cfg(unix)]
impl Line {
    pub fn start(path: &Path, door: Door) -> Result<Line, String> {
        use std::os::unix::fs::PermissionsExt;
        // Left there by one that was killed. There is only one app for these notes, so nobody is listening.
        let _ = std::fs::remove_file(path);
        let l = UnixListener::bind(path).map_err(|e| format!("Agents can't connect: {e}"))?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        std::thread::Builder::new().name("agents".into()).spawn(move || {
            let busy = Arc::new(AtomicUsize::new(0));
            for c in l.incoming() {
                if stopped.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(c) = c else { continue };
                if busy.load(Ordering::SeqCst) >= MANY {
                    let _ = say(&c, &no("Sandstone is busy with other calls. Try again in a moment"));
                    continue;
                }
                busy.fetch_add(1, Ordering::SeqCst);
                let (door, busy) = (door.clone(), busy.clone());
                let _ = std::thread::Builder::new().name("agent".into()).spawn(move || {
                    answer(&c, &door);
                    busy.fetch_sub(1, Ordering::SeqCst);
                });
            }
        }).map_err(|e| e.to_string())?;
        Ok(Line { path: path.to_owned(), stop, file: file(path) })
    }
}

fn no(why: &str) -> Value {
    json!({ "no": why })
}

#[cfg(unix)]
fn say(mut c: &Stream, v: &Value) -> std::io::Result<()> {
    let mut line = rune_json::to_string(v).unwrap_or_default();
    line.push('\n');
    c.write_all(line.as_bytes())
}

#[cfg(unix)]
fn hear(c: &Stream) -> Option<Value> {
    let mut line = String::new();
    BufReader::new(c.take(LONGEST)).read_line(&mut line).ok()?;
    rune_json::parse_owned(line.trim()).ok()
}

/// Which agent it is, from what its settings say after `mcp`, or what it calls itself.
pub fn who(said: Option<&str>, client: &str) -> (String, String) {
    match said.filter(|s| !s.is_empty()) {
        Some(id) => KNOWN.iter().find(|k| k.0 == id && k.0 != "mcp").map_or_else(|| known(id), |k| (k.0.into(), k.1.into())),
        None => known(client),
    }
}

/// Whether the other end hung up. It must have nothing more to say.
#[cfg(unix)]
pub(super) fn gone(c: &Stream) -> bool {
    let _ = c.set_nonblocking(true);
    let there = matches!((&mut { c }).read(&mut [0u8; 1]), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock);
    let _ = c.set_nonblocking(false);
    !there
}

#[cfg(unix)]
fn answer(c: &Stream, door: &Door) {
    let _ = c.set_read_timeout(Some(Duration::from_secs(10)));
    let Some(v) = hear(c) else { return };
    let word = |k: &str| v.get(k).and_then(|x| x.as_str());
    // From our server, which passes on what an agent on the web says. Only a client is asked that way.
    if let Some(m) = v.get("mcp") {
        if let Some(db) = door.app(|s, _| s.agents.client.is_some().then(super::client::own)).ok().flatten().flatten() {
            super::mcp::one(m, c, &db);
        }
        return;
    }
    if word("ask") == Some("apps") {
        let have = door.app(|s, _| s.my_apps().map(|a| Value::from(a.key)).collect::<Vec<_>>()).unwrap_or_default();
        let _ = say(c, &json!({ "apps": Value::Array(have) }));
        return;
    }
    let Some(tool) = word("call") else { return drop(say(c, &no("That isn't a call"))) };
    let known = door.app(|s, _| s.me().filter(|m| m.is_agent()).map(|m| (super::far::id(m.id), m.name.clone())));
    let (id, name) = known.ok().flatten().unwrap_or_else(|| who(word("agent"), word("client").unwrap_or_default()));
    // Nothing more comes, so anything but "not yet" means that nobody waits any more.
    let gone = || gone(c);
    let args = v.get("args").cloned().unwrap_or(json!({}));
    let _ = say(c, &match acts::run(door, &id, &name, tool, args, &gone) { Ok(text) => json!({ "ok": text }), Err(why) => no(&why) });
}

// The other end.

/// What is started when nobody answers for the notes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    No,
    /// The app with its window.
    App,
    /// `sandstone serve`, which goes by itself.
    Client,
}

/// The app these notes are in, which is started if it isn't open.
#[cfg(unix)]
pub fn reach(db: &Path, start: Start) -> Result<Stream, String> {
    let at = path(db);
    if let Ok(c) = Stream::connect(&at) {
        return Ok(c);
    }
    let closed = if start == Start::Client { "Sandstone could not start on this machine. `sandstone serve` says why" } else { "Sandstone isn't open. Ask the person to open it, and try again" };
    if start == Start::No {
        return Err(closed.into());
    }
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut run = std::process::Command::new(program);
    if start == Start::Client {
        run.args(["serve", "--idle"]);
    }
    run.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    // It stays when the agent goes.
    std::os::unix::process::CommandExt::process_group(&mut run, 0);
    let mut app = run.spawn().map_err(|_| closed)?;
    let since = Instant::now();
    while since.elapsed() < Duration::from_secs(20) {
        std::thread::sleep(Duration::from_millis(80));
        if let Ok(c) = Stream::connect(&at) {
            return Ok(c);
        }
        if matches!(app.try_wait(), Ok(Some(e)) if !e.success()) {
            break;
        }
    }
    Err(closed.into())
}

/// Sends a call. What is given back is waited on by [`wait`].
#[cfg(unix)]
pub fn send(c: &Stream, agent: Option<&str>, client: &str, tool: &str, args: &Value) -> Result<(), String> {
    say(c, &json!({ "call": tool, "agent": agent.map_or(Value::Null, Value::from), "client": client, "args": args })).map_err(|_| super::CLOSING.into())
}

/// The answer, with `still` called each time so much time went by without one.
#[cfg(unix)]
pub fn wait(c: &Stream, every: Duration, mut still: impl FnMut()) -> Result<String, String> {
    let _ = c.set_read_timeout(Some(every));
    let mut line = Vec::new();
    let mut from = c;
    let mut part = [0u8; 8192];
    while !line.ends_with(b"\n") {
        match from.read(&mut part) {
            Ok(0) => return Err("Sandstone was closed".into()),
            Ok(n) => line.extend_from_slice(&part[..n]),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => still(),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return Err("Sandstone was closed".into()),
        }
    }
    let v = std::str::from_utf8(&line).ok().and_then(|l| rune_json::parse_owned(l.trim()).ok()).ok_or("Sandstone gave no answer")?;
    match (v.get("ok").and_then(|x| x.as_str()), v.get("no").and_then(|x| x.as_str())) {
        (Some(ok), _) => Ok(ok.into()),
        (_, no) => Err(no.unwrap_or("Sandstone gave no answer").into()),
    }
}

/// The apps somebody has added: from the app when it is open, and otherwise from what it wrote down.
pub fn have(db: &Path) -> Vec<Id> {
    // An agent elsewhere has every action. Starting its copy only to say so would keep it waiting.
    if super::client::key().is_some() {
        return apps::ALL.iter().map(|a| a.id).collect();
    }
    #[cfg(unix)]
    if let Ok(c) = Stream::connect(path(db)) {
        let _ = c.set_read_timeout(Some(Duration::from_secs(5)));
        if say(&c, &json!({ "ask": "apps" })).is_ok()
            && let Some(v) = hear(&c)
        {
            let keys: Vec<&str> = v.get("apps").and_then(|a| a.as_array()).unwrap_or_default().iter().filter_map(|k| k.as_str()).collect();
            return apps::ALL.iter().filter(|a| keys.contains(&a.key)).map(|a| a.id).collect();
        }
    }
    apps::Apps::read(crate::store::peek(db, "apps"), "").added().to_vec()
}
