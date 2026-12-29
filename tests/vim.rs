//! Vim keys in notes, typed as they would be.

mod common;

use common::*;
use rune::{ClipboardContent, Key, Mods};
use sandstone::doc::{Data, Kind};
use sandstone::vim::Mode;

fn code(s: &str) -> Data {
    Data::new(Kind::Code, s)
}

fn item(s: &str) -> Data {
    Data::new(Kind::Bullet(0), s)
}

/// A note with Vim on, and the cursor at the start of its first line.
fn vim(body: Vec<Data>) -> Page {
    let mut p = page(body, 1);
    p.rt.state.prefs.vim = true;
    let id = p.rt.state.doc.blocks()[1].id;
    p.rt.state.doc.caret(id, 0);
    p.rt.invalidate();
    p.frames(2);
    p
}

fn lines(all: &[&str]) -> Page {
    vim(all.iter().map(|s| text(s)).collect())
}

/// Types `keys`: `<esc>`, `<cr>`, `<bs>` and `<c-r>` are one key, everything else is as it is written.
fn keys(p: &mut Page, keys: &str) {
    let mut rest = keys;
    while !rest.is_empty() {
        let named = [("<esc>", Key::Escape), ("<cr>", Key::Enter), ("<bs>", Key::Backspace), ("<down>", Key::Down)].into_iter().find(|n| rest.starts_with(n.0));
        if let Some((name, key)) = named {
            rest = &rest[name.len()..];
            p.key(key);
        } else if rest.starts_with("<c-") {
            let c = rest.as_bytes()[3] as char;
            rest = &rest[5..];
            // The real Control key, on a Mac too.
            if cfg!(target_os = "macos") {
                p.press(Key::Text(c.to_string()), Mods { ctrl: true, ..Mods::NONE });
            } else {
                p.ctrl(c);
            }
        } else {
            let c = rest.chars().next().unwrap();
            rest = &rest[c.len_utf8()..];
            p.press(Key::Text(c.to_string().into()), if c.is_uppercase() { SHIFT } else { Mods::NONE });
        }
    }
    p.frames(2);
}

fn words(p: &Page) -> Vec<String> {
    p.rt.state.doc.blocks().iter().skip(1).map(|b| b.edit.text.clone()).collect()
}

fn mode(p: &Page) -> Mode {
    sandstone::vim::mode(&p.rt.state).expect("somebody is in the text")
}

/// `keys` in `before` make `after`. A `|` in them is where the cursor is.
#[track_caller]
fn check(before: &[&str], typed: &str, after: &[&str]) {
    let clean: Vec<String> = before.iter().map(|s| s.replace('|', "")).collect();
    let mut p = lines(&clean.iter().map(String::as_str).collect::<Vec<_>>());
    if let Some((i, at)) = before.iter().enumerate().find_map(|(i, s)| s.find('|').map(|at| (i, at))) {
        let id = p.rt.state.doc.blocks()[i + 1].id;
        p.rt.state.doc.caret(id, at);
        p.rt.invalidate();
        p.frames(1);
    }
    keys(&mut p, typed);
    let mut now = words(&p);
    if after.iter().any(|s| s.contains('|')) {
        let sel = p.rt.state.doc.selection().unwrap().head;
        let i = p.rt.state.doc.find(sel.id).unwrap();
        assert!(i > 0, "{typed}: the cursor is in the title");
        now[i - 1].insert(sel.at, '|');
    }
    if now != after {
        FAILED.with_borrow_mut(|f| f.push(format!("{typed} in {before:?}: {now:?}, not {after:?}")));
    }
}

thread_local! { static FAILED: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) } }

/// Every one of them is told, not only the first.
#[track_caller]
fn all_right() {
    let all = FAILED.take();
    assert!(all.is_empty(), "{}", all.join("\n"));
}

