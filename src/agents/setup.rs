//! Tells an agent about Sandstone, by adding one entry to its settings and taking it out again.
//!
//! Those files belong to somebody else and may hold comments, so they are not read and written anew: the entry goes
//! into the text, everything else stays letter for letter, and the result is checked before it takes the file's place.
//!
//! Where each keeps them was read in their own documentation on 26 December 2026.

use std::ops::Range;
use std::path::{Path, PathBuf};

use rune_json::Value;

const NAME: &str = "sandstone";
const GROUP: &str = "mcpServers";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Json { kind: bool, tools: bool },
    Toml,
}

/// A file of settings.
#[derive(Clone, Debug)]
pub struct Place {
    pub file: PathBuf,
    kind: Kind,
}

/// The files that this agent reads.
pub fn places(id: &str, home: &Path) -> Vec<Place> {
    let real = std::env::var_os("HOME").is_some_and(|h| Path::new(&h) == home);
    let moved = |key: &str, usual: &str| std::env::var_os(key).filter(|d| real && !d.is_empty()).map_or_else(|| home.join(usual), PathBuf::from);
    let json = |file: PathBuf, kind: bool, tools: bool| Place { file, kind: Kind::Json { kind, tools } };
    match id {
        "claude" => {
            let desk = if cfg!(target_os = "macos") { "Library/Application Support/Claude" } else if cfg!(windows) { "AppData/Roaming/Claude" } else { ".config/Claude" };
            let (code, desk) = (home.join(".claude.json"), home.join(desk));
            let both = [(code.exists() || home.join(".claude").exists() || !desk.exists()).then(|| json(code, true, false)), desk.exists().then(|| json(desk.join("claude_desktop_config.json"), false, false))];
            both.into_iter().flatten().collect()
        }
        "cursor" => vec![json(home.join(".cursor/mcp.json"), true, false)],
        // VS Code reads the same file.
        "copilot" => vec![json(moved("COPILOT_HOME", ".copilot").join("mcp-config.json"), true, true)],
        // And the ChatGPT app this one.
        "openai" => vec![Place { file: moved("CODEX_HOME", ".codex").join("config.toml"), kind: Kind::Toml }],
        _ => Vec::new(),
    }
}

/// As people write it, with `~` for their folder.
pub fn short(file: &Path, home: &Path) -> String {
    file.strip_prefix(home).map_or_else(|_| file.display().to_string(), |f| format!("~/{}", f.display()))
}

fn quoted(s: &str) -> String {
    rune_json::to_string(&Value::from(s)).unwrap_or_default()
}

fn entry(kind: Kind, id: &str, program: &str, pad: &str) -> String {
    match kind {
        Kind::Json { kind, tools } => {
            let mut all = Vec::new();
            if kind { all.push("\"type\": \"stdio\"".to_owned()) }
            all.push(format!("\"command\": {}", quoted(program)));
            all.push(format!("\"args\": [\"mcp\", {}]", quoted(id)));
            if tools { all.push("\"tools\": [\"*\"]".to_owned()) }
            format!("{{\n{pad}  {}\n{pad}}}", all.join(&format!(",\n{pad}  ")))
        }
        // It gives up on a call after a minute otherwise, and a card may wait longer than that.
        Kind::Toml => format!("[mcp_servers.{NAME}]\ncommand = {}\nargs = [\"mcp\", {}]\ntool_timeout_sec = 600\n", quoted(program), quoted(id)),
    }
}

/// What is added, to show before it is.
pub fn shown(p: &Place, id: &str, program: &str) -> String {
    match p.kind {
        Kind::Toml => entry(p.kind, id, program, "").trim_end().to_owned(),
        k => format!("\"{NAME}\": {}", entry(k, id, program, "")),
    }
}

/// Adds the entry, or writes it again when it is there.
pub fn add(id: &str, home: &Path, program: &str) -> Result<(), String> {
    each(id, home, true, |p, text| match p.kind {
        Kind::Toml => toml(text, Some(&entry(p.kind, id, program, ""))),
        k => put(text, |pad| entry(k, id, program, pad)),
    })
}

/// Takes it out.
pub fn drop(id: &str, home: &Path) -> Result<(), String> {
    each(id, home, false, |p, text| match p.kind { Kind::Toml => toml(text, None), Kind::Json { .. } => cut(text) })
}

