//! Tables in a note.

mod common;

use common::*;
use rune::{ClipboardContent, Key, Mods};
use sandstone::clip;
use sandstone::doc::{Data, Doc, Kind};
use sandstone::pictures::{Pic, Width};
use sandstone::store::{Sqlite, Store};
use sandstone::{sample, tables};

fn table(rows: &[&[&str]]) -> Vec<Data> {
    tables::table(rows.iter().map(|r| r.iter().map(|c| text(c)).collect()).collect())
}

/// "above", the table, "below", with the caret at the end of block `at`. Block 2 is the first cell.
fn with(rows: &[&[&str]], at: usize) -> Page {
    let mut b = vec![text("above")];
    b.extend(table(rows));
    b.push(text("below"));
    page(b, at)
}

fn coffee(at: usize) -> Page {
    with(&[&["Setting", "Value"], &["Dose", "18 g"], &["Time", "28 s"]], at)
}

/// The rows of the first table.
fn rows(p: &Page) -> Vec<Vec<String>> {
    let d = &p.rt.state.doc;
    let Some(i) = d.blocks().iter().position(|b| matches!(b.kind, Kind::Cell(_))) else { return Vec::new() };
    let t = d.table(i).unwrap();
    d.blocks()[t.at..t.end()].chunks(t.cols).map(|r| r.iter().map(|b| b.edit.text.clone()).collect()).collect()
}

fn check(d: &Doc, at: &str) {
    let mut i = 0;
    while i < d.len() {
        let Some(t) = d.table(i) else {
            i += 1;
            continue;
        };
        assert_eq!(t.at, i, "{at}: a table that has lost its first cell");
        assert!(t.rows > 0, "{at}");
        for j in t.at..t.end() {
            let Kind::Cell(c) = d.blocks()[j].kind else { panic!("{at}: a row that is too short") };
            let (r, col) = t.place(j);
            assert_eq!((c.cols as usize, c.col as usize, c.head), (t.cols, col, r == 0), "{at}: block {j}");
        }
        i = t.end();
    }
}

fn caret(p: &mut Page, i: usize, at: usize) {
    let id = p.rt.state.doc.blocks()[i].id;
    p.rt.state.doc.caret(id, at);
    p.rt.invalidate();
    p.frames(2);
}

fn on_screen(p: &Page, key: &str) -> bool {
    p.rt.elements().iter().any(|e| e.key.as_deref() == Some(key) && !e.exiting)
}

#[test]
fn headings_go_to_the_left_and_back() {
    let mut p = coffee(2);
    let heads = |p: &Page| p.body().iter().filter(|b| b.starts_with("th")).cloned().collect::<Vec<_>>();
    assert_eq!(heads(&p), ["th0/2|Setting", "th1/2|Value"]);
    p.click("table-menu");
    p.click("t-heads");
    assert_eq!(heads(&p), ["th0/2|Setting", "th0/2|Dose", "th0/2|Time"]);
    check(&p.rt.state.doc, "turned");
    // The first column is only as wide as its words, and a new row is one more fact.
    let w = |p: &Page, i: usize| { let id = p.rt.state.doc.blocks()[i].id; p.rt.elements().iter().find(|e| e.key.as_deref() == Some(&format!("cell{id:x}"))).unwrap().rect[2] };
    assert!(w(&p, 2) < 120.0 && w(&p, 3) > 300.0, "{} {}", w(&p, 2), w(&p, 3));
    p.click("table-menu");
    p.click("t-above");
    assert_eq!(rows(&p)[0], ["", ""], "a row can go above the first one here");
    check(&p.rt.state.doc, "a row");
    p.ctrl('z');
    let all: Vec<Data> = p.rt.state.doc.blocks().iter().map(|b| b.data()).collect();
    // Copied within the app, and as Markdown, where nothing stands at the top.
    let c = clip::content(&all[2..8]);
    assert_eq!(clip::ours(&c).iter().map(|d| d.kind).collect::<Vec<_>>(), all[2..8].iter().map(|d| d.kind).collect::<Vec<_>>());
    assert_eq!(clip::to_text(&all[2..8]), "|  |  |\n| --- | --- |\n| Setting | Value |\n| Dose | 18 g |\n| Time | 28 s |");
    // And it goes back.
    p.click("table-menu");
    p.click("t-heads");
    assert_eq!(heads(&p), ["th0/2|Setting", "th1/2|Value"]);
}

