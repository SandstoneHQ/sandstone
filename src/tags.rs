//! Tags: what they are called, how many notes have each, and the window with all of them.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use rune::{El, Key, TextEdit, Tx, col, el, icon, row, text};

use crate::app::App;
use crate::library::{Scope, Undo};
use crate::over::{self, Over};
use crate::side::thousands;
use crate::store::{Head, Write};
use crate::theme::{self, Theme};
use crate::words::fold;
use crate::{icons, ui};

/// A tag as it is kept: small letters, no `#`, and `-` where there were spaces.
pub fn name(s: &str) -> String {
    let s = s.trim().trim_start_matches('#').to_lowercase();
    s.split_whitespace().collect::<Vec<_>>().join("-")
}

/// The same tag as something that can be copied. What is on the screen is a `Scope`, and those are passed around
/// freely. Each tag is kept once, for as long as the app runs.
pub fn fixed(tag: &str) -> &'static str {
    static ALL: Mutex<Option<HashSet<&'static str>>> = Mutex::new(None);
    let mut all = ALL.lock().unwrap();
    let all = all.get_or_insert_default();
    match all.get(tag) {
        Some(t) => t,
        None => {
            let t: &'static str = Box::leak(tag.to_owned().into_boxed_str());
            all.insert(t);
            t
        }
    }
}

/// Every tag outside the Trash and its number of notes, the last used first.
pub fn count<'a>(notes: impl Iterator<Item = &'a Head>) -> Vec<(String, usize)> {
    let mut at: HashMap<&str, usize> = HashMap::new();
    let mut out: Vec<(String, usize)> = Vec::new();
    for t in notes.filter(|h| h.trashed.is_none()).flat_map(|h| &h.tags) {
        match at.get(t.as_str()) {
            Some(i) => out[*i].1 += 1,
            None => {
                at.insert(t, out.len());
                out.push((t.clone(), 1));
            }
        }
    }
    out
}

pub fn many(n: usize) -> String {
    if n == 1 { "1 note".into() } else { format!("{} notes", thousands(n)) }
}

/// How many the sidebar shows, unless more are pinned.
const SIDE: usize = 6;

impl App {
    /// Pinned tags, then the last used, and always the one that is open.
    pub fn side_tags(&self) -> Vec<&str> {
        let have = |t: &str| self.tags.iter().any(|x| x.0 == t);
        let mut out: Vec<&str> = self.pins.iter().map(String::as_str).filter(|t| have(t)).collect();
        let most = SIDE.max(out.len());
        for (t, _) in &self.tags {
            if out.len() >= most {
                break;
            }
            if !out.contains(&t.as_str()) {
                out.push(t);
            }
        }
        if let Scope::Tag(t) = self.scope
            && have(t) && !out.contains(&t)
        {
            out.push(t);
        }
        out
    }

    /// Tags with `word` in them, also without its accents: those that begin with it first, then the most used.
    pub fn find_tags(&self, word: &str) -> Vec<(String, usize)> {
        let w = fold(&name(word));
        let mut out: Vec<(bool, (String, usize))> = self.tags.iter().filter_map(|t| { let at = crate::words::inside(&t.0, &w); (w.is_empty() || !at.is_empty()).then(|| (w.is_empty() || at[0].start == 0, t.clone())) }).collect();
        out.sort_by_key(|t| std::cmp::Reverse((t.0, t.1.1)));
        out.into_iter().map(|t| t.1).collect()
    }

    /// Tags to offer for note `id` while `word` is typed: at first those used last.
    pub fn tag_hints(&self, id: u64, word: &str) -> Vec<String> {
        let w = name(word);
        let all = if w.is_empty() { self.tags.clone() } else { self.find_tags(&w) };
        let have = self.note(id).map(|h| h.tags.as_slice()).unwrap_or_default();
        all.into_iter().map(|t| t.0).filter(|t| !have.contains(t) && *t != w).take(6).collect()
    }

