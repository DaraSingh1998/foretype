//! Replays typing through the core, the way a shell would, and reports latency and how
//! much typing the suggestions would have saved.
//!
//! The simulated user types one character at a time and presses Tab (accept next word)
//! whenever the visible suggestion's next word is exactly what they were about to type.
//!
//! --cpu runs without Metal offload. --beam N searches N phrases at once (default 1, greedy). --spell FILE replays the typo gate and autocorrect with
//! the macOS spell checker's verdicts (from tools/spell-map); without it neither fires.
//! usage (MODEL may be "-" with --backend llama-server|openai --url URL [--remote-model NAME]):
//!   ft-replay MODEL TEXT_FILE [--prime N] [--chars N] [--words N] [--app NAME] [--screen FILE] [-v]
//!   ft-replay MODEL --corpus CORPUS.jsonl [--words N] [--no-prefetch] [--only PREFIX] [--think MS]
//!       --think: simulated reaction time between seeing a suggestion and the next key
//!       (default 0: an instant user, which never lets a prefetch finish)
//!   ft-replay MODEL --corpus CORPUS.jsonl --details eval/details.json [--details-in-prompt]
//!       the user's own details per document id ("*" for the others; see eval/details.json):
//!       fills ("Regards,\n" -> the name), and with --details-in-prompt the writer line too.
//!   ft-replay MODEL --corpus CORPUS.jsonl --personal-loo [--only sw-] [--strength 0|1|2] [--no-examples] [--no-phrases]
//!       leave-one-out personalization: each document is replayed with the other selected
//!       documents as the user's writing history, with and without personalization.
//!       --on-only skips the run without. --follow F sets `follow_strength` (D62; 0 is off).
//!       --no-phrases leaves out the phrase lookup (D54; source "phrase").
//!   ft-replay MODEL --corpus CORPUS.jsonl --mid-line-eval [--typed N]
//!       mid-line check: at word starts in the middle of lines, with the next word's first N
//!       letters typed (default 1) and the rest of the line after the caret, counts how often
//!       the first suggested word is the word that was there.
//!   ft-replay MODEL --corpus CORPUS.jsonl --check-cache [--docs N] [--chars N] [--long]
//!       cache-reuse check: types each document (with a burst of backspaces every 9
//!       keystrokes) through an engine that reuses its cache and through one reset before
//!       every request, and counts the suggestions that differ. --long puts 1,400
//!       characters of other documents before the text and as screen context, so prompts
//!       pass 512 tokens (Gemma 4's sliding window). --fresh-batch N adds a third pass, fresh
//!       but prefilled in batches of N: it differs from the first fresh pass only in float
//!       rounding, which shows how much of a mismatch rate is noise rather than rollback.
//!       --fields N interleaves N documents 15 requests at a time, each with its own long
//!       screen text (implies --long), and before each request prefills it in the background
//!       first (D47): slot reuse, shared prefixes, background prefill and, with --saved-mb,
//!       saved contexts all have to give what a fresh prefill gives.
//!   ft-replay MODEL --corpus CORPUS.jsonl --token-cost
//!       tokenizer cost: characters per token and tokens per word of the corpus text.
//!   ft-replay MODEL --corpus eval/corpus-multiwindow.jsonl --context-mode none|focused|other|both
//!       per document, its `screen` (text of the focused window around the field) and
//!       `context` (another app's window, `context_app` and `context_title`): `focused` sends
//!       `screen` as screen context, `other` sends `context` as the pool of other apps' text
//!       (`set_context`, a window on screen; the core picks passages into the prompt's
//!       other-apps section), `both` sends both. `other-screen` and `both-screen` are Phase A's
//!       stand-in: `context` (then `screen`) through screen context, under its 1,500-character
//!       cap. Default `none`.
//!       --distractors N adds the next N documents' `context` to the pool as windows viewed
//!       2, 4, … minutes ago (relevance ranking has to pick the right one); --other-recent
//!       makes the document's own window a recently viewed one (1 minute ago) instead of one
//!       on screen; --other-tokens N is the section's budget (default 512, as on 8 GB Macs).
//!   ft-replay MODEL --corpus eval/corpus-multiwindow.jsonl --ctx-bench [--n-ctx N] [--fill F] [--type N]
//!       long-context cost: per document, a prompt whose screen section holds other text,
//!       then the document's `context` and `screen`, filled to F of the window (default 0.9);
//!       the first suggestion from an empty cache (prefill + generation), then the next N
//!       keystrokes (default 40) reusing the cache; this process's resident memory and
//!       footprint after loading and at the end. Run one process per n_ctx (peak footprint
//!       is per process).
//!   ft-replay MODEL --corpus eval/corpus-typos.jsonl --typos [--half dev|test] [--only en-|hng-|common-]
//!       typing mistakes (D61): types each `typed` word after its `before`, and counts, for the
//!       keystrokes from the slip on, how often a suggestion went on with the misspelling, the
//!       fix (`intended`) or a wrong one was offered, and what was offered after the space.
//!       Use with --speller. -v lists every word.
//!   --speller build/spell-map: the app's own spell checker, asked live (its --serve mode), so
//!       spelling is judged as in the app (D61). --margin A[,B] and --spell-min P set
//!       `fix_margin`, `fix_margin_hinglish` and `spell_min_confidence`.
//!   --deadline MS: the generation deadline (default 300, as in the app). A long one keeps
//!       quality numbers independent of the machine's load, so replays can run side by side.
//!   ft-replay MODEL --restart-check
//!       swaps engines twice in one process as the app does when the model, the server or the
//!       context size changes (other apps' text on a 16 GB Mac): a new core (n_ctx 4096, then
//!       2048) is created while the old one is loaded and has just answered, the old one is
//!       freed on another thread, and the new one must load and answer.
//!   ft-replay MODEL --corpus eval/corpus-multiwindow.jsonl --switch-bench [--key-ms 150] [--other-tokens N] [--chars N]
//!       double buffering (D47): types each document at a fixed pace (a key every --key-ms,
//!       default 150 ms, whatever the suggestion's latency), with its other window and screen
//!       text, then swaps the other-apps pool for a long window that fills the section budget
//!       (as when the user switches windows) and types on: latency of the keystrokes before,
//!       of the first one after the change and of those while the new header prefills, how
//!       many were served with the previous header, and how long the new one took to be ready.
//!   ft-replay MODEL --corpus eval/corpus-multiwindow.jsonl --chunk-bench [--n-ctx N] [--fill F]
//!       background prefill step size (D47): per document a prompt filled to F of the window
//!       (default 0.5) is prefilled in the background with steps of 10 to 640 ms of work: the
//!       time until it is ready, and how long one step takes (what a keystroke may wait).
//!   --n-ctx N: the context size in tokens for every mode (default 2048, as in the app).
//!   --kv f16|q8_0, --fa on|off, --slots N, --kv-cells N, --saved-mb N: the engine's KV cache
//!       (D47; defaults are the engine's: f16, flash attention as llama.cpp decides, 2 slots,
//!       n_ctx cells per slot, no saved contexts).
//!   --instructions FILE (core/data/default-instructions.json format) or --default-instructions
//!       types with those custom instructions (corpus apps such as "Mail" stand in for their
//!       bundle IDs); without either, with none.
//!   Confidence gate and phrase search (D51; the app's defaults unless set): --gate B[,M]
//!       shows a suggestion only when its first word is at least B likely after a space or
//!       punctuation and M likely mid-word (M defaults to B; default 0.15,0.08 for greedy
//!       results and 0.05,0.10 for beam search results; --gate 0 turns it off for both). Beam
//!       results are judged mid-word by the likelier of their own first word and greedy
//!       decoding's (D59; --gate-either names this default), --gate-beam by their own alone,
//!       --gate-greedy by greedy decoding's alone (logged as "g"); --beam-first keeps greedy's
//!       first word in the beam search;
//!       --rank-sum ranks phrases by total instead of mean log-probability; --extend X cuts
//!       words after the first that are less than X likely (default 0.05; --extend 0 keeps all). --confidence-log FILE writes one
//!       JSON line per keystroke showing a model suggestion (its first word's probability, mid-word
//!       or not, next word right, words shown and right) for sweeping the bars offline.
//!   --alternatives turns word alternatives on (D50): the user still takes only the
//!       suggestion, so its numbers must not move, and the summary counts how often an
//!       alternative's next word was right where the suggestion's wasn't. --oracle takes that
//!       alternative (Option+N, one keystroke like Tab): the upper bound of what the picker
//!       saves. --on-demand asks for alternatives (the on-demand key) whenever the suggestion's
//!       next word is wrong and it came without any, and times the answers.

use std::collections::BTreeMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use foretype_core::context::{self, ContextInput};
use foretype_core::details::UserDetails;
use foretype_core::engine::{Engine, EngineConfig, GenError, GenOptions};
use foretype_core::instructions::{self, DefaultInstructions};
use foretype_core::others::{self, OtherApps, Passage, Query};
use foretype_core::session::AcceptMode;
use foretype_core::{words, Core, CoreConfig, Event, Settings, Snapshot};

fn pct(v: &[f64], p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let mut v = v.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() - 1) as f64 * p).round() as usize]
}

