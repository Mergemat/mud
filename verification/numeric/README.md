# Wave numerical regressions

Run from the repository root with Python, NumPy, SciPy and SoundFile installed.

```sh
.tools/py/bin/python verification/numeric/run.py --reference-only
.tools/py/bin/python verification/numeric/run.py --wave ./wave
.tools/py/bin/python verification/numeric/run.py --wave target/release/wave --json
```

The first command runs seven self-checks without starting Wave. Each full run adds
12 black-box cases at each of 44,100, 48,000 and 96,000 Hz. The executable must
exist and be executable. Tests call it via argv, read JSON from stdout and open the
actual WAV files. The harness creates temporary audio under this directory and
removes it after each case. It has no engine bindings, build step, or timing limits.

The runner exits nonzero on failure. Test names and diagnostics go to stderr.
`--json` adds one JSON object on stdout with the mode, rates, test counts and
per-comparison maximum errors, tolerances, and scalar measurements. A reference-only
result has an empty CLI checks array. Check `ok` and `reference_only` when collecting
evidence.

## Signals and references

- **Gain** checks a smoothed dB parameter at its default and two overrides, including
  an output above 0 dBFS. The first sample must reflect the initial target.
- **State** uses a first-order IIR on each channel. The output also depends on the
  original opposite channel and channel index. A tap isolates the updated state.
- **Delay** compares impulses, zero-lag causal clamping, interpolation and a feedback
  loop to a SciPy transfer function. The three taps expose the wet signal, the loop
  input and a read immediately after the write. The default lag is fractional at
  every rate. A separate binomial echo train checks the feedback reference.
- **Block boundaries** use a 4,093-frame seeded stereo probe with distinct impulses
  and initial silence on the right. Both stateful plugins must produce identical
  decoded samples at 1, 37, 128 and 512 frames per block, including the final partial
  blocks. Every render checks frame count, sample rate, zero faults and stereo float WAV.
- **Frequency response** compares a flat gain and the complex fractional-delay
  response. Phase errors wrap modulo 360 degrees. The analytic group delay is
  checked at every interior bin, avoiding endpoint differentiation conventions.
- **Sources and analysis** check a generated 997 Hz sine, two coherent FFT tones,
  known second and third harmonics, clipping counts, peak, RMS, dBFS, stereo
  correlation, integrated loudness and an intersample peak.
- **Loudness** uses the two 48 kHz filters and gates in
  [ITU-R BS.1770-5, Annex 1](https://www.itu.int/rec/R-REC-BS.1770-5-202311-I/en).
  The oracle resamples the band-limited test signals to 48 kHz before filtering.
  A 997 Hz calibration tone checks the absolute scale. Two levels of a stepped
  70 Hz / 5 kHz programme exercise the relative and absolute gates separately.
  A tapered quarter-rate sinusoid with maxima between samples checks true peak.
  These probes cover selected meter behaviours. Full meter certification is outside their scope.

## Error bounds

All comparisons use absolute errors. Input samples are quantized once to float32
before the float64 reference calculation. The assertions in `run.py` give the
exact per-quantity bounds.

| Quantity | Maximum error | Reason |
| --- | ---: | --- |
| Gain and state samples | 4e-7 | Float32 rounding in a short stable recurrence and dB conversion |
| Delay samples and taps | 1.6e-5 | Delay-to-sample conversion, interpolation and feedback rounding. One float32 step at 120 samples is about 7.6e-6 |
| Block-size comparisons | 0 | Partitioning cannot change sample order or state |
| Delay magnitude, phase, group delay | 0.002 dB, 0.025°, 0.02 samples | Float FFT precision and numerical phase differentiation |
| Coherent FFT amplitudes | 0.015 dB | Window gain normalization |
| Integrated loudness | 0.08 LU | Different rate adaptation of the K-weighting filters |
| True peak | 0.3 dB | Different interpolation filters. The test peak is 3.01 dB above the sample peak |

The CLI contract leaves some analysis field names open. The spectrum check expects
`hz` and one of `magnitude_db`, `magnitude_dbfs`, `dbfs` or `db` in one-sided peak dBFS.
Harmonics must report `thd_db`, `thd_percent` or `thd_ratio`. Missing measurements
fail the run. No CLI cases are skipped.

## Listening clips

```sh
.tools/py/bin/python -B verification/numeric/preview.py --wave target/release/wave
```

This separate black-box check compares PCM16 output with analytic tones at exact sample times for nine rate pairs, including unusual clocks. The stopband column records the largest decoded sample from one out-of-band tone per applicable pair. Zero means below one PCM16 quantization step for these inputs. It does not measure the full filter response.

Use `--before path/to/older/wave` to also benchmark a two-second slice 110 seconds into a two-minute stereo float32 WAV. One warm-up precedes nine interleaved pairs. Startup, file I/O, JSON and subprocess overhead are included. The comparison requires identical SHA-256 hashes for float outputs. The archived before executable used the installed build from the fifth author trial. The after build added region reads and PCM16 previews. 24-bit WAV can have three or four storage bytes per sample, so Wave retains a sequential decode path there. The timing claim is specific to float32.

## Spectrum estimation and stereo support

Run `.tools/py/bin/python -B verification/numeric/spatial.py --wave target/release/wave`
with NumPy and SoundFile installed. The deterministic set covers 72 isolated
tones with random level, phase and carrier, including short, padded and
slightly overlapping windows from 44.1 to 192 kHz. It also compares 27
stereo signals against two independent real FFTs, with a per-bin test
for non-overlapping support. See [the measured errors](../../reports/spatial.json).
This checks a single sinusoid clear of the endpoints. Its accuracy does
not describe dense music, transients or separation of nearby tones.
