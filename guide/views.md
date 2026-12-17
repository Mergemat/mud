# Wave views

## View

For an editable starter use `wave new View.html`. Declare `view "View.html";` in the plugin. Supply a self-contained HTML document with inline CSS, scripts and assets. The host embeds WebKit. Use DOM, Canvas, SVG or WebGL. The bridge runs before your scripts and injects no styles, widgets or layout. A plugin without a view uses unstyled HTML inputs. See `wave guide gestures` for an unstyled dial binding.

## API

In the view `window.Wave` is ready before your scripts. Read `Wave.name`, `Wave.params`, `Wave.values[id]` and `Wave.tempo`. Values use physical units. Bind a dial with `Wave.drag(el,id)`, or bracket `Wave.set(id,x)` with `begin(id)` and `end(id)`.

- `Wave.subscribe(({values,peak,scope,tempo}) => {})` runs immediately and on changes.
- `Wave.onAudio(fn)` supplies aligned full-rate stereo input and output.
- `Wave.onSpectrum(fn)` supplies FFT bins, dBFS and Hz.

Each registration returns cleanup. See `wave guide Wave.onAudio` or another method for details. `wave ui Name.wave --out Wave.d.ts` writes TypeScript declarations with the actual control IDs. Rebuild after editing your model. `wave guide interactions` tests the result and `wave guide player` covers the separate playback strip.

## Gestures

Give any custom dial vertical drag, pointer capture, Shift fine adjustment, double-click reset, keyboard control and accessibility metadata. The element and its artwork are yours.

```html
<div id="dial" style="touch-action:none">↑</div>
<script>
const p = Wave.params[0]
const dial = document.getElementById("dial")
const detach = Wave.drag(dial, p.id, {pixels:180})
const stop = Wave.subscribe(({values}) => {
  const t = (values[p.id] - p.min) / (p.max - p.min)
  dial.style.transform = "rotate(" + (270*t - 135) + "deg)"
})
// Before removing this dial call stop() and detach().
</script>
```

The default travel is 180 CSS pixels. `wave guide controls` lists exact keys, pointer behavior and ARIA. For custom Canvas hit testing see `wave guide Wave.set`.

## Controls

`Wave.drag(el,id)` binds one slider with pointer capture. Up adds one full range over 180 CSS pixels or the supplied `pixels`. Right or Up adds 1%, Left or Down subtracts 1%. PageUp or PageDown moves 10%. Shift divides each step or drag by ten. Home and End select the limits. Double-click resets to the default.

The binding sets slider role and ARIA min, max and current value. It fills a missing label and tabindex. You provide `touch-action:none`, unit formatting (`aria-valuetext`) and optional typed input (`wave guide entry`). A host gesture ends on release, pointer cancellation, lost capture, window blur or detach. The returned cleanup restores the original attributes. Rebinding an element calls its old cleanup first. See `wave guide interactions` for a test.

## Wave.set and bindings

Use `p.label ?? p.id` when showing a name and `p.id` to bind a control. Wrap each gesture in `Wave.begin(id)` and `Wave.end(id)`. Repeated calls are safe. Until the gesture ends, host updates leave that control alone. Window blur ends active gestures. `Wave.set(id, value)` takes a finite number and clamps it to the range. Never write directly to `Wave.values`.

## Wave.params

- `Wave.name` identifies the plugin. `Wave.params` lists the controls in declaration order with `id`, `unit`, `min`, `max`, `default` and `smooth_ms`. Read `Wave.values[id]` in declared units. `Wave.native` is true when connected to the native plugin host.

- A `Choice` has `p.choices` in display order. Each option has a `label` and a numeric `value`. The default editor creates a plain select. In a custom view send `Wave.begin("quality"); Wave.set("quality", "High"); Wave.end("quality");` or pass the numeric value. Read the current number from `Wave.values.quality`. See `wave guide oversampling`.

## Meters

Use `Wave.subscribe` for left and right sample peaks. Convert a positive linear amplitude with `20 * Math.log10(amplitude)`. Show silence below the display floor. Hold brief peaks, label dBFS and keep values over 0 visible. `scope` is a short mono trace. It can hide opposite-polarity content and aliases high frequencies when used for an FFT.

Use `Wave.onSpectrum` for a live input/output frequency plot, or `Wave.onAudio` for custom analysis. Both use the full sample rate. Label Hz using the actual bin spacing, retain the strongest bin per pixel and clear stale history after a discontinuity. A display can miss audio between updates. For integrated LUFS, true peak or exact measurements across a file, run `wave analyze WAV --plot levels.png`.

## Wave.subscribe

