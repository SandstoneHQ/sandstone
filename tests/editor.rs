mod common;

use common::*;
use rune::{Key, Mark, Mods};
use sandstone::doc::{Data, Kind};

fn marks(p: &Page, i: usize) -> Vec<(usize, usize, Mark)> {
    p.rt.state.doc.blocks()[i].edit.marks().iter().map(|m| (m.start, m.end, m.mark.clone())).collect()
}

#[test]
fn a_note_is_written_from_the_title_down() {
    let mut p = page(vec![text("")], 0);
    p.typed(" one\nFirst line.\nSecond line.");
    assert_eq!(p.rt.state.doc.title(), "Title one");
    assert_eq!(p.body(), ["p|First line.", "p|Second line.", "p|"]);
    assert_eq!(p.caret(), (2, 12));
    assert!(p.focus_agrees());
}

#[test]
fn line_starts_become_blocks() {
    for (typed, want) in [
        ("# Big", vec!["h2|Big"]),
        ("### Small", vec!["h3|Small"]),
        ("- a\nb", vec!["ul0|a", "ul0|b"]),
        ("1. a\nb", vec!["ol0|a", "ol0|b"]),
        ("[] a\nb", vec!["todo0|a", "todo0|b"]),
        ("- [ ] a", vec!["todo0|a"]),
        ("> said", vec!["quote|said"]),
        ("```x\ny", vec!["code|x\ny"]),
        ("---after", vec!["rule|", "p|after"]),
        // Not at the start of a paragraph, so just words.
        ("a - b", vec!["p|a - b"]),
    ] {
        let mut p = page(vec![text("")], 1);
        p.typed(typed);
        assert_eq!(p.body(), want, "{typed:?}");
        assert!(p.focus_agrees(), "{typed:?}");
    }
}

#[test]
fn a_shorthand_can_be_taken_back() {
    let mut p = page(vec![text("")], 1);
    p.typed("# ");
    assert_eq!(p.body(), ["h2|"]);
    p.ctrl('z');
    assert_eq!(p.body(), ["p|# "]);
}

/// As in Markdown, and only when both signs belong to the words between them.
#[test]
fn signs_around_words_make_them_bold() {
    let of = |typed: &str| {
        let mut p = page(vec![text("")], 1);
        p.typed(typed);
        (p.body().join(" "), marks(&p, 1))
    };
    let high = Mark::Color(sandstone::doc::HIGHLIGHT.into());
    assert_eq!(of("a **bold** b"), ("p|a bold b".into(), vec![(2, 6, Mark::Bold)]));
    assert_eq!(of("*šta* b"), ("p|šta b".into(), vec![(0, 4, Mark::Italic)]));
    assert_eq!(of("(_so_)"), ("p|(so)".into(), vec![(1, 3, Mark::Italic)]));
    assert_eq!(of("~~old~~ new"), ("p|old new".into(), vec![(0, 3, Mark::Strike)]));
    assert_eq!(of("==here== b"), ("p|here b".into(), vec![(0, 4, high)]));
    assert_eq!(of("run `ls -a` now"), ("p|run ls -a now".into(), vec![(4, 9, Mark::Code)]));
    for same in ["2 * 3 * 4", "5*3*2", "one_two_", "a ** b **", "****", "a == b == c", "https://a.example/_b_/", "**not yet*", "__init__", "- "] {
        let (words, on) = of(&format!("x {same} y"));
        assert_eq!((words, on), (format!("p|x {same} y"), Vec::new()));
    }
    // In code they are code.
    let mut p = page(vec![text("")], 1);
    p.typed("```**a** `b`");
    assert!(p.body()[0].ends_with("**a** `b`") && marks(&p, 1).is_empty());
    // Taken back, they are there as they were typed, and stay.
    let mut p = page(vec![text("")], 1);
    p.typed("**bold**").ctrl('z');
    assert_eq!((p.body(), marks(&p, 1)), (vec!["p|**bold**".to_owned()], Vec::new()));
    p.typed(" and");
    assert_eq!((p.body(), marks(&p, 1)), (vec!["p|**bold** and".to_owned()], Vec::new()));
}

