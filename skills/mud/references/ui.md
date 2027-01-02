# Native UI (`mud.View`), `mud.UiController`, and 3-OS WGSL Shaders

Add an optional `pub fn view() -> mud.View` function in your plugin to build a custom native editor rendered by `pkg/mud_ui`. If omitted, MUD automatically generates clean stock controls for all parameters.

## Builder API

```blood
pub fn view() -> mud.View {
    let v = mud.View.new(640, 320, mud.ViewOpts { background: "#0d1117" })
    v.box(16.0, 16.0, 608.0, 288.0, mud.BoxOpts { fill: "#161b22", radius: 10.0 })
    v.text("MY PLUGIN", 28.0, 24.0, 200.0, 28.0, mud.TextOpts { size: 18.0, color: "#f0f6fc" })
    v.spectrum(28.0, 60.0, 584.0, 100.0)
    v.knob("drive", 48.0, 180.0, 72.0, 72.0, mud.KnobOpts { taper: "log" })
    v.value("drive", 28.0, 256.0, 112.0, 20.0, mud.ValueOpts { align: "center" })
    v.readout(480.0, 24.0, 132.0, 24.0, mud.ReadoutOpts { source: "output", metric: "rms" })
    v
}
```

### Supported Widgets

- **Primitives**: `v.box`, `v.ellipse`, `v.path`, `v.text`
- **Live Readouts**: `v.value(param_id, ...)`, `v.readout(...)`, `v.spectrum(...)`
- **Interactive Controls**:
  - `v.knob(param_id, x, y, w, h, mud.KnobOpts { taper, skew, knee, reversed, transparent, ... })`
  - `v.slider(param_id, x, y, w, h, mud.SliderOpts { orientation, taper, skew, knee, reversed, transparent, ... })`
  - `v.select(param_id, ...)`, `v.toggle(param_id, ...)`, `v.xy_pad(id_x, id_y, ...)`
  - `v.button(id, x, y, w, h, mud.ButtonOpts { label, icon_path, toggle, active, style, ... })`
  - `v.canvas(id, x, y, w, h, mud.CanvasOpts { interactive, ... })`
- **Groups & Popovers**:
  - `v.begin_group(id, mud.GroupOpts { visible, opacity, disabled, z_index })` ... `v.end_group()`
  - `v.begin_popover(id, x, y, w, h, mud.PopoverOpts { anchor_button, dismiss_outside, ... })` ... `v.end_popover()`
- **GPU Shaders**: `v.shader("meter.wgsl", x, y, w, h, mud.ShaderOpts { ... })`

The native host renders a top preset chrome bar automatically above every plugin view (presets are strictly automatic host chrome; there are no preset APIs on `mud.View`).

## Interactive Pure-Blood UI Controller (`mud.UiController`)

Optionally implement `impl mud.UiController for MyUi` alongside `pub fn view()` to add custom 2D drawing, pointer gestures, button/popover logic, and 60 Hz shader uniforms:

- `new() -> MyUi`
- `on_frame(mut ui, mut ctx)`: runs at 60 Hz; reads `ctx.param(id)` and real-time audio telemetry via `ctx.telemetry(slot)` (published from audio DSP via `Frame.telemetry(slot, val)` for up to 32 `f32` channels); updates nodes via `ctx.set_text`, `ctx.set_color`, `ctx.set_visible`, `ctx.set_opacity`, `ctx.set_disabled`, `ctx.set_active`; writes shader uniforms via `ctx.set_uniform(slot, val)` → WGSL `u.custom[0..63]`.
- `on_click(mut ui, mut ctx, button_id)`: handles `v.button(...)` triggers and toggles.
- `on_pointer(mut ui, mut ctx, canvas_id, ev)`: handles `Down`/`Drag`/`Up`/`Hover`/`Leave`/`Wheel` on `v.canvas(...)` and can drive host-automated parameter edits via `ctx.begin_param` / `ctx.set_param` / `ctx.end_param`.
- `draw_canvas(ui, ctx, canvas_id, mut painter)`: draws anti-aliased primitives (`fill_rect`, `fill_rounded_rect`, `fill_rounded_rect_grad`, `fill_circle`, `draw_line`, `draw_arc`, `fill_path`, `stroke_path`, `fill_polyline`, `stroke_polyline`, `draw_text`, `push_clip`/`pop_clip`) onto the HiDPI framebuffer.

## 3-OS WGSL Shaders (`@compute`, `@group(1)`, `u.custom[64]`)

Shaders implement `fn mud(uv: vec2f) -> vec4f` and receive the full 25,912-byte `MUD` storage uniform buffer (`u.resolution`, `u.time`, `u.rate`, `u.param_count`, `u.live`, `u.rms`, `u.peak`, `u.correlation`, `u.mono_loss`, `u.peak_hz`, `u.params[256]`, `u.input[2049]`, `u.output[2049]`, `u.delta[2049]`, `u.custom[64]`). Shaders may also declare `@compute` passes and persistent `@group(1)` storage/uniform buffers. `mud check` and `mud build` compile WGSL via `mud-naga` to Metal (macOS) and SPIR-V (Windows/Linux, executed via dynamically loaded Vulkan 1.1 with zero SDK dependency).
