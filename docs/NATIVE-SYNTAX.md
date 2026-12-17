# Native editor syntax

Point a plugin's `view` at a local `.mudx` file. MUD checks MUDX and CSS, expands layout components and compiles interactive
handlers for the target. The native editor needs no JavaScript runtime. A view may contain
only artwork, only analysis, or any combination of artwork and controls.

Use [unstyled regions](CONTROLS.md) for parameter and action bindings.
Import `Dial`, `Waveform`, `Spectrum` and `Spectrogram` explicitly from
`"mud/ui"` in each file that uses them. These [components](COMPONENTS.md)
expand into ordinary regions and Canvas layers. Run `mud new Local.mudx --library`
to copy their source and import your changes from `"./Local.mudx"`.
See [Image and Mesh](ASSETS.md) for PNGs and 3D geometry.

For interactive graphics, see [Canvas](CANVAS.md) and [portable WGSL](WGSL.md).
Use [rehearsal](NATIVE-VERIFY.md) to inspect the real plugin.

## A complete editor

Save these three files together and run `mud check Trim.mud`.

**Trim.mud**

```mud
plugin Trim "Tm01" {
    view "Trim.mudx";
    param trim: dB = 0dB in -24dB..6dB smooth 15ms;
    analysis { level = peak(output); }
    process { output = input * gain(trim); }
}
```

**Trim.mudx**

```mudx
import { Dial, Waveform } from "mud/ui";
import "./Trim.css";

function Control({ label, knob }: { label: string; knob: Param }) {
    return (
        <Column gap={6}>
            <Text className="caption">{label}</Text>
            <Dial width={80} height={80} bind={knob} className="dial"/>
            <Value className="caption" bind={knob} decimals={1}/>
        </Column>
    );
}

export default function View() {
    return (
        <Panel width={400} height={180} background="#151719">
            <Row x={16} y={20} gap={24}>
                <Control label="Trim" knob={params.trim}/>
                <Column gap={6}>
                    <Text className="caption">Output</Text>
                    <Waveform source="output" width={260} height={80}
                              style={{ color: "#ffc069", strokeWidth: 2 }}/>
                    <Readout source={analysis.level} className="caption"/>
                </Column>
            </Row>
        </Panel>
    );
}
```

**Trim.css**

```css
.caption { width: 80px; height: 24px; text-align: center; color: #edece7; }
.dial { fill: #24262d; stroke: #666666; color: #ffc069; stroke-width: 4px; }
```

## Imports

The entry file exports one default view. Reuse another component by naming
its local file, including the extension. [Prism](../examples/prism/View.mudx)
imports [Control](../examples/prism/Control.mudx) once for three parameters.

```mudx
import { Control as PanelKnob } from "./Control.mudx";
import Meter from "./meters/Meter.mudx";
```

- `export function Control(...)` publishes a named component. A module
  can export multiple components and named `Canvas2D` handlers. Use
  `import { paint, advance } from "./motion.mudx";` to bind callbacks.
- `export default function Meter(...)` publishes a default component.
  Only the entry component must take zero props and return a `Panel`.
  Unexported functions and state are private to their defining file.
- Stylesheets are local to the importing module. CSS, shaders and nested
  imports resolve relative to the file containing the reference. Canonical
  paths must remain inside the folder containing the entry view.
- Each module is linked once per editor. Repeated imports share its state,
  even through different aliases. Identically named functions in unrelated
  files remain separate. The compiler tracks every transitive dependency.
- The compiler rejects cycles, duplicate bindings, unknown exports and
  invalid props. Use `mud check Sound.mud` for the complete project.
  Package names, network imports, dynamic imports and re-exports are
  unsupported. Imports add no runtime filesystem or module loader.

## Components and coordinates

In the entry file, export one named default function with no arguments. Each component returns
one JSX element, optionally in parentheses. Local functions in the same file
can take required destructured props with inline types. Pass a `number` as
`x={12}`, a `string` as `label="Trim"`, a `Param` as `knob={params.trim}`
and an `Analysis` as `signal={analysis.level}`. Forward any such prop with
braces, as in `bind={knob}`. Local functions accept their declared props only.

Use literals or references in JSX braces. Bind named [Canvas callbacks](CANVAS.md)
for math, simulation state, bounded loops, drawing and input in this same file.
Hooks, inline executable expressions and package imports are unsupported. Strings use
single or double quotes and are read literally. JSX comments use `{/* … */}`.

The outer `Panel` takes integer `width` and `height` from 1 through 4096 and an
optional `background` (default black). The editor scales the panel uniformly.
All other elements use logical pixels relative to their parent. `x` and `y`
default to zero. Set positive `width` and `height` on every drawing or hit
region. Sizes and locations can come from CSS. Elements paint in source order,
parents before children. A container offsets its children without clipping them.

| Container | Layout |
| --- | --- |
| `Group` | Offsets a collection of elements together. |
| `Row` | Places each child after the preceding right edge plus `gap`. |
| `Column` | Places each child below the preceding bottom edge plus `gap`. |

These three containers infer omitted sizes from their children. Supply a size
to reserve space in a parent row or column. A child's own offset applies after
layout. The default gap is zero.

## Artwork and gestures

[Headless controls](CONTROLS.md) provide Knob, Slider, Select, Toggle, XYPad
and Button regions. All artwork belongs to their children.

Colors use `#RRGGBB` or `#RRGGBBAA`, with alpha last. Shapes have transparent
fill and stroke by default. `endColor` makes a vertical gradient from `fill`.
Text styles are `color`, `fontFamily`, `fontSize`, `weight` and `align` (left,
center or right). Text defaults to white, 16 px, normal weight, left aligned
and vertically centered. Numeric labels support `decimals` (0–6, default 1)
and `suffix` including any leading space.