#[test]
fn return_splits_and_backspace_joins() {
    let mut p = page(vec![text("Hello world")], 1);
    for _ in 0..6 {
        p.key(Key::Left);
    }
    p.key(Key::Enter);
    assert_eq!(p.body(), ["p|Hello", "p| world"]);
    assert_eq!(p.caret(), (2, 0));
    p.key(Key::Backspace);
    assert_eq!(p.body(), ["p|Hello world"]);
    assert_eq!(p.caret(), (1, 5));
    p.key(Key::Enter).key(Key::Left).key(Key::Delete);
    assert_eq!(p.body(), ["p|Hello world"]);
}

#[test]
fn return_and_backspace_leave_a_list_one_step_at_a_time() {
    let mut p = page(vec![Data::new(Kind::Bullet(0), "a")], 1);
    p.key(Key::Enter).key(Key::Tab).typed("b\n");
    assert_eq!(p.body(), ["ul0|a", "ul1|b", "ul1|"]);
    p.key(Key::Enter);
    assert_eq!(p.body(), ["ul0|a", "ul1|b", "ul0|"]);
    p.key(Key::Enter);
    assert_eq!(p.body(), ["ul0|a", "ul1|b", "p|"]);
    p.key(Key::Backspace).key(Key::Home).key(Key::Backspace).key(Key::Backspace);
    assert_eq!(p.body(), ["ul0|a", "p|b"]);
    // An item can't be two levels deeper than the one above it.
    p.key(Key::Up).key(Key::Tab);
    assert_eq!(p.body(), ["ul0|a", "p|b"]);
}

#[test]
fn a_ticked_item_can_be_followed_and_left() {
    let mut p = page(vec![Data::new(Kind::Todo { level: 0, done: true, plan: sandstone::plan::Plan::NONE }, "a")], 1);
    p.key(Key::Enter);
    assert_eq!(p.body(), ["done0|a", "todo0|"]);
    p.key(Key::Enter);
    assert_eq!(p.body(), ["done0|a", "p|"]);
}

#[test]
fn a_checkbox_ticks_with_the_mouse_and_the_keyboard() {
    let mut p = page(vec![Data::new(Kind::Todo { level: 0, done: false, plan: sandstone::plan::Plan::NONE }, "a")], 1);
    let key = format!("t{:x}", p.rt.state.doc.blocks()[1].id);
    let (x, y) = p.rt.find(&key).unwrap();
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    p.frames(1);
    assert_eq!(p.body(), ["done0|a"]);
    p.press(Key::Enter, CTRL);
    assert_eq!(p.body(), ["todo0|a"]);
    p.ctrl('z').ctrl('z');
    assert_eq!(p.body(), ["todo0|a"]);
}

#[test]
fn bold_italic_and_links() {
    let mut p = page(vec![text("plain words here")], 1);
    p.key(Key::Home);
    for _ in 0..5 {
        p.press(Key::Right, SHIFT);
    }
    p.ctrl('b').ctrl('i');
    assert_eq!(marks(&p, 1), [(0, 5, Mark::Bold), (0, 5, Mark::Italic)]);
    p.ctrl('b');
    assert_eq!(marks(&p, 1), [(0, 5, Mark::Italic)]);
    // Ctrl K, an address without its https, Return.
    p.ctrl('k');
    p.typed("example.com/a\n");
    p.frames(2);
    assert!(marks(&p, 1).contains(&(0, 5, Mark::Link("https://example.com/a".into()))), "{:?}", marks(&p, 1));
    assert!(p.rt.state.link.is_none() && p.focus_agrees());
    p.ctrl('z').ctrl('z').ctrl('z').ctrl('z');
    assert_eq!(marks(&p, 1), []);
}

#[test]
fn bold_with_nothing_selected_is_for_the_next_words() {
    let mut p = page(vec![text("a ")], 1);
    p.ctrl('b').typed("bc");
    assert_eq!(p.body(), ["p|a bc"]);
    assert_eq!(marks(&p, 1), [(2, 4, Mark::Bold)]);
}

