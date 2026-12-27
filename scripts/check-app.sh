#!/usr/bin/env bash
#
# Starts the built app and checks that it works: the native side applies the
# saved settings and loads the page of the saved provider, and the interface
# loads the settings through a native command and shows that page. After a quiet
# start, as at login, the page has to wait until the window is opened.
#
# Nothing else finds a build that cannot start. The tests never load the
# interface into the app, and only a signed app has the hardened runtime.
#
# Quit Prompter before you run it, because only one instance can be open. The
# app gets its own home folder, so it does not touch your settings.
#
# With --hands-on, it also uses the app as a person would: it closes a message,
# opens a dialog, switches the provider, closes the window and comes back, also
# in full screen, captures text from other apps, and quits. That takes over the
# keyboard and replaces what you copied, so use it where nobody is working. The
# program that runs it needs the Accessibility permission, which GitHub's
# machines have, and hands it down to the app.
set -euo pipefail

USAGE="Usage: check-app.sh <path to Prompter.app> [--hands-on]"
APP="${1:?$USAGE}"
PART="${2:-}"
if [[ -n "$PART" && "$PART" != "--hands-on" ]]; then
  echo "$USAGE" >&2
  exit 2
fi
SECONDS_TO_START=120
SECONDS_TO_SETTLE=5
SECONDS_TO_REACT=60

output="$(mktemp)"
script_error="$(mktemp)"
home="$(mktemp -d)"
pid=""
textedit=""

stop_app() {
  if [[ -n "$pid" ]]; then
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    pid=""
  fi
}

clean_up() {
  if [[ -n "$textedit" ]]; then
    kill -CONT "$textedit" 2>/dev/null || true
  fi
  stop_app
  # WebKit can still be writing to the home folder, which is no reason to fail.
  rm -rf "$output" "$script_error" "$home" || true
}
trap clean_up EXIT

fail() {
  echo "$1" >&2
  echo "Output of the app:" >&2
  cat "$output" >&2
  exit 1
}

check_running() {
  kill -0 "$pid" 2>/dev/null || fail "The app ended $1."
  if grep -q "event=unrecoverable_panic" "$output"; then
    fail "The app panicked $1."
  fi
}

signature="$(codesign --display --verbose "$APP" 2>&1 || true)"
if ! [[ "$signature" =~ flags=[^[:space:]]*runtime ]]; then
  fail "The app is not signed with the hardened runtime: $signature"
fi

# The New chat setting cannot be read, so the interface starts with a message.
settings="$home/Library/Application Support/app.prompter.desktop"
mkdir -p "$settings"
cat >"$settings/settings.json" <<'JSON'
{
  "theme": "dark",
  "provider": "gemini",
  "windowFrame": "1100x800@40,60",
  "quickCaptureShortcut": "alt+super+KeyJ",
  "newChatOverrides": "damaged"
}
JSON

start_app() {
  # Emptied here, because the app does it too late for the first look into it.
  : >"$output"
  HOME="$home" "$APP/Contents/MacOS/prompter" "$@" >"$output" 2>&1 &
  pid=$!
}

app_logged() {
  grep -qF "$1" "$output"
}

expect_entry() {
  local deadline=$((SECONDS + SECONDS_TO_START))
  until app_logged "$1"; do
    check_running "before it logged '$1'"
    ((SECONDS < deadline)) || fail "The app did not log '$1' in time."
    sleep 1
  done
}

expect_pages() {
  local pages
  pages="$(grep -c "event=provider_pane_created" "$output" || true)"
  [[ "$pages" == "$1" ]] || fail "The app loaded $pages provider pages $2, and not $1."
}

start_app --prompter-background
expect_entry "event=startup mode=background window=hidden"
expect_entry "event=settings_loaded session_id=1 recovered=false"
sleep "$SECONDS_TO_SETTLE"
# If it had ended, the next line would start one that uses your own settings.
check_running "during its quiet start"
expect_pages 0 "before anybody opened its window"
open "$APP" # like a click in the Dock
expect_entry "event=provider_pane_shown provider=gemini"
stop_app

