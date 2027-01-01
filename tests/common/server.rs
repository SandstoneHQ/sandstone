//! The real server, as a program of its own with its own database, and people who sign in there.
#![allow(dead_code)]
//!
//! It is built from `../server`, and needs the Postgres that `../server/bin/postgres` starts, with a database of its own
//! there. Who doesn't have that folder can't run these tests, and they say so.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use rune_json::{Value, json};
use sandstone::app::App;
use sandstone::doc::{Data, Doc, new_id};
use sandstone::store::{Head, Save, Sqlite, Store};
use sandstone::sync::{self, http::Api, line::Now, wire};
use sandstone::when;
#[allow(unused_imports)]
pub use sandstone::{share::What, sync::wire::Level};

use super::Page;

fn program() -> Option<&'static Path> {
    static BUILT: OnceLock<Option<PathBuf>> = OnceLock::new();
    BUILT.get_or_init(|| {
        // For many runs at once, which would build it each time.
        if let Some(p) = std::env::var_os("SANDSTONE_TEST_SERVER") {
            return Some(p.into());
        }
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../server");
        if !from.join("go.mod").exists() {
            eprintln!("../server is not here, so nothing was tested");
            return None;
        }
        let to = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("server-{}", std::process::id()));
        let ok = Command::new("go").args(["build", "-o"]).arg(&to).arg(".").current_dir(from).status().expect("go is installed").success();
        assert!(ok, "the server could not be built");
        Some(to)
    }).as_deref()
}

/// The address of a database in the Postgres for tests.
fn at(base: &str) -> String {
    let to = std::env::var("TEST_POSTGRES").unwrap_or_else(|_| "postgres://sandstone:sandstone@127.0.0.1:5439".into());
    format!("{to}/{base}?sslmode=disable")
}

