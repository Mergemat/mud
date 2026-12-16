# Measuring a Wave effect

All lab measurements run offline. Start with a known stimulus, preserve the dry
audio and save the settings. Use the same sample rate and duration for comparisons.
Read `null` as unavailable, including an exact zero amplitude converted to dB.
Use `--json --full` for exact numbers and all bins. Choose `--save out/data.json` for
large arrays or `--fields` to select values before the CLI shortens its output.

Automation times, duration, audio excerpts and test windows use one rule.
The nearest frame wins, and exactly halfway rounds toward the later frame.
At 44.1 kHz a 175 ms boundary selects frame 7718, so an interval ending there
includes frame 7717. The CLI and JSON test suites preserve the same binary64
time, even on either side of a tie.

## WAV inputs

Use little-endian RIFF/WAVE, mono or stereo, 8–192 kHz. Wave accepts
8/16/24/32-bit integer PCM and 32/64-bit IEEE float. It converts to
32-bit float internally and duplicates mono. Integer PCM with fewer valid
bits than storage bits follows the Microsoft
[WAVEFORMATEXTENSIBLE convention](https://learn.microsoft.com/en-us/windows-hardware/drivers/ddi/ksmedia/ns-ksmedia-waveformatextensible).
Valid bits occupy the high end of the sample. An excerpt from 24-bit
audio in a 32-bit container therefore advances four bytes per channel.
Float input retains headroom, with non-finite or out-of-range samples
rejected during decoding.

## A listening and measurement pass

Run these commands from the repository root.

```sh
./wave generate demo --rate 48000 --seconds 8 --out out/dry.wav
./wave render examples/Parallax.wave --input out/dry.wav --out out/wet.wav
./wave analyze out/wet.wav --at 0.25,1.2 --plot levels.png
./wave compare out/dry.wav out/wet.wav --match out/matched.wav --difference out/delta.wav
./wave listen out/matched.wav --offset 2 --seconds 3 --out out/clip.wav
./wave render examples/Parallax.wave --input out/dry.wav --tap echo --out out/echo.wav
./wave spectrogram out/echo.wav --fft 1024 --hop 256 --save out/echo.json
```

`compare` requires equal lengths, channels and rates after mono expansion.
`match_gain` multiplies B to approximate A's loudness. Wave uses the difference
in integrated LUFS, falls back to RMS for short or gated clips and leaves the
gain undefined for complete silence. The match can exceed full scale. Inspect
it before listening. `difference` writes B minus A before matching. No time shift,
alignment search, polarity correction or limiter is applied.

`difference_rms`, `difference_peak` and `difference_dbfs` describe that raw null
test. `matched_difference_rms` and `matched_difference_dbfs` use the gain-adjusted B.
A null test cancels exactly identical signals. It is sensitive to a one-sample
offset, and its residual level alone says little about subjective quality.

## Time, level and stereo

PNG and SVG level histories use one absolute linear scale across both
channels. The level grid covers all finite RMS, peak and momentary values,
including above-zero float audio and quiet tails. Silent intervals leave a
gap where dB is undefined. A spectrogram uses the darkest palette entry
for exact zero even if the entire labeled range lies below −160 dBFS.
Its overview scales to the actual sample peak, printed next to the waveform.
The [rendered meter tests](../tests/meters.rs) check colors and level
distances against reference signals.

`analyze` measures both channels, using a float64 accumulator for signal statistics.
A mono file is duplicated by Wave's WAV reader, so it is metered as dual mono.
A unit-peak sine has approximately −3.0103 dBFS RMS.

| Result | Meaning |
| --- | --- |
| `frames`, `sample_rate`, `seconds` | Frames per channel, Hz and duration |
| `peak`, `peak_dbfs`, `peak_frame` | Largest absolute sample on either channel and its earliest zero-based frame |
| `rms`, `rms_dbfs`, `crest_db` | Square root of stereo mean square and the peak-to-RMS ratio in dB |
| `dc`, `dc_channels` | Signed mean across samples and per-channel means in L/R order |
| `peak_channels`, `rms_channels`, `true_peak_channels` | Linear amplitudes in L/R order |
| `clipped_samples`, `over_samples` | Counts at or above full scale and strictly above it, counting each channel separately. Float WAV can store both |
| `non_finite` | NaN/Inf samples muted for the Rust measurement API. The CLI rejects such input when reading WAV |
| `max_step` | Largest absolute difference between consecutive samples of one channel. A high value can be intentional |
| `mid_rms`, `side_rms` | RMS of (L+R)/2 and (L−R)/2 |
| `width` | Side RMS divided by combined mid/side RMS, ranging from 0 for identical to 1 for opposite channels |
| `correlation` | Pearson correlation between L and R, undefined for constant channels. On `compare` the same key is the normalized dot product between the two complete clips |
| `centroid_hz` | Power-weighted frequency across both channels and the full clip, using up to 4096 samples per window. Opposite polarity retains its energy |
| `rolloff_95_hz` | First bin where cumulative power reaches 95% of total stereo power |
| `flatness` | Geometric mean divided by arithmetic mean of time-averaged one-sided powers. A steady tone approaches 0 and a flat spectrum approaches 1 |
| `band_power_fractions` | Power shares below 80 Hz, 80–250 Hz, 250–2000 Hz, 2–6 kHz and 6 kHz through Nyquist. Bins at edges go into the higher band. Read the four boundaries in `band_edges_hz` |

`lufs` is gated integrated programme loudness. `momentary_lufs` and
`short_term_lufs` are the final complete 400 ms and 3 s windows. `lra_lu`
becomes available at 3 s and needs a longer programme to be informative.
The [ebur128 meter](https://docs.rs/ebur128/0.1.11/ebur128/struct.EbuR128.html)
implements [EBU R 128](https://tech.ebu.ch/docs/r/r128.pdf). The 100 ms step
is rounded to the nearest frame. Silence or material below the integrated gate
can return `null` for LUFS even when the samples have a measurable RMS.
K weighting is continuous. An entirely zero momentary or short-term window
can still contain filter decay at its leading edge. Wave treats residuals
below −144 LUFS as `null` only when every input sample in that window is
zero. A real signal below that threshold retains its measured level.

The level history uses 84 or 126 dB of vertical range, relative to the
highest measured trace. Below-scale values leave gaps and the plot names
this condition. Use `--at` or `--fields history.rows` to read exact values.

`true_peak_dbtp` measures the largest estimated intersample or sample peak.
The meter uses 4× interpolation below 96 kHz and 2× below 192 kHz. At 192 kHz
and higher it uses sample peaks. Wave drains 24 frames of filter history after
reading the loudness results. Different interpolation filters can disagree,
especially near Nyquist.

Default `analyze --json` includes aggregate levels, timing and
warnings. Use `--fields peak_channels,rms_channels,true_peak_channels`
for the individual channels. With `--at` the summary prioritizes the
exact measured intervals. Select whole-file metrics and local columns
together with `--fields lufs,points.momentary_lufs`. Full precision
and every raw measurement remain available via `--save report.json`.

### Inspect a moment

Run `wave analyze wet.wav --at 0.24,1.6 --plot levels.png` to read the same
intervals as the figure. Each value in `points` gives the start (inclusive),
end (exclusive), sample peaks for L and R, stereo RMS and the local stereo
relationship. Width is the square root of side energy divided by total
mid plus side energy. Correlation removes each channel’s DC mean. A flat
channel makes it undefined. `mono_null` distinguishes complete cancellation
from silence. Sample peaks at or above 0 dBFS are marked in orange.
The two waveform lanes keep the minimum and maximum sample per column.

Each interval normally spans 50 ms. Long inputs use a larger step to stay
within 4096 contiguous intervals. The last one may be shorter. `momentary_lufs`
is a continuous K-weighted 400 ms window ending at the interval boundary.
There is no estimate before the first full window. `history.loudest_momentary`
gives the maximum on that grid. `--save report.json` includes all `history.rows`.
For example `--fields points.1.correlation,history.loudest_momentary` returns
only the requested numbers. Select up to 64 instants, in seconds, inside the file.

## Spectrum and distortion

```sh
./wave generate sine --freq 997 --seconds 2 --amp 0.5 --out out/tone.wav
./wave spectrum out/tone.wav --channel left --fft 8192 --hz 997
./wave harmonics out/tone.wav --freq 997
```

Spectrum, spectrogram, response and harmonics default to the left channel.
Use `--channel right` to inspect the other. Use `--channel stereo` for channel power averaging in `spectrum` and `spectrogram`. FFT sizes must be powers of two
from 16 through 262144. The frequency grid includes both 0 Hz and Nyquist.
Bin spacing is sample rate divided by FFT size. `--hz` returns the nearest
bin with both requested and measured frequencies. With several frequencies
`spectrum` and `response` return ordered `points`. Add `--against dry.wav` to
a spectrum to see the difference between mean spectra at each point.

```sh
./wave spectrum out/wet.wav --against out/dry.wav --hz 1000,6000,16000
./wave spectrogram out/wet.wav --at 0.25,0.5 --hz 3000,16000 --plot time.png
./wave response examples/Filter.wave --hz 80,1000,5000 --fields points.1.phase_deg
```

`spectrogram` returns the cross product of times and frequencies in request
order, time first. Up to 64 pairs fit in one request. `points.0.time_s`,
`hz` and `dbfs` belong to the nearest **measured** window center and bin.
Exactly halfway between centers, the later row wins. Compact JSON keeps
requested coordinates and interval starts and ends at their original
precision, including the time columns of comparison tables. To retrieve
full precision for measured levels use `--fields`, `--save` or `--full`.
`start_s` and `end_s` bound that window. When `covered` is false, the requested
time falls in a gap or after the last complete window. Use `--full --fields points` or
`--save result.json` for the whole list if the output budget is too small.
For calibrated test tones use `probe` to evaluate an exact frequency.

- **Spectrum.** `dbfs` contains one-sided RMS averages of per-window peak
  amplitudes over the entire file. The Hann window is centered at half samples.
  Normalize by its sum and double interior bins. Windows overlap by half, with
  a final window aligned to the end. Short recordings are windowed over their
  actual length then zero-padded. Zero-padding adds grid points without adding
  resolving power. `peak_hz` and `peak_dbfs` interpolate the largest interior
  Hann lobe for full windows. Estimate isolated tones away from the DC and
  Nyquist boundaries. Noise levels depend on bin width.
- **Spectrogram.** `dbfs[frame][bin]` uses the same amplitude calibration.
  Read row centers as `first_center_s + i × hop_seconds`. The automatic
  grid centers windows near both ends, using only available coefficients.
  `partial` identifies a shorter outer measurement. An explicit `--hop`
  requests complete windows starting at zero. The automatic hop starts at
  one quarter of the window width and grows to stay below two million cells.
  See [grid and edge conventions](SPECTRAL.md#spectrogram) for gaps and tails.
- **Harmonics.** Use a stable sine at the exact supplied frequency. Include at
  least three cycles and eight samples, and trim the startup transient. Wave
  fits DC and the sine/cosine coefficients of up to 64 in-band partials together
  at their exact frequencies. It omits components within half a bin of Nyquist.
  An absent or unresolved fitted fundamental is an error. The first row of
  `harmonics` is the fundamental. `dbc` is the level relative to that carrier.
  The `order_limited` flag identifies omitted in-band orders.
- **Distortion.** `thd` is the root sum square of fitted higher harmonics
  divided by the fitted fundamental amplitude. `thdn` uses the full unweighted
  residual RMS after subtracting the fitted DC and fundamental, divided by the
  fundamental RMS. Both have `_percent` and `_db` variants. THD can read zero
  if no higher harmonic fits below Nyquist. Check `max_order` and THD+N.
- **Possible aliases.** `alias_candidates` identifies foldback frequencies for
  orders through 16 above Nyquist. The fit excludes frequencies near existing
  tones or DC (two bins) and Nyquist (one bin). These orders appear in
  `unresolved_alias_orders`. `alias_candidate_dbc` combines the resolved
  candidates' levels. Other tones can occupy these frequencies. Vary the
  fundamental and sample rate to see whether the suspicious components track
  the predicted folds.

## Magnitude, phase, delay and decay

```sh
./wave response examples/Filter.wave --rate 48000 --fft 8192 --hz 1000
./wave response examples/Trim.wave --set trim=-6 --hz 1000
./wave response examples/Parallax.wave --set mix=1 --set drift=0 --fft 262144 --hz 1000
```

`response` drives both channels together and divides by the input impulse
amplitude. A processor with channel crossfeed can cancel or reinforce this
stimulus. A nonlinear effect's result can change with `--amp`. A modulated
effect's result depends on start phase. Only a linear, time-invariant system
has a single fixed transfer function.

The FFT of the impulse response uses a rectangular window. `magnitude_db`
gives 20 log10 of magnitude. `phase_deg` wraps around ±180°. Wave computes
[group delay](https://docs.scipy.org/doc/scipy/reference/generated/scipy.signal.group_delay.html)
directly in samples as Re(FFT[n h[n]] / FFT[h[n]]). This handles long delays
without phase unwrapping. Bins at or below −240 dB relative to the largest
response have undefined phase and group delay.

The CLI captures exactly `fft_size / sample_rate` seconds. For example, 8192
samples at 48 kHz capture about 171 ms. That would miss the first wet echo of
a 275 ms delay. The Rust library can accept longer impulses. Its `truncated`
and `discarded_energy_fraction` refer only to input samples beyond the FFT,
so a false flag cannot establish that a physical tail has finished decaying.

`time` covers the complete supplied impulse. `onset_samples`, `onset_ms` and
`last_active_frame` use a −80 dB threshold relative to the largest sample.
`peak_frame` is the earliest maximum. `energy_centroid_samples` is the
energy-weighted average arrival time. These timing measurements include any
dry path. To measure a delay line, isolate the wet signal.

`t20_seconds` and `t30_seconds` are broadband estimates of a 60 dB decay
from reverse-integrated squared samples. Wave fits −5 to −25 dB and −5 to
−35 dB respectively, requiring 16 samples, at least 95% of the fit span and
R² of at least 0.98. See the [decay calculation](https://phonometry.dev/reference/api/rooms/acoustics/)
for the underlying regression convention. Noise, truncation and sparse
echoes can bias a fitted line. Wave applies no room correction, noise-floor
compensation or octave filtering. Missing values indicate insufficient
evidence for a decay estimate.

## Replaying the built-in stress tests

At 44.1, 48, 96 and 192 kHz, `wave test FILE` compares reset renders
against a reference at five block lengths. Four deterministic automation
runs per rate drive parameters to combinations of their limits using the
same noise in L and R. If an effect reads the other channel, the suite
also runs those 16 conditions with independent noise, including opposite
bins reached through spectral helpers. This gives 36 or 52 built-in checks
before counting author tests. Stereo layout matters. A processor driven
by `input - other` gets an all-zero stimulus with identical channels.

```sh
wave test examples/Sideways.wave --fields checks,stress.case,stress.layout
wave test examples/Sideways.wave --replay 48000/31/stereo --out side.wav
wave analyze side.wav --fields peak_dbfs,correlation
```

`RATE/BLOCK` preserves the original dual-mono stimulus. Appending `/stereo`
selects independent channels even for a channel-local effect. The full
`stress` object gives both the generator (`noise` or `stereo-noise`) and
its settings, frame count, automation and highest peak location. The
peak is over the automated runs. It is neither a bound on arbitrary input
nor a failure by itself. A non-finite recovery fails the test with its
replay key.

## Run one authored check

```sh
wave test examples/Lumen.wave --case "Keep air above the target" --out air.wav
wave spectrum air.wav --hz 16000 --fields points.hz,points.dbfs
```

The name must identify one case in the sibling `.test.json` or an explicit
`--suite FILE`. This skips the built-in grid. The output includes the
test's tap selection, automation and alignment. Wave writes it only on
success. Run the complete suite again before packaging.

The [case benchmark](../reports/cases.json) alternates release builds
with a warm native cache. Five trials for each command include process
startup. The old build comes from `3f94b08`. The same 12 author checks
passed with identical measurements, both alone and in the suite.
The new version requests the union of measurements used by each case.
For example, a peak assertion can skip the loudness filters and FFT.

| Suite | Checks | Previous ms | Current ms | Median single authored case ms |
| --- | ---: | ---: | ---: | ---: |
| Trim with four 8 s tones | 40 | 74.07 | 17.45 | 6.14 |
| Parallax | 39 | 88.04 | 78.75 | 4.82 |
| Lumen | 57 | 178.01 | 153.94 | 7.11 |

Reproduce with `python3 verification/context/cases.py --wave target/release/wave`.
Add `--before PATH` for the paired timing and byte comparisons.

## Verification and performance

```sh
cargo test --locked --lib lab::
cargo test --release --locked --lib lab::tests::release_benchmarks -- --exact --ignored --nocapture
```

The second command runs the opt-in lab benchmark on the local machine. It
prints one JSON object with nanosecond statistics. Timers include planning,
allocation and result construction. They exclude WAV decoding, startup, JSON
text serialization and cleanup. These are offline timings, separate from the
audio callback budget reported by `wave bench`.

An Apple M5 Pro running macOS 27.2.1, Rust 1.100.0 and the release profile
produced these results with three warmups and 31 measured iterations. The
source contains 997 Hz and 67 Hz tones at 48 kHz. The response test uses a
separate two-tap impulse.

| Measurement | Input | Median | 95th percentile |
| --- | --- | ---: | ---: |
| Stereo analysis | 480000 frames | 16.750 ms | 18.180 ms |
| Spectrum, 4096-point FFT | 480000 samples | 2.880 ms | 3.656 ms |
| Harmonics, 997 Hz | 480000 samples | 10.059 ms | 10.217 ms |
| Harmonics, 67 Hz | 480000 samples | 25.190 ms | 28.091 ms |
| Impulse response | 16384 samples | 0.436 ms | 0.560 ms |

The [numerical verification suite](../verification/numeric/README.md) uses
separate Python, NumPy and SciPy references. On stepped 70 Hz / 5 kHz signals
at 44.1, 48 and 96 kHz, integrated loudness differed by at most 0.023 LU.
On the tapered quarter-rate intersample test the maximum true-peak difference
was 0.034 dB. These figures apply to the specified fixtures. They do not
certify a broadcast meter or constrain arbitrary signals.

## Which frequencies cancel in mono?

```sh
wave spectrum wet.wav --channel stereo --fft 8192 --hz 80,440,6000
wave spectrum wet.wav --channel stereo --against dry.wav --plot spatial.png
wave spectrum wet.wav --channel stereo --fields stereo.worst_fold
wave spectrogram wet.wav --channel stereo --at 0.5 --hz 17000
```

`wave audition` uses stereo power for both frequency plots. A right-only event and a pair of opposite-polarity tones remain visible. The waveform above the heatmap spans the minimum and maximum of either channel. The same bins underlie the CLI, charts and MCP pages.

For each window, let L and R be the complex coefficients at the same frequency. Average channel power is (abs(L)² + abs(R)²)/2. Each bin's hold uses the largest such power over windows. The interval, FFT, level calibration, DC and Nyquist conventions follow the single-channel measurement.

`spectrum --channel stereo` also reports the following values.

| Field | Definition |
| --- | --- |
| `left_dbfs`, `right_dbfs` | Levels of L and R separately |
| `mid_dbfs`, `side_dbfs` | Levels of M = (L + R)/2 and S = (L − R)/2 |
| `rl_phase_deg` | Argument of the summed cross-spectrum Σ conj(L) R in degrees. A lagging right channel has negative phase until the wrap. At cancellation, ±180° describe the same direction. |
| `coherence` | Magnitude squared of the summed cross-spectrum divided by (Σ abs(L)²)(Σ abs(R)²). 0 through 1. At least two non-overlapping FFT windows must each contain a signal at this bin in both channels. Overlapping windows are dependent, so short estimates can be biased high. |
| `mono_loss_db` | 10 log10(Σ (abs(M)² + abs(S)²) / Σ abs(M)²). Identical channels lose 0 dB. A single active channel loses 3.0103 dB. |
| `mono_null` | True for an active stereo bin whose mono power fraction is at or below 10⁻²⁴. Loss is then undefined. |
| `stereo.worst_fold` | Only bins at or above the larger of −120 dBFS or 60 dB below the main peak qualify. Complete mono nulls take priority. Otherwise, bins within 0.01 dB of the greatest qualifying loss tie. In either case Wave prefers the main peak bin if eligible, then the loudest remaining bin. The result gives that bin’s center frequency and measured loss. The same level gate controls visibility on the lower three plots. |

Phase and coherence require both pooled channel levels to reach −144 dBFS. Coherence additionally tests the same threshold in each channel per qualifying window. The calculation still pools all the windows. `stereo.coherence_available` means at least one bin qualified. Appending silence to a single observation cannot establish coherence. A zero or negligible cross-spectrum has no meaningful phase. Magnitude-squared coherence measures consistency over windows. A polarity inversion can be perfectly coherent. Stereo power below −144 dBFS has no reported fold loss. Undefined numbers are JSON null. Read `mono_null` to distinguish cancellation from silence. At several frequencies the values are under `points`. A single `--hz` selects scalars. Remove `--hz` and use `--save all.json` to keep all the bins.

Plots scale the mono-loss axis to 3, 6, 12 or 24 dB and name the largest loss even beyond the drawn range. The phase panel uses unconnected dots to avoid lines across wraps. Dots fade when coherence is low. An overlaid reference appears in the top graph. The lower graphs measure the first file only.

## Selected intervals

```sh
./wave probe examples/Lumen.wave --hz 5100 --rate 44100,48000,192000 --window 0.003..0.015,0.5..0.58 --plot out/attack.png
./wave compare out/dry.wav out/wet.wav --window 0.103..0.115,0.6..0.68 --plot out/burst.png
```

Both use half-open intervals in seconds. Start and end round independently to the nearest sample, with ties rounded upward. At 44.1 kHz, 3–15 ms spans frames 132 through 661. Requested intervals keep their order and may overlap. Up to 16 fit in one call.

`probe` restarts each condition (rate, input level, parameter settings and isolated frequency or chord). It runs through gaps, and fits each region against the original time origin. Tone fits describe an excitation. Use `--together` to test interactions. Pick frequencies common to all rates and resolvable in the shortest interval. The report covers up to 1024 rows, the plot up to eight overlaid series. See [probe verification](../verification/probe/README.md).

`compare` examines two aligned files. `windows` reports RMS gain in dB from raw B/A. Stereo averages power across channels. Mid and side use (L+R)/2 and (L−R)/2. Use `correlation` (normalized dot product) and `difference_dbfs` to see phase or polarity changes. If either signal has zero energy the gain and correlation are null. A vanishing residual has `difference_rms` of 0 and null `difference_dbfs`. The compact `table` keeps local changes together. `--fields windows.0.start_frame,windows.0.end_frame,windows.0.left_gain_db` retrieves unrounded values.


## Read a column

Select arrays by name to keep the original values and omit everything else.

```sh
wave spectrogram wet.wav --at 0.2,0.4 --hz 80,440,3000,16000 --json --fields points.time_s,points.hz,points.dbfs
wave spectrum wet.wav --channel stereo --hz 80,440,16000 --json --fields points.hz,points.rl_phase_deg,points.coherence
wave inspect Echo.wave --json --fields params.id,params.default
```

A dotted name after an array of objects maps over records in input order. An integer selects exactly one item. Values can be null. A missing field anywhere in a populated column reports the row. Empty arrays return empty columns. For an oversized set of equal-length columns, bounded JSON emits a shared prefix with `truncated` and `rows_omitted` when those keys fit. Check `truncated` before using a bounded reply as a whole dataset. Add `--full` alongside `--fields` if the complete projection is required.

When only cells or metadata are requested, the STFT skips unneeded FFT windows. For example, `--fields dbfs.13.320` computes window 13 using the same hop and calibration as a full report. A plot, `--save`, or a global summary still scans the whole signal. The [timing harness](../verification/context/indexed.py) measures process-level costs against commit `7a39bcc`. The [report](../reports/indexed.json) compares identical stdout, including full precision for indexed cells, before the change to edge coverage (after build `60948de`).

## Test a transition

[Sideways](../examples/Sideways.test.json) starts with a wide stereo signal, automates Width to zero at 250 ms and opens it again at 750 ms. The 15 ms smoothing ramp ends at 265 ms. A single render checks all three intervals. This also works with a delay or a filter whose stored state depends on earlier audio.

```sh
wave test examples/Sideways.wave --case "Collapse to mono after the width ramp" --fields cases.0.windows
```

In a test case, put up to 16 `{"start":0.265,"end":0.75,"expect":{"side_peak":[0,0],"mid_rms":[0.1,0.5]}}` entries in `windows`. The intervals can overlap. Each endpoint is independently rounded to the nearest frame. At 48 kHz this check includes frames 12,720 through 35,999. The end frame is excluded. Empty and out-of-bounds windows are errors. Timing follows the rendered audio, including latency unless `align` is true.

The linear peak of the side channel is the largest absolute value of (left − right) / 2. It catches one bad frame even when the side RMS is small. The mid channel uses (left + right) / 2. Require a meaningful lower bound on its RMS so muting both channels fails the test. Use the same `side_peak`, `mid_peak`, `side_rms` and `mid_rms` fields with `wave analyze`. Measurements such as loudness or true peak start with fresh analysis state on each slice. Peak indices count from the slice start. Sample-peak failures give the absolute frame of the first maximum. In a full report, `side_peak_frame` and `mid_peak_frame` are null for a silent component. A recovered DSP fault anywhere fails the case.

## Test gain by frequency

Use a `bands` array inside a named case or a time window. The same
filters, gain calculations and support threshold apply to `compare --bands`.
The case retains the original dry signal only when a band check needs it.
For example, measure bass, presence and air on a real recording.

```json
[{
  "name": "soften presence",
  "input": "audio/ref.wav",
  "align": true,
  "bands": [
    {"hz": [40, 1500], "gain_db": [-0.1, 0.1]},
    {"hz": [3000, 7000], "gain_db": [-4.5, -1.5]},
    {"hz": [11000, 19000], "gain_db": [-0.05, 0.05]}
  ]
}]
```

`input` resolves relative to the directory containing the suite. Keep the
WAV inside that directory or its subdirectories. Use either `input` or
`signal`. An input keeps its sample rate. An explicit `rate` asserts that
rate and `seconds` selects a prefix. The bounds include both endpoints.
Use `align` to compensate declared latency before comparing or `tap` to
check an observed signal.

For a channel-specific reading include `"channel":"side"` in the same check.
The alternatives are `stereo` (default, joint RMS), `left`, `right` and `mid`.
A missing ratio fails the test. Both dry and processed levels of that
component must reach −120 dBFS RMS. Use a peak or RMS assertion to test
for silence. Up to 16 distinct passbands can share a run. The optional
case `fft` sets the filter size, default 4096. Filters see the surrounding
audio before the selected time window is measured.

```sh
wave test examples/Lumen.wave --case "Keep air above the target" --fields cases.0.bands.gain_db
```

For windows, query `cases.0.windows.0.bands`. A failed gain assertion names the
frame range, frequency range, channel, measurement and expected bounds.

## Test power outside a band

A delay time change can bend a steady note. To catch that change, render
a sine through the automation and limit the fraction of output power outside
a range around the note. Here a 440 Hz tone must keep the power outside
380–500 Hz below −28 dB relative to total output power, about 0.16%.

```json
[{
  "name": "keep the note steady",
  "signal": "sine", "rate": 48000, "freq": 440, "seconds": 0.8,
  "windows": [
    {"start": 0.10, "end": 0.34, "bands": [{"hz": [380, 500], "outside_db": [-120, -28]}]},
    {"start": 0.34, "end": 0.58, "bands": [{"hz": [380, 500], "outside_db": [-120, -28]}]}
  ]
}]
```

Add the plug-in's `at` events to the case. Center a window on each event
because the Hann taper gives both endpoints zero weight. A steady 440 Hz
reference in the first window measures about −74.13 dB. Harmonics, noise
and modulation can all raise the reading. Listen to the same interval to
identify the cause.

Use exactly one of `gain_db` or `outside_db` per entry. Both can appear in
separate entries of the same case or window. The case `fft` option applies
only to gain checks and requires at least one. An `outside_db` check uses
the rendered samples alone. The default `stereo` sums L and R powers, so
opposite polarity retains its energy. Select `left`, `right`, `mid` or
`side` with `channel`. Mid and side use (L+R)/2 and (L−R)/2.

Wave applies a symmetric Hann to exactly N frames, then sums squared
magnitudes of the nonnegative FFT bins without doubling interior bins.
The passband includes both endpoints. For a stereo array `x` containing
the selected rendered frames, this NumPy calculation reproduces the ratio.
Multiplying the integer bin index by the rate before dividing by N keeps
bin 120 exactly at 500 Hz for the 11,520-frame windows above.

```python
p = np.sum(abs(np.fft.rfft(np.hanning(len(x))[:, None] * x, axis=0))**2, axis=1)
hz = np.arange(len(p)) * rate / len(x)
outside_fraction = p[(hz < 380) | (hz > 500)].sum() / p.sum()
outside_db = 10 * np.log10(max(outside_fraction, 1e-30))
```

Use 16–262,144 frames and a band at least two bin widths wide. Bin spacing
is the sample rate divided by N. The selected output must reach −120 dBFS
unweighted RMS and have nonzero power under the taper. Silence fails.
Read `cases.0.windows.0.bands.0` to see `fft_size`, `bin_hz`, `rms_dbfs`,
`outside_fraction` and `outside_db`. Both assertion bounds are inclusive.
At the −300 dB numerical floor, `outside_db_upper_bound` is true. Use
`[-300, -28]` to allow an arbitrarily small fraction.

## Check a preset bank in mono

A delay can have little average loss while a short echo disappears in mono.
A single sweep finds the preset, recording and exact interval to hear.

```sh
./wave sweep examples/Parallax.wave --vary mix=0,0.5,1 --signal demo --signal pink \
  --seconds 8 --tail 2 --fields worst_mono --save out/matrix.json --plot out/matrix.png
```

Use `--presets bank.json` for named settings. `worst_mono.row` indexes `rows`
from zero and `source` identifies the input. The [dynamics measurement](DYNAMICS.md)
tests consecutive 100 ms intervals, including a shorter last interval, above
an RMS gate of −60 dBFS. A complete cancellation (`mono_null`) ranks ahead of
any finite loss. Null in place of a whole finding means no qualifying loss.
The plot distinguishes clip measurements (circles) from short losses (diamonds).
Read `--fields rows.settings,rows.worst_mono` for a compact comparison. Both
columns use the same row order even when the output budget trims their ends.
