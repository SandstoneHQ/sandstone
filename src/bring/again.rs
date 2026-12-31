//! Importing the same thing again. What came before and wasn't touched since makes room for what comes now, so nobody
//! has to clean up first. What was changed here stays, in the same tree. The old copies go to the Trash.

use std::collections::{HashMap, HashSet};
use std::hash::Hasher;
use std::path::PathBuf;

use super::Source;
use crate::app::App;
use crate::store::{Folder, Head, Write};

/// What is remembered of a note that was imported, to know later whether it was touched.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mark {
    root: u64,
    /// The note as it came.
    as_it_was: u64,
    /// Its title and the folders it was in.
    key: u64,
}

/// Imports from before: the folder each made and what it was made from, and the notes that came.
#[derive(Clone, Debug, Default)]
pub struct Brought {
    roots: HashMap<u64, u64>,
    notes: HashMap<u64, Mark>,
}

/// The same in every version of the app, unlike the hashes of the standard library.
struct Fnv(u64);

impl Hasher for Fnv {
    fn write(&mut self, bytes: &[u8]) {
        for b in bytes { self.0 = (self.0 ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3); }
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

fn sum<'a>(parts: impl IntoIterator<Item = &'a str>) -> u64 {
    let mut h = Fnv(0xcbf2_9ce4_8422_2325);
    for p in parts {
        h.write(p.as_bytes());
        h.write(&[0]);
    }
    h.finish()
}

fn as_it_is(h: &Head) -> u64 {
    let more = format!("{} {} {:?} {:?} {:?}", h.created, h.edited, h.date.map(|d| (d.day, d.minute)), h.status, h.tags);
    sum([h.title.as_str(), &more])
}

fn key(path: &[String], title: &str) -> u64 {
    sum(path.iter().map(String::as_str).chain([title]))
}

/// What an import is made from.
pub fn origin(source: Source, from: &[PathBuf]) -> u64 {
    let all: Vec<String> = from.iter().map(|p| p.to_string_lossy().into_owned()).collect();
    sum([source.name()].into_iter().chain(all.iter().map(String::as_str)))
}

impl Brought {
    pub fn read(text: &str) -> Brought {
        let mut b = Brought::default();
        for line in text.lines() {
            let n: Vec<u64> = line.split(' ').filter_map(|x| u64::from_str_radix(x, 16).ok()).collect();
            match n[..] {
                [root, origin] => drop(b.roots.insert(root, origin)),
                [id, root, as_it_was, key] => drop(b.notes.insert(id, Mark { root, as_it_was, key })),
                _ => {}
            }
        }
        b
    }

