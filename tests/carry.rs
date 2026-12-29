//! Moving parts of a note.

mod common;

use common::*;
use rune::{Key, Mods};
use sandstone::doc::{Data, Kind, Pos, Sel};
use sandstone::pictures::{Pic, Width};
use sandstone::tables;

const ALT_SHIFT: Mods = Mods { alt: true, shift: true, ..Mods::NONE };

fn words(p: &Page) -> Vec<String> {
    p.rt.state.doc.data()[1..].iter().map(|d| d.text.clone()).collect()
}

fn lines(n: &[&str]) -> Vec<Data> {
    n.iter().map(|w| text(w)).collect()
}

fn id(p: &Page, i: usize) -> u64 {
    p.rt.state.doc.blocks()[i].id
}

/// Drags the handle of block `i` to beside block `to`: above it, or below.
fn drag(p: &mut Page, i: usize, to: usize, below: bool) {
    let a = p.rt.find(&format!("move{:x}", id(p, i))).expect("it has a handle");
    let r = p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(sandstone::editor::row_key(id(p, to)).as_str())).unwrap().rect;
    let y = if below { r[1] + r[3] - 2.0 } else { r[1] + 2.0 };
    p.rt.pointer_move(a.0, a.1);
    p.rt.pointer_down(a.0, a.1);
    for k in 1..=10 {
        p.rt.pointer_move(a.0, a.1 + (y - a.1) * k as f32 / 10.0);
        p.frames(2);
    }
    assert!(p.rt.state.carry.is_some());
    p.rt.pointer_up(a.0, y);
    p.frames(3);
    assert!(p.rt.state.carry.is_none());
}

#[test]
fn the_handle_takes_a_line_up_and_down() {
    let mut p = page(lines(&["a", "b", "c", "d"]), 1);
    drag(&mut p, 1, 3, true);
    assert_eq!(words(&p), ["b", "c", "a", "d"]);
    drag(&mut p, 4, 1, false);
    assert_eq!(words(&p), ["d", "b", "c", "a"], "above the first line, never above the title");
    p.ctrl('z').frames(1);
    p.ctrl('z').frames(1);
    assert_eq!(words(&p), ["a", "b", "c", "d"]);
    drag(&mut p, 2, 2, true);
    assert_eq!(words(&p), ["a", "b", "c", "d"], "back where it was");
    assert!(!p.rt.state.doc.can_undo(), "and nothing to undo");
}

#[test]
fn a_long_note_scrolls_while_a_line_is_dragged() {
    let mut p = page((0..200).map(|n| text(&format!("line {n}"))).collect(), 1);
    let a = p.rt.find(&format!("move{:x}", id(&p, 1))).unwrap();
    p.rt.pointer_down(a.0, a.1);
    p.rt.pointer_move(a.0, 400.0);
    p.frames(2);
    p.rt.pointer_move(a.0, 800.0);
    p.frames(240);
    p.rt.pointer_move(a.0, 500.0);
    p.frames(3);
    p.rt.pointer_up(a.0, 500.0);
    p.frames(3);
    let at = words(&p).iter().position(|w| w == "line 0").unwrap();
    assert!(at > 25, "it went only to {at}");
    p.ctrl('z').frames(1);
    assert_eq!(words(&p)[0], "line 0");
}

#[test]
fn escape_puts_it_back() {
    let mut p = page(lines(&["a", "b", "c"]), 1);
    let a = p.rt.find(&format!("move{:x}", id(&p, 1))).unwrap();
    p.rt.pointer_down(a.0, a.1);
    p.rt.pointer_move(a.0, a.1 + 90.0);
    p.frames(3);
    assert!(p.rt.state.hand.is_some());
    p.key(Key::Escape).frames(2);
    assert!(p.rt.state.hand.is_none() && p.rt.state.carry.is_none());
    p.rt.pointer_up(a.0, a.1 + 90.0);
    p.frames(2);
    assert_eq!(words(&p), ["a", "b", "c"]);
}

#[test]
fn everything_selected_goes_together() {
    let mut p = page(lines(&["a", "b", "c", "d"]), 1);
    let (from, to) = (id(&p, 1), id(&p, 2));
    p.rt.state.doc.select(Sel { anchor: Pos { id: from, at: 1 }, head: Pos { id: to, at: 0 } }, false);
    p.rt.invalidate();
    p.frames(2);
    drag(&mut p, 2, 4, true);
    assert_eq!(words(&p), ["c", "d", "a", "b"]);
    p.key(Key::Backspace);
    assert_eq!(words(&p), ["c", "d", "ab"], "and is still selected");
}

#[test]
fn an_item_takes_what_is_under_it() {
    let list = |l, w: &str| Data::new(Kind::Bullet(l), w);
    let mut p = page(vec![list(0, "a"), list(1, "a1"), list(2, "a11"), list(0, "b"), list(1, "b1"), text("end")], 1);
    p.press(Key::Down, ALT_SHIFT);
    assert_eq!(words(&p), ["b", "b1", "a", "a1", "a11", "end"], "over the next item and all that is under it");
    p.press(Key::Up, ALT_SHIFT);
    assert_eq!(words(&p), ["a", "a1", "a11", "b", "b1", "end"]);
    p.press(Key::Up, ALT_SHIFT);
    assert_eq!(words(&p)[0], "a", "the title is above");
    p.typed("x");
    assert!(words(&p)[0].contains('x'), "the caret went with it");
}