#[derive(Default)]
struct Stats {
    chars: usize,
    keystrokes: usize,
    accepts: usize,
    accepted_chars: usize,
    shown: usize,
    /// Keystrokes with a suggestion on screen, and those whose suggestion's next word was
    /// right: [in the middle of a word, after one].
    shown_at: [usize; 2],
    right_at: [usize; 2],
    /// Suggestions on screen that were right in full, and their words: shown, and wrong
    /// (every word after the first one that isn't what comes next).
    whole_right: usize,
    words_shown: usize,
    words_wrong: usize,
    model_ms: Vec<f64>,
    /// The first model suggestion of each replay: it pays for prefilling the whole header.
    first_ms: Vec<f64>,
    prefills: Vec<f64>,
    sources: BTreeMap<&'static str, usize>,
    /// Continuations shown with 0, 1, 2 and 3 alternatives (--alternatives).
    with_alts: [usize; 4],
    /// The suggestion's next word was wrong and alternative 1, 2 or 3's was right.
    alt_right: [usize; 3],
    /// Alternatives taken (--oracle).
    alt_accepts: usize,
    alt_accepted_chars: usize,
    /// On-demand requests (--on-demand), how many found any, and how long each took.
    demands: usize,
    demands_found: usize,
    demand_ms: Vec<f64>,
}

impl Stats {
    fn add(&mut self, o: &Stats) {
        self.chars += o.chars;
        self.keystrokes += o.keystrokes;
        self.accepts += o.accepts;
        self.accepted_chars += o.accepted_chars;
        self.shown += o.shown;
        for i in 0..2 {
            self.shown_at[i] += o.shown_at[i];
            self.right_at[i] += o.right_at[i];
        }
        self.whole_right += o.whole_right;
        self.words_shown += o.words_shown;
        self.words_wrong += o.words_wrong;
        self.model_ms.extend(&o.model_ms);
        self.first_ms.extend(&o.first_ms);
        self.prefills.extend(&o.prefills);
        for (k, v) in &o.sources {
            *self.sources.entry(k).or_default() += v;
        }
        for i in 0..4 {
            self.with_alts[i] += o.with_alts[i];
        }
        for i in 0..3 {
            self.alt_right[i] += o.alt_right[i];
        }
        self.alt_accepts += o.alt_accepts;
        self.alt_accepted_chars += o.alt_accepted_chars;
        self.demands += o.demands;
        self.demands_found += o.demands_found;
        self.demand_ms.extend(&o.demand_ms);
    }

    fn print(&self, label: &str) {
        println!(
            "{label}: {} chars, keystrokes saved {:.1}%, chars/accept {:.2}, accepts {}, model p50 {:.0} ms p90 {:.0} ms, first p50 {:.0} ms p90 {:.0} ms, sources {:?}",
            self.chars,
            100.0 * (1.0 - self.keystrokes as f64 / self.chars.max(1) as f64),
            if self.accepts > 0 { self.accepted_chars as f64 / self.accepts as f64 } else { 0.0 },
            self.accepts,
            pct(&self.model_ms, 0.5),
            pct(&self.model_ms, 0.9),
            pct(&self.first_ms, 0.5),
            pct(&self.first_ms, 0.9),
            self.sources
        );
        let per = |n: usize, of: usize| if of > 0 { 100.0 * n as f64 / of as f64 } else { 0.0 };
        let right = self.right_at[0] + self.right_at[1];
        println!(
            "{label} shown: at {:.1}% of keystrokes, next word right {:.1}% (mid-word {:.1}% of {}, after a word {:.1}% of {}), wrong at {:.1} of 100 keystrokes, whole suggestion right {:.1}%, {:.2} words per suggestion ({:.1}% wrong)",
            per(self.shown, self.keystrokes),
            per(right, self.shown),
            per(self.right_at[0], self.shown_at[0]),
            self.shown_at[0],
            per(self.right_at[1], self.shown_at[1]),
            self.shown_at[1],
            per(self.shown - right, self.keystrokes),
            per(self.whole_right, self.shown),
            if self.shown > 0 { self.words_shown as f64 / self.shown as f64 } else { 0.0 },
            per(self.words_wrong, self.words_shown),
        );
        let shown: usize = self.with_alts.iter().sum();
        if shown > 0 && (self.with_alts[1..].iter().any(|&n| n > 0) || self.demands > 0) {
            println!(
                "{label} alternatives: continuations with 0/1/2/3: {:?} ({:.1}% with any), suggestion wrong but alternative 1/2/3 right: {:?} ({} in all), taken {} ({} chars), on demand {} ({} with any) p50 {:.0} ms p90 {:.0} ms",
                self.with_alts,
                100.0 * (shown - self.with_alts[0]) as f64 / shown as f64,
                self.alt_right,
                self.alt_right.iter().sum::<usize>(),
                self.alt_accepts,
                self.alt_accepted_chars,
                self.demands,
                self.demands_found,
                pct(&self.demand_ms, 0.5),
                pct(&self.demand_ms, 0.9),
            );
        }
    }
}

/// `--n-ctx N`, or the app's context size.
fn n_ctx_arg() -> u32 {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == "--n-ctx")
        .and_then(|i| args.get(i + 1))
        .and_then(|s| s.parse().ok())
        .unwrap_or(EngineConfig::default().n_ctx)
}

fn has_flag(name: &str) -> bool {
    std::env::args().any(|a| a == name)
}

fn arg_value(name: &str) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
}

/// The engine configuration for the modes that drive the engine directly.
fn engine_config(model: &str) -> EngineConfig {
    let d = EngineConfig::default();
    EngineConfig {
        model_path: model.to_string(),
        n_ctx: n_ctx_arg(),
        n_gpu_layers: if std::env::args().any(|a| a == "--cpu") { 0 } else { d.n_gpu_layers },
        kv_type: arg_value("--kv").unwrap_or(d.kv_type),
        flash_attn: arg_value("--fa").map(|v| v == "on"),
        slots: arg_value("--slots").and_then(|v| v.parse().ok()).unwrap_or(d.slots),
        kv_cells: arg_value("--kv-cells").and_then(|v| v.parse().ok()).unwrap_or(d.kv_cells),
        saved_bytes: arg_value("--saved-mb").and_then(|v| v.parse::<usize>().ok()).map_or(d.saved_bytes, |mb| mb << 20),
        ..d
    }
}

/// The core's configuration for `model`, with the engine flags above.
fn core_config(model: &str, settings: Settings) -> CoreConfig {
    let e = engine_config(model);
    CoreConfig {
        model_path: model.to_string(),
        settings,
        backend: arg_value("--backend").unwrap_or_else(|| "local".into()),
        backend_url: arg_value("--url").unwrap_or_default(),
        backend_model: arg_value("--remote-model").unwrap_or_default(),
        // --cpu: no Metal offload (CI runners may have no usable GPU).
        n_gpu_layers: e.n_gpu_layers,
        n_ctx: e.n_ctx,
        kv_type: e.kv_type,
        flash_attn: e.flash_attn,
        slots: e.slots,
        kv_cells: e.kv_cells,
        saved_mb: e.saved_bytes >> 20,
        ..CoreConfig::default()
    }
}

/// This process's resident size, physical footprint and peak footprint in bytes. The
/// footprint is what Activity Monitor shows as Memory: dirty memory, Metal buffers
/// included, but not the clean file-backed pages of the memory-mapped model, which the
/// resident size does count.
#[cfg(target_os = "macos")]
fn memory() -> (u64, u64, u64) {
    extern "C" {
        fn proc_pid_rusage(pid: i32, flavor: i32, buffer: *mut u64) -> i32;
    }
    // struct rusage_info_v4 (RUSAGE_INFO_V4 = 4) as 64-bit words after the 16-byte UUID:
    // ri_resident_size is word 8, ri_phys_footprint 9, ri_lifetime_max_phys_footprint 30.
    let mut words = [0u64; 64];
    // SAFETY: the buffer is larger than rusage_info_v4 (37 words).
    let ok = unsafe { proc_pid_rusage(std::process::id() as i32, 4, words.as_mut_ptr()) } == 0;
    if ok {
        (words[8], words[9], words[30])
    } else {
        (0, 0, 0)
    }
}

#[cfg(not(target_os = "macos"))]
fn memory() -> (u64, u64, u64) {
    (0, 0, 0)
}

