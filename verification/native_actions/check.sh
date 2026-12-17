#!/bin/sh
# Exercise the compiled editor directly. No audio device or installed plugin.
set -eu
cd "$(dirname "$0")/../.."
out="$(mktemp -d "${TMPDIR:-/tmp}/mud-actions.XXXXXX")"
trap 'rm -rf "$out"' EXIT
"${MUD:-./mud}" emit verification/native_actions/Actions.mud --out "$out/generated"
python3 host/build.py package "$out/generated" ActionCheck Ac01 "$out/dist"
build=$(python3 host/build.py cache ActionCheck Ac01)
modules="${MUD_JUCE_DIR:-.tools/JUCE}/modules"
clang++ -std=c++17 -O2 -DNDEBUG -DJUCE_GLOBAL_MODULE_SETTINGS_INCLUDED=1 -DJUCE_WEB_BROWSER=0 \
    -I"$modules" verification/native_actions/check.mm \
    "$build/MUDProduct_artefacts/Release/libActionCheck_SharedCode.a" \
    -framework CoreAudioKit -framework DiscRecording -framework CoreAudio -framework CoreMIDI \
    -framework AudioToolbox -framework Accelerate -framework Metal -framework MetalKit \
    -framework QuartzCore -framework Cocoa -framework Foundation -framework IOKit -framework Security \
    -o "$out/check"
"$out/check"
