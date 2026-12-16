# Trace

[Trace.wave](../examples/Trace.wave) is a zero-latency stereo monitor. Its
entire audio path is `output = input;`. The [view](../examples/trace/View.html)
uses the public `Wave.onAudio` and `Wave.onSpectrum` subscriptions. There are
no parameters, display packages or styling choices required by the language.
A new plugin still starts with plain editable controls.

## Run it

From a prepared Wave checkout, create a browser player or build native
products. Drag a local recording into the player to inspect other material.

```sh
wave web examples/Trace.wave --out dist/Trace.html
wave validate examples/Trace.wave --web dist/Trace.html --play
wave build examples/Trace.wave
wave validate examples/Trace.wave --editor
```

For a still image, `--time` selects the end of the inspected segment. Use
`--history` to fill the preceding display. For longer records or exact
offline measurements, see [audio analysis](ANALYSIS.md).

```sh
wave snapshot examples/Trace.wave --time 6 --history 6 --out trace.png
```

## Read the display

Move over the history to read a time and frequency. Press **Hold** or
click the graph to keep a window. With the graph focused, Space toggles
Hold, horizontal arrows move between measured windows and vertical arrows
step through FFT bins. Shift changes the vertical step to ten bins. Escape or **Resume** returns
to the live signal. **Clear** discards the display history. None of these
controls affects the audio path.

- **Waveforms** show signed minimum and maximum per channel for each
  1/120-second column. Their shared range adapts to the largest visible
  excursion. Cyan is left and amber is right.
- **Spectrogram** covers six seconds from DC to the session's Nyquist
  frequency. The vertical scale is nearly linear near DC and approaches
  logarithmic spacing at higher frequencies. Each image row uses the
  loudest covered bin, displayed over a 108 dB range. Colors saturate
  at 0 dBFS. The numerical cursor retains the original bin value down to
  the analyzer floor of −144 dBFS.
- **Spectrum** at the right follows the same window. The strongest
  non-DC bin and the cursor bin can differ. A 4,096-sample Hann window
  gives 11.71875 Hz bin spacing and spans 85.33 ms at 48 kHz. Each channel
  is transformed independently, then their powers are averaged. Equal
  and opposite channels stay visible. Levels use full-scale sine peak
  calibration. Bin spacing and window size limit actual resolution.
- **Readings** show channel sample peaks, stereo RMS, mean-centered
  correlation and loss when summed to mono as `(L + R) / 2`. Complete
  cancellation reads ∞. Silence or constant channels can leave a value
  undefined. Startup statistics exclude missing samples. These are
  window readings. For true peak and integrated LUFS use `wave analyze`.

## Narrow screens

The five readings form two rows on narrow screens. Very short views keep
a single row and use fewer tick labels. Numeric precision, frequency
coverage and the six-second time scale stay the same.

```sh
wave snapshot dist/Trace.html --time 6 --history 6 --canvas \
  --sizes 320x568,390x690,568x320,900x560 --scale 1 --out out/trace-layouts
```

## Timing and cost

The editor pairs samples and spectra at the same end frame. The waveform
uses available samples from the native or web bridge at the audio sample
rate. Host delivery occurs at display cadence. One FFT result can cover
several columns. Late frames can leave gaps, particularly at 192 kHz where
4,096 samples span just 21.33 ms. The editor leaves missing intervals
blank and resets after a discontinuity, sample-rate change or Hold.

A fixed 720-column circular canvas stores the colors. Each received FFT
is kept once for inspection while any column refers to it. Hold removes
both subscriptions. The host can stop the high-rate display transfer when
there are no remaining listeners. No new FFT runs inside this effect's
audio callback.

The [test instructions](../verification/trace/README.md) cover independent
numerical references, actual packaged hosts and muted playback. See the
[numerical](../reports/trace.json), [browser](../reports/trace-live.json)
and [host](../reports/trace-native.json) results.