fn mb(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

struct Replayer {
    core: Core,
    rx: mpsc::Receiver<Event>,
    rev: u64,
    verbose: bool,
    think: Duration,
    spell: Option<Spelling>,
    /// --oracle: take an alternative whose next word is right.
    oracle: bool,
    /// --on-demand: ask for alternatives when the suggestion is wrong and came with none.
    on_demand: bool,
    /// --confidence-log FILE: one JSON line per keystroke showing a model suggestion.
    confidence_log: Option<std::fs::File>,
}

/// Spell checker verdicts precomputed by tools/spell-map (the app's own Speller).
#[derive(serde::Deserialize, Default)]
struct SpellMap {
    fragments: std::collections::HashMap<String, String>,
    corrections: std::collections::HashMap<String, String>,
}

/// Where the snapshots' spell fields come from.
enum Spelling {
    /// --spell FILE
    Map(SpellMap),
    /// --speller PROGRAM
    Live(std::sync::Arc<LiveSpeller>),
}

impl Spelling {
    fn annotate(&self, s: &mut Snapshot) {
        match self {
            Spelling::Map(m) => m.annotate(s),
            Spelling::Live(l) => {
                let text = serde_json::to_string(&s.text_before).expect("json string");
                if let Ok(fields) = serde_json::from_str::<[String; 3]>(&l.ask(&format!("= {text}"))) {
                    [s.spell_fragment, s.spell_word, s.spell_correction] = fields;
                }
            }
        }
    }
}

/// `spell-map --serve`: the app's Speller in a process of its own, one line per question.
struct LiveSpeller(std::sync::Mutex<(std::process::ChildStdin, std::io::BufReader<std::process::ChildStdout>)>);

impl LiveSpeller {
    fn start(program: &str) -> Self {
        use std::process::{Command, Stdio};
        let mut child = Command::new(program).arg("--serve").stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().expect("start --speller");
        // It exits when its input closes, with this process.
        LiveSpeller(std::sync::Mutex::new((child.stdin.take().unwrap(), std::io::BufReader::new(child.stdout.take().unwrap()))))
    }

    fn ask(&self, line: &str) -> String {
        use std::io::{BufRead, Write};
        let mut io = self.0.lock().unwrap();
        writeln!(io.0, "{line}").and_then(|_| io.0.flush()).expect("ask --speller");
        let mut answer = String::new();
        io.1.read_line(&mut answer).expect("--speller answer");
        answer
    }
}

impl SpellMap {
    /// Fills the snapshot's spell fields the way Speller.annotate does.
    fn annotate(&self, s: &mut Snapshot) {
        let text = s.text_before.as_str();
        let frag_start = text.char_indices().rev().take_while(|(_, c)| words::is_word_char(*c)).last().map_or(text.len(), |(i, _)| i);
        let fragment = &text[frag_start..];
        if fragment.chars().count() >= 3 && fragment.chars().all(words::is_letter) {
            s.spell_fragment = self.fragments.get(fragment).cloned().unwrap_or_default();
        } else if fragment.is_empty() && text.ends_with(' ') {
            let trimmed = text.trim_end_matches(' ');
            let w_start = trimmed.char_indices().rev().take_while(|(_, c)| words::is_word_char(*c)).last().map_or(trimmed.len(), |(i, _)| i);
            let word = &trimmed[w_start..];
            if text.len() - trimmed.len() <= 2 && word.chars().count() >= 2 && word.chars().all(words::is_letter) {
                if let Some(fix) = self.corrections.get(word) {
                    s.spell_word = word.to_string();
                    s.spell_correction = fix.clone();
                }
            }
        }
    }
}

impl Replayer {
    fn new(model: &str, settings: Settings, verbose: bool) -> Self {
        let (tx, rx) = mpsc::channel::<Event>();
        let arg = arg_value;
        let core = Core::new(
            core_config(model, settings),
            Box::new(move |ev: &Event| {
                let _ = tx.send(ev.clone());
            }),
        );
        loop {
            match rx.recv_timeout(Duration::from_secs(60)).expect("engine status") {
                Event::Status { state: "ready", detail } => {
                    eprintln!("engine ready ({detail})");
                    break;
                }
                Event::Status { state: "error", detail } => panic!("engine error: {detail}"),
                _ => {}
            }
        }
        let mut spell = arg("--spell").map(|p| Spelling::Map(serde_json::from_str(&std::fs::read_to_string(p).expect("read spell map")).expect("spell map json")));
        if let Some(program) = arg("--speller") {
            let live = std::sync::Arc::new(LiveSpeller::start(&program));
            let ask = live.clone();
            // --snapshot-spelling: only the snapshot's own verdicts, as before D61.
            if !has_flag("--snapshot-spelling") {
                core.set_speller(Box::new(move |w| serde_json::from_str(&ask.ask(&format!("? {w}"))).ok()));
            }
            spell = Some(Spelling::Live(live));
        }
        let confidence_log = arg("--confidence-log").map(|p| std::fs::File::create(p).expect("create confidence log"));
        Self { core, rx, rev: 0, verbose, think: Duration::ZERO, spell, oracle: has_flag("--oracle"), on_demand: has_flag("--on-demand"), confidence_log }
    }

    /// Types `text[prime..prime+max]` after `text[..prime]` in field `field_key`.
    fn replay(&mut self, base: &Snapshot, text: &str, prime: usize, max: usize) -> Stats {
        let chars: Vec<char> = text.chars().collect();
        let prime = prime.min(chars.len());
        let end = (prime + max).min(chars.len());
        let mut typed: String = chars[..prime].iter().collect();
        let spell = self.spell.take();
        let snap = |rev: u64, before: &str| {
            let mut s = Snapshot { revision: rev, text_before: before.to_string(), ..base.clone() };
            if let Some(m) = &spell {
                m.annotate(&mut s);
            }
            s
        };
        if prime > 0 {
            self.rev += 1;
            self.core.warm(snap(self.rev, &typed));
            std::thread::sleep(Duration::from_millis(800));
        }
        let mut st = Stats { chars: end - prime, ..Stats::default() };
        let mut i = prime;
        while i < end {
            self.rev += 1;
            let rev = self.rev;
            self.core.submit(snap(rev, &typed));
            let mut suggestion = String::new();
            // A detail other than a name is accepted whole: take it only if all of it is next.
            let mut whole = false;
            let mut alts: Vec<String> = Vec::new();
            let mut continuation = false;
            let mut first_p: Option<f32> = None;
            let mut greedy_p: Option<f32> = None;
            loop {
                match self.rx.recv_timeout(Duration::from_secs(5)) {
                    Ok(Event::Suggestion { revision, text, source, ms, prefilled, reason, replace, label, alternatives, confidence, greedy, .. }) if revision == rev => {
                        if source == "pending" {
                            continue;
                        }
                        let key = match reason.as_deref() {
                            Some("typo") => "policy:typo",
                            Some("lowConfidence") => "policy:lowConfidence",
                            Some("address") => "policy:address",
                            _ => source,
                        };
                        if source == "model" {
                            first_p = confidence;
                            greedy_p = greedy;
                        }
                        *st.sources.entry(key).or_default() += 1;
                        if let Some(from) = replace {
                            if self.verbose {
                                eprintln!("  FIX {from:?} -> {text:?} ({source}) after {:?}", typed.chars().rev().take(30).collect::<Vec<_>>().iter().rev().collect::<String>());
                            }
                            // An emoji or a correction: the simulated user, who types clean
                            // text, never takes one.
                            break;
                        }
                        if source == "model" {
                            if st.model_ms.is_empty() {
                                st.first_ms.push(ms.unwrap_or(0.0));
                            }
                            st.model_ms.push(ms.unwrap_or(0.0));
                            st.prefills.push(prefilled.unwrap_or(0) as f64);
                        }
                        whole = source == "details" && label.as_deref() != Some("name");
                        continuation = source != "details" && !text.is_empty();
                        if continuation {
                            st.with_alts[alternatives.len().min(3)] += 1;
                        }
                        alts = alternatives;
                        suggestion = text;
                        break;
                    }
                    Ok(_) => continue,
                    Err(_) => break,
                }
            }
            if !self.think.is_zero() {
                std::thread::sleep(self.think);
            }
            let upcoming: String = chars[i..end].iter().collect();
            let next = if whole { suggestion.as_str() } else { words::take_words(&suggestion, 1) };
            let right = !next.is_empty() && upcoming.starts_with(next);
            if !suggestion.is_empty() {
                st.shown += 1;
                let at = usize::from(!typed.chars().last().is_some_and(words::is_word_char));
                st.shown_at[at] += 1;
                st.right_at[at] += usize::from(right);
                let n = words::count_words(&suggestion);
                let ok = (1..=n).take_while(|&k| upcoming.starts_with(words::take_words(&suggestion, k))).count();
                st.words_shown += n;
                st.words_wrong += n - ok;
                st.whole_right += usize::from(ok == n);
                // "right" also counts a word that is only the start of the one coming ("to" for
                // "tomorrow"); "full" doesn't.
                let full = right && !(next.ends_with(words::is_word_char) && upcoming[next.len()..].starts_with(words::is_word_char));
                if let (Some(log), Some(p)) = (self.confidence_log.as_mut(), first_p) {
                    use std::io::Write;
                    let line = serde_json::json!({ "at": typed.len(), "p": p, "g": greedy_p, "full": full, "mid": at == 0, "right": right, "words": n, "ok": ok });
                    writeln!(log, "{line}").expect("write confidence log");
                }
            }
            if right {
                if let Some(insert) = self.core.accept(AcceptMode::NextWord).map(|a| a.insert) {
                    if self.verbose {
                        eprintln!("  TAB {:?}  (showing {:?})", insert, suggestion);
                    }
                    st.accepts += 1;
                    st.accepted_chars += insert.chars().count();
                    st.keystrokes += 1;
                    typed.push_str(&insert);
                    i += insert.chars().count();
                    continue;
                }
            }
            if continuation && alts.is_empty() && self.on_demand {
                // The on-demand key: answered at once or after a wider search.
                let t = Instant::now();
                self.core.request_alternatives(snap(rev, &typed));
                st.demands += 1;
                loop {
                    match self.rx.recv_timeout(Duration::from_secs(5)) {
                        Ok(Event::Suggestion { revision, source: "alternatives", alternatives, .. }) if revision == rev => {
                            st.demand_ms.push(t.elapsed().as_secs_f64() * 1000.0);
                            st.demands_found += usize::from(!alternatives.is_empty());
                            alts = alternatives;
                            break;
                        }
                        Ok(_) => continue,
                        Err(_) => break,
                    }
                }
            }
            if let Some(k) = alts.iter().position(|a| {
                let w = words::take_words(a, 1);
                !w.is_empty() && upcoming.starts_with(w)
            }) {
                st.alt_right[k.min(2)] += 1;
                if self.oracle {
                    if let Some(insert) = self.core.accept_alternative(k).map(|a| a.insert) {
                        if self.verbose {
                            eprintln!("  OPTION+{} {:?}  (showing {:?}, alternatives {:?})", k + 1, insert, suggestion, alts);
                        }
                        st.alt_accepts += 1;
                        st.alt_accepted_chars += insert.chars().count();
                        st.accepts += 1;
                        st.accepted_chars += insert.chars().count();
                        st.keystrokes += 1;
                        typed.push_str(&insert);
                        i += insert.chars().count();
                        continue;
                    }
                }
            }
            typed.push(chars[i]);
            i += 1;
            st.keystrokes += 1;
        }
        // Let a trailing prefetch finish so it doesn't bleed into the next document.
        std::thread::sleep(Duration::from_millis(150));
        while self.rx.try_recv().is_ok() {}
        self.spell = spell;
        st
    }
}

/// A line of eval/corpus-typos.jsonl.
#[derive(serde::Deserialize)]
struct Typo {
    id: String,
    header: String,
    before: String,
    typed: String,
    intended: String,
}

/// What came of the typing mistakes of one kind.
#[derive(Default)]
struct TypoStats {
    words: usize,
    /// Keystrokes inside the word from the slip on, and what showed there: a suggestion adding
    /// letters to the misspelling, the right fix, a wrong one.
    keys: usize,
    extended: usize,
    fixed: usize,
    misfixed: usize,
    /// Words whose right fix showed before the word was over.
    early: usize,
    /// After the space: the right fix, a wrong one.
    end_fixed: usize,
    end_misfixed: usize,
    ms: Vec<f64>,
}

/// `--typos` (D61).
fn typo_eval(r: &mut Replayer, typos: &[Typo]) {
    let mut by_kind: BTreeMap<String, TypoStats> = BTreeMap::new();
    let spell = r.spell.take();
    for (i, t) in typos.iter().enumerate() {
        let st = by_kind.entry(t.id.split('-').next().unwrap_or("").to_string()).or_default();
        let n = t.typed.chars().count();
        // The first letter that isn't the intended word's.
        // A word typed right counts from its second letter: any fix is a wrong one there.
        let slip = if t.typed == t.intended { 2 } else { t.typed.chars().zip(t.intended.chars()).take_while(|(a, b)| a == b).count() + 1 };
        let mut early = false;
        let mut trace = Vec::new();
        st.words += 1;
        // From the last keystroke before the slip, whose suggestion may be the word meant.
        for k in (slip - 1).max(1)..=n + 1 {
            let mut text = t.before.clone();
            text.extend(t.typed.chars().take(k));
            text.extend((k > n).then_some(' '));
            r.rev += 1;
            let mut s = Snapshot {
                revision: r.rev,
                field_key: 3000 + i as u64,
                bundle_id: app_of(&t.header),
                app_name: app_of(&t.header),
                role: "AXTextArea".into(),
                text_before: text,
                ..Snapshot::default()
            };
            if let Some(m) = &spell {
                m.annotate(&mut s);
            }
            let start = Instant::now();
            r.core.submit(s);
            let (mut shown, mut fix) = (String::new(), None);
            while let Ok(ev) = r.rx.recv_timeout(Duration::from_secs(5)) {
                match ev {
                    Event::Suggestion { revision, text, source, replace, .. } if revision == r.rev && source != "pending" => {
                        if replace.is_some() { fix = Some(text) } else { shown = text }
                        break;
                    }
                    _ => {}
                }
            }
            if k < slip {
                continue;
            }
            let right = fix.as_deref().map(|f| f.trim() == t.intended && t.typed != t.intended);
            trace.push(fix.as_ref().map_or(format!("{shown:?}"), |f| format!("->{f}")));
            if k > n {
                st.end_fixed += usize::from(right == Some(true));
                st.end_misfixed += usize::from(right == Some(false));
                st.ms.push(start.elapsed().as_secs_f64() * 1000.0);
            } else {
                st.keys += 1;
                st.extended += usize::from(shown.starts_with(words::is_letter));
                st.fixed += usize::from(right == Some(true));
                st.misfixed += usize::from(right == Some(false));
                early |= right == Some(true);
            }
        }
        st.early += usize::from(early);
        if r.verbose {
            println!("{} {} ({}) to {}: {}", t.id, t.typed, t.intended, r.rev, trace.join(" | "));
        }
    }
    let pc = |a: usize, b: usize| 100.0 * a as f64 / b.max(1) as f64;
    for (kind, s) in &by_kind {
        println!(
            "typos {kind}: {} words; in the word after the slip ({} keystrokes): misspelling continued {:.1}%, right fix {:.1}%, wrong fix {:.1}%; fixed before its end {:.1}%; after the space: right fix {:.1}%, wrong fix {:.1}%, p50 {:.0} ms p90 {:.0} ms",
            s.words, s.keys, pc(s.extended, s.keys), pc(s.fixed, s.keys), pc(s.misfixed, s.keys), pc(s.early, s.words), pc(s.end_fixed, s.words), pc(s.end_misfixed, s.words), pct(&s.ms, 0.5), pct(&s.ms, 0.9),
        );
    }
    r.spell = spell;
}

/// Types each document through two engines, one reusing its cache (prefix reuse, rollback,
/// snapshots) and one reset before every request, and compares their suggestions. Greedy
/// decoding makes them equal unless a rollback is wrong; batched and single-token decodes
/// can still differ in the last bits of a logit, so a dense model's mismatch rate is the
/// baseline to compare against.
fn check_cache(model: &str, docs: &[Doc], max_docs: usize, max_chars: usize, long: bool, fresh_batch: Option<u32>, fields: usize) {
    let long = long || fields > 1;
    // Earlier writing and screen text for --long: the last documents of the corpus (a
    // different stretch of them per document with --fields).
    let all: Vec<&str> = docs.iter().rev().map(|d| d.text.as_str()).collect();
    let joined = all.join("\n\n");
    let lead_for = |di: usize| -> String {
        if !long {
            return String::new();
        }
        let skip = if fields > 1 { di * 997 } else { 0 };
        joined.chars().cycle().skip(skip).take(1400).collect::<String>() + "\n\n"
    };
    let lead = lead_for(0);
    // The keystroke sequence: (document index, text before the caret).
    let mut requests: Vec<(usize, String)> = Vec::new();
    for (di, d) in docs.iter().enumerate().take(max_docs) {
        let lead = lead_for(di);
        let chars: Vec<char> = d.text.chars().take(max_chars).collect();
        let mut typed = lead.clone();
        let (mut i, mut step) = (0, 0);
        while i < chars.len() {
            step += 1;
            // Every 9th keystroke deletes up to 3 characters first (exercises rewinding).
            if step % 9 == 0 && typed.chars().count() > lead.chars().count() + 3 {
                for _ in 0..3 {
                    typed.pop();
                }
                i -= 3;
            } else {
                typed.push(chars[i]);
                i += 1;
            }
            if typed.trim().chars().count() >= 2 {
                requests.push((di, typed.clone()));
            }
        }
    }
    if fields > 1 {
        // Round robin over `fields` documents at a time, 15 requests from each in turn.
        let mut queues: Vec<std::collections::VecDeque<(usize, String)>> = Vec::new();
        for r in requests.drain(..) {
            if queues.last().is_none_or(|q| q[0].0 != r.0) {
                queues.push(Default::default());
            }
            queues.last_mut().unwrap().push_back(r);
        }
        for group in queues.chunks_mut(fields) {
            while group.iter().any(|q| !q.is_empty()) {
                for q in group.iter_mut() {
                    for _ in 0..15 {
                        if let Some(r) = q.pop_front() {
                            requests.push(r);
                        }
                    }
                }
            }
        }
    }
    let prompts: Vec<_> = requests
        .iter()
        .map(|(di, typed)| {
            let app = app_of(&docs[*di].header);
            let lead = lead_for(*di);
            context::build(
                &ContextInput {
                    other_apps: "",
                    app_name: &app,
                    window_title: "",
                    url: "",
                    instructions: "",
                    writer: "",
                    screen_context: &lead,
                    examples: &[],
                    text_before: typed,
                },
                1600,
            )
        })
        .collect();
    let _ = lead;
    // One engine at a time (a new one waits for the previous to be freed): the passes run in turn.
    let cfg = engine_config(model);
    let opts = GenOptions::default();
    let never = || false;
    let run = |reset: bool, n_batch: u32| {
        let mut e = Engine::load(&EngineConfig { n_batch, ..cfg.clone() }).expect("load model");
        if !reset {
            eprintln!("rollback: {:?}", e.rollback());
        }
        let mut background_ms = Vec::new();
        let out = prompts
            .iter()
            .map(|p| {
                if reset {
                    e.reset();
                } else if fields > 1 {
                    // The shell's warm-up: the prompt prefilled between requests first.
                    let t = Instant::now();
                    e.set_background(e.tokenize(&p.prefix));
                    for _ in 0..200 {
                        if !matches!(e.background_step(40.0, &never), foretype_core::engine::Background::Working(_)) {
                            break;
                        }
                    }
                    background_ms.push(t.elapsed().as_secs_f64() * 1000.0);
                }
                match e.complete(p, &opts, &never) {
                    Ok(c) => c,
                    Err(GenError::Cancelled) => unreachable!(),
                    Err(err) => panic!("complete: {err:?}"),
                }
            })
            .collect::<Vec<_>>();
        if !reset {
            eprintln!("snapshots held: {:.1} MB; cache {:?}", e.snapshot_bytes() as f64 / 1e6, e.stats());
            if fields > 1 {
                eprintln!("background prefill per request: p50 {:.1} ms, max {:.0} ms", pct(&background_ms, 0.5), pct(&background_ms, 1.0));
            }
        }
        out
    };
    let reuse = run(false, cfg.n_batch);
    let fresh = run(true, cfg.n_batch);
    if let Some(nb) = fresh_batch {
        let small = run(true, nb);
        let same = |a: &[foretype_core::engine::Completion], b: &[foretype_core::engine::Completion]| {
            100.0 * a.iter().zip(b).filter(|(x, y)| x.text == y.text).count() as f64 / a.len().max(1) as f64
        };
        println!(
            "fresh, batch {nb} vs batch {}: identical {:.1}%; reuse vs fresh batch {nb}: {:.1}%",
            cfg.n_batch,
            same(&fresh, &small),
            same(&reuse, &small)
        );
    }
    let mut same = 0;
    for (k, (a, b)) in reuse.iter().zip(&fresh).enumerate() {
        if a.text == b.text {
            same += 1;
        } else if std::env::args().any(|x| x == "-v") {
            let t = &requests[k].1;
            let tail: String = t.chars().rev().take(30).collect::<Vec<_>>().into_iter().rev().collect();
            eprintln!("  {}: ...{tail:?} | reuse {:?} | fresh {:?}", docs[requests[k].0].id, a.text, b.text);
        }
    }
    let prefilled: Vec<f64> = reuse.iter().map(|c| c.prefilled_tokens as f64).collect();
    let prompt_tokens: Vec<f64> = reuse.iter().map(|c| c.prompt_tokens as f64).collect();
    eprintln!("prompt tokens p50 {:.0}, max {:.0}", pct(&prompt_tokens, 0.5), pct(&prompt_tokens, 1.0));
    let ms_reuse: Vec<f64> = reuse.iter().map(|c| c.total_ms).collect();
    let ms_fresh: Vec<f64> = fresh.iter().map(|c| c.total_ms).collect();
    println!(
        "check-cache: {} requests, identical {same} ({:.1}%), prefilled p50 {:.0} p90 {:.0} tokens, reuse p50 {:.0} p90 {:.0} ms, fresh p50 {:.0} ms",
        reuse.len(),
        100.0 * same as f64 / reuse.len().max(1) as f64,
        pct(&prefilled, 0.5),
        pct(&prefilled, 0.9),
        pct(&ms_reuse, 0.5),
        pct(&ms_reuse, 0.9),
        pct(&ms_fresh, 0.5)
    );
}

fn mid_line_eval(model: &str, docs: &[Doc], typed: usize) {
    let mut e = Engine::load(&engine_config(model)).expect("load model");
    let opts = GenOptions { max_words: 3, ..GenOptions::default() };
    let never = || false;
    let (mut n, mut right, mut empty, mut ms) = (0usize, 0usize, 0usize, Vec::new());
    for d in docs {
        let app = app_of(&d.header);
        for line_start in std::iter::once(0).chain(d.text.match_indices('\n').map(|(i, _)| i + 1)) {
            let line_end = d.text[line_start..].find('\n').map_or(d.text.len(), |i| line_start + i);
            let line = &d.text[line_start..line_end];
            // Word starts with at least 3 words before them and 2 after on the line, every 5th.
            let starts: Vec<usize> = line.match_indices(' ').map(|(i, _)| i + 1).collect();
            for (k, &ws) in starts.iter().enumerate() {
                if k < 2 || k + 2 >= starts.len() || k % 5 != 0 {
                    continue;
                }
                let we = line[ws..].find(' ').map_or(line.len(), |i| ws + i);
                let word = &line[ws..we];
                if word.chars().count() <= typed || !word.chars().all(char::is_alphabetic) {
                    continue;
                }
                let typed_part: String = word.chars().take(typed).collect();
                let before = format!("{}{}", &d.text[..line_start + ws], typed_part);
                let mut prompt = context::build(
                    &ContextInput {
                        other_apps: "",
                        app_name: &app,
                        window_title: "",
                        url: "",
                        instructions: "",
                        writer: "",
                        screen_context: "",
                        examples: &[],
                        text_before: &before,
                    },
                    1600,
                );
                prompt.suffix = line[we..].chars().take(200).collect();
                let rest_of_word = &word[typed_part.len()..];
                let c = e.complete(&prompt, &opts, &never).expect("complete");
                n += 1;
                ms.push(c.total_ms);
                let first = c.text.split_whitespace().next().unwrap_or("").trim_matches(|ch: char| !ch.is_alphanumeric());
                if first == rest_of_word {
                    right += 1;
                }
                if c.text.trim().is_empty() {
                    empty += 1;
                }
                if std::env::args().any(|a| a == "-v") {
                    eprintln!("  {typed_part}|{rest_of_word} -> {:?}", c.text);
                }
            }
        }
    }
    let pct = |x: usize| 100.0 * x as f64 / n.max(1) as f64;
    println!(
        "mid-line-eval: {n} positions, {typed} letter(s) typed: word right {:.1}%, empty {:.1}%, p50 {:.0} ms",
        pct(right),
        pct(empty),
        crate::pct(&ms, 0.5)
    );
}

/// How many tokens the model's vocabulary spends on the corpus text: scripts it encodes
/// poorly (Devanagari in a mostly-Latin BPE) cost more decode steps per word.
fn token_cost(model: &str, docs: &[Doc]) {
    let e = Engine::load(&engine_config(model)).expect("load model");
    let bos = e.tokenize("").len();
    let (mut chars, mut words, mut tokens) = (0usize, 0usize, 0usize);
    for d in docs {
        chars += d.text.chars().count();
        words += words::count_words(&d.text);
        tokens += e.tokenize(&d.text).len() - bos;
    }
    println!(
        "token-cost: {} docs, {chars} chars, {words} words, {tokens} tokens: {:.2} chars/token, {:.2} tokens/word",
        docs.len(),
        chars as f64 / tokens.max(1) as f64,
        tokens as f64 / words.max(1) as f64
    );
    // The other-apps section's budget is counted with `others::estimate_tokens` before the
    // tokenizer is at hand: how far off is it on each document's other window?
    let (mut est, mut real, mut worst) = (0usize, 0usize, 0f64);
    for d in docs.iter().filter(|d| !d.context.is_empty()) {
        let mut o = OtherApps::default();
        o.set_passages(&[passage_of(d, true, 0.0)], unix_now());
        let section = o.select(&Query::new("", "", ""), 2048).to_string();
        let (e_n, r_n) = (others::estimate_tokens(&section), e.tokenize(&section).len() - bos);
        if std::env::args().any(|a| a == "-v") {
            eprintln!("  {}: estimated {e_n}, tokenizer {r_n}", d.id);
        }
        est += e_n;
        real += r_n;
        worst = worst.max(r_n as f64 / e_n.max(1) as f64);
    }
    if real > 0 {
        println!("other-apps sections: estimated {est} tokens, tokenizer {real} ({:.2} of the estimate, worst {worst:.2})", real as f64 / est.max(1) as f64);
    }
}

/// What a long screen section costs: the first suggestion with the whole prompt to prefill,
/// the keystrokes after it, and memory, at one context size (`--n-ctx`).
fn ctx_bench(model: &str, docs: &[Doc], fill: f64, type_chars: usize) {
    let (rss0, foot0, _) = memory();
    let cfg = engine_config(model);
    let mut e = Engine::load(&cfg).expect("load model");
    let (rss_load, foot_load, _) = memory();
    let target = ((cfg.n_ctx as f64 * fill) as usize).min(cfg.n_ctx as usize - 64 - type_chars - 8);
    // Other text to fill the window with: every document's context and text, repeated.
    let pool: String = docs.iter().map(|d| format!("{}\n{}\n", d.context, d.text)).collect::<Vec<_>>().join("\n");
    let opts = GenOptions::default();
    let never = || false;
    let (mut prompt_tokens, mut first, mut prefill, mut tok_s, mut keys, mut decode) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    // The first suggestion's generation phase: its time, its length, and how many the
    // generation deadline cut.
    let (mut gen, mut first_words, mut cut) = (Vec::new(), Vec::new(), 0usize);
    for (k, d) in docs.iter().enumerate() {
        let app = app_of(&d.header);
        let chars: Vec<char> = d.text.chars().collect();
        let start = 40.min(chars.len());
        let prompt_for = |filler: &str, typed: &str| {
            let mut p = context::build(
                &ContextInput {
                    other_apps: "",
                    app_name: &app,
                    window_title: "",
                    url: "",
                    instructions: "",
                    writer: "",
                    screen_context: "",
                    examples: &[],
                    text_before: typed,
                },
                1600,
            );
            // The header's screen section without its 1,500-character cap.
            let screen: Vec<&str> = [filler, d.context.as_str(), d.screen.as_str()]
                .iter()
                .flat_map(|t| t.lines())
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('['))
                .collect();
            p.prefix = format!("[Text visible on screen]\n{}\n[End of screen text]\n\n{}", screen.join("\n"), p.prefix);
            p
        };
        // Filler length for `target` tokens, from a different place in the pool per document.
        let rotated: String = pool.chars().cycle().skip(k * 997).take(cfg.n_ctx as usize * 8).collect();
        let typed0: String = chars[..start].iter().collect();
        let count = |n: usize| {
            let filler: String = rotated.chars().take(n).collect();
            e.tokenize(&prompt_for(&filler, &typed0).prefix).len()
        };
        let base = count(0);
        let want = target.saturating_sub(base);
        let mut n = want * 4;
        for _ in 0..8 {
            let t = count(n).saturating_sub(base);
            if t <= want && t + 24 >= want {
                break;
            }
            n = (n as f64 * want as f64 / t.max(1) as f64 * 0.995) as usize;
        }
        let filler: String = rotated.chars().take(n).collect();
        e.reset();
        let c = e.complete(&prompt_for(&filler, &typed0), &opts, &never).expect("complete");
        prompt_tokens.push(c.prompt_tokens as f64);
        first.push(c.total_ms);
        prefill.push(c.prefill_ms);
        tok_s.push(c.prefilled_tokens as f64 / (c.prefill_ms / 1000.0).max(1e-6));
        if c.generated_tokens > 0 {
            decode.push((c.total_ms - c.prefill_ms) / c.generated_tokens as f64);
        }
        gen.push(c.total_ms - c.prefill_ms);
        first_words.push(words::count_words(&c.text) as f64);
        cut += usize::from(c.stop == "deadline");
        for i in start..(start + type_chars).min(chars.len()) {
            let typed: String = chars[..=i].iter().collect();
            let c = e.complete(&prompt_for(&filler, &typed), &opts, &never).expect("complete");
            keys.push(c.total_ms);
        }
    }
    let (rss_end, foot_end, peak) = memory();
    println!(
        "ctx-bench n_ctx {}: {} docs, prompt p50 {:.0} tokens, first suggestion p50 {:.0} ms p90 {:.0} ms, prefill p50 {:.0} ms p90 {:.0} ms ({:.0} tok/s), generation p50 {:.0} ms p90 {:.0} ms, {:.1} words p50, {} cut by the deadline, keystrokes p50 {:.0} ms p90 {:.0} ms, decode {:.1} ms/token",
        cfg.n_ctx,
        docs.len(),
        pct(&prompt_tokens, 0.5),
        pct(&first, 0.5),
        pct(&first, 0.9),
        pct(&prefill, 0.5),
        pct(&prefill, 0.9),
        pct(&tok_s, 0.5),
        pct(&gen, 0.5),
        pct(&gen, 0.9),
        pct(&first_words, 0.5),
        cut,
        pct(&keys, 0.5),
        pct(&keys, 0.9),
        pct(&decode, 0.5)
    );
    println!(
        "memory n_ctx {}: before load resident {:.0} MB footprint {:.0} MB; loaded resident {:.0} MB footprint {:.0} MB; end resident {:.0} MB footprint {:.0} MB; peak footprint {:.0} MB",
        cfg.n_ctx,
        mb(rss0),
        mb(foot0),
        mb(rss_load),
        mb(foot_load),
        mb(rss_end),
        mb(foot_end),
        mb(peak)
    );
}

