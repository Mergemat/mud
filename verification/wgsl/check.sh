#!/bin/sh
# Requires native and web setup plus the test browser from web/test.py.
set -eu
cd "$(dirname "$0")/../.."
mud=${1:-./mud}
out="$(mktemp -d "${TMPDIR:-/tmp}/mud-wgsl.XXXXXX")"
trap 'rm -rf "$out"' EXIT
prism=tests/plugins/Prism.mud
probe=verification/wgsl/UniformProbe.mud
"$mud" test "$prism"
"$mud" emit "$prism" --out "$out/emit"
"$mud" build "$prism" --out "$out/native"
"$mud" validate "$prism" --out "$out/native" --editor
"$mud" rehearse "$prism" --out "$out/native" --signal silence --at 0 --capture "$out/reference"
python3 -c 'import json,sys; assert json.load(open(sys.argv[1]))["metal_draws"] == 1' "$out/reference/manifest.json"
"$mud" web "$prism" --out "$out/Prism.html"
"$mud" validate "$prism" --web "$out/Prism.html" --play
"$mud" emit "$probe" --out "$out/probe"
"$mud" build "$probe" --out "$out/native"
"$mud" rehearse "$probe" --out "$out/native" --signal sine --hz 3000 --level 0.5 --at 0.2 --capture "$out/meter"
if [ "${MUD_WGSL_VULKAN:-0}" = 1 ]; then
    verification/wgsl/vulkan.sh "$mud" "$out/Prism.bgra"
fi
node verification/wgsl/compare.cjs "$out"
feedback=verification/wgsl/FeedbackProbe.mud
"$mud" emit "$feedback" --out "$out/feedback"
"$mud" build "$feedback" --out "$out/native"
"$mud" rehearse "$feedback" --out "$out/native" --at 0 --duration 0.12 --fps 30 --capture "$out/feedback-take"
node verification/wgsl/feedback.cjs "$out"
