# Portable shader layers

Place a `Shader` in a native MUDX panel and save its WGSL file beside the
view. The same file drives Metal in macOS plugins, WebGPU in exported web
players and Vulkan in enabled Linux or Windows builds. Put labels and
controls after the layer to draw them on top.

```mudx
<Shader src="./Beam.wgsl" width={400} height={220} fill="#101122" />
```

In `Beam.wgsl`, return straight RGBA from `fn mud(uv: vec2f) -> vec4f`.
Each fragment receives the coordinates of its pixel centre, normalized
from (0, 0) at the top left to (1, 1) at the bottom right. MUD clamps RGBA
to [0, 1] and premultiplies alpha. The fill shows through transparent areas.

```wgsl
fn mud(uv: vec2f) -> vec4f {
    let level = select(0., smoothstep(-72., -6., u.rms), u.live == 1u);
    let tint = mix(vec3f(0.25, 0.95, 0.8), vec3f(1., 0.6, 0.4), u.params[0]);
    let y = 0.5 + 0.08 * sin(uv.x * 8. - u.time);
    let intensity = exp(-abs(uv.y - y) * (90. - level * 72.));
    return vec4f(tint, intensity);
}
```

For a 3D example, [Prism](../examples/Prism.mud) connects its delay controls
to a [ray-marched crystal](../examples/prism/Crystal.wgsl). The three
controls change the camera, frame rotation and colour. The output RMS
changes the beam width and brightness.

## Quality and simulation

```mudx
<Shader src="./Trails.wgsl" width={640} height={300}
        fps={60} scale={1} samples={4} passes={2} />
```

| Optional prop | Default | Effect |
| --- | --- | --- |
| `fps` | 30 | Target 1–120 submissions per second. Live cadence depends on the display, host event loop and GPU. |
| `scale` | 1 | Resolution multiplier from 0.25 to 2, relative to physical pixels on the native or browser display. |
| `samples` | 1 | Use 1, 2 or 4 subpixel samples per output pixel. MUD averages premultiplied colors for antialiasing. |
| `passes` | 1 | Run the shader 1–4 times in order each frame. A single pass writes directly to the display. |
| `image` | — | Local PNG such as `image="./Noise.png"`. Sample straight RGBA with `mudImage(uv)`. |

Use a [Canvas](CANVAS.md) handler to control a simulation with parameters,
pointer input and audio features. Write a numeric value from `onFrame`
or input handlers via `c.uniform(0, value)`. Read it as `u.custom[0]` in
any shader in the editor. The 64 slots start at zero and belong to the
open editor. The shader can read them even while audio is stopped.

With `passes={2}` the first invocation writes a persistent RGBA16Float
field. The second invocation shades it for display. Here each frame
leaves a slowly fading trail that follows the output level.

```wgsl
fn mud(uv: vec2f) -> vec4f {
    if (passInfo.index == 0u) {
        let level = select(0., smoothstep(-70., -8., u.rms), u.live == 1u);
        let center = vec2f(0.5) + 0.3 * vec2f(cos(u.time), sin(u.time));
        let spot = level * exp(-220. * dot(uv - center, uv - center));
        let memory = mudPrevious(uv).r * exp(-3. * passInfo.dt);
        return vec4f(max(spot, memory), 0., 0., 1.);
    }
    let heat = mudSource(uv).r;
    return vec4f(heat, heat * heat, 0.08, 1.);
}
```

With two or more passes the compiler supplies these extra inputs.

| Input | Meaning |
| --- | --- |
| `passInfo.index`, `passInfo.count` | Zero-based pass number and total count, both `u32` |
| `passInfo.frame`, `passInfo.dt` | Zero-based submitted frame (`u32`), seconds since last submission (`f32`, capped at 0.1). First frame has zero delta. |
| `mudPrevious(uv)` | Previous frame's pass 0. Initially transparent black. |
| `mudSource(uv)` | Current frame's preceding pass. In pass 0 this equals `mudPrevious(uv)`. |

Texture helpers use normalized coordinates, linear filtering and clamped
edges. A backing-size change resets history, frame index and delta time.
Use passes 1 and 2 in a four-pass shader for horizontal and vertical
blur. Intermediate passes store signed values without clamping or alpha
conversion. They always run once per texel. Only the final display pass
receives supersampling, clamping and premultiplication. For deterministic
native verification, `mud rehearse` uses the requested capture dimensions
and advances GPU history once per captured frame. Capture a sequence to
test a feedback effect.

## Read-only inputs

MUD supplies a global `u` of type `MUD` and both GPU entry points. Add
helper functions, structs and constants as needed. Leave `MUD`, `u`,
`mudVertex` and `mudFragment` to the host. Additional entry points,
resource bindings and pipeline overrides are rejected.

