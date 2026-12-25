# Native shaders with Naga

MUD uses [Naga](https://github.com/gfx-rs/wgpu/tree/trunk/naga) to parse WGSL, validate it, resolve pipeline constants and emit Metal or SPIR-V 1.3. The SDK includes `libexec/mud-naga`. A plugin contains the generated shader and uses the platform GPU API. It never runs Naga, Cargo or a browser to display a shader.

## Add a shader to a MUDX editor

Put the shader next to the view and reference it by its relative path.

```tsx
<Panel width={760} height={420} background="#0c141f">
    <Shader src="Glow.wgsl" width={760} height={240} fps={60} />
</Panel>
```

```wgsl
fn mud(uv: vec2f) -> vec4f {
    let p = (uv - 0.5) * u.resolution / u.resolution.y;
    let radius = 0.21 + 0.02 * sin(u.time);
    let glow = exp(-32.0 * abs(length(p) - radius));
    return vec4f(glow * vec3f(0.2, 0.9, 1.0), 1.0);
}
```

Run `mud check Sound.mud` to compile the attached view. Use `mud ui Sound.mud --out out/editor.json` to inspect both targets. Desktop builds embed only the current platform's shader and use the native editor. macOS compiles the generated Metal source when it creates the pipeline. Linux and Windows use Vulkan and require its headers and loader to build.

## Native editor

Every desktop editor uses the native scene, including projects without a view. The default scene supplies controls for every parameter. A MUDX panel can lay out its own `Box`, `Ellipse`, `Path`, `Text`, `Value`, `Readout`, `Spectrum`, `Slider`, `Drag`, `Knob`, `Select`, `Toggle`, `XYPad`, `Button`, `Action`, `Canvas` and `Shader` nodes. Nested positions are relative to the parent. Controls are interactive hit regions. Put a shape, label or value in the region for its appearance.

```tsx
<Panel width={420} height={180} background="#10151e">
    <Slider bind={params.drive} x={20} y={20} width={380} height={48}>
        <Box width={380} height={48} fill="#1d2430" radius={6} />
        <Text x={12} width={180} height={48}>Drive</Text>
        <Value x={192} width={176} height={48} align="right" bind={params.drive} />
    </Slider>
    <Spectrum x={20} y={86} width={380} height={74} color="#80d9ee" />
</Panel>
```

Parameters without a control or an input handler that writes to them get a stock control at the bottom. Local components and class styles are resolved at build time.

## Native MUDX callbacks

State belongs to one open editor. A button can change a variable and the next draw sees its new value. This example switches between two colors.

```tsx
let selected = false;

function switchView() {
    selected = !selected;
}

function paint(c: Canvas2D) {
    if (selected) { c.color(.1, .8, .5, 1); }
    else { c.color(.2, .3, .6, 1); }
    c.fillRect(0, 0, c.width, c.height);
}

export default function View() {
    return <Panel width={320} height={180}>
        <Button id="mode" label="Switch view" onClick={switchView}
                x={16} y={16} width={128} height={48}>
            <Canvas width={128} height={48} onDraw={paint} />
            <Text width={128} height={48} align="center">Switch view</Text>
        </Button>
    </Panel>;
}
```

Use named functions, imported handlers or inline arrows with a block body. A component can forward a prop typed `Handler`. For example, `<Button onClick={onClick} ... />` forwards its caller's function. Components expand at build time. A handler changes the editor's state or host parameters. A draw handler reads them and paints the current view.

| Event | Where it runs |
| --- | --- |
| `onClick` | A native button press or a click inside a canvas |
| `onPointerDown`, `onPointerMove`, `onPointerUp` | Canvas pointer events with local `c.x`, `c.y` and `c.down` |
| `onDoubleClick`, `onWheel`, `onKeyDown` | Canvas input with `c.wheel`, `c.key` and `c.shift` |
| `onFrame` | Updates canvas state using `c.dt` and `c.time` in seconds |
| `onDraw` | Paints the canvas. State changes and parameter writes are rejected here. |

Bind a parameter with `bind={params.mix}`. Use `c.get(c.param)` to read it or `c.set(c.param, value)` to write it from an input event. Direct references such as `c.set(params.mix, 0.5)` work too. Pointer drags share one host automation gesture until release. `c.uniform(index, value)` supplies a shader's `u.custom` slots. `source={analysis.name}` reads the DSP's matching `tap("name", value)` through `c.signal`. Use `source="input"` or `source="output"` for live audio analysis.

MUD compiles a numeric TypeScript subset to C++ during export. It supports numeric and boolean state, fixed `Float32Array` and `Float64Array` buffers, local variables, conditions, bounded `for` loops and Canvas2D operations. The plugin runs these callbacks on the UI thread. Use `state="local"` for a canvas that needs private state. Arbitrary JavaScript, DOM APIs and dynamic JSX rendering are outside this subset.

`mud check` resolves handler names, bindings and legal operations. `mud ui` emits scene data and handler IDs. Build the plugin to run the handlers. The [callback fixture](../tests/fixtures/Callbacks.mudx) exercises all event types. On macOS build `host/validate` with `MUD_PROBE_EDITOR=ON` and run `node scripts/test-callbacks.mjs path/to/mud-probe`. The script builds the test bundle in a temporary directory, replays the events offscreen and removes the directory.


The built-in Waveform and Spectrogram use two Canvas2D operations. `c.waveformPath()` appends the sample extrema for each display column to the current path. Call `c.stroke(width)` to draw it. `c.drawHistory()` updates and draws the cached waterfall using the layer’s frequency range, decibel range and palette. Use `c.sample(i)` and `c.history(x, hz)` for custom drawings.

## Shader resources and passes

The [layer adapter](../pkg/mud_view/src/wgsl.blood) supplies the full-screen triangle and graphics entry points. Return straight RGBA from `fn mud(uv: vec2f) -> vec4f`. MUD clamps and premultiplies the final display output. The [view reference](../skills/mud/references/ui.md) lists the fields of `u`, including time, resolution, analysis and normalized parameters.

Use the existing `image="image.png"` shorthand for `mudImage(uv)`. For more inputs, declare globals in WGSL with your own groups and bindings. Naga validates the layout, and MUD matches each input by name. The wrapper moves to a free group. The generated native slots can differ from the source numbers and appear in the scene's `gpu` object.

MUD checks the compiled shader to decide which audio data to collect. A shader that uses only time, controls or textures leaves capture idle. Reading a level enables metering. The editor combines spectrum requests across its visible layers. An output spectrum or output peak frequency needs only the output FFT. A delta spectrum needs both input and output FFTs.

Reopening the editor on the same plugin instance reuses compiled Metal or Vulkan pipelines and input textures. Feedback images, writable buffers and frame counters start fresh. The renderer skips clearing a fully covered target when the fragment shader cannot discard pixels.

The [compute test](../tests/fixtures/Compute.mudx) uses [two kernels](../tests/fixtures/Field.wgsl) followed by eight render passes.

```tsx
<Shader src="Field.wgsl" passes={8} constants="lanes=8">
    <Texture name="hot" src="Red.png" />
    <Texture name="cold" src="Blue.png" />
    <Uniform name="palette" value="params.drive, 0.25, 0.5, 1" />
    <Buffer name="bins" bytes={32} />
    <Compute entry="fill" x={1} />
    <Compute entry="scaleBins" x={1} />
</Shader>
```

- `Texture` loads a relative PNG once for a `texture_2d<f32>` global. Use `textureSampleLevel(hot, mudSampler, uv, 0.)`. Samplers use linear filtering and clamp to edge.
- `Uniform` supplies 32-bit words in WGSL memory order. Floats are the default. Write `3u` or `-1i` for integer bits. `params.drive` reads the normalized host value every submitted frame. Supply zeros for internal struct padding. Unspecified trailing words stay zero.
- `Buffer` creates zeroed storage shared between kernels and the fragment shader. It persists across frames. The default byte count is the WGSL minimum. Specify `bytes` for larger runtime-sized arrays.
- `Compute` dispatches a named `@compute` function from the same file before rendering. Each child schedules one dispatch, in order. Use `x`, `y`, `z` for workgroup counts. With no dimensions, MUD rounds up to cover the layer in X and Y. Guard out-of-range invocations. With only X, Y and Z default to one.
- `passes` accepts a positive 32-bit count. Above one pass, `passInfo` supplies index, count, frame and dt. `mudPrevious(uv)` reads the previous frame's first pass. `mudSource(uv)` reads the last intermediate result or the same history on pass zero. Resizing clears history. The renderer reuses two history textures and up to two scratch textures.
- `x`, `y`, `width`, `height`, `fill`, `scale`, `fps` and `samples` control placement, pacing and quality. The 1, 2 and 4 sample paths are specialized. Other positive counts use a sampling loop. Refresh is limited by the display and available GPU time. Render targets retain the editor's safety budget of 4096 pixels per axis and 2,359,296 total pixels.

Bindings are subject to device limits. The editor supports sampled 2D PNGs, filtering samplers, uniforms and storage buffers. Standalone modules can declare their own graphics stages and other resource types. The CLI does not provide a runtime for those modules.

## Compile a standalone module

Standalone programs declare their own entry points and resource bindings. These commands run from the repository root.

```sh
./mud shader tests/shaders/Graphics.wgsl --out out/graphics.metal
./mud shader tests/shaders/Compute.wgsl --out out/compute.spv
```

Naga resolves overrides at shader build time. Supply values for required overrides, and optionally select one entry point. Use a numeric key for an explicit `@id` and a name for other overrides. Numeric and boolean values are accepted.

```sh
./mud shader tests/shaders/Workgroup.wgsl --entry main --constants 3=16 --out out/fixed.spv
./mud shader tests/shaders/Specialization.wgsl --entry dispatch --constants width=32,0=true --out out/fixed.metal
```

## Standalone native interface

- Vulkan preserves descriptor sets and bindings. MUD targets Vulkan 1.1. The [Vulkan adapter](../tools/mud-naga/src/vulkan.rs) handles two differences in Naga 31's output. It removes host layout annotations from workgroup-only types and exposes the Vulkan sample mask as an array of one word. Use distinct aggregate types for workgroup and host buffers.
- For Metal, check the emitted function names and parameter attributes. Naga emits `main` as `main_`. Within each stage and resource class the adapter tries slot `8 * group + binding`, then the first free slot. Buffer 29 is reserved for immediate data. Buffer 30 carries Naga's generated `_mslBufferSizes` structure, with a 32-bit byte count per runtime-sized resource in declaration order. Bind threadgroup memory for each threadgroup argument in the generated kernel. External textures use three texture planes and a parameter buffer on Metal. Naga 31 does not support them on Vulkan.
- The device must support the emitted shader's features. The [unsupported fixtures](../tests/shaders/unsupported) document WGSL syntax rejected by the pinned Naga version, including raw buffer views, the linear indexing extension and the subgroup extension directive. The [portable examples](../tests/shaders) use typed arrays, explicit index arithmetic and supported subgroup built-ins.

## Building from source

The checkout launcher builds the helper on demand. Contributors need Cargo and Rust 1.88 or later. Installed SDK users need neither. From the repository root, run the following to build the helper first and test it with Blood.

```sh
scripts/build-naga.sh
blood test
scripts/test-shaders.sh
```

On Windows, build with `cargo build --locked --release --manifest-path tools/mud-naga/Cargo.toml --target-dir target` and copy `target/release/mud-naga.exe` beside `build/mud.exe`. Set `MUD_NAGA` to the path of a specific helper to test a custom toolchain.

The [shader tests](../scripts/test-shaders.sh) use `spirv-val` from SPIRV-Tools, and on macOS the system Metal compiler and GPU readbacks. Pass WGSL file paths to validate individual standalone modules.
