#!/usr/bin/env bash
#
# Reports what the built app needs on a Mac: disk space, the time to start, and
# the memory and processor time of its processes while its window is open and
# after it is closed. It also ends the processes of its pages, to see whether
# the pages come back.
#
# It takes over the keyboard and starts the app with a home folder of its own.
# Use it where nobody is working, and quit Prompter first.
set -uo pipefail

APP="${1:?Usage: measure-app.sh <path to Prompter.app>}"
BINARY="$APP/Contents/MacOS/prompter"

home="$(mktemp -d)"
output="$home/output.txt"
pid=""
trap '[[ -n "$pid" ]] && kill "$pid" 2>/dev/null; rm -rf "$home"' EXIT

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
  top -l 1 "${flags[@]}" -stats pid,mem,th,idlew,command 2>/dev/null | awk '/^PID/ { t = 1; next } t' | sort -n |
    while read -r p mem threads wakeups name; do
      after="$(cpu_seconds "$p")"
      awk -v p="$p" -v a="${after:-0}" -v b="$(awk -v p="$p" '$1 == p { print $2 }' <<<"$before")" -v m="$mem" -v t="$threads" -v w="$wakeups" -v n="$name" \
        'BEGIN { printf "  %6d  %8s  %4s threads  %6.2f s now  %7.2f s in all  %8s wakeups  %s\n", p, m, t, a - b, a, w, n }'
    done
}

press() { osascript -e "tell application \"System Events\" to $1" 2>&1; }

echo "== Machine"
sw_vers -productVersion; sysctl -n hw.ncpu hw.memsize machdep.cpu.brand_string | tr '\n' ' '; echo; csrutil status

echo "== Size"
du -sk "$APP" | awk '{ printf "  app      %8.1f MB\n", $1 / 1024 }'
stat -f '%z %N' "$APP"/../../dmg/*.dmg "$BINARY" "$APP"/Contents/Resources/* 2>/dev/null | awk '{ printf "  %8.2f MB  %s\n", $1 / 1048576, $2 }'
for arch in arm64 x86_64; do
  lipo "$BINARY" -thin "$arch" -output "$home/$arch"
  echo "  $arch: $(stat -f %z "$home/$arch") bytes"
  size -m "$home/$arch" | grep -E '^Segment|Section __(text|const|cstring|eh_frame|gcc_except_tab|unwind_info)' | sed 's/^/    /'
done

echo "== Start, five times, the first one with an empty home folder"
for run in 1 2 3 4 5; do
  start_app
  wait_for "event=provider_pane_created"
  grep -E "event=(activation source=startup|settings_loaded|provider_pane_created)" "$output" | awk '{ printf "  %5s ms", $1; for (i = 3; i <= NF; i++) if ($i ~ /event=/) printf "  %s", substr($i, index($i, "event=")) } END { print "" }'
  [[ "$run" == 5 ]] && break
  sleep 3; kill "$pid"; wait "$pid" 2>/dev/null; sleep 2
done
sleep 25

report "Window open, ChatGPT" 30
echo "== What the memory of the app's own process is made of"
sudo -n footprint "$pid" 2>&1 | head -45
screencapture -x "$home/one.png" 2>&1 && sips -Z 1000 "$home/one.png" -s format jpeg -s formatOptions 45 --out "$home/one.jpg" >/dev/null 2>&1

press 'keystroke "2" using command down'
wait_for "provider_pane_created provider=gemini"
sleep 25
report "Window open, Gemini, with ChatGPT behind it" 30
screencapture -x "$home/two.png" 2>&1 && sips -Z 1000 "$home/two.png" -s format jpeg -s formatOptions 45 --out "$home/two.jpg" >/dev/null 2>&1

press 'keystroke "w" using command down'
wait_for "event=red_close action=hide outcome=success"
report "Window closed, right after" 30
report "Window closed, later" 30

echo "== Do pages come back when their process ends?"
open -a "$APP" 2>&1; sleep 1
osascript -e "tell application \"System Events\" to set frontmost of (first process whose unix id is $pid) to true" 2>&1
sleep 5
echo "  pages before: $(pages | tr '\n' ' ')"
first="$(pages | head -1)"
kill -9 "$first"; sleep 10
echo "  ended $first, the oldest one. Pages now: $(pages | tr '\n' ' ') settings loaded: $(grep -c "event=settings_loaded" "$output") times"
screencapture -x "$home/three.png" 2>&1 && sips -Z 1000 "$home/three.png" -s format jpeg -s formatOptions 45 --out "$home/three.jpg" >/dev/null 2>&1
for p in $(pages); do kill -9 "$p"; done; sleep 10
echo "  ended all others too. Pages now: $(pages | tr '\n' ' ')"
screencapture -x "$home/four.png" 2>&1 && sips -Z 1000 "$home/four.png" -s format jpeg -s formatOptions 45 --out "$home/four.jpg" >/dev/null 2>&1
kill -0 "$pid" && echo "  the app itself still runs"

echo "== Log"
cut -c1-220 "$output"
for picture in one two three four; do
  [[ -s "$home/$picture.jpg" ]] || continue
  echo "== PICTURE $picture"; base64 -i "$home/$picture.jpg" | fold -w 1000; echo "== END $picture"
done
