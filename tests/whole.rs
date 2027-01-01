//! Nothing is cut off at an edge, on any screen the app has, at the widths phones and windows have.

mod common;

use common::{Page, sized};
use rune::{Color, ElementInfo, Key};
use sandstone::app::App;
use sandstone::sample;

/// What is drawn: words, icons, and what can be pressed.
fn seen(e: &ElementInfo) -> bool {
    e.role != "mark" && e.opacity > 0.05 && e.layer_opacity > 0.05 && !e.exiting && !e.moving && e.rect[2] > 0.5 && e.rect[3] > 0.5
        && (e.text.as_ref().is_some_and(|t| !t.trim().is_empty()) || matches!(e.role, "icon" | "image" | "button" | "checkbox" | "switch" | "radio" | "textbox" | "menuitem" | "link" | "tab" | "option"))
        // Scenes put these beside a line that is further down than a low screen shows.
        && !["root/hand", "root/heard-box", "root/slash", "root/link-bar"].iter().any(|p| e.path.starts_with(p) && (e.rect[1] > 400.0))
}

/// The page of a canvas. What floats over it isn't in it.
const STAGE: &str = "page:stage ";

fn floats(e: &ElementInfo) -> bool {
    ["plug-tools", "plug-over", "plug-panel"].iter().any(|k| e.path.contains(k))
}

/// Something around it moves that way, or is a drawing that ends at its frame, like the board of the canvas.
/// What lies behind an open window counts as out of reach, but the window itself is looked at like everything else.
fn may_go_on(all: &[ElementInfo], e: &ElementInfo, way: usize) -> bool {
    let (mut at, mut within) = (Some(e), false);
    while let Some(x) = at {
        // All behind a window or a menu is asleep, which says nothing about what is in it.
        if x.scroll_axes[way] || (x.inert && !within) || x.path.contains("picture") || (x.path.contains(STAGE) && !floats(x)) { return true }
        within |= matches!(x.role, "dialog" | "menu");
        at = x.parent.and_then(|p| all.get(p));
    }
    false
}

/// What a phone keeps for itself: the time and the battery at the top, its own bar at the bottom, and the camera at a side when it lies down.
fn kept(size: (f32, f32)) -> [f32; 4] {
    if size.0 > size.1 && size.1 < 500.0 { [0.0, 44.0, 21.0, 59.0] } else if size.0 < 640.0 { [54.0, 0.0, 34.0, 0.0] } else { [32.0, 0.0, 20.0, 0.0] }
}

/// What can be seen of something in the room the phone keeps. What moves may go on under the bar at the bottom.
fn under(all: &[ElementInfo], e: &ElementInfo, size: (f32, f32), kept: [f32; 4]) -> bool {
    let v = e.visible;
    let there = v[2] > 0.5 && v[3] > 0.5;
    let low = v[1] + v[3] > size.1 - kept[2] + 0.5 && !may_go_on(all, e, 1);
    let side = (v[0] < kept[3] - 0.5 || v[0] + v[2] > size.0 - kept[1] + 0.5) && !may_go_on(all, e, 0);
    there && (v[1] < kept[0] - 0.5 || low || side)
}

/// A field of one line moves its words along under the caret.
fn moves(e: &ElementInfo) -> bool {
    e.role == "textbox" && !e.wrap
}

/// What isn't there as a whole, with where it is and what can be seen of it. A line of 1 around a frame lies on what is in it.
fn cut(rt: &rune::Runtime<App>, size: (f32, f32), kept: [f32; 4]) -> Vec<String> {
    let all = rt.elements();
    // The six digits are drawn in boxes, over a field that is wider than all of them so that it never moves.
    all.iter().filter(|e| seen(e) && !e.path.ends_with("account-field")).filter_map(|e| {
        let (r, v) = (e.rect, e.visible);
        let there = v[2] > 0.0 && v[3] > 0.0;
        let out = |i: usize, end: f32| (r[i] < -0.5 || r[i] + r[i + 2] > end + 0.5 || (there && (v[i] > r[i] + 2.6 || v[i] + v[i + 2] < r[i] + r[i + 2] - 2.6))) && !may_go_on(&all, e, i);
        let words = e.text_size.is_some_and(|[w, _]| !e.wrap && !e.truncate && !moves(e) && w > r[2] + 1.0) && !may_go_on(&all, e, 0);
        let why = if out(0, size.0) { "sides" } else if out(1, size.1) { "ends" } else if words { "words" } else if under(&all, e, size, kept) { "under" } else { return None };
        let name: String = e.text.as_deref().or(e.label.as_deref()).unwrap_or("").chars().take(24).collect();
        Some(format!("{why} {} {} {name:?} at {:.0?}, seen {:.0?}", e.path, e.role, r, v))
    }).collect()
}

