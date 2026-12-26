#!/usr/bin/env bash
#
# Reports what the built app needs on a Mac: disk space, the time to start and
# what it is spent on, and the memory and processor time of its processes while
# its window is open and after it is closed.
#
# It takes over the keyboard and starts the app with a home folder of its own.
# Use it where nobody is working, and quit Prompter first.
set -uo pipefail

APP="${1:?Usage: measure-app.sh <path to Prompter.app>}"
BINARY="$APP/Contents/MacOS/prompter"

home="$(mktemp -d)"
output="$home/output.txt"
system_log="$home/system.txt"
pid=""
log_pid=""
trap 'for p in "$pid" "$log_pid"; do [[ -n "$p" ]] && kill "$p" 2>/dev/null; done; rm -rf "$home"' EXIT

now() { perl -MTime::HiRes=time -e 'printf "%.3f", time'; }

# WebKit runs every page, the network and the drawing in processes of its own.
# They belong to launchd, so the ones of Prompter are those that are new.
web_processes() { pgrep -f 'com\.apple\.WebKit\.(WebContent|GPU|Networking)' | sort -n; }
others="$(web_processes)"
own_processes() { echo "$pid"; comm -13 <(sort <<<"$others") <(web_processes | sort) | sort -n; }
pages() { for p in $(own_processes); do [[ "$(ps -o comm= -p "$p")" == *WebContent ]] && echo "$p"; done; }

cpu_seconds() { ps -o time= -p "$1" 2>/dev/null | awk -F: '{ s = 0; for (i = 1; i <= NF; i++) s = s * 60 + $i; print s }'; }

start_app() {
  : >"$output"
  LAUNCHED="$(now)"
  export LAUNCHED
  HOME="$home" "$BINARY" > >(perl -MTime::HiRes=time -ne 'BEGIN { $| = 1 } printf "%6d ms  %s", (time - $ENV{LAUNCHED}) * 1000, $_' >"$output") 2>&1 &
  pid=$!
}

stop_app() { kill "$pid"; wait "$pid" 2>/dev/null; pid=""; sleep 2; }

wait_for() {
  local deadline=$((SECONDS + ${2:-60}))
  until grep -qF "$1" "$output"; do
    ((SECONDS < deadline)) || { echo "!! '$1' did not come"; return 1; }
    sleep 0.2
  done
}

# Memory as Activity Monitor shows it, and the processor time of `$2` seconds.
report() {
  local list before after p
  list="$(own_processes)"
  echo "== $1 (processor time during $2 s)"
  before="$(for p in $list; do echo "$p $(cpu_seconds "$p")"; done)"
  sleep "$2"
  local flags=()
  for p in $list; do flags+=(-pid "$p"); done
  top -l 1 "${flags[@]}" -stats pid,mem,th,idlew,state 2>/dev/null | awk '/^PID/ { t = 1; next } t' | sort -n |
    while read -r p mem threads wakeups state; do
      after="$(cpu_seconds "$p")"
      awk -v p="$p" -v a="${after:-0}" -v b="$(awk -v p="$p" '$1 == p { print $2 }' <<<"$before")" -v m="$mem" -v t="$threads" -v w="$wakeups" -v s="$state" -v n="$(basename "$(ps -o comm= -p "$p")")" \
        'BEGIN { printf "  %6d  %8s  %4s threads  %6.2f s now  %7.2f s in all  %8s wakeups  %s, %s\n", p, m, t, a - b, a, w, n, s }'
    done
}

press() { osascript -e "tell application \"System Events\" to $1" 2>&1; }

# A file that is too long to read in the log of a run, packed into a few lines.
pack() {
  echo "== packed $1 ($(wc -c <"$2" | tr -d ' ') bytes)"
  gzip -9c "$2" | base64 | tr -d '\n' | fold -w 4000
  echo; echo "== end of $1"
}

echo "== Machine"
sw_vers -productVersion; sysctl -n hw.ncpu hw.memsize machdep.cpu.brand_string | tr '\n' ' '; echo

