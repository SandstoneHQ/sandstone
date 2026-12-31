//! Themes, the look of the page and keeping both.
mod common;

use common::*;
use rune::Key;
use sandstone::app::App;
use sandstone::looks;
use sandstone::over::Over;
use sandstone::popup::Menu;
use sandstone::prefs::{Mode, Prefs};
use sandstone::store::Sqlite;
use sandstone::theme::{Face, Look, Size};
use sandstone::sizes::For;
use sandstone::themes::{self, Palette, Rgb, Seed, contrast, parse, write};

fn seed(paper: &str, ink: &str, accent: &str) -> Seed {
    let c = |s| parse(s).unwrap();
    Seed { name: "Mine".into(), paper: c(paper), ink: c(ink), accent: c(accent), hues: None }
}

#[test]
fn every_theme_has_the_colours_of_the_design() {
    let want = include_str!("data/themes.txt");
    let got: Vec<String> = themes::all().iter().map(line).collect();
    let want: Vec<&str> = want.lines().filter(|l| !l.starts_with('#')).collect();
    assert_eq!(want.len(), 43);
    assert_eq!(got, want);
}

fn line(p: &Palette) -> String {
    let mut out = vec![p.id.clone(), u8::from(p.dark).to_string()];
    out.extend([p.bg, p.paper, p.lift, p.ink, p.soft, p.accent, p.on_accent].map(write));
    out.push(format!("{}{:02x}", write(p.mark.0), p.mark.1));
    out.extend([p.over, p.seg].map(write));
    out.extend(p.hues.map(write));
    out.join(" ")
}

#[test]
fn text_reads_in_every_theme() {
    for p in themes::all() {
        for (what, c, on, need) in [("text", p.ink, p.paper, 4.5), ("quiet text", p.soft, p.paper, 4.5), ("quiet text below", p.soft, p.bg, 4.5),
            ("quiet text in a menu", p.soft, p.lift, 4.5), ("the cursor", p.accent, p.paper, 3.0), ("today", p.on_accent, p.accent, 4.4), ("a message", [255; 3], p.over, 4.5)] {
            assert!(contrast(c, on) >= need, "{}: {what} is {:.2} to 1", p.name, contrast(c, on));
        }
    }
}

fn read(name: &str, text: &str) -> [String; 3] {
    let s = themes::from_file(name, text).unwrap_or_else(|| panic!("no theme in {name}"));
    [s.paper, s.ink, s.accent].map(write)
}

#[test]
fn themes_are_read_from_files_of_other_programs() {
    let want = ["#1e1e2e", "#cdd6f4", "#f5e0dc"].map(String::from);
    assert_eq!(read("ghostty", "palette = 1=#f38ba8\nbackground = 1e1e2e\nforeground = cdd6f4\ncursor-color = f5e0dc\ncursor-text = 11111b"), want);
    assert_eq!(read("kitty", "# a theme\nforeground              #cdd6f4\nbackground              #1e1e2e\nselection_foreground    #1e1e2e\ncursor                  #f5e0dc"), want);
    assert_eq!(read("alacritty", "[colors.primary]\nbackground = \"#1e1e2e\"\nforeground = \"#cdd6f4\"\n[colors.cursor]\ntext = \"#1e1e2e\"\ncursor = \"#f5e0dc\""), want);
    assert_eq!(read("vim", "hi clear\nhi Normal guifg=#cdd6f4 guibg=#1e1e2e\n")[..2], want[..2]);
    let base = "base00: \"1e1e2e\"\nbase05: \"cdd6f4\"\nbase08: \"f38ba8\"\nbase0A: \"f9e2af\"\nbase0B: \"a6e3a1\"\nbase0D: \"89b4fa\"\nbase0E: \"cba6f7\"";
    let s = themes::from_file("base16", base).unwrap();
    assert_eq!(s.hues.unwrap().map(write), ["#f38ba8", "#cba6f7", "#a6e3a1", "#f9e2af", "#89b4fa"]);
    let part = |k: &str, c: [f32; 3]| format!("<key>{k}</key><dict><key>Blue Component</key><real>{}</real><key>Green Component</key><real>{}</real><key>Red Component</key><real>{}</real></dict>", c[2], c[1], c[0]);
    let plist = format!("<plist><dict>{}{}</dict></plist>", part("Background Color", [0.0, 0.0, 0.2]), part("Foreground Color", [1.0, 1.0, 1.0]));
    assert_eq!(read("iterm", &plist), ["#000033", "#ffffff", "#ffffff"]);
}

