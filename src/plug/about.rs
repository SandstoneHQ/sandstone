//! What a plugin says about itself, and what it wants to do. It is in the plugin's own file, in a part called
//! `sandstone`, so there is one file to give to somebody.

use rune_json::{Value, json};

/// The kit that this Sandstone knows. A plugin made with a newer one asks for a newer Sandstone.
pub const KIT: i64 = 1;

/// One thing a plugin may do once somebody allows it. Each can be allowed or not by itself.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Want {
    /// Reads notes in the folders somebody chose, or changes them too.
    Notes { change: bool },
    /// Reads every note there is.
    Every,
    /// Sees who is in People and how to reach them, in the spaces somebody chose, or changes that too.
    People { change: bool },
    /// Sees the canvases in the spaces somebody chose, or draws on them too.
    Canvases { change: bool },
    /// Sees what is on in the calendars that somebody connected.
    Calendars,
    Reminders,
    /// Asks this address on the internet, and no other.
    Web(String),
}

impl Want {
    pub fn write(&self) -> String {
        match self {
            Want::Notes { change: false } => "notes read".into(),
            Want::Notes { change: true } => "notes change".into(),
            Want::Every => "every note".into(),
            Want::People { change: false } => "people read".into(),
            Want::People { change: true } => "people change".into(),
            Want::Canvases { change: false } => "canvases read".into(),
            Want::Canvases { change: true } => "canvases change".into(),
            Want::Calendars => "calendars read".into(),
            Want::Reminders => "reminders".into(),
            Want::Web(h) => format!("web {h}"),
        }
    }

    pub fn read(s: &str) -> Option<Want> {
        Some(match s {
            "notes read" => Want::Notes { change: false },
            "notes change" => Want::Notes { change: true },
            "every note" => Want::Every,
            "people read" => Want::People { change: false },
            "people change" => Want::People { change: true },
            "canvases read" => Want::Canvases { change: false },
            "canvases change" => Want::Canvases { change: true },
            "calendars read" => Want::Calendars,
            "reminders" => Want::Reminders,
            _ => Want::Web(host(s.strip_prefix("web ")?)?),
        })
    }

    /// `other` allows this one as well.
    pub fn within(&self, other: &Want) -> bool {
        self == other || matches!((self, other), (Want::Notes { change: false }, Want::Notes { change: true }) | (Want::People { change: false }, Want::People { change: true }) | (Want::Canvases { change: false }, Want::Canvases { change: true }))
    }
}

/// A name on the internet, and nothing around it: no address of a page, no number, no name of a computer at home.
fn host(s: &str) -> Option<String> {
    let h = s.trim().to_ascii_lowercase();
    let part = |p: &str| !p.is_empty() && p.len() <= 63 && !p.starts_with('-') && !p.ends_with('-') && p.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-');
    let parts: Vec<&str> = h.split('.').collect();
    (h.len() <= 200 && parts.len() >= 2 && parts.iter().all(|p| part(p)) && parts.last().is_some_and(|l| l.bytes().any(|c| c.is_ascii_alphabetic())) && !h.ends_with(".local") && !h.ends_with(".localhost")).then_some(h)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    /// Its own in the whole world, such as `habits.sandstone`.
    pub id: String,
    pub name: String,
    pub version: [u32; 3],
    /// Who made it, as they say it themselves.
    pub by: String,
    pub about: String,
    /// Where one can read more. Only https.
    pub site: String,
    pub icon: String,
    pub color: Option<[u8; 3]>,
    /// It has a page of its own.
    pub page: bool,
    /// Its page is about a folder, or about all of them. People choose it in the bar.
    pub folders: bool,
    /// What its block is called in the menu of blocks, for one that has a block.
    pub block: String,
    /// Id and name.
    pub commands: Vec<(String, String)>,
    /// Those that have a key on its page: the key, and the command.
    pub keys: Vec<(String, String)>,
    /// And why, in its own words.
    pub wants: Vec<(Want, String)>,
}

