//! How long the editor takes, on a small note and a very long one, with no window.
//!
//! `cargo run --profile perf --example measure` prints one line per measurement. A key is timed
//! from the key arriving to the frame it changes being ready for the graphics card: handling it,
//! the note, layout, text and paint, on this thread, by the wall clock. `--gpu` adds the time to
//! hand that frame to the card. Not in any number: the system's own delay before the app hears a
//! key and after it hands over a frame.
//!
//! `--library` measures 10,000 notes instead: opening, the list and searching.
//!
//! `--one-field` measures the way we did not choose: the same note in one Rune rich text field,
//! once with Rune's own spacing and once with a gap after each paragraph as the design has it.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
use rune::{Block as Line, Cx, El, Env, Key, KeyEvent, Mods, Runtime, ScrollSpec, TextEdit, Tx, col, el, text_input};
use sandstone::app::{App, spec};
use sandstone::doc::{Data, Kind};
use sandstone::store::{Sqlite, Store};
use sandstone::{sample, theme};

const SIZE: (f32, f32) = (1120.0, 820.0);
const FRAME: f64 = 1.0 / 60.0;
const KEYS: usize = 300;

fn say(note: &str, what: &str, mut ms: Vec<f64>) {
    ms.sort_by(f64::total_cmp);
    let at = |q: f64| ms[((ms.len() - 1) as f64 * q).round() as usize];
    println!("{note:<8} {what:<34} median {:>8.3} ms   95% {:>8.3} ms   worst {:>8.3} ms   n {}", at(0.5), at(0.95), at(1.0), ms.len());
}

fn timed(f: impl FnOnce()) -> f64 {
    let t = Instant::now();
    f();
    t.elapsed().as_secs_f64() * 1000.0
}

fn memory() -> f64 {
    let s = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
    s.split(' ').nth(1).and_then(|p| p.parse::<f64>().ok()).unwrap_or(0.0) * 4096.0 / 1e6
}

struct Card {
    gpu: Gpu,
    renderer: Renderer,
    out: Offscreen,
}

impl Card {
    fn new() -> Card {
        let gpu = Gpu::headless();
        let renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        let out = Offscreen::new(&gpu.device, SIZE.0 as u32 * 2, SIZE.1 as u32 * 2);
        Card { gpu, renderer, out }
    }

    fn draw<S>(&mut self, rt: &mut Runtime<S>) -> f64 {
        let t = Instant::now();
        self.renderer.upload_images(&self.gpu.device, &self.gpu.queue, &mut rt.images);
        self.renderer.prepare(&self.gpu.device, &self.gpu.queue, &mut rt.text.atlas, &rt.instances, (self.out.width, self.out.height));
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        self.renderer.draw(&mut encoder, &self.out.view, [0.0, 0.0, 0.0, 1.0]);
        self.renderer.submit(&self.gpu.queue, encoder);
        t.elapsed().as_secs_f64() * 1000.0
    }
}

fn runtime(app: App) -> Runtime<App> {
    rune::App::new(spec(sample::app)).init(move || app).headless_runtime(SIZE, Env { system_dark: false, scale: 2.0 })
}

fn press<S>(rt: &mut Runtime<S>, key: Key, mods: Mods) -> f64 {
    timed(|| {
        rt.key(KeyEvent { key, mods });
        rt.frame(FRAME);
    })
}

/// Waits out animations, saving and rows built ahead, so that they aren't counted in the next key.
fn rest<S>(rt: &mut Runtime<S>) {
    for _ in 0..60 {
        rt.frame(FRAME);
    }
}

fn typing<S: 'static>(note: &str, place: &str, rt: &mut Runtime<S>, card: &mut Option<Card>) {
    let letters = "the quick brown fox jumps over it ";
    let (mut keys, mut draws) = (Vec::new(), Vec::new());
    for c in letters.chars().cycle().take(KEYS) {
        keys.push(press(rt, Key::Text(c.into()), Mods::NONE));
        if let Some(card) = card {
            draws.push(card.draw(rt));
        }
        // The time between keys at about ten a second, which is where saving happens.
        for _ in 0..5 {
            rt.frame(FRAME);
        }
    }
    say(note, &format!("a letter, {place}"), keys);
    if card.is_some() {
        say(note, "  and to the graphics card", draws);
    }
}

