#!/bin/sh
# Exercise the compiled editor directly. No audio device or installed plugin.
set -eu
cd "$(dirname "$0")/../.."
out="$(mktemp -d "${TMPDIR:-/tmp}/mud-actions.XXXXXX")"
trap 'rm -rf "$out"' EXIT
"${MUD:-./mud}" build verification/native_actions/Actions.mud --out "$out/dist"
tools="${MUD_TOOLS_DIR:-.tools}"
shared=$(find "$tools/native" -path '*/ActionCheck-Ac01/*/MUDProduct_artefacts/Release/libActionCheck_SharedCode.a' -print | head -n 1)
test -n "$shared"
modules="${MUD_JUCE_DIR:-$tools/JUCE}/modules"
clang++ -std=c++17 -O2 -DNDEBUG -DJUCE_GLOBAL_MODULE_SETTINGS_INCLUDED=1 -DJUCE_WEB_BROWSER=0 \
    -I"$modules" verification/native_actions/check.mm \
    "$shared" \
    -framework CoreAudioKit -framework DiscRecording -framework CoreAudio -framework CoreMIDI \
    -framework AudioToolbox -framework Accelerate -framework Metal -framework MetalKit \
    -framework QuartzCore -framework Cocoa -framework Foundation -framework IOKit -framework Security \
    -o "$out/check"
"$out/check"