#[test]
fn moves_go_where_vim_goes() {
    let one = &["|one two, three.four  five"][..];
    for (k, to) in [
        ("l", "o|ne two, three.four  five"), ("3l", "one| two, three.four  five"), ("w", "one |two, three.four  five"),
        ("2w", "one two|, three.four  five"), ("3w", "one two, |three.four  five"), ("2W", "one two, |three.four  five"),
        ("e", "on|e two, three.four  five"), ("2e", "one tw|o, three.four  five"), ("3e", "one two|, three.four  five"),
        ("$", "one two, three.four  fiv|e"), ("$b", "one two, three.four  |five"), ("$B", "one two, three.four  |five"),
        ("$bge", "one two, three.fou|r  five"), ("$0", "|one two, three.four  five"), ("fo", "one tw|o, three.four  five"),
        ("2fo", "one two, three.f|our  five"), ("to", "one t|wo, three.four  five"), ("fo;", "one two, three.f|our  five"),
        ("to;", "one two, three.|four  five"), ("fo;,", "one tw|o, three.four  five"), ("$Fo", "one two, three.f|our  five"),
        ("$To", "one two, three.fo|ur  five"), ("5|", "one |two, three.four  five"), ("lllh", "on|e two, three.four  five"),
        ("wwwhh", "one two|, three.four  five"), ("99l", "one two, three.four  fiv|e"),
    ] {
        check(one, k, &[to]);
    }
    let three = &["|first line", "second one here", "third"][..];
    for (k, to) in [
        ("j", ["first line", "|second one here", "third"]), ("llllllllj", ["first line", "second o|ne here", "third"]),
        ("$j", ["first line", "second one her|e", "third"]), ("$jj", ["first line", "second one here", "thir|d"]),
        ("j$jk", ["first line", "second one her|e", "third"]), ("jllllllljk", ["first line", "second |one here", "third"]),
        ("G", ["first line", "second one here", "|third"]), ("3G", ["first line", "|second one here", "third"]),
        ("Gkk", ["|first line", "second one here", "third"]), ("}", ["first line", "|second one here", "third"]),
        ("G{", ["first line", "|second one here", "third"]), ("4w", ["first line", "second one |here", "third"]),
        ("jb", ["first |line", "second one here", "third"]), ("+", ["first line", "|second one here", "third"]),
        ("jwma0j`a", ["first line", "second |one here", "third"]), ("jwmaG'a", ["first line", "|second one here", "third"]),
        ("wG''", ["|first line", "second one here", "third"]), ("wG``", ["first |line", "second one here", "third"]),
        ("/ONE<cr>", ["first line", "second |one here", "third"]), ("/ir<cr>n", ["first line", "second one here", "th|ird"]),
        ("/ir<cr>nn", ["f|irst line", "second one here", "third"]), ("/ir<cr>nnN", ["first line", "second one here", "th|ird"]),
        ("?ir<cr>", ["first line", "second one here", "th|ird"]), ("/onx<bs>e<cr>", ["first line", "second |one here", "third"]),
    ] {
        check(three, k, &to);
    }
    let prose = &["|One is here. Two is (not) there! And \u{201c}three.\u{201d} Four"][..];
    for (k, to) in [
        (")", "One is here. |Two is (not) there! And \u{201c}three.\u{201d} Four"), ("3)", "One is here. Two is (not) there! And \u{201c}three.\u{201d} |Four"),
        ("$((", "One is here. Two is (not) there! |And \u{201c}three.\u{201d} Four"), ("f(%", "One is here. Two is (not|) there! And \u{201c}three.\u{201d} Four"),
        ("f)%", "One is here. Two is |(not) there! And \u{201c}three.\u{201d} Four"),
    ] {
        check(prose, k, &[to]);
    }
    check(&["|the cat and the dog and the bird"], "*", &["the cat and |the dog and the bird"]);
    check(&["|the cat and the dog and the bird"], "#", &["the cat and the dog and |the bird"]);
    all_right();
}

#[test]
fn letters_of_several_characters_are_one() {
    check(&["|\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} \u{17e}e\u{301}a"], "l", &["\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}| \u{17e}e\u{301}a"]);
    check(&["|\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} \u{17e}e\u{301}a"], "x", &["| \u{17e}e\u{301}a"]);
    check(&["a |\u{17e}e\u{301}a b"], "dw", &["a |b"]);
    check(&["|\u{17e}ivot"], "~", &["\u{17d}|ivot"]);
    check(&["|re\u{301}sume\u{301}"], "$x", &["re\u{301}su|m"]);
    all_right();
}

