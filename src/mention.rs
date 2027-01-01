//! Naming somebody who has an account, with `@` in a line or in a comment, which tells them about it.
//!
//! In a line it is a link that says who is meant, who wrote it and when, so it goes wherever the line goes and nothing
//! has to be kept beside it. It leads nowhere outside of Sandstone: what is exported or put on the web has only the words.

use std::ops::Range;

use rune::Tx;

use crate::app::App;
use crate::words;

const ADDRESS: &str = "sandstone://person/";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct To {
    pub who: i64,
    pub by: i64,
    pub at: i64,
}

impl To {
    pub fn address(self) -> String {
        format!("{ADDRESS}{}/{}/{}", self.who, self.by, self.at)
    }
}

/// Whether an address is one of these, also when it can't be read.
pub fn is(address: &str) -> bool {
    address.starts_with(ADDRESS)
}

pub fn read(address: &str) -> Option<To> {
    let mut p = address.strip_prefix(ADDRESS)?.split('/').map(|x| x.parse().ok());
    Some(To { who: p.next()??, by: p.next()??, at: p.next()?? })
}

/// Somebody who was named, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mention {
    pub note: u64,
    pub block: u64,
    pub to: To,
    /// All of the line.
    pub words: String,
}

/// Opens who a link names. False when it isn't such a link.
pub fn follow(s: &mut App, address: &str, tx: &mut Tx) -> bool {
    if !is(address) { return false }
    if let Some(to) = read(address) { crate::mate::open(s, to.who, tx) }
    true
}

/// The name that is being typed after an `@` that ends at `head`: where the `@` is, and what follows it.
pub fn typing(text: &str, head: usize) -> Option<(usize, &str)> {
    let line = text.get(..head)?;
    let at = line.rfind('@')?;
    let word = &line[at + 1..];
    let begins = line[..at].chars().next_back().is_none_or(|c| c.is_whitespace() || matches!(c, '(' | '"'));
    (begins && word.len() <= 60 && !word.contains('\n') && !word.starts_with(' ')).then_some((at, word))
}

/// Those of `all` that these letters can stand for, but not oneself. After a space only the rest of a longer name counts, because
/// "@Ana ?" has said who is meant.
pub fn hits(s: &App, all: &[(i64, String)], typed: &str) -> Vec<i64> {
    let (terms, said) = (words::terms(typed), words::fold(typed));
    let further = |name: &str| !said.contains(' ') || words::fold(name).strip_prefix(said.as_str()).is_some_and(|rest| !rest.is_empty()) || words::fold(name) == said;
    let mut out: Vec<i64> = Vec::new();
    for (id, name) in all {
        if !s.is_me(*id) && !out.contains(id) && further(name) && terms.iter().all(|t| !words::find(name, std::slice::from_ref(t)).is_empty()) { out.push(*id) }
    }
    out
}

/// Where a text names one of them with an `@`. The longest name wins, so "@Ana Costa" isn't Ana.
pub fn places(all: &[(i64, String)], text: &str) -> Vec<(Range<usize>, i64)> {
    let mut out = Vec::new();
    for (at, _) in text.match_indices('@') {
        if !text[..at].chars().next_back().is_none_or(|c| c.is_whitespace() || matches!(c, '(' | '"')) { continue }
        let rest = &text[at + 1..];
        let named = all.iter().filter(|(_, name)| !name.is_empty()).filter_map(|(id, name)| {
            let end = name.len();
            let said = rest.get(..end)?;
            let ends = rest[end..].chars().next().is_none_or(|c| !c.is_alphanumeric());
            (ends && said.to_lowercase() == name.to_lowercase()).then_some((end, *id))
        }).max_by_key(|x| x.0);
        if let Some((end, id)) = named { out.push((at..at + 1 + end, id)) }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_says_who_and_when() {
        let to = To { who: 2, by: 1, at: 1_798_700_000 };
        assert_eq!(read(&to.address()), Some(to));
        for bad in ["sandstone://person/", "sandstone://person/2", "sandstone://person/2/x/3"] {
            assert!(is(bad) && read(bad).is_none(), "{bad}");
        }
        assert!(!is("sandstone://note/2") && !is("https://example.com/sandstone://person/2/1/3"));
    }

    #[test]
    fn a_text_names_the_longest_name() {
        let all = [(1, "Ana".to_owned()), (2, "Ana Costa".to_owned()), (3, "Luka".to_owned())];
        let who = |t: &str| places(&all, t).into_iter().map(|x| x.1).collect::<Vec<_>>();
        assert_eq!(who("@Ana Costa and @luka, look"), [2, 3]);
        assert_eq!(who("Ask @Ana."), [1]);
        assert_eq!(who("ana@luka.example, @Anabel, @ Ana"), Vec::<i64>::new());
        assert_eq!(places(&all, "Hi @Luka!")[0].0, 3..8);
    }
}
