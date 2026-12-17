#!/bin/sh
# Run after JUCE setup on macOS with a Metal GPU.
set -eu
cd "$(dirname "$0")/../.."
modules="${1:-.tools/JUCE}/modules"
out="$(mktemp -d "${TMPDIR:-/tmp}/mud-shader.XXXXXX")"
trap 'rm -rf "$out"' EXIT
clang++ -std=c++17 -fno-objc-arc -O2 -framework Foundation -framework Metal host/CheckShader.mm -o "$out/compile"
echo 'float4 mud(float2 uv, constant MUD& u) { return float4(uv, u.time, 1); }' | "$out/compile"
echo 'float4 mud(float2 uv, constant MUD& u) { return float4(uv, u.typo, 1); }' > "$out/invalid.metal"
if "$out/compile" "$out/invalid.metal" 2>"$out/error"; then
    echo "invalid shader compiled" >&2
    exit 1
fi
grep -q 'Shader.metal:1:.*error:' "$out/error"
set -- -O1 -DNDEBUG -DJUCE_GLOBAL_MODULE_SETTINGS_INCLUDED=1 -DJUCE_USE_CURL=0 -I"$modules"
clang "$@" -c "$modules/juce_graphics/juce_graphics_Sheenbidi.c" -o "$out/bidi.o"
for src in juce_core/juce_core.mm juce_core/juce_core_CompilationTime.cpp juce_events/juce_events.mm \
    juce_graphics/juce_graphics.mm juce_graphics/juce_graphics_Harfbuzz.cpp; do
    clang++ -std=c++17 "$@" -c "$modules/$src" -o "$out/${src##*/}.o" &
    jobs="${jobs:-} $!"
done
for job in $jobs; do wait "$job"; done
clang++ -std=c++17 -fno-objc-arc "$@" -Ihost verification/shader/check.mm "$out"/*.o \
    -framework Cocoa -framework CoreServices -framework Accelerate -framework Security \
    -framework IOKit -framework Metal -framework CoreText -framework CoreGraphics \
    -framework ImageIO -framework CoreImage -o "$out/test"
"$out/test"