#[test]
fn operators_take_what_the_move_covers() {
    for (from, k, to) in [
        ("|one two three", "dw", "|two three"), ("|one two three", "2dw", "|three"), ("|one two three", "d2w", "|three"),
        ("one two |three", "dw", "one two| "), ("|one two three", "de", "| two three"), ("one two |three", "db", "one |three"),
        ("one |two three", "d$", "one| "), ("one |two three", "D", "one| "), ("one |two three", "d0", "|two three"),
        ("|one two three", "dfw", "|o three"), ("|one two three", "dtw", "|wo three"), ("|one two three", "x", "|ne two three"),
        ("|one two three", "3x", "| two three"), ("one| two three", "X", "on| two three"), ("on|e", "x", "o|n"), ("|one two", "xp", "n|oe two"),
        ("one t|wo three", "diw", "one | three"), ("one t|wo three", "daw", "one |three"), ("one two th|ree", "daw", "one tw|o"),
        ("say \"he|llo you\" now", "di\"", "say \"|\" now"), ("say \"he|llo you\" now", "da\"", "say | now"), ("|say \"hello\" now", "di\"", "say \"|\" now"),
        ("say \u{201c}he|llo\u{201d} now", "di\"", "say \u{201c}|\u{201d} now"), ("a (b (c|) d) e", "di(", "a (b (|) d) e"), ("a (b| (c) d) e", "dib", "a (|) e"),
        ("a (b| (c) d) e", "da(", "a | e"), ("a [b|c] e", "di]", "a [|] e"), ("a {b|c} e", "daB", "a | e"),
        ("One. Tw|o is. Three.", "dis", "One. | Three."), ("One. Tw|o is. Three.", "das", "One. |Three."),
        ("|one two", "gUiw", "|ONE two"), ("ONE |TWO", "guiw", "ONE |two"), ("|One", "g~~", "|oNE"), ("|one", "~~", "ON|e"), ("|abc def", "gUU", "|ABC DEF"),
        ("|abc", "rx", "|xbc"), ("|abc", "2rx", "x|xc"), ("|abc", "9rx", "|abc"), ("|abc def", "r/", "|/bc def"),
        ("|one two", "dzw", "one |two"), ("|one two three", "d/three<cr>", "|three"), ("a|bc", "d<esc>x", "a|c"),
    ] {
        check(&[from], k, &[to]);
    }
    all_right();
}

#[test]
fn lines_are_blocks() {
    let abc = &["|one", "two", "three"][..];
    for (k, to) in [
        ("dd", &["|two", "three"][..]), ("2dd", &["|three"]), ("d2d", &["|three"]), ("jdd", &["one", "|three"]), ("Gdd", &["one", "|two"]), ("dj", &["|three"]),
        ("dG", &["|"]), ("ddp", &["two", "|one", "three"]), ("ddjp", &["two", "three", "|one"]), ("yyp", &["one", "|one", "two", "three"]),
        ("yyP", &["|one", "one", "two", "three"]), ("yy3p", &["one", "|one", "one", "one", "two", "three"]), ("yjGp", &["one", "two", "three", "|one", "two"]),
        ("J", &["one| two", "three"]), ("3J", &["one two| three"]), ("jjJ", &["one", "two", "|three"]), ("dap", &["|two", "three"]),
        ("d}", &["|two", "three"]), ("ld}", &["|o", "two", "three"]), ("jdgg", &["three"]), ("ddu", &["|one", "two", "three"]), ("ddu<c-r>", &["|two", "three"]),
        ("dd.", &["|three"]), ("ddpu", &["|two", "three"]), ("Vjd", &["|three"]), ("jVkd", &["|three"]), ("VjyGp", &["one", "two", "three", "|one", "two"]),
        ("vjd", &["|wo", "three"]), ("wvd", &["one", "|wo", "three"]), ("yyjVp", &["one", "|one", "three"]), ("yyGVp", &["one", "two", "|one"]),
        ("yiwjviwp", &["one", "on|e", "three"]), ("yiwjviwpjviwp", &["one", "one", "tw|o"]), ("YjP", &["one", "|one", "two", "three"]),
    ] {
        check(abc, k, to);
    }
    all_right();
}

