//! The downloadable model catalog, shared by every shell. Shells download and verify the
//! files (platform networking); the core decides which one fits the machine.

use serde::{Deserialize, Serialize};

pub const CATALOG: &str = include_str!("../../models/catalog.json");

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub tier: String,
    pub file: String,
    pub url: String,
    pub sha256: String,
    pub bytes: u64,
    pub min_ram_gb: u32,
    pub license: String,
    /// Languages (primary subtags, "hi") this model measured clearly better on than the
    /// tier models.
    #[serde(default)]
    pub best_for: Vec<String>,
    /// The one model to offer this user.
    #[serde(default)]
    pub recommended: bool,
    /// The `best_for` language that made this the recommended model; none when memory alone
    /// decided.
    #[serde(default)]
    pub recommended_for: Option<String>,
    /// The pick by memory alone. Shells fall back to it when no model was chosen, so a
    /// language recommendation never changes which installed model runs.
    #[serde(default)]
    pub memory_pick: bool,
}

#[derive(Deserialize)]
struct Catalog {
    models: Vec<ModelInfo>,
}

/// Tier for a machine: the 0.6B model below 12 GB of RAM, the 1.7B model otherwise. The
/// 4B model is never recommended (about twice the latency), Gemma 4 E2B only by language.
pub fn recommended_tier(ram_gb: u32) -> &'static str {
    if ram_gb < 12 {
        "light"
    } else {
        "default"
    }
}

/// "hi" for "hi", "hi-IN", "hi_IN" or "hi-Latn".
fn primary_subtag(tag: &str) -> String {
    tag.split(['-', '_']).next().unwrap_or_default().to_ascii_lowercase()
}

/// The catalog with `recommended` set for this machine and user; models needing more RAM
/// are left out. `languages` are BCP 47 tags of the languages the user writes, as far as the
/// platform knows without reading any text (preferred languages, keyboards). A model that is
/// `best_for` one of them is recommended over the tier's.
pub fn catalog<S: AsRef<str>>(ram_gb: u32, languages: &[S]) -> Vec<ModelInfo> {
    let c: Catalog = serde_json::from_str(CATALOG).expect("bundled models/catalog.json is valid");
    let tier = recommended_tier(ram_gb);
    let mut models: Vec<ModelInfo> = c.models.into_iter().filter(|m| m.min_ram_gb <= ram_gb.max(8)).collect();
    let spoken: Vec<String> = languages.iter().map(|l| primary_subtag(l.as_ref())).collect();
    let by_language = models
        .iter()
        .enumerate()
        .find_map(|(i, m)| m.best_for.iter().find(|l| spoken.contains(l)).map(|l| (i, l.clone())));
    for m in &mut models {
        m.memory_pick = m.tier == tier;
        m.recommended = m.memory_pick && by_language.is_none();
    }
    if let Some((i, language)) = by_language {
        models[i].recommended = true;
        models[i].recommended_for = Some(language);
    }
    models
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: [&str; 0] = [];

    fn only(models: &[ModelInfo], pick: impl Fn(&ModelInfo) -> bool) -> &ModelInfo {
        let picked: Vec<_> = models.iter().filter(|m| pick(m)).collect();
        assert_eq!(picked.len(), 1);
        picked[0]
    }

    #[test]
    fn tiers() {
        let small = catalog(8, &NONE);
        assert!(small.iter().all(|m| m.min_ram_gb <= 8));
        assert_eq!(small.iter().find(|m| m.recommended).unwrap().tier, "light");
        let big = catalog(18, &NONE);
        assert_eq!(big.len(), 4);
        assert!(big.iter().filter(|m| m.tier == "quality").all(|m| !m.recommended));
        assert_eq!(big.iter().find(|m| m.recommended).unwrap().file, "Qwen3-1.7B-Base.Q4_K_M.gguf");
        assert!(big.iter().all(|m| m.sha256.len() == 64 && m.url.starts_with("https://huggingface.co/")));
        assert!(big.iter().all(|m| m.memory_pick == m.recommended && m.recommended_for.is_none()));
    }

    #[test]
    fn hindi_recommends_gemma_where_it_fits() {
        for tag in ["hi", "hi-IN", "hi_IN", "hi-Latn", "HI-Deva-IN"] {
            let models = catalog(16, &["en-IN", tag]);
            let rec = only(&models, |m| m.recommended);
            assert_eq!(rec.id, "gemma-4-e2b-q4km", "{tag}");
            assert_eq!(rec.recommended_for.as_deref(), Some("hi"));
            // What runs when nothing was chosen stays the memory pick.
            assert_eq!(only(&models, |m| m.memory_pick).tier, "default");
        }
    }

    #[test]
    fn hindi_below_16_gb_keeps_the_memory_pick() {
        for (ram, tier) in [(8, "light"), (11, "light"), (12, "default"), (15, "default")] {
            let models = catalog(ram, &["hi-IN"]);
            let rec = only(&models, |m| m.recommended);
            assert_eq!((rec.tier.as_str(), rec.memory_pick, &rec.recommended_for), (tier, true, &None), "{ram} GB");
            assert!(models.iter().all(|m| m.best_for.is_empty()), "{ram} GB lists no model for Hindi");
        }
    }

    #[test]
    fn other_languages_keep_the_memory_pick() {
        // "hif" (Fiji Hindi) and "mr" (Marathi, also Devanagari) weren't measured.
        let models = catalog(32, &["en-IN", "mr-IN", "hif", "de", ""]);
        assert_eq!(only(&models, |m| m.recommended).tier, "default");
        // The note on the model doesn't depend on the user's languages.
        assert_eq!(only(&models, |m| !m.best_for.is_empty()).best_for, ["hi"]);
    }
}
