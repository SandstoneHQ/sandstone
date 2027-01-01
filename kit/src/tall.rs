//! How much room words take on a canvas. Sandstone itself reads this file too, so a card that a plugin draws is as tall at
//! once as it is when it was kept.

/// About how wide words are in Figtree, for a size of one. A canvas has to know where everything ends without
/// drawing it, the same on every computer.
pub fn wide(s: &str) -> f32 {
    s.chars().map(|c| match c {
        'i' | 'l' | 'j' | '.' | ',' | '\'' | ':' | ';' | '|' | '!' | ' ' => 0.26,
        't' | 'f' | 'r' | 'I' | '(' | ')' | '-' | '/' => 0.37,
        'm' | 'w' | 'M' | 'W' | '@' => 0.86,
        'A'..='Z' => 0.67,
        ' '..='~' => 0.555,
        '\u{2e80}'.. => 1.0,
        _ => 0.6,
    }).sum()
}

/// How many lines words take in a column that is `room` wide, for a size of one.
fn lines(s: &str, room: f32) -> usize {
    s.split('\n').map(|l| {
        let (mut n, mut x) = (1, 0.0);
        for w in l.split_inclusive(' ') {
            let one = wide(w);
            if x > 0.0 && x + wide(w.trim_end()) > room {
                (n, x) = (n + 1, 0.0);
            }
            // A word that is longer than a line is broken.
            n += (one / room) as usize;
            x += one % room;
        }
        n
    }).sum()
}

/// How tall a card on a canvas is when it has these words and is this wide.
pub fn words_tall(words: &str, across: f32) -> f32 {
    (lines(words, (across - 28.0) / 16.0) as f32 * 22.4 + 24.0).ceil()
}
