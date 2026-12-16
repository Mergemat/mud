# Test a Wave editor on macOS

Run the commands from the checkout root in a logged-in macOS session with Xcode Command Line Tools. The first run builds the Swift helper in `.tools/runner`. It uses an in-memory WKWebView with a nonpersistent data store. Its window is never shown or activated. WebKit captures the viewport directly, including canvas content, without screen recording or browser automation.

## Check several sizes

```sh
wave snapshot examples/Trace.wave --time 2 --sizes 640x400,900x560,1440x900
wave snapshot dist/Parallax.html --sizes 390x690,960x620 --time 2 --canvas --fields layouts.issues
wave snapshot dist/Trace.html --time 6 --history 6 --canvas --scale 1 \
  --sizes 320x568,390x690,568x320,900x560 --out out/trace-check
```

One session checks up to 12 viewports between 1 and 4,096 CSS pixels
per side. Without `--out` it writes no images. Supply a **new** directory
to save numbered PNGs in request order. The runner publishes that
directory only on success, so a script error cannot leave half a batch.
An optional `--script` runs
once at the initial size. The runner reuses the visible state and
resizes the same view. JavaScript failures remain errors. Potential
layout issues are advisory because a control can intentionally overflow.
Use a normal snapshot at the reported size for visual confirmation.

Each `layouts` row counts controls and missing labels. Use `--fields
layout` for the same report on a single snapshot. `issues` contains
up to eight suspected control defects with the affected surface and
a control identifier. `omitted` counts additional findings. `scroll`
records scrollable page bounds separately. For a player, `editor` gives
the space remaining after its transport.

Add `--canvas` to observe 2D text draws only during the test.
`canvas_labels` counts examined labels across visible canvases. The
runner reports likely collisions and clipped glyphs with a 1.5 CSS pixel
tolerance. Check the PNG when a draw uses a mask, overlay, CSS transform
or a shader. The helper does not read pixels or interpret WebGL scenes.
`omitted` includes both extra findings and runs skipped by work limits.
See [test cases and limits](../verification/layout/README.md).

## Capture a preview

```sh
mkdir -p .tools/runner
./wave ui examples/Parallax.wave --out .tools/runner/parallax.html
ui/runner/run.sh .tools/runner/parallax.html \
  --width 900 --height 560 --set time=415 --set mix=0.6 \
  --out .tools/runner/parallax.png
```

This writes an 1800 × 1120 PNG. For a fresh build and capture in one step, use `./wave snapshot examples/Parallax.wave --out .tools/runner/parallax.png --set time=415 --set mix=0.6 --json --full`. The Wave CLI can shorten long reports. For a compact 900 × 560 PNG add `--scale 1`. For interaction tests, `./wave snapshot examples/Parallax.wave --no-image --script check.js --fields script,errors` omits PNG capture. Use `--full` for the entire control list or `--fields output,geometry,values,accessibility` to select fields. The direct runner always emits the full report.

The direct runner accepts one self-contained HTML file and the following options.

| Option | Behavior |
| --- | --- |
| `--width N`, `--height N` | Viewport in CSS pixels, default 900 × 560. Each dimension accepts integers from 1 to 4096. |
| `--out FILE.png` | Write a PNG atomically after a successful run. Omit in the direct runner for JSON only. Use `wave snapshot --no-image` for the same check in the CLI. |
| `--scale 1` or `--scale 2` | Output pixels per CSS pixel. Defaults to 2. A 1× capture keeps the viewport and canvas backing unchanged. |
| `--set id=number` | Repeat for each change. Values use the declared units without suffixes. Unknown IDs and out-of-range values fail. |
| `--script FILE.js` | Run an explicit test in the editor after applying the changes. |
| `--timeout SECONDS` | Bound page loading, script execution and snapshot work. The default is 15 seconds, with a range of 0.1 to 300. The timer starts after compilation. This flag is specific to the direct runner. |