#[test]
fn a_file_without_a_theme_is_refused() {
    for s in ["", "hello", "background = blue\nforeground = red", "background = #12345\nforeground = #abcdef", "background = é1e1e2e\nforeground = #ффф", "<plist></plist>", "palette = 1", "hi Normal guibg=NONE"] {
        assert_eq!(themes::from_file("x", s), None, "{s}");
    }
}

#[test]
fn settings_come_back_as_they_were() {
    let p = Prefs { mode: Mode::Dark, light: "fog".into(), dark: "own".into(), own: Some(seed("#101010", "#fefefe", "#ff0000")),
        look: Look { face: Face::Serif, size: Size(20), wide: true }, vim: true };
    assert_eq!(Prefs::read(&p.write()), p);
    assert_eq!(Prefs::read(&Prefs::default().write()), Prefs::default());
    // Whatever is in there, the app opens.
    let odd = Prefs::read("mode sideways\nlight nothing\ndark white\nown #12 x\nsize\nface comic\n\u{0}");
    assert_eq!((odd.chosen(false).id, odd.chosen(true).id), ("white".into(), "graphite".into()));
}

#[test]
fn the_theme_follows_the_computer_until_told_not_to() {
    let mut p = Prefs::default();
    assert_eq!((p.is_dark(false), p.is_dark(true)), (false, true));
    p.choose("nord", true);
    assert_eq!((p.mode, p.dark.as_str()), (Mode::Auto, "nord"), "the side in use changes, and it still follows");
    p.choose("fog", true);
    assert_eq!((p.mode, p.light.as_str(), p.dark.as_str()), (Mode::Light, "fog", "nord"));
}

fn palette(p: &Page) -> String {
    p.rt.state.palette().id
}

fn open(p: &mut Page) {
    p.click("themes");
}

#[test]
fn a_theme_is_found_shown_and_kept_from_the_keyboard() {
    let mut p = page(vec![text("words")], 1);
    open(&mut p);
    p.typed("grap");
    p.frames(2);
    let Some(Over::Themes(w)) = &p.rt.state.over else { panic!("the window closed") };
    assert_eq!((w.peek.as_deref(), palette(&p).as_str()), (Some("graphite"), "white"), "only looking so far");
    p.key(Key::Enter);
    p.frames(2);
    assert_eq!(palette(&p), "graphite");
    assert!(p.rt.state.over.is_some(), "the window stays, to compare");
    p.key(Key::Escape);
    p.frames(2);
    assert!(p.rt.state.over.is_none());
    p.typed("!");
    p.frames(2);
    assert_eq!(p.rt.state.doc.blocks()[1].edit.text, "words!", "the keyboard is back in the note");
}

#[test]
fn arrows_show_themes_and_escape_leaves_the_old_one() {
    let mut p = page(vec![text("words")], 1);
    open(&mut p);
    p.key(Key::Down);
    p.key(Key::Down);
    p.frames(2);
    let Some(Over::Themes(w)) = &p.rt.state.over else { panic!("the window closed") };
    assert_eq!(w.peek.as_deref(), Some("fog"));
    p.key(Key::Escape);
    p.frames(2);
    assert_eq!(palette(&p), "white");
}

#[test]
fn a_theme_is_chosen_with_the_mouse() {
    let mut p = page(vec![text("words")], 1);
    open(&mut p);
    p.click("theme-fog");
    assert_eq!(palette(&p), "fog");
    p.click("use-dark");
    assert_eq!((palette(&p), p.rt.state.prefs.mode), ("graphite".into(), Mode::Dark));
    p.click("follow");
    assert_eq!((palette(&p), p.rt.state.prefs.mode), ("fog".into(), Mode::Auto));
    p.click("themes-dark");
    p.click("theme-black");
    assert_eq!(palette(&p), "black");
}

