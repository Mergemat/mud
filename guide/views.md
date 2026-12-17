# MUD views

## View

`Sound.mud` owns DSP and parameters. `View.mudx` owns appearance and interaction. Native MUDX compiles to a scene without a browser runtime. Omitting the view gives a numeric inspector.

`mud init` connects both files. Drag vertically to edit `params.amount`. For a bare processor, run `mud new View.mudx`, change both bindings to your parameter ID and add `view "View.mudx";` inside the plugin.

Use `mud guide headless` for gestures, `mud guide style` for appearance, `mud guide canvas` for drawing, `mud guide "signals UI"` for measurements and `mud guide shader` for GPU layers.

Run `mud check Name.mud`. Preview with `mud snapshot Name.mud --time 1.25`. For actual AU and VST3 images run `mud build Name.mud` then `mud validate Name.mud --editor --capture out/native`. For an explicit HTML view see `mud guide API`.

## MUDX

`View.mudx` exports one default function returning a Panel. Its width and height set the design coordinates. Assign bounds to each drawing or input layer. Children use local coordinates. Group, Row and Column arrange children.

`bind={params.amount}` connects a gesture to the processor. A Value with the same binding follows edits and host automation. A Canvas can read the parameter using `c.normalized(c.param)`. Set `source={analysis.name}` for a measured signal.

Use `mud guide style` for appearance, `mud guide headless` for input and `mud guide components` for reuse. Run `mud ui Sound.mud --out MUD.d.ts` for the project's types.

## Style

Edit `View.mudx`. Gesture regions handle input. Edit their children to change what appears inside them. Keep `bind` intact to preserve automation.

- Panel uses `background`. Text and Value accept `fontFamily`, `fontSize`, `weight`, `align` and `color`.
- Shapes accept `fill`, `endColor`, `stroke` and `strokeWidth`.
- For local CSS, add `import "./Style.css";` and set `className="name"` on the layer. Define `.name` in that file. Use `font-size`, `font-weight`, `text-align` and `stroke-width` in CSS. Explicit props override class rules. Inline `style` takes precedence.
- For drawing code, edit the Canvas `onDraw` function or the file referenced by Shader `src`. See `mud guide canvas` and `mud guide shader`.

## Headless controls

MUDX regions handle gestures, keyboard and accessibility. Children draw the artwork.

```mudx
<Knob bind={params.drive} width={90} height={90}>
    <Canvas bind={params.drive} width={90} height={90} onDraw={paint} />
</Knob>
```

Read `c.normalized(c.param)` in `function paint(c: Canvas2D)`. Drag Knob vertically. Slider follows the pointer horizontally or with `orientation="vertical"`. XYPad takes `bindX={params.drive} bindY={params.mix}`. Shift gives finer steps. Enter edits a number. Double-click resets.

Toggle switches endpoints. Select opens a Choice menu. Both take `bind`. Button takes one of `action="undo"`, `label="High" bind={params.quality} value={4}` or `label="Invert" onClick={invert}`. A click handler uses Canvas2D and can edit parameters with `c.set`. Supply `id="invert"` for native rehearsal. See `mud guide Canvas` and `mud guide Actions`.

## Components

A local function can receive a parameter reference. Its caller supplies the bounds and binding.

```mudx
function Reading({ p, w, h }: { p: Param; w: number; h: number }) {
    return <Value width={w} height={h} bind={p} />
}
```

Use `<Reading p={params.amount} w={100} h={24} />` inside a Panel. Props accept number, string, Param, Analysis or Signal. Use static literals or references. Pass named Canvas handlers. No hooks or inline expressions. See `mud guide imports` for sharing components and `mud guide style` for appearance.

## Imports

In `Reading.mudx` add `export` to the function from `mud guide components`. In `View.mudx` use `import { Reading } from "./Reading.mudx";`. An alias uses `import { Reading as Display } from "./Reading.mudx";`. A default export uses `export default function Reading(...)` and `import Reading from "./Reading.mudx";`.