#[test]
fn a_table_moves_whole_and_nothing_lands_in_one() {
    let row = |a: &str, b: &str| vec![text(a), text(b)];
    let mut b = vec![text("one")];
    b.extend(tables::table(vec![row("h", "i"), row("j", "k"), row("l", "m")]));
    b.push(text("two"));
    let mut p = page(b, 1);
    drag(&mut p, 1, 4, true);
    let at = words(&p).iter().position(|w| w == "one").unwrap();
    assert!(at == 0 || at == 6, "{:?}", words(&p));
    let mut p = page([lines(&["one"]), tables::table(vec![row("h", "i"), row("j", "k")]), lines(&["two"])].concat(), 6);
    p.press(Key::Up, ALT_SHIFT);
    assert_eq!(words(&p), ["one", "two", "h", "i", "j", "k"]);
    p.key(Key::Down).frames(2);
    p.press(Key::Up, ALT_SHIFT);
    assert_eq!(words(&p), ["one", "h", "i", "j", "k", "two"], "from inside, the table goes");
}

#[test]
fn a_picture_is_dragged_by_itself() {
    let pic = Data::new(Kind::Picture(Pic { file: 5, w: 200, h: 80, width: Width::Page }), "");
    let mut p = page(vec![text("a"), pic, text("b"), text("c")], 1);
    let a = p.rt.find(&format!("pic{:x}", id(&p, 2))).unwrap();
    let b = p.point(4, 0);
    p.rt.pointer_down(a.0, a.1);
    for k in 1..=10 {
        p.rt.pointer_move(a.0, a.1 + (b.1 + 8.0 - a.1) * k as f32 / 10.0);
        p.frames(2);
    }
    p.rt.pointer_up(a.0, b.1 + 8.0);
    p.frames(3);
    assert!(matches!(p.rt.state.doc.blocks()[4].kind, Kind::Picture(_)), "{:?}", p.body());
    p.click(&format!("pic{:x}", id(&p, 4)));
    p.press(Key::Up, ALT_SHIFT).frames(2);
    assert!(matches!(p.rt.state.doc.blocks()[3].kind, Kind::Picture(_)));
    assert_eq!(p.rt.state.picked, Some(id(&p, 3)), "it stays picked");
}

#[test]
fn a_click_on_the_handle_selects_the_line() {
    let mut p = page(lines(&["first line", "second"]), 2);
    p.click(&format!("move{:x}", id(&p, 1)));
    p.frames(2);
    p.typed("x");
    assert_eq!(words(&p), ["x", "second"]);
}

#[test]
fn random_moves_lose_nothing() {
    from_all(&[11], moves_lose_nothing);
}

fn moves_lose_nothing(seed: u64) {
    let mut seed = seed;
    let mut rnd = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    for _ in 0..60 {
        let mut b = Vec::new();
        for n in 0..12 {
            match rnd(4) {
                0 => b.push(text(&format!("t{n}"))),
                1 | 2 => b.push(Data::new(Kind::Bullet(rnd(4) as u8), format!("l{n}"))),
                _ => b.extend(tables::table((0..1 + rnd(3)).map(|r| vec![text(&format!("c{n}{r}")), text("")]).collect())),
            }
        }
        let mut p = page(b, 1);
        let start = p.rt.state.doc.data();
        let mut all: Vec<_> = start.iter().map(|d| (d.id, d.text.clone())).collect();
        all.sort();
        for _ in 0..40 {
            let d = &mut p.rt.state.doc;
            let n = d.len();
            if rnd(3) == 0 {
                let ids = [d.blocks()[rnd(n)].id, d.blocks()[rnd(n)].id];
                d.select(Sel { anchor: Pos { id: ids[0], at: 0 }, head: Pos { id: ids[1], at: 0 } }, false);
            }
            let r = d.moving(1 + rnd(n - 1));
            d.carry(r, rnd(n + 1), 0.0);
            let now = d.data();
            assert_eq!(now[0].kind, Kind::Title);
            assert_eq!(tables::whole(now.clone()).iter().map(|d| d.kind).collect::<Vec<_>>(), now.iter().map(|d| d.kind).collect::<Vec<_>>(), "a table broke");
            let mut left: Vec<_> = now.iter().map(|d| (d.id, d.text.clone())).collect();
            left.sort();
            assert_eq!(left, all);
        }
        while p.rt.state.doc.can_undo() {
            p.rt.state.doc.undo();
        }
        assert_eq!(p.rt.state.doc.data().iter().map(|d| d.id).collect::<Vec<_>>(), start.iter().map(|d| d.id).collect::<Vec<_>>());
    }
}

#[test]
fn a_quick_drop_lands_where_it_was_let_go() {
    // On a busy computer the last move and letting go are in one frame, and nothing was drawn between them.
    for calm in 0..4 {
        let mut p = page(lines(&["a", "b", "c", "d", "e"]), 1);
        let a = p.rt.find(&format!("move{:x}", id(&p, 1))).unwrap();
        let y = |p: &Page, i: usize| {
            let r = p.rt.elements().into_iter().find(|e| e.key.as_deref() == Some(sandstone::editor::row_key(id(p, i)).as_str())).unwrap().rect;
            r[1] + r[3] - 2.0
        };
        let (near, far) = (y(&p, 2), y(&p, 5));
        p.rt.pointer_down(a.0, a.1);
        p.rt.pointer_move(a.0, near - 8.0);
        p.frames(3);
        p.rt.pointer_move(a.0, near);
        p.frames(calm);
        p.rt.pointer_move(a.0, far);
        p.rt.pointer_up(a.0, far);
        p.frames(6);
        assert_eq!(words(&p), ["b", "c", "d", "e", "a"], "with {calm} frames before the last move");
        assert!(p.rt.state.carry.is_none() && p.rt.state.hand.is_none());
    }
}
