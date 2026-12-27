# Foretype reference

The detailed reference for Foretype: how it works, every feature and setting with its
privacy rules and measured numbers, install and update details, per-app behaviour, building,
development tools and known limitations. The product overview is the [README](../README.md).

Free, open-source, on-device inline autocomplete for every app: gray "ghost text" after
your caret, Tab to take the next word, the key above Tab to take all of it. A Cotypist-style
tool built so the engine can be shared across macOS, Windows and Linux.

Status: **phases 1–4 done** (Mac MVP, compatibility, personalization, packaging); macOS
only. Works end to end with a local Qwen3 base model in every app except those off by
default (code editors, password managers, remote desktops, spreadsheets). In Terminal and
iTerm it suggests only on AI-agent prompts (Claude Code, Codex, ...). Releases are published
on GitHub and update themselves.

**Docs:** [Architecture](ARCHITECTURE.md) · [Decisions](DECISIONS.md) ·
[Development](DEVELOPMENT.md) · [Measurements](MEASUREMENTS.md) ·
[Roadmap](ROADMAP.md) · [Releasing](../RELEASING.md) · [Changelog](../CHANGELOG.md) ·
[Research](research/) · [Phase 0 spike](../tools/spike/RESULTS.md) ·
[Claude guidance](../CLAUDE.md)

## How it works

```
 macOS shell (Swift)                                 core (Rust, C ABI)
 ──────────────────                                  ─────────────────
 FocusTracker  AX thread: observers + post-keystroke ─┐
               re-read burst + 0.5 s poll             │ snapshot JSON
 ScreenContext window capture + Vision OCR ───────────┤ (+ on-screen text near the field)
                                                      ▼
                                              policy gate ── per-app rules (compat/apps.json)
                                              session ────── type-through, cache, word accept
                                              context ────── byte-stable header + text before caret
                                              engine ─────── llama.cpp, prefix-cache reuse,
                                                             token healing, cancel per keystroke
                                                      │ suggestion state (never pixels)
 GhostPanel    non-activating click-through panel ◄───┘
 KeyTap        listen-only tap + consuming tap (only while a suggestion shows)
 Inserter      Unicode CGEvents, ≤20 UTF-16 units, annotated session tap
```

- `core/`: the portable engine (`foretype-core`). Prompt building, the policy gate,
  suggestion reuse and in-process llama.cpp inference on its own thread. It emits suggestion
  *state*, so a Windows TSF service or a Linux Fcitx5/IBus preedit can render the same
  output. C header: `core/include/foretype_core.h`.
- `mac/`: the macOS shell (SwiftPM, AppKit, Accessibility, event taps).
- `compat/apps.json`: per-app rules for about 50 apps: off by default (code editors,
  password managers, remote desktops, spreadsheets), agent-prompt-only (terminals),
  insertion strategy, Chromium/Electron accessibility priming. Licensed CC0 so any project
  can use it.

### Screen context

Like Cotypist, Foretype can read the text visible around the field you are typing in, such as
the chat you are answering or the email thread above your reply. ScreenCaptureKit captures the
focused window, on-device Vision OCR reads it, the field's own text is dropped, and the rows
nearest the field (up to about 1,400 characters) go into the prompt header. The image is thrown
away right after recognition and the text is only kept in memory.

- It needs the Screen Recording permission (asked once by `Foretype.app`; toggle under **Use
  Screen Context** in the menu). Without the permission everything else still works.
- Capture is skipped for secure fields, secure input, and apps where suggestions are off.
- Only the focused window is read, on whichever display it is, at that display's
  resolution. Other apps' windows (a document or a web page beside the email) are read
  only with **Use text from other apps**, a setting of its own (below).
- It refreshes when a new field gets focus, a second after you send a chat message (the
  field empties) and after a 1.5 s typing pause at most every 15 s, never per keystroke,
  because new screen text changes the prompt header and costs a full prefill. The new
  header is prefilled in the background between keystrokes as soon as OCR finishes, while
  suggestions keep coming from the previous one (see *Latency design*). When it arrives
  while you pause, the suggestion is asked for again with it; the one showing stays until
  the new one replaces it.
- Only the field's column is read when it holds enough text: a sidebar's channel and
  contact names stay out of the conversation. Timestamps ("10:42 AM", "Yesterday at 3:15
  PM", "5 min ago") and "(edited)" are dropped: they say nothing about what comes next and
  would change the prompt as time passes.
- Warm OCR takes 145–360 ms (M3 Pro), off the typing path. The very first run on a Mac takes
  much longer while Vision compiles its models.

On a chat-reply sample (`scripts/fixtures/chat-*.txt`), screen context raised keystrokes saved
from 29% to 66% and characters per Tab from 3.2 to 5.2, at the same latency. The reply was
written to refer to the visible messages, so treat this as a best case.

### Text from other apps (opt-in)

With **Use text from other apps** (Settings ▸ Context, or the menu; off by default),
suggestions can quote what other windows show: a document, slides, a spreadsheet or a web
page beside the email you are writing, on any display, and windows you looked at in the
last 10 minutes (decisions D42, D44 and D48). The setup window mentions it, off, with a
link to Settings ▸ Context; nothing but you turns it on.

- **What is read.** Windows on screen on every display (the current Space of each), counted
  as visible when at least a quarter of them is uncovered, and the window you just switched
  away from, covered or not. Each is read through Accessibility: a document's text area (the
  part on screen and some around it), a web page through text markers (the part on screen
  when the browser says where), else the window's texts in order; up to 6,000 characters,
  at most 50 ms per app, on a queue of its own. Where an app gives almost nothing through
  Accessibility, the window is captured and read with Vision's fast OCR, only on Macs with
  12 GB of memory or more, with Screen Recording allowed, and not while saving energy; at
  most 3 windows and 0.4 s of OCR per refresh, an unchanged window isn't read again, and
  after a typing pause a window read in the last minute isn't captured again. The window you are typing in is never part of it (its
  text is the field and the screen context).
- **When.** When focus moves to another window or app (0.3 s later) and after a 2 s typing
  pause at most every 20 s; never per keystroke.