/// Runs a program that comes with Postgres.
fn tool(name: &str, args: &[&str], say: &str) -> String {
    let mut c = Command::new(name).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap_or_else(|e| panic!("{name}: {e}"));
    c.stdin.take().unwrap().write_all(say.as_bytes()).unwrap();
    let out = c.wait_with_output().unwrap();
    assert!(out.status.success(), "{name}: {} (is ../server/bin/postgres running?)", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap().trim_end_matches('\n').to_owned()
}

fn sql(base: &str, q: &str) -> String {
    tool("psql", &["-XqAt", "-F", "\t", "-v", "ON_ERROR_STOP=1", &at(base)], q)
}

pub struct Server {
    pub dir: PathBuf,
    pub url: String,
    pub port: u16,
    /// The name of its database.
    base: String,
    run: Child,
    /// Where it asks who has paid.
    polar: Polar,
}

/// Stands in for Polar: it sells, and says who has paid.
#[derive(Clone)]
struct Polar {
    pub port: u16,
    paid: Arc<AtomicBool>,
    /// What was asked to be paid for spaces, and what was paid: the name of the customer, and for how many.
    asked: Arc<Mutex<Vec<(String, i64)>>>,
    teams: Arc<Mutex<Vec<(String, i64)>>>,
}

impl Polar {
    fn start() -> Polar {
        let door = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let p = Polar { port: door.local_addr().unwrap().port(), paid: Arc::default(), asked: Arc::default(), teams: Arc::default() };
        let me = p.clone();
        std::thread::spawn(move || for c in door.incoming() {
            let Ok(mut c) = c else { return };
            let mut r = BufReader::new(c.try_clone().unwrap());
            let (mut first, mut line, mut long) = (String::new(), String::new(), 0);
            let _ = r.read_line(&mut first);
            while r.read_line({ line.clear(); &mut line }).is_ok_and(|n| n > 2) {
                if let Some(n) = line.to_lowercase().strip_prefix("content-length:") { long = n.trim().parse().unwrap() }
            }
            let mut body = vec![0; long];
            let _ = r.read_exact(&mut body);
            let body: Value = rune_json::parse_owned(&String::from_utf8_lossy(&body)).unwrap_or(Value::Null);
            if let (Some(who), Some(n)) = (body.get("external_customer_id").and_then(|x| x.as_str()), body.get("seats").and_then(|x| x.as_i64())) {
                me.asked.lock().unwrap().push((who.to_owned(), n));
            }
            let page = format!("http://127.0.0.1:{}/page", me.port);
            let team = first.split("/external/").nth(1).and_then(|x| x.strip_suffix("/state HTTP/1.1\r\n")).filter(|x| x.starts_with("space-")).map(str::to_owned);
            let v = if let Some(who) = team {
                let n = me.teams.lock().unwrap().iter().find(|x| x.0 == who).map(|x| x.1);
                json!({ "active_subscriptions": Value::Array(n.map(|n| json!({ "id": who.as_str(), "product_id": "team", "seats": n, "current_period_end": "2199-01-01T00:00:00Z", "cancel_at_period_end": false })).into_iter().collect()) })
            } else if first.contains("/state ") {
                let one = json!({ "product_id": "plus", "current_period_end": "2199-01-01T00:00:00Z", "cancel_at_period_end": false });
                json!({ "active_subscriptions": Value::Array(if me.paid.load(SeqCst) { vec![one] } else { Vec::new() }) })
            } else {
                json!({ "url": page.as_str(), "customer_portal_url": page.as_str() })
            };
            let v = rune_json::to_string(&v).unwrap();
            let _ = write!(c, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{v}", v.len());
        });
        p
    }
}

impl Server {
    pub fn start(name: &str) -> Option<Server> { Server::with(name, None) }

    /// One that has run before: `server.sql` with its database, and `files`.
    pub fn with(name: &str, before: Option<&Path>) -> Option<Server> {
        let program = program()?;
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("storage/app/private")).unwrap();
        std::fs::create_dir_all(dir.join("storage/logs")).unwrap();
        // Below those the system gives to everybody who asks for any, so that nothing takes it before the server does.
        // Every program of tests starts somewhere else.
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let port = loop {
            let p = (20_000 + (std::process::id() * 37 + NEXT.fetch_add(1, SeqCst)) % 12_000) as u16;
            if std::net::TcpListener::bind(("127.0.0.1", p)).is_ok() {
                break p;
            }
        };
        let polar = Polar::start();
        let base = format!("app_{}_{port}", std::process::id());
        sql("postgres", &format!("CREATE DATABASE {base} LOCALE 'C' TEMPLATE template0"));
        if let Some(b) = before {
            tool("psql", &["-Xq", "-v", "ON_ERROR_STOP=1", "-f", b.join("server.sql").to_str().unwrap(), &at(&base)], "");
            assert!(Command::new("cp").arg("-r").arg(b.join("files/.")).arg(dir.join("storage/app")).status().unwrap().success());
        }
        assert!(Server::command(program, &dir, port, &polar, &base).args(["migrate", "-n"]).stdout(Stdio::null()).status().unwrap().success());
        let run = Server::serve(program, &dir, port, &polar, &base);
        let s = Server { url: format!("http://127.0.0.1:{port}"), dir, port, base, run, polar };
        s.up();
        Some(s)
    }

    /// From now on it only talks with apps that speak at least this.
    pub fn asks_for(&mut self, oldest: &str) {
        std::fs::write(self.dir.join(".env"), format!("OLDEST_APP={oldest}\n")).unwrap();
        self.down();
        self.back();
    }

    fn command(program: &Path, dir: &Path, port: u16, polar: &Polar, base: &str) -> Command {
        let mut c = Command::new(program);
        c.current_dir(dir).env_clear().envs(["PATH", "HOME"].iter().filter_map(|k| Some((*k, std::env::var_os(k)?)))).envs([
            ("APP_ENV", "local"), ("APP_DEBUG", "true"), ("APP_NAME", "Sandstone"), ("APP_KEY", "base64:dGVzdHMgb25seSwgbmV2ZXIgYSByZWFsIGtleSEhISE="), ("CACHE_STORE", "memory"),
            ("SESSION_DRIVER", "memory"), ("QUEUE_CONNECTION", "sync"), ("MAIL_MAILER", "log"), ("MAIL_FROM_ADDRESS", "hello@example.com"), ("FILESYSTEM_DISK", "local"), ("OTEL_SDK_DISABLED", "true"),
            ("POLAR_TOKEN", "test"), ("POLAR_PRODUCT", "plus"), ("POLAR_TEAM", "team"),
        ]).env("POLAR_API", format!("http://127.0.0.1:{}", polar.port)).env("APP_URL", format!("http://127.0.0.1:{port}")).env("DATABASE_URL", at(base))
            .env("AGENT_PROGRAM", env!("CARGO_BIN_EXE_sandstone")).env("AGENT_SERVER", format!("http://127.0.0.1:{port}")).env("AGENT_DIR", Server::agents(port));
        c
    }

    /// Where the server keeps the copies of agents on the web. Short, because the way to a socket can't be long.
    pub fn agents(port: u16) -> PathBuf {
        std::env::temp_dir().join(format!("ssw-{port}"))
    }

    fn serve(program: &Path, dir: &Path, port: u16, polar: &Polar, base: &str) -> Child {
        let log = || std::fs::OpenOptions::new().create(true).append(true).open(dir.join("log")).unwrap();
        Server::command(program, dir, port, polar, base).args(["serve", "--host", "127.0.0.1", "--port", &port.to_string()]).stdout(log()).stderr(log()).spawn().unwrap()
    }

    fn up(&self) {
        let end = Instant::now() + Duration::from_secs(20);
        while std::net::TcpStream::connect(("127.0.0.1", self.port)).is_err() {
            assert!(Instant::now() < end, "the server didn't start: {}", self.log());
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    pub fn log(&self) -> String {
        std::fs::read_to_string(self.dir.join("log")).unwrap_or_default()
    }

    /// It breaks down, with no time to say goodbye.
    pub fn down(&mut self) {
        let _ = self.run.kill();
        let _ = self.run.wait();
    }

    pub fn back(&mut self) {
        self.run = Server::serve(program().unwrap(), &self.dir, self.port, &self.polar, &self.base);
        self.up();
    }

    /// All that is in its database, as text.
    pub fn dump(&self) -> String { tool("pg_dump", &["--inserts", &at(&self.base)], "") }

    /// Makes a backup.
    pub fn backup(&self) {
        tool("pg_dump", &["-Fc", "-f", self.dir.join("backup").to_str().unwrap(), &at(&self.base)], "");
    }

    /// The database is lost, and the last backup takes its place.
    pub fn restore(&mut self) {
        self.down();
        sql("postgres", &format!("DROP DATABASE {} WITH (FORCE)", self.base));
        sql("postgres", &format!("CREATE DATABASE {} LOCALE 'C' TEMPLATE template0", self.base));
        tool("pg_restore", &["--no-owner", "--exit-on-error", "-d", &at(&self.base), self.dir.join("backup").to_str().unwrap()], "");
        self.back();
    }

    pub fn api(&self) -> Api {
        Api::new(self.url.clone(), String::new())
    }

    /// Signs somebody in with the code from their email. The answer is what the server says about them, and a secret.
    pub fn enter(&self, email: &str) -> (String, String) {
        self.api().ask("POST", "/codes", Some(&json!({ "email": email }))).unwrap();
        let code = self.code(email);
        let v = self.api().ask("POST", "/devices", Some(&json!({ "email": email, "code": code, "device": "Test" }))).unwrap();
        (rune_json::to_string(v.get("me").unwrap()).unwrap(), wire::text(&v, "token"))
    }

    /// Somebody new who has Plus, without an email. A computer gets only so many codes in an hour, and some tests need hundreds of people.
    #[allow(dead_code)]
    pub fn meets(&self, email: &str) -> (String, String) {
        let space = sandstone::doc::new_id();
        self.sql(&format!("WITH u AS (INSERT INTO users (email, created_at, plus_until) VALUES ('{email}', 1, extract(epoch FROM now())::bigint + 2592000) RETURNING id),
            s AS (INSERT INTO spaces (id, name, personal, owner_id) SELECT {space}, 'Personal', true, id FROM u RETURNING id, owner_id),
            a AS (INSERT INTO addresses (email, user_id, at) SELECT '{email}', id, 1 FROM u)
            INSERT INTO members (space_id, user_id, at) SELECT {space}, id, 1 FROM u"));
        self.again(email)
    }

    /// The code in the last email to somebody.
    pub fn code(&self, email: &str) -> String {
        let end = Instant::now() + Duration::from_secs(5);
        loop {
            let log = self.log();
            let line = log.lines().rev().find(|l| l.contains("mail logged") && l.contains(&format!("to={email}")) && l.contains("Sandstone code"));
            if let Some(l) = line {
                break l.split("subject=\"").nth(1).unwrap()[..6].to_owned();
            }
            assert!(Instant::now() < end, "no email came");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The same person on one more device. There are only two codes a minute, so this one skips the email.
    pub fn again(&self, email: &str) -> (String, String) {
        let secret = format!("test-{:x}", sandstone::doc::new_id());
        let mark = sync::line::hash(secret.as_bytes());
        self.sql(&format!("INSERT INTO devices (user_id, name, token, created_at, seen_at) SELECT id, 'Test', '{mark}', extract(epoch FROM now())::bigint, extract(epoch FROM now())::bigint FROM users WHERE email = '{email}'"));
        let me = Api::new(self.url.clone(), secret.clone()).ask("GET", "/me", None).unwrap();
        (rune_json::to_string(&me).unwrap(), secret)
    }

    /// Runs something in its database. Values of a row have a tab between them.
    pub fn sql(&self, q: &str) -> String {
        sql(&self.base, q)
    }

    /// Paid until a month from now, or until yesterday a week ago.
    pub fn plus(&self, email: &str, paid: bool) {
        let days = if paid { 30 } else { -7 };
        let who = self.sql(&format!("UPDATE users SET plus_until = extract(epoch FROM now())::bigint + {days} * 86400 WHERE email = '{email}' RETURNING email"));
        assert_eq!(who, email);
    }

    /// Everybody pays Polar at this moment.
    pub fn buy(&self) {
        self.polar.paid.store(true, SeqCst);
    }

    /// The ones that were asked to pay for a space do, and only for that.
    pub fn buy_teams(&self) {
        let all: Vec<_> = self.polar.asked.lock().unwrap().drain(..).collect();
        self.polar.teams.lock().unwrap().extend(all);
    }

    /// Somebody who has Plus.
    pub fn pays(&self, email: &str) -> (String, String) {
        let first = self.enter(email);
        self.plus(email, true);
        let me = Api::new(self.url.clone(), first.1.clone()).ask("GET", "/me", None).unwrap();
        (rune_json::to_string(&me).unwrap(), first.1)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // It was killed, so what runs below it is still there.
        for d in std::fs::read_dir(Server::agents(self.port)).into_iter().flatten().flatten() {
            let pid = std::fs::read_to_string(d.path().join("notes.lock")).unwrap_or_default();
            if std::fs::read_to_string(format!("/proc/{}/cmdline", pid.trim())).is_ok_and(|c| c.contains("sandstone\0serve")) {
                let _ = Command::new("kill").arg(pid.trim()).status();
            }
        }
        let _ = std::fs::remove_dir_all(Server::agents(self.port));
        self.down();
        let _ = Command::new("psql").args(["-Xqc", &format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.base), &at("postgres")]).stdout(Stdio::null()).stderr(Stdio::null()).status();
        if std::thread::panicking() {
            eprintln!("the server is in {} and said:\n{}", self.dir.display(), self.log().lines().rev().take(20).collect::<Vec<_>>().join("\n"));
        } else {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

/// A line to the server on which everything takes this long, one way, and now and then half as long again. Gives its address.
pub fn slow(to: &str, takes: Duration) -> String {
    use std::net::{Shutdown, TcpListener, TcpStream};
    let to = to.trim_start_matches("http://").to_owned();
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = door.local_addr().unwrap().port();
    let carry = move |mut from: TcpStream, mut to: TcpStream| {
        let (put, get) = std::sync::mpsc::channel::<(Instant, Vec<u8>)>();
        std::thread::spawn(move || {
            for (at, b) in get {
                std::thread::sleep(at.saturating_duration_since(Instant::now()));
                if to.write_all(&b).is_err() { break }
            }
            let _ = to.shutdown(Shutdown::Write);
        });
        std::thread::spawn(move || {
            let (mut b, mut n) = (vec![0; 32 * 1024], 0);
            while let Ok(k) = from.read(&mut b) {
                if k == 0 { break }
                n += 1;
                let more = if n % 7 == 0 { takes / 2 } else { Duration::ZERO };
                if put.send((Instant::now() + takes + more, b[..k].to_vec())).is_err() { break }
            }
        });
    };
    std::thread::spawn(move || {
        for a in door.incoming().flatten() {
            let Ok(b) = TcpStream::connect(&to) else { continue };
            let _ = (a.set_nodelay(true), b.set_nodelay(true));
            carry(a.try_clone().unwrap(), b.try_clone().unwrap());
            carry(b, a);
        }
    });
    format!("http://127.0.0.1:{port}")
}

/// A way to a server that can be shut for one device, while all the others go on.
#[allow(dead_code)]
pub struct Way {
    pub url: String,
    shut: Arc<std::sync::atomic::AtomicBool>,
    /// Only the line that stays open gets through, and every other request is lost.
    only_line: Arc<std::sync::atomic::AtomicBool>,
    lines: Arc<std::sync::Mutex<Vec<std::net::TcpStream>>>,
}

#[allow(dead_code)]
impl Way {
    pub fn to(url: &str) -> Way {
        use std::net::{Shutdown, TcpListener, TcpStream};
        let to = url.trim_start_matches("http://").to_owned();
        let door = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://127.0.0.1:{}", door.local_addr().unwrap().port());
        let shut = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let only_line = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let lines = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (no, only, all) = (shut.clone(), only_line.clone(), lines.clone());
        std::thread::spawn(move || for a in door.incoming().flatten() {
            if only.load(std::sync::atomic::Ordering::SeqCst) {
                let mut b = [0; 2048];
                let _ = a.set_read_timeout(Some(Duration::from_secs(2)));
                let n = a.peek(&mut b).unwrap_or(0);
                if !String::from_utf8_lossy(&b[..n]).to_lowercase().contains("upgrade: websocket") { continue }
                let _ = a.set_read_timeout(None);
            }
            let Ok(b) = TcpStream::connect(&to) else { continue };
            let _ = (a.set_nodelay(true), b.set_nodelay(true));
            {
                // Looked at together with the list: one that was let in while it was shut stayed open, and nobody was ever away.
                let mut all = all.lock().unwrap();
                if no.load(std::sync::atomic::Ordering::SeqCst) { continue }
                all.extend([a.try_clone().unwrap(), b.try_clone().unwrap()]);
            }
            for (mut from, mut to) in [(a.try_clone().unwrap(), b.try_clone().unwrap()), (b, a)] {
                std::thread::spawn(move || {
                    let _ = std::io::copy(&mut from, &mut to);
                    let _ = (to.shutdown(Shutdown::Both), from.shutdown(Shutdown::Both));
                });
            }
        });
        Way { url, shut, only_line, lines }
    }

    /// Breaks every line at once, in the middle of whatever is on it, and lets no new one through.
    pub fn shut(&self) {
        let mut lines = self.lines.lock().unwrap();
        self.shut.store(true, std::sync::atomic::Ordering::SeqCst);
        for l in lines.drain(..) { let _ = l.shutdown(std::net::Shutdown::Both); }
    }

    pub fn only_line(&self) { self.only_line.store(true, std::sync::atomic::Ordering::SeqCst); }

    pub fn open(&self) {
        self.only_line.store(false, std::sync::atomic::Ordering::SeqCst);
        self.shut.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

/// A way to a server on which only the answers to requests like `what` take this long. All else, live changes too, is as fast as ever.
#[allow(dead_code)]
pub fn late(url: &str, what: &'static str, takes: Duration) -> String {
    use std::io::{Read, Write};
    use std::net::{Shutdown, TcpListener, TcpStream};
    let to = url.trim_start_matches("http://").to_owned();
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = door.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for (a, b) in door.incoming().flatten().filter_map(|a| Some((a, TcpStream::connect(&to).ok()?))) {
            let _ = (a.set_nodelay(true), b.set_nodelay(true));
            let asked = Arc::new(std::sync::atomic::AtomicBool::new(false));
            for (mut from, mut to, up) in [(a.try_clone().unwrap(), b.try_clone().unwrap(), true), (b, a, false)] {
                let asked = asked.clone();
                std::thread::spawn(move || {
                    let mut b = vec![0; 32 * 1024];
                    while let Ok(n @ 1..) = from.read(&mut b) {
                        if up && b[..n].starts_with(what.as_bytes()) { asked.store(true, std::sync::atomic::Ordering::SeqCst) }
                        if !up && asked.swap(false, std::sync::atomic::Ordering::SeqCst) { std::thread::sleep(takes) }
                        if to.write_all(&b[..n]).is_err() { break }
                    }
                    let _ = to.shutdown(Shutdown::Write);
                });
            }
        }
    });
    format!("http://127.0.0.1:{port}")
}

/// With numbers that nobody else has, as real notes.
#[allow(dead_code)]
pub fn filled(mut s: Sqlite, store: Vec<Vec<Data>>) -> Sqlite {
    for (i, blocks) in store.into_iter().enumerate() {
        let mut doc = Doc::new(blocks);
        let at = when::now() - i as i64 * 5000;
        let head = Head { id: new_id(), title: doc.title().into(), preview: doc.preview(), created: at, edited: at, ..Head::default() };
        s.save(&Save { head, changes: doc.take_changes() }).unwrap();
    }
    s
}

/// The app on one device.
pub struct Device {
    /// Not on the stack: a window takes 150 KB of it, and a test with five of them had none left.
    pub p: Box<Page>,
    pub secret: String,
    pub url: String,
    /// The person at it lets their other devices in as soon as they ask, without a look at the letters.
    pub kind: bool,
    /// With the key it asked with. When it asks again, that is another one, and it is looked at again.
    let_in: Vec<(i64, Option<sandstone::lock::Public>)>,
}

impl Device {
    /// The device that this one is, or was, with the notes of that file.
    pub fn again(url: &str, file: &std::path::Path, was: &Device) -> Device {
        let mut d = Device::at(url, App::at(file));
        d.secret = was.secret.clone();
        d
    }

    /// With nothing in it, and nobody signed in.
    pub fn new(s: &Server) -> Device {
        Device::of(s, App::new(Box::new(Sqlite::in_memory().unwrap())))
    }

    pub fn of(s: &Server, app: App) -> Device {
        Device::at(&s.url, app)
    }

    pub fn at(url: &str, mut app: App) -> Device {
        app.sync.place = Some(url.to_owned());
        let mut p = Box::new(Page::new(app));
        sync::start(&mut p.rt.state, Arc::new(|| {}));
        Device { p, secret: String::new(), url: url.to_owned(), kind: true, let_in: Vec::new() }
    }

    pub fn sign_in(&mut self, who: &(String, String)) {
        self.secret = who.1.clone();
        sync::sign_in(&mut self.p.rt.state, &who.0, &who.1);
        self.p.rt.invalidate();
    }

    pub fn app(&self) -> &App {
        &self.p.rt.state
    }

    /// Its notes as they are on the disk now, in another file.
    pub fn kept(&self, file: &std::path::Path) {
        let file = file.to_owned();
        assert!(self.app().saver.settle(Duration::from_secs(60)));
        self.app().saver.hand().with(move |x| {
            let _ = std::fs::remove_file(&file);
            Ok(x.sync().unwrap().0.execute("VACUUM INTO ?1", [file.to_str().unwrap()]).map(drop).unwrap())
        }).unwrap();
    }

    /// Whether something with these words is on the screen.
    pub fn says(&self, words: &str) -> bool {
        self.p.rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains(words)))
    }

    pub fn step(&mut self) {
        self.p.rt.invalidate();
        self.p.frames(1);
        if self.kind && self.app().sync.held.handed {
            self.p.rt.update(|s, tx| sandstone::safe::same(s, tx));
        }
        // Whoever couldn't be let in while there was no connection is looked at again after.
        if self.app().sync.now != Now::Here { self.let_in.clear() }
        if self.kind && !self.app().sync.held.dark && self.app().sync.now == Now::Here {
            let ask: Vec<_> = self.app().sync.me.iter().flat_map(|m| &m.doors).filter(|d| d.sealed.is_empty() && !self.let_in.contains(&(d.id, d.public))).cloned().collect();
            for d in ask {
                self.let_in.push((d.id, d.public));
                sandstone::safe::approve(&mut self.p.rt.state, d, true, |_, r, _| match r {
                    // It went away again, asked with another key, or another one of theirs was faster.
                    Err(f) if matches!(f.code, 0 | 404 | 409) => {}
                    r => drop(r.unwrap()),
                });
            }
        }
    }

    /// Everything that was written here is on the disk and on the server.
    pub fn done(&self) -> bool {
        let s = self.app();
        s.saver.settle(Duration::from_secs(60)) && !(s.open.is_some() && s.doc.has_changes()) && s.sync.now == Now::Here && !s.sync.held.dark && {
            s.saver.hand().with(|x| {
                let (db, state) = x.sync().unwrap();
                Ok(state.left(db)? == 0 && !state.has_news(db)? && !sync::keys::waits(db)?)
            }).unwrap()
        }
    }

    pub fn ask(&self, method: &str, path: &str, body: Option<&Value>) -> Result<Value, sync::http::Fail> {
        Api::new(self.url.clone(), self.secret.clone()).ask(method, path, body)
    }

    /// Invites somebody, with everything that the window for it does.
    pub fn invites(&mut self, what: What, level: Level, email: &str) {
        // A space that was just made can only be shared once the server said that it has it.
        if let What::Space(id) = what { until(&mut [self], "the server has the space", |d| d[0].app().me().is_some_and(|m| m.space(id as i64).is_some())) }
        let done = Arc::new(std::sync::Mutex::new(None));
        let d = done.clone();
        self.p.rt.update(|s, _| sandstone::share::ask_in(s, what, level, email, move |_, r, _| *d.lock().unwrap() = Some(r)));
        until(&mut [self], "the invitation is sent", |_| done.lock().unwrap().is_some());
        let r = done.lock().unwrap().take();
        r.unwrap().unwrap();
    }

    /// Says yes to an invitation, as the button does.
    pub fn joins(&mut self, id: i64) {
        self.p.rt.update(move |s, tx| sandstone::share::accept(s, id, tx));
        until(&mut [self], "the invitation is accepted", |d| d[0].app().sync.answering.is_none());
    }

    /// Every note with its folder, space and lines, every folder, canvas and space, in an order of their own.
    pub fn all(&self) -> Vec<String> {
        let s = self.app();
        let folder = |f: Option<u64>| f.and_then(|f| s.folders.iter().find(|x| x.id == f)).map_or("-", |f| &f.name);
        let space = |x: Option<u64>| x.and_then(|x| s.spaces.iter().chain(&s.private).find(|y| y.id == x)).map_or("-", |x| &x.name);
        let mut out: Vec<String> = s.notes.iter().map(|h| {
            let mut rows = s.saver.hand().load(h.id).unwrap();
            rows.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.id.cmp(&b.0.id)));
            let lines: Vec<String> = rows.iter().map(|(d, _)| format!("{:?} {} {:?}", d.kind, d.text, d.marks)).collect();
            format!("note {} {} in {}/{} pinned {} trashed {} tags {:?} status {:?} date {:?} card {:?} preview {} edited {}\n{}", h.id, h.title, space(h.space), folder(h.folder), h.pinned, h.trashed.is_some(), h.tags, h.status, h.date, h.card, h.preview, h.edited, lines.join("\n"))
        }).collect();
        out.extend(s.folders.iter().map(|f| format!("folder {} in {}/{} {:?} {:?} {} section {:?} project {:?}", f.name, space(f.space), folder(f.parent), f.color, f.columns, f.pos, s.section_of(f.id), f.project)));
        out.extend(s.apps.canvas.all.iter().map(|c| {
            let mut things = s.saver.hand().with({ let id = c.id; move |x| x.things(id) }).unwrap();
            things.sort_by_key(|t| t.id);
            format!("canvas {} in {}/{} {:?}", c.name, space(c.space), folder(c.folder), things)
        }));
        out.extend(s.sections.iter().map(|x| format!("section {x:?}")));
        out.extend(s.spaces.iter().map(|x| format!("space {} {:?}", x.name, x.look)));
        out.extend(s.private.iter().map(|x| format!("private {} in {:?}", x.name, x.within)));
        out.extend(s.sync.comments.iter().map(|c| format!("comment on {} by {} {:?}", c.note, c.by, c.data)));
        out.sort();
        out
    }
}

/// Lets all of them go on until this is so.
pub fn until(all: &mut [&mut Device], what: &str, f: impl Fn(&[&mut Device]) -> bool) {
    // A computer that has a lot of other work to do gets more time with WAIT, and what took longer than it should is said.
    let begun = Instant::now();
    let end = begun + Duration::from_secs(std::env::var("WAIT").ok().and_then(|w| w.parse().ok()).unwrap_or(20));
    loop {
        all.iter_mut().for_each(|d| d.step());
        if f(all) {
            if begun.elapsed().as_secs() >= 20 { eprintln!("SLOW {:?} until {what}, load {}", begun.elapsed(), std::fs::read_to_string("/proc/loadavg").unwrap_or_default().trim()); }
            return;
        }
        if Instant::now() > end {
            for d in all.iter() {
                let s = d.app();
                let left = s.saver.hand().with(|x| {
                    let (db, state) = x.sync().unwrap();
                    let list = |sql: &str| -> Vec<String> { db.prepare(sql).unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect() };
                    Ok(format!("waiting for keys {:?}, {} left, changed {:?}, came {:?}", list("SELECT kind || ' ' || item || ' needs ' || needs || ' ' || substr(head, 1, 300) || ' known ' || coalesce((SELECT space || '/' || parent || ' lock ' || substr(lock, 1, 20) || ' moves ' || moves || ' seq ' || seq FROM known k WHERE k.item = shut.item), '-') || ' ring ' || coalesce((SELECT length(ring) / 32 FROM rings r WHERE r.item = shut.item), 0) || ' and of what it needs ' || coalesce((SELECT length(ring) / 32 FROM rings r WHERE r.item = shut.needs), 0) FROM shut"), state.left(db)?, list("SELECT kind || ' ' || item || ' ' || n FROM changed"), list("SELECT head FROM came LIMIT 5")))
                });
                let places = s.saver.hand().with(|x| {
                    let (db, _) = x.sync().unwrap();
                    let list = |sql: &str| -> Vec<String> { db.prepare(sql).unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect() };
                    Ok((list("SELECT id || ' ' || name || coalesce(' known ' || (SELECT data FROM known WHERE item = id), ' not known') FROM spaces"), list("SELECT id || ' ' || name || ' in ' || coalesce(space, 0) || '/' || coalesce(parent, 0) || coalesce(' known in ' || (SELECT space || '/' || parent || ' seq ' || seq || ' ' || data FROM known WHERE item = id), ' not known') FROM folders")))
                });
                eprintln!("places {places:#?} and the window has {:?}", s.spaces.iter().map(|x| (x.id, &x.name)).collect::<Vec<_>>());
                let more = s.saver.hand().with(|x| { let (db, state) = x.sync().unwrap(); Ok((state.has_news(db)?, sync::keys::waits(db)?)) });
                eprintln!("{} {:?} trouble {:?} {:?}: {left:?} dark {} unsaved {} news and keys {more:?}\n{:#?}", &d.secret[d.secret.len() - 4..], s.sync.now, s.sync.trouble, s.trouble, s.sync.held.dark, s.open.is_some() && s.doc.has_changes(), d.all());
            }
            panic!("waited too long until {what}");
        }
        std::thread::sleep(Duration::from_millis(3));
    }
}

/// Waits until all of them are done and have the same.
pub fn same(all: &mut [&mut Device]) {
    until(all, "all have the same", |all| all.iter().all(|d| d.done()) && all.windows(2).all(|w| w[0].all() == w[1].all()));
}
