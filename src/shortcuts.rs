//! The window with every shortcut, where they can be changed.

use rune::{El, Icon, Key, KeyEvent, TextEdit, Tx, col, el, icon, row, text};

use crate::actions::{self, Action, Part};
use crate::app::App;
use crate::apps::{Id, Page};
use crate::keys::{self, WRITING};
use crate::library::Undo;
use crate::over::{self, Over};
use crate::store::Write;
use crate::theme::{self, Theme};
use crate::{icons, ui, words};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Everywhere,
    Notes,
    Writing,
    Vim,
    App(Id),
}

const TABS: [(Tab, &str, Option<&Icon>, &[Part]); 4] = [
    (Tab::Everywhere, "Everywhere", Some(&icons::KEYS), &[Part::Everywhere]),
    (Tab::Notes, "Notes", Some(&icons::NOTES), &[Part::Notes, Part::Folders]),
    (Tab::Writing, "Writing", Some(&icons::PEN), &[]),
    (Tab::Vim, "Vim", None, &[]),
];

/// The most used of them. Everything else people know from Vim is there too.
/// Two spaces are between keys that do different things.
const VIM: [(&str, &[(&str, &str)]); 4] = [
    ("Moving", &[
        ("Letter, line", "h  j  k  l"), ("Word forward, back, end", "w  b  e"), ("Start, end of the line", "0  $"), ("Top, end of the note", "g g  shift+g"),
        ("To a letter, up to it", "f  t"), ("Sentence forward, back", ")  ("), ("Next block, one before", "}  {"), ("Half a page down, up", "ctrl+d  ctrl+u"),
        ("Find, next, one before", "/  n  shift+n"), ("Mark a place, go to it", "m  '"),
    ]),
    ("Changing", &[
        ("Write before, after", "i  a"), ("New line below, above", "o  shift+o"), ("Delete, change, copy", "d  c  y"), ("A whole line", "d d"),
        ("Inside a word, quotes", "i w"), ("Paste after, before", "p  shift+p"), ("Undo, redo", "u  ctrl+r"), ("Do it again", "."), ("Record, play", "q  @"),
    ]),
    ("Selecting", &[("Letters, whole lines", "v  shift+v"), ("Row in, row out", ">  <")]),
    ("In Sandstone", &[("Tick a checkbox, open a link", "enter"), ("Commands", ":"), ("Leave the text", "escape")]),
];

