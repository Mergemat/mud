# MUD Blood SDK & Plugin Specification

MUD plugins are written directly in **Blood** against the bundled `mud` DSP & UI library (`lib/mud/` in kits, `pkg/mud/` in source checkouts). MUD compiles each plugin to zero-allocation native audio kernels (`cdylib` for offline rendering, verification, analysis, and benchmarking; `staticlib` or `cdylib` with `mud_plugin` + `mud_ui` for CLAP/VST3/AUv2/Standalone builds).

## 1. Project layout

A MUD plugin is either a single `.blood` file or a project directory created by `mud new`:

```text
MyPlugin/
├── mud.toml            # name, version, vendor, kind (effect | instrument | generator)
├── presets/            # optional factory .mudpreset files (subfolders = categories)
├── src/
│   └── plugin.blood    # namespace + struct implementing mud.Plugin + optional pub fn view()
└── plugin.test.json    # optional audio verification suite
```

All `.blood` files in `src/` (excluding `*_tests.blood`) are compiled together. You do not write `package.blood` or `@export` FFI shims — MUD links `mud` and generates the C ABI adapter automatically.

## 2. Implementing `mud.Plugin`

Every plugin defines a `namespace` and implements `mud.Plugin` for one struct:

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
            code: "Driv",                 // 4 ASCII alnum chars starting with A-Z
            oversample: 4u64,             // 1 | 2 | 4 | 8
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

- **Plugin code:** 4 ASCII alphanumeric characters starting with `A–Z`. `mud check` rejects case-insensitive code collisions across multiple plugins (`PLUGIN_CONFLICT`).
- **Oversampling:** `oversample` accepts `1`, `2`, `4`, or `8`. `mud.Runner<P>` runs a zero-alloc linear-phase half-band FIR cascade and automatically adds its exact integer latency (`0`, `64`, `72`, or `76` samples).
- **Real-time rules:** Pre-allocate `DelayLine`, `Stft`, `Convolver`, and any buffers in `prepare(mut p, rate)`. Perform zero heap allocations in `process(mut p, mut ctx)`. Clear all DSP state in `reset(mut p)` so reset determinism passes bit-for-bit.

## 3. Parameters, presets & metadata (`mud.PluginSpec`)

- Constructors: `mud.Param.float`, `db`, `hz`, `ms`, `sec`, `percent`, `semi`, `toggle`, and `choice`.
- Options (`mud.ParamOpts`): `label`, `smooth_ms` (default `10.0f32`, `0.0f32` for toggles/choices), `step`, `logarithmic`, `version`.
- Host capabilities: `kind` (`.Effect`, `.Instrument`, `.Generator`), `latency_samples`, `latency_ms`, `tail_seconds`, `midi_in`, `midi_out`, `sidechains`, `observations`, and `presets`.
- **Presets (`.mudpreset` v1):** Plain-text UTF-8 JSON (`"format": "mud.preset"`, `"version": 1`, `"plugin"`, `"meta"`, and ID-keyed `"params"`). Author factory presets either in `presets/**/*.mudpreset` (subfolder path = category unless overridden in `meta.category`) or inline via `mud.Preset.new("Name").category("Cat").set("id", val)` / `.set_bool(...)` / `.set_choice(...)`. Missing params always initialize to declared defaults; unknown IDs fail validation in factory presets and are ignored safely in user/external presets.

## 4. DSP primitives (`mud.*`)

- **Math & units:** `PI`, `TAU`, `db_to_gain`, `gain_to_db`, `midi_to_hz`, `ms_to_samples`, `one_pole_coeff`, `one_pole_pole`, `freq_coeff`, `clamp`, `lerp`, `smoothstep`, `fract`, `fmod`, `soft_clip`.
- **Oscillators & modulation:** `Phasor` (PolyBLEP saw/square, sine, triangle), `Adsr`, `EnvelopeFollower`, `Smoothed`, `Noise`.
- **Filters:** `OnePole`, `DcBlocker`, `Biquad` (RBJ), `Svf` (Cytomic TPT).
- **Time & spectral:** `DelayLine` (linear & cubic Hermite), `Allpass`, `Comb`, `Fft`, `Stft` (Hann overlap-add), `Convolver` (zero-latency partitioned FFT).

## 5. Native UI (`mud.View`), `mud.UiController` & 3-OS WGSL shaders

Define an optional `pub fn view() -> mud.View` to declare a custom native editor rendered by `pkg/mud_ui`:
- **Primitives & readouts:** `box`, `ellipse`, `path`, `text`, `value`, `readout`, `spectrum`.
- **Interactive controls:** `knob` & `slider` (supporting `KnobOpts` / `SliderOpts` with `taper` (`"linear"`, `"log"`, `"power"`), `skew`, `knee`, `reversed`, and `transparent` hit-only overlays), `select`, `toggle`, `xy_pad`, `button`, and `canvas`.
- **Layering & popovers:** `begin_group`/`end_group` (`GroupOpts`) for coordinated visibility/opacity/disabled/z-index control, and `begin_popover`/`end_popover` (`PopoverOpts`) for anchored floating overlays with pointer blocking and outside-click dismissal.
- **Pure-Blood controller (`impl mud.UiController`):** Optional stateful controller receiving 60 Hz `on_frame(mut ui, mut ctx)` (with real-time audio→UI `Frame.telemetry(slot, val)` / `ctx.telemetry(slot)` up to 32 floats and live `ctx.set_uniform(slot, val)` writing WGSL `u.custom[64]`), `on_click(mut ui, mut ctx, button_id)`, `on_pointer(mut ui, mut ctx, canvas_id, ev)`, and `draw_canvas(ui, ctx, canvas_id, mut painter)` using `CanvasPainter`.
- **3-OS WGSL GPU shaders (`v.shader`):** Supports fullscreen fragment shaders, `@compute` passes, persistent `@group(1)` storage/uniform buffers, normalized `u.params[256]`, and `u.custom[64]` across macOS (Metal) and Windows/Linux (dynamically loaded Vulkan 1.1 with zero SDK dependency; gracefully skipped if no Vulkan driver is present). See [SHADERS.md](SHADERS.md).

The native host automatically renders a top preset bar above every plugin view (both stock and custom — presets remain strictly automatic host chrome). Any unbound parameter gets a stock control appended automatically.

## 6. Verification & native packaging

- `mud test` enforces three built-in invariants (reset determinism, 31 vs 128 block-boundary invariance, and 44.1/48/96 kHz stress grid) plus any `.test.json` functional assertions.
- `mud build` compiles the pure-Blood CLAP+UI runtime (`mud_plugin` + `mud_ui`) and links it with MIT `clap` + `clap-wrapper` (`host/clap/` + `host/ui/`) to produce CLAP, VST3, Audio Unit (macOS), and Standalone apps. See [PORTABLE.md](PORTABLE.md).
