//! What was meant by a misspelled word (D61). The platform's spell checker says whether a word
//! is known and lists what could have been meant, but not which: for "adress" it offers "dress"
//! first, for "wich" "with", for "nhai" "Thai". So its guesses are only candidates, next to
//! common romanized Hindi and the user's own words. The model says how likely each is after the
//! text before it (`Engine::score_words`), this module how likely the typed letters are as a
//! slip for it, and the best sum wins, if it beats the word as typed by enough.

use crate::words;

/// The platform spell checker's answer about one word.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(default)]
pub struct Lookup {
    pub known: bool,
    /// What could have been meant, likeliest first (only for an unknown word).
    pub guesses: Vec<String>,
}

/// The shell's spell checker, asked from the engine thread. None: not checked.
pub type Speller = Box<dyn Fn(&str) -> Option<Lookup> + Send + Sync>;

/// Log-probability one slip of the fingers costs (`slips` of 1).
const SLIP: f32 = 2.5;

const ROWS: [&str; 3] = ["qwertyuiop", "asdfghjkl", "zxcvbnm"];

/// Whether two keys touch on a QWERTY keyboard, going by row and column.
fn adjacent(a: char, b: char) -> bool {
    let at = |c: char| ROWS.iter().enumerate().find_map(|(r, row)| row.find(c).map(|i| (r as i32, i as i32)));
    match (at(a), at(b)) {
        (Some((r, i)), Some((s, j))) => (r == s && (i - j).abs() == 1) || (r - s == 1 && (j - i == 0 || j - i == 1)) || (s - r == 1 && (i - j == 0 || i - j == 1)),
        _ => false,
    }
}

fn vowel(c: char) -> bool {
    matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y')
}

/// Letters compared: lower case, accents and other scripts as they are, a curly apostrophe
/// like a straight one.
fn letters(w: &str) -> Vec<char> {
    w.to_lowercase().chars().map(|c| if c == '\u{2019}' { '\'' } else { c }).collect()
}

/// Slips (in units of one) that turn `meant` into `typed`: two letters swapped, one dropped,
/// added, doubled or hit beside the right key; an apostrophe left out is nearly free. With
/// `prefix`, `typed` may be the start of a word: the fewest slips for any start of `meant`.
pub fn slips(typed: &str, meant: &str, prefix: bool) -> f32 {
    let (t, m) = (letters(typed), letters(meant));
    let (n, k) = (t.len(), m.len());
    let mut d = vec![vec![0.0f32; k + 1]; n + 1];
    // Leaving out `m[j]`, having typed up to it, and typing `t[i]` too much.
    let dropped = |j: usize| match m[j] {
        '\'' | '-' | ' ' => 0.2,
        c if j > 0 && m[j - 1] == c => 0.6,
        c if vowel(c) => 0.9,
        _ => 1.0,
    };
    let added = |i: usize| if i > 0 && t[i - 1] == t[i] { 0.6 } else if i > 0 && adjacent(t[i - 1], t[i]) { 0.9 } else { 1.1 };
    for i in 1..=n {
        d[i][0] = d[i - 1][0] + added(i - 1);
    }
    for j in 1..=k {
        d[0][j] = d[0][j - 1] + dropped(j - 1);
    }
    for i in 1..=n {
        for j in 1..=k {
            let (a, b) = (t[i - 1], m[j - 1]);
            let mut other = if a == b {
                0.0
            } else if adjacent(a, b) || (vowel(a) && vowel(b)) {
                1.0
            } else {
                1.5
            };
            // People rarely miss a word's first letter.
            if j == 1 && i == 1 && a != b {
                other += 0.6;
            }
            let mut best = (d[i - 1][j - 1] + other).min(d[i][j - 1] + dropped(j - 1)).min(d[i - 1][j] + added(i - 1));
            if i > 1 && j > 1 && a == m[j - 2] && t[i - 2] == b && a != b {
                best = best.min(d[i - 2][j - 2] + if j == 2 { 1.1 } else { 0.8 });
            }
            d[i][j] = best;
        }
    }
    if prefix {
        d[n].iter().copied().fold(f32::INFINITY, f32::min)
    } else {
        d[n][k]
    }
}

/// The most slips a word of this many letters can have and still be told: one in a short word,
/// two and a bit in a long one.
fn most_slips(letters: usize) -> f32 {
    match letters {
        0..=2 => 0.2,
        3..=4 => 1.1,
        5..=7 => 1.8,
        _ => 2.4,
    }
}

/// `meant` as a slip for `typed` (or for its start, with `prefix`): the log-probability of the
/// slips, None when they are too many.
pub fn slip_score(typed: &str, meant: &str, prefix: bool) -> Option<f32> {
    let s = slips(typed, meant, prefix);
    (s <= most_slips(typed.chars().count())).then_some(-SLIP * s)
}

