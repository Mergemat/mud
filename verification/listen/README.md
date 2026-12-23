# Local listening room

Generate this page after [release validation](../../skills/mud/references/products.md#native-validation) and
the [benchmark matrix](../../docs/BENCH.md).

```sh
python3 -B verification/listen/build.py
node verification/listen/check.cjs
open dist/Listen.html
```

The page uses static measurement figures, local Web Audio playback and
the release reports. It has no dependency on a server or CDN. Audio loads
only after pressing Play. Keep `Listen.audio.js`, the five named players
and their `-Audition` folders beside the page.

Every effect receives the same 480,000 stereo frames. The generator checks
all dry sources byte for byte and verifies that Trace is transparent. The
graphs use the original wet signal. Matched sets the wet signal to the
integrated loudness of the dry one. Difference is original wet minus dry,
including any level change. All signals are compensated for declared
latency before comparison. Gain transitions settle over a short interval
and start at a monitor gain of −12 dB.

The offline test renders the page's graph using browser audio processing,
suspending the audio clock at known block boundaries to change the
selection. It compares 2,048 frames per channel for each combination of
effect and audio path against the original dry, matched or subtracted WAV
samples. Each excerpt must contain a nonzero signal except the Trace
residual, which must be exactly silent. A separate live browser run checks
play, pause, seek, effect changes, plots, performance data and trial
counts. [Recorded results](../../reports/listen.json) cover Chromium and
WebKit in offline mode. The browser prerequisites are the same ones used
for [layout checks](../layout/README.md).
