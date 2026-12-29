//! Keys: how they are written down (`mod+k`, `g i`), what they are called on this computer (`Ctrl K`, `⌘K`), and
//! the ones somebody changed.

use std::collections::BTreeMap;

use rune::{Key, KeyEvent};

use crate::actions::{self, Action};

pub const MAC: bool = cfg!(target_os = "macos");

/// What was pressed, in the words the list of actions uses. `plain` is the letter on the key when nothing is held,
/// and `place` the one an American keyboard has there, for keyboards that type no Latin letters.
pub fn pressed(ev: &KeyEvent, plain: Option<char>, place: Option<char>) -> Option<String> {
    let m = ev.mods;
    if m.logo && !m.cmd {
        return None;
    }
    let letter = |c: char| if c.is_ascii() { Some(c) } else { plain.filter(char::is_ascii).or(place) }.map(|c| c.to_ascii_lowercase());
    let key: String = match &ev.key {
        Key::Command(c) => letter(*c)?.into(),
        Key::Text(t) if t == " " => "space".into(),
        Key::Text(t) => {
            let mut all = t.chars();
            let c = all.next().filter(|c| all.next().is_none() && !c.is_control())?;
            // With Alt a Mac types another letter.
            letter(if m.alt { plain.unwrap_or(c) } else { c })?.into()
        }
        Key::Enter => "enter".into(),
        Key::Backspace => "backspace".into(),
        Key::Delete => "delete".into(),
        Key::Left => "left".into(),
        Key::Right => "right".into(),
        Key::Up => "up".into(),
        Key::Down => "down".into(),
        Key::Home => "home".into(),
        Key::End => "end".into(),
        Key::PageUp => "pageup".into(),
        Key::PageDown => "pagedown".into(),
        Key::Escape => "escape".into(),
        Key::Tab => "tab".into(),
        Key::Function(n) => format!("f{n}"),
        _ => return None,
    };
    // A sign that needs Shift on one keyboard doesn't on another, so only the sign counts.
    let shift = m.shift && (key.len() > 1 || key.as_bytes()[0].is_ascii_alphabetic());
    let mut out = String::new();
    for (on, name) in [(m.cmd, "mod+"), (MAC && m.ctrl, "ctrl+"), (m.alt, "alt+"), (shift, "shift+")] {
        if on {
            out.push_str(name);
        }
    }
    out.push_str(&key);
    Some(out)
}

/// The letter an American keyboard has where this key is.
pub fn place(code: Option<rune::PhysicalKeyCode>) -> Option<char> {
    let name = format!("{:?}", code?);
    let mut rest = name.strip_prefix("Key")?.chars();
    rest.next().filter(|_| rest.next().is_none()).map(|c| c.to_ascii_lowercase())
}

/// What is held and the key itself, which can be `+` too.
fn split(part: &str) -> (&str, &str) {
    let end = part.char_indices().next_back().map_or(0, |c| c.0);
    part[..end].rfind('+').map_or(("", part), |i| (&part[..i], &part[i + 1..]))
}

/// Whether it works while writing: a key that types something doesn't.
pub fn free(keys: &str) -> bool {
    let key = split(keys).1;
    keys.contains("mod+") || keys.contains("ctrl+") || keys.contains("alt+") || (key.len() > 1 && key.starts_with('f') && key[1..].parse::<u8>().is_ok())
}

fn cap(k: &str, mac: bool) -> String {
    match k {
        "mod" => if mac { "\u{2318}" } else { "Ctrl" },
        "ctrl" => if mac { "\u{2303}" } else { "Ctrl" },
        "alt" => if mac { "\u{2325}" } else { "Alt" },
        "shift" => if mac { "\u{21e7}" } else { "Shift" },
        "enter" => "\u{21b5}",
        "delete" => "Del",
        "backspace" => if mac { "\u{232b}" } else { "Backspace" },
        "escape" => "Esc",
        "up" => "\u{2191}",
        "down" => "\u{2193}",
        "left" => "\u{2190}",
        "right" => "\u{2192}",
        "space" => "Space",
        "tab" => "Tab",
        "home" => "Home",
        "end" => "End",
        "pageup" => "Page Up",
        "pagedown" => "Page Down",
        other => return other.to_uppercase(),
    }.into()
}

/// One cap for each key: `["Ctrl", "K"]`, or `["G", "I"]` for one after the other.
pub fn caps(keys: &str) -> Vec<String> {
    caps_on(keys, MAC)
}