#[test]
fn facts_leave_the_preview_to_the_words_under_them() {
    let facts = tables::facts(vec![vec![text("Priority"), text("3")], vec![text("Website"), text("https://a.example/with/a/long/address/that/goes/on/and/on/and/on/and/on/and/on/and/on")]]);
    let mut b = vec![Data::new(Kind::Title, "Card")];
    b.extend(facts.clone());
    assert!(Doc::new(b.clone()).preview().starts_with("3, https://a.example"), "with nothing else, the facts without their names");
    b.extend([Data::new(Kind::Heading, "Notes"), text("Answers on Mondays.")]);
    assert_eq!(Doc::new(b).preview(), "Answers on Mondays.");
    // A long address stays in its cell.
    let long = format!("https://a.example/{}", "long".repeat(60));
    let p = page(tables::facts(vec![vec![text("Priority"), text("3")], vec![text("Website"), text(&long)]]), 2);
    let id = p.rt.state.doc.blocks()[4].id;
    let all = p.rt.elements();
    let cell = all.iter().find(|e| e.key.as_deref() == Some(&format!("cell{id:x}"))).unwrap();
    assert!(cell.rect[3] > 60.0, "{:?}", cell.rect);
}

#[test]
fn the_insert_menu_makes_one_and_tab_fills_it() {
    let mut p = page(vec![text("")], 1);
    p.typed("/tab").key(Key::Enter);
    assert_eq!(p.body(), ["th0/2|", "th1/2|", "td0/2|", "td1/2|", "td0/2|", "td1/2|", "p|"], "with a line under it");
    p.typed("Setting").key(Key::Tab).typed("Value").key(Key::Tab).typed("Dose").key(Key::Tab).typed("18 g").key(Key::Tab).typed("Time").key(Key::Tab).typed("28 s");
    assert_eq!(rows(&p), [["Setting", "Value"], ["Dose", "18 g"], ["Time", "28 s"]]);
    p.key(Key::Tab).typed("Water");
    assert_eq!(rows(&p).len(), 4, "Tab in the last cell makes a row");
    assert_eq!(rows(&p)[3], ["Water", ""]);
    p.press(Key::Tab, SHIFT);
    assert_eq!(p.caret(), (6, 4), "and Shift Tab goes back");
    check(&p.rt.state.doc, "typed");
}

#[test]
fn return_goes_down_and_then_out() {
    let mut p = coffee(4);
    p.key(Key::Enter);
    assert_eq!(p.caret().0, 6, "the cell below");
    p.key(Key::Enter);
    assert_eq!(p.caret(), (8, 0), "the line under the table");
    assert_eq!(p.body().len(), 8, "and nothing was added");
    let mut p = page(table(&[&["a", "b"]]), 2);
    p.key(Key::Enter).typed("on");
    assert_eq!(p.body(), ["th0/2|a", "th1/2|b", "p|on"], "a line is made when there is none");
    caret(&mut p, 1, 1);
    p.press(Key::Enter, SHIFT).typed("c");
    assert_eq!(rows(&p)[0][0], "a\nc", "Shift Return is a line in the cell");
}

#[test]
fn arrows_keep_the_column() {
    let mut p = coffee(5);
    p.key(Key::Down);
    assert_eq!(p.caret().0, 7);
    p.key(Key::Up).key(Key::Up);
    assert_eq!(p.caret().0, 3);
    p.key(Key::Up);
    assert_eq!(p.caret().0, 1, "out at the top");
    p.key(Key::Down).frames(3);
    assert_eq!(p.caret().0, 3, "and back into the same column");
    caret(&mut p, 2, 7);
    p.key(Key::Right);
    assert_eq!(p.caret(), (3, 0), "sideways to the next cell");
    caret(&mut p, 8, 0);
    p.key(Key::Up).frames(3);
    assert_eq!(p.caret().0, 6, "from below into the last row");
}

