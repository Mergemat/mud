---
name: mud
description: Build, verify, analyze, and ship native VST3/AU/Standalone audio plugins written in Blood using the MUD CLI and bundled `mud` Blood DSP & UI library.
---

# MUD — Blood-Native Audio Plugins

MUD lets you write native DAW plugins directly in **Blood** (`0.0.30`) against the bundled `mud` Blood library (`lib/mud/`). MUD handles C ABI exports, parameter smoothing, linear-phase oversampling, fault clamping, offline audio verification, plots, WGSL GPU shaders, and MIT CLAP/VST3/AU/Standalone packaging.

## Quick Workflow

1. **Scaffold** a project (or write a standalone `.blood` file):
   ```sh
   mud new Echo               # effect (default), or --instrument / --generator
   cd Echo
   ```
   Project files: `mud.toml`, `src/plugin.blood`, `plugin.test.json`.

2. **Compile & validate** metadata, Blood types, custom view, and WGSL shaders:
   ```sh
   mud check
   mud lint
   mud show
   ```

3. **Verify DSP** (determinism, 31 vs 128 block invariance, 44.1/48/96 kHz stress grid + `.test.json`):
   ```sh
   mud test
   ```

4. **Measure & inspect** audio quality:
   ```sh
   mud audition --signal demo -o out/ab
   mud analyze response -o out/response.png --hz 100,1000,8000
   mud analyze harmonics out/ab/wet.wav --freq 1000 -o out/thd.png
   mud analyze spectrogram out/ab/wet.wav --against out/ab/dry.wav -o out/diff.png
   mud analyze waveform out/ab/wet.wav --against out/ab/dry.wav -o out/wave.svg
   ```

5. **Benchmark & build**:
   ```sh
   mud bench --matrix
   mud build --validate       # VST3 + AU (macOS) + Standalone, validated with pluginval
   mud build --portable       # export libmud_kernel.a + plugin.hpp + editor.json only
   ```

## Writing a Blood Plugin

Every plugin defines a `namespace` and implements `mud.Plugin` for one struct. You do **not** write `@export`, FFI glue, or `package.blood` — MUD links `mud` and generates the C ABI shim automatically.

```blood
namespace plugin

pub struct Drive {
    dc_l: mud.DcBlocker = mud.DcBlocker.new()
    dc_r: mud.DcBlocker = mud.DcBlocker.new()
}

impl mud.Plugin for Drive {
    fn spec() -> mud.PluginSpec {
        mud.PluginSpec {
            name: "Drive",
            code: "Driv",                 // 4 alnum chars starting with A-Z
            oversample: 4u64,             // 1 | 2 | 4 | 8 (auto FIR + latency)
            params: [
                mud.Param.db("drive", 6.0, 0.0, 36.0, mud.ParamOpts { label: "Drive", smooth_ms: 15.0f32 }),
                mud.Param.float("mix", 1.0, 0.0, 1.0, mud.ParamOpts { label: "Mix" }),
            ],
        }
    }

    fn new() -> Drive { Drive {} }

    fn prepare(mut p: Drive, rate: f64) {
        p.dc_l.prepare(rate)
        p.dc_r.prepare(rate)
    }

    fn reset(mut p: Drive) {
        p.dc_l.reset()
        p.dc_r.reset()
    }

    fn process(mut p: Drive, mut ctx: mud.Frame) {
        let drive = mud.db_to_gain(ctx.param(0))
        let mix = ctx.param(1)
        let wl = p.dc_l.tick(std.f64.tanh(ctx.left * drive))
        let wr = p.dc_r.tick(std.f64.tanh(ctx.right * drive))
        ctx.left = mud.lerp(ctx.left, wl, mix)
        ctx.right = mud.lerp(ctx.right, wr, mix)
    }
}
```

## Key Blood Rules for MUD Plugins

- **Method receivers**: `self` is a reserved keyword in Blood — name the receiver `p` (`mut p: MyPlugin`).
- **Dot paths**: Use `std.f64.tanh`, `mud.Biquad.new()`, `.Some(x)`, `.None` (never `::`).
- **Integer suffixes**: Annotate or suffix integer literals (`0u64`, `16u64`, `0.0f32`).
- **Struct defaults**: Structs placed inside `[T; N]` need `@derive(Copy)` and explicit initialization in `new()` rather than nested function defaults.
- **Zero-alloc audio thread**: Allocate `DelayLine`, `Stft`, `Convolver`, and `Vec` buffers in `prepare(mut p, rate)`. Never allocate in `process(mut p, mut ctx)`.
- **Reset everything**: Clear all filter/delay/oscillator/envelope state in `reset(mut p)` so `mud test` reset determinism passes bit-for-bit.

## Optional Custom Native UI & 3-OS WGSL Shaders

Omit `pub fn view()` to get automatic stock controls for every parameter. To design a custom native editor (with interactive `canvas`, `button`, `begin_group`/`end_group`, `begin_popover`/`end_popover`, custom `KnobOpts`/`SliderOpts` taper & transparent overlays, optional `impl mud.UiController` with `Frame.telemetry` → `u.custom[64]`, and 3-OS Metal/Vulkan `@compute` + `@group(1)` WGSL shaders), add `pub fn view() -> mud.View` (presets remain strictly automatic host chrome):

```blood
pub fn view() -> mud.View {
    let v = mud.View.new(640, 300, mud.ViewOpts { background: "#0d1117" })
    v.text("DRIVE", 24.0, 18.0, 200.0, 28.0, mud.TextOpts { size: 18.0 })
    v.spectrum(24.0, 56.0, 592.0, 96.0)
    v.knob("drive", 48.0, 180.0, 80.0, 80.0)
    v.value("drive", 28.0, 262.0, 120.0, 20.0)
    v
}
```

## References & Examples

- Offline CLI reference: `mud guide list` (`overview`, `dsp`, `params`, `ui`, `testing`, `perf`)
- Detailed references: [blood-dsp.md](references/blood-dsp.md), [ui.md](references/ui.md), [cli.md](references/cli.md), [perf.md](references/perf.md)
- Working examples: [gain.blood](examples/gain.blood), [saturator.blood](examples/saturator.blood), [compressor.blood](examples/compressor.blood), [delay.blood](examples/delay.blood), [synth.blood](examples/synth.blood), [spectral_gate.blood](examples/spectral_gate.blood)
