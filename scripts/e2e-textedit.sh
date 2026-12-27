#!/usr/bin/env bash
# End-to-end smoke test in a new, unsaved TextEdit document.
#
# Safety: Foretype runs with FORETYPE_ONLY_APPS=com.apple.TextEdit (no other app is read or
# intercepted), the test waits until the user has been idle for $IDLE seconds before taking
# focus, and every typing step aborts if focus leaves TextEdit. A key that takes a suggestion
# is pressed only while one shows. The screen is not captured: a development binary started
# from a terminal or an agent makes macOS ask about screen recording in that program's name,
# and the dialog takes focus.
#
# Each step prints ok or FAIL; exit 0 = all ok, 1 = a step failed, 3 = focus left TextEdit.
#
# usage: FORETYPE_MODEL=/path/model.gguf scripts/e2e-textedit.sh [outdir]
#        SHOTS=1 also saves screenshots of the document window (captures the screen).
#        WINDOW_BOUNDS=LEFT,TOP,RIGHT,BOTTOM puts the document window there (global points,
#        top-left origin), e.g. on a display above the main one (negative values).
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="$ROOT/mac/.build/release/Foretype"
DRIVE="$ROOT/build/ftdrive"
OUT="${1:-$ROOT/build/e2e}"
IDLE="${IDLE:-20}"
FIXTURE="$ROOT/scripts/fixtures/email.txt"
mkdir -p "$OUT"
rm -f "$OUT/result.txt"
LOG="$OUT/foretype.log"
[ "$DRIVE" -nt "$ROOT/scripts/ftdrive.swift" ] || swiftc -O "$ROOT/scripts/ftdrive.swift" -o "$DRIVE" || exit 1
: "${FORETYPE_MODEL:?set FORETYPE_MODEL}"
# Empty About You details: a development binary reading the saved ones would make the
# Keychain ask for the login password (the key's access list names the installed app only).
[ -n "${FORETYPE_ABOUT_YOU+set}" ] || export FORETYPE_ABOUT_YOU='{}'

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
cleanup() {
  [ -n "$WIN" ] && osascript -e "tell application \"TextEdit\" to close window id $WIN saving no" >/dev/null 2>&1
  kill "$FT" 2>/dev/null
}
trap cleanup EXIT
for _ in $(seq 60); do grep -q "engine ready" "$LOG" && break; sleep 0.5; done
grep -q "engine ready" "$LOG" || { echo "engine did not start"; exit 1; }

WIN=$(osascript -e 'tell application "TextEdit"' -e 'activate' -e 'make new document' \
  -e "set text of document 1 to (read POSIX file \"$FIXTURE\" as «class utf8»)" \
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
shot() {
  [ "${SHOTS:-0}" = 1 ] || return 0
  local b; b=$(osascript -e 'tell application "TextEdit" to get bounds of window id '"$WIN" | tr -d ' ')
  IFS=, read -r x1 y1 x2 y2 <<<"$b"
  screencapture -x -R"$x1,$y1,$((x2 - x1)),$((y2 - y1))" "$OUT/$1.png" 2>/dev/null || true
}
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
front; "$DRIVE" key cmd-down; sleep 0.6

# The email's own phrase, so the next words are near certain with any model and pass the
# confidence gate (D59): " side for two weeks".
mark "1 type, wait for suggestion"
front; "$DRIVE" type " I am happy to run both systems side by" 110 || exit 3
sleep 1.0; check "a suggestion shows" wait_shown; shot 1-suggestion
mark "2 Tab twice (next word x2)"
check "Tab took a word, twice" take tab tab; shot 2-after-tabs
check "the document has both words" ends "side by side for"
mark "3 accept all"
check "the key above Tab was pressed on a suggestion" take accept-all
check "it took the rest" logged "accept all"
mark "4 mid-word completion"
front; "$DRIVE" type " Thanks again for the no" 110 || exit 3
sleep 1.0; shot 4-midword
check "Tab was pressed on a suggestion" take tab
check "it finished the word" ends "Thanks again for the notes,"
mark "5 Esc dismisses, then Tab is a real Tab"
front; "$DRIVE" type " Let me" 110 || exit 3
sleep 1.0; check "a suggestion shows" wait_shown
front; "$DRIVE" key esc; sleep 0.5; check "Esc dismissed it" logged "Esc: field paused"
front; "$DRIVE" key tab; sleep 0.6
check "Tab typed a tab" ends $'Let me\t'
# Esc's default (Settings ▸ Typing) keeps the field quiet for 5 s: "dismissed", no suggestion.
mark "5b typing within the Esc pause gets no suggestion"
front; "$DRIVE" type " know" 110 || exit 3
sleep 1.0; check "nothing showed" silent; shot 5b-esc-pause
mark "6 after the pause, Option+Tab passes a real Tab"
sleep 4.0; front; "$DRIVE" type " if" 110 || exit 3
sleep 1.0; check "a suggestion shows again" wait_shown
front; "$DRIVE" key opt-tab; sleep 0.6
check "Option+Tab typed a tab" ends $'if\t'

text >"$OUT/result.txt"
# Extra or missing characters would also show up here: a key pressed on the real keyboard does it.
check "the typed text is intact" grep -qF " Thanks again for the notes, Let me"$'\t'" know if"$'\t' "$OUT/result.txt"
check "the first line is intact" grep -qF "last spring. I am happy to run both systems side by side for" "$OUT/result.txt"
echo "--- document tail:"; tail -c 200 "$OUT/result.txt" | cat -vet
echo "--- foretype events:"; grep -E "^\[ |^===" "$LOG" | grep -v " pending" | tail -60
[ "$FAILED" = 0 ] && echo "TextEdit test passed" || { echo "TextEdit test FAILED"; exit 1; }
