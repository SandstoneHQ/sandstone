//! Two devices that change the same note or canvas: whatever each of them does, both end up with the same.
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

use loro::{ExportMode, LoroDoc, VersionVector};
use sandstone::apps::canvas::Thing;
use sandstone::sync::shape::{self, Fact, Note, Row, Things};

/// Numbers that look random and are the same in every run.
struct Dice(u64);

impl Dice {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below.max(1) as u64) as usize
    }
}

static PEERS: AtomicU64 = AtomicU64::new(1);

/// A device as syncing sees it: what is on the disk, the document, and what of it was sent.
struct Side {
    doc: LoroDoc,
    note: Note,
    sent: VersionVector,
}

impl Side {
    fn new() -> Side {
        Side { doc: shape::doc(None, PEERS.fetch_add(1, Ordering::Relaxed)).unwrap(), note: Note::default(), sent: VersionVector::default() }
    }

    fn fold(&mut self) {
        let was = shape::note(&self.doc);
        shape::fold(&self.doc, &was, &self.note).unwrap();
        assert_eq!(shape::note(&self.doc), self.note, "the document says what is on the disk");
    }

    fn give(&mut self) -> Vec<u8> {
        self.fold();
        let out = self.doc.export(ExportMode::updates(&self.sent)).unwrap();
        self.sent = self.doc.oplog_vv();
        out
    }

    fn take(&mut self, b: &[u8]) {
        self.fold();
        self.doc.import(b).unwrap();
        self.note = shape::note(&self.doc);
    }

    fn row(&mut self, id: i64) -> &mut Row {
        self.note.rows.get_mut(&id).unwrap()
    }
}

fn row(pos: f64, kind: &str, text: &str, marks: &str) -> Row {
    Row { pos, kind: kind.into(), text: text.into(), marks: shape::tidy(marks, text) }
}

fn meet(a: &mut Side, b: &mut Side) {
    let (x, y) = (a.give(), b.give());
    a.take(&y);
    b.take(&x);
    assert_eq!(a.note, b.note);
}

/// Two devices that have the same note.
fn pair(rows: &[(i64, Row)]) -> (Side, Side) {
    let (mut a, mut b) = (Side::new(), Side::new());
    a.note.rows = rows.iter().cloned().collect();
    meet(&mut a, &mut b);
    (a, b)
}

#[test]
fn both_write_in_the_same_line() {
    let (mut a, mut b) = pair(&[(1, row(1.0, "title", "Tower", "")), (2, row(2.0, "text", "The lift is broken", ""))]);
    a.row(2).text = "The old lift is broken".into();
    b.row(2).text = "The lift is broken again".into();
    meet(&mut a, &mut b);
    assert_eq!(a.row(2).text, "The old lift is broken again");
}

#[test]
fn bold_from_one_and_words_from_the_other() {
    let (mut a, mut b) = pair(&[(1, row(1.0, "text", "Straße und 🌉 Brücke", ""))]);
    let from = "Straße und ".len();
    a.row(1).marks = shape::tidy(&format!("b {from} {} \na {} {} https://a.example/x y", from + 4, "Straße ".len(), "Straße und".len()), "Straße und 🌉 Brücke");
    b.row(1).text = "Eine Straße und 🌉 Brücke".into();
    meet(&mut a, &mut b);
    let by = "Eine ".len();
    assert_eq!(a.row(1).text, "Eine Straße und 🌉 Brücke");
    assert_eq!(a.row(1).marks, format!("a {} {} https://a.example/x y\nb {} {} ", by + "Straße ".len(), by + "Straße und".len(), by + from, by + from + 4));
    // Taken off again on the other device.
    b.row(1).marks = String::new();
    meet(&mut a, &mut b);
    assert_eq!(a.row(1).marks, "");
}

#[test]
fn a_line_gone_on_one_and_ticked_on_the_other() {
    let (mut a, mut b) = pair(&[(1, row(1.0, "todo 0", "Milk", "")), (2, row(2.0, "todo 0", "Bread", ""))]);
    a.note.rows.remove(&1);
    b.row(2).kind = "done 0".into();
    a.row(2).text = "Brown bread".into();
    meet(&mut a, &mut b);
    assert_eq!(a.note.rows, BTreeMap::from([(2, row(2.0, "done 0", "Brown bread", ""))]));
    // And it comes back with other words.
    a.note.rows.insert(1, row(1.0, "todo 0", "Oat milk", ""));
    meet(&mut a, &mut b);
    assert_eq!(b.row(1).text, "Oat milk");
}

