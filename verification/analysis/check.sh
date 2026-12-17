#!/bin/sh
# Run after JUCE setup. Optionally supply a private JUCE checkout.
set -eu
cd "$(dirname "$0")/../.."
modules="${1:-.tools/JUCE}/modules"
out="$(mktemp -d "${TMPDIR:-/tmp}/mud-analysis.XXXXXX")"
trap 'rm -rf "$out"' EXIT
clang++ -std=c++17 -O3 -DNDEBUG -DJUCE_GLOBAL_MODULE_SETTINGS_INCLUDED=1 -DJUCE_USE_CURL=0 \
    -I"$modules" -Ihost verification/analysis/check.cpp host/CallbackProbe.cpp \
    "$modules/juce_core/juce_core.mm" "$modules/juce_core/juce_core_CompilationTime.cpp" \
    -framework Cocoa -framework CoreServices -framework Accelerate -framework Security -framework IOKit \
    -o "$out/check"
"$out/check"
