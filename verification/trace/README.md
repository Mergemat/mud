# Test the Trace editor

Use macOS with MUD installed, Python 3, NumPy and SciPy. From the checkout
run the following command. Omit `--out` for a numeric and interaction pass
without a PNG. Supply `--mud /absolute/path/to/mud` to select a different
installation. The script removes `MUD_ROOT` from the command environment.

```sh
.tools/py/bin/python -B verification/trace/check.py --out .tools/trace-lab/trace.png
```

The runner writes short stereo float WAVs to a temporary directory under
`.tools/trace-lab`. Each synthetic test uses the actual example, a WAV,
an exclusive end time, 0.2 s of history and a WebKit script. The script
reads the displayed frame before it operates Hold, Resume and Reset.
It also checks focus, button hit targets and whether the viewport overflows.
Space, arrow and Escape events test hold, movement between displayed
windows and bins, and return to live mode. The adjacent bin’s visible
labels must agree with the reference to two decimal places.
The optional image uses 5.8 seconds of the generated demo and verifies
the final reading after 174 updates. A public
`mud render` checks every sample of the asymmetric signal, including
values above full scale, for exact transparency.

The reference uses the original WAV samples. For the last 4,096 frames it
computes peak, stereo RMS, mean-centered correlation and the loss from
folding to (L+R)/2. Startup excludes unavailable samples from time-domain
statistics and zero-pads the beginning for the FFT. A half-sample-centered
Hann weights each channel separately. NumPy computes the two real FFTs.
Their magnitudes divide by the Hann sum and double only at interior bins.
The test averages channel powers, converts to dBFS and checks the strongest
non-DC bin. Nyquist and its neighbor can tie at the same calibrated level.

Fixtures cover 44.1 to 192 kHz, a 17 kHz opposite-polarity tone, dual mono,
960 valid startup samples, a louder fifth harmonic, hard pan, unequal DC
offsets, overload, Nyquist and silence after a loud segment. Samples after
the requested time carry a distinctive level to catch lookahead. A peak
level error above 0.0001 dB fails the test.

Snapshot scripts run after replay stops. These checks exercise the controls
against the last displayed frame. They cannot establish behavior during
concurrent live audio, DAW transport changes or physical keyboard input.

## Live checks

Build a local preview, then exercise its AudioWorklet in WebKit and
Chromium. Use the browser dependencies set up by `web/test.py --browser`.
The script inserts a muted test sink after the actual audio graph. No
recording, system volume changes or network access are needed.

```sh
mud web tests/plugins/Trace.mud --out dist/Trace.html
node verification/trace/play.cjs dist/Trace.html
```

This checks a live cursor and a held cursor while the player clock
advances, keyboard navigation, Resume, a complete wrap of the six-second
history and four layouts. The measured update rate counts DOM updates of
the window end. It cannot measure physical refresh rate or GPU frame time.

On macOS with JUCE and the tools cache prepared, run the packaged host probe.

```sh
python3 -B verification/host/editors.py --trace
```

It builds fresh VST3 and AU effects and reads the actual hidden WebKit views
in two hosts. The probe sends opposite-polarity exact-bin tones at 48, 96
and 192 kHz. It checks the visible level, mono null, correlation, sample
transparency, Hold while rendering, demand for the high-rate stream,
Clear, sample-rate changes and closing/reopening. A retained AU editor
may display the last reading as Stopped. A fresh one should be Ready.
In either case the next live window must replace it. No physical inputs,
speakers or DAW automation are involved. See [the results](../../reports/trace.json).
