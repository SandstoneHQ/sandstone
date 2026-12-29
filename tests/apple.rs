//! Notes from Apple Notes. On this computer a script answers as the app on a Mac does.

mod common;

use common::Page;
use sandstone::app::App;
use sandstone::store::Sqlite;

#[cfg(unix)]
#[test]
fn apple_notes_come_with_folders_and_pictures() {
    use std::os::unix::fs::PermissionsExt;
    let at = std::env::temp_dir().join(format!("sandstone-apple-{}", std::process::id()));
    std::fs::create_dir_all(&at).unwrap();
    let run = at.join("notes");
    let gif = "R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7";
    let lines = [
        r#"{"total":3}"#.to_owned(),
        format!(r#"{{"folder":["Notes","House"],"title":"Roof","body":"<div><h1>Roof</h1></div>\n<div>Call <b>Mara</b></div><div><img src=\"data:image/gif;base64,{gif}\"></div><ul><li>Tiles</li></ul>","created":1700000000000,"edited":1700000100000,"locked":false}}"#),
        r#"{"folder":["Notes"],"title":"Safe","body":"","created":1700000000000,"edited":1700000100000,"locked":true}"#.into(),
        r#"{"folder":["Notes"],"title":"Plain","body":"<div>Plain</div><div>Words &amp; more</div>","created":1700000000000,"edited":1700000100000,"locked":false}"#.into(),
    ];
    std::fs::write(at.join("said"), lines.join("\n")).unwrap();
    std::fs::write(&run, format!("#!/bin/sh\ncat '{}'\n", at.join("said").display())).unwrap();
    std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o755)).unwrap();
    let ok = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", "child_reads_apple_notes", "--nocapture"]).env("SANDSTONE_APPLE_NOTES", &run).output().unwrap();
    std::fs::remove_dir_all(&at).unwrap();
    assert!(ok.status.success(), "{}{}", String::from_utf8_lossy(&ok.stdout), String::from_utf8_lossy(&ok.stderr));
}

/// Run by the one above, which says where the notes come from.
#[test]
fn child_reads_apple_notes() {
    if std::env::var_os("SANDSTONE_APPLE_NOTES").is_none() { return }
    let mut p = Page::new(App::new(Box::new(Sqlite::in_memory().unwrap())));
    p.frames(2);
    p.click("first-bring");
    p.frames(4);
    p.click("bring-3");
    for _ in 0..1000 {
        p.frames(1);
        if p.rt.state.bringing.is_none() { break }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    p.wait(0.3);
    let s = &p.rt.state;
    let mut titles: Vec<_> = s.notes.iter().map(|h| h.title.as_str()).collect();
    titles.sort_unstable();
    assert_eq!(titles, ["Plain", "Roof"]);
    let roof = s.notes.iter().find(|h| h.title == "Roof").unwrap();
    assert_eq!((roof.created, roof.edited), (1_700_000_000, 1_700_000_100));
    assert_eq!(s.folder(roof.folder.unwrap()).unwrap().name, "House");
    assert!(p.rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|t| t.contains("Safe") && t.contains("locked"))));
    let id = roof.id;
    p.click("bring-fine");
    p.rt.state.open_note(id);
    p.rt.invalidate();
    p.wait(0.3);
    assert_eq!(p.body(), ["p|Call Mara", "pic-page|", "ul0|Tiles"]);
}