fn ours(note: &str, blocks: Vec<Data>, card: &mut Option<Card>) {
    let path = std::env::temp_dir().join(format!("sandstone-measure-{note}-{}.db", std::process::id()));
    let mut all = vec![blocks];
    all.extend(sample::others());
    let (words, count) = (all[0].iter().map(|b| b.text.split_whitespace().count()).sum::<usize>(), all[0].len());
    sample::fill(&mut Sqlite::open(&path).unwrap(), all);
    println!("{note:<8} {words} words in {count} blocks, {:.1} MB on the disk", std::fs::metadata(&path).unwrap().len() as f64 / 1e6);

    let before = memory();
    let (mut read, mut first) = (Vec::new(), Vec::new());
    let mut kept = None;
    for _ in 0..12 {
        let mut app = None;
        read.push(timed(|| app = Some(App::at(&path))));
        let mut rt = runtime(app.unwrap());
        first.push(timed(|| { rt.frame(0.0); }));
        kept = Some(rt);
    }
    let both = read.iter().zip(&first).map(|(a, b)| a + b).collect();
    say(note, "open: read the note", read);
    say(note, "open: the first frame", first);
    say(note, "open: both", both);
    let mut rt = kept.unwrap();
    rest(&mut rt);
    println!("{note:<8} memory {:.0} MB, {:.0} MB before the first open", memory(), before);

    // From one note to another and back: the click, the read on the other thread, and the frame.
    let ids: Vec<u64> = rt.state.notes.iter().map(|h| h.id).collect();
    let mut switch = Vec::new();
    for _ in 0..20 {
        for id in [ids[1], ids[0]] {
            let (x, y) = rt.find(&format!("n{id:x}")).unwrap();
            let t = Instant::now();
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(FRAME);
            while rt.state.open.as_ref().map(|h| h.id) != Some(id) {
                std::thread::yield_now();
                rt.frame(FRAME);
            }
            if id == ids[0] {
                switch.push(t.elapsed().as_secs_f64() * 1000.0);
            }
            rest(&mut rt);
        }
    }
    say(note, "open: from the list", switch);

    for (place, i) in [("at the start", 1), ("in the middle", count / 2), ("at the end", count - 1)] {
        // The nearest paragraph, which is the longest thing there is to type in.
        let i = (i..count).chain((0..i).rev()).find(|i| rt.state.doc.blocks()[*i].kind == Kind::Text).unwrap();
        let b = &rt.state.doc.blocks()[i];
        let (id, at) = (b.id, b.edit.text.len() / 2);
        rt.state.doc.caret(id, at);
        rt.invalidate();
        rt.update(move |_, tx: &mut Tx| tx.scroll_into_view(sandstone::editor::row_key(id)));
        rest(&mut rt);
        let had = rt.state.doc.get(id).unwrap().edit.text.len();
        typing(note, place, &mut rt, card);
        assert_eq!(rt.state.doc.get(id).unwrap().edit.text.len(), had + KEYS, "every letter arrived");
        if place == "in the middle" {
            let (mut enter, mut join, mut undo) = (Vec::new(), Vec::new(), Vec::new());
            for _ in 0..40 {
                enter.push(press(&mut rt, Key::Enter, Mods::NONE));
                rest(&mut rt);
                join.push(press(&mut rt, Key::Backspace, Mods::NONE));
                rest(&mut rt);
                undo.push(press(&mut rt, Key::Command('z'), Mods { cmd: true, ctrl: true, ..Mods::NONE }));
                rest(&mut rt);
            }
            say(note, "Return in the middle", enter);
            say(note, "Backspace joining two blocks", join);
            say(note, "undo of that", undo);
        }
    }

    let ctrl = Mods { cmd: true, ctrl: true, ..Mods::NONE };
    let (mut end, mut home) = (Vec::new(), Vec::new());
    for _ in 0..10 {
        home.push(press(&mut rt, Key::Home, ctrl));
        rest(&mut rt);
        end.push(press(&mut rt, Key::End, ctrl));
        rest(&mut rt);
    }
    say(note, "Ctrl Home", home);
    say(note, "Ctrl End", end);
    press(&mut rt, Key::Home, ctrl);
    rest(&mut rt);
    let mut scroll = Vec::new();
    for _ in 0..600 {
        scroll.push(timed(|| {
            rt.wheel(800.0, 400.0, -120.0);
            rt.frame(FRAME);
        }));
    }
    say(note, "a frame of fast scrolling", scroll);
    let all = press(&mut rt, Key::Command('a'), ctrl);
    let bold = press(&mut rt, Key::Command('b'), ctrl);
    let gone = press(&mut rt, Key::Backspace, Mods::NONE);
    let back = press(&mut rt, Key::Command('z'), ctrl);
    println!("{note:<8} once each: select all {all:.1} ms, bold {bold:.1} ms, delete all {gone:.1} ms, undo {back:.1} ms");
    rt.state.close();
    drop(rt);
    for end in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(PathBuf::from(format!("{}{end}", path.display())));
    }
}

