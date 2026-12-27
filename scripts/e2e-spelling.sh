#!/usr/bin/env bash
# End-to-end check of spelling judged by the model (D61) in a new, unsaved TextEdit document:
# fixes while a word is typed and after its space, in English and Hinglish, none on correct
# text, and Esc keeping a word.
#
# Safety as in e2e-textedit.sh: Foretype runs with FORETYPE_ONLY_APPS=com.apple.TextEdit, the
# test waits until the user has been idle for $IDLE seconds, every typing step aborts if focus
# leaves TextEdit, accept keys are pressed only while a fix shows, nothing on screen is captured
# and only the test's own window is closed. It refuses to run beside another Foretype (both
# would take the same keys) or an open TextEdit: it starts TextEdit itself, with TextEdit's own
# spelling correction off for that run only (launch arguments, no setting is changed), and quits
# it again.
#
# Each step prints ok or FAIL; exit 0 = all ok, 1 = a step failed, 3 = focus left TextEdit.
#
# usage: FORETYPE_MODEL=/path/model.gguf scripts/e2e-spelling.sh [outdir]
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="$ROOT/mac/.build/release/Foretype"
DRIVE="$ROOT/build/ftdrive"
OUT="${1:-$ROOT/build/e2e-spelling}"
IDLE="${IDLE:-20}"
mkdir -p "$OUT"
rm -f "$OUT/result.txt"
LOG="$OUT/foretype.log"
[ "$DRIVE" -nt "$ROOT/scripts/ftdrive.swift" ] || swiftc -O "$ROOT/scripts/ftdrive.swift" -o "$DRIVE" || exit 1
: "${FORETYPE_MODEL:?set FORETYPE_MODEL}"
# Empty About You details: a development binary reading the saved ones would make the
# Keychain ask for the login password (the key's access list names the installed app only).
[ -n "${FORETYPE_ABOUT_YOU+set}" ] || export FORETYPE_ABOUT_YOU='{}'

pgrep -x Foretype >/dev/null && { echo "another Foretype is running: quit it first"; exit 1; }
pgrep -x TextEdit >/dev/null && { echo "TextEdit is open: quit it first"; exit 1; }

idle() { ioreg -c IOHIDSystem | awk '/HIDIdleTime/ {printf "%d", $NF/1000000000; exit}'; }
echo "waiting for ${IDLE}s of user inactivity..."
until [ "$(idle)" -ge "$IDLE" ]; do sleep 2; done
echo "user idle; starting at $(date +%T)"

# Appending (>>): otherwise the app writes at its own offset, over the marks added below.
: >"$LOG"
# <false/>, not NO: the app reads this setting as a Boolean object, and NO arrives as a string.
FORETYPE_DEBUG=1 FORETYPE_ONLY_APPS=com.apple.TextEdit FORETYPE_OTHER_APPS=0 FORETYPE_CARET=ax \
  "$BIN" -useScreenContext '<false/>' -personalize NO >>"$LOG" 2>&1 &
FT=$!
# The test's own window, by id: nothing else is ever closed. Not by document name, which macOS
# changes while an unsaved document is being written ("Untitled 2" gets a title from its text).
WIN=""
STARTED=""
cleanup() {
  [ -n "$WIN" ] && osascript -e "tell application \"TextEdit\" to close window id $WIN saving no" >/dev/null 2>&1
  # Quit the TextEdit this test started (it opens a blank document of its own at launch),
  # unless a document holds text or changes: that one isn't the test's.
  [ -n "$STARTED" ] && osascript -e 'if application "TextEdit" is running then tell application "TextEdit"' \
    -e 'repeat with d in documents' -e 'if (text of d) is not "" or modified of d then return' -e 'end repeat' \
    -e 'quit saving no' -e 'end tell' >/dev/null 2>&1
  kill "$FT" 2>/dev/null
}
trap cleanup EXIT
for _ in $(seq 60); do grep -q "engine ready" "$LOG" && break; sleep 0.5; done
grep -q "engine ready" "$LOG" || { echo "engine did not start"; exit 1; }

STARTED=1
open -a TextEdit --args -CorrectSpellingAutomatically NO -NSAutomaticSpellingCorrectionEnabled NO -NSAutomaticTextCompletionEnabled NO -NSAutomaticInlinePredictionEnabled NO
sleep 1.5
WIN=$(osascript -e 'tell application "TextEdit"' -e 'activate' -e 'make new document' \
  -e "set text of document 1 to \"Hi Sam, thanks for the notes from the planning call.\"" \
  -e 'get id of first window whose name is (get name of document 1)' -e 'end tell')
