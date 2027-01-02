# Native UI (`mud.View`) and WGSL Shaders

Add an optional `pub fn view() -> mud.View` function in your plugin to build a custom native editor rendered by `pkg/mud_ui`. If omitted, MUD automatically generates clean stock controls for all parameters.

## Builder API

```blood
pub fn view() -> mud.View {
    let v = mud.View.new(640, 320, mud.ViewOpts { background: "#0d1117" })
    v.box(16.0, 16.0, 608.0, 288.0, mud.BoxOpts { fill: "#161b22", radius: 10.0 })
    v.text("MY PLUGIN", 28.0, 24.0, 200.0, 28.0, mud.TextOpts { size: 18.0, color: "#f0f6fc" })
    v.spectrum(28.0, 60.0, 584.0, 100.0)
    v.knob("drive", 48.0, 180.0, 72.0, 72.0)
    v.value("drive", 28.0, 256.0, 112.0, 20.0, mud.ValueOpts { align: "center" })
    v.readout(480.0, 24.0, 132.0, 24.0, mud.ReadoutOpts { source: "output", metric: "rms" })
    v
}
```

### Supported Widgets

- **Primitives**: `v.box`, `v.ellipse`, `v.path`, `v.text`
- **Live Readouts**: `v.value(param_id, ...)`, `v.readout(...)`, `v.spectrum(...)`
- **Controls**: `v.knob(param_id, ...)`, `v.slider(param_id, ...)`, `v.select(param_id, ...)`, `v.toggle(param_id, ...)`, `v.xy_pad(id_x, id_y, ...)`
- **GPU Shaders**: `v.shader("meter.wgsl", x, y, w, h, mud.ShaderOpts { ... })`

The native host renders a top preset chrome bar automatically above every plugin view.

## WGSL Shaders

Shaders implement `fn mud(uv: vec2f) -> vec4f` and receive live audio/parameter uniforms (`u.resolution`, `u.time`, `u.rms`, `u.peak`, `u.params[i]`, `u.input[k]`, `u.output[k]`). `mud check` and `mud build` compile WGSL into Metal (macOS) and SPIR-V (Linux/Windows) using `mud-naga`.
