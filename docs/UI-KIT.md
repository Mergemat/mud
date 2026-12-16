# WaveKit and the generated editor

Leave out the `view` declaration to get a working editor. Try the one-dial
[Filter](../examples/Filter.wave) in a self-contained HTML file.

```sh
./wave ui examples/Filter.wave --out out/Filter.html
```

Open the output in a browser. The controls work offline. The scope and meters
show the audio frames supplied by the host, so a static preview starts with a
flat trace and silent meters. For a repeatable WebKit check, see
[Testing a Wave editor](UI-TESTS.md).

## Using the editor

The bank follows declaration order. A plugin with no parameters gets a
full-size monitor. A single dial sits beside the monitor in a wide window.
Larger banks reflow as the window changes size. Scroll the bank, tab through
its controls, or use the arrows beside the visible parameter range.

| Action | Result |
| --- | --- |
| Drag up or right with a mouse, pen or finger | Increase the value. The first movement chooses the axis. |
| Hold Shift or turn on **Fine** | Reduce drag, wheel and keyboard steps to one tenth. |
| Click the blue value or press Enter on a dial | Open a numeric field in the parameter's declared unit. |
| Press Enter or leave the field | Apply a valid entry. Escape cancels. Invalid input stays selected on Enter and is discarded on blur. |
| Double-click, double-tap, Delete or Backspace | Return one dial to the default marked by the dot. |
| Arrow keys or wheel over a focused dial | Make a small adjustment. Page Up and Page Down take larger steps. |
| Home or End | Set the minimum or maximum. |
| Escape during a drag | Restore the value from the start of the gesture. |

Bare numbers always use the declared unit. For example, a dial displaying
**1.5 kHz** opens at `1500`. You can enter `2200`, `2.2k` or `2.2 kHz`.
Time accepts `250 ms` or `0.25 s`. Gain accepts `-3 dB`. Float values keep
their original scale. Entries outside the range clamp to the nearest endpoint.

**A** and **B** compare two sets of parameter values. **Copy to B** replaces B
with the current A settings, and vice versa. Switching slots recalls the other
settings through ordinary host gestures. **Reset** restores the declared
defaults in the active slot. Only the live values belong to the host. The
inactive comparison is local to the open editor.

The scope plots the mono sample window. Its selector changes vertical
magnification. **Hold** freezes just the trace, and **Resume** shows the
latest frame. The L and R meters continue to show independent peak levels in
dBFS. These display controls never write audio parameters.

## Using widgets in a custom view

Wave injects [the bridge](CONTRACT.md#editor-bridge) and `window.WaveKit`
before your view scripts. Loading the kit creates no elements, installs no
styles and subscribes to no events. Each widget factory returns a detached
element, installs styles scoped to that widget class on first use and binds
the element to Wave. You choose its parent, size and position.

For example, add `view "Trim.html";` inside the plugin in a copy of
[Trim.wave](../examples/Trim.wave). Put this document next to the source.

```html
<!doctype html>
<html lang="en">
<head>
  <title>Trim</title>
  <style>
    body { margin: 0; background: #e0e7ed }
    #panel {
      --wk-accent: #1856be;
      --wk-trace: #88f5db;
      display: grid;
      grid-template-columns: minmax(0, 1fr) 120px 28%;
      grid-template-rows: minmax(0, 1fr);
      height: 100vh;
      padding: 16px;
      box-sizing: border-box;
      align-items: center;
    }
    #panel > .wave-scope, #panel > .wave-meters { width: 100%; height: 100% }
    #panel > .wave-knob { width: 100%; height: min(75vh, 320px) }
  </style>
</head>
<body>
  <main id="panel"></main>
  <script>
    const trim = WaveKit.knob('trim', {label: 'Output Gain'});
    document.querySelector('#panel').append(WaveKit.scope(), WaveKit.meters(), trim);
  </script>
</body>
</html>
```

The widgets need no additional script tags, fonts, network requests or build
step. For a view with a changing layout, call `widget.dispose()` before
removing a widget permanently with `widget.remove()`. This ends an active
gesture, detaches its listeners and stops pending canvas work. Reparenting a
live element needs no teardown.

### Widget API

`WaveKit.knob(id, options)` accepts an ID string or its descriptor from
`Wave.params`. Both options are optional. `label` overrides the display name,
and `fine` starts the dial in fine mode. The returned `.wave-knob` exposes
the following properties and methods.

| Member | Meaning |
| --- | --- |
| `value` | Current value in actual units, read only. |
| `active` | True during an adjustment or value entry, read only. |
| `fine` | Boolean switch for persistent fine control. |
| `setValue(number)` | Clamp and send a single edit. Unchanged and non-finite values do nothing. A pointer drag owns its dial until release. |
| `reset()` | Apply the declared default through the same edit path. |

`WaveKit.scope()` returns a `.wave-scope` with a canvas and display controls.
Set its `held` property to `true` or `false` to freeze or resume the trace.
`WaveKit.meters()` returns a `.wave-meters` with two peak bars and numeric
readouts. Both canvases track their element size and device pixel ratio.
Incoming frames share a single repaint per widget per animation frame.

The dial has `role="slider"`, `data-param` set to the original ID, numeric
ARIA bounds and value, and formatted `aria-valuetext`. The widget sends one
`Wave.begin(id)` and `Wave.end(id)` around each changed gesture. It follows
host automation and recall without sending those updates back to the host.

### Helpers for your own controls

The parameter argument `p` below can be an ID or a descriptor.

| Helper | Result |
| --- | --- |
| `WaveKit.label(id)` | A readable name, such as `Low Cut` for `lowCut` or `low_cut`. |
| `WaveKit.format(p, value)` | Compact display text, including units where applicable. |
| `WaveKit.parse(p, text)` | A clamped number in declared units, or `null` for invalid text or units. |
| `WaveKit.normalize(p, value)` | Dial position between 0 and 1. |
| `WaveKit.denormalize(p, position)` | Actual value at that position. |

Positive Hz ranges use logarithmic travel. For 20 Hz to 20 kHz the midpoint
is about 632.46 Hz. A range starting at 0 Hz uses `log(1 + Hz)` so zero is
reachable. Signed frequencies and other units use linear travel. Pass the
actual value to `Wave.set`.

### Styling

Set these CSS custom properties on a widget or its container. Use a parent
selector such as `#panel > .wave-knob` to override the built-in dimensions.

| Variable | Affects |
| --- | --- |
| `--wk-ink`, `--wk-accent` | Labels, dial arc, default marker, focus and value text |
| `--wk-scale`, `--wk-track` | Scale ticks, endpoints and unfilled arc |
| `--wk-field` | Numeric entry background |
| `--wk-glass`, `--wk-trace` | Display background, trace and lower meter segments |
