# Native shaders with Naga

MUD uses [Naga](https://github.com/gfx-rs/wgpu/tree/trunk/naga) to parse WGSL, validate it, resolve pipeline constants and emit Metal or SPIR-V 1.3. The SDK includes `libexec/mud-naga`. A plugin contains the generated shader and uses the platform GPU API. It never runs Naga, Cargo or a browser to display a shader.

## Add a shader to a Blood `mud.View`

Put the WGSL shader next to your plugin source and add it inside `pub fn view() -> mud.View`:

```blood
pub fn view() -> mud.View {
    let v = mud.View.new(760, 420, mud.ViewOpts { background: "#0c141f" })
    v.shader("Glow.wgsl", 0.0, 0.0, 760.0, 240.0, mud.ShaderOpts { fps: 60u64 })
    v
}
```

```wgsl
fn mud(uv: vec2f) -> vec4f {
    let p = (uv - 0.5) * u.resolution / u.resolution.y;
    let radius = 0.21 + 0.02 * sin(u.time);
    let glow = exp(-32.0 * abs(length(p) - radius));
    return vec4f(glow * vec3f(0.2, 0.9, 1.0), 1.0);
}
```

Run `mud check` to compile your plugin, inspect `view()`, and compile its shaders for both targets. Desktop builds embed only the current platform's shader and use the native editor. macOS compiles the generated Metal source when it creates the pipeline. Linux and Windows use Vulkan and require its headers and loader to build.

## Native editor

Every desktop editor uses the native scene, including projects without `pub fn view()`. The default scene supplies controls for every parameter. A Blood `mud.View` can lay out `box`, `ellipse`, `path`, `text`, `value`, `readout`, `spectrum`, `slider`, `knob`, `select`, `toggle`, `xy_pad`, and `shader` nodes.

```blood
pub fn view() -> mud.View {
    let v = mud.View.new(420, 180, mud.ViewOpts { background: "#10151e" })
    v.box(20.0, 20.0, 380.0, 48.0, mud.BoxOpts { fill: "#1d2430", radius: 6.0 })
    v.text("Drive", 32.0, 20.0, 180.0, 48.0)
    v.value("drive", 212.0, 20.0, 176.0, 48.0, mud.ValueOpts { align: "right" })
    v.slider("drive", 20.0, 20.0, 380.0, 48.0)
    v.spectrum(20.0, 86.0, 380.0, 74.0, mud.SpectrumOpts { stroke: "#80d9ee" })
    v
}
```

Parameters without a control automatically get a stock control appended at the bottom.

## Shader resources and passes

The [layer adapter](../pkg/mud_view/src/wgsl.blood) supplies the full-screen triangle and graphics entry points. Return straight RGBA from `fn mud(uv: vec2f) -> vec4f`. MUD clamps and premultiplies the final display output. The [view reference](../skills/mud/references/ui.md) lists the fields of `u`, including time, resolution, analysis and normalized parameters.

Use `image: "image.png"` in `mud.ShaderOpts` for `mudImage(uv)`. For more inputs, declare globals in WGSL with your own groups and bindings and pass `inputs: [...]` in `mud.ShaderOpts`. Naga validates the layout, and MUD matches each input by name. The wrapper moves to a free group. The generated native slots can differ from the source numbers and appear in the scene's `gpu` object.

MUD checks the compiled shader to decide which audio data to collect. A shader that uses only time, controls or textures leaves capture idle. Reading a level enables metering. The editor combines spectrum requests across its visible layers. An output spectrum or output peak frequency needs only the output FFT. A delta spectrum needs both input and output FFTs.

Reopening the editor on the same plugin instance reuses compiled Metal or Vulkan pipelines and input textures. Feedback images, writable buffers and frame counters start fresh. The renderer skips clearing a fully covered target when the fragment shader cannot discard pixels.

Multi-pass compute + fragment example using [tests/fixtures/Field.wgsl](../tests/fixtures/Field.wgsl):

```blood
v.shader("Field.wgsl", 0.0, 0.0, 320.0, 120.0, mud.ShaderOpts {
    passes: 8u64,
    constants: "lanes=8",
    inputs: [
        mud.ShaderInput { kind: "Texture", name: "hot", src: "Red.png" },
        mud.ShaderInput { kind: "Texture", name: "cold", src: "Blue.png" },
        mud.ShaderInput { kind: "Uniform", name: "palette", value: "params.drive, 0.25, 0.5, 1" },
        mud.ShaderInput { kind: "Buffer", name: "bins", bytes: 32u64 },
        mud.ShaderInput { kind: "Compute", name: "fill", x: 1u64 },
        mud.ShaderInput { kind: "Compute", name: "scaleBins", x: 1u64 },
    ],
})
```

- `Texture` loads a relative PNG once for a `texture_2d<f32>` global. Use `textureSampleLevel(hot, mudSampler, uv, 0.)`. Samplers use linear filtering and clamp to edge.
- `Uniform` supplies 32-bit words in WGSL memory order. Floats are the default. Write `3u` or `-1i` for integer bits. `params.drive` reads the normalized host value every submitted frame. Supply zeros for internal struct padding. Unspecified trailing words stay zero.
- `Buffer` creates zeroed storage shared between kernels and the fragment shader. It persists across frames. The default byte count is the WGSL minimum. Specify `bytes` for larger runtime-sized arrays.
- `Compute` dispatches a named `@compute` function from the same file before rendering. Each entry schedules one dispatch, in order. Use `x`, `y`, `z` for workgroup counts. With zero dimensions, MUD rounds up to cover the layer in X and Y. Guard out-of-range invocations.
- `passes` accepts a positive 32-bit count. Above one pass, `passInfo` supplies index, count, frame and dt. `mudPrevious(uv)` reads the previous frame's first pass. `mudSource(uv)` reads the last intermediate result or the same history on pass zero. Resizing clears history. The renderer reuses two history textures and up to two scratch textures.
- `x`, `y`, `width`, `height`, `fill`, `scale`, `fps` and `samples` control placement, pacing and quality. The 1, 2 and 4 sample paths are specialized. Other positive counts use a sampling loop. Refresh is limited by the display and available GPU time. Render targets retain the editor's safety budget of 4096 pixels per axis and 2,359,296 total pixels.

Bindings are subject to device limits. The editor supports sampled 2D PNGs, filtering samplers, uniforms and storage buffers.

## Shader compiler fixtures

The shader tests exercise the bundled Naga compiler directly with standalone WGSL modules. These fixtures have their own entry points and resource bindings.

- Vulkan preserves descriptor sets and bindings. MUD targets Vulkan 1.1. The [Vulkan adapter](../tools/mud-naga/src/vulkan.rs) handles two differences in Naga 31's output. It removes host layout annotations from workgroup-only types and exposes the Vulkan sample mask as an array of one word. Use distinct aggregate types for workgroup and host buffers.
- For Metal, check the emitted function names and parameter attributes. Naga emits `main` as `main_`. Within each stage and resource class the adapter tries slot `8 * group + binding`, then the first free slot. Buffer 29 is reserved for immediate data. Buffer 30 carries Naga's generated `_mslBufferSizes` structure, with a 32-bit byte count per runtime-sized resource in declaration order. Bind threadgroup memory for each threadgroup argument in the generated kernel. External textures use three texture planes and a parameter buffer on Metal. Naga 31 does not support them on Vulkan.
- The device must support the emitted shader's features. The [unsupported fixtures](../tests/shaders/unsupported) document WGSL syntax rejected by the pinned Naga version, including raw buffer views, the linear indexing extension and the subgroup extension directive. The [portable examples](../tests/shaders) use typed arrays, explicit index arithmetic and supported subgroup built-ins.

## Building from source

The workspace pins Blood 0.0.30. Install it once with `blood toolchain install 0.0.30` before running `./mud`. Packaged kits already include the compiler.

The checkout launcher builds the helper on demand. Contributors need Cargo and Rust 1.88 or later. Installed SDK users need neither. From the repository root, run the following to build the helper first and test it with Blood.

```sh
scripts/build-naga.sh
blood test
scripts/test-shaders.sh
```

On Windows, build with `cargo build --locked --release --manifest-path tools/mud-naga/Cargo.toml --target-dir target` and copy `target/release/mud-naga.exe` beside `build/mud.exe`. Set `MUD_NAGA` to the path of a specific helper to test a custom toolchain.

The [shader tests](../scripts/test-shaders.sh) use `spirv-val` from SPIRV-Tools, and on macOS the system Metal compiler and GPU readbacks. Pass WGSL file paths to validate individual standalone modules.