/// Words that go on past the box they are in, though nothing hides them: past the edge of their card, or over what is beside them.
/// What floats, like a menu, isn't in the box of what it belongs to. The sign of a table is in the margin beside it, and a
/// link in the middle of words goes on in the next line.
fn spill(rt: &rune::Runtime<App>) -> Vec<String> {
    let all = rt.elements();
    all.iter().filter(|e| seen(e) && (e.text.is_some() || e.role == "icon") && e.role != "link" && !["account-field", "table-menu/#0"].iter().any(|x| e.path.ends_with(x)) && !may_go_on(&all, e, 0)).filter_map(|e| {
        let end = e.rect[0] + e.rect[2].max(e.text_size.map_or(0.0, |s| if e.wrap || e.truncate || moves(e) { 0.0 } else { s[0] }));
        let mut at = e.parent;
        for _ in 0..4 {
            let x = all.get(at?)?;
            if x.rect[2] > 1.0 && end > x.rect[0] + x.rect[2] + 1.0 {
                let name: String = e.text.as_deref().or(e.label.as_deref()).unwrap_or("").chars().take(30).collect();
                return Some(format!("spills {} {} {name:?} at {:.0?}, in {} {:.0?}", e.path, e.role, e.rect, x.path, x.rect));
            }
            at = x.parent;
        }
        None
    }).collect()
}

/// All of our own code but the notes of the sample.
fn ours() -> &'static str {
    static ALL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    fn read(dir: &std::path::Path, to: &mut String) {
        for f in std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()) {
            if f.is_dir() { read(&f, to) } else if f.extension().is_some_and(|x| x == "rs") && !f.ends_with("sample.rs") { to.push_str(&std::fs::read_to_string(&f).unwrap()) }
        }
    }
    ALL.get_or_init(|| {
        let mut all = String::new();
        let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for d in ["src", "kit/examples"] { read(&here.join(d), &mut all) }
        all.replace("\\u{2019}", "\u{2019}")
    })
}

type Look = (String, [u32; 3], bool);

/// How wide words are as a whole. Of shortened ones the app only knows how wide the short ones are.
fn wide(words: &str, look: &rune::ResolvedTextStyle) -> f32 {
    thread_local! {
        static KNOWN: std::cell::RefCell<std::collections::HashMap<Look, f32>> = std::cell::RefCell::default();
    }
    struct One(String, rune::TextStyle);
    let mono = look.family.as_ref().is_some_and(|f| f.contains("Mono"));
    let key = (words.to_owned(), [look.size, look.weight, look.tracking].map(f32::to_bits), mono);
    if let Some(w) = KNOWN.with_borrow(|k| k.get(&key).copied()) { return w }
    let font = rune::TextStyle::new(look.size, look.weight).tracking(look.tracking);
    let one = One(words.to_owned(), if mono { font.mono() } else { font });
    let spec = rune::AppSpec {
        fonts: sandstone::FONTS,
        families: sandstone::app::spec(sample::app).families,
        ..rune::AppSpec::new("Words", (4000.0, 100.0), || One(String::new(), rune::TextStyle::new(14.0, 400.0)), |s: &One, _| rune::row().child(rune::text(s.0.clone()).font(s.1)))
    };
    let mut rt = rune::App::new(spec).init(move || one).headless_runtime((4000.0, 100.0), rune::Env { system_dark: false, scale: 1.0 });
    rt.frame(0.0);
    let w = rt.elements().iter().find_map(|e| e.text_size).map_or(0.0, |s| s[0]);
    KNOWN.with_borrow_mut(|k| k.insert(key, w));
    w
}