| Element | Properties and behavior |
| --- | --- |
| `Box` | `fill`, `endColor`, `stroke`, `strokeWidth`, `radius`. Can contain children. |
| `Ellipse` | Same paint properties as Box except `radius`. |
| `Path` | `d`, `stroke`, `strokeWidth`, `fill`. Use absolute SVG commands in local coordinates, e.g. `d="M0 8 L8 0 L16 8 Z"`. Write an explicit M, L, Q, C or Z for each segment. |
| `Text` | Text styles and a single string child or a `text` prop. |
| `Value` | `bind={params.trim}`, text styles, numeric label options. Shows the parameter with its unit or choice label. |
| `Dial` | `bind`, `fill`, `endColor`, `stroke` for the track, `color` for the active arc and pointer, `strokeWidth` (default 3). |
| `Drag` | A transparent region with `bind`. Place artwork inside to define the appearance. |
| `Action` | A transparent region with an `action` string. Place the button artwork inside. |

Drag a Dial or Drag region vertically. Hold Shift for finer steps. Double-click
or Option-click to restore the default. Focus a control with Tab and use the
arrow keys to adjust it, Home and End for the limits, or Delete to reset.

Action names are `saveA`, `saveB`, `recallA`, `recallB`, `undo` and `redo`.
Save and recall operate on parameter values in this plugin instance.

## Analysis

Pass a named source such as `source={analysis.level}` to use a declaration
in the plugin's `analysis` block. Its operation determines the display type
and, for Readout, the metric. A named source and a `metric` prop cannot be
combined. A direct string source works without a declaration.

| Display | Direct source | Options |
| --- | --- | --- |
| `Waveform` | input, output | `channel` (left or right, default left), `color`, `strokeWidth`. |
| `Spectrum` | input, output, delta | `color`, `strokeWidth`, `fill` and `endColor` under the trace, frequency and level limits, `smoothOctaves`, `attackMs` and `releaseMs`. Choose limits on either side of zero for delta. |
| `Spectrogram` | output | `fill` for low intensity, `endColor` for the midpoint, `color` for high intensity, frequency and level limits. |
| `Readout` | input, output | Set `metric` to rms, peak, correlation, monoLoss or peakHz. For peak and rms, choose a left or right `channel` or omit it for both. Supports text styles and numeric label options. |

Frequency limits are `minHz` and `maxHz` (20 and 20000 by default). Level
limits are `minDb` and `maxDb` (−96 and 0 by default). Both ranges must
increase. For a DSP observation, declare `analysis { meter = value(wet); }`
alongside a process containing `observe wet = …;` and use a Readout with
`source={analysis.meter}`.

## GPU artwork

Use [WGSL](WGSL.md) for portable rendering, antialiasing, a PNG texture,
persistent simulation data and multiple passes. Shader controls include
`fps`, `scale`, `samples`, `image` and `passes`. In a Canvas frame or
input handler use `c.uniform(0, value)` to publish a number to `u.custom[0]`.

```mudx
<Shader src="./Ring.wgsl" width={640} height={260} fps={60} samples={4} />
```

### Metal-only artwork

Use a `Shader` for an optional rectangle of animated artwork. Give it a local
source file and a fallback color. Browser previews show the fallback, which
defaults to transparent.

```mudx
<Shader src="./field.metal" x={12} y={12} width={260} height={80} fill="#123456"/>
```

Save this example as `field.metal`. The host supplies the Metal standard
library and the `MUD` structure. The function receives normalized coordinates
with the origin at the top left. Return straight RGBA.

```metal
float4 mud(float2 uv, constant MUD& u) {
    float v = 0.5 + 0.5 * sin(uv.x * 12.0 - u.time);
    return float4(0.08, 0.18 + 0.4 * v, 0.45 + 0.3 * uv.y, 1.0);
}
```

| Field | Meaning |
| --- | --- |
| `float2 resolution`, `float time` | Render dimensions and elapsed time in seconds. |
| `float rate`, `uint live` | Sample rate and availability of live analysis. |
| `uint paramCount`, `float params[256]` | Count and normalized parameter values in declaration order. |
| `float rms`, `peak`, `correlation`, `monoLoss`, `peakHz` | Output analysis values. |
| `float input[2049]`, `output[2049]`, `delta[2049]` | Spectrum bins in dB. |

A view may contain up to four Shader elements after component expansion.
Each `.metal` source must be a regular UTF-8 file of at most 128 KiB inside
the view directory or a subdirectory. The MUDX compiler records the file as
a build input and embeds its contents without executing the shader. Verify
the effect in the native editor.

## Styles and limits

Import local `.css` files in the view's directory or its subdirectories.
Each selector is a single class. Combine classes with spaces in `className`.
The last declaration in stylesheet order wins, followed by explicit JSX
props, then inline `style={{ … }}`. Styles do not inherit.

CSS accepts geometry, gap and paint properties. Use `end-color`, `stroke-width`,
`font-family`, `font-size`, `font-weight`, `text-align` and `border-radius` for
their corresponding JSX styles. CSS `left` and `top` map to `x` and `y`.
Numeric CSS values can use px. Inline styles take JSX property names and
numeric values in logical pixels. Bindings, sources and metrics stay in JSX.

A view, its modules and stylesheets share a 1 MiB UTF-8 budget. The compiler allows
128 modules, 24 levels of imports, 64 import statements per file,
32 CSS imports, 32 classes per element, 48 nesting levels, 4096 expanded
elements including component calls and 2 MiB of expanded JSX props. A path
can contain up to 32 KiB of commands. The compiler reports invalid markup,
styles and bindings during `mud check`.