#[test]
fn an_address_pasted_over_words_links_them() {
    let mut p = page(vec![text("see this")], 1);
    for _ in 0..4 {
        p.press(Key::Left, SHIFT);
    }
    p.rt.paste("https://example.com/x");
    p.frames(1);
    assert_eq!(p.body(), ["p|see this"]);
    assert_eq!(marks(&p, 1), [(4, 8, Mark::Link("https://example.com/x".into()))]);
}

#[test]
fn only_web_and_mail_links_are_made() {
    use sandstone::editor::address;
    assert_eq!(address("example.com").as_deref(), Some("https://example.com"));
    assert_eq!(address(" mailto:a@example.com ").as_deref(), Some("mailto:a@example.com"));
    for bad in ["javascript:alert(1)", "file:///etc/passwd", "two words.com", "word", "data:text/html,x.y", ""] {
        assert_eq!(address(bad), None, "{bad:?}");
    }
}

#[test]
fn typing_is_undone_in_runs_and_redone() {
    let mut p = page(vec![text("")], 1);
    p.typed("first");
    p.wait(1.2);
    p.typed(" second");
    p.ctrl('z');
    assert_eq!(p.body(), ["p|first"]);
    p.ctrl('z');
    assert_eq!(p.body(), ["p|"]);
    p.press(Key::Command('z'), CTRL_SHIFT).ctrl('y');
    assert_eq!(p.body(), ["p|first second"]);
    assert_eq!(p.caret(), (1, 12));
    // Something new after an undo ends the redo.
    p.ctrl('z').typed("!").ctrl('y');
    assert_eq!(p.body(), ["p|first!"]);
}

#[test]
fn undo_goes_back_across_blocks_to_the_start() {
    let mut p = page(vec![text("")], 1);
    p.typed("# Plan\n- one\ntwo\n\nend");
    let end = p.body();
    let mut n = 0;
    while p.rt.state.doc.can_undo() {
        p.ctrl('z');
        n += 1;
        assert!(n < 50 && p.focus_agrees());
    }
    assert_eq!(p.body(), ["p|"]);
    while p.rt.state.doc.can_redo() {
        p.ctrl('y');
    }
    assert_eq!(p.body(), end);
}

#[test]
fn arrows_cross_blocks_and_skip_a_rule() {
    let mut p = page(vec![text("one"), Data::new(Kind::Rule, ""), text("two")], 1);
    p.key(Key::Right);
    assert_eq!(p.caret(), (3, 0));
    p.key(Key::Left);
    assert_eq!(p.caret(), (1, 3));
    p.key(Key::Down);
    p.frames(1);
    assert_eq!(p.caret(), (3, 3));
    p.key(Key::Up);
    p.frames(1);
    assert_eq!(p.caret(), (1, 3));
    p.press(Key::Home, CTRL);
    assert_eq!(p.caret(), (0, 0));
    p.press(Key::End, CTRL);
    assert_eq!(p.caret(), (3, 3));
    assert!(p.focus_agrees());
}

#[test]
fn down_keeps_its_column_through_a_short_line() {
    let long = "a line that is long enough to have a column of its own";
    let mut p = page(vec![text(long), text("x"), text(long)], 1);
    p.key(Key::Home);
    for _ in 0..20 {
        p.key(Key::Right);
    }
    for _ in 0..2 {
        p.key(Key::Down);
        p.frames(1);
    }
    let (i, at) = p.caret();
    assert_eq!(i, 3);
    assert!((19..=21).contains(&at), "column 20 became {at}");
}

#[test]
fn a_selection_over_blocks_is_typed_over() {
    let mut p = page(vec![text("one"), text("two"), text("tooth")], 1);
    p.key(Key::Left);
    p.press(Key::Down, SHIFT).press(Key::Down, SHIFT);
    p.frames(2);
    assert_eq!(p.selected(), Some(((1, 2), (3, 2))));
    p.typed("X");
    assert_eq!(p.body(), ["p|onXoth"]);
    assert_eq!(p.caret(), (1, 3));
    assert!(p.focus_agrees());
    p.ctrl('z');
    assert_eq!(p.body(), ["p|one", "p|two", "p|tooth"]);
    assert_eq!(p.selected(), Some(((1, 2), (3, 2))));
}