    fn written(&self) -> String {
        let mut out = String::new();
        for (a, b) in &self.roots { out.push_str(&format!("{a:x} {b:x}\n")) }
        for (id, m) in &self.notes { out.push_str(&format!("{id:x} {:x} {:x} {:x}\n", m.root, m.as_it_was, m.key)) }
        out
    }
}

/// Notes and folders as they were before a second import took their place.
#[derive(Clone, Debug, Default)]
pub struct Before {
    pub notes: Vec<Head>,
    pub folders: Vec<Folder>,
    pub canvases: Vec<crate::apps::canvas::Was>,
    pub replaced: usize,
    /// Those that were changed here, and stayed.
    pub kept: usize,
}

impl Before {
    pub fn add(&mut self, other: Before) {
        self.notes.extend(other.notes);
        self.folders.extend(other.folders);
        self.canvases.extend(other.canvases);
        self.replaced += other.replaced;
        self.kept += other.kept;
    }
}

/// Every name of `a` is in `b`, in the same order: the same place, also when folders around it were removed.
fn within(a: &[String], b: &[String]) -> bool {
    let mut b = b.iter();
    a.iter().all(|x| b.any(|y| x == y))
}

/// Folders by what leads to them.
struct Tree {
    folders: HashMap<u64, (String, Option<u64>)>,
}

impl Tree {
    /// The names that lead to it, from the last of `roots` on, and that one.
    fn path(&self, id: Option<u64>, roots: &HashSet<u64>) -> (Vec<String>, Option<u64>) {
        let (mut out, mut at, mut root) = (Vec::new(), id, None);
        while let Some((id, (name, parent))) = at.and_then(|i| Some((i, self.folders.get(&i)?))) {
            if roots.contains(&id) {
                root = Some(id);
                break;
            }
            if out.len() > 64 { break }
            out.push(name.clone());
            at = *parent;
        }
        out.reverse();
        (out, root)
    }
}

/// `came` and `made` are in the library already, under `root`.
pub fn settle(s: &mut App, source: Source, origin: u64, root: u64, came: &HashSet<u64>, made: &HashSet<u64>) -> Before {
    let Some(space) = s.folder(root).map(|f| f.space) else { return Before::default() };
    let tree = Tree { folders: s.folders.iter().map(|f| (f.id, (f.name.clone(), f.parent))).collect() };
    let new_root = HashSet::from([root]);
    // Folders that imports from here made. Before that was written down, only their names say so.
    let base = source.folder();
    let named = |f: &Folder| f.name == base || f.name.strip_prefix(base).is_some_and(|n| n.strip_prefix(' ').is_some_and(|n| n.parse::<u32>().is_ok()));
    let old_roots: HashSet<u64> = s.folders.iter().filter(|f| f.id != root && !made.contains(&f.id) && f.space == space && (s.brought.roots.contains_key(&f.id) || f.parent.is_none() && named(f)))
        .map(|f| f.id).collect();

    let new_paths: HashMap<u64, Vec<String>> = made.iter().map(|id| (*id, tree.path(Some(*id), &new_root).0)).collect();
    let path_of_new = |h: &Head| h.folder.and_then(|f| new_paths.get(&f)).cloned().unwrap_or_default();
    let mut by_title: HashMap<&str, Vec<&Head>> = HashMap::new();
    let mut by_key: HashMap<u64, &Head> = HashMap::new();
    for h in s.notes.iter().filter(|h| came.contains(&h.id)) {
        by_title.entry(&h.title).or_default().push(h);
        by_key.insert(key(&path_of_new(h), &h.title), h);
    }

    let olds: Vec<(&Head, Vec<String>, Option<u64>)> = s.notes.iter().filter(|h| h.trashed.is_none() && h.space == space && !came.contains(&h.id)).map(|h| {
        let (path, root) = tree.path(h.folder, &old_roots);
        (h, path, root)
    }).collect();
    let twin = |o: &Head, path: &[String]| {
        let same: Vec<&&Head> = by_title.get(o.title.as_str())?.iter().filter(|n| (n.created, n.edited) == (o.created, o.edited)).collect();
        same.iter().find(|n| within(path, &path_of_new(n))).or(same.first()).map(|n| **n)
    };
    // Two vaults can have notes with the same names. It is the same one when it is in the same place on the disk, or
    // when most of its notes are here again.
    let mut seen: HashMap<u64, (usize, usize)> = HashMap::new();
    for (o, path, under) in &olds {
        let m = s.brought.notes.get(&o.id);
        let Some(r) = m.map(|m| m.root).or(*under) else { continue };
        let e = seen.entry(r).or_default();
        e.0 += 1;
        if m.is_some_and(|m| by_key.contains_key(&m.key)) || twin(o, path).is_some() { e.1 += 1 }
    }
    let again: HashSet<u64> = old_roots.iter().chain(s.brought.roots.keys()).copied()
        .filter(|r| s.brought.roots.get(r) == Some(&origin) || seen.get(r).is_some_and(|(all, here)| here * 3 >= all * 2)).collect();

    let mut kept = 0;
    // The old note, and the new one that takes its place.
    let mut pairs: Vec<(u64, u64)> = Vec::new();
    // New notes that go where somebody had put the old one.
    let mut moved: HashMap<u64, u64> = HashMap::new();
    let mut pinned: HashSet<u64> = HashSet::new();
    for (o, path, under) in &olds {
        let m = s.brought.notes.get(&o.id);
        let known = m.filter(|m| again.contains(&m.root)).and_then(|m| by_key.get(&m.key).copied());
        let Some(n) = twin(o, path).or(known) else { continue };
        let touched = match m {
            Some(m) => m.as_it_was != as_it_is(o),
            None => o.tags != n.tags || o.date != n.date,
        };
        if touched {
            kept += 1;
            continue;
        }
        pairs.push((o.id, n.id));
        if o.pinned { pinned.insert(n.id); }
        let stayed = m.is_some_and(|m| m.key == key(path, &o.title));
        // With its folder still there, a note outside it was taken out. Without it everything in it had to go somewhere.
        let out = m.is_some_and(|m| old_roots.contains(&m.root) && *under != Some(m.root));
        if let Some(f) = o.folder && !stayed && (out || !within(path, &path_of_new(n))) { moved.insert(n.id, f); }
    }
    if pairs.is_empty() && kept == 0 {
        return Before::default();
    }

    // Folders that nothing is left in.
    let going: HashMap<u64, u64> = pairs.iter().copied().collect();
    let (mut had, mut holds): (HashSet<u64>, HashSet<u64>) = (HashSet::new(), moved.values().copied().collect());
    for (o, ..) in &olds {
        if let Some(f) = o.folder { if going.contains_key(&o.id) { had.insert(f) } else { holds.insert(f) }; }
    }
    let theirs: Vec<Folder> = s.folders.iter().filter(|f| f.id != root && !made.contains(&f.id) && f.space == space).cloned().collect();
    let merging: HashSet<u64> = old_roots.iter().copied().filter(|r| again.contains(r)).collect();
    let mut gone: HashSet<u64> = HashSet::new();
    let place = |f: u64| tree.path(Some(f), &old_roots);
    loop {
        let more: Vec<u64> = theirs.iter().filter(|f| !gone.contains(&f.id) && !holds.contains(&f.id) && !merging.contains(&f.id)).filter(|f| {
            let inside: Vec<&Folder> = theirs.iter().filter(|x| x.parent == Some(f.id)).collect();
            if inside.iter().any(|x| !gone.contains(&x.id)) { return false }
            let (path, under) = place(f.id);
            let came_from_there = under.is_some_and(|r| merging.contains(&r)) || new_paths.values().any(|p| within(&path, p) && p.last() == path.last());
            came_from_there && (had.contains(&f.id) || !inside.is_empty() || under.is_some() && new_paths.values().any(|p| *p == path))
        }).map(|f| f.id).collect();
        if more.is_empty() { break }
        gone.extend(more);
    }
    // What stays in the old tree goes to the new one, where a folder of the same name is waiting for it.
    let at: HashMap<&[String], u64> = new_paths.iter().map(|(id, p)| (p.as_slice(), *id)).chain([(&[][..], root)]).collect();
    let mut into: HashMap<u64, u64> = merging.iter().map(|r| (*r, root)).collect();
    for f in &theirs {
        let (path, under) = place(f.id);
        if merging.contains(&f.id) { continue }
        let same = at.get(path.as_slice()).copied();
        if under.is_some_and(|r| merging.contains(&r)) && let Some(n) = same {
            into.insert(f.id, n);
        } else if gone.contains(&f.id) {
            let near = same.or_else(|| new_paths.iter().find(|(_, p)| within(&path, p) && p.last() == path.last()).map(|x| *x.0));
            into.insert(f.id, near.unwrap_or(root));
        }
    }

    let mut before = Before { replaced: pairs.len(), kept, ..Before::default() };
    let was: HashMap<u64, &Folder> = theirs.iter().map(|f| (f.id, f)).collect();
    // The colour and the board somebody gave a folder stay with it, and the folder of the import keeps its name.
    let mut fresh: HashMap<u64, Folder> = HashMap::new();
    let mut order: Vec<(&u64, &u64)> = into.iter().collect();
    order.sort_by(|a, b| was[a.0].pos.total_cmp(&was[b.0].pos));
    for (old, new) in order {
        let (old, Some(now)) = (was[old], s.folder(*new).cloned()) else { continue };
        let first = !fresh.contains_key(new);
        let f = fresh.entry(*new).or_insert(now);
        if f.color.is_none() { f.color.clone_from(&old.color) }
        if f.columns.is_none() { f.columns.clone_from(&old.columns) }
        if *new == root && first { (f.name, f.pos, f.parent) = (old.name.clone(), old.pos, old.parent.filter(|p| !into.contains_key(p))) }
        if s.unfolded.contains(&old.id) { s.unfold(*new) }
    }
    for f in fresh.into_values() { s.put_folder(f) }
    for f in &theirs {
        if into.contains_key(&f.id) {
            before.folders.push(f.clone());
        } else if let Some(p) = f.parent.and_then(|p| into.get(&p)) {
            before.folders.push(f.clone());
            s.put_folder(Folder { parent: Some(*p), ..f.clone() });
        }
    }

    let now = crate::when::now();
    let there: HashMap<u64, Option<u64>> = s.notes.iter().filter(|h| came.contains(&h.id)).map(|h| (h.id, h.folder)).collect();
    let to = |f: Option<u64>| f.map(|f| into.get(&f).copied().unwrap_or(f));
    let changed = s.place_many(|h| going.contains_key(&h.id) || moved.contains_key(&h.id) || pinned.contains(&h.id) || !came.contains(&h.id) && h.folder.is_some_and(|f| into.contains_key(&f)), |h| {
        if let Some(n) = going.get(&h.id) {
            (h.trashed, h.folder) = (Some(now), there.get(n).copied().flatten());
        } else if came.contains(&h.id) {
            h.pinned |= pinned.contains(&h.id);
            if let Some(f) = moved.get(&h.id) { h.folder = to(Some(*f)) }
        } else {
            h.folder = to(h.folder);
        }
    });
    before.notes = changed.into_iter().filter(|h| !came.contains(&h.id)).collect();
    let drawn: Vec<(u64, u64)> = s.apps.canvas.all.iter().filter_map(|c| Some((c.id, *into.get(&c.folder?)?))).collect();
    before.canvases = s.canvases_were(&drawn.iter().map(|x| x.0).collect::<Vec<_>>());
    for (c, to) in drawn { s.put_canvas_at(&[c], Some(to)) }
    s.folders.retain(|f| !into.contains_key(&f.id));
    for id in into.keys() { s.saver.write(Write::DropFolder(*id)) }
    if let Some(open) = s.open.as_ref().and_then(|h| going.get(&h.id)).copied() {
        s.show_note(open);
    }
    s.sort_folders();
    before
}

/// Writes down what came, for the next time.
pub fn remember(s: &mut App, origin: u64, root: u64, came: &HashSet<u64>, paths: &HashMap<u64, Vec<String>>) {
    let new: Vec<(u64, Mark)> = s.notes.iter().filter(|h| came.contains(&h.id)).map(|h| {
        (h.id, Mark { root, as_it_was: as_it_is(h), key: key(paths.get(&h.id).map_or(&[], Vec::as_slice), &h.title) })
    }).collect();
    let here: HashSet<u64> = s.notes.iter().map(|h| h.id).collect();
    s.brought.notes.retain(|id, _| here.contains(id));
    s.brought.notes.extend(new);
    s.brought.roots.insert(root, origin);
    let used: HashSet<u64> = s.brought.notes.values().map(|m| m.root).collect();
    s.brought.roots.retain(|r, _| used.contains(r));
    s.saver.write(Write::Setting("brought", s.brought.written()));
}

/// The names of the folders each new note is in, under `root`.
pub fn paths(s: &App, root: u64, came: &HashSet<u64>) -> HashMap<u64, Vec<String>> {
    let tree = Tree { folders: s.folders.iter().map(|f| (f.id, (f.name.clone(), f.parent))).collect() };
    let roots = HashSet::from([root]);
    s.notes.iter().filter(|h| came.contains(&h.id)).map(|h| (h.id, tree.path(h.folder, &roots).0)).collect()
}

/// Puts everything back as it was. The notes that took its place are still there.
pub fn undo(s: &mut App, b: Before) {
    for f in b.folders {
        s.folders.retain(|x| x.id != f.id);
        s.folders.push(f.clone());
        s.saver.write(Write::Folder(f));
    }
    s.sort_folders();
    let was: HashMap<u64, Head> = b.notes.into_iter().map(|h| (h.id, h)).collect();
    s.place_many(|h| was.contains_key(&h.id), |h| {
        let w = &was[&h.id];
        (h.folder, h.trashed) = (w.folder, w.trashed);
    });
    s.canvases_back(&b.canvases);
}
