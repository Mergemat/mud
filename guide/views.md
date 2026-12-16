# Views

Declare `view "View.html";` in the plugin. Supply a self-contained HTML document with inline CSS, scripts and assets. The host embeds WebKit. Use DOM, Canvas, SVG or WebGL. The bridge runs before your scripts and injects no styles, widgets or layout. A plugin without a view uses unstyled HTML inputs.

```js
const p = Wave.params[0]
const control = document.querySelector('input')
Object.assign(control, {min: p.min, max: p.max, step: 'any'})
control.onpointerdown = () => Wave.begin(p.id)
control.oninput = () => Wave.set(p.id, control.valueAsNumber)
control.onchange = control.onpointercancel = control.onblur = () => Wave.end(p.id)
const unsubscribe = Wave.subscribe(({values}) => {
  control.value = values[p.id]
})
```

- `Wave.name`, `Wave.params` (id, unit, min, max, default, smooth_ms) and `Wave.values` use declared units.
- Call `begin` and `end` around gestures, including keyboard edits. `set` takes a finite number and clamps it. Never write directly to values.
- `subscribe` immediately sends {values, peak, scope}. Peak is a linear left/right pair. Scope is a mono display trace, empty until audio arrives. Copy it for history. Render through requestAnimationFrame. A slow view can miss display frames.
- Use `wave ui FILE --out out/view.html` for a static editor or `wave web FILE --out out/play.html` for audio. `wave snapshot FILE --set id=0.5 --out out/view.png` checks the editor in WebKit. Use `--script test.js` to run an async JavaScript body and return a JSON value. Throw to fail. `--width` and `--height` set the viewport.

Open only trusted views. Static previews have no upstream audio or host automation.

## Full-rate data for a custom analyzer

```js
const stop = Wave.onSpectrum(({rate, binHz, input, output, delta, stopped}) => {
  const k = Math.round(16000 / binHz)
  if (!stopped && k < input.length) displayLevels(input[k], output[k], delta[k])
})
// Call stop() to unsubscribe.
```

Each event has 2,049 bins from DC through Nyquist, a 4,096-sample Hann window at the host rate and a floor of −144 dBFS. The bridge averages stereo power so opposite channels do not cancel. Values are one-sided peak dBFS. A tone between bins spreads across its neighbors. `delta` is output minus input in dB, an observed change that can include modulation, distortion or delay. The input history is delayed to match the plugin's declared latency. Treat near-silent bins cautiously.

For your own processing use `Wave.onAudio(({rate,input,output})=>{})`. Each side is a pair of 4,096-sample Float32Arrays, left and right, oldest first. Both APIs are opt-in. Frames may overlap or skip. Use `stopped` and `discontinuity` to clear history. Audio delivery is a display feed capped near 30 Hz. The older 256-point `scope` trace is decimated.

WebGL fragment and vertex shaders, 3D geometry and audio-driven uniforms are supported when the embedded browser provides GPU access. Feature-detect context creation, handle context loss, and offer another drawing path. No stylesheet or widget set is injected.

`wave snapshot FILE --input dry.wav --time 1.5 --out reactive.png` renders the actual kernel and replays recent frames ending at 1.5s before capture. Use `--time` alone to drive the editor from the built-in demo. `--script` runs afterward, so a test can inspect your controls or graphics. A snapshot is an offline replay. Use a web player or host to test continuous motion.