#[test]
fn the_input_method_types_over_a_selection_too() {
    let mut p = page(vec![text("one"), text("two")], 1);
    p.press(Key::Home, SHIFT);
    p.ctrl('a').commit("日本");
    assert_eq!(p.rt.state.doc.title(), "日本");
    assert_eq!(p.body(), Vec::<String>::new());
    p.commit("語");
    assert_eq!(p.rt.state.doc.title(), "日本語");
}

#[test]
fn shift_arrows_can_go_back_to_where_they_began() {
    let mut p = page(vec![text("one"), text("two")], 1);
    p.press(Key::Right, SHIFT).press(Key::Right, SHIFT);
    assert_eq!(p.selected(), Some(((1, 3), (2, 1))));
    p.press(Key::Left, SHIFT).press(Key::Left, SHIFT);
    p.press(Key::Left, SHIFT);
    assert_eq!(p.selected(), Some(((1, 2), (1, 3))));
    assert!(p.focus_agrees());
    p.press(Key::Right, SHIFT).press(Key::Right, SHIFT).key(Key::Right);
    assert_eq!(p.caret(), (2, 0));
}

#[test]
fn the_mouse_selects_across_blocks() {
    let mut p = page(vec![text("first block"), text("second block"), text("third block")], 1);
    let (from, to, back) = (p.point(1, 6), p.point(3, 5), p.point(1, 2));
    p.rt.pointer_down(from.0, from.1);
    p.frames(1);
    p.rt.pointer_move(to.0, to.1);
    p.frames(2);
    assert_eq!(p.selected(), Some(((1, 6), (3, 5))));
    p.rt.pointer_up(to.0, to.1);
    p.frames(1);
    assert_eq!(p.selected(), Some(((1, 6), (3, 5))));
    p.key(Key::Backspace);
    assert_eq!(p.body(), ["p|first  block"]);
    p.ctrl('z');
    // Out and back again is a selection inside the one block.
    p.rt.pointer_down(from.0, from.1);
    p.rt.pointer_move(to.0, to.1);
    p.frames(2);
    p.rt.pointer_move(back.0, back.1);
    p.frames(2);
    p.rt.pointer_up(back.0, back.1);
    p.frames(1);
    assert_eq!(p.selected(), Some(((1, 2), (1, 6))));
    // A click lets go.
    p.rt.pointer_down(to.0, to.1);
    p.rt.pointer_up(to.0, to.1);
    p.frames(1);
    assert_eq!(p.caret(), (3, 5));
}

#[test]
fn copy_and_paste_keep_blocks_and_marks() {
    let bold = text("some bold words").marked(vec![rune::MarkRange::new(5..9, Mark::Bold)]);
    let mut p = page(vec![Data::new(Kind::Heading, "Head"), bold, Data::new(Kind::Todo { level: 0, done: true, plan: sandstone::plan::Plan::NONE }, "done"),
        Data::new(Kind::Number(0), "n"), Data::new(Kind::Code, "a\n  b"), text("")], 6);
    p.ctrl('a').ctrl('c');
    p.press(Key::End, CTRL).ctrl('v');
    p.frames(3);
    let b = p.body();
    assert_eq!(b[..6], ["h2|Head", "p|some bold words", "done0|done", "ol0|n", "code|a\n  b", "h2|Title"]);
    assert_eq!(b[6..11], b[..5]);
    assert_eq!(marks(&p, 8), [(5, 9, Mark::Bold)]);
    assert!(p.clip.content().unwrap().text().starts_with("Title\n\nHead\n\nsome bold words\n\n- [x] done\n1. n"));
    p.ctrl('z');
    assert_eq!(p.body().len(), 6);
}

#[test]
fn cut_takes_a_selection_over_blocks() {
    let mut p = page(vec![text("one"), text("two")], 1);
    p.press(Key::Right, SHIFT).press(Key::Right, SHIFT).ctrl('x');
    p.frames(1);
    assert_eq!(p.body(), ["p|onewo"]);
    assert!(p.focus_agrees());
}

