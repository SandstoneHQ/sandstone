//! What has to be right before the app can be packed for people.

/// Packing stops at a library whose licence isn't one we allow, on every system. Better to know that here.
#[test]
fn every_library_has_a_licence_we_allow() {
    let out = std::env::temp_dir().join(format!("sandstone-licences-{}.txt", std::process::id()));
    let went = std::process::Command::new("python3").arg("tools/licences.py").arg(&out).current_dir(env!("CARGO_MANIFEST_DIR")).output().expect("Python");
    let text = std::fs::read_to_string(&out).unwrap_or_default();
    let _ = std::fs::remove_file(&out);
    assert!(went.status.success(), "{}", String::from_utf8_lossy(&went.stderr));
    assert!(text.contains("loro ") && text.contains("Figtree (OFL-1.1)"));
    assert!(text.contains("Paweł Kuna") && text.contains("Lucide Contributors"), "the icons too");
    assert!(!text.contains("sandstone-android"), "our own parts are not somebody else's");
}

/// A copy that somebody built may have their changes in it or another server, so our next version must not replace it.
#[test]
fn only_copies_we_give_out_update_themselves() {
    let read = |f: &str| std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(f)).unwrap();
    let line = read("bin/pack").lines().find(|l| l.contains("export SANDSTONE_OWN")).unwrap().to_owned();
    for (own, want) in [("", "none"), ("1", "1")] {
        let out = std::process::Command::new("sh").arg("-euc").arg(format!("{line}; echo \"${{SANDSTONE_OWN:-none}}\"")).env("OWN", own).env("SANDSTONE_OWN", "left over").output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), want);
    }
    assert!(read("bin/mac").contains("OWN=1") && read("src/app.rs").contains("&& !update::OWN {"));
}

/// Built on GitHub, where nobody says which server, the app has to know ours. One that a person builds has none.
#[test]
fn what_people_download_knows_our_server() {
    let pack = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("bin/pack")).unwrap();
    let line = pack.lines().find(|l| l.contains("export SANDSTONE_SERVER")).unwrap();
    for (own, set, want) in [("", "", "https://api.usesandstone.com"), ("", "https://other.example", "https://other.example"), ("1", "", "none")] {
        let out = std::process::Command::new("sh").arg("-euc").arg(format!("{line}; echo \"${{SANDSTONE_SERVER:-none}}\"")).env("OWN", own).env("SANDSTONE_SERVER", set).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), want);
    }
}

/// The first files for people had the home folder of whoever built them in thousands of places.
#[test]
fn what_people_download_names_no_computer() {
    let pack = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("bin/pack")).unwrap();
    let builds: Vec<_> = pack.lines().filter(|l| l.contains("cargo build") || l.contains("GNU_RUSTFLAGS=")).collect();
    assert!(builds.iter().filter(|l| l.contains("$quiet")).count() == 3, "{builds:?}");
    let check = pack.lines().find(|l| l.starts_with("nameless()")).expect("a look into the finished program");
    for (says, ok) in [("/build/x.rs", true), ("/home/somebody/x.rs", false)] {
        let f = std::env::temp_dir().join(format!("sandstone-named-{}", std::process::id()));
        std::fs::write(&f, says).unwrap();
        let out = std::process::Command::new("sh").arg("-euc").arg(format!("{check}; nameless \"$0\"")).arg(&f).env("HOME", "/home/somebody").output().unwrap();
        let _ = std::fs::remove_file(&f);
        assert_eq!(out.status.success(), ok, "{says}");
    }
    assert_eq!(pack.matches("\n    nameless ").count() + pack.matches("\nnameless \"").count(), 2, "both the Mac app and the Linux program are looked into");
}

/// Everything in the repository can be read by anybody. What a build leaves behind has the folders of this computer in it.
#[test]
fn nothing_a_build_leaves_is_in_the_repository() {
    let out = std::process::Command::new("git").args(["ls-files"]).current_dir(env!("CARGO_MANIFEST_DIR")).output().unwrap();
    let wrong: Vec<_> = String::from_utf8_lossy(&out.stdout).lines().filter(|l| l.split('/').any(|p| p == "target" || p == "__pycache__") || l.ends_with(".env") || l.ends_with(".db")).map(str::to_owned).collect();
    assert!(wrong.is_empty(), "{wrong:?}");
}

