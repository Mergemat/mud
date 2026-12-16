# Views

Declare `view "View.html";` in the plugin. Supply a self-contained HTML document with inline CSS, scripts and assets. The host embeds WebKit. Use DOM, Canvas, SVG or WebGL. The bridge runs before your scripts and injects no styles, widgets or layout. A plugin without a view uses unstyled HTML inputs.

```js
const p = Wave.params[0]
const control = document.querySelector('input')
Object.assign(control, {min: p.min, max: p.max, step: 'any'})
control.onpointerdown = () => Wave.begin(p.id)
control.oninput = () => Wave.set(p.id, control.valueAsNumber)
control.onchange = control.onpointercancel = control.onblur = () => Wave.end(p.id)
const unsubscribe = Wave.subscribe(({values}) => {
  control.value = values[p.id]
})
```

- `Wave.name`, `Wave.params` (id, unit, min, max, default, smooth_ms) and `Wave.values` use declared units.
- Call `begin` and `end` around gestures, including keyboard edits. `set` takes a finite number and clamps it. Never write directly to values.
- `subscribe` immediately sends {values, peak, scope}. Peak is a linear left/right pair. Scope is a mono display trace, empty until audio arrives. Copy it for history. Render through requestAnimationFrame. A slow view can miss display frames.
- Use `wave ui FILE --out out/view.html` for a static editor or `wave web FILE --out out/play.html` for audio. `wave snapshot FILE --set id=0.5 --out out/view.png` checks the editor in WebKit. Use `--script test.js` to run an async JavaScript body and return a JSON value. Throw to fail. `--width` and `--height` set the viewport.

Open only trusted views. Static previews have no upstream audio or host automation.