#[test]
fn html_from_elsewhere_becomes_blocks() {
    let mut p = page(vec![text("before after")], 1);
    for _ in 0..5 {
        p.key(Key::Left);
    }
    p.paste_html("<p>one <b>two</b></p><h1>Head</h1><ul><li>a<ul><li>b</li></ul></li></ul><script>x()</script><p>last <a href='https://example.com'>link</a></p>", "x");
    assert_eq!(p.body(), ["p|before one two", "h2|Head", "ul0|a", "ul1|b", "p|last linkafter"]);
    assert_eq!(marks(&p, 1), [(11, 14, Mark::Bold)]);
    assert_eq!(p.caret(), (5, 9));
    p.ctrl('z');
    assert_eq!(p.body(), ["p|before after"]);
}

#[test]
fn plain_text_pastes_as_lines_with_their_markdown() {
    let mut p = page(vec![text("")], 1);
    p.rt.paste("intro\n\n# Head\n- a\n  - b\n1. n\n- [x] t\n```\nlet x;\n```\n");
    p.frames(1);
    assert_eq!(p.body(), ["p|intro", "h2|Head", "ul0|a", "ul1|b", "ol0|n", "done0|t", "code|let x;"]);
}

/// What an agent answers is copied as Markdown, and the stars were left in the note.
#[test]
fn pasted_markdown_is_read_inside_of_lines_too() {
    let link = |to: &str| Mark::Link(to.into());
    let of = |words: &str| { let mut p = page(vec![text("")], 1); p.rt.paste(words); p.frames(1); p };
    let p = of("## The *plan*\n- **First:** do `a_b * c` and [look](https://a.example/b_c_(d))\n- 2 * 3 * 4, one_two_three, <name>, C:\\dir\\_x\n\n| **Name** | Cost |\n|---|---|\n| ~~Old~~ | 3 |");
    assert_eq!(p.body()[..3], ["h2|The plan", "ul0|First: do a_b * c and look", "ul0|2 * 3 * 4, one_two_three, <name>, C:\\dir\\_x"]);
    assert_eq!(marks(&p, 1), [(4, 8, Mark::Italic)]);
    assert_eq!(marks(&p, 2), [(0, 6, Mark::Bold), (10, 17, Mark::Code), (22, 26, link("https://a.example/b_c_(d)"))]);
    assert!(marks(&p, 3).is_empty());
    let b = p.rt.state.doc.blocks();
    assert_eq!(b[4..].iter().take(4).map(|b| b.edit.text.to_string()).collect::<Vec<_>>(), ["Name", "Cost", "Old", "3"]);
    // One line, into a sentence. And a picture or a place that isn't on the web is left alone.
    assert_eq!(of("so **very** good").body(), ["p|so very good"]);
    for same in ["![a](https://a.example/b.png)", "[a](b.md)", "[a](javascript:b)", "def f(*args, **kwargs):"] { assert_eq!(of(same).body(), [format!("p|{same}")]) }
    // Without formatting, every sign is there.
    let mut p = page(vec![text("")], 1);
    assert_eq!(sandstone::clip::from_plain("so **very** good")[0].text, "so **very** good");
    p.typed("[look](https://a.example/b) b");
    assert_eq!((p.body(), marks(&p, 1)), (vec!["p|look b".to_owned()], vec![(0, 4, link("https://a.example/b"))]));
}

#[test]
fn code_keeps_its_lines_and_two_returns_leave_it() {
    let mut p = page(vec![Data::new(Kind::Code, "")], 1);
    p.typed("if a\n");
    p.key(Key::Tab).typed("b\nc");
    assert_eq!(p.body(), ["code|if a\n    b\n    c"]);
    p.rt.paste("# not a heading\nx");
    p.frames(1);
    assert_eq!(p.body(), ["code|if a\n    b\n    c# not a heading\nx"]);
    p.typed("\n\nout");
    assert_eq!(p.body(), ["code|if a\n    b\n    c# not a heading\nx", "p|out"]);
}

#[test]
fn kinds_change_with_ctrl_alt_and_a_digit() {
    let mut p = page(vec![text("a"), text("b")], 1);
    let ca = Mods { alt: true, ..CTRL };
    p.press(Key::Right, SHIFT).press(Key::Text("5".into()), ca);
    assert_eq!(p.body(), ["ul0|a", "ul0|b"]);
    p.press(Key::Text("5".into()), ca);
    assert_eq!(p.body(), ["p|a", "p|b"]);
    p.press(Key::Text("1".into()), ca);
    assert_eq!(p.body(), ["h2|a", "h2|b"]);
}

