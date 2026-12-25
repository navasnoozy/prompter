#!/usr/bin/env bash
#
# Starts the built app and checks that it works: the interface loads its
# settings through a native command, and a provider pane is created.
#
# Only this finds a wrong content policy, capability or entitlement. The tests
# never load the interface, and only a signed app has the hardened runtime.
#
# Quit Prompter before you run it, because only one instance can be open.
set -euo pipefail

APP="${1:?Usage: check-app-starts.sh <path to Prompter.app>}"
SECONDS_TO_START=120
SECONDS_TO_SETTLE=5

output="$(mktemp)"
pid=""

stop_app() {
  if [[ -n "$pid" ]]; then
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
  fi
  rm -f "$output"
}
trap stop_app EXIT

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

signature="$(codesign --display --verbose "$APP" 2>&1)"
if ! [[ "$signature" =~ flags=[^[:space:]]*runtime ]]; then
  fail "The app is not signed with the hardened runtime: $signature"
fi

"$APP/Contents/MacOS/prompter" >"$output" 2>&1 &
pid=$!

for event in settings_loaded provider_pane_created; do
  until grep -q "event=$event" "$output"; do
    check_running "before it logged $event"
    ((SECONDS < SECONDS_TO_START)) || fail "The app did not log $event in time."
    sleep 1
  done
done

sleep "$SECONDS_TO_SETTLE"
check_running "right after it started"

echo "The app started, loaded its settings and opened a provider pane."