    pub fn add_tag(&mut self, id: u64, tag: &str) {
        let tag = name(tag);
        if !tag.is_empty() && self.note(id).is_some_and(|h| !h.tags.contains(&tag)) {
            let words = format!("#{tag} added");
            let was = self.place(id, |h| h.tags.push(tag));
            crate::back::note(self, was, words);
        }
    }

    pub fn drop_tag(&mut self, id: u64, tag: &str, tx: &mut Tx) {
        let was = self.place(id, |h| h.tags.retain(|t| t != tag));
        self.say(format!("#{tag} removed from this note"), was.map(|w| Undo::notes(vec![w])), tx);
    }

    pub fn pin_tag(&mut self, tag: &str) {
        if self.pins.iter().any(|t| t == tag) { self.pins.retain(|t| t != tag) } else { self.pins.push(tag.into()) }
        self.keep_pins();
    }

    pub(crate) fn keep_pins(&self) {
        self.saver.write(Write::Setting("pinned-tags", self.pins.join(" ")));
    }

    /// Gives a tag another name in every note of what is shown, or takes it off when `to` is `None`. The name of another tag joins them.
    pub fn retag(&mut self, from: &str, to: Option<&str>, tx: &mut Tx) {
        let joins = to.is_some_and(|to| self.tags.iter().any(|t| t.0 == to));
        let pins = self.pins.clone();
        let within = self.shown();
        let was = self.place_many(|h| within.has(h.space) && h.tags.iter().any(|t| t == from), |h| {
            let at = h.tags.iter().position(|t| t == from).expect("just found");
            match to {
                Some(to) if !h.tags.iter().any(|t| t == to) => h.tags[at] = to.into(),
                _ => {
                    h.tags.remove(at);
                }
            }
        });
        if let Some(i) = self.pins.iter().position(|t| t == from) {
            let elsewhere = self.notes.iter().any(|h| h.tags.iter().any(|t| t == from));
            match to {
                // Another space still has it.
                Some(to) if elsewhere && !self.pins.iter().any(|t| t == to) => self.pins.insert(i, to.into()),
                _ if elsewhere => {}
                Some(to) if !self.pins.iter().any(|t| t == to) => self.pins[i] = to.into(),
                _ => {
                    self.pins.remove(i);
                }
            }
            self.keep_pins();
        }
        if self.scope == Scope::Tag(fixed(from)) {
            self.scope = to.map_or(Scope::All, |t| Scope::Tag(fixed(t)));
        }
        self.relist();
        let n = many(was.iter().filter(|h| h.trashed.is_none()).count());
        let words = match to {
            None => format!("#{from} removed from {n}"),
            Some(to) if joins => format!("#{from} is now part of #{to}, {n}"),
            Some(to) => format!("#{from} is now #{to}, {n}"),
        };
        self.say(words, Some(Undo::Notes { was, open: None, pins: Some(pins) }), tx);
    }
}

// The window.

#[derive(Default)]
pub struct Tags {
    pub edit: TextEdit,
    pub a_to_z: bool,
    pub pick: usize,
    /// The one whose buttons are shown.
    pub more: Option<String>,
    pub rename: Option<TextEdit>,
}

pub fn open(s: &mut App, tx: &mut Tx) {
    over::open(s, Over::Tags(Box::new(Tags { edit: ui::typing(""), ..Tags::default() })), Some("find-tag"), tx);
}

/// Opens it at one tag.
pub fn open_at(s: &mut App, tag: &str, tx: &mut Tx) {
    open(s, tx);
    if let Some(w) = state(s) {
        w.more = Some(tag.into());
    }
    tx.scroll_into_view(format!("tag-{tag}"));
}

fn state(s: &mut App) -> Option<&mut Tags> {
    match &mut s.over {
        Some(Over::Tags(w)) => Some(w),
        _ => None,
    }
}

