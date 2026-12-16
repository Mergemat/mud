# Playing Parallax

[Parallax](../examples/Parallax.wave) is a stereo modulated echo. Start with **Glass Orbit** and play a short chord. Drag the ribbon to the right to separate the repeats, then up to hear a longer tail. Try **Tape Slap** for a short, close repeat or **Slow Current** for a wider, wavering return.

## Controls

| Dial | Range | Default | What changes |
| --- | --- | --- | --- |
| Time | 30–850 ms | 275 ms | Nominal spacing between echoes |
| Feedback | 0–91% | 48% | Amount of the filtered return fed back into the delay |
| Tone | 300 Hz–18 kHz | 6.20 kHz | Low-pass cutoff for the echoes, with a logarithmic dial |
| Drift | 0–12 ms | 2.5 ms | Depth of the delay modulation and offset between channels |
| Drive | 0–18 dB | 4.0 dB | Saturation of the signal entering the delay |
| Mix | 0–100% | 38% | Blend from dry input to wet return |

- **Ribbon** — Drag horizontally for Time and vertically for Feedback. The lower and left marks show the two settings. With keyboard focus on the display, use Left/Right and Up/Down for the same edits.
- **Dials** — Drag up to increase a value or down to decrease it. Use the arrow keys for a single step, Page Up/Down for ten steps and Home/End for the limits. Hold Shift during a drag or arrow adjustment for one tenth of the movement.
- **Exact values** — Click a readout or press Enter on its dial. Type `6200` or `6.2 kHz` for the same cutoff. Feedback and Mix take percentages, so `48` and `48%` both send `0.48` to Wave. Enter or leaving the field commits a valid edit. Escape cancels. Values outside the range stop at the nearest limit.
- **Reset** — Double-click, Option-click or press Delete on a dial to restore its default. The same actions on the ribbon restore both axes. The header Reset button restores all six defaults.
- **Presets** — Step through six sounds with the chevrons or open the name to choose one. Use the arrows and Enter to select, or Escape to close. A dot marks an edited preset. The host stores the six parameter values. An exact match restores the corresponding preset name.

On a phone, drag a dial with one finger or tap its number to type. The web player reserves space for playback controls. In short landscape windows the six dials move beside the ribbon, leaving room to inspect both peak traces on the left. The preset menu and **?** button stay in the header.

## Display and metering

The folded ribbon visualizes the controls and the incoming audio data. Time changes the viewing angle and Feedback spreads the folds. The stereo peaks move the surface and highlights, and the mono scope bends its contours. The ribbon settles when audio stops.

The top left shows the most recent **output sample peak** for each channel. The solid blue line follows L and the dashed orange line follows R. Each reading is `20 × log10(peak amplitude)` in dBFS, rounded to two decimal places. The compact plot covers −48 to +6 dBFS. Numbers keep their actual range beyond the edges. A red **!** latches independently on a channel that reaches or exceeds 0 dBFS. A full-scale sample alone cannot establish clipping or an intersample true peak.

Click the plot, or focus **Expand peak history** and press Enter or Space. Two aligned lanes show −72 to +12 dBFS with ticks every 6 dB. **MAX** keeps the highest sample peak since opening the editor or pressing **Clear max**. Clearing leaves the history and all six dials untouched. Zero reads **−∞**. When both channels fall silent, the compact trace clears and the expanded view retains recent readings for inspection.

Point to a reading in either lane or tab to the plot and use Left/Right. Both channel numbers follow the cursor. Home selects the oldest reading and End returns to **Now**. Move off the plot to return to live readings, or press Escape inside the monitor to return to the ribbon.

The horizontal axis counts up to 90 successive peak reports from `Wave.subscribe`. For example, **−3** selects the third update before the latest one. That offset moves with incoming audio. The bridge supplies no sample timestamps. Delivery is typically around 30 updates per second and can slow down under load. Consecutive all-zero reports share one silent endpoint. The display measures peaks received while the editor is open.

Open the **?** menu to turn off audio-driven motion. The editor also honors the system’s reduced-motion preference. Metering and direct edits stay active. If WebGL is unavailable or its context is lost, SVG draws contours from the same 3D mesh. The ribbon remains interactive.

## Preview and check

From the project root, generate a self-contained editor or capture the small layout with two parameters set.

```sh
./wave ui examples/Parallax.wave --out out/parallax.html
./wave snapshot examples/Parallax.wave --time 2 --width 640 --height 400 \
  --set time=415 --set feedback=0.65 --out out/parallax.png \
  --fields output,geometry,values,accessibility
```

The snapshot should show **415 ms** and **65%** with all six dials visible. See [editor tests](UI-TESTS.md) for scripted checks. The HTML preview works offline. Opening [View.html](../examples/parallax/View.html) directly also enables local edits. Both stay silent on their own. Use the plug-in or a playable Wave web build to hear the echo and see the meters respond.

To check the complete player, capture two seconds into the demo at phone and desktop sizes. Choose a new output directory for each run.

```sh
./wave web examples/Parallax.wave --out out/parallax-player.html
./wave snapshot out/parallax-player.html --canvas --time 2 --scale 1 \
  --sizes 320x568,390x690,568x320,640x360,740x360,812x375,844x390,900x620 \
  --out out/parallax-sizes
```

Expect no flagged sizes. At **568 × 320**, check that both rows of dial values fit above the transport. Open the peak history and use **Clear max**, then return to the ribbon and choose **Slow Current** to check the preset name.

Run the [Parallax checks](../verification/parallax/check.py) on macOS from the project root.

```sh
python3 -B verification/parallax/check.py --wave target/release/wave
```

The tests capture the production editor in WebKit at five sizes from 390×770 through 2400×1600, compare signed float WAV impulses against calculated peaks, and exercise silence, full scale, keyboard inspection, clearing and idle updates. A separate fixture computes 180 stereo reports from a six-second demo render and feeds them through a stand-in for the public subscription. It checks all 90 retained pairs and a held peak that has already scrolled out of view. PNGs go to `.tools/parallax/` by default. Use `--out DIR` to choose another folder.

The editor consumes the [Wave bridge](CONTRACT.md#editor-bridge) in actual [model units](../examples/parallax/Model.wave). Each edited axis has its own begin/set/end gesture. Incoming automation repaints idle controls without writing back. The [processor](../examples/parallax/Processor.wave) defines the signal path. Wave applies the smoothing times declared in the model.