start_app
expect_entry "event=appearance_applied theme=Some(Dark)"
expect_entry "event=window_frame_restore outcome=success"
expect_entry "accelerator=alt+super+KeyJ"
expect_entry "event=provider_preloaded provider=gemini"
expect_entry "event=settings_loaded session_id=1 recovered=false"
expect_entry "event=provider_pane_shown provider=gemini"
sleep "$SECONDS_TO_SETTLE"
check_running "right after it started"
expect_pages 1 "at its start"

echo "The app started, used its saved settings and showed the saved provider."
[[ "$PART" == "--hands-on" ]] || exit 0

# Runs a line of AppleScript. What goes wrong shows up when the check fails.
tell() {
  osascript -e "tell application \"$1\" to $2" 2>"$script_error"
}

press() {
  tell "System Events" "$1" >/dev/null
}

wait_until() {
  local what="$1" deadline=$((SECONDS + SECONDS_TO_REACT))
  shift
  until "$@"; do
    check_running "before this was true: $what"
    ((SECONDS < deadline)) || fail "This never became true: $what. $(situation)"
    sleep 0.5
  done
}

situation() {
  echo "AppleScript: $(cat "$script_error") In front: $(in_front). Clipboard: $(pbpaste). Keys held: $(held_keys). Interface and pages: $(place_of "every group of $window"). Room for a page: $(place_of "$room")"
}

in_front() {
  tell "System Events" 'get name of first process whose frontmost is true'
}

# The modifier keys that macOS takes for pressed, as one number.
held_keys() {
  osascript -l JavaScript -e 'ObjC.import("AppKit"); $.NSEvent.modifierFlags & 0x1e0000' 2>&1
}

bring_to_front() {
  tell "System Events" "set frontmost of process \"$1\" to true" >/dev/null
  [[ "$(in_front)" == "$1" ]]
}

selection_in_textedit() {
  tell "System Events" 'get value of attribute "AXSelectedText" of text area 1 of scroll area 1 of window 1 of process "TextEdit"' ||
    echo "unknown"
}

select_everything() {
  bring_to_front TextEdit || return 1
  press 'keystroke "a" using command down'
  [[ "$(selection_in_textedit)" == "$SELECTED" ]]
}

select_nothing() {
  bring_to_front TextEdit || return 1
  press 'key code 124' # the right arrow
  [[ -z "$(selection_in_textedit)" ]]
}

finder_selects_the_file() {
  bring_to_front Finder || return 1
  [[ "$(tell Finder 'get name of item 1 of (get selection)')" == "note.txt" ]]
}

nothing_is_left_behind() {
  [[ "$(pbpaste)" == "$COPIED" ]] || fail "The capture left this on the clipboard: $(pbpaste)"
  [[ "$(held_keys)" == 0 ]] || fail "The capture left keys pressed: $(held_keys)"
}

# Presses ⌥⌘J, the shortcut in the settings above.
expect_capture() {
  captures=$((captures + 1))
  local entry="event=capture_completed request_id=capture-$captures "
  press 'key code 38 using {option down, command down}' ||
    fail "The shortcut could not be pressed: $(cat "$script_error")"
  wait_until "capture $captures has ended" app_logged "$entry"
  [[ "$(grep -F "$entry" "$output")" == *"$1"* ]] ||
    fail "Capture $captures should have ended with $1. $(situation)"
  nothing_is_left_behind
}

# The provider's page is a view of its own above the interface, which leaves room
# for it. This is how macOS describes both to a screen reader.
prompter="(first process whose unix id is $pid)"
window="window 1 of $prompter"
page="group 2 of $window"
interface="UI element 1 of scroll area 1 of group 1 of group 1 of $window"
sidebar="group 1 of $interface"
workspace="group 2 of $interface"
room="group 2 of group 1 of $workspace"
message="group 3 of $workspace"

