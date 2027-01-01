//! The right button, on everything that stands for something.
mod common;

use common::*;
use sandstone::popup::Menu;
use sandstone::sample;

fn scene(name: &str) -> Page {
    let mut a = sample::app();
    sample::SCENES.iter().find(|x| x.0 == name).unwrap_or_else(|| panic!("no {name}")).1(&mut a);
    let mut p = Page::new(a);
    p.wait(1.0);
    // A page of a plugin is drawn on a thread of its own.
    for _ in 0..200 {
        if name != "light-plans" || p.rt.elements().iter().any(|e| e.key.as_deref().is_some_and(|k| k.starts_with("task"))) { break }
        std::thread::sleep(std::time::Duration::from_millis(20));
        p.wait(0.1);
    }
    p
}

/// Which menu is open, and of what.
fn opened(p: &Page) -> String {
    match &p.rt.state.menu {
        Some(Menu::Plan { block, .. }) => format!("task {block}"),
        Some(Menu::Note { id, .. }) => format!("note {id}"),
        Some(Menu::Folder { id, .. }) => format!("folder {id}"),
        Some(Menu::Tag { id, tag, .. }) => format!("tag {tag} {id}"),
        Some(Menu::Dash { .. }) => "dashboard".into(),
        Some(_) => "another".into(),
        None => "nothing".into(),
    }
}

/// The right button on the first of those whose key begins so. What opened, and the key that was pressed.
fn right(p: &mut Page, begins: &str) -> (String, String) {
    let hex = |k: &str| k.strip_prefix(begins).is_some_and(|r| k == begins || begins.ends_with([':', '-']) || !r.is_empty() && r.chars().all(|c| c.is_ascii_hexdigit()));
    let (k, v) = p.rt.elements().iter().filter(|e| !e.inert && e.visible[2] > 6.0 && e.visible[3] > 6.0).find_map(|e| Some((e.key.clone().filter(|k| hex(k))?, e.visible)))
        .unwrap_or_else(|| panic!("nothing begins with {begins}"));
    let (x, y) = (v[0] + v[2].min(120.0) / 2.0, v[1] + v[3] / 2.0);
    p.rt.pointer_move(x, y);
    p.rt.secondary_down(x, y);
    p.rt.secondary_up(x, y);
    p.wait(0.2);
    (opened(p), k)
}

fn id(k: &str, begins: &str) -> u64 { u64::from_str_radix(&k[begins.len()..], 16).unwrap() }

#[test]
fn a_task_a_card_and_an_event_have_a_menu_wherever_they_are() {
    for (at, begins) in [("light-today", "task"), ("light-project-page", "task"), ("light-plans", "task")] {
        let mut p = scene(at);
        let (m, k) = right(&mut p, begins);
        assert_eq!(m, format!("task {}", id(&k, begins)), "{at}");
        // It is at the pointer and not over the words of the task, and all of it is in the window.
        let (r, w) = (p.rt.elements(), p.rt.state.window.get());
        let (of, menu) = (r.iter().find(|e| e.key.as_deref() == Some(&k)).unwrap().rect, r.iter().find(|e| e.key.as_deref() == Some("menu")).unwrap().rect);
        assert!(menu[0] >= of[0] + of[2].min(120.0) / 2.0, "{at}: {menu:?} over {of:?}");
        assert!(menu[0] + menu[2] <= w.0 && menu[1] >= 0.0 && menu[1] + menu[3] <= w.1, "{at}: {menu:?} in {w:?}");
    }
    for (at, begins) in [("light-today", "card"), ("light-project-page", "event")] {
        let mut p = scene(at);
        let (m, k) = right(&mut p, begins);
        assert_eq!(m, format!("note {}", id(&k, begins)), "{at}");
    }
    let mut p = scene("light-today");
    let (x, y) = p.rt.elements().iter().find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("today-n") && k != "today-note" && k != "today-news")).map(|e| (e.visible[0] + 40.0, e.visible[1] + e.visible[3] / 2.0)).unwrap();
    p.rt.pointer_move(x, y);
    p.rt.secondary_down(x, y);
    p.rt.secondary_up(x, y);
    p.wait(0.2);
    assert!(opened(&p).starts_with("note "), "{}", opened(&p));
}

#[test]
fn a_project_has_the_menu_of_its_folder() {
    let mut p = scene("light-projects");
    let (m, k) = right(&mut p, "project");
    assert_eq!(m, format!("folder {}", id(&k, "project")));
}

#[test]
fn a_tag_has_its_menu_in_the_sidebar_and_on_a_note() {
    let mut p = scene("light-studio");
    let (m, k) = right(&mut p, "side-tag-");
    let tag = k["side-tag-".len()..].to_owned();
    assert_eq!(m, format!("tag {tag} 0"));
    // There is no note to take it from.
    assert!(p.rt.find("t-drop").is_none() && p.rt.find("t-every").is_some());
    p.click("t-all");
    p.wait(0.3);
    assert_eq!(p.rt.state.scope, sandstone::library::Scope::Tag(sandstone::tags::fixed(&tag)));
    let mut p = scene("light-studio");
    let on = p.rt.state.open.as_ref().unwrap().id;
    let (m, k) = right(&mut p, "tag:");
    assert_eq!(m, format!("tag {} {on}", &k["tag:".len()..]));
    assert!(p.rt.find("t-drop").is_some());
}

#[test]
fn what_is_in_a_note_shows_what_can_be_done_with_it() {
    for at in ["light-picture", "light-file"] {
        let mut p = scene(at);
        p.rt.state.picked = None;
        p.frames(2);
        right(&mut p, "pic");
        assert!(p.rt.state.picked.is_some(), "{at}");
        assert!(p.rt.take_url_requests().is_empty(), "{at} was opened");
    }
    let mut p = scene("light-dash");
    assert_eq!(right(&mut p, "dash-head").0, "dashboard");
}