- `Wave.subscribe(fn)` immediately delivers `{values, peak, scope, tempo}` and returns an unsubscribe function. Peak is a linear left/right sample-peak pair before listening protection. Values above 1 indicate levels above 0 dBFS. Scope is a rolling mono trace, empty or zero-padded until audio arrives. Copy it for history. `values` is the same live object as `Wave.values`. Copy it with `{...values}` for history. Successful changes to `Wave.set` publish synchronously. The host leaves an active gesture alone. Render through `requestAnimationFrame`. A slow view can miss display frames.

## Wave.tempo

- `Wave.tempo` and the subscription's `tempo` expose `{bpm, beatMs, hasTempo}`. At 96 BPM a quarter note lasts 625 ms. With no supplied tempo, the fallback is 120 BPM, 500 ms and `hasTempo: false`. An explicit `--bpm 120` gives `hasTempo: true`.

## Snapshot

- Use `wave ui FILE --out out/view.html` for a generated preview with the bridge embedded or `wave web FILE --out out/play.html` for audio. `wave snapshot FILE --set id=0.5 --out out/view.png` checks the editor in WebKit. Use `--script test.js` to run an async JavaScript body and return a JSON value. Throw to fail. `--width` and `--height` set the viewport.

For the whole player use `wave snapshot out/play.html --out out/player.png`. This includes the transport. `geometry` and `--script` target the embedded editor. `player.geometry` describes the full viewport. On either input, `--time 2` replays the audio before the test runs. HTML uses the first embedded loop and tempo, up to 30 seconds. Use a `.wave` source for `--input` and `--bpm`.

Open only trusted views. Static previews have no upstream audio or host automation.

## Layouts

`wave snapshot Name.html --time 2 --canvas --sizes 390x690,640x500,900x600` checks up to 12 sizes in one WebKit session. Works on `Name.wave` too. The replay and optional `--script test.js` run once at the first size. No images unless you add `--out new-directory --scale 1`.

Use `--fields layouts.issues` for suspected clipping, overlap or text overflow. Single size uses `--fields layout.issues`. Scroll and unlabeled counts are separate. `--canvas` includes visible Canvas 2D labels. These are hints. Custom clip paths, WebGL, images, closed shadow roots and intentional overlaps need visual judgment. Inspect one size with `--width 640 --height 400 --scale 1 --out check.png`.

## Wave.onSpectrum

```js
const stop = Wave.onSpectrum(({rate, binHz, input, output, delta, stopped}) => {
  const k = Math.round(16000 / binHz)
  if (!stopped && k < input.length) displayLevels(input[k], output[k], delta[k])
})
// Call stop() to unsubscribe.
```

Each event has 2,049 bins from DC through Nyquist, a 4,096-sample Hann window at the host rate and a floor of −144 dBFS. The bridge averages stereo power so opposite channels do not cancel. Values are one-sided peak dBFS. A tone between bins spreads across its neighbors. `delta` is output minus input in dB, an observed change that can include modulation, distortion or delay. The input history is delayed to match the plugin's declared latency. Treat near-silent bins cautiously.

## Wave.onAudio

For your own processing use `Wave.onAudio(({rate,input,output})=>{})`. Each side is a pair of 4,096-sample Float32Arrays, left and right, oldest first. Both APIs are opt-in. Frames may overlap or skip. Use `stopped` and `discontinuity` to clear history. The display runs near 30 Hz and targets 60 Hz for active analysis above 96 kHz. `validFrames` counts aligned input/output pairs after latency. The 256-point `scope` is a decimated waveform. Use the full-rate feeds for FFTs.

## History

For scrolling displays, read `endFrame` (exclusive sample count in this stream) and `validFrames` (real samples at the end, up to 4096). `advanceFrames` gives elapsed samples since the preceding delivery. `gapFrames` gives the number missing between these windows. Both are null at a new segment, stop or unknown offset. A positive gap means the display missed samples. Use the offline CLI to measure the whole recording. These counters describe the display stream, independent of the DAW playhead.

```js
Wave.onAudio(({output, validFrames, advanceFrames, gapFrames, discontinuity, stopped}) => {
  if (discontinuity || stopped) clearTrace()
  if (stopped) return
  if (gapFrames) leaveGap(gapFrames)
  const n = Math.min(validFrames, advanceFrames ?? validFrames)
  if (n) appendSamples(output[0].subarray(4096 - n))
})
```

## Shaders

WebGL fragment and vertex shaders, 3D geometry and audio-driven uniforms are supported when the embedded browser provides GPU access. Feature-detect context creation, handle context loss, and offer another drawing path. No stylesheet or widget set is injected.

## Replay

