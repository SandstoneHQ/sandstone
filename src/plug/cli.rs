//! What somebody who makes a plugin does in a terminal: `sandstone plugin ...`.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use super::about::Want;
use super::{GUIDE, about, cell};

/// The kit, so that a plugin can be made without getting anything from anywhere but Rust itself.
const KIT: [(&str, &str); 9] = [
    ("kit/Cargo.toml", include_str!("../../kit/Cargo.toml")), ("kit/README.md", include_str!("../../kit/README.md")), ("kit/src/lib.rs", include_str!("../../kit/src/lib.rs")), ("kit/src/day.rs", include_str!("../../kit/src/day.rs")),
    ("kit/src/tall.rs", include_str!("../../kit/src/tall.rs")), ("kit/src/json.rs", include_str!("../../kit/src/json.rs")), ("kit/src/keep.rs", include_str!("../../kit/src/keep.rs")), ("kit/src/piece.rs", include_str!("../../kit/src/piece.rs")), ("kit/src/testing.rs", include_str!("../../kit/src/testing.rs")),
];

/// The file in `sandstone plugin FILE`, which is for the window to open.
pub fn asked(args: &[OsString], at: Option<&Path>) -> Option<PathBuf> {
    let i = args.iter().position(|a| a == "plugin")?;
    let f = args.get(i + 1).filter(|f| !matches!(f.to_str(), Some("new" | "check" | "guide")))?;
    let f = Path::new(f);
    Some(at.map_or_else(|| f.to_owned(), |at| at.join(f)))
}

/// Everything but opening a file, which gives None.
pub fn main(args: &[String]) -> Option<i32> {
    let done = match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["guide"] => Ok(GUIDE.to_owned()),
        ["new", name] => new(Path::new(name)),
        ["check", file] => check(Path::new(file)),
        // A wrong one is told here, where somebody is looking, and not only in the window.
        [file] if !matches!(file, "new" | "check") => match check(Path::new(file)) { Ok(_) => return None, Err(e) => Err(e) },
        _ => Err("sandstone plugin new NAME, sandstone plugin FILE, sandstone plugin check FILE or sandstone plugin guide".into()),
    };
    Some(match done {
        Ok(words) => { println!("{}", words.trim_end()); 0 }
        Err(why) => { eprintln!("{why}"); 1 }
    })
}

pub fn check(file: &Path) -> Result<String, String> {
    let len = std::fs::metadata(file).map_err(|e| format!("{}: {e}", file.display()))?.len();
    if len > cell::LARGEST as u64 { return Err("A plugin is at most 8 MB.".into()) }
    let body = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let a = cell::about(&body)?;
    let mut has: Vec<String> = Vec::new();
    if a.page { has.push("a page".into()) }
    if !a.block.is_empty() { has.push(format!("a block in notes, \u{201c}{}\u{201d}", a.block)) }
    has.extend(a.commands.iter().map(|c| format!("the command \u{201c}{}\u{201d}", c.1)));
    let wants = a.wants.iter().map(|(w, why)| format!("  {}{}", says(w), if why.is_empty() { String::new() } else { format!(": {why}") })).collect::<Vec<_>>();
    Ok(format!("{} {} ({}), {} KB\nHas {}\n{}", a.name, a.number(), a.id, len.div_ceil(1024), has.join(", "),
        if wants.is_empty() { "Wants nothing but to keep its own things".to_owned() } else { format!("Wants to\n{}", wants.join("\n")) }))
}

fn says(w: &Want) -> String {
    super::window::does(w)
}

/// "Water Log" is called water-log in files.
fn slug(name: &str) -> String {
    name.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_ascii_lowercase).collect::<Vec<_>>().join("-")
}

pub fn new(at: &Path) -> Result<String, String> {
    let said = at.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let name = slug(said);
    if name.is_empty() || name.starts_with(|c: char| c.is_ascii_digit()) { return Err("A plugin needs a name that begins with a letter, such as water.".into()) }
    let at = at.with_file_name(&name);
    if at.exists() { return Err(format!("{} is there already.", at.display())) }
    let mut title = name.replace('-', " ");
    title[..1].make_ascii_uppercase();
    let id = format!("{name}.{}", "you");
    debug_assert!(about::is_id(&id));
    let put = |p: &str, words: &str| {
        let p = at.join(p);
        p.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&p, words)).map_err(|e| format!("{}: {e}", p.display()))
    };
    for (p, words) in KIT { put(p, words)? }
    put("Cargo.toml", &format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[lib]\ncrate-type = [\"cdylib\"]\n\n[dependencies]\nsandstone-plugin = {{ path = \"kit\" }}\n\n[profile.release]\nopt-level = \"s\"\nlto = true\ncodegen-units = 1\nstrip = true\n"))?;
    put("plugin.json", &format!("{{\n  \"id\": \"{id}\",\n  \"name\": \"{title}\",\n  \"version\": \"0.1.0\",\n  \"by\": \"\",\n  \"about\": \"\",\n  \"icon\": \"star\",\n  \"color\": \"#3f7a52\",\n  \"kit\": 1,\n  \"page\": true\n}}\n"))?;
    put("src/lib.rs", FIRST)?;
    put("AGENTS.md", GUIDE)?;
    put("CLAUDE.md", "@AGENTS.md\n")?;
    put(".gitignore", "target\n")?;
    Ok(format!("{title} is in {0}\n\n  cd {0}\n  rustup target add wasm32-unknown-unknown\n  cargo test\n  cargo build --release --target wasm32-unknown-unknown\n  sandstone plugin target/wasm32-unknown-unknown/release/{1}.wasm\n\nSandstone adds it again whenever you build it. AGENTS.md has everything you can do. An AI such as Claude reads it by itself, so tell it what you want.", at.display(), name.replace('-', "_")))
}

const FIRST: &str = r#"use sandstone::*;

#[derive(Default)]
struct Mine {
    n: i64,
}

impl Plugin for Mine {
    fn start(app: &mut App) -> Mine {
        Mine { n: app.load("n").num() as i64 }
    }

    fn draw(&self, _: &App) -> Piece {
        column([
            text(self.n.to_string()).size(40.0).weight(650),
            button("Add one").strong().on("add"),
        ])
        .gap(12.0)
    }

    fn event(&mut self, e: Event, app: &mut App) {
        if let Event::Press("add") = e {
            self.n += 1;
            app.save("n", self.n);
        }
    }
}

sandstone::plugin!(Mine, "../plugin.json");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_counts() {
        let mut t = testing::Test::<Mine>::new();
        t.press("add");
        assert!(t.says("1"));
        // It is still there when the plugin starts again.
        t.again();
        assert!(t.says("1"));
    }
}
"#;