/// One keystroke at a fixed pace: submits `typed`, waits for the answer, then until `key_ms`
/// have passed since the key. Returns (milliseconds to the answer, its source).
fn key_at_pace(r: &mut Replayer, base: &Snapshot, typed: &str, key_ms: u64) -> (f64, &'static str) {
    r.rev += 1;
    let rev = r.rev;
    let t = Instant::now();
    r.core.submit(Snapshot { revision: rev, text_before: typed.to_string(), ..base.clone() });
    let mut answer = (0.0, "none");
    while let Ok(ev) = r.rx.recv_timeout(Duration::from_secs(20)) {
        if let Event::Suggestion { revision, source, .. } = ev {
            if revision == rev && source != "pending" {
                answer = (t.elapsed().as_secs_f64() * 1000.0, source);
                break;
            }
        }
    }
    let pace = Duration::from_millis(key_ms);
    if t.elapsed() < pace {
        std::thread::sleep(pace - t.elapsed());
    }
    answer
}

/// `--switch-bench` (D47): typing across a change of the other-apps section.
fn switch_bench(r: &mut Replayer, docs: &[Doc], key_ms: u64, before_chars: usize, after_chars: usize) {
    let filler: String = docs.iter().map(|d| format!("{}\n\n{}", d.context, d.text)).collect::<Vec<_>>().join("\n\n");
    let (mut before, mut first, mut during, mut after, mut ready, mut old, mut held) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut not_ready = 0;
    for (i, d) in docs.iter().enumerate() {
        if d.context.is_empty() {
            continue;
        }
        let app = app_of(&d.header);
        let base = Snapshot {
            field_key: 7000 + i as u64,
            bundle_id: app.clone(),
            app_name: app,
            role: "AXTextArea".into(),
            screen_context: d.screen.clone(),
            ..Snapshot::default()
        };
        r.core.set_context(vec![passage_of(d, true, 0.0)]);
        // Focus: the shell warms the field; the user starts typing a second later.
        r.rev += 1;
        r.core.warm(Snapshot { revision: r.rev, ..base.clone() });
        std::thread::sleep(Duration::from_millis(1000));
        let chars: Vec<char> = d.text.chars().collect();
        let mut typed = String::new();
        let mut k = 0;
        while k < before_chars.min(chars.len()) {
            typed.push(chars[k]);
            k += 1;
            let (ms, src) = key_at_pace(r, &base, &typed, key_ms);
            if src == "model" {
                before.push(ms);
            }
        }
        // The change: a long window opens beside the document, as when the user switches to
        // another app and back; the shell sends the pool and warms the field.
        let start: usize = (i * 2003) % filler.len().max(1);
        let long: String = filler.chars().cycle().skip(start).take(16_000).collect();
        let window = Passage {
            app: "Notes".into(),
            bundle_id: "corpus.notes".into(),
            window_title: format!("Background notes {i}"),
            text: long,
            captured_at: unix_now(),
            visible: true,
            ..Passage::default()
        };
        let (ready0, old0) = (r.core.cache_stats().ready, r.core.served_old());
        r.core.set_context(vec![passage_of(d, true, 0.0), window]);
        r.rev += 1;
        r.core.warm(Snapshot { revision: r.rev, text_before: typed.clone(), ..base.clone() });
        let mut first_seen = false;
        while k < (before_chars + after_chars).min(chars.len()) {
            typed.push(chars[k]);
            k += 1;
            let was = r.core.served_old();
            let (ms, src) = key_at_pace(r, &base, &typed, key_ms);
            if src != "model" {
                continue;
            }
            if !first_seen {
                first.push(ms);
                first_seen = true;
            } else if r.core.served_old() > was || r.core.cache_stats().ready == ready0 {
                during.push(ms);
            } else {
                after.push(ms);
            }
        }
        // Typing ended first: wait for the new header.
        let t = Instant::now();
        while r.core.cache_stats().ready == ready0 && t.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let st = r.core.cache_stats();
        if st.ready == ready0 {
            not_ready += 1;
        } else {
            ready.push(st.last_ready_ms);
        }
        old.push((r.core.served_old() - old0) as f64);
        held.push(st.slots.iter().copied().max().unwrap_or(0) as f64);
        if r.verbose {
            eprintln!("{}: ready {:.0} ms, {} served old, cache {:?}", d.id, st.last_ready_ms, r.core.served_old() - old0, st);
        }
        std::thread::sleep(Duration::from_millis(200));
        while r.rx.try_recv().is_ok() {}
    }
    let (_, _, peak) = memory();
    println!(
        "switch-bench: {} docs, a key every {key_ms} ms, prompt after the change p50 {:.0} tokens; keystrokes before p50 {:.0} p90 {:.0} ms; first after the change p50 {:.0} p90 {:.0} max {:.0} ms; while the new header prefills p50 {:.0} p90 {:.0} ms ({} keys); after p50 {:.0} p90 {:.0} ms; served with the old header p50 {:.0} per change; new header ready p50 {:.0} p90 {:.0} max {:.0} ms ({} never); peak footprint {:.0} MB",
        old.len(),
        pct(&held, 0.5),
        pct(&before, 0.5),
        pct(&before, 0.9),
        pct(&first, 0.5),
        pct(&first, 0.9),
        pct(&first, 1.0),
        pct(&during, 0.5),
        pct(&during, 0.9),
        during.len(),
        pct(&after, 0.5),
        pct(&after, 0.9),
        pct(&old, 0.5),
        pct(&ready, 0.5),
        pct(&ready, 0.9),
        pct(&ready, 1.0),
        not_ready,
        mb(peak)
    );
}