`wave snapshot FILE --input dry.wav --time 1.5 --bpm 90 --out reactive.png` renders the actual kernel and replays recent frames ending at 1.5s before capture. For a first look use `--scale 1` (900×560) to keep the layout with a quarter of the pixels. The default `--scale 2` captures 1800×1120. Use `--no-image --script check.js --fields script,errors` to run a test without writing an image. Use `--time` alone for the demo or an HTML player’s own loop. Use `--history 3` to feed a scrolling analyzer 90 updates at 48 kHz (default 0.2 s, limit 6 s). `--script check.js` runs afterward and can return JSON or throw.

For a tested `check.js` use `wave guide interactions`. For a numeric field see `wave guide entry`.

## Interactions

Test a `Wave.drag` dial from `wave guide gestures` with `wave snapshot FILE --no-image --script check.js --fields script,errors`. Use a starting value below the maximum. This `check.js` simulates a drag and keyboard edit.

```js
const el = document.getElementById("dial")
const id = Wave.params[0].id
const start = Wave.values[id]
function point(type, clientY) {
  el.dispatchEvent(new PointerEvent(type, {
    pointerId:7, clientY, bubbles:true, cancelable:true
  }))
}
point("pointerdown", 100)
point("pointermove", 80)
point("pointerup", 80)
const dragged = Wave.values[id]
for (const type of ["keydown","keyup"])
  el.dispatchEvent(new KeyboardEvent(type, {key:"ArrowDown", bubbles:true}))
if (dragged <= start || Wave.values[id] >= dragged) throw Error("Dial did not move")
return {start, dragged, end:Wave.values[id]}
```

## Entry

Use bubbling `focusin` and `focusout` for numeric fields. An offscreen WebKit page can change `document.activeElement` without dispatching window focus. Add this to your view.

```html
<input type="number" aria-label="Amount" id="entry">
<script>
const n = document.getElementById("entry")
const id = Wave.params[0].id
n.addEventListener("focusin", () => Wave.begin(id))
n.addEventListener("focusout", () => Wave.end(id))
n.oninput = () => {
  if (Number.isFinite(n.valueAsNumber)) Wave.set(id, n.valueAsNumber)
}
</script>
```

Example `check.js` for a control whose range includes 0.25.

```js
const field = document.getElementById("entry")
field.focus()
field.value = "0.25"
field.dispatchEvent(new Event("input", {bubbles:true}))
field.blur()
return Wave.values[Wave.params[0].id]
```

## Patches

`Wave.capture()` returns a frozen map in parameter units. Pass an ID list for partial snapshots. `Wave.validate({quality:"High",mix:0.7})` resolves names to numbers and rejects unknown, out-of-range or non-finite values. `Wave.apply(patch)` validates before writing. Changed parameters reach the audio thread together with host gesture notifications. Returns false for no change. End overlapping drags first. Add `{session:{key:data}}` as the second argument to commit private data in the same message.

`Wave.onEdit(({before,after}) => …)` observes local changes only, grouped by gesture or apply. It returns cleanup. Use `Wave.subscribe` for live values including host automation.

## Libraries

At plugin scope add just the scripts you need before `view "View.html";`. Scripts run in declaration order after the bridge, before the document. `script "Panel.js";` bundles a local classic script. Build dependencies into that file. Use `wave ui Name.wave --out Wave.d.ts` for types.

- `script "wave:presets";` → `const bank = WavePresets([{name:"Soft",set:{mix:0.2}}]); bank.load("Soft"); bank.save("Mine");`. Export `JSON.stringify(bank)` for `wave sweep --presets`.
- `script "wave:compare";` → after `await Wave.ready` use `const ab = WaveCompare({key:"ab"}); ab.copy(); ab.swap(); ab.select("A");`. Omit key for temporary A/B. Optional `ids` restricts the controls.
- `script "wave:history";` → `const h = WaveHistory(100); h.undo(); h.redo();`. Session restore clears history. Dispose listeners with `h.dispose()` and `ab.dispose()`.

## Session

Wait for `await Wave.ready` before capturing initial values or reading saved data. `Wave.session.set("panel", {tab:2})` saves plugin-private JSON with this native instance. `Wave.session.get("panel")` returns a copy or undefined. Set undefined to delete a key. The whole record is capped at 64 KiB. `Wave.session.onRestore(fn)` returns cleanup. A web preview stores the data for this page only.

Use parameters for sound. They work with the editor closed. Session data is for library state, e.g. the inactive side of an A/B comparison. Preset banks can use `Wave.session.set("bank",bank.toJSON())` and `WavePresets(Wave.session.get("bank"))`.