fn each(id: &str, home: &Path, make: bool, f: impl Fn(&Place, &str) -> Result<String, &'static str>) -> Result<(), String> {
    for p in places(id, home) {
        let name = short(&p.file, home);
        let text = match std::fs::read_to_string(&p.file) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => if make { String::new() } else { continue },
            Err(_) => return Err(format!("{name} can\u{2019}t be read")),
        };
        let new = f(&p, &text).map_err(|why| format!("{name} {why}, so nothing was changed there"))?;
        if new != text {
            save(&p.file, &new).map_err(|_| format!("{name} can\u{2019}t be written"))?;
        }
    }
    Ok(())
}

/// The whole file or none of it, in the place where it really is, for the same people as before.
fn save(file: &Path, text: &str) -> std::io::Result<()> {
    let file = std::fs::canonicalize(file).unwrap_or_else(|_| file.to_owned());
    let dir = file.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let new = dir.join(format!(".{}.sandstone-{}", file.file_name().unwrap_or_default().to_string_lossy(), std::process::id()));
    let done = (|| {
        use std::io::Write;
        let mut o = std::fs::File::options();
        o.write(true).create_new(true);
        // There are keys in some of these.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let mut f = o.open(&new)?;
        if let Ok(m) = std::fs::metadata(&file) { f.set_permissions(m.permissions())? }
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&new, &file)
    })();
    if done.is_err() { let _ = std::fs::remove_file(&new); }
    done
}

// JSON, with comments and commas at the end as these apps allow them.

const BAD: &str = "isn\u{2019}t written as expected";

struct Member {
    name: String,
    key: usize,
    value: Range<usize>,
}

struct Object {
    /// After the `{`, and before the `}`.
    inside: Range<usize>,
    members: Vec<Member>,
    /// After a comma that nothing follows.
    comma: Option<usize>,
}

fn skip(s: &str, mut i: usize) -> usize {
    loop {
        let rest = &s[i..];
        let next = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
        i += rest.len() - next.len();
        if next.starts_with("//") {
            i += next.find('\n').unwrap_or(next.len());
        } else if next.starts_with("/*") {
            i += next.find("*/").map_or(next.len(), |n| n + 2);
        } else {
            return i;
        }
    }
}

fn string(s: &str, i: usize) -> Option<usize> {
    let b = s.as_bytes();
    if b.get(i) != Some(&b'"') { return None }
    let mut at = i + 1;
    while at < b.len() {
        match b[at] {
            b'\\' => at += 2,
            b'"' => return Some(at + 1),
            _ => at += 1,
        }
    }
    None
}

/// Where the value that starts here ends.
fn value(s: &str, i: usize) -> Option<usize> {
    match s.as_bytes().get(i)? {
        b'"' => string(s, i),
        b'{' => object(s, i).map(|o| o.inside.end + 1),
        b'[' => {
            let mut at = skip(s, i + 1);
            loop {
                match s.as_bytes().get(at)? {
                    b']' => return Some(at + 1),
                    b',' => at = skip(s, at + 1),
                    _ => at = skip(s, value(s, at)?),
                }
            }
        }
        _ => {
            let n = s[i..].find(|c: char| !(c.is_alphanumeric() || matches!(c, '-' | '+' | '.'))).unwrap_or(s.len() - i);
            (n > 0).then_some(i + n)
        }
    }
}

fn object(s: &str, i: usize) -> Option<Object> {
    let b = s.as_bytes();
    if b.get(i) != Some(&b'{') { return None }
    let mut o = Object { inside: i + 1..i + 1, members: Vec::new(), comma: None };
    let mut at = skip(s, i + 1);
    loop {
        if b.get(at)? == &b'}' {
            o.inside.end = at;
            return Some(o);
        }
        let end = string(s, at)?;
        let name = rune_json::parse_owned(&s[at..end]).ok()?.as_str()?.to_owned();
        let colon = skip(s, end);
        if b.get(colon)? != &b':' { return None }
        let from = skip(s, colon + 1);
        let to = value(s, from)?;
        o.members.push(Member { name, key: at, value: from..to });
        o.comma = None;
        at = skip(s, to);
        match b.get(at)? {
            b',' => {
                o.comma = Some(at + 1);
                at = skip(s, at + 1);
            }
            b'}' => {}
            _ => return None,
        }
    }
}

/// The spaces before the line that `at` is on, or nothing when something else is before it.
fn pad(s: &str, at: usize) -> Option<&str> {
    let line = s[..at].rfind('\n')? + 1;
    s[line..at].chars().all(|c| c == ' ' || c == '\t').then(|| &s[line..at])
}