[ -n "$WIN" ] || { echo "no new document"; exit 1; }
[ -n "${WINDOW_BOUNDS:-}" ] && osascript -e "tell application \"TextEdit\" to set bounds of window id $WIN to {$WINDOW_BOUNDS}" >/dev/null
# AppleScript activation can be refused or delayed (cooperative activation, macOS 14+);
# LaunchServices is more reliable. Allow up to 5 s for the first focus check.
open -a TextEdit
for _ in $(seq 25); do [ "$("$DRIVE" front)" = "com.apple.TextEdit" ] && break; sleep 0.2; done
sleep 0.8
front() {
  for _ in 1 2 3 4 5 6 7 8 9 10; do [ "$("$DRIVE" front)" = "com.apple.TextEdit" ] && return 0; sleep 0.2; done
  echo "ABORT: focus left TextEdit for $("$DRIVE" front)"; exit 3
}
mark() { echo "=== $1" >>"$LOG"; echo "=== $1"; }
text() { osascript -e "tell application \"TextEdit\" to get text of document of window id $WIN"; }
FAILED=0
check() { # check NAME COMMAND...: ok when the command succeeds
  local name="$1"; shift
  if "$@"; then echo "    ok: $name"; else echo "    FAIL: $name"; FAILED=1; fi
}
# The log since the last mark, and the state of the last suggestion event. (Esc and taking a
# whole suggestion hide it without such an event: look for their own lines.)
since_mark() { awk '/^=== /{s=""; next} {s=s $0 "\n"} END {printf "%s", s}' "$LOG"; }
shown() { grep -E "show=[a-z]+" "$LOG" | tail -1 | grep -qv "show=hidden"; }
wait_shown() { for _ in 1 2 3 4 5 6 7 8 9 10; do shown && return 0; sleep 0.2; done; return 1; }
ends() { case "$(text; echo .)" in *"$1"$'\n'.) return 0 ;; esac; echo "      document ends: $(text | tail -c 60 | cat -vet)"; return 1; }
silent() { logged "show=hidden" && ! since_mark | grep -E "show=[a-z]+" | grep -qv "show=hidden"; }
logged() { since_mark | grep -q "$1"; }
# take KEY...: presses accept keys, each only while a suggestion shows.
take() {
  local k
  for k in "$@"; do wait_shown || return 1; front; "$DRIVE" key "$k"; sleep 0.8; done
}
fixing() { grep -E "show=[a-z]+" "$LOG" | tail -1 | grep -E " autocorrect .*$1" | grep -qv "show=hidden"; }
# fix WORD: Tab, once the fix to WORD shows.
fix() {
  for _ in $(seq 12); do fixing "$1" && break; sleep 0.2; done
  fixing "$1" || { echo "      last: $(grep -E 'show=' "$LOG" | tail -1 | cut -c1-200)"; return 1; }
  front; "$DRIVE" key tab; sleep 0.8
}
no_fix() { ! since_mark | grep -E " autocorrect " | grep -v "show=hidden" | grep .; }
type() { front; "$DRIVE" type "$1" 110 || exit 3; }
front; "$DRIVE" key cmd-down; sleep 0.6

mark "1 a word being typed"
type " I will recie"
check "the fix shows and Tab was pressed" fix receive
check "the word is fixed" ends "I will receive"
mark "2 a word just finished, by what fits"
type " it soon. I am not sure wich "
check "the fix shows and Tab was pressed" fix which
check "which, not with" ends "not sure which "
mark "3 a letter too many"
type "one. Can we meet tommor"
check "tomorrow shows and Tab was pressed" fix tomorrow
check "the word is fixed" ends "Can we meet tomorrow"
mark "4 correct text gets no fix"
type " after lunch? I would like to go over the second report with you."
sleep 1.0; check "no fix on correct words" no_fix
mark "5 Esc keeps the word"
type " Keep the two invoices seperate "
for _ in $(seq 12); do fixing separate && break; sleep 0.2; done
check "the fix shows" fixing separate
front; "$DRIVE" key esc; sleep 5.6
mark "5b asked no more"
type "for now, seperate "
sleep 1.0; check "no fix for the kept word" no_fix
check "the word stands" ends "seperate for now, seperate "
mark "6 correct Hinglish gets no fix"
type "please. Yaar kal office aana tha, lekin kaam bahut hai."
sleep 1.0; check "no fix on correct Hinglish" no_fix
mark "7 a slip in Hinglish"
type " Mujhe abhi kuch nhai "
check "the fix shows and Tab was pressed" fix nahi
check "nahi, not Thai" ends "Mujhe abhi kuch nahi "

text >"$OUT/result.txt"
echo "--- document:"; cat "$OUT/result.txt"
echo "--- fixes:"; grep -E "^===| autocorrect " "$LOG" | cut -c1-200
[ "$FAILED" = 0 ] && echo "Spelling test passed" || { echo "Spelling test FAILED"; exit 1; }
