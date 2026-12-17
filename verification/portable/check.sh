#!/bin/sh
# Run on Linux with a fresh 'mud portable' export and a JUCE 8 source checkout.
set -eu
if [ "$#" != 2 ]; then
    echo "usage: $0 <portable-export> <JUCE>" >&2
    exit 2
fi
export_dir=$(cd "$1" && pwd)
juce=$(cd "$2" && pwd)
build="$export_dir/build"
name=$(python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["name"])' "$export_dir/generated/metadata.json")
vulkan=$(python3 -c 'import json,sys; print("ON" if json.load(open(sys.argv[1])).get("shader") else "OFF")' "$export_dir/generated/metadata.json")
export CMAKE_BUILD_PARALLEL_LEVEL="${CMAKE_BUILD_PARALLEL_LEVEL:-4}"
cmake -S "$export_dir/host/portable" -B "$build" -DCMAKE_BUILD_TYPE=Release \
    -DMUD_JUCE="$juce" -DMUD_PORTABLE_TESTS=ON -DMUD_VULKAN="$vulkan"
cmake --build "$build" --config Release
# JUCE's X11 peers expect a window manager, including on a virtual display.
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
HOME="$tmp" xvfb-run -a sh -eu -c '
    cd "$1"
    openbox >"$HOME/openbox.log" 2>&1 &
    wm=$!
    trap "kill $wm 2>/dev/null || :" EXIT
    i=0
    until xprop -root _NET_SUPPORTING_WM_CHECK | grep -q "window id"; do
        i=$((i+1))
        [ "$i" -lt 50 ] || { cat "$HOME/openbox.log" >&2; exit 1; }
        sleep 0.1
    done
    ctest -C Release --timeout 40 --verbose
    "MUDProduct_artefacts/Release/Standalone/$2" >"$HOME/standalone.log" 2>&1 &
    app=$!
    trap "kill $app $wm 2>/dev/null || :" EXIT
    i=0
    until xwininfo -root -tree | grep -F "\"$2\""; do
        i=$((i+1))
        if [ "$i" -ge 50 ] || ! kill -0 "$app"; then
            cat "$HOME/standalone.log" >&2
            exit 1
        fi
        sleep 0.1
    done
    sleep 0.5
    kill -0 "$app"
    echo "$2 standalone window opened"
' sh "$build" "$name"
