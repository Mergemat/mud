# Drawing, physics and input in View.mudx

Use [ordinary components](NATIVE-SYNTAX.md) for controls and text. Add a
`Canvas` anywhere in the paint order when a layer needs custom drawing,
state or hit testing. A [Shader](WGSL.md) can share the same surface by
painting underneath or over it. See [Orbit](../examples/orbit/View.mudx)
for a rotating point cloud, a spring, a history buffer and an XY pad.

## A complete XY pad

For a plugin with `drive` in 0–24 dB and `mix` in 0–1, save this as
`View.mudx` and add `view "View.mudx";` inside the processor declaration.

```mudx
let x = 100;
let velocity = 0;

function aim(c: Canvas2D) {
    if (c.down) {
        c.set(params.drive, 24 * c.x / c.width);
        c.set(params.mix, 1 - c.y / c.height);
    }
}
function spring(c: Canvas2D) {
    const destination = c.width * c.get(params.drive) / 24;
    const h = Math.min(0.025, c.dt);
    velocity += (180 * (destination - x) - 15 * velocity) * h;
    x += velocity * h;
}
function paint(c: Canvas2D) {
    const y = c.height * (1 - c.get(params.mix));
    c.color(1, 0.7, 0.3, 1);
    c.beginPath();
    c.circle(x, y, 12);
    c.fill();
}
export default function View() {
    return <Panel width={600} height={300} background="#15151b">
        <Canvas id="pad" label="Drive and mix" width={600} height={300}
            onPointerDown={aim} onPointerMove={aim}
            onFrame={spring} onDraw={paint} />
    </Panel>
}
```