/// Words of ours that end in three dots because their place is too narrow. Only what people wrote may do that, and what is in the
/// small pictures of apps and dashboards, which nobody can press. The command to copy is one long line, and a dashboard is called
/// what somebody called it.
fn shortened(rt: &rune::Runtime<App>) -> Vec<String> {
    static SAMPLE: &str = include_str!("../src/sample.rs");
    let all = rt.elements();
    let picture = |e: &ElementInfo| {
        // Behind an open menu the sidebar is asleep, but still there to be read.
        if e.path.starts_with("root/side") { return false }
        let (mut at, mut within) = (Some(e), false);
        while let Some(x) = at {
            // All behind a window or a menu is asleep, which says nothing about what is in it.
            if x.inert && !within { return true }
            within |= matches!(x.role, "dialog" | "menu");
            at = x.parent.and_then(|i| all.get(i));
        }
        false
    };
    all.iter().filter(|e| seen(e) && !picture(e) && e.truncate).filter_map(|e| {
        let (words, look) = (e.text.as_deref()?, e.text_style.as_ref()?);
        (words.contains(' ') && !SAMPLE.contains(words) && ours().contains(&format!("\"{words}\"")) && !e.path.contains("dash-head") && !words.starts_with("curl ") && {
            // Some may take two lines, which are never filled to the end.
            let lines = (e.text_size.map_or(1.0, |s| s[1]) / look.line_height).round().max(1.0);
            wide(words, look) > if lines > 1.0 { e.rect[2] * lines * 0.92 } else { e.rect[2] + 0.05 }
        }).then(|| format!("ends in dots {} {words:?} at {:.0?}, needs {:.2}", e.path, e.rect, wide(words, look)))
    }).collect()
}

const PRESSED: &[&str] = &["button", "checkbox", "switch", "radio", "textbox", "menuitem", "link", "tab", "option", "slider", "combobox"];

/// What somebody who can't see the screen would only hear as "button". The name of a field for a secret is kept back by Rune.
fn nameless(rt: &rune::Runtime<App>) -> Vec<String> {
    let all = rt.elements();
    all.iter().filter(|e| PRESSED.contains(&e.role) && !e.path.ends_with("dash-secret") && !e.inert && !e.exiting && e.rect[2] > 0.5 && e.accessible_name.as_ref().is_none_or(|n| n.trim().is_empty()))
        .map(|e| format!("has no name {} {} at {:.0?}", e.path, e.role, e.rect)).collect()
}

fn in_words(e: &ElementInfo) -> bool {
    let key = e.path.rsplit('/').next().unwrap_or("");
    let line = matches!(e.role, "textbox" | "checkbox") && key.len() > 6 && key[1..].chars().all(|c| c.is_ascii_hexdigit());
    line || (e.path.contains(STAGE) && !floats(e))
}

/// What a finger can't hit well: less than 32 points in a direction. The lines of a note and their boxes are as tall as the words are,
/// and what is on a canvas is as large as it was made.
fn small(rt: &rune::Runtime<App>) -> Vec<String> {
    let all = rt.elements();
    all.iter().filter(|e| PRESSED.contains(&e.role) && e.role != "link" && !in_words(e) && !e.inert && !e.disabled && !e.exiting && e.rect[2] > 0.5 && (e.target[2] < 31.5 || e.target[3] < 31.5))
        .map(|e| format!("is small {} {} at {:.0?}, target {:.0?}", e.path, e.role, e.rect, e.target)).collect()
}