#[test]
fn rows_and_columns_from_the_menu() {
    let mut p = coffee(5);
    let pick = |p: &mut Page, key: &str| {
        p.click("table-menu");
        p.click(key);
        check(&p.rt.state.doc, key);
    };
    pick(&mut p, "t-below");
    p.typed("new");
    assert_eq!(rows(&p)[2], ["", "new"]);
    pick(&mut p, "t-above");
    assert_eq!(rows(&p).len(), 5);
    pick(&mut p, "t-row");
    pick(&mut p, "t-after");
    p.typed("last");
    assert_eq!(rows(&p)[2], ["", "new", "last"]);
    pick(&mut p, "t-before");
    assert_eq!(rows(&p)[0], ["Setting", "Value", "", ""]);
    pick(&mut p, "t-col");
    assert_eq!(rows(&p)[2], ["", "new", "last"]);
    assert_eq!(p.rt.state.toast.as_ref().unwrap().words, "Column removed");
    pick(&mut p, "t-table");
    assert_eq!(p.body(), ["p|above", "p|", "p|below"]);
    p.click("undo");
    assert_eq!(rows(&p)[2], ["", "new", "last"], "Undo in the message brings it back");
    while p.rt.state.doc.can_undo() {
        p.rt.state.doc.undo();
        check(&p.rt.state.doc, "undo");
    }
    assert_eq!(rows(&p), [["Setting", "Value"], ["Dose", "18 g"], ["Time", "28 s"]]);
}

#[test]
fn the_heading_row_can_go_but_nothing_goes_above_it() {
    let mut p = coffee(2);
    p.click("table-menu");
    assert!(!on_screen(&p, "t-above"));
    p.click("t-row");
    assert_eq!(rows(&p), [["Dose", "18 g"], ["Time", "28 s"]], "the next row has the headings now");
    check(&p.rt.state.doc, "heading");
    p.wait(1.5);
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
}

#[test]
fn backspace_takes_an_empty_row_and_an_empty_table() {
    let mut p = with(&[&["a", "b"], &["", ""], &["c", ""]], 4);
    p.key(Key::Backspace);
    assert_eq!(rows(&p), [["a", "b"], ["c", ""]]);
    assert_eq!(p.caret(), (3, 1));
    caret(&mut p, 4, 0);
    p.key(Key::Backspace);
    assert_eq!(rows(&p).len(), 2, "a row with words stays");
    let mut p = with(&[&["", ""], &["", ""]], 2);
    p.key(Key::Backspace);
    assert_eq!(p.body(), ["p|above", "p|", "p|below"]);
}

#[test]
fn lines_around_a_table_dont_run_into_it() {
    let mut p = coffee(8);
    p.key(Key::Home).key(Key::Backspace);
    assert_eq!(p.caret(), (7, 4), "into the last cell");
    assert_eq!(p.body()[7], "p|below");
    caret(&mut p, 1, 5);
    p.key(Key::Delete);
    assert_eq!(p.body()[..2], ["p|above", "th0/2|Setting"]);
    caret(&mut p, 7, 4);
    p.key(Key::Delete);
    assert_eq!(rows(&p)[2], ["Time", "28 s"]);
    let mut p = with(&[&["a", "b"]], 4);
    p.press(Key::Home, SHIFT).key(Key::Backspace).key(Key::Backspace);
    assert_eq!(p.body(), ["p|above", "th0/2|a", "th1/2|b"], "an empty line goes");
}

