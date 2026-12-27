//! A personalization profile derived from the user's writing history: which (non-trivial)
//! words they use and how often, plus a picker for short examples of their past writing in
//! the same app. The engine turns the word list into a decode-time bias, which nudges word
//! choice towards the user's vocabulary without fine-tuning anything; deleting the history
//! restores the unmodified model immediately.

use std::collections::{HashMap, HashSet};

use crate::history::Record;
use crate::words;

/// Very common English words: frequent in everyone's writing, so biasing them says nothing
/// about the user and only distorts the model.
const STOPWORDS: &str = "the and that have for not with you this but his from they say her she will one all \
would there their what out about who get which when make can like time just him know take people into year your \
good some could them see other than then now look only come its over think also back after use two how our work \
first well way even new want because any these give day most are was were been has had did does doing done being \
very much more many such each both few those here where why while should might must shall into onto upon also \
just really still again ever never always maybe please thanks thank hello dear best regards yes okay sure";

/// Times a word must have been written to count as the user's own.
const HABIT: u32 = 3;

#[derive(Debug, Default, Clone)]
pub struct Profile {
    /// Lowercased word -> (count, most recent spelling as written).
    words: HashMap<String, (u32, String)>,
    /// Lowercased word -> the words written right after it: (count, most recent spelling) by
    /// lowercased word. Every word counts here, "the" and "hai" too.
    next: HashMap<String, HashMap<String, (u32, String)>>,
    stop: HashSet<&'static str>,
}

impl Profile {
    pub fn new() -> Self {
        Self { words: HashMap::new(), next: HashMap::new(), stop: STOPWORDS.split_whitespace().collect() }
    }

    pub fn from_records(records: &[Record]) -> Self {
        let mut p = Self::new();
        for r in records {
            p.add_text(&r.text);
        }
        p
    }

    pub fn add_text(&mut self, text: &str) {
        let text = crate::privacy::redact(text);
        self.add_pairs(&text);
        for raw in text.split(|c: char| !(words::is_letter(c) || c == '\'' || c == '\u{2019}' || c == '-')) {
            let w = raw.trim_matches(|c: char| c == '\'' || c == '\u{2019}' || c == '-');
            if w.chars().count() < 4 || w.chars().any(|c| c.is_ascii_digit()) {
                continue;
            }
            let key = w.to_lowercase();
            if self.stop.contains(key.as_str()) {
                continue;
            }
            let e = self.words.entry(key).or_insert((0, String::new()));
            e.0 += 1;
            e.1 = w.to_string();
        }
    }

    /// Counts which word follows which, within a line and a sentence.
    fn add_pairs(&mut self, text: &str) {
        for line in text.lines() {
            let mut prev = String::new();
            for raw in line.split_whitespace() {
                let w = raw.trim_matches(|c: char| !words::is_letter(c));
                if w.is_empty() || w.contains('\u{2022}') {
                    prev.clear();
                    continue;
                }
                let key = w.to_lowercase();
                // "Hi," before "Sam": the comma keeps them apart.
                let joined = raw.starts_with(w);
                if joined && !prev.is_empty() {
                    let e = self.next.entry(std::mem::take(&mut prev)).or_default().entry(key.clone()).or_insert((0, String::new()));
                    e.0 += 1;
                    e.1 = w.to_string();
                }
                prev = if raw.ends_with(w) { key } else { String::new() };
            }
        }
    }

    /// What the user habitually writes next: word -> (next word, weight in (0, 1]) for next
    /// words written twice or more after it and at least a third of the time, weighed by that
    /// share. "hai" or "the" is followed by many words, some twice by chance: steering to those
    /// made Hinglish suggestions worse. The `limit` most written words are kept.
    pub fn followers(&self, limit: usize) -> HashMap<String, Vec<(String, f32)>> {
        let mut v: Vec<(u32, &String, Vec<(String, f32)>)> = Vec::new();
        for (w, next) in &self.next {
            let total: u32 = next.values().map(|(n, _)| n).sum();
            let mut kept: Vec<(String, f32)> =
                next.values().filter(|(n, _)| *n >= 2 && *n * 3 >= total).map(|(n, s)| (s.clone(), (*n as f32 / (total as f32 + 1.0)).sqrt())).collect();
            if !kept.is_empty() {
                kept.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                kept.truncate(8);
                v.push((total, w, kept));
            }
        }
        v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        v.truncate(limit);
        v.into_iter().map(|(_, w, k)| (w.clone(), k)).collect()
    }