#[test]
fn writing_starts_and_ends() {
    let abc = &["|one two", "three"][..];
    for (k, to) in [
        ("iX<esc>", &["|Xone two", "three"][..]), ("aX<esc>", &["o|Xne two", "three"]), ("AX<esc>", &["one two|X", "three"]), ("wIX<esc>", &["|Xone two", "three"]),
        ("oX<esc>", &["one two", "|X", "three"]), ("jOX<esc>", &["one two", "|X", "three"]), ("cwX<esc>", &["|X two", "three"]), ("ciwX<esc>", &["|X two", "three"]),
        ("ccX<esc>", &["|X", "three"]), ("wCX<esc>", &["one |X", "three"]), ("sX<esc>", &["|Xne two", "three"]), ("SX<esc>", &["|X", "three"]),
        ("cjX<esc>", &["|X"]), ("3iab<esc>", &["ababa|bone two", "three"]), 
        ("iX<esc>u", &["|one two", "three"]), ("ihello there<cr>and more<esc>u", &["|one two", "three"]), ("cwX<esc>u", &["|one two", "three"]),
        ("cwX<esc>w.", &["X |X", "three"]), ("cwX<esc>j.", &["X two", "|X"]), ("AX<esc>j.", &["one twoX", "three|X"]), ("oX<esc>.", &["one two", "X", "|X", "three"]),
        ("dwj.", &["two", "|"]), ("iab<esc>2.", &["aaba|bbone two", "three"]),
        ("viwcX<esc>", &["|X two", "three"]), ("VcX<esc>", &["|X", "three"]), ("iab<bs><bs>c<esc>", &["|cone two", "three"]),
    ] {
        check(abc, k, to);
    }
    check(abc, "x3.", &["|two", "three"]);
    check(abc, "vld.", &["|two", "three"]);
    check(&["|a", "b", "c"], "2oX<esc>", &["a", "X|X", "b", "c"]);
    all_right();
}

#[test]
fn registers_and_recordings() {
    check(&["|one", "two"], "\"ayyj\"byyk\"bp\"ap", &["one", "two", "|one", "two"]);
    check(&["|one", "two"], "yyj\"_ddp", &["one", "|one"]);
    check(&["|one", "two"], "\"ayyj\"Ayy\"ap", &["one", "two", "|one", "two"]);
    check(&["|a", "b", "c", "d"], "qqA!<esc>jq2@q", &["a!", "b!", "c!", "|d"]);
    check(&["|a", "b", "c", "d"], "qqA!<esc>jq@q@@", &["a!", "b!", "c!", "|d"]);
    // It stops at the end by itself.
    check(&["|a", "b", "c", "d"], "qqA!<esc>jq99@q", &["a!", "b!", "c!", "d|!"]);
    check(&["|one two", "one two"], "qwcwyes<esc>jbq@w", &["yes two", "yes two"]);
    all_right();
}

#[test]
fn code_has_lines_of_its_own() {
    let mut p = vim(vec![code("fn a() {\n    b();\n}"), text("after")]);
    keys(&mut p, "jdd");
    assert_eq!(words(&p), ["fn a() {\n}", "after"]);
    keys(&mut p, "kp");
    assert_eq!(words(&p), ["fn a() {\n    b();\n}", "after"]);
    keys(&mut p, "oc();<esc>");
    assert_eq!(words(&p), ["fn a() {\n    b();\n    c();\n}", "after"], "with the same space before it");
    keys(&mut p, ">>");
    assert_eq!(words(&p), ["fn a() {\n    b();\n        c();\n}", "after"]);
    keys(&mut p, "2<<u");
    assert_eq!(words(&p), ["fn a() {\n    b();\n        c();\n}", "after"]);
    keys(&mut p, "ggjf{%");
    let sel = p.caret();
    assert_eq!((sel.0, &words(&p)[0][sel.1..]), (1, "}"));
    keys(&mut p, "yyjp");
    assert_eq!(p.body(), ["code|fn a() {\n    b();\n        c();\n}", "p|after", "code|}"]);
    keys(&mut p, "ggjdip");
    assert_eq!(p.body(), ["p|after", "code|}"], "all of the code is one paragraph");
}