#[test]
fn a_selection_over_cells_empties_them() {
    let mut p = coffee(4);
    p.key(Key::Home).press(Key::Down, SHIFT).press(Key::End, SHIFT);
    p.key(Key::Backspace);
    assert_eq!(rows(&p), [["Setting", "Value"], ["", ""], ["", "28 s"]]);
    p.ctrl('z');
    assert_eq!(rows(&p)[1], ["Dose", "18 g"]);
    // From above into the table: the words go, the table stays.
    caret(&mut p, 1, 2);
    let (a, b) = (p.rt.state.doc.blocks()[1].id, p.rt.state.doc.blocks()[4].id);
    let sel = |a, at, b, bt| sandstone::doc::Sel { anchor: sandstone::doc::Pos { id: a, at }, head: sandstone::doc::Pos { id: b, at: bt } };
    p.rt.state.doc.select(sel(a, 2, b, 2), true);
    p.frames(1);
    p.typed("X");
    assert_eq!(p.body()[0], "p|abX");
    assert_eq!(rows(&p), [["", ""], ["se", "18 g"], ["Time", "28 s"]]);
    check(&p.rt.state.doc, "into");
    // All of it.
    p.ctrl('a').key(Key::Backspace);
    assert_eq!(p.body(), Vec::<String>::new());
}

#[test]
fn a_table_inside_a_longer_selection_goes() {
    let mut p = coffee(1);
    p.key(Key::Home).press(Key::End, CTRL_SHIFT).key(Key::Backspace);
    assert_eq!(p.body(), ["p|"]);
    p.ctrl('z');
    assert_eq!(rows(&p).len(), 3);
}

#[test]
fn copying_cells_gives_a_table_here_and_elsewhere() {
    let mut p = coffee(4);
    p.key(Key::Home).press(Key::Down, SHIFT).press(Key::Right, SHIFT).press(Key::End, SHIFT).ctrl('c');
    let c = p.clip.content().unwrap();
    assert!(c.text().starts_with("| Dose | 18 g |\n| --- | --- |\n| Time"), "{}", c.text());
    assert!(c.html().unwrap().contains("<th>"), "{:?}", c.html());
    caret(&mut p, 8, 5);
    p.ctrl('v');
    p.frames(2);
    let d = &p.rt.state.doc;
    check(d, "pasted");
    assert_eq!(p.body()[8], "th0/2|Dose");
    let kinds = |b: Vec<Data>| b.iter().map(|d| (d.kind, d.text.clone())).collect::<Vec<_>>();
    let all = d.data();
    let again = clip::from_html(&clip::to_html(&all[2..8]));
    assert_eq!(kinds(again), kinds(all[2..8].to_vec()), "through HTML");
    let again = clip::from_text(&clip::to_text(&all[2..8]));
    assert_eq!(kinds(again), kinds(all[2..8].to_vec()), "through plain text");
}

#[test]
fn a_table_pasted_into_cells_fills_them() {
    let mut p = coffee(7);
    p.paste_html("<table><tr><td>a</td><td>b</td></tr><tr><td>c</td><td>d</td></tr></table>", "a\tb\nc\td");
    check(&p.rt.state.doc, "filled");
    assert_eq!(rows(&p), [["Setting", "Value", ""], ["Dose", "18 g", ""], ["Time", "a", "b"], ["", "c", "d"]], "new rows and columns as needed");
    p.ctrl('z');
    assert_eq!(rows(&p), [["Setting", "Value"], ["Dose", "18 g"], ["Time", "28 s"]]);
}

#[test]
fn lines_pasted_into_a_cell_stay_in_it_and_the_rest_goes_below() {
    let mut p = coffee(4);
    p.rt.paste_content(ClipboardContent::new("one\ntwo"));
    p.frames(1);
    assert_eq!(rows(&p)[1][0], "Doseone\ntwo");
    let photo = sample::photo("coffee");
    let dir = std::env::temp_dir().join(format!("sandstone-table-{}.jpg", std::process::id()));
    std::fs::write(&dir, photo).unwrap();
    p.rt.paste_content(ClipboardContent::new("").with_files([dir.clone()]));
    p.frames(2);
    std::fs::remove_file(dir).unwrap();
    assert_eq!(p.body()[7], "pic-page|", "a picture goes under the table");
    check(&p.rt.state.doc, "picture");
}

