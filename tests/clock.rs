//! Sandstone stays open while the day, the month and the time zone change. Each runs in a process of its own, because the time is one for all of it.
mod common;

use common::*;
use sandstone::apps::{Id, Page as At};
use sandstone::{sample, when};

/// Runs `name` again in Belgrade, and there it does what it is for.
fn alone(name: &str) -> bool {
    if std::env::var_os("SANDSTONE_ALONE").is_some() { return true }
    let out = std::process::Command::new(std::env::current_exe().unwrap()).args([name, "--exact", "--nocapture"])
        .env("SANDSTONE_ALONE", "1").env("TZ", "Europe/Belgrade").env_remove("SANDSTONE_DAYS_AHEAD").output().unwrap();
    assert!(out.status.success(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    false
}

/// Seconds since 1970 of a time in UTC.
fn utc(y: i64, m: i64, d: i64, h: i64, min: i64, s: i64) -> i64 { when::day(y, m, d).unwrap() * 86_400 + h * 3600 + min * 60 + s }

fn says(p: &Page) -> Vec<String> { p.rt.elements().into_iter().filter(|e| !e.exiting).filter_map(|e| e.text.map(|t| t.to_string())).collect() }

fn has(p: &Page, words: &str) -> bool { says(p).iter().any(|x| x == words) }

fn headings(p: &Page) -> Vec<String> {
    p.rt.elements().into_iter().filter(|e| !e.exiting && e.rect[0] > 220.0 && e.rect[0] < 500.0).filter_map(|e| e.text.map(|t| t.to_string())).filter(|t| ["Today", "Yesterday", "This week", "This month", "Earlier"].contains(&t.as_str())).collect()
}

fn settle(p: &mut Page) {
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.wait(1.0);
    let t = std::time::Instant::now();
    while p.rt.state.plugs.busy() && t.elapsed().as_secs() < 20 { p.frames(1) }
    p.frames(3);
}

/// Nobody touches it, and the time goes on to `at`. It has to have asked to be woken by then.
fn sleeps_until(p: &mut Page, at: i64) {
    let left = (at - when::now()) as f64;
    let wake = p.rt.next_wake().expect("it wakes by itself").as_secs_f64();
    assert!(wake <= left, "it wakes in {wake} seconds, and {left} are left");
    when::be(at);
    p.wait(1.0);
    settle(p);
}

#[test]
fn it_stays_open_over_midnight() {
    if !alone("it_stays_open_over_midnight") { return }
    when::be(utc(2026, 12, 31, 22, 59, 30));
    let mut p = Page::new(sample::work());
    p.rt.update(|s, tx| s.visit(At::Notes, tx));
    settle(&mut p);
    // The headings over the notes, with nothing else that would wake it.
    assert!(headings(&p).starts_with(&["Today".into()]) && p.rt.state.apps.page == At::Notes, "{:?}", headings(&p));
    sleeps_until(&mut p, utc(2026, 12, 31, 23, 0, 5));
    assert!(headings(&p).starts_with(&["Yesterday".into()]), "{:?}", headings(&p));
    when::be(utc(2026, 12, 31, 22, 59, 30));
    p.rt.update(|s, tx| s.visit(At::Today, tx));
    settle(&mut p);
    assert!(has(&p, "Thursday 31 December"), "{:?}", says(&p));
    sleeps_until(&mut p, utc(2026, 12, 31, 23, 0, 5));
    assert!(has(&p, "Friday 1 January") && !has(&p, "Thursday 31 December"), "{:?}", says(&p));
    // Calendar is a plugin, which has to be told.
    when::be(utc(2027, 1, 31, 22, 59, 30));
    p.rt.update(|s, tx| s.visit(At::One(Id::Calendar), tx));
    settle(&mut p);
    assert!(has(&p, "January 2027"), "{:?}", says(&p));
    sleeps_until(&mut p, utc(2027, 1, 31, 23, 0, 5));
    assert!(has(&p, "February 2027") && !has(&p, "January 2027"), "{:?}", says(&p));
}

#[test]
fn the_clocks_change_while_it_is_open() {
    if !alone("the_clocks_change_while_it_is_open") { return }
    when::be(utc(2027, 3, 28, 0, 59, 30));
    let mut p = Page::new(sample::work());
    settle(&mut p);
    let wall = |p: &Page| { let w = p.rt.state.wall(); (w.minute() / 60, w.minute() % 60, p.rt.state.offset) };
    assert_eq!(wall(&p), (1, 59, 3600));
    sleeps_until(&mut p, utc(2027, 3, 28, 1, 0, 5));
    assert_eq!(wall(&p), (3, 0, 7200));
    // And back in autumn, where the same hour comes twice.
    when::be(utc(2027, 10, 31, 0, 59, 30));
    settle(&mut p);
    assert_eq!(wall(&p), (2, 59, 7200));
    sleeps_until(&mut p, utc(2027, 10, 31, 1, 0, 5));
    assert_eq!(wall(&p), (2, 0, 3600));
}
