//! Drives the real app with no window: real keys, mouse and frames, on a store in memory.
#![allow(dead_code)]

pub mod drawn;

use rune::clipboard::MemoryClipboard;
use rune::{ClipboardContent, Env, Ime, Key, KeyEvent, Mods, Runtime};
use sandstone::app::{App, spec};
use sandstone::doc::{Data, Kind};
use sandstone::editor::field_key;
use sandstone::sample;
use sandstone::store::{Sqlite, Store};

pub const SHIFT: Mods = Mods { shift: true, ..Mods::NONE };
pub const CTRL: Mods = Mods { cmd: true, ctrl: cfg!(not(target_os = "macos")), ..Mods::NONE };
pub const CTRL_SHIFT: Mods = Mods { shift: true, ..CTRL };

/// A test that does things at random, from each of these beginnings at the same time. `tools/random` plays others:
/// `SANDSTONE_SEED` is the one to begin with.
#[allow(dead_code)]
pub fn from_all(seeds: &[u64], play: fn(u64)) {
    if let Ok(s) = std::env::var("SANDSTONE_SEED") {
        return play(s.parse().expect("a number"));
    }
    std::thread::scope(|all| {
        for s in seeds {
            all.spawn(move || play(*s));
        }
    });
}

/// Takes a folder of a test away. The thread that writes the notes can still be closing them, and Windows lets nobody take away a file that is open.
pub fn gone(dir: &std::path::Path) {
    for _ in 0..50 {
        if std::fs::remove_dir_all(dir).is_ok() { return }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

pub struct Page {
    pub rt: Runtime<App>,
    pub clip: MemoryClipboard,
    /// What every step left on the screen, while `in_step`.
    pub seen: Vec<u64>,
    /// Wait for the thread with the notes before each frame, so that a session goes the same way every time.
    pub in_step: bool,
    /// Wait for the plugins after each step. Most of our apps are some, and answer a moment later.
    pub calm: bool,
}

pub fn runtime(app: App) -> Runtime<App> {
    sized(app, (1120.0, 820.0))
}

pub fn sized(app: App, size: (f32, f32)) -> Runtime<App> {
    let mut rt = rune::App::new(spec(sample::app)).init(move || app).on_back_gesture(sandstone::phone::gesture).on_key_capture(sandstone::way::on_key)
        .headless_runtime(size, Env { system_dark: false, scale: 1.0 });
    rt.frame(0.0);
    rt
}

pub fn text(s: &str) -> Data {
    Data::new(Kind::Text, s)
}

/// A note with a title and `body`, with the caret at the end of block `at`.
pub fn page(body: Vec<Data>, at: usize) -> Page {
    let mut store = Sqlite::in_memory().unwrap();
    let mut blocks = vec![Data::new(Kind::Title, "Title")];
    blocks.extend(body);
    sample::fill(&mut store, vec![blocks]);
    let mut p = Page::new(App::new(Box::new(store) as Box<dyn Store>));
    let b = &p.rt.state.doc.blocks()[at];
    let (id, end) = (b.id, b.edit.text.len());
    p.rt.state.doc.caret(id, end);
    p.rt.invalidate();
    p.frames(2);
    p
}

impl Page {
    pub fn new(app: App) -> Page {
        let mut rt = runtime(app);
        let clip = rune::clipboard::memory();
        rt.use_clipboard(&clip);
        Page { rt, clip, seen: Vec::new(), in_step: false, calm: false }
    }

    /// A number for everything that is drawn: each shape and letter, its place and its colour.
    pub fn picture(&self) -> u64 {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        let areas = self.rt.spatial_nodes();
        for i in self.rt.instances.iter() {
            let mut i = *i;
            // What is in something that scrolls may be drawn from its corner or from the window's. Rune chooses as
            // time allows, so this goes by where it ends up.
            let bits = i.params[1].to_bits();
            if bits & 0xFFF0_0000 == 0x4B20_0000
                && let Some(a) = areas.get(((bits & 0x000F_FFF0) >> 4) as usize)
            {
                (i.rect[0], i.rect[1]) = (i.rect[0] + a.offset[0], i.rect[1] + a.offset[1]);
                let c = i.clip;
                i.clip = [c[0].max(a.clip[0]), c[1].max(a.clip[1]), c[2].min(a.clip[2]), c[3].min(a.clip[3])];
                if i.fade == [0; 4] {
                    i.fade = a.fade;
                }
                i.params[1] = (bits & 0xF) as f32;
                i.params[3] *= a.opacity;
            }
            // Not `uv` and `border[0]`: where a letter's shape is kept depends on which was drawn first.
            i.uv = [0.0; 4];
            i.border[0] = 0.0;
            format!("{i:?}").hash(&mut h);
        }
        h.finish()
    }

    pub fn frames(&mut self, n: usize) {
        for _ in 0..n {
            // GitHub's Windows computers are slow, and what is read beside the window takes longer there than the time that is only played here.
            // Whether it could be written is not asked there, as some tests fill the disk on purpose.
            if self.in_step || cfg!(windows) {
                let done = self.rt.state.saver.settle(std::time::Duration::from_secs(60));
                assert!(done || !self.in_step);
            }
            self.rt.frame(1.0 / 60.0);
        }
        if self.calm { self.calms() }
        if self.in_step {
            self.seen.push(self.picture());
        }
    }

    /// Until no plugin has anything left to say, and what they said is on the screen.
    pub fn calms(&mut self) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let mut quiet = 0;
        while quiet < 2 {
            assert!(std::time::Instant::now() < end, "a plugin is still busy");
            if self.rt.state.plugs.busy() { quiet = 0; std::thread::sleep(std::time::Duration::from_millis(1)) } else { quiet += 1 }
            self.rt.invalidate();
            // Its time isn't that of the page, where what is held over a folder for a while opens it.
            self.rt.frame(0.0);
        }
    }

    pub fn click(&mut self, key: &str) {
        let at = |p: &Page| p.rt.find(key).unwrap_or_else(|| panic!("{key} is not on screen"));
        let (mut x, mut y) = at(self);
        // Below the edge of the window, so somebody scrolls there first.
        let high = self.rt.state.window.get().1;
        while y > high - 36.0 {
            self.rt.wheel_event(rune::WheelEvent::new(0.0, -90.0).precise(true).at(x, high / 2.0));
            self.frames(2);
            let was = std::mem::replace(&mut y, at(self).1);
            x = at(self).0;
            if y >= was { break }
        }
        self.rt.pointer_down(x, y);
        self.rt.pointer_up(x, y);
        self.frames(3);
    }

    pub fn wait(&mut self, seconds: f64) {
        self.frames((seconds * 60.0).ceil() as usize);
    }

    pub fn press(&mut self, key: Key, mods: Mods) -> &mut Self {
        self.rt.key(KeyEvent { key, mods });
        self.frames(1);
        self
    }

    pub fn key(&mut self, key: Key) -> &mut Self {
        self.press(key, Mods::NONE)
    }

    pub fn ctrl(&mut self, c: char) -> &mut Self {
        self.press(Key::Command(c), CTRL)
    }

    pub fn typed(&mut self, s: &str) -> &mut Self {
        for c in s.chars() {
            if c == '\n' { self.key(Key::Enter) } else { self.key(Key::Text(c.into())) };
        }
        self
    }

    pub fn commit(&mut self, s: &str) -> &mut Self {
        self.rt.ime(Ime::Commit(s.into()));
        self.frames(1);
        self
    }

    pub fn paste(&mut self, words: &str) -> &mut Self {
        self.rt.paste_content(ClipboardContent::new(words));
        self.frames(1);
        self
    }

    pub fn paste_html(&mut self, html: &str, plain: &str) -> &mut Self {
        self.rt.paste_content(ClipboardContent::new(plain).with_html(html));
        self.frames(1);
        self
    }

    /// The blocks under the title, one a line, as "kind|text".
    pub fn body(&self) -> Vec<String> {
        self.rt.state.doc.blocks().iter().skip(1).map(|b| format!("{}|{}", name(b.kind), b.edit.text)).collect()
    }

    pub fn caret(&self) -> (usize, usize) {
        let d = &self.rt.state.doc;
        let s = d.selection().expect("a caret");
        assert_eq!(s.anchor, s.head, "a caret, not a selection");
        (d.find(s.head.id).unwrap(), s.head.at)
    }

    pub fn selected(&self) -> Option<((usize, usize), (usize, usize))> {
        let d = &self.rt.state.doc;
        d.ordered(d.selection()?)
    }

    /// The window's own idea of who has the keyboard agrees with the note's.
    pub fn focus_agrees(&self) -> bool {
        { let on = self.rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key); on == self.rt.state.doc.focus().map(field_key) }
    }

    /// The window point just before byte `at` of block `i`.
    pub fn point(&self, i: usize, at: usize) -> (f32, f32) {
        let key = field_key(self.rt.state.doc.blocks()[i].id);
        let [x, y, w, h] = self.rt.text_line(&key, at).expect("a laid-out line").rect;
        let mid = y + h / 2.0;
        // Walk along the line until the hit test says this byte.
        let mut px = x;
        while px < x + w {
            if self.rt.text_offset_at(&key, px, mid) == Some(at) {
                return (px + 0.5, mid);
            }
            px += 1.0;
        }
        panic!("byte {at} of block {i} is not on its line");
    }
}

