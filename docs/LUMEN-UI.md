# Using Lumen

[Lumen](../examples/Lumen.wave) turns down narrow spectral peaks that stand above their neighbors. Play a passage with a ringing note or a sharp consonant. Drag the amber ring over that frequency and move down until the ring softens. Narrow **Span** if nearby notes lose too much presence. Set **Mix** to zero to hear the dry input.

## Read the display

- The horizontal axis runs from 20 Hz to 20 kHz on a logarithmic scale. The left axis shows level in dBFS. The dashed pearl line is the input and the solid mint line is the output. Where they coincide, mint covers pearl.
- The amber trace measures a drop in level. Read it downward from zero on the right axis. **Peak reduction** is the largest observed drop in the current frame among significant input bins. A dash means there is no qualifying measurement. A reading of 0.0 dB means a signal was measured with no appreciable drop.
- The ring sets **Focus** and **Depth**. The bracket marks the two frequencies where the processor's focus weighting falls to half. The shading fades to zero one full **Span** above and below Focus. These guides remain visible with playback stopped.
- Hover to inspect the nearest analyzed bin. **Change** is output minus input, so a 6 dB drop reads −6 dB. Outside the analyzed range or without audio, the cursor reads frequency alone.

On a phone, the legend sits below the title. The six dials sit below the plot in portrait and beside it in short landscape windows. The editor uses the space left by the player's transport. When tick labels get crowded, Lumen shows fewer numbers and keeps the same grid, frequency range and FFT resolution.

Wave aligns the input with the output before analysis. The editor receives stereo power levels from the bridge's 4,096-point FFT. At 48 kHz, the bin spacing is 11.71875 Hz. The plot preserves the highest input and output levels in each horizontal pixel column. For reduction, it compares input and output **at the same bin** before taking the largest drop in that column.

The reduction trace and meter exclude input bins below −84 dBFS or more than 42 dB below the loudest displayed input bin. This keeps near-silent ratios from dominating the meter. Hover still shows the original bin values. The measured difference can diverge from the processor's internal gain because of windowing, overlap and changing audio. The right scale ends at 24 dB. The numerical readout can exceed that scale.

## Adjust the sound

| Control | Range | Initial setting | Effect |
| --- | --- | --- | --- |
| Depth | 0–24 dB | 9 dB | Limits attenuation in the wet signal. |
| Focus | 250 Hz–16 kHz | 3.20 kHz | Centers the region of strongest suppression. |
| Span | 0.25–5 octaves | 1.50 octaves | Widens or narrows the region around Focus. |
| Sensitivity | 0–100% | 58% | Higher settings catch less pronounced peaks. |
| Release | 15–700 ms | 115 ms | Sets how quickly attenuation relaxes after a peak subsides. |
| Mix | 0–100% | 100% | Blends from dry input to the processed signal. |

Drag a dial vertically or use the mouse wheel over a focused dial. On a touchscreen, drag the amber ring to change Focus and Depth together, or tap a number to edit it. The arrow keys take one step and Page Up or Page Down take ten. Home and End select the limits. Hold Shift to make finer adjustments. With the plot focused, Left and Right move Focus. Down increases Depth and Up reduces it.

Click a number or press Enter on a dial to type a value. Focus accepts `3200` and `3.2 kHz`. Sensitivity and Mix accept percentages, so `58` and `58%` both send `0.58` to Wave. Press Enter or leave the field to apply a valid number. Values outside the range stop at the nearest limit. Escape cancels. Double-click, Option-click or press Delete on a dial to restore its default. The same actions on the plot reset both axes.

The eye button hides the glass. The WebGL 2 shader models a beveled lens with curved faces, internal reflections and scattered light. Low, middle and high frequency energy move the optic and its highlights. Measured reduction warms the reflections. System Reduce Motion keeps the lens still while the meters continue to work. Canvas draws a simpler version if WebGL is unavailable or the context is lost. The editor clears stale measurements when the stream stops.

## Check the editor

From the project root, generate the offline view and take a small WebKit snapshot.

```sh
./wave ui examples/Lumen.wave --out out/lumen.html
./wave snapshot examples/Lumen.wave --width 640 --height 400 \
  --set focus=6400 --set depth=12 --set mix=0.75 \
  --out out/lumen.png --fields output,geometry,values,accessibility
```

Expect **6.40 kHz**, **12.0 dB** and **75%**, with all six dials visible. The static editor and the standalone [HTML file](../examples/lumen/View.html) accept edits without generating audio. Use a plug-in instance or a playable Wave web build for live spectra. See [editor tests](UI-TESTS.md) for scripted interaction checks.

To check the editor and transport together, export the player and inspect several phone and desktop sizes.

```sh
./wave web examples/Lumen.wave --out out/lumen-player.html
./wave snapshot out/lumen-player.html --sizes 320x568,375x667,390x690,430x840,568x320,600x680,640x470,900x620
./wave snapshot out/lumen-player.html --width 390 --height 690 --out out/lumen-phone.png
```

Expect zero flagged sizes. Add `--canvas` to include spectrum label collisions. Inspect the PNG for shader fallbacks, line contrast and any intentional overlaps.