#[test]
fn a_task_planned_on_both() {
    let (mut a, mut b) = pair(&[(1, row(1.0, "todo 0 d=20820", "Oven", "")), (2, row(2.0, "todo 0 d=20820 r=w1.16", "Bins", ""))]);
    // One moves the day, the other gives it to somebody and writes in it.
    a.row(1).kind = "todo 0 d=20824".into();
    b.row(1).kind = "todo 0 d=20820 w=7 g=4".into();
    b.row(1).text = "Clean the oven".into();
    // Both tick the same thing without a connection. It moves on once.
    a.row(2).kind = "todo 0 d=20827 r=w1.16 x=1799400000,4".into();
    b.row(2).kind = "todo 0 d=20827 r=w1.16 x=1799400300,7".into();
    meet(&mut a, &mut b);
    assert_eq!(a.note, b.note);
    let got = a.row(1).clone();
    assert_eq!((got.kind.as_str(), got.text.as_str()), ("todo 0 d=20824 w=7 g=4", "Clean the oven"));
    assert!(a.row(2).kind.starts_with("todo 0 d=20827 r=w1.16 x="), "{}", a.row(2).kind);
    // All of it comes off again.
    b.row(1).kind = "todo 0".into();
    meet(&mut a, &mut b);
    assert_eq!(a.row(1).kind, "todo 0");
}

#[test]
fn details_and_tags_of_both() {
    let (mut a, mut b) = pair(&[(1, row(1.0, "title", "T", ""))]);
    a.note.facts.insert("date".into(), Fact::N(20_500));
    a.note.tags.insert("work".into());
    b.note.facts.insert("status".into(), Fact::Word("doing".into()));
    b.note.facts.insert("pinned".into(), Fact::Is(true));
    b.note.tags.insert("tower".into());
    meet(&mut a, &mut b);
    assert_eq!((a.note.facts.len(), a.note.tags.len()), (3, 2));
    a.note.facts.remove("date");
    a.note.tags.remove("tower");
    meet(&mut a, &mut b);
    assert_eq!((b.note.facts.len(), b.note.tags.len()), (2, 1));
}