Named Canvas callbacks can also be exported. Each file owns its state and CSS. Paths resolve beside the importing file and stay inside the entry view folder. Use explicit extensions. Use `mud new Library.mudx --library` to copy `mud/ui`. No external packages or cycles. Check the full graph with `mud check Sound.mud`.

## Dial

For a ready-made rotary face, import the optional `Dial` from `mud/ui`.

```mudx
import { Dial } from "mud/ui";
export default function View() {
    return <Panel width={120} height={120}>
        <Dial x={20} y={20} width={80} height={80} bind={params.amount} />
    </Panel>
}
```

Set `color` for the pointer and arc, `stroke` for the track and `strokeWidth` for both. To change the geometry, draw inside a Knob or copy the source with `mud new Library.mudx --library`.

## Signals UI

Declare engine measurements in the plugin body, outside process.

```
analysis {
    before = spectrum(input);
    after = spectrum(output);
    gain = value(reduction);
}
```

Import `{ Spectrum }` from `"mud/ui"`. Place `<Spectrum width={360} height={150} source={analysis.after} />` in MUDX. Other plots use Waveform or Spectrogram. Use `<Readout source={analysis.gain} width={90} height={24} />` to show the latest left-channel value of `observe reduction = ...;` in process. Compute anything that changes sound inside DSP. Readout also supports rms, peak, monoLoss, correlation and peakHz. Spectrogram uses output. Spectrum accepts input, output or delta. Level differences include all processing. For offline measurements including LUFS use `mud analyze`.

## Signal drawing

Use `<Canvas width={360} height={150} source={analysis.after} onDraw={paint} />`. In `function paint(c: Canvas2D)` read `c.live`, `c.rate`, `c.band(2000,4000)` (peak dB, signed for delta), `c.binHz(i)` or `c.sample(i)`. For scalar metrics or value(tap) use `c.signal`. `c.history(x,hz)` reads output dB, newest column 179. `c.frequency(t)` and `c.intensity(db)` map log Hz and level using Canvas limits. In onFrame use `c.envelope(slot,value,attackMs,releaseMs)` and `c.hold(slot,value,ms,decayPerSecond)`. Slots 0–2048 are private to each layer. Import Spectrum, Waveform or Spectrogram from `"mud/ui"`, or copy their source with `mud new Local.mudx --library`. Spectrum accepts smoothOctaves, attackMs and releaseMs.

## Assets

Place `<Image src="./Bands.png" width={160} height={90} fit="contain" />` or `<Mesh src="./Model.obj" width={200} height={200} rotateX={0.3} rotateYSlot={0} perspective={0.55} color="#66bfff" />` inside the Panel. Local assets resolve beside the defining module and embed at build time. Write radians to slot 0 with `c.uniform(0,c.time)` in a Canvas onFrame handler to rotate the mesh. Mesh uses projected triangles and depth buffering. For custom materials, simulations or texture sampling see `mud guide Shader` and `mud guide Shader feedback`.

## Actions

Use Action around your own button art. Names are saveA, saveB, recallA, recallB, undo and redo.

```mudx
<Action action="recallA" width={60} height={34}>
    <Text width={60} height={34} align="center">A</Text>
</Action>
```

These are editor operations. They edit the same host parameters as dials. Host automation never creates undo steps. A/B and bounded undo history are stored per native plugin instance in session state. The web preview keeps them for the page lifetime. Use `mud guide quality` for selectable oversampling.

## Canvas

In View.mudx put editor state and handlers beside your components.

```mudx
let x = 20;
function move(c: Canvas2D) {
    if (c.down) { x = c.x; c.set(params.mix,x/c.width); }
}
function paint(c: Canvas2D) {
    c.color(1,0.4,0.2,1);
    c.beginPath();
    c.circle(x,c.height/2,12);
    c.fill();
}
```