| Field | Type | Meaning |
| --- | --- | --- |
| `u.resolution` | `vec2f` | Backing texture width and height in pixels |
| `u.time` | `f32` | Seconds since the first submitted frame, including hidden time. Native rehearsal supplies the capture timestamp |
| `u.paramCount` | `u32` | Declared parameter count, at most 256 |
| `u.params` | `array<f32, 256>` | Normalized values in declaration order. Choices use normalized option positions |
| `u.custom` | `array<f32, 64>` | User values written by Canvas handlers |
| `u.live` | `u32` | 1 when aligned samples are available, including silence |
| `u.rate` | `f32` | Host sample rate in Hz when live |
| `u.rms`, `u.peak` | `f32` | Stereo output RMS and maximum sample peak in dBFS |
| `u.correlation` | `f32` | Stereo output correlation, zero if undefined |
| `u.monoLoss` | `f32` | Output fold-down loss in dB, capped at 144 |
| `u.peakHz` | `f32` | Frequency of the strongest output bin in Hz |
| `u.input`, `u.output`, `u.delta` | Each `array<f32, 2049>` | Stereo input and output levels in dBFS and their difference, output minus input in dB |

Check `u.live == 1u` before dividing by the sample rate. Bin `k` represents
`f32(k) * u.rate / 4096.` Hz. Clamp bin indices to 0 through 2048.
The level floor is −144 dBFS. See [native analysis](NATIVE-ANALYSIS.md)
for the window, calibration and latency alignment.

## Build and fallback behaviour

Run `mud check examples/Prism.mud` to validate the source. Paths must
resolve inside the view directory. Each file holds up to 128 KiB of UTF-8,
with four shader layers per scene across both source languages. The
[compiler](../src/view/shader.rs) uses Naga to validate WGSL and generate
Metal and SPIR-V. The compiler includes its translator. The target
plugin and player each carry only their own shader representation.

* **macOS** uses [Metal](NATIVE-SHADER.md). A native build checks the
  generated pipeline on a Metal device. The editor compiles it asynchronously.
  Raw `.metal` files also work here. Use `.wgsl` for portable exports.
* **Web** uses [WebGPU](../ui/wgsl.js) in a supported secure context.
  Check the editor canvas's `dataset.wgsl` for `loading`, `ready` or
  `fallback`. The last state includes `dataset.wgslReason` and a console
  warning. A missing GPU, a lost device or pipeline errors leave the
  authored fill and the remaining scene available. Browsers differ in
  local file support. Try localhost or HTTPS for a secure context.
* **Linux and Windows** can enable [Vulkan](../host/VulkanShader.hpp).
  Export with `mud portable examples/Prism.mud --out Prism-src` and
  follow the generated README. Pass `-DMUD_VULKAN=ON` to CMake with
  Vulkan development files installed. A linked product needs the Vulkan
  loader on the target machine and a Vulkan 1.1 device for shader rendering.
  A missing device leaves the fill visible. For distribution to systems
  without a loader, configure with `-DMUD_VULKAN=OFF`. A Vulkan worker
  owns its offscreen render pass and reads back one frame at a time.

Each backing texture is limited to 2,359,296 pixels and 4,096 pixels
on either axis. Larger layers scale down proportionally. Two or more
passes allocate one 8-byte intermediate pixel per pass per backing pixel,
including the previous frame. For a busy shader start with `scale={0.5}`,
one sample and 60 Hz, then increase the quality while checking live frame
pacing. GPU calls stay outside the audio callback.
Use trusted shader sources and bounded loops. The texture budget cannot
bound the work done by each fragment. Floating-point operations and
transcendental functions can differ between GPUs.

## Verification

From the checkout, after the native and web test setup including WebKit,
run `verification/wgsl/check.sh`. It builds Prism, validates the VST3 and
Audio Unit, plays the Web Audio export, compares a fixed-time Metal capture
with WebGPU and simulates an unavailable WebGPU device. A 3 kHz sine test
checks levels, spectrum, controls, alpha, coordinates and time. The
[feedback probe](../verification/wgsl/Feedback.wgsl) compares four Metal
and WebGPU frames to expected values for signed HDR intermediates, PNG
orientation, antialiasing, simulation uniforms and frame deltas. It also
verifies that WebGPU resets history on resize. Backend implementers should
see the [resource contract](GPU-CONTRACT.md).

Run `verification/wgsl/vulkan.sh` with Docker for the headless Vulkan
test alone. It builds two portable exports, checks both modules with
`spirv-val` and renders with Mesa lavapipe and Khronos validation enabled.
Use `MUD_WGSL_VULKAN=1 verification/wgsl/check.sh` to include Vulkan
in the pixel comparison. All three commands accept a custom MUD executable
as the first argument.

At time zero the test compares a 392 × 330 region away from labels and
controls. It requires mean absolute RGB channel error below 1 on a 0–255
scale and fewer than 1% of pixels differing by more than 4 in any channel.
On an Apple M5 Pro with WebKit and Debian ARM64 lavapipe the measured
results were as follows.

| Comparison | Mean channel error | Pixels over 4 out of 129,360 |
| --- | ---: | ---: |
| Metal vs WebGPU | 0.000067 | 0 |
| Vulkan vs WebGPU | 0.000335 | 1 |

A separate Linux ARM64 JUCE smoke check built with
`-DMUD_PORTABLE_TESTS=ON -DMUD_VULKAN=ON` loaded Prism's VST3, matched
24,064 stereo frames against the kernel with zero maximum absolute error
and opened the editor twice under Xvfb and Openbox. Windows runtime
behaviour remains unverified.