#[test]
fn lists_and_checkboxes() {
    let mut p = vim(vec![item("one"), item("two"), Data::new(Kind::Todo { level: 0, done: false, plan: sandstone::plan::Plan::NONE }, "tick")]);
    keys(&mut p, "j>>");
    assert_eq!(p.body(), ["ul0|one", "ul1|two", "todo0|tick"]);
    keys(&mut p, ">>");
    assert_eq!(p.body()[1], "ul1|two", "one step deeper than the one above, no more");
    keys(&mut p, "<<<<");
    assert_eq!(p.body()[1], "p|two");
    keys(&mut p, ".");
    assert_eq!(p.body()[1], "p|two");
    keys(&mut p, "uu");
    assert_eq!(p.body()[1], "ul1|two");
    keys(&mut p, "onew<esc>");
    assert_eq!(p.body()[2], "ul1|new", "a line under an item is an item");
    keys(&mut p, "j<cr>");
    assert_eq!(p.body()[3], "done0|tick");
    keys(&mut p, "<cr>o<esc>");
    assert_eq!(p.body()[3..], ["todo0|tick", "todo0|"]);
    keys(&mut p, "ggjVG>");
    assert_eq!(p.body()[..2], ["ul0|one", "ul1|two"], "the first can't go deeper");
}

#[test]
fn the_title_stays_and_nothing_goes_over_it() {
    let mut p = lines(&["one", "two"]);
    keys(&mut p, "ggdd");
    assert_eq!((p.rt.state.doc.title(), words(&p)), ("", vec!["one".into(), "two".into()]));
    keys(&mut p, "iNew name<esc>yyp");
    assert_eq!(p.body(), ["h2|New name", "p|one", "p|two"]);
    keys(&mut p, "ggOunder<esc>");
    assert_eq!(p.body()[0], "p|under");
    keys(&mut p, "ggdG");
    assert_eq!((p.rt.state.doc.title(), p.body()), ("", vec!["p|".into()]), "there is always a line to write in");
    keys(&mut p, "u");
    assert_eq!(p.rt.state.doc.title(), "New name");
}

fn grid() -> Page {
    let rows = |all: [[&str; 2]; 3]| all.iter().map(|r| r.iter().map(|c| text(c)).collect()).collect();
    let mut all = vec![text("over")];
    all.extend(sandstone::tables::table(rows([["Name", "Size"], ["a", "1"], ["b", "2"]])));
    all.push(text("under"));
    vim(all)
}

#[test]
fn tables_go_by_rows_and_stay_whole() {
    let mut p = grid();
    keys(&mut p, "jj");
    assert_eq!(p.caret().0, 4, "down stays in its column");
    keys(&mut p, "w");
    assert_eq!(p.caret().0, 5, "a word on is the next cell");
    keys(&mut p, "dd");
    assert_eq!(p.body(), ["p|over", "th0/2|Name", "th1/2|Size", "td0/2|b", "td1/2|2", "p|under"]);
    assert_eq!(p.caret().0, 5, "in the same column");
    keys(&mut p, "p");
    assert_eq!(p.body()[3..], ["td0/2|b", "td1/2|2", "td0/2|a", "td1/2|1", "p|under"]);
    keys(&mut p, "uu");
    assert_eq!(p.body()[3..], ["td0/2|a", "td1/2|1", "td0/2|b", "td1/2|2", "p|under"]);
    keys(&mut p, "ggjjdd");
    assert_eq!(p.body()[1..4], ["th0/2|a", "th1/2|1", "td0/2|b"], "the next row is the first now");
    keys(&mut p, "ccx<esc>");
    assert_eq!(p.body()[1..3], ["th0/2|x", "th1/2|1"], "only the cell");
    keys(&mut p, "ox<esc>");
    assert_eq!(p.body()[3..5], ["td0/2|x", "td1/2|"], "a new line is a row");
    keys(&mut p, "ggjVGd");
    assert_eq!(p.body(), ["p|"]);
    keys(&mut p, "u");
    assert_eq!(p.body().len(), 8);
}

