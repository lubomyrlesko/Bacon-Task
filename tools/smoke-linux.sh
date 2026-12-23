#!/usr/bin/env bash
# Run only under xvfb-run on a private display.
set -euo pipefail
export XDG_SESSION_TYPE=x11 LIBGL_ALWAYS_SOFTWARE=1
export XDG_CONFIG_HOME
XDG_CONFIG_HOME=$(mktemp -d)
mkdir -p "$XDG_CONFIG_HOME/bacon-task"
printf '%s\n' '{"pinned":true,"opacity":85,"tray":false}' > "$XDG_CONFIG_HOME/bacon-task/settings.json"
openbox &
wm=$!
trap 'kill "$wm" 2>/dev/null || true' EXIT
for i in {1..50}; do
    if xprop -root _NET_SUPPORTED | grep -q _NET_WM_STATE_ABOVE; then break; fi
    sleep .1
done
"$1" &
pid=$!
window=$(timeout 15 xdotool search --sync --onlyvisible --name '^Bacon Task$' | head -1)
for i in {1..50}; do
    if xprop -id "$window" _NET_WM_STATE | grep -q _NET_WM_STATE_ABOVE; then break; fi
    sleep .1
done
xprop -id "$window" _NET_WM_STATE _NET_WM_WINDOW_OPACITY
xprop -id "$window" _NET_WM_STATE | grep -q _NET_WM_STATE_ABOVE
xprop -id "$window" _NET_WM_WINDOW_OPACITY | grep -q CARDINAL
xdotool windowactivate --sync "$window" key alt+F4
wait "$pid"
