# MUD views

## View

`Sound.mud` owns DSP and parameters. `View.mudx` owns appearance and interaction. Native MUDX compiles to a scene without a browser runtime. Omitting the view gives a numeric inspector.

`mud init` connects both files. Drag vertically to edit `params.amount`. For a bare processor, run `mud new View.mudx`, change both bindings to your parameter ID and add `view "View.mudx";` inside the plugin.

Use [Headless controls](views.md#headless-controls) for gestures, [Style](views.md#style) for appearance, [Canvas](views.md#canvas) for drawing, [Signals UI](views.md#signals-ui) for measurements and [Shader](views.md#shader) for GPU layers.

Run `mud check Name.mud`. Preview with `mud snapshot Name.mud --time 1.25`. For actual AU and VST3 images run `mud build Name.mud` then `mud validate Name.mud --editor --capture out/native`. For an explicit HTML view see [API](html.md#api).

## MUDX

`View.mudx` exports one default function returning a Panel. Its width and height set the design coordinates. Assign bounds to each drawing or input layer. Children use local coordinates. Group, Row and Column arrange children.

For a second layout, set `compactWidth` and `compactHeight` on Panel. Move groups using `compactX` and `compactY` in parent coordinates. For example, in a 480×140 panel with a 240×280 compact layout, `<Group x={240} compactX={0} compactY={140}>` moves the right column below the left. The editor picks the layout with the larger fitting scale. Gestures, drawings and accessibility targets move together.

`bind={params.amount}` connects a gesture to the processor. A Value with the same binding follows edits and host automation. A Canvas can read the parameter using `c.normalized(c.param)`. Set `source={analysis.name}` for a measured signal.

Use [Style](views.md#style) for appearance, [Headless controls](views.md#headless-controls) for input and [Components](views.md#components) for reuse. Run `mud ui Sound.mud --out MUD.d.ts` for the project's types.

## Style

Edit `View.mudx`. Gesture regions handle input. Edit their children to change what appears inside them. Keep `bind` intact to preserve automation.

- Panel uses `background`. Text and Value accept `fontFamily`, `fontSize`, `weight`, `align` and `color`.
- Box and Ellipse accept `fill`, `endColor`, `stroke` and `strokeWidth`.
- Path requires a width and height. Use absolute `M L Q C Z` commands, with explicit endpoints for horizontal and vertical lines. Example `<Path width={96} height={24} d="M0 12 L96 12" strokeWidth={1} />`
- For local CSS, add `import "./Style.css";` and set `className="name"` on the layer. Define `.name` in that file. Use `font-size`, `font-weight`, `text-align` and `stroke-width` in CSS. Explicit props override class rules. Inline `style` takes precedence.
- For drawing code, edit the Canvas `onDraw` function or the file referenced by Shader `src`. See [Canvas](views.md#canvas) and [Shader](views.md#shader).

## Headless controls

MUDX regions handle gestures, keyboard and accessibility. Children draw the artwork.

```mudx
<Knob bind={params.drive} width={90} height={90}>
    <Canvas bind={params.drive} width={90} height={90} onDraw={paint} />
</Knob>
```

Read `c.normalized(c.param)` in `function paint(c: Canvas2D)`. Drag Knob vertically. Slider follows the pointer horizontally or with `orientation="vertical"`. XYPad takes `bindX={params.drive} bindY={params.mix}`. Shift gives finer steps. Enter edits a number. Double-click resets.

Toggle switches endpoints. Select opens a Choice menu. Both take `bind`. Button takes one of `action="undo"`, `label="High" bind={params.quality} value={4}` or `label="Invert" onClick={invert}`. A click handler uses Canvas2D and can edit parameters with `c.set`. Supply `id="invert"` for native rehearsal. See [Canvas](views.md#canvas) and [Actions](views.md#actions).

## Components

A local function can receive a parameter reference. Its caller supplies the bounds and binding.

```mudx
function Reading({ p, w, h }: { p: Param; w: number; h: number }) {
    return <Value width={w} height={h} bind={p} />
}
```

Use `<Reading p={params.amount} w={100} h={24} />` inside a Panel. Props accept number, string, Param, Analysis or Signal. Use static literals or references. Pass named Canvas handlers. No hooks or inline expressions. See [Imports](views.md#imports) for sharing components and [Style](views.md#style) for appearance.

## Imports

In `Reading.mudx` add `export` to the function from [Components](views.md#components). In `View.mudx` use `import { Reading } from "./Reading.mudx";`. An alias uses `import { Reading as Display } from "./Reading.mudx";`. A default export uses `export default function Reading(...)` and `import Reading from "./Reading.mudx";`.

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

## Meter

Pair this `View.mudx` with [Knob and meter](start.md#knob-and-meter). The optional `Dial` writes the gain parameter and `Readout` displays the peak MUD measures in dBFS.

```mudx
import { Dial } from "mud/ui";

export default function View() {
    return <Panel width={320} height={128}>
        <Dial bind={params.trim}
            x={24} y={24} width={80} height={80} />
        <Readout source={analysis.level}
            x={132} y={46} width={160} height={36} />
    </Panel>
}
```

For a meter with your own geometry use [Signal drawing](views.md#signal-drawing). For input and output spectra use [Signals UI](views.md#signals-ui). Check the panel with `mud snapshot Level.mud --time 1`.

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

## Sample timeline

For a sample timeline, read `c.clipMs` (duration) and `c.clipMin(x)`, `c.clipMax(x)`, `c.clipPeak(x)` or `c.clipRms(x)` at normalized positions 0–1. The loader computes 2048 bins over both channels. Use a `value` tap for the DSP cursor. In the native editor `c.midiNote(key)` reads held velocity from the host. A rehearsal event `{"type":"note","at":0.1,"key":60,"velocity":110}` presses a key. Send velocity 0 to release it.

## Signal drawing

Use `<Canvas width={360} height={150} source={analysis.after} onDraw={paint} />`. In `function paint(c: Canvas2D)` read `c.live`, `c.rate`, `c.band(2000,4000)` (peak dB, signed for delta), `c.binHz(i)` or `c.sample(i)`. For scalar metrics or value(tap) use `c.signal`. `c.history(x,hz)` reads output dB, newest column 179. `c.frequency(t)` and `c.intensity(db)` map log Hz and level using Canvas limits. In onFrame use `c.envelope(slot,value,attackMs,releaseMs)` and `c.hold(slot,value,ms,decayPerSecond)`. Slots 0–2048 are private to each layer. Import Spectrum, Waveform or Spectrogram from `"mud/ui"`, or copy their source with `mud new Local.mudx --library`. Spectrum accepts smoothOctaves, attackMs and releaseMs.

## Assets

Each local PNG or OBJ source is limited to 2 MiB. All expanded props and assets share a second 2 MiB limit. Each Image costs at least 64 KiB and each Mesh at least 128 KiB, even if several layers use the same file. Images count after re-encoding and base64 expansion. Use Canvas for repeated marks or bake static layers together.

Place `<Image src="./Bands.png" width={160} height={90} fit="contain" />` or `<Mesh src="./Model.obj" width={200} height={200} rotateX={0.3} rotateYSlot={0} perspective={0.55} color="#66bfff" />` inside the Panel. Local assets resolve beside the defining module and embed at build time. Write radians to slot 0 with `c.uniform(0,c.time)` in a Canvas onFrame handler to rotate the mesh. Mesh uses projected triangles and depth buffering. For custom materials, simulations or texture sampling see [Shader](views.md#shader) and [Shader feedback](views.md#shader-feedback).

## Actions

Wrap your own button art in Action. Use saveA, saveB, recallA, recallB, undo or redo. Native sample controls use `sampleOpen`, `sampleClear` and `<Text status="sample">Open sample</Text>`. See [Sample files](language.md#sample-files).

```mudx
<Action action="recallA" width={60} height={34}>
    <Text width={60} height={34} align="center">A</Text>
</Action>
```

These are editor operations. They edit the same host parameters as dials. Host automation never creates undo steps. A/B and bounded undo history are stored per native plugin instance in session state. The web preview keeps them for the page lifetime. Use [Oversampling](language.md#oversampling) for selectable oversampling.

## Preset bank

For a factory bank add `presets = "bank.json"` to `mud.toml`. The file is a JSON array beside the manifest, e.g. `[{"name":"Soft","set":{"gain":0.3}}]`. Values use physical units. Unspecified controls return to their defaults. The host lists Default first. `presetMenu` opens the bank and native preset file commands. Use `presetPrev`, `presetNext` and `<Text status="preset">Default</Text>` for navigation and the current name. Saving a user preset collects the loaded sample beside the `.mudpreset` file. Move the folder together. If the editor shows a missing sample, load the replacement and save again. Controls added since the preset was created start at their declared defaults.

## Canvas

Use a constant loop such as `for (let i = 1; i < 12; i++) { c.lineTo(i * 10, 20); }`. The start is a nonnegative integer below the upper bound. The bound is at most 16384 and the callback is limited to 65536 operations after loop expansion. For rounding use `Math.round(x)`, `Math.floor(x)` or `Math.ceil(x)`. Halfway values round toward positive infinity with `Math.round`.

In View.mudx put editor state and handlers beside your components. Canvas expressions support `%` and `%=` with JavaScript remainder semantics. For major ticks use `if (i % 5 == 0) { c.fillRect(i*4,0,1,8); }`.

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

Inside Panel use `<Canvas width={400} height={200} label="Mix" onDraw={paint} onPointerMove={move} onPointerDown={move}/>`. onDraw reads state. onFrame updates it using c.dt in seconds. onPointerUp, onDoubleClick, onWheel and onKeyDown also accept named callbacks. Use numbers, fixed Float32Array buffers, Math, braced if, constant for loops and semicolons. Run `mud ui Name.mud --out MUD.d.ts` for the complete Canvas2D API. See [Rehearse](products.md#rehearse) for live tests.

## Canvas brushes

Use `<Canvas bind={params.drive} onDraw={paint} width={80} height={80}/>` and read `c.normalized(c.param)` for 0–1 or `c.get(c.param)` in physical units. Add `state="local"` for independent fields per Canvas. Call `c.uniform(slot,value)` in onFrame or input events and read `c.read(slot)` across layers, slots 0–63.

`c.linearGradient(x0,y0,x1,y1)` or `c.radialGradient(x,y,r)` starts a brush. Add `c.stop(position,r,g,b,a)` in 0–1. For masks use `c.clip()`, `c.clipEvenOdd()` or `c.fillEvenOdd()`. Scope `c.shadow(dx,dy,radius,r,g,b,a)`, `c.glow(radius,r,g,b,a)` and `c.blur(radius)` with save and restore. Blur radii cap at 64. Use a shader for dense particle fields.

## Raster

`c.raster(w,h)` starts a frame of up to 65,536 cells. Use `c.pixel(x,y,level)` to map 0–1 through the Canvas fill, endColor and color. Finish with `c.blit()` or `c.blitNearest()` to keep individual cells sharp.

## Shader

Set `fps={60}` (30 default, 120 max), `scale={1}` (0.25–2), `samples={4}` (1, 2, 4). Canvas `c.uniform(i,value)` writes `u.custom[i]`, slots 0–63. `image="./Noise.png"` adds `mudImage(uv)`.

`<Shader src="Orb.wgsl" width={400} height={220} fill="#221c33" />` runs local WGSL.

```wgsl
fn mud(uv: vec2f) -> vec4f {
    return vec4f(uv,0.5 + 0.5 * sin(u.time),1.0);
}
```

UV starts top left. Return straight RGBA. Read u.resolution, u.time (s), u.rate, u.live, normalized u.params[i] and u.input[i], u.output[i], u.delta[i] in dB (bins 0..2048). Targets Metal, WebGPU and optional Vulkan. Web previews show fill for .metal or missing WebGPU. Verify Metal with `mud rehearse FILE --build --capture out/take`. See [Shader feedback](views.md#shader-feedback).

## Shader feedback

With `passes={2}` through `passes={4}`, branch on `passInfo.index` (u32, starts at zero). Pass 0 stores signed RGBA16Float simulation data for this frame. `mudPrevious(uv)` reads last frame’s pass 0. `mudSource(uv)` reads this frame’s preceding pass, or the previous frame in pass 0. `passInfo.dt` is seconds since the previous frame (max 0.1). `passInfo.frame` and `passInfo.count` are u32. Final pass returns straight RGBA. Resize clears history. Verify a sequence with `mud rehearse FILE --build --duration 1 --fps 60 --capture out/take`.

## Snapshot

- Use `mud ui FILE --out out/view.html` for a generated preview with the bridge embedded or `mud web FILE --out out/play.html` for audio. `mud snapshot FILE --set id=0.5 --out out/view.png` checks the editor in WebKit. Use `--script test.js` to run an async JavaScript body and return a JSON value. Throw to fail. `--width` and `--height` set the viewport.

For the whole player use `mud snapshot out/play.html --out out/player.png`. This includes the transport. `geometry` and `--script` target the embedded editor. `player.geometry` describes the full viewport. On either input, `--time 2` replays the audio before the test runs. HTML uses the first embedded loop and tempo, up to 30 seconds. Use a `.mud` source for `--input` and `--bpm`.

Open only trusted views. Static previews have no upstream audio or host automation.

## Layouts

`mud snapshot Name.html --time 2 --canvas --sizes 390x690,640x500,900x600` checks up to 12 sizes in one WebKit session. Works on `Name.mud` too. The replay and optional `--script test.js` run once at the first size. No images unless you add `--out new-directory --scale 1`.

Use `--fields layouts.issues` for suspected clipping, overlap or text overflow. Single size uses `--fields layout.issues`. Scroll and unlabeled counts are separate. `--canvas` includes visible Canvas 2D labels. These are hints. Custom clip paths, WebGL, images, closed shadow roots and intentional overlaps need visual judgment. Inspect one size with `--width 640 --height 400 --scale 1 --out check.png`.

## Build the editor around the interaction

MUDX compiles to a native scene. Put controls, named callbacks and animation in `View.mudx`. Keep audio state in DSP. Choose the window dimensions and visual language for this instrument. The starter demonstrates binding. Replace its layout and artwork as needed.

- Bind a gesture and its readout to the same parameter. Use a headless Drag, Knob, Slider, Toggle, Select or XYPad and draw the surface as children. For fine control check Shift, numeric entry and reset where supported. Use a Choice for discrete host settings.
- Draw a measurement from the signal it represents. A sample display uses `c.clipMin(x)` and `c.clipMax(x)` with normalized positions. A playhead uses a processor observation. A held-key display uses `c.midiNote(key)`. Verify the editor follows host input and automation without taking keyboard focus on ordinary drags.
- Read a bound parameter in physical units with `c.get(c.param)` or normalized with `c.normalized(c.param)`. For a scalar observation declare `level = value(scaled);` in analysis and read `c.signal` from the bound Canvas. Use attack and release for visible motion. Check the meter settles when audio stops.
- Use local components and imports for repeated interactions. `mud new Local.mudx --library` gives editable component source. Use `html.md` for an explicitly requested HTML editor.

## Review the actual pixels

On macOS use WebKit to check several sizes. On Windows and Linux inspect the native editor in a desktop session.

```sh
mud snapshot Sound.mud --input out/dry.wav --time 1.5 --history 1 --canvas --sizes 640x400,960x600 --out out/layouts
```

Use the intended sizes. Open the PNGs. Inspect labels, units, maximum text widths, contrast, hit areas, clipping and alignment. Check idle, playing and extreme values. Read `layouts.issues` for hints. A clean layout report can miss a blank custom layer. Verify the important control changes the sound and its displayed value follows host edits.

For GPU work use a local WGSL Shader. Feed audio through `u.input`, `u.output` or `u.delta` and per-frame controls through `c.uniform` and `u.custom`. For feedback use the previous frame and elapsed time. Check resize and restart clear stale history. WebKit can display a fallback fill for Metal or unavailable WebGPU. Confirm the actual shader in a built native editor.