fn sweep(sizes: &[(f32, f32)], phone: bool, system: bool, long: bool) -> Vec<String> {
    let mut bad = Vec::new();
    std::thread::scope(|all| {
        let parts: Vec<_> = (0..8).map(|n| all.spawn(move || {
            let mut bad = Vec::new();
            sample::LONG.set(long);
            for (name, scene) in sample::SCENES.iter().skip(n).step_by(8).filter(|s| !s.0.starts_with("dark-")) {
                let mut app = sample::app();
                scene(&mut app);
                let mut rt = sized(app, sizes[0]);
                for (n, size) in sizes.iter().enumerate() {
                    if n > 0 { rt.set_viewport(*size, 1.0) }
                    let kept = if system { kept(*size) } else { [0.0; 4] };
                    rt.set_safe_area(kept);
                    for i in 1..12 {
                        rt.frame((n * 20 + i) as f64 / 10.0);
                        // A plugin draws on a thread of its own.
                        for _ in 0..2000 {
                            if !rt.state.plugs.busy() { break }
                            std::thread::sleep(std::time::Duration::from_millis(1));
                            rt.invalidate();
                            rt.frame((n * 20 + i) as f64 / 10.0);
                        }
                    }
                    assert_eq!(rt.state.phone.get(), phone, "{size:?}");
                    bad.extend(cut(&rt, *size, kept).into_iter().chain(spill(&rt)).chain(nameless(&rt)).chain(if phone { small(&rt) } else { Vec::new() }).chain(if long { Vec::new() } else { shortened(&rt) }).map(|c| format!("{name} {:.0}: {c}", size.0)));
                }
            }
            bad
        })).collect();
        for p in parts { bad.extend(p.join().unwrap()) }
    });
    bad
}

/// Everything that can be pressed, and has another cursor than a hand while the mouse is over it.
#[test]
fn a_hand_over_what_can_be_pressed() {
    use rune::Cursor;
    let mut bad = std::collections::BTreeMap::new();
    std::thread::scope(|all| {
        let parts: Vec<_> = (0..8).map(|n| all.spawn(move || {
            let mut bad = Vec::new();
            for (name, scene) in sample::SCENES.iter().skip(n).step_by(8).filter(|s| !s.0.starts_with("dark-")) {
                let mut app = sample::app();
                scene(&mut app);
                let mut rt = sized(app, (1120.0, 820.0));
                for i in 1..12 {
                    rt.frame(i as f64 / 10.0);
                    for _ in 0..2000 {
                        if !rt.state.plugs.busy() { break }
                        std::thread::sleep(std::time::Duration::from_millis(1));
                        rt.invalidate();
                        rt.frame(i as f64 / 10.0);
                    }
                }
                let all = rt.elements();
                for e in all.iter().filter(|e| matches!(e.role, "button" | "checkbox" | "switch" | "radio" | "menuitem" | "link" | "tab" | "option" | "treeitem") && !e.inert && !e.disabled && !e.exiting && e.visible[2] > 4.0 && e.visible[3] > 4.0) {
                    // Near its left end, where nothing else lies on it.
                    let v = e.visible;
                    // An open comment lies on what is under it.
                    let on = |r: [f32; 4]| v[0] + 9.0 > r[0] && v[0] < r[0] + r[2] && v[1] + v[3] > r[1] && v[1] < r[1] + r[3];
                    if !e.path.contains("/remark") && all.iter().any(|x| x.key.as_deref() == Some("remark") && on(x.rect)) { continue }
                    rt.pointer_move(v[0] + (v[2] / 2.0).min(9.0), v[1] + v[3] / 2.0);
                    if rt.cursor() != Cursor::Pointer {
                        // The words of a note find out what is under the mouse, and are drawn again.
                        rt.pointer_move(v[0] + (v[2] / 2.0).min(9.0) + 1.0, v[1] + v[3] / 2.0);
                        rt.frame(1.2);
                        rt.frame(1.3);
                    }
                    // What was still on its way there, like numbers that came, has pushed it on.
                    for i in 0..3 {
                        if rt.cursor() != Cursor::Default { break }
                        std::thread::sleep(std::time::Duration::from_millis(5 * i));
                        for _ in 0..3 { rt.invalidate(); rt.frame(1.3); }
                        let Some(v) = rt.elements().into_iter().find(|x| x.path == e.path).map(|x| x.visible) else { break };
                        rt.pointer_move(v[0] + (v[2] / 2.0).min(9.0), v[1] + v[3] / 2.0);
                    }
                    let (c, key) = (rt.cursor(), e.path.rsplit('/').next().unwrap_or(""));
                    // A line of a note is taken by its handle. Somebody writes in a cell of a table and under the last line,
                    // and pulls an arrow over a canvas.
                    let own = c == Cursor::Grab && key.starts_with("move") || c == Cursor::Text && ["cell", "tail", "move"].iter().any(|k| key.starts_with(k)) || c == Cursor::Crosshair && name.ends_with("canvas-link");
                    // A press on a link to the web puts the caret there while a note is written, and only one to a note opens it, see
                    // tests/links.rs.
                    let own = own || e.role == "link" && e.path.contains("/main/page/") && e.path.contains("/note");
                    // A name that is being written lies on what has that name.
                    let own = own || c == Cursor::Text && e.path.contains(STAGE);
                    if c != Cursor::Pointer && !own { bad.push((format!("{c:?} over {} {:?}", e.role, e.path.split('/').map(|p| p.trim_end_matches(|c: char| c.is_ascii_hexdigit())).collect::<Vec<_>>().join("/")), format!("{name}: {:?} {}", e.accessible_name, e.path))) }
                }
            }
            bad
        })).collect();
        for p in parts { bad.extend(p.join().unwrap()) }
    });
    assert!(bad.is_empty(), "{} kinds:\n{}", bad.len(), bad.iter().map(|(k, v)| format!("{k}   {v}")).collect::<Vec<_>>().join("\n"));
}