/// `--chunk-bench` (D47): ready time against step length for background prefill.
fn chunk_bench(model: &str, docs: &[Doc], fill: f64) {
    let cfg = engine_config(model);
    let mut e = Engine::load(&cfg).expect("load model");
    let pool: String = docs.iter().map(|d| format!("{}\n{}\n", d.context, d.text)).collect::<Vec<_>>().join("\n");
    let never = || false;
    for max_ms in [10.0, 20.0, 40.0, 80.0, 160.0, 640.0] {
        let (mut ready, mut steps, mut longest, mut all) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for (k, d) in docs.iter().enumerate().take(8) {
            let start = (k * 997) % pool.len().max(1);
            let filler: String = pool.chars().cycle().skip(start).take(cfg.n_ctx as usize * 6).collect();
            let mut tokens = e.tokenize(&format!("[Text visible on screen]\n{filler}\n[End of screen text]\n\n[Written in Mail]\n\n{}", d.text));
            tokens.truncate((cfg.n_ctx as f64 * fill) as usize);
            e.reset();
            // Something in the serving slot first, as in the app.
            let _ = e.warm("[Written in Mail]\n\nHello", &never);
            let t = Instant::now();
            e.set_background(tokens);
            let mut n = 0;
            let mut worst: f64 = 0.0;
            loop {
                let ts = Instant::now();
                let st = e.background_step(max_ms, &never);
                let ms = ts.elapsed().as_secs_f64() * 1000.0;
                if !matches!(st, foretype_core::engine::Background::Working(_)) {
                    break;
                }
                n += 1;
                worst = worst.max(ms);
                all.push(ms);
            }
            ready.push(t.elapsed().as_secs_f64() * 1000.0);
            steps.push(n as f64);
            longest.push(worst);
        }
        println!(
            "chunk-bench n_ctx {} fill {fill}: step {max_ms:.0} ms: ready p50 {:.0} ms, {:.0} steps, a step p50 {:.0} p90 {:.0} max {:.0} ms",
            cfg.n_ctx,
            pct(&ready, 0.5),
            pct(&steps, 0.5),
            pct(&all, 0.5),
            pct(&all, 0.9),
            pct(&longest, 1.0)
        );
    }
}