#[test]
fn a_thing_moved_by_one_and_written_on_by_the_other() {
    let read = |s: &str| shape::fields(s);
    let card = |x: i64, words: &str| read(&format!(r#"{{"is":"card","x":{x}.0,"y":5.5,"w":200.0,"words":"{words}","hue":"sun"}}"#));
    let docs = [shape::doc(None, 101).unwrap(), shape::doc(None, 102).unwrap()];
    let first = Things::from([(7, (1.0, card(10, "Ask")))]);
    shape::fold_things(&docs[0], &Things::new(), &first).unwrap();
    docs[1].import(&docs[0].export(ExportMode::all_updates()).unwrap()).unwrap();
    assert_eq!(shape::things(&docs[1]), first);
    shape::fold_things(&docs[0], &first, &Things::from([(7, (1.0, card(400, "Ask")))])).unwrap();
    shape::fold_things(&docs[1], &first, &Things::from([(7, (1.0, card(10, "Ask \\\"Ana\\\"")))])).unwrap();
    for i in [0, 1] {
        docs[1 - i].import(&docs[i].export(ExportMode::all_updates()).unwrap()).unwrap();
    }
    assert_eq!(shape::things(&docs[0]), shape::things(&docs[1]));
    let (pos, f) = &shape::things(&docs[0])[&7];
    let t = Thing::read(7, *pos, &shape::joined(f)).unwrap();
    assert_eq!(Thing::read(7, 1.0, &t.write()), Some(t.clone()));
    assert!(t.write().contains(r#""x":400"#) && t.write().contains(r#"Ask \"Ana\""#), "{}", t.write());
}

/// One change that somebody could make.
fn change(s: &mut Side, d: &mut Dice) {
    let ids: Vec<i64> = s.note.rows.keys().copied().collect();
    let any = |d: &mut Dice| ids.get(d.next(ids.len())).copied();
    let words = ["a", "né", "🌉", "word ", "\n", "🇷🇸", "e\u{301}", " the lift"];
    match d.next(9) {
        0 | 1 => {
            let id = 1 + PEERS.fetch_add(1, Ordering::Relaxed) as i64 * if d.next(2) == 0 { 1 } else { -1 };
            let kind = ["text", "todo 0", "bullet 1", "h2", "cell 3 1 head"][d.next(5)];
            s.note.rows.insert(id, row(d.next(1000) as f64 / 7.0, kind, words[d.next(8)], ""));
        }
        2 => drop(any(d).and_then(|id| s.note.rows.remove(&id))),
        3 => if let Some(id) = any(d) { s.row(id).pos = d.next(1000) as f64 / 3.0 },
        4 => if let Some(id) = any(d) { s.row(id).kind = ["text", "done 0", "quote", "code"][d.next(4)].into() },
        5 => if let Some(id) = any(d) {
            // Marks anywhere, over each other too.
            let text = s.row(id).text.clone();
            let mut edges: Vec<usize> = text.char_indices().map(|c| c.0).chain([text.len()]).collect();
            edges.dedup();
            let mut lines: Vec<String> = (0..d.next(4)).map(|_| {
                let (a, b) = (edges[d.next(edges.len())], edges[d.next(edges.len())]);
                format!("{} {} {} {}", ["b", "i", "m", "c"][d.next(4)], a.min(b), a.max(b), "")
            }).collect();
            if d.next(3) == 0 {
                lines.push(format!("{} 0 {} https://{}.example", ["a", "n"][d.next(2)], text.len(), d.next(3)));
            }
            s.row(id).marks = shape::tidy(&lines.join("\n"), &text);
        },
        _ => if let Some(id) = any(d) {
            let mut t: Vec<char> = s.row(id).text.chars().collect();
            let at = d.next(t.len() + 1);
            let end = (at + d.next(4)).min(t.len());
            let new = words[d.next(8)].chars().collect::<Vec<_>>();
            t.splice(at..end, new);
            let r = s.row(id);
            r.text = t.into_iter().collect();
            r.marks = String::new();
        },
    }
}

#[test]
fn any_changes_on_three_devices_end_the_same() {
    for seed in 1..=60 {
        let mut d = Dice(seed * 7919);
        let mut all = [Side::new(), Side::new(), Side::new()];
        // What the server has: everything that was sent, in the order it came.
        let mut log: Vec<(usize, Vec<u8>)> = Vec::new();
        let mut heard = [0; 3];
        for _ in 0..80 {
            let i = d.next(3);
            match d.next(6) {
                0 => {
                    let b = all[i].give();
                    log.push((i, b));
                }
                1 => while heard[i] < log.len() {
                    // Its own come back too, as after a lost answer.
                    let b = log[heard[i]].1.clone();
                    all[i].take(&b);
                    heard[i] += 1;
                },
                _ => change(&mut all[i], &mut d),
            }
        }
        for (i, s) in all.iter_mut().enumerate() {
            log.push((i, s.give()));
        }
        for (i, s) in all.iter_mut().enumerate() {
            for (_, b) in &log[heard[i]..] {
                s.take(b);
            }
        }
        assert_eq!(all[0].note, all[1].note, "seed {seed}");
        assert_eq!(all[1].note, all[2].note, "seed {seed}");
    }
}

// In the note that is open.

mod open {
    use super::Dice;
    use sandstone::doc::{Data, Doc, Kind, Pos, Sel};

    fn line(id: u64, kind: Kind, text: &str) -> Data {
        Data { id, ..Data::new(kind, text) }
    }

    fn doc() -> Doc {
        Doc::load(vec![(line(1, Kind::Title, "Tower"), 1.0), (line(2, Kind::Text, "The lift is broken"), 2.0), (line(3, Kind::Text, "Ask Ana"), 3.0)])
    }

    fn rows(d: &Doc) -> Vec<(Data, f64)> {
        d.blocks().iter().map(|b| (b.data(), b.pos)).collect()
    }

    fn words(d: &Doc) -> Vec<String> {
        d.blocks().iter().map(|b| b.edit.text.clone()).collect()
    }

    #[test]
    fn the_caret_stays_between_the_same_letters() {
        let mut d = doc();
        d.caret(2, "The lift".len());
        let mut r = rows(&d);
        r[1].0.text = "The old lift is broken again".into();
        r.insert(1, (line(9, Kind::Text, "New"), 1.5));
        assert!(d.take_in(r.clone()));
        assert_eq!(d.selection(), Some(Sel::caret(2, "The old lift".len())));
        assert!(!d.has_changes(), "what somebody else wrote is not written again");
        assert!(!d.take_in(r.clone()), "the same again changes nothing");
        // A selection too, and when its line goes it is at the end of the one before.
        d.select(Sel { anchor: Pos { id: 2, at: 4 }, head: Pos { id: 2, at: 12 } }, false);
        r.retain(|x| x.0.id != 2);
        assert!(d.take_in(r));
        assert_eq!(d.selection(), Some(Sel::caret(9, 3)));
    }

    #[test]
    fn undo_takes_back_only_what_was_done_here() {
        let mut d = doc();
        d.caret(2, 0);
        d.type_text("Oh. ", 0.0);
        d.caret(3, "Ask Ana".len());
        d.enter(5.0);
        d.type_text("and Marko", 6.0);
        let mine = words(&d);
        let mut r = rows(&d);
        r[1].0.text.push_str(" since May");
        r.insert(2, (line(9, Kind::Text, "Somebody else"), 2.5));
        r[3].0.text = "Ask Ana today".into();
        d.take_in(r);
        let both = words(&d);
        while d.undo() {}
        assert_eq!(words(&d), ["Tower", "The lift is broken since May", "Somebody else", "Ask Ana today"]);
        while d.redo() {}
        assert_eq!(words(&d), both);
        assert_eq!(mine.len() + 1, both.len());
    }

    #[test]
    fn undo_of_a_line_that_somebody_else_wrote_in_keeps_their_words() {
        let mut d = doc();
        d.caret(3, "Ask Ana".len());
        d.enter(0.0);
        d.type_text("Milk", 1.0);
        let mut r = rows(&d);
        r[3].0.text = "Milk and bread".into();
        d.take_in(r);
        while d.undo() {}
        assert_eq!(words(&d), ["Tower", "The lift is broken", "Ask Ana", " and bread"]);
    }

    #[test]
    fn two_who_write_at_the_same_place_are_not_mixed() {
        // Each picks a place without knowing of the other, so now and then they are the same one.
        let mut mixed = 0;
        for _ in 0..400 {
            let write = |who: &str| {
                let mut d = doc();
                d.caret(2, "The lift is broken".len());
                for i in 0..5 {
                    d.enter(i as f64 * 9.0);
                    d.type_text(&format!("{who}{i}"), i as f64 * 9.0 + 1.0);
                }
                d
            };
            let mut all = rows(&write("a"));
            all.extend(rows(&write("b")).into_iter().filter(|r| r.0.id > 3));
            all.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.0.id.cmp(&b.0.id)));
            let who: Vec<char> = all.iter().filter(|r| r.0.id > 3).map(|r| r.0.text.chars().next().unwrap()).collect();
            let turns = who.windows(2).filter(|w| w[0] != w[1]).count();
            assert_eq!(who.len(), 10);
            mixed += usize::from(turns != 1);
        }
        assert!(mixed <= 10, "{mixed} of 400");
    }

    #[test]
    fn anything_that_arrives_between_anything_that_is_done() {
        for seed in 1..=300u64 {
            let mut d = doc();
            let mut dice = Dice(seed * 104_729);
            let mut next = 100;
            for step in 0..60 {
                let now = step as f64 * 2.0;
                let ids: Vec<(u64, usize)> = d.blocks().iter().map(|b| (b.id, b.edit.text.len())).collect();
                let (id, len) = ids[dice.next(ids.len())];
                match dice.next(9) {
                    0 | 1 => { d.caret(id, dice.next(len + 1)); d.type_text(["né ", "a", "🌉"][dice.next(3)], now) }
                    2 => { d.caret(id, dice.next(len + 1)); d.enter(now) }
                    3 => { d.caret(id, dice.next(len + 1)); d.backspace(now); }
                    4 => { d.undo(); }
                    5 => { d.redo(); }
                    _ => {
                        let mut r = rows(&d);
                        d.take_changes();
                        let i = 1 + dice.next(r.len());
                        match dice.next(3) {
                            0 if r.len() > 2 => drop(r.remove(i.min(r.len() - 1))),
                            1 => {
                                next += 1;
                                let pos = r[i - 1].1 + 1e-7;
                                r.insert(i, (line(next, Kind::Text, "theirs"), pos));
                            }
                            _ => {
                                let t = &mut r[i - 1].0.text;
                                let at = (0..=dice.next(t.len() + 1)).rev().find(|a| t.is_char_boundary(*a)).unwrap();
                                t.insert_str(at, "ü!");
                            }
                        }
                        d.take_in(r);
                        assert!(!d.has_changes());
                    }
                }
                assert_eq!(d.blocks()[0].kind, Kind::Title, "seed {seed}");
                assert!(d.blocks().iter().skip(1).all(|b| b.kind != Kind::Title), "seed {seed}");
                let mut seen = std::collections::HashSet::new();
                assert!(d.blocks().iter().all(|b| seen.insert(b.id)), "seed {seed}");
                if let Some(s) = d.selection() {
                    let b = d.get(s.head.id).expect("the caret is somewhere");
                    assert!(b.edit.text.is_char_boundary(s.head.at), "seed {seed}");
                }
            }
        }
    }
}