#[test]
fn marks_on_words_go_along() {
    use rune::Mark;
    use rune::MarkRange;
    let bold = text("plain bold end").marked(vec![MarkRange::new(6..10, Mark::Bold)]);
    let mut p = vim(vec![bold, text("next")]);
    let bold = |p: &Page, i: usize| p.rt.state.doc.blocks()[i].edit.marks().iter().filter(|m| m.mark == Mark::Bold).map(|m| m.range()).collect::<Vec<_>>();
    keys(&mut p, "wgUiw");
    assert_eq!((words(&p)[0].as_str(), bold(&p, 1)), ("plain BOLD end", vec![6..10]));
    keys(&mut p, "r\u{17d}");
    assert_eq!((words(&p)[0].as_str(), bold(&p, 1)), ("plain \u{17d}OLD end", vec![6..11]));
    keys(&mut p, "dawj$p");
    assert_eq!((words(&p)[1].as_str(), bold(&p, 2)), ("next\u{17d}OLD ", vec![4..9]));
    keys(&mut p, "kJ");
    assert_eq!((words(&p)[0].as_str(), bold(&p, 1)), ("plain end next\u{17d}OLD ", vec![14..19]));
}

#[test]
fn the_clipboard_goes_both_ways() {
    let mut p = lines(&["one two", "three"]);
    keys(&mut p, "yw");
    assert_eq!(p.clip.text().unwrap().as_str(), "one ");
    keys(&mut p, "yy");
    assert_eq!(p.clip.text().unwrap().trim_end(), "one two");
    keys(&mut p, "jp");
    assert_eq!(words(&p), ["one two", "three", "one two"], "our own as whole lines");
    p.clip.set_content(ClipboardContent::new("from the web"));
    keys(&mut p, "p");
    assert_eq!(words(&p)[2], "ofrom the webne two", "what was copied since, in the line");
    p.clip.set_content(ClipboardContent::new("a line\n"));
    keys(&mut p, "p");
    assert_eq!(words(&p)[3], "a line");
    p.clip.set_content(ClipboardContent::new("quick"));
    // The clipboard takes a moment, and what is typed meanwhile waits for it.
    for c in "pAend".chars() {
        p.rt.key(rune::KeyEvent { key: Key::Text(c.to_string().into()), mods: if c == 'A' { SHIFT } else { Mods::NONE } });
    }
    p.frames(4);
    assert_eq!(words(&p)[3], "aquick lineend");
}

#[test]
fn the_mouse_the_arrows_and_other_keys_still_work() {
    let mut p = lines(&["one two three", "four five"]);
    let (x, y) = p.point(1, 4);
    p.rt.pointer_down(x, y);
    p.rt.pointer_up(x, y);
    p.frames(2);
    assert_eq!((mode(&p), p.caret()), (Mode::Normal, (1, 4)));
    let (a, b) = (p.point(1, 4), p.point(2, 4));
    p.wait(1.0);
    p.rt.pointer_down(a.0, a.1);
    p.frames(1);
    p.rt.pointer_move(b.0, b.1);
    p.frames(3);
    p.rt.pointer_up(b.0, b.1);
    p.frames(2);
    assert_eq!(mode(&p), Mode::Visual, "a selection made with the mouse is one");
    assert!(p.rt.find("bar").is_none(), "without the bar over it");
    keys(&mut p, "d");
    assert_eq!((words(&p), mode(&p)), (vec!["one  five".to_owned()], Mode::Normal));
    keys(&mut p, "0viw");
    p.ctrl('b');
    keys(&mut p, "<esc>");
    assert_eq!(p.rt.state.doc.blocks()[1].edit.marks().len(), 1, "Ctrl B makes it bold");
    keys(&mut p, "ggj");
    p.key(Key::Right).key(Key::Right).key(Key::End);
    assert_eq!(p.caret().1, 8);
    p.ctrl('z');
    assert!(p.rt.state.doc.blocks()[1].edit.marks().is_empty());
    p.ctrl('k');
    p.frames(3);
    assert!(p.rt.state.find.is_some(), "the search box");
    p.key(Key::Escape);
    p.frames(3);
    keys(&mut p, ":");
    assert!(p.rt.state.find.is_some(), "and with a colon");
}