place_of() {
  tell "System Events" "get {position, size} of $1"
}

pages_shown() {
  local views
  views="$(tell "System Events" "count groups of $window")" && echo $((views - 1))
}

no_page_is_shown() {
  [[ "$(pages_shown)" == 0 ]]
}

# Only one page may be there, and not in the place given.
page_fills_its_room() {
  local place
  [[ "$(pages_shown)" == 1 ]] && place="$(place_of "$page")" &&
    [[ "$place" != "${1:-}" && "$place" == "$(place_of "$room")" ]]
}

prompter_is_in_front() {
  [[ "$(tell "System Events" 'get unix id of first process whose frontmost is true')" == "$pid" ]]
}

# Closing the window hides the whole app, so this asks for the app and not for
# its window.
prompter_visibility_is() {
  [[ "$(tell "System Events" "get visible of $prompter")" == "$1" ]]
}

# As ⌘Tab does it. A click in the Dock would also tell the app about it.
bring_prompter_to_front() {
  tell "System Events" "set frontmost of $prompter to true" >/dev/null
  prompter_is_in_front && prompter_visibility_is true
}

# Presses keys until they have worked. AppleScript can fail once, and another
# app can be in front at that moment.
press_until() {
  local keys="$1"
  shift
  "$@" && return
  prompter_is_in_front && press "$keys"
  sleep 0.5
  "$@"
}

close_window() {
  wait_until "⌘W has closed the window" \
    press_until 'keystroke "w" using command down' prompter_visibility_is false
}