/// Words on one line, of a length that fits where they are shown.
fn line(v: &Value, k: &str, most: usize) -> String {
    let s = v.get(k).and_then(|x| x.as_str()).unwrap_or_default();
    // Signs that turn words around could make one name look like another.
    let ok = |c: &char| !c.is_control() && !matches!(*c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    s.chars().filter(ok).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(most).collect()
}

/// It reads as our name, also with letters that only look like ours.
pub fn looks_like_us(s: &str) -> bool {
    let like = |c: char| match c {
        '\u{ff21}'..='\u{ff3a}' => char::from_u32(c as u32 - 0xff21 + 0x61).unwrap_or(c),
        '\u{ff41}'..='\u{ff5a}' => char::from_u32(c as u32 - 0xff41 + 0x61).unwrap_or(c),
        // Letters for formulas: 13 alphabets, large and small.
        '\u{1d400}'..='\u{1d6a3}' => char::from(b'a' + ((c as u32 - 0x1d400) % 26) as u8),
        'ѕ' | 'ꜱ' | '5' | '$' | 'ś' | 'š' | 'ş' | 'ș' | 'ŝ' | 'ƨ' | 'ʂ' => 's',
        'а' | 'α' | 'ᴀ' | '4' | '@' | 'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ā' | 'ă' | 'ą' | 'ɑ' => 'a',
        'п' | 'ո' | 'ɴ' | 'η' | 'ñ' | 'ń' | 'ņ' | 'ň' | 'ŋ' => 'n',
        'ԁ' | 'ɗ' | 'ᴅ' | 'đ' | 'ď' | 'ð' => 'd',
        'т' | 'τ' | 'ᴛ' | '7' | 'ţ' | 'ť' | 'ț' | 'ŧ' | '+' => 't',
        'о' | 'ο' | 'σ' | 'ᴏ' | 'օ' | '0' | 'ó' | 'ò' | 'ô' | 'ö' | 'õ' | 'ø' | 'ō' | 'ő' => 'o',
        'е' | 'ε' | 'ᴇ' | '3' | '€' | 'é' | 'è' | 'ê' | 'ë' | 'ē' | 'ę' | 'ė' | 'ě' => 'e',
        c => c,
    };
    // Marks that stand on the letter before them.
    let s: String = s.chars().filter(|c| !('\u{300}'..='\u{36f}').contains(c)).flat_map(char::to_lowercase).map(like).filter(char::is_ascii_alphanumeric).collect();
    s.contains("sandstone")
}

pub fn version(s: &str) -> Option<[u32; 3]> {
    let mut p = s.split('.').map(|n| n.parse::<u32>().ok());
    let v = [p.next()??, p.next().unwrap_or(Some(0))?, p.next().unwrap_or(Some(0))?];
    p.next().is_none().then_some(v)
}

pub fn is_id(s: &str) -> bool {
    (3..=64).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'.' | b'-')) && s.as_bytes()[0].is_ascii_lowercase() && !s.contains("..") && !s.ends_with(['.', '-'])
}

