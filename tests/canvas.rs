//! Canvas: things, arrows, areas, drawing, the shapes, text to canvas and back, with real presses, drags and keys. It is made with
//! the kit and is one of our apps.
mod common;

use common::drawn::*;
use common::*;
use rune::{Key, Mods};
use sandstone::app::App;
use sandstone::apps::canvas::{Hue, Thing, What};
use sandstone::apps::{Id, Page as At};
use sandstone::sample;
use sandstone::store::{Sqlite, Store};
use std::time::Duration;

const TOWER: u64 = 900;

fn page(app: App) -> Page {
    let p = Page::new(app);
    p.rt.state.saver.set_waker(std::sync::Arc::new(|| {}));
    p
}

/// The canvas with this id, open and drawn.
fn open(id: u64) -> Page {
    let mut p = page(sample::work());
    shows(&mut p, id);
    p
}

/// A new canvas with nothing on it.
fn blank() -> Page {
    let mut p = open(TOWER);
    new_one(&mut p);
    p
}

fn new_one(p: &mut Page) -> u64 {
    p.press(Key::Text("N".into()), SHIFT);
    rest(p);
    assert_ne!(now(p), TOWER);
    assert!(things(p).is_empty());
    now(p)
}

fn toast(p: &Page) -> &str {
    p.rt.state.toast.as_ref().map_or("", |t| t.words.as_str())
}

/// Words, and long enough after them for them to be on the canvas.
fn writes(p: &mut Page, words: &str) {
    rest(p);
    p.typed(words);
    p.wait(0.4);
    rest(p);
}

fn key_of(p: &mut Page, key: Key) {
    p.key(key);
    rest(p);
}

fn ctrl(p: &mut Page, c: char) {
    p.ctrl(c);
    rest(p);
}

fn undo(p: &mut Page) {
    ctrl(p, 'z');
}

fn solid(p: &Page) -> Vec<Thing> {
    things(p).into_iter().filter(Thing::solid).collect()
}