fn listed(s: &App, w: &Tags) -> Vec<(String, usize)> {
    let mut all = s.find_tags(&w.edit.text);
    if name(&w.edit.text).is_empty() {
        if w.a_to_z {
            all.sort_by_cached_key(|t| (fold(&t.0), t.0.clone()));
        }
        all.sort_by_key(|t| !s.pins.contains(&t.0));
    }
    all
}

fn go(s: &mut App, tag: &str, tx: &mut Tx) {
    over::close(s, tx);
    s.go(Scope::Tag(fixed(tag)));
}

fn renamed(s: &mut App, tx: &mut Tx) {
    let Some(w) = state(s) else { return };
    let (Some(from), Some(edit)) = (w.more.take(), w.rename.take()) else { return };
    let to = name(&edit.text);
    if !to.is_empty() && to != from {
        s.retag(&from, Some(&to), tx);
    }
    if !s.phone.get() {
        tx.focus("find-tag", false);
    }
}

pub fn view(s: &App, w: &Tags, t: Theme, win: (f32, f32)) -> El {
    let field = ui::input(&w.edit, "find-tag", "Find a tag", t).font(theme::UI_FIND)
        .on_edit_opt(|s: &mut App| state(s).map(|w| &mut w.edit))
        .on_input_change(|s: &mut App, _| if let Some(w) = state(s) { (w.pick, w.more, w.rename) = (0, None, None) })
        .on_input_key(|s: &mut App, ev, tx| {
            let Some(Over::Tags(w)) = &s.over else { return false };
            let all = listed(s, w);
            let n = all.len();
            let Some(w) = state(s) else { return false };
            match ev.key {
                Key::Down if n > 0 => w.pick = (w.pick + 1) % n,
                Key::Up if n > 0 => w.pick = (w.pick + n - 1) % n,
                _ => return false,
            }
            tx.scroll_into_view(format!("tag-{}", all[w.pick].0));
            true
        })
        .on_submit(|s: &mut App, tx| {
            let Some(Over::Tags(w)) = &s.over else { return };
            if let Some((tag, _)) = listed(s, w).into_iter().nth(w.pick) {
                go(s, &tag, tx);
            }
        });
    let all = listed(s, w);
    let rows = col().w_full().px(8.0).pb(10.0).role("listbox").label("Tags")
        .children(all.iter().enumerate().map(|(i, (tag, n))| line(s, w, t, i, tag, *n)))
        .children(all.is_empty().then(|| {
            let words = if s.tags.is_empty() { "No tags yet. Add one with + under the title of a note.".into() } else { format!("No tag called \u{201c}{}\u{201d}", w.edit.text.trim()) };
            text(words).font(theme::UI).color(t.soft).w_full().px(10.0).py(12.0)
        }));
    let n = s.tags.len();
    let body = col()
        .child(row().w_full().h(t.row(58.0)).pl(16.0).pr(52.0).gap(12.0).items_center().child(icon(&icons::SEARCH, 18.0).color(t.soft)).child(field))
        .child(ui::hair(t))
        .child(row().w_full().pl(18.0).pr(14.0).pt(12.0).pb(8.0).items_center()
            .child(text(if n == 1 { "1 tag".into() } else { format!("{} tags", thousands(n)) }).font(theme::UI_STRONG).color(t.ink).grow(1.0))
            .child(el().w(170.0).child(ui::seg(t, "Order", [
                ("tags-used", "Most used", !w.a_to_z, |s, _| if let Some(w) = state(s) { (w.a_to_z, w.pick) = (false, 0) }),
                ("tags-az", "A to Z", w.a_to_z, |s, _| if let Some(w) = state(s) { (w.a_to_z, w.pick) = (true, 0) }),
            ]))))
        .child(ui::scroll("tag-list", rows));
    ui::window(t, win, (460.0, 600.0), true, "Tags", body)
}