fn caps_on(keys: &str, mac: bool) -> Vec<String> {
    let mut out = Vec::new();
    for part in keys.split(' ').filter(|p| !p.is_empty()) {
        let (held, key) = split(part);
        let held: Vec<&str> = held.split('+').filter(|h| !h.is_empty()).collect();
        // Apple has its own order for them.
        let order: &[&str] = if mac { &["ctrl", "alt", "shift", "mod"] } else { &["mod", "ctrl", "alt", "shift"] };
        out.extend(order.iter().filter(|o| held.contains(o)).map(|o| cap(o, mac)));
        out.push(cap(key, mac));
    }
    out
}

/// The same in one line: `Ctrl K` here, `⌘K` on a Mac.
pub fn words(keys: &str) -> String {
    words_on(keys, MAC)
}

fn words_on(keys: &str, mac: bool) -> String {
    keys.split(' ').map(|part| caps_on(part, mac).join(if mac { "" } else { " " })).collect::<Vec<_>>().join(" ")
}

/// The keys somebody changed, by action. An empty one was taken away.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keys(BTreeMap<&'static str, String>);

/// What had the keys before, and what it is left with.
#[derive(Debug, PartialEq)]
pub struct Lost {
    pub name: &'static str,
    pub left: String,
}

impl Keys {
    pub fn read(s: &str) -> Keys {
        Keys(s.lines().filter_map(|l| l.split_once('\t')).filter_map(|(id, k)| Some((actions::get(id)?.id, k.to_owned()))).collect())
    }

    pub fn written(&self) -> String {
        self.0.iter().map(|(id, k)| format!("{id}\t{k}\n")).collect()
    }

    pub fn any(&self) -> bool {
        !self.0.is_empty()
    }

    pub fn changed(&self, id: &str) -> bool {
        self.0.contains_key(id)
    }

    pub fn of(&self, id: &str) -> &str {
        self.0.get(id).map_or_else(|| actions::get(id).map_or("", |a| a.keys), String::as_str)
    }

    /// The second one, which goes when somebody chooses their own.
    pub fn also(&self, id: &str) -> &str {
        if self.changed(id) { "" } else { actions::get(id).map_or("", |a| a.also) }
    }

    pub fn has(&self, a: &Action, keys: &str) -> bool {
        !keys.is_empty() && (self.of(a.id) == keys || self.also(a.id) == keys)
    }

    /// Whether something comes after these keys, as after G.
    pub fn leads(&self, keys: &str) -> bool {
        actions::ALL.iter().any(|a| self.of(a.id).strip_prefix(keys).is_some_and(|k| k.starts_with(' ')))
    }

    pub fn words(&self, id: &str) -> String {
        words(self.of(id))
    }

    pub fn caps(&self, id: &str) -> Vec<String> {
        caps(self.of(id))
    }

    fn set(&mut self, a: &'static Action, keys: &str) {
        // Its own keys again, if there is no second one that would come back too.
        if keys == a.keys && a.also.is_empty() { self.0.remove(a.id) } else { self.0.insert(a.id, keys.into()) };
    }

    /// Gives an action its keys. Whatever had them keeps only its other ones.
    pub fn give(&mut self, id: &str, keys: &str) -> Option<Lost> {
        let a = actions::get(id)?;
        if self.has(a, keys) {
            return None;
        }
        let was = actions::ALL.iter().find(|b| b.id != a.id && b.meets(a) && self.has(b, keys));
        let lost = was.map(|b| {
            let left = if self.of(b.id) == keys { self.also(b.id) } else { self.of(b.id) }.to_owned();
            self.set(b, &left);
            Lost { name: b.name, left }
        });
        self.set(a, keys);
        lost
    }
}

/// Keys that belong to the text while you write, and can't be given to anything else.
pub static WRITING: [(&str, &str); 24] = [
    ("Insert something", "/"),
    ("Link to a note", "[ ["),
    ("Heading", "# space"),
    ("Small heading", "# # space"),
    ("List", "- space"),
    ("Numbered list", "1 . space"),
    ("Checklist", "[ ] space"),
    ("Quote", "> space"),
    ("Bold", "mod+b"),
    ("Italic", "mod+i"),
    ("Underline", "mod+u"),
    ("Strikethrough", "mod+shift+x"),
    ("Highlight", "mod+shift+h"),
    ("Code", "mod+e"),
    ("Tick a checkbox", "mod+enter"),
    ("Move a line up", "alt+shift+up"),
    ("Move a line down", "alt+shift+down"),
    ("Select everything", "mod+a"),
    ("Copy", "mod+c"),
    ("Cut", "mod+x"),
    ("Paste", "mod+v"),
    ("Paste without formatting", "mod+shift+v"),
    ("Redo", "mod+shift+z"),
    ("Stop writing", "escape"),
];

