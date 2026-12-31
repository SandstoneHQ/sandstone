//! The edges of the sidebar and the list.

mod common;

use common::*;
use sandstone::app::App;
use sandstone::sample;

fn drag(p: &mut Page, key: &str, by: f32) {
    let (x, y) = p.rt.find(key).unwrap();
    p.rt.pointer_down(x, y);
    for i in 1..=6 {
        p.rt.pointer_move(x + by * i as f32 / 6.0, y);
        p.frames(1);
    }
    p.rt.pointer_up(x + by, y);
    p.frames(2);
}

fn widths(p: &Page) -> [f32; 2] {
    let w = |k: &str| p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(k)).unwrap().rect[2];
    [w("side"), w("list")]
}

#[test]
fn they_follow_the_mouse() {
    let mut p = Page::new(sample::app());
    p.frames(2);
    assert_eq!(widths(&p), [228.0, 304.0]);
    drag(&mut p, "edge-side", 40.0);
    drag(&mut p, "edge-list", 30.0);
    assert_eq!(widths(&p), [268.0, 334.0]);
    drag(&mut p, "edge-side", -400.0);
    drag(&mut p, "edge-list", -400.0);
    assert_eq!(widths(&p), [190.0, 230.0], "never too narrow to read");
    assert_eq!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)), true);
}

#[test]
fn a_double_click_gives_the_usual_width() {
    let mut p = Page::new(sample::app());
    p.frames(2);
    drag(&mut p, "edge-list", 60.0);
    p.wait(1.0);
    let (x, y) = p.rt.find("edge-list").unwrap();
    for _ in 0..2 {
        p.rt.pointer_down(x, y);
        p.rt.pointer_up(x, y);
        p.frames(2);
    }
    assert_eq!(widths(&p), [228.0, 304.0]);
}

#[test]
fn a_small_window_only_borrows_the_room() {
    let mut p = Page::new(sample::app());
    p.rt.state.widths = sandstone::edges::Widths { side: 340.0, list: 460.0 };
    p.rt.set_viewport((1000.0, 700.0), 1.0);
    p.frames(3);
    assert_eq!(widths(&p), [340.0, 324.0]);
    p.rt.set_viewport((1500.0, 700.0), 1.0);
    p.frames(3);
    assert_eq!(widths(&p), [340.0, 460.0]);
}

/// What a Mac draws over the window, with room of 4 around it.
const BUTTONS: [f32; 4] = [16.0, 21.0, 84.0, 43.0];

fn on_a_mac(rt: &mut rune::Runtime<App>) {
    rt.set_chrome_insets(rune::ChromeInsets::new(80.0, 0.0, 48.0));
    rt.frame(1.0);
    rt.frame(1.0);
}

/// Everything somebody can read or press that is under the buttons.
fn under_the_buttons(rt: &rune::Runtime<App>) -> Vec<String> {
    let [x0, y0, x1, y1] = BUTTONS;
    rt.elements().into_iter().filter(|e| e.text.is_some() || matches!(e.role, "icon" | "button" | "textbox")).filter(|e| {
        let [x, y, w, h] = e.visible;
        e.opacity > 0.01 && w > 0.0 && h > 0.0 && x < x1 && x + w > x0 && y < y1 && y + h > y0
    }).map(|e| e.path).collect()
}

#[test]
fn nothing_is_under_the_buttons_of_a_mac() {
    let mut bad = Vec::new();
    std::thread::scope(|all| {
        let parts: Vec<_> = sample::SCENES.chunks(sample::SCENES.len().div_ceil(8)).map(|part| all.spawn(move || {
            let mut bad = Vec::new();
            for (name, scene) in part {
                // A phone has no such buttons.
                if name.contains("phone") { continue }
                let mut app = sample::app();
                scene(&mut app);
                let mut rt = sized(app, (1120.0, 820.0));
                rt.set_chrome_insets(rune::ChromeInsets::new(80.0, 0.0, 48.0));
                for (n, (size, hide)) in [((1120.0, 820.0), 0), ((1120.0, 820.0), 1), ((1120.0, 820.0), 2), ((760.0, 700.0), 0), ((640.0, 440.0), 2)].into_iter().enumerate() {
                    rt.state.hide = hide;
                    rt.set_viewport(size, 1.0);
                    rt.invalidate();
                    for i in 1..12 { rt.frame((n * 20 + i) as f64 / 10.0); }
                    let under = under_the_buttons(&rt);
                    if !under.is_empty() { bad.push(format!("{name} {size:?} hide {hide}: {under:?}")) }
                }
            }
            bad
        })).collect();
        for p in parts { bad.extend(p.join().unwrap()) }
    });
    assert!(bad.is_empty(), "{} with something under the buttons:\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn what_is_beside_the_buttons_of_a_mac_still_works() {
    let mut p = Page::new(sample::app());
    // On a Mac the window of a test has them from the start.
    p.rt.set_chrome_insets(rune::ChromeInsets::default());
    p.rt.invalidate();
    p.frames(30);
    let search = |p: &Page| p.rt.find("search").unwrap().1;
    let before = search(&p);
    on_a_mac(&mut p.rt);
    assert!(search(&p) > before + 30.0, "the search is below the buttons");
    p.click("search");
    p.frames(3);
    assert!(p.rt.state.find.is_some(), "the search opens, and the window doesn't move");
    p.key(rune::Key::Escape);
    p.frames(3);
    p.rt.state.hide = 2;
    p.rt.invalidate();
    p.frames(3);
    p.click("panel");
    p.frames(3);
    assert_ne!(p.rt.state.hide, 2, "the button beside them is pressed");
    // In full screen a Mac takes them away, and the room with them.
    p.rt.state.hide = 0;
    p.rt.set_chrome_insets(rune::ChromeInsets::default());
    p.rt.invalidate();
    p.frames(30);
    assert_eq!(search(&p), before);
}