#[test]
fn a_theme_is_made_from_three_colours() {
    let mut p = page(vec![text("words")], 1);
    open(&mut p);
    p.click("own-paper");
    p.frames(3);
    p.typed("#203040");
    p.frames(2);
    let own = p.rt.state.prefs.own.clone().expect("a theme of one's own");
    assert_eq!((write(own.paper), palette(&p)), ("#203040".into(), "own".into()));
    let white: Rgb = parse("#1a1a1a").unwrap();
    assert_eq!(own.ink, white, "the text is the one it started with, and the window says it is hard to read");
    p.key(Key::Escape);
    p.frames(2);
    assert!(p.rt.state.over.is_some(), "only the colour closes");
    p.click("own-ink");
    p.frames(3);
    p.typed("#ffffff");
    p.key(Key::Enter);
    p.frames(2);
    assert_eq!(p.rt.state.prefs.own.as_ref().unwrap().ink, [255; 3]);
    assert!(p.rt.state.palette().dark);
}

#[test]
fn a_theme_is_added_from_a_file() {
    let mut p = page(vec![text("words")], 1);
    open(&mut p);
    let dir = std::env::temp_dir().join(format!("sandstone-theme-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (good, bad) = (dir.join("Evening.conf"), dir.join("letter.txt"));
    std::fs::write(&good, "background #101418\nforeground #e0e0e0\ncursor #ffcc00\n").unwrap();
    std::fs::write(&bad, "Dear all").unwrap();
    assert_eq!(looks::add_file(&mut p.rt.state, &bad), "No theme found in that file");
    assert_eq!(palette(&p), "white");
    assert_eq!(looks::add_file(&mut p.rt.state, &good), "Evening added");
    p.frames(2);
    assert_eq!((palette(&p), p.rt.state.palette().name), ("own".into(), "Evening".into()));
    std::fs::remove_file(good).unwrap();
    std::fs::remove_file(bad).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn the_page_changes_its_type_size_and_width() {
    let mut p = page(vec![text("words")], 1);
    p.click("look");
    assert!(matches!(p.rt.state.menu, Some(Menu::Look)));
    for k in ["face-serif", "size-more", "width-wide", "mode-dark"] {
        p.click(k);
    }
    let s = &p.rt.state;
    assert_eq!((s.prefs.look, s.prefs.mode), (Look { face: Face::Serif, size: Size(17), wide: true }, Mode::Dark));
    assert_eq!(s.theme().page_w(), 1000.0);
    p.click("all-themes");
    assert!(p.rt.state.over.is_some() && p.rt.state.menu.is_none());
}

#[test]
fn looks_are_there_after_a_restart() {
    let path = std::env::temp_dir().join(format!("sandstone-looks-{}.db", std::process::id()));
    let mut p = Page::new(App::new(Box::new(Sqlite::open(&path).unwrap())));
    p.rt.state.set_prefs(|p, _| { p.choose("newsprint", false); p.look.face = Face::Mono });
    p.rt.state.close();
    drop(p);
    let p = Page::new(App::new(Box::new(Sqlite::open(&path).unwrap())));
    assert_eq!((palette(&p), p.rt.state.prefs.look.face), ("newsprint".into(), Face::Mono));
    drop(p);
    for end in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{end}", path.display()));
    }
}

#[test]
fn search_takes_a_theme() {
    let mut p = page(vec![text("words")], 1);
    p.ctrl('k');
    p.frames(2);
    p.typed("theme newsp");
    assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
    p.frames(3);
    p.key(Key::Enter);
    p.frames(3);
    assert_eq!(palette(&p), "newsprint");
    assert!(p.rt.state.find.is_none());
}

#[test]
fn bold_is_bold_in_every_typeface() {
    // A weight that isn't in the files falls back to the plain one, and nothing says so.
    for face in [Face::Sans, Face::Serif, Face::Mono] {
        let mut d = text("words words");
        let mut plain = page(vec![d.clone()], 1);
        d.marks.push(rune::MarkRange::new(0..5, rune::Mark::Bold));
        let mut bold = page(vec![d], 1);
        for p in [&mut plain, &mut bold] {
            p.rt.state.set_prefs(|p, _| p.look.face = face);
            p.rt.invalidate();
            p.frames(2);
        }
        assert_ne!(plain.picture(), bold.picture(), "{face:?}");
    }
}

#[test]
fn a_size_is_for_everything_a_folder_or_one_note() {
    let mut p = Page::new(sandstone::sample::app());
    p.frames(3);
    let folder = p.rt.state.open.as_ref().unwrap().folder.unwrap();
    let note = p.rt.state.open.as_ref().unwrap().id;
    let size = |p: &Page| p.rt.state.theme().writing();
    assert_eq!((size(&p), p.rt.state.size_here().1), (16.0, For::All));
    p.click("look");
    p.click("size-less");
    assert_eq!(size(&p), 15.0);
    // This folder larger, and the rest as it was.
    p.click("for-folder");
    p.click("size-more");
    p.click("size-more");
    assert_eq!((size(&p), p.rt.state.size_here().1, p.rt.state.prefs.look.size), (17.0, For::Folder(folder), Size(15)));
    // This one note larger still.
    p.click("for-note");
    p.click("size-more");
    assert_eq!((size(&p), p.rt.state.size_here().1), (18.0, For::Note(note)));
    p.key(Key::Escape);
    let of = |p: &Page, inside: bool| p.rt.state.notes.iter().find(|h| h.id != note && h.trashed.is_none() && (h.folder == Some(folder)) == inside && (inside || !h.folder.is_some_and(|f| p.rt.state.path(f).contains(&folder)))).unwrap().id;
    let (near, far) = (of(&p, true), of(&p, false));
    for (id, n) in [(near, 17.0), (far, 15.0), (note, 18.0)] {
        p.rt.state.open_note(id);
        assert!(p.rt.state.saver.settle(std::time::Duration::from_secs(60)));
        p.frames(3);
        assert_eq!(size(&p), n);
    }
    // For the folder again, which forgets that of the note. Then for everything.
    p.click("look");
    p.click("for-folder");
    assert_eq!((size(&p), p.rt.state.size_here().1), (18.0, For::Folder(folder)));
    p.click("for-all");
    assert_eq!((size(&p), p.rt.state.size_here().1, &p.rt.state.sizes), (15.0, For::All, &Default::default()));
    p.key(Key::Escape);
    // The keys that every program has for it.
    let cmd = rune::Mods { cmd: true, ..rune::Mods::NONE };
    p.press(Key::Text("=".into()), cmd);
    assert_eq!(size(&p), 16.0);
    p.press(Key::Text("+".into()), cmd);
    p.press(Key::Text("-".into()), cmd);
    p.press(Key::Text("-".into()), cmd);
    assert_eq!(size(&p), 15.0);
    p.press(Key::Text("0".into()), cmd);
    assert_eq!((size(&p), p.rt.state.prefs.look.size), (16.0, Size::default()));
    // The column stays as wide as it was.
    assert_eq!(p.rt.state.theme().page_w(), 736.0);
}

#[test]
fn sizes_are_there_after_a_restart() {
    let path = std::env::temp_dir().join(format!("sandstone-sizes-{}.db", std::process::id()));
    let mut p = Page::new(App::new(Box::new(Sqlite::open(&path).unwrap())));
    p.rt.update(|s, tx| { s.welcome = false; s.new_note(tx) });
    p.typed("One");
    p.click("look");
    p.click("for-note");
    p.click("size-more");
    let note = p.rt.state.open.as_ref().unwrap().id;
    p.rt.state.close();
    drop(p);
    let mut p = Page::new(App::new(Box::new(Sqlite::open(&path).unwrap())));
    p.rt.state.open_note(note);
    assert_eq!(p.rt.state.size_here(), (Size(17), For::Note(note)));
    drop(p);
    for end in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{end}", path.display()));
    }
}
