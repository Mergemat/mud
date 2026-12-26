# MUD Views, Shaders & Desktop Builds

## Attaching a view

Declare `view: "View.mudx"` in `plugin Name { ... }`. Keep audio processing in `Sound.mud` so it can run with the editor closed.

```mudx
export default function View() {
    return <Panel width={760} height={420} background="#0c141f">
        <Shader src="Glow.wgsl" width={760} height={240} />
    </Panel>;
}
```

Save this as `Glow.wgsl` beside `View.mudx`.

```wgsl
fn mud(uv: vec2f) -> vec4f {
    let glow = 1.0 - smoothstep(0.0, 0.6, distance(uv, vec2f(0.5)));
    return vec4f(0.04, 0.12 + 0.2 * glow, 0.22 + 0.5 * glow, 1.0);
}
```

Use `mud check Sound.mud` to validate the view and both shader targets. Desktop builds include just the target platform’s shader. Parameters without a control or an input handler that writes to them receive stock controls. Imports from local .mudx modules and mud/ui resolve at build time. Use native callbacks for interactive drawing.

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

`mud check` resolves handler names, bindings and legal operations. Build the plugin to run the handlers.


## WGSL shader contract

MUD uses its bundled Naga tool at build time to generate native Metal source on macOS and Vulkan 1.1 SPIR-V 1.3 on Linux and Windows. A layer uses a relative `src` path and accepts `x`, `y`, `width`, `height`, `scale`, `fps`, `fill`, `samples` (positive integer), `passes` (positive integer) and `image` (PNG). Multiple passes expose `passInfo`, `mudPrevious(uv)` and `mudSource(uv)`. An image enables `mudImage(uv)`.

- Implement **`fn mud(uv: vec2f) -> vec4f`** (normalized UV `[0..1]`, returns straight RGBA. MUD saturates the color and premultiplies RGB by alpha).
- Use @group and @binding declarations with `<Texture name="photo" src="Photo.png" />`, `<Uniform name="tint" value="params.drive,0,0,1" />` or `<Buffer name="bins" bytes={4096} />` inside Shader. Values are 32-bit words in WGSL layout order with normalized live parameters. Pad struct fields explicitly. Filterable 2D PNGs use mudSampler. Declare any number of inputs within device limits.
- Place `@compute` entry points in the same file. Schedule them in order using `<Compute entry="update" x={16} y={4} />` inside Shader. Omit x and y to cover the layer. Supply override constants on Shader as `constants="width=16,active=true"`. Each kernel runs before the first fragment pass.
- MUD supplies the read-only storage buffer `u: MUD` at group 0, binding 0. The following declaration is for reference. Omit it from your shader.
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
mud build Sound.mud -o dist -j 6 --validate  # build desktop products and test the VST3
mud build --portable Sound.mud --out out/p   # export native DSP, plugin.hpp and metadata
```

The installed kit includes JUCE and the VST3 validator. Set `MUD_JUCE_DIR=/path/to/JUCE` to use a different JUCE 8 checkout.
