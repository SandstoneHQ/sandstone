//! Rune repaints only what changed. This plays one session twice, the second time with every frame
//! painted from nothing, and compares what was on the screen after each step.

mod common;

use common::*;
use rune::Key;
use sandstone::{app::App, sample, store::Sqlite};

fn session() -> Vec<u64> {
    let mut db = Sqlite::in_memory().unwrap();
    // Old enough that no time of day is on the screen, except for what is edited here.
    sample::fill(&mut db, vec![sample::brief(), sample::others().remove(0), sample::long(3000)]);
    let mut p = Page::new(App::new(Box::new(db)));
    p.in_step = true;
    p.frames(3);
    p.click("first-folder");
    p.typed("Studio").key(Key::Enter);
    p.frames(3);
    p.click("folder-menu");
    p.click("m-inside");
    p.typed("Tower").key(Key::Enter);
    p.frames(3);
    // The step that Rune's own check stops at.
    p.click("side-all");
    p.click("crumb");
    p.typed("tower").key(Key::Enter);
    p.frames(3);
    p.click("more");
    p.click("m-trash");
    p.frames(3);
    p.click("undo");
    p.frames(3);
    p.click("n3");
    p.frames(3);
    for _ in 0..12 {
        p.rt.wheel(800.0, 400.0, -90.0);
        p.frames(2);
    }
    let b = &p.rt.state.doc.blocks()[1];
    let id = b.id;
    p.rt.state.doc.caret(id, 4);
    p.rt.invalidate();
    p.frames(2);
    p.typed("some words\nand /he").key(Key::Enter);
    p.press(Key::Home, SHIFT);
    p.frames(2);
    p.ctrl('b').ctrl('z');
    p.ctrl('k');
    p.key(Key::Escape);
    p.key(Key::Right).ctrl('k');
    // An answer can come a frame sooner or later, so only the last picture counts.
    let before = p.seen.len();
    p.typed("lantern").frames(3);
    p.seen.truncate(before);
    p.frames(1);
    p.key(Key::Down).key(Key::Escape);
    p.frames(20);
    p.ctrl('\\');
    p.frames(20);
    p.seen
}

/// Runs in a process of its own, because Rune reads the setting once.
#[test]
fn child_session() {
    let Some(out) = std::env::var_os("SANDSTONE_PICTURES") else { return };
    let seen: Vec<String> = session().iter().map(|n| format!("{n:x}")).collect();
    std::fs::write(out, seen.join("\n")).unwrap();
}

#[test]
fn a_partial_repaint_draws_what_a_full_one_does() {
    let run = |reuse: &str| {
        let out = std::env::temp_dir().join(format!("sandstone-pictures-{reuse}-{}", std::process::id()));
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["child_session", "--exact"]).env("SANDSTONE_PICTURES", &out).env("RUNE_PAINT_KEEP", reuse).spawn().unwrap();
        (child, out)
    };
    // At the same time, and not while a minute ends, so that the time of day on the screen is the same.
    let left = 60 - std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() % 60;
    if left < 8 {
        std::thread::sleep(std::time::Duration::from_secs(left + 1));
    }
    let pictures = [run("1"), run("0")].map(|(mut child, out)| {
        assert!(child.wait().unwrap().success());
        let s = std::fs::read_to_string(&out).unwrap();
        std::fs::remove_file(out).unwrap();
        s.lines().map(str::to_owned).collect::<Vec<_>>()
    });
    let [part, full] = pictures;
    assert!(part.len() > 60 && part.len() == full.len(), "{} and {} steps", part.len(), full.len());
    let mut different: Vec<&String> = full.iter().collect();
    different.sort();
    different.dedup();
    assert!(different.len() > 30, "the session shows many different pictures, not {}", different.len());
    let wrong: Vec<usize> = (0..part.len()).filter(|&i| part[i] != full[i]).collect();
    assert!(wrong.is_empty(), "steps {wrong:?} of {} were drawn differently", part.len());
}