/// Many notes: opening the app, the list, and searching.
fn library(count: usize) {
    let name = "library";
    let path = std::env::temp_dir().join(format!("sandstone-measure-{name}-{}.db", std::process::id()));
    let blocks = sample::long(count * 150);
    let per = blocks.len() / count;
    let notes: Vec<Vec<Data>> = blocks[1..].chunks(per).take(count).map(|c| {
        let title = c[0].text.split(' ').take(4).collect::<Vec<_>>().join(" ");
        std::iter::once(Data::new(Kind::Title, &title)).chain(c.iter().cloned()).collect()
    }).collect();
    let mut store = Sqlite::open(&path).unwrap();
    sample::fill(&mut store, notes);
    println!("{name:<8} {count} notes, {:.1} MB on the disk", std::fs::metadata(&path).unwrap().len() as f64 / 1e6);
    let first = timed(|| while store.index().unwrap() {});
    println!("{name:<8} making them all ready to search, once, on the other thread: {first:.0} ms");
    let mut ask = |what: &str, q: &str| {
        let mut n = 0;
        let ms = (0..40).map(|_| timed(|| n = store.search(q, 30, &sandstone::private::Shown::all()).unwrap().1)).collect();
        say(name, &format!("search {what}, {n} found"), ms);
    };
    ask("one letter", "a");
    ask("one word", "lantern");
    ask("three words", "lantern copper mead");
    drop(store);

    let mut open = Vec::new();
    let mut kept = None;
    for _ in 0..12 {
        open.push(timed(|| {
            let mut rt = runtime(App::at(&path));
            rt.frame(0.0);
            kept = Some(rt);
        }));
    }
    say(name, "open at start", open);
    let mut rt = kept.unwrap();
    rest(&mut rt);
    println!("{name:<8} memory {:.0} MB", memory());
    let id = rt.state.doc.blocks()[2].id;
    rt.state.doc.caret(id, 5);
    rt.invalidate();
    rest(&mut rt);
    typing(name, "in one of them", &mut rt, &mut None);
    let mut scroll = Vec::new();
    for _ in 0..600 {
        scroll.push(timed(|| {
            rt.wheel(400.0, 400.0, -240.0);
            rt.frame(FRAME);
        }));
    }
    say(name, "a frame of scrolling the list", scroll);
    let ctrl = Mods { cmd: true, ctrl: true, ..Mods::NONE };
    let mut answers = Vec::new();
    for _ in 0..10 {
        press(&mut rt, Key::Command('k'), ctrl);
        rest(&mut rt);
        for c in "lantern".chars() {
            let t = Instant::now();
            press(&mut rt, Key::Text(c.to_string().into()), Mods::NONE);
            while rt.state.find.as_ref().is_some_and(|f| f.answered != f.seq) {
                std::thread::yield_now();
                rt.frame(FRAME);
            }
            answers.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        press(&mut rt, Key::Escape, Mods::NONE);
        rest(&mut rt);
    }
    say(name, "a letter in the search box to answers", answers);
    rt.state.close();
    drop(rt);
    for end in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(PathBuf::from(format!("{}{end}", path.display())));
    }
}

