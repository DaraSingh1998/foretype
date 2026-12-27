//! Romanized Hindi ("Hinglish"). No system dictionary knows it, so the spell checker calls
//! "jaldi" a typo and offers "hain" -> "hair". A list of its most common words, with their
//! usual spellings, lets the core spare those words, tell when a field is written in it and
//! find the word a slip was meant to be ("nhai" -> "nahi"). In such a field the checker has
//! nothing useful to say about the other words either: a fix needs the model's clear support
//! (D61), and without the built-in engine the typo gate and autocorrect stand down (D41).

use std::sync::OnceLock;

/// Common romanized Hindi words, lowercased, with their frequent spelling variants. Words
/// that are also English words (main, me, to, do, par, hum, the, are, sun, bus, log, mat,
/// teen, tab, sake, mile, sham, pass, door) are left out: they would make English look
/// like Hinglish.
/// The second part holds more common words and the regular forms of common verbs (dekhna,
/// dekhta, dekhunga, ...), less those the macOS spell checker knows as English.
const WORDS: &str = include_str!("../data/hinglish.txt");

fn list() -> &'static [&'static str] {
    static LIST: OnceLock<Vec<&'static str>> = OnceLock::new();
    LIST.get_or_init(|| {
        let mut v: Vec<&str> = WORDS.lines().filter(|l| !l.starts_with('#')).flat_map(str::split_whitespace).collect();
        v.sort_unstable();
        v.dedup();
        v
    })
}

/// True if `lower` (lowercased) is a common romanized Hindi word.
pub fn is_word(lower: &str) -> bool {
    list().binary_search(&lower).is_ok()
}

/// True if a common romanized Hindi word starts with `lower` (lowercased).
pub fn has_prefix(lower: &str) -> bool {
    let list = list();
    let i = list.partition_point(|w| *w < lower);
    list.get(i).is_some_and(|w| w.starts_with(lower))
}

/// Listed words that `typed` could be a slip for: one slip away (with `prefix`, its letters
/// are only the word's start). Closest first, at most 6.
pub fn near(typed: &str, prefix: bool) -> Vec<String> {
    if !typed.is_ascii() || typed.len() < 3 {
        return Vec::new();
    }
    let mut v: Vec<(f32, &str)> = list().iter().map(|w| (crate::spelling::slips(typed, w, prefix), *w)).filter(|(s, _)| *s > 0.0 && *s <= 1.1).collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v.into_iter().take(6).map(|(_, w)| w.to_string()).collect()
}

/// How many of the last `WINDOW` words must be on the list for the text to count as
/// romanized Hindi. One could be a loanword ("chai") in English.
const MIN_HITS: usize = 2;
const WINDOW: usize = 40;

/// True when `text` (the field before the word being judged) reads as romanized Hindi.
pub fn in_context(text: &str) -> bool {
    text.rsplit(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .take(WINDOW)
        .filter(|w| w.is_ascii() && is_word(&w.to_ascii_lowercase()))
        .nth(MIN_HITS - 1)
        .is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_words_and_prefixes() {
        assert!(is_word("nahi") && is_word("accha") && is_word("yaar") && is_word("kya"));
        assert!(!is_word("main") && !is_word("the") && !is_word("recieve"));
        assert!(has_prefix("jald") && has_prefix("dekht") && has_prefix("zaro") && has_prefix("pichl"));
        assert!(!has_prefix("recie") && !has_prefix("zzq"));
    }

    #[test]
    fn tells_hinglish_from_english() {
        assert!(in_context("Haan yaar, kal milte "));
        assert!(in_context("Mujhe nahi pata tha ki meeting cancel ho gayi, "));
        assert!(!in_context("Thanks for the notes, I will send the timeline on "));
        assert!(!in_context("Shall we get chai after the review? I can do "), "one loanword");
        assert!(!in_context(""));
        // Only the recent words count.
        let old = format!("kya haal hai yaar. {}", "We shipped the release and the notes are out. ".repeat(5));
        assert!(!in_context(&old));
    }

    #[test]
    fn the_list_is_clean() {
        for w in list() {
            assert!(w.chars().all(|c| c.is_ascii_lowercase()), "{w}");
        }
        assert!(list().len() > 300);
    }

    #[test]
    fn finds_what_a_slip_meant() {
        assert!(near("nhai", false).contains(&"nahi".to_string()));
        assert!(near("krunga", false).contains(&"karunga".to_string()));
        assert!(near("jadl", true).iter().any(|w| w == "jaldi"));
        assert!(near("xqzv", false).is_empty() && near("hai", false).iter().all(|w| w != "hai"));
    }
}