pub struct Shortcuts {
    pub edit: TextEdit,
    pub tab: Tab,
    /// The action that gets the next keys, and the first of two that were pressed.
    pub waits: Option<(&'static str, String)>,
}

pub fn toggle(s: &mut App, tx: &mut Tx) -> bool {
    if state(s).is_some() {
        over::close(s, tx);
        return true;
    }
    // On the page of an app its own come first.
    let tab = if let Page::One(id) = s.apps.page { Tab::App(id) } else { Tab::Everywhere };
    open_at(s, tab, tx);
    true
}

pub fn open_at(s: &mut App, tab: Tab, tx: &mut Tx) {
    let w = Shortcuts { edit: ui::typing(""), tab, waits: None };
    over::open(s, Over::Keys(Box::new(w)), Some("find-key"), tx);
}

fn state(s: &mut App) -> Option<&mut Shortcuts> {
    match &mut s.over {
        Some(Over::Keys(w)) => Some(w),
        _ => None,
    }
}

fn keep(s: &mut App, was: keys::Keys, said: Option<String>, tx: &mut Tx) {
    s.saver.write(Write::Setting("keys", s.keys.written()));
    match said {
        Some(words) => s.say(words, Some(Undo::Keys(was)), tx),
        // The Undo that is on the screen would take this one back too.
        None => {
            s.toast.take_if(|t| matches!(t.undo, Some(Undo::Keys(_))));
        }
    }
}

pub fn put_back(s: &mut App, was: keys::Keys) {
    s.keys = was;
    s.saver.write(Write::Setting("keys", s.keys.written()));
}

/// The next keys belong to the action that waits for them.
fn wait(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some((id, first)) = state(s).and_then(|w| w.waits.clone()) else { return false };
    // Return may still be down from choosing the row.
    if tx.key_repeat() || ev.key == Key::Enter {
        return true;
    }
    let Some(k) = keys::pressed(ev, tx.key_base(), keys::place(tx.physical_key())) else { return true };
    let stop = |s: &mut App| if let Some(w) = state(s) { w.waits = None };
    match k.as_str() {
        "escape" => {
            stop(s);
            return true;
        }
        // On to the next row, and this one stays as it was.
        "tab" | "shift+tab" => {
            stop(s);
            return false;
        }
        _ => {}
    }
    let k = if first.is_empty() { k } else { format!("{first} {k}") };
    if first.is_empty() && s.keys.leads(&k) {
        // As with G: alone it would hide everything that comes after it.
        if let Some(w) = state(s) { w.waits = Some((id, k)) }
        return true;
    }
    stop(s);
    if let Some(name) = keys::writes(&k).filter(|_| id != "undo") {
        s.say(format!("{} is for {name} while you write", keys::words(&k)), None, tx);
        return true;
    }
    let was = s.keys.clone();
    let lost = s.keys.give(id, if k == "backspace" && !keys::MAC { "" } else { &k });
    let said = lost.map(|l| if l.left.is_empty() {
        format!("{} had these keys and has none now", l.name)
    } else {
        format!("{} had these keys too and still has {}", l.name, keys::words(&l.left))
    });
    keep(s, was, said, tx);
    true
}

pub fn view(s: &App, w: &Shortcuts, t: Theme, win: (f32, f32)) -> El {
    let small = win.0 < 760.0;
    // No room for two columns. The places are in one row then, which goes sideways.
    let narrow = win.0 < 600.0;
    let field = ui::input(&w.edit, "find-key", "Find a shortcut", t)
        .on_edit_opt(|s: &mut App| state(s).map(|w| &mut w.edit))
        .on_input_change(|s: &mut App, _| if let Some(w) = state(s) { w.waits = None });
    let word = words::fold(w.edit.text.trim());
    let some = TABS.iter().map(|x| (x.0, x.1, x.2)).chain(s.my_apps().map(|a| (Tab::App(a.id), a.name, Some(a.logo))));
    let tabs = some.map(|(tab, name, i)| {
        let on = word.is_empty() && w.tab == tab;
        let tab_row = row().key(format!("keys-{name}"));
        (if narrow { tab_row } else { tab_row.w_full() }).h(36.0).px(10.0).gap(11.0).items_center().radius(8.0)
            .fill(if on { t.chosen } else { rune::Color::TRANSPARENT }).hover_fill(if on { t.chosen } else { t.wash })
            .role("tab").a11y_selected(on).label(name).focusable(true).focus_ring(2.0, -2.0, t.ink)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                if let Some(w) = state(s) {
                    (w.tab, w.waits) = (tab, None);
                    w.edit = TextEdit::new("");
                }
                tx.scroll_to_instant("keys-list", 0.0, 0.0);
            })
            .child(match i {
                Some(i) => icon(i, 18.0).color(t.soft),
                None => el().size(18.0, 18.0).center().child(text("V").font(theme::UI_STRONG).color(t.soft)),
            }).child(text(name).font(if on { theme::UI_ON } else { theme::UI }).color(t.ink))
    });
    let head = |e: El, tabs: El| {
        e.child(ui::title(t, "Keyboard").px(20.0).pt(20.0).pb(14.0))
            .child(el().w_full().px(12.0).pb(10.0).child(ui::boxed(t, Some(&icons::SEARCH), w.edit.focused, field)))
            .child(tabs.role("tablist").label("Shortcuts"))
    };
    let side = if narrow {
        head(col().w_full().border_sides([0.0, 0.0, 1.0, 0.0], t.hair), row().key("keys-tabs").w_full().pb(8.0).scroll_x().child(row().px(8.0).gap(2.0).children(tabs)))
    } else {
        head(col().w(if small { 200.0 } else { 232.0 }).h_full().border_sides([0.0, 1.0, 0.0, 0.0], t.hair).fill(t.bg.alpha(0.5)), ui::scroll("keys-side", col().w_full().px(8.0).pb(12.0).children(tabs)))
    };
    let mut list = col().w_full().px(if narrow { 10.0 } else { 24.0 }).pt(if narrow { 16.0 } else { 0.0 }).pb(22.0);
    let over;
    if word.is_empty() {
        let (name, parts) = match w.tab {
            Tab::App(id) => (id.info().name, std::slice::from_ref(&id.info().part)),
            tab => TABS.iter().find(|x| x.0 == tab).map_or(("", &[][..]), |x| (x.1, x.3)),
        };
        over = name.to_owned();
        for (i, part) in parts.iter().enumerate() {
            if i > 0 {
                list = list.child(ui::label(t, "Folders and spaces").px(10.0).pt(20.0).pb(6.0));
            }
            list = list.children(actions::ALL.iter().filter(|a| a.part == *part).map(|a| line(s, w, t, a, small, false)));
        }
        if w.tab == Tab::Vim {
            list = list.child(el().w_full().px(10.0).pb(4.0).child(ui::switch(t, "vim-on", "Vim keys in notes", s.prefs.vim, crate::vim::toggle)))
                .child(ui::small(t, "Esc for normal mode, i to write. Lists have h j k l either way.").w_full().px(10.0).wrap());
            for (name, rows) in VIM {
                list = list.child(ui::label(t, name).px(10.0).pt(20.0).pb(6.0)).children(rows.iter().map(|(name, keys)| plain(t, name, keys)));
            }
        } else if w.tab == Tab::Writing {
            list = list.children(WRITING.iter().map(|(name, keys)| plain(t, name, keys)));
        } else if s.keys.any() {
            list = list.child(row().pt(16.0).px(10.0).child(ui::outline(t, "keys-back", "Put all shortcuts back").on_press(|s: &mut App, tx: &mut Tx| {
                let was = std::mem::take(&mut s.keys);
                keep(s, was, Some("Shortcuts are back to how they were".into()), tx);
            })));
        }
    } else {
        let hit = |name: &str, keys: &str| words::fold(&format!("{name} {}", keys::words(keys))).contains(&word);
        let some: Vec<El> = actions::ALL.iter().filter(|a| hit(a.name, s.keys.of(a.id)) || hit("", s.keys.also(a.id))).map(|a| line(s, w, t, a, small, true))
            .chain(WRITING.iter().chain(VIM.iter().flat_map(|v| v.1)).filter(|x| hit(x.0, x.1)).map(|(name, keys)| plain(t, name, keys))).collect();
        over = match some.len() { 0 => "Nothing found".into(), 1 => "1 shortcut".into(), n => format!("{n} shortcuts") };
        list = if some.is_empty() {
            list.child(text(format!("No shortcut for \u{201c}{}\u{201d}", w.edit.text.trim())).font(theme::UI).color(t.soft).w_full().px(10.0).py(10.0))
        } else {
            list.children(some)
        };
    }
    // The heading stays, beside the button that closes the window.
    let list = if narrow { ui::scroll("keys-list", if word.is_empty() { col().w_full().child(ui::title(t, over.clone()).px(20.0).pt(16.0)).child(list.pt(8.0)) } else { list }) } else { ui::scroll("keys-list", list) };
    let body = if narrow { col().child(side).child(list) } else {
        row().child(side).child(col().grow(1.0).min_w(0.0).h_full().child(row().w_full().h(58.0).pl(34.0).pr(56.0).items_center().child(ui::title(t, over).truncate())).child(list))
    }.on_key_preview(wait);
    ui::window(t, win, (860.0, 640.0), true, "Keyboard shortcuts", body)
}

