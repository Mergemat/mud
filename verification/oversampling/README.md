# Oversampling verification

Run from the Wave checkout with a built CLI, a C++17 compiler, NumPy and SciPy.

```sh
.tools/py/bin/python -B verification/oversampling/run.py --wave target/release/wave --json
.tools/py/bin/python -B verification/oversampling/run.py --reference-only --json
```

The first command renders 162 stereo float WAVs, exports three native kernels and runs their callbacks. The second checks the analytical references without Wave. Use absolute paths to the interpreter and script from another directory. A relative `--wave` path resolves against the current directory first, then against the checkout. Each run removes its private fixtures, audio and kernel cache under `.tools/oversampling`. The callback compiler defaults to `clang++` and honors `WAVE_CXX`.

With `--json`, stdout is a single report. Progress and compiler diagnostics go to stderr. Failure exits nonzero. Native reports include per-factor summaries and a row for every factor and sample rate. The two-element measurements are ordered left then right. In the native rows, latency, generated delay and echo times are host frames. Error fields are maximum absolute errors, in linear units unless suffixed with `_db` or `_rad`.

## Signals and interpretation

- The harness inserts `oversample 2;` or `oversample 4;` in copies of the two fixtures. The unmodified copies supply the 1× baseline. Tests use 44.1, 48 and 96 kHz.
- Each channel receives a different 0.6-peak sine at bin 3085 or 3307 of 16,384. These are 9038.086 and 9688.477 Hz at 48 kHz. Frequencies scale with the host rate. The FFT covers a whole period after discarding 1,024 guard samples at **each** end. No window or peak search is needed to find the carrier.
- Both nonlinearities are odd. Their third and higher harmonics fall above host Nyquist. The dBc figure is total remaining one-sided power divided by carrier power, expressed in decibels. It includes folded harmonics, resampling error and numerical noise. It characterizes these tones, drive and rates only. Oversampling can still fold harmonics above the **internal** Nyquist frequency.
- NumPy evaluates `tanh(8x)` independently on each internal sample grid and keeps the ideal host band. The test checks residual power within 0.5 dB, carrier amplitude within 0.0001 and the frequency bin of the strongest spur. A separate sine projection cross-checks energy normalization. The cubic has a known third harmonic at −9.5424 dBc before oversampling. Its measured residual must fall below −75 dBc at 2× and 4×.
- The centered impulse establishes latency, symmetry, DC and phase. The sampled passband must remain within 0.001 dB through 90% of host Nyquist. A separate test convolves random stereo and anti-phase material with the measured impulse. A 2300 Hz one-pole is checked against its analytical complex transfer function at the internal rate.
- Internal clocks, a 997 Hz phasor, a gain step and a retriggered 5 ms ramp check timing. Generated signals pass through the output filter only. A gain change on steady input therefore arrives after half of the reported round-trip latency. Ramp comparisons exclude filter support at the corners. Raw and compensated renders must agree after dropping the full latency, including seven stereo feedback echoes 10 ms apart.
- The exported C++ callback test runs all eight taps at three rates and three factors. It compares mono with a null right pointer, equal-channel stereo, zero-frame calls, block sizes 1, 17 and 512, reset and re-prepare. CLI tests additionally exercise single-sample files, channel swapping, isolation and partial final blocks.

## Observed release run

Values are the least favorable across both channels and all three rates. Positive reduction means less residual energy relative to the unmodified processor.

| Factor | Round trip / generated frames | Max passband error (dB) | Tanh residual (dBc) | Reduction (dB) | Cubic residual (dBc) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 1× | 0 / 0 | < 0.000001 | −9.678 | 0 | −9.542 |
| 2× | 64 / 32 | 0.000204 | −27.748 | 18.071 | −98.398 |
| 4× | 72 / 36 | 0.000208 | −55.735 | 46.057 | −98.954 |

The largest absolute ramp error was 7.95 × 10⁻⁸. The largest feedback-tail error was 1.50 × 10⁻⁸ FS. Re-run the command for measurements on the local compiler and machine.
