# Reading a spectrum, a timeline and an impulse response

Start with `--json --full --fields summary`. This returns full precision for
only the report. Add `--channel right` to inspect the other channel. The
default channel is left. The [measurement guide](ANALYSIS.md) covers the
detailed arrays, loudness, stereo, distortion and gain matching.

```sh
./mud generate demo --rate 48000 --seconds 8 --out out/demo.wav
./mud spectrum out/demo.wav --fft 8192 --json --full --fields summary
./mud spectrogram out/demo.wav --fft 1024 --hop 256 --json --full --fields summary
./mud response examples/Filter.mud --rate 48000 --fft 8192 --json --full --fields summary
```

For the supplied demo these settings put about 34% of the left channel's
windowed power between 250 and 500 Hz. The strongest peak is around 350 Hz.
The largest change between adjacent short windows occurs near 3.85 s. To
inspect the event, listen to the surrounding audio and examine the shorter
clip with a different FFT size.

```sh
./mud listen out/demo.wav --offset 3.5 --seconds 0.8 --out out/event.wav
./mud spectrum out/event.wav --fft 4096 --json --full --fields summary.peaks,summary.band_power_pct
```

## Spectrum

For an unfloored narrow-bin comparison, use `mud spectrum wet.wav
--against dry.wav --hz 375,15000`. `points.delta_db` is wet minus dry.
It is null for bins below −120 dBFS in either signal. Both absolute
levels remain available. See [comparison bounds](DIFFERENCE.md#support-and-limits)
for gated estimates of complete cuts on aligned recordings.

| Key inside `summary` | Interpretation |
| --- | --- |
| `peaks` | Up to eight distinct local maxima, strongest first, with interpolated `hz` and peak-amplitude `dbfs` |
| `rms_dbfs` | Hann-weighted RMS corrected for window energy |
| `clip_rms_dbfs` | Unweighted RMS of the full channel, or RMS over both channels in stereo mode |
| `window_bias_db` | Hann RMS minus clip RMS, reported for an absolute difference of 3 dB or more |
| `centroid_hz` | Power-weighted mean frequency |
| `rolloff_95_hz` | Lowest FFT bin at which cumulative power reaches 95% |
| `flatness` | Geometric mean divided by arithmetic mean of bin powers. A flatter spectrum approaches 1 |
| `band_edges_hz`, `band_power_pct` | Consecutive frequency boundaries and each interval's percentage of total power |
| `silent` | Exactly zero energy in the measured windows |

The band boundaries are 0, 80, 250, 500, 2000, 6000 and 12000 Hz, ending at
Nyquist. Remove any boundary at or above Nyquist before appending Nyquist.
For example, at 8 kHz the final interval spans 2–4 kHz. Bins exactly on an
internal boundary belong to the higher interval. The last band includes
Nyquist. A window spreads tones across neighboring bins, so a tone near an
edge can contribute to both bands. A band narrower than the bin spacing
can contain no bins. Increase the actual window duration to resolve it.

MUD pools squared FFT magnitudes over the windows. It doubles the power
in interior bins to include negative frequencies and counts DC and Nyquist
once. For RMS it divides summed power by the FFT size, window count and
sum of squared window coefficients. For a steady sine at amplitude 0.5,
expect a peak near −6.02 dBFS and RMS near −9.03 dBFS. Changing levels,
overlap and window positions can make this RMS differ from `analyze` over
the unweighted samples. A single click near the leading or trailing edge
can be strongly attenuated by the Hann window. Check the automatic
spectrogram to locate it. For the transfer function of an impulse test,
use `response`. A flat magnitude has no distinct tonal peak and its
`peak_hz`, `peak_bin` and `peak_dbfs` are null.

`analyze` and `decay` use a separate energy-preserving transform for
whole-clip and repeat statistics. Complementary window weights make every
sample contribute its power once. Only a smooth boundary can join across
the first and final block. Discontinuous edges get separate transforms.
`spectrum` keeps the Hann calibration needed for tonal amplitude estimates.

### Interpreting the peak list

MUD looks for maxima before applying one-sided amplitude calibration. It
estimates a fractional bin from three samples of the Hann main lobe and
corrects for the level loss between bins. A short zero-padded window uses
a three-point log-amplitude fit with up to three bias corrections from
the Hann main-lobe model. Close to DC and Nyquist, where mirror lobes
overlap, read the peak as a grid estimate. `peak_hz` and `peak_dbfs`
use the same corrected maximum as the peak list. `peak_bin` identifies
its center bin. The highest raw bin and the strongest corrected peak
can differ. Use `--hz` to inspect the actual measured bins.

Peaks below −140 dBFS or more than 80 dB below the strongest peak are
excluded. Each accepted peak masks weaker candidates closer than two
unpadded bins. Farther away, a conservative Hann sidelobe envelope
suppresses likely leakage. For a separation `d` in unpadded bins, the
amplitude threshold relative to the stronger peak is
`2.5 / (π d (d² − 1))`. An unpadded bin spans `sample_rate / window_frames`
Hz. This heuristic can hide weak neighboring tones. It cannot identify
harmonics, aliases or distinct instruments by itself.

The list can be empty for a broadband click, a sub-floor signal, or a
window with fewer than four samples. On digital silence, `peaks` is
empty and levels, power percentages and spectral shape are `null`.

## Spectrogram

An automatic grid distributes centers evenly across the source, including
both edges. Row `i` has center `first_center_s + i × hop_seconds`. For
each row use the original Hann coefficients that fall inside the source.
Divide amplitudes by their coherent sum and power by the sum of their
squares. Outer rows are marked `partial`. Their shorter effective window
can spread a tone over more bins. The brightest event prefers full
active windows. Change detection compares adjacent full windows only.

Supplying `--hop N` requests the complete-window convention with the first
window starting at sample zero. A shorter clip gets one padded window.
For reproducible queries, keep `--hop` absent on both calls or give
the same step on both. At most 2,000,000 time-frequency cells are measured.
If the budget forces a hop wider than a window, the grid is sparse.
`unmeasured.frames` counts skipped samples, including any unused tail.
`unmeasured.peak_dbfs` and `peak_s` identify the loudest skipped sample.
An exactly silent set of measured windows can coexist with a loud gap.
The plot uses the entire source waveform and hatches unmeasured regions
when at least one display pixel falls wholly inside them.

`mud spectrogram take.wav --page 80,10,3,8` reads 3 windows × 8 bins
starting at zero-based row 80, bin 10. Use `--fields dbfs,selection`
to return the rectangle and its offsets. Frequency is
`(selection.bins.offset + column) × bin_hz`. Indexing `dbfs.0.0` gives
the top-left cell, including when `--plot` writes a full-recording map.
Page counts are clipped at the file edges. `selection.windows.next`
advances by rows returned under the byte budget. For a row too wide
to fit, reduce the width or add `--full`. A page holds up to 4096
cells. Use either a page or `--at` with `--hz` per call.

Plain point and page lookups seek directly to the required windows.
They also check any gaps and unused tail so a loud, missed event is
visible. A field selection such as `--fields points.dbfs` or
`--fields dbfs,selection` limits validation and decoding to the requested
windows. The reader may prefetch more audio, but an invalid value outside
the requested spans cannot change a local answer. Ask for `unmeasured`
to inspect gaps or `summary` to include the complete recording. Saving a
report or drawing a plot also checks the entire file. A page retains its
requested rectangle in a saved report. Omit `--page` to save the matrix.

With no point or page selection the default `--json` summary provides `summary.slice_s_hz_dbfs` as rows
of `[start_s, dominant_hz, rms_dbfs]`. This leaves room for the precise hop,
first window center, gaps and unmeasured tail. Query `--fields summary.slices`
for named fields and the full measurements, or select one column such as
`--fields summary.slices.dominant_hz`.

Each of up to eight `slices` pools consecutive rows of the original
spectrogram, dividing the row count as evenly as possible. The slice
contains `start_s`, `end_s`, `dominant_hz`, `rms_dbfs`, `centroid_hz`
and `band_power_pct`. Read its percentages against the shared
`summary.band_edges_hz`. Times span the first window's beginning through
the last window's exclusive end. Overlapping windows can make neighboring
slices overlap. Hops larger than a window leave samples unmeasured.
Check the top-level `unused_tail_frames` for samples after the last row.

| Event | What to inspect |
| --- | --- |
| `loudest` | Window center `time_s` and highest `rms_dbfs` |
| `brightest` | Window center `time_s` and highest `centroid_hz` among active windows |
| `largest_change` | Midpoint `time_s` between adjacent active windows with the largest change in spectral shape, plus its `distance` |
| `silent_windows`, `silent` | Count of zero-energy windows and whether all measured windows were silent |

Brightness and change use windows louder than 60 dB below the loudest
window. For each pair, divide each one-sided power spectrum by its own
total. The distance is half the sum of the absolute differences between
corresponding fractions. It ranges from 0 for identical power shares
to 1 for completely disjoint spectra. Multiplying a whole window by a
constant leaves its shares unchanged. A sudden level step *inside* a
window can still redistribute spectral energy.

Missing events are `null`. Changes of at most 0.000001 are ignored.
A silent gap interrupts the comparison. A change timestamp is an
estimate at the chosen hop and window duration. It does not locate the
exact sample where an event began.

## Response

`bookmarks` gives the nearest measured bins to DC, 20, 80, 250, 500,
1000, 2000, 4000, 8000, 12000, 16000, 20000 Hz and Nyquist. Only
distinct available bins appear. Each entry gives actual `hz`,
`magnitude_db`, wrapped `phase_deg` and `group_delay_samples`.
Divide delay by the sample rate to convert samples to seconds.

`maximum` and `minimum` cover the entire measured grid including DC and
Nyquist. Ties within 1e−10 dB favor the lower frequency. An exact zero
has `magnitude_db: null`. The `null_count` counts bins at or below −240 dB
relative to the maximum, where phase and group delay are undefined.
`nulls_hz` lists the first eight such bins. An off-grid notch may fall
between samples and leave no measured null. For a silent capture, both
extrema are `null` and the null count is zero.

`capture_ms` measures the duration of the supplied samples used for the FFT,
excluding padding. `onset_ms` uses the first sample exceeding −80 dB relative
to the peak of the **entire supplied impulse**. It can fall outside the
FFT when calling the library with a longer impulse. The CLI renders exactly
one FFT length.

| Warning code | Meaning |
| --- | --- |
| `silent_capture` | No energy in the FFT capture. Check routing and try a longer window |
| `input_truncated` | The input extends past the FFT. Check `discarded_energy_fraction` |
| `onset_outside_capture` | The measured onset occurs after the last included sample |
| `late_onset` | The measured onset occurs in the final quarter of the capture |
| `active_near_end` | The last above-threshold sample falls in the final 5% of a full FFT window |

For example, the first wet echo of Parallax arrives at 275 ms. At
48 kHz the shorter capture below ends at 170.67 ms and reports
`silent_capture`. The longer capture measures the onset.

```sh
./mud response examples/Parallax.mud --set mix=1 --set drift=0 --rate 48000 --fft 8192 --json --full --fields summary.onset_ms,summary.capture_ms,summary.warnings
./mud response examples/Parallax.mud --set mix=1 --set drift=0 --rate 48000 --fft 262144 --json --full --fields summary.onset_ms,summary.capture_ms,summary.warnings
```

An empty warning list cannot establish that a tail has finished. A
nonlinear or time-varying effect can respond differently to another
input amplitude or start phase. Repeat measurements across levels and
capture durations before interpreting an impulse as a fixed transfer
function.

## Harmonics of a known tone

Use a stationary tone at its exact frequency and omit the startup
transient. For an effect, render that tone first and measure the result.

```sh
./mud generate sine --rate 48000 --freq 997 --seconds 2 --amp 0.5 --out out/tone.wav
./mud harmonics out/tone.wav --freq 997 --json --full --fields fundamental_dbfs,thd_percent,thdn_percent,max_order,summary
```

- `odd_dbc` integrates the power of orders 3, 5, 7 and up relative to
  the fitted fundamental. `even_dbc` does the same for orders 2, 4,
  6 and up. Both use all measured in-band orders in their group.
  A missing group or an exact zero level yields `null`.
- `strongest` ranks up to six in-band partials above order 1. Each row
  gives `order`, `hz`, `dbc` relative to the fundamental, and
  `dbfs` for the fitted peak amplitude.
- `residual_dbfs` is the RMS level remaining after removing DC and
  the fitted fundamental. This includes harmonics as well as noise.
- `strongest_alias` gives the `order`, folded `hz` and `dbc` of the
  strongest resolved **candidate**, or `null`. Other signal components
  can produce the same frequency. Vary the stimulus frequency and
  sample rate to test whether the component follows the predicted fold.
  Both rankings omit components below −140 dBc. The full tables and
  integrated measures retain every fitted value.

| Warning code | Meaning |
| --- | --- |
| `weak_primary` | The fundamental peak falls below −100 dBFS or the residual RMS exceeds its RMS. Check the supplied test frequency and input level |
| `large_nonharmonic` | After removing DC and **all** fitted in-band harmonics, the remaining RMS exceeds 1% of the fundamental RMS. Folded candidates, modulation and unrelated material can all contribute |
| `unresolved_alias_orders` | A predicted fold lies too close to DC, Nyquist or another fitted component. Inspect the full `unresolved_alias_orders` list |
| `order_limited` | The 64-order ceiling or the half-bin Nyquist guard excluded an in-band harmonic |
| `no_inband_harmonics` | Only the fundamental could be measured in band. Inspect THD+N and try a lower frequency |

The nonharmonic warning uses the fitted sine and cosine coefficients
and their inner products. This accounts for partial cycles where the
fitted waves overlap in energy. The warning thresholds guide further
investigation. They do not establish audibility.

## Budgeting a spectral processor

A MUD `spectral N` effect does one forward FFT, bin processing and one
inverse FFT every `N/4` samples at default overlap. For live and bounce menus see [spectral quality](OVERSAMPLING.md#spectral-quality). The audio callback that reaches the end of
each hop does that work immediately. At `N = 8192` with a 16-frame host
buffer, only one callback in 128 starts an FFT. The 99th percentile can
miss *every* transform. Compare p99.9 and the time of callbacks containing
a hop with the available deadline (`block / rate` seconds). At 192 kHz and
16 frames, for example, the entire host has 83.3 µs. For a complex mask at
that buffer size, test `spread`, a smaller FFT or a larger host buffer.

### Scheduling one transform across short callbacks

Add `spread` after the FFT size. For example, `spectral 8192 spread { mask = 1; }` uses the same transform and produces the same signal after time alignment. It delays the output by another 256 samples. The total latency reported by the kernel, inspector and packaged hosts is 8448 samples. Normal `spectral 8192` retains its 8192 samples.

| FFT | Hop | Slice spacing | Added latency | Total latency |
|---:|---:|---:|---:|---:|
| 128 | 32 | 1 | 8 | 136 |
| 256 | 64 | 1 | 8 | 264 |
| 512 | 128 | 2 | 16 | 528 |
| 1024 | 256 | 4 | 32 | 1056 |
| 2048 | 512 | 8 | 64 | 2112 |
| 4096 | 1024 | 16 | 128 | 4224 |
| 8192 | 2048 | 32 | 256 | 8448 |

All times in the table are sample frames. At the end of an input hop the kernel computes the forward transform and freezes the channel layout, parameter values, control expressions and tempo. Even nested functions see that clock. Then seven successive ranges compute disjoint bins against the immutable input. The inverse transform writes to the overlap ring at its new cursor. The output shifts by eight spacings. A reset discards any pending work. Every step executes on the caller's audio thread with preallocated storage. Scheduling follows the sample index even when a buffer boundary falls inside a slice interval.

Larger blocks may contain several slices or the entire hop. The extra latency can be a bad trade for monitoring at lower rates. Measure the actual sample rate, buffer size and processor. Even the best scheduling cannot make an arbitrarily expensive expression meet every deadline.

From the checkout, benchmark the generated stereo C++ directly. Add
`--baseline /path/to/old/mud` to compare two compiler versions or
`--json` to include every repetition.

```sh
python3 verification/spectral/bench.py --mud target/release/mud
python3 verification/spectral/bench.py --spread --rates 192000 --blocks 16 32 64 --automate
python3 verification/spectral/spread.py --mud target/release/mud --json
```

The fixtures are Lumen at its normal size of 2048, an 8192-point
passthrough (`Identity`) and the same Lumen processor with its FFT raised
to 8192 (`Stress`). Each run warms up with at least two seconds of seeded
stereo noise. Paired runs first require identical output bytes for the
common warmup interval (aligned when comparing schedules) and alternate measurement order on each repetition. Every timed
run checks finite output and zero DSP faults. The driver times the kernel
call only. It excludes host overhead, input generation and checking.
`--automate` alternates defaults with a quarter-step toward each control's
maximum every block.

Mean, p99 and p99.9 cover all callbacks. `hop_p99_us` considers only
callbacks containing at least one hop or scheduled slice. The table gives medians across
repetitions, except for the worst single `max_us` and total `misses` at or
above the deadline. This is a wall-clock test on an ordinary shell process.
Scheduling delays count. Repeat on a quiet machine before interpreting
misses as a processor limit.

The [paired run](../reports/fft.json) uses 65,536 callbacks in each of six repetitions per case. It compares
the original single-stage implementation with commit `bdee000`. For Lumen at
192 kHz, 32 frames, p99.9 fell from 64.23 to 42.31 µs. Two callbacks still
exceeded 166.67 µs. At 8192 points the stress run dropped from 6144 misses
to 95. These are measurements of that compiler pair on Apple Silicon.
A desktop scheduler can pause a thread independently of the DSP cost.

The generated FFT uses separate contiguous real and imaginary arrays,
paired radix-2 stages and precomputed roots for each stage. The cost is
larger generated code and about one extra byte of prepared scratch per
FFT point. All storage is prepared before processing. Ordinary processing retains `N` samples of latency.

### What changed in the measured kernels

[Before and after the FFT and coefficient optimizations](../reports/fft-release.json) uses the same 65,536 × 6 test. To compare the original compiler and example with the current pair, pass both `--baseline PATH/TO/OLD/WAVE` and `--baseline-examples PATH/TO/OLD/examples` from `407144e`. At 192 kHz / 32, p99.9 for Lumen fell from 63.42 to 36.42 µs. The 8192-point stress case fell from 218.42 to 116.96 µs. At 16 frames it still exceeded the 83.33 µs budget on each of 3,072 FFT hops. Reducing average cost left this specific problem unsolved.

[Fixed controls](../reports/fft-spread.json) and [moving controls](../reports/fft-moving.json) compare the two schedules within a single build on an M5 Pro. The stress mask at 192 kHz and 16 frames gave these paired numbers over 393,216 timed callbacks per mode.

| Controls | p99.9 ordinary → spread | Mean ordinary → spread | Late callbacks ordinary → spread |
|---|---:|---:|---:|
| Fixed | 194.33 → 30.90 µs | 1.248 → 1.266 µs | 3,072 → 0 |
| Moving every block | 141.56 → 23.21 µs | 1.145 → 1.168 µs | 3,072 → 0 |

Each pair alternates run order, checks exact aligned audio first and includes scheduling time. Wall-clock results moved with system load between these runs and the earlier compiler comparison. Use only within-pair differences. Other rows did have outliers, including twelve late callbacks with the 64-frame spread stress case. The extra 256 frames of latency are 1.33 ms at 192 kHz. Small transforms and normal block sizes rarely need this option.

[Signal and allocation checks](../reports/fft-parity.json) compare the two schedules at all seven sizes. The tests include a separate analytical window-sum oracle, automation and tempo changes passed through nested helpers, reset at slice boundaries and arbitrary buffer boundaries. The C++ allocation counter covers `new` and `delete` during processing.

## Verification

```sh
cargo test --locked --lib lab::spectral::report_tests
cargo test --locked --lib lab::tones::report_tests
cargo test --locked --release --lib lab::tests::release_benchmarks -- --exact --ignored --nocapture
```

The first command includes a small direct DFT and a time-domain RMS
reference, isolated tones, silence, window gaps, a comb filter, delayed
arrivals and bounded output tests. The second checks partial rankings,
folds and residual energy. The third measures analysis time
including construction of the detailed results and summaries. The reports
reuse the existing FFTs. The spectrogram keeps a pooled spectrum, the
previous row's power fractions and three numbers per row in addition to
the original detailed array.
## Cost of a lookup

These measurements include starting the release CLI and reading a file
from the macOS file cache on an M5 Pro. The [short recording](../reports/pages-seek.json)
is a 24 s stereo demo at 48 kHz. Nine trials per command gave these medians.

| Returned data | Stdout | Wall ms | Peak MiB |
| --- | ---: | ---: | ---: |
| Full `dbfs` matrix | 33,929,209 B | 69.98 | 86.44 |
| `--page 80,10,3,8` | 915 B | 2.97 | 4.83 |
| Same page with `--fields dbfs,selection` | 615 B | 2.90 | 4.83 |
| `--fields dbfs.80.10,dbfs.82.17` | 75 B | 2.85 | 4.80 |
| `--at 0.5 --hz 1500` | 509 B | 2.75 | 4.81 |
| `--fields frames,bins,summary.loudest` | 132 B | 17.41 | 4.95 |

All commands above use `--json`. The matrix uses `--full --fields dbfs`.
[Previous reader](../reports/pages-cost.json) and [paired WAV measurements](../reports/io.json)
include CPU time and input hashes. The 24 s page with selected fields
previously took 16.71 ms. The independent WAV change also reduced median
peak/RMS/correlation time from 17.03 to 8.65 ms. All nine paired CLI
cases matched byte for byte, including the two rendered WAVs.

The [500 s test](../reports/ranges.json) uses a 24,000,000-frame PCM16
stereo file at 48 kHz with a full-scale sample between measured windows.
It alternates builds across five paired trials. The reference is `1cb2eaa`.

| Query | Previous ms | Current ms | Previous MiB | Current MiB |
| --- | ---: | ---: | ---: | ---: |
| 3 × 4 selected cells | 248.20 | 3.51 | 187.81 | 4.84 |
| Three points | 248.09 | 3.42 | 187.75 | 4.77 |
| 3 × 4 page with gap peaks | 245.14 | 68.01 | 187.81 | 4.83 |
| Loudest window and gap peaks | 264.44 | 101.89 | 187.95 | 4.95 |
| Entire tail after a single window | 248.00 | 54.85 | 187.69 | 5.34 |

The two executables produced identical results. A direct DFT on the
integer samples agreed with the measured cells within 1.3 × 10⁻¹³ dB.
The default page caught the skipped peak. Most of this recording falls
between windows, so checking the gaps still reads most of the file.

```sh
python3 verification/context/cost.py --mud target/release/mud
python3 verification/context/ranges.py --mud target/release/mud
# Optional paired comparisons with a release executable from 1cb2eaa
python3 verification/context/cost.py --levels-against /path/to/old-mud
python3 verification/context/ranges.py --before /path/to/old-mud
```
