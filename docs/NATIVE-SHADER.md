# Metal layers in a native editor

Use a `Shader` inside a native MUDX panel to paint a rectangle with a Metal
fragment function. Put controls and text after the layer to draw them on
top. The `fill` colour shows through transparent pixels and remains visible
while the pipeline starts or if the destination Mac cannot run the shader.

```mudx
<Shader src="./field.metal" x={24} y={32} width={640} height={160} fill="#101921" />
```

Save this example as `field.metal` beside the MUDX file. It draws a line
from the measured output spectrum and mixes two colours using the first
parameter. The host supplies `metal_stdlib`, the Metal namespace, the
uniform type and the vertex and fragment entry points.

```metal
float4 mud(float2 uv, constant MUD& u) {
    if (!u.live) return float4(0.0f);
    float high = min(20000.0f, u.rate * 0.5f);
    float hz = 20.0f * pow(high / 20.0f, uv.x);
    int k = clamp(int(round(hz * 4096.0f / u.rate)), 0, 2048);
    float y = 1.0f - saturate((u.output[k] + 90.0f) / 90.0f);
    float a = 1.0f - smoothstep(0.5f, 2.0f, abs(uv.y - y) * u.resolution.y);
    float tint = u.paramCount > 0 ? u.params[0] : 0.0f;
    return float4(mix(float3(0.1f, 0.8f, 0.9f), float3(1.0f, 0.6f, 0.2f), tint), a);
}
```

The input `uv` runs from the top left at (0, 0) to the bottom right at
(1, 1), sampled at pixel centres. Return straight RGBA in [0, 1].
MUD clamps each component and premultiplies alpha for JUCE.

## Uniforms

The function receives one read-only snapshot in `constant MUD& u`.
See the [analysis contract](NATIVE-ANALYSIS.md) for units and calibration.

| Field | Metal type | Meaning |
| --- | --- | --- |
| `resolution` | `float2` | Width and height of this layer's GPU texture in pixels |
| `time` | `float` | Elapsed seconds since the first submitted frame, including time hidden |
| `rate` | `float` | Host sample rate in Hz, initially zero |
| `live` | `uint` | 1 when aligned samples are available, including silence |
| `paramCount` | `uint` | Number of declared parameters |
| `params` | `float[256]` | Host-normalized values in declaration order, starting at zero. Choices use normalized option positions |
| `custom` | `float[64]` | Shared editor values supplied by `c.uniform(index, value)` in Canvas handlers |
| `input`, `output`, `delta` | Three `float[2049]` arrays | Input and output stereo levels in dBFS, and output minus input in dB. Bin `k` represents `k * rate / 4096` Hz |
| `rms`, `peak` | `float` | Combined output RMS and maximum sample peak in dBFS |
| `correlation` | `float` | Output correlation, zero when undefined |
| `monoLoss` | `float` | Output fold-down loss in dB, capped at 144 for a null |
| `peakHz` | `float` | Frequency of the strongest output bin in Hz |

Check `live` before using audio measurements. Keep array indices in range.
Parameters remain available while the host is idle.

## Building and running

Each view may have up to four shader layers. Supply a relative
`.metal` file inside the view directory, up to 128 KiB of UTF-8. The
compiler embeds its source so the plugin can open without the original
file. The native build [checks the pipeline](../host/CheckShader.mm) on
the build Mac using the system Metal compiler. This requires an available
Metal device. Compiler diagnostics use `Shader.metal` and line numbers
from the supplied file. The build check does not draw the shader.

At editor creation the [native renderer](../host/NativeShader.hpp)
compiles the same source on a low-priority thread. A visible editor
targets 30 frames per second per layer by default. Use `fps={60}` or
`fps={120}` for a faster target. `scale` multiplies the physical pixel
dimensions by 0.25–2, default 1. Each texture is capped at 2,359,296
pixels and 4,096 pixels on either axis. Larger layers scale down before
rendering and JUCE draws them back at the requested size. Use
[WGSL](WGSL.md) for generated supersampling, PNG inputs and multiple
passes including persistent feedback. Raw Metal sources support `fps`,
`scale` and `custom`.

Each of three slots owns a texture, a uniform buffer and a shared readback
buffer. Metal renders into the texture and copies the result into the
buffer. The message thread copies only a completed frame into a JUCE image.
If all slots are busy the editor skips submission. Hiding the editor stops
submissions. Closing it joins any unfinished compiler thread. No GPU
callbacks retain the editor and no GPU operations run in the audio callback.

A shader is local program code. Use trusted sources and test on the
destination hardware. The pixel and submission limits bound the renderer's
storage and frame rate. They cannot limit the work inside an arbitrary
fragment function.

## Verify on a Mac

After JUCE setup, run `verification/shader/check.sh` from the checkout.
The script also accepts a custom JUCE checkout as its first argument.
It checks both successful and failed shader compilation, then exercises
[real GPU rendering and JUCE compositing](../verification/shader/check.mm).
The test covers a 3 kHz live tone, a 6.02 dB gain reduction, parameter
updates, coordinate orientation, alpha, padded rows, resizing, the texture
cap and closing an editor with submitted work. It also reports completed
Metal images per second at 60 Hz and 120 Hz with a simple 840 × 332 shader.
The test polls the live renderer on a simulated UI timer. It excludes host
compositing and display presentation.
