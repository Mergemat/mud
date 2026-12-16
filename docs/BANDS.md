# Comparing spectral balance

Use `spectral_change` in the [audio comparison](ANALYSIS.md) to separate a
change in level from a change in frequency balance. Supply aligned files of
equal length at the same sample rate. A is the reference and B is the result.
All signed changes are **B minus A**. The measurements use the original samples
even when `--match` writes a gain-adjusted copy.

```sh
./wave compare out/dry.wav out/wet.wav --json --full --fields spectral_change
./wave compare out/dry.wav out/wet.wav --json --fields spectral_change.largest_shift,spectral_change.lag
```

## Reading a result

If the whole clip gets 3 dB quieter and the bass gets 5 dB quieter, the bass
row gives `delta_db = -5` and `relative_db = -2`. A uniform gain changes the
raw levels and leaves the relative balance unchanged. Doubling the amplitude
of every sample produces about +6.02 dB of raw gain.

| Field in `spectral_change` | Meaning |
| --- | --- |
| `rms_delta_db` | Change in combined stereo RMS |
| `balance_delta_db` | Change in the ratio of power at or above 2 kHz to power below 2 kHz. Positive values indicate more treble relative to the lower range |
| `redistributed_fraction` | Half the sum of absolute differences in band power shares. Zero means equal distributions and one means disjoint distributions |
| `bin_redistributed_fraction` | Same calculation for individual FFT bins. A tone moving from 1 to 1.5 kHz can change this measure while staying in the same broad band |
| `largest_shift` | Band with the greatest absolute share change, its signed `delta_fraction`, `delta_db` and `relative_db`. Requires one full window and at least 0.01 change in share |
| `short_clip` | True when the clip is shorter than one analysis window. Expect limited frequency resolution |

For example, `delta_fraction = -0.025` means the band's share fell by 2.5
percentage points. A small change in power share can still be audible.
Neither distance measures perceived quality or identifies the processing
that caused a change.

## Bands and levels

Rows in `bands` use these `band` identifiers, in order. Use `low_hz` and
`high_hz` from each row to account for sample rate.

| Band | Frequency range |
| --- | --- |
| `sub` | DC–80 Hz |
| `bass` | 80–250 Hz |
| `low_mid` | 250–500 Hz |
| `mid` | 500 Hz–2 kHz |
| `upper_mid` | 2–6 kHz |
| `high` | 6–12 kHz |
| `air` | 12 kHz–Nyquist |

A bin on an internal boundary goes into the higher band. The final band
includes Nyquist. Empty ranges above Nyquist are omitted. Wave sums both
channels' powers, so anti-phase stereo retains its energy. A mono WAV is
duplicated into both channels.

Each row contains the RMS contributions `a_rms_dbfs` and `b_rms_dbfs` and
the power shares `a_fraction` and `b_fraction`. The shares for one active
file sum to one. `delta_db` is the difference in the raw RMS levels.
`relative_db` subtracts the overall `rms_delta_db` from that difference.

Exact zero amplitude has a `null` dB level. Ratios involving levels below
−120 dBFS RMS are withheld. Shares require an active file, and a band's
relative dB change requires at least one millionth of each file's power in
the band. The same thresholds apply to each side of the 2 kHz balance
calculation. Read `null` as unavailable. The thresholds reduce misleading
ratios from silence and spectral leakage.

## Timing evidence

`lag.samples` and `lag.ms` describe the strongest shared broadband feature.
Positive means B is later. `lag.correlation` is the signed peak, so a strong
negative match suggests reversed polarity. The search compares left to left
and right to right. A dry path can give a zero-sample match even when an
effect also produces delayed repeats. See [impulse response](ANALYSIS.md#magnitude-phase-delay-and-decay)
for wet echo timing. This diagnostic leaves alignment and null tests unchanged.

The search spans ±`lag.search_samples`, capped at 10 ms, one quarter of the
clip and one eighth of the FFT size. It uses a window-weighted cross-correlation
normalized by the full clips' energies. Longer lags lose some weight as window
overlap falls. `confidence` is the gap between the absolute peak and the
strongest competitor outside a local neighborhood of up to 0.25 ms. Its
range is 0 to 1. It is a peak separation score with no probability calibration.

Only `status = ok` returns timing and signed correlation. Other statuses are
`silent` for either input below the floor, `too_short` for clips under 4 ms,
`weak` for an absolute peak below 0.55, `ambiguous` for a gap below 0.12,
and `boundary` for a peak at the search limit. Periodic tones, multiple
echoes, channel swaps and changing offsets can make a single lag unreliable.

## Computation and checks

The FFT size ranges from 1024 to 16384 samples. At 48 kHz the transform
has 4096 bins spaced 11.71875 Hz apart and the window spans 3584 samples.
The last eighth of each FFT input is zero padding for the lag search.
`fft_size`, `bin_hz`, `window_frames` and `windows` give the actual settings.

The windows overlap by half. Their squared weights sum to one at every
sample, including the padded leading and trailing intervals. Consequently,
the sum of the bands' linear powers gives the original stereo mean square
even for a click in the last sample. The algorithm reuses FFT buffers
throughout the clip. Its additional storage stays bounded as duration grows.

Run the signed gain, filter, stereo, timing, silence and endpoint tests with

```sh
cargo test --lib lab::bands::tests
```