/// A core like the app's and its events; its worker starts loading the model at once.
fn new_core(model: &str, n_ctx: u32) -> (Core, mpsc::Receiver<Event>) {
    let (tx, rx) = mpsc::channel::<Event>();
    let core = Core::new(
        CoreConfig { n_ctx, ..core_config(model, Settings::default()) },
        Box::new(move |ev: &Event| {
            let _ = tx.send(ev.clone());
        }),
    );
    (core, rx)
}

/// Milliseconds until `ready`, or the error status.
fn wait_ready(rx: &mpsc::Receiver<Event>, since: Instant) -> Result<f64, String> {
    loop {
        match rx.recv_timeout(Duration::from_secs(60)) {
            Ok(Event::Status { state: "ready", .. }) => return Ok(since.elapsed().as_secs_f64() * 1000.0),
            Ok(Event::Status { state: "error", detail }) => return Err(detail),
            Ok(_) => continue,
            Err(_) => return Err("no status in 60 s".into()),
        }
    }
}

/// Submits one snapshot and waits for the model's answer: Ok(text) or the error.
fn ask(core: &Core, rx: &mpsc::Receiver<Event>, revision: u64) -> Result<String, String> {
    core.submit(Snapshot {
        revision,
        field_key: 1,
        bundle_id: "com.apple.mail".into(),
        app_name: "Mail".into(),
        role: "AXTextArea".into(),
        text_before: "Hi Sam,\n\nThanks for the update on the project. I will send you the".into(),
        ..Snapshot::default()
    });
    loop {
        match rx.recv_timeout(Duration::from_secs(30)) {
            Ok(Event::Suggestion { revision: r, text, source: "model", .. }) if r == revision => return Ok(text),
            Ok(Event::Suggestion { revision: r, source: "error", reason, .. }) if r == revision => return Err(reason.unwrap_or_default()),
            Ok(Event::Status { state: "error", detail }) => return Err(detail),
            Ok(_) => continue,
            Err(_) => return Err("no suggestion in 30 s".into()),
        }
    }
}

