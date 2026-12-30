//! Lists the font files in assets/fonts, so the app builds with or without them. On Windows it also puts the icon and the
//! version into the program.

use std::{env, fs, path::Path};

fn main() {
    println!("cargo::rerun-if-changed=assets/fonts");
    let dir = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/fonts");
    let mut files: Vec<_> = fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "ttf" || x == "otf")).collect();
    files.sort();
    let list: String = files.iter().map(|p| format!("include_bytes!({:?}),", p.display().to_string())).collect();
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("fonts.rs");
    fs::write(out, format!("pub static FONTS: &[&[u8]] = &[{list}];\n")).unwrap();
    #[cfg(windows)]
    {
        use rune_update::win_install::resources::{Resources, embed};
        let version = env::var("CARGO_PKG_VERSION").unwrap();
        embed(&Resources::new(Path::new("packaging/icon.ico"), Path::new("packaging/sandstone.manifest"), "sandstone.exe", &version)
            .names("Sandstone", "Sandstone", "UpTech doo")).unwrap();
    }
}