impl About {
    /// Says in words what is wrong with it, for whoever makes the plugin.
    pub fn read(s: &str) -> Result<About, String> {
        let v = rune_json::parse_owned(s).map_err(|_| "What it says about itself isn\u{2019}t JSON.")?;
        const KNOWN: [&str; 15] = ["id", "name", "version", "kit", "by", "about", "site", "icon", "color", "page", "folders", "block", "commands", "wants", "why"];
        if let Some((k, _)) = v.as_object().unwrap_or_default().iter().find(|x| !KNOWN.contains(&x.0.as_str())) { return Err(format!("There is no field \u{201c}{k}\u{201d}. There are {}.", KNOWN.join(", "))) }
        match v.get("kit").and_then(|k| k.as_i64()) {
            Some(k) if k > KIT => return Err("It needs a newer Sandstone.".into()),
            Some(KIT) => {}
            _ => return Err("\u{201c}kit\u{201d} is missing. It is 1.".into()),
        }
        let id = line(&v, "id", 100);
        if !is_id(&id) { return Err("\u{201c}id\u{201d} has 3 to 64 small letters, digits, dots and dashes, and begins with a letter.".into()) }
        let name = line(&v, "name", 30);
        if name.is_empty() { return Err("\u{201c}name\u{201d} is missing.".into()) }
        let version = v.get("version").and_then(|x| x.as_str()).and_then(version).ok_or("\u{201c}version\u{201d} is three numbers, such as 1.0.0.")?;
        let site = line(&v, "site", 300);
        if !site.is_empty() && !site.starts_with("https://") { return Err("\u{201c}site\u{201d} begins with https://.".into()) }
        let icon = line(&v, "icon", 40);
        if !icon.is_empty() && crate::pieces::icon(&icon).is_none() { return Err(format!("There is no icon called \u{201c}{icon}\u{201d}.")) }
        let color = match v.get("color").and_then(|c| c.as_str()) {
            None => None,
            Some(c) => match crate::pieces::Tint::named(c) { Some(crate::pieces::Tint::Own(c)) => Some(c), _ => return Err("\u{201c}color\u{201d} is written as #1b7f5a.".into()) },
        };
        let (mut commands, mut keys) = (Vec::new(), Vec::new());
        for c in v.get("commands").and_then(|c| c.as_array()).unwrap_or_default().iter().take(40) {
            let (id, name) = (line(c, "id", 60), line(c, "name", 60));
            if id.is_empty() || name.is_empty() { return Err("Each of \u{201c}commands\u{201d} has an id and a name.".into()) }
            let key = line(c, "key", 20);
            if !key.is_empty() {
                let one = key.strip_prefix("shift+").unwrap_or(&key);
                if one.chars().count() != 1 || one.chars().any(char::is_uppercase) { return Err(format!("The key of \u{201c}{name}\u{201d} is one letter, digit or sign, or shift+ and one.")) }
                keys.push((key, id.clone()));
            }
            commands.push((id, name));
        }
        let (page, block) = (v.get("page").and_then(|x| x.as_bool()).unwrap_or(false), line(&v, "block", 30));
        if !page && block.is_empty() && commands.is_empty() { return Err("It has no page, no block and no commands, so nobody could open it.".into()) }
        let nothing = json!({});
        let (w, why) = (v.get("wants").unwrap_or(&nothing), v.get("why").unwrap_or(&nothing));
        let mut wants = Vec::new();
        for (k, x) in w.as_object().unwrap_or_default() {
            let says = line(why, k, 160);
            match (k.as_str(), x) {
                ("notes", Value::String(s)) if s == "read" => wants.push((Want::Notes { change: false }, says)),
                ("notes", Value::String(s)) if s == "change" => wants.push((Want::Notes { change: true }, says)),
                ("notes", _) => return Err("\u{201c}notes\u{201d} is \u{201c}read\u{201d} or \u{201c}change\u{201d}.".into()),
                ("people", Value::String(s)) if s == "read" || s == "change" => wants.push((Want::People { change: s == "change" }, says)),
                ("people", _) => return Err("\u{201c}people\u{201d} is \u{201c}read\u{201d} or \u{201c}change\u{201d}.".into()),
                ("canvases", Value::String(s)) if s == "read" || s == "change" => wants.push((Want::Canvases { change: s == "change" }, says)),
                ("canvases", _) => return Err("\u{201c}canvases\u{201d} is \u{201c}read\u{201d} or \u{201c}change\u{201d}.".into()),
                ("calendars", Value::String(s)) if s == "read" => wants.push((Want::Calendars, says)),
                ("calendars", _) => return Err("\u{201c}calendars\u{201d} is \u{201c}read\u{201d}.".into()),
                ("every note", Value::Bool(true)) => wants.push((Want::Every, says)),
                ("reminders", Value::Bool(true)) => wants.push((Want::Reminders, says)),
                ("every note" | "reminders", Value::Bool(false)) => {}
                ("web", Value::Array(all)) if all.len() <= 10 => for a in all {
                    let h = a.as_str().and_then(host).ok_or("\u{201c}web\u{201d} is a list of names such as api.example.com, without https:// and without a page.")?;
                    wants.push((Want::Web(h), says.clone()));
                },
                ("web", _) => return Err("\u{201c}web\u{201d} is a list of up to 10 names such as api.example.com.".into()),
                _ => return Err(format!("It can\u{2019}t want \u{201c}{k}\u{201d}. It can want notes, every note, people, canvases, calendars, reminders and web.")),
            }
        }
        wants.sort_by_key(|w| match &w.0 { Want::Notes { .. } => 0, Want::Every => 1, Want::People { .. } => 2, Want::Canvases { .. } => 3, Want::Calendars => 4, Want::Reminders => 5, Want::Web(_) => 6 });
        Ok(About { id, name, version, by: line(&v, "by", 60), about: line(&v, "about", 120), site, icon, color, page, folders: v.get("folders").and_then(|x| x.as_bool()).unwrap_or(false), block, commands, keys, wants })
    }

    pub fn number(&self) -> String {
        let [a, b, c] = self.version;
        format!("{a}.{b}.{c}")
    }

