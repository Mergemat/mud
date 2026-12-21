# Spectral processor regressions

Build MUD once with `cargo build --release`. With Python 3, NumPy and SciPy
installed, run the suite from the repository root.

```sh
.tools/py/bin/python verification/spectral/run.py --mud target/release/mud
.tools/py/bin/python verification/spectral/run.py --json
```

The default executable is relative to the repository, so absolute paths to the
interpreter and script work from any directory. An explicit relative `--mud`
path is checked in the current directory first, then in the repository.

Each run performs **18 tests, 48 renders and 72 numerical comparisons** across
44,100, 48,000 and 96,000 Hz. The harness calls the CLI, decodes the actual
stereo float32 WAV files and checks frame counts, latency, rate, block size,
alignment, finite samples and zero reported faults. It gives each run a fresh
temporary directory under this folder for audio and the compiled kernel cache.
The directory is removed on exit. The MUD executable needs its usual C++
compiler to render.

Test results go to stderr. `--json` writes one object to stdout with `ok`,
`rates`, `tests`, `failures`, `errors`, `comparisons` and `checks`. Each check
reports the maximum absolute error, RMS error, tolerance, unit and count.
Small measurements include the actual and expected values. A failed run exits
nonzero and gives the location of the largest discrepancy.

## What the tests measure

- **Gain and latency.** A 64-point real mask scales by 0.625. An 8192-point
  complex identity passes both channels. The probe includes unrelated stereo
  noise, anti-phase audio, DC, Nyquist, a silent channel, and impulses at both
  file edges and around a hop. A separate 13-sample clip ends before the first
  hop. Raw output must equal the expected samples delayed by half
  of the active window. At 96 kHz the window and hop double. After dropping the latency, blocks of 511
  samples must agree exactly with `--align` using single-sample blocks.
- **Per-bin gains.** A 1024-point mask changes sign at 3.8 kHz and handles DC
  and Nyquist separately. The reference uses independent SciPy real FFTs for
  the two channels, a cosine-weighted sine-power window, quarter-window hops
  and explicit per-sample overlap normalization. It pads the signal with zeros
  on both ends. For steady DC and Nyquist a second, analytical check uses the
  projection onto cosine modes at each synthesis phase.
- **Complex bins.** A 512-point processor rotates phase, applies nonlinear
  magnitude weighting, mixes opposite-channel bins and reads all six
  fractional bin functions at offsets −1.25 and +2.5. The reference uses
  fixed interpolation weights on the original spectra and clamps indices
  at each edge. One-sided peak scaling is `2 / sum(window)` at interior bins
  and half that at DC and Nyquist. Real inverse FFTs discard imaginary
  components at the endpoints.
- **State.** Storing each channel's real and imaginary components in per-bin
  state for a single frame adds exactly one hop to the active transform.
  The test includes the final delayed sample and compares different block partitions.
- **Automation.** Step changes land immediately before and on hop boundaries.
  A 4 ms linear ramp is interrupted, then another starts four samples before
  the file ends. The time-domain reference samples both controls on each
  frame's last sample and convolves those gains with the normalized window product. Blocks
  of 1 and 997 samples must produce identical samples.
- **BandCut.** A half-second, integer-cycle projection measures the settled
  complex gain at 440 Hz, 3.2 kHz and 12 kHz simultaneously. The right focus
  tone is about 63 dB quieter and in quadrature. Both channels should lose
  about 9 dB at 3.2 kHz and preserve the other tones. Removing the loud left
  tone should let the quiet right tone through. Retuning to 12 kHz must move
  the reduction there. Setting `mix=0` must reconstruct the entire input.
  These are measurements of a particular stimulus and detector state.

## Absolute error bounds

| Measurement | Limit |
| --- | ---: |
| Time-domain samples and anti-phase sum | 8 × 10⁻⁷ FS |
| Nonlinear complex resynthesis | 1 × 10⁻⁶ FS |
| Reference endpoint check in float64 | 2 × 10⁻¹⁴ FS |
| Block partition differences | 0 |
| BandCut focus gain relative to −9 dB | 0.1 dB |
| BandCut retained tones relative to unity | 0.01 dB |
| BandCut settled phase change | 0.05° |
| BandCut quiet tone relative to unity | 0.3 dB |

FS is full-scale sample amplitude. The sample tolerances allow float32 FFT and
overlap rounding. BandCut's gain varies slightly with the location of the tone
between FFT bins. The quiet-tone check allows a small response from the soft gate.