#[test]
fn escape_leaves_the_text_and_i_goes_back() {
    let mut p = lines(&["one two", "three"]);
    assert_eq!(mode(&p), Mode::Normal);
    keys(&mut p, "wi");
    assert_eq!(mode(&p), Mode::Insert);
    keys(&mut p, "<esc>");
    assert_eq!((mode(&p), p.caret()), (Mode::Normal, (1, 3)));
    keys(&mut p, "<esc>");
    assert!(sandstone::vim::mode(&p.rt.state).is_none(), "nobody is in the text");
    keys(&mut p, "p");
    assert!(p.rt.state.open.as_ref().unwrap().pinned, "letters are the app's again");
    keys(&mut p, "i");
    assert_eq!((mode(&p), p.caret()), (Mode::Normal, (1, 3)), "back in the text, not writing yet");
    keys(&mut p, "x");
    assert_eq!(words(&p)[0], "onetwo");
    // A new note is there to be written in.
    keys(&mut p, "<esc>n");
    assert_eq!(mode(&p), Mode::Insert);
    keys(&mut p, "Hello<esc>");
    assert_eq!(p.rt.state.doc.title(), "Hello");
    // The input method and dead keys give signs without a key.
    keys(&mut p, "0");
    p.commit("~");
    p.frames(1);
    assert_eq!(p.rt.state.doc.title(), "hello");
}

#[test]
fn everything_typed_while_writing_is_as_always() {
    let mut p = lines(&["one"]);
    keys(&mut p, "o# Big<esc>");
    assert_eq!(p.body(), ["p|one", "h2|Big"]);
    keys(&mut p, "o- item<cr>next<esc>");
    assert_eq!(p.body()[2..], ["ul0|item", "ul0|next"]);
    keys(&mut p, "o/quo");
    assert!(p.rt.state.slash.is_some(), "the menu of what can be inserted");
    p.key(Key::Escape);
    assert!(p.rt.state.slash.is_none());
    assert_eq!(mode(&p), Mode::Insert, "Escape closed the menu first");
    keys(&mut p, "<esc>u");
    assert_eq!(p.body().len(), 4);
}

#[test]
fn long_lines_and_long_notes() {
    let long = "word ".repeat(60);
    let mut p = lines(&[&long, "short"]);
    keys(&mut p, "gj");
    p.frames(3);
    let (b, at) = p.caret();
    assert!(b == 1 && at > 40 && at < 140, "one line down on the screen, not {at}");
    keys(&mut p, "gk");
    p.frames(3);
    assert_eq!(p.caret(), (1, 0));
    keys(&mut p, "9gj");
    p.frames(30);
    assert_eq!(p.caret().0, 2, "and on into the next");
    let all: Vec<String> = (0..400).map(|i| format!("Line {i}")).collect();
    let mut p = lines(&all.iter().map(String::as_str).collect::<Vec<_>>());
    let seen = |p: &Page| {
        let (_, y) = p.rt.find("vim-at").expect("the cursor is on the page");
        assert!(y > 60.0 && y < 800.0, "the cursor is in sight: {y}");
    };
    keys(&mut p, "G");
    p.frames(4);
    assert_eq!(p.caret().0, 400);
    seen(&p);
    keys(&mut p, "200G");
    p.frames(4);
    seen(&p);
    for _ in 0..30 {
        keys(&mut p, "j");
        seen(&p);
    }
    let was = p.caret().0;
    keys(&mut p, "<c-d>");
    p.frames(4);
    assert!((5..30).contains(&(p.caret().0 - was)), "half a page: {}", p.caret().0 - was);
    seen(&p);
    keys(&mut p, "<c-u>");
    p.frames(4);
    assert_eq!(p.caret().0, was);
    seen(&p);
}

#[test]
fn a_picture_is_gone_through_and_named() {
    use sandstone::pictures::{Pic, Width};
    let mut p = vim(vec![text("above"), Data::new(Kind::Picture(Pic { file: 5, w: 40, h: 20, width: Width::Page }), ""), text("below")]);
    keys(&mut p, "jyw");
    keys(&mut p, "<cr>");
    let id = p.rt.state.doc.blocks()[2].id;
    assert_eq!(p.rt.state.picked, Some(id), "Return picks it");
    assert!(sandstone::vim::mode(&p.rt.state).is_none());
    keys(&mut p, "iSouth<esc>");
    assert_eq!((p.body()[1].as_str(), mode(&p)), ("pic-page|South", Mode::Normal), "i writes under it");
    keys(&mut p, "0ywP");
    assert_eq!(p.body()[1], "pic-page|SouthSouth");
    keys(&mut p, "<cr>jj");
    assert_eq!((p.rt.state.picked, p.caret().0), (None, 3));
    keys(&mut p, "k<cr>x");
    assert_eq!(p.body(), ["p|above", "p|below"]);
}