echo "== Size"
du -sk "$APP" | awk '{ printf "  app      %8.1f MB\n", $1 / 1024 }'
stat -f '%z %N' "$APP"/../../dmg/*.dmg "$BINARY" "$APP"/Contents/Resources/* 2>/dev/null | awk '{ n = split($2, part, "/"); printf "  %8.2f MB  %s\n", $1 / 1048576, part[n] }'
for arch in arm64 x86_64; do
  lipo "$BINARY" -thin "$arch" -output "$home/$arch"
  echo "  $arch: $(stat -f %z "$home/$arch") bytes  $(size -m "$home/$arch" | awk '/^Segment/ && !/PAGEZERO/ { printf "%s %s  ", $2, $3 }')"
done

echo "== Start, five times, the first one with an empty home folder"
for _ in 1 2 3 4 5; do
  start_app
  wait_for "event=provider_pane_created"
  grep -E "event=(activation source=startup|settings_loaded|provider_pane_created)" "$output" | awk '{ printf "  %5s ms", $1; for (i = 3; i <= NF; i++) if ($i ~ /event=/) printf "  %s", substr($i, index($i, "event=")) } END { print "" }'
  sleep 3; stop_app
done

echo "== One start in detail"
sudo -n log stream --level debug --style compact --predicate 'subsystem == "com.apple.WebKit"' >"$system_log" 2>&1 &
log_pid=$!
sudo -n spindump -notarget 8 10 -timeline -o "$home/spindump.txt" >"$home/spindump.log" 2>&1 &
recorder=$!
sleep 2
start_app
echo "  started at $LAUNCHED"
wait_for "event=provider_pane_created"
wait "$recorder"
cat "$home/spindump.log"; ls -l "$home" | awk '{ print "  " $5, $9 }'
sed -n '1,30p' "$home/spindump.txt"; grep '^Process:' "$home/spindump.txt" | wc -l
awk '/^Process: / { on = /prompter|WebKit|WindowServer|tccd|launchservicesd|runningboardd|coreservicesd/; seen = 1 } on || !seen' "$home/spindump.txt" >"$home/threads.txt"
pack threads "$home/threads.txt"
{
  awk '{ printf "%6d  %-22s %s\n", $1, "Prompter", substr($0, index($0, "][INFO] ") + 8, 150) }' "$output"
  perl -MPOSIX=mktime -ne '
    next unless /^(\d+)-(\d+)-(\d+) (\d+):(\d+):(\d+)\.(\d+)\s+\S+\s+(\S+?)\[(\d+):\w+\]\s+(.*)/;
    my $time = mktime($6, $5, $4, $3, $2 - 1, $1 - 1900) + "0.$7"; my $since = ($time - $ENV{LAUNCHED}) * 1000;
    next if $since < 0 or $since > 7000;
    my ($name, $id, $text) = ($8, $9, $10); $name =~ s/com\.apple\.//; $text =~ s/0x[0-9a-f]+ - //; $text =~ s/com\.apple\.WebKit://;
    printf "%6d  %-22s %.260s\n", $since, "$name $id", $text;' "$system_log"
} | sort -n >"$home/events.txt"
pack events "$home/events.txt"
stop_app

echo "== The app's own process during a start, one sample per millisecond"
start_app
sudo -n sample "$pid" 4 1 -mayDie -file "$home/start.txt" 2>&1 | tail -2
grep -E "event=(activation source=startup|settings_loaded|provider_pane_created)" "$output" | cut -c1-110
pack start "$home/start.txt"
sleep 10

report "Window open, ChatGPT" 15
sudo -n sample "$pid" 10 5 -mayDie -file "$home/idle.txt" >/dev/null 2>&1
pack idle "$home/idle.txt"

press 'keystroke "2" using command down'
wait_for "provider_pane_created provider=gemini"
sleep 15
press 'keystroke "w" using command down'
wait_for "event=red_close action=hide outcome=success"
sleep 25
report "Window closed for 25 s, ChatGPT and Gemini hidden" 10
