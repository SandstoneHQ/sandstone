//! Leaves accounts of two people after random work in TO/SEED, made by this version and its server.
mod common;
#[path = "common/server.rs"]
mod server;
use common::*;
use rune::Key;
use rune_json::json;
use sandstone::{app::App, doc::{Data, Kind}, store::Sqlite};
use server::*;
use std::path::PathBuf;

fn note(title: &str, lines: &[&str]) -> Vec<Data> { std::iter::once(Data::new(Kind::Title, title)).chain(lines.iter().map(|l| text(l))).collect() }

fn work(d: &mut Device, studio: u64, rnd: &mut dyn FnMut(usize) -> usize) {
    let notes: Vec<u64> = d.app().notes.iter().map(|h| h.id).collect();
    let folders: Vec<u64> = d.app().folders.iter().map(|f| f.id).collect();
    let spaces: Vec<Option<u64>> = d.app().all_spaces().collect();
    let some = |v: &[u64], i: usize| v.get(i % v.len().max(1)).copied();
    match rnd(17) {
        0..=4 => if d.app().open.is_some() {
            let line = rnd(d.app().doc.len());
            let b = d.app().doc.blocks()[line].id;
            d.p.rt.state.doc.caret(b, 0);
            d.p.typed(["x", "yz", "\n", "word "][rnd(4)]);
        },
        5 => if d.app().open.is_some() { d.p.ctrl('z'); },
        6 | 7 => if let Some(id) = some(&notes, rnd(99)) { d.p.rt.state.open_note(id); d.p.wait(0.1); },
        8 => d.p.rt.update(|s, tx| s.new_note(tx)),
        9 | 10 => if let Some(id) = some(&notes, rnd(99)) { let to = some(&folders, rnd(99)); d.p.rt.update(move |s, tx| s.move_note(id, to, tx)); },
        11 | 12 => { let up = some(&folders, rnd(99)).filter(|_| rnd(2) == 0); d.p.rt.state.add_folder(&format!("F{}", rnd(100)), up); }
        13 => if let Some(id) = some(&folders, rnd(99)) { d.p.rt.update(move |s, tx| s.remove_folder(id, tx)); },
        14 => if let Some(id) = some(&folders, rnd(99)) { d.p.rt.update(move |s, tx| s.remove_folders(&[id], true, tx)); },
        15 => if spaces.len() < 4 { d.p.rt.state.add_space(&format!("S{}", rnd(100))); } else if let Some(id) = spaces.iter().flatten().copied().find(|x| *x != studio) { d.p.rt.update(move |s, tx| s.remove_space(id, None, tx)); },
        _ => if let Some(id) = some(&notes, rnd(99)) { let to = spaces[rnd(spaces.len())]; d.p.rt.update(move |s, tx| s.move_note_to(id, to, None, tx)); },
    }
}

#[test]
fn leaves() {
    let Some(to) = std::env::var_os("TO").map(PathBuf::from) else { return };
    let seed: u64 = std::env::var("SEED").unwrap().parse().unwrap();
    std::fs::create_dir_all(&to).unwrap();
    let mut s = Server::start(&format!("leaves{seed}")).unwrap();
    let (ana, bo) = (s.pays("ana@example.com"), s.pays("bo@example.com"));
    let open = |name: &str, store| App::new(Box::new(filled(Sqlite::open(&to.join(name)).unwrap(), store)));
    let mut a = Device::of(&s, open("ana.notes", (0..6).map(|i| note(&format!("Note {i}"), &["alpha", "beta", "gamma"])).collect()));
    let mut b = Device::of(&s, open("bo.notes", vec![note("Bo", &["his own"])]));
    a.sign_in(&ana);
    b.sign_in(&bo);
    until(&mut [&mut a, &mut b], "signed in", |d| d.iter().all(|d| d.done()));
    let studio = a.p.rt.state.add_space("Studio");
    until(&mut [&mut a, &mut b], "the space", |d| d[0].done());
    a.ask("POST", &format!("/spaces/{studio}/invites"), Some(&json!({ "email": "bo@example.com" }))).unwrap();
    until(&mut [&mut a, &mut b], "invited", |d| !d[1].app().sync.me.as_ref().unwrap().invites.is_empty());
    let i = b.app().sync.me.as_ref().unwrap().invites[0].id;
    b.ask("POST", &format!("/invites/{i}"), None).unwrap();
    until(&mut [&mut a, &mut b], "he is in", |d| d[1].app().all_spaces().any(|x| x == Some(studio)));
    let mut c = Device::of(&s, open("laptop.notes", Vec::new()));
    c.sign_in(&s.again("ana@example.com"));
    until(&mut [&mut a, &mut b, &mut c], "all are in", |d| d.iter().all(|d| d.done()));
    let mut n = seed;
    let mut rnd = move |most: usize| { n = n.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (n >> 33) as usize % most.max(1) };
    let mut all = vec![a, b, c];
    for round in 0..4 {
        if round == 2 { s.down() }
        for _ in 0..50 {
            let i = rnd(3);
            work(&mut all[i], studio, &mut rnd);
            let i = rnd(3);
            all[i].p.wait(0.05 * rnd(12) as f64);
        }
        if round == 2 { s.back() }
        until(&mut all.iter_mut().collect::<Vec<_>>(), "all is sent", |d| d.iter().all(|d| d.done()));
    }
    // Every other one has something that isn't sent yet, and was closed like that.
    if seed % 2 == 1 {
        s.down();
        for _ in 0..40 { let i = rnd(3); work(&mut all[i], studio, &mut rnd); all[i].p.wait(0.3); }
    }
    for d in &mut all { d.p.rt.state.save_now(); assert!(d.p.rt.state.saver.settle(std::time::Duration::from_secs(10))); }
    drop(all);
    std::thread::sleep(std::time::Duration::from_millis(500));
    s.dump_to(&to.join("server.sql"));
}