/// Adds a member at the end of an object that is itself this far in.
fn insert(s: &str, o: &Object, name: &str, outer: &str, value: &dyn Fn(&str) -> String) -> String {
    let deep = o.members.first().and_then(|m| pad(s, m.key)).map_or_else(|| format!("{outer}  "), str::to_owned);
    let new = format!("{}: {}", quoted(name), value(&deep));
    match o.members.last() {
        Some(last) => {
            let (at, comma) = o.comma.map_or((last.value.end, ","), |c| (c, ""));
            format!("{}{comma}\n{deep}{new}{}", &s[..at], &s[at..])
        }
        None => format!("{}\n{deep}{new}\n{outer}{}", &s[..o.inside.start], &s[o.inside.end..]),
    }
}

/// The text with the entry in it.
fn put(s: &str, entry: impl Fn(&str) -> String) -> Result<String, &'static str> {
    let start = skip(s, 0);
    if start == s.len() && s.trim().is_empty() {
        return Ok(format!("{{\n  \"{GROUP}\": {{\n    \"{NAME}\": {}\n  }}\n}}\n", entry("    ")));
    }
    let root = object(s, start).filter(|o| skip(s, o.inside.end + 1) == s.len()).ok_or(BAD)?;
    let new = match root.members.iter().find(|m| m.name == GROUP) {
        None => insert(s, &root, GROUP, "", &|p| format!("{{\n{p}  \"{NAME}\": {}\n{p}}}", entry(&format!("{p}  ")))),
        Some(g) => {
            let group = object(s, g.value.start).ok_or(BAD)?;
            match group.members.iter().find(|m| m.name == NAME) {
                Some(m) => format!("{}{}{}", &s[..m.value.start], entry(pad(s, m.key).unwrap_or("    ")), &s[m.value.end..]),
                None => insert(s, &group, NAME, pad(s, g.key).unwrap_or("  "), &entry),
            }
        }
    };
    same_but_for_it(s, &new)?;
    Ok(new)
}

fn cut(s: &str) -> Result<String, &'static str> {
    let Some(root) = object(s, skip(s, 0)) else { return Err(BAD) };
    let Some(group) = root.members.iter().find(|m| m.name == GROUP).and_then(|g| object(s, g.value.start)) else { return Ok(s.to_owned()) };
    let Some(i) = group.members.iter().position(|m| m.name == NAME) else { return Ok(s.to_owned()) };
    let gone = match (group.members.get(i + 1), i.checked_sub(1).map(|b| &group.members[b])) {
        (Some(next), _) => group.members[i].key..next.key,
        (None, Some(before)) => before.value.end..group.members[i].value.end,
        (None, None) => group.inside.clone(),
    };
    let new = format!("{}{}", &s[..gone.start], &s[gone.end..]);
    same_but_for_it(s, &new)?;
    Ok(new)
}

/// Everything else says what it said before.
fn same_but_for_it(was: &str, now: &str) -> Result<(), &'static str> {
    let bare = |s: &str| {
        let mut v = rune_json::parse_owned(s.trim_start_matches('\u{feff}')).ok()?;
        if let Some(g) = v.get_mut(GROUP) { g.remove(NAME); }
        if v.get(GROUP).is_some_and(|g| g.as_object().is_some_and(<[_]>::is_empty)) { v.remove(GROUP); }
        rune_json::to_string(&v).ok()
    };
    // One with comments can't be read that way. Its shape is checked instead.
    match bare(was) {
        Some(b) => (bare(now) == Some(b)).then_some(()).ok_or(BAD),
        None => object(now, skip(now, 0)).map(|_| ()).ok_or(BAD),
    }
}

// TOML, of which only the headers matter here.

/// The name of the table a line begins, without quotes and spaces.
fn header(l: &str) -> Option<String> {
    let l = l.trim_start().strip_prefix('[')?;
    let l = l.strip_prefix('[').unwrap_or(l);
    Some(l[..l.find(']')?].split('.').map(|p| p.trim().trim_matches(['"', '\''])).collect::<Vec<_>>().join("."))
}

