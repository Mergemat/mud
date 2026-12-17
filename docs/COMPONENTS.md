# MUDX components

Import the components you use in each file. The compiler ships
[the source of `mud/ui`](../ui/library.mudx) and links it once per view.
Its four exports are `Dial`, `Spectrum`, `Waveform` and `Spectrogram`.
You can define your own functions with those names or give an import a
different local name.

## A waveform with defaults

Save this as `View.mudx` beside `View.css`. Both traces use the same
component. The first shows the output in white. The second shows the
input in amber.

```mudx
import { Waveform } from "mud/ui";
import "./View.css";

function Trace({ width, x = 0, color = "#ffffff", source = "output" }: {
    width: number;
    x?: number;
    color?: string;
    source?: Signal;
}) {
    return <Waveform x={x} width={width} height={64}
                     color={color} source={source}/>;
}

export default function View() {
    return <Panel width={320} height={160}>
        <Column y={12} gap={8}>
            <Trace className="trace"/>
            <Trace className="trace" source="input" style={{ color: "#ffc069" }}/>
        </Column>
    </Panel>;
}
```

```css
.trace { left: 12px; width: 296px; }
```

`width` is required. Here the class supplies it. For each optional prop,
write both the default in the binding and `?` in the type. Defaults are
static values such as `-72.5`, `"output"`, `params.mix` or
`analysis.before`. A default must match the declared type. Each call
gets its own values, so passing zero or an empty string overrides a default.

| Type | Example |
| --- | --- |
| `number` | `x={-1.5}` |
| `string` | `color="#ffffff"` |
| `Param` | `bind={params.mix}` |
| `Analysis` | `source={analysis.before}` |
| `Signal` | `source="input"` or `source={analysis.before}` |

A `Signal` accepts a string or a named analysis. The element that consumes
it determines which sources and measurements it supports. Declare named
measurements in the [processor](NATIVE-ANALYSIS.md).

## Styles and scope

In increasing order of precedence, a component receives its defaults,
the caller's CSS class values, explicit props and inline styles. CSS names
map to MUDX props, so `left` supplies `x`. Every resulting prop must be
declared by the component. This also applies to styles that supply a
required prop.

To use a class from the component's own stylesheet, declare
`className: string` and forward it to a child with `className={className}`.
The caller then passes the string directly. Put inline styles on the child
when using this form.

## Customize a library component

Copy [library.mudx](../ui/library.mudx) into the view folder as
`Controls.mudx`. Change the import to
`import { Waveform } from "./Controls.mudx";` and edit the component or its
[Canvas handlers](CANVAS.md) in that file. The compiler tracks the copy
as a local dependency. To compare versions in one view, keep the original
import and add `import { Waveform as CustomWave } from "./Controls.mudx";`.
Run `mud check Sound.mud` with your plugin's entry file to check the
[complete import graph](NATIVE-SYNTAX.md#imports).