/// Two sample documents had the home folder of whoever made them inside, one of them zipped and one in two bytes a letter.
#[test]
fn no_file_names_the_folders_of_this_computer() {
    let look = r#"
import io, os, subprocess, sys, zipfile
home = os.path.expanduser("~") + "/"
marks = [home.encode(), home.encode("utf-16le"), home.replace("/", "%2F").encode()]
def has(b):
    if any(m in b for m in marks): return True
    if b[:2] != b"PK": return False
    try: return any(has(zipfile.ZipFile(io.BytesIO(b)).read(n)) for n in zipfile.ZipFile(io.BytesIO(b)).namelist())
    except zipfile.BadZipFile: return False
assert has(b"x" + home.encode("utf-16le"))
for f in subprocess.check_output(["git", "ls-files"], text=True).splitlines():
    if os.path.isfile(f) and has(open(f, "rb").read()): print(f)
"#;
    let out = std::process::Command::new("python3").arg("-c").arg(look).current_dir(env!("CARGO_MANIFEST_DIR")).output().expect("Python");
    assert!(out.status.success() && out.stdout.is_empty(), "{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
}

/// The menu of Linux says what it is for. What somebody wrote there themselves is theirs.
#[test]
fn only_our_own_place_in_the_menu_is_put_right() {
    let made = "[Desktop Entry]\nType=Application\nName=Sandstone\nExec=\"/home/a b/bin/sandstone\" %U\nIcon=sandstone\nCategories=Development;\nX-Rune-Managed=true\n";
    let new = sandstone::update::entry(made).unwrap();
    assert!(new.contains("\nCategories=Office;\n") && !new.contains("Development") && new.contains("\nX-Rune-Managed=true\n"), "{new}");
    assert!(new.contains("\nExec=\"/home/a b/bin/sandstone\" %U\n") && new.ends_with("Name=Quick note\nExec=\"/home/a b/bin/sandstone\" --quick\n"), "{new}");
    assert_eq!(sandstone::update::entry(&new), None, "once is enough");
    assert_eq!(sandstone::update::entry(&made.replace("X-Rune-Managed=true\n", "")), None, "that one isn't ours");
}

/// A phone has another `update`, which this computer never builds. What the rest of the app asks of it has to be there too.
#[test]
fn the_phone_has_all_that_the_app_asks_of_updating() {
    fn read(at: &std::path::Path, out: &mut Vec<String>) {
        for f in std::fs::read_dir(at).unwrap().map(|f| f.unwrap().path()) {
            if f.is_dir() { read(&f, out) } else if f.extension().is_some_and(|e| e == "rs") && !["main.rs", "update.rs", "update_pocket.rs"].iter().any(|n| f.ends_with(n)) { out.push(std::fs::read_to_string(f).unwrap()) }
        }
    }
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let there = std::fs::read_to_string(src.join("update_pocket.rs")).unwrap();
    let mut all = Vec::new();
    read(&src, &mut all);
    let asked: std::collections::BTreeSet<&str> = all.iter().flat_map(|t| t.split("update::").skip(1)).filter_map(|t| t.split(|c: char| !c.is_alphanumeric() && c != '_').next()).filter(|n| !n.is_empty()).collect();
    assert!(asked.contains("OWN") && asked.contains("VERSION"), "{asked:?}");
    for n in asked { assert!(["const", "fn", "struct"].iter().any(|k| there.contains(&format!("pub {k} {n}"))), "a phone has no update::{n}") }
}

/// Every sentence says exactly what happens. These were in the app once, and nobody could know what they meant.
#[test]
fn the_app_speaks_plainly() {
    const VAGUE: [&str; 26] = [
        "goes along", "come along", "comes along", "on their way", "on its way", "his device in", "let you in", "lets you in", "is let in", "for good", "sealed box", "a door", "it off the board",
        "aken off the board", "ive it to somebody", "they come up", "everybody off", "just now", "made up", "one after another", "That place", "kept it", "Hearing what", "gave you", "Let them in", "Your letters",
    ];
    fn look(at: &std::path::Path, found: &mut Vec<String>) {
        for e in std::fs::read_dir(at).unwrap().map(|e| e.unwrap().path()) {
            if e.is_dir() { look(&e, found); continue }
            if e.extension().is_none_or(|x| x != "rs") { continue }
            for (n, line) in std::fs::read_to_string(&e).unwrap().lines().enumerate() {
                // Every second part between quotes is something that is shown.
                let shown = !line.trim_start().starts_with("//") && !line.contains("assert") && line.split('"').skip(1).step_by(2).any(|w| VAGUE.iter().any(|v| w.contains(v)));
                if shown { found.push(format!("{}:{}: {}", e.display(), n + 1, line.trim())) }
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut found = Vec::new();
    look(&root.join("src"), &mut found);
    for app in ["calendar", "canvas", "kanban", "people", "table", "tasks"] { look(&root.join("kit/examples").join(app).join("src"), &mut found) }
    assert!(found.is_empty(), "say what happens in plain words:\n{}", found.join("\n"));
}