    pub fn word_count(&self) -> usize {
        self.words.len()
    }

    /// Times the user wrote a (lowercased) word.
    pub fn count(&self, lower: &str) -> u32 {
        self.words.get(lower).map_or(0, |(n, _)| *n)
    }

    /// True if the user writes this (lowercased) word: `HABIT` times at least. Once or twice
    /// may have been a typo, which must not count as the user's word from then on.
    pub fn is_habit(&self, lower: &str) -> bool {
        self.count(lower) >= HABIT
    }

    /// True if one of the user's words starts with `lower_prefix`.
    pub fn has_habit_prefix(&self, lower_prefix: &str) -> bool {
        self.words.iter().any(|(w, (n, _))| *n >= HABIT && w.starts_with(lower_prefix))
    }

    /// What the user's habit of writing `lower` adds to its log-probability (0 to 3).
    pub fn habit(&self, lower: &str) -> f32 {
        if self.is_habit(lower) { (self.count(lower) as f32).ln().min(3.0) } else { 0.0 }
    }

    /// The user's words that `typed` could be a slip for: one slip away (with `prefix`, its
    /// letters are only the word's start). Most written first, at most 4.
    pub fn near(&self, typed: &str, prefix: bool) -> Vec<String> {
        let n = typed.chars().count();
        if n < 4 {
            return Vec::new();
        }
        let first = typed.to_lowercase().chars().next();
        let mut v: Vec<(u32, &str)> = self
            .words
            .iter()
            .filter(|(w, (c, _))| *c >= HABIT && w.chars().next() == first && (prefix || w.chars().count().abs_diff(n) <= 1))
            .filter(|(w, _)| (0.01..=1.1).contains(&crate::spelling::slips(typed, w, prefix)))
            .map(|(_, (c, w))| (*c, w.as_str()))
            .collect();
        v.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        v.into_iter().take(4).map(|(_, w)| w.to_string()).collect()
    }

    /// Words used at least `min_count` times with a weight in (0, 1]: log-scaled by count.
    pub fn weighted_words(&self, limit: usize, min_count: u32) -> Vec<(String, f32)> {
        let mut v: Vec<(&String, u32)> = self
            .words
            .values()
            .filter(|(c, _)| *c >= min_count)
            .map(|(c, w)| (w, *c))
            .collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        v.truncate(limit);
        let max = v.first().map_or(1, |x| x.1).max(2) as f32;
        v.into_iter().map(|(w, c)| (w.clone(), ((1.0 + c as f32).ln() / (1.0 + max).ln()).min(1.0))).collect()
    }
}

fn word_set(text: &str) -> HashSet<String> {
    text.split(|c: char| !words::is_letter(c))
        .filter(|w| w.chars().count() >= 4)
        .map(str::to_lowercase)
        .collect()
}

