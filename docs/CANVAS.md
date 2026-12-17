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
  until release. Use a Dial for built-in numeric and accessible editing.
- Each open editor owns one set of top-level fields per module shared by its Canvas
  nodes. They reset on reopen. A suspended or closed editor cannot be the
  source of an audio-rate control signal. Put envelopes and LFOs in DSP.
- `onFrame` updates simulation state on the UI thread. A visible native
  canvas targets 60 updates per second. `dt` and `time` are seconds. Live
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

This is a typed drawing subset. DOM access, imports of arbitrary npm
packages, React hooks, general TypeScript, texture uploads and a retained
3D mesh API are outside its scope. For 3D, project geometry into paths or
compute the image in a WGSL fragment shader. For additional native DSP
or graphics libraries, use [portable C++ source export](PORTABLE.md).
Custom changes to an exported tree stay in that tree.

## Verify

Run a [native rehearsal](NATIVE-VERIFY.md) of Orbit and inspect the
first frame, trace and soundtrack. Use a fresh directory for each take.

```sh
mud rehearse examples/Orbit.mud --build --capture out/a --at 0 \
  --duration 2 --script examples/orbit/drag.json --movie out/Orbit.mov
mud rehearse examples/Orbit.mud --capture out/b --at 0 \
  --duration 2 --script examples/orbit/drag.json --baseline out/a
```