#[test]
fn the_mode_stays_clear_and_clear_of_the_buttons() {
    let mut p = lines(&["one two three"]);
    keys(&mut p, "ihello");
    p.wait(1.0);
    let seen = |p: &Page, key: &str| p.rt.presented(key).unwrap_or_else(|| panic!("{key} is on the page")).1;
    assert!(seen(&p, "look") < 0.3, "the bar fades while writing");
    assert!(seen(&p, "vim-mode") > 0.99, "and the mode doesn't");
    keys(&mut p, "<esc>/a long search that goes on and on");
    for w in [640.0, 760.0, 900.0, 1000.0, 1280.0, 1800.0] {
        p.rt.set_viewport((w, 820.0), 1.0);
        p.wait(1.0);
        let ([x, _, wide, _], _) = p.rt.presented("vim-mode").unwrap();
        let ([aa, ..], _) = p.rt.presented("look").unwrap();
        assert!(x + wide <= aa, "{w}: the mode ends at {} and the buttons begin at {aa}", x + wide);
        if let Some(([c, _, cw, _], _)) = p.rt.presented("crumb") {
            assert!(c + cw <= x, "{w}: the folder ends at {} and the mode begins at {x}", c + cw);
        }
    }
}

#[test]
fn it_is_off_until_it_is_turned_on() {
    let mut p = page(vec![text("one")], 1);
    keys(&mut p, "dd");
    assert_eq!(words(&p), ["onedd"]);
    p.key(Key::Escape);
    keys(&mut p, "?");
    p.frames(3);
    p.click("keys-Vim");
    p.click("vim-on");
    assert!(p.rt.state.prefs.vim);
    p.key(Key::Escape);
    p.frames(3);
    keys(&mut p, "idd");
    assert_eq!(p.body(), ["p|"]);
    assert!(sandstone::prefs::Prefs::read(&p.rt.state.prefs.write()).vim, "and it is kept");
}

/// Keys that nobody would type, many of them: nothing breaks, and undo takes every one of them back.
#[test]
fn any_keys_leave_a_note_that_can_be_undone() {
    let pool = ["d", "d", "c", "y", "p", "P", "x", "w", "b", "e", "j", "k", "h", "l", "0", "$", "G", "gg", "i", "a", "o", "O", "<esc>", "<esc>", "<esc>", "v", "V", "J", "~", ">", "<",
        "u", "<c-r>", ".", "2", "3", "iw", "ap", "f", "t", ";", "r", "s", "S", "D", "C", "}", "{", ")", "(", "%", "n", "*", "/", "<cr>", "<bs>", "gU", "gv", "#", "q", "@", "\"", "'", "m", "Z", "é"];
    let mut seed = 7u64;
    let mut next = |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    for round in 0..6 {
        let mut all = vec![text("One two, three. Four."), item("item"), Data::new(Kind::Rule, ""), code("a {\n  b\n}"), Data::new(Kind::Heading, "Head"), text("")];
        all.extend(sandstone::tables::table(vec![vec![text("a"), text("b")], vec![text("c"), text("d")]]));
        let mut p = vim(all);
        let first = p.rt.state.doc.data();
        let mut log = String::new();
        for _ in 0..500 {
            let k = pool[next(pool.len())];
            log += k;
            if sandstone::vim::mode(&p.rt.state).is_none() {
                let id = p.rt.state.doc.blocks()[0].id;
                p.rt.state.doc.caret(id, 0);
                p.rt.state.left = false;
                p.rt.invalidate();
            }
            keys(&mut p, k);
            let d = &p.rt.state.doc;
            assert_eq!(d.blocks()[0].kind, Kind::Title, "{log}");
            assert!(d.len() > 1, "{log}");
            for (i, b) in d.blocks().iter().enumerate() {
                if let Kind::Cell(_) = b.kind {
                    let t = d.table(i).unwrap();
                    assert_eq!((t.end() - t.at) % t.cols, 0, "{log}");
                }
            }
            let undone = d.before_all().unwrap_or_else(|e| panic!("round {round}, {log}: {e}"));
            assert_eq!(undone.iter().map(|d| (&d.kind, &d.text)).collect::<Vec<_>>(), first.iter().map(|d| (&d.kind, &d.text)).collect::<Vec<_>>(), "{log}");
        }
    }
}
