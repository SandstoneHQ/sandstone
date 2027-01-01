//! Comparing words the way people do: without capitals or accents, from the start of a word.

use std::ops::Range;

const ACCENTS: &[(&str, char)] = &[
    ("àáâãäåāăą", 'a'), ("çćĉċč", 'c'), ("ďđð", 'd'), ("èéêëēĕėęě", 'e'), ("ĝğġģ", 'g'), ("ĥħ", 'h'),
    ("ìíîïĩīĭįı", 'i'), ("ĵ", 'j'), ("ķ", 'k'), ("ĺļľŀł", 'l'), ("ñńņň", 'n'), ("òóôõöøōŏő", 'o'),
    ("ŕŗř", 'r'), ("śŝşšș", 's'), ("ţťŧț", 't'), ("ùúûüũūŭůűų", 'u'), ("ŵ", 'w'), ("ýÿŷ", 'y'), ("źżž", 'z'),
];

fn plain(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    let c = c.to_lowercase().next().unwrap_or(c);
    ACCENTS.iter().find(|(all, _)| all.contains(c)).map_or(c, |(_, to)| *to)
}

/// `s` in small letters without accents, one letter for each letter of `s`.
pub fn fold(s: &str) -> String {
    s.chars().map(plain).collect()
}

/// Letters that people without them on their keyboard write as two: Djordje for Đorđe, Strasse for Straße. With what each is in the index.
const PAIRS: [(char, &str, &str); 3] = [('đ', "dj", "d"), ('ß', "ss", "ß"), ('æ', "ae", "æ")];

fn pair(c: char) -> Option<&'static str> {
    if c.is_ascii() { return None }
    let c = match c { 'Đ' => 'đ', 'ẞ' => 'ß', 'Æ' => 'æ', c => c };
    PAIRS.iter().find(|p| p.0 == c).map(|p| p.1)
}

/// How else a word to look for can be in the index, when it has two letters that can be one.
pub fn others(term: &str) -> Vec<String> {
    let mut out = vec![term.to_owned()];
    for (_, two, one) in PAIRS {
        out.extend(out.iter().filter(|t| t.contains(two)).map(|t| t.replace(two, one)).collect::<Vec<_>>());
    }
    out.remove(0);
    out
}

/// Whether `want`, already folded, is in `text`.
pub fn has(text: &str, want: &str) -> bool {
    want.is_empty() || !inside(text, want).is_empty()
}

/// The words to look for.
pub fn terms(query: &str) -> Vec<String> {
    fold(query).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

/// Where words of `text` begin with one of `terms`: the bytes that match, in order.
pub fn find(text: &str, terms: &[String]) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut in_word = false;
    let mut skip = 0;
    for (at, c) in text.char_indices() {
        let word = c.is_alphanumeric();
        if word && !in_word && at >= skip {
            let len = terms.iter().filter_map(|t| starts(&text[at..], t)).max();
            if let Some(n) = len {
                out.push(at..at + n);
                skip = at + n;
            }
        }
        in_word = word;
    }
    out
}

/// Every place where `want`, already folded, is in `text`, also in the middle of a word.
pub fn inside(text: &str, want: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let Some(first) = want.chars().next() else { return out };
    let mut from = 0;
    for (at, c) in text.char_indices() {
        if at >= from && (plain(c) == first || pair(c).is_some()) && let Some(n) = starts(&text[at..], want) {
            out.push(at..at + n);
            from = at + n;
        }
    }
    out
}

fn starts(text: &str, term: &str) -> Option<usize> {
    let mut want = term;
    for (i, c) in text.char_indices() {
        if want.is_empty() { return Some(i) }
        want = pair(c).and_then(|two| want.strip_prefix(two)).or_else(|| want.strip_prefix(plain(c)))?;
    }
    want.is_empty().then_some(text.len())
}

/// How well a title answers `terms`: more when it begins with one, less when a later word does.
pub fn score(title: &str, terms: &[String]) -> u32 {
    let first = title.len() - title.trim_start().len();
    terms.iter().map(|t| match find(title, std::slice::from_ref(t)).first() {
        Some(r) if r.start == first => 60,
        Some(_) => 45,
        None => 10,
    }).sum()
}

/// A line of `text` around the first match, and where the matches are in it.
pub fn line_around(text: &str, terms: &[String], len: usize) -> (String, Vec<Range<usize>>) {
    let at = find(text, terms).first().map_or(0, |r| r.start);
    let mut from = 0;
    if at > 40 {
        // Begin at a word, a little before the match.
        let near = text.floor_char_boundary(at - 34);
        from = text[near..at].find(' ').map_or(at, |i| near + i + 1);
    }
    let mut line = String::from(if from > 0 { "\u{2026} " } else { "" });
    line.push_str(&text[from..text.floor_char_boundary((from + len).min(text.len()))]);
    let marks = find(&line, terms);
    (line, marks)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accents_and_capitals_do_not_matter() {
        assert_eq!(fold("Čaša ĐAK Łódź"), "casa dak lodz");
        assert_eq!(terms("  Čaš, x-2 "), ["cas", "x", "2"]);
        let s = "Žuta čaša i case";
        assert_eq!(find(s, &terms("cas")).into_iter().map(|r| &s[r]).collect::<Vec<_>>(), ["čaš", "cas"]);
        assert!(find("facade", &terms("cade")).is_empty(), "only from the start of a word");
    }

    #[test]
    fn two_letters_for_one() {
        let of = |s: &str, w: &str| find(s, &terms(w)).into_iter().map(|r| s[r].to_owned()).collect::<Vec<_>>();
        for w in ["Djordje", "djo", "Đorđe", "dorde"] { assert_eq!(of("Za Đorđa i Đorđe", w).last().map(|x| x.chars().next()), Some(Some('Đ')), "{w}") }
        assert_eq!((of("Lange Straße 4", "strasse"), of("ÆTHER", "aeth")), (vec!["Straße".to_owned()], vec!["ÆTH".to_owned()]));
        assert!(of("Dorde", "djordje").is_empty() && of("Straße", "strasse 5").len() == 1);
        assert_eq!(others("djordje"), ["dorde"]);
        assert_eq!(others("note"), [""; 0]);
        assert!(has("Milica Đurić", "djuric") && has("Milica Đurić", "duric") && has("x", "") && !has("Milica", "djuric"));
        assert_eq!(inside("maßstab", "ss"), [2..4]);
    }

    #[test]
    fn found_inside_words_too() {
        let s = "Façade, facade. ČAČA";
        assert_eq!(inside(s, &fold("cad")).into_iter().map(|r| &s[r]).collect::<Vec<_>>(), ["çad", "cad"]);
        assert_eq!(inside(s, &fold("e, F")).len(), 1, "spaces and signs count here");
        assert_eq!(inside("aaaa", "aa"), [0..2, 2..4], "each letter once");
        assert!(inside(s, "").is_empty());
    }

    #[test]
    fn titles_that_begin_with_the_word_come_first() {
        let t = terms("fac");
        assert!(score("Facade sample", &t) > score("The facade", &t));
        assert!(score("The facade", &t) > score("Windows", &t));
    }

    #[test]
    fn the_line_begins_at_a_word_near_the_match() {
        let text = "Two bronze finishes were brushed and patinated before anybody saw the façade in daylight.";
        let (line, marks) = line_around(text, &terms("facade"), 70);
        assert!(line.starts_with("\u{2026} ") && line.len() <= 76, "{line}");
        assert_eq!(&line[marks[0].clone()], "façade");
        assert_eq!(line_around("Short", &terms("sho"), 70), ("Short".into(), vec![0..3]));
    }
}
