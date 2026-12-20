#!/bin/sh
# JUCE's X11 peers need a window manager with EWMH support.
set -eu
openbox &
wm=$!
trap 'kill "$wm" 2>/dev/null || true; wait "$wm" 2>/dev/null || true' EXIT
i=0
until xprop -root _NET_SUPPORTED | grep -q _NET_WM_STATE; do
    i=$((i+1))
    if [ "$i" -ge 100 ] || ! kill -0 "$wm"; then
        echo 'Openbox did not initialize the X11 display' >&2
        exit 1
    fi
    sleep 0.1
done
"$@"
