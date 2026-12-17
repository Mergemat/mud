# GPU backend contract

The compiler owns shader bindings for Metal, WebGPU and Vulkan. Shader
authors use [WGSL](WGSL.md). This document describes the implementation.

Native layers take `NativeShader(const juce::String& source, const juce::var& node = {})`.
A Vulkan layer takes its SPIR-V hex instead of Metal source.
`tick(double w, double h, const Controls& controls, const AnalysisFrame& frame, double rehearsalTime = -1.0, const std::array<float,64>& custom = {})`
receives physical pixels. Apply `shader::extent(w * scale, h * scale)`.
The limit is 4096 per axis and 2359296 pixels total.
Read `node.getProperty("scale", 1.)`, `node.getProperty("fps", 30)`,
`node.getProperty("passes", 1)` and optional `node["image"]`, a PNG data URL.
Samples are compiled into the final pass. Width and height are at least 1.
Store shader inputs with `shader::pack(u,w,h,time,controls,frame,custom)`.

## Bindings in group 0

All bindings are fragment-only and use identical slot numbers in Metal.
Only install bindings enabled by the variant.

| Binding | When | Resource |
| --- | --- | --- |
| 0 | always | Read-only storage `shader::Uniforms` (25912 bytes, custom[64] begins at byte 25656) |
| 1 | passes > 1 | Uniform `shader::PassInfo` (16 bytes, uint32_t index, count, frame and float dt) |
| 2 | passes > 1 | 2D sampled image, previous frame's first pass |
| 3 | passes > 1 | 2D sampled image, this frame's preceding pass, or same as 2 during pass 0 |
| 4 | passes > 1 or image | Linear filter clamp-to-edge sampler, no mipmaps |
| 5 | image | 2D sampled image, RGBA8Unorm straight-alpha texture, upper-left origin |

## Scheduling

Frame index starts at 0, resets on resize, increments once per submitted
frame. Pass index starts at 0. `dt` measures seconds between frame submissions,
clamped to [0, 0.1], zero for the first frame. Offline rehearsal supplies
deterministic capture timestamps. All intermediate passes render RGBA16Float
at full backing resolution with no blending. The first pass alternates
between two history images. The previous history starts at transparent black.
Any additional intermediate passes each use a separate texture.
Final output is premultiplied BGRA8Unorm or browser equivalent.

For `N` passes, `N > 1`, number the intermediate textures 0 through `N-1`.
Frame `f` writes pass 0 to texture `f & 1`. Binding 2 always reads
`1 - (f & 1)`. Passes `1..N-2` write texture `index + 1`.
Pass `N-1` writes the display texture. Bindings 2 and 3 never alias the
write target.