fn name_of(p: Part) -> &'static str {
    match p {
        Part::Everywhere => "Everywhere",
        Part::Notes => "Notes",
        Part::Folders => "Folders and spaces",
        p => Id::of(p).map_or("", |id| id.info().name),
    }
}

fn line(s: &App, w: &Shortcuts, t: Theme, a: &'static Action, small: bool, found: bool) -> El {
    let waits = w.waits.as_ref().filter(|x| x.0 == a.id);
    let quiet = |s: String| text(s).font(theme::UI_SMALL).color(t.soft);
    let mut end = row().gap(8.0).items_center();
    let said = match waits {
        Some((_, first)) if first.is_empty() => "Press the new keys".into(),
        Some((_, first)) => format!("{}, and then", keys::words(first)),
        None => {
            let (main, also) = (s.keys.caps(a.id), keys::caps(s.keys.also(a.id)));
            let label = if main.is_empty() { "no keys".into() } else { s.keys.words(a.id) };
            end = end.children(s.keys.changed(a.id).then(|| quiet("Changed".into())))
                .child(if main.is_empty() { quiet("Add keys".into()) } else { ui::caps(t, &main) });
            if !also.is_empty() && !small {
                end = end.child(quiet("or".into())).child(ui::caps(t, &also));
            }
            label
        }
    };
    if waits.is_some() {
        end = end.child(quiet(said.clone()));
    }
    let id = a.id;
    row().key(format!("key-{id}")).w_full().min_h(38.0).px(10.0).py(4.0).gap(12.0).items_center().radius(8.0).hover_fill(t.wash)
        .role("button").label(format!("{}{}, {said}", a.name, if actions::MAKES.contains(&id) { " from anywhere" } else { "" })).focusable(true).focus_ring(2.0, -1.0, t.ink)
        .border(2.0, if waits.is_some() { t.ink } else { rune::Color::TRANSPARENT })
        .on_press(move |s: &mut App, tx: &mut Tx| {
            let Some(w) = state(s) else { return };
            w.waits = if w.waits.as_ref().is_some_and(|x| x.0 == id) { None } else { Some((id, String::new())) };
            tx.focus(format!("key-{id}"), false);
        })
        .child(row().grow(1.0).min_w(0.0).gap(8.0).items_center()
            .child(text(a.name).font(theme::UI).color(t.ink).shrink().min_w(0.0).wrap())
            // An app has one of its own for a new one, which only works in that app.
            .children(if actions::MAKES.contains(&id) { Some(quiet("from anywhere".into())) } else { found.then(|| quiet(name_of(a.part).into())) }))
        .child(end)
}

/// One that can't be changed.
fn plain(t: Theme, name: &str, keys: &str) -> El {
    row().w_full().min_h(38.0).px(10.0).py(4.0).gap(12.0).items_center().child(text(name.to_owned()).font(theme::UI).color(t.ink).grow(1.0).min_w(0.0).wrap())
        .child(row().gap(10.0).children(keys.split("  ").map(|k| ui::caps(t, &keys::caps(k)))))
}
