# Test a Wave editor on macOS

Run the commands from the checkout root in a logged-in macOS session with Xcode Command Line Tools. The first run builds the Swift helper in `.tools/runner`. It uses an in-memory WKWebView with a nonpersistent data store. Its window is never shown or activated. WebKit captures the viewport directly, including canvas content, without screen recording or browser automation.

## Capture a preview

```sh
mkdir -p .tools/runner
./wave ui examples/Parallax.wave --out .tools/runner/parallax.html
ui/runner/run.sh .tools/runner/parallax.html \
  --width 900 --height 560 --set time=415 --set mix=0.6 \
  --out .tools/runner/parallax.png
```

This writes an 1800 × 1120 PNG. For a fresh build and capture in one step, use `./wave snapshot examples/Parallax.wave --out .tools/runner/parallax.png --set time=415 --set mix=0.6 --full`. The Wave CLI can shorten long reports. Use `--full` for the entire control list or `--fields output,geometry,values,accessibility` to select fields. The direct runner always emits the full report.

The direct runner accepts one self-contained HTML file and the following options.

| Option | Behavior |
| --- | --- |
| `--width N`, `--height N` | Viewport in CSS pixels, default 900 × 560. Each dimension accepts integers from 1 to 4096. |
| `--out FILE.png` | Write a 2× PNG atomically after a successful run. Omit for JSON only. |
| `--set id=number` | Repeat for each change. Values use the declared units without suffixes. Unknown IDs and out-of-range values fail. |
| `--script FILE.js` | Run an explicit test in the editor after applying the changes. |
| `--timeout SECONDS` | Bound page loading, script execution and snapshot work. The default is 15 seconds, with a range of 0.1 to 300. The timer starts after compilation. This flag is specific to the direct runner. |

Use trusted local previews and tests. The runner reads the HTML as UTF-8, grants no directory access to the page, and blocks navigation away from the document. Page scripts can still request network resources. This preview exercises the editor and its [Wave bridge](CONTRACT.md#editor-bridge). It does not load an audio plug-in or supply a live audio stream.

## Test a keyboard gesture

```sh
mkdir -p .tools/runner
cat > .tools/runner/cutoff.js <<'JS'
const dial = document.querySelector('[role="slider"][data-param="cutoff"]');
if (!dial || Number(dial.getAttribute('aria-valuenow')) !== 635) {
  throw new Error('The cutoff dial did not reflect --set');
}
dial.focus();
for (const type of ['keydown', 'keyup']) {
  dial.dispatchEvent(new KeyboardEvent(type, {key: 'End', bubbles: true}));
}
await new Promise(requestAnimationFrame);
const value = Number(dial.getAttribute('aria-valuenow'));
if (value !== 20000 || Wave.values.cutoff !== value) {
  throw new Error('End should set both the dial and the bridge to 20 kHz');
}
return {value, text: dial.getAttribute('aria-valuetext')};
JS
./wave snapshot examples/Filter.wave --set cutoff=635 \
  --script .tools/runner/cutoff.js --out .tools/runner/filter.png \
  --fields output,script,values,accessibility
```

The result includes `"script":{"text":"20 kHz","value":20000}`. Each assignment calls `Wave.begin`, `Wave.set` and `Wave.end` in argument order. The runner waits for fonts and two animation frames before the test and again after it resolves. Await any additional editor-specific work in the script.

A test can be a single JavaScript expression or an async function body with an explicit `return`. Return a JSON value. A returned `false` is data. Throw an error or use `console.assert` to fail a test. Undefined results, cycles, BigInt and non-finite numbers fail.

## Read a report

- `ok`, `name` and `values` identify the result and the final numeric parameter state. `script` contains the test result when requested.
- `geometry` reports viewport size, device pixel ratio, scroll dimensions, overflow flags, body bounds, and each canvas's CSS bounds and backing pixel dimensions. `screenshot` describes the PNG in physical pixels. `output` is its absolute path.
- `controls` lists native inputs, buttons, links, interactive ARIA roles and elements with a tab index, including those in open shadow roots. Each record includes a label, role, value, CSS rectangle and visibility information. DOM values can be strings. `inViewport` tests full containment and does not detect overlap.
- `accessibility` includes document metadata and zero-based indexes into `controls` for `unlabeled`, `negativeTabIndex` and `focusableAriaHidden`. Review these DOM checks in context. A negative tab index can be intentional. They do not test VoiceOver or prove keyboard operability.

The direct runner prints one JSON object to stdout on success with `errors: []`. On failure it exits nonzero and writes JSON to stderr with `ok: false`, the first diagnostic in `error`, and up to 20 diagnostics in `errors`. It captures uncaught exceptions, failed resource loads, unhandled rejections, console errors and failed assertions. A stalled page or test yields `UI_TIMEOUT`. An existing PNG is preserved on failure.

Run `python3 ui/runner/test.py -v` to check the runner against a temporary fixture built from the real bridge. This test needs no Rust or JUCE build.