is_in_full_screen() {
  [[ "$(tell "System Events" "get value of attribute \"AXFullScreen\" of $window")" == true ]]
}

# As the green button does it.
go_into_full_screen() {
  wait_until "Prompter is in front" bring_prompter_to_front
  press "set value of attribute \"AXFullScreen\" of $window to true" ||
    fail "The window did not go into full screen: $(cat "$script_error")"
  wait_until "the window is in full screen" is_in_full_screen
  sleep "$SECONDS_TO_SETTLE"
}

window_is_at() {
  [[ "$(place_of "$window")" == "$1" ]]
}

saved_frame() {
  plutil -extract windowFrame raw "$settings/settings.json"
}

expect_saved_frame() {
  [[ "$(saved_frame)" == "$1" ]] || fail "Prompter saved the frame $(saved_frame) $2, and not $1."
}

# Copying works only if Prompter's text box has the keyboard.
text_box_holds() {
  prompter_is_in_front || return 1
  press 'keystroke "a" using command down'
  press 'keystroke "c" using command down'
  sleep 0.5
  [[ "$(pbpaste)" == "$1" ]]
}

expect_text() {
  wait_until "Prompter's text box has the keyboard and holds '$1'" text_box_holds "$1"
  printf '%s' "$COPIED" | pbcopy
}

wait_until "the page fills its room" page_fills_its_room
place="$(place_of "$page")" ||
  fail "The place of the page is unknown: $(cat "$script_error")"

# Closing the message changes the layout, but not the window.
press "click button \"Close message\" of $message" ||
  fail "The message could not be closed: $(cat "$script_error")"
wait_until "the page has taken over the room of the message" page_fills_its_room "$place"
echo "The page followed the layout of the interface, from $place to $(place_of "$page")."

# The page would cover the dialog, because it always lies above the interface.
press "click button \"Settings\" of $sidebar" ||
  fail "The settings could not be opened: $(cat "$script_error")"
wait_until "the page has made way for a dialog" no_page_is_shown
sleep "$SECONDS_TO_SETTLE"
wait_until "the page stays away from the dialog" no_page_is_shown
wait_until "Escape has brought the page back" \
  press_until 'key code 53' page_fills_its_room

wait_until "⌘1 has opened ChatGPT's page" press_until \
  'keystroke "1" using command down' \
  app_logged "event=provider_pane_shown provider=chatgpt"
wait_until "ChatGPT's page has taken the place of Gemini's" page_fills_its_room
echo "The page made way for a dialog and for the page of another provider."
sleep "$SECONDS_TO_SETTLE"

close_window
wait_until "Prompter is in front again" bring_prompter_to_front
wait_until "the page has come back with the window" page_fills_its_room
echo "The page came back with the window."

# In full screen, an app cannot be hidden for sure. So ⌘H does nothing there, as
# in every other app, and a window that is closed leaves full screen first.
place="$(place_of "$window")" ||
  fail "The place of the window is unknown: $(cat "$script_error")"
frame="$(saved_frame)" || fail "Prompter has not saved the frame of its window: $frame"
go_into_full_screen
press 'keystroke "h" using command down' || fail "⌘H could not be pressed: $(cat "$script_error")"
sleep "$SECONDS_TO_SETTLE"
prompter_is_in_front || fail "⌘H has taken the keyboard from the window in full screen. $(situation)"
close_window
sleep "$SECONDS_TO_SETTLE"
expect_saved_frame "$frame" "when it was closed in full screen"
wait_until "Prompter is in front again" bring_prompter_to_front
wait_until "the window is back at $place" window_is_at "$place"
wait_until "the page is back in the window" page_fills_its_room
echo "The window left full screen to be closed, and came back at $place."

wait_until "⌘H works again" \
  press_until 'keystroke "h" using command down' prompter_visibility_is false
wait_until "Prompter is in front again" bring_prompter_to_front
wait_until "the page is back in the window" page_fills_its_room
echo "⌘H did nothing in full screen, and hid the app outside it."

SELECTED="Selected in another app"
COPIED="Copied before the capture"
captures=0

[[ "$(grep "event=shortcut_registration" "$output")" == *"state=Registered "*"permission=Granted accessibility=Granted"* ]] ||
  fail "Quick Capture has no shortcut or no permission."

printf '%s' "$SELECTED" >"$home/note.txt"
printf '%s' "$COPIED" | pbcopy
open -a TextEdit "$home/note.txt"

# TextEdit publishes its selected text.
wait_until "the text in TextEdit is selected" select_everything
expect_capture "outcome=success"
expect_text "$SELECTED"

# Without a selection, Prompter presses ⌘C and waits in vain.
wait_until "nothing in TextEdit is selected" select_nothing
expect_capture "code=CopyTimedOut"

# Prompter often waits with its window closed.
close_window

# The Finder publishes no selected text, so this one has to be copied.
open -R "$home/note.txt"
wait_until "the Finder has selected the file" finder_selects_the_file
expect_capture "outcome=success"
expect_text "note.txt"
wait_until "the page is back in the window" page_fills_its_room

# Prompter is in front now, with the text in its own text box selected.
expect_capture "outcome=success"
expect_text "note.txt"

# An app that hangs would carry out a ⌘C later, when nobody restores the
# clipboard any more.
wait_until "the text in TextEdit is selected again" select_everything
textedit="$(pgrep -x TextEdit)"
kill -STOP "$textedit"
expect_capture "code=AppNotResponding"
kill -CONT "$textedit"
sleep "$SECONDS_TO_SETTLE"
nothing_is_left_behind

grep -o "event=capture_completed.*" "$output"
echo "Quick Capture worked with TextEdit, the Finder and Prompter itself, and left nothing behind."

go_into_full_screen
press 'keystroke "q" using command down' || fail "⌘Q could not be pressed: $(cat "$script_error")"
deadline=$((SECONDS + SECONDS_TO_REACT))
while kill -0 "$pid" 2>/dev/null; do
  ((SECONDS < deadline)) || fail "The app did not quit in full screen. $(situation)"
  sleep 0.5
done
expect_saved_frame "$frame" "when it was quit in full screen"
echo "The app quit in full screen and kept the frame $frame."