/// `fix` with the capitals of `typed`: "Teh" for "the" gives "The".
pub fn match_case(typed: &str, fix: &str) -> String {
    let upper = typed.chars().next().is_some_and(char::is_uppercase);
    let mut c = fix.chars();
    match c.next() {
        Some(f) if upper && f.is_lowercase() => f.to_uppercase().chain(c).collect(),
        _ => fix.to_string(),
    }
}

/// The word just finished at the end of `text` (one or two spaces after it): the text before
/// it, the word and the spaces. Only plain words: letters, two or more.
pub fn finished_word(text: &str) -> Option<(&str, &str, &str)> {
    let trimmed = text.trim_end_matches(' ');
    let spaces = &text[trimmed.len()..];
    if spaces.is_empty() || spaces.len() > 2 {
        return None;
    }
    let start = trimmed.char_indices().rev().take_while(|(_, c)| words::is_word_char(*c)).last().map(|(i, _)| i)?;
    let word = &trimmed[start..];
    (word.chars().count() >= 2 && word.chars().all(words::is_letter)).then_some((&trimmed[..start], word, spaces))
}

/// The letters a suggestion adds to the word being typed.
pub fn head(suggestion: &str) -> &str {
    let end = suggestion.char_indices().find(|(_, c)| !(words::is_letter(*c) || matches!(c, '\'' | '\u{2019}'))).map_or(suggestion.len(), |(i, _)| i);
    &suggestion[..end]
}

/// Whether the caret stands inside a word, with letters on both sides.
pub fn inside_word(before: &str, after: &str) -> bool {
    before.chars().next_back().is_some_and(crate::words::is_word_char) && after.chars().next().is_some_and(crate::words::is_word_char)
}

/// Whether a word is a name (a capital inside a sentence), an acronym or a code: nothing the
/// spell checker should judge. `before` is the text before it.
pub fn is_special(word: &str, before: &str) -> bool {
    let pre = before.trim_end();
    let sentence_start = pre.is_empty() || words::ends_sentence(pre) || before.trim_end_matches([' ', '\t']).ends_with('\n');
    let capitalized = word.chars().next().is_some_and(char::is_uppercase);
    (capitalized && !sentence_start)
        || word.chars().any(|c| c.is_ascii_digit())
        || word.chars().filter(|c| c.is_alphabetic()).all(char::is_uppercase)
        || word.chars().skip(1).any(char::is_uppercase)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_caret_inside_a_word_is_seen() {
        assert!(inside_word("I will recie", "ve it"));
        assert!(!inside_word("I will recieve", " it") && !inside_word("I will ", "it") && !inside_word("recie", ""));
    }

    #[test]
    fn slips_count_what_fingers_do() {
        assert_eq!(slips("receive", "receive", false), 0.0);
        assert!(slips("recieve", "receive", false) <= 0.8, "swapped letters");
        assert!(slips("tomorow", "tomorrow", false) <= 0.6, "a double letter typed once");
        assert!(slips("dont", "don't", false) < 0.3);
        assert!(slips("adress", "address", false) < slips("adress", "dress", false));
        assert!(slips("wich", "which", false) < slips("wich", "rich", false));
        assert!(slips("nhai", "nahi", false) < 1.7 && slips("nhai", "nahi", false) < slips("nhai", "Thai", false) + 0.7);
        // The start of a word: nothing missing counts yet.
        assert!(slips("recie", "receive", true) <= 0.8);
        assert_eq!(slips("rec", "receive", true), 0.0);
        assert!(slips("recie", "receive", false) > 1.5);
        assert_eq!(slip_score("teh", "conference", false), None);
        assert!(slip_score("teh", "the", false).is_some() && slip_score("hw", "how", false).is_none());
    }

    #[test]
    fn finds_the_word_just_finished() {
        assert_eq!(finished_word("I will recieve "), Some(("I will ", "recieve", " ")));
        assert_eq!(finished_word("(teh "), Some(("(", "teh", " ")));
        assert_eq!(finished_word("I will recieve"), None);
        assert_eq!(finished_word("well-knwon "), None, "part of a longer word");
        assert_eq!(finished_word("a   "), None);
    }

    #[test]
    fn reads_the_head_and_the_case() {
        assert_eq!(head("nately come"), "nately");
        assert_eq!(head(" best"), "");
        assert_eq!(head("n't, ok"), "n't");
        assert_eq!(match_case("Teh", "the"), "The");
        assert_eq!(match_case("im", "I'm"), "I'm");
        assert!(is_special("Priyan", "I met ") && is_special("API", "The ") && is_special("iOs", "An "));
        assert!(!is_special("Teh", "Done. ") && !is_special("teh", "On "));
    }
}