/// What the text does with these keys, if anything.
pub fn writes(keys: &str) -> Option<&'static str> {
    if !free(keys) {
        return None;
    }
    let digit = |k: &str| k.strip_prefix("mod+alt+").is_some_and(|d| d.len() == 1 && d.as_bytes()[0].is_ascii_digit());
    match keys {
        "mod+z" => Some("Undo"),
        "mod+y" => Some("Redo"),
        k if digit(k) => Some("Headings and lists"),
        k => WRITING.iter().find(|w| w.1 == k).map(|w| w.0),
    }
}

#[cfg(test)]
mod tests {
    use rune::Mods;

    use super::*;

    fn text(c: &str, mods: Mods) -> KeyEvent {
        KeyEvent { key: Key::Text(c.into()), mods }
    }

    #[test]
    fn keys_are_written_as_each_computer_does() {
        assert_eq!([words_on("mod+k", false), words_on("mod+shift+h", false), words_on("g i", false), words_on("mod++", false)], ["Ctrl K", "Ctrl Shift H", "G I", "Ctrl +"]);
        assert_eq!([words_on("mod+k", true), words_on("mod+shift+h", true), words_on("mod+\\", true), words_on("ctrl+alt+q", true), words_on("", true)], ["⌘K", "⇧⌘H", "⌘\\", "⌃⌥Q", ""]);
        assert_eq!(caps_on("shift+g", false), ["Shift", "G"]);
    }

    #[test]
    fn a_key_is_the_same_on_every_keyboard() {
        let (none, shift) = (Mods::NONE, Mods::SHIFT);
        assert_eq!(pressed(&text("n", none), None, None).as_deref(), Some("n"));
        assert_eq!(pressed(&text("N", shift), None, None).as_deref(), Some("shift+n"));
        assert_eq!(pressed(&text("N", none), None, None).as_deref(), Some("n"), "Caps Lock");
        assert_eq!(pressed(&text("?", shift), None, None).as_deref(), Some("?"));
        assert_eq!(pressed(&text("/", shift), None, None).as_deref(), Some("/"), "where / needs Shift");
        assert_eq!(pressed(&text("н", none), Some('н'), Some('n')).as_deref(), Some("n"), "a Serbian keyboard in Cyrillic");
        assert_eq!(pressed(&text("ж", none), Some('ж'), None), None);
        assert_eq!(pressed(&text("q", Mods::ALT), None, None).as_deref(), Some("alt+q"));
        assert_eq!(pressed(&KeyEvent { key: Key::Command('\\'), mods: Mods::CMD }, None, None).as_deref(), Some("mod+\\"));
        assert_eq!(pressed(&text("n", Mods::LOGO), None, None), None);
    }

    #[test]
    fn letters_never_work_while_writing() {
        assert!(["mod+k", "alt+q", "f5", "mod+shift+x"].iter().all(|k| free(k)));
        assert!(["n", "shift+f", "g i", "f", "?", "delete", "enter"].iter().all(|k| !free(k)));
        assert_eq!([writes("mod+b"), writes("mod+alt+2"), writes("mod+j"), writes("/")], [Some("Bold"), Some("Headings and lists"), None, None]);
    }

    #[test]
    fn a_key_does_one_thing() {
        let mut k = Keys::default();
        assert_eq!(k.give("notes_pin", "m"), Some(Lost { name: "Move to a folder", left: String::new() }));
        assert_eq!([k.of("notes_pin"), k.of("notes_move")], ["m", ""]);
        // One of two leaves the other.
        assert_eq!(k.give("notes_tag", "/"), Some(Lost { name: "Search", left: "mod+k".into() }));
        assert_eq!([k.of("notes_search"), k.also("notes_search")], ["mod+k", ""]);
        assert_eq!(k.give("notes_tag", "/"), None, "it has them already");
        assert_eq!(Keys::read(&k.written()), k);
        assert_eq!(Keys::read("gone_long_ago\tx\nnonsense"), Keys::default());
        assert!(k.leads("g") && !k.leads("m"));
        for a in actions::ALL {
            for keys in [a.keys, a.also].into_iter().filter(|k| !k.is_empty()) {
                assert_eq!(actions::ALL.iter().filter(|b| b.meets(a) && Keys::default().has(b, keys)).count(), 1, "{keys}");
                assert!(writes(keys).is_none() || ["undo", "canvas_copy", "canvas_cut", "canvas_all", "notes_all", "canvas_redo"].contains(&a.id), "{keys} is for writing");
                assert!(!Keys::default().leads(keys), "{keys} would never be pressed");
            }
        }
    }
}