- **Kept** in memory only, at most 12 windows; a window no longer on screen is kept 10
  minutes after it was last seen. Everything is forgotten when Foretype pauses (also while
  the Mac sleeps, the screen is locked or the display sleeps) and when the setting goes off.
- **Never read**: the never-read list (Settings ▸ Context; password managers to start with:
  1Password, Apple Passwords, Keychain Access, Bitwarden, Dashlane, LastPass, KeePassXC,
  Keeper, Enpass, Strongbox, Proton Pass, NordPass, MacPass, Secrets), apps where you turned
  suggestions off or paused Foretype, Foretype's own windows, windows that forbid capture,
  private browsing windows whose title says so (Incognito, InPrivate, Private Browsing),
  secure fields, and nothing at all while secure input is on. Apps that are off only by
  default (spreadsheets, code editors, terminals) are read: a sheet is what an email quotes.
- **Never with a server**: with a llama-server or OpenAI-compatible backend nothing is read,
  and the core ignores any text it is sent; Settings ▸ Context then shows the setting
  unavailable, with why. The Apple on-device model gets it.
- **Macs under 12 GB** read other windows through Accessibility only, never with OCR, and
  give it the 512-token budget (as every Mac under 16 GB) and no saved contexts; Settings ▸
  Context says so.
- **In the prompt.** The core cuts each window's text into passages of about 300
  characters and, for each prompt, ranks them against what you are writing (BM25 over the
  text before the caret, the last 300 characters counting double, plus the focused window's
  screen text and title); windows on screen outrank recently viewed ones, which need words
  in common with your text. The best passages that fit the budget go first in the prompt,
  under `[Also open: App — Window title]`. The budget is 512 tokens on Macs under 16 GB
  and 2,048 from 16 GB. While the setting is on the built-in engine runs with a 4,096-token
  context in a q8_0 KV cache (D47; under 16 GB in the memory its 2,048-token f16 context
  took), and turning the setting on or off restarts it. The section also leaves room for the
  rest of the prompt; one that still doesn't fit is sent without it. The selection changes
  only when another one is clearly better, since every change costs a full prefill; the new
  text is prefilled in the background as soon as it arrives, while suggestions keep using
  the previous text (never text from a window that has left the pool).
- On the multi-window corpus it saves as much typing as pasting the other window into the
  screen context did (`docs/MEASUREMENTS.md`, "Cross-app context: the real section").
- **What Foretype sees** (Settings ▸ Context ▸ What Foretype Sees…) shows what is in memory
  now, updating every second while open: each window (app and title, on screen or viewed
  how long ago, which display, read through Accessibility or OCR, how many characters),
  with **Never Read This App** to add its app to the never-read list (its windows go at
  once); and the passages the last prompt took (window, estimated tokens, the first lines)
  with their total against the budget, or why there were none (nothing matched, left out
  to fit the context, the window has gone). **Forget All Now** forgets every window and the
  prompts and saved contexts holding their text; windows still on screen are read again at
  the next window switch or typing pause while the setting is on. Nothing is read or
  captured for the view, and nothing leaves the Mac. Under the setting, Settings ▸ Context
  says how many windows are in memory, or, when it is on and nothing has been read yet,
  what to do (open a document beside the field, then click into the field).

### Privacy filters

Always on, with no setting (D52):

- **Secrets are masked** in the screen text, other apps' text and the writing history
  before the model sees them: a key shown in a terminal can't be suggested into a chat.
  Masked (as `•••`): private key blocks, API keys and tokens with a known prefix (`sk-`,
  `ghp_`, `AKIA`, `xoxb-`, `AIza`, JWTs…), long random-looking strings (32+ characters
  mixing letters and digits, or 32+ hex digits, so a git hash goes too), the value after a
  secret name (`API_KEY=…`, `"password": "…"`, `Bearer …`), card numbers (Luhn), IBANs,
  US social security and Aadhaar numbers, and a 4–8 digit code next to a word like "OTP",
  "code" or "PIN". What Foretype Sees shows passages as the model gets them, masked.
- **Fields that ask for a secret get no suggestions**, even when the app doesn't mark them
  secure: a label or placeholder saying one-time code, OTP, verification code, PIN, CVV,
  card number, expiry, IBAN, account number, password, API key, token and the like
  (Ctrl + the key above Tab still asks for one), and fields holding nothing but digits and number
  punctuation (a phone number, an amount).
- **No guesses inside an address**: while the word at the caret is a URL (`https://…`,
  `www.…`) or an email address (`name@…`), nothing is suggested; a model only invents those.
  Your own email from About You is still filled.

### Personalization (opt-in)

**Learn From My Writing** (menu: Personalization) is off by default. When on:

- **What is recorded:** only fields where you accepted a suggestion, only the text you typed
  there (not text that was already in the field), only when it is at least 20 characters,
  with secrets masked (*Privacy filters*).
  A field is recorded when focus leaves it or when its text is cleared (a sent chat
  message). Secure fields, and apps where suggestions are off, are never recorded.
- **Where:** `~/Library/Application Support/Foretype/history.bin`, each record sealed with
  ChaCha20-Poly1305. The 256-bit key lives in your login Keychain and is only created or
  read when personalization is on. Nothing leaves the Mac. **Delete Writing History…**
  deletes the file, and suggestions are unbiased again immediately.
- **Locked history:** if Foretype can't read the key (you denied a Keychain prompt, the
  keychain is locked, or the key is missing while a history file exists), it never makes a
  new key over your history. Learning stays off for that run and nothing is recorded or
  deleted; the Personalization menu and Settings say "Writing history is locked", with
  **Try Again**. Deleting the history and trying again starts a new one. The same happens
  when the key in your Keychain opens none of the history file (a Keychain restored from
  elsewhere, a file copied from another Mac): Foretype never writes to it or compacts it,
  so the right key can still read it all, and **Delete Writing History…** starts a new one.