fn toml(s: &str, entry: Option<&str>) -> Result<String, &'static str> {
    let ours = format!("mcp_servers.{NAME}");
    let (mut kept, mut inside, mut long, mut table, mut found) = (String::new(), false, None::<&str>, String::new(), false);
    let mut write = |kept: &mut String| if let (Some(e), false) = (entry, found) { kept.push_str(e); found = true };
    for l in s.split_inclusive('\n') {
        if long.is_none() && let Some(h) = header(l) {
            let was = inside;
            inside = h == ours || h.starts_with(&format!("{ours}."));
            if inside && !was { write(&mut kept) }
            // The blank line before the next table was part of the old one.
            if was && !inside && !kept.is_empty() && !kept.ends_with("\n\n") { kept.push('\n') }
            table = h;
        } else if long.is_none() && !inside {
            let key: String = l.split('=').next().unwrap_or_default().chars().filter(|c| !matches!(c, ' ' | '"' | '\'' | '\t')).collect();
            let whole = if table.is_empty() { key } else { format!("{table}.{key}") };
            // Written in another way, which is not for us to change.
            if whole == ours || whole.starts_with(&format!("{ours}.")) || (whole == "mcp_servers" && l.contains('=')) { return Err(BAD) }
        }
        // A bracket in a text of many lines begins no table.
        for q in ["\"\"\"", "'''"] {
            let n = l.matches(q).count();
            if long == Some(q) && n % 2 == 1 { long = None } else if long.is_none() && n % 2 == 1 { long = Some(q) }
        }
        if !inside { kept.push_str(l) }
    }
    if entry.is_some() && !found {
        if !kept.is_empty() && !kept.ends_with('\n') { kept.push('\n') }
        if !kept.trim().is_empty() && !kept.ends_with("\n\n") { kept.push('\n') }
        kept.push_str(entry.unwrap_or_default());
    }
    if entry.is_none() && kept != s { kept = format!("{}\n", kept.trim_end()).trim_start_matches('\n').to_owned() }
    Ok(kept)
}

#[cfg(test)]
mod tests {
    use super::*;

    const K: Kind = Kind::Json { kind: true, tools: false };

    fn with(s: &str) -> String {
        put(s, |p| entry(K, "claude", "/usr/bin/sandstone", p)).unwrap()
    }

    #[test]
    fn an_entry_goes_in_and_everything_else_stays() {
        for s in ["", "{}", "{\n}\n", "{\n  \"a\": 1\n}\n", "{\"a\":[1,{\"b\":\"}\"}],\"mcpServers\":{}}", "{\n  \"mcpServers\": {\n    \"x\": { \"command\": \"y\" }\n  },\n  \"z\": \"\\\"{\"\n}\n",
            "{\n\t\"mcpServers\": {\n\t\t\"x\": {},\n\t},\n}", "// mine\n{\n  /* { */ \"a\": true, // }\n}\n"] {
            let new = with(s);
            let o = object(&new, skip(&new, 0)).unwrap_or_else(|| panic!("{new}"));
            let g = o.members.iter().find(|m| m.name == GROUP).unwrap();
            assert!(object(&new, g.value.start).unwrap().members.iter().any(|m| m.name == NAME), "{new}");
            assert_eq!(with(&new), new, "twice is the same as once");
            let gone = cut(&new).unwrap();
            assert!(!gone.contains("sandstone"), "{gone}");
            if s.contains("//") { assert!(new.contains("// mine") && new.contains("/* { */")) }
        }
        assert_eq!(with("{\n  \"a\": 1\n}\n"), "{\n  \"a\": 1,\n  \"mcpServers\": {\n    \"sandstone\": {\n      \"type\": \"stdio\",\n      \"command\": \"/usr/bin/sandstone\",\n      \"args\": [\"mcp\", \"claude\"]\n    }\n  }\n}\n");
        assert_eq!(cut(&with("{\n  \"mcpServers\": {\n    \"x\": {}\n  }\n}\n")).unwrap(), "{\n  \"mcpServers\": {\n    \"x\": {}\n  }\n}\n");
    }

    #[test]
    fn a_file_that_is_something_else_is_left_alone() {
        for s in ["[]", "{\"a\": }", "{\"mcpServers\": []}", "{} {}", "hello", "{\"a\": 1"] {
            assert!(put(s, |p| entry(K, "claude", "x", p)).is_err(), "{s}");
        }
    }

    #[test]
    fn a_table_goes_in_and_out_of_toml() {
        let e = entry(Kind::Toml, "openai", "/x/sandstone", "");
        let s = "model = \"o\"\n\n[mcp_servers.other]\ncommand = \"a\"\nnote = \"\"\"\n[mcp_servers.sandstone]\n\"\"\"\n";
        let new = toml(s, Some(&e)).unwrap();
        assert_eq!(new, format!("{s}\n{e}"));
        assert_eq!(toml(&new, Some(&e)).unwrap(), new);
        assert_eq!(toml(&new, None).unwrap(), s);
        let old = "[mcp_servers.\"sandstone\"]\ncommand = \"old\"\n[mcp_servers.sandstone.env]\nA = \"b\"\n\n[tui]\nx = 1\n";
        assert_eq!(toml(old, Some(&e)).unwrap(), format!("{e}\n[tui]\nx = 1\n"));
        assert!(toml("mcp_servers = { sandstone = {} }\n", Some(&e)).is_err());
        assert!(toml("[mcp_servers]\nsandstone = {}\n", Some(&e)).is_err());
        assert_eq!(toml("", Some(&e)).unwrap(), e);
    }
}
