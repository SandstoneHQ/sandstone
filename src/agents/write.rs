//! A note as Markdown for an agent, and Markdown from one as blocks of the note.
//!
//! What Markdown has no words for, such as a picture or a board, is a link to its block. Blocks that say the same as
//! before stay the ones they were, so nobody's place in them is lost and the card shows only what changes.

use std::collections::HashSet;

use rune::Mark;

use super::ops::{Step, alike};
use crate::bring::{Goes, Refs, md};
use crate::doc::{Data, Kind, new_id};
use crate::export::{Away, markdown};
use crate::links;
use crate::plan::{self, Now};

const BLOCK: &str = "sandstone://block/";

/// The words under the title.
pub fn out(blocks: &[Data], now: Now) -> String {
    let blocks = &plan::settled(blocks, now);
    let find = |f: &dyn Fn(Kind) -> bool| blocks.iter().find(|d| f(d.kind)).map(|d| d.id);
    let body = if blocks.first().is_some_and(|d| d.kind == Kind::Title) { &blocks[1..] } else { blocks };
    markdown(body, now.offset, &|to| match to {
        Away::Note(id) => Some(links::address(id)),
        Away::Person => Some(String::new()),
        Away::File(file) => find(&|k| match k { Kind::Picture(p) => p.file == file, Kind::File(a) => a.file == file, _ => false }).map(|id| format!("{BLOCK}{id:x}")),
        Away::Inset(x) => find(&|k| k == Kind::Inset(x)).map(|id| format!("[{}]({BLOCK}{id:x})", x.words(None))),
    }).trim_end().to_owned()
}

struct Held<'a> {
    was: &'a [Data],
}

impl Held<'_> {
    fn block(&self, to: &str) -> Option<Data> {
        let id = u64::from_str_radix(to.strip_prefix(BLOCK)?, 16).ok()?;
        self.was.iter().find(|d| d.id == id).cloned()
    }
}

impl Refs for Held<'_> {
    fn media(&mut self, src: &str, words: &str) -> Option<Data> {
        let mut d = self.block(src)?;
        if matches!(d.kind, Kind::Picture(_)) && d.text.replace('\n', " ") != words {
            d.text = words.to_owned();
            d.marks.clear();
        }
        Some(d)
    }

    fn link(&mut self, to: &str) -> Goes {
        if to.starts_with(BLOCK) {
            return self.block(to).map_or(Goes::Nowhere, Goes::File);
        }
        Goes::To(to.to_owned())
    }
}

/// What some Markdown says, in a note that has these blocks.
pub fn blocks(text: &str, was: &[Data]) -> Vec<Data> {
    let mut seen = HashSet::new();
    md::blocks(text, &mut Held { was }).into_iter().map(|mut d| {
        // There is one title, and it isn't part of the words.
        if d.kind == Kind::Title { d.kind = Kind::Heading }
        // The same picture twice is two blocks.
        if !seen.insert(d.id) { d.id = new_id() }
        d
    }).collect()
}

/// `old`, the words of a note under its title, become `text`.
/// `me` is who ticks what is ticked in it.
pub fn become_text(old: &[Data], text: &str, now: Now, me: i64) -> Vec<Data> {
    let mut new = become_words(old, text, now);
    keep_plans(old, &mut new, now, me);
    new
}

/// Markdown doesn't say who a task is for and who gave it to them, so that stays. A box that is ticked in it is ticked
/// as somebody does it: one that comes back goes to its next day.
fn keep_plans(old: &[Data], new: &mut [Data], now: Now, me: i64) {
    let was: std::collections::HashMap<u64, (Kind, bool)> = old.iter().zip(plan::settled(old, now)).map(|(d, s)| (d.id, (d.kind, matches!(s.kind, Kind::Todo { done: true, .. })))).collect();
    let mut press = Vec::new();
    for (i, d) in new.iter_mut().enumerate() {
        let Some((Kind::Todo { done: had, plan: w, .. }, shown)) = was.get(&d.id).copied() else { continue };
        let Kind::Todo { level, done, plan: mut p } = d.kind else { continue };
        if done && !shown { (p.every, p.day) = (p.every.or(w.every), p.day.or(w.day)) }
        (p.who, p.given, p.by, p.done) = (w.who, w.given, w.by, w.done);
        if done != shown { press.push((i, done)) }
        d.kind = Kind::Todo { level, done: had, plan: p };
    }
    for (i, want) in press {
        let kinds: Vec<Kind> = new.iter().map(|d| d.kind).collect();
        // The one before it may have done it already.
        if plan::ticked(&kinds, i, now) != want {
            for (j, k) in plan::tick(&kinds, i, now, me) { new[j].kind = k }
        }
    }
}