/// What looks like one thing to press is pressed anywhere on it: a box with a button in it that is as good as all of the box,
/// and what changes its colour under the mouse. Somebody pressed the words of a box whose picture alone was a button.
#[test]
fn a_press_anywhere_on_what_lights_up() {
    use rune::Cursor;
    let mut bad = std::collections::BTreeMap::new();
    std::thread::scope(|all| {
        let parts: Vec<_> = (0..8).map(|n| all.spawn(move || {
            let mut bad = Vec::new();
            // The window of the themes shows the one under the mouse, so everything in its picture changes.
            for (name, scene) in sample::SCENES.iter().skip(n).step_by(8).filter(|s| !s.0.starts_with("dark-") && s.0 != "light-themes") {
                let mut app = sample::app();
                scene(&mut app);
                let mut rt = sized(app, (1120.0, 820.0));
                for i in 1..12 {
                    rt.frame(i as f64 / 10.0);
                    for _ in 0..2000 {
                        if !rt.state.plugs.busy() { break }
                        std::thread::sleep(std::time::Duration::from_millis(1));
                        rt.invalidate();
                        rt.frame(i as f64 / 10.0);
                    }
                }
                rt.pointer_move(-10.0, -10.0);
                rt.frame(1.3);
                rt.frame(1.6);
                let rest = rt.elements();
                let look = |e: &ElementInfo| { let of = |c: Color| [c.r, c.g, c.b, c.a].map(|x| (x * 255.0).round() as i32); (of(e.fill), e.border_color.map(of)) };
                let was: std::collections::HashMap<String, _> = rest.iter().map(|e| (e.path.clone(), look(e))).collect();
                let mut clock = 1.6;
                for e in rest.iter().filter(|e| !e.inert && !e.disabled && !e.exiting && e.text.as_ref().is_some_and(|t| !t.trim().is_empty()) && e.visible[2] > 1.0 && e.visible[3] > 1.0) {
                    let v = e.visible;
                    rt.pointer_move(v[0] + v[2] / 2.0, v[1] + v[3] / 2.0);
                    if rt.cursor() != Cursor::Default { continue }
                    clock += 0.3;
                    rt.frame(clock);
                    clock += 0.3;
                    rt.frame(clock);
                    if rt.cursor() != Cursor::Default { continue }
                    // Something around these words has another look now.
                    let now = rt.elements();
                    let mut at = now.iter().find(|x| x.path == e.path);
                    while let Some(x) = at {
                        if was.get(&x.path).is_some_and(|w| *w != look(x)) {
                            bad.push((format!("{}", x.path.split('/').map(|p| p.trim_end_matches(|c: char| c.is_ascii_hexdigit())).collect::<Vec<_>>().join("/")), format!("{name}: {:?} {:?}", e.text, e.rect)));
                            break;
                        }
                        at = x.parent.and_then(|p| now.get(p));
                    }
                }
            }
            bad
        })).collect();
        for p in parts { bad.extend(p.join().unwrap()) }
    });
    assert!(bad.is_empty(), "{} kinds:\n{}", bad.len(), bad.iter().map(|(k, v)| format!("{k}   {v}")).collect::<Vec<_>>().join("\n"));
}