`mud check Name.mud` checks handlers and bindings. Generate editor types
with `mud ui Name.mud --out MUD.d.ts`. MUD checks the complete [module graph](NATIVE-SYNTAX.md#imports) through the processor entry point.
The compiler lowers named callbacks directly to C++ for plugins and emits
equivalent functions for the web player. Native programs have no JS engine.
Neither target evaluates author code at compile time.

## Ownership and timing

- The processor owns DSP and automation. `c.get(params.drive)` reads the
  physical parameter value. `c.set(params.drive, v)` in an input handler
  routes an edit through the host. Dragged parameters keep a gesture open
  until release. Wrap decorative artwork in a `Knob` or `Slider` for
  host gestures, direct numeric editing and accessibility.
- Each open editor owns one set of top-level fields per module. Canvas
  layers share them by default. Use `state="local"` on a Canvas for a private
  copy of all linked handler state, including imported callbacks. The shared
  set and local copies together allow 1,048,576 numbers. All reset on reopen.
  An editor may be suspended or closed. Keep audio envelopes and LFOs in DSP.
- `onFrame` updates simulation state on the UI thread. A visible native
  canvas with an animation targets 60 updates per second or follows a faster
  shader cadence. The browser shares one animation clock across the scene.
  A Canvas without `onFrame` or clock reads can repaint on demand when
  parameters, measurements or input change. `dt` and `time` are seconds. Live
  frame deltas cap at 100 ms. Integrate fast systems in smaller steps.
  Rehearsal uses the audio clock. Frame updates can also occur between
  requested captures at input event boundaries.
- `onDraw` runs during paint and may run repeatedly between frames.
  It can change locals and draw, but cannot change persistent state or
  host parameters. Coordinates are panel units relative to the canvas.
  Drawing is clipped to its rectangle.
- Spectrum and waveform access requests the existing analysis worker.
  Reading a meter does not run an FFT in the handler. `rms` and `peak`
  are output dBFS. `correlation` measures the stereo output. `rate` is
  the sample rate. `input(i)`, `output(i)` and `delta(i)` index 2,049
  bins. `wave(i)` indexes the aligned 4,096-sample left output window.

## Bind one drawing to many parameters

A Canvas can bind an arbitrary parameter. Read its physical value with
`c.get(c.param)` or its position from 0 to 1 with `c.normalized(c.param)`.
A Choice uses the position in the option list. All parameter commands also
accept explicit references such as `c.normalized(params.drive)`. In an
input handler, `c.set(c.param, value)` takes physical units.

This component delegates interaction to a headless knob. Its Canvas just
paints an arc. It needs no animation loop.

```mudx
function rim(c: Canvas2D) {
    const end = -1.25 * Math.PI + 1.5 * Math.PI * c.normalized(c.param);
    c.beginPath();
    c.arc(32, 32, 26, -1.25 * Math.PI, end);
    c.linearGradient(0, 0, 64, 64);
    c.stop(0, 1, 0.8, 0.2, 1);
    c.stop(1, 1, 0.1, 0.05, 1);
    c.glow(3, 1, 0.3, 0, 0.6);
    c.stroke(3);
}

export function Ring({ param }: { param: Param }) {
    return <Knob width={64} height={64} bind={param}>
        <Canvas width={64} height={64} bind={param} onDraw={rim}/>
    </Knob>;
}
```

### Send simulation values to a shader

`c.uniform(slot, value)` in `onFrame` or an input callback sets one of 64
shared floats. Read it as `c.read(slot)` in another Canvas or
`u.custom[slot]` in a [shader](WGSL.md). [Images and meshes](ASSETS.md)
also accept slot bindings. Slots belong to the open editor even when
the writing Canvas uses local state. Pick a single writer per slot.
Updates run in layer order before Canvas drawing. A slot starts at zero.
Invalid indices outside the integers 0–63 read zero and ignore writes.
A non-finite or out-of-range float value is replaced with zero.

## Handler language

Use named `function f(c: Canvas2D)` callbacks. In addition to `onDraw`
and `onFrame`, bind `onPointerDown`, `onPointerMove`, `onPointerUp`,
`onDoubleClick`, `onWheel` and `onKeyDown`. Read `x`, `y`, `down`, `key`,
`wheel` and `shift` from the callback argument. Key codes and scroll
sensitivity can differ between browser and host. Include an `id` for
scripted input and a descriptive `label` for interactive layers.

Use numeric `let` and `const`, semicolons, braced `if` and `else`,
`return;`, arithmetic, comparisons and Math functions. Use numeric
literals for top-level initializers. Fixed arrays use
`const a = new Float32Array(128);` or `Float64Array`. An out-of-range
index addresses slot zero. Loops have the form
`for (let i = 0; i < 128; i++) { ... }` with a constant positive bound.
Editors allow 65,536 state values, 256 fields and 64 named handlers.
Loops stop at 16,384 iterations. A handler's total statement count after
loop expansion is limited to 65,536. Keep drawing work small enough for
the target frame rate.

`color(r,g,b,a)` takes channels in 0–1. Use `beginPath`, `moveTo`,
`lineTo`, `quadraticCurveTo`, `bezierCurveTo`, `rect`, `circle`, `arc`,
`closePath`, `stroke(width)`, `fill` and `fillRect`. Angles are radians.
`save` and `restore` nest up to 32 levels. Use `translate`, `rotate` and
`scale` to build transforms. `text("literal", x, baseline, size)` and
`value(number, x, baseline, size)` draw labels and two-decimal numbers.

## Brushes and masks

- `linearGradient(x0,y0,x1,y1)` and `radialGradient(cx,cy,radius)` start a new
  brush. Add up to 32 calls to `stop(position,r,g,b,a)`. Positions and
  channels use 0–1. `color(r,g,b,a)` switches back to solid paint.
  `alpha(a)` sets the opacity multiplier.
- `roundRect(x,y,width,height,radius)` and `ellipse(cx,cy,rx,ry)` append
  to the path. `clip()` intersects the drawing mask with the current path.
  `clipEvenOdd()` cuts holes where contours overlap. `fillEvenOdd()`
  applies the same rule for a single fill.
- `shadow(dx,dy,radius,r,g,b,a)` casts a tinted shadow. `glow(radius,r,g,b,a)`
  is a zero-offset shadow. `blur(radius)` softens the source itself. Radii
  are limited to 64 logical pixels. Enclose effects and clips in `save()`
  and `restore()`. The current path survives restore.
- Large blur masks are downsampled. Exact softness, antialiasing, text
  outlines and gradient edges vary by renderer. For hundreds of luminous
  particles, use [a shader](WGSL.md) in place of separate blur operations.

This is a typed drawing subset. DOM access, arbitrary npm imports, React
hooks and general TypeScript are outside its scope. Use [Image and Mesh
layers](ASSETS.md) for bundled PNGs and OBJ geometry. For additional
native DSP or graphics libraries, use [portable C++ source export](PORTABLE.md).
Custom changes to an exported tree stay in that tree.

## Drawing an analysis signal

Bind `source={analysis.after}` to the Canvas and declare `after = spectrum(output);`
in the processor's analysis block. The engine supplies aligned, full-rate data.
For a numeric measurement such as `level = rms(output);`, use `c.signal`.
A layer reading only a DSP observation via `value(name)` requires no sample capture.
Use `channel="left"` or `"right"` to select a side for levels and samples.

| Operation | Meaning |
| --- | --- |
| `c.live`, `c.rate` | Availability of audio history and sample rate in Hz. A scalar tap works independently. |
| `c.binHz(i)`, `c.sample(i)` | Bin center in Hz for the 4096-point FFT and an aligned history sample, oldest first. |
| `c.band(lo,hi)` | Peak dB across bins and interpolated edges. For delta, select the largest absolute difference and preserve its sign. |
| `c.frequency(t)`, `c.intensity(db)` | Map 0–1 to log frequency and dB to 0–1 using minHz/maxHz and minDb/maxDb. |
| `c.history(x,hz)` | Output spectrum history in dB. Columns 0–179 run oldest to newest with 256 log-frequency rows. |
| `c.envelope(slot,v,attackMs,releaseMs)` | One-pole response using elapsed time. Zero milliseconds tracks instantly. |
| `c.hold(slot,v,ms,decay)` | Hold a new peak for ms, then fall by decay units per second. |
| `c.useInk()`, `c.useTrack()`, `c.useFill()` | Select color, stroke or fill to endColor. `c.fillUnder(left,right,baseline)` fills below an open path without modifying it. |
| `c.raster(w,h)`, `c.pixel(x,y,t)`, `c.blit()` | Map 0–1 through the fill, endColor and color palette, then draw the raster across the layer. |

Call envelope and hold once per step in `onFrame`. Each operation has its
own 2049 slots per layer. Both initialize at the first value. Audio readers
reset this memory on a stream discontinuity. Use `state="local"` to isolate
your own arrays and variables when reusing a component. See
[the component source](../ui/library.mudx) and the [signal probe](../verification/signals/View.mudx).

## Verify

Run this probe with the web test browsers installed. It checks a 3 kHz signal,
a scalar observation, signed delta, RMS, and native envelope and hold timing.

```sh
mkdir -p out/signals
mud ui verification/signals/Probe.mud --out out/signals/probe.html
mud rehearse verification/signals/Probe.mud --build --signal sine --hz 3000 --level 0.5 \
  --at 0 --duration 0.21 --fps 30 --out out/signals/out --capture out/signals/native
node verification/signals/check.cjs out/signals
```

The [Brush fixture](../verification/canvas/View.mudx) checks local state,
host gestures, uniform sharing, masks and effects against a VST3 rehearsal
and both WebKit and Chromium. Its browser test also checks idle frames
and coalesced redraws when an unbound parameter changes.

```sh
mud emit verification/canvas/Brush.mud --out out/brush/emit
mud rehearse verification/canvas/Brush.mud --build --out out/brush/native \
  --at 0.05 --script verification/canvas/touch.json --capture out/brush/take
node verification/canvas/check.cjs out/brush
```

Run a [native rehearsal](NATIVE-VERIFY.md) of Orbit and inspect the
first frame, trace and soundtrack. Use a fresh directory for each take.

```sh
mud rehearse examples/Orbit.mud --build --capture out/a --at 0 \
  --duration 2 --script examples/orbit/drag.json --movie out/Orbit.mov
mud rehearse examples/Orbit.mud --capture out/b --at 0 \
  --duration 2 --script examples/orbit/drag.json --baseline out/a
```