fn become_words(old: &[Data], text: &str, now: Now) -> Vec<Data> {
    let new = blocks(text, old);
    // Blank paragraphs are not in Markdown, and some marks are written in another way. So the note is written out and
    // read again, and what is the same then is what somebody left alone.
    let solid: Vec<usize> = (0..old.len()).filter(|i| !old[*i].text.trim().is_empty() || old[*i].kind.solid() || !matches!(old[*i].kind, Kind::Text | Kind::Heading | Kind::Subheading | Kind::Quote)).collect();
    let again = blocks(&out(old, now), old);
    let plain: Vec<&Data> = if again.len() == solid.len() { again.iter().collect() } else { solid.iter().map(|i| &old[*i]).collect() };
    let pairs = same(&plain, &new);
    let mut res: Vec<Data> = Vec::with_capacity(new.len());
    let (mut o, mut n) = (0, 0);
    // Whether the last block put there is the one before the next of the old ones.
    let mut close = true;
    for (a, b) in pairs.into_iter().chain([(solid.len(), new.len())]) {
        close &= a == o && b == n;
        // Between two that stayed, each new block takes the place of an old one of the same kind.
        let mut free: Vec<usize> = solid[o..a].to_vec();
        for d in &new[n..b] {
            let mut d = d.clone();
            if !old.iter().any(|x| x.id == d.id)
                && let Some(i) = free.iter().position(|i| std::mem::discriminant(&old[*i].kind) == std::mem::discriminant(&d.kind))
            {
                d.id = old[free[i]].id;
                free.drain(..=i);
            }
            res.push(d);
        }
        if a == solid.len() {
            if close {
                res.extend(old[solid.last().map_or(0, |l| l + 1)..].iter().cloned());
            }
            break;
        }
        if close {
            let from = if a == 0 { 0 } else { solid[a - 1] + 1 };
            res.extend(old[from..solid[a]].iter().cloned());
        }
        res.push(old[solid[a]].clone());
        (o, n, close) = (a + 1, b + 1, true);
    }
    // A picture that moved past a block that stayed would be there twice.
    let mut seen = HashSet::new();
    for d in &mut res {
        if !seen.insert(d.id) { d.id = new_id() }
    }
    res
}

/// The longest run of blocks that are the same in both, as pairs of places.
fn same(a: &[&Data], b: &[Data]) -> Vec<(usize, usize)> {
    let eq = |i: usize, j: usize| alike(a[i], &b[j]);
    let top = (0..a.len().min(b.len())).take_while(|i| eq(*i, *i)).count();
    let end = (0..a.len().min(b.len()) - top).take_while(|i| eq(a.len() - 1 - i, b.len() - 1 - i)).count();
    let (n, m) = (a.len() - top - end, b.len() - top - end);
    let mut out: Vec<(usize, usize)> = (0..top).map(|i| (i, i)).collect();
    if n > 0 && m > 0 {
        if n * m <= 4_000_000 {
            let mut len = vec![0u32; (n + 1) * (m + 1)];
            let at = |i: usize, j: usize| i * (m + 1) + j;
            for i in (0..n).rev() {
                for j in (0..m).rev() {
                    len[at(i, j)] = if eq(top + i, top + j) { len[at(i + 1, j + 1)] + 1 } else { len[at(i + 1, j)].max(len[at(i, j + 1)]) };
                }
            }
            let (mut i, mut j) = (0, 0);
            while i < n && j < m {
                if eq(top + i, top + j) {
                    out.push((top + i, top + j));
                    (i, j) = (i + 1, j + 1);
                } else if len[at(i + 1, j)] >= len[at(i, j + 1)] { i += 1 } else { j += 1 }
            }
        } else {
            // Thousands of blocks that changed. The next same one will do.
            let mut j = 0;
            for i in 0..n {
                if let Some(k) = (j..m.min(j + 200)).find(|k| eq(top + i, top + k)) {
                    out.push((top + i, top + k));
                    j = k + 1;
                }
            }
        }
    }
    out.extend((0..end).rev().map(|i| (a.len() - 1 - i, b.len() - 1 - i)));
    out
}