/// `--restart-check`: the app's engine swap (`startEngine` then `Controller.replaceEngine`),
/// twice in one process: the new core starts loading while the old one holds a loaded model
/// that has just answered, and the old one is freed on another thread.
fn restart_check(model: &str) -> bool {
    let t = Instant::now();
    let (mut core, mut rx) = new_core(model, 2048);
    let ready = wait_ready(&rx, t);
    let answer = ask(&core, &rx, 1);
    println!("restart-check: first engine ready {ready:?}, suggestion {answer:?}");
    let mut ok = ready.is_ok() && answer.is_ok();
    for (round, n_ctx) in [(1u64, 4096u32), (2, 2048)] {
        let t = Instant::now();
        let (next, next_rx) = new_core(model, n_ctx);
        let old = std::mem::replace(&mut core, next);
        rx = next_rx;
        let freeing = std::thread::spawn(move || drop(old));
        let ready = wait_ready(&rx, t);
        freeing.join().expect("free the old core");
        let answer = ask(&core, &rx, 10 + round);
        println!("restart-check: swap {round} (n_ctx {n_ctx}): ready {ready:?}, suggestion {answer:?}");
        ok &= ready.is_ok() && answer.is_ok();
    }
    println!("{}", if ok { "restart-check passed" } else { "restart-check FAILED" });
    ok
}

#[derive(serde::Deserialize, Clone)]
struct Doc {
    id: String,
    #[serde(default)]
    header: String,
    text: String,
    /// Text of another app's window the writer is looking at (eval/corpus-multiwindow.jsonl).
    #[serde(default)]
    context: String,
    /// Text of the focused window around the field.
    #[serde(default)]
    screen: String,
    /// The other window's app and title.
    #[serde(default)]
    context_app: String,
    #[serde(default)]
    context_title: String,
}

fn unix_now() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// The other window of a document as the shell would send it.
fn passage_of(d: &Doc, visible: bool, age_s: f64) -> Passage {
    let app = if d.context_app.is_empty() { "Other app".to_string() } else { d.context_app.clone() };
    Passage {
        bundle_id: format!("corpus.{}", app.to_lowercase().replace(' ', "-")),
        app,
        window_title: d.context_title.clone(),
        text: d.context.clone(),
        captured_at: unix_now() - age_s,
        visible,
        ..Passage::default()
    }
}

/// Bundle IDs of the corpus's named apps, for per-app instructions.
const CORPUS_APPS: &[(&str, &str)] = &[
    ("Mail", "com.apple.mail"),
    ("Slack", "com.tinyspeck.slackmacgap"),
    ("Teams", "com.microsoft.teams2"),
    ("Messages", "com.apple.MobileSMS"),
    ("Notes", "com.apple.Notes"),
    ("a document", "com.apple.TextEdit"),
];

/// Settings carrying `notes`: the corpus snapshots use app names as bundle IDs, so each
/// app's note is also filed under its name.
fn with_notes(settings: Settings, notes: &DefaultInstructions) -> Settings {
    let mut apps: std::collections::HashMap<String, String> = notes.apps.clone().into_iter().collect();
    for (name, bundle) in CORPUS_APPS {
        if let Some(note) = notes.apps.get(*bundle) {
            apps.insert(name.to_string(), note.clone());
        }
    }
    Settings { instructions: notes.global.clone(), app_instructions: apps, ..settings }
}

