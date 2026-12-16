# Editor layout checks

Run the regression on macOS from the project root.

```sh
node verification/layout/check.cjs target/release/wave
node verification/layout/replay.cjs target/release/wave
node verification/layout/canvas.cjs
python3 -B verification/layout/measure.py --wave target/release/wave
```

The test uses the current release build, Playwright Core 1.64.0 and browser engines
under `.tools/web`, plus prebuilt Trace, Parallax and Lumen pages in `dist`.
Build an updated CLI after editing the runner. The checks work offline. Temporary views, scripts and
the Wave cache live in `.tools/layout`.

The native pass checks the integrated `--sizes` reports and runs the helper in WebKit via `wave snapshot --no-image --script`
against the plain Trim controls and the three custom editors. Chromium and
Playwright WebKit call the helper from the player window with a same-origin
frame as the target. Both inspect the player and the editor at 640 × 400,
900 × 560 and 1440 × 900, then open the Parallax preset list and help dialog.
The editor frame uses its own viewport below the transport.

Every engine also runs three small fixtures. One verifies a viewport overrun,
a clipped range input, a scaled clip, a thick border, a covered ARIA slider,
an overflowing button label and two overlapping buttons in an open shadow root.
A second checks intentional nesting, invisible proxies, transformed sliders,
scrolling, a popup and an absolutely positioned child escaping a clipping box.
The final fixture verifies that twelve findings return eight issues and four
omitted.

## Interpretation

`checked` counts visible control candidates, including controls that may be
outside the viewport. Each control reports at most one issue. Edge distances
are rounded CSS pixels beyond the boundary, with a 1.5 px tolerance.
Overlaps require the same unrelated control to intercept at least three of
nine sampled points on the underlying control. A bounding box intersection
alone cannot trigger a warning. Clipping uses the ancestor's padding edge and
a browser hit test in the suspect strip. Scrollable inner axes are exempt.

This is a focused DOM check. Small occlusions between samples, non-control
overlays, closed shadow roots and details drawn inside a canvas can escape
detection. Complex transforms and clipping paths can make rectangular edge
estimates approximate. Text checks target direct text runs in button-like
controls and links. Ellipses and editable text can be intentional. Use a
snapshot to review each flagged state and the editor's rendered graphics.

`measure.py` runs six Parallax sizes in one session, then as individual
`--sizes` calls. It alternates order across five pairs after warmup,
checks the same number of controls and records wall time and CLI output
bytes for each. The repeated layout retains script state and history,
so tests cover resizing as well as initial size. See [measurements](../../reports/layout-speed.json).

The CLI check also exercises duplicate sizes, image dimensions and naming,
a resize error on the second frame, and refused overwrites. `replay.cjs`
injects the same scripts into WebKit and Chromium to compare time, clocks,
four analysis channels, scope and peak with an aligned native reference at
191,999 Hz with 8,448 samples of delay. It also checks the full six-second
Trace history. `canvas.cjs` exercises text alignment and rotation, DPR,
clipping, redraws and work limits. To replay the original regressions give
it three HTML paths in order, current Trace, old Trace and old Lumen.

The optional Canvas helper records the latest ordinary 2D text runs per
visible canvas. It estimates transformed ink rectangles using TextMetrics.
It skips explicit clip paths, invisible or masked draws and nearly identical
overprints. Image replacement, complex compositing, CSS transformations,
different overlapping canvas elements and text drawn by shaders need human
review. Limits are 512 text runs per canvas, 2,048 per document and 16,384
candidate comparisons. `omitted` includes work skipped at these limits.