#[test]
fn shift_return_is_a_line_in_the_same_block() {
    let mut p = page(vec![text("a")], 1);
    p.press(Key::Enter, SHIFT).typed("b");
    assert_eq!(p.body(), ["p|a\nb"]);
    p.ctrl('z').ctrl('z');
    assert_eq!(p.body(), ["p|a"]);
}

#[test]
fn numbers_count_past_what_is_nested_in_them() {
    let n = |l| Data::new(Kind::Number(l), "x");
    let p = page(vec![n(0), n(1), n(1), n(0), text("-"), n(0)], 1);
    let d = &p.rt.state.doc;
    let got: Vec<usize> = [1, 2, 3, 4, 6].iter().map(|i| d.number(*i)).collect();
    assert_eq!(got, [1, 1, 2, 2, 1]);
}

#[test]
fn the_caret_is_in_view_after_a_long_jump() {
    let mut p = page((0..400).map(|i| text(&format!("Paragraph {i}, with some words in it."))).collect(), 1);
    p.press(Key::End, CTRL);
    p.wait(0.5);
    p.typed("!");
    p.wait(0.3);
    assert!(p.body()[399].ends_with("it.!"));
    let key = sandstone::editor::field_key(p.rt.state.doc.blocks()[400].id);
    let [_, y, _, h] = p.rt.text_line(&key, 0).expect("the last block is laid out").rect;
    assert!(y >= 0.0 && y + h <= 820.0, "the last line is at {y}");
    p.press(Key::Home, CTRL);
    p.wait(0.5);
    p.typed("A");
    assert_eq!(p.rt.state.doc.title(), "ATitle");
    // Thirty times down, and the caret never leaves the window.
    for _ in 0..30 {
        p.key(Key::Down);
        p.frames(2);
        let (i, at) = p.caret();
        let key = sandstone::editor::field_key(p.rt.state.doc.blocks()[i].id);
        let [_, y, _, h] = p.rt.text_line(&key, at).expect("the caret's block is laid out").rect;
        assert!(y >= -1.0 && y + h <= 821.0, "block {i} is at {y}");
    }
    assert_eq!(p.caret().0, 30);
}

/// Thousands of made-up keys: the note never breaks its own rules, and undo always gets back.
#[test]
fn random_editing_holds_together() {
    from_all(&[7], editing_holds_together);
}

fn editing_holds_together(seed: u64) {
    let mut seed = seed;
    let mut rnd = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    for round in 0..12 {
        let mut p = page(sandstone::sample::brief().split_off(1), 1);
        let start = p.rt.state.doc.data();
        for step in 0..250 {
            let mods = if rnd(3) == 0 { SHIFT } else { Mods::NONE };
            let what = rnd(16);
            let last = format!("{what} with {mods:?} from {:?}", p.selected());
            match what {
                0..=4 => { p.typed(["a", " ", "\u{e9}", "- ", "日"][rnd(5) as usize]); }
                5 => { p.key(Key::Enter); }
                6 | 7 => { p.key(Key::Backspace); }
                8 => { p.key(Key::Delete); }
                // Outside a list Tab goes on to the note list, where a space would open another note.
                9 if p.rt.state.doc.focus().and_then(|id| p.rt.state.doc.get(id)).is_some_and(|b| b.kind.level().is_some()) => { p.press(Key::Tab, mods); }
                9 => {}
                10 => { p.press(if rnd(2) == 0 { Key::Up } else { Key::Down }, mods); }
                11 => { p.press(if rnd(2) == 0 { Key::Left } else { Key::Right }, mods); }
                12 => { p.ctrl(['b', 'i', 'e'][rnd(3) as usize]); }
                13 => { p.ctrl(if rnd(2) == 0 { 'z' } else { 'y' }); }
                14 => { p.press(Key::Home, if rnd(4) == 0 { CTRL } else { mods }); }
                _ => { p.press(Key::End, mods); }
            }
            let d = &p.rt.state.doc;
            let at = format!("round {round}, step {step}");
            for (i, b) in d.blocks().iter().enumerate() {
                assert_eq!(d.find(b.id), Some(i), "{at}");
                assert_eq!(b.kind == Kind::Title, i == 0, "{at}");
                assert!(i == 0 || d.blocks()[i - 1].pos < b.pos, "{at}");
                assert!(b.kind.takes_marks() || b.edit.marks().is_empty(), "{at}");
                assert!(b.edit.marks().iter().all(|m| m.start < m.end && b.edit.text.get(m.range()).is_some()), "{at}");
            }
            assert!(d.selection().is_some(), "{at}");
            let base = d.before_all().unwrap_or_else(|e| panic!("{at}, after {last}: {e}"));
            assert_eq!(base.len(), start.len(), "{at}, after {last}");
        }
        while p.rt.state.doc.can_undo() {
            p.rt.state.doc.undo();
        }
        let back = p.rt.state.doc.data();
        assert_eq!(back.len(), start.len(), "round {round}");
        for (a, b) in back.iter().zip(&start) {
            assert_eq!((a.kind, &a.text), (b.kind, &b.text), "round {round}");
        }
    }
}