/// "An email written in Mail:" -> "Mail".
fn app_of(header: &str) -> String {
    header
        .split(" in ")
        .last()
        .map(|s| s.trim().trim_end_matches(':').trim().to_string())
        .filter(|s| !s.is_empty() && s.len() < 40)
        .unwrap_or_else(|| "Notes".into())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("see the usage at the top of ft-replay.rs");
        std::process::exit(2);
    }
    let flag = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let has = |name: &str| args.iter().any(|a| a == name);
    let model = args[1].clone();
    if has("--restart-check") {
        std::process::exit(if restart_check(&model) { 0 } else { 1 });
    }
    let length_words: usize = flag("--words").and_then(|s| s.parse().ok()).unwrap_or(4);
    let beam_width: usize = flag("--beam").and_then(|s| s.parse().ok()).unwrap_or(1);
    // --gate B[,M]: the confidence gate's bars after a word and mid-word (M defaults to B;
    // --gate 0 turns it off), for greedy and beam results alike. Without it, the app's defaults,
    // which differ between the two (D59).
    let d = Settings::default();
    let gate: Vec<f32> = flag("--gate").map(|s| s.split(',').map(|x| x.parse().expect("--gate B[,M]")).collect()).unwrap_or_default();
    let mut settings = Settings {
        length_words,
        beam_width,
        prefetch: !has("--no-prefetch"),
        alternatives: has("--alternatives"),
        min_confidence: gate.first().copied().unwrap_or(d.min_confidence),
        min_confidence_mid_word: gate.get(1).or(gate.first()).copied().unwrap_or(d.min_confidence_mid_word),
        beam_min_confidence: gate.first().copied().unwrap_or(d.beam_min_confidence),
        beam_min_confidence_mid_word: gate.get(1).or(gate.first()).copied().unwrap_or(d.beam_min_confidence_mid_word),
        // The signal for beam results: the default (D59) unless one of these names another.
        gate_beam: has("--gate-beam"),
        gate_beam_greedy: has("--gate-greedy"),
        beam_first_word: has("--beam-first"),
        beam_rank_by_sum: has("--rank-sum"),
        phrases: !has("--no-phrases"),
        extend_min: flag("--extend").and_then(|s| s.parse().ok()).unwrap_or(d.extend_min),
        ..d
    };
    let notes = match flag("--instructions") {
        Some(p) => Some(instructions::parse(&std::fs::read_to_string(p).expect("read instructions")).expect("instructions json")),
        None => has("--default-instructions").then(instructions::defaults),
    };
    if let Some(n) = &notes {
        settings = with_notes(settings, n);
    }

    if let Some(v) = flag("--margin") {
        let v: Vec<f32> = v.split(',').map(|x| x.parse().expect("--margin A[,B]")).collect();
        settings.fix_margin = v[0];
        settings.fix_margin_hinglish = v.get(1).copied().unwrap_or(v[0]);
    }
    if let Some(f) = flag("--follow").and_then(|s| s.parse().ok()) {
        settings.follow_strength = f;
    }
    if let Some(ms) = flag("--deadline").and_then(|s| s.parse().ok()) {
        settings.deadline_ms = ms;
    }
    if let Some(p) = flag("--spell-min").and_then(|s| s.parse().ok()) {
        settings.spell_min_confidence = p;
    }

    if has("--typos") {
        let (only, half) = (flag("--only").unwrap_or_default(), flag("--half").unwrap_or_default());
        let typos: Vec<Typo> = std::fs::read_to_string(flag("--corpus").expect("--corpus FILE"))
            .expect("read corpus")
            .lines()
            .map(|l| serde_json::from_str(l).expect("corpus line"))
            .filter(|t: &Typo| t.id.starts_with(&only) && t.id.ends_with(&half))
            .collect();
        let mut r = Replayer::new(&model, settings, has("-v"));
        return typo_eval(&mut r, &typos);
    }
    if let Some(corpus) = flag("--corpus") {
        let only = flag("--only").unwrap_or_default();
        let docs: Vec<Doc> = std::fs::read_to_string(&corpus)
            .expect("read corpus")
            .lines()
            .filter(|l| !l.trim().is_empty())
            .map(|l| serde_json::from_str(l).expect("corpus line"))
            .filter(|d: &Doc| d.id.starts_with(&only))
            .collect();
        if has("--mid-line-eval") {
            let typed = flag("--typed").and_then(|s| s.parse().ok()).unwrap_or(1);
            return mid_line_eval(&model, &docs, typed);
        }
        if has("--token-cost") {
            return token_cost(&model, &docs);
        }
        if has("--ctx-bench") {
            let fill = flag("--fill").and_then(|s| s.parse().ok()).unwrap_or(0.9);
            let type_chars = flag("--type").and_then(|s| s.parse().ok()).unwrap_or(40);
            return ctx_bench(&model, &docs, fill, type_chars);
        }
        if has("--chunk-bench") {
            let fill = flag("--fill").and_then(|s| s.parse().ok()).unwrap_or(0.5);
            return chunk_bench(&model, &docs, fill);
        }
        if has("--check-cache") {
            let n_docs = flag("--docs").and_then(|s| s.parse().ok()).unwrap_or(6);
            let n_chars = flag("--chars").and_then(|s| s.parse().ok()).unwrap_or(250);
            let fresh_batch = flag("--fresh-batch").and_then(|s| s.parse().ok());
            let fields = flag("--fields").and_then(|s| s.parse().ok()).unwrap_or(1);
            return check_cache(&model, &docs, n_docs, n_chars, has("--long"), fresh_batch, fields);
        }
        let mut r = Replayer::new(&model, settings.clone(), has("-v"));
        r.think = Duration::from_millis(flag("--think").and_then(|s| s.parse().ok()).unwrap_or(0));
        let context_mode = flag("--context-mode").unwrap_or_else(|| "none".into());
        let screen_for = |d: &Doc| match context_mode.as_str() {
            "none" | "other" => String::new(),
            "focused" | "both" => d.screen.clone(),
            "other-screen" => d.context.clone(),
            "both-screen" => format!("{}\n\n{}", d.context, d.screen),
            m => panic!("--context-mode {m}: expected none, focused, other, both, other-screen or both-screen"),
        };
        let distractors: usize = flag("--distractors").and_then(|s| s.parse().ok()).unwrap_or(0);
        let pool_for = |i: usize, d: &Doc| -> Vec<Passage> {
            if !matches!(context_mode.as_str(), "other" | "both") || d.context.is_empty() {
                return Vec::new();
            }
            let mut pool: Vec<Passage> = (1..=distractors)
                .map(|k| &docs[(i + k) % docs.len()])
                .filter(|o| o.id != d.id && !o.context.is_empty())
                .enumerate()
                .map(|(k, o)| passage_of(o, false, 120.0 * (k + 1) as f64))
                .collect();
            pool.push(if has("--other-recent") { passage_of(d, false, 60.0) } else { passage_of(d, true, 0.0) });
            pool
        };
        if let Some(n) = flag("--other-tokens").and_then(|s| s.parse().ok()) {
            settings.other_apps_tokens = n;
            r.core.configure(settings.clone());
        }
        if has("--switch-bench") {
            let key_ms = flag("--key-ms").and_then(|s| s.parse().ok()).unwrap_or(150);
            let n = flag("--chars").and_then(|s| s.parse().ok()).unwrap_or(40);
            return switch_bench(&mut r, &docs, key_ms, n, n);
        }
        let snap_for = |i: usize, d: &Doc| Snapshot {
            field_key: 1000 + i as u64,
            bundle_id: app_of(&d.header),
            app_name: app_of(&d.header),
            role: "AXTextArea".into(),
            screen_context: screen_for(d),
            ..Snapshot::default()
        };
        if has("--personal-loo") {
            let strength: u8 = flag("--strength").and_then(|s| s.parse().ok()).unwrap_or(1);
            let (mut off, mut on) = (Stats::default(), Stats::default());
            for (i, d) in docs.iter().enumerate() {
                let base = snap_for(i, d);
                let mut a = Stats::default();
                if !has("--on-only") {
                    r.core.configure(Settings { personalize: false, ..settings.clone() });
                    a = r.replay(&Snapshot { field_key: 5000 + i as u64, ..base.clone() }, &d.text, 0, usize::MAX);
                }
                r.core.clear_history().unwrap();
                let others: Vec<(String, String)> = docs
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| *j != i)
                    .map(|(_, o)| (app_of(&o.header), o.text.clone()))
                    .collect();
                r.core.import_history(others).unwrap();
                r.core.configure(Settings {
                    personalize: true,
                    personalize_strength: strength,
                    personal_examples: !has("--no-examples"),
                    ..settings.clone()
                });
                let b = r.replay(&Snapshot { field_key: 9000 + i as u64, ..base }, &d.text, 0, usize::MAX);
                println!(
                    "{:<14} off {:>5.1}%  on {:>5.1}%",
                    d.id,
                    100.0 * (1.0 - a.keystrokes as f64 / a.chars.max(1) as f64),
                    100.0 * (1.0 - b.keystrokes as f64 / b.chars.max(1) as f64)
                );
                off.add(&a);
                on.add(&b);
            }
            off.print("personalization off");
            on.print(&format!("personalization on (strength {strength})"));
            return;
        }
        // --details: the user's details for each document, by id ("*" for the rest).
        let details: Option<std::collections::HashMap<String, UserDetails>> = flag("--details")
            .map(|p| serde_json::from_str(&std::fs::read_to_string(p).expect("read details")).expect("details json"));
        let mut total = Stats::default();
        let t = Instant::now();
        for (i, d) in docs.iter().enumerate() {
            if let Some(all) = &details {
                let mine = all.get(&d.id).or_else(|| all.get("*")).cloned().unwrap_or_default();
                r.core.set_details(UserDetails { in_prompt: has("--details-in-prompt"), ..mine });
            }
            r.core.set_context(pool_for(i, d));
            let changes = r.core.context_changes();
            let st = r.replay(&snap_for(i, d), &d.text, 0, usize::MAX);
            if r.verbose {
                eprintln!("{}: section changed {} times", d.id, r.core.context_changes() - changes);
            }
            total.add(&st);
        }
        total.print(&format!("{} docs in {:.0}s", docs.len(), t.elapsed().as_secs_f64()));
        if matches!(context_mode.as_str(), "other" | "both") {
            println!("other-apps section: changed {} times in {} docs", r.core.context_changes(), docs.len());
        }
        return;
    }

    let prime: usize = flag("--prime").and_then(|s| s.parse().ok()).unwrap_or(400);
    let max_chars: usize = flag("--chars").and_then(|s| s.parse().ok()).unwrap_or(600);
    let app = flag("--app").unwrap_or_else(|| "Mail".into());
    let screen = flag("--screen").map(|p| std::fs::read_to_string(p).expect("read screen file")).unwrap_or_default();
    let text = std::fs::read_to_string(&args[2]).expect("read text file");
    let mut r = Replayer::new(&model, settings, has("-v"));
    let base = Snapshot {
        field_key: 1,
        bundle_id: "com.apple.mail".into(),
        app_name: app,
        window_title: "Re: planning".into(),
        role: "AXTextArea".into(),
        screen_context: screen,
        ..Snapshot::default()
    };
    let t = Instant::now();
    let st = r.replay(&base, &text, prime, max_chars);
    st.print(&format!("replayed in {:.1}s", t.elapsed().as_secs_f64()));
}