- **How it is used:** no fine-tuning. Words you use often (at least twice, ignoring very
  common English words) get a small logit boost: whole-word tokens at a word start, and
  completions towards your words once you have typed their first letters. Up to two short
  snippets of your earlier writing in the same app go into the prompt header, picked once
  per field so the cache stays warm. Strength: Gentle, Balanced (default), Strong.
- **Your phrases** (D54): when the three words before the one you are typing are words you
  wrote before, what you wrote next then is offered as it was, without the model: the
  continuation you wrote most often (at least twice, or once after five matching words), up
  to the suggestion length and the end of the sentence or line. On a set of messages that
  reuse their writer's stock phrases ("Let me know if you see anything odd") it raised
  keystrokes saved from 47.7% to 50.0% on top of the rest of personalization.

Measured leave-one-out on the 12 self-written documents of the Phase 0 corpus (each one
replayed with the other 11 as history; Qwen3-1.7B): keystrokes saved went from 41.0% to
41.6% (Gentle and Balanced), 41.3% (Strong), and 41.2% with the vocabulary bias alone, so
the earlier-writing examples contribute most of the gain. Those documents share few names
and phrases; real histories repeat more, so treat this as a floor.

### About you

Settings ▸ **About You** holds your own name, email, phone, company, job title, address and
website (one set per macOS account), with a switch for the feature and one per detail.
**Fill from My Card in Contacts…** copies your Contacts card into the empty fields (macOS
asks for Contacts access once, only when you click it).

- **Fill**: when the text before the caret clearly asks for a detail, the ghost text is the
  exact value, tagged "your email": `My email is `, `Call me on `, `I work at `, `Email:` or
  `Phone:` at the start of a line, and your name on the line after a sign-off (`Regards,`,
  `Thanks,`, `Cheers,`, `--`). It only offers a value that matches what you have started
  typing, and is recomputed on every keystroke. One Tab inserts the whole detail, except
  a name, which goes word by word so Tab can take just your first name. No model is
  involved, so it works with every backend.
- **Writer line** (on, with its own switch): with the built-in or Apple model, name, job
  title and company go into the prompt header as `[Written by …]`, so continuations use
  your name. Never sent to a server you configured. On the corpus replay it didn't hurt
  (41.9% → 42.2% keystrokes saved with fills and the writer line, 42.0% with fills alone).
- **Privacy**: stored in `~/Library/Application Support/Foretype/about-you.bin`, sealed with
  ChaCha20-Poly1305 under a key in your login Keychain, never in preferences; nothing leaves
  the Mac. Never filled in secure fields or apps where suggestions are off. Debug logs show
  only which detail was offered, never its value, and mask any piece of your details in
  other logged text (a model suggestion can echo one from the document). **Clear All…**
  deletes the file and key. If the key can't be read while the file exists (a denied
  Keychain prompt, a locked keychain), the details are locked: the pane says so, the fields
  can't be edited, nothing is saved over the file, and **Try Again** reads it again.

### Custom instructions

**Custom Instructions…** in the menu edits a note for all apps (who you are, tone,
spelling), one for the app you were last in and, when that app's last field was on a web
page, one for its website, each appended after the one before. They go into the prompt
header. The note for all apps starts as a short default ("Natural, clear writing that
matches the tone of the text so far, with correct spelling and grammar."), which saved
0.7 points more typing on the test corpus than no note. Change or clear it; **Restore
Defaults** brings it back.

A website's note applies to the page's host ("mail.google.com") or, chosen under
**Applies to**, to every page of its domain ("All of google.com": google.com and every
host under it). Those are two separate notes: on mail.google.com with both, the domain's
comes first and the host's last. A leading "www." doesn't count, ports and paths are
ignored, and only http and https pages have a website. The domain is the host's last two
labels, three under a shared country second level such as co.uk or gov.in; on a hosting
service where every subdomain is someone else's site (github.io, pages.dev, vercel.app,
netlify.app, blogspot.com, ...) it is the host itself, so "All of" covers only the hosts
under it. An IP address has no domain choice. Settings
▸ Personalization lists every website note with **Edit…** and **Remove**; new ones are
added from Custom Instructions… while the page is the last place you typed.

The joined notes take at most 400 characters of the prompt. When they are longer, the less
specific ones give way: the website's note is kept whole, then the app's, and the note
before the first one that doesn't fit is cut at a word with "…" (text without spaces, such
as Japanese, is cut anywhere).

### Typing aids

- **Emoji**: type a colon and a name (`:tada`, `:+1`) and Tab replaces it with the emoji
  (1,913 GitHub/Slack-style shortcodes).
- **Autocorrect**: when a word is misspelled, the ghost shows `→ receive`, while you are still
  typing it or after the space; Tab replaces the word. The macOS spell checker (in your
  languages) says which words it doesn't know and what they could be; the model then picks
  the one that fits what you are writing, so "wich" becomes "which" and not "with", and a word
  that fits better as you typed it is left alone. A word that is already complete is only
  questioned after its space. Names, acronyms, words you have used at
  least three times or earlier in the same field, and romanized Hindi are not touched. Esc on
  a fix keeps your word, and it isn't questioned again until Foretype restarts.
- **Typo gate**: suggestions that would finish a word as a misspelling are held back. If you
  have typed "recie", Foretype offers the word you meant, or nothing, unless the model is sure
  of a name or term the spell checker doesn't know. In Hinglish they still show, since many
  right words are unknown to the checker.
- With a server or Apple's on-device model instead of the built-in engine, the two work more
  simply: the checker's first correction after the space, and no suggestion while the word
  can't become a real one.
- **Hindi and Hinglish**: the spell checker knows no romanized Hindi (it offered "hain" →
  "hair" and blocked "jaldi"), so about 3,900 common Hinglish words and their usual spellings
  (kya, nahi/nahin/nhi, acha/accha, yaar) are never corrected or blocked. Once two of the last
  40 words in a field are on that list, the field counts as Hinglish: slips in Hindi words are
  offered a fix from the list ("nhai" → "nahi"), slips in English ones from the spell checker,
  and either only when the model finds the fix much likelier than what you typed, since people
  spell Hinglish in many ways.
  Devanagari passes the spell checker as it is. A danda (। or ॥) ends a sentence for
  **Stop at end of sentence**, and words with a virama or nukta (क्या, दफ़्तर) stay whole.
  The period of an abbreviation ("Mr.", "Dr.", "e.g.", "U.S."), an initial ("J.") or a list
  number at the start of a line ("1.") doesn't end a sentence.
