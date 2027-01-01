//! Archie on the first page.

mod common;

use common::*;
use rune::{Key, Mods};
use sandstone::sample;

fn first(size: (f32, f32)) -> Page {
    let mut app = sample::app();
    sample::SCENES.iter().find(|x| x.0 == "light-first-sync").expect("the scene").1(&mut app);
    let mut p = Page::new(sample::app());
    p.rt = sized(app, size);
    p.wait(1.0);
    p
}

/// Where his left eye looks, and how far his mouth is open.
fn face(p: &Page) -> ([f32; 2], f32) { p.rt.state.archie.face() }

fn point_at(p: &mut Page, key: &str) {
    let (x, y) = p.rt.find(key).expect("it is there");
    p.rt.pointer_move(x, y);
}

#[test]
fn he_looks_where_the_pointer_is() {
    let mut p = first((1180.0, 760.0));
    assert!(face(&p).0[0] < -5.0, "without a pointer he looks at the words: {:?}", face(&p));
    let (x, y) = p.rt.find("archie").unwrap();
    for (to, good) in [((x + 300.0, y), 0), ((x, y - 300.0), 1), ((x - 400.0, y), 2), ((x, y + 300.0), 3)] {
        p.rt.pointer_move(to.0, to.1);
        p.wait(0.6);
        let l = face(&p).0;
        assert!([l[0] > 4.0, l[1] < -4.0, l[0] < -4.0, l[1] > 4.0][good], "{good}: {l:?}");
        assert!(l[0].hypot(l[1]) < 9.1, "the eye stays in its white: {l:?}");
    }
    // Over a button too.
    point_at(&mut p, "first-new");
    p.wait(0.6);
    assert!(face(&p).0[0] < -4.0);
}

#[test]
fn he_opens_his_mouth_for_notes_and_the_window_doesnt_wait() {
    let mut p = first((1180.0, 760.0));
    assert_eq!(face(&p).1, 0.0);
    point_at(&mut p, "first-bring");
    p.wait(0.6);
    assert_eq!(face(&p).1, 1.0);
    point_at(&mut p, "first-new");
    p.wait(0.6);
    assert_eq!(face(&p).1, 0.0, "nothing to eat any more");
    p.click("first-bring");
    assert!(p.rt.state.over.is_some(), "the window is open at once");
    p.wait(1.5);
    assert_eq!(face(&p).1, 0.0, "behind a window he waits with his mouth shut");
    p.press(Key::Escape, Mods::NONE);
    p.wait(1.0);
    p.click("first-new");
    assert!(p.rt.state.open.is_some() && p.rt.find("archie").is_none(), "with a note he is gone");
}

#[test]
fn he_rests_when_nobody_moves() {
    let mut p = first((1180.0, 760.0));
    p.wait(1.0);
    let wake = p.rt.next_wake().expect("he blinks later").as_secs_f64();
    assert!(wake > 1.0, "between two blinks nothing is drawn: {wake}");
}

#[test]
fn he_only_stands_where_he_fits() {
    for (size, there) in [((1180.0, 760.0), true), ((800.0, 560.0), true), ((700.0, 620.0), true), ((720.0, 480.0), true), ((690.0, 480.0), false), ((900.0, 200.0), false)] {
        let p = first(size);
        assert_eq!(p.rt.find("archie").is_some(), there, "{size:?}");
        assert!(p.rt.find("first-new").is_some() && p.rt.find("first-sign-in").is_some());
    }
}
