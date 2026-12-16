# Wave views

## View

For an editable starter use `wave new View.html`. Declare `view "View.html";` in the plugin. Supply a self-contained HTML document with inline CSS, scripts and assets. The host embeds WebKit. Use DOM, Canvas, SVG or WebGL. The bridge runs before your scripts and injects no styles, widgets or layout. A plugin without a view uses unstyled HTML inputs. See `wave guide gestures` for an unstyled dial binding.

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

`pixels` is the full travel in CSS pixels. Omit for 180. The binding brackets edits for the host and ends on release, cancellation, lost capture or window blur. For custom hit testing on Canvas see `wave guide Wave.set`.

## Wave.set and bindings

Use `p.label ?? p.id` when showing a name and `p.id` to bind a control. Wrap each gesture in `Wave.begin(id)` and `Wave.end(id)`. Repeated calls are safe. Until the gesture ends, host updates leave that control alone. Window blur ends active gestures. `Wave.set(id, value)` takes a finite number and clamps it to the range. Never write directly to `Wave.values`.

## Wave.params

- `Wave.name` identifies the plugin. `Wave.params` lists the controls in declaration order with `id`, `unit`, `min`, `max`, `default` and `smooth_ms`. Read `Wave.values[id]` in declared units. `Wave.native` is true when connected to the native plugin host.

## Meters

Use `Wave.subscribe` for left and right sample peaks. Convert a positive linear amplitude with `20 * Math.log10(amplitude)`. Show silence below the display floor. Hold brief peaks, label dBFS and keep values over 0 visible. `scope` is a short mono trace. It can hide opposite-polarity content and aliases high frequencies when used for an FFT.

Use `Wave.onSpectrum` for a live input/output frequency plot, or `Wave.onAudio` for custom analysis. Both use the full sample rate. Label Hz using the actual bin spacing, retain the strongest bin per pixel and clear stale history after a discontinuity. A display can miss audio between updates. For integrated LUFS, true peak or exact measurements across a file, run `wave analyze WAV --plot levels.png`.

## Wave.subscribe

- `Wave.subscribe(fn)` immediately delivers `{values, peak, scope, tempo}` and returns an unsubscribe function. Peak is a linear left/right sample-peak pair before listening protection. Values above 1 indicate levels above 0 dBFS. Scope is a rolling mono trace, empty or zero-padded until audio arrives. Copy it for history. `values` is the same live object as `Wave.values`. Copy it with `{...values}` for history. Successful changes to `Wave.set` publish synchronously. The host leaves an active gesture alone. Render through `requestAnimationFrame`. A slow view can miss display frames.

## Wave.tempo

- `Wave.tempo` and the subscription's `tempo` expose `{bpm, beatMs, hasTempo}`. At 96 BPM a quarter note lasts 625 ms. With no supplied tempo, the fallback is 120 BPM, 500 ms and `hasTempo: false`. An explicit `--bpm 120` gives `hasTempo: true`.

## Snapshot

- Use `wave ui FILE --out out/view.html` for a generated preview with the bridge embedded or `wave web FILE --out out/play.html` for audio. `wave snapshot FILE --set id=0.5 --out out/view.png` checks the editor in WebKit. Use `--script test.js` to run an async JavaScript body and return a JSON value. Throw to fail. `--width` and `--height` set the viewport.

For the whole player use `wave snapshot out/play.html --out out/player.png`. This includes the transport. `geometry` and `--script` target the embedded editor. `player.geometry` describes the full viewport. Use a `.wave` source with `--time` to replay audio.

Open only trusted views. Static previews have no upstream audio or host automation.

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

`wave snapshot FILE --input dry.wav --time 1.5 --bpm 90 --out reactive.png` renders the actual kernel and replays recent frames ending at 1.5s before capture. For a first look use `--scale 1` (900×560) to keep the layout with a quarter of the pixels. The default `--scale 2` captures 1800×1120. Use `--no-image --script check.js --fields script,errors` to run a test without writing an image. Use `--time` alone to drive the editor from the built-in demo. Use `--history 3` to feed a scrolling analyzer 90 updates at 48 kHz (default 0.2 s, limit 6 s). `--script check.js` runs afterward and can return JSON or throw.