#[test]
fn on_a_phone() {
    let bad = sweep(&[(320.0, 568.0), (360.0, 760.0), (412.0, 915.0)], true, false, false);
    assert!(bad.is_empty(), "{} cut off:\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn in_a_window() {
    let bad = sweep(&[(640.0, 440.0), (760.0, 700.0), (1120.0, 820.0)], false, false, false);
    assert!(bad.is_empty(), "{} cut off:\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn beside_the_time_and_the_camera_of_a_phone() {
    let bad = sweep(&[(360.0, 760.0), (440.0, 956.0), (844.0, 390.0)], true, true, false);
    assert!(bad.is_empty(), "{} cut off:\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn beside_the_time_on_a_tablet() {
    let bad = sweep(&[(820.0, 1180.0), (1180.0, 820.0)], false, true, false);
    assert!(bad.is_empty(), "{} cut off:\n{}", bad.len(), bad.join("\n"));
}

/// The new note of somebody with a phone, or with a window as small as it goes.
fn new_note(size: (f32, f32)) -> Page {
    let mut p = Page::new(sample::app());
    p.rt = sized(sample::app(), size);
    p.rt.update(|s, tx| s.new_note(tx));
    p.wait(0.6);
    p.typed("testing").key(Key::Enter);
    p.wait(0.4);
    p
}

fn whole(p: &mut Page, size: (f32, f32), what: &str) {
    p.wait(0.4);
    let bad = cut(&p.rt, size, [0.0; 4]);
    assert!(bad.is_empty(), "{what} at {size:?}:\n{}", bad.join("\n"));
}

#[test]
fn a_new_line_and_what_opens_on_it() {
    for size in [(320.0, 568.0), (412.0, 915.0), (640.0, 440.0), (760.0, 500.0), (1120.0, 820.0)] {
        let mut p = new_note(size);
        let phone = p.rt.state.phone.get();
        // A phone has Insert under the page, and no margin for a plus.
        assert_eq!(p.rt.find("plus").is_some(), !phone, "{size:?}");
        whole(&mut p, size, "an empty line");
        // Far down, where a menu has little room.
        for _ in 0..14 { p.typed("More words").key(Key::Enter); }
        for menu in ["/", "[[", "@An"] {
            p.typed(menu);
            assert!(p.rt.state.slash.is_some(), "{menu} at {size:?}");
            whole(&mut p, size, menu);
            // The last row can be reached, and is shown when it is.
            p.key(Key::Up);
            whole(&mut p, size, menu);
            let pick = p.rt.state.slash.as_ref().unwrap().pick;
            let row = p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&format!("slash{pick}"))).unwrap();
            assert!(row.visible[3] > row.rect[3] - 1.0, "row {pick} of {menu} at {size:?}: {:?} of {:?}", row.visible, row.rect);
            p.key(Key::Escape);
            for _ in 0..menu.len() { p.key(Key::Backspace); }
        }
        // The tools over chosen words, and the field for a link, at the right edge.
        p.typed("A line that goes on until the edge of the page");
        p.press(Key::Left, rune::Mods { shift: true, ..rune::Mods::NONE });
        p.press(Key::Left, rune::Mods { shift: true, ..rune::Mods::NONE });
        whole(&mut p, size, "the tools over words");
        p.ctrl('k');
        assert!(p.rt.state.link.is_some());
        whole(&mut p, size, "a link");
    }
}

/// People, folders, tags and notes with names that fit nowhere.
#[test]
fn with_long_names_on_a_phone() {
    let bad = sweep(&[(320.0, 568.0)], true, false, true);
    assert!(bad.is_empty(), "{} cut off:\n{}", bad.len(), bad.join("\n"));
}

#[test]
fn with_long_names_in_a_window() {
    let bad = sweep(&[(640.0, 440.0), (1120.0, 820.0)], false, false, true);
    assert!(bad.is_empty(), "{} cut off:\n{}", bad.len(), bad.join("\n"));
}
