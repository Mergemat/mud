# Headless controls

A control owns the gesture. Child artwork controls every pixel of its resting appearance. A knob can be a number, a spinning illustration or the entire surface of a shader. The processor receives edits from either the host or the view and keeps working when the editor closes.

## A drive knob without a theme

This example assumes a parameter called `drive`. A second knob can reuse `paint` by binding its own parameter to both the region and its Canvas.

```mudx
function paint(c: Canvas2D) {
    const t = c.normalized(c.param);
    const angle = (t - 0.5) * 4.71;
    c.translate(c.width / 2, c.height / 2);
    c.rotate(angle);
    c.color(0.9, 0.35, 0.1, 1);
    c.fillRect(-2, -39, 4, 13);
}

export default function View() {
    return <Panel width={200} height={180} background="#111318">
        <Knob x={50} y={20} width={100} height={100} bind={params.drive}>
            <Ellipse width={100} height={100} fill="#252933" />
            <Canvas width={100} height={100} bind={params.drive} onDraw={paint} />
        </Knob>
        <Value x={50} y={124} width={100} height={32} align="center" bind={params.drive} />
    </Panel>
}
```

The child Canvas has no input handlers, so it passes pointer events through to the knob. Keep interactive layers separate unless the top layer should intercept the pointer. Use `state="local"` for independent animation state in each repeated Canvas. See [Canvas](CANVAS.md) for drawing and [components](COMPONENTS.md) for optional artwork.

## Regions

Every region needs a positive `width` and `height`. Children use local coordinates. The region paints no permanent face. The host draws keyboard focus, numeric entry and pop-up choice lists. You may place all artwork outside the hit region as well.

| Region | Binding | Behavior |
|---|---|---|
| `Knob` or `Drag` | `bind={params.drive}` | Move up to increase. The full range spans 180 pointer pixels. |
| `Slider` | `bind={params.mix}` | Click or drag to an absolute position. Horizontal increases to the right. Set `orientation="vertical"` to increase upward. |
| `XYPad` | `bindX={params.drive} bindY={params.mix}` | Two distinct parameters, both edited by one drag. Bottom left is the minimum. Both restore in a single undo entry when history is enabled. |
| `Toggle` | `bind={params.power}` | Switch between endpoints. Use a two-option Choice or a numeric range. An optional `label` names the switch. Values from halfway up the range count as on. |
| `Select` | `bind={params.quality}` | Open a menu of the declared Choice labels in declaration order. Put a bound `Value` inside for the selected label. |
| `Button` | `action="undo"` | Execute `undo`, `redo`, `saveA`, `saveB`, `recallA` or `recallB`. Optionally set `label`. The existing `Action` region supports the same actions. |
| `Button` | `label="High" bind={params.quality} value={4}` | Set a physical value within the declared range or one of the exact numeric choices. |
| `Button` | `label="Invert" onClick={invert}` | Run a named Canvas2D input handler. An optional `bind` supplies `c.param`. |

Button accepts a separate `id` for rehearsal. A callback runs on activation from mouse or keyboard and may change shared state and host parameters. It has no drawing surface or animation loop. Leave continuous simulation in a Canvas. A callback writing several parameters creates individual edits.

```mudx
function invert(c: Canvas2D) {
    c.set(c.param, 1 - c.get(c.param));
}
```

Use `<Button id="invert" label="Invert" bind={params.mix} onClick={invert} width={80} height={32}>` around any artwork for a 0–1 mix parameter.

## Gestures and accessibility

Each slider, knob, select and XY axis takes its accessible name from the host parameter. Tab moves through controls and focuses each pad axis independently. Use arrows for a 1% step or one Choice, Home and End for limits, Page Up and Page Down for 10%, Delete to reset. Shift divides continuous steps and drag distance by ten. Holding Shift before pressing a slider or pad starts relative adjustment from the current value.

Enter or secondary click on a knob or slider opens numeric entry. Use Enter to confirm and Escape to cancel. Double-click or Alt-click a knob, slider or pad to restore defaults. Select uses the platform's menu. A focused button or toggle accepts Space. The processor receives begin and end notifications, including when a drag loses capture. Undo history tracks editor changes separately from host automation.

## Verification

The [test view](../verification/headless/View.mudx) exercises all six region types, custom painting, the built-in history actions and an arbitrary click callback. The [event script](../verification/headless/events.json) runs against the packaged VST3. Browser tests use Chromium and WebKit from the web test setup.

```sh
mkdir -p .tools/headless
p=verification/headless/Controls.mud
./mud build "$p" --out .tools/headless/native
./mud validate "$p" --out .tools/headless/native --editor
./mud rehearse "$p" --out .tools/headless/native --at 0.4 \
  --script verification/headless/events.json --capture .tools/headless/take
./mud ui "$p" --out .tools/headless/demo.html
node verification/headless/web.cjs
cargo test --locked --test headless_controls
```

Use a fresh take directory for each native capture.