Inside Panel use `<Canvas width={400} height={200} label="Mix" onDraw={paint} onPointerMove={move} onPointerDown={move}/>`. onDraw reads state. onFrame updates it using c.dt in seconds. onPointerUp, onDoubleClick, onWheel and onKeyDown also accept named callbacks. Use numbers, fixed Float32Array buffers, Math, braced if, constant for loops and semicolons. Run `mud ui Name.mud --out MUD.d.ts` for the complete Canvas2D API. See `mud guide rehearse` for live tests.

## Canvas brushes

Use `<Canvas bind={params.drive} onDraw={paint} width={80} height={80}/>` and read `c.normalized(c.param)` for 0–1 or `c.get(c.param)` in physical units. Add `state="local"` for independent fields per Canvas. Call `c.uniform(slot,value)` in onFrame or input events and read `c.read(slot)` across layers, slots 0–63.

`c.linearGradient(x0,y0,x1,y1)` or `c.radialGradient(x,y,r)` starts a brush. Add `c.stop(position,r,g,b,a)` in 0–1. For masks use `c.clip()`, `c.clipEvenOdd()` or `c.fillEvenOdd()`. Scope `c.shadow(dx,dy,radius,r,g,b,a)`, `c.glow(radius,r,g,b,a)` and `c.blur(radius)` with save and restore. Blur radii cap at 64. Use a shader for dense particle fields.

## Shader

Set `fps={60}` (30 default, 120 max), `scale={1}` (0.25–2), `samples={4}` (1, 2, 4). Canvas `c.uniform(i,value)` writes `u.custom[i]`, slots 0–63. `image="./Noise.png"` adds `mudImage(uv)`.

`<Shader src="Orb.wgsl" width={400} height={220} fill="#221c33" />` runs local WGSL.

```wgsl
fn mud(uv: vec2f) -> vec4f {
    return vec4f(uv,0.5 + 0.5 * sin(u.time),1.0);
}
```

UV starts top left. Return straight RGBA. Read u.resolution, u.time (s), u.rate, u.live, normalized u.params[i] and u.input[i], u.output[i], u.delta[i] in dB (bins 0..2048). Targets Metal, WebGPU and optional Vulkan. Web previews show fill for .metal or missing WebGPU. Verify Metal with `mud rehearse FILE --build --capture out/take`. See `mud guide Shader feedback`.

## Shader feedback

With `passes={2}` through `passes={4}`, branch on `passInfo.index` (u32, starts at zero). Pass 0 stores signed RGBA16Float simulation data for this frame. `mudPrevious(uv)` reads last frame’s pass 0. `mudSource(uv)` reads this frame’s preceding pass, or the previous frame in pass 0. `passInfo.dt` is seconds since the previous frame (max 0.1). `passInfo.frame` and `passInfo.count` are u32. Final pass returns straight RGBA. Resize clears history. Verify a sequence with `mud rehearse FILE --build --duration 1 --fps 60 --capture out/take`.

## API

In the view `window.MUD` is ready before your scripts. Read `MUD.name`, `MUD.params`, `MUD.values[id]` and `MUD.tempo`. Values use physical units. Bind a dial with `MUD.drag(el,id)`, or bracket `MUD.set(id,x)` with `begin(id)` and `end(id)`.

- `MUD.subscribe(({values,peak,scope,tempo}) => {})` runs immediately and on changes.
- `MUD.onAudio(fn)` supplies aligned full-rate stereo input and output.
- `MUD.onSpectrum(fn)` supplies FFT bins, dBFS and Hz.

Each registration returns cleanup. See `mud guide MUD.onAudio` or another method for details. `mud ui Name.mud --out MUD.d.ts` writes TypeScript declarations with the actual control IDs. Rebuild after editing your model. `mud guide interactions` tests the result and `mud guide player` covers the separate playback strip.

## Gestures

Give any custom dial vertical drag, pointer capture, Shift fine adjustment, double-click reset, keyboard control and accessibility metadata. The element and its artwork are yours.