#[test]
fn tables_from_web_pages_and_mail() {
    let texts = |h: &str| clip::from_html(h).iter().map(|d| (matches!(d.kind, Kind::Cell(_)), d.text.clone())).collect::<Vec<_>>();
    let t = |c: bool, s: &str| (c, s.to_owned());
    // End tags left out, attributes, a wide heading.
    assert_eq!(texts("<p>Before</p><TABLE class='x'><tbody><tr><th colspan=2>Wide<tr><td>a <b>b</b><td>c</table><p>After"),
        [t(false, "Before"), t(true, "Wide"), t(true, ""), t(true, "a b"), t(true, "c"), t(false, "After")]);
    // A table that only lays out a page.
    assert_eq!(texts("<table><tr><td><p>Hello</p><table><tr><td>x</td><td>y</td></tr></table></td></tr></table>"),
        [t(false, "Hello"), t(true, "x"), t(true, "y")]);
    let b = clip::from_html("<table><tr><td>a <b>bold</b></td><td><a href='https://example.com/'>link</a></td></tr></table>");
    assert_eq!((b[0].marks.len(), b[1].marks.len()), (1, 1), "marks are kept");
    assert_eq!(texts("<table><tr><td>\u{17e}aba"), [t(false, "\u{17e}aba")], "cut off in the middle");
}

#[test]
fn a_table_is_saved_and_found() {
    let mut store = Sqlite::in_memory().unwrap();
    let mut b = vec![Data::new(Kind::Title, "T")];
    b.extend(table(&[&["Setting", "Value"], &["Dose", "18 g"]]));
    sample::fill(&mut store, vec![b.clone()]);
    let mut back = store.load(1).unwrap();
    back.sort_by(|a, b| a.1.total_cmp(&b.1));
    let back: Vec<Data> = back.into_iter().map(|r| r.0).collect();
    assert_eq!(back, b);
    assert_eq!(store.search("dose", 5, &sandstone::private::Shown::all()).unwrap().0.len(), 1);
}

#[test]
fn kinds_and_shorthands_leave_cells_alone() {
    let mut p = coffee(4);
    p.press(Key::Command('1'), Mods { alt: true, ..CTRL });
    p.key(Key::Home).typed("- ").typed("/");
    assert!(p.rt.state.slash.is_none(), "no menu for blocks in a cell");
    assert_eq!(rows(&p)[1][0], "- /Dose");
    check(&p.rt.state.doc, "kinds");
    p.ctrl('a');
    p.press(Key::Command('7'), Mods { alt: true, ..CTRL });
    check(&p.rt.state.doc, "all");
    assert_eq!(p.body()[0], "quote|above");
}

#[test]
fn random_editing_never_breaks_a_table() {
    from_all(&[5, 100, 124, 154], editing_never_breaks_a_table);
}

/// Changes the table and shows where the caret went, as the menu of a table does.
fn as_the_menu(p: &mut Page, f: impl FnOnce(&mut Doc)) {
    p.rt.update(|s, tx| {
        let was = s.doc.focus();
        f(&mut s.doc);
        sandstone::editor::after(s, was, tx);
        sandstone::editor::take_back(s, tx);
    });
}