/// What makes `new` out of `old`.
pub fn steps(old: &[Data], new: &[Data]) -> Vec<Step> {
    let before = |all: &[Data], i: usize| i.checked_sub(1).map(|i| all[i].id);
    let by: std::collections::HashMap<u64, &Data> = new.iter().map(|d| (d.id, d)).collect();
    let mut out = Vec::new();
    for (i, d) in old.iter().enumerate() {
        match by.get(&d.id) {
            None => out.push(Step { after: before(old, i), was: Some(d.clone()), now: None }),
            Some(x) if !alike(x, d) => out.push(Step { after: before(old, i), was: Some(d.clone()), now: Some((*x).clone()) }),
            _ => {}
        }
    }
    let had: HashSet<u64> = old.iter().map(|d| d.id).collect();
    for (i, d) in new.iter().enumerate().filter(|(_, d)| !had.contains(&d.id)) {
        out.push(Step { after: before(new, i), was: None, now: Some(d.clone()) });
    }
    out
}

/// Words without signs, as a title is.
pub fn line(text: &str) -> String {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    one.trim_start_matches('#').trim().chars().take(300).collect()
}

/// Whether a link in these blocks leads to a note that isn't there.
pub fn lost(new: &[Data], have: &HashSet<u64>) -> Option<String> {
    new.iter().flat_map(|d| &d.marks).find_map(|m| match &m.mark {
        Mark::Link(url) => links::note(url).filter(|n| !have.contains(n)).map(|_| url.clone()),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Now = Now { at: 1_798_362_000, offset: 3600 };
    use crate::agents::ops::turned;

    fn note() -> Vec<Data> {
        [(Kind::Text, "First words."), (Kind::Text, ""), (Kind::Heading, "Plan"), (Kind::Bullet(0), "One"), (Kind::Bullet(0), "Two"), (Kind::Todo { level: 0, done: false, plan: crate::plan::Plan::NONE }, "Call them")]
            .into_iter().map(|(k, t)| Data::new(k, t)).collect()
    }

    #[test]
    fn what_is_left_alone_stays_the_same_block() {
        let old = note();
        assert_eq!(become_text(&old, &out(&old, NOW), NOW, 5), old, "a note written back as it was read");
        let new = become_text(&old, &out(&old, NOW).replace("Two", "Two and a half"), NOW, 5);
        assert_eq!(new.iter().map(|d| d.id).collect::<Vec<_>>(), old.iter().map(|d| d.id).collect::<Vec<_>>());
        assert_eq!(steps(&old, &new).len(), 1);
        let added = become_text(&old, &format!("{}\n\nThe end.", out(&old, NOW)), NOW, 5);
        assert_eq!((added.len(), steps(&old, &added).len()), (7, 1));
    }

    #[test]
    fn steps_lead_there_and_back() {
        let old = note();
        for text in ["", "Only this.", "## Plan\n\n- Two\n- One\n- Three\n\n> Quoted", "First words.\n\nMore.\n\n## Plan\n\n- [x] Call them"] {
            let new = become_text(&old, text, NOW, 5);
            let s = steps(&old, &new);
            let (there, left) = turned(old.clone(), &s);
            assert_eq!((there.len(), left), (new.len(), 0), "{text}");
            assert!(there.iter().zip(&new).all(|(a, b)| a.id == b.id && alike(a, b)), "{text}");
            let back: Vec<Step> = s.into_iter().map(|s| Step { after: s.after, was: s.now, now: s.was }).collect();
            let (home, left) = turned(there, &back);
            assert_eq!(left, 0);
            assert!(home.iter().zip(&old).all(|(a, b)| a.id == b.id && alike(a, b)) && home.len() == old.len(), "{text}: {home:#?}");
        }
    }

    #[test]
    fn a_change_somebody_made_since_is_not_undone() {
        let old = note();
        let new = become_text(&old, &out(&old, NOW).replace("One", "1").replace("Two", "2"), NOW, 5);
        let back: Vec<Step> = steps(&old, &new).into_iter().map(|s| Step { after: s.after, was: s.now, now: s.was }).collect();
        let mut since = new.clone();
        since[3].text = "One, by hand".into();
        let (home, left) = turned(since, &back);
        assert_eq!((home[3].text.as_str(), home[4].text.as_str(), left), ("One, by hand", "Two", 1));
    }
}