```html
<div id="dial" style="touch-action:none">↑</div>
<script>
const p = MUD.params[0]
const dial = document.getElementById("dial")
const detach = MUD.drag(dial, p.id, {pixels:180})
const stop = MUD.subscribe(({values}) => {
  const t = (values[p.id] - p.min) / (p.max - p.min)
  dial.style.transform = "rotate(" + (270*t - 135) + "deg)"
})
// Before removing this dial call stop() and detach().
</script>
```

The default travel is 180 CSS pixels. `mud guide controls` lists exact keys, pointer behavior and ARIA. For custom Canvas hit testing see `mud guide MUD.set`.

## Controls

For MUDX use `mud guide headless`. In HTML use `MUD.drag(el,id,{axis:"horizontal",bindY:"mix"})` for a pad. Omit bindY for one axis. `MUD.isEditing(id)` checks for a gesture.

`MUD.drag(el,id)` binds one slider with pointer capture. Up adds one full range over 180 CSS pixels or the supplied `pixels`. Right or Up adds 1%, Left or Down subtracts 1%. PageUp or PageDown moves 10%. Shift divides each step or drag by ten. Home and End select the limits. Double-click resets to the default.

The binding sets slider ARIA metadata, label and tabindex. You provide `touch-action:none`, unit formatting (`aria-valuetext`) and optional typed input (`mud guide entry`). A host gesture ends on release, pointer cancellation, lost capture, window blur or detach. The returned cleanup restores the original attributes. Rebinding an element calls its old cleanup first. See `mud guide interactions` for a test.

## MUD.set and bindings

Use `p.label ?? p.id` when showing a name and `p.id` to bind a control. Wrap each gesture in `MUD.begin(id)` and `MUD.end(id)`. Repeated calls are safe. Until the gesture ends, host updates leave that control alone. Window blur ends active gestures. `MUD.set(id, value)` takes a finite number and clamps it to the range. Never write directly to `MUD.values`.

## MUD.params

- `MUD.name` identifies the plugin. `MUD.params` lists the controls in declaration order with `id`, `unit`, `min`, `max`, `default` and `smooth_ms`. Read `MUD.values[id]` in declared units. `MUD.native` is true when connected to the native plugin host.

- A `Choice` has `p.choices` in display order. Each option has a `label` and a numeric `value`. The default editor creates a plain select. In a custom view send `MUD.begin("quality"); MUD.set("quality", "High"); MUD.end("quality");` or pass the numeric value. Read the current number from `MUD.values.quality`. See `mud guide oversampling`.

## Meters

Use `MUD.subscribe` for left and right sample peaks. Convert a positive linear amplitude with `20 * Math.log10(amplitude)`. Show silence below the display floor. Hold brief peaks, label dBFS and keep values over 0 visible. `scope` is a short mono trace. It can hide opposite-polarity content and aliases high frequencies when used for an FFT.

Use `MUD.onSpectrum` for a live input/output frequency plot, or `MUD.onAudio` for custom analysis. Both use the full sample rate. Label Hz using the actual bin spacing, retain the strongest bin per pixel and clear stale history after a discontinuity. A display can miss audio between updates. For integrated LUFS, true peak or exact measurements across a file, run `mud analyze WAV --plot levels.png`.

## MUD.subscribe

- `MUD.subscribe(fn)` immediately delivers `{values, peak, scope, tempo}` and returns an unsubscribe function. Peak is a linear left/right sample-peak pair before listening protection. Values above 1 indicate levels above 0 dBFS. Scope is a rolling mono trace, empty or zero-padded until audio arrives. Copy it for history. `values` is the same live object as `MUD.values`. Copy it with `{...values}` for history. Successful changes to `MUD.set` publish synchronously. The host leaves an active gesture alone. Render through `requestAnimationFrame`. A slow view can miss display frames.

## MUD.tempo

