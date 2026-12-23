# MUD Views, Shaders & Desktop Builds

## Attaching a view

Declare `view: "View.mudx"` (or `view: "View.html"`) in `plugin Name { ... }`. The audio processor always runs identically with the editor closed.

```mudx
export default function View() {
    return <Panel width={760} height={420} background="#0c141f">
        <Shader src="Glow.wgsl" width={760} height={240} />
    </Panel>;
}
```

Compile views offline:
- `mud ui Sound.mud --out out/editor.html` — standalone HTML preview with bound parameter sliders.
- `mud ui Sound.mud --out out/editor.d.ts` — typed `MudParams` & `MudBridge` TypeScript declarations.
- `mud web Sound.mud --out out/play.html` — standalone browser preview bundle.

## WGSL shader contract

MUD's built-in WGSL translator emits WebGPU WGSL, Metal MSL 2.3, and SPIR-V 1.0 from one source file:
- Implement **`fn mud(uv: vec2f) -> vec4f`** (normalized UV `[0..1]`, returns straight RGBA; MUD premultiplies alpha and saturates).
- **Forbidden:** custom `@vertex`, `@fragment`, `@group`, `@binding`, or `override` declarations (`WGSL` error).
- Predefined read-only storage buffer `u: MUD`:
  ```wgsl
  struct MUD {
      resolution: vec2f,
      time: f32, rate: f32,
      paramCount: u32, live: u32,
      rms: f32, peak: f32, correlation: f32, monoLoss: f32, peakHz: f32,
      params: array<f32, 256>,
      input: array<f32, 2049>,
      output: array<f32, 2049>,
      delta: array<f32, 2049>,
      custom: array<f32, 64>,
  }
  ```

## Native desktop builds (JUCE)

```sh
mud doctor                           # verify local toolchain, clang++, cmake, ninja, JUCE
mud bootstrap                        # fetch & SHA-256 verify pinned JUCE + pluginval into .tools/
mud build Sound.mud --out dist -j 6  # compile libmud_kernel.a + JUCE VST3/AU/Standalone
mud validate Sound.mud --dist dist   # run pluginval (strictness 5) on dist/<Name>.vst3
mud portable Sound.mud --out out/p   # export self-contained staticlib + plugin.hpp + metadata
```

Set `MUD_JUCE_DIR=/path/to/JUCE` to reuse an existing JUCE 8 checkout instead of `.tools/JUCE`.