struct Dir(std::path::PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("sandstone-canvas-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        Dir(d)
    }

    fn db(&self) -> std::path::PathBuf {
        self.0.join("notes.db")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_canvas_opens_with_everything_in_sight() {
    let p = open(TOWER);
    let page = rect(&p, PAGE);
    assert_eq!(things(&p).len(), 14);
    for t in things(&p).iter().filter(|t| !matches!(t.what, What::Arrow { .. })) {
        let r = rect(&p, &key(t.id));
        assert!(r[0] >= page[0] && r[1] >= page[1] && r[0] + r[2] <= page[0] + page[2] && r[1] + r[3] <= page[1] + page[3], "{t:?} {r:?}");
    }
    assert_eq!(looks(&p).ways.len(), 5);
    assert_eq!(name(&p), "Harbour Tower");
}

#[test]
fn a_shape_is_found_by_name_and_joined_to_the_one_before() {
    let mut p = blank();
    writes(&mut p, "s");
    writes(&mut p, "postg");
    writes(&mut p, "\n");
    writes(&mut p, "redis");
    writes(&mut p, "\n");
    let names: Vec<String> = things(&p).iter().filter_map(|t| if let What::Shape { key, name, .. } = &t.what { Some(format!("{key} {name}")) } else { None }).collect();
    assert_eq!(names, ["postgresql PostgreSQL", "redis Redis"]);
    assert_eq!(arrows(&p).len(), 1);
    // They don't cover each other.
    let ids: Vec<u64> = solid(&p).iter().map(|t| t.id).collect();
    let (a, b) = (place(&p, ids[0]), place(&p, ids[1]));
    assert!(a[0] + a[2] <= b[0] || b[0] + b[2] <= a[0] || a[1] + a[3] <= b[1] || b[1] + b[3] <= a[1], "{a:?} {b:?}");
    assert!(on_screen(&p, "plug-panel"));
    key_of(&mut p, Key::Escape);
    assert!(!on_screen(&p, "plug-panel"));
    // The second and its arrow are one step.
    undo(&mut p);
    assert_eq!(things(&p).len(), 1);
}

#[test]
fn a_name_nobody_knows_becomes_a_plain_box() {
    let mut p = blank();
    press(&mut p, "shape");
    writes(&mut p, "Coffee machine");
    press(&mut p, "first");
    assert!(matches!(&things(&p)[0].what, What::Shape { key, name, .. } if key == "service" && name == "Coffee machine"));
}

#[test]
fn a_thing_is_dragged_and_the_arrows_follow() {
    let mut p = open(TOWER);
    let (a, was) = (mid(&p, 9), place(&p, 9));
    let way = looks(&p).ways[&14].0.clone();
    // They follow while it is still held.
    p.rt.pointer_move(a.0, a.1);
    p.rt.pointer_down(a.0, a.1);
    p.rt.pointer_move(a.0 - 20.0, a.1 + 60.0);
    p.frames(1);
    assert_ne!(looks(&p).ways[&14].0, way);
    p.rt.pointer_up(a.0 - 20.0, a.1 + 60.0);
    rest(&mut p);
    undo(&mut p);
    assert_eq!(place(&p, 9), was);
    drag(&mut p, a, (a.0 - 30.0, a.1 + 140.0));
    let now = place(&p, 9);
    assert!(now[1] > was[1] + 100.0, "{was:?} {now:?}");
    assert_ne!(looks(&p).ways[&14].0, way);
    assert!(things(&p).iter().any(|t| t.id == 9 && t.at() == Some([now[0], now[1]])));
    undo(&mut p);
    assert_eq!(place(&p, 9), was);
    p.press(Key::Command('z'), CTRL_SHIFT);
    rest(&mut p);
    assert_eq!(place(&p, 9), now);
}

#[test]
fn what_somebody_else_removed_while_it_was_dragged_stays_away() {
    use sandstone::agents::ops::{Op, apply};
    let mut p = open(TOWER);
    let (a, all) = (mid(&p, 9), things(&p));
    let was: Vec<Thing> = all.iter().filter(|t| t.id == 9 || t.joins(9)).cloned().collect();
    assert!(was.len() > 1, "with its arrows");
    p.rt.pointer_move(a.0, a.1);
    p.rt.pointer_down(a.0, a.1);
    p.rt.pointer_move(a.0 - 20.0, a.1 + 60.0);
    p.frames(1);
    // It goes, and here it is let go of before anything heard of that.
    let n = was.len();
    p.rt.update(move |s, tx| { apply(s, &[Op::Things { canvas: TOWER, was, now: Vec::new() }], Default::default(), true, tx).ok().unwrap(); });
    p.rt.pointer_up(a.0 - 20.0, a.1 + 60.0);
    rest(&mut p);
    let now = things(&p);
    assert!(now.iter().all(|t| t.id != 9) && now.len() == all.len() - n, "{} of {}", now.len(), all.len());
}

#[test]
fn a_dragged_thing_lines_up_with_the_others() {
    let mut p = open(TOWER);
    let (a, z) = (mid(&p, 9), looks(&p).cam.z);
    // Four points over the top of the note beside it, then a bit to the side.
    let off = place(&p, 7)[1] - 4.0 - place(&p, 9)[1];
    let to = (a.0 + 40.0, a.1 + off * z);
    p.rt.pointer_move(a.0, a.1);
    p.rt.pointer_down(a.0, a.1);
    p.rt.pointer_move(a.0 + 20.0, a.1);
    p.rt.pointer_move(to.0, to.1);
    p.frames(1);
    assert!(looks(&p).guides > 0);
    p.rt.pointer_up(to.0, to.1);
    rest(&mut p);
    assert!((place(&p, 9)[1] - place(&p, 7)[1]).abs() < 0.01, "{:?} {:?}", place(&p, 9), place(&p, 7));
    assert_eq!(looks(&p).guides, 0);
}

#[test]
fn an_area_takes_what_is_in_it() {
    let mut p = open(TOWER);
    let (area, inside, out) = (place(&p, 2), place(&p, 7), place(&p, 9));
    let a = at(&p, [area[0] + 40.0, area[1] + 22.0]);
    drag(&mut p, a, (a.0 + 37.0, a.1 + 50.0));
    let by = [place(&p, 2)[0] - area[0], place(&p, 2)[1] - area[1]];
    assert!(by[1] > 40.0);
    assert_eq!([place(&p, 7)[0] - inside[0], place(&p, 7)[1] - inside[1]], by);
    assert_eq!(place(&p, 9), out);
}

#[test]
fn an_arrow_is_pulled_from_an_edge() {
    let mut p = open(TOWER);
    let had = arrows(&p).len();
    select(&mut p, &[9]);
    let from = dot(&p, 9, [0, 1]);
    let to = mid(&p, 8);
    drag(&mut p, from, to);
    assert_eq!(arrows(&p).len(), had + 1);
    assert!(arrows(&p).contains(&(9, 8)));
    // The same one again isn't another.
    select(&mut p, &[9]);
    drag(&mut p, from, to);
    assert_eq!(arrows(&p).len(), had + 1);
}

#[test]
fn an_arrow_to_an_empty_place_asks_what_goes_there() {
    let mut p = open(TOWER);
    let n = things(&p).len();
    select(&mut p, &[9]);
    let from = dot(&p, 9, [0, 1]);
    drag(&mut p, from, (from.0, from.1 + 150.0));
    assert!(on_screen(&p, "plug-panel"));
    writes(&mut p, "redis");
    key_of(&mut p, Key::Enter);
    assert_eq!(things(&p).len(), n + 2);
    let new = things(&p).iter().find(|t| matches!(&t.what, What::Shape { key, .. } if key == "redis")).unwrap().id;
    assert!(arrows(&p).contains(&(9, new)));
}

#[test]
fn connect_waits_for_the_next_press() {
    let mut p = open(TOWER);
    select(&mut p, &[9]);
    press(&mut p, "link");
    assert_eq!(looks(&p).link, Some(9));
    let q = mid(&p, 8);
    tap(&mut p, q);
    assert!(arrows(&p).contains(&(9, 8)));
    assert_eq!(looks(&p).link, None);
    // Escape stops it, and so does a press beside everything.
    select(&mut p, &[9]);
    writes(&mut p, "a");
    assert_eq!(looks(&p).link, Some(9));
    key_of(&mut p, Key::Escape);
    assert_eq!(looks(&p).link, None);
    select(&mut p, &[9]);
    writes(&mut p, "a");
    let (nothing, n) = (at(&p, [10.0, 520.0]), arrows(&p).len());
    tap(&mut p, nothing);
    assert_eq!((looks(&p).link, arrows(&p).len()), (None, n));
}

#[test]
fn a_shape_is_renamed_where_it_is() {
    let mut p = open(TOWER);
    let r = place(&p, 9);
    let q = at(&p, [r[0] + 90.0, r[1] + 22.0]);
    tap(&mut p, q);
    // Pressed once more, or twice at once: both begin to write.
    tap(&mut p, q);
    assert!(on_screen(&p, &field("words 9")));
    p.press(Key::Command('a'), CTRL);
    writes(&mut p, "Zoë");
    key_of(&mut p, Key::Tab);
    assert!(on_screen(&p, &field("more 9")));
    p.press(Key::Command('a'), CTRL);
    // A pause in the middle makes no second step of it.
    writes(&mut p, "On ho");
    p.wait(1.0);
    rest(&mut p);
    writes(&mut p, "liday");
    key_of(&mut p, Key::Enter);
    assert!(matches!(what(&p, 9), What::Shape { name, sub, .. } if name == "Zoë" && sub == "On holiday"), "{:?}", what(&p, 9));
    assert!(!on_screen(&p, &field("more 9")));
    // One undo takes one field back.
    undo(&mut p);
    assert!(matches!(what(&p, 9), What::Shape { name, sub, .. } if name == "Zoë" && sub == "Before the 10th"), "{:?}", what(&p, 9));
    key_of(&mut p, Key::Escape);
    p.wait(0.8);
    p.rt.pointer_move(q.0, q.1);
    for _ in 0..2 { p.rt.pointer_down(q.0, q.1); p.rt.pointer_up(q.0, q.1); p.frames(1) }
    rest(&mut p);
    assert!(on_screen(&p, &field("words 9")));
}

#[test]
fn a_card_grows_with_its_words() {
    let mut p = blank();
    writes(&mut p, "c");
    let id = things(&p)[0].id;
    let was = place(&p, id);
    p.typed("The first line").key(Key::Enter);
    writes(&mut p, "and a second that is long enough to need more than one line of its own");
    let tall = place(&p, id);
    assert!(tall[3] > was[3], "{was:?} {tall:?}");
    key_of(&mut p, Key::Escape);
    // It is as tall as it was while somebody wrote, also when everything has come to rest.
    assert_eq!(place(&p, id), tall);
    for _ in 0..10 { p.wait(0.2) }
    rest(&mut p);
    assert_eq!(place(&p, id), tall);
    assert!(matches!(what(&p, id), What::Card { words, .. } if words.starts_with("The first line\nand a second")));
    // Wider, by its corner.
    let r = place(&p, id);
    let c = at(&p, [r[0] + r[2], r[1] + r[3]]);
    drag(&mut p, c, (c.0 + 120.0, c.1));
    let wide = place(&p, id);
    assert!(wide[2] > r[2] + 60.0 && wide[3] == r[3], "its height stays as it was, {r:?} {wide:?}");
    // Narrower it needs more lines, so it gets taller by itself.
    let c = side(&p, id, [1, 0]);
    drag(&mut p, c, (c.0 - 220.0, c.1));
    assert!(place(&p, id)[2] < r[2] && place(&p, id)[3] > r[3], "{r:?} {:?}", place(&p, id));
}

#[test]
fn colours_are_chosen_over_the_card() {
    let mut p = open(TOWER);
    select(&mut p, &[5, 6]);
    press(&mut p, "hue violet");
    for id in [5, 6] {
        assert!(matches!(what(&p, id), What::Card { hue: Hue::Violet, .. }));
    }
    undo(&mut p);
    assert!(matches!(what(&p, 5), What::Card { hue: Hue::Yellow, .. }) && matches!(what(&p, 6), What::Card { hue: Hue::Red, .. }));
}

#[test]
fn a_note_is_placed_and_opened() {
    let mut p = blank();
    writes(&mut p, "n");
    writes(&mut p, "handrail");
    key_of(&mut p, Key::Enter);
    let (id, note) = things(&p).iter().find_map(|t| if let What::Note { note, .. } = t.what { Some((t.id, note)) } else { None }).expect("a note");
    assert_eq!(p.rt.state.note(note).unwrap().title, "Stair handrail");
    assert_eq!(sel(&p), [id]);
    key_of(&mut p, Key::Escape);
    select(&mut p, &[id]);
    p.key(Key::Enter);
    p.frames(2);
    until(&mut p, "the note is open", |s| s.in_notes() && s.open.as_ref().map(|h| h.id) == Some(note));
}

#[test]
fn a_note_in_the_trash_says_so_and_a_deleted_one_goes() {
    let mut p = open(TOWER);
    p.rt.update(|s, tx| s.trash(100, tx));
    p.wait(1.0);
    rest(&mut p);
    assert!(on_screen(&p, &key(3)));
    let words: Vec<_> = p.rt.elements().into_iter().filter(|e| e.path.contains(&key(3))).filter_map(|e| e.text).collect();
    assert!(words.iter().any(|w| w.contains("In the Trash")), "{words:?}");
    p.rt.update(|s, tx| s.delete_for_good(Some(100), tx));
    p.wait(1.0);
    rest(&mut p);
    assert!(!on_screen(&p, &key(3)));
    // The arrow that went from it has nothing to go from.
    assert!(!looks(&p).ways.contains_key(&10));
}

#[test]
fn what_is_removed_comes_back() {
    let mut p = open(TOWER);
    select(&mut p, &[7]);
    key_of(&mut p, Key::Backspace);
    // With its two arrows.
    assert_eq!(things(&p).len(), 11);
    press(&mut p, "undo");
    assert_eq!(things(&p).len(), 14);
    press(&mut p, "redo");
    assert_eq!(things(&p).len(), 11);
    undo(&mut p);
    assert_eq!(things(&p).len(), 14);
    // With nothing left, it says so.
    undo(&mut p);
    assert_eq!((things(&p).len(), toast(&p)), (14, "Nothing to undo"));
}

#[test]
fn several_are_chosen_with_shift_a_box_or_a_key() {
    let mut p = open(TOWER);
    let (a, b) = (mid(&p, 5), mid(&p, 6));
    tap(&mut p, a);
    hold(&mut p, SHIFT);
    tap(&mut p, b);
    assert_eq!(sel(&p), [5, 6]);
    tap(&mut p, a);
    assert_eq!(sel(&p), [6]);
    hold(&mut p, rune::Mods::NONE);
    let nothing = at(&p, [10.0, 520.0]);
    tap(&mut p, nothing);
    assert!(sel(&p).is_empty());
    hold(&mut p, SHIFT);
    let to = at(&p, [700.0, 20.0]);
    drag(&mut p, nothing, to);
    hold(&mut p, rune::Mods::NONE);
    let mut got = sel(&p);
    got.sort_unstable();
    assert_eq!(got, [1, 3, 4, 5, 6]);
    ctrl(&mut p, 'a');
    assert_eq!(sel(&p).len(), 9);
    ctrl(&mut p, 'd');
    assert_eq!(things(&p).len(), 28);
    // The copies are joined to each other, not to the first ones.
    assert_eq!(arrows(&p).iter().filter(|(a, b)| (*a < 20) != (*b < 20)).count(), 0);
    assert_eq!(arrows(&p).iter().filter(|(a, _)| *a >= 20).count(), 5);
}

#[test]
fn drawing_by_hand_is_kept() {
    let mut p = blank();
    press(&mut p, "tool pen");
    let r = rect(&p, PAGE);
    let c = (r[0] + 300.0, r[1] + 250.0);
    p.rt.pointer_move(c.0 + 80.0, c.1);
    p.rt.pointer_down(c.0 + 80.0, c.1);
    for i in 1..=60 {
        let k = i as f32 / 60.0 * std::f32::consts::TAU;
        p.rt.pointer_move(c.0 + 80.0 * k.cos(), c.1 + 80.0 * k.sin());
        p.frames(1);
    }
    p.rt.pointer_up(c.0 + 80.0, c.1);
    rest(&mut p);
    assert_eq!(things(&p).len(), 1);
    let id = things(&p)[0].id;
    let r = place(&p, id);
    assert!((150.0..175.0).contains(&r[2]) && (150.0..175.0).contains(&r[3]), "{r:?}");
    assert!(matches!(what(&p, id), What::Pen { line } if (12..50).contains(&line.len())), "{:?}", what(&p, id));
    // Only its line can be pressed, not what is inside.
    press(&mut p, "tool move");
    tap(&mut p, c);
    assert!(sel(&p).is_empty());
    tap(&mut p, (c.0 - 80.0, c.1));
    assert_eq!(sel(&p), [id]);
}

#[test]
fn the_page_moves_with_the_wheel_and_grows_around_the_mouse() {
    let mut p = open(TOWER);
    let q = mid(&p, 9);
    p.rt.wheel_event(rune::WheelEvent::new(0.0, -60.0).precise(true).at(q.0, q.1));
    p.frames(3);
    let now = mid(&p, 9);
    assert!((q.1 - now.1).abs() > 30.0 && (q.0 - now.0).abs() < 0.5, "{q:?} {now:?}");
    hold(&mut p, CTRL);
    let z = looks(&p).cam.z;
    p.rt.magnify_event(rune::MagnifyEvent::new(0.2).wheel(true).at(now.0, now.1));
    hold(&mut p, rune::Mods::NONE);
    p.frames(3);
    let then = mid(&p, 9);
    assert!(looks(&p).cam.z > z);
    assert!((then.0 - now.0).abs() < 1.0 && (then.1 - now.1).abs() < 1.0, "{now:?} {then:?}");
    p.typed("0");
    p.frames(2);
    assert_eq!(looks(&p).cam.z, z);
    // By the keys and the number in the bar too.
    p.typed("-");
    assert!(looks(&p).cam.z < z);
    p.click(&part("stage page fit"));
    assert_eq!(looks(&p).cam.z, z);
}

#[test]
fn keys_go_from_thing_to_thing_and_push_them() {
    let mut p = open(TOWER);
    writes(&mut p, "l");
    assert_eq!(sel(&p), [3]);
    writes(&mut p, "l");
    assert_eq!(sel(&p), [5]);
    writes(&mut p, "j");
    assert_eq!(sel(&p), [6]);
    let was = place(&p, 6);
    p.press(Key::Text("L".into()), SHIFT);
    rest(&mut p);
    assert!(place(&p, 6)[0] > was[0]);
    for _ in 0..3 { writes(&mut p, "h") }
    // On to the sidebar, and back.
    assert!(p.rt.state.apps.page == At::One(Id::Canvas));
    let side = p.rt.elements().into_iter().find(|e| e.focused).and_then(|e| e.key).unwrap_or_default();
    assert_eq!(side, "side-canvas");
    writes(&mut p, "l");
    writes(&mut p, "k");
    assert_eq!(sel(&p).len(), 1);
}

#[test]
fn everything_can_be_done_without_a_mouse() {
    let mut p = blank();
    for w in ["api", "mysql"] {
        writes(&mut p, "s");
        writes(&mut p, w);
        key_of(&mut p, Key::Enter);
        key_of(&mut p, Key::Escape);
    }
    let ids: Vec<u64> = solid(&p).iter().map(|t| t.id).collect();
    assert_eq!((sel(&p), arrows(&p)), (vec![ids[1]], vec![(ids[0], ids[1])]));
    // Another way: from the second, over the first.
    writes(&mut p, "a");
    assert_eq!(looks(&p).link, Some(ids[1]));
    writes(&mut p, "h");
    assert_eq!((sel(&p), looks(&p).link), (vec![ids[0]], Some(ids[1])));
    key_of(&mut p, Key::Enter);
    assert!(arrows(&p).contains(&(ids[1], ids[0])), "{:?}", things(&p));
    writes(&mut p, "z");
    writes(&mut p, "Ours");
    key_of(&mut p, Key::Enter);
    assert!(things(&p).iter().any(|t| matches!(&t.what, What::Area { name, .. } if name == "Ours")));
}

#[test]
fn an_arrow_gets_words_dashes_and_another_way() {
    let mut p = open(TOWER);
    select(&mut p, &[14]);
    p.click(&field("label e"));
    writes(&mut p, "asks");
    key_of(&mut p, Key::Enter);
    assert_eq!(sel(&p), [14]);
    for b in ["dash", "both", "turn"] { press(&mut p, b) }
    assert!(matches!(what(&p, 14), What::Arrow { from: 9, to: 7, words, dash: true, both: true } if words == "asks"), "{:?}", what(&p, 14));
}

#[test]
fn text_becomes_a_canvas_and_a_canvas_becomes_text() {
    let mut p = blank();
    press(&mut p, "text");
    p.typed("Phone app -> API").key(Key::Enter).typed("API --> Redis: asks");
    rest(&mut p);
    p.press(Key::Enter, CTRL);
    rest(&mut p);
    assert_eq!((solid(&p).len(), arrows(&p).len()), (3, 2));
    p.click(&part("canvases"));
    press(&mut p, "canvases lines");
    let words = p.clip.text().unwrap_or_else(|| panic!("lines of text, but it says {:?}", p.rt.state.toast.as_ref().map(|t| t.words.to_string()))).to_string();
    assert!(words.contains("API --> Redis: asks") && words.contains("Phone app -> API"), "{words}");
    undo(&mut p);
    assert!(things(&p).is_empty());
}

#[test]
fn canvases_are_made_renamed_removed_and_brought_back() {
    let mut p = open(TOWER);
    p.click(&part("canvases"));
    press(&mut p, "canvases new");
    let trip = now(&p);
    p.click(&part("canvases"));
    press(&mut p, "canvases rename");
    p.press(Key::Command('a'), CTRL);
    writes(&mut p, "Trip");
    key_of(&mut p, Key::Enter);
    assert_eq!((now(&p), name(&p)), (trip, "Trip"));
    p.click(&part("canvases"));
    press(&mut p, "canvases at 384");
    assert_eq!((now(&p), things(&p).len()), (TOWER, 14));
    p.click(&part("canvases"));
    press(&mut p, "canvases drop");
    assert!(p.rt.state.apps.canvas.all.iter().all(|c| c.id != TOWER));
    assert_ne!(now(&p), TOWER);
    p.click("undo");
    rest(&mut p);
    assert_eq!((now(&p), things(&p).len()), (TOWER, 14));
}

#[test]
fn a_canvas_gets_its_old_name_back() {
    let mut p = open(TOWER);
    let was = name(&p).to_owned();
    select(&mut p, &[7]);
    key_of(&mut p, Key::Delete);
    p.click(&part("canvases"));
    press(&mut p, "canvases rename");
    p.press(Key::Command('a'), CTRL);
    writes(&mut p, "Trip");
    key_of(&mut p, Key::Enter);
    assert_eq!((name(&p), things(&p).len()), ("Trip", 11));
    // First the name, then what was drawn before.
    undo(&mut p);
    assert_eq!((name(&p), things(&p).len()), (was.as_str(), 11));
    press(&mut p, "redo");
    assert_eq!(name(&p), "Trip");
    // Somebody else gave it another name since. That one stays, and what was drawn can still be undone.
    p.rt.update(|s, _| s.rename_canvas(TOWER, "Streets"));
    rest(&mut p);
    undo(&mut p);
    assert_eq!((name(&p), things(&p).len()), ("Streets", 11));
    undo(&mut p);
    assert_eq!((name(&p), things(&p).len()), ("Streets", 14));
}

#[test]
fn each_canvas_has_its_own_undo() {
    let mut p = blank();
    writes(&mut p, "c");
    writes(&mut p, "Hello");
    key_of(&mut p, Key::Escape);
    let one = now(&p);
    shows(&mut p, TOWER);
    select(&mut p, &[7]);
    key_of(&mut p, Key::Delete);
    assert_eq!(things(&p).len(), 11);
    shows(&mut p, one);
    undo(&mut p);
    assert_eq!(things(&p)[0].said(), "");
    undo(&mut p);
    assert!(things(&p).is_empty());
    shows(&mut p, TOWER);
    assert_eq!(things(&p).len(), 11);
    undo(&mut p);
    assert_eq!(things(&p).len(), 14);
}

#[test]
fn canvases_go_with_their_space() {
    let mut p = open(TOWER);
    p.rt.update(|s, _| {
        let space = s.add_space("Studio");
        s.enter(sandstone::spaces::Within::Only(Some(space)));
    });
    p.wait(1.0);
    rest(&mut p);
    // Those of another space aren't offered here, and the first one that is made belongs to this one.
    assert!(p.rt.state.stage_of_test().is_none_or(|l| l.canvas.is_none()), "nothing of another space");
    writes(&mut p, "c");
    writes(&mut p, "Bay window");
    key_of(&mut p, Key::Escape);
    let plan = now(&p);
    let space = move |p: &Page| p.rt.state.apps.canvas.all.iter().find(|c| c.id == plan).map(|c| c.space);
    let id = space(&p).unwrap().expect("a canvas of the space that is open");
    p.rt.update(move |s, tx| s.remove_space(id, None, tx));
    p.frames(3);
    assert_eq!(space(&p), Some(None));
    assert!(toast(&p).contains("canvases"), "{}", toast(&p));
    p.click("undo");
    assert_eq!(space(&p), Some(Some(id)));
    // Deleted with the space, and back with what was on it.
    p.rt.update(move |s, tx| s.wipe_space(id, tx));
    p.frames(3);
    assert_eq!(space(&p), None);
    p.click("undo");
    p.frames(3);
    assert_eq!(space(&p), Some(Some(id)));
    let things = p.rt.state.saver.hand().things(plan).unwrap();
    assert_eq!(things.len(), 1, "{things:?}");
}

/// Whatever is on the page of a list or in a menu, by its words.
fn says(p: &Page, words: &str) -> bool { p.rt.elements().iter().any(|e| e.visible[2] > 0.0 && e.text.as_deref() == Some(words)) }

fn menu_of(p: &mut Page, key: &str) {
    p.rt.invalidate();
    p.frames(3);
    let (x, y) = p.rt.find(key).unwrap_or_else(|| panic!("no {key}"));
    p.rt.secondary_down(x, y);
    p.rt.secondary_up(x, y);
    p.frames(3);
}

/// Goes back to the notes, with this in the list.
fn lists(p: &mut Page, what: sandstone::library::Scope) { p.rt.update(move |s, tx| { s.visit(At::Notes, tx); s.go(what) }) }

/// The folder Harbour Tower, with a canvas made from its menu.
fn in_folder() -> (Page, u64) {
    let mut p = page(sample::work());
    p.rt.update(|s, tx| { s.add_app(Id::Canvas); s.visit(At::Notes, tx); s.go(sandstone::library::Scope::Folder(2)) });
    p.frames(3);
    p.click("folder-menu");
    p.frames(3);
    p.click("m-canvas");
    p.frames(3);
    p.typed("Floor plan").key(Key::Enter);
    rest(&mut p);
    let id = now(&p);
    (p, id)
}

#[test]
fn a_folder_has_canvases_beside_its_notes() {
    let (mut p, id) = in_folder();
    let place = |p: &Page| p.rt.state.canvas(id).map(|c| (c.name.clone(), c.folder));
    assert_eq!(place(&p), Some(("Floor plan".into(), Some(2))));
    writes(&mut p, "c");
    writes(&mut p, "Stairs");
    key_of(&mut p, Key::Escape);
    // It is the first in the list of its folder, and a press anywhere on its row opens it.
    lists(&mut p, sandstone::library::Scope::Folder(2));
    p.frames(3);
    let row = format!("drawn{id:x}");
    let inside = p.rt.state.listed;
    let r = p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(&row)).unwrap().rect;
    let note = p.rt.elements().into_iter().filter(|e| e.visible[2] > 0.0 && e.key.as_deref().is_some_and(|k| k.starts_with('n') && u64::from_str_radix(&k[1..], 16).is_ok())).map(|e| e.rect[1]).fold(f32::INFINITY, f32::min);
    assert!(says(&p, "Canvases") && r[1] < note, "{r:?} {note}");
    for x in [r[0] + 3.0, r[0] + r[2] - 3.0] {
        lists(&mut p, sandstone::library::Scope::Folder(2));
        p.frames(3);
        p.rt.pointer_move(x, r[1] + 3.0);
        p.rt.pointer_down(x, r[1] + 3.0);
        p.rt.pointer_up(x, r[1] + 3.0);
        rest(&mut p);
        assert_eq!(now(&p), id);
    }
    // In the folder around it there is only the line of the folder. Among all notes there is none.
    lists(&mut p, sandstone::library::Scope::Folder(1));
    p.frames(3);
    assert!(!p.rt.state.rows.iter().any(|r| *r == sandstone::library::Row::Canvas(id)));
    // Its number there is the one that it says itself.
    let there = p.rt.state.rows.iter().find_map(|r| match r { sandstone::library::Row::Folder(2, n) => Some(*n), _ => None });
    assert_eq!(there, Some(inside), "notes and canvases");
    lists(&mut p, sandstone::library::Scope::All);
    assert!(!p.rt.state.rows.iter().any(|r| matches!(r, sandstone::library::Row::Canvas(_))));
    // Everything that can be done with it is in its menu.
    lists(&mut p, sandstone::library::Scope::Folder(2));
    menu_of(&mut p, &row);
    p.click("m-rename");
    p.frames(3);
    p.ctrl('a').typed("Ground floor").key(Key::Enter);
    p.frames(3);
    assert!(says(&p, "Ground floor"));
    menu_of(&mut p, &row);
    p.click("m-out");
    p.frames(3);
    assert_eq!((place(&p).unwrap().1, toast(&p)), (None, "Moved out of the folder"));
    p.click("undo");
    p.frames(3);
    assert_eq!(place(&p).unwrap().1, Some(2));
    menu_of(&mut p, &row);
    p.click("m-move");
    p.frames(3);
    assert!(says(&p, "Not in a folder") && !says(&p, "Inbox") || p.rt.state.side_shown.get(), "a canvas isn't in the Inbox");
    p.typed("canal").key(Key::Enter);
    p.frames(3);
    assert_eq!((place(&p).unwrap().1, toast(&p)), (Some(3), "Moved to Canal Houses"));
    p.click("undo");
    p.frames(3);
    menu_of(&mut p, &row);
    p.click("m-remove");
    p.frames(3);
    assert_eq!((place(&p), toast(&p)), (None, "Ground floor removed"));
    p.click("undo");
    p.frames(3);
    assert_eq!(place(&p), Some(("Ground floor".into(), Some(2))));
    assert_eq!(p.rt.state.saver.hand().things(id).unwrap().len(), 1, "with what was on it");
}

#[test]
fn a_canvas_is_dragged_to_a_folder() {
    let (mut p, id) = in_folder();
    p.rt.set_viewport((1280.0, 1100.0), 1.0);
    lists(&mut p, sandstone::library::Scope::Folder(2));
    p.rt.state.unfolded.insert(1);
    let other = p.rt.state.notes_in(Some(3)).next().unwrap().id;
    p.rt.state.trash_now(other);
    p.rt.invalidate();
    p.frames(3);
    let drags = |p: &mut Page, to: &str| {
        let at = |k: &str| p.rt.find(k).unwrap_or_else(|| panic!("{k} isn't there, for {to}"));
        let (a, b) = (at(&format!("drawn{id:x}")), at(to));
        p.rt.pointer_down(a.0, a.1);
        for i in 1..=10 { let k = i as f32 / 10.0; p.rt.pointer_move(a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k); p.frames(1); }
        p.rt.pointer_up(b.0, b.1);
        p.frames(3);
    };
    // The Inbox and the Trash are for notes.
    for no in ["side-inbox", "side-trash"] {
        drags(&mut p, no);
        assert_eq!(p.rt.state.canvas(id).unwrap().folder, Some(2), "{no}");
    }
    drags(&mut p, "folder3");
    assert_eq!((p.rt.state.canvas(id).unwrap().folder, toast(&p)), (Some(3), "Moved to Canal Houses"));
    assert!(p.rt.find(&format!("drawn{id:x}")).is_none(), "it isn't in this list any more");
}

#[test]
fn a_canvas_stays_when_its_folder_is_deleted() {
    let (mut p, id) = in_folder();
    let folder = |p: &Page| p.rt.state.canvas(id).map(|c| c.folder);
    p.rt.update(|s, tx| s.remove_folders(&[2], true, tx));
    p.frames(3);
    assert!(toast(&p).ends_with("Its canvas is still in Canvas"), "{}", toast(&p));
    assert_eq!(folder(&p), Some(Some(1)), "in the folder around it");
    p.click("undo");
    p.frames(3);
    assert_eq!(folder(&p), Some(Some(2)));
    p.rt.update(|s, tx| s.remove_folders(&[1], true, tx));
    p.frames(3);
    assert_eq!(folder(&p), Some(None));
    p.click("undo");
    p.frames(3);
    assert_eq!(folder(&p), Some(Some(2)));
    // With its folder it goes to another space and back.
    p.rt.update(|s, tx| { let x = s.add_space("Works"); s.move_folder_to(2, Some(x), None, None, tx) });
    p.frames(3);
    let c = p.rt.state.canvas(id).unwrap().clone();
    assert!(c.space.is_some() && c.folder == Some(2));
    p.click("undo");
    p.frames(3);
    let c = p.rt.state.canvas(id).unwrap().clone();
    assert_eq!((c.space, c.folder), (None, Some(2)));
    // All of it is on the disk.
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    assert_eq!(p.rt.state.saver.hand().with(move |x| x.canvases()).unwrap().into_iter().find(|c| c.id == id).unwrap(), c);
}

#[test]
fn a_canvas_is_copied_with_its_folder() {
    let (mut p, id) = in_folder();
    let n = p.rt.state.notes_in(Some(2)).next().unwrap().id;
    let t = Thing { what: What::Note { at: [0.0, 0.0], note: n, room: None }, ..Thing::read(5, 1.0, r##"{"is":"card","x":0,"y":0,"w":160,"words":"a","hue":"grey"}"##).unwrap() };
    p.rt.state.saver.write(sandstone::store::Write::Things { canvas: id, put: vec![t], gone: vec![] });
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    let was = p.rt.state.apps.canvas.all.len();
    p.rt.update(|s, tx| sandstone::starter::open(s, 2, tx));
    p.frames(3);
    assert!(says(&p, "Floor plan"));
    p.click("start-go");
    p.frames(3);
    let s = &p.rt.state;
    let new = s.apps.canvas.all.iter().find(|c| c.name == "Floor plan" && c.id != id).unwrap().clone();
    let folder = s.folder(new.folder.unwrap()).unwrap();
    assert!(folder.id != 2 && folder.name.starts_with("Harbour Tower"));
    // The note on it is the new one too.
    let on = s.saver.hand().things(new.id).unwrap();
    let What::Note { note, .. } = on[0].what else { panic!("{on:?}") };
    assert!(note != n && s.note(note).unwrap().folder == Some(folder.id));
    p.click("undo");
    p.frames(3);
    assert_eq!(p.rt.state.apps.canvas.all.len(), was, "taken back with the rest");
}

#[test]
fn the_page_of_canvas_knows_folders() {
    let (mut p, id) = in_folder();
    // The search says where it is.
    looked_for(&mut p, "floor plan");
    let row = p.rt.elements().into_iter().find(|e| e.role == "option" && e.label.as_deref() == Some("Floor plan")).expect("it is found").rect;
    assert!(p.rt.elements().iter().any(|e| e.text.as_deref() == Some("Harbour Tower") && e.rect[1] >= row[1] && e.rect[1] + e.rect[3] <= row[1] + row[3]), "its folder is beside it");
    p.key(Key::Escape);
    // A new one goes beside the one that is open.
    let two = new_one(&mut p);
    assert_eq!(p.rt.state.canvas(two).unwrap().folder, Some(2));
    p.click(&part("canvases"));
    p.frames(4);
    assert!(says(&p, "Harbour Tower"), "the folder stands over those in it");
    p.click(&part("canvases carry"));
    rest(&mut p);
    assert!(matches!(p.rt.state.menu, Some(sandstone::popup::Menu::Move { .. })), "it asks where to: {:?}, {}", p.rt.state.menu.is_some(), toast(&p));
    assert!(says(&p, "Not in a folder"), "and that is on the screen");
    p.typed("canal").key(Key::Enter);
    rest(&mut p);
    assert_eq!(p.rt.state.canvas(two).unwrap().folder, Some(3), "{}", toast(&p));
    assert_eq!(p.rt.state.canvas(id).unwrap().folder, Some(2));
    // On the page of a project they stand together.
    p.rt.update(|s, tx| { s.change_folder(2, |f| f.project = Some(sandstone::project::Health::Unsaid)); s.visit(At::Project(2), tx) });
    p.frames(6);
    assert!(says(&p, "Canvases"));
    p.click(&format!("drawn{id:x}"));
    rest(&mut p);
    assert_eq!(now(&p), id);
}

#[test]
fn the_same_canvas_is_there_after_a_restart() {
    let dir = Dir::new("canvas");
    let mut db = Sqlite::open(&dir.db()).unwrap();
    sample::fill(&mut db, vec![vec![sandstone::doc::Data::new(sandstone::doc::Kind::Title, "a")]]);
    let mut p = page(App::new(Box::new(db) as Box<dyn Store>));
    p.rt.update(|s, tx| {
        s.add_app(Id::Canvas);
        s.open_app(Id::Canvas, tx);
    });
    rest(&mut p);
    // The first change makes the first canvas, and the second one is the one that was open last.
    assert!(p.rt.state.apps.canvas.all.is_empty());
    writes(&mut p, "c");
    assert_eq!(name(&p), "First canvas");
    key_of(&mut p, Key::Escape);
    p.press(Key::Text("N".into()), SHIFT);
    rest(&mut p);
    writes(&mut p, "c");
    writes(&mut p, "Hello");
    let last = now(&p);
    p.rt.update(|s, _| s.save_now());
    rest(&mut p);
    drop(p);
    let mut p = page(App::new(Box::new(Sqlite::open(&dir.db()).unwrap()) as Box<dyn Store>));
    p.rt.update(|s, tx| s.open_app(Id::Canvas, tx));
    rest(&mut p);
    assert_eq!((now(&p), name(&p)), (last, "Canvas 2"));
    assert!(matches!(&things(&p)[0].what, What::Card { words, .. } if words == "Hello"));
}

/// Somebody who closes the window right after a word keeps it.
#[test]
fn the_last_words_are_kept_when_the_app_is_closed() {
    let dir = Dir::new("closed");
    let mut p = page(App::new(Box::new(Sqlite::open(&dir.db()).unwrap()) as Box<dyn Store>));
    p.rt.update(|s, tx| { s.add_app(Id::Canvas); s.open_app(Id::Canvas, tx); });
    rest(&mut p);
    writes(&mut p, "c");
    let c = now(&p);
    p.typed("Goodbye");
    p.rt.state.close();
    drop(p);
    let mut db = Sqlite::open(&dir.db()).unwrap();
    assert_eq!(db.things(c).unwrap()[0].said(), "Goodbye");
}

#[test]
fn it_fits_in_every_window() {
    let mut p = open(TOWER);
    for (w, h) in [(420.0, 700.0), (700.0, 600.0), (1920.0, 1080.0)] {
        p.rt.set_viewport((w, h), 1.0);
        rest(&mut p);
        select(&mut p, &[5]);
        for key in ["plug-tools", "plug-over"] {
            let r = rect(&p, key);
            assert!(r[0] >= -0.5 && r[0] + r[2] <= w + 0.5 && r[1] + r[3] <= h, "{key} at {w}: {r:?}");
            for e in p.rt.elements().iter().filter(|e| e.role == "button" && e.path.contains(key)) {
                assert!(e.rect[0] >= r[0] && e.rect[0] + e.rect[2] <= r[0] + r[2] + 0.5, "{:?} at {w}: {:?} in {r:?}", e.label, e.rect);
            }
        }
        writes(&mut p, "s");
        let r = rect(&p, "plug-panel");
        assert!(r[0] >= -0.5 && r[0] + r[2] <= w + 0.5 && r[1] + r[3] <= h, "shapes at {w}: {r:?}");
        key_of(&mut p, Key::Escape);
    }
}

/// The answer to one move comes while the next is on its way, at any moment of it.
#[test]
fn moves_that_follow_each_other_all_count() {
    let of = |p: &Page| things(p).iter().find(|t| t.id == 9).unwrap().at().unwrap();
    let mut p = open(TOWER);
    select(&mut p, &[9]);
    let from = of(&p);
    let z = looks(&p).cam.z;
    let mut far = 0.0;
    for n in 0..24 {
        let q = mid(&p, 9);
        let by = if n % 2 == 0 { 27.0 } else { -21.0 };
        p.rt.pointer_move(q.0, q.1);
        hold(&mut p, Mods { alt: true, ..Mods::default() });
        p.rt.pointer_down(q.0, q.1);
        for k in 1..=3 { p.rt.pointer_move(q.0, q.1 + by * k as f32 / 3.0); p.frames(1); }
        // From not at all to long enough for the answer.
        std::thread::sleep(Duration::from_millis(n / 2));
        p.frames(1);
        p.rt.pointer_up(q.0, q.1 + by);
        far += (by / z).round();
    }
    hold(&mut p, Mods::default());
    rest(&mut p);
    let now = of(&p);
    assert!((now[1] - from[1] - far).abs() <= 20.0 && (now[0] - from[0]).abs() < 2.0, "{from:?} to {now:?}, and not {far}");
}

/// Return right after a letter, while the plugin still does something else.
#[test]
fn the_last_letter_counts_when_return_comes_at_once() {
    let mut p = open(TOWER);
    for n in 0..12 {
        select(&mut p, &[9]);
        p.key(Key::Enter);
        until(&mut p, "it can be written", |_| true);
        rest(&mut p);
        p.press(Key::Command('a'), CTRL);
        let words = format!("Ana number {n}");
        p.typed(&words).key(Key::Enter);
        rest(&mut p);
        assert!(matches!(what(&p, 9), What::Shape { name, .. } if name == words), "{:?}, and not {words}", what(&p, 9));
        key_of(&mut p, Key::Escape);
    }
}

/// Moving one of 400 things, with 400 arrows.
#[test]
fn four_hundred_things_move_as_fast() {
    let mut p = blank();
    let text: String = (0..400).map(|i| format!("Thing {i} -> Thing {}\n", (i * 7 + 3) % 400)).collect();
    p.rt.paste(text);
    rest(&mut p);
    assert_eq!(things(&p).len(), 800);
    p.typed("0");
    p.frames(2);
    // One near the middle of what is seen.
    let l = looks(&p);
    let far = |r: &[f32; 4]| { let q = l.cam.over([r[0] + r[2] / 2.0, r[1] + r[3] / 2.0]); (q[0] - 450.0).hypot(q[1] - 350.0) };
    let id = solid(&p).iter().map(|t| t.id).min_by(|a, b| far(&l.rects[a]).total_cmp(&far(&l.rects[b]))).unwrap();
    let q = mid(&p, id);
    let was = place(&p, id);
    let mut all = Vec::new();
    p.rt.pointer_move(q.0, q.1);
    p.rt.pointer_down(q.0, q.1);
    for i in 0..60 {
        p.rt.pointer_move(q.0 + i as f32 * 3.0, q.1 + i as f32);
        let t = common::worked();
        p.frames(1);
        all.push(common::worked() - t);
    }
    p.rt.pointer_up(q.0 + 177.0, q.1 + 59.0);
    let t = std::time::Instant::now();
    rest(&mut p);
    assert_ne!(place(&p, id), was);
    all.sort();
    println!("a frame while dragging: {:?}, nine of ten {:?}, the worst {:?}. It has kept the move after {:?}", all[30], all[54], all[59], t.elapsed());
    let most = if cfg!(debug_assertions) { 40 } else { 16 };
    assert!(all[30] < Duration::from_millis(most), "{:?}", all[30]);
}

#[test]
fn copy_and_paste_go_to_another_canvas_and_to_other_apps() {
    let mut p = open(TOWER);
    select(&mut p, &[5, 6]);
    ctrl(&mut p, 'c');
    let words = p.clip.text().expect("lines of text").to_string();
    assert!(words.contains("same finish"), "{words}");
    new_one(&mut p);
    for _ in 0..2 { p.rt.paste(words.clone()); rest(&mut p) }
    assert_eq!((things(&p).len(), arrows(&p).len()), (6, 2));
    let mut xs: Vec<f32> = things(&p).iter().filter_map(|t| if matches!(&t.what, What::Card { .. }) { t.at().map(|a| a[0]) } else { None }).collect();
    xs.sort_by(f32::total_cmp);
    assert!(xs.windows(2).any(|w| w[1] - w[0] == 30.0), "the second lies beside the first: {xs:?}");
    // Words from somewhere else are a card, and lines with arrows a drawing.
    p.rt.paste("Ask about the roof");
    rest(&mut p);
    assert!(things(&p).iter().any(|t| matches!(&t.what, What::Card { words, .. } if words == "Ask about the roof")));
    p.rt.paste("Vue -> Redis");
    rest(&mut p);
    assert_eq!(arrows(&p).len(), 3);
    // Cut takes it away here.
    ctrl(&mut p, 'a');
    ctrl(&mut p, 'x');
    assert!(things(&p).is_empty());
}

#[test]
fn the_shapes_stay_open_when_the_first_one_makes_the_first_canvas() {
    let mut p = page(App::new(Box::new(Sqlite::in_memory().unwrap()) as Box<dyn Store>));
    p.typed("gv").frames(3);
    p.key(Key::Enter).frames(3);
    writes(&mut p, "s");
    for w in ["redis", "worker"] {
        writes(&mut p, w);
        key_of(&mut p, Key::Enter);
    }
    assert_eq!((things(&p).len(), arrows(&p).len()), (3, 1));
    assert!(on_screen(&p, "plug-panel"));
}

/// What is above is drawn over what is below, and somebody can change which is.
#[test]
fn a_thing_goes_to_the_front_and_to_the_back() {
    let mut p = open(TOWER);
    let order = |p: &Page| things(p).iter().map(|t| t.id).collect::<Vec<_>>();
    select(&mut p, &[5]);
    writes(&mut p, ".");
    assert_eq!(order(&p).last(), Some(&5));
    writes(&mut p, ",");
    assert_eq!(order(&p).first(), Some(&5));
    assert_eq!(sel(&p), [5]);
}

#[test]
fn the_keys_of_canvas_can_be_others() {
    let mut p = open(TOWER);
    p.rt.update(|s, _| { s.keys.give("canvas_card", "b"); });
    writes(&mut p, "c");
    assert_eq!(things(&p).len(), 14);
    writes(&mut p, "b");
    assert_eq!(things(&p).len(), 15);
}

/// Types into the search box and waits for the answer.
fn looked_for(p: &mut Page, words: &str) {
    p.ctrl('k');
    p.typed(words);
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    p.frames(3);
}

fn canvases_found(p: &Page) -> Vec<(String, Option<u64>)> {
    p.rt.state.find.as_ref().unwrap().drawn.iter().map(|d| (d.name.clone(), d.thing)).collect()
}

#[test]
fn search_finds_canvases_and_what_is_on_them() {
    let mut p = page(sample::work());
    // Without the app its drawings aren't offered.
    looked_for(&mut p, "planner");
    assert!(canvases_found(&p).is_empty());
    p.key(Key::Escape);
    p.rt.update(|s, _| s.add_app(Id::Canvas));
    p.frames(2);
    looked_for(&mut p, "plann");
    let planner = canvases_found(&p)[0].1.expect("the thing that says it");
    assert_eq!(canvases_found(&p)[0].0, "Harbour Tower");
    // Words of the name and words on it, in any order. All of them have to be there.
    p.key(Key::Escape);
    looked_for(&mut p, "duct harbour");
    assert_eq!(canvases_found(&p).len(), 1);
    p.key(Key::Escape);
    looked_for(&mut p, "duct zebra");
    assert!(canvases_found(&p).is_empty());
    p.key(Key::Escape);
    // It opens with the thing selected and in the window.
    looked_for(&mut p, "planner");
    let at = p.rt.elements().iter().find(|e| e.role == "option" && e.label.as_deref() == Some("Harbour Tower")).and_then(|e| e.key.clone()).expect("the canvas in the list");
    p.click(&at);
    p.frames(2);
    rest(&mut p);
    assert!(p.rt.state.find.is_none() && p.rt.state.in_app(Id::Canvas));
    assert_eq!(name(&p), "Harbour Tower");
    assert_eq!(sel(&p), [planner]);
    let r = rect(&p, &key(planner));
    assert!(r[0] >= 0.0 && r[0] + r[2] <= 1200.0, "{r:?}");
}

#[test]
fn search_keeps_up_with_canvases() {
    let mut p = blank();
    writes(&mut p, "c");
    writes(&mut p, "Zebra crossing");
    key_of(&mut p, Key::Escape);
    looked_for(&mut p, "zebra");
    assert_eq!(canvases_found(&p).len(), 1, "what was just written is there");
    p.key(Key::Escape);
    let id = now(&p);
    p.rt.update(move |s, _| { s.rename_canvas(id, "Streets") });
    looked_for(&mut p, "streets");
    assert_eq!(canvases_found(&p)[0].1, None, "only its name says so");
    p.key(Key::Escape);
    rest(&mut p);
    p.click(&part("canvases"));
    press(&mut p, "canvases drop");
    looked_for(&mut p, "zebra");
    assert!(canvases_found(&p).is_empty());
}

#[test]
fn search_offers_canvases_of_other_spaces() {
    let mut p = open(TOWER);
    p.rt.update(|s, _| {
        let id = s.add_space("Studio");
        s.enter(sandstone::spaces::Within::Only(Some(id)));
    });
    p.frames(2);
    looked_for(&mut p, "extract duct");
    assert!(canvases_found(&p).is_empty());
    assert_eq!(p.rt.state.find.as_ref().unwrap().drawn_others, 1);
    let at = p.rt.elements().iter().find(|e| e.label.as_deref() == Some("Search all spaces")).and_then(|e| e.key.clone()).expect("a way to look further");
    p.click(&at);
    assert!(p.rt.state.saver.settle(Duration::from_secs(60)));
    p.frames(3);
    assert_eq!(canvases_found(&p).len(), 1);
}

#[test]
fn a_note_leads_back_to_its_canvas_as_it_was() {
    let mut p = open(TOWER);
    writes(&mut p, "n");
    writes(&mut p, "handrail");
    key_of(&mut p, Key::Enter);
    let (id, note) = things(&p).iter().find_map(|t| if let What::Note { note, .. } = t.what { Some((t.id, note)) } else { None }).expect("a note");
    key_of(&mut p, Key::Escape);
    // Somewhere else on it, and larger.
    p.rt.wheel(700.0, 500.0, -140.0);
    p.wait(1.0);
    rest(&mut p);
    select(&mut p, &[id]);
    p.wait(1.0);
    let was = rect(&p, &key(id));
    p.key(Key::Enter);
    p.frames(2);
    until(&mut p, "the note is open", |s| s.in_notes() && s.open.as_ref().map(|h| h.id) == Some(note));
    p.frames(3);
    // Over it first. Escape leads back to what was chosen.
    assert!(p.rt.state.peek.is_some());
    p.key(Key::Escape);
    rest(&mut p);
    assert_eq!((rect(&p, &key(id)), sel(&p)), (was, vec![id]));
    p.key(Key::Enter);
    p.frames(2);
    until(&mut p, "the note is open again", |s| s.in_notes() && s.open.as_ref().map(|h| h.id) == Some(note));
    p.frames(3);
    p.click("peek-whole");
    p.frames(3);
    let b = p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some("way-back")).unwrap();
    assert_eq!(b.label.as_deref(), Some("Back to Harbour Tower"));
    p.click("way-back");
    assert_eq!(rect(&p, &key(id)), was, "at once, where it was");
    rest(&mut p);
    p.wait(1.0);
    assert_eq!((now(&p), rect(&p, &key(id)), sel(&p)), (TOWER, was, vec![id]));
}

// Sizes.

fn near(a: [f32; 4], b: [f32; 4]) -> bool {
    a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1.5)
}

/// Pulls a side or a corner by this much on the canvas, with nothing to be level with.
fn pulls(p: &mut Page, id: u64, s: [i8; 2], by: [f32; 2]) {
    let (from, z) = (side(p, id, s), looks(p).cam.z);
    hold(p, Mods { ctrl: true, ..Mods::NONE });
    drag(p, from, (from.0 + by[0] * z, from.1 + by[1] * z));
    hold(p, Mods::NONE);
}

/// One of each that has a size, on the canvas of the building.
fn kinds(p: &Page) -> Vec<(&'static str, u64)> {
    let of = |f: fn(&What) -> bool| things(p).iter().find(|t| f(&t.what)).unwrap().id;
    vec![("shape", of(|w| matches!(w, What::Shape { .. }))), ("card", of(|w| matches!(w, What::Card { .. }))), ("note", of(|w| matches!(w, What::Note { .. }))), ("area", of(|w| matches!(w, What::Area { .. })))]
}

const SIDES: [[i8; 2]; 8] = [[-1, -1], [0, -1], [1, -1], [1, 0], [1, 1], [0, 1], [-1, 1], [-1, 0]];

#[test]
fn everything_gets_larger_at_every_side_and_corner_and_back() {
    let mut p = open(TOWER);
    for (kind, id) in kinds(&p) {
        select(&mut p, &[id]);
        let was = place(&p, id);
        for s in SIDES {
            // Away from its middle, so it grows. What is across stays where it is.
            pulls(&mut p, id, s, [40.0 * f32::from(s[0]), 40.0 * f32::from(s[1])]);
            let want = [was[0] - if s[0] < 0 { 40.0 } else { 0.0 }, was[1] - if s[1] < 0 { 40.0 } else { 0.0 }, was[2] + 40.0 * f32::from(s[0].abs()), was[3] + 40.0 * f32::from(s[1].abs())];
            let now = place(&p, id);
            assert!(near(now, want), "{kind} at {s:?}: {was:?} became {now:?}, not {want:?}");
            // It is the same on the disk, drawn as large, and still chosen.
            let kept = p.rt.state.saver.hand().things(TOWER).unwrap().into_iter().find(|t| t.id == id).unwrap();
            assert_eq!(kept.at().unwrap(), [now[0], now[1]], "{kind} at {s:?}");
            assert!(kept.own().is_none_or(|o| near([0.0, 0.0, o[0], o[1]], [0.0, 0.0, now[2], now[3]])));
            assert!((rect(&p, &key(id))[2] - now[2] * looks(&p).cam.z).abs() < 1.5);
            assert_eq!(sel(&p), [id]);
            undo(&mut p);
            assert!(near(place(&p, id), was), "{kind} at {s:?} after undo");
        }
    }
}

#[test]
fn nothing_is_made_smaller_than_what_is_in_it() {
    let mut p = open(TOWER);
    for (kind, id) in kinds(&p) {
        for s in [[1, 1], [-1, -1]] {
            select(&mut p, &[id]);
            let was = place(&p, id);
            pulls(&mut p, id, s, [-3000.0 * f32::from(s[0]), -3000.0 * f32::from(s[1])]);
            let now = place(&p, id);
            let thing = things(&p).into_iter().find(|t| t.id == id).unwrap();
            let least = thing.least(now[2]);
            assert!(now[2] >= least[0] - 1.0 && now[3] >= least[1] - 1.0 && now[2] < was[2], "{kind} {now:?} {least:?}");
            // The corner across from it stays, and it never turns inside out.
            let across = |r: [f32; 4]| [if s[0] > 0 { r[0] } else { r[0] + r[2] }, if s[1] > 0 { r[1] } else { r[1] + r[3] }];
            let (a, b) = (across(was), across(now));
            assert!((a[0] - b[0]).abs() <= 1.5 && (a[1] - b[1]).abs() <= 1.5, "{kind} at {s:?}: {was:?} {now:?}");
            undo(&mut p);
        }
    }
}

#[test]
fn the_usual_size_comes_back() {
    let mut p = open(TOWER);
    let id = kinds(&p)[0].1;
    select(&mut p, &[id]);
    let was = place(&p, id);
    assert!(!on_screen(&p, &part("usual")), "nothing to offer yet");
    pulls(&mut p, id, [-1, 1], [-120.0, 90.0]);
    // By the button over it.
    press(&mut p, "usual");
    assert_eq!(place(&p, id)[2..], was[2..]);
    assert!(!on_screen(&p, &part("usual")));
    // By two presses on a side of it.
    pulls(&mut p, id, [-1, 1], [-120.0, 90.0]);
    assert_ne!(place(&p, id)[2..], was[2..]);
    let q = side(&p, id, [-1, 0]);
    let q = (q.0, q.1 + 25.0);
    p.wait(0.8);
    p.rt.pointer_move(q.0, q.1);
    for _ in 0..2 { p.rt.pointer_down(q.0, q.1); p.rt.pointer_up(q.0, q.1); p.frames(1) }
    rest(&mut p);
    assert_eq!(place(&p, id)[2..], was[2..]);
    undo(&mut p);
    assert_ne!(place(&p, id)[2..], was[2..], "and that can be undone");
}

#[test]
fn it_becomes_as_large_as_the_one_beside_it() {
    let mut p = blank();
    for name in ["postg", "bun"] { writes(&mut p, "s"); writes(&mut p, name); key_of(&mut p, Key::Enter); key_of(&mut p, Key::Escape) }
    let ids: Vec<u64> = solid(&p).iter().map(|t| t.id).collect();
    select(&mut p, &[ids[0]]);
    pulls(&mut p, ids[0], [1, 1], [131.0, 77.0]);
    let large = place(&p, ids[0]);
    select(&mut p, &[ids[1]]);
    let (was, from, z) = (place(&p, ids[1]), side(&p, ids[1], [1, 1]), looks(&p).cam.z);
    // Three points short of it in both ways.
    drag(&mut p, from, (from.0 + (large[2] - was[2] - 3.0) * z, from.1 + (large[3] - was[3] - 3.0) * z));
    assert_eq!(place(&p, ids[1])[2..], large[2..]);
    assert_eq!(looks(&p).guides, 0, "the lines that said so are gone");
}

#[test]
fn shift_keeps_the_shape_alt_the_middle_and_escape_everything() {
    let mut p = open(TOWER);
    let id = kinds(&p)[0].1;
    select(&mut p, &[id]);
    let was = place(&p, id);
    let from = side(&p, id, [1, 1]);
    hold(&mut p, SHIFT);
    drag(&mut p, from, (from.0 + 150.0, from.1 + 5.0));
    hold(&mut p, Mods::NONE);
    let now = place(&p, id);
    assert!(now[2] > was[2] + 20.0 && (now[2] / now[3] - was[2] / was[3]).abs() < 0.05, "{was:?} {now:?}");
    undo(&mut p);
    hold(&mut p, Mods { alt: true, ctrl: true, ..Mods::NONE });
    drag(&mut p, from, (from.0 + 60.0, from.1 + 30.0));
    hold(&mut p, Mods::NONE);
    let now = place(&p, id);
    assert!(now[2] > was[2] + 20.0 && (now[0] + now[2] / 2.0 - was[0] - was[2] / 2.0).abs() <= 1.0, "{was:?} {now:?}");
    undo(&mut p);
    // Escape in the middle of it.
    p.wait(0.8);
    p.rt.pointer_move(from.0, from.1);
    p.rt.pointer_down(from.0, from.1);
    for i in 1..=5 { p.rt.pointer_move(from.0 + 20.0 * i as f32, from.1 + 10.0 * i as f32); p.frames(1) }
    assert_ne!(place(&p, id), was);
    p.key(Key::Escape);
    p.frames(1);
    assert_eq!(place(&p, id), was);
    p.rt.pointer_up(from.0 + 100.0, from.1 + 50.0);
    rest(&mut p);
    assert_eq!((place(&p, id), sel(&p)), (was, vec![id]));
}

#[test]
fn sizes_work_from_far_and_near_and_for_several() {
    let mut p = open(TOWER);
    // One that stays in the window from near.
    let id = things(&p).iter().find(|t| matches!(t.what, What::Card { .. })).unwrap().id;
    for key in ["-", "=", "=", "="] {
        select(&mut p, &[id]);
        p.key(Key::Text(key.into()));
        rest(&mut p);
        let was = place(&p, id);
        pulls(&mut p, id, [1, 1], [50.0, 30.0]);
        let now = place(&p, id);
        assert!(near(now, [was[0], was[1], was[2] + 50.0, was[3] + 30.0]), "at {}: {was:?} {now:?}", looks(&p).cam.z);
        undo(&mut p);
    }
    p.key(Key::Text("0".into()));
    rest(&mut p);
    // Two at once, at the corner of the box around them.
    let two: Vec<u64> = kinds(&p)[..2].iter().map(|x| x.1).collect();
    select(&mut p, &two);
    let was: Vec<[f32; 4]> = two.iter().map(|id| place(&p, *id)).collect();
    let end = [was[0][0].max(was[1][0]), was[0][1].max(was[1][1])];
    let end = [0, 1].map(|i| was.iter().map(|r| r[i] + r[i + 2]).fold(end[i], f32::max));
    let from = at(&p, end);
    hold(&mut p, Mods { ctrl: true, ..Mods::NONE });
    drag(&mut p, from, (from.0 + 80.0, from.1 + 60.0));
    hold(&mut p, Mods::NONE);
    for (id, was) in two.iter().zip(&was) { let now = place(&p, *id); assert!(now[2] > was[2] && now[3] > was[3], "{was:?} {now:?}") }
    undo(&mut p);
    for (id, was) in two.iter().zip(&was) { assert_eq!(place(&p, *id), *was) }
}

#[test]
fn an_icon_is_found_in_its_group_and_put_there() {
    let mut p = blank();
    writes(&mut p, "s");
    let tiles = |p: &Page| p.rt.elements().iter().filter(|e| e.key.as_ref().is_some_and(|k| k.contains(":shape ") || k.contains(":used "))).count();
    assert!(tiles(&p) > 50);
    p.click(&part("group"));
    p.frames(3);
    p.click(&part("group group Nature and food"));
    rest(&mut p);
    writes(&mut p, "coffee");
    assert!((1..20).contains(&tiles(&p)), "{}", tiles(&p));
    key_of(&mut p, Key::Enter);
    assert!(matches!(&things(&p)[0].what, What::Shape { key, name, .. } if key == "icon-coffee" && name == "Coffee"), "{:?}", things(&p));
}

#[test]
fn icons_stand_in_columns_also_in_the_last_line() {
    let mut p = page(sample::work());
    p.rt = sized(sample::work(), (390.0, 844.0));
    p.rt.state.phone.set(true);
    p.rt.update(|s, _| sandstone::phone::begin(s));
    shows(&mut p, 901);
    p.wait(0.8);
    p.click(&part("tool shape"));
    rest(&mut p);
    let of: Vec<[f32; 4]> = p.rt.elements().iter().filter(|e| !e.exiting && e.key.as_ref().is_some_and(|k| k.contains(":used "))).map(|e| e.rect).collect();
    assert_eq!(of.len(), 9, "nine are used on this canvas");
    let (first, last) = (of[0], of[8]);
    assert!(last[1] > of[7][1] + 10.0, "the last one is alone in its line: {of:?}");
    assert!((first[0] - last[0]).abs() < 1.0 && (first[2] - last[2]).abs() < 1.0, "it is under the first one: {first:?} {last:?}");
}

fn png(w: u32, h: u32) -> rune::ClipboardImage {
    let px: Vec<u8> = (0..w * h).flat_map(|i| [(i % 251) as u8, 90, 160, 255]).collect();
    rune::ClipboardImage::from_rgba(w, h, &px).unwrap()
}

/// The pictures on the open canvas: which file, what it is called, and where it is.
fn pictured(p: &Page) -> Vec<(u64, u64, String, [f32; 4])> {
    things(p).iter().filter_map(|t| if let What::Picture { file, name, at, size } = &t.what { Some((t.id, *file, name.clone(), [at[0], at[1], size[0], size[1]])) } else { None }).collect()
}

/// A picture that was pasted on a canvas did nothing, and nobody said why.
#[test]
fn a_picture_is_pasted_moved_and_undone() {
    use rune::ClipboardContent;
    let mut p = open(TOWER);
    let had = things(&p).len();
    p.rt.paste_content(ClipboardContent::new("").with_image(png(300, 200)));
    rest(&mut p);
    let [(id, file, name, r)] = &pictured(&p)[..] else { panic!("{:?}", pictured(&p)) };
    let (id, file, r) = (*id, *file, *r);
    assert_eq!((name.as_str(), r[2], r[3]), ("Picture", 300.0, 200.0), "as large as it is");
    assert_eq!(p.rt.state.saver.hand().file(file).unwrap(), png(300, 200).png(), "the file is on the disk");
    assert_eq!(sel(&p), [id], "it is chosen, so it can be moved at once");
    assert!(p.rt.elements().iter().any(|e| e.key.as_deref() == Some(&key(id)) && e.accessible_name.as_deref().or(e.label.as_deref()) == Some("Picture")));
    // In the middle of what is in sight.
    let (cam, there) = (looks(&p).cam, rect(&p, &key(id)));
    assert!(cam.z > 0.0 && there[0] > 300.0 && there[1] > 50.0 && there[0] + there[2] < p.rt.state.window.get().0, "{there:?}");
    // It is always as wide for its height, at every side and corner, and with others too.
    for s in SIDES {
        pulls(&mut p, id, s, [60.0 * f32::from(s[0]), 40.0 * f32::from(s[1])]);
        let now = place(&p, id);
        assert!(now[2] > r[2] + 30.0 && (now[2] / now[3] - 1.5).abs() < 0.02, "at {s:?}: {now:?}");
        undo(&mut p);
        assert!(near(place(&p, id), r), "at {s:?} after undo");
    }
    // Words that come with a picture of themselves are words.
    p.rt.paste_content(ClipboardContent::new("a cell").with_image(png(30, 20)));
    rest(&mut p);
    assert_eq!((pictured(&p).len(), things(&p).len()), (1, had + 2));
    undo(&mut p);
    undo(&mut p);
    assert_eq!(things(&p).len(), had);
    press(&mut p, "redo");
    assert_eq!(pictured(&p).len(), 1, "and it is there again");
}

/// From the files of a computer: where it was let go, and with a word about what is no picture.
#[test]
fn pictures_are_dropped_where_they_should_lie() {
    let dir = Dir::new("drop");
    std::fs::create_dir_all(&dir.0).unwrap();
    let put = |n: &str, b: &[u8]| { let f = dir.0.join(n); std::fs::write(&f, b).unwrap(); f };
    let (a, b, c) = (put("Yard.png", png(80, 60).png()), put("Coffee.jpg", &sample::photo("coffee")), put("Plan.pdf", b"%PDF"));
    let mut p = blank();
    let page = rect(&p, "plug-canvas.sandstone-page:stage page page");
    let at = (page[0] + 500.0, page[1] + 300.0);
    p.rt.drag_files(vec![a.clone(), b.clone()], Some(at));
    p.frames(1);
    p.rt.drag_files_to(Some(at));
    p.frames(3);
    p.rt.drop_files(vec![a, b, c], Some(at));
    rest(&mut p);
    let all = pictured(&p);
    assert_eq!(all.iter().map(|x| x.2.as_str()).collect::<Vec<_>>(), ["Yard.png", "Coffee.jpg"]);
    assert_eq!(toast(&p), "\u{201c}Plan.pdf\u{201d} can\u{2019}t be shown as a picture");
    assert!(all[1].3[2].max(all[1].3[3]) <= 480.0, "a large one fits in sight: {all:?}");
    let b = [all[0].3[0], all[1].3[0] + all[1].3[2]];
    let mid = looks(&p).cam.over([(b[0] + b[1]) / 2.0, all[1].3[1] + all[1].3[3] / 2.0]);
    assert!((mid[0] - 500.0).abs() < 3.0 && (mid[1] - 300.0).abs() < 3.0, "{mid:?}");
}