- **Phrase beam search**: at full speed the engine weighs 3 candidate phrases instead of
  one (+1.1 points of keystrokes saved on the corpus); greedy while saving energy.
- **Unlikely words left off**: a word after the first stays in the suggestion only while it
  is at least 5% likely given the words before it, so the ghost text stops where the model
  starts guessing. On the corpus it saves exactly as much typing and the whole suggestion
  is right more often (8.3% → 9.7% of the time at full speed).
- **Confidence gate**: a suggestion shows only when its first word is likely enough. While
  saving energy that is 15% (8% when it finishes a word you are typing): a wrong ghost was on
  screen at 71 of every 100 keystrokes; with the gate, 58, for 0.4 points of keystrokes saved
  (D51). At full speed it is 5% (10% when it finishes a word, judged by the 3-phrase search's
  probability or greedy decoding's, whichever is higher): 70 of every 100 become 62, for 0.6
  points (D59). At full speed a suggestion that finishes a word you are typing in Devanagari
  always shows, because the gate cost Hindi too much there (D60).
- **Mid-line** (experimental, off): up to three words in a card under the caret when text
  follows it on the line.
- In **VS Code, Cursor and Windsurf** only chat inputs get suggestions; the code editor
  stays off. **Google Docs** and **Arc/Dia** show a one-time tip for the setting they need.

All of these but the last two can be turned off in Settings → Typing.

### Word alternatives (experimental)

Settings ▸ Typing ▸ **Show alternatives (experimental)**, off by default (Cotypist's Labs
feature of the same idea). With it on, a suggestion can come with up to three
**alternatives**: other phrases the phrase beam search weighed for the same text, each
starting with a different word from the suggestion and from each other (case and trailing
punctuation don't make a word different: "soon" and "soon." are one choice).

- **The card.** When you stop typing for 0.8 s with a suggestion on screen that has
  alternatives, a small numbered card appears under it (under the caret line, or under the
  mid-line card; above it near the bottom of the screen, and above the mirror card, which
  already sits over the field). Each row reads as whole words: after "Hi Dan", the
  alternative "iel," shows as **Daniel,**. The word the row's key takes first is in full
  colour, the rest of the phrase fainter. Any other key closes the card; it comes back
  after the next pause.
- **Option+1, 2, 3** take that alternative's **next word**, like Tab: the alternative
  becomes the suggestion, so its rest shows after the caret and Tab (or the key above Tab)
  goes on with it. Foretype takes these keys only while the card shows.
- **Option+0** shows the card at once, or closes it. When the suggestion came without
  alternatives, it asks the engine for some: a 6-wide search for that text (about 0.1 s on
  an M3 Pro), and the card then shows what it found, or "No alternatives". Typing cancels
  the search. Foretype takes Option+0 only while a suggestion of the model's own shows (not
  an emoji, a correction or one of your details).
- **Esc** with the card up closes only the card (the suggestion stays; the next Esc does
  what Settings ▸ Typing ▸ Esc says). With **Leave Esc alone**, Esc still goes to the app,
  and the card closes too. A closed card doesn't come back for that suggestion.
- **On mains power** the alternatives come free with every suggestion: they are the phrases
  the 3-wide beam search computes anyway (no extra decoding, and the suggestion itself is
  chosen exactly as before). **On battery or while saving energy** the engine decodes
  greedily, which leaves no alternatives, so the card never appears by itself; Option+0
  still asks for them, spending one search only when you ask.
- Only the built-in engine has alternatives (a server or Apple's model answers Option+0
  with "No alternatives"), and only for models whose cache can hold several phrases at once
  (all in the catalog).

On the 53-document corpus, where a suggestion's next word was wrong an alternative's was
right 15% of the time; a user who always took the right one from the card would save 48.4%
of keystrokes instead of 43.0%, with no extra GPU work. An Option-0 search costs about as
much GPU energy as one suggestion (1.15 J) (`docs/MEASUREMENTS.md`, Word alternatives).

### Pausing and power

**Pause** in the menu stops Foretype for 15 minutes, an hour, until tomorrow (6 in the
morning) or until you resume; **Resume** shows when it would end by itself. Option-click
the menu-bar icon to pause or resume at once. A pause survives quitting, relaunching and
updates. While paused Foretype reads no field, watches no keys, captures nothing and frees
the model's memory (3.3 GB → 70 MB with Gemma 4 E2B; CPU use falls by about 60%, the rest
being a timer thread in llama.cpp's Metal backend, see `docs/MEASUREMENTS.md`); resuming
picks up the field you are in (in
Chrome and Electron apps the first suggestion can take 2 to 3 s while they rebuild their
accessibility tree). **Pause in *app*** stops it in one app for 5 minutes, an hour or until
that app quits (Ctrl+Opt+Cmd + key above Tab: 5 minutes).

Other apps and scripts can pause it too: `open foretype://pause` (until resumed),
`open "foretype://pause?minutes=30"`, `open foretype://resume`, `open foretype://toggle`.

The power rules are in Settings → General:

| When | Choices (default first) |
|---|---|
| On battery | **Save energy**, full speed, pause |
| Battery below | **keep going**, pause below 10%, 20% or 30% |
| Low Power Mode | **Pause**, save energy |
| The Mac runs hot | saves energy when the thermal state is serious, pauses when critical |
| Sleep, a locked screen, display sleep | always paused |

Saving energy: one candidate phrase instead of three, a stricter confidence gate (unlikely
suggestions aren't shown), no look-ahead for the next suggestion, mid-word suggestions wait 80 ms for the next keystroke, no screen context, and
the model is freed after a minute without typing (5 minutes otherwise). The battery rows
are hidden on Macs without a battery. When the power rules pause it, the menu says why
("Paused — Low Power Mode") and offers **Resume Anyway (until plugged in)**; the
menu-bar icon then shows a battery instead of a pause sign.

### Settings window

**Settings…** in the menu (Cmd-, while the menu or one of Foretype's windows is open)
shows every setting in eight tabs; changes apply at once, the same way as from the menu:

- **General**: open at login, pause and resume, the power rules (on battery, low battery,
  Low Power Mode), the version and the update switches with Check Now.
- **Typing**: length (2, 4, 7 or 10 words), stop at the end of a sentence, the typing aids
  (emoji, autocorrect, typo gate, mid-line), word alternatives, what Esc does and the keys.
- **Context**: screen context, with the Screen Recording status; text from other apps, with
  its limits on this Mac or backend, what is in memory and What Foretype Sees…, and the
  never-read list (Add an App…, Remove, Restore Defaults).
- **Personalization**: custom instructions, the website notes (Edit…, Remove), learn from
  my writing, strength, what was learned, import, delete history.
- **About You**: your own details for exact fills, the writer line, fill from Contacts.
- **Apps**: every app you switched off (or switched on where it is off by default), with
  Remove to return it to its default.
- **Model**: the catalog and every other GGUF in the Models folder, each with its size on
  disk, Use, Download, Cancel, Resume and Delete; the folder's total disk use; the server
  settings.
- **Statistics**: keystrokes saved, words and characters inserted, and suggestions accepted
  (Tab and accept-all), for today, the last 7 days and all time, with Reset.

The window is as tall as the selected tab where the screen has room. Where it hasn't (a
13-inch MacBook Air, a long model or app list), it stops at the screen's edge, clear of the
menu bar and the Dock, and the tab scrolls. Moved to another display, it fits that one.

### Statistics

Every accept adds to the counts: one suggestion accepted, the words and characters it
inserted, and the keystrokes it saved (characters inserted minus the one key press the
accept took). The menu shows "Saved 1,234 keystrokes today · 24,920 in all". Only the
numbers are stored (UserDefaults `usageStats`: totals plus one bucket per day for the last
30 days); never the text, and not the app it went to.

### Languages

Menus, windows and alerts are in **English** and **Hindi (हिन्दी)**. Foretype follows the
language macOS picks for it: System Settings ▸ General ▸ Language & Region (the order of
your preferred languages, or a language just for Foretype under Applications). This is the
interface only; it doesn't change the suggestions. Adding a language is a folder of
translated strings (`docs/DEVELOPMENT.md`).

### Latency design

- The prompt ends *before* the partial word. Token healing masks the first decode steps to
  tokens consistent with what you typed, so the cached prefix is identical for a whole word
  and each keystroke prefills 0–2 tokens.
- Generated tokens are rolled back out of the KV cache after every suggestion.
- The KV cache holds two prompts (D47). When text read from screens changes (other apps'
  text, the screen context), suggestions keep coming from the prompt with the old text while
  the new one is prefilled into the second in steps of about 40 ms between keystrokes
  (120 ms once you stop for a second); the first suggestion that finds its prompt there
  switches to it. A keystroke never waits for that prefill beyond one step. On Qwen3-1.7B
  with a full 2,048-token section of other apps' text the first suggestion after a change
  takes about 0.1 s instead of 1 s; the new text is in use about 3 s later if you type
  without stopping (sooner after a pause, and in a fraction of a second for a typical
  section).
- A prompt the two slots no longer hold (a third field) is kept in memory to be restored
  when you return to its field: up to 384 MB from 16 GB, 128 MB from 12 GB, none under 12
  GB; each for at most 10 minutes, and all of them forgotten with other apps' text.
- No fixed debounce: each keystroke cancels the in-flight job between decode steps.
- Typing through a visible suggestion, backspacing inside it, and repeated Tabs reuse it
  with no inference at all.
- **Prefetch** (mains power only): while a suggestion is on screen, the engine computes the
  one that would follow it, so taking the whole suggestion shows the next one instantly.
  Any keystroke cancels it between decode steps. With a 150 ms reaction time it served 6% of
  suggestions instantly at no latency cost (p50 64 ms with, 67 ms without).

Measured with `ft-replay` on an M3 Pro (Qwen3-1.7B-Base Q4_K_M, sample email):
41–44% of keystrokes saved, 3.5–3.7 characters per Tab, model suggestions p50 74–85 ms and
p90 106–119 ms, 1 token prefilled per keystroke (p50).

## Install

Requirements: Apple silicon (M1 or later), macOS 14 (Sonoma) or later, 8 GB of RAM (16 GB
recommended), and about 1.5 GB of disk for the app and its model.

**One line in Terminal** (recommended):

```bash
curl -fsSL https://github.com/DaraSingh1998/foretype/releases/latest/download/install.sh | bash
```

It downloads the latest DMG, checks its SHA-256, copies Foretype to Applications and opens
it. The [script](../scripts/install.sh) is short; read it first if you like.

**Or the DMG:** download `Foretype-<version>.dmg` from
[Releases](https://github.com/DaraSingh1998/foretype/releases/latest), open it and drag
Foretype to Applications. Foretype is signed with its own certificate rather than an Apple
Developer ID, so the first time you open it macOS says it can't verify the app:

1. Click **Done**.
2. Open **System Settings ▸ Privacy & Security**, scroll down to "Foretype was blocked…" and
   click **Open Anyway**, then confirm with your password or Touch ID.

That's needed once; updates install without asking.

**First launch.** A setup window walks through:

- **Accessibility** (required): lets Foretype read the field you type in and type the words
  you accept. Click Open Settings and switch Foretype on.
- **Screen Recording** (optional): reads text near the field, such as the message you're
  answering. After you switch it on, click **Relaunch**.
- **The language model**: Qwen3 1.7B Base (1.1 GB), downloaded once from Hugging Face and
  checked against a pinned SHA-256.
- **Open Foretype when you log in** (on by default).

Then Foretype lives in the menu bar: a caret with a gray ghost word after it (three dots
while a model loads, an exclamation mark when setup or a permission needs you, a dot in the
corner when an update is waiting). Opened from
Downloads or the DMG, it first offers to move itself into Applications.

**Updates.** Foretype checks GitHub once a day, downloads a new version in the background
and installs it when you've been away from the keyboard for a few minutes, then reopens
with its permissions intact. Settings ▸ General has the switches and Check Now; the menu has
Check for Updates…. With automatic install off, a new version waits for you: the daily
check doesn't open a window over your work, it puts a dot on the menu-bar icon, and the menu
shows **Update Available: X.Y.Z — Install…** and Settings ▸ General **Version X.Y.Z is
available** with an Install button. Both open the update window (release notes, Install,
Skip This Version, Remind Me Later). Skip This Version hides it until you check yourself.

**Uninstall.** Quit Foretype from its menu, drag it from Applications to the Trash, and
optionally delete `~/Library/Application Support/Foretype` (models, encrypted history and
details). Remove it from System Settings ▸ Privacy & Security ▸ Accessibility and Screen
Recording.

**From source:** see [Build](#build).

### Models

The menu's **Model** submenu lists the catalog (`models/catalog.json`, shared by every
shell): Qwen3 base models in three tiers plus Gemma 4 E2B, each pinned to a SHA-256 and
verified after download (interrupted downloads resume; a mismatch is discarded). Keystrokes
saved and latency on the 53-document corpus, M3 Pro (`docs/MEASUREMENTS.md`):

| Model | Size | Picked for | Saved | p50 |
|---|---|---|---:|---:|
| Qwen3 0.6B Base Q8_0 | 0.6 GB | under 12 GB of RAM | 39.9% | 46 ms |
| Qwen3 1.7B Base Q4_K_M | 1.1 GB | 12 GB and up (default) | 41.9% | 73 ms |
| Gemma 4 E2B Q4_K_M | 3.4 GB | 16 GB and up with Hindi set up (below), else opt-in | 42.8% | 109 ms |
| Qwen3 4B Base Q4_K_M | 2.5 GB | opt-in on 16 GB+ (about twice the latency) | 45.0% | 147 ms |

**Hindi and Hinglish:** choose Gemma 4 E2B. It saves 34.2% of keystrokes on Hindi
(Devanagari) and 27.7% on Hinglish, against 27.7% and 15.1% for the default Qwen3 1.7B and
32.5% and 23.0% for Qwen3 4B, and it is the fastest of the three on Hindi (p50 125 ms): its
vocabulary spends 1.3 tokens per Devanagari word, Qwen3's 4.6. Below 16 GB, Qwen3 1.7B
beats 0.6B (20.0% and 10.8%).

With 16 GB or more, Foretype recommends it by itself (setup, the Model submenu, Settings ▸
Model) when Hindi is among the Mac's preferred languages or enabled keyboards and input
methods, Hindi Transliteration included; setup and Settings show that reason. It checks those
two lists when it starts and reads no text for this. Hinglish typed on an English keyboard
leaves no such sign, so the model is marked "Best for Hindi and Hinglish" for everyone. The
recommendation never downloads or switches anything: a model runs only once you choose it, and
with none chosen the pick by memory is still preferred. Below 16 GB nothing changes.

Installed models show their size on disk, and the submenu shows the Models folder's total.
Other GGUF files in the folder are listed too and can be chosen. **Delete a Model** (and
Delete… in Settings → Model) removes a model file after a confirmation; the model in use
can't be deleted (choose another one first). A download can be cancelled; when the server
allows it, it is paused and resumes where it stopped until Foretype quits. Discarding a
paused download, or quitting, deletes what it had downloaded.

**Use a Server Instead…** points Foretype at your own inference server:

- a llama.cpp `llama-server`: same suggestions as the built-in engine (token healing via a
  GBNF grammar); measured 40.7% keystrokes saved, the same as built-in, at p50 130–147 ms
  over HTTP against 79 ms in-process;
- any OpenAI-compatible completions endpoint (Ollama, LM Studio, a cloud provider): works,
  but with no grammar it completes half-typed words less well (20% saved on the same text).
  An API key, if any, is kept in the Keychain. The field is never filled in: leave it
  empty to keep the saved key, type a new one to replace it. If the Keychain won't give the
  key (a denied or cancelled prompt, a locked keychain), the field says "Saved API key
  can't be read", the server is asked without a key until the next start, and the saved
  key stays as it is;
- Apple's on-device model (macOS 26+ with Apple Intelligence): nothing to download, but
  about 0.5 s per suggestion and no token healing beyond filtering.

## Build

Requirements: Xcode command-line tools, Rust (`brew install rust cmake`).

```bash
scripts/make-signing-cert.sh  # optional, once: the "Foretype" signing identity, so rebuilds keep their permissions
scripts/build-mac.sh          # build/Foretype.app (FORETYPE_SIGN_IDENTITY, else "Foretype", else ad hoc)
scripts/package-mac.sh        # build/Foretype-<version>.dmg, appcast.xml and cask (see RELEASING.md)
scripts/release.sh X.Y.Z      # tag and push a version; GitHub Actions publishes it
```

`FORETYPE_SPARKLE=1` adds the Sparkle updater (fetched by SwiftPM); see `RELEASING.md` for
signing, notarization and Sparkle keys.

## Run

From source: put a GGUF base model in `~/Library/Application Support/Foretype/Models/` or
set `FORETYPE_MODEL=/path/to/model.gguf`, open `build/Foretype.app` and grant Accessibility
when asked. The menu-bar icon has today's keystrokes saved, Pause (or Resume), suggestion
length, the per-app toggle and pause, personalization, custom instructions, model,
Settings… and setup. Option-click the icon to pause or resume.

| Key | Action |
|---|---|
| Tab | insert the next word |
| key above Tab (` or §) | insert the whole suggestion |
| Esc | dismiss; what else happens is set in Settings ▸ Typing (below) |
| Option+Tab | a real Tab |
| Option+1, 2, 3 | with Show Alternatives on and its card up: take that alternative's next word |
| Option+0 | with Show Alternatives on: show the alternatives card now (asking for some if none came), or close it |
| Ctrl + key above Tab | suggest here even where Foretype normally stays quiet (this line only) |
| Ctrl+Opt+Cmd + key above Tab | pause suggestions in the current app for 5 minutes |
| Option-click the menu-bar icon | pause or resume everywhere |

### Esc

With no suggestion showing, Esc always goes to the app: Foretype's key tap is off. Over a
suggestion, Settings ▸ Typing ▸ Esc picks one of three behaviours (Cotypist's):

- **Dismiss and pause in this field briefly** (the default): the suggestion goes and that
  field stays quiet for 5 seconds, about three words at an average typing speed, so you can
  type what Foretype guessed wrong without a new guess after every key. Other fields and
  apps are not paused, and after the pause nothing comes back until you type: the dismissed
  text gets no new suggestion. While the field is paused Foretype still reads it (Learn From
  My Writing sees all of it), it only shows nothing.
- **Turn suggestions off in this app until I switch apps**: the suggestion goes and
  Foretype stops in every field of that app until another app comes to the front (its own
  Settings and windows don't count). The menu shows "Off in *app* until you switch apps —
  Resume" meanwhile; Resume, or Ctrl + the key above Tab, turns it back on.
- **Leave Esc alone**: Foretype never takes Esc; it goes to the app, and the suggestion
  stays until you type on.

With the word alternatives card up, the first Esc closes only the card (with Leave Esc
alone the card closes and Esc still goes to the app).

Ctrl + the key above Tab, pausing everywhere and choosing another behaviour end a field
pause or an app switched off by Esc.

### Per-app behaviour

- **Terminals** (Terminal, iTerm, WezTerm, Alacritty): suggestions only when the caret line
  is an AI-agent prompt (an optional `│`/`┃` border, then `> `, `› ` or `▌ `). Only the
  prompt's own text is used as the document; the scrollback reaches the model as screen
  context. Shell prompts (`$`, `%`, `❯`) never get suggestions.
- **Insertion**: keystrokes by default. Apps can be set to `paste`, `paste-long` (paste
  from 40 characters) or `first-word-then-paste`. Paste borrows the clipboard, marks the
  item transient so clipboard managers skip it, and restores the previous clipboard. It is
  used only when macOS clipboard access for Foretype is "always allow" (macOS 15.4+ asks
  otherwise); without that it falls back to keystrokes, never leaving your clipboard
  overwritten.
- **Chromium** reports a font size but no font name; Foretype measures the on-screen width
  of the last few characters and picks the matching font family. In rich-text fields (chat
  composers in Chrome and Electron apps such as Claude or Slack) its caret position skips
  the line breaks between paragraphs that its text has; Foretype lines the two up, so the
  text before and after the caret is right on every line.
- **Electron and Chromium apps** build their accessibility tree only when asked. Foretype
  asks for apps in its list and for apps it recognises from their bundle: Electron apps
  (including ones with a renamed framework), and apps on OpenAI's own Chromium runtime (the
  ChatGPT/Codex app) or Microsoft's WebView2 (Teams), which are set up like Chrome. Web apps
  installed from Chrome, Edge or Brave (Hoppscotch, say) get their browser set up when they
  come to the front.
- **Apps without usable caret geometry** (Microsoft Teams; LibreOffice, whose paragraph
  positions are off although its character positions are right): Foretype finds the caret
  from pixels, and where the app's character positions turn out to match the screen it uses
  those from then on. When a field gets focus or you pause, it captures the text field a few
  times (never anything else, no image is kept) and looks for the one thin bar that blinks,
  which teaches it the caret's colour and height. While you type it moves the ghost text by
  the width of what you typed and checks the position after short pauses; on a new line, a
  wrapped line or another field of the same app it finds the caret with one capture right
  away (the caret doesn't blink while you type). This uses the Screen Recording permission
  and follows the Screen Context switch; only until an app's caret has been seen once (about
  0.7 s after the first field gets focus) does the suggestion show in a small card above the
  field.
- **Power**: the model is unloaded after 5 idle minutes (1 minute while saving energy;
  about 1 GB freed) and reloaded on the next keystroke; see *Pausing and power* for the
  battery, Low Power Mode and temperature rules.

## Development

- `cargo test` in `core/` runs the unit tests (word splitting, prompt stability, session
  reuse, policy, encrypted history, profile, recorder).
- `ft-replay MODEL TEXT_FILE` replays typing through the core and reports keystrokes saved,
  characters per accept and latency, with no UI. `--corpus FILE.jsonl` replays a corpus
  (the Phase 0 one is `spike/eval/corpus/corpus.jsonl`), `--think MS` adds a reaction time,
  and `--personal-loo` runs the leave-one-out personalization comparison.
- `scripts/e2e-textedit.sh` drives a new TextEdit document with synthetic keystrokes
  (Tab, accept-all, mid-word, Esc, Option+Tab; `FORETYPE_INSERTION=paste` repeats it with
  paste insertion). `scripts/e2e-terminal.sh` opens a Terminal window running `tee` (so
  nothing reaches a shell) and checks ordinary lines, agent prompts, force and snooze. Both
  restrict Foretype to the app under test (`FORETYPE_ONLY_APPS`), wait for the user to be
  idle, and pause or abort if focus leaves that app.
- `FORETYPE_DEBUG=1` logs snapshots, caret strategy, suggestions and latency to stderr.
- `FORETYPE_ONLY_APPS=bundle.id,...` restricts reading and suggestions to those apps. Use
  it whenever you run a dev build on a machine you are also working on. An entry can be a
  pid, to allow one process of an app you also use (a test Chrome next to your own).
- `Foretype --ocr-selftest` renders a fake chat window and checks OCR and row assembly;
  `Foretype --font-selftest` checks the width-based font matcher and the ghost text's font
  from the text before the caret (a soft wrap, mixed sizes, a zoomed document), `Foretype
  --stats-selftest` the statistics counts, day buckets and reset, `Foretype
  --keychain-selftest` the Keychain key rules against an in-memory Keychain, and `Foretype
  --caret-selftest` the pixel caret detectors on rendered text (no permissions needed).
  `scripts/caret-measure.sh` compares the pixel caret with the Accessibility caret in a test
  document (TextEdit by default) without typing anything.
  `Foretype --download-selftest MODEL_ID` downloads and verifies one catalog model
  (`FORETYPE_MODEL_BASE_URL` and `FORETYPE_MODELS_DIR` point it at a local server and a
  scratch folder).
- CI (`.github/workflows/ci.yml`, manual trigger only for now) runs the unit tests, builds the app, runs the self-tests
  and replays the self-written corpus documents with the 0.6B model on CPU. `ft-replay ... --screen FILE` adds screen text to a replay.
- **Permissions and ad-hoc signing:** macOS ties the Accessibility and Screen Recording
  grants of an ad-hoc-signed `Foretype.app` to that exact build, so after every rebuild the
  entries look on but don't apply until they are removed with − and added again. Run
  `scripts/make-signing-cert.sh` once (it adds a self-signed "Foretype" certificate to
  your login keychain and asks first) and `build-mac.sh` signs with it, so rebuilds keep
  the grants; see `docs/DEVELOPMENT.md`. A bare `mac/.build/release/Foretype` started from
  a terminal uses the terminal's own grant.

## Known limitations (MVP)

- Per-app insertion overrides are in place but every app still defaults to keystrokes;
  entries need testing app by app.
- Live screen capture has been checked in the TextEdit end-to-end test (a development
  build under a parent process with Screen Recording); the bundled app needs its own grant.
- Emoji, autocorrect, the typo gate, the mid-line card and the pixel caret were checked
  live in TextEdit and Chrome (2026-10-21, `docs/MEASUREMENTS.md`). Not yet live: Cursor and
  Windsurf chat labels (VS Code's is checked), text-marker reads, the Google Docs and Arc
  hints, LibreOffice, Mail and Notes.
- The pixel caret (apps without caret geometry) is measured in TextEdit against its
  Accessibility caret, in LibreOffice Writer, in a Chrome chat-composer fixture (also on
  a display above the main one), in the Claude app, in WhatsApp Web in full-screen
  Chrome and in Microsoft Teams (2026-10-29); it is untested in Obsidian and Slack. A caret
  that never blinks (the "prefer non-blinking cursor" Accessibility setting) is found only
  while it is the one thin bar in the field at least a font size tall (the seed detector,
  D55), and a new line's first keystroke can show the card above the field until the caret
  is found there. LibreOffice Writer reported no focused text element for a document opened
  from outside (no clicks or typing were possible in the test), so suggestions there are
  unverified.
- The setup window, the menu and the Custom Instructions window have been checked by
  screenshot (`ftdrive`, 2026-10-20), not by an automated test; saving instructions and the
  personalization submenu were not exercised. The recorder, history and bias are covered by
  unit tests and replays.
- The Settings window's tabs (five then; the eight of today are checked by
  `Foretype --settings-selftest` and by eye on 2026-10-23), deleting a model (and the refusal for the one in use),
  removing an app, resetting statistics, and cancel/resume/discard of a download (from a
  local test server) were checked by screenshot (`ftdrive`, 2026-10-20). Cmd-, and the
  editing shortcuts in Foretype's windows, personalization on/off and the server fields'
  Apply were not exercised there (they would type keystrokes, create a Keychain item or
  start an engine).
- Sparkle updates work end to end with a local feed and a throwaway key
  (`scripts/sparkle-local-test.sh`): the silent install, and with automatic install off the
  menu line, the Settings line and the icon's dot (read back from the app's own report, not
  from a click on the real menu). Notarization and a real feed still need a Developer ID
  certificate, notary credentials and Sparkle keys (`RELEASING.md`). The release workflow
  is an untested template.
- Text from other apps is checked end to end only in TextEdit (`scripts/e2e-context.sh`,
  Accessibility text) and by `--context-selftest` (the pool's rules, fast OCR of a rendered
  window); reading browsers through text markers, Word, Keynote, Preview and Electron apps,
  and the OCR fallback on a live window are untested, as is the Settings ▸ Context never-read
  list beyond rendering. What Foretype Sees was checked live once (TextEdit, a window read
  through Accessibility and its passage in the last prompt) and on made-up data by
  `--context-view-selftest`; Never Read This App and Forget All Now are covered by that
  self-test and the core's unit tests, not by a live click.
- The setup window, Model menu and server dialog have not been exercised in the automated
  tests; the downloader is covered by `--download-selftest` and the server backends by
  replays against a local llama-server.
- Ghost text wraps onto up to two more lines in multi-line fields with nothing written
  below the caret's line; elsewhere (single-line fields, text below) it still stops at the
  field's edge. The layout is checked by `--ghost-selftest`, not yet by eye in an app. The
  wrapped rows start where the field's text starts, measured from a line that fits on one
  row in the host font; a field where no such line was seen yet doesn't wrap.
- The privacy filters recognise secrets by their shape (a prefix, a checksum, a cue word);
  a password that looks like an ordinary word, or a key in an unknown format under 32
  characters, isn't masked. Field labels are matched in English only.
- Word alternatives use Option+1, 2, 3 and 0 on the number row, taken only while their card
  (or, for Option+0, a suggestion) shows; on layouts where those keys type something you
  need, that character can't be typed then: # on a British keyboard is Option+3, and
  Option+2 is a quotation mark on a German one. Press any other key first (the card
  closes) or turn the setting off. The picker's state logic is covered by
  `--alternatives-selftest` (which also renders the card), the core's by unit tests and
  replays; the card has not yet been checked live in an app (`scripts/e2e-alternatives.sh`
  types synthetic keys in TextEdit and waits for the user's go-ahead).

## Licensing

Core and shell: MIT OR Apache-2.0. `compat/apps.json`: CC0-1.0. The catalog models (Qwen3
base, Gemma 4 E2B) are Apache-2.0 and are not bundled. Third-party code and data (llama.cpp,
Sparkle, gemoji, Rust crates, oasst1 excerpts) are listed in
[THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md), which ships in the app with the licence
texts.