struct One {
    note: TextEdit,
    gaps: bool,
}

fn one_view(s: &One, _: &mut Cx<One>) -> El {
    let mut field = text_input(&s.note, theme::Theme::new(&sandstone::themes::all()[0], theme::Look::default()).body()).key("one").w_full()
        .on_edit(|s: &mut One| &mut s.note)
        .on_submit(|s: &mut One, _: &mut Tx| s.note.insert("\n"));
    if s.gaps {
        let mut at = 0;
        for line in s.note.text.split('\n') {
            field = field.line_widget(at, 21.0, el());
            at += line.len() + 1;
        }
    }
    col().w_full().h_full().child(
        col().key("page").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false })
            .child(col().w_full().px(220.0).py(24.0).child(field)))
}

fn one_field(note: &str, blocks: &[Data], gaps: bool) {
    let what = if gaps { "one field with gaps" } else { "one field" };
    let (mut text, mut marks, mut lines) = (String::new(), Vec::new(), Vec::new());
    for b in blocks {
        if !lines.is_empty() {
            text.push('\n');
        }
        let by = text.len();
        text.push_str(&b.text);
        marks.extend(b.marks.iter().map(|m| rune::MarkRange::new(m.start + by..m.end + by, m.mark.clone())));
        lines.push(match b.kind {
            Kind::Title => Line::Heading(1),
            Kind::Heading => Line::Heading(2),
            Kind::Subheading => Line::Heading(3),
            Kind::Bullet(l) | Kind::Todo { level: l, .. } => Line::Bullet(l),
            Kind::Number(l) => Line::Numbered(l),
            Kind::Quote => Line::Quote,
            Kind::Code => Line::Code,
            _ => Line::Paragraph,
        });
    }
    let mut edit = TextEdit::from_parts(text, marks, lines);
    edit.focus = edit.text.len() / 2;
    while !edit.text.is_char_boundary(edit.focus) {
        edit.focus += 1;
    }
    edit.anchor = edit.focus;
    edit.focused = true;
    let mut rt = Runtime::new(One { note: edit, gaps }, one_view, SIZE, Env { system_dark: false, scale: 2.0 });
    say(note, &format!("{what}, first frame"), vec![timed(|| { rt.frame(0.0); })]);
    for _ in 0..5 {
        rt.frame(FRAME);
    }
    let n = if gaps { 20 } else { 100 };
    let had = rt.state.note.text.len();
    let keys = (0..n).map(|_| press(&mut rt, Key::Text("x".into()), Mods::NONE)).collect();
    assert_eq!(rt.state.note.text.len(), had + n, "every letter arrived");
    say(note, &format!("{what}, a letter in the middle"), keys);
}

fn main() {
    let has = |a: &str| std::env::args().any(|x| x == a);
    let notes = [("small", sample::brief()), ("1000", sample::long(1000)), ("100000", sample::long(100_000))];
    if has("--one-field") {
        for (name, blocks) in &notes {
            one_field(name, blocks, false);
            one_field(name, blocks, true);
        }
        return;
    }
    if has("--library") {
        library(10_000);
        return;
    }
    let mut card = has("--gpu").then(Card::new);
    for (name, blocks) in notes {
        ours(name, blocks, &mut card);
        std::thread::sleep(Duration::from_millis(50));
    }
}