fn line(s: &App, w: &Tags, t: Theme, i: usize, tag: &str, n: usize) -> El {
    let pinned = s.pins.iter().any(|p| p == tag);
    let open = w.more.as_deref() == Some(tag);
    if open && let Some(edit) = &w.rename {
        let field = ui::input(edit, "tag-name", "Tag name", t)
            .on_edit_opt(|s: &mut App| state(s).and_then(|w| w.rename.as_mut())).on_submit(renamed);
        return col().key(format!("tag-{tag}")).w_full().px(2.0).py(6.0).gap(6.0)
            .child(row().w_full().gap(8.0).items_center().child(ui::boxed(t, None, edit.focused, field).grow(1.0).min_w(0.0))
                .child(ui::primary(t, "tag-rename", "Rename").h(t.tall(36.0)).on_press(renamed)))
            .child(ui::small(t, "Use the name of another tag to join the two.").px(2.0));
    }
    let (a, b, c) = (tag.to_owned(), tag.to_owned(), tag.to_owned());
    let more = el().key(format!("more-{tag}")).size(if t.phone { 42.0 } else { 30.0 }, if t.phone { 42.0 } else { 30.0 }).radius(8.0).center().hover_fill(t.chosen).role("button").label(format!("Change #{tag}"))
        .expanded(open).focusable(true).focus_ring(2.0, -2.0, t.ink).preserve_focus_on_press(true)
        .on_press(move |s: &mut App| if let Some(w) = state(s) {
            w.more = if w.more.as_ref() == Some(&b) { None } else { Some(b.clone()) };
        })
        .child(icon(&icons::MORE, 16.0).color(t.soft));
    let head = ui::choice(t, format!("tag-{tag}"), i == w.pick && !w.edit.text.is_empty(), t.tall(36.0)).gap(7.0).pr(3.0).label(format!("#{tag}, {}", many(n)))
        .on_press(move |s: &mut App, tx: &mut Tx| go(s, &a, tx))
        .child(hash(t, tag, true))
        .children(pinned.then(|| icon(&icons::PIN, 14.0).color(t.soft)))
        .child(el().grow(1.0))
        .child(ui::small(t, thousands(n)))
        .child(more);
    if !open {
        return head;
    }
    let act = |key: &'static str, i: &'static rune::Icon, name: &'static str| {
        row().key(key).h(t.tall(32.0)).px(10.0).gap(7.0).items_center().radius(8.0).hover_fill(t.wash).role("button").label(name).focusable(true)
            .focus_ring(2.0, -2.0, t.ink).child(icon(i, 16.0).color(t.soft)).child(text(name).font(theme::UI).color(t.ink))
    };
    let (d, e) = (c.clone(), c.clone());
    col().w_full().child(head).child(row().w_full().flex_wrap().gap(2.0).pt(2.0).pb(8.0)
        .child(act("tag-pin", if pinned { &icons::UNPIN } else { &icons::PIN }, if pinned { "Unpin" } else { "Pin to sidebar" }).on_press(move |s: &mut App| {
            s.pin_tag(&c);
            if let Some(w) = state(s) { w.more = None }
        }))
        .child(act("tag-ren", &icons::PEN, "Rename").on_press(move |s: &mut App, tx: &mut Tx| if let Some(w) = state(s) {
            w.rename = Some(ui::typing(&d));
            tx.focus_when_shown("tag-name", false);
        }))
        .child(act("tag-del", &icons::TRASH, "Remove").on_press(move |s: &mut App, tx: &mut Tx| {
            s.retag(&e, None, tx);
            if let Some(w) = state(s) { w.more = None }
        })))
}

/// `#` and the tag, the sign quieter than the word.
pub fn hash(t: Theme, tag: &str, strong: bool) -> El {
    row().min_w(0.0).shrink().gap(1.0).child(text("#").font(theme::UI).color(t.soft))
        .child(text(tag.to_owned()).font(theme::UI).color(if strong { t.ink } else { t.soft }).min_w(0.0).shrink().truncate())
}
