//! The vaults that Obsidian knows on this computer, so that nobody has to look for theirs. Its list is only read.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Vault {
    pub name: String,
    pub path: PathBuf,
    /// Where it is, as people say it: "Documents", or "iCloud".
    pub place: String,
}

/// Where Obsidian keeps its list, below the home folder. The last is how Flatpak has it.
const LISTS: &[&str] = if cfg!(target_os = "macos") {
    &["Library/Application Support/obsidian/obsidian.json"]
} else if cfg!(windows) {
    &["AppData/Roaming/obsidian/obsidian.json"]
} else {
    &[".config/obsidian/obsidian.json", ".var/app/md.obsidian.Obsidian/config/obsidian/obsidian.json"]
};

/// Those that are still there. The one that is open comes first, then those that were used last.
pub fn known(home: &Path) -> Vec<Vault> {
    let mut all: Vec<(bool, i64, Vault)> = Vec::new();
    for list in LISTS {
        let Ok(words) = std::fs::read_to_string(home.join(list)) else { continue };
        let Ok(v) = rune_json::parse_owned(&words) else { continue };
        for (_, x) in v.get("vaults").and_then(|v| v.as_object()).into_iter().flatten() {
            let Some(path) = x.get("path").and_then(|p| p.as_str()).map(PathBuf::from) else { continue };
            let Some(name) = path.file_name().map(|n| n.to_string_lossy().into_owned()) else { continue };
            if !path.is_dir() || all.iter().any(|a| a.2.path == path) { continue }
            let (open, used) = (x.get("open").and_then(|o| o.as_bool()).unwrap_or(false), x.get("ts").and_then(|t| t.as_i64()).unwrap_or(0));
            let place = place(home, &path);
            all.push((open, used, Vault { name, path, place }));
        }
    }
    all.sort_by_key(|(open, used, _)| (!open, std::cmp::Reverse(*used)));
    all.into_iter().map(|a| a.2).collect()
}

fn place(home: &Path, path: &Path) -> String {
    let up = path.parent().unwrap_or(path);
    match up.strip_prefix(home) {
        Ok(p) if p.as_os_str().is_empty() => "Your home folder".into(),
        Ok(p) if p.starts_with("Library/Mobile Documents") => "iCloud".into(),
        Ok(p) => p.iter().map(|x| x.to_string_lossy()).collect::<Vec<_>>().join(" / "),
        Err(_) => up.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_said_as_people_say_it() {
        let home = Path::new("/Users/me");
        for (path, says) in [("/Users/me/Vault", "Your home folder"), ("/Users/me/Documents/Work/Vault", "Documents / Work"), ("/Users/me/Library/Mobile Documents/iCloud~md~obsidian/Documents/Vault", "iCloud"), ("/Volumes/Stick/Vault", "/Volumes/Stick")] {
            assert_eq!(place(home, Path::new(path)), says);
        }
    }
}