    /// What it wants that isn't covered by what it wanted before.
    pub fn more_than<'a>(&'a self, before: &'a [Want]) -> impl Iterator<Item = &'a Want> {
        self.wants.iter().map(|w| &w.0).filter(|w| !before.iter().any(|b| w.within(b)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_it_says_is_read_and_mistakes_are_named() {
        let a = About::read(r##"{"id":"habits.sandstone","name":"Habits","version":"1.2","kit":1,"by":"Ana","about":"Every day.","icon":"flag","color":"#e8590c","page":true,"block":"Habits",
            "commands":[{"id":"add","name":"New habit"}],"wants":{"web":["API.Example.com"],"notes":"change","reminders":true,"calendars":"read","people":"read"},"why":{"notes":"To count words"}}"##).unwrap();
        assert_eq!((a.number().as_str(), a.color, a.commands[0].1.as_str()), ("1.2.0", Some([0xe8, 0x59, 0x0c]), "New habit"));
        assert_eq!(a.wants, [(Want::Notes { change: true }, "To count words".into()), (Want::People { change: false }, String::new()), (Want::Calendars, String::new()), (Want::Reminders, String::new()), (Want::Web("api.example.com".into()), String::new())]);
        let with = |x: &str| About::read(&format!(r#"{{"id":"a.b","name":"A","version":"1.0.0","kit":1,"page":true{x}}}"#));
        assert!(with("").is_ok());
        assert_eq!(with(r#","commands":[{"id":"card","name":"Add a card","key":"c"},{"id":"new","name":"New","key":"shift+n"}]"#).unwrap().keys, [("c".to_owned(), "card".to_owned()), ("shift+n".into(), "new".into())]);
        for (x, says) in [(r#","kat":1"#, "no field"), (r#","commands":[{"id":"a","name":"A","key":"mod+c"}]"#, "one letter"), (r#","commands":[{"id":"a","name":"A","key":"C"}]"#, "one letter"), (r#","kit":2"#, "newer Sandstone"), (r#","site":"http://x.y""#, "https"), (r#","icon":"zzz""#, "no icon"), (r#","wants":{"files":true}"#, "can\u{2019}t want"), (r#","wants":{"web":"x.com"}"#, "list"),
            (r#","wants":{"notes":true}"#, "read"), (r#","wants":{"calendars":"change"}"#, "read"), (r#","wants":{"people":true}"#, "read"), (r#","page":false"#, "open it")] {
            let e = with(x).unwrap_err();
            assert!(e.contains(says), "{x}: {e}");
        }
        for s in ["", "{", "[]", "{}", r#"{"kit":1,"id":"A","name":"a","version":"1"}"#, r#"{"kit":1,"id":"a.b","name":" ","version":"1"}"#, r#"{"kit":1,"id":"a.b","name":"a","version":"x"}"#] { assert!(About::read(s).is_err(), "{s}") }
    }

    #[test]
    fn it_can_only_ask_for_names_on_the_internet() {
        for h in ["localhost", "127.0.0.1", "192.168.1.1", "[::1]", "router", "nas.local", "x.localhost", "https://a.com", "a.com/x", "a.com:80", "a..com", "-a.com", "user@a.com", "*.com", "", "10", "0x7f.1"] { assert_eq!(host(h), None, "{h}") }
        for h in ["api.example.com", "a.io", "xn--bcher-kva.example"] { assert_eq!(host(h).as_deref(), Some(h)) }
    }

    #[test]
    fn wanting_more_is_noticed() {
        let a = |w: &str| About::read(&format!(r#"{{"id":"a.b","name":"A","version":"1.0.0","kit":1,"page":true,"wants":{w}}}"#)).unwrap();
        let had: Vec<Want> = a(r#"{"notes":"change","calendars":"read","people":"change","web":["a.com"]}"#).wants.into_iter().map(|w| w.0).collect();
        assert_eq!(a(r#"{"notes":"read","people":"read"}"#).more_than(&had).count(), 0, "less is fine");
        assert_eq!(a(r#"{"notes":"change","web":["a.com","b.com"]}"#).more_than(&had).cloned().collect::<Vec<_>>(), [Want::Web("b.com".into())]);
        assert_eq!(a(r#"{"every note":true}"#).more_than(&had).count(), 1);
        assert_eq!(a(r#"{"people":"change"}"#).more_than(&[Want::People { change: false }]).count(), 1);
        for w in had.into_iter().chain([Want::People { change: false }]) { assert_eq!(Want::read(&w.write()), Some(w)) }
    }

    #[test]
    fn letters_that_look_like_ours_are_seen() {
        for s in ["Sandstone", "sand stone", "SANDSTONE Inc.", "S\u{430}ndst\u{43e}ne", "\u{405}andstone", "5andst0ne", "Sa\u{301}ndstone", "\u{ff33}andstone", "\u{1d412}\u{1d41a}\u{1d427}\u{1d41d}\u{1d42c}\u{1d42d}\u{1d428}\u{1d427}\u{1d41e}", "Sand-stone Team"] { assert!(looks_like_us(s), "{s}") }
        for s in ["Ana Costa", "Sandy Stone", "Stonesand", "", "\u{421}\u{435}\u{440}\u{433}\u{435}\u{439}"] { assert!(!looks_like_us(s), "{s}") }
    }

    #[test]
    fn a_name_is_what_it_looks_like() {
        let a = About::read("{\"id\":\"a.b\",\"name\":\"Sand\u{202e}stone\\n  by us\",\"version\":\"1\",\"kit\":1,\"page\":true}").unwrap();
        assert_eq!(a.name, "Sandstone by us");
    }
}