- `MUD.tempo` and the subscription's `tempo` expose `{bpm, beatMs, hasTempo}`. At 96 BPM a quarter note lasts 625 ms. With no supplied tempo, the fallback is 120 BPM, 500 ms and `hasTempo: false`. An explicit `--bpm 120` gives `hasTempo: true`.

## Snapshot

- Use `mud ui FILE --out out/view.html` for a generated preview with the bridge embedded or `mud web FILE --out out/play.html` for audio. `mud snapshot FILE --set id=0.5 --out out/view.png` checks the editor in WebKit. Use `--script test.js` to run an async JavaScript body and return a JSON value. Throw to fail. `--width` and `--height` set the viewport.

For the whole player use `mud snapshot out/play.html --out out/player.png`. This includes the transport. `geometry` and `--script` target the embedded editor. `player.geometry` describes the full viewport. On either input, `--time 2` replays the audio before the test runs. HTML uses the first embedded loop and tempo, up to 30 seconds. Use a `.mud` source for `--input` and `--bpm`.

Open only trusted views. Static previews have no upstream audio or host automation.

## Layouts

`mud snapshot Name.html --time 2 --canvas --sizes 390x690,640x500,900x600` checks up to 12 sizes in one WebKit session. Works on `Name.mud` too. The replay and optional `--script test.js` run once at the first size. No images unless you add `--out new-directory --scale 1`.

Use `--fields layouts.issues` for suspected clipping, overlap or text overflow. Single size uses `--fields layout.issues`. Scroll and unlabeled counts are separate. `--canvas` includes visible Canvas 2D labels. These are hints. Custom clip paths, WebGL, images, closed shadow roots and intentional overlaps need visual judgment. Inspect one size with `--width 640 --height 400 --scale 1 --out check.png`.

## MUD.onSpectrum

```js
const stop = MUD.onSpectrum(({rate, binHz, input, output, delta, stopped}) => {
  const k = Math.round(16000 / binHz)
  if (!stopped && k < input.length) displayLevels(input[k], output[k], delta[k])
})
// Call stop() to unsubscribe.
```

Each event has 2,049 bins from DC through Nyquist, a 4,096-sample Hann window at the host rate and a floor of −144 dBFS. The bridge averages stereo power so opposite channels do not cancel. Values are one-sided peak dBFS. A tone between bins spreads across its neighbors. `delta` is output minus input in dB, an observed change that can include modulation, distortion or delay. The input history is delayed to match the plugin's declared latency. Treat near-silent bins cautiously.

## MUD.onAudio

For your own processing use `MUD.onAudio(({rate,input,output})=>{})`. Each side is a pair of 4,096-sample Float32Arrays, left and right, oldest first. Both APIs are opt-in. Frames may overlap or skip. Use `stopped` and `discontinuity` to clear history. The display runs near 30 Hz and targets 60 Hz for active analysis above 96 kHz. `validFrames` counts aligned input/output pairs after latency. The 256-point `scope` is a decimated waveform. Use the full-rate feeds for FFTs.

## History

For scrolling displays, read `endFrame` (exclusive sample count in this stream) and `validFrames` (real samples at the end, up to 4096). `advanceFrames` gives elapsed samples since the preceding delivery. `gapFrames` gives the number missing between these windows. Both are null at a new segment, stop or unknown offset. A positive gap means the display missed samples. Use the offline CLI to measure the whole recording. These counters describe the display stream, independent of the DAW playhead.