#[test]
fn a_word_being_composed_is_not_in_the_note_yet() {
    let mut p = page(vec![text("a")], 1);
    for so_far in ["n", "ni", "に", "にほん"] {
        p.rt.ime(rune::Ime::Preedit(so_far.into(), Some((so_far.len(), so_far.len())), vec![]));
        p.frames(1);
        assert_eq!(p.body(), ["p|a"]);
        assert!(!p.rt.state.doc.has_changes() && !p.rt.state.doc.can_undo());
    }
    p.rt.ime(rune::Ime::Preedit(String::new(), None, vec![]));
    p.commit("日本");
    assert_eq!(p.body(), ["p|a日本"]);
    p.ctrl('z');
    assert_eq!(p.body(), ["p|a"]);
}

#[test]
fn colours_in_code_follow_what_is_typed() {
    let mut p = page(vec![Data::new(Kind::Code, "")], 1);
    let id = p.rt.state.doc.blocks()[1].id;
    let parts = |p: &Page| p.rt.state.code.borrow().get(&id).map(|c| c.1.clone()).unwrap_or_default();
    p.typed("let x = \"a");
    p.frames(1);
    assert_eq!(parts(&p), [(0..3, sandstone::code::Part::Word)], "a string that is still open has no colour yet");
    p.typed("\"");
    p.frames(1);
    assert_eq!(parts(&p).last(), Some(&(8..11, sandstone::code::Part::Text)));
    assert!(p.rt.state.doc.data()[1].marks.is_empty(), "colours are only for looking at and are not saved");
}

#[test]
fn an_answer_that_comes_late_selects_nothing() {
    // Shift and an arrow ask the window for a place, and it can answer after the next key. By then the selection it
    // was about is gone.
    let cells = || sandstone::tables::table(vec![vec![text("a"), text("b")], vec![text("c"), text("d")]]);
    for (up, many) in [(false, 1), (false, 2), (true, 1), (true, 2)] {
        for calm in 0..4 {
            for next in [Key::Text("x".into()), Key::Backspace] {
                let mut b = vec![text("first line"), text("second line")];
                b.extend(cells());
                b.extend([text("third line"), text("fourth line")]);
                let at = if up { b.len() } else { 1 };
                let mut p = page(b, at);
                p.frames(3);
                p.press(Key::End, Mods::NONE);
                for _ in 0..many {
                    p.press(if up { Key::Up } else { Key::Down }, SHIFT);
                    p.frames(4);
                }
                p.rt.key(rune::KeyEvent { key: if up { Key::Up } else { Key::Down }, mods: SHIFT });
                p.frames(calm);
                p.rt.key(rune::KeyEvent { key: next.clone(), mods: Mods::NONE });
                p.frames(6);
                let at = format!("up {up}, {many} before, {calm} frames, {next:?}");
                assert!(p.rt.state.doc.range().is_none(), "{at}: something is selected again");
                let was = p.body().len();
                p.typed("y");
                assert_eq!(p.body().len(), was, "{at}: a letter took a line");
            }
        }
    }
}