/// Up to `max` short snippets of the user's earlier writing in `app`, most similar to
/// `text_before` first (shared words), then most recent; at most `max_chars` each.
pub fn examples(records: &[Record], app: &str, text_before: &str, max: usize, max_chars: usize) -> Vec<String> {
    let current = word_set(text_before);
    let mut scored: Vec<(usize, u64, &Record)> = records
        .iter()
        .filter(|r| r.app == app && r.text.chars().count() >= 30)
        .filter(|r| !text_before.contains(r.text.trim()))
        .map(|r| (word_set(&r.text).intersection(&current).count(), r.ts, r))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
    scored
        .into_iter()
        .take(max)
        .map(|(_, _, r)| {
            // Records written before the privacy filters may hold a secret.
            let t = crate::privacy::redact(r.text.trim());
            let t = t.as_ref();
            if t.chars().count() <= max_chars {
                t.to_string()
            } else {
                let cut: String = t.chars().take(max_chars).collect();
                let end = cut.rfind(char::is_whitespace).unwrap_or(cut.len());
                format!("{}\u{2026}", cut[..end].trim_end())
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_skips_stopwords_and_short_words() {
        let p = Profile::from_records(&[
            Record { ts: 1, app: "a".into(), text: "Priya, the reconciliation report is with Priya and Marco.".into() },
            Record { ts: 2, app: "a".into(), text: "Ask Priya about the reconciliation numbers.".into() },
        ]);
        let w = p.weighted_words(10, 2);
        assert_eq!(w[0].0, "Priya");
        assert!(w.iter().any(|(x, _)| x == "reconciliation"));
        assert!(!w.iter().any(|(x, _)| x == "the" || x == "with" || x == "Marco"));
        assert!(w.iter().all(|(_, s)| *s > 0.0 && *s <= 1.0));
    }

    #[test]
    fn profile_keeps_hindi_words_whole() {
        let p = Profile::from_records(&[Record { ts: 1, app: "a".into(), text: "क्या तुम दफ़्तर आ रहे हो?".into() }]);
        assert!(p.count("क्या") == 1 && p.count("दफ़्तर") == 1);
        assert!(p.count("फ़") == 0);
    }

    #[test]
    fn examples_prefer_same_app_and_overlap() {
        let recs = vec![
            Record { ts: 1, app: "mail".into(), text: "Thanks for the planning notes, I will send the timeline Thursday.".into() },
            Record { ts: 2, app: "mail".into(), text: "Lunch tomorrow works for me, see you at the usual place then.".into() },
            Record { ts: 3, app: "slack".into(), text: "planning notes timeline Thursday review is all set for today".into() },
        ];
        let ex = examples(&recs, "mail", "Hi Priya, about the timeline for the planning review", 1, 200);
        assert_eq!(ex, vec!["Thanks for the planning notes, I will send the timeline Thursday.".to_string()]);
        let ex = examples(&recs, "mail", "", 2, 20);
        assert_eq!(ex.len(), 2);
        assert!(ex[0].ends_with('\u{2026}') && ex[0].chars().count() <= 21);
    }

    fn written(texts: &[&str]) -> Profile {
        let mut p = Profile::new();
        texts.iter().for_each(|t| p.add_text(t));
        p
    }

    #[test]
    fn a_word_is_a_habit_only_after_a_few_times() {
        let p = written(&["I will recieve it", "Ask Zoya about it", "Zoya knows", "Tell Zoya and the kubectl folks"]);
        assert!(!p.is_habit("recieve") && !p.has_habit_prefix("reciev"), "one typo is no habit");
        assert!(p.is_habit("zoya") && p.has_habit_prefix("zo"));
        assert!(p.habit("zoya") > 0.0 && p.habit("recieve") == 0.0);
        assert_eq!(p.near("Zoay", false), vec!["Zoya".to_string()]);
        assert!(p.near("Zoya", false).is_empty(), "typed right");
        assert!(p.near("recieev", false).is_empty());
    }

    #[test]
    fn followers_are_what_was_written_next_twice() {
        let p = written(&["kal office aana hai", "kal office jaldi", "kal milte hain", "Hi, office is open. Kal Office band"]);
        let f = p.followers(10);
        assert_eq!(f["kal"], vec![("Office".to_string(), (3.0f32 / 5.0).sqrt())]);
        let hai = written(&["hai ki nahi", "hai ki haan", "hai toh", "hai aur", "hai na", "hai kya", "hai bas"]);
        assert!(hai.followers(10).is_empty(), "two of seven is chance");
        assert!(!f.contains_key("hi"), "a comma keeps words apart");
        assert!(!f.contains_key("office") && !f.contains_key("open"), "once is no habit, and a sentence ends");
    }
}