```js
MUD.onAudio(({output, validFrames, advanceFrames, gapFrames, discontinuity, stopped}) => {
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

`mud snapshot FILE --input dry.wav --time 1.5 --bpm 90 --out reactive.png` renders the actual kernel and replays recent frames ending at 1.5s before capture. For a first look use `--scale 1` (900×560) to keep the layout with a quarter of the pixels. The default `--scale 2` captures 1800×1120. Use `--no-image --script check.js --fields script,errors` to run a test without writing an image. Use `--time` alone for the demo or an HTML player’s own loop. Use `--history 3` to feed a scrolling analyzer 90 updates at 48 kHz (default 0.2 s, limit 6 s). `--script check.js` runs afterward and can return JSON or throw.

For a tested `check.js` use `mud guide interactions`. For a numeric field see `mud guide entry`.

## Interactions

Test a `MUD.drag` dial from `mud guide gestures` with `mud snapshot FILE --no-image --script check.js --fields script,errors`. Use a starting value below the maximum. This `check.js` simulates a drag and keyboard edit.

```js
const el = document.getElementById("dial")
const id = MUD.params[0].id
const start = MUD.values[id]
function point(type, clientY) {
  el.dispatchEvent(new PointerEvent(type, {
    pointerId:7, clientY, bubbles:true, cancelable:true
  }))
}
point("pointerdown", 100)
point("pointermove", 80)
point("pointerup", 80)
const dragged = MUD.values[id]
for (const type of ["keydown","keyup"])
  el.dispatchEvent(new KeyboardEvent(type, {key:"ArrowDown", bubbles:true}))
if (dragged <= start || MUD.values[id] >= dragged) throw Error("Dial did not move")
return {start, dragged, end:MUD.values[id]}
```

## Entry

Use bubbling `focusin` and `focusout` for numeric fields. An offscreen WebKit page can change `document.activeElement` without dispatching window focus. Add this to your view.

```html
<input type="number" aria-label="Amount" id="entry">
<script>
const n = document.getElementById("entry")
const id = MUD.params[0].id
n.addEventListener("focusin", () => MUD.begin(id))
n.addEventListener("focusout", () => MUD.end(id))
n.oninput = () => {
  if (Number.isFinite(n.valueAsNumber)) MUD.set(id, n.valueAsNumber)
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
return MUD.values[MUD.params[0].id]
```

## Patches

`MUD.capture()` returns a frozen map in parameter units. Pass an ID list for partial snapshots. `MUD.validate({quality:"High",mix:0.7})` resolves names to numbers and rejects unknown, out-of-range or non-finite values. `MUD.apply(patch)` validates before writing. Changed parameters reach the audio thread together with host gesture notifications. Returns false for no change. End overlapping drags first. Add `{session:{key:data}}` as the second argument to commit private data in the same message.

`MUD.onEdit(({before,after}) => …)` observes local changes only, grouped by gesture or apply. It returns cleanup. Use `MUD.subscribe` for live values including host automation.

## Libraries

At plugin scope add just the scripts you need before `view "View.html";`. Scripts run in declaration order after the bridge, before the document. `script "Panel.js";` bundles a local classic script. Build dependencies into that file. Use `mud ui Name.mud --out MUD.d.ts` for types.

- `script "mud:presets";` → `const bank = MUDPresets([{name:"Soft",set:{mix:0.2}}]); bank.load("Soft"); bank.save("Mine");`. Export `JSON.stringify(bank)` for `mud sweep --presets`.
- `script "mud:compare";` → after `await MUD.ready` use `const ab = MUDCompare({key:"ab"}); ab.copy(); ab.swap(); ab.select("A");`. Omit key for temporary A/B. Optional `ids` restricts the controls.
- `script "mud:history";` → `const h = MUDHistory(100); h.undo(); h.redo();`. Session restore clears history. Dispose listeners with `h.dispose()` and `ab.dispose()`.

## Session

Wait for `await MUD.ready` before capturing initial values or reading saved data. `MUD.session.set("panel", {tab:2})` saves plugin-private JSON with this native instance. `MUD.session.get("panel")` returns a copy or undefined. Set undefined to delete a key. The whole record is capped at 64 KiB. `MUD.session.onRestore(fn)` returns cleanup. A web preview stores the data for this page only.

Use parameters for sound. They work with the editor closed. Session data is for library state, e.g. the inactive side of an A/B comparison. Preset banks can use `MUD.session.set("bank",bank.toJSON())` and `MUDPresets(MUD.session.get("bank"))`.
