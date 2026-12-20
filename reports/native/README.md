# Native MUD examples

Apple M5 Pro, Apple Silicon, macOS 27.2.1. The installed CLI built the
examples in a clean external folder. Each JSON file named after a plugin
holds measurements from both packaged formats. Capture paths are relative
to the checkout. Images and product binaries are local build outputs.

The local test host loaded each bundle, rendered 24,000 frames at 48 kHz,
checked bypass and state, opened the editor, compared automation against
reference audio, then reopened it. Silt and Halo also exchanged gestures
with the host. Strata has no parameters. Each editor captured a separate
300,000-frame demo for its plots. Peak sample error was zero for all six
native comparisons. No DAW or system AU registration was involved.

The `-bench.json` files include audio callback timings from `mud bench`,
plus separate maximum errors for WebAudio and WAV export from `mud validate`.
For the stereo callback test the deadline was 2,666.67 µs.

| Processor | Mean µs | p99 µs | Worst µs | Misses / 20,000 |
| --- | ---: | ---: | ---: | ---: |
| Silt | 11.599 | 17.125 | 30.208 | 0 |
| Halo | 27.901 | 53.083 | 223.750 | 0 |
| Strata | 0.076 | 0.084 | 6.750 | 0 |

Strata passes audio through unchanged. These timings exclude display capture,
[analysis](../../guide/views.md#signals-ui), graphics and DAW overhead.
The benchmarks apply automation where controls exist. Silt can exceed full
scale at extreme settings (+2.565 dBFS in `mud test`). Lower Trim if you need
headroom. Halo checks quality changes with a time-aligned dry signal. Strata
checks transparent transmission at 18 kHz.

## Reproduce

Run from the repository root with the installed CLI and native build tools.
Use a fresh output directory for each run. The audit checks host reports,
PNG signatures, code signatures, linked frameworks and browser symbols.
The web validation runs the generated player in muted WebKit.

```sh
set -e
out=$(mktemp -d)
for name in Silt Halo Strata; do
    file=tests/plugins/$name.mud
    if [ "$name" = Silt ]; then file=examples/Silt.mud; fi
    mud test "$file"
    mud build "$file" --out "$out"
    mud validate "$file" --out "$out" --editor --capture "$out/$name-capture" --save "$out/$name-report.json"
    mud bench "$file" --rate 48000 --block 128 --iterations 20000 --automate --save "$out/$name-bench.json"
    mud web "$file" --out "$out/$name.html"
    mud validate "$file" --web "$out/$name.html" --play --save "$out/$name-player.json"
done
python3 -B verification/native_view/audit.py "$out"
```