fn editing_never_breaks_a_table(seed: u64) {
    let mut seed = seed;
    let mut rnd = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    for round in 0..10 {
        let mut b = vec![text("one")];
        b.extend(table(&[&["a", "b", "c"], &["", "d", ""], &["", "", ""]]));
        b.extend(table(&[&["x", "y"], &["z", ""]]));
        b.push(Data::new(Kind::Picture(Pic { file: 5, w: 40, h: 20, width: Width::Page }), "cap"));
        b.push(Data::new(Kind::Bullet(0), "item"));
        b.extend(table(&[&["last", ""]]));
        let mut p = page(b, 5);
        let start = p.rt.state.doc.data();
        for step in 0..250 {
            let mods = if rnd(3) == 0 { SHIFT } else { Mods::NONE };
            let what = rnd(18);
            let was = (p.rt.state.picked, p.rt.state.doc.focus(), p.rt.state.doc.can_undo());
            match what {
                0..=2 => { p.typed(["a", " ", "\u{e9}", "日"][rnd(4) as usize]); }
                3 => { p.press(Key::Enter, mods); }
                4 | 5 => { p.key(Key::Backspace); }
                6 => { p.key(Key::Delete); }
                7 if p.rt.state.doc.table_here().is_some() && p.rt.state.picked.is_none() => { p.press(Key::Tab, mods); }
                8 => { p.press(if rnd(2) == 0 { Key::Up } else { Key::Down }, mods); }
                9 => { p.press(if rnd(2) == 0 { Key::Left } else { Key::Right }, mods); }
                10 => { p.ctrl(if rnd(2) == 0 { 'z' } else { 'y' }); }
                11 => { p.press(Key::Home, if rnd(6) == 0 { CTRL_SHIFT } else { mods }); }
                12 => { p.press(Key::End, if rnd(6) == 0 { CTRL_SHIFT } else { mods }); }
                13 => { p.ctrl(['x', 'c', 'v'][rnd(3) as usize]); p.frames(2); }
                14 if p.rt.state.picked.is_none() => {
                    let f = [Doc::remove_row, Doc::remove_col][rnd(2) as usize];
                    as_the_menu(&mut p, |d| f(d, 0.0));
                    p.frames(1);
                }
                15 if p.rt.state.picked.is_none() => {
                    let (f, after) = ([Doc::add_row, Doc::add_col][rnd(2) as usize], rnd(2) == 0);
                    as_the_menu(&mut p, |d| f(d, after, 0.0));
                    p.frames(1);
                }
                16 => { p.paste_html("<table><tr><td>1</td><td>2</td></tr><tr><td>3</td><td>4</td></tr></table>", "1 2 3 4"); }
                _ => {}
            }
            let (s, at) = (&p.rt.state, format!("round {round}, step {step}, did {what} from {was:?}"));
            check(&s.doc, &at);
            assert_eq!(s.doc.blocks()[0].kind, Kind::Title, "{at}");
            assert!(s.picked.is_some() || s.doc.selection().is_some(), "{at}: no caret, {:?}", s.doc.focus());
            let base = s.doc.before_all().unwrap_or_else(|e| panic!("{at}: {e}"));
            assert_eq!(base.len(), start.len(), "{at}");
        }
        while p.rt.state.doc.can_undo() {
            p.rt.state.doc.undo();
        }
        let all = |b: &[Data]| b.iter().map(|d| (d.kind, d.text.clone())).collect::<Vec<_>>();
        assert_eq!(all(&p.rt.state.doc.data()), all(&start), "round {round}");
    }
}

/// The lines of a note stand behind each other on a card and in a list, and still can be told apart.
#[test]
fn a_preview_tells_the_lines_of_a_note_apart() {
    let todo = |w: &str| Data::new(Kind::Todo { done: false, level: 0, plan: sandstone::plan::Plan::NONE }, w);
    let says = |all: Vec<Data>| { let mut b = vec![Data::new(Kind::Title, "Card")]; b.extend(all); Doc::new(b).preview() };
    assert_eq!(says(vec![todo("Charge the laser"), todo("Ask about the back door")]), "Charge the laser, Ask about the back door");
    assert_eq!(says(vec![Data::new(Kind::Heading, "Parking"), text("Client wants 40 spaces"), todo("Call the city"), text(""), text("Until Friday!"), text("Then we see.")]), "Parking. Client wants 40 spaces. Call the city. Until Friday! Then we see.");
    assert_eq!(says(vec![Data::new(Kind::Code, "let a = 1"), text("One line")]), "let a = 1 One line");
    // One line alone gets nothing.
    assert_eq!(says(vec![todo("Milk")]), "Milk");
}
