#!/usr/bin/env bash
#
# Reports what the built app needs: disk space, the time to start, and the
# memory and processor time of its processes with the window open and closed.
#
# Only the size has a limit, because it is the same on every Mac. Compare times
# and memory only with numbers from the same machine. The report names it with
# its cores: from four on, WebKit draws in a process of its own (macOS 14).
#
# Quit Prompter before you run it. The app gets its own home folder, so it does
# not touch your settings. The program that runs the script needs the
# Accessibility permission to close the window. GitHub's machines have it.
set -euo pipefail

APP="${1:?Usage: measure-app.sh <path to Prompter.app>}"
LARGEST_SIZE_MB=9
STARTS=5
SECONDS_TO_START=60
SECONDS_TO_SETTLE=15
SECONDS_TO_MEASURE=10

home="$(mktemp -d)"
output="$home/output.txt"
pid=""

stop_app() {
  if [[ -n "$pid" ]]; then
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    pid=""
  fi
}
# WebKit can still be writing to the home folder, which is no reason to fail.
trap 'stop_app; rm -rf "$home" || true' EXIT

# Puts before each line that the app logs how many milliseconds have passed.
start_app() {
  : >"$output"
  started="$(perl -MTime::HiRes=time -e 'print time')"
  HOME="$home" "$APP/Contents/MacOS/prompter" > >(
    perl -MTime::HiRes=time -pe \
      "BEGIN { \$| = 1 } printf '%d ', (time - $started) * 1000" >"$output"
  ) 2>&1 &
  pid=$!
}

wait_for() {
  local deadline=$((SECONDS + SECONDS_TO_START))
  until grep -qF "$1" "$output"; do
    if ((SECONDS >= deadline)) || ! kill -0 "$pid" 2>/dev/null; then
      echo "The app did not log '$1'. Output of the app:" >&2
      cat "$output" >&2
      exit 1
    fi
    sleep 0.1
  done
}

milliseconds_until() {
  awk -v entry="$1" 'index($0, entry) { print $1; exit }' "$output"
}

median() {
  sort -n | awk 'NF { values[++count] = $1 } END { print values[int((count + 1) / 2)] }'
}

# WebKit runs each page and the network in processes of their own. macOS starts
# them for the app and lists them with it, those that do not run with a 0.
helpers() {
  launchctl print "pid/$pid" | awk '
    $1 == "services" { listed = 1; next }
    $1 == "}" { listed = 0 }
    listed && $1 > 0 { print $1 }
  '
}

# Memory as Activity Monitor shows it, and the share of one processor core.
processes() {
  local flags=(-pid "$pid") id memory processor
  for id in $(helpers); do
    flags+=(-pid "$id")
  done
  echo "| $1 | Memory | Processor |"
  echo "| --- | ---: | ---: |"
  # The first sample has no time to compare with yet.
  top -l 2 -s "$SECONDS_TO_MEASURE" "${flags[@]}" -stats pid,mem,cpu |
    awk '/^PID/ { sample += 1; next } sample == 2' | tr -d '+-' | sort -n |
    while read -r id memory processor; do
      echo "| $(basename "$(ps -o comm= -p "$id")") | $memory | $processor % |"
    done
}

pane=""
settings=""
shown=""
for ((start = 1; start <= STARTS; start++)); do
  stop_app
  sleep 2
  start_app
  wait_for "event=provider_pane_shown"
  pane+="$(milliseconds_until "event=provider_pane_created")"$'\n'
  settings+="$(milliseconds_until "event=settings_loaded")"$'\n'
  shown+="$(milliseconds_until "event=provider_pane_shown")"$'\n'
  sleep 2
done

sleep "$SECONDS_TO_SETTLE"
open="$(processes "Window open")"
# The button, because a key press would reach whatever app is in front.
osascript -e "tell application \"System Events\" to click (first button of window 1 of (first process whose unix id is $pid) whose subrole is \"AXCloseButton\")" >/dev/null
wait_for "event=red_close action=hide outcome=success"
sleep "$SECONDS_TO_SETTLE"
closed="$(processes "Window closed")"
machine="macOS $(sw_vers -productVersion), $(sysctl -n machdep.cpu.brand_string), $(sysctl -n hw.physicalcpu) cores"
size="$(du -sk "$APP" | awk '{ printf "%.1f", $1 / 1024 }')"
pane="$(median <<<"$pane")"
settings="$(median <<<"$settings")"
shown="$(median <<<"$shown")"

# GitHub shows this file on the page of the run.
tee -a "${GITHUB_STEP_SUMMARY:-/dev/null}" <<REPORT
### What the app needs

- Disk space: $size MB, at most $LARGEST_SIZE_MB MB
- Time until the provider pane is set up, with its page loading: $pane ms
- Time until the interface has its settings: $settings ms
- Time until the provider page is in its place: $shown ms

Each time is the median of $STARTS starts. Machine: $machine.

$open

$closed
REPORT

if awk "BEGIN { exit !($size > $LARGEST_SIZE_MB) }"; then
  echo "The app is larger than $LARGEST_SIZE_MB MB. Find out what made it grow." >&2
  exit 1
fi