Use trusted local previews and tests. The runner reads the HTML as UTF-8, grants no directory access to the page, and blocks navigation away from the document. Page scripts can still request network resources. This preview exercises the editor and its [Wave bridge](CONTRACT.md#editor-bridge). It does not load an audio plug-in or supply a live audio stream.

### Check moving graphics

```sh
./wave snapshot examples/Lumen.wave --time 4 --history 3 --out out/live.png
```

The last three seconds before the four-second mark yield 90 updates.
`--input take.wav` replaces the built-in demo. The processor runs from
the start of the file so its state and compensated latency stay correct.
The display stops at `--time`. The processor can still read up to its
declared latency beyond that instant. Only the real end of the file
adds silence. This keeps an in-progress note from acquiring a false
release in the last frame of a spectral display.
A replay delivers one full-rate stereo history per animation frame,
sampling the audio timeline at 30 updates per second, or 60 for rates
above 96 kHz. Use `endFrame` to check the audio clock. It can run faster
or slower than a wall clock. The default sends the last 0.2 seconds.
`--history` accepts more than zero and at most six seconds. The start
of the file limits the number of available updates. `--fields audio_updates`
gives the actual count. Without any replay options, a capture is static.

## Capture a built player

```sh
./wave web examples/Lumen.wave --out out/player.html
./wave snapshot out/player.html --set depth=11 --time 2 --canvas --out out/player.png --scale 1
./wave snapshot out/player.html --no-image --fields geometry.height,player.geometry.height,player.controls.label
```

The PNG includes the actual transport. Width and height set the outer viewport. The editor often has less space, which varies with the responsive layout. `geometry`, `controls`, `--set` and `--script` still refer to the editor inside its iframe. `player` contains the surrounding document's geometry, controls and accessibility data. `--save report.json` includes bounds for every control and both viewports.

Use trusted HTML from `wave web`. Playback stays suspended for this capture. Use `--time` for offline replay of the first embedded loop or use a `.wave` source plus `--input` to supply a recording. To exercise the player's embedded DSP and audio transport, use `wave validate FILE --web out/player.html --play`.

### Embedded audio

With `--time` or `--history` a current player captures the decoded loop,
tempo and selected control values, then runs its WebAssembly engine from
reset. Replay uses the file rate, reads ahead by the kernel latency and
feeds zeros only after EOF. The scope and peak values come from
unclipped output before monitor gain. The test script runs in the editor
after replay. Read `parent.WavePlayer.state.time` for the transport
position, `audio_time_s` and `audio_updates` for the CLI checkpoint.
The player stays paused and no sound is routed to a device.

Choose an instant within the loop, up to 30 seconds, with up to 6 seconds
of history. `--history` alone ends at its duration or one second,
whichever is greater, clamped to the end of the file. Timed snapshots
of older exports require rebuilding the HTML. For real transport
transitions or file selection use `wave validate --web` with a
[playback test](WEB.md).

## Test a range input

```sh
mkdir -p .tools/runner
cat > .tools/runner/cutoff.js <<'JS'
const input = document.querySelector('input[data-param="cutoff"]');
if (!input || input.valueAsNumber !== 635) throw new Error('Missing initial value');
input.value = '20000';
input.dispatchEvent(new Event('input', {bubbles:true}));
input.dispatchEvent(new Event('change', {bubbles:true}));
if (Wave.values.cutoff !== 20000) throw new Error('Bridge update failed');
return {value: Wave.values.cutoff};
JS
./wave snapshot examples/Filter.wave --set cutoff=635 \
  --script .tools/runner/cutoff.js --out .tools/runner/filter.png \
  --json --fields output,script,values,accessibility
```

The result includes `"script":{"value":20000}`. Each assignment calls `Wave.begin`, `Wave.set` and `Wave.end` in argument order. The runner waits for fonts and two animation frames before the test and again after it resolves. Await any additional editor-specific work in the script.

A test can be a single JavaScript expression or an async function body with an explicit `return`. Return a JSON value. A returned `false` is data. Throw an error or use `console.assert` to fail a test. Undefined results, cycles, BigInt and non-finite numbers fail.

## Read a report

- `ok`, `name` and `values` identify the result and the final numeric parameter state. `script` contains the test result when requested.
- `geometry` reports viewport size, device pixel ratio, scroll dimensions, overflow flags, body bounds, and each canvas's CSS bounds and backing pixel dimensions. `screenshot` describes the PNG in physical pixels. `output` is its absolute path.
- `controls` lists native inputs, buttons, links, interactive ARIA roles and elements with a tab index, including those in open shadow roots. Each record includes a label, role, value, CSS rectangle and visibility information. DOM values can be strings. `inViewport` tests full containment and does not detect overlap.
- `accessibility` includes document metadata and zero-based indexes into `controls` for `unlabeled`, `negativeTabIndex` and `focusableAriaHidden`. Review these DOM checks in context. A negative tab index can be intentional. They do not test VoiceOver or prove keyboard operability.

The direct runner prints one JSON object to stdout on success with `errors: []`. On failure it exits nonzero and writes JSON to stderr with `ok: false`, the first diagnostic in `error`, and up to 20 diagnostics in `errors`. It captures uncaught exceptions, failed resource loads, unhandled rejections, console errors and failed assertions. A stalled page or test yields `UI_TIMEOUT`. An existing PNG is preserved on failure.

Run `python3 ui/runner/test.py -v` to check the runner against a temporary fixture built from the real bridge. This test needs no Rust or JUCE build.

## Debug a failing script

`wave snapshot FILE.wave --no-image --script test.js --json` returns the first error on stderr. A source snapshot installs the bridge at document start, so view positions refer to the original HTML file. Tests run in the editor for `snapshot` and in the player for `validate --web … --play`. An exception, a rejected promise, `console.error` or a failed `console.assert` can fail the check. A failed snapshot leaves the preceding image intact.

`error.code` and `error.message` describe the failure. `file`, `line` and `column` locate the expression when WebKit supplies the coordinates. Some cross-frame errors in an HTML player hide the location. Repeat the snapshot with the `.wave` source to isolate the view. The compact, structured and `wave serve` interfaces report the same diagnostic.