fn name(k: Kind) -> String {
    match k {
        Kind::Title => "title".into(),
        Kind::Text => "p".into(),
        Kind::Heading => "h2".into(),
        Kind::Subheading => "h3".into(),
        Kind::Bullet(l) => format!("ul{l}"),
        Kind::Number(l) => format!("ol{l}"),
        Kind::Todo { level, done, plan } => format!("{}{level}{}", if done { "done" } else { "todo" }, plan.write()),
        Kind::Quote => "quote".into(),
        Kind::Code => "code".into(),
        Kind::Dash => "dash".into(),
        Kind::Plug => "plug".into(),
        Kind::Rule => "rule".into(),
        Kind::Cell(c) => format!("{}{}/{}", if c.names() { "th" } else { "td" }, c.col, c.cols),
        Kind::File(_) => "file".into(),
        Kind::Inset(x) => x.app.info().key.into(),
        Kind::Picture(p) => format!("pic-{:?}", p.width).to_lowercase(),
    }
}

/// How long this thread has worked. A speed test that looks at the clock also measures what else the computer
/// is doing, and then fails on a busy one.
#[allow(dead_code)]
pub fn worked() -> std::time::Duration {
    let nanos = std::fs::read_to_string("/proc/thread-self/schedstat").ok()
        .and_then(|s| s.split(' ').next()?.parse().ok());
    match nanos {
        Some(n) => std::time::Duration::from_nanos(n),
        // Not on Linux.
        None => std::time::UNIX_EPOCH.elapsed().unwrap(),
    }
}
